//! Phase 51 rev 63, section 2.48: `std.os.unix.DirUnix.open_with_permissions`. On a POSIX target a file
//! the call creates starts with the given permission set and an existing file keeps its own; on Windows
//! the call answers `Unsupported` and creates nothing.
#![cfg(any(windows, unix))]

use std::path::{Path, PathBuf};
use std::process::Command;
use test_support::scratch::Scratch;

const PROGRAM: &str = r#"import std.context;
import std.fs;
import std.fs.OsError;
import std.fs.Mode;
import std.os.unix.DirUnix;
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

function show_open(move r: Result<fs.File, OsError>): void {
    let f = try r else (let e) {
        println(arm(e));
        return;
    };
    match (f.close()) {
        Ok(_) => { println(-1); },
        Err(e) => { println(200 + arm(e)); },
    }
}

function main(ctx: std.context.ProcessContext): void {
    let args = ctx.environment.args();
    let host = std.path.Path.from_text(args.slice()[1].as_slice());
    let root = try ctx.filesystem.open_root(host.as_slice()) else {
        println(-9);
        return;
    };
    // 0o600: a new private file.
    show_open(root.open_with_permissions("secret.txt", Mode.Write { writes: .AtCursor, existing: .Fail, absent: .Create }, 384));
    // Bits outside 0o7777.
    show_open(root.open_with_permissions("bad.txt", Mode.Write { writes: .AtCursor, existing: .Fail, absent: .Create }, 4096));
    // An existing file keeps its own permissions.
    show_open(root.open_with_permissions("existing.txt", Mode.Write { writes: .AtCursor, existing: .Keep, absent: .Create }, 384));
    // 0o640 in a subdirectory.
    show_open(root.open_with_permissions("sub/group.txt", Mode.Update { writes: .AtCursor, existing: .Fail, absent: .Create }, 416));
    // A link is refused as by `Dir.open`.
    show_open(root.open_with_permissions("j/x.txt", Mode.Write { writes: .AtCursor, existing: .Fail, absent: .Create }, 384));
    match (root.close()) {
        Ok(_) => { println(-1); },
        Err(e) => { println(arm(e)); },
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
    let source = scratch.join("fs_unix_mode.tn");
    std::fs::write(&source, PROGRAM).unwrap();
    let exe = scratch.join("fs_unix_mode.exe");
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
fn a_created_file_starts_with_the_given_permissions() {
    let s = Scratch::new("os_fs_unix_mode");
    let exe = build(s.path());
    let area = s.path().join("area");
    let elsewhere = s.path().join("elsewhere");
    std::fs::create_dir_all(area.join("sub")).unwrap();
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(area.join("existing.txt"), b"e").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            area.join("existing.txt"),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();
    }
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
    #[cfg(windows)]
    {
        // Windows has no permission set: every call is `Unsupported` and nothing is created.
        let expected = vec!["11", "11", "11", "11", "11", "-1"];
        assert_eq!(lines, expected, "{text}");
        assert!(!area.join("secret.txt").exists());
        assert!(!area.join("sub").join("group.txt").exists());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let expected = vec![
            "-1", // secret.txt created at 0o600
            "0",  // bits outside 0o7777: InvalidOptions
            "-1", // existing.txt opened, permissions unchanged
            "-1", // sub/group.txt created at 0o640
            "10", // through the link: EscapesRoot
            "-1", // root.close()
        ];
        assert_eq!(lines, expected, "{text}");
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&area.join("secret.txt")), 0o600);
        assert_eq!(mode(&area.join("existing.txt")), 0o644);
        // The umask may clear group bits; it never adds any.
        assert_eq!(mode(&area.join("sub").join("group.txt")) & !0o640, 0);
        assert!(!area.join("bad.txt").exists());
    }
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
}
