/* Compiled separately with one vendored frame library per translation unit.
 * The caller supplies the absolute output and working budgets. A synchronous
 * call borrows at most 4096 input bytes and owns both staging buffers. */
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#ifdef TN_FRAME_ZSTD
#define FRAME_FN(name) tn_zstd_ ## name
#else
#define FRAME_FN(name) tn_lz4_ ## name
#endif

typedef struct {
    uint64_t available, remaining;
    void *ctx;
    int encode, ended, started, exhausted;
    unsigned magic_bytes;
    unsigned char staging[4096 + 4128];
} tn_frame;

typedef union {
    size_t size;
    max_align_t alignment;
} tn_frame_header;

static void *tn_frame_alloc(void *opaque, size_t size) {
    tn_frame *s = opaque;
    if (size > SIZE_MAX - sizeof(tn_frame_header) ||
        size + sizeof(tn_frame_header) > s->available) {
        s->exhausted = 1;
        return NULL;
    }
    size += sizeof(tn_frame_header);
    tn_frame_header *h = malloc(size);
    if (!h) { s->exhausted = 1; return NULL; }
    h->size = size;
    s->available -= size;
    return h + 1;
}

static void tn_frame_free(void *opaque, void *ptr) {
    if (!ptr) return;
    tn_frame_header *h = (tn_frame_header *)ptr - 1;
    ((tn_frame *)opaque)->available += h->size;
    free(h);
}

void FRAME_FN(close)(uintptr_t handle) {
    tn_frame *s = (tn_frame *)handle;
    if (!s) return;
    if (s->ctx) {
#ifdef TN_FRAME_ZSTD
        if (s->encode) ZSTD_freeCCtx(s->ctx);
        else ZSTD_freeDCtx(s->ctx);
#else
        if (s->encode) LZ4F_freeCompressionContext(s->ctx);
        else LZ4F_freeDecompressionContext(s->ctx);
#endif
    }
    free(s);
}

uintptr_t FRAME_FN(open)(int encode, uint64_t output, uint64_t memory) {
    if (memory < sizeof(tn_frame)) return 0;
    tn_frame *s = calloc(1, sizeof *s);
    if (!s) return 0;
    s->remaining = output;
    s->available = memory - sizeof *s;
    s->encode = encode;
#ifdef TN_FRAME_ZSTD
    ZSTD_customMem a = {tn_frame_alloc, tn_frame_free, s};
    if (encode) {
        s->ctx = ZSTD_createCCtx_advanced(a);
        if (s->ctx && (ZSTD_isError(ZSTD_CCtx_setParameter(s->ctx, ZSTD_c_checksumFlag, 1)) ||
                       ZSTD_isError(ZSTD_CCtx_setParameter(s->ctx, ZSTD_c_windowLog, 20)))) {
            FRAME_FN(close)((uintptr_t)s);
            return 0;
        }
    } else {
        s->ctx = ZSTD_createDCtx_advanced(a);
    }
#else
    LZ4F_CustomMem a = {tn_frame_alloc, NULL, tn_frame_free, s};
    if (encode) s->ctx = LZ4F_createCompressionContext_advanced(a, LZ4F_VERSION);
    else s->ctx = LZ4F_createDecompressionContext_advanced(a, LZ4F_VERSION);
#endif
    if (!s->ctx) { free(s); return 0; }
    return (uintptr_t)s;
}

uintptr_t FRAME_FN(scratch)(uintptr_t handle, int output) {
    return (uintptr_t)(((tn_frame *)handle)->staging + (output ? 4096 : 0));
}

int32_t FRAME_FN(step)(uintptr_t handle, uintptr_t src, size_t n, uintptr_t dst,
                       uintptr_t consumed, uintptr_t produced) {
    tn_frame *s = (tn_frame *)handle;
    const unsigned char *input = n ? (const unsigned char *)src : s->staging;
    unsigned char *out = (unsigned char *)dst;
    size_t count = 0, used = 0;
    *(size_t *)consumed = *(size_t *)produced = 0;
    if (n > 4096 || (n && !src)) return 2;
    if (s->ended) return n ? 2 : 1;
    size_t room = s->encode || s->remaining >= 4128 ? 4128 : (size_t)s->remaining + 1;
    /* Do not accept a skippable frame in place of the requested format. */
    if (!s->encode && s->magic_bytes < 4) {
#ifdef TN_FRAME_ZSTD
        static const unsigned char magic[] = {0x28,0xb5,0x2f,0xfd};
#else
        static const unsigned char magic[] = {0x04,0x22,0x4d,0x18};
#endif
        for (unsigned i = 0; i < n && s->magic_bytes + i < 4; ++i)
            if (input[i] != magic[s->magic_bytes + i]) return 2;
    }
#ifdef TN_FRAME_ZSTD
    ZSTD_inBuffer in = {input, n, 0};
    ZSTD_outBuffer output = {out, room, 0};
    size_t rc = s->encode
        ? ZSTD_compressStream2(s->ctx, &output, &in, n ? ZSTD_e_continue : ZSTD_e_end)
        : ZSTD_decompressStream(s->ctx, &output, &in);
    if (ZSTD_isError(rc)) {
        ZSTD_ErrorCode err = ZSTD_getErrorCode(rc);
        if (s->exhausted || err == ZSTD_error_memory_allocation ||
            err == ZSTD_error_frameParameter_windowTooLarge) return 6;
        return err == ZSTD_error_checksum_wrong ? 4 : 2;
    }
    used = in.pos;
    count = output.pos;
    s->ended = !rc && (!s->encode || !n);
#else
    size_t rc;
    if (s->encode) {
        if (!s->started) {
            LZ4F_preferences_t prefs = LZ4F_INIT_PREFERENCES;
            prefs.autoFlush = 1;
            prefs.frameInfo.blockMode = LZ4F_blockIndependent;
            prefs.frameInfo.contentChecksumFlag = LZ4F_contentChecksumEnabled;
            rc = LZ4F_compressBegin(s->ctx, out, room, &prefs);
            if (LZ4F_isError(rc)) return s->exhausted ? 6 : 2;
            count = rc;
            s->started = 1;
        }
        rc = n ? LZ4F_compressUpdate(s->ctx, out + count, room - count, input, n, NULL)
               : LZ4F_compressEnd(s->ctx, out + count, room - count, NULL);
        if (!LZ4F_isError(rc)) count += rc;
        used = n;
        s->ended = !n;
    } else {
        used = n;
        count = room;
        rc = LZ4F_decompress(s->ctx, out, &count, input, &used, NULL);
        s->ended = !rc;
    }
    if (LZ4F_isError(rc)) {
        LZ4F_errorCodes err = LZ4F_getErrorCode(rc);
        if (s->exhausted || err == LZ4F_ERROR_allocation_failed) return 6;
        if (err == LZ4F_ERROR_contentChecksum_invalid || err == LZ4F_ERROR_blockChecksum_invalid ||
            err == LZ4F_ERROR_headerChecksum_invalid) return 4;
        return 2;
    }
#endif
    if (count > s->remaining) return 5;
    if (s->ended && used < n) return 2;
    if (!s->ended && !count && !used) return n ? 2 : 3;
    if (s->magic_bytes < 4) s->magic_bytes += (unsigned)used;
    s->remaining -= count;
    *(size_t *)consumed = used;
    *(size_t *)produced = count;
    return s->ended && !n ? 1 : 0;
}
