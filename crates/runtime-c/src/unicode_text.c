/* The caller supplies validated UTF-8. Tables come from unicode_text_generated.c. */
#include <stdbool.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>

#define UXT_COUNT(table) (sizeof(table) / sizeof((table)[0]))

enum {
    UXT_S_BASE = 0xAC00, UXT_L_BASE = 0x1100,
    UXT_V_BASE = 0x1161, UXT_T_BASE = 0x11A7,
    UXT_L_COUNT = 19, UXT_V_COUNT = 21, UXT_T_COUNT = 28,
    UXT_N_COUNT = UXT_V_COUNT * UXT_T_COUNT,
    UXT_S_COUNT = UXT_L_COUNT * UXT_N_COUNT
};

static uint8_t uxt_find_range(const uxt_range *ranges, size_t count, uint32_t scalar) {
    size_t lo = 0, hi = count;
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        if (ranges[mid].last < scalar) lo = mid + 1;
        else hi = mid;
    }
    return lo < count && ranges[lo].first <= scalar ? ranges[lo].value : 0;
}

static uint32_t uxt_read_utf8(const uint8_t *text, size_t *at) {
    uint8_t first = text[(*at)++];
    if (first < 0x80) return first;
    unsigned extra = first < 0xE0 ? 1 : first < 0xF0 ? 2 : 3;
    uint32_t scalar = first & (0x3Fu >> extra);
    while (extra-- != 0) scalar = (scalar << 6) | (text[(*at)++] & 0x3Fu);
    return scalar;
}

static size_t uxt_put_utf8(uint8_t *out, uint32_t scalar) {
    if (scalar < 0x80) {
        out[0] = (uint8_t)scalar;
        return 1;
    }
    if (scalar < 0x800) {
        out[0] = 0xC0 | (uint8_t)(scalar >> 6);
        out[1] = 0x80 | (scalar & 0x3F);
        return 2;
    }
    if (scalar < 0x10000) {
        out[0] = 0xE0 | (uint8_t)(scalar >> 12);
        out[1] = 0x80 | ((scalar >> 6) & 0x3F);
        out[2] = 0x80 | (scalar & 0x3F);
        return 3;
    }
    out[0] = 0xF0 | (uint8_t)(scalar >> 18);
    out[1] = 0x80 | ((scalar >> 12) & 0x3F);
    out[2] = 0x80 | ((scalar >> 6) & 0x3F);
    out[3] = 0x80 | (scalar & 0x3F);
    return 4;
}

typedef struct {
    size_t length;
    uint32_t scalars[];
} uxt_normalized;

typedef struct {
    uxt_normalized *data;
    size_t capacity;
} uxt_builder;

static bool uxt_grow(uxt_builder *builder) {
    const size_t limit = (SIZE_MAX - sizeof(uxt_normalized)) / sizeof(uint32_t);
    const size_t old = builder->capacity;
    if (old == limit) return false;
    const size_t cap = !old ? 32 : old > limit / 2 ? limit : old * 2;
    uxt_normalized *data = realloc(builder->data, sizeof(*data) + cap * sizeof(uint32_t));
    if (!data) return false;
    if (!old) data->length = 0;
    builder->data = data;
    builder->capacity = cap;
    return true;
}

static bool uxt_add(uxt_builder *builder, uint32_t scalar) {
    if (builder->data->length == builder->capacity && !uxt_grow(builder)) return false;
    uint32_t ccc = scalar < 0x300 ? 0 :
        uxt_find_range(uxt_combining, UXT_COUNT(uxt_combining), scalar);
    /* Keep the combining class alongside the scalar through ordering. */
    builder->data->scalars[builder->data->length++] = (ccc << 24) | scalar;
    return true;
}

static const uxt_mapping *uxt_decomposition(uint32_t scalar) {
    size_t lo = 0, hi = UXT_COUNT(uxt_decompositions);
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        if (uxt_decompositions[mid].scalar < scalar) lo = mid + 1;
        else hi = mid;
    }
    return lo < UXT_COUNT(uxt_decompositions) && uxt_decompositions[lo].scalar == scalar
        ? &uxt_decompositions[lo] : NULL;
}

static bool uxt_decompose(uxt_builder *builder, uint32_t scalar, bool compatibility) {
    if (scalar >= UXT_S_BASE && scalar < UXT_S_BASE + UXT_S_COUNT) {
        const uint32_t index = scalar - UXT_S_BASE;
        const uint32_t trailing = index % UXT_T_COUNT;
        return uxt_add(builder, UXT_L_BASE + index / UXT_N_COUNT)
            && uxt_add(builder, UXT_V_BASE + (index % UXT_N_COUNT) / UXT_T_COUNT)
            && (!trailing || uxt_add(builder, UXT_T_BASE + trailing));
    }
    const uxt_mapping *map = scalar < 0xA0 ? NULL : uxt_decomposition(scalar);
    if (!map || (map->compatibility && !compatibility)) return uxt_add(builder, scalar);
    for (unsigned i = 0; i < map->length; ++i) {
        if (!uxt_decompose(builder, uxt_decomposition_data[map->offset + i], compatibility)) return false;
    }
    return true;
}

