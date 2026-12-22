//! Phase 51 section 2.36: watching a directory end to end. A TypedNative program opens a root, watches a
//! subdirectory recursively, closes the `Dir` it came from (the watcher has its own handle), makes changes through
//! the same root and reads the events back: create, modify, rename (paired), remove, a file in a subdirectory, a
//! bounded wait that times out, a set token, a link-free path rule (`..` and a link are refused), and the watched
//! directory removed (`Overflow`, then `InvalidState`).
//!
//! Windows and Linux are the enabled targets. `TN_TEST_TN` replaces the baked compiler path for a cross-built test
//! binary (`scripts/linux-probe.ps1 -Confinement`).

#![cfg(any(windows, unix))]

use std::path::{Path, PathBuf};
use std::process::Command;
use test_support::scratch::Scratch;

const PROGRAM: &str = r#"import std.context;
import std.fs;
import std.fs.Mode;
import std.fs.Dir;
import std.fs.OsError;
import std.fs.WatchEvent;
import std.fs.WatchError;
import std.fs.WatchOptions;
import std.fs.Watcher;
import core.cancellation.CancelToken;
import std.time.Deadline;
import std.time.Duration;
import std.path.Path;
import alloc.array;
import alloc.string as text;

function arm(read e: OsError): i32 {
    match (e) {
        .InvalidPath => { return 2; },
        .NotFound => { return 3; },
        .EscapesRoot => { return 10; },
        _ => { return 99; },
    }
}

function is_named(read p: Path, name: string): bool {
    let other = Path.from_str(name);
    return p.as_slice().equals(other.as_slice());
}

