/* Phase 59 section 2.4 item 5: every program that imports std.text gets the bodies of its property
   functions, but the Unicode fragment is linked only when the program reaches one of them. These weak
   definitions satisfy the link otherwise; the fragment's strong definitions replace them. Reaching
   one means the reachability decision was wrong, so it ends the program instead of answering. */
__attribute__((weak, noreturn)) void tn_uc_unlinked(void) {
    fprintf(stderr, "typednative: Unicode data is not linked into this program\n");
    abort();
}
__attribute__((weak)) int64_t tn_uc_general_category(int64_t c) { (void)c; tn_uc_unlinked(); }
__attribute__((weak)) int64_t tn_uc_property(int64_t c, int64_t w) { (void)c; (void)w; tn_uc_unlinked(); }
__attribute__((weak)) int64_t tn_uc_digit_value(int64_t c) { (void)c; tn_uc_unlinked(); }
__attribute__((weak)) int64_t tn_uc_map(int64_t c, int64_t w) { (void)c; (void)w; tn_uc_unlinked(); }
__attribute__((weak)) const uint8_t* tn_uc_version_ptr(void) { tn_uc_unlinked(); }
__attribute__((weak)) int64_t tn_uc_version_len(void) { tn_uc_unlinked(); }

/* Normalization, segmentation and collation have a separate reachability check. */
__attribute__((weak)) void *tn_uxt_normalize(const uint8_t *p, size_t n, int f) {
    (void)p; (void)n; (void)f; tn_uc_unlinked();
}
__attribute__((weak)) const uint8_t *tn_uxt_normalized_bytes(const void *p) {
    (void)p; tn_uc_unlinked();
}
__attribute__((weak)) size_t tn_uxt_normalized_len(const void *p) { (void)p; tn_uc_unlinked(); }
__attribute__((weak)) void tn_uxt_normalized_free(void *p) { (void)p; tn_uc_unlinked(); }
__attribute__((weak)) size_t tn_uxt_next_grapheme(const uint8_t *p, size_t n, size_t at) {
    (void)p; (void)n; (void)at; tn_uc_unlinked();
}
__attribute__((weak)) size_t tn_uxt_next_word(const uint8_t *p, size_t n, size_t at, int32_t *lexical) {
    (void)p; (void)n; (void)at; (void)lexical; tn_uc_unlinked();
}
__attribute__((weak)) int32_t tn_uxt_collate(const char *tag, const char *a, size_t n,
                                              const char *b, size_t m, int32_t strength) {
    (void)tag; (void)a; (void)n; (void)b; (void)m; (void)strength; tn_uc_unlinked();
}
__attribute__((weak)) int64_t tn_uc_full_case(int64_t cp, int64_t mode) {
    (void)cp; (void)mode; tn_uc_unlinked();
}
__attribute__((weak)) int64_t tn_uc_case_flags(int64_t cp) {
    (void)cp; tn_uc_unlinked();
}
__attribute__((weak)) double tn_uc_similarity(const uint8_t *a, size_t n, const uint8_t *b, size_t m, int32_t mode) {
    (void)a; (void)n; (void)b; (void)m; (void)mode; tn_uc_unlinked();
}

__attribute__((weak)) int32_t tn_uxt_segments_open(const char *tag, const char *p, size_t n,
                                                  int32_t kind, uintptr_t *out) {
    (void)tag; (void)p; (void)n; (void)kind; (void)out; tn_uc_unlinked();
}
__attribute__((weak)) int32_t tn_uxt_segments_next(uintptr_t handle, int32_t *start) {
    (void)handle; (void)start; tn_uc_unlinked();
}
__attribute__((weak)) void tn_uxt_segments_close(uintptr_t handle) {
    (void)handle; tn_uc_unlinked();
}
__attribute__((weak)) int32_t tn_uxt_segments_count(uintptr_t handle) {
    (void)handle; tn_uc_unlinked();
}
