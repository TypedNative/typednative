//! Phase 44 section 22: `tn init` writes a minimal package and never overwrites.

use std::path::Path;
use std::process::Command;

use test_support::scratch::Scratch;

fn tn(cwd: &Path, args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(cwd)
        .args(args)
        .output()
        .expect("launch tn");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn init_creates_a_package_that_builds_and_runs() {
    let scratch = Scratch::new("init_run");
    let (code, out, err) = tn(scratch.path(), &["init", "My.Proj"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(
        out.contains("package.tn.json") && out.contains("main.tn"),
        "{out}"
    );
    let dir = scratch.path().join("My.Proj");
    let manifest = std::fs::read_to_string(dir.join("package.tn.json")).unwrap();
    assert!(manifest.contains("\"name\": \"my-proj\""), "{manifest}");
    assert!(!dir.join("build.tn").exists());
    let (code, out, err) = tn(&dir, &["run", "src/main.tn"]);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(out.trim(), "Hello, TypedNative");
}

#[test]
fn init_lib_creates_a_library_that_checks() {
    let scratch = Scratch::new("init_lib");
    let (code, _, err) = tn(scratch.path(), &["init", "--lib", "libp"]);
    assert_eq!(code, Some(0), "{err}");
    let dir = scratch.path().join("libp");
    assert!(dir.join("src").join("lib.tn").exists());
    assert!(!dir.join("src").join("main.tn").exists());
    let (code, _, err) = tn(&dir, &["check", "src/lib.tn"]);
    assert_eq!(code, Some(0), "{err}");
}

#[test]
fn a_second_init_fails_and_changes_nothing() {
    let scratch = Scratch::new("init_twice");
    assert_eq!(tn(scratch.path(), &["init", "p"]).0, Some(0));
    let manifest = scratch.path().join("p").join("package.tn.json");
    std::fs::write(
        &manifest,
        "{ \"name\": \"edited\", \"version\": \"0.1.0\" }\n",
    )
    .unwrap();
    let (code, _, err) = tn(scratch.path(), &["init", "p"]);
    assert_eq!(code, Some(2));
    assert!(err.contains("does not overwrite"), "{err}");
    assert!(std::fs::read_to_string(&manifest)
        .unwrap()
        .contains("edited"));
}

#[test]
fn an_invalid_derived_name_asks_for_name_and_name_overrides_it() {
    let scratch = Scratch::new("init_name");
    let (code, _, err) = tn(scratch.path(), &["init", "_x"]);
    assert_eq!(code, Some(2));
    assert!(err.contains("--name"), "{err}");
    assert!(
        !scratch.path().join("_x").exists(),
        "nothing is written on a refused name"
    );
    let (code, _, err) = tn(scratch.path(), &["init", "--name", "okname", "_x"]);
    assert_eq!(code, Some(0), "{err}");
    let manifest =
        std::fs::read_to_string(scratch.path().join("_x").join("package.tn.json")).unwrap();
    assert!(manifest.contains("\"name\": \"okname\""), "{manifest}");
}

#[test]
fn init_in_the_current_directory_uses_its_name() {
    let scratch = Scratch::new("init_cwd");
    let dir = scratch.path().join("here");
    std::fs::create_dir_all(&dir).unwrap();
    let (code, _, err) = tn(&dir, &["init"]);
    assert_eq!(code, Some(0), "{err}");
    let manifest = std::fs::read_to_string(dir.join("package.tn.json")).unwrap();
    assert!(manifest.contains("\"name\": \"here\""), "{manifest}");
}
