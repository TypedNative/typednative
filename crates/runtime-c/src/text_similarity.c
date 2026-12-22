/* std.text similarity. Linked with unicode.c only for reachable tn_uc_* calls.
   The inputs are borrowed valid UTF-8 spans. All scratch storage is local to
   this call. A negative result reports allocation failure to the stdlib. */
#include <stdlib.h>
#include <stdint.h>
#include <string.h>

static void *ts_alloc(size_t n, size_t size) {
    return n > SIZE_MAX / size ? NULL : calloc(n ? n : 1, size);
}

static size_t ts_decode(const uint8_t *s, size_t n, uint32_t *out) {
    size_t size = 0;
    for (size_t at = 0; at < n;) {
        uint32_t c = s[at++];
        if (c >= 128) {
            unsigned extra = c < 224 ? 1 : c < 240 ? 2 : 3;
            c &= 63u >> extra;
            while (extra--) c = (c << 6) | (s[at++] & 63u);
        }
        out[size++] = c;
    }
    return size;
}

static int ts_cmp(const void *a, const void *b) {
    uint64_t x = *(const uint64_t *)a, y = *(const uint64_t *)b;
    return (x > y) - (x < y);
}

static size_t ts_unique(uint64_t *keys, size_t n) {
    qsort(keys, n, sizeof(*keys), ts_cmp);
    size_t count = 0;
    for (size_t i = 0; i < n; ++i)
        if (!count || keys[i] != keys[count-1]) keys[count++] = keys[i];
    return count;
}

static size_t ts_lower(const uint64_t *keys, size_t n, uint64_t key) {
    size_t lo = 0;
    while (lo < n) {
        size_t mid = lo + (n - lo) / 2;
        if (keys[mid] < key) lo = mid + 1;
        else n = mid;
    }
    return lo;
}

/* Two spaces before each word and one after. Each scalar fits in 21 bits.
   Non-alphanumeric input delimits words; there are at most n+1 trigrams. */
static size_t ts_grams(const uint32_t *s, size_t n, uint64_t *out) {
    uint64_t a = 32, b = 32;
    size_t count = 0;
    for (size_t i = 0; i <= n; ++i) {
        uint32_t c = i < n ? s[i] : 32;
        int64_t gc = tn_uc_general_category(c);
        if (gc < 5 || (gc >= 8 && gc <= 10)) {
            c = (uint32_t)tn_uc_map(c, 1);
            out[count++] = (a << 42) | (b << 21) | c;
            a = b;
            b = c;
        } else if (b != 32) {
            out[count++] = (a << 42) | (b << 21) | 32;
            a = b = 32;
        }
    }
    return count;
}

static double ts_jaccard(const uint64_t *a, size_t n, const uint64_t *b, size_t m) {
    size_t i = 0, j = 0, common = 0;
    while (i < n && j < m) {
        if (a[i] == b[j]) { ++i; ++j; ++common; }
        else if (a[i] < b[j]) ++i;
        else ++j;
    }
    return common ? (double)common / (n + m - common) : 0;
}

/* Score contiguous extents in the original order. Compress duplicate keys
   to dense IDs so each candidate can update its union without re-sorting. */
static double ts_extent(const uint64_t *a, size_t n, const uint64_t *b, size_t m, int strict) {
    if (!n || !m) return 0;
    uint64_t *keys = ts_alloc(m, sizeof(*keys));
    size_t *ids = ts_alloc(m, sizeof(*ids)), *seen = ts_alloc(m, sizeof(*seen));
    uint8_t *hit = ts_alloc(m, 1);
    double best = -1;
    if (!keys || !ids || !seen || !hit) goto done;
    memcpy(keys, b, m * sizeof(*keys));
    size_t distinct = ts_unique(keys, m);
    for (size_t j = 0; j < distinct; ++j) {
        size_t pos = ts_lower(a, n, keys[j]);
        hit[j] = pos < n && a[pos] == keys[j];
    }
    for (size_t j = 0; j < m; ++j) ids[j] = ts_lower(keys, distinct, b[j]);
    best = 0;
    for (size_t i = 0; i < m && best < 1; ++i) {
        if (strict ? (b[i] >> 21) != ((32u << 21) | 32u) : !hit[ids[i]]) continue;
        size_t common = 0, total = n;
        for (size_t j = i; j < m; ++j) {
            size_t k = ids[j];
            if (seen[k] != i + 1) {
                seen[k] = i + 1;
                if (hit[k]) ++common;
                else ++total;
            }
            if (!strict || (b[j] & 0x1FFFFFu) == 32) {
                double score = (double)common / total;
                if (score > best) best = score;
            }
            if ((common == n && (!strict || (b[j] & 0x1FFFFFu) == 32)) || (double)n / total <= best) break;
        }
    }
done:
    free(keys); free(ids); free(seen); free(hit);
    return best;
}

