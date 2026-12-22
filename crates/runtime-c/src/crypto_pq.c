/* Phase 63 I7. Appended after crypto_keys.c. Share its owning EVP_PKEY
 * slots and synchronous borrow contract. No seed or private export API. */
#include <openssl/core_names.h>
#include <openssl/params.h>

enum {
    TN_PQ_KEM = 1, TN_PQ_DSA = 2, TN_PQ_HYBRID = 3,
    TN_PQ_KEM_PUBLIC = 1184, TN_PQ_DSA_PUBLIC = 1952,
    TN_HYBRID_CT = 1120, TN_HYBRID_SECRET = 64,
    TN_PQ_CT = 1088, TN_PQ_SECRET = 32, TN_PQ_SIGNATURE = 3309
};

static const char *tn_pq_name(int32_t alg) {
    if (alg == TN_PQ_HYBRID) return "X25519MLKEM768";
    return alg == TN_PQ_KEM ? "ML-KEM-768" : alg == TN_PQ_DSA ? "ML-DSA-65" : NULL;
}

static size_t tn_pq_size(int32_t alg) {
    if (alg == TN_PQ_HYBRID) return 1216;
    return alg == TN_PQ_KEM ? TN_PQ_KEM_PUBLIC : alg == TN_PQ_DSA ? TN_PQ_DSA_PUBLIC : 0;
}

static EVP_PKEY *tn_pq_get(uintptr_t handle, int32_t alg) {
    if (!handle || handle > TN_CRYPTO_SLOTS || !tn_pq_name(alg)) return NULL;
    EVP_PKEY *key = atomic_load(&tn_keys_slots[handle - 1]);
    return key && EVP_PKEY_is_a(key, tn_pq_name(alg)) ? key : NULL;
}

int32_t tn_crypto_pq_generate(int32_t alg, uintptr_t dest) {
    if (!dest) return 1;
    *(uintptr_t *)dest = 0;
    if (!tn_pq_name(alg)) return 1;
    EVP_PKEY_CTX *ctx = EVP_PKEY_CTX_new_from_name(NULL, tn_pq_name(alg), NULL);
    if (!ctx) return 6;
    EVP_PKEY *key = NULL;
    int ok = EVP_PKEY_keygen_init(ctx) == 1 && EVP_PKEY_generate(ctx, &key) == 1;
    EVP_PKEY_CTX_free(ctx);
    if (!ok) {
        EVP_PKEY_free(key);
        return 6;
    }
    return tn_keys_store(key, dest);
}

int32_t tn_crypto_pq_import(int32_t alg, uintptr_t input, size_t n, uintptr_t dest) {
    if (!dest) return 1;
    *(uintptr_t *)dest = 0;
    if (!input || !n || n != tn_pq_size(alg)) return 1;
    EVP_PKEY_CTX *ctx = EVP_PKEY_CTX_new_from_name(NULL, tn_pq_name(alg), NULL);
    if (!ctx) return 6;
    EVP_PKEY *key = NULL;
    OSSL_PARAM params[] = {
        OSSL_PARAM_construct_octet_string(OSSL_PKEY_PARAM_PUB_KEY, (void *)input, n),
        OSSL_PARAM_construct_end()
    };
    int rc = 6;
    if (EVP_PKEY_fromdata_init(ctx) == 1) {
        rc = EVP_PKEY_fromdata(ctx, &key, EVP_PKEY_PUBLIC_KEY, params) == 1 ? 0 : 1;
    }
    EVP_PKEY_CTX_free(ctx);
    if (!rc) {
        ctx = EVP_PKEY_CTX_new_from_pkey(NULL, key, NULL);
        int valid = ctx ? EVP_PKEY_public_check(ctx) : -1;
        EVP_PKEY_CTX_free(ctx);
        rc = valid == 1 ? 0 : valid == 0 ? 1 : 6;
    }
    if (rc) {
        EVP_PKEY_free(key);
        return rc;
    }
    return tn_keys_store(key, dest);
}

int32_t tn_crypto_pq_export(uintptr_t handle, int32_t alg, uintptr_t output, size_t cap) {
    EVP_PKEY *key = tn_pq_get(handle, alg);
    if (!key || !output || cap != tn_pq_size(alg)) return 1;
    size_t n = 0;
    if (alg == TN_PQ_HYBRID) {
        unsigned char *encoded = NULL;
        n = EVP_PKEY_get1_encoded_public_key(key, &encoded);
        if (n == cap) memcpy((void *)output, encoded, n);
        OPENSSL_free(encoded);
        return n == cap ? 0 : 6;
    }
    return EVP_PKEY_get_octet_string_param(key, OSSL_PKEY_PARAM_PUB_KEY,
        (unsigned char *)output, cap, &n) == 1 && n == cap ? 0 : 6;
}

