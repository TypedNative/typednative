//! WebSocket upgrade and framing on loopback with a peer independent of the runtime.
mod network_profiles;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

fn accept_proof(key: &str) -> String {
    let input = format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    let mut block = input.into_bytes();
    let bits = (block.len() * 8) as u64;
    block.push(0x80);
    block.resize(120, 0);
    block.extend(bits.to_be_bytes());
    let mut digest: [u32; 5] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];
    for chunk in block.chunks_exact(64) {
        let mut words = [0u32; 80];
        for (word, bytes) in words.iter_mut().zip(chunk.chunks_exact(4)) {
            *word = u32::from_be_bytes(bytes.try_into().unwrap());
        }
        for i in 16..80 {
            words[i] = (words[i - 3] ^ words[i - 8] ^ words[i - 14] ^ words[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = digest;
        for (i, word) in words.into_iter().enumerate() {
            let (mix, constant) = match i {
                0..20 => ((b & c) | (!b & d), 0x5a827999),
                20..40 => (b ^ c ^ d, 0x6ed9eba1),
                40..60 => ((b & c) | (b & d) | (c & d), 0x8f1bbcdc),
                _ => (b ^ c ^ d, 0xca62c1d6),
            };
            let next = a
                .rotate_left(5)
                .wrapping_add(mix)
                .wrapping_add(e)
                .wrapping_add(constant)
                .wrapping_add(word);
            [a, b, c, d, e] = [next, a, b.rotate_left(30), c, d];
        }
        for (sum, word) in digest.iter_mut().zip([a, b, c, d, e]) {
            *sum = sum.wrapping_add(word);
        }
    }
    let bytes: Vec<u8> = digest.into_iter().flat_map(u32::to_be_bytes).collect();
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = String::new();
    for chunk in bytes.chunks(3) {
        let x = chunk[0];
        let y = chunk[1];
        result.push(alphabet[(x >> 2) as usize] as char);
        result.push(alphabet[((x & 3) << 4 | y >> 4) as usize] as char);
        if let Some(&z) = chunk.get(2) {
            result.push(alphabet[((y & 15) << 2 | z >> 6) as usize] as char);
            result.push(alphabet[(z & 63) as usize] as char);
        } else {
            result.push(alphabet[((y & 15) << 2) as usize] as char);
            result.push('=');
        }
    }
    result
}

fn wait_for_client(listener: TcpListener) -> TcpStream {
    listener.set_nonblocking(true).unwrap();
    let wait = Instant::now();
    loop {
        match listener.accept() {
            Ok((socket, _)) => {
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(4)))
                    .unwrap();
                socket
                    .set_write_timeout(Some(Duration::from_secs(4)))
                    .unwrap();
                return socket;
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(wait.elapsed() < Duration::from_secs(6), "no connection");
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(error) => panic!("accept failed: {error}"),
        }
    }
}

fn read_byte(socket: &mut TcpStream) -> u8 {
    let mut byte = [0];
    socket.read_exact(&mut byte).unwrap();
    byte[0]
}

fn expect_client_frame(socket: &mut TcpStream, opcode: u8, payload: &[u8]) {
    assert_eq!(read_byte(socket), 0x80 | opcode);
    let wire_length = read_byte(socket);
    assert_ne!(wire_length & 0x80, 0, "client did not mask frame");
    let length = if payload.len() < 126 {
        usize::from(wire_length & 0x7f)
    } else if payload.len() <= usize::from(u16::MAX) {
        assert_eq!(wire_length & 0x7f, 126);
        usize::from(u16::from_be_bytes([read_byte(socket), read_byte(socket)]))
    } else {
        assert_eq!(wire_length & 0x7f, 127);
        let mut extended = [0; 8];
        socket.read_exact(&mut extended).unwrap();
        usize::try_from(u64::from_be_bytes(extended)).unwrap()
    };
    assert_eq!(length, payload.len());
    let mut mask = [0; 4];
    socket.read_exact(&mut mask).unwrap();
    let mut received = vec![0; length];
    socket.read_exact(&mut received).unwrap();
    for (i, byte) in received.iter_mut().enumerate() {
        *byte ^= mask[i % 4];
    }
    assert_eq!(received, payload);
}

fn serve(listener: TcpListener, case: u16) {
    let mut socket = wait_for_client(listener);
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        request.push(read_byte(&mut socket));
        assert!(request.len() < 4096);
    }
    let request = std::str::from_utf8(&request).unwrap();
    assert!(request.starts_with("GET /ws HTTP/1.1\r\n"));
    assert!(request.contains("\r\nHost: localhost\r\n"));
    assert!(request.contains("\r\nUpgrade: websocket\r\n"));
    assert!(request.contains("\r\nConnection: Upgrade\r\n"));
    assert!(request.contains("\r\nSec-WebSocket-Version: 13\r\n"));
    let key = request
        .lines()
        .find_map(|line| line.strip_prefix("Sec-WebSocket-Key: "))
        .unwrap();
    assert_eq!(key.len(), 24);
    assert!(key.ends_with("=="));
    let proof = if case == 1 {
        String::from("wrong")
    } else {
        accept_proof(key)
    };
    let upgrade = format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: keep-alive, Upgrade\r\nSec-WebSocket-Accept: {proof}\r\n\r\n").into_bytes();
    let mut response = if case == 0 {
        b"HTTP/1.1 103 Early Hints\r\nLink: </socket>\r\n\r\n".to_vec()
    } else {
        Vec::new()
    };
    response.extend(upgrade);
    match case {
        0 => {
            // First frames share the write containing the HTTP terminator. Ping interrupts a
            // fragmented text message whose final character crosses a fragment boundary.
            response.extend(b"\x01\x03ol\xc3\x89\x01\x2a\x80\x01\xa1");
            response.extend([0x82, 126, 0, 130]);
            response.extend([255; 130]);
        }
        2 => response.extend([0x81, 1, 0xff]),
        3 => response.extend([0x82, 0x80, 0, 1, 2, 3]),
        4 => response.extend([0x82, 2, 0, 0]),
        5 => response.extend([0x81, 2, b'o', b'k']),
        6 => std::thread::sleep(Duration::from_millis(300)),
        _ => {}
    }
    socket.write_all(&response).unwrap();
    if case == 0 {
        expect_client_frame(&mut socket, 1, b"oi");
        expect_client_frame(&mut socket, 2, &[127; 130]);
        expect_client_frame(&mut socket, 2, &[127; 65536]);
        socket.write_all(&[0x82, 127]).unwrap();
        socket.write_all(&65536u64.to_be_bytes()).unwrap();
        socket.write_all(&[255; 65536]).unwrap();
        expect_client_frame(&mut socket, 10, &[42]);
        expect_client_frame(&mut socket, 8, &[3, 232]);
        socket.write_all(&[0x88, 2, 3, 232]).unwrap();
    }
    if case == 6 {
        // Both individual waits fit the request's budget, but their sum exceeds it.
        std::thread::sleep(Duration::from_millis(550));
        let _ = socket.write_all(&[0x81, 2, b'o', b'k']);
    }
    if case == 8 {
        let mut byte = [0];
        assert_eq!(
            socket.read(&mut byte).unwrap(),
            0,
            "cancelled send wrote bytes"
        );
    }
}

fn run(exe: &Path, asynchronous: bool, case: u16) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = if case == 7 {
        drop(listener);
        None
    } else {
        Some(std::thread::spawn(move || serve(listener, case)))
    };
    let output = Command::new(exe)
        .env("TN_WS_PORT", port.to_string())
        .env(
            "TN_WS_CASE",
            (case + if asynchronous { 100 } else { 0 }).to_string(),
        )
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "case {case}, async={asynchronous}: {:?}\n{}\n{}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if let Some(server) = server {
        server.join().unwrap();
    }
}

#[test]
fn upgrades_transfers_messages_and_preserves_the_budget() {
    assert_eq!(
        accept_proof("dGhlIHNhbXBsZSBub25jZQ=="),
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
    );
    let scratch = Scratch::new("websocket_client");
    let source = scratch.path().join("main.tn");
    std::fs::write(&source, include_str!("websocket_client_cases.tn")).unwrap();
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    for (options, name) in [
        (network_profiles::flags(false, "-O0"), "ws.exe"),
        (network_profiles::flags(true, "-O2"), "ws-no-gc.exe"),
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
            for case in 0..9 {
                run(&exe, asynchronous, case);
            }
        }
    }
}
