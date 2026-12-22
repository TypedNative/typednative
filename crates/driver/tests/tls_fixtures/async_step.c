#include <stdint.h>
extern int64_t tn_async_step(uintptr_t task);
int64_t tn_tls_test_step(uintptr_t task) { return tn_async_step(task); }
