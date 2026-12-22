#include <stdio.h>

static int failures;

static uintptr_t open_test_parser(size_t limit, int64_t head) {
    const uintptr_t parser = tn_http_open(limit, head);
    if (!parser) {
        fputs("could not allocate HTTP test parser\n", stderr);
        exit(EXIT_FAILURE);
    }
    return parser;
}

static void check_heads(const char *name, const char *text, bool request,
                        int expected, size_t limit) {
    const size_t size = strlen(text);
    for (size_t split = 1; split <= size; ++split) {
        uintptr_t parser = open_test_parser(limit, 0);
        const uintptr_t input = (uintptr_t)text;
        tn_http_input(parser, split);
        int64_t result = request ? tn_http_request_step(parser, input) : tn_http_head_step(parser, input);
        if (result == HTTP_NEED && split < size) {
            tn_http_input(parser, size - split);
            result = request ? tn_http_request_step(parser, input + split)
                             : tn_http_head_step(parser, input + split);
        }
        tn_http_close(parser);
        if (result != expected) {
            fprintf(stderr, "%s at split %zu: expected %d, got %lld\n",
                    name, split, expected, (long long)result);
            ++failures;
            break;
        }
    }
}

static void check_body(const char *name, const char *head, const char *wire,
                       const char *wanted, int expected, size_t header_limit, bool request) {
    const size_t wire_len = strlen(wire);
    for (size_t split = 1; split <= wire_len; ++split) {
        uintptr_t parser = open_test_parser(header_limit, 0);
        const uintptr_t output = (uintptr_t)(uint8_t[2]){0};
        uint8_t seen[32];
        size_t seen_len = 0;
        tn_http_input(parser, strlen(head));
        const int64_t ready = request ? tn_http_request_step(parser, (uintptr_t)head)
                                      : tn_http_head_step(parser, (uintptr_t)head);
        if (ready != 1) {
            fprintf(stderr, "%s: head did not parse\n", name);
            ++failures;
            tn_http_close(parser);
            return;
        }

        tn_http_input(parser, split);
        const uintptr_t src = (uintptr_t)wire;
        uintptr_t input = src;
        bool fed_tail = split == wire_len;
        bool fed_eof = false;
        int64_t result;
        for (;;) {
            result = tn_http_body_step(parser, input, output, 2);
            if (result > 0) {
                if (seen_len + (size_t)result > sizeof(seen)) {
                    fprintf(stderr, "%s: unexpected body length\n", name);
                    ++failures;
                    tn_http_close(parser);
                    return;
                }
                memcpy(seen + seen_len, (const void *)output, (size_t)result);
                seen_len += (size_t)result;
            } else if (result != HTTP_NEED || fed_eof) {
                break;
            } else if (!fed_tail) {
                input = src + split;
                tn_http_input(parser, wire_len - split);
                fed_tail = true;
            } else {
                tn_http_input(parser, 0);
                fed_eof = true;
            }
        }
        tn_http_close(parser);
        if (result != expected || seen_len != strlen(wanted) || memcmp(seen, wanted, seen_len)) {
            fprintf(stderr, "%s at split %zu: result %lld, body length %zu\n",
                    name, split, (long long)result, seen_len);
            ++failures;
            return;
        }
    }
}

static void check_request_options(void) {
    const char *http10 = "GET / HTTP/1.0\r\n\r\n";
    const char *http10_chunked = "POST / HTTP/1.0\r\nTransfer-Encoding: chunked\r\n\r\n";
    const char *fixed_large = "POST / HTTP/1.1\r\nHost: example.test\r\nContent-Length: 4\r\n\r\n";
    const char *chunked = "POST / HTTP/1.1\r\nHost: example.test\r\nTransfer-Encoding: chunked\r\n\r\n";
    const char *requests[] = {http10, http10_chunked, fixed_large, chunked};
    const int head_expected[] = {1, 400, 413, 1};
    for (size_t i = 0; i < sizeof(requests) / sizeof(*requests); ++i) {
        const uintptr_t parser = open_test_parser(512, 0);
        tn_http_request_configure(parser, 3, 1);
        tn_http_input(parser, strlen(requests[i]));
        const int64_t result = tn_http_request_step(parser, (uintptr_t)requests[i]);
        if (result != head_expected[i]) {
            fprintf(stderr, "request options %zu: expected %d, got %lld\n",
                    i, head_expected[i], (long long)result);
            ++failures;
        } else if (i == 0 && tn_http_request_version(parser) != 0) {
            fputs("HTTP/1.0 version lost\n", stderr);
            ++failures;
        } else if (i == 3) {
            const char *wire = "2\r\nab\r\n2\r\ncd\r\n0\r\n\r\n";
            uint8_t output[4] = {0};
            tn_http_input(parser, strlen(wire));
            int64_t first = tn_http_body_step(parser, (uintptr_t)wire, (uintptr_t)output, sizeof(output));
            int64_t second = tn_http_body_step(parser, (uintptr_t)wire, (uintptr_t)output, sizeof(output));
            if (first != 2 || second != HTTP_BODY_LIMIT || memcmp(output, "ab", 2)) {
                fputs("chunk body limit did not stop before the first excessive chunk\n", stderr);
                ++failures;
            }
        }
        tn_http_close(parser);
    }
}

