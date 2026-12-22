/* POSIX ustar only. Appended after zip.c. Reuse the portable path policy,
 * in-place sort and exclusive Dir-relative publication. Never apply archived
 * permissions, owner IDs or timestamps. The checksum covers only the header. */
enum { TN_TAR_BLOCK = 512, TN_TAR_END = 1024, TN_TAR_FIXED = 4096 };

typedef struct {
    uint8_t path[257]; /* prefix[155] + '/' + name[100] + directory slash */
    size_t length;
} tn_tar_info;

static int tn_tar_zero(const uint8_t *p, size_t n) {
    for (size_t i = 0; i < n; ++i) if (p[i]) return 0;
    return 1;
}

/* Fields are at most 12 octal digits. No GNU binary or negative numbers. */
static int tn_tar_number(const uint8_t *p, size_t n, uint64_t *out) {
    size_t i = 0;
    uint64_t value = 0;
    if (p[0] & 128) return TN_Z_UNSUPPORTED;
    while (i < n && p[i] == ' ') ++i;
    size_t first = i;
    while (i < n && p[i] >= '0' && p[i] <= '7')
        value = 8 * value + (p[i++] - '0');
    if (i == first) return ARCHIVE_FORMAT;
    for (; i < n; ++i) if (p[i] && p[i] != ' ') return ARCHIVE_FORMAT;
    *out = value;
    return 0;
}

static unsigned tn_tar_checksum(const uint8_t *h) {
    unsigned sum = 0;
    for (size_t i = 0; i < TN_TAR_BLOCK; ++i)
        sum += i >= 148 && i < 156 ? 32 : h[i];
    return sum;
}

static size_t tn_tar_field(const uint8_t *p, size_t n) {
    size_t len = 0;
    while (len < n && p[len]) ++len;
    return tn_tar_zero(p + len, n - len) ? len : SIZE_MAX;
}

static int tn_tar_parse(const uint8_t *h, tn_tar_info *info, size_t *path_len) {
    uint64_t sum, length, ignored;
    int rc = tn_tar_number(h + 148, 8, &sum);
    if (rc) return rc;
    if (sum != tn_tar_checksum(h)) return ARCHIVE_INTEGRITY;
    if (memcmp(h + 257, "ustar\0" "00", 8)) return TN_Z_UNSUPPORTED;
    int folder = h[156] == '5';
    if (h[156] == '1' || h[156] == '2') return TN_Z_PATH;
    if (!folder && h[156] != '0' && h[156]) return TN_Z_UNSUPPORTED;
    if (!tn_tar_zero(h + 157, 100)) return TN_Z_PATH;
    if (!tn_tar_zero(h + 500, 12)) return ARCHIVE_FORMAT;
    for (size_t at = 100; at < 124; at += 8) {
        rc = tn_tar_number(h + at, 8, &ignored);
        if (rc) return rc;
    }
    rc = tn_tar_number(h + 136, 12, &ignored);
    if (rc) return rc;
    rc = tn_tar_number(h + 124, 12, &length);
    if (rc) return rc;
    if (length > UINT64_C(077777777777)) return TN_Z_UNSUPPORTED;
    if (folder && length) return ARCHIVE_FORMAT;
    info->length = (size_t)length;
    size_t prefix = tn_tar_field(h + 345, 155), name = tn_tar_field(h, 100);
    if (!name || name == SIZE_MAX || prefix == SIZE_MAX) return TN_Z_PATH;
    size_t n = 0;
    if (prefix) {
        memcpy(info->path, h + 345, prefix);
        n = prefix;
        info->path[n++] = '/';
    }
    memcpy(info->path + n, h, name);
    n += name;
    if (info->path[n-1] == '/') {
        if (!folder) return TN_Z_PATH;
    } else if (folder) info->path[n++] = '/';
    *path_len = n;
    return tn_zpath(info->path, n);
}

/* First count without allocating from an untrusted size hint. On the second
 * pass retain only names, sizes and pointers into the synchronous borrow. */
