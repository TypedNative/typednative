/* Classic single-disk ZIP. Included after archive.c and zip_fs.c.
 * The archive and paths are synchronous borrows. Only tn_zip_publish
 * touches the filesystem. It takes a relative path without a final slash.
 * All offsets are bounded by a strictly sub-4-GiB archive on 64-bit hosts. */
enum {
    TN_Z_COUNT = 7, TN_Z_SIZE = 8, TN_Z_PATH = 10, TN_Z_EXISTS = 11,
    TN_Z_UNSUPPORTED = 13, TN_Z_FIXED = 1024
};

static unsigned tn_z16(const uint8_t *p) {
    return p[0] | ((unsigned)p[1] << 8);
}

static uint32_t tn_z32(const uint8_t *p) {
    return tn_z16(p) | ((uint32_t)tn_z16(p + 2) << 16);
}

static void tn_zput16(uint8_t *p, unsigned x) {
    p[0] = (uint8_t)x;
    p[1] = (uint8_t)(x >> 8);
}

static unsigned tn_zfold(unsigned c) {
    return c >= 'a' && c <= 'z' ? c - 32 : c;
}

static int tn_zdevice(const uint8_t *p, size_t n) {
    char stem[8];
    size_t k = 0;
    while (k < n && p[k] != '.') ++k;
    while (k && p[k - 1] == ' ') --k;
    if (k >= sizeof stem) return 0;
    for (size_t i = 0; i < k; ++i) stem[i] = (char)tn_zfold(p[i]);
    stem[k] = 0;
    return !strcmp(stem, "CON") || !strcmp(stem, "AUX") ||
           !strcmp(stem, "PRN") || !strcmp(stem, "NUL") ||
           !strcmp(stem, "CONIN$") || !strcmp(stem, "CONOUT$") ||
           !strcmp(stem, "CLOCK$") ||
           (k == 4 && stem[3] >= '0' && stem[3] <= '9' &&
            (!memcmp(stem, "COM", 3) || !memcmp(stem, "LPT", 3)));
}

/* Portable ASCII subset. Disallow '~' to avoid DOS short-name aliases. */
static int tn_zpath(const uint8_t *p, size_t n) {
    if (!p || !n || n > 4095) return TN_Z_PATH;
    size_t start = 0;
    for (size_t i = 0; i < n; ++i) {
        unsigned c = p[i];
        if (c < 32 || c > 126 || strchr("\\:*?\"<>|~", (int)c)) return TN_Z_PATH;
        if (c == '/' || i + 1 == n) {
            size_t end = i + (c != '/');
            if (end == start || end - start > 255 || p[start] == ' ' ||
                p[end-1] == '.' || p[end-1] == ' ' ||
                tn_zdevice(p + start, end - start)) return TN_Z_PATH;
            start = i + 1;
        }
    }
    return 0;
}

/* Names include the directory slash. A file may never be a parent. */
static int tn_zconflict(const uint8_t *a, size_t na, const uint8_t *b, size_t nb) {
    if (na > nb) {
        const uint8_t *p = a;
        size_t n = na;
        a = b; na = nb;
        b = p; nb = n;
    }
    for (size_t i = 0; i < na; ++i)
        if (tn_zfold(a[i]) != tn_zfold(b[i])) return 0;
    return na == nb || (a[na-1] != '/' && b[na] == '/');
}

/* Whitelist inert timestamps and uid/gid metadata. Never interpret extra
 * filenames, hard links, ZIP64, Unix link payloads or encryption records. */
static int tn_zextra(const uint8_t *p, size_t n) {
    while (n) {
        if (n < 4) return ARCHIVE_FORMAT;
        unsigned tag = tn_z16(p), size = tn_z16(p + 2);
        if (size > n - 4) return ARCHIVE_FORMAT;
        if (tag != 0x5455 && tag != 0x7875 && tag != 0x000a)
            return TN_Z_UNSUPPORTED;
        p += 4 + size;
        n -= 4 + size;
    }
    return 0;
}

typedef struct {
    const uint8_t *name, *data;
    uint32_t offset, end, packed, length, crc;
    uint16_t namesz, method, order;
} tn_zentry;