static void check_informational_heads(void) {
    static const char hints[] = "HTTP/1.1 103 Early Hints\r\nLink: </style.css>\r\n\r\n";
    static const char wire[] =
        "HTTP/1.1 103 Early Hints\r\nLink: </style.css>\r\n\r\n"
        "HTTP/1.1 100 Continue\r\n\r\n"
        "HTTP/1.1 204 No Content\r\n\r\n";
    uintptr_t parser = open_test_parser(512, 0);
    tn_http_wait_continue(parser);
    tn_http_input(parser, sizeof(wire) - 1);
    if (tn_http_head_step(parser, (uintptr_t)wire) != 100 ||
        tn_http_informational_head_length(parser, 0) != sizeof(hints) - 1 ||
        tn_http_informational_head_length(parser, 2) != 0) {
        fputs("expected 103 to be retained before the 100 event\n", stderr);
        ++failures;
    } else {
        uint8_t first[sizeof(hints) - 1];
        tn_http_informational_head_copy(parser, 0, (uintptr_t)first);
        if (memcmp(hints, first, sizeof(first)) || tn_http_head_step(parser, (uintptr_t)wire) != 1 ||
            tn_http_status(parser) != 204) {
            fputs("informational fields or the coalesced final response were lost\n", stderr);
            ++failures;
        }
    }
    tn_http_close(parser);
}

static void check_message_boundary(void) {
    const char *head = "HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n";
    const char *pipe = "abcHTTP/1.1 204 No Content\r\n\r\n";
    const uintptr_t parser = open_test_parser(512, 0);
    tn_http_input(parser, strlen(head));
    const int64_t header = tn_http_head_step(parser, (uintptr_t)head);
    tn_http_input(parser, strlen(pipe));
    uint8_t output[8] = {0};
    const int64_t read = tn_http_body_step(parser, (uintptr_t)pipe, (uintptr_t)output, sizeof(output));
    const int64_t done = tn_http_body_step(parser, (uintptr_t)pipe, (uintptr_t)output, sizeof(output));
    const tn_http_parser *p = (const tn_http_parser *)parser;
    if (header != 1 || read != 3 || done != 0 || p->pos != 3 || p->end != strlen(pipe) ||
        tn_http_peer_close_status(parser) != HTTP_INVALID || memcmp(output, "abc", 3)) {
        fputs("fixed body consumed bytes beyond its message boundary\n", stderr);
        ++failures;
    }
    tn_http_close(parser);
}

static void check_response_reset(void) {
    const uintptr_t parser = open_test_parser(128, 0);
    const char first[] = "HTTP/1.1 204 No Content\r\n\r\n";
    const char head[] = "HTTP/1.1 200 OK\r\nContent-Length: 7\r\n\r\n";
    const char surplus[] = "HTTP/1.1 204 No Content\r\n\r\nextra";
    tn_http_input(parser, sizeof(first) - 1);
    if (tn_http_head_step(parser, (uintptr_t)first) != 1 || !tn_http_response_reset(parser, 1)) goto fail;
    tn_http_input(parser, sizeof(head) - 1);
    if (tn_http_head_step(parser, (uintptr_t)head) != 1 || !tn_http_response_reset(parser, 0)) goto fail;
    tn_http_input(parser, sizeof(surplus) - 1);
    if (tn_http_head_step(parser, (uintptr_t)surplus) != 1 || tn_http_response_reset(parser, 0)) goto fail;
    tn_http_close(parser);
    return;
fail:
    fputs("persistent response reset accepted unexpected bytes or used stale framing\n", stderr);
    ++failures;
    tn_http_close(parser);
}

