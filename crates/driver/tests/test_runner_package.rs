//! Phase 44 §21: `tn test` in package mode - the tests a package declares in
//! `build.tn` (`docs/design/phase44-tests-runner.md`).

use std::process::Command;

mod common;
use common::Tree;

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

/// Runs `tn test [ARGS]` in the tree, with `jobs` as `TN_TEST_JOBS`.
fn tn_test(tree: &Tree, args: &[&str], jobs: Option<&str>) -> (bool, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
    command
        .current_dir(tree.as_ref())
        .env("TN_INCR_DIR", tree.join("cache"))
        .arg("test");
    for arg in args {
        command.arg(arg);
    }
    if let Some(jobs) = jobs {
        command.env("TN_TEST_JOBS", jobs);
    } else {
        command.env_remove("TN_TEST_JOBS");
    }
    let output = command.output().expect("launch tn");
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), combined)
}

fn run_pass(body: &str) -> String {
    format!("//@ run-pass\nfunction main(): void {{ {body} }}\n")
}

const MANIFEST: &str = r#"{ "name": "app", "version": "0.1.0" }"#;

const SUITE_BUILD: &str = "export function build(b: build.Context): void {\n\
     let suite = b.test_suite(\"unit\", b.source(\"tests\"));\n\
 }\n";

/// A package with three declared run-pass tests, `a`, `b` and `c`, each with a
/// sidecar printing `1`, `2` and `3`.
fn three_tests(name: &str) -> Tree {
    write_tree(
        name,
        &[
            ("package.tn.json", MANIFEST),
            ("build.tn", SUITE_BUILD),
            ("src/main.tn", "function main(): void { print(0); }\n"),
            ("tests/a.tn", &run_pass("print(1);")),
            ("tests/a.tn.expected", "1\n"),
            ("tests/b.tn", &run_pass("print(2);")),
            ("tests/b.tn.expected", "2\n"),
            ("tests/c.tn", &run_pass("print(3);")),
            ("tests/c.tn.expected", "3\n"),
        ],
    )
}

#[test]
fn three_declared_tests_run_and_pass() {
    let tree = three_tests("pkg_tests_runner_ok");
    let (ok, output) = tn_test(&tree, &["."], None);
    assert!(ok, "all three must pass\n{output}");
    assert!(
        output.contains("3 passed, 0 failed"),
        "the summary shape\n{output}"
    );
    // A full run is not a narrowed one: no `ran ... filtered` line.
    assert!(
        !output.contains("declared tests (filtered by"),
        "a full run says nothing about filtering\n{output}"
    );
}

#[test]
fn a_mismatch_names_the_suite_and_the_member() {
    let tree = three_tests("pkg_tests_runner_mismatch");
    std::fs::write(tree.join("tests/b.tn.expected"), "99\n").expect("rewrite the sidecar");
    let (ok, output) = tn_test(&tree, &["."], None);
    assert!(!ok, "a mismatch fails the run\n{output}");
    assert!(
        output.contains("FAIL unit/tests/b.tn: stdout mismatch"),
        "the line names the suite and the member\n{output}"
    );
    assert!(
        output.contains("expected: 99") && output.contains("observed: 2"),
        "both lines are shown\n{output}"
    );
    assert!(output.contains("2 passed, 1 failed"), "{output}");
}

#[test]
fn a_run_pass_without_a_sidecar_fails_with_the_fixed_line() {
    let tree = write_tree(
        "pkg_tests_runner_sidecar",
        &[
            ("package.tn.json", MANIFEST),
            ("build.tn", SUITE_BUILD),
            ("src/main.tn", "function main(): void { print(0); }\n"),
            ("tests/no_sidecar.tn", &run_pass("print(7);")),
            (
                "tests/explicit_check_only.tn",
                "//@ run-pass\n//@ check-only: the output is a clock reading\n\
                 function main(): void { print(8); }\n",
            ),
        ],
    );
    let (ok, output) = tn_test(&tree, &["."], None);
    assert!(!ok, "a declared run-pass without a sidecar fails\n{output}");
    // §21 item 4, fixed by the design note and pinned byte for byte.
    let expected =
        "FAIL unit/tests/no_sidecar.tn: run-pass without tests/no_sidecar.tn.expected - \
package mode always executes and compares; the corpus is check-only. Create \
tests/no_sidecar.tn.expected or declare the member `//@ check-only: <reason>`";
    assert!(output.contains(expected), "the fixed line\n{output}");
    // The explicit opt-out is Phase 00's own directive, and it passes.
    assert!(output.contains("1 passed, 1 failed"), "{output}");
}

