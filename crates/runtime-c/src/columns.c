/* TypedNative column v1. Type, element count and encoded payload are covered
 * by one CRC. The decoder checks it before reserving the output array.
 * Arrays are always fresh owned allocations. No input view is retained. */
enum { TN_COLUMN_HEADER = 20, TN_COLUMN_INT = 1, TN_COLUMN_FLOAT = 2 };

static uint32_t tn_column_crc(const uint8_t *p, size_t n) {
    uint32_t sum = (uint32_t)crc32(0, p, 16);
    p += TN_COLUMN_HEADER;
    n -= TN_COLUMN_HEADER;
    while (n) {
        uInt part = n > UINT_MAX ? UINT_MAX : (uInt)n;
        sum = (uint32_t)crc32(sum, p, part);
        p += part;
        n -= part;
    }
    return sum;
}

int32_t tn_column_pack(int32_t kind, uintptr_t src, size_t count, uint64_t output,
                       uint64_t memory, uintptr_t dst, size_t cap, uintptr_t size_out) {
    if (!size_out || (count && !src) || count > SIZE_MAX / 8 ||
        (kind != TN_COLUMN_INT && kind != TN_COLUMN_FLOAT)) return ARCHIVE_FORMAT;
    if (output < TN_COLUMN_HEADER) return ARCHIVE_OUTPUT_LIMIT;
    if (!dst) cap = output > SIZE_MAX ? SIZE_MAX : (size_t)output;
    if (cap < TN_COLUMN_HEADER || cap > output) return ARCHIVE_OUTPUT_LIMIT;
    size_t n = 0;
    uint8_t *payload = dst ? (uint8_t *)dst + TN_COLUMN_HEADER : NULL;
    int rc = (kind == TN_COLUMN_INT ? tn_fl_pack : tn_alp_pack)(
        (const void *)src, count, payload, cap - TN_COLUMN_HEADER, memory, &n);
    if (rc) return rc;
    if (n > cap - TN_COLUMN_HEADER) return ARCHIVE_OUTPUT_LIMIT;
    n += TN_COLUMN_HEADER;
    if (dst) {
        uint8_t *p = (uint8_t *)dst;
        if (n != cap) return ARCHIVE_FORMAT;
        memcpy(p, "TNC\1", 4);
        tn_archive_le32(p + 4, (uint32_t)kind);
        tn_archive_le32(p + 8, (uint32_t)count);
        tn_archive_le32(p + 12, (uint32_t)((uint64_t)count >> 32));
        tn_archive_le32(p + 16, tn_column_crc(p, n));
    }
    *(size_t *)size_out = n;
    return 0;
}

int32_t tn_column_unpack(int32_t kind, uintptr_t input, size_t n, uint64_t output,
                         uint64_t memory, uintptr_t dst, size_t cap, uintptr_t count_out) {
    if (n < TN_COLUMN_HEADER) return ARCHIVE_TRUNCATED;
    const uint8_t *p = (const uint8_t *)input;
    if (!p || !count_out || memcmp(p, "TNC\1", 4) ||
        (kind != TN_COLUMN_INT && kind != TN_COLUMN_FLOAT) || tn_z32(p + 4) != (uint32_t)kind)
        return ARCHIVE_FORMAT;
    uint64_t count = tn_z32(p + 8) | ((uint64_t)tn_z32(p + 12) << 32);
    if (count > SIZE_MAX / 8 || count > output / 8) return ARCHIVE_OUTPUT_LIMIT;
    if (tn_column_crc(p, n) != tn_z32(p + 16)) return ARCHIVE_INTEGRITY;
    /* Reject impossible counts before materializing even a valid-CRC frame. */
    uint64_t blocks = (count + 1023) / 1024;
    size_t minimum = kind == TN_COLUMN_INT ? 9 : TN_ALP_HEADER;
    if (blocks > (n - TN_COLUMN_HEADER) / minimum) return ARCHIVE_TRUNCATED;
    if (count && memory < (uint64_t)(kind == TN_COLUMN_INT ? TN_FL_WORK : TN_ALP_WORK))
        return ARCHIVE_MEMORY_LIMIT;
    *(size_t *)count_out = (size_t)count;
    if (!dst && count) return 0;
    if (cap != count) return ARCHIVE_FORMAT;
    return (kind == TN_COLUMN_INT ? tn_fl_unpack : tn_alp_unpack)(
        p + TN_COLUMN_HEADER, n - TN_COLUMN_HEADER, (void *)dst, cap, memory);
}

