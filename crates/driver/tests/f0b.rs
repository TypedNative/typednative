//! F0b: `tn build`/`tn run` consume the analysis result on the ordinary
//! source-only path. The trace marker is emitted only by that path, so it
//! distinguishes it from the old pipeline without inspecting internals.

use std::path::Path;
use std::process::{Command, Output};

use test_support::scratch::Scratch;

const TRACE: &str = "f0b: build/run front end and semantic stages ran through analysis::Project";
const CHECK_TRACE: &str = "f0b: check/lint front end ran through analysis::Project";

fn tn(cwd: &Path, args: &[&str], trace: bool) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
    command.current_dir(cwd).args(args);
    if trace {
        command.env("TN_F0B_TRACE", "1");
    }
    command.output().expect("launch tn")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn build_and_run_use_the_analysis_result() {
    let scratch = Scratch::new("f0b-build-run");
    let source = scratch.path().join("main.tn");
    std::fs::write(
        &source,
        "function add(a: i32, b: i32): i32 { return a + b; }\n\
         function main(): void { println(add(20, 22)); }\n",
    )
    .unwrap();
    let exe = scratch.path().join("program.exe");

    let build = tn(
        scratch.path(),
        &[
            "build",
            source.to_str().unwrap(),
            "-o",
            exe.to_str().unwrap(),
        ],
        true,
    );
    assert!(build.status.success(), "{}", text(&build.stderr));
    assert!(
        text(&build.stderr).contains(TRACE),
        "build did not use the analysis path: {}",
        text(&build.stderr)
    );
    let output = Command::new(&exe).output().expect("run the built program");
    assert_eq!(text(&output.stdout).trim(), "42");

    let run = tn(scratch.path(), &["run", source.to_str().unwrap()], true);
    assert!(run.status.success(), "{}", text(&run.stderr));
    assert!(
        text(&run.stderr).contains(TRACE),
        "run did not use the analysis path: {}",
        text(&run.stderr)
    );
    assert_eq!(text(&run.stdout).trim(), "42");
}

#[test]
fn a_build_shares_the_generated_namespace_state() {
    let scratch = Scratch::new("f0b-cimport-state");
    let app = scratch.path().join("app");
    std::fs::create_dir_all(app.join("src")).unwrap();
    std::fs::write(
        app.join("package.tn.json"),
        "{\"name\":\"app\",\"version\":\"0.1.0\"}\n",
    )
    .unwrap();
    std::fs::write(app.join("api.h"), "int add(int a, int b);\n").unwrap();
    let source = app.join("src").join("main.tn");
    std::fs::write(
        &source,
        "import c \"api.h\" as api;\n\
         function main(): void { println(5); }\n",
    )
    .unwrap();
    let exe = scratch.path().join("program.exe");
    let build = tn(
        scratch.path(),
        &[
            "build",
            source.to_str().unwrap(),
            "-o",
            exe.to_str().unwrap(),
        ],
        true,
    );
    assert!(build.status.success(), "{}", text(&build.stderr));
    assert!(
        text(&build.stderr).contains(TRACE),
        "a C-import build must use the analysis path: {}",
        text(&build.stderr)
    );
    let generated = app.join(".tn-generated");
    assert!(
        generated.is_dir(),
        "the analysis path must write the generated namespace"
    );
    std::fs::remove_dir_all(&generated).unwrap();

    let second = tn(
        scratch.path(),
        &[
            "build",
            source.to_str().unwrap(),
            "-o",
            exe.to_str().unwrap(),
        ],
        true,
    );
    assert!(second.status.success(), "{}", text(&second.stderr));
    assert!(
        text(&second.stderr).contains(TRACE),
        "the second build must use the analysis path: {}",
        text(&second.stderr)
    );
    assert!(
        generated.is_dir(),
        "the persisted generation state must restore the generated namespace"
    );
}

#[test]
fn a_build_blanks_native_test_bodies_through_the_analysis_filter() {
    let scratch = Scratch::new("f0b-native-build");
    let source = scratch.path().join("main.tn");
    std::fs::write(
        &source,
        "@test\n\
         function broken(): void { let x: i32 = \"not an i32\"; }\n\
         function main(): void { println(2); }\n",
    )
    .unwrap();
    let exe = scratch.path().join("program.exe");
    let build = tn(
        scratch.path(),
        &[
            "build",
            source.to_str().unwrap(),
            "-o",
            exe.to_str().unwrap(),
        ],
        true,
    );
    assert!(build.status.success(), "{}", text(&build.stderr));
    assert!(
        text(&build.stderr).contains(TRACE),
        "the build must use the analysis filter: {}",
        text(&build.stderr)
    );
    let output = Command::new(&exe).output().expect("run the built program");
    assert_eq!(text(&output.stdout).trim(), "2");
}

