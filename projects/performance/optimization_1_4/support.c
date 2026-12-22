/* Reuse the independently compiled settings/clock/opaque/audit support unchanged. */
#include "../native_data/support.c"
uint64_t audit_f64(double actual, double expected) {
    if (actual != expected) {
        fprintf(stderr, "native field mismatch: %.17g != %.17g\n", actual, expected);
        abort();
    }
    return (uint64_t)(actual * 64.0);
}
uint64_t audit_i32(int32_t actual, int32_t expected) {
    if (actual != expected) {
        fprintf(stderr, "native field mismatch: %d != %d\n", actual, expected);
        abort();
    }
    return (uint64_t)actual;
}
