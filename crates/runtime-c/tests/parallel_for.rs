//! Phase 47 increment I (design §§44–§46): the worker pool's dispatch primitive.
//!
//! The runtime owns the algorithm — how a range is chunked and joined — and the platform
//! owns thread creation, which the test supplies through `tn_parallel_set_backend` (the
//! same Win32/pthread shim the GC's thread-safety evidence uses). The test is the evidence
//! the primitive owes: the work is exact, it really runs on more than one granted slot, and
//! the unconfigured runtime falls back to the calling thread — design §46's single-slot
//! execution, which is why wiring this in cannot change a result by itself. A second run
//! forces a collection on every allocation (`TN_GC_THRESHOLD=1`) and asserts the same
//! totals, so a helper's GC entry is exercised against a real rendezvous.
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

/// Three phases: four granted slots over a one-iteration grain, the same range with no
/// backend (capacity one — the fallback), and a coarse grain (a shorter chunk per worker).
/// Every phase checks its total in C so the Rust side only compares the printed report.
const DRIVER: &str = r##"
enum { TN_COUNT = 4000, TN_CHUNKED = 100 };

static long tn_slots[TN_COUNT];
static long tn_total = 0;
static long tn_fallback_total = 0;
static long tn_coarse_total = 0;
static long tn_allocs = 0;
static long tn_nested_total = 0;
static long tn_inner_total = 0;
static long tn_outer_slot_after_inner = -1;
static long tn_zero_total = 0;

static long tn_distinct_slots(void) {
    long seen = 0;
    for (long slot = 0; slot < 64; slot++) {
        for (int i = 0; i < TN_COUNT; i++) {
            if (tn_slots[i] == slot) { seen++; break; }
        }
    }
    return seen;
}

static void tn_body(void* env, int64_t index) {
    long* total = (long*)env;
    tn_slots[index] = (long)tn_parallel_current_worker();
    __atomic_add_fetch(total, (long)index, __ATOMIC_RELAXED);
    /* An allocation every 64 iterations: the helper is entered into the GC for its
       chunks, and the allocator's own poll is where a collection rendezvous is met. */
    if ((index & 63) == 0) {
        volatile char* p = (volatile char*)tn_gc_alloc(32, 8);
        if (p) __atomic_add_fetch(&tn_allocs, 1, __ATOMIC_RELAXED);
    }
}

static void tn_body_plain(void* env, int64_t index) {
    long* total = (long*)env;
    tn_slots[index] = (long)tn_parallel_current_worker();
    __atomic_add_fetch(total, (long)index, __ATOMIC_RELAXED);
}

static void tn_body_coarse(void* env, int64_t index) {
    long* total = (long*)env;
    __atomic_add_fetch(total, (long)index, __ATOMIC_RELAXED);
}

static void tn_body_inner(void* env, int64_t index) {
    __atomic_add_fetch((long*)env, (long)index, __ATOMIC_RELAXED);
}

/// The compiler hands the runtime the body as a closure pair by address; the driver does
/// the same so its calls exercise the emitted shape.
static void tn_pool_for(int64_t count, int64_t grainsize, void (*body)(void*, int64_t), void* env) {
    struct { void* code; void* env; } pair = { (void*)body, env };
    tn_parallel_for(count, grainsize, &pair);
}

/* A pooled body that starts a pool call of its own: regions nest (design §42), so the
   inner call must work from a worker and must leave the outer worker's own slot in
   place when it returns. */
static void tn_body_nested(void* env, int64_t index) {
    tn_pool_for(4, 1, tn_body_inner, &tn_inner_total);
    __atomic_store_n(&tn_outer_slot_after_inner, tn_parallel_current_worker(), __ATOMIC_RELAXED);
    __atomic_add_fetch((long*)env, (long)index, __ATOMIC_RELAXED);
}

