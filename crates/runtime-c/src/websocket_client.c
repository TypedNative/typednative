/* Included after the HTTP parser to share its head and unread input. */
#ifdef _WIN32
#include <windows.h>
#include <bcrypt.h>
#else
#include <errno.h>
#include <fcntl.h>
#include <unistd.h>
#endif

enum { WS_RANDOM = -6, WS_MEMORY = -7, WS_UTF8 = -8 };
enum { WS_MAX_MESSAGE = 64 * 1024 * 1024 };

static bool ws_random(uint8_t *out, size_t size) {
#ifdef _WIN32
    return BCryptGenRandom(NULL, out, (ULONG)size, BCRYPT_USE_SYSTEM_PREFERRED_RNG) == 0;
#else
    int fd;
    do { fd = open("/dev/urandom", O_RDONLY
#ifdef O_CLOEXEC
                   | O_CLOEXEC
#endif
        ); } while (fd < 0 && errno == EINTR);
    if (fd < 0) return false;
    size_t at = 0;
    while (at < size) {
        const ssize_t n = read(fd, out + at, size - at);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) break;
        at += (size_t)n;
    }
    close(fd);
    return at == size;
#endif
}

static void ws_base64(const uint8_t *input, size_t length, uint8_t *out) {
    static const uint8_t alphabet[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    size_t at = 0;
    while (at < length) {
        const size_t left = length - at;
        uint32_t bits = (uint32_t)input[at] << 16;
        if (left > 1) bits |= (uint32_t)input[at + 1] << 8;
        if (left > 2) bits |= input[at + 2];
        *out++ = alphabet[bits >> 18];
        *out++ = alphabet[(bits >> 12) & 63];
        *out++ = left > 1 ? alphabet[(bits >> 6) & 63] : '=';
        *out++ = left > 2 ? alphabet[bits & 63] : '=';
        at += 3;
    }
}

static uint32_t ws_rotl(uint32_t word, unsigned n) {
    return (word << n) | (word >> (32 - n));
}

// WebSocket's opening proof hashes exactly 24 bytes of nonce text and the 36-byte GUID.
static void ws_accept(const uint8_t key[24], uint8_t output[28]) {
    uint8_t input[128] = {0};
    memcpy(input, key, 24);
    memcpy(input + 24, "258EAFA5-E914-47DA-95CA-C5AB0DC85B11", 36);
    input[60] = 0x80;
    input[126] = 1;
    input[127] = 0xe0;
    uint32_t digest[5] = {0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0};
    for (size_t block = 0; block < sizeof(input); block += 64) {
        uint32_t words[80];
        for (size_t i = 0; i < 16; ++i) {
            const uint8_t *p = input + block + 4 * i;
            words[i] = (uint32_t)p[0] << 24 | (uint32_t)p[1] << 16 | (uint32_t)p[2] << 8 | p[3];
        }
        for (size_t i = 16; i < 80; ++i)
            words[i] = ws_rotl(words[i - 3] ^ words[i - 8] ^ words[i - 14] ^ words[i - 16], 1);
        uint32_t a = digest[0], b = digest[1], c = digest[2], d = digest[3], e = digest[4];
        for (size_t i = 0; i < 80; ++i) {
            uint32_t mix, constant;
            if (i < 20) { mix = (b & c) | (~b & d); constant = 0x5a827999; }
            else if (i < 40) { mix = b ^ c ^ d; constant = 0x6ed9eba1; }
            else if (i < 60) { mix = (b & c) | (b & d) | (c & d); constant = 0x8f1bbcdc; }
            else { mix = b ^ c ^ d; constant = 0xca62c1d6; }
            const uint32_t next = ws_rotl(a, 5) + mix + e + constant + words[i];
            e = d; d = c; c = ws_rotl(b, 30); b = a; a = next;
        }
        digest[0] += a; digest[1] += b; digest[2] += c; digest[3] += d; digest[4] += e;
    }
    uint8_t bytes[20];
    for (size_t i = 0; i < sizeof(bytes); ++i)
        bytes[i] = (uint8_t)(digest[i / 4] >> (24 - 8 * (i % 4)));
    ws_base64(bytes, sizeof(bytes), output);
}

static bool ws_valid_upgrade(const tn_http_parser *p) {
    bool upgrade = false, connection = false, accept = false;
    size_t at = 0;
    const uint8_t *head = p->head + p->head_offset;
    while (head[at] != '\r') ++at;
    for (at += 2; at < p->head_len - 2;) {
        size_t end = at, name, first, last;
        while (head[end] != '\r') ++end;
        const uint8_t *line = head + at;
        if (!http_field(line, end - at, &name, &first, &last)) return false;
        if (http_equal(line, name, "upgrade")) {
            // The offered upgrade is solely websocket.
            if (upgrade || !http_equal(line + first, last - first, "websocket")) return false;
            upgrade = true;
        } else if (http_equal(line, name, "connection")) {
            connection |= http_has_token(line + first, last - first, "upgrade");
        } else if (http_equal(line, name, "sec-websocket-accept")) {
            if (accept || last - first != sizeof(p->ws_accept) ||
                memcmp(line + first, p->ws_accept, sizeof(p->ws_accept))) return false;
            accept = true;
        } else if (http_equal(line, name, "sec-websocket-extensions") ||
                   http_equal(line, name, "sec-websocket-protocol")) {
            return false;
        }
        at = end + 2;
    }
    return upgrade && connection && accept;
}

int64_t tn_http_ws_request(uintptr_t handle, uintptr_t host, size_t host_len,
                           uintptr_t target, size_t target_len, uintptr_t output, size_t cap) {
    tn_http_parser *p = (tn_http_parser *)handle;
    uint8_t *out = (uint8_t *)output;
    static const char connection[] = "Connection: close\r\n";
    static const char upgrade[] = "Connection: Upgrade\r\nUpgrade: websocket\r\n"
                                  "Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: ";
    const int64_t initial = tn_http_request(host, host_len, target, target_len, 0, 0, 0, 0, output, cap, 0);
    if (initial < 0) return initial;
    const size_t at = (size_t)initial - (sizeof(connection) - 1);
    if (cap - at < sizeof(upgrade) - 1 + 24 + 4) return HTTP_LIMIT;
    uint8_t nonce[16], key[24];
    if (!ws_random(nonce, sizeof(nonce))) return WS_RANDOM;
    ws_base64(nonce, sizeof(nonce), key);
    ws_accept(key, p->ws_accept);
    p->upgrade = true;
    memcpy(out + at, upgrade, sizeof(upgrade) - 1);
    memcpy(out + at + sizeof(upgrade) - 1, key, sizeof(key));
    memcpy(out + at + sizeof(upgrade) - 1 + sizeof(key), "\r\n\r\n", 4);
    return (int64_t)(at + sizeof(upgrade) - 1 + sizeof(key) + 4);
}

typedef struct {
    uint8_t *message;
    size_t limit, length, room, payload, remaining, hdr_len, hdr_need;
    int opcode, fragmented, ready;
    bool fin, closed, server;
    uint8_t header[14], control[125];
} tn_ws_frames;

uintptr_t tn_http_ws_open(size_t limit, int64_t server) {
    if (limit == 0 || limit > WS_MAX_MESSAGE) return 0;
    tn_ws_frames *p = calloc(1, sizeof(*p));
    if (!p) return 0;
    p->limit = limit;
    p->server = server != 0;
    p->hdr_need = 2;
    return (uintptr_t)p;
}

void tn_http_ws_free(uintptr_t handle) {
    tn_ws_frames *p = (tn_ws_frames *)handle;
    free(p->message);
    free(p);
}

static bool ws_utf8(const uint8_t *bytes, size_t len) {
    for (size_t i = 0; i < len;) {
        const unsigned first = bytes[i++];
        if (first < 128) continue;
        if (first < 0xc2 || first > 0xf4) return false;
        const unsigned next = first < 0xe0 ? 1 : first < 0xf0 ? 2 : 3;
        if (len - i < next) return false;
        const unsigned second = bytes[i];
        if ((first == 0xe0 && second < 0xa0) || (first == 0xed && second >= 0xa0) ||
            (first == 0xf0 && second < 0x90) || (first == 0xf4 && second >= 0x90)) return false;
        for (unsigned n = 0; n < next; ++n)
            if ((bytes[i++] & 0xc0) != 0x80) return false;
    }
    return true;
}

static bool ws_close_valid(const uint8_t *bytes, size_t len) {
    if (len == 0) return true;
    if (len < 2) return false;
    const unsigned code = (unsigned)bytes[0] * 256 + bytes[1];
    return ((code >= 1000 && code <= 1014 && code != 1004 && code != 1005 && code != 1006) ||
            (code >= 3000 && code <= 4999)) && ws_utf8(bytes + 2, len - 2);
}

static int ws_frame_head(tn_ws_frames *p) {
    const uint8_t a = p->header[0], b = p->header[1] & 127;
    const int op = a & 15;
    p->opcode = op;
    p->fin = (a & 128) != 0;
    uint64_t n = b;
    if (b >= 126) {
        n = 0;
        const size_t end = p->hdr_need - (p->server ? 4 : 0);
        for (size_t i = 2; i < end; ++i) n = (n << 8) | p->header[i];
        if (n < (b == 126 ? 126 : 65536) || n > INT64_MAX) return HTTP_INVALID;
    }
    if (op >= 8) {
        if (op > 10 || !p->fin || n > 125) return HTTP_INVALID;
    } else {
        if (op > 2 || (op == 0) != (p->fragmented != 0)) return HTTP_INVALID;
        if (op) p->fragmented = op;
        if (n > p->limit - p->length) return HTTP_LIMIT;
        const size_t total = p->length + (size_t)n;
        if (total > p->room) {
            size_t room = p->room ? p->room * 2 : 256;
            if (room < total) room = total;
            if (room > p->limit) room = p->limit;
            uint8_t *bytes = realloc(p->message, room);
            if (!bytes) return WS_MEMORY;
            p->message = bytes;
            p->room = room;
        }
    }
    p->payload = p->remaining = (size_t)n;
    return 0;
}

int64_t tn_http_ws_step(uintptr_t frames, uintptr_t http, uintptr_t input) {
    tn_ws_frames *p = (tn_ws_frames *)frames;
    tn_http_parser *parser = (tn_http_parser *)http;
    const uint8_t *bytes = (const uint8_t *)input;
    if (p->closed) return 0;
    if (p->ready == 1 || p->ready == 2) p->length = 0;
    p->ready = 0;
    for (;;) {
        while (p->hdr_len < p->hdr_need && parser->pos < parser->end) {
            p->header[p->hdr_len++] = bytes[parser->pos++];
            if (p->hdr_len == 2) {
                const unsigned length = p->header[1] & 127;
                if ((p->header[0] & 0x70) || ((p->header[1] & 128) != 0) != p->server)
                    return HTTP_INVALID;
                p->hdr_need = (length == 126 ? 4 : length == 127 ? 10 : 2) + (p->server ? 4 : 0);
            }
            if (p->hdr_len == p->hdr_need) {
                const int error = ws_frame_head(p);
                if (error) return error;
            }
        }
        if (p->hdr_len < p->hdr_need) return parser->eof ? HTTP_EOF : HTTP_NEED;
        if (p->remaining != 0) {
            size_t count = parser->end - parser->pos;
            if (count > p->remaining) count = p->remaining;
            if (!count) return parser->eof ? HTTP_EOF : HTTP_NEED;
            const size_t offset = p->payload - p->remaining;
            uint8_t *out = p->opcode >= 8 ? p->control + offset : p->message + p->length;
            const uint8_t *in = bytes + parser->pos;
            if (p->server) {
                const uint8_t *mask = p->header + p->hdr_need - 4;
                for (size_t i = 0; i < count; ++i) out[i] = in[i] ^ mask[(offset + i) % 4];
            } else {
                memcpy(out, in, count);
            }
            if (p->opcode < 8) p->length += count;
            parser->pos += count;
            p->remaining -= count;
            if (p->remaining) continue;
        }
        p->hdr_len = 0;
        p->hdr_need = 2;
        if (p->opcode == 8) {
            if (!ws_close_valid(p->control, p->payload)) return HTTP_INVALID;
            p->closed = true;
            return p->ready = 8;
        }
        if (p->opcode == 9) return p->ready = 9;
        if (p->opcode == 10) continue;
        if (p->fin) {
            const int kind = p->fragmented;
            p->fragmented = 0;
            if (kind == 1 && !ws_utf8(p->message, p->length)) return WS_UTF8;
            return p->ready = kind;
        }
    }
}

size_t tn_http_ws_length(uintptr_t frames) {
    const tn_ws_frames *p = (const tn_ws_frames *)frames;
    return p->ready >= 8 ? p->payload : p->length;
}

void tn_http_ws_copy(uintptr_t frames, uintptr_t output) {
    const tn_ws_frames *p = (const tn_ws_frames *)frames;
    const size_t len = tn_http_ws_length(frames);
    if (len) memcpy((void *)output, p->ready >= 8 ? p->control : p->message, len);
}

int64_t tn_http_ws_encode(uintptr_t frames, int64_t opcode, uintptr_t input, size_t length, uintptr_t output, size_t cap) {
    if (length > WS_MAX_MESSAGE || (opcode >= 8 && length > 125)) return HTTP_LIMIT;
    if (opcode != 1 && opcode != 2 && opcode != 8 && opcode != 10) return HTTP_INVALID;
    uint8_t *out = (uint8_t *)output;
    const uint8_t *bytes = (const uint8_t *)input;
    size_t at = length < 126 ? 2 : length <= UINT16_MAX ? 4 : 10;
    const tn_ws_frames *p = (const tn_ws_frames *)frames;
    const size_t mask_bytes = p->server ? 0 : 4;
    if (cap < at + mask_bytes + length) return HTTP_LIMIT;
    const uint8_t marker = length < 126 ? (uint8_t)length : length <= UINT16_MAX ? 126 : 127;
    out[0] = 0x80 | (uint8_t)opcode;
    out[1] = (p->server ? 0 : 0x80) | marker;
    for (size_t i = 2; i < at; ++i) out[i] = (uint8_t)((uint64_t)length >> (8 * (at - i - 1)));
    if (p->server) {
        if (length) memcpy(out + at, bytes, length);
    } else {
        uint8_t mask[4];
        if (!ws_random(mask, sizeof(mask))) return WS_RANDOM;
        memcpy(out + at, mask, sizeof(mask));
        at += sizeof(mask);
        for (size_t i = 0; i < length; ++i) out[at + i] = bytes[i] ^ mask[i % 4];
    }
    return (int64_t)(at + length);
}
