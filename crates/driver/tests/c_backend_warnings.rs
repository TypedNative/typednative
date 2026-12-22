//! A07-04 (phase-07 §3.2/§9.3): the emitted C is **C11** and compiles under
//! `clang -std=c11 -Wall -Wextra`.
//!
//! The C backend is frozen (`docs/design/backend-strategy.md`, ENG-5.3), and its
//! output is not warning-clean: the runtime fragment's Windows thread shim casts a
//! function pointer (`-Wcast-function-type-mismatch`), the MSVC CRT deprecates
//! `getenv` (`-Wdeprecated-declarations`), and helpers/labels the module does not
//! reach stay in the file (`-Wunused-function`/`-Wunused-label`/`-Wunused-variable`).
//! A `-Werror` gate is therefore impossible without changing the frozen backend.
//!
//! What this test does instead:
//!
//! 1. `tn check --emit-c` must succeed and produce a translation unit that includes
//!    `<stdint.h>` (i.e. it really is the standalone C output, not a fragment);
//! 2. `clang -std=c11 -Wall -Wextra -fsyntax-only` must **accept** it (exit 0, no
//!    `error:`), so the emitted C really is C11;
//! 3. every warning it does raise must belong to the **pinned** categories below, so
//!    a new class of miscompile-adjacent warning fails this test.
//!
//! Three fixtures from different areas are used (control flow, struct/class values,
//! trusted raw operations) so the pinned set covers more than one shape.

use std::path::PathBuf;
use std::process::Command;

/// The warning categories the frozen C backend may raise under `-Wall -Wextra`.
/// Adding a category here is a deliberate acceptance; seeing an unknown one is a
/// failure.
const PINNED: [&str; 5] = [
    "-Wcast-function-type-mismatch",
    "-Wdeprecated-declarations",
    "-Wunused-function",
    "-Wunused-label",
    "-Wunused-variable",
];

const FIXTURES: [&str; 3] = [
    "tests/control/if_value.tn",
    "tests/classes/struct_is_not_a_reference.tn",
    "tests/trusted/raw_copy_disjoint_offset.tn",
];

fn clang_available() -> bool {
    Command::new("clang")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .expect("workspace root")
}

/// Every `[-W…]` category mentioned in `text`, deduplicated.
fn warning_categories(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while let Some(at) = text[i..].find("[-W") {
        let start = i + at + 1;
        let Some(close) = text[start..].find(']') else {
            break;
        };
        let category = &text[start..start + close];
        if !out.iter().any(|c| c == category) {
            out.push(category.to_string());
        }
        i = start + close + 1;
    }
    out
}

#[test]
fn the_emitted_c_is_c11_and_only_warns_in_the_pinned_categories() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let root = repo_root();
    let dir = root
        .join("target")
        .join("tn_tests")
        .join("c_backend_warnings");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create scratch");

    let mut seen: Vec<String> = Vec::new();
    for rel in FIXTURES {
        let source = root.join(rel);
        let emit = Command::new(env!("CARGO_BIN_EXE_tn"))
            .arg("check")
            .arg("--emit-c")
            .arg(&source)
            .output()
            .expect("launch tn check --emit-c");
        let stderr = String::from_utf8_lossy(&emit.stderr);
        assert!(
            emit.status.success(),
            "`--emit-c` failed for {rel}:\n{stderr}"
        );
        let unit = String::from_utf8_lossy(&emit.stdout).into_owned();
        assert!(
            unit.contains("#include <stdint.h>"),
            "{rel}: the emitted C is not a standalone translation unit"
        );
        assert!(
            unit.contains("int main(") || unit.contains("int32_t main("),
            "{rel}: the emitted C has no entry point"
        );

        let stem = source
            .file_stem()
            .and_then(|s| s.to_str())
            .expect("fixture stem");
        let c_path = dir.join(format!("{stem}.c"));
        std::fs::write(&c_path, &unit).expect("write emitted C");

        let compile = Command::new("clang")
            .args(["-std=c11", "-Wall", "-Wextra", "-fsyntax-only"])
            .arg(&c_path)
            .output()
            .expect("launch clang");
        let diag = String::from_utf8_lossy(&compile.stderr).into_owned();
        assert!(
            compile.status.success(),
            "clang rejected the emitted C for {rel} under `-std=c11 -Wall -Wextra`:\n{diag}"
        );
        assert!(
            !diag.contains("error:"),
            "the emitted C for {rel} has a C11 error:\n{diag}"
        );

        for category in warning_categories(&diag) {
            assert!(
                PINNED.contains(&category.as_str()),
                "{rel}: the C backend raised a new warning category `{category}` — a new class of \
                 diagnostic is a regression signal, not background noise:\n{diag}"
            );
            if !seen.contains(&category) {
                seen.push(category);
            }
        }
    }

    assert!(
        !seen.is_empty(),
        "no C warning was observed at all; if the backend became warning-clean, tighten this test \
         (it exists to pin the limitation, not to keep it)"
    );
    seen.sort();
    println!("pinned C warnings observed: {seen:?}");
}
