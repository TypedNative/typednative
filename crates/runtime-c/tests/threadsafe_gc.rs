//! Phase 47 §1 runtime-gate evidence: the non-moving GC and the region arenas
//! must be safe under concurrent mutators.
//!
//! Both tests compile the shared [`runtime_c::GC_RUNTIME`] fragment with a
//! small C driver and run it under `clang`. They are skipped when `clang` is
//! not on `PATH`, matching the other codegen tests in the repository.
//!
//! - `concurrent_gc_stress_preserves_live_roots` runs several threads that
//!   allocate and force collections from every thread while each keeps a live,
//!   stack-rooted object; a stop-the-world collector that scanned only its own
//!   stack would free (or corrupt) another thread's live object.
//! - `region_stacks_are_thread_local` parks every thread inside its own region
//!   and asserts the current arena pointers are all distinct; a single global
//!   region stack makes them identical (and the arena chain corrupt).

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
/// `driver` is appended after the runtime, so it may use the runtime's static
/// helpers (`tn_alloc_checked_desc`, `tn_current_region`). `opt` is the clang
/// optimization flag (e.g. `-O0`, `-O2`).
fn compile_and_run(
    name: &str,
    driver: &str,
    env: &[(&str, &str)],
    opt: &str,
) -> Result<String, String> {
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
        .arg(opt)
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
    let err_path = dir.join(format!("{name}.err"));
    let out_file = std::fs::File::create(&out_path).map_err(|e| e.to_string())?;
    let err_file = std::fs::File::create(&err_path).map_err(|e| e.to_string())?;
    let mut child = Command::new(&exe);
    for (key, value) in env {
        child.env(key, value);
    }
    let mut child = child
        .stdin(Stdio::null())
        .stdout(Stdio::from(out_file))
        .stderr(Stdio::from(err_file))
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
                    let out = std::fs::read_to_string(&out_path).unwrap_or_default();
                    return Err(format!(
                        "`{name}` exceeded {RUN_TIMEOUT:?} (possible GC rendezvous deadlock); output:\n{out}"
                    ));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(format!("waiting for {name} failed: {e}")),
        }
    };
    let stdout = std::fs::read_to_string(&out_path).unwrap_or_default();
    if !status.success() {
        let stderr = std::fs::read_to_string(&err_path).unwrap_or_default();
        return Err(format!(
            "`{name}` exited with {:?}\nstdout:\n{stdout}\nstderr:\n{stderr}",
            status.code()
        ));
    }
    Ok(stdout)
}

/// C driver shared by both tests: Win32 threads on Windows, pthreads elsewhere.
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

/// Deterministic concurrent allocation/collection stress. Every thread keeps a
/// live object rooted only in its own stack across collections triggered from
/// any thread. The live check reads/writes it through a volatile pointer so the
/// root stays memory-resident (generated code uses entry-block allocas for the
/// same reason; register-resident roots remain a recorded Phase 18 deferral).
const GC_STRESS_DRIVER: &str = r##"
#ifndef TN_STRESS_THREADS
#define TN_STRESS_THREADS 8
#define TN_STRESS_ITERS 3000
#endif
enum { TN_THREADS = TN_STRESS_THREADS, TN_ITERS = TN_STRESS_ITERS, TN_ALLOC = 48 };

typedef struct { int id; int live_ok; } tn_worker;

/* The marker belongs in the outer frame. At -O2 inlining can put the
   volatile live slot above the marker, outside the registered interval. */
static __attribute__((noinline)) void tn_worker_body(tn_worker* w) {
    unsigned char* volatile live = (unsigned char*)tn_gc_alloc(TN_ALLOC, 8);
    live[0] = (unsigned char)(0xA0 + w->id);
    live[1] = (unsigned char)w->id;
    w->live_ok = 1;
    for (int i = 0; i < TN_ITERS; i++) {
        unsigned char* tmp = (unsigned char*)tn_gc_alloc(TN_ALLOC, 8);
        tmp[0] = (unsigned char)i;
        tmp[1] = (unsigned char)(i * 7 + w->id);
        if ((i & 15) == 0) tn_gc_collect();
        if (live[0] != (unsigned char)(0xA0 + w->id) || live[1] != (unsigned char)w->id) {
            w->live_ok = 0;
            break;
        }
    }
}

