use std::process::Command;
use test_support::scratch::Scratch;
const KERNEL: &str = r#"
function kernel(write dst:Slice<f32>,read src:Slice<f32>,read n:usize):void {
 let i:usize=0;while(i<n){dst[i]=src[i]*2.0+1.0;i=i+1;}
}
function main():void {let a:[f32]=[1.0,2.0,3.0,4.0];let b:[f32]=[0.0,0.0,0.0,0.0];kernel(write b,a,4);println(b[0]);}
"#;
#[test]
fn dynamic_loop_has_guarded_fast_copy_and_original_checked_fallback() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let dir = Scratch::new("dynamic_loop_ir");
    let source = dir.join("main.tn");
    std::fs::write(&source, KERNEL).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_tn"))
        .args(["check", "-O2", "--emit-llvm"])
        .env("TN_EXPERIMENTAL_DYNAMIC_LOOPS", "1")
        .arg(source)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let ir = String::from_utf8(result.stdout).unwrap();
    assert!(ir.contains("dlv0_guard:"), "missing guarded copy");
    assert!(ir.contains("dlv0_bb"));
    assert!(ir.contains("llvm.umul.with.overflow.i64"));
    assert!(ir.contains("\"llvm.loop.vectorize.enable\", i1 true"));
    assert!(ir.contains("\"llvm.loop.vectorize.enable\", i1 false"));
    assert!(ir.contains("call void @tn_bounds_check("));
}

fn source(kind: &str) -> String {
    let a = (0..67)
        .map(|i| format!("{}.0", i + 1))
        .collect::<Vec<_>>()
        .join(",");
    let b = (0..67)
        .map(|i| format!("-{}.0", 1000 + i))
        .collect::<Vec<_>>()
        .join(",");
    let bytes = if kind == "f32" { 4 } else { 8 };
    let header_n = if kind == "f32" { 2 } else { 1 };
    format!(
        r#"
function kernel(write dst:Slice<{kind}>,read src:Slice<{kind}>,read n:usize):void {{
 let i:usize=0;while(i<n){{dst[i]=src[i]*2.0+1.0;i=i+1;}}
}}
function inplace(write dst:Slice<{kind}>,read n:usize):void {{
 let i:usize=0;while(i<n){{dst[i]=dst[i]*2.0+1.0;i=i+1;}}
}}
extern(native) function dg_case():usize;
extern(native) function dg_n():usize;
extern(native) function dg_watch(a:usize,b:usize,h:usize,kind:usize,mode:usize):void;
extern(native) function dg_finish(n:usize):void;
extern(native) function dg_unexpected():void;
extern(native) function dg_header_ok():void;
trusted function hidden(write dst:Slice<{kind}>,read src:Slice<{kind}>,read n:usize,read p:Ptr<{kind}>):void {{
 let write t=place(p);let i:usize=0;while(i<n){{t=src[i]*0.0;dst[i]=src[i];i=i+1;}}
}}
trusted function short_case():void {{
 let a:[{kind};67]=[{a}];let b:[{kind};67]=[{b}];let aa=address_of(a);let bb=address_of(b);
 let mode=dg_case();dg_watch(aa,bb,0,{bytes},mode);
 let src=from_raw_parts(Ptr<{kind}>.from_address(aa),67);
 let dst=from_raw_parts(Ptr<{kind}>.from_address(bb),67);
 if(mode==11){{src=from_raw_parts(Ptr<{kind}>.from_address(aa),0);}}
 if(mode==12){{dst=from_raw_parts(Ptr<{kind}>.from_address(bb),0);}}
 kernel(write dst,src,1);dg_unexpected();
}}
trusted function hidden_case():void {{
 let a:[{kind};67]=[{a}];let b:[{kind};67]=[{b}];let aa=address_of(a);let bb=address_of(b);
 let dst=from_raw_parts(Ptr<{kind}>.from_address(bb),67);let h=address_of(dst);dg_watch(aa,bb,h,{bytes},10);
 let src=from_raw_parts(Ptr<{kind}>.from_address(aa),67);hidden(write dst,src,2,Ptr<{kind}>.from_address(h+8));dg_unexpected();
}}
trusted function header_case():void {{
 let a:[{kind};67]=[{a}];let b:[{kind};67]=[{b}];a[0]=-0.5;
 let aa=address_of(a);let bb=address_of(b);
 let view=from_raw_parts(Ptr<{kind}>.from_address(bb),{header_n});let header=address_of(view);
 dg_watch(aa,bb,header,{bytes},6);
 view=from_raw_parts(Ptr<{kind}>.from_address(header+8),{header_n});
 let src=from_raw_parts(Ptr<{kind}>.from_address(aa),2);
 kernel(write view,src,{header_n});dg_header_ok();
}}
trusted function inplace_case():void {{
 let a:[{kind};67]=[{a}];let b:[{kind};67]=[{b}];
 let aa=address_of(a);let bb=address_of(b);let n=dg_n();dg_watch(aa,bb,0,{bytes},9);
 let view=from_raw_parts(Ptr<{kind}>.from_address(aa),67);inplace(write view,n);dg_finish(n);
}}
trusted function main():void {{
 let mode=dg_case();if(mode==11||mode==12){{short_case();return;}}if(mode==10){{hidden_case();return;}}if(mode==6){{header_case();return;}}if(mode==9){{inplace_case();return;}}
 let a:[{kind};67]=[{a}];let b:[{kind};67]=[{b}];
 let aa=address_of(a);let bb=address_of(b);let n=dg_n();dg_watch(aa,bb,0,{bytes},mode);
 let src=from_raw_parts(Ptr<{kind}>.from_address(aa),67);
 let dst=from_raw_parts(Ptr<{kind}>.from_address(bb),67);
 if(mode==1){{dst=from_raw_parts(Ptr<{kind}>.from_address(aa+{bytes}),66);}}
 if(mode==2){{src=from_raw_parts(Ptr<{kind}>.from_address(aa+{bytes}),66);dst=from_raw_parts(Ptr<{kind}>.from_address(aa),67);}}
 if(mode==3){{dst=from_raw_parts(Ptr<{kind}>.from_address(aa),67);}}
 if(mode==4){{src=from_raw_parts(Ptr<{kind}>.from_address(aa),3);}}
 if(mode==5){{dst=from_raw_parts(Ptr<{kind}>.from_address(bb),3);}}

 if(mode==7||mode==8){{src=from_raw_parts(Ptr<{kind}>.from_address(18446744073709551608),0);}}
 kernel(write dst,src,n);
 if(mode>=4&&mode<=8){{dg_unexpected();}}
 dg_finish(n);
}}
"#
    )
}

