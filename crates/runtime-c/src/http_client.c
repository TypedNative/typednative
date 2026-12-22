#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#if !defined(TN_HTTP_SCALAR) && (defined(__SSE2__) || defined(_M_X64))
#include <emmintrin.h>
#define TN_HTTP_SSE2 1
#endif

enum { HTTP_NEED = -1, HTTP_INVALID = -2, HTTP_LIMIT = -3, HTTP_EOF = -4, HTTP_UNSUPPORTED = -5,
       HTTP_BODY_LIMIT = -9 };
enum { HTTP_HEAD, HTTP_FIXED, HTTP_CLOSE_BODY, HTTP_CHUNK_SIZE, HTTP_CHUNK_DATA,
       HTTP_CHUNK_CR, HTTP_CHUNK_LF, HTTP_TRAILER, HTTP_DONE };
enum { HTTP_MAX_LINE = 4096, HTTP_MAX_INFORMATIONAL = 32 };

typedef struct tn_http_decoder tn_http_decoder;
static void http_decoder_free(tn_http_decoder *decoder);

typedef struct {
    tn_http_decoder *decoder;
    size_t limit, metadata, head_len, pos, end, line_len, method_len, target_len;
    size_t authority_start, authority_len, head_offset, trailer_start;
    size_t informational_end[HTTP_MAX_INFORMATIONAL];
    uint64_t remaining, body_budget;
    int status, phase, informationals, request_minor;
    bool eof, head_request, upgrade, empty_content, allow_http10, wait_continue;
    bool peer_close;
    uint8_t ws_accept[28];
    uint8_t line[HTTP_MAX_LINE];
    uint8_t head[];
} tn_http_parser;

static bool http_alpha(unsigned c) {
    c |= 32;
    return c >= 'a' && c <= 'z';
}

static bool http_digit(unsigned c) { return c >= '0' && c <= '9'; }

static bool http_token(unsigned c) {
    return http_alpha(c) || http_digit(c) ||
           (c && c < 128 && strchr("!#$%&'*+-.^_\x60|~", (int)c) != NULL);
}

int64_t tn_http_method_valid(uintptr_t input, size_t len) {
    const uint8_t *token = (const uint8_t *)input;
    for (size_t i = 0; i < len; ++i) if (!http_token(token[i])) return 0;
    return len != 0;
}

static bool http_equal(const uint8_t *p, size_t n, const char *s) {
    if (strlen(s) != n) return false;
    for (size_t i = 0; i < n; ++i) {
        unsigned c = p[i];
        if (c >= 'A' && c <= 'Z') c += 'a' - 'A';
        if (c != (unsigned char)s[i]) return false;
    }
    return true;
}

static bool http_ows(unsigned c) { return c == ' ' || c == '\t'; }

static bool http_has_token(const uint8_t *bytes, size_t len, const char *target) {
    for (size_t i = 0; i < len;) {
        while (i < len && http_ows(bytes[i])) ++i;
        const size_t first = i;
        while (i < len && bytes[i] != ',') ++i;
        size_t last = i;
        while (last > first && http_ows(bytes[last - 1])) --last;
        if (http_equal(bytes + first, last - first, target)) return true;
        if (i < len) ++i;
    }
    return false;
}

static bool http_field_byte(unsigned c) { return c == '\t' || (c >= ' ' && c != 127); }

static bool http_field_value(const uint8_t *value, size_t length) {
    size_t i = 0;
#if TN_HTTP_SSE2
    const __m128i low = _mm_set1_epi8(31);
    const __m128i tab = _mm_set1_epi8('\t');
    const __m128i del = _mm_set1_epi8(127);
    for (; length - i >= 16; i += 16) {
        const __m128i bytes = _mm_loadu_si128((const __m128i *)(value + i));
        const __m128i controls = _mm_cmpeq_epi8(_mm_max_epu8(bytes, low), low);
        const __m128i invalid = _mm_or_si128(_mm_andnot_si128(_mm_cmpeq_epi8(bytes, tab), controls),
                                           _mm_cmpeq_epi8(bytes, del));
        if (_mm_movemask_epi8(invalid)) return false;
    }
#endif
    for (; i < length; ++i) if (!http_field_byte(value[i])) return false;
    return true;
}