#[test]
fn a_build_tn_target_and_action_graph_use_the_analysis_result() {
    let scratch = Scratch::new("f0b-build-tn");
    let app = scratch.path().join("app");
    std::fs::create_dir_all(app.join("src")).unwrap();
    std::fs::create_dir_all(app.join("c")).unwrap();
    std::fs::write(
        app.join("package.tn.json"),
        "{\"name\":\"app\",\"version\":\"0.1.0\"}\n",
    )
    .unwrap();
    std::fs::write(
        app.join("build.tn"),
        "export function build(b: build.Context): void {\n\
             let main = b.source(\"src/main.tn\");\n\
             let helpers = b.c.static_library(\"helpers\");\n\
             helpers.add_source_dir(\"c\");\n\
             let app = b.executable(\"app\", main);\n\
             app.link_c_static(helpers);\n\
         }\n",
    )
    .unwrap();
    std::fs::write(app.join("c/helper.c"), "int helper(void) { return 1; }\n").unwrap();
    let source = app.join("src/main.tn");
    std::fs::write(&source, "function main(): void { println(6); }\n").unwrap();
    let exe = scratch.path().join("program.exe");
    let build = tn(
        scratch.path(),
        &[
            "build",
            source.to_str().unwrap(),
            "-o",
            exe.to_str().unwrap(),
        ],
        true,
    );
    assert!(build.status.success(), "{}", text(&build.stderr));
    assert!(
        text(&build.stderr).contains(TRACE),
        "a build.tn build must use the analysis path: {}",
        text(&build.stderr)
    );
    let output = Command::new(&exe).output().expect("run the built program");
    assert_eq!(text(&output.stdout).trim(), "6");
}

#[test]
fn a_shared_public_abi_build_uses_the_analysis_result() {
    let scratch = Scratch::new("f0b-shared-public");
    let app = scratch.path().join("app");
    std::fs::create_dir_all(app.join("src")).unwrap();
    std::fs::write(
        app.join("package.tn.json"),
        "{\"name\":\"demo\",\"version\":\"0.1.0\"}\n",
    )
    .unwrap();
    let source = app.join("src/lib.tn");
    std::fs::write(
        &source,
        "@abi(\"demo.logic\", major = 1);\n\
         extern(public) function answer(): i32 { return 42; }\n",
    )
    .unwrap();
    let library = app.join("demo.dll");
    let build = tn(
        scratch.path(),
        &[
            "build",
            "--shared",
            source.to_str().unwrap(),
            "-o",
            library.to_str().unwrap(),
        ],
        true,
    );
    assert!(build.status.success(), "{}", text(&build.stderr));
    assert!(
        text(&build.stderr).contains(TRACE),
        "a shared public ABI build must use the analysis path: {}",
        text(&build.stderr)
    );
    assert!(library.is_file(), "the shared library must be produced");
}