#[test]
fn runtime_views_alias_tails_partial_writes_and_header_storage_match_scalar() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let dir = Scratch::new("dynamic_loop_native");
    let c = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/support/dynamic_loop_oracle.c");
    let obj = dir.join("oracle.o");
    let output = Command::new("clang")
        .args([
            "-O2",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-ffp-contract=off",
            "-D_CRT_SECURE_NO_WARNINGS",
            "-c",
        ])
        .arg(c)
        .arg("-o")
        .arg(&obj)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    for kind in ["f32", "f64"] {
        let file = dir.join("main.tn");
        std::fs::write(&file, source(kind)).unwrap();
        for opt in ["-O0", "-O2"] {
            for no_gc in [false, true] {
                for enabled in ["0", "1"] {
                    let exe = dir.join(format!("{kind}-{}-{no_gc}-{enabled}.exe", &opt[1..]));
                    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
                    cmd.args(["build", opt])
                        .arg(&file)
                        .arg("--link")
                        .arg(&obj)
                        .arg("-o")
                        .arg(&exe)
                        .env("TN_EXPERIMENTAL_DYNAMIC_LOOPS", enabled)
                        .env("TN_INCR_DIR", dir.join("cache"));
                    if no_gc {
                        cmd.arg("--no-gc");
                    }
                    let out = cmd.output().unwrap();
                    assert!(
                        out.status.success(),
                        "{kind} {opt} {no_gc}: {}",
                        String::from_utf8_lossy(&out.stderr)
                    );
                    for case in [0, 1, 2, 3, 9] {
                        for n in [0, 1, 3, 4, 17, 65] {
                            let out = Command::new(&exe)
                                .env("DG_CASE", case.to_string())
                                .env("DG_N", n.to_string())
                                .env("DG_MUTATE", "0")
                                .env("TN_GC_THRESHOLD", "1")
                                .output()
                                .unwrap();
                            assert!(
                                out.status.success(),
                                "{kind} {opt} {no_gc} enabled={enabled} case={case} n={n}: {}",
                                String::from_utf8_lossy(&out.stderr)
                            );
                            assert_eq!(
                                String::from_utf8_lossy(&out.stdout).replace('\r', ""),
                                "ok\n"
                            );
                        }
                    }
                    for (case, n) in [
                        (4, 5),
                        (5, 5),
                        (6, 2),
                        (7, 1),
                        (8, 2),
                        (10, 2),
                        (11, 1),
                        (12, 1),
                    ] {
                        let out = Command::new(&exe)
                            .env("DG_CASE", case.to_string())
                            .env("DG_N", n.to_string())
                            .env("DG_MUTATE", "0")
                            .output()
                            .unwrap();
                        if case == 6 && kind == "f64" {
                            assert!(
                                out.status.success(),
                                "{}",
                                String::from_utf8_lossy(&out.stderr)
                            );
                            assert_eq!(
                                String::from_utf8_lossy(&out.stdout).replace('\r', ""),
                                "header-ok\n"
                            );
                            continue;
                        }
                        assert_eq!(
                            out.status.code(),
                            Some(73),
                            "{kind} {opt} {no_gc} enabled={enabled} case={case}: {}",
                            String::from_utf8_lossy(&out.stderr)
                        );
                        assert!(String::from_utf8_lossy(&out.stderr).contains("partial-ok"));
                    }
                    let out = Command::new(&exe)
                        .env("DG_CASE", "0")
                        .env("DG_N", "17")
                        .env("DG_MUTATE", "1")
                        .output()
                        .unwrap();
                    assert_eq!(
                        out.status.code(),
                        Some(75),
                        "independent per-field oracle must reject compensating mutation"
                    );
                }
            }
        }
    }
}

