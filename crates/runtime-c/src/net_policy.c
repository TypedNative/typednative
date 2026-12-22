/* Phase 51 section 2.30. Concatenated after net.c; handles are trusted opaque
   pointers, not caller-supplied integers. Build exclusively, then publish via
   clone/new(parent)/check. Published layers never accept additional rules. */
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <errno.h>

typedef struct tn_net_policy_rule {
    struct tn_net_policy_rule* next;
    uint8_t addr[16];
    int64_t op, family, scope, first, last;
} tn_net_policy_rule;

typedef struct tn_net_policy {
    atomic_size_t refs;
    atomic_int published;
    struct tn_net_policy* parent;
    tn_net_policy_rule* rules;
    int resolve;
} tn_net_policy;

static int tn_net_policy_zero(const uint8_t* a, size_t n) {
    for (size_t i = 0; i < n; ++i) if (a[i]) return 0;
    return 1;
}

/* Normalize only this private copy; the OS receives the original endpoint. */
static int tn_net_policy_address(const uint8_t* a, int64_t* family, int64_t scope, uint8_t out[16]) {
    if (!a || scope < 0 || scope > UINT32_MAX) return 0;
    if (*family == 4) {
        if (scope || !tn_net_policy_zero(a + 4, 12)) return 0;
    } else if (*family == 6) {
        int mapped = tn_net_policy_zero(a, 10) && a[10] == 255 && a[11] == 255;
        if (scope && (mapped || tn_net_policy_zero(a, 16))) return 0;
        if (mapped) {
            memset(out, 0, 16);
            memcpy(out, a + 12, 4);
            *family = 4;
            return 1;
        }
    } else return 0;
    memcpy(out, a, 16);
    return 1;
}

int64_t tn_net_policy_clone(int64_t h) {
    if (h < 0) return -NE_INVALID;
    if (!h) return 0;
    tn_net_policy* p = (tn_net_policy*)(intptr_t)h;
    size_t refs = atomic_load_explicit(&p->refs, memory_order_relaxed);
    do {
        if (refs == SIZE_MAX) return tn_net_fail(ENOMEM);
    } while (!atomic_compare_exchange_weak_explicit(&p->refs, &refs, refs + 1,
                 memory_order_relaxed, memory_order_relaxed));
    atomic_store_explicit(&p->published, 1, memory_order_relaxed);
    return h;
}

int64_t tn_net_policy_new(int64_t parent, int64_t resolve) {
    if (parent < 0 || (resolve != 0 && resolve != 1)) return -NE_INVALID;
    tn_net_policy* p = (tn_net_policy*)malloc(sizeof *p);
    if (!p) return tn_net_fail(ENOMEM);
    /* Allocate first: a failed construction neither retains nor publishes parent. */
    int64_t retained = tn_net_policy_clone(parent);
    if (retained < 0) { free(p); return retained; }
    atomic_init(&p->refs, 1);
    atomic_init(&p->published, 0);
    p->parent = (tn_net_policy*)(intptr_t)retained;
    p->rules = NULL;
    p->resolve = (int)resolve;
    return (int64_t)(intptr_t)p;
}

int64_t tn_net_policy_add(int64_t h, int64_t op, const uint8_t* a, int64_t family,
                        int64_t scope, int64_t first, int64_t last) {
    uint8_t addr[16];
    if (h <= 0 || op < 1 || op == 5 || op > 6 || first < 1 || last > 65535 || first > last ||
        !tn_net_policy_address(a, &family, scope, addr)) return -NE_INVALID;
    if ((op == 1 || op == 4) && tn_net_policy_zero(addr, 16)) return -NE_INVALID;
    if (op == 6 && (family == 4 ? (addr[0] & 0xf0) != 0xe0 : addr[0] != 0xff)) return -NE_INVALID;
    tn_net_policy* p = (tn_net_policy*)(intptr_t)h;
    if (atomic_load_explicit(&p->refs, memory_order_relaxed) != 1 ||
        atomic_load_explicit(&p->published, memory_order_relaxed)) return -NE_INVALID;
    tn_net_policy_rule* r = (tn_net_policy_rule*)malloc(sizeof *r);
    if (!r) return tn_net_fail(ENOMEM);
    memcpy(r->addr, addr, 16);
    r->op = op; r->family = family; r->scope = scope;
    r->first = first; r->last = last;
    r->next = p->rules;
    p->rules = r;
    return 0;
}

static int tn_net_policy_matches(const tn_net_policy* p, int64_t op, const uint8_t* a,
                                 int64_t family, int64_t port, int64_t scope) {
    for (const tn_net_policy_rule* r = p->rules; r; r = r->next) {
        if (r->op != op || r->family != family || port < r->first || port > r->last) continue;
        if ((op == 2 || op == 3) && r->scope == 0 && tn_net_policy_zero(r->addr, 16)) return 1;
        if (r->scope == scope && !memcmp(r->addr, a, 16)) return 1;
    }
    return 0;
}

int64_t tn_net_policy_check(int64_t h, int64_t op, const uint8_t* a, int64_t family,
                          int64_t port, int64_t scope, int64_t dual) {
    uint8_t addr[16];
    if (h < 0 || op < 1 || op > 6 || (dual != 0 && dual != 1)) return -NE_INVALID;
    if (op == 5) {
        if (a || family || port || scope || dual) return -NE_INVALID;
    } else {
        if (port < 0 || port > 65535 || !tn_net_policy_address(a, &family, scope, addr)) return -NE_INVALID;
        if ((op == 1 || op == 4) && tn_net_policy_zero(addr, 16)) return -NE_INVALID;
        if (op == 6 && (family == 4 ? (addr[0] & 0xf0) != 0xe0 : addr[0] != 0xff)) return -NE_INVALID;
    }
    for (tn_net_policy* p = (tn_net_policy*)(intptr_t)h; p; p = p->parent) {
        atomic_store_explicit(&p->published, 1, memory_order_relaxed);
        if (op == 5) {
            if (!p->resolve) return -NE_DENIED;
        } else {
            if (!port || !tn_net_policy_matches(p, op, addr, family, port, scope)) return -NE_DENIED;
            if ((op == 2 || op == 3) && dual && family == 6 && tn_net_policy_zero(addr, 16) &&
                !tn_net_policy_matches(p, op, addr, 4, port, 0)) return -NE_DENIED;
        }
    }
    return 0;
}

int64_t tn_net_policy_release(int64_t h) {
    if (h < 0) return -NE_INVALID;
    tn_net_policy* p = (tn_net_policy*)(intptr_t)h;
    while (p && atomic_fetch_sub_explicit(&p->refs, 1, memory_order_acq_rel) == 1) {
        tn_net_policy* parent = p->parent;
        tn_net_policy_rule* r = p->rules;
        while (r) { tn_net_policy_rule* next = r->next; free(r); r = next; }
        free(p);
        p = parent;
    }
    return 0;
}
