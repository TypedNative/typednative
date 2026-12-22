//! Phase 51 section 2.33 (increment F2) end to end: a TypedNative program walks a real tree through
//! `Dir.walk` and writes every step to a file in a second directory; the test compares that file with
//! the exact expected text and checks what the walks left on disk. A link in the tree is a junction on
//! Windows (this host cannot make symbolic links without a privilege) and a symlink elsewhere.
//!
//! The concurrency case of item 6 (independent enumeration state) is covered by the runtime test
//! `crates/runtime-c/tests/os_reopen.rs`, which needs real threads. A test binary cross-built for
//! another host reads `TN_TEST_TN` for the compiler's path.

#![cfg(any(windows, unix))]

use std::path::{Path, PathBuf};
use std::process::Command;
use test_support::scratch::Scratch;

const PROGRAM: &str = r#"import std.context;
import std.fs;
import std.fs.OsError;
import std.fs.Dir;
import std.fs.EntryKind;
import std.fs.Walker;
import std.fs.WalkStep;
import std.fs.WalkOptions;
import std.fs.WalkErrors;
import std.path.Path;
import alloc.array;
import alloc.string as text;

function arm(read e: OsError): u8 {
    match (e) {
        .InvalidOptions => { return 48; },
        .InvalidMode => { return 49; },
        .InvalidPath => { return 50; },
        .NotFound => { return 51; },
        .PermissionDenied => { return 52; },
        .AlreadyExists => { return 53; },
        .NotADirectory => { return 54; },
        .IsADirectory => { return 55; },
        .DirectoryNotEmpty => { return 56; },
        .NoSpace => { return 57; },
        .EscapesRoot => { return 65; },
        .Unsupported => { return 66; },
        .BrokenPipe => { return 67; },
        .Other(_) => { return 63; },
    }
}

function p(source: string): Path {
    return Path.from_str(source);
}

function kind_char(read k: EntryKind): u8 {
    match (k) {
        .FileEntry => { return 70; },
        .DirectoryEntry => { return 68; },
        .OtherEntry => { return 79; },
        .LinkEntry => { return 76; },
    }
}

function put_text(write out: array.Array<u8>, read s: string): void {
    let bytes = p(s).as_slice().as_bytes();
    let write i: usize = 0;
    while (i < bytes.len()) {
        out.push(bytes[i]);
        i = i + 1;
    }
}

function put_bytes(write out: array.Array<u8>, read bytes: Slice<u8>): void {
    let write i: usize = 0;
    while (i < bytes.len()) {
        out.push(bytes[i]);
        i = i + 1;
    }
}

function digit(n: usize): u8 {
    return try try_cast<u8>(48 + n) else 63;
}

// Runs the walker to its end, one line per step: `F|D|O|L depth path` or `E path arm`. With `prune`,
// the directory called `d` is skipped as soon as it is yielded.
function dump(write out: array.Array<u8>, write w: Walker, prune: bool): void {
    while (true) {
        match (w.next()) {
            some(step) => {
                match (step) {
                    .Entry(e) => {
                        out.push(kind_char(e.kind));
                        out.push(32);
                        out.push(digit(e.depth));
                        out.push(32);
                        put_bytes(write out, e.path.as_slice().as_bytes());
                        out.push(10);
                        if (prune && e.path.as_slice().equals(p("d").as_slice())) {
                            if (w.skip_directory()) {
                                put_text(write out, "pruned\n");
                            }
                        }
                    },
                    .Failed(f) => {
                        out.push(69);
                        out.push(32);
                        put_bytes(write out, f.path.as_slice().as_bytes());
                        out.push(32);
                        out.push(arm(f.error));
                        out.push(10);
                    },
                }
            },
            none => {
                return;
            },
        }
    }
}

function run(write out: array.Array<u8>, read root: Dir, name: string, path: string, read options: WalkOptions, prune: bool): void {
    put_text(write out, "--- ");
    put_text(write out, name);
    put_text(write out, "\n");
    match (root.walk(p(path).as_slice(), options)) {
        Ok(started) => {
            let write w = started;
            dump(write out, write w, prune);
        },
        Err(e) => {
            put_text(write out, "walk ");
            out.push(arm(e));
            out.push(10);
        },
    }
}