static size_t http_number(uint64_t value, unsigned radix, uint8_t *out) {
    static const char digits[] = "0123456789abcdef";
    uint8_t reversed[20];
    size_t count = 0;
    do {
        reversed[count++] = (uint8_t)digits[value % radix];
        value /= radix;
    } while (value);
    for (size_t i = 0; i < count; ++i) out[i] = reversed[count - i - 1];
    return count;
}

size_t tn_http_chunk_prefix(uint64_t length, uintptr_t output) {
    uint8_t *out = (uint8_t *)output;
    const size_t count = http_number(length, 16, out);
    memcpy(out + count, "\r\n", 2);
    return count + 2;
}

static int http_hex(unsigned c) {
    if (http_digit(c)) return (int)(c - '0');
    c |= 32;
    return c >= 'a' && c <= 'f' ? (int)(c - 'a' + 10) : -1;
}

static bool http_unreserved(unsigned c) {
    return http_alpha(c) || http_digit(c) || (c && c < 128 && strchr("-._~", (int)c));
}

static bool http_sub_delim(unsigned c) {
    return c && c < 128 && strchr("!$&'()*+,;=", (int)c);
}

static bool http_uri_component(const uint8_t *text, size_t len, bool resource) {
    for (size_t i = 0; i < len; ++i) {
        const unsigned c = text[i];
        if (http_unreserved(c) || (http_sub_delim(c) && (resource || c != ','))) continue;
        if (resource && c && c < 128 && strchr(":/?@", (int)c)) continue;
        if (c != '%' || len - i < 3 || http_hex(text[i + 1]) < 0 || http_hex(text[i + 2]) < 0)
            return false;
        i += 2;
    }
    return true;
}

static bool http_ipv4(const uint8_t *bytes, size_t len, uint8_t *out) {
    size_t at = 0;
    for (unsigned i = 0; i < 4; ++i) {
        if (at == len || !http_digit(bytes[at])) return false;
        const size_t first = at;
        unsigned value = 0;
        do {
            value = value * 10 + bytes[at++] - '0';
            if (value > 255 || (at - first > 1 && bytes[first] == '0')) return false;
        } while (at < len && http_digit(bytes[at]));
        if (out) out[i] = (uint8_t)value;
        if (i == 3) return at == len;
        if (at == len || bytes[at++] != '.') return false;
    }
    return false;
}

static bool http_ipv6(const uint8_t *bytes, size_t len, uint8_t *out) {
    uint8_t groups[16];
    size_t at = 0, used = 0, gap = sizeof(groups);
    if (len >= 2 && bytes[0] == ':' && bytes[1] == ':') {
        at = 2;
        gap = 0;
    }
    while (at < len) {
        const size_t first = at;
        while (at < len && bytes[at] != ':') ++at;
        const size_t n = at - first;
        if (!n || used == sizeof(groups)) return false;
        if (memchr(bytes + first, '.', n)) {
            if (at != len || used > sizeof(groups) - 4 || !http_ipv4(bytes + first, n, groups + used))
                return false;
            used += 4;
            break;
        }
        if (n > 4) return false;
        unsigned value = 0;
        for (size_t i = first; i < at; ++i) {
            const int digit = http_hex(bytes[i]);
            if (digit < 0) return false;
            value = (value << 4) | (unsigned)digit;
        }
        groups[used++] = (uint8_t)(value >> 8);
        groups[used++] = (uint8_t)value;
        if (at == len) break;
        if (++at == len) return false;
        if (bytes[at] == ':') {
            if (gap != sizeof(groups)) return false;
            gap = used;
            ++at;
        }
    }
    if (gap == sizeof(groups)) {
        if (used != sizeof(groups)) return false;
    } else {
        if (used == sizeof(groups)) return false;
        const size_t compressed = sizeof(groups) - used;
        memmove(groups + gap + compressed, groups + gap, used - gap);
        memset(groups + gap, 0, compressed);
    }
    if (out) memcpy(out, groups, sizeof(groups));
    return true;
}

