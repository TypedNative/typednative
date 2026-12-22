/* Portable FSST byte columns. Independent trainer, no C++ runtime.
 * The table is the non-zero-terminated cwida/fsst export (20190218):
 * lengths 2..8 then 1, one-byte codes, 255 followed by a literal.
 * TypedNative envelope: TFS1, u32 row count, exported table, then for
 * each row u32 encoded length and its codes. Final u32 CRC covers all
 * preceding bytes. Integers are little endian. No input pointer is kept. */
enum { TN_FS_CODES = 255, TN_FS_BUCKETS = 8192, TN_FS_SAMPLE = 32768,
       TN_FS_BASE = 8 + 17, TN_FS_STACK = 1024 };

typedef struct {
    uint8_t bytes[8], len;
} tn_fs_symbol;

typedef struct {
    tn_fs_symbol symbols[TN_FS_CODES];
    unsigned count;
    size_t offset;
} tn_fs_table;

typedef struct {
    tn_fs_symbol symbol;
    unsigned hits, score;
} tn_fs_candidate;

typedef struct {
    tn_fs_table table;
    tn_fs_candidate candidates[TN_FS_BUCKETS];
    uint8_t index[1024]; /* code + 1, zero marks an empty slot */
    unsigned sampled, round;
    size_t limit, entry, measured;
} tn_fs_trainer;

static uint32_t tn_fs_read32(const uint8_t *p) {
    return p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) |
           ((uint32_t)p[3] << 24);
}

static unsigned tn_fs_hash(const uint8_t *p, unsigned n) {
    unsigned h = 2166136261u;
    for (unsigned i = 0; i < n; ++i) h = (h ^ p[i]) * 16777619u;
    return h;
}

/* Greedy longest symbol, never reading beyond the current row. */
static unsigned tn_fs_match(const tn_fs_trainer *t, const uint8_t *p, size_t n) {
    unsigned best = TN_FS_CODES, h = 2166136261u;
    for (unsigned len = 1; len <= 8 && len <= n; ++len) {
        h = (h ^ p[len-1]) * 16777619u;
        unsigned at = h & 1023u;
        while (t->index[at]) {
            unsigned code = t->index[at] - 1;
            const tn_fs_symbol *s = t->table.symbols + code;
            if (s->len == len && !memcmp(p, s->bytes, len)) {
                best = code;
                break;
            }
            at = (at + 1) & 1023u;
        }
    }
    return best;
}

/* Count the current parsing and adjacent concatenations up to eight bytes.
 * A bounded probe budget drops excess training candidates, never data. */
static void tn_fs_observe(tn_fs_trainer *t, const uint8_t *p, unsigned n) {
    unsigned hash = tn_fs_hash(p, n);
    for (unsigned i = 0; i < 16; ++i) {
        tn_fs_candidate *c = t->candidates + ((hash + i) & (TN_FS_BUCKETS - 1));
        if (!c->hits) {
            c->symbol.len = (uint8_t)n;
            memcpy(c->symbol.bytes, p, n);
        } else if (c->symbol.len != n || memcmp(c->symbol.bytes, p, n)) {
            continue;
        }
        ++c->hits;
        return;
    }
}

int32_t tn_archive_fsst_open(size_t rows, uint64_t output, uint64_t memory,
                             uint64_t entries, uint64_t entry, uintptr_t dest) {
    if (!dest) return ARCHIVE_FORMAT;
    *(uintptr_t *)dest = 0;
    if (rows > entries || rows > (UINT32_MAX - TN_FS_BASE - 4) / 4 || output < TN_FS_BASE + 4 ||
        rows > (output - TN_FS_BASE - 4) / 4) return ARCHIVE_OUTPUT_LIMIT;
    if (memory < sizeof(tn_fs_trainer) + TN_FS_STACK) return ARCHIVE_MEMORY_LIMIT;
    tn_fs_trainer *t = calloc(1, sizeof(*t));
    if (!t) return ARCHIVE_MEMORY_LIMIT;
    t->limit = output < UINT32_MAX ? (size_t)output : UINT32_MAX;
    t->entry = entry < UINT32_MAX ? (size_t)entry : UINT32_MAX;
    t->measured = TN_FS_BASE + 4 + 4 * rows;
    *(uintptr_t *)dest = (uintptr_t)t;
    return 0;
}

