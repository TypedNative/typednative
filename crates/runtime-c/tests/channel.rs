//! Phase 47 increment F (design §26): the bounded-channel primitive.
//!
//! Design §26 keeps channels library/runtime primitives and prefers the bounded
//! form, so the runtime owns the algorithm over *caller* storage the way it does
//! for the locks: `tn_channel_send`/`tn_channel_receive` move one element when
//! the ring has room or an item and block otherwise. The test is the two-sided
//! evidence such a primitive owes: no element is lost or duplicated when two
//! senders and two receivers share a four-slot ring (a send on a full ring waits
//! for a drain, a receive on an empty ring waits for a send), and `capacity 0`
//! clamps to one and still round-trips.
//!
//! A second run forces a collection on every allocation (`TN_GC_THRESHOLD=1`)
//! while peers sleep on channel notifications. The collector must be able to
//! trace their roots without waiting for them to resume.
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

fn matrix(name: &str, driver: &str, check: impl Fn(&str, Result<String, String>)) {
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            let case = format!("{name}{opt}_no_gc_{no_gc}");
            check(&case, compile_variant(&case, driver, &[], opt, no_gc));
        }
    }
}

fn compile_variant(
    name: &str,
    driver: &str,
    env: &[(&str, &str)],
    opt: &str,
    no_gc: bool,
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
        .args(cfg!(target_os = "linux").then_some("-pthread"))
        .args(no_gc.then_some("-DTN_NO_GC"))
        .arg("-Wno-deprecated-declarations")
        .args(cfg!(target_os = "linux").then_some("-lm"))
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
    let err_path = dir.join(format!("{name}.err"));
    let err_file = std::fs::File::create(&err_path).map_err(|e| e.to_string())?;
    let mut child = command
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
                    return Err(format!(
                        "`{name}` exceeded {RUN_TIMEOUT:?} (channel deadlock?)"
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

/// C driver: Win32 threads on Windows, pthreads elsewhere (the same shim the
/// GC's thread-safety and barrier evidence use).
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

/// Two receivers drain a four-slot ring that two senders fill. Receivers are
/// spawned first so they block on an empty ring before any sender runs; each
/// sender `s` sends `s * 100000 + i` for `i in 0..499`. Every element that
/// arrives must claim a distinct slot in the expected set. Count and sum
/// alone would miss two duplicates that cancel out two missing elements.
///
/// The main thread is the rendezvous driver: it allocates while the peers run,
/// which under `TN_GC_THRESHOLD=1` collects on every allocation, then
/// unregisters before blocking in join (a thread that will not reach a safepoint
/// must not stay registered — the hazard `threadsafe_gc.rs` records).
const DRIVER: &str = r##"
enum {
    TN_SLOTS = 4,
    TN_SENDERS = 2,
    TN_RECEIVERS = 2,
    TN_PER_SENDER = 500,
    TN_PER_RECEIVER = 500,
    TN_THREADS = TN_SENDERS + TN_RECEIVERS,
    TN_ALLOCS = 200
};

static int64_t tn_ch[4];
static int64_t tn_slots[TN_SLOTS];
static long tn_total = 0;
static long tn_count = 0;
static int tn_ready = 0;
static int tn_seen[TN_SENDERS][TN_PER_SENDER];

static void tn_receiver_body(void) {
    for (int i = 0; i < TN_PER_RECEIVER; i++) {
        int64_t got = 0;
        if (i & 1) {
            while (!tn_channel_try_take(tn_ch, tn_slots, sizeof(got), &got)) tn_gc_safepoint();
        } else {
            tn_channel_receive(tn_ch, tn_slots, sizeof(got), &got);
        }
        uint64_t sender = (uint64_t)got / 100000;
        uint64_t seq = (uint64_t)got % 100000;
        if (sender >= TN_SENDERS || seq >= TN_PER_SENDER ||
            __atomic_exchange_n(&tn_seen[sender][seq], 1, __ATOMIC_RELAXED)) abort();
        __atomic_add_fetch(&tn_total, got, __ATOMIC_RELAXED);
        __atomic_add_fetch(&tn_count, 1, __ATOMIC_RELAXED);
    }
}

static void tn_sender_body(int s) {
    for (int i = 0; i < TN_PER_SENDER; i++) {
        int64_t v = (int64_t)s * 100000 + i;
        tn_channel_send(tn_ch, tn_slots, (int64_t)sizeof(int64_t), &v);
    }
}

#if defined(_WIN32)
static DWORD WINAPI tn_receiver_main(LPVOID arg) {
    (void)arg;
    char marker = 0;
    tn_gc_thread_enter(&marker);
    __atomic_add_fetch(&tn_ready, 1, __ATOMIC_RELEASE);
    tn_receiver_body();
    tn_gc_thread_exit();
    return 0;
}
static DWORD WINAPI tn_sender_main(LPVOID arg) {
    char marker = 0;
    tn_gc_thread_enter(&marker);
    __atomic_add_fetch(&tn_ready, 1, __ATOMIC_RELEASE);
    tn_sender_body((int)(intptr_t)arg);
    tn_gc_thread_exit();
    return 0;
}
#else
static void* tn_receiver_main(void* arg) {
    (void)arg;
    char marker = 0;
    tn_gc_thread_enter(&marker);
    __atomic_add_fetch(&tn_ready, 1, __ATOMIC_RELEASE);
    tn_receiver_body();
    tn_gc_thread_exit();
    return 0;
}
static void* tn_sender_main(void* arg) {
    char marker = 0;
    tn_gc_thread_enter(&marker);
    __atomic_add_fetch(&tn_ready, 1, __ATOMIC_RELEASE);
    tn_sender_body((int)(intptr_t)arg);
    tn_gc_thread_exit();
    return 0;
}
#endif

int main(void) {
    char main_marker = 0;
#ifndef TN_NO_GC
    tn_gc_init(&main_marker);
#endif

    /* capacity 0 clamps to 1 and still round-trips one element. */
    {
        int64_t clamp_ch[4];
        int64_t clamp_slot = 0;
        int64_t v = 42;
        int64_t got = 0;
        tn_channel_init(clamp_ch, 0);
        tn_channel_send(clamp_ch, &clamp_slot, (int64_t)sizeof(int64_t), &v);
        tn_channel_receive(clamp_ch, &clamp_slot, (int64_t)sizeof(int64_t), &got);
        if (got != v) return 3;
    }

    tn_channel_init(tn_ch, TN_SLOTS);

    tn_os_thread threads[TN_THREADS];
    /* Receivers first: they block on an empty ring, so a lost wakeup hangs here. */
    for (int i = 0; i < TN_RECEIVERS; i++) {
        if (!tn_os_spawn(&threads[i], tn_receiver_main, 0)) return 2;
    }
    for (int i = 0; i < TN_SENDERS; i++) {
        if (!tn_os_spawn(&threads[TN_RECEIVERS + i], tn_sender_main, (void*)(intptr_t)i)) return 2;
    }

    /* Wait until every peer is inside the channel, then force rendezvous. */
    while (__atomic_load_n(&tn_ready, __ATOMIC_ACQUIRE) < TN_THREADS) tn_gc_safepoint();
#ifndef TN_NO_GC
    for (int i = 0; i < TN_ALLOCS; i++) {
        volatile char* p = (volatile char*)tn_gc_alloc(16, 8);
        if (p) p[0] = 0;
    }
    tn_gc_thread_exit();
#endif

    for (int i = 0; i < TN_THREADS; i++) tn_os_join(threads[i]);

    printf("total=%ld\n", __atomic_load_n(&tn_total, __ATOMIC_RELAXED));
    printf("count=%ld\n", __atomic_load_n(&tn_count, __ATOMIC_RELAXED));
    return 0;
}
"##;

const EXPECTED: &str = "total=50249500\ncount=1000\n";

#[test]
fn the_channel_preserves_every_element_across_blocking_peers() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let driver = format!("{OS_THREADS}{DRIVER}");
    matrix("channel_stress", &driver, |case, out| {
        assert_eq!(out.unwrap().replace("\r\n", "\n"), EXPECTED, "{case}");
    });
}

#[test]
fn blocking_peers_survive_a_forced_collection() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let driver = format!("{OS_THREADS}{DRIVER}");
    for opt in ["-O0", "-O2"] {
        let name = format!("channel_stress_forced_gc{opt}");
        let out = compile_variant(&name, &driver, &[("TN_GC_THRESHOLD", "1")], opt, false)
            .expect("channel forced-collection run");
        assert_eq!(out.replace("\r\n", "\n"), EXPECTED, "{name}");
    }
}

/// Phase 47 rev 62: `close`. Queued elements survive a close and drain in order; once drained
/// `tn_channel_receive_or_closed` reports the end; a receiver blocked on an empty channel is
/// released by the close; closing twice is harmless.
const CLOSE_DRIVER: &str = r##"
static int64_t tn_cc[4];
static int64_t tn_cslots[4];
static long tn_cresult = -1;

static void tn_close_receiver_body(void) {
    int64_t got = 0;
    tn_cresult = tn_channel_receive_or_closed(tn_cc, tn_cslots, (int64_t)sizeof(int64_t), &got);
}
#if defined(_WIN32)
static DWORD WINAPI tn_close_receiver(LPVOID arg) {
    (void)arg;
    char marker = 0;
    tn_gc_thread_enter(&marker);
    tn_close_receiver_body();
    tn_gc_thread_exit();
    return 0;
}
#else
static void* tn_close_receiver(void* arg) {
    (void)arg;
    char marker = 0;
    tn_gc_thread_enter(&marker);
    tn_close_receiver_body();
    tn_gc_thread_exit();
    return 0;
}
#endif

int main(void) {
#ifndef TN_NO_GC
    char main_marker = 0;
    tn_gc_init(&main_marker);
#endif
    int64_t got = 0;
    int64_t a = 7, b = 9;

    int64_t ch[4];
    int64_t slots[4];
    tn_channel_init(ch, 4);
    if (tn_channel_is_closed(ch) != 0) return 10;
    tn_channel_send(ch, slots, (int64_t)sizeof(int64_t), &a);
    tn_channel_send(ch, slots, (int64_t)sizeof(int64_t), &b);
    tn_channel_close(ch);
    tn_channel_close(ch);
    if (tn_channel_is_closed(ch) != 1) return 11;
    if (tn_channel_receive_or_closed(ch, slots, (int64_t)sizeof(int64_t), &got) != 1 || got != 7) return 12;
    if (tn_channel_receive_or_closed(ch, slots, (int64_t)sizeof(int64_t), &got) != 1 || got != 9) return 13;
    if (tn_channel_receive_or_closed(ch, slots, (int64_t)sizeof(int64_t), &got) != 0) return 14;
    if (tn_channel_try_take(ch, slots, (int64_t)sizeof(int64_t), &got) != 0) return 15;

    tn_channel_init(tn_cc, 4);
    tn_os_thread t;
    if (!tn_os_spawn(&t, tn_close_receiver, 0)) return 2;
    /* The thread may have started without having registered its wait yet. */
    while (!__atomic_load_n(&tn_channel_wait_count, __ATOMIC_SEQ_CST)) tn_gc_safepoint();
    tn_gc_thread_exit();
    tn_channel_close(tn_cc);
    tn_os_join(t);
    printf("blocked=%ld\n", __atomic_load_n(&tn_cresult, __ATOMIC_RELAXED));
    return 0;
}
"##;

#[test]
fn close_drains_then_ends_and_releases_a_blocked_receiver() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let driver = format!("{OS_THREADS}{CLOSE_DRIVER}");
    matrix("channel_close", &driver, |case, out| {
        assert_eq!(out.unwrap().replace("\r\n", "\n"), "blocked=0\n", "{case}");
    });
}

