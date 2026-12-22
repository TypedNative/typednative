//! A pattern borrow must still point at the slot that the match owner drops.
use std::path::Path;
use std::process::Command;
use test_support::scratch::Scratch;

#[test]
fn match_reborrows_mutate_the_dropped_payload() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/patterns");
    let scratch = Scratch::new("match-payload");
    for case in ["payload_reborrow_drop", "payload_reborrow_growth"] {
        std::fs::copy(fixtures.join(format!("{case}.tn")), scratch.join("main.tn")).unwrap();
        let expected = std::fs::read_to_string(fixtures.join(format!("{case}.expected"))).unwrap();
        for (backend, no_gc) in [("llvm", false), ("llvm", true), ("c", false)] {
            for opt in ["-O0", "-O2"] {
                let label = format!("{case} {backend} {opt} no_gc={no_gc}");
                let exe = scratch.join("probe.exe");
                let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
                cmd.current_dir(&*scratch)
                    .args(["build", "--backend", backend, opt, "main.tn", "-o"])
                    .arg(&exe);
                if no_gc {
                    cmd.arg("--no-gc");
                }
                let build = cmd.output().unwrap();
                assert!(
                    build.status.success(),
                    "{label}: {}",
                    String::from_utf8_lossy(&build.stderr)
                );
                let run = Command::new(&exe).output().unwrap();
                assert!(
                    run.status.success(),
                    "{label}: {}\n{}",
                    run.status,
                    String::from_utf8_lossy(&run.stderr)
                );
                assert_eq!(
                    String::from_utf8_lossy(&run.stdout).trim(),
                    expected.trim(),
                    "{label}"
                );
            }
        }
    }
}

#[test]
fn match_owner_cannot_move_during_a_payload_reborrow() {
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/patterns/payload_reborrow_move.tn");
    for no_gc in [false, true] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
        cmd.arg("check").arg(&fixture);
        if no_gc {
            cmd.arg("--no-gc");
        }
        let result = cmd.output().unwrap();
        let errors = String::from_utf8_lossy(&result.stderr);
        assert!(
            !result.status.success() && errors.contains("E1103"),
            "no_gc={no_gc}: {errors}"
        );
    }
}