static int tn_zparse(const uint8_t *src, size_t base, const uint8_t *c,
                     size_t left, tn_zentry *e, size_t *advance) {
    if (left < 46 || tn_z32(c) != 0x02014b50) return ARCHIVE_FORMAT;
    unsigned flags = tn_z16(c+8), extra = tn_z16(c+30);
    e->method = (uint16_t)tn_z16(c+10);
    e->namesz = (uint16_t)tn_z16(c+28);
    e->name = c + 46;
    *advance = 46u + e->namesz + extra + tn_z16(c+32);
    if (*advance > left) return ARCHIVE_FORMAT;
    e->crc = tn_z32(c+16);
    e->packed = tn_z32(c+20);
    e->length = tn_z32(c+24);
    e->offset = tn_z32(c+42);
    if (tn_z16(c+34) || tn_z16(c+6) > 20 || (flags & ~0x80eu) ||
        (e->method != 0 && e->method != 8) || (!e->method && (flags & 6)) ||
        e->packed == UINT32_MAX || e->length == UINT32_MAX ||
        e->offset == UINT32_MAX) return TN_Z_UNSUPPORTED;
    int rc = tn_zpath(e->name, e->namesz);
    if (rc) return rc;
    int dir = e->name[e->namesz-1] == '/';
    uint32_t attr = tn_z32(c+38);
    unsigned type = (attr >> 16) & 0170000u;
    if ((attr & 0x448u) || (type && type != (dir ? 0040000u : 0100000u)) ||
        ((attr & 16) && !dir)) return TN_Z_PATH;
    if (dir && e->length) return ARCHIVE_FORMAT;
    if (!e->method && e->packed != e->length) return ARCHIVE_FORMAT;
    rc = tn_zextra(e->name + e->namesz, extra);
    if (rc) return rc;

    size_t at = e->offset;
    if (at > base || base - at < 30) return ARCHIVE_FORMAT;
    const uint8_t *h = src + at;
    unsigned local_extra = tn_z16(h+28);
    size_t header = 30u + e->namesz + local_extra;
    if (tn_z32(h) != 0x04034b50) return ARCHIVE_FORMAT;
    if (tn_z16(h+4) > 20 || (tn_z16(h+6) & ~0x80eu) ||
        (tn_z16(h+8) != 0 && tn_z16(h+8) != 8) ||
        tn_z32(h+18) == UINT32_MAX || tn_z32(h+22) == UINT32_MAX)
        return TN_Z_UNSUPPORTED;
    if (header > base - at ||
        tn_z16(h+26) != e->namesz || memcmp(h+4, c+6, 10) ||
        memcmp(h+30, e->name, e->namesz)) return ARCHIVE_FORMAT;
    rc = tn_zextra(h + 30 + e->namesz, local_extra);
    if (rc) return rc;
    at += header;
    if (e->packed > base - at) return ARCHIVE_FORMAT;
    e->data = src + at;
    at += e->packed;
    if (flags & 8) {
        if (tn_z32(h+14) || tn_z32(h+18) || tn_z32(h+22)) return ARCHIVE_FORMAT;
        if (base - at >= 16 && tn_z32(src+at) == 0x08074b50 &&
            !memcmp(src+at+4, c+16, 12)) at += 4;
        if (base - at < 12 || memcmp(src+at, c+16, 12)) return ARCHIVE_FORMAT;
        at += 12;
    } else if (memcmp(h+14, c+16, 12)) return ARCHIVE_FORMAT;
    e->end = (uint32_t)at;
    return 0;
}

/* In-place heapsort avoids unbudgeted sort storage. Order slash first so
 * a file and its descendants are adjacent even with a sibling like "a!". */
static int tn_zless(const tn_zentry *a, const tn_zentry *b, int by) {
    if (by == 1) return a->offset < b->offset;
    if (by == 2) {
        /* A child published first would implicitly create its parent and
         * conflict with a later exclusive directory entry. */
        int ad = a->name[a->namesz-1] == '/', bd = b->name[b->namesz-1] == '/';
        if (ad != bd) return ad;
        if (!ad) return a->order < b->order;
    }
    for (size_t i = 0; i < a->namesz && i < b->namesz; ++i) {
        unsigned x = tn_zfold(a->name[i]), y = tn_zfold(b->name[i]);
        if (x != y) return x == '/' || (y != '/' && x < y);
    }
    return a->namesz < b->namesz;
}

static void tn_zsort(tn_zentry *v, size_t n, int by) {
    size_t start = n / 2;
    while (n > 1) {
        size_t i;
        tn_zentry item;
        if (start) {
            i = --start;
            item = v[i];
        } else {
            i = 0;
            item = v[--n];
            v[n] = v[0];
        }
        while (2*i+1 < n) {
            size_t j = 2*i+1;
            if (j+1 < n && tn_zless(v+j, v+j+1, by)) ++j;
            if (!tn_zless(&item, v+j, by)) break;
            v[i] = v[j];
            i = j;
        }
        v[i] = item;
    }
}

typedef int (*tn_zsink)(void *, const uint8_t *, size_t);

