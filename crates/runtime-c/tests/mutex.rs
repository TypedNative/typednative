//! Phase 47 increment F (design §19): the user-facing lock primitive.
//!
//! `tn_mutex_lock`/`tn_mutex_unlock`/`tn_mutex_try_lock` take *caller* storage as
//! the lock word, so a library `Mutex` binds them over the word it embeds. The
//! test is the mutual-exclusion evidence: several threads perform a deliberately
//! non-atomic read-modify-write of one counter under the lock, and the total must
//! be exact — a lock that let two threads in would lose updates. An allocation
//! runs inside the critical section on some iterations, so collections happen
//! while other threads contend, which is the case the spin's safepoint exists for.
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
                        "`{name}` exceeded {RUN_TIMEOUT:?} (lock deadlock?)"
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

/// Several threads share one lock word and one counter, and update the counter
/// non-atomically under the lock; the total is the mutual-exclusion evidence.
const DRIVER: &str = r##"
enum { TN_THREADS = 8, TN_ITERS = 2000 };

static int tn_lock_word = 0;
static long tn_counter = 0;

static void tn_worker_body(void) {
    for (int i = 0; i < TN_ITERS; i++) {
        tn_mutex_lock(&tn_lock_word);
        long v = tn_counter;
        tn_counter = v + 1;
        tn_mutex_unlock(&tn_lock_word);
        if (i % 64 == 0) {
            /* Allocate while others may be contending, so a collection can
               request the stop-the-world park this spin reaches. */
            volatile char* p = (volatile char*)tn_alloc_checked_desc(32, 8, 0);
            p[0] = (char)i;
        }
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
    /* A free word is taken once and refused while held. */
    int64_t taken = tn_mutex_try_lock(&tn_lock_word);
    int64_t refused = tn_mutex_try_lock(&tn_lock_word);
    printf("try=%lld,%lld\n", (long long)taken, (long long)refused);
    tn_mutex_unlock(&tn_lock_word);
    tn_os_thread threads[TN_THREADS];
    for (int i = 0; i < TN_THREADS; i++) {
        if (!tn_os_spawn(&threads[i], tn_worker_main, 0)) return 2;
    }
    for (int i = 0; i < TN_THREADS; i++) tn_os_join(threads[i]);
    printf("count=%ld\n", tn_counter);
    printf("unlocked=%lld\n", (long long)tn_mutex_try_lock(&tn_lock_word));
    return 0;
}
"##;

#[test]
fn the_lock_primitive_serializes_its_critical_section() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let driver = format!("{OS_THREADS}{DRIVER}");
    let stdout = compile_and_run("mutex_exclusion", &driver).expect("mutex run");
    let stdout = stdout.replace("\r\n", "\n");
    assert_eq!(stdout, "try=1,0\ncount=16000\nunlocked=1\n");
}
