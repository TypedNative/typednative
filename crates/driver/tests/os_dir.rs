//! Phase 51 rev 26, section 2.16: the directory operations and the one-shot helpers end to end.
//! A program built from TypedNative opens a scratch directory as its root, creates, lists,
//! inspects, renames and removes entries, reads with a satisfied and an exhausted `ByteLimit`,
//! writes and reads text (including a byte that is not UTF-8), then the test checks both the
//! printed results and the files the program left behind.
//!
//! It runs on Windows and POSIX (design OS-D11: Windows and Linux are enabled); a cross-built
//! test binary reads `TN_TEST_TN` for the compiler's path. A directory's size is host-defined, so
//! only a file's length is compared. The runtime layer itself is covered by
//! `crates/runtime-c/tests/os_files.rs`.

#![cfg(any(windows, unix))]

use std::path::{Path, PathBuf};
use std::process::Command;
use test_support::scratch::Scratch;

const PROGRAM: &str = r#"import std.context;
import std.fs;
import std.fs.OsError;
import std.fs.Dir;
import std.fs.EntryKind;
import std.fs.Metadata;
import std.fs.ReadFileError;
import std.fs.WriteFileError;
import std.path.Path;
import core.io.ByteLimit;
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

function read_error(read e: ReadFileError): i32 {
    match (e) {
        .Open(o) => { return 10 + arm(o); },
        .Read(x) => {
            match (x) {
                .LimitExceeded => { return 20; },
                .Alloc(_) => { return 21; },
                .Source(o) => { return 22 + arm(o); },
            }
        },
    }
}

function text_error(read e: ReadFileError): i32 {
    match (e) {
        .Open(o) => { return 40 + arm(o); },
        .Read(x) => {
            match (x) {
                .LimitExceeded => { return 50; },
                .Alloc(_) => { return 51; },
                .Source(o) => { return 52 + arm(o); },
            }
        },
    }
}

function write_error(read e: WriteFileError): i32 {
    match (e) {
        .Open(o) => { return 60 + arm(o); },
        .Write(w) => {
            match (w) {
                .WriteZero => { return 61; },
                .Source(o) => { return 62 + arm(o); },
            }
        },
    }
}

function show_unit(read r: Result<void, OsError>): void {
    match (r) {
        Ok(_) => { println(-1); },
        Err(e) => { println(arm(e)); },
    }
}

function show_write(read r: Result<void, WriteFileError>): void {
    match (r) {
        Ok(_) => { println(-1); },
        Err(e) => { println(write_error(e)); },
    }
}

function show_meta(read r: Result<Metadata, OsError>): void {
    match (r) {
        Ok(m) => {
            let kind: i32 = match (m.kind) {
                .FileEntry => 1,
                .DirectoryEntry => 2,
                .OtherEntry => 3,
                .LinkEntry => 4,
            };
            println(kind);
            // A directory's size is not part of the contract (0 on Windows, 4096 on ext4).
            if (kind == 1) {
                println(m.len);
            } else {
                println("-");
            }
            println(m.read_only);
        },
        Err(e) => { println(1000 + arm(e)); },
    }
}

function show_read(read r: Result<array.Array<u8>, ReadFileError>): void {
    match (r) {
        Ok(bytes) => { println(bytes.len()); },
        Err(e) => { println(read_error(e)); },
    }
}

function show_text(read r: Result<array.Array<u8>, ReadFileError>): void {
    match (r) {
        Ok(value) => {
            let view = try text.StringSlice.from_utf8(value.slice()) else {
                println(53);
                return;
            };
            let bytes = view.as_bytes();
            println(view.len());
            let write i: usize = 0;
            while (i < view.len()) {
                println(bytes[i]);
                i = i + 1;
            }
        },
        Err(e) => { println(text_error(e)); },
    }
}

function has(read names: array.Array<fs.DirEntry>, read want: Path): bool {
    let write i: usize = 0;
    while (i < names.len()) {
        if (names.slice()[i].name.as_slice().equals(want.as_slice())) {
            return true;
        }
        i = i + 1;
    }
    return false;
}

function p(source: string): Path {
    return Path.from_str(source);
}

