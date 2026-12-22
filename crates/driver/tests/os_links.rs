//! Phase 51 rev 46, section 2.31 (increment F1) end to end: a TypedNative program lists a directory with
//! entry kinds, reads and changes permissions, creates and reads symbolic links and removes a link, on
//! Windows and on Linux. The test then checks what the program printed and what it left on disk.
//!
//! A host that cannot create a symbolic link (Windows without the privilege) is asserted to answer
//! `PermissionDenied` (4) and to leave nothing behind; a junction made by the test stands in for the
//! listing, `metadata_no_follow`, `read_link` and removal cases there. A test binary cross-built for
//! another host reads `TN_TEST_TN` for the compiler's path. The runtime layer is covered by
//! `crates/runtime-c/tests/os_links.rs`.

#![cfg(any(windows, unix))]

use std::path::{Path, PathBuf};
use std::process::Command;
use test_support::scratch::Scratch;

const PROGRAM: &str = r#"import std.context;
import std.fs;
import std.fs.Mode;
import std.fs.OsError;
import std.fs.Dir;
import std.fs.EntryKind;
import std.fs.Metadata;
import std.fs.Permissions;
import std.fs.Access;
import std.fs.LinkKind;
import std.path.Path;
import alloc.array;
import alloc.string as text;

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

function p(source: string): Path {
    return Path.from_str(source);
}

function kind_code(read k: EntryKind): i32 {
    match (k) {
        .FileEntry => { return 1; },
        .DirectoryEntry => { return 2; },
        .OtherEntry => { return 3; },
        .LinkEntry => { return 4; },
    }
}

function show_unit(read r: Result<void, OsError>): void {
    match (r) {
        Ok(_) => { println(-1); },
        Err(e) => { println(arm(e)); },
    }
}

// The kind of the listed entry called `name`, 0 when it is not listed.
function listed_kind(read root: Dir, name: string): i32 {
    let entries = try root.read_dir() else (let error) {
        return 500 + arm(error);
    };
    let view = entries.slice();
    let write i: usize = 0;
    while (i < view.len()) {
        if (view[i].name.as_slice().equals(p(name).as_slice())) {
            return kind_code(view[i].kind);
        }
        i = i + 1;
    }
    return 0;
}

// Prints the read-only flag, whether a mode exists and, when it does, the mode.
function show_meta(read r: Result<Metadata, OsError>): void {
    match (r) {
        Ok(m) => {
            println(kind_code(m.kind));
            println(m.read_only);
            match (m.mode) {
                some(bits) => { println(bits); },
                none => { println(-2); },
            }
        },
        Err(e) => { println(1000 + arm(e)); },
    }
}

function main(ctx: std.context.ProcessContext): void {
    let args = ctx.environment.args();
    let host = Path.from_text(args.slice()[1].as_slice());
    let root = try ctx.filesystem.open_root(host.as_slice()) else {
        println(-9);
        return;
    };
    kinds(root);
    permissions(root);
    host_link(root);
    made_link(root);
    show_unit(root.close());
}

function kinds(read root: Dir): void {
    println(listed_kind(root, "a.txt"));
    println(listed_kind(root, "d"));
    println(listed_kind(root, "hl"));
    println(listed_kind(root, "missing"));
}

