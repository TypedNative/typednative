//! N5 uses test-only resolver/syscall interposition; production has no test hooks.
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

#[test]
fn bounded_resolution_owns_abandoned_work_and_preserves_system_results() {
    let scratch = Scratch::new("net_dns");
    // A cross-built test must not depend on the build host's source paths.
    for dir in ["tests", "src"] {
        std::fs::create_dir(scratch.path().join(dir)).expect("create DNS source directory");
    }
    for (path, source) in [
        ("tests/net_dns.c", include_str!("net_dns.c")),
        ("src/net.c", include_str!("../src/net.c")),
        ("src/net_dns.c", include_str!("../src/net_dns.c")),
    ] {
        std::fs::write(scratch.path().join(path), source).expect("write DNS conformance source");
    }
    for real in [false, true] {
        let exe = scratch
            .path()
            .join(if cfg!(windows) { "dns.exe" } else { "dns" });
        let mut build = Command::new("clang");
        build
            .arg("-std=c11")
            .arg("-Wall")
            .arg("-Wextra")
            .arg("-Werror")
            .arg("-Wno-unused-function")
            .arg("-Wno-unused-parameter")
            .arg(scratch.path().join("tests/net_dns.c"))
            .arg("-o")
            .arg(&exe);
        if real {
            build.arg("-DNET_DNS_REAL");
        }
        if cfg!(windows) {
            build.arg("-lws2_32");
        } else {
            build.arg("-pthread");
        }
        let out = build
            .output()
            .expect("clang is required for DNS conformance");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let modes: &[&str] = if real {
            &["real"]
        } else {
            &["latency", "pool", "init", "shutdown"]
        };
        for mode in modes {
            let mut child = Command::new(&exe)
                .arg(mode)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("run DNS conformance");
            let start = Instant::now();
            while child.try_wait().unwrap().is_none() {
                if start.elapsed() > Duration::from_secs(30) {
                    child.kill().unwrap();
                    panic!("DNS conformance timed out: {mode}");
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let out = child.wait_with_output().unwrap();
            eprintln!(
                "real={real} mode={mode}: {}",
                String::from_utf8_lossy(&out.stdout)
            );
            assert!(
                out.status.success(),
                "real={real} mode={mode}: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }
}
