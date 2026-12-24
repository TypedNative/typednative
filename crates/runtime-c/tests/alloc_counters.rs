//! Phase 18 section 14: the allocation counters are a runtime variant, never the default.
//!
//! Without `TN_ALLOC_COUNTERS` the runtime has no counter symbol (a normal build pays
//! nothing); with it, every block taken from the system or the collector is counted, and a
//! block released through `tn_system_free` is counted as a free, so under `TN_NO_GC`
//! allocations and frees pair and the collecting runtime reports churn and no frees.
//!
//! Skipped when `clang` is not on `PATH`, like the repository's other runtime tests.

use std::path::{Path, PathBuf};
use std::process::Command;

fn tool_available(name: &str) -> bool {
    Command::new(name)
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn dir() -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("target")
        .join("runtime_c_tests");
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn source(defines: &str, driver: &str) -> String {
    format!(
        "{defines}#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n{}{}",
        runtime_c::GC_RUNTIME,
        driver
    )
}

fn compile(name: &str, text: &str, extra: &[&str]) -> PathBuf {
    let d = dir();
    let c = d.join(format!("{name}.c"));
    let out = d.join(format!("{name}.exe"));
    std::fs::write(&c, text).unwrap();
    let build = Command::new("clang")
        .arg(&c)
        .arg("-O0")
        .arg("-Wno-deprecated-declarations")
        .args(extra)
        .args(test_support::runtime_link_args())
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "clang failed for {name}:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    out
}

fn run(exe: &Path) -> String {
    let out = Command::new(exe).output().unwrap();
    assert!(out.status.success(), "{} failed", exe.display());
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn a_normal_build_has_no_counting_code() {
    if !tool_available("clang") || !tool_available("llvm-nm") {
        eprintln!("skipping: clang or llvm-nm is not on PATH");
        return;
    }
    let d = dir();
    for (name, defines, expect) in [
        ("counters_off", "", false),
        ("counters_on", "#define TN_ALLOC_COUNTERS 1\n", true),
    ] {
        let c = d.join(format!("{name}.c"));
        let o = d.join(format!("{name}.o"));
        std::fs::write(&c, source(defines, "")).unwrap();
        let build = Command::new("clang")
            .arg("-c")
            .arg(&c)
            .arg("-O0")
            .arg("-Wno-deprecated-declarations")
            .arg("-o")
            .arg(&o)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let nm = Command::new("llvm-nm").arg(&o).output().unwrap();
        let symbols = String::from_utf8_lossy(&nm.stdout).to_string();
        // The readers always link (constant zero without the variant); the counters
        // themselves are the two static words, which only the variant defines.
        assert!(symbols.contains("tn_alloc_count") && symbols.contains("tn_free_count"));
        assert_eq!(
            symbols.contains("tn_alloc_counter") || symbols.contains("tn_free_counter"),
            expect,
            "{name}: counter storage present = {expect} expected"
        );
    }
}

#[test]
fn the_collecting_runtime_counts_churn_and_no_frees() {
    if !tool_available("clang") {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let driver = r#"
int main(void) {
    tn_gc_init(&(int){0});
    uint64_t a0 = tn_alloc_count(), f0 = tn_free_count();
    for (int i = 0; i < 10; i++) { void* p = tn_default_alloc(16, 8); tn_default_dealloc(p); }
    printf("%llu %llu\n", (unsigned long long)(tn_alloc_count() - a0), (unsigned long long)(tn_free_count() - f0));
    return 0;
}
"#;
    let exe = compile(
        "counters_collecting",
        &source("#define TN_ALLOC_COUNTERS 1\n", driver),
        &[],
    );
    assert_eq!(run(&exe), "10 0");
}

#[test]
fn the_no_gc_runtime_pairs_allocations_with_frees() {
    if !tool_available("clang") {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let driver = r#"
int main(void) {
    uint64_t a0 = tn_alloc_count(), f0 = tn_free_count();
    void* keep = tn_default_alloc(32, 8);
    for (int i = 0; i < 10; i++) { void* p = tn_default_alloc(16, 8); tn_default_dealloc(p); }
    uint64_t live = (tn_alloc_count() - a0) - (tn_free_count() - f0);
    tn_default_dealloc(keep);
    uint64_t after = (tn_alloc_count() - a0) - (tn_free_count() - f0);
    printf("%llu %llu\n", (unsigned long long)live, (unsigned long long)after);
    return 0;
}
"#;
    let text = source("#define TN_NO_GC 1\n#define TN_ALLOC_COUNTERS 1\n", driver);
    let exe = compile("counters_no_gc", &text, &[]);
    assert_eq!(run(&exe), "1 0");
}
