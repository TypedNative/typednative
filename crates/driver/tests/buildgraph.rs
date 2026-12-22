//! Phase 44 increment 3: the default `BuildGraph` debug dump.
//!
//! `tn check --emit-build-graph` lowers the frozen `PackageGraph` by the
//! `src/` / `src/main.tn` convention and prints the deterministic inspection
//! dump. These tests cover executable/library/empty detection and byte-level
//! determinism, and confirm the no-manifest synthetic path is unchanged.

use std::path::Path;

mod common;
use common::{repo_root, Tree};
use std::process::Command;

fn write_tree(name: &str, files: &[(&str, &str)]) -> Tree {
    let root = Tree::new(name);
    for (relative, text) in files {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create tree dir");
        }
        std::fs::write(&path, text).expect("write tree file");
    }
    root
}

/// Runs `tn check --emit-build-graph` on `root` and returns `(success, stdout)`.
fn emit_graph(root: &Path) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--emit-build-graph")
        .arg(root)
        .output()
        .expect("launch tn");
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
    )
}

#[test]
fn committed_default_executable_dumps_an_executable_target() {
    let root = repo_root().join("tests/packages/default_exec/src/main.tn");
    let (ok, stdout) = emit_graph(&root);
    assert!(ok, "{stdout}");
    assert!(
        stdout.contains("build-graph targets=1 products=1 artifacts=1 namespace-roots=1"),
        "{stdout}"
    );
    assert!(
        stdout.contains(
            "kind=executable name=default_exec package=default_exec@0.1.0 root=src/main.tn"
        ),
        "{stdout}"
    );
    assert!(
        stdout.contains("product 0 kind=executable target=0"),
        "{stdout}"
    );
    assert!(
        stdout.contains("artifact 0 kind=executable target=0"),
        "{stdout}"
    );
}

#[test]
fn committed_default_library_dumps_a_library_target() {
    let root = repo_root().join("tests/packages/default_lib/src/value.tn");
    let (ok, stdout) = emit_graph(&root);
    assert!(ok, "{stdout}");
    assert!(
        stdout.contains("kind=library name=default_lib package=default_lib@0.1.0 root=src"),
        "{stdout}"
    );
    assert!(
        stdout.contains("product 0 kind=library target=0"),
        "{stdout}"
    );
    assert!(
        stdout.contains(
            "namespace-root 0 name=default_lib target=0 provider=local-source-tree \
             package=default_lib@0.1.0 source-root=src"
        ),
        "{stdout}"
    );
}

#[test]
fn package_without_src_dumps_an_empty_graph() {
    let dir = write_tree(
        "tn_buildgraph_empty",
        &[
            (
                "app/package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            ("app/main.tn", "function main(): void {}\n"),
        ],
    );
    let (ok, stdout) = emit_graph(&dir.join("app").join("main.tn"));
    assert!(ok, "{stdout}");
    assert!(
        stdout.contains("build-graph targets=0 products=0 artifacts=0 namespace-roots=0"),
        "{stdout}"
    );
    assert!(!stdout.contains("target 0"), "{stdout}");
}

#[test]
fn dump_is_byte_identical_across_runs() {
    let root = repo_root().join("tests/packages/default_exec/src/main.tn");
    let (first_ok, first) = emit_graph(&root);
    let (second_ok, second) = emit_graph(&root);
    assert!(first_ok, "{first}");
    assert!(second_ok, "{second}");
    assert_eq!(first, second);
}

#[test]
fn no_manifest_graph_is_empty_and_compilation_is_unchanged() {
    let dir = write_tree(
        "tn_buildgraph_no_manifest",
        &[
            (
                "main.tn",
                "import sibling;\nfunction main(): void { print(sibling.value()); }\n",
            ),
            ("sibling.tn", "export function value(): i32 { return 7; }\n"),
        ],
    );
    let (ok, stdout) = emit_graph(&dir.join("main.tn"));
    assert!(ok, "{stdout}");
    assert!(stdout.contains("build-graph targets=0"), "{stdout}");
}

/// Runs `tn check --emit-build-graph` on `root` and returns
/// `(success, stdout + stderr)`.
fn check_graph(root: &Path) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--emit-build-graph")
        .arg(root)
        .output()
        .expect("launch tn");
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), combined)
}

const CUSTOM_MANIFEST: &str = r#"{ "name": "app", "version": "0.1.0" }"#;

