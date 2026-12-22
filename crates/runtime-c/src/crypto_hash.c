/* Appended to crypto.c. Only a slot number crosses the native boundary.
 * Operations borrow a unique owner. An EVP failure poisons the context. */
#include <openssl/core_names.h>
#include <openssl/params.h>

static const EVP_MD *tn_digest_md(int id) {
    switch (id) {
    case 1: return EVP_sha256();
    case 2: return EVP_sha384();
    case 3: return EVP_sha512();
    case 4: return EVP_sha3_224();
    case 5: return EVP_sha3_256();
    case 6: return EVP_sha3_384();
    case 7: return EVP_sha3_512();
    default: return NULL;
    }
}

typedef struct {
    EVP_MD_CTX *md;
    EVP_MAC_CTX *mac;
    size_t size;
    int xof, done;
} tn_hash_state;

static _Atomic(tn_hash_state *) tn_hash_slots[TN_CRYPTO_SLOTS];

static tn_hash_state *tn_hash_get(uintptr_t h) {
    if (!h || h > TN_CRYPTO_SLOTS) return NULL;
    return atomic_load(&tn_hash_slots[h - 1]);
}

static void tn_hash_destroy(tn_hash_state *s) {
    EVP_MD_CTX_free(s->md);
    EVP_MAC_CTX_free(s->mac);
    tn_crypto_clear(s, sizeof(*s));
}

void tn_hash_release(uintptr_t h) {
    if (!h || h > TN_CRYPTO_SLOTS) return;
    tn_hash_state *s = atomic_exchange(&tn_hash_slots[h - 1], NULL);
    if (s) tn_hash_destroy(s);
}

/* 8 and 9 select SHAKE only here. KDF and HMAC require fixed digests. */
int32_t tn_hash_open(int32_t id, int32_t keyed, uintptr_t key, size_t n,
                     size_t size, uintptr_t dest) {
    if (!dest) return 1;
    *(uintptr_t *)dest = 0;
    const EVP_MD *md = tn_digest_md(id);
    if (id == 8) md = EVP_shake128();
    if (id == 9) md = EVP_shake256();
    if (!md || (keyed != 0 && keyed != 1) || (n && !key) ||
        (!keyed && (key || n)) || (keyed && id > 7)) return 1;
    if (id <= 7) {
        int width = EVP_MD_get_size(md);
        if (width <= 0 || width > EVP_MAX_MD_SIZE) return 6;
        if (size != (size_t)width) return 1;
    } else if (size > TN_CRYPTO_LIMIT) {
        return 1;
    }
    tn_hash_state *s = OPENSSL_zalloc(sizeof(*s));
    if (!s) return 2;
    s->size = size;
    s->xof = id > 7;
    int rc = 6;
    if (keyed) {
        EVP_MAC *mac = EVP_MAC_fetch(NULL, "HMAC", NULL);
        if (!mac) goto fail;
        s->mac = EVP_MAC_CTX_new(mac);
        EVP_MAC_free(mac);
        if (!s->mac) { rc = 2; goto fail; }
        const char *name = EVP_MD_get0_name(md);
        if (!name) goto fail;
        OSSL_PARAM params[] = {
            OSSL_PARAM_construct_utf8_string(OSSL_MAC_PARAM_DIGEST, (char *)name, 0),
            OSSL_PARAM_construct_end()
        };
        /* A NULL key requests reuse. Supply an actual empty key instead. */
        const unsigned char empty = 0;
        if (EVP_MAC_init(s->mac, n ? (const unsigned char *)key : &empty, n, params) != 1 ||
            EVP_MAC_CTX_get_mac_size(s->mac) != size) goto fail;
    } else {
        s->md = EVP_MD_CTX_new();
        if (!s->md) { rc = 2; goto fail; }
        if (EVP_DigestInit_ex2(s->md, md, NULL) != 1) goto fail;
    }
    for (unsigned i = 0; i < TN_CRYPTO_SLOTS; ++i) {
        tn_hash_state *empty = NULL;
        if (atomic_compare_exchange_strong(&tn_hash_slots[i], &empty, s)) {
            *(uintptr_t *)dest = i + 1;
            return 0;
        }
    }
    rc = 2;
fail:
    tn_hash_destroy(s);
    return rc;
}

int32_t tn_hash_update(uintptr_t h, uintptr_t input, size_t n) {
    tn_hash_state *s = tn_hash_get(h);
    if (!s || s->done || (n && !input)) return 1;
    if (!n) return 0;
    const unsigned char *data = (const unsigned char *)input;
    int ok = s->mac ? EVP_MAC_update(s->mac, data, n) : EVP_DigestUpdate(s->md, data, n);
    if (ok == 1) return 0;
    s->done = 1;
    return 6;
}

int32_t tn_hash_finish(uintptr_t h, uintptr_t dest, size_t size) {
    tn_hash_state *s = tn_hash_get(h);
    if (!s || s->done || size != s->size || (size && !dest)) return 1;
    s->done = 1;
    unsigned char empty = 0;
    unsigned char *out = size ? (unsigned char *)dest : &empty;
    int ok;
    if (s->mac) {
        size_t n = 0;
        ok = EVP_MAC_final(s->mac, out, &n, size) == 1 && n == size;
    } else if (s->xof) {
        ok = EVP_DigestFinalXOF(s->md, out, size) == 1;
    } else {
        unsigned int n = 0;
        ok = EVP_DigestFinal_ex(s->md, out, &n) == 1 && n == size;
    }
    if (ok) return 0;
    OPENSSL_cleanse(out, size);
    return 6;
}

/* Full tags only. Keep the computed tag inside the provider bridge. */
int32_t tn_hash_verify(uintptr_t h, uintptr_t tag, size_t n) {
    tn_hash_state *s = tn_hash_get(h);
    if (!s || !s->mac || s->done || (n && !tag)) return 1;
    if (n != s->size) { s->done = 1; return 5; }
    unsigned char actual[EVP_MAX_MD_SIZE];
    int32_t rc = tn_hash_finish(h, (uintptr_t)actual, n);
    if (!rc && CRYPTO_memcmp(actual, (const void *)tag, n) != 0) rc = 5;
    OPENSSL_cleanse(actual, sizeof(actual));
    return rc;
}
