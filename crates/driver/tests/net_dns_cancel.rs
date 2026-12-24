//! Phase 51 rev62 section2.47 public DNS contracts and sole-owner conversion.
mod network_profiles;

use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

fn compiler() -> std::ffi::OsString {
    std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into())
}

fn bounded(command: Command) -> Output {
    bounded_for(command, Duration::from_secs(60))
}

// The first build may also compile the bundled c-ares provider.
fn compile(command: Command) -> Output {
    bounded_for(command, Duration::from_secs(600))
}

fn bounded_for(mut command: Command, timeout: Duration) -> Output {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let started = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed() > timeout {
            child.kill().unwrap();
            let out = child.wait_with_output().unwrap();
            panic!(
                "DNS cancel public test {command:?} timed out after {timeout:?}: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    child.wait_with_output().unwrap()
}

fn success(out: Output) -> String {
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}

fn matrix(source: &str, expected: &str, only_no_gc: bool) {
    let scratch = Scratch::new(if only_no_gc {
        "tn_dns_cancel_balance"
    } else {
        "tn_dns_cancel_public"
    });
    let src = scratch.path().join("dns_cancel.tn");
    std::fs::write(&src, source).unwrap();
    for &opt in network_profiles::optimizations() {
        for no_gc in [false, true] {
            if only_no_gc && !no_gc {
                continue;
            }
            eprintln!("DNS public contract: {opt} no_gc={no_gc}");
            let exe = scratch
                .path()
                .join(format!("contract{}", std::env::consts::EXE_SUFFIX));
            let mut build = Command::new(compiler());
            build
                .current_dir(scratch.path())
                .arg("build")
                .args(network_profiles::flags(no_gc, opt))
                .arg(&src)
                .arg("-o")
                .arg(&exe);
            success(compile(build));
            let mut run = Command::new(&exe);
            run.current_dir(scratch.path()).env("TN_GC_THRESHOLD", "1");
            assert_eq!(
                success(bounded(run)),
                expected.replace("\r\n", "\n"),
                "{opt} no_gc={no_gc}"
            );
        }
    }
}

#[test]
fn explicit_dns_endpoints_validation_authority_and_stop_precedence() {
    matrix(
        include_str!("../../../tests/net_dns/public_contract.tn"),
        include_str!("../../../tests/net_dns/public_contract.expected"),
        false,
    );
}

#[test]
fn explicit_dns_no_gc_results_and_cold_frames_balance() {
    matrix(
        include_str!("../../../tests/net_dns/no_gc_balance.tn"),
        "true\n",
        true,
    );
}

#[test]
fn explicit_dns_api_and_static_loans() {
    let scratch = Scratch::new("tn_dns_cancel_check");
    for (name, source, diagnostic) in [
        (
            "surface",
            include_str!("../../../tests/net_dns/api_surface.tn"),
            None,
        ),
        (
            "token",
            include_str!("../../../tests/net_dns/token_loan.tn"),
            Some("E1103"),
        ),
        (
            "parallel",
            include_str!("../../../tests/net_dns/parallel_suspend.tn"),
            Some("E4706"),
        ),
    ] {
        let src = scratch.path().join(format!("{name}.tn"));
        std::fs::write(&src, source).unwrap();
        let mut cmd = Command::new(compiler());
        cmd.arg("check").arg(src);
        let out = bounded(cmd);
        if let Some(code) = diagnostic {
            assert!(!out.status.success());
            assert!(
                String::from_utf8_lossy(&out.stderr).contains(code),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
        } else {
            success(out);
        }
    }
}

/// Exercise the actual conversion source with a separately named, test-only ABI.
/// This catches missing/duplicate Drop on successful and early-return paths.
#[test]
fn explicit_conversion_closes_native_owner_once_on_success_and_errors() {
    let scratch = Scratch::new("tn_dns_cancel_guard");
    let helper = scratch.path().join("dns_guard.c");
    let object = scratch.path().join("dns_guard.o");
    std::fs::write(&helper, r#"
#include <stdint.h>
#include <string.h>
#include <stdlib.h>
#include "async_runtime.h"
static int active, closed, mode, factories, leaf_drops;
extern void tn_gc_collect(void);
int64_t test_dns_resolve(const uint8_t* name, int64_t len, int64_t port, int64_t ms, int64_t token) {
    if (len==6 && !memcmp(name,"native",6)) return -1;
    if (active) abort(); active=1;
    mode=len==4 && !memcmp(name,"addr",4) ? 1 : len==3 && !memcmp(name,"len",3) ? 2 : 0;
    return 1;
}
int64_t test_dns_resolve_len(int64_t h) { if(!active || h!=1) abort(); return mode==2 ? -1 : 2; }
int64_t test_dns_resolve_addr(int64_t h,int64_t index,uint8_t* out) {
    if(!active || h!=1) abort();
    if(mode==1 && index==1) return -1;
    memset(out,0,24); out[0]=127; out[3]=1; out[16]=0x34; out[17]=0x12; return 4;
}
int64_t test_dns_resolve_close(int64_t h) { if(!active || h!=1) abort(); active=0; closed++; return 0; }
typedef struct { uint8_t name[32]; int64_t len, port, step; } test_input;
static int64_t test_resume(void* data, void* output) {
    test_input* in = (test_input*)data;
    if (!in->step++) return 0;
    if (getenv("TN_DNS_WRAPPER_COLLECT")) tn_gc_collect();
    int64_t* out = (int64_t*)output;
    out[0] = in->len == 5 && !memcmp(in->name,"other",5) ? -99 : test_dns_resolve(in->name,in->len,in->port,-1,0);
    out[1] = 4242;
    return 1;
}
static void test_destroy(void* data, void* output, int64_t mode) {
    (void)data;
    int64_t* out = (int64_t*)output;
    if (mode != 2 && out[0] > 0) test_dns_resolve_close(out[0]);
    leaf_drops++;
}
uintptr_t test_async_dns(const uint8_t* name, int64_t len, int64_t port, int64_t deadline, int64_t token) {
    (void)deadline; (void)token;
    if (len < 0 || len > 32) abort();
    tn_async_spec spec = {sizeof(test_input), _Alignof(test_input), 16, 8, 0, 0, test_resume, test_destroy};
    uintptr_t task = tn_async_new(&spec);
    test_input* in = (test_input*)tn_async_data(task);
    memcpy(in->name,name,(size_t)len); in->len=len; in->port=port;
    factories++;
    return task;
}
int64_t test_factory_count(void) { return factories; }
int64_t test_leaf_drops(void) { return leaf_drops; }
int64_t test_dns_close_count(void) { if(active) abort(); return closed; }
int64_t test_policy_check(int64_t h,int64_t op,const uint8_t* a,int64_t f,int64_t p,int64_t s,int64_t d) { (void)h;(void)op;(void)a;(void)f;(void)p;(void)s;(void)d; return 0; }
"#).unwrap();
    std::fs::write(
        scratch.path().join("async_runtime.h"),
        include_str!("../../runtime-c/src/async_runtime.h"),
    )
    .unwrap();
    let out = Command::new("clang")
        .arg("-c")
        .arg(&helper)
        .arg("-o")
        .arg(&object)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut source = include_str!("../../resolve/src/std_net.tn").to_owned();
    source.push('\n');
    source.push_str(
        &include_str!("../../resolve/src/std_net_authority.tn")
            .replace("tn_net_policy_check", "test_policy_check"),
    );
    source.push('\n');
    source.push_str(
        &include_str!("../../resolve/src/std_net_dns.tn")
            .replace("tn_net_resolve_dns", "test_dns_resolve")
            .replace("tn_net_resolve_", "test_dns_resolve_"),
    );
    source.push_str(include_str!("../../resolve/src/std_net_async_core.tn"));
    source.push_str(
        &include_str!("../../resolve/src/std_net_dns_async.tn")
            .replace("tn_net_async_resolve_dns_task", "test_async_dns")
            .replace("tn_net_resolve_", "test_dns_resolve_"),
    );
    source.push_str(
        r#"
extern(native) function test_factory_count(): i64;
extern(native) function test_leaf_drops(): i64;
extern(native) function test_dns_close_count(): i64;
trusted function attempt(name: string): void {
    let auth = NetAuthority(0);
    match (auth.resolve_dns(name, 4660)) {
        Ok(addresses) => { println(addresses.len()); },
        Err(.InvalidInput) => { println("invalid"); },
        _ => { println("wrong-error"); },
    }
}
trusted async function attempt_async(read auth: NetAuthority, name: string): void {
    match (await auth.resolve_dns_async(name, 4660)) {
        Ok(addresses) => { println(addresses.len()); },
        Err(.InvalidInput) => { println("invalid"); },
        Err(.Other(code)) => { println(code); },
        _ => { println("wrong-error"); },
    }
}
trusted function main(): void {
    attempt("ok"); println(test_dns_close_count());
    attempt("addr"); println(test_dns_close_count());
    attempt("len"); println(test_dns_close_count());
    attempt("native"); println(test_dns_close_count());
    let auth = NetAuthority(0);
    let token = cancel.CancelToken.signaled();
    { let cold = auth.resolve_dns_async("ok", 4660); }
    { let cold = auth.resolve_dns_async_until("ok", 4660, time.Deadline.never()); }
    { let cold = auth.resolve_dns_async_cancellable("ok", 4660, token, time.Deadline.never()); }
    println(test_factory_count());
    await attempt_async(auth, "ok"); println(test_dns_close_count());
    await attempt_async(auth, "addr"); println(test_dns_close_count());
    await attempt_async(auth, "len"); println(test_dns_close_count());
    await attempt_async(auth, "native"); println(test_dns_close_count());
    await attempt_async(auth, "other"); println(test_dns_close_count());
    println(test_factory_count()); println(test_leaf_drops());
}
"#,
    );
    let src = scratch.path().join("dns_guard.tn");
    std::fs::write(&src, source).unwrap();
    let exe = scratch
        .path()
        .join(if cfg!(windows) { "guard.exe" } else { "guard" });
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    for &opt in network_profiles::optimizations() {
        for no_gc in [false, true] {
            let mut build = Command::new(&tn);
            build
                .arg("build")
                .arg(opt)
                .arg(&src)
                .arg("--link")
                .arg(&object)
                .arg("-o")
                .arg(&exe);
            if no_gc {
                build.arg("--no-gc");
            }
            let out = build.output().unwrap();
            assert!(
                out.status.success(),
                "no_gc={no_gc}: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            let mut run = Command::new(&exe);
            if !no_gc {
                run.env("TN_DNS_WRAPPER_COLLECT", "1");
            }
            let out = bounded(run);
            assert!(
                out.status.success(),
                "no_gc={no_gc}: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
                "2\n1\ninvalid\n2\ninvalid\n3\ninvalid\n3\n0\n2\n4\ninvalid\n5\ninvalid\n6\ninvalid\n6\n4242\n6\n5\n5\n"
            );
        }
    }
}
use std::io::Write;
use std::net::{SocketAddr, TcpListener};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use test_support::dns_stub::DnsStub;

struct ReceiptGate {
    endpoint: SocketAddr,
    stop: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl ReceiptGate {
    fn new(server: Arc<DnsStub>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let endpoint = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let notice = stop.clone();
        let worker = std::thread::spawn(move || {
            let mut client = None;
            let mut signalled = false;
            while !notice.load(Ordering::Relaxed) {
                if client.is_none() && !signalled {
                    match listener.accept() {
                        Ok((stream, _)) => client = Some(stream),
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                        Err(e) => panic!("DNS receipt gate: {e}"),
                    }
                }
                if !signalled
                    && (0..4).all(|i| server.received_count(&format!("holdstall{i}.test")) >= 2)
                {
                    if let Some(mut stream) = client.take() {
                        stream.write_all(&[1]).unwrap();
                        signalled = true;
                    }
                }
                if (0..4).all(|i| server.received_count(&format!("holdfresh{i}.test")) >= 2) {
                    server.release_held_prefix("holdfresh");
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        Self {
            endpoint,
            stop,
            worker: Some(worker),
        }
    }
}
impl Drop for ReceiptGate {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let result = self.worker.take().unwrap().join();
        if !std::thread::panicking() {
            result.unwrap();
        }
    }
}

#[test]
fn explicit_dns_wire_cancel_recovers_four_channels_and_tcp_fallback() {
    let scratch = Scratch::new("tn_dns_cancel_wire");
    for &opt in network_profiles::optimizations() {
        for no_gc in [false, true] {
            eprintln!("DNS public wire: {opt} no_gc={no_gc}");
            let server = Arc::new(DnsStub::new());
            let gate = ReceiptGate::new(server.clone());
            let source = include_str!("../../../tests/net_dns/wire_cancel.tn")
                .replace("return 1;", &format!("return {};", gate.endpoint.port()))
                .replace(
                    "class DnsRoot",
                    if no_gc {
                        "struct DnsRoot"
                    } else {
                        "class DnsRoot"
                    },
                )
                .replace(
                    "tn_gc_collect();",
                    if no_gc { "" } else { "tn_gc_collect();" },
                )
                .replace(
                    "return true;",
                    if no_gc {
                        "return false;"
                    } else {
                        "return true;"
                    },
                );
            let src = scratch.path().join("wire.tn");
            let exe = scratch
                .path()
                .join(if cfg!(windows) { "wire.exe" } else { "wire" });
            std::fs::write(&src, source).unwrap();
            let mut build = Command::new(compiler());
            build
                .args(["build", opt])
                .arg(&src)
                .arg("-o")
                .arg(&exe)
                .env("TN_TEST_DNS_CARES", "1");
            if no_gc {
                build.arg("--no-gc");
            }
            success(compile(build));
            let mut run = Command::new(&exe);
            run.env("TN_DNS_CARES_TEST_SERVER", server.endpoint().to_string())
                .env("TN_GC_THRESHOLD", "1");
            assert_eq!(success(bounded(run)), "true\ncancelled\ncancelled\ncancelled\ncancelled\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntimeout\ntimeout\nnxdomain\ntrue\ntrue\n", "{opt} no_gc={no_gc}");
            for i in 0..4 {
                assert!(server.received_count(&format!("holdstall{i}.test")) >= 2);
                assert!(server.received_count(&format!("holdfresh{i}.test")) >= 2);
            }
            assert!(server.received_count("holdtimeout0.test") >= 2);
            assert!(server.received_count("holdtimeout1.test") >= 2);
            assert!(
                server.tcp_received_count() >= 2,
                "both A and AAAA use TCP after truncation"
            );
            assert_eq!(
                server.received_prefix("holdstall"),
                8,
                "cancelled channels retransmitted"
            );
        }
    }
}

#[test]
fn dns_options_use_the_selected_server_tcp_and_search_suffix() {
    let server = DnsStub::new();
    let scratch = Scratch::new("dns_options");
    let src = scratch.path().join("options.tn");
    let exe = scratch
        .path()
        .join(format!("options{}", std::env::consts::EXE_SUFFIX));
    let source = r#"import std.context;
import std.net;
import std.time;
import alloc.array;
function main(ctx: std.context.ProcessContext): void {
    let options = std.net.DnsOptions.new();
    options.server = std.net.SocketAddr.loopback_v4(@PORT@);
    options.transport = std.net.DnsTransport.Tcp;
    options.search_domains.push("example.test");
    options.ndots = 2;
    let deadline = std.time.Deadline.after(std.time.Duration(4000000000));
    let rules = std.net.NetRestrictions.new();
    rules.allow_resolve();
    let resolve_only = try ctx.net.restrict(rules) else { return; };
    match (resolve_only.resolve_dns_with_options_until("denied.test", 321, options, deadline)) {
        Err(.PermissionDenied) => { println("denied"); }, _ => {}
    }
    let server = std.net.SocketAddr.loopback_v4(@PORT@);
    let connect = try rules.allow(std.net.NetOperation.Connect, server, server.port, server.port) else { return; };
    let permitted = try ctx.net.restrict(rules) else { return; };
    let addresses = try permitted.resolve_dns_with_options_until("node.inner", 321, options, deadline) else { return; };
    println(addresses.len() == 2 && addresses.slice()[0].port == 321 && addresses.slice()[0].is_loopback());
    let async_addresses = try await ctx.net.resolve_dns_async_with_options_until("node.inner", 322, options, deadline) else { return; };
    println(async_addresses.len() == 2 && async_addresses.slice()[0].port == 322 && async_addresses.slice()[0].is_loopback());
    let absolute = try ctx.net.resolve_dns_with_options_until("node.", 323, options, deadline) else { return; };
    println(absolute.len() == 2);
    let name = try std.net.DomainName.parse("bücher.test.") else { return; };
    let typed = try permitted.resolve_dns_domain_until(name, 326, options, deadline) else { return; };
    println(typed.len() == 2 && typed.slice()[0].port == 326);
    let typed_async = try await permitted.resolve_dns_domain_async_until(name, 327, options, deadline) else { return; };
    println(typed_async.len() == 2 && typed_async.slice()[0].port == 327);
    options.transport = std.net.DnsTransport.UdpWithTcpFallback;
    match (permitted.resolve_dns_with_options_until("denied.test", 324, options, deadline)) {
        Err(.PermissionDenied) => { println("denied-udp"); }, _ => {}
    }
    let fallback = try ctx.net.resolve_dns_with_options_until("tcp.test.", 324, options, deadline) else { return; };
    println(fallback.len() == 2);
    options.search_domains.push("bad..suffix");
    match (ctx.net.resolve_dns_with_options_until("invalid", 325, options, deadline)) {
        Err(.InvalidInput) => { println("invalid"); }, _ => {}
    }
}
"#
    .replace("@PORT@", &server.endpoint().port().to_string());
    std::fs::write(&src, source).unwrap();
    for no_gc in [false, true] {
        let mut compiler = Command::new(compiler());
        compiler.arg("build").arg(&src).arg("-o").arg(&exe);
        compiler.args(network_profiles::flags(no_gc, "-O0"));
        let built = compiler.output().unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        assert_eq!(
            success(bounded(Command::new(&exe))),
            "denied\ntrue\ntrue\ntrue\ntrue\ntrue\ndenied-udp\ntrue\ninvalid\n"
        );
    }
    assert_eq!(server.received_count("node.inner.example.test"), 8);
    assert_eq!(server.received_count("node"), 4);
    assert_eq!(server.received_count("tcp.test"), 8);
    assert_eq!(server.received_count("xn--bcher-kva.test"), 8);
    assert_eq!(server.tcp_received_count(), 24);
    assert_eq!(server.received_prefix("invalid"), 0);
    assert_eq!(server.received_count("denied.test"), 0);
}
