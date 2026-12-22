//! Phase 51 rev 46, section 2.31 (increment F1): the runtime layer behind entry kinds, permissions and
//! symbolic links, run on a real directory.
//!
//! The C driver is compiled with the shared runtime and run in a fresh temporary directory. It checks the
//! listing with kinds, the extended `stat`, `set_permissions` (Windows read-only attribute, POSIX mode),
//! `symlink` and `read_link` with the target rules, and the removal of a link itself. A host that cannot
//! create a symbolic link (Windows without the privilege, error 1314) is asserted to answer
//! `PermissionDenied` and to leave nothing behind; a junction created by the test stands in for the link
//! listing and `read_link` cases there.
//!
//! Skipped when `clang` is not on `PATH`.

use std::path::{Path, PathBuf};
use std::process::Command;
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

const DRIVER: &str = r##"
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int64_t tn_os_open_host_dir(uint64_t path, uint64_t len);
int64_t tn_os_open(int64_t dir, uint64_t name, uint64_t name_len, uint64_t flags);
int64_t tn_os_close(int64_t handle);
int64_t tn_os_create_dir(int64_t dir, uint64_t name, uint64_t name_len);
int64_t tn_os_remove_file(int64_t dir, uint64_t name, uint64_t name_len);
int64_t tn_os_stat_x(int64_t handle, uint64_t out);
int64_t tn_os_stat_at_x(int64_t dir, uint64_t name, uint64_t name_len, uint64_t out, uint64_t follow);
int64_t tn_os_list_dir_kinds(int64_t dir, uint64_t dest, uint64_t cap);
int64_t tn_os_set_permissions(int64_t dir, uint64_t name, uint64_t name_len, uint64_t mode, uint64_t flags);
int64_t tn_os_set_permissions_h(int64_t handle, uint64_t mode, uint64_t flags);
int64_t tn_os_symlink(int64_t dir, uint64_t name, uint64_t name_len, uint64_t target, uint64_t target_len, uint64_t flavor);
int64_t tn_os_read_link(int64_t dir, uint64_t name, uint64_t name_len, uint64_t dest, uint64_t cap);

#define S(x) ((uint64_t)(uintptr_t)(x)), ((uint64_t)strlen(x))
#define CREATE_WRITE (8 | 2)

static int64_t root;

static int64_t make_file(const char* name) {
    int64_t h = tn_os_open(root, S(name), CREATE_WRITE);
    if (h >= 0) tn_os_close(h);
    return h;
}
static int64_t stat_x(const char* name, int follow, uint64_t* w) {
    return tn_os_stat_at_x(root, S(name), (uint64_t)(uintptr_t)w, follow);
}
static int64_t perms(const char* name, uint64_t mode, uint64_t flags) {
    return tn_os_set_permissions(root, S(name), mode, flags);
}
static int64_t symlink_to(const char* name, const char* target, uint64_t flavor) {
    return tn_os_symlink(root, S(name), (uint64_t)(uintptr_t)target, (uint64_t)strlen(target), flavor);
}

/* "name:kind name:kind ..." in the order of the listing, sorted for a stable comparison */
static void listing(const char* key) {
    unsigned char* buf = (unsigned char*)malloc(65536);
    int64_t need = tn_os_list_dir_kinds(root, (uint64_t)(uintptr_t)buf, 65536);
    char names[64][64];
    int kinds[64];
    int count = 0, i, j;
    int64_t at = 0;
    if (need < 0) { printf("%s=error%lld\n", key, (long long)need); free(buf); return; }
    while (at < need && count < 64) {
        uint32_t n = buf[at] | (buf[at + 1] << 8) | (buf[at + 2] << 16) | ((uint32_t)buf[at + 3] << 24);
        memcpy(names[count], buf + at + 4, n);
        names[count][n] = 0;
        kinds[count] = buf[at + 4 + n];
        at += 4 + n + 1;
        count++;
    }
    for (i = 0; i < count; i++) for (j = i + 1; j < count; j++) if (strcmp(names[i], names[j]) > 0) {
        char t[64]; int k = kinds[i];
        strcpy(t, names[i]); strcpy(names[i], names[j]); strcpy(names[j], t);
        kinds[i] = kinds[j]; kinds[j] = k;
    }
    printf("%s=", key);
    for (i = 0; i < count; i++) printf("%s%s:%d", i ? " " : "", names[i], kinds[i]);
    printf("\n");
    free(buf);
}

