//! Phase 49 §2.2 / §2.5 / §2.8 / §2.9 (rev 19, A49-17): a bodyful `extern(ABI)`
//! definition is emitted under its linker symbol (the declaration name, or the
//! `@symbol` value), with external linkage. `export` changes no linkage. The
//! checks are by execution: the LLVM IR is compiled to an object, `llvm-nm`
//! lists the symbols, and a C caller linked against the object gets the value of
//! each name.

use std::path::{Path, PathBuf};
use std::process::Command;

/// `g` and `h` keep their declaration names; `c_g` is `@symbol("c_g")` on `sg`.
const SOURCE: &str = "extern(C) function g(): i32 { return 7; }\n\
@symbol(\"c_g\")\n\
extern(C) function sg(): i32 { return 8; }\n\
export extern(C) function h(): i32 { return 9; }\n\
function main(): void { print(g() + sg() + h()); }\n";

const CALLER: &str = "int g(void);\nint c_g(void);\nint h(void);\n\
int main(void) { return (g() == 7 && c_g() == 8 && h() == 9) ? 0 : 1; }\n";

fn tool_available(name: &str, arg: &str) -> bool {
    Command::new(name)
        .arg(arg)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn tools_available() -> bool {
    let ok = tool_available("clang", "--version") && tool_available("llvm-nm", "--version");
    if !ok {
        eprintln!("skipped: clang and llvm-nm are required");
    }
    ok
}

fn scratch_dir(tag: &str) -> test_support::scratch::Scratch {
    test_support::scratch::Scratch::new(&format!("tn_linkage_{tag}"))
}

/// `tn check --emit-llvm` of `src`, asserted to succeed.
fn emit_ir(src: &Path) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .args(["check", "--emit-llvm"])
        .arg(src)
        .output()
        .expect("run tn check --emit-llvm");
    assert!(
        out.status.success(),
        "tn check failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Compiles `ir` to `<dir>/<name>.o` with clang and returns the object path.
fn compile_object(dir: &Path, name: &str, ir: &str) -> PathBuf {
    let ll = dir.join(format!("{name}.ll"));
    std::fs::write(&ll, ir).expect("write IR");
    let obj = dir.join(format!("{name}.o"));
    let built = Command::new("clang")
        .args(["-c", "-x", "ir"])
        .arg(&ll)
        .arg("-o")
        .arg(&obj)
        .output()
        .expect("run clang");
    assert!(
        built.status.success(),
        "clang could not build the object:\n{}",
        String::from_utf8_lossy(&built.stderr)
    );
    obj
}

/// The `define` line of the function whose IR name is `@{symbol}(`.
fn define_of<'a>(ir: &'a str, symbol: &str) -> Option<&'a str> {
    let needle = format!("@{symbol}(");
    ir.lines()
        .find(|l| l.starts_with("define ") && l.contains(&needle))
}

