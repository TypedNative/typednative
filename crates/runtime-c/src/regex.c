
#include <limits.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#if !defined(TN_REGEX_SCALAR) && (defined(__SSE2__) || defined(_M_X64))
#include <emmintrin.h>
#define TN_REGEX_SSE2
#endif

size_t tn_uxt_next_grapheme(const uint8_t *text, size_t length, size_t start);

enum { RX_MAX_NODES = 1024, RX_MAX_CODE = 4096, RX_MAX_RANGES = 2048,
       RX_MAX_GROUPS = 32, RX_MAX_DEPTH = 64, RX_MAX_PATTERN = 16384, RX_MAX_LOWER_WORK = 65536, RX_MAX_NAMES = 1024,
       RX_MAX_LOOKS = 64, RX_MAX_LOOKBEHIND = 4096,
       RX_BT_WORK = 4194304, RX_BT_STACK = 262144, RX_MAX_CALL_DEPTH = 256 };
enum { RX_SYNTAX = 1, RX_GROUP, RX_CLASS_ERROR, RX_RANGE_ERROR, RX_ESCAPE_ERROR,
       RX_UNSUPPORTED, RX_LIMIT, RX_OOM, RX_INVALID_NAME, RX_DUPLICATE_NAME,
       RX_INVALID_PROPERTY, RX_UNKNOWN_PROPERTY, RX_INVALID_FLAG, RX_VARIABLE_BEHIND, RX_INVALID_REFERENCE, RX_INVALID_QUANTIFIER };
enum rx_op {
    RX_EMPTY, RX_CHAR, RX_ANY, RX_CLASS, RX_START, RX_END, RX_BOUNDARY, RX_NOT_BOUNDARY,
    RX_CONCAT, RX_ALT, RX_CAPTURE, RX_REPEAT, RX_SPLIT, RX_SAVE, RX_MATCH, RX_PROPERTY, RX_MODE, RX_LOOK, RX_BACKREF, RX_MARK, RX_PROGRESS, RX_ATOMIC, RX_ATOMIC_ENTER, RX_ATOMIC_LEAVE,
    RX_GRAPHEME, RX_NEWLINE, RX_CR_TAIL, RX_SCAN_START, RX_FINAL_END, RX_GROUP_IF, RX_ASSERT_IF,
    RX_CALL, RX_RETURN, RX_CALL_IF, RX_CLASS_UNION
};

enum { RX_ICASE = 1, RX_MULTILINE = 2, RX_DOTALL = 4, RX_VERBOSE = 8, RX_CRLF = 16, RX_UNICODE = 32 };
enum { RX_LOOK_BEHIND = 1, RX_LOOK_NEGATIVE = 2 };
enum { RX_ANY_CALL = RX_MAX_GROUPS + 1 };
enum { RX_PROPERTY_BASE = 0x110000u, RX_SHORTHAND_BASE = 0x120000u,
       RX_POSIX_BASE = 0x130000u, RX_SET_NESTED = 0x140000u,
       RX_SET_UNION = 0x150000u, RX_SET_INTERSECT, RX_SET_SUBTRACT };
enum rx_posix {
    RX_POSIX_ALNUM, RX_POSIX_ALPHA, RX_POSIX_ASCII, RX_POSIX_BLANK, RX_POSIX_CNTRL,
    RX_POSIX_DIGIT, RX_POSIX_GRAPH, RX_POSIX_LOWER, RX_POSIX_PRINT, RX_POSIX_PUNCT,
    RX_POSIX_SPACE, RX_POSIX_UPPER, RX_POSIX_WORD, RX_POSIX_XDIGIT, RX_POSIX_COUNT
};

typedef struct { uint32_t first, last; } rx_range;
// UINT32_MAX denotes an unbounded or saturated upper bound in scalars.
typedef struct { uint32_t min, max; } rx_width;
typedef struct {
    int op, left, right;
    uint32_t value, extra;
    rx_width width;
    size_t offset;
    unsigned flags;
    bool flag, nullable;
} rx_node;
typedef struct {
    int op, next, other, on_miss;
    uint32_t value, extra, min_width;
    unsigned flags;
    bool flag;
} rx_inst;
typedef struct {
    const rx_inst *predicate;
    uint64_t *bmp;
    size_t min, max;
    uint32_t ascii_first, ascii_last;
    bool starts_at_zero, ends_at_length, lazy, ascii_range, invert_bmp;
} rx_class_repeat;

typedef struct {
    rx_inst *code;
    rx_range *ranges, *unions;
    rx_class_repeat repeat;
    size_t count, capacity, groups, looks, look_depth;
    int entry;
    int calls[RX_MAX_GROUPS + 1];
    uint64_t call_mask;
    bool uses_backtracking, has_atomic;
    // Entries are (group, byte length, name bytes), followed by group zero.
    uint8_t names[RX_MAX_NAMES];
    size_t names_length;
} rx_pattern;
typedef struct {
    const uint8_t *input;
    size_t length, at, depth, num_nodes, num_ranges, lower_work;
    int error;
    unsigned flags;
    bool quoted;
    size_t look_depth;
    size_t offset;
    rx_width group_width[RX_MAX_GROUPS + 1];
    bool group_closed[RX_MAX_GROUPS + 1];
    rx_node nodes[RX_MAX_NODES];
    rx_range ranges[RX_MAX_RANGES];
    rx_pattern *pattern;
} rx_parser;

static uint32_t rx_read(const uint8_t *input, size_t *at) {
    const uint8_t first = input[(*at)++];
    if (first < 128) return first;
    unsigned extra = first < 224 ? 1 : first < 240 ? 2 : 3;
    uint32_t scalar = first & (0x3Fu >> extra);
    while (extra-- != 0) scalar = (scalar << 6) | (input[(*at)++] & 0x3Fu);
    return scalar;
}

static int rx_error(rx_parser *p, int error, size_t at) {
    if (!p->error) { p->error = error; p->offset = at; }
    return -1;
}

static unsigned rx_peek(const rx_parser *p) {
    return p->at == p->length ? 256 : p->input[p->at];
}

static bool rx_take(rx_parser *p, unsigned ch) {
    if (rx_peek(p) != ch) return false;
    ++p->at;
    return true;
}

static void rx_layout(rx_parser *p, bool in_class) {
    while (p->at < p->length) {
        const unsigned ch = rx_peek(p);
        if (ch == '\\' && p->at + 1 < p->length &&
            p->input[p->at + 1] == (p->quoted ? 'E' : 'Q')) {
            p->at += 2;
            p->quoted = !p->quoted;
        } else if (in_class || p->quoted || !(p->flags & RX_VERBOSE)) {
            break;
        } else if (ch == '#') {
            while (p->at < p->length && rx_peek(p) != '\n') ++p->at;
        } else if (ch == ' ' || (ch >= '\t' && ch <= '\r')) {
            ++p->at;
        } else {
            break;
        }
    }
}

static uint32_t rx_width_limit(uint64_t width) {
    return width < UINT32_MAX ? (uint32_t)width : UINT32_MAX;
}

static rx_width rx_width_union(rx_width left, rx_width right) {
    return (rx_width){left.min < right.min ? left.min : right.min,
                      left.max > right.max ? left.max : right.max};
}

static rx_width rx_node_width(const rx_parser *p, const rx_node *node) {
    switch (node->op) {
        case RX_CHAR: case RX_ANY: case RX_CLASS: case RX_PROPERTY:
            return (rx_width){1, 1};
        case RX_GRAPHEME:
            return (rx_width){1, UINT32_MAX};
        case RX_CALL:
            return (rx_width){0, UINT32_MAX};
        case RX_NEWLINE:
            return (rx_width){1, 2};
        case RX_CONCAT: {
            const rx_width left = p->nodes[node->left].width, right = p->nodes[node->right].width;
            return (rx_width){rx_width_limit((uint64_t)left.min + right.min),
                              rx_width_limit((uint64_t)left.max + right.max)};
        }
        case RX_ALT: case RX_GROUP_IF: case RX_ASSERT_IF: case RX_CALL_IF:
            return rx_width_union(p->nodes[node->left].width, p->nodes[node->right].width);
        case RX_CAPTURE: case RX_ATOMIC:
            return p->nodes[node->left].width;
        case RX_BACKREF:
            return p->group_width[node->value];
        case RX_REPEAT: {
            const rx_width child = p->nodes[node->left].width;
            if (child.max == 0 || node->right == 0) return (rx_width){0, 0};
            return (rx_width){rx_width_limit((uint64_t)child.min * node->value),
                              node->right < 0 ? UINT32_MAX :
                              rx_width_limit((uint64_t)child.max * (uint32_t)node->right)};
        }
        default:
            return (rx_width){0, 0};
    }
}

static int rx_node_at(rx_parser *p, rx_node node) {
    if (p->num_nodes == RX_MAX_NODES) return rx_error(p, RX_LIMIT, node.offset);
    node.width = rx_node_width(p, &node);
    node.nullable = node.width.min == 0;
    p->nodes[p->num_nodes] = node;
    return (int)p->num_nodes++;
}

static bool rx_add_range(rx_parser *p, uint32_t first, uint32_t last, size_t at) {
    if (p->num_ranges == RX_MAX_RANGES) { rx_error(p, RX_LIMIT, at); return false; }
    p->ranges[p->num_ranges++] = (rx_range){first, last};
    return true;
}

static bool rx_shorthand(rx_parser *p, unsigned kind, size_t at) {
    // Keep the ASCII shorthand predicate distinct from case-folded ranges.
    return rx_add_range(p, RX_SHORTHAND_BASE + kind, 0, at);
}

static bool rx_ascii_letter(unsigned ch) {
    ch |= 32;
    return ch >= 'a' && ch <= 'z';
}

static bool rx_ascii_digit(unsigned ch) { return ch >= '0' && ch <= '9'; }

static int rx_unicode_set(char tag, const char *name) {
    char lookup[129];
    size_t n = strlen(name);
    lookup[0] = tag;
    memcpy(lookup + 1, name, n + 1);
    size_t lo = 0, hi = sizeof(rx_unicode_aliases) / sizeof(*rx_unicode_aliases);
    while (lo < hi) {
        const size_t mid = lo + (hi - lo) / 2;
        int order = strcmp(lookup, rx_unicode_aliases[mid].name);
        if (!order) return (int)rx_unicode_aliases[mid].set;
        if (order > 0) lo = mid + 1;
        else hi = mid;
    }
    return -1;
}

static int rx_property_set(const char *name) {
    int id = rx_unicode_set('g', name);
    if (id >= 0) return id;
    id = rx_unicode_set('s', name);
    return id >= 0 ? id : rx_unicode_set('b', name);
}

static int rx_property(rx_parser *p, bool inverted, uint32_t *value) {
    if (!rx_take(p, '{')) return rx_error(p, RX_INVALID_PROPERTY, p->at);
    const size_t start = p->at;
    char token[128];
    size_t size = 0;
    size_t equal = SIZE_MAX;
    size_t error_at = start;
    size_t value_start = SIZE_MAX;
    while (p->at < p->length && rx_peek(p) != '}') {
        const size_t at = p->at++;
        unsigned ch = p->input[at];
        if (ch == ' ' || ch == '-' || ch == '_' || (ch >= 9 && ch <= 13)) continue;
        if (ch == '=' && equal == SIZE_MAX && size != 0) equal = size;
        else if (!rx_ascii_letter(ch) && !rx_ascii_digit(ch) && !(ch == '.' && equal != SIZE_MAX)) return rx_error(p, RX_INVALID_PROPERTY, at);
        if (size == sizeof(token) - 1) return rx_error(p, RX_LIMIT, at);
        if (equal != SIZE_MAX && size > equal && value_start == SIZE_MAX) value_start = at;
        token[size++] = (char)(rx_ascii_letter(ch) ? ch | 32 : ch);
    }
    if (!rx_take(p, '}') || !size || (equal != SIZE_MAX && equal + 1 == size))
        return rx_error(p, RX_INVALID_PROPERTY, start);
    token[size] = 0;
    int id;
    if (equal == SIZE_MAX) {
        id = rx_property_set(token);
        if (id < 0 && token[0] == 'i' && token[1] == 's') id = rx_property_set(token + 2);
    } else {
        token[equal] = 0;
        const char *name = token + equal + 1;
        error_at = value_start;
        if (!strcmp(token, "gc") || !strcmp(token, "generalcategory")) id = rx_unicode_set('g', name);
        else if (!strcmp(token, "sc") || !strcmp(token, "script")) id = rx_unicode_set('s', name);
        else if (!strcmp(token, "scx") || !strcmp(token, "scriptextensions")) id = rx_unicode_set('x', name);
        else if (!strcmp(token, "blk") || !strcmp(token, "block")) id = rx_unicode_set('k', name);
        else if (!strcmp(token, "age")) id = rx_unicode_set('a', name);
        else {
            id = rx_unicode_set('b', token);
            if (id < 0) return rx_error(p, RX_UNKNOWN_PROPERTY, start);
            if (!strcmp(name, "n") || !strcmp(name, "no") || !strcmp(name, "false") || !strcmp(name, "f"))
                inverted = !inverted;
            else if (strcmp(name, "y") && strcmp(name, "yes") && strcmp(name, "true") && strcmp(name, "t"))
                return rx_error(p, RX_UNKNOWN_PROPERTY, value_start);
        }
    }
    if (id < 0) return rx_error(p, RX_UNKNOWN_PROPERTY, error_at);
    *value = ((uint32_t)id << 1) | inverted;
    return RX_PROPERTY;
}

