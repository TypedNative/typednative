//! Loopback-only DNS fixture shared by public and native cancellation tests.
//! No host resolver settings are changed. Held replies are released explicitly.
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::Duration;

#[derive(Default)]
struct State {
    received: HashMap<String, usize>,
    tcp_received: usize,
    held: Vec<(String, Vec<u8>, SocketAddr)>,
    released: HashSet<String>,
    release_all: bool,
    marker: Option<PathBuf>,
}
impl State {
    fn record(&mut self, name: &str, tcp: bool) {
        *self.received.entry(name.to_owned()).or_default() += 1;
        self.tcp_received += usize::from(tcp);
        if let Some(path) = &self.marker {
            let next = path.with_extension("dns-next");
            std::fs::write(&next, self.received.values().sum::<usize>().to_string()).unwrap();
            // Atomic replacement; a native reader may briefly deny deletion on Windows.
            let mut retries = 0;
            loop {
                match std::fs::rename(&next, path) {
                    Ok(()) => break,
                    Err(e)
                        if (e.kind() == std::io::ErrorKind::PermissionDenied
                            || e.raw_os_error() == Some(32))
                            && retries < 100 =>
                    {
                        retries += 1;
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    Err(e) => panic!("DNS receipt marker: {e}"),
                }
            }
        }
    }
}
fn question(packet: &[u8]) -> Option<(String, u16, usize)> {
    if packet.len() < 12 || packet[4..6] != [0, 1] {
        return None;
    }
    let mut end = 12;
    let mut labels = Vec::new();
    loop {
        let len = usize::from(*packet.get(end)?);
        end += 1;
        if len == 0 {
            break;
        }
        if len > 63 {
            return None;
        }
        labels.push(
            std::str::from_utf8(packet.get(end..end + len)?)
                .ok()?
                .to_ascii_lowercase(),
        );
        end += len;
    }
    let kind = u16::from_be_bytes(packet.get(end..end + 2)?.try_into().ok()?);
    if packet.get(end + 2..end + 4)? != [0, 1] {
        return None;
    }
    Some((labels.join("."), kind, end + 4))
}
fn answer(packet: &[u8], tcp: bool) -> Vec<u8> {
    let (name, kind, end) = question(packet).expect("well-formed DNS question");
    assert!([1, 28].contains(&kind), "unexpected DNS type {kind}");
    let truncated = name == "tcp.test" && !tcp;
    let missing = name == "nxdomain.test";
    let empty = name == "v4only.test" && kind == 28;
    let mut out = packet[..end].to_vec();
    let flags = if truncated {
        0x8380u16
    } else if missing {
        0x8183
    } else {
        0x8180
    };
    out[2..4].copy_from_slice(&flags.to_be_bytes());
    out[6..12].fill(0);
    if !truncated && !missing && !empty {
        out[7] = 1;
        out.extend_from_slice(&[0xc0, 0x0c]);
        out.extend_from_slice(&kind.to_be_bytes());
        out.extend_from_slice(&[0, 1, 0, 0, 0, 1]);
        let bytes: &[u8] = if kind == 1 {
            &[127, 0, 0, 1]
        } else {
            &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]
        };
        out.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
        out.extend_from_slice(bytes);
    }
    out
}