static bool http_parse_port(const uint8_t *bytes, size_t len, unsigned *out) {
    if (!len) return false;
    unsigned port = 0;
    for (size_t i = 0; i < len; ++i) {
        if (!http_digit(bytes[i])) return false;
        port = port * 10 + bytes[i] - '0';
        if (port > 65535) return false;
    }
    *out = port;
    return true;
}

static bool http_authority_valid(const uint8_t *host, size_t len, bool port_required) {
    if (!len) return false;
    size_t at = 0;
    if (host[0] == '[') {
        const uint8_t *end = memchr(host + 1, ']', len - 1);
        if (!end || !http_ipv6(host + 1, (size_t)(end - host - 1), NULL)) return false;
        at = (size_t)(end - host) + 1;
    } else {
        while (at < len && host[at] != ':') ++at;
        if (!at || !http_uri_component(host, at, false)) return false;
    }
    if (at == len) return !port_required;
    if (host[at++] != ':' || at == len) return false;
    unsigned port = 0;
    for (; at < len; ++at) {
        if (!http_digit(host[at])) return false;
        port = port * 10 + host[at] - '0';
        if (port > 65535) return false;
    }
    return true;
}

static bool http_valid_host(const uint8_t *host, size_t len) {
    return http_authority_valid(host, len, false);
}

static bool http_origin_form(const uint8_t *target, size_t len) {
    return len && target[0] == '/' && http_uri_component(target, len, true);
}

static int64_t http_write_request(uintptr_t host_ptr, size_t host_len, uintptr_t target_ptr, size_t target_len,
                                  const uint8_t *method, size_t method_len, int64_t framing, uint64_t length,
                                  int64_t expect_continue, uintptr_t out_ptr, size_t cap, int64_t persistent) {
    const uint8_t *host = (const uint8_t *)host_ptr, *target = (const uint8_t *)target_ptr;
    uint8_t *out = (uint8_t *)out_ptr;
    static const char middle[] = " HTTP/1.1\r\nHost: ";
    static const char end[] = "\r\nConnection: close\r\n";
    static const char chunked[] = "Transfer-Encoding: chunked\r\n";
    static const char content[] = "Content-Length: ";
    static const char expect[] = "Expect: 100-continue\r\n";
    uint8_t decimal[20];
    const size_t digits = framing == 1 ? http_number(length, 10, decimal) : 0;
    const size_t body_header = framing == 2 ? sizeof(chunked) - 1 :
        framing == 1 ? sizeof(content) - 1 + digits + 2 : 0;
    if (!host_len || !target_len || target[0] != '/') return HTTP_INVALID;
    const size_t b = sizeof(middle) - 1, e = persistent ? 2 : sizeof(end) - 1;
    const size_t fixed = 1 + b + e + body_header + (expect_continue ? sizeof(expect) - 1 : 0) + 2;
    if (cap < fixed || method_len > cap - fixed || host_len > cap - fixed - method_len ||
        target_len > cap - fixed - method_len - host_len) return HTTP_LIMIT;
    const size_t m = method_len + 1;
    if (!http_valid_host(host, host_len) || !http_origin_form(target, target_len))
        return HTTP_INVALID;
    memcpy(out, method, method_len);
    out[method_len] = ' ';
    memcpy(out + m, target, target_len);
    memcpy(out + m + target_len, middle, b);
    memcpy(out + m + target_len + b, host, host_len);
    memcpy(out + m + target_len + b + host_len, end, e);
    size_t at = m + b + e + host_len + target_len;
    if (framing == 2) {
        memcpy(out + at, chunked, sizeof(chunked) - 1);
        at += sizeof(chunked) - 1;
    } else if (framing == 1) {
        memcpy(out + at, content, sizeof(content) - 1);
        at += sizeof(content) - 1;
        memcpy(out + at, decimal, digits);
        at += digits;
        memcpy(out + at, "\r\n", 2);
        at += 2;
    }
    if (expect_continue) {
        memcpy(out + at, expect, sizeof(expect) - 1);
        at += sizeof(expect) - 1;
    }
    return (int64_t)at;
}