static void check_request_reset(void) {
    const char wire[] = "POST /one HTTP/1.1\r\nHost: one.test\r\nTransfer-Encoding: chunked\r\n\r\n"
                        "3\r\nabc\r\n0\r\nX-First: yes\r\n\r\n"
                        "POST /two HTTP/1.1\r\nHost: two.test\r\nConnection: other, CLOSE\r\n"
                        "Transfer-Encoding: chunked\r\n\r\n3\r\nxyz\r\n0\r\n\r\n";
    const uintptr_t parser = open_test_parser(128, 0);
    const uintptr_t input = (uintptr_t)wire;
    uint8_t data[4] = {0};
    tn_http_request_configure(parser, 3, 0);
    tn_http_input(parser, sizeof(wire) - 1);
    if (tn_http_request_step(parser, input) != 1 || tn_http_request_reset(parser, 3) ||
        tn_http_body_step(parser, input, (uintptr_t)data, sizeof(data)) != 3 ||
        memcmp(data, "abc", 3) || tn_http_request_reset(parser, 3) ||
        tn_http_body_step(parser, input, (uintptr_t)data, sizeof(data)) != 0 ||
        !tn_http_trailer_length(parser) || !tn_http_request_reset(parser, 3) ||
        tn_http_head_length(parser) || tn_http_trailer_length(parser) ||
        !tn_http_request_buffered(parser) || tn_http_request_step(parser, input) != 1 ||
        tn_http_request_part_length(parser, 2) != 8 ||
        memcmp((void *)tn_http_request_part(parser, 2), "two.test", 8) ||
        tn_http_body_step(parser, input, (uintptr_t)data, sizeof(data)) != 3 ||
        memcmp(data, "xyz", 3) ||
        tn_http_body_step(parser, input, (uintptr_t)data, sizeof(data)) != 0 ||
        tn_http_request_buffered(parser) || tn_http_request_reset(parser, 3)) {
        fputs("persistent request boundary or reset failed\n", stderr);
        ++failures;
    }
    tn_http_close(parser);
}

static void check_request_method_writer(void) {
    static const char host[] = "example.test";
    static const char target[] = "/a";
    static const char method[] = "CUSTOM";
    static const char expected[] =
        "CUSTOM /a HTTP/1.1\r\nHost: example.test\r\nConnection: close\r\n";
    uint8_t output[sizeof(expected) + 1];
    const uintptr_t h = (uintptr_t)host, t = (uintptr_t)target, m = (uintptr_t)method;
    const uintptr_t out = (uintptr_t)output;
    const size_t required = sizeof(expected) + 1; // Includes caller's final CRLF.
    if (tn_http_request_token(h, sizeof(host) - 1, t, sizeof(target) - 1,
        m, sizeof(method) - 1, 0, 0, out, required, 0) != (int64_t)(sizeof(expected) - 1) ||
        memcmp(output, expected, sizeof(expected) - 1)) {
        fputs("typed method request at the exact output limit\n", stderr);
        ++failures;
    }
    memset(output, 0xa5, sizeof(output));
    if (tn_http_request_token(h, sizeof(host) - 1, t, sizeof(target) - 1,
        m, sizeof(method) - 1, 0, 0, out, required - 1, 0) != HTTP_LIMIT || output[0] != 0xa5 ||
        tn_http_request_token(h, sizeof(host) - 1, t, sizeof(target) - 1,
        (uintptr_t)"TWO WORDS", 9, 0, 0, out, sizeof(output), 0) != HTTP_INVALID || output[0] != 0xa5 ||
        tn_http_request_token(h, sizeof(host) - 1, t, sizeof(target) - 1,
        (uintptr_t)"HEAD", 4, 1, 1, out, sizeof(output), 0) != HTTP_INVALID || output[0] != 0xa5) {
        fputs("typed method writer did not reject before writing\n", stderr);
        ++failures;
    }
}

static void check_head_scan(void) {
    static const char prefix[] = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nX-Long: ";
    char wire[160];
    const size_t value = sizeof(prefix) - 1;
    const size_t end = value + 80;
    memcpy(wire, prefix, value);
    memset(wire + value, 'x', end - value);
    memcpy(wire + end, "\r\n\r\n", 5);
    check_heads("long field at exact head limit", wire, false, 1, end + 4);
    check_heads("long field exceeds head limit", wire, false, HTTP_LIMIT, end + 3);
    for (size_t offset = value + 16; offset < value + 32; ++offset) {
        wire[offset] = '\n';
        check_heads("bare LF in a vector lane", wire, false, HTTP_INVALID, end + 4);
        wire[offset] = '\r';
        check_heads("bare CR in a vector lane", wire, false, HTTP_INVALID, end + 4);
        wire[offset] = 'x';
    }
}