static int tn_tar_scan(const uint8_t *p, size_t n, uint64_t output, uint64_t entries,
                       uint64_t entry_bytes, tn_zentry *v, tn_tar_info *info, size_t *count) {
    size_t used = 0;
    for (;;) {
        if (n < TN_TAR_BLOCK) return ARCHIVE_TRUNCATED;
        if (tn_tar_zero(p, TN_TAR_BLOCK)) {
            if (n < TN_TAR_END || n % TN_TAR_BLOCK) return ARCHIVE_TRUNCATED;
            if (!tn_tar_zero(p + TN_TAR_BLOCK, n - TN_TAR_BLOCK)) return ARCHIVE_FORMAT;
            if (v && used != *count) return ARCHIVE_FORMAT;
            *count = used;
            return 0;
        }
        if (used >= entries) return TN_Z_COUNT;
        if (used == UINT16_MAX) return TN_Z_UNSUPPORTED; /* tn_zentry.order */
        if (v && used >= *count) return ARCHIVE_FORMAT;
        tn_tar_info scratch;
        tn_tar_info *item = info ? info + used : &scratch;
        size_t namesz;
        int rc = tn_tar_parse(p, item, &namesz);
        if (rc) return rc;
        if (item->length > entry_bytes) return TN_Z_SIZE;
        if (item->length > output) return ARCHIVE_OUTPUT_LIMIT;
        output -= item->length;
        size_t padded = (item->length + 511) & ~(size_t)511;
        p += TN_TAR_BLOCK;
        n -= TN_TAR_BLOCK;
        if (padded > n) return ARCHIVE_TRUNCATED;
        if (!tn_tar_zero(p + item->length, padded - item->length)) return ARCHIVE_FORMAT;
        if (v) {
            v[used].name = item->path;
            v[used].namesz = (uint16_t)namesz;
            v[used].data = p;
            v[used].order = (uint16_t)used;
        }
        ++used;
        p += padded;
        n -= padded;
    }
}

/* Shared by creation (before allocating output) and extraction. */
int32_t tn_archive_tar_budget(size_t count, uint64_t memory, uint64_t entries) {
    if (count > entries) return TN_Z_COUNT;
    if (count > UINT16_MAX) return TN_Z_UNSUPPORTED;
    if (memory < TN_TAR_FIXED ||
        count > (memory - TN_TAR_FIXED) / (sizeof(tn_tar_info) + sizeof(tn_zentry)))
        return ARCHIVE_MEMORY_LIMIT;
    return 0;
}

static int tn_tar_process(const uint8_t *src, size_t n, uint64_t output, uint64_t memory,
                          uint64_t entries, uint64_t entry_bytes, uintptr_t dir, uint64_t *done) {
    if (!src && n) return ARCHIVE_FORMAT;
    if (memory < TN_TAR_FIXED) return ARCHIVE_MEMORY_LIMIT;
    size_t count = 0;
    int rc = tn_tar_scan(src, n, output, entries, entry_bytes, NULL, NULL, &count);
    if (rc || !count) return rc;
    rc = tn_archive_tar_budget(count, memory, entries);
    if (rc) return rc;
    tn_zentry *v = calloc(count, sizeof(*v));
    tn_tar_info *info = malloc(count * sizeof(*info));
    if (!v || !info) rc = ARCHIVE_MEMORY_LIMIT;
    if (!rc) rc = tn_tar_scan(src, n, output, entries, entry_bytes, v, info, &count);
    if (!rc) {
        tn_zsort(v, count, 0);
        for (size_t i = 1; i < count; ++i) {
            if (tn_zconflict(v[i-1].name, v[i-1].namesz, v[i].name, v[i].namesz)) {
                rc = TN_Z_EXISTS;
                break;
            }
        }
    }
    if (!rc && done) {
        tn_zsort(v, count, 2); /* directories first, then files in archive order */
        for (size_t i = 0; i < count; ++i) {
            int folder = v[i].name[v[i].namesz-1] == '/';
            rc = tn_zip_publish(dir, v[i].name, v[i].namesz - folder, v[i].data,
                                info[v[i].order].length, folder);
            if (rc) break;
            ++*done;
        }
    }
    free(info);
    free(v);
    return rc;
}

