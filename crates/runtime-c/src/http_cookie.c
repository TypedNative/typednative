/* Bounded, host-only cookie store. A CookieJar owns one reference and clones
 * share updates. No allocation or lock survives a network await. */
#include <time.h>
#include <limits.h>

enum { HTTP_COOKIE_COUNT = 128, HTTP_COOKIE_BYTES = 4096 };

typedef struct {
    int64_t expires;
    size_t host, path, name, pair;
    bool secure;
    uint8_t bytes[];
} http_cookie;

typedef struct {
    unsigned refs, count;
    unsigned char lock;
    http_cookie *items[HTTP_COOKIE_COUNT];
} http_jar;

uintptr_t tn_http_jar_new(void) {
    http_jar *jar = calloc(1, sizeof *jar);
    if (jar) jar->refs = 1;
    return (uintptr_t)jar;
}

uintptr_t tn_http_jar_clone(uintptr_t id) {
    if (id) __atomic_add_fetch(&((http_jar *)id)->refs, 1, __ATOMIC_RELAXED);
    return id;
}

static void jar_remove(http_jar *jar, unsigned i) {
    free(jar->items[i]);
    --jar->count;
    memmove(jar->items + i, jar->items + i + 1, (jar->count - i) * sizeof *jar->items);
}

void tn_http_jar_drop(uintptr_t id) {
    http_jar *jar = (http_jar *)id;
    if (!jar || __atomic_sub_fetch(&jar->refs, 1, __ATOMIC_ACQ_REL)) return;
    while (jar->count) jar_remove(jar, jar->count - 1);
    free(jar);
}

static void jar_lock(http_jar *jar) {
    while (__atomic_test_and_set(&jar->lock, __ATOMIC_ACQUIRE)) {}
}

void tn_http_jar_clear(uintptr_t id) {
    http_jar *jar = (http_jar *)id;
    if (!jar) return;
    jar_lock(jar);
    while (jar->count) jar_remove(jar, jar->count - 1);
    __atomic_clear(&jar->lock, __ATOMIC_RELEASE);
}

static size_t cookie_path(const uint8_t *target, size_t n) {
    const uint8_t *query = memchr(target, '?', n);
    return query ? (size_t)(query - target) : n;
}

/* Parse IMF-fixdate in UTC without depending on the process locale. */
static int64_t cookie_date(const uint8_t *v, size_t n) {
    if (n != 29 || v[3] != ',' || v[16] != ' ' || v[19] != ':' ||
        v[22] != ':' || !http_equal(v + 26, 3, "gmt")) return -1;
    const int digits[] = {5,6,12,13,14,15,17,18,20,21,23,24};
    for (unsigned i = 0; i < sizeof digits / sizeof *digits; i++)
        if (!http_digit(v[digits[i]])) return -1;
#define COOKIE_TWO(i) ((v[i] - '0') * 10 + v[(i)+1] - '0')
    int day = COOKIE_TWO(5), year = COOKIE_TWO(12)*100 + COOKIE_TWO(14);
    int hour = COOKIE_TWO(17), minute = COOKIE_TWO(20), second = COOKIE_TWO(23);
#undef COOKIE_TWO
    static const char *months[] = {"jan","feb","mar","apr","may","jun","jul","aug","sep","oct","nov","dec"};
    int month = 0;
    while (month < 12 && !http_equal(v + 8, 3, months[month])) month++;
    if (month == 12 || !day || day > 31 || hour > 23 || minute > 59 || second > 59) return -1;
    if (year < 1970) return 0;
    static const int days[] = {0,31,59,90,120,151,181,212,243,273,304,334};
    int y = year - 1;
    int leap = year%4 == 0 && (year%100 || year%400 == 0);
    int64_t d = (year-1970)*365 + y/4 - y/100 + y/400 - 477 + days[month] + day - 1 + (month > 1 && leap);
    return d*86400 + hour*3600 + minute*60 + second;
}

