//! Generic byte-stream contract, including cancellation and consuming close.
mod network_profiles;

use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

const TRANSPORT: &str = r#"import std.context;
import std.net;
import std.time;
import core.cancellation;
import alloc.array;

function send<T: std.net.Transport<std.net.NetError>>(write stream: T, read bytes: Slice<u8>, read token: core.cancellation.CancelToken): usize {
    return try stream.write_cancellable(bytes, token, std.time.Deadline.never()) else { return 999; };
}
function receive<T: std.net.Transport<std.net.NetError>>(write stream: T, write bytes: Slice<u8>, read token: core.cancellation.CancelToken): usize {
    return try stream.read_cancellable(write bytes, token, std.time.Deadline.never()) else { return 999; };
}
function finish<T: std.net.Transport<std.net.NetError>>(move stream: T): bool {
    return match (stream.close()) { Ok(_) => true, Err(_) => false, };
}
function main(ctx: std.context.ProcessContext): void {
    let token = core.cancellation.CancelToken.signaled();
    let listener = try ctx.net.listen(std.net.SocketAddr.loopback_v4(0), 8) else { println("listen-failed"); return; };
    let addr = try listener.local_addr() else { println("addr-failed"); return; };
    let client = try ctx.net.connect(addr) else { println("connect-failed"); return; };
    let server = try listener.accept() else { println("accept-failed"); return; };
    let bytes = alloc.array.Array<u8>.new(); bytes.push(42);
    println(send<std.net.TcpStream>(write client, bytes.slice(), token));
    let write buffer = alloc.array.Array<u8>.new(); buffer.push(0);
    println(receive<std.net.TcpStream>(write server, write buffer.slice_mut(), token));
    println(buffer.slice()[0]);
    let stopped = core.cancellation.CancelToken.signaled(); stopped.cancel();
    match (server.read_cancellable(write buffer.slice_mut(), stopped, std.time.Deadline.never())) {
        Err(.Cancelled) => { println("cancelled"); }, else => { println("wrong"); },
    }
    let flushed = try client.flush_cancellable(stopped, std.time.Deadline.never()) else { return; };
    match (client.shutdown_write_cancellable(stopped, std.time.Deadline.after(std.time.Duration(0)))) {
        Err(.Cancelled) => {}, else => { println("shutdown-cancel-order"); },
    }
    match (client.shutdown_write_cancellable(token, std.time.Deadline.after(std.time.Duration(0)))) {
        Err(.TimedOut) => {}, else => { println("shutdown-timeout"); },
    }
    let shut = try client.shutdown_write_cancellable(token, std.time.Deadline.never()) else { return; };
    let again = try client.shutdown_write_cancellable(stopped, std.time.Deadline.never()) else { return; };
    match (client.write_cancellable(bytes.slice(), token, std.time.Deadline.never())) {
        Err(.InvalidState) => {}, else => { println("post-shutdown-write"); },
    }
    let empty = alloc.array.Array<u8>.new();
    match (client.write_cancellable(empty.slice(), token, std.time.Deadline.never())) {
        Err(.InvalidState) => {}, else => { println("post-shutdown-empty-write"); },
    }
    let vectors = alloc.array.Array<Slice<u8>>.new();
    match (client.write_vectored(vectors.slice())) {
        Err(.InvalidState) => {}, else => { println("post-shutdown-empty-vectors"); },
    }
    println(receive<std.net.TcpStream>(write server, write buffer.slice_mut(), token));
    println(finish<std.net.TcpStream>(client));
    println(finish<std.net.TcpStream>(server));
}
"#;

