
// libsodium secretstream. The caller supplies message boundaries and AAD.
// No length prefix, sequence field, or private framing is added here.
enum {
    TN_SS_HEADER = 24, TN_SS_OVERHEAD = 17, TN_SS_FINAL = 3,
    TN_SS_KEY = 1, TN_SS_PUSH = 2, TN_SS_PULL = 3,
    TN_SS_ACTIVE = 0, TN_SS_ENDED = 1, TN_SS_CLOSED = 2
};

typedef struct {
    int pid, kind, status;
    size_t bytes;
    unsigned char payload[];
} tn_ss_owner;

/* Only a slot number crosses the ABI. Keys are shared read borrows.
 * Each state operation requires a unique write borrow until it returns. */
static _Atomic(tn_ss_owner *) tn_ss_slots[TN_CRYPTO_SLOTS];

static tn_ss_owner *tn_ss_get(uintptr_t id, int kind) {
    if (!id || id > TN_CRYPTO_SLOTS) return NULL;
    tn_ss_owner *s = atomic_load(&tn_ss_slots[id - 1]);
    return s && s->kind == kind && s->pid == TN_CRYPTO_PID() ? s : NULL;
}

static void tn_ss_free(tn_ss_owner *s) {
    if (s) tn_crypto_clear(s, sizeof(*s) + s->bytes);
}

void tn_crypto_stream_release(uintptr_t id) {
    if (id && id <= TN_CRYPTO_SLOTS)
        tn_ss_free(atomic_exchange(&tn_ss_slots[id - 1], NULL));
}

/* Mode 1 creates a fresh key. Modes 2 and 3 initialize separate sodium
 * states. Neither state retains a reference to the originating key. */
int32_t tn_crypto_stream_open(int32_t kind, uintptr_t key, uintptr_t header,
                              size_t length, uintptr_t dest) {
    if (!dest) return 1;
    *(uintptr_t *)dest = 0;
    tn_ss_owner *k = NULL;
    if (kind != TN_SS_KEY) {
        if ((kind != TN_SS_PUSH && kind != TN_SS_PULL) ||
            !header || length != TN_SS_HEADER) return 7;
        k = tn_ss_get(key, TN_SS_KEY);
        if (!k) return 1;
    }
    if (sodium_init() < 0) return 6;
    size_t bytes = k ? crypto_secretstream_xchacha20poly1305_statebytes() : 32;
    if (!bytes || bytes > SIZE_MAX - sizeof(tn_ss_owner)) return 6;
    tn_ss_owner *s = OPENSSL_zalloc(sizeof(*s) + bytes);
    if (!s) return 2;
    s->bytes = bytes;
    s->pid = TN_CRYPTO_PID();
    s->kind = kind;
    unsigned char generated[TN_SS_HEADER];
    int rc;
    if (kind == TN_SS_KEY) {
        rc = RAND_priv_bytes(s->payload, 32) == 1 ? 0 : 3;
    } else if (kind == TN_SS_PUSH) {
        rc = crypto_secretstream_xchacha20poly1305_init_push(
            s->payload, generated, k->payload) == 0 ? 0 : 6;
    } else {
        rc = crypto_secretstream_xchacha20poly1305_init_pull(
            s->payload, (const unsigned char *)header, k->payload) == 0 ? 0 : 5;
    }
    if (rc) {
        tn_ss_free(s);
        return rc;
    }
    for (unsigned i = 0; i < TN_CRYPTO_SLOTS; ++i) {
        tn_ss_owner *empty = NULL;
        if (atomic_compare_exchange_strong(&tn_ss_slots[i], &empty, s)) {
            if (kind == TN_SS_PUSH) memcpy((void *)header, generated, sizeof generated);
            *(uintptr_t *)dest = i + 1;
            return 0;
        }
    }
    tn_ss_free(s);
    return 2;
}

static int32_t tn_ss_stop(tn_ss_owner *s, int status, int32_t rc) {
    OPENSSL_cleanse(s->payload, s->bytes);
    s->status = status;
    return rc;
}

int32_t tn_crypto_stream_push(uintptr_t id, uintptr_t input, size_t n,
                              uintptr_t aad, size_t extra, int32_t final,
                              uintptr_t output, size_t capacity) {
    tn_ss_owner *s = tn_ss_get(id, TN_SS_PUSH);
    if (!s || s->status != TN_SS_ACTIVE) return 1;
    if ((n && !input) || (extra && !aad) || !output ||
        n > TN_CRYPTO_LIMIT || extra > TN_CRYPTO_LIMIT ||
        capacity != n + TN_SS_OVERHEAD || (final != 0 && final != 1)) return 7;
    unsigned long long written = 0;
    int rc = crypto_secretstream_xchacha20poly1305_push(
        s->payload, (unsigned char *)output, &written,
        (const unsigned char *)input, n, (const unsigned char *)aad, extra,
        final ? TN_SS_FINAL : 0);
    if (rc || written != capacity) {
        OPENSSL_cleanse((void *)output, capacity);
        return tn_ss_stop(s, TN_SS_CLOSED, 6);
    }
    return final ? tn_ss_stop(s, TN_SS_CLOSED, 0) : 0;
}

int32_t tn_crypto_stream_pull(uintptr_t id, uintptr_t input, size_t n,
                              uintptr_t aad, size_t extra, uintptr_t output,
                              size_t capacity, uintptr_t final_out) {
    tn_ss_owner *s = tn_ss_get(id, TN_SS_PULL);
    if (!s || s->status == TN_SS_CLOSED) return 1;
    if (s->status == TN_SS_ENDED || n < TN_SS_OVERHEAD)
        return tn_ss_stop(s, TN_SS_CLOSED, 5);
    if (!input || (extra && !aad) || !final_out || (capacity && !output) ||
        n - TN_SS_OVERHEAD != capacity || capacity > TN_CRYPTO_LIMIT ||
        extra > TN_CRYPTO_LIMIT) return tn_ss_stop(s, TN_SS_CLOSED, 7);

    size_t allocated = capacity ? capacity : 1;
    unsigned char *tmp = OPENSSL_malloc(allocated);
    if (!tmp) return tn_ss_stop(s, TN_SS_CLOSED, 2);
    unsigned char tag = 0;
    unsigned long long written = 0;
    int rc = crypto_secretstream_xchacha20poly1305_pull(
        s->payload, tmp, &written, &tag, (const unsigned char *)input, n,
        (const unsigned char *)aad, extra);
    if (rc || written != capacity) {
        tn_crypto_clear(tmp, allocated);
        return tn_ss_stop(s, TN_SS_CLOSED, rc ? 5 : 6);
    }
    if (capacity) memcpy((void *)output, tmp, capacity);
    tn_crypto_clear(tmp, allocated);
    *(int32_t *)final_out = tag == TN_SS_FINAL;
    return tag == TN_SS_FINAL ? tn_ss_stop(s, TN_SS_ENDED, 0) : 0;
}

/* EOF is a separate caller event. Only a verified TAG_FINAL permits it. */
int32_t tn_crypto_stream_finish(uintptr_t id) {
    tn_ss_owner *s = tn_ss_get(id, TN_SS_PULL);
    if (!s || s->status == TN_SS_CLOSED) return 1;
    return tn_ss_stop(s, TN_SS_CLOSED, s->status == TN_SS_ENDED ? 0 : 5);
}
