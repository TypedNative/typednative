//! Phase 51 I7 (design OS-D15, spec section 2.17): the runtime's process layer, executed against a
//! real child.
//!
//! A small C helper program is the child (`exit`, `args`, `cat`, `env`, `pwd`, `spew`, `sleep`), so
//! the test depends on no tool of the host. The driver, compiled with the shared runtime, spawns it
//! through `tn_os_process_spawn` and checks exit codes, argument fidelity, the three stdio modes, the
//! environment and working directory, the concurrent bounded collection of stdout and stderr (a
//! child that fills both pipes must not deadlock), `kill`, `detach`, a write to a gone child, and the
//! finish-obligation abort. Windows and POSIX run the same driver; only the encoded status of a
//! killed child differs.
//!
//! Skipped when `clang` is not on `PATH`, like the repository's other runtime tests.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use test_support::scratch::Scratch;

fn clang_available() -> bool {
    Command::new("clang")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn repo_root() -> PathBuf {
    match std::env::var_os("TN_TEST_REPO_ROOT") {
        Some(root) => PathBuf::from(root),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(".."),
    }
}

const CHILD: &str = r##"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#include <windows.h>
#else
#include <unistd.h>
#include <fcntl.h>
#include <signal.h>
#include <sys/types.h>
#endif

#ifdef _WIN32
static const char* self_exe(void) {
    static char b[1024];
    GetModuleFileNameA(NULL, b, sizeof(b));
    return b;
}
/* Starts `sleep 60` as a descendant; `inherit_std` lets it hold this process's standard streams. */
static int spawn_sleeper(int inherit_std, long* pid) {
    char cmd[1200];
    STARTUPINFOA si;
    PROCESS_INFORMATION pi;
    snprintf(cmd, sizeof(cmd), "\"%s\" sleep 60", self_exe());
    memset(&si, 0, sizeof(si));
    si.cb = sizeof(si);
    memset(&pi, 0, sizeof(pi));
    if (!CreateProcessA(NULL, cmd, NULL, NULL, inherit_std ? TRUE : FALSE, 0, NULL, NULL, &si, &pi)) return 0;
    *pid = (long)pi.dwProcessId;
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return 1;
}
static int is_alive(long pid) {
    HANDLE h = OpenProcess(SYNCHRONIZE, FALSE, (DWORD)pid);
    DWORD w;
    if (!h) return 0;
    w = WaitForSingleObject(h, 0);
    CloseHandle(h);
    return w == WAIT_TIMEOUT;
}
static void kill_pid(long pid) {
    HANDLE h = OpenProcess(PROCESS_TERMINATE, FALSE, (DWORD)pid);
    if (h) { TerminateProcess(h, 1); CloseHandle(h); }
}
#else
static const char* g_self;
static int spawn_sleeper(int inherit_std, long* pid) {
    pid_t p = fork();
    if (p < 0) return 0;
    if (p == 0) {
        if (!inherit_std) {
            int fd = open("/dev/null", O_RDWR);
            if (fd >= 0) { dup2(fd, 0); dup2(fd, 1); dup2(fd, 2); }
        }
        execl(g_self, g_self, "sleep", "60", (char*)0);
        _exit(127);
    }
    *pid = (long)p;
    return 1;
}
/* A zombie is not alive: its process group was ended and only the reaping is outstanding. */
static int is_alive(long pid) {
    char path[64];
    FILE* f;
    snprintf(path, sizeof(path), "/proc/%ld/stat", pid);
    f = fopen(path, "r");
    if (f) {
        char buf[512];
        size_t n = fread(buf, 1, sizeof(buf) - 1, f);
        char* r;
        fclose(f);
        buf[n] = 0;
        r = strrchr(buf, ')');
        return !(r && r[1] == ' ' && r[2] == 'Z');
    }
    return kill((pid_t)pid, 0) == 0;
}
static void kill_pid(long pid) { kill((pid_t)pid, SIGKILL); }
#endif

int main(int argc, char** argv) {
    const char* m;
    int i;
    if (argc < 2) return 2;
#ifndef _WIN32
    g_self = argv[0];
#endif
    m = argv[1];
    if (!strcmp(m, "exit")) return atoi(argv[2]);
    if (!strcmp(m, "tree") || !strcmp(m, "tree-sleep") || !strcmp(m, "tree-pipe")) {
        long pid = 0;
        if (!spawn_sleeper(!strcmp(m, "tree-pipe"), &pid)) return 5;
        printf("%ld\n", pid);
        fflush(stdout);
        if (!strcmp(m, "tree-sleep")) {
#ifdef _WIN32
            Sleep(60000);
#else
            sleep(60);
#endif
        }
        return 0;
    }
    if (!strcmp(m, "alive")) {
        puts(is_alive(atol(argv[2])) ? "alive" : "dead");
        return 0;
    }
    if (!strcmp(m, "kill")) {
        kill_pid(atol(argv[2]));
        return 0;
    }
    if (!strcmp(m, "stdinstate")) {
#ifdef _WIN32
        HANDLE h = GetStdHandle(STD_INPUT_HANDLE);
        printf("%s\n", (h == 0 || h == INVALID_HANDLE_VALUE) ? "closed" : "open");
#else
        printf("%s\n", fcntl(0, F_GETFD) == -1 ? "closed" : "open");
#endif
        return 0;
    }
    if (!strcmp(m, "args")) {
        printf("%d\n", argc - 2);
        for (i = 2; i < argc; i++) printf("[%s]\n", argv[i]);
        return 0;
    }
    if (!strcmp(m, "cat")) {
        int c;
        while ((c = getchar()) != EOF) putchar(c);
        return 0;
    }
    if (!strcmp(m, "env")) {
        const char* v = getenv(argv[2]);
        printf("%s\n", v ? v : "(unset)");
        return 0;
    }
    if (!strcmp(m, "pwd")) {
        char b[4096];
#ifdef _WIN32
        GetCurrentDirectoryA(sizeof(b), b);
#else
        if (!getcwd(b, sizeof(b))) return 3;
#endif
        printf("%s\n", b);
        return 0;
    }
    if (!strcmp(m, "spew")) {
        long n = atol(argv[2]);
        const char* which = argv[3];
        char chunk[1000];
        long done = 0;
        int to_out = strcmp(which, "err") != 0;
        int to_err = strcmp(which, "out") != 0;
        memset(chunk, 'o', sizeof(chunk));
        while (done < n) {
            long take = n - done < (long)sizeof(chunk) ? n - done : (long)sizeof(chunk);
            if (to_out) { fwrite(chunk, 1, (size_t)take, stdout); fflush(stdout); }
            if (to_err) { memset(chunk, 'e', sizeof(chunk)); fwrite(chunk, 1, (size_t)take, stderr); fflush(stderr); memset(chunk, 'o', sizeof(chunk)); }
            done += take;
        }
        return 0;
    }
    if (!strcmp(m, "sleep")) {
#ifdef _WIN32
        Sleep((DWORD)(atoi(argv[2]) * 1000));
#else
        sleep((unsigned)atoi(argv[2]));
#endif
        return 0;
    }
    if (!strcmp(m, "say-sleep")) {
        fputs("partial", stdout);
        fflush(stdout);
#ifdef _WIN32
        Sleep((DWORD)(atoi(argv[2]) * 1000));
#else
        sleep((unsigned)atoi(argv[2]));
#endif
        return 0;
    }
    return 4;
}
"##;

const DRIVER: &str = r##"
#include <time.h>
#ifdef _WIN32
#include <windows.h>
#include <io.h>
#else
#include <unistd.h>
#endif

#define M_IN(m) ((uint64_t)(m))
#define M_OUT(m) ((uint64_t)(m) << 2)
#define M_ERR(m) ((uint64_t)(m) << 4)
#define M_GROUP ((uint64_t)128)
#define DISCARD_ALL (M_IN(2) | M_OUT(2) | M_ERR(2))
#define PIPE_ALL (M_IN(1) | M_OUT(1) | M_ERR(1))

static const char* helper;
/* Handles of files the next `go` gives the child as its streams; -1 means none. */
static int64_t file_in = -1, file_out = -1, file_err = -1;

static size_t pk(unsigned char* b, size_t at, const char* s) {
    size_t n = strlen(s);
    b[at] = (unsigned char)(n & 255);
    b[at + 1] = (unsigned char)((n >> 8) & 255);
    b[at + 2] = (unsigned char)((n >> 16) & 255);
    b[at + 3] = (unsigned char)((n >> 24) & 255);
    memcpy(b + at + 4, s, n);
    return at + 4 + n;
}

/* Spawns the helper with up to six arguments after its own name, optional `NAME`/`VALUE` env pairs. */
static int64_t go(const char* a1, const char* a2, const char* a3, const char* a4, const char* a5,
                  const char* const* env, int nenv, const char* cwd, uint64_t flags) {
    static unsigned char args[8192], envb[4096];
    size_t an = 0, en = 0;
    int i;
    const char* all[5];
    all[0] = a1; all[1] = a2; all[2] = a3; all[3] = a4; all[4] = a5;
    for (i = 0; i < 5; i++) if (all[i]) an = pk(args, an, all[i]);
    /* `env` holds NAME/VALUE pairs; a null VALUE removes the variable (value count 0xFFFFFFFF). */
    for (i = 0; i + 1 < nenv + 1 && i < nenv; i += 2) {
        en = pk(envb, en, env[i]);
        if (env[i + 1]) {
            en = pk(envb, en, env[i + 1]);
        } else {
            envb[en] = 0xFF; envb[en + 1] = 0xFF; envb[en + 2] = 0xFF; envb[en + 3] = 0xFF;
            en += 4;
        }
    }
    return tn_os_process_spawn((uint64_t)(uintptr_t)helper, (uint64_t)strlen(helper),
                       (uint64_t)(uintptr_t)args, (uint64_t)an,
                       (uint64_t)(uintptr_t)envb, (uint64_t)en,
                       (uint64_t)(uintptr_t)(cwd ? cwd : ""), cwd ? (uint64_t)strlen(cwd) : 0, flags, file_in, file_out, file_err);
}

/* Reads a piped stream to the end into `out` (NUL terminated); returns the byte count. */
static long drain(int64_t child, int which, char* out, size_t cap) {
    size_t at = 0;
    for (;;) {
        int64_t r;
        if (at + 1 >= cap) break;
        r = tn_os_child_read(child, (uint64_t)which, (uint64_t)(uintptr_t)(out + at), (uint64_t)(cap - 1 - at));
        if (r <= 0) break;
        at += (size_t)r;
    }
    out[at] = 0;
    return (long)at;
}

/* The text with newlines shown as `|`, so one line holds a whole stream. */
static void show(const char* label, const char* text) {
    printf("%s=", label);
    for (; *text; text++) {
        if (*text == '\n') putchar('|');
        else if (*text == '\r') { }
        else putchar(*text);
    }
    printf("\n");
}

static void pause_ms(int ms) {
#ifdef _WIN32
    Sleep((DWORD)ms);
#else
    usleep((useconds_t)ms * 1000);
#endif
}


/* A thread that sets a cancellation token after a delay. */
static int64_t sig_token;
static int sig_delay;
#ifdef _WIN32
typedef HANDLE sig_handle;
static DWORD WINAPI sig_main(LPVOID p) { (void)p; pause_ms(sig_delay); tn_cancel_signal(sig_token); return 0; }
static sig_handle sig_start(int64_t token, int delay) {
    sig_token = token; sig_delay = delay;
    return CreateThread(0, 0, sig_main, 0, 0, 0);
}
static void sig_join(sig_handle h) { WaitForSingleObject(h, INFINITE); CloseHandle(h); }
#else
typedef pthread_t sig_handle;
static void* sig_main(void* p) { (void)p; pause_ms(sig_delay); tn_cancel_signal(sig_token); return 0; }
static sig_handle sig_start(int64_t token, int delay) {
    pthread_t t;
    sig_token = token; sig_delay = delay;
    pthread_create(&t, 0, sig_main, 0);
    return t;
}
static void sig_join(sig_handle h) { pthread_join(h, 0); }
#endif

/* A sleeping child polled with a token another thread sets after 300 ms. */
static void wake_case(const char* label, int wake) {
    int64_t c = go("sleep", "60", 0, 0, 0, 0, 0, 0, DISCARD_ALL);
    int64_t tok = tn_cancel_new(wake);
    sig_handle h = sig_start(tok, 300);
    int64_t began = tn_clock_monotonic_ns();
    int64_t r = tn_os_child_poll_c(c, -1, tok);
    int64_t took = (tn_clock_monotonic_ns() - began) / 1000000;
    sig_join(h);
    printf("%s=%lld fast=%d\n", label, (long long)r, took < 30000);
    tn_os_child_kill(c);
    tn_cancel_release(tok);
}

/* A capture of a child that wrote 7 bytes and sleeps, ended by a token set after 300 ms. */
static void collect_case(const char* label, int wake) {
    int64_t c = go("say-sleep", "60", 0, 0, 0, 0, 0, 0, M_IN(2) | M_OUT(1) | M_ERR(1));
    int64_t tok = tn_cancel_new(wake);
    sig_handle h = sig_start(tok, 300);
    int64_t began = tn_clock_monotonic_ns();
    int64_t mask = tn_os_child_collect_c(c, 0, 0, 3, -1, tok);
    int64_t took = (tn_clock_monotonic_ns() - began) / 1000000;
    int64_t w;
    sig_join(h);
    printf("%s=%lld out=%lld fast=%d\n", label, (long long)mask, (long long)tn_os_child_captured_len(c, 1), took < 30000);
    w = tn_os_child_wait(c);
    printf("%s_stopped=%d\n", label, w != 0 && w != 60);
    tn_cancel_release(tok);
}

/* Runs `alive PID` or `kill PID` in a throw-away child and reports whether the answer was `alive`. */
static int helper_alive(long pid) {
    char arg[32], out[64];
    int64_t c;
    snprintf(arg, sizeof(arg), "%ld", pid);
    c = go("alive", arg, 0, 0, 0, 0, 0, 0, M_IN(2) | M_OUT(1) | M_ERR(2));
    if (c < 0) return -1;
    drain(c, 1, out, sizeof(out));
    tn_os_child_wait(c);
    return strstr(out, "alive") != 0;
}
static void helper_kill(long pid) {
    char arg[32];
    int64_t c;
    snprintf(arg, sizeof(arg), "%ld", pid);
    c = go("kill", arg, 0, 0, 0, 0, 0, 0, DISCARD_ALL);
    if (c >= 0) tn_os_child_wait(c);
}
/* True when the process ended within `ms` (its group may need a moment to be torn down). */
static int dead_within(long pid, int ms) {
    int waited = 0;
    while (waited <= ms) {
        if (!helper_alive(pid)) return 1;
        pause_ms(100);
        waited += 100;
    }
    return 0;
}
/* The first line of a piped stream, read byte by byte so a child that keeps running is not waited for. */
static long read_pid(int64_t child) {
    char line[32];
    size_t at = 0;
    while (at + 1 < sizeof(line)) {
        char ch;
        int64_t r = tn_os_child_read(child, 1, (uint64_t)(uintptr_t)&ch, 1);
        if (r <= 0 || ch == '\n') break;
        line[at++] = ch;
    }
    line[at] = 0;
    return atol(line);
}

int main(void) {
    char marker = 0;
    char text[4096];
    const char* dir = getenv("TN_OS_DIR");
    int64_t c, w;
    helper = getenv("TN_CHILD");
    tn_gc_init(&marker);

    /* exit codes */
    c = go("exit", "7", 0, 0, 0, 0, 0, 0, DISCARD_ALL);
    w = c < 0 ? c : tn_os_child_wait(c);
    printf("exit7=%lld\n", (long long)w);
    c = go("exit", "0", 0, 0, 0, 0, 0, 0, DISCARD_ALL);
    w = c < 0 ? c : tn_os_child_wait(c);
    printf("exit0=%lld\n", (long long)w);

    /* file-backed streams: the child reads its input from one file and writes to another; the
       parent's files stay open and usable; a later configuration is independent. */
    {
        char in_path[1024], out_path[1024], err_path[1024];
        FILE *fi, *fo, *fe;
        char got[256];
        size_t gn;
        snprintf(in_path, sizeof in_path, "%s/stdio_in.txt", dir);
        snprintf(out_path, sizeof out_path, "%s/stdio_out.txt", dir);
        snprintf(err_path, sizeof err_path, "%s/stdio_err.txt", dir);
        fi = fopen(in_path, "wb"); fputs("from-a-file", fi); fclose(fi);
        fi = fopen(in_path, "rb");
        fo = fopen(out_path, "wb");
        fe = fopen(err_path, "wb");
#ifdef _WIN32
        file_in = (int64_t)(intptr_t)_get_osfhandle(_fileno(fi));
        file_out = (int64_t)(intptr_t)_get_osfhandle(_fileno(fo));
        file_err = (int64_t)(intptr_t)_get_osfhandle(_fileno(fe));
#else
        file_in = fileno(fi); file_out = fileno(fo); file_err = fileno(fe);
#endif
        c = go("cat", 0, 0, 0, 0, 0, 0, 0, 0);
        file_in = file_out = file_err = -1;
        w = c < 0 ? c : tn_os_child_wait(c);
        printf("file_status=%lld\n", (long long)w);
        /* the parent's handles are still its own: write more through them */
        fputs("+parent", fo);
        fclose(fi); fclose(fo); fclose(fe);
        fo = fopen(out_path, "rb");
        gn = fread(got, 1, sizeof got - 1, fo);
        got[gn] = 0;
        fclose(fo);
        printf("file_out=%s|\n", got);
        fe = fopen(err_path, "rb");
        gn = fread(got, 1, sizeof got - 1, fe);
        fclose(fe);
        printf("file_err_len=%zu\n", gn);
    }

    /* a program that does not exist, an empty one, a NUL */
    {
        const char* missing = "tn-definitely-not-a-program-0123";
        int64_t r = tn_os_process_spawn((uint64_t)(uintptr_t)missing, (uint64_t)strlen(missing), 0, 0, 0, 0, 0, 0, DISCARD_ALL, -1, -1, -1);
        int64_t e = tn_os_process_spawn((uint64_t)(uintptr_t)"", 0, 0, 0, 0, 0, 0, 0, DISCARD_ALL, -1, -1, -1);
        printf("missing=%lld empty=%lld\n", (long long)r, (long long)e);
    }

    /* arguments survive spaces, quotes, an empty one and a trailing backslash */
    c = go("args", "a b", "\"q\"", "", "back\\slash\\", 0, 0, 0, M_IN(2) | M_OUT(1) | M_ERR(2));
    drain(c, 1, text, sizeof(text));
    printf("args_status=%lld\n", (long long)tn_os_child_wait(c));
    show("args", text);

    /* stdin pipe in, stdout pipe out */
    c = go("cat", 0, 0, 0, 0, 0, 0, 0, M_IN(1) | M_OUT(1) | M_ERR(2));
    printf("cat_write=%lld\n", (long long)tn_os_child_write(c, (uint64_t)(uintptr_t)"hello", 5));
    tn_os_child_close_stdin(c);
    drain(c, 1, text, sizeof(text));
    show("cat", text);
    printf("cat_status=%lld\n", (long long)tn_os_child_wait(c));

    /* reading a stream that is not piped */
    c = go("exit", "0", 0, 0, 0, 0, 0, 0, DISCARD_ALL);
    printf("read_unpiped=%lld write_unpiped=%lld\n",
           (long long)tn_os_child_read(c, 1, (uint64_t)(uintptr_t)text, 8),
           (long long)tn_os_child_write(c, (uint64_t)(uintptr_t)text, 1));
    tn_os_child_wait(c);

    /* environment: an override, and a cleared one */
    {
        const char* over[2] = {"TN_PROBE", "from-parent-override"};
        c = go("env", "TN_PROBE", 0, 0, 0, over, 2, 0, M_IN(2) | M_OUT(1) | M_ERR(2));
        drain(c, 1, text, sizeof(text));
        tn_os_child_wait(c);
        show("env_set", text);
        c = go("env", "TN_CHILD", 0, 0, 0, over, 2, 0, M_IN(2) | M_OUT(1) | M_ERR(2) | 64);
        drain(c, 1, text, sizeof(text));
        tn_os_child_wait(c);
        show("env_cleared", text);
        c = go("env", "TN_CHILD", 0, 0, 0, 0, 0, 0, M_IN(2) | M_OUT(1) | M_ERR(2));
        drain(c, 1, text, sizeof(text));
        tn_os_child_wait(c);
        printf("env_inherited=%d\n", text[0] != '(');
    }

    /* working directory */
    c = go("pwd", 0, 0, 0, 0, 0, 0, dir, M_IN(2) | M_OUT(1) | M_ERR(2));
    drain(c, 1, text, sizeof(text));
    tn_os_child_wait(c);
    show("cwd", text);
    c = go("pwd", 0, 0, 0, 0, 0, 0, "tn-no-such-directory-0123", DISCARD_ALL);
    printf("cwd_missing=%lld\n", (long long)c);
    if (c >= 0) tn_os_child_wait(c);

    /* both streams fill their pipes: collected concurrently, no deadlock */
    c = go("spew", "300000", "both", 0, 0, 0, 0, 0, M_IN(2) | M_OUT(1) | M_ERR(1));
    {
        int64_t mask = tn_os_child_collect(c, 0, 0, 3);
        printf("collect=%lld out=%lld err=%lld\n", (long long)mask,
               (long long)tn_os_child_captured_len(c, 1), (long long)tn_os_child_captured_len(c, 2));
        {
            char first[2] = {0, 0};
            char second[2] = {0, 0};
            tn_os_child_captured_copy(c, 1, (uint64_t)(uintptr_t)first, 1);
            tn_os_child_captured_copy(c, 2, (uint64_t)(uintptr_t)second, 1);
            printf("collect_bytes=%s%s\n", first, second);
        }
        printf("collect_status=%lld\n", (long long)tn_os_child_wait(c));
    }

    /* a limit: the child is stopped and the bytes up to the bound are kept */
    c = go("spew", "2000000", "out", 0, 0, 0, 0, 0, M_IN(2) | M_OUT(1) | M_ERR(1));
    {
        int64_t mask = tn_os_child_collect(c, 1000, 0, 2);
        printf("limit=%lld out=%lld err=%lld\n", (long long)mask,
               (long long)tn_os_child_captured_len(c, 1), (long long)tn_os_child_captured_len(c, 2));
        w = tn_os_child_wait(c);
        printf("limit_stopped=%d\n", w != 0);
    }

    /* force_stop of a child that would run for a long time */
    c = go("sleep", "60", 0, 0, 0, 0, 0, 0, DISCARD_ALL);
    w = tn_os_child_kill(c);
    printf("killed=%d\n", w != 0 && w != 60);

    /* deadlines: poll answers 0 for a running child, 1 for one that has ended, and never reaps it */
    c = go("sleep", "60", 0, 0, 0, 0, 0, 0, DISCARD_ALL);
    {
        int64_t first = tn_os_child_poll(c, 150);
        int64_t again = tn_os_child_poll(c, 0);
        printf("poll_running=%lld again=%lld\n", (long long)first, (long long)again);
        w = tn_os_child_kill(c);
        printf("poll_then_killed=%d\n", w != 0 && w != 60);
    }
    c = go("exit", "0", 0, 0, 0, 0, 0, 0, DISCARD_ALL);
    pause_ms(400);
    {
        int64_t ended = tn_os_child_poll(c, 0);
        int64_t twice = tn_os_child_poll(c, 5000);
        printf("poll_ended=%lld twice=%lld wait_after=%lld\n", (long long)ended, (long long)twice, (long long)tn_os_child_wait(c));
    }
    c = go("sleep", "1", 0, 0, 0, 0, 0, 0, DISCARD_ALL);
    {
        int64_t ready = tn_os_child_poll(c, 20000);
        printf("poll_generous=%lld wait=%lld\n", (long long)ready, (long long)tn_os_child_wait(c));
    }

    /* a capture with a deadline: the child still running is stopped, the prefix kept */
    c = go("say-sleep", "60", 0, 0, 0, 0, 0, 0, M_IN(2) | M_OUT(1) | M_ERR(1));
    {
        int64_t began = tn_clock_monotonic_ns();
        int64_t mask = tn_os_child_collect_until(c, 0, 0, 3, 400);
        int64_t took = (tn_clock_monotonic_ns() - began) / 1000000;
        printf("timeout_mask=%lld out=%lld fast=%d\n", (long long)mask,
               (long long)tn_os_child_captured_len(c, 1), took < 30000);
        w = tn_os_child_wait(c);
        printf("timeout_stopped=%d\n", w != 0 && w != 60);
    }
    /* a generous deadline changes nothing, and a deadline of zero on a finished run still reports it */
    c = go("spew", "1000", "out", 0, 0, 0, 0, 0, M_IN(2) | M_OUT(1) | M_ERR(1));
    {
        int64_t mask = tn_os_child_collect_until(c, 0, 0, 3, 60000);
        printf("deadline_met=%lld out=%lld wait=%lld\n", (long long)mask,
               (long long)tn_os_child_captured_len(c, 1), (long long)tn_os_child_wait(c));
    }

    /* cancellation tokens (section 2.23): the flag, a set token seen by poll, an ended child winning,
       and a token set from another thread waking a poll and a capture, polled and signaled */
    {
        int64_t a = tn_cancel_new(0);
        int64_t before = tn_cancel_is_set(a);
        int64_t b;
        tn_cancel_signal(a);
        tn_cancel_signal(a);
        b = tn_cancel_clone(a);
        tn_cancel_release(a);
        printf("cancel_flag=%lld %lld\n", (long long)before, (long long)tn_cancel_is_set(b));
        tn_cancel_release(b);
    }
    c = go("sleep", "60", 0, 0, 0, 0, 0, 0, DISCARD_ALL);
    {
        int64_t tok = tn_cancel_new(1);
        tn_cancel_signal(tok);
        printf("cancel_preset=%lld\n", (long long)tn_os_child_poll_c(c, -1, tok));
        tn_os_child_kill(c);
        tn_cancel_release(tok);
    }
    c = go("exit", "0", 0, 0, 0, 0, 0, 0, DISCARD_ALL);
    pause_ms(400);
    {
        int64_t tok = tn_cancel_new(0);
        tn_cancel_signal(tok);
        printf("cancel_ended_wins=%lld\n", (long long)tn_os_child_poll_c(c, 5000, tok));
        tn_os_child_wait(c);
        tn_cancel_release(tok);
    }
    wake_case("cancel_wake_polled", 0);
    wake_case("cancel_wake_signaled", 1);
    collect_case("cancel_collect_polled", 0);
    collect_case("cancel_collect_signaled", 1);

    /* detach: the child keeps running and the handle is released */
    c = go("sleep", "1", 0, 0, 0, 0, 0, 0, DISCARD_ALL);
    printf("detach=%lld\n", (long long)tn_os_child_detach(c));

    /* a write to a child that has gone is an error, never a fatal signal */
    c = go("exit", "0", 0, 0, 0, 0, 0, 0, M_IN(1) | M_OUT(2) | M_ERR(2));
    pause_ms(400);
    {
        int64_t first = tn_os_child_write(c, (uint64_t)(uintptr_t)"x", 1);
        int64_t second = tn_os_child_write(c, (uint64_t)(uintptr_t)"x", 1);
        printf("write_gone=%d\n", first < 0 || second < 0);
    }
    tn_os_child_wait(c);

    /* an environment entry removes a variable, also one set earlier in the same list */
    {
        const char* rm[2] = {"TN_CHILD", 0};
        const char* set_then_rm[4] = {"TN_PROBE", "x", "TN_PROBE", 0};
        c = go("env", "TN_CHILD", 0, 0, 0, rm, 2, 0, M_IN(2) | M_OUT(1) | M_ERR(2));
        drain(c, 1, text, sizeof(text));
        tn_os_child_wait(c);
        show("env_removed", text);
        c = go("env", "TN_PROBE", 0, 0, 0, set_then_rm, 4, 0, M_IN(2) | M_OUT(1) | M_ERR(2));
        drain(c, 1, text, sizeof(text));
        tn_os_child_wait(c);
        show("env_set_removed", text);
    }

    /* a closed stream: the child is given no handle for it */
    c = go("exit", "0", 0, 0, 0, 0, 0, 0, M_IN(3) | M_OUT(3) | M_ERR(3));
    printf("closed_all=%lld\n", c < 0 ? (long long)c : (long long)tn_os_child_wait(c));
    c = go("stdinstate", 0, 0, 0, 0, 0, 0, 0, M_IN(3) | M_OUT(1) | M_ERR(2));
    drain(c, 1, text, sizeof(text));
    tn_os_child_wait(c);
    show("stdin_closed", text);
    c = go("stdinstate", 0, 0, 0, 0, 0, 0, 0, M_IN(2) | M_OUT(1) | M_ERR(2));
    drain(c, 1, text, sizeof(text));
    tn_os_child_wait(c);
    show("stdin_discarded", text);

    /* terminate ends the child but leaves the record for `wait` */
    c = go("sleep", "60", 0, 0, 0, 0, 0, 0, DISCARD_ALL);
    printf("terminate=%lld\n", (long long)tn_os_child_terminate(c));
    w = tn_os_child_wait(c);
    printf("terminated=%d\n", w != 0 && w != 60);


    /* ManagedGroup: the descendants of the child are part of its lifetime. */
    {
        long grand = 0;
        /* IsolatedChild: a descendant outlives the waited child. */
        c = go("tree", 0, 0, 0, 0, 0, 0, 0, M_IN(2) | M_OUT(1) | M_ERR(2));
        grand = read_pid(c);
        tn_os_child_wait(c);
        printf("isolated_leaves_descendant=%d\n", helper_alive(grand));
        helper_kill(grand);
        /* ManagedGroup: `wait` tears the group down after the direct child is reaped. */
        c = go("tree", 0, 0, 0, 0, 0, 0, 0, M_IN(2) | M_OUT(1) | M_ERR(2) | M_GROUP);
        grand = read_pid(c);
        tn_os_child_wait(c);
        printf("managed_wait_ends_descendant=%d\n", dead_within(grand, 4000));
        helper_kill(grand);
        /* force_stop: the isolated child dies alone, the managed one takes its descendant with it. */
        c = go("tree-sleep", 0, 0, 0, 0, 0, 0, 0, M_IN(2) | M_OUT(1) | M_ERR(2));
        grand = read_pid(c);
        tn_os_child_kill(c);
        printf("isolated_stop_leaves_descendant=%d\n", helper_alive(grand));
        helper_kill(grand);
        c = go("tree-sleep", 0, 0, 0, 0, 0, 0, 0, M_IN(2) | M_OUT(1) | M_ERR(2) | M_GROUP);
        grand = read_pid(c);
        tn_os_child_kill(c);
        printf("managed_stop_ends_descendant=%d\n", dead_within(grand, 4000));
        helper_kill(grand);
        /* A descendant that holds the captured streams open must not keep `collect` waiting. */
        {
            time_t started = time(NULL);
            int64_t mask;
            c = go("tree-pipe", 0, 0, 0, 0, 0, 0, 0, M_IN(2) | M_OUT(1) | M_ERR(1) | M_GROUP);
            mask = tn_os_child_collect(c, 0, 0, 3);
            printf("managed_collect=%lld fast=%d got_pid=%d\n", (long long)mask, (long)(time(NULL) - started) < 30,
                   tn_os_child_captured_len(c, 1) > 0);
            tn_os_child_wait(c);
        }
        /* detach leaves a managed child and its group running. */
        c = go("tree-sleep", 0, 0, 0, 0, 0, 0, 0, M_IN(2) | M_OUT(1) | M_ERR(2) | M_GROUP);
        grand = read_pid(c);
        printf("detach_keeps_group=%lld\n", (long long)tn_os_child_detach(c));
        pause_ms(300);
        printf("detached_descendant_alive=%d\n", helper_alive(grand));
        helper_kill(grand);
    }

    printf("done=1\n");
    return 0;
}
"##;

const LEAK_DRIVER: &str = r##"
int main(void) {
    char marker = 0;
    tn_gc_init(&marker);
    tn_os_child_leaked();
    return 0;
}
"##;

fn compile_and_run(
    name: &str,
    driver: &str,
    env: &[(&str, &str)],
) -> Result<(String, String), String> {
    let dir = repo_root().join("target").join("runtime_c_tests");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let source = format!(
        "#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n{}{}",
        runtime_c::GC_RUNTIME,
        driver
    );
    let c_path = dir.join(format!("{name}.c"));
    let exe = dir.join(format!("{name}.exe"));
    std::fs::write(&c_path, source).map_err(|e| e.to_string())?;
    let build = Command::new("clang")
        .arg(&c_path)
        .arg("-O0")
        .arg("-Wno-deprecated-declarations")
        .args(cfg!(target_os = "linux").then_some("-lm"))
        .arg("-o")
        .arg(&exe)
        .output()
        .map_err(|e| format!("failed to run clang: {e}"))?;
    if !build.status.success() {
        return Err(format!(
            "clang failed for {name}:\n{}",
            String::from_utf8_lossy(&build.stderr)
        ));
    }
    let mut command = Command::new(&exe);
    for (key, value) in env {
        command.env(key, value);
    }
    let out = command
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("failed to run {name}: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    if !out.status.success() {
        return Err(format!(
            "`{name}` exited with {:?}\nstdout:\n{stdout}\nstderr:\n{stderr}",
            out.status.code()
        ));
    }
    Ok((stdout, stderr))
}

fn build_child(scratch: &Path) -> PathBuf {
    let source = scratch.join("tn_child.c");
    std::fs::write(&source, CHILD).unwrap();
    let exe = scratch.join(if cfg!(windows) {
        "tn_child.exe"
    } else {
        "tn_child"
    });
    let out = Command::new("clang")
        .arg(&source)
        .arg("-O0")
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("clang for the child");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    exe
}

#[test]
fn the_process_layer_spawns_pipes_collects_and_stops_a_real_child() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let scratch = Scratch::new("os_process");
    let work = scratch.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    let child = build_child(scratch.path());
    let child_text = child.to_string_lossy().into_owned();
    let work_text = work.to_string_lossy().into_owned();
    let (out, _) = compile_and_run(
        "os_process",
        DRIVER,
        &[("TN_CHILD", &child_text), ("TN_OS_DIR", &work_text)],
    )
    .expect("process layer run");
    eprintln!("{out}");
    let get = |key: &str| -> String {
        out.lines()
            .find_map(|l| l.strip_prefix(&format!("{key}=")))
            .unwrap_or_else(|| panic!("no `{key}` line in\n{out}"))
            .to_string()
    };
    assert_eq!(get("exit7"), "7");
    assert_eq!(get("exit0"), "0");
    assert_eq!(get("file_status"), "0");
    assert_eq!(get("file_out"), "from-a-file+parent|");
    assert_eq!(get("file_err_len"), "0");
    // Kinds: 1 InvalidPath, 2 NotFound.
    assert_eq!(get("missing"), "-2 empty=-1");
    assert_eq!(get("args_status"), "0");
    assert_eq!(get("args"), "4|[a b]|[\"q\"]|[]|[back\\slash\\]|");
    assert_eq!(get("cat_write"), "5");
    assert_eq!(get("cat"), "hello");
    assert_eq!(get("cat_status"), "0");
    // 11 InvalidMode for a stream that was not piped.
    assert_eq!(get("read_unpiped"), "-11 write_unpiped=-11");
    assert_eq!(get("env_set"), "from-parent-override|");
    assert_eq!(get("env_cleared"), "(unset)|");
    assert_eq!(get("env_inherited"), "1");
    assert!(
        get("cwd").trim_end_matches('|').ends_with("work"),
        "cwd: {}",
        get("cwd")
    );
    // 2 NotFound: a working directory that does not exist.
    assert_eq!(get("cwd_missing"), "-2");
    assert_eq!(get("collect"), "0 out=300000 err=300000");
    assert_eq!(get("collect_bytes"), "oe");
    assert_eq!(get("collect_status"), "0");
    assert_eq!(get("limit"), "1 out=1000 err=0");
    assert_eq!(get("limit_stopped"), "1");
    // force_stop: the child did not exit normally (a code on Windows, a signal on POSIX).
    assert_eq!(get("killed"), "1");
    assert_eq!(get("poll_running"), "0 again=0");
    assert_eq!(get("poll_then_killed"), "1");
    assert_eq!(get("poll_ended"), "1 twice=1 wait_after=0");
    assert_eq!(get("poll_generous"), "1 wait=0");
    // Bit 4 of the mask is the deadline; the prefix the child wrote is kept.
    assert_eq!(get("timeout_mask"), "4 out=7 fast=1");
    assert_eq!(get("timeout_stopped"), "1");
    assert_eq!(get("deadline_met"), "0 out=1000 wait=0");
    // Cancellation tokens: the flag is shared by clones and irreversible; a set token ends a poll
    // unless the child already ended; another thread's cancel wakes a poll and a capture (mask 8).
    assert_eq!(get("cancel_flag"), "0 1");
    assert_eq!(get("cancel_preset"), "2");
    assert_eq!(get("cancel_ended_wins"), "1");
    assert_eq!(get("cancel_wake_polled"), "2 fast=1");
    assert_eq!(get("cancel_wake_signaled"), "2 fast=1");
    assert_eq!(get("cancel_collect_polled"), "8 out=7 fast=1");
    assert_eq!(get("cancel_collect_polled_stopped"), "1");
    assert_eq!(get("cancel_collect_signaled"), "8 out=7 fast=1");
    assert_eq!(get("cancel_collect_signaled_stopped"), "1");
    assert_eq!(get("detach"), "0");
    assert_eq!(get("write_gone"), "1");
    assert_eq!(get("env_removed"), "(unset)|");
    assert_eq!(get("env_set_removed"), "(unset)|");
    assert_eq!(get("closed_all"), "0");
    assert_eq!(get("stdin_closed"), "closed|");
    assert_eq!(get("stdin_discarded"), "open|");
    assert_eq!(get("terminate"), "0");
    assert_eq!(get("terminated"), "1");
    // A descendant outlives an isolated child and does not outlive a managed group.
    assert_eq!(get("isolated_leaves_descendant"), "1");
    assert_eq!(get("managed_wait_ends_descendant"), "1");
    assert_eq!(get("isolated_stop_leaves_descendant"), "1");
    assert_eq!(get("managed_stop_ends_descendant"), "1");
    assert_eq!(get("managed_collect"), "0 fast=1 got_pid=1");
    assert_eq!(get("detach_keeps_group"), "0");
    assert_eq!(get("detached_descendant_alive"), "1");
    assert_eq!(get("done"), "1");
}

#[test]
fn dropping_a_child_without_wait_or_detach_ends_the_process() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let err = compile_and_run("os_process_leak", LEAK_DRIVER, &[])
        .expect_err("the leak must terminate the process");
    assert!(
        err.contains("typednative: child process dropped without wait or detach"),
        "{err}"
    );
}