int main(void) {
    char main_marker = 0;
    tn_gc_init(&main_marker);
    for (int i = 0; i < TN_COUNT; i++) tn_slots[i] = -1;

    long slots_with_backend;
    tn_parallel_set_backend(tn_os_spawn, tn_os_join, 4);
    long predicted_full = tn_parallel_workers(TN_COUNT, 1);
    tn_pool_for(TN_COUNT, 1, tn_body, &tn_total);
    slots_with_backend = tn_distinct_slots();

    /* No backend installed: the capacity is one, so the whole range runs here. */
    tn_parallel_set_backend(0, 0, 1);
    long predicted_fallback = tn_parallel_workers(TN_COUNT, 1);
    for (int i = 0; i < TN_COUNT; i++) tn_slots[i] = -1;
    tn_pool_for(TN_COUNT, 1, tn_body_plain, &tn_fallback_total);

    tn_parallel_set_backend(tn_os_spawn, tn_os_join, 4);
    long predicted_coarse = tn_parallel_workers(TN_CHUNKED, 17);
    long predicted_zero = tn_parallel_workers(0, 1);
    tn_pool_for(TN_CHUNKED, 17, tn_body_coarse, &tn_coarse_total);

    /* Nested pool calls, and the two degenerate ranges. */
    tn_pool_for(8, 1, tn_body_nested, &tn_nested_total);
    tn_pool_for(10, 100, tn_body_coarse, &tn_coarse_total);
    tn_pool_for(0, 1, tn_body_coarse, &tn_zero_total);

    printf("total=%ld\n", __atomic_load_n(&tn_total, __ATOMIC_RELAXED));
    printf("slots=%ld capacity=%lld\n", slots_with_backend, (long long)tn_parallel_capacity());
    printf("fallback_total=%ld fallback_slots=%ld\n", __atomic_load_n(&tn_fallback_total, __ATOMIC_RELAXED), tn_distinct_slots());
    printf("coarse_total=%ld allocs=%ld\n", __atomic_load_n(&tn_coarse_total, __ATOMIC_RELAXED), __atomic_load_n(&tn_allocs, __ATOMIC_RELAXED) > 0 ? 1L : 0L);
    printf("predicted=%ld fallback_predicted=%ld coarse_predicted=%ld zero_predicted=%ld\n",
        predicted_full, predicted_fallback, predicted_coarse, predicted_zero);
    printf("nested=%ld inner=%ld outer_slot_after_inner=%ld zero=%ld\n",
        __atomic_load_n(&tn_nested_total, __ATOMIC_RELAXED),
        __atomic_load_n(&tn_inner_total, __ATOMIC_RELAXED),
        __atomic_load_n(&tn_outer_slot_after_inner, __ATOMIC_RELAXED),
        __atomic_load_n(&tn_zero_total, __ATOMIC_RELAXED));
    return 0;
}
"##;

/// The exact total of 0 + 1 + … + 3999, then the slot and capacity fields.
const EXPECTED: &str = "total=7998000\nslots=";

#[test]
fn the_pool_runs_the_range_exactly_on_more_than_one_slot() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let driver = format!("{BACKEND}{DRIVER}");
    let stdout = compile_and_run("parallel_for_pool", &driver, &[]).expect("pool run");
    let stdout = stdout.replace("\r\n", "\n");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 6, "unexpected output: {stdout}");
    assert!(stdout.starts_with(EXPECTED), "{stdout}");
    let slots: i64 = lines[1]
        .strip_prefix("slots=")
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(-1);
    assert!(
        (2..=4).contains(&slots),
        "the range must have run on more than one granted slot: {stdout}"
    );
    assert!(lines[1].ends_with("capacity=4"), "{stdout}");
    // The participating slot count can be asked for *before* the call: the first field
    // must equal the slots the range observably ran on, the fallback query (capacity one)
    // answers one, a coarse grain is capped by the granted capacity, and an empty range
    // still asks for a one-cell block.
    assert_eq!(
        lines[4],
        format!("predicted={slots} fallback_predicted=1 coarse_predicted=4 zero_predicted=1"),
        "{stdout}"
    );
    assert_eq!(lines[2], "fallback_total=7998000 fallback_slots=1");
    // The second coarse call reuses the first phase's accumulator (4950 for 100 elements, then
    // 45 more for the 10-element range whose grain exceeds it).
    assert_eq!(lines[3], "coarse_total=4995 allocs=1");
    assert!(lines[5].starts_with("nested=28 inner=48 "), "{stdout}");
    assert!(lines[5].ends_with("zero=0"), "{stdout}");
    // The outer worker's own slot survives the inner pool call.
    let outer_slot: i64 = lines[5]
        .split_whitespace()
        .find_map(|field| field.strip_prefix("outer_slot_after_inner="))
        .and_then(|value| value.parse().ok())
        .unwrap_or(-1);
    assert!(
        (0..=3).contains(&outer_slot),
        "a nested pool call must restore the outer worker's slot: {stdout}"
    );
}

