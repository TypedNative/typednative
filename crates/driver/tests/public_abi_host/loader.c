/* Phase 53 I4b: the provider (`tn_dl_*`) seen from a C host. argv: library path,
   family, major, fingerprint (hex, 0 = skip), mode. Prints `open=<0|1> check=<code>`
   and, for mode `call`, the result of the library's `add(2, 3)`. */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

extern uint64_t tn_dl_open(uint64_t path, uint64_t len);
extern uint64_t tn_dl_symbol(uint64_t handle, uint64_t name, uint64_t len);
extern int64_t tn_dl_member(uint64_t handle, uint64_t name, uint64_t name_len, uint64_t req, uint64_t req_len);
extern int64_t tn_dl_check(uint64_t handle, uint64_t family, uint64_t family_len, uint64_t major,
                           uint64_t fingerprint);

int main(int argc, char** argv) {
    if (argc < 6) return 2;
    uint64_t h = tn_dl_open((uint64_t)(uintptr_t)argv[1], strlen(argv[1]));
    if (!h) {
        printf("open=0\n");
        return 0;
    }
    int64_t code = tn_dl_check(h, (uint64_t)(uintptr_t)argv[2], strlen(argv[2]),
                               (uint64_t)strtoull(argv[3], 0, 10), (uint64_t)strtoull(argv[4], 0, 16));
    printf("open=1 check=%lld\n", (long long)code);
    if (strcmp(argv[5], "call") == 0 && code == 0) {
        const char* name = "tn_public.demo.logic.1.add";
        uint64_t sym = tn_dl_symbol(h, (uint64_t)(uintptr_t)name, strlen(name));
        if (!sym) {
            printf("symbol=0\n");
            return 1;
        }
        int32_t (*add)(int32_t, int32_t) = (int32_t (*)(int32_t, int32_t))(uintptr_t)sym;
        printf("add=%d\n", (int)add(2, 3));
        const char* none = "tn_public.demo.logic.1.nope";
        printf("nope=%llu\n", (unsigned long long)tn_dl_symbol(h, (uint64_t)(uintptr_t)none, strlen(none)));
    }
    if (strcmp(argv[5], "member") == 0 && code == 0) {
        /* Phase 53 section 2.26: the lines a host requires of one member. Definitions are
           compared as whole lines of the library text; byte 1 stands for the member name. */
        struct { const char* name; const char* req; } cases[] = {
            { "add", "fn \1(read i32, read i32) -> i32\n" },
            { "add", "fn \1(read i32) -> i32\n" },
            { "nope", "fn \1(read i32, read i32) -> i32\n" },
            { "pair_sum", "record Pair { a: i32, b: i64 }\nfn \1(read Pair) -> i64\n" },
            { "pair_sum", "record Pair { a: i32, b: i32 }\nfn \1(read Pair) -> i64\n" },
            { "pair_sum", "fn \1(read Pair) -> i64\n" },
        };
        for (int i = 0; i < 6; i++) {
            int64_t r = tn_dl_member(h, (uint64_t)(uintptr_t)cases[i].name, strlen(cases[i].name),
                                     (uint64_t)(uintptr_t)cases[i].req, strlen(cases[i].req));
            printf("case%d=%s\n", i, r > 0 ? "address" : r == 0 ? "undeclared" : r == -1 ? "mismatch" : "nodescriptor");
        }
    }
    if (strcmp(argv[5], "churn") == 0 && code == 0) {
        /* The library allocates managed objects on this host thread, which this
           process never registered with the library's collector: the thunk does. */
        const char* name = "tn_public.demo.alloc.1.churn";
        uint64_t sym = tn_dl_symbol(h, (uint64_t)(uintptr_t)name, strlen(name));
        if (!sym) {
            printf("symbol=0\n");
            return 1;
        }
        int32_t (*churn)(int32_t) = (int32_t (*)(int32_t))(uintptr_t)sym;
        int n = argc > 6 ? atoi(argv[6]) : 200;
        printf("churn=%d\n", (int)churn(n));
        printf("again=%d\n", (int)churn(n / 2));
    }
    return 0;
}