// Yields the empty directory `e`, removes it before the walk descends, and reports the failure.
function vanish(write out: array.Array<u8>, read root: Dir, name: string, on_error: WalkErrors): void {
    put_text(write out, "--- ");
    put_text(write out, name);
    put_text(write out, "\n");
    let started = try root.walk(p(".").as_slice(), WalkOptions(none, true, on_error)) else (let error) {
        put_text(write out, "walk failed\n");
        return;
    };
    let write w = started;
    let write removed = false;
    while (true) {
        match (w.next()) {
            some(step) => {
                match (step) {
                    .Entry(e) => {
                        out.push(kind_char(e.kind));
                        out.push(32);
                        put_bytes(write out, e.path.as_slice().as_bytes());
                        out.push(10);
                        if (!removed && e.path.as_slice().equals(p("e").as_slice())) {
                            removed = true;
                            match (root.remove(p("e").as_slice(), .EmptyDirOnly)) {
                                Ok(_) => {},
                                Err(_) => { put_text(write out, "remove failed\n"); },
                            }
                        }
                    },
                    .Failed(f) => {
                        out.push(69);
                        out.push(32);
                        put_bytes(write out, f.path.as_slice().as_bytes());
                        out.push(32);
                        out.push(arm(f.error));
                        out.push(10);
                    },
                }
            },
            none => {
                break;
            },
        }
    }
    match (root.create_dir(p("e").as_slice())) {
        Ok(_) => {},
        Err(_) => { put_text(write out, "recreate failed\n"); },
    }
}

function clones(write out: array.Array<u8>, read root: Dir): void {
    put_text(write out, "--- clone\n");
    let copy = try root.try_clone() else (let error) {
        put_text(write out, "clone failed\n");
        return;
    };
    // Closing the original handle's twin does not affect the other.
    let write count_a: usize = 0;
    match (copy.read_dir()) {
        Ok(list) => { count_a = list.len(); },
        Err(_) => {},
    }
    match (copy.close()) {
        Ok(_) => {},
        Err(_) => { put_text(write out, "close failed\n"); },
    }
    let write count_b: usize = 0;
    match (root.read_dir()) {
        Ok(list) => { count_b = list.len(); },
        Err(_) => {},
    }
    out.push(digit(count_a));
    out.push(32);
    out.push(digit(count_b));
    out.push(10);
}

function put_number(write out: array.Array<u8>, n: usize): void {
    let write divisor: usize = 1;
    while (divisor * 10 <= n) {
        divisor = divisor * 10;
    }
    let write rest = n;
    while (divisor > 0) {
        out.push(digit(rest / divisor));
        rest = rest % divisor;
        divisor = divisor / 10;
    }
}

