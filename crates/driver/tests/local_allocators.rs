use std::path::Path;
use std::process::Command;
use test_support::scratch::Scratch;

#[test]
fn local_allocators_run_in_all_native_modes() {
    let scratch = Scratch::new("driver-local-allocators");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::copy(
        root.join("tests/no_gc/local_allocators.tn"),
        scratch.join("main.tn"),
    )
    .unwrap();
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
            cmd.current_dir(&*scratch)
                .args(["run", "--backend", "llvm", opt, "main.tn"]);
            if no_gc {
                cmd.arg("--no-gc");
            }
            let output = cmd.output().unwrap();
            assert!(
                output.status.success(),
                "{opt} no_gc={no_gc}: {}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), ".................local allocators: contents, live reset guard, OOM and release passed");
        }
    }
}

#[test]
fn write_interface_argument_borrows_noncopy_implementer() {
    let scratch = Scratch::new("write-interface-owner");
    let path = scratch.join("main.tn");
    std::fs::write(
        &path,
        r###"
import core.ops;
interface Counter { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function increment(write self): void; }
struct C { value: i32, }
C implements Counter, ops.Drop {
    function increment(write self): void { self.value = self.value + 1; }
    function drop(read self): void { println(self.value); }
}
struct W { c: C, }
function increment(write c: Counter): void { c.increment(); }
function main(): void {
    let c = C(40);
    increment(write c);
    increment(write c);
    println(c.value);
    {
        let w = W(C(10));
        increment(write w.c);
        increment(write w.c);
        println(w.c.value);
    }
}
"###,
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(&*scratch)
        .args(["run", "--backend", "llvm", "-O0", "--no-gc", "main.tn"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n"),
        "42\n12\n12\n42\n"
    );
}
