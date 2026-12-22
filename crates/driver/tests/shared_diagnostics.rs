//! Diagnostics of the `Shared<T, Policy>` critical section (Phase 47 §19).
//!
//! The checker rejects a closure whose access does not match the operation, and the
//! rejection is only actionable if the message names the two function types. The whole
//! difference between them is the parameter's access qualifier, which a bare `function`
//! against `function` hides, so the rendered signature is asserted here directly.

use std::path::PathBuf;
use std::process::Command;

/// The workspace root, derived from this crate's manifest directory (`crates/driver`).
fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .expect("workspace root")
}

#[test]
fn a_shared_access_mismatch_names_both_function_types() {
    let dir = repo_root()
        .join("target")
        .join("tn_tests")
        .join("shared_access_diag");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("mismatch.tn");
    std::fs::write(
        &path,
        concat!(
            "import std.sync;\n",
            "function main(): void {\n",
            "    let write s = std.sync.Shared<i32, std.sync.RwLock>.new(0);\n",
            "    s.read((write v) => { v += 1; });\n",
            "}\n",
        ),
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg(&path)
        .output()
        .expect("launch tn");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "the mismatch must be rejected");
    assert!(
        stderr.contains("expected `function(i32) -> void`")
            && stderr.contains("found `function(write i32) -> void`"),
        "both function types must print their signature:\n{stderr}"
    );
}
