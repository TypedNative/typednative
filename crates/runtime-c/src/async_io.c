/* Native-only event leaves. All probes, list mutations and task wakes run on
   the executor thread; Windows callbacks merely signal its retained wake event. */
#include <errno.h>
#include <limits.h>
#ifdef _WIN32
#include <windows.h>
#elif defined(__linux__)
#include <poll.h>
#endif

typedef struct {
    tn_async_io_group_probe probe;
    tn_async_io_watch_set watches;
#ifdef _WIN32
    PTP_WAIT waits[TN_ASYNC_IO_MAX_WATCHES];
#endif
} tn_async_io_group;

typedef struct tn_async_io_leaf {
    tn_async_io_spec spec;
    void* state;
    tn_async_io_group* group;
    uintptr_t task, waitable;
    int64_t events;
    // Borrowed from the leaf state. A latched signal is probed in memory
    // while the executor has work. Only an OS wait needs a descriptor.
    int64_t latch;
    tn_async_io_result result;
    int listed, resolved;
    struct tn_async_io_leaf* next;
#ifdef _WIN32
    PTP_WAIT primary_wait, cancel_wait;
    HANDLE primary_handle, cancel_handle;
#endif
} tn_async_io_leaf;
static _Thread_local tn_async_io_leaf* tn_async_io_head;
#ifdef _WIN32
static _Thread_local HANDLE tn_async_io_signal;
static VOID CALLBACK tn_async_io_notify(PTP_CALLBACK_INSTANCE instance, PVOID context, PTP_WAIT wait, TP_WAIT_RESULT result) {
    (void)instance; (void)wait; (void)result;
    SetEvent((HANDLE)context);
}
static void tn_async_io_close_wait(PTP_WAIT* wait) {
    if (!*wait) return;
    SetThreadpoolWait(*wait, NULL, NULL);
    WaitForThreadpoolWaitCallbacks(*wait, TRUE);
    CloseThreadpoolWait(*wait); *wait = NULL;
}
#endif
#ifdef _WIN32
static void tn_async_io_disarm_group(tn_async_io_group* group) {
    if (!group) return;
    for (size_t i=0; i<group->watches.count; ++i) {
        if (!group->waits[i]) continue;
        SetThreadpoolWait(group->waits[i], NULL, NULL);
        WaitForThreadpoolWaitCallbacks(group->waits[i], TRUE);
    }
}
#endif
static size_t tn_async_io_watch_count(const tn_async_io_leaf* leaf) {
    return leaf->group ? leaf->group->watches.count : 1;
}
static uintptr_t tn_async_io_watch_at(const tn_async_io_leaf* leaf, size_t index) {
    return leaf->group ? leaf->group->watches.handles[index] : leaf->waitable;
}

