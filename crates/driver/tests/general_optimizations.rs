//! General effect consumers, ordinary store checks and pointwise helper legality.
use std::process::Command;
use test_support::scratch::Scratch;

fn ir(tag: &str, text: &str, bounds: bool, dynamic: bool) -> String {
    let scratch = Scratch::new(tag);
    let src = scratch.join("main.tn");
    std::fs::write(&src, text).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .args(["check", "-O2", "--emit-llvm"])
        .arg(&src)
        .env(
            "TN_EXPERIMENTAL_BOUNDS_CHECKS",
            if bounds { "1" } else { "0" },
        )
        .env(
            "TN_EXPERIMENTAL_DYNAMIC_LOOPS",
            if dynamic { "1" } else { "0" },
        )
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn read_only_view_calls_preserve_a_prior_check_transitively() {
    let text = r#"
function sample(read xs:Slice<i32>,read i:usize):i32{return xs[i]+1;}
function bridge(read xs:Slice<i32>,read i:usize):i32{return sample(xs,i);}
function kernel(read xs:Slice<i32>,read i:usize):i32{let a=xs[i];let t=bridge(xs,i);let b=xs[i];return a+b+t;}
function main():void{let xs=[10,20,30,40];println(kernel(xs,1));}
"#;
    let result = ir("general_read_view", text, true, false);
    assert_eq!(
        result.matches("call void @tn_bounds_check(").count(),
        2,
        "retain helper/first read checks, remove only repeated caller read"
    );
}

#[test]
fn read_only_internal_storage_preserves_a_prior_check() {
    let text = r#"
let g:i32=7;
function observe():i32{return g;}
function bridge():i32{return observe();}
function kernel(read i:usize):i32{let xs=[10,20,30,40];let a=xs[i];let t=bridge();let b=xs[i];return a+b+t;}
function main():void{println(kernel(1));}
"#;
    let result = ir("general_read_storage", text, true, false);
    assert_eq!(
        result.matches("call void @tn_bounds_check(").count(),
        1,
        "read-only storage is not a write effect"
    );
}

#[test]
fn checked_store_consumes_read_fact_but_never_publishes_post_store_fact() {
    let text = r#"
function kernel(read i:usize):i32{let xs=[10,20,30,40];let a=xs[i];xs[i]=a+1;let b=xs[i];return b;}
function main():void{println(kernel(1));}
"#;
    let result = ir("general_read_store", text, true, false);
    assert_eq!(
        result.matches("call void @tn_bounds_check(").count(),
        2,
        "first read and post-store read remain checked"
    );
}

const HELPERS: &str = r#"
function leaf(read x:f32):f32{return x*0.5+0.125;}
function bridge(read x:f32):f32{return leaf(x);}
"#;
#[test]
fn mixed_fp_helpers_keep_flags_and_checked_small_count_results() {
    for ty in ["f32", "f64"] {
        for (leaf_attr, kernel_attr) in [("", ""), ("@fast_math", ""), ("", "@fast_math")] {
            let scratch = Scratch::new("general_mixed_fp");
            let src = scratch.join("main.tn");
            let text = format!(
                r#"{leaf_attr}
function leaf(read x:{ty}):{ty}{{return x*0.5+0.125;}}
{kernel_attr}
function kernel(write d:Slice<{ty}>,read s:Slice<{ty}>,read n:usize):void{{let i:usize=0;while(i<n){{d[i]=leaf(s[i]);i=i+1;}}}}
function main():void{{let a:[{ty}]=[2.0,2.0,2.0];let b:[{ty}]=[0.0,0.0,0.0];kernel(write b,a,0);if(b[0]!=0.0){{println("bad0");}}kernel(write b,a,1);if(b[0]!=1.125 || b[1]!=0.0){{println("bad1");}}kernel(write b,a,2);if(b[0]!=1.125 || b[1]!=1.125 || b[2]!=0.0){{println("bad2");}}println("ok");}}
"#
            );
            std::fs::write(&src, &text).unwrap();
            let raw = ir("general_mixed_flags", &text, false, true);
            assert!(raw.contains("_guard:"));
            assert_eq!(raw.contains("fmul fast"), !leaf_attr.is_empty());
            assert_eq!(raw.contains("fadd fast"), !leaf_attr.is_empty());
            for opt in ["-O0", "-O2"] {
                for no_gc in [false, true] {
                    let exe = scratch.join("main.exe");
                    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
                    cmd.args(["build", opt])
                        .arg(&src)
                        .arg("-o")
                        .arg(&exe)
                        .env("TN_EXPERIMENTAL_DYNAMIC_LOOPS", "1")
                        .env("TN_EXPERIMENTAL_BOUNDS_CHECKS", "0");
                    if no_gc {
                        cmd.arg("--no-gc");
                    }
                    let out = cmd.output().unwrap();
                    assert!(
                        out.status.success(),
                        "{}",
                        String::from_utf8_lossy(&out.stderr)
                    );
                    let out = Command::new(&exe).output().unwrap();
                    assert!(out.status.success());
                    assert_eq!(
                        String::from_utf8(out.stdout).unwrap().replace('\r', ""),
                        "ok\n"
                    );
                }
            }
        }
    }
}
#[test]
fn dynamic_pointwise_float_helpers_have_a_guarded_copy() {
    let text = format!(
        r#"{HELPERS}
function kernel(write dst:Slice<f32>,read src:Slice<f32>,read n:usize):void{{let i:usize=0;while(i<n){{dst[i]=bridge(src[i]);i=i+1;}}}}
function main():void{{let a:[f32]=[2.0,2.0,2.0,2.0];let b:[f32]=[0.0,0.0,0.0,0.0];kernel(write b,a,4);println(b[0]);}}
"#
    );
    let result = ir("general_dynamic_helpers", &text, false, true);
    assert!(
        result.contains("dlv0_guard:"),
        "exact nontrapping float helper is not a memory effect"
    );
}
#[test]
fn static_pointwise_float_helpers_receive_typed_vector_permission() {
    let text = format!(
        r#"{HELPERS}
function main():void{{let a:[f32;129]=[2.0;129];let b:[f32;129]=[0.0;129];let i:usize=0;while(i<129){{b[i]=bridge(a[i]);i=i+1;}}println(b[17]);}}
"#
    );
    let result = ir("general_static_helpers", &text, false, false);
    assert!(
        result.contains("\"llvm.loop.vectorize.enable\", i1 true"),
        "fresh pointwise memory loop with a closed float helper stays independent"
    );
}

#[test]
fn mutation_retention_and_foreign_storage_do_not_preserve_read_checks() {
    for (tag, helper) in [
        (
            "write_global",
            "let g:i32=7;function bridge():i32{g=g+1;return g;}",
        ),
        (
            "foreign_global",
            "extern(C) let g:i32;function bridge():i32{return g;}",
        ),
        (
            "foreign_call",
            "extern(native) function opaque():i32;function bridge():i32{return opaque();}",
        ),
    ] {
        let text = format!(
            r#"{helper}
function kernel(read xs:Slice<i32>,read i:usize):i32{{let a=xs[i];let t=bridge();let b=xs[i];return a+b+t;}}
function main():void{{let xs=[10,20,30];println(kernel(xs,1));}}
"#
        );
        let result = ir(tag, &text, true, false);
        assert_eq!(
            result.matches("call void @tn_bounds_check(").count(),
            2,
            "{tag}"
        );
    }
}
#[test]
fn effectful_trapping_recursive_and_memory_helpers_stay_out_of_vector_permission() {
    for (tag,helpers) in [
  ("print", "function bridge(read x:f32):f32{println(x);return x*2.0;}"),
  ("storage", "let g:f32=1.0;function bridge(read x:f32):f32{return x+g;}"),
  ("trap", "function bridge(read x:f32):f32{let z:i8=127;z=z+1;return x*2.0;}"),
  ("recursive", "function bridge(read x:f32):f32{return bridge(x);}"),
  ("foreign", "extern(native) function opaque(read x:f32):f32;function bridge(read x:f32):f32{return opaque(x);}"),
 ] {
  let text=format!(r#"{helpers}
function kernel(write dst:Slice<f32>,read src:Slice<f32>,read n:usize):void{{let i:usize=0;while(i<n){{dst[i]=bridge(src[i]);i=i+1;}}}}
function main():void{{let a:[f32]=[2.0,2.0,2.0,2.0];let b:[f32]=[0.0,0.0,0.0,0.0];kernel(write b,a,4);}}
"#);
  let result=ir(tag,&text,false,true);assert!(!result.contains("_guard:"),"{tag}");
  assert!(!result.contains("\"llvm.loop.vectorize.enable\", i1 true"),"{tag}");
 }
}

#[test]
fn read_store_unsigned_indices_share_the_same_normalization() {
    for ty in ["u8", "u16", "u32"] {
        let values = std::iter::repeat_n("0", 256).collect::<Vec<_>>().join(",");
        let text = format!(
            r#"
function kernel(read i:{ty}):void{{let xs=[{values}];let v=xs[i];xs[i]=v+1;println(xs[200]);}}
function main():void{{kernel(200);}}
"#
        );
        let result = ir("general_unsigned_store", &text, true, false);
        let bits = ty.trim_start_matches('u');
        assert!(
            result.matches(&format!("zext i{bits} ")).count() >= 2,
            "a read proof must not authorize a differently widened write: {ty}"
        );
    }
}

#[test]
fn unsigned_store_native_audits_all_fields_in_both_memory_and_check_modes() {
    let scratch = Scratch::new("general_unsigned_native");
    for ty in ["u8", "u16", "u32"] {
        let values = std::iter::repeat_n("0", 256).collect::<Vec<_>>().join(",");
        let text = format!(
            r#"
function kernel(read i:{ty}):void{{let xs=[{values}];let v=xs[i];xs[i]=v+1;let j:usize=0;while(j<256){{let expected:i32=0;if(j==200){{expected=1;}}if(xs[j]!=expected){{println("bad");return;}}j=j+1;}}println("ok");}}
function main():void{{kernel(200);}}
"#
        );
        let src = scratch.join("main.tn");
        std::fs::write(&src, text).unwrap();
        for opt in ["-O0", "-O2"] {
            for no_gc in [false, true] {
                for mode in ["0", "1"] {
                    let exe = scratch.join("main.exe");
                    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
                    cmd.args(["build", opt])
                        .arg(&src)
                        .arg("-o")
                        .arg(&exe)
                        .env("TN_EXPERIMENTAL_BOUNDS_CHECKS", mode)
                        .env("TN_EXPERIMENTAL_DYNAMIC_LOOPS", "0");
                    if no_gc {
                        cmd.arg("--no-gc");
                    }
                    let out = cmd.output().unwrap();
                    assert!(
                        out.status.success(),
                        "{}",
                        String::from_utf8_lossy(&out.stderr)
                    );
                    let out = Command::new(&exe)
                        .env("TN_GC_THRESHOLD", "1")
                        .output()
                        .unwrap();
                    assert!(
                        out.status.success(),
                        "{ty} {opt} {no_gc} {mode}: {}",
                        String::from_utf8_lossy(&out.stderr)
                    );
                    assert_eq!(
                        String::from_utf8(out.stdout).unwrap().replace('\r', ""),
                        "ok\n"
                    );
                }
            }
        }
    }
}

#[test]
fn helper_transitive_depth_is_bounded_independently_of_definition_order() {
    for length in [2, 8, 9, 64] {
        for reverse in [false, true] {
            let mut functions = Vec::new();
            for i in 0..length {
                let body = if i + 1 == length {
                    "x*0.5+0.125".to_string()
                } else {
                    format!("h{}(x)", i + 1)
                };
                functions.push(format!("function h{i}(read x:f32):f32{{return {body};}}"));
            }
            if reverse {
                functions.reverse();
            }
            let text = format!(
                r#"{}
function kernel(write d:Slice<f32>,read s:Slice<f32>,read n:usize):void{{let i:usize=0;while(i<n){{d[i]=h0(s[i]);i=i+1;}}}}
function main():void{{let a:[f32]=[2.0,2.0];let b:[f32]=[0.0,0.0];kernel(write b,a,2);}}
"#,
                functions.join("\n")
            );
            assert_eq!(
                ir("general_helper_depth", &text, false, true).contains("_guard:"),
                length <= 8,
                "length={length} reverse={reverse}"
            );
        }
    }
}

#[test]
fn optimized_static_helper_loop_contains_live_vector_arithmetic() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let scratch = Scratch::new("general_helper_vector");
    let src = scratch.join("main.tn");
    let text = format!(
        r#"{HELPERS}
extern(native) function seed(read i:usize):f32;
function main():void{{let a:[f32;129]=[0.0;129];let b:[f32;129]=[0.0;129];let j:usize=0;while(j<129){{a[j]=seed(j);j=j+1;}}let i:usize=0;while(i<129){{b[i]=bridge(a[i]);i=i+1;}}println(b[17]);}}
"#
    );
    std::fs::write(&src, text).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .args(["check", "-O2", "--emit-llvm"])
        .arg(&src)
        .env("TN_EXPERIMENTAL_DYNAMIC_LOOPS", "0")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let ll = scratch.join("raw.ll");
    std::fs::write(&ll, &out.stdout).unwrap();
    let opt = scratch.join("opt.ll");
    let out = Command::new("clang")
        .args([
            "-O2",
            "-ffp-contract=off",
            "-fno-slp-vectorize",
            "-S",
            "-emit-llvm",
        ])
        .arg(&ll)
        .arg("-o")
        .arg(&opt)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let optimized = std::fs::read_to_string(&opt).unwrap();
    assert!(
        optimized.contains("fmul <") && optimized.contains("fadd <"),
        "main is the only vector-bearing function; permission must reach the used loop"
    );
}
#[test]
fn header_overlapping_element_store_invalidates_later_bounds() {
    let scratch = Scratch::new("general_header_store");
    let src = scratch.join("main.tn");
    let a = (0..67)
        .map(|i| format!("{}.0", i + 1))
        .collect::<Vec<_>>()
        .join(",");
    let b = (0..67)
        .map(|i| format!("-{}.0", 1000 + i))
        .collect::<Vec<_>>()
        .join(",");
    let text = format!(
        r#"
extern(native) function dg_watch(a:usize,b:usize,h:usize,kind:usize,mode:usize):void;
extern(native) function dg_unexpected():void;
trusted function main():void{{let a:[f64;67]=[{a}];let b:[f64;67]=[{b}];a[0]=-0.5;let aa=address_of(a);let bb=address_of(b);let view=from_raw_parts(Ptr<f64>.from_address(bb),1);let h=address_of(view);dg_watch(aa,bb,h,8,6);view=from_raw_parts(Ptr<f64>.from_address(h+8),1);let i:usize=0;let first=view[i];view[i]=0.0;let second=view[i];dg_unexpected();}}
"#
    );
    std::fs::write(&src, text).unwrap();
    let obj = scratch.join("oracle.o");
    let oracle = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/support/dynamic_loop_oracle.c");
    let out = Command::new("clang")
        .args(["-O2", "-D_CRT_SECURE_NO_WARNINGS", "-c"])
        .arg(oracle)
        .arg("-o")
        .arg(&obj)
        .output()
        .unwrap();
    assert!(out.status.success());
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            for mode in ["0", "1"] {
                let exe = scratch.join("main.exe");
                let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
                cmd.args(["build", opt])
                    .arg(&src)
                    .arg("--link")
                    .arg(&obj)
                    .arg("-o")
                    .arg(&exe)
                    .env("TN_EXPERIMENTAL_BOUNDS_CHECKS", mode)
                    .env("TN_EXPERIMENTAL_DYNAMIC_LOOPS", "0");
                if no_gc {
                    cmd.arg("--no-gc");
                }
                let out = cmd.output().unwrap();
                assert!(
                    out.status.success(),
                    "{}",
                    String::from_utf8_lossy(&out.stderr)
                );
                let out = Command::new(&exe).output().unwrap();
                assert_eq!(
                    out.status.code(),
                    Some(73),
                    "{opt} {no_gc} {mode}: {}",
                    String::from_utf8_lossy(&out.stderr)
                );
                assert!(String::from_utf8_lossy(&out.stderr).contains("partial-ok"));
            }
        }
    }
}
