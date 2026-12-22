/* Parsed URL offsets borrow the caller's text only during this call. */
static bool http_numeric_host(const uint8_t *bytes, size_t len) {
    // Reject alternate numbers libc might send straight to an IP instead of DNS.
    size_t i = 0;
    while (i < len) {
        const bool hex = len - i > 2 && bytes[i] == '0' && (bytes[i + 1] | 32) == 'x';
        if (hex) i += 2;
        const size_t start = i;
        while (i < len && bytes[i] != '.') {
            if (hex ? http_hex(bytes[i]) < 0 : !http_digit(bytes[i])) return false;
            ++i;
        }
        if (i == start) return false;
        if (i < len) ++i;
    }
    return len != 0;
}

int64_t tn_http_dns_numeric(uintptr_t bytes, size_t len) {
    return http_numeric_host((const uint8_t *)bytes, len);
}

static int64_t http_url_resource(const uint8_t *text, size_t length, size_t *fragment) {
    const uint8_t *marker = memchr(text, '#', length);
    *fragment = marker ? (size_t)(marker - text) : length;
    if (!http_uri_component(text, *fragment, true)) return -3;
    if (marker && !http_uri_component(marker + 1, length - *fragment - 1, true)) return -4;
    return 0;
}

int64_t tn_http_url_resource(uintptr_t input, size_t length) {
    if (length > INT64_MAX) return -3;
    size_t fragment;
    const int64_t result = http_url_resource((const uint8_t *)input, length, &fragment);
    return result ? result : (int64_t)fragment;
}

int64_t tn_http_url_parts(uintptr_t input, size_t len, uintptr_t output, uintptr_t address) {
    const uint8_t *text = (const uint8_t *)input;
    size_t *parts = (size_t *)output;
    uint8_t *ip = (uint8_t *)address;
    enum { URL_SCHEME = -1, URL_AUTHORITY = -2 };
    size_t first = 0, scheme;
    unsigned port;
    while (first < len && text[first] != ':') ++first;
    if (len - first < 3 || text[first + 1] != '/' || text[first + 2] != '/') return URL_SCHEME;
    if (http_equal(text, first, "http")) { scheme = 1; port = 80; }
    else if (http_equal(text, first, "https")) { scheme = 2; port = 443; }
    else if (http_equal(text, first, "ws")) { scheme = 3; port = 80; }
    else if (http_equal(text, first, "wss")) { scheme = 4; port = 443; }
    else return URL_SCHEME;

    first += 3;
    size_t tail = first;
    while (tail < len && text[tail] != '/' && text[tail] != '?' && text[tail] != '#') ++tail;
    if (tail == first) return URL_AUTHORITY;
    size_t at = first, host_len, family = 0;
    if (text[first] == '[') {
        const uint8_t *close = memchr(text + first + 1, ']', tail - first - 1);
        if (!close) return URL_AUTHORITY;
        ++first;
        host_len = (size_t)(close - text) - first;
        if (!http_ipv6(text + first, host_len, ip)) return URL_AUTHORITY;
        at = first + host_len + 1;
        family = 6;
    } else {
        while (at < tail && text[at] != ':') ++at;
        host_len = at - first;
        if (!host_len) return URL_AUTHORITY;
        if (http_ipv4(text + first, host_len, ip)) {
            family = 4;
        } else {
            if (http_numeric_host(text + first, host_len)) return URL_AUTHORITY;
            for (size_t i = first; i < at; ++i) {
                const unsigned c = text[i];
                if (c < 128 && !http_alpha(c) && !http_digit(c) && c != '-' && c != '.')
                    return URL_AUTHORITY;
            }
        }
    }
    if (at < tail && (text[at] != ':' || !http_parse_port(text + at + 1, tail - at - 1, &port) || !port))
        return URL_AUTHORITY;

    size_t fragment;
    const int64_t result = http_url_resource(text + tail, len - tail, &fragment);
    if (result) return result;
    fragment += tail;

    parts[0] = scheme;
    parts[1] = first;
    parts[2] = host_len;
    parts[3] = port;
    parts[4] = tail;
    parts[5] = fragment;
    parts[6] = family;
    return 0;
}

/* The input is a validated origin-form target. On a length-only probe,
   return zero when its path already has no dot segments. */
size_t tn_http_url_normalize_target(uintptr_t input, size_t length, uintptr_t output) {
    const uint8_t *target = (const uint8_t *)input;
    const uint8_t *query = memchr(target, '?', length);
    const size_t path_length = query ? (size_t)(query - target) : length;
    uint8_t *out = (uint8_t *)output;
    size_t written = 0;

    for (size_t slash = 0; slash < path_length;) {
        size_t end = slash + 1;
        while (end < path_length && target[end] != '/') ++end;
        const size_t segment_length = end - slash - 1;
        const bool dot = segment_length == 1 && target[slash + 1] == '.';
        const bool parent = segment_length == 2 &&
                            target[slash + 1] == '.' && target[slash + 2] == '.';
        if (!out) {
            if (dot || parent) return 1;
        } else if (dot || parent) {
            if (parent) {
                while (written && out[--written] != '/') {}
            }
            if (end == path_length) out[written++] = '/';
        } else {
            memcpy(out + written, target + slash, end - slash);
            written += end - slash;
        }
        slash = end;
    }
    if (!out) return 0;
    memcpy(out + written, target + path_length, length - path_length);
    return written + (length - path_length);
}
