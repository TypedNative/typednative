/* Phase 51 §2.28. Concatenated after net.c. The pool lock owns every queue/job
   transition. Callers own completed handles; abandoned active jobs belong solely
   to their workers. No worker retains a pointer into managed/caller output. */
#include <stdio.h>
#include <wchar.h>
#ifndef _WIN32
#include <pthread.h>
#include <netdb.h>
#include <time.h>
#endif

#ifdef _WIN32
typedef ADDRINFOW tn_dns_info;
typedef HANDLE tn_dns_thread;
typedef SRWLOCK tn_dns_mutex;
typedef CONDITION_VARIABLE tn_dns_cond;
#define TN_DNS_MUTEX_INIT SRWLOCK_INIT
#define TN_DNS_THREAD DWORD WINAPI
static void tn_dns_lock(tn_dns_mutex* m) { AcquireSRWLockExclusive(m); }
static void tn_dns_unlock(tn_dns_mutex* m) { ReleaseSRWLockExclusive(m); }
static void tn_dns_wake(tn_dns_cond* c) { WakeAllConditionVariable(c); }
static void tn_dns_idle(tn_dns_cond* c, tn_dns_mutex* m) { SleepConditionVariableSRW(c, m, INFINITE, 0); }
static void tn_dns_free_info(tn_dns_info* a) { if (a) FreeAddrInfoW(a); }
#else
typedef struct addrinfo tn_dns_info;
typedef pthread_t tn_dns_thread;
typedef pthread_mutex_t tn_dns_mutex;
typedef pthread_cond_t tn_dns_cond;
#define TN_DNS_MUTEX_INIT PTHREAD_MUTEX_INITIALIZER
#define TN_DNS_THREAD void*
static void tn_dns_lock(tn_dns_mutex* m) { pthread_mutex_lock(m); }
static void tn_dns_unlock(tn_dns_mutex* m) { pthread_mutex_unlock(m); }
static void tn_dns_wake(tn_dns_cond* c) { pthread_cond_broadcast(c); }
static void tn_dns_idle(tn_dns_cond* c, tn_dns_mutex* m) { pthread_cond_wait(c, m); }
static void tn_dns_free_info(tn_dns_info* a) { if (a) freeaddrinfo(a); }
#endif

/* Level-triggered notices. Capacity state changes only under the pool lock;
   completion changes once, under the same lock. Waiters never reset notices. */
typedef struct {
#ifdef _WIN32
    HANDLE event;
#else
    int pipe[2];
#endif
    int set;
} tn_dns_notice;
static int tn_dns_notice_init(tn_dns_notice* n) {
    n->set = 0;
#ifdef _WIN32
    n->event = CreateEventW(0, TRUE, FALSE, 0);
    if (!n->event) {
        int e = (int)GetLastError();
        return e == ERROR_NOT_ENOUGH_MEMORY || e == ERROR_OUTOFMEMORY ? ENOMEM : e;
    }
#else
    if (pipe2(n->pipe, O_NONBLOCK | O_CLOEXEC) != 0) return errno;
#endif
    return 0;
}
static void tn_dns_notice_close(tn_dns_notice* n) {
#ifdef _WIN32
    CloseHandle(n->event);
#else
    close(n->pipe[0]); close(n->pipe[1]);
#endif
}
static void tn_dns_notice_set(tn_dns_notice* n, int set) {
    if (n->set == set) return;
#ifdef _WIN32
    if (!(set ? SetEvent(n->event) : ResetEvent(n->event))) abort();
#else
    char byte = 1;
    ssize_t rc;
    do { rc = set ? write(n->pipe[1], &byte, 1) : read(n->pipe[0], &byte, 1); } while (rc < 0 && errno == EINTR);
    /* Owned valid descriptors, one byte iff set, and serialized state changes:
       a short/failed transfer means an internal lifetime invariant was violated. */
    if (rc != 1) abort();
#endif
    n->set = set;
}
static int tn_dns_wait_notice(tn_dns_notice* n, int64_t deadline, int64_t token, int* raw) {
    int64_t th = token ? tn_cancel_wait_handle(token) : 0;
    for (;;) {
        int stopped = tn_net_stopped(deadline, token);
        if (stopped) return stopped;
        int64_t ms = -1;
        if (deadline >= 0) {
            int64_t left = deadline - tn_clock_monotonic_ns();
            ms = left <= 0 ? 0 : left / 1000000 + (left % 1000000 != 0);
        }
        if (token && !th && (ms < 0 || ms > 20)) ms = 20;
        if (ms > INT_MAX) ms = INT_MAX;
#ifdef _WIN32
        HANDLE objects[2] = { n->event, (HANDLE)(intptr_t)th };
        DWORD rc = WaitForMultipleObjects(th ? 2 : 1, objects, FALSE, ms < 0 ? INFINITE : (DWORD)ms);
        if (rc == WAIT_OBJECT_0 || (th && rc == WAIT_OBJECT_0 + 1)) return 0;
        if (rc != WAIT_TIMEOUT) { *raw = (int)GetLastError(); return NE_OTHER; }
#else
        struct pollfd fds[2] = {{n->pipe[0], POLLIN, 0}, {(int)th, POLLIN, 0}};
        int rc = poll(fds, th ? 2 : 1, (int)ms);
        if (rc > 0) {
            if ((fds[0].revents | fds[1].revents) & (POLLNVAL | POLLERR | POLLHUP)) { *raw = EIO; return NE_OTHER; }
            return 0;
        }
        if (rc < 0 && errno != EINTR) { *raw = errno; return NE_OTHER; }
#endif
        /* A sliced timeout/EINTR never restarts the caller's absolute budget. */
    }
}

