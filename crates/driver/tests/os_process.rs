//! Phase 51 I7 (spec section 2.17): `std.process` end to end. A TypedNative program starts a real
//! child (a small C helper) through `Command`, and the test checks what it printed: exit codes,
//! `output()` with both streams and a limit, a missing program, the piped streams, the environment
//! and working directory, `force_stop`, `detach`, and the finish obligation (a dropped, unwaited
//! child ends the program with its message).
//!
//! Windows and Linux are the enabled targets (`open_root`'s gate is not involved here, but the
//! provider is only built for those two). `TN_TEST_TN` replaces the baked compiler path for a
//! cross-built test binary (`scripts/linux-probe.ps1 -Confinement`).

#![cfg(any(windows, unix))]

use std::path::{Path, PathBuf};
use std::process::Command;
use test_support::scratch::Scratch;

const CHILD: &str = r##"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#include <windows.h>
#else
#include <unistd.h>
#include <fcntl.h>
#include <signal.h>
#include <sys/types.h>
#endif

#ifdef _WIN32
static const char* self_exe(void) {
    static char b[1024];
    GetModuleFileNameA(NULL, b, sizeof(b));
    return b;
}
/* Starts `sleep 60` as a descendant; `inherit_std` lets it hold this process's standard streams. */
static int spawn_sleeper(int inherit_std, long* pid) {
    char cmd[1200];
    STARTUPINFOA si;
    PROCESS_INFORMATION pi;
    snprintf(cmd, sizeof(cmd), "\"%s\" sleep 60", self_exe());
    memset(&si, 0, sizeof(si));
    si.cb = sizeof(si);
    memset(&pi, 0, sizeof(pi));
    if (!CreateProcessA(NULL, cmd, NULL, NULL, inherit_std ? TRUE : FALSE, 0, NULL, NULL, &si, &pi)) return 0;
    *pid = (long)pi.dwProcessId;
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return 1;
}
static int is_alive(long pid) {
    HANDLE h = OpenProcess(SYNCHRONIZE, FALSE, (DWORD)pid);
    DWORD w;
    if (!h) return 0;
    w = WaitForSingleObject(h, 0);
    CloseHandle(h);
    return w == WAIT_TIMEOUT;
}
static void kill_pid(long pid) {
    HANDLE h = OpenProcess(PROCESS_TERMINATE, FALSE, (DWORD)pid);
    if (h) { TerminateProcess(h, 1); CloseHandle(h); }
}
#else
static const char* g_self;
static int spawn_sleeper(int inherit_std, long* pid) {
    pid_t p = fork();
    if (p < 0) return 0;
    if (p == 0) {
        if (!inherit_std) {
            int fd = open("/dev/null", O_RDWR);
            if (fd >= 0) { dup2(fd, 0); dup2(fd, 1); dup2(fd, 2); }
        }
        execl(g_self, g_self, "sleep", "60", (char*)0);
        _exit(127);
    }
    *pid = (long)p;
    return 1;
}
/* A zombie is not alive: its process group was ended and only the reaping is outstanding. */
static int is_alive(long pid) {
    char path[64];
    FILE* f;
    snprintf(path, sizeof(path), "/proc/%ld/stat", pid);
    f = fopen(path, "r");
    if (f) {
        char buf[512];
        size_t n = fread(buf, 1, sizeof(buf) - 1, f);
        char* r;
        fclose(f);
        buf[n] = 0;
        r = strrchr(buf, ')');
        return !(r && r[1] == ' ' && r[2] == 'Z');
    }
    return kill((pid_t)pid, 0) == 0;
}
static void kill_pid(long pid) { kill((pid_t)pid, SIGKILL); }
#endif

#ifndef _WIN32
static void on_term(int sig) { (void)sig; _exit(42); }
#endif

