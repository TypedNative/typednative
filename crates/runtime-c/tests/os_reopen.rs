//! Phase 51 section 2.33 item 6: `tn_os_reopen` returns another handle to the same directory with its
//! own enumeration state. The C driver compiles with the shared runtime and runs on a real directory of
//! 300 files: a reopened handle lists the same entries, closing either handle leaves the other usable,
//! the new handle is not inherited by a child process, and several threads, each listing through its own
//! reopened handle in a loop, always see all 300 entries (a duplicated descriptor shares the directory
//! position on POSIX, which is the failure the reopen exists to avoid).
//!
//! Skipped when `clang` is not on `PATH`.

use std::path::{Path, PathBuf};
use std::process::Command;
use test_support::scratch::Scratch;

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
#include <fcntl.h>
#include <pthread.h>
#endif

int64_t tn_os_open_host_dir(uint64_t path, uint64_t len);
int64_t tn_os_open(int64_t dir, uint64_t name, uint64_t name_len, uint64_t flags);
int64_t tn_os_close(int64_t handle);
int64_t tn_os_reopen(int64_t handle);
int64_t tn_os_list_dir_kinds(int64_t dir, uint64_t dest, uint64_t cap);

#define S(x) ((uint64_t)(uintptr_t)(x)), ((uint64_t)strlen(x))
#define CREATE_WRITE (8 | 2)
#define FILES 300
#define LOOPS 300
#define THREADS 4

static int64_t root;
static volatile long bad = 0;

/* the number of entries a listing of `h` returns (each entry is u32 length, name, kind byte) */
static long entries(int64_t h) {
    unsigned char* buf = (unsigned char*)malloc(65536);
    int64_t need = tn_os_list_dir_kinds(h, (uint64_t)(uintptr_t)buf, 65536);
    long count = 0;
    int64_t at = 0;
    if (need < 0) { free(buf); return -1; }
    while (at < need) {
        uint32_t len = (uint32_t)buf[at] | ((uint32_t)buf[at + 1] << 8) | ((uint32_t)buf[at + 2] << 16) | ((uint32_t)buf[at + 3] << 24);
        at += 4 + len + 1;
        count++;
    }
    free(buf);
    return count;
}

static void list_loop(void) {
    int64_t mine = tn_os_reopen(root);
    int i;
    if (mine < 0) { bad++; return; }
    for (i = 0; i < LOOPS; i++) {
        if (entries(mine) != FILES) bad++;
    }
    tn_os_close(mine);
}

#if defined(_WIN32)
static DWORD WINAPI thread_main(LPVOID arg) { (void)arg; list_loop(); return 0; }
#else
static void* thread_main(void* arg) { (void)arg; list_loop(); return 0; }
#endif

int main(int argc, char** argv) {
    int i;
    int64_t twin, other;
    if (argc < 2) return 2;
    root = tn_os_open_host_dir((uint64_t)(uintptr_t)argv[1], (uint64_t)strlen(argv[1]));
    if (root < 0) { printf("root=%lld\n", (long long)root); return 3; }
    for (i = 0; i < FILES; i++) {
        char name[32];
        int64_t h;
        sprintf(name, "f%04d.txt", i);
        h = tn_os_open(root, S(name), CREATE_WRITE);
        if (h < 0) { printf("create=%lld\n", (long long)h); return 4; }
        tn_os_close(h);
    }
    printf("original=%ld\n", entries(root));
    twin = tn_os_reopen(root);
    printf("reopen_ok=%d\n", twin >= 0);
    if (twin < 0) { printf("reopen_code=%lld last=%ld\n", (long long)twin, (long)tn_os_last_code()); return 5; }
    printf("twin=%ld\n", entries(twin));
    /* closing the twin leaves the original usable, and the other way round */
    printf("close_twin=%lld\n", (long long)tn_os_close(twin));
    printf("after_twin=%ld\n", entries(root));
    other = tn_os_reopen(root);
    printf("other=%ld\n", entries(other));
#if !defined(_WIN32)
    printf("cloexec=%d\n", (fcntl((int)other, F_GETFD) & FD_CLOEXEC) != 0);
#else
    {
        DWORD flags = 0;
        GetHandleInformation((HANDLE)(intptr_t)other, &flags);
        printf("cloexec=%d\n", (flags & HANDLE_FLAG_INHERIT) == 0);
    }
#endif
    tn_os_close(other);
    /* each thread lists through its own reopened handle */
    {
#if defined(_WIN32)
        HANDLE ts[THREADS];
        for (i = 0; i < THREADS; i++) ts[i] = CreateThread(0, 0, thread_main, 0, 0, 0);
        for (i = 0; i < THREADS; i++) { WaitForSingleObject(ts[i], INFINITE); CloseHandle(ts[i]); }
#else
        pthread_t ts[THREADS];
        for (i = 0; i < THREADS; i++) pthread_create(&ts[i], 0, thread_main, 0);
        for (i = 0; i < THREADS; i++) pthread_join(ts[i], 0);
#endif
    }
    printf("concurrent_bad=%ld\n", bad);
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
    let c_path = dir.join("os_reopen.c");
    let exe = dir.join("os_reopen.exe");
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
    let scratch = Scratch::new("os_reopen");
    let work = scratch.path().join("tree");
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let out = Command::new(&exe)
        .arg(&work)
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
fn a_reopened_directory_has_its_own_enumeration_state() {
    if !clang_available() {
        eprintln!("skipped: clang is required");
        return;
    }
    let out = run().expect("the driver builds and runs");
    assert!(out.contains("done"), "{out}");
    assert_eq!(get(&out, "original"), "300", "{out}");
    assert_eq!(get(&out, "reopen_ok"), "1", "{out}");
    assert_eq!(get(&out, "twin"), "300", "{out}");
    assert_eq!(get(&out, "close_twin"), "0", "{out}");
    assert_eq!(get(&out, "after_twin"), "300", "{out}");
    assert_eq!(get(&out, "other"), "300", "{out}");
    assert_eq!(get(&out, "cloexec"), "1", "{out}");
    assert_eq!(get(&out, "concurrent_bad"), "0", "{out}");
}