int32_t tn_archive_tar_extract(int64_t dir, uintptr_t src, size_t n, uint64_t output,
                               uint64_t memory, uint64_t entries, uint64_t entry_bytes,
                               uintptr_t completed) {
    if (!completed) return ARCHIVE_FORMAT;
    uint64_t *done = (uint64_t *)completed;
    *done = 0;
    return tn_tar_process((const uint8_t *)src, n, output, memory, entries, entry_bytes,
                          (uintptr_t)dir, done);
}

static void tn_tar_octal(uint8_t *p, size_t digits, uint64_t value) {
    while (digits) {
        p[--digits] = (uint8_t)('0' + (value & 7));
        value >>= 3;
    }
}

/* Measure with dst == 0 first. The caller allocates exactly the measured
 * output, including two zero records. No native writer or retained borrow. */
int32_t tn_archive_tar_add(uintptr_t dst, size_t capacity, uintptr_t cursor,
                           uintptr_t path, size_t namesz, uintptr_t data,
                           size_t length, uint64_t entry_bytes) {
    if (!cursor || (length && !data)) return ARCHIVE_FORMAT;
    if (length > entry_bytes) return TN_Z_SIZE;
    if (length > UINT64_C(077777777777)) return TN_Z_UNSUPPORTED;
    const uint8_t *name = (const uint8_t *)path;
    int rc = tn_zpath(name, namesz);
    if (rc) return rc;
    int folder = name[namesz-1] == '/';
    if (folder && length) return ARCHIVE_FORMAT;
    if (folder) --namesz; /* typeflag 5 carries the directory marker */
    size_t split = 0;
    if (namesz > 100) {
        if (namesz > 256) return TN_Z_UNSUPPORTED;
        for (size_t i = namesz - 100; i <= 156 && i < namesz; ++i)
            if (name[i-1] == '/') { split = i; break; }
        if (!split) return TN_Z_UNSUPPORTED;
    }
    size_t at = *(size_t *)cursor;
    size_t span = TN_TAR_BLOCK + ((length + 511) & ~(size_t)511);
    if (at > capacity || span + TN_TAR_END > capacity - at) return ARCHIVE_OUTPUT_LIMIT;
    if (dst) {
        uint8_t *h = (uint8_t *)dst + at;
        memset(h, 0, TN_TAR_BLOCK);
        memcpy(h, name + split, namesz - split);
        if (split) memcpy(h + 345, name, split - 1);
        tn_tar_octal(h + 100, 7, folder ? 0755 : 0644);
        tn_tar_octal(h + 108, 7, 0);
        tn_tar_octal(h + 116, 7, 0);
        tn_tar_octal(h + 124, 11, length);
        tn_tar_octal(h + 136, 11, 0);
        h[156] = folder ? '5' : '0';
        memcpy(h + 257, "ustar\0" "00", 8);
        tn_tar_octal(h + 329, 7, 0);
        tn_tar_octal(h + 337, 7, 0);
        tn_tar_octal(h + 148, 6, tn_tar_checksum(h));
        h[155] = ' ';
        if (length) memcpy(h + TN_TAR_BLOCK, (const void *)data, length);
        memset(h + TN_TAR_BLOCK + length, 0, span - TN_TAR_BLOCK - length);
    }
    *(size_t *)cursor = at + span;
    return 0;
}

int32_t tn_archive_tar_finish(uintptr_t dst, size_t capacity, size_t used,
                              uint64_t memory, uint64_t entries, uint64_t entry_bytes) {
    if (!dst || used > capacity || capacity - used != TN_TAR_END) return ARCHIVE_FORMAT;
    memset((uint8_t *)dst + used, 0, TN_TAR_END);
    return tn_tar_process((const uint8_t *)dst, capacity, UINT64_MAX, memory,
                          entries, entry_bytes, 0, NULL);
}
