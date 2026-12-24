//! Exercise the real system remap helper, including native realloc failures.
use std::process::Command;
use test_support::scratch::Scratch;

const DRIVER: &str = r#"
#define CHECK(c) do { if (!(c)) { fprintf(stderr, "line %d: %s\n", __LINE__, #c); return 1; } } while (0)
static unsigned char byte_at(size_t i) { return (unsigned char)(i * 37 + 19); }
static void fill(unsigned char* p, size_t n) {
    for (size_t i = 0; i < n; ++i) p[i] = byte_at(i);
}
static int intact(const unsigned char* p, size_t n) {
    for (size_t i = 0; i < n; ++i) if (p[i] != byte_at(i)) return 0;
    return 1;
}
int main(void) {
    for (uint64_t a = 1; a <= 256; a *= 2) {
        uint64_t ac = tn_alloc_count(), fc = tn_free_count();
        unsigned char* p = tn_system_realloc(NULL, 0, 257, a);
        CHECK(p && (uintptr_t)p % a == 0);
        CHECK(tn_alloc_count() == ac + 1 && tn_free_count() == fc);
        fill(p, 257);
        const size_t sizes[] = {8193, 32767, 32768, 65537, 73, 0, 513};
        size_t old = 257;
        for (size_t s = 0; s < sizeof(sizes) / sizeof(sizes[0]); ++s) {
            size_t n = sizes[s], physical = n ? n : 1;
            size_t oldphysical = old ? old : 1;
            size_t calls = remap_calls;
            expected_base = ((void**)p)[-1];
            if (a <= sizeof(void*)) CHECK(p == (unsigned char*)expected_base + sizeof(void*));
            unsigned char* q = tn_system_realloc(p, old, n, a);
            CHECK(q && (uintptr_t)q % a == 0);
            CHECK(remap_calls == calls + (n >= 32768 && a <= sizeof(void*)));
            CHECK(intact(q, oldphysical < physical ? oldphysical : physical));
            CHECK(tn_alloc_count() == ac + s + 2 && tn_free_count() == fc + s + 1);
            fill(q, physical);
            p = q;
            old = n;
        }
        if (a <= sizeof(void*)) {
            uint64_t before_alloc = tn_alloc_count(), before_free = tn_free_count();
            size_t calls = remap_calls;
            expected_base = ((void**)p)[-1];
            fail_remap = 1;
            CHECK(tn_system_realloc(p, old, 65537, a) == NULL);
            CHECK(remap_calls == calls + 1);
            CHECK(intact(p, old));
            CHECK(tn_alloc_count() == before_alloc && tn_free_count() == before_free);
            fail_remap = 0;
        }
        size_t calls = remap_calls;
        uint64_t before_alloc = tn_alloc_count(), before_free = tn_free_count();
        CHECK(tn_system_realloc(p, old, UINT64_MAX, a) == NULL);
        CHECK(remap_calls == calls && intact(p, old));
        CHECK(tn_alloc_count() == before_alloc && tn_free_count() == before_free);
        tn_system_free(p, a);
        CHECK(tn_alloc_count() - ac == 8 && tn_free_count() - fc == 8);
        calls = remap_calls;
        p = tn_system_realloc(NULL, 0, 0, a);
        CHECK(p && (uintptr_t)p % a == 0);
        CHECK(remap_calls == calls);
        p[0] = byte_at(0);
        expected_base = ((void**)p)[-1];
        unsigned char* q = tn_system_realloc(p, 0, 0, a);
        CHECK(q && q[0] == byte_at(0));
        CHECK(remap_calls == calls);
        tn_system_free(q, a);
    }
#ifdef TN_NO_GC
    unsigned char* p = tn_system_alloc(41, 1);
    CHECK(p);
    fill(p, 41);
    expected_base = ((void**)p)[-1];
    size_t calls = remap_calls;
    unsigned char* q = tn_default_remap(p, 41, 65537, 1);
    CHECK(q && intact(q, 41) && remap_calls == calls + 1);
    tn_system_free(q, 1);
#endif
    CHECK(tn_alloc_count() == tn_free_count());
    printf("system remap passed: allocations=%llu frees=%llu native_calls=%zu\n",
           (unsigned long long)tn_alloc_count(), (unsigned long long)tn_free_count(), remap_calls);
    return 0;
}
"#;

#[test]
fn system_remap_native_and_overaligned() {
    assert!(
        Command::new("clang").arg("--version").output().is_ok(),
        "clang is required for system remap verification"
    );
    let scratch = Scratch::new("system-remap");
    for no_gc in [false, true] {
        for opt in ["-O0", "-O2"] {
            let name = format!("remap-{}-{opt}", if no_gc { "no-gc" } else { "gc" });
            let source = scratch.join(format!("{name}.c"));
            let exe = scratch.join(format!("{name}.exe"));
            let preamble = r#"
#include <stdlib.h>
#include <stdio.h>
#include <stddef.h>
static size_t remap_calls;
static int fail_remap;
static void* expected_base;
static void* observed_realloc(void* base, size_t total) {
    ++remap_calls;
    if (base != expected_base) { fputs("realloc received payload instead of malloc base\n", stderr); abort(); }
    if (fail_remap) return NULL;
    return realloc(base, total);
}
#define TN_SYSTEM_REALLOC observed_realloc
#define TN_ALLOC_COUNTERS 1
"#;
            std::fs::write(
                &source,
                format!("{preamble}\n{}\n{DRIVER}", runtime_c::GC_RUNTIME),
            )
            .expect("write C fixture");
            let mut cmd = Command::new("clang");
            cmd.arg(&source)
                .args([opt, "-std=c11", "-Wno-deprecated-declarations"]);
            if cfg!(target_os = "linux") {
                cmd.arg("-D_GNU_SOURCE");
            }
            if no_gc {
                cmd.arg("-DTN_NO_GC");
            }
            if cfg!(unix) {
                cmd.arg("-pthread").arg("-lm");
            }
            let build = cmd.arg("-o").arg(&exe).output().expect("run clang");
            assert!(
                build.status.success(),
                "{name}: {}",
                String::from_utf8_lossy(&build.stderr)
            );
            let run = Command::new(&exe).output().expect("run C fixture");
            assert!(
                run.status.success(),
                "{name}: {:?}: {}",
                run.status.code(),
                String::from_utf8_lossy(&run.stderr)
            );
            eprintln!("{name}: {}", String::from_utf8_lossy(&run.stdout).trim());
        }
    }
}
