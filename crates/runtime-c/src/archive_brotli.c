/* Append to third_party/brotli/encoder.inc. Synchronous borrows only.
 * The working budget includes the bridge, both staging areas, live provider
 * allocations and their aligned size headers. The caller owns output bytes. */
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>

typedef struct {
    uint64_t available, remaining;
    BrotliEncoderState *enc;
    BrotliDecoderState *dec;
    int exhausted, ended, failure;
    uint8_t staging[4096 + 4128];
} tn_brotli_stream;

typedef union {
    size_t bytes;
    uint64_t alignment[2]; /* Preserve malloc alignment on x64. */
} tn_brotli_header;

static void *tn_brotli_alloc(void *opaque, size_t bytes) {
    tn_brotli_stream *s = opaque;
    if (bytes <= SIZE_MAX - sizeof(tn_brotli_header)) {
        bytes += sizeof(tn_brotli_header);
        if (bytes <= s->available) {
            tn_brotli_header *p = malloc(bytes);
            if (p) {
                p->bytes = bytes;
                s->available -= bytes;
                return p + 1;
            }
        }
    }
    s->exhausted = 1;
    return NULL;
}

static void tn_brotli_free(void *opaque, void *ptr) {
    if (!ptr) return;
    tn_brotli_header *p = (tn_brotli_header *)ptr - 1;
    ((tn_brotli_stream *)opaque)->available += p->bytes;
    free(p);
}

void tn_brotli_close(uintptr_t handle) {
    tn_brotli_stream *s = (tn_brotli_stream *)handle;
    if (!s) return;
    if (s->enc) BrotliEncoderDestroyInstance(s->enc);
    if (s->dec) BrotliDecoderDestroyInstance(s->dec);
    free(s);
}

uintptr_t tn_brotli_open(int encode, uint64_t output, uint64_t memory) {
    if (memory < sizeof(tn_brotli_stream)) return 0;
    tn_brotli_stream *s = calloc(1, sizeof(*s));
    if (!s) return 0;
    s->available = memory - sizeof(*s);
    s->remaining = output;
    if (encode) {
        s->enc = BrotliEncoderCreateInstance(tn_brotli_alloc, tn_brotli_free, s);
        if (!s->enc ||
            !BrotliEncoderSetParameter(s->enc, BROTLI_PARAM_QUALITY, 4) ||
            !BrotliEncoderSetParameter(s->enc, BROTLI_PARAM_LGWIN, 18)) goto fail;
    } else {
        s->dec = BrotliDecoderCreateInstance(tn_brotli_alloc, tn_brotli_free, s);
        if (!s->dec) goto fail;
    }
    return (uintptr_t)s;
fail:
    tn_brotli_close((uintptr_t)s);
    return 0;
}

uintptr_t tn_brotli_scratch(uintptr_t handle, int output) {
    tn_brotli_stream *s = (tn_brotli_stream *)handle;
    return s ? (uintptr_t)(s->staging + (output ? 4096 : 0)) : 0;
}

int32_t tn_brotli_step(uintptr_t handle, uintptr_t src, size_t n, uintptr_t dst,
                       uintptr_t consumed, uintptr_t produced) {
    tn_brotli_stream *s = (tn_brotli_stream *)handle;
    if (!consumed || !produced) return 2;
    *(size_t *)consumed = *(size_t *)produced = 0;
    if (!s || !dst || n > 4096 || (n && !src)) return 2;
    if (s->failure) return s->failure;
    if (s->ended) return n ? (s->failure = 2) : 1;

    /* At the exact limit, allow one private probe byte to distinguish
     * a valid end marker from more output. Never publish a failed step. */
    size_t room = s->remaining >= 4128 ? 4128 : (size_t)s->remaining + 1;
    size_t left = n, space = room;
    const uint8_t *input = n ? (const uint8_t *)src : s->staging;
    uint8_t *output = (uint8_t *)dst;
    if (s->enc) {
        BrotliEncoderOperation op = n ? BROTLI_OPERATION_PROCESS : BROTLI_OPERATION_FINISH;
        if (!BrotliEncoderCompressStream(s->enc, op, &left, &input, &space, &output, NULL))
            return s->failure = s->exhausted ? 6 : 2;
        s->ended = BrotliEncoderIsFinished(s->enc);
    } else {
        BrotliDecoderResult rc = BrotliDecoderDecompressStream(
            s->dec, &left, &input, &space, &output, NULL);
        if (rc == BROTLI_DECODER_RESULT_ERROR)
            return s->failure = s->exhausted ? 6 : 2;
        s->ended = rc == BROTLI_DECODER_RESULT_SUCCESS;
    }
    size_t count = room - space;
    if (count > s->remaining) return s->failure = 5;
    if (s->ended && left) return s->failure = 2;
    if (!s->ended && !count && left == n) return s->failure = n ? 2 : 3;
    s->remaining -= count;
    *(size_t *)consumed = n - left;
    *(size_t *)produced = count;
    /* Confirm EOF with the reader even when the decoder has already ended. */
    return s->ended && !n ? 1 : 0;
}
