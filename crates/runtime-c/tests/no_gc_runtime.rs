//! Phase 18 §13: the `TN_NO_GC` runtime variant.
//!
//! The collector-free variant serves allocation from the system allocator: a
//! block is zero-filled with no collector header and no list, `tn_dealloc` and
//! `tn_default_dealloc` release it, and the collector entry points abort with
//! the documented message. `tn_gc_init` is not even defined, which is what the
//! generated `main` relies on when the mode is on.
//!
//! Skipped when `clang` (or `llvm-nm`) is not on `PATH`, matching the other
//! runtime tests.

use std::path::{Path, PathBuf};
use std::process::Command;

fn tool_available(name: &str) -> bool {
    Command::new(name)
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

/// Compiles a driver against the no-GC runtime and returns the executable.
fn compile(name: &str, driver: &str) -> Result<PathBuf, String> {
    let dir = repo_root().join("target").join("runtime_c_tests");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let source = format!(
        "#define TN_NO_GC 1\n#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n{}\ntypedef struct {{ const char* ptr; int64_t len; }} tn_string;\n#define TN_LINK\n{}{}",
        runtime_c::GC_RUNTIME,
        runtime_c::STD_WRAPPERS,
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
fn a_no_gc_block_is_a_zeroed_system_block_and_dealloc_releases_it() {
    if !tool_available("clang") {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let driver = r#"
int main(void) {
    unsigned char* p = (unsigned char*)tn_alloc(64, 8);
    if (!p) return 1;
    for (int i = 0; i < 64; i++) if (p[i] != 0) return 2;
    for (int i = 0; i < 64; i++) p[i] = (unsigned char)i;
    tn_dealloc(p);
    unsigned char* q = (unsigned char*)tn_default_alloc(33, 16);
    if (!q || ((uintptr_t)q % 16) != 0) return 3;
    for (int i = 0; i < 33; i++) if (q[i] != 0) return 4;
    tn_default_dealloc(q);
    unsigned char* r = (unsigned char*)tn_alloc_desc(17, 64, (void*)0x1);
    if (!r || ((uintptr_t)r % 64) != 0) return 5;
    tn_dealloc(r);
    tn_region_enter();
    unsigned char* s = (unsigned char*)tn_alloc(8, 8);
    if (!s) return 6;
    tn_region_exit();
    tn_dealloc(s);
    if (tn_region_block_count() != 0) return 7;
    if (tn_default_resize((void*)0x1, 4, 8, 4) != 0) return 8;
    if (tn_system_resize((void*)0x1, 4, 8, 4) != 0) return 9;
    return 0;
}
"#;
    let exe = compile("no_gc_alloc", driver).expect("compile the no-GC allocation driver");
    let output = Command::new(&exe).output().expect("run the driver");
    assert!(
        output.status.success(),
        "driver exited with {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn every_collector_entry_point_aborts_in_a_collector_free_build() {
    if !tool_available("clang") {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let cases = [
        ("tn_gc_alloc", "void* p = tn_gc_alloc(16, 8); (void)p;"),
        (
            "tn_gc_alloc_desc",
            "void* p = tn_gc_alloc_desc(16, 8, (void*)0); (void)p;",
        ),
        ("tn_gc_collect", "tn_gc_collect();"),
        ("tn_gc_pin", "tn_gc_pin((void*)0x1);"),
        (
            "tn_gc_alloc_atomic",
            "void* p = tn_gc_alloc_atomic(16, 8); (void)p;",
        ),
    ];
    for (name, call) in cases {
        let driver = format!("int main(void) {{ {call} return 0; }}\n");
        let exe = compile(&format!("no_gc_abort_{name}"), &driver)
            .unwrap_or_else(|e| panic!("compile the {name} driver: {e}"));
        let output = Command::new(&exe).output().expect("run the driver");
        assert!(
            !output.status.success(),
            "{name} returned normally instead of aborting"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("a collector API was reached in a collector-free build"),
            "{name} did not print the collector-free message: {stderr}"
        );
    }
}

#[test]
fn the_no_gc_runtime_does_not_define_tn_gc_init() {
    if !tool_available("clang") {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    if !tool_available("llvm-nm") {
        eprintln!("skipping: llvm-nm not found on PATH");
        return;
    }
    let dir = repo_root().join("target").join("runtime_c_tests");
    std::fs::create_dir_all(&dir).expect("create the runtime test directory");
    let runtime = dir.join("no_gc_symbols.c");
    let object = dir.join("no_gc_symbols.o");
    std::fs::write(
        &runtime,
        format!(
            "#define TN_NO_GC 1\n#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n{}typedef struct {{ const char* ptr; int64_t len; }} tn_string;\n#define TN_LINK\n{}",
            runtime_c::GC_RUNTIME,
            runtime_c::STD_WRAPPERS
        ),
    )
    .expect("write the runtime");
    let build = Command::new("clang")
        .arg("-c")
        .arg(&runtime)
        .arg("-o")
        .arg(&object)
        .arg("-Wno-deprecated-declarations")
        .output()
        .expect("run clang");
    assert!(
        build.status.success(),
        "clang failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let nm = Command::new("llvm-nm")
        .arg(&object)
        .output()
        .expect("run llvm-nm");
    let symbols = String::from_utf8_lossy(&nm.stdout);
    assert!(
        !symbols.contains("tn_gc_init"),
        "the no-GC runtime still defines tn_gc_init:\n{symbols}"
    );
    assert!(
        symbols.contains("tn_alloc\n") || symbols.contains("tn_alloc "),
        "the no-GC runtime does not define tn_alloc:\n{symbols}"
    );
}
