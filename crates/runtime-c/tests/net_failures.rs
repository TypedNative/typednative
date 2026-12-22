//! Deterministic fault injection and first-use races, isolated from the real-runtime latency suite.
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

#[test]
fn socket_setup_and_close_failures_preserve_errors_without_leaking() {
    if !Command::new("clang")
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success())
    {
        eprintln!("skipped: clang is required");
        return;
    }
    let scratch = Scratch::new("tn_net_failures");
    let source = scratch.path().join("net_faults.c");
    let exe = scratch.path().join("net_faults.exe");
    std::fs::write(&source, include_str!("net_faults.c")).unwrap();
    std::fs::write(
        scratch.path().join("net_fragment.c"),
        runtime_c::NET_RUNTIME,
    )
    .unwrap();
    let mut build = Command::new("clang");
    build.args(["-O1", "-Wall", "-Wno-unused-function"]);
    build.arg(&source).arg("-o").arg(&exe);
    if cfg!(windows) {
        build.arg("-lws2_32");
    } else {
        build.arg("-pthread");
    }
    let built = build.output().expect("compile failure harness");
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let cases: &[&str] = if cfg!(windows) {
        &[
            "startup-race",
            "startup-failure",
            "setup",
            "close",
            "interrupted",
        ]
    } else {
        &["setup", "close", "interrupted"]
    };
    let mut failures = Vec::new();
    for &case in cases {
        let mut child = Command::new(&exe)
            .arg(case)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("run failure case");
        let started = Instant::now();
        let mut timed_out = false;
        while child.try_wait().unwrap().is_none() {
            if started.elapsed() > Duration::from_secs(15) {
                timed_out = true;
                let _ = child.kill();
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let out = child.wait_with_output().unwrap();
        eprintln!(
            "{case}:\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        if timed_out || !out.status.success() {
            failures.push((case, out.status.code(), timed_out));
        }
    }
    assert!(failures.is_empty(), "failure cases: {failures:?}");
}
