//! Phase 51 rev 54, section 2.39: `write_file` observes the close, `Watcher.close` reports a
//! teardown failure, and a close consumes its handle. The program is built with the
//! fault-injection runtime (`TN_TEST_OS_FAULTS=1`), whose `TN_OS_FAULT_*` variables fail a write
//! before it happens or report a failure after a close that did happen, and whose counters show
//! how many closes ran. Each scenario runs the same executable with different variables.

#![cfg(any(windows, unix))]

use std::path::{Path, PathBuf};
use std::process::Command;
use test_support::scratch::Scratch;

const PROGRAM: &str = r#"import std.context;
import std.fs;
import std.fs.OsError;
import std.fs.Dir;
import std.fs.WatchOptions;
import std.fs.WriteFileError;
import std.path.Path;
import alloc.array;
import alloc.string as text;

extern(C) function tn_os_fault_closes(): i64;
extern(C) function tn_os_fault_watch_closes(): i64;

function arm(read e: OsError): i32 {
    match (e) {
        .NoSpace => { return 9; },
        .Other(code) => { return 100 + code; },
        _ => { return 50; },
    }
}

// -1 for success, 10 + arm for `Open`, 19 for `WriteZero`, 20 + arm for `Write(Source)`.
function write_code(read r: Result<void, WriteFileError>): i32 {
    match (r) {
        Ok(_) => { return 0 - 1; },
        Err(e) => {
            match (e) {
                .Open(o) => { return 10 + arm(o); },
                .Write(w) => {
                    match (w) {
                        .WriteZero => { return 19; },
                        .Source(o) => { return 20 + arm(o); },
                    }
                },
            }
        },
    }
}

function write_once(read root: Dir): void {
    println(write_code(root.write_file("a.txt", Path.from_str("abc").as_slice().as_bytes())));
}

function watch_once(read root: Dir): void {
    let w = try root.watch("sub", WatchOptions(false)) else {
        println(0 - 9);
        return;
    };
    match (w.close()) {
        Ok(_) => { println(0 - 1); },
        Err(e) => { println(arm(e)); },
    }
}

function main(ctx: std.context.ProcessContext): void {
    let args = ctx.environment.args();
    let host = Path.from_text(args.slice()[1].as_slice());
    let root = try ctx.filesystem.open_root(host.as_slice()) else {
        println(0 - 8);
        return;
    };
    let before = tn_os_fault_closes();
    write_once(root);
    println(tn_os_fault_closes() - before);
    let watch_before = tn_os_fault_watch_closes();
    watch_once(root);
    println(tn_os_fault_watch_closes() - watch_before);
}
"#;

fn tn_path() -> PathBuf {
    match std::env::var_os("TN_TEST_TN") {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(env!("CARGO_BIN_EXE_tn")),
    }
}

fn build(scratch: &Path) -> PathBuf {
    let source = scratch.join("close_probe.tn");
    std::fs::write(&source, PROGRAM).unwrap();
    let exe = scratch.join("close_probe.exe");
    let out = Command::new(tn_path())
        .current_dir(scratch)
        .env("TN_TEST_OS_FAULTS", "1")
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

/// Runs the program in a fresh area with the given fault variables and returns its lines and the
/// bytes it left in `a.txt`.
fn run(exe: &Path, area: &Path, faults: &[&str]) -> (Vec<String>, Option<Vec<u8>>) {
    let _ = std::fs::remove_dir_all(area);
    std::fs::create_dir_all(area.join("sub")).unwrap();
    let mut cmd = Command::new(exe);
    cmd.arg(area);
    for name in [
        "TN_OS_FAULT_WRITE",
        "TN_OS_FAULT_CLOSE",
        "TN_OS_FAULT_WATCH_CLOSE",
    ] {
        cmd.env_remove(name);
    }
    for name in faults {
        cmd.env(name, "1");
    }
    let out = cmd.output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(
        out.status.success(),
        "{text}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines = text.lines().map(str::to_string).collect();
    (lines, std::fs::read(area.join("a.txt")).ok())
}

#[test]
fn close_errors_are_reported_once_and_never_repeated() {
    let s = Scratch::new("os_close_errors");
    let exe = build(s.path());
    let area = s.path().join("area");

    // No fault: success, one watcher close, and the number of file closes write_file causes.
    let (clean, bytes) = run(&exe, &area, &[]);
    assert_eq!(clean.len(), 4, "{clean:?}");
    assert_eq!(clean[0], "-1");
    assert_eq!(clean[2], "-1");
    assert_eq!(clean[3], "1");
    assert_eq!(bytes.as_deref(), Some(&b"abc"[..]));
    let closes = clean[1].clone();
    assert!(closes.parse::<i64>().unwrap() >= 1, "{clean:?}");

    // The write succeeds and the close fails: the close error (Other(77)) is the result, the data
    // was written, and the consumed file is not closed again by its drop.
    let (lines, bytes) = run(&exe, &area, &["TN_OS_FAULT_CLOSE"]);
    assert_eq!(lines[0], "197", "{lines:?}");
    assert_eq!(
        lines[1], closes,
        "a failed close must not be repeated: {lines:?}"
    );
    assert_eq!(bytes.as_deref(), Some(&b"abc"[..]));

    // The write fails and the close succeeds: the write error (NoSpace), the close still ran.
    let (lines, _) = run(&exe, &area, &["TN_OS_FAULT_WRITE"]);
    assert_eq!(lines[0], "29", "{lines:?}");
    assert_eq!(lines[1], closes, "{lines:?}");

    // Both fail: the write error wins and the close ran once.
    let (lines, _) = run(&exe, &area, &["TN_OS_FAULT_WRITE", "TN_OS_FAULT_CLOSE"]);
    assert_eq!(lines[0], "29", "{lines:?}");
    assert_eq!(lines[1], closes, "{lines:?}");

    // The watcher's teardown fails: `close` reports it (Other(5)), the resources were released
    // once, and the drop of the consumed watcher does not close it again.
    let (lines, _) = run(&exe, &area, &["TN_OS_FAULT_WATCH_CLOSE"]);
    assert_eq!(lines[2], "105", "{lines:?}");
    assert_eq!(lines[3], "1", "{lines:?}");
}
