//! A03-18 regression guard: a deeply nested `return if (…) … else if (…) …`
//! expression used to be ~O(n³) in the semantic analyses (≈9 s at 128 levels,
//! ≈67 s at 256 in a debug build). The view dataflow now skips all-scalar
//! bodies and the closure-environment pass returns early when the program has
//! no closure constructor, so the chain is linear.

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

fn repo_root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

#[test]
fn deep_if_expression_chain_checks_quickly() {
    let dir = repo_root()
        .join("target")
        .join("tn_tests")
        .join("if_chain_perf");
    std::fs::create_dir_all(&dir).expect("create tree");
    let path = dir.join("main.tn");
    let mut source = String::from("function f(c: bool): i32 {\n    return ");
    for _ in 0..256 {
        source.push_str("if (c) { 1 } else ");
    }
    source.push_str("{ 0 };\n}\n\nfunction main(): void { }\n");
    std::fs::write(&path, source).expect("write source");

    let start = Instant::now();
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg(&path)
        .output()
        .expect("launch tn");
    let elapsed = start.elapsed();
    assert!(
        output.status.success(),
        "check failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        elapsed < Duration::from_secs(10),
        "a 256-level `return if` chain took {elapsed:?}; the analyses regressed toward cubic"
    );
}
