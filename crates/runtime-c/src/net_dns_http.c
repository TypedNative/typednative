/* Bounded HTTP/1.1 response decoding for DNS-over-HTTPS. */
enum {
    DOH_STATUS, DOH_HEADERS, DOH_FIXED, DOH_EOF_BODY, DOH_CHUNK_SIZE,
    DOH_CHUNK_DATA, DOH_CHUNK_END, DOH_TRAILERS, DOH_DONE, DOH_FAILED
};
enum { DOH_BODY_LIMIT = 65535, DOH_META_LIMIT = 16384, DOH_LINE_LIMIT = 8192 };

typedef struct {
    size_t length, remaining, line_length, metadata;
    int state, content_type, content_length, chunked, content_encoding, interim, cr;
    uint8_t line[DOH_LINE_LIMIT];
    uint8_t body[DOH_BODY_LIMIT];
} tn_doh_response;

static int tn_doh_equals(const uint8_t* text, size_t length, const char* expected) {
    if (length != strlen(expected)) return 0;
    for (size_t i = 0; i < length; ++i) {
        uint8_t value = text[i];
        if (value >= 'A' && value <= 'Z') value += 'a' - 'A';
        if (value != (uint8_t)expected[i]) return 0;
    }
    return 1;
}

static int tn_doh_token(uint8_t value) {
    if ((value >= 'a' && value <= 'z') || (value >= 'A' && value <= 'Z') ||
        (value >= '0' && value <= '9')) return 1;
    return value && strchr("!#$%&'*+-.^_|~", value) != NULL;
}

static int tn_doh_number(const uint8_t* data, size_t length, unsigned base, size_t* value) {
    *value = 0;
    if (!length) return 0;
    for (size_t i = 0; i < length; ++i) {
        uint8_t byte = data[i];
        unsigned digit = byte >= '0' && byte <= '9' ? byte - '0'
                       : byte >= 'A' && byte <= 'F' ? byte - 'A' + 10
                       : byte >= 'a' && byte <= 'f' ? byte - 'a' + 10 : base;
        if (digit >= base || *value > (DOH_BODY_LIMIT - digit) / base) return 0;
        *value = *value * base + digit;
    }
    return 1;
}

static int tn_doh_header(tn_doh_response* r, const uint8_t* line, size_t length) {
    size_t colon = 0;
    while (colon < length && tn_doh_token(line[colon])) ++colon;
    if (!colon || colon == length || line[colon] != ':') return 0;
    const uint8_t* value = line + colon + 1;
    size_t size = length - colon - 1;
    while (size && (*value == ' ' || *value == '\t')) { ++value; --size; }
    while (size && (value[size - 1] == ' ' || value[size - 1] == '\t')) --size;

    int trailers = r->state == DOH_TRAILERS;
    if (tn_doh_equals(line, colon, "content-type")) {
        if (trailers || r->content_type++ || !tn_doh_equals(value, size, "application/dns-message")) return 0;
    } else if (tn_doh_equals(line, colon, "content-length")) {
        if (trailers || r->content_length++ || r->chunked ||
            !tn_doh_number(value, size, 10, &r->remaining)) return 0;
    } else if (tn_doh_equals(line, colon, "transfer-encoding")) {
        if (trailers || r->chunked++ || r->content_length || !tn_doh_equals(value, size, "chunked")) return 0;
    } else if (tn_doh_equals(line, colon, "content-encoding")) {
        if (trailers || r->content_encoding++ || !tn_doh_equals(value, size, "identity")) return 0;
    }
    return 1;
}

static int tn_doh_line(tn_doh_response* r) {
    const uint8_t* line = r->line;
    size_t size = r->line_length;
    r->line_length = 0;
    switch (r->state) {
    case DOH_STATUS:
        if (size < 13 || (memcmp(line, "HTTP/1.1 ", 9) && memcmp(line, "HTTP/1.0 ", 9)) || line[12] != ' ')
            return 0;
        r->interim = line[9] == '1' && line[10] >= '0' && line[10] <= '9' &&
            line[11] >= '0' && line[11] <= '9' && memcmp(line + 9, "101", 3) != 0;
        if (!r->interim && memcmp(line + 9, "200", 3) != 0) return 0;
        r->state = DOH_HEADERS;
        return 1;
    case DOH_HEADERS:
        if (size) return tn_doh_header(r, line, size);
        if (r->interim) {
            if (r->content_length || r->chunked) return 0;
            r->state = DOH_STATUS;
            r->content_type = r->content_encoding = 0;
            return 1;
        }
        if (!r->content_type || (r->content_length && r->remaining < 12)) return 0;
        r->state = r->chunked ? DOH_CHUNK_SIZE : r->content_length ? DOH_FIXED : DOH_EOF_BODY;
        return 1;
    case DOH_CHUNK_SIZE: {
        size_t digits = 0;
        while (digits < size && line[digits] != ';') ++digits;
        if (!tn_doh_number(line, digits, 16, &r->remaining) || r->remaining > DOH_BODY_LIMIT - r->length)
            return 0;
        r->state = r->remaining ? DOH_CHUNK_DATA : DOH_TRAILERS;
        return 1;
    }
    case DOH_CHUNK_END:
        if (size) return 0;
        r->state = DOH_CHUNK_SIZE;
        return 1;
    case DOH_TRAILERS:
        if (size) return tn_doh_header(r, line, size);
        r->state = DOH_DONE;
        return 1;
    default:
        return 0;
    }
}

