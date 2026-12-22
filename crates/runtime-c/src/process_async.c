/* Hosted process leaves. The only cross-thread payload is the launch
 * record. Pipe buffers stay with the caller and never cross a suspension. */
#ifdef TN_OS_FAULTS
static int64_t tn_pipeline_launches, tn_pipeline_launch_ns, tn_pipeline_launch_bytes;
#endif
typedef struct {
#ifdef TN_OS_FAULTS
    int64_t submitted;
#endif
    void *worker;
    int64_t delivered, done, result, code, in, out, err;
    size_t prog, args, env, cwd, flags;
    unsigned char bytes[];
} tn_spawn_job;

static void tn_spawn_execute(void *unused, uintptr_t raw) {
    (void)unused;
    tn_spawn_job *j = (tn_spawn_job *)raw;
    uintptr_t p = (uintptr_t)j->bytes, a = p+j->prog, e = a+j->args;
    j->result = tn_os_process_spawn(p,j->prog,a,j->args,e,j->env,e+j->env,j->cwd,
                                    j->flags,j->in,j->out,j->err);
    j->code = tn_os_last_code();
    tn_cancel_signal(j->done);
}

static int64_t tn_spawn_probe(void *raw, tn_async_io_result *out, uintptr_t *fd, int64_t *events) {
    tn_spawn_job *j = raw;
    if (tn_cancel_is_set(j->done)) {
#ifdef TN_OS_FAULTS
        __atomic_add_fetch(&tn_pipeline_launch_ns, tn_clock_monotonic_ns()-j->submitted, __ATOMIC_RELAXED);
        __atomic_add_fetch(&tn_pipeline_launches, 1, __ATOMIC_RELAXED);
#endif
        j->delivered = 1;
        out->value = j->result;
        out->code = j->code;
        return 1;
    }
    *fd = (uintptr_t)tn_cancel_wait_handle(j->done);
    *events = 1;
    return 0;
}

static void tn_spawn_destroy(void *raw, int64_t mode) {
    tn_spawn_job *j = raw;
    if (j->worker) tn_blocking_worker_join(j->worker);
    // Only a taken successful result transfers the child to the caller.
    if (j->result > 0 && (mode != 2 || !j->delivered)) tn_os_child_kill(j->result);
    tn_cancel_release(j->done);
    free(j);
}

uintptr_t tn_os_spawn_task(uintptr_t prog, size_t pn, uintptr_t args, size_t an,
        uintptr_t env, size_t en, uintptr_t cwd, size_t cn, size_t flags,
        int64_t in, int64_t out, int64_t err) {
    size_t n = sizeof(tn_spawn_job);
    if (__builtin_add_overflow(n,pn,&n) || __builtin_add_overflow(n,an,&n) ||
        __builtin_add_overflow(n,en,&n) || __builtin_add_overflow(n,cn,&n)) return 0;
    tn_spawn_job *j = calloc(1,n);
    if (!j) return 0;
    j->prog=pn; j->args=an; j->env=en; j->cwd=cn; j->flags=flags;
    j->in=in; j->out=out; j->err=err;
    if (pn) memcpy(j->bytes,(void *)prog,pn);
    if (an) memcpy(j->bytes+pn,(void *)args,an);
    if (en) memcpy(j->bytes+pn+an,(void *)env,en);
    if (cn) memcpy(j->bytes+pn+an+en,(void *)cwd,cn);
#ifdef TN_OS_FAULTS
    j->submitted=tn_clock_monotonic_ns();
    __atomic_add_fetch(&tn_pipeline_launch_bytes, n-sizeof(j->submitted), __ATOMIC_RELAXED);
#endif
    j->done=tn_cancel_new(1);
    if (!tn_cancel_wait_handle(j->done) ||
        !tn_blocking_worker_submit(&j->worker,tn_spawn_execute,NULL,(uintptr_t)j)) {
        tn_spawn_destroy(j,0);
        return 0;
    }
    tn_async_io_spec spec={-1,0,tn_spawn_probe,tn_spawn_destroy};
    return tn_async_io_new(&spec,j);
}

int64_t tn_os_spawn_error(int64_t result, int64_t code) {
    if (result == -99) return tn_os_err(TN_OSK_OTHER,(int32_t)code);
    return tn_os_err((int)-result,(int32_t)code);
}