#if defined(_WIN32)
static DWORD WINAPI tn_worker_main(LPVOID arg) {
    char stack_marker;
    tn_gc_thread_enter(&stack_marker);
    tn_worker_body((tn_worker*)arg);
    tn_gc_thread_exit();
    return 0;
}
#else
static void* tn_worker_main(void* arg) {
    char stack_marker;
    tn_gc_thread_enter(&stack_marker);
    tn_worker_body((tn_worker*)arg);
    tn_gc_thread_exit();
    return 0;
}
#endif

int main(void) {
    char main_marker;
    tn_gc_init(&main_marker);
    tn_worker workers[TN_THREADS];
    tn_os_thread handles[TN_THREADS];
    for (int i = 0; i < TN_THREADS; i++) {
        workers[i].id = i;
        workers[i].live_ok = 0;
        if (!tn_os_spawn(&handles[i], tn_worker_main, &workers[i])) {
            printf("FAIL spawn %d\n", i);
            return 1;
        }
    }
    /* main mutates too, then unregisters before blocking in join: a blocked
       thread that does not reach a safepoint must not stay registered. */
    for (int i = 0; i < 500; i++) {
        unsigned char* m = (unsigned char*)tn_gc_alloc(64, 8);
        m[0] = (unsigned char)i;
        if ((i & 31) == 0) tn_gc_collect();
    }
    tn_gc_thread_exit();
    for (int i = 0; i < TN_THREADS; i++) tn_os_join(handles[i]);
    for (int i = 0; i < TN_THREADS; i++) {
        if (!workers[i].live_ok) {
            printf("FAIL worker %d\n", i);
            return 1;
        }
    }
    printf("GC_STRESS_OK\n");
    return 0;
}
"##;

/// The same concurrent allocation/collection stress, but compiled at `-O2`
/// and with a **plain** (non-`volatile`) live pointer. At `-O0` the entry-block
/// alloca model keeps every root in memory; at `-O2` the register allocator may
/// hold `live` only in a callee-saved register across the `tn_gc_alloc`/
/// `tn_gc_collect` calls, which the conservative stack scan cannot see unless
/// the collector spills the callee-saved registers (Phase 18 §5.4b, A18-01).
const GC_REGISTER_STRESS_DRIVER: &str = r##"
enum { TN_THREADS = 8, TN_ITERS = 20000, TN_ALLOC = 48 };

typedef struct { int id; int live_ok; } tn_worker;

static void tn_worker_body(tn_worker* w) {
    /* Deliberately not `volatile`: the only reference to the object must be the
       register the optimizer chooses for it. */
    unsigned char* live = (unsigned char*)tn_gc_alloc(TN_ALLOC, 8);
    live[0] = (unsigned char)(0xA0 + w->id);
    live[1] = (unsigned char)w->id;
    w->live_ok = 1;
    for (int i = 0; i < TN_ITERS; i++) {
        unsigned char* tmp = (unsigned char*)tn_gc_alloc(TN_ALLOC, 8);
        tmp[0] = (unsigned char)i;
        tmp[1] = (unsigned char)(i * 7 + w->id);
        if ((i & 15) == 0) tn_gc_collect();
        if (live[0] != (unsigned char)(0xA0 + w->id) || live[1] != (unsigned char)w->id) {
            w->live_ok = 0;
            break;
        }
    }
}

#if defined(_WIN32)
static DWORD WINAPI tn_worker_main(LPVOID arg) {
    char stack_marker;
    tn_gc_thread_enter(&stack_marker);
    tn_worker_body((tn_worker*)arg);
    tn_gc_thread_exit();
    return 0;
}
#else
static void* tn_worker_main(void* arg) {
    char stack_marker;
    tn_gc_thread_enter(&stack_marker);
    tn_worker_body((tn_worker*)arg);
    tn_gc_thread_exit();
    return 0;
}
#endif