static int tn_zraw(int encode, const uint8_t *src, size_t len, uint64_t limit,
                   uint64_t memory, tn_zsink sink, void *ctx) {
    uintptr_t h = tn_archive_open(encode ? 3 : 2, limit, memory);
    if (!h) return ARCHIVE_MEMORY_LIMIT;
    uintptr_t dst = tn_archive_scratch(h, 1);
    int rc;
    for (;;) {
        size_t used, made, n = len < ARCHIVE_INPUT ? len : ARCHIVE_INPUT;
        rc = tn_archive_step(h, (uintptr_t)src, n, dst, (uintptr_t)&used, (uintptr_t)&made);
        if (rc != ARCHIVE_MORE && rc != ARCHIVE_DONE) break;
        if (made) {
            int err = sink(ctx, (const uint8_t *)dst, made);
            if (err) { rc = err; break; }
        }
        if (used) src += used;
        len -= used;
        if (rc == ARCHIVE_DONE) { rc = len ? ARCHIVE_FORMAT : 0; break; }
        if (!used && !made) { rc = ARCHIVE_TRUNCATED; break; }
    }
    tn_archive_close(h);
    return rc;
}

typedef struct {
    uint8_t *buf;
    size_t at;
    uint32_t crc;
} tn_zplain;

static int tn_zcollect(void *opaque, const uint8_t *data, size_t n) {
    tn_zplain *p = opaque;
    if (p->buf) memcpy(p->buf + p->at, data, n);
    p->crc = (uint32_t)crc32(p->crc, data, (uInt)n);
    p->at += n;
    return 0;
}

static int tn_zverify(const tn_zentry *e, uint64_t memory, uintptr_t dir, int publish) {
    tn_zplain plain = {0};
    int rc = 0;
    const uint8_t *data = e->data;
    if (e->method == 8) {
        if (e->length > memory) return ARCHIVE_MEMORY_LIMIT;
        memory -= e->length;
        if (publish && e->length) {
            plain.buf = malloc(e->length);
            if (!plain.buf) return ARCHIVE_MEMORY_LIMIT;
            data = plain.buf;
        }
        rc = tn_zraw(0, e->data, e->packed, e->length, memory, tn_zcollect, &plain);
        if (rc == ARCHIVE_OUTPUT_LIMIT) rc = ARCHIVE_INTEGRITY;
    } else {
        tn_zcollect(&plain, data, e->length);
    }
    if (!rc && (plain.at != e->length || plain.crc != e->crc)) rc = ARCHIVE_INTEGRITY;
    if (!rc && publish) {
        int folder = e->name[e->namesz-1] == '/';
        rc = tn_zip_publish(dir, e->name, e->namesz - (size_t)folder, data, e->length, folder);
    }
    free(plain.buf);
    return rc;
}

static int tn_zvalidate(const uint8_t *src, size_t base, size_t left, tn_zentry *v,
                        size_t n, uint64_t output, uint64_t entry_bytes) {
    const uint8_t *c = src + base;
    for (size_t i = 0; i < n; ++i) {
        size_t advance;
        int rc = tn_zparse(src, base, c, left, v+i, &advance);
        if (rc) return rc;
        v[i].order = (uint16_t)i;
        if (v[i].length > entry_bytes) return TN_Z_SIZE;
        if (v[i].length > output) return ARCHIVE_OUTPUT_LIMIT;
        output -= v[i].length;
        c += advance;
        left -= advance;
    }
    if (left) return ARCHIVE_FORMAT;
    tn_zsort(v, n, 0);
    for (size_t i = 1; i < n; ++i) {
        if (tn_zconflict(v[i-1].name, v[i-1].namesz, v[i].name, v[i].namesz))
            return TN_Z_EXISTS;
    }
    tn_zsort(v, n, 1);
    size_t next = 0;
    for (size_t i = 0; i < n; ++i) {
        if (v[i].offset != next) return ARCHIVE_FORMAT;
        next = v[i].end;
    }
    if (next != base) return ARCHIVE_FORMAT;
    tn_zsort(v, n, 2);
    return 0;
}

