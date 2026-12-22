//! Phase 44 package metadata: `package.tn.json` diagnostics via `tn check`.

use std::path::Path;
use std::process::Command;

mod common;
use common::{repo_root, run_stdout, Tree};

fn write_tree(name: &str, files: &[(&str, &str)]) -> Tree {
    let root = Tree::new(name);
    write_tree_at(&root, files);
    root
}

/// Writes a package into an existing directory. The container form lets a test
/// place a header one level above the package root.
fn write_tree_at(root: &Path, files: &[(&str, &str)]) {
    for (relative, text) in files {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create tree dir");
        }
        std::fs::write(&path, text).expect("write tree file");
    }
}

/// The working directory for a `tn` invocation on `root`: the directory that
/// holds the root file. The compiler writes its intermediates under the project
/// root it finds from the input, so each test tree stays self-contained.
fn build_dir_of(root: &Path) -> &Path {
    root.parent().unwrap_or(root)
}

/// Runs `tn check` on a root file and returns `(success, stdout + stderr)`.
fn check_file(root: &Path) -> (bool, String) {
    check_file_with(root, &[])
}

/// Runs `tn check [FLAGS]` on a root file and returns `(success, stdout + stderr)`.
fn check_file_with(root: &Path, flags: &[&str]) -> (bool, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
    command.current_dir(build_dir_of(root));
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

fn check_tree(name: &str, files: &[(&str, &str)]) -> (bool, String) {
    let dir = write_tree(name, files);
    check_file(&dir.join("main.tn"))
}

fn chain_lockfile() -> String {
    std::fs::read_to_string(repo_root().join("tests/packages/chain/app/tn.lock"))
        .expect("committed chain lockfile")
}

const LIB_MANIFEST: &str = r#"{ "name": "lib", "version": "0.1.0" }"#;

/// Recreates the committed `chain` fixture in a fresh tree so its lockfile
/// (which records content hashes) applies byte-for-byte.
fn chain_tree(name: &str) -> Tree {
    chain_tree_with_app_version(name, "0.2.0")
}

fn chain_tree_with_app_version(name: &str, version: &str) -> Tree {
    let fixture = repo_root().join("tests").join("packages").join("chain");
    let app_main = std::fs::read_to_string(fixture.join("app/main.tn")).expect("app main.tn");
    let app_manifest =
        std::fs::read_to_string(fixture.join("app/package.tn.json")).expect("app manifest");
    let app_manifest = app_manifest.replace(
        "\"version\": \"0.2.0\"",
        &format!("\"version\": \"{version}\""),
    );
    let lib_manifest =
        std::fs::read_to_string(fixture.join("lib/package.tn.json")).expect("lib manifest");
    write_tree(
        name,
        &[
            ("app/main.tn", &app_main),
            ("app/package.tn.json", &app_manifest),
            ("lib/package.tn.json", &lib_manifest),
        ],
    )
}

/// A44-10/G44-10: two same-named types from different packages must not read
/// as "expected `struct`, found `struct`"; the message names the package (with
/// the manifest version), the module path and the type.
#[test]
fn mismatched_same_named_types_disambiguate_package_and_version() {
    let dir = write_tree(
        "tn_pkg_same_named_types",
        &[
            (
                "app/package.tn.json",
                r#"{ "name": "app", "version": "0.3.0", "dependencies": { "a": { "path": "./a" }, "b": { "path": "./b" } } }"#,
            ),
            (
                "app/main.tn",
                "import a.v.V as AV;\n\
                 import b.v.V as BV;\n\
                 function take(read x: AV): void { }\n\
                 function main(): void { take(BV()); }\n",
            ),
            (
                "app/a/package.tn.json",
                r#"{ "name": "a", "version": "0.1.0" }"#,
            ),
            ("app/a/v.tn", "export struct V { }\n"),
            (
                "app/b/package.tn.json",
                r#"{ "name": "b", "version": "0.2.0" }"#,
            ),
            ("app/b/v.tn", "export struct V { }\n"),
        ],
    );
    let (ok, output) = check_file(&dir.join("app").join("main.tn"));
    assert!(!ok, "expected E0301\n{output}");
    assert!(output.contains("E0301"), "{output}");
    assert!(output.contains("a v0.1.0::a::v::V"), "{output}");
    assert!(output.contains("b v0.2.0::b::v::V"), "{output}");
    assert!(
        !output.contains("expected `struct`, found `struct`"),
        "{output}"
    );
}

#[test]
fn valid_manifest_tree_checks_clean() {
    let (ok, output) = check_tree(
        "tn_pkg_valid",
        &[
            ("main.tn", "function main(): void { print(\"ok\"); }\n"),
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0", "compiler": ">=0.0.0" }"#,
            ),
        ],
    );
    assert!(ok, "expected success\n{output}");
}

#[test]
fn malformed_manifest_reports_e4401() {
    let (ok, output) = check_tree(
        "tn_pkg_e4401",
        &[
            ("main.tn", "function main(): void { }\n"),
            ("package.tn.json", "{ \"name\": \"app\", "),
        ],
    );
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4401"), "missing E4401\n{output}");
}

#[test]
fn invalid_name_reports_e4402() {
    let (ok, output) = check_tree(
        "tn_pkg_e4402",
        &[
            ("main.tn", "function main(): void { }\n"),
            (
                "package.tn.json",
                r#"{ "name": "Bad Name", "version": "0.1.0" }"#,
            ),
        ],
    );
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4402"), "missing E4402\n{output}");
}

#[test]
fn invalid_version_reports_e4403() {
    let (ok, output) = check_tree(
        "tn_pkg_e4403",
        &[
            ("main.tn", "function main(): void { }\n"),
            ("package.tn.json", r#"{ "name": "app", "version": "1.2" }"#),
        ],
    );
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4403"), "missing E4403\n{output}");
}

#[test]
fn incompatible_compiler_reports_e4404() {
    let (ok, output) = check_tree(
        "tn_pkg_e4404",
        &[
            ("main.tn", "function main(): void { }\n"),
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0", "compiler": ">=99.0.0" }"#,
            ),
        ],
    );
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4404"), "missing E4404\n{output}");
}

#[test]
fn unresolved_dependency_reports_e4405() {
    let (ok, output) = check_tree(
        "tn_pkg_e4405",
        &[
            ("main.tn", "function main(): void { }\n"),
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0",
                    "dependencies": { "lib": "^1.0.0" } }"#,
            ),
        ],
    );
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4405"), "missing E4405\n{output}");
}

#[test]
fn missing_dependency_source_reports_e4406() {
    let (ok, output) = check_tree(
        "tn_pkg_e4406",
        &[
            ("main.tn", "function main(): void { }\n"),
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0",
                    "dependencies": { "lib": { "path": "../missing" } } }"#,
            ),
        ],
    );
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4406"), "missing E4406\n{output}");
}

#[test]
fn committed_metadata_fixtures_check_clean() {
    for root in ["tests/packages/simple", "tests/packages/chain/app"] {
        let (ok, output) = check_file(&repo_root().join(root).join("main.tn"));
        assert!(ok, "expected success for {root}\n{output}");
    }
}

#[test]
fn committed_cycle_fixture_reports_e4407() {
    let (ok, output) = check_file(&repo_root().join("tests/packages/cycle/a/main.tn"));
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4407"), "missing E4407\n{output}");
    assert!(output.contains("a@0.1.0 -> b@0.1.0 -> a@0.1.0"), "{output}");
}

#[test]
fn no_manifest_tree_is_unchanged() {
    let (ok, output) = check_tree(
        "tn_pkg_no_manifest",
        &[
            (
                "main.tn",
                "import sibling;\nfunction main(): void { print(sibling.value()); }\n",
            ),
            ("sibling.tn", "export function value(): i32 { return 7; }\n"),
        ],
    );
    assert!(ok, "expected success\n{output}");
}

#[test]
fn locked_committed_chain_fixture_passes() {
    let (ok, output) = check_file_with(
        &repo_root().join("tests/packages/chain/app/main.tn"),
        &["--locked"],
    );
    assert!(ok, "expected success\n{output}");
}

#[test]
fn locked_chain_tree_with_matching_lockfile_passes() {
    let dir = chain_tree("tn_pkg_locked_match");
    std::fs::write(dir.join("app").join("tn.lock"), chain_lockfile()).expect("write lockfile");
    let (ok, output) = check_file_with(&dir.join("app").join("main.tn"), &["--locked"]);
    assert!(ok, "expected success\n{output}");
}

#[test]
fn locked_missing_lockfile_reports_e4408() {
    let dir = chain_tree("tn_pkg_locked_missing");
    let (ok, output) = check_file_with(&dir.join("app").join("main.tn"), &["--locked"]);
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4408"), "missing E4408\n{output}");
}

#[test]
fn locked_drift_reports_e4408() {
    let dir = chain_tree_with_app_version("tn_pkg_locked_drift", "0.3.0");
    std::fs::write(dir.join("app").join("tn.lock"), chain_lockfile()).expect("write lockfile");
    let (ok, output) = check_file_with(&dir.join("app").join("main.tn"), &["--locked"]);
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4408"), "missing E4408\n{output}");
    assert!(output.contains("0.3.0"), "{output}");
}

#[test]
fn drift_without_locked_is_silent() {
    let dir = chain_tree_with_app_version("tn_pkg_unlocked_drift", "0.3.0");
    std::fs::write(dir.join("app").join("tn.lock"), chain_lockfile()).expect("write lockfile");
    let (ok, output) = check_file(&dir.join("app").join("main.tn"));
    assert!(ok, "expected success\n{output}");
}

#[test]
fn locked_tampered_hash_reports_e4409() {
    let dir = chain_tree("tn_pkg_locked_tampered");
    let lock = chain_lockfile();
    let marker = "\"hash\": \"sha256:";
    let start = lock.find(marker).expect("hash marker") + marker.len();
    let end = start + lock[start..].find('"').expect("hash terminator");
    let mut tampered = lock;
    tampered.replace_range(start..end, &"0".repeat(64));
    std::fs::write(dir.join("app").join("tn.lock"), tampered).expect("write lockfile");
    let (ok, output) = check_file_with(&dir.join("app").join("main.tn"), &["--locked"]);
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4409"), "missing E4409\n{output}");
    assert!(!output.contains("E4408"), "unexpected E4408\n{output}");
}

#[test]
fn malformed_lockfile_reports_e4401() {
    let dir = write_tree(
        "tn_pkg_bad_lock",
        &[
            ("app/main.tn", ""),
            ("app/package.tn.json", LIB_MANIFEST),
            ("app/tn.lock", "{ \"version\": "),
        ],
    );
    let (ok, output) = check_file(&dir.join("app").join("main.tn"));
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4401"), "missing E4401\n{output}");
}

#[test]
fn internal_within_package_checks_clean() {
    let (ok, output) = check_tree(
        "tn_pkg_internal_ok",
        &[
            (
                "main.tn",
                "import util.helper;\nfunction main(): void { print(helper()); }\n",
            ),
            ("util.tn", "internal function helper(): i32 { return 5; }\n"),
            ("package.tn.json", LIB_MANIFEST),
        ],
    );
    assert!(ok, "expected success\n{output}");
}

#[test]
fn internal_across_packages_reports_e4416() {
    let dir = write_tree(
        "tn_pkg_internal_cross",
        &[
            (
                "app/main.tn",
                "import lib.hidden.Secret;\n\
                 function main(): void { let s = Secret(1); print(s.v); }\n",
            ),
            (
                "app/package.tn.json",
                r#"{ "name": "app", "version": "0.1.0",
                    "dependencies": { "lib": { "path": "./lib" } } }"#,
            ),
            ("app/lib/package.tn.json", LIB_MANIFEST),
            ("app/lib/hidden.tn", "internal struct Secret { v: i32 }\n"),
        ],
    );
    let (ok, output) = check_file(&dir.join("app").join("main.tn"));
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4416"), "missing E4416\n{output}");
    assert!(
        output.contains("`lib`"),
        "must name the defining package\n{output}"
    );
}

#[test]
fn exported_api_leaking_internal_reports_e4417() {
    let (ok, output) = check_tree(
        "tn_pkg_internal_leak",
        &[
            (
                "main.tn",
                "internal struct Hidden { v: i32 }\n\
                 export function make(): Hidden { return Hidden(1); }\n",
            ),
            ("package.tn.json", LIB_MANIFEST),
        ],
    );
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4417"), "missing E4417\n{output}");
    assert!(!output.contains("E4307"), "unexpected E4307\n{output}");
}
#[test]
fn declared_layer_assigns_the_package_and_reports_e5002() {
    // Phase 44 rev 12 / Phase 50 §2.1: a package *declares* its layer, so the
    // `core` capability rules reach a package whose name says nothing about it.
    // A `core`-layer module must not require libc, so an `extern(C)` binding is
    // E5002 here — the declared layer is what assigns it.
    let dir = write_tree(
        "tn_pkg_declared_layer",
        &[
            (
                "app/main.tn",
                "extern(C) function host_write(read fd: i32): i64;\n\
                 function main(): void { print(1); }\n",
            ),
            (
                "app/package.tn.json",
                r#"{ "name": "widgets", "version": "0.1.0", "layer": "core" }"#,
            ),
        ],
    );
    let (ok, output) = check_file(&dir.join("app").join("main.tn"));
    assert!(
        !ok,
        "expected the declared layer to assign `core`\n{output}"
    );
    assert!(output.contains("E5002"), "missing E5002\n{output}");
}

