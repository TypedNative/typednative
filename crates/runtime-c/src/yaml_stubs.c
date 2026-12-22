/* LLVM may emit reader bodies even when the program only writes YAML.
   A reachable reader links the strong definitions in yaml_bridge.c. */
static __attribute__((noreturn)) void tn_yaml_unlinked(void) {
    fputs("typednative: YAML parser is not linked into this program\n", stderr);
    abort();
}

__attribute__((weak)) void *tn_yaml_open(const unsigned char *input, size_t len) {
    (void)input; (void)len; tn_yaml_unlinked();
}
__attribute__((weak)) void tn_yaml_close(void *p) { (void)p; tn_yaml_unlinked(); }
__attribute__((weak)) int tn_yaml_next(void *p) { (void)p; tn_yaml_unlinked(); }
__attribute__((weak)) size_t tn_yaml_line(const void *p) { (void)p; tn_yaml_unlinked(); }
__attribute__((weak)) size_t tn_yaml_column(const void *p) { (void)p; tn_yaml_unlinked(); }
__attribute__((weak)) const unsigned char *tn_yaml_scalar(const void *p) { (void)p; tn_yaml_unlinked(); }
__attribute__((weak)) size_t tn_yaml_scalar_length(const void *p) { (void)p; tn_yaml_unlinked(); }
__attribute__((weak)) int tn_yaml_plain(const void *p) { (void)p; tn_yaml_unlinked(); }
