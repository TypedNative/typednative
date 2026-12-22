/* Bounded one-shot notifications for HTTP pool admission. A registration
 * occupies capacity until its owner leaves, including after a wakeup.
 * Callers register before rechecking availability to avoid missed wakeups. */
typedef struct tn_pool_wait_queue tn_pool_wait_queue;
typedef struct tn_pool_wait_ticket {
    tn_pool_wait_queue* queue;
    struct tn_pool_wait_ticket *next, *prev;
    int64_t signal;
} tn_pool_wait_ticket;

struct tn_pool_wait_queue {
    size_t limit, size, refs;
    int lock;
    tn_pool_wait_ticket *head, *tail;
};

uintptr_t tn_pool_wait_queue_new(size_t limit) {
    if (!limit) return 0;
    tn_pool_wait_queue* queue = calloc(1, sizeof *queue);
    if (!queue) return 0;
    queue->limit = limit;
    queue->refs = 1;
    return (uintptr_t)queue;
}

/* Each registered ticket also owns a queue reference. */
uintptr_t tn_pool_wait_queue_clone(uintptr_t handle) {
    tn_pool_wait_queue* queue = (tn_pool_wait_queue*)handle;
    if (queue) __atomic_add_fetch(&queue->refs, 1, __ATOMIC_RELAXED);
    return handle;
}

void tn_pool_wait_queue_free(uintptr_t handle) {
    tn_pool_wait_queue* queue = (tn_pool_wait_queue*)handle;
    if (queue && __atomic_sub_fetch(&queue->refs, 1, __ATOMIC_ACQ_REL) == 0)
        free(queue);
}

/* 1 = registered, 0 = full, -1 = resource failure. The first charge
 * reserves space before touching the allocator or opening OS handles. */
static int64_t tn_pool_wait_join_signal(uintptr_t handle, int64_t signal, int lazy, uintptr_t* out) {
    tn_pool_wait_queue* queue = (tn_pool_wait_queue*)handle;
    *out = 0;
    tn_mutex_lock(&queue->lock);
    if (queue->size == queue->limit) {
        tn_mutex_unlock(&queue->lock);
        return 0;
    }
    ++queue->size;
    tn_mutex_unlock(&queue->lock);

    tn_pool_wait_ticket* ticket = calloc(1, sizeof *ticket);
    if (ticket) {
        ticket->signal = signal ? tn_cancel_clone(signal) : tn_cancel_new(!lazy);
        if (ticket->signal && (lazy || tn_cancel_wait_handle(ticket->signal))) {
            ticket->queue = queue;
            tn_pool_wait_queue_clone(handle);
            tn_mutex_lock(&queue->lock);
            ticket->next = queue->head;
            if (queue->head) queue->head->prev = ticket;
            else queue->tail = ticket;
            queue->head = ticket;
            tn_mutex_unlock(&queue->lock);
            *out = (uintptr_t)ticket;
            return 1;
        }
        tn_cancel_release(ticket->signal);
        free(ticket);
    }
    tn_mutex_lock(&queue->lock);
    --queue->size;
    tn_mutex_unlock(&queue->lock);
    return -1;
}

int64_t tn_pool_wait_join(uintptr_t handle, uintptr_t* out) {
#ifdef TN_OS_FAULTS
    if (tn_fault_on("TN_OS_FAULT_WAIT_JOIN")) { *out = 0; return -1; }
#endif
    return tn_pool_wait_join_signal(handle, 0, 0, out);
}

int64_t tn_channel_watch_join(uintptr_t handle, uintptr_t* out) {
#ifdef TN_OS_FAULTS
    if (tn_fault_on("TN_OS_FAULT_WAIT_JOIN")) { *out = 0; return -1; }
#endif
    return tn_pool_wait_join_signal(handle, 0, 1, out);
}

/* The caller holds the first ticket while adding the same wake event to
 * the other queue. This can cover both the per-origin and shared budgets. */
