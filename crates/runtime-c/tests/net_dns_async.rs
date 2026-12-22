//! Bounded async DNS native ownership; the probe is driven through its fixed ABI.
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
        if started.elapsed() > Duration::from_secs(30) {
            child.kill().unwrap();
            let out = child.wait_with_output().unwrap();
            panic!(
                "DNS native test timed out: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    child.wait_with_output().unwrap()
}

fn materialize(scratch: &Scratch) {
    for dir in ["tests", "src"] {
        std::fs::create_dir(scratch.path().join(dir)).unwrap();
    }
    for (path, source) in [
        ("tests/net_dns_async.c", include_str!("net_dns_async.c")),
        (
            "tests/net_dns_async_core.c",
            include_str!("net_dns_async_core.c"),
        ),
        ("tests/net_dns.c", include_str!("net_dns.c")),
        ("src/net.c", include_str!("../src/net.c")),
        ("src/net_dns.c", include_str!("../src/net_dns.c")),
        (
            "src/async_runtime.h",
            include_str!("../src/async_runtime.h"),
        ),
    ] {
        std::fs::write(scratch.path().join(path), source).unwrap();
    }
    std::fs::write(
        scratch.path().join("src/async_io.h"),
        include_str!("../src/async_io.h"),
    )
    .unwrap();
}

#[test]
fn async_dns_bounded_admission_and_native_ownership() {
    let scratch = Scratch::new("net_dns_async");
    materialize(&scratch);
    for opt in ["-O0", "-O2"] {
        for real in [false, true] {
            let exe = scratch
                .path()
                .join(if cfg!(windows) { "dns.exe" } else { "dns" });
            let mut build = Command::new("clang");
            build
                .args([
                    "-std=c11",
                    opt,
                    "-Wall",
                    "-Wextra",
                    "-Werror",
                    "-Wno-unused-function",
                    "-Wno-unused-parameter",
                ])
                .arg(scratch.path().join("tests/net_dns_async.c"))
                .arg("-o")
                .arg(&exe);
            if real {
                build.arg("-DNET_DNS_REAL");
            }
            build.arg(if cfg!(windows) {
                "-lws2_32"
            } else {
                "-pthread"
            });
            let out = build.output().unwrap();
            assert!(
                out.status.success(),
                "{opt} real={real}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let mut run = Command::new(&exe);
            run.arg(if real { "real" } else { "fake" });
            let out = bounded(run);
            assert!(
                out.status.success(),
                "{opt} real={real}: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }
}

#[test]
fn async_dns_real_executor_replaces_waits_and_balances_no_gc_frames() {
    let scratch = Scratch::new("net_dns_async_core");
    materialize(&scratch);
    let suite = scratch.path().join("suite.c");
    std::fs::write(
        &suite,
        format!(
            "{}\n{}",
            runtime_c::GC_RUNTIME,
            r#"
#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
void dns_async_core_suite(void);
int main(void) {
#ifndef TN_NO_GC
    int bottom = 0; tn_gc_init(&bottom);
#endif
    uint64_t before = tn_alloc_count() - tn_free_count();
    dns_async_core_suite();
#ifdef TN_NO_GC
    assert(tn_alloc_count() - tn_free_count() == before);
#else
    (void)before;
#endif
    puts("real executor DNS lifecycle passed"); return 0;
}
"#
        ),
    )
    .unwrap();
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            for real in [false, true] {
                let exe = scratch
                    .path()
                    .join(if cfg!(windows) { "core.exe" } else { "core" });
                let mut build = Command::new("clang");
                build
                    .args([
                        "-std=c11",
                        "-D_GNU_SOURCE",
                        "-DTN_ALLOC_COUNTERS",
                        opt,
                        "-Wno-deprecated-declarations",
                    ])
                    .arg(&suite)
                    .arg(scratch.path().join("tests/net_dns_async_core.c"))
                    .arg("-o")
                    .arg(&exe);
                if no_gc {
                    build.arg("-DTN_NO_GC");
                }
                if real {
                    build.arg("-DNET_DNS_REAL");
                }
                if cfg!(windows) {
                    build.arg("-lws2_32");
                } else {
                    build.args(["-pthread", "-lm"]);
                }
                let out = build.output().unwrap();
                assert!(
                    out.status.success(),
                    "{opt} no_gc={no_gc} real={real}: {}",
                    String::from_utf8_lossy(&out.stderr)
                );
                let out = bounded(Command::new(&exe));
                assert!(
                    out.status.success(),
                    "{opt} no_gc={no_gc} real={real}: {}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
            }
        }
    }
}
