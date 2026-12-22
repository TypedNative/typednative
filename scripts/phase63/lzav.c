/* Optional trusted raw blocks. Build only with the verified lzav.h.
 * The provider defaults to a maximum 1 MiB hash table. A tight output
 * budget may require one additional compress_bound-sized scratch buffer.
 * No dictionary or persistent state crosses the synchronous borrow. */
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#define LZAV_FMT_MIN 4
#include <lzav.h>

enum { TN_LZAV_MAX = 1048576 };

size_t tn_lzav_bound(size_t n) {
    if (!n || n > TN_LZAV_MAX) return 0;
    return (size_t)lzav_compress_bound((int)n);
}

/* Positive length on success, -1 for insufficient output, 0 for failure.
 * Empty blocks are handled by the TN caller without taking an address. */
int32_t tn_lzav_encode(uintptr_t src, size_t n, uintptr_t dst, size_t cap) {
    size_t bound = tn_lzav_bound(n);
    if (!bound || !src || !dst || src == dst || !cap || cap > bound) return 0;
    void *out = cap == bound ? (void *)dst : malloc(bound);
    if (!out) return 0;
    int size = lzav_compress_default((const void *)src, out, (int)n, (int)bound);
    if (size <= 0 || (size_t)size > bound) size = 0;
    else if ((size_t)size > cap) size = -1;
    if (cap != bound) {
        if (size > 0) memcpy((void *)dst, out, (size_t)size);
        free(out);
    }
    return size;
}

int32_t tn_lzav_decode(uintptr_t src, size_t n, uintptr_t dst, size_t expected) {
    if (!src || !n || !dst || src == dst || !expected ||
        expected > TN_LZAV_MAX || n > tn_lzav_bound(TN_LZAV_MAX)) return 0;
    return lzav_decompress((const void *)src, (void *)dst, (int)n, (int)expected)
           == (int)expected;
}