int64_t tn_http_request(uintptr_t host, size_t host_len, uintptr_t target, size_t target_len,
                        int64_t method_id, int64_t framing, uint64_t length, int64_t expect_continue,
                        uintptr_t output, size_t capacity, int64_t persistent) {
    static const char *const methods[] = {"GET", "HEAD", "POST", "PUT"};
    static const size_t sizes[] = {3, 4, 4, 3};
    if (method_id < 0 || method_id > 3 || framing < 0 || framing > 2 ||
        ((method_id >= 2) != (framing != 0))) return HTTP_INVALID;
    return http_write_request(host, host_len, target, target_len,
        (const uint8_t *)methods[method_id], sizes[method_id], framing, length, expect_continue, output, capacity, persistent);
}

int64_t tn_http_request_token(uintptr_t host, size_t host_len, uintptr_t target, size_t target_len,
                              uintptr_t method_ptr, size_t method_len, int64_t framing, uint64_t length,
                              uintptr_t output, size_t capacity, int64_t persistent) {
    const uint8_t *method = (const uint8_t *)method_ptr;
    if (method_len > capacity) return HTTP_LIMIT;
    if (!tn_http_method_valid(method_ptr, method_len) || framing < 0 || framing > 2 ||
        (method_len == 7 && !memcmp(method, "CONNECT", 7)) ||
        (framing != 0 && ((method_len == 4 && !memcmp(method, "HEAD", 4)) ||
                           (method_len == 3 && !memcmp(method, "GET", 3))))) return HTTP_INVALID;
    return http_write_request(host, host_len, target, target_len,
        method, method_len, framing, length, 0, output, capacity, persistent);
}

int64_t tn_http_request_field(uintptr_t name_ptr, size_t name_len, uintptr_t value_ptr, size_t value_len,
                              uintptr_t output, size_t capacity) {
    const uint8_t *name = (const uint8_t *)name_ptr, *value = (const uint8_t *)value_ptr;
    uint8_t *out = (uint8_t *)output;
    static const char *const reserved[] = {
        "host", "content-length", "transfer-encoding", "connection", "expect", "trailer", "upgrade"
    };
    if (!name_len) return HTTP_INVALID;
    for (size_t i = 0; i < name_len; ++i) if (!http_token(name[i])) return HTTP_INVALID;
    for (size_t i = 0; i < sizeof(reserved) / sizeof(*reserved); ++i)
        if (http_equal(name, name_len, reserved[i])) return HTTP_INVALID;
    if (!http_field_value(value, value_len)) return HTTP_INVALID;
    if (capacity < 4 || name_len > capacity - 4 || value_len > capacity - 4 - name_len)
        return HTTP_LIMIT;
    memcpy(out, name, name_len);
    memcpy(out + name_len, ": ", 2);
    if (value_len) memcpy(out + name_len + 2, value, value_len);
    memcpy(out + name_len + value_len + 2, "\r\n", 2);
    return (int64_t)(name_len + value_len + 4);
}

uintptr_t tn_http_open(size_t limit, int64_t head) {
    if (limit < 16 || limit > 1024 * 1024) return 0;
    tn_http_parser *p = calloc(1, sizeof(*p) + limit);
    if (!p) return 0;
    p->limit = limit;
    p->body_budget = UINT64_MAX;
    p->request_minor = 1;
    p->head_request = head != 0;
    return (uintptr_t)p;
}

