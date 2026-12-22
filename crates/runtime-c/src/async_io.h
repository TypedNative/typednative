#ifndef TN_ASYNC_IO_H
#define TN_ASYNC_IO_H
#include <stdint.h>
#include <stddef.h>
/* Internal network leaf result, never a public foreign Task ABI. */
typedef struct { int64_t value, code; } tn_async_io_result;
_Static_assert(sizeof(tn_async_io_result) == 16, "async IO result size");
_Static_assert(offsetof(tn_async_io_result, code) == 8, "async IO native error offset");
typedef int64_t (*tn_async_io_probe)(void*, tn_async_io_result*, uintptr_t*, int64_t*);
typedef void (*tn_async_io_destroy)(void*, int64_t);
typedef struct {
    int64_t deadline_ns, token;
    tn_async_io_probe probe;
    tn_async_io_destroy destroy;
} tn_async_io_spec;
uintptr_t tn_async_io_new(const tn_async_io_spec*, void* owned_state);
#define TN_ASYNC_IO_MAX_WATCHES 32
typedef struct {
    uintptr_t handles[TN_ASYNC_IO_MAX_WATCHES];
    size_t count;
    int64_t events, wake_ns;
    uint32_t write_mask; /* per-handle POLLOUT override for mixed groups */
#ifdef _WIN32
    /* Opt in only for fixed handles that stay signaled until leaf removal.
     * The probe must return ready on any signal, including errors. */
    int fixed_events;
#endif
} tn_async_io_watch_set;
typedef int64_t (*tn_async_io_group_probe)(void*, tn_async_io_result*, tn_async_io_watch_set*);
uintptr_t tn_async_io_new_group(const tn_async_io_spec*, void* owned_state, tn_async_io_group_probe);
/* Scheduler integration is executor-thread-only; native callbacks only signal. */
uintptr_t tn_async_current_task(void);
void tn_async_block_task(uintptr_t);
void tn_async_wake_task(uintptr_t);
int tn_async_io_pending(void);
void tn_async_io_harvest(int block);
#endif
