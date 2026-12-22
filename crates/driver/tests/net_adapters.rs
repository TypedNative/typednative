//! Public split halves implement the alloc.io adapters under GC and --no-gc.
//! All source data and FIN are queued before draining; no TypedNative threads are needed.
mod network_profiles;

use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

const PREFIX: &str = r#"import std.context;
import std.net;
import core.io as cio;
import alloc.io as aio;
import alloc.array;

function payload(): alloc.array.Array<u8> {
    let data = alloc.array.Array<u8>.new();
    let i: usize = 0;
    while (i < 1027) {
        let byte = try try_cast<u8>(i % 251) else { return data; };
        data.push(byte);
        i = i + 1;
    }
    return data;
}
function matches_payload(read data: alloc.array.Array<u8>, offset: usize): bool {
    if (data.len() != 1027 - offset) { return false; }
    let view = data.slice(); let i: usize = 0;
    while (i < data.len()) {
        let expected = try try_cast<u8>((i + offset) % 251) else { return false; };
        if (view[i] != expected) { return false; }
        i = i + 1;
    }
    return true;
}
"#;

const SETUP: &str = r#"
    let listener = try authority.listen(std.net.SocketAddr.loopback_v4(0), 8) else { println("listen-error"); return; };
    let bound = try listener.local_addr() else { println("addr-error"); return; };
    let client = try authority.connect(bound) else { println("connect-error"); return; };
    let server = try listener.accept() else { println("accept-error"); return; };
    let data = payload();
    let sent = try cio.write_all<std.net.TcpStream, std.net.NetError>(write server, data.slice()) else { println("prepare-error"); return; };
    let fin = try server.shutdown_write() else { println("fin-error"); return; };
    let parts = try client.split() else { println("split-error"); return; };
    let reader = try parts.take_reader() else { println("reader-error"); return; };
    let writer = try parts.take_writer() else { println("writer-error"); return; };
"#;

const READ_TO_END: &str = r#"
    let closed = try writer.close() else { println("writer-close-error"); return; };
    let received = try aio.read_to_end<std.net.TcpReadHalf, std.net.NetError>(write reader, cio.ByteLimit.Unlimited) else { println("read-to-end-error"); return; };
    println("read_to_end"); println(received.len()); println(matches_payload(received, 0));
    let write scratch = payload();
    println(try reader.read_bytes(write scratch.slice_mut()) else { println("reader-eof-error"); return; });
    println(try server.read_bytes(write scratch.slice_mut()) else { println("server-eof-error"); return; });
    let done = try reader.close() else { println("reader-close-error"); return; };
    let end = try server.close() else { println("server-close-error"); return; };
"#;

const BUFFERED: &str = r#"
    let closed = try writer.close() else { println("writer-close-error"); return; };
    let write buffered = try aio.BufReader<std.net.TcpReadHalf, std.net.NetError>.new(reader, 7) else { println("bufreader-new-error"); return; };
    let write first = alloc.array.Array<u8>.new(); first.push(255);
    println("BufReader");
    println(try buffered.read_bytes(write first.slice_mut()) else { println("buffered-first-error"); return; });
    println(first.slice()[0]);
    let received = try aio.read_to_end<aio.BufReader<std.net.TcpReadHalf, std.net.NetError>, std.net.NetError>(write buffered, cio.ByteLimit.Unlimited) else { println("buffered-drain-error"); return; };
    println(received.len()); println(matches_payload(received, 1));
    println(try buffered.read_bytes(write first.slice_mut()) else { println("buffered-eof-error"); return; });
    println(try server.read_bytes(write first.slice_mut()) else { println("server-eof-error"); return; });
    let end = try server.close() else { println("server-close-error"); return; };
    // buffered owns and drops the read half after consuming the queued FIN.
"#;

