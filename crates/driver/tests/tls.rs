//! Public TLS revision 1 acceptance. No provider hooks, ambient roots, DNS or wall clock.
//! Exercises the public API through the linked, pinned production provider.
mod network_profiles;

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

const COMMON: &str = include_str!("tls_fixtures/common.tn");
const CONFIG: &str = include_str!("tls_fixtures/config.tn");
const MEMORY: &str = include_str!("tls_fixtures/memory.tn");
const OWNED_MEMORY: &str = include_str!("tls_fixtures/owning_memory.tn");
const LOOPBACK: &str = include_str!("tls_fixtures/loopback.tn");
const INVALID_NAMES: &[&str] = &[
    "",
    "127.0.0.1",
    "::1",
    "localhost.",
    "a..test",
    "-a.test",
    "a-.test",
    "*.test",
    "https://localhost",
    "localhost:443",
    "localhost/path",
    "local\0host",
];

fn common() -> String {
    let mut literals = String::new();
    for (name, pem) in [
        ("root_pem", include_str!("tls_fixtures/root.pem")),
        (
            "wrong_root_pem",
            include_str!("tls_fixtures/wrong-root.pem"),
        ),
        ("server_pem", include_str!("tls_fixtures/server.pem")),
        (
            "server_key_pem",
            include_str!("tls_fixtures/server-key.pem"),
        ),
        ("wrong_key_pem", include_str!("tls_fixtures/wrong-key.pem")),
    ] {
        literals.push_str(&format!(
            "function {name}(): alloc.string.String {{ return owned({pem:?}); }}\n"
        ));
    }
    COMMON.replace("@PEM_FUNCTIONS@", &literals)
}

fn source(body: &str) -> String {
    format!("{}\n{body}", common())
}