int main(int argc, char** argv) {
    const char* m;
    int i;
    if (argc < 2) return 2;
#ifndef _WIN32
    g_self = argv[0];
#endif
    m = argv[1];
    if (!strcmp(m, "pressure") || !strcmp(m, "slow-cat")) {
        char block[4096];
        int slow = !strcmp(m, "slow-cat");
        if (!slow) {
            for (i = 0; i < 32; i++) {
                memset(block, 'B', sizeof block);
                fwrite(block, 1, sizeof block, stdout);
                fflush(stdout);
                memset(block, 'C', sizeof block);
                fwrite(block, 1, sizeof block, stderr);
                fflush(stderr);
            }
        }
        size_t n;
        while ((n = fread(block, 1, sizeof block, stdin)) != 0) {
            if (slow) {
#ifdef _WIN32
                Sleep(1);
#else
                usleep(1000);
#endif
            }
            fwrite(block, 1, n, stdout);
        }
        return ferror(stdin) || ferror(stdout);
    }
    if (!strcmp(m, "stall")) {
        if (getchar() != 'B') return 6;
        fputs("partial", stdout);
        fflush(stdout);
#ifdef _WIN32
        Sleep(30000);
#else
        sleep(30);
#endif
        return 0;
    }
    if (!strcmp(m, "duplex")) {
        int c;
        for (i = 0; i < 131072; i++) { putchar('B'); fputc('C', stderr); }
        fflush(stdout);
        fflush(stderr);
        while ((c = getchar()) != EOF) putchar(c);
        return 0;
    }
    if (!strcmp(m, "exit")) return atoi(argv[2]);
    if (!strcmp(m, "tree") || !strcmp(m, "tree-sleep") || !strcmp(m, "tree-pipe")) {
        long pid = 0;
        if (!spawn_sleeper(!strcmp(m, "tree-pipe"), &pid)) return 5;
        printf("%ld\n", pid);
        fflush(stdout);
        if (!strcmp(m, "tree-sleep")) {
#ifdef _WIN32
            Sleep(60000);
#else
            sleep(60);
#endif
        }
        return 0;
    }
    if (!strcmp(m, "alive")) {
        puts(is_alive(atol(argv[2])) ? "alive" : "dead");
        return 0;
    }
    if (!strcmp(m, "kill")) {
        kill_pid(atol(argv[2]));
        return 0;
    }
    if (!strcmp(m, "stdinstate")) {
#ifdef _WIN32
        HANDLE h = GetStdHandle(STD_INPUT_HANDLE);
        printf("%s\n", (h == 0 || h == INVALID_HANDLE_VALUE) ? "closed" : "open");
#else
        printf("%s\n", fcntl(0, F_GETFD) == -1 ? "closed" : "open");
#endif
        return 0;
    }
    if (!strcmp(m, "args")) {
        printf("%d\n", argc - 2);
        for (i = 2; i < argc; i++) printf("[%s]\n", argv[i]);
        return 0;
    }
    if (!strcmp(m, "cat")) {
        int c;
        while ((c = getchar()) != EOF) putchar(c);
        return 0;
    }
    if (!strcmp(m, "env")) {
        const char* v = getenv(argv[2]);
        printf("%s\n", v ? v : "(unset)");
        return 0;
    }
    if (!strcmp(m, "pwd")) {
        char b[4096];
#ifdef _WIN32
        GetCurrentDirectoryA(sizeof(b), b);
#else
        if (!getcwd(b, sizeof(b))) return 3;
#endif
        printf("%s\n", b);
        return 0;
    }
    if (!strcmp(m, "spew")) {
        long n = atol(argv[2]);
        const char* which = argv[3];
        char chunk[1000];
        long done = 0;
        int to_out = strcmp(which, "err") != 0;
        int to_err = strcmp(which, "out") != 0;
        while (done < n) {
            long take = n - done < (long)sizeof(chunk) ? n - done : (long)sizeof(chunk);
            if (to_out) { memset(chunk, 'o', sizeof(chunk)); fwrite(chunk, 1, (size_t)take, stdout); fflush(stdout); }
            if (to_err) { memset(chunk, 'e', sizeof(chunk)); fwrite(chunk, 1, (size_t)take, stderr); fflush(stderr); }
            done += take;
        }
        return 0;
    }
    if (!strcmp(m, "term")) {
        /* Reports readiness, then waits; SIGTERM ends it with code 42 (POSIX). */
#ifndef _WIN32
        signal(SIGTERM, on_term);
#endif
        printf("ready\n");
        fflush(stdout);
#ifdef _WIN32
        Sleep(30000);
#else
        sleep(30);
#endif
        return 0;
    }
    if (!strcmp(m, "sleep")) {
#ifdef _WIN32
        Sleep((DWORD)(atoi(argv[2]) * 1000));
#else
        sleep((unsigned)atoi(argv[2]));
#endif
        return 0;
    }
    if (!strcmp(m, "say-sleep")) {
        fputs("partial", stdout);
        if (fflush(stdout)) return 5;
        /* Signal readiness only after the prefix is in the pipe. The
           pipeline fixture runs in a private working directory. */
        if (argc == 4) {
            const char *name = argv[3];
            if (strlen(name) != 10 || strncmp(name, "tn-ready-", 9)
                || name[9] < '0' || name[9] > '7') return 6;
            /* Exceed the stderr pipe capacity so the capture pump has
               already run, including its preceding stdout read. */
            char progress[4096] = {0};
            for (i = 0; i < 32; ++i)
                if (fwrite(progress, 1, sizeof progress, stderr) != sizeof progress) return 8;
            if (fflush(stderr)) return 9;
            FILE *ready = fopen(name, "wbx");
            if (!ready || fclose(ready)) return 7;
        }
#ifdef _WIN32
        Sleep((DWORD)(atoi(argv[2]) * 1000));
#else
        sleep((unsigned)atoi(argv[2]));
#endif
        return 0;
    }
    return 4;
}
"##;

const PROGRAM: &str = r#"import std.context;
import std.process;
import std.process.Command;
import std.process.Stdio;
import std.process.ExitStatus;
import std.process.ProcessError;
import std.process.RunningChild;
import std.process.ProcessLifetimePolicy;
import std.process.WaitError;
import core.cancellation.CancelToken;
import std.time.Deadline;
import std.time.Duration;
import std.fs;
import std.fs.Mode;
import std.fs.OsError;
import std.path.Path;
import core.io;
import core.io.ByteLimit;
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

// An exit code, `-1000` for a status that has none (a signal), `900 + arm` for a failure.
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