/// The report with the outer slot masked, plus the slot itself. Which worker runs a given
/// chunk is a scheduling matter, so two runs may legitimately report different slots;
/// everything else in the report must be identical.
fn mask_outer_slot(stdout: &str) -> (String, Option<i64>) {
    const FIELD: &str = "outer_slot_after_inner=";
    let mut masked = String::new();
    let mut slot = None;
    for line in stdout.lines() {
        match line.find(FIELD) {
            Some(index) => {
                let rest = &line[index + FIELD.len()..];
                let digits: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || *c == '-')
                    .collect();
                slot = digits.parse().ok();
                masked.push_str(&line[..index]);
                masked.push_str(FIELD);
                masked.push('*');
                masked.push_str(&rest[digits.len()..]);
                masked.push('\n');
            }
            None => {
                masked.push_str(line);
                masked.push('\n');
            }
        }
    }
    (masked, slot)
}

#[test]
fn a_forced_collection_changes_nothing_observable() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let driver = format!("{BACKEND}{DRIVER}");
    let plain = compile_and_run("parallel_for_gc_off", &driver, &[]).expect("pool run");
    let collected = compile_and_run("parallel_for_gc_on", &driver, &[("TN_GC_THRESHOLD", "1")])
        .expect("pool run with collections");
    let (plain_masked, plain_slot) = mask_outer_slot(&plain.replace("\r\n", "\n"));
    let (collected_masked, collected_slot) = mask_outer_slot(&collected.replace("\r\n", "\n"));
    assert_eq!(
        collected_masked, plain_masked,
        "a collection while helpers run must not change the result"
    );
    assert!(matches!(plain_slot, Some(0..=3)), "{plain}");
    assert!(matches!(collected_slot, Some(0..=3)), "{collected}");
}
/// The hosted runtime installs the platform's own thread backend, so a region grants the
/// platform's capacity (the processor count, capped) rather than one. The expectation is
/// computed in the driver with the same API the runtime uses, so the check is exact on any
/// machine: the granted capacity must equal it, and a pooled range must then observably run on
/// exactly that many slots (one chunk per granted slot).
const HOST_DRIVER: &str = r##"
enum { TN_HOST_COUNT = 64 };

static long tn_host_slots[TN_HOST_COUNT];

static int64_t tn_expected_capacity(void) {
#if defined(_WIN32)
    SYSTEM_INFO info;
    GetSystemInfo(&info);
    int64_t n = (int64_t)info.dwNumberOfProcessors;
#else
    int64_t n = (int64_t)sysconf(_SC_NPROCESSORS_ONLN);
#endif
    if (n < 1) n = 1;
    if (n > 8) n = 8;
    return n;
}

static void tn_host_writer(void* env, int64_t index) {
    (void)env;
    tn_host_slots[index] = (long)tn_parallel_current_worker();
}

static long tn_host_distinct(void) {
    long seen = 0;
    for (long slot = 0; slot < 64; slot++) {
        for (int i = 0; i < TN_HOST_COUNT; i++) {
            if (tn_host_slots[i] == slot) { seen++; break; }
        }
    }
    return seen;
}

int main(void) {
    char main_marker = 0;
    tn_gc_init(&main_marker);
    for (int i = 0; i < TN_HOST_COUNT; i++) tn_host_slots[i] = -1;
    /* The default backend is installed lazily, so ask for it the way a region would. */
    tn_parallel_ensure_backend();
    printf("capacity_ok=%lld\n", tn_parallel_capacity() == tn_expected_capacity() ? 1LL : 0LL);
    printf("capacity=%lld\n", (long long)tn_parallel_capacity());
    struct { void* code; void* env; } pair = { (void*)tn_host_writer, 0 };
    tn_parallel_for(TN_HOST_COUNT, 1, &pair);
    printf("slots=%ld\n", tn_host_distinct());
    return 0;
}
"##;

