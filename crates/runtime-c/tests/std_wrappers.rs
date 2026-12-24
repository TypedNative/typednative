//! CR-runtime-c-13: the allocation and number/bool-to-string wrappers both backends
//! emit live once, in `runtime_c::STD_WRAPPERS`. Each backend picks the linkage with
//! `TN_LINK` (`static` for the C backend's single translation unit, empty for the LLVM
//! backend's separately linked runtime). The test compiles and runs the fragment both
//! ways, so a wrapper that stops building under either linkage fails here rather than
//! in only one backend's output.
//!
//! Skipped when `clang` is not on `PATH`, like the repository's other codegen tests.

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

const DRIVER: &str = r##"
int main(void) {
    tn_string s;
    tn_i64_to_str(&s, -42);       printf("%.*s\n", (int)s.len, s.ptr);
    tn_u64_to_str(&s, 42u);       printf("%.*s\n", (int)s.len, s.ptr);
    tn_bool_to_str(&s, 1);        printf("%.*s\n", (int)s.len, s.ptr);
    tn_bool_to_str(&s, 0);        printf("%.*s\n", (int)s.len, s.ptr);
    tn_f64_to_str(&s, 2.5);       printf("%.*s\n", (int)s.len, s.ptr);
    char* a = (char*)tn_alloc(0, 0);          /* clamped to one byte, one-aligned */
    char* b = (char*)tn_alloc_desc(16, 8, 0); /* traced allocation with no descriptor */
    printf("%d\n", a != 0 && b != 0);
    tn_dealloc(a);
    tn_print_i32(7); tn_print_i64(-8); tn_print_u64(9u); tn_print_f64(0.5);
    tn_print_bool(1); tn_print_str("xy", 2);
    printf("\n");
    return 0;
}
"##;

fn run(name: &str, link: &str) -> String {
    let dir = repo_root().join("target").join("runtime_c_tests");
    std::fs::create_dir_all(&dir).expect("create test dir");
    let source = format!(
        "#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n\
         typedef struct {{ const char* ptr; int64_t len; }} tn_string;\n{}\n#define TN_LINK {}\n{}#undef TN_LINK\n{}",
        runtime_c::GC_RUNTIME,
        link,
        runtime_c::STD_WRAPPERS,
        DRIVER
    );
    let c_path = dir.join(format!("{name}.c"));
    let exe = dir.join(format!("{name}.exe"));
    std::fs::write(&c_path, source).expect("write source");
    let build = Command::new("clang")
        .arg(&c_path)
        .arg("-O0")
        .arg("-Wno-deprecated-declarations")
        .arg("-Wno-unused-function")
        .args(test_support::runtime_link_args())
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("run clang");
    assert!(
        build.status.success(),
        "clang failed for {name}:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let out = Command::new(&exe).output().expect("run the driver");
    assert!(out.status.success(), "{name} exited with {:?}", out.status);
    String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n")
}

#[test]
fn the_shared_wrappers_build_and_agree_under_both_linkages() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let expected = "-42\n42\ntrue\nfalse\n2.5\n1\n7-890.5truexy\n";
    assert_eq!(run("std_wrappers_static", "static"), expected);
    assert_eq!(run("std_wrappers_extern", ""), expected);
}