void tn_http_close(uintptr_t handle) { if (handle) http_decoder_free(((tn_http_parser *)handle)->decoder);
    free((void *)handle); }

void tn_http_input(uintptr_t handle, size_t length) {
    tn_http_parser *p = (tn_http_parser *)handle;
    p->pos = 0;
    p->end = length;
    p->eof = length == 0;
}

int64_t tn_http_status(uintptr_t handle) { return ((tn_http_parser *)handle)->status; }
int64_t tn_http_response_version(uintptr_t handle) {
    const tn_http_parser *p = (const tn_http_parser *)handle;
    if (p->status == 0) return HTTP_NEED;
    return p->head[p->head_offset + 7] - '0';
}

size_t tn_http_head_length(uintptr_t handle) { return ((tn_http_parser *)handle)->head_len; }

void tn_http_copy_head(uintptr_t handle, uintptr_t out) {
    const tn_http_parser *p = (const tn_http_parser *)handle;
    memcpy((void *)out, p->head + p->head_offset, p->head_len);
}

void tn_http_wait_continue(uintptr_t handle) {
    ((tn_http_parser *)handle)->wait_continue = true;
}

size_t tn_http_informational_head_length(uintptr_t handle, size_t index) {
    const tn_http_parser *p = (const tn_http_parser *)handle;
    if (index >= (size_t)p->informationals) return 0;
    const size_t start = index ? p->informational_end[index - 1] : 0;
    return p->informational_end[index] - start;
}

void tn_http_informational_head_copy(uintptr_t handle, size_t index, uintptr_t out) {
    const tn_http_parser *p = (const tn_http_parser *)handle;
    const size_t length = tn_http_informational_head_length(handle, index);
    if (!length) return;
    const size_t start = index ? p->informational_end[index - 1] : 0;
    memcpy((void *)out, p->head + start, length);
}

static bool http_field(const uint8_t *line, size_t length, size_t *name, size_t *value, size_t *end) {
    size_t at = 0;
    while (at < length && http_token(line[at])) ++at;
    if (at == 0 || at == length || line[at] != ':') return false;
    *name = at++;
    while (at < length && http_ows(line[at])) ++at;
    *value = at;
    if (!http_field_value(line + at, length - at)) return false;
    while (length > *value && http_ows(line[length - 1])) --length;
    *end = length;
    return true;
}

static bool http_decimal(const uint8_t *bytes, size_t n, uint64_t *value) {
    if (n == 0) return false;
    uint64_t number = 0;
    for (size_t i = 0; i < n; ++i) {
        if (!http_digit(bytes[i]) || number > (UINT64_MAX - (bytes[i] - '0')) / 10) return false;
        number = number * 10 + bytes[i] - '0';
    }
    *value = number;
    return true;
}

typedef struct {
    uint64_t length;
    bool length_seen, chunked;
} http_framing;

static int http_parse_framing(http_framing *framing, const uint8_t *line, size_t name,
                              const uint8_t *value, size_t len, bool allow_chunked,
                              bool allow_identical_lengths) {
    if (http_equal(line, name, "content-length")) {
        uint64_t n;
        if (!http_decimal(value, len, &n) || framing->chunked ||
            (framing->length_seen && (!allow_identical_lengths || n != framing->length)))
            return HTTP_INVALID;
        framing->length_seen = true;
        framing->length = n;
    } else if (http_equal(line, name, "transfer-encoding")) {
        if (framing->length_seen) return HTTP_INVALID;
        if (framing->chunked || !allow_chunked || !http_equal(value, len, "chunked"))
            return HTTP_UNSUPPORTED;
        framing->chunked = true;
    }
    return 0;
}

static bool ws_valid_upgrade(const tn_http_parser *p);

