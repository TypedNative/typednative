mod network_profiles;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::time::Duration;
use test_support::scratch::Scratch;

fn receive(s: &mut TcpStream, request: &str, cookie: Option<&str>) -> (String, Vec<u8>) {
    let mut bytes = Vec::new();
    while !bytes.ends_with(b"\r\n\r\n") {
        let mut byte = [0; 1];
        s.read_exact(&mut byte).unwrap();
        bytes.push(byte[0]);
        assert!(bytes.len() < 16384);
    }
    let head = String::from_utf8(bytes).unwrap();
    assert!(
        head.starts_with(&format!("{request} HTTP/1.1\r\n")),
        "{head}"
    );
    let cookies: Vec<_> = head
        .lines()
        .filter_map(|s| s.strip_prefix("Cookie: "))
        .collect();
    assert_eq!(cookies, cookie.into_iter().collect::<Vec<_>>(), "{head}");
    let length = head
        .lines()
        .find_map(|line| line.strip_prefix("Content-Length: "))
        .map(|s| s.parse::<usize>().unwrap())
        .unwrap_or_default();
    assert!(length < 300000);
    let mut data = vec![0; length];
    s.read_exact(&mut data).unwrap();
    (head, data)
}

fn serve(listener: TcpListener, data: Vec<u8>) {
    for _ in 0..2 {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        assert_eq!(receive(&mut socket, "PUT /start", None).1, data);
        socket.write_all(b"HTTP/1.1 307 Redirect\r\nLocation: /save/file\r\nSet-Cookie: session=one; Path=/; HttpOnly\r\nSet-Cookie: scoped=yes; Path=/save\r\nSet-Cookie: bad=1; Domain=other.test\r\nSet-Cookie: tls=1; Secure\r\nContent-Length: 0\r\n\r\n").unwrap();
        for status in ["503 Busy", "204 No Content"] {
            assert_eq!(
                receive(
                    &mut socket,
                    "PUT /save/file",
                    Some("scoped=yes; session=one")
                )
                .1,
                data
            );
            if status.starts_with("503") {
                socket
                    .write_all(b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\n\r\n")
                    .unwrap();
            } else {
                socket
                    .write_all(
                        b"HTTP/1.1 204 No Content\r\nSet-Cookie: session=two; Path=/\r\n\r\n",
                    )
                    .unwrap();
            }
        }
        let (head, body) = receive(
            &mut socket,
            "POST /save/form",
            Some("scoped=yes; session=two"),
        );
        let boundary = head
            .lines()
            .find_map(|line| line.strip_prefix("Content-Type: multipart/form-data; boundary="))
            .unwrap();
        assert_eq!(boundary.len(), 48);
        let mut expected = format!("--{boundary}\r\nContent-Disposition: form-data; name=\"title\"\r\n\r\nTypedNative\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"attachment\"; filename=\"a\\\"b.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes();
        expected.extend_from_slice(&data);
        expected.extend_from_slice(format!("\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"tail\"\r\n\r\nok\r\n--{boundary}--\r\n").as_bytes());
        assert_eq!(body.len(), expected.len());
        assert!(body == expected);
        socket
            .write_all(
                b"HTTP/1.1 204 No Content\r\nSet-Cookie: session=; Max-Age=0; Path=/\r\n\r\n",
            )
            .unwrap();
        receive(&mut socket, "GET /other", None);
        socket
            .write_all(b"HTTP/1.1 204 No Content\r\nSet-Cookie: persist=1; Path=/\r\n\r\n")
            .unwrap();
        assert!(receive(&mut socket, "PUT /save/empty", None).1.is_empty());
        socket
            .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
            .unwrap();
    }
}

#[test]
fn cookies_and_streamed_files_follow_redirects_and_retry() {
    let scratch = Scratch::new("http_upload");
    let compiler =
        std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    for flags in [
        network_profiles::flags(false, "-O0"),
        network_profiles::flags(true, "-O2"),
    ] {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let source = scratch.path().join("main.tn");
        std::fs::write(
            &source,
            include_str!("http_upload_cases.tn").replace(":PORT/", &format!(":{port}/")),
        )
        .unwrap();
        let data: Vec<u8> = (0..196625).map(|i| i as u8).collect();
        std::fs::write(scratch.path().join("data.bin"), &data).unwrap();
        std::fs::write(scratch.path().join("empty.bin"), []).unwrap();
        let exe = scratch.path().join("upload.exe");
        let result = Command::new(&compiler)
            .arg("build")
            .args(flags)
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let server = std::thread::spawn(move || serve(listener, data));
        let result = Command::new(exe).arg(scratch.path()).output().unwrap();
        assert!(result.status.success(), "{flags:?}: {result:?}");
        server.join().unwrap();
    }
}
