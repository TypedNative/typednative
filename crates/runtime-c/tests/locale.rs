//! Simulate an unavailable ICU provider independently of the host installation.
use std::process::Command;
use test_support::scratch::Scratch;

#[test]
fn collation_checks_inputs_and_caches_missing_provider() {
    if !Command::new("clang")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let scratch = Scratch::new("locale_without_icu");
    let c_path = scratch.path().join("locale.c");
    let exe = scratch.path().join("locale.exe");
    let driver = r#"
#include <assert.h>
#include <stddef.h>
static unsigned attempts;
#if defined(_WIN32)
#include <windows.h>
static HMODULE WINAPI missing(LPCWSTR name, HANDLE file, DWORD flags) {
    (void)name; (void)file; (void)flags;
    ++attempts;
    return NULL;
}
#define LoadLibraryExW missing
#elif defined(__linux__) || defined(__APPLE__)
#include <dlfcn.h>
static void *missing(const char *name, int flags) {
    (void)name; (void)flags;
    ++attempts;
    return NULL;
}
#define dlopen missing
#endif
#include "locale_collation.c"

int main(void) {
    assert(tn_uxt_collate("en-US", "a", 1, "a", 1, -1) == 4);
    assert(tn_uxt_collate("pt-BR", "x", (size_t)INT32_MAX + 1, "", 0, 1) == 3);
    assert(tn_uxt_collate("pt-BR", NULL, 1, "b", 1, 1) == 4);
    uintptr_t cursor = 1;
    assert(tn_uxt_segments_open("pt-BR", "", (size_t)INT32_MAX + 1, 1, &cursor) == -3);
    assert(!cursor);
    assert(tn_uxt_segments_open("pt-BR", NULL, 1, 1, &cursor) == -4);
    assert(tn_uxt_segments_open("pt-BR", "", 0, 2, &cursor) == -4);
    assert(tn_uxt_segments_open("pt-BR", "", 0, 3, NULL) == -4);
    assert(!attempts);
    assert(tn_uxt_collate("fr-FR", "a", 1, "b", 1, 1) == 2);
#if defined(_WIN32) || defined(__linux__) || defined(__APPLE__)
    assert(attempts > 0);
#endif
    unsigned first = attempts;
    assert(tn_uxt_collate("es-ES", "a", 1, "b", 1, 2) == 2);
    assert(tn_uxt_segments_open("en-US", "", 0, 3, &cursor) == -2);
    assert(tn_uxt_segments_open("pt-BR", "abc", 3, 1, &cursor) == -2);
    assert(!cursor);
    tn_uxt_segments_close(cursor);
    assert(attempts == first);
    return 0;
}
"#;
    std::fs::write(&c_path, driver).unwrap();
    let mut clang = Command::new("clang");
    clang
        .args(["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror", "-I"])
        .arg(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"))
        .arg(&c_path)
        .arg("-o")
        .arg(&exe);
    if cfg!(target_os = "linux") {
        clang.args(["-ldl", "-pthread"]);
    }
    let build = clang.output().unwrap();
    assert!(
        build.status.success(),
        "clang failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&exe).output().unwrap();
    assert!(
        run.status.success(),
        "collation failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
}
