#include <stdint.h>

/* An external, non-LTO barrier common to the Rust and TypedNative comparisons.
   The address is valid for the duration of this call; nothing is retained. */
__attribute__((noinline)) void ecs_opaque(uintptr_t address) {
    __asm__ volatile("" : : "r"(address) : "memory");
}
