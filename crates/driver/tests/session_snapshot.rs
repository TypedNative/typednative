//! CR-driver-03: the cross-process session snapshot must not leak state into
//! an unrelated compilation. The program fingerprint (and therefore every
//! per-body cache key) covers this compilation's files only, and the
//! process-local file table is not persisted at all.

mod common;

use common::Tree;
use std::path::Path;
use std::process::Command;

fn build(tree: &Path, incr: &Path) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(tree)
        .env("TN_INCR_DIR", incr)
        .env("TN_INCR_LOG", "1")
        .arg("build")
        .arg("main.tn")
        .arg("-o")
        .arg("main.exe")
        .output()
        .expect("launch tn build");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn unrelated_snapshot_entries_do_not_change_the_program_key() {
    let tree = Tree::new("session_snapshot_key");
    std::fs::write(
        tree.join("main.tn"),
        "function main(): void { print(1); }\n",
    )
    .expect("write source");
    let incr = tree.join("incr");

    let first = build(&tree, &incr);
    assert!(first.contains("incr: miss"), "{first}");

    // Simulate the snapshot a previous `tn test` run would leave: an unrelated
    // fixture in the file table. With the whole table folded into the program
    // fingerprint, the next build computed a different program hash and missed
    // every body.
    let snapshot = incr.join("session.json");
    let json = std::fs::read_to_string(&snapshot).expect("snapshot written");
    let injected = json.replace(
        "\"files\":{}",
        "\"files\":{\"tests/unrelated_fixture.tn\":\"deadbeef\"}",
    );
    assert_ne!(json, injected, "snapshot has no files object: {json}");
    std::fs::write(&snapshot, injected).expect("inject unrelated entry");

    let second = build(&tree, &incr);
    assert!(
        second.contains("incr: hit"),
        "an unrelated snapshot entry changed the cache key: {second}"
    );
}

/// CR-link-02: the cache holds **one** program-level entry, not one per MIR
/// body. A program with several bodies used to write N identical copies of the
/// same generated source, which the second build then read N times.
#[test]
fn a_build_writes_one_program_cache_entry() {
    let tree = Tree::new("program_cache_one_entry");
    std::fs::write(
        tree.join("main.tn"),
        "function a(): i32 { return 1; }\n\
         function b(): i32 { return 2; }\n\
         function c(): i32 { return 3; }\n\
         function main(): void { print(a() + b() + c()); }\n",
    )
    .expect("write source");
    let incr = tree.join("incr");

    let first = build(&tree, &incr);
    assert!(first.contains("incr: miss"), "{first}");

    let mut entries: Vec<String> = std::fs::read_dir(&incr)
        .expect("cache dir")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name != "session.json" && name != ".tn-incr.lock")
        .collect();
    entries.sort();
    // CR-link-08 records the linked file's digest beside the program entry under
    // `<key>x`; the key ends in hex, so the suffix cannot belong to a program key.
    let (markers, programs): (Vec<_>, Vec<_>) =
        entries.iter().partition(|name| name.ends_with('x'));
    assert_eq!(programs.len(), 1, "expected one program entry: {entries:?}");
    assert_eq!(
        markers.len(),
        1,
        "expected one artifact record: {entries:?}"
    );

    let second = build(&tree, &incr);
    assert!(second.contains("incr: hit"), "{second}");
}

#[test]
fn verified_module_rejects_edited_source_replaced_executable_and_wrong_backend() {
    let tree = Tree::new("verified-llvm");
    let source = tree.join("main.tn");
    let cache = tree.join("incr");
    let exe = tree.join("main.exe");
    std::fs::write(&source, "function main(): void { print(1); }\n").unwrap();
    build(&tree, &cache);
    assert!(build(&tree, &cache).contains("verified LLVM module"));
    let entry = std::fs::read_dir(&cache)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| std::fs::read(p).is_ok_and(|v| v.starts_with(b"llvm:")))
        .unwrap();
    std::fs::write(entry, b"c:invalid").unwrap();
    assert!(!build(&tree, &cache).contains("verified LLVM module"));
    std::fs::write(&exe, b"truncated").unwrap();
    assert!(!build(&tree, &cache).contains("verified LLVM module"));
    std::fs::write(&source, "function main(): void { print(2); }\n").unwrap();
    assert!(!build(&tree, &cache).contains("verified LLVM module"));
    let output = Command::new(exe).output().unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "2");
}

#[test]
fn warm_build_preserves_receipts_and_respects_a_reduced_budget() {
    use std::fs;
    let tree = Tree::new("cache_budget");
    let cache = tree.join("incr");
    fs::write(
        tree.join("main.tn"),
        "function main(): void { print(42); }\n",
    )
    .unwrap();
    let run = |budget: u64| {
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .current_dir(&tree)
            .env("TN_INCR_DIR", &cache)
            .env("TN_INCR_MAX_BYTES", budget.to_string())
            .env("TN_INCR_LOG", "1")
            .args(["build", "--backend", "llvm", "main.tn", "-o", "main.exe"])
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(out.status.success(), "{log}");
        log
    };
    assert!(run(4096).contains("incr: miss"));
    let files: Vec<_> = fs::read_dir(&cache)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name() != ".tn-incr.lock")
        .collect();
    assert_eq!(files.len(), 3);
    let past = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(86400);
    for f in &files {
        let file = fs::File::options().write(true).open(f.path()).unwrap();
        file.set_modified(past).unwrap();
    }
    assert!(run(4096).contains("verified LLVM module"));
    for f in &files {
        let meta = fs::metadata(f.path()).unwrap();
        assert_eq!(meta.modified().unwrap(), past);
        assert!(meta.len() <= 64, "a full IR copy was retained");
    }
    run(0);
    assert!(files.iter().all(|e| !e.path().exists()));
    let out = Command::new(tree.join("main.exe")).output().unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "42");
}
