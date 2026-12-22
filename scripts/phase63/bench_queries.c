/* clang -std=gnu11 -O2 -ffp-contract=off scripts/phase63/bench_queries.c -o bench_queries
 * bench_queries [iterations]  (0 runs correctness checks only)
 * Time a single query on an already encoded column. Both paths check CRC
 * once per call. Materialization reuses an allocated destination, excluding
 * allocator and sizing costs. Packing and correctness checks are untimed.
 * Report median of five batches, alternating which path runs first. */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE 1
#endif
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#endif

#include "../../crates/runtime-c/src/archive_prefix.inc"
#include "../../third_party/zlib/inflate.inc"
#include "../../crates/runtime-c/src/archive.c"
#include "../../crates/runtime-c/src/zip_fs.c"
#include "../../crates/runtime-c/src/zip.c"
#include "../../crates/runtime-c/src/fastlanes.c"
#include "../../crates/runtime-c/src/alp.c"
#include "../../crates/runtime-c/src/columns.c"
#include "../../crates/runtime-c/src/fsst.c"

#define PTR(x) ((uintptr_t)(x))
#define CHECK(x) do { if (!(x)) { fprintf(stderr, "line %d: %s\n", __LINE__, #x); exit(1); } } while (0)
enum { ROWS = 262144, REPEATS = 5 };
static volatile uint64_t sink;

typedef struct {
    int kind;
    size_t count, len;
    uint8_t *wire;
    void *decoded;
    uint64_t needle;
} column;

static column pack(int kind, const void *data, size_t n, const void *needle) {
    column col = {kind, n, 0, NULL, NULL, 0};
    memcpy(&col.needle, needle, 8);
    CHECK(!tn_column_pack(kind, PTR(data), n, UINT64_MAX, 1024, 0, 0, PTR(&col.len)));
    col.wire = malloc(col.len + 1);
    col.decoded = malloc(n * 8 + 8);
    CHECK(col.wire && col.decoded);
    CHECK(!tn_column_pack(kind, PTR(data), n, col.len, 1024,
                          PTR(col.wire), col.len, PTR(&col.len)));
    return col;
}

static void release(column *col) {
    free(col->wire);
    free(col->decoded);
}

static int direct(const column *col, int sum, uint64_t *answer) {
    return tn_column_query(col->kind, PTR(col->wire), col->len, col->count * 8,
                           col->kind == TN_COLUMN_INT ? TN_FL_WORK : TN_ALP_WORK,
                           sum ? 0 : PTR(&col->needle), PTR(answer));
}

static int materialize(const column *col, int sum, uint64_t *answer) {
    size_t n = 0;
    int rc = tn_column_unpack(col->kind, PTR(col->wire), col->len, col->count * 8,
                              1024, PTR(col->decoded), col->count, PTR(&n));
    if (rc) return rc;
    uint64_t hits = 0;
    if (col->kind == TN_COLUMN_INT) {
        int64_t needle, total = 0;
        memcpy(&needle, &col->needle, 8);
        const int64_t *values = col->decoded;
        for (size_t i = 0; i < n; ++i) {
            int64_t v = values[i];
            if (!sum) hits += v == needle;
            else {
                if ((v < 0 && total < INT64_MIN - v) || (v > 0 && total > INT64_MAX - v))
                    return TN_COLUMN_OVERFLOW;
                total += v;
            }
        }
        if (sum) memcpy(answer, &total, 8);
    } else {
        double needle, total = 0.0;
        memcpy(&needle, &col->needle, 8);
        const double *values = col->decoded;
        for (size_t i = 0; i < n; ++i) {
            if (sum) total += values[i];
            else hits += values[i] == needle;
        }
        if (sum) memcpy(answer, &total, 8);
    }
    if (!sum) *answer = hits;
    return 0;
}

static void compare(const column *col) {
    for (int sum = 0; sum <= 1; ++sum) {
        uint64_t ref = 42, got = 42;
        int code = materialize(col, sum, &ref);
        CHECK(direct(col, sum, &got) == code && got == ref);
    }
}

static void invalid(column *col, int expected) {
    /* Exercise structural validation independently of wire integrity. */
    tn_archive_le32(col->wire + 16, tn_column_crc(col->wire, col->len));
    uint64_t got = 42;
    CHECK(materialize(col, 0, &got) == expected);
    CHECK(direct(col, 0, &got) == expected && got == 42);
    CHECK(direct(col, 1, &got) == expected && got == 42);
}

