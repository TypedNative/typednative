//! Phase 51 §2.28 public resolver extension, including no-GC ownership conversion.
mod network_profiles;

use std::process::Command;
use test_support::scratch::Scratch;

const PROGRAM: &str = r#"import std.context;
import std.net;
import std.time;
import core.cancellation;
import alloc.array;
function main(ctx: std.context.ProcessContext): void {
    let all = try ctx.net.resolve("localhost", 43210) else { println("resolve-error"); return; };
    println(all.len() > 0);
    for addr of all.slice() { println(addr.port == 43210); println(addr.is_loopback()); }
    let v4 = try ctx.net.resolve_until("127.0.0.1", 0, std.time.Deadline.never()) else { println("v4-error"); return; };
    println(v4.len() > 0);
    for addr of v4.slice() { println(addr.port == 0); println(addr.is_loopback()); }
    let token = core.cancellation.CancelToken.signaled();
    let v6 = try ctx.net.resolve_cancellable("::1", 65535, token, std.time.Deadline.never()) else { println("v6-error"); return; };
    println(v6.len() > 0);
    for addr of v6.slice() { println(addr.port == 65535); println(addr.is_loopback()); }
    match (ctx.net.resolve("", 1)) { Err(.InvalidInput) => { println("invalid"); }, _ => { println("bad-invalid"); } }
    match (ctx.net.resolve("bad name", 1)) { Err(.InvalidInput) => { println("invalid"); }, _ => { println("bad-invalid"); } }
    match (ctx.net.resolve_until("localhost", 1, std.time.Deadline.after(std.time.Duration(0)))) {
        Err(.TimedOut) => { println("timeout"); }, _ => { println("bad-timeout"); }
    }
    token.cancel();
    match (ctx.net.resolve_cancellable("localhost", 1, token, std.time.Deadline.never())) {
        Err(.Cancelled) => { println("cancelled"); }, _ => { println("bad-cancel"); }
    }
}
"#;

#[test]
fn authority_resolves_all_endpoints_with_ports_deadlines_and_tokens() {
    let scratch = Scratch::new("tn_net_dns");
    let src = scratch.path().join("dns.tn");
    std::fs::write(&src, PROGRAM).unwrap();
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    let exe = scratch
        .path()
        .join(if cfg!(windows) { "dns.exe" } else { "dns" });
    for no_gc in [false, true] {
        let mut build = Command::new(&tn);
        build.arg("build").arg(&src).arg("-o").arg(&exe);
        build.args(network_profiles::flags(no_gc, "-O0"));
        let out = build.output().expect("build DNS program");
        assert!(
            out.status.success(),
            "no_gc={no_gc}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let out = Command::new(&exe).output().expect("run DNS program");
        let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
        assert!(
            out.status.success(),
            "no_gc={no_gc}: {text}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let lines: Vec<_> = text.lines().collect();
        assert!(lines.len() >= 13, "{text}");
        assert_eq!(
            &lines[lines.len() - 4..],
            &["invalid", "invalid", "timeout", "cancelled"],
            "{text}"
        );
        assert!(
            lines[..lines.len() - 4].iter().all(|s| *s == "true"),
            "{text}"
        );
    }
}

/// Exercise the actual conversion source with a separately named, test-only ABI.
/// This catches missing/duplicate Drop on successful and early-return paths.
#[test]
fn conversion_closes_its_native_owner_once_on_success_and_errors() {
    let scratch = Scratch::new("tn_dns_guard");
    let helper = scratch.path().join("dns_guard.c");
    let object = scratch.path().join("dns_guard.o");
    std::fs::write(&helper, r#"
#include <stdint.h>
#include <string.h>
#include <stdlib.h>
static int active, closed, mode;
int64_t test_dns_resolve(const uint8_t* name, int64_t len, int64_t port, int64_t ms, int64_t token) {
    if (len==6 && !memcmp(name,"native",6)) return -1;
    if (active) abort(); active=1;
    mode=len==4 && !memcmp(name,"addr",4) ? 1 : len==3 && !memcmp(name,"len",3) ? 2 : 0;
    return 1;
}
int64_t test_dns_resolve_dns(const uint8_t* name, int64_t len, int64_t port, int64_t ms, int64_t token) {
    return test_dns_resolve(name, len, port, ms, token);
}
int64_t test_dns_resolve_len(int64_t h) { if(!active || h!=1) abort(); return mode==2 ? -1 : 2; }
int64_t test_dns_resolve_addr(int64_t h,int64_t index,uint8_t* out) {
    if(!active || h!=1) abort();
    if(mode==1 && index==1) return -1;
    memset(out,0,24); out[0]=127; out[3]=1; out[16]=0x34; out[17]=0x12; return 4;
}
int64_t test_dns_resolve_close(int64_t h) { if(!active || h!=1) abort(); active=0; closed++; return 0; }
int64_t test_dns_close_count(void) { if(active) abort(); return closed; }
int64_t test_policy_check(int64_t h,int64_t op,const uint8_t* a,int64_t f,int64_t p,int64_t s,int64_t d) { (void)h;(void)op;(void)a;(void)f;(void)p;(void)s;(void)d; return 0; }
"#).unwrap();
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
            .replace("tn_net_resolve", "test_dns_resolve"),
    );
    source.push_str(
        r#"
extern(native) function test_dns_close_count(): i64;
trusted function attempt(name: string): void {
    let auth = NetAuthority(0);
    match (auth.resolve(name, 4660)) {
        Ok(addresses) => { println(addresses.len()); },
        Err(.InvalidInput) => { println("invalid"); },
        _ => { println("wrong-error"); },
    }
}
trusted function main(): void {
    attempt("ok"); println(test_dns_close_count());
    attempt("addr"); println(test_dns_close_count());
    attempt("len"); println(test_dns_close_count());
    attempt("native"); println(test_dns_close_count());
}
"#,
    );
    let src = scratch.path().join("dns_guard.tn");
    std::fs::write(&src, source).unwrap();
    let exe = scratch
        .path()
        .join(if cfg!(windows) { "guard.exe" } else { "guard" });
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    for no_gc in [false, true] {
        let mut build = Command::new(&tn);
        build
            .arg("build")
            .arg(&src)
            .arg("--link")
            .arg(&object)
            .arg("-o")
            .arg(&exe);
        build.args(network_profiles::flags(no_gc, "-O0"));
        let out = build.output().unwrap();
        assert!(
            out.status.success(),
            "no_gc={no_gc}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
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
            "2\n1\ninvalid\n2\ninvalid\n3\ninvalid\n3\n"
        );
    }
}
