//! CR-runtime-c-11: the runtime's POSIX thread backend and its "no thread API" stub are
//! compiled on every host.
//!
//! `_WIN32` is defined wherever the driver is developed, so the `__unix__`/`__APPLE__`
//! branch (pthread creation, `sysconf`) and the single-slot stub were otherwise dead in
//! every `cargo test`. The test includes the C library headers first, then undefines
//! `_WIN32` (and defines `__unix__` for the POSIX case) right before the fragment, and
//! supplies minimal `pthread.h`/`unistd.h` declarations, so the branch is parsed and
//! type-checked by clang with `-Wall -Wextra -Werror`. It does not run the threads; it
//! proves the branch builds and keeps building as the fragment grows.
//!
//! Skipped when `clang` is not on `PATH`, like the repository's other clang tests.

use std::path::{Path, PathBuf};
use std::process::Command;

fn clang_available() -> bool {
    Command::new("clang")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

const PTHREAD_H: &str = "#pragma once
struct timespec;
typedef unsigned long pthread_t;
typedef struct { int state; } pthread_mutex_t;
typedef struct { int state; } pthread_cond_t;
typedef struct { int clock; } pthread_condattr_t;
#define PTHREAD_MUTEX_INITIALIZER {0}
#define PTHREAD_COND_INITIALIZER {0}
int pthread_create(pthread_t* t, const void* attr, void* (*entry)(void*), void* arg);
int pthread_join(pthread_t t, void** result);
int pthread_detach(pthread_t t);
int pthread_mutex_init(pthread_mutex_t*, const void*);
int pthread_mutex_lock(pthread_mutex_t*);
int pthread_mutex_unlock(pthread_mutex_t*);
int pthread_mutex_destroy(pthread_mutex_t*);
int pthread_condattr_init(pthread_condattr_t*);
int pthread_condattr_setclock(pthread_condattr_t*, int);
int pthread_condattr_destroy(pthread_condattr_t*);
int pthread_cond_init(pthread_cond_t*, const pthread_condattr_t*);
int pthread_cond_signal(pthread_cond_t*);
int pthread_cond_broadcast(pthread_cond_t*);
int pthread_cond_wait(pthread_cond_t*, pthread_mutex_t*);
int pthread_cond_timedwait(pthread_cond_t*, pthread_mutex_t*, const struct timespec*);
int pthread_cond_destroy(pthread_cond_t*);
";

const DLFCN_H: &str = "#pragma once
\n#define RTLD_NOW 2
\n#define RTLD_LOCAL 0
\nvoid* dlopen(const char* path, int flags);
\nvoid* dlsym(void* handle, const char* name);
";

const TIME_H: &str = "#pragma once
struct timespec { long tv_sec; long tv_nsec; };
#define CLOCK_MONOTONIC 1
#define CLOCK_REALTIME 0
int clock_gettime(int clock, struct timespec* out);
";

const UNISTD_H: &str = "#pragma once\n\
#define _SC_NPROCESSORS_ONLN 84\n\
long sysconf(int name);\n\
char* getcwd(char* buf, size_t size);\n\
typedef long ssize_t;\n\
ssize_t read(int fd, void* buf, size_t count);\n\
ssize_t readlink(const char* path, char* buf, size_t size);\n\
ssize_t readlinkat(int dir, const char* path, char* buf, size_t size);\n\
int symlinkat(const char* target, int dir, const char* path);\n\
int linkat(int from_dir, const char* from, int to_dir, const char* to, int flags);\n\
ssize_t write(int fd, const void* buf, size_t count);\n\
ssize_t pread(int fd, void* buf, size_t count, long long offset);\n\
ssize_t pwrite(int fd, const void* buf, size_t count, long long offset);\n\
int close(int fd);\n\
int dup(int fd);\n\
int unlinkat(int dir, const char* path, int flags);\n\
/* A POSIX host declares this in <stdio.h>; the stub supplies it for the Windows SDK's. */\n\
int renameat(int from_dir, const char* from, int to_dir, const char* to);\n\
int ftruncate(int fd, long long length);\n\
int fsync(int fd);\n\
int fdatasync(int fd);\n\
typedef int pid_t;\n\
#define X_OK 1\n\
pid_t fork(void);\n\
int setpgid(pid_t pid, pid_t pgid);\n\
int pipe(int fds[2]);\n\
int dup2(int from, int to);\n\
int chdir(const char* path);\n\
int access(const char* path, int mode);\n\
int execve(const char* path, char* const argv[], char* const envp[]);\n\
void _exit(int status);\n";

const SIGNAL_H: &str = "#pragma once\n\
#define SIGHUP 1\n\
#define SIGINT 2\n\
#define SA_RESTART 0x10000000\n\
#define SIGKILL 9\n\
#define SIGTERM 15\n\
#define SIGPIPE 13\n\
#define SIG_DFL ((void (*)(int))0)\n\
#define SIG_IGN ((void (*)(int))1)\n\
struct sigaction { void (*sa_handler)(int); unsigned long sa_mask; int sa_flags; };\n\
int sigaction(int sig, const struct sigaction* act, struct sigaction* old);\n\
int kill(int pid, int sig);\n";

const POLL_H: &str = "#pragma once\n\
#define POLLIN 1\n\
#define POLLOUT 4\n\
#define POLLERR 8\n\
#define POLLHUP 16\n\
#define POLLNVAL 32\n\
typedef unsigned long nfds_t;\n\
struct pollfd { int fd; short events; short revents; };\n\
int poll(struct pollfd* fds, nfds_t count, int timeout);\n";

const WAIT_H: &str = "#pragma once\n\
#define WIFEXITED(s) (((s) & 0x7f) == 0)\n\
#define WEXITSTATUS(s) (((s) >> 8) & 0xff)\n\
#define WIFSIGNALED(s) (((s) & 0x7f) != 0 && ((s) & 0x7f) != 0x7f)\n\
#define WTERMSIG(s) ((s) & 0x7f)\n\
int waitpid(int pid, int* status, int options);\n\
typedef unsigned int id_t;\n\
#define P_PID 1\n\
#define WEXITED 4\n\
#define WNOHANG 1\n\
#define WNOWAIT 0x1000000\n\
typedef struct { int si_pid; } siginfo_t;\n\
int waitid(int idtype, id_t id, siginfo_t* info, int options);\n";

const DIRENT_H: &str = "#pragma once\n\
typedef struct __dirstream DIR;\n\
struct dirent { char d_name[256]; unsigned char d_type; };\n\
#define DT_UNKNOWN 0\n\
#define DT_DIR 4\n\
#define DT_REG 8\n\
#define DT_LNK 10\n\
DIR* fdopendir(int fd);\n\
struct dirent* readdir(DIR* d);\n\
int closedir(DIR* d);\n\
void rewinddir(DIR* d);\n";

const FCNTL_H: &str = "#pragma once\n\
#define O_RDONLY 0\n\
#define O_WRONLY 1\n\
#define O_RDWR 2\n\
#define O_CREAT 0x40\n\
#define O_EXCL 0x80\n\
#define O_TRUNC 0x200\n\
#define O_APPEND 0x400\n\
#define O_DIRECTORY 0x10000\n\
#define O_NOFOLLOW 0x20000\n\
#define O_CLOEXEC 0x80000\n\
#define F_DUPFD_CLOEXEC 1030\n\
#define F_GETFL 3\n\
#define F_SETFL 4\n\
#define O_NONBLOCK 0x800\n\
int fcntl(int fd, int cmd, ...);\n\
#define AT_SYMLINK_NOFOLLOW 0x100\n\
#define AT_REMOVEDIR 0x200\n\
int open(const char* path, int flags, ...);\n\
int openat(int dir, const char* path, int flags, ...);\n";

const STAT_H: &str = "#pragma once\n\
#include <time.h>\n\
typedef unsigned int mode_t;\n\
struct stat { long long st_size; unsigned int st_mode; struct timespec st_mtim; struct timespec st_atim; };\n\
#define UTIME_OMIT ((1l << 30) - 2l)\n\
int utimensat(int dir, const char* path, const struct timespec times[2], int flags);\n\
#define S_IFMT 0170000\n\
#define S_IFDIR 0040000\n\
#define S_IFREG 0100000\n\
#define S_IFLNK 0120000\n\
#define S_ISDIR(m) (((m) & S_IFMT) == S_IFDIR)\n\
#define S_ISREG(m) (((m) & S_IFMT) == S_IFREG)\n\
#define S_ISLNK(m) (((m) & S_IFMT) == S_IFLNK)\n\
int fstat(int fd, struct stat* out);\n\
int stat(const char* path, struct stat* out);\n\
int fstatat(int dir, const char* path, struct stat* out, int flags);\n\
int fchmod(int fd, mode_t mode);\n\
int fchmodat(int dir, const char* path, mode_t mode, int flags);\n\
int mkdirat(int dir, const char* path, unsigned int mode);\n";

const FILE_H: &str = "#pragma once
#define LOCK_SH 1
#define LOCK_EX 2
#define LOCK_NB 4
#define LOCK_UN 8
int flock(int fd, int operation);
";

fn syntax_check(name: &str, platform_defines: &str) -> Result<(), String> {
    let dir = repo_root()
        .join("target")
        .join("runtime_c_tests")
        .join(name);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("pthread.h"), PTHREAD_H).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("unistd.h"), UNISTD_H).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("dlfcn.h"), DLFCN_H).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("time.h"), TIME_H).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("dirent.h"), DIRENT_H).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("fcntl.h"), FCNTL_H).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir.join("sys")).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("sys").join("stat.h"), STAT_H).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("sys").join("file.h"), FILE_H).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("sys").join("wait.h"), WAIT_H).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("signal.h"), SIGNAL_H).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("poll.h"), POLL_H).map_err(|e| e.to_string())?;
    // Headers first (they key on the real platform), then the platform switch, then the
    // fragment. `tn_string` is declared the way both backends do before the wrappers.
    let source = format!(
        "#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n\
         #ifdef _WIN32\n#undef _WIN32\n#endif\n{platform_defines}\n\
         typedef struct {{ const char* ptr; int64_t len; }} tn_string;\n{}\n\
         #define TN_LINK static\n{}#undef TN_LINK\n",
        runtime_c::GC_RUNTIME,
        runtime_c::STD_WRAPPERS
    );
    let c_path = dir.join(format!("{name}.c"));
    std::fs::write(&c_path, source).map_err(|e| e.to_string())?;
    let out = Command::new("clang")
        .arg("-fsyntax-only")
        .arg("-Wall")
        .arg("-Wextra")
        .arg("-Werror")
        // The fragment defines helpers a given branch may not use, and uses getenv/strtol
        // that the Microsoft headers mark deprecated; neither is what this test guards.
        .arg("-Wno-unused-function")
        .arg("-Wno-unused-variable")
        .arg("-Wno-deprecated-declarations")
        .arg("-I")
        .arg(&dir)
        .arg(&c_path)
        .output()
        .map_err(|e| format!("failed to run clang: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "clang rejected the {name} branch:\n{}",
            String::from_utf8_lossy(&out.stderr)
        ))
    }
}

#[test]
fn the_posix_thread_backend_compiles() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    syntax_check("posix_branch", "#define __unix__ 1").expect("POSIX branch");
}

#[test]
fn the_no_thread_api_stub_compiles() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    syntax_check("stub_branch", "").expect("single-slot stub branch");
}
