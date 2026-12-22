//! A50-memory-04: a diagnostic about the user's code is anchored in the user's file,
//! with the standard-library declaration it refers to as a note.

use std::process::Command;

#[test]
fn a_signature_mismatch_against_a_stdlib_interface_points_at_the_users_method() {
    let source = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/layers/core_ops_deref_signature_mismatch_e2505.tn"
    );
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg(source)
        .output()
        .expect("launch tn");
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let first = text
        .lines()
        .find(|l| l.contains("error[E2505]"))
        .unwrap_or_else(|| panic!("no E2505:\n{text}"));
    assert!(
        first.contains("core_ops_deref_signature_mismatch_e2505.tn"),
        "the error must be anchored in the user's file:\n{text}"
    );
    assert!(
        text.contains("<stdlib:core.ops>")
            && text.contains("note[")
            && text.contains("the interface requires"),
        "the stdlib requirement must be a note:\n{text}"
    );
}
