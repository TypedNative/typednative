//! Phase 51 section 2.34: the runtime pipe layer. A C driver compiled with the shared runtime creates pipes and
//! checks the stream semantics (data, end of stream only after the write end is gone, a write with no reader is a
//! broken-pipe error and not a signal), the deadline and token forms (a bounded wait, data written by another thread
//! while a timed read waits, a signaled token at once, a polled token within its slice, data winning over an expired
//! deadline and over a set token), a timed write against a full pipe, and a megabyte moved between two threads.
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
#include <pthread.h>
#include <unistd.h>
#endif

int64_t tn_os_pipe_create(uint64_t dest);
int64_t tn_os_pipe_close(int64_t h);
int64_t tn_os_pipe_read(int64_t h, uint64_t dest, uint64_t cap, int64_t timeout_ms, int64_t token);
int64_t tn_os_pipe_write(int64_t h, uint64_t src, uint64_t len, int64_t timeout_ms, int64_t token);
int64_t tn_cancel_new(int64_t wake);
int64_t tn_cancel_signal(int64_t token);
int64_t tn_cancel_release(int64_t token);

#define ADDR(x) ((uint64_t)(uintptr_t)(x))
#define TIMED_OUT (-100)
#define CANCELLED (-101)
#define BROKEN (-13)

static int64_t ms_since(int64_t start) { return (tn_clock_monotonic_ns() - start) / 1000000; }

typedef struct { int64_t h; int64_t delay_ms; const char* data; int64_t len; int64_t token; } job;

static void pause_ms(int64_t ms) {
#if defined(_WIN32)
    Sleep((DWORD)ms);
#else
    usleep((useconds_t)(ms * 1000));
#endif
}

static void delayed_write(job* j) {
    pause_ms(j->delay_ms);
    if (j->data) tn_os_pipe_write(j->h, ADDR(j->data), (uint64_t)j->len, -1, 0);
    if (j->token) tn_cancel_signal(j->token);
}

#if defined(_WIN32)
static DWORD WINAPI thread_main(LPVOID arg) { delayed_write((job*)arg); return 0; }
typedef HANDLE thread_t;
static thread_t start_thread(job* j) { return CreateThread(0, 0, thread_main, j, 0, 0); }
static void join_thread(thread_t t) { WaitForSingleObject(t, INFINITE); CloseHandle(t); }
#else
static void* thread_main(void* arg) { delayed_write((job*)arg); return 0; }
typedef pthread_t thread_t;
static thread_t start_thread(job* j) { pthread_t t; pthread_create(&t, 0, thread_main, j); return t; }
static void join_thread(thread_t t) { pthread_join(t, 0); }
#endif

/* a megabyte moved from one thread to another */
#define BIG 1048576
static int64_t big_writer;
static int64_t big_reader;
static volatile long big_sum_in = 0;

static void big_write_loop(void) {
    unsigned char* chunk = (unsigned char*)malloc(7000);
    int64_t sent = 0;
    int i;
    for (i = 0; i < 7000; i++) chunk[i] = (unsigned char)(i * 7 + 3);
    while (sent < BIG) {
        int64_t n = BIG - sent < 7000 ? BIG - sent : 7000;
        int64_t put = tn_os_pipe_write(big_writer, ADDR(chunk), (uint64_t)n, -1, 0);
        if (put <= 0) break;
        {
            int64_t k;
            for (k = 0; k < put; k++) big_sum_in += chunk[k];
        }
        sent += put;
    }
    free(chunk);
    tn_os_pipe_close(big_writer);
}
#if defined(_WIN32)
static DWORD WINAPI big_main(LPVOID arg) { (void)arg; big_write_loop(); return 0; }
#else
static void* big_main(void* arg) { (void)arg; big_write_loop(); return 0; }
#endif

