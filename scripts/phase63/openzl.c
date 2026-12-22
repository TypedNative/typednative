/* Optional ABI for trusted experimental blocks only. Keep the upstream
 * frame, including its graph id. No external dictionary or private framing. */
#include <stdint.h>
#include <openzl/zl_compress.h>
#include <openzl/zl_compressor.h>
#include <openzl/zl_decompress.h>
#include <openzl/codecs/zl_entropy.h>
#include <openzl/codecs/zl_zstd.h>
#include <openzl/zl_version.h>

size_t tn_zl_bound(size_t n) { return ZL_compressBound(n); }

size_t tn_zl_encode(int32_t mode, uintptr_t src, size_t n, uintptr_t dst, size_t cap) {
    if (mode < 0 || mode > 2 || !src || !n || !dst) return 0;
    ZL_CCtx *ctx = ZL_CCtx_create();
    if (!ctx) return 0;
    ZL_GraphID graph = mode == 1 ? ZL_GRAPH_HUFFMAN_PIVCO :
                       mode == 2 ? ZL_GRAPH_FSE : ZL_GRAPH_ZSTD;
    ZL_Compressor *plan = ZL_Compressor_create();
    if (!plan) { ZL_CCtx_free(ctx); return 0; }
    ZL_Report r = ZL_Compressor_setParameter(plan, ZL_CParam_formatVersion, ZL_MAX_FORMAT_VERSION);
    if (!ZL_isError(r)) r = ZL_Compressor_selectStartingGraphID(plan, graph);
    if (!ZL_isError(r)) r = ZL_Compressor_validate(plan, graph);
    if (!ZL_isError(r)) r = ZL_CCtx_refCompressor(ctx, plan);
    if (!ZL_isError(r)) r = ZL_CCtx_compress(ctx, (void *)dst, cap, (const void *)src, n);
    size_t result = ZL_isError(r) ? 0 : ZL_validResult(r);
    ZL_CCtx_free(ctx);
    ZL_Compressor_free(plan);
    return result;
}

size_t tn_zl_decode(uintptr_t src, size_t n, uintptr_t dst, size_t cap) {
    ZL_DCtx *ctx = ZL_DCtx_create();
    if (!ctx) return 0;
    ZL_Report r = ZL_DCtx_decompress(ctx, (void *)dst, cap, (const void *)src, n);
    size_t result = ZL_isError(r) ? 0 : ZL_validResult(r);
    ZL_DCtx_free(ctx);
    return result;
}
