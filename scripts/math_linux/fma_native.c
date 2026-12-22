// Exercise hardware and libm independently, with inputs read at runtime.
#include <float.h>
#include <immintrin.h>
#include <math.h>
#include <stdio.h>

int main(void) {
    volatile float f = FLT_MAX;
    volatile double d = DBL_MAX;
    volatile float overflow = f * 2.0f;
    if (!isinf(overflow)) return 1;
    __m128 sf = _mm_set_ss(f);
    __m128d sd = _mm_set_sd(d);
    float x = _mm_cvtss_f32(_mm_fmsub_ss(sf, _mm_set_ss(2.0f), sf));
    double y = _mm_cvtsd_f64(_mm_fmsub_sd(sd, _mm_set_sd(2.0), sd));
    if (x != f || y != d) {
        fprintf(stderr, "hardware FMA mismatch: %.9g %.17g\n", x, y);
        return 2;
    }
    float (*volatile single)(float, float, float) = fmaf;
    double (*volatile pair)(double, double, double) = fma;
    if (single(f, 2.0f, -f) != f || pair(d, 2.0, -d) != d) {
        fputs("libm FMA mismatch after overflow\n", stderr);
        return 3;
    }
    puts("hardware and libm FMA passed");
    return 0;
}
