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

#[test]
fn starter_works_from_nested_directory() {
    let scratch = Scratch::new("init_nested");
    let root = scratch.path().join("demo project");
    let (code, _, err) = tn(scratch.path(), &["init", "demo project"]);
    assert_eq!(code, Some(0), "{err}");
    for name in ["README.md", ".gitignore", "tests/main_test.tn"] {
        assert!(root.join(name).is_file(), "{name}");
    }
    let nested = root.join("src");
    for args in [
        &["check"][..],
        &["fmt"],
        &["lint"],
        &["build", "--release"],
        &["run"],
        &["test"],
    ] {
        let (code, out, err) = tn(&nested, args);
        assert_eq!(code, Some(0), "{args:?}: {out} {err}");
        match args[0] {
            "run" => assert_eq!(out.trim(), "Hello, TypedNative"),
            "test" => assert!(out.contains("1 passed, 0 failed"), "{out}"),
            _ => {}
        }
    }
    let child = nested.join("inner");
    std::fs::create_dir(&child).unwrap();
    std::fs::write(
        child.join("package.tn.json"),
        r#"{"name":"inner","version":"0.1.0"}"#,
    )
    .unwrap();
    assert_eq!(tn(&child, &["check"]).0, Some(2));
    std::fs::write(child.join("other.tn"), "function main(): void {}").unwrap();
    assert_eq!(tn(&child, &["check", "other.tn"]).0, Some(0));
}

#[test]
fn library_can_be_tested_but_not_run_implicitly() {
    let s = Scratch::new("init_lib_test");
    assert_eq!(tn(s.path(), &["init", "--lib", "mathlib"]).0, Some(0));
    let lib = s.path().join("mathlib");
    let (status, out, err) = tn(&lib, &["test"]);
    assert_eq!(status, Some(0), "{out} {err}");
    assert!(out.contains("1 passed, 0 failed"));
    assert_eq!(tn(&lib, &["check"]).0, Some(0));
    let (status, _, err) = tn(&lib, &["run"]);
    assert_eq!(status, Some(2));
    assert!(err.contains("library") && err.contains("tn check"));
    assert!(!err.contains("COMMANDS:"));
}

#[test]
fn init_preserves_user_files_and_minimal_layout() {
    let s = Scratch::new("init_preserve");
    let root = s.path();
    for path in ["README.md", ".gitignore"] {
        std::fs::write(root.join(path), "keep").unwrap();
    }
    assert_eq!(tn(root, &["init", "--name", "demo"]).0, Some(0));
    for path in ["README.md", ".gitignore"] {
        assert_eq!(std::fs::read_to_string(root.join(path)).unwrap(), "keep");
    }
    let tiny = root.join("tiny");
    assert_eq!(tn(root, &["init", "--minimal", "tiny"]).0, Some(0));
    assert_eq!(std::fs::read_dir(&tiny).unwrap().count(), 2);
    assert!(!tiny.join("tests").exists());
    let taken = root.join("taken");
    std::fs::create_dir_all(taken.join("tests")).unwrap();
    std::fs::write(taken.join("tests/main_test.tn"), "old").unwrap();
    assert_eq!(tn(root, &["init", "taken"]).0, Some(2));
    assert!(!taken.join("src").exists());
    assert!(!taken.join("package.tn.json").exists());
    assert_eq!(
        std::fs::read_to_string(taken.join("tests/main_test.tn")).unwrap(),
        "old"
    );
}

#[test]
fn implicit_test_keeps_directive_suites_and_does_not_scan_the_package_tree() {
    let s = Scratch::new("init_directives");
    let root = s.path().join("demo");
    assert_eq!(tn(s.path(), &["init", "--minimal", "demo"]).0, Some(0));
    let tests = root.join("tests");
    std::fs::create_dir(&tests).unwrap();
    std::fs::write(
        tests.join("valid.tn"),
        "//@ run-pass\nfunction main(): void {}\n",
    )
    .unwrap();
    std::fs::write(root.join("unrelated.tn"), "//@ run-pass\ninvalid").unwrap();
    let (status, out, err) = tn(&root.join("src"), &["test"]);
    assert_eq!(status, Some(0), "{out} {err}");
    assert!(out.contains("1 passed, 0 failed"), "{out}");
}