int32_t tn_archive_zip_extract(int64_t dir, uintptr_t src, size_t n, uint64_t output,
                               uint64_t memory, uint64_t entries, uint64_t entry_bytes,
                               uintptr_t completed) {
    if (!completed) return ARCHIVE_FORMAT;
    uint64_t *done = (uint64_t *)completed;
    *done = 0;
    if (n < 22) return ARCHIVE_TRUNCATED;
    if (!src) return ARCHIVE_FORMAT;
    if (n >= UINT32_MAX) return TN_Z_UNSUPPORTED;
    const uint8_t *p = (const uint8_t *)src;
    size_t pos = n - 22;
    for (;;) {
        if (tn_z32(p+pos) == 0x06054b50 && tn_z16(p+pos+20) == n-pos-22) break;
        if (!pos || n-pos-22 == UINT16_MAX) return ARCHIVE_FORMAT;
        --pos;
    }
    const uint8_t *end = p + pos;
    size_t count = tn_z16(end+10), size = tn_z32(end+12), base = tn_z32(end+16);
    if (tn_z32(end+4) || tn_z16(end+8) != count || count == UINT16_MAX ||
        size == UINT32_MAX || base == UINT32_MAX) return TN_Z_UNSUPPORTED;
    if (pos >= 20 && tn_z32(end-20) == 0x07064b50 &&
        base <= pos-20 && size <= pos-20-base) return TN_Z_UNSUPPORTED;
    if (count > entries) return TN_Z_COUNT;
    if (base > pos || size != pos-base || count > size/46) return ARCHIVE_FORMAT;
    if (!count) return pos ? ARCHIVE_FORMAT : 0;
    size_t cost = TN_Z_FIXED + count * sizeof(tn_zentry);
    if (cost > memory) return ARCHIVE_MEMORY_LIMIT;
    tn_zentry *v = calloc(count, sizeof *v);
    if (!v) return ARCHIVE_MEMORY_LIMIT;
    int rc = tn_zvalidate(p, base, size, v, count, output, entry_bytes);
    /* Reject any invalid member before touching the destination. Decode
     * again on publication so staging is bounded by one entry. */
    for (int pass = 0; !rc && pass < 2; ++pass) {
        for (size_t i = 0; !rc && i < count; ++i) {
            rc = tn_zverify(v+i, memory-cost, (uintptr_t)dir, pass);
            if (!rc && pass) ++*done;
        }
    }
    free(v);
    return rc;
}

/* Writer keeps only the final byte buffer and one local offset per entry.
 * Reserve central records and EOCD against output before accepting input.
 * Failed adds roll back the logical end. finish seals the borrowed view. */
typedef struct {
    uint8_t *bytes;
    uint32_t *offsets;
    size_t len, capacity, count, slots, central;
    uint64_t output, memory, entries, entry_bytes;
    int sealed;
} tn_zwriter;

static int tn_zreserve(tn_zwriter *w, size_t needed) {
    if (needed > w->output) return ARCHIVE_OUTPUT_LIMIT;
    if (needed >= UINT32_MAX) return TN_Z_UNSUPPORTED;
    if (needed <= w->capacity) return 0;
    size_t cap = w->capacity ? w->capacity * 2 : 256;
    if (cap < needed) cap = needed;
    if (cap > w->output) cap = (size_t)w->output;
    if (cap >= UINT32_MAX) cap = UINT32_MAX - 1;
    uint8_t *buf = realloc(w->bytes, cap);
    if (!buf) return ARCHIVE_MEMORY_LIMIT;
    w->bytes = buf;
    w->capacity = cap;
    return 0;
}

static int tn_zappend(void *opaque, const uint8_t *p, size_t n) {
    tn_zwriter *w = opaque;
    int rc = tn_zreserve(w, w->len + n + w->central + 22);
    if (rc) return rc;
    if (n) memcpy(w->bytes + w->len, p, n);
    w->len += n;
    return 0;
}

int32_t tn_archive_zip_writer(uint64_t output, uint64_t memory, uint64_t entries,
                              uint64_t entry_bytes, uintptr_t handle_out) {
    if (!handle_out) return ARCHIVE_FORMAT;
    *(uintptr_t *)handle_out = 0;
    if (memory < TN_Z_FIXED + sizeof(tn_zwriter)) return ARCHIVE_MEMORY_LIMIT;
    tn_zwriter *w = calloc(1, sizeof *w);
    if (!w) return ARCHIVE_MEMORY_LIMIT;
    w->output = output;
    w->memory = memory - TN_Z_FIXED - sizeof *w;
    w->entries = entries;
    w->entry_bytes = entry_bytes;
    *(uintptr_t *)handle_out = (uintptr_t)w;
    return 0;
}

void tn_archive_zip_close(uintptr_t handle) {
    tn_zwriter *w = (tn_zwriter *)handle;
    if (!w) return;
    free(w->offsets);
    free(w->bytes);
    free(w);
}