// Each line as its length and its first byte (`\r` is dropped so a Windows child prints the same).
function show_text(read bytes: Slice<u8>): void {
    let write i: usize = 0;
    let write count: i64 = 0;
    let write first: i64 = 0 - 1;
    while (i < bytes.len()) {
        if (bytes[i] == 10) {
            println(count);
            println(first);
            count = 0;
            first = 0 - 1;
        } else if (bytes[i] != 13) {
            if (first < 0) {
                first = bytes[i];
            }
            count = count + 1;
        }
        i = i + 1;
    }
}

function helper_command(read helper: Path): Command {
    return Command.from_path(helper.as_slice());
}

function main(ctx: std.context.ProcessContext): void {
    let args = ctx.environment.args();
    let helper = Path.from_text(args.slice()[1].as_slice());
    let work = Path.from_text(args.slice()[2].as_slice());
    if (args.len() > 3) {
        leak(ctx, helper);
        return;
    }
    exit_codes(ctx, helper);
    missing(ctx);
    streams(ctx, helper);
    environment(ctx, helper, work);
    captured(ctx, helper);
    stopping(ctx, helper);
    structured(ctx, helper);
    shaping(ctx, helper);
    groups(ctx, helper);
    files(ctx, helper, work);
    cooperative(ctx, helper);
    deadlines(ctx, helper);
    cancellation(ctx, helper);
}

function leak(read ctx: std.context.ProcessContext, read helper: Path): void {
    let command = helper_command(helper);
    command.arg("exit");
    command.arg("0");
    command.stdin(Stdio.Discard);
    command.stdout(Stdio.Discard);
    command.stderr(Stdio.Discard);
    let child = try command.spawn(ctx.processes) else (let error) {
        println(900 + arm(error));
        return;
    };
    println("leaking");
    // The child goes out of scope without `wait`, `force_stop` or `detach`.
}

function exit_codes(read ctx: std.context.ProcessContext, read helper: Path): void {
    let seven = helper_command(helper);
    seven.arg("exit");
    seven.arg("7");
    seven.stdin(Stdio.Discard);
    seven.stdout(Stdio.Discard);
    seven.stderr(Stdio.Discard);
    let child = try seven.spawn(ctx.processes) else (let error) {
        println(900 + arm(error));
        return;
    };
    show_status(child.wait());
    let zero = helper_command(helper);
    zero.arg("exit");
    zero.arg("0");
    zero.stdin(Stdio.Discard);
    zero.stdout(Stdio.Discard);
    zero.stderr(Stdio.Discard);
    let second = try zero.spawn(ctx.processes) else (let error) {
        println(900 + arm(error));
        return;
    };
    match (second.wait()) {
        Ok(status) => { println(status.success()); },
        Err(_) => { println(-1); },
    }
}

function missing(read ctx: std.context.ProcessContext): void {
    let command = Command.new("tn-definitely-not-a-program-0123");
    let child = try command.spawn(ctx.processes) else (let error) {
        println(arm(error));
        return;
    };
    show_status(child.wait());
}

function streams(read ctx: std.context.ProcessContext, read helper: Path): void {
    let command = helper_command(helper);
    command.arg("cat");
    command.stdin(Stdio.Pipe);
    command.stdout(Stdio.Pipe);
    command.stderr(Stdio.Discard);
    let child = try command.spawn(ctx.processes) else (let error) {
        println(900 + arm(error));
        return;
    };
    let write input = child.stdin();
    let hello = Path.from_str("hello");
    match (input.write_bytes(hello.as_slice().as_bytes())) {
        Ok(n) => { println(n); },
        Err(_) => { println(-1); },
    }
    child.close_stdin();
    let write output = child.stdout();
    let buf = array.Array<u8>.new();
    buf.resize(16, 0);
    match (output.read_bytes(write buf.slice_mut())) {
        Ok(n) => {
            println(n);
            println(buf.slice()[0]);
        },
        Err(_) => { println(-1); },
    }
    match (output.read_bytes(write buf.slice_mut())) {
        Ok(n) => { println(n); },
        Err(_) => { println(-1); },
    }
    show_status(child.wait());
    // A stream that was not piped is `InvalidMode`.
    let plain = helper_command(helper);
    plain.arg("exit");
    plain.arg("0");
    plain.stdin(Stdio.Discard);
    plain.stdout(Stdio.Discard);
    plain.stderr(Stdio.Discard);
    let quiet = try plain.spawn(ctx.processes) else (let error) {
        println(900 + arm(error));
        return;
    };
    let write silent = quiet.stdout();
    match (silent.read_bytes(write buf.slice_mut())) {
        Ok(_) => { println(-1); },
        Err(e) => { println(arm(e)); },
    }
    show_status(quiet.wait());
}

