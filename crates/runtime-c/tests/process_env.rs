//! Phase 51 section 2.10: the process bootstrap and environment provider
//! (`tn_process_init`, `tn_process_arg_*`, `tn_env_*`, `tn_cwd_*`).
//!
//! The driver is a C program built against the shared runtime text and run with real arguments and
//! environment variables, so the Windows branch reads the real wide command line and environment
//! block. The POSIX branch is type-checked on every platform by `posix_backend.rs` and executed
//! only on a POSIX host.
//!
//! Skipped when `clang` is not on `PATH`, like the repository's other runtime tests.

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
    // See `os_files.rs`: an override for a cross-built test binary.
    match std::env::var_os("TN_TEST_REPO_ROOT") {
        Some(root) => PathBuf::from(root),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(".."),
    }
}

/// Builds a driver whose `main` calls `tn_process_init` and then runs `body`.
fn build(name: &str, body: &str) -> Option<PathBuf> {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return None;
    }
    let dir = repo_root().join("target").join("runtime_c_tests");
    std::fs::create_dir_all(&dir).unwrap();
    let source = format!(
        "#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n{}\n\
         static void show(uint64_t ptr, uint64_t len) {{ fwrite((const char*)(uintptr_t)ptr, 1, (size_t)len, stdout); }}\n\
         int main(int argc, char** argv) {{\n    tn_process_init(argc, argv);\n{}\n    return 0;\n}}\n",
        runtime_c::GC_RUNTIME,
        body
    );
    let c_path = dir.join(format!("{name}.c"));
    let exe = dir.join(format!("{name}.exe"));
    std::fs::write(&c_path, source).unwrap();
    let build = Command::new("clang")
        .arg(&c_path)
        .arg("-O0")
        .arg("-Wno-deprecated-declarations")
        .args(cfg!(target_os = "linux").then_some("-lm"))
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "clang failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    Some(exe)
}

const ARGS: &str = r#"
    uint64_t n = tn_process_arg_count();
    printf("%llu\n", (unsigned long long)n);
    for (uint64_t i = 0; i < n; i++) {
        printf("[");
        show(tn_process_arg_ptr(i), tn_process_arg_len(i));
        printf("]\n");
    }
"#;

#[test]
fn the_arguments_keep_spaces_quotes_and_empty_values() {
    let Some(exe) = build("process_args", ARGS) else {
        return;
    };
    let run = Command::new(&exe)
        .args([
            "plain",
            "two words",
            "",
            "q\"uote",
            "back\\slash",
            "caf\u{e9}",
        ])
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "7", "{out}");
    // The program name is whatever the OS delivered; only its tail is asserted.
    assert!(lines[1].contains("process_args"), "{out}");
    assert_eq!(
        &lines[2..],
        [
            "[plain]",
            "[two words]",
            "[]",
            "[q\"uote]",
            "[back\\slash]",
            "[caf\u{e9}]"
        ]
    );
}

const ENV: &str = r#"
    int64_t at = (int64_t)tn_env_find((uint64_t)(uintptr_t)"TN_ENV_PROBE", 12) - 1;
    printf("probe=%lld\n", (long long)at);
    if (at >= 0) {
        printf("value=[");
        show(tn_env_value_ptr((uint64_t)at), tn_env_value_len((uint64_t)at));
        printf("]\n");
    }
    printf("empty=%lld\n", (long long)((int64_t)tn_env_find((uint64_t)(uintptr_t)"TN_ENV_EMPTY", 12) - 1));
    printf("missing=%lld\n", (long long)((int64_t)tn_env_find((uint64_t)(uintptr_t)"TN_ENV_NOPE", 11) - 1));
    printf("bad_empty=%lld\n", (long long)((int64_t)tn_env_find((uint64_t)(uintptr_t)"", 0) - 1));
    printf("bad_eq=%lld\n", (long long)((int64_t)tn_env_find((uint64_t)(uintptr_t)"A=B", 3) - 1));
    printf("lower=%lld\n", (long long)((int64_t)tn_env_find((uint64_t)(uintptr_t)"tn_env_probe", 12) - 1));
    printf("count_positive=%d\n", tn_env_count() > 0);
"#;

#[test]
fn a_variable_is_found_by_exact_name_and_invalid_names_are_not_variables() {
    let Some(exe) = build("process_env", ENV) else {
        return;
    };
    let run = Command::new(&exe)
        .env("TN_ENV_PROBE", "caf\u{e9} value")
        .env("TN_ENV_EMPTY", "")
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n");
    assert!(!out.contains("probe=-1"), "{out}");
    assert!(out.contains("value=[caf\u{e9} value]"), "{out}");
    assert!(
        !out.lines().any(|l| l == "empty=-1"),
        "an empty value is still a variable\n{out}"
    );
    assert!(out.contains("missing=-1"), "{out}");
    assert!(out.contains("bad_empty=-1"), "{out}");
    assert!(out.contains("bad_eq=-1"), "{out}");
    assert!(out.contains("count_positive=1"), "{out}");
    if cfg!(windows) {
        assert!(
            !out.contains("lower=-1"),
            "Windows names are case-insensitive\n{out}"
        );
    } else {
        assert!(
            out.contains("lower=-1"),
            "other targets compare exactly\n{out}"
        );
    }
}

const CWD: &str = r#"
    uint64_t n = tn_cwd_fetch();
    printf("len=%llu\n[", (unsigned long long)n);
    show(tn_cwd_ptr(), n);
    printf("]\n");
