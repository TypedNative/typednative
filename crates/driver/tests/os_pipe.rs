//! Phase 51 section 2.34: pipes end to end. A TypedNative program creates pipes through `ProcessAuthority.pipe()`, moves
//! bytes through them, uses the deadline and token forms, hands ends to real children with `Command.spawn_piped`
//! (a child reading a program-made pipe, a child writing one, two children connected with `a | b`), and checks that the
//! parent's copy of an end is closed when the call returns, on success and on a failing spawn (the end of the stream
//! arrives, so nothing leaked).
//!
//! Windows and Linux are the enabled targets. `TN_TEST_TN` replaces the baked compiler path for a cross-built test
//! binary (`scripts/linux-probe.ps1 -Confinement`).

#![cfg(any(windows, unix))]

use std::path::{Path, PathBuf};
use std::process::Command;
use test_support::scratch::Scratch;

const CHILD: &str = r##"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#include <io.h>
#include <fcntl.h>
#endif

int main(int argc, char** argv) {
    const char* m;
    if (argc < 2) return 2;
    m = argv[1];
#ifdef _WIN32
    _setmode(0, _O_BINARY);
    _setmode(1, _O_BINARY);
#endif
    if (!strcmp(m, "exit")) return atoi(argv[2]);
    if (!strcmp(m, "cat")) {
        int c;
        while ((c = getchar()) != EOF) putchar(c);
        return 0;
    }
    if (!strcmp(m, "spew")) {
        long n = atol(argv[2]);
        long done = 0;
        char chunk[1000];
        memset(chunk, 'o', sizeof(chunk));
        while (done < n) {
            long take = n - done < (long)sizeof(chunk) ? n - done : (long)sizeof(chunk);
            fwrite(chunk, 1, (size_t)take, stdout);
            done += take;
        }
        fflush(stdout);
        return 0;
    }
    return 4;
}
"##;

const PROGRAM: &str = r#"import std.context;
import std.process;
import std.process.Command;
import std.process.PipeError;
import std.process.PipeReader;
import std.process.PipeWriter;
import std.process.PipePair;
import std.process.ExitStatus;
import core.cancellation.CancelToken;
import std.time.Deadline;
import std.time.Duration;
import std.fs.OsError;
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

// 1 timed out, 2 cancelled, 3 invalid state, 100 + arm for an operating-system error.
function pipe_arm(read e: PipeError): i32 {
    match (e) {
        .Os(inner) => { return 100 + arm(inner); },
        .TimedOut => { return 1; },
        .Cancelled => { return 2; },
        .InvalidState => { return 3; },
    }
}

function show_status(read r: Result<ExitStatus, OsError>): void {
    match (r) {
        Ok(status) => {
            match (status.code()) {
                some(code) => { println(code); },
                none => { println(-1000); },
            }
        },
        Err(e) => { println(900 + arm(e)); },
    }
}

function helper_command(read helper: Path): Command {
    return Command.from_path(helper.as_slice());
}

// Reads until the end of the stream (or `limit` milliseconds without data) and returns the bytes seen; `-1` on an
// error, `-2` when the wait ran out before the end of the stream.
function to_i64(n: usize): i64 {
    match (try_cast<i64>(n)) {
        some(v) => { return v; },
        none => { return 0; },
    }
}

function drain(write reader: PipeReader, limit: u64): i64 {
    let write total: i64 = 0;
    let buf = array.Array<u8>.new();
    buf.resize(4096, 0);
    while (true) {
        let deadline = Deadline.after(Duration(limit * 1000000));
        match (reader.read_until(write buf.slice_mut(), deadline)) {
            Ok(n) => {
                if (n == 0) {
                    return total;
                }
                total = total + to_i64(n);
            },
            Err(e) => {
                match (e) {
                    .TimedOut => { return 0 - 2; },
                    .Os(_) => { return 0 - 1; },
                    .Cancelled => { return 0 - 1; },
                    .InvalidState => { return 0 - 1; },
                }
            },
        }
    }
    return total;
}

