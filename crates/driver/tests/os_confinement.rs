//! Phase 51 I5: the confinement conformance suite (design OS-D10/OS-D11, Design 17.3).
//!
//! The suite drives the public `std.fs` surface against an adversarial layout: junctions (Windows) or
//! symlinks (POSIX), `..` at every depth, absolute paths, names that are special on one host and
//! ordinary on the other, and a root opened through a link. A second program is synchronized over
//! stdin so the host can replace a component *between* two operations and rename a file while it is
//! open; the handles must keep naming the objects that were verified, never a path re-resolved from
//! text.
//!
//! Windows and Linux are the targets whose confinement is enabled (OS-D11); the rest answer
//! `Unsupported`, so the suite does not run there. The expectations that depend on the host are
//! chosen with `cfg!(windows)`: a drive, a backslash, an alternate stream and a device name are
//! `InvalidPath` or missing names under Windows rules and ordinary missing names under POSIX rules.
//! Windows junctions need no privilege; POSIX symlinks need none either.
//!
//! A test binary cross-built for another host reads `TN_TEST_TN` for the compiler's path instead of
//! the baked `CARGO_BIN_EXE_tn` (`scripts/linux-probe.ps1 -Confinement`).

#![cfg(any(windows, unix))]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use test_support::scratch::Scratch;

const STATIC_PROGRAM: &str = r#"import std.context;
import std.fs;
import std.fs.Mode;
import std.fs.OsError;
import std.fs.Dir;
import std.fs.File;
import std.fs.Metadata;
import std.path.Path;
import alloc.string as text;
import alloc.array;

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

function show_unit(read r: Result<void, OsError>): void {
    match (r) {
        Ok(_) => { println(-1); },
        Err(e) => { println(arm(e)); },
    }
}

function show_meta(read r: Result<Metadata, OsError>): void {
    match (r) {
        Ok(_) => { println(-1); },
        Err(e) => { println(1000 + arm(e)); },
    }
}

