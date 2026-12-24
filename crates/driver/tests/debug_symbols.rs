//! Phase 08 rev 10: an unoptimized `tn build` links the debug information the backend emits.
//!
//! On Windows that is a PDB published beside the executable; its line table lists one line per
//! statement and its symbols name the functions and scalar locals by their source names. The
//! test reads the PDB with `llvm-pdbutil` when the tool is installed, and always checks the
//! file exists.

#[cfg(windows)]
use std::path::{Path, PathBuf};
use std::process::Command;
use test_support::scratch::Scratch;

const SOURCE: &str = "\
function add(a: i32, b: i32): i32 {
    let sum = a + b;
    return sum;
}

function main(): void {
    let x = 1;
    let y = add(x, 2);
    println(y);
}
";

#[cfg(windows)]
fn build(scratch: &Path, optimization: Option<&str>) -> PathBuf {
    let source = scratch.join("prog.tn");
    std::fs::write(&source, SOURCE).unwrap();
    let exe = scratch.join(if cfg!(windows) { "prog.exe" } else { "prog" });
    let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
    command.arg("build");
    if let Some(flag) = optimization {
        command.arg(flag);
    }
    let out = command
        .arg(&source)
        .arg("-o")
        .arg(&exe)
        .current_dir(scratch)
        .output()
        .expect("launch tn");
    assert!(
        out.status.success(),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    exe
}

#[cfg(windows)]
fn pdbutil() -> Option<PathBuf> {
    let candidate = Command::new("llvm-pdbutil")
        .arg("--version")
        .output()
        .ok()?;
    candidate
        .status
        .success()
        .then(|| PathBuf::from("llvm-pdbutil"))
}

#[cfg(windows)]
#[test]
fn an_unoptimized_build_publishes_a_pdb_with_statement_lines_and_variables() {
    let scratch = Scratch::new("debug_symbols");
    let exe = build(scratch.path(), None);
    let pdb = exe.with_extension("pdb");
    assert!(pdb.exists(), "no PDB beside {}", exe.display());
    let Some(tool) = pdbutil() else {
        eprintln!("skipping the PDB contents: llvm-pdbutil not found");
        return;
    };
    let dump = |args: &[&str]| {
        let out = Command::new(&tool)
            .arg("dump")
            .args(args)
            .arg(&pdb)
            .output()
            .expect("launch llvm-pdbutil");
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let lines = dump(&["-l"]);
    // The line table of the user module lists a line for each statement.
    for wanted in ["1", "2", "3", "7", "8", "9"] {
        assert!(
            lines.split_whitespace().any(|token| token == wanted),
            "no line {wanted} in the line table:\n{lines}"
        );
    }
    let symbols = dump(&["-symbols"]);
    // User functions are qualified in CodeView. The CRT entry point
    // named main must not satisfy the check for the TypedNative main.
    for name in ["tn::add", "tn::main", "a", "b", "sum", "x", "y"] {
        assert!(
            symbols.contains(&format!("`{name}`")),
            "symbol {name} missing from {}",
            pdb.display()
        );
    }
}

#[cfg(windows)]
#[test]
fn an_optimized_build_has_no_debug_symbols() {
    let scratch = Scratch::new("debug_symbols_release");
    let exe = build(scratch.path(), Some("-O2"));
    assert!(
        !exe.with_extension("pdb").exists(),
        "an optimized build must not publish a PDB"
    );
}

/// An LLDB: `lldb` on `PATH`, else the one CodeLLDB bundles in the VS Code extensions directory.
#[cfg(windows)]
fn lldb() -> Option<PathBuf> {
    if Command::new("lldb")
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success())
    {
        return Some(PathBuf::from("lldb"));
    }
    let extensions = PathBuf::from(std::env::var_os("USERPROFILE")?)
        .join(".vscode")
        .join("extensions");
    std::fs::read_dir(extensions)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("vadimcn.vscode-lldb")
        })
        .map(|entry| entry.path().join("lldb").join("bin").join("lldb.exe"))
        .find(|candidate| candidate.exists())
}

