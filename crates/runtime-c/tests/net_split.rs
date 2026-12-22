//! Phase 51 §2.27: real TCP split I/O and test-only native dispatch interposition.
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

#[test]
fn split_halves_native_conformance() {
    assert!(
        Command::new("clang")
            .arg("--version")
            .output()
            .is_ok_and(|out| out.status.success()),
        "clang is required for native split conformance"
    );
    let scratch = Scratch::new("tn_net_split_native");
    let dir = scratch.path();
    let gc = dir.join("gc.c");
    let gc_object = dir.join("gc.o");
    let suite = dir.join("suite.c");
    let exe = dir.join("suite.exe");
    std::fs::write(&gc, runtime_c::GC_RUNTIME).unwrap();
    std::fs::write(&suite, include_str!("net_split_suite.c")).unwrap();
    std::fs::write(dir.join("net_fragment.c"), runtime_c::NET_RUNTIME).unwrap();
    // Keep the existing GC TU's warning policy separate from this suite's strict checks.
    let built = Command::new("clang")
        .args(["-O1", "-Wno-deprecated-declarations", "-c"])
        .arg(&gc)
        .arg("-o")
        .arg(&gc_object)
        .output()
        .expect("compile GC runtime");
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let mut build = Command::new("clang");
    build.args(["-O1", "-Wall", "-Wextra", "-Werror", "-Wno-unused-function"]);
    build.arg(&gc_object).arg(&suite).arg("-o").arg(&exe);
    if cfg!(windows) {
        build.arg("-lws2_32");
    } else {
        build.args(["-pthread", "-lm"]);
    }
    let built = build.output().expect("compile split suite");
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let cases = ["pressure", "cancel", "release", "rollback", "arm"];
    for case in cases {
        let mut child = Command::new(&exe)
            .arg(case)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("run split case");
        let started = Instant::now();
        let mut timed_out = false;
        while child.try_wait().unwrap().is_none() {
            if started.elapsed() > Duration::from_secs(25) {
                timed_out = true;
                child.kill().expect("kill stalled native suite");
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let out = child.wait_with_output().unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        eprintln!("{case}:\n{stdout}{}", String::from_utf8_lossy(&out.stderr));
        assert!(
            !timed_out && out.status.success(),
            "{case}: status={}, timed_out={timed_out}\n{stdout}\n{}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(stdout.lines().any(|line| line == "failures=0"));
    }
}
