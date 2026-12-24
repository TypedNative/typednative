//! HTTP/1.1 server framing, shared namespace and deadline checks on loopback TCP.
mod network_profiles;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;
use test_support::scratch::Scratch;

fn read_head(peer: &mut TcpStream) -> Vec<u8> {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        peer.read_exact(&mut byte).unwrap();
        head.push(byte[0]);
        assert!(head.len() < 4096);
    }
    head
}

fn request(peer: &mut TcpStream, case: u16) {
    let start = match case {
        6 => "HEAD /echo?q=1 HTTP/1.1\r\nHost: localhost\r\n",
        10 => "POST http://[::1]:8080/echo?q=1 HTTP/1.1\r\nHost: localhost\r\n",
        11 => "OPTIONS * HTTP/1.1\r\nHost: localhost\r\n",
        12 => "POST /echo?q=1 HTTP/1.1\r\nHost: :80\r\n",
        13 => "CONNECT localhost:443 HTTP/1.1\r\nHost: localhost:443\r\n",
        14 => "HEAD /echo?q=1 HTTP/1.0\r\n",
        _ => "POST /echo?q=1 HTTP/1.1\r\nHost: localhost\r\n",
    };
    if case == 3 {
        let mut oversized = format!("{start}X-Limit: ").into_bytes();
        oversized.resize(129, b'x');
        peer.write_all(&oversized).unwrap();
    } else {
        let fields = match case {
            1 | 9 | 18 => "Transfer-Encoding: chunked\r\n",
            2 => "Content-Length: 5\r\nTransfer-Encoding: chunked\r\n",
            6 | 11..=14 => "",
            7 => "Content-Length: 5\r\nExpect: unsupported\r\n",
            8 | 15 | 16 => "Content-Length: 5\r\nExpect: 100-continue\r\n",
            _ => "Content-Length: 5\r\n",
        };
        if case == 4 {
            std::thread::sleep(Duration::from_millis(340));
        }
        peer.write_all(format!("{start}{fields}\r\n").as_bytes())
            .unwrap();
    }
    match case {
        0 | 10 => peer.write_all(b"hello").unwrap(),
        1 => {
            peer.write_all(b"2\r\nhe\r\n").unwrap();
            peer.write_all(b"3\r\nllo\r\n0\r\nX-Trail: ignored\r\n\r\n")
                .unwrap();
        }
        4 => std::thread::sleep(Duration::from_millis(780)),
        8 | 15 => {
            assert_eq!(read_head(peer), b"HTTP/1.1 100 Continue\r\n\r\n");
            peer.write_all(b"hello").unwrap();
        }
        9 => peer.write_all(b"z\r\n").unwrap(),
        18 => peer.write_all(b"4\r\n").unwrap(),
        _ => {}
    }
    let mut response = Vec::new();
    peer.read_to_end(&mut response).unwrap();
    match case {
        0 | 6 | 8 | 10 | 15 => {
            let head = b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 5\r\nX-Reply: fixture\r\n\r\n";
            assert_eq!(&response[..head.len()], head);
            assert_eq!(&response[head.len()..], if case == 6 { &[][..] } else { &b"hello"[..] });
        }
        1 => assert_eq!(response, b"HTTP/1.1 200 OK\r\nConnection: close\r\nTransfer-Encoding: chunked\r\nX-Reply: fixture\r\n\r\n2\r\nhe\r\n3\r\nllo\r\n0\r\n\r\n"),
        2 | 12 => assert!(response.starts_with(b"HTTP/1.1 400 Bad Request\r\n")),
        11 => assert_eq!(response, b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 0\r\nX-Reply: fixture\r\n\r\n"),
        13 => assert!(response.starts_with(b"HTTP/1.1 501 Not Implemented\r\n")),
        14 => assert_eq!(response, b"HTTP/1.0 200 OK\r\nConnection: close\r\nContent-Length: 5\r\nX-Reply: fixture\r\n\r\n"),
        16 => assert!(response.starts_with(b"HTTP/1.1 417 Expectation Failed\r\n")),
        17 | 18 => assert!(response.starts_with(b"HTTP/1.1 413 Content Too Large\r\n")),
        3 => assert!(response.starts_with(b"HTTP/1.1 431 Request Header Fields Too Large\r\n")),
        7 => assert!(response.starts_with(b"HTTP/1.1 417 Expectation Failed\r\n")),
        _ => assert!(response.is_empty(), "{response:?}"),
    }
}

fn persistent_request(peer: &mut TcpStream, case: u16) {
    let first = b"POST /one HTTP/1.1\r\nHost: localhost\r\nContent-Length: 3\r\n\r\n";
    if case == 19 {
        let mut requests = first.to_vec();
        requests.extend_from_slice(
            b"abcGET /two HTTP/1.1\r\nHost: localhost\r\nConnection: example, ClOsE\r\n\r\n",
        );
        peer.write_all(&requests).unwrap();
    } else {
        peer.write_all(first).unwrap();
        if case == 21 {
            peer.write_all(b"abcGET /two HTTP/1.1\r\nHost: local")
                .unwrap();
            peer.shutdown(std::net::Shutdown::Write).unwrap();
        } else if case == 22 {
            peer.write_all(b"abc").unwrap();
        }
    }
    let expected = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nX-Reply: fixture\r\n\r\n1\r\nA\r\n0\r\n\r\n";
    let mut bytes = Vec::new();
    if case == 22 {
        bytes.resize(expected.len(), 0);
        peer.read_exact(&mut bytes).unwrap();
        assert_eq!(bytes, expected);
        peer.write_all(b"GET /two HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
    }
    peer.read_to_end(&mut bytes).unwrap();
    if case == 20 {
        assert!(bytes.starts_with(b"HTTP/1.1 417 Expectation Failed\r\nConnection: close\r\n"));
        return;
    }
    assert!(bytes.starts_with(expected), "{bytes:?}");
    let tail = &bytes[expected.len()..];
    if matches!(case, 19 | 22) {
        assert_eq!(
            tail,
            b"HTTP/1.1 204 No Content\r\nConnection: close\r\nX-Reply: fixture\r\n\r\n"
        );
    } else {
        assert!(tail.is_empty(), "{tail:?}");
    }
}

fn run(exe: &Path, asynchronous: bool, case: u16) {
    let mut child = Command::new(exe)
        .env(
            "TN_HTTP_SERVER_CASE",
            (case + if asynchronous { 100 } else { 0 }).to_string(),
        )
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut ready = String::new();
    stdout.read_line(&mut ready).unwrap();
    let port: u16 = ready.trim().parse().unwrap();
    if (28..=31).contains(&case) {
        let mut peer = TcpStream::connect(("127.0.0.1", port)).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let request: &[u8] = match case {
            28 => b"GET / HTTP/1.1\r\nHost:",
            29 => b"POST / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 1\r\n\r\n",
            _ => b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n",
        };
        peer.write_all(request).unwrap();
        if case == 30 || case == 31 {
            let header = read_head(&mut peer);
            let expected: &[u8] = if case == 30 {
                b"HTTP/1.1 200 OK\r\n"
            } else {
                b"HTTP/1.1 204 No Content\r\n"
            };
            assert!(header.starts_with(expected), "{header:?}");
        }
        let mut end = [0];
        match peer.read(&mut end) {
            Ok(0) => {}
            Err(err) if err.kind() == std::io::ErrorKind::ConnectionReset => {}
            other => panic!("case {case} did not expire: {other:?}"),
        }
    } else if case == 32 {
        // Give the dispatch loop time to retry idle admission before a peer arrives.
        std::thread::sleep(Duration::from_millis(180));
        let mut peer = TcpStream::connect(("127.0.0.1", port)).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        peer.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let header = read_head(&mut peer);
        assert!(
            header.starts_with(b"HTTP/1.1 204 No Content\r\n"),
            "{header:?}"
        );
    } else if case == 34 {
        let mut first = TcpStream::connect(("127.0.0.1", port)).unwrap();
        first
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        first
            .write_all(b"GET /slow HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let mut second = TcpStream::connect(("127.0.0.1", port)).unwrap();
        second
            .write_all(b"GET /fast HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let header = read_head(&mut first);
        assert!(
            header.starts_with(b"HTTP/1.1 204 No Content\r\n"),
            "{header:?}"
        );
        let mut byte = [0];
        assert_eq!(first.read(&mut byte).unwrap(), 0);

        second
            .set_read_timeout(Some(Duration::from_millis(80)))
            .unwrap();
        let pending = second.read(&mut byte).unwrap_err();
        assert!(matches!(
            pending.kind(),
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
        ));
        second
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let header = read_head(&mut second);
        assert!(
            header.starts_with(b"HTTP/1.1 204 No Content\r\n"),
            "{header:?}"
        );
    } else if case == 27 || case == 33 {
        let mut slow = TcpStream::connect(("127.0.0.1", port)).unwrap();
        slow.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        if case == 33 {
            slow.write_all(b"POST /slow HTTP/1.1\r\nHost: localhost\r\nContent-Length: 1\r\nExpect: 100-continue\r\n\r\n").unwrap();
            let interim = read_head(&mut slow);
            assert_eq!(interim, b"HTTP/1.1 100 Continue\r\n\r\n");
        } else {
            slow.write_all(b"GET /slow HTTP/1.1\r\nHost:").unwrap();
        }
        let mut fast = TcpStream::connect(("127.0.0.1", port)).unwrap();
        fast.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        fast.write_all(b"GET /fast HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let header = read_head(&mut fast);
        assert!(
            header.starts_with(b"HTTP/1.1 204 No Content\r\n"),
            "{header:?}"
        );
        if case == 33 {
            slow.write_all(&[42]).unwrap();
        } else {
            slow.write_all(b" localhost\r\n\r\n").unwrap();
        }
        let header = read_head(&mut slow);
        assert!(
            header.starts_with(b"HTTP/1.1 204 No Content\r\n"),
            "{header:?}"
        );
    } else if case == 26 {
        let mut peers = [
            TcpStream::connect(("127.0.0.1", port)).unwrap(),
            TcpStream::connect(("127.0.0.1", port)).unwrap(),
        ];
        for peer in &mut peers {
            peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            peer.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
                .unwrap();
        }
        for peer in &mut peers {
            let header = read_head(peer);
            assert!(
                header.starts_with(b"HTTP/1.1 204 No Content\r\n"),
                "{header:?}"
            );
        }
    } else if case == 23 || case == 24 {
        if case == 24 {
            let mut slow = TcpStream::connect(("127.0.0.1", port)).unwrap();
            slow.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            slow.write_all(b"GET /slow HTTP/1.1\r\nHost:").unwrap();
            let mut byte = [0];
            match slow.read(&mut byte) {
                Ok(0) => {}
                Err(err) if err.kind() == std::io::ErrorKind::ConnectionReset => {}
                other => panic!("slow connection was not closed: {other:?}"),
            }
        }
        let mut peer = TcpStream::connect(("127.0.0.1", port)).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        peer.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let header = read_head(&mut peer);
        assert!(
            header.starts_with(b"HTTP/1.1 204 No Content\r\n"),
            "{header:?}"
        );
        let mut end = [0];
        assert_eq!(peer.read(&mut end).unwrap(), 0);
    } else if case != 5 && case != 25 {
        let mut peer = TcpStream::connect(("127.0.0.1", port)).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        peer.set_write_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        if case >= 19 {
            persistent_request(&mut peer, case);
        } else {
            request(&mut peer, case);
        }
    }
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "case {case}, async={asynchronous}: {:?}\n{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn streams_http_requests_and_responses_under_one_budget() {
    let scratch = Scratch::new("http_server");
    let source = scratch.path().join("main.tn");
    std::fs::write(&source, include_str!("http_server_cases.tn")).unwrap();
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    for (options, name) in [
        (network_profiles::flags(false, "-O0"), "http-server.exe"),
        (
            network_profiles::flags(true, "-O2"),
            "http-server-no-gc.exe",
        ),
    ] {
        let exe = scratch.path().join(name);
        let output = Command::new(&tn)
            .arg("build")
            .args(options)
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        for asynchronous in [false, true] {
            for case in (0..25).chain(28..32) {
                run(&exe, asynchronous, case);
            }
        }
        run(&exe, false, 32);
        run(&exe, true, 25);
        run(&exe, true, 26);
        run(&exe, true, 27);
        run(&exe, true, 33);
        run(&exe, true, 34);
    }
}

#[test]
fn listener_control_links_without_an_http_exchange() {
    let scratch = Scratch::new("http_listener_control");
    let source = scratch.path().join("main.tn");
    let exe = scratch.path().join("http-listener-control.exe");
    std::fs::write(
        &source,
        r#"import std.context;
import std.net as net;
import std.net.http as http;
import std.time as time;

function main(ctx: std.context.ProcessContext): i32 {
    let socket = try ctx.net.listen(net.SocketAddr.loopback_v4(0), 4) else { return 1; };
    let options = http.ListenerOptions(1, time.Duration(1000000000), http.ServerOptions(4096, none, false, true));
    let server = try http.new_http_listener(move socket, options) else { return 2; };
    let control = server.control_handle();
    let drained = try control.drain(time.Deadline.never()) else { return 3; };
    if (control.active() == 0 && control.stopping()) { return 0; }
    return 4;
}
"#,
    )
    .unwrap();
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    for no_gc in [false, true] {
        let built = Command::new(&tn)
            .arg("build")
            .args(network_profiles::flags(no_gc, "-O2"))
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
}
