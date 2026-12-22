//! Phase 51 section 2.35: the runtime signal layer. A C driver compiled with the shared runtime runs itself as a
//! child (on Windows in a process group of its own, so it can send itself `CTRL_BREAK_EVENT`) and checks that two
//! watchers each receive a signal, that repeated signals of one kind coalesce, that a deadline and a token end a
//! wait, that `cancel_on` sets a token, that a disposition another party chose is not replaced without `take_over`
//! (POSIX), that `Hangup` is `Unsupported` on Windows, and that after the last watcher closes the default
//! disposition is back: the child's final self-signal ends it.
//!
//! Skipped when `clang` is not on `PATH`.

use std::path::{Path, PathBuf};
use std::process::Command;

fn clang_available() -> bool {
    Command::new("clang")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn repo_root() -> PathBuf {
    match std::env::var_os("TN_TEST_REPO_ROOT") {
        Some(root) => PathBuf::from(root),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(".."),
    }
}

const DRIVER: &str = r##"
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#if !defined(_WIN32)
#include <unistd.h>
#include <signal.h>
#include <sys/wait.h>
#endif

int64_t tn_os_signal_watch(uint64_t mask, int64_t take_over, int64_t token);
int64_t tn_os_signal_wait(int64_t handle, int64_t timeout_ms, int64_t token);
int64_t tn_os_signal_close(int64_t handle);
int64_t tn_cancel_new(int64_t wake);
int64_t tn_cancel_is_set(int64_t token);
int64_t tn_cancel_signal(int64_t token);
int64_t tn_cancel_release(int64_t token);

#define INTERRUPT 2u
#define TERMINATE 4u
#define HANGUP 8u

static int64_t ms_since(int64_t start) { return (tn_clock_monotonic_ns() - start) / 1000000; }

static void raise_terminate(void) {
#if defined(_WIN32)
    GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, GetCurrentProcessId());
#else
    kill(getpid(), SIGTERM);
#endif
}

#if !defined(_WIN32)
static void user_handler(int s) { (void)s; }
#endif

static int child(void) {
    int64_t a = tn_os_signal_watch(TERMINATE, 0, 0);
    int64_t b = tn_os_signal_watch(TERMINATE | INTERRUPT, 0, 0);
    int64_t start;
    printf("watch_a_ok=%d\n", a > 0);
    printf("watch_b_ok=%d\n", b > 0);
    printf("empty_mask=%lld\n", (long long)tn_os_signal_watch(0, 0, 0));
    raise_terminate();
    printf("a_got=%lld\n", (long long)tn_os_signal_wait(a, 5000, 0));
    printf("b_got=%lld\n", (long long)tn_os_signal_wait(b, 5000, 0));
    /* three quick signals of one kind coalesce to at least one and at most three events */
    raise_terminate(); raise_terminate(); raise_terminate();
    {
        int64_t first = tn_os_signal_wait(a, 5000, 0);
        int extra = 0;
#if defined(_WIN32)
        Sleep(300);
#else
        usleep(100000);
#endif
        while (tn_os_signal_wait(a, 0, 0) == 2) extra++;
        printf("coalesce_first=%lld\n", (long long)first);
        printf("coalesce_extra_ok=%d\n", extra <= 2);
    }
    while (tn_os_signal_wait(b, 300, 0) == 2) { }
    start = tn_clock_monotonic_ns();
    printf("timeout=%lld\n", (long long)tn_os_signal_wait(a, 50, 0));
    printf("timeout_elapsed_ok=%d\n", ms_since(start) >= 45);
    {
        int64_t token = tn_cancel_new(1);
        tn_cancel_signal(token);
        start = tn_clock_monotonic_ns();
        printf("cancelled=%lld\n", (long long)tn_os_signal_wait(a, 5000, token));
        printf("cancelled_fast=%d\n", ms_since(start) < 200);
        tn_cancel_release(token);
    }
    {
        int64_t token = tn_cancel_new(1);
        int64_t reg = tn_os_signal_watch(TERMINATE, 0, token);
        int64_t spins = 0;
        printf("cancel_on_ok=%d\n", reg > 0);
        raise_terminate();
        while (!tn_cancel_is_set(token) && spins < 500) {
#if defined(_WIN32)
            Sleep(10);
#else
            usleep(10000);
#endif
            spins++;
        }
        printf("cancel_on_set=%lld\n", (long long)tn_cancel_is_set(token));
        tn_os_signal_close(reg);
        tn_cancel_release(token);
    }
    while (tn_os_signal_wait(a, 300, 0) == 2) { }
#if defined(_WIN32)
    printf("hangup=%lld\n", (long long)tn_os_signal_watch(HANGUP, 0, 0));
#else
    {
        struct sigaction user, now;
        int64_t h;
        memset(&user, 0, sizeof user);
        user.sa_handler = user_handler;
        sigaction(SIGHUP, &user, 0);
        printf("hangup=%lld\n", (long long)tn_os_signal_watch(HANGUP, 0, 0));
        sigaction(SIGHUP, 0, &now);
        printf("kept_user=%d\n", now.sa_handler == user_handler);
        h = tn_os_signal_watch(HANGUP, 1, 0);
        printf("take_over_ok=%d\n", h > 0);
        kill(getpid(), SIGHUP);
        printf("hup_got=%lld\n", (long long)tn_os_signal_wait(h, 5000, 0));
        tn_os_signal_close(h);
        sigaction(SIGHUP, 0, &now);
        printf("restored_user=%d\n", now.sa_handler == user_handler);
    }
#endif
    printf("close_a=%lld\n", (long long)tn_os_signal_close(a));
    printf("close_b=%lld\n", (long long)tn_os_signal_close(b));
    printf("done\n");
    fflush(stdout);
    /* the default disposition is back: this ends the process */
    raise_terminate();
#if defined(_WIN32)
    Sleep(5000);
#else
    sleep(5);
#endif
    printf("survived\n");
    return 0;
}

