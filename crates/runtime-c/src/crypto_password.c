/* Password record v1. The only accepted profiles are those emitted here.
 * Header: version, algorithm, Argon2 version, lanes, then big-endian u32
 * iterations and memory in KiB. Fixed 16-byte salt and 32-byte digest.
 * No attacker-selected sizes, KDF names, threads or cost parameters. */
#include <openssl/core_names.h>
#include <openssl/kdf.h>
#include <openssl/params.h>

enum { TN_PW_HEADER = 12, TN_PW_SALT = 16, TN_PW_DIGEST = 32,
       TN_PW_RECORD = TN_PW_HEADER + TN_PW_SALT + TN_PW_DIGEST,
       TN_PW_MAX = 1024 };

static const unsigned char tn_pw_argon[TN_PW_HEADER] =
    {1, 1, 19, 4, 0, 0, 0, 3, 0, 1, 0, 0};
static const unsigned char tn_pw_pbkdf[TN_PW_HEADER] =
    {1, 2, 0, 0, 0, 9, 39, 192, 0, 0, 0, 0};

static int tn_pw_derive(int argon, uintptr_t password, size_t n,
                        const unsigned char *salt, unsigned char *digest) {
    EVP_KDF *kdf = EVP_KDF_fetch(NULL, argon ? "ARGON2ID" : "PBKDF2", NULL);
    if (!kdf) return 6;
    EVP_KDF_CTX *ctx = EVP_KDF_CTX_new(kdf);
    EVP_KDF_free(kdf);
    if (!ctx) return 2;

    /* RFC 9106 second profile. Four lanes run serially without changing
     * OpenSSL's process-wide worker settings. PBKDF2 is compatibility only. */
    uint32_t iter = argon ? 3 : 600000, version = 19, lanes = 4, mem = 65536, threads = 1;
    char sha256[] = "SHA256";
    OSSL_PARAM params[8], *p = params;
    *p++ = OSSL_PARAM_construct_octet_string(OSSL_KDF_PARAM_PASSWORD, (void *)password, n);
    *p++ = OSSL_PARAM_construct_octet_string(OSSL_KDF_PARAM_SALT, (void *)salt, TN_PW_SALT);
    *p++ = OSSL_PARAM_construct_uint32(OSSL_KDF_PARAM_ITER, &iter);
    if (argon) {
        *p++ = OSSL_PARAM_construct_uint32(OSSL_KDF_PARAM_ARGON2_VERSION, &version);
        *p++ = OSSL_PARAM_construct_uint32(OSSL_KDF_PARAM_ARGON2_LANES, &lanes);
        *p++ = OSSL_PARAM_construct_uint32(OSSL_KDF_PARAM_ARGON2_MEMCOST, &mem);
        *p++ = OSSL_PARAM_construct_uint32(OSSL_KDF_PARAM_THREADS, &threads);
    } else {
        *p++ = OSSL_PARAM_construct_utf8_string(OSSL_KDF_PARAM_DIGEST, sha256, 0);
    }
    *p = OSSL_PARAM_construct_end();
    int ok = EVP_KDF_derive(ctx, digest, TN_PW_DIGEST, params);
    EVP_KDF_CTX_free(ctx);
    return ok == 1 ? 0 : 6;
}

int32_t tn_crypto_password_hash(int32_t algorithm, uintptr_t password, size_t n,
                                uintptr_t output, size_t capacity) {
    if (!password || !n || n > TN_PW_MAX || !output || capacity != TN_PW_RECORD ||
        (algorithm != 1 && algorithm != 2)) return 7;
    unsigned char record[TN_PW_RECORD];
    unsigned char *salt = record + TN_PW_HEADER;
    memcpy(record, algorithm == 1 ? tn_pw_argon : tn_pw_pbkdf, TN_PW_HEADER);
    int rc = 3;
    if (RAND_bytes(salt, TN_PW_SALT) == 1) {
        rc = tn_pw_derive(algorithm == 1, password, n, salt, salt + TN_PW_SALT);
        if (!rc) memcpy((void *)output, record, sizeof record);
    }
    OPENSSL_cleanse(record, sizeof record);
    return rc;
}

int32_t tn_crypto_password_verify(uintptr_t password, size_t n, uintptr_t input,
                                  size_t length, uintptr_t matched) {
    if (!matched) return 7;
    *(int32_t *)matched = 0;
    if (!password || !n || n > TN_PW_MAX || !input || length != TN_PW_RECORD) return 7;
    const unsigned char *record = (const unsigned char *)input;
    /* Only public header bytes are compared here, before provider allocation. */
    int argon = memcmp(record, tn_pw_argon, TN_PW_HEADER) == 0;
    if (!argon && memcmp(record, tn_pw_pbkdf, TN_PW_HEADER)) return 7;
    const unsigned char *salt = record + TN_PW_HEADER;
    unsigned char candidate[TN_PW_DIGEST];
    int rc = tn_pw_derive(argon, password, n, salt, candidate);
    if (!rc) {
        *(int32_t *)matched = CRYPTO_memcmp(candidate, salt + TN_PW_SALT,
                                            TN_PW_DIGEST) == 0;
    }
    OPENSSL_cleanse(candidate, sizeof candidate);
    return rc;
}