function main(ctx: std.context.ProcessContext): void {
    let args = ctx.environment.args();
    let host = Path.from_text(args.slice()[1].as_slice());
    let root = try ctx.filesystem.open_root(host.as_slice()) else {
        println(-9);
        return;
    };
    basics(root);
    contents(root);
    listing(root);
    moves(root);
    removals(root);
    show_unit(root.close());
}

function basics(read root: Dir): void {
    show_unit(root.create_dir("one"));
    show_unit(root.create_dir("one"));
    show_unit(root.create_dir("no/child"));
    show_unit(root.create_dir("../up"));
    show_unit(root.create_dir("/abs"));
    show_unit(root.create_dir(""));
    show_meta(root.metadata("one"));
    show_unit(root.create_dir("one/two"));
}

function contents(read root: Dir): void {
    show_write(root.write_file(p("kept.txt"), p("hello").as_slice().as_bytes()));
    show_write(root.write_file(p("kept.txt"), p("hi").as_slice().as_bytes()));
    show_meta(root.metadata(p("kept.txt").as_slice()));
    show_read(root.read_file(p("kept.txt"), ByteLimit.Unlimited));
    show_read(root.read_file(p("kept.txt"), ByteLimit.Limited(2)));
    show_read(root.read_file(p("kept.txt"), ByteLimit.Limited(1)));
    show_write(root.write_file(p("note.txt"), p("text").as_slice().as_bytes()));
    show_text(root.read_file(p("note.txt"), ByteLimit.Unlimited));
    show_text(root.read_file(p("missing.txt"), ByteLimit.Unlimited));
    let bad = array.Array<u8>.new();
    bad.push(255);
    show_write(root.write_file(p("bad.bin"), bad.slice()));
    show_text(root.read_file(p("bad.bin"), ByteLimit.Unlimited));
    // A directory opened as a file, and a file opened as a directory.
    show_text(root.read_file(p("one"), ByteLimit.Unlimited));
    show_write(root.write_file(p("one"), p("x").as_slice().as_bytes()));
    // The bytes just read are written back.
    let note = try root.read_file(p("note.txt"), ByteLimit.Unlimited) else (let error) {
        println(text_error(error));
        return;
    };
    show_write(root.write_file(p("copy.txt"), note.slice()));
    show_text(root.read_file(p("copy.txt"), ByteLimit.Unlimited));
    // A name outside ASCII exercises the WTF-8 round trip of `read_dir`.
    show_write(root.write_file(p("café-🍰.txt"), p("u").as_slice().as_bytes()));
}

function listing(read root: Dir): void {
    let names = try root.read_dir() else (let error) {
        println(500 + arm(error));
        return;
    };
    println(names.len());
    println(has(names, p("one")));
    println(has(names, p("kept.txt")));
    println(has(names, p("seed.txt")));
    println(has(names, p("café-🍰.txt")));
    println(has(names, p("two")));
}

function moves(read root: Dir): void {
    show_unit(root.rename("kept.txt", p("moved.txt")));
    show_meta(root.metadata(p("kept.txt").as_slice()));
    show_meta(root.metadata(p("moved.txt").as_slice()));
    show_unit(root.rename(p("moved.txt").as_slice(), p("note.txt").as_slice()));
    show_unit(root.rename(p("ghost.txt").as_slice(), p("x.txt").as_slice()));
    show_unit(root.rename(p("../escape").as_slice(), p("x.txt").as_slice()));
    show_unit(root.rename(p("moved.txt").as_slice(), p("one/moved.txt").as_slice()));
    show_meta(root.metadata(p("one/moved.txt").as_slice()));
}

function removals(read root: Dir): void {
    show_unit(root.remove("one/two", .FileOnly));
    show_unit(root.remove("kept.txt", .EmptyDirOnly));
    show_unit(root.remove("one", .EmptyDirOnly));
    show_unit(root.remove("one/two", .EmptyDirOnly));
    show_unit(root.remove("one/moved.txt", .FileOnly));
    show_unit(root.remove("one", .EmptyDirOnly));
    show_unit(root.remove("note.txt", .FileOnly));
    show_unit(root.remove("bad.bin", .FileOnly));
    show_unit(root.remove("kept.txt", .FileOnly));
    show_unit(root.remove("one", .EmptyDirOnly));
}
"#;

fn tn_path() -> PathBuf {
    match std::env::var_os("TN_TEST_TN") {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(env!("CARGO_BIN_EXE_tn")),
    }
}

