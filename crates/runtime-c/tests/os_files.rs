//! Phase 51 I2 (design OS-D3, OS-D6, OS-D8): the runtime's OS file layer, executed against a real
//! scratch directory.
//!
//! The driver opens the scratch directory as the root, then exercises every `tn_os_*` function the
//! `std.fs` resources will call: relative open, positioned read and write, append, truncate,
//! `set_len`, `stat`, `close`, the closed set of error kinds, and the refusal of a link. Windows is
//! the only host executed here; the POSIX branch is compiled by `posix_backend.rs`.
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
    // `TN_TEST_REPO_ROOT` replaces the manifest directory baked in at build time, for a test binary
    // that was cross-built on another host and runs where that path does not exist
    // (`scripts/linux-probe.ps1 -RuntimeTests`).
    match std::env::var_os("TN_TEST_REPO_ROOT") {
        Some(root) => PathBuf::from(root),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(".."),
    }
}

/// Compiles a driver against the shared runtime and runs it, returning stdout.
fn compile_and_run(name: &str, driver: &str, env: &[(&str, &str)]) -> Result<String, String> {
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
    if !out.status.success() {
        return Err(format!(
            "`{name}` exited with {:?}\nstdout:\n{stdout}\nstderr:\n{}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(stdout)
}

const DRIVER: &str = r##"
#define READ 1
#define WRITE 2
#define APPEND 4
#define CREATE 8
#define CREATE_NEW 16
#define TRUNCATE 32
#define DIRECTORY 64

static int64_t root;

static int64_t op(int64_t dir, const char* name, uint64_t flags) {
    return tn_os_open(dir, (uint64_t)(uintptr_t)name, (uint64_t)strlen(name), flags);
}
static int64_t wr(int64_t h, uint64_t off, const char* s) {
    return tn_os_write_at(h, off, (uint64_t)(uintptr_t)s, (uint64_t)strlen(s));
}
/* Reads up to 63 bytes at `off` and prints them with the count. */
static void show(const char* label, int64_t h, uint64_t off) {
    char buf[64];
    int64_t r = tn_os_read_at(h, off, (uint64_t)(uintptr_t)buf, 63);
    if (r < 0) { printf("%s=err%lld\n", label, (long long)r); return; }
    buf[r] = 0;
    printf("%s=%lld[%s]\n", label, (long long)r, buf);
}
static void size(const char* label, int64_t h) {
    uint64_t st[4] = {0, 0, 0, 0};
    int64_t r = tn_os_stat(h, (uint64_t)(uintptr_t)st);
    printf("%s=%lld size=%llu kind=%llu\n", label, (long long)r, (unsigned long long)st[0], (unsigned long long)st[1]);
}

/* The listing is a sequence of [u32 byte count][WTF-8 name]; the order is unspecified. */
static long frames(int64_t h, void (*each)(const char*, size_t)) {
    unsigned char* buf = (unsigned char*)malloc(65536);
    int64_t r;
    size_t at = 0;
    long count = 0;
    if (!buf) return -1;
    r = tn_os_list_dir(h, (uint64_t)(uintptr_t)buf, 65536);
    if (r < 0) {
        free(buf);
        return -1;
    }
    while (at + 4 <= (size_t)r) {
        unsigned long n = (unsigned long)buf[at] | ((unsigned long)buf[at + 1] << 8) |
                          ((unsigned long)buf[at + 2] << 16) | ((unsigned long)buf[at + 3] << 24);
        count++;
        if (each) each((const char*)(buf + at + 4), (size_t)n);
        at += 4 + n;
    }
    free(buf);
    return count;
}

static const char* g_want;
static int g_found;

static void match(const char* name, size_t n) {
    if (n == strlen(g_want) && memcmp(name, g_want, n) == 0) g_found = 1;
}

static long list_count(int64_t h) {
    return frames(h, 0);
}

static int listed(int64_t h, const char* want) {
    g_want = want;
    g_found = 0;
    frames(h, match);
    return g_found;
}

static int64_t stat_named(int64_t dir, const char* name) {
    uint64_t m[4] = {0, 0, 0, 0};
    return tn_os_stat_at(dir, (uint64_t)(uintptr_t)name, (uint64_t)strlen(name), (uint64_t)(uintptr_t)m);
}

static int64_t mkdir_named(int64_t dir, const char* name) {
    return tn_os_create_dir(dir, (uint64_t)(uintptr_t)name, (uint64_t)strlen(name));
}

static int64_t rm_file_named(int64_t dir, const char* name) {
    return tn_os_remove_file(dir, (uint64_t)(uintptr_t)name, (uint64_t)strlen(name));
}

static int64_t rm_dir_named(int64_t dir, const char* name) {
    return tn_os_remove_dir(dir, (uint64_t)(uintptr_t)name, (uint64_t)strlen(name));
}

static int64_t rename_named(int64_t from, const char* a, int64_t to, const char* b) {
    return tn_os_rename(from, (uint64_t)(uintptr_t)a, (uint64_t)strlen(a),
                        to, (uint64_t)(uintptr_t)b, (uint64_t)strlen(b));
}

int main(void) {
    char marker = 0;
    const char* dir = getenv("TN_OS_DIR");
    const char* link = getenv("TN_OS_LINK");
    int64_t h, sub, inner;
    uint64_t st[4];
    tn_gc_init(&marker);
    root = tn_os_open_host_dir((uint64_t)(uintptr_t)dir, (uint64_t)strlen(dir));
    printf("root=%d\n", root >= 0);
    printf("host_missing=%lld\n", (long long)tn_os_open_host_dir((uint64_t)(uintptr_t)"no_such_dir_here", 16));

    /* create, positioned writes and reads */
    h = op(root, "a.txt", READ | WRITE | CREATE);
    printf("create=%d\n", h >= 0);
    printf("w1=%lld\n", (long long)wr(h, 0, "hello"));
    printf("w2=%lld\n", (long long)wr(h, 5, " world"));
    show("all", h, 0);
    show("tail", h, 6);
    show("eof", h, 11);
    show("far", h, 4096);
    size("stat", h);
    printf("set_len5=%lld\n", (long long)tn_os_set_len(h, 5));
    size("stat5", h);
    show("short", h, 0);
    printf("set_len8=%lld\n", (long long)tn_os_set_len(h, 8));
    size("stat8", h);
    printf("sync=%lld\n", (long long)tn_os_sync(h));
    printf("close=%lld\n", (long long)tn_os_close(h));

    /* the closed set of failures */
    printf("create_new_exists=%lld\n", (long long)op(root, "a.txt", WRITE | CREATE_NEW));
    {
        int64_t m = op(root, "missing.txt", READ);
        printf("missing=%lld code_set=%d\n", (long long)m, tn_os_last_code() != 0);
    }
    printf("empty=%lld dot=%lld dotdot=%lld slash=%lld\n", (long long)op(root, "", READ),
           (long long)op(root, ".", READ), (long long)op(root, "..", READ), (long long)op(root, "x/y", READ));
    printf("no_access=%lld truncate_read=%lld create_read=%lld trunc_append=%lld\n", (long long)op(root, "a.txt", 0),
           (long long)op(root, "a.txt", TRUNCATE | READ), (long long)op(root, "a.txt", CREATE | READ),
           (long long)op(root, "a.txt", TRUNCATE | APPEND));
    printf("file_as_dir=%lld\n", (long long)op(root, "a.txt", DIRECTORY));
    printf("dir_as_dir_write=%lld\n", (long long)op(root, "sub", DIRECTORY | WRITE));

    /* directories: a handle is the base of the next open */
    printf("dir_as_file=%lld\n", (long long)op(root, "sub", READ));
    sub = op(root, "sub", DIRECTORY);
    printf("sub=%d\n", sub >= 0);
    size("substat", sub);
    inner = op(sub, "in.txt", READ | WRITE | CREATE_NEW);
    printf("inner=%d\n", inner >= 0);
    printf("inner_w=%lld\n", (long long)wr(inner, 0, "nested"));
    show("inner_r", inner, 0);
    tn_os_close(inner);
    printf("inner_again=%d\n", op(sub, "in.txt", READ) >= 0);
    printf("not_in_root=%lld\n", (long long)op(root, "in.txt", READ));
    tn_os_close(sub);

    /* truncate on open */
    h = op(root, "a.txt", WRITE | TRUNCATE);
    size("truncated", h);
    tn_os_close(h);

    /* append: an offset of UINT64_MAX appends, and the handle can only append */
    h = op(root, "log.txt", READ | APPEND | CREATE);
    printf("append_open=%d\n", h >= 0);
    printf("ap1=%lld\n", (long long)wr(h, UINT64_MAX, "ab"));
    printf("ap2=%lld\n", (long long)wr(h, UINT64_MAX, "cd"));
    show("log", h, 0);
    /* measured, not assumed (OS-Q7): an explicit offset on an append-only handle */
    printf("ap_offset=%lld\n", (long long)wr(h, 0, "XY"));
    show("log_after", h, 0);
    tn_os_close(h);

    /* directory operations (I4): create, stat, list, rename, remove. Every operation with a
       side effect is evaluated into its own local first: C leaves argument order unspecified. */
    {
        uint64_t m[4] = {0, 0, 0, 0};
        int64_t made = mkdir_named(root, "made");
        int64_t again = mkdir_named(root, "made");
        int64_t bad = mkdir_named(root, "bad/name");
        int64_t st_made = tn_os_stat_at(root, (uint64_t)(uintptr_t)"made", 4, (uint64_t)(uintptr_t)m);
        int64_t st_missing = stat_named(root, "nope");
        int64_t f2, log, renamed, exists, into, missing;
        int64_t rm1, rm2, rm_dir_on_file, rm_file_on_dir, rm_nonempty, rm_in, rm_made;
        printf("mkdir=%lld again=%lld bad_name=%lld\n", (long long)made, (long long)again, (long long)bad);
        printf("stat_made=%lld kind=%llu stat_missing=%lld\n", (long long)st_made,
               (unsigned long long)m[1], (long long)st_missing);
        sub = op(root, "made", DIRECTORY);
        f2 = op(sub, "in.txt", WRITE | CREATE_NEW);
        log = op(root, "log.txt", READ);
        wr(f2, 0, "hi");
        tn_os_close(f2);
        printf("made_sub=%d f2=%d\n", sub >= 0, f2 >= 0);
        printf("root_has=%d%d%d%d%d sub_count=%ld sub_has=%d%d\n",
               listed(root, "a.txt"), listed(root, "log.txt"), listed(root, "made"),
               listed(root, "in.txt"), listed(root, "b.txt"),
               list_count(sub), listed(sub, "in.txt"), listed(sub, "a.txt"));
        printf("list_file=%lld\n", (long long)tn_os_list_dir(log, (uint64_t)(uintptr_t)m, sizeof(m)));
        tn_os_close(log);
        renamed = rename_named(root, "a.txt", root, "c.txt");
        printf("rename=%lld present=%d gone=%d\n", (long long)renamed,
               stat_named(root, "c.txt") == 0, stat_named(root, "a.txt") < 0);
        exists = rename_named(root, "c.txt", root, "log.txt");
        printf("rename_exists=%lld\n", (long long)exists);
        into = rename_named(root, "c.txt", sub, "moved.txt");
        printf("rename_into=%lld into_present=%d\n", (long long)into, stat_named(sub, "moved.txt") == 0);
        missing = rename_named(root, "ghost", root, "ghost2");
        printf("rename_missing=%lld\n", (long long)missing);
        rm1 = rm_file_named(sub, "moved.txt");
        rm2 = rm_file_named(sub, "moved.txt");
        rm_file_on_dir = rm_file_named(root, "made");
        rm_dir_on_file = rm_dir_named(root, "log.txt");
        rm_nonempty = rm_dir_named(root, "made");
        printf("rm_file=%lld rm_file_again=%lld rm_file_dir=%lld\n",
               (long long)rm1, (long long)rm2, (long long)rm_file_on_dir);
        printf("rm_dir_file=%lld rm_dir_nonempty=%lld\n",
               (long long)rm_dir_on_file, (long long)rm_nonempty);
        rm_in = rm_file_named(sub, "in.txt");
        printf("rm_in=%lld sub_count_after=%ld\n", (long long)rm_in, list_count(sub));
        tn_os_close(sub);
        rm_made = rm_dir_named(root, "made");
        printf("rm_dir=%lld made_gone=%d\n", (long long)rm_made, stat_named(root, "made") < 0);
    }

    /* a link is never followed */
    if (link) {
        printf("link_dir=%lld\n", (long long)op(root, link, DIRECTORY));
        printf("link_file=%lld\n", (long long)op(root, link, READ));
        {
            /* sequenced statements: the arguments of one printf have no defined order */
            int64_t link_stat_r = stat_named(root, link);
            int64_t link_rmdir_r = rm_dir_named(root, link);
            int64_t link_rmfile_r = rm_file_named(root, link);
            printf("link_stat=%lld link_rmdir=%lld link_rmfile=%lld link_after=%lld\n",
                   (long long)link_stat_r, (long long)link_rmdir_r, (long long)link_rmfile_r,
                   (long long)stat_named(root, link));
        }
    } else {
        printf("link=skipped\n");
    }

    /* a host path longer than MAX_PATH */
    if (getenv("TN_OS_LONGDIR")) {
        const char* long_dir = getenv("TN_OS_LONGDIR");
        int64_t lr = tn_os_open_host_dir((uint64_t)(uintptr_t)long_dir, (uint64_t)strlen(long_dir));
        printf("long_host=%d\n", lr >= 0);
        if (lr >= 0) {
            int64_t lf = op(lr, "deep.txt", READ | WRITE | CREATE);
            printf("long_write=%lld\n", (long long)wr(lf, 0, "deep"));
            show("long_read", lf, 0);
            tn_os_close(lf);
            tn_os_close(lr);
        }
    }

    /* a closed handle is an error, not a crash */
    h = op(root, "a.txt", READ);
    tn_os_close(h);
    (void)st;
    printf("closed_read_err=%d\n", tn_os_read_at(h, 0, (uint64_t)(uintptr_t)&marker, 1) < 0);
    return 0;
}
"##;

/// A directory link named `name` inside `dir`, pointing at `target`. A host that refuses to create
/// one (a Windows account without the privilege uses a junction, which needs none) reports `false`.
fn make_link(dir: &Path, name: &str, target: &Path) -> bool {
    let link = dir.join(name);
    #[cfg(windows)]
    {
        Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(target)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, &link).is_ok()
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = (link, target);
        false
    }
}

#[test]
fn the_os_file_layer_opens_reads_writes_and_refuses_what_it_must() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let scratch = Scratch::new("os_files");
    std::fs::create_dir_all(scratch.path().join("sub")).unwrap();
    std::fs::create_dir_all(scratch.path().join("outside_target")).unwrap();
    let linked = make_link(
        scratch.path(),
        "the_link",
        &scratch.path().join("outside_target"),
    );
    let dir = scratch.path().to_string_lossy().into_owned();
    // A directory whose path is longer than MAX_PATH, spelled without the verbatim prefix.
    let mut long = scratch.path().join("long");
    while long.to_string_lossy().len() < 330 {
        long.push("a_long_component_name_0123456789");
    }
    let long_made = std::fs::create_dir_all(&long).is_ok();
    let long_dir = long.to_string_lossy().into_owned();
    let mut env = vec![("TN_OS_DIR", dir.as_str())];
    if long_made {
        env.push(("TN_OS_LONGDIR", long_dir.as_str()));
    }
    if linked {
        env.push(("TN_OS_LINK", "the_link"));
    }
    let out = compile_and_run("os_files", DRIVER, &env).expect("os file layer run");
    eprintln!("{out}");
    let get = |key: &str| -> String {
        out.lines()
            .find_map(|l| l.strip_prefix(&format!("{key}=")))
            .unwrap_or_else(|| panic!("no `{key}` line in\n{out}"))
            .to_string()
    };
    assert_eq!(get("root"), "1");
    // Kinds: 1 InvalidPath, 2 NotFound, 3 PermissionDenied, 4 AlreadyExists, 5 NotADirectory,
    // 6 IsADirectory, 9 EscapesRoot, 11 InvalidMode.
    assert_eq!(get("host_missing"), "-2");
    assert_eq!(get("create"), "1");
    assert_eq!(get("w1"), "5");
    assert_eq!(get("w2"), "6");
    assert_eq!(get("all"), "11[hello world]");
    assert_eq!(get("tail"), "5[world]");
    assert_eq!(get("eof"), "0[]");
    assert_eq!(get("far"), "0[]");
    assert_eq!(get("stat"), "0 size=11 kind=1");
    assert_eq!(get("set_len5"), "0");
    assert_eq!(get("stat5"), "0 size=5 kind=1");
    assert_eq!(get("short"), "5[hello]");
    assert_eq!(get("stat8"), "0 size=8 kind=1");
    assert_eq!(get("sync"), "0");
    assert_eq!(get("close"), "0");
    assert_eq!(get("create_new_exists"), "-4");
    assert_eq!(get("missing"), "-2 code_set=1");
    assert_eq!(get("empty"), "-1 dot=-1 dotdot=-1 slash=-1");
    assert_eq!(
        get("no_access"),
        "-11 truncate_read=-11 create_read=-11 trunc_append=-11"
    );
    assert_eq!(get("file_as_dir"), "-5");
    assert_eq!(get("dir_as_dir_write"), "-11");
    assert_eq!(get("dir_as_file"), "-6");
    assert_eq!(get("sub"), "1");
    // The size of a directory is not portable (0 on Windows, a block size such as 4096 on Linux):
    // only its kind is part of the contract.
    let substat = get("substat");
    assert!(
        substat.starts_with("0 size=") && substat.ends_with(" kind=2"),
        "substat: {substat}"
    );
    assert_eq!(get("inner"), "1");
    assert_eq!(get("inner_w"), "6");
    assert_eq!(get("inner_r"), "6[nested]");
    assert_eq!(get("inner_again"), "1");
    assert_eq!(get("not_in_root"), "-2");
    assert_eq!(get("truncated"), "0 size=0 kind=1");
    assert_eq!(get("append_open"), "1");
    assert_eq!(get("ap1"), "2");
    assert_eq!(get("ap2"), "2");
    assert_eq!(get("log"), "4[abcd]");
    assert_eq!(get("mkdir"), "0 again=-4 bad_name=-1");
    assert_eq!(get("stat_made"), "0 kind=2 stat_missing=-2");
    assert_eq!(get("made_sub"), "1 f2=1");
    assert_eq!(get("root_has"), "11100 sub_count=1 sub_has=10");
    assert_eq!(get("list_file"), "-5");
    assert_eq!(get("rename"), "0 present=1 gone=1");
    assert_eq!(get("rename_exists"), "-4");
    assert_eq!(get("rename_into"), "0 into_present=1");
    assert_eq!(get("rename_missing"), "-2");
    assert_eq!(get("rm_file"), "0 rm_file_again=-2 rm_file_dir=-6");
    assert_eq!(get("rm_dir_file"), "-5 rm_dir_nonempty=-7");
    assert_eq!(get("rm_in"), "0 sub_count_after=0");
    assert_eq!(get("rm_dir"), "0 made_gone=1");
    if linked {
        assert_eq!(get("link_dir"), "-9", "a link is never followed\n{out}");
        // A Windows junction is a directory, so opening it as a file is `IsADirectory` before the
        // reparse check runs; a POSIX symlink is refused by `O_NOFOLLOW`.
        assert_eq!(get("link_file"), if cfg!(windows) { "-6" } else { "-9" });
        // Section 2.31 item 5: a directory removal still refuses a link, a file removal removes the link
        // itself (the target is untouched), and the name is then gone.
        assert_eq!(
            get("link_stat"),
            "-9 link_rmdir=-9 link_rmfile=0 link_after=-2"
        );
        // OS-Q7, measured: an explicit offset on an append-only handle appends.
        assert_eq!(get("ap_offset"), "2");
        assert_eq!(get("log_after"), "6[abcdXY]");
    } else {
        eprintln!("skipped the link checks: this host refused to create a link");
        assert_eq!(get("link"), "skipped");
    }
    if long_made {
        assert_eq!(get("long_host"), "1", "a host path over MAX_PATH opens");
        assert_eq!(get("long_write"), "4");
        assert_eq!(get("long_read"), "4[deep]");
        assert_eq!(std::fs::read(long.join("deep.txt")).unwrap(), b"deep");
    }
    assert_eq!(get("closed_read_err"), "1");
    // The file the layer wrote is the file the host sees.
    assert_eq!(
        std::fs::read(scratch.path().join("sub").join("in.txt")).unwrap(),
        b"nested"
    );
}