/// A real engine stops at a source line of the built program, reads its variables and steps
/// (Phase 56 rev 72, T56.8.130). Skipped when no LLDB is installed.
#[cfg(windows)]
#[test]
fn a_real_engine_stops_at_a_source_line_and_reads_variables() {
    let Some(engine) = lldb() else {
        eprintln!("skipping: no lldb on PATH and no CodeLLDB extension");
        return;
    };
    let scratch = Scratch::new("debug_engine");
    let exe = build(scratch.path(), None);
    let mut command = Command::new(&engine);
    // CodeLLDB's LLDB reads the PDB through the DIA library that sits in its adapter directory.
    if let Some(adapter) = engine
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .map(|root| root.join("adapter"))
    {
        let mut path = std::ffi::OsString::from(adapter);
        path.push(";");
        path.push(std::env::var_os("PATH").unwrap_or_default());
        command.env("PATH", path);
    }
    let out = command
        .current_dir(scratch.path())
        .args(["-b", "-o", "breakpoint set -f prog.tn -l 8", "-o", "run"])
        .args(["-o", "frame variable", "-o", "next", "-o", "frame variable"])
        .args(["-o", "continue"])
        .arg(&exe)
        .output()
        .expect("launch lldb");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(text.contains("prog.tn:8"), "no stop at line 8:\n{text}");
    assert!(
        text.contains("`tn::main"),
        "frame not named by source:\n{text}"
    );
    assert!(text.contains("stop reason = breakpoint"), "{text}");
    assert!(text.contains("(int) x = 1"), "x not readable:\n{text}");
    assert!(
        text.contains("prog.tn:9"),
        "the step did not reach line 9:\n{text}"
    );
    assert!(
        text.contains("(int) y = 3"),
        "y not 3 after the call:\n{text}"
    );
}

/// A struct and a `string` local are described to the debugger with their fields
/// (Phase 08 rev 11). Skipped when no LLDB is installed.
#[cfg(windows)]
#[test]
fn a_real_engine_reads_struct_and_string_variables() {
    let Some(engine) = lldb() else {
        eprintln!("skipping: no lldb on PATH and no CodeLLDB extension");
        return;
    };
    let scratch = Scratch::new("debug_engine_aggregates");
    let source = scratch.path().join("prog.tn");
    std::fs::write(
        &source,
        "struct P { x: i32, y: i64 }

function main(): void {
    let p = P { x: 1, y: 2 };
    let s = \"hello\";
    println(p.x);
    println(s);
}
",
    )
    .unwrap();
    let exe = scratch.path().join("prog.exe");
    let built = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&exe)
        .current_dir(scratch.path())
        .output()
        .expect("launch tn");
    assert!(built.status.success());
    let mut command = Command::new(&engine);
    if let Some(adapter) = engine
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .map(|root| root.join("adapter"))
    {
        let mut path = std::ffi::OsString::from(adapter);
        path.push(";");
        path.push(std::env::var_os("PATH").unwrap_or_default());
        command.env("PATH", path);
    }
    let out = command
        .current_dir(scratch.path())
        .args(["-b", "-o", "breakpoint set -f prog.tn -l 6", "-o", "run"])
        .args(["-o", "frame variable", "-o", "continue"])
        .arg(&exe)
        .output()
        .expect("launch lldb");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(text.contains("(P) p = (x = 1, y = 2)"), "{text}");
    assert!(
        text.contains("(string) s = (ptr = \"hello\", len = 5)"),
        "{text}"
    );
}

