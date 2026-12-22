/* Phase 50 section 5.12. Private native-word state ABI, shared with alloc.scratch.
   These capabilities are thread-confined. Raw lifetime/provenance are trusted.
   Zero-sized allocations never reserve backing bytes or a live-block slot. */
static int tn_scratch_layout(uint64_t size, uint64_t align) {
    return size <= SIZE_MAX && align > 0 && align <= SIZE_MAX &&
           (align & (align - 1)) == 0;
}

static void* tn_scratch_fit(uintptr_t base, size_t capacity, size_t used,
                            size_t size, size_t align, size_t* end) {
    if (!base || used > capacity || base > UINTPTR_MAX - used) return 0;
    uintptr_t at = base + used;
    size_t padding = (size_t)(-at) & (align - 1);
    if (padding > capacity - used || size > capacity - used - padding) return 0;
    if (at > UINTPTR_MAX - padding || at + padding > UINTPTR_MAX - size) return 0;
    *end = used + padding + size;
    return (void*)(at + padding);
}

void* tn_fixed_allocate(uint64_t address, uint64_t size, uint64_t align) {
    uintptr_t* s = (uintptr_t*)(uintptr_t)address;
    if (!tn_scratch_layout(size, align)) return 0;
    if (!size) return (void*)(uintptr_t)align;
    size_t end;
    void* p = tn_scratch_fit(s[0], s[1], s[2], (size_t)size, (size_t)align, &end);
    if (!p || s[3] == UINTPTR_MAX) return 0;
    s[2] = end;
    s[3]++;
    return p;
}

void tn_fixed_deallocate(uint64_t address, void* ptr, uint64_t size, uint64_t align) {
    uintptr_t* s = (uintptr_t*)(uintptr_t)address;
    if (!size) return;
    uintptr_t p = (uintptr_t)ptr;
    if (!tn_scratch_layout(size, align) || !s[3] || p < s[0] ||
        p - s[0] > s[2] || size > s[2] - (p - s[0]) || p % align)
        tn_alloc_abort("invalid fixed-buffer deallocation");
    s[3]--;
}

int tn_fixed_reset(uint64_t address) {
    uintptr_t* s = (uintptr_t*)(uintptr_t)address;
    if (s[3]) return 0;
    s[2] = 0;
    return 1;
}

void tn_fixed_drop(uint64_t address) {
    uintptr_t* s = (uintptr_t*)(uintptr_t)address;
    if (s[3]) tn_alloc_abort("fixed-buffer allocator dropped with live allocations");
}

typedef struct tn_scratch_chunk {
    struct tn_scratch_chunk* next;
    size_t capacity;
    size_t used;
} tn_scratch_chunk;

#ifndef TN_SCRATCH_ALLOC
#define TN_SCRATCH_ALLOC tn_system_alloc
#endif

static void* tn_scratch_chunk_allocate(uintptr_t* s, tn_scratch_chunk* c,
                                        size_t size, size_t align) {
    size_t end;
    void* p = tn_scratch_fit((uintptr_t)(c + 1), c->capacity, c->used,
                             size, align, &end);
    if (!p) return 0;
    c->used = end;
    s[1] = (uintptr_t)c;
    s[3]++;
    return p;
}

void* tn_arena_allocate(uint64_t address, uint64_t size, uint64_t align) {
    uintptr_t* s = (uintptr_t*)(uintptr_t)address;
    if (!tn_scratch_layout(size, align)) return 0;
    if (!size) return (void*)(uintptr_t)align;
    if (s[3] == UINTPTR_MAX) return 0;
    tn_scratch_chunk* current = (tn_scratch_chunk*)s[1];
    if (current) {
        void* p = tn_scratch_chunk_allocate(s, current, (size_t)size, (size_t)align);
        if (p) return p;
    }
    /* A previous chunk may still fit a smaller request after current fills. */
    tn_scratch_chunk* c = (tn_scratch_chunk*)s[0];
    tn_scratch_chunk* last = 0;
    for (; c; last = c, c = c->next) {
        if (c == current) continue;
        void* p = tn_scratch_chunk_allocate(s, c, (size_t)size, (size_t)align);
        if (p) return p;
    }
    if (size > SIZE_MAX - (align - 1)) return 0;
    size_t capacity = (size_t)(size + align - 1);
    if (capacity < s[2]) capacity = s[2];
    if (capacity > SIZE_MAX - sizeof(tn_scratch_chunk) || capacity > UINTPTR_MAX - s[4]) return 0;
    c = (tn_scratch_chunk*)TN_SCRATCH_ALLOC(sizeof(tn_scratch_chunk) + capacity,
                                          _Alignof(tn_scratch_chunk));
    if (!c) return 0;
    c->next = 0;
    c->capacity = capacity;
    c->used = 0;
    if (last) last->next = c;
    else s[0] = (uintptr_t)c;
    s[1] = (uintptr_t)c;
    s[4] += capacity;
    size_t end;
    void* p = tn_scratch_fit((uintptr_t)(c + 1), capacity, 0,
                             (size_t)size, (size_t)align, &end);
    /* Capacity includes all required alignment padding; failure is impossible. */
    if (!p) tn_alloc_ice("arena chunk fit");
    c->used = end;
    s[3]++;
    return p;
}

void tn_arena_deallocate(uint64_t address, void* ptr, uint64_t size, uint64_t align) {
    uintptr_t* s = (uintptr_t*)(uintptr_t)address;
    if (!size) return;
    if (!tn_scratch_layout(size, align) || !s[3]) tn_alloc_abort("invalid arena deallocation");
    uintptr_t p = (uintptr_t)ptr;
    for (tn_scratch_chunk* c = (tn_scratch_chunk*)s[0]; c; c = c->next) {
        uintptr_t base = (uintptr_t)(c + 1);
        if (p >= base && p - base <= c->used && size <= c->used - (p - base) && !(p % align)) {
            s[3]--;
            return;
        }
    }
    tn_alloc_abort("arena deallocation from another capability");
}

int tn_arena_reset(uint64_t address, uint64_t retain_bytes) {
    uintptr_t* s = (uintptr_t*)(uintptr_t)address;
    if (s[3]) return 0;
    tn_scratch_chunk* c = (tn_scratch_chunk*)s[0];
    tn_scratch_chunk* head = 0;
    tn_scratch_chunk* tail = 0;
    size_t retained = 0;
    while (c) {
        tn_scratch_chunk* next = c->next;
        if (c->capacity <= retain_bytes - retained) {
            c->used = 0;
            c->next = 0;
            if (tail) tail->next = c;
            else head = c;
            tail = c;
            retained += c->capacity;
        } else tn_system_free(c, _Alignof(tn_scratch_chunk));
        c = next;
    }
    s[0] = (uintptr_t)head;
    s[1] = (uintptr_t)head;
    s[4] = retained;
    return 1;
}

uint64_t tn_arena_used(uint64_t address) {
    uintptr_t* s = (uintptr_t*)(uintptr_t)address;
    size_t used = 0;
    for (tn_scratch_chunk* c = (tn_scratch_chunk*)s[0]; c; c = c->next) used += c->used;
    return used;
}

void tn_arena_drop(uint64_t address) {
    if (!tn_arena_reset(address, 0)) tn_alloc_abort("arena allocator dropped with live allocations");
}