function environment(read ctx: std.context.ProcessContext, read helper: Path, read work: Path): void {
    let env = helper_command(helper);
    env.arg("env");
    env.arg("TN_PROBE");
    env.env("TN_PROBE", "set-by-the-parent");
    match (env.output(ctx.processes, ByteLimit.Unlimited, ByteLimit.Unlimited)) {
        Ok(out) => {
            show_text(out.stdout.slice());
            println(out.stderr.len());
        },
        Err(_) => { println(-1); },
    }
    let cleared = helper_command(helper);
    cleared.arg("env");
    cleared.arg("TN_PROBE");
    cleared.env_clear();
    match (cleared.output(ctx.processes, ByteLimit.Unlimited, ByteLimit.Unlimited)) {
        Ok(out) => { show_text(out.stdout.slice()); },
        Err(_) => { println(-1); },
    }
    let where_am_i = helper_command(helper);
    where_am_i.arg("pwd");
    where_am_i.cwd(work.as_slice());
    match (where_am_i.output(ctx.processes, ByteLimit.Unlimited, ByteLimit.Unlimited)) {
        Ok(out) => {
            // The working directory the child saw ends with the directory this program passed.
            println(out.stdout.len() > 4);
        },
        Err(_) => { println(-1); },
    }
    let nowhere = helper_command(helper);
    nowhere.arg("pwd");
    nowhere.cwd(Path.from_str("tn-no-such-directory-0123").as_slice());
    match (nowhere.output(ctx.processes, ByteLimit.Unlimited, ByteLimit.Unlimited)) {
        Ok(_) => { println(-1); },
        Err(failure) => {
            match (failure) {
                .Os(e) => { println(arm(e)); },
                .OutputLimitExceeded(_) => { println(-2); },
                .TimedOut(_) => { println(-3); },
                .Cancelled(_) => { println(-4); },
            }
        },
    }
}

function captured(read ctx: std.context.ProcessContext, read helper: Path): void {
    // Both streams fill their pipes: they are drained concurrently, so this finishes.
    let both = helper_command(helper);
    both.arg("spew");
    both.arg("300000");
    both.arg("both");
    match (both.output(ctx.processes, ByteLimit.Unlimited, ByteLimit.Unlimited)) {
        Ok(out) => {
            println(out.stdout.len());
            println(out.stderr.len());
            println(out.status.success());
        },
        Err(_) => { println(-1); },
    }
    // A limit stops the child and keeps what was captured up to the bound.
    let limited = helper_command(helper);
    limited.arg("spew");
    limited.arg("2000000");
    limited.arg("out");
    match (limited.output(ctx.processes, ByteLimit.Limited(1000), ByteLimit.Unlimited)) {
        Ok(_) => { println(-1); },
        Err(failure) => {
            match (failure) {
                .OutputLimitExceeded(out) => {
                    println(out.stdout.len());
                    println(out.status.success());
                },
                .Os(_) => { println(-2); },
                .TimedOut(_) => { println(-3); },
                .Cancelled(_) => { println(-4); },
            }
        },
    }
    // The arguments reach the child unchanged.
    let spaced = helper_command(helper);
    spaced.arg("args");
    spaced.arg("a b");
    spaced.arg("");
    match (spaced.output(ctx.processes, ByteLimit.Unlimited, ByteLimit.Unlimited)) {
        Ok(out) => { println(out.stdout.len() > 6); },
        Err(_) => { println(-1); },
    }
}

function structured(read ctx: std.context.ProcessContext, read helper: Path): void {
    // The body writes to the child, ends its input and reads the answer; `run` reaps the child.
    let command = helper_command(helper);
    command.arg("cat");
    command.stdin(Stdio.Pipe);
    command.stdout(Stdio.Pipe);
    command.stderr(Stdio.Discard);
    let body = (write child: RunningChild) => {
        let write input = child.stdin();
        let hello = Path.from_str("hello");
        match (input.write_bytes(hello.as_slice().as_bytes())) {
            Ok(n) => { println(n); },
            Err(_) => { println(-1); },
        }
        child.close_stdin();
        let write output = child.stdout();
        let buf = array.Array<u8>.new();
        buf.resize(16, 0);
        match (output.read_bytes(write buf.slice_mut())) {
            Ok(n) => { println(n); },
            Err(_) => { println(-1); },
        }
    };
    show_status(command.run(ctx.processes, body));
    // `stop` ends a child that would run for a long time; `run` still waits for it.
    let sleeper = helper_command(helper);
    sleeper.arg("sleep");
    sleeper.arg("60");
    sleeper.stdin(Stdio.Discard);
    sleeper.stdout(Stdio.Discard);
    sleeper.stderr(Stdio.Discard);
    let stopper = (write child: RunningChild) => { child.stop(); };
    match (sleeper.run(ctx.processes, stopper)) {
        Ok(status) => { println(status.success()); },
        Err(_) => { println(-1); },
    }
    // A program that does not exist: `run` reports it and never calls the body.
    let missing = Command.new("tn-definitely-not-a-program-0123");
    let never = (write child: RunningChild) => { println(-99); };
    match (missing.run(ctx.processes, never)) {
        Ok(_) => { println(-1); },
        Err(e) => { println(arm(e)); },
    }
}

function shaping(read ctx: std.context.ProcessContext, read helper: Path): void {
    // `env_remove` drops an inherited variable, and one set earlier in the same command.
    let inherited = helper_command(helper);
    inherited.arg("env");
    inherited.arg("PATH");
    inherited.env_remove("PATH");
    match (inherited.output(ctx.processes, ByteLimit.Unlimited, ByteLimit.Unlimited)) {
        Ok(out) => { show_text(out.stdout.slice()); },
        Err(_) => { println(-1); },
    }
    let again = helper_command(helper);
    again.arg("env");
    again.arg("TN_PROBE");
    again.env("TN_PROBE", "set");
    again.env_remove("TN_PROBE");
    match (again.output(ctx.processes, ByteLimit.Unlimited, ByteLimit.Unlimited)) {
        Ok(out) => { show_text(out.stdout.slice()); },
        Err(_) => { println(-1); },
    }
    // A closed stdin: the child is given no input stream, so it reads end of input.
    let closed = helper_command(helper);
    closed.arg("stdinstate");
    closed.stdin(Stdio.Close);
    closed.stdout(Stdio.Pipe);
    closed.stderr(Stdio.Discard);
    let child = try closed.spawn(ctx.processes) else (let error) {
        println(900 + arm(error));
        return;
    };
    let write output = child.stdout();
    let buf = array.Array<u8>.new();
    buf.resize(16, 0);
    match (output.read_bytes(write buf.slice_mut())) {
        Ok(_) => { println(buf.slice()[0]); },
        Err(_) => { println(-1); },
    }
    show_status(child.wait());
}

