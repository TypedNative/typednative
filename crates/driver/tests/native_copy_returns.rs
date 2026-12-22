//! P15.5.1h: native Copy placement, actual allocation counts and independent values.
use std::path::Path;
use std::process::Command;
use test_support::scratch::Scratch;

#[test]
fn native_copy_returns_preserve_values_without_allocations() {
    if !Command::new("clang")
        .arg("--version")
        .output()
        .is_ok_and(|p| p.status.success())
    {
        eprintln!("skipping native Copy return check: clang unavailable");
        return;
    }
    let dir = Scratch::new("native-copy-returns");
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/storage/native_copy_value_return.tn");
    std::fs::copy(source, dir.join("main.tn")).unwrap();
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
            cmd.current_dir(&*dir)
                .args(["run", "--backend", "llvm", opt, "main.tn"]);
            if no_gc {
                cmd.arg("--no-gc");
            }
            let out = cmd.output().expect("execute native Copy fixture");
            assert!(
                out.status.success(),
                "{opt} no_gc={no_gc}: {}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&out.stdout).trim(),
                "native Copy values: no allocation; exposure and owner fences preserved"
            );
        }
    }
}
