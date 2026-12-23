//! Phase 08 rev 20: real source debugger regressions, independent of editor mocks.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use test_support::scratch::Scratch;

const ADDRESSED: &str = "\
struct Pair { x: i32, y: i64 }
function inspect(read p: Pair, read text: string, write changed: Pair, write count: i32): void {
    println(p.x);
    println(text);
    changed.x = p.x;
    count = count + 1;
}
function main(): void {
    let p = Pair { x: 7, y: 13 };
    let text = \"native text\";
    let write changed = Pair { x: 0, y: 29 };
    let write count = 41;
    inspect(p, text, write changed, write count);
    println(changed.x);
    println(count);
}
";
const LAYOUT: &str = "\
@repr(packed)
struct Packed { tag: u8, count: u32, total: u64 }
@align(32)
struct Aligned { tag: u8, total: u64 }
function main(): void {
    let p = Packed { tag: 7, count: 1234, total: 987654 };
    let a = Aligned { tag: 9, total: 7654321 };
    println(p.count);
    println(a.total);
}
";

fn successful(command: &mut Command) -> Output {
    let result = command
        .output()
        .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    assert!(
        result.status.success(),
        "{command:?}: {:?}\n{}\n{}",
        result.status,
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    result
}

fn engine() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("TN_LLDB_EXE") {
        return Some(PathBuf::from(path));
    }
    if Command::new("lldb")
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success())
    {
        return Some("lldb".into());
    }
    if cfg!(windows) {
        if let Some(home) = std::env::var_os("USERPROFILE") {
            if let Ok(entries) = std::fs::read_dir(PathBuf::from(home).join(".vscode/extensions")) {
                if let Some(path) = entries
                    .filter_map(Result::ok)
                    .filter(|entry| {
                        entry
                            .file_name()
                            .to_string_lossy()
                            .starts_with("vadimcn.vscode-lldb-")
                    })
                    .map(|entry| entry.path().join("lldb/bin/lldb.exe"))
                    .find(|path| path.is_file())
                {
                    return Some(path);
                }
            }
        }
    }
    assert!(
        std::env::var_os("TN_REQUIRE_DEBUGGER").is_none(),
        "LLDB required but unavailable; set TN_LLDB_EXE"
    );
    eprintln!(
        "UNVERIFIED: no native LLDB; set TN_LLDB_EXE (TN_REQUIRE_DEBUGGER=1 makes this fatal)"
    );
    None
}

fn build(scratch: &Path, source: &str, optimized: bool) -> PathBuf {
    let source_path = scratch.join("program.tn");
    std::fs::write(&source_path, source).unwrap();
    let exe = scratch.join(if cfg!(windows) {
        "program.exe"
    } else {
        "program"
    });
    let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
    command
        .arg("build")
        .arg(&source_path)
        .arg("-o")
        .arg(&exe)
        .env("TN_INCR_DIR", scratch.join("incr"))
        .current_dir(scratch);
    if optimized {
        command.args(["-O2", "-g"]);
    }
    successful(&mut command);
    exe
}

fn debug(engine: &Path, exe: &Path, commands: &[&str]) -> String {
    let mut command = Command::new(engine);
    command
        .arg("--no-lldbinit")
        .arg("-b")
        .arg(exe)
        .env("TN_PARALLEL_WORKERS", "2")
        .args(["-o", "settings set target.env-vars TN_PARALLEL_WORKERS=2"])
        .current_dir(exe.parent().unwrap());
    if cfg!(windows) {
        if let Some(root) = engine
            .parent()
            .and_then(Path::parent)
            .and_then(Path::parent)
        {
            let mut paths = vec![root.join("adapter")];
            paths.extend(std::env::split_paths(
                &std::env::var_os("PATH").unwrap_or_default(),
            ));
            command.env("PATH", std::env::join_paths(paths).unwrap());
        }
    }
    for instruction in commands {
        command.arg("-o").arg(instruction);
    }
    let result = successful(&mut command);
    let text = String::from_utf8_lossy(&result.stdout).into_owned();
    println!("{}\n{text}", exe.display());
    assert!(
        text.contains("stop reason = breakpoint"),
        "no real source stop:\n{text}"
    );
    text
}

