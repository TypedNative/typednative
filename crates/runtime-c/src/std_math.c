// std.math uses the sign bit even for negative zero and signed NaNs.
#include <math.h>
#include <stdint.h>
#include <stddef.h>

int32_t tn_math_flags(double value) {
    return (isnan(value) ? 1 : 0) | (isinf(value) ? 2 : 0) | (signbit(value) ? 4 : 0);
}

// Round the represented binary input, not a previously rounded x * 10^p.
// For p >= 324 the decimal step is below half the smallest binary64 ulp
// (46 for binary32). The largest temporary below is 54 + 32*33 bits.
typedef struct {
    uint32_t word[35];
    int used;
} tn_math_uint;

static int tn_math_bits(const tn_math_uint *n) {
    return (n->used - 1) * 32 + 32 - __builtin_clz(n->word[n->used - 1]);
}

// Extract the integer above bit shift and retain both the half bit and
// whether any lower bit was nonzero. The caller bounds the result to 54 bits.
static uint64_t tn_math_split(const tn_math_uint *n, int shift, int *half, int *sticky) {
    int index = (shift - 1) / 32;
    int bit = (shift - 1) % 32;
    if (index >= n->used) {
        *half = 0;
        *sticky = 1;
        return 0;
    }
    for (int i = 0; i < index; i++) *sticky |= n->word[i] != 0;
    uint32_t w = n->word[index];
    *sticky |= (w & ((1u << bit) - 1)) != 0;
    *half = (w >> bit) & 1;
    uint64_t q = 0;
    for (int i = n->used - 1; i > index; i--) q = (q << 32) | n->word[i];
    return (q << (31 - bit)) | ((uint64_t)w >> (bit + 1));
}

// Exact conversion of q / 10^p back to binary. For common scales, both
// operands of a single hardware division are exactly representable.
static double tn_math_unscale(uint64_t q, int p, int precision) {
    if (!q) return 0.0;
    if (p <= (precision == 53 ? 22 : 10) && q <= (UINT64_C(1) << precision)) {
        double scale = 1.0;
        for (int i = 0; i < p; i++) scale *= 10.0;
        return precision == 53 ? (double)q / scale : (float)q / (float)scale;
    }

    // Keep at least two guard bits. Successive integer divisions compute
    // floor(q * 2^k / 5^p), retaining discarded remainders for tie breaking.
    int offset = (3 * p + 56 + 31) / 32;
    tn_math_uint n = {0};
    n.word[offset] = (uint32_t)q;
    n.word[offset + 1] = (uint32_t)(q >> 32);
    n.used = offset + 1 + (q >> 32 != 0);
    int sticky = 0;
    for (int i = 0; i < p; i++) {
        uint64_t rem = 0;
        for (int j = n.used - 1; j >= 0; j--) {
            uint64_t v = (rem << 32) | n.word[j];
            n.word[j] = (uint32_t)(v / 5);
            rem = v % 5;
        }
        sticky |= rem != 0;
        if (!n.word[n.used - 1]) n.used--;
    }
    int k = offset * 32 + p;
    int shift = tn_math_bits(&n) - precision;
    int subnormal = k - (precision == 53 ? 1074 : 149);
    if (shift < subnormal) shift = subnormal;
    int half;
    uint64_t m = tn_math_split(&n, shift, &half, &sticky);
    if (half && (sticky || (m & 1))) m++;
    return ldexp((double)m, shift - k);
}