void tn_archive_fsst_close(uintptr_t handle) {
    free((void *)handle);
}

int32_t tn_archive_fsst_sample(uintptr_t handle, uintptr_t src, size_t n) {
    tn_fs_trainer *t = (tn_fs_trainer *)handle;
    if (!t || (n && !src)) return ARCHIVE_FORMAT;
    if (n > t->entry) return ARCHIVE_OUTPUT_LIMIT;
    const uint8_t *p = (const uint8_t *)src;
    if (n > TN_FS_SAMPLE - t->sampled) n = TN_FS_SAMPLE - t->sampled;
    t->sampled += (unsigned)n;
    unsigned prev = 0;
    while (n) {
        unsigned code = tn_fs_match(t, p, n);
        unsigned len = code == TN_FS_CODES ? 1 : t->table.symbols[code].len;
        tn_fs_observe(t, p, len);
        if (t->round < 3 && prev && prev + len <= 8) tn_fs_observe(t, p - prev, prev + len);
        prev = len;
        p += len;
        n -= len;
    }
    return 0;
}

/* Select the most useful symbols without an unbudgeted sort allocation.
 * Early rounds grow phrases. The last round retains only observed codes
 * whose savings pay for the dictionary bytes. */
void tn_archive_fsst_train(uintptr_t handle, int32_t last) {
    tn_fs_trainer *t = (tn_fs_trainer *)handle;
    if (!t) return;
    unsigned count = 0;
    tn_fs_candidate *v = t->candidates;
    for (unsigned i = 0; i < TN_FS_BUCKETS; ++i) {
        if (v[i].hits < 2) continue;
        unsigned len = v[i].symbol.len;
        unsigned score = v[i].hits * len;
        unsigned pos = count;
        if (pos == TN_FS_CODES && score <= v[pos-1].score) continue;
        tn_fs_candidate item = v[i];
        item.score = score;
        if (pos < TN_FS_CODES) ++count;
        else --pos;
        while (pos && v[pos-1].score < score) {
            v[pos] = v[pos-1];
            --pos;
        }
        v[pos] = item;
    }
    memset(t->index, 0, sizeof(t->index));
    t->table.count = 0;
    for (unsigned order = 1; order <= 8; ++order) {
        for (unsigned i = 0; i < count; ++i) {
            tn_fs_symbol s = v[i].symbol;
            if (s.len != 1 + (order % 8)) continue;
            unsigned at = tn_fs_hash(s.bytes, s.len) & 1023u;
            while (t->index[at]) at = (at + 1) & 1023u;
            t->table.symbols[t->table.count++] = s;
            t->index[at] = (uint8_t)t->table.count;
            if (last) t->measured += s.len;
        }
    }
    ++t->round;
    t->sampled = 0;
    memset(v, 0, sizeof(t->candidates));
}

int32_t tn_archive_fsst_encode(uintptr_t handle, uintptr_t src, size_t n,
                               uintptr_t dest, size_t capacity) {
    tn_fs_trainer *t = (tn_fs_trainer *)handle;
    if (!t || (n && !src)) return ARCHIVE_FORMAT;
    const uint8_t *p = (const uint8_t *)src;
    uint8_t *out = (uint8_t *)dest;
    size_t start = t->table.offset;
    if (out && (capacity != t->measured || start > capacity || capacity - start < 4))
        return ARCHIVE_FORMAT;
    size_t at = out ? start + 4 : t->measured;
    size_t limit = out ? capacity : t->limit;
    while (n) {
        unsigned code = tn_fs_match(t, p, n);
        unsigned len = code == TN_FS_CODES ? 1 : t->table.symbols[code].len;
        if (at >= limit) return ARCHIVE_OUTPUT_LIMIT;
        if (out) out[at] = (uint8_t)code;
        ++at;
        if (code == TN_FS_CODES) {
            if (at >= limit) return ARCHIVE_OUTPUT_LIMIT;
            if (out) out[at] = *p;
            ++at;
        }
        p += len;
        n -= len;
    }
    if (out) {
        tn_archive_le32(out + start, (uint32_t)(at - start - 4));
        t->table.offset = at;
    } else t->measured = at;
    return 0;
}

