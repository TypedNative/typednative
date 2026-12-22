//! Phase 58 section 2.6 item 5: the zone data is linked into a program only when the program reaches a
//! zone operation. A program that uses only `Date` carries none of it; a program that calls `zone(...)`
//! through a helper module carries the table. The check reads the executable's bytes for a zone name of
//! the embedded table: a Windows executable has no symbol table for `llvm-nm` to list.
use std::path::{Path, PathBuf};
use std::process::Command;
use test_support::scratch::Scratch;

const DATE_ONLY: &str = r#"import std.date as dt;

function main(): void {
    let d = try dt.date(2026, 3, 8) else (let e) { return; };
    println(dt.day_of_year(d));
}
"#;

const ZONE_MAIN: &str = r#"import helper;

function main(): void {
    println(helper.name_of("US/Eastern"));
}
"#;

const ZONE_HELPER: &str = r#"import std.date as dt;

export function name_of(name: string): string {
    let z = try dt.zone(name) else (let e) { return "unknown"; };
    return dt.zone_name(z);
}
"#;

/// A zone name that only the embedded table spells.
const TABLE_MARKER: &[u8] = b"Australia/Lord_Howe";

fn tn_path() -> PathBuf {
    match std::env::var_os("TN_TEST_TN") {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(env!("CARGO_BIN_EXE_tn")),
    }
}

fn build_and_run(dir: &Path, main: &Path) -> (Vec<u8>, String) {
    let exe = dir.join("prog.exe");
    let out = Command::new(tn_path())
        .current_dir(dir)
        .args(["build", "-o"])
        .arg(&exe)
        .arg(main)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let run = Command::new(&exe).output().unwrap();
    assert!(run.status.success(), "program failed");
    (
        std::fs::read(&exe).unwrap(),
        String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n"),
    )
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn zone_data_is_linked_only_when_a_zone_operation_is_reached() {
    let plain = Scratch::new("date_link_plain");
    let main = plain.path().join("main.tn");
    std::fs::write(&main, DATE_ONLY).unwrap();
    let (bytes, out) = build_and_run(plain.path(), &main);
    assert_eq!(out, "67\n");
    assert!(
        !contains(&bytes, TABLE_MARKER),
        "a Date-only program carries the zone table"
    );

    let zoned = Scratch::new("date_link_zoned");
    let main = zoned.path().join("main.tn");
    std::fs::write(&main, ZONE_MAIN).unwrap();
    std::fs::write(zoned.path().join("helper.tn"), ZONE_HELPER).unwrap();
    let (bytes, out) = build_and_run(zoned.path(), &main);
    assert_eq!(out, "America/New_York\n");
    assert!(
        contains(&bytes, TABLE_MARKER),
        "a program reaching zone() lacks the zone table"
    );
}
