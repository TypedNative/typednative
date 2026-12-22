/* Up to three Unicode scalars in low-to-high 21-bit fields. U+0000 maps
   to itself and is emitted once even when the packed value is zero. */
int64_t tn_uc_full_case(int64_t cp, int64_t mode) {
    uint32_t key = (uint32_t)cp * 4 + (uint32_t)mode;
    size_t lo = 0, hi = sizeof(tn_case_map) / sizeof(*tn_case_map);
    while (lo < hi) {
        size_t i = lo + (hi - lo) / 2;
        if (tn_case_map[i].key == key) return tn_case_map[i].mapping;
        if (tn_case_map[i].key < key) lo = i + 1;
        else hi = i;
    }
    return tn_uc_map(cp, mode);
}

/* Cased, Case_Ignorable and Diacritic. */
int64_t tn_uc_case_flags(int64_t cp) {
    size_t lo = 0, hi = sizeof(tn_case_props) / sizeof(*tn_case_props);
    while (lo < hi) {
        size_t i = lo + (hi - lo) / 2;
        if (cp < tn_case_props[i].lo) hi = i;
        else if (cp > tn_case_props[i].hi) lo = i + 1;
        else return tn_case_props[i].mask;
    }
    return 0;
}