#[test]
fn unknown_declared_layer_reports_e4401() {
    // The vocabulary is closed, so a typo cannot silently leave a package
    // unlabelled.
    let dir = write_tree(
        "tn_pkg_bad_layer",
        &[
            ("app/main.tn", "function main(): void { }\n"),
            (
                "app/package.tn.json",
                r#"{ "name": "widgets", "version": "0.1.0", "layer": "gpu" }"#,
            ),
        ],
    );
    let (ok, output) = check_file(&dir.join("app").join("main.tn"));
    assert!(!ok, "expected E4401 for an unknown layer\n{output}");
    assert!(output.contains("E4401"), "missing E4401\n{output}");
}

#[test]
fn internal_does_not_require_a_manifest() {
    let (ok, output) = check_tree(
        "tn_pkg_internal_no_manifest",
        &[
            (
                "main.tn",
                "import util.helper;\nfunction main(): void { print(helper()); }\n",
            ),
            ("util.tn", "internal function helper(): i32 { return 5; }\n"),
        ],
    );
    assert!(ok, "expected success\n{output}");
}

/// Runs `tn <command> [FLAGS]` on a root file and returns `(success, stdout+stderr)`.
fn run_with(command: &str, root: &Path, flags: &[&str]) -> (bool, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
    cmd.current_dir(build_dir_of(root));
    cmd.arg(command);
    for flag in flags {
        cmd.arg(flag);
    }
    let output = cmd.arg(root).output().expect("launch tn");
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), combined)
}

/// A two-package tree (`app` path-depends on `lib`) for lockfile-writing tests.
fn write_lock_tree(name: &str) -> Tree {
    write_tree(
        name,
        &[
            ("app/main.tn", "function main(): void {}\n"),
            (
                "app/package.tn.json",
                r#"{ "name": "app", "version": "0.1.0",
                    "dependencies": { "lib": { "path": "../lib" } } }"#,
            ),
            ("lib/package.tn.json", LIB_MANIFEST),
            ("lib/lib.tn", "export function value(): i32 { return 1; }\n"),
        ],
    )
}

#[test]
fn write_lock_creates_and_refreshes_tn_lock() {
    let dir = write_lock_tree("tn_pkg_write_lock");
    let root = dir.join("app").join("main.tn");
    let lock_path = dir.join("app").join("tn.lock");
    assert!(!lock_path.exists(), "no lockfile before the build");

    let (ok, output) = run_with("build", &root, &["--write-lock"]);
    assert!(ok, "expected build success\n{output}");
    let first = std::fs::read(&lock_path).expect("tn.lock written");
    let text = String::from_utf8_lossy(&first).into_owned();
    assert!(text.contains("\"version\": 1"), "{text}");
    assert!(text.contains("\"name\": \"app\""), "{text}");
    assert!(text.contains("\"source\": \"path+.\""), "{text}");
    assert!(text.contains("\"name\": \"lib\""), "{text}");
    assert!(text.contains("\"source\": \"path+../lib\""), "{text}");

    // A refresh renders canonical bytes, so the second write is byte-identical.
    let (ok, output) = run_with("build", &root, &["--write-lock"]);
    assert!(ok, "expected refresh success\n{output}");
    assert_eq!(std::fs::read(&lock_path).unwrap(), first);

    // The written lockfile verifies under `--locked`.
    let (ok, output) = check_file_with(&root, &["--locked"]);
    assert!(ok, "expected `--locked` success\n{output}");
}

#[test]
fn check_does_not_write_the_lockfile() {
    let dir = write_lock_tree("tn_pkg_check_no_write");
    let root = dir.join("app").join("main.tn");
    let (ok, output) = check_file(&root);
    assert!(ok, "expected success\n{output}");
    assert!(
        !dir.join("app").join("tn.lock").exists(),
        "`tn check` must not write the filesystem"
    );
}

#[test]
fn write_lock_is_rejected_for_check() {
    let dir = write_lock_tree("tn_pkg_check_write_lock");
    let root = dir.join("app").join("main.tn");
    let (ok, output) = check_file_with(&root, &["--write-lock"]);
    assert!(!ok, "`check --write-lock` must be rejected\n{output}");
    assert!(output.contains("--write-lock"), "{output}");
}

#[test]
fn write_lock_requires_a_manifest() {
    // A manifestless tree is synthetic: `--write-lock` is accepted but writes
    // nothing (there is no lockfile to produce).
    let dir = write_tree(
        "tn_pkg_write_lock_synthetic",
        &[("main.tn", "function main(): void {}\n")],
    );
    let (ok, output) = run_with("build", &dir.join("main.tn"), &["--write-lock"]);
    assert!(ok, "expected success\n{output}");
    assert!(
        !dir.join("tn.lock").exists(),
        "synthetic mode has no lockfile"
    );
}

/// Runs `tn build` on `main.tn` of a package tree with the given backend and returns
/// `(success, stdout + stderr)`.
fn build_tree_main(tree: &Path, backend: &str, exe: &str) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(tree)
        .arg("build")
        .arg("--backend")
        .arg(backend)
        .arg(tree.join("main.tn"))
        .arg("-o")
        .arg(exe)
        .output()
        .expect("launch tn build");
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), combined)
}

/// Phase 44 invariant (CHANGELOG 2026-10-09): one `tn build` is one compilation unit,
/// and a dependency's sources are loaded into it. A value of type `unknown` declared in
/// a dependency therefore reaches the root build: since Phase 52 the box is
/// implemented, so the program builds and runs there, while the frozen C backend
/// (ENG-5.3) keeps rejecting it with E0704.
#[test]
fn dependency_unknown_value_reaches_the_root_build() {
    let tree = write_tree(
        "dep_unknown_invariant",
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0", "dependencies": { "lib": { "path": "./lib" } } }"#,
            ),
            ("lib/package.tn.json", LIB_MANIFEST),
            (
                "lib/shapes.tn",
                "export function classify(v: unknown): i32 {\n    if (v is i32) {\n        return v;\n    }\n    return 0;\n}\n",
            ),
            (
                "main.tn",
                "import lib.shapes.classify;\n\nfunction main(): void {\n    let v: unknown = 7;\n    print(classify(v));\n}\n",
            ),
        ],
    );
    let (success, output) = build_tree_main(&tree, "llvm", "app_llvm.exe");
    assert!(
        success,
        "llvm: a dependency's unknown must build into the root unit\n{output}"
    );
    if std::env::var("TN_C_DIFFERENTIAL").is_ok() {
        let (success, output) = build_tree_main(&tree, "c", "app_c.exe");
        assert!(
            !success,
            "c: the frozen backend must keep rejecting `unknown`\n{output}"
        );
        assert!(output.contains("E0704"), "c:\n{output}");
    }
}

/// Phase 44 invariant, positive side: a type and a function declared in a dependency
/// are compiled into the root build and run with the same output on both backends.
#[test]
fn dependency_types_are_compiled_into_the_root_build() {
    let tree = write_tree(
        "dep_one_unit",
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0", "dependencies": { "lib": { "path": "./lib" } } }"#,
            ),
            ("lib/package.tn.json", LIB_MANIFEST),
            (
                "lib/shapes.tn",
                "export struct Pt {\n    x: i32,\n}\n\nexport function xs(p: Pt): i32 {\n    return p.x;\n}\n",
            ),
            (
                "main.tn",
                "import lib.shapes.Pt;\nimport lib.shapes.xs;\n\nfunction main(): void {\n    print(xs(Pt(7)));\n}\n",
            ),
        ],
    );
    for backend in ["c", "llvm"] {
        let exe = format!("app_{backend}.exe");
        let (success, output) = build_tree_main(&tree, backend, &exe);
        assert!(success, "{backend}:\n{output}");
        assert_eq!(run_stdout(&tree.join(&exe)), "7", "{backend}");
    }
}

/// Phase 44 invariant guard (CHANGELOG 2026-10-09): one `tn build` is one compilation
/// unit. `build_c` takes one generated source; `build_llvm` takes one generated IR
/// source plus the fixed runtime, which is not a Tn unit. These annotations fail to
/// compile if either signature starts to accept further Tn sources, so the identity of
/// `unknown` values is revisited before that change lands
/// (docs/design/unknown-runtime-representation-proposal.md, section 4).
#[test]
fn each_backend_build_takes_one_generated_source() {
    let _c: fn(&str, &Path, &_, u8, &Path) -> Result<(), String> = link::build_c;
    let _l: fn(&str, &str, &Path, &_, u8, &Path) -> Result<(), String> = link::build_llvm;
}

#[test]
fn a_public_family_must_start_with_the_declaring_package_name() {
    // Phase 53 §2.14 item 1: the first family segment is the owning package, so
    // two packages cannot collide on a family. The manifest here names `widgets`.
    let manifest = r#"{ "name": "widgets", "version": "0.1.0" }"#;
    let tree = |family: &str| {
        let util = format!(
            "@abi(\"{family}\", major = 1)
             export extern(public) function version(): i32 {{ return 1; }}
"
        );
        vec![
            (
                "main.tn".to_string(),
                "import util.version;
function main(): void { print(version()); }
"
                .to_string(),
            ),
            ("util.tn".to_string(), util),
            ("package.tn.json".to_string(), manifest.to_string()),
        ]
    };
    let run = |name: &str, family: &str| {
        let files = tree(family);
        let refs: Vec<(&str, &str)> = files
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        check_tree(name, &refs)
    };
    let (ok, output) = run("tn_pkg_public_family_owned", "widgets.codec");
    assert!(
        ok,
        "an owned family must check clean
{output}"
    );
    let (ok, output) = run("tn_pkg_public_family_unowned", "acme.codec");
    assert!(
        !ok,
        "expected failure
{output}"
    );
    assert!(
        output.contains("E5304"),
        "missing E5304
{output}"
    );
}

/// S25 (Phase 44 rev 21): a package declares its semantic switches in
/// `package.tn.json` instead of the invocation. `partial_moves` is the flag that
/// changes **which programs are valid**, so the package decides: the projected
/// move is accepted in a package that declares it and stays E0012 elsewhere -
/// including in a dependency pulled into the same compilation.
#[test]
fn a_package_declares_partial_moves() {
    let projected_move = "struct Inner {\n    v: i32,\n}\n\n\
                          struct Outer {\n    inner: Inner,\n}\n\n\
                          function take(read o: Outer): i32 {\n    \
                          let move f = o.inner;\n    return f.v;\n}\n\n\
                          function main(): void {\n    \
                          let o = Outer { inner: Inner { v: 7 } };\n    \
                          println(take(o));\n}\n";
    let (ok, output) = check_tree(
        "pkg_semantics_partial_moves_on",
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0", "semantics": { "partial_moves": true } }"#,
            ),
            ("main.tn", projected_move),
        ],
    );
    assert!(ok, "the declaring package accepts the form\n{output}");
    // The same program without the key keeps the language default: E0012.
    let (ok, output) = check_tree(
        "pkg_semantics_partial_moves_off",
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            ("main.tn", projected_move),
        ],
    );
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E0012"), "missing E0012\n{output}");
}

/// S25: the switch is per **package**, not per build. The root enables
/// `partial_moves`; a dependency that does not declare it is still checked under
/// the default, and the diagnostic lands in the dependency's own file.
#[test]
fn a_dependency_is_checked_under_its_own_semantics() {
    let helper = "struct Inner {\n    v: i32,\n}\n\n\
                  struct Outer {\n    inner: Inner,\n}\n\n\
                  export function use_it(): i32 {\n    \
                  let o = Outer { inner: Inner { v: 3 } };\n    \
                  let move f = o.inner;\n    return f.v;\n}\n";
    let app = "import lib.helper.use_it;\n\n\
               function main(): void {\n    println(use_it());\n}\n";
    let app_manifest = r#"{ "name": "app", "version": "0.1.0", "semantics": { "partial_moves": true }, "dependencies": { "lib": { "path": "./lib" } } }"#;
    let lib_off = r#"{ "name": "lib", "version": "0.1.0" }"#;
    let lib_on = r#"{ "name": "lib", "version": "0.1.0", "semantics": { "partial_moves": true } }"#;

    let (ok, output) = check_tree(
        "pkg_semantics_dependency_off",
        &[
            ("package.tn.json", app_manifest),
            ("main.tn", app),
            ("lib/package.tn.json", lib_off),
            ("lib/helper.tn", helper),
        ],
    );
    assert!(!ok, "expected the dependency to reject\n{output}");
    assert!(output.contains("E0012"), "missing E0012\n{output}");
    assert!(
        output.contains("helper.tn"),
        "the diagnostic must name the dependency's file\n{output}"
    );

    let (ok, output) = check_tree(
        "pkg_semantics_dependency_on",
        &[
            ("package.tn.json", app_manifest),
            ("main.tn", app),
            ("lib/package.tn.json", lib_on),
            ("lib/helper.tn", helper),
        ],
    );
    assert!(ok, "both packages declare the switch\n{output}");
}

