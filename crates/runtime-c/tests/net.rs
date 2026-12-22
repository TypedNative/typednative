//! Phase 51 section 2.25: the bridge of `std.net` (the net fragment) on loopback, against the compiled
//! runtime. The fragment is its own translation unit, as it is in a program; the C suite
//! (`net_suite.c`) prints one `key=value` line per observation.
//!
//! Skipped when `clang` is not on `PATH`, like the repository's other runtime tests.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

fn clang_available() -> bool {
    Command::new("clang")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

const SUITE: &str = include_str!("net_suite.c");

fn run_suite() -> Result<String, String> {
    let scratch = Scratch::new("tn_net_bridge");
    let dir = scratch.path();
    let first = format!(
        "#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n{}{}",
        runtime_c::GC_RUNTIME,
        SUITE
    );
    let tu1 = dir.join("net_suite_main.c");
    let tu2 = dir.join("net_fragment.c");
    let exe = dir.join("net_suite.exe");
    std::fs::write(&tu1, first).map_err(|e| e.to_string())?;
    std::fs::write(&tu2, runtime_c::NET_RUNTIME).map_err(|e| e.to_string())?;
    let mut cmd = Command::new("clang");
    cmd.arg(&tu1)
        .arg(&tu2)
        .arg("-O1")
        .arg("-Wall")
        .arg("-Wno-deprecated-declarations")
        .arg("-Wno-unused-function")
        .arg("-o")
        .arg(&exe);
    if cfg!(windows) {
        cmd.arg("-lws2_32");
    } else if cfg!(unix) {
        cmd.args(["-pthread", "-lm"]);
    }
    let build = cmd
        .output()
        .map_err(|e| format!("failed to run clang: {e}"))?;
    if !build.status.success() {
        return Err(format!(
            "clang failed:\n{}",
            String::from_utf8_lossy(&build.stderr)
        ));
    }
    // Bound regressions in foreign waits; a broken socket event must fail, not hang the test runner.
    let mut child = Command::new(&exe)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to run the suite: {e}"))?;
    let started = Instant::now();
    loop {
        if child.try_wait().map_err(|e| e.to_string())?.is_some() {
            break;
        }
        if started.elapsed() >= Duration::from_secs(45) {
            let _ = child.kill();
            let out = child.wait_with_output().map_err(|e| e.to_string())?;
            return Err(format!(
                "suite timed out after 45 s:\n{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    if !out.status.success() {
        return Err(format!("the suite failed:\n{stdout}"));
    }
    Ok(stdout)
}

fn get<'a>(out: &'a str, key: &str) -> Option<&'a str> {
    out.lines().find_map(|line| {
        line.strip_prefix(key)
            .and_then(|rest| rest.strip_prefix('='))
    })
}

fn number(out: &str, key: &str) -> f64 {
    get(out, key)
        .unwrap_or_else(|| panic!("missing {key} in:\n{out}"))
        .parse()
        .unwrap()
}

#[test]
fn the_bridge_passes_the_loopback_conformance_suite() {
    if !clang_available() {
        eprintln!("skipped: clang is required");
        return;
    }
    let out = run_suite().expect("the suite builds and passes");
    eprintln!("{out}");
    assert_eq!(get(&out, "failures"), Some("0"), "{out}");
    assert_eq!(get(&out, "echo4"), Some("ok"), "{out}");
    // IPv6 loopback may be absent on a host; when present it echoes too.
    assert!(
        matches!(get(&out, "echo6"), Some("ok") | Some("unavailable")),
        "{out}"
    );
    assert_eq!(get(&out, "refused"), Some("-5"));
    assert_eq!(get(&out, "inuse"), Some("-3"));
    assert_eq!(get(&out, "read_timeout"), Some("-9"));
    assert_eq!(get(&out, "preset"), Some("-10"));
    assert_eq!(get(&out, "write_partial"), Some("1"));
    assert_eq!(get(&out, "half_close"), Some("ok"));
    // A signaled token wakes the wait at once; a polled token within its 20 ms slice.
    assert!(number(&out, "accept_signaled_p99") < 2.0, "{out}");
    assert!(number(&out, "accept_polled_p99") < 40.0, "{out}");
    assert!(number(&out, "read_signaled_p99") < 2.0, "{out}");
    assert!(number(&out, "read_polled_p99") < 40.0, "{out}");
    assert_eq!(get(&out, "ready_cancel"), Some("ok"), "{out}");
    assert_eq!(get(&out, "read_after_wake"), Some("ok"), "{out}");
    assert_eq!(get(&out, "peer_close"), Some("ok"), "{out}");
    assert_eq!(get(&out, "gc_during_read"), Some("ok"), "{out}");
    if cfg!(unix) {
        assert_eq!(get(&out, "interrupted_deadline"), Some("ok"), "{out}");
    }
}
