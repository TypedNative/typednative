/* Included after the common HTTP parser and before the WebSocket upgrade. */
static bool http_request_target(const uint8_t *head, size_t method, size_t end,
                                size_t *authority_start, size_t *authority_len) {
    const uint8_t *target = head + method + 1;
    const size_t len = end - method - 1;
    if (len == 1 && target[0] == '*') return method == 7 && !memcmp(head, "OPTIONS", 7);
    if (http_origin_form(target, len)) return true;

    size_t scheme;
    if (len >= 7 && http_equal(target, 7, "http://")) scheme = 7;
    else if (len >= 8 && http_equal(target, 8, "https://")) scheme = 8;
    else return false;
    size_t boundary = scheme;
    while (boundary < len && target[boundary] != '/' && target[boundary] != '?') ++boundary;
    if (!http_valid_host(target + scheme, boundary - scheme) ||
        !http_uri_component(target + boundary, len - boundary, true)) return false;
    *authority_start = method + 1 + scheme;
    *authority_len = boundary - scheme;
    return true;
}

static int http_parse_request(tn_http_parser *p) {
    const uint8_t *head = p->head;
    size_t line_end = 0;
    while (head[line_end] != '\r') ++line_end;
    size_t method = 0;
    while (method < line_end && http_token(head[method])) ++method;
    if (!method || method == line_end || head[method] != ' ') return 400;
    size_t end = method + 1;
    while (end < line_end && head[end] != ' ') ++end;
    if (end == line_end || line_end - end != 9 || memcmp(head + end, " HTTP/", 6) ||
        !http_digit(head[end + 6]) || head[end + 7] != '.' || !http_digit(head[end + 8])) return 400;
    if (head[end + 6] != '1' || (head[end + 8] != '1' &&
        (head[end + 8] != '0' || !p->allow_http10))) return 505;
    p->request_minor = head[end + 8] - '0';
    const bool connect = method == 7 && !memcmp(head, "CONNECT", 7);
    if (connect) {
        if (!http_authority_valid(head + method + 1, end - method - 1, true)) return 400;
    } else if (!http_request_target(head, method, end, &p->authority_start, &p->authority_len)) {
        return 400;
    }

    bool host = false, expect = false;
    http_framing framing = {0};
    for (size_t at = line_end + 2; at < p->head_len - 2; at = line_end + 2) {
        line_end = at;
        while (head[line_end] != '\r') ++line_end;
        size_t name, first, last;
        const uint8_t *line = head + at;
        if (!http_field(line, line_end - at, &name, &first, &last)) return 400;
        const uint8_t *value = line + first;
        const size_t n = last - first;
        if (http_equal(line, name, "connection")) {
            p->peer_close |= http_has_token(value, n, "close");
        } else if (http_equal(line, name, "host")) {
            if (host || !http_valid_host(value, n)) return 400;
            host = true;
            if (!p->authority_len) {
                p->authority_start = at + first;
                p->authority_len = n;
            }
        } else if (http_equal(line, name, "expect")) {
            if (!p->request_minor || expect || !http_equal(value, n, "100-continue")) return 417;
            expect = true;
        } else if (http_parse_framing(&framing, line, name, value, n, p->request_minor != 0, false)) {
            return 400;
        }
    }
    if (p->request_minor && !host) return 400;
    if (connect) return 501; // Tunnels require an explicit proxy policy.
    if (framing.length > p->body_budget) return 413;
    p->method_len = method;
    p->target_len = end - method - 1;
    p->head_request = method == 4 && !memcmp(head, "HEAD", 4);
    p->remaining = framing.length;
    p->phase = framing.chunked ? HTTP_CHUNK_SIZE : framing.length ? HTTP_FIXED : HTTP_DONE;
    return expect && p->phase != HTTP_DONE ? 100 : 1;
}

void tn_http_request_configure(uintptr_t handle, uint64_t body_limit, int64_t allow_http10) {
    tn_http_parser *p = (tn_http_parser *)handle;
    p->body_budget = body_limit;
    p->allow_http10 = allow_http10 != 0;
}

int64_t tn_http_request_reusable(uintptr_t handle) {
    const tn_http_parser *p = (const tn_http_parser *)handle;
    return p->phase == HTTP_DONE && p->request_minor == 1 && !p->peer_close && !p->eof;
}

int64_t tn_http_request_reset(uintptr_t handle, uint64_t body_limit) {
    tn_http_parser *p = (tn_http_parser *)handle;
    if (!tn_http_request_reusable(handle)) return 0;
    const size_t limit = p->limit, pos = p->pos, end = p->end;
    const bool allow_http10 = p->allow_http10;
    // Clear message metadata, retaining the unconsumed range in the caller's buffer.
    memset(p, 0, offsetof(tn_http_parser, line));
    p->limit = limit;
    p->pos = pos;
    p->end = end;
    p->body_budget = body_limit;
    p->allow_http10 = allow_http10;
    p->request_minor = 1;
    return 1;
}