/* Direct TNC v1 queries. Same frame/CRC and logical output limits as
 * unpacking. The scalar state fits in the codec's existing work allowance.
 * A failed query leaves the caller's result untouched. */
enum { TN_COLUMN_OVERFLOW = 7 };

static int tn_column_int_query(const uint8_t *src, size_t len, size_t count,
                               int sum, uint64_t target, void *result) {
    uint64_t matches = 0;
    int64_t total = 0;
    int overflow = 0;
    while (count) {
        if (len < 9) return ARCHIVE_TRUNCATED;
        unsigned width = src[8];
        if (width > 64) return ARCHIVE_FORMAT;
        size_t bytes = 9 + 128 * width;
        if (len < bytes) return ARCHIVE_TRUNCATED;
        unsigned n = count < TN_FL_BLOCK ? (unsigned)count : TN_FL_BLOCK;
        uint64_t base = tn_fl_read_le(src);
        if (!width) {
            if (!sum) {
                if (base == target) matches += n;
            } else if (!overflow) {
                /* A constant run is monotone. The last prefix fits iff all
                 * prefixes fit. Use unsigned distances even for INT64_MIN. */
                int negative = base >> 63;
                uint64_t magnitude = negative ? 0 - base : base;
                uint64_t room = negative ? (uint64_t)total - (uint64_t)INT64_MIN
                                         : (uint64_t)INT64_MAX - (uint64_t)total;
                if (magnitude > room / n) overflow = 1;
                else {
                    uint64_t bits = (uint64_t)total + base * n;
                    memcpy(&total, &bits, 8);
                }
            }
        } else {
            uint64_t largest = 0, smallest = UINT64_MAX;
            uint64_t mask = UINT64_MAX >> (64 - width);
            const uint8_t *packed = src + 9;
            /* Walk logical groups of 16. The group permutation in
             * tn_fl_index is its own inverse. A lane-major reduction
             * could miss an intermediate signed overflow. */
            for (unsigned first = 0; first < TN_FL_BLOCK; first += TN_FL_LANES) {
                unsigned group = (first / TN_FL_LANES) % 8;
                unsigned row = first / 128 + tn_fl_index(8 * group, 0) / 2;
                unsigned bit = row * width, shift = bit % 64;
                const uint8_t *p = packed + 8 * TN_FL_LANES * (bit / 64);
                for (unsigned lane = 0; lane < TN_FL_LANES; ++lane) {
                    uint64_t offset = tn_fl_read_le(p + 8 * lane) >> shift;
                    if (shift + width > 64)
                        offset |= tn_fl_read_le(p + 8 * (TN_FL_LANES + lane)) << (64 - shift);
                    offset &= mask;
                    if (first + lane >= n) {
                        if (offset) return ARCHIVE_FORMAT;
                        continue;
                    }
                    if (offset > largest) largest = offset;
                    if (offset < smallest) smallest = offset;
                    uint64_t bits = base + offset;
                    if (!sum) {
                        matches += bits == target;
                    } else if (!overflow) {
                        int64_t value;
                        memcpy(&value, &bits, 8);
                        if ((value > 0 && total > INT64_MAX - value) ||
                            (value < 0 && total < INT64_MIN - value))
                            overflow = 1; /* Still validate the entire payload. */
                        else total += value;
                    }
                }
            }
            if (smallest || tn_fl_width(largest) != width ||
                largest > (uint64_t)INT64_MAX - base) return ARCHIVE_FORMAT;
        }
        src += bytes;
        len -= bytes;
        count -= n;
    }
    if (len) return ARCHIVE_FORMAT;
    if (overflow) return TN_COLUMN_OVERFLOW;
    if (sum) memcpy(result, &total, 8);
    else memcpy(result, &matches, 8);
    return 0;
}