static double ts_trigram(const uint32_t *a, size_t n, const uint32_t *b, size_t m, int mode) {
    uint64_t *x = ts_alloc(n+1, sizeof(*x)), *y = ts_alloc(m+1, sizeof(*y));
    double score = -1;
    if (x && y) {
        size_t nx = ts_unique(x, ts_grams(a, n, x)), ny = ts_grams(b, m, y);
        score = mode ? ts_extent(x, nx, y, ny, mode == 5) : ts_jaccard(x, nx, y, ts_unique(y, ny));
    }
    free(x); free(y);
    return score;
}

static size_t ts_min(size_t a, size_t b) { return a < b ? a : b; }

/* Bit-parallel Levenshtein. One bit per scalar in the shorter input,
   low word first. Limit the alphabet so masks plus two state vectors
   stay linear in m. A zero id denotes an all-zero mask for absent text.
   Larger alphabets and allocation failure use the rolling-row algorithm. */
struct ts_symbols {
    uint32_t key[128];
    uint8_t id[128];
};

static unsigned ts_slot(const struct ts_symbols *table, uint32_t c) {
    unsigned slot = (c * UINT32_C(2654435769)) >> 25;
    while (table->id[slot] && table->key[slot] != c)
        slot = (slot + 1) & 127;
    return slot;
}

static size_t ts_bit_distance(const uint32_t *a, size_t n, const uint32_t *b, size_t m) {
    struct ts_symbols table = {0};
    unsigned count = 0;
    for (size_t j = 0; j < m; ++j) {
        unsigned slot = ts_slot(&table, b[j]);
        if (!table.id[slot]) {
            if (count == 64) return SIZE_MAX;
            table.key[slot] = b[j];
            table.id[slot] = (uint8_t)++count;
        }
    }

    size_t words = (m - 1) / 64 + 1;
    uint64_t local[67] = {0};
    uint64_t *masks = words == 1 ? local : ts_alloc(words, (count + 3) * sizeof(uint64_t));
    if (!masks) return SIZE_MAX;
    uint64_t *positive = masks + (count + 1) * words;
    uint64_t *negative = positive + words;
    for (size_t j = 0; j < m; ++j) {
        unsigned id = table.id[ts_slot(&table, b[j])];
        masks[id * words + j / 64] |= UINT64_C(1) << (j % 64);
    }
    for (size_t w = 0; w < words; ++w) positive[w] = UINT64_MAX;

    size_t distance = m;
    uint64_t last = UINT64_C(1) << ((m - 1) % 64);
    for (size_t i = 0; i < n; ++i) {
        const uint64_t *eq = masks + table.id[ts_slot(&table, a[i])] * words;
        // Myers' vertical and horizontal differences. Propagate the
        // addition carry separately from the two horizontal shifts.
        uint64_t carry = 0, plus = 1, minus = 0;
        for (size_t w = 0; w < words; ++w) {
            uint64_t p = positive[w], v = negative[w], e = eq[w];
            uint64_t sum = (e & p) + p;
            uint64_t total = sum + carry;
            carry = (sum < p) | (total < sum);
            uint64_t xh = (total ^ p) | e;
            uint64_t ph = v | ~(xh | p), mh = p & xh;
            if (w + 1 == words) {
                distance += (ph & last) != 0;
                distance -= (mh & last) != 0;
            }
            uint64_t shifted_p = (ph << 1) | plus, shifted_m = (mh << 1) | minus;
            plus = ph >> 63;
            minus = mh >> 63;
            positive[w] = shifted_m | ~((e | v) | shifted_p);
            negative[w] = shifted_p & (e | v);
        }
    }
    if (masks != local) free(masks);
    return distance;
}

/* Two rolling rows for Levenshtein. For unrestricted Damerau retain only
   the row preceding the last occurrence of each relevant scalar. */