enum { TN_PROC_TICK, TN_PROC_READ, TN_PROC_WRITE, TN_PROC_EXIT, TN_PROC_SIGNAL };
typedef struct {
    int64_t kind, handle, token, wake;
} tn_proc_watch;

static void tn_proc_watch_free(void *raw, int64_t mode) {
    (void)mode;
    tn_proc_watch *w=raw;
    tn_cancel_release(w->token);
    free(w);
}

#ifdef TN_OS_FAULTS
/* Test-only. Count completed idle waits, not scheduler probe calls. */
static int64_t tn_pipeline_wakes;
#ifdef __linux__
static int64_t tn_pidfd_opens;
#endif
int64_t tn_os_pipeline_sample(int32_t kind) {
#ifdef __linux__
    if (kind == 5) return __atomic_load_n(&tn_pidfd_opens, __ATOMIC_RELAXED);
#endif
    if (kind == 2) return __atomic_load_n(&tn_pipeline_launches, __ATOMIC_RELAXED);
    if (kind == 3) return __atomic_load_n(&tn_pipeline_launch_ns, __ATOMIC_RELAXED);
    if (kind == 4) return __atomic_load_n(&tn_pipeline_launch_bytes, __ATOMIC_RELAXED);
    if (!kind) return __atomic_load_n(&tn_pipeline_wakes, __ATOMIC_RELAXED);
#ifdef _WIN32
    FILETIME start, end, kernel, user;
    if (!GetProcessTimes(GetCurrentProcess(), &start, &end, &kernel, &user)) return -1;
    uint64_t sys = ((uint64_t)kernel.dwHighDateTime << 32) | kernel.dwLowDateTime;
    uint64_t app = ((uint64_t)user.dwHighDateTime << 32) | user.dwLowDateTime;
    return (int64_t)((sys + app) * 100);
#elif defined(__linux__)
    struct timespec t;
    if (clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &t)) return -1;
    return (int64_t)t.tv_sec * 1000000000 + t.tv_nsec;
#else
    return -1;
#endif
}
#endif

#ifdef __linux__
/* Only the owning executor requests a watch. Keep one close-on-exec fd
 * across suspensions. A failed open selects polling for this child only. */
static int tn_child_pidfd(tn_os_child *child) {
    if (child->pidfd != -1) return child->pidfd;
    int fd = -1;
#if defined(SYS_pidfd_open) && !defined(TN_DISABLE_PIDFD)
#ifdef TN_OS_FAULTS
    if (!tn_fault_on("TN_OS_FAULT_PIDFD"))
#endif
    {
        do { fd = (int)syscall(SYS_pidfd_open, child->pid, 0); } while (fd < 0 && errno == EINTR);
        if (fd >= 0 && fd < 3) fd = tn_os_high_fd(fd);
    }
#endif
    child->pidfd = fd < 0 ? -2 : fd;
#ifdef TN_OS_FAULTS
    if (fd >= 0) __atomic_add_fetch(&tn_pidfd_opens, 1, __ATOMIC_RELAXED);
#endif
    return child->pidfd;
}
#endif

static int64_t tn_proc_probe(void *raw, tn_async_io_result *out, tn_async_io_watch_set *set) {
    tn_proc_watch *w=raw;
    set->events=1;
    out->value=1;
    if (w->wake) {
        if (tn_clock_monotonic_ns() >= w->wake) {
            return 1;
        }
        set->wake_ns=w->wake;
        return 0;
    }
#if defined(_WIN32) || defined(__linux__)
    if (w->kind==TN_PROC_SIGNAL) {
        tn_sig_watcher *s=(tn_sig_watcher *)(intptr_t)w->handle;
#ifdef _WIN32
        set->handles[set->count++]=(uintptr_t)s->event;
#else
        // Drain stale wake bytes before checking pending, never afterwards.
        char buf[64];
        while (read(s->fds[0],buf,sizeof buf)>0) {}
        set->handles[set->count++]=(uintptr_t)s->fds[0];
#endif
        return __atomic_load_n(&s->pending,__ATOMIC_ACQUIRE)!=0;
    }
#ifdef _WIN32
    HANDLE process=((tn_os_child *)(intptr_t)w->handle)->process;
    set->handles[set->count++]=(uintptr_t)process;
    DWORD rc=WaitForSingleObject(process,0);
    if (rc==WAIT_FAILED) out->value=-99;
    return rc!=WAIT_TIMEOUT;
#else
    struct pollfd p={(int)w->handle,w->kind==TN_PROC_WRITE ? POLLOUT : POLLIN,0};
    set->handles[set->count++]=(uintptr_t)p.fd;
    if (w->kind==TN_PROC_WRITE) set->events=2;
    int n=poll(&p,1,0);
    if (n<0 && errno!=EINTR) { out->value=-99; return 1; }
    return n>0;
#endif
#else
    out->value=-99;
    return 1;
#endif
}