#[test]
fn abi_manifest_and_baseline_use_the_analysis_result() {
    let scratch = Scratch::new("f0b-abi-baseline");
    let source = scratch.path().join("lib.tn");
    std::fs::write(
        &source,
        "@abi(\"demo.logic\", major = 1);\n\
         extern(public) function answer(): i32 { return 42; }\n",
    )
    .unwrap();
    let checked = tn(
        scratch.path(),
        &["check", "--emit-abi", source.to_str().unwrap()],
        false,
    );
    assert!(checked.status.success(), "{}", text(&checked.stderr));
    assert!(
        text(&checked.stdout).contains("family demo.logic"),
        "{}",
        text(&checked.stdout)
    );
    let exe = scratch.path().join("lib.exe");
    let built = tn(
        scratch.path(),
        &[
            "build",
            "--emit-abi",
            source.to_str().unwrap(),
            "-o",
            exe.to_str().unwrap(),
        ],
        true,
    );
    assert!(built.status.success(), "{}", text(&built.stderr));
    assert!(
        text(&built.stderr).contains(TRACE),
        "an --emit-abi build must use the analysis path: {}",
        text(&built.stderr)
    );
    assert!(
        text(&built.stdout).contains("family demo.logic"),
        "{}",
        text(&built.stdout)
    );
    let baseline = exe.with_extension("tnabi");
    assert!(
        baseline.is_file(),
        "the manifest is written beside the output"
    );

    let same = tn(
        scratch.path(),
        &[
            "build",
            "--abi-baseline",
            baseline.to_str().unwrap(),
            source.to_str().unwrap(),
            "-o",
            exe.to_str().unwrap(),
        ],
        true,
    );
    assert!(same.status.success(), "{}", text(&same.stderr));
    assert!(
        text(&same.stderr).contains(TRACE),
        "a baseline build must use the analysis path: {}",
        text(&same.stderr)
    );

    std::fs::write(
        &source,
        "@abi(\"demo.logic\", major = 1);\n\
         extern(public) function answer(x: i32): i32 { return 42; }\n",
    )
    .unwrap();
    let breaking = tn(
        scratch.path(),
        &[
            "build",
            "--abi-baseline",
            baseline.to_str().unwrap(),
            source.to_str().unwrap(),
            "-o",
            exe.to_str().unwrap(),
        ],
        true,
    );
    assert!(!breaking.status.success());
    assert!(
        text(&breaking.stderr).contains("E5314"),
        "{}",
        text(&breaking.stderr)
    );
    assert!(
        text(&breaking.stderr).contains(TRACE),
        "the breaking check must use the analysis path: {}",
        text(&breaking.stderr)
    );
}

#[test]
fn check_does_not_use_the_build_path() {
    let scratch = Scratch::new("f0b-check");
    let source = scratch.path().join("main.tn");
    std::fs::write(&source, "function main(): void { println(7); }\n").unwrap();
    let check = tn(scratch.path(), &["check", source.to_str().unwrap()], true);
    assert!(check.status.success(), "{}", text(&check.stderr));
    assert!(
        !text(&check.stderr).contains(TRACE),
        "check must stay on its own path: {}",
        text(&check.stderr)
    );
    assert!(
        text(&check.stderr).contains(CHECK_TRACE),
        "check must use the analysis check path: {}",
        text(&check.stderr)
    );
}

#[test]
fn trusted_report_uses_the_analysis_result() {
    let scratch = Scratch::new("f0b-trusted-report");
    let source = scratch.path().join("main.tn");
    std::fs::write(
        &source,
        "trusted function f(): i32 { return 1; }\n\
         function main(): void { print(f()); }\n",
    )
    .unwrap();
    let check = tn(
        scratch.path(),
        &["check", "--trusted-report", source.to_str().unwrap()],
        true,
    );
    assert!(check.status.success(), "{}", text(&check.stderr));
    assert!(
        text(&check.stdout).contains("trusted f"),
        "the trusted listing is missing: {}",
        text(&check.stdout)
    );
    assert!(
        text(&check.stderr).contains(CHECK_TRACE),
        "the trusted report must use the analysis path: {}",
        text(&check.stderr)
    );
    assert!(
        !text(&check.stderr).contains(TRACE),
        "the trusted report must not use the build path: {}",
        text(&check.stderr)
    );
}

#[test]
fn trusted_report_on_build_and_run_uses_the_analysis_result() {
    let scratch = Scratch::new("f0b-trusted-report-build");
    let source = scratch.path().join("main.tn");
    std::fs::write(
        &source,
        "trusted function f(): i32 { return 1; }\n\
         function main(): void { print(f()); }\n",
    )
    .unwrap();
    let exe = scratch.path().join("main.exe");
    let build = tn(
        scratch.path(),
        &[
            "build",
            "--trusted-report",
            source.to_str().unwrap(),
            "-o",
            exe.to_str().unwrap(),
        ],
        true,
    );
    assert!(build.status.success(), "{}", text(&build.stderr));
    assert!(
        text(&build.stdout).contains("trusted f"),
        "the build's trusted listing is missing: {}",
        text(&build.stdout)
    );
    assert!(
        text(&build.stderr).contains(TRACE),
        "a --trusted-report build must use the analysis path: {}",
        text(&build.stderr)
    );
    let output = Command::new(&exe).output().expect("run the built program");
    assert_eq!(text(&output.stdout).trim(), "1");

    let run = tn(
        scratch.path(),
        &["run", "--trusted-report", source.to_str().unwrap()],
        true,
    );
    assert!(run.status.success(), "{}", text(&run.stderr));
    assert!(
        text(&run.stdout).contains("trusted f"),
        "the run's trusted listing is missing: {}",
        text(&run.stdout)
    );
    assert_eq!(
        text(&run.stdout)
            .lines()
            .filter(|line| *line == "1")
            .count(),
        1,
        "the program still runs once: {}",
        text(&run.stdout)
    );
    assert!(
        text(&run.stderr).contains(TRACE),
        "a --trusted-report run must use the analysis path: {}",
        text(&run.stderr)
    );
}

