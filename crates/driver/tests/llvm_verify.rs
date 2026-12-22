//! Phase 08 §3/§9.4 (A08-05): corpus-wide `opt -passes=verify`.
//!
//! Every `.tn` fixture that type-checks emits LLVM IR; this sweep pipes that IR
//! through `opt -passes=verify`, which checks the module structure, the SSA
//! graph and the debug-info metadata. The audit found the sweep missing (only a
//! single IR test used `opt`, and it skipped when the tool was absent), so `opt`
//! is required here: a missing tool fails the gate instead of silently passing.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn tn() -> &'static str {
    env!("CARGO_BIN_EXE_tn")
}

fn require_opt() {
    let ok = Command::new("opt")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    assert!(
        ok,
        "`opt` (LLVM 22) is required for the corpus IR verification (A08-05)"
    );
}

fn collect_tn(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_tn(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "tn") {
            out.push(path);
        }
    }
}

fn verify_ir(ir: &[u8]) -> Result<(), String> {
    let mut child = Command::new("opt")
        .args(["-passes=verify", "-disable-output", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to launch opt: {e}"))?;
    {
        use std::io::Write;
        child
            .stdin
            .as_mut()
            .expect("piped stdin")
            .write_all(ir)
            .map_err(|e| format!("failed to write IR to opt: {e}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("failed to wait for opt: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).into_owned())
    }
}

#[test]
fn corpus_ir_passes_opt_verify() {
    require_opt();
    let root = repo_root();
    let mut files = Vec::new();
    collect_tn(&root.join("tests"), &mut files);

    // Each fixture is an independent `tn check` + `opt` pair, so they run on the
    // shared worker pool; the outcomes come back in fixture order.
    enum Outcome {
        Verified,
        Skipped,
        Failed(String),
    }
    let outcomes = test_support::par::par_map(&files, |_, path| {
        let check = Command::new(tn())
            .arg("check")
            .arg("--emit-llvm")
            .arg(path)
            .current_dir(&root)
            .output()
            .expect("launch tn");
        if !check.status.success() {
            // A compile-fail fixture (or a tree that needs a module root): it
            // emits no accepted IR, so there is nothing to verify.
            return Outcome::Skipped;
        }
        match verify_ir(&check.stdout) {
            Err(stderr) => {
                let rel = path.strip_prefix(&root).unwrap_or(path);
                Outcome::Failed(format!("{}:\n{stderr}", rel.display()))
            }
            Ok(()) => Outcome::Verified,
        }
    });
    let mut verified = 0usize;
    let mut skipped = 0usize;
    let mut failures: Vec<String> = Vec::new();
    for outcome in outcomes {
        match outcome {
            Outcome::Verified => verified += 1,
            Outcome::Skipped => skipped += 1,
            Outcome::Failed(text) => failures.push(text),
        }
    }

    println!(
        "opt -passes=verify: {verified} fixtures verified, {skipped} skipped \
         (compile-fail or module tree)"
    );
    assert!(
        verified >= 500,
        "the sweep verified only {verified} fixtures (skipped {skipped})"
    );
    assert!(
        failures.is_empty(),
        "{} fixture(s) emitted IR rejected by `opt -passes=verify`:\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}