size_t tn_regex_group_index(const void *handle, const uint8_t *name, size_t length) {
    const rx_pattern *re = handle;
    for (size_t i = 0; i < re->names_length;) {
        const size_t len = re->names[i + 1];
        if (len == length && !memcmp(re->names + i + 2, name, length)) return re->names[i];
        i += len + 2;
    }
    return 0;
}

static bool rx_save_name(rx_parser *p, uint32_t group) {
    const size_t start = p->at;
    if (!rx_ascii_letter(rx_peek(p)) && rx_peek(p) != '_') {
        rx_error(p, RX_INVALID_NAME, start);
        return false;
    }
    do {
        ++p->at;
    } while (rx_ascii_letter(rx_peek(p)) || rx_ascii_digit(rx_peek(p)) || rx_peek(p) == '_');
    const size_t n = p->at - start;
    if (!rx_take(p, '>')) { rx_error(p, RX_INVALID_NAME, p->at); return false; }
    rx_pattern *re = p->pattern;
    for (size_t i = 0; i < re->names_length; i += re->names[i + 1] + 2) {
        const bool same_name = re->names[i + 1] == n && !memcmp(re->names + i + 2, p->input + start, n);
        if (re->names[i] == group && same_name) return true;
        if (re->names[i] == group || same_name) {
            rx_error(p, RX_DUPLICATE_NAME, start);
            return false;
        }
    }
    if (n > 63 || re->names_length + n + 2 >= sizeof(re->names)) {
        rx_error(p, RX_LIMIT, start);
        return false;
    }
    uint8_t *entry = re->names + re->names_length;
    entry[0] = (uint8_t)group;
    entry[1] = (uint8_t)n;
    memcpy(entry + 2, p->input + start, n);
    re->names_length += n + 2;
    return true;
}

static int rx_reference(rx_parser *p, size_t at, size_t group, uint32_t *value) {
    if (!group || group > p->pattern->groups || !p->group_closed[group])
        return rx_error(p, RX_INVALID_REFERENCE, at);
    *value = (uint32_t)group;
    p->pattern->uses_backtracking = true;
    return RX_BACKREF;
}

static int rx_named_reference(rx_parser *p, size_t at, unsigned close, uint32_t *value) {
    const size_t start = p->at;
    while (rx_ascii_letter(rx_peek(p)) || rx_ascii_digit(rx_peek(p)) || rx_peek(p) == '_')
        ++p->at;
    const size_t n = p->at - start;
    if (!n || !rx_take(p, close)) return rx_error(p, RX_INVALID_REFERENCE, at);
    return rx_reference(p, at, tn_regex_group_index(p->pattern, p->input + start, n), value);
}

static int rx_hex_digit(unsigned ch) {
    if (rx_ascii_digit(ch)) return (int)(ch - '0');
    ch |= 32;
    return ch >= 'a' && ch <= 'f' ? (int)(ch - 'a' + 10) : -1;
}

static int rx_hex_escape(rx_parser *p, size_t at, unsigned width, uint32_t *value) {
    const bool braced = rx_take(p, '{');
    const unsigned max = braced ? 6 : width;
    uint32_t scalar = 0;
    unsigned count = 0;
    while (count < max) {
        const int digit = rx_hex_digit(rx_peek(p));
        if (digit < 0) break;
        scalar = (scalar << 4) | (unsigned)digit;
        ++p->at;
        ++count;
    }
    if ((braced ? !count || !rx_take(p, '}') : count != width) ||
        scalar > 0x10FFFF || (scalar >= 0xD800 && scalar <= 0xDFFF))
        return rx_error(p, RX_ESCAPE_ERROR, at);
    *value = scalar;
    return RX_CHAR;
}

static int rx_name_escape(rx_parser *p, size_t at, uint32_t *value) {
    char name[128];
    size_t count = 0;
    if (!rx_take(p, '{')) return rx_error(p, RX_ESCAPE_ERROR, at);
    while (p->at < p->length && rx_peek(p) != '}') {
        unsigned ch = p->input[p->at++];
        if (count == sizeof(name) - 1 ||
            !(rx_ascii_letter(ch) || rx_ascii_digit(ch) || ch == ' ' || ch == '-'))
            return rx_error(p, RX_ESCAPE_ERROR, at);
        name[count++] = (char)(rx_ascii_letter(ch) ? ch & ~32u : ch);
    }
    if (!count || !rx_take(p, '}')) return rx_error(p, RX_ESCAPE_ERROR, at);
    name[count] = 0;
    size_t low = 0, high = sizeof(rx_names) / sizeof(rx_names[0]);
    while (low < high) {
        const size_t mid = low + (high - low) / 2;
        const rx_name_entry *entry = &rx_names[mid];
        const int order = strcmp(name, rx_name_pages[entry->page] + entry->offset);
        if (order == 0) {
            *value = entry->scalar;
            return RX_CHAR;
        }
        if (order < 0) high = mid;
        else low = mid + 1;
    }
    for (size_t i = 0; i < sizeof(rx_name_ranges) / sizeof(rx_name_ranges[0]); ++i) {
        const rx_name_range *range = &rx_name_ranges[i];
        const size_t prefix = strlen(range->prefix);
        if (count < prefix + 4 || count > prefix + 6 ||
            strncmp(name, range->prefix, prefix) || (count > prefix + 4 && name[prefix] == '0'))
            continue;
        uint32_t scalar = 0;
        size_t j = prefix;
        for (; j < count; ++j) {
            const int digit = rx_hex_digit((unsigned char)name[j]);
            if (digit < 0) break;
            scalar = (scalar << 4) | (unsigned)digit;
        }
        if (j == count && scalar >= range->first && scalar <= range->last) {
            *value = scalar;
            return RX_CHAR;
        }
    }
    return rx_error(p, RX_ESCAPE_ERROR, at);
}

static int rx_escape(rx_parser *p, bool in_class, uint32_t *value) {
    const size_t at = p->at - 1;
    if (p->at == p->length) return rx_error(p, RX_ESCAPE_ERROR, at);
    uint32_t c = rx_read(p->input, &p->at);
    *value = c;
    if (rx_ascii_digit(c)) {
        if (in_class || c == '0') return rx_error(p, RX_INVALID_REFERENCE, at);
        size_t group = c - '0';
        while (rx_ascii_digit(rx_peek(p))) {
            group = group * 10 + rx_peek(p) - '0';
            ++p->at;
            if (group > RX_MAX_GROUPS) return rx_error(p, RX_INVALID_REFERENCE, at);
        }
        return rx_reference(p, at, group, value);
    }
    if (c == 'k') {
        if (in_class || !rx_take(p, '<')) return rx_error(p, RX_INVALID_REFERENCE, at);
        return rx_named_reference(p, at, '>', value);
    }
    switch (c) {
        case 'w': case 'W':
            if (!(p->flags & RX_UNICODE)) return RX_CLASS;
            *value = RX_UNICODE_WORD | (c == 'W');
            return RX_PROPERTY;
        case 'd': case 'D': case 's': case 'S': return RX_CLASS;
        case 'X': case 'R':
            if (in_class) return rx_error(p, RX_ESCAPE_ERROR, at);
            if (c == 'R') return RX_NEWLINE;
            p->pattern->uses_backtracking = true;
            return RX_GRAPHEME;
        case 'G': case 'Z':
            if (in_class) return rx_error(p, RX_ESCAPE_ERROR, at);
            return c == 'G' ? RX_SCAN_START : RX_FINAL_END;
        case 'p': case 'P': return rx_property(p, c == 'P', value);
        case 'x': case 'u': return rx_hex_escape(p, at, c == 'x' ? 2 : 4, value);
        case 'N': return rx_name_escape(p, at, value);
        case 'n': *value = '\n'; return RX_CHAR;
        case 'r': *value = '\r'; return RX_CHAR;
        case 't': *value = '\t'; return RX_CHAR;
        case 'f': *value = '\f'; return RX_CHAR;
        case 'v': *value = '\v'; return RX_CHAR;
        case 'b':
            if (!in_class) return RX_BOUNDARY;
            *value = '\b';
            return RX_CHAR;
        case 'B': case 'A': case 'z':
            if (in_class) return rx_error(p, RX_ESCAPE_ERROR, at);
            return c == 'B' ? RX_NOT_BOUNDARY : c == 'A' ? RX_START : RX_END;
        case '\\': case '.': case '^': case '$': case '|': case '(':
        case ')': case '[': case ']': case '*': case '+': case '?':
        case '{': case '}': case '-': case ' ': case '#': return RX_CHAR;
        default:
            return rx_error(p, RX_ESCAPE_ERROR, at);
    }
}

static int rx_class_char(rx_parser *p, uint32_t *value) {
    if (!p->quoted && rx_take(p, '\\')) return rx_escape(p, true, value);
    *value = rx_read(p->input, &p->at);
    return RX_CHAR;
}

static bool rx_class_pair(const rx_parser *p, unsigned first, unsigned second) {
    return !p->quoted && rx_peek(p) == first && p->at + 1 < p->length &&
        p->input[p->at + 1] == second;
}

static bool rx_class_range_dash(const rx_parser *p) {
    return !p->quoted && rx_peek(p) == '-' && p->at + 1 < p->length &&
        !rx_class_pair(p, '-', '-') && !rx_class_pair(p, '-', ']');
}

static bool rx_posix_class(rx_parser *p) {
    static const char *const names[RX_POSIX_COUNT] = {
        "alnum", "alpha", "ascii", "blank", "cntrl", "digit", "graph", "lower",
        "print", "punct", "space", "upper", "word", "xdigit"
    };
    const size_t opening = p->at;
    p->at += 2;
    const bool negated = rx_take(p, '^');
    const size_t name = p->at;
    while (rx_ascii_letter(rx_peek(p))) ++p->at;
    const size_t length = p->at - name;
    if (!rx_take(p, ':') || !rx_take(p, ']')) {
        rx_error(p, RX_SYNTAX, p->at);
        return false;
    }
    for (uint32_t id = 0; id < RX_POSIX_COUNT; ++id)
        if (strlen(names[id]) == length && !memcmp(p->input + name, names[id], length))
            return rx_add_range(p, RX_POSIX_BASE + 2 * id + negated, 0, opening);
    rx_error(p, RX_SYNTAX, name);
    return false;
}

// Each segment is a union of adjacent members. The header stores the next
// segment's index, and each nested member stores the index after its subtree.
static bool rx_class_members(rx_parser *p, size_t opening) {
    size_t segment = p->num_ranges;
    if (!rx_add_range(p, RX_SET_UNION, 0, opening)) return false;
    size_t operator_at = opening + 1;
    while (true) {
        rx_layout(p, true);
        if (p->at == p->length) {
            rx_error(p, RX_CLASS_ERROR, opening);
            return false;
        }
        const size_t item = p->at;
        if (!p->quoted && rx_peek(p) == ']') {
            if (p->num_ranges == segment + 1) {
                rx_error(p, RX_SYNTAX, operator_at);
                return false;
            }
            p->ranges[segment].last = (uint32_t)p->num_ranges;
            ++p->at;
            return true;
        }
        if (rx_class_pair(p, '&', '&') || rx_class_pair(p, '-', '-')) {
            if (p->num_ranges == segment + 1) {
                rx_error(p, RX_SYNTAX, item);
                return false;
            }
            p->ranges[segment].last = (uint32_t)p->num_ranges;
            segment = p->num_ranges;
            operator_at = item;
            if (!rx_add_range(p, rx_peek(p) == '&' ? RX_SET_INTERSECT : RX_SET_SUBTRACT, 0, item))
                return false;
            p->at += 2;
            continue;
        }
        if (rx_class_pair(p, '[', ':')) {
            if (!rx_posix_class(p)) return false;
            if (rx_class_range_dash(p)) {
                rx_error(p, RX_RANGE_ERROR, p->at);
                return false;
            }
            continue;
        }
        // Preserve the conventional spelling [[] for a literal opening bracket.
        if (!p->quoted && rx_peek(p) == '[' && !rx_class_pair(p, '[', ']')) {
            if (p->depth == RX_MAX_DEPTH) {
                rx_error(p, RX_LIMIT, item);
                return false;
            }
            ++p->at;
            const bool negated = rx_take(p, '^');
            const size_t nested = p->num_ranges;
            if (!rx_add_range(p, RX_SET_NESTED + negated, 0, item)) return false;
            ++p->depth;
            const bool ok = rx_class_members(p, item);
            --p->depth;
            if (!ok) return false;
            p->ranges[nested].last = (uint32_t)p->num_ranges;
            if (rx_class_range_dash(p)) {
                rx_error(p, RX_RANGE_ERROR, p->at);
                return false;
            }
            continue;
        }

        uint32_t first;
        const int type = rx_class_char(p, &first);
        if (type < 0) return false;
        if (rx_class_range_dash(p)) {
            const size_t dash = p->at++;
            rx_layout(p, true);
            if (type != RX_CHAR || p->at == p->length ||
                (!p->quoted && (rx_peek(p) == '[' || rx_peek(p) == ']'))) {
                rx_error(p, RX_RANGE_ERROR, dash);
                return false;
            }
            uint32_t last;
            const int endpoint = rx_class_char(p, &last);
            if (endpoint < 0) return false;
            if (endpoint != RX_CHAR || first > last) {
                rx_error(p, RX_RANGE_ERROR, dash);
                return false;
            }
            if (!rx_add_range(p, first, last, item)) return false;
        } else if (type == RX_PROPERTY) {
            if (!rx_add_range(p, RX_PROPERTY_BASE + first, 0, item)) return false;
        } else if (type == RX_CLASS) {
            if (!rx_shorthand(p, first, item)) return false;
        } else if (!rx_add_range(p, first, first, item)) {
            return false;
        }
    }
}

