/* Keep the same order as CRYPTO_RUNTIME. The lifetime harness replaces
 * only the AEAD entry points in the first translation unit. */
#ifndef TN_CRYPTO_LIFETIME
#include "../src/crypto_sodium.h"
#include "../src/crypto.c"
#endif
#include "../src/crypto_hash.c"
#include "../src/crypto_kdf.c"
#include "../src/crypto_password.c"
#include "../src/crypto_keys.c"
#include "../../../third_party/blake3/blake3.inc"
#include "../src/crypto_blake3.c"
#include "../src/crypto_pq.c"
#include "../src/crypto_stream.c"

#ifndef TN_CRYPTO_LIFETIME
/* Clang test harness only. Fail even if the fixture's stdout looks correct
 * when any incremental digest, MAC or key owner leaked after main. */
#include <stdlib.h>
static void check_crypto_owners(void) {
    if (tn_crypto_live_keys()) abort();
    for (size_t i = 0; i < TN_CRYPTO_SLOTS; ++i) {
        if (atomic_load(&tn_blake3_slots[i]) || atomic_load(&tn_ss_slots[i]) ||
            atomic_load(&tn_hash_slots[i]) || atomic_load(&tn_keys_slots[i]) ||
            atomic_load(&tn_crypto_keys[i])) abort();
    }
}
__attribute__((constructor)) static void track_crypto_owners(void) {
    if (atexit(check_crypto_owners)) abort();
}
#endif
