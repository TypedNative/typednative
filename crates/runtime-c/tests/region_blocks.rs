//! Phase 21 §6.5/§8.1 (A21-06): a region owns every block allocated inside it
//! and frees them as a unit, including for nested regions (inner first).
//!
//! `tn_region_block_count()` exposes the live-block list A21-03 added, so the
//! test proves the arena frees all its blocks and that an outer region keeps
//! its own while the inner one exits.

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

fn compile_and_run(name: &str, driver: &str) -> Result<String, String> {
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
    let output = Command::new(&exe)
        .output()
        .map_err(|e| format!("failed to run {name}: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "`{name}` exited with {:?}\nstderr:\n{}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

const DRIVER: &str = r##"
int main(void) {
    size_t base = tn_region_block_count();
    tn_region_enter();
    for (int i = 0; i < 100; i++) tn_default_alloc(64, 8);
    size_t outer = tn_region_block_count();
    tn_region_enter();
    tn_default_alloc(16, 8);
    size_t nested = tn_region_block_count();
    tn_region_exit();
    size_t after_inner = tn_region_block_count();
    tn_region_exit();
    size_t after_outer = tn_region_block_count();
    printf("%zu %zu %zu %zu %zu\n", base, outer, nested, after_inner, after_outer);
    return 0;
}
"##;

#[test]
fn a_region_frees_every_block_it_owns() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let out = compile_and_run("tn_region_blocks", DRIVER).expect("compile and run");
    println!("region blocks: base/outer/nested/after-inner/after-outer = {out}");
    let values: Vec<usize> = out
        .split_whitespace()
        .map(|v| v.parse().expect("count"))
        .collect();
    assert_eq!(values.len(), 5, "unexpected driver output: {out}");
    assert_eq!(values[0], 0, "no region is open at startup: {out}");
    assert_eq!(values[1], 100, "every allocation is a block: {out}");
    assert_eq!(values[2], 101, "the nested region owns one block: {out}");
    assert_eq!(
        values[3], 100,
        "exiting the inner region frees only its block: {out}"
    );
    assert_eq!(
        values[4], 0,
        "exiting the outer region frees the rest: {out}"
    );
}

const ALLOC_DRIVER: &str = r##"
int main(void) {
    void* root = 0;
    tn_gc_init(&root);
    size_t gc_base = tn_gc_object_count();

    tn_region_enter();
    unsigned char* p = (unsigned char*)tn_gc_alloc_desc(64, 8, 0);
    int zeroed = 1;
    for (int i = 0; i < 64; i++) if (p[i] != 0) zeroed = 0;
    size_t blocks = tn_region_block_count();
    size_t gc_inside = tn_gc_object_count();
    tn_region_exit();
    size_t blocks_after = tn_region_block_count();

    unsigned char* q = (unsigned char*)tn_gc_alloc_desc(32, 8, 0);
    q[0] = 1;
    size_t gc_outside = tn_gc_object_count();
    printf("%d %zu %zu %zu %zu %zu\n", zeroed, blocks, gc_inside, blocks_after, gc_outside, gc_base);
    return 0;
}
"##;

#[test]
fn raw_gc_allocations_are_arena_owned_inside_a_region() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let out = compile_and_run("tn_region_alloc_ownership", ALLOC_DRIVER).expect("compile and run");
    println!("region alloc: zeroed/blocks/gc-inside/blocks-after/gc-outside/base = {out}");
    assert_eq!(out.trim(), "1 1 0 0 1 0", "{out}");
}
