mod network_profiles;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

fn receive(listener: &TcpListener, line: &str, headers: bool) -> TcpStream {
    let until = Instant::now() + Duration::from_secs(5);
    let mut peer = loop {
        match listener.accept() {
            Ok((peer, _)) => break peer,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < until, "no connection for {line}");
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(e) => panic!("{e}"),
        }
    };
    peer.set_nonblocking(false).unwrap();
    peer.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        peer.read_exact(&mut byte).unwrap();
        head.push(byte[0]);
        assert!(head.len() <= 4096);
    }
    let head = String::from_utf8(head).unwrap();
    assert!(head.starts_with(line), "{head:?}");
    assert!(
        head.contains(&format!(
            "Host: 127.0.0.1:{}\r\n",
            listener.local_addr().unwrap().port()
        )),
        "{head:?}"
    );
    for name in ["Authorization:", "Cookie:", "X-Custom-Secret:"] {
        assert_eq!(head.contains(name), headers, "{head:?}");
    }
    peer
}

fn session(exe: &Path, asynchronous: bool, case: u16) {
    let source = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let other = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    source.set_nonblocking(true).unwrap();
    other.set_nonblocking(true).unwrap();
    let base = source.local_addr().unwrap();
    let destination = other.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        if case != 9 {
            let method = if case == 6 { "HEAD" } else { "GET" };
            let mut first = receive(&source, &format!("{method} /a/start HTTP/1.1\r\n"), true);
            if case == 7 {
                std::thread::sleep(Duration::from_millis(180));
            }
            let location = match case {
                0 | 2 | 7 => "Location: ../last?x=%2f#local\r\n".into(),
                1 => "Location: #different-fragment\r\n".into(),
                3 => "Location: /one\r\nLocation: /two\r\n".into(),
                4 => String::new(),
                5 | 6 => format!("Location: //{destination}/cross\r\n"),
                8 => format!("Location: https://{destination}/cross\r\n"),
                _ => unreachable!(),
            };
            let status = if case == 6 {
                "303 See Other"
            } else {
                "302 Found"
            };
            first
                .write_all(
                    format!("HTTP/1.1 {status}\r\n{location}Content-Length: 0\r\n\r\n").as_bytes(),
                )
                .unwrap();
            drop(first);
            if case == 0 || case == 7 {
                let mut last = receive(&source, "GET /last?x=%2f HTTP/1.1\r\n", true);
                if case == 7 {
                    std::thread::sleep(Duration::from_millis(350));
                }
                let sent = last.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\n*");
                if case == 0 {
                    sent.unwrap();
                }
            }
            if case == 6 {
                let mut cross = receive(&other, "HEAD /cross HTTP/1.1\r\n", false);
                cross.write_all(format!("HTTP/1.1 308 Permanent Redirect\r\nLocation: http://{base}/return\r\nContent-Length: 0\r\n\r\n").as_bytes()).unwrap();
                let mut back = receive(&source, "HEAD /return HTTP/1.1\r\n", false);
                back.write_all(b"HTTP/1.1 204 No Content\r\n\r\n").unwrap();
            }
        }
        (source, other)
    });
    let output = Command::new(exe)
        .env("TN_REDIRECT_URL", format!("http://{base}/a/start"))
        .env(
            "TN_REDIRECT_CASE",
            (case + if asynchronous { 100 } else { 0 }).to_string(),
        )
        .output()
        .unwrap();
    let (source, other) = server.join().unwrap();
    for listener in [source, other] {
        assert!(
            matches!(listener.accept(), Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock),
            "unexpected redirect connection"
        );
    }
    assert!(
        output.status.success(),
        "case={case}, async={asynchronous}, status={}, {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn follows_redirects_under_one_budget_with_origin_bound_headers() {
    let scratch = Scratch::new("http_redirect");
    let source = scratch.join("main.tn");
    std::fs::write(&source, include_str!("http_redirect_cases.tn")).unwrap();
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    for (args, name) in [
        (network_profiles::flags(false, "-O0"), "redirect.exe"),
        (network_profiles::flags(true, "-O2"), "redirect-no-gc.exe"),
    ] {
        let exe = scratch.join(name);
        let built = Command::new(&tn)
            .arg("build")
            .args(args)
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
        for async_mode in [false, true] {
            for case in 0..10 {
                session(&exe, async_mode, case);
            }
        }
    }
}
