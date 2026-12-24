//! Phase 47 increment H1 (design decisions D3 and D8): the failure frame of a `parallel for`.
//!
//! A failing body records its error in a frame the pool carries (`tn_pfail_*`), the join reads
//! the records in iteration order, and after a failure at index `i` an unstarted iteration above
//! `i` is skipped while every iteration below it still runs (the prefix rule). The test drives
//! the runtime the way the compiler's outlined body will: with one slot and with four, and with
//! a collection forced at every allocation.
//!
//! Skipped when `clang` is not on `PATH`, matching the repository's other runtime tests.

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
                        "`{name}` exceeded {RUN_TIMEOUT:?} (pool deadlock?)"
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

/// The platform's thread backend: the runtime's `spawn`/`join` shape over the same
/// Win32/pthread shim the GC's thread-safety evidence uses.
const BACKEND: &str = r##"
#if defined(_WIN32)
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
static int tn_os_spawn(void* (*entry)(void*), void* arg, void** handle) {
    HANDLE* h = (HANDLE*)malloc(sizeof(HANDLE));
    *h = CreateThread(0, 0, (DWORD (WINAPI*)(LPVOID))entry, arg, 0, 0);
    if (!*h) { free(h); return 0; }
    *handle = h;
    return 1;
}
static void tn_os_join(void* handle) {
    HANDLE* h = (HANDLE*)handle;
    WaitForSingleObject(*h, INFINITE);
    CloseHandle(*h);
    free(h);
}
#else
#include <pthread.h>
static int tn_os_spawn(void* (*entry)(void*), void* arg, void** handle) {
    pthread_t* t = (pthread_t*)malloc(sizeof(pthread_t));
    if (pthread_create(t, 0, entry, arg) != 0) { free(t); return 0; }
    *handle = t;
    return 1;
}
static void tn_os_join(void* handle) {
    pthread_t* t = (pthread_t*)handle;
    pthread_join(*t, 0);
    free(t);
}
#endif
"##;

const DRIVER: &str = r##"
enum { TN_COUNT = 100 };
static long tn_ran[TN_COUNT];
static void* tn_frame;

static void tn_body_fail(void* env, int64_t index) {
    (void)env;
    __atomic_store_n(&tn_ran[index], 1, __ATOMIC_RELAXED);
    if (index == 15 || index == 19 || index == 42) {
        int64_t* slot = (int64_t*)tn_pfail_slot(tn_frame);
        *slot = index * 10;
    }
}

static void tn_body_ok(void* env, int64_t index) {
    (void)env;
    __atomic_store_n(&tn_ran[index], 1, __ATOMIC_RELAXED);
}

static void tn_pool_for(int64_t count, int64_t grainsize, void (*body)(void*, int64_t), void* env) {
    struct { void* code; void* env; } pair = { (void*)body, env };
    tn_parallel_for(count, grainsize, &pair);
}

static void tn_reset(void) {
    for (int i = 0; i < TN_COUNT; i++) tn_ran[i] = 0;
}

static long tn_below_all_ran(long limit) {
    for (long i = 0; i < limit; i++) if (!tn_ran[i]) return 0;
    return 1;
}

static void tn_report(const char* label, void* frame) {
    int64_t n = tn_pfail_count(frame);
    printf("%s count=%lld first=%lld first_error=%lld", label, (long long)n,
        (long long)tn_pfail_index(frame, 0), n ? (long long)*(int64_t*)tn_pfail_ptr(frame, 0) : -1LL);
    long sorted = 1, valid = 1;
    for (int64_t k = 0; k < n; k++) {
        int64_t idx = tn_pfail_index(frame, k);
        if (k > 0 && tn_pfail_index(frame, k - 1) >= idx) sorted = 0;
        if (!(idx == 15 || idx == 19 || idx == 42)) valid = 0;
        if (*(int64_t*)tn_pfail_ptr(frame, k) != idx * 10) valid = 0;
    }
    printf(" sorted=%ld valid=%ld below15=%ld\n", sorted, valid, tn_below_all_ran(15));
}

int main(void) {
    char main_marker = 0;
    tn_gc_init(&main_marker);

    /* One slot: iterations run in order, so the first failure at 15 skips everything above it. */
    tn_parallel_set_backend(0, 0, 1);
    tn_reset();
    tn_frame = tn_pfail_begin(8);
    tn_pool_for(TN_COUNT, 1, tn_body_fail, 0);
    tn_report("serial", tn_frame);
    printf("serial above16=%ld\n", (long)(tn_ran[16] + tn_ran[19] + tn_ran[42] + tn_ran[99]));

    /* Four slots: the primary is the same; the others are best effort. */
    tn_parallel_set_backend(tn_os_spawn, tn_os_join, 4);
    tn_reset();
    tn_frame = tn_pfail_begin(8);
    tn_pool_for(TN_COUNT, 1, tn_body_fail, 0);
    tn_report("pooled", tn_frame);

    /* No failure: an empty frame, and every iteration ran. */
    tn_reset();
    tn_frame = tn_pfail_begin(8);
    tn_pool_for(TN_COUNT, 1, tn_body_ok, 0);
    printf("clean count=%lld all=%ld\n", (long long)tn_pfail_count(tn_frame), tn_below_all_ran(TN_COUNT));

    /* A frame no pool call claimed is dropped by `end`, so the next call runs unframed. */
    tn_reset();
    tn_frame = tn_pfail_begin(8);
    tn_pfail_end(tn_frame);
    tn_pool_for(TN_COUNT, 1, tn_body_fail, 0);
    printf("unclaimed all=%ld\n", tn_below_all_ran(TN_COUNT));
    return 0;
}
"##;

fn run(env: &[(&str, &str)], name: &str) -> Vec<String> {
    let driver = format!("{BACKEND}{DRIVER}");
    let stdout = compile_and_run(name, &driver, env).expect("failure frame run");
    stdout
        .replace("\r\n", "\n")
        .lines()
        .map(str::to_string)
        .collect()
}

fn check(lines: &[String]) {
    assert_eq!(lines.len(), 5, "{lines:?}");
    // One slot: the failure at 15 stops everything above it, so it is the only record.
    assert_eq!(
        lines[0],
        "serial count=1 first=15 first_error=150 sorted=1 valid=1 below15=1"
    );
    assert_eq!(lines[1], "serial above16=0");
    // Four slots: the lowest failure is the primary at any schedule (the prefix rule), the
    // records are sorted and genuine, and every iteration below it ran.
    assert!(
        lines[2].starts_with("pooled count=")
            && lines[2].contains(" first=15 first_error=150 sorted=1 valid=1 below15=1"),
        "{}",
        lines[2]
    );
    assert_eq!(lines[3], "clean count=0 all=1");
    // A frame nobody claimed is dropped by `end`, so the pool call is unframed and no
    // iteration is skipped even though the body keeps recording into its own frame.
    assert_eq!(lines[4], "unclaimed all=1");
}

#[test]
fn the_frame_keeps_the_lowest_failure_and_skips_above_it() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    check(&run(&[], "pfail_plain"));
}

#[test]
fn the_frame_survives_a_collection_at_every_allocation() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    check(&run(&[("TN_GC_THRESHOLD", "1")], "pfail_gc"));
}