static int rx_class(rx_parser *p, size_t offset) {
    const bool negated = rx_take(p, '^');
    const size_t start = p->num_ranges;
    if (!rx_class_members(p, offset)) return -1;
    return rx_node_at(p, (rx_node){.op=RX_CLASS, .value=(uint32_t)start,
        .extra=(uint32_t)p->num_ranges, .offset=offset, .flags=p->flags, .flag=negated});
}

static int rx_atom(rx_parser *p);
static int rx_sequence(rx_parser *p);
static int rx_expression(rx_parser *p);

static unsigned rx_flag_bit(unsigned ch) {
    switch (ch) {
        case 'i': return RX_ICASE;
        case 'm': return RX_MULTILINE;
        case 's': return RX_DOTALL;
        case 'x': return RX_VERBOSE;
        case 'R': return RX_CRLF;
        case 'u': return RX_UNICODE;
        default: return 0;
    }
}

// Parses the flag section after "(?". Leave ':' or ')' for the group parser.
static bool rx_flags(rx_parser *p) {
    unsigned seen = 0;
    bool clearing = false;
    bool need_flag = true;
    while (rx_peek(p) != ':' && rx_peek(p) != ')') {
        const unsigned ch = rx_peek(p);
        if (ch == '-' && !clearing) {
            clearing = true;
            need_flag = true;
            ++p->at;
            continue;
        }
        const unsigned bit = rx_flag_bit(ch);
        if (!bit || (seen & bit)) { rx_error(p, RX_INVALID_FLAG, p->at); return false; }
        seen |= bit;
        if (clearing) p->flags &= ~bit;
        else p->flags |= bit;
        need_flag = false;
        ++p->at;
    }
    if (need_flag) { rx_error(p, RX_INVALID_FLAG, p->at); return false; }
    return true;
}

static int rx_look_group(rx_parser *p, size_t at, unsigned flags) {
    if (++p->depth > RX_MAX_DEPTH) return rx_error(p, RX_LIMIT, at);
    ++p->look_depth;
    if (p->look_depth > p->pattern->look_depth) p->pattern->look_depth = p->look_depth;
    if (p->look_depth > 1) p->pattern->uses_backtracking = true;
    const unsigned outer_flags = p->flags;
    const uint32_t first_group = (uint32_t)p->pattern->groups + 1;
    const int child = rx_expression(p);
    if (child < 0) return -1;
    if (!rx_take(p, ')')) return rx_error(p, RX_GROUP, at);
    --p->look_depth;
    p->flags = outer_flags;
    --p->depth;

    if (flags & RX_LOOK_BEHIND) {
        const rx_width width = p->nodes[child].width;
        if (width.min > RX_MAX_LOOKBEHIND) return rx_error(p, RX_LIMIT, at);
        if (width.min != width.max) p->pattern->uses_backtracking = true;
    }
    const uint32_t end_group = (uint32_t)p->pattern->groups + 1;
    return rx_node_at(p, (rx_node){.op=RX_LOOK, .left=child,
        .value=first_group | (end_group << 8), .offset=at, .flags=flags});
}

static int rx_atomic(rx_parser *p, int child, size_t at) {
    p->pattern->uses_backtracking = true;
    p->pattern->has_atomic = true;
    return rx_node_at(p, (rx_node){.op=RX_ATOMIC, .left=child, .offset=at});
}

static int rx_branch_reset(rx_parser *p, size_t at) {
    if (++p->depth > RX_MAX_DEPTH) return rx_error(p, RX_LIMIT, at);
    const unsigned flags = p->flags;
    const size_t before = p->pattern->groups;
    size_t most = before;
    rx_width widths[RX_MAX_GROUPS + 1];
    int tree = -1;
    size_t separator = at;
    do {
        p->pattern->groups = before;
        for (size_t i = before + 1; i <= most; ++i) p->group_closed[i] = false;
        const int branch = rx_sequence(p);
        if (branch < 0) return -1;
        for (size_t i = before + 1; i <= p->pattern->groups; ++i)
            widths[i] = i > most ? p->group_width[i] : rx_width_union(widths[i], p->group_width[i]);
        if (p->pattern->groups > most) most = p->pattern->groups;
        tree = tree < 0 ? branch : rx_node_at(p, (rx_node){
            .op=RX_ALT, .left=tree, .right=branch, .offset=separator});
        if (tree < 0) return -1;
        separator = p->at;
    } while (rx_take(p, '|'));
    if (!rx_take(p, ')')) return rx_error(p, RX_GROUP, at);
    for (size_t i = before + 1; i <= most; ++i) {
        p->group_closed[i] = true;
        p->group_width[i] = widths[i];
    }
    p->pattern->groups = most;
    p->flags = flags;
    --p->depth;
    return tree;
}

static int rx_group_number(rx_parser *p, bool whole_pattern) {
    const unsigned sign = rx_peek(p);
    if (sign == '+' || sign == '-') ++p->at;
    if (!rx_ascii_digit(rx_peek(p))) return -1;
    int group = 0;
    do {
        group = 10 * group + (int)(rx_peek(p) - '0');
        ++p->at;
    } while (group <= RX_MAX_GROUPS && rx_ascii_digit(rx_peek(p)));
    if (group > RX_MAX_GROUPS || (group == 0 && (!whole_pattern || sign == '+' || sign == '-')))
        return -1;
    if (sign == '+') group += (int)p->pattern->groups;
    if (sign == '-') group = (int)p->pattern->groups + 1 - group;
    if (group < (whole_pattern && sign != '-' ? 0 : 1) || group > RX_MAX_GROUPS) return -1;
    return group;
}

static bool rx_group_name(rx_parser *p, rx_node *node) {
    const size_t start = p->at;
    if (!rx_ascii_letter(rx_peek(p)) && rx_peek(p) != '_') return false;
    do {
        ++p->at;
    } while (rx_ascii_letter(rx_peek(p)) || rx_ascii_digit(rx_peek(p)) || rx_peek(p) == '_');
    node->value = (uint32_t)start;
    node->extra = (uint32_t)(p->at - start);
    node->flag = true;
    return true;
}

static bool rx_number_head(unsigned ch) {
    return ch == '+' || ch == '-' || rx_ascii_digit(ch);
}

static bool rx_group_condition(rx_parser *p, rx_node *node) {
    if (rx_number_head(rx_peek(p))) {
        const int group = rx_group_number(p, false);
        if (group < 0) return false;
        node->value = (uint32_t)group;
        return rx_take(p, ')');
    }
    if (p->length - p->at >= 2 && p->input[p->at] == 'R' && p->input[p->at + 1] == '&') {
        p->at += 2;
        node->op = RX_CALL_IF;
        return rx_group_name(p, node) && rx_take(p, ')');
    }
    unsigned close = ')';
    if (rx_take(p, '<')) close = '>';
    else if (rx_take(p, '\'')) close = '\'';
    node->flags = close == ')';
    return rx_group_name(p, node) && rx_take(p, close) && (close == ')' || rx_take(p, ')'));
}

static int rx_subroutine(rx_parser *p, size_t at, unsigned close, bool name_only) {
    rx_node node = {.op=RX_CALL, .offset=at};
    if (!name_only && rx_number_head(rx_peek(p))) {
        const int group = rx_group_number(p, true);
        if (group < 0) return rx_error(p, RX_INVALID_REFERENCE, at);
        node.value = (uint32_t)group;
    } else if (!rx_group_name(p, &node)) {
        return rx_error(p, RX_INVALID_REFERENCE, at);
    }
    if (!rx_take(p, close)) return rx_error(p, RX_INVALID_REFERENCE, at);
    p->pattern->uses_backtracking = true;
    return rx_node_at(p, node);
}

static int rx_conditional(rx_parser *p, size_t at) {
    if (++p->depth > RX_MAX_DEPTH) return rx_error(p, RX_LIMIT, at);
    const unsigned flags = p->flags;
    rx_node node = {.op=RX_GROUP_IF, .offset=at};
    if (p->at + 1 < p->length && p->input[p->at + 1] == '?') {
        const int test = rx_atom(p);
        if (test < 0) return -1;
        if (p->nodes[test].op != RX_LOOK) return rx_error(p, RX_SYNTAX, p->nodes[test].offset);
        node.op = RX_ASSERT_IF;
        node.extra = (uint32_t)test;
    } else {
        ++p->at;
        if (p->length - p->at >= 7 && !memcmp(p->input + p->at, "DEFINE)", 7)) {
            p->at += 7;
            node.op = RX_EMPTY;
        } else if (!rx_group_condition(p, &node)) {
            return rx_error(p, RX_INVALID_REFERENCE, at);
        }
    }
    node.left = rx_sequence(p);
    if (node.left < 0) return -1;
    if (node.op == RX_EMPTY) {
        if (rx_peek(p) == '|') return rx_error(p, RX_SYNTAX, p->at);
    } else {
        node.right = rx_take(p, '|') ? rx_sequence(p) :
            rx_node_at(p, (rx_node){.op=RX_EMPTY, .offset=p->at});
        if (node.right < 0) return -1;
        if (rx_peek(p) == '|') return rx_error(p, RX_SYNTAX, p->at);
    }
    if (!rx_take(p, ')')) return rx_error(p, RX_GROUP, at);
    p->flags = flags;
    --p->depth;
    if (node.op != RX_EMPTY) p->pattern->uses_backtracking = true;
    return rx_node_at(p, node);
}