function permissions(read root: Dir): void {
    show_meta(root.metadata(p("a.txt").as_slice()));
    show_unit(root.set_permissions(p("a.txt").as_slice(), Permissions.readonly(true)));
    show_meta(root.metadata(p("a.txt").as_slice()));
    show_unit(root.set_permissions(p("a.txt").as_slice(), Permissions.readonly(false)));
    show_meta(root.metadata(p("a.txt").as_slice()));
    // a mode that disagrees with its read-only fact is refused before anything changes
    show_unit(root.set_permissions(p("a.txt").as_slice(), Permissions(true, 420)));
    // a meant mode: applied on POSIX, Unsupported on Windows
    show_unit(root.set_permissions(p("a.txt").as_slice(), Permissions.from_mode(416)));
    show_meta(root.metadata(p("a.txt").as_slice()));
    show_unit(root.set_permissions(p("a.txt").as_slice(), Permissions.from_mode(420)));
    show_unit(root.set_permissions(p("missing").as_slice(), Permissions.readonly(true)));
    // an open file
    let file = try root.open(p("b.txt").as_slice(), Mode.Write { writes: .AtCursor, existing: .Truncate, absent: .Create }) else (let error) {
        println(1000 + arm(error));
        return;
    };
    let composed = Permissions.unix().owner(Access.All).group(Access.Read).owner(Access.ReadWrite).others(Access.NoAccess).build();
    if (let some(bits) = composed.mode) { println(bits); }
    let checked = try Permissions.try_from_mode(4095) else { return; };
    let locked = checked.with_readonly(true);
    if (let some(bits) = locked.mode) { println(bits); }
    let writable = locked.with_readonly(false);
    if (let some(bits) = writable.mode) { println(bits); }
    match (Permissions.try_from_mode(4096)) {
        Err(.InvalidOptions) => { println(true); }, _ => { println(false); },
    }
    let original = try file.permissions() else { return; };
    println(original.read_only);
    show_unit(file.set_permissions(Permissions.readonly(true)));
    let by_path = try root.permissions("b.txt") else { return; };
    println(by_path.read_only);
    let by_handle = try file.metadata() else { return; };
    println(by_handle.read_only);
    show_meta(root.metadata(p("b.txt").as_slice()));
    show_unit(file.set_permissions(Permissions.readonly(false)));
    show_meta(root.metadata(p("b.txt").as_slice()));
}

function host_link(read root: Dir): void {
    show_meta(root.metadata(p("hl").as_slice()));
    show_meta(root.metadata(p("hl").as_slice()));
    match (root.permissions("hl")) {
        Err(.EscapesRoot) => { println(true); }, _ => { println(false); },
    }
    show_unit(root.set_permissions(p("hl").as_slice(), Permissions.readonly(true)));
    match (root.read_link(p("hl").as_slice())) {
        Ok(target) => {
            let bytes = target.as_slice().as_bytes();
            println(bytes.len());
            println(bytes[bytes.len() - 1]);
        },
        Err(e) => { println(1000 + arm(e)); },
    }
    match (root.read_link(p("a.txt").as_slice())) {
        Ok(_) => { println(-1); },
        Err(e) => { println(arm(e)); },
    }
}

function made_link(read root: Dir): void {
    // the target rules: refused before any link exists
    show_unit(root.symlink(p("/etc/passwd").as_slice(), p("t1").as_slice(), LinkKind.FileLink));
    show_unit(root.symlink(p("../x").as_slice(), p("t2").as_slice(), LinkKind.FileLink));
    show_unit(root.symlink(p("").as_slice(), p("t3").as_slice(), LinkKind.FileLink));
    show_meta(root.metadata(p("t1").as_slice()));
    // a link that may be created (or PermissionDenied with nothing left behind)
    let made = root.symlink(p("a.txt").as_slice(), p("lnk").as_slice(), LinkKind.AutoLink);
    show_unit(made);
    match (made) {
        Ok(_) => {
            show_meta(root.metadata(p("lnk").as_slice()));
            println(listed_kind(root, "lnk"));
            match (root.read_link(p("lnk").as_slice())) {
                Ok(target) => { println(target.as_slice().as_bytes().len()); },
                Err(e) => { println(1000 + arm(e)); },
            }
            show_unit(root.remove(p("lnk").as_slice(), .FileOnly));
        },
        Err(_) => {},
    }
    println(listed_kind(root, "lnk"));
    // a link in a path is never followed, by any portable operation
    show_unit(root.remove(p("hl").as_slice(), .FileOnly));
    println(listed_kind(root, "hl"));
}
"#;

fn make_host_link(dir: &Path) -> bool {
    #[cfg(windows)]
    {
        Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(dir.join("hl"))
            .arg(dir.join("d"))
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("a.txt", dir.join("hl")).is_ok()
    }
}

/// The compiler under test; a test binary cross-built for another host reads `TN_TEST_TN`.
fn tn_path() -> PathBuf {
    match std::env::var_os("TN_TEST_TN") {
        Some(path) => path.into(),
        None => env!("CARGO_BIN_EXE_tn").into(),
    }
}