/// S25: `strict_memory` is a package declaration too - the implicit managed
/// fallback is E2001 in the package that asks for it, and stays the P1900 note
/// everywhere else.
#[test]
fn strict_memory_is_a_package_declaration() {
    let class_code = "class Box {\n    v: i32,\n}\n\n\
                      function main(): void {\n    \
                      let b = Box { v: 1 };\n    println(b.v);\n}\n";
    let (ok, output) = check_tree(
        "pkg_semantics_strict_memory_on",
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0", "semantics": { "strict_memory": true } }"#,
            ),
            ("main.tn", class_code),
        ],
    );
    assert!(!ok, "expected E2001\n{output}");
    assert!(output.contains("E2001"), "missing E2001\n{output}");
    let (ok, output) = check_tree(
        "pkg_semantics_strict_memory_off",
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            ("main.tn", class_code),
        ],
    );
    assert!(ok, "the default keeps the perf note\n{output}");
    assert!(output.contains("P1900"), "missing P1900\n{output}");
}

/// S25 / Phase 20 §13 item 1: `no_gc` is a package declaration; a package that
/// declares it rejects a class with **E2004** instead of the **P1900** note.
#[test]
fn no_gc_is_a_package_declaration() {
    let class_code = "class Box {\n    v: i32,\n}\n\n\
                      function main(): void {\n    \
                      let b = Box { v: 1 };\n    println(b.v);\n}\n";
    let (ok, output) = check_tree(
        "pkg_semantics_no_gc_on",
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0", "semantics": { "no_gc": true } }"#,
            ),
            ("main.tn", class_code),
        ],
    );
    assert!(!ok, "expected E2004\n{output}");
    assert!(output.contains("E2004"), "missing E2004\n{output}");
    let (ok, output) = check_tree(
        "pkg_semantics_no_gc_off",
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            ("main.tn", class_code),
        ],
    );
    assert!(ok, "the default keeps the perf note\n{output}");
    assert!(output.contains("P1900"), "missing P1900\n{output}");
}

/// Phase 20 §13 item 1 (rev 8): a dependency that declares `no_gc` under a
/// collecting root is still diagnosed in its own sources. The reverse is not an
/// opt-out: a collector-free root makes the mode build-wide, because the binary
/// links one runtime variant.
#[test]
fn a_dependency_declares_no_gc_in_its_own_sources() {
    let helper = "class L {\n    v: i32,\n}\n\n\
                  export function make(): i32 {\n    \
                  let b = L { v: 3 };\n    return b.v;\n}\n";
    let app = "import lib.helper.make;\n\n\
               function main(): void {\n    println(make());\n}\n";
    let app_collecting =
        r#"{ "name": "app", "version": "0.1.0", "dependencies": { "lib": { "path": "./lib" } } }"#;
    let lib_no_gc = r#"{ "name": "lib", "version": "0.1.0", "semantics": { "no_gc": true } }"#;

    let (ok, output) = check_tree(
        "pkg_semantics_dependency_no_gc",
        &[
            ("package.tn.json", app_collecting),
            ("main.tn", app),
            ("lib/package.tn.json", lib_no_gc),
            ("lib/helper.tn", helper),
        ],
    );
    assert!(!ok, "expected the dependency to reject\n{output}");
    assert!(output.contains("E2004"), "missing E2004\n{output}");
    assert!(
        output.contains("helper.tn"),
        "the diagnostic must name the dependency's file\n{output}"
    );

    // The root is collector-free, so the whole build is: the dependency that
    // does not declare the switch is diagnosed too (it links the no-GC runtime).
    let app_no_gc = r#"{ "name": "app", "version": "0.1.0", "semantics": { "no_gc": true }, "dependencies": { "lib": { "path": "./lib" } } }"#;
    let lib_collecting = r#"{ "name": "lib", "version": "0.1.0" }"#;
    let (ok, output) = check_tree(
        "pkg_semantics_root_no_gc",
        &[
            ("package.tn.json", app_no_gc),
            ("main.tn", app),
            ("lib/package.tn.json", lib_collecting),
            ("lib/helper.tn", helper),
        ],
    );
    assert!(
        !ok,
        "a collector-free root makes the mode build-wide\n{output}"
    );
    assert!(output.contains("E2004"), "missing E2004\n{output}");
    assert!(
        output.contains("helper.tn"),
        "the dependency is diagnosed under the runtime it links\n{output}"
    );
}

/// Phase 44 §24: only the root package may declare the program's allocator; a
/// dependency's declaration is E4439 and the diagnostic names its file.
#[test]
fn a_dependency_cannot_declare_the_global_allocator() {
    let helper = "import alloc.allocator;\n\n\
                  @global_allocator\n\
                  let A: allocator.SystemAllocator = allocator.SystemAllocator();\n\n\
                  export function use_it(): i32 {\n    return 3;\n}\n";
    let app = "import lib.helper.use_it;\n\n\
               function main(): void {\n    println(use_it());\n}\n";
    let app_manifest =
        r#"{ "name": "app", "version": "0.1.0", "dependencies": { "lib": { "path": "./lib" } } }"#;
    let lib_manifest = r#"{ "name": "lib", "version": "0.1.0" }"#;
    let (ok, output) = check_tree(
        "pkg_global_allocator_dependency",
        &[
            ("package.tn.json", app_manifest),
            ("main.tn", app),
            ("lib/package.tn.json", lib_manifest),
            ("lib/helper.tn", helper),
        ],
    );
    assert!(!ok, "expected E4439\n{output}");
    assert!(output.contains("E4439"), "missing E4439\n{output}");
    assert!(
        output.contains("helper.tn"),
        "the diagnostic must name the dependency's file\n{output}"
    );
}

/// The root package's declaration is accepted (the fixture
/// `tests/no_gc/global_allocator.tn` exercises the forwarding itself).
#[test]
fn the_root_package_may_declare_the_global_allocator() {
    let source = "import alloc.allocator;\n\n\
                  @global_allocator\n\
                  let A: allocator.SystemAllocator = allocator.SystemAllocator();\n\n\
                  function main(): void {\n    println(7);\n}\n";
    let (ok, output) = check_tree(
        "pkg_global_allocator_root",
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            ("main.tn", source),
        ],
    );
    assert!(ok, "the root declaration must be accepted\n{output}");
}

/// S25: the block is validated key by key, so a misspelt switch cannot leave the
/// package silently checked under the default.
#[test]
fn the_semantics_block_is_validated() {
    for (name, manifest) in [
        (
            "pkg_semantics_unknown_key",
            r#"{ "name": "app", "version": "0.1.0", "semantics": { "bogus": true } }"#,
        ),
        (
            "pkg_semantics_not_object",
            r#"{ "name": "app", "version": "0.1.0", "semantics": true }"#,
        ),
        (
            "pkg_semantics_not_boolean",
            r#"{ "name": "app", "version": "0.1.0", "semantics": { "partial_moves": 1 } }"#,
        ),
    ] {
        let (ok, output) = check_tree(
            name,
            &[
                ("package.tn.json", manifest),
                ("main.tn", "function main(): void {\n    print(1);\n}\n"),
            ],
        );
        assert!(!ok, "{name}: expected failure\n{output}");
        assert!(output.contains("E4401"), "{name}: missing E4401\n{output}");
    }
}

// ---------------------------------------------------------------------------
// Phase 44 §20.6 (increment 10): `target.*` and the folding `if` in `build.tn`.
// ---------------------------------------------------------------------------

/// A package that declares the same `build.tn` under two targets: the selected
/// arm decides the executable's name, so the frozen graph differs.
fn facts_package(name: &str, build: &str) -> Tree {
    write_tree(
        name,
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            ("build.tn", build),
            ("src/main.tn", "function main(): void { print(1); }\n"),
            ("src/win.tn", "function main(): void { print(2); }\n"),
            ("src/posix.tn", "function main(): void { print(3); }\n"),
        ],
    )
}

fn check_tree_with(root: &Tree, flags: &[&str]) -> (bool, String) {
    check_file_with(&root.join("src/main.tn"), flags)
}

#[test]
fn the_target_facts_select_one_arm_of_an_if() {
    let build = "export function build(b: build.Context): void {\n\
                     let main = b.source(\"src/main.tn\");\n\
                     if (target.os == \"windows\") {\n\
                         let win = b.source(\"src/win.tn\");\n\
                         let you = b.executable(\"app_win\", main);\n\
                     } else {\n\
                         let posix = b.source(\"src/posix.tn\");\n\
                         let you = b.executable(\"app_posix\", main);\n\
                     }\n\
                     let last = b.executable(\"app\", main);\n\
                 }\n";
    let windows = facts_package("pkg_facts_windows", build);
    let (ok, output) = check_tree_with(
        &windows,
        &[
            "--emit-build-graph",
            "--target-triple",
            "x86_64-pc-windows-msvc",
        ],
    );
    assert!(ok, "the windows arm must build\n{output}");
    assert!(
        output.contains("name=app_win"),
        "windows arm missing\n{output}"
    );
    assert!(
        !output.contains("name=app_posix"),
        "the unselected arm must not reach the graph\n{output}"
    );

    let linux = facts_package("pkg_facts_linux", build);
    let (ok, output) = check_tree_with(
        &linux,
        &[
            "--emit-build-graph",
            "--target-triple",
            "x86_64-unknown-linux-gnu",
        ],
    );
    assert!(ok, "the posix arm must build\n{output}");
    assert!(
        output.contains("name=app_posix"),
        "posix arm missing\n{output}"
    );
    assert!(
        !output.contains("name=app_win"),
        "the unselected arm must not reach the graph\n{output}"
    );
}

#[test]
fn an_unselected_arm_is_still_validated() {
    // The error lives in the arm Windows would take; this run targets Linux, so
    // the arm is not selected - and a mis-declared call must still be reported
    // (Phase 44 §20.6 item 2), without reaching the graph.
    let build = "export function build(b: build.Context): void {\n\
                     let main = b.source(\"src/main.tn\");\n\
                     if (target.os == \"windows\") {\n\
                         let bad = b.not_a_builder(\"src/win.tn\");\n\
                     } else {\n\
                         let you = b.executable(\"app_posix\", main);\n\
                     }\n\
                 }\n";
    let tree = facts_package("pkg_facts_unselected_arm", build);
    let (ok, output) = check_tree_with(&tree, &["--target-triple", "x86_64-unknown-linux-gnu"]);
    assert!(!ok, "the unselected arm must be validated\n{output}");
    assert!(
        output.contains("unsupported build.Context method `not_a_builder`"),
        "missing the unselected arm's diagnostic\n{output}"
    );
}

#[test]
fn a_condition_that_does_not_fold_is_e4432() {
    let build = "export function build(b: build.Context): void {\n\
                     let main = b.source(\"src/main.tn\");\n\
                     let os = \"windows\";\n\
                     if (os == \"windows\") {\n\
                         let you = b.executable(\"app_win\", main);\n\
                     }\n\
                 }\n";
    let tree = facts_package("pkg_facts_non_folding", build);
    let (ok, output) = check_tree_with(&tree, &[]);
    assert!(!ok, "a non-folding condition is E4432\n{output}");
    assert!(output.contains("E4432"), "missing E4432\n{output}");
    assert!(
        output.contains("must fold to a constant"),
        "missing the folding rule\n{output}"
    );
}

#[test]
fn a_mismatched_comparison_names_both_kinds() {
    let build = "export function build(b: build.Context): void {\n\
                     if (target.pointer_bits == \"64\") {\n\
                         let x = b.source(\"src/win.tn\");\n\
                     }\n\
                 }\n";
    let tree = facts_package("pkg_facts_mismatch", build);
    let (ok, output) = check_tree_with(&tree, &[]);
    assert!(!ok, "a mismatched comparison is reported\n{output}");
    assert!(output.contains("E4432"), "missing E4432\n{output}");
    assert!(
        output.contains("integer") && output.contains("string"),
        "the report must name both kinds\n{output}"
    );
}

#[test]
fn a_local_named_target_shadows_the_facts() {
    // `let target = ...` stays an ordinary binding; the facts are then not
    // reachable through that name, and the diagnostic says so instead of
    // silently reading a stale fact (Phase 44 §20.6 item 1).
    let build = "export function build(b: build.Context): void {\n\
                     let target = b.source(\"src/main.tn\");\n\
                     if (target.os == \"windows\") {\n\
                         let x = b.source(\"src/win.tn\");\n\
                     }\n\
                 }\n";
    let tree = facts_package("pkg_facts_shadowed", build);
    let (ok, output) = check_tree_with(&tree, &[]);
    assert!(!ok, "the shadowed name cannot read a fact\n{output}");
    assert!(
        output.contains("`target` is bound locally"),
        "missing the shadowing diagnostic\n{output}"
    );
}

#[test]
fn a_short_circuit_does_not_hide_a_non_constant_side() {
    // The left side is constant *and true* on Windows, so a short-circuiting
    // evaluator would accept the condition; §20.6 item 1 requires the whole
    // condition to fold, so both sides are evaluated and the `let` side makes it
    // E4432.
    let build = "export function build(b: build.Context): void {\n\
                     let main = b.source(\"src/main.tn\");\n\
                     let os = \"windows\";\n\
                     if (target.os == \"windows\" && os == \"windows\") {\n\
                         let you = b.executable(\"app_win\", main);\n\
                     }\n\
                 }\n";
    let tree = facts_package("pkg_facts_short_circuit", build);
    let (ok, output) = check_tree_with(&tree, &["--target-triple", "x86_64-pc-windows-msvc"]);
    assert!(
        !ok,
        "a non-constant right side must not be hidden\n{output}"
    );
    assert!(output.contains("E4432"), "missing E4432\n{output}");
    assert!(
        output.contains("must fold to a constant"),
        "missing the folding rule\n{output}"
    );
}