/* Canonical ordering is stable within each run of non-starters. Short runs
   use insertion sort. Long runs use counting sort over the eight-bit classes. */
static bool uxt_order(uint32_t *scalars, size_t count) {
    uint32_t *scratch = NULL;
    size_t capacity = 0;
    size_t at = 0;
    while (at < count) {
        if (scalars[at] >> 24 == 0) { ++at; continue; }
        const size_t start = at++;
        bool ordered = true;
        while (at < count && scalars[at] >> 24 != 0) {
            if ((scalars[at - 1] >> 24) > (scalars[at] >> 24)) ordered = false;
            ++at;
        }
        const size_t n = at - start;
        if (ordered) continue;
        if (n <= 32) {
            for (size_t i = start + 1; i < at; ++i) {
                uint32_t value = scalars[i];
                size_t j = i;
                while (j > start && (scalars[j - 1] >> 24) > (value >> 24)) {
                    scalars[j] = scalars[j - 1];
                    --j;
                }
                scalars[j] = value;
            }
            continue;
        }
        if (n > capacity) {
            uint32_t *next = realloc(scratch, n * sizeof(*scratch));
            if (!next) { free(scratch); return false; }
            scratch = next;
            capacity = n;
        }
        size_t offsets[256] = {0};
        for (size_t i = start; i < at; ++i) ++offsets[scalars[i] >> 24];
        size_t offset = 0;
        for (unsigned c = 0; c < 256; ++c) {
            size_t frequency = offsets[c];
            offsets[c] = offset;
            offset += frequency;
        }
        for (size_t i = start; i < at; ++i) scratch[offsets[scalars[i] >> 24]++] = scalars[i];
        memcpy(scalars + start, scratch, n * sizeof(*scratch));
    }
    free(scratch);
    return true;
}

static uint32_t uxt_compose_pair(uint32_t first, uint32_t second) {
    const uint32_t l = first - UXT_L_BASE;
    const uint32_t v = second - UXT_V_BASE;
    if (l < UXT_L_COUNT && v < UXT_V_COUNT) return UXT_S_BASE + (l * UXT_V_COUNT + v) * UXT_T_COUNT;
    const uint32_t s = first - UXT_S_BASE;
    const uint32_t t = second - UXT_T_BASE;
    if (s < UXT_S_COUNT && s % UXT_T_COUNT == 0 && t > 0 && t < UXT_T_COUNT) return first + t;
    size_t lo = 0, hi = UXT_COUNT(uxt_compositions);
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        const uxt_pair *pair = &uxt_compositions[mid];
        if (pair->first < first || (pair->first == first && pair->second < second)) lo = mid + 1;
        else hi = mid;
    }
    if (lo == UXT_COUNT(uxt_compositions)) return 0;
    const uxt_pair *pair = &uxt_compositions[lo];
    return pair->first == first && pair->second == second ? pair->result : 0;
}

static size_t uxt_compose(uint32_t *scalars, size_t count) {
    size_t starter = SIZE_MAX, out = 0;
    unsigned previous = 0;
    for (size_t i = 0; i < count; ++i) {
        const uint32_t packed = scalars[i];
        const unsigned ccc = packed >> 24;
        if (starter != SIZE_MAX && (previous == 0 || previous < ccc)) {
            const uint32_t combined = uxt_compose_pair(scalars[starter], packed & 0xFFFFFFu);
            if (combined) { scalars[starter] = combined; continue; }
        }
        if (ccc == 0) starter = out;
        scalars[out++] = packed;
        previous = ccc;
    }
    return out;
}

void *tn_uxt_normalize(const uint8_t *input, size_t length, int mode) {
    uxt_builder builder = {0};
    if (!uxt_grow(&builder)) return NULL;
    for (size_t at = 0; at < length;) {
        uint32_t scalar = uxt_read_utf8(input, &at);
        if (!uxt_decompose(&builder, scalar, (mode & 2) != 0)) goto allocation_failed;
    }
    uxt_normalized *data = builder.data;
    if (!uxt_order(data->scalars, data->length)) goto allocation_failed;
    if ((mode & 1) != 0) data->length = uxt_compose(data->scalars, data->length);

    /* UTF-8 needs at most four bytes per scalar. Overwriting the scalar area
       from the front never touches an unread scalar. */
    uint8_t *utf8 = (uint8_t *)data->scalars;
    size_t out = 0;
    for (size_t i = 0; i < data->length; ++i) {
        const uint32_t scalar = data->scalars[i] & 0xFFFFFFu;
        out += uxt_put_utf8(utf8 + out, scalar);
    }
    data->length = out;
    return data;

allocation_failed:
    free(builder.data);
    return NULL;
}