uintptr_t tn_os_ready_task(int64_t kind, int64_t handle, int64_t until, int64_t token) {
    tn_proc_watch *w=calloc(1,sizeof *w);
    if (!w) return 0;
    w->kind=kind;
    w->handle=handle;
    int tick=kind==TN_PROC_TICK;
    int64_t delay_ms=1;
#ifdef _WIN32
    tick |= kind==TN_PROC_READ || kind==TN_PROC_WRITE;
#elif defined(__linux__)
    if (kind == TN_PROC_EXIT) {
        tn_os_child *child = (tn_os_child *)(intptr_t)handle;
        w->handle = tn_child_pidfd(child);
        if (token && !tn_cancel_wait_handle(token) && tn_cancel_observe(token)) {
            tn_cancel_token *t = (tn_cancel_token *)(intptr_t)token;
            token = __atomic_load_n(&t->observer, __ATOMIC_SEQ_CST);
        }
        if (token && !tn_cancel_wait_handle(token)) {
            tick = 1; /* Cancellation without a waitable still needs a short tick. */
        } else if (w->handle < 0) {
            tick = 1;
            delay_ms = child->exit_delay_ms ? child->exit_delay_ms : 1;
            if (delay_ms < 16) child->exit_delay_ms = (unsigned)delay_ms * 2;
        }
    }
#else
    tick |= kind==TN_PROC_EXIT;
#endif
    w->token=tn_cancel_clone(token);
    if (tick) w->wake=tn_clock_monotonic_ns()+delay_ms*1000000;
    tn_async_io_spec spec={until,w->token,NULL,tn_proc_watch_free};
    return tn_async_io_new_group(&spec,w,tn_proc_probe);
}

#ifndef _WIN32
int64_t tn_os_pipeline_pipe(uint64_t dest, int64_t parent_writes) {
    (void)parent_writes;
    return tn_os_pipe_create(dest);
}
#endif

/* The capture guard owns all ends until the pending leaf is dropped.
 * No stream buffers or TypedNative pointers cross the suspension. */
typedef struct {
    tn_proc_watch base;
    int64_t ends[3];
    size_t count;
#ifdef _WIN32
    HANDLE processes[];
#elif defined(__linux__)
    int processes[];
#endif
} tn_pipeline_watch;

static int64_t tn_pipeline_probe(void *raw, tn_async_io_result *out, tn_async_io_watch_set *set) {
    tn_pipeline_watch *p = raw;
    int ready = p->base.wake >= 0 && tn_clock_monotonic_ns() >= p->base.wake;
    set->events = 1;
    set->wake_ns = p->base.wake;
    out->value = 1;
#ifdef _WIN32
    /* The guard only reaps children after the executor has disarmed the
     * leaf. A process stays signaled after exit, including before arming. */
    for (int i = 0; i < 3; ++i) {
        tn_pipe_owner *owner = tn_pipe_owned(p->ends[i]);
        if (!owner || !owner->pending) continue;
        HANDLE event = owner->io.hEvent;
        set->handles[set->count++] = (uintptr_t)event;
        if (HasOverlappedIoCompleted(&owner->io)) ready = 1;
    }
    for (size_t i = 0; i < p->count && set->count < TN_ASYNC_IO_MAX_WATCHES; ++i) {
        HANDLE process = p->processes[i];
        set->handles[set->count++] = (uintptr_t)process;
        DWORD status = WaitForSingleObject(process, 0);
        if (status == WAIT_FAILED) { out->value = -99; return 1; }
        if (status == WAIT_OBJECT_0) ready = 1;
    }
    set->fixed_events = set->count != 0;
#elif defined(__linux__)
    /* A child can exit while a descendant still holds a pipe open. */
    struct pollfd fds[TN_ASYNC_IO_MAX_WATCHES];
    for (int i = 0; i < 3; ++i) {
        if (p->ends[i] < 0) continue;
        int n = set->count++;
        fds[n] = (struct pollfd){ (int)p->ends[i], i ? POLLIN : POLLOUT, 0 };
        set->handles[n] = (uintptr_t)fds[n].fd;
        if (!i) set->write_mask |= UINT32_C(1) << n;
    }
    for (size_t i = 0; i < p->count; ++i) {
        size_t n = set->count++;
        fds[n] = (struct pollfd){ p->processes[i], POLLIN, 0 };
        set->handles[n] = (uintptr_t)fds[n].fd;
    }
    if (!ready && set->count) {
        int rc = poll(fds, set->count, 0);
        if (rc < 0 && errno != EINTR) { out->value = -99; return 1; }
        ready = rc > 0;
    }
#endif
#ifdef TN_OS_FAULTS
    if (ready) __atomic_add_fetch(&tn_pipeline_wakes, 1, __ATOMIC_RELAXED);
#endif
    return ready;
}

