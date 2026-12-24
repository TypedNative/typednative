//! Phase 51 rev 20, section 2.10: `EnvironmentView` end to end - the generated entry captures the
//! arguments and the environment, and the library hands them out as owned strings.
//!
//! The program is built once and run with real arguments and environment variables, because the
//! corpus runner starts programs with neither.

use std::path::{Path, PathBuf};
use std::process::Command;
use test_support::scratch::Scratch;

const PROGRAM: &str = r#"import std.context;
import std.env;
import alloc.array;
import alloc.string;

// The bytes of a string as decimal numbers, so the test does not depend on a text printer.
function show(read s: alloc.string.String): void {
    for b of s.as_slice().as_bytes() {
        print(b);
        print(",");
    }
    println("");
}

function main(ctx: std.context.ProcessContext): void {
    let environment = ctx.environment;
    let args = environment.args();
    println(args.len());
    for a of args {
        show(a);
    }
    match (environment.var("TN_OS_PROBE")) {
        some(v) => { print("probe="); show(v); },
        none => { println("probe=none"); },
    }
    match (environment.var("TN_OS_EMPTY")) {
        some(v) => { println(v.len()); },
        none => { println("empty=none"); },
    }
    match (environment.var("TN_OS_ABSENT")) {
        some(v) => { println("absent=some"); },
        none => { println("absent=none"); },
    }
    match (environment.var("A=B")) {
        some(v) => { println("bad=some"); },
        none => { println("bad=none"); },
    }
    println(environment.vars().len() > 0);
    match (environment.current_dir()) {
        some(d) => { print("cwd="); show(d); },
        none => { println("cwd=none"); },
    }
}
"#;

fn build(scratch: &Path) -> PathBuf {
    let source = scratch.join("env_probe.tn");
    std::fs::write(&source, PROGRAM).unwrap();
    let exe = scratch.join(if cfg!(windows) {
        "env_probe.exe"
    } else {
        "env_probe"
    });
    let compiler =
        std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    let out = Command::new(compiler)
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

/// Decodes the `show` format back to text.
fn decode(line: &str) -> String {
    let bytes: Vec<u8> = line
        .split(',')
        .filter(|n| !n.is_empty())
        .map(|n| n.parse().unwrap())
        .collect();
    String::from_utf8(bytes).unwrap()
}

#[test]
fn a_program_reads_its_arguments_variables_and_working_directory() {
    let s = Scratch::new("os_env");
    let exe = build(s.path());
    let cwd = s.path().join("work");
    std::fs::create_dir_all(&cwd).unwrap();
    let run = Command::new(&exe)
        .current_dir(&cwd)
        .args(["plain", "two words", "", "caf\u{e9}"])
        .env("TN_OS_PROBE", "value \u{e9}")
        .env("TN_OS_EMPTY", "")
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n");
    assert!(
        run.status.success(),
        "{out}\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "5", "the program name and four arguments\n{out}");
    assert!(decode(lines[1]).contains("env_probe"), "{out}");
    assert_eq!(decode(lines[2]), "plain");
    assert_eq!(decode(lines[3]), "two words");
    assert_eq!(decode(lines[4]), "");
    assert_eq!(decode(lines[5]), "caf\u{e9}");
    assert_eq!(
        decode(lines[6].strip_prefix("probe=").unwrap()),
        "value \u{e9}"
    );
    assert_eq!(
        lines[7], "0",
        "an empty value is a variable with no bytes\n{out}"
    );
    assert_eq!(lines[8], "absent=none");
    assert_eq!(lines[9], "bad=none");
    assert_eq!(lines[10], "true");
    let shown = decode(lines[11].strip_prefix("cwd=").unwrap());
    assert!(shown.ends_with("work"), "{out}");
}