fn successful(output: std::process::Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().replace('\r', "")
}

#[test]
fn header_overlap_reaches_original_scalar_path() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let dir = Scratch::new("dynamic_loop_route");
    let oracle = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/support/dynamic_loop_oracle.c");
    let object = dir.join("oracle.o");
    successful(
        Command::new("clang")
            .args(["-O0", "-D_CRT_SECURE_NO_WARNINGS", "-c"])
            .arg(oracle)
            .arg("-o")
            .arg(&object)
            .output()
            .unwrap(),
    );
    for kind in ["f32", "f64"] {
        let src = dir.join("main.tn");
        // Keep this diagnostic probe on the runtime guard: a literal one
        // now deliberately selects the separate checked scalar body.
        let count = if kind == "f32" { 2 } else { 1 };
        let text = source(kind).replace(
            &format!("kernel(write view,src,{count});"),
            "kernel(write view,src,dg_n());",
        );
        std::fs::write(&src, text).unwrap();
        for no_gc in [false, true] {
            let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
            command
                .args(["check", "-O0", "--emit-llvm"])
                .arg(&src)
                .env("TN_EXPERIMENTAL_DYNAMIC_LOOPS", "1");
            if no_gc {
                command.arg("--no-gc");
            }
            let ir = successful(command.output().unwrap());
            // Diagnostic IR only: observe the two loop headers without changing any
            // guard. Calls never enter the stock legality proof or timed executables.
            let guard = ir.find("dlv0_guard:").unwrap();
            let start = ir[..guard].rfind("define ").unwrap();
            let end = guard + ir[guard..].find("\n}").unwrap();
            let function = &ir[start..end];
            let fast = function
                .split("label %dlv0_bb")
                .nth(1)
                .unwrap()
                .split(',')
                .next()
                .unwrap();
            let fast_label = format!("dlv0_bb{fast}:\n");
            let scalar_label = format!("bb{fast}:\n");
            assert_eq!(function.matches(&fast_label).count(), 1);
            // Anchoring on a line boundary avoids replacing the suffix of dlv0_bbN.
            let scalar_label = format!("\n{scalar_label}");
            assert_eq!(function.matches(&scalar_label).count(), 1);
            let instrumented = function
                .replace(
                    &scalar_label,
                    &format!("{scalar_label}  call void @dg_route(i64 0)\n"),
                )
                .replace(
                    &fast_label,
                    &format!("{fast_label}  call void @dg_route(i64 1)\n"),
                );
            let instrumented = format!(
                "{}{}{}\ndeclare void @dg_route(i64)\n",
                &ir[..start],
                instrumented,
                &ir[end..]
            );
            let ll = dir.join("route.ll");
            std::fs::write(&ll, instrumented).unwrap();
            let runtime = dir.join("runtime.c");
            std::fs::write(&runtime, codegen_llvm::runtime_source_with(no_gc)).unwrap();
            let exe = dir.join("route.exe");
            successful(
                Command::new("clang")
                    .args(["-O0", "-ffp-contract=off", "-D_CRT_SECURE_NO_WARNINGS"])
                    .arg(&ll)
                    .arg(&runtime)
                    .arg(&object)
                    .args(test_support::runtime_link_args())
                    .arg("-o")
                    .arg(&exe)
                    .output()
                    .unwrap(),
            );
            let out = Command::new(&exe)
                .env("DG_CASE", "6")
                .env("DG_N", if kind == "f32" { "2" } else { "1" })
                .env("DG_REQUIRE_SCALAR", "1")
                .output()
                .unwrap();
            assert_eq!(
                out.status.code(),
                Some(if kind == "f32" { 73 } else { 0 }),
                "{kind} {no_gc}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert!(String::from_utf8_lossy(if kind == "f32" {
                &out.stderr
            } else {
                &out.stdout
            })
            .contains(if kind == "f32" {
                "partial-ok"
            } else {
                "header-ok"
            }));
        }
    }
}

