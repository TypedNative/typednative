//! Execute the allocation/contents contract in both runtime variants and opt levels.
use std::path::Path;
use std::process::Command;
use test_support::scratch::Scratch;

#[test]
fn owned_fixed_array_returns_use_stack_and_preserve_values() {
    if !Command::new("clang")
        .arg("--version")
        .output()
        .is_ok_and(|p| p.status.success())
    {
        eprintln!("skipping native fixed-array check: clang unavailable");
        return;
    }
    let dir = Scratch::new("fixed-array-stack");
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/storage/fixed_array_value_return.tn");
    std::fs::copy(source, dir.join("main.tn")).unwrap();
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
            cmd.current_dir(&*dir)
                .args(["run", "--backend", "llvm", opt, "main.tn"]);
            if no_gc {
                cmd.arg("--no-gc");
            }
            let out = cmd.output().expect("execute fixed-array fixture");
            assert!(
                out.status.success(),
                "{opt} no_gc={no_gc}: {}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&out.stdout).trim(),
                "fixed-array values: no allocation; address fence preserved"
            );
        }
    }
}