static int rx_atom(rx_parser *p) {
    const size_t at = p->at;
    const uint32_t c = rx_read(p->input, &p->at);
    rx_node node = {.op=RX_CHAR, .value=c, .offset=at, .flags=p->flags};
    if (p->quoted) return rx_node_at(p, node);
    switch (c) {
        case '(': {
            const unsigned outer_flags = p->flags;
            bool capture = true, named = false, atomic = false;
            if (rx_take(p, '?')) {
                const unsigned ch = rx_peek(p);
                if (rx_take(p, '|')) return rx_branch_reset(p, at);
                if (ch == '(') return rx_conditional(p, at);
                if (rx_take(p, '&')) return rx_subroutine(p, at, ')', true);
                if (ch == 'P' && p->length - p->at >= 2 && p->input[p->at + 1] == '>') {
                    p->at += 2;
                    return rx_subroutine(p, at, ')', true);
                }
                if (rx_ascii_digit(ch) || ((ch == '+' || ch == '-') && p->length - p->at >= 2 &&
                    rx_ascii_digit(p->input[p->at + 1])))
                    return rx_subroutine(p, at, ')', false);
                if (ch == '=' || ch == '!') {
                    ++p->at;
                    return rx_look_group(p, at, ch == '!' ? RX_LOOK_NEGATIVE : 0);
                }
                if (ch == '<' && p->at + 1 < p->length) {
                    const unsigned direction = p->input[p->at + 1];
                    if (direction == '=' || direction == '!') {
                        p->at += 2;
                        return rx_look_group(p, at, RX_LOOK_BEHIND | (direction == '!' ? RX_LOOK_NEGATIVE : 0));
                    }
                }
                if (ch == 'P' && p->at + 1 < p->length && p->input[p->at + 1] == '=') {
                    p->at += 2;
                    node.op = rx_named_reference(p, at, ')', &node.value);
                    if (node.op < 0) return -1;
                    return rx_node_at(p, node);
                }
                if (rx_take(p, ':')) {
                    capture = false;
                } else if (rx_take(p, '>')) {
                    capture = false;
                    atomic = true;
                } else if ((rx_ascii_letter(ch) && ch != 'P') || ch == '-') {
                    if (!rx_flags(p)) return -1;
                    if (rx_take(p, ')')) {
                        return rx_node_at(p, (rx_node){.op=RX_MODE, .offset=at});
                    }
                    rx_take(p, ':');
                    capture = false;
                } else {
                    rx_take(p, 'P');
                    if (!rx_take(p, '<') || rx_peek(p) == '=' || rx_peek(p) == '!')
                        return rx_error(p, RX_UNSUPPORTED, at + 1);
                    named = true;
                }
            }
            if (++p->depth > RX_MAX_DEPTH) return rx_error(p, RX_LIMIT, at);
            if (capture) {
                if (p->pattern->groups == RX_MAX_GROUPS) return rx_error(p, RX_LIMIT, at);
                node.op = RX_CAPTURE;
                node.value = (uint32_t)++p->pattern->groups;
                if (named && !rx_save_name(p, node.value)) return -1;
            }
            node.left = rx_expression(p);
            if (node.left < 0) return -1;
            if (!rx_take(p, ')')) return rx_error(p, RX_GROUP, at);
            --p->depth;
            p->flags = outer_flags;
            if (atomic) return rx_atomic(p, node.left, at);
            if (node.op != RX_CAPTURE) return node.left;
            p->group_width[node.value] = p->nodes[node.left].width;
            p->group_closed[node.value] = true;
            break;
        }
        case '[': return rx_class(p, at);
        case '.': node.op = RX_ANY; break;
        case '^': node.op = RX_START; break;
        case '$': node.op = RX_END; break;
        case '\\':
            if (rx_take(p, 'g')) {
                if (rx_take(p, '<')) return rx_subroutine(p, at, '>', false);
                if (rx_take(p, '\'')) return rx_subroutine(p, at, '\'', false);
                return rx_error(p, RX_ESCAPE_ERROR, at);
            }
            node.op = rx_escape(p, false, &node.value);
            if (node.op < 0) return -1;
            if (node.op == RX_START || node.op == RX_END) node.flags &= ~RX_MULTILINE;
            if (node.op == RX_CLASS) {
                const size_t start = p->num_ranges;
                if (!rx_add_range(p, RX_SET_UNION, (uint32_t)start + 2, at) ||
                    !rx_shorthand(p, node.value, at)) return -1;
                node.value = (uint32_t)start;
                node.extra = (uint32_t)p->num_ranges;
            }
            break;
        case '*': case '+': case '?': case '{': case '}': case ']':
            return rx_error(p, RX_SYNTAX, at);
        default: break;
    }
    return rx_node_at(p, node);
}

static int rx_number(rx_parser *p, size_t quantifier) {
    const size_t start = p->at;
    unsigned n = 0;
    unsigned digit;
    while ((digit = rx_peek(p)) >= '0' && digit <= '9') {
        ++p->at;
        n = n * 10 + digit - '0';
        if (n > RX_MAX_CODE) return rx_error(p, RX_LIMIT, quantifier);
    }
    return p->at == start ? rx_error(p, RX_SYNTAX, p->at) : (int)n;
}

static int rx_quantified(rx_parser *p) {
    const int atom = rx_atom(p);
    if (atom < 0) return -1;
    if (p->nodes[atom].op == RX_MODE) {
        p->nodes[atom].op = RX_EMPTY;
        return atom;
    }
    rx_layout(p, false);
    if (p->quoted) return atom;
    const size_t at = p->at;
    const unsigned ch = rx_peek(p);
    int min, max;
    switch (ch) {
        case '*': ++p->at; min = 0; max = -1; break;
        case '+': ++p->at; min = 1; max = -1; break;
        case '?': ++p->at; min = 0; max = 1; break;
        case '{':
            ++p->at;
            min = rx_number(p, at);
            if (min < 0) return -1;
            max = min;
            if (rx_take(p, ',')) {
                max = -1;
                if (rx_peek(p) != '}') {
                    max = rx_number(p, at);
                    if (max < 0) return -1;
                }
            }
            if (!rx_take(p, '}') || (max >= 0 && max < min)) return rx_error(p, RX_SYNTAX, at);
            break;
        default: return atom;
    }
    if (p->nodes[atom].op == RX_LOOK) return rx_error(p, RX_UNSUPPORTED, at);
    const bool lazy = rx_take(p, '?');
    const bool possessive = !lazy && rx_take(p, '+');
    switch (rx_peek(p)) {
        case '*': case '+': case '?': case '{':
            return rx_error(p, RX_INVALID_QUANTIFIER, p->at);
        default:
            break;
    }
    int repeat = rx_node_at(p, (rx_node){.op=RX_REPEAT, .left=atom, .right=max,
        .value=(uint32_t)min, .offset=at, .flag=lazy});
    if (repeat >= 0 && possessive) repeat = rx_atomic(p, repeat, at);
    return repeat;
}

static int rx_sequence(rx_parser *p) {
    int tree = -1;
    while (true) {
        rx_layout(p, false);
        if (p->at == p->length || (!p->quoted && (rx_peek(p) == ')' || rx_peek(p) == '|'))) break;
        const size_t offset = p->at;
        const int item = rx_quantified(p);
        if (item < 0) return -1;
        if (tree < 0) tree = item;
        else tree = rx_node_at(p, (rx_node){.op=RX_CONCAT, .left=tree, .right=item, .offset=offset});
        if (tree < 0) return -1;
    }
    return tree < 0 ? rx_node_at(p, (rx_node){.op=RX_EMPTY, .offset=p->at}) : tree;
}

static int rx_expression(rx_parser *p) {
    int tree = rx_sequence(p);
    while (tree >= 0 && rx_take(p, '|')) {
        const size_t offset = p->at - 1;
        const int right = rx_sequence(p);
        if (right < 0) return -1;
        tree = rx_node_at(p, (rx_node){.op=RX_ALT, .left=tree, .right=right, .offset=offset});
    }
    return tree;
}

static int rx_emit(rx_parser *p, rx_inst inst, size_t offset) {
    rx_pattern *re = p->pattern;
    if (re->count == RX_MAX_CODE) return rx_error(p, RX_LIMIT, offset);
    if (re->count == re->capacity) {
        const size_t capacity = re->capacity ? re->capacity * 2 : 32;
        rx_inst *next = realloc(re->code, capacity * sizeof(*next));
        if (!next) return rx_error(p, RX_OOM, offset);
        re->code = next;
        re->capacity = capacity;
    }
    re->code[re->count] = inst;
    return (int)re->count++;
}

static int rx_lower(rx_parser *p, int index, int next);

static int rx_lower_look(rx_parser *p, rx_node node, int yes, int no) {
    if (p->pattern->looks == RX_MAX_LOOKS) return rx_error(p, RX_LIMIT, node.offset);
    ++p->pattern->looks;
    const int accept = rx_emit(p, (rx_inst){.op=RX_MATCH}, node.offset);
    const int body = rx_lower(p, node.left, accept);
    if (body < 0) return -1;
    const rx_width width = node.flags & RX_LOOK_BEHIND ?
        p->nodes[node.left].width : (rx_width){0, 0};
    return rx_emit(p, (rx_inst){.op=RX_LOOK, .next=yes, .other=body, .on_miss=no,
        .value=node.value, .extra=width.max, .min_width=width.min, .flags=node.flags}, node.offset);
}

/* Lower backwards from a continuation. Each Split's first arm has priority. */
static int rx_lower(rx_parser *p, int index, int next) {
    if (next < 0) return -1;
    const rx_node node = p->nodes[index];
    if (++p->lower_work > RX_MAX_LOWER_WORK) return rx_error(p, RX_LIMIT, node.offset);
    switch (node.op) {
        case RX_EMPTY:
            return next;
        case RX_CONCAT:
            return rx_lower(p, node.left, rx_lower(p, node.right, next));
        case RX_ALT: {
            const int left = rx_lower(p, node.left, next);
            if (left < 0) return -1;
            const int right = rx_lower(p, node.right, next);
            if (right < 0) return -1;
            return rx_emit(p, (rx_inst){.op=RX_SPLIT, .next=left, .other=right}, node.offset);
        }
        case RX_CAPTURE: {
            const int end = rx_emit(p, (rx_inst){.op=RX_SAVE, .next=next, .value=2*node.value+1}, node.offset);
            const int child = rx_lower(p, node.left, end);
            if (child < 0) return -1;
            return rx_emit(p, (rx_inst){.op=RX_SAVE, .next=child, .value=2*node.value}, node.offset);
        }
        case RX_NEWLINE: {
            const int tail = rx_emit(p, (rx_inst){.op=RX_CR_TAIL, .next=next}, node.offset);
            if (tail < 0) return -1;
            return rx_emit(p, (rx_inst){.op=RX_NEWLINE, .next=next, .other=tail}, node.offset);
        }
        case RX_ATOMIC: {
            const int leave = rx_emit(p, (rx_inst){.op=RX_ATOMIC_LEAVE, .next=next}, node.offset);
            const int body = rx_lower(p, node.left, leave);
            if (body < 0) return -1;
            return rx_emit(p, (rx_inst){.op=RX_ATOMIC_ENTER, .next=body}, node.offset);
        }
        case RX_LOOK:
            return rx_lower_look(p, node, next, -1);
        case RX_GROUP_IF: case RX_ASSERT_IF: case RX_CALL_IF: {
            const int yes = rx_lower(p, node.left, next);
            if (yes < 0) return -1;
            const int no = rx_lower(p, node.right, next);
            if (no < 0) return -1;
            if (node.op == RX_ASSERT_IF) return rx_lower_look(p, p->nodes[node.extra], yes, no);
            return rx_emit(p, (rx_inst){.op=node.op, .next=yes, .other=no, .value=node.value}, node.offset);
        }
        case RX_REPEAT:
            if (node.right < 0) {
                const int choice = rx_emit(p, (rx_inst){.op=RX_SPLIT}, node.offset);
                if (choice < 0) return -1;
                const bool guard = p->pattern->uses_backtracking && p->nodes[node.left].nullable;
                int tail = choice;
                if (guard) {
                    tail = rx_emit(p, (rx_inst){.op=RX_PROGRESS, .next=choice,
                        .other=next, .value=(uint32_t)choice}, node.offset);
                }
                int child = rx_lower(p, node.left, tail);
                if (child < 0) return -1;
                if (guard) {
                    child = rx_emit(p, (rx_inst){.op=RX_MARK, .next=child,
                        .value=(uint32_t)choice}, node.offset);
                    if (child < 0) return -1;
                }
                p->pattern->code[choice].next = node.flag ? next : child;
                p->pattern->code[choice].other = node.flag ? child : next;
                if (!guard && node.value == 0 && p->nodes[node.left].nullable) {
                    // Give a first empty iteration its own route to the exit.
                    // A direct star would discard it at the already-seen split.
                    next = rx_emit(p, (rx_inst){.op=RX_SPLIT, .next=node.flag ? next : child,
                        .other=node.flag ? child : next}, node.offset);
                    if (next < 0) return -1;
                } else {
                    next = choice;
                }
            } else {
                for (int i = node.right; i > (int)node.value; --i) {
                    const int child = rx_lower(p, node.left, next);
                    if (child < 0) return -1;
                    next = rx_emit(p, (rx_inst){.op=RX_SPLIT, .next=node.flag ? next : child,
                        .other=node.flag ? child : next}, node.offset);
                    if (next < 0) return -1;
                }
            }
            for (uint32_t i = 0; i < node.value; ++i) {
                next = rx_lower(p, node.left, next);
                if (next < 0) return -1;
            }
            return next;
        default:
            return rx_emit(p, (rx_inst){.op=node.op, .next=next, .value=node.value,
                .extra=node.extra, .flags=node.flags, .flag=node.flag}, node.offset);
    }
}

void tn_regex_free(void *handle) {
    rx_pattern *pattern = handle;
    if (!pattern) return;
    free(pattern->code);
    free(pattern->ranges);
    free(pattern->unions);
    free(pattern->repeat.bmp);
    free(pattern);
}

