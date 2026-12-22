/* Phase 63 I9. Link with the separate sodium TU and pinned libcrypto.
 * Usage: bench_crypto SCALE. stdout: name,iterations,bytes_per_op,total_ns
 * Bytes count the input message, excluding AEAD framing, AAD and signatures.
 * Each timed batch uses the std.crypto native entry points, including their
 * allocations and cleanup. Key setup, warmup and comparisons are untimed. */
#if !defined(_WIN32) && !defined(_POSIX_C_SOURCE)
#define _POSIX_C_SOURCE 200809L
#endif
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#else
#include <time.h>
#endif
/* Portable BLAKE3 leaves its CPU feature probe unused. */
#ifdef __clang__
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused-function"
#endif
#include "../../crates/runtime-c/tests/crypto_module.c"
#ifdef __clang__
#pragma clang diagnostic pop
#endif

enum { BLOCK_BYTES = 16384, BATCH = 64, ED_BYTES = 64, ED_BATCH = 20 };
static unsigned char input[BATCH][BLOCK_BYTES];
static unsigned char wire[BATCH][BLOCK_BYTES + TN_CRYPTO_X_OVERHEAD];
static unsigned char recovered[BATCH][BLOCK_BYTES];
static const unsigned char aad[] = "TypeNative Phase 63";

static void bench_fail(const char *what, int line) {
    fprintf(stderr, "bench_crypto:%d: %s\n", line, what);
    exit(EXIT_FAILURE);
}

#define BENCH_CHECK(expr) do { if (!(expr)) bench_fail(#expr, __LINE__); } while (0)
#define BENCH_PTR(p) ((uintptr_t)(p))

#ifdef _WIN32
static uint64_t frequency;
static uint64_t ticks(void) {
    LARGE_INTEGER value;
    BENCH_CHECK(QueryPerformanceCounter(&value));
    return (uint64_t)value.QuadPart;
}
#else
static const uint64_t frequency = 1000000000;
static uint64_t ticks(void) {
    struct timespec now;
    BENCH_CHECK(clock_gettime(CLOCK_MONOTONIC, &now) == 0);
    return (uint64_t)now.tv_sec * frequency + (uint64_t)now.tv_nsec;
}
#endif

static void report(const char *name, uint64_t count, unsigned bytes, uint64_t elapsed) {
    /* Convert deltas, never absolute performance counter values. */
    uint64_t ns = (elapsed / frequency) * UINT64_C(1000000000)
                + (elapsed % frequency) * UINT64_C(1000000000) / frequency;
    BENCH_CHECK(ns > 0);
    BENCH_CHECK(printf("%s,%" PRIu64 ",%u,%" PRIu64 "\n", name, count, bytes, ns) > 0);
}

static void bench_aead(int suite, const char *seal_name, const char *open_name,
                       uint32_t scale) {
    uint64_t seal_ticks = 0, open_ticks = 0;
    for (uint32_t batch = 0; batch < scale; ++batch) {
        /* A fresh key per batch keeps every scale below the nonce ceiling. */
        uintptr_t key = 0;
        BENCH_CHECK(tn_crypto_generate_with(BENCH_PTR(&key), suite) == 0);
        size_t overhead = tn_crypto_overhead(key);
        BENCH_CHECK(overhead == (suite == 5 ? 41u : 29u));
        size_t length = BLOCK_BYTES + overhead;
        if (!batch) {
            BENCH_CHECK(tn_crypto_message(key, 1, BENCH_PTR(input[0]), BLOCK_BYTES,
                BENCH_PTR(aad), sizeof aad - 1, BENCH_PTR(wire[0]), length) == 0);
            BENCH_CHECK(tn_crypto_message(key, 0, BENCH_PTR(wire[0]), length,
                BENCH_PTR(aad), sizeof aad - 1, BENCH_PTR(recovered[0]), BLOCK_BYTES) == 0);
            BENCH_CHECK(!memcmp(input[0], recovered[0], BLOCK_BYTES));
            wire[0][length - 1] ^= 1;
            BENCH_CHECK(tn_crypto_message(key, 0, BENCH_PTR(wire[0]), length,
                BENCH_PTR(aad), sizeof aad - 1, BENCH_PTR(recovered[0]), BLOCK_BYTES) == 5);
        }
        uint64_t start = ticks();
        for (unsigned i = 0; i < BATCH; ++i) {
            BENCH_CHECK(tn_crypto_message(key, 1, BENCH_PTR(input[i]), BLOCK_BYTES,
                BENCH_PTR(aad), sizeof aad - 1, BENCH_PTR(wire[i]), length) == 0);
        }
        seal_ticks += ticks() - start;
        for (unsigned i = 0; i < BATCH; ++i) {
            BENCH_CHECK(wire[i][0] == suite);
            BENCH_CHECK(wire[i][overhead - 17] == i + (batch == 0));
        }
        memset(recovered, 0, sizeof recovered);
        start = ticks();
        for (unsigned i = 0; i < BATCH; ++i) {
            BENCH_CHECK(tn_crypto_message(key, 0, BENCH_PTR(wire[i]), length,
                BENCH_PTR(aad), sizeof aad - 1, BENCH_PTR(recovered[i]), BLOCK_BYTES) == 0);
        }
        open_ticks += ticks() - start;
        BENCH_CHECK(!memcmp(input, recovered, sizeof input));
        tn_crypto_release(key);
    }
    report(seal_name, (uint64_t)scale * BATCH, BLOCK_BYTES, seal_ticks);
    report(open_name, (uint64_t)scale * BATCH, BLOCK_BYTES, open_ticks);
}

