/* Standalone C11 test. Compile with the pinned provider headers and libcrypto.
 * Test substitution is confined to this translation unit. */
/* The assertions also execute the calls under test in optimized builds. */
#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
#include "../src/crypto_sodium.h"
#ifdef TN_CRYPTO_LIFETIME
/* Link this translation unit in place of crypto.c with phase63_crypto.tn.
 * Only the single-threaded fixture uses these checks. Use real randomness. */
#include <stdlib.h>
#define tn_crypto_generate generate_impl
#define tn_crypto_release release_impl
#include "../src/crypto.c"
#undef tn_crypto_generate
#undef tn_crypto_release
#include "crypto_module.c"

static unsigned created, released, generation[TN_CRYPTO_SLOTS];

static void check_lifetime(void) {
    assert(created == 3 && released == created);
    assert(!tn_crypto_live_keys());
}

int32_t tn_crypto_generate(uintptr_t dest) {
    int32_t result = generate_impl(dest);
    if (result == 0) {
        uintptr_t slot = *(uintptr_t *)dest - 1;
        assert(slot < TN_CRYPTO_SLOTS && !generation[slot]);
        if (!created) assert(!atexit(check_lifetime));
        generation[slot] = ++created;
        if (created == 3) assert(slot == 0 && released == 2);
    }
    return result;
}

void tn_crypto_release(uintptr_t handle) {
    assert(handle && handle <= TN_CRYPTO_SLOTS && generation[handle - 1]);
    generation[handle - 1] = 0;
    release_impl(handle);
    ++released;
    assert(!atomic_load(&tn_crypto_keys[handle - 1]));
}
#else
#include <openssl/rand.h>
#include <openssl/evp.h>
#ifdef _WIN32
#include <windows.h>
#else
#include <pthread.h>
#endif
#include <string.h>

static int entropy_failure;
static unsigned clears;
static int test_random(unsigned char *dst, int n) {
    memset(dst, entropy_failure ? 0xa5 : 0, (size_t)n);
    return !entropy_failure;
}
static void tn_crypto_check_cleared(void *p, size_t n) {
    for (size_t i = 0; i < n; ++i) assert(((unsigned char *)p)[i] == 0);
    ++clears;
}
static int missing_cipher, fail_context;
static EVP_CIPHER *test_fetch(OSSL_LIB_CTX *ctx, const char *name, const char *props) {
    return missing_cipher ? NULL : EVP_CIPHER_fetch(ctx, name, props);
}
static EVP_CIPHER_CTX *test_context(void) {
    return fail_context ? NULL : EVP_CIPHER_CTX_new();
}
static int test_sodium_init(void) {
    return missing_cipher ? -1 : sodium_init();
}
#define sodium_init test_sodium_init
#define EVP_CIPHER_fetch test_fetch
#define EVP_CIPHER_CTX_new test_context
#define TN_CRYPTO_TEST
#define RAND_priv_bytes test_random
#include "../src/crypto.c"
#define PTR(x) ((uintptr_t)(x))

/* Only the reservation helper runs concurrently. The owner stays live
 * until every worker joins. Each worker writes its own result array. */
enum { WORKERS = 4, PER_WORKER = 1024 };
typedef struct {
    tn_crypto_key *key;
    unsigned values[PER_WORKER];
} reservations;

