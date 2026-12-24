//! CR-runtime-c-05: an **unregistered** thread may drive a collection. It must
//! then wait for every registered mutator (it is not one of them) and must not
//! scan a foreign thread's stack; otherwise a live object rooted only on the
//! main stack is collected.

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
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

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
    let output = Command::new(&exe)
        .output()
        .map_err(|e| format!("failed to run {name}: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "`{name}` exited with {:?}\nstdout:\n{}\nstderr:\n{}",
            output.status.code(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

const DRIVER: &str = r##"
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

static volatile int tn_started;

#if defined(_WIN32)
static DWORD WINAPI tn_collector_main(LPVOID arg) {
    (void)arg;
    tn_started = 1;
    tn_gc_collect();
    return 0;
}
#else
static void* tn_collector_main(void* arg) {
    (void)arg;
    tn_started = 1;
    tn_gc_collect();
    return 0;
}
#endif

/* The live root sits in this frame, below the `marker` whose address is the
   registered stack bottom in main, so the conservative scan covers it. */
static int hold_live(size_t* before_out, size_t* after_out) {
    unsigned char* volatile live = (unsigned char*)tn_gc_alloc(64, 8);
    live[0] = 0x5a;
    live[1] = 0x33;
    size_t before = tn_gc_object_count();

    tn_os_thread t;
    if (!tn_os_spawn(&t, tn_collector_main, 0)) {
        printf("spawn-failed\n");
        return 0;
    }
    while (!tn_started) { }
    /* No allocation in this window, so this thread cannot park. A collector
       that subtracts itself unconditionally proceeds without waiting and
       traces without this stack, freeing `live`. */
    for (volatile long i = 0; i < 50000000; i++) { }

    unsigned char* tmp = (unsigned char*)tn_gc_alloc(32, 8);
    tmp[0] = 1;
    tn_os_join(t);

    *before_out = before;
    *after_out = tn_gc_object_count();
    return live[0] == 0x5a && live[1] == 0x33 && *after_out >= before + 1;
}

int main(void) {
    char marker;
    tn_gc_init(&marker);
    size_t before = 0;
    size_t after = 0;
    int ok = hold_live(&before, &after);
    printf("%s %zu %zu\n", ok ? "ok" : "bad", before, after);
    return ok ? 0 : 2;
}
"##;

#[test]
fn an_unregistered_collector_waits_for_every_mutator() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let out = compile_and_run("tn_gc_unregistered_collector", DRIVER).expect("compile and run");
    println!("unregistered collector: {out}");
    assert!(out.starts_with("ok "), "{out}");
}
