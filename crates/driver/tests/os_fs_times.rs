//! Phase 51 rev 59, section 2.44: `Dir.set_times` and `Metadata.accessed_ns` end to end, including a
//! time before 1970, leaving one time unchanged, a directory, a missing entry and a link (refused, its
//! target untouched).
#![cfg(any(windows, unix))]

use std::path::{Path, PathBuf};
use std::process::Command;
use test_support::scratch::Scratch;

const PROGRAM: &str = r#"import std.context;
import std.fs;
import std.fs.OsError;
import std.fs.FileTimes;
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

function show_times(read root: std.fs.Dir, read path: string): void {
    match (root.metadata(path)) {
        Ok(m) => {
            println(m.modified_ns);
            println(m.accessed_ns);
        },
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
    let linked = args.len() > 2;
    let accessed: i64? = 1700000000123456700;
    let modified: i64? = 1600000000987654300;
    let neither: i64? = none;
    let earlier: i64? = -86400000000000;
    show_unit(root.set_times("a.txt", FileTimes(accessed, modified)));
    show_times(root, "a.txt");
    // Only the modification time: the access time stays.
    show_unit(root.set_times("a.txt", FileTimes(neither, earlier)));
    show_times(root, "a.txt");
    // Nothing to change.
    show_unit(root.set_times("a.txt", FileTimes(neither, neither)));
    show_unit(root.set_times("sub", FileTimes(accessed, modified)));
    show_times(root, "sub");
    show_unit(root.set_times("missing.txt", FileTimes(accessed, modified)));
    if (linked) {
        show_unit(root.set_times("lnk", FileTimes(accessed, modified)));
    }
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
    let source = scratch.join("fs_times.tn");
    std::fs::write(&source, PROGRAM).unwrap();
    let exe = scratch.join("fs_times.exe");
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
fn set_times_and_the_access_time() {
    let s = Scratch::new("os_fs_times");
    let exe = build(s.path());
    let area = s.path().join("area");
    let elsewhere = s.path().join("elsewhere");
    std::fs::create_dir_all(area.join("sub")).unwrap();
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(area.join("a.txt"), b"a").unwrap();
    let linked = make_dir_link(&area.join("lnk"), &elsewhere);
    let before = std::fs::metadata(&elsewhere).unwrap().modified().unwrap();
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
        "-1",
        "1600000000987654300",
        "1700000000123456700",
        "-1",
        "-86400000000000",
        "1700000000123456700",
        "-1",
        "-1",
        "1600000000987654300",
        "1700000000123456700",
        "3",
    ];
    if linked {
        expected.push("10"); // a link: EscapesRoot
    }
    expected.push("-1");
    assert_eq!(lines, expected, "{text}");
    let m = std::fs::metadata(area.join("a.txt")).unwrap();
    let modified = m.modified().unwrap();
    assert_eq!(
        std::time::UNIX_EPOCH.duration_since(modified).unwrap(),
        std::time::Duration::from_secs(86400)
    );
    // The link target was not touched.
    assert_eq!(
        std::fs::metadata(&elsewhere).unwrap().modified().unwrap(),
        before
    );
}