const COPY_TO: &str = r#"
    println("copy_to");
    println(try aio.copy_to<std.net.TcpReadHalf, std.net.TcpWriteHalf, std.net.NetError, std.net.NetError>(write reader, write writer, cio.ByteLimit.Unlimited) else { println("copy-error"); return; });
    let flushed = try writer.flush() else { println("flush-error"); return; };
    let closed = try writer.close() else { println("writer-close-error"); return; };
    let received = try aio.read_to_end<std.net.TcpStream, std.net.NetError>(write server, cio.ByteLimit.Unlimited) else { println("copy-reply-error"); return; };
    println(received.len()); println(matches_payload(received, 0));
    let write scratch = payload();
    println(try reader.read_bytes(write scratch.slice_mut()) else { println("reader-eof-error"); return; });
    println(try server.read_bytes(write scratch.slice_mut()) else { println("server-eof-error"); return; });
    let done = try reader.close() else { println("reader-close-error"); return; };
    let end = try server.close() else { println("server-close-error"); return; };
"#;

fn program() -> String {
    let mut source = PREFIX.to_owned();
    for (name, body) in [
        ("test_read_to_end", READ_TO_END),
        ("test_buffered", BUFFERED),
        ("test_copy_to", COPY_TO),
    ] {
        source.push_str(&format!(
            "\nfunction {name}(read authority: std.net.NetAuthority): void {{\n{SETUP}{body}\n}}\n"
        ));
    }
    source.push_str(
        r#"
function main(ctx: std.context.ProcessContext): void {
    println(std.net.TcpReadHalf.ThreadTransferable);
    println(std.net.TcpReadHalf.ThreadShareable);
    println(std.net.TcpWriteHalf.ThreadTransferable);
    println(std.net.TcpWriteHalf.ThreadShareable);
    test_read_to_end(ctx.net);
    test_buffered(ctx.net);
    test_copy_to(ctx.net);
    println("done");
}
"#,
    );
    source
}

fn bounded_output(command: &mut Command, timeout: Duration) -> Output {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start subprocess");
    let start = Instant::now();
    loop {
        if child.try_wait().expect("poll subprocess").is_some() {
            return child.wait_with_output().expect("collect subprocess");
        }
        if start.elapsed() >= timeout {
            let _ = child.kill();
            let out = child.wait_with_output().expect("reap timed-out subprocess");
            panic!(
                "{command:?} exceeded {timeout:?}:\n{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn check_adapters(no_gc: bool) {
    if !Command::new("clang")
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success())
    {
        eprintln!("skipped: clang is required");
        return;
    }
    let scratch = Scratch::new(if no_gc {
        "tn_net_adapters_no_gc"
    } else {
        "tn_net_adapters_gc"
    });
    let source = scratch.path().join("adapters.tn");
    let exe = scratch.path().join(if cfg!(windows) {
        "adapters.exe"
    } else {
        "adapters"
    });
    std::fs::write(&source, program()).expect("write TypedNative adapter program");
    let tn = std::env::var_os("TN_TEST_TN")
        .map(PathBuf::from)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    let mut build = Command::new(tn);
    build.arg("build").arg(&source).arg("-o").arg(&exe);
    build.args(network_profiles::flags(no_gc, "-O0"));
    let built = bounded_output(&mut build, Duration::from_secs(90));
    assert!(
        built.status.success(),
        "no_gc={no_gc}, build failed:\n{}\n{}",
        String::from_utf8_lossy(&built.stdout),
        String::from_utf8_lossy(&built.stderr)
    );
    let out = bounded_output(&mut Command::new(&exe), Duration::from_secs(15));
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    eprintln!("no_gc={no_gc}:\n{stdout}");
    assert!(
        out.status.success(),
        "no_gc={no_gc}, program failed ({}):\n{stdout}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        stdout,
        concat!(
            "true\nfalse\ntrue\nfalse\n",
            "read_to_end\n1027\ntrue\n0\n0\n",
            "BufReader\n1\n0\n1026\ntrue\n0\n0\n",
            "copy_to\n1027\n1027\ntrue\n0\n0\ndone\n"
        ),
        "no_gc={no_gc}"
    );
}

#[test]
fn split_halves_compose_with_alloc_io_gc() {
    check_adapters(false);
}

#[test]
fn split_halves_compose_with_alloc_io_no_gc() {
    check_adapters(true);
}
