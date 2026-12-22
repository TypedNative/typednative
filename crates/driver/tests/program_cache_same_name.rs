//! CR-link-08: the default output of `tn run` is `<stem>.exe` in the working
//! directory, so two programs with the same file name share one path. A program
//! cache hit used to execute whatever file was there; the hit now also requires
//! the file to be the artifact recorded for that program.

use std::path::Path;
use std::process::Command;

fn run(cwd: &Path, cache: &Path, src: &Path) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(cwd)
        .env("TN_INCR_DIR", cache)
        .arg("run")
        .arg(src)
        .output()
        .expect("run tn run");
    assert!(
        out.status.success(),
        "tn run failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn two_same_named_programs_never_run_each_other() {
    if Command::new("clang").arg("--version").output().is_err() {
        eprintln!("skipped: clang is required");
        return;
    }
    let root = test_support::scratch::Scratch::new("tn_same_name");
    let (a, b, cwd, cache) = (
        root.join("a"),
        root.join("b"),
        root.join("cwd"),
        root.join("cache"),
    );
    for dir in [&a, &b, &cwd, &cache] {
        std::fs::create_dir_all(dir).expect("scratch directory");
    }
    let (pa, pb) = (a.join("prog.tn"), b.join("prog.tn"));
    std::fs::write(&pa, "function main(): void { print(1); }\n").unwrap();
    std::fs::write(&pb, "function main(): void { print(2); }\n").unwrap();
    // Alternating hits the stale-file path: each run finds the other's `prog.exe`.
    for expected in ["1", "2", "1", "2"] {
        let src = if expected == "1" { &pa } else { &pb };
        assert_eq!(run(&cwd, &cache, src), expected);
    }
    let _ = std::fs::remove_dir_all(&root);
}
