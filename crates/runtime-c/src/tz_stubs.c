/* Phase 58 section 2.6 item 5: every program that imports std.date gets the bodies of its zone
   functions, but the zone fragment is linked only when the program reaches one of them. These weak
   definitions satisfy the link otherwise; the fragment's strong definitions replace them. Reaching
   one means the reachability decision was wrong, so it ends the program instead of answering. */
__attribute__((weak, noreturn)) void tn_tz_unlinked(void) {
    fprintf(stderr, "typednative: zone data is not linked into this program\n");
    abort();
}
__attribute__((weak)) int64_t tn_tz_lookup(const uint8_t* n, int64_t l) { (void)n; (void)l; tn_tz_unlinked(); }
__attribute__((weak)) int64_t tn_tz_offset_at(int64_t i, int64_t t) { (void)i; (void)t; tn_tz_unlinked(); }
__attribute__((weak)) int64_t tn_tz_local_count(int64_t i, int64_t t) { (void)i; (void)t; tn_tz_unlinked(); }
__attribute__((weak)) int64_t tn_tz_local_offset(int64_t i, int64_t t, int64_t k) { (void)i; (void)t; (void)k; tn_tz_unlinked(); }
__attribute__((weak)) const uint8_t* tn_tz_name_ptr(int64_t i) { (void)i; tn_tz_unlinked(); }
__attribute__((weak)) int64_t tn_tz_name_len(int64_t i) { (void)i; tn_tz_unlinked(); }
__attribute__((weak)) const uint8_t* tn_tz_version_ptr(void) { tn_tz_unlinked(); }
__attribute__((weak)) int64_t tn_tz_version_len(void) { tn_tz_unlinked(); }
__attribute__((weak)) int64_t tn_tz_local_id(void) { tn_tz_unlinked(); }
__attribute__((weak)) int64_t tn_tz_fixed_id(int64_t m) { (void)m; tn_tz_unlinked(); }
