//! Phase 51 rev 24, section 2.14: `Dir` and `File` end to end. A program built from TypedNative opens
//! a scratch directory as its root, creates, reads, writes, appends, walks `..` and meets every
//! failure the confined scope must report, then the test checks both the printed results and the
//! files the program left behind.
//!
//! The directory link is a junction on Windows and a symlink on POSIX; the test runs on both
//! (design OS-D11: Windows and Linux are enabled). A cross-built test binary reads `TN_TEST_TN`
//! for the compiler's path.
#![cfg(any(windows, unix))]

use std::path::{Path, PathBuf};
use std::process::Command;
use test_support::scratch::Scratch;

const PROGRAM: &str = r#"import std.context;
import std.fs;
import std.fs.Mode;
import std.fs.OsError;
import std.fs.Dir;
import std.fs.File;
import std.path.Path;
import core.io;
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

function show_file(read r: Result<File, OsError>): void {
    match (r) {
        Ok(_) => { println(-1); },
        Err(e) => { println(arm(e)); },
    }
}

function show_dir(read r: Result<Dir, OsError>): void {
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

function show_unit(read r: Result<void, OsError>): void {
    match (r) {
        Ok(_) => { println(-1); },
        Err(e) => { println(arm(e)); },
    }
}

function p(text: string): Path {
    return Path.from_str(text);
}

function main(ctx: std.context.ProcessContext): void {
    let args = ctx.environment.args();
    let host = Path.from_text(args.slice()[1].as_slice());
    let root = try ctx.filesystem.open_root(host.as_slice()) else {
        println(-9);
        return;
    };
    create_and_write(root);
    read_back(root);
    append_only(root);
    truncate(root);
    nested(root);
    failures(root, args);
    show_unit(root.close());
}

function create_and_write(read root: Dir): void {
    let hello = p("hello");
    let f = try root.open(p("a.txt").as_slice(), Mode.Write { writes: .AtCursor, existing: .Truncate, absent: .Create }) else {
        println(-9);
        return;
    };
    show_count(f.write_bytes(hello.as_slice().as_bytes()));
    show_unit(f.flush());
    show_unit(f.sync_data());
    show_unit(f.sync_all());
    show_unit(f.close());
}

function read_back(read root: Dir): void {
    let f = try root.open_read(p("a.txt").as_slice()) else {
        println(-9);
        return;
    };
    let buf = array.Array<u8>.new();
    buf.resize(16, 0);
    show_count(f.read_bytes(write buf.slice_mut()));
    show_count(f.read_bytes(write buf.slice_mut()));
    println(f.position());
    let small = array.Array<u8>.new();
    small.resize(3, 0);
    show_count(f.read_at(1, write small.slice_mut()));
    println(small.slice()[0]);
    println(f.position());
    match (f.len()) {
        Ok(n) => { println(n); },
        Err(_) => { println(-2); },
    }
    // Nothing to make durable on a file opened for reading: both succeed on every target.
    show_unit(f.sync_all());
    show_unit(f.sync_data());
    let hello = p("hello");
    // The file was opened for reading only: the write fails and is not an arm of its own.
    match (f.write_bytes(hello.as_slice().as_bytes())) {
        Ok(_) => { println(-1); },
        Err(_) => { println(-3); },
    }
}

function append_only(read root: Dir): void {
    let f = try root.open(p("log.txt").as_slice(), Mode.Write { writes: .AtEnd, existing: .Keep, absent: .Create }) else {
        println(-9);
        return;
    };
    let ab = p("ab");
    show_count(f.write_bytes(ab.as_slice().as_bytes()));
    show_count(f.write_bytes(ab.as_slice().as_bytes()));
    show_count(f.write_at(0, ab.as_slice().as_bytes()));
}

function truncate(read root: Dir): void {
    let f = try root.open(p("a.txt").as_slice(), Mode.Update { writes: .AtCursor, existing: .Keep, absent: .Fail }) else {
        println(-9);
        return;
    };
    show_unit(f.set_len(2));
    match (f.len()) {
        Ok(n) => { println(n); },
        Err(_) => { println(-2); },
    }
}

function nested(read root: Dir): void {
    let d = try root.open_dir(p("sub").as_slice()) else {
        println(-9);
        return;
    };
    let f = try d.open(p("in.txt").as_slice(), Mode.Write { writes: .AtCursor, existing: .Truncate, absent: .Create }) else {
        println(-9);
        return;
    };
    show_count(f.write_bytes(p("nested").as_slice().as_bytes()));
    show_file(root.open_read(p("sub/../a.txt").as_slice()));
    show_file(root.open_read(p("sub/./in.txt").as_slice()));
    show_file(root.open_read(p("sub//in.txt").as_slice()));
    show_file(root.open_read(p("../outside.txt").as_slice()));
    show_file(root.open_read(p("sub/../../outside.txt").as_slice()));
}

function failures(read root: Dir, read args: array.Array<text.String>): void {
    show_file(root.open_read(p("/abs").as_slice()));
    show_file(root.open_read(p("").as_slice()));
    show_file(root.open_read(p("missing.txt").as_slice()));
    show_file(root.open(p("a.txt").as_slice(), Mode.Write { writes: .AtCursor, existing: .Fail, absent: .Create }));
    show_file(root.open_read(p("sub").as_slice()));
    show_dir(root.open_dir(p("a.txt").as_slice()));
    show_dir(root.open_dir(p("no_dir").as_slice()));
    show_file(root.open(p("a.txt").as_slice(), Mode.Write { writes: .AtCursor, existing: .Fail, absent: .Fail }));
    if (args.len() > 2) {
        show_dir(root.open_dir(Path.from_text(args.slice()[2].as_slice()).as_slice()));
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
    let source = scratch.join("fs_probe.tn");
    std::fs::write(&source, PROGRAM).unwrap();
    let exe = scratch.join("fs_probe.exe");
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
fn dir_and_file_resolve_confine_and_report() {
    let s = Scratch::new("os_fs");
    let exe = build(s.path());
    let area = s.path().join("area");
    std::fs::create_dir_all(area.join("sub")).unwrap();
    std::fs::create_dir_all(s.path().join("elsewhere")).unwrap();
    std::fs::write(s.path().join("outside.txt"), b"x").unwrap();
    // A directory link inside the root that points outside it: a junction on Windows (no
    // privilege), a symlink on POSIX.
    let linked = make_dir_link(&area.join("the_link"), &s.path().join("elsewhere"));
    let mut run = Command::new(&exe);
    run.arg(&area);
    if linked {
        run.arg("the_link");
    }
    let out = run.output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(
        out.status.success(),
        "{text}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: Vec<&str> = text.lines().collect();
    let mut expected: Vec<&str> = vec![
        "5",    // write "hello"
        "-1",   // flush: no user-space buffer, nothing to do
        "-1",   // sync_data
        "-1",   // sync_all
        "-1",   // close
        "5",    // read_bytes: all five bytes
        "0",    // read_bytes: end of file
        "5",    // position
        "3",    // read_at(1, 3 bytes)
        "101",  // 'e'
        "5",    // the positional read left the cursor alone
        "5",    // len
        "-1",   // sync_all on a read-only file
        "-1",   // sync_data on a read-only file
        "-3",   // a write on a file opened for reading fails
        "2",    // append "ab"
        "2",    // append "ab" again
        "1001", // write_at on an append file: InvalidMode (arm 1, shown as 1000 + arm)
        "-1",   // set_len(2)
        "2",    // len after set_len
        "6",    // sub/in.txt written
        "-1",   // sub/../a.txt opens
        "-1",   // sub/./in.txt opens
        "-1",   // sub//in.txt opens
        "10",   // ../outside.txt: EscapesRoot
        "10",   // sub/../../outside.txt: EscapesRoot
        "2",    // /abs: InvalidPath
        "2",    // empty path: InvalidPath
        "3",    // missing file: NotFound
        "5",    // create_new on an existing file: AlreadyExists
        "7",    // a directory opened as a file: IsADirectory
        "6",    // a file opened as a directory: NotADirectory
        "3",    // a missing directory: NotFound
        "0",    // no access requested: InvalidOptions
    ];
    if linked {
        expected.push("10"); // a link: never followed, EscapesRoot
    }
    expected.push("-1"); // root.close()
    assert_eq!(lines, expected, "{text}");
    // The files the program wrote.
    assert_eq!(std::fs::read(area.join("a.txt")).unwrap(), b"he");
    assert_eq!(std::fs::read(area.join("log.txt")).unwrap(), b"abab");
    assert_eq!(
        std::fs::read(area.join("sub").join("in.txt")).unwrap(),
        b"nested"
    );
}

fn make_dir_link(link: &Path, target: &Path) -> bool {
    #[cfg(windows)]
    {
        Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
}
