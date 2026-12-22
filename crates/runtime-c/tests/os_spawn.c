// The parent starts this same binary without arguments. Only the three
// standard streams should survive exec in the child.
// Some release toolchains define NDEBUG at -O2. Keep lifecycle calls
// and their checks active in every profile of this test executable.
#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
static int count_resources(void) {
#ifdef _WIN32
    DWORD count = 0;
    assert(GetProcessHandleCount(GetCurrentProcess(), &count));
    return (int)count;
#else
    DIR *d = opendir("/proc/self/fd");
    assert(d);
    int count = 0;
    while (readdir(d)) count++;
    closedir(d);
    return count;
#endif
}

static uintptr_t launch(const char *path) {
    uintptr_t task = tn_os_spawn_task((uintptr_t)path, strlen(path), 0, 0, 0, 0, 0, 0,
        TN_OSP_GROUP | TN_OSP_PIPE | (TN_OSP_PIPE << 2) | (TN_OSP_PIPE << 4), -1, -1, -1);
    assert(task);
    return task;
}

static int64_t consume(uintptr_t task) {
    tn_async_run(task);
    int64_t child = ((tn_async_io_result *)tn_async_take(task))->value;
    assert(child > 0);
    tn_async_release(task);
    return tn_os_child_wait(child);
}

static int64_t wait_result(uintptr_t task) {
    assert(task);
    tn_async_run(task);
    int64_t value = ((tn_async_io_result *)tn_async_take(task))->value;
    tn_async_release(task);
    return value;
}

#ifdef _WIN32
static DWORD WINAPI close_input_later(void *child) {
    Sleep(50);
    tn_os_child_close_stdin((int64_t)(intptr_t)child);
    return 0;
}

static void pipeline_exits(const char *path) {
    // Keep a read outstanding after the second stage exits. Neither EOF
    // nor the first stage can wake us, and the tick exceeds the deadline.
    int64_t ends[2];
    unsigned char byte;
    assert(!tn_os_pipeline_pipe((uintptr_t)ends, 0));
    assert(tn_os_pipe_read(ends[0], (uintptr_t)&byte, 1, 0, 0) == TN_OS_PIPE_TIMED_OUT);
    int64_t children[3] = {-1, -1, -1};
    for (int i = 1; i <= 2; ++i) {
        uintptr_t job = launch(path);
        tn_async_run(job);
        children[i] = ((tn_async_io_result *)tn_async_take(job))->value;
        assert(children[i] > 0);
        tn_async_release(job);
    }
    uintptr_t slots = (uintptr_t)children;
    uintptr_t task = tn_os_pipeline_task(-1, ends[0], -1, 10000,
        tn_clock_monotonic_ns() + 3000000000LL, 0, slots, 3);
    assert(task);
    tn_async_io_leaf *leaf = tn_async_data(task);
    tn_pipeline_watch *watch = leaf->state;
    assert(watch->count == 2 && watch->base.wake == -1);
    HANDLE thread = CreateThread(NULL, 0, close_input_later,
        (void *)(intptr_t)children[2], 0, NULL);
    assert(thread);
    assert(wait_result(task) == 1);
    assert(WaitForSingleObject(thread, 3000) == WAIT_OBJECT_0);
    CloseHandle(thread);
    assert(tn_os_child_poll_c(children[2], 0, 0) == 1);
    assert(tn_os_child_wait(children[2]) == 0);
    children[2] = -1;

    // A blocked process alone must honor deadline, cancellation and drop.
    assert(wait_result(tn_os_pipeline_task(-1, -1, -1, 10000,
        tn_clock_monotonic_ns() + 2000000, 0, slots, 3)) == -9);
    int64_t token = tn_cancel_new(1);
    task = tn_os_pipeline_task(-1, -1, -1, 10000, -1, token, slots, 3);
    tn_cancel_signal(token);
    assert(wait_result(task) == -10);
    tn_cancel_release(token);
    tn_async_release(tn_os_pipeline_task(-1, -1, -1, 10000, -1, 0, slots, 3));

    // Simulate a full group without launching dozens of extra processes.
    int64_t full[TN_ASYNC_IO_MAX_WATCHES];
    for (size_t i = 0; i < TN_ASYNC_IO_MAX_WATCHES; ++i) full[i] = children[1];
    task = tn_os_pipeline_task(-1, ends[0], -1, 16, -1, 0,
                               (uintptr_t)full, TN_ASYNC_IO_MAX_WATCHES);
    leaf = tn_async_data(task);
    watch = leaf->state;
    assert(watch->count == TN_ASYNC_IO_MAX_WATCHES - 1 && watch->base.wake > 0);
    tn_async_release(task);
    assert(tn_os_child_wait(children[1]) == 0);
    children[1] = -1;
    assert(wait_result(tn_os_pipeline_task(-1, -1, -1, 10000,
        tn_clock_monotonic_ns() + 1000000000, 0, slots, 3)) == 1);
    assert(!tn_os_pipe_close(ends[0]));
    assert(!tn_os_pipe_close(ends[1]));
}

