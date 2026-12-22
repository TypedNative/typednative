/* Native X25519 output-storage comparison. Each timed operation includes
 * allocation, agreement, fixed-length comparison, cleansing and free.
 * The baseline models the caller-owned 32-byte result with OPENSSL_zalloc.
 * It does not measure the TypedNative array allocator, GC or compiler moves.
 * Usage: inline_bench ITERATIONS. CSV: name,iterations,bytes_per_op,total_ns. */
#ifndef _WIN32
#define _POSIX_C_SOURCE 200809L
#include <time.h>
#else
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#endif
#include <inttypes.h>
#include "inline_native.h"

static uint64_t ticks(void) {
#ifdef _WIN32
    LARGE_INTEGER t;
    CHECK(QueryPerformanceCounter(&t));
    return (uint64_t)t.QuadPart;
#else
    struct timespec t;
    CHECK(clock_gettime(CLOCK_MONOTONIC, &t) == 0);
    return (uint64_t)t.tv_sec * UINT64_C(1000000000) + (uint64_t)t.tv_nsec;
#endif
}

static uint64_t nanos(uint64_t elapsed) {
#ifdef _WIN32
    LARGE_INTEGER hz;
    CHECK(QueryPerformanceFrequency(&hz) && hz.QuadPart > 0);
    uint64_t f = (uint64_t)hz.QuadPart;
    return elapsed / f * UINT64_C(1000000000) +
           elapsed % f * UINT64_C(1000000000) / f;
#else
    return elapsed;
#endif
}

static void buffer_op(inline_party a, inline_party b, const unsigned char *expected) {
    unsigned char *buf = OPENSSL_zalloc(INLINE_BYTES);
    CHECK(buf);
    int rc = tn_crypto_keys_x25519(a.key, b.pub, (uintptr_t)buf, INLINE_BYTES);
    int equal = !rc && CRYPTO_memcmp(buf, expected, INLINE_BYTES) == 0;
    OPENSSL_clear_free(buf, INLINE_BYTES);
    CHECK(equal);
}

static void owner_op(inline_party a, inline_party b, uintptr_t expected) {
    uintptr_t id = 0;
    CHECK(tn_inline_agree(a.key, b.pub, (uintptr_t)&id) == 0);
    int equal = tn_inline_equal(id, expected);
    tn_inline_release(id);
    CHECK(equal);
}

int main(int argc, char **argv) {
    CHECK(argc == 2);
    uint64_t n = 0;
    for (const char *p = argv[1]; *p; ++p) {
        CHECK(*p >= '0' && *p <= '9');
        n = n * 10 + (unsigned)(*p - '0');
        CHECK(n <= 10000000);
    }
    CHECK(n);
    inline_party a = new_party(), b = new_party();
    uintptr_t reference = 0;
    CHECK(tn_inline_agree(b.key, a.pub, (uintptr_t)&reference) == 0);
    /* The baseline borrows the same reference in C, without copying it. */
    const unsigned char *expected = lookup_owner(reference)->secret;
    buffer_op(a, b, expected);
    owner_op(a, b, reference);
    uint64_t elapsed[2] = {0, 0};
    unsigned first = 0;
    for (uint64_t left = n; left;) {
        unsigned batch = left > 32 ? 32 : (unsigned)left;
        for (unsigned pass = 0; pass < 2; ++pass) {
            unsigned mode = first ^ pass;
            uint64_t start = ticks();
            if (mode) {
                for (unsigned i = 0; i < batch; ++i) owner_op(a, b, reference);
            } else {
                for (unsigned i = 0; i < batch; ++i) buffer_op(a, b, expected);
            }
            elapsed[mode] += ticks() - start;
        }
        left -= batch;
        first ^= 1;
    }
    tn_inline_release(reference);
    free_party(a);
    free_party(b);
    CHECK(!tn_inline_live() && tn_inline_drops() == n + 2 && !atomic_load(&tn_crypto_live));
    printf("x25519_buffer,%" PRIu64 ",32,%" PRIu64 "\n", n, nanos(elapsed[0]));
    printf("x25519_inline,%" PRIu64 ",32,%" PRIu64 "\n", n, nanos(elapsed[1]));
    return fflush(stdout) ? 1 : 0;
}
