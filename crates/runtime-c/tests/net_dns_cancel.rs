//! A real loopback DNS server stays stalled while private channels are cancelled.
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};
use test_support::{dns_stub::DnsStub, scratch::Scratch};

fn bounded(mut command: Command) -> Output {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(60) {
            child.kill().unwrap();
            let out = child.wait_with_output().unwrap();
            panic!(
                "DNS cancellation test timed out: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    child.wait_with_output().unwrap()
}

#[test]
fn explicit_dns_stops_live_queries_and_recovers_capacity_before_server_progress() {
    let scratch = Scratch::new("net-dns-cancel-native");
    for dir in ["tests", "src"] {
        std::fs::create_dir(scratch.path().join(dir)).unwrap();
    }
    for (path, text) in [
        ("tests/net_dns_cancel.c", include_str!("net_dns_cancel.c")),
        ("tests/net_dns.c", include_str!("net_dns.c")),
        ("src/net.c", include_str!("../src/net.c")),
        ("src/net_dns.c", include_str!("../src/net_dns.c")),
        (
            "src/net_dns_cares.c",
            include_str!("../src/net_dns_cares.c"),
        ),
        ("src/net_dns_http.c", include_str!("../src/net_dns_http.c")),
        ("src/async_io.h", include_str!("../src/async_io.h")),
    ] {
        std::fs::write(scratch.path().join(path), text).unwrap();
    }
    let target = link::Target::new(String::new(), String::new(), String::new());
    let cache = std::env::var_os("TN_RUNTIME_CACHE_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| scratch.path().join("cache"));
    for opt in [0, 2] {
        let provider = link::cares_provider::build(&cache, &target, opt, false).unwrap();
        let exe = scratch.path().join(if cfg!(windows) {
            format!("dns-{opt}.exe")
        } else {
            format!("dns-{opt}")
        });
        let mut build = Command::new("clang");
        build
            .args([
                "-std=c11",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-Wno-unused-function",
                "-Wno-unused-parameter",
            ])
            .arg(format!("-O{opt}"))
            .args(&provider.compile_args)
            .arg(scratch.path().join("tests/net_dns_cancel.c"))
            .args(&provider.archives)
            .arg("-o")
            .arg(&exe);
        for lib in &provider.libs {
            build.arg(format!("-l{lib}"));
        }
        let output = bounded(build);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        for mode in [
            "numeric",
            "errors",
            "active",
            "leaves",
            "deadline",
            "isolation",
            "latency",
            "aliases",
            "mixed",
            "races",
            "wire",
            "http",
        ] {
            let marker = scratch.path().join(format!("receipts-{opt}-{mode}"));
            let server = DnsStub::with_receipt_marker(&marker);
            let mut run = Command::new(&exe);
            run.arg(mode)
                .env("TN_DNS_CARES_TEST_SERVER", server.endpoint().to_string())
                .env("TN_DNS_TEST_RECEIPTS", &marker);
            if mode == "aliases" {
                let aliases = scratch.path().join("hostaliases");
                std::fs::write(&aliases, "alias redirected.test\n").unwrap();
                run.env("HOSTALIASES", aliases);
            }
            let output = bounded(run);
            eprintln!("O{opt} {mode}: {}", String::from_utf8_lossy(&output.stdout));
            assert!(
                output.status.success(),
                "O{opt} {mode}: {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            if matches!(mode, "active" | "leaves") {
                assert!(server.received_prefix("hold") >= 16);
            }
            if mode == "aliases" {
                assert_eq!(server.received_count("alias"), 2);
                assert_eq!(server.received_count("redirected.test"), 0);
            }
            if mode == "deadline" {
                assert!(server.tcp_received_count() > 0);
            }
        }
    }
}