#[test]
fn lint_context_uses_the_analysis_result() {
    let scratch = Scratch::new("f0b-lint-context");
    let source = scratch.path().join("lib.tn");
    std::fs::write(
        &source,
        "import std.context;\n\
         import std.context.ProcessContext;\n\
         export function bad(read c: ProcessContext): i32 { return 1; }\n\
         function main(): void { print(0); }\n",
    )
    .unwrap();
    let lint = tn(
        scratch.path(),
        &["lint", "context", source.to_str().unwrap()],
        true,
    );
    assert!(lint.status.success(), "{}", text(&lint.stderr));
    assert!(
        text(&lint.stdout).contains("1 exported parameter(s) of type ProcessContext"),
        "{}",
        text(&lint.stdout)
    );
    assert!(
        text(&lint.stderr).contains("warning[W5101]"),
        "{}",
        text(&lint.stderr)
    );
    assert!(
        text(&lint.stderr).contains(CHECK_TRACE),
        "the context lint must use the analysis path: {}",
        text(&lint.stderr)
    );
}

#[test]
fn the_frozen_c_backend_keeps_the_old_pipeline() {
    let scratch = Scratch::new("f0b-c-backend");
    let source = scratch.path().join("main.tn");
    std::fs::write(&source, "function main(): void { println(9); }\n").unwrap();
    let exe = scratch.path().join("program.exe");
    let build = tn(
        scratch.path(),
        &[
            "build",
            "--backend",
            "c",
            source.to_str().unwrap(),
            "-o",
            exe.to_str().unwrap(),
        ],
        true,
    );
    assert!(build.status.success(), "{}", text(&build.stderr));
    assert!(
        !text(&build.stderr).contains(TRACE),
        "the frozen C backend must keep the old pipeline: {}",
        text(&build.stderr)
    );
    let output = Command::new(&exe).output().expect("run the built program");
    assert_eq!(text(&output.stdout).trim(), "9");
}

#[test]
fn a_native_test_file_uses_the_analysis_result() {
    let scratch = Scratch::new("f0b-native-tests");
    let source = scratch.path().join("main.tn");
    // The test body is broken on purpose: a normal check blanks it, `--keep-native-tests`
    // checks it.
    std::fs::write(
        &source,
        "@test\nfunction broken(): void { let x: i32 = \"no\"; }\n\
         function main(): void { println(1); }\n",
    )
    .unwrap();
    let path = source.to_str().unwrap();
    let check = tn(scratch.path(), &["check", path], true);
    assert!(check.status.success(), "{}", text(&check.stderr));
    assert!(
        text(&check.stderr).contains(CHECK_TRACE),
        "check must use the analysis path: {}",
        text(&check.stderr)
    );
    for verb in ["check", "build", "run"] {
        let kept = tn(scratch.path(), &[verb, "--keep-native-tests", path], true);
        assert!(
            !kept.status.success(),
            "{verb} must check the kept test body"
        );
        assert!(
            text(&kept.stderr).contains("E0301"),
            "{verb}: {}",
            text(&kept.stderr)
        );
    }
    let exe = scratch.path().join("program.exe");
    let build = tn(
        scratch.path(),
        &["build", path, "-o", exe.to_str().unwrap()],
        true,
    );
    assert!(build.status.success(), "{}", text(&build.stderr));
    assert!(
        text(&build.stderr).contains(TRACE),
        "{}",
        text(&build.stderr)
    );
}