// A compile failure, timeout or unrelated crash must never satisfy a negative case.
fn expect_abort(case: &str, result: Result<String, String>, message: &str) {
    let err = result.expect_err(case);
    assert!(
        err.contains("exited with") && err.contains(message),
        "{case}: {err}"
    );
}

#[test]
fn a_send_on_a_closed_channel_aborts() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let driver = r##"
int main(void) {
#ifndef TN_NO_GC
    char marker = 0;
    tn_gc_init(&marker);
#endif
    int64_t ch[4];
    int64_t slot[1];
    int64_t v = 1;
    tn_channel_init(ch, 1);
    tn_channel_close(ch);
    tn_channel_send(ch, slot, (int64_t)sizeof(int64_t), &v);
    return 0;
}
"##;
    matrix("channel_close_send", driver, |case, result| {
        expect_abort(case, result, "typednative: send on a closed channel");
    });
}

// Wait for actual registration instead of racing a sleep against thread startup.
// A token without an OS event must interrupt an infinite wait too.
const NOTIFICATIONS: &str = r##"
static int64_t queue[4], ring, token, result, payload;
static int sending;
#if defined(_WIN32)
static DWORD WINAPI blocked(LPVOID arg) {
#else
static void* blocked(void* arg) {
#endif
    char marker = 0;
    tn_gc_thread_enter(&marker);
    if (sending)
        result = tn_channel_send_status(queue, &ring, 8, &payload, 1, token, INT64_MAX);
    else
        result = tn_channel_receive_status(queue, &ring, 8, &payload, token, INT64_MAX);
    tn_gc_thread_exit();
    return 0;
}

int main(void) {
#ifndef TN_NO_GC
    char marker = 0;
    tn_gc_init(&marker);
#endif
    for (int i = 0; i < 60; ++i) {
        int action = i % 3;
        sending = (i / 3) % 2;
        token = tn_cancel_new((i / 6) % 2);
        if (!token) return 1;
        payload = 42;
        int64_t item = 19, got = 0;
        tn_channel_init(queue, 1);
        if (sending) tn_channel_send(queue, &ring, 8, &item);
        tn_os_thread worker;
        if (!tn_os_spawn(&worker, blocked, 0)) return 2;
        while (!__atomic_load_n(&tn_channel_wait_count, __ATOMIC_SEQ_CST)) tn_gc_safepoint();
#ifndef TN_NO_GC
        tn_gc_collect();
#endif
        if (action == 0) tn_cancel_signal(token);
        else if (action == 1) tn_channel_close(queue);
        else if (sending) {
            if (!tn_channel_try_take(queue, &ring, 8, &got) || got != item) return 3;
        } else tn_channel_send(queue, &ring, 8, &item);
        TN_GC_BLOCKING(tn_os_join(worker));
        tn_cancel_release(token);
        if (tn_channel_wait_count || tn_channel_waiters) return 4;
        if (result != (action == 0 ? TN_CH_CANCELLED : action == 1 ? TN_CH_CLOSED : TN_CH_OK)) return 5;
        if (payload != (!sending && action == 2 ? item : 42)) return 6;
        if (sending && (!tn_channel_try_take(queue, &ring, 8, &got)
                     || got != (action == 2 ? 42 : item))) return 7;
        if (tn_channel_try_take(queue, &ring, 8, &got)) return 8;
    }
    tn_channel_init(queue, 1);
    int64_t end = tn_clock_monotonic_ns() + 5000000;
    if (tn_channel_receive_status(queue, &ring, 8, &payload, 0, end) != TN_CH_TIMEOUT) return 9;
    if (tn_clock_monotonic_ns() < end || tn_channel_wait_count) return 10;
    puts("ok");
    return 0;
}
"##;

#[test]
fn notifications_wake_registered_senders_and_receivers() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let driver = format!("{OS_THREADS}{NOTIFICATIONS}");
    matrix("channel_notify", &driver, |case, out| {
        assert_eq!(out.unwrap().trim(), "ok", "{case}");
    });
}

#[test]
fn invalid_capacity_is_rejected_before_allocation() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    for (name, count, stride) in [("zero", "0", 8), ("overflow", "INT64_MAX / 2", 16)] {
        let main =
            format!("int main(void) {{ tn_channel_alloc({count}, {stride}, 8); return 0; }}");
        matrix(&format!("channel_{name}"), &main, |case, result| {
            expect_abort(case, result, "typednative: invalid channel capacity");
        });
    }
}
