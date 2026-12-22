/* Narrow ABI of the separately compiled libsodium provider. No state layout
 * is embedded here. Allocate the provider-reported size in aligned storage. */
#include <stddef.h>
int sodium_init(void);
int crypto_aead_xchacha20poly1305_ietf_encrypt_detached(
    unsigned char *, unsigned char *, unsigned long long *,
    const unsigned char *, unsigned long long, const unsigned char *,
    unsigned long long, const unsigned char *, const unsigned char *,
    const unsigned char *);
int crypto_aead_xchacha20poly1305_ietf_decrypt_detached(
    unsigned char *, unsigned char *, const unsigned char *,
    unsigned long long, const unsigned char *, const unsigned char *,
    unsigned long long, const unsigned char *, const unsigned char *);
size_t crypto_secretstream_xchacha20poly1305_statebytes(void);
int crypto_secretstream_xchacha20poly1305_init_push(
    void *, unsigned char *, const unsigned char *);
int crypto_secretstream_xchacha20poly1305_init_pull(
    void *, const unsigned char *, const unsigned char *);
int crypto_secretstream_xchacha20poly1305_push(
    void *, unsigned char *, unsigned long long *,
    const unsigned char *, unsigned long long, const unsigned char *,
    unsigned long long, unsigned char);
int crypto_secretstream_xchacha20poly1305_pull(
    void *, unsigned char *, unsigned long long *, unsigned char *,
    const unsigned char *, unsigned long long, const unsigned char *,
    unsigned long long);
