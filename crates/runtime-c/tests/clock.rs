//! Phase 51 section 2.9: the monotonic clock provider `tn_clock_monotonic_ns`.
//!
//! The provider is `QueryPerformanceCounter` on Windows and `clock_gettime(CLOCK_MONOTONIC)`
//! elsewhere (the POSIX branch is type-checked on every platform by `posix_backend.rs`; it is
//! executed only on a POSIX host). The failure path (an OS error aborts with a
//! `typednative: clock ...` line) cannot be forced, so it is recorded here, not faked.
//!
//! Skipped when `clang` is not on `PATH`, like the repository's other runtime tests.

use std::path::{Path, PathBuf};
use std::process::Command;

fn clang_available() -> bool {
    Command::new("clang")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

#[test]
fn the_monotonic_clock_never_goes_backwards_and_advances() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let dir = repo_root().join("target").join("runtime_c_tests");
    std::fs::create_dir_all(&dir).unwrap();
    let driver = r#"
int main(void) {
    int64_t first = tn_clock_monotonic_ns();
    int64_t previous = first;
    int64_t distinct = 0;
    for (int i = 0; i < 2000000; i++) {
        int64_t now = tn_clock_monotonic_ns();
        if (now < previous) { printf("backwards %lld %lld\n", (long long)previous, (long long)now); return 1; }
        if (now != previous) distinct++;
        previous = now;
    }
    if (first < 0) { printf("negative\n"); return 1; }
    if (previous == first) { printf("stuck\n"); return 1; }
    printf("ok %d\n", distinct > 0);
    return 0;
}
"#;
    let source = format!(
        "#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n{}{}",
        runtime_c::GC_RUNTIME,
        driver
    );
    let c_path = dir.join("clock.c");
    let exe = dir.join("clock.exe");
    std::fs::write(&c_path, source).unwrap();
    let build = Command::new("clang")
        .arg(&c_path)
        .arg("-O0")
        .arg("-Wno-deprecated-declarations")
        .args(test_support::runtime_link_args())
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "clang failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&exe).output().unwrap();
    let out = String::from_utf8_lossy(&run.stdout);
    assert!(run.status.success(), "clock run failed: {out}");
    assert_eq!(out.trim(), "ok 1");
}