enum { TN_DNS_QUEUED, TN_DNS_ACTIVE, TN_DNS_DONE };
typedef struct { uint8_t bytes[24]; int family; } tn_dns_endpoint;
typedef struct {
    char domains[6][254];
    char server[80];
    int count, ndots, tcp;
} tn_dns_options;
typedef struct tn_dns_job {
    char name[1025];
    tn_dns_options options;
    int state, abandoned, raw, cares, cancel_open;
    int64_t result, deadline, token, port, count;
    tn_dns_info* addresses;
    tn_dns_notice done, cancel;
    tn_dns_endpoint* endpoints;
} tn_dns_job;
typedef struct {
    tn_dns_mutex lock;
    tn_dns_cond changed;
    tn_dns_notice capacity;
    tn_dns_thread workers[4];
    tn_dns_job* queue[16];
    int queued, stopping;
} tn_dns_pool;
static tn_dns_mutex tn_dns_init_lock = TN_DNS_MUTEX_INIT;
static tn_dns_pool* tn_dns_global;

#ifdef TN_DNS_CARES_RUNTIME
static void tn_dns_cares_lookup(tn_dns_job* j);
static int tn_dns_cares_valid(const uint8_t* name, int64_t len);
static int tn_dns_options_copy(tn_dns_options* out,const uint8_t* data,int64_t len);
#endif

/* The pool lock protects abandonment; the channel worker observes only the
   native notice and never dereferences the caller's token. */
