#include <stdio.h>
#include <openssl/evp.h>
#ifdef _WIN32
#include <io.h>
#include <fcntl.h>
#endif
int main(void) {
#ifdef _WIN32
    _setmode(_fileno(stdout), _O_BINARY);
    _setmode(_fileno(stdin), _O_BINARY);
#endif
    EVP_PKEY_CTX *kg = EVP_PKEY_CTX_new_from_name(NULL, "X25519MLKEM768", NULL);
    EVP_PKEY *key = NULL;
    if (!kg || EVP_PKEY_keygen_init(kg) != 1 || EVP_PKEY_generate(kg, &key) != 1) return 1;
    unsigned char *pub = NULL, response[1184], secret[64];
    size_t n = EVP_PKEY_get1_encoded_public_key(key, &pub), length = sizeof(secret);
    if (n != 1216 || fwrite(pub, 1, n, stdout) != n || fflush(stdout) ||
        fread(response, 1, sizeof(response), stdin) != sizeof(response)) return 2;
    EVP_PKEY_CTX *dec = EVP_PKEY_CTX_new_from_pkey(NULL, key, NULL);
    int ok = dec && EVP_PKEY_decapsulate_init(dec, NULL) == 1 &&
        EVP_PKEY_decapsulate(dec, secret, &length, response, 1120) == 1 &&
        length == 64 && CRYPTO_memcmp(secret, response + 1120, 64) == 0;
    OPENSSL_cleanse(response, sizeof(response));
    OPENSSL_cleanse(secret, sizeof(secret));
    OPENSSL_free(pub);
    EVP_PKEY_CTX_free(dec);
    EVP_PKEY_free(key);
    EVP_PKEY_CTX_free(kg);
    return ok ? 0 : 3;
}
