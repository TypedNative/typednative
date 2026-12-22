//! Spawn jobs own the child until the async result is taken.
#![cfg(any(windows, target_os = "linux"))]
use std::process::Command;
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

#[test]
fn async_spawn_reaps_unclaimed_children_and_isolates_streams() {
    check_spawn(false);
}

#[cfg(target_os = "linux")]
#[test]
fn async_spawn_preserves_deadlines_and_cleanup_without_pidfd() {
    check_spawn(true);
}

fn check_spawn(disable_pidfd: bool) {
    let scratch = Scratch::new(if disable_pidfd {
        "async-spawn-no-pidfd"
    } else {
        "async-spawn"
    });
    let src = scratch.join("spawn.c");
    std::fs::write(
        &src,
        format!("{}\n{}", runtime_c::GC_RUNTIME, include_str!("os_spawn.c")),
    )
    .unwrap();
    for no_gc in [false, true] {
        let exe = scratch.join("spawn.exe");
        let mut cc = Command::new("clang");
        cc.args([
            "-std=c11",
            "-D_GNU_SOURCE",
            "-O1",
            "-Wno-deprecated-declarations",
        ]);
        if disable_pidfd {
            cc.arg("-DTN_DISABLE_PIDFD");
        }
        if no_gc {
            cc.arg("-DTN_NO_GC");
        }
        if !cfg!(windows) {
            cc.args(["-pthread", "-lm"]);
        }
        let build = cc.arg(&src).arg("-o").arg(&exe).output().unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let mut probe = Command::new(exe).arg("parent").spawn().unwrap();
        let start = Instant::now();
        loop {
            if let Some(status) = probe.try_wait().unwrap() {
                assert!(status.success(), "no_gc={no_gc}: {status}");
                break;
            }
            if start.elapsed() > Duration::from_secs(60) {
                let _ = probe.kill();
                let _ = probe.wait();
                panic!("async spawn stalled, no_gc={no_gc}");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