static void tn_async_io_remove(tn_async_io_leaf* leaf) {
    if (!leaf->listed) return;
    tn_async_io_leaf** link = &tn_async_io_head;
    while (*link && *link != leaf) link = &(*link)->next;
    if (*link) *link = leaf->next;
    leaf->listed = 0; leaf->next = 0;
#ifdef _WIN32
    /* No dispatcher lock is held while callbacks drain. They touch no leaf data. */
    if (leaf->group)
        for (size_t i=0; i<TN_ASYNC_IO_MAX_WATCHES; ++i) tn_async_io_close_wait(&leaf->group->waits[i]);
    tn_async_io_close_wait(&leaf->primary_wait);
    tn_async_io_close_wait(&leaf->cancel_wait);
    leaf->primary_handle = leaf->cancel_handle = NULL;
    if (!tn_async_io_head && tn_async_io_signal) {
        CloseHandle(tn_async_io_signal); tn_async_io_signal = NULL;
    }
#endif
}
static void tn_async_io_resolve(tn_async_io_leaf* leaf, int64_t value, int64_t code) {
    leaf->result.value = value; leaf->result.code = code; leaf->resolved = 1;
    tn_async_io_remove(leaf);
    tn_async_wake_task(leaf->task);
}
static int tn_async_io_stopped(tn_async_io_leaf* leaf) {
    if (leaf->spec.token && tn_cancel_is_set(leaf->spec.token)) {
        tn_async_io_resolve(leaf, -10, 0); return 1;
    }
    if (leaf->spec.deadline_ns >= 0 && tn_clock_monotonic_ns() >= leaf->spec.deadline_ns) {
        tn_async_io_resolve(leaf, -9, 0); return 1;
    }
    return 0;
}
static int tn_async_io_probe_one(tn_async_io_leaf* leaf) {
    uintptr_t waitable = 0; int64_t events = 0;
    if (tn_async_io_stopped(leaf)) return 1;
    tn_async_io_result result = {0,0};
    int64_t ready;
    if (leaf->group) {
        tn_async_io_group* group = leaf->group;
#ifdef _WIN32
        /* A group probe can close a candidate socket. Drain its registrations first. */
        if (!group->watches.fixed_events) tn_async_io_disarm_group(group);
#endif
        group->watches.count = 0;
        group->watches.write_mask = 0;
        group->watches.wake_ns = -1;
        ready = group->probe(leaf->state, &result, &group->watches);
        events = group->watches.events;
        if (!ready && ((!group->watches.count && group->watches.wake_ns < 0) ||
                       group->watches.count > TN_ASYNC_IO_MAX_WATCHES)) {
            group->watches.count = 0;
            tn_async_io_resolve(leaf, -99, EINVAL); return 1;
        }
    } else {
        ready = leaf->spec.probe(leaf->state, &result, &waitable, &events);
    }
    if (ready) {
        tn_async_io_resolve(leaf, result.value, result.code); return 1;
    }
    leaf->waitable = waitable; leaf->events = events;
    if (!(events & 3) || (events & ~INT64_C(3))) {
        tn_async_io_resolve(leaf, -99, EINVAL); return 1;
    }
    return 0;
}
#ifdef _WIN32
static int tn_async_io_arm_one(tn_async_io_leaf* leaf) {
    HANDLE primary = (HANDLE)leaf->waitable;
    HANDLE cancellation = leaf->spec.token ? (HANDLE)(intptr_t)tn_cancel_wait_handle(leaf->spec.token) : NULL;
    if (!tn_async_io_signal) {
        tn_async_io_signal = CreateEventW(NULL, TRUE, FALSE, NULL);
        if (!tn_async_io_signal) { tn_async_io_resolve(leaf, -99, GetLastError()); return 0; }
    }
    if (leaf->group) {
        // These manual-reset events and the cancellation token stay armed
        // until resolution. Other groups may replace handles on every probe.
        if (leaf->group->watches.fixed_events && leaf->group->waits[0]) return 1;
        for (size_t i=0; i<tn_async_io_watch_count(leaf); ++i) {
            HANDLE handle = (HANDLE)tn_async_io_watch_at(leaf,i);
            if (!handle || handle == INVALID_HANDLE_VALUE) {
                tn_async_io_resolve(leaf, -99, ERROR_INVALID_HANDLE); return 0;
            }
            PTP_WAIT* wait = &leaf->group->waits[i];
            if (!*wait) *wait = CreateThreadpoolWait(tn_async_io_notify, tn_async_io_signal, NULL);
            if (!*wait) { tn_async_io_resolve(leaf, -99, GetLastError()); return 0; }
            SetThreadpoolWait(*wait, handle, NULL);
        }
    } else {
        if (!primary || primary == INVALID_HANDLE_VALUE) {
            tn_async_io_resolve(leaf, -99, ERROR_INVALID_HANDLE); return 0;
        }
        if (leaf->primary_handle != primary) {
            tn_async_io_close_wait(&leaf->primary_wait); leaf->primary_handle = primary;
        }
        if (!leaf->primary_wait) leaf->primary_wait = CreateThreadpoolWait(tn_async_io_notify, tn_async_io_signal, NULL);
        if (!leaf->primary_wait) { tn_async_io_resolve(leaf, -99, GetLastError()); return 0; }
        SetThreadpoolWait(leaf->primary_wait, primary, NULL);
    }
    if (leaf->cancel_handle != cancellation) {
        tn_async_io_close_wait(&leaf->cancel_wait); leaf->cancel_handle = cancellation;
    }
    if (cancellation) {
        if (!leaf->cancel_wait) leaf->cancel_wait = CreateThreadpoolWait(tn_async_io_notify, tn_async_io_signal, NULL);
        if (!leaf->cancel_wait) { tn_async_io_resolve(leaf, -99, GetLastError()); return 0; }
        SetThreadpoolWait(leaf->cancel_wait, cancellation, NULL);
    }
    return 1;
}
#endif
static void tn_async_io_add(tn_async_io_leaf* leaf) {
    if (!leaf->listed) { leaf->next = tn_async_io_head; tn_async_io_head = leaf; leaf->listed = 1; }
}
static int64_t tn_async_io_resume(void* data, void* output) {
    tn_async_io_leaf* leaf = data;
    if (!leaf->resolved) {
        if (!tn_async_io_probe_one(leaf)) {
            tn_async_io_add(leaf);
#ifdef _WIN32
            // A single operation can wait directly on its event. Register
            // callbacks only when harvesting a group or multiple leaves.
            if (!leaf->latch && !leaf->group && (!leaf->waitable || (HANDLE)leaf->waitable == INVALID_HANDLE_VALUE))
                tn_async_io_resolve(leaf, -99, ERROR_INVALID_HANDLE);
#elif !defined(__linux__)
            tn_async_io_resolve(leaf, -15, 0);
#endif
        }
        if (!leaf->resolved) { tn_async_block_task(leaf->task); return 0; }
    }
    *(tn_async_io_result*)output = leaf->result; return 1;
}
static void tn_async_io_destroy_leaf(void* data, void* output, int64_t mode) {
    tn_async_io_leaf* leaf = data; (void)output;
    tn_async_io_remove(leaf);
    leaf->spec.destroy(leaf->state, mode);
    if (leaf->group) tn_system_free(leaf->group,0);
}
static uintptr_t tn_async_io_make(const tn_async_io_spec* spec, void* owned_state, tn_async_io_group_probe probe) {
    if (!spec || (!spec->probe && !probe) || !spec->destroy) tn_async_fail("invalid IO callbacks");
    const tn_async_spec frame = {sizeof(tn_async_io_leaf), _Alignof(tn_async_io_leaf), sizeof(tn_async_io_result), _Alignof(tn_async_io_result), 0, 0, tn_async_io_resume, tn_async_io_destroy_leaf};
    uintptr_t task = tn_async_new(&frame);
    tn_async_io_leaf* leaf = tn_async_data(task); leaf->spec = *spec; leaf->state = owned_state; leaf->task = task;
    if (probe) {
        leaf->group = tn_system_alloc(sizeof *leaf->group,_Alignof(tn_async_io_group));
        if (!leaf->group) {
            leaf->resolved = 1; leaf->result.value = -99; leaf->result.code = ENOMEM;
        } else {
            memset(leaf->group,0,sizeof *leaf->group);
            leaf->group->probe = probe; leaf->group->watches.wake_ns = -1;
        }
    }
    return task;
}
uintptr_t tn_async_io_new(const tn_async_io_spec* spec, void* owned_state) {
    return tn_async_io_make(spec, owned_state, NULL);
}
uintptr_t tn_async_io_new_group(const tn_async_io_spec* spec, void* owned_state, tn_async_io_group_probe probe) {
    return tn_async_io_make(spec, owned_state, probe);
}
int tn_async_io_pending(void) { return tn_async_io_head != NULL; }
static int64_t tn_async_io_timeout(int block) {
    if (!block) return 0;
    int64_t timeout = -1, now = tn_clock_monotonic_ns();
    for (tn_async_io_leaf* leaf=tn_async_io_head;leaf;leaf=leaf->next) {
        int64_t deadline = leaf->spec.deadline_ns;
        if (leaf->group && leaf->group->watches.wake_ns >= 0 &&
            (deadline < 0 || leaf->group->watches.wake_ns < deadline)) deadline = leaf->group->watches.wake_ns;
        if (deadline >= 0) {
            int64_t left = deadline > now ? deadline-now : 0;
            int64_t ms = left/1000000 + (left%1000000 != 0);
            if (timeout < 0 || ms < timeout) timeout = ms;
        }
        if (leaf->spec.token && !tn_cancel_wait_handle(leaf->spec.token) && (timeout<0 || timeout>20)) timeout=20;
    }
    return timeout < 0 ? -1 : timeout > INT_MAX ? INT_MAX : timeout;
}
#ifdef _WIN32
typedef struct { HANDLE event; DWORD timeout, result, error; HANDLE cancel; } tn_async_io_wait_call;
static void tn_async_io_wait_call_run(void* raw) {
    tn_async_io_wait_call* call = raw;
    if (call->cancel && call->cancel != call->event) {
        HANDLE handles[2] = {call->event, call->cancel};
        call->result = WaitForMultipleObjects(2, handles, FALSE, call->timeout);
    } else {
        call->result = WaitForSingleObject(call->event, call->timeout);
    }
    call->error = call->result==WAIT_FAILED ? GetLastError() : 0;
}
#elif defined(__linux__)
typedef struct { struct pollfd* fds; nfds_t count; int timeout, result, error; } tn_async_io_wait_call;
static void tn_async_io_wait_call_run(void* raw) {
    tn_async_io_wait_call* call=raw;call->result=poll(call->fds,call->count,call->timeout);call->error=call->result<0?errno:0;
}
#endif
#if defined(_WIN32) || defined(__linux__)
static void tn_async_io_blocking_wait(tn_async_io_wait_call* call, int can_block) {
#ifndef TN_NO_GC
    if (can_block) { tn_gc_blocking_call(tn_async_io_wait_call_run, call); return; }
#else
    (void)can_block;
#endif
    tn_async_io_wait_call_run(call);
}
#endif
static void tn_async_io_fail_all(int64_t code) {
    while (tn_async_io_head) tn_async_io_resolve(tn_async_io_head,-99,code);
}
static void tn_async_io_scan(void) {
    tn_async_io_leaf* leaf=tn_async_io_head;
    while (leaf) { tn_async_io_leaf* next=leaf->next; (void)tn_async_io_probe_one(leaf); leaf=next; }
}
void tn_async_io_harvest(int block) {
    (void)block; /* Unsupported targets have no blocking wait backend. */
    if (!tn_async_io_head) return;
#ifdef _WIN32
    /* Reset before the probes: a later notification must remain observable. */
    if (tn_async_io_signal) ResetEvent(tn_async_io_signal);
#endif
    tn_async_io_scan();
    if (!tn_async_io_head) return;
#if defined(_WIN32) || defined(__linux__)
    // A nonblocking scan has already checked all the latches, deadlines
    // and cancellations. Preserve normal harvesting for mixed I/O.
    if ((!block || tn_async_head) && tn_async_io_head->latch) {
        tn_async_io_leaf* other = tn_async_io_head;
        while (other && other->latch) other = other->next;
        if (!other) return;
    }
    for (tn_async_io_leaf *leaf = tn_async_io_head, *next; leaf; leaf = next) {
        next = leaf->next;
        if (!leaf->latch) continue;
        // observe publishes the event and rechecks the flag, including
        // signals racing the transition from runnable to sleeping.
        leaf->waitable = (uintptr_t)tn_cancel_observe(leaf->latch);
        if (!leaf->waitable) tn_async_io_resolve(leaf, -99, ENOMEM);
    }
    if (!tn_async_io_head) return;
#endif
#ifdef _WIN32
    tn_async_io_leaf* leaf=tn_async_io_head;
    // A single non-group probe publishes a manual-reset event for this wait.
    // Observe it directly so progress never depends on a pool callback.
    HANDLE direct = NULL, cancel = NULL;
    if (!leaf->next && !leaf->group) {
        if (!leaf->waitable || (HANDLE)leaf->waitable == INVALID_HANDLE_VALUE) {
            tn_async_io_resolve(leaf, -99, ERROR_INVALID_HANDLE);
            return;
        }
        direct = (HANDLE)leaf->waitable;
        if (leaf->spec.token) cancel = (HANDLE)(intptr_t)tn_cancel_wait_handle(leaf->spec.token);
    } else {
        while (leaf) {
            tn_async_io_leaf* next=leaf->next;
            if (tn_async_io_arm_one(leaf) && !leaf->group) (void)tn_async_io_probe_one(leaf);
            leaf=next;
        }
    }
    if (!block || !tn_async_io_head || tn_async_head) return;
    int64_t ms=tn_async_io_timeout(1);
    tn_async_io_wait_call call={direct ? direct : tn_async_io_signal,ms<0?INFINITE:(DWORD)ms,0,0,cancel};
    tn_async_io_blocking_wait(&call,1);
    if (call.error) { tn_async_io_fail_all(call.error); return; }
#elif defined(__linux__)
    /* Descriptor errors belong to their operation, not the whole executor. */
    tn_async_io_leaf* candidate=tn_async_io_head;
    while (candidate) {
        tn_async_io_leaf* next=candidate->next;
        int64_t token=candidate->spec.token?tn_cancel_wait_handle(candidate->spec.token):0;
        int invalid = token < 0 || token > INT_MAX;
        for (size_t i=0; i<tn_async_io_watch_count(candidate); ++i)
            invalid |= tn_async_io_watch_at(candidate,i) > (uintptr_t)INT_MAX;
        if (invalid) tn_async_io_resolve(candidate,-99,EBADF);
        candidate=next;
    }
    if (!tn_async_io_head) return;
    size_t count=0;
    for (tn_async_io_leaf* leaf=tn_async_io_head;leaf;leaf=leaf->next) {
        size_t watches = tn_async_io_watch_count(leaf);
        if (count > SIZE_MAX/sizeof(struct pollfd)-watches-1) { tn_async_io_fail_all(ENOMEM); return; }
        count += watches + (leaf->spec.token && tn_cancel_wait_handle(leaf->spec.token));
    }
    struct pollfd* fds=tn_system_alloc((count ? count : 1)*sizeof(*fds),_Alignof(struct pollfd));
    if (!fds) { tn_async_io_fail_all(ENOMEM); return; }
    size_t index=0;
    for (tn_async_io_leaf* leaf=tn_async_io_head;leaf;leaf=leaf->next) {
        short events = (short)(((leaf->events&1)?POLLIN:0)|((leaf->events&2)?POLLOUT:0));
        for (size_t i=0; i<tn_async_io_watch_count(leaf); ++i) {
            short mask=leaf->group && (leaf->group->watches.write_mask & (UINT32_C(1)<<i)) ? POLLOUT : events;
            fds[index++] = (struct pollfd){(int)tn_async_io_watch_at(leaf,i),mask,0};
        }
        int64_t token=leaf->spec.token?tn_cancel_wait_handle(leaf->spec.token):0;
        if(token) fds[index++] = (struct pollfd){(int)token,POLLIN,0};
    }
    int64_t ms=tn_async_io_timeout(block && !tn_async_head);
    tn_async_io_wait_call call={fds,(nfds_t)count,(int)ms,0,0};
    tn_async_io_blocking_wait(&call,ms != 0);
    index=0; candidate=tn_async_io_head;
    while (candidate) {
        tn_async_io_leaf* next=candidate->next;
        int invalid=0;
        for (size_t i=0; i<tn_async_io_watch_count(candidate); ++i) invalid |= fds[index++].revents&POLLNVAL;
        if(candidate->spec.token && tn_cancel_wait_handle(candidate->spec.token)) invalid|=fds[index++].revents&POLLNVAL;
        if(invalid) tn_async_io_resolve(candidate,-99,EBADF);
        candidate=next;
    }
    tn_system_free(fds,0);
    if(call.error && call.error!=EINTR) { tn_async_io_fail_all(call.error); return; }
#else
    tn_async_io_fail_all(ENOSYS);return;
#endif
    tn_async_io_scan();
}