static void tn_dns_abandon(tn_dns_job* j) {
    j->abandoned = 1;
    j->token = 0;
    if (j->cancel_open) tn_dns_notice_set(&j->cancel, 1);
}
static void tn_dns_free_job(tn_dns_job* j) {
    if (j->cancel_open) tn_dns_notice_close(&j->cancel);
    free(j->endpoints);
    tn_dns_free_info(j->addresses);
    tn_dns_notice_close(&j->done);
    free(j);
}
static void tn_dns_remove(tn_dns_pool* p, int index) {
    for (int i = index + 1; i < p->queued; i++) p->queue[i - 1] = p->queue[i];
    p->queued--;
    tn_dns_notice_set(&p->capacity, 1);
}
static int tn_dns_usable(tn_dns_info* a) {
    return a->ai_addr && ((a->ai_family == AF_INET && a->ai_addrlen >= sizeof(struct sockaddr_in)) ||
        (a->ai_family == AF_INET6 && a->ai_addrlen >= sizeof(struct sockaddr_in6)));
}
static void tn_dns_error(tn_dns_job* j, int error, int system_error) {
    (void)system_error; /* Winsock has no EAI_SYSTEM; POSIX uses it below. */
    j->raw = error;
    if (error == EAI_BADFLAGS || error == EAI_SERVICE || error == EAI_SOCKTYPE) j->result = -NE_INVALID;
    else if (error == EAI_NONAME) j->result = -NE_NOTAVAIL;
#ifdef EAI_NODATA
    else if (error == EAI_NODATA) j->result = -NE_NOTAVAIL;
#endif
    else if (error == EAI_FAMILY) j->result = -NE_UNSUPPORTED;
    else if (error == EAI_MEMORY) { j->result = -NE_OTHER; j->raw = ENOMEM; }
#ifdef EAI_SYSTEM
    else if (error == EAI_SYSTEM) { j->result = -tn_net_map(system_error); j->raw = system_error; }
#endif
    else j->result = -NE_OTHER;
}
static void tn_dns_lookup(tn_dns_job* j) {
    tn_dns_info hints;
    int error, system_error;
    memset(&hints, 0, sizeof hints);
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    hints.ai_flags = AI_NUMERICSERV;
#ifdef _WIN32
    wchar_t name[1025], port[6];
    if (!MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, j->name, -1, name, 1025)) {
        j->result = -NE_INVALID; return;
    }
    swprintf(port, 6, L"%u", (unsigned)j->port);
    error = GetAddrInfoW(name, port, &hints, &j->addresses);
    system_error = WSAGetLastError();
#else
    char port[6];
    snprintf(port, sizeof port, "%u", (unsigned)j->port);
    error = getaddrinfo(j->name, port, &hints, &j->addresses);
    system_error = errno;
