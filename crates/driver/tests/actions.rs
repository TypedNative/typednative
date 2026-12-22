//! Phase 44 increments 5 + 9: declared build actions and their `ActionGraph`.
//!
//! `tn check` lowers `build.tn` actions through the frozen `ActionGraph` before
//! module discovery. These tests cover the deterministic action dump with a
//! stable `ActionKey`, the E4421/E4422/E4423/E4424 validation rules, the
//! `--require-hermetic` rejection (E4428), and the increment-9 generated-root
//! spelling. `check` never executes an action; execution/cache behavior is
//! unit-tested in `build::execute`.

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

/// Runs `tn check [FLAGS]` on a root and returns `(success, stdout, stderr)`.
fn check(root: &Path, flags: &[&str]) -> (bool, String, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
    command.arg("check");
    for flag in flags {
        command.arg(flag);
    }
    let output = command.arg(root).output().expect("launch tn");
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn check_combined(root: &Path, flags: &[&str]) -> (bool, String) {
    let (ok, stdout, stderr) = check(root, flags);
    (ok, format!("{stdout}\n{stderr}"))
}

const MANIFEST: &str = r#"{ "name": "app", "version": "0.1.0" }"#;

const ACTION_BUILD: &str = "import std.build;\n\
     export function build(write b: build.Context) {\n\
         let glslc = b.system_tool(\"glslc\");\n\
         let schema = b.input_file(\"schema/api.json\");\n\
         b.action(glslc, [schema], [\"generated/types.tn\"], [\"--out\", \"types.tn\"]);\n\
     }\n";

fn action_tree(name: &str, build: &str) -> PathBuf {
    write_tree(
        name,
        &[
            ("app/package.tn.json", MANIFEST),
            ("app/src/main.tn", "function main(): void {}\n"),
            ("app/schema/api.json", "{}\n"),
            ("app/build.tn", build),
        ],
    )
}

#[test]
fn single_action_dump_is_stable_and_keyed() {
    let dir = action_tree("tn_actions_stable", ACTION_BUILD);
    let root = dir.join("app").join("src").join("main.tn");
    let (ok, first, err) = check(&root, &["--emit-build-graph"]);
    assert!(ok, "{first}\n{err}");
    assert!(first.contains("action-graph actions=1"), "{first}");
    assert!(
        first.contains(
            "action 0 package=app@0.1.0 tool=system:glslc execution=host \
             hermeticity=host-dependent inputs=schema/api.json \
             outputs=generated/types.tn args=--out,types.tn env=- key=sha256:"
        ),
        "{first}"
    );
    let (_, second, _) = check(&root, &["--emit-build-graph"]);
    assert_eq!(first, second);
}

#[test]
fn action_key_tracks_input_content() {
    let dir = action_tree("tn_actions_key_content", ACTION_BUILD);
    let root = dir.join("app").join("src").join("main.tn");
    let key_of = |out: &str| -> String {
        out.lines()
            .find(|line| line.contains("key=sha256:"))
            .and_then(|line| line.split("key=").nth(1))
            .map(|key| key.trim().to_string())
            .expect("action key")
    };

    let (ok, first, err) = check(&root, &["--emit-build-graph"]);
    assert!(ok, "{first}\n{err}");
    let original = key_of(&first);

    // Unchanged inputs ⇒ identical key.
    let (_, second, _) = check(&root, &["--emit-build-graph"]);
    assert_eq!(original, key_of(&second));

    // Changed input *content* ⇒ different key.
    std::fs::write(
        dir.join("app").join("schema").join("api.json"),
        "{ \"v\": 2 }\n",
    )
    .expect("rewrite input");
    let (ok, third, err) = check(&root, &["--emit-build-graph"]);
    assert!(ok, "{third}\n{err}");
    assert_ne!(original, key_of(&third), "{third}");
}

#[test]
fn default_package_has_an_empty_action_graph() {
    let dir = write_tree(
        "tn_actions_default",
        &[
            ("app/package.tn.json", MANIFEST),
            ("app/src/main.tn", "function main(): void {}\n"),
        ],
    );
    let (ok, output) = check_combined(
        &dir.join("app").join("src").join("main.tn"),
        &["--emit-build-graph"],
    );
    assert!(ok, "{output}");
    assert!(output.contains("action-graph actions=0"), "{output}");
}

#[test]
fn action_cycle_reports_e4424() {
    let dir = action_tree(
        "tn_actions_cycle",
        "import std.build;\n\
         export function build(write b: build.Context) {\n\
             let glslc = b.system_tool(\"glslc\");\n\
             let generated = b.input_file(\"generated/types.tn\");\n\
             b.action(glslc, [generated], [\"generated/types.tn\"], []);\n\
         }\n",
    );
    let (ok, output) = check_combined(&dir.join("app").join("src").join("main.tn"), &[]);
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4424"), "missing E4424\n{output}");
    assert!(
        output.contains("action dependency cycle"),
        "missing readable chain\n{output}"
    );
}

#[test]
fn duplicate_action_output_reports_e4423() {
    let dir = action_tree(
        "tn_actions_collision",
        "import std.build;\n\
         export function build(write b: build.Context) {\n\
             let glslc = b.system_tool(\"glslc\");\n\
             b.action(glslc, [], [\"generated/types.tn\"], []);\n\
             b.action(glslc, [], [\"generated/types.tn\"], []);\n\
         }\n",
    );
    let (ok, output) = check_combined(&dir.join("app").join("src").join("main.tn"), &[]);
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4423"), "missing E4423\n{output}");
}

#[test]
fn undeclared_env_input_reports_e4421() {
    let dir = action_tree(
        "tn_actions_env",
        "import std.build;\n\
         export function build(write b: build.Context) {\n\
             let glslc = b.system_tool(\"glslc\");\n\
             let sdk = b.env(\"VULKAN_SDK\");\n\
             b.action(glslc, [], [\"types.tn\"], [sdk]);\n\
         }\n",
    );
    let (ok, output) = check_combined(&dir.join("app").join("src").join("main.tn"), &[]);
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4421"), "missing E4421\n{output}");
}

#[test]
fn undeclared_filesystem_input_reports_e4422() {
    let dir = action_tree(
        "tn_actions_file",
        "import std.build;\n\
         export function build(write b: build.Context) {\n\
             let glslc = b.system_tool(\"glslc\");\n\
             let schema = b.input_file(\"schema/api.json\");\n\
             b.action(glslc, [], [\"types.tn\"], [schema]);\n\
         }\n",
    );
    let (ok, output) = check_combined(&dir.join("app").join("src").join("main.tn"), &[]);
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4422"), "missing E4422\n{output}");
}

#[test]
fn check_never_executes_actions() {
    // `glslc` is not installed; if `check` tried to run it the command would
    // fail. A successful check with no generated file proves non-execution.
    let dir = action_tree("tn_actions_check_no_exec", ACTION_BUILD);
    let root = dir.join("app").join("src").join("main.tn");
    let (ok, output) = check_combined(&root, &[]);
    assert!(ok, "check must not execute actions\n{output}");
    assert!(
        !dir.join("app").join("generated").join("types.tn").exists(),
        "check must not write action outputs\n{output}"
    );
}

#[test]
fn generated_root_spelling_lowers_to_a_generated_source() {
    let dir = write_tree(
        "tn_actions_generated_root",
        &[
            ("app/package.tn.json", MANIFEST),
            ("app/src/main.tn", "function main(): void {}\n"),
            ("app/schema/api.json", "{}\n"),
            (
                "app/build.tn",
                "import std.build;\n\
                 export function build(write b: build.Context) {\n\
                     let glslc = b.system_tool(\"glslc\");\n\
                     let schema = b.input_file(\"schema/api.json\");\n\
                     let generated = b.action(glslc, [schema], [\"generated/types.tn\"], []);\n\
                     let game = b.executable(\"game\", b.source(\"src/main.tn\"));\n\
                     game.namespace(\"shaders\", generated.namespace());\n\
                 }\n",
            ),
        ],
    );
    let root = dir.join("app").join("src").join("main.tn");
    let (ok, output) = check_combined(&root, &["--emit-build-graph", "--emit-namespace-roots"]);
    assert!(ok, "{output}");
    // Lowering allocates a generated-source product produced by action 0.
    assert!(output.contains("kind=generated-source"), "{output}");
    // The bound root names that product and is not visible before execution.
    assert!(
        output.contains("name=shaders") && output.contains("provider=generated-source"),
        "{output}"
    );
    assert!(output.contains("validity=not-generated"), "{output}");
}

#[test]
fn require_hermetic_rejects_host_dependent_action() {
    let dir = action_tree("tn_actions_hermetic", ACTION_BUILD);
    let root = dir.join("app").join("src").join("main.tn");
    let (ok, output) = check_combined(&root, &["--require-hermetic"]);
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4428"), "missing E4428\n{output}");
}

#[test]
fn require_hermetic_accepts_build_dependency_tool() {
    let dir = write_tree(
        "tn_actions_build_dep",
        &[
            (
                "app/package.tn.json",
                r#"{ "name": "app", "version": "0.1.0",
                    "buildDependencies": { "shader_tools": { "path": "../shader_tools" } } }"#,
            ),
            ("app/src/main.tn", "function main(): void {}\n"),
            (
                "app/build.tn",
                "import std.build;\n\
                 export function build(write b: build.Context) {\n\
                     let shader_tools = b.build_dependency(\"shader_tools\");\n\
                     let shaderc = shader_tools.tool(\"shaderc\");\n\
                     b.action(shaderc, [], [\"generated/shaders.tn\"], [\"--out\", \"shaders.tn\"]);\n\
                 }\n",
            ),
            (
                "shader_tools/package.tn.json",
                r#"{ "name": "shader_tools", "version": "0.1.0" }"#,
            ),
            (
                "shader_tools/src/lib.tn",
                "export function value(): i32 { return 1; }\n",
            ),
        ],
    );
    let (ok, output) = check_combined(
        &dir.join("app").join("src").join("main.tn"),
        &["--require-hermetic", "--emit-build-graph"],
    );
    assert!(ok, "expected success\n{output}");
    assert!(output.contains("hermeticity=hermetic"), "{output}");
}

