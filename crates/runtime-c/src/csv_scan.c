
#include <stddef.h>
#include <stdint.h>

#if !defined(TN_CSV_SCALAR) && (defined(__SSE2__) || defined(_M_X64))
#include <emmintrin.h>
#if defined(_MSC_VER) && !defined(__clang__)
#include <intrin.h>
#endif
#define TN_CSV_SSE2
#endif

/* Outside quotes, stop at any field or record delimiter. Inside quotes, only
   the quote byte matters; the caller decides whether it is doubled. */
size_t tn_csv_field_run(const uint8_t *input, size_t length, int delimiter) {
    size_t at = 0;
#ifdef TN_CSV_SSE2
    const __m128i quote = _mm_set1_epi8('"');
    const __m128i sep = _mm_set1_epi8((char)delimiter);
    const __m128i cr = _mm_set1_epi8('\r');
    const __m128i lf = _mm_set1_epi8('\n');
    while (length - at >= 16) {
        const __m128i bytes = _mm_loadu_si128((const __m128i *)(input + at));
        __m128i stops = _mm_cmpeq_epi8(bytes, quote);
        if (delimiter) {
            stops = _mm_or_si128(stops, _mm_cmpeq_epi8(bytes, sep));
            stops = _mm_or_si128(stops, _mm_cmpeq_epi8(bytes, cr));
            stops = _mm_or_si128(stops, _mm_cmpeq_epi8(bytes, lf));
        }
        const unsigned mask = (unsigned)_mm_movemask_epi8(stops);
        if (mask != 0) {
#if defined(_MSC_VER) && !defined(__clang__)
            unsigned long first;
            _BitScanForward(&first, mask);
            return at + first;
#else
            return at + (unsigned)__builtin_ctz(mask);
#endif
        }
        at += 16;
    }
#endif
    while (at < length) {
        const uint8_t b = input[at];
        if (b == '"' || (delimiter && (b == delimiter || b == '\r' || b == '\n'))) break;
        ++at;
    }
    return at;
}