static int tn_column_float_query(const uint8_t *src, size_t len, size_t count,
                                 int sum, double target, void *result) {
    uint64_t matches = 0;
    double total = 0.0;
    while (count) {
        if (len < TN_ALP_HEADER) return ARCHIVE_TRUNCATED;
        unsigned n = count < TN_ALP_VECTOR ? (unsigned)count : TN_ALP_VECTOR;
        unsigned e = src[0], f = src[1], width = src[12];
        unsigned exceptions = (unsigned)tn_alp_read(src + 2, 2);
        if (e > 18 || f > e || width > 64 || exceptions > n) return ARCHIVE_FORMAT;
        unsigned bits = n * width, bytes = (bits + 7) / 8;
        size_t size = TN_ALP_HEADER + bytes + 10 * exceptions;
        if (size > len) return ARCHIVE_TRUNCATED;
        const uint8_t *packed = src + TN_ALP_HEADER;
        const uint8_t *positions = packed + bytes;
        const uint8_t *values = positions + 2 * exceptions;
        if ((bits & 7) && packed[bytes-1] >> (bits & 7)) return ARCHIVE_FORMAT;
        uint64_t base = tn_alp_read(src + 4, 8);
        if (!width && !exceptions) {
            int64_t x;
            memcpy(&x, &base, 8);
            uint64_t raw = tn_alp_restore(x, e, f);
            double value;
            memcpy(&value, &raw, 8);
            if (sum) {
                for (unsigned i = 0; i < n; ++i) total += value;
            } else if (value == target) matches += n;
            src += size;
            len -= size;
            count -= n;
            continue;
        }
        unsigned k = 0;
        /* Consume exceptions at their logical position. Compare restored
         * doubles, since distinct integer deltas can round to the same value. */
        for (unsigned i = 0; i < n; ++i) {
            uint64_t delta = tn_alp_get(packed, i * width, width);
            uint64_t raw;
            if (k < exceptions && tn_alp_read(positions + 2*k, 2) == i) {
                if (delta) return ARCHIVE_FORMAT;
                raw = tn_alp_read(values + 8*k, 8);
                ++k;
            } else {
                if (delta > (uint64_t)INT64_MAX - base) return ARCHIVE_FORMAT;
                uint64_t repr = base + delta;
                int64_t value;
                memcpy(&value, &repr, 8);
                raw = tn_alp_restore(value, e, f);
            }
            double value;
            memcpy(&value, &raw, 8);
            if (sum) total += value;
            else matches += value == target;
        }
        if (k != exceptions) return ARCHIVE_FORMAT;
        src += size;
        len -= size;
        count -= n;
    }
    if (len) return ARCHIVE_FORMAT;
    if (sum) memcpy(result, &total, 8);
    else memcpy(result, &matches, 8);
    return 0;
}

/* A null needle requests a sum. Otherwise it points to one typed scalar. */
int32_t tn_column_query(int32_t kind, uintptr_t input, size_t n, uint64_t output,
                        uint64_t memory, uintptr_t needle, uintptr_t result) {
    if (!result) return ARCHIVE_FORMAT;
    size_t count = 0;
    int rc = tn_column_unpack(kind, input, n, output, memory, 0, 0, (uintptr_t)&count);
    if (rc) return rc;
    const uint8_t *payload = (const uint8_t *)input + TN_COLUMN_HEADER;
    if (kind == TN_COLUMN_INT) {
        uint64_t target = 0;
        if (needle) memcpy(&target, (const void *)needle, 8);
        return tn_column_int_query(payload, n - TN_COLUMN_HEADER, count,
                                   !needle, target, (void *)result);
    }
    double target = 0.0;
    if (needle) memcpy(&target, (const void *)needle, 8);
    return tn_column_float_query(payload, n - TN_COLUMN_HEADER, count,
                                 !needle, target, (void *)result);
}