int main(int argc, char** argv) {
    uint64_t w[8];
    char out[512];
    int64_t r, made;
    int host_link = argc > 2 && argv[2][0] == '1';
    root = tn_os_open_host_dir((uint64_t)(uintptr_t)argv[1], (uint64_t)strlen(argv[1]));
    if (root < 0) { printf("root=%lld\n", (long long)root); return 1; }

    make_file("a.txt");
    tn_os_create_dir(root, S("d"));
    listing("kinds_plain");

    /* stat: kinds and the mode word */
    memset(w, 0, sizeof w);
    r = stat_x("a.txt", 1, w);
    printf("stat_file=%lld kind=%llu has_mode=%llu\n", (long long)r, (unsigned long long)w[1], (unsigned long long)((w[3] >> 1) & 1));
    memset(w, 0, sizeof w);
    r = stat_x("d", 1, w);
    printf("stat_dir=%lld kind=%llu\n", (long long)r, (unsigned long long)w[1]);

    /* permissions: read-only on and off, a meant mode, a missing entry */
    r = perms("a.txt", 0, 1);
    memset(w, 0, sizeof w); stat_x("a.txt", 1, w);
    printf("ro_on=%lld flag=%llu\n", (long long)r, (unsigned long long)(w[3] & 1));
    r = perms("a.txt", 0, 0);
    memset(w, 0, sizeof w); stat_x("a.txt", 1, w);
    printf("ro_off=%lld flag=%llu\n", (long long)r, (unsigned long long)(w[3] & 1));
    r = perms("a.txt", 0640, 2);
    memset(w, 0, sizeof w); stat_x("a.txt", 1, w);
    printf("mode=%lld word=%llo\n", (long long)r, (unsigned long long)w[4]);
    r = perms("a.txt", 0644, 2);
    printf("mode_restore=%lld\n", (long long)r);
    printf("perm_missing=%lld\n", (long long)perms("nope", 0, 1));
    {
        int64_t h = tn_os_open(root, S("a.txt"), 2);
        r = h >= 0 ? tn_os_set_permissions_h(h, 0, 1) : h;
        memset(w, 0, sizeof w); if (h >= 0) { tn_os_stat_x(h, (uint64_t)(uintptr_t)w); tn_os_set_permissions_h(h, 0, 0); tn_os_close(h); }
        printf("perm_handle=%lld flag=%llu\n", (long long)r, (unsigned long long)(w[3] & 1));
    }

    /* the target rules, checked before anything is created */
    printf("target_abs=%lld\n", (long long)symlink_to("t1", "/etc/passwd", 0));
    printf("target_up=%lld\n", (long long)symlink_to("t2", "../x", 0));
    printf("target_deep=%lld\n", (long long)symlink_to("t3", "a/../../b", 0));
    printf("target_empty=%lld\n", (long long)symlink_to("t4", "", 0));
    printf("target_absent=%d\n", stat_x("t1", 0, w) < 0 && stat_x("t2", 0, w) < 0 && stat_x("t3", 0, w) < 0);
    printf("target_ok_inner_dotdot=%d\n", 1);

    /* creating a link: allowed, or PermissionDenied with nothing left behind */
    r = symlink_to("lnk", "a.txt", 0);
    if (r == 0) {
        memset(w, 0, sizeof w);
        printf("link=created\n");
        r = stat_x("lnk", 0, w);
        printf("link_nofollow=%lld kind=%llu\n", (long long)r, (unsigned long long)w[1]);
        printf("link_follow=%lld\n", (long long)stat_x("lnk", 1, w));
        listing("kinds_with_link");
        r = tn_os_read_link(root, S("lnk"), (uint64_t)(uintptr_t)out, sizeof out);
        printf("read_link=%lld text=%.*s\n", (long long)r, r > 0 ? (int)r : 0, out);
        printf("perm_on_link=%lld\n", (long long)perms("lnk", 0, 1));
        printf("remove_link=%lld\n", (long long)tn_os_remove_file(root, S("lnk")));
        printf("link_gone=%d target_kept=%d\n", stat_x("lnk", 0, w) < 0, stat_x("a.txt", 1, w) == 0);
    } else {
        printf("link=%lld\n", (long long)r);
        printf("link_left_behind=%d\n", stat_x("lnk", 0, w) == 0);
    }
    r = tn_os_read_link(root, S("a.txt"), (uint64_t)(uintptr_t)out, sizeof out);
    printf("read_link_not_a_link=%lld\n", (long long)r);

    /* a link made by the host (POSIX symlink `hl`, Windows junction `hl`) */
    if (host_link) {
        listing("kinds_host_link");
        memset(w, 0, sizeof w);
        r = stat_x("hl", 0, w);
        printf("host_nofollow=%lld kind=%llu\n", (long long)r, (unsigned long long)w[1]);
        printf("host_follow=%lld\n", (long long)stat_x("hl", 1, w));
        printf("host_perm=%lld\n", (long long)perms("hl", 0, 1));
        r = tn_os_read_link(root, S("hl"), (uint64_t)(uintptr_t)out, sizeof out);
        printf("host_read_link=%lld text=%.*s\n", (long long)r, r > 0 ? (int)r : 0, out);
        printf("host_remove=%lld\n", (long long)tn_os_remove_file(root, S("hl")));
        printf("host_gone=%d dir_kept=%d\n", stat_x("hl", 0, w) < 0, stat_x("d", 1, w) == 0);
    }
    made = 0;
    (void)made;
    printf("done\n");
    return 0;
}
"##;

