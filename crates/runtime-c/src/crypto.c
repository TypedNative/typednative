/* Phase 63: synchronous borrows. Only the opaque key survives a call.
 * Wire: suite || IV[12 or 24] || ciphertext || tag[16]. AAD = suite || caller AAD.
 * Generated keys are process-local. No import, export, nonce override or
 * snapshot/restore support. The counter follows the payload across moves. */
#include <stdint.h>
#include <stdatomic.h>
#include <string.h>
#include <openssl/crypto.h>
#include <openssl/evp.h>
#include <openssl/rand.h>
#ifdef _WIN32
#include <process.h>
#define TN_CRYPTO_PID _getpid
#else
#include <unistd.h>
#define TN_CRYPTO_PID getpid
#endif

enum { TN_CRYPTO_LIMIT = 1048576, TN_CRYPTO_OVERHEAD = 29, TN_CRYPTO_X_OVERHEAD = 41 };
typedef struct {
    unsigned char secret[32];
    unsigned char suite;
    EVP_CIPHER *cipher;
    atomic_uint next;
    int pid;
} tn_crypto_key;

/* @trusted_access restricts construction and writes, but the field can
 * be read. Expose only a one-based slot, never a native address. The
 * owning Key cannot drop while a synchronous read borrow is outstanding.
 * Slots hold independent native allocations, never managed pointers. */
enum { TN_CRYPTO_SLOTS = 4096 };
static _Atomic(tn_crypto_key *) tn_crypto_keys[TN_CRYPTO_SLOTS];
static atomic_uint tn_crypto_live;

uint32_t tn_crypto_live_keys(void) {
    return atomic_load(&tn_crypto_live);
}

static void tn_crypto_clear(void *p, size_t n) {
    if (!p) return;
    OPENSSL_cleanse(p, n);
#ifdef TN_CRYPTO_TEST
    tn_crypto_check_cleared(p, n);
#endif
    OPENSSL_free(p);
}

static void tn_crypto_destroy(tn_crypto_key *k) {
    EVP_CIPHER_free(k->cipher);
    tn_crypto_clear(k, sizeof(*k));
}

int32_t tn_crypto_generate_with(uintptr_t dest, int32_t suite) {
    if (!dest) return 1;
    *(uintptr_t *)dest = 0;
    const char *name;
    int key_bytes = 32;
    switch (suite) {
    case 1: name = "AES-256-GCM"; break;
    case 2: name = "AES-128-GCM"; key_bytes = 16; break;
    case 3: name = "CHACHA20-POLY1305"; break;
    case 4: name = "AES-256-GCM-SIV"; break;
    case 5:
        if (sodium_init() < 0) return 6;
        name = NULL;
        break;
    default: return 7;
    }
    tn_crypto_key *k = OPENSSL_zalloc(sizeof(*k));
    if (!k) return 2;
    atomic_init(&k->next, 0);
    k->pid = TN_CRYPTO_PID();
    /* Resolve the required provider operation before publishing a key. */
    k->suite = (unsigned char)suite;
    if (name) {
        k->cipher = EVP_CIPHER_fetch(NULL, name, NULL);
        if (!k->cipher || EVP_CIPHER_get_key_length(k->cipher) != key_bytes ||
            EVP_CIPHER_get_iv_length(k->cipher) != 12) {
            tn_crypto_destroy(k);
            return 6;
        }
    }
    if (RAND_priv_bytes(k->secret, key_bytes) != 1) {
        tn_crypto_destroy(k);
        return 3;
    }
    for (unsigned i = 0; i < TN_CRYPTO_SLOTS; ++i) {
        tn_crypto_key *empty = NULL;
        if (atomic_compare_exchange_strong(&tn_crypto_keys[i], &empty, k)) {
            atomic_fetch_add(&tn_crypto_live, 1);
            *(uintptr_t *)dest = i + 1;
            return 0;
        }
    }
    tn_crypto_destroy(k);
    return 2;
}

int32_t tn_crypto_generate(uintptr_t dest) {
    return tn_crypto_generate_with(dest, 1);
}

void tn_crypto_release(uintptr_t handle) {
    if (!handle || handle > TN_CRYPTO_SLOTS) return;
    tn_crypto_key *k = atomic_exchange(&tn_crypto_keys[handle - 1], NULL);
    if (!k) return;
    tn_crypto_destroy(k);
    atomic_fetch_sub(&tn_crypto_live, 1);
}

int32_t tn_crypto_equal(uintptr_t a, uintptr_t b) {
    return a && b && CRYPTO_memcmp((const void *)a, (const void *)b, 32) == 0;
}

/* Query the key, never the unauthenticated input, for the allocation size. */
size_t tn_crypto_overhead(uintptr_t handle) {
    if (!handle || handle > TN_CRYPTO_SLOTS) return 0;
    tn_crypto_key *k = atomic_load(&tn_crypto_keys[handle - 1]);
    if (!k) return 0;
    return k->suite == 5 ? TN_CRYPTO_X_OVERHEAD : TN_CRYPTO_OVERHEAD;
}