int64_t tn_http_request_version(uintptr_t handle) {
    return ((const tn_http_parser *)handle)->request_minor;
}

int64_t tn_http_request_buffered(uintptr_t handle) {
    const tn_http_parser* parser = (const tn_http_parser*)handle;
    return parser->pos < parser->end;
}

int64_t tn_http_request_step(uintptr_t handle, uintptr_t input) {
    const int64_t result = http_collect_head(handle, input, http_parse_request);
    if (result == HTTP_LIMIT) return 431;
    if (result == HTTP_INVALID) return 400;
    return result;
}

size_t tn_http_request_part_length(uintptr_t handle, int64_t part) {
    const tn_http_parser *p = (const tn_http_parser *)handle;
    return part == 2 ? p->authority_len : part == 1 ? p->target_len : p->method_len;
}

uintptr_t tn_http_request_part(uintptr_t handle, int64_t part) {
    const tn_http_parser *p = (const tn_http_parser *)handle;
    return (uintptr_t)(p->head + (part == 2 ? p->authority_start : part == 1 ? p->method_len + 1 : 0));
}

int64_t tn_http_is_head(uintptr_t handle) {
    return ((const tn_http_parser *)handle)->head_request;
}

static const char *http_reason(int64_t status) {
    switch (status) {
    case 200: return "OK";
    case 201: return "Created";
    case 204: return "No Content";
    case 205: return "Reset Content";
    case 304: return "Not Modified";
    case 400: return "Bad Request";
    case 403: return "Forbidden";
    case 404: return "Not Found";
    case 413: return "Content Too Large";
    case 417: return "Expectation Failed";
    case 426: return "Upgrade Required";
    case 431: return "Request Header Fields Too Large";
    case 500: return "Internal Server Error";
    case 501: return "Not Implemented";
    case 505: return "HTTP Version Not Supported";
    default: return "";
    }
}

int64_t tn_http_response_prefix(int64_t minor, int64_t status, int64_t framing, uint64_t length,
                               uintptr_t output, size_t cap, int64_t persistent) {
    if (status < 200 || status > 599 || (!minor && framing == 2)) return HTTP_INVALID;
    uint8_t *out = (uint8_t *)output;
    static const char protocol[] = "HTTP/1.1 ";
    static const char connection[] = "\r\nConnection: close\r\n";
    static const char chunked[] = "Transfer-Encoding: chunked\r\n";
    static const char content[] = "Content-Length: ";
    uint8_t number[20];
    const size_t digits = framing == 1 ? http_number(length, 10, number) : 0;
    const char *reason = http_reason(status);
    const size_t phrase = strlen(reason);
    size_t at = sizeof(protocol) - 1 + 4 + phrase;
    const size_t connection_len = persistent && minor ? 2 : sizeof(connection) - 1;
    const size_t end = at + connection_len;
    const size_t total = end + (framing == 2 ? sizeof(chunked) - 1 :
                                framing == 1 ? sizeof(content) - 1 + digits + 2 : 0);
    if (cap < total) return HTTP_LIMIT;
    memcpy(out, protocol, sizeof(protocol) - 1);
    out[7] = minor ? '1' : '0';
    out[9] = (uint8_t)('0' + status / 100);
    out[10] = (uint8_t)('0' + status / 10 % 10);
    out[11] = (uint8_t)('0' + status % 10);
    out[12] = ' ';
    memcpy(out + 13, reason, phrase);
    memcpy(out + at, connection, connection_len);
    if (framing == 2) {
        memcpy(out + end, chunked, sizeof(chunked) - 1);
    } else if (framing == 1) {
        memcpy(out + end, content, sizeof(content) - 1);
        at = end + sizeof(content) - 1;
        memcpy(out + at, number, digits);
        memcpy(out + at + digits, "\r\n", 2);
    }
    return (int64_t)total;
}

static int64_t http_rejection(int64_t minor, int64_t status, uintptr_t output, size_t cap) {
    const int64_t n = tn_http_response_prefix(minor, status, 1, 0, output, cap, 0);
    if (n < 0) return n;
    uint8_t *out = (uint8_t *)output;
    static const char version[] = "Sec-WebSocket-Version: 13\r\n";
    size_t at = (size_t)n;
    const size_t extra = status == 426 ? sizeof(version) - 1 : 0;
    if (cap - at < extra + 2) return HTTP_LIMIT;
    if (extra) memcpy(out + at, version, extra);
    at += extra;
    memcpy(out + at, "\r\n", 2);
    return (int64_t)(at + 2);
}

int64_t tn_http_request_rejection(uintptr_t handle, int64_t status, uintptr_t output, size_t cap) {
    return http_rejection(tn_http_request_version(handle), status, output, cap);
}
