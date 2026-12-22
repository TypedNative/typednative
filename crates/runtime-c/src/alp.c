/* ALP decimal encoding for binary64 (Afroozeh, Kuffo and Boncz, SIGMOD 2024).
 * Vector layout follows apache/parquet-format AlpEncoding.md, DOUBLE:
 * e:u8, f:u8, exceptions:u16, base:i64, width:u8, LSB-first deltas,
 * exception positions:u16[], original bits:u64[]. All fields little endian.
 * The typed archive supplies count and CRC. No Parquet page/offset table.
 * One vector per 1024 elements, short last vector. No heap allocation. */
#include <float.h>
#include <stdint.h>
#include <string.h>

_Static_assert(sizeof(double) == 8 && DBL_MANT_DIG == 53 && DBL_MAX_EXP == 1024,
               "ALP requires IEEE binary64");

enum { TN_ALP_VECTOR = 1024, TN_ALP_HEADER = 13, TN_ALP_WORK = 1024 };

static const double tn_alp_pow10[] = {
    1., 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9,
    1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16, 1e17, 1e18
};
static const double tn_alp_inv10[] = {
    1., 1e-1, 1e-2, 1e-3, 1e-4, 1e-5, 1e-6, 1e-7, 1e-8, 1e-9,
    1e-10, 1e-11, 1e-12, 1e-13, 1e-14, 1e-15, 1e-16, 1e-17, 1e-18
};

static uint64_t tn_alp_read(const uint8_t *p, unsigned bytes) {
    uint64_t value = 0;
    for (unsigned i = 0; i < bytes; ++i) value |= (uint64_t)p[i] << (8*i);
    return value;
}

static void tn_alp_write(uint8_t *p, uint64_t value, unsigned bytes) {
    for (unsigned i = 0; i < bytes; ++i) p[i] = (uint8_t)(value >> (8*i));
}

static uint64_t tn_alp_bits(const uint8_t *src) {
    uint64_t bits;
    memcpy(&bits, src, sizeof bits);
    return bits;
}

/* Two distinct, correctly rounded multiplies. Do not combine e and f. */
static uint64_t tn_alp_restore(int64_t value, unsigned e, unsigned f) {
    volatile double product = (double)value * tn_alp_pow10[f];
    double result = product * tn_alp_inv10[e];
    return tn_alp_bits((const uint8_t *)&result);
}

static int tn_alp_integer(uint64_t bits, unsigned e, unsigned f, int64_t *out) {
    /* Classify before arithmetic, including signaling NaNs. No nonzero
     * magnitude below 2^-61 can round to 1 at any supported exponent. */
    uint64_t magnitude = bits & UINT64_C(0x7fffffffffffffff);
    if (!bits) { *out = 0; return 1; }
    if (magnitude < UINT64_C(0x3c20000000000000) ||
        magnitude > UINT64_C(0x43e0000000000000)) return 0;
    double x;
    memcpy(&x, &bits, sizeof x);
    double scaled = (x * tn_alp_pow10[e]) * tn_alp_inv10[f];
    if (scaled < -0x1p63 || scaled >= 0x1p63) return 0;
    if (scaled > -0x1p52 && scaled < 0x1p52) {
        double shift = scaled < 0 ? -0x1p52 : 0x1p52;
        volatile double rounded = scaled + shift;
        scaled = rounded - shift;
    }
    *out = (int64_t)scaled;
    return tn_alp_restore(*out, e, f) == bits;
}

typedef struct {
    int64_t base;
    unsigned e, f, width, exceptions, cost;
} tn_alp_plan;