int main(void) {
    char main_marker;
    tn_gc_init(&main_marker);
    tn_worker workers[TN_THREADS];
    tn_os_thread handles[TN_THREADS];
    for (int i = 0; i < TN_THREADS; i++) {
        workers[i].id = i;
        workers[i].live_ok = 0;
        if (!tn_os_spawn(&handles[i], tn_worker_main, &workers[i])) {
            printf("FAIL spawn %d\n", i);
            return 1;
        }
    }
    for (int i = 0; i < 2000; i++) {
        unsigned char* m = (unsigned char*)tn_gc_alloc(64, 8);
        m[0] = (unsigned char)i;
        if ((i & 31) == 0) tn_gc_collect();
    }
    tn_gc_thread_exit();
    for (int i = 0; i < TN_THREADS; i++) tn_os_join(handles[i]);
    for (int i = 0; i < TN_THREADS; i++) {
        if (!workers[i].live_ok) {
            printf("FAIL worker %d\n", i);
            return 1;
        }
    }
    printf("GC_REGISTER_STRESS_OK\n");
    return 0;
}
"##;

/// A single-threaded register-root probe: the object is referenced only by a
/// register in `main` across a direct `tn_gc_collect`, and the collector runs
/// from `main`'s own call chain. Compiled at `-O2` without `volatile`, this is
/// the tightest case for the callee-saved spill: no helper thread and no
/// intervening frame keeps the root in memory.
const GC_MINIMAL_REGISTER_DRIVER: &str = r##"
int main(void) {
    char main_marker;
    tn_gc_init(&main_marker);
    unsigned char* live = (unsigned char*)tn_gc_alloc(48, 8);
    live[0] = 0xAB;
    int ok = 1;
    for (int i = 0; i < 4000; i++) {
        tn_gc_collect();
        unsigned char* t = (unsigned char*)tn_gc_alloc(48, 8);
        t[0] = 0x00;
        if (live[0] != 0xAB) { ok = 0; break; }
    }
    printf(ok ? "GC_MIN_REG_OK\n" : "FAIL\n");
    return ok ? 0 : 1;
}
"##;

/// Region TLS isolation: every thread holds a nested region across a barrier
/// and the current-arena pointers must all differ, with the outer sentinel
/// surviving the inner region exit.
const REGION_DRIVER: &str = r##"
enum { TN_THREADS = 8 };

static tn_region* tn_region_ptr[TN_THREADS];
static atomic_int tn_ready = 0;
static atomic_int tn_go = 0;

typedef struct { int id; int ok; } tn_worker;

static void tn_worker_body(tn_worker* w) {
    unsigned char* outer;
    tn_region_enter();
    outer = (unsigned char*)tn_alloc_checked_desc(32, 8, 0);
    outer[0] = (unsigned char)w->id;
    tn_region_enter();
    atomic_fetch_add_explicit(&tn_ready, 1, memory_order_release);
    while (!atomic_load_explicit(&tn_go, memory_order_acquire)) tn_gc_cpu_relax();
    tn_region_ptr[w->id] = tn_current_region;
    tn_region_exit(); /* frees the inner region only */
    w->ok = (outer[0] == (unsigned char)w->id);
    tn_region_exit();
}

#if defined(_WIN32)
static DWORD WINAPI tn_worker_main(LPVOID arg) {
    char stack_marker;
    tn_gc_thread_enter(&stack_marker);
    tn_worker_body((tn_worker*)arg);
    tn_gc_thread_exit();
    return 0;
}
#else
static void* tn_worker_main(void* arg) {
    char stack_marker;
    tn_gc_thread_enter(&stack_marker);
    tn_worker_body((tn_worker*)arg);
    tn_gc_thread_exit();
    return 0;
}
#endif