const uint8_t *tn_uxt_normalized_bytes(const void *result) {
    const uxt_normalized *data = result;
    return (const uint8_t *)data->scalars;
}

size_t tn_uxt_normalized_len(const void *result) {
    const uxt_normalized *data = result;
    return data->length;
}

void tn_uxt_normalized_free(void *result) { free(result); }

enum uxt_gcb {
    UXT_OTHER, UXT_CR, UXT_LF, UXT_CONTROL, UXT_EXTEND, UXT_ZWJ,
    UXT_RI, UXT_PREPEND, UXT_SPACING_MARK, UXT_L, UXT_V, UXT_T, UXT_LV, UXT_LVT
};

enum {
    UXT_GCB_MASK = 0xF, UXT_EP = 0x10, UXT_INCB_MASK = 0x60,
    UXT_LINKER = 0x20, UXT_INCB_EXTEND = 0x40, UXT_CONSONANT = 0x60
};

static unsigned uxt_get_grapheme_props(uint32_t scalar) {
    if (scalar < 0x80) {
        if (scalar == 0xD) return UXT_CR;
        if (scalar == 0xA) return UXT_LF;
        return scalar < 0x20 || scalar == 0x7F ? UXT_CONTROL : UXT_OTHER;
    }
    if (scalar >= UXT_S_BASE && scalar < UXT_S_BASE + UXT_S_COUNT)
        return (scalar - UXT_S_BASE) % UXT_T_COUNT == 0 ? UXT_LV : UXT_LVT;
    return uxt_find_range(uxt_grapheme_props, UXT_COUNT(uxt_grapheme_props), scalar);
}

typedef struct {
    bool ep_then_extends;
    bool zwj_after_ep;
    bool linker_then_extends;
    bool odd_ri;
    unsigned previous;
} uxt_grapheme_state;

static void uxt_visit(uxt_grapheme_state *state, unsigned props) {
    const unsigned gcb = props & UXT_GCB_MASK;
    const unsigned incb = props & UXT_INCB_MASK;
    state->zwj_after_ep = gcb == UXT_ZWJ && state->ep_then_extends;
    state->ep_then_extends = (props & UXT_EP) != 0 || (gcb == UXT_EXTEND && state->ep_then_extends);
    state->linker_then_extends = incb == UXT_LINKER || (incb == UXT_INCB_EXTEND && state->linker_then_extends);
    state->odd_ri = gcb == UXT_RI && !state->odd_ri;
    state->previous = gcb;
}

static bool uxt_grapheme_break(const uxt_grapheme_state *state, unsigned props) {
    const unsigned from = state->previous, to = props & UXT_GCB_MASK;
    if (from == UXT_CR && to == UXT_LF) return false;                                /* GB3 */
    if ((from >= UXT_CR && from <= UXT_CONTROL) ||
        (to >= UXT_CR && to <= UXT_CONTROL)) return true;                              /* GB4–5 */
    if (from == UXT_L && (to == UXT_L || to == UXT_V || to == UXT_LV || to == UXT_LVT)) return false;
    if ((from == UXT_LV || from == UXT_V) && (to == UXT_V || to == UXT_T)) return false;
    if ((from == UXT_LVT || from == UXT_T) && to == UXT_T) return false;               /* GB6–8 */
    if (to == UXT_EXTEND || to == UXT_ZWJ || to == UXT_SPACING_MARK || from == UXT_PREPEND) return false;
    if (state->linker_then_extends && (props & UXT_INCB_MASK) == UXT_CONSONANT) return false; /* GB9c, Unicode 18 */
    if (state->zwj_after_ep && (props & UXT_EP) != 0) return false;                       /* GB11 */
    return !(to == UXT_RI && state->odd_ri);                                            /* GB12–13, GB999 */
}

size_t tn_uxt_next_grapheme(const uint8_t *text, size_t length, size_t start) {
    if (start >= length) return length;
    size_t at = start;
    uxt_grapheme_state state = {0};
    uxt_visit(&state, uxt_get_grapheme_props(uxt_read_utf8(text, &at)));
    while (at < length) {
        const size_t boundary = at;
        const unsigned props = uxt_get_grapheme_props(uxt_read_utf8(text, &at));
        if (uxt_grapheme_break(&state, props)) return boundary;
        uxt_visit(&state, props);
    }
    return length;
}

/* UAX #29, rev 49, default word boundaries. The low five bits match WB
   in gen_unicode_text.py. Extra flags classify lexical segments and WB3c. */
