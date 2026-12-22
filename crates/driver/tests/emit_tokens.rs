//! CR-driver-11: `--emit-tokens` must report every lexer diagnostic instead of
//! printing a token stream with no error.

mod common;

use common::Tree;
use std::process::Command;

fn run_tokens(name: &str, source: &str) -> (bool, String, String) {
    let tree = Tree::new(name);
    let path = tree.join("input.tn");
    std::fs::write(&path, source).expect("write source");
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--emit-tokens")
        .arg(&path)
        .output()
        .expect("launch tn");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// An unterminated template literal is a lexer error; it used to be dropped.
#[test]
fn emit_tokens_reports_a_lexer_error() {
    let (ok, stdout, stderr) = run_tokens(
        "emit_tokens_lexer_error",
        "function main(): void { let s = `unterminated; }\n",
    );
    assert!(!ok, "a lexer error must fail the run\nstdout:\n{stdout}");
    assert!(stderr.contains("E0003"), "missing E0003:\n{stderr}");
    // The partial stream is still useful, so it is printed before failing.
    assert!(
        !stdout.is_empty(),
        "expected the token stream before the diagnostic"
    );
}

#[test]
fn emit_tokens_prints_tokens_for_a_clean_file() {
    let (ok, stdout, stderr) =
        run_tokens("emit_tokens_clean", "function main(): void { print(1); }\n");
    assert!(ok, "unexpected failure:\n{stderr}");
    assert!(
        stdout.contains("Ident(\"main\")"),
        "missing tokens:\n{stdout}"
    );
}
