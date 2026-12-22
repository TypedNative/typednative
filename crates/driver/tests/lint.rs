//! Phase-40 `tn lint` surface: the trusted listing and the **E4015** diagnostics.
//!
//! A40-08: neither had a test, and the unknown-lint diagnostic was emitted with
//! no label and no `unlocated` marker, so it tripped `Handler::emit`'s invariant
//! and the driver reported an **E9000 ICE** (exit 101) instead of E4015.

use std::path::PathBuf;
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .expect("workspace root")
}

fn tree(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = repo_root().join("target").join("tn_tests").join(name);
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create tree");
    for (relative, text) in files {
        std::fs::write(root.join(relative), text).expect("write file");
    }
    root
}

fn tn(cwd: &PathBuf, args: &[&str]) -> (bool, String, String, Option<i32>) {
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(cwd)
        .args(args)
        .output()
        .expect("launch tn");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.code(),
    )
}

const TRUSTED: &str = "\
trusted function f(): i32 { return 1; }
function g(): i32 { return 2; }
function main(): void { print(g()); }
";

/// `tn lint trusted` lists every `trusted` declaration and its count, then exits
/// 0 without building.
#[test]
fn lint_trusted_lists_the_surface() {
    let dir = tree("tn_lint_trusted", &[("t.tn", TRUSTED)]);
    let (ok, stdout, stderr, code) = tn(&dir, &["lint", "trusted", "t.tn"]);
    assert!(ok, "lint trusted failed: {stderr}");
    assert_eq!(code, Some(0));
    assert_eq!(
        stdout, "trusted f\n1 trusted declaration(s)\n",
        "unexpected lint report"
    );
}

/// E4015: an unknown lint name is a diagnostic (exit 1), never an ICE.
#[test]
fn an_unknown_lint_is_e4015_not_an_ice() {
    let dir = tree("tn_lint_unknown", &[("t.tn", TRUSTED)]);
    let (ok, _, stderr, code) = tn(&dir, &["lint", "bogus", "t.tn"]);
    assert!(!ok, "an unknown lint must fail");
    assert_eq!(code, Some(1), "a diagnostic exits 1, not 101: {stderr}");
    assert!(stderr.contains("error[E4015]"), "{stderr}");
    assert!(stderr.contains("unknown lint `bogus`"), "{stderr}");
    assert!(
        !stderr.contains("E9000"),
        "the diagnostic must not surface as an ICE:\n{stderr}"
    );
}

const CONTEXT: &str = "\
import std.context;
import std.context.ProcessContext;
import std.fs;
import std.fs.FileSystemAuthority;

export function good(read fs: FileSystemAuthority): i32 { return 1; }
export function bad(read c: ProcessContext): i32 { return 2; }
export function nested(read c: ProcessContext?): i32 { return 3; }
function private_ok(read c: ProcessContext): i32 { return 4; }
function main(read c: ProcessContext): void { print(good(c.filesystem)); }
";

/// A51-07 (P51.2.1.u4): `tn lint context` reports each exported parameter whose type is
/// the bootstrap `ProcessContext` (also nested, as in `ProcessContext?`) as **W5101**,
/// and neither a slice parameter, a private function nor the entry `main`. A lint is not
/// a prohibition, so the run exits 0.
#[test]
fn lint_context_reports_exported_process_context_parameters() {
    let dir = tree("tn_lint_context", &[("t.tn", CONTEXT)]);
    let (ok, stdout, stderr, code) = tn(&dir, &["lint", "context", "t.tn"]);
    assert!(ok, "lint context failed: {stderr}");
    assert_eq!(code, Some(0));
    assert_eq!(stdout, "2 exported parameter(s) of type ProcessContext\n");
    assert!(
        stderr.contains("warning[W5101]: `bad` takes the bootstrap `ProcessContext`"),
        "{stderr}"
    );
    assert!(
        stderr.contains("warning[W5101]: `nested` takes the bootstrap `ProcessContext`"),
        "{stderr}"
    );
    for quiet in ["`good`", "`private_ok`", "`main`"] {
        assert!(
            !stderr.contains(&format!("W5101]: {quiet}")),
            "{quiet} must not be reported:\n{stderr}"
        );
    }
}

/// A user type that merely shares the name is inert, as for the entry rule.
#[test]
fn lint_context_ignores_a_user_type_named_process_context() {
    let text = "\
export struct ProcessContext { n: i32 }
export function f(read c: ProcessContext): i32 { return c.n; }
function main(): void { print(1); }
";
    let dir = tree("tn_lint_context_user", &[("t.tn", text)]);
    let (ok, stdout, stderr, _) = tn(&dir, &["lint", "context", "t.tn"]);
    assert!(ok, "{stderr}");
    assert_eq!(stdout, "0 exported parameter(s) of type ProcessContext\n");
    assert!(!stderr.contains("W5101"), "{stderr}");
}
