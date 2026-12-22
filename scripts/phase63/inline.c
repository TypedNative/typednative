/* I10 experiment. Link this object explicitly with a std.crypto program.
 * The shipping adapter owns the key slots and performs X25519. Borrow both
 * keys until it returns. No raw secret, pointer or export crosses into TN. */
#include <stdint.h>
#include <stddef.h>
#include <stdatomic.h>
#include <openssl/crypto.h>

extern int32_t tn_crypto_keys_x25519(uintptr_t, uintptr_t, uintptr_t, size_t);

enum { INLINE_BYTES = 32, INLINE_SLOTS = 64 };

typedef struct {
    unsigned char secret[INLINE_BYTES];
    uintptr_t token;
} inline_owner;

static inline_owner *owners[INLINE_SLOTS];
static uintptr_t serial;
static atomic_flag registry_lock = ATOMIC_FLAG_INIT;
static atomic_uint live, drops;

static void registry_enter(void) {
    while (atomic_flag_test_and_set_explicit(&registry_lock, memory_order_acquire)) {}
}

static void registry_leave(void) {
    atomic_flag_clear_explicit(&registry_lock, memory_order_release);
}

static void destroy_owner(inline_owner *owner) {
    OPENSSL_cleanse(owner, sizeof *owner);
#ifdef TN_INLINE_OBSERVE
    inline_check_wipe(owner, sizeof *owner);
#endif
    OPENSSL_free(owner);
}

/* Encode a unique generation and an index, never an address. Generation
 * exhaustion fails closed. The lock covers lookup through comparison and
 * detachment, never provider key agreement, allocation or deallocation. */
static inline_owner *lookup_owner(uintptr_t token) {
    inline_owner *p = owners[token % INLINE_SLOTS];
    return p && p->token == token ? p : NULL;
}

int32_t tn_inline_agree(uintptr_t key, uintptr_t peer, uintptr_t dest) {
    if (!dest) return 1;
    *(uintptr_t *)dest = 0;
    inline_owner *p = OPENSSL_zalloc(sizeof *p);
    if (!p) return 2;
    int32_t rc = tn_crypto_keys_x25519(key, peer, (uintptr_t)p->secret, sizeof p->secret);
    if (rc) {
        destroy_owner(p);
        return rc;
    }
    registry_enter();
    if (serial < UINTPTR_MAX / INLINE_SLOTS) {
        for (unsigned i = 0; i < INLINE_SLOTS; ++i) {
            if (owners[i]) continue;
            p->token = (++serial) * INLINE_SLOTS + i;
            owners[i] = p;
            atomic_fetch_add(&live, 1);
            *(uintptr_t *)dest = p->token;
            registry_leave();
            return 0;
        }
    }
    registry_leave();
    destroy_owner(p);
    return 2;
}

/* Invalid handles never compare equal, including two stale handles. */
int32_t tn_inline_equal(uintptr_t a, uintptr_t b) {
    registry_enter();
    inline_owner *x = lookup_owner(a), *y = lookup_owner(b);
    int equal = x && y && CRYPTO_memcmp(x->secret, y->secret, INLINE_BYTES) == 0;
    registry_leave();
    return equal;
}

void tn_inline_release(uintptr_t token) {
    registry_enter();
    inline_owner *p = lookup_owner(token);
    if (p) owners[token % INLINE_SLOTS] = NULL;
    registry_leave();
    if (p) {
        destroy_owner(p);
        atomic_fetch_sub(&live, 1);
        atomic_fetch_add(&drops, 1);
    }
}

/* Fixture diagnostics count published owners only. */
uint32_t tn_inline_live(void) { return atomic_load(&live); }
uint32_t tn_inline_drops(void) { return atomic_load(&drops); }
