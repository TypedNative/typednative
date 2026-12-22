/* A waiter lives on the sleeping thread's stack. The channel lock protects
   the readiness check through registration. The registry lock protects the
   list and the latched wakeup, including cancellation by a different thread.
   Never cross a GC transition with either lock held. */
#if defined(_WIN32) || defined(__unix__) || defined(__APPLE__)
typedef struct tn_channel_waiter {
    struct tn_channel_waiter *next;
    void *channel;
    int64_t token;
    int sending, notified;
#ifdef _WIN32
    CONDITION_VARIABLE cv;
#else
    pthread_cond_t cv;
#endif
} tn_channel_waiter;

static tn_channel_waiter *tn_channel_waiters;
static int tn_channel_wait_count;
#ifdef _WIN32
static SRWLOCK tn_channel_gate = SRWLOCK_INIT;
static void tn_channel_gate_lock(void) { AcquireSRWLockExclusive(&tn_channel_gate); }
static void tn_channel_gate_unlock(void) { ReleaseSRWLockExclusive(&tn_channel_gate); }
#else
static pthread_mutex_t tn_channel_gate = PTHREAD_MUTEX_INITIALIZER;
static void tn_channel_gate_lock(void) { pthread_mutex_lock(&tn_channel_gate); }
static void tn_channel_gate_unlock(void) { pthread_mutex_unlock(&tn_channel_gate); }
#endif

/* A close releases both directions. A cancellation also wakes plain tokens
   that have no OS event. The uncontended path takes no registry lock. */
static void tn_channel_notify(void *ch, int sending, int64_t token) {
    if (!__atomic_load_n(&tn_channel_wait_count, __ATOMIC_SEQ_CST)) return;
    tn_channel_gate_lock();
    for (tn_channel_waiter *w = tn_channel_waiters; w; w = w->next) {
        if (w->notified) continue;
        if (token ? w->token != token :
            (w->channel != ch || (sending >= 0 && w->sending != sending))) continue;
        w->notified = 1;
#ifdef _WIN32
        WakeConditionVariable(&w->cv);
#else
        pthread_cond_signal(&w->cv);
#endif
    }
    tn_channel_gate_unlock();
}

static void tn_channel_sleep(tn_channel_waiter *w, int64_t deadline) {
    tn_channel_gate_lock();
    while (!w->notified && !tn_cancel_is_set(w->token)) {
        int timed = deadline != INT64_MAX;
        int64_t now = timed ? tn_clock_monotonic_ns() : 0;
        if (timed && now >= deadline) break;
#ifdef _WIN32
        int64_t ms = timed ? 1 + (deadline - now - 1) / 1000000 : INFINITE;
        DWORD timeout = timed && ms >= INFINITE ? INFINITE - 1 : (DWORD)ms;
        if (!SleepConditionVariableSRW(&w->cv, &tn_channel_gate, timeout, 0)
                && GetLastError() != ERROR_TIMEOUT) abort();
#else
        int rc;
        if (!timed) {
            rc = pthread_cond_wait(&w->cv, &tn_channel_gate);
        } else {
#ifdef __APPLE__
            int64_t left = deadline - now;
            struct timespec span = { left / 1000000000, left % 1000000000 };
            rc = pthread_cond_timedwait_relative_np(&w->cv, &tn_channel_gate, &span);
#else
            struct timespec until = { deadline / 1000000000, deadline % 1000000000 };
            rc = pthread_cond_timedwait(&w->cv, &tn_channel_gate, &until);
#endif
        }
        if (rc && rc != ETIMEDOUT) abort();
#endif
    }
    tn_channel_waiter **link = &tn_channel_waiters;
    while (*link != w) link = &(*link)->next;
    *link = w->next;
    __atomic_sub_fetch(&tn_channel_wait_count, 1, __ATOMIC_SEQ_CST);
    tn_channel_gate_unlock();
}

/* Enters with the channel locked, returns unlocked. Always retry the
   predicate after waking: a competing peer may have taken the slot. */
static void tn_channel_park(void *ch, int sending, int64_t token, int64_t deadline) {
    tn_channel_waiter w = {0};
    w.channel = ch;
    w.token = token;
    w.sending = sending;
#ifdef _WIN32
    InitializeConditionVariable(&w.cv);
#else
    pthread_condattr_t attr;
    if (pthread_condattr_init(&attr)) abort();
#ifndef __APPLE__
    if (pthread_condattr_setclock(&attr, CLOCK_MONOTONIC)) abort();
#endif
    if (pthread_cond_init(&w.cv, &attr)) abort();
    pthread_condattr_destroy(&attr);
#endif
    tn_channel_gate_lock();
    w.next = tn_channel_waiters;
    tn_channel_waiters = &w;
    __atomic_add_fetch(&tn_channel_wait_count, 1, __ATOMIC_SEQ_CST);
    tn_channel_gate_unlock();
    tn_mutex_unlock(ch);
    TN_GC_BLOCKING(tn_channel_sleep(&w, deadline));
#ifndef _WIN32
    pthread_cond_destroy(&w.cv);
#endif
}
#else
static void tn_channel_notify(void *ch, int sending, int64_t token) {
    (void)ch;
    (void)sending;
    (void)token;
}
static void tn_channel_park(void *ch, int sending, int64_t token, int64_t deadline) {
    (void)sending;
    (void)token;
    (void)deadline;
    tn_mutex_unlock(ch);
    tn_gc_safepoint();
}
#endif