size_t tn_archive_fsst_size(uintptr_t handle) {
    tn_fs_trainer *t = (tn_fs_trainer *)handle;
    return t && t->measured <= t->limit ? t->measured : 0;
}

int32_t tn_archive_fsst_header(uintptr_t handle, size_t rows, uintptr_t dest, size_t n) {
    tn_fs_trainer *t = (tn_fs_trainer *)handle;
    if (!dest || !t || n != tn_archive_fsst_size(handle) || n < TN_FS_BASE + 4)
        return ARCHIVE_FORMAT;
    uint8_t *p = (uint8_t *)dest;
    memcpy(p, "TFS1", 4);
    tn_archive_le32(p+4, (uint32_t)rows);
    memset(p+8, 0, 17);
    p[8] = 1;
    p[9] = (uint8_t)t->table.count;
    tn_archive_le32(p+12, 20190218);
    size_t pos = TN_FS_BASE;
    for (unsigned i = 0; i < t->table.count; ++i) {
        tn_fs_symbol s = t->table.symbols[i];
        if (s.len > n - pos) return ARCHIVE_FORMAT;
        ++p[16+s.len];
        memcpy(p+pos, s.bytes, s.len);
        pos += s.len;
    }
    t->table.offset = pos;
    return 0;
}

int32_t tn_archive_fsst_finish(uintptr_t handle, uintptr_t dest, size_t n) {
    tn_fs_trainer *t = (tn_fs_trainer *)handle;
    if (!t || !dest || n != t->measured || n < 4 || t->table.offset != n-4)
        return ARCHIVE_FORMAT;
    uint8_t *p = (uint8_t *)dest;
    tn_archive_le32(p+n-4, (uint32_t)crc32(0, p, (uInt)(n-4)));
    return 0;
}

/* Validate every row before allocating any result. The table keeps
 * offsets only. No input or output borrow survives a native call. */
static int tn_fs_row(tn_fs_table *table, const uint8_t *p, size_t end,
                     uint8_t *out, size_t cap, size_t *made,
                     const uint8_t *needle, size_t size, size_t *matches) {
    int equal = matches != NULL;
    size_t at = table->offset;
    if (at > end || end - at < 4) return ARCHIVE_TRUNCATED;
    size_t bytes = tn_fs_read32(p+at);
    at += 4;
    if (bytes > end - at) return ARCHIVE_TRUNCATED;
    size_t stop = at + bytes, written = 0;
    while (at < stop) {
        unsigned code = p[at++];
        const uint8_t *s;
        size_t len;
        if (code == TN_FS_CODES) {
            if (at == stop) return ARCHIVE_FORMAT;
            s = p + at++;
            len = 1;
        } else {
            if (code >= table->count) return ARCHIVE_FORMAT;
            s = table->symbols[code].bytes;
            len = table->symbols[code].len;
        }
        if (len > cap - written) return ARCHIVE_OUTPUT_LIMIT;
        if (out) memcpy(out + written, s, len);
        /* After a mismatch, keep validating every code and decoded limit. */
        if (equal && (written > size || len > size - written ||
                      memcmp(needle + written, s, len) != 0)) equal = 0;
        written += len;
    }
    if (out && written != cap) return ARCHIVE_FORMAT;
    if (equal && written == size) ++*matches;
    table->offset = stop;
    *made = written;
    return 0;
}

