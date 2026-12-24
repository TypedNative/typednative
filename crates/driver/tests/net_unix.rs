mod network_profiles;

use std::process::Command;
use test_support::scratch::Scratch;

const PROGRAM: &str = r#"import std.context;
import std.net;
import std.path;
import std.time;
import alloc.array;
import core.cancellation;
async function unix_async(read net: std.net.NetAuthority, read path: std.path.PathSlice, write listener: std.net.UnixListener): void {
    let deadline = std.time.Deadline.after(std.time.Duration(2000000000));
    { let cold = net.connect_unix_async(path); }
    match (await listener.accept_async_until(std.time.Deadline.after(std.time.Duration(30000000)))) {
        Err(.TimedOut) => { println("cold"); }, _ => {}
    }
    let client = try await net.connect_unix_async_until(path, deadline) else { println("async-connect-failed"); return; };
    let peer = try await listener.accept_async_until(deadline) else { println("async-accept-failed"); return; };
    let bytes = alloc.array.Array<u8>.new(); bytes.push(13);
    println(try await client.write_async_until(bytes.slice(), deadline) else { return; });
    let received = alloc.array.Array<u8>.new(); received.push(0);
    let count = try await peer.read_async_until(write received.slice_mut(), deadline) else { return; };
    println(count == 1 && received.slice()[0] == 13);
}
function descriptor_passing(read net: std.net.NetAuthority, read path: std.path.PathSlice, write listener: std.net.UnixListener): void {
    let tunnel = try net.connect_unix(path) else { return; };
    let control = try listener.accept() else { return; };
    let payload = try net.connect_unix(path) else { return; };
    let peer = try listener.accept() else { return; };
    let deadline = std.time.Deadline.after(std.time.Duration(1000000000));
    let sent = tunnel.send_stream_until(std.net.PassedStream.Unix(payload), deadline);
    if (@SUPPORTED@) {
        let delivered = try sent else { println("send-failed"); return; };
        let transfer = try control.receive_stream_until(deadline) else { println("receive-failed"); return; };
        match (move transfer) {
            .Unix(received) => {
                let bytes = alloc.array.Array<u8>.new(); bytes.push(77);
                let count = try received.write_until(bytes.slice(), deadline) else { return; };
                let view = alloc.array.Array<u8>.new(); view.push(0);
                let got = try peer.read_until(write view.slice_mut(), deadline) else { return; };
                println(count == 1 && got == 1 && view.slice()[0] == 77);
            },
            _ => { println("wrong-socket-type"); },
        }
    } else {
        match (sent) { Err(.Unsupported) => { println("passing-unavailable"); }, _ => {} }
        match (control.receive_stream_until(deadline)) { Err(.Unsupported) => { println("receive-unavailable"); }, _ => {} }
        let bytes = alloc.array.Array<u8>.new(); bytes.push(0);
        println(try peer.read_until(write bytes.slice_mut(), deadline) else { return; });
    }
}
function main(ctx: std.context.ProcessContext): void {
    let path = std.path.Path.from_str(@PATH@);
    let relative = std.path.Path.from_str("relative.sock");
    match (ctx.net.listen_unix(relative.as_slice(), 4)) {
        Err(.InvalidInput) => { println("relative-rejected"); }, _ => {}
    }
    let empty = std.net.NetRestrictions.new();
    let restricted = try ctx.net.restrict(empty) else { return; };
    match (restricted.connect_unix(path.as_slice())) {
        Err(.PermissionDenied) => { println("restricted"); }, _ => {}
    }
    let listener = try ctx.net.listen_unix(path.as_slice(), 4) else (let e) { println("listen-failed"); return; };
    match (ctx.net.listen_unix(path.as_slice(), 4)) {
        Err(_) => { println("occupied"); }, _ => {}
    }
    let token = core.cancellation.CancelToken.signaled(); token.cancel();
    match (ctx.net.connect_unix_cancellable(path.as_slice(), token, std.time.Deadline.never())) {
        Err(.Cancelled) => { println("cancelled"); }, _ => {}
    }
    let client = try ctx.net.connect_unix_until(path.as_slice(), std.time.Deadline.after(std.time.Duration(1000000000))) else { println("connect-failed"); return; };
    let peer = try listener.accept_until(std.time.Deadline.after(std.time.Duration(1000000000))) else { println("accept-failed"); return; };
    let bytes = alloc.array.Array<u8>.new(); bytes.push(42);
    println(try client.write_bytes(bytes.slice()) else { return; });
    let received = alloc.array.Array<u8>.new(); received.push(0);
    let read_count = try peer.read_until(write received.slice_mut(), std.time.Deadline.after(std.time.Duration(1000000000))) else { return; };
    println(read_count == 1 && received.slice()[0] == 42);
    let shut = try client.shutdown_write() else { return; };
    println(try peer.read_until(write received.slice_mut(), std.time.Deadline.after(std.time.Duration(1000000000))) else { return; });
    let client_close = try client.close() else { return; };
    let peer_close = try peer.close() else { return; };
    await unix_async(ctx.net, path.as_slice(), write listener);
    descriptor_passing(ctx.net, path.as_slice(), write listener);
    let listener_close = try listener.close() else { return; };
    println("closed");
}
"#;

#[test]
fn unix_stream_roundtrip_permissions_and_ownership() {
    for no_gc in [false, true] {
        // Keep the PID isolation while leaving room for nested release checkouts.
        let scratch = Scratch::new("u");
        let path = scratch.path().join("s");
        assert!(
            path.to_str().unwrap().len() <= 107,
            "socket path exceeds 107 bytes, set TN_TEST_SCRATCH to a shorter directory: {}",
            path.display()
        );
        let source = scratch.path().join("case.tn");
        let exe = scratch
            .path()
            .join(format!("case{}", std::env::consts::EXE_SUFFIX));
        let passing = cfg!(target_os = "linux");
        let program = PROGRAM
            .replace("@PATH@", &format!("{:?}", path.to_str().unwrap()))
            .replace("@SUPPORTED@", if passing { "true" } else { "false" });
        std::fs::write(&source, program).unwrap();
        let compiler =
            std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
        let mut build = Command::new(compiler);
        build.arg("build").arg(&source).arg("-o").arg(&exe);
        build.args(network_profiles::flags(no_gc, "-O0"));
        let output = build.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let output = Command::new(&exe).output().unwrap();
        assert!(
            std::fs::symlink_metadata(&path).is_ok(),
            "close must leave {} in place, stdout={:?}, stderr={:?}",
            path.display(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        std::fs::remove_file(&path).unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n"),
            format!("relative-rejected\nrestricted\noccupied\ncancelled\n1\ntrue\n0\ncold\n1\ntrue\n{}closed\n",
                if passing { "true\n" } else { "passing-unavailable\nreceive-unavailable\n0\n" }),
        );
    }
}