function main(ctx: std.context.ProcessContext): void {
    let args = ctx.environment.args();
    let helper = Path.from_text(args.slice()[1].as_slice());
    basics(ctx);
    broken(ctx);
    timed(ctx);
    to_child(ctx, helper);
    from_child(ctx, helper);
    pipeline(ctx, helper);
    failing_spawn(ctx);
}

function basics(read ctx: std.context.ProcessContext): void {
    let write pair = try ctx.processes.pipe() else (let e) {
        println(900 + arm(e));
        return;
    };
    let reader = try pair.take_reader() else (let e) {
        println(pipe_arm(e));
        return;
    };
    // a second take of the same end is an invalid state
    match (pair.take_reader()) {
        Ok(_) => { println(-1); },
        Err(e) => { println(pipe_arm(e)); },
    }
    let writer = try pair.take_writer() else (let e) {
        println(pipe_arm(e));
        return;
    };
    let hello = Path.from_str("hello");
    match (writer.write_bytes(hello.as_slice().as_bytes())) {
        Ok(n) => { println(n); },
        Err(_) => { println(-1); },
    }
    let buf = array.Array<u8>.new();
    buf.resize(16, 0);
    match (reader.read_bytes(write buf.slice_mut())) {
        Ok(n) => {
            println(n);
            println(buf.slice()[0]);
        },
        Err(_) => { println(-1); },
    }
    // the end of the stream arrives only once the writer is gone
    match (writer.close()) {
        Ok(_) => { println(0); },
        Err(_) => { println(-1); },
    }
    match (reader.read_bytes(write buf.slice_mut())) {
        Ok(n) => { println(n); },
        Err(_) => { println(-1); },
    }
}

function broken(read ctx: std.context.ProcessContext): void {
    let write pair = try ctx.processes.pipe() else (let e) {
        println(900 + arm(e));
        return;
    };
    let reader = try pair.take_reader() else (let e) {
        println(pipe_arm(e));
        return;
    };
    let writer = try pair.take_writer() else (let e) {
        println(pipe_arm(e));
        return;
    };
    match (reader.close()) {
        Ok(_) => { println(0); },
        Err(_) => { println(-1); },
    }
    let x = Path.from_str("x");
    match (writer.write_bytes(x.as_slice().as_bytes())) {
        Ok(_) => { println(-1); },
        Err(e) => { println(arm(e)); },
    }
}

function timed(read ctx: std.context.ProcessContext): void {
    let write pair = try ctx.processes.pipe() else (let e) {
        println(900 + arm(e));
        return;
    };
    let reader = try pair.take_reader() else (let e) {
        println(pipe_arm(e));
        return;
    };
    let writer = try pair.take_writer() else (let e) {
        println(pipe_arm(e));
        return;
    };
    let buf = array.Array<u8>.new();
    buf.resize(16, 0);
    // nothing to read: the deadline passes
    let soon = Deadline.after(Duration(60000000));
    match (reader.read_until(write buf.slice_mut(), soon)) {
        Ok(_) => { println(-1); },
        Err(e) => { println(pipe_arm(e)); },
    }
    // a token that is already set cancels the wait
    let token = CancelToken.signaled();
    token.cancel();
    let later = Deadline.after(Duration(10000000000));
    match (reader.read_cancellable(write buf.slice_mut(), token, later)) {
        Ok(_) => { println(-1); },
        Err(e) => { println(pipe_arm(e)); },
    }
    // data wins over a set token
    let zz = Path.from_str("zz");
    match (writer.write_bytes(zz.as_slice().as_bytes())) {
        Ok(n) => { println(n); },
        Err(_) => { println(-1); },
    }
    match (reader.read_cancellable(write buf.slice_mut(), token, later)) {
        Ok(n) => { println(n); },
        Err(e) => { println(pipe_arm(e)); },
    }
    // a timed write against a pipe nobody reads fills it and then times out
    let chunk = array.Array<u8>.new();
    chunk.resize(8192, 102);
    let write wrote: usize = 0;
    let write ended: i32 = 0;
    let write guard: i64 = 0;
    while (ended == 0 && guard < 400) {
        let near = Deadline.after(Duration(0));
        match (writer.write_until(chunk.slice(), near)) {
            Ok(n) => { wrote = wrote + n; },
            Err(e) => { ended = pipe_arm(e); },
        }
        guard = guard + 1;
    }
    println(ended);
    println(wrote > 4000);
    let short = Deadline.after(Duration(60000000));
    match (writer.write_until(chunk.slice(), short)) {
        Ok(_) => { println(-1); },
        Err(e) => { println(pipe_arm(e)); },
    }
    // after the reader drains, a timed write succeeds
    let big = array.Array<u8>.new();
    big.resize(8192, 0);
    match (reader.read_bytes(write big.slice_mut())) {
        Ok(n) => { println(n > 0); },
        Err(_) => { println(-1); },
    }
    let generous = Deadline.after(Duration(5000000000));
    match (writer.write_until(chunk.slice(), generous)) {
        Ok(n) => { println(n > 0); },
        Err(e) => { println(pipe_arm(e)); },
    }
}