// ---------------------------------------------------------------------------
// Phase 44 §20.1-§20.3 (increment 10): the `b.c` declarations and their
// expansion at graph-freeze time.
// ---------------------------------------------------------------------------

/// A package with a small C tree: `c/helpers.c`, `c/nested/deep.c`, a header and
/// a non-`.c` file that must be ignored.
fn c_package(name: &str, build: &str) -> Tree {
    write_tree(
        name,
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            ("build.tn", build),
            ("src/main.tn", "function main(): void { print(1); }\n"),
            ("c/helpers.c", "int helpers_answer(void) { return 42; }\n"),
            ("c/nested/deep.c", "int deep(void) { return 1; }\n"),
            ("c/include/helpers.h", "#pragma once\n"),
            ("c/notes.txt", "not a source\n"),
        ],
    )
}

#[test]
fn a_c_static_library_expands_its_sources() {
    let build = "export function build(b: build.Context): void {\n\
                     let main = b.source(\"src/main.tn\");\n\
                     let helpers = b.c.static_library(\"ffi_helpers\");\n\
                     helpers.add_source_dir(\"c\");\n\
                     helpers.add_source_tree(\"c/nested\");\n\
                     helpers.add_include_dir(\"c/include\");\n\
                     helpers.add_define(\"WIN32_LEAN_AND_MEAN\", \"1\");\n\
                     helpers.set_standard(\"c11\");\n\
                     helpers.export_header(\"c/include/helpers.h\");\n\
                     let app = b.executable(\"app\", main);\n\
                 }\n";
    let tree = c_package("pkg_c_expansion", build);
    let (ok, output) = check_tree_with(&tree, &["--emit-build-graph"]);
    assert!(ok, "the C library must declare\n{output}");
    // §20.2 item 2: only `.c` files; §20.2 item 3: normalized path order.
    assert!(
        output.contains("c-library 0 kind=static-library name=ffi_helpers"),
        "missing the C library line\n{output}"
    );
    assert!(
        output.contains("sources=c/helpers.c,c/nested/deep.c"),
        "the expansion must be the two `.c` files in path order\n{output}"
    );
}

#[test]
fn a_missing_c_path_is_e4435() {
    let build = "export function build(b: build.Context): void {\n\
                     let helpers = b.c.static_library(\"ffi_helpers\");\n\
                     helpers.add_source_tree(\"c/nope\");\n\
                 }\n";
    let tree = c_package("pkg_c_missing", build);
    let (ok, output) = check_tree_with(&tree, &[]);
    assert!(!ok, "a missing source directory is E4435\n{output}");
    assert!(output.contains("E4435"), "missing E4435\n{output}");
    assert!(
        output.contains("`c/nope` does not exist"),
        "the diagnostic must name the path\n{output}"
    );
}

#[test]
fn a_non_c_source_is_e4436() {
    let build = "export function build(b: build.Context): void {\n\
                     let helpers = b.c.static_library(\"ffi_helpers\");\n\
                     helpers.add_source_file(\"c/notes.txt\");\n\
                 }\n";
    let tree = c_package("pkg_c_wrong_kind", build);
    let (ok, output) = check_tree_with(&tree, &[]);
    assert!(!ok, "a non-`.c` source is E4436\n{output}");
    assert!(output.contains("E4436"), "missing E4436\n{output}");
}

#[test]
fn a_directory_given_to_add_source_file_is_e4436() {
    let build = "export function build(b: build.Context): void {\n\
                     let helpers = b.c.static_library(\"ffi_helpers\");\n\
                     helpers.add_source_file(\"c\");\n\
                 }\n";
    let tree = c_package("pkg_c_dir_as_file", build);
    let (ok, output) = check_tree_with(&tree, &[]);
    assert!(
        !ok,
        "a directory where a file is declared is reported\n{output}"
    );
    assert!(output.contains("E4436"), "missing E4436\n{output}");
    assert!(
        output.contains("is a directory"),
        "the directory case must say so\n{output}"
    );
}

#[test]
fn an_exclude_that_removed_nothing_warns_w4435() {
    let build = "export function build(b: build.Context): void {\n\
                     let helpers = b.c.static_library(\"ffi_helpers\");\n\
                     helpers.add_source_dir(\"c\");\n\
                     helpers.exclude_source(\"c/never_seen.c\");\n\
                 }\n";
    let tree = c_package("pkg_c_exclude", build);
    let (ok, output) = check_tree_with(&tree, &[]);
    // A warning does not fail the build (Phase 44 §20.2 item 5).
    assert!(ok, "an unmatched exclude is a warning\n{output}");
    assert!(output.contains("W4435"), "missing W4435\n{output}");
}

#[test]
fn a_c_path_outside_the_package_is_e4414() {
    let build = "export function build(b: build.Context): void {\n\
                     let helpers = b.c.static_library(\"ffi_helpers\");\n\
                     helpers.add_source_file(\"../outside.c\");\n\
                 }\n";
    let tree = c_package("pkg_c_escape", build);
    let (ok, output) = check_tree_with(&tree, &[]);
    assert!(!ok, "a path leaving the package is E4414\n{output}");
    assert!(output.contains("E4414"), "missing E4414\n{output}");
}

// ---------------------------------------------------------------------------
// Phase 44 §20.1/§20.5 (increment 10): link inputs.
// ---------------------------------------------------------------------------

#[test]
fn a_target_links_its_c_libraries_in_call_order() {
    let build = "export function build(b: build.Context): void {\n\
                     let helpers = b.c.static_library(\"ffi_helpers\");\n\
                     helpers.add_source_dir(\"c\");\n\
                     let app = b.executable(\"app\", b.source(\"src/main.tn\"));\n\
                     app.link_c_system(b.c.system_library(\"m\"));\n\
                     app.link_c_static(helpers);\n\
                 }\n";
    let tree = c_package("pkg_c_link_order", build);
    let (ok, output) = check_tree_with(&tree, &["--emit-build-graph"]);
    assert!(ok, "the link must be accepted\n{output}");
    // §20.5 item 1: the list follows the `link_c_*` calls, not the kind.
    assert!(
        output.contains("name=app") && output.contains("links=m,ffi_helpers"),
        "the link inputs are missing or out of order\n{output}"
    );
    // The declaration order is the reverse call order.
    let reversed = "export function build(b: build.Context): void {\n\
                        let helpers = b.c.static_library(\"ffi_helpers\");\n\
                        helpers.add_source_dir(\"c\");\n\
                        let app = b.executable(\"app\", b.source(\"src/main.tn\"));\n\
                        app.link_c_static(helpers);\n\
                        app.link_c_system(b.c.system_library(\"m\"));\n\
                    }\n";
    let tree = c_package("pkg_c_link_order_rev", reversed);
    let (ok, output) = check_tree_with(&tree, &["--emit-build-graph"]);
    assert!(ok, "the link must be accepted\n{output}");
    assert!(
        output.contains("links=ffi_helpers,m"),
        "the list must follow the calls\n{output}"
    );
}

#[test]
fn a_prebuilt_static_library_is_a_static_link_input() {
    let build = "export function build(b: build.Context): void {\n\
                     let app = b.executable(\"app\", b.source(\"src/main.tn\"));\n\
                     app.link_c_static(b.c.prebuilt_static_library(\"lib/libfoo.a\"));\n\
                 }\n";
    let tree = write_tree(
        "pkg_c_prebuilt",
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            ("build.tn", build),
            ("src/main.tn", "function main(): void { print(1); }\n"),
            ("lib/libfoo.a", "!<arch>\n"),
        ],
    );
    let (ok, output) = check_tree_with(&tree, &["--emit-build-graph"]);
    assert!(ok, "a prebuilt archive is a static library\n{output}");
    assert!(
        output.contains("links=libfoo"),
        "the input is named by its file stem\n{output}"
    );
    assert!(
        output.contains("kind=prebuilt-static-library name=libfoo"),
        "the artifact keeps its own kind\n{output}"
    );
}

#[test]
fn linking_the_wrong_library_kind_is_e4438() {
    let build = "export function build(b: build.Context): void {\n\
                     let helpers = b.c.static_library(\"ffi_helpers\");\n\
                     helpers.add_source_dir(\"c\");\n\
                     let app = b.executable(\"app\", b.source(\"src/main.tn\"));\n\
                     app.link_c_shared(helpers);\n\
                 }\n";
    let tree = c_package("pkg_c_wrong_kind", build);
    let (ok, output) = check_tree_with(&tree, &[]);
    assert!(!ok, "a static library is not a shared one\n{output}");
    assert!(output.contains("E4438"), "missing E4438\n{output}");
    assert!(
        output.contains("is a static-library"),
        "the diagnostic names the kind it found\n{output}"
    );
}

#[test]
fn a_c_executable_links_a_typednative_library() {
    let build = "export function build(b: build.Context): void {\n\
                     let app = b.executable(\"app\", b.source(\"src/main.tn\"));\n\
                     let lib = b.library(\"lib\", b.source(\"src/lib.tn\"));\n\
                     let host = b.c.executable(\"host\");\n\
                     host.add_source_file(\"c/host.c\");\n\
                     host.link_typednative_library(lib);\n\
                     let _main = app;\n\
                     let _host = host;\n\
                 }\n";
    let tree = write_tree(
        "pkg_c_typednative",
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            ("build.tn", build),
            ("src/main.tn", "function main(): void { print(1); }\n"),
            (
                "src/lib.tn",
                "export function answer(): i32 { return 42; }\n",
            ),
            ("c/host.c", "int main(void) { return 0; }\n"),
        ],
    );
    let (ok, output) = check_tree_with(&tree, &["--emit-build-graph"]);
    assert!(ok, "the host must link the library\n{output}");
    assert!(
        output.contains("kind=c-executable name=host"),
        "the C host is declared\n{output}"
    );
    assert!(
        output.contains("typednative=1") && output.contains("name=lib"),
        "the host names the TypedNative target it links\n{output}"
    );
}

#[test]
fn a_c_executable_without_a_typednative_library_is_e4432() {
    let build = "export function build(b: build.Context): void {\n\
                     let app = b.executable(\"app\", b.source(\"src/main.tn\"));\n\
                     let host = b.c.executable(\"host\");\n\
                     host.add_source_file(\"c/host.c\");\n\
                     let _main = app;\n\
                     let _host = host;\n\
                 }\n";
    let tree = write_tree(
        "pkg_c_executable_alone",
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            ("build.tn", build),
            ("src/main.tn", "function main(): void { print(1); }\n"),
            ("c/host.c", "int main(void) { return 0; }\n"),
        ],
    );
    let (ok, output) = check_tree_with(&tree, &[]);
    assert!(!ok, "a C executable alone is refused\n{output}");
    assert!(output.contains("E4432"), "missing E4432\n{output}");
    assert!(
        output.contains("needs `link_typednative_library`"),
        "the message names the missing call\n{output}"
    );
}

#[test]
fn linking_the_library_after_declaring_the_c_executable_is_accepted() {
    let build = "export function build(b: build.Context): void {\n\
                     let lib = b.library(\"lib\", b.source(\"src/lib.tn\"));\n\
                     let host = b.c.executable(\"host\");\n\
                     host.add_source_file(\"c/host.c\");\n\
                     let _early = host;\n\
                     host.link_typednative_library(lib);\n\
                 }\n";
    let tree = write_tree(
        "pkg_c_executable_late_link",
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            ("build.tn", build),
            ("src/main.tn", "function main(): void { print(1); }\n"),
            (
                "src/lib.tn",
                "export function answer(): i32 { return 42; }\n",
            ),
            ("c/host.c", "int main(void) { return 0; }\n"),
        ],
    );
    let (ok, output) = check_tree_with(&tree, &["--emit-build-graph"]);
    assert!(ok, "the call may come after the declaration\n{output}");
}

#[test]
fn linking_a_typednative_library_from_a_typednative_target_is_e4432() {
    let build = "export function build(b: build.Context): void {\n\
                     let lib = b.library(\"lib\", b.source(\"src/lib.tn\"));\n\
                     let app = b.executable(\"app\", b.source(\"src/main.tn\"));\n\
                     app.link_typednative_library(lib);\n\
                 }\n";
    let tree = c_package("pkg_c_typednative_wrong_receiver", build);
    let (ok, output) = check_tree_with(&tree, &[]);
    assert!(
        !ok,
        "only a C executable links a TypedNative library\n{output}"
    );
    assert!(output.contains("E4432"), "missing E4432\n{output}");
    assert!(
        output.contains("belongs to a `b.c.executable`"),
        "the message names the receiver that takes it\n{output}"
    );
}

// ---------------------------------------------------------------------------
// Phase 44 §20.5 (increment 10): the link inputs reach the linker.
// ---------------------------------------------------------------------------

/// A static archive needs both tools; the test skips where they are absent.
fn c_toolchain_available() -> bool {
    let clang = Command::new("clang").arg("--version").output().is_ok();
    let ar = Command::new("llvm-ar").arg("--version").output().is_ok();
    if !clang || !ar {
        eprintln!("skipped: clang and llvm-ar are required");
        return false;
    }
    true
}

