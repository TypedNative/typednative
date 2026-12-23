#include <stddef.h>
#include <stdint.h>
struct Record { uint8_t tag; int32_t count; int64_t total; };
_Static_assert(sizeof(long) == 4 && sizeof(void *) == 8, "LLP64");
_Static_assert(sizeof(struct Record) == 16 && offsetof(struct Record, count) == 4 &&
               offsetof(struct Record, total) == 8, "record layout");
enum Kind { First = 1 };
#ifdef __MINGW32__
_Static_assert(__builtin_types_compatible_p(enum Kind, unsigned int), "GNU enum");
#else
_Static_assert(__builtin_types_compatible_p(enum Kind, int), "MSVC enum");
#endif

int visit(struct Record *r, int (*callback)(int)) {
    if (r->tag != 7 || r->count != 21 || r->total != 5000000000LL) return -1;
    int value = callback(r->count);
    r->count = value + 1;
    r->total += value;
    return value;
}