#[test]
fn native_owned_array_keeps_typed_elements_alongside_fixed_arrays() {
    let Some(engine) = engine() else { return };
    let scratch = Scratch::new("editor_debug_arrays");
    let source = r#"struct Pair { x: i32, y: i64 }
function main(): void {
    let count = 42;
    let pair = Pair { x: 7, y: 13 };
    let items: [i32; 3] = [11, 22, 33];
    let pairs = [pair, Pair { x: 19, y: 23 }];
    println(count);
    println(pair.x);
    println(items[1]);
    println(pairs[1].y);
}
"#;
    let exe = build(&scratch, source, false);
    let output = debug(
        &engine,
        &exe,
        &[
            "breakpoint set -f program.tn -l 7",
            "run",
            "frame variable count pair.y items[1] pairs.len pairs.ptr[1].y",
            "next",
            "continue",
        ],
    );
    for expected in [
        "count = 42",
        "pair.y = 13",
        "items[1] = 22",
        "pairs.len = 2",
        "pairs.ptr[1].y = 23",
        "program.tn:8",
    ] {
        assert!(output.contains(expected), "missing {expected}: {output}");
    }
}

#[test]
fn native_addressed_parameters_show_values_instead_of_disappearing() {
    let Some(engine) = engine() else {
        return;
    };
    let scratch = Scratch::new("editor_debug_addressed");
    let exe = build(&scratch, ADDRESSED, false);
    let text = debug(
        &engine,
        &exe,
        &[
            // Native PDB can already resolve the symbol to line 3. Asking
            // LLDB to run until that same line can hang on Windows.
            #[cfg(windows)]
            "breakpoint set -f program.tn -l 3",
            #[cfg(not(windows))]
            "breakpoint set -n tn::inspect",
            "run",
            "frame variable",
            "frame variable changed.x changed.y",
            "continue",
        ],
    );
    #[cfg(windows)]
    assert!(text.contains("tn::inspect"), "{text}");
    for expected in [
        "changed.x = 0",
        "changed.y = 29",
        "count = 41",
        "p = (x = 7, y = 13)",
        "ptr = \"native text\", len = 11",
    ] {
        assert!(text.contains(expected), "missing {expected}:\n{text}");
    }
}

#[test]
fn native_packed_and_overaligned_fields_use_actual_layout() {
    let Some(engine) = engine() else {
        return;
    };
    let scratch = Scratch::new("editor_debug_layout");
    let exe = build(&scratch, LAYOUT, false);
    let text = debug(
        &engine,
        &exe,
        &[
            "breakpoint set -f program.tn -l 9",
            "run",
            "frame variable",
            "continue",
        ],
    );
    for expected in [
        "p = (tag = '\\a', count = 1234, total = 987654)",
        "total = 7654321",
    ] {
        assert!(text.contains(expected), "missing {expected}:\n{text}");
    }
}

#[test]
fn native_shadowing_restores_outer_aggregate_after_leaving_inner_scope() {
    let Some(engine) = engine() else {
        return;
    };
    let scratch = Scratch::new("editor_debug_scopes");
    let exe = build(
        &scratch,
        "\
struct Pair { x: i32, y: i64 }
function main(): void {
    let p = Pair { x: 1, y: 2 };
    if (true) {
        let p = Pair { x: 20, y: 30 };
        let inner_text = \"inside\";
        println(p.x);
        println(inner_text);
    }
    println(p.x);
}
",
        false,
    );
    let text = debug(
        &engine,
        &exe,
        &[
            "breakpoint set -f program.tn -l 7",
            "breakpoint set -f program.tn -l 10",
            "run",
            "frame variable",
            "continue",
            "frame variable",
            "continue",
        ],
    );
    assert!(text.contains("p = (x = 20, y = 30)"), "{text}");
    let after = text.split("(lldb) continue").nth(1).expect("second stop");
    assert!(after.contains("p = (x = 1, y = 2)"), "{after}");
    let variables = after
        .split("(lldb) frame variable")
        .nth(1)
        .expect("outer scope variables");
    assert!(
        !variables.contains("inner_text") && !variables.contains("x = 20"),
        "inner variable leaked:\n{variables}"
    );
}

