//! Phase 59 section 2.4 item 5: the Unicode property tables are linked into a program only when the
//! program reaches a property query. A program that only iterates and uses the ASCII family carries none
//! of them; a program that asks a property through a helper module carries the tables. The check reads
//! the executable's bytes for the generator's marker: a Windows executable has no symbol table for
//! `llvm-nm` to list.
use std::path::{Path, PathBuf};
use std::process::Command;
use test_support::scratch::Scratch;

const PLAIN: &str = r#"import std.text as text;

function main(): void {
    let n: u32 = 0;
    for c of text.chars("aé€") {
        n = n + text.scalar(c);
    }
    println(n);
    println(text.is_ascii_digit('7'));
}
"#;

const PROPERTY_MAIN: &str = r#"import helper;

function main(): void {
    println(helper.kind('É'));
}
"#;

const PROPERTY_HELPER: &str = r#"import std.text as text;

export function kind(read c: char): string {
    if (text.is_uppercase(c)) {
        return "upper";
    }
    return "other";
}
"#;

/// The marker `scripts/gen_ucd.py` writes into the tables.
const TABLE_MARKER: &[u8] = b"Unicode 18.0.0 tables";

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
fn unicode_tables_are_linked_only_when_a_property_is_reached() {
    let plain = Scratch::new("text_link_plain");
    let main = plain.path().join("main.tn");
    std::fs::write(&main, PLAIN).unwrap();
    let (bytes, out) = build_and_run(plain.path(), &main);
    assert_eq!(
        out,
        "8694
true
"
    );
    assert!(
        !contains(&bytes, TABLE_MARKER),
        "an iteration-only program carries the Unicode tables"
    );

    let property = Scratch::new("text_link_property");
    let main = property.path().join("main.tn");
    std::fs::write(&main, PROPERTY_MAIN).unwrap();
    std::fs::write(property.path().join("helper.tn"), PROPERTY_HELPER).unwrap();
    let (bytes, out) = build_and_run(property.path(), &main);
    assert_eq!(
        out,
        "upper
"
    );
    assert!(
        contains(&bytes, TABLE_MARKER),
        "a program reaching a property lacks the Unicode tables"
    );
}

#[test]
fn unicode_text_operations_link_independently_of_scalar_properties() {
    let scratch = Scratch::new("text_link_normalization");
    let main = scratch.path().join("main.tn");
    std::fs::write(
        &main,
        r#"import std.text as text;
import alloc.string as strings;

function main(): void {
    let nfc = text.normalize_unicode("e\u{301}", text.NormalizationForm.NFC);
    println(nfc.as_slice().equals(strings.string_view("é")));
    println(text.grapheme_count("👩‍🔬x"));
}
"#,
    )
    .unwrap();
    let (bytes, out) = build_and_run(scratch.path(), &main);
    assert_eq!(out, "true\n2\n");
    assert!(!contains(&bytes, TABLE_MARKER));
}

#[test]
fn regex_graphemes_link_without_a_text_import() {
    let scratch = Scratch::new("text_link_regex_grapheme");
    let main = scratch.path().join("main.tn");
    std::fs::write(
        &main,
        r#"import std.regex as regex;

function main(): i32 {
    let cluster = try regex.compile("^\\X$") else { return 1; };
    let found = try cluster.find("e\u{301}") else { return 2; };
    match (found) {
        some(value) => { println(value.span.end); },
        none => { return 3; },
    }
    return 0;
}
"#,
    )
    .unwrap();
    let (bytes, out) = build_and_run(scratch.path(), &main);
    assert_eq!(out, "3\n");
    assert!(!contains(&bytes, TABLE_MARKER));
}
