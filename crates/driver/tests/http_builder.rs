mod network_profiles;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

fn exchange(socket: &mut std::net::TcpStream, line: &str, response: &[u8]) {
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        socket.read_exact(&mut byte).unwrap();
        head.push(byte[0]);
        assert!(head.len() < 1024);
    }
    let head = String::from_utf8(head).unwrap();
    assert!(head.starts_with(&format!("{line} HTTP/1.1\r\n")), "{head}");
    if line == "GET /external" {
        assert!(!head.contains("Authorization:") && !head.contains("X-Default:"));
    } else {
        assert!(head.contains("X-Default: yes\r\n"));
        assert!(head.contains("Accept-Encoding: gzip, deflate\r\n"));
    }
    if line == "GET /thanks" {
        assert!(!head.contains("Content-Type:"));
    }
    if line == "POST /form" || line.starts_with("PUT ") {
        let mut payload = [0; 3];
        socket.read_exact(&mut payload).unwrap();
        assert_eq!(&payload, b"abc");
    }
    if line.starts_with("PATCH") {
        assert!(head.contains("Content-Type: application/json\r\n"));
        let mut data = [0; 9];
        socket.read_exact(&mut data).unwrap();
        assert_eq!(&data, br#"{"id":42}"#);
    }
    socket.write_all(response).unwrap();
}