static int tn_fs_scan(uintptr_t src, size_t n, uint64_t output, uint64_t memory,
                      uint64_t entries, uint64_t entry, uintptr_t dest, uintptr_t rows_out,
                      const uint8_t *needle, size_t size, size_t *matches) {
    if (!dest || !rows_out) return ARCHIVE_FORMAT;
    *(uintptr_t *)dest = 0;
    if (n < TN_FS_BASE + 4) return ARCHIVE_TRUNCATED;
    const uint8_t *p = (const uint8_t *)src;
    if (!p || n > UINT32_MAX || memcmp(p, "TFS1", 4) || p[8] != 1 || p[10] || p[11] ||
        tn_fs_read32(p+12) != 20190218 || p[16]) return ARCHIVE_FORMAT;
    size_t rows = tn_fs_read32(p+4), end = n-4;
    if (rows > entries) return ARCHIVE_OUTPUT_LIMIT;
    if (rows > (end-TN_FS_BASE)/4) return ARCHIVE_TRUNCATED;
    /* Reserve space for the owned outer array, including empty rows. */
    if (memory < sizeof(tn_fs_table) + TN_FS_STACK ||
        (!matches && rows > (memory - sizeof(tn_fs_table) - TN_FS_STACK) / 64))
        return ARCHIVE_MEMORY_LIMIT;
    if (tn_fs_read32(p+end) != (uint32_t)crc32(0, p, (uInt)end))
        return ARCHIVE_INTEGRITY;
    tn_fs_table *t = calloc(1, sizeof(*t));
    if (!t) return ARCHIVE_MEMORY_LIMIT;
    int rc = ARCHIVE_FORMAT;
    size_t pos = TN_FS_BASE;
    for (unsigned order = 1; order <= 8; ++order) {
        unsigned len = 1 + (order % 8);
        for (unsigned i = 0; i < p[16+len]; ++i) {
            if (t->count >= TN_FS_CODES || len > end - pos) goto fail;
            tn_fs_symbol *s = t->symbols + t->count++;
            s->len = (uint8_t)len;
            memcpy(s->bytes, p+pos, len);
            pos += len;
        }
    }
    if (t->count != p[9]) goto fail;
    t->offset = pos;
    for (size_t i = 0; i < rows; ++i) {
        size_t made;
        uint64_t cap = output < entry ? output : entry;
        rc = tn_fs_row(t, p, end, NULL, cap > SIZE_MAX ? SIZE_MAX : (size_t)cap, &made,
                       needle, size, matches);
        if (rc) goto fail;
        output -= made;
    }
    if (t->offset != end) { rc = ARCHIVE_FORMAT; goto fail; }
    t->offset = pos;
    *(size_t *)rows_out = rows;
    *(uintptr_t *)dest = (uintptr_t)t;
    return 0;
fail:
    free(t);
    return rc;
}

int32_t tn_archive_fsst_parse(uintptr_t src, size_t n, uint64_t output, uint64_t memory,
                              uint64_t entries, uint64_t entry, uintptr_t dest, uintptr_t rows_out) {
    return tn_fs_scan(src, n, output, memory, entries, entry, dest, rows_out, NULL, 0, NULL);
}

int32_t tn_archive_fsst_count(uintptr_t src, size_t n, uint64_t output, uint64_t memory,
                              uint64_t entries, uint64_t entry, uintptr_t needle, size_t size,
                              uintptr_t result) {
    if (!result || (size && !needle)) return ARCHIVE_FORMAT;
    uintptr_t table;
    size_t rows, matches = 0;
    int rc = tn_fs_scan(src, n, output, memory, entries, entry, (uintptr_t)&table,
                        (uintptr_t)&rows, (const uint8_t *)needle, size, &matches);
    if (rc) return rc;
    free((void *)table);
    *(size_t *)result = matches;
    return 0;
}

int32_t tn_archive_fsst_decode(uintptr_t handle, uintptr_t src, size_t n,
                               uintptr_t dest, size_t cap, uintptr_t made) {
    if (!handle || !src || n < 4 || !made) return ARCHIVE_FORMAT;
    tn_fs_table *t = (tn_fs_table *)handle;
    size_t start = t->offset;
    int rc = tn_fs_row(t, (const uint8_t *)src, n-4, (uint8_t *)dest,
                       dest ? cap : SIZE_MAX, (size_t *)made, NULL, 0, NULL);
    /* A size query completes an empty row. Nonempty rows get a second
     * call with the exact destination buffer. */
    if (!rc && !dest && *(size_t *)made) t->offset = start;
    return rc;
}