/// A47-03: `tn run --parallel=deterministic` sets `TN_PARALLEL_WORKERS=1` for the
/// child, so the runtime must report exactly one participating slot even though
/// concurrent dispatch would otherwise be available on a multi-core host.
#[test]
fn an_explicit_one_worker_override_is_honored() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let driver = r##"
int main(void) {
    char main_marker = 0;
    tn_gc_init(&main_marker);
    long long workers = (long long)tn_parallel_workers(100, 1);
    printf("capacity=%lld workers=%lld\n", (long long)tn_parallel_capacity(), workers);
    return 0;
}
"##;
    let out = compile_and_run("parallel_one_slot", driver, &[("TN_PARALLEL_WORKERS", "1")])
        .expect("single-slot run");
    let out = out.replace("\r\n", "\n");
    assert_eq!(out.trim(), "capacity=1 workers=1", "{out}");
}

#[test]
fn the_hosted_runtime_installs_the_platform_backend_when_opted_in() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let driver = format!("{BACKEND}{HOST_DRIVER}");
    // A47-01: concurrent dispatch is opt-in, so the hosted backend is requested
    // through `TN_PARALLEL_WORKERS` (8 is the runtime's own slot cap).
    let stdout = compile_and_run(
        "parallel_for_host",
        &driver,
        &[("TN_PARALLEL_WORKERS", "8")],
    )
    .expect("hosted pool run");
    let stdout = stdout.replace("\r\n", "\n");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 3, "unexpected output: {stdout}");
    assert_eq!(lines[0], "capacity_ok=1", "{stdout}");
    let capacity: i64 = lines[1]
        .strip_prefix("capacity=")
        .and_then(|n| n.parse().ok())
        .unwrap_or(-1);
    let slots: i64 = lines[2]
        .strip_prefix("slots=")
        .and_then(|n| n.parse().ok())
        .unwrap_or(-1);
    assert!((1..=8).contains(&capacity), "{stdout}");
    // One chunk per granted slot, so the range observably runs on all of them — and on one
    // when the platform has a single processor.
    assert_eq!(slots, capacity, "{stdout}");
}

/// A47-01 (Phase 47 §1 stage gate): without the opt-in the runtime does not
/// install the platform's thread backend, so the capacity stays one and every
/// region runs the legal single-slot schedule (design §46). Re-enabling the
/// default is deferred until A18-01, A18-03, A45-03, A47-02 and
/// A50-owning-storage-02 are all closed.
const OPT_IN_DRIVER: &str = r##"
int main(void) {
    char main_marker = 0;
    tn_gc_init(&main_marker);
    tn_parallel_ensure_backend();
    printf("capacity=%lld\n", (long long)tn_parallel_capacity());
    return 0;
}
"##;

#[test]
fn concurrent_dispatch_is_off_without_opt_in() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let stdout =
        compile_and_run("parallel_for_default_off", OPT_IN_DRIVER, &[]).expect("default pool run");
    assert_eq!(stdout.replace("\r\n", "\n").trim(), "capacity=1");
}

/// A47-04: a nested pool call must not start a private pool. The counting backend
/// makes the outer call's helper spawns visible, and the inner calls must add none.
const NESTED_DRIVER: &str = r##"
static long tn_total = 0;
static long tn_spawns = 0;

static void tn_inner_body(void* env, int64_t index) {
    __atomic_add_fetch((long*)env, (long)index, __ATOMIC_RELAXED);
}

static void tn_outer_body(void* env, int64_t index) {
    struct { void* code; void* env; } pair = { (void*)tn_inner_body, env };
    tn_parallel_for(4, 1, &pair);
}

static int tn_counting_spawn(void* (*entry)(void*), void* arg, void** handle) {
    __atomic_add_fetch(&tn_spawns, 1, __ATOMIC_RELAXED);
    return tn_os_spawn(entry, arg, handle);
}