int main(void) {
    char main_marker;
    tn_gc_init(&main_marker);
    tn_worker workers[TN_THREADS];
    tn_os_thread handles[TN_THREADS];
    for (int i = 0; i < TN_THREADS; i++) {
        workers[i].id = i;
        workers[i].ok = 0;
        if (!tn_os_spawn(&handles[i], tn_worker_main, &workers[i])) {
            printf("FAIL spawn %d\n", i);
            return 1;
        }
    }
    while (atomic_load_explicit(&tn_ready, memory_order_acquire) < TN_THREADS) tn_gc_cpu_relax();
    atomic_store_explicit(&tn_go, 1, memory_order_release);
    for (int i = 0; i < TN_THREADS; i++) tn_os_join(handles[i]);
    for (int i = 0; i < TN_THREADS; i++) {
        if (!workers[i].ok) {
            printf("FAIL worker %d sentinel\n", i);
            return 1;
        }
        for (int j = i + 1; j < TN_THREADS; j++) {
            if (tn_region_ptr[i] == tn_region_ptr[j]) {
                printf("FAIL shared region %d==%d\n", i, j);
                return 1;
            }
        }
    }
    printf("REGION_TLS_OK\n");
    return 0;
}
"##;

fn stress_source() -> String {
    format!("{OS_THREADS}{GC_STRESS_DRIVER}")
}

fn register_stress_source() -> String {
    format!("{OS_THREADS}{GC_REGISTER_STRESS_DRIVER}")
}

fn region_source() -> String {
    format!("{OS_THREADS}{REGION_DRIVER}")
}

/// CR-runtime-c-06: a mutator that only allocates inside a `region { }` block must still
/// reach a safepoint, or it stalls a stop-the-world collection (Phase 47 §4/§35.1, Phase 18
/// §5.7). The worker stays inside its region and allocates from the arena while `main`
/// forces a collection: with the region allocation path parking, the collection completes;
/// without it, `main` waits forever for the worker to park (the harness timeout catches it).
const REGION_SAFEPOINT_DRIVER: &str = r##"
static atomic_int tn_ready = 0;
static atomic_int tn_done = 0;

typedef struct { int ok; } tn_worker;

static void tn_worker_body(tn_worker* w) {
    tn_region_enter();
    atomic_store_explicit(&tn_ready, 1, memory_order_release);
    while (!atomic_load_explicit(&tn_done, memory_order_acquire)) {
        unsigned char* p = (unsigned char*)tn_alloc_checked_desc(32, 8, 0);
        if (p) p[0] = 1;
    }
    w->ok = 1;
    tn_region_exit();
}

#if defined(_WIN32)
static DWORD WINAPI tn_worker_main(LPVOID arg) {
    char stack_marker;
    tn_gc_thread_enter(&stack_marker);
    tn_worker_body((tn_worker*)arg);
    tn_gc_thread_exit();
    return 0;
}
#else
static void* tn_worker_main(void* arg) {
    char stack_marker;
    tn_gc_thread_enter(&stack_marker);
    tn_worker_body((tn_worker*)arg);
    tn_gc_thread_exit();
    return 0;
}
#endif

int main(void) {
    char main_marker;
    tn_gc_init(&main_marker);
    tn_worker w;
    w.ok = 0;
    tn_os_thread handle;
    if (!tn_os_spawn(&handle, tn_worker_main, &w)) {
        printf("FAIL spawn\n");
        return 1;
    }
    while (!atomic_load_explicit(&tn_ready, memory_order_acquire)) tn_gc_cpu_relax();
    /* The worker is inside its region and allocating. This collection can only finish if
       the region allocation is a safepoint the worker reaches. */
    tn_gc_collect();
    atomic_store_explicit(&tn_done, 1, memory_order_release);
    tn_os_join(handle);
    printf(w.ok ? "REGION_SAFEPOINT_OK\n" : "FAIL\n");
    return w.ok ? 0 : 1;
}
"##;

