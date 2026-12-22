//! Run the versioned sparse-set ECS fixture's correctness and release checks.
use std::path::Path;
use std::process::Command;
use test_support::scratch::Scratch;

#[test]
fn ecs_capacity_and_transform_checks() {
    if !Command::new("clang")
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success())
    {
        eprintln!("skipping native ECS checks: clang is unavailable");
        return;
    }
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/benchmarks/ecs_memory/ecs-tn");
    let dir = Scratch::new("ecs-capacity");
    std::fs::create_dir(dir.join("src")).expect("fixture sources");
    for name in [
        "package.tn.json",
        "src/ecs.tn",
        "src/checks.tn",
        "src/release_checks.tn",
    ] {
        std::fs::copy(source.join(name), dir.join(name)).expect("copy ECS fixture");
    }
    for input in ["src/checks.tn", "src/release_checks.tn"] {
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .current_dir(&*dir)
            .args(["fmt", "--write", input])
            .output()
            .expect("format native fixture without deleting its tests");
        assert!(out.status.success());
    }
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
            cmd.current_dir(&*dir).args(["test", "src/checks.tn", opt]);
            if no_gc {
                cmd.arg("--no-gc");
            }
            let out = cmd.output().expect("run native ECS checks");
            assert!(
                out.status.success(),
                "{opt} no_gc={no_gc}: {}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            assert!(String::from_utf8_lossy(&out.stdout).contains("7 passed, 0 failed"));
        }
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .current_dir(&*dir)
            .args(["test", "src/release_checks.tn", opt, "--no-gc"])
            .output()
            .expect("run no-GC ECS release check");
        assert!(
            out.status.success(),
            "{opt}: {}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(String::from_utf8_lossy(&out.stdout).contains("1 passed, 0 failed"));
    }
}
