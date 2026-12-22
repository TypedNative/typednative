//! Phase 51 section 2.35: signals end to end. A TypedNative program watches `Terminate` through
//! `ProcessContext.signals` with two watchers, and the test sends it the signal (POSIX `kill -TERM`; on Windows the
//! program runs in a process group of its own and receives `CTRL_BREAK_EVENT`). Both watchers see it, a later bounded
//! wait times out, `cancel_on` sets a token, an empty set is `InvalidOptions`, `Hangup` is `Unsupported` on Windows,
//! and `ChildProcess.send_signal` ends a sleeping child on POSIX (signal 15) and answers `Unsupported` on Windows.
//!
//! The program and the test take turns over the program's standard output: each `readyN` line is flushed before the
//! program waits, and the test sends exactly one signal per line.
//!
//! Windows and Linux are the enabled targets. `TN_TEST_TN` replaces the baked compiler path for a cross-built test
//! binary (`scripts/linux-probe.ps1 -Confinement`).

#![cfg(any(windows, unix))]

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use test_support::scratch::Scratch;

const CHILD: &str = r##"
#ifdef _WIN32
#include <windows.h>
#else
#include <unistd.h>
#endif
int main(void) {
#ifdef _WIN32
    Sleep(20000);
#else
    sleep(20);
#endif
    return 0;
}
"##;

const PROGRAM: &str = r#"import std.context;
import std.process.Command;
import std.process.Signal;
import std.process.SignalSet;
import std.process.SignalError;
import std.process.SignalWatcher;
import core.cancellation.CancelToken;
import std.time.Deadline;
import std.time.Duration;
import std.fs.OsError;
import std.path.Path;
import std.stdio;
import alloc.array;
import alloc.string as text;

function arm(read e: OsError): i32 {
    match (e) {
        .InvalidOptions => { return 0; },
        .Unsupported => { return 11; },
        _ => { return 99; },
    }
}

function kind(read s: Signal): i32 {
    match (s) {
        .Interrupt => { return 1; },
        .Terminate => { return 2; },
        .Hangup => { return 3; },
    }
}

// The signal's code, or 100 timed out, 101 cancelled, 200 + arm for an operating-system error.
function show(read r: Result<Signal, SignalError>): void {
    match (r) {
        Ok(s) => { println(kind(s)); },
        Err(e) => {
            match (e) {
                .TimedOut => { println(100); },
                .Cancelled => { println(101); },
                .Os(inner) => { println(200 + arm(inner)); },
            }
        },
    }
}

function ready(read ctx: std.context.ProcessContext, n: i32): void {
    print("ready");
    println(n);
    let write out = ctx.stdio.stdout();
    let _ = out.flush();
}

function seconds(n: u64): Deadline {
    return Deadline.after(Duration(n * 1000000000));
}

async function watch_async(move watcher: SignalWatcher, read token: CancelToken, read passed: CancelToken): void {
    match (await watcher.wait_async_until(Deadline.after(Duration(20000000)))) {
        Err(.TimedOut) => {}, _ => { return; },
    }
    match (await watcher.wait_async_cancellable(token, seconds(10))) {
        Err(.Cancelled) => { passed.cancel(); }, _ => {},
    }
}

async function receive_async(move watcher: SignalWatcher, read received: CancelToken): void {
    match (await watcher.wait_async_until(seconds(10))) {
        Ok(.Terminate) => { received.cancel(); }, _ => {},
    }
}

