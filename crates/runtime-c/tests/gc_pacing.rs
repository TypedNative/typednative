//! Phase 18 §4 (A18-04): the allocation trigger grows with the live set.
//!
//! The audit's A18-04 recorded a fixed 1 MiB trigger (a collection at every
//! allocation once the live set exceeded it) and a linear `tn_gc_header`.
//! A18-05 landed the adaptive pacing (`max(min, 2*live)` unless
//! `TN_GC_THRESHOLD` pins it) and the per-collection sorted index. This test
//! pins the pacing observable: `tn_gc_threshold_bytes()` must grow past the
//! 1 MiB floor after a sweep with a 1 MiB live set, and stay pinned when the
//! env variable is set.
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

fn run(exe: &Path, env: &[(&str, &str)]) -> Result<String, String> {
    let output = Command::new(exe)
        .envs(env.iter().copied())
        .output()
        .map_err(|e| format!("failed to run {}: {e}", exe.display()))?;
    if !output.status.success() {
        return Err(format!(
            "`{}` exited with {:?}\nstderr:\n{}",
            exe.display(),
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

const DRIVER: &str = r##"
#define LIVE 64
int main(void) {
    /* `root` is declared first so its address is the frame's high-water mark:
       the conservative scan covers [collector SP, &root], which must include
       the `roots` array. */
    void* root = 0;
    void* roots[LIVE];
    tn_gc_init(&root);
    size_t initial = tn_gc_threshold_bytes();
    for (int i = 0; i < LIVE; i++)
        roots[i] = tn_gc_alloc(16384, 8);
    tn_gc_collect();
    size_t after = tn_gc_threshold_bytes();
    size_t live = (size_t)LIVE * 16384;
    printf("%zu %zu %zu\n", initial, after, live);
    return 0;
}
"##;

#[test]
fn the_collection_trigger_grows_with_the_live_set() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let exe = compile("tn_gc_pacing", DRIVER).expect("compile");
    let out = run(&exe, &[]).expect("run");
    println!("gc pacing (unpinned): initial/after/live = {out}");
    let values: Vec<&str> = out.split_whitespace().collect();
    assert_eq!(values.len(), 3, "unexpected driver output: {out}");
    let initial: usize = values[0].parse().expect("initial");
    let after: usize = values[1].parse().expect("after");
    let live: usize = values[2].parse().expect("live");

    assert_eq!(initial, 1_048_576, "the floor is 1 MiB: {out}");
    assert!(
        after >= 2 * live,
        "the trigger must be twice the live set after a sweep: {out}"
    );
    assert!(after > initial, "the trigger did not grow: {out}");

    let pinned = run(&exe, &[("TN_GC_THRESHOLD", "4096")]).expect("pinned run");
    println!("gc pacing (pinned): initial/after/live = {pinned}");
    let values: Vec<&str> = pinned.split_whitespace().collect();
    let pinned_initial: usize = values[0].parse().expect("pinned initial");
    let pinned_after: usize = values[1].parse().expect("pinned after");
    assert_eq!(
        pinned_initial, 4096,
        "TN_GC_THRESHOLD pins the floor: {pinned}"
    );
    assert_eq!(
        pinned_after, 4096,
        "a pinned threshold never paces: {pinned}"
    );
}

// Compare the sorted index with the list lookup at half-open boundaries.
// Use real addressable storage for interior, gap and one-past pointers.
const INDEX_DRIVER: &str = r##"
enum { COUNT = 1024 };
static unsigned char data[COUNT][32];
static tn_gcobj objects[COUNT];

/* Check hash collisions and partial pages using a real aligned range. */
static _Alignas(1024) unsigned char pages[1024 * 520];
static int check_pages(void) {
    tn_gc_objects = 0;
    for (size_t i = 0; i < 256; ++i) {
        tn_gcobj* o = &objects[i];
        o->payload = &pages[i * 1024];
        o->size = i == 0 ? 0 : 13;
        o->next = tn_gc_objects;
        tn_gc_objects = o;
    }
    objects[255].payload = &pages[255 * 1024 + 1023];
    objects[255].size = 2050;
    if (!tn_gc_build_pages(256)) return 1;
    for (size_t i = 0; i < sizeof pages; ++i) {
        tn_gcobj* got = tn_gc_header(&pages[i]);
        size_t k = i / 1024;
        tn_gcobj* expected = k > 0 && k < 255 && i % 1024 < 13 ? &objects[k] : 0;
        if (i >= 256 * 1024 - 1 && i <= 258 * 1024) expected = &objects[255];
        if (got != expected) return 2;
    }
    tn_gc_release_pages();
    /* A huge object cannot expand the transient directory without bound. */
    objects[255].size = sizeof pages - (256 * 1024 - 1);
    if (tn_gc_build_pages(256) || tn_gc_directory.heads) return 3;
    tn_gc_index = tn_gc_build_index(256);
    tn_gc_index_len = 256;
    if (tn_gc_header(&pages[sizeof pages - 1]) != &objects[255]) return 4;
    free(tn_gc_index);
    tn_gc_index = 0;
    tn_gc_index_len = 0;
    return 0;
}

static int check(size_t n) {
    tn_gc_objects = 0;
    for (size_t i = 0; i < n; ++i) {
        size_t k = (i * 197) % COUNT;
        tn_gcobj* o = &objects[k];
        o->size = k % 19;
        o->payload = data[k];
        o->next = tn_gc_objects;
        tn_gc_objects = o;
    }
    tn_gc_index = tn_gc_build_index(n);
    if (n && !tn_gc_index) return 1;
    tn_gc_index_len = n;
    for (size_t i = 1; i < n; i++)
        if (tn_gc_index[i-1].lo >= tn_gc_index[i].lo) return 2;
    for (size_t i = 0; i < COUNT; i++) {
        for (size_t j = 0; j < sizeof data[i]; j++) {
            void* p = &data[i][j];
            tn_gcobj* indexed = tn_gc_header(p);
            tn_gc_span* saved = tn_gc_index;
            tn_gc_index = 0;
            tn_gcobj* linear = tn_gc_header(p);
            tn_gc_index = saved;
            if (indexed != linear) return 3;
        }
    }
    free(tn_gc_index);
    tn_gc_index = 0;
    tn_gc_index_len = 0;
    return 0;
}

int main(void) {
    if (check(0) || check(1) || check(255) || check(256) || check(COUNT)) return 1;
    /* An odd number of varying digits leaves the result in scratch.
       Include the highest byte, which may be constant on real heaps. */
    unsigned high = (sizeof(uintptr_t) - 1) * 8;
    tn_gc_span a[3] = {{(uintptr_t)2 << high, 0}, {0, 0}, {(uintptr_t)1 << high, 0}};
    tn_gc_span b[3];
    if (tn_gc_radix(a, b, 3, (uintptr_t)3 << high) != b ||
        b[0].lo || b[1].lo != ((uintptr_t)1 << high) || b[2].lo != ((uintptr_t)2 << high)) return 2;
    if (check_pages()) return 3;
    puts("INDEX_OK");
    return 0;
}
"##;

#[test]
fn gc_index_matches_linear_lookup_for_interior_pointers_and_gaps() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let exe = compile("tn_gc_index", INDEX_DRIVER).expect("compile");
    assert_eq!(run(&exe, &[]).expect("index lookup").trim(), "INDEX_OK");
}