int main(int argc, char** argv) {
    setvbuf(stdout, 0, _IONBF, 0);
    if (argc > 1 && !strcmp(argv[1], "child")) return child();
#if defined(_WIN32)
    {
        char cmd[1024];
        STARTUPINFOA si;
        PROCESS_INFORMATION pi;
        DWORD code = 0;
        snprintf(cmd, sizeof cmd, "\"%s\" child", argv[0]);
        memset(&si, 0, sizeof si);
        si.cb = sizeof si;
        si.dwFlags = STARTF_USESTDHANDLES;
        si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
        si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
        si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
        if (!CreateProcessA(0, cmd, 0, 0, TRUE, CREATE_NEW_PROCESS_GROUP, 0, 0, &si, &pi)) return 2;
        WaitForSingleObject(pi.hProcess, 30000);
        GetExitCodeProcess(pi.hProcess, &code);
        printf("child_end=%s\n", code == 0xC000013A ? "signal" : "other");
    }
#else
    {
        int status = 0;
        pid_t pid = fork();
        if (pid == 0) _exit(child());
        waitpid(pid, &status, 0);
        printf("child_end=%s\n", WIFSIGNALED(status) && WTERMSIG(status) == SIGTERM ? "signal" : "other");
    }
#endif
    return 0;
}
"##;

fn run() -> Result<String, String> {
    let dir = repo_root().join("target").join("runtime_c_tests");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let source = format!(
        "#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n{}{}",
        runtime_c::GC_RUNTIME,
        DRIVER
    );
    let c_path = dir.join("os_signal.c");
    let exe = dir.join("os_signal.exe");
    std::fs::write(&c_path, source).map_err(|e| e.to_string())?;
    let build = Command::new("clang")
        .arg(&c_path)
        .arg("-O0")
        .arg("-Wno-deprecated-declarations")
        .args(cfg!(target_os = "linux").then_some("-lm"))
        .arg("-o")
        .arg(&exe)
        .output()
        .map_err(|e| format!("failed to run clang: {e}"))?;
    if !build.status.success() {
        return Err(format!(
            "clang failed:\n{}",
            String::from_utf8_lossy(&build.stderr)
        ));
    }
    let out = Command::new(&exe)
        .output()
        .map_err(|e| format!("failed to run the driver: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    if !out.status.success() {
        return Err(format!("the driver failed:\n{stdout}"));
    }
    Ok(stdout)
}

fn get<'a>(out: &'a str, key: &str) -> &'a str {
    out.lines()
        .find_map(|line| {
            line.strip_prefix(key)
                .and_then(|rest| rest.strip_prefix('='))
        })
        .unwrap_or_else(|| panic!("missing {key} in:\n{out}"))
}

#[test]
fn watchers_receive_signals_coalesce_and_restore_the_default() {
    if !clang_available() {
        eprintln!("skipped: clang is required");
        return;
    }
    let out = run().expect("the driver builds and runs");
    assert!(out.contains("done"), "{out}");
    assert!(!out.contains("survived"), "{out}");
    let eq = |key: &str, want: &str| assert_eq!(get(&out, key), want, "{key} in:\n{out}");
    eq("watch_a_ok", "1");
    eq("watch_b_ok", "1");
    eq("empty_mask", "-11");
    eq("a_got", "2");
    eq("b_got", "2");
    eq("coalesce_first", "2");
    eq("coalesce_extra_ok", "1");
    eq("timeout", "-100");
    eq("timeout_elapsed_ok", "1");
    eq("cancelled", "-101");
    eq("cancelled_fast", "1");
    eq("cancel_on_ok", "1");
    eq("cancel_on_set", "1");
    eq("hangup", "-10");
    if cfg!(unix) {
        eq("kept_user", "1");
        eq("take_over_ok", "1");
        eq("hup_got", "3");
        eq("restored_user", "1");
    }
    eq("close_a", "0");
    eq("close_b", "0");
    eq("child_end", "signal");
}
