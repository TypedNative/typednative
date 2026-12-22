//! Exercise the public WebSocket server over a TCP connection with an independent client.
mod network_profiles;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;
use test_support::scratch::Scratch;

fn read_head(peer: &mut TcpStream, case: u16) -> String {
    let mut bytes = Vec::new();
    while !bytes.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        peer.read_exact(&mut byte).unwrap_or_else(|error| {
            panic!(
                "case {case}, reading upgrade response after {} bytes: {error}",
                bytes.len()
            );
        });
        bytes.push(byte[0]);
        assert!(bytes.len() < 4096);
    }
    String::from_utf8(bytes).unwrap()
}

fn write_frame(peer: &mut TcpStream, opcode: u8, payload: &[u8]) {
    let mask = [0x12, 0x34, 0x56, 0x78];
    let mut bytes = vec![opcode];
    match payload.len() {
        n @ 0..=125 => bytes.push(0x80 | n as u8),
        n @ 126..=65535 => {
            bytes.push(0x80 | 126);
            bytes.extend((n as u16).to_be_bytes());
        }
        n => {
            bytes.push(0x80 | 127);
            bytes.extend((n as u64).to_be_bytes());
        }
    }
    bytes.extend(mask);
    bytes.extend(
        payload
            .iter()
            .enumerate()
            .map(|(i, byte)| byte ^ mask[i % 4]),
    );
    peer.write_all(&bytes).unwrap();
}

fn expect_frame(peer: &mut TcpStream, opcode: u8, payload: &[u8]) {
    let mut head = [0; 2];
    peer.read_exact(&mut head).unwrap();
    assert_eq!(head[0], 0x80 | opcode);
    assert_eq!(head[1] & 0x80, 0, "server sent a masked frame");
    let length = if head[1] == 126 {
        let mut bytes = [0; 2];
        peer.read_exact(&mut bytes).unwrap();
        usize::from(u16::from_be_bytes(bytes))
    } else {
        usize::from(head[1])
    };
    assert_eq!(length, payload.len());
    let mut actual = vec![0; length];
    peer.read_exact(&mut actual).unwrap();
    assert_eq!(actual, payload);
}

fn exercise(peer: &mut TcpStream, case: u16) {
    let resource = if case == 4 { "/wrong" } else { "/ws" };
    let origin = if case == 5 {
        "https://other"
    } else {
        "https://localhost"
    };
    let version = if case == 1 { "12" } else { "13" };
    let key = "dGhlIHNhbXBsZSBub25jZQ==";
    let extra = match case {
        2 => format!("Sec-WebSocket-Key: {key}\r\n"),
        _ => String::new(),
    };
    if case == 6 {
        // Both waits fit the original budget by themselves.
        std::thread::sleep(Duration::from_millis(340));
    }
    let start = format!("GET {resource} HTTP/1.1\r\nHost: localhost\r\nuPgRaDe: WebSocket\r\n");
    let fields = format!(
        "Connection: keep-alive, UpGrAdE\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: {version}\r\nOrigin: {origin}\r\n{extra}"
    );
    if case == 8 {
        let mut oversized = format!("{start}{fields}X-Metadata: ").into_bytes();
        // Send exactly the first byte beyond the limit so a TCP reset from
        // unread trailing packets cannot race the 431 response.
        oversized.resize(257, b'x');
        peer.write_all(&oversized).unwrap();
    } else {
        // Split the request across writes and use mixed-case names and list items.
        peer.write_all(start.as_bytes()).unwrap();
        peer.write_all(fields.as_bytes()).unwrap();
        peer.write_all(b"\r\n").unwrap();
    }
    let reply = read_head(peer, case);
    let status = match case {
        1 => 426,
        2 => 400,
        4 => 404,
        5 => 403,
        8 => 431,
        _ => 101,
    };
    assert!(reply.starts_with(&format!("HTTP/1.1 {status} ")), "{reply}");
    if status != 101 {
        assert!(reply.contains("\r\nContent-Length: 0\r\n"), "{reply}");
        if case == 1 {
            assert!(reply.contains("\r\nSec-WebSocket-Version: 13\r\n"));
        }
        return;
    }
    assert!(reply.contains("\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n"));
    match case {
        0 => {
            // Fragmented UTF-8 and interleaved control frames exercise per-frame masking.
            write_frame(peer, 1, b"ol\xc3");
            write_frame(peer, 0x89, &[42]);
            write_frame(peer, 0x80, b"\xa1");
            expect_frame(peer, 10, &[42]);
            expect_frame(peer, 1, b"oi");
            write_frame(peer, 0x82, &vec![255; 65536]);
            expect_frame(peer, 2, &[127; 130]);
            write_frame(peer, 0x88, &[3, 232]);
            expect_frame(peer, 8, &[3, 232]);
        }
        3 => peer.write_all(&[0x81, 2, b'o', b'i']).unwrap(),
        6 => std::thread::sleep(Duration::from_millis(720)),
        9 => {}
        _ => unreachable!(),
    }
}

fn run(exe: &Path, asynchronous: bool, case: u16) {
    let mut child = Command::new(exe)
        .env(
            "TN_WS_CASE",
            (case + if asynchronous { 100 } else { 0 }).to_string(),
        )
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut ready = String::new();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    stdout.read_line(&mut ready).unwrap();
    if case != 7 {
        let port: u16 = ready.trim().parse().unwrap();
        let mut peer = match TcpStream::connect(("127.0.0.1", port)) {
            Ok(peer) => peer,
            Err(error) => {
                let out = child.wait_with_output().unwrap();
                panic!(
                    "case {case}, async={asynchronous}, port={port}: {error}; server status {:?}\n{}",
                    out.status.code(),
                    String::from_utf8_lossy(&out.stderr)
                );
            }
        };
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        peer.set_write_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        exercise(&mut peer, case);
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
fn accepts_websocket_connections_and_keeps_the_original_budget() {
    let scratch = Scratch::new("websocket_server");
    let source = scratch.path().join("main.tn");
    std::fs::write(&source, include_str!("websocket_server_cases.tn")).unwrap();
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    for (options, name) in [
        (network_profiles::flags(false, "-O0"), "ws-server.exe"),
        (network_profiles::flags(true, "-O2"), "ws-server-no-gc.exe"),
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
            for case in 0..10 {
                run(&exe, asynchronous, case);
            }
        }
    }
}