// The first byte of what `alive PID` printed: 97 (`a`, alive) or 100 (`d`, dead).
function alive_first_byte(read ctx: std.context.ProcessContext, read helper: Path, read pid: Path): i64 {
    let command = helper_command(helper);
    command.arg("alive");
    command.arg_path(pid.as_slice());
    match (command.output(ctx.processes, ByteLimit.Unlimited, ByteLimit.Unlimited)) {
        Ok(out) => {
            if (out.stdout.len() == 0) {
                return 0 - 1;
            }
            return out.stdout.slice()[0];
        },
        Err(_) => { return 0 - 2; },
    }
}

// Starts a child that leaves a descendant behind, then ends the child by `wait` or `force_stop`,
// and reports whether the descendant is still there.
function group_case(read ctx: std.context.ProcessContext, read helper: Path, read mode: string, managed: bool, stop: bool): void {
    let command = helper_command(helper);
    command.arg(mode);
    command.stdin(Stdio.Discard);
    command.stdout(Stdio.Pipe);
    command.stderr(Stdio.Discard);
    if (managed) {
        command.lifetime(ProcessLifetimePolicy.ManagedGroup);
    }
    let child = try command.spawn(ctx.processes) else (let error) {
        println(900 + arm(error));
        return;
    };
    let write output = child.stdout();
    let buf = array.Array<u8>.new();
    buf.resize(32, 0);
    let write got: usize = 0;
    match (output.read_bytes(write buf.slice_mut())) {
        Ok(n) => { got = n; },
        Err(_) => { got = 0; },
    }
    if (stop) {
        match (child.force_stop()) {
            Ok(status) => { println(status.success()); },
            Err(_) => { println(-1); },
        }
    } else {
        match (child.wait()) {
            Ok(status) => { println(status.success()); },
            Err(_) => { println(-1); },
        }
    }
    let pid = array.Array<u8>.new();
    let write i: usize = 0;
    while (i < got) {
        let b = buf.slice()[i];
        if (b == 10 || b == 13) {
            break;
        }
        pid.push(b);
        i = i + 1;
    }
    let pid_path = Path.from_bytes(pid.slice());
    let write last: i64 = 0;
    let write tries: i64 = 0;
    // Tearing a managed group down may take a moment to be observable.
    while (tries < 40) {
        last = alive_first_byte(ctx, helper, pid_path);
        if (!managed || last == 100) {
            break;
        }
        tries = tries + 1;
    }
    println(last);
    let cleanup = helper_command(helper);
    cleanup.arg("kill");
    cleanup.arg_path(pid_path.as_slice());
    match (cleanup.output(ctx.processes, ByteLimit.Unlimited, ByteLimit.Unlimited)) {
        Ok(_) => { },
        Err(_) => { },
    }
}

function groups(read ctx: std.context.ProcessContext, read helper: Path): void {
    group_case(ctx, helper, "tree", false, false);
    group_case(ctx, helper, "tree", true, false);
    group_case(ctx, helper, "tree-sleep", false, true);
    group_case(ctx, helper, "tree-sleep", true, true);
    // A descendant that keeps the captured streams open does not keep `output()` waiting.
    let held = helper_command(helper);
    held.arg("tree-pipe");
    held.lifetime(ProcessLifetimePolicy.ManagedGroup);
    match (held.output(ctx.processes, ByteLimit.Unlimited, ByteLimit.Unlimited)) {
        Ok(out) => { println(out.stdout.len() > 0); },
        Err(_) => { println(-1); },
    }
}

