//! Phase 51 section 2.36: the runtime watch layer. A C driver compiled with the shared runtime watches a directory
//! opened from its verified parent and checks create, modify, remove and rename (paired), a recursive watch seeing a
//! file in a subdirectory and in a directory created after the watch (the create-then-watch race), a change behind a
//! link inside the watched tree not being reported, `Overflow` forced by a flood, the deadline and token forms, the
//! watcher outliving the parent handle it came from, and a removed watched directory giving `Overflow` and then the
//! end (`-102`).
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
#if defined(_WIN32)
#include <direct.h>
#define MKDIR(p) _mkdir(p)
#define RMDIR(p) _rmdir(p)
#else
#include <sys/stat.h>
#include <unistd.h>
#define MKDIR(p) mkdir(p, 0777)
#define RMDIR(p) rmdir(p)
#endif

int64_t tn_os_open_host_dir(uint64_t path, uint64_t len);
int64_t tn_os_close(int64_t handle);
int64_t tn_os_watch_open(int64_t parent, uint64_t name, uint64_t name_len, int64_t recursive);
int64_t tn_os_watch_next(int64_t handle, int64_t timeout_ms, int64_t token);
int64_t tn_os_watch_name_len(int64_t handle, int64_t which);
int64_t tn_os_watch_name_copy(int64_t handle, int64_t which, uint64_t dest, uint64_t cap);
int64_t tn_os_watch_close(int64_t handle);
int64_t tn_cancel_new(int64_t wake);
int64_t tn_cancel_signal(int64_t token);
int64_t tn_cancel_release(int64_t token);

#define ADDR(x) ((uint64_t)(uintptr_t)(x))

static char base[1024];

static void path_of(char* out, const char* rel) { snprintf(out, 1024, "%s/%s", base, rel); }
static void touch(const char* rel) { char p[1024]; FILE* f; path_of(p, rel); f = fopen(p, "wb"); if (f) fclose(f); }
static void append(const char* rel) { char p[1024]; FILE* f; path_of(p, rel); f = fopen(p, "ab"); if (f) { fputs("x", f); fclose(f); } }
static void mk(const char* rel) { char p[1024]; path_of(p, rel); MKDIR(p); }
static void rm(const char* rel) { char p[1024]; path_of(p, rel); remove(p); }
static void rd(const char* rel) { char p[1024]; path_of(p, rel); if (RMDIR(p) != 0) remove(p); }
static void mv(const char* a, const char* b) { char p[1024], q[1024]; path_of(p, a); path_of(q, b); rename(p, q); }

/* Reads events until `want` kind with `name` (first name) shows up, or the deadline; returns 1 when found. The
   second name of the matching event is copied into `second`. */
static int expect(int64_t w, int64_t want, const char* name, char* second) {
    int64_t start = tn_clock_monotonic_ns();
    for (;;) {
        char a[512], b[512];
        int64_t left = 3000 - (tn_clock_monotonic_ns() - start) / 1000000;
        int64_t k, n;
        if (left <= 0) return 0;
        k = tn_os_watch_next(w, left, 0);
        if (k < 0) return 0;
        n = tn_os_watch_name_copy(w, 0, ADDR(a), sizeof a - 1);
        a[n] = 0;
        n = tn_os_watch_name_copy(w, 1, ADDR(b), sizeof b - 1);
        b[n] = 0;
        if (k == want && (!name || !strcmp(a, name))) {
            if (second) strcpy(second, b);
            return 1;
        }
    }
}

static void drain(int64_t w) { while (tn_os_watch_next(w, 200, 0) > 0) { } }