static bool check_field_values(void) {
    // At each vector lane and in the scalar tail, classify every possible byte.
    uint8_t value[33];
    memset(value, 'a', sizeof(value));
    for (size_t i = 0; i < sizeof(value); ++i) {
        for (unsigned c = 0; c < 256; ++c) {
            value[i] = (uint8_t)c;
            const bool expected = c == 9 || (c >= 32 && c != 127);
            if (http_field_value(value, sizeof(value)) != expected) return false;
        }
        value[i] = 'a';
    }
    return true;
}

static void check_url_paths(void) {
    const char *const paths[][2] = {
        {"/", "/"}, {"/ordinary//%2E%2e/file?x=/../", "/ordinary//%2E%2e/file?x=/../"},
        {"/.", "/"}, {"/..", "/"}, {"/../../a", "/a"}, {"/a/b/..", "/a/"},
        {"/a//../b", "/a/b"}, {"/a//b/../.", "/a//"},
        {"/a/../b/./c?", "/b/c?"}, {"/a/..//../%2F", "/%2F"},
    };
    for (size_t i = 0; i < sizeof paths / sizeof *paths; ++i) {
        const uintptr_t path = (uintptr_t)paths[i][0];
        const size_t size = strlen(paths[i][0]);
        const size_t expected = strlen(paths[i][1]);
        uint8_t output[64] = {0};
        output[size] = 0xA5;
        const size_t changed = tn_http_url_normalize_target(path, size, 0);
        const size_t actual = tn_http_url_normalize_target(path, size, (uintptr_t)output);
        if (actual != expected || memcmp(output, paths[i][1], expected) || output[size] != 0xA5 ||
            (changed != 0) != (strcmp(paths[i][0], paths[i][1]) != 0)) {
            fprintf(stderr, "URL path normalization failed for %s\n", paths[i][0]);
            ++failures;
        }
    }
}

static void check_decode(const uint8_t *bytes, size_t length, int coding, int expected) {
    for (size_t split = 1; split <= length; ++split) {
        uintptr_t parser = open_test_parser(1024, 0);
        char head[128];
        int n = snprintf(head, sizeof head, "HTTP/1.1 200 OK\r\nContent-Length: %zu\r\n\r\n", length);
        tn_http_input(parser, n);
        if (tn_http_head_step(parser, (uintptr_t)head) != 1 || !tn_http_decode(parser, coding)) {
            ++failures;
            tn_http_close(parser);
            return;
        }
        tn_http_input(parser, split);
        size_t start = 0, count = 0;
        int64_t rc;
        for (;;) {
            uint8_t byte;
            rc = tn_http_body_step(parser, (uintptr_t)(bytes + start), (uintptr_t)&byte, 1);
            if (rc == HTTP_NEED && !start && split < length) {
                start = split;
                tn_http_input(parser, length - split);
                continue;
            }
            if (rc <= 0) break;
            if (rc != 1 || byte != "true"[count % 4] || ++count > 8) {
                ++failures;
                break;
            }
        }
        if (expected < 0 ? rc != HTTP_INVALID || tn_http_response_reusable(parser)
                         : rc || count != (size_t)expected || !tn_http_response_reset(parser, 0)) {
            fprintf(stderr, "coding %d split %zu: %lld, count %zu\n", coding, split, (long long)rc, count);
            ++failures;
        }
        tn_http_close(parser);
    }
}