#[test]
fn bodyful_extern_c_definitions_are_emitted_under_their_linker_symbol() {
    if !tools_available() {
        return;
    }
    let dir = scratch_dir("names");
    let src = dir.join("linkage.tn");
    std::fs::write(&src, SOURCE).expect("write source");
    let ir = emit_ir(&src);

    // Each definition is defined under its linker symbol, and none of the three
    // is emitted under the internal `tn_f<def>` name.
    for symbol in ["g", "c_g", "h", "main"] {
        let define = define_of(&ir, symbol)
            .unwrap_or_else(|| panic!("no definition named `{symbol}`:\n{ir}"));
        let head = define.split('@').next().unwrap_or("");
        for keyword in [
            "internal",
            "private",
            "linkonce",
            "weak",
            "common",
            "available_externally",
        ] {
            assert!(
                !head.split_whitespace().any(|w| w == keyword),
                "definition `{symbol}` has local linkage `{keyword}`: {define}"
            );
        }
    }
    let tn_bodies = ir
        .lines()
        .filter(|l| {
            l.starts_with("define ")
                && l.contains("@tn_")
                // The module's inlinable bounds helpers are not user bodies.
                && !l.contains("@tn_bounds_check(")
                && !l.contains("@tn_simd_bounds_check_range(")
                // Phase 44 §24: the facade's static accessors, not user bodies.
                && !l.contains("@tn_global_allocator_context(")
                && !l.contains("@tn_global_allocator_itable(")
                && !l.contains("@tn_scope_table_ptr(")
                && !l.contains("@tn_scope_table_len(")
        })
        .count();
    assert_eq!(
        tn_bodies, 1,
        "only the TN main body keeps a `tn_` name:\n{ir}"
    );
    assert!(define_of(&ir, "tn_simd_bounds_check_range")
        .is_some_and(|definition| definition.starts_with("define internal ")));

    let obj = compile_object(&dir, "linkage", &ir);
    let nm = Command::new("llvm-nm")
        .arg("--defined-only")
        .arg(&obj)
        .output()
        .expect("run llvm-nm");
    let symbols = String::from_utf8_lossy(&nm.stdout).into_owned();
    for symbol in ["g", "c_g", "h", "main"] {
        assert!(
            symbols
                .lines()
                .any(|l| l.ends_with(&format!(" T {symbol}"))),
            "`T {symbol}` is not a defined global symbol:\n{symbols}"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn c_caller_links_and_gets_the_value_of_each_linker_symbol() {
    if !tools_available() {
        return;
    }
    let dir = scratch_dir("caller");
    let src = dir.join("linkage.tn");
    std::fs::write(&src, SOURCE).expect("write source");
    // The TN entry wrapper defines `main`, which the C caller provides instead.
    let ir = emit_ir(&src).replacen(
        "define dso_local i32 @main(i32 %argc, ptr %argv) {",
        "define dso_local i32 @tn_unused_entry(i32 %argc, ptr %argv) {",
        1,
    );
    assert!(
        ir.contains("@tn_unused_entry("),
        "entry wrapper not renamed"
    );
    let obj = compile_object(&dir, "linkage", &ir);

    let runtime = dir.join("tn_runtime.c");
    std::fs::write(&runtime, codegen_llvm::runtime_source()).expect("write runtime");
    let caller = dir.join("caller.c");
    std::fs::write(&caller, CALLER).expect("write caller");
    let exe = dir.join("caller.exe");
    let built = Command::new("clang")
        .current_dir(&dir)
        .arg(&caller)
        .arg(&runtime)
        .arg(&obj)
        .args(test_support::runtime_link_args())
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("run clang");
    assert!(
        built.status.success(),
        "a C caller could not link g, c_g and h:\n{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let run = Command::new(&exe).output().expect("run the linked caller");
    assert!(
        run.status.success(),
        "the C caller got a wrong value from g, c_g or h (exit {:?})",
        run.status.code()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bodyful_extern_c_program_prints_the_same_at_o0_and_o2() {
    let dir = scratch_dir("opt");
    let src = dir.join("linkage.tn");
    std::fs::write(&src, SOURCE).expect("write source");
    for opt in ["-O0", "-O2"] {
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .args(["run", opt])
            .arg(&src)
            .output()
            .expect("run tn run");
        assert!(
            out.status.success(),
            "tn run {opt} failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "24",
            "tn run {opt} printed the wrong sum"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn same_named_bodyful_extern_c_definitions_in_two_modules_are_e4903() {
    let dir = scratch_dir("modules");
    std::fs::write(
        dir.join("lib.tn"),
        "extern(C) function g(): i32 { return 1; }\n",
    )
    .expect("write lib");
    let main = dir.join("main.tn");
    std::fs::write(
        &main,
        "import lib;\n\
         extern(C) function g(): i32 { return 2; }\n\
         function main(): void { print(g()); }\n",
    )
    .expect("write main");
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg(&main)
        .output()
        .expect("run tn check");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        !out.status.success(),
        "two definitions of `g` must not check"
    );
    assert!(stderr.contains("E4903"), "expected E4903:\n{stderr}");
    let _ = std::fs::remove_dir_all(&dir);
}
