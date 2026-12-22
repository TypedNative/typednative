#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static size_t seen;
static size_t evaluations;
static void fail(void) { fputs("native field mismatch\n", stderr); exit(75); }
float nm_seed32(void) { return 1.25f; }
double nm_seed64(void) { return 1.25; }
void nm_audit32(size_t row, size_t col, float value, size_t changed) {
    float expected = (1.25f+(float)row)*0.5f+0.125f+(float)col+(float)changed;
    if (value != expected) fail();
    seen++;
}
void nm_audit64(size_t row, size_t col, double value, size_t changed) {
    double expected = (1.25+(double)row)*0.5+0.125+(double)col+(double)changed;
    if (value != expected) fail();
    seen++;
}
size_t nm_seen(void) { return seen; }
float nm_value32(size_t which) {
    static const uint32_t bits[] = {0x80000000U,0x7fc12345U,0x3fa00000U,0x7f800000U};
    float value; if (which >= 4) fail(); memcpy(&value, &bits[which], sizeof value); evaluations++; return value;
}
double nm_value64(size_t which) {
    static const uint64_t bits[] = {0x8000000000000000ULL,0x7ff8123456789abcULL,0x3ff4000000000000ULL,0x7ff0000000000000ULL};
    double value; if (which >= 4) fail(); memcpy(&value, &bits[which], sizeof value); evaluations++; return value;
}
void nm_bits32(size_t which,float value) {
    static const uint32_t expected[] = {0x80000000U,0x7fc12345U,0x3fa00000U,0x7f800000U};
    uint32_t actual; memcpy(&actual, &value, sizeof actual); if (which >= 4 || actual != expected[which]) fail(); seen++;
}
void nm_bits64(size_t which,double value) {
    static const uint64_t expected[] = {0x8000000000000000ULL,0x7ff8123456789abcULL,0x3ff4000000000000ULL,0x7ff0000000000000ULL};
    uint64_t actual; memcpy(&actual, &value, sizeof actual); if (which >= 4 || actual != expected[which]) fail(); seen++;
}
size_t nm_evaluations(void) { return evaluations; }