int64_t tn_pool_wait_join_other(uintptr_t handle, uintptr_t first, uintptr_t* out) {
    const tn_pool_wait_ticket* ticket = (const tn_pool_wait_ticket*)first;
    return tn_pool_wait_join_signal(handle, ticket->signal, 0, out);
}

/* Channels have a separate queue per direction. Each transfer wakes
 * the oldest ticket without a latched signal. HTTP and log still broadcast. */
static void tn_channel_wake_one_locked(tn_pool_wait_queue* queue) {
    for (tn_pool_wait_ticket* ticket = queue->tail; ticket; ticket = ticket->prev) {
        if (tn_cancel_is_set(ticket->signal)) continue;
        tn_cancel_signal(ticket->signal);
        break;
    }
}

void tn_channel_wake_one(uintptr_t handle) {
    tn_pool_wait_queue* queue = (tn_pool_wait_queue*)handle;
    tn_mutex_lock(&queue->lock);
    tn_channel_wake_one_locked(queue);
    tn_mutex_unlock(&queue->lock);
}

static void tn_pool_wait_remove(uintptr_t handle, int handoff) {
    tn_pool_wait_ticket* ticket = (tn_pool_wait_ticket*)handle;
    tn_pool_wait_queue* queue = ticket->queue;
    tn_mutex_lock(&queue->lock);
    if (ticket->prev) ticket->prev->next = ticket->next;
    else queue->head = ticket->next;
    if (ticket->next) ticket->next->prev = ticket->prev;
    else queue->tail = ticket->prev;
    --queue->size;
    // Unlink and relay under the same lock as notification. A cancellation,
    // expired deadline or dropped task must not swallow a slot or value.
    if (handoff && tn_cancel_is_set(ticket->signal)) tn_channel_wake_one_locked(queue);
    tn_mutex_unlock(&queue->lock);
    tn_cancel_release(ticket->signal);
    free(ticket);
    tn_pool_wait_queue_free((uintptr_t)queue);
}

void tn_pool_wait_leave(uintptr_t handle) {
    tn_pool_wait_remove(handle, 0);
}

void tn_channel_watch_leave(uintptr_t handle, int64_t accepted) {
    tn_pool_wait_remove(handle, !accepted);
}

void tn_pool_wait_notify(uintptr_t handle) {
    tn_pool_wait_queue* queue = (tn_pool_wait_queue*)handle;
    if (!queue) return;
    tn_mutex_lock(&queue->lock);
    for (tn_pool_wait_ticket* ticket = queue->head; ticket; ticket = ticket->next)
        tn_cancel_signal(ticket->signal);
    tn_mutex_unlock(&queue->lock);
}

typedef struct {
    int64_t signal, cancellation;
} tn_pool_wait_leaf;

static int64_t tn_pool_wait_probe(void* raw, tn_async_io_result* result,
                                  uintptr_t* waitable, int64_t* events) {
#ifdef TN_OS_FAULTS
    if (tn_fault_on("TN_OS_FAULT_WAIT_PROVIDER")) {
        result->value = -99;
        result->code = EINVAL;
        return 1;
    }
#endif
    tn_pool_wait_leaf* leaf = raw;
    if (tn_cancel_is_set(leaf->signal)) {
        result->value = 1;
        return 1;
    }
    *waitable = (uintptr_t)tn_cancel_wait_handle(leaf->signal);
    *events = 1;
    return 0;
}

static void tn_pool_wait_destroy(void* raw, int64_t mode) {
    (void)mode;
    tn_pool_wait_leaf* leaf = raw;
    tn_cancel_release(leaf->signal);
    tn_cancel_release(leaf->cancellation);
    free(leaf);
}

