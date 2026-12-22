//! Phase 00 rev 5: `tn explain <CODE>` prints the diagnostic-code reference.

use std::path::Path;
use std::process::Command;

use test_support::scratch::Scratch;

fn tn(cwd: &Path, args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(cwd)
        .args(args)
        .output()
        .expect("launch tn");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn explain_prints_the_written_reference() {
    let scratch = Scratch::new("explain-code");
    let (code, out, err) = tn(scratch.path(), &["explain", "E0301"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(out.starts_with("E0301: type mismatch\n\n"), "{out}");
    assert!(
        out.contains("Lossless numeric widening is implicit"),
        "{out}"
    );
    assert!(out.ends_with('\n'), "{out}");
}

#[test]
fn explain_is_case_insensitive_and_covers_several_families() {
    let scratch = Scratch::new("explain-case");
    let (code, out, err) = tn(scratch.path(), &["explain", "e0301"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(out.starts_with("E0301: type mismatch"), "{out}");
    let (code, out, err) = tn(scratch.path(), &["explain", "w0302"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(out.starts_with("W0302: discarded Result"), "{out}");
    let (code, out, err) = tn(scratch.path(), &["explain", "E9000"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(out.starts_with("E9000: internal compiler error"), "{out}");
    let (code, out, err) = tn(scratch.path(), &["explain", "W3202"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(
        out.starts_with("W3202: use of a deprecated declaration"),
        "{out}"
    );
}

#[test]
fn explain_lists_every_written_code() {
    let scratch = Scratch::new("explain-list");
    let (code, out, err) = tn(scratch.path(), &["explain", "--list"]);
    assert_eq!(code, Some(0), "{err}");
    let lines: Vec<&str> = out.lines().collect();
    assert!(lines.len() >= 40, "{} lines", lines.len());
    assert!(lines.iter().any(|line| line.starts_with("E0301 ")));
    assert!(lines.iter().any(|line| line.starts_with("W3201 ")));
    assert!(lines.iter().any(|line| line.starts_with("W3202 ")));
    assert!(lines.iter().all(|line| line.len() > 6));
    for pair in lines.windows(2) {
        assert!(pair[0] < pair[1], "the list is sorted: {pair:?}");
    }
}

#[test]
fn explain_rejects_an_unknown_code() {
    let scratch = Scratch::new("explain-unknown");
    let (code, out, err) = tn(scratch.path(), &["explain", "E9999"]);
    assert_eq!(code, Some(2), "{out}{err}");
    assert!(out.is_empty(), "{out}");
    assert!(err.contains("no explanation for diagnostic code `E9999`"));
    assert!(err.contains("tn explain --list"));
}

#[test]
fn explain_rejects_a_malformed_code_and_bad_arguments() {
    let scratch = Scratch::new("explain-bad");
    let (code, _, err) = tn(scratch.path(), &["explain", "not-a-code"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("is not a diagnostic code"), "{err}");
    let (code, _, err) = tn(scratch.path(), &["explain"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("needs a diagnostic code"), "{err}");
    assert!(err.contains("USAGE:"), "{err}");
    let (code, _, err) = tn(scratch.path(), &["explain", "E0301", "extra"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("takes exactly one diagnostic code"), "{err}");
}

#[test]
fn explain_help_is_success() {
    let scratch = Scratch::new("explain-help");
    let (code, out, err) = tn(scratch.path(), &["explain", "--help"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(out.contains("tn explain <CODE>"), "{out}");
    assert!(out.contains("tn explain --list"), "{out}");
}
