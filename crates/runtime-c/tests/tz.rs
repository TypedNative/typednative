//! Phase 58 section 2.6: the zone fragment (`TZ_RUNTIME`) answers lookups, offsets and local-time
//! disambiguation from the embedded tzdb tables. The tables themselves are cross-checked against
//! zic/zdump by `scripts/gen_tzdata.py --cross-check-wsl`; this test checks the C evaluator.
//!
//! Skipped when `clang` is not on `PATH`, like the repository's other runtime tests.

use std::process::Command;
use test_support::scratch::Scratch;

fn clang_available() -> bool {
    Command::new("clang")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[test]
fn zone_lookup_offsets_and_local_disambiguation() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let scratch = Scratch::new("runtime_tz");
    let driver = r#"
#include <stdio.h>
int64_t tn_tz_lookup(const uint8_t* name, int64_t len);
static int64_t id(const char* name) { return tn_tz_lookup((const uint8_t*)name, (int64_t)strlen(name)); }
int main(void) {
    int64_t utc = id("UTC");
    int64_t ny = id("America/New_York");
    int64_t lh = id("Australia/Lord_Howe");
    printf("lookup %d %d %d %lld %lld\n", utc >= 0, ny >= 0, lh >= 0,
           (long long)id("america/new_york"), (long long)id(""));
    printf("utc %lld\n", (long long)tn_tz_offset_at(utc, 1782907200LL));
    printf("ny %lld %lld %lld\n", (long long)tn_tz_offset_at(ny, 1782907200LL),
           (long long)tn_tz_offset_at(ny, 4118083200LL), (long long)tn_tz_offset_at(ny, 4103654400LL));
    printf("lh %lld\n", (long long)tn_tz_offset_at(lh, 1768435200LL));
    int64_t gap = 1772937000LL, overlap = 1793496600LL, plain = 1782907200LL;
    printf("gap %lld %lld %lld\n", (long long)tn_tz_local_count(ny, gap),
           (long long)tn_tz_local_offset(ny, gap, 0), (long long)tn_tz_local_offset(ny, gap, 1));
    printf("overlap %lld %lld %lld\n", (long long)tn_tz_local_count(ny, overlap),
           (long long)tn_tz_local_offset(ny, overlap, 0), (long long)tn_tz_local_offset(ny, overlap, 1));
    printf("plain %lld %lld\n", (long long)tn_tz_local_count(ny, plain),
           (long long)tn_tz_local_offset(ny, plain, 0));
    printf("name %.*s\n", (int)tn_tz_name_len(ny), (const char*)tn_tz_name_ptr(ny));
    printf("version %.*s\n", (int)tn_tz_version_len(), (const char*)tn_tz_version_ptr());
    return 0;
}
"#;
    let source = format!("{}\n{}", runtime_c::TZ_RUNTIME, driver);
    let c_path = scratch.path().join("tz.c");
    let exe = scratch.path().join("tz.exe");
    std::fs::write(&c_path, source).unwrap();
    let build = Command::new("clang")
        .arg(&c_path)
        .arg("-O1")
        .arg("-Wall")
        .arg("-Wextra")
        .arg("-Werror")
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "clang failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&exe).output().unwrap();
    assert!(run.status.success(), "tz run failed");
    let out = String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n");
    assert_eq!(
        out,
        "lookup 1 1 1 -1 -1\n\
         utc 0\n\
         ny -14400 -14400 -18000\n\
         lh 39600\n\
         gap 0 -18000 -14400\n\
         overlap 2 -14400 -18000\n\
         plain 1 -14400\n\
         name America/New_York\n\
         version 2026f\n"
    );
}

/// Phase 58 section 2.7 item 1 on POSIX: the `localtime` link target names the zone; when it is not a
/// link (a copied file) or names no known zone, the first line of the `timezone` file does.
#[cfg(unix)]
#[test]
fn posix_system_zone_reads_the_link_then_the_timezone_file() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let scratch = Scratch::new("runtime_tz_posix");
    let dir = scratch.path();
    std::os::unix::fs::symlink("/usr/share/zoneinfo/Asia/Tokyo", dir.join("link_known")).unwrap();
    std::os::unix::fs::symlink("/usr/share/zoneinfo/No/Such", dir.join("link_unknown")).unwrap();
    std::fs::write(dir.join("copied"), b"TZif").unwrap();
    std::fs::write(dir.join("timezone"), b"  Europe/Paris \n").unwrap();
    std::fs::write(dir.join("timezone_bad"), b"Not/AZone\n").unwrap();
    let driver = format!(
        r#"
#include <stdio.h>
static void show(const char* link, const char* file) {{
    int64_t id = tn_tz_posix_system_id(link, file);
    if (id < 0) {{ printf("none\n"); return; }}
    printf("%.*s\n", (int)tn_tz_name_len(id), (const char*)tn_tz_name_ptr(id));
}}
int main(void) {{
    show("{d}/link_known", "{d}/timezone");
    show("{d}/link_unknown", "{d}/timezone");
    show("{d}/copied", "{d}/timezone");
    show("{d}/missing", "{d}/timezone");
    show("{d}/copied", "{d}/timezone_bad");
    show("{d}/missing", "{d}/missing");
    return 0;
}}
"#,
        d = dir.display()
    );
    let source = format!("{}\n{}", runtime_c::TZ_RUNTIME, driver);
    let c_path = dir.join("tz_posix.c");
    let exe = dir.join("tz_posix");
    std::fs::write(&c_path, source).unwrap();
    let build = Command::new("clang")
        .arg(&c_path)
        .args(["-O1", "-Wall", "-Wextra", "-Werror", "-o"])
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "clang failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&exe).output().unwrap();
    assert!(run.status.success(), "tz_posix run failed");
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "Asia/Tokyo\nEurope/Paris\nEurope/Paris\nEurope/Paris\nnone\nnone\n"
    );
}