static void cookie_tests(void) {
    uintptr_t jar = tn_http_jar_new(), shared = tn_http_jar_clone(jar);
    uint8_t output[128];
    const char *host = "example.test", *target = "/dir/page?x=/";
#define ADD(text, secure) tn_http_jar_set(jar,(uintptr_t)host,strlen(host),(uintptr_t)target,strlen(target),secure,(uintptr_t)text,sizeof(text)-1)
#define EXPECT(path, secure, text) do { \
    int64_t got = tn_http_jar_header(shared,(uintptr_t)host,strlen(host),(uintptr_t)path,sizeof(path)-1,secure,(uintptr_t)output,sizeof output); \
    if (got != (int64_t)sizeof(text)-1 || memcmp(output,text,sizeof(text)-1)) { \
        fprintf(stderr, "cookie mismatch line %d\n",__LINE__); ++failures; \
    } \
} while (0)
    ADD("site=yes; Path=/; Domain=EXAMPLE.test",1);
    ADD("scoped=1; HttpOnly",1);
    ADD("expired=no; Expires=Thu, 01 Jan 1970 00:00:00 GMT",1);
    ADD("future=ok; Max-Age=30; Expires=Thu, 01 Jan 1970 00:00:00 GMT",1);
    ADD("bad=1; Domain=test",1);
    ADD("__Host-bad=1; Path=/",1);
    ADD("__Secure-bad=1; Secure",0);
    ADD("id=1; Secure; Path=/dir",1);
    ADD("id=2; Path=/dir",0);
    EXPECT("/dir",1,"scoped=1; future=ok; id=1; site=yes");
    EXPECT("/dir/",0,"scoped=1; future=ok; site=yes");
    EXPECT("/directory",1,"site=yes");
    ADD("scoped=gone; Max-Age=-1",1);
    EXPECT("/dir?q",1,"future=ok; id=1; site=yes");
    host = "other.test";
    EXPECT("/dir",1,"");
    host = "example.test";
    if (tn_http_jar_header(jar,(uintptr_t)host,strlen(host),(uintptr_t)target,strlen(target),1,(uintptr_t)output,1) != HTTP_LIMIT) ++failures;
    tn_http_jar_drop(jar);
    tn_http_jar_clear(shared);
    EXPECT("/dir",1,"");
    tn_http_jar_drop(shared);
#undef ADD
#undef EXPECT
}

