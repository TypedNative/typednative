#ifndef TN_ASYNC_RUNTIME_H
#define TN_ASYNC_RUNTIME_H
#include <stdint.h>
#include <stddef.h>
typedef struct tn_async_spec {
    uintptr_t data_size, data_align, output_size, output_align;
    void* data_desc;
    void* output_desc;
    int64_t (*resume)(void*, void*);
    void (*destroy)(void*, void*, int64_t);
} tn_async_spec;
_Static_assert(sizeof(tn_async_spec) == 8 * sizeof(uintptr_t), "async FrameSpec ABI");
_Static_assert(offsetof(tn_async_spec, resume) == 6 * sizeof(uintptr_t), "async resume ABI");
_Static_assert(offsetof(tn_async_spec, destroy) == 7 * sizeof(uintptr_t), "async destroy ABI");
uintptr_t tn_async_new(const tn_async_spec* spec);
void* tn_async_data(uintptr_t task);
void* tn_async_output(uintptr_t task);
int64_t tn_async_step(uintptr_t task);
void tn_async_run(uintptr_t task);
void* tn_async_take(uintptr_t task);
void tn_async_release(uintptr_t task);
uintptr_t tn_async_yield_task(void);
uintptr_t tn_async_scope_enter(void);
void tn_async_scope_leave(uintptr_t scope);
void tn_async_spawn(uintptr_t task);
/* Embedded, owned roots: registration performs no allocation or safepoint. */
typedef struct tn_async_root {
    void* slot;
    size_t size;
    void* desc;
    struct tn_async_root* next;
} tn_async_root;
static void tn_async_root_add(tn_async_root* root);
static void tn_async_root_remove(tn_async_root* root);
#endif
