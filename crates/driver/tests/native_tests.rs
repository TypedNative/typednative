//! Native tests (Phase 32 section 5.6-5.7, Phase 44 section 25): `@test`, `expect_abort`, the
//! `tn test <file>` runner and its flags. Native test files cannot live under `tests/**` (the
//! corpus runner reports them), so each case writes its file into a scratch directory.

use std::path::Path;
use std::process::{Command, Output};
use test_support::scratch::Scratch;

fn write(dir: &Path, name: &str, text: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path
}

fn tn(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

const SUITE: &str = r#"import core.testing;

@test(name = "passes")
function test_pass(): void {
    testing.assert(1 + 1 == 2);
    testing.assert_eq(2 + 2, 4);
}

@test(name = "aborts as declared")
function test_abort(): void {
    testing.expect_abort("index out of bounds");
    let a = [1, 2, 3];
    let i = 5;
    print(a[i]);
}

@test(name = "assertion expected")
function test_assertion(): void {
    testing.expect_abort("assertion failed");
    testing.assert_eq(1, 2);
}

@test
function default_named(): void {
    testing.assert(true);
}

function main(): void {
    print(`the own main`);
}
"#;

const PARAMS: &str = r#"import std.context.ProcessContext;
import std.context as context_mod;
import std.testing.TestEnv;
import std.fs;
import std.fs.Mode;
import std.path.Path;
import core.testing.assert_condition;

@test
function context_only(ctx: ProcessContext): void {
    match (ctx.environment.current_dir()) {
        some(_) => {},
        none => { assert_condition(false); },
    }
}

@test
function aliased_context(ctx: context_mod.ProcessContext): void {
    match (ctx.environment.current_dir()) {
        some(_) => {},
        none => { assert_condition(false); },
    }
}

@test
function env_only(env: TestEnv): void {
    let probe_bytes: [u8; 9] = [112, 114, 111, 98, 101, 46, 116, 120, 116];
    let probe = Path.from_bytes(probe_bytes);
    let mode = Mode.Write { writes: .AtCursor, existing: .Truncate, absent: .Create };
    match (env.scratch.open(probe.as_slice(), mode)) {
        Ok(_) => {},
        Err(_) => { assert_condition(false); },
    }
}

@test
function both(env: TestEnv, ctx: ProcessContext): void {
    match (ctx.environment.current_dir()) {
        some(_) => {},
        none => { assert_condition(false); },
    }
    let probe_bytes: [u8; 9] = [112, 114, 111, 98, 101, 46, 116, 120, 116];
    let probe = Path.from_bytes(probe_bytes);
    let mode = Mode.Write { writes: .AtCursor, existing: .Truncate, absent: .Create };
    match (env.scratch.open(probe.as_slice(), mode)) {
        Ok(_) => {},
        Err(_) => { assert_condition(false); },
    }
}
"#;

#[test]
fn test_parameters_receive_the_process_context_and_a_test_env() {
    let s = Scratch::new("native_params");
    let file = write(s.path(), "params.tn", PARAMS);
    let out = tn(s.path(), &["test", file.to_str().unwrap()]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    assert!(stdout.contains("ok params::context_only"), "{stdout}");
    assert!(stdout.contains("ok params::aliased_context"), "{stdout}");
    assert!(stdout.contains("ok params::env_only"), "{stdout}");
    assert!(stdout.contains("ok params::both"), "{stdout}");
    assert!(stdout.contains("4 passed, 0 failed"), "{stdout}");
}

#[test]
fn an_unrecognized_or_repeated_test_parameter_is_e3208() {
    let main = "function main(): void {}\n";
    for (tag, src) in [
        (
            "wrong_type",
            format!("@test\nfunction a(x: i32): void {{}}\n{main}"),
        ),
        (
            "optional",
            format!(
                "import std.context.ProcessContext;\n@test\nfunction a(x: ProcessContext?): void {{}}\n{main}"
            ),
        ),
        (
            "repeated",
            format!(
                "import std.testing.TestEnv;\n@test\nfunction a(x: TestEnv, y: TestEnv): void {{}}\n{main}"
            ),
        ),
        (
            "write",
            format!(
                "import std.context.ProcessContext;\n@test\nfunction a(write ctx: ProcessContext): void {{}}\n{main}"
            ),
        ),
        (
            "user_type",
            format!("struct ProcessContext {{ n: i32 }}\n@test\nfunction a(x: ProcessContext): void {{}}\n{main}"),
        ),
    ] {
        let err = check_codes(&format!("native_params_e3208_{tag}"), &src);
        assert!(err.contains("E3208"), "{tag}: {err}");
    }
}

#[test]
fn passing_tests_and_declared_aborts_are_ok() {
    let s = Scratch::new("native_suite");
    let file = write(s.path(), "suite.tn", SUITE);
    let out = tn(s.path(), &["test", file.to_str().unwrap()]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    assert!(stdout.contains("ok passes"), "{stdout}");
    assert!(stdout.contains("ok aborts as declared"), "{stdout}");
    assert!(stdout.contains("ok assertion expected"), "{stdout}");
    assert!(stdout.contains("ok suite::default_named"), "{stdout}");
    assert!(stdout.contains("4 passed, 0 failed"), "{stdout}");
}

#[test]
fn a_normal_run_ignores_the_tests_and_keeps_main() {
    let s = Scratch::new("native_normal_run");
    let file = write(s.path(), "suite.tn", SUITE);
    let out = tn(s.path(), &["run", file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "the own main");
}

#[test]
fn a_broken_test_body_does_not_block_a_build_but_no_run_catches_it() {
    let s = Scratch::new("native_no_run");
    let src = "@test\nfunction broken(): void {\n    let x: i32 = `not a number`;\n}\n\nfunction main(): void { print(1); }\n";
    let file = write(s.path(), "broken.tn", src);
    let check = tn(s.path(), &["check", file.to_str().unwrap()]);
    assert!(check.status.success(), "{}", text(&check.stderr));
    let no_run = tn(s.path(), &["test", "--no-run", file.to_str().unwrap()]);
    assert!(!no_run.status.success());
    assert!(
        text(&no_run.stderr).contains("E0301"),
        "{}",
        text(&no_run.stderr)
    );
}

const FAILURES: &str = r#"import core.testing;

@test(name = "wrong message")
function wrong_message(): void {
    testing.expect_abort("something else");
    testing.assert(false);
}

@test(name = "returns normally")
function returns_normally(): void {
    testing.expect_abort("anything");
}

@test(name = "unexpected abort")
function unexpected(): void {
    testing.assert(false);
}

@test(name = "loops forever")
function loops(): void {
    let spin: i32 = 0;
    while (true) {
        if (spin < 0) {
            print(spin);
        }
    }
}
"#;

#[test]
fn a_mismatched_expectation_a_normal_return_an_abort_and_a_timeout_fail() {
    let s = Scratch::new("native_failures");
    let file = write(s.path(), "failures.tn", FAILURES);
    // This host's debug-info abort path takes over 2 s, and the full nextest
    // suite can add several more seconds of load. The test is about the four
    // classifications, not abort latency, so 10 s keeps the abort cases out of
    // the timeout class while the loop case still exercises the timeout. The
    // loop body never changes `spin`, so it cannot overflow and terminate early.
    let out = tn(
        s.path(),
        &["test", "--test-timeout", "10", file.to_str().unwrap()],
    );
    let stdout = text(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "{stdout}");
    assert!(stdout.contains("FAIL wrong message"), "{stdout}");
    assert!(
        stdout.contains("expected an abort message containing \"something else\""),
        "{stdout}"
    );
    assert!(stdout.contains("FAIL returns normally"), "{stdout}");
    assert!(stdout.contains("returned normally"), "{stdout}");
    assert!(stdout.contains("FAIL unexpected abort"), "{stdout}");
    assert!(stdout.contains("expected to pass"), "{stdout}");
    assert!(stdout.contains("FAIL loops forever"), "{stdout}");
    assert!(stdout.contains("timed out after 10 s"), "{stdout}");
    assert!(stdout.contains("0 passed, 4 failed"), "{stdout}");
}

#[test]
fn list_filter_exact_and_skip_select_by_display_name() {
    let s = Scratch::new("native_select");
    let file = write(s.path(), "suite.tn", SUITE);
    let path = file.to_str().unwrap();

    let list = text(&tn(s.path(), &["test", "--list", path]).stdout);
    assert!(list.contains("passes [pass]"), "{list}");
    assert!(
        list.contains("aborts as declared [abort \"index out of bounds\"]"),
        "{list}"
    );

    let filtered = text(&tn(s.path(), &["test", "--filter", "abort", path]).stdout);
    assert!(filtered.contains("ok aborts as declared"), "{filtered}");
    assert!(!filtered.contains("ok passes"), "{filtered}");

    // `--exact` needs the whole name: "pass" alone matches nothing.
    let exact = text(&tn(s.path(), &["test", "--filter", "pass", "--exact", path]).stdout);
    assert!(exact.contains("0 passed, 0 failed"), "{exact}");
    let exact = text(&tn(s.path(), &["test", "--filter", "passes", "--exact", path]).stdout);
    assert!(exact.contains("1 passed, 0 failed"), "{exact}");

    let skipped = text(
        &tn(
            s.path(),
            &["test", "--skip", "abort", "--skip", "assertion", path],
        )
        .stdout,
    );
    assert!(skipped.contains("2 passed, 0 failed"), "{skipped}");
}

fn check_codes(tag: &str, src: &str) -> String {
    let s = Scratch::new(tag);
    let file = write(s.path(), "case.tn", src);
    let out = tn(s.path(), &["check", file.to_str().unwrap()]);
    assert!(!out.status.success(), "{tag}: must be rejected");
    text(&out.stderr)
}

#[test]
fn misuse_of_test_is_e3208() {
    let main = "function main(): void {}\n";
    for (tag, src) in [
        ("duplicate", format!("@test(name = \"x\")\nfunction a(): void {{}}\n@test(name = \"x\")\nfunction b(): void {{}}\n{main}")),
        ("parameter", format!("@test\nfunction a(x: i32): void {{}}\n{main}")),
        ("generic", format!("@test\nfunction a<T>(): void {{}}\n{main}")),
        ("result", format!("@test\nfunction a(): i32 {{ return 1; }}\n{main}")),
        ("empty_name", format!("@test(name = \"\")\nfunction a(): void {{}}\n{main}")),
        ("bad_argument", format!("@test(speed = 3)\nfunction a(): void {{}}\n{main}")),
        ("main", "@test\nfunction main(): void {}\n".to_string()),
        ("exported", format!("@test\nexport function a(): void {{}}\n{main}")),
        ("method", format!("struct S {{}}\nextension S {{\n    @test\n    function m(read self): void {{}}\n}}\n{main}")),
        ("type", format!("@test\nstruct S {{}}\n{main}")),
    ] {
        let err = check_codes(&format!("native_e3208_{tag}"), &src);
        assert!(err.contains("E3208"), "{tag}: {err}");
    }
}

#[test]
fn a_misplaced_expect_abort_is_e3209() {
    let main = "function main(): void {}\n";
    let head = "import core.testing;\n";
    for (tag, body) in [
        ("helper", "function h(): void { testing.expect_abort(\"m\"); }\n".to_string()),
        ("not_first", "@test\nfunction a(): void {\n    print(1);\n    testing.expect_abort(\"m\");\n}\n".to_string()),
        ("twice", "@test\nfunction a(): void {\n    testing.expect_abort(\"m\");\n    testing.expect_abort(\"n\");\n}\n".to_string()),
        ("conditional", "@test\nfunction a(): void {\n    if (true) {\n        testing.expect_abort(\"m\");\n    }\n}\n".to_string()),
        ("empty", "@test\nfunction a(): void {\n    testing.expect_abort(\"\");\n}\n".to_string()),
        ("not_literal", "@test\nfunction a(): void {\n    let m = \"x\";\n    testing.expect_abort(m);\n}\n".to_string()),
    ] {
        let err = check_codes(&format!("native_e3209_{tag}"), &format!("{head}{body}{main}"));
        assert!(err.contains("E3209"), "{tag}: {err}");
    }
}

#[test]
fn a_native_file_inside_a_corpus_tree_is_a_report_error() {
    let s = Scratch::new("native_in_corpus");
    write(s.path(), "case.tn", SUITE);
    let out = tn(s.path(), &["test", s.path().to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("native test outside a package"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn a_one_edit_typo_of_the_attribute_is_w3201() {
    let s = Scratch::new("native_typo");
    let file = write(
        s.path(),
        "typo.tn",
        "@tst\nstruct S {}\nfunction main(): void {}\n",
    );
    let out = tn(s.path(), &["check", file.to_str().unwrap()]);
    assert!(out.status.success());
    let err = text(&out.stderr);
    assert!(err.contains("W3201") && err.contains("@test"), "{err}");
}

// ---------------------------------------------------------------------------------------------
// Package mode (Phase 44 section 25 items 1-2).
// ---------------------------------------------------------------------------------------------

const MANIFEST: &str = "{ \"name\": \"pk\", \"version\": \"0.1.0\" }\n";

fn package(dir: &Path, files: &[(&str, &str)]) {
    for (relative, text) in files {
        let path = dir.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

const UTIL: &str = "import core.testing;

export function triple(x: i32): i32 { return x * 3; }

@test(name = \"triple works\")
function triple_works(): void {
    testing.assert_eq(triple(2), 6);
}
";

const DEEP: &str = "import core.testing;

@test
function boom(): void {
    testing.expect_abort(\"assertion failed\");
    testing.assert(false);
}

@test
function plain(): void {
    testing.assert(true);
}
";

#[test]
fn package_test_parameters_receive_the_context_and_test_env() {
    let s = Scratch::new("native_pkg_params");
    let dir = s.path().join("pk");
    package(
        &dir,
        &[
            ("package.tn.json", MANIFEST),
            ("src/main.tn", "function main(): void {}\n"),
            ("src/util.tn", PARAMS),
        ],
    );
    let out = tn(s.path(), &["test", dir.to_str().unwrap()]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    for name in [
        "ok util::context_only",
        "ok util::aliased_context",
        "ok util::env_only",
        "ok util::both",
    ] {
        assert!(stdout.contains(name), "{name} missing:\n{stdout}");
    }
    assert!(stdout.contains("4 passed, 0 failed"), "{stdout}");
}

#[test]
fn the_tests_of_every_module_of_a_package_run_in_one_binary() {
    let s = Scratch::new("native_pkg_modules");
    let dir = s.path().join("pk");
    package(
        &dir,
        &[
            ("package.tn.json", MANIFEST),
            (
                "src/main.tn",
                "import util;\nfunction main(): void { print(util.triple(5)); }\n",
            ),
            ("src/util.tn", UTIL),
            ("src/sub/deep.tn", DEEP),
        ],
    );
    let out = tn(s.path(), &["test", dir.to_str().unwrap()]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    for name in [
        "ok triple works",
        "ok sub::deep::boom",
        "ok sub::deep::plain",
    ] {
        assert!(stdout.contains(name), "{name} missing:\n{stdout}");
    }
    assert!(stdout.contains("3 passed, 0 failed"), "{stdout}");
    // The staging copy next to the package is gone.
    let leftovers: Vec<_> = std::fs::read_dir(s.path())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(".tn-native"))
        .collect();
    assert!(leftovers.is_empty());

    let list = text(&tn(s.path(), &["test", "--list", dir.to_str().unwrap()]).stdout);
    assert!(
        list.contains("triple works [pass]") && list.contains("util.tn:"),
        "{list}"
    );

    let filtered = text(
        &tn(
            s.path(),
            &["test", "--filter", "deep", dir.to_str().unwrap()],
        )
        .stdout,
    );
    assert!(filtered.contains("2 passed, 0 failed"), "{filtered}");
}

#[test]
fn a_failing_module_test_names_its_file_and_a_normal_build_ignores_module_tests() {
    let s = Scratch::new("native_pkg_failure");
    let dir = s.path().join("pk");
    let broken = format!(
        "{UTIL}\n@test(name = \"fails\")\nfunction fails(): void {{\n    testing.assert_eq(1, 2);\n}}\n\n@test\nfunction ill_typed(): void {{\n    let x: i32 = `text`;\n}}\n"
    );
    package(
        &dir,
        &[
            ("package.tn.json", MANIFEST),
            (
                "src/main.tn",
                "import util;\nfunction main(): void { print(util.triple(5)); }\n",
            ),
            ("src/util.tn", &broken),
        ],
    );
    // The normal run compiles `util` without its tests, ill-typed one included.
    let run = tn(
        s.path(),
        &["run", dir.join("src").join("main.tn").to_str().unwrap()],
    );
    assert!(run.status.success(), "{}", text(&run.stderr));
    assert_eq!(text(&run.stdout), "15");
    // Test mode reports the ill-typed body.
    let out = tn(s.path(), &["test", dir.to_str().unwrap()]);
    assert!(!out.status.success());
    assert!(text(&out.stderr).contains("E0301"), "{}", text(&out.stderr));
}

#[test]
fn a_package_failure_is_reported_with_its_module_file() {
    let s = Scratch::new("native_pkg_fail_line");
    let dir = s.path().join("pk");
    let failing = format!(
        "{UTIL}\n@test(name = \"fails\")\nfunction fails(): void {{\n    testing.assert_eq(1, 2);\n}}\n"
    );
    package(
        &dir,
        &[
            ("package.tn.json", MANIFEST),
            ("src/main.tn", "function main(): void { print(1); }\n"),
            ("src/util.tn", &failing),
        ],
    );
    let out = tn(s.path(), &["test", dir.to_str().unwrap()]);
    let stdout = text(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "{stdout}");
    assert!(
        stdout.contains("FAIL fails (") && stdout.contains("util.tn:"),
        "{stdout}"
    );
    assert!(stdout.contains("1 passed, 1 failed"), "{stdout}");
}

#[test]
fn native_and_declared_tests_share_one_summary() {
    let s = Scratch::new("native_pkg_combined");
    let dir = s.path().join("pk");
    package(
        &dir,
        &[
            ("package.tn.json", MANIFEST),
            (
                "build.tn",
                "export function build(b: build.Context): void {\n    let suite = b.test_suite(\"unit\", b.source(\"tests\"));\n}\n",
            ),
            ("src/main.tn", "function main(): void { print(0); }\n"),
            ("src/util.tn", UTIL),
            ("tests/a.tn", "//@ run-pass\nfunction main(): void { print(1); }\n"),
            ("tests/a.tn.expected", "1\n"),
        ],
    );
    let out = tn(s.path(), &["test", dir.to_str().unwrap()]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    assert!(stdout.contains("ok triple works"), "{stdout}");
    assert!(stdout.contains("2 passed, 0 failed"), "{stdout}");
}

// ---------------------------------------------------------------------------------------------
// The `tests` block of package.tn.json (Phase 44 rev 32).
// ---------------------------------------------------------------------------------------------

const SPIN: &str = "import core.testing;

@test(name = \"spins\")
function spins(): void {
    let spin = 0;
    while (true) {
        spin = spin + 1;
        if (spin < 0) {
            print(spin);
        }
    }
}

@test(name = \"quick\")
function quick(): void {
    testing.assert(true);
}
";

fn manifest_with(tests: &str) -> String {
    format!("{{ \"name\": \"pk\", \"version\": \"0.1.0\", \"tests\": {tests} }}\n")
}

#[test]
fn the_manifest_timeout_applies_and_the_flag_overrides_it() {
    let s = Scratch::new("native_tests_block_timeout");
    let dir = s.path().join("pk");
    package(
        &dir,
        &[
            ("package.tn.json", &manifest_with("{ \"timeout\": 1 }")),
            ("src/main.tn", "function main(): void {}\n"),
            ("src/spin.tn", SPIN),
        ],
    );
    let out = tn(s.path(), &["test", dir.to_str().unwrap()]);
    let stdout = text(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "{stdout}");
    assert!(stdout.contains("timed out after 1 s"), "{stdout}");
    assert!(stdout.contains("1 passed, 1 failed"), "{stdout}");

    let out = tn(
        s.path(),
        &["test", "--test-timeout", "2", dir.to_str().unwrap()],
    );
    assert!(
        text(&out.stdout).contains("timed out after 2 s"),
        "the flag wins over the manifest\n{}",
        text(&out.stdout)
    );
}

#[test]
fn the_manifest_root_dir_chooses_where_the_modules_are_scanned() {
    let s = Scratch::new("native_tests_block_root_dir");
    let dir = s.path().join("pk");
    package(
        &dir,
        &[
            (
                "package.tn.json",
                &manifest_with("{ \"root_dir\": \"./suite\", \"test_mode\": \"sequential\" }"),
            ),
            ("src/main.tn", "function main(): void {}\n"),
            ("src/ignored.tn", UTIL),
            ("suite/only.tn", DEEP),
        ],
    );
    let out = tn(s.path(), &["test", dir.to_str().unwrap()]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    // A test module outside `src` is staged under the name of `root_dir`.
    assert!(stdout.contains("ok suite::only::boom"), "{stdout}");
    assert!(
        !stdout.contains("triple works"),
        "src is not scanned\n{stdout}"
    );
    assert!(stdout.contains("2 passed, 0 failed"), "{stdout}");
}

#[test]
fn a_test_module_outside_src_imports_the_package_and_its_sibling_tests() {
    let s = Scratch::new("native_tests_block_imports");
    let dir = s.path().join("pk");
    package(
        &dir,
        &[
            (
                "package.tn.json",
                &manifest_with("{ \"root_dir\": \"tests\" }"),
            ),
            ("src/main.tn", "function main(): void {}\n"),
            (
                "src/util.tn",
                "export function triple(x: i32): i32 { return x * 3; }\n",
            ),
            (
                "tests/helper.tn",
                "import util;\nexport function nine(): i32 { return util.triple(3); }\n",
            ),
            (
                "tests/check.tn",
                "import core.testing;\nimport util;\nimport tests.helper;\n\n@test(name = \"imports both\")\nfunction both(): void {\n    testing.assert_eq(util.triple(2), 6);\n    testing.assert_eq(helper.nine(), 9);\n}\n",
            ),
        ],
    );
    let out = tn(s.path(), &["test", dir.to_str().unwrap()]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    assert!(stdout.contains("ok imports both"), "{stdout}");
    assert!(stdout.contains("1 passed, 0 failed"), "{stdout}");
}

#[test]
fn a_staging_name_that_a_module_already_uses_is_refused() {
    let s = Scratch::new("native_tests_block_collision");
    let dir = s.path().join("pk");
    package(
        &dir,
        &[
            (
                "package.tn.json",
                &manifest_with("{ \"root_dir\": \"tests\" }"),
            ),
            ("src/main.tn", "function main(): void {}\n"),
            (
                "src/tests/other.tn",
                "export function f(): i32 { return 1; }\n",
            ),
            ("tests/check.tn", DEEP),
        ],
    );
    let out = tn(s.path(), &["test", dir.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        text(&out.stderr).contains("already uses"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn a_missing_root_dir_is_reported() {
    let s = Scratch::new("native_tests_block_missing_root");
    let dir = s.path().join("pk");
    package(
        &dir,
        &[
            (
                "package.tn.json",
                &manifest_with("{ \"root_dir\": \"nowhere\" }"),
            ),
            ("src/main.tn", "function main(): void {}\n"),
        ],
    );
    let out = tn(s.path(), &["test", dir.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        text(&out.stderr).contains("tests.root_dir"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn a_bad_tests_block_is_e4401() {
    for (tag, block, needle) in [
        ("unknown", "{ \"speed\": 3 }", "unknown field `speed`"),
        ("zero_timeout", "{ \"timeout\": 0 }", "tests.timeout"),
        (
            "text_threads",
            "{ \"max_threads\": \"six\" }",
            "tests.max_threads",
        ),
        ("mode", "{ \"test_mode\": \"sequencial\" }", "sequential"),
        ("escape", "{ \"root_dir\": \"../x\" }", "inside the package"),
        ("not_object", "3", "must be an object"),
    ] {
        let s = Scratch::new(&format!("native_tests_block_bad_{tag}"));
        let dir = s.path().join("pk");
        package(
            &dir,
            &[
                ("package.tn.json", &manifest_with(block)),
                ("src/main.tn", "function main(): void {}\n"),
            ],
        );
        let out = tn(s.path(), &["test", dir.to_str().unwrap()]);
        let stderr = text(&out.stderr);
        assert!(!out.status.success(), "{tag}: must be rejected");
        assert!(
            stderr.contains("E4401") && stderr.contains(needle),
            "{tag}: {stderr}"
        );
    }
}
