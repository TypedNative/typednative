#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <malloc.h>
#include <windows.h>

static size_t family, n, rounds, visits;
static int timed, mutate;
static void *input, *output;
static volatile uint64_t observer;
static LARGE_INTEGER frequency;

static size_t setting(const char *key, size_t fallback) {
    const char *s = getenv(key);
    return s ? (size_t)strtoull(s, NULL, 10) : fallback;
}
static void bad(size_t i) {
    fprintf(stderr, "field mismatch %llu\n", (unsigned long long)i);
    exit(75);
}
static double seed(size_t i) { return 0.25 + (double)(i % 97) * 0.125; }
static double tail(size_t i) { return -100.0 - (double)(i % 13); }
static uint64_t word(size_t i) { return (uint64_t)i * 17 + 23; }

size_t b_prepare(size_t which) {
    family = which; n = setting("B_N", 257); rounds = setting("B_ROUNDS", 3);
    timed = (int)setting("B_TIMING", 0); mutate = (int)setting("B_MUTATE", 0); visits = 0;
    if (family > 4 || n > 65537 || !rounds || rounds > 4096 || !QueryPerformanceFrequency(&frequency)) abort();
    size_t width = family == 1 || family == 2 ? 8 : 4;
    input = _aligned_malloc((n + 2) * width, 64);
    output = _aligned_malloc((n + 2) * width, 64);
    if (!input || !output) abort();
    for (size_t i = 0; i < n + 2; i++) {
        if (family == 2) { ((uint64_t *)input)[i] = word(i); ((uint64_t *)output)[i] = UINT64_C(0xdead0000) + i; }
        else if (family == 1) { ((double *)input)[i] = seed(i); ((double *)output)[i] = tail(i); }
        else { ((float *)input)[i] = (float)seed(i); ((float *)output)[i] = (float)tail(i); }
    }
    return n;
}
size_t b_rounds(void) { return rounds; }
size_t b_visits(void) { return visits; }
uintptr_t b_input(void) { return (uintptr_t)input; }
uintptr_t b_output(void) { return (uintptr_t)output; }
void b_barrier(void) { visits++; observer += visits; }
uint64_t b_now(void) {
    if (!timed) return 0;
    LARGE_INTEGER value;
    if (!QueryPerformanceCounter(&value)) abort();
    return (uint64_t)(value.QuadPart / frequency.QuadPart) * UINT64_C(1000000000)
        + (uint64_t)(value.QuadPart % frequency.QuadPart) * UINT64_C(1000000000) / (uint64_t)frequency.QuadPart;
}
size_t b_finish(void) {
    if (visits != rounds) { fputs("round mismatch\n", stderr); exit(76); }
    if (mutate) {
        if (n < 2) abort();
        if (family == 2) { ((uint64_t *)output)[0]++; ((uint64_t *)output)[1]--; }
        else if (family == 1) { ((double *)output)[0] += 1.0; ((double *)output)[1] -= 1.0; }
        else { ((float *)output)[0] += 1.0f; ((float *)output)[1] -= 1.0f; }
    }
    for (size_t i = 0; i < n + 2; i++) {
        if (family == 2) {
            uint64_t expected = UINT64_C(0xdead0000) + i;
            if (((uint64_t *)input)[i] != word(i)) bad(2 * i);
            if (i < n) {
                expected = word(i);
                for (unsigned j = 0; j < 8; j++) expected = (expected ^ (UINT64_C(257) + UINT64_C(131) * j)) >> 1;
            }
            if (((uint64_t *)output)[i] != expected) bad(2 * i + 1);
        } else if (family == 1) {
            double expected = tail(i);
            if (((double *)input)[i] != seed(i)) bad(2 * i);
            if (i < n) {
                expected = seed(i);
                for (unsigned j = 0; j < 16; j++) expected = expected * 0.5 + (double)(j + 1) * 0.125;
            }
            if (((double *)output)[i] != expected) bad(2 * i + 1);
        } else {
            float x = (float)seed(i), expected = (float)tail(i);
            if (((float *)input)[i] != x) bad(2 * i);
            if (i < n) {
                if (family == 3) {
                    float first = x * 0.5f + 0.125f;
                    float second = (x + 1.0f) * 0.5f + 0.125f;
                    expected = first + second;
                } else expected = x * 0.5f + 0.125f;
            }
            if (((float *)output)[i] != expected) bad(2 * i + 1);
        }
    }
    _aligned_free(input); _aligned_free(output);
    return 2 * (n + 2);
}
