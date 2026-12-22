//! Repeated checked reads keep the first trap and use transitive call effects.
use std::process::Command;
use test_support::scratch::Scratch;

fn emitted(tag: &str, source: &str) -> String {
    let dir = Scratch::new(tag);
    let path = dir.join("main.tn");
    std::fs::write(&path, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .args(["check", "--emit-llvm"])
        .env("TN_EXPERIMENTAL_BOUNDS_CHECKS", "1")
        .arg(path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn repeated_check_survives_transitive_read_only_scalar_calls() {
    let ir = emitted(
        "bounds_effects_positive",
        r#"
function leaf(read x:usize):void { let y=x+1; }
function bridge(read x:usize):void { leaf(x); }
function kernel(read i:usize):i32 {
 let xs=[10,20,30,40];let a=xs[i];bridge(i);let b=xs[i];return a+b;
}
function main():void {println(kernel(1));}
"#,
    );
    assert_eq!(ir.matches("call void @tn_bounds_check(").count(), 1, "{ir}");
}

#[test]
fn changed_index_and_missing_branch_proof_keep_checks() {
    let ir = emitted(
        "bounds_effects_changed",
        r#"
function kernel(read first:usize,read second:usize,read flag:bool):i32 {
 let xs=[10,20,30,40];let i=first;let a:i32=0;
 if(flag){a=xs[i];}i=second;let b=xs[i];return a+b;
}
function main():void {println(kernel(1,2,true));}
"#,
    );
    assert_eq!(ir.matches("call void @tn_bounds_check(").count(), 2, "{ir}");
}

#[test]
fn both_predecessors_prove_the_join_but_one_predecessor_does_not() {
    for (tag, otherwise, expected) in [
        ("bounds_effects_both", "else { a=xs[i]; }", 2),
        ("bounds_effects_one", "", 2),
    ] {
        let source = format!(
            r#"
function kernel(read i:usize,read flag:bool):i32 {{
 let xs=[10,20,30,40];let a:i32=0;
 if(flag){{a=xs[i];}}{otherwise}
 let b=xs[i];return a+b;
}}
function main():void {{println(kernel(1,true));}}
"#
        );
        let ir = emitted(tag, &source);
        assert_eq!(
            ir.matches("call void @tn_bounds_check(").count(),
            expected,
            "{tag}: {ir}"
        );
    }
}

#[test]
fn transitive_foreign_calls_and_write_arguments_are_barriers() {
    for (tag, helper, call) in [
        (
            "bounds_effects_foreign",
            "extern(native) function opaque():void; function bridge():void {opaque();}",
            "bridge();",
        ),
        (
            "bounds_effects_write",
            "function bump(write x:usize):void {x=x+1;}",
            "bump(write i);",
        ),
    ] {
        let source = format!(
            r#"
{helper}
function kernel(read first:usize):i32 {{
 let xs=[10,20,30,40];let i=first;let a=xs[i];{call}let b=xs[i];return a+b;
}}
function main():void {{println(kernel(1));}}
"#
        );
        let ir = emitted(tag, &source);
        assert_eq!(
            ir.matches("call void @tn_bounds_check(").count(),
            2,
            "{tag}: {ir}"
        );
    }
}

#[test]
fn reassigned_headers_and_checked_results_used_as_indices_invalidate() {
    for (tag, decl, middle) in [
        (
            "bounds_effects_header",
            "let xs=[10,20,30,40];let i=first;",
            "xs=[10];",
        ),
        (
            "bounds_effects_result",
            "let xs:[usize]=[1,2,3,4];let i=first;",
            "i=xs[i];",
        ),
    ] {
        let source = format!(
            r#"
function kernel(read first:usize):usize {{
 {decl}let a=xs[i];{middle}let b=xs[i];return 0;
}}
function main():void {{println(kernel(0));}}
"#
        );
        let ir = emitted(tag, &source);
        assert_eq!(
            ir.matches("call void @tn_bounds_check(").count(),
            2,
            "{tag}: {ir}"
        );
    }
}

#[test]
fn loops_keep_the_first_check_of_each_iteration() {
    let ir = emitted(
        "bounds_effects_loop",
        r#"
function leaf(read x:usize):void {let y=x+1;}
function main():void {
 let xs=[10,20,30,40];let i:usize=0;let total:i32=0;
 while(i<4){let a=xs[i];leaf(i);let b=xs[i];total=total+a+b;i=i+1;}
 println(total);
}
"#,
    );
    assert_eq!(ir.matches("call void @tn_bounds_check(").count(), 1, "{ir}");
}

#[test]
fn native_fields_and_invalid_second_index_at_o0_o2_in_both_memory_modes() {
    let dir = Scratch::new("bounds_effects_native");
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            for (case, body, valid) in [
                (
                    "good",
                    "let a=xs[i];observe(i);let b=xs[i];println(a+b);",
                    true,
                ),
                (
                    "changed",
                    "let a=xs[i];bump(write i);let b=xs[i];println(a+b);",
                    false,
                ),
                (
                    "first",
                    "i=4;let a=xs[i];observe(i);let b=xs[i];println(a+b);",
                    false,
                ),
            ] {
                let source = format!(
                    r#"
function observe(read x:usize):void {{let y=x+1;}}
function bump(write x:usize):void {{x=x+1;}}
function main():void {{let xs:[i32;4]=[10,20,30,40];let i:usize=3;{body}}}
"#
                );
                let path = dir.join("main.tn");
                std::fs::write(&path, source).unwrap();
                let exe = dir.join(format!("{case}-{}-{no_gc}.exe", &opt[1..]));
                let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
                command
                    .env("TN_EXPERIMENTAL_BOUNDS_CHECKS", "1")
                    .args(["build", opt])
                    .arg(&path)
                    .arg("-o")
                    .arg(&exe)
                    .env("TN_INCR_DIR", dir.join("cache"));
                if no_gc {
                    command.arg("--no-gc");
                }
                let result = command.output().unwrap();
                assert!(
                    result.status.success(),
                    "{}",
                    String::from_utf8_lossy(&result.stderr)
                );
                let result = Command::new(&exe).output().unwrap();
                if valid {
                    assert!(result.status.success());
                    assert_eq!(
                        String::from_utf8_lossy(&result.stdout).replace('\r', ""),
                        "80\n"
                    );
                } else {
                    assert!(!result.status.success(), "{case} {opt} {no_gc}");
                    assert!(
                        String::from_utf8_lossy(&result.stderr).contains("bounds"),
                        "{:?}",
                        result
                    );
                }
            }
        }
    }
}

#[test]
fn check_elision_is_explicitly_opt_in() {
    let dir = Scratch::new("bounds_effects_default");
    let src = dir.join("main.tn");
    std::fs::write(&src,"function main():void { let xs=[10,20];let i:usize=1;let a=xs[i];let b=xs[i];println(a+b); }").unwrap();
    for (mode, expected) in [("0", 2), ("1", 1), ("anything", 2)] {
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .args(["check", "--emit-llvm"])
            .env("TN_EXPERIMENTAL_BOUNDS_CHECKS", mode)
            .arg(&src)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout)
                .matches("call void @tn_bounds_check(")
                .count(),
            expected
        );
    }
}