int main(void) {
    int64_t ends[2];
    int64_t r, w, rc, start;
    char buf[8192];
    char* fill;
    int64_t total;
    job j;
    thread_t th;
    int64_t tok;

    /* data, then the end of the stream only once the write end is gone */
    rc = tn_os_pipe_create(ADDR(ends));
    printf("create=%lld\n", (long long)rc);
    r = ends[0];
    w = ends[1];
    printf("write=%lld\n", (long long)tn_os_pipe_write(w, ADDR("hello"), 5, -1, 0));
    printf("read=%lld\n", (long long)tn_os_pipe_read(r, ADDR(buf), sizeof buf, -1, 0));
    printf("zero_buffer=%lld\n", (long long)tn_os_pipe_read(r, ADDR(buf), 0, -1, 0));
    printf("close_writer=%lld\n", (long long)tn_os_pipe_close(w));
    printf("eof=%lld\n", (long long)tn_os_pipe_read(r, ADDR(buf), sizeof buf, -1, 0));
    printf("eof_timed=%lld\n", (long long)tn_os_pipe_read(r, ADDR(buf), sizeof buf, 100, 0));
    tn_os_pipe_close(r);

    /* a write with no reader is an error, not a signal */
    tn_os_pipe_create(ADDR(ends));
    tn_os_pipe_close(ends[0]);
    printf("broken=%lld\n", (long long)tn_os_pipe_write(ends[1], ADDR("x"), 1, -1, 0));
    printf("broken_timed=%lld\n", (long long)tn_os_pipe_write(ends[1], ADDR("x"), 1, 100, 0));
    tn_os_pipe_close(ends[1]);

    /* a bounded wait on an empty pipe */
    tn_os_pipe_create(ADDR(ends));
    r = ends[0];
    w = ends[1];
    start = tn_clock_monotonic_ns();
    printf("timeout=%lld\n", (long long)tn_os_pipe_read(r, ADDR(buf), sizeof buf, 60, 0));
    {
        int64_t e = ms_since(start);
        printf("timeout_elapsed_ok=%d\n", e >= 55 && e < 600);
    }
    start = tn_clock_monotonic_ns();
    printf("timeout_zero=%lld\n", (long long)tn_os_pipe_read(r, ADDR(buf), sizeof buf, 0, 0));
    printf("timeout_zero_fast=%d\n", ms_since(start) < 200);

    /* data written by another thread while a timed read waits */
    j.h = w; j.delay_ms = 40; j.data = "abc"; j.len = 3; j.token = 0;
    th = start_thread(&j);
    start = tn_clock_monotonic_ns();
    printf("late_data=%lld\n", (long long)tn_os_pipe_read(r, ADDR(buf), sizeof buf, 5000, 0));
    printf("late_data_fast=%d\n", ms_since(start) < 1500);
    join_thread(th);

    /* a signaled token cancels at once */
    tok = tn_cancel_new(1);
    j.h = w; j.delay_ms = 40; j.data = 0; j.len = 0; j.token = tok;
    th = start_thread(&j);
    start = tn_clock_monotonic_ns();
    printf("cancel_signaled=%lld\n", (long long)tn_os_pipe_read(r, ADDR(buf), sizeof buf, 10000, tok));
    printf("cancel_signaled_fast=%d\n", ms_since(start) < 1500);
    join_thread(th);
    tn_cancel_release(tok);

    /* a polled token is observed within its slice */
    tok = tn_cancel_new(0);
    j.h = w; j.delay_ms = 40; j.data = 0; j.len = 0; j.token = tok;
    th = start_thread(&j);
    start = tn_clock_monotonic_ns();
    printf("cancel_polled=%lld\n", (long long)tn_os_pipe_read(r, ADDR(buf), sizeof buf, 10000, tok));
    printf("cancel_polled_fast=%d\n", ms_since(start) < 1500);
    join_thread(th);
    tn_cancel_release(tok);

    /* data wins over a set token and over an expired deadline */
    tok = tn_cancel_new(1);
    tn_cancel_signal(tok);
    tn_os_pipe_write(w, ADDR("zz"), 2, -1, 0);
    printf("data_beats_token=%lld\n", (long long)tn_os_pipe_read(r, ADDR(buf), sizeof buf, 10000, tok));
    printf("token_without_data=%lld\n", (long long)tn_os_pipe_read(r, ADDR(buf), sizeof buf, 10000, tok));
    tn_cancel_release(tok);
    tn_os_pipe_write(w, ADDR("yy"), 2, -1, 0);
    printf("data_beats_deadline=%lld\n", (long long)tn_os_pipe_read(r, ADDR(buf), sizeof buf, 0, 0));

    /* a timed write against a full pipe: times out, then succeeds once the reader drains */
    fill = (char*)malloc(4096);
    memset(fill, 'f', 4096);
    total = 0;
    for (;;) {
        int64_t put = tn_os_pipe_write(w, ADDR(fill), 4096, 0, 0);
        if (put < 0) { printf("fill_end=%lld\n", (long long)put); break; }
        total += put;
        if (total > 4000000) { printf("fill_end=runaway\n"); break; }
    }
    printf("full_pipe_bytes_ok=%d\n", total >= 4096 && total <= 1100000);
    start = tn_clock_monotonic_ns();
    printf("write_timeout=%lld\n", (long long)tn_os_pipe_write(w, ADDR(fill), 4096, 60, 0));
    {
        int64_t e = ms_since(start);
        printf("write_timeout_elapsed_ok=%d\n", e >= 55 && e < 600);
    }
    {
        int64_t drained = 0;
        while (drained < 8192) {
            int64_t got = tn_os_pipe_read(r, ADDR(buf), 4096, 1000, 0);
            if (got <= 0) break;
            drained += got;
        }
        printf("drained_ok=%d\n", drained >= 8192);
    }
    printf("write_after_drain_ok=%d\n", tn_os_pipe_write(w, ADDR(fill), 4096, 1000, 0) > 0);
    free(fill);
    tn_os_pipe_close(r);
    tn_os_pipe_close(w);

    /* a megabyte between two threads, summed on both sides */
    tn_os_pipe_create(ADDR(ends));
    big_reader = ends[0];
    big_writer = ends[1];
    {
        int64_t got_total = 0;
        long sum_out = 0;
#if defined(_WIN32)
        HANDLE bt = CreateThread(0, 0, big_main, 0, 0, 0);
#else
        pthread_t bt;
        pthread_create(&bt, 0, big_main, 0);
#endif
        for (;;) {
            int64_t got = tn_os_pipe_read(big_reader, ADDR(buf), sizeof buf, 5000, 0);
            int64_t k;
            if (got <= 0) { printf("big_end=%lld\n", (long long)got); break; }
            for (k = 0; k < got; k++) sum_out += (unsigned char)buf[k];
            got_total += got;
        }
#if defined(_WIN32)
        WaitForSingleObject(bt, INFINITE);
        CloseHandle(bt);
#else
        pthread_join(bt, 0);
#endif
        printf("big_bytes=%lld\n", (long long)got_total);
        printf("big_sum_equal=%d\n", sum_out == big_sum_in);
    }
    tn_os_pipe_close(big_reader);
    printf("done\n");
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
    let c_path = dir.join("os_pipe.c");
    let exe = dir.join("os_pipe.exe");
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
fn pipes_carry_bytes_end_cleanly_and_honor_deadlines_and_tokens() {
    if !clang_available() {
        eprintln!("skipped: clang is required");
        return;
    }
    let out = run().expect("the driver builds and runs");
    assert!(out.contains("done"), "{out}");
    let eq = |key: &str, want: &str| assert_eq!(get(&out, key), want, "{key} in:\n{out}");
    eq("create", "0");
    eq("write", "5");
    eq("read", "5");
    eq("zero_buffer", "0");
    eq("close_writer", "0");
    eq("eof", "0");
    eq("eof_timed", "0");
    eq("broken", "-13");
    eq("broken_timed", "-13");
    eq("timeout", "-100");
    eq("timeout_elapsed_ok", "1");
    eq("timeout_zero", "-100");
    eq("timeout_zero_fast", "1");
    eq("late_data", "3");
    eq("late_data_fast", "1");
    eq("cancel_signaled", "-101");
    eq("cancel_signaled_fast", "1");
    eq("cancel_polled", "-101");
    eq("cancel_polled_fast", "1");
    eq("data_beats_token", "2");
    eq("token_without_data", "-101");
    eq("data_beats_deadline", "2");
    eq("fill_end", "-100");
    eq("full_pipe_bytes_ok", "1");
    eq("write_timeout", "-100");
    eq("write_timeout_elapsed_ok", "1");
    eq("drained_ok", "1");
    eq("write_after_drain_ok", "1");
    eq("big_end", "0");
    eq("big_bytes", "1048576");
    eq("big_sum_equal", "1");
}
