//! Phase 51 rev 31, section 2.18: the exact environment end to end. A TypedNative program built by
//! `tn build` is run with an argument and a variable that are **not valid text** (bytes that are not
//! UTF-8 on POSIX, unpaired surrogates on Windows) and prints the bytes `args_os`, `var_os`,
//! `vars_os` and `current_dir_os` hand back. The lossy `args`/`var` replace those bytes; these must not.
//!
//! Windows and Linux. `TN_TEST_TN` replaces the baked compiler path for a cross-built test binary
//! (`scripts/linux-probe.ps1 -Confinement`).

#![cfg(any(windows, unix))]

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use test_support::scratch::Scratch;

const PROGRAM: &str = r#"import std.context;
import std.env;
import std.env.OsVar;
import std.path.Path;
import alloc.array;
import alloc.string as text;

// A label, then the bytes of a path as decimal numbers separated by commas.
function dump(label: string, read bytes: Slice<u8>): void {
    print(label);
    print("=");
    let write i: usize = 0;
    while (i < bytes.len()) {
        print(bytes[i]);
        print(",");
        i = i + 1;
    }
    println("");
}

function typed(read view: std.env.EnvironmentView): i32 {
    match (std.env.arg_or<i32>(view, 1, 42)) {
        Err(.NotText) => {}, _ => { return 1; },
    }
    match (std.env.var_or<i32>(view, "TN_EXACT", 42)) {
        Err(.NotText) => {}, _ => { return 2; },
    }
    match (std.env.arg_as<u8>(view, 2)) {
        Err(.Parse(_)) => {}, _ => { return 3; },
    }
    let signed = try std.env.arg_as<i32>(view, 3) else { return 4; };
    let flag = try std.env.arg_or<bool>(view, 4, false) else { return 5; };
    let env = try std.env.var_or<u16>(view, "TN_TYPED_COUNT", 0) else { return 6; };
    if (signed != -15 || !flag || env != 65535) { return 7; }
    match (std.env.arg_or<u8>(view, 5, 0)) {
        Err(.Parse(.OutOfRange)) => {}, _ => { return 8; },
    }
    match (std.env.arg_or<i32>(view, 6, 0)) {
        Err(.Parse(.Empty)) => {}, _ => { return 9; },
    }
    match (std.env.var_or<i32>(view, "TN_TYPED_EMPTY", 7)) {
        Err(.Parse(.Empty)) => {}, _ => { return 10; },
    }
    match (std.env.arg_as<u8>(view, 7)) {
        Err(.Missing) => {}, _ => { return 11; },
    }
    let port = try std.env.arg_or<u16>(view, 7, 8080) else { return 12; };
    let debug = try std.env.var_or<bool>(view, "TN_EXACT_NOPE", true) else { return 13; };
    if (port != 8080 || !debug) { return 14; }
    return 0;
}

function main(ctx: std.context.ProcessContext): void {
    let args = ctx.environment.args_os();
    let write i: usize = 1;
    println(typed(ctx.environment));
    // Only the original two OS strings need a byte dump.
    while (i < args.len() && i < 3) {
        dump("arg", args.slice()[i].as_slice().as_bytes());
        i = i + 1;
    }
    let key = Path.from_str("TN_EXACT");
    match (ctx.environment.var_os(key.as_slice())) {
        some(value) => { dump("value", value.as_slice().as_bytes()); },
        none => { println("value=none"); },
    }
    let missing = Path.from_str("TN_EXACT_NOPE");
    match (ctx.environment.var_os(missing.as_slice())) {
        some(_) => { println("missing=found"); },
        none => { println("missing=none"); },
    }
    let vars = ctx.environment.vars_os();
    let write j: usize = 0;
    let write seen = false;
    while (j < vars.len()) {
        if (vars.slice()[j].name.as_slice().equals(key.as_slice())) {
            dump("vars_value", vars.slice()[j].value.as_slice().as_bytes());
            seen = true;
        }
        j = j + 1;
    }
    println(seen);
    match (ctx.environment.current_dir_os()) {
        some(dir) => { println(dir.len() > 0); },
        none => { println("cwd=none"); },
    }
    // The lossy form of the same argument replaces what is not text.
    let lossy = ctx.environment.args();
    println(lossy.len() == args.len());
}
"#;

fn tn_path() -> PathBuf {
    match std::env::var_os("TN_TEST_TN") {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(env!("CARGO_BIN_EXE_tn")),
    }
}

fn build(scratch: &Path) -> PathBuf {
    let source = scratch.join("env_exact.tn");
    std::fs::write(&source, PROGRAM).unwrap();
    let exe = scratch.join("env_exact.exe");
    let out = Command::new(tn_path())
        .current_dir(scratch)
        .arg("build")
        .arg("-o")
        .arg(&exe)
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    exe
}

#[cfg(unix)]
fn exact_inputs() -> (Vec<OsString>, OsString) {
    use std::os::unix::ffi::OsStringExt;
    (
        vec![
            OsString::from_vec(b"a\xffb".to_vec()),
            OsString::from("caf\u{e9}"),
        ],
        OsString::from_vec(b"v\xfe".to_vec()),
    )
}

#[cfg(windows)]
fn exact_inputs() -> (Vec<OsString>, OsString) {
    use std::os::windows::ffi::OsStringExt;
    (
        vec![
            OsString::from_wide(&[0x61, 0xD800, 0x62]),
            OsString::from("caf\u{e9}"),
        ],
        OsString::from_wide(&[0x76, 0xDC00]),
    )
}

#[test]
fn the_exact_environment_keeps_what_is_not_text() {
    let s = Scratch::new("os_env_exact");
    let exe = build(s.path());
    let (args, value) = exact_inputs();
    let out = Command::new(&exe)
        .args(&args)
        .args(["-15", "true", "256", ""])
        .env("TN_TYPED_COUNT", "65535")
        .env("TN_TYPED_EMPTY", "")
        .env_remove("TN_EXACT_NOPE")
        .env("TN_EXACT", &value)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(
        out.status.success(),
        "{text}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: Vec<&str> = text.lines().collect();
    let expected: Vec<&str> = if cfg!(windows) {
        vec![
            "0",
            // a, U+D800 as the three bytes ED A0 80, b
            "arg=97,237,160,128,98,",
            // "café" as UTF-8
            "arg=99,97,102,195,169,",
            // v, U+DC00 as ED B0 80
            "value=118,237,176,128,",
            "missing=none",
            "vars_value=118,237,176,128,",
            "true",
            "true",
            "true",
        ]
    } else {
        vec![
            "0",
            "arg=97,255,98,",
            "arg=99,97,102,195,169,",
            "value=118,254,",
            "missing=none",
            "vars_value=118,254,",
            "true",
            "true",
            "true",
        ]
    };
    assert_eq!(lines, expected, "{text}");
}