function stopping(read ctx: std.context.ProcessContext, read helper: Path): void {
    let sleeper = helper_command(helper);
    sleeper.arg("sleep");
    sleeper.arg("60");
    sleeper.stdin(Stdio.Discard);
    sleeper.stdout(Stdio.Discard);
    sleeper.stderr(Stdio.Discard);
    let child = try sleeper.spawn(ctx.processes) else (let error) {
        println(900 + arm(error));
        return;
    };
    match (child.force_stop()) {
        Ok(status) => { println(status.success()); },
        Err(_) => { println(-1); },
    }
    let brief = helper_command(helper);
    brief.arg("sleep");
    brief.arg("1");
    brief.stdin(Stdio.Discard);
    brief.stdout(Stdio.Discard);
    brief.stderr(Stdio.Discard);
    let other = try brief.spawn(ctx.processes) else (let error) {
        println(900 + arm(error));
        return;
    };
    other.detach();
    println("detached");
}
// A file-backed stream (section 2.19): `cat` reads its input from one file and writes to another.
function files(read ctx: std.context.ProcessContext, read helper: Path, read work: Path): void {
    let root = try ctx.filesystem.open_root(work.as_slice()) else (let error) {
        println(900 + arm(error));
        return;
    };
    let seed = try root.open(Path.from_str("fin.txt").as_slice(), Mode.Write { writes: .AtCursor, existing: .Truncate, absent: .Create }) else (let error) {
        println(900 + arm(error));
        return;
    };
    let payload = Path.from_str("filedata");
    match (seed.write_bytes(payload.as_slice().as_bytes())) {
        Ok(n) => { println(n); },
        Err(_) => { println(-1); },
    }
    let _ = seed.close();
    let input = try root.open_read(Path.from_str("fin.txt").as_slice()) else (let error) {
        println(900 + arm(error));
        return;
    };
    let output = try root.open(Path.from_str("fout.txt").as_slice(), Mode.Write { writes: .AtCursor, existing: .Truncate, absent: .Create }) else (let error) {
        println(900 + arm(error));
        return;
    };
    let command = helper_command(helper);
    command.arg("cat");
    command.stdin_file(input);
    command.stdout_file(output);
    command.stderr(Stdio.Discard);
    let child = try command.spawn(ctx.processes) else (let error) {
        println(900 + arm(error));
        return;
    };
    show_status(child.wait());
    let back = try root.open_read(Path.from_str("fout.txt").as_slice()) else (let error) {
        println(900 + arm(error));
        return;
    };
    let buf = array.Array<u8>.new();
    buf.resize(32, 0);
    match (back.read_bytes(write buf.slice_mut())) {
        Ok(n) => {
            println(n);
            println(buf.slice()[0]);
        },
        Err(_) => { println(-1); },
    }
}
// Cooperative termination (section 2.20): ask the child to end, wait, and escalate if it cannot.
function cooperative(read ctx: std.context.ProcessContext, read helper: Path): void {
    let command = helper_command(helper);
    command.arg("term");
    command.stdin(Stdio.Discard);
    command.stdout(Stdio.Pipe);
    command.stderr(Stdio.Discard);
    let child = try command.spawn(ctx.processes) else (let error) {
        println(900 + arm(error));
        return;
    };
    // The child reports it is ready (its handler is installed) before it is asked to stop.
    let buf = array.Array<u8>.new();
    buf.resize(6, 0);
    let stream = child.stdout();
    match (stream.read_bytes(write buf.slice_mut())) {
        Ok(n) => { println(n); },
        Err(_) => { println(-1); },
    }
    match (child.request_stop()) {
        Ok(_) => {
            println("asked");
            show_status(child.wait());
        },
        Err(e) => {
            println(arm(e));
            show_status(child.force_stop());
        },
    }
}

// Deadlines (section 2.22): a capture is stopped when it passes, `wait_until` leaves the child alive.
function deadlines(read ctx: std.context.ProcessContext, read helper: Path): void {
    let slow = helper_command(helper);
    slow.arg("say-sleep");
    slow.arg("60");
    let soon = Deadline.after(Duration(400000000));
    match (slow.output_until(ctx.processes, ByteLimit.Unlimited, ByteLimit.Unlimited, soon)) {
        Ok(_) => { println(-1); },
        Err(failure) => {
            match (failure) {
                .TimedOut(out) => {
                    println(out.stdout.len());
                    println(out.status.success());
                },
                .OutputLimitExceeded(_) => { println(-2); },
                .Os(_) => { println(-3); },
                .Cancelled(_) => { println(-4); },
            }
        },
    }
    let quick = helper_command(helper);
    quick.arg("exit");
    quick.arg("0");
    let later = Deadline.after(Duration(60000000000));
    match (quick.output_until(ctx.processes, ByteLimit.Unlimited, ByteLimit.Unlimited, later)) {
        Ok(out) => { println(out.status.success()); },
        Err(_) => { println(-1); },
    }
    let sleeper = helper_command(helper);
    sleeper.arg("sleep");
    sleeper.arg("60");
    sleeper.stdin(Stdio.Discard);
    sleeper.stdout(Stdio.Discard);
    sleeper.stderr(Stdio.Discard);
    let child = try sleeper.spawn(ctx.processes) else (let error) {
        println(900 + arm(error));
        return;
    };
    match (child.wait_until(Deadline.after(Duration(200000000)))) {
        Ok(_) => { println("ended"); },
        Err(failure) => {
            match (failure) {
                .TimedOut => { println("timed out"); },
                .Cancelled => { println("cancelled"); },
                .Os(_) => { println("error"); },
            }
        },
    }
    match (child.force_stop()) {
        Ok(status) => { println(status.success()); },
        Err(_) => { println(-1); },
    }
    let brief = helper_command(helper);
    brief.arg("exit");
    brief.arg("3");
    brief.stdin(Stdio.Discard);
    brief.stdout(Stdio.Discard);
    brief.stderr(Stdio.Discard);
    let ended = try brief.spawn(ctx.processes) else (let error) {
        println(900 + arm(error));
        return;
    };
    match (ended.wait_until(Deadline.after(Duration(60000000000)))) {
        Ok(status) => {
            match (status.code()) {
                some(code) => { println(code); },
                none => { println(-1000); },
            }
        },
        Err(_) => { println(-1); },
    }
    match (ended.wait_until(Deadline.after(Duration(1000000)))) {
        Ok(_) => { println(-1); },
        Err(failure) => {
            match (failure) {
                .Os(e) => { println(arm(e)); },
                .TimedOut => { println(-2); },
                .Cancelled => { println(-4); },
            }
        },
    }
}

