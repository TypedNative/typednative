//! Phase 47 increment F (design §19): the reader/writer lock primitive.
//!
//! `tn_rwlock_read_lock`/`tn_rwlock_read_unlock` and
//! `tn_rwlock_write_lock`/`tn_rwlock_write_unlock` take *caller* storage as the lock
//! word, the same word a `Mutex` uses, so `Shared<T, RwLock>` keeps one layout. The
//! test is the two-sided evidence a reader/writer lock owes: a *read* slot is shared
//! (two readers are inside at once, which is what makes the policy something other
//! than a mutex), and a *write* slot is exclusive (a reader never observes a writer's
//! half-applied update, and concurrent writers lose no increment).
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

/// Readers and writers share one word: readers must overlap and must never see a
/// half-applied writer update; writers must total exactly.
const DRIVER: &str = r##"
enum { TN_READERS = 8, TN_WRITERS = 2, TN_READ_ITERS = 600, TN_WRITE_ITERS = 1500 };

static int tn_lock_word = 0;
/* The pair a writer keeps equal under the write lock: a reader that sees the two
   fields disagreeing has observed a half-applied update, which the write slot must
   make impossible. */
static long tn_a = 0;
static long tn_b = 0;
static long tn_torn = 0;
/* Reader bookkeeping: `tn_readers_now` is updated only while a *read* slot is held,
   so two readers updating it at once is the very concurrency the read slot allows -
   hence the atomic updates. */
static int tn_readers_now = 0;
static int tn_max_readers = 0;
static int tn_overlap = 0;

static void tn_reader_body(void) {
    for (int i = 0; i < TN_READ_ITERS; i++) {
        tn_rwlock_read_lock(&tn_lock_word);
        int now = __atomic_add_fetch(&tn_readers_now, 1, __ATOMIC_RELAXED);
        __atomic_fetch_max(&tn_max_readers, now, __ATOMIC_RELAXED);
        if (now >= 2) __atomic_store_n(&tn_overlap, 1, __ATOMIC_RELAXED);
        long a = __atomic_load_n(&tn_a, __ATOMIC_RELAXED);
        long b = __atomic_load_n(&tn_b, __ATOMIC_RELAXED);
        if (a != b) __atomic_add_fetch(&tn_torn, 1, __ATOMIC_RELAXED);
        /* Hold the slot briefly. The first round also waits, inside the slot, until
           another reader is in it too: whether threads overlap by chance depends on
           the scheduler (a saturated machine runs each reader to completion in its
           own quantum), so the overlap is made to happen. The wait is bounded, so a
           lock whose read slot is exclusive still finishes - with overlap=0, which
           the test rejects. */
        if (i == 0) {
            for (long spin = 0; spin < 60000000L
                 && __atomic_load_n(&tn_readers_now, __ATOMIC_RELAXED) < 2
                 && __atomic_load_n(&tn_overlap, __ATOMIC_RELAXED) == 0; spin++) { }
        }
        for (volatile int spin = 0; spin < 2000; spin++) { }
        __atomic_sub_fetch(&tn_readers_now, 1, __ATOMIC_RELAXED);
        tn_rwlock_read_unlock(&tn_lock_word);
        if (i % 64 == 0) {
            volatile char* p = (volatile char*)tn_alloc_checked_desc(32, 8, 0);
            p[0] = (char)i;
        }
    }
}

static void tn_writer_body(void) {
    for (int i = 0; i < TN_WRITE_ITERS; i++) {
        tn_rwlock_write_lock(&tn_lock_word);
        long v = __atomic_load_n(&tn_a, __ATOMIC_RELAXED);
        __atomic_store_n(&tn_b, v + 1, __ATOMIC_RELAXED);
        __atomic_store_n(&tn_a, v + 1, __ATOMIC_RELAXED);
        tn_rwlock_write_unlock(&tn_lock_word);
    }
}

#if defined(_WIN32)
static DWORD WINAPI tn_reader_main(LPVOID arg) { (void)arg; tn_reader_body(); return 0; }
static DWORD WINAPI tn_writer_main(LPVOID arg) { (void)arg; tn_writer_body(); return 0; }
#else
static void* tn_reader_main(void* arg) { (void)arg; tn_reader_body(); return 0; }
static void* tn_writer_main(void* arg) { (void)arg; tn_writer_body(); return 0; }
#endif

int main(void) {
    char main_marker = 0;
    tn_gc_init(&main_marker);
    tn_os_thread readers[TN_READERS];
    tn_os_thread writers[TN_WRITERS];
    for (int i = 0; i < TN_READERS; i++) {
        if (!tn_os_spawn(&readers[i], tn_reader_main, 0)) return 2;
    }
    for (int i = 0; i < TN_WRITERS; i++) {
        if (!tn_os_spawn(&writers[i], tn_writer_main, 0)) return 3;
    }
    for (int i = 0; i < TN_READERS; i++) tn_os_join(readers[i]);
    for (int i = 0; i < TN_WRITERS; i++) tn_os_join(writers[i]);
    printf("torn=%ld\n", __atomic_load_n(&tn_torn, __ATOMIC_RELAXED));
    printf("max_readers=%d overlap=%d\n", tn_max_readers, tn_overlap);
    printf("a=%ld b=%ld expected=%ld\n", tn_a, tn_b, (long)(TN_WRITERS * TN_WRITE_ITERS));
    return 0;
}
"##;

#[test]
fn read_slots_are_shared_and_write_slots_are_exclusive() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let driver = format!("{OS_THREADS}{DRIVER}");
    let stdout = compile_and_run("rwlock_exclusion", &driver).expect("rwlock run");
    let stdout = stdout.replace("\r\n", "\n");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 3, "unexpected output: {stdout}");
    assert_eq!(
        lines[0], "torn=0",
        "a reader saw a half-applied update: {stdout}"
    );
    let max_readers: i32 = lines[1]
        .strip_prefix("max_readers=")
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(-1);
    assert!(
        max_readers >= 2 && lines[1].ends_with("overlap=1"),
        "read slots were not shared: {stdout}"
    );
    assert_eq!(lines[2], "a=3000 b=3000 expected=3000");
}