#endif
    if (error) { tn_dns_error(j, error, system_error); return; }
    for (tn_dns_info* a = j->addresses; a; a = a->ai_next) {
        if (tn_dns_usable(a)) j->count++;
    }
    j->result = j->count ? 0 : -NE_NOTAVAIL;
}
static TN_DNS_THREAD tn_dns_worker(void* arg) {
    tn_dns_pool* p = (tn_dns_pool*)arg;
    tn_dns_lock(&p->lock);
    for (;;) {
        while (!p->queued && !p->stopping) tn_dns_idle(&p->changed, &p->lock);
        if (p->stopping) break;
        tn_dns_job* j = p->queue[0];
        tn_dns_remove(p, 0);
        int stopped = tn_net_stopped(j->deadline, j->token);
        j->state = TN_DNS_ACTIVE;
        /* Token belongs to the attached caller only. It is never used after dispatch. */
        j->token = 0;
        tn_dns_unlock(&p->lock);
        if (stopped) j->result = -stopped;
#ifdef TN_DNS_CARES_RUNTIME
        else if (j->cares) tn_dns_cares_lookup(j);
#endif
        else tn_dns_lookup(j);
        tn_dns_lock(&p->lock);
        if (j->abandoned) tn_dns_free_job(j);
        else { j->state = TN_DNS_DONE; tn_dns_notice_set(&j->done, 1); }
    }
    tn_dns_unlock(&p->lock);
    return 0;
}
static void tn_dns_shutdown(void) {
    tn_dns_lock(&tn_dns_init_lock);
    tn_dns_pool* p = tn_dns_global;
    if (p) {
        tn_dns_lock(&p->lock);
        p->stopping = 1;
        while (p->queued) {
            tn_dns_job* j = p->queue[0];
            tn_dns_remove(p, 0);
            j->state = TN_DNS_DONE;
            j->result = -NE_STATE;
            tn_dns_notice_set(&j->done, 1);
            /* Discard input now; an attached caller still owns its completion record. */
            memset(j->name, 0, sizeof j->name);
        }
        tn_dns_wake(&p->changed);
        tn_dns_notice_set(&p->capacity, 1);
        tn_dns_unlock(&p->lock);
    }
    tn_dns_unlock(&tn_dns_init_lock);
    /* The process reclaims the pool. Never join an OS lookup or destroy its lock. */
}
static tn_dns_pool* tn_dns_pool_get(int* error) {
    tn_dns_lock(&tn_dns_init_lock);
    if (tn_dns_global) { tn_dns_unlock(&tn_dns_init_lock); return tn_dns_global; }
    tn_dns_pool* p = (tn_dns_pool*)calloc(1, sizeof *p);
    int created = 0;
    if (!p) { *error = ENOMEM; goto done; }
#ifdef _WIN32
    InitializeSRWLock(&p->lock);
    InitializeConditionVariable(&p->changed);
#else
    *error = pthread_mutex_init(&p->lock, 0);
    if (*error) { free(p); p = 0; goto done; }
    *error = pthread_cond_init(&p->changed, 0);
    if (*error) { pthread_mutex_destroy(&p->lock); free(p); p = 0; goto done; }
#endif
    *error = tn_dns_notice_init(&p->capacity);
    if (*error) goto failed_notices;
    tn_dns_notice_set(&p->capacity, 1);
    /* Workers cannot dispatch before publication, including on partial creation failure. */
    tn_dns_lock(&p->lock);
    for (; created < 4; created++) {
#ifdef _WIN32
        p->workers[created] = CreateThread(0, 0, tn_dns_worker, p, 0, 0);
        if (!p->workers[created]) { *error = (int)GetLastError(); break; }
#else
        *error = pthread_create(&p->workers[created], 0, tn_dns_worker, p);
        if (*error) break;
#endif
    }
    if (created == 4 && atexit(tn_dns_shutdown) == 0) {
        tn_dns_global = p;
        tn_dns_unlock(&p->lock);
#ifdef _WIN32
        for (int i = 0; i < created; i++) CloseHandle(p->workers[i]);
#else
        for (int i = 0; i < created; i++) pthread_detach(p->workers[i]);
#endif
        goto done;
    }
    if (created == 4) *error = ENOMEM;
    p->stopping = 1;
    tn_dns_wake(&p->changed);
    tn_dns_unlock(&p->lock);
    for (int i = 0; i < created; i++) {
#ifdef _WIN32
        WaitForSingleObject(p->workers[i], INFINITE);
        CloseHandle(p->workers[i]);
#else
        pthread_join(p->workers[i], 0);
#endif
    }
    tn_dns_notice_close(&p->capacity);
failed_notices:
#ifndef _WIN32
    pthread_cond_destroy(&p->changed);
    pthread_mutex_destroy(&p->lock);
#endif
    free(p); p = 0;
done:
    tn_dns_unlock(&tn_dns_init_lock);
    return p;
}

/* Strict UTF-8 (no overlongs, surrogates or out-of-range scalars); ASCII host
   whitespace/control exclusions apply before the system naming policy. */