int32_t tn_archive_zip_add(uintptr_t handle, uintptr_t path, size_t path_len,
                          uintptr_t data, size_t length, int32_t method) {
    tn_zwriter *w = (tn_zwriter *)handle;
    const uint8_t *name = (const uint8_t *)path, *src = (const uint8_t *)data;
    if (!w || w->sealed || (length && !data)) return ARCHIVE_FORMAT;
    if (w->count >= w->entries) return TN_Z_COUNT;
    if (length > w->entry_bytes) return TN_Z_SIZE;
    if (length >= UINT32_MAX || w->count >= UINT16_MAX-1 ||
        (method != 0 && method != 8)) return TN_Z_UNSUPPORTED;
    int rc = tn_zpath(name, path_len);
    if (rc) return rc;
    if (name[path_len-1] == '/' && length) return ARCHIVE_FORMAT;
    for (size_t i = 0; i < w->count; ++i) {
        const uint8_t *record = w->bytes + w->offsets[i];
        if (tn_zconflict(record + 30, tn_z16(record+26), name, path_len)) return TN_Z_EXISTS;
    }

    size_t start = w->len, payload = start + 30 + path_len;
    size_t central = w->central + 46 + path_len;
    size_t minimum = payload + central + 22;
    if (minimum > w->output || (!method && length > w->output-minimum))
        return ARCHIVE_OUTPUT_LIMIT;
    if (w->count == w->slots) {
        size_t slots = w->slots ? 2*w->slots : 1;
        if (slots > w->memory / sizeof(uint32_t)) slots = w->count+1;
        if (slots > w->memory / sizeof(uint32_t)) return ARCHIVE_MEMORY_LIMIT;
        uint32_t *offsets = realloc(w->offsets, slots * sizeof *offsets);
        if (!offsets) return ARCHIVE_MEMORY_LIMIT;
        w->offsets = offsets;
        w->slots = slots;
    }

    rc = tn_zreserve(w, minimum);
    if (rc) return rc;
    w->len = payload;
    w->central = central;
    if (method) {
        rc = tn_zraw(1, src, length, w->output-minimum,
                     w->memory - w->slots * sizeof(uint32_t), tn_zappend, w);
    } else {
        rc = tn_zappend(w, src, length);
    }
    if (rc) {
        w->len = start;
        w->central -= 46 + path_len;
        return rc;
    }
    uint8_t *h = w->bytes + start;
    memset(h, 0, 30);
    tn_archive_le32(h, 0x04034b50);
    tn_zput16(h+4, 20);
    tn_zput16(h+8, (unsigned)method);
    tn_zput16(h+12, 33); /* 1980-01-01 */
    tn_archive_le32(h+14, (uint32_t)crc32(0, src, (uInt)length));
    tn_archive_le32(h+18, (uint32_t)(w->len - payload));
    tn_archive_le32(h+22, (uint32_t)length);
    tn_zput16(h+26, (unsigned)path_len);
    memcpy(h+30, name, path_len);
    w->offsets[w->count++] = (uint32_t)start;
    return 0;
}

int32_t tn_archive_zip_finish(uintptr_t handle, uintptr_t data_out, uintptr_t length_out) {
    tn_zwriter *w = (tn_zwriter *)handle;
    if (!data_out || !length_out) return ARCHIVE_FORMAT;
    *(uintptr_t *)data_out = 0;
    *(size_t *)length_out = 0;
    if (!w) return ARCHIVE_FORMAT;
    if (!w->sealed) {
        int rc = tn_zreserve(w, w->len + w->central + 22);
        if (rc) return rc;
        size_t base = w->len;
        for (size_t i = 0; i < w->count; ++i) {
            const uint8_t *h = w->bytes + w->offsets[i];
            unsigned n = tn_z16(h+26);
            uint8_t *c = w->bytes + w->len;
            memset(c, 0, 46);
            tn_archive_le32(c, 0x02014b50);
            tn_zput16(c+4, 20);
            memcpy(c+6, h+4, 26);
            if (h[30+n-1] == '/') c[38] = 16;
            tn_archive_le32(c+42, w->offsets[i]);
            memcpy(c+46, h+30, n);
            w->len += 46 + n;
        }
        uint8_t *end = w->bytes + w->len;
        memset(end, 0, 22);
        tn_archive_le32(end, 0x06054b50);
        tn_zput16(end+8, (unsigned)w->count);
        tn_zput16(end+10, (unsigned)w->count);
        tn_archive_le32(end+12, (uint32_t)w->central);
        tn_archive_le32(end+16, (uint32_t)base);
        w->len += 22;
        w->sealed = 1;
    }
    *(uintptr_t *)data_out = (uintptr_t)w->bytes;
    *(size_t *)length_out = w->len;
    return 0;
}