fn build(scratch: &Path) -> PathBuf {
    let source = scratch.join("links_probe.tn");
    std::fs::write(&source, PROGRAM).unwrap();
    let exe = scratch.join(if cfg!(windows) {
        "links_probe.exe"
    } else {
        "links_probe"
    });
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
fn entry_kinds_permissions_and_links_work_end_to_end() {
    let s = Scratch::new("os_links_program");
    let exe = build(s.path());
    let area = s.path().join("area");
    std::fs::create_dir_all(area.join("d")).unwrap();
    std::fs::write(area.join("a.txt"), b"hello").unwrap();
    std::fs::write(area.join("d").join("inner.txt"), b"inner").unwrap();
    assert!(
        make_host_link(&area),
        "this host refused to create the host link"
    );
    let out = Command::new(&exe).arg(&area).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(
        out.status.success(),
        "{text}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: Vec<&str> = text.lines().collect();

    let mut expected: Vec<&str> = Vec::new();
    // kinds: a file, a directory, the host link (4), a missing name
    expected.extend(["1", "2", "4", "0"]);
    // metadata: file, read-only false, mode (POSIX 0o644 = 420, Windows none = -2)
    expected.extend(["1", "false", if cfg!(unix) { "420" } else { "-2" }]);
    // read-only on, then metadata (POSIX: the write bits are cleared, 0o444 = 292)
    expected.extend(["-1", "1", "true", if cfg!(unix) { "292" } else { "-2" }]);
    // read-only off: POSIX restores the owner write bit only (0o644 -> 0o444 + 0o200 = 0o644)
    expected.extend(["-1", "1", "false", if cfg!(unix) { "420" } else { "-2" }]);
    // a mode that disagrees with its read-only fact: InvalidOptions
    expected.push("0");
    // a meant mode: applied on POSIX (0o640 = 416), Unsupported (11) on Windows
    if cfg!(unix) {
        expected.extend(["-1", "1", "false", "416"]);
        expected.push("-1");
    } else {
        expected.extend(["11", "1", "false", "-2"]);
        expected.push("11");
    }
    // a missing entry
    expected.push("3");
    // Mode composition, validation and open-handle queries.
    expected.extend(["416", "3949", "4077", "true", "false", "-1", "true", "true"]);
    expected.extend(["1", "true", if cfg!(unix) { "292" } else { "-2" }]);
    expected.extend(["-1", "1", "false", if cfg!(unix) { "420" } else { "-2" }]);
    // the host link: reported as a link by both metadata queries (rev 52: metadata does not
    // follow a final link), refused by set_permissions
    expected.extend(["4", "false", if cfg!(unix) { "511" } else { "-2" }]);
    expected.extend(["4", "false", if cfg!(unix) { "511" } else { "-2" }]);
    expected.extend(["true", "10"]);
    // read_link: POSIX "a.txt" (5 bytes, last 't' = 116); Windows a junction target ending in "d" (100)
    if cfg!(unix) {
        expected.extend(["5", "116"]);
    } else {
        expected.extend([
            &*Box::leak(format!("{}", area.join("d").to_string_lossy().len()).into_boxed_str()),
            "100",
        ]);
    }
    // read_link of a plain file: InvalidPath (2)
    expected.push("2");
    // the target rules, then nothing was created
    expected.extend(["10", "10", "10", "1003"]);
    // creating a link: Ok on POSIX; PermissionDenied (4) on a Windows host without the privilege
    // A Windows runner can have the symbolic-link privilege. Validate
    // every result on success and accept only the documented denial otherwise.
    match lines.get(expected.len()).copied() {
        Some("-1") => {
            let mode = if cfg!(unix) { "511" } else { "-2" };
            expected.extend(["-1", "4", "false", mode, "4", "5", "-1", "0"]);
        }
        Some("4") if cfg!(windows) => expected.extend(["4", "0"]),
        result => panic!("unexpected symlink result {result:?}\n{text}"),
    }
    assert_eq!(
        std::fs::symlink_metadata(area.join("lnk"))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::NotFound
    );
    // removing the host link: the link goes, never its target
    expected.extend(["-1", "0", "-1"]);
    assert_eq!(lines, expected, "\n{text}");
    assert!(area.join("a.txt").exists());
    assert!(area.join("d").join("inner.txt").exists());
    assert!(!area.join("hl").exists() && std::fs::symlink_metadata(area.join("hl")).is_err());
}
