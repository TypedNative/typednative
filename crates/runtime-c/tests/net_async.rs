use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

fn bounded_run(exe: &std::path::Path) -> Output {
    let mut child = Command::new(exe)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(30) {
            let _ = child.kill();
            let out = child.wait_with_output().unwrap();
            panic!(
                "socket suite timed out: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    child.wait_with_output().unwrap()
}

#[test]
fn socket_events_park_without_spin_and_exceed_64_registrations() {
    let scratch = Scratch::new("net_async_core");
    let suite = scratch.path().join("suite.c");
    let network = scratch.path().join("network.c");
    std::fs::write(
        &suite,
        format!(
            "{}\n#define TN_NET_ASYNC_REAL_CORE\n{}",
            runtime_c::GC_RUNTIME,
            include_str!("net_async.c")
        ),
    )
    .unwrap();
    std::fs::write(
        &network,
        runtime_c::NET_ASYNC_RUNTIME,
    )
    .unwrap();
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            let exe = scratch.path().join("suite.exe");
            let mut cmd = Command::new("clang");
            cmd.arg(&suite)
                .arg(&network)
                .arg(opt)
                .arg("-D_GNU_SOURCE")
                .arg("-DTN_ALLOC_COUNTERS")
                .arg("-Wno-deprecated-declarations")
                .arg("-o")
                .arg(&exe);
            if no_gc {
                cmd.arg("-DTN_NO_GC");
            }
            if cfg!(windows) {
                cmd.arg("-lws2_32");
            } else {
                cmd.args(["-pthread", "-lm"]);
            }
            let build = cmd.output().expect("clang");
            assert!(
                build.status.success(),
                "{}",
                String::from_utf8_lossy(&build.stderr)
            );
            let run = bounded_run(&exe);
            assert!(
                run.status.success(),
                "{opt}, no_gc={no_gc}: {}\n{}",
                String::from_utf8_lossy(&run.stdout),
                String::from_utf8_lossy(&run.stderr)
            );
        }
    }
}

#[test]
fn nonblocking_socket_progress_and_native_ownership() {
    let scratch = Scratch::new("net_async");
    let header = include_str!("../src/async_io.h");
    let native = include_str!("../src/net_async.c");
    let source = format!(
        "#include <stdint.h>\n{header}\n{}\n{native}\n{}",
        runtime_c::NET_RUNTIME,
        include_str!("net_async.c")
    );
    let c = scratch.path().join("suite.c");
    std::fs::write(&c, source).unwrap();
    for opt in ["-O0", "-O2"] {
        let exe = scratch.path().join(format!("suite{opt}.exe"));
        let mut cmd = Command::new("clang");
        cmd.arg(&c)
            .arg(opt)
            .arg("-D_GNU_SOURCE")
            .arg("-o")
            .arg(&exe);
        if cfg!(windows) {
            cmd.arg("-lws2_32");
        }
        let build = cmd.output().expect("clang");
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let run = bounded_run(&exe);
        assert!(
            run.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
    }
}
