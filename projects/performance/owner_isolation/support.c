#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#ifdef _WIN32
#include <windows.h>
#else
#include <time.h>
#endif
static uint64_t n, rounds, policy, verify, timing;
static volatile uint64_t clock_sink;
#ifdef _WIN32
static uint64_t frequency;
#endif
static uint64_t setting(const char *key, uint64_t fallback) {
    const char *s = getenv(key);
    if (!s) return fallback;
    char *end;
    unsigned long long v = strtoull(s, &end, 10);
    if (!*s || *end || *s == '-') abort();
    return (uint64_t)v;
}
void or_init(void) {
    n = setting("OR_N",17); rounds = setting("OR_ROUNDS",3);
    policy = setting("OR_CASE",0); verify = setting("OR_VERIFY",1);
    timing = setting("OR_TIMING",0);
    if (n > 4096 || !rounds || rounds > 2000000 || policy > 5) abort();
#ifdef _WIN32
    LARGE_INTEGER f;
    if (!QueryPerformanceFrequency(&f) || f.QuadPart <= 0) abort();
    frequency = (uint64_t)f.QuadPart;
#endif
}
uint64_t or_n(void) { return n; }
uint64_t or_rounds(void) { return rounds; }
uint64_t or_case(void) { return policy; }
uint64_t or_validate(void) { return verify; }
uint64_t or_now(void) {
    if (!timing) return 0;
#ifdef _WIN32
    LARGE_INTEGER v;
    if (!QueryPerformanceCounter(&v)) abort();
    return (uint64_t)v.QuadPart / frequency * 1000000000ULL
        + (uint64_t)v.QuadPart % frequency * 1000000000ULL / frequency;
#else
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC,&t)) abort();
    return (uint64_t)t.tv_sec * 1000000000ULL + t.tv_nsec;
#endif
}
/* Exact old clock work: environment parsing and a frequency query per call. */
static uint64_t old_now(void) {
    if (!setting("OR_TIMING",0)) return 0;
#ifdef _WIN32
    LARGE_INTEGER v,f;
    if (!QueryPerformanceCounter(&v) || !QueryPerformanceFrequency(&f)) abort();
    return (uint64_t)(v.QuadPart/f.QuadPart)*1000000000ULL
        +(uint64_t)(v.QuadPart%f.QuadPart)*1000000000ULL/f.QuadPart;
#else
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC,&t)) abort();
    return (uint64_t)t.tv_sec*1000000000ULL+t.tv_nsec;
#endif
}
uint64_t or_clock_control(uint64_t count, uint64_t old) {
    uint64_t start = or_now(), sum = 0;
    for (uint64_t i=0;i<count;i++) {
        for (unsigned j=0;j<4;j++) sum ^= old ? old_now() : or_now();
    }
    clock_sink = sum;
    return or_now()-start;
}
uint64_t or_empty(uint64_t frame) { return frame; }
uint64_t or_audit(uint64_t address,uint64_t count,uint64_t frame,uint64_t tag,uint64_t stamp) {
    uint64_t *p = (uint64_t *)(uintptr_t)address;
    if (verify && (tag!=frame*19+7 || stamp!=count*23+11)) exit(74);
    if (verify && count && setting("OR_MUTATE",0)) {
        uint64_t t=p[0];p[0]=p[1];p[1]=t;
    }
    uint64_t sum = tag+stamp;
    for (uint64_t i=0;i<count;i++) for (uint64_t j=0;j<4;j++) {
        if (verify && p[4*i+j]!=frame*17+i*13+j*101) {
            fputs("field mismatch\n",stderr);exit(73);
        }
        sum += p[4*i+j];
    }
    return sum;
}
void or_begin(void) {}
void or_end(void) {}