static tn_alp_plan tn_alp_score(const uint8_t *src, unsigned n, unsigned samples,
                                unsigned e, unsigned f) {
    tn_alp_plan plan = {0, e, f, 0, 0, 0};
    int64_t high = 0;
    for (unsigned i = 0; i < samples; ++i) {
        int64_t x;
        /* Four contiguous runs cover short periodic data that a fixed
         * stride (e.g. every 32nd price) could sample at a single phase. */
        unsigned pos = samples == n ? i : (i / 8) * (n - 8) / 3 + i % 8;
        if (!tn_alp_integer(tn_alp_bits(src + 8*pos), e, f, &x)) {
            ++plan.exceptions;
            continue;
        }
        if (i == plan.exceptions || x < plan.base) plan.base = x;
        if (i == plan.exceptions || x > high) high = x;
    }
    uint64_t range = (uint64_t)high - (uint64_t)plan.base;
    while (range) { ++plan.width; range >>= 1; }
    plan.cost = TN_ALP_HEADER + (samples * plan.width + 7)/8 + 10*plan.exceptions;
    return plan;
}

/* Sample the 190 legal pairs, then score the three best on the entire
 * vector. Use the actual packed size including the exception side table. */
static tn_alp_plan tn_alp_choose(const uint8_t *src, unsigned n) {
    unsigned samples = n < 32 ? n : 32;
    tn_alp_plan best[3];
    unsigned used = 0;
    for (unsigned e = 0; e <= 18; ++e) {
        for (unsigned f = 0; f <= e; ++f) {
            tn_alp_plan p = tn_alp_score(src, n, samples, e, f);
            unsigned j = used;
            while (j && best[j-1].cost > p.cost) {
                if (j < 3) best[j] = best[j-1];
                --j;
            }
            if (j < 3) best[j] = p;
            if (used < 3) ++used;
            if (p.cost == TN_ALP_HEADER && samples == n) return p;
        }
    }
    if (samples == n) return best[0];
    tn_alp_plan winner = tn_alp_score(src, n, n, best[0].e, best[0].f);
    for (unsigned i = 1; i < used && winner.cost > TN_ALP_HEADER; ++i) {
        tn_alp_plan p = tn_alp_score(src, n, n, best[i].e, best[i].f);
        if (p.cost < winner.cost) winner = p;
    }
    return winner;
}

/* Byte fragments keep shifts below 64 even for unaligned 64-bit ranges. */
static void tn_alp_put(uint8_t *p, unsigned bit, unsigned width, uint64_t delta) {
    while (width) {
        unsigned shift = bit & 7, take = 8 - shift;
        if (take > width) take = width;
        p[bit/8] |= (uint8_t)((delta & ((1u << take)-1)) << shift);
        bit += take;
        width -= take;
        delta >>= take;
    }
}

static uint64_t tn_alp_get(const uint8_t *p, unsigned bit, unsigned width) {
    uint64_t delta = 0;
    unsigned done = 0;
    while (done < width) {
        unsigned shift = bit & 7, take = 8 - shift;
        if (take > width - done) take = width - done;
        unsigned part = (p[bit/8] >> shift) & ((1u << take)-1);
        delta |= (uint64_t)part << done;
        done += take;
        bit += take;
    }
    return delta;
}