int main(int argc, char** argv) {
    int64_t root, w, r, start, i;
    char second[512];
    setvbuf(stdout, 0, _IONBF, 0);
    if (argc < 2) return 2;
    snprintf(base, sizeof base, "%s", argv[1]);
    mk("w");
    mk("w/sub");
    mk("outside");
    root = tn_os_open_host_dir(ADDR(base), strlen(base));
    printf("root_ok=%d\n", root >= 0);
    printf("watch_file=%lld\n", (long long)tn_os_watch_open(root, ADDR("nope"), 4, 1));
    w = tn_os_watch_open(root, ADDR("w"), 1, 1);
    printf("watch_ok=%d\n", w > 0);
    tn_os_close(root);

    touch("w/a.txt");
    printf("created=%d\n", expect(w, 1, "a.txt", 0));
    append("w/a.txt");
    printf("modified=%d\n", expect(w, 3, "a.txt", 0));
    mv("w/a.txt", "w/b.txt");
    printf("renamed=%d\n", expect(w, 4, "a.txt", second));
    printf("renamed_to=%s\n", second);
    rm("w/b.txt");
    printf("removed=%d\n", expect(w, 2, "b.txt", 0));
    touch("w/sub/deep.txt");
    printf("subtree=%d\n", expect(w, 1, "sub/deep.txt", 0));
    mk("w/fresh");
    touch("w/fresh/inner.txt");
    printf("fresh_dir=%d\n", expect(w, 1, "fresh/inner.txt", 0));
    drain(w);
    touch("outside/leak.txt");
    printf("leak=%lld\n", (long long)tn_os_watch_next(w, 300, 0));

    start = tn_clock_monotonic_ns();
    printf("timeout=%lld\n", (long long)tn_os_watch_next(w, 50, 0));
    printf("timeout_elapsed_ok=%d\n", (tn_clock_monotonic_ns() - start) / 1000000 >= 45);
    {
        int64_t token = tn_cancel_new(1);
        tn_cancel_signal(token);
        printf("cancelled=%lld\n", (long long)tn_os_watch_next(w, 5000, token));
        tn_cancel_release(token);
    }

    /* a flood: Overflow (5) is among the events once the queue fills */
    {
        char rel[64];
        int seen = 0;
        int64_t k;
        for (i = 0; i < 20000; i++) { snprintf(rel, sizeof rel, "w/f%lld", (long long)i); touch(rel); }
        while ((k = tn_os_watch_next(w, 500, 0)) > 0) if (k == 5) seen = 1;
        printf("overflow=%d\n", seen);
        for (i = 0; i < 20000; i++) { snprintf(rel, sizeof rel, "w/f%lld", (long long)i); rm(rel); }
        drain(w);
    }

    /* the watched directory goes away: Overflow, then the end */
    rm("w/sub/deep.txt");
    rm("w/fresh/inner.txt");
    rd("w/fresh");
    rd("w/sub");
    rd("w/link");
    rd("w");
    {
        int64_t k, last = 0;
        int saw_overflow = 0;
        while ((k = tn_os_watch_next(w, 3000, 0)) > 0) { last = k; if (k == 5) saw_overflow = 1; }
        (void)last;
        printf("gone_overflow=%d\n", saw_overflow);
        printf("gone=%lld\n", (long long)k);
        printf("gone_again=%lld\n", (long long)tn_os_watch_next(w, 100, 0));
    }
    r = tn_os_watch_close(w);
    printf("close=%lld\n", (long long)r);
    printf("done\n");
    return 0;
}
"##;

fn run(dir: &Path) -> Result<String, String> {
    let build_dir = repo_root().join("target").join("runtime_c_tests");
    std::fs::create_dir_all(&build_dir).map_err(|e| e.to_string())?;
    let source = format!(
        "#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n{}{}",
        runtime_c::GC_RUNTIME,
        DRIVER
    );
    let c_path = build_dir.join("os_watch.c");
    let exe = build_dir.join("os_watch.exe");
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
        .arg(dir)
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
fn a_watcher_reports_changes_overflow_and_the_end_of_its_directory() {
    if !clang_available() {
        eprintln!("skipped: clang is required");
        return;
    }
    let dir = repo_root()
        .join("target")
        .join("runtime_c_tests")
        .join("watch_tree");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("w")).unwrap();
    std::fs::create_dir_all(dir.join("outside")).unwrap();
    // A link inside the watched tree to a directory outside it.
    #[cfg(windows)]
    let linked = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(dir.join("w").join("link"))
        .arg(dir.join("outside"))
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    #[cfg(unix)]
    let linked =
        std::os::unix::fs::symlink(dir.join("outside"), dir.join("w").join("link")).is_ok();
    assert!(linked, "the link inside the watched tree");
    let out = run(&dir).expect("the driver builds and runs");
    assert!(out.contains("done"), "{out}");
    let eq = |key: &str, want: &str| assert_eq!(get(&out, key), want, "{key} in:\n{out}");
    eq("root_ok", "1");
    eq("watch_file", "-2");
    eq("watch_ok", "1");
    eq("created", "1");
    eq("modified", "1");
    eq("renamed", "1");
    eq("renamed_to", "b.txt");
    eq("removed", "1");
    eq("subtree", "1");
    eq("fresh_dir", "1");
    eq("leak", "-100");
    eq("timeout", "-100");
    eq("timeout_elapsed_ok", "1");
    eq("cancelled", "-101");
    eq("overflow", "1");
    eq("gone_overflow", "1");
    eq("gone", "-102");
    eq("gone_again", "-102");
    eq("close", "0");
}