/// Compiles `answer.c` and archives it at the package-relative `lib/answer.a`.
///
/// The source is rewritten each time, so two calls give one path with different
/// bytes and a different answer.
fn build_c_archive(tree: &Tree, value: i32) {
    let relative = tree.join("c");
    std::fs::create_dir_all(&relative).expect("c directory");
    std::fs::write(
        relative.join("answer.c"),
        format!("int answer(void) {{ return {value}; }}\n"),
    )
    .expect("write C source");
    let object = relative.join("answer.o");
    let status = Command::new("clang")
        .current_dir(tree)
        .arg("-c")
        .arg("c/answer.c")
        .arg("-o")
        .arg(&object)
        .status()
        .expect("run clang");
    assert!(status.success(), "clang failed to compile the fixture");
    let library = tree.join("lib");
    std::fs::create_dir_all(&library).expect("lib directory");
    let status = Command::new("llvm-ar")
        .current_dir(&library)
        .arg("rcs")
        .arg("answer.a")
        .arg(&object)
        .status()
        .expect("run llvm-ar");
    assert!(status.success(), "llvm-ar failed to archive the fixture");
}

/// Runs `tn run` on the package's root module out of a private cache and
/// working directory, returning the program's stdout.
fn run_package(tree: &Tree) -> String {
    let cwd = tree.join("cwd");
    std::fs::create_dir_all(&cwd).expect("cwd");
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(&cwd)
        .env("TN_INCR_DIR", tree.join("cache"))
        .arg("run")
        .arg(tree.join("src/main.tn"))
        .output()
        .expect("launch tn");
    assert!(
        output.status.success(),
        "tn run failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// A package whose program calls a function only the linked archive defines.
fn c_link_package(name: &str, link: &str) -> Tree {
    write_tree(
        name,
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            (
                "build.tn",
                &format!(
                    "export function build(b: build.Context): void {{\n\
                         let app = b.executable(\"app\", b.source(\"src/main.tn\"));\n\
                         {link}\n\
                     }}\n"
                ),
            ),
            (
                "src/main.tn",
                "import c \"answer.h\" as lib;\n\
                 function main(): void { print(lib.answer()); }\n",
            ),
            ("answer.h", "int answer(void);\n"),
        ],
    )
}

#[test]
fn a_linked_prebuilt_library_reaches_the_linker() {
    if !c_toolchain_available() {
        return;
    }
    let tree = c_link_package(
        "pkg_c_link_prebuilt",
        "app.link_c_static(b.c.prebuilt_static_library(\"lib/answer.a\"));",
    );
    build_c_archive(&tree, 41);
    // The call only runs if the archive is on the link line.
    assert_eq!(run_package(&tree), "41");
}

#[test]
fn changing_a_linked_c_library_rebuilds_the_program() {
    if !c_toolchain_available() {
        return;
    }
    let tree = c_link_package(
        "pkg_c_link_cache",
        "app.link_c_static(b.c.prebuilt_static_library(\"lib/answer.a\"));",
    );
    build_c_archive(&tree, 41);
    assert_eq!(run_package(&tree), "41");
    // Same path, different bytes: the program must be linked again. A cache
    // that keyed only the sources would run the old binary and print 41.
    build_c_archive(&tree, 42);
    assert_eq!(run_package(&tree), "42");
}

/// Runs `tn run` and returns `(success, stdout + stderr)`.
fn run_package_output(tree: &Tree) -> (bool, String) {
    let cwd = tree.join("cwd");
    std::fs::create_dir_all(&cwd).expect("cwd");
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(&cwd)
        .env("TN_INCR_DIR", tree.join("cache"))
        .arg("run")
        .arg(tree.join("src/main.tn"))
        .output()
        .expect("launch tn");
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), combined)
}

#[test]
fn linking_an_object_set_is_e4438() {
    if !c_toolchain_available() {
        return;
    }
    // §20.1: a `link_c_*` takes a static, shared or system library. An object
    // set compiles objects and is not linked, so the surface refuses the kind
    // instead of putting objects on the link line.
    let tree = c_link_package(
        "pkg_c_link_object_set",
        "let objs = b.c.object_set(\"objs\");\n\
         objs.add_source_file(\"c/answer.c\");\n\
         app.link_c_static(objs);",
    );
    build_c_archive(&tree, 41);
    let (ok, output) = run_package_output(&tree);
    assert!(!ok, "an object set is not a link input\n{output}");
    assert!(output.contains("E4438"), "missing E4438\n{output}");
    assert!(
        output.contains("object-set"),
        "the diagnostic names the kind it found\n{output}"
    );
}

#[cfg(windows)]
#[test]
fn a_system_library_is_spelled_the_platform_way() {
    if !c_toolchain_available() {
        return;
    }
    // `kernel32` is a Windows import library: the link only succeeds if the
    // driver spells it `kernel32.lib`, not `-lkernel32`.
    let tree = c_link_package(
        "pkg_c_link_system",
        "app.link_c_static(b.c.prebuilt_static_library(\"lib/answer.a\"));\n\
         app.link_c_system(b.c.system_library(\"kernel32\"));",
    );
    build_c_archive(&tree, 41);
    assert_eq!(run_package(&tree), "41");
}

// ---------------------------------------------------------------------------
// Phase 44 §20.4 (increment 10, first half): per-file compilation + depfile.
// ---------------------------------------------------------------------------

/// A package that declares a C static library with sources and links nothing:
/// the compile step is observable on its own, without §20.4's archive half.
fn c_compile_package(name: &str, build: &str, files: &[(&str, &str)]) -> Tree {
    let mut all: Vec<(&str, &str)> = vec![
        (
            "package.tn.json",
            r#"{ "name": "app", "version": "0.1.0" }"#,
        ),
        ("build.tn", build),
        ("src/main.tn", "function main(): void { print(1); }\n"),
    ];
    all.extend_from_slice(files);
    write_tree(name, &all)
}

/// Runs `tn build` out of a private cache and returns `(success, stdout+stderr)`.
fn build_package(tree: &Tree) -> (bool, String) {
    let cwd = tree.join("cwd");
    std::fs::create_dir_all(&cwd).expect("cwd");
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(&cwd)
        .env("TN_INCR_DIR", tree.join("cache"))
        .arg("build")
        .arg(tree.join("src/main.tn"))
        .output()
        .expect("launch tn");
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), combined)
}

const DECLARED_LIBRARY: &str = "export function build(b: build.Context): void {\n\
     let helpers = b.c.static_library(\"helpers\");\n\
     helpers.add_source_tree(\"c\");\n\
 }\n";

#[test]
fn a_declared_c_library_compiles_one_object_per_source() {
    if !c_toolchain_available() {
        return;
    }
    let tree = c_compile_package(
        "pkg_c_compile_object",
        DECLARED_LIBRARY,
        &[
            ("c/helper.h", "#define ANSWER 41\n"),
            (
                "c/answer.c",
                "#include \"helper.h\"\nint answer(void) { return ANSWER; }\n",
            ),
            ("c/nested/deep.c", "int deep(void) { return 1; }\n"),
        ],
    );
    // §20.7 item 1: `tn check` executes nothing, so it compiles nothing.
    let (checked, check_output) = check_tree_with(&tree, &[]);
    assert!(checked, "`tn check` must succeed\n{check_output}");
    assert!(
        !tree.join("target/c/helpers/c/answer.c.o").is_file(),
        "`tn check` must not compile (Phase 44 §20.7 item 1)"
    );
    let (ok, output) = build_package(&tree);
    assert!(ok, "the compile step must succeed\n{output}");
    for object in ["c/answer.c.o", "c/nested/deep.c.o"] {
        let path = tree.join("target/c/helpers").join(object);
        assert!(
            path.is_file(),
            "expected the object {} (Phase 44 §20.4 item 1)\n{output}",
            path.display()
        );
    }
}

#[test]
fn a_c_syntax_error_is_e4437_naming_the_library_and_the_file() {
    if !c_toolchain_available() {
        return;
    }
    let tree = c_compile_package(
        "pkg_c_compile_error",
        DECLARED_LIBRARY,
        &[("c/broken.c", "int broken( { return 0; }\n")],
    );
    let (ok, output) = build_package(&tree);
    assert!(!ok, "a C syntax error must fail the build\n{output}");
    assert!(output.contains("E4437"), "missing E4437\n{output}");
    assert!(
        output.contains("helpers") && output.contains("broken.c"),
        "the diagnostic must name the library and the file\n{output}"
    );
    assert!(
        output.contains("broken") || output.contains("error:"),
        "the diagnostic must carry the compiler's own text\n{output}"
    );
}

#[test]
fn editing_a_private_header_recompiles_the_object() {
    if !c_toolchain_available() {
        return;
    }
    let tree = c_compile_package(
        "pkg_c_compile_depfile",
        DECLARED_LIBRARY,
        &[
            ("c/helper.h", "#define ANSWER 41\n"),
            (
                "c/answer.c",
                "#include \"helper.h\"\nint answer(void) { return ANSWER; }\n",
            ),
        ],
    );
    let (ok, output) = build_package(&tree);
    assert!(ok, "the first compile must succeed\n{output}");
    // §20.4 item 3: the depfile's headers are observed inputs, so a change to
    // one revalidates the object. A header that no longer compiles proves the
    // object was rebuilt; a cache that ignored the header would skip it.
    std::fs::write(tree.join("c/helper.h"), "#error header changed\n").expect("rewrite header");
    let (ok, output) = build_package(&tree);
    assert!(!ok, "the changed header must reach the compiler\n{output}");
    assert!(output.contains("E4437"), "missing E4437\n{output}");
}

/// A package whose program calls a function its own declared C library defines.
fn c_declared_link_package(name: &str, answer: i32) -> Tree {
    write_tree(
        name,
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            (
                "build.tn",
                "export function build(b: build.Context): void {\n\
                     let helpers = b.c.static_library(\"helpers\");\n\
                     helpers.add_source_tree(\"c\");\n\
                     let app = b.executable(\"app\", b.source(\"src/main.tn\"));\n\
                     app.link_c_static(helpers);\n\
                 }\n",
            ),
            (
                "src/main.tn",
                "import c \"answer.h\" as lib;\n\
                 function main(): void { print(lib.answer()); }\n",
            ),
            ("answer.h", "int answer(void);\n"),
            (
                "c/answer.c",
                &format!("int answer(void) {{ return {answer}; }}\n"),
            ),
        ],
    )
}

#[test]
fn a_declared_static_library_is_archived_and_links() {
    if !c_toolchain_available() {
        return;
    }
    let tree = c_declared_link_package("pkg_c_declared_link", 41);
    assert_eq!(run_package(&tree), "41");
    // §20.4 item 2: the archive is one artifact over the objects.
    let archive = tree.join("target/c/helpers/libhelpers.a");
    assert!(
        archive.is_file(),
        "expected the archive {} (§20.4 item 2)",
        archive.display()
    );
}

#[test]
fn editing_one_c_source_rebuilds_the_archive() {
    if !c_toolchain_available() {
        return;
    }
    let tree = c_declared_link_package("pkg_c_declared_link_edit", 41);
    assert_eq!(run_package(&tree), "41");
    // A second build with nothing changed settles the archive's cache entry: on
    // the first build the object it archives does not exist yet, so the entry is
    // recorded under the object's "not produced yet" identity.
    assert_eq!(run_package(&tree), "41");
    // §20.4 item 6: one `.c` recompiles that object and re-runs the archive; the
    // program links the new one. This is the case that exposed a stale archive:
    // the settled entry was keyed by the *previous* object, so the archive hit it
    // and the old object's code ran.
    std::fs::write(tree.join("c/answer.c"), "int answer(void) { return 42; }\n")
        .expect("rewrite the source");
    assert_eq!(run_package(&tree), "42");
}

/// Creates a **directory** link from `link` to `target`, returning whether the
/// host allowed it. On Windows a junction (`mklink /J`) needs no privilege, while
/// a symbolic link does; elsewhere a symlink is the ordinary form.
fn link_directory(target: &Path, link: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        // A directory *junction* needs no privilege (a symbolic link does), so
        // the test can exercise the rule on an ordinary Windows account.
        // PowerShell builds it here because `cmd /C mklink` re-parses its own
        // command line and mangles a quoted path.
        let script = format!(
            "New-Item -ItemType Junction -Path '{}' -Target '{}' | Out-Null",
            link.display(),
            target.display()
        );
        let output = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .map_err(|error| format!("cannot run powershell: {error}"))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
        }
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).map_err(|error| error.to_string())
    }
}

#[test]
fn a_link_outside_the_package_is_e4414() {
    let tree = c_compile_package(
        "pkg_c_link_escape",
        DECLARED_LIBRARY,
        &[("c/real.c", "int real(void) { return 1; }\n")],
    );
    // A directory outside the package, reached from inside it by a link.
    let outside = tree.parent().expect("parent").join("c_link_escape_outside");
    std::fs::create_dir_all(&outside).expect("outside directory");
    std::fs::write(outside.join("secret.c"), "int secret(void) { return 0; }\n")
        .expect("outside source");
    if let Err(reason) = link_directory(&outside, &tree.join("c/escape")) {
        eprintln!("skipped: this host does not allow creating a directory link: {reason}");
        let _ = std::fs::remove_dir_all(&outside);
        return;
    }
    // `add_source_tree` walks the link and would compile the outside file.
    let (ok, output) = build_package(&tree);
    let _ = std::fs::remove_dir_all(&outside);
    assert!(!ok, "a link out of the package must be refused\n{output}");
    assert!(output.contains("E4414"), "missing E4414\n{output}");
    assert!(
        output.contains("secret.c") || output.contains("escape"),
        "the diagnostic names what was reached\n{output}"
    );
}

