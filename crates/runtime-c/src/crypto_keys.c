/* Appended to crypto.c. Each slot owns exactly one provider key. A public
 * slot never retains a private EVP_PKEY, even when derived from one. */
#include <openssl/x509.h>
#include <openssl/err.h>

static _Atomic(EVP_PKEY *) tn_keys_slots[TN_CRYPTO_SLOTS];

static const char *tn_keys_algorithm(int32_t alg) {
    return alg == 1 ? "ED25519" : alg == 2 ? "X25519" : NULL;
}

static EVP_PKEY *tn_keys_get(uintptr_t handle, int32_t alg, int private_key) {
    if (!handle || handle > TN_CRYPTO_SLOTS || !tn_keys_algorithm(alg)) return NULL;
    EVP_PKEY *key = atomic_load(&tn_keys_slots[handle-1]);
    if (!key || !EVP_PKEY_is_a(key, tn_keys_algorithm(alg))) return NULL;
    if (private_key) {
        size_t n = 0;
        if (EVP_PKEY_get_raw_private_key(key, NULL, &n) != 1 || n != 32) return NULL;
    }
    return key;
}

static int32_t tn_keys_store(EVP_PKEY *key, uintptr_t dest) {
    for (unsigned i = 0; i < TN_CRYPTO_SLOTS; ++i) {
        EVP_PKEY *empty = NULL;
        if (atomic_compare_exchange_strong(&tn_keys_slots[i], &empty, key)) {
            atomic_fetch_add(&tn_crypto_live, 1);
            *(uintptr_t *)dest = i + 1;
            return 0;
        }
    }
    EVP_PKEY_free(key);
    return 2;
}

void tn_crypto_keys_release(uintptr_t handle) {
    if (!handle || handle > TN_CRYPTO_SLOTS) return;
    EVP_PKEY *key = atomic_exchange(&tn_keys_slots[handle-1], NULL);
    if (key) {
        EVP_PKEY_free(key);
        atomic_fetch_sub(&tn_crypto_live, 1);
    }
}

int32_t tn_crypto_keys_generate(int32_t alg, uintptr_t dest) {
    if (!dest) return 1;
    *(uintptr_t *)dest = 0;
    const char *name = tn_keys_algorithm(alg);
    if (!name) return 1;
    EVP_PKEY *key = EVP_PKEY_Q_keygen(NULL, NULL, name);
    return key ? tn_keys_store(key, dest) : 6;
}

int32_t tn_crypto_keys_public(uintptr_t handle, int32_t alg, uintptr_t dest) {
    if (!dest) return 1;
    *(uintptr_t *)dest = 0;
    EVP_PKEY *key = tn_keys_get(handle, alg, 1);
    if (!key) return 1;
    unsigned char raw[32];
    size_t n = sizeof(raw);
    if (EVP_PKEY_get_raw_public_key(key, raw, &n) != 1 || n != sizeof(raw)) return 6;
    EVP_PKEY *pub = EVP_PKEY_new_raw_public_key_ex(NULL, tn_keys_algorithm(alg), NULL, raw, n);
    return pub ? tn_keys_store(pub, dest) : 6;
}

/* RFC 8410 subset: version-zero unencrypted PKCS#8 without attributes,
 * or SPKI. Re-encode with OpenSSL to reject BER, parameters, noncanonical
 * padding, wrong labels, extra objects and trailing bytes. PEM is exactly
 * one base64 line with LF or CRLF, including the final newline. */
static int tn_keys_encode(EVP_PKEY *key, int priv, int pem, unsigned char *out) {
    unsigned char der[48], *p = der;
    int n = 0;
    if (priv) {
        PKCS8_PRIV_KEY_INFO *info = EVP_PKEY2PKCS8(key);
        if (info) {
            if (i2d_PKCS8_PRIV_KEY_INFO(info, NULL) == 48 &&
                i2d_PKCS8_PRIV_KEY_INFO(info, &p) == 48) n = 48;
            PKCS8_PRIV_KEY_INFO_free(info);
        }
    } else if (i2d_PUBKEY(key, NULL) == 44 && i2d_PUBKEY(key, &p) == 44) {
        n = 44;
    }
    if (n && pem) {
        const char *begin = priv ? "-----BEGIN PRIVATE KEY-----\n" : "-----BEGIN PUBLIC KEY-----\n";
        const char *end = priv ? "\n-----END PRIVATE KEY-----\n" : "\n-----END PUBLIC KEY-----\n";
        size_t head = strlen(begin), tail = strlen(end);
        memcpy(out, begin, head);
        int len = EVP_EncodeBlock(out + head, der, n);
        if (len == (priv ? 64 : 60)) {
            memcpy(out + head + len, end, tail);
            n = (int)(head + len + tail);
        } else n = 0;
    } else if (n) memcpy(out, der, (size_t)n);
    OPENSSL_cleanse(der, sizeof(der));
    return n;
}