int main(void) {
    char main_marker = 0;
    tn_gc_init(&main_marker);
    tn_parallel_set_backend(tn_counting_spawn, tn_os_join, 4);
    long before = __atomic_load_n(&tn_spawns, __ATOMIC_RELAXED);
    struct { void* code; void* env; } pair = { (void*)tn_outer_body, &tn_total };
    tn_parallel_for(8, 1, &pair);
    long spawned = __atomic_load_n(&tn_spawns, __ATOMIC_RELAXED) - before;
    /* 8 outer iterations x (0+1+2+3), each inner call run on the caller's slot. */
    printf("spawned=%ld total=%ld\n", spawned, tn_total);
    return 0;
}
"##;

#[test]
fn a_nested_region_inherits_the_executor_instead_of_spawning_a_private_pool() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let driver = format!("{BACKEND}{NESTED_DRIVER}");
    let stdout = compile_and_run("parallel_for_nested", &driver, &[]).expect("nested run");
    let stdout = stdout.replace("\r\n", "\n");
    // Capacity four over eight outer chunks: the outer call starts three helpers.
    // The eight inner calls must not start any (before A47-04 each started three).
    assert_eq!(
        stdout.trim(),
        "spawned=3 total=48",
        "a nested region must inherit the executor: {stdout}"
    );
}

/// CR-runtime-c-10: `tn_parallel_workers` is a grant bound, not the actual count.
/// A backend whose spawn fails after one helper participates on three slots (the
/// caller's own slice, one helper, and the leftover run on the caller), while the
/// prediction stays four; `tn_parallel_last_participants` reports the truth.
#[test]
fn a_failed_spawn_reports_the_actual_participants() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let driver = format!("{BACKEND}{FLAKY_DRIVER}");
    let stdout = compile_and_run("parallel_for_flaky_spawn", &driver, &[]).expect("flaky run");
    assert_eq!(
        stdout.replace("\r\n", "\n").trim(),
        "predicted=4 actual=3 total=79800",
        "{stdout}"
    );
}

/// CR-runtime-c-10 (the A47-04 loose end): inside a chunk the nested region runs on
/// one slot, so the prediction is one and the recorded count is one; the outer call
/// still records its own participants after its body returns.
#[test]
fn a_nested_call_predicts_one_slot_and_records_it() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let driver = format!("{BACKEND}{NESTED_PREDICTION_DRIVER}");
    let stdout = compile_and_run("parallel_for_nested_prediction", &driver, &[])
        .expect("nested prediction run");
    assert_eq!(
        stdout.replace("\r\n", "\n").trim(),
        "outer_predicted=4 outer_actual=4 inner_predicted=1 inner_actual=1",
        "{stdout}"
    );
}

/// CR-runtime-c-10: the spawn succeeds once and then fails, so only the caller, one
/// helper and the leftover slot participate.
const FLAKY_DRIVER: &str = r##"
static long tn_total = 0;
static long tn_spawn_attempts = 0;

static void tn_body(void* env, int64_t index) {
    __atomic_add_fetch((long*)env, (long)index, __ATOMIC_RELAXED);
}

static int tn_flaky_spawn(void* (*entry)(void*), void* arg, void** handle) {
    if (__atomic_load_n(&tn_spawn_attempts, __ATOMIC_RELAXED) >= 1) return 0;
    __atomic_add_fetch(&tn_spawn_attempts, 1, __ATOMIC_RELAXED);
    return tn_os_spawn(entry, arg, handle);
}

int main(void) {
    char main_marker = 0;
    tn_gc_init(&main_marker);
    tn_parallel_set_backend(tn_flaky_spawn, tn_os_join, 4);
    long predicted = (long)tn_parallel_workers(400, 100);
    struct { void* code; void* env; } pair = { (void*)tn_body, &tn_total };
    tn_parallel_for(400, 100, &pair);
    printf("predicted=%ld actual=%ld total=%ld\n",
        predicted, (long)tn_parallel_last_participants(), tn_total);
    return 0;
}
"##;