fn region_safepoint_source() -> String {
    format!("{OS_THREADS}{REGION_SAFEPOINT_DRIVER}")
}

#[test]
fn concurrent_gc_stress_preserves_live_roots() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let out = compile_and_run(
        "gc_threadsafe_stress",
        &stress_source(),
        &[("TN_GC_THRESHOLD", "512")],
        "-O0",
    )
    .expect("concurrent GC stress");
    assert_eq!(out.trim(), "GC_STRESS_OK");
}

// More mutators than typical hardware threads. Exercise repeated stops
// while workers enter and leave the registry, with a bounded join timeout.
#[test]
fn oversubscribed_gc_preserves_roots_and_resumes_all_workers() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let driver = format!(
        "#define TN_STRESS_THREADS 64\n#define TN_STRESS_ITERS 256\n{}",
        stress_source()
    );
    let out = compile_and_run(
        "gc_oversubscribed",
        &driver,
        &[("TN_GC_THRESHOLD", "32768"), ("TN_GC_PROFILE", "1")],
        "-O2",
    )
    .expect("oversubscribed collection");
    assert_eq!(out.trim(), "GC_STRESS_OK");
    let report =
        std::fs::read_to_string(repo_root().join("target/runtime_c_tests/gc_oversubscribed.err"))
            .expect("GC profile");
    assert!(report.contains("TN_GC_PROFILE cycles=") && !report.contains("cycles=0 "));
    assert!(report.contains("safepoint_ns=") && report.contains("registry_wait_ns="));
    let ns = |key: &str| {
        report
            .split_whitespace()
            .find_map(|field| field.strip_prefix(key))
            .expect("missing GC phase")
            .parse::<u64>()
            .expect("phase duration")
    };
    let phases = ns("index_ns=") + ns("roots_ns=") + ns("drain_ns=") + ns("sweep_ns=");
    assert!(phases <= ns("trace_ns="));
}

#[test]
fn region_stacks_are_thread_local() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let out =
        compile_and_run("region_threadsafe_tls", &region_source(), &[], "-O0").expect("region TLS");
    assert_eq!(out.trim(), "REGION_TLS_OK");
}

/// CR-runtime-c-06 / Phase 47 §4 / §35.1: a mutator whose only allocations happen inside a
/// `region { }` block must still reach a safepoint. Without one, a stop-the-world collection
/// waits forever for that mutator to park.
#[test]
fn region_allocation_reaches_a_safepoint() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let out = compile_and_run("region_safepoint", &region_safepoint_source(), &[], "-O0")
        .expect("region allocation safepoint");
    assert_eq!(out.trim(), "REGION_SAFEPOINT_OK");
}

/// Phase 18 §5.4b / A18-01: a live object whose only reference is a
/// callee-saved register must survive a collection. Compiled at `-O2` with a
/// non-`volatile` pointer, where the register allocator is free to keep the
/// root in a register across the allocation calls; the collector spills the
/// callee-saved registers before scanning, so the root is found.
#[test]
fn concurrent_gc_stress_preserves_register_roots_at_o2() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let out = compile_and_run(
        "gc_register_stress_o2",
        &register_stress_source(),
        &[("TN_GC_THRESHOLD", "512")],
        "-O2",
    )
    .expect("concurrent register-root GC stress at -O2");
    assert_eq!(out.trim(), "GC_REGISTER_STRESS_OK");
}

/// Phase 18 §5.4b / A18-01, single-threaded: the object's only reference is a
/// register in `main` across a direct `tn_gc_collect`, at `-O2`.
#[test]
fn gc_spills_callee_saved_registers_before_scanning() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let out = compile_and_run(
        "gc_minimal_register_o2",
        GC_MINIMAL_REGISTER_DRIVER,
        &[("TN_GC_THRESHOLD", "1")],
        "-O2",
    )
    .expect("minimal register-root GC probe at -O2");
    assert_eq!(out.trim(), "GC_MIN_REG_OK");
}