// Cancellation tokens (section 2.23): the flag is shared by clones, and a set token ends a wait or a
// capture that would otherwise run for a minute. The cross-thread cases are in the runtime tests.
function cancellation(read ctx: std.context.ProcessContext, read helper: Path): void {
    let token = CancelToken.new();
    println(token.is_cancelled());
    let twin = token.clone();
    twin.cancel();
    println(token.is_cancelled());
    let sleeper = helper_command(helper);
    sleeper.arg("sleep");
    sleeper.arg("60");
    sleeper.stdin(Stdio.Discard);
    sleeper.stdout(Stdio.Discard);
    sleeper.stderr(Stdio.Discard);
    let child = try sleeper.spawn(ctx.processes) else (let error) {
        println(900 + arm(error));
        return;
    };
    match (child.wait_cancellable(token, Deadline.never())) {
        Ok(_) => { println("ended"); },
        Err(failure) => {
            match (failure) {
                .Cancelled => { println("cancelled"); },
                .TimedOut => { println("timed out"); },
                .Os(_) => { println("error"); },
            }
        },
    }
    match (child.force_stop()) {
        Ok(status) => { println(status.success()); },
        Err(_) => { println(-1); },
    }
    let slow = helper_command(helper);
    slow.arg("say-sleep");
    slow.arg("60");
    match (slow.output_cancellable(ctx.processes, ByteLimit.Unlimited, ByteLimit.Unlimited, token, Deadline.never())) {
        Ok(_) => { println("finished"); },
        Err(failure) => {
            match (failure) {
                .Cancelled(_) => { println("cancelled"); },
                .TimedOut(_) => { println("timed out"); },
                .OutputLimitExceeded(_) => { println("limit"); },
                .Os(_) => { println("error"); },
            }
        },
    }
    let fresh = CancelToken.signaled();
    let quick = helper_command(helper);
    quick.arg("exit");
    quick.arg("0");
    match (quick.output_cancellable(ctx.processes, ByteLimit.Unlimited, ByteLimit.Unlimited, fresh, Deadline.after(Duration(60000000000)))) {
        Ok(out) => { println(out.status.success()); },
        Err(_) => { println(-1); },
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
    let source = scratch.join("process_probe.tn");
    std::fs::write(&source, PROGRAM).unwrap();
    let exe = scratch.join("process_probe.exe");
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
    let source = scratch.join("tn_child.c");
    std::fs::write(&source, CHILD).unwrap();
    let exe = scratch.join(if cfg!(windows) {
        "tn_child.exe"
    } else {
        "tn_child"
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
fn a_program_starts_pipes_captures_and_stops_real_children() {
    let s = Scratch::new("os_process");
    let exe = build(s.path());
    let child = build_child(s.path());
    let work = s.path().join("work");
    std::fs::create_dir_all(&work).unwrap();

    let out = Command::new(&exe).arg(&child).arg(&work).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(
        out.status.success(),
        "{text}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: Vec<&str> = text.lines().collect();
    let expected: Vec<String> = vec![
        "7".into(),    // exit 7
        "true".into(), // exit 0 is a success
        "3".into(),    // a program that does not exist: NotFound
        "5".into(),    // 5 bytes written to the child's stdin
        "5".into(),    // 5 bytes read back from `cat`
        "104".into(),  // 'h'
        "0".into(),    // end of the stream
        "0".into(),    // cat's exit code
        "1".into(),    // a stream that was not piped: InvalidMode
        "0".into(),    // that child's exit code
        "17".into(),   // "set-by-the-parent": its length
        "115".into(),  // 's'
        "0".into(),    // its stderr is empty
        "7".into(),    // "(unset)" after env_clear: its length
        "40".into(),   // '('
        "true".into(), // the child saw a working directory
        "3".into(),    // a working directory that does not exist: NotFound
        "300000".into(),
        "300000".into(),
        "true".into(),
        "1000".into(),  // the bytes kept when the limit stopped the child
        "false".into(), // the stopped child did not succeed
        "true".into(),  // the arguments reached the child
        "false".into(), // force_stop: not a success
        "detached".into(),
        "5".into(),     // run: 5 bytes written to the child
        "5".into(),     // run: 5 bytes read back
        "0".into(),     // run: cat's exit code, after the child was reaped
        "false".into(), // run + stop: the stopped child did not succeed
        "3".into(),     // run on a missing program: NotFound, and the body never ran
        "7".into(),     // env_remove("PATH"): the child sees "(unset)" (length)
        "40".into(),    // '('
        "7".into(),     // set then removed: "(unset)"
        "40".into(),
        "99".into(),    // a closed stdin: the child reports "closed" (the byte 'c')
        "0".into(),     // that child's exit code
        "true".into(),  // IsolatedChild + wait: the leader succeeded ...
        "97".into(),    // ... and its descendant is still alive
        "true".into(),  // ManagedGroup + wait ...
        "100".into(),   // ... the descendant is gone
        "false".into(), // IsolatedChild + force_stop ...
        "97".into(),    // ... the descendant is still alive
        "false".into(), // ManagedGroup + force_stop ...
        "100".into(),   // ... the descendant is gone
        "true".into(),  // a managed output() with a descendant holding the streams open returns
        "8".into(),     // files: 8 bytes written to the input file
        "0".into(),     // files: cat's exit code
        "8".into(),     // files: 8 bytes in the output file ...
        "102".into(),   // ... starting with 'f'
        "6".into(),     // cooperative: the child said "ready"
    ];
    let mut expected = expected;
    if cfg!(windows) {
        // A cooperative request is Unsupported there (arm 11); the child is then force-stopped.
        expected.push("11".into());
        expected.push("1".into());
    } else {
        expected.push("asked".into());
        expected.push("42".into());
    }
    // deadlines: output_until stopped the slow child and kept its 7 bytes; a generous deadline
    // succeeds; wait_until timed out with the child alive, force_stop then ended it; a child that
    // ended by the deadline gave its code; a second wait_until on it is InvalidMode (arm 1).
    for line in ["7", "false", "true", "timed out", "false", "3", "1"] {
        expected.push(line.into());
    }
    // cancellation: the flag is shared by clones; a set token ends `wait_cancellable` with the child
    // alive (force_stop then ends it) and `output_cancellable`; an unset one lets a child finish.
    for line in ["false", "true", "cancelled", "false", "cancelled", "true"] {
        expected.push(line.into());
    }
    assert_eq!(lines, expected, "{text}");
}

#[test]
fn dropping_a_child_without_wait_or_detach_ends_the_program() {
    let s = Scratch::new("os_process_leak");
    let exe = build(s.path());
    let child = build_child(s.path());
    let work = s.path().join("work");
    std::fs::create_dir_all(&work).unwrap();

    let out = Command::new(&exe)
        .arg(&child)
        .arg(&work)
        .arg("leak")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "the leak must end the program");
    assert!(
        stderr.contains("typednative: child process dropped without wait or detach"),
        "{stderr}"
    );
}

#[test]
fn structured_capture_and_pipelines() {
    run_pipeline_fixture(include_str!("os_pipeline.tn"), 30);
}

#[test]
#[ignore = "1000 child processes and 32 concurrent pipelines per memory mode"]
fn process_stress() {
    run_pipeline_fixture(include_str!("os_stress.tn"), 240);
}

fn run_pipeline_fixture(source: &str, timeout_secs: u64) {
    let scratch = Scratch::new("os_pipeline");
    let dir = scratch.path();
    let helper = build_child(dir);
    let src = dir.join("pipeline.tn");
    std::fs::write(&src, source).unwrap();
    // The Phase 51 matrix already supplies the mode through TN_TEST_TN.
    let modes: &[bool] = match std::env::var("TN_PHASE51_MODE").as_deref() {
        Ok("gc") => &[false],
        Ok("no-gc") => &[true],
        _ => &[false, true],
    };
    for &no_gc in modes {
        let exe = dir.join(if no_gc { "owned.exe" } else { "gc.exe" });
        let mut build = Command::new(tn_path());
        build
            .current_dir(dir)
            .arg("build")
            .arg(&src)
            .arg("-o")
            .arg(&exe);
        if no_gc && modes.len() == 2 {
            build.arg("--no-gc");
        }
        let output = build.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let mut run = Command::new(&exe)
            .current_dir(dir)
            .arg(&helper)
            .spawn()
            .expect("launch pipeline fixture");
        let start = std::time::Instant::now();
        loop {
            if let Some(status) = run.try_wait().unwrap() {
                assert!(status.success(), "no_gc={no_gc} {status}");
                break;
            }
            if start.elapsed().as_secs() > timeout_secs {
                let _ = run.kill();
                let _ = run.wait();
                panic!("pipeline stalled, no_gc={no_gc}");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

// Compile only. These examples must never reach native execution.
#[test]
fn child_streams_cannot_outlive_their_owner() {
    let scratch = Scratch::new("child_borrows");
    let source = include_str!("os_child_borrows.tn");
    let input = scratch.path().join("child_borrows.tn");
    std::fs::write(&input, source).unwrap();
    let result = Command::new(tn_path())
        .current_dir(scratch.path())
        .arg("build")
        .arg(&input)
        .output()
        .unwrap();
    let diagnostics = String::from_utf8_lossy(&result.stderr);
    assert!(!result.status.success(), "accepted dangling child streams");
    for (snippet, code) in [
        ("let status = child.wait()", "E1101"),
        ("child.detach()", "E1101"),
        ("child.force_stop()", "E1101"),
        ("child.shutdown(", "E1101"),
        ("child.try_wait()", "E1101"),
        ("function escape(", "E5410"),
        ("function callback(", "E5410"),
        ("try child.wait()", "E1101"),
        ("await child.wait_async()", "E1101"),
        ("function retain_child(", "E5410"),
        ("function wrapped(", "E5410"),
    ] {
        let line = source.lines().position(|s| s.contains(snippet)).unwrap() + 1;
        assert!(
            diagnostics.lines().any(|s| {
                s.contains(&format!("child_borrows.tn:{line}:"))
                    && s.contains(&format!("error[{code}]"))
            }),
            "missing {code} for {snippet}\n{diagnostics}"
        );
    }
}