// The parent writes to a pipe whose reading end is the child's stdin; the child's stdout is a pipe the parent reads.
function to_child(read ctx: std.context.ProcessContext, read helper: Path): void {
    let write into = try ctx.processes.pipe() else (let e) {
        println(900 + arm(e));
        return;
    };
    let write back = try ctx.processes.pipe() else (let e) {
        println(900 + arm(e));
        return;
    };
    let in_reader = try into.take_reader() else (let e) {
        println(pipe_arm(e));
        return;
    };
    let in_writer = try into.take_writer() else (let e) {
        println(pipe_arm(e));
        return;
    };
    let out_reader = try back.take_reader() else (let e) {
        println(pipe_arm(e));
        return;
    };
    let out_writer = try back.take_writer() else (let e) {
        println(pipe_arm(e));
        return;
    };
    let command = helper_command(helper);
    command.arg("cat");
    let child = try command.spawn_piped(ctx.processes, some_reader(in_reader), some_writer(out_writer), none_writer()) else (let e) {
        println(900 + arm(e));
        return;
    };
    let ping = Path.from_str("ping-pong");
    match (in_writer.write_bytes(ping.as_slice().as_bytes())) {
        Ok(n) => { println(n); },
        Err(_) => { println(-1); },
    }
    // closing the parent's writer ends the child's input
    match (in_writer.close()) {
        Ok(_) => { println(0); },
        Err(_) => { println(-1); },
    }
    println(drain(write out_reader, 10000));
    show_status(child.wait());
}

function some_reader(move end: PipeReader): PipeReader? {
    return end;
}

function some_writer(move end: PipeWriter): PipeWriter? {
    return end;
}

function none_writer(): PipeWriter? {
    return none;
}

function none_reader(): PipeReader? {
    return none;
}

// The child writes to a pipe the parent reads; the end of the stream arrives when the child exits.
function from_child(read ctx: std.context.ProcessContext, read helper: Path): void {
    let write pair = try ctx.processes.pipe() else (let e) {
        println(900 + arm(e));
        return;
    };
    let reader = try pair.take_reader() else (let e) {
        println(pipe_arm(e));
        return;
    };
    let writer = try pair.take_writer() else (let e) {
        println(pipe_arm(e));
        return;
    };
    let command = helper_command(helper);
    command.arg("spew");
    command.arg("200000");
    let child = try command.spawn_piped(ctx.processes, none_reader(), some_writer(writer), none_writer()) else (let e) {
        println(900 + arm(e));
        return;
    };
    println(drain(write reader, 10000));
    show_status(child.wait());
}

