//! Phase 51 rev 61, section 2.46: `Dir.hard_link`. The host checks that both names reach one file, that
//! removing the first name keeps the file, and that nothing was created outside the root or through a link.
#![cfg(any(windows, unix))]

use std::path::{Path, PathBuf};
use std::process::Command;
use test_support::scratch::Scratch;

const PROGRAM: &str = r#"import std.context;
import std.fs;
import std.fs.OsError;
import std.fs.Removal;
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
    show_unit(root.hard_link("a.txt", "b.txt"));
    show_unit(root.hard_link("a.txt", "b.txt"));
    show_unit(root.hard_link("a.txt", "sub/c.txt"));
    show_unit(root.hard_link("sub", "d"));
    show_unit(root.hard_link("missing.txt", "e"));
    show_unit(root.hard_link("a.txt", "../out.txt"));
    show_unit(root.hard_link("j", "f"));
    show_unit(root.hard_link("j/inside.txt", "g"));
    show_unit(root.remove("a.txt", Removal.FileOnly));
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
    let source = scratch.join("fs_hardlink.tn");
    std::fs::write(&source, PROGRAM).unwrap();
    let exe = scratch.join("fs_hardlink.exe");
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
fn hard_links_share_one_file() {
    let s = Scratch::new("os_fs_hardlink");
    let exe = build(s.path());
    let area = s.path().join("area");
    let elsewhere = s.path().join("elsewhere");
    std::fs::create_dir_all(area.join("sub")).unwrap();
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(area.join("a.txt"), b"hi").unwrap();
    std::fs::write(elsewhere.join("inside.txt"), b"outside").unwrap();
    assert!(
        make_dir_link(&area.join("j"), &elsewhere),
        "cannot create the directory link"
    );
    let out = Command::new(&exe).arg(&area).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(
        out.status.success(),
        "{text}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: Vec<&str> = text.lines().collect();
    let expected = vec![
        "-1", // a.txt -> b.txt
        "5",  // again: AlreadyExists
        "-1", // a.txt -> sub/c.txt
        "7",  // a directory: IsADirectory
        "3",  // a missing source: NotFound
        "10", // a destination above the root: EscapesRoot
        "10", // the link itself: EscapesRoot
        "10", // through the link: EscapesRoot
        "-1", // remove a.txt
        "-1", // root.close()
    ];
    assert_eq!(lines, expected, "{text}");
    // The first name is gone; the other two still reach the file.
    assert!(!area.join("a.txt").exists());
    assert_eq!(std::fs::read(area.join("b.txt")).unwrap(), b"hi");
    assert_eq!(
        std::fs::read(area.join("sub").join("c.txt")).unwrap(),
        b"hi"
    );
    // One file: a write through one name is read through the other.
    std::fs::write(area.join("b.txt"), b"new").unwrap();
    assert_eq!(
        std::fs::read(area.join("sub").join("c.txt")).unwrap(),
        b"new"
    );
    // Nothing was created by the refused calls, inside or outside the root.
    for name in ["d", "e", "f", "g"] {
        assert!(!area.join(name).exists(), "{name} was created");
    }
    assert!(!s.path().join("out.txt").exists());
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 1);
}
