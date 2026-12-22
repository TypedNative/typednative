#include <limits.h>
/* Gzip, raw DEFLATE or zlib, one stream only. Preceded by archive_prefix.inc and inflate.inc.
 * Both APIs charge a fixed scratch allowance, sizeof(tn_archive_state)
 * and the requested payload of each inflate allocation. The window is
 * charged on first use. No reset or reuse, so charges are monotonic.
 * Output counts logical bytes, independent of result storage capacity. */
enum { ARCHIVE_INPUT = 4096, ARCHIVE_OUTPUT = 4128, ARCHIVE_FIXED = 16384,
       ARCHIVE_HASH_SLOTS = 1024 };
enum { ARCHIVE_MORE, ARCHIVE_DONE, ARCHIVE_FORMAT, ARCHIVE_TRUNCATED,
       ARCHIVE_INTEGRITY, ARCHIVE_OUTPUT_LIMIT, ARCHIVE_MEMORY_LIMIT };

/* Mode pairs use the low bit for encoding. Keep the original state size. */
enum { ARCHIVE_GZIP = 0, ARCHIVE_RAW = 2, ARCHIVE_ZLIB = 4 };

typedef struct {
    z_stream z;
    uint64_t remaining, memory;
    uint32_t checksum, size;
    int mode, started, ended;
} tn_archive_state;

uLong ZEXPORT crc32(uLong initial, const Bytef *data, uInt count) {
    if (!data) return 0;
    uint32_t crc = ~(uint32_t)initial;
    while (count--) crc = crc_table[(crc ^ *data++) & 255] ^ (crc >> 8);
    return ~crc;
}

/* ZIP checks the uncompressed entry, which may exceed zlib's uInt. */
static uint32_t tn_zip_crc(const unsigned char *data, size_t size) {
    uint32_t crc = 0;
    while (size) {
        uInt n = size > UINT_MAX ? UINT_MAX : (uInt)size;
        crc = (uint32_t)crc32(crc, data, n);
        data += n;
        size -= n;
    }
    return crc;
}

static voidpf tn_archive_alloc(voidpf opaque, uInt count, uInt width) {
    tn_archive_state *s = opaque;
    if (!width || count > SIZE_MAX / width || count > s->memory / width) return NULL;
    s->memory -= (uint64_t)count * width;
    return calloc(count, width);
}

static void tn_archive_free(voidpf opaque, voidpf p) {
    (void)opaque;
    free(p);
}

uintptr_t tn_archive_open(int32_t mode, uint64_t output, uint64_t memory) {
    if (mode < 0 || mode > ARCHIVE_ZLIB + 1) return 0;
    if (memory < ARCHIVE_FIXED + sizeof(tn_archive_state)) return 0;
    /* The two non-overlapping staging buffers belong to the codec. The
     * fixed allowance already covers both, including in the byte API. */
    tn_archive_state *s = calloc(1, sizeof *s + ARCHIVE_INPUT + ARCHIVE_OUTPUT);
    if (!s) return 0;
    s->remaining = output;
    s->memory = memory - ARCHIVE_FIXED - sizeof *s;
    s->mode = mode;
    int format = mode & ~1;
    if (format == ARCHIVE_ZLIB) s->checksum = 1; /* Adler-32 initial value */
    s->z.opaque = s;
    s->z.zalloc = tn_archive_alloc;
    s->z.zfree = tn_archive_free;
    /* Explicit windowBits selects one wrapper, never auto-detection. */
    int bits = format == ARCHIVE_RAW ? -15 : format == ARCHIVE_ZLIB ? 15 : 31;
    if (!(mode & 1) && inflateInit2(&s->z, bits) != Z_OK) {
        free(s);
        return 0;
    }
    return (uintptr_t)s;
}

uintptr_t tn_archive_scratch(uintptr_t handle, int32_t output) {
    tn_archive_state *s = (tn_archive_state *)handle;
    return (uintptr_t)((uint8_t *)(s + 1) + (output ? ARCHIVE_INPUT : 0));
}

void tn_archive_close(uintptr_t handle) {
    tn_archive_state *s = (tn_archive_state *)handle;
    if (!s) return;
    if (!(s->mode & 1)) inflateEnd(&s->z);
    free(s);
}

static void tn_archive_le32(uint8_t *p, uint32_t value) {
    for (int i = 0; i < 4; ++i) p[i] = (uint8_t)(value >> (8 * i));
}

/* RFC 1951. Each trial writes only to the caller's private scratch, capped
 * below the stored-block cost. A failed trial publishes no bytes. */
typedef struct {
    uint8_t *out;
    size_t at, cap;
    unsigned bits, pending;
} tn_archive_bits;