// Merge small flat unions of positive Unicode properties into disjoint intervals.
static void rx_merge_property_classes(rx_parser *p) {
    enum { RX_MAX_UNION_MEMBERS = 4, RX_MAX_UNION_RANGES = 8192 };
    rx_pattern *re = p->pattern;
    if (!p->num_ranges) return;
    rx_range offsets[RX_MAX_RANGES] = {0};
    size_t used = 0, capacity = 0;
    for (size_t i = 0; i < re->count; ++i) {
        rx_inst *inst = &re->code[i];
        if (inst->op != RX_CLASS || (inst->flags & RX_ICASE)) continue;
        const size_t first = inst->value + 1, end = inst->extra;
        const rx_range header = p->ranges[inst->value];
        if (header.last != end || end - first < 2 || end - first > RX_MAX_UNION_MEMBERS) continue;
        rx_range *offset = &offsets[inst->value];
        if (!offset->last) {
            rx_unicode_range sets[RX_MAX_UNION_MEMBERS];
            size_t count = 0, limit = 0;
            for (size_t j = first; j < end; ++j) {
                const uint32_t member = p->ranges[j].first;
                if (member < RX_PROPERTY_BASE || member >= RX_SHORTHAND_BASE ||
                    ((member - RX_PROPERTY_BASE) & 1)) break;
                const rx_unicode_range set = rx_unicode_sets[(member - RX_PROPERTY_BASE) >> 1];
                sets[count++] = set;
                limit += set.last - set.first;
            }
            if (count != end - first || !limit || limit > RX_MAX_UNION_RANGES - used) continue;
            if (used + limit > capacity) {
                const size_t next_capacity = used + limit;
                rx_range *ranges = realloc(re->unions, next_capacity * sizeof(*ranges));
                if (!ranges) continue;
                re->unions = ranges;
                capacity = next_capacity;
            }
            offset->first = (uint32_t)used;
            while (true) {
                size_t next = count;
                for (size_t j = 0; j < count; ++j) {
                    if (sets[j].first == sets[j].last) continue;
                    if (next == count || rx_unicode_ranges[sets[j].first].first <
                        rx_unicode_ranges[sets[next].first].first) next = j;
                }
                if (next == count) break;
                const rx_unicode_range range = rx_unicode_ranges[sets[next].first++];
                if (used > offset->first && range.first <= re->unions[used - 1].last + 1) {
                    if (range.last > re->unions[used - 1].last) re->unions[used - 1].last = range.last;
                } else {
                    re->unions[used++] = (rx_range){range.first, range.last};
                }
            }
            offset->last = (uint32_t)used;
        }
        inst->op = RX_CLASS_UNION;
        inst->value = offset->first;
        inst->extra = offset->last;
    }
}

static bool rx_repeat_shape(const rx_node *nodes, int index, rx_class_repeat *repeat,
                            bool *seen_repeat) {
    const rx_node *node = &nodes[index];
    switch (node->op) {
        case RX_CONCAT:
            return rx_repeat_shape(nodes, node->left, repeat, seen_repeat) &&
                   rx_repeat_shape(nodes, node->right, repeat, seen_repeat);
        case RX_EMPTY:
            return true;
        case RX_START:
            if (*seen_repeat || (node->flags & RX_MULTILINE)) return false;
            repeat->starts_at_zero = true;
            return true;
        case RX_END:
            if (!*seen_repeat || (node->flags & RX_MULTILINE)) return false;
            repeat->ends_at_length = true;
            return true;
        case RX_REPEAT:
            if (*seen_repeat || node->right == 0 ||
                (nodes[node->left].op != RX_CLASS && nodes[node->left].op != RX_PROPERTY)) return false;
            *seen_repeat = true;
            repeat->min = node->value;
            repeat->max = node->right < 0 ? SIZE_MAX : (size_t)node->right;
            repeat->lazy = node->flag;
            return true;
        default:
            return false;
    }
}

static void rx_bmp_set(uint64_t *bmp, uint32_t first, uint32_t last) {
    if (first > UINT16_MAX) return;
    if (last > UINT16_MAX) last = UINT16_MAX;
    const uint32_t first_word = first >> 6, last_word = last >> 6;
    const uint64_t start_mask = UINT64_MAX << (first & 63);
    const uint64_t end_mask = UINT64_MAX >> (63 - (last & 63));
    if (first_word == last_word) {
        bmp[first_word] |= start_mask & end_mask;
        return;
    }
    bmp[first_word] |= start_mask;
    if (last_word > first_word + 1)
        memset(bmp + first_word + 1, 0xff, (last_word - first_word - 1) * sizeof(*bmp));
    bmp[last_word] |= end_mask;
}

static void rx_prepare_class_repeat(rx_parser *p, int tree) {
    rx_pattern *re = p->pattern;
    rx_class_repeat repeat = {0};
    bool seen_repeat = false;
    if (re->uses_backtracking || re->groups ||
        !rx_repeat_shape(p->nodes, tree, &repeat, &seen_repeat) || !seen_repeat) return;
    // The accepted shape has one consuming node, potentially unrolled by lowering.
    for (size_t i = 0; i < re->count; ++i) {
        const rx_inst *inst = &re->code[i];
        if (inst->op == RX_CLASS || inst->op == RX_CLASS_UNION || inst->op == RX_PROPERTY) {
            repeat.predicate = inst;
            break;
        }
    }
    const rx_inst *inst = repeat.predicate;
    if (!inst) return;
    if (inst->op == RX_CLASS && inst->extra - inst->value == 2 &&
        !inst->flag && !(inst->flags & RX_ICASE)) {
        const rx_range range = re->ranges[inst->value + 1];
        if (range.last < 128 && range.first <= range.last) {
            repeat.ascii_range = true;
            repeat.ascii_first = range.first;
            repeat.ascii_last = range.last;
        }
    }
    if ((inst->op == RX_CLASS_UNION || inst->op == RX_PROPERTY) && !(inst->flags & RX_ICASE)) {
        repeat.bmp = calloc((UINT16_MAX + 1u) / 64, sizeof(*repeat.bmp));
        if (repeat.bmp && inst->op == RX_CLASS_UNION) {
            repeat.invert_bmp = inst->flag;
            for (size_t i = inst->value; i < inst->extra; ++i)
                rx_bmp_set(repeat.bmp, re->unions[i].first, re->unions[i].last);
        } else if (repeat.bmp) {
            repeat.invert_bmp = (inst->value & 1) != 0;
            const rx_unicode_range set = rx_unicode_sets[inst->value >> 1];
            for (size_t i = set.first; i < set.last; ++i)
                rx_bmp_set(repeat.bmp, rx_unicode_ranges[i].first, rx_unicode_ranges[i].last);
        }
    }
    re->repeat = repeat;
}

static void rx_resolve_groups(rx_parser *p) {
    rx_pattern *re = p->pattern;
    for (size_t i = 0; !p->error && i < p->num_nodes; ++i) {
        rx_node *node = &p->nodes[i];
        if (node->op != RX_GROUP_IF && node->op != RX_CALL_IF && node->op != RX_CALL) continue;
        size_t group = node->flag ?
            tn_regex_group_index(re, p->input + node->value, node->extra) : node->value;
        if (!group && node->op == RX_GROUP_IF && node->flag && node->flags &&
            p->input[node->value] == 'R') {
            const uint8_t *name = p->input + node->value;
            size_t length = 1;
            while (length < node->extra && rx_ascii_digit(name[length]) && group <= RX_MAX_GROUPS)
                group = 10 * group + name[length++] - '0';
            if (length == node->extra && group <= RX_MAX_GROUPS) {
                node->op = RX_CALL_IF;
                if (length == 1) group = RX_ANY_CALL;
            }
        }
        const bool valid = node->op == RX_CALL ? (!node->flag || group != 0) && group <= re->groups :
            node->op == RX_CALL_IF ? (group == RX_ANY_CALL || (group <= re->groups &&
                (group != 0 || node->flags))) :
            group != 0 && group <= re->groups;
        if (!valid) {
            rx_error(p, RX_INVALID_REFERENCE, node->offset);
            break;
        }
        node->value = (uint32_t)group;
        if (node->op == RX_CALL) re->call_mask |= UINT64_C(1) << group;
    }
}

static void rx_lower_subroutines(rx_parser *p, int root) {
    rx_pattern *re = p->pattern;
    if (!re->call_mask) return;
    const int accept = rx_emit(p, (rx_inst){.op=RX_RETURN}, p->length);
    if (accept < 0) return;
    int definitions[RX_MAX_GROUPS + 1];
    definitions[0] = root;
    for (size_t group = 1; group <= re->groups; ++group) definitions[group] = -1;
    for (size_t i = 0; i < p->num_nodes; ++i) {
        const rx_node *node = &p->nodes[i];
        if (node->op != RX_CAPTURE) continue;
        int *index = &definitions[node->value];
        if (*index < 0 || node->offset < p->nodes[*index].offset) *index = (int)i;
    }
    for (size_t group = 0; group <= re->groups; ++group) {
        if (!(re->call_mask & (UINT64_C(1) << group))) continue;
        if (definitions[group] < 0) { rx_error(p, RX_INVALID_REFERENCE, 0); return; }
        re->calls[group] = rx_lower(p, definitions[group], accept);
        if (re->calls[group] < 0) return;
    }
}

void *tn_regex_compile(const uint8_t *input, size_t length, int *error, size_t *offset) {
    *offset = 0;
    *error = 0;
    if (length > RX_MAX_PATTERN) { *offset = RX_MAX_PATTERN; *error = RX_LIMIT; return NULL; }
    rx_parser *p = calloc(1, sizeof(*p));
    rx_pattern *re = calloc(1, sizeof(*re));
    if (!p || !re) { free(p); free(re); *error = RX_OOM; return NULL; }
    p->input = input;
    p->length = length;
    p->pattern = re;
    const int tree = rx_expression(p);
    if (tree >= 0 && p->at != length) rx_error(p, RX_SYNTAX, p->at);
    rx_resolve_groups(p);
    if (!p->error) {
        const int match = rx_emit(p, (rx_inst){.op=RX_MATCH}, length);
        const int save = match < 0 ? -1 : rx_emit(p, (rx_inst){.op=RX_SAVE, .next=match, .value=1}, length);
        re->entry = rx_lower(p, tree, save);
        if (!p->error) rx_lower_subroutines(p, tree);
    }
    if (!p->error && p->num_ranges) {
        re->ranges = malloc(p->num_ranges * sizeof(*re->ranges));
        if (!re->ranges) rx_error(p, RX_OOM, 0);
        else memcpy(re->ranges, p->ranges, p->num_ranges * sizeof(*re->ranges));
    }
    if (!p->error) {
        rx_merge_property_classes(p);
        rx_prepare_class_repeat(p, tree);
    }
    *error = p->error;
    *offset = p->offset;
    free(p);
    if (*error) { tn_regex_free(re); return NULL; }
    return re;
}

size_t tn_regex_capture_count(const void *handle) {
    const rx_pattern *re = handle;
    return re->groups;
}

void tn_regex_copy_names(const void *handle, uint8_t *out) {
    const rx_pattern *re = handle;
    memcpy(out, re->names, re->names_length + 1);
}

typedef struct {
    uint32_t *seen;
    uint32_t generation;
    int *pcs;
    size_t count, history_slots;
    size_t *captures;
} rx_list;

typedef struct {
    const rx_pattern *pattern;
    const uint8_t *input;
    size_t *look_storage;
    size_t at, length, slots, search_start;
    bool word_before, word_after;
} rx_step;

