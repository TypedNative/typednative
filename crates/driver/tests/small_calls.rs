//! Single-use scalar helpers: linkage only, preserving rejected/ABI/debug paths.
use std::process::Command;
use test_support::scratch::Scratch;

fn raw(tag: &str, source: &str, flags: &[&str]) -> String {
    let scratch = Scratch::new(tag);
    let path = scratch.join("main.tn");
    std::fs::write(&path, source).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .args(["check", "--emit-llvm"])
        .args(flags)
        .arg(path)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn definition<'a>(ir: &'a str, name: &str) -> &'a str {
    let metadata = ir
        .lines()
        .find(|l| l.contains(&format!("!DISubprogram(name: \"{name}\",")))
        .unwrap();
    let symbol = metadata
        .split("linkageName: \"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    ir.lines()
        .find(|l| l.starts_with("define ") && l.contains(&format!("@{symbol}(")))
        .unwrap()
}

#[test]
fn a_small_exact_single_use_helper_is_internal_and_preserves_alignment() {
    let ir = raw("small_call_positive", "@align(32) function adjust(read x:u64,read bias:u64):u64{return (x^bias)>>3;}function main():void{println(adjust(71,7));}", &["-O2"]);
    let line = definition(&ir, "adjust");
    assert!(line.starts_with("define internal "), "{line}");
    assert!(line.contains(" align 32"), "{line}");
    assert!(!line.contains("alwaysinline") && !line.contains("unnamed_addr"));
    assert!(definition(&ir, "main").starts_with("define dso_local "));
}

#[test]
fn larger_repeated_cyclic_transitive_and_foreign_helpers_retain_linkage() {
    let mut text = String::from("extern(native) function foreign(read x:u64):u64{return x^1;}function twice(read x:u64):u64{return x^3;}function cyclic(read n:usize):usize{let i:usize=0;while(i<n){i=i+1;}return i;}function transitive(read x:u64):u64{return foreign(x);}function unused(read x:u64):u64{return x;}function large(read x:u64):u64{let a=x;");
    for _ in 0..20 {
        text.push_str("a=a^(a>>3);");
    }
    text.push_str("return a;}function main():void{println(twice(1));println(twice(2));println(cyclic(2));println(transitive(7));println(large(17));}");
    let ir = raw("small_call_reject", &text, &["-O2"]);
    for name in [
        "foreign",
        "twice",
        "cyclic",
        "transitive",
        "unused",
        "large",
    ] {
        assert!(
            definition(&ir, name).starts_with("define dso_local "),
            "{name}"
        );
    }
}

#[test]
fn unoptimized_and_shared_builds_retain_original_linkage() {
    for flags in [vec!["-O0"], vec!["-O2", "--shared"]] {
        let ir = raw("small_call_mode", "function adjust(read x:u64):u64{return x^3;}function main():void{println(adjust(71));}", &flags);
        assert!(definition(&ir, "adjust").starts_with("define dso_local "));
    }
}

#[test]
fn single_use_generic_instances_are_not_conflated() {
    let ir = raw("small_call_generics", "function identity<T>(read x:T):T{return x;}function main():void{println(identity<u64>(17));println(identity<bool>(true));println(identity<bool>(false));}", &["-O2"]);
    let definitions: Vec<_> = ir
        .lines()
        .filter(|l| l.starts_with("define ") && l.contains("@tn_f") && !l.contains("void @"))
        .collect();
    assert_eq!(
        definitions
            .iter()
            .filter(|l| l.starts_with("define internal i64 "))
            .count(),
        1,
        "{definitions:?}"
    );
    assert_eq!(
        definitions
            .iter()
            .filter(|l| l.starts_with("define dso_local i1 "))
            .count(),
        1,
        "{definitions:?}"
    );
}

#[test]
fn native_results_and_integer_traps_match_at_both_optimization_levels() {
    let dir = Scratch::new("small_call_native");
    let src = dir.join("main.tn");
    for traps in [false, true] {
        let text = if traps {
            "function checked(read x:i64):i64{return x+1;}function main():void{println(checked(9223372036854775807));}"
        } else {
            "function bits(read x:u64,read k:u64):u64{return (x^k)>>3;}function floating(read x:f64):f64{return x*0.5+0.125;}function main():void{println(bits(71,7));println(floating(1.75));}"
        };
        std::fs::write(&src, text).unwrap();
        let mut reference = None;
        for opt in ["-O0", "-O2"] {
            for no_gc in [false, true] {
                let exe = dir.join(format!("run-{traps}-{opt}-{no_gc}.exe"));
                let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
                cmd.args(["build", opt]).arg(&src).arg("-o").arg(&exe);
                if no_gc {
                    cmd.arg("--no-gc");
                }
                let built = cmd.output().unwrap();
                assert!(
                    built.status.success(),
                    "{}",
                    String::from_utf8_lossy(&built.stderr)
                );
                let out = Command::new(exe).output().unwrap();
                assert_eq!(out.status.success(), !traps);
                if !traps {
                    assert_eq!(
                        String::from_utf8_lossy(&out.stdout).replace('\r', ""),
                        "8\n1\n"
                    );
                }
                let observed = (out.status.code(), out.stdout, out.stderr);
                if let Some(expected) = &reference {
                    assert_eq!(&observed, expected);
                } else {
                    reference = Some(observed);
                }
            }
        }
    }
}

#[test]
fn explicit_optimized_debug_build_retains_external_helper_definition() {
    let dir = Scratch::new("small_call_debug");
    let src = dir.join("main.tn");
    std::fs::write(
        &src,
        "function adjust(read x:u64):u64{return x^3;}function main():void{println(adjust(71));}",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .args(["build", "-O2", "-g", "--emit-llvm"])
        .arg(&src)
        .arg("-o")
        .arg(dir.join("debug.exe"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let ir = String::from_utf8(out.stdout).unwrap();
    let line = ir
        .lines()
        .find(|l| l.starts_with("define ") && l.contains("tn::adjust"))
        .unwrap();
    assert!(line.starts_with("define dso_local "), "{line}");
}

#[test]
fn helper_count_and_module_size_caps_bound_the_policy() {
    let mut text = String::new();
    for i in 0..70 {
        text.push_str(&format!(
            "function helper{i}(read x:u64):u64{{return x^{i};}}"
        ));
    }
    text.push_str("function main():void{let x:u64=17;");
    for i in 0..70 {
        text.push_str(&format!("x=helper{i}(x);"));
    }
    text.push_str("println(x);}");
    let ir = raw("small_call_count_cap", &text, &["-O2"]);
    assert_eq!(
        ir.lines()
            .filter(|l| l.starts_with("define internal i64 @tn_f"))
            .count(),
        64
    );
    assert!(definition(&ir, "helper69").starts_with("define dso_local "));
    let mut text = String::from("function helper(read x:u64):u64{return x^3;}function main():void{println(helper(17));println(\"");
    text.push_str(&"x".repeat(2 * 1024 * 1024));
    text.push_str("\");}");
    let ir = raw("small_call_module_cap", &text, &["-O2"]);
    assert!(ir.len() > 2 * 1024 * 1024);
    assert!(definition(&ir, "helper").starts_with("define dso_local "));
}