int32_t tn_crypto_keys_import(int32_t alg, int32_t priv, int32_t pem,
                              uintptr_t input, size_t n, uintptr_t dest) {
    if (!dest) return 1;
    *(uintptr_t *)dest = 0;
    if (!tn_keys_algorithm(alg) || (unsigned)priv > 1 || (unsigned)pem > 1 ||
        !input || !n || n > 128) return 1;
    unsigned char text[128], der[48], canonical[128];
    const unsigned char *src = (const unsigned char *)input;
    size_t len = 0, bytes = priv ? 48 : 44;
    int rc = 1;
    int marked = ERR_set_mark();
    EVP_PKEY *key = NULL;
    if (pem) {
        int crlf = n >= 2 && src[n-2] == '\r';
        for (size_t i = 0; i < n; ++i) {
            if (src[i] == '\r') {
                if (!crlf || i+1 == n || src[i+1] != '\n') goto done;
                ++i;
            } else if (crlf && src[i] == '\n') goto done;
            text[len++] = src[i];
        }
        if (len != (priv ? 119u : 113u)) goto done;
        if (EVP_DecodeBlock(der, text + (priv ? 28 : 27), priv ? 64 : 60)
            != (priv ? 48 : 45)) goto done;
        src = text;
    } else {
        if (n != bytes) goto done;
        memcpy(der, src, n);
        len = n;
    }
    /* Limit decoder dispatch to the requested RFC 8410 algorithm before
       asking OpenSSL to parse any attacker-supplied private key material. */
    const unsigned char *oid = der + (priv ? 7 : 4);
    if (oid[0] != 6 || oid[1] != 3 || oid[2] != 0x2b || oid[3] != 0x65 ||
        oid[4] != (alg == 1 ? 0x70 : 0x6e)) goto done;
    const unsigned char *p = der;
    if (priv) {
        PKCS8_PRIV_KEY_INFO *info = d2i_PKCS8_PRIV_KEY_INFO(NULL, &p, (long)bytes);
        if (!info) goto done;
        key = EVP_PKCS82PKEY(info);
        PKCS8_PRIV_KEY_INFO_free(info);
    } else key = d2i_PUBKEY(NULL, &p, (long)bytes);
    if (!key || p != der + bytes || !EVP_PKEY_is_a(key, tn_keys_algorithm(alg))) goto done;
    if (tn_keys_encode(key, priv, pem, canonical) != (int)len ||
        CRYPTO_memcmp(canonical, src, len)) goto done;
    rc = tn_keys_store(key, dest);
    key = NULL;
done:
    EVP_PKEY_free(key);
    OPENSSL_cleanse(der, sizeof(der));
    OPENSSL_cleanse(text, sizeof(text));
    OPENSSL_cleanse(canonical, sizeof(canonical));
    if (marked) ERR_pop_to_mark();
    else ERR_clear_error();
    return rc;
}

int32_t tn_crypto_keys_export(uintptr_t handle, int32_t alg, int32_t priv,
                              int32_t pem, int32_t authorized, uintptr_t output, size_t cap) {
    if ((unsigned)priv > 1 || (unsigned)pem > 1 || (priv && authorized != 1) ||
        !output || cap != (pem ? (priv ? 119u : 113u) : (priv ? 48u : 44u))) return 1;
    EVP_PKEY *key = tn_keys_get(handle, alg, priv);
    if (!key) return 1;
    unsigned char tmp[128];
    int n = tn_keys_encode(key, priv, pem, tmp);
    if (n == (int)cap) memcpy((void *)output, tmp, cap);
    OPENSSL_cleanse(tmp, sizeof(tmp));
    return n == (int)cap ? 0 : 6;
}

int32_t tn_crypto_keys_ed25519(uintptr_t handle, int32_t sign, uintptr_t message,
                               size_t n, uintptr_t signature, size_t size) {
    if ((unsigned)sign > 1 || (n && !message) || n > TN_CRYPTO_LIMIT ||
        !signature || size != 64) return 1;
    EVP_PKEY *key = tn_keys_get(handle, 1, sign);
    if (!key) return 1;
    const unsigned char *msg = n ? (const unsigned char *)message : (const unsigned char *)"";
    EVP_MD_CTX *ctx = EVP_MD_CTX_new();
    if (!ctx) return 2;
    int rc = 6;
    if (sign) {
        unsigned char tmp[64];
        if (EVP_DigestSignInit(ctx, NULL, NULL, NULL, key) == 1 &&
            EVP_DigestSign(ctx, tmp, &size, msg, n) == 1 && size == 64) {
            memcpy((void *)signature, tmp, size);
            rc = 0;
        }
    } else if (EVP_DigestVerifyInit(ctx, NULL, NULL, NULL, key) == 1) {
        int result = EVP_DigestVerify(ctx, (const unsigned char *)signature, size, msg, n);
        rc = result == 1 ? 0 : result == 0 ? 5 : 6;
    }
    EVP_MD_CTX_free(ctx);
    return rc;
}

int32_t tn_crypto_keys_x25519(uintptr_t handle, uintptr_t peer, uintptr_t output, size_t cap) {
    EVP_PKEY *key = tn_keys_get(handle, 2, 1);
    EVP_PKEY *pub = tn_keys_get(peer, 2, 0);
    if (!key || !pub || !output || cap != 32) return 1;
    EVP_PKEY_CTX *ctx = EVP_PKEY_CTX_new_from_pkey(NULL, key, NULL);
    if (!ctx) return 6;
    unsigned char secret[32], zero[32] = {0};
    int rc = 6;
    if (EVP_PKEY_derive_init(ctx) == 1) {
        rc = 1;
        if (EVP_PKEY_derive_set_peer(ctx, pub) == 1 &&
            EVP_PKEY_derive(ctx, secret, &cap) == 1 && cap == sizeof(secret) &&
            CRYPTO_memcmp(secret, zero, cap) != 0) {
            memcpy((void *)output, secret, cap);
            rc = 0;
        }
    }
    OPENSSL_cleanse(secret, sizeof(secret));
    EVP_PKEY_CTX_free(ctx);
    return rc;
}