/// A variable of an inner block is visible only inside it (Phase 08 rev 12). Skipped when no
/// LLDB is installed.
#[cfg(windows)]
#[test]
fn an_inner_block_variable_goes_out_of_view_with_its_block() {
    let Some(engine) = lldb() else {
        eprintln!("skipping: no lldb on PATH and no CodeLLDB extension");
        return;
    };
    let scratch = Scratch::new("debug_engine_scopes");
    let source = scratch.path().join("sc.tn");
    std::fs::write(
        &source,
        "function main(): void {
    let x = 1;
    if (x == 1) {
        let x = 20;
        println(x);
    }
    println(x);
}
",
    )
    .unwrap();
    let exe = scratch.path().join("sc.exe");
    let built = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&exe)
        .current_dir(scratch.path())
        .output()
        .expect("launch tn");
    assert!(built.status.success());
    let mut command = Command::new(&engine);
    if let Some(adapter) = engine
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .map(|root| root.join("adapter"))
    {
        let mut path = std::ffi::OsString::from(adapter);
        path.push(";");
        path.push(std::env::var_os("PATH").unwrap_or_default());
        command.env("PATH", path);
    }
    let out = command
        .current_dir(scratch.path())
        .args(["-b", "-o", "breakpoint set -f sc.tn -l 5"])
        .args(["-o", "breakpoint set -f sc.tn -l 7", "-o", "run"])
        .args([
            "-o",
            "frame variable",
            "-o",
            "continue",
            "-o",
            "frame variable",
        ])
        .arg(&exe)
        .output()
        .expect("launch lldb");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    // Inside the block both are in view; after it only the outer one.
    let after = text.rsplit("stop reason = breakpoint 2.1").next().unwrap();
    assert!(text.contains("(int) x = 20"), "{text}");
    assert!(after.contains("(int) x = 1"), "{text}");
    assert!(
        !after.contains("(int) x = 20"),
        "inner x leaked:
{text}"
    );
}

/// A non-Windows target gets DWARF: its IR compiles to an object whose debug info names the
/// function and the locals (Phase 08 rev 14). The code generator used to crash on the debug
/// metadata of an ELF target.
#[test]
fn non_windows_targets_compile_debug_info_to_dwarf() {
    let scratch = Scratch::new("debug_dwarf");
    let source = scratch.path().join("prog.tn");
    std::fs::write(&source, SOURCE).unwrap();
    for triple in [
        "x86_64-unknown-linux-gnu",
        "aarch64-unknown-linux-gnu",
        "aarch64-apple-darwin",
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .args(["check", "--emit-llvm", "--target-triple", triple])
            .arg(&source)
            .current_dir(scratch.path())
            .output()
            .expect("launch tn");
        assert!(out.status.success(), "{triple}: {:?}", out.status);
        let ir = scratch.path().join("prog.ll");
        std::fs::write(&ir, &out.stdout).unwrap();
        let object = scratch.path().join("prog.o");
        let compiled = Command::new("clang")
            .args(["-c", "-target", triple, "-x", "ir"])
            .arg(&ir)
            .arg("-o")
            .arg(&object)
            .output();
        let Ok(compiled) = compiled else {
            eprintln!("skipping: clang not found");
            return;
        };
        assert!(
            compiled.status.success(),
            "{triple}: clang failed:\n{}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        let Ok(dump) = Command::new("llvm-dwarfdump").arg(&object).output() else {
            continue;
        };
        let text = String::from_utf8_lossy(&dump.stdout).into_owned();
        for name in ["add", "main", "sum"] {
            assert!(
                text.contains(&format!("DW_AT_name\t(\"{name}\")")),
                "{triple}: {name} missing from the DWARF:\n{text}"
            );
        }
    }
}