typedef uint16_t tn_archive_table[ARCHIVE_HASH_SLOTS];
_Static_assert((ARCHIVE_HASH_SLOTS & (ARCHIVE_HASH_SLOTS - 1)) == 0,
               "archive hash mask requires a power of two");
_Static_assert(ARCHIVE_INPUT + ARCHIVE_OUTPUT + sizeof(tn_archive_table) +
               sizeof(tn_archive_bits) <= ARCHIVE_FIXED,
               "archive scratch exceeds the fixed working budget");
_Static_assert(ARCHIVE_OUTPUT >= ARCHIVE_INPUT + 10 + 5,
               "archive scratch must fit header and full stored block");

static void tn_archive_put(tn_archive_bits *w, unsigned value, unsigned width) {
    /* At most seven pending bits plus ten new bits (distance <= 4095). */
    w->bits |= value << w->pending;
    w->pending += width;
    while (w->pending >= 8) {
        if (w->at < w->cap) w->out[w->at] = (uint8_t)w->bits;
        ++w->at;
        w->bits >>= 8;
        w->pending -= 8;
    }
}

/* Only Huffman codes are transmitted most-significant bit first. */
static void tn_archive_code(tn_archive_bits *w, unsigned code, unsigned width) {
    unsigned reversed = 0;
    for (unsigned i = 0; i < width; ++i) {
        reversed = (reversed << 1) | (code & 1);
        code >>= 1;
    }
    tn_archive_put(w, reversed, width);
}

static void tn_archive_symbol(tn_archive_bits *w, unsigned sym) {
    if (sym < 144) tn_archive_code(w, 48 + sym, 8);
    else if (sym < 256) tn_archive_code(w, 400 + sym - 144, 9);
    else if (sym < 280) tn_archive_code(w, sym - 256, 7);
    else tn_archive_code(w, 192 + sym - 280, 8);
}

static void tn_archive_match(tn_archive_bits *w, unsigned length, unsigned distance) {
    static const uint16_t lengths[] = {
        3,4,5,6,7,8,9,10,11,13,15,17,19,23,27,31,
        35,43,51,59,67,83,99,115,131,163,195,227,258
    };
    static const uint16_t distances[] = {
        1,2,3,4,5,7,9,13,17,25,33,49,65,97,129,193,
        257,385,513,769,1025,1537,2049,3073
    };
    unsigned l = 28, d = 23;
    while (lengths[l] > length) --l;
    while (distances[d] > distance) --d;
    tn_archive_symbol(w, 257 + l);
    if (l >= 8 && l < 28) tn_archive_put(w, length - lengths[l], l / 4 - 1);
    tn_archive_code(w, d, 5);
    if (d >= 4) tn_archive_put(w, distance - distances[d], d / 2 - 1);
}

/* One candidate per three-byte hash, positions biased by one. This 2 KiB
 * table fits the fixed 16 KiB allowance alongside the two scratch buffers.
 * Matches never borrow a previous input chunk. Overlap is legal in DEFLATE. */
static size_t tn_archive_fixed(const uint8_t *input, size_t n, uint8_t *out, size_t cap) {
    tn_archive_table last = {0};
    tn_archive_bits w = {out, 0, cap, 0, 0};
    tn_archive_put(&w, 2, 3); /* non-final, fixed Huffman */
    for (size_t i = 0; i < n;) {
        if (w.at >= cap) return 0;
        if (n - i >= 3) {
            unsigned hash = (input[i] * 251u + input[i+1] * 31u + input[i+2])
                            & (ARCHIVE_HASH_SLOTS - 1);
            unsigned seen = last[hash];
            last[hash] = (uint16_t)(i + 1);
            if (seen) {
                size_t prev = seen - 1;
                unsigned len = 0;
                while (len < 258 && i + len < n && input[prev + len] == input[i + len])
                    ++len;
                if (len >= 3) {
                    tn_archive_match(&w, len, (unsigned)(i - prev));
                    i += len;
                    continue;
                }
            }
        }
        tn_archive_symbol(&w, input[i++]);
    }
    tn_archive_symbol(&w, 256);
    /* A zero-length stored block restores byte alignment between steps. */
    tn_archive_put(&w, 0, 3);
    if (w.pending) tn_archive_put(&w, 0, 8 - w.pending);
    if (w.at > cap || cap - w.at < 4) return 0;
    tn_archive_le32(out + w.at, 0xffff0000u);
    return w.at + 4;
}