void tn_http_jar_set(uintptr_t id, uintptr_t host_ptr, size_t h, uintptr_t target_ptr, size_t t,
                     int64_t https, uintptr_t value_ptr, size_t n) {
    http_jar *jar = (http_jar *)id;
    const uint8_t *host = (const uint8_t *)host_ptr, *path = (const uint8_t *)target_ptr;
    const uint8_t *v = (const uint8_t *)value_ptr;
    if (!jar || !n || n > HTTP_COOKIE_BYTES || !h || h > 255 || !t) return;
    size_t name = 0, pair, p = cookie_path(path, t);
    while (p > 1 && path[p-1] != '/') --p;
    if (p > 1) --p;
    while (name < n && http_token(v[name])) ++name;
    if (!name || name == n || v[name] != '=') return;
    for (pair = name+1; pair < n && v[pair] != ';'; ++pair)
        if (v[pair] < 33 || v[pair] > 126 || v[pair] == ',' || v[pair] == '\\') return;
    bool secure = false, root = false, domain = false;
    int64_t now = (int64_t)time(NULL), expires = INT64_MAX, age = -1;
    for (size_t i = pair; i < n;) {
        size_t a = ++i;
        while (i < n && v[i] != ';') ++i;
        size_t end = i;
        while (a < end && http_ows(v[a])) ++a;
        while (end > a && http_ows(v[end-1])) --end;
        size_t eq = a;
        while (eq < end && v[eq] != '=') ++eq;
        size_t b = eq + (eq < end);
        while (b < end && http_ows(v[b])) ++b;
        while (eq > a && http_ows(v[eq-1])) --eq;
        if (http_equal(v+a, eq-a, "secure")) secure = true;
        if (http_equal(v+a, eq-a, "domain")) {
            domain = true;
            if (b < end && v[b] == '.') ++b;
            if (end-b != h) return;
            for (size_t j=0; j<h; ++j) {
                unsigned c = v[b+j];
                if (c >= 'A' && c <= 'Z') c += 32;
                if (c != host[j]) return;
            }
        }
        if (http_equal(v+a, eq-a, "path") && b < end && v[b] == '/') {
            path = v+b;
            p = end-b;
            root = p == 1;
        }
        if (http_equal(v+a, eq-a, "expires")) {
            int64_t when = cookie_date(v+b,end-b);
            if (when >= 0) expires = when;
        }
        if (http_equal(v+a, eq-a, "max-age") && b < end) {
            bool negative = v[b] == '-';
            if (negative) ++b;
            if (b == end) continue;
            int64_t seconds = 0;
            while (b < end && http_digit(v[b])) {
                if (seconds < 1000000000000LL) seconds = seconds*10 + v[b]-'0';
                ++b;
            }
            if (b == end) age = negative ? 0 : seconds;
        }
    }
    if (!p || p > HTTP_COOKIE_BYTES || (secure && !https)) return;
    if (name >= 9 && http_equal(v,9,"__secure-") && !secure) return;
    if (name >= 7 && http_equal(v,7,"__host-") && (!secure || !root || domain)) return;
    if (age >= 0) expires = now + age;
    http_cookie *fresh = malloc(sizeof *fresh + h+p+pair);
    if (!fresh) return;
    *fresh = (http_cookie){expires,h,p,name,pair,secure};
    memcpy(fresh->bytes,host,h);
    memcpy(fresh->bytes+h,path,p);
    memcpy(fresh->bytes+h+p,v,pair);
    jar_lock(jar);
    for (unsigned i = 0; i < jar->count; ++i) {
        http_cookie *old = jar->items[i];
        if (old->host == h && old->path == p && old->name == name &&
            !memcmp(old->bytes,fresh->bytes,h+p+name)) {
            if (https || !old->secure) {
                if (expires <= now) jar_remove(jar,i);
                else { free(old); jar->items[i] = fresh; fresh = NULL; }
            }
            goto done;
        }
    }
    if (expires > now) {
        if (jar->count == HTTP_COOKIE_COUNT) jar_remove(jar,0);
        jar->items[jar->count++] = fresh;
        fresh = NULL;
    }
done:
    __atomic_clear(&jar->lock, __ATOMIC_RELEASE);
    free(fresh);
}

int64_t tn_http_jar_header(uintptr_t id, uintptr_t host_ptr, size_t h, uintptr_t target_ptr, size_t t,
                           int64_t https, uintptr_t output, size_t cap) {
    http_jar *jar = (http_jar *)id;
    if (!jar) return 0;
    const uint8_t *path = (const uint8_t *)target_ptr;
    t = cookie_path(path,t);
    uint8_t *out = (uint8_t *)output;
    http_cookie *matches[HTTP_COOKIE_COUNT];
    int64_t now = (int64_t)time(NULL);
    size_t used = 0, count = 0;
    jar_lock(jar);
    for (unsigned i=0; i<jar->count;) {
        http_cookie *c = jar->items[i];
        if (c->expires <= now) { jar_remove(jar,i); continue; }
        ++i;
        if ((c->secure && !https) || c->host != h || c->path > t ||
            memcmp(c->bytes,(const void *)host_ptr,h) || memcmp(c->bytes+h,path,c->path) ||
            (t > c->path && path[c->path-1] != '/' && path[c->path] != '/')) continue;
        size_t j = count++;
        while (j && matches[j-1]->path < c->path) { matches[j] = matches[j-1]; --j; }
        matches[j] = c;
    }
    for (size_t i=0; i<count; ++i) {
        http_cookie *c = matches[i];
        if (cap-used < c->pair + (i ? 2 : 0)) {
            __atomic_clear(&jar->lock, __ATOMIC_RELEASE);
            return HTTP_LIMIT;
        }
        if (i) { out[used++] = ';'; out[used++] = ' '; }
        memcpy(out+used,c->bytes+h+c->path,c->pair);
        used += c->pair;
    }
    __atomic_clear(&jar->lock, __ATOMIC_RELEASE);
    return (int64_t)used;
}

int64_t tn_http_boundary(uintptr_t dest) {
    uint8_t bytes[24], *out = (uint8_t *)dest;
    if (!ws_random(bytes, sizeof bytes)) return 0;
    static const char hex[] = "0123456789abcdef";
    for (size_t i=0; i<sizeof bytes; ++i) {
        out[i*2] = hex[bytes[i] >> 4];
        out[i*2+1] = hex[bytes[i] & 15];
    }
    return 1;
}

// Explicit HTTP freshness only. The caller accounts for request delay and
// resident time using its monotonic clock. Reject ambiguous dates and ages.
int64_t tn_http_fresh_seconds(uintptr_t data, size_t length, int64_t kind) {
    const uint8_t *v = (const uint8_t *)data;
    if (kind == 2) return (int64_t)time(NULL);
    if (!v || !length) return -1;
    if (kind == 0) {
        int64_t date = cookie_date(v, length);
        if (date < 0) return -1;
        int64_t now = (int64_t)time(NULL);
        return now > date ? now - date : 0;
    }
    if (kind == 1) return cookie_date(v, length);
    int64_t seconds = 0;
    for (size_t i = 0; i < length; ++i) {
        if (!http_digit(v[i]) || seconds > (2147483647 - (v[i] - '0')) / 10) return -1;
        seconds = seconds * 10 + v[i] - '0';
    }
    return seconds;
}