/// CR-runtime-c-10 / A47-04: the nested call sees one participating slot.
const NESTED_PREDICTION_DRIVER: &str = r##"
static long tn_inner_predicted = -1;
static long tn_inner_actual = -1;
static long tn_total = 0;

static void tn_inner_body(void* env, int64_t index) {
    __atomic_add_fetch((long*)env, (long)index, __ATOMIC_RELAXED);
}

static void tn_outer_body(void* env, int64_t index) {
    struct { void* code; void* env; } pair = { (void*)tn_inner_body, env };
    tn_parallel_for(4, 1, &pair);
    __atomic_store_n(&tn_inner_predicted, (long)tn_parallel_workers(4, 1), __ATOMIC_RELAXED);
    __atomic_store_n(&tn_inner_actual, (long)tn_parallel_last_participants(), __ATOMIC_RELAXED);
    __atomic_add_fetch((long*)env, (long)index, __ATOMIC_RELAXED);
}

int main(void) {
    char main_marker = 0;
    tn_gc_init(&main_marker);
    tn_parallel_set_backend(tn_os_spawn, tn_os_join, 4);
    long outer_predicted = (long)tn_parallel_workers(8, 1);
    struct { void* code; void* env; } pair = { (void*)tn_outer_body, &tn_total };
    tn_parallel_for(8, 1, &pair);
    printf("outer_predicted=%ld outer_actual=%ld inner_predicted=%ld inner_actual=%ld\n",
        outer_predicted, (long)tn_parallel_last_participants(),
        __atomic_load_n(&tn_inner_predicted, __ATOMIC_RELAXED),
        __atomic_load_n(&tn_inner_actual, __ATOMIC_RELAXED));
    return 0;
}
"##;

/// A47-05: with no `grainsize` hint a short range runs serially, because starting a
/// helper costs more than a few iterations repay; an explicit hint is always honoured.
/// The counting backend shows how many helpers each call started.
const ADAPTIVE_DRIVER: &str = r##"
static long tn_spawns = 0;
static long tn_sum = 0;

static void tn_add_body(void* env, int64_t index) {
    __atomic_add_fetch((long*)env, 1, __ATOMIC_RELAXED);
}

static int tn_counting_spawn(void* (*entry)(void*), void* arg, void** handle) {
    __atomic_add_fetch(&tn_spawns, 1, __ATOMIC_RELAXED);
    return tn_os_spawn(entry, arg, handle);
}

static long tn_helpers(int64_t count, int64_t grainsize) {
    struct { void* code; void* env; } pair = { (void*)tn_add_body, &tn_sum };
    long before = __atomic_load_n(&tn_spawns, __ATOMIC_RELAXED);
    tn_parallel_for(count, grainsize, &pair);
    return __atomic_load_n(&tn_spawns, __ATOMIC_RELAXED) - before;
}

int main(void) {
    char main_marker = 0;
    tn_gc_init(&main_marker);
    tn_parallel_set_backend(tn_counting_spawn, tn_os_join, 4);
    long small_unset = tn_helpers(10, 0);
    long small_hint = tn_helpers(10, 1);
    long large_unset = tn_helpers(1000, 0);
    printf("small_unset=%ld small_hint=%ld large_unset=%ld workers_small=%ld workers_large=%ld sum=%ld\n",
        small_unset, small_hint, large_unset,
        (long)tn_parallel_workers(10, 0), (long)tn_parallel_workers(1000, 0), tn_sum);
    return 0;
}
"##;

#[test]
fn a_short_range_without_a_grainsize_hint_runs_serially() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let driver = format!("{BACKEND}{ADAPTIVE_DRIVER}");
    let stdout = compile_and_run("parallel_for_adaptive", &driver, &[]).expect("adaptive run");
    let stdout = stdout.replace("\r\n", "\n");
    // Capacity four: an unhinted range of 10 starts no helper (and the grant bound agrees),
    // the same range with `grainsize 1` starts three, and 1000 unhinted iterations start
    // three. Every iteration still runs once: 10 + 10 + 1000.
    assert_eq!(
        stdout.trim(),
        "small_unset=0 small_hint=3 large_unset=3 workers_small=1 workers_large=4 sum=1020",
        "adaptive serial fallback: {stdout}"
    );
}