static double tn_math_round(double x, size_t places, int mode, int precision) {
    if (!isfinite(x) || x == 0.0 || places >= (precision == 53 ? 324u : 46u)) return x;
    int p = (int)places;
    int exponent;
    double fraction = frexp(fabs(x), &exponent);
    int shift = precision - exponent - p;
    if (shift <= 0) return x; // x * 10^p is already integral.
    uint64_t m = (uint64_t)ldexp(fraction, precision);
    tn_math_uint n = {{(uint32_t)m, (uint32_t)(m >> 32)}, 1 + (m >> 32 != 0)};
    for (int i = 0; i < p; i++) {
        uint64_t carry = 0;
        for (int j = 0; j < n.used; j++) {
            uint64_t v = 5 * (uint64_t)n.word[j] + carry;
            n.word[j] = (uint32_t)v;
            carry = v >> 32;
        }
        if (carry) n.word[n.used++] = (uint32_t)carry;
    }
    // Beyond this magnitude even a directed step rounds back to x.
    if (tn_math_bits(&n) - shift > precision + 1) return x;
    int half, sticky = 0;
    uint64_t q = tn_math_split(&n, shift, &half, &sticky);
    if (!half && !sticky) return x;
    switch (mode) {
        case 0: q += half && (sticky || (q & 1)); break; // HalfEven
        case 1: q += half; break;                        // HalfAwayFromZero
        case 2: q += x < 0; break;                       // Floor
        case 3: q += x > 0; break;                       // Ceil
        case 4: break;                                   // Trunc
    }
    return copysign(tn_math_unscale(q, p, precision), x);
}

double tn_math_round64(double x, size_t places, int32_t mode) {
    return tn_math_round(x, places, mode, 53);
}

float tn_math_round32(float x, size_t places, int32_t mode) {
    return (float)tn_math_round(x, places, mode, 24);
}

double tn_math_pow_f64(double base, double exponent) { return pow(base, exponent); }
float tn_math_pow_f32(float base, float exponent) { return powf(base, exponent); }
double tn_math_cbrt_f64(double value) { return cbrt(value); }
float tn_math_cbrt_f32(float value) { return cbrtf(value); }

double tn_math_exp_f64(double value) { return exp(value); }
float tn_math_exp_f32(float value) { return expf(value); }
double tn_math_exp2_f64(double value) { return exp2(value); }
float tn_math_exp2_f32(float value) { return exp2f(value); }

double tn_math_ln_f64(double value) { return log(value); }
float tn_math_ln_f32(float value) { return logf(value); }
double tn_math_log2_f64(double value) { return log2(value); }
float tn_math_log2_f32(float value) { return log2f(value); }
double tn_math_log10_f64(double value) { return log10(value); }
float tn_math_log10_f32(float value) { return log10f(value); }

double tn_math_asin_f64(double value) { return asin(value); }
float tn_math_asin_f32(float value) { return asinf(value); }
double tn_math_acos_f64(double value) { return acos(value); }
float tn_math_acos_f32(float value) { return acosf(value); }
double tn_math_atan_f64(double value) { return atan(value); }
float tn_math_atan_f32(float value) { return atanf(value); }
double tn_math_atan2_f64(double y, double x) { return atan2(y, x); }
float tn_math_atan2_f32(float y, float x) { return atan2f(y, x); }

double tn_math_hypot_f64(double x, double y) { return hypot(x, y); }
float tn_math_hypot_f32(float x, float y) { return hypotf(x, y); }

double tn_math_copysign_f64(double magnitude, double sign) { return copysign(magnitude, sign); }
float tn_math_copysign_f32(float magnitude, float sign) { return copysignf(magnitude, sign); }

double tn_math_fma_f64(double x, double y, double addend) { return fma(x, y, addend); }
float tn_math_fma_f32(float x, float y, float addend) { return fmaf(x, y, addend); }

// std.math passes a zero-extended 8, 16, 32 or 64 bit pattern.
uint32_t tn_math_popcount(uint64_t bits) { return (uint32_t)__builtin_popcountll(bits); }
uint32_t tn_math_clz(uint64_t bits) { return bits ? (uint32_t)__builtin_clzll(bits) : 64; }
uint32_t tn_math_ctz(uint64_t bits) { return bits ? (uint32_t)__builtin_ctzll(bits) : 64; }

uint64_t tn_math_reverse(uint64_t bits, uint32_t width) {
    return __builtin_bitreverse64(bits) >> (64 - width);
}

uint64_t tn_math_swap(uint64_t bits, uint32_t width) {
    return __builtin_bswap64(bits) >> (64 - width);
}

uint64_t tn_math_rotate(uint64_t bits, uint32_t width, uint32_t count) {
    unsigned shift = count & (width - 1);
    if (!shift) return bits;
    // The caller narrows to the original width, discarding all high bits.
    return (bits << shift) | (bits >> (width - shift));
}
