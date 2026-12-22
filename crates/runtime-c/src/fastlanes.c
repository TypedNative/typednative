/* TypedNative i64 payload, inside the typed envelope (count and CRC).
 * For each group of up to 1024 elements: signed minimum in LE64, one
 * width byte, then 128 * width bytes in FastLanes u64 bitpacking order.
 * Missing positions in the last block have zero offsets. A constant
 * block has width zero. There are no blocks for the empty slice.
 *
 * The 16 interleaved lanes each hold 64 offsets, low bits first. Row
 * groups follow the FastLanes unified transpose order, including at
 * width 64. See https://github.com/spiraldb/fastlanes (bitpacking).
 * The scalar implementation uses one lane accumulator, no heap or
 * padded input copy. Reserve 512 bytes for fixed working state. */
enum { TN_FL_BLOCK = 1024, TN_FL_LANES = 16, TN_FL_WORK = 512 };

static unsigned tn_fl_index(unsigned row, unsigned lane) {
    static const unsigned char order[8] = {0, 4, 2, 6, 1, 5, 3, 7};
    return 128 * (row % 8) + 16 * order[row / 8] + lane;
}

static uint64_t tn_fl_bits(const uint8_t *p) {
    uint64_t bits;
    memcpy(&bits, p, sizeof bits);
    return bits;
}

static uint64_t tn_fl_read_le(const uint8_t *p) {
    uint64_t bits = 0;
    for (unsigned i = 0; i < 8; ++i) bits |= (uint64_t)p[i] << (8 * i);
    return bits;
}

static void tn_fl_write_le(uint8_t *p, uint64_t bits) {
    for (unsigned i = 0; i < 8; ++i) p[i] = (uint8_t)(bits >> (8 * i));
}

static unsigned tn_fl_width(uint64_t span) {
    unsigned width = 0;
    while (span) {
        ++width;
        span >>= 1;
    }
    return width;
}

static void tn_fl_encode_block(const uint8_t *src, size_t n, uint8_t *dst,
                               uint64_t base, unsigned width) {
    tn_fl_write_le(dst, base);
    dst[8] = (uint8_t)width;
    if (!width) return;
    dst += 9;
    for (unsigned lane = 0; lane < TN_FL_LANES; ++lane) {
        uint64_t word = 0;
        for (unsigned row = 0; row < 64; ++row) {
            unsigned i = tn_fl_index(row, lane);
            uint64_t offset = i < n ? tn_fl_bits(src + 8 * i) - base : 0;
            unsigned bit = row * width;
            unsigned shift = bit % 64;
            word |= offset << shift;
            if (shift + width >= 64) {
                tn_fl_write_le(dst + 8 * (TN_FL_LANES * (bit / 64) + lane), word);
                word = shift + width > 64 ? offset >> (64 - shift) : 0;
            }
        }
    }
}

static int tn_fl_pack(const void *src, size_t count, uint8_t *dst, size_t cap,
                      uint64_t memory, size_t *written) {
    if (!written) return ARCHIVE_FORMAT;
    *written = 0;
    if (!count) return 0;
    if (!src) return ARCHIVE_FORMAT;
    if (count > SIZE_MAX / 8) return ARCHIVE_OUTPUT_LIMIT;
    if (memory < TN_FL_WORK) return ARCHIVE_MEMORY_LIMIT;
    const uint8_t *input = (const uint8_t *)src;
    const uint64_t sign = UINT64_C(1) << 63;
    size_t pos = 0;
    while (count) {
        size_t n = count < TN_FL_BLOCK ? count : TN_FL_BLOCK;
        /* Flipping the sign bit orders i64 values as unsigned. The span
         * between INT64_MIN and INT64_MAX fits exactly in uint64_t. */
        uint64_t low = UINT64_MAX, high = 0;
        for (size_t i = 0; i < n; ++i) {
            uint64_t v = tn_fl_bits(input + 8 * i) ^ sign;
            if (v < low) low = v;
            if (v > high) high = v;
        }
        unsigned width = tn_fl_width(high - low);
        size_t bytes = 9 + 128 * width;
        if (bytes > cap - pos) return ARCHIVE_OUTPUT_LIMIT;
        if (dst) tn_fl_encode_block(input, n, dst + pos, low ^ sign, width);
        pos += bytes;
        input += n * 8;
        count -= n;
    }
    *written = pos;
    return 0;
}

static int tn_fl_decode_block(const uint8_t *src, size_t n, uint8_t *dst,
                              uint64_t base, unsigned width) {
    if (!width) {
        for (size_t i = 0; i < n; ++i) memcpy(dst + i * 8, &base, 8);
        return 0;
    }
    uint64_t mask = UINT64_MAX >> (64 - width);
    uint64_t largest = 0;
    int has_min = 0;
    for (unsigned lane = 0; lane < TN_FL_LANES; ++lane) {
        for (unsigned row = 0; row < 64; ++row) {
            unsigned bit = row * width;
            unsigned shift = bit % 64;
            const uint8_t *p = src + 8 * (TN_FL_LANES * (bit / 64) + lane);
            uint64_t offset = tn_fl_read_le(p) >> shift;
            if (shift + width > 64)
                offset |= tn_fl_read_le(p + 8 * TN_FL_LANES) << (64 - shift);
            offset &= mask;
            unsigned i = tn_fl_index(row, lane);
            if (i >= n) {
                if (offset) return ARCHIVE_FORMAT;
                continue;
            }
            if (!offset) has_min = 1;
            if (offset > largest) largest = offset;
            uint64_t bits = base + offset;
            memcpy(dst + 8 * i, &bits, 8);
        }
    }
    /* Reject nonminimal encodings and offsets past signed INT64_MAX. */
    if (!has_min || tn_fl_width(largest) != width ||
        largest > (uint64_t)INT64_MAX - base) return ARCHIVE_FORMAT;
    return 0;
}

static int tn_fl_unpack(const uint8_t *src, size_t len, void *dst, size_t count,
                        uint64_t memory) {
    if (count > SIZE_MAX / 8) return ARCHIVE_OUTPUT_LIMIT;
    if ((len && !src) || (count && !dst)) return ARCHIVE_FORMAT;
    if (count && memory < TN_FL_WORK) return ARCHIVE_MEMORY_LIMIT;
    uint8_t *output = (uint8_t *)dst;
    while (count) {
        if (len < 9) return ARCHIVE_TRUNCATED;
        unsigned width = src[8];
        if (width > 64) return ARCHIVE_FORMAT;
        size_t bytes = 9 + 128 * width;
        if (bytes > len) return ARCHIVE_TRUNCATED;
        size_t n = count < TN_FL_BLOCK ? count : TN_FL_BLOCK;
        int rc = tn_fl_decode_block(src + 9, n, output, tn_fl_read_le(src), width);
        if (rc) return rc;
        src += bytes;
        len -= bytes;
        output += n * 8;
        count -= n;
    }
    return len ? ARCHIVE_FORMAT : 0;
}