static void digest_once(int id, size_t width, unsigned i, unsigned char *dest) {
    uintptr_t handle = 0;
    BENCH_CHECK(tn_hash_open(id, 0, 0, 0, width, BENCH_PTR(&handle)) == 0);
    int rc = tn_hash_update(handle, BENCH_PTR(input[i]), BLOCK_BYTES);
    if (!rc) rc = tn_hash_finish(handle, BENCH_PTR(dest), width);
    tn_hash_release(handle);
    BENCH_CHECK(rc == 0);
}

static void bench_digest(int id, const char *name, const char *algorithm,
                         size_t width, uint32_t scale) {
    unsigned char expected[BATCH][64], actual[BATCH][64];
    for (unsigned i = 0; i < BATCH; ++i) {
        size_t written = 0;
        BENCH_CHECK(EVP_Q_digest(NULL, algorithm, NULL, input[i], BLOCK_BYTES,
                                 expected[i], &written) == 1 && written == width);
    }
    digest_once(id, width, 0, actual[0]);
    uint64_t elapsed = 0;
    for (uint32_t batch = 0; batch < scale; ++batch) {
        memset(actual, 0, sizeof actual);
        uint64_t start = ticks();
        for (unsigned i = 0; i < BATCH; ++i)
            digest_once(id, width, i, actual[i]);
        elapsed += ticks() - start;
        for (unsigned i = 0; i < BATCH; ++i)
            BENCH_CHECK(!memcmp(actual[i], expected[i], width));
    }
    report(name, (uint64_t)scale * BATCH, BLOCK_BYTES, elapsed);
}

static void bench_ed25519(uint32_t scale) {
    uintptr_t priv = 0, pub = 0;
    unsigned char sig[ED_BATCH][64];
    BENCH_CHECK(tn_crypto_keys_generate(1, BENCH_PTR(&priv)) == 0);
    BENCH_CHECK(tn_crypto_keys_public(priv, 1, BENCH_PTR(&pub)) == 0);
    BENCH_CHECK(tn_crypto_keys_ed25519(priv, 1, BENCH_PTR(input[0]), ED_BYTES,
                                      BENCH_PTR(sig[0]), 64) == 0);
    BENCH_CHECK(tn_crypto_keys_ed25519(pub, 0, BENCH_PTR(input[0]), ED_BYTES,
                                      BENCH_PTR(sig[0]), 64) == 0);
    BENCH_CHECK(tn_crypto_keys_ed25519(pub, 0, BENCH_PTR(input[1]), ED_BYTES,
                                      BENCH_PTR(sig[0]), 64) == 5);
    uint64_t sign_ticks = 0, verify_ticks = 0;
    for (uint32_t batch = 0; batch < scale; ++batch) {
        memset(sig, 0, sizeof sig);
        uint64_t start = ticks();
        for (unsigned i = 0; i < ED_BATCH; ++i)
            BENCH_CHECK(tn_crypto_keys_ed25519(priv, 1, BENCH_PTR(input[i]), ED_BYTES,
                                              BENCH_PTR(sig[i]), 64) == 0);
        sign_ticks += ticks() - start;
        start = ticks();
        for (unsigned i = 0; i < ED_BATCH; ++i)
            BENCH_CHECK(tn_crypto_keys_ed25519(pub, 0, BENCH_PTR(input[i]), ED_BYTES,
                                              BENCH_PTR(sig[i]), 64) == 0);
        verify_ticks += ticks() - start;
    }
    tn_crypto_keys_release(pub);
    tn_crypto_keys_release(priv);
    report("ed25519_sign", (uint64_t)scale * ED_BATCH, ED_BYTES, sign_ticks);
    report("ed25519_verify", (uint64_t)scale * ED_BATCH, ED_BYTES, verify_ticks);
}

int main(int argc, char **argv) {
    uint32_t scale = 0;
    if (argc == 2) {
        for (const char *p = argv[1]; *p; ++p) {
            unsigned digit = (unsigned)(*p - '0');
            if (digit > 9 || scale > (UINT32_MAX - digit) / 10) {
                scale = 0;
                break;
            }
            scale = scale * 10 + digit;
        }
    }
    if (!scale) {
        fprintf(stderr, "usage: bench_crypto SCALE (positive uint32)\n");
        return 2;
    }
#ifdef _WIN32
    LARGE_INTEGER rate;
    BENCH_CHECK(QueryPerformanceFrequency(&rate) && rate.QuadPart > 0);
    frequency = (uint64_t)rate.QuadPart;
#endif
    for (unsigned i = 0; i < BATCH; ++i)
        for (unsigned j = 0; j < BLOCK_BYTES; ++j)
            input[i][j] = (unsigned char)(i + 31 * j + j / 257);
    memset(wire, 0, sizeof wire);
    bench_aead(1, "aes256gcm_encrypt", "aes256gcm_decrypt", scale);
    bench_aead(2, "aes128gcm_encrypt", "aes128gcm_decrypt", scale);
    bench_aead(3, "chacha20poly1305_encrypt", "chacha20poly1305_decrypt", scale);
    bench_aead(4, "aes256gcmsiv_encrypt", "aes256gcmsiv_decrypt", scale);
    bench_aead(5, "xchacha20poly1305_encrypt", "xchacha20poly1305_decrypt", scale);
    bench_digest(1, "sha256", "SHA256", 32, scale);
    bench_digest(2, "sha384", "SHA384", 48, scale);
    bench_digest(3, "sha512", "SHA512", 64, scale);
    bench_ed25519(scale);
    BENCH_CHECK(fflush(stdout) == 0);
    return 0;
}
