/* Raw block comparison, no frame checksums or TN allocation overhead.
 * Separate TUs, same optimization, preallocated output, default encoders.
 * Each timed block is consumed and checked outside the timing interval. */
#ifndef _WIN32
#define _POSIX_C_SOURCE 200809L
#endif
#include <stdint.h>
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#include <windows.h>
#else
#include <time.h>
#endif

size_t tn_lzav_bound(size_t);
int32_t tn_lzav_encode(uintptr_t, size_t, uintptr_t, size_t);
int32_t tn_lzav_decode(uintptr_t, size_t, uintptr_t, size_t);
int LZ4_compressBound(int);
int LZ4_compress_default(const char *, char *, int, int);
int LZ4_decompress_safe(const char *, char *, int, int);

enum { N = 256 * 1024 };
static unsigned char raw[N], decoded[N], block[2 * N];
static uint64_t frequency = 1000000000;
#define REQUIRE(x) do { if (!(x)) { fprintf(stderr, "bench_lzav:%d: %s\n", __LINE__, #x); exit(1); } } while (0)

static uint64_t tick(void) {
#ifdef _WIN32
    LARGE_INTEGER v;
    REQUIRE(QueryPerformanceCounter(&v));
    return (uint64_t)v.QuadPart;
#else
    struct timespec v;
    REQUIRE(clock_gettime(CLOCK_MONOTONIC, &v) == 0);
    return (uint64_t)v.tv_sec * frequency + (uint64_t)v.tv_nsec;
#endif
}

static void measure(int lz4, const char *dataset, int rounds, int sample) {
    size_t cap = lz4 ? (size_t)LZ4_compressBound(N) : tn_lzav_bound(N);
    REQUIRE(cap && cap <= sizeof block);
    uint64_t enc = 0, dec = 0;
    int packed = 0;
    for (int i = 0; i <= rounds; ++i) {
        uint64_t start = tick();
        int n = lz4 ? LZ4_compress_default((const char *)raw, (char *)block, N, (int)cap)
                    : tn_lzav_encode((uintptr_t)raw, N, (uintptr_t)block, cap);
        uint64_t end = tick();
        REQUIRE(n > 0 && (size_t)n <= cap);
        if (i) { REQUIRE(n == packed); enc += end - start; }
        packed = n;
        memset(decoded, 0, N);
        start = tick();
        int ok = lz4 ? LZ4_decompress_safe((const char *)block, (char *)decoded, n, N) == N
                     : tn_lzav_decode((uintptr_t)block, (size_t)n, (uintptr_t)decoded, N);
        end = tick();
        REQUIRE(ok && !memcmp(decoded, raw, N));
        if (i) dec += end - start;
    }
    REQUIRE(enc && dec);
    printf("%s,%s,%d,%d,%d,%d,%.0f,%.0f\n", dataset, lz4 ? "lz4" : "lzav",
           sample, rounds, N, packed, (double)enc * 1e9 / frequency, (double)dec * 1e9 / frequency);
}

int main(void) {
#ifdef _WIN32
    LARGE_INTEGER f;
    REQUIRE(QueryPerformanceFrequency(&f) && f.QuadPart > 0);
    frequency = (uint64_t)f.QuadPart;
    const int rounds = 32;
#else
    const int rounds = 4; /* Keep guest runs short. */
#endif
    const char *names[] = {"records", "random"};
    for (int dataset = 0; dataset < 2; ++dataset) {
        uint32_t x = 63;
        for (unsigned i = 0; i < N; ++i) {
            x ^= x << 13; x ^= x >> 17; x ^= x << 5;
            /* Repeated 64-byte records with 8 varying bytes, then noise. */
            raw[i] = dataset || i % 64 < 8 ? (unsigned char)x : (unsigned char)(i % 64);
        }
        for (int sample = 0; sample < 5; ++sample) {
            measure(sample & 1, names[dataset], rounds, sample);
            measure(1 - (sample & 1), names[dataset], rounds, sample);
        }
    }
    return fflush(stdout) == 0 ? 0 : 1;
}