fn bounded(command: &mut Command, seconds: u64) -> Output {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    loop {
        if child.try_wait().unwrap().is_some() {
            return child.wait_with_output().unwrap();
        }
        if start.elapsed() > Duration::from_secs(seconds) {
            child.kill().unwrap();
            let out = child.wait_with_output().unwrap();
            panic!(
                "{command:?} timed out: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn run_program(tag: &str, source: &str, no_gc: bool, expected: &str) {
    let scratch = Scratch::new(tag);
    let src = scratch.path().join("main.tn");
    let exe = scratch
        .path()
        .join(if cfg!(windows) { "test.exe" } else { "test" });
    std::fs::write(&src, source).unwrap();
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    let mut cmd = Command::new(tn);
    cmd.arg("build").arg(&src).arg("-o").arg(&exe);
    cmd.args(network_profiles::flags(no_gc, "-O0"));
    let out = bounded(&mut cmd, 90);
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let out = bounded(&mut Command::new(exe), 20);
    assert!(
        out.status.success(),
        "{:?}: {}{}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        expected
    );
}

const AUTHORITY: &str = r#"import std.context;
import std.net;
import std.time;
import core.cancellation;
import alloc.array;

function denied<T>(move result: Result<T, std.net.NetError>): bool {
    return match (result) { Err(.PermissionDenied) => true, else => false, };
}
function invalid<T>(move result: Result<T, std.net.NetError>): bool {
    return match (result) { Err(.InvalidInput) => true, else => false, };
}
function main(ctx: std.context.ProcessContext): void {
    let none = std.net.NetRestrictions.new();
    let empty = try ctx.net.restrict(none) else { println("restrict-failed"); return; };
    println(denied<std.net.TcpListener>(empty.listen(std.net.SocketAddr.loopback_v4(0), 8)));
    println(denied<alloc.array.Array<std.net.SocketAddr>>(empty.resolve("localhost", 80)));
    let root_listener = try ctx.net.listen(std.net.SocketAddr.loopback_v4(0), 8) else { println("root-listen-failed"); return; };
    let endpoint = try root_listener.local_addr() else { return; };
    let rules = std.net.NetRestrictions.new();
    let rule = try rules.allow(std.net.NetOperation.Connect, endpoint, endpoint.port, endpoint.port) else { return; };
    let connect = try ctx.net.restrict(rules) else { return; };
    rules.allow_resolve();
    // Snapshot is not changed by later mutation of its builder.
    println(denied<alloc.array.Array<std.net.SocketAddr>>(connect.resolve("localhost", 80)));
    println(denied<std.net.TcpListener>(connect.listen(endpoint, 8)));
    let connected = try connect.connect(endpoint) else { println("allowed-connect-failed"); return; };
    let accepted = try root_listener.accept() else { return; };
    println(true);
    let closed = try connected.close() else { return; };
    let closed2 = try accepted.close() else { return; };
    let forbidden = std.net.SocketAddr.v4(127, 0, 0, 2, endpoint.port);
    println(denied<std.net.TcpStream>(connect.connect(forbidden)));
    let token = core.cancellation.CancelToken.signaled();
    println(denied<std.net.TcpStream>(connect.connect_until(forbidden, std.time.Deadline.never())));
    println(denied<std.net.TcpStream>(connect.connect_cancellable(forbidden, token, std.time.Deadline.never())));
    let broad = std.net.NetRestrictions.new();
    let all_ports = try broad.allow(std.net.NetOperation.Connect, endpoint, 1, 65535) else { return; };
    broad.allow_resolve();
    let child = try connect.restrict(broad) else { return; };
    println(denied<std.net.TcpStream>(child.connect(forbidden)));
    println(denied<alloc.array.Array<std.net.SocketAddr>>(child.resolve("localhost", 80)));
    println(invalid<void>(broad.allow(std.net.NetOperation.Connect, endpoint, 0, 80)));
    println(invalid<void>(broad.allow(std.net.NetOperation.Connect, std.net.SocketAddr.any_v4(0), 1, 80)));
    println(invalid<void>(broad.allow(std.net.NetOperation.Listen, endpoint, 80, 79)));
    let bind = std.net.NetRestrictions.new();
    let range = try bind.allow(std.net.NetOperation.Listen, endpoint, 1, 65535) else { return; };
    let listen = try ctx.net.restrict(bind) else { return; };
    println(denied<std.net.TcpListener>(listen.listen(std.net.SocketAddr.loopback_v4(0), 8)));
    println(denied<std.net.TcpListener>(listen.listen_with_options(std.net.SocketAddr.any_v4(endpoint.port), 8, std.net.SocketBindOptions.new())));
    // DNS right is independent and returns no connection grant.
    let dns = std.net.NetRestrictions.new(); dns.allow_resolve();
    let resolver = try ctx.net.restrict(dns) else { return; };
    let addresses = try resolver.resolve("localhost", endpoint.port) else { println("resolve-failed"); return; };
    println(addresses.len() > 0);
    println(denied<std.net.TcpStream>(resolver.connect(addresses.slice()[0])));
    // A UDP socket keeps its complete send policy after the granting authority dies.
    let receiver = try ctx.net.udp_bind(std.net.SocketAddr.loopback_v4(0)) else { return; };
    let peer = try receiver.local_addr() else { return; };
    let port_source = try ctx.net.udp_bind(std.net.SocketAddr.loopback_v4(0)) else { return; };
    let local = try port_source.local_addr() else { return; };
    let freed = try port_source.close() else { return; };
    let socket = try make_udp(ctx.net, local, peer) else { println("udp-failed"); return; };
    let bytes = alloc.array.Array<u8>.new(); bytes.push(7);
    println((try socket.send_to(bytes.slice(), peer) else { return; }) == 1);
    let buffer = alloc.array.Array<u8>.new(); buffer.push(0);
    let received = try receiver.recv_from_until(write buffer.slice_mut(), std.time.Deadline.after(std.time.Duration(1000000000))) else { return; };
    println(received.len == 1 && buffer.slice()[0] == 7);
    let bad_peer = std.net.SocketAddr.v4(127, 0, 0, 2, peer.port);
    println(denied<usize>(socket.send_to(bytes.slice(), bad_peer)));
    println(denied<usize>(socket.send_to_until(bytes.slice(), bad_peer, std.time.Deadline.never())));
    println(denied<usize>(socket.send_to_cancellable(bytes.slice(), bad_peer, token, std.time.Deadline.never())));
    let done = try socket.close() else { return; };
    println("authority-done");
}
function make_udp(read root: std.net.NetAuthority, local: std.net.SocketAddr, peer: std.net.SocketAddr): Result<std.net.UdpSocket, std.net.NetError> {
    let rules = std.net.NetRestrictions.new();
    let bound = try rules.allow(std.net.NetOperation.UdpBind, local, local.port, local.port) else (let e) { return Err(e); };
    let sending = try rules.allow(std.net.NetOperation.UdpSend, peer, peer.port, peer.port) else (let e) { return Err(e); };
    let parent = try root.restrict(rules) else (let e) { return Err(e); };
    let child = try parent.clone() else (let e) { return Err(e); };
    return child.udp_bind(local);
}
"#;

#[test]
fn attenuated_authority_gc_and_no_gc() {
    for no_gc in [false, true] {
        run_program(
            "net_authority",
            AUTHORITY,
            no_gc,
            &format!("{}authority-done\n", "true\n".repeat(22)),
        );
    }
}

const FAKE: &str = r#"import std.net;
import std.time;
import core.io;
import core.cancellation;
import alloc.array;
enum PipeError { Empty }
struct Pipe { byte: u8, ready: bool }
Pipe implements std.net.Transport<PipeError>, core.io.Reader<PipeError>, core.io.Writer<PipeError>, core.io.Flush<PipeError> {
    function read_bytes(write self, write buffer: Slice<u8>): Result<usize, PipeError> {
        if (buffer.len() == 0) { return Ok(0); }
        if (!self.ready) { return Err(PipeError.Empty); }
        buffer[0] = self.byte; self.ready = false; return Ok(1);
    }
    function write_bytes(write self, read bytes: Slice<u8>): Result<usize, PipeError> {
        if (bytes.len() == 0) { return Ok(0); }
        self.byte = bytes[0]; self.ready = true; return Ok(1);
    }
    function read_vectored(write self, write buffers: Slice<Slice<u8>>): Result<usize, PipeError> { return Ok(0); }
    function write_vectored(write self, read buffers: Slice<Slice<u8>>): Result<usize, PipeError> { return Ok(0); }
    function flush(write self): Result<void, PipeError> { return Ok(()); }
    function read_cancellable(write self, write buffer: Slice<u8>, read token: core.cancellation.CancelToken, deadline: std.time.Deadline): Result<usize, PipeError> { return self.read_bytes(write buffer); }
    function write_cancellable(write self, read data: Slice<u8>, read token: core.cancellation.CancelToken, deadline: std.time.Deadline): Result<usize, PipeError> { return self.write_bytes(data); }
    function flush_cancellable(write self, read token: core.cancellation.CancelToken, deadline: std.time.Deadline): Result<void, PipeError> { return Ok(()); }
    function shutdown_write_cancellable(write self, read token: core.cancellation.CancelToken, deadline: std.time.Deadline): Result<void, PipeError> { return Ok(()); }
    function close(move self): Result<void, PipeError> { return Ok(()); }
}
function cycle<T: std.net.Transport<E>, E>(write pipe: T, write bytes: Slice<u8>, read token: core.cancellation.CancelToken): bool {
    let sent = try pipe.write_cancellable(bytes, token, std.time.Deadline.never()) else { return false; };
    bytes[0] = 0;
    let received = try pipe.read_cancellable(write bytes, token, std.time.Deadline.never()) else { return false; };
    let flush = try pipe.flush() else { return false; };
    return sent == 1 && received == 1 && bytes[0] == 42;
}
function main(): void {
    let pipe = Pipe(0, false);
    let bytes = alloc.array.Array<u8>.new(); bytes.push(42);
    let token = core.cancellation.CancelToken.new();
    println(cycle<Pipe, PipeError>(write pipe, write bytes.slice_mut(), token));
    let closed = try pipe.close() else { return; };
}
"#;

#[test]
fn transport_accepts_non_socket_and_distinct_error_type() {
    for no_gc in [false, true] {
        run_program("net_transport_fake", FAKE, no_gc, "true\n");
    }
}

#[test]
fn safe_code_cannot_mint_or_modify_authority() {
    let scratch = Scratch::new("net_authority_trust");
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    for (i, body) in [
        "let forged = std.net.NetAuthority(0);",
        "ctx.net.policy = 0;",
        "ctx.net.drop();",
    ]
    .iter()
    .enumerate()
    {
        let src = scratch.path().join(format!("deny{i}.tn"));
        std::fs::write(&src, format!("import std.net; import std.context; function main(ctx: std.context.ProcessContext): void {{ {body} }}")).unwrap();
        let out = bounded(Command::new(&tn).arg("check").arg(src), 30);
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            !out.status.success() && text.contains("E4009"),
            "{body}: {text}"
        );
    }
}

#[test]
fn generic_drop_cannot_release_a_borrowed_owner() {
    let scratch = Scratch::new("net_generic_drop");
    let src = scratch.path().join("drop.tn");
    std::fs::write(&src, "import core.ops; function release<T: core.ops.Drop>(read owner: T): void { owner.drop(); } function main(): void {}").unwrap();
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    let out = bounded(Command::new(tn).arg("check").arg(src), 30);
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!out.status.success() && text.contains("E4009"), "{text}");
}

#[test]
fn custom_interface_cannot_expose_a_trusted_destructor() {
    let scratch = Scratch::new("net_drop_interface");
    let src = scratch.path().join("drop.tn");
    std::fs::write(&src, "import std.net; interface Drop { function drop(read self): void; } std.net.NetAuthority implements Drop {} function release<T: Drop>(read authority: T): void { authority.drop(); } function main(): void {}").unwrap();
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    let out = bounded(Command::new(tn).arg("check").arg(src), 30);
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!out.status.success() && text.contains("E4009"), "{text}");
}

