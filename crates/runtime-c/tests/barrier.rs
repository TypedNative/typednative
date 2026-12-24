//! Phase 47 increment G (design §56): the dynamic rendezvous primitive.
//!
//! Design §56 keeps repeated rendezvous in the library, so the runtime owns the
//! algorithm over *caller* storage the way it does for the locks: `tn_barrier_wait`
//! takes a two-word block (an arrival count and its generation) and releases every
//! participant only when `count` of them have arrived. The test is the two-sided
//! evidence such a primitive owes: no participant passes a barrier before the last one
//! arrives, and one barrier serves repeated rounds (sense reversal) without a thread
//! that is slow to leave a round blocking the next one.
//!
//! Skipped when `clang` is not on `PATH`, matching the repository's other
//! codegen-under-clang tests.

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
fn compile_and_run(name: &str, driver: &str) -> Result<String, String> {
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
    let mut child = Command::new(&exe)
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
                        "`{name}` exceeded {RUN_TIMEOUT:?} (barrier deadlock?)"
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

/// C driver: Win32 threads on Windows, pthreads elsewhere (the same shim the
/// GC's thread-safety evidence uses).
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

/// Every participant counts itself in before waiting, so a release that came early shows
/// up as a count that is *short* of the round's total after the wait; the rounds then
/// prove one barrier serves repeated rounds. The count may exceed that total, and that
/// is not a fault: sense reversal deliberately lets a fast participant enter the next
/// round before a slow one leaves this one. The counts are atomic because they are
/// incremented *before* the rendezvous, where the participants are genuinely concurrent
/// — the barrier is what orders them afterwards.
const DRIVER: &str = r##"
enum { TN_THREADS = 8, TN_ROUNDS = 25 };

static int64_t tn_barrier[2] = { 0, 0 };
static long tn_progress = 0;
static long tn_violations = 0;

static void tn_worker_body(void) {
    for (int round = 0; round < TN_ROUNDS; round++) {
        __atomic_add_fetch(&tn_progress, 1, __ATOMIC_RELAXED);
        tn_barrier_wait(tn_barrier, TN_THREADS);
        long seen = __atomic_load_n(&tn_progress, __ATOMIC_RELAXED);
        long expected = (long)(round + 1) * TN_THREADS;
        if (seen < expected)
            __atomic_add_fetch(&tn_violations, 1, __ATOMIC_RELAXED);
    }
}

#if defined(_WIN32)
static DWORD WINAPI tn_worker_main(LPVOID arg) { (void)arg; tn_worker_body(); return 0; }
#else
static void* tn_worker_main(void* arg) { (void)arg; tn_worker_body(); return 0; }
#endif

int main(void) {
    char main_marker = 0;
    tn_gc_init(&main_marker);
    tn_os_thread threads[TN_THREADS];
    for (int i = 0; i < TN_THREADS; i++) {
        if (!tn_os_spawn(&threads[i], tn_worker_main, 0)) return 2;
    }
    for (int i = 0; i < TN_THREADS; i++) tn_os_join(threads[i]);
    printf("rounds=%d\n", TN_ROUNDS);
    printf("progress=%ld\n", __atomic_load_n(&tn_progress, __ATOMIC_RELAXED));
    printf("violations=%ld\n", __atomic_load_n(&tn_violations, __ATOMIC_RELAXED));
    return 0;
}
"##;

#[test]
fn the_barrier_holds_each_round_until_every_participant_arrives() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let driver = format!("{OS_THREADS}{DRIVER}");
    let stdout = compile_and_run("barrier_rounds", &driver).expect("barrier run");
    let stdout = stdout.replace("\r\n", "\n");
    assert_eq!(stdout, "rounds=25\nprogress=200\nviolations=0\n");
}
