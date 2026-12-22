
// Phase 63 explicit derivation. Requires tn_digest_md from crypto_hash.c.
#include <openssl/core_names.h>
#include <openssl/kdf.h>
#include <openssl/params.h>

/* A zero-length slice has address zero in TN. Pass an explicit empty
 * octet string so EVP distinguishes it from an omitted parameter. */
static OSSL_PARAM tn_kdf_bytes(const char *name, uintptr_t ptr, size_t n) {
    return OSSL_PARAM_construct_octet_string(name, n ? (void *)ptr : (void *)"", n);
}

static int32_t tn_kdf_run(const char *name, OSSL_PARAM *params,
                          uintptr_t output, size_t length) {
    EVP_KDF *kdf = EVP_KDF_fetch(NULL, name, NULL);
    if (!kdf) return 6;
    EVP_KDF_CTX *ctx = EVP_KDF_CTX_new(kdf);
    EVP_KDF_free(kdf);
    if (!ctx) return 2;
    int ok = EVP_KDF_derive(ctx, (unsigned char *)output, length, params);
    EVP_KDF_CTX_free(ctx);
    /* The TN result is private until success. Erase a partial provider write. */
    if (ok != 1) {
        OPENSSL_cleanse((void *)output, length);
        return 6;
    }
    return 0;
}

int32_t tn_crypto_hkdf(int32_t id, uintptr_t ikm, size_t ikm_len,
                       uintptr_t salt, size_t salt_len, uintptr_t info, size_t info_len,
                       uintptr_t output, size_t length) {
    if (!output || !length || (ikm_len && !ikm) || (salt_len && !salt) ||
        (info_len && !info) || ikm_len > TN_CRYPTO_LIMIT ||
        salt_len > TN_CRYPTO_LIMIT || info_len > 1024) return 7;
    const EVP_MD *md = tn_digest_md(id);
    if (!md) return 7;
    int size = EVP_MD_get_size(md);
    if (size <= 0) return 6;
    if (length > 255u * (size_t)size) return 7;
    int mode = EVP_KDF_HKDF_MODE_EXTRACT_AND_EXPAND;
    OSSL_PARAM params[] = {
        OSSL_PARAM_construct_utf8_string(OSSL_KDF_PARAM_DIGEST, (char *)EVP_MD_get0_name(md), 0),
        OSSL_PARAM_construct_int(OSSL_KDF_PARAM_MODE, &mode),
        tn_kdf_bytes(OSSL_KDF_PARAM_KEY, ikm, ikm_len),
        tn_kdf_bytes(OSSL_KDF_PARAM_SALT, salt, salt_len),
        tn_kdf_bytes(OSSL_KDF_PARAM_INFO, info, info_len),
        OSSL_PARAM_construct_end()
    };
    return tn_kdf_run("HKDF", params, output, length);
}

int32_t tn_crypto_pbkdf2(int32_t id, uintptr_t password, size_t password_len,
                         uintptr_t salt, size_t salt_len, uint32_t iterations,
                         uintptr_t output, size_t length) {
    if (!output || !length || length > 1024 || !iterations ||
        (password_len && !password) || (salt_len && !salt) ||
        password_len > TN_CRYPTO_LIMIT || salt_len > TN_CRYPTO_LIMIT) return 7;
    const EVP_MD *md = tn_digest_md(id);
    if (!md) return 7;
    int size = EVP_MD_get_size(md);
    if (size <= 0) return 6;
    /* Bound total PRF calls, including multi-block results, without overflow. */
    size_t blocks = 1 + (length - 1) / (size_t)size;
    if (iterations > 10000000u / blocks) return 7;
    OSSL_PARAM params[] = {
        OSSL_PARAM_construct_utf8_string(OSSL_KDF_PARAM_DIGEST, (char *)EVP_MD_get0_name(md), 0),
        tn_kdf_bytes(OSSL_KDF_PARAM_PASSWORD, password, password_len),
        tn_kdf_bytes(OSSL_KDF_PARAM_SALT, salt, salt_len),
        OSSL_PARAM_construct_uint32(OSSL_KDF_PARAM_ITER, &iterations),
        OSSL_PARAM_construct_end()
    };
    return tn_kdf_run("PBKDF2", params, output, length);
}
