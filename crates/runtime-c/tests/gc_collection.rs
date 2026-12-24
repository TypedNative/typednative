//! Phase 18 §9.1/§9.2 (A18-06): the collector actually reclaims unreachable
//! objects and cycles.
//!
//! The runtime already had no test proving that an unreachable object leaves the
//! managed heap; the existing tests exercised reachability and GC stress. This
//! drives the ABI directly: allocate (and drop every reference from) a batch of
//! objects, allocate an unreachable two-node cycle, and keep one rooted object as
//! the control. `tn_gc_object_count` is the observable (A18-06). A stack scrub
//! between the allocations and the collection removes the conservative scan's
//! stale pointers — the collector scans [SP, stack bottom], and a returned
//! callee's payload would otherwise retain the objects.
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
__attribute__((noinline)) static void alloc_many(void) {
    for (int i = 0; i < 64; i++) {
        unsigned char* p = (unsigned char*)tn_gc_alloc(64, 8);
        for (int j = 0; j < 64; j++) p[j] = (unsigned char)j;
    }
}

__attribute__((noinline)) static void make_cycle(void) {
    void* a = tn_gc_alloc(32, 8);
    void* b = tn_gc_alloc(32, 8);
    *(void**)a = b;
    *(void**)b = a;
}

/* Overwrites the stack region below `main` (returned frames and the
   collector's own reused frame) so the conservative scan cannot retain an
   object through a stale word (A18-06). */
__attribute__((noinline)) static void scrub(void) {
    volatile unsigned char buf[8192];
    for (size_t i = 0; i < sizeof buf; i++) buf[i] = 0;
}

int main(void) {
    void* root = 0;
    tn_gc_init(&root);
    size_t base = tn_gc_object_count();

    alloc_many();
    scrub();
    tn_gc_collect();
    size_t after_many = tn_gc_object_count();

    make_cycle();
    scrub();
    tn_gc_collect();
    size_t after_cycle = tn_gc_object_count();

    unsigned char* keep = (unsigned char*)tn_gc_alloc(64, 8);
    for (int i = 0; i < 64; i++) keep[i] = 0x5a;
    scrub();
    tn_gc_collect();
    size_t after_keep = tn_gc_object_count();
    int alive = keep[0] == 0x5a && keep[63] == 0x5a;

    printf("%zu %zu %zu %zu %d\n", base, after_many, after_cycle, after_keep, alive);
    return 0;
}
"##;

#[test]
fn unreachable_objects_and_cycles_are_collected() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let out = compile_and_run("tn_gc_collection", DRIVER).expect("compile and run");
    println!("gc collection: base/after-many/after-cycle/after-keep/alive = {out}");
    let values: Vec<&str> = out.split_whitespace().collect();
    assert_eq!(values.len(), 5, "unexpected driver output: {out}");
    let base: usize = values[0].parse().expect("base");
    let after_many: usize = values[1].parse().expect("after_many");
    let after_cycle: usize = values[2].parse().expect("after_cycle");
    let after_keep: usize = values[3].parse().expect("after_keep");
    let alive = values[4] == "1";

    assert_eq!(
        after_many, base,
        "the 64 unreachable objects were not reclaimed: {out}"
    );
    assert_eq!(
        after_cycle, base,
        "the unreachable two-object cycle was not reclaimed: {out}"
    );
    assert_eq!(
        after_keep,
        base + 1,
        "a rooted object must survive the collection: {out}"
    );
    assert!(alive, "the rooted object's payload was corrupted: {out}");
}