#[test]
fn actual_o2_vector_arithmetic_requires_the_guarded_copy() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let dir = Scratch::new("dynamic_loop_vectors");
    for kind in ["f32", "f64"] {
        let src = dir.join("main.tn");
        std::fs::write(&src, KERNEL.replace("f32", kind)).unwrap();
        for mode in ["0", "1"] {
            let ir = successful(
                Command::new(env!("CARGO_BIN_EXE_tn"))
                    .args(["check", "-O2", "--emit-llvm"])
                    .arg(&src)
                    .env("TN_EXPERIMENTAL_DYNAMIC_LOOPS", mode)
                    .output()
                    .unwrap(),
            );
            let ll = dir.join("raw.ll");
            std::fs::write(&ll, ir).unwrap();
            let optimized = dir.join("optimized.ll");
            successful(
                Command::new("clang")
                    .args([
                        "-O2",
                        "-ffp-contract=off",
                        "-fno-slp-vectorize",
                        "-S",
                        "-emit-llvm",
                    ])
                    .arg(&ll)
                    .arg("-o")
                    .arg(&optimized)
                    .output()
                    .unwrap(),
            );
            let ir = std::fs::read_to_string(optimized).unwrap();
            for op in ["fmul <", "fadd <"] {
                assert_eq!(ir.contains(op), mode == "1", "{kind} mode{mode}: {op}");
            }
        }
    }
}

#[test]
fn default_debug_and_shared_profiles_do_not_install_dynamic_facts() {
    let dir = Scratch::new("dynamic_loop_profiles");
    let src = dir.join("main.tn");
    std::fs::write(&src, KERNEL).unwrap();
    for (flag, args) in [
        (None, vec![]),
        (Some("0"), vec![]),
        (Some("1"), vec!["-g"]),
        (Some("1"), vec!["--shared"]),
    ] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
        cmd.args(["check", "--emit-llvm"])
            .args(args)
            .arg(&src)
            .env_remove("TN_EXPERIMENTAL_DYNAMIC_LOOPS");
        if let Some(flag) = flag {
            cmd.env("TN_EXPERIMENTAL_DYNAMIC_LOOPS", flag);
        }
        let ir = successful(cmd.output().unwrap());
        assert!(!ir.contains("dlv0_guard:"));
    }
}

mod cache_receipt;