static int tn_dns_valid(const uint8_t* name, int64_t len) {
    if (!name || len < 1 || len > 1024) return 0;
    for (int64_t i = 0; i < len;) {
        uint32_t c = name[i++], min;
        int more;
        if (c <= 32 || c == 127) return 0;
        if (c < 128) continue;
        if (c >= 0xc2 && c <= 0xdf) { more = 1; min = 0x80; c &= 31; }
        else if (c >= 0xe0 && c <= 0xef) { more = 2; min = 0x800; c &= 15; }
        else if (c >= 0xf0 && c <= 0xf4) { more = 3; min = 0x10000; c &= 7; }
        else return 0;
        if (i + more > len) return 0;
        while (more--) { uint32_t b = name[i++]; if ((b & 0xc0) != 0x80) return 0; c = (c << 6) | (b & 63); }
        if (c < min || c > 0x10ffff || (c >= 0xd800 && c <= 0xdfff)) return 0;
    }
    return 1;
}
typedef struct {
    char name[1025];
    tn_dns_options options;
    int64_t port, deadline, token, result;
    int raw, cares;
} tn_dns_call;
static tn_dns_job* tn_dns_job_new(tn_dns_call* c, int* error) {
    tn_dns_job* j = (tn_dns_job*)calloc(1, sizeof *j);
    if (!j) { *error = ENOMEM; return 0; }
    *error = tn_dns_notice_init(&j->done);
    if (*error) { free(j); return 0; }
    if (c->cares) {
        *error = tn_dns_notice_init(&j->cancel);
        if (*error) { tn_dns_notice_close(&j->done); free(j); return 0; }
        j->cancel_open = 1;
    }
    memcpy(j->name, c->name, sizeof j->name);
    j->options = c->options;
    j->port = c->port; j->deadline = c->deadline; j->token = c->token; j->cares = c->cares;
    return j;
}
static void tn_dns_run(void* arg) {
    tn_dns_call* c = (tn_dns_call*)arg;
    int error = tn_net_stopped(c->deadline, c->token);
    if (error) { c->result = -error; return; }
    c->result = tn_net_init();
    if (c->result < 0) return;
    tn_dns_pool* p = tn_dns_pool_get(&error);
    if (!p) { c->result = -NE_OTHER; c->raw = error; return; }
    tn_dns_lock(&p->lock);
    for (;;) {
        error = tn_net_stopped(c->deadline, c->token);
        if (error || p->stopping) { c->result = -(error ? error : NE_STATE); goto done; }
        if (p->queued < 16) break;
        tn_dns_unlock(&p->lock);
        error = tn_dns_wait_notice(&p->capacity, c->deadline, c->token, &c->raw);
        tn_dns_lock(&p->lock);
        if (error) { c->result = -error; goto done; }
    }
    tn_dns_job* j = tn_dns_job_new(c, &error);
    if (!j) { c->result = -NE_OTHER; c->raw = error; goto done; }
    p->queue[p->queued++] = j;
    tn_dns_notice_set(&p->capacity, p->queued < 16);
    tn_dns_wake(&p->changed);
    int wait_error = 0;
    for (;;) {
        error = tn_net_stopped(c->deadline, c->token);
        if (!error) error = wait_error;
        if (error) {
            c->result = -error;
            if (j->state == TN_DNS_ACTIVE) tn_dns_abandon(j);
            else {
                if (j->state == TN_DNS_QUEUED) {
                    for (int i = 0; i < p->queued; i++) if (p->queue[i] == j) { tn_dns_remove(p, i); break; }
                }
                tn_dns_free_job(j);
            }
            break;
        }
        if (j->state == TN_DNS_DONE) {
            c->result = j->result;
            c->raw = j->raw;
            if (c->result < 0) tn_dns_free_job(j);
            else c->result = (int64_t)(intptr_t)j;
            break;
        }
        tn_dns_unlock(&p->lock);
        wait_error = tn_dns_wait_notice(&j->done, c->deadline, c->token, &c->raw);
        tn_dns_lock(&p->lock);
    }
done:
    tn_dns_unlock(&p->lock);
}
static int64_t tn_dns_resolve(const uint8_t* name, int64_t len, int64_t port, int64_t timeout_ms, int64_t token, int cares, const uint8_t* options, int64_t options_len) {
    tn_dns_call c;
    memset(&c, 0, sizeof c);
    if (!tn_dns_valid(name, len) || port < 0 || port > 65535) return -NE_INVALID;
#ifdef TN_DNS_CARES_RUNTIME
    if (cares && (!tn_dns_cares_valid(name, len) || !tn_dns_options_copy(&c.options, options, options_len)))
        return -NE_INVALID;
#else
    (void)options; (void)options_len;
#endif
    c.cares = cares;
    /* Copy before entering the GC blocking bracket. Workers only see native job storage. */
    memcpy(c.name, name, (size_t)len);
    c.port = port; c.token = token;
    /* Avoid signed overflow for direct native callers with an unbounded millisecond value. */
    int64_t now = tn_clock_monotonic_ns();
    c.deadline = timeout_ms < 0 ? -1 : (timeout_ms > (INT64_MAX - now) / 1000000 ? INT64_MAX : now + timeout_ms * 1000000);
    tn_gc_blocking_call(tn_dns_run, &c);
    if (c.result < 0 && c.raw) tn_net_last = c.raw;
    return c.result;
}
int64_t tn_net_resolve(const uint8_t* name, int64_t len, int64_t port, int64_t timeout_ms, int64_t token) {
    return tn_dns_resolve(name, len, port, timeout_ms, token, 0, NULL, 0);
}
#ifdef TN_DNS_CARES_RUNTIME
int64_t tn_net_resolve_dns(const uint8_t* name, int64_t len, int64_t port, int64_t timeout_ms, int64_t token) {
    return tn_dns_resolve(name, len, port, timeout_ms, token, 1, NULL, 0);
}
int64_t tn_net_resolve_dns_options(const uint8_t* name,int64_t len,int64_t port,int64_t timeout_ms,int64_t token,
                                  const uint8_t* options,int64_t options_len) {
    return tn_dns_resolve(name,len,port,timeout_ms,token,1,options,options_len);
}
#endif
/* Handles require the sole live owner returned by tn_net_resolve; addr writes
   exactly 24 caller-owned bytes synchronously. close consumes that ownership. */