// File-backed output cannot fill a pipe while the parent polls a child. The guard
// also reaps the server if a client build, assertion or readiness check panics.
struct Running {
    child: Child,
    stdout: PathBuf,
    stderr: PathBuf,
}
impl Running {
    fn start(command: &mut Command, dir: &Path, tag: &str) -> Self {
        Self::start_with_input(command, dir, tag, Stdio::null())
    }
    fn start_with_input(command: &mut Command, dir: &Path, tag: &str, input: Stdio) -> Self {
        let stdout = dir.join(format!("{tag}.stdout"));
        let stderr = dir.join(format!("{tag}.stderr"));
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let child = command
            .stdin(input)
            .stdout(File::create(&stdout).unwrap())
            .stderr(File::create(&stderr).unwrap())
            .spawn()
            .unwrap_or_else(|e| panic!("start {command:?}: {e}"));
        Self {
            child,
            stdout,
            stderr,
        }
    }
    fn output(&self) -> String {
        fs::read_to_string(&self.stdout)
            .unwrap()
            .replace("\r\n", "\n")
    }
    fn diagnostics(&self) -> String {
        format!(
            "{}\n{}",
            self.output(),
            fs::read_to_string(&self.stderr).unwrap()
        )
    }
    fn wait(&mut self, timeout: Duration) -> ExitStatus {
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            assert!(
                start.elapsed() < timeout,
                "subprocess exceeded {timeout:?}: {}",
                self.diagnostics()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    fn ready_port(&mut self) -> u16 {
        self.ready_line()
            .parse::<u16>()
            .ok()
            .filter(|p| *p != 0)
            .unwrap_or_else(|| panic!("invalid server readiness: {}", self.diagnostics()))
    }
    fn ready_line(&mut self) -> String {
        let start = Instant::now();
        loop {
            if let Some((line, _)) = self.output().split_once('\n') {
                return line.to_owned();
            }
            assert!(
                self.child.try_wait().unwrap().is_none(),
                "server exited before readiness: {}",
                self.diagnostics()
            );
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "server readiness timeout: {}",
                self.diagnostics()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(Some(_))) {
            return;
        }
        // A timed-out compiler may own a native dependency builder: stop its tree too.
        #[cfg(windows)]
        let _ = Command::new("taskkill")
            .args(["/PID", &self.child.id().to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        #[cfg(unix)]
        let _ = Command::new("kill")
            .args(["-KILL", "--", &format!("-{}", self.child.id())])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn build(dir: &Path, name: &str, program: &str, no_gc: bool) -> PathBuf {
    let src = dir.join(format!("{name}.tn"));
    let exe = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    fs::write(&src, program).unwrap();
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    let mut command = Command::new(tn);
    command.arg("build").arg(&src).arg("-o").arg(&exe);
    command.args(network_profiles::flags(no_gc, "-O0"));
    // On Windows, concurrent LLVM/link jobs can starve the loopback peers
    // after a server publishes its port. Limit only fixture compilation.
    // Release the slot before starting either peer, even on a build failure.
    #[cfg(windows)]
    let _slot = {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Mutex,
        };
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        static SLOTS: [Mutex<()>; 2] = [Mutex::new(()), Mutex::new(())];
        SLOTS[NEXT.fetch_add(1, Ordering::Relaxed) % SLOTS.len()]
            .lock()
            .unwrap_or_else(|err| err.into_inner())
    };
    let mut run = Running::start(&mut command, dir, &format!("build-{name}"));
    assert!(
        // A cold build includes Configure + compilation of bundled OpenSSL.
        // This bound is independent of the network deadlines in the fixtures.
        run.wait(Duration::from_secs(1800)).success(),
        "build {name} no_gc={no_gc}: {}",
        run.diagnostics()
    );
    exe
}
fn run_exact(dir: &Path, exe: &Path, expected: &str) {
    let mut run = Running::start(&mut Command::new(exe), dir, "run");
    assert!(
        run.wait(Duration::from_secs(30)).success(),
        "{}",
        run.diagnostics()
    );
    assert_eq!(run.output(), expected, "{}", run.diagnostics());
}
fn config_source() -> String {
    let invalid = INVALID_NAMES.iter().map(|name| format!(
        "println(config_error<tls.TlsClientConfig>(client_config({name:?}, 1735689600, false, alpn.slice()), 1));\n"
    )).collect::<String>();
    source(&CONFIG.replace("@INVALID_NAMES@", &invalid))
}

fn configuration(no_gc: bool) {
    let scratch = Scratch::new(if no_gc {
        "tls_config_no_gc"
    } else {
        "tls_config_gc"
    });
    let program = config_source();
    let exe = build(scratch.path(), "config", &program, no_gc);
    let expected = format!(
        "{}time-bounds\n{}{}clones\n{}config-done\n",
        "true\n".repeat(2),
        "true\n".repeat(6),
        "true\n".repeat(INVALID_NAMES.len()),
        "true\n".repeat(8)
    );
    run_exact(scratch.path(), &exe, &expected);
}
fn memory(no_gc: bool) {
    let scratch = Scratch::new(if no_gc {
        "tls_memory_no_gc"
    } else {
        "tls_memory_gc"
    });
    let exe = build(scratch.path(), "memory", &source(MEMORY), no_gc);
    let expected = format!(
        "{}{}memory-done\n",
        "io\nreleased\ntrue\n".repeat(6),
        "released\ntrue\n".repeat(4)
    );
    run_exact(scratch.path(), &exe, &expected);
}

fn owning_memory(no_gc: bool) {
    let scratch = Scratch::new(if no_gc {
        "tls_owned_error_no_gc"
    } else {
        "tls_owned_error_gc"
    });
    let exe = build(
        scratch.path(),
        "owning_memory",
        &source(OWNED_MEMORY),
        no_gc,
    );
    let expected = format!(
        "{}owning-memory-done\n",
        "io\nreleased\npayload-used\npayload-released\ntrue\n".repeat(2)
    );
    run_exact(scratch.path(), &exe, &expected);
}
#[test]
fn owning_transport_error_gc() {
    owning_memory(false);
}
#[test]
fn owning_transport_error_no_gc() {
    owning_memory(true);
}

#[derive(Clone, Copy, Debug)]
enum Case {
    Happy,
    Truncated,
    Expired,
    NotYetValid,
    WrongTrust,
    UnknownName,
    AlpnMismatch,
}

fn loopback_source(server: bool, case: Case) -> String {
    let alpn = if server {
        "let first = h2.as_slice().as_bytes(); let second = one.as_slice().as_bytes(); let owner: [Slice<u8>] = [first, second]; let alpn: Slice<Slice<u8>> = owner;"
    } else if matches!(case, Case::AlpnMismatch) {
        "let other = owned(\"other\"); let first = other.as_slice().as_bytes(); let owner: [Slice<u8>] = [first]; let alpn: Slice<Slice<u8>> = owner;"
    } else {
        "let first = one.as_slice().as_bytes(); let second = h2.as_slice().as_bytes(); let owner: [Slice<u8>] = [first, second]; let alpn: Slice<Slice<u8>> = owner;"
    };
    let config = if server {
        "let config = try server_config(alpn) else { return Err(tls.TlsError.InvalidInput); };"
            .to_owned()
    } else {
        let (name, seconds, wrong) = match case {
            Case::Expired => ("localhost", 1767312000_i64, false), // 2026-01-02
            Case::NotYetValid => ("localhost", 1703980800, false), // 2023-12-31
            Case::WrongTrust => ("localhost", 1735689600, true),
            Case::UnknownName => ("unknown.test", 1735689600, false),
            _ => ("LOCALHOST", 1735689600, false),
        };
        format!(
            "let config = try client_config({name:?}, {seconds}, {wrong}, alpn) else {{ return Err(tls.TlsError.InvalidInput); }};"
        )
    };
    let socket = if server {
        r#"
    let listener = try ctx.net.listen(std.net.SocketAddr.loopback_v4(0), 8) else { println("listen-error"); return; };
    let addr = try listener.local_addr() else { println("addr-error"); return; };
    println(addr.port);
    let flushed = try ctx.stdio.stdout().flush() else { return; };
    let tcp = try listener.accept_cancellable(token, deadline) else { println("accept-error"); return; };
"#
    } else {
        r#"
    let args = ctx.environment.args();
    let digits = args.slice()[1].as_slice().as_bytes();
    let port: u16 = 0;
    for b of digits { let digit: u16 = b - 48; port = port * 10 + digit; }
    let addr = std.net.SocketAddr.loopback_v4(port);
    let tcp = try ctx.net.connect_cancellable(addr, token, deadline) else { println("connect-error"); return; };
"#
    };
    let success_case = matches!(case, Case::Happy | Case::Truncated);
    let result = if server && matches!(case, Case::Expired | Case::NotYetValid | Case::WrongTrust) {
        // Only the client authenticates the peer. Server local completion is unspecified.
        "let result = establish(one_byte(tcp), token, deadline); println(\"peer-settled\");"
            .to_owned()
    } else if !success_case {
        let predicate = match (server, case) {
            (true, Case::UnknownName) => "Err(.UnrecognizedName) => true, else => false,",
            (true, Case::AlpnMismatch) => "Err(.NoApplicationProtocol) => true, else => false,",

            (false, Case::Expired) => "Err(.CertificateExpired) => true, else => false,",
            (false, Case::NotYetValid) => "Err(.CertificateNotYetValid) => true, else => false,",
            (false, Case::WrongTrust) => "Err(.UntrustedIssuer) => true, else => false,",
            (false, Case::AlpnMismatch) => "Err(.NoApplicationProtocol) => true, else => false,",
            // The remote SNI alert can arrive before local certificate verification.
            (false, Case::UnknownName) => "Err(_) => true, else => false,",
            _ => unreachable!(),
        };
        format!(
            "println(match (establish(one_byte(tcp), token, deadline)) {{ {predicate} }}); println(\"rejected\");"
        )
    } else {
        let body = if server {
            SERVER_EXCHANGE
        } else if matches!(case, Case::Truncated) {
            TRUNCATED_CLIENT
        } else {
            CLIENT_EXCHANGE
        };
        let body = if server && matches!(case, Case::Truncated) {
            // Consuming close deliberately sends no close_notify (TLS.5.3).
            "println(send<tls.TlsStream<OneByte, std.net.NetError>, tls.TlsError<std.net.NetError>>(write stream, token, deadline));"
        } else {
            body
        };
        format!(
            r#"
    let stream = try establish(one_byte(tcp), token, deadline) else {{ println("handshake-error"); return; }};
    println(selected(stream));
    {body}
    println(match (stream.close()) {{ Ok(_) => true, else => false, }});
    println("done");
"#
        )
    };
    source(
        &LOOPBACK
            .replace("@ALPN_SETUP@", alpn)
            .replace("@CONFIG_SETUP@", &config)
            .replace(
                "@HANDSHAKE@",
                if server {
                    "handshake_server_cancellable"
                } else {
                    "handshake_client_cancellable"
                },
            )
            .replace("@SOCKET_SETUP@", socket)
            .replace("@HANDSHAKE_RESULT@", &result),
    )
}

const SERVER_EXCHANGE: &str = r#"
    println(receive<tls.TlsStream<OneByte, std.net.NetError>, tls.TlsError<std.net.NetError>>(write stream, token, deadline));
    println(send<tls.TlsStream<OneByte, std.net.NetError>, tls.TlsError<std.net.NetError>>(write stream, token, deadline));
    let buffer = alloc.array.Array<u8>.new(); buffer.push(0);
    println((try stream.read_cancellable(write buffer.slice_mut(), token, deadline) else { return; }) == 0);
    println(match (stream.shutdown_write_cancellable(token, deadline)) { Ok(_) => true, else => false, });
"#;
const CLIENT_EXCHANGE: &str = r#"
    println(send<tls.TlsStream<OneByte, std.net.NetError>, tls.TlsError<std.net.NetError>>(write stream, token, deadline));
    println(receive<tls.TlsStream<OneByte, std.net.NetError>, tls.TlsError<std.net.NetError>>(write stream, token, deadline));
    println(match (stream.shutdown_write_cancellable(token, deadline)) { Ok(_) => true, else => false, });
    let stopped = core.cancellation.CancelToken.new(); stopped.cancel();
    println(match (stream.flush_cancellable(stopped, std.time.Deadline.after(std.time.Duration(0)))) { Ok(_) => true, else => false, });
    println(match (stream.shutdown_write_cancellable(stopped, std.time.Deadline.after(std.time.Duration(0)))) { Ok(_) => true, else => false, });
    let empty = alloc.array.Array<u8>.new();
    println(match (stream.write_bytes(empty.slice())) { Err(.InvalidState) => true, else => false, });
    let buffer = alloc.array.Array<u8>.new(); buffer.push(0);
    println((try stream.read_cancellable(write buffer.slice_mut(), token, deadline) else { return; }) == 0);
"#;
const TRUNCATED_CLIENT: &str = r#"
    println(receive<tls.TlsStream<OneByte, std.net.NetError>, tls.TlsError<std.net.NetError>>(write stream, token, deadline));
    let buffer = alloc.array.Array<u8>.new(); buffer.push(0);
    println(match (stream.read_cancellable(write buffer.slice_mut(), token, deadline)) { Err(.UnexpectedEof) => true, else => false, });
    let empty = alloc.array.Array<u8>.new();
    println(match (stream.read_bytes(write empty.slice_mut())) { Err(.InvalidState) => true, else => false, });
    println(match (stream.write_bytes(empty.slice())) { Err(.InvalidState) => true, else => false, });
    println(match (stream.flush()) { Err(.InvalidState) => true, else => false, });
    println(match (stream.shutdown_write_cancellable(token, deadline)) { Err(.InvalidState) => true, else => false, });
"#;

fn loopback(no_gc: bool, case: Case) {
    let scratch = Scratch::new(&format!("tls_loopback_{case:?}_{no_gc}"));
    let dir = scratch.path().to_path_buf();
    let server_exe = build(&dir, "server", &loopback_source(true, case), no_gc);
    let client_exe = build(&dir, "client", &loopback_source(false, case), no_gc);
    let mut server = Running::start(&mut Command::new(server_exe), &dir, "server");
    let port = server.ready_port();
    let mut client = Running::start(
        Command::new(client_exe).arg(port.to_string()),
        &dir,
        "client",
    );
    assert!(
        client.wait(Duration::from_secs(30)).success(),
        "{case:?} client: {}",
        client.diagnostics()
    );
    assert!(
        server.wait(Duration::from_secs(30)).success(),
        "{case:?} server: {}",
        server.diagnostics()
    );
    let (server_expected, client_expected) = match case {
        Case::Happy => (
            format!("{}done\n", "true\n".repeat(6)),
            format!("{}done\n", "true\n".repeat(9)),
        ),
        Case::Truncated => (
            format!("{}done\n", "true\n".repeat(3)),
            format!("{}done\n", "true\n".repeat(8)),
        ),
        Case::Expired | Case::NotYetValid | Case::WrongTrust => {
            ("peer-settled\n".to_owned(), "true\nrejected\n".to_owned())
        }
        _ => ("true\nrejected\n".to_owned(), "true\nrejected\n".to_owned()),
    };
    assert_eq!(
        client.output(),
        client_expected,
        "{case:?} no_gc={no_gc}: {}",
        client.diagnostics()
    );
    assert_eq!(
        server.output(),
        format!("{port}\n{server_expected}"),
        "{case:?} no_gc={no_gc}: {}",
        server.diagnostics()
    );
}

#[test]
fn checked_configuration_gc() {
    configuration(false);
}
#[test]
fn checked_configuration_no_gc() {
    configuration(true);
}
#[test]
fn generic_memory_errors_and_cancellation_gc() {
    memory(false);
}
#[test]
fn generic_memory_errors_and_cancellation_no_gc() {
    memory(true);
}
macro_rules! loopback_tests {
    ($gc:ident, $no_gc:ident, $case:ident) => {
        #[test]
        fn $gc() {
            loopback(false, Case::$case);
        }
        #[test]
        fn $no_gc() {
            loopback(true, Case::$case);
        }
    };
}
loopback_tests!(
    public_client_server_loopback_gc,
    public_client_server_loopback_no_gc,
    Happy
);
loopback_tests!(truncation_poisons_gc, truncation_poisons_no_gc, Truncated);
loopback_tests!(
    application_time_expired_gc,
    application_time_expired_no_gc,
    Expired
);
loopback_tests!(
    application_time_not_yet_valid_gc,
    application_time_not_yet_valid_no_gc,
    NotYetValid
);
loopback_tests!(untrusted_issuer_gc, untrusted_issuer_no_gc, WrongTrust);
loopback_tests!(unknown_sni_gc, unknown_sni_no_gc, UnknownName);
loopback_tests!(alpn_no_overlap_gc, alpn_no_overlap_no_gc, AlpnMismatch);

#[test]
fn authenticated_dot_uses_tls_framing_and_observes_authority() {
    const SERVER: &str = r#"function main(ctx: std.context.ProcessContext): void {
        let options = protocols();
        let config = try server_config(options.slice()) else { return; };
        let listener = try ctx.net.listen(std.net.SocketAddr.loopback_v4(0), 6) else { return; };
        let endpoint = try listener.local_addr() else { return; };
        let token = core.cancellation.CancelToken.signaled();
        let deadline = std.time.Deadline.after(std.time.Duration(15000000000));
        println(endpoint.port);
        let flushed = try ctx.stdio.stdout().flush() else { return; };
        println(dot_peer(write listener, config, token, deadline, 0));
        println(dot_peer(write listener, config, token, deadline, 0));
        println(dot_peer(write listener, config, token, deadline, 1));
        println(dot_peer(write listener, config, token, deadline, 2));
        println(dot_peer(write listener, config, token, deadline, 3));
    }"#;
    const CLIENT: &str = r#"function main(ctx: std.context.ProcessContext): void {
        let alpn = protocols();
        let config = try client_config("localhost", 1735689600, false, alpn.slice()) else { return; };
        let wrong = try client_config("localhost", 1735689600, true, alpn.slice()) else { return; };
        let name = try std.net.DomainName.parse("bücher.test.") else { return; };
        let args = ctx.environment.args();
        let port: u16 = 0;
        for byte of args.slice()[1].as_slice().as_bytes() {
            let digit: u16 = byte - 48;
            port = port * 10 + digit;
        }
        let endpoint = std.net.SocketAddr.loopback_v4(port);
        let token = core.cancellation.CancelToken.signaled();
        let deadline = std.time.Deadline.after(std.time.Duration(14000000000));
        let rules = std.net.NetRestrictions.new();
        let connect = try rules.allow(std.net.NetOperation.Connect, endpoint, endpoint.port, endpoint.port) else { return; };
        let denied = try ctx.net.restrict(rules) else { return; };
        match (tls.resolve_dns_tls_cancellable(denied, endpoint, config, name, 111, token, deadline)) {
            Err(.Network(.PermissionDenied)) => { println("denied"); }, _ => {}
        }
        rules.allow_resolve();
        let allowed = try ctx.net.restrict(rules) else { return; };
        let stopped = core.cancellation.CancelToken.signaled(); stopped.cancel();
        match (await tls.resolve_dns_tls_async_cancellable(allowed, endpoint, config, name, 111, stopped, deadline)) {
            Err(.Network(.Cancelled)) => { println("cancelled"); }, _ => {}
        }
        let sync = try tls.resolve_dns_tls_cancellable(allowed, endpoint, config, name, 111, token, deadline)
            else (let error) {
                match (error) {
                    .Network(.PermissionDenied) => { println("sync-denied"); },
                    .Network(.AddressNotAvailable) => { println("sync-empty"); },
                    .Network(.TimedOut) => { println("connect-timeout"); },
                    .Network(.InvalidInput) => { println("sync-input"); },
                    .Network(.InvalidState) => { println("sync-state"); },
                    .Network(.ConnectionRefused) => { println("sync-refused"); },
                    .Network(.Other(code)) => { println(code); },
                    .Network(_) => { println("sync-network"); },
                    .Tls(.UnexpectedEof) => { println("sync-eof"); },
                    .Tls(.TimedOut) => { println("sync-timeout"); },
                    .Tls(_) => { println("sync-tls"); },
                    .InvalidReply => { println("sync-invalid"); },
                }
                return;
            };
        println(sync.len() == 1 && sync.slice()[0].port == 111 && sync.slice()[0].is_loopback());
        let asynchronous = try await tls.resolve_dns_tls_async_cancellable(allowed, endpoint, config, name, 222, token, deadline)
            else { println("async-error"); return; };
        println(asynchronous.len() == 1 && asynchronous.slice()[0].port == 222 && asynchronous.slice()[0].is_loopback());
        match (tls.resolve_dns_tls_cancellable(allowed, endpoint, config, name, 111, token, deadline)) {
            Err(.InvalidReply) => { println("malformed"); }, _ => {}
        }
        match (tls.resolve_dns_tls_cancellable(allowed, endpoint, wrong, name, 111, token, deadline)) {
            Err(.Tls(.UntrustedIssuer)) => { println("untrusted"); }, _ => {}
        }
        let short = std.time.Deadline.after(std.time.Duration(500000000));
        match (await tls.resolve_dns_tls_async_cancellable(allowed, endpoint, config, name, 111, token, short)) {
            Err(.Tls(.TimedOut)) => { println("expired"); },
            Err(.Tls(.Transport(.TimedOut))) => { println("expired"); },
            _ => { println("unexpected-deadline-result"); }
        }
    }"#;
    let scratch = Scratch::new("tls_dot");
    for no_gc in [false, true] {
        let peer = build(
            scratch.path(),
            "dot_server",
            &source(&format!(
                "{}\n{SERVER}",
                include_str!("tls_fixtures/dot.tn")
            )),
            no_gc,
        );
        let client = build(scratch.path(), "dot_client", &source(CLIENT), no_gc);
        let mut server = Running::start(&mut Command::new(peer), scratch.path(), "dot-server");
        let port = server.ready_port();
        let mut command = Command::new(client);
        command.arg(port.to_string());
        let mut client = Running::start(&mut command, scratch.path(), "dot-client");
        assert!(
            client.wait(Duration::from_secs(20)).success(),
            "{}",
            client.diagnostics()
        );
        assert_eq!(
            client.output(),
            "denied\ncancelled\ntrue\ntrue\nmalformed\nuntrusted\nexpired\n",
            "client: {}\nserver: {}",
            client.diagnostics(),
            server.diagnostics(),
        );
        assert!(
            server.wait(Duration::from_secs(20)).success(),
            "{}",
            server.diagnostics()
        );
        assert_eq!(
            server.output(),
            format!("{port}\ntrue\ntrue\ntrue\ntrue\ntrue\n"),
            "{}",
            server.diagnostics()
        );
    }
}

#[test]
fn authenticated_doh_posts_dns_messages() {
    const SERVER: &str = r#"function main(ctx: std.context.ProcessContext): void {
        let http = owned("http/1.1");
        let protocol = http.as_slice().as_bytes();
        let alpn_entries: [Slice<u8>] = [protocol];
        let alpn: Slice<Slice<u8>> = alpn_entries;
        let config = try server_config(alpn) else { return; };
        let listener = try ctx.net.listen(std.net.SocketAddr.loopback_v4(0), 6) else { return; };
        let endpoint = try listener.local_addr() else { return; };
        let token = core.cancellation.CancelToken.signaled();
        let deadline = std.time.Deadline.after(std.time.Duration(15000000000));
        println(endpoint.port);
        let flushed = try ctx.stdio.stdout().flush() else { return; };
        println(doh_peer(write listener, config, token, deadline, 1, false));
        println(doh_peer(write listener, config, token, deadline, 28, true));
        println(doh_peer(write listener, config, token, deadline, 1, false));
        println(doh_peer(write listener, config, token, deadline, 28, true));
    }"#;
    const CLIENT: &str = r#"function main(ctx: std.context.ProcessContext): void {
        let name = try std.net.DomainName.parse("bücher.test.") else { return; };
        let origin = try std.net.DomainName.parse("localhost") else { return; };
        let trust = try roots(false) else { return; };
        let at = try tls.VerificationTime.from_unix_seconds(1735689600) else { return; };
        let args = ctx.environment.args();
        let port: u16 = 0;
        for byte of args.slice()[1].as_slice().as_bytes() {
            let digit: u16 = byte - 48;
            port = port * 10 + digit;
        }
        let endpoint = std.net.SocketAddr.loopback_v4(port);
        let resolver = try tls.DnsHttpsResolver.new(endpoint, origin, "/custom-dns?fixture=1", trust, at)
            else { println("configuration"); return; };
        let token = core.cancellation.CancelToken.signaled();
        let deadline = std.time.Deadline.after(std.time.Duration(14000000000));
        let rules = std.net.NetRestrictions.new();
        rules.allow_resolve();
        let denied = try ctx.net.restrict(rules) else { return; };
        match (resolver.resolve_cancellable(denied, name, 111, token, deadline)) {
            Err(.Network(.PermissionDenied)) => { println("denied"); }, _ => {}
        }
        let stopped = core.cancellation.CancelToken.signaled(); stopped.cancel();
        match (await resolver.resolve_async_cancellable(ctx.net, name, 111, stopped, deadline)) {
            Err(.Network(.Cancelled)) => { println("cancelled"); }, _ => {}
        }
        let sync = try resolver.resolve_cancellable(ctx.net, name, 111, token, deadline)
            else (let error) {
                match (error) {
                    .Network(_) => { println("sync-network"); }, .Tls(_) => { println("sync-tls"); },
                    .InvalidReply => { println("sync-invalid"); },
                }
                return;
            };
        println(sync.len() == 1 && sync.slice()[0].port == 111 && sync.slice()[0].is_loopback());
        let asynchronous = try await resolver.resolve_async_cancellable(ctx.net, name, 222, token, deadline)
            else (let error) {
                match (error) {
                    .Network(_) => { println("async-network"); }, .Tls(_) => { println("async-tls"); },
                    .InvalidReply => { println("async-invalid"); },
                }
                return;
            };
        println(asynchronous.len() == 1 && asynchronous.slice()[0].port == 222 && asynchronous.slice()[0].is_loopback());
    }"#;
    let scratch = Scratch::new("tls_doh");
    for no_gc in [false, true] {
        let server_source = source(&format!(
            "{}\n{}\n{SERVER}",
            include_str!("tls_fixtures/dot.tn"),
            include_str!("tls_fixtures/doh.tn"),
        ));
        let peer = build(scratch.path(), "doh_server", &server_source, no_gc);
        let client = build(scratch.path(), "doh_client", &source(CLIENT), no_gc);
        let mut server = Running::start(&mut Command::new(peer), scratch.path(), "doh-server");
        let port = server.ready_port();
        let mut command = Command::new(client);
        command.arg(port.to_string());
        let mut client = Running::start(&mut command, scratch.path(), "doh-client");
        assert!(
            client.wait(Duration::from_secs(20)).success(),
            "{}",
            client.diagnostics()
        );
        assert_eq!(
            client.output(),
            "denied\ncancelled\ntrue\ntrue\n",
            "client: {}\nserver: {}",
            client.diagnostics(),
            server.diagnostics()
        );
        assert!(
            server.wait(Duration::from_secs(20)).success(),
            "{}",
            server.diagnostics()
        );
        assert_eq!(
            server.output(),
            format!("{port}\ntrue\ntrue\ntrue\ntrue\n"),
            "{}",
            server.diagnostics()
        );
    }
}

fn engine_pem_functions(names: &[&str]) -> String {
    const PEM_FIXTURES: &str = include_str!("../../runtime-c/tests/tls_engine_fixtures.h");
    let mut fixture = String::new();
    for name in names {
        let (_, definition) = PEM_FIXTURES.split_once(&format!("{name}[] =")).unwrap();
        let mut pem = String::new();
        for line in definition
            .lines()
            .map(str::trim)
            .take_while(|line| *line != ";")
        {
            if let Some(line) = line
                .strip_prefix('"')
                .and_then(|line| line.strip_suffix("\\n\""))
            {
                pem.push_str(line);
                pem.push('\n');
            }
        }
        assert!(!pem.is_empty(), "missing {name}");
        fixture.push_str(&format!(
            "function {name}(): alloc.string.String {{ return owned({pem:?}); }}\n"
        ));
    }
    fixture
}

#[test]
fn mutual_tls_resumes_through_the_public_api() {
    let fixture = engine_pem_functions(&[
        "engine_ca_pem",
        "engine_leaf_pem",
        "engine_key_pem",
        "engine_client_pem",
    ]);
    let template = format!(
        "{fixture}\n{}",
        include_str!("tls_fixtures/mutual_resume.tn")
    );
    let scratch = Scratch::new("tls_mutual_resume");
    for asynchronous in [false, true] {
        let mut program = template.replace("@ASYNC@", if asynchronous { "async " } else { "" });
        program = program.replace("@AWAIT@", if asynchronous { "await " } else { "" });
        program = program.replace(
            "@STREAM@",
            if asynchronous {
                "AsyncTlsStream"
            } else {
                "TlsStream"
            },
        );
        for (placeholder, operation) in [
            ("@READ@", "read"),
            ("@WRITE@", "write"),
            ("@SHUTDOWN@", "shutdown_write"),
            ("@ACCEPT@", "accept"),
            ("@CONNECT@", "connect"),
            ("@SERVER@", "handshake_server"),
            ("@CLIENT@", "handshake_client"),
        ] {
            let suffix = if asynchronous {
                "_async_until"
            } else {
                "_until"
            };
            program = program.replace(placeholder, &format!("{operation}{suffix}"));
        }
        for no_gc in [false, true] {
            let exe = build(scratch.path(), "mutual_resume", &source(&program), no_gc);
            let mut server =
                Running::start(&mut Command::new(&exe), scratch.path(), "mutual-server");
            let port = server.ready_port();
            let mut command = Command::new(exe);
            command.arg(port.to_string());
            let mut client = Running::start(&mut command, scratch.path(), "mutual-client");
            assert!(
                client.wait(Duration::from_secs(20)).success(),
                "{}",
                client.diagnostics()
            );
            assert!(
                server.wait(Duration::from_secs(20)).success(),
                "{}",
                server.diagnostics()
            );
            let expected = "false\ntrue\ntrue\ntrue\nfalse\ntrue\n";
            assert_eq!(
                server.output(),
                format!("{port}\nclient-required\n{expected}"),
                "async={asynchronous} no_gc={no_gc}\nserver: {}\nclient: {}",
                server.diagnostics(),
                client.diagnostics(),
            );
            assert_eq!(
                client.output(),
                format!("rejected\n{expected}"),
                "{}",
                client.diagnostics()
            );
        }
    }
}

// This remains useful while the provider/link dependency is being integrated.
#[test]
fn all_public_sources_typecheck_before_native_linking() {
    let scratch = Scratch::new("tls_public_typecheck");
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    let mut programs = vec![
        ("config".to_owned(), config_source()),
        ("memory".to_owned(), source(MEMORY)),
        ("owning_memory".to_owned(), source(OWNED_MEMORY)),
    ];
    for case in [
        Case::Happy,
        Case::Truncated,
        Case::Expired,
        Case::NotYetValid,
        Case::WrongTrust,
        Case::UnknownName,
        Case::AlpnMismatch,
    ] {
        for server in [false, true] {
            programs.push((format!("{case:?}_{server}"), loopback_source(server, case)));
        }
    }
    let mut failures = Vec::new();
    for (name, program) in programs {
        let path = scratch.path().join(format!("{name}.tn"));
        fs::write(&path, program).unwrap();
        for no_gc in [false, true] {
            let mut command = Command::new(&tn);
            command.arg("check").arg(&path);
            if no_gc {
                command.arg("--no-gc");
            }
            let mut run = Running::start(&mut command, scratch.path(), &format!("{name}-{no_gc}"));
            if !run.wait(Duration::from_secs(30)).success() {
                failures.push(format!("{name} no_gc={no_gc}: {}", run.diagnostics()));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn engine_crl_functions() -> String {
    let fixtures = include_str!("../../runtime-c/tests/tls_engine_fixtures.h");
    let mut source = String::new();
    for name in [
        "engine_crl_good_der",
        "engine_crl_revoked_der",
        "engine_crl_unauthenticated_der",
    ] {
        let (_, definition) = fixtures.split_once(&format!("{name}[] = {{")).unwrap();
        let (bytes, _) = definition.split_once("};").unwrap();
        let values = bytes
            .split(',')
            .map(str::trim)
            .filter(|word| !word.is_empty())
            .map(|word| {
                u8::from_str_radix(word.strip_prefix("0x").unwrap(), 16)
                    .unwrap()
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join(", ");
        source.push_str(&format!(
            "function {name}(): alloc.array.Array<u8> {{ let data: [u8] = [{values}]; let result = alloc.array.Array<u8>.new(); for byte of data {{ result.push(byte); }} return result; }}\n"
        ));
    }
    source
}

#[test]
fn https_url_client_and_tls_listener_share_deadline_and_identity() {
    let scratch = Scratch::new("https");
    let dir = scratch.path();
    let pem = engine_pem_functions(&[
        "engine_ca_pem",
        "engine_ip_pem",
        "engine_key_pem",
        "engine_client_pem",
    ]);
    let crls = engine_crl_functions();
    let fixture = source(&format!(
        "{pem}\n{crls}\n{}",
        include_str!("tls_fixtures/http_https.tn")
    ));
    // The fixture leaf and root have fixed validity from 2020 through 2040.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before Unix epoch")
        .as_secs();
    let clock_case = match now {
        ..1_577_836_800 => 13,
        2_208_988_800.. => 12,
        _ => 11,
    };
    for no_gc in [false, true] {
        let exe = build(
            dir,
            if no_gc { "https_nogc" } else { "https" },
            &fixture,
            no_gc,
        );
        for asynchronous in [false, true] {
            for case in (0..11).chain([
                clock_case, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28,
            ]) {
                let client_role = if asynchronous { "3" } else { "1" };
                let server_role = if asynchronous { "2" } else { "0" };
                let mut server = (!matches!(case, 6 | 7 | 19 | 20)).then(|| {
                    Running::start(
                        Command::new(&exe)
                            .env("TN_HTTPS_ROLE", server_role)
                            .env("TN_HTTPS_CASE", case.to_string()),
                        dir,
                        "https-server",
                    )
                });
                let mut stalling_peer = None;
                let port = if case == 6 {
                    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
                    let port = listener.local_addr().unwrap().port();
                    stalling_peer = Some(std::thread::spawn(move || {
                        use std::io::Read;
                        listener.set_nonblocking(true).unwrap();
                        let until = Instant::now() + Duration::from_secs(4);
                        let mut peer = loop {
                            match listener.accept() {
                                Ok((peer, _)) => break peer,
                                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                                    assert!(Instant::now() < until, "TLS client never connected");
                                    std::thread::sleep(Duration::from_millis(2));
                                }
                                Err(err) => panic!("accept stalling TLS peer: {err}"),
                            }
                        };
                        peer.set_nonblocking(false).unwrap();
                        peer.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
                        let mut record = [0];
                        peer.read_exact(&mut record).unwrap();
                        assert_eq!(record[0], 0x16, "first record must be a TLS handshake");
                        std::thread::sleep(Duration::from_millis(1300));
                    }));
                    port
                } else {
                    server.as_mut().map(Running::ready_port).unwrap_or(1)
                };
                let host = match case {
                    1 | 8 | 10..=28 => "127.0.0.1",
                    9 => "[0:0:0:0:0:0:0:1]",
                    _ => "LOCALHOST",
                };
                let mut client = Running::start(
                    Command::new(&exe)
                        .env("TN_HTTPS_ROLE", client_role)
                        .env("TN_PLAIN_URL", format!("http://{host}:{port}/plain"))
                        .env("TN_HTTPS_CASE", case.to_string())
                        .env(
                            "TN_HTTPS_URL",
                            if matches!(case, 5 | 10) {
                                format!("wss://{host}:{port}/socket#fragment")
                            } else {
                                format!("https://{host}:{port}/secure?q=%2F#fragment")
                            },
                        ),
                    dir,
                    "https-client",
                );
                let status = client.wait(Duration::from_secs(15));
                assert!(
                    status.success(),
                    "case {case}, async={asynchronous}, no_gc={no_gc}, client {status}: {} server: {:?}",
                    client.diagnostics(),
                    server.as_ref().map(Running::diagnostics)
                );
                if let Some(peer) = stalling_peer {
                    peer.join().unwrap();
                }
                if let Some(server) = server.as_mut() {
                    assert!(
                        server.wait(Duration::from_secs(15)).success(),
                        "case {case}, async={asynchronous}, no_gc={no_gc}: {}",
                        server.diagnostics()
                    );
                }
            }
        }
    }
}
#[test]
fn https_proxy_connect_preserves_tls_identity_and_header_isolation() {
    for no_gc in [false, true] {
        run_https_proxy_connect_preserves_tls_identity_and_header_isolation(no_gc);
    }
}

fn run_https_proxy_connect_preserves_tls_identity_and_header_isolation(no_gc: bool) {
    use std::io::{Read, Write};
    use std::net::{Shutdown, TcpListener, TcpStream};
    let scratch = Scratch::new("https_connect");
    let dir = scratch.path();
    let proxy = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = proxy.local_addr().unwrap();
    let pem = engine_pem_functions(&[
        "engine_ca_pem",
        "engine_ip_pem",
        "engine_key_pem",
        "engine_client_pem",
    ]);
    let crls = engine_crl_functions();
    let fixture = include_str!("tls_fixtures/http_https.tn")
        .replace("PROXY_PORT", &address.port().to_string());
    let exe = build(
        dir,
        "proxy",
        &source(&format!("{pem}\n{crls}\n{fixture}")),
        no_gc,
    );
    for (srv, cli) in [("0", "1"), ("2", "3")] {
        let mut server = Running::start(
            Command::new(&exe)
                .env("TN_HTTPS_ROLE", srv)
                .env("TN_HTTPS_CASE", "29"),
            dir,
            "server",
        );
        let port = server.ready_port();
        let mut client = Running::start(
            Command::new(&exe)
                .env("TN_HTTPS_ROLE", cli)
                .env("TN_HTTPS_CASE", "29")
                .env("TN_HTTPS_URL", "https://127.0.0.1:8443/secure?q=%2F"),
            dir,
            "client",
        );
        proxy.set_nonblocking(true).unwrap();
        let until = Instant::now() + Duration::from_secs(8);
        let mut peer = loop {
            match proxy.accept() {
                Ok((s, _)) => break s,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(Instant::now() < until, "{}", client.diagnostics());
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(e) => panic!("{e}"),
            }
        };
        peer.set_nonblocking(false).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
        let mut bytes = Vec::new();
        while !bytes.ends_with(b"\r\n\r\n") {
            let mut b = [0; 1];
            peer.read_exact(&mut b).unwrap();
            bytes.push(b[0]);
            assert!(bytes.len() < 4096);
        }
        assert_eq!(String::from_utf8(bytes).unwrap(),String::from("CONNECT 127.0.0.1:8443 HTTP/1.1\r\nHost: 127.0.0.1:8443\r\nProxy-Authorization: Bearer proxy-only\r\n\r\n"));
        let mut upstream = TcpStream::connect(("127.0.0.1", port)).unwrap_or_else(|err| {
            panic!(
                "CONNECT upstream {port}, role={srv}, no_gc={no_gc}: {err}, server: {}, client: {}",
                server.diagnostics(),
                client.diagnostics()
            )
        });
        peer.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
            .unwrap();
        let mut tx = upstream.try_clone().unwrap();
        let mut rx = peer.try_clone().unwrap();
        let forward = std::thread::spawn(move || {
            let _ = std::io::copy(&mut rx, &mut tx);
            let _ = tx.shutdown(Shutdown::Write);
        });
        let back = std::thread::spawn(move || {
            let _ = std::io::copy(&mut upstream, &mut peer);
            let _ = peer.shutdown(Shutdown::Write);
        });
        assert!(
            client.wait(Duration::from_secs(15)).success(),
            "{}",
            client.diagnostics()
        );
        assert!(
            server.wait(Duration::from_secs(15)).success(),
            "{}",
            server.diagnostics()
        );
        forward.join().unwrap();
        back.join().unwrap();
    }
}

#[test]
fn https_proxy_connect_nested_tls_and_challenge() {
    for no_gc in [false, true] {
        run_https_proxy_connect_nested_tls_and_challenge(no_gc);
    }
}

fn run_https_proxy_connect_nested_tls_and_challenge(no_gc: bool) {
    let scratch = Scratch::new("proxy_tls");
    let dir = scratch.path();
    let reserved = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = reserved.local_addr().unwrap().port();
    let pem = engine_pem_functions(&["engine_ca_pem", "engine_ip_pem", "engine_key_pem"]);
    let fixture =
        include_str!("tls_fixtures/proxy_tls.tn").replace("PROXY_PORT", &port.to_string());
    let exe = build(
        dir,
        "proxy_tls",
        &source(&format!("{pem}\n{fixture}")),
        no_gc,
    );
    drop(reserved);
    for role in ["1", "2"] {
        let mut server = Running::start(Command::new(&exe).env("ROLE", "0"), dir, "tls-proxy");
        assert_eq!(server.ready_port(), port);
        let mut client = Running::start(Command::new(&exe).env("ROLE", role), dir, "nested");
        let status = client.wait(Duration::from_secs(15));
        let peer = server.wait(Duration::from_secs(16));
        assert!(
            status.success() && peer.success(),
            "role {role}, client {status} {}, proxy {peer} {}",
            client.diagnostics(),
            server.diagnostics()
        );
    }
}

#[test]
fn https_http2_alpn_multiplex_and_flow_control() {
    let scratch = Scratch::new("http2");
    let dir = scratch.path();
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/tls_fixtures/http2_server.cjs"
    );
    let mut server = Running::start(Command::new("node").arg(script), dir, "h2-server");
    let mut fallback = Running::start(
        Command::new("node").arg(script).arg("--http1"),
        dir,
        "h1-server",
    );
    fs::write(
        dir.join("data.bin"),
        (0..196_613).map(|i| (i % 251) as u8).collect::<Vec<_>>(),
    )
    .unwrap();
    fs::write(dir.join("empty.bin"), []).unwrap();
    let port = server.ready_port();
    let pem = engine_pem_functions(&["engine_ca_pem"]);
    let fixture = include_str!("tls_fixtures/http2.tn")
        .replace("H2_PORT", &port.to_string())
        .replace("H1_PORT", &fallback.ready_port().to_string());
    for no_gc in [false, true] {
        let name = if no_gc { "h2_owned" } else { "h2_gc" };
        let exe = build(dir, name, &source(&format!("{pem}\n{fixture}")), no_gc);
        let mut client = Running::start(Command::new(&exe).arg(dir), dir, name);
        let status = client.wait(Duration::from_secs(30));
        assert!(
            status.success(),
            "{name} {status} {}, server {}",
            client.diagnostics(),
            server.diagnostics()
        );
    }
}

// H2SPEC=/path/to/h2spec cargo test -p driver --test tls http2_conformance -- --ignored --nocapture
#[test]
#[ignore = "requires external h2spec"]
fn http2_conformance() {
    let scratch = Scratch::new("h2spec");
    let dir = scratch.path();
    let pem = engine_pem_functions(&["engine_ip_pem", "engine_key_pem"]);
    let fixture = include_str!("tls_fixtures/http2_spec.tn");
    let tool = std::env::var_os("H2SPEC").unwrap_or_else(|| "h2spec".into());
    let mut failures = Vec::new();
    for no_gc in [false, true] {
        let name = if no_gc { "spec_owned" } else { "spec_gc" };
        let exe = build(dir, name, &source(&format!("{pem}\n{fixture}")), no_gc);
        for role in ["0", "1"] {
            let bridge = concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/tls_fixtures/http2_spec.cjs"
            );
            let mut tunnel = Running::start(
                Command::new("node").arg(bridge).arg(&exe).env("ROLE", role),
                dir,
                "tunnel",
            );
            let local = tunnel.ready_port().to_string();
            let mut spec = Running::start(
                // Include cold adapter startup on busy hosts. The server still
                // enforces its own five-second request deadline.
                Command::new(&tool).args(["-t", "-k", "-o", "10", "-p", &local]),
                dir,
                "h2spec",
            );
            let status = spec.wait(Duration::from_secs(360));
            println!("{name} role={role} {}", spec.diagnostics());
            // A zero exit code alone does not prove the pinned suite ran in full.
            let complete = spec
                .output()
                .lines()
                .any(|line| line.trim() == "146 tests, 146 passed, 0 skipped, 0 failed");
            if !status.success()
                || !complete
                || tunnel.child.try_wait().unwrap().is_some()
                || tunnel.diagnostics().trim() != local
            {
                failures.push((name, role, tunnel.diagnostics()));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

// Helper for scripts/bench_h2_load.cjs. Keep the two GCs in separate executables.
#[test]
#[ignore]
fn build_h2_load() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/h2_load");
    fs::create_dir_all(&dir).unwrap();
    for (kind, pem, fixture) in [
        (
            "client",
            engine_pem_functions(&["engine_ca_pem"]),
            include_str!("tls_fixtures/http2_load.tn"),
        ),
        (
            "server",
            engine_pem_functions(&["engine_ip_pem", "engine_key_pem"]),
            include_str!("tls_fixtures/http2_load_server.tn"),
        ),
    ] {
        if std::env::var("H2_BUILD").is_ok_and(|only| only != kind) {
            continue;
        }
        for no_gc in [false, true] {
            let mode = if no_gc { "owned" } else { "gc" };
            let program = source(&format!("{pem}\n{fixture}")).replace("H2_PORT", "43582");
            build(&dir, &format!("{kind}_{mode}"), &program, no_gc);
        }
    }
}

// Run both event benchmarks serially with --ignored --nocapture --test-threads=1.
// Client rows report no_gc, mode (0 sync, 1 async) and elapsed milliseconds
// for 128 pooled GETs after 16 warmups against an independent Node peer.
#[test]
#[ignore]
fn bench_h2_client() {
    let scratch = Scratch::new("bench_h2_client");
    let dir = scratch.path();
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/tls_fixtures/http2_server.cjs"
    );
    let mut server = Running::start(Command::new("node").arg(script), dir, "peer");
    let pem = engine_pem_functions(&["engine_ca_pem"]);
    let fixture = include_str!("tls_fixtures/http2_bench.tn")
        .replace("H2_PORT", &server.ready_port().to_string());
    for no_gc in [false, true] {
        let name = if no_gc { "owned" } else { "gc" };
        let exe = build(dir, name, &source(&format!("{pem}\n{fixture}")), no_gc);
        for mode in ["0", "1"] {
            for _ in 0..5 {
                let mut client = Running::start(Command::new(&exe).env("ROLE", mode), dir, name);
                let status = client.wait(Duration::from_secs(20));
                assert!(status.success(), "{status} {}", client.diagnostics());
                println!(
                    "client {no_gc} {mode} {}",
                    client.output().trim().parse::<u64>().unwrap() as f64 / 1e6
                );
            }
        }
    }
}

// Each row: workers <no_gc> <concurrency> <client_ms> <server_cpu_ms> <peak_KiB>.
// Five fresh TLS connections per configuration. Each client times 128 POSTs
// after 16 warmups. Windows process counters cover the server alone, including warmup.
// cargo test -p driver --test tls bench_h2_workers -- --ignored --nocapture
#[cfg(windows)]
#[test]
#[ignore]
fn bench_h2_workers() {
    bench_router("18");
}

#[cfg(windows)]
#[test]
#[ignore]
fn bench_h2_async_server() {
    bench_router("19");
}

#[cfg(windows)]
fn bench_router(role: &str) {
    use std::os::windows::io::{AsRawHandle, RawHandle};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn K32GetProcessMemoryInfo(h: RawHandle, counters: *mut u32, len: u32) -> i32;
        fn GetProcessTimes(
            h: RawHandle,
            start: *mut u64,
            end: *mut u64,
            kernel: *mut u64,
            user: *mut u64,
        ) -> i32;
    }
    let scratch = Scratch::new("bench_h2");
    let dir = scratch.path();
    let pem = engine_pem_functions(&["engine_ip_pem", "engine_key_pem"]);
    let fixture = include_str!("tls_fixtures/http2_router.tn");
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/tls_fixtures/http2_client.cjs"
    );
    for no_gc in [false, true] {
        let exe = build(
            dir,
            if no_gc { "owned" } else { "gc" },
            &source(&format!("{pem}\n{fixture}")),
            no_gc,
        );
        for width in [1, 16] {
            for _ in 0..5 {
                let mut server =
                    Running::start(Command::new(&exe).env("ROLE", role), dir, "router");
                let port = server.ready_port();
                let mut peer = Running::start(
                    Command::new("node")
                        .arg(script)
                        .arg(port.to_string())
                        .arg("bench")
                        .arg(width.to_string()),
                    dir,
                    "peer",
                );
                let client = peer.wait(Duration::from_secs(15));
                let status = server.wait(Duration::from_secs(12));
                assert!(
                    client.success() && status.success(),
                    "peer {client} {}, server {status} {}",
                    peer.diagnostics(),
                    server.diagnostics()
                );
                let h = server.child.as_raw_handle();
                let (mut start, mut end, mut kernel, mut user) = (0, 0, 0, 0);
                // PROCESS_MEMORY_COUNTERS has two DWORDs followed by eight SIZE_Ts.
                let mut mem = [0usize; 8 + 8 / std::mem::size_of::<usize>()];
                let size = std::mem::size_of_val(&mem) as u32;
                unsafe {
                    assert_ne!(
                        GetProcessTimes(h, &mut start, &mut end, &mut kernel, &mut user),
                        0
                    );
                    assert_ne!(K32GetProcessMemoryInfo(h, mem.as_mut_ptr().cast(), size), 0);
                }
                let peak = mem[8 / std::mem::size_of::<usize>()];
                println!(
                    "workers {no_gc} {width} {} {} {}",
                    peer.output().trim(),
                    (kernel + user) as f64 / 10000.0,
                    peak / 1024
                );
            }
        }
    }
}

#[test]
fn https_http2_server_router() {
    let scratch = Scratch::new("h2_server");
    let dir = scratch.path();
    let pem = engine_pem_functions(&["engine_ip_pem", "engine_key_pem"]);
    let fixture = include_str!("tls_fixtures/http2_router.tn");
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/tls_fixtures/http2_client.cjs"
    );
    for no_gc in [false, true] {
        let name = if no_gc { "server_owned" } else { "server_gc" };
        let exe = build(dir, name, &source(&format!("{pem}\n{fixture}")), no_gc);
        for role in (0..18).chain([20]) {
            // Starting Node can exceed the 800 ms deadline under emulation.
            // Prepare the first peer before opening the listener. The timeout
            // still includes TLS negotiation and stalled request bodies.
            let rounds = if role == 6 || role == 7 { 2 } else { 1 };
            let mode = if rounds == 2 { 0 } else { role };
            let launch = || {
                let mut peer = Running::start_with_input(
                    Command::new("node")
                        .arg(script)
                        .arg("--wait-port")
                        .arg(mode.to_string()),
                    dir,
                    "peer",
                    Stdio::piped(),
                );
                assert_eq!(peer.ready_line(), "ready");
                peer
            };
            let mut peer = launch();
            let mut server = Running::start(
                Command::new(&exe).env("ROLE", role.to_string()),
                dir,
                "router",
            );
            let port = server.ready_port();
            for round in 0..rounds {
                use std::io::Write;
                if round != 0 {
                    peer = launch();
                }
                writeln!(peer.child.stdin.take().unwrap(), "{port}").unwrap();
                let client = peer.wait(Duration::from_secs(if mode == 20 { 70 } else { 12 }));
                if !client.success() {
                    let status = server.wait(Duration::from_secs(12));
                    panic!(
                        "{name} role {role} round {round}, peer {client} {}, server {status} {}",
                        peer.diagnostics(),
                        server.diagnostics()
                    );
                }
            }
            let status = server.wait(Duration::from_secs(12));
            assert!(
                status.success(),
                "{name} role {role}, server {status} {}",
                server.diagnostics()
            );
        }
    }
}