#[test]
fn dynamic_cache_keeps_modes_separate_and_reuses_same_mode() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let dir = Scratch::new("dynamic_loop_cache");
    let src = dir.join("main.tn");
    std::fs::write(&src, KERNEL).unwrap();
    let mut artifacts = Vec::new();
    for mode in ["0", "1", "1", "0"] {
        let exe = dir.join("main.exe");
        let ir = successful(
            Command::new(env!("CARGO_BIN_EXE_tn"))
                .args(["build", "-O2", "--emit-llvm"])
                .arg(&src)
                .arg("-o")
                .arg(&exe)
                .env("TN_INCR_DIR", dir.join("cache"))
                .env("TN_EXPERIMENTAL_DYNAMIC_LOOPS", mode)
                .output()
                .unwrap(),
        );
        assert_eq!(ir.contains("dlv0_guard:"), mode == "1");
        assert_eq!(successful(Command::new(&exe).output().unwrap()), "3\n");
        artifacts.push(std::fs::read(exe).unwrap());
    }
    assert!(
        artifacts[1] == artifacts[2],
        "same-mode cache hit changed artifact"
    );
    let cache = dir.join("cache");
    cache_receipt::assert_llvm_artifact(&cache, "dlv40", &artifacts[3]);
    cache_receipt::assert_llvm_artifact(&cache, "dlv42", &artifacts[2]);
}

#[test]
fn two_loops_keep_independent_snapshot_dominance_and_fallbacks() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let dir = Scratch::new("dynamic_loop_two");
    let source = r#"
function both(write d:Slice<f64>,read s:Slice<f64>,read n:usize,write e:Slice<f64>,read t:Slice<f64>,read m:usize):void {
 let i:usize=0;while(i<n){d[i]=s[i]*2.0+1.0;i=i+1;}
 let j:usize=0;while(j<m){e[j]=t[j]*2.0+1.0;j=j+1;}
}
trusted function main():void {
 let a:[f64;5]=[1.0,2.0,3.0,4.0,5.0];let b:[f64;4]=[0.0;4];
 let aa=address_of(a);let bb=address_of(b);
 let src=from_raw_parts(Ptr<f64>.from_address(aa),4);
 let shifted=from_raw_parts(Ptr<f64>.from_address(aa+8),4);
 let dst=from_raw_parts(Ptr<f64>.from_address(bb),4);
 both(write dst,src,4,write shifted,src,4);
 println(a[0]);println(a[1]);println(a[2]);println(a[3]);println(a[4]);
 println(b[0]);println(b[1]);println(b[2]);println(b[3]);
}
"#;
    for reverse in [false, true] {
        let text = if reverse {
            source.replace(
                "both(write dst,src,4,write shifted,src,4)",
                "both(write shifted,src,4,write dst,src,4)",
            )
        } else {
            source.to_string()
        };
        let src = dir.join("main.tn");
        std::fs::write(&src, text).unwrap();
        for mode in ["0", "1"] {
            let exe = dir.join("main.exe");
            let ir = successful(
                Command::new(env!("CARGO_BIN_EXE_tn"))
                    .args(["build", "-O2", "--emit-llvm"])
                    .arg(&src)
                    .arg("-o")
                    .arg(&exe)
                    .env("TN_EXPERIMENTAL_DYNAMIC_LOOPS", mode)
                    .output()
                    .unwrap(),
            );
            assert_eq!(
                ir.matches("_guard:").count(),
                if mode == "1" { 2 } else { 0 }
            );
            let expected = if reverse {
                "1\n3\n7\n15\n31\n3\n7\n15\n31\n"
            } else {
                "1\n3\n7\n15\n31\n3\n5\n7\n9\n"
            };
            assert_eq!(successful(Command::new(exe).output().unwrap()), expected);
        }
    }
}

#[test]
fn loop_explanation_distinguishes_unconditional_skip_from_guarded_permission() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let dir = Scratch::new("dynamic_loop_explain");
    let src = dir.join("main.tn");
    std::fs::write(&src, KERNEL).unwrap();
    let text = successful(
        Command::new(env!("CARGO_BIN_EXE_tn"))
            .args(["check", "--emit-loops"])
            .arg(src)
            .env("TN_EXPERIMENTAL_DYNAMIC_LOOPS", "1")
            .output()
            .unwrap(),
    );
    assert!(text.contains(", Skip"));
    assert!(text.contains("guarded fast copy"));
    assert!(text.contains("Vectorize only after length/overflow/alias/header guards"));
}

