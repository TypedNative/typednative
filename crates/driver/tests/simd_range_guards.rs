//! SIMD range guards stay at each access and expose overflow-safe checks to LLVM.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use test_support::scratch::Scratch;

fn tn() -> PathBuf {
    std::env::var_os("TN_TEST_TN")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_tn")))
}

fn success(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().replace('\r', "")
}

fn emit(dir: &Path, source: &str) -> String {
    let path = dir.join("main.tn");
    std::fs::write(&path, source).unwrap();
    success(
        Command::new(tn())
            .args(["check", "--emit-llvm"])
            .arg(path)
            .current_dir(dir)
            .output()
            .unwrap(),
    )
}

fn build(dir: &Path, source: &str, opt: &str, no_gc: bool) -> PathBuf {
    let path = dir.join("main.tn");
    std::fs::write(&path, source).unwrap();
    let exe = dir.join("main.exe");
    let mut command = Command::new(tn());
    command.args(["build", "--backend", "llvm", opt]);
    if no_gc {
        command.arg("--no-gc");
    }
    success(
        command
            .arg(&path)
            .arg("-o")
            .arg(&exe)
            .current_dir(dir)
            .output()
            .unwrap(),
    );
    exe
}

const ACCESSES: &str = r#"
function main(): void {
    let xs = [10, 20, 30, 40, 50, 60];
    let a = simd_load(xs, 0, 4);
    simd_store(xs, 1, a);
    let b = simd_load(xs, 2, 4);
    simd_store(xs, 0, b);
    for i in 0..6 { println(xs[i]); }
}
"#;

#[test]
fn simd_checks_are_internal_alwaysinline_and_precede_each_memory_access() {
    let dir = Scratch::new("simd_range_ir");
    let ir = emit(&dir, ACCESSES);
    assert!(ir.contains("define internal void @tn_simd_bounds_check_range(i64 %index, i64 %count, i64 %len) alwaysinline nounwind nosync"));
    assert_eq!(
        ir.matches("call void @tn_simd_bounds_check_range(").count(),
        4
    );
    assert!(!ir.contains("call void @tn_bounds_check_range("));
    let mut guards = 0;
    let mut accesses = 0;
    for line in ir.lines() {
        if line.contains("call void @tn_simd_bounds_check_range(") {
            guards += 1;
        }
        // SIMD memory builtins use align 1; local vector spills use their natural alignment.
        if line.contains(", align 1,")
            && (line.contains(" = load <4 x i32>") || line.contains("  store <4 x i32>"))
        {
            accesses += 1;
            assert_eq!(guards, accesses, "missing/reordered SIMD guard: {line}");
        }
    }
    assert_eq!(accesses, 4);
}

#[test]
fn simd_load_store_full_fields_empty_end_and_tails() {
    let dir = Scratch::new("simd_range_fields");
    // Each length has its own backing array; print every field, including the untouched suffix.
    let mut source = String::from("function main(): void {\n");
    let mut expected = String::new();
    for n in 0..=17 {
        source.push_str(&format!("{{ let xs = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]; let view = xs[0..{n}]; let write i: i32 = 0; while (i + 4 <= {n}) {{ let v = simd_load(view, i, 4); simd_store(view, i, v + simd(100, 100, 100, 100)); i = i + 4; }} for j in 0..17 {{ println(xs[j]); }} }}\n"));
        for j in 0..17 {
            expected.push_str(&format!("{}\n", if j < n / 4 * 4 { j + 100 } else { j }));
        }
    }
    source.push_str("}\n");
    for no_gc in [false, true] {
        for opt in ["-O0", "-O2"] {
            let exe = build(&dir, &source, opt, no_gc);
            assert_eq!(success(Command::new(exe).output().unwrap()), expected);
        }
    }
}

fn bounds_abort(output: Output, case: &str) {
    assert!(!output.status.success(), "accepted {case}");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr).replace('\r', ""),
        "typednative: index out of bounds\n",
        "{case}: must diagnose bounds before touching invalid memory"
    );
    assert!(output.stdout.is_empty(), "continued after {case}");
}

