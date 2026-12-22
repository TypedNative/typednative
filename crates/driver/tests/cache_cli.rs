use std::{fs, path::Path, process::Command};
use test_support::scratch::Scratch;

fn command(root: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
    cmd.current_dir(root)
        .arg("cache")
        .env_remove("TN_INCR_DIR")
        .env_remove("TN_TARGET_DIR")
        .env("TN_INCR_MAX_BYTES", "4096");
    cmd
}

fn run(cmd: &mut Command) -> String {
    let result = cmd.output().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap()
}

#[test]
fn missing_cache_and_invalid_arguments_never_create_or_remove_files() {
    let temp = Scratch::new("cache_missing");
    for args in [&["stats"][..], &["clean", "--dry-run"], &["clean"]] {
        assert!(run(command(&temp).args(args)).contains("0 entries"));
    }
    assert!(!temp.join("target").exists());
    for args in [&["clean", "--all"][..], &["clean", "."], &["bogus"], &[]] {
        assert_eq!(
            command(&temp).args(args).output().unwrap().status.code(),
            Some(2)
        );
    }
}

#[test]
fn dry_run_counts_unique_objects_and_clean_only_removes_managed_files() {
    let root = Scratch::new("cache_preview");
    let dir = root.join("custom");
    let key = format!("---O0-cabc-llvmgp{:064x}", 1);
    let object = dir.join(format!("native-{:064x}.{:064x}.6.o", 2, 3));
    let alias = dir.join(format!("native-{:064x}.{:064x}.6.o", 4, 3));
    fs::create_dir_all(dir.join("actions")).unwrap();
    fs::write(dir.join("actions/keep"), "keep").unwrap();
    fs::write(dir.join("session.json"), r#"{"files":{},"generations":[]}"#).unwrap();
    fs::write(dir.join(&key), "llvm:1").unwrap();
    fs::write(dir.join(format!("{key}x")), [0; 64]).unwrap();
    fs::write(&object, "object").unwrap();
    fs::hard_link(&object, &alias).unwrap();
    fs::write(dir.join(format!("{key}.bak")), "keep").unwrap();
    fs::write(dir.join("notes"), "keep").unwrap();
    let invoke = |args: &[&str]| {
        run(command(&root)
            .env("TN_TARGET_DIR", "elsewhere")
            .env("TN_INCR_DIR", "custom")
            .args(args))
    };
    let text = invoke(&["stats"]);
    assert!(text.contains("3 entries, 5 files"), "{text}");
    assert!(text.contains("Native objects: 1"));
    assert!(text.contains("Stored: 105 bytes"), "{text}");
    assert!(text.contains("Limit: 4096 bytes"));
    assert!(text.contains("Deduplicated: 6 bytes"));
    assert!(invoke(&["clean", "--dry-run"]).contains("Would remove: 3 entries"));
    assert!(object.exists() && alias.exists());
    assert!(!dir.join(".tn-incr.lock").exists());
    assert!(invoke(&["clean"]).contains("Removed: 3 entries"));
    assert!(!object.exists() && !alias.exists());
    assert!(!dir.join(&key).exists());
    assert!(dir.join("actions/keep").exists());
    assert!(dir.join(format!("{key}.bak")).exists());
    assert!(dir.join("notes").exists());
    assert!(invoke(&["stats"]).contains("Stored: 0 bytes"));
    assert!(!root.join("elsewhere").exists());
}

#[test]
fn target_override_resolves_a_relative_path_and_protects_foreign_session() {
    let root = Scratch::new("cache_target");
    let dir = root.join("custom/tn_incr");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("session.json"), "foreign").unwrap();
    fs::write(dir.join(format!("native-{:064x}.4.o", 1)), b"test").unwrap();
    let text = run(command(&root).env("TN_TARGET_DIR", "custom").arg("clean"));
    assert!(text.contains("Removed: 1 entries"), "{text}");
    assert_eq!(fs::read(dir.join("session.json")).unwrap(), b"foreign");
}

#[cfg(unix)]
#[test]
fn clean_refuses_a_symlinked_cache_root() {
    let root = Scratch::new("cache_symlink");
    let file = root.join(format!("native-{:064x}.3.o", 0));
    fs::write(&file, "obj").unwrap();
    std::os::unix::fs::symlink(root.path(), root.join("link")).unwrap();
    let output = command(&root)
        .env("TN_INCR_DIR", "link")
        .arg("clean")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(file.exists());
}
