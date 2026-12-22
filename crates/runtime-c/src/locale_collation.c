/* ICU C collation ABI. Like net_idna.c, resolve ICU once, on first use.
   The module has process lifetime. Each call owns and closes its collator. */
#include <stdint.h>
#include <stdlib.h>
#include <stddef.h>
#include <string.h>
#if defined(_WIN32)
#include <windows.h>
#elif defined(__linux__) || defined(__APPLE__)
#include <dlfcn.h>
#include <pthread.h>
#include <stdio.h>
#endif

#if defined(_WIN32) || defined(__linux__) || defined(__APPLE__)
typedef struct UCollator uxt_collator;
typedef uxt_collator *(*uxt_open_fn)(const char *, int32_t *);
typedef void (*uxt_close_fn)(uxt_collator *);
typedef void (*uxt_attr_fn)(uxt_collator *, int32_t, int32_t, int32_t *);
typedef int32_t (*uxt_compare_fn)(const uxt_collator *, const char *, int32_t, const char *, int32_t, int32_t *);

typedef void * (*uxt_ubrk_open_fn)(int32_t, const char *, const uint16_t *, int32_t, int32_t *);
typedef void (*uxt_ubrk_close_fn)(void *);
typedef void (*uxt_ubrk_setUText_fn)(void *, void *, int32_t *);
typedef int32_t (*uxt_ubrk_first_fn)(void *);
typedef int32_t (*uxt_ubrk_next_fn)(void *);
typedef int32_t (*uxt_ubrk_getRuleStatus_fn)(void *);
typedef void * (*uxt_utext_openUTF8_fn)(void *, const char *, int64_t, int32_t *);
typedef void * (*uxt_utext_close_fn)(void *);

static struct {
    uxt_ubrk_open_fn ubrk_open;
    uxt_ubrk_close_fn ubrk_close;
    uxt_ubrk_setUText_fn ubrk_setUText;
    uxt_ubrk_first_fn ubrk_first;
    uxt_ubrk_next_fn ubrk_next;
    uxt_ubrk_getRuleStatus_fn ubrk_getRuleStatus;
    uxt_utext_openUTF8_fn utext_openUTF8;
    uxt_utext_close_fn utext_close;

    uxt_open_fn open;
    uxt_close_fn close;
    uxt_attr_fn set;
    uxt_compare_fn compare;
} uxt_icu;