int64_t tn_net_resolve_len(int64_t handle) {
    if (handle <= 0) return -NE_STATE;
    return ((tn_dns_job*)(intptr_t)handle)->count;
}
int64_t tn_net_resolve_addr(int64_t handle, int64_t index, uint8_t* out) {
    if (handle <= 0) return -NE_STATE;
    tn_dns_job* j = (tn_dns_job*)(intptr_t)handle;
    if (!out || index < 0 || index >= j->count) return -NE_INVALID;
    if (j->endpoints) {
        memcpy(out, j->endpoints[index].bytes, 24);
        return j->endpoints[index].family;
    }
    tn_dns_info* a = j->addresses;
    for (; a; a = a->ai_next) { if (tn_dns_usable(a) && index-- == 0) break; }
    if (!a) return -NE_NOTAVAIL;
    memset(out, 0, 24);
    int family = a->ai_family == AF_INET ? 4 : 6;
    uint32_t scope = 0;
    if (family == 4) memcpy(out, &((struct sockaddr_in*)a->ai_addr)->sin_addr, 4);
    else { struct sockaddr_in6* v = (struct sockaddr_in6*)a->ai_addr; memcpy(out, &v->sin6_addr, 16); scope = v->sin6_scope_id; }
    out[16] = (uint8_t)j->port; out[17] = (uint8_t)(j->port >> 8);
    for (int i = 0; i < 4; i++) out[20 + i] = (uint8_t)(scope >> (8 * i));
    return family;
}
int64_t tn_net_resolve_close(int64_t handle) {
    if (handle <= 0) return -NE_STATE;
    tn_dns_free_job((tn_dns_job*)(intptr_t)handle);
    return 0;
}

#ifdef TN_NET_ASYNC_RUNTIME
/* The self-contained async fragment prepends the shared async_io.h ABI. */

/* Unadmitted leaves own only copied input, never an overflow pool job. All
   job transitions, including abandonment, use the existing pool lock. */
typedef struct {
    tn_dns_call input;
    tn_dns_pool* pool;
    tn_dns_job* job;
    int ready;
} tn_dns_async;

static uintptr_t tn_dns_notice_handle(tn_dns_notice* n) {
#ifdef _WIN32
    return (uintptr_t)n->event;
#else
    return (uintptr_t)n->pipe[0];
#endif
}