#[test]
fn overflow_predicates_reject_independently_of_lengths_without_payload_access() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let dir = Scratch::new("dynamic_loop_predicates");
    let src = dir.join("main.tn");
    std::fs::write(&src, KERNEL).unwrap();
    let ir = successful(
        Command::new(env!("CARGO_BIN_EXE_tn"))
            .args(["check", "--emit-llvm"])
            .arg(src)
            .env("TN_EXPERIMENTAL_DYNAMIC_LOOPS", "1")
            .output()
            .unwrap(),
    );
    let guard = ir.find("dlv0_guard:").unwrap();
    let start = ir[..guard].rfind("define ").unwrap();
    let function = &ir[start..];
    let body = function.find("bb0:\n").unwrap();
    let stop = body + function[body..].find("\nbb1:").unwrap();
    let prefix = function[body..stop]
        .lines()
        .filter(|l| !l.contains("@llvm.dbg.declare"))
        .map(|l| l.split(", !dbg").next().unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    let branch = prefix
        .split("label %dlv0_bb")
        .nth(1)
        .unwrap()
        .split(',')
        .next()
        .unwrap();
    let prefix = prefix
        .replace(&format!("label %dlv0_bb{branch}"), "label %dg_fast")
        .replace("label %bb1", "label %dg_scalar");
    // Execute only the emitted predicates, never a payload load/store. The fake
    // address/length inputs below are arithmetic test data, not language slices.
    let ll = format!(
        r#"target triple = "{}"
define void @guard(ptr %a0, {{ptr,i64}} %a1, i64 %a2) {{
{prefix}
dg_fast:
 call void @dg_answer(i64 1)
 ret void
dg_scalar:
 call void @dg_answer(i64 0)
 ret void
}}
declare {{i64,i1}} @llvm.umul.with.overflow.i64(i64,i64)
declare {{i64,i1}} @llvm.uadd.with.overflow.i64(i64,i64)
declare void @dg_answer(i64)
define void @dg_check(i64 %dp,i64 %dl,i64 %sp,i64 %sl,i64 %n) {{
 %d=alloca {{ptr,i64}}, align 8
 %p=inttoptr i64 %dp to ptr
 %q=inttoptr i64 %sp to ptr
 %d0=insertvalue {{ptr,i64}} poison,ptr %p,0
 %d1=insertvalue {{ptr,i64}} %d0,i64 %dl,1
 store {{ptr,i64}} %d1,ptr %d,align 8
 %s0=insertvalue {{ptr,i64}} poison,ptr %q,0
 %s1=insertvalue {{ptr,i64}} %s0,i64 %sl,1
 call void @guard(ptr %d,{{ptr,i64}} %s1,i64 %n)
 ret void
}}
"#,
        if cfg!(target_os = "windows") {
            "x86_64-pc-windows-msvc"
        } else {
            "x86_64-unknown-linux-gnu"
        }
    );
    let file = dir.join("guard.ll");
    std::fs::write(&file, ll).unwrap();
    let c = dir.join("check.c");
    std::fs::write(
        &c,
        r#"
#include <stdint.h>
#include <stdlib.h>
static uint64_t answer;
void dg_answer(uint64_t x){answer=x;}
void dg_check(uint64_t,uint64_t,uint64_t,uint64_t,uint64_t);
int main(void){
 dg_check(0x10000,8,0x20000,8,2);if(answer!=1)return 1;
 dg_check(0x10000,UINT64_MAX,0x20000,UINT64_MAX,(UINT64_C(1)<<62)+1);if(answer!=0)return 2;
 dg_check(0x10000,8,UINT64_MAX-7,8,2);if(answer!=0)return 3;
 dg_check(0x10000,8,0x10004,8,2);if(answer!=0)return 4;
 return 0;
}
"#,
    )
    .unwrap();
    for opt in ["-O0", "-O2"] {
        let exe = dir.join("guard.exe");
        successful(
            Command::new("clang")
                .arg(opt)
                .arg(&file)
                .arg(&c)
                .arg("-o")
                .arg(&exe)
                .output()
                .unwrap(),
        );
        successful(Command::new(&exe).output().unwrap());
    }
}

