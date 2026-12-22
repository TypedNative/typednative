#include <stdint.h>

#if !defined(TN_JSON_SCALAR) && (defined(__SSE2__) || defined(_M_X64))
#include <emmintrin.h>
#if defined(_MSC_VER) && !defined(__clang__)
#include <intrin.h>
#endif
#define TN_JSON_SSE2
#endif

/* Return the number of bytes before the next quote, backslash or JSON control
   byte. Input is already UTF-8; bytes >= 128 are ordinary string bytes. */
uint64_t tn_json_string_run(void* source, uint64_t length) {
    const uint8_t* input = source;
    uint64_t at = 0;
#ifdef TN_JSON_SSE2
    const __m128i quote = _mm_set1_epi8('"');
    const __m128i slash = _mm_set1_epi8('\\');
    const __m128i control = _mm_set1_epi8(0x1f);
    while (length - at >= 16) {
        const __m128i bytes = _mm_loadu_si128((const __m128i*)(input + at));
        const __m128i stops = _mm_or_si128(
            _mm_or_si128(_mm_cmpeq_epi8(bytes, quote), _mm_cmpeq_epi8(bytes, slash)),
            _mm_cmpeq_epi8(_mm_min_epu8(bytes, control), bytes));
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
        uint8_t b = input[at];
        if (b == '"' || b == '\\' || b < 0x20) break;
        ++at;
    }
    return at;
}

/* Return the first byte that is not one of JSON's four whitespace bytes. */
uint64_t tn_json_space_run(void* source, uint64_t length) {
    const uint8_t* input = source;
    uint64_t at = 0;
#ifdef TN_JSON_SSE2
    const __m128i space = _mm_set1_epi8(' ');
    const __m128i tab = _mm_set1_epi8('\t');
    const __m128i lf = _mm_set1_epi8('\n');
    const __m128i cr = _mm_set1_epi8('\r');
    while (length - at >= 16) {
        const __m128i bytes = _mm_loadu_si128((const __m128i*)(input + at));
        const __m128i spaces = _mm_or_si128(
            _mm_or_si128(_mm_cmpeq_epi8(bytes, space), _mm_cmpeq_epi8(bytes, tab)),
            _mm_or_si128(_mm_cmpeq_epi8(bytes, lf), _mm_cmpeq_epi8(bytes, cr)));
        const unsigned mask = (unsigned)_mm_movemask_epi8(spaces) ^ 0xffffu;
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
        if (b != ' ' && b != '\t' && b != '\n' && b != '\r') break;
        ++at;
    }
    return at;
}

/* Skip ASCII blocks before the scalar UTF-8 decoder handles a multibyte scalar. */
static uint64_t tn_json_ascii_run(uint64_t source, uint64_t length) {
    const uint8_t* input = (const uint8_t*)(uintptr_t)source;
    uint64_t at = 0;
#ifdef TN_JSON_SSE2
    while (length - at >= 16) {
        const __m128i bytes = _mm_loadu_si128((const __m128i*)(input + at));
        if (_mm_movemask_epi8(bytes) != 0) break;
        at += 16;
    }
#endif
    while (at < length && input[at] < 0x80) ++at;
    return at;
}

/* Return the invalid sequence's leading offset, or length for valid UTF-8. */
uint64_t tn_json_utf8_prefix(uint64_t source, uint64_t length) {
    const uint8_t* input = (const uint8_t*)(uintptr_t)source;
    uint64_t at = 0;
    while (at < length) {
        if (input[at] < 0x80) {
            at += tn_json_ascii_run((uint64_t)(uintptr_t)(input + at), length - at);
            if (at == length) break;
        }
        const uint8_t lead = input[at];
        unsigned size;
        uint8_t lo = 0x80;
        uint8_t hi = 0xbf;
        if (lead >= 0xc2 && lead <= 0xdf) {
            size = 2;
        } else if (lead >= 0xe0 && lead <= 0xef) {
            size = 3;
            if (lead == 0xe0) lo = 0xa0;
            if (lead == 0xed) hi = 0x9f;
        } else if (lead >= 0xf0 && lead <= 0xf4) {
            size = 4;
            if (lead == 0xf0) lo = 0x90;
            if (lead == 0xf4) hi = 0x8f;
        } else {
            return at;
        }
        if (length - at < size || input[at + 1] < lo || input[at + 1] > hi) return at;
        for (unsigned j = 2; j < size; ++j) {
            if ((input[at + j] & 0xc0) != 0x80) return at;
        }
        at += size;
    }
    return length;
}

static unsigned tn_json_first_bit(uint64_t mask) {
#if defined(_MSC_VER) && !defined(__clang__)
    unsigned long first;
    if (_BitScanForward(&first, (unsigned long)mask)) return first;
    _BitScanForward(&first, (unsigned long)(mask >> 32));
    return first + 32;
#else
    return (unsigned)__builtin_ctzll(mask);
#endif
}

