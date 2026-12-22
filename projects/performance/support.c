#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#ifdef _WIN32
#include <windows.h>
#include <psapi.h>
#pragma comment(lib, "psapi.lib")
#else
#include <time.h>
#include <sys/resource.h>
#endif

static uint64_t setting(const char *key, uint64_t fallback) {
    const char *value = getenv(key);
    if (!value) return fallback;
    char *end;
    unsigned long long n = strtoull(value, &end, 10);
    if (!*value || *end || *value == '-') abort();
    return (uint64_t)n;
}
uint64_t perf_case(void) { return setting("PERF_CASE", 1); }
uint64_t perf_n(void) { return setting("PERF_N", 1000); }
uint64_t perf_rounds(void) { return setting("PERF_ROUNDS", 3); }
uint64_t perf_width(void) { return setting("PERF_WIDTH", 1); }
uint64_t perf_hint(void) { return setting("PERF_HINT", 0); }
uint64_t perf_now(void) {
#ifdef _WIN32
    LARGE_INTEGER value, frequency;
    if (!QueryPerformanceCounter(&value) || !QueryPerformanceFrequency(&frequency)) abort();
    return (uint64_t)(value.QuadPart / frequency.QuadPart) * 1000000000ULL
        + (uint64_t)(value.QuadPart % frequency.QuadPart) * 1000000000ULL / frequency.QuadPart;
#else
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts)) abort();
    return (uint64_t)ts.tv_sec * 1000000000ULL + (uint64_t)ts.tv_nsec;
#endif
}
/* Compiled separately, no LTO: compiler cannot inspect mutations or uses. */
void perf_opaque(void *address) {
#ifdef _MSC_VER
    (void)address;
    _ReadWriteBarrier();
#else
    __asm__ __volatile__("" : : "r"(address) : "memory");
#endif
}
void perf_fail(void) { fputs("invalid benchmark input\n", stderr); abort(); }
uint64_t perf_peak(void) {
#ifdef _WIN32
    PROCESS_MEMORY_COUNTERS info;
    if (!GetProcessMemoryInfo(GetCurrentProcess(), &info, sizeof(info))) abort();
    return (uint64_t)info.PeakWorkingSetSize;
#else
    struct rusage info;
    if (getrusage(RUSAGE_SELF, &info)) abort();
#ifdef __APPLE__
    return (uint64_t)info.ru_maxrss;
#else
    return (uint64_t)info.ru_maxrss * 1024;
#endif
#endif
}