#ifdef _WIN32
static BOOL CALLBACK uxt_load_icu(PINIT_ONCE once, PVOID param, PVOID *context) {
    (void)once; (void)param; (void)context;
    HMODULE lib = LoadLibraryExW(L"icu.dll", NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (lib) {
        uxt_icu.open = (uxt_open_fn)GetProcAddress(lib, "ucol_open");
        uxt_icu.close = (uxt_close_fn)GetProcAddress(lib, "ucol_close");
        uxt_icu.set = (uxt_attr_fn)GetProcAddress(lib, "ucol_setAttribute");
        uxt_icu.compare = (uxt_compare_fn)GetProcAddress(lib, "ucol_strcollUTF8");
        uxt_icu.ubrk_open = (uxt_ubrk_open_fn)GetProcAddress(lib, "ubrk_open");
        uxt_icu.ubrk_close = (uxt_ubrk_close_fn)GetProcAddress(lib, "ubrk_close");
        uxt_icu.ubrk_setUText = (uxt_ubrk_setUText_fn)GetProcAddress(lib, "ubrk_setUText");
        uxt_icu.ubrk_first = (uxt_ubrk_first_fn)GetProcAddress(lib, "ubrk_first");
        uxt_icu.ubrk_next = (uxt_ubrk_next_fn)GetProcAddress(lib, "ubrk_next");
        uxt_icu.ubrk_getRuleStatus = (uxt_ubrk_getRuleStatus_fn)GetProcAddress(lib, "ubrk_getRuleStatus");
        uxt_icu.utext_openUTF8 = (uxt_utext_openUTF8_fn)GetProcAddress(lib, "utext_openUTF8");
        uxt_icu.utext_close = (uxt_utext_close_fn)GetProcAddress(lib, "utext_close");
        if (!uxt_icu.open || !uxt_icu.close || !uxt_icu.set || !uxt_icu.compare) {
            uxt_icu.open = NULL;
            FreeLibrary(lib);
        }
    }
    return TRUE;
}
#else
static void *uxt_symbol(void *lib, const char *name, int version) {
    if (!version) return dlsym(lib, name);
    char full[48];
    snprintf(full, sizeof full, "%s_%d", name, version);
    return dlsym(lib, full);
}

static int uxt_bind_icu(void *lib, int version) {
    uxt_open_fn open = (uxt_open_fn)uxt_symbol(lib, "ucol_open", version);
    if (!open) return 0;
    uxt_icu.close = (uxt_close_fn)uxt_symbol(lib, "ucol_close", version);
    uxt_icu.set = (uxt_attr_fn)uxt_symbol(lib, "ucol_setAttribute", version);
    uxt_icu.compare = (uxt_compare_fn)uxt_symbol(lib, "ucol_strcollUTF8", version);
    if (!uxt_icu.close || !uxt_icu.set || !uxt_icu.compare) return 0;
    uxt_icu.ubrk_open = (uxt_ubrk_open_fn)uxt_symbol(lib, "ubrk_open", version);
    uxt_icu.ubrk_close = (uxt_ubrk_close_fn)uxt_symbol(lib, "ubrk_close", version);
    uxt_icu.ubrk_setUText = (uxt_ubrk_setUText_fn)uxt_symbol(lib, "ubrk_setUText", version);
    uxt_icu.ubrk_first = (uxt_ubrk_first_fn)uxt_symbol(lib, "ubrk_first", version);
    uxt_icu.ubrk_next = (uxt_ubrk_next_fn)uxt_symbol(lib, "ubrk_next", version);
    uxt_icu.ubrk_getRuleStatus = (uxt_ubrk_getRuleStatus_fn)uxt_symbol(lib, "ubrk_getRuleStatus", version);
    uxt_icu.utext_openUTF8 = (uxt_utext_openUTF8_fn)uxt_symbol(lib, "utext_openUTF8", version);
    uxt_icu.utext_close = (uxt_utext_close_fn)uxt_symbol(lib, "utext_close", version);
    uxt_icu.open = open;
    return 1;
}

static void uxt_load_icu(void) {
#ifdef __APPLE__
    void *lib = dlopen("/usr/lib/libicucore.A.dylib", RTLD_NOW | RTLD_LOCAL);
#else
    void *lib = dlopen("libicui18n.so", RTLD_NOW | RTLD_LOCAL);
    if (!lib) {
        char name[40];
        for (int v = 120; v >= 50 && !lib; --v) {
            snprintf(name, sizeof name, "libicui18n.so.%d", v);
            lib = dlopen(name, RTLD_NOW | RTLD_LOCAL);
        }
    }
#endif
    if (!lib || uxt_bind_icu(lib, 0)) return;
    for (int v = 120; v >= 50; --v) if (uxt_bind_icu(lib, v)) return;
    dlclose(lib);
}
#endif
#endif

#if defined(_WIN32) || defined(__linux__) || defined(__APPLE__)
static int uxt_available(void) {
#ifdef _WIN32
    static INIT_ONCE once = INIT_ONCE_STATIC_INIT;
    if (!InitOnceExecuteOnce(&once, uxt_load_icu, NULL, NULL)) return 0;
#else
    static pthread_once_t once = PTHREAD_ONCE_INIT;
    if (pthread_once(&once, uxt_load_icu) != 0) return 0;
#endif
    return uxt_icu.open != NULL;
}
#endif

/* tag points to a five-byte, trusted regional preset. Both inputs are
   validated UTF-8 with explicit lengths and remain borrowed for one call. */
int32_t tn_uxt_collate(const char *tag, const char *a, size_t n, const char *b, size_t m, int32_t strength) {
    if (n > INT32_MAX || m > INT32_MAX) return 3;
    if (!tag || (!a && n) || (!b && m) || strength < 0 || strength > 2) return 4;
#if defined(_WIN32) || defined(__linux__) || defined(__APPLE__)
    if (!uxt_available()) return 2;
    char id[6] = {0};
    memcpy(id, tag, 5);
    int32_t status = 0;
    uxt_collator *collator = uxt_icu.open(id, &status);
    if (!collator) return 4;
    /* Stable UColAttribute values from ICU ucol.h. Negative status is a warning. */
    enum { NORMALIZATION = 4, STRENGTH = 5, ON = 17 };
    uxt_icu.set(collator, NORMALIZATION, ON, &status);
    uxt_icu.set(collator, STRENGTH, strength, &status);
    int32_t order = uxt_icu.compare(collator, n ? a : "", (int32_t)n, m ? b : "", (int32_t)m, &status);
    uxt_icu.close(collator);
    return status > 0 ? 4 : order;
#else
    return 2;
#endif
}

/* UText reports UTF-8 byte indices. The TypedNative cursor keeps the source
   borrowed and traced until the iterator and its backing UText are closed. */
typedef struct {
    void *text, *iterator;
    int32_t length, start, kind;
} uxt_segments;

void tn_uxt_segments_close(uintptr_t handle) {
#if defined(_WIN32) || defined(__linux__) || defined(__APPLE__)
    uxt_segments *s = (uxt_segments *)handle;
    if (!s) return;
    if (s->iterator) uxt_icu.ubrk_close(s->iterator);
    if (s->text) uxt_icu.utext_close(s->text);
    free(s);
#else
    (void)handle;
#endif
}

int32_t tn_uxt_segments_open(const char *tag, const char *p, size_t n, int32_t kind, uintptr_t *out) {
    if (!out) return -4;
    *out = 0;
    if (n > INT32_MAX) return -3;
    if (!tag || (!p && n) || (kind != 1 && kind != 3)) return -4;
#if defined(_WIN32) || defined(__linux__) || defined(__APPLE__)
    if (!uxt_available() || !uxt_icu.ubrk_open || !uxt_icu.ubrk_close ||
        !uxt_icu.ubrk_setUText || !uxt_icu.ubrk_first || !uxt_icu.ubrk_next || !uxt_icu.ubrk_getRuleStatus ||
        !uxt_icu.utext_openUTF8 || !uxt_icu.utext_close) return -2;
    char id[6] = {0};
    memcpy(id, tag, 5);
    uxt_segments *s = calloc(1, sizeof *s);
    if (!s) return -4;
    s->length = (int32_t)n;
    s->kind = kind;
    int32_t status = 0;
    s->text = uxt_icu.utext_openUTF8(NULL, n ? p : "", (int64_t)n, &status);
    if (s->text && status <= 0) s->iterator = uxt_icu.ubrk_open(kind, id, NULL, 0, &status);
    if (s->iterator && status <= 0) uxt_icu.ubrk_setUText(s->iterator, s->text, &status);
    if (!s->iterator || status > 0) {
        tn_uxt_segments_close((uintptr_t)s);
        return -4;
    }
    *out = (uintptr_t)s;
    return 0;
#else
    return -2;
#endif
}

/* A positive end offset means one range, zero means exhausted. */
int32_t tn_uxt_segments_next(uintptr_t handle, int32_t *start) {
#if defined(_WIN32) || defined(__linux__) || defined(__APPLE__)
    uxt_segments *s = (uxt_segments *)handle;
    if (!s || !start) return -4;
    while (s->start < s->length) {
        int32_t end = uxt_icu.ubrk_next(s->iterator);
        if (end <= s->start || end > s->length) return -4;
        *start = s->start;
        s->start = end;
        /* UBRK_WORD_NONE covers punctuation, whitespace and other separators. */
        if (s->kind == 3 || uxt_icu.ubrk_getRuleStatus(s->iterator) >= 100) return end;
    }
    return 0;
#else
    (void)handle; (void)start;
    return -2;
#endif
}

// Used only by the collecting API. No offsets survive this pass.
int32_t tn_uxt_segments_count(uintptr_t handle) {
#if defined(_WIN32) || defined(__linux__) || defined(__APPLE__)
    uxt_segments *s = (uxt_segments *)handle;
    if (!s || s->start != 0) return -4;
    int32_t start, end, count = 0;
    while ((end = tn_uxt_segments_next(handle, &start)) > 0) ++count;
    if (end < 0 || uxt_icu.ubrk_first(s->iterator) != 0) return -4;
    s->start = 0;
    return count;
#else
    (void)handle;
    return -2;
#endif
}
