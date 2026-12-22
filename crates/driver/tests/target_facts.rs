//! Phase 33 §13 / Phase 42 §14: the target facts (`target.os`, `target.arch`, `target.abi`,
//! `target.pointer_bits`, `target.endian`) are compile-time constants of the configured
//! `--target-triple`. The corpus fixtures cover what the host can run; these tests read the
//! MIR of one program for several triples, which no host executes.

use std::process::Command;

mod common;
use common::{write_file, Tree};

const PROGRAM: &str = "\
const BITS: usize = target.pointer_bits;

when (target.os == \"windows\") {
    function name(): i32 { return 1; }
} else {
    function name(): i32 { return 2; }
}

function main(): void {
    println(target.os);
    println(target.arch);
    println(target.abi);
    println(target.endian);
    println(BITS);
    println(name());
    if (target.pointer_bits == 64) { println(\"wide\"); } else { println(\"narrow\"); }
    when (target.os == \"linux\" || target.os == \"freebsd\") { println(\"posix\"); } else { println(\"other\"); }
}
";

/// The `Println(..)` lines of the MIR of [`PROGRAM`] for `triple`, or the diagnostics.
fn printed_for(name: &str, triple: &str) -> Vec<String> {
    let tree = Tree::new(name);
    write_file(&tree.join("main.tn"), PROGRAM);
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(tree.as_ref())
        .arg("check")
        .arg(format!("--target-triple={triple}"))
        .arg("--emit-mir")
        .arg(tree.join("main.tn"))
        .output()
        .expect("launch tn");
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.status.success(), "{triple}: {text}");
    text.lines()
        .filter_map(|line| line.split("= Println(").nth(1))
        .map(|rest| rest.trim_end_matches(')').to_string())
        .collect()
}

#[test]
fn a_windows_target_reads_as_windows() {
    let printed = printed_for("target_facts_windows", "x86_64-pc-windows-msvc");
    // `name()` is a call, so its value is a temporary; the rest are folded constants.
    assert_eq!(
        printed[..5],
        ["\"windows\"", "\"x86_64\"", "\"msvc\"", "\"little\"", "64"]
    );
    assert!(printed[5].starts_with('%'), "{printed:?}");
    assert_eq!(printed[6..], ["\"wide\"", "\"other\""]);
}

#[test]
fn a_linux_target_selects_the_other_arms() {
    let printed = printed_for("target_facts_linux", "x86_64-unknown-linux-gnu");
    assert_eq!(printed[0], "\"linux\"");
    assert_eq!(printed[2], "\"gnu\"");
    assert_eq!(printed[6], "\"wide\"");
    assert_eq!(printed[7], "\"posix\"");
}

#[test]
fn a_32_bit_target_narrows_the_width_and_the_item_level_when_follows_the_os() {
    let printed = printed_for("target_facts_i686", "i686-pc-windows-msvc");
    assert_eq!(printed[1], "\"i686\"");
    assert_eq!(printed[4], "32");
    assert_eq!(printed[6], "\"narrow\"");
}

#[test]
fn the_version_of_an_apple_triple_is_dropped_and_darwin_is_macos() {
    let printed = printed_for("target_facts_darwin", "aarch64-apple-darwin23");
    assert_eq!(printed[0], "\"macos\"");
    assert_eq!(printed[1], "\"aarch64\"");
    assert_eq!(printed[2], "\"\"");
}

#[test]
fn a_triple_the_compiler_never_saw_still_has_facts() {
    let printed = printed_for("target_facts_unknown", "riscv32-unknown-none");
    assert_eq!(printed[0], "\"none\"");
    assert_eq!(printed[4], "32");
    assert_eq!(printed[7], "\"other\"");
}

#[test]
fn the_selected_function_of_an_item_level_when_follows_the_target() {
    // `name()` returns 1 on Windows and 2 elsewhere; the callee body shows which one was kept.
    let body = |name: &str, triple: &str| -> String {
        let tree = Tree::new(name);
        write_file(&tree.join("main.tn"), PROGRAM);
        let output = Command::new(env!("CARGO_BIN_EXE_tn"))
            .current_dir(tree.as_ref())
            .arg("check")
            .arg(format!("--target-triple={triple}"))
            .arg("--emit-mir")
            .arg(tree.join("main.tn"))
            .output()
            .expect("launch tn");
        String::from_utf8_lossy(&output.stdout).to_string()
    };
    let windows = body("target_facts_name_win", "x86_64-pc-windows-msvc");
    let linux = body("target_facts_name_lin", "x86_64-unknown-linux-gnu");
    assert!(
        windows.contains("Return(Some(1))") || windows.contains("return 1"),
        "{windows}"
    );
    assert!(
        linux.contains("Return(Some(2))") || linux.contains("return 2"),
        "{linux}"
    );
}
