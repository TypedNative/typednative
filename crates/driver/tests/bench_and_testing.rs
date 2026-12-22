//! Phase 51 section 2.9 (`bench`) and Phase 50 section 3.6 (`core.testing`): programs that
//! print timing or terminate on purpose cannot be corpus sidecars, so they run here.
//!
//! `bench` is checked for its shape (the line, the sample count, the allocation count), never
//! for a timing threshold. The failing assertions are checked for the abort status and the
//! `typednative: assertion failed` line on stderr (what `expect_abort` will match).

use std::path::Path;
use std::process::{Command, Output};
use test_support::scratch::Scratch;

fn build_and_run(tag: &str, source: &str, flags: &[&str]) -> Output {
    let s = Scratch::new(tag);
    let src = s.path().join("main.tn");
    std::fs::write(&src, source).unwrap();
    let exe = s.path().join("main.exe");
    let build = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(s.path())
        .arg("build")
        .args(flags)
        .arg("-o")
        .arg(&exe)
        .arg(&src)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "build failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    run(&exe)
}

fn run(exe: &Path) -> Output {
    Command::new(exe).output().unwrap()
}

const BENCH: &str = "\
import std.time;
import alloc.array;

function churn(): usize {
    let a = array.Array<i32>.with_capacity(8);
    a.push(1);
    return a.len();
}

function main(): void {
    let pure = time.bench(`pure`, 100, 5, () => 7);
    let alloc = time.bench(`alloc`, 100, 5, () => churn());
    print(pure.samples);
    print(` `);
    print(pure.allocations_per_iter);
    print(` `);
    print(alloc.allocations_per_iter);
}
";

#[test]
fn bench_reports_one_line_per_call_with_the_sample_count_and_allocations() {
    let out = build_and_run("bench_shape", BENCH, &["-O"]);
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[0].starts_with("pure: median "), "{text}");
    assert!(lines[0].contains(", samples 5, allocs/iter 0"), "{text}");
    assert!(lines[1].starts_with("alloc: median "), "{text}");
    // The summary: 5 samples, a pure closure allocates nothing, an allocating one at least once.
    let last: Vec<&str> = lines[2].split(' ').collect();
    assert_eq!(last[0], "5", "{text}");
    assert_eq!(last[1], "0", "{text}");
    assert!(last[2].parse::<u64>().unwrap() >= 1, "{text}");
}

const ASSERTS_PASS: &str = "\
import core.testing;

function main(): void {
    testing.assert(1 + 1 == 2);
    testing.assert(true, `never printed`);
    testing.assert_eq(3, 3);
    testing.assert_eq(7, 7, `never printed`);
    print(`ok`);
}
";

#[test]
fn passing_assertions_return_normally() {
    let out = build_and_run("assert_pass", ASSERTS_PASS, &[]);
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "ok");
}

fn failing(body: &str) -> String {
    format!("import core.testing;\nfunction main(): void {{\n{body}\n}}\n")
}

#[test]
fn a_failing_assertion_terminates_with_the_assertion_line_on_stderr() {
    for (tag, body, needle) in [
        (
            "assert_false",
            "    testing.assert(1 == 2);",
            "typednative: assertion failed\n",
        ),
        (
            "assert_message",
            "    testing.assert(false, `custom note`);",
            "typednative: assertion failed\n",
        ),
        (
            "assert_eq_fail",
            "    testing.assert_eq(3, 4);",
            "typednative: assertion failed: left != right",
        ),
    ] {
        let out = build_and_run(tag, &failing(body), &[]);
        assert!(!out.status.success(), "{tag}: must terminate");
        let err = String::from_utf8_lossy(&out.stderr).replace("\r\n", "\n");
        assert!(err.contains(needle), "{tag}: stderr was {err}");
    }
    // The optional message is written before the abort.
    let out = build_and_run(
        "assert_message_text",
        &failing("    testing.assert(false, `custom note`);"),
        &[],
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("custom note"));
}

const NO_LEAK: &str = "\
import core.testing;
import alloc.array;

function main(): void {
    testing.assert_no_leak(() => {
        let a = array.Array<i32>.with_capacity(4);
        a.push(1);
    });
    print(`clean`);
}
";

#[test]
fn assert_no_leak_passes_under_no_gc_and_refuses_a_collecting_build() {
    let out = build_and_run("no_leak_nogc", NO_LEAK, &["--no-gc"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "clean");

    let out = build_and_run("no_leak_collecting", NO_LEAK, &[]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("assert_no_leak needs the no-GC mode"), "{err}");
}