fn serve(listener: TcpListener, other: TcpListener) {
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let cases: [(&str, &str, &[u8], &str, &str); 6] = [
        (
            "GET",
            "X-Test: one\r\nX-Test: two\r\n",
            b"",
            "200 OK",
            "true",
        ),
        (
            "POST",
            "Content-Type: application/json\r\n",
            br#"{"id":42}"#,
            "201 Created",
            "",
        ),
        ("PUT", "", &[0, 255, 42], "200 OK", "true"),
        (
            "PATCH",
            "content-type: application/merge-patch+json\r\n",
            br#"{"id":42}"#,
            "200 OK",
            "[",
        ),
        ("DELETE", "", b"", "204 No Content", ""),
        ("POST", "", b"hello", "200 OK", "null"),
    ];
    for (method, fields, body, status, reply) in cases.into_iter().cycle().take(12) {
        let start = Instant::now();
        let mut socket = loop {
            match listener.accept() {
                Ok((socket, _)) => break socket,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(
                        start.elapsed() < Duration::from_secs(10),
                        "waiting for {method}"
                    );
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(e) => panic!("{e}"),
            }
        };
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            socket.read_exact(&mut byte).unwrap();
            head.push(byte[0]);
            assert!(head.len() < 1024);
        }
        let length = if method == "GET" {
            String::new()
        } else {
            format!("Content-Length: {}\r\n", body.len())
        };
        let expected = format!(
            "{method} /items HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n{length}{fields}\r\n"
        );
        assert_eq!(String::from_utf8(head).unwrap(), expected);
        let mut payload = vec![0; body.len()];
        socket.read_exact(&mut payload).unwrap();
        assert_eq!(payload, body);
        let length = if status.starts_with("204") {
            String::new()
        } else {
            format!("Content-Length: {}\r\n", reply.len())
        };
        socket
            .write_all(format!("HTTP/1.1 {status}\r\n{length}\r\n{reply}").as_bytes())
            .unwrap();
    }
    listener.set_nonblocking(false).unwrap();
    for _ in 0..2 {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        for method in ["PATCH", "DELETE"] {
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                socket.read_exact(&mut byte).unwrap();
                head.push(byte[0]);
                assert!(head.len() < 1024);
            }
            let head = String::from_utf8(head).unwrap();
            assert!(head.starts_with(&format!("{method} /items HTTP/1.1\r\n")));
            assert!(!head.contains("Connection: close"));
            if method == "PATCH" {
                assert!(head.contains("Content-Type: application/json\r\n"));
                let mut body = [0; 9];
                socket.read_exact(&mut body).unwrap();
                assert_eq!(&body, br#"{"id":42}"#);
                socket
                    .write_all(b"HTTP/1.1 204 No Content\r\n\r\n")
                    .unwrap();
            } else {
                socket
                    .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                    .unwrap();
            }
        }
    }
    let empty = b"HTTP/1.1 204 No Content\r\n\r\n";
    let data = b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\ntrue";
    for _ in 0..2 {
        let (mut primary, _) = listener.accept().unwrap();
        exchange(&mut primary, "PATCH /items", data);
        let (mut secondary, _) = other.accept().unwrap();
        exchange(
            &mut secondary,
            "GET /items",
            b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n",
        );
        exchange(&mut primary, "DELETE /next", empty);
        exchange(&mut primary, "GET /unfinished", data);
        let (mut fresh, _) = listener.accept().unwrap();
        exchange(&mut fresh, "GET /fresh", data);
    }
    let gzip = [
        31, 139, 8, 0, 0, 0, 0, 0, 0, 10, 43, 41, 42, 77, 5, 0, 141, 76, 252, 253, 4, 0, 0, 0,
    ];
    let deflate = [120, 156, 43, 41, 42, 77, 5, 0, 4, 121, 1, 193];
    for _ in 0..2 {
        let (mut socket, _) = listener.accept().unwrap();
        exchange(
            &mut socket,
            "GET /start",
            b"HTTP/1.1 302 Found\r\nLocation: next\r\nContent-Length: 0\r\n\r\n",
        );
        let start = Instant::now();
        exchange(
            &mut socket,
            "GET /next",
            b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\n\r\n",
        );
        let mut response = format!(
            "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\n\r\n",
            gzip.len()
        )
        .into_bytes();
        response.extend(gzip);
        exchange(&mut socket, "GET /next", &response);
        assert!(start.elapsed() >= Duration::from_millis(90));
        let mut response = format!("HTTP/1.1 200 OK\r\nContent-Encoding: deflate\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n", deflate.len()).into_bytes();
        response.extend(deflate);
        response.extend(b"\r\n0\r\n\r\n");
        exchange(&mut socket, "GET /zlib", &response);
        exchange(
            &mut socket,
            "POST /write",
            b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\n\r\n",
        );
        exchange(
            &mut socket,
            "GET /loop",
            b"HTTP/1.1 307 Again\r\nLocation: /loop\r\nContent-Length: 0\r\n\r\n",
        );
        exchange(
            &mut socket,
            "POST /form",
            b"HTTP/1.1 303 Found\r\nLocation: /thanks\r\nContent-Length: 0\r\n\r\n",
        );
        exchange(&mut socket, "GET /thanks", empty);
        exchange(
            &mut socket,
            "PUT /before",
            b"HTTP/1.1 307 Found\r\nLocation: /after\r\nContent-Length: 0\r\n\r\n",
        );
        exchange(&mut socket, "PUT /after", empty);
        let port = other.local_addr().unwrap().port();
        let redirect = format!("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port}/external\r\nContent-Length: 0\r\n\r\n");
        exchange(&mut socket, "GET /cross", redirect.as_bytes());
        let (mut remote, _) = other.accept().unwrap();
        exchange(&mut remote, "GET /external", empty);
        exchange(
            &mut socket,
            "GET /slow",
            b"HTTP/1.1 502 Busy\r\nContent-Length: 0\r\n\r\n",
        );
    }
}

#[test]
fn builds_and_sends_http_requests() {
    let scratch = Scratch::new("http_builder");
    let source = scratch.path().join("main.tn");
    let compiler =
        std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    for flags in [
        network_profiles::flags(false, "-O0"),
        network_profiles::flags(true, "-O2"),
    ] {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let other = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let other_port = other.local_addr().unwrap().port();
        let port = listener.local_addr().unwrap().port();
        std::fs::write(
            &source,
            include_str!("http_builder_cases.tn")
                .replace(":PORT/", &format!(":{port}/"))
                .replace(":OTHER/", &format!(":{other_port}/")),
        )
        .unwrap();
        let exe = scratch.path().join("builder.exe");
        let build = Command::new(&compiler)
            .arg("build")
            .args(flags)
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let server = std::thread::spawn(move || serve(listener, other));
        let result = Command::new(&exe).output().unwrap();
        assert!(result.status.success(), "{flags:?}: {result:?}");
        server.join().unwrap();
    }
}
