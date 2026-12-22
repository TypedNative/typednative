/* Standalone D7 test: cc -std=c11 -O2 archive_limits.c -o archive_limits
 * No external zlib. Keep checks active even under -DNDEBUG. */
#include "../src/archive_prefix.inc"
#include "../../../third_party/zlib/inflate.inc"
#include "../src/archive.c"
#include <stdio.h>

#ifdef _WIN64
enum { ENC = 16512, DEC = 23664, WIN = 56432 };
#else
enum { ENC = 16536, DEC = 23696, WIN = 56464 };
#endif
_Static_assert(16384 + sizeof(tn_archive_state) == ENC, "encoder ABI changed");
_Static_assert(ENC + sizeof(struct inflate_state) == DEC, "inflate ABI changed");
_Static_assert(DEC + 32768 == WIN, "window budget changed");

#define CHECK(expr) do { if (!(expr)) { \
    fprintf(stderr, "D7 line %d: %s\n", __LINE__, #expr); exit(1); \
} } while (0)

/* Independent gzip fixtures, including an empty member. */
static const uint8_t abc[] = {
    31,139,8,0,0,0,0,0,2,3,75,76,74,6,0,194,65,36,53,3,0,0,0
};
static const uint8_t empty_member[] = {
    31,139,8,0,0,0,0,0,2,3,3,0,0,0,0,0,0,0,0,0
};

typedef struct {
    uint8_t bytes[8192];
    size_t len;
} result;

static int run(int encode, const uint8_t *data, size_t len, size_t chunk,
               uint64_t limit, uint64_t memory, result *out) {
    out->len = 0;
    uintptr_t h = tn_archive_open(encode, limit, memory);
    CHECK((h != 0) == (memory >= (uint64_t)(encode ? ENC : DEC)));
    if (!h) return ARCHIVE_MEMORY_LIMIT;
    int rc;
    size_t pos = 0;
    do {
        uint8_t scratch[4128];
        size_t n = len - pos, used = SIZE_MAX, made = SIZE_MAX;
        if (n > chunk) n = chunk;
        rc = tn_archive_step(h, n ? (uintptr_t)(data + pos) : 0, n,
                             (uintptr_t)scratch, (uintptr_t)&used, (uintptr_t)&made);
        CHECK(used <= n && made <= sizeof scratch);
        CHECK(rc != ARCHIVE_MORE || used || made);
        CHECK(rc <= ARCHIVE_DONE || (!used && !made));
        CHECK(made <= sizeof out->bytes - out->len);
        CHECK(made <= limit - out->len);
        memcpy(out->bytes + out->len, scratch, made);
        out->len += made;
        pos += used;
    } while (rc == ARCHIVE_MORE);
    CHECK(rc != ARCHIVE_DONE || pos == len);
    tn_archive_close(h);
    return rc;
}

int main(void) {
    result wire, out;
    uint8_t raw[4129];
    memset(raw, 'x', sizeof raw);
    CHECK(run(1, NULL, 0, 4096, 23, ENC-1, &wire) == ARCHIVE_MEMORY_LIMIT);
    CHECK(run(0, empty_member, sizeof empty_member, 4096, 0, DEC-1, &out)
          == ARCHIVE_MEMORY_LIMIT);
    CHECK(run(1, NULL, 0, 4096, 22, ENC, &wire) == ARCHIVE_OUTPUT_LIMIT);
    CHECK(!wire.len);

    for (unsigned i = 0; i < 3; ++i) {
        uint64_t e = i == 2 ? UINT64_MAX : ENC + i;
        uint64_t d = i == 2 ? UINT64_MAX : DEC + i;
        uint64_t w = i == 2 ? UINT64_MAX : WIN + i;
        CHECK(run(1, NULL, 0, 4096, 23+i, e, &wire) == ARCHIVE_DONE);
        CHECK(wire.len == 23);
        CHECK(run(0, wire.bytes, wire.len, 4096, 0, d, &out) == ARCHIVE_DONE);
        CHECK(run(0, empty_member, sizeof empty_member, 1, 0, d, &out) == ARCHIVE_DONE);
        CHECK(run(0, abc, sizeof abc, 4096, 3, d, &out) == ARCHIVE_DONE);
        CHECK(out.len == 3 && !memcmp(out.bytes, "abc", 3));
        CHECK(run(0, abc, sizeof abc, 1, 3, w, &out) == ARCHIVE_DONE);
        CHECK(out.len == 3 && !memcmp(out.bytes, "abc", 3));
        for (size_t n = 4127; n <= sizeof raw; ++n) {
            CHECK(run(1, raw, n, 4096, UINT64_MAX, e, &wire) == ARCHIVE_DONE);
            CHECK(run(0, wire.bytes, wire.len, 4096, n-1, w, &out) == ARCHIVE_OUTPUT_LIMIT);
            CHECK(run(0, wire.bytes, wire.len, 4096, n, w, &out) == ARCHIVE_DONE);
            CHECK(out.len == n && !memcmp(out.bytes, raw, n));
            CHECK(run(0, wire.bytes, wire.len-1, 1, n, w, &out) == ARCHIVE_TRUNCATED);
            wire.bytes[wire.len-8] ^= 1;
            CHECK(run(0, wire.bytes, wire.len, 4096, n, w, &out) == ARCHIVE_INTEGRITY);
        }
    }

    /* Same member, different need for saved history. Both opens succeed. */
    for (int i = 0; i < 2; ++i) {
        uint64_t budget = i ? WIN-1 : DEC;
        CHECK(run(0, abc, sizeof abc, 4096, 3, budget, &out) == ARCHIVE_DONE);
        CHECK(run(0, abc, sizeof abc, 1, 3, budget, &out) == ARCHIVE_MEMORY_LIMIT);
        CHECK(!out.len);
    }
    puts("ok");
    return 0;
}