#[test]
fn caller_cardinality_routes_only_proven_short_calls_to_checked_scalar_copy() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let dir = Scratch::new("dynamic_call_context");
    let src = dir.join("main.tn");
    std::fs::write(&src, r#"
@experimental_opt(dynamic_loop)
function kernel(write d:Slice<f32>,read s:Slice<f32>,read n:usize):void {
 let i:usize=0;while(i<n){d[i]=s[i]*2.0+1.0;i=i+1;}
}
extern(native) function opaque():void;
function zero(write d:Slice<f32>,read s:Slice<f32>):void {kernel(write d,s,0);}
function one(write d:Slice<f32>,read s:Slice<f32>):void {kernel(write d,s,1);}
function copy(write d:Slice<f32>,read s:Slice<f32>):void {let n:usize=1;let m=n;kernel(write d,s,m);}
function le(write d:Slice<f32>,read s:Slice<f32>,read n:usize):void {if(n<=1){kernel(write d,s,n);}}
function lt(write d:Slice<f32>,read s:Slice<f32>,read n:usize):void {if(n<2){kernel(write d,s,n);}}
function inverse(write d:Slice<f32>,read s:Slice<f32>,read n:usize):void {if(n>1){}else{kernel(write d,s,n);}}
function unknown(write d:Slice<f32>,read s:Slice<f32>,read n:usize):void {kernel(write d,s,n);}
function two(write d:Slice<f32>,read s:Slice<f32>):void {kernel(write d,s,2);}
function changed(write d:Slice<f32>,read s:Slice<f32>,read n:usize):void {let k=n;if(k<=1){k=17;kernel(write d,s,k);}}
function joined(write d:Slice<f32>,read s:Slice<f32>,read n:usize):void {let k=n;if(n<=1){k=1;}kernel(write d,s,k);}
function call_barrier(write d:Slice<f32>,read s:Slice<f32>,read n:usize):void {if(n<=1){opaque();kernel(write d,s,n);}}
function main():void {}
"#).unwrap();
    let ir = successful(
        Command::new(env!("CARGO_BIN_EXE_tn"))
            .args(["check", "-O2", "--emit-llvm"])
            .arg(&src)
            .env_remove("TN_EXPERIMENTAL_DYNAMIC_LOOPS")
            .output()
            .unwrap(),
    );
    let clone = ir
        .lines()
        .find(|l| l.starts_with("define internal void @tn_dlv_scalar_v1_"))
        .expect("missing private scalar copy for proven zero/one calls");
    let name = clone.split('@').nth(1).unwrap().split('(').next().unwrap();
    assert_eq!(
        ir.matches(&format!("call void @{name}(")).count(),
        6,
        "only literal/copy/range-proven calls select the clone"
    );
    let start = ir.find(clone).unwrap();
    let body = &ir[start..start + ir[start..].find("\n}").unwrap()];
    assert!(!body.contains("_guard:"));
    assert!(body.contains("call void @tn_bounds_check("));
    assert!(
        body.contains("\"llvm.loop.vectorize.enable\", i1 false")
            || ir.contains("\"llvm.loop.vectorize.enable\", i1 false")
    );
    assert_eq!(
        ir.matches("_guard:").count(),
        1,
        "original guarded function is retained"
    );
}

#[test]
fn caller_cardinality_rejects_stale_aliased_join_and_backedge_facts() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let dir = Scratch::new("dynamic_call_adversarial");
    for (label, signature, code, expected) in [
        (
            "constant",
            "read n:usize",
            "let k:usize=1;k=k;kernel(write d,s,k);",
            1,
        ),
        (
            "join_both_small",
            "read n:usize",
            "let k=n;if(n>0){k=0;}else{k=1;}kernel(write d,s,k);",
            1,
        ),
        (
            "join_unknown",
            "read n:usize",
            "let k=n;if(n<=1){k=1;}kernel(write d,s,k);",
            0,
        ),
        (
            "backedge",
            "read n:usize",
            "let k:usize=1;let i:usize=0;while(i<2){kernel(write d,s,k);k=17;i=i+1;}",
            0,
        ),
        (
            "stale_comparison",
            "read n:usize",
            "let k=n;let c=k<=1;k=17;if(c){kernel(write d,s,k);}",
            0,
        ),
        (
            "exposed",
            "read n:usize",
            "let k=n;let p=address_of(k);if(k<=1){kernel(write d,s,k);}",
            0,
        ),
        (
            "indirect",
            "read n:usize,read p:Ptr<usize>",
            "let write k=place(p);k=1;kernel(write d,s,k);",
            0,
        ),
        (
            "write_parameter",
            "write n:usize",
            "if(n<=1){kernel(write d,s,n);}",
            0,
        ),
        (
            "false_ge",
            "read n:usize",
            "if(n>=2){}else{kernel(write d,s,n);}",
            1,
        ),
        (
            "strict_boundary",
            "read n:usize",
            "if(n<=2){kernel(write d,s,n);}",
            0,
        ),
        (
            "arithmetic_unknown",
            "read n:usize",
            "let k=n-n;kernel(write d,s,k);",
            0,
        ),
        (
            "after_call",
            "read n:usize",
            "if(n<=1){opaque();kernel(write d,s,n);}",
            0,
        ),
    ] {
        let src = dir.join("main.tn");
        let text = format!(
            r#"
@experimental_opt(dynamic_loop)
function kernel(write d:Slice<f32>,read s:Slice<f32>,read n:usize):void {{let i:usize=0;while(i<n){{d[i]=s[i]*2.0+1.0;i=i+1;}}}}
extern(native) function opaque():void;
trusted function caller(write d:Slice<f32>,read s:Slice<f32>,{signature}):void {{{code}}}
function main():void {{}}
"#
        );
        std::fs::write(&src, text).unwrap();
        let ir = successful(
            Command::new(env!("CARGO_BIN_EXE_tn"))
                .args(["check", "-O2", "--emit-llvm"])
                .arg(&src)
                .env_remove("TN_EXPERIMENTAL_DYNAMIC_LOOPS")
                .output()
                .unwrap(),
        );
        assert_eq!(
            ir.matches("call void @tn_dlv_scalar_v1_").count(),
            expected,
            "{label}"
        );
        assert_eq!(
            ir.matches("define internal void @tn_dlv_scalar_v1_")
                .count(),
            usize::from(expected > 0),
            "{label}"
        );
    }
}

