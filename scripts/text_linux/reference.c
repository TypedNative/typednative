// Native conformance checks, independent of the TypedNative ABI and collector.
// The public API matrix runs separately against the same runtime sources.
#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include "unicode_text_generated.c"
#include "unicode_text.c"
#include "regex_unicode_generated.c"
#include "regex_names_generated.c"
#include "regex.c"
#include "tzdata_generated.c"
#include "tz.c"

static void fail(const char *test, int line) {
    fprintf(stderr, "%s:%d failed\n", test, line);
    exit(1);
}

// Length-prefixed binary fields allow embedded U+0000 and line breaks.
static size_t field(unsigned char *data, size_t capacity) {
    size_t n;
    if (scanf("%zu", &n) != 1 || getchar() != ':' || n > capacity ||
        fread(data, 1, n, stdin) != n) fail("invalid Unicode fixture", 0);
    return n;
}

// Exercise the ASCII vector loop and its tail at each alignment, with a
// non-ASCII stop byte. Compare the complete match and both captures.
static void captures(void) {
    int error;
    size_t pos, span[6];
    const uint8_t pattern[] = "^([a-z]+)([0-9]+)";
    void *rx = tn_regex_compile(pattern, sizeof(pattern) - 1, &error, &pos);
    if (!rx) fail("regex compile", error);
    // Capturing patterns deliberately bypass the single-class fast path.
    const uint8_t digits[] = "[0-9]+";
    rx_pattern *run = tn_regex_compile(digits, sizeof(digits) - 1, &error, &pos);
    if (!run || !run->repeat.ascii_range) fail("regex range dispatch", error);
    uint8_t data[160];
    for (int offset = 0; offset < 16; ++offset) {
        for (size_t n = 1; n <= 64; ++n) {
            uint8_t *s = data + offset;
            memset(s, 'a', n);
            memset(s + n, '3', n);
            s[n * 2] = 0xc3;
            s[n * 2 + 1] = 0xa9;
            if (tn_regex_find(run, s + n, n + 2, span) != 1 ||
                span[0] != 0 || span[1] != n)
                fail("regex range", offset * 64 + (int)n);
            if (tn_regex_find(rx, s, n * 2 + 2, span) != 1 ||
                span[0] != 0 || span[1] != 2 * n || span[2] != 0 ||
                span[3] != n || span[4] != n || span[5] != 2 * n)
                fail("regex capture", offset * 64 + (int)n);
        }
    }
    tn_regex_free(rx);
    tn_regex_free(run);
#ifdef TN_REGEX_SSE2
    puts("regex SSE2 ranges=1024 captures=1024");
#else
    puts("regex scalar ranges=1024 captures=1024");
#endif
}

static void unicode_cases(void) {
    int error;
    size_t pos, span[2];
    void *rx = tn_regex_compile((const uint8_t *)"\\X", 2, &error, &pos);
    if (!rx) fail("regex grapheme", error);
    unsigned char row[5][4096];
    size_t lengths[5];
    int line, mode, tests = 0, breaks[2] = {0, 0};
    while (scanf("%d %d", &line, &mode) == 2) {
        if (line == 0 && mode == 0) {
            if (getchar() != EOF || !tests || !breaks[0] || !breaks[1]) break;
            tn_regex_free(rx);
            printf("Unicode normalization=%d graphemes=%d words=%d\n", tests, breaks[0], breaks[1]);
            return;
        }
        if (mode == 0) {
            for (int i = 0; i < 5; ++i) lengths[i] = field(row[i], sizeof row[i]);
            for (int form = 0; form < 4; ++form) {
                for (int i = 0; i < 5; ++i) {
                    int wanted;
                    if (scanf("%d", &wanted) != 1 || wanted < 0 || wanted > 4)
                        fail("invalid normalization index", line);
                    void *out = tn_uxt_normalize(row[i], lengths[i], form);
                    if (!out || tn_uxt_normalized_len(out) != lengths[wanted] ||
                        memcmp(tn_uxt_normalized_bytes(out), row[wanted], lengths[wanted]))
                        fail("NormalizationTest.txt", line);
                    tn_uxt_normalized_free(out);
                    ++tests;
                }
            }
        } else if (mode == 1 || mode == 2) {
            size_t n = field(row[0], sizeof row[0]), start = 0, expected;
            void *scan = mode == 1 ? tn_regex_scan_open(rx) : NULL;
            if (mode == 1 && !scan) fail("regex cursor", line);
            do {
                if (scanf("%zu", &expected) != 1 || start != expected)
                    fail(mode == 1 ? "GraphemeBreakTest.txt" : "WordBreakTest.txt", line);
                if (start == n) break;
                int32_t lexical;
                size_t next = mode == 1 ? tn_uxt_next_grapheme(row[0], n, start)
                    : tn_uxt_next_word(row[0], n, start, &lexical);
                if (next <= start || next > n) fail("invalid boundary", line);
                if (scan && (tn_regex_scan_next(scan, row[0], n, span) != 1 ||
                             span[0] != start || span[1] != next))
                    fail("regex grapheme boundary", line);
                start = next;
            } while (1);
            if (scan) {
                if (tn_regex_scan_next(scan, row[0], n, span) != 0)
                    fail("regex grapheme end", line);
                tn_regex_scan_close(scan);
            }
            ++breaks[mode - 1];
        } else break;
    }
    fail("incomplete Unicode fixture", 0);
}

static void check_offset(int id, time_t t) {
    struct tm local;
    if (!localtime_r(&t, &local)) fail("localtime_r", id);
    int64_t actual = tn_tz_offset_at(id, t);
    if (actual != local.tm_gmtoff) {
        fprintf(stderr, "%s at %lld: runtime=%lld zic=%ld\n",
                tn_tzdata_zone_names[id], (long long)t, (long long)actual, local.tm_gmtoff);
        exit(1);
    }
}

static void zones(void) {
    int checks = 0;
    for (int id = 0; id < tn_tzdata_zone_count; ++id) {
        const char *name = tn_tzdata_zone_names[id];
        if (access(name, R_OK) || setenv("TZ", name, 1)) fail(name, id);
        tzset();
        const int32_t *zone = tn_tzdata_zones[id];
        for (int j = 0; j < zone[2]; ++j) {
            time_t t = tn_tzdata_times[zone[1] + j];
            check_offset(id, t - 1);
            check_offset(id, t);
            checks += 2;
        }
        // Sample constant zones, historical gaps and extrapolated rules past 2038.
        for (int year = 1850; year <= 2060; ++year) {
            for (int month = 1; month <= 12; ++month) {
                struct tm utc = {.tm_year = year - 1900, .tm_mon = month - 1, .tm_mday = 15};
                check_offset(id, timegm(&utc));
                ++checks;
            }
        }
    }
    printf("tzdb=%s zones=%d offsets=%d\n", tn_tzdata_version, tn_tzdata_zone_count, checks);
}

int main(void) {
    captures();
    unicode_cases();
    zones();
    return 0;
}
