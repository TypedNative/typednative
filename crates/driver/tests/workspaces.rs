//! Phase 44 increment 8: workspace discovery, shared lockfile, and bulk checks.

use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn write_tree(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = repo_root().join("target").join("tn_tests").join(name);
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create tree");
    for (relative, text) in files {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create tree dir");
        }
        std::fs::write(&path, text).expect("write tree file");
    }
    root
}

/// Runs `tn check [FLAGS]` on a root file and returns `(success, stdout+stderr)`.
fn check_file_with(root: &Path, flags: &[&str]) -> (bool, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
    command.arg("check");
    for flag in flags {
        command.arg(flag);
    }
    let output = command.arg(root).output().expect("launch tn");
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), combined)
}

const WS_ROOT: &str = r#"{ "name": "ws", "version": "0.1.0", "private": true,
    "workspaces": ["app", "tools/*"] }"#;

fn workspace_files() -> Vec<(&'static str, &'static str)> {
    vec![
        ("ws/main.tn", "function main(): void { print(\"root\"); }\n"),
        ("ws/package.tn.json", WS_ROOT),
        (
            "ws/app/main.tn",
            "function main(): void { print(\"app\"); }\n",
        ),
        (
            "ws/app/package.tn.json",
            r#"{ "name": "app", "version": "0.1.0" }"#,
        ),
        (
            "ws/tools/tool_a/main.tn",
            "function main(): void { print(\"tool\"); }\n",
        ),
        (
            "ws/tools/tool_a/package.tn.json",
            r#"{ "name": "tool-a", "version": "0.1.0" }"#,
        ),
    ]
}

#[test]
fn workspace_with_members_checks_clean() {
    let dir = write_tree("ws_cli_clean", &workspace_files());
    let (ok, output) = check_file_with(&dir.join("ws").join("main.tn"), &[]);
    assert!(ok, "expected success\n{output}");
}

#[test]
fn member_path_invocation_checks_clean() {
    let dir = write_tree("ws_cli_member", &workspace_files());
    let (ok, output) = check_file_with(&dir.join("ws").join("app").join("main.tn"), &[]);
    assert!(ok, "expected success\n{output}");
}

#[test]
fn duplicate_member_reports_e4419() {
    let dir = write_tree(
        "ws_cli_dup",
        &[
            ("ws/main.tn", "function main(): void { }\n"),
            (
                "ws/package.tn.json",
                r#"{ "name": "ws", "version": "0.1.0", "workspaces": ["app", "app"] }"#,
            ),
            (
                "ws/app/package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
        ],
    );
    let (ok, output) = check_file_with(&dir.join("ws").join("main.tn"), &[]);
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4419"), "missing E4419\n{output}");
}

#[test]
fn missing_member_reports_e4418() {
    let dir = write_tree(
        "ws_cli_missing",
        &[
            ("ws/main.tn", "function main(): void { }\n"),
            (
                "ws/package.tn.json",
                r#"{ "name": "ws", "version": "0.1.0", "workspaces": ["absent"] }"#,
            ),
        ],
    );
    let (ok, output) = check_file_with(&dir.join("ws").join("main.tn"), &[]);
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4418"), "missing E4418\n{output}");
}

#[test]
fn glob_member_without_manifest_reports_e4418() {
    let dir = write_tree(
        "ws_cli_glob_bad",
        &[
            ("ws/main.tn", "function main(): void { }\n"),
            (
                "ws/package.tn.json",
                r#"{ "name": "ws", "version": "0.1.0", "workspaces": ["tools/*"] }"#,
            ),
            ("ws/tools/empty/keep.txt", ""),
        ],
    );
    let (ok, output) = check_file_with(&dir.join("ws").join("main.tn"), &[]);
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4418"), "missing E4418\n{output}");
}

#[test]
fn locked_workspace_without_lockfile_reports_e4408() {
    let dir = write_tree("ws_cli_locked_absent", &workspace_files());
    let (ok, output) = check_file_with(&dir.join("ws").join("main.tn"), &["--locked"]);
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4408"), "missing E4408\n{output}");
}

#[test]
fn locked_workspace_stale_lockfile_reports_e4408() {
    let dir = write_tree("ws_cli_locked_stale", &workspace_files());
    std::fs::write(
        dir.join("ws").join("tn.lock"),
        "{ \"version\": 1, \"packages\": [] }\n",
    )
    .unwrap();
    let (ok, output) = check_file_with(&dir.join("ws").join("main.tn"), &["--locked"]);
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4408"), "missing E4408\n{output}");
}

#[test]
fn member_invocation_uses_workspace_lockfile() {
    let dir = write_tree("ws_cli_member_locked", &workspace_files());
    let (ok, output) = check_file_with(&dir.join("ws").join("app").join("main.tn"), &["--locked"]);
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4408"), "missing E4408\n{output}");
    assert!(
        output.contains("tn.lock"),
        "diagnostic must name the shared lockfile\n{output}"
    );
}
