#include <math.h>
#include <locale.h>

// Caller supplies at least 128 bytes.
uint64_t tn_format_f64(void* buffer, double value) {
    char* out = buffer;
    if (isnan(value) || isinf(value)) {
        const char* word = isnan(value) ? "nan" : "inf";
        if (signbit(value)) {
            out[0] = '-';
            memcpy(out + 1, word, 3);
            return 4;
        }
        memcpy(out, word, 3);
        return 3;
    }

    // Seventeen significant decimal digits round-trip an IEEE 754 binary64.
    int n = snprintf(out, 128, "%.17g", value);
    if (n <= 0 || n > 128 - 3) return 0;
    const char* decimal_point = localeconv()->decimal_point;
    char* decimal = strstr(out, decimal_point);
    if (decimal) {
        size_t length = strlen(decimal_point);
        *decimal = '.';
        memmove(decimal + 1, decimal + length, strlen(decimal + length) + 1);
        n -= (int)length - 1;
    } else if (!strchr(out, 'e')) {
        // TOML distinguishes integral floats (including -0.0) from integers.
        out[n++] = '.';
        out[n++] = '0';
    }
    return (uint64_t)n;
}

// Fixed decimal digits for std.locale. Keep the sign and digits only.
// The caller inserts its own separators, even under a different LC_NUMERIC.
// 309 integral digits cover every finite binary64, plus sign and 18 decimals.
size_t tn_locale_fixed(void *buffer, double value, size_t precision) {
    if (precision > 18 || !isfinite(value)) return 0;
    char *out = buffer;
    int n = snprintf(out, 384, "%.*f", (int)precision, value);
    if (n <= 0 || n >= 384) return 0;
    if (!precision) return (size_t)n;
    size_t at = out[0] == '-' ? 1 : 0;
    while (at < (size_t)n && out[at] >= '0' && out[at] <= '9') ++at;
    if (at >= (size_t)n - precision) return 0;
    memmove(out + at, out + n - precision, precision);
    return at + precision;
}
