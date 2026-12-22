/* The public ICU C ABI. The runtime does not require ICU headers or import libraries. */
#include <stdint.h>
#include <string.h>
#if defined(_WIN32)
#include <windows.h>
#elif defined(__linux__)
#include <dlfcn.h>
#include <pthread.h>
#include <stdio.h>
#endif

#if defined(_WIN32) || defined(__linux__)
typedef struct UIDNA tn_uidna;
typedef struct {
    int16_t size;
    int8_t transitional_difference, reserved_byte;
    uint32_t errors;
    int32_t reserved[2];
} tn_uidna_info;
typedef tn_uidna* (*tn_uidna_open)(uint32_t, int32_t*);
typedef int32_t (*tn_uidna_convert)(const tn_uidna*, const char*, int32_t, char*, int32_t, tn_uidna_info*, int32_t*);

enum {
    TN_IDNA_STD3 = 2, TN_IDNA_BIDI = 4, TN_IDNA_CONTEXTJ = 8,
    TN_IDNA_NONTRANSITIONAL = 16, TN_IDNA_CONTEXTO = 64, TN_ICU_OVERFLOW = 15
};
static struct { const tn_uidna* domain; tn_uidna_convert convert; } tn_idna;

static int tn_idna_initialize(tn_uidna_open open, tn_uidna_convert convert) {
    if (!open || !convert) return 0;
    int32_t status = 0;
    tn_uidna* domain = open(TN_IDNA_STD3 | TN_IDNA_BIDI | TN_IDNA_CONTEXTJ |
                           TN_IDNA_NONTRANSITIONAL | TN_IDNA_CONTEXTO, &status);
    if (!domain || status > 0) return 0;
    /* The ICU service is immutable and thread-safe. It and its module live for the process. */
    tn_idna.domain = domain;
    tn_idna.convert = convert;
    return 1;
}

#ifdef _WIN32
static BOOL CALLBACK tn_idna_start(PINIT_ONCE once, PVOID parameter, PVOID* context) {
    (void)once; (void)parameter; (void)context;
    HMODULE module = LoadLibraryExW(L"icu.dll", NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (module && !tn_idna_initialize((tn_uidna_open)GetProcAddress(module, "uidna_openUTS46"),
                                      (tn_uidna_convert)GetProcAddress(module, "uidna_nameToASCII_UTF8")))
        FreeLibrary(module);
    return TRUE;
}
#else
static int tn_idna_load_symbols(void* module, int major) {
    if (!major) return tn_idna_initialize((tn_uidna_open)dlsym(module, "uidna_openUTS46"),
                                          (tn_uidna_convert)dlsym(module, "uidna_nameToASCII_UTF8"));
    char open_name[48], convert_name[48];
    snprintf(open_name, sizeof open_name, "uidna_openUTS46_%d", major);
    snprintf(convert_name, sizeof convert_name, "uidna_nameToASCII_UTF8_%d", major);
    return tn_idna_initialize((tn_uidna_open)dlsym(module, open_name),
                              (tn_uidna_convert)dlsym(module, convert_name));
}
static void tn_idna_start(void) {
    char name[40];
    /* Runtime packages often provide only a versioned SONAME, without the development symlink. */
    for (int major = 120; major >= 50; --major) {
        snprintf(name, sizeof name, "libicuuc.so.%d", major);
        void* module = dlopen(name, RTLD_NOW | RTLD_LOCAL);
        if (!module) continue;
        if (tn_idna_load_symbols(module, major) || tn_idna_load_symbols(module, 0)) return;
        dlclose(module);
    }
    void* module = dlopen("libicuuc.so", RTLD_NOW | RTLD_LOCAL);
    if (!module) return;
    if (tn_idna_load_symbols(module, 0)) return;
    for (int major = 120; major >= 50; --major)
        if (tn_idna_load_symbols(module, major)) return;
    dlclose(module);
}
#endif
#endif

/* Returns an ASCII byte count, or typed std.net errors: InvalidInput / InvalidState / Unsupported. */
int64_t tn_net_idna_ascii(const char* name, int64_t length, char* result) {
    if (!name || !result || length < 1 || length > 4096 || memchr(name, 0, (size_t)length)) return -1;
#if defined(_WIN32) || defined(__linux__)
#ifdef _WIN32
    static INIT_ONCE once = INIT_ONCE_STATIC_INIT;
    if (!InitOnceExecuteOnce(&once, tn_idna_start, NULL, NULL)) return -15;
#else
    static pthread_once_t once = PTHREAD_ONCE_INIT;
    if (pthread_once(&once, tn_idna_start) != 0) return -15;
#endif
    if (!tn_idna.convert) return -15;
    tn_uidna_info info = {sizeof info, 0, 0, 0, {0, 0}};
    int32_t status = 0;
    int32_t count = tn_idna.convert(tn_idna.domain, name, (int32_t)length, result, 254, &info, &status);
    if (info.errors || status == TN_ICU_OVERFLOW) return -1;
    if (status > 0) return -2;
    if (count <= 0 || count > 254) return -1;
    int32_t size = count - (result[count - 1] == '.');
    if (!size || size > 253) return -1;
    return count;
#else
    return -15;
#endif
}
