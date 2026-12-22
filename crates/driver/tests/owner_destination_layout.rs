//! Observe actual LLVM stack alignment, disjoint live owners and POD field offsets.
use std::process::{Command, Output};
use test_support::scratch::Scratch;

fn success(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().replace('\r', "")
}

#[test]
fn actual_stack_slots_match_bounded_destination_requirements() {
    let scratch = Scratch::new("owner-destination-layout");
    let c = scratch.join("audit.c");
    let object = scratch.join("audit.o");
    std::fs::write(
        &c,
        r#"
#include <stdint.h>
uint64_t slot_audit(uintptr_t base, uintptr_t pad, uintptr_t other,
                    uintptr_t bytes, uintptr_t alignment, uint64_t value) {
    if (bytes < 4088 || (alignment != 8 && alignment != 32) ||
        base % alignment || pad % 8 || pad < base || pad-base != 40 ||
        base > UINTPTR_MAX-bytes || other > UINTPTR_MAX-bytes ||
        !(base+bytes <= other || other+bytes <= base)) return 0;
    const uint64_t *values=(const uint64_t *)pad;
    for (uintptr_t i=0;i<506;i++) if (values[i]!=value) return 0;
    return 1;
}
"#,
    )
    .unwrap();
    success(
        Command::new("clang")
            .args(["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror", "-c"])
            .arg(&c)
            .arg("-o")
            .arg(&object)
            .output()
            .unwrap(),
    );
    for (annotation, bytes, align) in [("", 4088, 8), ("@align(32)", 4096, 32)] {
        let source = format!(
            r#"
import alloc.array;
extern(native) function slot_audit(base:usize,pad:usize,other:usize,bytes:usize,alignment:usize,value:u64):u64;
{annotation} struct Owner {{ rows:array.Array<u64>,pad:[u64;506], }}
function make(x:u64):Owner {{let rows=array.Array<u64>.with_capacity(1);rows.push(x);return Owner(rows,[x+1;506]);}}
trusted function main():void {{
 let a=make(7);let b=make(19);
 println(size_of<Owner>());
 println(slot_audit(address_of(a),address_of(a.pad),address_of(b),size_of<Owner>(),{align},8));
 println(slot_audit(address_of(b),address_of(b.pad),address_of(a),size_of<Owner>(),{align},20));
 println(slot_audit(address_of(a),address_of(a.pad)+8,address_of(b),size_of<Owner>(),{align},8));
 println(slot_audit(address_of(a),address_of(a.pad),address_of(a),size_of<Owner>(),{align},8));
 let av=a.rows.slice();let bv=b.rows.slice();println(av[0]);println(bv[0]);
}}
"#
        );
        let path = scratch.join("main.tn");
        std::fs::write(&path, source).unwrap();
        let compiler =
            std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
        let ir = success(
            Command::new(&compiler)
                .current_dir(&*scratch)
                .args(["check", "--emit-llvm"])
                .arg(&path)
                .output()
                .unwrap(),
        );
        let symbol = ir
            .lines()
            .find(|line| {
                line.starts_with("%tn_s") && line.contains("= type") && line.contains("[506 x i64]")
            })
            .expect("owner type")
            .split_whitespace()
            .next()
            .unwrap();
        let caller = ir
            .split("\ndefine ")
            .skip(1)
            .find(|body| body.contains("call i64 @slot_audit("))
            .expect("audited caller body");
        let mut call_slots = 0;
        for line in caller
            .lines()
            .filter(|line| line.contains(&format!(" = call {symbol} @")))
        {
            let value = line.split_whitespace().next().unwrap();
            let store = format!("store {symbol} {value}, ptr ");
            let slot = caller
                .lines()
                .find_map(|line| line.trim().strip_prefix(&store))
                .expect("returned value stored in its temporary")
                .split(',')
                .next()
                .unwrap();
            assert!(
                caller.contains(&format!("{slot} = alloca {symbol}, align {align}")),
                "direct result slot alignment: {caller}"
            );
            call_slots += 1;
        }
        assert_eq!(call_slots, 2, "both factory result slots must be checked");
        for opt in ["-O0", "-O2"] {
            for no_gc in [false, true] {
                let exe = scratch.join("owner.exe");
                let mut cmd = Command::new(&compiler);
                cmd.current_dir(&*scratch)
                    .args(["build", "--backend", "llvm", opt])
                    .arg(&path)
                    .arg("--link")
                    .arg(&object)
                    .arg("-o")
                    .arg(&exe);
                if no_gc {
                    cmd.arg("--no-gc");
                }
                success(cmd.output().unwrap());
                let actual = success(Command::new(exe).output().unwrap());
                assert_eq!(
                    actual,
                    format!("{bytes}\n1\n1\n0\n0\n7\n19\n"),
                    "{opt} no_gc={no_gc} align={align}"
                );
            }
        }
    }
}