enum {
    WB_OTHER, WB_CR, WB_LF, WB_NEWLINE, WB_EXTEND, WB_FORMAT, WB_ZWJ, WB_SPACE,
    WB_LETTER, WB_HEBREW, WB_NUM, WB_KATA, WB_JOIN, WB_MID_LETTER, WB_MID_NUM,
    WB_MID_BOTH, WB_SINGLE, WB_DOUBLE, WB_RI,
    WB_MASK = 31, WB_LEXICAL = 32, WB_EP = 64
};

static unsigned uxt_word_read(const uint8_t *s, size_t *at) {
    return uxt_find_range(uxt_word_props, UXT_COUNT(uxt_word_props), uxt_read_utf8(s, at));
}

static bool wb_ignore(unsigned p) { return p == WB_EXTEND || p == WB_FORMAT || p == WB_ZWJ; }
static bool wb_line(unsigned p) { return p == WB_CR || p == WB_LF || p == WB_NEWLINE; }
static bool wb_letter(unsigned p) { return p == WB_LETTER || p == WB_HEBREW; }
static bool wb_core(unsigned p) { return wb_letter(p) || p == WB_NUM || p == WB_KATA; }
static bool wb_mid_letter(unsigned p) { return p == WB_MID_LETTER || p == WB_MID_BOTH || p == WB_SINGLE; }
static bool wb_mid_num(unsigned p) { return p == WB_MID_NUM || p == WB_MID_BOTH || p == WB_SINGLE; }

/* Look ahead only after medial punctuation. Ignored runs are visited at most
   twice, including the main scan, even on arbitrarily long combining runs. */
static unsigned wb_ahead(const uint8_t *s, size_t len, size_t at) {
    while (at < len) {
        unsigned next = uxt_word_read(s, &at) & WB_MASK;
        if (!wb_ignore(next)) return next;
    }
    return WB_OTHER;
}

static bool wb_join(unsigned prior, unsigned left, unsigned right, unsigned next, bool odd) {
    if (wb_letter(left) && wb_letter(right)) return true;                       /* WB5 */
    if (wb_letter(left) && wb_mid_letter(right) && wb_letter(next)) return true; /* WB6 */
    if (wb_letter(prior) && wb_mid_letter(left) && wb_letter(right)) return true;
    if (left == WB_HEBREW && right == WB_SINGLE) return true;                 /* WB7a-c */
    if (left == WB_HEBREW && right == WB_DOUBLE && next == WB_HEBREW) return true;
    if (prior == WB_HEBREW && left == WB_DOUBLE && right == WB_HEBREW) return true;
    if (left == WB_NUM && (right == WB_NUM || wb_letter(right))) return true; /* WB8-10 */
    if (wb_letter(left) && right == WB_NUM) return true;
    if (prior == WB_NUM && wb_mid_num(left) && right == WB_NUM) return true;  /* WB11 */
    if (left == WB_NUM && wb_mid_num(right) && next == WB_NUM) return true;   /* WB12 */
    if (left == WB_KATA && right == WB_KATA) return true;
    if ((wb_core(left) || left == WB_JOIN) && right == WB_JOIN) return true;
    if (left == WB_JOIN && wb_core(right)) return true;
    return odd && left == WB_RI && right == WB_RI;                            /* WB15-16 */
}

/* Valid UTF-8, start on a boundary. Report whether the span contains a
   Unicode letter or number. The output pointer is never retained. */
size_t tn_uxt_next_word(const uint8_t *s, size_t len, size_t start, int32_t *lexical) {
    *lexical = 0;
    if (start >= len) return len;
    size_t at = start;
    unsigned props = uxt_word_read(s, &at);
    *lexical = !!(props & WB_LEXICAL);
    unsigned raw = props & WB_MASK, left = raw, prior = WB_OTHER;
    bool odd = left == WB_RI;
    while (at < len) {
        size_t boundary = at;
        props = uxt_word_read(s, &at);
        unsigned right = props & WB_MASK;
        if (raw == WB_CR && right == WB_LF) return at;
        if (wb_line(raw) || wb_line(right)) return boundary;
        /* WB3c/d use adjacent scalars, before WB4 removes ignored classes. */
        if (!(raw == WB_ZWJ && (props & WB_EP)) && !(raw == WB_SPACE && right == WB_SPACE)
                && !wb_ignore(right)) {
            unsigned next = WB_OTHER;
            if (wb_mid_letter(right) || wb_mid_num(right) || right == WB_DOUBLE)
                next = wb_ahead(s, len, at);
            if (!wb_join(prior, left, right, next, odd)) return boundary;
        }
        *lexical |= !!(props & WB_LEXICAL);
        raw = right;
        if (!wb_ignore(right)) {
            prior = left;
            left = right;
            odd = right == WB_RI && !odd;
        }
    }
    return len;
}
