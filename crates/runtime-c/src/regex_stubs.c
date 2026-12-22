
/* LLVM may emit unused std.regex bodies. Strong definitions are supplied
   by the separately linked matcher when a reachable body needs it. */
static __attribute__((noreturn)) void tn_regex_unlinked(void) {
    fprintf(stderr, "typednative: regex runtime is not linked into this program\n");
    abort();
}

__attribute__((weak)) void *tn_regex_compile(const uint8_t *pattern, size_t length, int *error, size_t *at) {
    (void)pattern; (void)length; (void)error; (void)at; tn_regex_unlinked();
}

__attribute__((weak)) void tn_regex_free(void *handle) { (void)handle; tn_regex_unlinked(); }

__attribute__((weak)) size_t tn_regex_capture_count(const void *handle) {
    (void)handle; tn_regex_unlinked();
}

__attribute__((weak)) int tn_regex_find(const void *handle, const uint8_t *input, size_t length, size_t *result) {
    (void)handle; (void)input; (void)length; (void)result; tn_regex_unlinked();
}

__attribute__((weak)) void tn_regex_copy_names(const void *handle, uint8_t *out) {
    (void)handle; (void)out; tn_regex_unlinked();
}

__attribute__((weak)) size_t tn_regex_group_index(const void *handle, const uint8_t *name, size_t length) {
    (void)handle; (void)name; (void)length; tn_regex_unlinked();
}
__attribute__((weak)) void *tn_regex_scan_open(const void *handle) { (void)handle; tn_regex_unlinked(); }
__attribute__((weak)) void tn_regex_scan_close(void *handle) { (void)handle; tn_regex_unlinked(); }
__attribute__((weak)) int tn_regex_scan_next(void *handle, const uint8_t *input, size_t length, size_t *result) {
    (void)handle; (void)input; (void)length; (void)result; tn_regex_unlinked();
}