#[test]
fn a_member_path_runs_only_that_test() {
    let tree = three_tests("pkg_tests_runner_narrow");
    let (ok, output) = tn_test(&tree, &["tests/b.tn"], None);
    assert!(ok, "the selected test passes\n{output}");
    assert!(
        output.contains("ran 1 of 3 declared tests (filtered by tests/b.tn)"),
        "a narrowed run says what ran\n{output}"
    );
    assert!(output.contains("1 passed, 0 failed"), "{output}");
}

#[test]
fn a_path_that_is_no_member_is_e4432() {
    let tree = three_tests("pkg_tests_runner_e4432");
    let (ok, output) = tn_test(&tree, &["src/main.tn"], None);
    assert!(!ok, "a path that is no declared test is refused\n{output}");
    assert!(output.contains("E4432"), "missing E4432\n{output}");
    assert!(
        output.contains("src/main.tn") && output.contains("declares 3"),
        "the message names the path and the count\n{output}"
    );
}

#[test]
fn the_report_is_stable_under_one_job() {
    let tree = three_tests("pkg_tests_runner_serial");
    std::fs::write(tree.join("tests/a.tn.expected"), "99\n").expect("a mismatch");
    std::fs::write(tree.join("tests/b.tn.expected"), "99\n").expect("another mismatch");
    let (ok, serial) = tn_test(&tree, &["."], Some("1"));
    assert!(!ok, "{serial}");
    let lines: Vec<&str> = serial
        .lines()
        .filter(|line| line.starts_with("FAIL "))
        .collect();
    assert_eq!(
        lines,
        vec![
            "FAIL unit/tests/a.tn: stdout mismatch",
            "FAIL unit/tests/b.tn: stdout mismatch"
        ],
        "one line per failure, in declared order\n{serial}"
    );
    let (ok, parallel) = tn_test(&tree, &["."], None);
    assert!(!ok, "{parallel}");
    let parallel_lines: Vec<&str> = parallel
        .lines()
        .filter(|line| line.starts_with("FAIL "))
        .collect();
    assert_eq!(parallel_lines, lines, "the order does not depend on jobs");
}

#[test]
fn a_package_without_declared_tests_keeps_corpus_mode() {
    // The mode is decided by the declaration: a `build.tn` that declares no test
    // leaves `tn test` exactly as it was - check-only, no sidecar needed.
    let tree = write_tree(
        "pkg_tests_runner_corpus",
        &[
            ("package.tn.json", MANIFEST),
            (
                "build.tn",
                "export function build(b: build.Context): void {\n\
                     let lib = b.library(\"lib\", b.source(\"src/lib.tn\"));\n\
                 }\n",
            ),
            (
                "src/lib.tn",
                "export function answer(): i32 { return 41; }\n",
            ),
            ("tests/plain.tn", &run_pass("print(1);")),
        ],
    );
    let (ok, output) = tn_test(&tree, &["tests"], None);
    assert!(ok, "corpus mode checks and passes\n{output}");
    assert!(output.contains("1 passed, 0 failed"), "{output}");
    assert!(
        !output.contains("package mode"),
        "no package-mode failure for a corpus fixture\n{output}"
    );
}