uintptr_t tn_pool_wait_task(uintptr_t handle, int64_t deadline_ns, int64_t cancellation) {
    const tn_pool_wait_ticket* ticket = (const tn_pool_wait_ticket*)handle;
#ifdef TN_OS_FAULTS
    if (tn_fault_on("TN_OS_FAULT_WAIT_TASK")) return 0;
#endif
    tn_pool_wait_leaf* leaf = malloc(sizeof *leaf);
    if (!leaf) return 0;
    leaf->signal = tn_cancel_clone(ticket->signal);
    leaf->cancellation = tn_cancel_clone(cancellation);
    const tn_async_io_spec spec = {deadline_ns, leaf->cancellation, tn_pool_wait_probe, tn_pool_wait_destroy};
    uintptr_t task = tn_async_io_new(&spec, leaf);
    if (task && !tn_cancel_wait_handle(leaf->signal)) {
        tn_async_io_leaf* io = tn_async_data(task);
        io->latch = leaf->signal;
    }
    return task;
}

#if defined(_WIN32) || defined(__linux__) || defined(__APPLE__)
typedef struct {
    int64_t signal, cancellation, deadline_ns, result;
    uintptr_t socket;
    int interest;
} tn_pool_wait_blocking;

static void tn_pool_wait_block(void* raw) {
    tn_pool_wait_blocking* state = raw;
    const int64_t signal = tn_cancel_wait_handle(state->signal);
    const int64_t cancel = tn_cancel_wait_handle(state->cancellation);
    for (;;) {
        if (tn_cancel_is_set(state->cancellation)) { state->result = -10; return; }
        int64_t ms = -1;
        if (state->deadline_ns >= 0) {
            const int64_t now = tn_clock_monotonic_ns();
            if (now >= state->deadline_ns) { state->result = -9; return; }
            const int64_t remaining = state->deadline_ns - now;
            ms = remaining / 1000000 + (remaining % 1000000 != 0);
        }
        if (tn_cancel_is_set(state->signal)) { state->result = 1; return; }
        if (state->cancellation && !cancel && (ms < 0 || ms > 20)) ms = 20;
        if (ms > INT_MAX) ms = INT_MAX;
#ifdef _WIN32
        HANDLE handles[3] = {(HANDLE)(intptr_t)signal};
        DWORD count=1;
        if (cancel) handles[count++]=(HANDLE)(intptr_t)cancel;
        if (state->interest) handles[count++]=(HANDLE)state->socket;
        DWORD rc=WaitForMultipleObjects(count,handles,FALSE,ms<0?INFINITE:(DWORD)ms);
        if (rc==WAIT_FAILED) return;
        if (state->interest && rc==WAIT_OBJECT_0+count-1) { state->result=1; return; }
#else
        struct pollfd descriptors[3] = {{(int)signal,POLLIN,0}};
        int count=1;
        if (cancel) descriptors[count++]=(struct pollfd){(int)cancel,POLLIN,0};
        if (state->interest) descriptors[count++]=(struct pollfd){(int)state->socket,
            state->interest==2 ? POLLOUT : POLLIN,0};
        int result=poll(descriptors,count,(int)ms);
        if (result<0 && errno!=EINTR) return;
        if (result>0 && state->interest && descriptors[count-1].revents) { state->result=1; return; }
        if (result>0 && ((descriptors[0].revents | descriptors[1].revents)&(POLLNVAL|POLLERR|POLLHUP))) return;
#endif
    }
}
#endif

int64_t tn_pool_wait_sync(uintptr_t handle, int64_t deadline_ns, int64_t cancellation) {
#if defined(_WIN32) || defined(__linux__) || defined(__APPLE__)
    const tn_pool_wait_ticket* ticket = (const tn_pool_wait_ticket*)handle;
    tn_pool_wait_blocking state = {ticket->signal, cancellation, deadline_ns, -99, 0, 0};
    tn_gc_blocking_call(tn_pool_wait_block, &state);
    return state.result;
#else
    (void)handle; (void)deadline_ns; (void)cancellation;
    return -15;
#endif
}
