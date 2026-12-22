/* Literal matching for std.text. In valid UTF-8 a valid needle cannot
   start on a continuation byte. Callers advance empty matches by scalar. */
#include <stdint.h>
#include <string.h>

size_t tn_text_find(const uint8_t *s, size_t n, const uint8_t *key, size_t k,
                    size_t start, int32_t reverse) {
    if (start > n || k > n - start) return SIZE_MAX;
    if (!k) return reverse ? n : start;
    if (reverse) {
        size_t i = n - k;
        for (;;) {
            if (s[i] == key[0] && !memcmp(s + i, key, k)) return i;
            if (i == start) break;
            --i;
        }
    } else {
        while (start <= n - k) {
            const uint8_t *p = memchr(s + start, key[0], n - k - start + 1);
            if (!p) break;
            if (k == 1 || !memcmp(p, key, k)) return (size_t)(p - s);
            start = (size_t)(p - s) + 1;
        }
    }
    return SIZE_MAX;
}