static void checks(void) {
    int64_t a[2051] = {0};
    double b[2051] = {0};
    for (unsigned width = 0; width <= 64; ++width) {
        uint64_t mask = width ? UINT64_MAX >> (64-width) : 0;
        for (unsigned i = 0; i < 2051; ++i) {
            uint64_t offset = (UINT64_C(11400714819323198485) * i) & mask;
            if (i % 1024 == 0) offset = 0;
            if (i % 1024 == 1) offset = mask;
            a[i] = width == 64 ? (int64_t)(offset ^ (UINT64_C(1) << 63)) : (int64_t)offset;
            b[i] = (double)((int)(offset % 8192) - 4096) / 100.0;
        }
        column integers = pack(1, a, 2051, a+1);
        CHECK(integers.wire[28] == width);
        compare(&integers);
        release(&integers);
        b[0] = -0.0;
        b[1023] = 1e100;
        b[1024] = -1e100;
        b[1025] = 0.25;
        column floats = pack(2, b, 2051, b+1025);
        compare(&floats);
        release(&floats);
    }
    for (int kind = 1; kind <= 2; ++kind) {
        column col = pack(kind, a, 0, a);
        compare(&col);
        col.wire[col.len++] = 1;
        invalid(&col, ARCHIVE_FORMAT);
        release(&col);
    }
    /* Constant runs: exact endpoints, overflow and a cross-block reset. */
    for (unsigned i = 0; i < 1024; ++i) a[i] = INT64_MIN / 1024;
    a[1024] = -1;
    a[1025] = 1;
    for (unsigned n = 1024; n <= 1026; ++n) {
        column run = pack(1, a, n, a);
        compare(&run);
        release(&run);
    }
    int64_t extremes[] = {INT64_MIN, INT64_MAX};
    for (unsigned j = 0; j < 2; ++j) {
        int64_t twice[] = {extremes[j], extremes[j]};
        for (unsigned n = 1; n <= 2; ++n) {
            column run = pack(1, twice, n, twice);
            compare(&run);
            release(&run);
        }
    }
    for (unsigned i = 0; i < 1024; ++i) b[i] = 0.1;
    column decimals = pack(2, b, 1024, b);
    compare(&decimals); /* Reassociation to 1024 * 0.1 changes rounding. */
    release(&decimals);
    int64_t overflow[] = {INT64_MIN, -1, 1};
    column col = pack(1, overflow, 3, overflow);
    compare(&col);
    col.wire[col.len++] = 0;
    invalid(&col, ARCHIVE_FORMAT); /* Malformed input takes precedence. */
    release(&col);

    int64_t bits[] = {0, 1};
    col = pack(1, bits, 2, bits);
    col.wire[29] |= 2; /* nonzero padding */
    invalid(&col, ARCHIVE_FORMAT);
    col.wire[29] = 0;
    col.wire[37] = 0; /* nonminimal width */
    invalid(&col, ARCHIVE_FORMAT);
    col.wire[28] = 65;
    invalid(&col, ARCHIVE_FORMAT);
    col.wire[28] = 64;
    invalid(&col, ARCHIVE_TRUNCATED);
    release(&col);

    double exceptional[] = {-0.0, -0.0};
    col = pack(2, exceptional, 2, exceptional);
    compare(&col);
    CHECK(col.wire[22] == 2);
    col.wire[35] = 0; /* duplicate exception position */
    invalid(&col, ARCHIVE_FORMAT);
    col.wire[20] = 19;
    invalid(&col, ARCHIVE_FORMAT);
    release(&col);
}

static uint64_t ticks(void) {
#ifdef _WIN32
    LARGE_INTEGER t;
    CHECK(QueryPerformanceCounter(&t));
    return (uint64_t)t.QuadPart;
#else
    struct timespec t;
    CHECK(clock_gettime(CLOCK_MONOTONIC, &t) == 0);
    return (uint64_t)t.tv_sec * 1000000000 + t.tv_nsec;
#endif
}

/* Identical 16-byte rows with either of two final symbols. Decode into
 * reusable contiguous storage so the baseline pays no per-row malloc. */
static int strings(const column *col, int use_direct, uint64_t *answer) {
    const char needle[] = "categoryfirst___";
    uintptr_t table;
    size_t rows, matches = 0;
    if (use_direct) {
        int rc = tn_archive_fsst_count(PTR(col->wire), col->len, ROWS*16, 4096, ROWS,
                                       16, PTR(needle), 16, PTR(&matches));
        if (rc) return rc;
    } else {
        CHECK(!tn_archive_fsst_parse(PTR(col->wire), col->len, ROWS*16, UINT64_MAX,
                                     ROWS, 16, PTR(&table), PTR(&rows)));
        CHECK(rows == ROWS);
        uint8_t *p = col->decoded;
        for (size_t i = 0; i < rows; ++i) {
            size_t n;
            CHECK(!tn_archive_fsst_decode(table, PTR(col->wire), col->len,
                                          PTR(p+16*i), 16, PTR(&n)) && n == 16);
        }
        tn_archive_fsst_close(table);
        for (size_t i = 0; i < rows; ++i) matches += !memcmp(p+16*i, needle, 16);
    }
    *answer = matches;
    return 0;
}

