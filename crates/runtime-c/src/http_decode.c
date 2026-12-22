/* Only the managed client opts into decoding. Feed inflate with de-framed
 * bytes and keep the lease until both HTTP and the checksum have finished. */
uLong ZEXPORT crc32(uLong previous, const Bytef *data, uInt count) {
    if (!data) return 0;
    uint32_t crc = ~(uint32_t)previous;
    while (count--) crc = crc_table[(crc ^ *data++) & 255] ^ (crc >> 8);
    return ~crc;
}

struct tn_http_decoder {
    z_stream stream;
    bool gzip, ended, drain;
    uint8_t buffer[8192];
};

static voidpf http_zalloc(voidpf ctx, uInt n, uInt width) {
    (void)ctx;
    return calloc(n, width);
}

static void http_zfree(voidpf ctx, voidpf ptr) {
    (void)ctx;
    free(ptr);
}

static void http_decoder_free(tn_http_decoder *decoder) {
    if (!decoder) return;
    inflateEnd(&decoder->stream);
    free(decoder);
}

/* Share checksum handling and bounded inflate buffers with HTTP/2 DATA. */
typedef int64_t (*http_body_source)(uintptr_t, uintptr_t, uintptr_t, size_t);
int64_t tn_http_inflate_body(tn_http_decoder **, http_body_source, uintptr_t, uintptr_t, uintptr_t, size_t);

void tn_http_inflater_free(tn_http_decoder *d) { http_decoder_free(d); }

tn_http_decoder *tn_http_inflater_new(int64_t coding) {
    tn_http_decoder *d = calloc(1, sizeof *d);
    if (!d) return 0;
    d->gzip = coding == 1;
    d->stream.zalloc = http_zalloc;
    d->stream.zfree = http_zfree;
    if (inflateInit2(&d->stream, d->gzip ? 31 : 15) != Z_OK) {
        free(d);
        return 0;
    }
    return d;
}

int64_t tn_http_decode(uintptr_t handle, int64_t coding) {
    tn_http_parser *p = (tn_http_parser *)handle;
    if (p->phase == HTTP_DONE || p->empty_content) return 1;
    if (p->decoder || p->phase == HTTP_HEAD) return 0;
    tn_http_decoder *d = tn_http_inflater_new(coding);
    if (!d) return 0;
    p->decoder = d;
    return 1;
}

int64_t tn_http_body_step(uintptr_t handle, uintptr_t input, uintptr_t output, size_t capacity) {
    tn_http_parser *p = (tn_http_parser *)handle;
    tn_http_decoder *d = p->decoder;
    if (!d || !capacity) return http_wire_step(handle, input, output, capacity);
    return tn_http_inflate_body(&p->decoder, http_wire_step, handle, input, output, capacity);
}

int64_t tn_http_inflate_body(tn_http_decoder **slot, http_body_source source,
                             uintptr_t handle, uintptr_t input, uintptr_t output, size_t capacity) {
    tn_http_decoder *d = *slot;
    z_stream *z = &d->stream;
    const uInt room = capacity > 32768 ? 32768 : (uInt)capacity;
    for (;;) {
        // A full output slice can leave pending output even without input.
        // Drain it before asking the transport for another frame.
        if (!z->avail_in && !d->drain) {
            int64_t n = source(handle, input, (uintptr_t)d->buffer, sizeof d->buffer);
            if (n < 0) return n;
            if (!n && d->ended) {
                *slot = NULL;
                http_decoder_free(d);
                return 0;
            }
            z->next_in = d->buffer;
            z->avail_in = (uInt)n;
        }
        if (d->ended) {
            if (!d->gzip || inflateReset(z) != Z_OK) return HTTP_INVALID;
            d->ended = false;
        }
        z->next_out = (Bytef *)output;
        z->avail_out = room;
        uInt before = z->avail_in;
        int rc = inflate(z, Z_NO_FLUSH);
        if (d->drain && !before && rc == Z_BUF_ERROR) {
            d->drain = false;
            continue;
        }
        d->drain = rc == Z_OK && !z->avail_out;
        if (rc != Z_OK && rc != Z_STREAM_END) return HTTP_INVALID;
        d->ended = rc == Z_STREAM_END;
        if (room != z->avail_out) return room - z->avail_out;
        if (!d->ended && before == z->avail_in) return HTTP_INVALID;
    }
}