static int http_parse_head(tn_http_parser *p) {
    const uint8_t *head = p->head + p->head_offset;
    size_t line_end = 0;
    while (head[line_end] != '\r') ++line_end;
    if (line_end < 13 || memcmp(head, "HTTP/1.", 7) || (head[7] != '0' && head[7] != '1') ||
        head[8] != ' ' || !http_digit(head[9]) || !http_digit(head[10]) ||
        !http_digit(head[11]) || head[12] != ' ') return HTTP_INVALID;
    const int status = (head[9] - '0') * 100 + (head[10] - '0') * 10 + head[11] - '0';
    if (status < 100 || status > 599) return HTTP_INVALID;
    if (!http_field_value(head + 13, line_end - 13)) return HTTP_INVALID;
    http_framing framing = {0};
    bool close = false;
    for (size_t at = line_end + 2; at < p->head_len - 2;) {
        line_end = at;
        while (head[line_end] != '\r') ++line_end;
        const uint8_t *line = head + at;
        size_t name, value, end;
        if (!http_field(line, line_end - at, &name, &value, &end)) return HTTP_INVALID;
        if (status >= 200 && http_equal(line, name, "connection"))
            close |= http_has_token(line + value, end - value, "close");
        const int error = http_parse_framing(&framing, line, name, line + value, end - value,
                                             head[7] == '1', true);
        if (error) return error;
        at = line_end + 2;
    }
    if ((status < 200 || status == 204) && (framing.length_seen || framing.chunked))
        return HTTP_INVALID;
    if (status == 205 && framing.length) return HTTP_INVALID;
    if (status == 101) {
        if (!p->upgrade) return HTTP_UNSUPPORTED;
        if (head[7] != '1' || !ws_valid_upgrade(p)) return HTTP_INVALID;
        p->status = status;
        p->phase = HTTP_DONE;
        return 1;
    }
    if (status < 200) {
        if (p->informationals == HTTP_MAX_INFORMATIONAL) return HTTP_LIMIT;
        p->head_offset += p->head_len;
        p->informational_end[p->informationals++] = p->head_offset;
        p->head_len = 0;
        if (p->wait_continue && status == 100) {
            p->wait_continue = false;
            return 100;
        }
        return 0;
    }
    if (p->upgrade) return HTTP_INVALID;
    p->status = status;
    p->remaining = framing.length;
    p->empty_content = status == 205;
    if (p->head_request || status == 204 || status == 304 || (framing.length_seen && !framing.length))
        p->phase = HTTP_DONE;
    else if (framing.chunked) p->phase = HTTP_CHUNK_SIZE;
    else p->phase = framing.length_seen ? HTTP_FIXED : HTTP_CLOSE_BODY;
    p->peer_close = close || head[7] != '1' || p->phase == HTTP_CLOSE_BODY;
    return 1;
}

static int64_t http_collect_head(uintptr_t handle, uintptr_t input,
                                 int (*parse)(tn_http_parser *)) {
    tn_http_parser *p = (tn_http_parser *)handle;
    const uint8_t *bytes = (const uint8_t *)input;
    while (p->pos < p->end) {
        if (p->metadata == p->limit) return HTTP_LIMIT;
        uint8_t *head = p->head + p->head_offset;
#ifdef TN_HTTP_SSE2
        // Preserve a pending CR from the previous input and leave CR/LF to the scalar path.
        if (p->head_len == 0 || head[p->head_len - 1] != '\r') {
            size_t available = p->end - p->pos;
            if (available > p->limit - p->metadata) available = p->limit - p->metadata;
            const uint8_t *start = bytes + p->pos;
            size_t run = 0;
            const __m128i cr = _mm_set1_epi8('\r'), lf = _mm_set1_epi8('\n');
            while (available - run >= 16) {
                const __m128i block = _mm_loadu_si128((const __m128i *)(start + run));
                if (_mm_movemask_epi8(_mm_or_si128(_mm_cmpeq_epi8(block, cr), _mm_cmpeq_epi8(block, lf)))) break;
                _mm_storeu_si128((__m128i *)(head + p->head_len + run), block);
                run += 16;
            }
            p->pos += run;
            p->metadata += run;
            p->head_len += run;
            if (p->pos == p->end || p->metadata == p->limit) break;
        }
#endif
        const unsigned c = bytes[p->pos++];
        const size_t n = p->head_len;
        const bool was_cr = n != 0 && head[n - 1] == '\r';
        if (was_cr != (c == '\n')) return HTTP_INVALID;
        ++p->metadata;
        head[p->head_len++] = (uint8_t)c;
        if (p->head_len >= 4 && !memcmp(head + p->head_len - 4, "\r\n\r\n", 4)) {
            if (!parse) return 1;
            const int status = parse(p);
            if (status != 0) return status;
        }
    }
    if (p->metadata == p->limit) return HTTP_LIMIT;
    return p->eof ? HTTP_EOF : HTTP_NEED;
}

