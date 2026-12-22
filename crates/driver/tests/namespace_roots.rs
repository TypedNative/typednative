//! Phase 44 increment 6: the per-target `NamespaceRootTable`.
//!
//! `tn check --emit-namespace-roots` finalizes the table after the `BuildGraph`
//! and `ActionGraph` and before Phase 43 discovery. These tests cover the
//! reserved `std` root, explicit local-subtree aliases, deterministic output,
//! and the collision diagnostics (**E4413**/**E4420**). Generated-source
//! validity is exercised by the `namespaceroots` unit tests, since no `build.tn`
//! spelling attaches a generated source product yet.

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

/// Runs `tn check [FLAGS]` on a root and returns `(success, stdout + stderr)`.
fn check(root: &Path, flags: &[&str]) -> (bool, String) {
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

const MANIFEST: &str = r#"{ "name": "app", "version": "0.1.0" }"#;

fn build_tree(name: &str, build: &str) -> PathBuf {
    write_tree(
        name,
        &[
            ("app/package.tn.json", MANIFEST),
            ("app/src/main.tn", "function main(): void {}\n"),
            ("app/build.tn", build),
        ],
    )
}

#[test]
fn dump_lists_the_reserved_std_and_a_local_subtree() {
    let dir = build_tree(
        "tn_roots_subtree",
        "import std.build;\n\
         export function build(write b: build.Context) {\n\
             let game = b.executable(\"game\", b.source(\"src/main.tn\"));\n\
             game.namespace_path(\"render\", \"src/runtime/render\");\n\
         }\n",
    );
    let (ok, output) = check(
        &dir.join("app").join("src").join("main.tn"),
        &["--emit-namespace-roots"],
    );
    assert!(ok, "expected success\n{output}");
    assert!(
        output.contains("namespace-root-table targets=1"),
        "{output}"
    );
    assert!(
        output.contains("name=std provider=standard-library validity=valid"),
        "{output}"
    );
    assert!(
        output.contains(
            "provider=local-subtree package=app@0.1.0 source-root=src relative=runtime/render \
             validity=valid"
        ),
        "{output}"
    );
}

#[test]
fn dump_is_byte_identical_across_runs() {
    let dir = build_tree(
        "tn_roots_determinism",
        "import std.build;\n\
         export function build(write b: build.Context) {\n\
             let game = b.executable(\"game\", b.source(\"src/main.tn\"));\n\
             game.namespace_path(\"render\", \"src/runtime/render\");\n\
         }\n",
    );
    let root = dir.join("app").join("src").join("main.tn");
    let (first_ok, first) = check(&root, &["--emit-namespace-roots"]);
    let (second_ok, second) = check(&root, &["--emit-namespace-roots"]);
    assert!(first_ok, "{first}");
    assert!(second_ok, "{second}");
    assert_eq!(first, second);
}

#[test]
fn same_name_alias_collision_reports_e4413() {
    let dir = build_tree(
        "tn_roots_collision",
        "import std.build;\n\
         export function build(write b: build.Context) {\n\
             let game = b.executable(\"game\", b.source(\"src/main.tn\"));\n\
             game.namespace_path(\"render\", \"src/a\");\n\
             game.namespace_path(\"render\", \"src/b\");\n\
         }\n",
    );
    let (ok, output) = check(&dir.join("app").join("src").join("main.tn"), &[]);
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4413"), "missing E4413\n{output}");
}

#[test]
fn custom_std_root_reports_e4420() {
    let dir = build_tree(
        "tn_roots_reserved_std",
        "import std.build;\n\
         export function build(write b: build.Context) {\n\
             let game = b.executable(\"game\", b.source(\"src/main.tn\"));\n\
             game.namespace_path(\"std\", \"src/std\");\n\
         }\n",
    );
    let (ok, output) = check(&dir.join("app").join("src").join("main.tn"), &[]);
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4420"), "missing E4420\n{output}");
}

#[test]
fn default_convention_dump_has_the_std_root() {
    let dir = write_tree(
        "tn_roots_default",
        &[
            ("app/package.tn.json", MANIFEST),
            ("app/src/main.tn", "function main(): void {}\n"),
        ],
    );
    let (ok, output) = check(
        &dir.join("app").join("src").join("main.tn"),
        &["--emit-namespace-roots"],
    );
    assert!(ok, "expected success\n{output}");
    assert!(
        output.contains("name=std provider=standard-library"),
        "{output}"
    );
    assert!(output.contains("provider=local-source-tree"), "{output}");
}

#[test]
fn namespace_path_alias_is_importable() {
    let build = "import std.build;\n\
                 export function build(write b: build.Context) {\n\
                     let game = b.executable(\"game\", b.source(\"src/main.tn\"));\n\
                     game.namespace_path(\"render\", \"src/runtime/render\");\n\
                 }\n";
    let main = "import render.camera;\n\
                function main(): void { print(camera.fov()); }\n";
    let camera = "export function fov(): i32 { return 4; }\n";

    // With the `render` alias the import resolves under `src/runtime/render`.
    let dir = write_tree(
        "tn_roots_alias_ok",
        &[
            ("app/package.tn.json", MANIFEST),
            ("app/build.tn", build),
            ("app/src/main.tn", main),
            ("app/src/runtime/render/camera.tn", camera),
        ],
    );
    let (ok, output) = check(&dir.join("app").join("src").join("main.tn"), &[]);
    assert!(ok, "expected the aliased import to resolve\n{output}");

    // Without the aliasing `build.tn`, `render.camera` keeps the ordinary
    // root-file-relative search and is not found (E4301).
    let dir = write_tree(
        "tn_roots_alias_missing",
        &[
            ("app/package.tn.json", MANIFEST),
            ("app/src/main.tn", main),
            ("app/src/runtime/render/camera.tn", camera),
        ],
    );
    let (ok, output) = check(&dir.join("app").join("src").join("main.tn"), &[]);
    assert!(!ok, "expected E4301 without the alias\n{output}");
    assert!(output.contains("E4301"), "missing E4301\n{output}");
}

#[test]
fn dependency_namespace_alias_is_importable() {
    // `core.namespace("lib", lib.namespace())` binds a dependency's `src/`
    // tree under `lib`, so `import lib.value` resolves in the dependency.
    let build = "import std.build;\n\
                 export function build(write b: build.Context) {\n\
                     let core = b.executable(\"core\", b.source(\"src/main.tn\"));\n\
                     let lib = b.dependency(\"lib\");\n\
                     core.namespace(\"lib\", lib.namespace());\n\
                 }\n";
    let dir = write_tree(
        "tn_roots_dep_alias",
        &[
            (
                "app/package.tn.json",
                r#"{ "name": "app", "version": "0.1.0",
                    "dependencies": { "lib": { "path": "../lib" } } }"#,
            ),
            ("app/build.tn", build),
            (
                "app/src/main.tn",
                "import lib.value;\nfunction main(): void { print(value.get()); }\n",
            ),
            (
                "lib/package.tn.json",
                r#"{ "name": "lib", "version": "0.1.0" }"#,
            ),
            (
                "lib/src/value.tn",
                "export function get(): i32 { return 9; }\n",
            ),
        ],
    );
    let (ok, output) = check(&dir.join("app").join("src").join("main.tn"), &[]);
    assert!(ok, "expected the dependency alias to resolve\n{output}");
}
