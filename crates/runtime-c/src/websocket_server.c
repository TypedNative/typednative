
static bool ws_key_valid(const uint8_t *key, size_t len) {
    if (len != 24 || key[22] != '=' || key[23] != '=') return false;
    for (size_t i = 0; i < 22; ++i) {
        const unsigned c = key[i];
        if (!http_alpha(c) && !http_digit(c) && c != '+' && c != '/') return false;
    }
    return key[21] == 'A' || key[21] == 'Q' || key[21] == 'g' || key[21] == 'w';
}

static int ws_parse_request(tn_http_parser *p, const uint8_t *target, size_t target_len,
                            const uint8_t *origin, size_t origin_len) {
    const uint8_t *head = p->head;
    size_t end = 0;
    while (head[end] != '\r') ++end;
    static const char version[] = " HTTP/1.1";
    const size_t suffix = sizeof(version) - 1;
    if (end <= 4 + suffix || memcmp(head, "GET ", 4) ||
        memcmp(head + end - suffix, version, suffix)) return 400;
    const size_t resource_len = end - 4 - suffix;
    if (!http_origin_form(head + 4, resource_len)) return 400;
    const bool target_matches = resource_len == target_len && !memcmp(head + 4, target, target_len);
    bool host = false, upgrade = false, connection = false, version_seen = false, version_ok = false;
    bool length = false, origin_seen = false, origin_matches = false;
    const uint8_t *key = NULL;
    for (size_t at = end + 2; at < p->head_len - 2; at = end + 2) {
        end = at;
        while (head[end] != '\r') ++end;
        size_t name, first, last;
        const uint8_t *line = head + at;
        if (!http_field(line, end - at, &name, &first, &last)) return 400;
        const uint8_t *value = line + first;
        const size_t n = last - first;
        if (http_equal(line, name, "host")) {
            if (host || !http_valid_host(value, n)) return 400;
            host = true;
        } else if (http_equal(line, name, "upgrade")) {
            if (upgrade || !http_equal(value, n, "websocket")) return 400;
            upgrade = true;
        } else if (http_equal(line, name, "connection")) {
            size_t pos = 0;
            while (pos < n) {
                while (pos < n && http_ows(value[pos])) ++pos;
                const size_t begin = pos;
                while (pos < n && http_token(value[pos])) ++pos;
                connection |= http_equal(value + begin, pos - begin, "upgrade");
                while (pos < n && http_ows(value[pos])) ++pos;
                if (pos < n && value[pos++] != ',') return 400;
            }
        } else if (http_equal(line, name, "sec-websocket-key")) {
            if (key || !ws_key_valid(value, n)) return 400;
            key = value;
        } else if (http_equal(line, name, "sec-websocket-version")) {
            if (version_seen || n == 0 || n > 3 || (n > 1 && value[0] == '0')) return 400;
            for (size_t i = 0; i < n; ++i) if (!http_digit(value[i])) return 400;
            version_seen = true;
            version_ok = n == 2 && !memcmp(value, "13", 2);
        } else if (http_equal(line, name, "origin")) {
            if (origin_seen || !n) return 400;
            origin_seen = true;
            origin_matches = origin && n == origin_len && !memcmp(value, origin, n);
        } else if (http_equal(line, name, "transfer-encoding")) {
            return 400;
        } else if (http_equal(line, name, "content-length")) {
            uint64_t bytes;
            if (length || !http_decimal(value, n, &bytes) || bytes != 0) return 400;
            length = true;
        }
    }
    if (!host || !upgrade || !connection || !key || !version_seen) return 400;
    if (!version_ok) return 426;
    if (!target_matches) return 404;
    if (origin && !origin_matches) return 403;
    ws_accept(key, p->ws_accept);
    return 101;
}

int64_t tn_http_ws_server_step(uintptr_t handle, uintptr_t input, uintptr_t target, size_t target_len,
                                uintptr_t origin, size_t origin_len) {
    tn_http_parser *p = (tn_http_parser *)handle;
    const int64_t n = http_collect_head(handle, input, NULL);
    if (n == HTTP_LIMIT) return 431;
    if (n == HTTP_INVALID) return 400;
    if (n < 0) return n;
    return ws_parse_request(p, (const uint8_t *)target, target_len, (const uint8_t *)origin, origin_len);
}

int64_t tn_http_ws_server_reply(uintptr_t handle, int64_t status, uintptr_t output, size_t cap) {
    const tn_http_parser *p = (const tn_http_parser *)handle;
    uint8_t *out = (uint8_t *)output;
    if (status == 101) {
        static const char switching[] = "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n"
                                        "Connection: Upgrade\r\nSec-WebSocket-Accept: ";
        const size_t n = sizeof(switching) - 1;
        if (cap < n + sizeof(p->ws_accept) + 4) return HTTP_LIMIT;
        memcpy(out, switching, n);
        memcpy(out + n, p->ws_accept, sizeof(p->ws_accept));
        memcpy(out + n + sizeof(p->ws_accept), "\r\n\r\n", 4);
        return (int64_t)(n + sizeof(p->ws_accept) + 4);
    }
    return http_rejection(1, status, output, cap);
}
