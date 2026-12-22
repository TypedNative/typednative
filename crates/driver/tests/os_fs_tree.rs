//! Phase 51 rev 57, section 2.42: `Dir.create_dir_all`, `Dir.remove_all` and `Dir.copy_file` end to
//! end. The host lays out a tree (with a directory link into a directory outside the root, a junction
//! on Windows and a symlink on POSIX), the program runs the three operations and prints each result,
//! and the test checks the printed arms and what is left on disk: in particular that `remove_all`
//! removed the link and never what it points at.
#![cfg(any(windows, unix))]

use std::path::{Path, PathBuf};
use std::process::Command;
use test_support::scratch::Scratch;

const PROGRAM: &str = r#"import std.context;
import std.fs;
import std.fs.OsError;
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

function main(ctx: std.context.ProcessContext): void {
    let args = ctx.environment.args();
    let host = std.path.Path.from_text(args.slice()[1].as_slice());
    let root = try ctx.filesystem.open_root(host.as_slice()) else {
        println(-9);
        return;
    };
    let linked = args.len() > 2;

    // create_dir_all
    show_unit(root.create_dir_all("a/b/c"));
    show_unit(root.create_dir_all("a/b/c"));
    show_unit(root.create_dir_all("a/./b/../b/d"));
    let hello = std.path.Path.from_str("hello world");
    match (root.write_file("src.txt", hello.as_slice().as_bytes())) {
        Ok(_) => { },
        Err(_) => { println(-8); },
    }
    show_unit(root.create_dir_all("src.txt"));
    show_unit(root.create_dir_all("src.txt/x"));
    show_unit(root.create_dir_all(""));
    show_unit(root.create_dir_all("../out"));
    if (linked) {
        show_unit(root.create_dir_all("lnk/x"));
    }

    // copy_file
    show_count(root.copy_file("src.txt", "a/b/dst.txt"));
    show_count(root.copy_file("src.txt", "long.txt"));
    show_count(root.copy_file("src.txt", "src.txt"));
    show_count(root.copy_file("a", "x.txt"));
    show_count(root.copy_file("missing.txt", "x.txt"));

    // remove_all
    show_unit(root.remove_all("t"));
    show_unit(root.remove_all("t"));
    show_unit(root.remove_all("."));
    show_unit(root.remove_all("a/.."));
    show_unit(root.remove_all(""));
    show_unit(root.remove_all("a/b/dst.txt"));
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
    let source = scratch.join("fs_tree.tn");
    std::fs::write(&source, PROGRAM).unwrap();
    let exe = scratch.join("fs_tree.exe");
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

#[test]
fn create_dir_all_remove_all_and_copy_file() {
    let s = Scratch::new("os_fs_tree");
    let exe = build(s.path());
    let area = s.path().join("area");
    let elsewhere = s.path().join("elsewhere");
    std::fs::create_dir_all(area.join("t").join("x").join("y")).unwrap();
    std::fs::create_dir_all(area.join("t").join("z")).unwrap();
    std::fs::write(area.join("t").join("x").join("y").join("f.txt"), b"f").unwrap();
    std::fs::write(area.join("t").join("top.txt"), b"top").unwrap();
    std::fs::write(area.join("long.txt"), b"0123456789abcdefXYZ").unwrap();
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("keep.txt"), b"keep").unwrap();
    // A link inside the tree to be removed, and one at the root for create_dir_all.
    let inner = make_dir_link(&area.join("t").join("lnk"), &elsewhere);
    let outer = make_dir_link(&area.join("lnk"), &elsewhere);
    let linked = inner && outer;
    let mut run = Command::new(&exe);
    run.arg(&area);
    if linked {
        run.arg("linked");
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
        "-1", // create_dir_all a/b/c
        "-1", // again: an existing directory is not an error
        "-1", // a/./b/../b/d
        "5",  // src.txt exists as a file: AlreadyExists
        "6",  // src.txt/x: a file before the end is NotADirectory
        "2",  // empty path: InvalidPath
        "10", // ../out: EscapesRoot
    ];
    if linked {
        expected.push("10"); // lnk/x: a link is EscapesRoot
    }
    expected.extend([
        "11",   // copy_file src.txt -> a/b/dst.txt
        "11",   // onto a longer file: overwritten and cut to 11
        "11",   // onto itself: unchanged
        "1007", // a directory source: IsADirectory
        "1003", // a missing source: NotFound
        "-1",   // remove_all t
        "3",    // again: NotFound
        "2",    // .: InvalidPath
        "2",    // a/..: InvalidPath
        "2",    // empty: InvalidPath
        "-1",   // remove_all on a file
        "-1",   // root.close()
    ]);
    assert_eq!(lines, expected, "{text}");
    assert!(area.join("a").join("b").join("c").is_dir());
    assert!(area.join("a").join("b").join("d").is_dir());
    assert!(!area.join("out").exists() && !s.path().join("out").exists());
    assert!(!area.join("a").join("b").join("dst.txt").exists());
    assert_eq!(
        std::fs::read(area.join("long.txt")).unwrap(),
        b"hello world"
    );
    assert_eq!(std::fs::read(area.join("src.txt")).unwrap(), b"hello world");
    assert!(!area.join("t").exists(), "remove_all left the tree");
    // The link was removed, not followed.
    assert_eq!(std::fs::read(elsewhere.join("keep.txt")).unwrap(), b"keep");
}