int64_t tn_http_head_step(uintptr_t handle, uintptr_t input) {
    return http_collect_head(handle, input, http_parse_head);
}

static bool http_chunk_size(const uint8_t *line, size_t length, uint64_t *size) {
    size_t at = 0;
    uint64_t n = 0;
    for (; at < length; ++at) {
        const int digit = http_hex(line[at]);
        if (digit < 0) break;
        if (n > (UINT64_MAX - (unsigned)digit) / 16) return false;
        n = n * 16 + (unsigned)digit;
    }
    if (!at) return false;
    while (at < length) {
        while (at < length && http_ows(line[at])) ++at;
        if (at == length || line[at++] != ';') return false;
        while (at < length && http_ows(line[at])) ++at;
        size_t first = at;
        while (at < length && http_token(line[at])) ++at;
        if (at == first) return false;
        size_t after_name = at;
        while (at < length && http_ows(line[at])) ++at;
        if (at == length || line[at] != '=') { at = after_name; continue; }
        ++at;
        while (at < length && http_ows(line[at])) ++at;
        if (at < length && line[at] == '"') {
            ++at;
            while (at < length && line[at] != '"') {
                if (line[at] == '\\') ++at;
                if (at == length || !http_field_byte(line[at++])) return false;
            }
            if (at == length) return false;
            ++at;
        } else {
            first = at;
            while (at < length && http_token(line[at])) ++at;
            if (at == first) return false;
        }
    }
    *size = n;
    return true;
}

int64_t tn_http_read_body_state(uintptr_t handle) {
    const tn_http_parser *p = (const tn_http_parser *)handle;
    if (p->phase == HTTP_HEAD) return 0;
    if (p->phase == HTTP_DONE && !p->decoder) return 2;
    return 1;
}

int64_t tn_http_response_reusable(uintptr_t handle) {
    const tn_http_parser *p = (const tn_http_parser *)handle;
    // The client never sends a second request before the first response finishes.
    return !p->decoder && p->phase == HTTP_DONE && !p->peer_close && !p->eof && !p->upgrade && p->pos == p->end;
}

int64_t tn_http_response_reset(uintptr_t handle, int64_t head) {
    tn_http_parser *p = (tn_http_parser *)handle;
    if (!tn_http_response_reusable(handle)) return 0;
    const size_t limit = p->limit;
    memset(p, 0, offsetof(tn_http_parser, line));
    p->limit = limit;
    p->body_budget = UINT64_MAX;
    p->request_minor = 1;
    p->head_request = head != 0;
    return 1;
}

int64_t tn_http_peer_close_status(uintptr_t handle) {
    const tn_http_parser *p = (const tn_http_parser *)handle;
    if (p->phase != HTTP_DONE) return 0;
    if (p->pos != p->end) return HTTP_INVALID;
    return p->eof ? 2 : 1;
}

