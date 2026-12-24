//! Phase 50 §5.11: the system allocator entry points.
//!
//! `tn_system_alloc` honours the requested alignment, `tn_system_free` releases
//! the block, and `tn_system_realloc` preserves the bytes. The collecting
//! runtime's default growth hooks refuse, which is what keeps `DefaultAllocator`
//! on the allocate/relocate/deallocate path until the no-GC runtime variant
//! forwards them.
//!
//! Skipped when `clang` is not on `PATH`, matching the other runtime tests.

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

#[test]
fn system_blocks_honor_alignment_and_remap() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let driver = r#"
int main(void) {
    for (uint64_t a = 1; a <= 64; a *= 2) {
        unsigned char* p = (unsigned char*)tn_system_alloc(37, a);
        if (!p || ((uintptr_t)p % a) != 0) return 1;
        memset(p, 0x5a, 37);
        tn_system_free(p, a);
    }
    unsigned char* q = (unsigned char*)tn_system_alloc(8, 8);
    if (!q) return 2;
    for (int i = 0; i < 8; i++) q[i] = (unsigned char)(i + 1);
    unsigned char* r = (unsigned char*)tn_system_realloc(q, 8, 64, 8);
    if (!r) return 3;
    for (int i = 0; i < 8; i++) {
        if (r[i] != (unsigned char)(i + 1)) return 4;
    }
    tn_system_free(r, 8);
    unsigned char* s = (unsigned char*)tn_system_alloc(16, 16);
    if (!s || ((uintptr_t)s % 16) != 0) return 5;
    tn_system_free(s, 16);
    if (tn_default_resize((void*)0x1, 4, 8, 4) != 0) return 6;
    if (tn_default_remap((void*)0x1, 4, 8, 4) != 0) return 7;
    void* g = tn_gc_alloc_atomic(24, 8);
    if (!g) return 8;
    return 0;
}
"#;
    let exe = compile("system_alloc", driver).expect("compile the system-allocator driver");
    let output = Command::new(&exe).output().expect("run the driver");
    assert!(
        output.status.success(),
        "driver exited with {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
}
