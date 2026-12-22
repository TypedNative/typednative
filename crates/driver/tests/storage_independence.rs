//! A12-03 (phase-12 §5.6/§6.3, P12.5.6): the access-conflict analysis is
//! **GC-independent**. The invariant says the analysis never consults the storage
//! kind, so the same program shape must produce the same conflict whether the value
//! lives on the stack (`Stack + Local`) or on the traced heap (`Heap + Traced`,
//! selected by `managed`). If the analysis ever started keying on storage — for
//! example by ignoring conflicts on traced values — the two reports would diverge.

use std::path::PathBuf;
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .expect("workspace root")
}

/// Runs `tn check` on `text` written to a scratch file and returns the rendered
/// diagnostics that mention `E1101`, with the file path stripped (the two programs
/// live at different paths).
fn conflict_report(name: &str, text: &str) -> (bool, Vec<String>) {
    let dir = repo_root().join("target").join("tn_tests").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create tree");
    let path = dir.join("program.tn");
    std::fs::write(&path, text).expect("write program");
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(&dir)
        .arg("check")
        .arg("program.tn")
        .output()
        .expect("launch tn");
    let stderr = String::from_utf8_lossy(&out.stderr).replace("\r\n", "\n");
    let lines: Vec<String> = stderr
        .lines()
        .filter(|line| line.contains("error[E1101]"))
        .map(|line| line.replace("program.tn", "<input>"))
        .collect();
    (out.status.success(), lines)
}

const SHAPE: &str = "\
struct S {
    v: i32,
}

function f(): void {
    let {storage}s = S(1);
    let read a = s;
    let write b = s;
    b.v = 2;
    print(a.v);
}

function main(): void {
    f();
}
";

#[test]
fn the_access_conflict_does_not_depend_on_storage() {
    let stacked = SHAPE.replace("{storage}", "");
    let traced = SHAPE.replace("{storage}", "managed ");

    let (stack_ok, stack_conflicts) = conflict_report("a12_stack", &stacked);
    let (heap_ok, heap_conflicts) = conflict_report("a12_heap", &traced);

    assert!(!stack_ok, "the conflicting program must not check");
    assert!(!heap_ok, "the conflicting program must not check");
    assert_eq!(
        stack_conflicts.len(),
        1,
        "expected exactly one conflict: {stack_conflicts:?}"
    );
    assert_eq!(
        heap_conflicts.len(),
        1,
        "expected exactly one conflict: {heap_conflicts:?}"
    );
    assert_eq!(
        stack_conflicts, heap_conflicts,
        "the same read/write conflict must be reported at the same place whether the \
         value is `Stack + Local` or `Heap + Traced`"
    );
    assert!(
        stack_conflicts[0].contains("conflicting `read` and `write` accesses"),
        "{stack_conflicts:?}"
    );
}