static double ts_edit(const uint32_t *a, size_t n, const uint32_t *b, size_t m, int transpose) {
    if (n < m) return ts_edit(b, m, a, n, transpose);
    size_t length = n;
    while (m && a[n-1] == b[m-1]) { --n; --m; }
    while (m && *a == *b) { ++a; ++b; --n; --m; }
    if (!m) return length ? 1.0 - (double)n / length : 1;
    if (!transpose && m >= 16) {
        size_t distance = ts_bit_distance(a, n, b, m);
        if (distance != SIZE_MAX) return 1.0 - (double)distance / length;
    }
    size_t *prev = ts_alloc(m+1, sizeof(size_t)), *row = ts_alloc(m+1, sizeof(size_t));
    size_t *last = NULL, **saved = NULL, *ids = NULL, distinct = 0;
    uint64_t *alphabet = NULL;
    double score = -1;
    if (!prev || !row) goto done;
    if (transpose) {
        alphabet = ts_alloc(m, sizeof(*alphabet));
        ids = ts_alloc(m, sizeof(*ids));
        if (!alphabet || !ids) goto done;
        for (size_t j = 0; j < m; ++j) alphabet[j] = b[j];
        distinct = ts_unique(alphabet, m);
        last = ts_alloc(distinct, sizeof(*last));
        saved = ts_alloc(distinct, sizeof(*saved));
        if (!last || !saved) goto done;
        for (size_t j = 0; j < m; ++j) ids[j] = ts_lower(alphabet, distinct, b[j]);
    }
    for (size_t j = 0; j <= m; ++j) prev[j] = j;
    for (size_t i = 1; i <= n; ++i) {
        size_t match = 0;
        row[0] = i;
        for (size_t j = 1; j <= m; ++j) {
            int different = a[i-1] != b[j-1];
            size_t d = ts_min(prev[j-1] + different, 1 + ts_min(prev[j], row[j-1]));
            if (transpose && match && last[ids[j-1]]) {
                size_t k = ids[j-1];
                d = ts_min(d, saved[k][match-1] + (i-last[k]-1) + (j-match));
            }
            row[j] = d;
            if (!different) match = j;
        }
        if (transpose && match) {
            size_t k = ids[match-1];
            if (!saved[k]) saved[k] = ts_alloc(m+1, sizeof(size_t));
            if (!saved[k]) goto done;
            last[k] = i;
            size_t *old = saved[k]; saved[k] = prev; prev = old;
        }
        size_t *tmp = prev; prev = row; row = tmp;
    }
    score = 1.0 - (double)prev[m] / length;
done:
    if (saved) for (size_t k = 0; k < distinct; ++k) free(saved[k]);
    free(prev); free(row); free(saved); free(last); free(ids); free(alphabet);
    return score;
}

static double ts_jaro(const uint32_t *a, size_t n, const uint32_t *b, size_t m) {
    if (n > m) return ts_jaro(b, m, a, n);
    if (!n) return m ? 0 : 1;
    uint8_t *used = ts_alloc(m, 1), *matched = ts_alloc(n, 1);
    if (!used || !matched) { free(used); free(matched); return -1; }
    size_t radius = m >= 2 ? m/2-1 : 0, hits = 0, diff = 0;
    for (size_t i = 0; i < n; ++i) {
        size_t start = i > radius ? i-radius : 0;
        size_t end = ts_min(m, i + radius + 1);
        for (size_t j = start; j < end; ++j) {
            if (!used[j] && a[i] == b[j]) {
                matched[i] = used[j] = 1;
                ++hits;
                break;
            }
        }
    }
    for (size_t i = 0, j = 0; i < n; ++i) if (matched[i]) {
        while (!used[j]) ++j;
        diff += a[i] != b[j++];
    }
    free(used); free(matched);
    if (!hits) return 0;
    double score = ((double)hits/n + (double)hits/m + 1.0 - 0.5*diff/hits)/3;
    size_t prefix = 0;
    while (prefix < n && prefix < 4 && a[prefix] == b[prefix]) ++prefix;
    return score > 0.7 ? score + 0.1 * prefix * (1-score) : score;
}

double tn_uc_similarity(const uint8_t *a, size_t n, const uint8_t *b, size_t m, int32_t mode) {
    if (mode >= 1 && mode <= 3 && n == m && (!n || !memcmp(a, b, n))) return 1;
    uint32_t *x = ts_alloc(n, sizeof(*x)), *y = ts_alloc(m, sizeof(*y));
    double score = -1;
    if (x && y) {
        size_t nx = ts_decode(a, n, x), ny = ts_decode(b, m, y);
        if (mode == 1 || mode == 2) score = ts_edit(x, nx, y, ny, mode == 2);
        else if (mode == 3) score = ts_jaro(x, nx, y, ny);
        else score = ts_trigram(x, nx, y, ny, mode);
    }
    free(x); free(y);
    return score;
}