static column string_column(void) {
    column col = {.count = ROWS, .len = TN_FS_BASE + 24 + 6 * ROWS + 4};
    uint8_t *p = col.wire = calloc(col.len, 1);
    col.decoded = malloc(16 * ROWS);
    CHECK(p && col.decoded);
    memcpy(p, "TFS1", 4);
    tn_archive_le32(p + 4, ROWS);
    p[8] = 1;
    p[9] = p[24] = 3;
    tn_archive_le32(p + 12, 20190218);
    memcpy(p + TN_FS_BASE, "categoryfirst___second__", 24);
    for (size_t i = 0; i < ROWS; ++i) {
        uint8_t *row = p + TN_FS_BASE + 24 + 6*i;
        row[0] = 2;
        row[5] = 1 + (i & 1);
    }
    tn_archive_le32(p + col.len-4, (uint32_t)crc32(0, p, (uInt)(col.len-4)));
    uint64_t hits;
    CHECK(!strings(&col, 0, &hits) && hits == ROWS/2);
    CHECK(!strings(&col, 1, &hits) && hits == ROWS/2);
    return col;
}

static double batch(const column *col, int sum, int use_direct, unsigned iterations) {
    double ns = 1.0;
#ifdef _WIN32
    LARGE_INTEGER freq;
    CHECK(QueryPerformanceFrequency(&freq));
    ns = 1e9 / (double)freq.QuadPart;
#endif
    uint64_t start = ticks();
    for (unsigned i = 0; i < iterations; ++i) {
        uint64_t answer;
        int rc = !col->kind ? strings(col, use_direct, &answer) :
                 use_direct ? direct(col, sum, &answer) : materialize(col, sum, &answer);
        CHECK(!rc);
        sink ^= answer;
    }
    return (ticks() - start) * ns / iterations;
}

static int ascending(const void *a, const void *b) {
    double x = *(const double *)a, y = *(const double *)b;
    return (x > y) - (x < y);
}

static void measure(column *col, const char *name, unsigned iterations) {
    if (col->kind) compare(col);
    for (int sum = 0; sum <= !!col->kind; ++sum) {
        double times[2][REPEATS];
        for (unsigned j = 0; j < REPEATS; ++j) {
            int first = j % 2;
            times[first][j] = batch(col, sum, first, iterations);
            times[!first][j] = batch(col, sum, !first, iterations);
        }
        for (int i = 0; i < 2; ++i) qsort(times[i], REPEATS, sizeof(double), ascending);
        double full = times[0][REPEATS/2], query = times[1][REPEATS/2];
        printf("%s,%s,%zu,%zu,%u,%.0f,%.0f,%.3f\n", name, sum ? "sum" : "count",
               col->count, col->len, iterations, full, query, full/query);
    }
    release(col);
}

int main(int argc, char **argv) {
    unsigned iterations = 10;
    if (argc > 1) {
        char *end;
        unsigned long n = strtoul(argv[1], &end, 10);
        if (!*argv[1] || *end || n > 10000) return 2;
        iterations = (unsigned)n;
    }
    checks();
    if (!iterations) { puts("ok"); return 0; }
    int64_t *a = malloc(ROWS * sizeof(*a));
    double *b = malloc(ROWS * sizeof(*b));
    CHECK(a && b);
    puts("dataset,query,rows,encoded_bytes,iterations,materialized_ns,direct_ns,speedup");
    for (int constant = 0; constant < 2; ++constant) {
        for (int i = 0; i < ROWS; ++i) {
            a[i] = constant ? (i / 1024) % 4 : ((i * 73) % 1024) - 512;
            b[i] = constant ? 12.5 : 10.0 + (i % 32) * 0.125;
        }
        column ints = pack(1, a, ROWS, a+7);
        measure(&ints, constant ? "i64_constant_blocks" : "i64_10bit", iterations);
        column floats = pack(2, b, ROWS, b+7);
        measure(&floats, constant ? "f64_constant_blocks" : "f64_prices", iterations);
    }
    column rows = string_column();
    measure(&rows, "fsst", iterations);
    free(a);
    free(b);
    return 0;
}
