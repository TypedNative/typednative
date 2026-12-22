#include <stdint.h>
extern int64_t tn_async_step(uintptr_t task);
static int entered;
void tn_tls_test_mark_shutdown(void) { entered=1; }
int64_t tn_tls_test_shutdown_entered(void) { return entered; }
int64_t tn_tls_test_step(uintptr_t task) {
 for(int i=0;i<1000;i++) { int64_t ready=tn_async_step(task);if(ready || entered)return ready; }
 return -1;
}