static bool rx_word(uint32_t ch) {
    return (ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z') ||
           (ch >= '0' && ch <= '9') || ch == '_';
}

static size_t rx_history_slots(size_t slots) { return slots == 2 ? 1 : slots; }

static bool rx_run(const rx_step *context, size_t *storage, int entry, size_t start,
                   size_t end_at, bool anchored, size_t *result);
static bool rx_line_anchor(const rx_step *step, const rx_inst *inst, size_t at) {
    if (inst->op == RX_START ? at == 0 : at == step->length) return true;
    if (!(inst->flags & RX_MULTILINE)) return false;
    const unsigned before = at > 0 ? step->input[at - 1] : 0;
    const unsigned after = at < step->length ? step->input[at] : 0;
    if (!(inst->flags & RX_CRLF)) return (inst->op == RX_START ? before : after) == '\n';
    if (inst->op == RX_START) return before == '\n' || (before == '\r' && after != '\n');
    return after == '\r' || (after == '\n' && before != '\r');
}

static void rx_add(rx_list *list, const rx_step *step, int pc, size_t *captures);

static bool rx_look_start(const uint8_t *input, size_t at, uint32_t width, size_t *start) {
    *start = at;
    for (uint32_t n = 0; n < width; ++n) {
        if (!*start) return false;
        do { --*start; } while (*start && (input[*start] & 0xC0) == 0x80);
    }
    return true;
}

static bool rx_has_property(uint32_t predicate, uint32_t scalar);

static bool rx_unicode_boundary(const rx_step *step, size_t at) {
    size_t previous;
    const bool before = rx_look_start(step->input, at, 1, &previous) &&
        rx_has_property(RX_UNICODE_WORD, rx_read(step->input, &previous));
    const bool after = at < step->length &&
        rx_has_property(RX_UNICODE_WORD, rx_read(step->input, &at));
    return before != after;
}

static bool rx_final_end(const rx_step *step, const rx_inst *inst, size_t at) {
    if (at == step->length) return true;
    const unsigned ch = step->input[at];
    const size_t remaining = step->length - at;
    if (!(inst->flags & RX_CRLF)) return remaining == 1 && ch == '\n';
    if (ch == '\r') return remaining == 1 || (remaining == 2 && step->input[at + 1] == '\n');
    return remaining == 1 && ch == '\n' && (at == 0 || step->input[at - 1] != '\r');
}

static bool rx_at_lf(const rx_step *step, size_t at) {
    return at < step->length && step->input[at] == '\n';
}

static bool rx_check_look(const rx_step *step, const rx_inst *inst, size_t *result) {
    size_t start;
    const bool behind = (inst->flags & RX_LOOK_BEHIND) != 0;
    if (!rx_look_start(step->input, step->at, behind ? inst->extra : 0, &start)) return false;
    return rx_run(step, step->look_storage, inst->other, start, behind ? step->at : SIZE_MAX, true, result);
}

// Apply only the participating groups of a successful positive assertion.
// Other NFA paths still use the capture history they had before this edge.
static void rx_look_edge(rx_list *list, const rx_step *step, const rx_inst *inst, size_t *captures) {
    size_t found[2 * (RX_MAX_GROUPS + 1)];
    const bool success = rx_check_look(step, inst, found);
    const bool negated = (inst->flags & RX_LOOK_NEGATIVE) != 0;
    if (success == negated) return;
    const size_t first = 2 * (inst->value & 255);
    const size_t end = 2 * (inst->value >> 8);
    size_t saved[2 * (RX_MAX_GROUPS + 1)];
    if (!negated) {
        for (size_t i = first; i < end; ++i) {
            saved[i] = captures[i];
            if (found[i] != SIZE_MAX) captures[i] = found[i];
        }
    }
    rx_add(list, step, inst->next, captures);
    if (!negated) {
        for (size_t i = first; i < end; ++i) captures[i] = saved[i];
    }
}

/* Deduplication keeps the highest-priority capture history at each PC. Each
   epsilon edge is visited at most once per input position. */
static void rx_add(rx_list *list, const rx_step *step, int pc, size_t *captures) {
    while (list->seen[pc] != list->generation) {
        list->seen[pc] = list->generation;
        const rx_inst *inst = &step->pattern->code[pc];
        switch (inst->op) {
            case RX_SPLIT:
                rx_add(list, step, inst->next, captures);
                pc = inst->other;
                break;
            case RX_SAVE: {
                if (inst->value == 1) {
                    // RX_MATCH records the full match's end.
                    pc = inst->next;
                    break;
                }
                const size_t old = captures[inst->value];
                captures[inst->value] = step->at;
                rx_add(list, step, inst->next, captures);
                captures[inst->value] = old;
                return;
            }
            case RX_LOOK:
                rx_look_edge(list, step, inst, captures);
                return;
            case RX_START:
            case RX_END:
                if (!rx_line_anchor(step, inst, step->at)) return;
                pc = inst->next;
                break;
            case RX_BOUNDARY:
            case RX_NOT_BOUNDARY: {
                const bool boundary = inst->flags & RX_UNICODE ? rx_unicode_boundary(step, step->at) :
                    step->word_before != step->word_after;
                if (boundary != (inst->op == RX_BOUNDARY)) return;
                pc = inst->next;
                break;
            }
            case RX_SCAN_START:
                if (step->at != step->search_start) return;
                pc = inst->next;
                break;
            case RX_FINAL_END:
                if (!rx_final_end(step, inst, step->at)) return;
                pc = inst->next;
                break;
            case RX_CR_TAIL:
                if (!rx_at_lf(step, step->at)) {
                    pc = inst->next;
                    break;
                }
                // The CR belongs to the preceding instruction. A following LF is mandatory.
                /* fall through */
            default:
                list->pcs[list->count] = pc;
                if (list->history_slots == 1)
                    list->captures[list->count] = captures[0];
                else
                    memcpy(list->captures + list->count * list->history_slots,
                           captures, list->history_slots * sizeof(size_t));
                ++list->count;
                return;
        }
    }
}

static bool rx_has_property(uint32_t predicate, uint32_t scalar) {
    const rx_unicode_range set = rx_unicode_sets[predicate >> 1];
    size_t lo = set.first, hi = set.last;
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        if (rx_unicode_ranges[mid].last < scalar) lo = mid + 1;
        else hi = mid;
    }
    const bool found = lo < set.last && rx_unicode_ranges[lo].first <= scalar;
    return found != ((predicate & 1) != 0);
}

static const rx_fold_entry *rx_fold(uint32_t scalar) {
    size_t lo = 0, hi = sizeof(rx_fold_index) / sizeof(*rx_fold_index);
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        const rx_fold_entry *entry = &rx_fold_index[mid];
        if (entry->scalar == scalar) return entry;
        if (entry->scalar < scalar) lo = mid + 1;
        else hi = mid;
    }
    return NULL;
}

static bool rx_range_contains(rx_range range, uint32_t ch) {
    return range.first <= ch && ch <= range.last;
}

static bool rx_folded_range(rx_range range, uint32_t ch, const rx_fold_entry *fold) {
    if (rx_range_contains(range, ch)) return true;
    if (fold) {
        for (uint32_t i = 0; i < fold->length; ++i)
            if (rx_range_contains(range, rx_fold_members[fold->start + i])) return true;
    }
    return false;
}

static bool rx_folded_property(uint32_t predicate, uint32_t ch, const rx_fold_entry *fold) {
    const uint32_t positive = predicate & ~1u;
    bool hit = rx_has_property(positive, ch);
    if (!hit && fold) {
        for (uint32_t i = 0; i < fold->length && !hit; ++i)
            hit = rx_has_property(positive, rx_fold_members[fold->start + i]);
    }
    return hit != ((predicate & 1) != 0);
}

static bool rx_match_shorthand(unsigned kind, uint32_t ch) {
    bool matched;
    switch (kind | 32) {
        case 'd': matched = ch >= '0' && ch <= '9'; break;
        case 's': matched = ch == ' ' || (ch >= 9 && ch <= 13); break;
        default: matched = rx_word(ch); break;
    }
    return matched != ((kind & 32) == 0);
}

static bool rx_match_posix(uint32_t predicate, uint32_t ch, bool icase) {
    const bool alpha = rx_ascii_letter(ch);
    const bool digit = rx_ascii_digit(ch);
    const bool graph = ch >= 33 && ch <= 126;
    bool matched;
    switch (predicate >> 1) {
        case RX_POSIX_ALNUM: matched = alpha || digit; break;
        case RX_POSIX_ALPHA: matched = alpha; break;
        case RX_POSIX_ASCII: matched = ch < 128; break;
        case RX_POSIX_BLANK: matched = ch == ' ' || ch == '\t'; break;
        case RX_POSIX_CNTRL: matched = ch < 32 || ch == 127; break;
        case RX_POSIX_DIGIT: matched = digit; break;
        case RX_POSIX_GRAPH: matched = graph; break;
        case RX_POSIX_LOWER: matched = icase ? alpha : ch >= 'a' && ch <= 'z'; break;
        case RX_POSIX_PRINT: matched = ch >= 32 && ch <= 126; break;
        case RX_POSIX_PUNCT: matched = graph && !alpha && !digit; break;
        case RX_POSIX_SPACE: matched = rx_match_shorthand('s', ch); break;
        case RX_POSIX_UPPER: matched = icase ? alpha : ch >= 'A' && ch <= 'Z'; break;
        case RX_POSIX_WORD: matched = rx_word(ch); break;
        default: matched = rx_hex_digit(ch) >= 0; break;
    }
    return matched != ((predicate & 1) != 0);
}

static bool rx_class_matches(const rx_range *ranges, size_t start, size_t end,
                             uint32_t ch, const rx_fold_entry *fold, bool icase) {
    bool matched = false;
    for (size_t segment = start; segment < end; segment = ranges[segment].last) {
        const rx_range header = ranges[segment];
        // A false left operand stays false under intersection and subtraction.
        if (segment != start && !matched) return false;
        bool found = false;
        for (size_t i = segment + 1; i < header.last && !found; ) {
            const rx_range member = ranges[i++];
            if (member.first >= RX_SET_NESTED) {
                found = rx_class_matches(ranges, i, member.last, ch, fold, icase) !=
                    (member.first == RX_SET_NESTED + 1);
                i = member.last;
            } else if (member.first >= RX_POSIX_BASE) {
                found = rx_match_posix(member.first - RX_POSIX_BASE, ch, icase);
            } else if (member.first >= RX_SHORTHAND_BASE) {
                found = rx_match_shorthand(member.first - RX_SHORTHAND_BASE, ch);
            } else if (member.first >= RX_PROPERTY_BASE) {
                found = rx_folded_property(member.first - RX_PROPERTY_BASE, ch, fold);
            } else {
                found = rx_folded_range(member, ch, fold);
            }
        }
        matched = header.first == RX_SET_SUBTRACT ? !found : found;
    }
    return matched;
}

static bool rx_newline(uint32_t ch) {
    return (ch >= '\n' && ch <= '\r') || ch == 0x85 || ch == 0x2028 || ch == 0x2029;
}

static bool rx_consumes(const rx_pattern *pattern, const rx_inst *inst, uint32_t ch) {
    if (inst->op == RX_NEWLINE) return rx_newline(ch);
    if (inst->op == RX_CR_TAIL) return ch == '\n';
    if (inst->op == RX_ANY)
        return (inst->flags & RX_DOTALL) || (ch != '\n' && (ch != '\r' || !(inst->flags & RX_CRLF)));
    if (inst->op == RX_CHAR) {
        if (inst->value == ch) return true;
        if (!(inst->flags & RX_ICASE)) return false;
        if (ch < 128 && inst->value < 128)
            return rx_ascii_letter(ch) && rx_ascii_letter(inst->value) && (ch | 32) == (inst->value | 32);
        return rx_folded_range((rx_range){inst->value, inst->value}, ch, rx_fold(ch));
    }
    if (inst->op == RX_CLASS_UNION) {
        size_t lo = inst->value, hi = inst->extra;
        while (lo < hi) {
            const size_t mid = lo + (hi - lo) / 2;
            if (pattern->unions[mid].last < ch) lo = mid + 1;
            else hi = mid;
        }
        const bool found = lo < inst->extra && pattern->unions[lo].first <= ch;
        return found != inst->flag;
    }
    const rx_fold_entry *fold = inst->flags & RX_ICASE ? rx_fold(ch) : NULL;
    if (inst->op == RX_PROPERTY) return rx_folded_property(inst->value, ch, fold);
    return rx_class_matches(pattern->ranges, inst->value, inst->extra, ch, fold,
                            (inst->flags & RX_ICASE) != 0) != inst->flag;
}

static bool rx_repeat_contains(const rx_pattern *re, uint32_t ch) {
    const rx_class_repeat *repeat = &re->repeat;
    if (repeat->ascii_range) return ch >= repeat->ascii_first && ch <= repeat->ascii_last;
    if (repeat->bmp && ch <= UINT16_MAX) {
        const bool hit = (repeat->bmp[ch >> 6] >> (ch & 63)) & 1;
        return hit != repeat->invert_bmp;
    }
    return rx_consumes(re, repeat->predicate, ch);
}

static size_t rx_ascii_range_run(const uint8_t *input, size_t length, uint32_t first, uint32_t last) {
    size_t at = 0;
#ifdef TN_REGEX_SSE2
    const __m128i lower = _mm_set1_epi8((char)first), upper = _mm_set1_epi8((char)last);
    while (length - at >= 16) {
        const __m128i bytes = _mm_loadu_si128((const __m128i *)(input + at));
        const __m128i outside = _mm_or_si128(_mm_cmpgt_epi8(lower, bytes), _mm_cmpgt_epi8(bytes, upper));
        if (_mm_movemask_epi8(outside)) break;
        at += 16;
    }
#endif
    while (at < length && input[at] >= first && input[at] <= last) ++at;
    return at;
}

// The subject is validated UTF-8. For BMP scalars, the trailing byte
// already carries the bit index within a bitmap word.
static size_t rx_bmp_repeat_run(const rx_pattern *re, const uint8_t *input, size_t length,
                                size_t at, size_t *count) {
    const rx_class_repeat *repeat = &re->repeat;
    const uint64_t *bmp = repeat->bmp;
    size_t matched = 0;
    while (at < length) {
        const unsigned lead = input[at];
        size_t end = at + 1;
        bool hit;
        if (lead < 0x80) {
            hit = (bmp[lead >> 6] >> (lead & 63)) & 1;
        } else if (lead < 0xE0) {
            hit = (bmp[lead & 31] >> (input[end] & 63)) & 1;
            ++end;
        } else if (lead < 0xF0) {
            const unsigned word = ((lead & 15) << 6) | (input[end] & 63);
            hit = (bmp[word] >> (input[end + 1] & 63)) & 1;
            end += 2;
        } else {
            end = at;
            if (!rx_consumes(re, repeat->predicate, rx_read(input, &end))) break;
            at = end;
            ++matched;
            continue;
        }
        if (hit == repeat->invert_bmp) break;
        at = end;
        ++matched;
    }
    *count = matched;
    return at;
}