#[test]
fn a_declared_shared_library_is_built_and_linked() {
    if !c_toolchain_available() {
        return;
    }
    // §20.4 item 2: a shared library is one link action over the objects. The
    // program links against it; this pins the build and the link input (the
    // import library on Windows), not the run, because the DLL is not copied
    // beside the executable.
    let tree = write_tree(
        "pkg_c_shared_link",
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            (
                "build.tn",
                "export function build(b: build.Context): void {\n\
                     let helpers = b.c.shared_library(\"helpers\");\n\
                     helpers.add_source_tree(\"c\");\n\
                     let app = b.executable(\"app\", b.source(\"src/main.tn\"));\n\
                     app.link_c_shared(helpers);\n\
                 }\n",
            ),
            (
                "src/main.tn",
                "import c \"answer.h\" as lib;\n\
                 function main(): void { print(lib.answer()); }\n",
            ),
            ("answer.h", "int answer(void);\n"),
            (
                "c/answer.c",
                // A Windows DLL exports only what it marks; without this the
                // import library has no `answer` to link against.
                if cfg!(windows) {
                    "__declspec(dllexport) int answer(void) { return 41; }\n"
                } else {
                    "int answer(void) { return 41; }\n"
                },
            ),
        ],
    );
    let (ok, output) = build_package(&tree);
    assert!(ok, "the shared library must build and link\n{output}");
    let artifact = if cfg!(windows) {
        tree.join("target/c/helpers/helpers.dll")
    } else {
        tree.join("target/c/helpers/libhelpers.so")
    };
    assert!(
        artifact.is_file(),
        "expected the shared library {} (§20.4 item 2)",
        artifact.display()
    );
}

/// Creates a symbolic link to a file, or reports that the host refused.
#[cfg(unix)]
fn symlink_file(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn symlink_file(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_file(target, link)
}

#[test]
fn a_symbolic_link_outside_the_package_is_e4414() {
    let tree = c_compile_package(
        "pkg_c_symlink_escape",
        DECLARED_LIBRARY,
        &[("c/real.c", "int real(void) { return 1; }\n")],
    );
    // The test executable is a real file outside the package: a symbolic link to
    // it is exactly the read §20.2 item 4 forbids.
    let outside = std::env::current_exe().expect("the running test executable");
    let link = tree.join("c/escape.c");
    if symlink_file(&outside, &link).is_err() {
        eprintln!(
            "skipped: this host does not allow creating a symbolic link (on Windows it needs a \
             privilege or developer mode), so the check cannot be exercised here"
        );
        return;
    }
    let (ok, output) = build_package(&tree);
    assert!(!ok, "a link out of the package must be refused\n{output}");
    assert!(output.contains("E4414"), "missing E4414\n{output}");
    assert!(
        output.contains("escape.c"),
        "the diagnostic names the declared path\n{output}"
    );
}

// ---------------------------------------------------------------------------
// Phase 44 §20.5 item 4: a C host links a TypedNative library target.
// ---------------------------------------------------------------------------

fn typednative_library_source(answer: i32) -> String {
    format!(
        "@abi(\"demo.logic\", major = 1)\n\
         extern(public) function answer(): i32 {{ return {answer}; }}\n"
    )
}

/// A package whose C host calls the `answer` of its own TypedNative library.
fn c_host_package(name: &str, answer: i32) -> Tree {
    write_tree(
        name,
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            (
                "build.tn",
                "export function build(b: build.Context): void {\n\
                     let lib = b.library(\"lib\", b.source(\"src/lib.tn\"));\n\
                     let host = b.c.executable(\"host\");\n\
                     host.add_source_file(\"c/host.c\");\n\
                     host.link_typednative_library(lib);\n\
                 }\n",
            ),
            ("src/lib.tn", &typednative_library_source(answer)),
            (
                "c/host.c",
                "#include <stdio.h>\n\
                 extern int answer(void) __asm__(\"tn_public.demo.logic.1.answer\");\n\
                 int main(void) { printf(\"%d\", answer()); return 0; }\n",
            ),
        ],
    )
}

/// The C host's executable, beside the objects of its declaration.
fn host_executable(tree: &Tree) -> std::path::PathBuf {
    let name = if cfg!(windows) { "host.exe" } else { "host" };
    tree.join("target/c/host").join(name)
}

/// Runs a build of an explicit root module, from the package that owns it.
fn build_root(package: &Path, root: &str) -> (bool, String) {
    build_root_with(package, root, &[])
}

/// The same, with extra CLI flags before the root module.
fn build_root_with(package: &Path, root: &str, flags: &[&str]) -> (bool, String) {
    let cwd = package.join("cwd");
    std::fs::create_dir_all(&cwd).expect("cwd");
    let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
    command
        .current_dir(&cwd)
        .env("TN_INCR_DIR", package.join("cache"))
        .arg("build");
    for flag in flags {
        command.arg(flag);
    }
    let output = command.arg(package.join(root)).output().expect("launch tn");
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), combined)
}

fn run_host(exe: &Path) -> String {
    let output = Command::new(exe).output().expect("run the C host");
    assert!(
        output.status.success(),
        "the C host failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

#[test]
fn a_c_host_calls_the_typednative_library_it_links() {
    if !c_toolchain_available() {
        return;
    }
    let tree = c_host_package("pkg_c_host", 41);
    // §20.7 item 1: `tn check` executes nothing, so neither the nested shared
    // build nor the host's link runs under it.
    let cwd = tree.join("cwd");
    std::fs::create_dir_all(&cwd).expect("cwd");
    let checked = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(&cwd)
        .env("TN_INCR_DIR", tree.join("cache"))
        .arg("check")
        .arg(tree.join("src/lib.tn"))
        .output()
        .expect("launch tn");
    assert!(
        checked.status.success(),
        "`tn check` must succeed: {}\n{}",
        String::from_utf8_lossy(&checked.stdout),
        String::from_utf8_lossy(&checked.stderr)
    );
    assert!(
        !tree.join("target/c/tn-lib").exists() && !host_executable(&tree).exists(),
        "`tn check` must not build the library or the host"
    );
    let (ok, output) = build_root(&tree, "src/lib.tn");
    assert!(ok, "the host must build\n{output}");
    let host = host_executable(&tree);
    assert!(
        host.is_file(),
        "expected the C host {} (§20.5 item 4)\n{output}",
        host.display()
    );
    assert_eq!(run_host(&host), "41");
}

#[test]
fn changing_the_library_body_reaches_the_c_host() {
    if !c_toolchain_available() {
        return;
    }
    let tree = c_host_package("pkg_c_host_relink", 41);
    let (ok, output) = build_root(&tree, "src/lib.tn");
    assert!(ok, "the host must build\n{output}");
    let host = host_executable(&tree);
    assert_eq!(run_host(&host), "41");
    // Only the library's body changes. Measured: on this host the rebuilt
    // library is enough - the executable loads the new DLL by name - so this
    // test proves the library is rebuilt from the changed source, and the
    // action-graph test below proves the import library is what the host's key
    // covers (a changed symbol set relinks it).
    std::fs::write(tree.join("src/lib.tn"), typednative_library_source(42))
        .expect("rewrite the library");
    let (ok, output) = build_root(&tree, "src/lib.tn");
    assert!(ok, "the rebuild must succeed\n{output}");
    assert_eq!(
        run_host(&host),
        "42",
        "the host still runs the old library\n{output}"
    );
}

#[test]
fn a_host_library_target_that_is_not_a_module_is_e4432() {
    if !c_toolchain_available() {
        return;
    }
    // `b.source` is a lexical path, so a directory reaches the target: it has no
    // single module to build as a shared library.
    let tree = write_tree(
        "pkg_c_host_bad_root",
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            (
                "build.tn",
                "export function build(b: build.Context): void {\n\
                     let lib = b.library(\"lib\", b.source(\"src\"));\n\
                     let host = b.c.executable(\"host\");\n\
                     host.add_source_file(\"c/host.c\");\n\
                     host.link_typednative_library(lib);\n\
                 }\n",
            ),
            ("src/lib.tn", &typednative_library_source(41)),
            ("c/host.c", "int main(void) { return 0; }\n"),
        ],
    );
    let (ok, output) = build_root(&tree, "src/lib.tn");
    assert!(!ok, "a directory root cannot be shared\n{output}");
    assert!(output.contains("E4432"), "missing E4432\n{output}");
    assert!(
        output.contains("lib"),
        "the diagnostic names the target\n{output}"
    );
}

/// The library source of the export-set test: `answer` plus an optional
/// `second`, whose visibility the test changes.
fn two_function_library(answer: i32, second_public: bool) -> String {
    let second = if second_public {
        "@abi(\"demo.logic\", major = 1)\nextern(public) function second(): i32 { return 7; }\n"
    } else {
        // Still defined, no longer exported: a change to the export set with no
        // change to the host's own source.
        "function second(): i32 { return 7; }\n"
    };
    format!(
        "@abi(\"demo.logic\", major = 1)\n\
         extern(public) function answer(): i32 {{ return {answer}; }}\n\
         {second}"
    )
}

fn two_function_host_package(name: &str, answer: i32, second_public: bool) -> Tree {
    write_tree(
        name,
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            (
                "build.tn",
                "export function build(b: build.Context): void {\n\
                     let lib = b.library(\"lib\", b.source(\"src/lib.tn\"));\n\
                     let host = b.c.executable(\"host\");\n\
                     host.add_source_file(\"c/host.c\");\n\
                     host.link_typednative_library(lib);\n\
                 }\n",
            ),
            ("src/lib.tn", &two_function_library(answer, second_public)),
            (
                "c/host.c",
                "#include <stdio.h>\n\
                 extern int answer(void) __asm__(\"tn_public.demo.logic.1.answer\");\n\
                 extern int second(void) __asm__(\"tn_public.demo.logic.1.second\");\n\
                 int main(void) { printf(\"%d %d\", answer(), second()); return 0; }\n",
            ),
        ],
    )
}

#[test]
fn a_changed_export_set_relinks_the_c_host() {
    if !c_toolchain_available() {
        return;
    }
    let tree = two_function_host_package("pkg_c_host_export_set", 41, true);
    let (ok, output) = build_root(&tree, "src/lib.tn");
    assert!(ok, "the host must build\n{output}");
    let host = host_executable(&tree);
    assert_eq!(run_host(&host), "41 7");

    // The library stops exporting `second`, and changes `answer`'s body. The
    // host's own source is untouched, so only the import library's bytes differ:
    // the host must link again, and that link must fail on the missing symbol
    // rather than silently keeping the old executable.
    std::fs::write(tree.join("src/lib.tn"), two_function_library(42, false))
        .expect("rewrite the library");
    let (ok, output) = build_root(&tree, "src/lib.tn");
    assert!(
        !ok,
        "a shrunken export set must fail the host's link\n{output}"
    );
    assert!(
        output.contains("E4437"),
        "the host's link failure is E4437\n{output}"
    );
    assert!(
        output.contains("second"),
        "the diagnostic names the missing symbol\n{output}"
    );

    // Restoring it links again, and the new body is the one that runs.
    std::fs::write(tree.join("src/lib.tn"), two_function_library(42, true))
        .expect("restore the library");
    let (ok, output) = build_root(&tree, "src/lib.tn");
    assert!(ok, "the restored export set must build\n{output}");
    assert_eq!(run_host(&host), "42 7");
}

// ---------------------------------------------------------------------------
// Phase 44 §21: tests declared in `build.tn` (increment 11).
// ---------------------------------------------------------------------------

/// A package that declares a test suite over `tests/`, which holds two real
/// tests, a helper without a directive header, a non-`.tn` file and a nested
/// directory (a package of its own, §21 item 2).
fn suite_package(name: &str, build: &str) -> Tree {
    write_tree(
        name,
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            ("build.tn", build),
            ("src/main.tn", "function main(): void { print(1); }\n"),
            ("tests/a.tn", "//@ run-pass\nfunction main(): void { print(1); }\n"),
            (
                "tests/b.tn",
                "//@ compile-fail\nfunction main(): void { undefined(); }\n",
            ),
            (
                "tests/helper.tn",
                "// a helper module the members import\nexport function helper(): i32 { return 1; }\n",
            ),
            ("tests/notes.txt", "not a test\n"),
            ("tests/sub/c.tn", "//@ run-pass\nfunction main(): void { print(3); }\n"),
        ],
    )
}

/// The `members=` value of a `target` line of `--emit-build-graph`.
fn members_of(line: &str) -> &str {
    line.split_once(" members=")
        .map(|(_, members)| members)
        .unwrap_or_else(|| panic!("no members on\n{line}"))
}

const SUITE_BUILD: &str = "export function build(b: build.Context): void {\n\
     let suite = b.test_suite(\"unit\", b.source(\"tests\"));\n\
 }\n";