static int64_t tn_dns_async_probe(void* state, tn_async_io_result* out, uintptr_t* waitable, int64_t* interest) {
    tn_dns_async* s = (tn_dns_async*)state;
    if (!s) { out->value = -NE_OTHER; out->code = ENOMEM; return 1; }
    tn_dns_call* c = &s->input;
    if (c->result < 0) goto ready;
    int error = tn_net_stopped(c->deadline, c->token);
    if (error) { c->result = -error; goto ready; }
    if (!s->pool) {
        c->result = tn_net_init();
        if (c->result < 0) { c->raw = tn_net_last; goto ready; }
        s->pool = tn_dns_pool_get(&error);
        if (!s->pool) { c->result = -NE_OTHER; c->raw = error; goto ready; }
    }
    tn_dns_pool* p = s->pool;
    tn_dns_lock(&p->lock);
    if (p->stopping) { c->result = -NE_STATE; goto unlocked_ready; }
    if (!s->job) {
        if (p->queued == 16) {
            *waitable = tn_dns_notice_handle(&p->capacity);
            goto pending;
        }
        tn_dns_job* j = tn_dns_job_new(c, &error);
        if (!j) { c->result = -NE_OTHER; c->raw = error; goto unlocked_ready; }
        s->job = j;
        p->queue[p->queued++] = j;
        tn_dns_notice_set(&p->capacity, p->queued < 16);
        tn_dns_wake(&p->changed);
    }
    if (s->job->state == TN_DNS_DONE) {
        c->result = s->job->result < 0 ? s->job->result : (int64_t)(intptr_t)s->job;
        c->raw = s->job->raw;
        goto unlocked_ready;
    }
    *waitable = tn_dns_notice_handle(&s->job->done);
pending:
    *interest = 1;
    tn_dns_unlock(&p->lock);
    return 0;
unlocked_ready:
    tn_dns_unlock(&p->lock);
ready:
    s->ready = 1;
    out->value = c->result; out->code = c->raw;
    return 1;
}

static void tn_dns_async_destroy(void* state, int64_t mode) {
    tn_dns_async* s = (tn_dns_async*)state;
    if (!s) return;
    tn_dns_job* j = s->job;
    if (j) {
        tn_dns_pool* p = s->pool;
        tn_dns_lock(&p->lock);
        if (j->state == TN_DNS_ACTIVE) tn_dns_abandon(j);
        else if (!(mode == 2 && s->ready && s->input.result > 0)) {
            if (j->state == TN_DNS_QUEUED) {
                for (int i = 0; i < p->queued; i++) if (p->queue[i] == j) { tn_dns_remove(p, i); break; }
            }
            tn_dns_free_job(j);
        }
        tn_dns_unlock(&p->lock);
    }
    free(s);
}

static uintptr_t tn_dns_async_task(const uint8_t* name, int64_t len, int64_t port, int64_t deadline_ns, int64_t token, int cares, const uint8_t* options, int64_t options_len) {
    tn_dns_async* s = (tn_dns_async*)calloc(1, sizeof *s);
#ifndef TN_DNS_CARES_RUNTIME
    (void)options; (void)options_len;
#endif
    if (s) {
        if (!tn_dns_valid(name, len) || port < 0 || port > 65535) s->input.result = -NE_INVALID;
#ifdef TN_DNS_CARES_RUNTIME
        else if (cares && (!tn_dns_cares_valid(name, len) || !tn_dns_options_copy(&s->input.options, options, options_len)))
            s->input.result = -NE_INVALID;
#endif
        else memcpy(s->input.name, name, (size_t)len);
        s->input.cares = cares;
        s->input.port = port; s->input.deadline = deadline_ns; s->input.token = token;
    }
    tn_async_io_spec spec = { deadline_ns, token, tn_dns_async_probe, tn_dns_async_destroy };
    /* Frozen DNS validation precedes stop conditions. A prevalidated error has
       no wait to cancel; let its probe deliver it before the generic stop gate. */
    if (s && s->input.result < 0) { spec.deadline_ns = -1; spec.token = 0; }
    return tn_async_io_new(&spec, s);
}
uintptr_t tn_net_async_resolve_task(const uint8_t* name, int64_t len, int64_t port, int64_t deadline_ns, int64_t token) {
    return tn_dns_async_task(name, len, port, deadline_ns, token, 0, NULL, 0);
}
#ifdef TN_DNS_CARES_RUNTIME
uintptr_t tn_net_async_resolve_dns_task(const uint8_t* name, int64_t len, int64_t port, int64_t deadline_ns, int64_t token) {
    return tn_dns_async_task(name, len, port, deadline_ns, token, 1, NULL, 0);
}
uintptr_t tn_net_async_resolve_dns_options_task(const uint8_t* name,int64_t len,int64_t port,int64_t deadline_ns,int64_t token,
                                                const uint8_t* options,int64_t options_len) {
    return tn_dns_async_task(name,len,port,deadline_ns,token,1,options,options_len);
}
#endif
#endif
