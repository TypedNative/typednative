/* Standalone lifetime checks, including post-derive registration failure.
 * Observe the actual owner between OPENSSL_cleanse and OPENSSL_free. */
#include <stddef.h>
static void inline_check_wipe(const void *owner, size_t size);
#define TN_INLINE_OBSERVE
#include "inline_native.h"

static unsigned wipes;
static void inline_check_wipe(const void *owner, size_t size) {
    const volatile unsigned char *bytes = owner;
    CHECK(size == sizeof(inline_owner));
    for (size_t i = 0; i < size; ++i) CHECK(bytes[i] == 0);
    ++wipes;
}

static uintptr_t agree(inline_party a, inline_party b) {
    uintptr_t id = 0;
    CHECK(tn_inline_agree(a.key, b.pub, (uintptr_t)&id) == 0 && id);
    return id;
}

int main(void) {
    inline_party a = new_party(), b = new_party(), c = new_party();
    uintptr_t invalid = 42;
    CHECK(tn_inline_agree(0, b.pub, (uintptr_t)&invalid) == 1);
    CHECK(!invalid && wipes == 1 && !tn_inline_live() && !tn_inline_drops());

    uintptr_t original = agree(a, b);
    const unsigned char *address = lookup_owner(original)->secret;
    uintptr_t moved = original;
    original = 0;
    CHECK(!tn_inline_equal(original, moved));
    uintptr_t reverse = agree(b, a), other = agree(a, c);
    CHECK(tn_inline_equal(moved, reverse) && !tn_inline_equal(moved, other));
    CHECK(lookup_owner(moved)->secret == address);
    CHECK(tn_inline_live() == 3 && !tn_inline_drops());
    tn_inline_release(moved);
    CHECK(wipes == 2 && tn_inline_drops() == 1);
    uintptr_t replacement = agree(a, b);
    CHECK(replacement != moved && !tn_inline_equal(moved, replacement));
    tn_inline_release(moved);
    CHECK(tn_inline_equal(replacement, reverse) && wipes == 2);
    tn_inline_release(reverse);
    tn_inline_release(other);
    tn_inline_release(replacement);
    CHECK(!tn_inline_live() && tn_inline_drops() == 4 && wipes == 5);

    uintptr_t ids[INLINE_SLOTS];
    for (unsigned i = 0; i < INLINE_SLOTS; ++i) ids[i] = agree(a, b);
    /* This failure occurs after a real agreement wrote the payload. */
    invalid = 42;
    CHECK(tn_inline_agree(a.key, b.pub, (uintptr_t)&invalid) == 2);
    CHECK(!invalid && wipes == 6 && tn_inline_live() == INLINE_SLOTS);
    free_party(a);
    free_party(b);
    free_party(c);
    CHECK(atomic_load(&tn_crypto_live) == 0 && tn_inline_equal(ids[0], ids[1]));
    for (unsigned i = 0; i < INLINE_SLOTS; ++i) tn_inline_release(ids[i]);
    CHECK(!tn_inline_live() && tn_inline_drops() == INLINE_SLOTS + 4);
    CHECK(wipes == INLINE_SLOTS + 6);
    puts("ok");
    return 0;
}
