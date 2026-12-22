//! Phase 51 rev 60, section 2.45: `File.lock`, `File.try_lock` and `File.unlock` between two handles of
//! one file: shared and exclusive conflicts, release by `unlock` and by closing.
#![cfg(any(windows, unix))]

use std::path::{Path, PathBuf};
use std::process::Command;
use test_support::scratch::Scratch;

const PROGRAM: &str = r#"import std.context;
import std.fs;
import std.fs.OsError;
import std.fs.LockKind;
import alloc.array;
import alloc.string as text;

// The index of an `OsError` arm, `100 + code` for `Other`.
function arm(read e: OsError): i32 {
    match (e) {
        .InvalidOptions => { return 0; },
        .InvalidMode => { return 1; },
        .InvalidPath => { return 2; },
        .NotFound => { return 3; },
        .PermissionDenied => { return 4; },
        .AlreadyExists => { return 5; },
        .NotADirectory => { return 6; },
        .IsADirectory => { return 7; },
        .DirectoryNotEmpty => { return 8; },
        .NoSpace => { return 9; },
        .EscapesRoot => { return 10; },
        .Unsupported => { return 11; },
        .BrokenPipe => { return 12; },
        .Other(code) => { return 100 + code; },
    }
}

function show_unit(read r: Result<void, OsError>): void {
    match (r) {
        Ok(_) => { println(-1); },
        Err(e) => { println(arm(e)); },
    }
}

function show_count(read r: Result<usize, OsError>): void {
    match (r) {
        Ok(n) => { println(n); },
        Err(e) => { println(1000 + arm(e)); },
    }
}

function show_bool(read r: Result<bool, OsError>): void {
    match (r) {
        Ok(b) => { println(b); },
        Err(e) => { println(arm(e)); },
    }
}

function main(ctx: std.context.ProcessContext): void {
    let args = ctx.environment.args();
    let host = std.path.Path.from_text(args.slice()[1].as_slice());
    let root = try ctx.filesystem.open_root(host.as_slice()) else {
        println(-9);
        return;
    };
    let one = try root.open_read("l.txt") else { println(-8); return; };
    let two = try root.open_read("l.txt") else { println(-8); return; };
    show_unit(one.lock(LockKind.ExclusiveLock));
    show_bool(two.try_lock(LockKind.SharedLock));
    show_bool(two.try_lock(LockKind.ExclusiveLock));
    show_unit(one.unlock());
    show_bool(two.try_lock(LockKind.SharedLock));
    show_bool(one.try_lock(LockKind.SharedLock));
    show_bool(one.try_lock(LockKind.ExclusiveLock));
    show_unit(one.unlock());
    show_unit(two.unlock());
    // Releasing with no lock held is not an error.
    show_unit(two.unlock());
    show_bool(one.try_lock(LockKind.ExclusiveLock));
    // Closing releases the lock.
    show_unit(one.close());
    show_bool(two.try_lock(LockKind.ExclusiveLock));
    show_unit(root.close());
}
"#;

fn tn_path() -> PathBuf {
    match std::env::var_os("TN_TEST_TN") {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(env!("CARGO_BIN_EXE_tn")),
    }
}

fn build(scratch: &Path) -> PathBuf {
    let source = scratch.join("fs_lock.tn");
    std::fs::write(&source, PROGRAM).unwrap();
    let exe = scratch.join("fs_lock.exe");
    let out = Command::new(tn_path())
        .current_dir(scratch)
        .arg("build")
        .arg("-o")
        .arg(&exe)
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    exe
}

#[test]
fn whole_file_locks() {
    let s = Scratch::new("os_fs_lock");
    let exe = build(s.path());
    let area = s.path().join("area");
    std::fs::create_dir_all(&area).unwrap();
    std::fs::write(area.join("l.txt"), b"lock").unwrap();
    let out = Command::new(&exe).arg(&area).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(
        out.status.success(),
        "{text}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: Vec<&str> = text.lines().collect();
    let expected = vec![
        "-1",    // one: exclusive
        "false", // two: shared conflicts
        "false", // two: exclusive conflicts
        "-1",    // one: unlock
        "true",  // two: shared
        "true",  // one: shared beside it
        "false", // one: exclusive while two holds shared
        "-1",    // one: unlock
        "-1",    // two: unlock
        "-1",    // two: unlock again
        "true",  // one: exclusive
        "-1",    // one: close
        "true",  // two: exclusive after the close released it
        "-1",    // root.close()
    ];
    assert_eq!(lines, expected, "{text}");
}
