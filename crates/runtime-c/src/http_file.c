/* One worker per active file. Only the worker touches the duplicate handle.
 * No worker retains a TypedNative pointer. Cancellation can release the task
 * immediately even if the filesystem is still servicing a read. */
#if defined(_WIN32) || defined(__linux__)
typedef struct {
    tn_pool_wait_ticket ready;
    int refs, closed;
    size_t wanted;
    int64_t count;
    uint64_t offset;
#ifdef _WIN32
    HANDLE file;
    SRWLOCK lock;
    CONDITION_VARIABLE pending;
#else
    int file;
    pthread_mutex_t lock;
    pthread_cond_t pending;
#endif
    uint8_t data[65536];
} tn_upload;

#ifdef _WIN32
#define UP_LOCK(s) AcquireSRWLockExclusive(&(s)->lock)
#define UP_UNLOCK(s) ReleaseSRWLockExclusive(&(s)->lock)
#define UP_WAKE(s) WakeConditionVariable(&(s)->pending)
#define UP_SLEEP(s) SleepConditionVariableSRW(&(s)->pending, &(s)->lock, INFINITE, 0)
#else
#define UP_LOCK(s) pthread_mutex_lock(&(s)->lock)
#define UP_UNLOCK(s) pthread_mutex_unlock(&(s)->lock)
#define UP_WAKE(s) pthread_cond_signal(&(s)->pending)
#define UP_SLEEP(s) pthread_cond_wait(&(s)->pending, &(s)->lock)
#endif

static void tn_upload_release(tn_upload *s) {
    if (__atomic_sub_fetch(&s->refs, 1, __ATOMIC_ACQ_REL)) return;
    tn_cancel_release(s->ready.signal);
#ifdef _WIN32
    CloseHandle(s->file);
#else
    close(s->file);
    pthread_cond_destroy(&s->pending);
    pthread_mutex_destroy(&s->lock);
#endif
    free(s);
}

#ifdef _WIN32
static DWORD WINAPI tn_upload_worker(void *arg) {
#else
static void *tn_upload_worker(void *arg) {
#endif
    tn_upload *s = arg;
    UP_LOCK(s);
    for (;;) {
        while (!s->closed && !s->wanted) UP_SLEEP(s);
        if (s->closed) break;
        size_t n = s->wanted;
        UP_UNLOCK(s);
#ifdef _WIN32
        OVERLAPPED ov = {0};
        ov.Offset = (DWORD)s->offset;
        ov.OffsetHigh = (DWORD)(s->offset >> 32);
        DWORD got = 0;
        int64_t result = ReadFile(s->file, s->data, (DWORD)n, &got, &ov)
            ? (int64_t)got : GetLastError() == ERROR_HANDLE_EOF ? 0 : -1;
#else
        ssize_t result;
        do { result = pread(s->file, s->data, n, (off_t)s->offset); }
        while (result < 0 && errno == EINTR);
#endif
        UP_LOCK(s);
        s->count = result;
        if (result > 0) s->offset += (uint64_t)result;
        s->wanted = 0;
        tn_cancel_signal(s->ready.signal);
    }
    UP_UNLOCK(s);
    tn_upload_release(s);
    return 0;
}

uintptr_t tn_upload_open(int64_t fd) {
    tn_upload *s = calloc(1, sizeof *s);
    if (!s) return 0;
    s->refs = 2;
#ifdef _WIN32
    if (GetFileType((HANDLE)(intptr_t)fd) != FILE_TYPE_DISK ||
        !DuplicateHandle(GetCurrentProcess(), (HANDLE)(intptr_t)fd, GetCurrentProcess(),
                         &s->file, 0, FALSE, DUPLICATE_SAME_ACCESS)) {
        free(s);
        return 0;
    }
    InitializeSRWLock(&s->lock);
    InitializeConditionVariable(&s->pending);
    HANDLE thread = CreateThread(NULL, 0, tn_upload_worker, s, 0, NULL);
    if (thread) { CloseHandle(thread); return (uintptr_t)s; }
#else
    struct stat st;
    if (fstat((int)fd, &st) || !S_ISREG(st.st_mode) ||
        (s->file = fcntl((int)fd, F_DUPFD_CLOEXEC, 3)) < 0) { free(s); return 0; }
    if (pthread_mutex_init(&s->lock, NULL)) { close(s->file); free(s); return 0; }
    if (pthread_cond_init(&s->pending, NULL)) {
        pthread_mutex_destroy(&s->lock); close(s->file); free(s); return 0;
    }
    pthread_t thread;
    if (!pthread_create(&thread, NULL, tn_upload_worker, s)) {
        pthread_detach(thread);
        return (uintptr_t)s;
    }
#endif
    s->refs = 1;
    tn_upload_release(s);
    return 0;
}

uintptr_t tn_upload_next(uintptr_t handle, size_t n) {
    tn_upload *s = (tn_upload *)handle;
    if (!n || n > sizeof s->data) return 0;
    int64_t signal = tn_cancel_new(1);
    if (!tn_cancel_wait_handle(signal)) { tn_cancel_release(signal); return 0; }
    UP_LOCK(s);
    tn_cancel_release(s->ready.signal);
    s->ready.signal = signal;
    s->wanted = n;
    UP_WAKE(s);
    UP_UNLOCK(s);
    return (uintptr_t)&s->ready;
}

int64_t tn_upload_collect(uintptr_t handle, uintptr_t dest, size_t cap) {
    tn_upload *s = (tn_upload *)handle;
    UP_LOCK(s);
    int64_t n = s->wanted ? -1 : s->count;
    if (n > 0 && (size_t)n <= cap) memcpy((void *)dest, s->data, (size_t)n);
    UP_UNLOCK(s);
    return n;
}

void tn_upload_close(uintptr_t handle) {
    tn_upload *s = (tn_upload *)handle;
    if (!s) return;
    UP_LOCK(s);
    s->closed = 1;
    UP_WAKE(s);
    UP_UNLOCK(s);
    tn_upload_release(s);
}
#undef UP_LOCK
#undef UP_UNLOCK
#undef UP_WAKE
#undef UP_SLEEP
#else
uintptr_t tn_upload_open(int64_t fd) { (void)fd; return 0; }
uintptr_t tn_upload_next(uintptr_t h, size_t n) { (void)h; (void)n; return 0; }
int64_t tn_upload_collect(uintptr_t h, uintptr_t d, size_t n) { (void)h; (void)d; (void)n; return -1; }
void tn_upload_close(uintptr_t h) { (void)h; }
#endif