// a | b: the first child writes a pipe the second child reads; the second writes a pipe the parent reads.
function pipeline(read ctx: std.context.ProcessContext, read helper: Path): void {
    let write middle = try ctx.processes.pipe() else (let e) {
        println(900 + arm(e));
        return;
    };
    let write last = try ctx.processes.pipe() else (let e) {
        println(900 + arm(e));
        return;
    };
    let mid_reader = try middle.take_reader() else (let e) {
        println(pipe_arm(e));
        return;
    };
    let mid_writer = try middle.take_writer() else (let e) {
        println(pipe_arm(e));
        return;
    };
    let end_reader = try last.take_reader() else (let e) {
        println(pipe_arm(e));
        return;
    };
    let end_writer = try last.take_writer() else (let e) {
        println(pipe_arm(e));
        return;
    };
    let first = helper_command(helper);
    first.arg("spew");
    first.arg("30000");
    let a = try first.spawn_piped(ctx.processes, none_reader(), some_writer(mid_writer), none_writer()) else (let e) {
        println(900 + arm(e));
        return;
    };
    let second = helper_command(helper);
    second.arg("cat");
    let b = try second.spawn_piped(ctx.processes, some_reader(mid_reader), some_writer(end_writer), none_writer()) else (let e) {
        println(900 + arm(e));
        return;
    };
    println(drain(write end_reader, 10000));
    show_status(a.wait());
    show_status(b.wait());
}

// A spawn that fails still closes the ends it was given: the reader of that pipe sees the end of the stream.
function failing_spawn(read ctx: std.context.ProcessContext): void {
    let write pair = try ctx.processes.pipe() else (let e) {
        println(900 + arm(e));
        return;
    };
    let reader = try pair.take_reader() else (let e) {
        println(pipe_arm(e));
        return;
    };
    let writer = try pair.take_writer() else (let e) {
        println(pipe_arm(e));
        return;
    };
    let command = Command.new("tn-definitely-not-a-program-0123");
    match (command.spawn_piped(ctx.processes, none_reader(), some_writer(writer), none_writer())) {
        Ok(_) => { println(-1); },
        Err(e) => { println(arm(e)); },
    }
    println(drain(write reader, 5000));
}
"#;

fn tn_path() -> PathBuf {
    match std::env::var_os("TN_TEST_TN") {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(env!("CARGO_BIN_EXE_tn")),
    }
}

fn build(scratch: &Path) -> PathBuf {
    let source = scratch.join("pipe_probe.tn");
    std::fs::write(&source, PROGRAM).unwrap();
    let exe = scratch.join("pipe_probe.exe");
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

fn build_child(scratch: &Path) -> PathBuf {
    let source = scratch.join("pipe_child.c");
    std::fs::write(&source, CHILD).unwrap();
    let exe = scratch.join(if cfg!(windows) {
        "pipe_child.exe"
    } else {
        "pipe_child"
    });
    let out = Command::new("clang")
        .arg(&source)
        .arg("-O0")
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("clang for the child");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    exe
}

#[test]
fn a_program_moves_bytes_through_pipes_and_connects_children() {
    let s = Scratch::new("os_pipe");
    let exe = build(s.path());
    let child = build_child(s.path());
    let out = Command::new(&exe).arg(&child).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(
        out.status.success(),
        "{text}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: Vec<&str> = text.lines().collect();
    let expected: Vec<&str> = vec![
        // basics: a second take is an invalid state (3), 5 bytes written, 5 read, 'h', the writer closed, then the end
        "3", "5", "5", "104", "0", "0",
        // broken: the reader closed (0), a write with no reader is BrokenPipe (arm 12)
        "0", "12",
        // timed: a bounded wait times out (1), a set token cancels (2), data beats the token (2 bytes), the pipe
        // fills and a timed write times out (1), more than 4000 bytes went in, a timed write against the full pipe
        // times out (1), a drain frees room, and then a timed write succeeds
        "1", "2", "2", "2", "1", "true", "1", "true", "true",
        // to_child: 9 bytes written, the writer closed, 9 bytes came back, cat exited with 0
        "9", "0", "9", "0",
        // from_child: 200000 bytes arrive and the child exits with 0
        "200000", "0", // pipeline: 30000 bytes through two children, both exit with 0
        "30000", "0", "0",
        // failing_spawn: NotFound (3), and the end of the stream still arrives (0 bytes)
        "3", "0",
    ];
    assert_eq!(lines, expected, "{text}");
}