/// A/AAAA loopback answers for `ok.test` and arbitrary ordinary names;
/// `hold*.test` waits for release, `nxdomain.test` returns NXDOMAIN,
/// `tcp.test` truncates UDP then answers TCP, `v4only.test` omits AAAA.
/// `release.test` answers normally and releases all earlier held UDP replies.
pub struct DnsStub {
    endpoint: SocketAddr,
    udp: Arc<UdpSocket>,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    threads: Vec<std::thread::JoinHandle<()>>,
}
impl Default for DnsStub {
    fn default() -> Self {
        Self::new()
    }
}
impl DnsStub {
    pub fn new() -> Self {
        Self::start(None)
    }
    /// The decimal total is updated after every received UDP/TCP question.
    /// Pass this private scratch path as TN_DNS_TEST_RECEIPTS to native tests.
    pub fn with_receipt_marker(path: impl AsRef<Path>) -> Self {
        Self::start(Some(path.as_ref().to_owned()))
    }
    fn start(marker: Option<PathBuf>) -> Self {
        if let Some(path) = &marker {
            std::fs::write(path, "0").unwrap();
        }
        // Windows can reserve different ephemeral ranges for TCP and UDP.
        // Choose a TCP port first, then retain only a pair both protocols own.
        let (tcp, udp) = (0..32)
            .find_map(|_| {
                let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
                match UdpSocket::bind(tcp.local_addr().unwrap()) {
                    Ok(udp) => Some((tcp, Arc::new(udp))),
                    Err(e)
                        if e.kind() == std::io::ErrorKind::AddrInUse
                            || (cfg!(windows) && e.raw_os_error() == Some(10013)) =>
                    {
                        None
                    }
                    Err(e) => panic!("DNS UDP bind: {e}"),
                }
            })
            .expect("could not bind shared loopback TCP/UDP port after 32 attempts");
        let endpoint = udp.local_addr().unwrap();
        udp.set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        tcp.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(State {
            marker,
            ..State::default()
        }));
        let mut threads = Vec::new();
        {
            let udp = udp.clone();
            let state = state.clone();
            let stop = stop.clone();
            threads.push(std::thread::spawn(move || {
                let mut bytes = [0; 4096];
                while !stop.load(Ordering::Relaxed) {
                    let (n, peer) = match udp.recv_from(&mut bytes) {
                        Ok(value) => value,
                        Err(e)
                            if matches!(
                                e.kind(),
                                std::io::ErrorKind::TimedOut
                                    | std::io::ErrorKind::WouldBlock
                                    | std::io::ErrorKind::ConnectionReset
                                    | std::io::ErrorKind::ConnectionRefused
                            ) =>
                        {
                            continue
                        }
                        Err(e) => panic!("DNS UDP receive: {e}"),
                    };
                    let packet = &bytes[..n];
                    let (name, _, _) = question(packet).expect("valid DNS UDP question");
                    let mut state = state.lock().unwrap();
                    state.record(&name, false);
                    if name == "release.test" {
                        state.release_all = true;
                        for (_, held, peer) in state.held.drain(..) {
                            udp.send_to(&answer(&held, false), peer).unwrap();
                        }
                    }
                    if name.starts_with("hold")
                        && !state.release_all
                        && !state.released.iter().any(|prefix| name.starts_with(prefix))
                    {
                        state.held.push((name, packet.to_vec(), peer));
                    } else {
                        udp.send_to(&answer(packet, false), peer).unwrap();
                    }
                }
            }));
        }
        {
            let state = state.clone();
            let stop = stop.clone();
            threads.push(std::thread::spawn(move || {
                let mut clients = Vec::new();
                while !stop.load(Ordering::Relaxed) {
                    match tcp.accept() {
                        Ok((mut stream, _)) => {
                            let state = state.clone();
                            let stop = stop.clone();
                            clients.push(std::thread::spawn(move || {
                                stream
                                    .set_read_timeout(Some(Duration::from_millis(100)))
                                    .unwrap();
                                // Preserve partial frames across read timeouts.
                                let mut pending = Vec::new();
                                let mut bytes = [0; 4096];
                                while !stop.load(Ordering::Relaxed) {
                                    match stream.read(&mut bytes) {
                                        Ok(0) => break,
                                        Ok(n) => pending.extend_from_slice(&bytes[..n]),
                                        Err(e)
                                            if matches!(
                                                e.kind(),
                                                std::io::ErrorKind::TimedOut
                                                    | std::io::ErrorKind::WouldBlock
                                            ) =>
                                        {
                                            continue
                                        }
                                        Err(e)
                                            if matches!(
                                                e.kind(),
                                                std::io::ErrorKind::ConnectionReset
                                                    | std::io::ErrorKind::ConnectionAborted
                                            ) =>
                                        {
                                            break
                                        }
                                        Err(e) => panic!("DNS TCP read: {e}"),
                                    }
                                    while pending.len() >= 2 {
                                        let len = usize::from(u16::from_be_bytes([
                                            pending[0], pending[1],
                                        ]));
                                        if pending.len() < len + 2 {
                                            break;
                                        }
                                        let packet: Vec<_> =
                                            pending.drain(..len + 2).skip(2).collect();
                                        let (name, _, _) =
                                            question(&packet).expect("valid DNS TCP question");
                                        state.lock().unwrap().record(&name, true);
                                        let reply = answer(&packet, true);
                                        if stream
                                            .write_all(&(reply.len() as u16).to_be_bytes())
                                            .and_then(|()| stream.write_all(&reply))
                                            .is_err()
                                        {
                                            return;
                                        }
                                    }
                                }
                            }));
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(5))
                        }
                        Err(e) => panic!("DNS TCP accept: {e}"),
                    }
                }
                for client in clients {
                    client.join().unwrap();
                }
            }));
        }
        Self {
            endpoint,
            udp,
            state,
            stop,
            threads,
        }
    }
    pub fn endpoint(&self) -> SocketAddr {
        self.endpoint
    }
    pub fn received_count(&self, name: &str) -> usize {
        self.state
            .lock()
            .unwrap()
            .received
            .get(name.trim_end_matches('.'))
            .copied()
            .unwrap_or(0)
    }
    pub fn received_prefix(&self, prefix: &str) -> usize {
        self.state
            .lock()
            .unwrap()
            .received
            .iter()
            .filter(|(name, _)| name.starts_with(prefix))
            .map(|(_, count)| count)
            .sum()
    }
    pub fn tcp_received_count(&self) -> usize {
        self.state.lock().unwrap().tcp_received
    }
    pub fn release_held(&self) -> usize {
        self.release("")
    }
    pub fn release_held_prefix(&self, prefix: &str) -> usize {
        self.release(prefix)
    }
    fn release(&self, prefix: &str) -> usize {
        let mut state = self.state.lock().unwrap();
        if prefix.is_empty() {
            state.release_all = true;
        } else {
            state.released.insert(prefix.to_owned());
        }
        let mut replies = Vec::new();
        let mut retained = Vec::new();
        for (name, packet, peer) in state.held.drain(..) {
            if name.starts_with(prefix) {
                replies.push((packet, peer));
            } else {
                retained.push((name, packet, peer));
            }
        }
        state.held = retained;
        for (packet, peer) in &replies {
            self.udp.send_to(&answer(packet, false), peer).unwrap();
        }
        replies.len()
    }
}
impl Drop for DnsStub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for thread in self.threads.drain(..) {
            let result = thread.join();
            if !std::thread::panicking() {
                result.unwrap();
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn query(name: &str, kind: u16) -> Vec<u8> {
        let mut packet = vec![0x12, 0x34, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        for label in name.split('.') {
            packet.push(label.len() as u8);
            packet.extend_from_slice(label.as_bytes());
        }
        packet.push(0);
        packet.extend_from_slice(&kind.to_be_bytes());
        packet.extend_from_slice(&[0, 1]);
        packet
    }
    #[test]
    fn loopback_modes_receipts_and_explicit_release() {
        let scratch = crate::scratch::Scratch::new("dns-stub");
        let marker = scratch.path().join("receipts");
        let server = DnsStub::with_receipt_marker(&marker);
        let client = UdpSocket::bind("127.0.0.1:0").unwrap();
        client
            .set_read_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        let mut bytes = [0; 512];
        for (name, kind) in [
            ("ok.test", 1),
            ("ok.test", 28),
            ("nxdomain.test", 1),
            ("v4only.test", 28),
            ("tcp.test", 1),
        ] {
            client
                .send_to(&query(name, kind), server.endpoint())
                .unwrap();
            let (len, _) = client.recv_from(&mut bytes).unwrap();
            assert_eq!(&bytes[..2], &[0x12, 0x34]);
            if name == "nxdomain.test" {
                assert_eq!(bytes[3] & 15, 3);
            } else if name == "tcp.test" {
                assert_ne!(bytes[2] & 2, 0);
            } else if name == "v4only.test" {
                assert_eq!(bytes[7], 0);
            } else {
                assert_eq!(bytes[7], 1);
                assert!(len > query(name, kind).len());
            }
        }
        client
            .send_to(&query("hold0.test", 1), server.endpoint())
            .unwrap();
        assert!(client.recv_from(&mut bytes).is_err());
        assert_eq!(server.received_count("hold0.test"), 1);
        assert_eq!(server.release_held_prefix("hold0"), 1);
        client.recv_from(&mut bytes).unwrap();
        client
            .send_to(&query("hold1.test", 28), server.endpoint())
            .unwrap();
        assert!(client.recv_from(&mut bytes).is_err());
        client
            .send_to(&query("release.test", 1), server.endpoint())
            .unwrap();
        client.recv_from(&mut bytes).unwrap();
        client.recv_from(&mut bytes).unwrap();
        let mut tcp = std::net::TcpStream::connect(server.endpoint()).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let packet = query("tcp.test", 28);
        tcp.write_all(&(packet.len() as u16).to_be_bytes()).unwrap();
        tcp.write_all(&packet).unwrap();
        let mut len = [0; 2];
        tcp.read_exact(&mut len).unwrap();
        let mut reply = vec![0; usize::from(u16::from_be_bytes(len))];
        tcp.read_exact(&mut reply).unwrap();
        assert_eq!(reply[2] & 2, 0);
        assert_eq!(reply[7], 1);
        assert_eq!(
            &reply[reply.len() - 16..],
            &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]
        );
        assert_eq!(server.received_prefix("hold"), 2);
        assert_eq!(server.tcp_received_count(), 1);
        assert_eq!(std::fs::read_to_string(marker).unwrap(), "9");
    }
    #[test]
    fn released_replies_to_closed_clients_do_not_stop_udp_server() {
        let server = DnsStub::new();
        for i in 0..4 {
            let abandoned = UdpSocket::bind("127.0.0.1:0").unwrap();
            let name = format!("holdclosed{i}.test");
            abandoned
                .send_to(&query(&name, 1), server.endpoint())
                .unwrap();
            let deadline = std::time::Instant::now() + Duration::from_secs(2);
            while server.received_count(&name) == 0 {
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(1));
            }
            drop(abandoned);
        }
        assert_eq!(server.release_held(), 4);
        let client = UdpSocket::bind("127.0.0.1:0").unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        for kind in [1, 28] {
            client
                .send_to(&query("ok.test", kind), server.endpoint())
                .unwrap();
            let mut reply = [0; 512];
            client.recv_from(&mut reply).unwrap();
            assert_eq!(reply[7], 1);
        }
        assert_eq!(server.received_count("ok.test"), 2);
    }
}