#[test]
fn invalid_simd_loads_and_stores_abort_with_original_diagnostic() {
    let dir = Scratch::new("simd_range_abort");
    for no_gc in [false, true] {
        for opt in ["-O0", "-O2"] {
            for (name, index, len) in [
                ("negative", "-1", 4),
                ("empty", "0", 0),
                ("end", "4", 4),
                ("tail", "1", 4),
                ("i32_max", "2147483647", 4),
                ("near_i32_max", "2147483646", 4),
            ] {
                for store in [false, true] {
                    let access = if store {
                        "simd_store(view, index, simd(1, 2, 3, 4));"
                    } else {
                        "let v = simd_load(view, index, 4); println(v[0]);"
                    };
                    let source = format!("function main(): void {{ let xs = [1, 2, 3, 4]; let view = xs[0..{len}]; let index: i32 = {index}; {access} println(\"continued\"); }}");
                    let exe = build(&dir, &source, opt, no_gc);
                    bounds_abort(Command::new(exe).output().unwrap(), name);
                }
            }
        }
    }
}

#[test]
fn emitted_helper_handles_all_signed_boundaries_without_overflow() {
    let dir = Scratch::new("simd_range_helper");
    let ir = emit(&dir, ACCESSES);
    let helper = ir
        .split("define internal void @tn_simd_bounds_check_range(")
        .nth(1)
        .expect("internal SIMD range helper")
        .split_once("\n}")
        .unwrap()
        .0;
    let ll = dir.join("guard.ll");
    std::fs::write(&ll, format!("declare void @tn_bounds_fail() noreturn cold nounwind nosync\ndefine internal void @tn_simd_bounds_check_range({helper}\n}}\ndefine void @probe(i64 %i, i64 %c, i64 %n) {{\n call void @tn_simd_bounds_check_range(i64 %i, i64 %c, i64 %n)\n ret void\n}}\n")).unwrap();
    let caller = dir.join("caller.c");
    std::fs::write(
        &caller,
        r#"
#include <stdint.h>
#include <stdlib.h>
extern void probe(int64_t, int64_t, int64_t);
int main(int argc, char **argv) {
    if (argc != 4) return 90;
    probe(strtoll(argv[1], 0, 10), strtoll(argv[2], 0, 10), strtoll(argv[3], 0, 10));
    return 0;
}
"#,
    )
    .unwrap();
    let runtime = dir.join("runtime.c");
    let exe = dir.join("guard.exe");
    let max = i64::MAX;
    for no_gc in [false, true] {
        std::fs::write(&runtime, codegen_llvm::runtime_source_variant(no_gc, false)).unwrap();
        for opt in ["-O0", "-O2"] {
            success(
                Command::new("clang")
                    .arg(opt)
                    .arg("-Wno-override-module")
                    .args([&ll, &caller, &runtime])
                    .args(test_support::runtime_link_args())
                    .arg("-o")
                    .arg(&exe)
                    .output()
                    .unwrap(),
            );
            for (index, count, len, valid) in [
                (0, 0, 0, true),
                (0, 4, 4, true),
                (3, 1, 4, true),
                (4, 0, 4, true),
                (max, 0, max, true),
                (0, max, max, true),
                (max - 4, 4, max, true),
                (-1, 1, 4, false),
                (0, -1, 4, false),
                (0, 0, -1, false),
                (1, 4, 4, false),
                (4, 1, 4, false),
                (5, 0, 4, false),
                (max, 1, max, false),
                (max - 1, 4, max, false),
                (1, max, max, false),
                (i64::MIN, 0, 0, false),
                (0, i64::MIN, 0, false),
                (0, 0, i64::MIN, false),
            ] {
                let output = Command::new(&exe)
                    .args([index.to_string(), count.to_string(), len.to_string()])
                    .output()
                    .unwrap();
                if valid {
                    success(output);
                } else {
                    bounds_abort(output, &format!("{index},{count},{len}"));
                }
            }
        }
    }
}
