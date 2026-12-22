//! Wire grammar and framing checks against the production HTTP fragment.
use std::process::Command;
use test_support::scratch::Scratch;

#[test]
fn hpack_framing_flow_control_and_multiplexing() {
    if !Command::new("clang")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        eprintln!("clang unavailable; skipping native HTTP framing test");
        return;
    }
    let scratch = Scratch::new("http2");
    let source = scratch.path().join("http2.c");
    let binary = scratch.path().join("http2.exe");
    std::fs::write(
        &source,
        format!(
            "#define TN_H2_UNIT 1\n{}\n{}",
            runtime_c::HTTP2_RUNTIME,
            include_str!("http2.c")
        ),
    )
    .unwrap();

    for opt in ["-O0", "-O2"] {
        let build = Command::new("clang")
            .args(["-std=c11", opt])
            .arg(&source)
            .arg("-o")
            .arg(&binary)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        assert!(Command::new(&binary).status().unwrap().success());
    }
}

// A thread-local counter distinguishes reuse from repeated spawn/join even
// when the OS recycles thread IDs. Also race the final dispatch with join.
#[test]
fn blocking_worker_reuse_and_shutdown() {
    run_worker_driver(include_str!("http2_worker.c"));
}

#[cfg(windows)]
#[test]
#[ignore]
fn bench_worker_dispatch() {
    run_worker_driver(include_str!("http2_dispatch.c"));
}

fn run_worker_driver(driver: &str) {
    if !Command::new("clang")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        eprintln!("clang unavailable; skipping native worker test");
        return;
    }
    let scratch = Scratch::new("h2_workers");
    let source = scratch.path().join("worker.c");
    let binary = scratch.path().join("worker.exe");
    std::fs::write(
        &source,
        format!(
        "#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n{}\n{}",
        runtime_c::GC_RUNTIME, driver
    ),
    )
    .unwrap();
    for mode in ["-DTN_NO_GC", "-UTN_NO_GC"] {
        let build = Command::new("clang")
            .args(["-O2", mode, "-Wno-deprecated-declarations"])
            .arg(&source)
            .args(cfg!(target_os = "linux").then_some("-lm"))
            .arg("-o")
            .arg(&binary)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        println!("mode {mode}");
        let mut child = Command::new(&binary).spawn().unwrap();
        let start = std::time::Instant::now();
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success(), "{mode}: {status}");
                break;
            }
            if start.elapsed().as_secs() >= 20 {
                let _ = child.kill();
                let _ = child.wait();
                panic!("worker timeout in {mode}");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}
