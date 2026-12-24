//! Phase 21 §5.6 / Phase 18 (A21-03): a region-allocated object that holds a
//! managed pointer keeps its target alive across a collection.
//!
//! Region blocks are not GC objects; before A21-03 the collector scanned only
//! the stack and the registered globals, so a class handle stored in a region
//! structure could be freed while the region still referenced it. The runtime
//! now scans every live region block conservatively during marking.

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
/* Allocated in its own frame so no named local in `main` holds the managed
   pointer: only the region slot does (A21-03). */
__attribute__((noinline)) static void* make_managed(void) {
    unsigned char* p = (unsigned char*)tn_gc_alloc(64, 8);
    for (int i = 0; i < 64; i++) p[i] = 0x5a;
    return p;
}

__attribute__((noinline)) static void scrub(void) {
    volatile unsigned char buf[8192];
    for (size_t i = 0; i < sizeof buf; i++) buf[i] = 0;
}

int main(void) {
    void* root = 0;
    tn_gc_init(&root);
    size_t base = tn_gc_object_count();

    tn_region_enter();
    void** slot = (void**)tn_default_alloc(sizeof(void*), 8);
    *slot = make_managed();
    scrub();
    tn_gc_collect();
    size_t with_region = tn_gc_object_count();

    tn_region_exit();
    scrub();
    tn_gc_collect();
    size_t after_exit = tn_gc_object_count();

    printf("%zu %zu %zu\n", base, with_region, after_exit);
    return 0;
}
"##;

#[test]
fn a_region_slot_keeps_a_managed_object_alive() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let out = compile_and_run("tn_gc_region", DRIVER).expect("compile and run");
    println!("region gc: base/with-region/after-exit = {out}");
    let values: Vec<&str> = out.split_whitespace().collect();
    assert_eq!(values.len(), 3, "unexpected driver output: {out}");
    let base: usize = values[0].parse().expect("base");
    let with_region: usize = values[1].parse().expect("with_region");
    let after_exit: usize = values[2].parse().expect("after_exit");

    assert_eq!(
        with_region,
        base + 1,
        "a managed pointer held only by a region block was collected: {out}"
    );
    assert_eq!(
        after_exit, base,
        "the object must be reclaimed after the region exits: {out}"
    );
}

#[test]
fn primitive_string_bytes_survive_nested_regions() {
    if !clang_available() {
        return;
    }
    let driver = format!(
        "typedef struct {{ const char* ptr; int64_t len; }} tn_string;\n#define TN_LINK\n{}\n{}",
        runtime_c::STD_WRAPPERS,
        r#"
int main(void) {
    void* root = 0;
    tn_gc_init(&root);
    size_t before = tn_gc_object_count();
    tn_region_enter();
    tn_region_enter();
    tn_string value;
    tn_i64_to_str(&value, -123);
    if (tn_region_block_count() != 0 || tn_gc_object_count() != before + 1) return 1;
    tn_region_exit();
    tn_region_exit();
    if (value.len != 4 || memcmp(value.ptr, "-123", 4) != 0) return 2;
    return 0;
}
"#
    );
    compile_and_run("tn_gc_region_string", &driver).expect("check string storage");
}