static int tn_alp_pack(const void *src, size_t count, uint8_t *dst, size_t cap,
                       uint64_t memory, size_t *written) {
    if (!written) return ARCHIVE_FORMAT;
    *written = 0;
    if (count && !src) return ARCHIVE_FORMAT;
    if (count > SIZE_MAX/8) return ARCHIVE_OUTPUT_LIMIT;
    if (count && memory < TN_ALP_WORK) return ARCHIVE_MEMORY_LIMIT;
    const uint8_t *in = (const uint8_t *)src;
    size_t at = 0;
    while (count) {
        unsigned n = count < TN_ALP_VECTOR ? (unsigned)count : TN_ALP_VECTOR;
        tn_alp_plan plan = tn_alp_choose(in, n);
        if (plan.cost > cap - at) return ARCHIVE_OUTPUT_LIMIT;
        if (dst) {
            uint8_t *h = dst + at;
            h[0] = (uint8_t)plan.e;
            h[1] = (uint8_t)plan.f;
            tn_alp_write(h+2, plan.exceptions, 2);
            tn_alp_write(h+4, (uint64_t)plan.base, 8);
            h[12] = (uint8_t)plan.width;
            unsigned bytes = (n*plan.width + 7)/8;
            uint8_t *packed = h + TN_ALP_HEADER;
            uint8_t *positions = packed + bytes;
            uint8_t *values = positions + 2*plan.exceptions;
            memset(packed, 0, bytes);
            unsigned k = 0;
            for (unsigned i = 0; i < n; ++i) {
                uint64_t bits = tn_alp_bits(in + 8*i);
                int64_t x;
                if (!tn_alp_integer(bits, plan.e, plan.f, &x)) {
                    if (k >= plan.exceptions) return ARCHIVE_INTEGRITY;
                    tn_alp_write(positions + 2*k, i, 2);
                    tn_alp_write(values + 8*k, bits, 8);
                    ++k;
                    continue; /* Zero delta stands for the base. */
                }
                uint64_t delta = (uint64_t)x - (uint64_t)plan.base;
                tn_alp_put(packed, i*plan.width, plan.width, delta);
            }
            if (k != plan.exceptions) return ARCHIVE_INTEGRITY;
        }
        at += plan.cost;
        count -= n;
        in += 8*n;
    }
    *written = at;
    return 0;
}

static int tn_alp_unpack(const uint8_t *src, size_t len, void *dst, size_t count,
                         uint64_t memory) {
    if ((len && !src) || (count && !dst)) return ARCHIVE_FORMAT;
    if (count > SIZE_MAX/8) return ARCHIVE_OUTPUT_LIMIT;
    if (count && memory < TN_ALP_WORK) return ARCHIVE_MEMORY_LIMIT;
    uint8_t *out = (uint8_t *)dst;
    while (count) {
        if (len < TN_ALP_HEADER) return ARCHIVE_TRUNCATED;
        unsigned n = count < TN_ALP_VECTOR ? (unsigned)count : TN_ALP_VECTOR;
        unsigned e = src[0], f = src[1], width = src[12];
        unsigned exceptions = (unsigned)tn_alp_read(src+2, 2);
        if (e > 18 || f > e || width > 64 || exceptions > n) return ARCHIVE_FORMAT;
        unsigned bits = n*width, bytes = (bits+7)/8;
        size_t size = TN_ALP_HEADER + bytes + 10*exceptions;
        if (len < size) return ARCHIVE_TRUNCATED;
        const uint8_t *packed = src + TN_ALP_HEADER;
        const uint8_t *positions = packed + bytes;
        const uint8_t *values = positions + 2*exceptions;
        if ((bits & 7) && packed[bytes-1] >> (bits & 7)) return ARCHIVE_FORMAT;
        uint64_t base = tn_alp_read(src+4, 8);
        unsigned k = 0;
        for (unsigned i = 0; i < n; ++i) {
            uint64_t delta = tn_alp_get(packed, i*width, width);
            uint64_t raw;
            if (k < exceptions && tn_alp_read(positions + 2*k, 2) == i) {
                if (delta) return ARCHIVE_FORMAT;
                raw = tn_alp_read(values + 8*k, 8);
                ++k;
            } else {
                /* Unsigned subtraction gives the maximum distance to INT64_MAX
                 * even when the signed base is INT64_MIN. */
                if (delta > (uint64_t)INT64_MAX - base) return ARCHIVE_FORMAT;
                uint64_t repr = base + delta;
                int64_t value;
                memcpy(&value, &repr, sizeof value);
                raw = tn_alp_restore(value, e, f);
            }
            memcpy(out + 8*i, &raw, sizeof raw);
        }
        if (k != exceptions) return ARCHIVE_FORMAT; /* duplicate, unsorted or out of range */
        count -= n;
        out += 8*n;
        src += size;
        len -= size;
    }
    return len ? ARCHIVE_FORMAT : 0;
}