#ifdef _WIN32
static DWORD WINAPI reserve_many(void *arg) {
#else
static void *reserve_many(void *arg) {
#endif
    reservations *batch = arg;
    for (unsigned i = 0; i < PER_WORKER; ++i) {
        unsigned char iv[12];
        assert(tn_crypto_nonce(batch->key, iv));
        for (unsigned j = 0; j < 10; ++j) assert(iv[j] == 0);
        batch->values[i] = 256u * iv[10] + iv[11];
    }
    return 0;
}

static void concurrent_reservations(tn_crypto_key *k) {
    reservations batches[WORKERS];
    unsigned char seen[WORKERS * PER_WORKER] = {0};
    unsigned start = atomic_load(&k->next);
#ifdef _WIN32
    HANDLE threads[WORKERS];
#else
    pthread_t threads[WORKERS];
#endif
    for (unsigned i = 0; i < WORKERS; ++i) {
        batches[i].key = k;
#ifdef _WIN32
        threads[i] = CreateThread(NULL, 0, reserve_many, &batches[i], 0, NULL);
        assert(threads[i]);
#else
        assert(!pthread_create(&threads[i], NULL, reserve_many, &batches[i]));
#endif
    }
    for (unsigned i = 0; i < WORKERS; ++i) {
#ifdef _WIN32
        assert(WaitForSingleObject(threads[i], INFINITE) == WAIT_OBJECT_0);
        assert(CloseHandle(threads[i]));
#else
        assert(!pthread_join(threads[i], NULL));
#endif
        for (unsigned j = 0; j < PER_WORKER; ++j) {
            unsigned offset = batches[i].values[j] - start;
            assert(offset < sizeof(seen) && !seen[offset]);
            seen[offset] = 1;
        }
    }
    assert(atomic_load(&k->next) == start + sizeof(seen));
}

static void exact_limits(uintptr_t key) {
    static unsigned char input[TN_CRYPTO_LIMIT], output[TN_CRYPTO_LIMIT];
    static unsigned char wire[TN_CRYPTO_LIMIT + TN_CRYPTO_X_OVERHEAD];
    size_t wire_size = TN_CRYPTO_LIMIT + tn_crypto_overhead(key);
    input[0] = 7;
    input[sizeof(input) - 1] = 42;
    assert(!tn_crypto_message(key, 1, PTR(input), sizeof(input), PTR(input),
                              sizeof(input), PTR(wire), wire_size));
    assert(!tn_crypto_message(key, 0, PTR(wire), wire_size, PTR(input),
                              sizeof(input), PTR(output), sizeof(output)));
    assert(!memcmp(input, output, sizeof(input)));
}

/* Zero key and IV, plaintext abc, AAD suite || 04 05.
 * Suites 2-3: .NET AesGcm and ChaCha20Poly1305.
 * Suite 4: Python cryptography AESGCMSIV.encrypt (12-byte IV).
 * Suite 5: PyCryptodome ChaCha20_Poly1305.encrypt_and_digest (24-byte IV). */
static void aead_vectors(void) {
    static const unsigned char expected[4][19] = {
        {0x62,0xea,0xb9,0x4f,0x16,0xa7,0x55,0xe9,0xa7,0x50,0x24,0xc3,0x5e,0x99,0x29,0xb0,0xb6,0xbb,0x9a},
        {0xfe,0x65,0x84,0x01,0x8e,0xf4,0x27,0xdc,0x06,0x52,0x53,0x78,0x94,0xeb,0xb6,0xc7,0x2d,0x8d,0x46},
        {0x17,0xcf,0x54,0x7c,0x09,0x7b,0x31,0x4f,0x49,0xae,0x17,0x1d,0x5a,0x18,0x1e,0x94,0xa3,0xaf,0x7e},
        {0x19,0xfc,0xf5,0x1c,0xa4,0x32,0x8d,0x40,0xf4,0x4b,0xf2,0xf3,0x64,0xc2,0xcb,0x9e,0xec,0xa8,0x97}
    };
    uintptr_t key = 1;
    assert(tn_crypto_generate_with(PTR(&key), 0) == 7 && !key);
    assert(tn_crypto_generate_with(PTR(&key), 6) == 7 && !key);
    for (int suite = 2; suite <= 5; ++suite) {
        size_t header = suite == 5 ? 25 : 13;
        size_t overhead = header + 16, length = overhead + 3;
        unsigned char msg[44], aad[] = {4,5}, plain[3];
        missing_cipher = 1;
        assert(tn_crypto_generate_with(PTR(&key), suite) == 6 && !key);
        missing_cipher = 0;
        entropy_failure = 1;
        assert(tn_crypto_generate_with(PTR(&key), suite) == 3 && !key);
        entropy_failure = 0;
        assert(!tn_crypto_generate_with(PTR(&key), suite));
        assert(tn_crypto_overhead(key) == overhead);
        assert(!tn_crypto_message(key, 1, PTR("abc"), 3, PTR(aad), 2, PTR(msg), length));
        assert(msg[0] == suite && !memcmp(msg + header, expected[suite-2], 19));
        assert(!tn_crypto_message(key, 0, PTR(msg), length, PTR(aad), 2, PTR(plain), 3));
        assert(!memcmp(plain, "abc", 3));
        for (unsigned i = 0; i < length; ++i) {
            msg[i] ^= 1;
            memset(plain, 0xaa, sizeof plain);
            assert(tn_crypto_message(key, 0, PTR(msg), length, PTR(aad), 2, PTR(plain), 3) == (i ? 5 : 1));
            assert(!memcmp(plain, "\xaa\xaa\xaa", 3));
            msg[i] ^= 1;
        }
        assert(!tn_crypto_message(key, 1, 0, 0, 0, 0, PTR(msg), overhead));
        for (size_t i = 1; i + 1 < header; ++i) assert(msg[i] == 0);
        assert(msg[header - 1] == 1);
        assert(!tn_crypto_message(key, 0, PTR(msg), overhead, 0, 0, 0, 0));
        assert(tn_crypto_message(key, 0, PTR(msg), overhead, PTR(aad), 2, 0, 0) == 5);
        exact_limits(key);
        tn_crypto_release(key);
        assert(!tn_crypto_live_keys());
    }
}

int main(void) {
    uintptr_t key = 1;
    entropy_failure = 1;
    assert(tn_crypto_generate(PTR(&key)) == 3);
    assert(!key && !tn_crypto_live_keys() && clears == 1);
    missing_cipher = 1;
    assert(tn_crypto_generate(PTR(&key)) == 6);
    assert(!key && !tn_crypto_live_keys() && clears == 2);
    missing_cipher = 0;
    entropy_failure = 0;
    assert(tn_crypto_generate(PTR(&key)) == 0 && tn_crypto_live_keys() == 1);

    /* Independent Windows .NET AesGcm.Encrypt: zero key and IV, AAD 010405,
     * plaintext 616263. First byte is both the wire version and AAD prefix. */
    const unsigned char expected[] = {
        1,0,0,0,0,0,0,0,0,0,0,0,0,
        0xaf,0xc5,0x23,0x74,0xee,0xd3,0x37,0x2b,0xc6,0x4f,
        0xd1,0x54,0xaf,0xc8,0x99,0xb5,0xb5,0xa4,0x9b
    };
    unsigned char msg[32], aad[] = {4,5}, plain[3];
    assert(!tn_crypto_message(key, 1, PTR("abc"), 3, PTR(aad), 2, PTR(msg), 32));
    assert(!memcmp(msg, expected, sizeof(msg)));
    assert(!tn_crypto_message(key, 0, PTR(msg), 32, PTR(aad), 2, PTR(plain), 3));
    assert(!memcmp(plain, "abc", 3));
    memset(plain, 0xaa, 3);
    for (unsigned i = 0; i < sizeof(msg); ++i) {
        msg[i] ^= 1;
        unsigned before = clears;
        assert(tn_crypto_message(key, 0, PTR(msg), 32, PTR(aad), 2,
                                 PTR(plain), 3) == (i ? 5 : 1));
        assert(clears == before + (i != 0));
        assert(!memcmp(plain, "\xaa\xaa\xaa", 3));
        msg[i] ^= 1;
    }
    assert(tn_crypto_message(key, 0, PTR(msg), 28, 0, 0, 0, 0) == 1);
    assert(tn_crypto_message(key, 1, PTR(msg), 1048577, 0, 0, 0, 0) == 1);
    assert(tn_crypto_message(key, 1, 0, 0, PTR(aad), 1048577, PTR(msg), 29) == 1);
    tn_crypto_key *k = atomic_load(&tn_crypto_keys[key - 1]);
    int pid = k->pid;
    k->pid = -1;
    unsigned char untouched[32] = {0}, zero[32] = {0};
    assert(tn_crypto_message(key, 1, PTR("abc"), 3, PTR(aad), 2, PTR(untouched), 32) == 4);
    assert(tn_crypto_message(key, 0, PTR(msg), 32, PTR(aad), 2, PTR(untouched), 3) == 4);
    assert(!memcmp(untouched, zero, 32) && atomic_load(&k->next) == 1);
    k->pid = pid;
    assert(!tn_crypto_message(key, 0, PTR(msg), 32, PTR(aad), 2, PTR(plain), 3));
    assert(!memcmp(plain, "abc", 3));

    unsigned prior = clears;
    fail_context = 1;
    assert(tn_crypto_message(key, 1, PTR("abc"), 3, PTR(aad), 2, PTR(untouched), 32) == 6);
    assert(tn_crypto_message(key, 0, PTR(msg), 32, PTR(aad), 2, PTR(untouched), 3) == 6);
    assert(clears == prior + 2 && !memcmp(untouched, zero, 32));
    fail_context = 0;
    assert(!tn_crypto_message(key, 1, 0, 0, 0, 0, PTR(msg), 29));
    assert(msg[11] == 0 && msg[12] == 2);
    exact_limits(key);
    concurrent_reservations(k);
    atomic_store(&k->next, 65535);
    assert(!tn_crypto_message(key, 1, 0, 0, 0, 0, PTR(msg), 29));
    assert(msg[11] == 255 && msg[12] == 255);
    assert(!tn_crypto_message(key, 0, PTR(msg), 29, 0, 0, 0, 0));
    assert(tn_crypto_message(key, 1, 0, 0, 0, 0, PTR(msg), 29) == 4);
    assert(!tn_crypto_message(key, 0, PTR(msg), 29, 0, 0, 0, 0));
    assert(atomic_load(&k->next) == 65536);
    unsigned before = clears;
    tn_crypto_release(key);
    assert(!tn_crypto_live_keys() && clears == before + 1);
    uintptr_t slots[TN_CRYPTO_SLOTS];
    for (unsigned i = 0; i < TN_CRYPTO_SLOTS; ++i) {
        assert(!tn_crypto_generate(PTR(&slots[i])) && slots[i] == i + 1);
    }
    before = clears;
    assert(tn_crypto_generate(PTR(&key)) == 2 && !key && clears == before + 1);
    for (unsigned i = 0; i < TN_CRYPTO_SLOTS; ++i) {
        assert(atomic_load(&tn_crypto_keys[i])->next == 0);
        tn_crypto_release(slots[i]);
        assert(!atomic_load(&tn_crypto_keys[i]) && clears == before + 2 + i);
    }
    assert(!tn_crypto_live_keys() && clears == before + 1 + TN_CRYPTO_SLOTS);
    aead_vectors();
    return 0;
}
#endif
