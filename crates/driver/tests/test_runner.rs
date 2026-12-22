//! `tn test` integration test: directive-driven runner over a small corpus.

use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

#[test]
fn tn_test_runs_directives() {
    let dir = repo_root().join("target").join("tn_tests").join("runner");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("pass.tn"),
        "//@ run-pass\nfunction main(): void { print(1); }\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("fail.tn"),
        "//@ compile-fail\n//~ ERROR E0202\nfunction f(): void { let x: Missing; }\n",
    )
    .unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("test")
        .arg(&dir)
        .output()
        .expect("launch tn");
    assert!(
        out.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("2 passed, 0 failed"), "stdout:\n{stdout}");
}

#[test]
fn tn_test_applies_the_same_compile_flags_as_the_binary() {
    // CR-driver-07: `tn test` must apply the same `//@ compile-flags` the
    // `ui.rs` harness forwards. Previously a hand-maintained allow-list dropped
    // any flag it did not map (e.g. `--emit-c`), so the two harnesses could
    // disagree; now both route through `cli::parse`.
    let dir = repo_root()
        .join("target")
        .join("tn_tests")
        .join("runner_flags");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("emit_c.tn"),
        "//@ run-pass\n//@ compile-flags: --emit-c\nfunction main(): void { print(1); }\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("test")
        .arg(&dir)
        .output()
        .expect("launch tn");
    assert!(
        out.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("1 passed, 0 failed"));

    // A flag the CLI does not recognize is now rejected rather than silently
    // dropped, so the harnesses cannot disagree about what a fixture asks for.
    std::fs::write(
        dir.join("bad_flag.tn"),
        "//@ run-pass\n//@ compile-flags: --not-a-real-flag\nfunction main(): void { }\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("test")
        .arg(&dir)
        .output()
        .expect("launch tn");
    assert!(
        !out.status.success(),
        "an unknown compile flag should fail the runner"
    );
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("invalid `//@ compile-flags`"),
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
