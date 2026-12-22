mod network_profiles;

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;
const PROGRAM: &str = r#"import std.context;
import std.net;
import std.time;
import core.io;
import core.cancellation;
import alloc.array;
function buf(): alloc.array.Array<u8> { let b = alloc.array.Array<u8>.new(); b.push(9); b.push(8); return b; }
function reader_only(move stream: std.net.TcpStream): Result<std.net.TcpReadHalf, std.net.NetError> {
    let parts = try stream.split() else (let e) { return Err(e); };
    return parts.take_reader();
}
function main(ctx: std.context.ProcessContext): void {
    println(std.net.TcpReadHalf.ThreadTransferable); println(std.net.TcpReadHalf.ThreadShareable);
    println(std.net.TcpWriteHalf.ThreadTransferable); println(std.net.TcpWriteHalf.ThreadShareable);
    let listener = try ctx.net.listen(std.net.SocketAddr.loopback_v4(0), 8) else { return; };
    let addr = try listener.local_addr() else { return; };
    let client = try ctx.net.connect(addr) else { return; }; let server = try listener.accept() else { return; };
    let parts = try client.split() else { println("split-error"); return; };
    let reader = try parts.take_reader() else { return; };
    let writer = try parts.take_writer() else { return; };
    match (parts.take_reader()) { Err(.InvalidState) => { println("reader-once"); }, _ => { println("bad-reader-twice"); } }
    match (parts.take_writer()) { Err(.InvalidState) => { println("writer-once"); }, _ => { println("bad-writer-twice"); } }
    let data = buf(); let write inbox = buf();
    println(try writer.write_bytes(data.slice()) else { return; });
    println(try server.read_bytes(write inbox.slice_mut()) else { return; });
    println(try server.write_bytes(data.slice()) else { return; });
    println(try reader.read_bytes(write inbox.slice_mut()) else { return; });
    let token = core.cancellation.CancelToken.signaled(); token.cancel();
    match (reader.read_cancellable(write inbox.slice_mut(), token, std.time.Deadline.never())) { Err(.Cancelled) => { println("cancel-reader"); }, _ => { println("bad-cancel"); } }
    println(try writer.write_bytes(data.slice()) else { return; });
    println(try server.read_bytes(write inbox.slice_mut()) else { return; });
    let finished = try writer.close() else { return; };
    println(try server.read_bytes(write inbox.slice_mut()) else { return; });
    println(try server.write_bytes(data.slice()) else { return; });
    println(try reader.read_bytes(write inbox.slice_mut()) else { return; });
    let read_done = try reader.close() else { return; };
    let c2 = try ctx.net.connect(addr) else { return; }; let s2 = try listener.accept() else { return; };
    let stop2 = try s2.shutdown_write() else { return; };
    let close2 = try c2.close_gracefully(std.time.Deadline.after(std.time.Duration(100000000))) else { println("graceful-error"); return; }; println("graceful");
    let c3 = try ctx.net.connect(addr) else { return; }; let s3 = try listener.accept() else { return; };
    match (c3.close_gracefully(std.time.Deadline.after(std.time.Duration(30000000)))) { Err(.TimedOut) => { println("bounded-close"); }, _ => { println("bad-close"); } }
    println(try s3.read_bytes(write inbox.slice_mut()) else { return; });
    let c4 = try ctx.net.connect(addr) else { return; }; let s4 = try listener.accept() else { return; };
    match (c4.close_gracefully_cancellable(token, std.time.Deadline.never())) { Err(.Cancelled) => { println("cancel-close"); }, _ => { println("bad-close-cancel"); } }
    println(try s4.read_bytes(write inbox.slice_mut()) else { return; });
    let c5 = try ctx.net.connect(addr) else { return; }; let s5 = try listener.accept() else { return; };
    { let untouched = try c5.split() else { return; }; }
    println(try s5.read_bytes(write inbox.slice_mut()) else { return; });
    let c6 = try ctx.net.connect(addr) else { return; }; let s6 = try listener.accept() else { return; };
    let r6 = try reader_only(c6) else { return; };
    println(try s6.read_bytes(write inbox.slice_mut()) else { return; });
    println(try s6.write_bytes(data.slice()) else { return; });
    println(try r6.read_bytes(write inbox.slice_mut()) else { return; });
}
"#;
#[test]
fn split_halves_and_graceful_close_preserve_ownership() {
    if !Command::new("clang")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return;
    }
    let scratch = Scratch::new("tn_net_split");
    let src = scratch.path().join("split.tn");
    std::fs::write(&src, PROGRAM).unwrap();
    let exe = scratch
        .path()
        .join(if cfg!(windows) { "split.exe" } else { "split" });
    let tn = std::env::var_os("TN_TEST_TN")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    for no_gc in [false, true] {
        let mut cmd = Command::new(&tn);
        cmd.arg("build").arg(&src).arg("-o").arg(&exe);
        cmd.args(network_profiles::flags(no_gc, "-O0"));
        let built = cmd.output().unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        let out = run_bounded(Command::new(&exe));
        assert!(
            out.status.success(),
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout).replace("\r\n","\n"),"true\nfalse\ntrue\nfalse\nreader-once\nwriter-once\n2\n2\n2\n2\ncancel-reader\n2\n2\n0\n2\n2\ngraceful\nbounded-close\n0\ncancel-close\n0\n0\n0\n2\n2\n","no_gc={no_gc}");
    }
}

fn run_bounded(mut command: Command) -> std::process::Output {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(30) {
            child.kill().unwrap();
            let out = child.wait_with_output().unwrap();
            panic!(
                "network program stalled: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    child.wait_with_output().unwrap()
}
