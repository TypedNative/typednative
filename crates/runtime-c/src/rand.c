/* OS entropy provider for std.rand. Compiled as its own LLVM runtime fragment. */
#include <stdint.h>
#include <stddef.h>
#if defined(_WIN32)
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <bcrypt.h>
#elif defined(__linux__)
#include <errno.h>
#include <sys/random.h>
#elif defined(__APPLE__) || defined(__unix__)
#include <errno.h>
#include <fcntl.h>
#include <unistd.h>
#endif

void tn_gc_blocking_call(void (*fn)(void *), void *arg);

typedef struct {
    uint8_t *data;
    size_t length;
    int32_t status;
} tn_rand_request;

static void tn_rand_read(void *arg) {
    tn_rand_request *request = arg;
    uint8_t *out = request->data;
    size_t left = request->length;
#if defined(_WIN32)
    while (left) {
        ULONG count = left > 65536 ? 65536 : (ULONG)left;
        if (BCryptGenRandom(NULL, out, count, BCRYPT_USE_SYSTEM_PREFERRED_RNG) != 0)
            return;
        out += count;
        left -= count;
    }
#elif defined(__linux__) || defined(__APPLE__) || defined(__unix__)
#ifndef __linux__
    int flags = O_RDONLY;
#ifdef O_CLOEXEC
    flags |= O_CLOEXEC;
#endif
    int fd;
    do { fd = open("/dev/urandom", flags); } while (fd < 0 && errno == EINTR);
    if (fd < 0) return;
#endif
    while (left) {
        size_t count = left > 65536 ? 65536 : left;
#ifdef __linux__
        ssize_t n = getrandom(out, count, 0);
#else
        ssize_t n = read(fd, out, count);
#endif
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) break;
        out += n;
        left -= (size_t)n;
    }
#ifndef __linux__
    close(fd);
#endif
#endif
    if (!left) request->status = 0;
}

int32_t tn_rand_fill(uint8_t *out, size_t length) {
    if (!length) return 0;
    tn_rand_request request = {out, length, -1};
    tn_gc_blocking_call(tn_rand_read, &request);
    return request.status;
}