#[test]
fn the_ast_and_hir_dumps_use_the_analysis_result() {
    let scratch = Scratch::new("f0b-dumps");
    let source = scratch.path().join("main.tn");
    std::fs::write(
        &source,
        "function add(a: i32, b: i32): i32 { return a + b; }
         function main(): void { println(add(1, 2)); }
",
    )
    .unwrap();
    let path = source.to_str().unwrap();
    let ast = tn(scratch.path(), &["check", "--emit-ast", path], true);
    assert!(ast.status.success(), "{}", text(&ast.stderr));
    assert!(
        text(&ast.stderr).contains(CHECK_TRACE),
        "{}",
        text(&ast.stderr)
    );
    assert!(
        text(&ast.stdout).contains("function add("),
        "{}",
        text(&ast.stdout)
    );
    let hir = tn(scratch.path(), &["check", "--emit-hir", path], true);
    assert!(hir.status.success(), "{}", text(&hir.stderr));
    assert!(
        text(&hir.stderr).contains(CHECK_TRACE),
        "{}",
        text(&hir.stderr)
    );
    assert!(
        text(&hir.stdout).starts_with("function "),
        "{}",
        text(&hir.stdout)
    );
    // A front-end error prints no dump.
    std::fs::write(
        &source,
        "function main(): void { let x: i32 = \"no\"; }
",
    )
    .unwrap();
    let broken = tn(scratch.path(), &["check", "--emit-ast", path], true);
    assert!(!broken.status.success());
    assert!(text(&broken.stdout).is_empty(), "{}", text(&broken.stdout));
}

#[test]
fn the_mir_and_report_dumps_use_the_analysis_result() {
    let scratch = Scratch::new("f0b-mir-dumps");
    let source = scratch.path().join("main.tn");
    std::fs::write(
        &source,
        "function add(a: i32, b: i32): i32 { return a + b; }
         function main(): void {
             let s = 0;
             let i = 0;
             while (i < 3) { s = add(s, i); i = i + 1; }
             println(s);
         }
",
    )
    .unwrap();
    let path = source.to_str().unwrap();
    for (flag, expected) in [
        ("--emit-mir", "fn add(a: i32, b: i32):"),
        ("--emit-alias", "fn add #"),
        ("--emit-loops", "loop header bb"),
        ("--explain-memory", "type: i32"),
    ] {
        let out = tn(scratch.path(), &["check", flag, path], true);
        assert!(out.status.success(), "{flag}: {}", text(&out.stderr));
        assert!(
            text(&out.stderr).contains(CHECK_TRACE),
            "{flag} must use the analysis path: {}",
            text(&out.stderr)
        );
        assert!(
            text(&out.stdout).contains(expected),
            "{flag}: {}",
            text(&out.stdout)
        );
    }
}

#[test]
fn the_token_and_resolution_dumps_use_the_analysis_result() {
    let scratch = Scratch::new("f0b-token-resolution");
    let source = scratch.path().join("main.tn");
    std::fs::write(
        &source,
        "function add(a: i32, b: i32): i32 { return a + b; }
         function main(): void { println(add(1, 2)); }
",
    )
    .unwrap();
    let path = source.to_str().unwrap();
    let tokens = tn(scratch.path(), &["check", "--emit-tokens", path], true);
    assert!(tokens.status.success(), "{}", text(&tokens.stderr));
    assert!(
        text(&tokens.stderr).contains(CHECK_TRACE),
        "{}",
        text(&tokens.stderr)
    );
    assert!(
        text(&tokens.stdout).contains("Ident"),
        "{}",
        text(&tokens.stdout)
    );
    let resolution = tn(scratch.path(), &["check", "--emit-resolution", path], true);
    assert!(resolution.status.success(), "{}", text(&resolution.stderr));
    assert!(
        text(&resolution.stderr).contains(CHECK_TRACE),
        "{}",
        text(&resolution.stderr)
    );
    assert!(
        text(&resolution.stdout).starts_with("module main ("),
        "{}",
        text(&resolution.stdout)
    );
    // The resolution dump survives a later type error, as it did in the old pipeline.
    std::fs::write(
        &source,
        "function main(): void { let x: i32 = \"no\"; }
",
    )
    .unwrap();
    let broken = tn(scratch.path(), &["check", "--emit-resolution", path], true);
    assert!(!broken.status.success());
    assert!(
        text(&broken.stdout).starts_with("module main ("),
        "{}",
        text(&broken.stdout)
    );
}

#[test]
fn lint_trusted_uses_the_analysis_and_stops_before_the_type_check() {
    let scratch = Scratch::new("f0b-lint-trusted");
    let source = scratch.path().join("main.tn");
    // `main` has a type error: the listing needs only resolution, so it must not be reported.
    std::fs::write(
        &source,
        "trusted function f(): i32 { return 1; }
         function main(): void { let x: i32 = \"no\"; }
",
    )
    .unwrap();
    let out = tn(
        scratch.path(),
        &["lint", "trusted", source.to_str().unwrap()],
        true,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains(CHECK_TRACE),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(
        text(&out.stdout),
        "trusted f
1 trusted declaration(s)
"
    );
}