"#;

#[test]
fn the_working_directory_is_read_at_the_call() {
    let Some(exe) = build("process_cwd", CWD) else {
        return;
    };
    let dir = repo_root().join("target").join("runtime_c_tests");
    let run = Command::new(&exe).current_dir(&dir).output().unwrap();
    let out = String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n");
    let shown = out
        .lines()
        .nth(1)
        .unwrap_or("")
        .trim_start_matches('[')
        .trim_end_matches(']');
    assert!(shown.ends_with("runtime_c_tests"), "{out}");
}

/// A POSIX argument that is not UTF-8 becomes U+FFFD; a Windows command line cannot carry one.
#[cfg(unix)]
#[test]
fn an_invalid_utf8_byte_becomes_the_replacement_character() {
    use std::os::unix::ffi::OsStrExt;
    let Some(exe) = build("process_lossy", ARGS) else {
        return;
    };
    let arg = std::ffi::OsStr::from_bytes(b"a\xffb");
    let run = Command::new(&exe).arg(arg).output().unwrap();
    let out = String::from_utf8_lossy(&run.stdout);
    assert!(out.contains("[a\u{fffd}b]"), "{out}");
}

const EXACT: &str = r#"
    uint64_t n = tn_process_arg_count();
    for (uint64_t i = 1; i < n; i++) {
        const unsigned char* b = (const unsigned char*)(uintptr_t)tn_process_arg_raw_ptr(i);
        uint64_t l = tn_process_arg_raw_len(i);
        printf("arg=");
        for (uint64_t k = 0; k < l; k++) printf("%02x", b[k]);
        printf("\n");
    }
    int64_t at = (int64_t)tn_env_find_raw((uint64_t)(uintptr_t)"TN_EXACT", 8) - 1;
    printf("found=%d\n", at >= 0);
    if (at >= 0) {
        const unsigned char* v = (const unsigned char*)(uintptr_t)tn_env_value_raw_ptr((uint64_t)at);
        uint64_t vl = tn_env_value_raw_len((uint64_t)at);
        printf("value=");
        for (uint64_t k = 0; k < vl; k++) printf("%02x", v[k]);
        printf("\n");
    }
    printf("lower=%d\n", (int64_t)tn_env_find_raw((uint64_t)(uintptr_t)"tn_exact", 8) != 0);
    printf("bad_empty=%d\n", (int64_t)tn_env_find_raw((uint64_t)(uintptr_t)"", 0) != 0);
    printf("bad_eq=%d\n", (int64_t)tn_env_find_raw((uint64_t)(uintptr_t)"A=B", 3) != 0);
    {
        uint64_t cl = tn_cwd_fetch_raw();
        printf("cwd_len_positive=%d\n", cl > 0);
    }
"#;

/// The exact form carries what the lossy one replaces: bytes that are not UTF-8 on POSIX, an
/// unpaired surrogate (as WTF-8) on Windows. The lookup by exact name follows the target's case rule.
#[test]
fn the_exact_form_keeps_what_the_lossy_form_replaces() {
    let Some(exe) = build("process_exact", EXACT) else {
        return;
    };
    #[cfg(unix)]
    let (args, value): (Vec<std::ffi::OsString>, std::ffi::OsString) = {
        use std::os::unix::ffi::OsStringExt;
        (
            vec![
                std::ffi::OsString::from_vec(b"a\xffb".to_vec()),
                std::ffi::OsString::from("caf\u{e9}"),
            ],
            std::ffi::OsString::from_vec(b"v\xfe".to_vec()),
        )
    };
    #[cfg(windows)]
    let (args, value): (Vec<std::ffi::OsString>, std::ffi::OsString) = {
        use std::os::windows::ffi::OsStringExt;
        (
            vec![
                std::ffi::OsString::from_wide(&[0x61, 0xD800, 0x62]),
                std::ffi::OsString::from("caf\u{e9}"),
            ],
            std::ffi::OsString::from_wide(&[0x76, 0xDC00]),
        )
    };
    let run = Command::new(&exe)
        .args(&args)
        .env("TN_EXACT", &value)
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n");
    let get = |key: &str| -> String {
        out.lines()
            .find_map(|l| l.strip_prefix(&format!("{key}=")))
            .unwrap_or_else(|| panic!("no `{key}` line in\n{out}"))
            .to_string()
    };
    let arg_lines: Vec<&str> = out.lines().filter_map(|l| l.strip_prefix("arg=")).collect();
    if cfg!(windows) {
        // a, U+D800 as three bytes (ED A0 80), b; then "café" as UTF-8.
        assert_eq!(arg_lines, ["61eda08062", "636166c3a9"], "{out}");
        assert_eq!(get("value"), "76edb080", "{out}");
        assert_eq!(
            get("lower"),
            "1",
            "Windows names are case-insensitive\n{out}"
        );
    } else {
        assert_eq!(arg_lines, ["61ff62", "636166c3a9"], "{out}");
        assert_eq!(get("value"), "76fe", "{out}");
        assert_eq!(get("lower"), "0", "other targets compare exactly\n{out}");
    }
    assert_eq!(get("found"), "1");
    assert_eq!(get("bad_empty"), "0");
    assert_eq!(get("bad_eq"), "0");
    assert_eq!(get("cwd_len_positive"), "1");
}