static void overlapped_capture(void) {
    int64_t ends[2];
    unsigned char block[32768] = {42};
    assert(!tn_os_pipeline_pipe((uintptr_t)ends, 0));
    assert(tn_pipe_owned(ends[0]) && !tn_pipe_owned(ends[1]));
    assert(tn_os_pipe_read(ends[0], (uintptr_t)block, sizeof block, 0, 0) == TN_OS_PIPE_TIMED_OUT);
    tn_pipeline_watch watch = { .base.wake = INT64_MAX, .ends = {-1, -1, ends[0]} };
    tn_async_io_watch_set set = {0};
    tn_async_io_result result = {0};
    assert(!tn_pipeline_probe(&watch, &result, &set));
    assert(set.fixed_events && set.count == 1 && set.handles[0] == (uintptr_t)tn_pipe_owned(ends[0])->io.hEvent);
    assert(tn_os_pipe_write(ends[1], (uintptr_t)block, 1, -1, 0) == 1);
    assert(WaitForSingleObject((HANDLE)set.handles[0], 1000) == WAIT_OBJECT_0);
    set.count = 0;
    assert(tn_pipeline_probe(&watch, &result, &set));
    block[0] = 0;
    assert(tn_os_pipe_read(ends[0], (uintptr_t)block, sizeof block, 0, 0) == 1 && block[0] == 42);
    assert(tn_os_pipe_read(ends[0], (uintptr_t)block, sizeof block, 0, 0) == TN_OS_PIPE_TIMED_OUT);
    assert(!tn_os_pipe_close(ends[1]));
    assert(WaitForSingleObject((HANDLE)set.handles[0], 1000) == WAIT_OBJECT_0);
    assert(!tn_os_pipe_read(ends[0], (uintptr_t)block, sizeof block, 0, 0));
    assert(!tn_os_pipe_close(ends[0]));

    for (int write = 0; write < 2; ++write) {
        assert(!tn_os_pipeline_pipe((uintptr_t)ends, write));
        if (write) {
            for (int n = 0; n < 8; ++n) {
                int64_t put = tn_os_pipe_write(ends[1], (uintptr_t)block, sizeof block, 0, 0);
                if (put == TN_OS_PIPE_TIMED_OUT) break;
                assert(put == sizeof block);
            }
        } else {
            assert(tn_os_pipe_read(ends[0], (uintptr_t)block, sizeof block, 0, 0) == TN_OS_PIPE_TIMED_OUT);
        }
        assert(tn_pipe_owned(ends[write])->pending);
        int64_t token = tn_cancel_new(1);
        int64_t in = write ? ends[1] : -1, out = write ? -1 : ends[0];
        assert(wait_result(tn_os_pipeline_task(in, out, -1, 1000,
            tn_clock_monotonic_ns() + 2000000, token, 0, 0)) == -9);
        tn_cancel_signal(token);
        assert(wait_result(tn_os_pipeline_task(in, out, -1, 1000, -1, token, 0, 0)) == -10);
        tn_cancel_release(token);
        tn_async_release(tn_os_pipeline_task(in, out, -1, 1000, -1, 0, 0, 0));
        // The peer stays open during close so only CancelIoEx can retire the request.
        assert(!tn_os_pipe_close(ends[write]));
        assert(!tn_os_pipe_close(ends[!write]));
    }
}
#endif

