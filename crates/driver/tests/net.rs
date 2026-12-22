//! Phase 51 rev 39, section 2.25: `std.net` end to end - a TypedNative program parses addresses, listens
//! on loopback, connects, accepts, exchanges bytes, times out, is cancelled by a token and reaches the
//! end of the stream. One thread: loopback completes a connect through the listen backlog, so no helper
//! thread is needed. The bridge itself is covered by `crates/runtime-c/tests/net.rs`.
//!
//! Skipped when `clang` is not on `PATH`.

mod network_profiles;

use std::path::{Path, PathBuf};
use std::process::Command;
use test_support::scratch::Scratch;

const PROGRAM: &str = r#"import std.context;
import std.net;
import std.time;
import core.cancellation;
import core.io;
import alloc.array;

function code(read e: std.net.NetError): i64 {
    match (e) {
        .InvalidInput => { return 1; },
        .InvalidState => { return 2; },
        .AddressInUse => { return 3; },
        .AddressNotAvailable => { return 4; },
        .ConnectionRefused => { return 5; },
        .ConnectionReset => { return 6; },
        .ConnectionAborted => { return 7; },
        .NotConnected => { return 8; },
        .TimedOut => { return 9; },
        .Cancelled => { return 10; },
        .HostUnreachable => { return 11; },
        .NetworkUnreachable => { return 12; },
        .PermissionDenied => { return 13; },
        .MessageTooLarge => { return 14; },
        .Unsupported => { return 15; },
        .Other(_) => { return 99; },
    }
}

// Prints the port a text parses to (0 when it does not) and the scope.
function show(text: string): void {
    match (std.net.SocketAddr.parse(text)) {
        Ok(a) => { println(a.port); },
        Err(e) => { println(0 - code(e)); },
    }
}

function filled(n: usize): alloc.array.Array<u8> {
    let out = alloc.array.Array<u8>.with_capacity(n);
    let write i = 0;
    while (i < n) {
        out.push(0);
        i = i + 1;
    }
    return out;
}

function main(ctx: std.context.ProcessContext): void {
    // The strict address parser.
    show("127.0.0.1:8080");
    show("0127.0.0.1:80");
    show("1.2.3:80");
    show("127.0.0.1");
    show("127.0.0.1:65536");
    show("[::1]:80");
    show("[::1:80");
    show("[1::2::3]:80");
    show("[fe80::1%3]:9");
    show("[2001:db8:0:0:0:0:0:1]:7");
    println(std.net.SocketAddr.loopback_v4(1).is_loopback());
    println(std.net.SocketAddr.v4(10, 0, 0, 1, 1).is_loopback());
    println(std.net.SocketAddr.loopback_v6(1).is_loopback());

    let listener = try ctx.net.listen(std.net.SocketAddr.loopback_v4(0), 8) else (let e) {
        println(0 - code(e));
        return;
    };
    let bound = try listener.local_addr() else (let e) {
        println(0 - code(e));
        return;
    };
    println(bound.port > 0);
    let client = try ctx.net.connect(bound) else (let e) {
        println(0 - code(e));
        return;
    };
    let server = try listener.accept() else (let e) {
        println(0 - code(e));
        return;
    };
    let peer = try server.peer_addr() else (let e) {
        println(0 - code(e));
        return;
    };
    let local = try client.local_addr() else (let e) {
        println(0 - code(e));
        return;
    };
    println(peer.port == local.port);

    // client -> server -> client
    let write ping = alloc.array.Array<u8>.new();
    ping.push(112);
    ping.push(105);
    ping.push(110);
    ping.push(103);
    match (client.write_bytes(ping.slice())) {
        Ok(n) => { println(n); },
        Err(e) => { println(0 - code(e)); },
    }
    let write inbox = filled(16);
    match (server.read_bytes(write inbox.slice_mut())) {
        Ok(n) => {
            println(n);
            let view = inbox.slice();
            println(view[0]);
            match (server.write_bytes(ping.slice())) {
                Ok(m) => { println(m); },
                Err(e) => { println(0 - code(e)); },
            }
        },
        Err(e) => { println(0 - code(e)); },
    }
    let write reply = filled(16);
    match (client.read_bytes(write reply.slice_mut())) {
        Ok(n) => { println(n); },
        Err(e) => { println(0 - code(e)); },
    }

    // Nothing to read: the deadline ends the call and the stream stays usable.
    let write quiet = filled(8);
    match (client.read_until(write quiet.slice_mut(), std.time.Deadline.after(std.time.Duration(50000000)))) {
        Ok(_) => { println("read"); },
        Err(e) => { println(code(e)); },
    }
    // A token that is already set cancels at once, whatever the deadline.
    let token = core.cancellation.CancelToken.signaled();
    token.cancel();
    match (client.read_cancellable(write quiet.slice_mut(), token, std.time.Deadline.never())) {
        Ok(_) => { println("read"); },
        Err(e) => { println(code(e)); },
    }
    match (listener.accept_cancellable(token, std.time.Deadline.never())) {
        Ok(_) => { println("accepted"); },
        Err(e) => { println(code(e)); },
    }
    // The stream still works after both.
    match (client.write_bytes(ping.slice())) {
        Ok(n) => { println(n); },
        Err(e) => { println(0 - code(e)); },
    }

    // Half close: the server sees the end of the stream after the client's last bytes.
    match (client.shutdown_write()) {
        Ok(_) => { println("shut"); },
        Err(e) => { println(0 - code(e)); },
    }
    let write more = filled(16);
    match (server.read_bytes(write more.slice_mut())) {
        Ok(n) => { println(n); },
        Err(e) => { println(0 - code(e)); },
    }
    match (server.read_bytes(write more.slice_mut())) {
        Ok(n) => { println(n); },
        Err(e) => { println(0 - code(e)); },
    }
    match (server.close()) {
        Ok(_) => { println("closed"); },
        Err(e) => { println(0 - code(e)); },
    }
}
"#;

