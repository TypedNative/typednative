#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#ifdef _WIN32
#include <windows.h>
#else
#include <time.h>
#endif

static uint64_t setting(const char *key, uint64_t fallback) {
    const char *s = getenv(key);
    if (!s) return fallback;
    char *end;
    unsigned long long n = strtoull(s, &end, 10);
    if (!*s || *end || *s == '-') abort();
    return (uint64_t)n;
}
uint64_t la_n(void) {
    uint64_t n = setting("LA_N", 512);
    if (!n || n > 4096) abort();
    return n;
}
uint64_t la_rounds(void) {
    uint64_t n = setting("LA_ROUNDS", 128);
    if (!n || n > 65536) abort();
    return n;
}
uint64_t la_now(void) {
    if (!setting("LA_TIMING", 0)) return 0;
#ifdef _WIN32
    LARGE_INTEGER v, f;
    if (!QueryPerformanceCounter(&v) || !QueryPerformanceFrequency(&f)) abort();
    return (uint64_t)(v.QuadPart / f.QuadPart) * 1000000000ULL
        + (uint64_t)(v.QuadPart % f.QuadPart) * 1000000000ULL / f.QuadPart;
#else
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t)) abort();
    return (uint64_t)t.tv_sec * 1000000000ULL + (uint64_t)t.tv_nsec;
#endif
}
/* Outside every measured interval. malloc storage is stable, aligned for u64,
   and remains alive until the fixed capability and all arrays have dropped. */
uint64_t la_backing(void) {
    void *p = malloc(4096 * 32 + 64);
    if (!p) abort();
    return (uint64_t)(uintptr_t)p;
}
void la_release(uint64_t p) { free((void *)(uintptr_t)p); }

/* Separately compiled, no LTO. Reconstruct each field without reading any TN
   expected values. A swapped pair preserves the sum but must fail this oracle. */
uint64_t la_audit(uint64_t address, uint64_t n, uint64_t frame) {
    uint64_t *p = (uint64_t *)(uintptr_t)address;
    if (setting("LA_MUTATE", 0)) {
        uint64_t t = p[0]; p[0] = p[1]; p[1] = t;
    }
    uint64_t sum = 0;
    for (uint64_t i = 0; i < n; i++) {
        uint64_t base = frame * 17 + i * 13;
        for (uint64_t j = 0; j < 4; j++) {
            uint64_t expected = base + j * 101;
            if (p[4 * i + j] != expected) {
                fprintf(stderr, "field mismatch frame=%llu row=%llu field=%llu\n",
                    (unsigned long long)frame, (unsigned long long)i, (unsigned long long)j);
                exit(73);
            }
            sum += p[4 * i + j];
        }
    }
    return sum;
}
