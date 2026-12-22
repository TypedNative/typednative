//! Phase 53 section 2.29 and Phase 44 section 23: the build enforces the major bump against a
//! baseline manifest, selected by `--abi-baseline` or by `target.abi_baseline(..)` in `build.tn`.

use std::path::Path;
use std::process::Command;

use test_support::scratch::Scratch;

fn tn(cwd: &Path, args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(cwd)
        .env("TN_INCR_DIR", cwd.join("cache"))
        .args(args)
        .output()
        .expect("launch tn");
    (
        out.status.success(),
        format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

const ADD: &str = "@abi(\"demo.lib\", major = 1)\n\
extern(public) function add(read a: i32, read b: i32): i32 { return a + b; }\n";
const SUB: &str = "@abi(\"demo.lib\", major = 1)\n\
extern(public) function sub(read a: i32, read b: i32): i32 { return a - b; }\n";

fn write(dir: &Path, name: &str, text: &str) {
    let path = dir.join(name);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, text).unwrap();
}

/// Writes `source` and returns the `.tnabi` text `tn check --emit-abi` prints for it.
fn manifest_of(dir: &Path, name: &str, source: &str) -> String {
    write(dir, name, source);
    let (ok, out) = tn(dir, &["check", "--emit-abi", name]);
    assert!(ok, "{out}");
    let start = out.find("abi-manifest").expect("a manifest");
    out[start..].replace("\r\n", "\n").trim_end().to_string() + "\n"
}

fn build_shared(dir: &Path, source: &str, extra: &[&str]) -> (bool, String) {
    let mut args = vec!["build", "--shared"];
    args.extend_from_slice(extra);
    args.extend_from_slice(&[source, "-o", "out.dll"]);
    tn(dir, &args)
}

#[test]
fn an_identical_library_passes_and_a_bumped_major_passes() {
    let s = Scratch::new("abi_baseline_ok");
    let base = manifest_of(s.path(), "lib.tn", ADD);
    write(s.path(), "base.tnabi", &base);
    let (ok, out) = build_shared(s.path(), "lib.tn", &["--abi-baseline", "base.tnabi"]);
    assert!(ok, "{out}");
    write(
        s.path(),
        "next.tn",
        &format!("{ADD}{SUB}").replace("major = 1", "major = 2"),
    );
    let (ok, out) = build_shared(s.path(), "next.tn", &["--abi-baseline", "base.tnabi"]);
    assert!(ok, "a new major is a new contract: {out}");
}

#[test]
fn an_added_a_removed_and_a_changed_member_without_a_bump_are_e5314() {
    let s = Scratch::new("abi_baseline_break");
    let base = manifest_of(s.path(), "lib.tn", ADD);
    write(s.path(), "base.tnabi", &base);
    write(s.path(), "added.tn", &format!("{ADD}{SUB}"));
    let (ok, out) = build_shared(s.path(), "added.tn", &["--abi-baseline", "base.tnabi"]);
    assert!(
        !ok && out.contains("E5314"),
        "an added member is a difference: {out}"
    );
    assert!(
        out.contains("+ fn sub"),
        "the reason names the member: {out}"
    );
    assert!(out.contains("raise `major`"), "the way out is named: {out}");
    write(s.path(), "removed.tn", SUB);
    let (ok, out) = build_shared(s.path(), "removed.tn", &["--abi-baseline", "base.tnabi"]);
    assert!(
        !ok && out.contains("E5314") && out.contains("- fn add"),
        "{out}"
    );
    write(
        s.path(),
        "changed.tn",
        "@abi(\"demo.lib\", major = 1)\nextern(public) function add(read a: i64, read b: i64): i64 { return a + b; }\n",
    );
    let (ok, out) = build_shared(s.path(), "changed.tn", &["--abi-baseline", "base.tnabi"]);
    assert!(!ok && out.contains("E5314"), "{out}");
}

#[test]
fn an_unusable_baseline_is_e5315() {
    let s = Scratch::new("abi_baseline_unusable");
    write(s.path(), "lib.tn", ADD);
    let (ok, out) = build_shared(s.path(), "lib.tn", &["--abi-baseline", "nope.tnabi"]);
    assert!(!ok && out.contains("E5315"), "a missing file: {out}");
    write(s.path(), "junk.tnabi", "not a manifest\n");
    let (ok, out) = build_shared(s.path(), "lib.tn", &["--abi-baseline", "junk.tnabi"]);
    assert!(!ok && out.contains("E5315"), "a corrupt manifest: {out}");
    let other = manifest_of(s.path(), "other.tn", &ADD.replace("demo.lib", "demo.other"));
    write(s.path(), "other.tnabi", &other);
    let (ok, out) = build_shared(s.path(), "lib.tn", &["--abi-baseline", "other.tnabi"]);
    assert!(
        !ok && out.contains("E5315") && out.contains("not comparable"),
        "another family: {out}"
    );
}

#[test]
fn a_check_never_compares_and_says_so() {
    let s = Scratch::new("abi_baseline_check");
    let base = manifest_of(s.path(), "lib.tn", ADD);
    write(s.path(), "base.tnabi", &base);
    write(s.path(), "added.tn", &format!("{ADD}{SUB}"));
    let (ok, out) = tn(
        s.path(),
        &["check", "--abi-baseline", "base.tnabi", "added.tn"],
    );
    assert!(ok, "`tn check` does not enforce the bump: {out}");
    assert!(out.contains("ignored by `tn check`"), "{out}");
}

fn package(s: &Scratch, build_body: &str) {
    write(
        s.path(),
        "package.tn.json",
        "{ \"name\": \"demo\", \"version\": \"0.1.0\" }\n",
    );
    write(
        s.path(),
        "build.tn",
        &format!("export function build(b: build.Context): void {{\n{build_body}}}\n"),
    );
}

#[test]
fn a_declared_baseline_is_enforced_and_the_flag_overrides_it_with_a_warning() {
    let s = Scratch::new("abi_baseline_declared");
    package(
        &s,
        "    let lib = b.library(\"lib\", b.source(\"src/lib.tn\"));\n    lib.abi_baseline(\"abi/base.tnabi\");\n",
    );
    let lib = ADD.replace("demo.lib", "demo");
    write(s.path(), "src/lib.tn", &lib);
    let base = manifest_of(s.path(), "src/lib.tn", &lib);
    write(s.path(), "abi/base.tnabi", &base);
    let (ok, graph) = tn(s.path(), &["check", "--emit-build-graph", "src/lib.tn"]);
    assert!(ok, "{graph}");
    assert!(
        graph.contains("abi-baseline=abi/base.tnabi"),
        "the graph carries it: {graph}"
    );
    let (ok, out) = build_shared(s.path(), "src/lib.tn", &[]);
    assert!(
        ok,
        "an unchanged library passes its declared baseline: {out}"
    );
    let changed = format!("{lib}{}", SUB.replace("demo.lib", "demo"));
    write(s.path(), "src/lib.tn", &changed);
    let (ok, out) = build_shared(s.path(), "src/lib.tn", &[]);
    assert!(
        !ok && out.contains("E5314"),
        "the declaration is enforced: {out}"
    );
    // The flag points at a baseline that already matches the change and overrides the declaration.
    let new_base = manifest_of(s.path(), "src/lib.tn", &changed);
    write(s.path(), "other.tnabi", &new_base);
    let (ok, out) = build_shared(s.path(), "src/lib.tn", &["--abi-baseline", "other.tnabi"]);
    assert!(ok, "the flag wins: {out}");
    assert!(out.contains("W5314"), "and it warns: {out}");
}

#[test]
fn abi_baseline_declaration_errors() {
    let s = Scratch::new("abi_baseline_decl_errors");
    write(
        s.path(),
        "src/lib.tn",
        "export function f(): i32 { return 1; }\n",
    );
    package(
        &s,
        "    let lib = b.library(\"lib\", b.source(\"src/lib.tn\"));\n    lib.abi_baseline(\"../outside.tnabi\");\n",
    );
    let (ok, out) = tn(s.path(), &["check", "src/lib.tn"]);
    assert!(
        !ok && out.contains("E4414"),
        "a path that leaves the package: {out}"
    );
    package(
        &s,
        "    let lib = b.library(\"lib\", b.source(\"src/lib.tn\"));\n    lib.abi_baseline(\"a.tnabi\");\n    lib.abi_baseline(\"b.tnabi\");\n",
    );
    let (ok, out) = tn(s.path(), &["check", "src/lib.tn"]);
    assert!(
        !ok && out.contains("E4432") && out.contains("already declared"),
        "twice: {out}"
    );
    package(
        &s,
        "    let c = b.c.static_library(\"c\");\n    c.add_source_file(\"c/x.c\");\n    c.abi_baseline(\"a.tnabi\");\n",
    );
    let (ok, out) = tn(s.path(), &["check", "src/lib.tn"]);
    assert!(!ok && out.contains("E4432"), "on a C artifact: {out}");
}
