/* Standalone harness only. Supply the slot constants and live counter
 * normally provided by crypto.c, and compile the real agreement adapter.
 * Never link this private registry into a TN executable. */
#include <stdint.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <openssl/evp.h>

enum { TN_CRYPTO_SLOTS = 4096, TN_CRYPTO_LIMIT = 1048576 };
static atomic_uint tn_crypto_live;
#include "../../crates/runtime-c/src/crypto_keys.c"
#include "inline.c"

#define CHECK(expr) do { if (!(expr)) { \
    fprintf(stderr, "inline test line %d: %s\n", __LINE__, #expr); exit(1); \
} } while (0)

typedef struct { uintptr_t key, pub; } inline_party;

static inline_party new_party(void) {
    inline_party p;
    CHECK(tn_crypto_keys_generate(2, (uintptr_t)&p.key) == 0);
    CHECK(tn_crypto_keys_public(p.key, 2, (uintptr_t)&p.pub) == 0);
    return p;
}

static void free_party(inline_party p) {
    tn_crypto_keys_release(p.pub);
    tn_crypto_keys_release(p.key);
}
