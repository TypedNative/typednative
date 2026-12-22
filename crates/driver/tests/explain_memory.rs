//! `--explain-memory` end-to-end assertions that a single-line
//! `//@ expect-stdout` cannot express.

mod common;

use std::process::Command;

/// A15-04 (phase-15 §5.5): the complete report for one program that reaches every
/// storage kind it can decide — `Copy` scalar, `string`, struct and class handle —
/// compared **verbatim**. The order is `(body path, substs fingerprint, local)` and
/// the five fields per entry are fixed, so a format change, a missing entry or a
/// reworded reason fails here instead of drifting.
#[test]
fn the_explain_memory_report_is_a_stable_snapshot() {
    let root = common::repo_root();
    let fixture = root.join("tests/storage/explain_memory_snapshot.tn");
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--explain-memory")
        .arg(&fixture)
        .output()
        .expect("run tn check --explain-memory");
    assert!(
        output.status.success(),
        "the fixture must check:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
    let expected = "\
s:
  type: i32
  access: owner
  location: stack
  lifetime: local
  reason: frame-bounded (Copy value)
m:
  type: string
  access: owner
  location: stack
  lifetime: local
  reason: frame-bounded (Copy value)
heap:
  type: P
  access: owner
  location: stack
  lifetime: local
  reason: frame-bounded (Copy value)
handle:
  type: class
  access: owner
  location: heap
  lifetime: traced
  reason: class/interface handle requires managed storage (GC-managed object)
";
    assert_eq!(report, expected, "the explain-memory report changed");
}

/// A23-04 (phase-23 §8, P23.8.u1): field-sensitive aliasing must not promote a
/// view to traced storage. `read n = user.name` and `write a = user.age` alias
/// *different* fields of a frame-bound struct, so both stay `Stack + Local`; a
/// storage decision that treated any alias as an escape would move them to
/// `Heap + Traced`, which this verbatim report catches.
#[test]
fn field_disjoint_views_stay_frame_bounded() {
    let root = common::repo_root();
    let fixture = root.join("tests/storage/explain_memory_field_disjoint_views.tn");
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--explain-memory")
        .arg(&fixture)
        .output()
        .expect("run tn check --explain-memory");
    assert!(
        output.status.success(),
        "the fixture must check:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
    let expected = "\
user:
  type: User
  access: read
  location: stack
  lifetime: local
  reason: frame-bounded (Copy value)
n:
  type: string
  access: read
  location: stack
  lifetime: local
  reason: frame-bounded (Copy value)
a:
  type: i32
  access: write
  location: stack
  lifetime: local
  reason: borrowed place address
u:
  type: User
  access: owner
  location: stack
  lifetime: local
  reason: frame-bounded (Copy value)
";
    assert_eq!(
        report, expected,
        "field-disjoint views changed storage class"
    );
}

/// P14.5.1h: a named view intermediate (`let named_view = view_source[0..2]`)
/// lowers through a plain MIR copy. The escape of that copy must reach the view
/// source, so `view_source` is `Heap + Owned`, not `Stack + Local`.
#[test]
fn named_view_intermediate_propagates_escape_to_its_source() {
    let root = common::repo_root();
    let fixture = root.join("tests/storage/explain_memory_named_view_escape.tn");
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--explain-memory")
        .arg(&fixture)
        .output()
        .expect("run tn check --explain-memory");
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let mut block = Vec::new();
    let mut in_source = false;
    for line in text.lines() {
        if line == "view_source:" {
            in_source = true;
            continue;
        }
        if in_source {
            if let Some(rest) = line.strip_prefix("  ") {
                block.push(rest.to_string());
            } else {
                break;
            }
        }
    }
    let block = block.join("\n");
    assert!(
        block.contains("location: heap"),
        "view_source must be heap-backed after the named view escapes:\n{text}"
    );
    assert!(
        block.contains("lifetime: owned"),
        "view_source must be owned after the named view escapes:\n{text}"
    );
}

/// Phase 15 rev 5 (§5.1a): the `Err(e)` of a forwarded `Result` is a plain `Copy` enum, so it is
/// copied out of the frame (`Stack + Local`) instead of promoted to `Heap + Owned`, which cost
/// one `tn_alloc` per call (and one per `Array.push`).
#[test]
fn a_forwarded_copy_enum_is_not_heap_allocated() {
    let root = common::repo_root();
    let fixture = root.join("tests/storage/copy_enum_forward_no_alloc.tn");
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--explain-memory")
        .arg(&fixture)
        .output()
        .expect("run tn check --explain-memory");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
    assert!(
        !report.contains("location: heap"),
        "no local of the fixture may be heap-allocated:\n{report}"
    );
    assert!(
        report.contains("type: enum:E") || report.contains("type: E"),
        "{report}"
    );
}