int64_t tn_net_doh_response_new(void) {
    tn_doh_response* r = calloc(1, sizeof *r);
    return r ? (int64_t)(intptr_t)r : -NE_OTHER;
}

int64_t tn_net_doh_response_feed(int64_t handle, const uint8_t* data, int64_t length, int64_t eof) {
    if (handle <= 0 || length < 0 || length > INT_MAX || (length && !data)) return -NE_INVALID;
    tn_doh_response* r = (tn_doh_response*)(intptr_t)handle;
    for (size_t i = 0, size = (size_t)length; i < size;) {
        if (r->state == DOH_FIXED || r->state == DOH_CHUNK_DATA || r->state == DOH_EOF_BODY) {
            size_t count = size - i;
            if (r->state != DOH_EOF_BODY && count > r->remaining) count = r->remaining;
            if (count > DOH_BODY_LIMIT - r->length) goto fail;
            memcpy(r->body + r->length, data + i, count);
            r->length += count;
            i += count;
            if (r->state != DOH_EOF_BODY && !(r->remaining -= count))
                r->state = r->state == DOH_FIXED ? DOH_DONE : DOH_CHUNK_END;
            continue;
        }
        if (r->state >= DOH_DONE || ++r->metadata > DOH_META_LIMIT) goto fail;
        uint8_t byte = data[i++];
        if (r->cr) {
            r->cr = 0;
            if (byte != '\n' || !tn_doh_line(r)) goto fail;
        } else if (byte == '\r') {
            r->cr = 1;
        } else {
            if ((byte < 32 && byte != '\t') || byte == 127 || r->line_length == DOH_LINE_LIMIT) goto fail;
            r->line[r->line_length++] = byte;
        }
    }
    if (eof && r->state == DOH_EOF_BODY) r->state = DOH_DONE;
    if (r->state == DOH_DONE && r->length >= 12) return 1;
    if (eof || r->state >= DOH_DONE) goto fail;
    return 0;
fail:
    r->state = DOH_FAILED;
    return -NE_STATE;
}

int64_t tn_net_doh_response_body(int64_t handle, uint8_t* out, int64_t capacity) {
    if (handle <= 0 || !out || capacity < 0) return -NE_INVALID;
    tn_doh_response* r = (tn_doh_response*)(intptr_t)handle;
    if (r->state != DOH_DONE || (int64_t)r->length > capacity) return -NE_STATE;
    memcpy(out, r->body, r->length);
    return (int64_t)r->length;
}

void tn_net_doh_response_close(int64_t handle) {
    if (handle > 0) free((tn_doh_response*)(intptr_t)handle);
}

/* Accept an origin-form path and optional fixed query parameters. HTTPS origin
   and HTTP Host use the same validated DNS identity. */
int64_t tn_net_doh_request(const uint8_t* host, int64_t host_len, int64_t port,
                           const uint8_t* path, int64_t path_len, const uint8_t* query, int64_t query_len,
                           uint8_t* out, int64_t capacity) {
    if (!tn_dns_cares_hostname(host, host_len) || port < 1 || port > UINT16_MAX ||
        !path || path_len < 1 || path_len > 2048 || path[0] != '/' || (path_len > 1 && path[1] == '/') ||
        !query || query_len < 12 || query_len > 271 || !out || capacity < 1 || capacity > INT_MAX)
        return -NE_INVALID;
    for (int64_t i = 0; i < path_len; ++i) {
        uint8_t byte = path[i];
        if (byte == '%' && (i + 2 >= path_len ||
            !path[i+1] || !strchr("0123456789ABCDEFabcdef", path[i+1]) ||
            !path[i+2] || !strchr("0123456789ABCDEFabcdef", path[i+2]))) return -NE_INVALID;
        int alnum = (byte >= 'a' && byte <= 'z') || (byte >= 'A' && byte <= 'Z') || (byte >= '0' && byte <= '9');
        if (!alnum && (!byte || !strchr("-._~!$&'()*+,;=:@/?%", byte))) return -NE_INVALID;
    }
    char authority_port[8] = "";
    if (port != 443) snprintf(authority_port, sizeof authority_port, ":%u", (unsigned)port);
    int size = snprintf((char*)out, (size_t)capacity,
                        "POST %.*s HTTP/1.1\r\nHost: %.*s%s\r\n"
                        "Accept: application/dns-message\r\nContent-Type: application/dns-message\r\n"
                        "Content-Length: %u\r\nConnection: close\r\n\r\n",
                        (int)path_len, path, (int)host_len, host, authority_port, (unsigned)query_len);
    if (size < 0 || size >= capacity || query_len > capacity - size) return -NE_TOOBIG;
    memcpy(out + size, query, (size_t)query_len);
    return size + query_len;
}