function main(ctx: std.context.ProcessContext): void {
    let args = ctx.environment.args();
    let helper = Path.from_text(args.slice()[1].as_slice());
    let terminate = SignalSet.of(Signal.Terminate);
    let first = try ctx.signals.watch(terminate) else (let e) {
        println(200 + arm(e));
        return;
    };
    let second = try ctx.signals.watch(terminate.with(Signal.Interrupt)) else (let e) {
        println(200 + arm(e));
        return;
    };
    ready(ctx, 1);
    show(first.wait_until(seconds(10)));
    show(second.wait_until(seconds(10)));
    show(first.wait_until(Deadline.after(Duration(50000000))));

    let token = CancelToken.signaled();
    let guard = try ctx.signals.cancel_on(terminate, token) else (let e) {
        println(200 + arm(e));
        return;
    };
    ready(ctx, 2);
    show(first.wait_until(seconds(10)));
    println(token.is_cancelled());
    show(second.wait_cancellable(token, seconds(10)));
    guard.close();
    let third = try ctx.signals.watch(terminate) else { return; };
    let passed = CancelToken.new();
    concurrent { spawn watch_async(move third, token, passed); }
    println(passed.is_cancelled());
    let fourth = try ctx.signals.watch(terminate) else { return; };
    ready(ctx, 3);
    let received = CancelToken.new();
    concurrent { spawn receive_async(move fourth, received); }
    println(received.is_cancelled());

    match (ctx.signals.watch(SignalSet(0, false))) {
        Ok(_) => { println(-1); },
        Err(e) => { println(arm(e)); },
    }
    match (ctx.signals.watch(SignalSet.of(Signal.Hangup))) {
        Ok(_) => { println(0); },
        Err(e) => { println(arm(e)); },
    }

    let command = Command.from_path(helper.as_slice());
    let sleeper = try command.spawn(ctx.processes) else (let e) {
        println(200 + arm(e));
        return;
    };
    match (sleeper.send_signal(Signal.Terminate)) {
        Ok(_) => {
            println(0);
            match (sleeper.wait()) {
                Ok(status) => {
                    match (status.signal()) {
                        some(s) => { println(s); },
                        none => { println(-1); },
                    }
                },
                Err(_) => { println(-2); },
            }
        },
        Err(e) => {
            println(arm(e));
            let _ = sleeper.force_stop();
            println(-1);
        },
    }
    first.close();
    second.close();
    println(7);
}
"#;

fn tn_path() -> PathBuf {
    match std::env::var_os("TN_TEST_TN") {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(env!("CARGO_BIN_EXE_tn")),
    }
}

fn build(scratch: &Path) -> PathBuf {
    let source = scratch.join("signal_probe.tn");
    std::fs::write(&source, PROGRAM).unwrap();
    let exe = scratch.join("signal_probe.exe");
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
    let source = scratch.join("signal_child.c");
    std::fs::write(&source, CHILD).unwrap();
    let exe = scratch.join(if cfg!(windows) {
        "signal_child.exe"
    } else {
        "signal_child"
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

#[cfg(windows)]
mod platform {
    #[link(name = "kernel32")]
    extern "system" {
        fn GenerateConsoleCtrlEvent(event: u32, group: u32) -> i32;
    }

    pub fn prepare(command: &mut std::process::Command) {
        use std::os::windows::process::CommandExt;
        // CREATE_NEW_PROCESS_GROUP: the program's group id is its process id.
        command.creation_flags(0x0000_0200);
    }

    pub fn terminate(pid: u32) {
        // CTRL_BREAK_EVENT
        let ok = unsafe { GenerateConsoleCtrlEvent(1, pid) };
        assert!(ok != 0, "GenerateConsoleCtrlEvent failed");
    }
}

#[cfg(unix)]
mod platform {
    pub fn prepare(_command: &mut std::process::Command) {}

    pub fn terminate(pid: u32) {
        let status = std::process::Command::new("kill")
            .arg("-TERM")
            .arg(pid.to_string())
            .status()
            .expect("kill");
        assert!(status.success());
    }
}

#[test]
fn a_program_watches_signals_and_signals_a_child() {
    let s = Scratch::new("os_signal");
    let exe = build(s.path());
    let child = build_child(s.path());
    let mut command = Command::new(&exe);
    command
        .arg(&child)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    platform::prepare(&mut command);
    let mut running = command.spawn().unwrap();
    let pid = running.id();
    let stdout = running.stdout.take().unwrap();
    let mut lines = Vec::new();
    for line in BufReader::new(stdout).lines() {
        let line = line.unwrap().trim_end().to_string();
        if line.starts_with("ready") {
            platform::terminate(pid);
        } else {
            lines.push(line);
        }
    }
    let status = running.wait().unwrap();
    let mut err = String::new();
    if let Some(mut e) = running.stderr.take() {
        use std::io::Read;
        let _ = e.read_to_string(&mut err);
    }
    assert!(status.success(), "{lines:?}\n{err}");
    let mut expected: Vec<&str> = vec![
        // both watchers receive Terminate (2); a later bounded wait times out (100)
        "2", "2", "100",
        // the next signal reaches the watcher and sets the token through cancel_on; a wait with the set token ends
        // with the pending signal first (2)
        "2", "true", "2",
        // Async timeout and cancellation, then delivery to a fresh watcher.
        "true", "true",
        // An empty set is InvalidOptions (arm 0).
        "0",
    ];
    if cfg!(windows) {
        // Hangup is Unsupported; send_signal is Unsupported and the child is stopped
        expected.extend(["11", "11", "-1"]);
    } else {
        // Hangup is watched; send_signal reaches the child, which ends by signal 15
        expected.extend(["0", "0", "15"]);
    }
    expected.push("7");
    assert_eq!(lines, expected, "{err}");
}