#[test]
fn optimized_g_keeps_native_source_stop_stack_and_truthful_available_values() {
    let Some(engine) = engine() else {
        return;
    };
    let scratch = Scratch::new("editor_debug_optimized");
    let exe = build(&scratch, ADDRESSED, true);
    let text = debug(
        &engine,
        &exe,
        &[
            "breakpoint set -f program.tn -l 14",
            "run",
            "bt",
            "frame variable",
            "continue",
        ],
    );
    assert!(
        text.contains("program.tn:14")
            && text
                .lines()
                .any(|line| line.contains("frame #0:") && line.contains("main")),
        "{text}"
    );
    // The call may be inlined and dead variables may disappear. Any reported count is 42 here.
    for line in text
        .lines()
        .filter(|line| line.starts_with('(') && line.contains(" count = "))
    {
        assert!(
            line.contains("count = 42")
                || line.contains("not available")
                || line.contains("optimized out"),
            "incorrect optimized value: {line}"
        );
    }
    let run = successful(&mut Command::new(&exe));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).replace('\r', ""),
        "7\nnative text\n7\n42\n"
    );
}

#[test]
fn native_worker_thread_stops_in_source_and_exposes_its_own_stack_and_locals() {
    let Some(engine) = engine() else {
        return;
    };
    let scratch = Scratch::new("editor_debug_worker");
    let exe = build(
        &scratch,
        "\
function worker(index: i64): i32 {
    let observed = 77;
    return observed;
}
function main(): void {
    let __owner_items: [i32] = [0, 0, 0, 0];
    let write items: Slice<i32> = __owner_items;
    let write lower: i64 = 0;
    let write upper: i64 = 4;
    parallel (workers: 2, grainsize: 1) for i in lower..upper {
        items[i] = worker(i);
    }
    println(items[3]);
}
",
        false,
    );
    let text = debug(
        &engine,
        &exe,
        &[
            "breakpoint set -f program.tn -l 3 --thread-index 2",
            "run",
            "thread list",
            "bt",
            "frame variable",
            "breakpoint disable 1",
            "continue",
        ],
    );
    assert!(
        text.contains("thread #2"),
        "did not stop an actual worker:\n{text}"
    );
    assert!(
        text.contains("tn::worker") && text.contains("program.tn:3"),
        "no worker source frame:\n{text}"
    );
    assert!(
        text.contains("observed = 77"),
        "worker local not readable:\n{text}"
    );
}

#[test]
fn cross_target_dwarf_verifies_addressed_parameters_and_real_packed_offsets() {
    let scratch = Scratch::new("editor_debug_dwarf");
    let source = scratch.join("program.tn");
    std::fs::write(
        &source,
        format!(
            "{}\n{}",
            LAYOUT.replace("function main()", "function layout()"),
            ADDRESSED
        ),
    )
    .unwrap();
    for (index, triple) in [
        "x86_64-unknown-linux-gnu",
        "aarch64-unknown-linux-gnu",
        "aarch64-apple-darwin",
    ]
    .iter()
    .enumerate()
    {
        let ir = successful(
            Command::new(env!("CARGO_BIN_EXE_tn"))
                .args(["check", "--emit-llvm", "--target-triple", triple])
                .arg(&source)
                .current_dir(&scratch),
        );
        let ll = scratch.join(format!("{index}.ll"));
        let object = scratch.join(format!("{index}.o"));
        std::fs::write(&ll, ir.stdout).unwrap();
        successful(
            Command::new("clang")
                .args(["-c", "-g", "-O0", "-target", triple, "-x", "ir"])
                .arg(&ll)
                .arg("-o")
                .arg(&object),
        );
        let verified = successful(Command::new("llvm-dwarfdump").arg("--verify").arg(&object));
        assert!(String::from_utf8_lossy(&verified.stdout).contains("No errors"));
        let dump = successful(
            Command::new("llvm-dwarfdump")
                .arg("--debug-info")
                .arg(&object),
        );
        let text = String::from_utf8_lossy(&dump.stdout);
        assert!(
            text.contains("DW_OP_deref"),
            "{triple}: missing pointer-backed variable location:\n{text}"
        );
        assert!(
            text.contains("\"Packed\"") && text.contains("\"Aligned\""),
            "{triple}: missing actual aggregate types:\n{text}"
        );
        // Independently fixed by the declared packed byte/u32/u64 layout: 1 and 5 bytes.
        for (name, offset) in [("count", "0x01"), ("total", "0x05")] {
            assert!(
                text.split("DW_TAG_member")
                    .any(|member| member.contains(&format!("\"{name}\""))
                        && member
                            .lines()
                            .any(|line| line.contains("DW_AT_data_member_location")
                                && line.contains(offset))),
                "{triple}: no packed {name} at {offset}:\n{text}"
            );
        }
    }
}