static int tn_archive_encode(tn_archive_state *s, const uint8_t *input, size_t n,
                             uint8_t *out, size_t *used, size_t *written) {
    static const uint8_t gzip_header[] = {31,139,8,0,0,0,0,0,0,255};
    static const uint8_t zlib_header[] = {0x78,0x01}; /* 32 KiB window, no dictionary */
    int format = s->mode & ~1;
    size_t prefix = 0, trailer = 0;
    const uint8_t *header = NULL;
    if (format == ARCHIVE_GZIP) {
        header = gzip_header;
        prefix = sizeof gzip_header;
        trailer = 8;
    } else if (format == ARCHIVE_ZLIB) {
        header = zlib_header;
        prefix = sizeof zlib_header;
        trailer = 4;
    }
    if (s->started) prefix = 0;
    if (s->remaining < prefix) return ARCHIVE_OUTPUT_LIMIT;
    uint64_t available = s->remaining - prefix;
    uint8_t *block = out + prefix;
    size_t size = 0;
    if (n >= 4) {
        size_t cap = n + 4;
        if (available < cap) cap = (size_t)available;
        size = tn_archive_fixed(input, n, block, cap);
    }
    if (!size) {
        /* Stored fallback also emits the final empty block and optional trailer. */
        size = 5 + (n ? n : trailer);
        if (size > available) return ARCHIVE_OUTPUT_LIMIT;
        block[0] = n == 0;
        tn_archive_le32(block + 1, (uint32_t)n | ((uint32_t)(65535 - n) << 16));
        if (n) {
            memcpy(block + 5, input, n);
        } else {
            if (format == ARCHIVE_GZIP) {
                tn_archive_le32(block + 5, s->checksum);
                tn_archive_le32(block + 9, s->size);
            } else if (format == ARCHIVE_ZLIB) {
                /* RFC 1950 stores Adler-32 in network byte order. */
                for (unsigned i = 0; i < 4; ++i)
                    block[5 + i] = (uint8_t)(s->checksum >> (24 - 8 * i));
            }
            s->ended = 1;
        }
    }
    if (prefix) memcpy(out, header, prefix);
    if (n && format == ARCHIVE_GZIP) {
        s->checksum = s->started ? (uint32_t)crc32(s->checksum, input, (uInt)n)
                                 : tn_zip_crc(input, n);
        s->size += (uint32_t)n;
    } else if (n && format == ARCHIVE_ZLIB) {
        s->checksum = (uint32_t)adler32(s->checksum, input, (uInt)n);
    }
    s->started = 1;
    size += prefix;
    s->remaining -= size;
    *used = n;
    *written = size;
    return n ? ARCHIVE_MORE : ARCHIVE_DONE;
}

/* n == 0 means confirmed EOF. At the cap, probe one private scratch byte
 * so a missing trailer cannot masquerade as successful completion. */
int32_t tn_archive_step(uintptr_t handle, uintptr_t src, size_t n, uintptr_t dst,
                        uintptr_t consumed, uintptr_t produced) {
    tn_archive_state *s = (tn_archive_state *)handle;
    size_t *used = (size_t *)consumed, *written = (size_t *)produced;
    *used = *written = 0;
    if (n > ARCHIVE_INPUT || (n && !src)) return ARCHIVE_FORMAT;
    if (s->ended) return n ? ARCHIVE_FORMAT : ARCHIVE_DONE;
    if (s->mode & 1)
        return tn_archive_encode(s, (const uint8_t *)src, n, (uint8_t *)dst, used, written);

    uInt room = s->remaining >= ARCHIVE_OUTPUT ? ARCHIVE_OUTPUT : (uInt)s->remaining + 1;
    s->z.next_in = (Bytef *)src;
    s->z.avail_in = (uInt)n;
    s->z.next_out = (Bytef *)dst;
    s->z.avail_out = room;
    int rc = inflate(&s->z, Z_NO_FLUSH);
    s->z.next_in = s->z.next_out = NULL;
    size_t count = room - s->z.avail_out;
    if (count > s->remaining) return ARCHIVE_OUTPUT_LIMIT;
    if (rc == Z_MEM_ERROR) return ARCHIVE_MEMORY_LIMIT;
    if (rc == Z_DATA_ERROR && s->z.msg &&
        (!strcmp(s->z.msg, "incorrect data check") ||
         !strcmp(s->z.msg, "incorrect length check") ||
         !strcmp(s->z.msg, "header crc mismatch"))) return ARCHIVE_INTEGRITY;
    if (rc == Z_STREAM_END) {
        if (s->z.avail_in) return ARCHIVE_FORMAT;
        s->ended = 1;
    } else if (rc != Z_OK && rc != Z_BUF_ERROR) {
        return ARCHIVE_FORMAT;
    } else if (!count && n == s->z.avail_in) {
        return n ? ARCHIVE_FORMAT : ARCHIVE_TRUNCATED;
    }
    s->remaining -= count;
    *used = n - s->z.avail_in;
    *written = count;
    return s->ended && !n ? ARCHIVE_DONE : ARCHIVE_MORE;
}