// ---- Phase 44 §17 rev 13: dependency actions are opt-in ----------------------

/// Runs `tn build [FLAGS] <file>` and returns `(success, stdout+stderr)`.
fn build_combined(file: &Path, flags: &[&str]) -> (bool, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
    command.arg("build");
    for flag in flags {
        command.arg(flag);
    }
    let output = command.arg(file).output().expect("launch tn");
    (
        output.status.success(),
        format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ),
    )
}

/// `app` depends on `lib` by path; `lib`'s build.tn declares an action whose
/// tool cannot exist, so the test never depends on a host tool being present:
/// not run => E4434, run => E4433 (tool missing).
fn dependency_action_tree(name: &str) -> PathBuf {
    write_tree(
        name,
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
            ("lib/src/lib.tn", "export function f(): i32 { return 1; }\n"),
            (
                "lib/build.tn",
                "import std.build;\n\
                 export function build(write b: build.Context) {\n\
                     let tool = b.system_tool(\"tn-no-such-host-tool\");\n\
                     b.action(tool, [], [\"generated/types.tn\"], []);\n\
                 }\n",
            ),
        ],
    )
}

#[test]
fn dependency_actions_are_not_run_by_default() {
    let dir = dependency_action_tree("tn_actions_dependency_denied");
    let (ok, output) = build_combined(&dir.join("app").join("src").join("main.tn"), &[]);
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4434"), "missing E4434\n{output}");
    assert!(
        !output.contains("E4433"),
        "the dependency's tool must not even be attempted\n{output}"
    );
    assert!(
        output.contains("--allow-dependency-actions"),
        "the note must name the opt-in flag\n{output}"
    );
}

#[test]
fn dependency_actions_run_with_the_opt_in_flag() {
    let dir = dependency_action_tree("tn_actions_dependency_allowed");
    let (ok, output) = build_combined(
        &dir.join("app").join("src").join("main.tn"),
        &["--allow-dependency-actions"],
    );
    // The tool does not exist, so the action is attempted and fails (E4433);
    // the point is that it is no longer refused with E4434.
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4433"), "action not attempted\n{output}");
    assert!(!output.contains("E4434"), "still denied\n{output}");
}

#[test]
fn the_root_packages_own_actions_still_run_by_default() {
    let dir = action_tree(
        "tn_actions_root_runs",
        "import std.build;\n\
         export function build(write b: build.Context) {\n\
             let tool = b.system_tool(\"tn-no-such-host-tool\");\n\
             b.action(tool, [], [\"generated/types.tn\"], []);\n\
         }\n",
    );
    let (ok, output) = build_combined(&dir.join("app").join("src").join("main.tn"), &[]);
    assert!(!ok, "expected failure\n{output}");
    assert!(
        output.contains("E4433"),
        "root action not attempted\n{output}"
    );
    assert!(
        !output.contains("E4434"),
        "root action was denied\n{output}"
    );
}