static bool rx_search_class_repeat(const rx_pattern *re, const uint8_t *input, size_t length,
                                   size_t start, size_t *result) {
    const rx_class_repeat *repeat = &re->repeat;
    if (repeat->starts_at_zero && start != 0) return false;

    // With only an end anchor, the earliest viable match is the longest suffix within the bound.
    if (repeat->ends_at_length && !repeat->starts_at_zero) {
        size_t at = length, count = 0;
        while (at > start && count < repeat->max) {
            size_t previous;
            rx_look_start(input, at, 1, &previous);
            size_t end = previous;
            if (!rx_repeat_contains(re, rx_read(input, &end))) break;
            at = previous;
            ++count;
        }
        if (count < repeat->min) return false;
        result[0] = at;
        result[1] = length;
        return true;
    }

    const size_t max = repeat->lazy && !repeat->ends_at_length ? repeat->min : repeat->max;
    for (;;) {
        size_t at = start, count = 0;
        if (repeat->ascii_range && start < length) {
            const size_t remaining = length - start;
            count = rx_ascii_range_run(input + start, max < remaining ? max : remaining,
                                       repeat->ascii_first, repeat->ascii_last);
            at += count;
        } else if (repeat->bmp && max == SIZE_MAX) {
            at = rx_bmp_repeat_run(re, input, length, start, &count);
        } else {
            while (at < length && count < max) {
                size_t end = at;
                if (!rx_repeat_contains(re, rx_read(input, &end))) break;
                at = end;
                ++count;
            }
        }
        if (count >= repeat->min && (!repeat->ends_at_length || at == length)) {
            result[0] = start;
            result[1] = at;
            return true;
        }
        if (repeat->starts_at_zero || at == length) return false;
        // A failed run is shorter than the required minimum, so no start inside it can work.
        start = at;
        rx_read(input, &start);
    }
}

enum { RX_MATCH_LIMIT = -2, RX_MATCH_OOM = -1, RX_MATCH_MISS = 0, RX_MATCH_FOUND = 1 };

// Alternatives have a nonnegative PC. Negative actions are undo slots or scope markers.
enum {
    RX_BT_ATOMIC_MARKER = INT_MIN,
    RX_BT_CALL_MARKER = INT_MIN + 1,
    RX_BT_RETURN_MARKER = INT_MIN + 2
};
typedef struct { size_t offset, call; int action; } rx_bt_event;
typedef struct {
    size_t parent, start, undo;
    int continuation;
    uint32_t group, depth;
} rx_call_frame;
enum { RX_RESTORE_SLOTS = RX_MAX_CODE + 2 * (RX_MAX_GROUPS + 1) };
typedef struct {
    size_t previous[RX_RESTORE_SLOTS];
    bool seen[RX_RESTORE_SLOTS];
    int touched[RX_RESTORE_SLOTS];
} rx_call_restore;
typedef struct {
    rx_bt_event *events;
    rx_call_frame *calls;
    rx_call_restore *restore;
    size_t capacity, remaining, call_count, call_capacity;
} rx_backtrack;

typedef struct {
    const rx_pattern *pattern;
    size_t start;
    bool skip_adjacent_empty;
    bool done;
    size_t frame_words;
    rx_backtrack backtrack;
    size_t storage[];
} rx_scan;

void *tn_regex_scan_open(const void *handle) {
    const rx_pattern *re = handle;
    const size_t entries = 2 * re->count;
    const size_t slots = 2 * (re->groups + 1);
    const size_t frame_bytes = entries *
        (rx_history_slots(slots) * sizeof(size_t) + sizeof(int) + sizeof(uint32_t));
    const size_t frame_words = re->repeat.predicate ? 0 : re->uses_backtracking ? re->count :
        (frame_bytes + sizeof(size_t) - 1) / sizeof(size_t);
    const size_t frames = 1 + (re->call_mask && re->looks ? RX_MAX_DEPTH : re->look_depth);
    rx_scan *scan = malloc(sizeof(*scan) + frames * frame_words * sizeof(size_t));
    if (!scan) return NULL;
    scan->frame_words = frame_words;
    scan->backtrack = (rx_backtrack){.remaining=RX_BT_WORK};
    if (re->uses_backtracking) memset(scan->storage, 0, frames * frame_words * sizeof(size_t));
    scan->pattern = re;
    scan->start = 0;
    scan->skip_adjacent_empty = false;
    scan->done = false;
    return scan;
}

void tn_regex_scan_close(void *handle) {
    rx_scan *scan = handle;
    free(scan->backtrack.events);
    free(scan->backtrack.calls);
    free(scan->backtrack.restore);
    free(scan);
}

static bool rx_run(const rx_step *context, size_t *storage, int entry, size_t start,
                   size_t end_at, bool anchored, size_t *result) {
    const rx_pattern *re = context->pattern;
    const uint8_t *input = context->input;
    const size_t length = context->length;
    const size_t stop = end_at == SIZE_MAX ? length : end_at;
    const rx_inst *first = &re->code[entry];
    // An ASCII literal always starts on a UTF-8 scalar boundary.
    if (!anchored && end_at == SIZE_MAX && first->op == RX_CHAR &&
        !(first->flags & RX_ICASE) && first->value < 0x80) {
        if (start == length) return false;
        const uint8_t *candidate = memchr(input + start, first->value, length - start);
        if (!candidate) return false;
        start = (size_t)(candidate - input);
    }
    const size_t slots = context->slots;
    const size_t entries = 2 * re->count;
    const size_t history = rx_history_slots(slots);
    const size_t offset_count = entries * history;
    int *pcs = (int *)(storage + offset_count);
    uint32_t *seen = (uint32_t *)(pcs + entries);
    rx_list lists[2] = {
        {.seen=seen, .generation=1, .pcs=pcs, .history_slots=history, .captures=storage},
        {.seen=seen + re->count, .pcs=pcs + re->count, .history_slots=history,
         .captures=storage + re->count * history},
    };
    rx_list *current = lists, *next = lists + 1;
    memset(seen, 0, entries * sizeof(*seen));

    size_t seed[2 * (RX_MAX_GROUPS + 1)];
    for (size_t i = 1; i < slots; ++i) seed[i] = SIZE_MAX;
    bool matched = false;
    size_t end = start;
    uint32_t ch = end < length ? rx_read(input, &end) : UINT32_MAX;
    // A multibyte scalar cannot end in an ASCII word byte.
    rx_step step = *context;
    step.at = start;
    step.word_before = start > 0 && rx_word(input[start - 1]);
    step.word_after = rx_word(ch);
    while (true) {
        if (!matched && (!anchored || step.at == start)) {
            seed[0] = step.at;
            rx_add(current, &step, entry, seed);
        }
        rx_step later = step;
        later.at = end;
        later.word_before = step.word_after;
        uint32_t after = end < length ? rx_read(input, &end) : UINT32_MAX;
        later.word_after = rx_word(after);
        next->count = 0;
        if (++next->generation == 0) {
            memset(next->seen, 0, re->count * sizeof(*seen));
            next->generation = 1;
        }
        for (size_t i = 0; i < current->count; ++i) {
            const rx_inst *inst = &re->code[current->pcs[i]];
            size_t *captures = current->captures + i * history;
            if (inst->op == RX_MATCH) {
                if (end_at != SIZE_MAX && step.at != end_at) continue;
                if (history == 1) result[0] = captures[0];
                else memcpy(result, captures, history * sizeof(*result));
                result[1] = step.at;
                matched = true;
                break;
            }
            if (step.at < stop && rx_consumes(re, inst, ch)) {
                const int target = inst->op == RX_NEWLINE && ch == '\r' ? inst->other : inst->next;
                rx_add(next, &later, target, captures);
            }
        }
        if (step.at == stop || ((anchored || matched) && next->count == 0)) break;
        rx_list *swap = current;
        current = next;
        next = swap;
        step = later;
        ch = after;
    }
    return matched;
}


static int rx_bt_push(rx_backtrack *work, size_t *top, rx_bt_event event) {
    if (*top == RX_BT_STACK) return RX_MATCH_LIMIT;
    if (*top == work->capacity) {
        const size_t capacity = work->capacity ? 2 * work->capacity : 64;
        rx_bt_event *events = realloc(work->events, capacity * sizeof(*events));
        if (!events) return RX_MATCH_OOM;
        work->events = events;
        work->capacity = capacity;
    }
    work->events[(*top)++] = event;
    return RX_MATCH_FOUND;
}

/* Nonnegative actions hold an alternate PC and subject offset. Negative
   actions undo a capture slot or the offset saved by a repetition guard. */
static int rx_bt_record(rx_backtrack *work, size_t *top, size_t base, int slot, size_t old) {
    if (*top == base) return RX_MATCH_FOUND;
    return rx_bt_push(work, top, (rx_bt_event){.offset=old, .action=-slot - 1});
}

static int rx_bt_commit(rx_backtrack *work, size_t base, size_t *top, size_t *atomic) {
    const size_t marker = *atomic;
    *atomic = work->events[marker].offset;
    if (marker == base) {
        *top = base;
        return RX_MATCH_FOUND;
    }

    // Choices made inside the group are gone. Undo records still belong to
    // any outer choice, so preserve their relative order when compacting.
    const size_t count = *top - marker - 1;
    if (count > work->remaining) return RX_MATCH_LIMIT;
    work->remaining -= count;
    size_t out = marker;
    for (size_t i = marker + 1; i < *top; ++i) {
        const rx_bt_event event = work->events[i];
        if (event.action < 0 && event.action > RX_BT_RETURN_MARKER) work->events[out++] = event;
    }
    *top = out;
    return RX_MATCH_FOUND;
}

static int rx_bt_call(rx_backtrack *work, size_t *top, size_t *active,
                      size_t at, int continuation, uint32_t group, bool forward_only) {
    uint32_t depth = 1;
    if (*active != SIZE_MAX) depth += work->calls[*active].depth;
    if (depth > RX_MAX_CALL_DEPTH || work->call_count == RX_BT_STACK) return RX_MATCH_LIMIT;
    for (size_t caller = *active; caller != SIZE_MAX; caller = work->calls[caller].parent) {
        if (!work->remaining) return RX_MATCH_LIMIT;
        --work->remaining;
        const rx_call_frame *frame = &work->calls[caller];
        if (frame->group == group && frame->start == at) return RX_MATCH_MISS;
        // Without lookaround, older active calls started at earlier offsets.
        if (forward_only && frame->start < at) break;
    }
    if (work->call_count == work->call_capacity) {
        const size_t capacity = work->call_capacity ? 2 * work->call_capacity : 32;
        rx_call_frame *frames = realloc(work->calls, capacity * sizeof(*frames));
        if (!frames) return RX_MATCH_OOM;
        work->calls = frames;
        work->call_capacity = capacity;
    }
    const size_t undo = *top;
    const int status = rx_bt_push(work, top, (rx_bt_event){.action=RX_BT_CALL_MARKER});
    if (status < 0) return status;
    work->calls[work->call_count] = (rx_call_frame){.parent=*active, .start=at, .undo=undo,
        .continuation=continuation, .group=group, .depth=depth};
    *active = work->call_count++;
    return RX_MATCH_FOUND;
}

static int rx_bt_return(const rx_step *ctx, rx_backtrack *work, size_t *top, size_t base,
                        size_t *active, int *pc, size_t *captures, size_t *marks) {
    const rx_call_frame frame = work->calls[*active];
    if (!work->restore) {
        work->restore = calloc(1, sizeof(*work->restore));
        if (!work->restore) return RX_MATCH_OOM;
    }
    rx_call_restore *restore = work->restore;
    size_t touched = 0;
    int status = RX_MATCH_FOUND;
    for (size_t i = *top; i > frame.undo + 1;) {
        if (!work->remaining) {
            status = RX_MATCH_LIMIT;
            break;
        }
        --work->remaining;
        const rx_bt_event event = work->events[--i];
        if (event.action == RX_BT_RETURN_MARKER) {
            // This descendant has restored its changes. Its choices remain in the log.
            i = event.offset;
            continue;
        }
        if (event.action >= 0 || event.action <= RX_BT_RETURN_MARKER) continue;
        const int slot = -event.action - 1;
        if (!restore->seen[slot]) {
            restore->seen[slot] = true;
            restore->touched[touched++] = slot;
        }
        restore->previous[slot] = event.offset;
    }
    // Keep undo records for the restoration itself. An outer failure can
    // resume a choice inside this call with its original local state.
    for (size_t i = 0; i < touched; ++i) {
        const int slot = restore->touched[i];
        restore->seen[slot] = false;
        size_t *value = (size_t)slot < ctx->slots ? captures + slot : marks + (slot - ctx->slots);
        if (status < 0 || *value == restore->previous[slot]) continue;
        status = rx_bt_record(work, top, base, slot, *value);
        *value = restore->previous[slot];
    }
    *active = frame.parent;
    *pc = frame.continuation;
    // Atomic commits compact the log, so only retain a jump when indices stay stable.
    if (status == RX_MATCH_FOUND && !ctx->pattern->has_atomic && frame.parent != SIZE_MAX)
        status = rx_bt_push(work, top, (rx_bt_event){.offset=frame.undo, .action=RX_BT_RETURN_MARKER});
    return status;
}

