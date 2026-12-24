//! Phase 32 §5.3 / P32.2.18 (A32-07): the runtime allocator contract.
//!
//! Every allocation path honors the requested alignment, and a request it
//! cannot honor is a fatal, explicit failure: a non-power-of-two alignment and a
//! `size + align` wrap abort with a clear message instead of returning a
//! null/weaker result. The collector path, the region path and the standard
//! library entry point are all driven directly.
//!
//! Skipped when `clang` is not on `PATH`, matching the repository's other
//! runtime tests.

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

/// Compiles a driver against the shared runtime and returns its path.
fn compile(name: &str, driver: &str) -> Result<PathBuf, String> {
    let dir = repo_root().join("target").join("runtime_c_tests");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let source = format!(
        "#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n{}{}",
        runtime_c::GC_RUNTIME,
        driver
    );
    let c_path = dir.join(format!("{name}.c"));
    let exe = dir.join(format!("{name}.exe"));
    std::fs::write(&c_path, source).map_err(|e| e.to_string())?;
    let build = Command::new("clang")
        .arg(&c_path)
        .arg("-O0")
        .arg("-Wno-deprecated-declarations")
        .args(test_support::runtime_link_args())
        .arg("-o")
        .arg(&exe)
        .output()
        .map_err(|e| format!("failed to run clang: {e}"))?;
    if !build.status.success() {
        return Err(format!(
            "clang failed for {name}:\n{}",
            String::from_utf8_lossy(&build.stderr)
        ));
    }
    Ok(exe)
}

fn run(exe: &Path) -> Result<(bool, String, String), String> {
    let output = Command::new(exe)
        .output()
        .map_err(|e| format!("failed to run {}: {e}", exe.display()))?;
    Ok((
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    ))
}

#[test]
fn alignment_is_honored_on_every_storage_path() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // The collector heap, the region arena and the standard-library entry point
    // all return an address divisible by the requested alignment.
    let driver = r#"
int main(void) {
    void* gc = tn_gc_alloc(64, 4096);
    printf("%d\n", gc != 0 && ((uintptr_t)gc % 4096) == 0);
    tn_region_enter();
    void* region = tn_default_alloc(64, 4096);
    printf("%d\n", region != 0 && ((uintptr_t)region % 4096) == 0);
    tn_region_exit();
    void* std = tn_default_alloc(64, 64);
    printf("%d\n", std != 0 && ((uintptr_t)std % 64) == 0);
    return 0;
}
"#;
    let exe = compile("tn_alloc_alignment", driver).expect("compile");
    let (ok, stdout, stderr) = run(&exe).expect("run");
    assert!(ok, "driver failed:\n{stderr}");
    assert_eq!(stdout.replace("\r\n", "\n"), "1\n1\n1\n");
}

#[test]
fn non_power_of_two_alignment_aborts_instead_of_weakening() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A 24-byte alignment is not a power of two; the runtime must not round it
    // with a `align - 1` mask and return a weaker address.
    let driver = r#"
int main(void) {
    void* p = tn_default_alloc(64, 24);
    printf("%d\n", p != 0);
    return 0;
}
"#;
    let exe = compile("tn_alloc_non_pow2", driver).expect("compile");
    let (ok, stdout, stderr) = run(&exe).expect("run");
    assert!(
        !ok,
        "a non-power-of-two alignment must abort: stdout={stdout}"
    );
    assert!(
        stdout.is_empty(),
        "the allocation must not succeed: stdout={stdout}"
    );
    assert!(
        stderr.contains("alignment is not a power of two"),
        "missing the explicit failure message: {stderr}"
    );
}

#[test]
fn allocation_size_overflow_aborts() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // `size + align` would wrap; reject it instead of under-allocating.
    let driver = r#"
int main(void) {
    void* p = tn_default_alloc((uint64_t)-4, 8);
    printf("%d\n", p != 0);
    return 0;
}
"#;
    let exe = compile("tn_alloc_overflow", driver).expect("compile");
    let (ok, stdout, stderr) = run(&exe).expect("run");
    assert!(!ok, "an overflowing size must abort: stdout={stdout}");
    assert!(
        stderr.contains("allocation size overflow"),
        "missing the explicit failure message: {stderr}"
    );
}
