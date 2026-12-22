#define _CRT_SECURE_NO_WARNINGS
// Standalone benchmark only. The driver redirects C runtime symbols
// in a private build. LLVM calls these wrappers on the capture executor.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#include <windows.h>
#else
#include <time.h>
#include <unistd.h>
#include <errno.h>
#endif

enum { BURST, STREAM, CANCEL, MAX_N = 32, CHUNK = 4096, ROUNDS = 16, BULK = 512 };
#define MS INT64_C(1000000)
typedef struct { int64_t sent, ready, index; } Header;

#ifdef FLOW_CHILD
static int64_t now(void) {
#ifdef _WIN32
    LARGE_INTEGER ticks, freq;
    QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&ticks);
    return ticks.QuadPart / freq.QuadPart * 1000000000 +
           ticks.QuadPart % freq.QuadPart * 1000000000 / freq.QuadPart;
#else
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000000000 + t.tv_nsec;
#endif
}

static void pause_ms(int ms) {
#ifdef _WIN32
    Sleep(ms);
#else
    struct timespec t = {ms / 1000, (ms % 1000) * MS};
    while (nanosleep(&t, &t) && errno == EINTR) {}
#endif
}

int main(void) {
    const char *arg = getenv("TN_FLOW");
    long long start;
    int mode;
    if (!arg || sscanf(arg, "%lld,%d", &start, &mode) != 2) return 1;
    unsigned char block[CHUNK];
    memset(block, 0x55, sizeof block);
    int64_t ready = now();
    while (now() < start) {
        int64_t left = (start - now()) / MS;
        pause_ms(left > 1 ? (int)left : 1);
    }
    int count = mode == STREAM ? BULK : mode == BURST ? ROUNDS : 1;
    for (int i = 0; i < count; ++i) {
        if (i && mode == BURST) pause_ms(95 + (i * 17) % 31);
        Header h = {now(), ready, i};
        memcpy(block, &h, sizeof h);
        size_t offset = 0;
        while (offset < CHUNK) {
#ifdef _WIN32
            DWORD n;
            if (!WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), block + offset,
                           (DWORD)(CHUNK - offset), &n, NULL) || !n) return 2;
#else
            ssize_t n = write(1, block + offset, CHUNK - offset);
            if (n < 0 && errno == EINTR) continue;
            if (n <= 0) return 2;
#endif
            offset += n;
        }
    }
    if (mode == CANCEL) pause_ms(15000);
    return 0;
}
#else
extern int64_t tn_clock_monotonic_ns(void);
extern int64_t tn_os_pipeline_sample(int32_t);
extern uintptr_t tn_os_ready_task(int64_t, int64_t, int64_t, int64_t);
extern uintptr_t flow_task(int64_t, int64_t, int64_t, int64_t, int64_t, int64_t, uintptr_t, size_t);
extern int64_t flow_poll(int64_t, int64_t, int64_t);
static int64_t last_eof, last_exit;
static int eof_count, exit_count;

int64_t tn_os_child_poll_c(int64_t child, int64_t timeout, int64_t token) {
    int64_t status = flow_poll(child, timeout, token);
    if (status == 1) {
        last_exit = tn_clock_monotonic_ns();
        ++exit_count;
    }
    return status;
}
extern int64_t flow_read(int64_t, uint64_t, uint64_t, int64_t, int64_t);

typedef struct {
    int64_t handle, size, received, first, last;
    Header header;
    int64_t latency[ROUNDS];
} Reader;
static Reader readers[MAX_N];
static int mode, strategy, count, used, completed, failed;
static int64_t start, cpu_begin, wall_begin, stop, ends[MAX_N], cpu_end;
static int64_t expected(void) {
    return CHUNK * (mode == STREAM ? BULK : mode == BURST ? ROUNDS : 1);
}

int64_t bench_start(int32_t n, int32_t policy, int32_t work) {
    if (n < 1 || n > MAX_N || policy < 0 || policy > 4 || work < 0 || work > CANCEL) return -1;
    count = n;
    strategy = policy;
    mode = work;
    start = tn_clock_monotonic_ns() + (n == MAX_N ? 2500 : 1100) * MS;
    char arg[64];
    snprintf(arg, sizeof arg, "%lld,%d", (long long)start, mode);
#ifdef _WIN32
    if (!SetEnvironmentVariableA("TN_FLOW", arg)) return -1;
#else
    if (setenv("TN_FLOW", arg, 1)) return -1;
#endif
    return start + 250 * MS;
}

#ifdef _WIN32
extern int64_t flow_pipe(uint64_t, int64_t);
extern int64_t tn_os_pipe_create(uint64_t);
// Reproduce the original anonymous endpoints for both historical policies.
int64_t tn_os_pipeline_pipe(uint64_t dest, int64_t parent_writes) {
    if (strategy >= 2) return flow_pipe(dest, parent_writes);
    return tn_os_pipe_create(dest);
}
#endif