#ifdef __linux__
static void *close_linux_input(void *child) {
    usleep(50000);
    tn_os_child_close_stdin((int64_t)(intptr_t)child);
    return NULL;
}

static void linux_pipeline_exits(const char *path) {
    int ends[2];
    assert(pipe2(ends, O_CLOEXEC) == 0);
    int64_t children[3] = {-1, -1, -1};
    for (int i = 1; i <= 2; ++i) {
        uintptr_t job = launch(path);
        tn_async_run(job);
        children[i] = ((tn_async_io_result *)tn_async_take(job))->value;
        assert(children[i] > 0);
        tn_async_release(job);
    }
    uintptr_t slots = (uintptr_t)children;
    tn_os_child *first = (tn_os_child *)(intptr_t)children[1];
    assert(first->pidfd == -1);
    uintptr_t task = tn_os_pipeline_task(-1, ends[0], -1, 10000,
        tn_clock_monotonic_ns() + 3000000000LL, 0, slots, 3);
    assert(task);
    tn_async_io_leaf *leaf = tn_async_data(task);
    tn_pipeline_watch *watch = leaf->state;
    int fd = first->pidfd;
    int direct = watch->count == 2;
#ifdef TN_DISABLE_PIDFD
    assert(!direct && fd < 0);
#endif
    if (direct) {
        assert(watch->base.wake == -1 && fd >= 3);
        assert(fcntl(fd, F_GETFD) == FD_CLOEXEC);
        // Only the second process can wake this group. No EOF or tick.
        pthread_t thread;
        assert(!pthread_create(&thread, NULL, close_linux_input, (void *)(intptr_t)children[2]));
        assert(wait_result(task) == 1);
        assert(!pthread_join(thread, NULL));
        assert(tn_os_child_poll_c(children[2], 0, 0) == 1);
    } else {
        assert(watch->base.wake > 0);
        tn_async_release(task);
        tn_os_child_close_stdin(children[2]);
    }
    assert(tn_os_child_wait(children[2]) == 0);
    children[2] = -1;

    // Check both a real deadline and the cancellation of a blocked child.
    assert(wait_result(tn_os_pipeline_task(-1, -1, -1, 10000,
        tn_clock_monotonic_ns() + 2000000, 0, slots, 3)) == -9);
    int64_t token = tn_cancel_new(0);
    task = tn_os_pipeline_task(-1, ends[0], -1, 10000, -1, token, slots, 3);
    tn_cancel_signal(token);
    assert(wait_result(task) == -10);
    tn_cancel_release(token);
    tn_async_release(tn_os_pipeline_task(-1, -1, -1, 10000, -1, 0, slots, 3));
    assert(first->pidfd == fd);

    // A failed open on one stage must retain the timer and all usable fds.
    tn_os_child missing = {.pid = -1, .pidfd = -1};
    children[2] = (int64_t)(intptr_t)&missing;
    task = tn_os_pipeline_task(-1, ends[0], -1, 1, -1, 0, slots, 3);
    leaf = tn_async_data(task);
    watch = leaf->state;
    assert(missing.pidfd < 0 && watch->base.wake > 0);
    assert(watch->count == (size_t)(fd >= 0));
    assert(wait_result(task) == 1);
    children[2] = -1;

    // The standalone wait borrows the same fd, or backs off to 16 ms.
    for (int i = 0; i < 6; ++i) {
        task = tn_os_ready_task(TN_PROC_EXIT, children[1], -1, 0);
        leaf = tn_async_data(task);
        tn_proc_watch *single = leaf->state;
        if (fd >= 0) assert(single->handle == fd && single->wake == 0);
        else assert(single->wake > 0 && first->exit_delay_ms == (unsigned)(i < 4 ? 2 << i : 16));
        tn_async_release(task);
    }
    tn_os_child_close_stdin(children[1]);
    assert(tn_os_child_poll_c(children[1], 3000, 0) == 1);
    assert(wait_result(tn_os_ready_task(TN_PROC_EXIT, children[1],
        tn_clock_monotonic_ns() + 1000000000, 0)) == 1);
    assert(tn_os_child_wait(children[1]) == 0);
    if (fd >= 0) assert(fcntl(fd, F_GETFD) == -1 && errno == EBADF);
    children[1] = -1;
    assert(wait_result(tn_os_pipeline_task(-1, -1, -1, 10000,
        tn_clock_monotonic_ns() + 1000000000, 0, slots, 3)) == 1);
    close(ends[0]);
    close(ends[1]);
    printf("Linux process wait: %s\n", direct ? "pidfd" : "adaptive");
}
#endif