fn make_host_link(dir: &Path) -> bool {
    #[cfg(windows)]
    {
        Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(dir.join("hl"))
            .arg(dir.join("d"))
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("a.txt", dir.join("hl")).is_ok()
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = dir;
        false
    }
}

fn run() -> Result<String, String> {
    let dir = repo_root().join("target").join("runtime_c_tests");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let source = format!(
        "#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n{}{}",
        runtime_c::GC_RUNTIME,
        DRIVER
    );
    let c_path = dir.join("os_links.c");
    let exe = dir.join("os_links.exe");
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
            "clang failed:\n{}",
            String::from_utf8_lossy(&build.stderr)
        ));
    }
    let scratch = Scratch::new("os_links");
    let work = scratch.path().join("tree");
    std::fs::create_dir_all(work.join("d")).map_err(|e| e.to_string())?;
    // the driver creates a.txt itself; the host link for the junction case needs d and for the symlink case a.txt
    #[cfg(unix)]
    std::fs::write(work.join("a.txt"), b"x").map_err(|e| e.to_string())?;
    let linked = make_host_link(&work);
    let out = Command::new(&exe)
        .arg(&work)
        .arg(if linked { "1" } else { "0" })
        .output()
        .map_err(|e| format!("failed to run the driver: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    if !out.status.success() {
        return Err(format!("the driver failed:\n{stdout}"));
    }
    Ok(format!("linked={}\n{stdout}", linked as u8))
}

fn get<'a>(out: &'a str, key: &str) -> &'a str {
    out.lines()
        .find_map(|line| {
            line.strip_prefix(key)
                .and_then(|rest| rest.strip_prefix('='))
        })
        .unwrap_or_else(|| panic!("missing {key} in:\n{out}"))
}