/// `-g` keeps the debug information in an optimized build (Phase 08 rev 15): the PDB is
/// published and the executable still runs.
#[cfg(windows)]
#[test]
fn an_optimized_build_with_g_publishes_a_pdb() {
    let scratch = Scratch::new("debug_symbols_release_g");
    let source = scratch.path().join("prog.tn");
    std::fs::write(&source, SOURCE).unwrap();
    let exe = scratch.path().join("prog.exe");
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .args(["build", "-O2", "-g"])
        .arg(&source)
        .arg("-o")
        .arg(&exe)
        .current_dir(scratch.path())
        .output()
        .expect("launch tn");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(exe.with_extension("pdb").exists(), "no PDB for -O2 -g");
    let run = Command::new(&exe).output().expect("run");
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "3");
}

/// Fixed arrays and tuples are described to the debugger (Phase 08 rev 16). Skipped when no
/// LLDB is installed.
#[cfg(windows)]
#[test]
fn a_real_engine_reads_array_and_tuple_variables() {
    let Some(engine) = lldb() else {
        eprintln!("skipping: no lldb on PATH and no CodeLLDB extension");
        return;
    };
    let scratch = Scratch::new("debug_engine_arrays");
    let source = scratch.path().join("agg.tn");
    std::fs::write(
        &source,
        "function main(): void {
    let arr: [i32; 3] = [4, 5, 6];
    let pair = (7, 8);
    let n = arr[0] + pair.0;
    println(n);
}
",
    )
    .unwrap();
    let exe = scratch.path().join("agg.exe");
    let built = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&exe)
        .current_dir(scratch.path())
        .output()
        .expect("launch tn");
    assert!(built.status.success());
    let mut command = Command::new(&engine);
    if let Some(adapter) = engine
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .map(|root| root.join("adapter"))
    {
        let mut path = std::ffi::OsString::from(adapter);
        path.push(";");
        path.push(std::env::var_os("PATH").unwrap_or_default());
        command.env("PATH", path);
    }
    let out = command
        .current_dir(scratch.path())
        .args(["-b", "-o", "breakpoint set -f agg.tn -l 5", "-o", "run"])
        .args(["-o", "frame variable"])
        .arg(&exe)
        .output()
        .expect("launch lldb");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(text.contains("arr = ([0] = 4, [1] = 5, [2] = 6)"), "{text}");
    assert!(text.contains("pair = (0 = 7, 1 = 8)"), "{text}");
}

/// Optionals and class handles are described to the debugger (Phase 08 rev 17). Skipped when no
/// LLDB is installed.
#[cfg(windows)]
#[test]
fn a_real_engine_reads_optional_and_class_variables() {
    let Some(engine) = lldb() else {
        eprintln!("skipping: no lldb on PATH and no CodeLLDB extension");
        return;
    };
    let scratch = Scratch::new("debug_engine_optional_class");
    let source = scratch.path().join("cls.tn");
    std::fs::write(
        &source,
        "class Dog {
    age: i32,
    name: string
}

function main(): void {
    let d = Dog(3, \"rex\");
    let some_n: i32? = 9;
    let none_n: i32? = none;
    println(d.age);
}
",
    )
    .unwrap();
    let exe = scratch.path().join("cls.exe");
    let built = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&exe)
        .current_dir(scratch.path())
        .output()
        .expect("launch tn");
    assert!(built.status.success());
    let mut command = Command::new(&engine);
    if let Some(adapter) = engine
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .map(|root| root.join("adapter"))
    {
        let mut path = std::ffi::OsString::from(adapter);
        path.push(";");
        path.push(std::env::var_os("PATH").unwrap_or_default());
        command.env("PATH", path);
    }
    let out = command
        .current_dir(scratch.path())
        .args(["-b", "-o", "breakpoint set -f cls.tn -l 10", "-o", "run"])
        .args(["-o", "frame variable", "-o", "frame variable *d"])
        .arg(&exe)
        .output()
        .expect("launch lldb");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(text.contains("(Dog *) d ="), "{text}");
    assert!(
        text.contains("some_n = (has_value = true, value = 9)"),
        "{text}"
    );
    assert!(text.contains("none_n = (has_value = false"), "{text}");
    assert!(text.contains("age = 3"), "{text}");
}

