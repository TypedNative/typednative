//! Phase 51 section 2.11 (design OS-D4): a thread inside a blocking region does not hold up a
//! collection, and its stack is still scanned.
//!
//! One thread allocates an object, keeps the only reference on its own stack and enters a blocking
//! region (`TN_GC_BLOCKING`) that waits for a flag. Meanwhile the main thread allocates with
//! `TN_GC_THRESHOLD=1`, which collects on every allocation. Two things must hold: the collections
//! finish (they do not wait for the blocked thread, which would hang here), and the blocked
//! thread's object survives them (its stack is scanned from the recorded stack pointer, so the
//! object is not freed and recycled under it).
//!
//! Skipped when `clang` is not on `PATH`, like the repository's other runtime tests.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const RUN_TIMEOUT: Duration = Duration::from_secs(30);

fn clang_available() -> bool {
    Command::new("clang")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

/// Compiles a driver against the shared runtime and runs it, returning stdout.
fn compile_and_run(name: &str, driver: &str, env: &[(&str, &str)]) -> Result<String, String> {
    let dir = repo_root().join("target").join("runtime_c_tests");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let source = format!(
        "#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n{}{}",
        runtime_c::GC_RUNTIME,
        driver
    );
    let c_path = dir.join(format!("{name}.c"));
    let exe = dir.join(format!("{name}.exe"));
    std::fs::write(&c_path, source).map_err(|e| e.to_string())?;
    let build = Command::new("clang")
        .arg(&c_path)
        .arg("-O0")
        .arg("-Wno-deprecated-declarations")
        .args(test_support::runtime_link_args())
        .arg("-o")
        .arg(&exe)
        .output()
        .map_err(|e| format!("failed to run clang: {e}"))?;
    if !build.status.success() {
        return Err(format!(
            "clang failed for {name}:\n{}",
            String::from_utf8_lossy(&build.stderr)
        ));
    }
    let out_path = dir.join(format!("{name}.out"));
    let out_file = std::fs::File::create(&out_path).map_err(|e| e.to_string())?;
    let mut command = Command::new(&exe);
    for (key, value) in env {
        command.env(key, value);
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::from(out_file))
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("failed to run {name}: {e}"))?;
    let deadline = Instant::now() + RUN_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "`{name}` exceeded {RUN_TIMEOUT:?} (a collection waited for a blocked thread?)"
                    ));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(format!("waiting for {name} failed: {e}")),
        }
    };
    let stdout = std::fs::read_to_string(&out_path).unwrap_or_default();
    if !status.success() {
        return Err(format!(
            "`{name}` exited with {:?}\nstdout:\n{stdout}",
            status.code()
        ));
    }
    Ok(stdout)
}

const OS_THREADS: &str = r##"
#if defined(_WIN32)
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
typedef HANDLE tn_os_thread;
typedef DWORD (WINAPI *tn_os_fn)(LPVOID);
static int tn_os_spawn(tn_os_thread* t, tn_os_fn fn, void* arg) {
    *t = CreateThread(0, 0, fn, arg, 0, 0);
    return *t != 0;
}
static void tn_os_join(tn_os_thread t) { WaitForSingleObject(t, INFINITE); CloseHandle(t); }
#else
#include <pthread.h>
typedef pthread_t tn_os_thread;
typedef void* (*tn_os_fn)(void*);
static int tn_os_spawn(tn_os_thread* t, tn_os_fn fn, void* arg) {
    return pthread_create(t, 0, fn, arg) == 0;
}
static void tn_os_join(tn_os_thread t) { pthread_join(t, 0); }
#endif
"##;

/// The blocked thread holds the only reference to a managed object while it waits; the main
/// thread collects on every allocation meanwhile.
const DRIVER: &str = r##"
static volatile int tn_in_block = 0;
static volatile int tn_release = 0;
static volatile int tn_survived = 0;

/* Stands for a provider call that blocks: it touches no managed state. */
static void tn_wait_for_release(void) {
    tn_in_block = 1;
    while (!tn_release) tn_gc_cpu_relax();
}

static void tn_blocked_thread_body(void) {
    volatile unsigned char* keep = (volatile unsigned char*)tn_gc_alloc(64, 8);
    int i;
    int ok = 1;
    for (i = 0; i < 64; i++) keep[i] = 0x5A;
    TN_GC_BLOCKING(tn_wait_for_release());
    for (i = 0; i < 64; i++) {
        if (keep[i] != 0x5A) ok = 0;
    }
    tn_survived = ok;
}

#if defined(_WIN32)
static DWORD WINAPI tn_blocked_thread(LPVOID arg) {
    char marker = 0;
    (void)arg;
    tn_gc_thread_enter(&marker);
    tn_blocked_thread_body();
    tn_gc_thread_exit();
    return 0;
}
#else
static void* tn_blocked_thread(void* arg) {
    char marker = 0;
    (void)arg;
    tn_gc_thread_enter(&marker);
    tn_blocked_thread_body();
    tn_gc_thread_exit();
    return 0;
}
#endif

int main(void) {
    char main_marker = 0;
    tn_os_thread t;
    int i;
    tn_gc_init(&main_marker);
    if (!tn_os_spawn(&t, tn_blocked_thread, 0)) return 2;
    /* A registered mutator that spins must reach a safepoint, or the other thread cannot collect. */
    while (!tn_in_block) { tn_gc_safepoint(); tn_gc_cpu_relax(); }
    /* Every allocation collects (`TN_GC_THRESHOLD=1`) while the other thread is blocked. */
    for (i = 0; i < 2000; i++) {
        volatile unsigned char* p = (volatile unsigned char*)tn_gc_alloc(64, 8);
        if (p) p[0] = 0;
    }
    tn_release = 1;
    tn_gc_thread_exit();
    tn_os_join(t);
    printf("survived=%d\n", tn_survived);
    return 0;
}
"##;

#[test]
fn a_blocked_thread_neither_stalls_collections_nor_loses_its_roots() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let driver = format!("{OS_THREADS}{DRIVER}");
    let out = compile_and_run("gc_blocking", &driver, &[("TN_GC_THRESHOLD", "1")])
        .expect("blocking region run");
    assert_eq!(out.replace("\r\n", "\n"), "survived=1\n");
}