function p(source: string): Path {
    return Path.from_str(source);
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

function main(ctx: std.context.ProcessContext): void {
    let args = ctx.environment.args();
    let host = Path.from_text(args.slice()[1].as_slice());
    let root = try ctx.filesystem.open_root(host.as_slice()) else {
        println(-9);
        return;
    };
    paths(root);
    links(root);
    devices(root);
    show_unit(root.close());
    // The host path of a root is the caller's authority: a junction there is followed, and the
    // handle it yields is the root, so `..` cannot rise above the junction's target either.
    let via = Path.from_text(args.slice()[2].as_slice());
    let nested = try ctx.filesystem.open_root(via.as_slice()) else {
        println(-9);
        return;
    };
    show_file(nested.open_read(p("keep.txt").as_slice()));
    show_file(nested.open_read(p("../outside.txt").as_slice()));
    show_unit(nested.close());
}

function paths(read root: Dir): void {
    show_file(root.open_read(p("sub/../a.txt").as_slice()));
    show_file(root.open_read(p("sub/deep/../../a.txt").as_slice()));
    show_file(root.open_read(p("sub/../../a.txt").as_slice()));
    show_file(root.open_read(p("sub/deep/../../../a.txt").as_slice()));
    show_file(root.open_read(p("./../a.txt").as_slice()));
    show_file(root.open_read(p("..").as_slice()));
    show_file(root.open_read(p("sub/..").as_slice()));
    show_file(root.open_read(p("sub/deep/..").as_slice()));
    show_file(root.open_read(p("a/../a.txt").as_slice()));
    show_file(root.open_read(p("sub//deep/./c.txt").as_slice()));
    show_file(root.open_read(p("/a.txt").as_slice()));
    show_file(root.open_read(p("//server/share/x").as_slice()));
    show_file(root.open_read(p("\\server\\share\\x").as_slice()));
    show_file(root.open_read(p("C:/a.txt").as_slice()));
    show_file(root.open_read(p("C:\\a.txt").as_slice()));
    show_file(root.open_read(p("C:a.txt").as_slice()));
    show_file(root.open_read(p("sub\\b.txt").as_slice()));
    show_file(root.open_read(p("a.txt:stream").as_slice()));
    show_file(root.open_read(p("").as_slice()));
    show_file(root.open_read(p(".").as_slice()));
}

function links(read root: Dir): void {
    show_dir(root.open_dir(p("link").as_slice()));
    show_file(root.open_read(p("link/secret.txt").as_slice()));
    show_file(root.open(p("link/new.txt").as_slice(), Mode.Write { writes: .AtCursor, existing: .Truncate, absent: .Create }));
    show_unit(root.create_dir(p("link/newdir").as_slice()));
    show_meta(root.metadata(p("link").as_slice()));
    show_unit(root.remove(p("link").as_slice(), .EmptyDirOnly));
    show_unit(root.rename(p("link").as_slice(), p("moved").as_slice()));
    show_unit(root.rename(p("a.txt").as_slice(), p("link/x").as_slice()));
    let names = try root.read_dir() else (let error) {
        println(500 + arm(error));
        return;
    };
    println(has(names, p("link")));
    show_dir(root.open_dir(p("sub/link2").as_slice()));
    show_file(root.open_read(p("sub/link2/secret.txt").as_slice()));
    // A file or directory symlink, when the host let the test create one.
    show_file(root.open_read(p("file-link").as_slice()));
    show_dir(root.open_dir(p("dir-link").as_slice()));
    // Section 2.31 item 5: a file removal removes a link itself and never follows it; the name is then gone.
    show_unit(root.remove(p("link").as_slice(), .FileOnly));
    show_dir(root.open_dir(p("link").as_slice()));
}

function devices(read root: Dir): void {
    show_file(root.open_read(p("NUL").as_slice()));
    show_file(root.open_read(p("CON").as_slice()));
}
"#;

const RACE_PROGRAM: &str = r#"import std.context;
import std.stdio;
import std.fs;
import std.fs.Mode;
import std.fs.OsError;
import std.fs.Dir;
import std.fs.File;
import std.path.Path;
import alloc.string as text;
import core.io;
import core.io.ByteLimit;
import alloc.array;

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

function show_unit(read r: Result<void, OsError>): void {
    match (r) {
        Ok(_) => { println(-1); },
        Err(e) => { println(arm(e)); },
    }
}

function p(source: string): Path {
    return Path.from_str(source);
}

function flush_out(read ctx: std.context.ProcessContext): void {
    match (ctx.stdio.stdout().flush()) {
        Ok(_) => { },
        Err(_) => { },
    }
}

function wait_line(read ctx: std.context.ProcessContext): void {
    let write input = ctx.stdio.stdin();
    let buf = alloc.array.Array<u8>.new();
    buf.resize(1, 0);
    let write done = false;
    while (!done) {
        match (input.read_bytes(write buf.slice_mut())) {
            Ok(n) => {
                if (n == 0) {
                    done = true;
                } else if (buf.slice()[0] == 10) {
                    done = true;
                }
            },
            Err(_) => { done = true; },
        }
    }
}

function main(ctx: std.context.ProcessContext): void {
    let args = ctx.environment.args();
    let host = Path.from_text(args.slice()[1].as_slice());
    let root = try ctx.filesystem.open_root(host.as_slice()) else {
        println(-9);
        return;
    };
    let area = try root.open_dir(p("area").as_slice()) else (let error) {
        println(arm(error));
        return;
    };
    println("ready-area");
    flush_out(ctx);
    wait_line(ctx);
    // The held handle still names the directory that was verified, after the host renamed it and
    // put a junction in its place.
    match (area.read_file(p("inside.txt").as_slice(), ByteLimit.Unlimited)) {
        Ok(bytes) => {
            let view = bytes.slice();
            println(view.len());
            let write i: usize = 0;
            while (i < view.len()) {
                println(view[i]);
                i = i + 1;
            }
        },
        Err(_) => { println(-8); },
    }
    show_dir(root.open_dir(p("area").as_slice()));
    show_file(root.open_read(p("area/inside.txt").as_slice()));
    let open = try root.open_read(p("race.txt").as_slice()) else (let error) {
        println(arm(error));
        return;
    };
    println("ready-race");
    flush_out(ctx);
    wait_line(ctx);
    let buf = alloc.array.Array<u8>.new();
    buf.resize(8, 0);
    match (open.read_bytes(write buf.slice_mut())) {
        Ok(n) => {
            println(n);
            if (n > 0) {
                println(buf.slice()[0]);
            }
        },
        Err(_) => { println(-8); },
    }
    show_file(root.open_read(p("race.txt").as_slice()));
    show_file(root.open_read(p("moved.txt").as_slice()));
    show_unit(root.close());
}
"#;

fn tn_path() -> PathBuf {
    match std::env::var_os("TN_TEST_TN") {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(env!("CARGO_BIN_EXE_tn")),
    }
}

fn build(scratch: &Path, name: &str, program: &str) -> PathBuf {
    let source = scratch.join(format!("{name}.tn"));
    std::fs::write(&source, program).unwrap();
    let exe = scratch.join(format!("{name}.exe"));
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

/// A directory link: a junction on Windows (no privilege), a symlink on POSIX.
fn make_junction(link: &Path, target: &Path) -> bool {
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

fn make_file_symlink(link: &Path, target: &Path) -> bool {
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_file(target, link).is_ok()
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
}

fn make_dir_symlink(link: &Path, target: &Path) -> bool {
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_dir(target, link).is_ok()
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
}

/// Runs a program and returns its stdout lines (`\r` removed).
fn run_lines(exe: &Path, args: &[&Path]) -> Vec<String> {
    let mut command = Command::new(exe);
    for arg in args {
        command.arg(arg);
    }
    let out = command.output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(
        out.status.success(),
        "{text}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    text.lines().map(|line| line.to_string()).collect()
}

#[test]
fn paths_links_and_devices_never_leave_the_confined_root() {
    let s = Scratch::new("os_confinement");
    let exe = build(s.path(), "confinement", STATIC_PROGRAM);

    let area = s.path().join("area");
    std::fs::create_dir_all(area.join("sub").join("deep")).unwrap();
    std::fs::create_dir_all(area.join("a")).unwrap();
    std::fs::create_dir_all(s.path().join("outside")).unwrap();
    std::fs::write(area.join("a.txt"), b"alpha").unwrap();
    std::fs::write(area.join("sub").join("b.txt"), b"beta").unwrap();
    std::fs::write(area.join("sub").join("deep").join("c.txt"), b"gamma").unwrap();
    std::fs::write(s.path().join("outside").join("secret.txt"), b"secret").unwrap();

    // A junction at the root level and one at depth, both pointing outside the confined root.
    assert!(
        make_junction(&area.join("link"), &s.path().join("outside")),
        "this host refused to create a junction"
    );
    assert!(
        make_junction(&area.join("sub").join("link2"), &s.path().join("outside")),
        "this host refused to create a junction"
    );

    // A root opened through a junction: the authority path is followed; the root is its target.
    let real = s.path().join("real-root");
    std::fs::create_dir_all(&real).unwrap();
    std::fs::write(real.join("keep.txt"), b"keep").unwrap();
    std::fs::write(s.path().join("outside.txt"), b"outside").unwrap();
    assert!(
        make_junction(&s.path().join("root-link"), &real),
        "this host refused to create a junction"
    );

    // Symlinks need developer mode; when present, their lines are `EscapesRoot`, otherwise the
    // name is simply absent (`NotFound`).
    let file_link = make_file_symlink(&area.join("file-link"), &s.path().join("outside.txt"));
    let dir_link = make_dir_symlink(&area.join("dir-link"), &s.path().join("outside"));

    let lines = run_lines(&exe, &[&area, &s.path().join("root-link")]);
    let mut expected: Vec<&str> = vec![
        // `..` at every depth; a last `..` is InvalidPath before it is walked.
        "-1", "-1", "10", "10", "10", "2", "2", "2", "-1", "-1",
        // absolute paths are `InvalidPath` on both hosts
        "2", "2",
    ];
    if cfg!(windows) {
        // a backslash path, a drive (three spellings), a backslash component and an alternate
        // stream are `InvalidPath` under Windows rules.
        expected.extend(["2", "2", "2", "2", "2", "2"]);
    } else {
        // ... and ordinary names under POSIX rules: the walk reaches a name that does not exist.
        expected.extend(["3", "3", "3", "3", "3", "3"]);
    }
    // the empty and the dot-only paths are `InvalidPath` everywhere
    expected.extend(["2", "2"]);
    expected.extend([
        // the root-level link is refused by every operation that would follow it, including a
        // rename onto it; `metadata` describes the link itself without following it (rev 52)
        "10", "10", "10", "10", "-1", "10", "10", "10",
        // it is still listed by name, and the link at depth is refused too
        "true", "10", "10",
    ]);
    expected.push(if file_link { "10" } else { "3" });
    expected.push(if dir_link { "10" } else { "3" });
    // remove (FileOnly) of the link: the link itself goes (-1 is Ok), and the name is then missing.
    expected.extend(["-1", "3"]);
    // Device names are ordinary (missing) names under a handle, on both hosts.
    expected.extend(["3", "3"]);
    // root.close, the link-root probes (a link above the root cannot be escaped) and its close.
    expected.extend(["-1", "-1", "10", "-1"]);
    assert_eq!(lines, expected);
    // The link was removed, not followed: its target and what it holds are untouched.
    assert!(s.path().join("outside").join("secret.txt").exists());
    assert!(!area.join("link").exists());
}

#[test]
fn replaced_components_and_open_renames_keep_their_objects() {
    let s = Scratch::new("os_confinement_race");
    let exe = build(s.path(), "confinement_race", RACE_PROGRAM);

    let root = s.path().join("root");
    std::fs::create_dir_all(root.join("area")).unwrap();
    std::fs::create_dir_all(root.join("elsewhere")).unwrap();
    std::fs::write(root.join("area").join("inside.txt"), b"in").unwrap();
    std::fs::write(root.join("elsewhere").join("secret.txt"), b"secret").unwrap();
    std::fs::write(root.join("race.txt"), b"race").unwrap();

    let mut child = Command::new(&exe)
        .arg(&root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut next = || {
        lines
            .next()
            .expect("the program ended early")
            .unwrap()
            .trim_end()
            .to_string()
    };

    assert_eq!(next(), "ready-area");
    // Replace the directory the program holds with a junction to a directory outside it.
    std::fs::rename(root.join("area"), root.join("area-moved")).unwrap();
    assert!(
        make_junction(&root.join("area"), &root.join("elsewhere")),
        "this host refused to create a junction"
    );
    writeln!(stdin, "go").unwrap();
    stdin.flush().unwrap();

    // The held `Dir` still reads the renamed directory; every fresh path through `area` meets the
    // junction and is refused.
    assert_eq!(next(), "2");
    assert_eq!(next(), "105");
    assert_eq!(next(), "110");
    assert_eq!(next(), "10");
    assert_eq!(next(), "10");

    // Rename the file while its handle is open; the handle keeps the object.
    assert_eq!(next(), "ready-race");
    std::fs::rename(root.join("race.txt"), root.join("moved.txt")).unwrap();
    writeln!(stdin, "go").unwrap();
    stdin.flush().unwrap();
    assert_eq!(next(), "4");
    assert_eq!(next(), "114");
    assert_eq!(next(), "3");
    assert_eq!(next(), "-1");
    assert_eq!(next(), "-1");

    let status = child.wait().unwrap();
    assert!(status.success(), "the program failed: {status:?}");
}