// The known names this test produces; anything else prints `?`.
function show_path(read p: Path): void {
    if (is_named(p, \"a.txt\")) { print(\"a.txt\"); return; }
    if (is_named(p, \"b.txt\")) { print(\"b.txt\"); return; }
    if (is_named(p, \"sub/deep.txt\")) { print(\"sub/deep.txt\"); return; }
    if (is_named(p, \"sub\")) { print(\"sub\"); return; }
    print(\"?\");
}

// Prints one event: `C name`, `D name`, `M name`, `R old new`, `O`, or the error code (100 timed out,
// 101 cancelled, 102 invalid state, 200 + arm).
function show(read r: Result<WatchEvent, WatchError>): void {
    match (r) {
        Ok(event) => {
            match (event) {
                .Created(p) => { print(\"C \"); show_path(p); println(\"\"); },
                .Removed(p) => { print(\"D \"); show_path(p); println(\"\"); },
                .Modified(p) => { print(\"M \"); show_path(p); println(\"\"); },
                .Renamed(a, b) => { print(\"R \"); show_path(a); print(\" \"); show_path(b); println(\"\"); },
                .Overflow => { println(\"O\"); },
            }
        },
        Err(e) => {
            match (e) {
                .TimedOut => { println(100); },
                .Cancelled => { println(101); },
                .InvalidState => { println(102); },
                .Os(inner) => { println(200 + arm(inner)); },
            }
        },
    }
}

function soon(): Deadline {
    return Deadline.after(Duration(3000000000));
}

// Reads events until one of `kind` arrives (C, D, M, R) and prints it; other kinds in between (a `Modified` after a
// create, for instance) are skipped. Prints `none` if it does not arrive in time.
function expect(write w: Watcher, kind: i32): void {
    while (true) {
        let r = w.next_until(soon());
        let k = match (r) {
            Ok(event) => match (event) {
                .Created(_) => 1,
                .Removed(_) => 2,
                .Modified(_) => 3,
                .Renamed(_, _) => 4,
                .Overflow => 5,
            },
            Err(_) => 0,
        };
        if (k == kind) {
            show(r);
            return;
        }
        if (k == 0) {
            println(\"none\");
            return;
        }
    }
}

function touch(read root: Dir, name: string): void {
    let p = Path.from_str(name);
    let f = try root.open(p.as_slice(), Mode.Write { writes: .AtCursor, existing: .Truncate, absent: .Create }) else (let e) {
        println(200 + arm(e));
        return;
    };
    let _ = f.close();
}

function main(ctx: std.context.ProcessContext): void {
    let args = ctx.environment.args();
    let base = Path.from_text(args.slice()[1].as_slice());
    let root = try ctx.filesystem.open_root(base.as_slice()) else (let e) {
        println(200 + arm(e));
        return;
    };
    let dot = Path.from_str(\"..\");
    match (root.watch(dot.as_slice(), WatchOptions(true))) {
        Ok(_) => { println(-1); },
        Err(e) => { println(arm(e)); },
    }
    let linked = Path.from_str(\"link\");
    match (root.watch(linked.as_slice(), WatchOptions(true))) {
        Ok(_) => { println(-1); },
        Err(e) => { println(arm(e)); },
    }
    let w_path = Path.from_str(\"w\");
    let opened = try root.open_dir(w_path.as_slice()) else (let e) {
        println(200 + arm(e));
        return;
    };
    let w = try root.watch(w_path.as_slice(), WatchOptions.scope(.Recursive)) else (let e) {
        println(200 + arm(e));
        return;
    };
    let _ = opened.close();

    touch(root, \"w/a.txt\");
    expect(write w, 1);
    let a = Path.from_str(\"w/a.txt\");
    let b = Path.from_str(\"w/b.txt\");
    match (root.rename(a.as_slice(), b.as_slice())) {
        Ok(_) => { },
        Err(e) => { println(200 + arm(e)); },
    }
    expect(write w, 4);
    match (root.remove(b.as_slice(), .FileOnly)) {
        Ok(_) => { },
        Err(e) => { println(200 + arm(e)); },
    }
    expect(write w, 2);
    touch(root, \"w/sub/deep.txt\");
    expect(write w, 1);
    let deep = Path.from_str(\"w/sub/deep.txt\");
    let _ = root.remove(deep.as_slice(), .FileOnly);
    expect(write w, 2);

    while (true) {
        match (w.next_until(Deadline.after(Duration(300000000)))) {
            Ok(_) => { },
            Err(_) => { break; },
        }
    }
    show(w.next_until(Deadline.after(Duration(50000000))));
    let token = CancelToken.signaled();
    token.cancel();
    show(w.next_cancellable(token, soon()));

    let sub = Path.from_str(\"w/sub\");
    let _ = root.remove(sub.as_slice(), .EmptyDirOnly);
    let _ = root.remove(w_path.as_slice(), .EmptyDirOnly);
    let write saw_overflow = false;
    while (true) {
        let r = w.next_until(soon());
        match (r) {
            Ok(event) => {
                match (event) {
                    .Overflow => { saw_overflow = true; },
                    _ => { },
                }
            },
            Err(_) => {
                println(saw_overflow);
                show(r);
                break;
            },
        }
    }
    show(w.next_until(Deadline.after(Duration(50000000))));
    match (w.close()) {
        Ok(_) => { println(7); },
        Err(_) => { println(0 - 7); },
    }
}
"#;

fn tn_path() -> PathBuf {
    match std::env::var_os("TN_TEST_TN") {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(env!("CARGO_BIN_EXE_tn")),
    }
}

fn build(scratch: &Path) -> PathBuf {
    let source = scratch.join("watch_probe.tn");
    std::fs::write(&source, PROGRAM.replace("\\\"", "\"")).unwrap();
    let exe = scratch.join("watch_probe.exe");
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
fn a_program_watches_a_directory_through_its_root() {
    let s = Scratch::new("os_watch");
    let exe = build(s.path());
    let tree = s.path().join("tree");
    std::fs::create_dir_all(tree.join("w").join("sub")).unwrap();
    std::fs::create_dir_all(tree.join("outside")).unwrap();
    #[cfg(windows)]
    let linked = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(tree.join("link"))
        .arg(tree.join("outside"))
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(tree.join("outside"), tree.join("link")).is_ok();
    assert!(linked);
    let out = Command::new(&exe).arg(&tree).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(
        out.status.success(),
        "{text}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: Vec<&str> = text.lines().collect();
    let expected: Vec<&str> = vec![
        // `..` as the last component is InvalidPath (2); a link is EscapesRoot (10)
        "2",
        "10",
        // create, rename (paired), remove, a file in a subdirectory and its removal
        "C a.txt",
        "R a.txt b.txt",
        "D b.txt",
        "C sub/deep.txt",
        "D sub/deep.txt",
        // a bounded wait times out (100); a set token cancels (101)
        "100",
        "101",
        // the watched directory is removed: an Overflow came first, then InvalidState (102), and again
        "true",
        "102",
        "102",
        "7",
    ];
    assert_eq!(lines, expected, "{text}");
}