/* Reserve before calling the provider. Failed attempts burn their nonce. Saturate
 * instead of wrapping, even if concurrent readers exhaust the key. */
static int tn_crypto_nonce(tn_crypto_key *k, unsigned char *iv) {
    unsigned i = atomic_load(&k->next);
    do {
        if (i >= 65536) return 0;
    } while (!atomic_compare_exchange_weak(&k->next, &i, i + 1));
    size_t prefix = k->suite == 5 ? 22 : 10;
    memset(iv, 0, prefix);
    iv[prefix] = (unsigned char)(i >> 8);
    iv[prefix + 1] = (unsigned char)i;
    return 1;
}

int32_t tn_crypto_message(uintptr_t handle, int32_t seal,
                          uintptr_t input, size_t size, uintptr_t aad, size_t extra,
                          uintptr_t output, size_t capacity) {
    if (!handle || handle > TN_CRYPTO_SLOTS) return 1;
    tn_crypto_key *k = atomic_load(&tn_crypto_keys[handle - 1]);
    const unsigned char *src = (const unsigned char *)input;
    unsigned char *dst = (unsigned char *)output;
    if (!k || (size && !src) || (extra && !aad) || extra > TN_CRYPTO_LIMIT ||
        (seal != 0 && seal != 1)) return 1;
    /* An inherited key is exhausted for both operations. */
    if (k->pid != TN_CRYPTO_PID()) return 4;
    size_t overhead = k->suite == 5 ? TN_CRYPTO_X_OVERHEAD : TN_CRYPTO_OVERHEAD;
    size_t header_len = overhead - 16;
    if (!seal && (size < overhead || src[0] != k->suite)) return 1;
    size_t n = seal ? size : size - overhead;
    if (n > TN_CRYPTO_LIMIT || capacity != (seal ? n + overhead : n)
        || (capacity && !dst)) return 1;

    unsigned char header[25] = {k->suite};
    if (seal) {
        if (!tn_crypto_nonce(k, header + 1)) return 4;
    } else {
        memcpy(header, src, header_len);
        src += header_len;
    }
    /* Detached sodium requires contiguous AAD. The existing input limits
     * bound both regions of this single private allocation. */
    size_t allocated = n + EVP_MAX_BLOCK_LENGTH + (k->suite == 5 ? 1 + extra : 0);
    unsigned char *tmp = OPENSSL_malloc(allocated);
    if (!tmp) return 2;
    EVP_CIPHER_CTX *ctx = NULL;
    int count = 0, tail = 0, rc = 6;
    unsigned char tag[16];
    if (k->suite == 5) {
        unsigned char *ad = tmp + n + EVP_MAX_BLOCK_LENGTH;
        ad[0] = k->suite;
        if (extra) memcpy(ad + 1, (const void *)aad, extra);
        if (seal) {
            unsigned long long tag_len = 0;
            if (crypto_aead_xchacha20poly1305_ietf_encrypt_detached(
                    tmp, tag, &tag_len, n ? src : header, n, ad, extra + 1,
                    NULL, header + 1, k->secret) != 0 || tag_len != sizeof tag)
                goto done;
        } else if (crypto_aead_xchacha20poly1305_ietf_decrypt_detached(
                       tmp, NULL, src, n, src + n, ad, extra + 1,
                       header + 1, k->secret) != 0) {
            rc = 5;
            goto done;
        }
        goto publish;
    }
    ctx = EVP_CIPHER_CTX_new();
    if (!ctx || EVP_CipherInit_ex(ctx, k->cipher, NULL, k->secret,
                                  header + 1, seal) != 1) goto done;
    /* GCM-SIV consumes the expected tag during the one-shot data update. */
    if (!seal && EVP_CIPHER_CTX_ctrl(ctx, EVP_CTRL_AEAD_SET_TAG, 16,
                                      (void *)(src + n)) != 1) goto done;
    if (EVP_CipherUpdate(ctx, NULL, &count, header, 1) != 1 ||
        (extra && EVP_CipherUpdate(ctx, NULL, &count, (const unsigned char *)aad,
                                  (int)extra) != 1)) goto done;
    count = 0;
    if (n && EVP_CipherUpdate(ctx, tmp, &count, src, (int)n) != 1) goto done;
    if (count < 0 || (size_t)count > n) goto done;
    if (EVP_CipherFinal_ex(ctx, tmp + count, &tail) != 1) {
        if (!seal) rc = 5;
        goto done;
    }
    if (tail < 0 || (size_t)tail != n - (size_t)count) goto done;
    if (seal && EVP_CIPHER_CTX_ctrl(ctx, EVP_CTRL_AEAD_GET_TAG, 16, tag) != 1)
        goto done;
publish:
    if (seal) {
        memcpy(dst, header, header_len);
        dst += header_len;
        memcpy(dst + n, tag, sizeof tag);
    }
    if (n) memcpy(dst, tmp, n);
    rc = 0;
done:
    EVP_CIPHER_CTX_free(ctx);
    tn_crypto_clear(tmp, allocated);
    return rc;
}