/* Re-import just the raw public bytes so dropping the private owner really
 * releases the private provider allocation even if the public key survives. */
int32_t tn_crypto_pq_public(uintptr_t handle, int32_t alg, uintptr_t dest) {
    if (!dest) return 1;
    *(uintptr_t *)dest = 0;
    unsigned char raw[TN_PQ_DSA_PUBLIC];
    size_t n = tn_pq_size(alg);
    int rc = tn_crypto_pq_export(handle, alg, (uintptr_t)raw, n);
    return rc ? rc : tn_crypto_pq_import(alg, (uintptr_t)raw, n, dest);
}

int32_t tn_crypto_pq_kem(uintptr_t handle, int32_t encap, uintptr_t ciphertext,
                          size_t n, uintptr_t secret, size_t cap) {
    EVP_PKEY *key = tn_pq_get(handle, TN_PQ_KEM);
    int hybrid = !key;
    if (hybrid) key = tn_pq_get(handle, TN_PQ_HYBRID);
    size_t ct_len = hybrid ? TN_HYBRID_CT : TN_PQ_CT;
    size_t secret_len = hybrid ? TN_HYBRID_SECRET : TN_PQ_SECRET;
    if (!key || (unsigned)encap > 1 || !ciphertext || n != ct_len ||
        !secret || cap != secret_len) return 1;
    EVP_PKEY_CTX *ctx = EVP_PKEY_CTX_new_from_pkey(NULL, key, NULL);
    if (!ctx) return 6;
    unsigned char tmp[TN_HYBRID_SECRET], ct[TN_HYBRID_CT];
    int ok;
    if (encap) {
        ok = EVP_PKEY_encapsulate_init(ctx, NULL) == 1 &&
             EVP_PKEY_encapsulate(ctx, ct, &n, tmp, &cap) == 1 && n == ct_len;
    } else {
        /* Preserve FIPS 203 implicit rejection. Do not expose a validity bit. */
        ok = EVP_PKEY_decapsulate_init(ctx, NULL) == 1 &&
             EVP_PKEY_decapsulate(ctx, tmp, &cap, (const unsigned char *)ciphertext, n) == 1;
    }
    ok = ok && cap == secret_len;
    if (ok) {
        if (encap) memcpy((void *)ciphertext, ct, n);
        memcpy((void *)secret, tmp, cap);
    }
    OPENSSL_cleanse(tmp, sizeof(tmp));
    EVP_PKEY_CTX_free(ctx);
    return ok ? 0 : 6;
}

/* Pure ML-DSA with provider-default randomized signing and standard message
 * encoding. The context is a separate octet string, never a message prefix. */
int32_t tn_crypto_pq_dsa(uintptr_t handle, int32_t signing, uintptr_t message, size_t n,
                          uintptr_t context, size_t extra, uintptr_t signature, size_t size) {
    EVP_PKEY *key = tn_pq_get(handle, TN_PQ_DSA);
    if (!key || (unsigned)signing > 1 || (n && !message) || n > TN_CRYPTO_LIMIT ||
        (extra && !context) || extra > 255 || !signature || size != TN_PQ_SIGNATURE) return 1;
    EVP_MD_CTX *ctx = EVP_MD_CTX_new();
    if (!ctx) return 2;
    unsigned char empty = 0;
    const unsigned char *msg = n ? (const unsigned char *)message : &empty;
    OSSL_PARAM params[] = {
        OSSL_PARAM_construct_octet_string(OSSL_SIGNATURE_PARAM_CONTEXT_STRING,
                                           extra ? (void *)context : &empty, extra),
        OSSL_PARAM_construct_end()
    };
    int rc = 6;
    if (signing) {
        unsigned char tmp[TN_PQ_SIGNATURE];
        if (EVP_DigestSignInit_ex(ctx, NULL, NULL, NULL, NULL, key, params) == 1 &&
            EVP_DigestSign(ctx, tmp, &size, msg, n) == 1 && size == sizeof(tmp)) {
            memcpy((void *)signature, tmp, size);
            rc = 0;
        }
    } else if (EVP_DigestVerifyInit_ex(ctx, NULL, NULL, NULL, NULL, key, params) == 1) {
        int result = EVP_DigestVerify(ctx, (const unsigned char *)signature, size, msg, n);
        rc = result == 1 ? 0 : result == 0 ? 5 : 6;
    }
    EVP_MD_CTX_free(ctx);
    return rc;
}