static int rx_reference_match(rx_backtrack *work, const rx_step *ctx, const rx_inst *inst,
                              const size_t *captures, size_t stop, size_t *at) {
    size_t start = captures[2 * inst->value];
    const size_t end = captures[2 * inst->value + 1];
    if (start == SIZE_MAX || end == SIZE_MAX || start > end) return RX_MATCH_MISS;
    if (start == end) return RX_MATCH_FOUND;
    if (!(inst->flags & RX_ICASE)) {
        const size_t length = end - start;
        if (length > stop - *at) return RX_MATCH_MISS;
        if (length > work->remaining) return RX_MATCH_LIMIT;
        work->remaining -= length;
        if (memcmp(ctx->input + start, ctx->input + *at, length) != 0) return RX_MATCH_MISS;
        *at += length;
        return RX_MATCH_FOUND;
    }

    size_t pos = *at;
    while (start < end) {
        if (pos == stop) return RX_MATCH_MISS;
        if (!work->remaining) return RX_MATCH_LIMIT;
        --work->remaining;
        const uint32_t expected = rx_read(ctx->input, &start);
        const uint32_t actual = rx_read(ctx->input, &pos);
        if (expected != actual &&
            !rx_folded_range((rx_range){expected, expected}, actual, rx_fold(actual))) return RX_MATCH_MISS;
    }
    *at = pos;
    return RX_MATCH_FOUND;
}

static bool rx_bt_anchor(const rx_step *ctx, const rx_inst *inst, size_t at) {
    // LF and ASCII word bytes never occur inside a multibyte scalar.
    switch (inst->op) {
        case RX_START:
        case RX_END:
            return rx_line_anchor(ctx, inst, at);
        case RX_SCAN_START:
            return at == ctx->search_start;
        case RX_FINAL_END:
            return rx_final_end(ctx, inst, at);
        default: {
            if (inst->flags & RX_UNICODE)
                return rx_unicode_boundary(ctx, at) == (inst->op == RX_BOUNDARY);
            const bool before = at != 0 && rx_word(ctx->input[at - 1]);
            const bool after = at < ctx->length && rx_word(ctx->input[at]);
            return (before != after) == (inst->op == RX_BOUNDARY);
        }
    }
}

static int rx_bt_try(const rx_step *ctx, rx_backtrack *work, size_t base,
                     size_t *marks, int pc, size_t at, size_t end_at, size_t *captures,
                     size_t active, size_t look_depth);

static int rx_bt_look(const rx_step *ctx, rx_backtrack *work, size_t base,
                      size_t *top, size_t *marks, const rx_inst *inst, size_t at, size_t *captures,
                      size_t active, size_t look_depth) {
    if (look_depth == RX_MAX_DEPTH) return RX_MATCH_LIMIT;
    const bool behind = (inst->flags & RX_LOOK_BEHIND) != 0;
    const bool negative = (inst->flags & RX_LOOK_NEGATIVE) != 0;
    size_t start = at;
    size_t width = 0;
    if (inst->min_width == inst->extra) {
        width = inst->min_width;
        if (width > work->remaining) return RX_MATCH_LIMIT;
        work->remaining -= width;
        if (!rx_look_start(ctx->input, at, inst->min_width, &start))
            return negative ? RX_MATCH_FOUND : RX_MATCH_MISS;
    } else {
        while (width < inst->extra && start != 0) {
            if (!work->remaining) return RX_MATCH_LIMIT;
            --work->remaining;
            ++width;
            rx_look_start(ctx->input, start, 1, &start);
        }
        if (width < inst->min_width) return negative ? RX_MATCH_FOUND : RX_MATCH_MISS;
    }

    size_t inner[2 * (RX_MAX_GROUPS + 1)];
    int status;
    while (true) {
        memcpy(inner, captures, ctx->slots * sizeof(*inner));
        const size_t call_count = work->call_count;
        status = rx_bt_try(ctx, work, *top, marks + ctx->pattern->count,
                           inst->other, start, behind ? at : SIZE_MAX, inner, active, look_depth + 1);
        work->call_count = call_count;
        if (status != RX_MATCH_MISS || width == inst->min_width) break;
        // Try the next shorter candidate at a scalar boundary.
        rx_read(ctx->input, &start);
        --width;
    }
    if (status < 0) return status;
    if (negative) return status == RX_MATCH_FOUND ? RX_MATCH_MISS : RX_MATCH_FOUND;
    if (status == RX_MATCH_MISS) return status;
    const size_t first = 2 * (inst->value & 255);
    const size_t end = 2 * (inst->value >> 8);
    for (size_t i = first; i < end; ++i) {
        if (captures[i] == inner[i]) continue;
        const int saved = rx_bt_record(work, top, base, (int)i, captures[i]);
        if (saved < 0) return saved;
        captures[i] = inner[i];
    }
    return RX_MATCH_FOUND;
}

static int rx_bt_try(const rx_step *ctx, rx_backtrack *work, size_t base,
                     size_t *marks, int pc, size_t at, size_t end_at, size_t *captures,
                     size_t active, size_t look_depth) {
    const size_t stop = end_at == SIZE_MAX ? ctx->length : end_at;
    size_t top = base;
    size_t atomic = SIZE_MAX;
    for (;;) {
        if (!work->remaining) return RX_MATCH_LIMIT;
        --work->remaining;
        const rx_inst *inst = &ctx->pattern->code[pc];
        int status = RX_MATCH_FOUND;
        pc = inst->next;
        switch (inst->op) {
            case RX_MATCH:
                if (end_at == SIZE_MAX || at == end_at) {
                    captures[1] = at;
                    return RX_MATCH_FOUND;
                }
                status = RX_MATCH_MISS;
                break;
            case RX_CALL:
                status = rx_bt_call(work, &top, &active, at, pc, inst->value, ctx->pattern->looks == 0);
                if (status == RX_MATCH_FOUND) pc = ctx->pattern->calls[inst->value];
                break;
            case RX_RETURN:
                status = rx_bt_return(ctx, work, &top, base, &active, &pc, captures, marks);
                break;
            case RX_CALL_IF:
                if (active == SIZE_MAX ||
                    (inst->value != RX_ANY_CALL && inst->value != work->calls[active].group)) pc = inst->other;
                break;
            case RX_SPLIT:
                status = rx_bt_push(work, &top, (rx_bt_event){.offset=at, .call=active, .action=inst->other});
                break;
            case RX_ATOMIC_ENTER: {
                const size_t marker = top;
                status = rx_bt_push(work, &top, (rx_bt_event){.offset=atomic, .action=RX_BT_ATOMIC_MARKER});
                atomic = marker;
                break;
            }
            case RX_ATOMIC_LEAVE:
                status = rx_bt_commit(work, base, &top, &atomic);
                break;
            case RX_SAVE:
                status = rx_bt_record(work, &top, base, (int)inst->value, captures[inst->value]);
                captures[inst->value] = at;
                break;
            case RX_MARK:
                status = rx_bt_record(work, &top, base, (int)(ctx->slots + inst->value), marks[inst->value]);
                marks[inst->value] = at;
                break;
            case RX_PROGRESS:
                if (marks[inst->value] == at) pc = inst->other;
                break;
            case RX_START: case RX_END: case RX_BOUNDARY: case RX_NOT_BOUNDARY:
            case RX_SCAN_START: case RX_FINAL_END:
                if (!rx_bt_anchor(ctx, inst, at)) status = RX_MATCH_MISS;
                break;
            case RX_GROUP_IF:
                // The end slot tracks participation even when a repeat has reopened the group.
                if (captures[2 * inst->value + 1] == SIZE_MAX) pc = inst->other;
                break;
            case RX_LOOK: {
                const rx_inst *following = &ctx->pattern->code[pc];
                if (inst->on_miss < 0 && inst->min_width != inst->extra && following->op == RX_CHAR) {
                    // The literal starts at the same offset regardless of the assertion's result.
                    size_t probe = at;
                    if (at == stop || !rx_consumes(ctx->pattern, following, rx_read(ctx->input, &probe))) {
                        status = RX_MATCH_MISS;
                        break;
                    }
                }
                status = rx_bt_look(ctx, work, base, &top, marks, inst, at, captures, active, look_depth);
                if (status == RX_MATCH_MISS && inst->on_miss >= 0) {
                    status = RX_MATCH_FOUND;
                    pc = inst->on_miss;
                }
                break;
            }
            case RX_GRAPHEME: {
                if (at == stop) { status = RX_MATCH_MISS; break; }
                const size_t boundary = tn_uxt_next_grapheme(ctx->input, ctx->length, at);
                const size_t length = boundary - at;
                if (length > work->remaining) return RX_MATCH_LIMIT;
                work->remaining -= length;
                if (boundary > stop) status = RX_MATCH_MISS;
                else at = boundary;
                break;
            }
            case RX_NEWLINE:
                if (at == stop) {
                    status = RX_MATCH_MISS;
                } else {
                    const uint32_t ch = rx_read(ctx->input, &at);
                    if (!rx_newline(ch)) status = RX_MATCH_MISS;
                    else if (ch == '\r') pc = inst->other;
                }
                break;
            case RX_CR_TAIL:
                if (rx_at_lf(ctx, at)) {
                    if (at == stop) status = RX_MATCH_MISS;
                    else ++at;
                }
                break;
            case RX_BACKREF:
                status = rx_reference_match(work, ctx, inst, captures, stop, &at);
                break;
            default:
                if (at == stop || !rx_consumes(ctx->pattern, inst, rx_read(ctx->input, &at)))
                    status = RX_MATCH_MISS;
                break;
        }
        if (status < 0) return status;
        if (status == RX_MATCH_FOUND) continue;
        while (top > base) {
            const rx_bt_event event = work->events[--top];
            if (event.action >= 0) {
                pc = event.action;
                at = event.offset;
                active = event.call;
                status = RX_MATCH_FOUND;
                break;
            }
            if (event.action == RX_BT_ATOMIC_MARKER) {
                atomic = event.offset;
                continue;
            }
            if (event.action == RX_BT_CALL_MARKER || event.action == RX_BT_RETURN_MARKER) continue;
            const size_t slot = (size_t)(-event.action - 1);
            if (slot < ctx->slots) captures[slot] = event.offset;
            else marks[slot - ctx->slots] = event.offset;
        }
        if (status == RX_MATCH_MISS) return status;
    }
}

static int rx_backtrack_search(rx_scan *scan, const rx_step *context, size_t *result) {
    const size_t length = context->length;
    for (size_t start = scan->start;;) {
        result[0] = start;
        for (size_t i = 1; i < context->slots; ++i) result[i] = SIZE_MAX;
        scan->backtrack.call_count = 0;
        const int status = rx_bt_try(context, &scan->backtrack, 0, scan->storage,
                                     context->pattern->entry, start, SIZE_MAX, result, SIZE_MAX, 0);
        if (status != RX_MATCH_MISS || start == length) return status;
        rx_read(context->input, &start);
    }
}

static int rx_search(rx_scan *scan, const uint8_t *input, size_t length, size_t *result) {
    const rx_pattern *re = scan->pattern;
    if (re->repeat.predicate) return rx_search_class_repeat(re, input, length, scan->start, result);
    const size_t slots = 2 * (re->groups + 1);
    size_t *look_storage = re->looks ? scan->storage + scan->frame_words : NULL;
    rx_step context = {.pattern=re, .input=input, .look_storage=look_storage,
                      .length=length, .slots=slots, .search_start=scan->start};
    const int status = re->uses_backtracking ? rx_backtrack_search(scan, &context, result) :
        rx_run(&context, scan->storage, re->entry, scan->start, SIZE_MAX, false, result);
    if (status == RX_MATCH_FOUND) {
        for (size_t i = 2; i < slots; i += 2) {
            if (result[i] == SIZE_MAX) { result[i] = 1; result[i + 1] = 0; }
        }
    }
    return status;
}

/* The subject is passed on each call. Only byte offsets survive a search. */
int tn_regex_scan_next(void *handle, const uint8_t *input, size_t length, size_t *result) {
    rx_scan *scan = handle;
    while (!scan->done) {
        const int status = rx_search(scan, input, length, result);
        if (status != RX_MATCH_FOUND) {
            scan->done = true;
            return status;
        }
        const size_t end = result[1];
        if (result[0] != end) {
            scan->start = end;
            scan->skip_adjacent_empty = true;
            return 1;
        }
        const bool skip = scan->skip_adjacent_empty && end == scan->start;
        scan->skip_adjacent_empty = false;
        scan->start = end;
        if (end == length) scan->done = true;
        else rx_read(input, &scan->start);
        if (!skip) return 1;
    }
    scan->done = true;
    return 0;
}

/* First-match compatibility. The cursor also serves all global operations. */
int tn_regex_find(const void *handle, const uint8_t *input, size_t length, size_t *result) {
    rx_scan *scan = tn_regex_scan_open(handle);
    if (!scan) return -1;
    int found = tn_regex_scan_next(scan, input, length, result);
    tn_regex_scan_close(scan);
    return found;
}
