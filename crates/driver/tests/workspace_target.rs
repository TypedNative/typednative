//! Where `tn build` puts its `target/` (Phase 44 workspaces): a workspace's
//! members and root share one `target/`; a nested workspace that does not list a
//! package does not capture it; an isolated package keeps its own; and
//! `TN_TARGET_DIR` replaces the directory outright.

mod common;

use common::{printing_program, run_stdout, write_file, Tree};
use std::path::Path;
use std::process::Command;

fn manifest(name: &str, workspaces: &[&str]) -> String {
    if workspaces.is_empty() {
        format!("{{ \"name\": \"{name}\", \"version\": \"0.1.0\" }}\n")
    } else {
        let list: Vec<String> = workspaces.iter().map(|w| format!("\"{w}\"")).collect();
        format!(
            "{{ \"name\": \"{name}\", \"version\": \"0.1.0\", \"workspaces\": [{}] }}\n",
            list.join(", ")
        )
    }
}

// The tests own their workspace and select any overrides explicitly.
fn workspace_cache(mut command: Command) -> Command {
    command
        .env_remove("TN_INCR_DIR")
        .env_remove("TN_TARGET_DIR");
    command
}

fn tn_build(cwd: &Path, args: &[&str]) -> Command {
    workspace_cache(common::tn_build(cwd, args))
}

fn build_ok(cwd: &Path, args: &[&str]) {
    let status = tn_build(cwd, args).status().expect("launch tn build");
    assert!(
        status.success(),
        "tn build {args:?} in {} failed",
        cwd.display()
    );
}

/// A workspace root listing two members, each with a `main`, and a root program.
fn workspace(tree: &Tree) {
    write_file(
        &tree.join("package.tn.json"),
        &manifest("ws", &["app", "tool"]),
    );
    write_file(&tree.join("app/package.tn.json"), &manifest("app", &[]));
    write_file(&tree.join("tool/package.tn.json"), &manifest("tool", &[]));
    write_file(&tree.join("app/main.tn"), &printing_program(1));
    write_file(&tree.join("tool/main.tn"), &printing_program(2));
    write_file(&tree.join("root.tn"), &printing_program(3));
}

#[test]
fn members_and_root_share_one_target_directory() {
    let tree = Tree::new("workspace_target_shared");
    workspace(&tree);

    build_ok(
        &tree.join("app"),
        &["--backend", "llvm", "main.tn", "-o", "app.exe"],
    );
    build_ok(
        &tree.join("tool"),
        &["--backend", "llvm", "main.tn", "-o", "tool.exe"],
    );
    build_ok(&tree, &["--backend", "llvm", "root.tn", "-o", "root.exe"]);

    assert!(
        tree.join("target/tn_incr").is_dir(),
        "the workspace root's target holds the cache"
    );
    assert!(
        !tree.join("app/target").exists(),
        "a member must not get its own target/"
    );
    assert!(
        !tree.join("tool/target").exists(),
        "a member must not get its own target/"
    );
    assert_eq!(run_stdout(&tree.join("app/app.exe")), "1");
    assert_eq!(run_stdout(&tree.join("tool/tool.exe")), "2");
    assert_eq!(run_stdout(&tree.join("root.exe")), "3");
}

#[test]
fn nested_workspace_that_does_not_list_the_member_does_not_capture_it() {
    let tree = Tree::new("workspace_target_nested");
    // The outer workspace lists `other`; the inner workspace lists `libs`. The
    // member `inner/app` is listed by neither, so it is its own project.
    write_file(
        &tree.join("package.tn.json"),
        &manifest("outer", &["other"]),
    );
    write_file(
        &tree.join("inner/package.tn.json"),
        &manifest("inner", &["libs"]),
    );
    write_file(
        &tree.join("inner/app/package.tn.json"),
        &manifest("app", &[]),
    );
    write_file(&tree.join("inner/app/main.tn"), &printing_program(4));

    build_ok(
        &tree.join("inner/app"),
        &["--backend", "llvm", "main.tn", "-o", "app.exe"],
    );

    assert!(
        tree.join("inner/app/target/tn_incr").is_dir(),
        "the member keeps its own target/"
    );
    assert!(
        !tree.join("inner/target").exists(),
        "the nested workspace must not capture it"
    );
    assert!(
        !tree.join("target").exists(),
        "the outer workspace must not capture it"
    );
    assert_eq!(run_stdout(&tree.join("inner/app/app.exe")), "4");
}

