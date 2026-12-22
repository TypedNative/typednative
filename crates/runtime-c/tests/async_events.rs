use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

#[test]
fn event_tasks_park_wake_and_destroy_without_losing_ownership() {
    let scratch = Scratch::new("async-events-native");
    let source = scratch.join("events.c");
    std::fs::write(
        &source,
        format!(
            "{}\n{}\n{}",
            include_str!("async_test_warnings.h"),
            runtime_c::GC_RUNTIME,
            include_str!("async_events.c")
        ),
    )
    .unwrap();
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            let exe = scratch.join("events.exe");
            let mut command = Command::new("clang");
            command.args([
                "-std=c11",
                "-D_GNU_SOURCE",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-Wno-unused-function",
                "-Wno-unused-variable",
                "-Wno-unused-parameter",
                "-Wno-deprecated-declarations",
                opt,
                "-DTN_ALLOC_COUNTERS",
            ]);
            if no_gc {
                command.arg("-DTN_NO_GC");
            }
            if !cfg!(windows) {
                command.args(["-pthread", "-lm"]);
            }
            let built = command.arg(&source).arg("-o").arg(&exe).output().unwrap();
            assert!(
                built.status.success(),
                "{opt}, no_gc={no_gc}: {}",
                String::from_utf8_lossy(&built.stderr)
            );
            let mut child = Command::new(&exe)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let started = Instant::now();
            while child.try_wait().unwrap().is_none() {
                if started.elapsed() > Duration::from_secs(30) {
                    child.kill().unwrap();
                    let output = child.wait_with_output().unwrap();
                    panic!(
                        "event test timed out: {}",
                        String::from_utf8_lossy(&output.stderr)
                    );
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            let output = child.wait_with_output().unwrap();
            assert!(
                output.status.success(),
                "{opt}, no_gc={no_gc}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&output.stdout).trim(),
                "event lifecycle and wake propagation passed"
            );
        }
    }
}
