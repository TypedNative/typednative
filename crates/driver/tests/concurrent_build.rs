//! Build invocations are independent: concurrent `tn build` runs must not swap
//! each other's intermediates, and a build started from a subdirectory of a
//! project must anchor its `target/` at the project root, not at the cwd.

mod common;

use common::{run_stdout, tn_build, write_file as write, Tree};

/// Two programs that differ only in the value they print, built at the same time
/// into outputs that share a file stem (`out`). The stem used to name the
/// intermediate file, so the two builds wrote the same `out.ll` and one
/// executable could carry the other program. Each executable must print its own
/// value, on every round, and no build directory may be left behind.
#[test]
fn concurrent_builds_with_the_same_output_stem_do_not_swap_programs() {
    let tree = Tree::new("concurrent_build_stem");
    write(
        &tree.join("a/app.tn"),
        "function main(): void {\n    print(1);\n}\n",
    );
    write(
        &tree.join("b/app.tn"),
        "function main(): void {\n    print(2);\n}\n",
    );
    std::fs::create_dir_all(tree.join("ctx")).expect("cwd");
    std::fs::create_dir_all(tree.join("x")).expect("x");
    std::fs::create_dir_all(tree.join("y")).expect("y");

    for round in 0..10 {
        let ctx = tree.join("ctx");
        let mut first_cmd = tn_build(
            &ctx,
            &["--backend", "llvm", "../a/app.tn", "-o", "../x/out.exe"],
        );
        let mut second_cmd = tn_build(
            &ctx,
            &["--backend", "llvm", "../b/app.tn", "-o", "../y/out.exe"],
        );
        let mut first = first_cmd.spawn().expect("spawn first build");
        let mut second = second_cmd.spawn().expect("spawn second build");
        let first_status = first.wait().expect("wait first build");
        let second_status = second.wait().expect("wait second build");
        assert!(first_status.success(), "round {round}: first build failed");
        assert!(
            second_status.success(),
            "round {round}: second build failed"
        );
        assert_eq!(
            run_stdout(&tree.join("x/out.exe")),
            "1",
            "round {round}: x/out.exe"
        );
        assert_eq!(
            run_stdout(&tree.join("y/out.exe")),
            "2",
            "round {round}: y/out.exe"
        );
    }

    // No manifest: the working directory (`ctx`) is the project root.
    let build_root = tree.join("ctx").join("target").join("tn_build");
    let leftover = std::fs::read_dir(&build_root)
        .map(|entries| entries.flatten().count())
        .unwrap_or(0);
    assert_eq!(
        leftover, 0,
        "successful builds must remove their build directories"
    );
}

/// A project declares its root with `package.tn.json`. Building its source from a
/// subdirectory must place the build directory and the incremental cache under
/// the project root, and must not create a `target/` in the subdirectory.
#[test]
fn build_from_a_subdirectory_anchors_target_at_the_project_root() {
    let tree = Tree::new("concurrent_build_anchor");
    write(
        &tree.join("package.tn.json"),
        "{ \"name\": \"proj\", \"version\": \"0.1.0\" }\n",
    );
    write(
        &tree.join("src/app.tn"),
        "function main(): void {\n    print(7);\n}\n",
    );
    let subdir = tree.join("deep/sub");
    std::fs::create_dir_all(&subdir).expect("subdir");

    let status = tn_build(
        &subdir,
        &["--backend", "llvm", "../../src/app.tn", "-o", "app.exe"],
    )
    .status()
    .expect("build from subdirectory");
    assert!(status.success(), "build from a subdirectory must succeed");
    assert!(
        !subdir.join("target").exists(),
        "a subdirectory must not receive a target/ directory"
    );
    assert_eq!(run_stdout(&subdir.join("app.exe")), "7");
}