#[test]
fn isolated_package_keeps_its_own_target_directory() {
    let tree = Tree::new("workspace_target_isolated");
    write_file(&tree.join("package.tn.json"), &manifest("iso", &[]));
    write_file(&tree.join("main.tn"), &printing_program(5));

    build_ok(&tree, &["--backend", "llvm", "main.tn", "-o", "iso.exe"]);

    assert!(tree.join("target/tn_incr").is_dir());
    assert_eq!(run_stdout(&tree.join("iso.exe")), "5");
}

#[test]
fn target_dir_override_replaces_the_target_directory() {
    let tree = Tree::new("workspace_target_override");
    workspace(&tree);
    let custom = tree.join("custom-target");

    let status = tn_build(
        &tree.join("app"),
        &["--backend", "llvm", "main.tn", "-o", "env.exe"],
    )
    .env("TN_TARGET_DIR", &custom)
    .status()
    .expect("launch tn build");
    assert!(status.success());

    assert!(
        custom.join("tn_incr").is_dir(),
        "the override receives the cache"
    );
    assert!(
        !tree.join("target").exists(),
        "the workspace target is not used"
    );
    assert!(
        !tree.join("app/target").exists(),
        "the member target is not used"
    );
    assert_eq!(run_stdout(&tree.join("app/env.exe")), "1");
}

#[test]
fn concurrent_member_builds_in_one_workspace_never_fail() {
    let tree = Tree::new("workspace_target_concurrent");
    workspace(&tree);

    for round in 0..10 {
        let mut app = tn_build(
            &tree.join("app"),
            &["--backend", "llvm", "main.tn", "-o", "app.exe"],
        );
        let mut tool = tn_build(
            &tree.join("tool"),
            &["--backend", "llvm", "main.tn", "-o", "tool.exe"],
        );
        let mut root = tn_build(&tree, &["--backend", "llvm", "root.tn", "-o", "root.exe"]);
        let mut app = app.spawn().expect("spawn app build");
        let mut tool = tool.spawn().expect("spawn tool build");
        let mut root = root.spawn().expect("spawn root build");
        for (name, child) in [("app", &mut app), ("tool", &mut tool), ("root", &mut root)] {
            let status = child.wait().expect("wait build");
            assert!(
                status.success(),
                "round {round}: concurrent {name} build failed"
            );
        }
        assert_eq!(run_stdout(&tree.join("app/app.exe")), "1", "round {round}");
        assert_eq!(
            run_stdout(&tree.join("tool/tool.exe")),
            "2",
            "round {round}"
        );
        assert_eq!(run_stdout(&tree.join("root.exe")), "3", "round {round}");
    }
}

/// The Phase 44 action cache (here the C-import action) lives beside the per-body
/// cache, in the workspace root's `target/`, not in a member's `target/`.
#[test]
fn action_cache_lives_in_the_workspace_target() {
    let tree = Tree::new("workspace_target_action_cache");
    write_file(&tree.join("package.tn.json"), &manifest("ws", &["app"]));
    write_file(&tree.join("app/package.tn.json"), &manifest("app", &[]));
    write_file(
        &tree.join("app/src/main.tn"),
        "import c \"mathx.h\" as mathx;
         function main(): void { let x: i32 = mathx.add(1, 2); }
",
    );
    write_file(
        &tree.join("app/mathx.h"),
        "int add(int a, int b);
",
    );

    let status = workspace_cache(Command::new(env!("CARGO_BIN_EXE_tn")))
        .current_dir(tree.join("app"))
        .args([
            "check",
            "--target-triple=x86_64-unknown-linux-gnu",
            "--emit-namespace-roots",
        ])
        .arg(tree.join("app/src/main.tn"))
        .status()
        .expect("launch tn check");
    assert!(status.success(), "tn check of the member failed");

    let cache = tree.join("target/tn_incr/actions/cimport");
    assert!(
        cache.is_dir()
            && std::fs::read_dir(&cache)
                .map(|mut e| e.next().is_some())
                .unwrap_or(false),
        "the action cache entry must live in the workspace target at {}",
        cache.display()
    );
    assert!(
        !tree.join("app/target").exists(),
        "the member must not get its own target/"
    );
}