int main(void) {
    cookie_tests();
    uint8_t gzip[] = {31, 139, 8, 0, 0, 0, 0, 0, 0, 10, 43, 41, 42, 77, 5, 0, 141, 76, 252, 253, 4, 0, 0, 0};
    uint8_t deflated[] = {120, 156, 43, 41, 42, 77, 5, 0, 4, 121, 1, 193};
    uint8_t pair[2*sizeof gzip];
    memcpy(pair, gzip, sizeof gzip);
    memcpy(pair + sizeof gzip, gzip, sizeof gzip);
    check_decode(gzip, sizeof gzip, 1, 4);
    check_decode(pair, sizeof pair, 1, 8);
    check_decode(deflated, sizeof deflated, 2, 4);
    check_decode(gzip, sizeof gzip - 1, 1, -1);
    gzip[sizeof gzip - 8] ^= 1;
    deflated[sizeof deflated - 1] ^= 1;
    check_decode(gzip, sizeof gzip, 1, -1);
    check_decode(deflated, sizeof deflated, 2, -1);
    if (!check_field_values()) {
        fputs("field value byte classification failed\n", stderr);
        return 1;
    }
    check_head_scan();
    check_request_method_writer();
    check_heads("HTTP/1.0 is opt-in", "GET / HTTP/1.0\r\n\r\n", true, 505, 512);
    check_heads("absolute target", "GET http://example.test:8080/a?q=1 HTTP/1.1\r\nHost: other.test\r\n\r\n", true, 1, 512);
    check_heads("absolute target without a path", "GET https://example.test HTTP/1.1\r\nHost: example.test\r\n\r\n", true, 1, 512);
    check_heads("asterisk", "OPTIONS * HTTP/1.1\r\nHost: example.test\r\n\r\n", true, 1, 512);
    check_heads("asterisk on GET", "GET * HTTP/1.1\r\nHost: example.test\r\n\r\n", true, 400, 512);
    check_heads("missing Host", "GET / HTTP/1.1\r\n\r\n", true, 400, 512);
    check_heads("duplicate Host", "GET / HTTP/1.1\r\nHost: example.test\r\nHost: example.test\r\n\r\n", true, 400, 512);
    check_heads("empty host before port", "GET / HTTP/1.1\r\nHost: :80\r\n\r\n", true, 400, 512);
    check_heads("out-of-range port", "GET / HTTP/1.1\r\nHost: example.test:65536\r\n\r\n", true, 400, 512);
    check_heads("empty explicit port", "GET / HTTP/1.1\r\nHost: example.test:\r\n\r\n", true, 400, 512);
    check_heads("IPv6 host", "GET / HTTP/1.1\r\nHost: [::ffff:192.0.2.1]:443\r\n\r\n", true, 1, 512);
    check_heads("short IPv6 host", "GET / HTTP/1.1\r\nHost: [abcd:1]\r\n\r\n", true, 400, 512);
    check_heads("extra IPv6 compression", "GET / HTTP/1.1\r\nHost: [2001::db8::7]\r\n\r\n", true, 400, 512);
    check_heads("userinfo in target", "GET http://user@example.test/ HTTP/1.1\r\nHost: example.test\r\n\r\n", true, 400, 512);
    check_heads("percent-encoded path separator", "GET /a%2Fb?q=%23 HTTP/1.1\r\nHost: example.test\r\n\r\n", true, 1, 512);
    check_heads("invalid percent escape", "GET /a%2X HTTP/1.1\r\nHost: example.test\r\n\r\n", true, 400, 512);
    check_heads("CONNECT requires a port", "CONNECT example.test HTTP/1.1\r\nHost: example.test\r\n\r\n", true, 400, 512);
    check_heads("CONNECT valid target without tunnel policy", "CONNECT [::1]:443 HTTP/1.1\r\nHost: [::1]:443\r\n\r\n", true, 501, 512);

    check_heads("100 with forbidden length", "HTTP/1.1 100 Continue\r\nContent-Length: 0\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n", false, HTTP_INVALID, 512);
    check_heads("204 with forbidden length", "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n", false, HTTP_INVALID, 512);
    check_heads("204 with forbidden encoding", "HTTP/1.1 204 No Content\r\nTransfer-Encoding: chunked\r\n\r\n", false, HTTP_INVALID, 512);
    check_heads("204 without framing", "HTTP/1.1 204 No Content\r\n\r\n", false, 1, 512);
    check_heads("304 representation length", "HTTP/1.1 304 Not Modified\r\nContent-Length: 100\r\n\r\n", false, 1, 512);
    check_heads("205 with content", "HTTP/1.1 205 Reset Content\r\nContent-Length: 1\r\n\r\n", false, HTTP_INVALID, 512);
    const char *simple = "GET / HTTP/1.1\r\nHost: example.test\r\n\r\n";
    check_heads("header exactly at limit", simple, true, 1, strlen(simple));
    check_heads("header above limit", simple, true, 431, strlen(simple) - 1);
    static const char continue_head[] = "HTTP/1.1 100 Continue\r\n\r\n";
    static const char final_head[] = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n";
    enum { interim_count = 33, continue_len = sizeof(continue_head) - 1 };
    char interim[interim_count * continue_len + sizeof(final_head)];
    for (size_t i = 0; i < interim_count; ++i)
        memcpy(interim + i * continue_len, continue_head, continue_len);
    memcpy(interim + interim_count * continue_len, final_head, sizeof(final_head));
    check_heads("informational response count", interim, false, HTTP_LIMIT, 2048);
    const char *incomplete = "GET / HTTP/1.1\r\nHost: xxxxxx";
    check_heads("incomplete request exhausts header budget", incomplete, true, 431, strlen(incomplete));

    check_body("fixed complete with following bytes", "HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n",
               "abcNEXT", "abc", 0, 512, false);
    check_body("fixed truncated", "HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n",
               "ab", "ab", HTTP_EOF, 512, false);
    check_body("close-delimited", "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n",
               "abc", "abc", 0, 512, false);
    check_body("chunked with trailers", "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
               "3\r\nabc\r\n0\r\nX-Trailer: yes\r\n\r\nNEXT", "abc", 0, 512, false);
    check_body("chunked truncated", "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
               "3\r\nab", "ab", HTTP_EOF, 512, false);
    check_body("205 with nonempty chunk", "HTTP/1.1 205 Reset Content\r\nTransfer-Encoding: chunked\r\n\r\n",
               "3\r\nabc\r\n0\r\n\r\n", "", HTTP_INVALID, 512, false);
    check_body("205 with empty chunk", "HTTP/1.1 205 Reset Content\r\nTransfer-Encoding: chunked\r\n\r\n",
               "0\r\n\r\n", "", 0, 512, false);
    check_body("request has no close-delimited body", "GET / HTTP/1.1\r\nHost: example.test\r\n\r\n",
               "NEXT", "", 0, 512, true);
    check_url_paths();
    check_request_options();
    check_informational_heads();
    check_message_boundary();
    check_request_reset();
    check_response_reset();
    uint8_t prefix[19] = {0};
    prefix[18] = 0xA5;
    if (tn_http_chunk_prefix(UINT64_MAX, (uintptr_t)prefix) != 18 ||
        memcmp(prefix, "ffffffffffffffff\r\n", 18) || prefix[18] != 0xA5) {
        fputs("64-bit chunk size exceeded its output buffer\n", stderr);
        ++failures;
    }
    return failures != 0;
}
