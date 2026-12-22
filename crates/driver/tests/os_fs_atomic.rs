//! Phase 51 rev 58, section 2.43: `Dir.replace`, `Dir.sync`, `Dir.create_temp` and
//! `Dir.write_file_atomic` end to end. The program prints each result and the test checks the printed
//! arms and the files left on disk, in particular that no temporary file of an atomic write survives,
//! failed attempts included.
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

function bytes_of(read s: string): std.path.Path {
    return std.path.Path.from_str(s);
}

function main(ctx: std.context.ProcessContext): void {
    let args = ctx.environment.args();
    let host = std.path.Path.from_text(args.slice()[1].as_slice());
    let root = try ctx.filesystem.open_root(host.as_slice()) else {
        println(-9);
        return;
    };
    let linked = args.len() > 2;
    let fresh = bytes_of("new content");
    let short = bytes_of("x");

    // write_file_atomic
    show_unit(root.write_file_atomic("a.txt", fresh.as_slice().as_bytes()));
    show_unit(root.write_file_atomic("sub/b.txt", short.as_slice().as_bytes()));
    show_unit(root.write_file_atomic("missing/c.txt", short.as_slice().as_bytes()));
    show_unit(root.write_file_atomic("sub", short.as_slice().as_bytes()));
    show_unit(root.write_file_atomic("", short.as_slice().as_bytes()));
    show_unit(root.write_file_atomic("sub/", short.as_slice().as_bytes()));
    show_unit(root.write_file_atomic(".", short.as_slice().as_bytes()));
    if (linked) {
        show_unit(root.write_file_atomic("lnk/c.txt", short.as_slice().as_bytes()));
    }

    // replace
    show_unit(root.replace("x.txt", "y.txt"));
    show_unit(root.replace("y.txt", "fresh.txt"));
    show_unit(root.replace("sub", "z"));
    show_unit(root.replace("a.txt", "sub"));
    show_unit(root.replace("missing.txt", "q.txt"));

    // sync
    show_unit(root.sync());

    // create_temp
    let one = try root.create_temp("tmp-") else (let e) {
        println(arm(e));
        return;
    };
    let two = try root.create_temp("sub/tmp-") else (let e) {
        println(arm(e));
        return;
    };
    println(one.path.len());
    println(two.path.len());
    show_count(one.file.write_bytes(short.as_slice().as_bytes()));
    println(one.path.as_slice().equals(two.path.as_slice()));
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
    let source = scratch.join("fs_atomic.tn");
    std::fs::write(&source, PROGRAM).unwrap();
    let exe = scratch.join("fs_atomic.exe");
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
fn write_file_atomic_replace_sync_and_create_temp() {
    let s = Scratch::new("os_fs_atomic");
    let exe = build(s.path());
    let area = s.path().join("area");
    let elsewhere = s.path().join("elsewhere");
    std::fs::create_dir_all(area.join("sub")).unwrap();
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(area.join("a.txt"), b"old").unwrap();
    std::fs::write(area.join("x.txt"), b"from x").unwrap();
    std::fs::write(area.join("y.txt"), b"from y").unwrap();
    let linked = make_dir_link(&area.join("lnk"), &elsewhere);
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
        "-1", // write_file_atomic a.txt
        "-1", // sub/b.txt
        "3",  // missing/c.txt: NotFound
        "7",  // onto a directory: IsADirectory
        "2",  // empty: InvalidPath
        "2",  // sub/: InvalidPath
        "2",  // .: InvalidPath
    ];
    if linked {
        expected.push("10"); // lnk/c.txt: EscapesRoot
    }
    expected.extend([
        "-1", // replace x.txt onto an existing y.txt
        "-1", // replace y.txt onto a missing name
        "7",  // a directory source: IsADirectory
        "7",  // a directory destination: IsADirectory
        "3",  // a missing source: NotFound
        "-1", // root.sync()
        "20", // tmp- plus sixteen digits
        "24", // sub/tmp- plus sixteen digits
        "1",  // one byte written to the first temporary file
        "false", "-1", // root.close()
    ]);
    assert_eq!(lines, expected, "{text}");
    assert_eq!(std::fs::read(area.join("a.txt")).unwrap(), b"new content");
    assert_eq!(std::fs::read(area.join("sub").join("b.txt")).unwrap(), b"x");
    assert_eq!(std::fs::read(area.join("fresh.txt")).unwrap(), b"from x");
    assert!(!area.join("x.txt").exists() && !area.join("y.txt").exists());
    assert!(!elsewhere.join("c.txt").exists());
    // No temporary file of write_file_atomic is left behind, failed attempts included.
    let names = |dir: &Path| -> Vec<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    };
    let top = names(&area);
    let below = names(&area.join("sub"));
    assert!(
        top.iter().chain(below.iter()).all(|n| !n.contains(".tmp-")),
        "{top:?} {below:?}"
    );
    let temps: Vec<&String> = top.iter().filter(|n| n.starts_with("tmp-")).collect();
    assert_eq!(temps.len(), 1, "{top:?}");
    assert!(temps[0][4..].chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(std::fs::read(area.join(temps[0])).unwrap(), b"x");
    assert_eq!(
        below.iter().filter(|n| n.starts_with("tmp-")).count(),
        1,
        "{below:?}"
    );
}
