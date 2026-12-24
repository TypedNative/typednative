mod network_profiles;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::time::Duration;
use test_support::scratch::Scratch;

fn head(socket: &mut TcpStream) -> String {
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut bytes = Vec::new();
    while !bytes.ends_with(b"\r\n\r\n") {
        let mut byte = [0; 1];
        socket.read_exact(&mut byte).unwrap();
        bytes.push(byte[0]);
        assert!(bytes.len() < 16384);
    }
    String::from_utf8(bytes).unwrap()
}

fn serve(listener: TcpListener) {
    for _ in 0..2 {
        let (mut socket, _) = listener.accept().unwrap();
        let text = head(&mut socket);
        assert!(
            text.starts_with("GET http://example.test:8080/test?q=1 HTTP/1.1\r\n"),
            "{text}"
        );
        assert!(text.contains("\r\nHost: example.test:8080\r\n"));
        assert!(text.contains("\r\nProxy-Authorization: Basic Zm9vOmJhcg==\r\n"));
        socket
            .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
            .unwrap();
    }
    for _ in 0..2 {
        let (mut socket, _) = listener.accept().unwrap();
        let initial = head(&mut socket);
        assert!(initial.starts_with("GET http://example.test/item HTTP/1.1"));
        assert!(!initial.contains("If-None-Match"));
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nETag: \"item\"\r\n\r\nabc")
            .unwrap();
        assert!(head(&mut socket).contains("If-None-Match: \"item\"\r\n"));
        socket
            .write_all(b"HTTP/1.1 304 Not Modified\r\nCache-Control: no-store\r\n\r\n")
            .unwrap();
        assert!(!head(&mut socket).contains("If-None-Match"));
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nConnection: close\r\n\r\nx")
            .unwrap();
    }
    let (mut first, _) = listener.accept().unwrap();
    assert!(!head(&mut first).contains("If-Modified-Since"));
    first.write_all(b"HTTP/1.1 200 OK\r\nLast-Modified: Wed, 21 Oct 2015 07:28:00 GMT\r\nContent-Length: 1\r\nConnection: close\r\n\r\ny").unwrap();
    let (mut second, _) = listener.accept().unwrap();
    assert!(head(&mut second).contains("If-Modified-Since: Wed, 21 Oct 2015 07:28:00 GMT\r\n"));
    second
        .write_all(b"HTTP/1.1 304 Not Modified\r\nConnection: close\r\n\r\n")
        .unwrap();
    for (path, expected, answer) in [
        ("guarded", "", "407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm=\"test\"\r\nContent-Length: 0"),
        ("guarded", "Proxy-Authorization: Basic YTpi", "204 No Content"),
        ("v", "Accept-Language: pt", "200 OK\r\nVary: ACCEPT-Language\r\nCache-Control: max-age=60\r\nContent-Length: 1"),
        ("v", "accept-language: en", "200 OK\r\nVary: Accept-Language\r\nCache-Control: max-age=60\r\nContent-Length: 1"),
        ("age", "GET ", "200 OK\r\nETag: \"old\"\r\nAge: 90\r\nCache-Control: max-age=60\r\nContent-Length: 1"),
        ("age", "If-None-Match: \"old\"", "304 Not Modified\r\nAge: 0\r\nCache-Control: max-age=60"),
        ("v", "accept-language: en", "200 OK\r\nVary: Accept-Language\r\nCache-Control: max-age=60\r\nContent-Length: 1"),
        ("v", "Accept-Language: fr", "200 OK\r\nVary: Accept-Language\r\nCache-Control: max-age=60\r\nContent-Length: 1"),
        ("v", "PUT ", "204 No Content"),
        ("v", "GET ", "200 OK\r\nVary: *\r\nContent-Length: 1")
    ] {
        let (mut peer,_) = listener.accept().unwrap();
        let h=head(&mut peer);
        assert!(h.contains(&format!("http://example.test/{path} ")) && h.contains(expected),"{h}");
        if expected.is_empty(){assert!(!h.contains("Proxy-Authorization"));}
        if expected=="PUT " {let mut b=[0];peer.read_exact(&mut b).unwrap();assert_eq!(b,[b'x']);}
        let data=if answer.starts_with("200"){match expected{"Accept-Language: pt"=>"p","accept-language: en"=>"e",_=>"z"}}else{""};
        write!(peer,"HTTP/1.1 {answer}\r\nConnection: close\r\n\r\n{data}").unwrap();
    }
}

#[test]
fn managed_http_policies() {
    for flags in [
        network_profiles::flags(false, "-O0"),
        network_profiles::flags(true, "-O2"),
    ] {
        run_policies(flags);
    }
}
fn run_policies(flags: &[&str]) {
    let scratch = Scratch::new("http_policies");
    let compiler =
        std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let source = scratch.path().join("main.tn");
    let exe = scratch.path().join("client.exe");
    std::fs::write(
        &source,
        include_str!("http_policies.tn").replace(
            ":PORT",
            &format!(":{}", listener.local_addr().unwrap().port()),
        ),
    )
    .unwrap();
    let build = Command::new(compiler)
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
    let server = std::thread::spawn(move || serve(listener));
    use std::io::{BufRead, BufReader};
    let mut child = Command::new(exe)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let port: u16 = line
        .trim()
        .parse()
        .unwrap_or_else(|_| panic!("server failed: {:?}", child.wait()));
    for pass in 0..2 {
        for (method, path, extra, code, body) in [
            ("GET", "/hello?q=1", "", 200, "hello"),
            ("GET", "/users/42?q=1", "", 200, "user"),
            ("GET", "/users/me", "", 200, "hello"),
            (
                "GET",
                "/hello",
                "X-Async: 1\r\n",
                if pass == 1 { 401 } else { 200 },
                if pass == 1 { "async" } else { "hello" },
            ),
            ("GET", "/unknown", "", 404, "Not Found"),
            (
                "POST",
                "/hello",
                "Content-Length: 0\r\n",
                405,
                "Method Not Allowed",
            ),
            ("GET", "/hello", "X-Block: 1\r\n", 403, "blocked"),
        ]
        .into_iter()
        .chain(
            [
                ("GET", "/async/42?test", "", 200, "user"),
                ("GET", "/async/42", "X-Async: 1\r\n", 401, "async"),
            ]
            .into_iter()
            .filter(|_| pass == 1),
        ) {
            let mut socket = TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(
                socket,
                "{method} {path} HTTP/1.1\r\nHost: localhost\r\n{extra}Connection: close\r\n\r\n"
            )
            .unwrap();
            let response = head(&mut socket);
            assert!(
                response.starts_with(&format!("HTTP/1.1 {code} ")),
                "{response}"
            );
            if code == 405 {
                assert!(response.contains("Allow: GET"));
            }
            let mut data = vec![0; body.len()];
            socket.read_exact(&mut data).unwrap();
            assert_eq!(data, body.as_bytes());
        }
    }
    let mut cancel = TcpStream::connect(("127.0.0.1", port)).unwrap();
    cancel.write_all(b"GET /async/42 HTTP/1.1\r\nHost: localhost\r\nX-Cancel: 1\r\nConnection: close\r\n\r\n").unwrap();
    assert!(child.wait().unwrap().success());
    server.join().unwrap();
}