// How many entries a walk yields and the deepest one, for the large trees.
function measure(write out: array.Array<u8>, read root: Dir, name: string, path: string): void {
    put_text(write out, "--- ");
    put_text(write out, name);
    put_text(write out, "
");
    let started = try root.walk(p(path).as_slice(), WalkOptions.default()) else (let error) {
        put_text(write out, "walk failed
");
        return;
    };
    let write w = started;
    let write count: usize = 0;
    let write deepest: usize = 0;
    while (true) {
        match (w.next()) {
            some(step) => {
                match (step) {
                    .Entry(e) => {
                        count = count + 1;
                        if (e.depth > deepest) {
                            deepest = e.depth;
                        }
                    },
                    .Failed(_) => {
                        put_text(write out, "failed
");
                    },
                }
            },
            none => {
                break;
            },
        }
    }
    put_number(write out, count);
    out.push(32);
    put_number(write out, deepest);
    out.push(10);
}

function main(ctx: std.context.ProcessContext): void {
    let args = ctx.environment.args();
    let host = Path.from_text(args.slice()[1].as_slice());
    let sink = Path.from_text(args.slice()[2].as_slice());
    let root = try ctx.filesystem.open_root(host.as_slice()) else {
        return;
    };
    let outdir = try ctx.filesystem.open_root(sink.as_slice()) else {
        return;
    };
    let write out = array.Array<u8>.new();
    run(write out, root, "all", ".", WalkOptions.default(), false);
    run(write out, root, "depth1", ".", WalkOptions(1, true, WalkErrors.Stop), false);
    run(write out, root, "depth2", ".", WalkOptions(2, true, WalkErrors.Stop), false);
    run(write out, root, "depth0", ".", WalkOptions(0, true, WalkErrors.Stop), false);
    run(write out, root, "nodirs", ".", WalkOptions(none, false, WalkErrors.Stop), false);
    run(write out, root, "prune", ".", WalkOptions.default(), true);
    run(write out, root, "nodirs_prune", ".", WalkOptions(none, false, WalkErrors.Stop), true);
    run(write out, root, "subdir", "d", WalkOptions.default(), false);
    run(write out, root, "file", "A.txt", WalkOptions.default(), false);
    run(write out, root, "link", "hl", WalkOptions.default(), false);
    run(write out, root, "missing", "nope", WalkOptions.default(), false);
    run(write out, root, "empty", "", WalkOptions.default(), false);
    vanish(write out, root, "vanish_stop", WalkErrors.Stop);
    vanish(write out, root, "vanish_skip", WalkErrors.Skip);
    clones(write out, root);
    measure(write out, outdir, "big", "big");
    measure(write out, outdir, "chain", "chain");
    match (outdir.write_file(p("walk.out").as_slice(), out.slice())) {
        Ok(_) => {},
        Err(_) => {},
    }
}
"#;

fn make_link(dir: &Path) -> bool {
    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(dir.join("hl"))
            .arg(dir.join("d"))
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("d", dir.join("hl")).is_ok()
    }
}

fn tn_path() -> PathBuf {
    match std::env::var_os("TN_TEST_TN") {
        Some(path) => path.into(),
        None => env!("CARGO_BIN_EXE_tn").into(),
    }
}

fn build(scratch: &Path) -> PathBuf {
    let source = scratch.join("walk_probe.tn");
    std::fs::write(&source, PROGRAM).unwrap();
    let exe = scratch.join(if cfg!(windows) {
        "walk_probe.exe"
    } else {
        "walk_probe"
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

const EXPECTED: &str = "\
--- all
F 1 A.txt
F 1 b.txt
D 1 d
D 2 d/sub
F 3 d/sub/deep.txt
F 2 d/z.txt
D 1 e
L 1 hl
F 1 zz.txt
--- depth1
F 1 A.txt
F 1 b.txt
D 1 d
D 1 e
L 1 hl
F 1 zz.txt
--- depth2
F 1 A.txt
F 1 b.txt
D 1 d
D 2 d/sub
F 2 d/z.txt
D 1 e
L 1 hl
F 1 zz.txt
--- depth0
--- nodirs
F 1 A.txt
F 1 b.txt
F 3 d/sub/deep.txt
F 2 d/z.txt
L 1 hl
F 1 zz.txt
--- prune
F 1 A.txt
F 1 b.txt
D 1 d
pruned
D 1 e
L 1 hl
F 1 zz.txt
--- nodirs_prune
F 1 A.txt
F 1 b.txt
F 3 d/sub/deep.txt
F 2 d/z.txt
L 1 hl
F 1 zz.txt
--- subdir
D 1 sub
F 2 sub/deep.txt
F 1 z.txt
--- file
walk 6
--- link
walk A
--- missing
walk 3
--- empty
walk 2
--- vanish_stop
F A.txt
F b.txt
D d
D d/sub
F d/sub/deep.txt
F d/z.txt
D e
E e 3
--- vanish_skip
F A.txt
F b.txt
D d
D d/sub
F d/sub/deep.txt
F d/z.txt
D e
E e 3
L hl
F zz.txt
--- clone
6 6
--- big
5000 1
--- chain
41 41
";

#[test]
fn a_walk_is_sorted_depth_first_bounded_and_never_follows_a_link() {
    let s = Scratch::new("os_walk_program");
    let exe = build(s.path());
    let area = s.path().join("area");
    let sink = s.path().join("sink");
    std::fs::create_dir_all(area.join("d").join("sub")).unwrap();
    std::fs::create_dir_all(area.join("e")).unwrap();
    std::fs::create_dir_all(&sink).unwrap();
    std::fs::write(area.join("A.txt"), b"a").unwrap();
    std::fs::write(area.join("b.txt"), b"b").unwrap();
    std::fs::write(area.join("zz.txt"), b"z").unwrap();
    std::fs::write(area.join("d").join("z.txt"), b"z").unwrap();
    std::fs::write(area.join("d").join("sub").join("deep.txt"), b"deep").unwrap();
    std::fs::create_dir_all(sink.join("big")).unwrap();
    for i in 0..5000 {
        std::fs::write(sink.join("big").join(format!("f{i:05}.txt")), b"").unwrap();
    }
    let mut chain = sink.join("chain");
    for i in 0..40 {
        chain = chain.join(format!("c{i}"));
    }
    std::fs::create_dir_all(&chain).unwrap();
    std::fs::write(chain.join("leaf.txt"), b"leaf").unwrap();
    assert!(make_link(&area), "this host refused to create the link");
    let out = Command::new(&exe).arg(&area).arg(&sink).output().unwrap();
    assert!(
        out.status.success(),
        "walk exited with {}\n{}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let got = std::fs::read_to_string(sink.join("walk.out"))
        .unwrap()
        .replace("\r\n", "\n");
    assert_eq!(got, EXPECTED, "\n{got}");
    // The walks never touched what the link points at, and left the tree as they found it.
    assert!(area.join("d").join("sub").join("deep.txt").exists());
    assert!(area.join("e").is_dir());
}
