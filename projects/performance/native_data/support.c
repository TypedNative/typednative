#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
/* Shared clock/settings/opaque barrier; compile as one independent object. */
#include "../support.c"
uint64_t native_audit(float actual, float expected) {
    if (actual != expected) {
        fprintf(stderr,"native field mismatch: %.9g != %.9g\n",actual,expected);
        abort();
    }
    return (uint64_t)(actual * 64.0f);
}
