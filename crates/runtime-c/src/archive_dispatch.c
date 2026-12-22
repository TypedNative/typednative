/* Frame providers live in distinct translation units to keep their private
 * headers and feature macros isolated. The codec handle never leaves the
 * module. malloc gives all three state types at least four-byte alignment. */
#define TN_FRAME_DECL(name) \
    uintptr_t name##_open(int, uint64_t, uint64_t); \
    void name##_close(uintptr_t); \
    uintptr_t name##_scratch(uintptr_t, int); \
    int32_t name##_step(uintptr_t, uintptr_t, size_t, uintptr_t, uintptr_t, uintptr_t)
TN_FRAME_DECL(tn_zstd);
TN_FRAME_DECL(tn_lz4);
TN_FRAME_DECL(tn_brotli);
#undef TN_FRAME_DECL

uintptr_t tn_codec_open(int32_t mode, uint64_t output, uint64_t memory) {
    if (mode < 6) return tn_archive_open(mode, output, memory);
    if (mode >= 10) {
        uintptr_t handle = tn_brotli_open(mode & 1, output, memory);
        return handle ? handle | 3u : 0;
    }
    uintptr_t p = mode < 8 ? tn_zstd_open(mode & 1, output, memory)
                           : tn_lz4_open(mode & 1, output, memory);
    return p ? p | (mode < 8 ? 1u : 2u) : 0;
}

void tn_codec_close(uintptr_t handle) {
    uintptr_t p = handle & ~(uintptr_t)3;
    switch (handle & 3) {
    case 1: tn_zstd_close(p); break;
    case 2: tn_lz4_close(p); break;
    case 3: tn_brotli_close(p); break;
    default: tn_archive_close(p);
    }
}

uintptr_t tn_codec_scratch(uintptr_t handle, int32_t output) {
    uintptr_t p = handle & ~(uintptr_t)3;
    switch (handle & 3) {
    case 1: return tn_zstd_scratch(p, output);
    case 2: return tn_lz4_scratch(p, output);
    case 3: return tn_brotli_scratch(p, output);
    default: return tn_archive_scratch(p, output);
    }
}

int32_t tn_codec_step(uintptr_t handle, uintptr_t src, size_t n, uintptr_t dst,
                      uintptr_t used, uintptr_t made) {
    uintptr_t p = handle & ~(uintptr_t)3;
    switch (handle & 3) {
    case 1: return tn_zstd_step(p, src, n, dst, used, made);
    case 2: return tn_lz4_step(p, src, n, dst, used, made);
    case 3: return tn_brotli_step(p, src, n, dst, used, made);
    default: return tn_archive_step(p, src, n, dst, used, made);
    }
}
