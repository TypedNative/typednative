//! Async DNS public contracts, using only local resolver inputs.
mod network_profiles;

use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

fn bounded(mut command: Command) -> Output {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let started = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed() > Duration::from_secs(60) {
            child.kill().unwrap();
            let out = child.wait_with_output().unwrap();
            panic!(
                "DNS public test timed out: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    child.wait_with_output().unwrap()
}

const PROGRAM: &str = r#"import std.context;
import std.net;
import std.time;
import core.cancellation;
import alloc.array;
async function run(read auth: std.net.NetAuthority): void {
    let all = try await auth.resolve_async("localhost", 43210) else { println("resolve-error"); return; };
    println(all.len() > 0);
    for addr of all.slice() { println(addr.port == 43210 && addr.is_loopback()); }
    let v4 = try await auth.resolve_async_until("127.0.0.1", 0, std.time.Deadline.never()) else { println("v4-error"); return; };
    println(v4.len() > 0);
    for addr of v4.slice() { println(addr.port == 0 && addr.is_loopback()); }
    let token = core.cancellation.CancelToken.signaled();
    let v6 = try await auth.resolve_async_cancellable("::1", 65535, token, std.time.Deadline.never()) else { println("v6-error"); return; };
    println(v6.len() > 0);
    for addr of v6.slice() { println(addr.port == 65535 && addr.is_loopback()); }
    match (await auth.resolve_async("bad name", 1)) { Err(.InvalidInput) => { println("invalid"); }, _ => { println("bad-invalid"); } }
    match (await auth.resolve_async_until("localhost", 1, std.time.Deadline.after(std.time.Duration(0)))) {
        Err(.TimedOut) => { println("timeout"); }, _ => { println("bad-timeout"); }
    }
    token.cancel();
    match (await auth.resolve_async_cancellable("localhost", 1, token, std.time.Deadline.never())) {
        Err(.Cancelled) => { println("cancelled"); }, _ => { println("bad-cancel"); }
    }
    match (await auth.resolve_async_cancellable("bad name", 1, token, std.time.Deadline.after(std.time.Duration(0)))) {
        Err(.InvalidInput) => { println("invalid-first"); }, _ => { println("bad-precedence"); }
    }
    let rules = std.net.NetRestrictions.new();
    let denied = try auth.restrict(rules) else { println("restrict-error"); return; };
    match (await denied.resolve_async("localhost", 1)) {
        Err(.PermissionDenied) => { println("denied"); }, _ => { println("bad-authority"); }
    }
}
function main(ctx: std.context.ProcessContext): void { await run(ctx.net); }
"#;

#[test]
fn async_resolver_preserves_endpoints_errors_and_ownership() {
    let scratch = Scratch::new("tn_net_dns_async");
    let src = scratch.path().join("dns_async.tn");
    std::fs::write(&src, PROGRAM).unwrap();
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    let exe = scratch
        .path()
        .join(if cfg!(windows) { "dns.exe" } else { "dns" });
    for &opt in network_profiles::optimizations() {
        for no_gc in [false, true] {
            eprintln!("async DNS public matrix: {opt} no_gc={no_gc}");
            let mut build = Command::new(&tn);
            build.arg("build").arg(&src).arg(opt).arg("-o").arg(&exe);
            if no_gc {
                build.arg("--no-gc");
            }
            let out = build.output().unwrap();
            assert!(
                out.status.success(),
                "{opt} no_gc={no_gc}: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            let mut run = Command::new(&exe);
            run.env("TN_GC_THRESHOLD", "1");
            let out = bounded(run);
            let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
            assert!(
                out.status.success(),
                "{opt} no_gc={no_gc}: {text}{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let lines: Vec<_> = text.lines().collect();
            assert!(lines.len() >= 9, "{text}");
            assert_eq!(
                &lines[lines.len() - 5..],
                &["invalid", "timeout", "cancelled", "invalid-first", "denied"],
                "{text}"
            );
            assert!(
                lines[..lines.len() - 5].iter().all(|s| *s == "true"),
                "{text}"
            );
            eprintln!("async DNS public matrix passed: {opt} no_gc={no_gc}");
        }
    }
}