#[test]
fn custom_build_tn_dumps_a_custom_executable() {
    let dir = write_tree(
        "tn_buildtn_custom_exec",
        &[
            ("app/package.tn.json", CUSTOM_MANIFEST),
            ("app/src/main.tn", "function main(): void {}\n"),
            (
                "app/build.tn",
                "import std.build;\n\
                 export function build(write b: build.Context) {\n\
                     let game = b.executable(\"game\", b.source(\"src/main.tn\"));\n\
                     game.namespace_path(\"render\", \"src/runtime/render\");\n\
                 }\n",
            ),
        ],
    );
    let (ok, output) = check_graph(&dir.join("app").join("src").join("main.tn"));
    assert!(ok, "expected success\n{output}");
    assert!(
        !output.contains("E4301"),
        "std.build must resolve\n{output}"
    );
    assert!(
        output.contains("kind=executable name=game package=app@0.1.0 root=src/main.tn"),
        "{output}"
    );
    assert!(
        output.contains(
            "provider=local-subtree package=app@0.1.0 source-root=src relative=runtime/render"
        ),
        "{output}"
    );
}

#[test]
fn custom_build_tn_dumps_a_custom_library_with_dependency() {
    let dir = write_tree(
        "tn_buildtn_custom_lib",
        &[
            (
                "app/package.tn.json",
                r#"{ "name": "app", "version": "0.1.0",
                    "dependencies": { "lib": { "path": "../lib" } } }"#,
            ),
            ("app/src/main.tn", "function main(): void {}\n"),
            (
                "lib/package.tn.json",
                r#"{ "name": "lib", "version": "0.1.0" }"#,
            ),
            (
                "lib/src/lib.tn",
                "export function value(): i32 { return 1; }\n",
            ),
            (
                "app/build.tn",
                "import std.build;\n\
                 export function build(write b: build.Context) {\n\
                     let lib = b.dependency(\"lib\");\n\
                     let core = b.library(\"core\", b.source(\"src\"));\n\
                     core.namespace(\"lib\", lib.namespace());\n\
                 }\n",
            ),
        ],
    );
    let (ok, output) = check_graph(&dir.join("app").join("src").join("main.tn"));
    assert!(ok, "expected success\n{output}");
    assert!(
        output.contains("kind=library name=core package=app@0.1.0 root=src"),
        "{output}"
    );
    assert!(
        output.contains("provider=local-source-tree package=lib@0.1.0 source-root=src"),
        "{output}"
    );
}

#[test]
fn unsupported_build_tn_construct_reports_e4432() {
    let dir = write_tree(
        "tn_buildtn_unsupported",
        &[
            ("app/package.tn.json", CUSTOM_MANIFEST),
            ("app/src/main.tn", "function main(): void {}\n"),
            (
                "app/build.tn",
                "import std.build;\n\
                 export function build(write b: build.Context) {\n\
                     while (false) { }\n\
                 }\n",
            ),
        ],
    );
    let (ok, output) = check_graph(&dir.join("app").join("src").join("main.tn"));
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4432"), "missing E4432\n{output}");
}

#[test]
fn malformed_build_signature_reports_e4432() {
    let dir = write_tree(
        "tn_buildtn_bad_signature",
        &[
            ("app/package.tn.json", CUSTOM_MANIFEST),
            ("app/src/main.tn", "function main(): void {}\n"),
            (
                "app/build.tn",
                "import std.build;\n\
                 export function build(b: i32) {\n\
                 }\n",
            ),
        ],
    );
    let (ok, output) = check_graph(&dir.join("app").join("src").join("main.tn"));
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4432"), "missing E4432\n{output}");
}

#[test]
fn default_convention_is_unchanged_without_build_tn() {
    let dir = write_tree(
        "tn_buildtn_default",
        &[
            ("app/package.tn.json", CUSTOM_MANIFEST),
            ("app/src/main.tn", "function main(): void {}\n"),
        ],
    );
    let (ok, output) = check_graph(&dir.join("app").join("src").join("main.tn"));
    assert!(ok, "expected success\n{output}");
    assert!(
        output.contains("kind=executable name=app package=app@0.1.0 root=src/main.tn"),
        "{output}"
    );
    assert!(
        output.contains("provider=local-source-tree package=app@0.1.0 source-root=src"),
        "{output}"
    );
}