#[test]
fn init_stops_if_the_tests_directory_is_a_file() {
    let s = Scratch::new("init_rollback");
    std::fs::write(s.path().join("tests"), "keep").unwrap();
    let (code, _, err) = tn(s.path(), &["init", "--name", "demo"]);
    assert_eq!(code, Some(2));
    assert!(err.contains("tests"), "{err}");
    for name in ["src", "package.tn.json", "README.md", ".gitignore"] {
        assert!(!s.path().join(name).exists());
    }
    assert_eq!(
        std::fs::read_to_string(s.path().join("tests")).unwrap(),
        "keep"
    );
}

#[test]
fn catalog_is_read_only_and_unknown_or_conflicting_templates_fail_before_writes() {
    let s = Scratch::new("init_templates");
    let (code, out, err) = tn(s.path(), &["init", "--list-templates"]);
    assert_eq!(code, Some(0), "{err}");
    let ids: Vec<_> = out
        .lines()
        .map(|line| {
            let fields: Vec<_> = line.split('\t').collect();
            assert_eq!(fields.len(), 3);
            assert!(fields.iter().all(|x| !x.is_empty()));
            fields[0]
        })
        .collect();
    assert_eq!(ids, ["app", "lib", "cli", "json", "vectors"]);
    for args in [
        &["init", "--template"][..],
        &["init", "x", "--template", "../unknown"],
        &["init", "--lib", "x", "--template", "app"],
        &["init", "--template", "cli", "--template", "json", "x"],
        &["init", "--list-templates", "x"],
    ] {
        assert_eq!(tn(s.path(), args).0, Some(2), "{args:?}");
    }
    assert!(!s.path().join("x").exists());
    assert!(!s.path().join("package.tn.json").exists());
}

#[test]
fn template_sources_are_preflighted_even_for_minimal_projects() {
    let s = Scratch::new("init_collision");
    let src = s.path().join("demo/src");
    std::fs::create_dir_all(&src).unwrap();
    let logic = src.join("logic.tn");
    std::fs::write(&logic, "keep").unwrap();
    let args = ["init", "demo", "--minimal", "--template", "cli"];
    assert_eq!(tn(s.path(), &args).0, Some(2));
    assert_eq!(std::fs::read_to_string(&logic).unwrap(), "keep");
    assert!(!src.join("main.tn").exists());
    assert!(!s.path().join("demo/package.tn.json").exists());
    assert_eq!(
        tn(
            s.path(),
            &["init", "--template", "cli", "--minimal", "tiny"]
        )
        .0,
        Some(0)
    );
    assert!(s.path().join("tiny/src/logic.tn").is_file());
    assert!(!s.path().join("tiny/tests").exists());
    assert_eq!(
        tn(s.path(), &["init", "--template", "lib", "utils"]).0,
        Some(0)
    );
    assert!(s.path().join("utils/src/lib.tn").is_file());
}

#[test]
fn runnable_templates_match_the_published_projects() {
    let s = Scratch::new("init_examples");
    for (id, expected) in [
        ("cli", "Arguments: 0"),
        ("vectors", "position=5,2,1"),
        ("json", "Port: 8080"),
    ] {
        let (code, _, err) = tn(s.path(), &["init", "--template", id, id]);
        assert_eq!(code, Some(0), "{err}");
        let root = s.path().join(id);
        let published = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../manual/projects")
            .join(id);
        for file in [
            "package.tn.json",
            "src/main.tn",
            "src/logic.tn",
            "src/main_test.tn",
        ] {
            assert_eq!(
                std::fs::read_to_string(root.join(file))
                    .unwrap()
                    .replace("\r\n", "\n"),
                std::fs::read_to_string(published.join(file))
                    .unwrap()
                    .replace("\r\n", "\n")
            );
        }
        if id == "cli" {
            let (code, out, err) = tn(
                &root,
                &[
                    "test",
                    "--filter",
                    "main_test::counts_user_arguments",
                    "--exact",
                    "src/main_test.tn",
                ],
            );
            assert_eq!(code, Some(0), "{out} {err}");
            assert!(out.contains("1 passed, 0 failed"));
        }
        for (cmd, output) in [("run", expected), ("test", "1 passed, 0 failed")] {
            let (code, out, err) = tn(&root, &[cmd]);
            assert_eq!(code, Some(0), "{id} {cmd}: {out} {err}");
            assert!(
                out.lines().any(|line| line.trim() == output),
                "{id} {cmd}: {out}"
            );
        }
    }
}