#[test]
fn a_suite_expands_the_members_with_a_directive_header() {
    let tree = suite_package("pkg_suite_members", SUITE_BUILD);
    let (ok, output) = check_tree_with(&tree, &["--emit-build-graph"]);
    assert!(ok, "the package must check\n{output}");
    let line = output
        .lines()
        .find(|line| line.starts_with("target ") && line.contains("kind=test"))
        .unwrap_or_else(|| panic!("no test target in\n{output}"));
    // §21 item 1: every `.tn` of the directory that begins with a Phase 00 §5.4
    // directive header, in the §20.2 item 3 order. `helper.tn` has no header and
    // `sub/` is a package of its own (§21 item 2), so neither is a member.
    // The list is compared whole: a substring test would accept a longer list.
    assert_eq!(
        members_of(line),
        "tests/a.tn,tests/b.tn",
        "wrong member list\n{line}"
    );
}

#[test]
fn b_test_declares_one_member() {
    let tree = suite_package(
        "pkg_one_test",
        "export function build(b: build.Context): void {\n\
             let one = b.test(\"one\", b.source(\"tests/a.tn\"));\n\
         }\n",
    );
    let (ok, output) = check_tree_with(&tree, &["--emit-build-graph"]);
    assert!(ok, "the package must check\n{output}");
    let line = output
        .lines()
        .find(|line| line.starts_with("target ") && line.contains("kind=test"))
        .unwrap_or_else(|| panic!("no test target in\n{output}"));
    assert!(
        line.contains("name=one"),
        "`b.test` names the target\n{line}"
    );
    assert_eq!(
        members_of(line),
        "tests/a.tn",
        "`b.test` names its single member\n{line}"
    );
}

#[test]
fn a_missing_suite_directory_is_e4435() {
    let tree = suite_package(
        "pkg_suite_missing",
        "export function build(b: build.Context): void {\n\
             let suite = b.test_suite(\"unit\", b.source(\"nope\"));\n\
         }\n",
    );
    let (ok, output) = check_tree_with(&tree, &["--emit-build-graph"]);
    assert!(!ok, "a missing suite directory is refused\n{output}");
    assert!(output.contains("E4435"), "missing E4435\n{output}");
    assert!(
        output.contains("nope"),
        "the diagnostic names the directory\n{output}"
    );
}

#[test]
fn a_file_given_to_a_suite_is_e4436() {
    let tree = suite_package(
        "pkg_suite_wrong_kind",
        "export function build(b: build.Context): void {\n\
             let suite = b.test_suite(\"unit\", b.source(\"tests/a.tn\"));\n\
         }\n",
    );
    let (ok, output) = check_tree_with(&tree, &["--emit-build-graph"]);
    assert!(
        !ok,
        "a file where a suite directory was declared is refused\n{output}"
    );
    assert!(output.contains("E4436"), "missing E4436\n{output}");
}

#[test]
fn a_directory_given_to_b_test_is_e4436() {
    let tree = suite_package(
        "pkg_test_wrong_kind",
        "export function build(b: build.Context): void {\n\
             let one = b.test(\"one\", b.source(\"tests\"));\n\
         }\n",
    );
    let (ok, output) = check_tree_with(&tree, &["--emit-build-graph"]);
    assert!(
        !ok,
        "a directory where one test was declared is refused\n{output}"
    );
    assert!(output.contains("E4436"), "missing E4436\n{output}");
}

// ---------------------------------------------------------------------------
// Phase 44 §20.6 / design §6.5: a fact compared with a string the compiler does
// not recognize is W4436 - a warning, so the build still succeeds.
// ---------------------------------------------------------------------------

/// A `build.tn` whose `if` compares `target.<fact>` with `value`.
fn fact_comparison_build(fact: &str, op: &str, value: &str) -> String {
    fact_comparison_build_literal(fact, op, &format!("\"{value}\""))
}

/// The same with the literal written verbatim, for the integer fact.
fn fact_comparison_build_literal(fact: &str, op: &str, literal: &str) -> String {
    format!(
        "export function build(b: build.Context): void {{\n\
             if (target.{fact} {op} {literal}) {{\n\
                 let win = b.executable(\"win\", b.source(\"src/win.tn\"));\n\
             }} else {{\n\
                 let posix = b.executable(\"posix\", b.source(\"src/posix.tn\"));\n\
             }}\n\
         }}\n"
    )
}

fn check_facts_package(name: &str, build: &str, triple: &str) -> (bool, String) {
    let tree = facts_package(name, build);
    let flags = ["--emit-build-graph", "--target-triple", triple];
    run_with("check", &tree.join("src/main.tn"), &flags)
}

const LINUX: &str = "x86_64-unknown-linux-gnu";

#[test]
fn an_unknown_os_string_warns_w4436() {
    let (ok, output) = check_facts_package(
        "pkg_w4436_os",
        &fact_comparison_build("os", "==", "windwos"),
        LINUX,
    );
    assert!(ok, "a warning must not fail the build\n{output}");
    assert!(output.contains("W4436"), "missing W4436\n{output}");
    assert!(
        output.contains("windwos"),
        "the diagnostic names the string\n{output}"
    );
    assert!(
        output.contains("windows"),
        "the note lists the recognized values\n{output}"
    );
}

#[test]
fn the_configured_targets_own_value_is_not_unknown() {
    let (ok, output) = check_facts_package(
        "pkg_w4436_own",
        &fact_comparison_build("os", "==", "haiku"),
        "x86_64-unknown-haiku",
    );
    assert!(ok, "{output}");
    assert!(
        !output.contains("W4436"),
        "the configured target's own value is recognized\n{output}"
    );
}

#[test]
fn another_targets_value_is_unknown_one() {
    let (ok, output) = check_facts_package(
        "pkg_w4436_other",
        &fact_comparison_build("os", "==", "haiku"),
        LINUX,
    );
    assert!(ok, "{output}");
    assert!(
        output.contains("W4436"),
        "`haiku` is not a known OS and not this target's\n{output}"
    );
}

#[test]
fn the_closed_facts_accept_only_their_own_values() {
    // `pointer_bits` is an integer fact in the IR (`target.pointer_bits ==
    // "64"` is the ordinary kind-mismatch error), so its literal is an integer.
    for (name, fact, literal, warns) in [
        ("bits_ok", "pointer_bits", "64", false),
        ("bits_bad", "pointer_bits", "65", true),
        ("endian_ok", "endian", "\"little\"", false),
        ("endian_bad", "endian", "\"middle\"", true),
    ] {
        let tree_name = format!("pkg_w4436_{name}");
        let (ok, output) = check_facts_package(
            &tree_name,
            &fact_comparison_build_literal(fact, "==", literal),
            LINUX,
        );
        assert!(ok, "a warning must not fail the build\n{output}");
        assert_eq!(
            output.contains("W4436"),
            warns,
            "`target.{fact} == {literal}` warned={warns}\n{output}"
        );
    }
}

#[test]
fn not_equal_warns_like_equal() {
    let (ok, output) = check_facts_package(
        "pkg_w4436_ne",
        &fact_comparison_build("os", "!=", "windwos"),
        LINUX,
    );
    assert!(ok, "{output}");
    assert!(
        output.contains("W4436"),
        "`!=` is the same mistake as `==`\n{output}"
    );
}

#[test]
fn an_unselected_arm_is_checked_for_the_warning() {
    // The typo sits in the arm Windows would take, and the run targets Linux:
    // the arm is validated without effect (§20.6), and that is exactly where a
    // typo hides.
    let build = "export function build(b: build.Context): void {\n\
                     if (target.os == \"windows\") {\n\
                         if (target.os == \"windwos\") {\n\
                             let a = b.executable(\"a\", b.source(\"src/win.tn\"));\n\
                         }\n\
                     } else {\n\
                         let posix = b.executable(\"posix\", b.source(\"src/posix.tn\"));\n\
                     }\n\
                 }\n";
    let (ok, output) = check_facts_package("pkg_w4436_dry", build, LINUX);
    assert!(
        ok,
        "a warning in a discarded arm must not fail the build\n{output}"
    );
    assert!(
        output.contains("W4436") && output.contains("windwos"),
        "the unselected arm is validated, warning included\n{output}"
    );
}

/// Phase 44 rev 24: a `b.c.executable` declares the C libraries it links, in
/// call order, after its TypedNative import library.
#[test]
fn a_c_host_links_the_c_library_it_declares() {
    if !c_toolchain_available() {
        return;
    }
    let build = "export function build(b: build.Context): void {\n\
                     let helpers = b.c.static_library(\"helpers\");\n\
                     helpers.add_source_dir(\"c/helpers\");\n\
                     let lib = b.library(\"lib\", b.source(\"src/lib.tn\"));\n\
                     let host = b.c.executable(\"host\");\n\
                     host.add_source_file(\"c/host.c\");\n\
                     host.link_c_static(helpers);\n\
                     host.link_typednative_library(lib);\n\
                 }\n";
    let tree = write_tree(
        "pkg_c_host_link_inputs",
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            ("build.tn", build),
            (
                "src/lib.tn",
                "\n@abi(\"app.logic\", major = 1)\n\
                 extern(public) function answer(): i64 { return 41; }\n",
            ),
            (
                "c/helpers/helper.c",
                "int helper_value(void) { return 7; }\n",
            ),
            (
                "c/host.c",
                "#include <stdio.h>\n\
                 extern int helper_value(void);\n\
                 extern long long answer(void) __asm__(\"tn_public.app.logic.1.answer\");\n\
                 int main(void) { printf(\"%d %lld\", helper_value(), answer()); return 0; }\n",
            ),
        ],
    );
    let (ok, output) = build_root(&tree, "src/lib.tn");
    assert!(ok, "{output}");
    assert_eq!(
        run_host(&host_executable(&tree)),
        "7 41",
        "the host calls both the declared archive and the TypedNative library"
    );
}

#[test]
fn linking_a_wrong_kind_into_a_c_host_is_e4438() {
    let build = "export function build(b: build.Context): void {\n\
                     let shared = b.c.shared_library(\"shared\");\n\
                     shared.add_source_file(\"c/helper.c\");\n\
                     let lib = b.library(\"lib\", b.source(\"src/lib.tn\"));\n\
                     let host = b.c.executable(\"host\");\n\
                     host.add_source_file(\"c/host.c\");\n\
                     host.link_c_static(shared);\n\
                     host.link_typednative_library(lib);\n\
                 }\n";
    let tree = write_tree(
        "pkg_c_host_wrong_kind",
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            ("build.tn", build),
            (
                "src/lib.tn",
                "\n@abi(\"app.logic\", major = 1)\n\
                 extern(public) function answer(): i64 { return 41; }\n",
            ),
            ("c/helper.c", "int helper_value(void) { return 7; }\n"),
            ("src/main.tn", "function main(): void { print(1); }\n"),
            ("c/host.c", "int main(void) { return 0; }\n"),
        ],
    );
    let (ok, output) = check_tree_with(&tree, &[]);
    assert!(!ok, "the wrong kind is refused\n{output}");
    assert!(output.contains("E4438"), "missing E4438\n{output}");
    assert!(
        output.contains("shared") && output.contains("static"),
        "the message names the found and the expected kinds\n{output}"
    );
}

// ---------------------------------------------------------------------------
// G44-11: the nested build is launched only when what it reads changed.
// ---------------------------------------------------------------------------

/// How many times the record beside the library says it was rebuilt. The record
/// is written only by the step that launches the child, so this is the observable
/// the acceptance tests assert on (not the clock).
fn observed_record(package: &Path) -> std::path::PathBuf {
    let name = if cfg!(windows) { "lib.dll" } else { "lib.so" };
    package
        .join("target/c/tn-lib")
        .join(format!("{name}.observed"))
}

fn nested_runs(package: &Path) -> u64 {
    let record = observed_record(package);
    let text = std::fs::read_to_string(&record)
        .unwrap_or_else(|error| panic!("no record at {}: {error}", record.display()));
    text.lines()
        .find_map(|line| line.strip_prefix("runs "))
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or_else(|| panic!("no `runs` in\n{text}"))
}

/// A package whose TypedNative library reads a C header, so editing the header is
/// an edit of something the nested build read.
fn c_import_library_package(name: &str, value: i32) -> Tree {
    write_tree(
        name,
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            (
                "build.tn",
                "export function build(b: build.Context): void {\n\
                     let lib = b.library(\"lib\", b.source(\"src/lib.tn\"));\n\
                     let host = b.c.executable(\"host\");\n\
                     host.add_source_file(\"c/host.c\");\n\
                     host.link_typednative_library(lib);\n\
                 }\n",
            ),
            (
                "src/lib.tn",
                "import c \"c/answer.h\" as c;\n\n\
                 @abi(\"app.logic\", major = 1)\n\
                 extern(public) function answer(): i64 { return c.ANSWER; }\n",
            ),
            (
                "c/answer.h",
                &format!("#pragma once\n#define ANSWER {value}\n"),
            ),
            (
                "c/host.c",
                "#include <stdio.h>\n\
                 extern long long answer(void) __asm__(\"tn_public.app.logic.1.answer\");\n\
                 int main(void) { printf(\"%lld\", answer()); return 0; }\n",
            ),
        ],
    )
}

#[test]
fn a_second_build_does_not_launch_the_nested_build() {
    if !c_toolchain_available() {
        return;
    }
    let tree = c_host_package("pkg_observe_hit", 41);
    let (ok, output) = build_root(&tree, "src/lib.tn");
    assert!(ok, "{output}");
    assert_eq!(nested_runs(&tree), 1, "the first build launches the child");
    let (ok, output) = build_root(&tree, "src/lib.tn");
    assert!(ok, "{output}");
    assert_eq!(
        nested_runs(&tree),
        1,
        "nothing changed, so the child must not be launched again\n{output}"
    );
}