#[test]
fn trusted_associated_functions_are_checked_at_concrete_and_generic_calls() {
    let scratch = Scratch::new("trusted_associated");
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    for (index, source) in [
        "struct Factory { @trusted_access trusted function make(): i32 { return 42; } } function main(): void { println(Factory.make()); }",
        "interface Factory { @trusted_access function make(): i32; } struct Value {} Value implements Factory { @trusted_access trusted function make(): i32 { return 42; } } function build<T: Factory>(): i32 { return T.make(); } function main(): void { println(build<Value>()); }",
        "import std.net; interface Drop { function drop(read self): void {} } std.net.NetAuthority implements Drop {} function release<T: Drop>(read authority: T): void { authority.drop(); } function main(): void {}",
        "interface Hidden { @trusted_access trusted function release(read self): void {} } interface Open { function release(read self): void {} } struct Owner {} Owner implements Hidden, Open {} function invoke<T: Open>(read owner: T): void { owner.release(); } function main(): void {}",
    ].iter().enumerate() {
        let src = scratch.path().join(format!("deny{index}.tn"));
        std::fs::write(&src, source).unwrap();
        let out = bounded(Command::new(&tn).arg("check").arg(src), 30);
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(!out.status.success() && text.contains("E4009"), "case {index}: {text}");
    }
}

#[test]
fn transport_tcp_gc_and_no_gc() {
    for no_gc in [false, true] {
        run_program(
            "net_transport_tcp",
            TRANSPORT,
            no_gc,
            "1\n1\n42\ncancelled\n0\ntrue\ntrue\n",
        );
    }
}