uintptr_t tn_os_pipeline_task(int64_t in, int64_t out, int64_t err,
                              int64_t delay, int64_t until, int64_t token,
                              uintptr_t children, size_t slots) {
    if (!wall_begin && tn_clock_monotonic_ns() >= start - 100 * MS) {
        wall_begin = tn_clock_monotonic_ns();
        cpu_begin = tn_os_pipeline_sample(1);
        if (tn_os_pipeline_sample(2) != count || wall_begin >= start) failed = 1;
    }
    // Reproduce the timer-only baseline from ad2c3cf7 on this same build.
    if (!strategy) return tn_os_ready_task(0, 0, until, token);
    // Keep the warm-up tick until CPU sampling begins. Only the direct
    // strategy registers child exits during the measurement window.
    if ((strategy != 3 && strategy != 4) || !wall_begin) { children = 0; slots = 0; }
    return flow_task(in, out, err, delay, until, token, children, slots);
}

int64_t tn_os_pipe_read(int64_t handle, uint64_t dest, uint64_t cap,
                        int64_t timeout, int64_t token) {
    int64_t n = flow_read(handle, dest, cap, timeout, token);
    if (!n) {
        last_eof = tn_clock_monotonic_ns();
        ++eof_count;
    }
    if (n <= 0) return n;
    int64_t at = tn_clock_monotonic_ns();
    int i = 0;
    while (i < used && readers[i].handle != handle) ++i;
    if (i >= count) { failed = 1; return n; }
    Reader *r = &readers[i];
    if (i == used) { ++used; r->handle = handle; }
    r->last = at;
    // A read may split a header or contain several records. Timestamp
    // the first byte, even when the rest of the header arrives later.
    for (int64_t j = 0; j < n;) {
        int index = (int)(r->size / CHUNK);
        size_t offset = r->size % CHUNK;
        size_t len = CHUNK - offset;
        if (len > (size_t)(n - j)) len = (size_t)(n - j);
        if (offset < sizeof(Header)) {
            if (!offset) r->received = at;
            size_t room = sizeof(Header) - offset;
            memcpy((char *)&r->header + offset, (const char *)(uintptr_t)dest + j,
                   len < room ? len : room);
            if (len >= room) {
                Header h = r->header;
                if (h.index != index || h.ready > start - 200 * MS ||
                    h.sent < start || h.sent > r->received) failed = 1;
                if (!index) r->first = h.sent;
                if (index < ROUNDS) r->latency[index] = r->received - h.sent;
            }
        }
        j += len;
        r->size += len;
    }
    return n;
}

void bench_stop(void) { stop = tn_clock_monotonic_ns(); }

void bench_complete(size_t n) {
    if (n != (size_t)expected() || completed >= count) { failed = 1; return; }
    ends[completed++] = tn_clock_monotonic_ns();
    if (completed == count) cpu_end = tn_os_pipeline_sample(1);
}

int32_t bench_report(void) {
    if (failed || used != count || completed != count || !wall_begin ||
        cpu_begin < 0 || cpu_end < cpu_begin || (mode == CANCEL && !stop)) {
        fprintf(stderr, "incomplete: failed=%d readers=%d done=%d launched=%lld\n",
                failed, used, completed, (long long)tn_os_pipeline_sample(2));
        return 6;
    }
    int64_t last = 0, first = INT64_MAX;
    for (int i = 0; i < count; ++i) {
        Reader *r = &readers[i];
        if (r->size != expected()) return 7;
        if (r->last > last) last = r->last;
        // For throughput use the producer timestamp, not scheduled wake time.
        if (first > r->first) first = r->first;
    }
#ifdef __linux__
    // Refuse to label the fallback as pidfd on a restricted guest.
    if (strategy == 4 && tn_os_pipeline_sample(5) != count) {
        fprintf(stderr, "expected %d pidfds, opened %lld\n", count,
                (long long)tn_os_pipeline_sample(5));
        return 9;
    }
#endif
    if (mode != CANCEL && (eof_count != count * 2 || exit_count != count)) {
        fprintf(stderr, "incomplete lifecycle: eof=%d exit=%d\n", eof_count, exit_count);
        return 8;
    }
    printf("flow %d %d %d %lld %lld %lld %lld %lld %lld", count, strategy, mode,
           (long long)(expected() * count), (long long)(last - first),
           (long long)(ends[count-1] - last), (long long)(cpu_end - cpu_begin),
           (long long)(ends[count-1] - wall_begin), (long long)tn_os_pipeline_sample(3));
    if (mode != CANCEL)
        printf(" %lld %lld", (long long)(last_eof - last), (long long)(last_exit - last));
    puts("");
    for (int i = 0; i < count; ++i) {
        int samples = mode == BURST ? ROUNDS : 1;
        for (int j = 0; j < samples; ++j) printf(" %lld", (long long)readers[i].latency[j]);
        if (mode == CANCEL) printf(" %lld", (long long)(ends[i] - stop));
        puts("");
    }
    return 0;
}
#endif