fn build(scratch: &Path) -> PathBuf {
    let source = scratch.join("dir_probe.tn");
    std::fs::write(&source, PROGRAM).unwrap();
    let exe = scratch.join("dir_probe.exe");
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
fn dir_operations_and_one_shot_helpers_work_end_to_end() {
    let s = Scratch::new("os_dir");
    let exe = build(s.path());
    let area = s.path().join("area");
    std::fs::create_dir_all(area.join("seed")).unwrap();
    std::fs::write(area.join("seed.txt"), b"seed").unwrap();
    let out = Command::new(&exe).arg(&area).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(
        out.status.success(),
        "{text}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: Vec<&str> = text.lines().collect();
    let expected: Vec<&str> = vec![
        // basics
        "-1",    // create_dir one
        "5",     // create_dir one again: AlreadyExists
        "3",     // create_dir no/child: missing parent
        "10",    // create_dir ../up: EscapesRoot
        "2",     // create_dir /abs: InvalidPath
        "2",     // create_dir "": InvalidPath
        "2",     // metadata one: Directory
        "-",     // its length is not compared
        "false", // not read-only
        "-1",    // create_dir one/two
        // contents
        "-1", // write_file kept.txt "hello"
        "-1", // write_file kept.txt "hi" (truncated)
        "1",  // metadata kept.txt: File
        "2",  // its length
        "false", "2",   // read_file unlimited
        "2",   // read_file Limited(2)
        "20",  // read_file Limited(1): LimitExceeded
        "-1",  // write_file note.txt "text"
        "4",   // read_file (as text) note.txt: length
        "116", // 't'
        "101", // 'e'
        "120", // 'x'
        "116", // 't'
        "43",  // read_file (as text) missing.txt: Open(NotFound)
        "-1",  // write_file bad.bin (one 0xFF byte)
        "53",  // read_file (as text) bad.bin: Read(InvalidUtf8)
        "47",  // read_file (as text) one: Open(IsADirectory)
        "67",  // write_file one: Open(IsADirectory)
        "-1",  // write_file copy.txt from the string just read
        "4",   // read_file (as text) copy.txt: length
        "116", "101", "120", "116", "-1", // write_file café-🍰.txt (a non-ASCII name)
        // listing: one, kept.txt, note.txt, bad.bin, copy.txt, café-🍰.txt, seed, seed.txt
        "8", "true",  // one
        "true",  // kept.txt
        "true",  // seed.txt (created by the test)
        "true",  // café-🍰.txt
        "false", // two
        // moves
        "-1",   // rename kept.txt -> moved.txt
        "1003", // metadata kept.txt: NotFound
        "1",    // metadata moved.txt: File
        "2",    // its length
        "false", "5",  // rename moved.txt -> note.txt: AlreadyExists
        "3",  // rename ghost.txt -> x.txt: NotFound
        "10", // rename ../escape: EscapesRoot
        "-1", // rename moved.txt -> one/moved.txt
        "1",  // metadata one/moved.txt: File
        "2", "false", // removals
        "7",     // remove FileOnly one/two: IsADirectory
        "3",     // remove EmptyDirOnly kept.txt: NotFound
        "8",     // remove EmptyDirOnly one: DirectoryNotEmpty
        "-1",    // remove EmptyDirOnly one/two
        "-1",    // remove FileOnly one/moved.txt
        "-1",    // remove EmptyDirOnly one
        "-1",    // remove FileOnly note.txt
        "-1",    // remove FileOnly bad.bin
        "3",     // remove FileOnly kept.txt: already renamed
        "3",     // remove EmptyDirOnly one: gone
        "-1",    // root.close()
    ];
    assert_eq!(lines, expected, "{text}");
    // What the program left on disk: the test's own seed, the copied text and the Unicode name.
    assert_eq!(std::fs::read(area.join("seed.txt")).unwrap(), b"seed");
    assert_eq!(std::fs::read(area.join("copy.txt")).unwrap(), b"text");
    assert_eq!(std::fs::read(area.join("café-🍰.txt")).unwrap(), b"u");
    assert!(area.join("seed").is_dir());
    assert!(!area.join("one").exists());
    assert!(!area.join("note.txt").exists());
    assert!(!area.join("bad.bin").exists());
}
