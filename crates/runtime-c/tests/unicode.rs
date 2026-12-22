//! Phase 59 section 2.4: the Unicode fragment (`UNICODE_RUNTIME`) answers character properties from the
//! tables `scripts/gen_ucd.py` generates (the generator checks the tables against the UCD files and
//! Python's `unicodedata`; this test checks the C lookups).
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
fn unicode_lookups_match_the_tables() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let scratch = Scratch::new("runtime_unicode");
    let driver = r#"
#include <stdio.h>
#define GC(cp) (long long)tn_uc_general_category(cp)
#define P(cp, w) (long long)tn_uc_property(cp, w)
#define M(cp, w) (long long)tn_uc_map(cp, w)
int main(void) {
    /* Lu=0 Ll=1 Lt=2 Lo=4 Nd=8 Sc=19 Zs=22 Co=28 Cn=29 */
    printf("gc %lld %lld %lld %lld %lld %lld %lld %lld %lld\n", GC(0x41), GC(0x61), GC(0x1C5), GC(0x4E00),
           GC(0x35), GC(0x20AC), GC(0x20), GC(0xE000), GC(0x378));
    printf("gc-edges %lld %lld %lld %lld %lld\n", GC(0x40), GC(0x5A), GC(0x5B), GC(0x10FFFF), GC(-1));
    printf("cjk %lld %lld %lld\n", GC(0x4DFF), GC(0x9FFF), GC(0xA000));
    printf("prop %lld %lld %lld %lld %lld %lld\n", P(0xAA, 0), P(0x3000, 1), P(0x41, 2), P(0x61, 3),
           P(0x378, 0), P(0x41, 9));
    printf("digit %lld %lld %lld %lld\n", (long long)tn_uc_digit_value(0x966),
           (long long)tn_uc_digit_value(0xFF19), (long long)tn_uc_digit_value(0x39),
           (long long)tn_uc_digit_value(0x41));
    printf("map %llX %llX %llX %llX %llX %llX %llX\n", M(0xDF, 0), M(0x1C6, 2), M(0x1C6, 0), M(0x212A, 3),
           M(0x130, 1), M(0x61, 0), M(0x41, 9));
    printf("version %.*s\n", (int)tn_uc_version_len(), (const char*)tn_uc_version_ptr());
    return 0;
}
"#;
    let source = format!("{}\n{}", runtime_c::UNICODE_RUNTIME, driver);
    let c_path = scratch.path().join("unicode.c");
    let exe = scratch.path().join("unicode.exe");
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
    assert!(run.status.success(), "unicode run failed");
    let out = String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n");
    assert_eq!(
        out,
        "gc 0 1 2 4 8 19 22 28 29\n\
         gc-edges 17 0 13 29 29\n\
         cjk 21 4 4\n\
         prop 1 1 1 1 0 0\n\
         digit 0 9 9 -1\n\
         map DF 1C5 1C4 6B 69 41 41\n\
         version 18.0.0\n"
    );
}