/// A helper the C test calls: the suite's `link_c_static` library.
fn c_helper_package(name: &str) -> Tree {
    write_tree(
        name,
        &[
            ("package.tn.json", MANIFEST),
            (
                "build.tn",
                "export function build(b: build.Context): void {\n\
                     let helpers = b.c.static_library(\"helpers\");\n\
                     helpers.add_source_file(\"c/helpers.c\");\n\
                     let suite = b.test_suite(\"unit\", b.source(\"tests\"));\n\
                     suite.link_c_static(helpers);\n\
                 }\n",
            ),
            ("src/main.tn", "function main(): void { print(0); }\n"),
            ("c/helpers.c", "int helpers_answer(void) { return 42; }\n"),
            ("c/helpers.h", "#pragma once\nint helpers_answer(void);\n"),
            (
                "tests/with_c.tn",
                "//@ run-pass\nimport c \"c/helpers.h\" as c;\n\
                 function main(): void { print(c.helpers_answer()); }\n",
            ),
            ("tests/with_c.tn.expected", "42\n"),
        ],
    )
}

fn clang_available() -> bool {
    Command::new("clang")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

#[test]
fn a_nested_directory_is_its_own_package() {
    // §21 item 2: a test that needs different configuration is a directory with
    // its own `package.tn.json` and `build.tn`. The parent's suite reads one
    // level, so the nested test belongs to the nested package and each input
    // runs its own.
    let tree = write_tree(
        "pkg_tests_runner_nested",
        &[
            ("package.tn.json", MANIFEST),
            ("build.tn", SUITE_BUILD),
            ("src/main.tn", "function main(): void { print(0); }\n"),
            ("tests/outer.tn", &run_pass("print(1);")),
            ("tests/outer.tn.expected", "1\n"),
            (
                "tests/sub/package.tn.json",
                r#"{ "name": "sub", "version": "0.1.0" }"#,
            ),
            (
                "tests/sub/build.tn",
                "export function build(b: build.Context): void {\n\
                     let one = b.test(\"inner\", b.source(\"inner.tn\"));\n\
                 }\n",
            ),
            ("tests/sub/inner.tn", &run_pass("print(2);")),
            ("tests/sub/inner.tn.expected", "2\n"),
        ],
    );
    let (ok, output) = tn_test(&tree, &["tests"], None);
    assert!(ok, "the parent's suite runs its own member\n{output}");
    assert!(output.contains("1 passed, 0 failed"), "{output}");
    assert!(
        !output.contains("tests/sub/inner.tn"),
        "the nested package is not swept into the parent's suite\n{output}"
    );
    let (ok, output) = tn_test(&tree, &["tests/sub"], None);
    assert!(ok, "the nested package runs its own test\n{output}");
    assert!(output.contains("1 passed, 0 failed"), "{output}");
}

#[test]
fn a_suite_links_its_c_static_library() {
    if !clang_available() {
        eprintln!("skipped: clang is required");
        return;
    }
    let tree = c_helper_package("pkg_tests_runner_c");
    let (ok, output) = tn_test(&tree, &["."], None);
    assert!(
        ok,
        "the test calls the C helper through the suite's link\n{output}"
    );
    assert!(output.contains("1 passed, 0 failed"), "{output}");
}

#[test]
fn a_missing_c_helper_fails_the_member() {
    if !clang_available() {
        eprintln!("skipped: clang is required");
        return;
    }
    let tree = c_helper_package("pkg_tests_runner_c_missing");
    // The helper is gone: the link has nothing to resolve `helpers_answer`
    // against, and the member's build failure is its FAIL line.
    std::fs::write(tree.join("c/helpers.c"), "int other(void) { return 1; }\n").expect("edit");
    let (ok, output) = tn_test(&tree, &["."], None);
    assert!(!ok, "the link must fail\n{output}");
    assert!(
        output.contains("FAIL unit/tests/with_c.tn: build failed"),
        "the member names its own build failure\n{output}"
    );
    // §21 item 6: the symbol the suite's library used to define is missing at
    // link, which is E4904 with the library note.
    assert!(
        output.contains("E4904") && output.contains("helpers_answer"),
        "the link failure is E4904 naming the symbol\n{output}"
    );
    assert!(output.contains("0 passed, 1 failed"), "{output}");
}