/// Enums and `Result` are described to the debugger (Phase 08 rev 18). Skipped when no LLDB is
/// installed.
#[cfg(windows)]
#[test]
fn a_real_engine_reads_enum_and_result_variables() {
    let Some(engine) = lldb() else {
        eprintln!("skipping: no lldb on PATH and no CodeLLDB extension");
        return;
    };
    let scratch = Scratch::new("debug_engine_enum_result");
    let source = scratch.path().join("en.tn");
    std::fs::write(
        &source,
        "enum Color { Red, Green, Blue }

enum Shape {
    Circle(i32),
    Square(i32, i32)
}

function half(x: i32): Result<i32, i32> {
    if (x > 0) { return Ok(x / 2); }
    return Err(x);
}

function main(): void {
    let c = Color.Green;
    let s = Shape.Square(3, 4);
    let ok = half(8);
    let bad = half(-1);
    println(1);
}
",
    )
    .unwrap();
    let exe = scratch.path().join("en.exe");
    let built = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&exe)
        .current_dir(scratch.path())
        .output()
        .expect("launch tn");
    assert!(built.status.success());
    let mut command = Command::new(&engine);
    if let Some(adapter) = engine
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .map(|root| root.join("adapter"))
    {
        let mut path = std::ffi::OsString::from(adapter);
        path.push(";");
        path.push(std::env::var_os("PATH").unwrap_or_default());
        command.env("PATH", path);
    }
    let out = command
        .current_dir(scratch.path())
        .args(["-b", "-o", "breakpoint set -f en.tn -l 17", "-o", "run"])
        .args(["-o", "frame variable"])
        .arg(&exe)
        .output()
        .expect("launch lldb");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(text.contains("(Color) c = (tag = Green)"), "{text}");
    assert!(text.contains("tag = Square"), "{text}");
    assert!(text.contains("Square.1 = 4"), "{text}");
    assert!(text.contains("ok = (is_ok = true, ok = 4"), "{text}");
}

/// Ranges and interface values are described to the debugger (Phase 08 rev 19). Skipped when no
/// LLDB is installed.
#[cfg(windows)]
#[test]
fn a_real_engine_reads_range_and_interface_variables() {
    let Some(engine) = lldb() else {
        eprintln!("skipping: no lldb on PATH and no CodeLLDB extension");
        return;
    };
    let scratch = Scratch::new("debug_engine_range_interface");
    let source = scratch.path().join("ir.tn");
    std::fs::write(
        &source,
        "interface Speak {
    @effect_ceiling(\"none\") function say(read self): i32
}

struct Cat { n: i32 }

Cat implements Speak {
    function say(read self): i32 { return self.n; }
}

function main(): void {
    let r = 1..5;
    let rt = 2..=7;
    let c = Cat(4);
    let s: Speak = c;
    println(s.say());
}
",
    )
    .unwrap();
    let exe = scratch.path().join("ir.exe");
    let built = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&exe)
        .current_dir(scratch.path())
        .output()
        .expect("launch tn");
    assert!(
        built.status.success(),
        "build failed:\n{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let mut command = Command::new(&engine);
    if let Some(adapter) = engine
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .map(|root| root.join("adapter"))
    {
        let mut path = std::ffi::OsString::from(adapter);
        path.push(";");
        path.push(std::env::var_os("PATH").unwrap_or_default());
        command.env("PATH", path);
    }
    let out = command
        .current_dir(scratch.path())
        .args(["-b", "-o", "breakpoint set -f ir.tn -l 15", "-o", "run"])
        .args(["-o", "frame variable"])
        .arg(&exe)
        .output()
        .expect("launch lldb");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(text.contains("r = (start = 1, end = 5)"), "{text}");
    assert!(text.contains("rt = (start = 2, end = 7)"), "{text}");
    assert!(text.contains("(Speak) s = (data = "), "{text}");
}