static void pipeline_waits(void) {
    for (int signal = 0; signal <= 1; ++signal) {
        int64_t token = tn_cancel_new(signal);
        assert(token);
        uintptr_t task = tn_os_pipeline_task(-1, -1, -1, 16, -1, token, 0, 0);
        tn_cancel_signal(token);
        tn_cancel_release(token);
        assert(wait_result(task) == -10);
    }
    assert(wait_result(tn_os_pipeline_task(-1, -1, -1, 16, 0, 0, 0, 0)) == -9);
    tn_async_release(tn_os_pipeline_task(-1, -1, -1, 16, -1, 0, 0, 0));
#ifdef __linux__
    int ends[2];
    assert(pipe(ends) == 0);
    tn_pipeline_watch p = { .base.wake = INT64_MAX, .ends = { -1, -1, ends[0] } };
    tn_async_io_watch_set set = {0};
    tn_async_io_result result = {0};
    assert(!tn_pipeline_probe(&p, &result, &set));
    assert(set.count == 1 && set.handles[0] == (uintptr_t)ends[0] && !set.write_mask);
    p.ends[0] = ends[1];
    set = (tn_async_io_watch_set){0};
    assert(tn_pipeline_probe(&p, &result, &set));
    assert(set.count == 2 && set.write_mask == 1);
    close(ends[1]);
    p.ends[0] = -1;
    set = (tn_async_io_watch_set){0};
    assert(tn_pipeline_probe(&p, &result, &set)); /* stderr EOF */
    close(ends[0]);
#endif
}

int main(int argc, char **argv) {
    if (argc == 1) {
#ifndef _WIN32
        for (int fd = 3; fd < 512; fd++) {
            if (fcntl(fd, F_GETFD) != -1) return 70;
        }
#endif
        // Wait for the owner to close stdin or terminate the group.
        return getchar() == EOF ? 0 : 71;
    }
    assert(consume(launch(argv[0])) == 0);
#ifdef _WIN32
    overlapped_capture(); // warm up the executor signal and thread pool
    pipeline_exits(argv[0]);
    int handles = count_resources();
    for (int i = 0; i < 16; ++i) overlapped_capture();
    pipeline_exits(argv[0]);
    assert(count_resources() <= handles);
#endif
    int before = count_resources();
#ifdef __linux__
    linux_pipeline_exits(argv[0]);
#endif
    pipeline_waits();
    // Abandon both an outstanding job and an unclaimed completed spawn.
    for (int i = 0; i < 8; i++) {
        tn_async_release(launch(argv[0]));
        uintptr_t task = launch(argv[0]);
        tn_async_run(task);
        tn_async_release(task);
    }
    uintptr_t tasks[32];
    for (int i = 0; i < 32; i++) tasks[i] = launch(argv[0]);
    for (int i = 0; i < 32; i++) {
        int64_t status = consume(tasks[i]);
        if (status != 0) {
            fprintf(stderr, "child %d exited %lld (70 = inherited descriptor)\n",
                    i, (long long)status);
            return 1;
        }
    }
#ifndef _WIN32
    assert(waitpid(-1, NULL, WNOHANG) == -1 && errno == ECHILD);
#endif
    int after = count_resources();
    printf("spawn lifecycle: %d -> %d handles/descriptors\n", before, after);
    assert(after <= before);
    return 0;
}
