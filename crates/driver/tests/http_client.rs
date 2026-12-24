//! HTTP client framing and deadline checks over actual loopback TCP.
mod network_profiles;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

fn accept_bounded(listener: &TcpListener) -> TcpStream {
    listener.set_nonblocking(true).unwrap();
    let wait = Instant::now();
    let socket: TcpStream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(wait.elapsed() < Duration::from_secs(5), "no connection");
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(error) => panic!("accept failed: {error}"),
        }
    };
    socket.set_nonblocking(false).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    socket
        .set_write_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    socket
}

fn serve(listener: TcpListener, case: u16) {
    if case == 40 {
        serve_parallel_pool(&listener);
        return;
    }
    let mut socket = accept_bounded(&listener);
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        socket.read_exact(&mut byte).unwrap_or_else(|error| {
            panic!(
                "case {case}: reading request head at byte {}: {error}",
                request.len()
            )
        });
        request.push(byte[0]);
        assert!(request.len() < 512);
    }
    if matches!(case, 39 | 41 | 42) {
        let host = format!("127.0.0.1:{}", socket.local_addr().unwrap().port());
        assert_eq!(
            request,
            format!("GET /one HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes()
        );
        socket
            .write_all(b"HTTP/1.1 204 No Content\r\n\r\n")
            .unwrap();
        if matches!(case, 41 | 42) {
            let mut end = [0];
            assert_eq!(socket.read(&mut end).unwrap(), 0);
            return;
        }
        let expected = format!("GET /two HTTP/1.1\r\nHost: {host}\r\n\r\n");
        let mut next = vec![0; expected.len()];
        socket.read_exact(&mut next).unwrap();
        assert_eq!(next, expected.as_bytes());
        socket
            .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
            .unwrap();
        let mut end = [0];
        assert_eq!(socket.read(&mut end).unwrap(), 0);
        return;
    }
    if (44..=48).contains(&case) {
        let port = socket.local_addr().unwrap().port();
        let expected = format!(
            "GET /demo?encoded=%2f HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n\r\n"
        );
        assert_eq!(request, expected.as_bytes());
        let response: &[u8] = match case {
            44 | 45 => b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nA\x00\r\n1\r\n\xff\r\n0\r\n\r\n",
            46 => b"HTTP/1.1 204 No Content\r\n\r\n",
            47 => b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nabc",
            _ => b"HTTP/1.1 404 Missing\r\nContent-Length: 4097\r\n\r\n",
        };
        socket.write_all(response).unwrap();
        if case == 48 {
            socket.write_all(&[42; 4097]).unwrap();
        }
        return;
    }
    if case >= 33 {
        serve_persistent(socket, case, &request);
        return;
    }
    if (28..=30).contains(&case) {
        let port = socket.local_addr().unwrap().port();
        let (method, framing, length) = match case {
            29 => ("HEAD", "", 999),
            30 => ("PATCH", "Content-Length: 2\r\n", 0),
            _ => ("MiXeD-PROPFIND", "", 0),
        };
        assert_eq!(request, format!("{method} /demo?encoded=%2f HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n{framing}\r\n").as_bytes());
        if case == 30 {
            let mut bytes = [0; 2];
            socket.read_exact(&mut bytes).unwrap();
            assert_eq!(bytes, [0, 255]);
        }
        socket
            .write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\n").as_bytes())
            .unwrap();
        if case == 29 {
            let mut byte = [0];
            assert_eq!(socket.read(&mut byte).unwrap(), 0);
        }
        return;
    }
    if (25..=27).contains(&case) {
        let host = if case == 25 { "127.0.0.1" } else { "localhost" };
        let port = socket.local_addr().unwrap().port();
        let (method, framing) = if case == 27 {
            ("POST", "Content-Length: 3\r\n")
        } else {
            ("GET", "")
        };
        assert_eq!(request, format!("{method} /demo?encoded=%2f HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n{framing}\r\n").as_bytes());
        if case == 27 {
            let mut bytes = [0; 3];
            socket.read_exact(&mut bytes).unwrap();
            assert_eq!(bytes, [1, 2, 3]);
        }
        socket
            .write_all(b"HTTP/1.1 204 No Content\r\n\r\n")
            .unwrap();
        return;
    }
    if case >= 12 {
        serve_upload(socket, case, &request);
        return;
    }
    let expected = if case == 2 { "HEAD" } else { "GET" };
    assert_eq!(
        request,
        format!("{expected} /demo HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .as_bytes()
    );
    match case {
        0 | 6 => socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nWikipedia")
            .unwrap(),
        1 => {
            for part in [
                &b"HTTP/1.1 103 Early Hints\r\nLink: </static>\r\n\r\nHTTP/1.1 200 OK\r\nTrans"[..],
                b"fer-Encoding: Chunked\r",
                b"\nSet-Cookie: a=b\r\nset-cookie: c=\xff\r\n\r\n4; foo=\"a;b\"\r\nWi",
                b"ki\r\n5\r\npedia\r\n0\r\nX-Final: yes\r\n\r\n",
            ] {
                socket.write_all(part).unwrap();
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        2 => socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 999\r\n\r\n")
            .unwrap(),
        3 => socket
            .write_all(format!("HTTP/1.1 200 OK\r\nX: {}\r\n\r\n", "x".repeat(110)).as_bytes())
            .unwrap(),
        4 => socket
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\nTransfer-Encoding: chunked\r\n\r\n",
            )
            .unwrap(),
        5 => socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nWiki")
            .unwrap(),
        7 => {
            // Each separate wait is below the request's budget. Their sum exceeds it.
            std::thread::sleep(Duration::from_millis(300));
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\n")
                .unwrap();
            std::thread::sleep(Duration::from_millis(550));
            let _ = socket.write_all(b"Wikipedia");
        }
        8 => {
            // Keep the head pending until the client closes after its deadline.
            let mut unexpected = [0];
            assert_eq!(socket.read(&mut unexpected).unwrap(), 0);
        }
        10 => socket
            .write_all(b"HTTP/1.0 200 OK\r\nX-Frame: close\r\n\r\nWikipedia")
            .unwrap(),
        11 => socket
            .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nWiki!")
            .unwrap(),
        _ => unreachable!(),
    }
}

fn serve_upload(mut socket: TcpStream, case: u16, request: &[u8]) {
    let method = match case {
        13 => "PUT",
        18 => "GET",
        _ => "POST",
    };
    let framing = match case {
        13 | 17 => "Transfer-Encoding: chunked\r\n",
        18 => "",
        19 => "Content-Length: 0\r\n",
        _ => "Content-Length: 5\r\n",
    };
    let expectation = if case >= 22 {
        "Expect: 100-continue\r\n"
    } else {
        ""
    };
    assert_eq!(
        request,
        format!(
            "{method} /demo HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n{framing}{expectation}Content-Type: application/octet-stream\r\nX-Trace: first\r\nX-Trace: second\r\nX-Empty: \r\n\r\n"
        ).as_bytes()
    );
    if case == 22 {
        socket
            .write_all(
                b"HTTP/1.1 103 Early Hints\r\nLink: </warm>\r\n\r\nHTTP/1.1 100 Continue\r\n\r\n",
            )
            .unwrap();
    } else if case == 23 || case == 24 {
        if case == 23 {
            socket
                .write_all(b"HTTP/1.1 417 Expectation Failed\r\nContent-Length: 0\r\n\r\n")
                .unwrap();
        }
        let mut unexpected = [0];
        assert_eq!(
            socket.read(&mut unexpected).unwrap(),
            0,
            "client sent a body before Continue"
        );
        return;
    }
    if case == 17 {
        // Hold the receive side without draining so the client's writes hit its original deadline.
        std::thread::sleep(Duration::from_millis(550));
        return;
    }
    if case == 15 {
        let mut byte = [0];
        assert_eq!(socket.read(&mut byte).unwrap(), 0);
        return;
    }
    if case == 18 {
        socket
            .write_all(b"HTTP/1.1 204 No Content\r\n\r\n")
            .unwrap();
        return;
    }

    let wanted = match case {
        13 => &b"2\r\n\x00\xff\r\n3\r\nA\r\n\r\n0\r\n\r\n"[..],
        19 => &[][..],
        _ => &b"\x00\xffA\r\n"[..],
    };
    let mut received = vec![0; wanted.len()];
    socket.read_exact(&mut received).unwrap();
    assert_eq!(received, wanted);
    socket
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
        .unwrap();
}

fn serve_parallel_pool(listener: &TcpListener) {
    // Neither request gets a response until both connections are accepted.
    let sockets = [accept_bounded(listener), accept_bounded(listener)];
    let mut seen = [false, false];
    for mut peer in sockets {
        let mut head = Vec::new();
        until_head(&mut peer, &mut head);
        let index = if head.starts_with(b"GET /one HTTP/1.1\r\n") {
            0
        } else {
            assert!(head.starts_with(b"GET /two HTTP/1.1\r\n"), "{head:?}");
            1
        };
        assert!(!seen[index], "{head:?}");
        seen[index] = true;
        let status = if index == 0 {
            "201 Created"
        } else {
            "202 Accepted"
        };
        let reply = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        peer.write_all(reply.as_bytes()).unwrap();
    }
}

fn until_head(peer: &mut TcpStream, head: &mut Vec<u8>) {
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        peer.read_exact(&mut byte).unwrap();
        head.push(byte[0]);
        assert!(head.len() < 512);
    }
}

fn serve_persistent(mut peer: TcpStream, case: u16, first: &[u8]) {
    let host = format!("127.0.0.1:{}", peer.local_addr().unwrap().port());
    assert_eq!(
        first,
        format!("GET /one HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes()
    );
    if case == 38 {
        let mut response = b"HTTP/1.1 200 OK\r\nContent-Length: 4055\r\n\r\n".to_vec();
        response.resize(4097, b'x');
        peer.write_all(&response).unwrap();
        let mut unexpected = [0];
        let end = peer.read(&mut unexpected);
        assert!(
            matches!(end, Ok(0))
                || matches!(end, Err(ref err) if err.kind() == std::io::ErrorKind::ConnectionReset)
        );
        return;
    }
    if case != 33 && case != 37 {
        let response = match case {
            34 => &b"HTTP/1.1 200 OK\r\n\r\nabc"[..],
            35 => &b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc"[..],
            36 => &b"HTTP/1.0 200 OK\r\nContent-Length: 3\r\n\r\nabc"[..],
            _ => unreachable!(),
        };
        peer.write_all(response).unwrap();
        if case == 34 {
            peer.shutdown(std::net::Shutdown::Write).unwrap();
        }
        let mut unexpected = [0];
        assert_eq!(peer.read(&mut unexpected).unwrap(), 0);
        return;
    }
    peer.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\nX-Tail: yes\r\n\r\n").unwrap();
    let expected = format!("HEAD /two HTTP/1.1\r\nHost: {host}\r\n\r\n");
    let mut head = vec![0; expected.len()];
    peer.read_exact(&mut head).unwrap();
    assert_eq!(head, expected.as_bytes());
    if case == 37 {
        peer.write_all(b"HTTP/1.1 200").unwrap();
        peer.shutdown(std::net::Shutdown::Write).unwrap();
        let mut unexpected = [0];
        assert_eq!(peer.read(&mut unexpected).unwrap(), 0);
        return;
    }
    peer.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\n")
        .unwrap();
    let expected = format!("POST /two HTTP/1.1\r\nHost: {host}\r\nContent-Length: 3\r\n\r\nxyz");
    let mut request = vec![0; expected.len()];
    peer.read_exact(&mut request).unwrap();
    assert_eq!(request, expected.as_bytes());
    peer.write_all(b"HTTP/1.1 204 No Content\r\nConnection: other, ClOsE\r\n\r\n")
        .unwrap();
    let mut unexpected = [0];
    assert_eq!(peer.read(&mut unexpected).unwrap(), 0);
}

fn run(exe: &Path, asynchronous: bool, case: u16) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = if matches!(case, 9 | 16 | 20 | 21 | 31 | 32 | 43) {
        drop(listener);
        None
    } else {
        Some(std::thread::spawn(move || serve(listener, case)))
    };
    let output = Command::new(exe)
        .env("TN_HTTP_PORT", port.to_string())
        .env("TN_HTTP_ONE", format!("http://127.0.0.1:{port}/one"))
        .env("TN_HTTP_TWO", format!("http://127.0.0.1:{port}/two"))
        .env(
            "TN_HTTP_URL",
            format!(
                "http://{}:{port}/demo?encoded=%2f#client-only",
                if case == 25 { "127.0.0.1" } else { "LOCALHOST" }
            ),
        )
        .env(
            "TN_HTTP_CASE",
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
fn streams_http_responses_and_honors_the_request_budget() {
    let scratch = Scratch::new("http_client");
    let source = scratch.path().join("main.tn");
    std::fs::write(&source, include_str!("http_client_cases.tn")).unwrap();
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    for options in [
        network_profiles::flags(false, "-O0"),
        network_profiles::flags(true, "-O2"),
    ] {
        let exe = scratch.path().join(if !options.contains(&"--no-gc") {
            "http.exe"
        } else {
            "http-no-gc.exe"
        });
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
            for case in 0..40 {
                run(&exe, asynchronous, case);
            }
            run(&exe, asynchronous, 41);
            run(&exe, asynchronous, 42);
            for case in 43..=48 {
                run(&exe, asynchronous, case);
            }
        }
        run(&exe, true, 40);
    }
}