#[test]
fn scalar_copy_names_avoid_imports_and_generic_instances_execute() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let dir = Scratch::new("dynamic_call_symbols");
    let src = dir.join("main.tn");
    let text = KERNEL
        .replace(
            "function kernel",
            "@experimental_opt(dynamic_loop)\nfunction kernel",
        )
        .replace("kernel(write b,a,4)", "kernel(write b,a,1)");
    std::fs::write(&src, &text).unwrap();
    let emit = |file: &std::path::Path| {
        successful(
            Command::new(env!("CARGO_BIN_EXE_tn"))
                .args(["check", "-O2", "--emit-llvm"])
                .arg(file)
                .env_remove("TN_EXPERIMENTAL_DYNAMIC_LOOPS")
                .output()
                .unwrap(),
        )
    };
    let ir = emit(&src);
    let line = ir
        .lines()
        .find(|l| l.starts_with("define internal void @tn_dlv_scalar_v1_"))
        .unwrap();
    let original = line.split('@').nth(1).unwrap().split('(').next().unwrap();
    let text = text.replace(
        "function main",
        &format!("@symbol(\"{original}\") extern(C) function reserved():void;\nfunction main"),
    );
    std::fs::write(&src, text).unwrap();
    let ir = emit(&src);
    assert!(ir.contains(&format!("declare void @{original}(")));
    assert!(!ir.contains(&format!("define internal void @{original}(")));
    assert!(ir.contains(&format!("define internal void @{original}_1(")));
    let generic = r#"
@experimental_opt(dynamic_loop)
function kernel<T>(write d:Slice<T>,read s:Slice<T>,read n:usize):void {let i:usize=0;while(i<n){d[i]=s[i];i=i+1;}}
function main():void {
 let a:[f32]=[2.0,3.0];let b:[f32]=[0.0,0.0];let c:[f64]=[5.0,7.0];let d:[f64]=[0.0,0.0];
 kernel<f32>(write b,a,1);kernel<f64>(write d,c,1);
 println(b[0]);println(b[1]);println(d[0]);println(d[1]);
}
"#;
    std::fs::write(&src, generic).unwrap();
    let ir = emit(&src);
    assert_eq!(
        ir.matches("define internal void @tn_dlv_scalar_v1_")
            .count(),
        2
    );
    for no_gc in [false, true] {
        let exe = dir.join("main.exe");
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
        cmd.args(["build", "-O2"])
            .arg(&src)
            .arg("-o")
            .arg(&exe)
            .env_remove("TN_EXPERIMENTAL_DYNAMIC_LOOPS");
        if no_gc {
            cmd.arg("--no-gc");
        }
        successful(cmd.output().unwrap());
        assert_eq!(
            successful(
                Command::new(&exe)
                    .env("TN_GC_THRESHOLD", "1")
                    .output()
                    .unwrap()
            ),
            "2\n0\n5\n0\n"
        );
    }
}
