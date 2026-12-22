/* Only the parent endpoints of async captures use overlapped I/O. The
 * corresponding child endpoints are ordinary synchronous handles. Windows
 * kernel handles fit in 32 bits; the private tag keeps the owner distinct
 * from them and from the negative closed sentinel. */
#define TN_PIPE_OWNER_TAG INT64_C(0x4000000000000000)
typedef struct {
    HANDLE pipe;
    OVERLAPPED io;
    DWORD pending;
    unsigned char bytes[32768];
} tn_pipe_owner;

static tn_pipe_owner *tn_pipe_owned(int64_t h) {
    return h >= TN_PIPE_OWNER_TAG ? (tn_pipe_owner *)(uintptr_t)(h - TN_PIPE_OWNER_TAG) : NULL;
}

static int64_t tn_pipe_owner_close(tn_pipe_owner *p) {
    if (p->pending) {
        /* Completion can win the race with CancelIoEx. Both paths must
         * retire the request before freeing its buffer or event. */
        DWORD ignored;
        CancelIoEx(p->pipe, &p->io);
        TN_GC_BLOCKING((void)GetOverlappedResult(p->pipe, &p->io, &ignored, TRUE));
    }
    CloseHandle(p->io.hEvent);
    BOOL ok = CloseHandle(p->pipe);
    DWORD error = ok ? 0 : GetLastError();
    free(p);
    return ok ? 0 : tn_os_pipe_win_error(error);
}

int64_t tn_os_pipeline_pipe(uint64_t dest, int64_t parent_writes) {
    static volatile LONG serial;
    wchar_t name[96];
    tn_os_ok();
    swprintf(name, 96, L"\\\\.\\pipe\\tn-capture-%lu-%lu", GetCurrentProcessId(),
             (DWORD)InterlockedIncrement(&serial));
    DWORD access = parent_writes ? PIPE_ACCESS_OUTBOUND : PIPE_ACCESS_INBOUND;
    HANDLE server = CreateNamedPipeW(name,
        access | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
        PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
        1, 65536, 65536, 0, NULL);
    if (server == INVALID_HANDLE_VALUE) return tn_os_pipe_win_error(GetLastError());
    HANDLE client = CreateFileW(name, parent_writes ? GENERIC_READ : GENERIC_WRITE,
        0, NULL, OPEN_EXISTING, SECURITY_SQOS_PRESENT | SECURITY_ANONYMOUS, NULL);
    if (client == INVALID_HANDLE_VALUE) {
        DWORD error = GetLastError();
        CloseHandle(server);
        return tn_os_pipe_win_error(error);
    }
    tn_pipe_owner *p = malloc(sizeof *p);
    HANDLE event = p ? CreateEventW(NULL, TRUE, FALSE, NULL) : NULL;
    if (!event) {
        DWORD error = p ? GetLastError() : ERROR_NOT_ENOUGH_MEMORY;
        free(p);
        CloseHandle(client);
        CloseHandle(server);
        return tn_os_pipe_win_error(error);
    }
    p->pipe = server;
    p->pending = 0;
    p->io.hEvent = event;
    int64_t *ends = (int64_t *)(uintptr_t)dest;
    ends[parent_writes ? 1 : 0] = TN_PIPE_OWNER_TAG + (int64_t)(uintptr_t)p;
    ends[parent_writes ? 0 : 1] = (int64_t)(intptr_t)client;
    return 0;
}

/* The pump retries an unfinished operation with the same slice length and
 * offset. No pointer into a TypedNative array survives a suspension. */
static int64_t tn_pipe_transfer(tn_pipe_owner *p, void *buf, uint64_t len, int writing) {
    DWORD count = 0;
    DWORD size = len < sizeof p->bytes ? (DWORD)len : (DWORD)sizeof p->bytes;
    BOOL ok;
    if (p->pending) {
        if (p->pending != size) return tn_os_pipe_win_error(ERROR_INVALID_PARAMETER);
        ok = GetOverlappedResult(p->pipe, &p->io, &count, FALSE);
        if (!ok && GetLastError() == ERROR_IO_INCOMPLETE) return TN_OS_PIPE_TIMED_OUT;
        p->pending = 0;
    } else {
        HANDLE event = p->io.hEvent;
        memset(&p->io, 0, sizeof p->io);
        p->io.hEvent = event;
        ResetEvent(event);
        if (writing) {
            memcpy(p->bytes, buf, size);
            ok = WriteFile(p->pipe, p->bytes, size, &count, &p->io);
        } else {
            ok = ReadFile(p->pipe, p->bytes, size, &count, &p->io);
        }
        if (!ok && GetLastError() == ERROR_IO_PENDING) {
            p->pending = size;
            return TN_OS_PIPE_TIMED_OUT;
        }
    }
    if (!ok) {
        DWORD error = GetLastError();
        if (!writing && error == ERROR_BROKEN_PIPE) return 0;
        if (writing && error == ERROR_NO_DATA) error = ERROR_BROKEN_PIPE;
        return tn_os_pipe_win_error(error);
    }
    if (!writing) memcpy(buf, p->bytes, count);
    return count;
}
