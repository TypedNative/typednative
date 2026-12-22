/* Appended immediately after third_party/blake3/blake3.inc. Only unkeyed
 * hashing is exposed. The TN owner serializes update, finish and release. */
typedef struct {
    blake3_hasher hasher;
    uint64_t total;
    int done;
} tn_blake3_state;

static _Atomic(tn_blake3_state *) tn_blake3_slots[TN_CRYPTO_SLOTS];

static tn_blake3_state *tn_blake3_get(uintptr_t h) {
    if (!h || h > TN_CRYPTO_SLOTS) return NULL;
    return atomic_load(&tn_blake3_slots[h - 1]);
}

int32_t tn_blake3_open(uintptr_t dest) {
    if (!dest) return 1;
    *(uintptr_t *)dest = 0;
    tn_blake3_state *s = OPENSSL_zalloc(sizeof(*s));
    if (!s) return 2;
    tn_vendor_blake3_hasher_init(&s->hasher);
    for (unsigned i = 0; i < TN_CRYPTO_SLOTS; ++i) {
        tn_blake3_state *empty = NULL;
        if (atomic_compare_exchange_strong(&tn_blake3_slots[i], &empty, s)) {
            *(uintptr_t *)dest = i + 1;
            return 0;
        }
    }
    tn_crypto_clear(s, sizeof(*s));
    return 2;
}

void tn_blake3_release(uintptr_t h) {
    if (!h || h > TN_CRYPTO_SLOTS) return;
    tn_blake3_state *s = atomic_exchange(&tn_blake3_slots[h - 1], NULL);
    if (s) tn_crypto_clear(s, sizeof(*s));
}

int32_t tn_blake3_update(uintptr_t h, uintptr_t input, size_t n) {
    tn_blake3_state *s = tn_blake3_get(h);
    if (!s || s->done || (n && !input) || n > UINT64_MAX - s->total) return 1;
    if (n) tn_vendor_blake3_hasher_update(&s->hasher, (const void *)input, n);
    s->total += n;
    return 0;
}

int32_t tn_blake3_finish(uintptr_t h, uintptr_t out, size_t n) {
    tn_blake3_state *s = tn_blake3_get(h);
    if (!s || s->done || (n && !out) || n > TN_CRYPTO_LIMIT) return 1;
    if (n) tn_vendor_blake3_hasher_finalize(&s->hasher, (uint8_t *)out, n);
    s->done = 1;
    return 0;
}