mod cache_receipt;

#[test]
fn native_cache_keeps_experimental_modes_separate() {
    let dir = Scratch::new("bounds_effects_cache");
    let path = dir.join("main.tn");
    std::fs::write(&path,"function main():void {let xs:[i32;4]=[10,20,30,40];let i:usize=1;let a=xs[i];let b=xs[i];println(a+b);}").unwrap();
    let mut artifacts = Vec::new();
    for mode in ["0", "1", "1", "0"] {
        let exe = dir.join("main.exe");
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .args(["build", "-O0", "--emit-llvm"])
            .env("TN_EXPERIMENTAL_BOUNDS_CHECKS", mode)
            .env("TN_INCR_DIR", dir.join("cache"))
            .arg(&path)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout)
                .matches("call void @tn_bounds_check(")
                .count(),
            if mode == "0" { 2 } else { 1 }
        );
        let run = Command::new(&exe).output().unwrap();
        assert!(run.status.success());
        assert_eq!(
            String::from_utf8_lossy(&run.stdout).replace('\r', ""),
            "40\n"
        );
        artifacts.push(std::fs::read(&exe).unwrap());
    }
    // The consecutive mode1 build is a real artifact cache hit. A switch back
    // to mode0 relinks; PE import-table ordering may change its displacements.
    assert!(
        artifacts[1] == artifacts[2],
        "same-mode cache hit changed native artifact"
    );
    let cache = dir.join("cache");
    cache_receipt::assert_llvm_artifact(&cache, "bcev20", &artifacts[3]);
    cache_receipt::assert_llvm_artifact(&cache, "bcev21", &artifacts[2]);
}