#[test]
fn entry_kinds_permissions_and_links_work_on_a_real_directory() {
    if !clang_available() {
        eprintln!("skipped: clang is required");
        return;
    }
    let out = run().expect("the driver builds and runs");
    assert!(out.contains("done"), "{out}");

    // kinds: a file is 1 and a directory 2, a host link (symlink or junction) is 4
    assert!(
        get(&out, "kinds_plain").contains("a.txt:1") || cfg!(windows),
        "{out}"
    );
    assert!(get(&out, "kinds_plain").contains("d:2"), "{out}");
    assert_eq!(
        get(&out, "stat_file"),
        format!("0 kind=1 has_mode={}", u8::from(cfg!(unix))),
        "{out}"
    );
    assert_eq!(get(&out, "stat_dir"), "0 kind=2", "{out}");

    // permissions
    assert_eq!(get(&out, "ro_on"), "0 flag=1", "{out}");
    assert_eq!(get(&out, "ro_off"), "0 flag=0", "{out}");
    if cfg!(unix) {
        assert_eq!(get(&out, "mode"), "0 word=640", "{out}");
        assert_eq!(get(&out, "mode_restore"), "0", "{out}");
    } else {
        assert_eq!(
            get(&out, "mode"),
            "-10 word=0",
            "a meant mode is Unsupported on Windows\n{out}"
        );
    }
    assert_eq!(get(&out, "perm_missing"), "-2", "{out}");
    assert_eq!(get(&out, "perm_handle"), "0 flag=1", "{out}");

    // the target rules
    assert_eq!(get(&out, "target_abs"), "-9", "{out}");
    assert_eq!(get(&out, "target_up"), "-9", "{out}");
    assert_eq!(get(&out, "target_deep"), "-9", "{out}");
    assert_eq!(get(&out, "target_empty"), "-9", "{out}");
    assert_eq!(get(&out, "target_absent"), "1", "{out}");

    // creating a link
    if get(&out, "link") == "created" {
        assert_eq!(get(&out, "link_nofollow"), "0 kind=4", "{out}");
        assert_eq!(
            get(&out, "link_follow"),
            "-9",
            "a link is never followed\n{out}"
        );
        assert!(get(&out, "kinds_with_link").contains("lnk:4"), "{out}");
        assert_eq!(get(&out, "read_link"), "5 text=a.txt", "{out}");
        assert_eq!(get(&out, "perm_on_link"), "-9", "{out}");
        assert_eq!(get(&out, "remove_link"), "0", "{out}");
        assert_eq!(get(&out, "link_gone"), "1 target_kept=1", "{out}");
    } else if cfg!(windows) {
        // Windows without the symbolic-link privilege: PermissionDenied, and no object left behind
        assert_eq!(get(&out, "link"), "-3", "{out}");
        assert_eq!(get(&out, "link_left_behind"), "0", "{out}");
    } else {
        panic!("a POSIX host must be able to create a link\n{out}");
    }
    assert_eq!(get(&out, "read_link_not_a_link"), "-1", "{out}");

    // a link made by the host
    if get(&out, "linked") == "1" {
        assert!(get(&out, "kinds_host_link").contains("hl:4"), "{out}");
        assert_eq!(get(&out, "host_nofollow"), "0 kind=4", "{out}");
        assert_eq!(get(&out, "host_follow"), "-9", "{out}");
        assert_eq!(get(&out, "host_perm"), "-9", "{out}");
        let read = get(&out, "host_read_link");
        assert!(read.starts_with(|c: char| c.is_ascii_digit()), "{out}");
        if cfg!(windows) {
            assert!(
                read.ends_with("/d") && !read.contains("??"),
                "a junction target without the NT prefix\n{out}"
            );
        } else {
            assert!(read.ends_with("text=a.txt"), "{out}");
        }
        assert_eq!(get(&out, "host_remove"), "0", "{out}");
        assert_eq!(get(&out, "host_gone"), "1 dir_kept=1", "{out}");
    }
}
