use std::process::Command;
use test_support::scratch::Scratch;

#[test]
fn scratch_allocators_preserve_alignment_liveness_and_budgets() {
    let scratch = Scratch::new("local-allocators");
    let source = scratch.join("probe.c");
    std::fs::write(
        &source,
        format!("{HOOK}\n{}\n{PROBE}", runtime_c::GC_RUNTIME),
    )
    .unwrap();
    let mut failures = Vec::new();
    for no_gc in [false, true] {
        for opt in ["-O0", "-O2"] {
            let exe = scratch.join(format!("probe{opt}.exe"));
            let output = Command::new("clang")
                .args([
                    "-std=c11",
                    opt,
                    if no_gc { "-DTN_NO_GC" } else { "-UTN_NO_GC" },
                    "-DTN_ALLOC_COUNTERS",
                    "-Wno-deprecated-declarations",
                ])
                .args(if cfg!(target_os = "linux") {
                    &["-D_GNU_SOURCE"][..]
                } else {
                    &[]
                })
                .arg(&source)
                .args(test_support::runtime_link_args())
                .arg("-o")
                .arg(&exe)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let output = Command::new(&exe).output().unwrap();
            assert!(
                output.status.success(),
                "{:?}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(
                String::from_utf8(output.stdout)
                    .unwrap()
                    .replace("\r\n", "\n"),
                "scratch: alignment, bytes, OOM, reset, reuse, retention passed\n"
            );
            for mode in ["reuse", "oom", "drop-fixed", "drop-arena"] {
                let output = Command::new(&exe).arg(mode).output().unwrap();
                let stderr = String::from_utf8_lossy(&output.stderr).replace("\r\n", "\n");
                let passed = if mode.starts_with("drop-") {
                    let message = if mode == "drop-fixed" {
                        "fixed-buffer allocator dropped with live allocations"
                    } else {
                        "arena allocator dropped with live allocations"
                    };
                    !output.status.success() && stderr.contains(message)
                } else {
                    output.status.success()
                };
                eprintln!(
                    "no_gc={no_gc} {opt} {mode}: {:?} {stderr}",
                    output.status.code()
                );
                if !passed {
                    failures.push(format!("no_gc={no_gc} {opt} {mode}: {stderr}"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

const HOOK: &str = r#"
#include <stdint.h>
#include <stddef.h>
static size_t chunk_attempts;
static int fail_chunk;
void* tn_system_alloc(uint64_t, uint64_t);
static void* observed_chunk_alloc(uint64_t size, uint64_t align) {
    ++chunk_attempts;
    if (fail_chunk) return NULL;
    return tn_system_alloc(size, align);
}
#define TN_SCRATCH_ALLOC observed_chunk_alloc
"#;

const PROBE: &str = r#"
#include <assert.h>
static int reuse(void) {
    uintptr_t arena[5] = {0,0,128,0,0};
    void* first = tn_arena_allocate((uintptr_t)arena, 80, 1);
    void* second = tn_arena_allocate((uintptr_t)arena, 128, 1);
    assert(first && second && arena[4] == 256);
    memset(first, 17, 80); memset(second, 23, 128);
    size_t calls = chunk_attempts;
    uint64_t allocs = tn_alloc_count();
    void* third = tn_arena_allocate((uintptr_t)arena, 48, 1);
    assert(third == (unsigned char*)first + 80);
    assert(chunk_attempts == calls && tn_alloc_count() == allocs);
    assert(arena[4] == 256 && tn_arena_used((uintptr_t)arena) == 256 && arena[3] == 3);
    for (size_t i=0; i<80; ++i) assert(((unsigned char*)first)[i] == 17);
    for (size_t i=0; i<128; ++i) assert(((unsigned char*)second)[i] == 23);
    tn_arena_deallocate((uintptr_t)arena, first, 80, 1);
    tn_arena_deallocate((uintptr_t)arena, second, 128, 1);
    tn_arena_deallocate((uintptr_t)arena, third, 48, 1);
    assert(tn_arena_reset((uintptr_t)arena, 128));
    assert(arena[4] == 128 && tn_arena_used((uintptr_t)arena) == 0);
    assert(tn_free_count() == 1);
    assert(tn_arena_allocate((uintptr_t)arena, 128, 1) == first);
    tn_arena_deallocate((uintptr_t)arena, first, 128, 1);
    tn_arena_drop((uintptr_t)arena);
    assert(tn_alloc_count() == 2 && tn_free_count() == 2);
    return 0;
}
static int oom(void) {
    uintptr_t arena[5] = {0,0,128,0,0}, before[5];
    memcpy(before, arena, sizeof arena);
    fail_chunk = 1;
    assert(!tn_arena_allocate((uintptr_t)arena, 128, 1));
    assert(chunk_attempts == 1 && !memcmp(before, arena, sizeof arena));
    assert(tn_alloc_count() == 0 && tn_free_count() == 0);
    fail_chunk = 0;
    unsigned char* p = tn_arena_allocate((uintptr_t)arena, 128, 1);
    assert(p); memset(p, 47, 128);
    tn_scratch_chunk chunk_before = *(tn_scratch_chunk*)arena[0];
    memcpy(before, arena, sizeof arena);
    fail_chunk = 1;
    assert(!tn_arena_allocate((uintptr_t)arena, 129, 64));
    assert(chunk_attempts == 3 && !memcmp(before, arena, sizeof arena));
    tn_scratch_chunk* c = (tn_scratch_chunk*)arena[0];
    assert(c->next == chunk_before.next && c->used == chunk_before.used && c->capacity == chunk_before.capacity);
    assert(tn_alloc_count() == 1 && tn_free_count() == 0);
    for (size_t i=0; i<128; ++i) assert(p[i] == 47);
    assert(!tn_arena_allocate((uintptr_t)arena, SIZE_MAX, 256) && chunk_attempts == 3);
    assert(!tn_arena_allocate((uintptr_t)arena, 1, 3) && chunk_attempts == 3);
    assert(!memcmp(before, arena, sizeof arena));
    fail_chunk = 0;
    void* q = tn_arena_allocate((uintptr_t)arena, 129, 64);
    assert(q && (uintptr_t)q % 64 == 0 && chunk_attempts == 4);
    assert(arena[4] == 128 + 129 + 63 && arena[3] == 2);
    for (size_t i=0; i<128; ++i) assert(p[i] == 47);
    tn_arena_deallocate((uintptr_t)arena, p, 128, 1);
    tn_arena_deallocate((uintptr_t)arena, q, 129, 64);
    tn_arena_drop((uintptr_t)arena);
    assert(tn_alloc_count() == 2 && tn_free_count() == 2);
    return 0;
}
int main(int argc, char** argv) {
    if (argc > 1) {
        if (!strcmp(argv[1], "reuse")) return reuse();
        if (!strcmp(argv[1], "oom")) return oom();
        if (!strcmp(argv[1], "drop-fixed")) {
            unsigned char bytes[8];
            uintptr_t s[4] = {(uintptr_t)bytes,8,0,0};
            assert(tn_fixed_allocate((uintptr_t)s, 8, 1));
            tn_fixed_drop((uintptr_t)s);
            return 9;
        }
        uintptr_t s[5] = {0,0,128,0,0};
        assert(tn_arena_allocate((uintptr_t)s, 8, 1));
        tn_arena_drop((uintptr_t)s);
        return 9;
    }
    _Static_assert(sizeof(uintptr_t) == sizeof(void*), "native word");
    unsigned char bytes[8193];
    uintptr_t fixed[4] = {(uintptr_t)(bytes + 1), 8192, 0, 0};
    void* pointers[9];
    const size_t aligns[] = {1,2,4,8,16,32,64,128,256};
    for (size_t i=0; i<9; ++i) {
        size_t previous = fixed[2];
        pointers[i] = tn_fixed_allocate((uintptr_t)fixed, 37, aligns[i]);
        assert(pointers[i] && (uintptr_t)pointers[i] % aligns[i] == 0);
        size_t padding = (aligns[i] - ((fixed[0] + previous) % aligns[i])) % aligns[i];
        assert(fixed[2] == previous + padding + 37 && fixed[1] == 8192 && fixed[3] == i+1);
        memset(pointers[i], (int)i+1, 37);
    }
    uintptr_t used = fixed[2];
    assert(!tn_fixed_allocate((uintptr_t)fixed, SIZE_MAX, 8) && fixed[2] == used);
    assert(!tn_fixed_allocate((uintptr_t)fixed, 1, 3) && fixed[2] == used);
    assert(!tn_fixed_reset((uintptr_t)fixed) && fixed[2] == used);
    void* zero = tn_fixed_allocate((uintptr_t)fixed, 0, 256);
    assert(zero && (uintptr_t)zero % 256 == 0 && fixed[3] == 9);
    tn_fixed_deallocate((uintptr_t)fixed, zero, 0, 256);
    for (size_t i=0; i<9; ++i) {
        for (size_t j=0; j<37; ++j) assert(((unsigned char*)pointers[i])[j] == i+1);
        tn_fixed_deallocate((uintptr_t)fixed, pointers[i], 37, aligns[i]);
    }
    assert(tn_fixed_reset((uintptr_t)fixed) && fixed[2] == 0 && fixed[3] == 0);
    assert(tn_fixed_allocate((uintptr_t)fixed, 37, 1) == pointers[0]);
    tn_fixed_deallocate((uintptr_t)fixed, pointers[0], 37, 1);
    tn_fixed_drop((uintptr_t)fixed);
    assert(chunk_attempts == 0 && tn_alloc_count() == 0 && tn_free_count() == 0);

    uintptr_t arena[5] = {0,0,1024,0,0};
    size_t expected_reserved = 0, expected_used = 0;
    for (size_t i=0; i<9; ++i) {
        pointers[i] = tn_arena_allocate((uintptr_t)arena, 777, aligns[i]);
        assert(pointers[i] && (uintptr_t)pointers[i] % aligns[i] == 0);
        tn_scratch_chunk* c = (tn_scratch_chunk*)arena[1];
        size_t capacity = 777 + aligns[i] - 1;
        expected_reserved += capacity > 1024 ? capacity : 1024;
        size_t padding = (aligns[i] - ((uintptr_t)(c+1) % aligns[i])) % aligns[i];
        expected_used += padding + 777;
        assert(arena[4] == expected_reserved && tn_arena_used((uintptr_t)arena) == expected_used);
        assert(tn_alloc_count() == i+1 && tn_free_count() == 0);
        memset(pointers[i], (int)i+11, 777);
    }
    size_t reserved = arena[4];
    assert(reserved >= 9*777 && arena[3] == 9);
    assert(!tn_arena_reset((uintptr_t)arena, 0) && arena[4] == reserved);
    assert(!tn_arena_allocate((uintptr_t)arena, SIZE_MAX, 256) && arena[4] == reserved);
    for (size_t i=0; i<9; ++i) {
        for (size_t j=0; j<777; ++j) assert(((unsigned char*)pointers[i])[j] == i+11);
        tn_arena_deallocate((uintptr_t)arena, pointers[i], 777, aligns[i]);
    }
    assert(tn_arena_reset((uintptr_t)arena, SIZE_MAX));
    assert(arena[4] == reserved && tn_arena_used((uintptr_t)arena) == 0);
    for (size_t i=0; i<9; ++i) {
        void* p = tn_arena_allocate((uintptr_t)arena, 777, aligns[i]);
        assert(p == pointers[i]);
        tn_arena_deallocate((uintptr_t)arena, p, 777, aligns[i]);
    }
    assert(arena[4] == reserved);
    assert(tn_arena_reset((uintptr_t)arena, 2048) && arena[4] <= 2048);
    assert(arena[4] == 2048 && tn_free_count() == 7 && tn_alloc_count() == 9);
    assert(tn_arena_reset((uintptr_t)arena, 0) && arena[4] == 0 && arena[0] == 0);
    assert(tn_free_count() == 9 && tn_alloc_count() == 9);
    zero = tn_arena_allocate((uintptr_t)arena, 0, 64);
    assert(zero && arena[3] == 0 && arena[4] == 0);
    tn_arena_deallocate((uintptr_t)arena, zero, 0, 64);
    tn_arena_drop((uintptr_t)arena);
    assert(tn_free_count() == 9 && tn_alloc_count() == 9);
    puts("scratch: alignment, bytes, OOM, reset, reuse, retention passed");
    return 0;
}
"#;