uintptr_t tn_os_pipeline_task(int64_t input, int64_t output, int64_t errors,
        int64_t delay_ms, int64_t until, int64_t token, uintptr_t children, size_t count) {
    size_t bytes = sizeof(tn_pipeline_watch);
#if defined(_WIN32) || defined(__linux__)
    size_t capacity = count < TN_ASYNC_IO_MAX_WATCHES ? count : TN_ASYNC_IO_MAX_WATCHES;
    bytes += capacity * sizeof(((tn_pipeline_watch *)0)->processes[0]);
#else
    (void)children;
    (void)count;
#endif
    tn_pipeline_watch *p = calloc(1, bytes);
    if (!p) return 0;
    p->ends[0] = input;
    p->ends[1] = output;
    p->ends[2] = errors;
    if (token && !tn_cancel_wait_handle(token)) {
        if (tn_cancel_observe(token)) {
            tn_cancel_token *t = (tn_cancel_token *)(intptr_t)token;
            token = __atomic_load_n(&t->observer, __ATOMIC_SEQ_CST);
        } else delay_ms = 1; /* Preserve polling if event allocation failed. */
    }
    p->base.token = tn_cancel_clone(token);
    p->base.wake = tn_clock_monotonic_ns() + delay_ms * 1000000;
#if defined(_WIN32) || defined(__linux__)
    if (children && count) {
        // Reserve room for I/O. If the group fills up, keep the adaptive
        // tick so unwatched stages can still be reaped promptly.
        size_t slots = TN_ASYNC_IO_MAX_WATCHES;
        int covered = !token || tn_cancel_wait_handle(token);
        for (int i = 0; i < 3; ++i) {
            if (p->ends[i] < 0) continue;
#ifdef _WIN32
            tn_pipe_owner *owner = tn_pipe_owned(p->ends[i]);
            if (!owner || !owner->pending) { covered = 0; continue; }
#endif
            --slots;
        }
        const int64_t *handles = (const int64_t *)children;
        for (size_t i = 0; i < count; ++i) {
            if (handles[i] < 0) continue; // already reaped
            if (p->count == slots) { covered = 0; break; }
            tn_os_child *child = (tn_os_child *)(intptr_t)handles[i];
#ifdef _WIN32
            p->processes[p->count++] = child->process;
#else
            int fd = tn_child_pidfd(child);
            if (fd < 0) {
                covered = 0;
#ifdef TN_OS_FAULTS
                // Report actual pipeline fallback, not just a failed child watch.
                static int reported;
                if (tn_fault_on("TN_OS_FAULT_PIDFD") &&
                    !__atomic_exchange_n(&reported, 1, __ATOMIC_RELAXED))
                    fputs("pipeline: adaptive wait without pidfd\n", stderr);
#endif
                continue;
            }
            p->processes[p->count++] = fd;
#endif
        }
        if (covered) {
            // The last child may have been reaped after both EOFs. With no
            // remaining source of progress, return to the pump immediately.
            p->base.wake = (p->count || slots < TN_ASYNC_IO_MAX_WATCHES) ? -1 : 0;
        }
    }
#endif
    tn_async_io_spec spec = {until, p->base.token, NULL, tn_proc_watch_free};
    return tn_async_io_new_group(&spec, p, tn_pipeline_probe);
}

int64_t tn_os_stream_pipe(int64_t child, int64_t which) {
#if defined(_WIN32) || defined(__linux__)
    if (child>0 && which>=0 && which<=2)
        return (int64_t)(intptr_t)((tn_os_child *)(intptr_t)child)->pipe[which];
#else
    (void)child; (void)which;
#endif
    return -1;
}
