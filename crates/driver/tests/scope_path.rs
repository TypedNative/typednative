//! Phase 44 section 26 and Phase 51 section 2.21: `scope_path` in `build.tn`, and
//! `open_project_root`/`open_scope` in a program.
//!
//! A package declares `app.scope_path("assets", "assets")`; `tn run` hands the program the package
//! root in `TN_PACKAGE_ROOT`, and the program opens the scope and reads a file there. The graph
//! dump carries the table, and the declaration's mistakes are the codes of section 26.
//!
//! Windows and Linux (`open_root`'s gate). `TN_TEST_TN` replaces the baked compiler path for a
//! cross-built test binary (`scripts/linux-probe.ps1 -Confinement`).

#![cfg(any(windows, unix))]

use std::path::{Path, PathBuf};
use std::process::Command;

use test_support::scratch::Scratch;

fn tn_path() -> PathBuf {
    match std::env::var_os("TN_TEST_TN") {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(env!("CARGO_BIN_EXE_tn")),
    }
}

fn tn(cwd: &Path, args: &[&str], env: &[(&str, &str)]) -> (bool, String) {
    let mut command = Command::new(tn_path());
    command
        .current_dir(cwd)
        .env("TN_INCR_DIR", cwd.join("cache"))
        .env_remove("TN_PACKAGE_ROOT");
    for (key, value) in env {
        command.env(key, value);
    }
    let out = command.args(args).output().expect("launch tn");
    (
        out.status.success(),
        format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

fn write(dir: &Path, name: &str, text: &str) {
    let path = dir.join(name);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, text).unwrap();
}

const MAIN: &str = r#"import std.context;
import std.fs;
import std.path.Path;
import alloc.array;

function read_hello(read dir: std.fs.Dir): void {
    let file = try dir.open_read(Path.from_str("hello.txt").as_slice()) else {
        println("no file");
        return;
    };
    let buf = array.Array<u8>.new();
    buf.resize(16, 0);
    match (file.read_bytes(write buf.slice_mut())) {
        Ok(n) => {
            println(n);
            println(buf.slice()[0]);
        },
        Err(_) => { println(-1); },
    }
}

function main(ctx: std.context.ProcessContext): void {
    let assets = try ctx.filesystem.open_scope("assets") else {
        println("no assets");
        return;
    };
    read_hello(assets);
    let root = try ctx.filesystem.open_project_root() else {
        println("no project");
        return;
    };
    let manifest = try root.open_read(Path.from_str("package.tn.json").as_slice()) else {
        println("no manifest");
        return;
    };
    println("project ok");
    // A non-literal name is checked at run time.
    let name: string = "nope";
    let unknown = try ctx.filesystem.open_scope(name) else {
        println("nope: not found");
        return;
    };
    println("nope: found");
}
"#;

fn package(s: &Scratch, build_body: &str) {
    write(
        s.path(),
        "package.tn.json",
        "{ \"name\": \"demo\", \"version\": \"0.1.0\" }\n",
    );
    write(
        s.path(),
        "build.tn",
        &format!("import std.build;\n\nexport function build(write b: build.Context) {{\n{build_body}}}\n"),
    );
    write(s.path(), "src/main.tn", MAIN);
    write(s.path(), "assets/hello.txt", "hello");
}

const APP: &str =
    "    let app = b.executable(\"app\", b.source(\"src/main.tn\"));\n    app.scope_path(\"assets\", \"assets\");\n";

#[test]
fn the_graph_carries_the_declared_scopes_in_call_order() {
    let s = Scratch::new("scope_path_graph");
    package(
        &s,
        &format!("{APP}    app.scope_path(\"data\", \"assets\");\n"),
    );
    let (ok, out) = tn(
        s.path(),
        &["check", "--emit-build-graph", "src/main.tn"],
        &[],
    );
    assert!(ok, "{out}");
    assert!(out.contains("scopes=assets:assets,data:assets"), "{out}");
}

#[test]
fn tn_run_gives_the_program_its_resource_base() {
    let s = Scratch::new("scope_path_run");
    package(&s, APP);
    let (ok, out) = tn(s.path(), &["run", "src/main.tn"], &[]);
    assert!(ok, "{out}");
    let lines: Vec<&str> = out
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    // "hello": 5 bytes, 'h' = 104; the project root opens; an undeclared scope is not found.
    // The compiler's own warnings share the stream; keep the program's lines.
    let expected = ["5", "104", "project ok", "nope: not found"];
    let printed: Vec<&str> = lines.into_iter().filter(|l| expected.contains(l)).collect();
    assert_eq!(printed, expected, "{out}");
}

#[test]
fn without_a_resource_base_a_scope_is_not_found() {
    let s = Scratch::new("scope_path_nobase");
    package(&s, APP);
    // No `TN_PACKAGE_ROOT`, and nothing beside the executable: the base is its directory.
    std::fs::create_dir_all(s.path().join("bin")).unwrap();
    let exe = s.path().join("bin").join("app.exe");
    let (ok, out) = tn(
        s.path(),
        &["build", "-o", exe.to_str().unwrap(), "src/main.tn"],
        &[],
    );
    assert!(ok, "{out}");
    let run = Command::new(&exe)
        .current_dir(s.path())
        .env_remove("TN_PACKAGE_ROOT")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n");
    assert_eq!(text.trim(), "no assets", "{text}");
}

#[test]
fn a_program_run_directly_with_a_base_finds_its_scope() {
    let s = Scratch::new("scope_path_base");
    package(&s, APP);
    let exe = s.path().join("app.exe");
    let (ok, out) = tn(
        s.path(),
        &["build", "-o", exe.to_str().unwrap(), "src/main.tn"],
        &[],
    );
    assert!(ok, "{out}");
    let run = Command::new(&exe)
        .current_dir(std::env::temp_dir())
        .env("TN_PACKAGE_ROOT", s.path())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n");
    assert!(text.starts_with("5\n104\n"), "{text}");
}

fn expect_code(name: &str, body: &str, code: &str, prepare: impl Fn(&Scratch)) {
    let s = Scratch::new(name);
    package(&s, body);
    prepare(&s);
    let (ok, out) = tn(s.path(), &["check", "src/main.tn"], &[]);
    assert!(!ok && out.contains(code), "expected {code}: {out}");
}

#[test]
fn a_scope_declaration_is_validated() {
    expect_code(
        "scope_path_dup",
        &format!("{APP}    app.scope_path(\"assets\", \"assets\");\n"),
        "E4440",
        |_| {},
    );
    expect_code(
        "scope_path_project",
        "    let app = b.executable(\"app\", b.source(\"src/main.tn\"));\n    app.scope_path(\"project\", \"assets\");\n",
        "E4440",
        |_| {},
    );
    expect_code(
        "scope_path_name",
        "    let app = b.executable(\"app\", b.source(\"src/main.tn\"));\n    app.scope_path(\"a b\", \"assets\");\n",
        "E4440",
        |_| {},
    );
    expect_code(
        "scope_path_escape",
        "    let app = b.executable(\"app\", b.source(\"src/main.tn\"));\n    app.scope_path(\"up\", \"../outside\");\n",
        "E4414",
        |_| {},
    );
    expect_code(
        "scope_path_missing",
        "    let app = b.executable(\"app\", b.source(\"src/main.tn\"));\n    app.scope_path(\"gone\", \"nowhere\");\n",
        "E4435",
        |_| {},
    );
    expect_code(
        "scope_path_file",
        "    let app = b.executable(\"app\", b.source(\"src/main.tn\"));\n    app.scope_path(\"file\", \"assets/hello.txt\");\n",
        "E4436",
        |_| {},
    );
    expect_code(
        "scope_path_library",
        "    let lib = b.library(\"lib\", b.source(\"src/main.tn\"));\n    lib.scope_path(\"assets\", \"assets\");\n",
        "E4432",
        |_| {},
    );
}

#[test]
fn editing_a_file_inside_a_scope_does_not_change_the_program() {
    let s = Scratch::new("scope_path_content");
    package(&s, APP);
    let exe = s.path().join("app.exe");
    let args = ["build", "-o", exe.to_str().unwrap(), "src/main.tn"];
    let (ok, out) = tn(s.path(), &args, &[]);
    assert!(ok, "{out}");
    let before = std::fs::read(&exe).unwrap();
    write(s.path(), "assets/hello.txt", "changed contents");
    let (ok, out) = tn(s.path(), &args, &[]);
    assert!(ok, "{out}");
    assert_eq!(before, std::fs::read(&exe).unwrap());
}

#[test]
fn a_literal_scope_name_the_target_does_not_declare_is_e4441() {
    let s = Scratch::new("scope_path_e4441");
    package(&s, APP);
    write(
        s.path(),
        "src/main.tn",
        r#"import std.context;
import std.fs;

function main(ctx: std.context.ProcessContext): void {
    let dir = try ctx.filesystem.open_scope("missing") else {
        println("none");
        return;
    };
    println("found");
}
"#,
    );
    let exe = s.path().join("app.exe");
    let (ok, out) = tn(
        s.path(),
        &["build", "-o", exe.to_str().unwrap(), "src/main.tn"],
        &[],
    );
    assert!(!ok && out.contains("E4441"), "{out}");
}

#[test]
fn tn_check_reports_an_undeclared_literal_scope_too() {
    let s = Scratch::new("scope_path_check_e4441");
    package(&s, APP);
    write(
        s.path(),
        "src/main.tn",
        r#"import std.context;
import std.fs;

function main(ctx: std.context.ProcessContext): void {
    let dir = try ctx.filesystem.open_scope("missing") else {
        println("none");
        return;
    };
    println("found");
}
"#,
    );
    let (ok, out) = tn(s.path(), &["check", "src/main.tn"], &[]);
    assert!(!ok && out.contains("E4441"), "{out}");
    // A declared name checks clean.
    write(
        s.path(),
        "src/main.tn",
        &std::fs::read_to_string(s.path().join("src/main.tn"))
            .unwrap()
            .replace("\"missing\"", "\"assets\""),
    );
    let (ok, out) = tn(s.path(), &["check", "src/main.tn"], &[]);
    assert!(ok, "{out}");
}

fn build_to(s: &Scratch, exe: &Path) {
    let (ok, out) = tn(
        s.path(),
        &["build", "-o", exe.to_str().unwrap(), "src/main.tn"],
        &[],
    );
    assert!(ok, "{out}");
}

#[test]
fn an_installed_program_finds_its_scopes_beside_the_executable() {
    let s = Scratch::new("scope_path_installed");
    package(&s, APP);
    let exe = s.path().join("built.exe");
    build_to(&s, &exe);
    // The "installed" layout: the executable and the scope directories side by side, far from
    // the package and from the working directory.
    let installed = s.path().join("installed");
    write(&installed, "assets/hello.txt", "hi");
    write(&installed, "package.tn.json", "{}");
    let placed = installed.join("app.exe");
    std::fs::copy(&exe, &placed).unwrap();
    let run = Command::new(&placed)
        .current_dir(std::env::temp_dir())
        .env_remove("TN_PACKAGE_ROOT")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n");
    // "hi": 2 bytes, 'h' = 104; the project root is the executable's directory.
    assert!(text.starts_with("2\n104\nproject ok\n"), "{text}");
}

#[test]
fn the_variable_overrides_the_executables_directory() {
    let s = Scratch::new("scope_path_override");
    package(&s, APP);
    let exe = s.path().join("built.exe");
    build_to(&s, &exe);
    let installed = s.path().join("installed");
    write(&installed, "assets/hello.txt", "hi");
    let placed = installed.join("app.exe");
    std::fs::copy(&exe, &placed).unwrap();
    // The package's own `assets/hello.txt` is "hello" (5 bytes); the variable wins over the
    // installed copy ("hi", 2 bytes) beside the executable.
    let run = Command::new(&placed)
        .current_dir(std::env::temp_dir())
        .env("TN_PACKAGE_ROOT", s.path())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n");
    assert!(text.starts_with("5\n104\n"), "{text}");
    // An empty variable is no override.
    let run = Command::new(&placed)
        .current_dir(std::env::temp_dir())
        .env("TN_PACKAGE_ROOT", "")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n");
    assert!(text.starts_with("2\n104\n"), "{text}");
}

// ---- Phase 44 section 27: `install_dir` ----

const INSTALLED: &str =
    "    let app = b.executable(\"app\", b.source(\"src/main.tn\"));\n    app.scope_path(\"assets\", \"assets\");\n    app.install_dir(\"dist\");\n";

fn run_installed(exe: &Path) -> String {
    let run = Command::new(exe)
        .current_dir(std::env::temp_dir())
        .env_remove("TN_PACKAGE_ROOT")
        .output()
        .unwrap();
    String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n")
}

#[test]
fn the_graph_prints_the_install_directory() {
    let s = Scratch::new("install_graph");
    package(&s, INSTALLED);
    let (ok, out) = tn(
        s.path(),
        &["check", "--emit-build-graph", "src/main.tn"],
        &[],
    );
    assert!(ok, "{out}");
    assert!(out.contains("install=dist"), "{out}");
}

#[test]
fn a_build_installs_the_executable_and_its_scopes() {
    let s = Scratch::new("install_build");
    package(&s, INSTALLED);
    write(s.path(), "assets/sub/deep.txt", "deep");
    let exe = s.path().join("app.exe");
    let (ok, out) = tn(
        s.path(),
        &["build", "-o", exe.to_str().unwrap(), "src/main.tn"],
        &[],
    );
    assert!(ok, "{out}");
    let placed = s.path().join("dist").join("app.exe");
    assert!(placed.is_file(), "no installed executable: {out}");
    assert_eq!(
        std::fs::read_to_string(s.path().join("dist/assets/sub/deep.txt")).unwrap(),
        "deep"
    );
    // The installed copy finds its scope beside itself: 5 bytes, 'h'; it has no manifest.
    let text = run_installed(&placed);
    assert!(text.starts_with("5\n104\nno manifest"), "{text}");
}

#[test]
fn a_second_build_replaces_a_changed_file_and_drops_a_deleted_one() {
    let s = Scratch::new("install_replace");
    package(&s, INSTALLED);
    write(s.path(), "assets/old.txt", "old");
    let exe = s.path().join("app.exe");
    let args = ["build", "-o", exe.to_str().unwrap(), "src/main.tn"];
    let (ok, out) = tn(s.path(), &args, &[]);
    assert!(ok, "{out}");
    assert!(s.path().join("dist/assets/old.txt").is_file());
    std::fs::remove_file(s.path().join("assets/old.txt")).unwrap();
    write(s.path(), "assets/hello.txt", "changed contents");
    let (ok, out) = tn(s.path(), &args, &[]);
    assert!(ok, "{out}");
    assert!(!s.path().join("dist/assets/old.txt").exists());
    let text = run_installed(&s.path().join("dist").join("app.exe"));
    assert!(text.starts_with("16\n99\n"), "{text}"); // "changed contents": 16 bytes, 'c' = 99
}

#[test]
fn check_and_run_install_nothing() {
    let s = Scratch::new("install_check_run");
    package(&s, INSTALLED);
    let (ok, out) = tn(s.path(), &["check", "src/main.tn"], &[]);
    assert!(ok, "{out}");
    assert!(!s.path().join("dist").exists(), "check installed");
    let (ok, out) = tn(s.path(), &["run", "src/main.tn"], &[]);
    assert!(ok, "{out}");
    assert!(!s.path().join("dist").exists(), "run installed");
}

#[cfg(unix)]
#[test]
fn a_link_inside_a_scope_is_not_copied() {
    let s = Scratch::new("install_link");
    package(&s, INSTALLED);
    std::os::unix::fs::symlink("/etc/hostname", s.path().join("assets/link.txt")).unwrap();
    let exe = s.path().join("app.exe");
    let (ok, out) = tn(
        s.path(),
        &["build", "-o", exe.to_str().unwrap(), "src/main.tn"],
        &[],
    );
    assert!(ok, "{out}");
    assert!(s.path().join("dist/assets/hello.txt").is_file());
    assert!(std::fs::symlink_metadata(s.path().join("dist/assets/link.txt")).is_err());
}

#[test]
fn an_install_declaration_is_validated() {
    let one = "    let app = b.executable(\"app\", b.source(\"src/main.tn\"));\n";
    expect_code(
        "install_twice",
        &format!("{one}    app.install_dir(\"a\");\n    app.install_dir(\"b\");\n"),
        "E4432",
        |_| {},
    );
    expect_code(
        "install_library",
        "    let lib = b.library(\"lib\", b.source(\"src/main.tn\"));\n    lib.install_dir(\"dist\");\n",
        "E4432",
        |_| {},
    );
    expect_code(
        "install_escape",
        &format!("{one}    app.install_dir(\"../out\");\n"),
        "E4414",
        |_| {},
    );
    // The install directory equals, contains, lies inside a scope, or a scope is the root.
    for (name, install) in [
        ("install_equal", "assets"),
        ("install_inside", "assets/out"),
        ("install_root", "."),
    ] {
        expect_code(
            name,
            &format!("{one}    app.scope_path(\"assets\", \"assets\");\n    app.install_dir(\"{install}\");\n"),
            "E4442",
            |_| {},
        );
    }
    expect_code(
        "install_contains",
        &format!("{one}    app.scope_path(\"deep\", \"assets/sub\");\n    app.install_dir(\"assets\");\n"),
        "E4442",
        |s| write(s.path(), "assets/sub/x.txt", "x"),
    );
    expect_code(
        "install_scope_dot",
        &format!("{one}    app.scope_path(\"all\", \".\");\n    app.install_dir(\"dist\");\n"),
        "E4442",
        |_| {},
    );
}

#[test]
fn imported_literal_scopes_are_checked_against_the_owning_target() {
    let s = Scratch::new("scope_path_imported_literal");
    package(&s, APP);
    write(
        s.path(),
        "src/main.tn",
        r#"import std.context;
import demo.helper;

function main(ctx: std.context.ProcessContext): void {
    helper.open(ctx.filesystem);
}
"#,
    );
    let helper = r#"import std.fs;

export function open(read fs: std.fs.FileSystemAuthority): void {
    let dir = try fs.open_scope("missing") else { return; };
    println("found");
}
"#;
    write(s.path(), "src/helper.tn", helper);
    let exe = s.path().join("app.exe");
    let (built, build_out) = tn(
        s.path(),
        &["build", "-o", exe.to_str().unwrap(), "src/main.tn"],
        &[],
    );
    assert!(!built && build_out.contains("E4441"), "{build_out}");
    for flags in [vec![], vec!["--emit-tokens", "--emit-resolution"]] {
        let mut args = vec!["check"];
        args.extend(flags);
        args.push("src/main.tn");
        let (checked, check_out) = tn(s.path(), &args, &[]);
        assert!(!checked && check_out.contains("E4441"), "{check_out}");
    }

    write(
        s.path(),
        "src/helper.tn",
        &helper.replace("\"missing\"", "\"assets\""),
    );
    let (checked, check_out) = tn(
        s.path(),
        &["check", "--emit-tokens", "--emit-mir", "src/main.tn"],
        &[],
    );
    assert!(checked, "{check_out}");
    assert_eq!(
        check_out.matches("Keyword(Import)").count(),
        2,
        "{check_out}"
    );
    assert!(check_out.contains("fn main("), "{check_out}");
    build_to(&s, &exe);
}

#[test]
fn imported_dynamic_scopes_keep_the_analysis_check_path_and_dumps() {
    let s = Scratch::new("scope_path_imported_dynamic");
    package(&s, APP);
    write(
        s.path(),
        "src/main.tn",
        r#"import std.context;
import demo.helper;

function main(ctx: std.context.ProcessContext): void {
    helper.open(ctx.filesystem, "missing");
}
"#,
    );
    write(
        s.path(),
        "src/helper.tn",
        r#"import std.fs;

export function open(read fs: std.fs.FileSystemAuthority, read name: string): void {
    let dir = try fs.open_scope(name) else { return; };
    println("found");
}
"#,
    );
    let (checked, out) = tn(
        s.path(),
        &["check", "--emit-tokens", "--emit-mir", "src/main.tn"],
        &[("TN_F0B_TRACE", "1")],
    );
    assert!(checked, "{out}");
    assert!(
        out.contains("f0b: check/lint front end ran through analysis::Project"),
        "{out}"
    );
    assert_eq!(out.matches("Keyword(Import)").count(), 2, "{out}");
    assert!(out.contains("fn main("), "{out}");
}