fn clang_available() -> bool {
    Command::new("clang")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn build(scratch: &Path, no_gc: bool) -> PathBuf {
    let src = scratch.join("net_main.tn");
    std::fs::write(&src, PROGRAM).expect("write the program");
    let exe = scratch.join(if cfg!(windows) {
        "net_main.exe"
    } else {
        "net_main"
    });
    let out = Command::new(tn_path())
        .arg("build")
        .args(network_profiles::flags(no_gc, "-O0"))
        .arg(&src)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("run tn build");
    assert!(
        out.status.success(),
        "tn build failed:\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    exe
}

/// The compiler under test; a test binary cross-built for another host reads `TN_TEST_TN`.
fn tn_path() -> PathBuf {
    match std::env::var_os("TN_TEST_TN") {
        Some(path) => path.into(),
        None => env!("CARGO_BIN_EXE_tn").into(),
    }
}

#[test]
fn a_program_talks_over_loopback_through_std_net() {
    if !clang_available() {
        eprintln!("skipped: clang is required");
        return;
    }
    let scratch = Scratch::new("tn_net_program");
    for no_gc in [false, true] {
        check_loopback(&build(scratch.path(), no_gc));
    }
}

fn check_loopback(exe: &Path) {
    let out = Command::new(exe).output().expect("run the program");
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(
        out.status.success(),
        "the program failed:\n{stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: Vec<&str> = stdout.lines().collect();
    let expected = [
        // the parser: a port, or minus the NetError code (1 = InvalidInput)
        "8080", "-1", "-1", "-1", "-1", "80", "-1", "-1", "9", "7", // is_loopback
        "true", "false", "true",
        // a bound port, and the two ends agree on the connection
        "true", "true", // 4 bytes out, 4 in (first byte 112), 4 back, 4 read
        "4", "4", "112", "4", "4",
        // TimedOut (9), then Cancelled (10) for read and accept, and the stream still writes
        "9", "10", "10", "4",
        // half close: shutdown, the 4 bytes, then the end of the stream (0), then close
        "shut", "4", "0", "closed",
    ];
    assert_eq!(lines, expected, "\n{stdout}");
}

/// Every program that imports `std.context` loads `std.net` (`ProcessContext.net`), whose bodies call the
/// bridge. One that never names the network links no socket code (no `ws2_32`), and still links: the
/// runtime's weak stand-ins answer `Unsupported`.
#[test]
fn a_program_that_does_not_use_the_network_still_links() {
    if !clang_available() {
        eprintln!("skipped: clang is required");
        return;
    }
    let scratch = Scratch::new("tn_net_unused");
    let src = scratch.path().join("plain.tn");
    std::fs::write(
        &src,
        "import std.context;\n\nfunction main(ctx: std.context.ProcessContext): void {\n    println(\"plain\");\n}\n",
    )
    .expect("write the program");
    let exe = scratch
        .path()
        .join(if cfg!(windows) { "plain.exe" } else { "plain" });
    assert_linked_program(&src, &exe, "plain");
}

fn assert_linked_program(src: &Path, exe: &Path, expected: &str) {
    // Keep local linker smoke tests short outside the explicit matrix.
    for &no_gc in network_profiles::link_modes() {
        let flags = network_profiles::flags(no_gc, "-O0");
        let built = Command::new(tn_path())
            .arg("build")
            .args(flags)
            .arg(src)
            .arg("-o")
            .arg(exe)
            .output()
            .expect("build link fixture");
        assert!(
            built.status.success(),
            "{src:?} {flags:?}: {}",
            String::from_utf8_lossy(&built.stderr)
        );
        let ran = Command::new(exe).output().expect("run link fixture");
        assert!(
            ran.status.success(),
            "{src:?} {flags:?}: {}",
            String::from_utf8_lossy(&ran.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&ran.stdout).replace("\r\n", "\n"),
            format!("{expected}\n"),
            "{src:?} {flags:?}"
        );
    }
}

#[test]
fn network_spelling_does_not_change_linking_or_the_frozen_backend_guard() {
    if !clang_available() {
        eprintln!("skipped: clang is required");
        return;
    }
    let scratch = Scratch::new("tn_net_tokens");
    for (index, spelling) in [".", " . ", ". /* network */ ", ". // network\n "]
        .into_iter()
        .enumerate()
    {
        let src = scratch.path().join(format!("tokens_{index}.tn"));
        let program = format!(
            "import std{spelling}net as n;\nimport std.context;\n\
             function main(ctx: std.context.ProcessContext): void {{\n\
               match (ctx{spelling}net.listen(n.SocketAddr.loopback_v4(0), 8)) {{\n\
                 Ok(listener) => {{ println(\"listening\"); }},\n\
                 Err(error) => {{ println(\"error\"); }},\n\
               }}\n\
             }}\n"
        );
        std::fs::write(&src, program).expect("write spelling variant");
        let exe = scratch.path().join(if cfg!(windows) {
            format!("tokens_{index}.exe")
        } else {
            format!("tokens_{index}")
        });
        assert_linked_program(&src, &exe, "listening");

        let refused = Command::new(tn_path())
            .arg("build")
            .arg(&src)
            .args(["--backend", "c", "-o"])
            .arg(&exe)
            .output()
            .expect("check frozen backend refusal");
        assert!(!refused.status.success(), "C backend accepted {spelling:?}");
        assert!(
            String::from_utf8_lossy(&refused.stderr).contains("error[E9003]"),
            "{spelling:?}: {}",
            String::from_utf8_lossy(&refused.stderr)
        );
    }
}

#[test]
fn explicit_close_reports_native_failure_while_drop_ignores_it() {
    if !clang_available() {
        eprintln!("skipped: clang is required");
        return;
    }
    let scratch = Scratch::new("tn_net_close_failure");
    let helper = scratch.path().join("break_socket.c");
    let object = scratch.path().join("break_socket.o");
    std::fs::write(
        &helper,
        r#"
#include <stdint.h>
#ifdef _WIN32
#include <winsock2.h>
int64_t test_break_socket(int64_t h) { return closesocket(*(SOCKET*)(intptr_t)h); }
#else
#include <unistd.h>
int64_t test_break_socket(int64_t h) { return close(*(int*)(intptr_t)h); }
#endif
"#,
    )
    .unwrap();
    let built = Command::new("clang")
        .arg("-c")
        .arg(&helper)
        .arg("-o")
        .arg(&object)
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let src = scratch.path().join("close_failure.tn");
    std::fs::write(&src, r#"import std.context;
import std.net;
extern(native) function test_break_socket(handle: i64): i64;
trusted function break_socket(read stream: std.net.TcpStream): bool {
    let raw = try try_cast<i64>(stream.handle.address()) else { return false; };
    return test_break_socket(raw) == 0;
}
function drop_broken(read authority: std.net.NetAuthority, read addr: std.net.SocketAddr): void {
    let stream = try authority.connect(addr) else { println("connect-error"); return; };
    println(break_socket(stream));
}
function main(ctx: std.context.ProcessContext): void {
    let listener = try ctx.net.listen(std.net.SocketAddr.loopback_v4(0), 8) else { println("listen-error"); return; };
    let addr = try listener.local_addr() else { println("addr-error"); return; };
    let stream = try ctx.net.connect(addr) else { println("connect-error"); return; };
    println(break_socket(stream));
    match (stream.close()) {
        Ok(_) => { println("close-ok"); },
        Err(e) => { match (e) {
            .Other(code) => { println("close-error"); println(code > 0); },
            _ => { println("wrong-error"); },
        } },
    }
    drop_broken(ctx.net, addr);
    println("drop-ignored");
}
"#).unwrap();
    let exe = scratch.path().join(if cfg!(windows) {
        "close_failure.exe"
    } else {
        "close_failure"
    });
    for no_gc in [false, true] {
        let mut build = Command::new(tn_path());
        build
            .arg("build")
            .arg(&src)
            .arg("--link")
            .arg(&object)
            .arg("-o")
            .arg(&exe);
        build.args(network_profiles::flags(no_gc, "-O0"));
        let built = build.output().unwrap();
        assert!(
            built.status.success(),
            "no_gc={no_gc}: {}",
            String::from_utf8_lossy(&built.stderr)
        );
        let out = Command::new(&exe).output().unwrap();
        assert!(
            out.status.success(),
            "no_gc={no_gc}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "true\nclose-error\ntrue\ntrue\ndrop-ignored\n",
            "no_gc={no_gc}"
        );
    }
}