#[test]
fn editing_the_library_source_rebuilds_the_nested_build() {
    if !c_toolchain_available() {
        return;
    }
    let tree = c_host_package("pkg_observe_source", 41);
    let (ok, output) = build_root(&tree, "src/lib.tn");
    assert!(ok, "{output}");
    std::fs::write(tree.join("src/lib.tn"), typednative_library_source(42)).expect("edit");
    let (ok, output) = build_root(&tree, "src/lib.tn");
    assert!(ok, "{output}");
    assert_eq!(nested_runs(&tree), 2, "a changed module rebuilds\n{output}");
    assert_eq!(run_host(&host_executable(&tree)), "42");
}

#[test]
fn editing_an_imported_header_rebuilds_the_nested_build() {
    if !c_toolchain_available() {
        return;
    }
    let tree = c_import_library_package("pkg_observe_header", 41);
    let (ok, output) = build_root(&tree, "src/lib.tn");
    assert!(ok, "{output}");
    assert_eq!(nested_runs(&tree), 1, "{output}");
    std::fs::write(tree.join("c/answer.h"), "#pragma once\n#define ANSWER 42\n").expect("edit");
    let (ok, output) = build_root(&tree, "src/lib.tn");
    assert!(ok, "{output}");
    assert_eq!(
        nested_runs(&tree),
        2,
        "a changed header of `import c` rebuilds\n{output}"
    );
}

#[test]
fn adding_a_file_rebuilds_the_nested_build() {
    if !c_toolchain_available() {
        return;
    }
    let tree = c_host_package("pkg_observe_new_file", 41);
    let (ok, output) = build_root(&tree, "src/lib.tn");
    assert!(ok, "{output}");
    // Nothing imports it: the *name* set is what catches a module nobody lists.
    std::fs::write(
        tree.join("src/extra.tn"),
        "export function extra(): i32 { return 1; }\n",
    )
    .expect("new file");
    let (ok, output) = build_root(&tree, "src/lib.tn");
    assert!(ok, "{output}");
    assert_eq!(nested_runs(&tree), 2, "a new file rebuilds\n{output}");
}

#[test]
fn changing_the_semantics_flags_rebuilds_the_nested_build() {
    if !c_toolchain_available() {
        return;
    }
    let tree = c_host_package("pkg_observe_flags", 41);
    let (ok, output) = build_root(&tree, "src/lib.tn");
    assert!(ok, "{output}");
    let (ok, output) = build_root_with(&tree, "src/lib.tn", &["-O2"]);
    assert!(ok, "{output}");
    assert_eq!(nested_runs(&tree), 2, "a different `-O` rebuilds\n{output}");
}

#[test]
fn a_tampered_library_rebuilds_the_nested_build() {
    if !c_toolchain_available() {
        return;
    }
    let tree = c_host_package("pkg_observe_tamper", 41);
    let (ok, output) = build_root(&tree, "src/lib.tn");
    assert!(ok, "{output}");
    let name = if cfg!(windows) { "lib.dll" } else { "lib.so" };
    let library = tree.join("target/c/tn-lib").join(name);
    std::fs::write(&library, b"not a library").expect("tamper");
    let (ok, output) = build_root(&tree, "src/lib.tn");
    assert!(ok, "{output}");
    assert_eq!(
        nested_runs(&tree),
        2,
        "the artifact on disk must hash to the record\n{output}"
    );
}

/// A package whose library imports a C header that lives **outside** the package
/// (an include root passed with `--c-include`).
fn external_include_package(name: &str, external: &Path) -> Tree {
    std::fs::create_dir_all(external).expect("external root");
    std::fs::write(
        external.join("outside.h"),
        "#pragma once\n#define OUTSIDE 41\n",
    )
    .expect("external header");
    write_tree(
        name,
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            (
                "build.tn",
                "export function build(b: build.Context): void {\n\
                     let lib = b.library(\"lib\", b.source(\"src/lib.tn\"));\n\
                     let host = b.c.executable(\"host\");\n\
                     host.add_source_file(\"c/host.c\");\n\
                     host.link_typednative_library(lib);\n\
                 }\n",
            ),
            (
                "src/lib.tn",
                "import c \"outside.h\" as c;\n\n\
                 @abi(\"app.logic\", major = 1)\n\
                 extern(public) function answer(): i64 { return c.OUTSIDE; }\n",
            ),
            (
                "c/host.c",
                "#include <stdio.h>\n\
                 extern long long answer(void) __asm__(\"tn_public.app.logic.1.answer\");\n\
                 int main(void) { printf(\"%lld\", answer()); return 0; }\n",
            ),
        ],
    )
}

#[test]
fn an_include_root_outside_the_package_refuses_reuse() {
    if !c_toolchain_available() {
        return;
    }
    let external = Tree::new("pkg_observe_external_include");
    let header_dir = external.join("include");
    let tree = external_include_package("pkg_observe_external", &header_dir);
    let include = header_dir.display().to_string();
    let flags = ["--c-include", include.as_str()];
    let (ok, output) = build_root_with(&tree, "src/lib.tn", &flags);
    assert!(ok, "{output}");
    assert_eq!(nested_runs(&tree), 1, "{output}");
    // Nothing changed, and the header is outside every package root: the
    // observation cannot see it, so the child runs again (G44-11's recorded
    // limit) instead of reusing a library that may be stale.
    let (ok, output) = build_root_with(&tree, "src/lib.tn", &flags);
    assert!(ok, "{output}");
    assert_eq!(
        nested_runs(&tree),
        2,
        "an external include root must refuse reuse\n{output}"
    );
}

/// The header the package reaches with a **relative** `#include` that escapes
/// the package root. `import c` refuses it with **E4209** (49C's capability
/// check) before anything is built, so G44-11's observation is never consulted
/// and there is no blind reuse to pin: the fixture records the refusal instead,
/// and it is the acceptance test should the rule ever regress.
#[test]
fn a_relative_include_that_escapes_the_package_is_e4209() {
    if !c_toolchain_available() {
        return;
    }
    let container = Tree::new("pkg_observe_relative");
    std::fs::write(
        container.join("outside.h"),
        "#pragma once\n#define OUTSIDE 41\n",
    )
    .expect("outside header");
    let package = container.join("app");
    write_tree_at(
        &package,
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            (
                "build.tn",
                "export function build(b: build.Context): void {\n\
                     let lib = b.library(\"lib\", b.source(\"src/lib.tn\"));\n\
                     let host = b.c.executable(\"host\");\n\
                     host.add_source_file(\"c/host.c\");\n\
                     host.link_typednative_library(lib);\n\
                 }\n",
            ),
            (
                "src/lib.tn",
                "import c \"c/answer.h\" as c;\n\n\
                 @abi(\"app.logic\", major = 1)\n\
                 extern(public) function answer(): i64 { return c.OUTSIDE; }\n",
            ),
            ("c/answer.h", "#pragma once\n#include \"../../outside.h\"\n"),
            (
                "c/host.c",
                "#include <stdio.h>\n\
                 extern long long answer(void) __asm__(\"tn_public.app.logic.1.answer\");\n\
                 int main(void) { printf(\"%lld\", answer()); return 0; }\n",
            ),
        ],
    );
    let (ok, output) = build_root(&package, "src/lib.tn");
    assert!(!ok, "a header outside the package is refused\n{output}");
    assert!(output.contains("E4209"), "missing E4209\n{output}");
    assert!(
        output.contains("outside.h"),
        "the refusal names the undeclared header\n{output}"
    );
    assert!(
        !observed_record(&package).exists(),
        "the refusal precedes the nested step: no record, nothing reused"
    );
}

/// The observation's stat witness: an unchanged source keeps its recorded hash
/// and is not read, so a file the host locks against reading still observes.
#[cfg(windows)]
#[test]
fn an_unchanged_source_is_not_read_by_the_observation() {
    use std::os::windows::fs::OpenOptionsExt;
    let tree = write_tree(
        "pkg_observe_witness",
        &[(
            "src/lib.tn",
            "export function answer(): i32 { return 41; }\n",
        )],
    );
    let roots = [tree.as_ref().to_path_buf()];
    let first = build::cbuild::observe_package_roots(&roots, &[], None).expect("complete");
    let witness = first.witness().to_string();
    let source = tree.join("src/lib.tn");
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&source)
        .expect("lock the source");
    let second = build::cbuild::observe_package_roots(&roots, &[], Some(&witness));
    assert!(
        second.is_some(),
        "a matching witness must not read the file"
    );
    assert_eq!(
        second.unwrap().inputs(),
        first.inputs(),
        "the digest is the recorded one"
    );
    assert!(
        build::cbuild::observe_package_roots(&roots, &[], None).is_none(),
        "without a witness the locked file is an incomplete observation"
    );
    drop(lock);
}

#[test]
fn a_changed_source_invalidates_the_observation_digest() {
    let tree = write_tree(
        "pkg_observe_witness_change",
        &[(
            "src/lib.tn",
            "export function answer(): i32 { return 41; }\n",
        )],
    );
    let roots = [tree.as_ref().to_path_buf()];
    let first = build::cbuild::observe_package_roots(&roots, &[], None).expect("complete");
    let witness = first.witness().to_string();
    // Different bytes and a different size: a same-size edit made the test
    // depend on the file-system clock (a coarse mtime would let the stat
    // witness match and reuse the hash), which is the documented limit, not
    // what this test is about.
    std::fs::write(
        tree.join("src/lib.tn"),
        "export function answer(): i32 { return 4321; }\n",
    )
    .expect("edit");
    let second =
        build::cbuild::observe_package_roots(&roots, &[], Some(&witness)).expect("complete");
    assert_ne!(
        second.inputs(),
        first.inputs(),
        "the changed bytes must change the digest"
    );
}

/// A package build publishes its program under the package's own `target/`,
/// split by optimization level; a single-file build keeps the working-directory
/// default.
#[test]
fn a_package_build_publishes_under_target_debug_and_release() {
    if !c_toolchain_available() {
        return;
    }
    let tree = write_tree(
        "pkg_output_dir",
        &[
            (
                "package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            ("src/main.tn", "function main(): void { print(1); }\n"),
        ],
    );
    let (ok, output) = build_root(&tree, "src/main.tn");
    assert!(ok, "{output}");
    let debug = tree.join("target/debug/main.exe");
    assert!(debug.is_file(), "debug build at {}", debug.display());
    let (ok, output) = build_root_with(&tree, "src/main.tn", &["-O2"]);
    assert!(ok, "{output}");
    let release = tree.join("target/release/main.exe");
    assert!(release.is_file(), "release build at {}", release.display());
}

/// A build with extra environment for the compiler.
fn build_root_env(tree: &Tree, root: &str, flags: &[&str], env: &[(&str, &str)]) -> (bool, String) {
    let cwd = tree.join("cwd");
    std::fs::create_dir_all(&cwd).expect("cwd");
    let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
    command
        .current_dir(&cwd)
        .env("TN_INCR_DIR", tree.join("cache"))
        .env_remove("TN_NESTED_CACHE")
        .arg("build");
    for flag in flags {
        command.arg(flag);
    }
    for (key, value) in env {
        command.env(key, value);
    }
    let output = command.arg(tree.join(root)).output().expect("launch tn");
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), combined)
}

#[test]
fn the_escape_hatch_disables_reuse() {
    if !c_toolchain_available() {
        return;
    }
    let tree = c_host_package("pkg_observe_escape", 41);
    let (ok, output) = build_root(&tree, "src/lib.tn");
    assert!(ok, "{output}");
    assert_eq!(nested_runs(&tree), 1, "{output}");
    // `TN_NESTED_CACHE=0` in the shape `TN_RUNTIME_CACHE=0` already has: the child
    // runs even though nothing changed.
    let (ok, output) = build_root_env(&tree, "src/lib.tn", &[], &[("TN_NESTED_CACHE", "0")]);
    assert!(ok, "{output}");
    assert_eq!(
        nested_runs(&tree),
        2,
        "the escape hatch must bypass the cache\n{output}"
    );
    // And it is back to a hit once removed.
    let (ok, output) = build_root(&tree, "src/lib.tn");
    assert!(ok, "{output}");
    assert_eq!(nested_runs(&tree), 2, "{output}");
}

#[cfg(windows)]
#[test]
fn an_unreadable_source_is_an_incomplete_observation() {
    use std::os::windows::fs::OpenOptionsExt;
    // At the observation, a file that cannot be read is `None`: no record and no
    // hit (the audit records that package resolution already refuses such a
    // package earlier, as E4401, so this is the belt for the window between the
    // two walks).
    let tree = write_tree(
        "pkg_observe_incomplete",
        &[(
            "src/lib.tn",
            "export function answer(): i32 { return 41; }\n",
        )],
    );
    let source = tree.join("src/lib.tn");
    let complete = build::cbuild::observe_package_roots(&[tree.as_ref().to_path_buf()], &[], None);
    assert!(complete.is_some(), "a readable tree is observed");
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&source)
        .expect("lock the source");
    assert!(
        build::cbuild::observe_package_roots(&[tree.as_ref().to_path_buf()], &[], None).is_none(),
        "an unreadable file makes the observation incomplete, so no record is written"
    );
    drop(lock);
    assert!(
        build::cbuild::observe_package_roots(&[tree.as_ref().to_path_buf()], &[], None).is_some(),
        "and it recovers once the file is readable again"
    );
}