static int64_t http_wire_step(uintptr_t handle, uintptr_t input, uintptr_t output, size_t capacity) {
    tn_http_parser *p = (tn_http_parser *)handle;
    const uint8_t *bytes = (const uint8_t *)input;
    if (!capacity) return 0;
    for (;;) {
        if (p->phase == HTTP_DONE) return 0;
        if (p->pos == p->end) {
            if (!p->eof) return HTTP_NEED;
            if (p->phase != HTTP_CLOSE_BODY) return HTTP_EOF;
            p->phase = HTTP_DONE;
            return 0;
        }
        if (p->phase == HTTP_FIXED || p->phase == HTTP_CLOSE_BODY || p->phase == HTTP_CHUNK_DATA) {
            if (p->empty_content) return HTTP_INVALID;
            size_t n = p->end - p->pos;
            if (n > capacity) n = capacity;
            if (p->phase != HTTP_CLOSE_BODY && p->remaining < n) n = (size_t)p->remaining;
            memcpy((void *)output, bytes + p->pos, n);
            p->pos += n;
            if (p->phase != HTTP_CLOSE_BODY) {
                p->remaining -= n;
                if (!p->remaining) p->phase = p->phase == HTTP_FIXED ? HTTP_DONE : HTTP_CHUNK_CR;
            }
            return (int64_t)n;
        }
        const unsigned c = bytes[p->pos++];
        if (p->phase == HTTP_CHUNK_CR || p->phase == HTTP_CHUNK_LF) {
            if (c != (p->phase == HTTP_CHUNK_CR ? '\r' : '\n')) return HTTP_INVALID;
            p->phase = p->phase == HTTP_CHUNK_CR ? HTTP_CHUNK_LF : HTTP_CHUNK_SIZE;
            continue;
        }
        if (p->phase == HTTP_TRAILER) {
            if (p->metadata == p->limit) return HTTP_LIMIT;
            p->head[p->metadata++] = (uint8_t)c;
        }
        if (p->line_len == sizeof(p->line) || p->line_len >= p->limit) return HTTP_LIMIT;
        const bool was_cr = p->line_len != 0 && p->line[p->line_len - 1] == '\r';
        if (was_cr != (c == '\n')) return HTTP_INVALID;
        p->line[p->line_len++] = (uint8_t)c;
        if (c != '\n') continue;
        const size_t text_len = p->line_len - 2;
        p->line_len = 0;
        if (p->phase == HTTP_CHUNK_SIZE) {
            if (!http_chunk_size(p->line, text_len, &p->remaining)) return HTTP_INVALID;
            if (p->empty_content && p->remaining) return HTTP_INVALID;
            if (p->remaining > p->body_budget) return HTTP_BODY_LIMIT;
            p->body_budget -= p->remaining;
            p->phase = p->remaining ? HTTP_CHUNK_DATA : HTTP_TRAILER;
            if (!p->remaining) p->trailer_start = p->metadata;
        } else if (!text_len) {
            p->phase = HTTP_DONE;
        } else {
            size_t name, value, end;
            if (!http_field(p->line, text_len, &name, &value, &end) ||
                http_equal(p->line, name, "content-length") ||
                http_equal(p->line, name, "transfer-encoding") ||
                http_equal(p->line, name, "host") ||
                http_equal(p->line, name, "connection") ||
                http_equal(p->line, name, "trailer") ||
                http_equal(p->line, name, "upgrade")) return HTTP_INVALID;
        }
    }
}

size_t tn_http_trailer_length(uintptr_t handle) {
    const tn_http_parser *p = (const tn_http_parser *)handle;
    if (p->phase != HTTP_DONE || !p->trailer_start) return 0;
    // Exclude the terminating blank line but retain each field's CRLF.
    return p->metadata - p->trailer_start - 2;
}

void tn_http_trailer_copy(uintptr_t handle, uintptr_t out) {
    const tn_http_parser *p = (const tn_http_parser *)handle;
    const size_t length = tn_http_trailer_length(handle);
    if (length) memcpy((void *)out, p->head + p->trailer_start, length);
}