static unsigned tn_json_popcount(uint64_t mask) {
    mask -= (mask >> 1) & UINT64_C(0x5555555555555555);
    mask = (mask & UINT64_C(0x3333333333333333)) + ((mask >> 2) & UINT64_C(0x3333333333333333));
    mask = (mask + (mask >> 4)) & UINT64_C(0x0f0f0f0f0f0f0f0f);
    return (unsigned)((mask * UINT64_C(0x0101010101010101)) >> 56);
}

/* One bit per input byte: punctuation outside strings, both unescaped
   quotes, and the first byte of each unquoted atom. A separate count of
   value/key starts lets the grammar pass reserve the node table. */
uint64_t tn_json_structural_index(uint64_t source, uint64_t length, uint64_t output) {
    const uint8_t* input = (const uint8_t*)(uintptr_t)source;
    uint64_t* words = (uint64_t*)(uintptr_t)output;
    uint64_t count = 0;
    unsigned in_string = 0;
    unsigned escaped = 0;
    uint64_t prior_atom = 0;
    for (uint64_t at = 0; at < length;) {
        const unsigned span = length - at < 64 ? (unsigned)(length - at) : 64;
        const uint64_t live = UINT64_MAX >> (64 - span);
        uint64_t white = 0, open = 0, other = 0, quotes = 0, slashes = 0;
        unsigned i = 0;
#ifdef TN_JSON_SSE2
        for (; i + 16 <= span; i += 16) {
            const __m128i bytes = _mm_loadu_si128((const __m128i*)(input + at + i));
#define TN_JSON_EQ(c) _mm_cmpeq_epi8(bytes, _mm_set1_epi8(c))
#define TN_JSON_MASK(v) ((uint64_t)(unsigned)_mm_movemask_epi8(v) << i)
            white |= TN_JSON_MASK(_mm_or_si128(
                _mm_or_si128(TN_JSON_EQ(' '), TN_JSON_EQ('\t')),
                _mm_or_si128(TN_JSON_EQ('\r'), TN_JSON_EQ('\n'))));
            open |= TN_JSON_MASK(_mm_or_si128(TN_JSON_EQ('{'), TN_JSON_EQ('[')));
            other |= TN_JSON_MASK(_mm_or_si128(
                _mm_or_si128(TN_JSON_EQ('}'), TN_JSON_EQ(']')),
                _mm_or_si128(TN_JSON_EQ(':'), TN_JSON_EQ(','))));
            quotes |= TN_JSON_MASK(TN_JSON_EQ('"'));
            slashes |= TN_JSON_MASK(TN_JSON_EQ('\\'));
#undef TN_JSON_MASK
#undef TN_JSON_EQ
        }
#endif
        for (; i < span; ++i) {
            const uint64_t bit = UINT64_C(1) << i;
            switch (input[at + i]) {
            case ' ': case '\t': case '\r': case '\n': white |= bit; break;
            case '{': case '[': open |= bit; break;
            case '}': case ']': case ':': case ',': other |= bit; break;
            case '"': quotes |= bit; break;
            case '\\': slashes |= bit; break;
            default: break;
            }
        }
        // Backslashes escape exactly their successor. Process only the sparse
        // backslash mask, then use prefix parity to fill every quoted range.
        uint64_t escaped_bytes = escaped;
        if (escaped) slashes &= ~UINT64_C(1);
        escaped = 0;
        while (slashes) {
            const uint64_t bit = slashes & (0 - slashes);
            slashes &= ~(bit | (bit << 1));
            escaped_bytes |= bit << 1;
            if (bit == (UINT64_C(1) << 63)) escaped = 1;
        }
        const uint64_t delimiters = quotes & ~escaped_bytes;
        uint64_t inside = delimiters;
        inside ^= inside << 1;
        inside ^= inside << 2;
        inside ^= inside << 4;
        inside ^= inside << 8;
        inside ^= inside << 16;
        inside ^= inside << 32;
        inside ^= 0 - (uint64_t)in_string;
        in_string = (unsigned)(inside >> 63);
        const uint64_t string_starts = delimiters & inside;
        open &= ~inside;
        other &= ~inside;
        const uint64_t atoms = live & ~(inside | quotes | open | other | white);
        const uint64_t starts = atoms & ~((atoms << 1) | prior_atom);
        prior_atom = atoms >> 63;
        words[at / 64] = open | other | delimiters | starts;
        count += tn_json_popcount(open | string_starts | starts);
        at += span;
    }
    return count;
}

uint64_t tn_json_next_structural(uint64_t index, uint64_t length, uint64_t pos) {
    if (pos >= length) return length;
    const uint64_t* words = (const uint64_t*)(uintptr_t)index;
    uint64_t block = pos / 64;
    const uint64_t last = (length - 1) / 64;
    uint64_t mask = words[block] & (UINT64_MAX << (pos % 64));
    while (!mask && block < last) mask = words[++block];
    return mask ? block * 64 + tn_json_first_bit(mask) : length;
}
