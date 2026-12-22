//! A04-05 (phase-04 §9): a stable snapshot of the HIR dump, next to the structural
//! validator (`hir::surface`). The validator catches a malformed node (surface
//! `Expr::Error`, a surviving inference variable, a read of an undeclared local) while
//! the tree is built; this pins the printed form the tooling shows, and that it is
//! byte-identical across runs.

use std::path::PathBuf;
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .expect("workspace root")
}

const SOURCE: &str = "\
struct Pair {
    a: i32,
}

function sum(read p: Pair): i32 {
    return p.a + 1;
}

function main(): void {
    print(sum(Pair(1)));
}
";

fn dump(source: &str) -> String {
    let dir = repo_root()
        .join("target")
        .join("tn_tests")
        .join("hir_snapshot");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create tree");
    let path = dir.join("snapshot.tn");
    std::fs::write(&path, source).expect("write source");
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--emit-hir")
        .arg(&path)
        .output()
        .expect("launch tn");
    assert!(
        out.status.success(),
        "`--emit-hir` failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout)
        .replace("\r\n", "\n")
        .to_string()
}

#[test]
fn the_hir_dump_is_a_stable_snapshot() {
    let expected = "\
function 129
  local 0 self: 22
  local 1 mapper: 23
  local 2 v: 19
  local 3 e: 20
    let 2 = try-else
    return
function 124
  local 0 p: 18
    return
function 125
    call
";
    let text = dump(SOURCE);
    assert_eq!(text, expected, "the HIR dump changed");

    // Determinism: the same source renders byte-identically.
    let again = dump(SOURCE);
    assert_eq!(text, again, "the HIR dump is not deterministic");
}
