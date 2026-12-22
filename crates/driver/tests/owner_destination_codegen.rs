use std::process::{Command, Output};
use test_support::scratch::Scratch;

const SOURCE: &str = r#"
import alloc.array;
struct Owner {rows:array.Array<u64>,pad:[u64;506],extra:array.Array<u64>,}
function make(x:u64):Owner {
 let rows=array.Array<u64>.with_capacity(1);rows.push(x);
 return Owner(rows,[x+1;506],array.Array<u64>.with_capacity(1));
}
function main():void {let a=make(7);let b=make(19);println(a.rows.len());println(b.extra.capacity());}
"#;
const NESTED: &str = r#"
import alloc.array;
struct Owner {rows:array.Array<u64>,pad:[[u64;4];126],extra:array.Array<u64>,}
function make(x:u64):Owner {
 let rows=array.Array<u64>.with_capacity(1);rows.push(x);
 return Owner(rows,[[x+1;4];126],array.Array<u64>.with_capacity(1));
}
function main():void {let a=make(7);let b=make(19);println(a.rows.len());println(b.extra.capacity());}
"#;
fn success(out: Output) -> String {
    assert!(
        out.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().replace('\r', "")
}
#[test]
fn private_clone_preserves_original_and_eliminates_large_factory_slots() {
    let dir = Scratch::new("owner-slot-codegen");
    let src = dir.join("main.tn");
    std::fs::write(&src, SOURCE).unwrap();
    let mut outputs = Vec::new();
    for mode in ["0", "1"] {
        outputs.push(success(
            Command::new(env!("CARGO_BIN_EXE_tn"))
                .current_dir(&*dir)
                .env("TN_EXPERIMENTAL_OWNER_SLOTS", mode)
                .args(["check", "--emit-llvm"])
                .arg(&src)
                .output()
                .unwrap(),
        ));
    }
    assert!(!outputs[0].contains("tn_i4_slot_v1_"));
    let clone = outputs[1]
        .split("define internal void @tn_i4_slot_v1_")
        .nth(1)
        .expect("proven private clone")
        .split("\n}")
        .next()
        .unwrap();
    assert!(!clone.contains("alloca [506 x i64]"));
    let owner_ty = outputs[1]
        .lines()
        .find(|l| l.starts_with("%tn_s") && l.contains("[506 x i64]"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap();
    assert!(
        !clone.contains(&format!("alloca {owner_ty},")),
        "returned owner slot must be the output: {clone}"
    );
    assert!(clone.contains("%owner_out"));
    assert!(
        outputs[1].contains(" = call %tn_s"),
        "normal value ABI definitions remain for unoptimized calls"
    );
}

#[test]
fn nested_scalar_array_binds_only_the_outer_destination() {
    let dir = Scratch::new("owner-slot-nested-ir");
    let src = dir.join("main.tn");
    std::fs::write(&src, NESTED).unwrap();
    let ir = success(
        Command::new(env!("CARGO_BIN_EXE_tn"))
            .env("TN_EXPERIMENTAL_OWNER_SLOTS", "1")
            .args(["check", "--emit-llvm"])
            .arg(&src)
            .output()
            .unwrap(),
    );
    let clone = ir
        .split("define internal void @tn_i4_slot_v1_")
        .nth(1)
        .expect("nested scalar repeat admitted")
        .split("\n}")
        .next()
        .unwrap();
    assert!(clone.contains("%owner_field1"));
    assert!(!clone.contains("alloca [126 x [4 x i64]]"));
    assert!(
        clone.contains("alloca [4 x i64]"),
        "inner row is an independent value"
    );
    assert!(clone.contains("store [4 x i64]"));
}

#[test]
fn proven_slot_result_moves_to_its_binding_without_scalarizing_the_aggregate() {
    let dir = Scratch::new("owner-slot-bulk-result");
    let src = dir.join("main.tn");
    let prefix = &NESTED[..NESTED.find("function main").unwrap()];
    std::fs::write(
        &src,
        format!("{prefix}function main():void{{let value=make(7);}}"),
    )
    .unwrap();
    let ir = success(
        Command::new(env!("CARGO_BIN_EXE_tn"))
            .env("TN_EXPERIMENTAL_OWNER_SLOTS", "1")
            .args(["check", "--emit-llvm"])
            .arg(&src)
            .output()
            .unwrap(),
    );
    let caller = ir
        .split("\ndefine ")
        .find(|f| f.contains("call void @tn_i4_slot_v1_"))
        .unwrap();
    let call = caller
        .lines()
        .find(|l| l.contains("call void @tn_i4_slot_v1_"))
        .unwrap();
    let source = call
        .split(',')
        .next()
        .unwrap()
        .split_whitespace()
        .last()
        .unwrap();
    let owner = ir
        .lines()
        .find(|l| l.starts_with("%tn_s") && l.contains("[126 x [4 x i64]]"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap();
    let destination = caller
        .lines()
        .filter(|l| l.contains(&format!("alloca {owner},")))
        .map(|l| l.split_whitespace().next().unwrap())
        .find(|l| *l != source)
        .unwrap();
    assert!(caller.contains(&format!("call void @llvm.memmove.p0.p0.i64(ptr {destination}, ptr {source}, i64 4112, i1 false)")), "keep completed owner transfer as a bulk move");
}

#[test]
fn nested_destination_keeps_depth_zero_exposure_and_frame_fences() {
    let cases = [
        NESTED
            .replace("[[u64;4];126]", "[[[u64;2];2];126]")
            .replace("[[x+1;4];126]", "[[[x+1;2];2];126]"),
        NESTED.replace("u64;4", "u64;0").replace("x+1;4", "x+1;0"),
        NESTED.replace("126", "0"),
        NESTED.replace("126", "3000"),
        NESTED.replace("let rows=", "let managed rows="),
        NESTED
            .replace("[[u64;4];126]", "[vec<f32,4>;126]")
            .replace("[[x+1;4];126]", "[vec4(1.0);126]"),
        NESTED.replace(
            "return Owner(rows,[[x+1;4];126]",
            "let row:[u64;4]=[x+1,x+2,x+3,x+4];return Owner(rows,[row;126]",
        ),
    ];
    for (i, source) in cases.iter().enumerate() {
        let dir = Scratch::new(&format!("owner-slot-nested-negative-{i}"));
        let src = dir.join("main.tn");
        std::fs::write(&src, source).unwrap();
        let ir = success(
            Command::new(env!("CARGO_BIN_EXE_tn"))
                .env("TN_EXPERIMENTAL_OWNER_SLOTS", "1")
                .args(["check", "--emit-llvm"])
                .arg(&src)
                .output()
                .unwrap(),
        );
        assert!(!ir.contains("tn_i4_slot_v1_"), "case {i}");
    }
}

#[test]
fn native_fields_roots_loops_overwrite_and_release_match_both_modes() {
    native_owner_fields(SOURCE, 506, "owner-slot-native");
}

#[test]
fn nested_native_fields_roots_loops_overwrite_and_release_match_both_modes() {
    native_owner_fields(NESTED, 504, "owner-slot-native-nested");
}

fn native_owner_fields(base: &str, count: usize, tag: &str) {
    let dir = Scratch::new(tag);
    let c = dir.join("audit.c");
    let obj = dir.join("audit.o");
    std::fs::write(
        &c,
        r#"
#include <stdint.h>
uint64_t audit(uintptr_t address,uint64_t value) {
 const uint64_t *p=(const uint64_t *)address;
 for (unsigned i=0;i<PADCOUNT;i++) if(p[i]!=value)return 0;
 return 1;
}
"#
        .replace("PADCOUNT", &count.to_string()),
    )
    .unwrap();
    success(
        Command::new("clang")
            .args(["-O2", "-Wall", "-Wextra", "-Werror", "-c"])
            .arg(&c)
            .arg("-o")
            .arg(&obj)
            .output()
            .unwrap(),
    );
    let src = dir.join("main.tn");
    let source = base[..base.find("function main").unwrap()].to_string()
        + r#"
import core.mem;
extern(native) function audit(address:usize,value:u64):u64;
trusted function main():void {
 let before=mem.alloc_count();let released=mem.free_count();
 let i=0;while(i<2){
   let a=make(7);let b=make(19);
   println(audit(address_of(a.pad),8));println(audit(address_of(b.pad),20));
   let av=a.rows.slice();let bv=b.rows.slice();println(av[0]);println(bv[0]);
   a=make(31);println(audit(address_of(a.pad),32));
   let cv=a.rows.slice();println(cv[0]);i=i+1;
 }
 println(mem.alloc_count()-before);println(mem.free_count()-released);
}
"#;
    std::fs::write(&src, source).unwrap();
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            let mut observations = Vec::new();
            let mut images = Vec::new();
            for mode in ["0", "1", "1", "0"] {
                let exe = dir.join("program.exe");
                let mut build = Command::new(env!("CARGO_BIN_EXE_tn"));
                build
                    .current_dir(&*dir)
                    .env("TN_EXPERIMENTAL_OWNER_SLOTS", mode)
                    .args(["build", opt, "--emit-llvm"])
                    .arg(&src)
                    .arg("--link")
                    .arg(&obj)
                    .arg("-o")
                    .arg(&exe);
                if no_gc {
                    build.arg("--no-gc");
                }
                let ir = success(build.output().unwrap());
                assert_eq!(ir.contains("call void @tn_i4_slot_v1_"), mode == "1");
                images.push(text_section(&std::fs::read(&exe).unwrap()));
                let out = success(
                    Command::new(exe)
                        .env("TN_GC_THRESHOLD", "1")
                        .output()
                        .unwrap(),
                );
                let lines: Vec<_> = out.lines().collect();
                assert_eq!(
                    &lines[..12],
                    ["1", "1", "7", "19", "1", "31", "1", "1", "7", "19", "1", "31"]
                );
                let allocations: u64 = lines[12].parse().unwrap();
                let frees: u64 = lines[13].parse().unwrap();
                assert_eq!(allocations, 12);
                eprintln!("{opt} mode={mode} no_gc={no_gc}: alloc={allocations} free={frees}");
                if no_gc {
                    assert_eq!(allocations, frees, "every source transferred/released once");
                }
                observations.push(out);
            }
            // Switching back relinks. PE import-table ordering may change
            // RIP-relative displacements even for byte-identical LLVM input.
            // All fields, releases and mode-specific calls above must still match.
            assert_eq!(images[1], images[2], "mode1 cache hit parity");
            if opt == "-O0" {
                assert_ne!(images[0], images[1], "mode switch must change native code");
            }
            assert!(
                observations.iter().all(|s| s == &observations[0]),
                "{opt} no_gc={no_gc}: {observations:?}"
            );
        }
    }
}

fn text_section(bytes: &[u8]) -> Vec<u8> {
    // This native matrix is Windows x86_64, matching the experiment's first host.
    if !cfg!(target_os = "windows") {
        return bytes.to_vec();
    }
    fn u16le(b: &[u8], p: usize) -> usize {
        u16::from_le_bytes(b[p..p + 2].try_into().unwrap()) as usize
    }
    fn u32le(b: &[u8], p: usize) -> usize {
        u32::from_le_bytes(b[p..p + 4].try_into().unwrap()) as usize
    }
    let pe = u32le(bytes, 0x3c);
    assert_eq!(&bytes[pe..pe + 4], b"PE\0\0");
    let first = pe + 24 + u16le(bytes, pe + 20);
    for index in 0..u16le(bytes, pe + 6) {
        let row = first + index * 40;
        if &bytes[row..row + 5] == b".text" {
            let size = u32le(bytes, row + 16);
            let start = u32le(bytes, row + 20);
            return bytes[start..start + size].to_vec();
        }
    }
    panic!("PE has no .text");
}

#[test]
fn debug_shared_and_unsupported_target_keep_existing_contract() {
    let dir = Scratch::new("owner-slot-exclusions");
    let src = dir.join("main.tn");
    std::fs::write(&src, SOURCE).unwrap();
    for flags in [vec!["-g"], vec!["--shared"]] {
        let ir = success(
            Command::new(env!("CARGO_BIN_EXE_tn"))
                .current_dir(&*dir)
                .env("TN_EXPERIMENTAL_OWNER_SLOTS", "1")
                .args(["check", "--emit-llvm"])
                .args(flags)
                .arg(&src)
                .output()
                .unwrap(),
        );
        assert!(!ir.contains("tn_i4_slot_v1_"));
    }
}

#[test]
fn experimental_mode_does_not_bypass_unsupported_ffi_targets() {
    let dir = Scratch::new("owner-slot-unsupported-target");
    let src = dir.join("main.tn");
    std::fs::write(&src, SOURCE).unwrap();
    for mode in ["0", "1"] {
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .current_dir(&*dir)
            .env("TN_EXPERIMENTAL_OWNER_SLOTS", mode)
            .args([
                "check",
                "--emit-llvm",
                "--target-triple=aarch64-unknown-linux-gnu",
            ])
            .arg(&src)
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("E4909"));
    }
}

#[test]
fn experiment_does_not_enable_forbidden_function_values() {
    let dir = Scratch::new("owner-slot-function-value");
    let src = dir.join("main.tn");
    std::fs::write(
        &src,
        SOURCE.replace("let b=make(19)", "let f=make;let b=f(19)"),
    )
    .unwrap();
    for mode in ["0", "1"] {
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .current_dir(&*dir)
            .env("TN_EXPERIMENTAL_OWNER_SLOTS", mode)
            .arg("check")
            .arg(&src)
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("E4924"));
    }
}
