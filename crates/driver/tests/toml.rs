use std::process::Command;
use test_support::scratch::Scratch;

const PROGRAM: &str = include_str!("toml_cases.tn");

#[test]
fn round_trips_toml_and_reports_errors_in_both_allocation_modes() {
    let scratch = Scratch::new("tn_toml");
    let source = scratch.path().join("toml_cases.tn");
    std::fs::write(&source, PROGRAM).unwrap();
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    for (opt, no_gc) in [("-O0", false), ("-O0", true), ("-O2", false), ("-O2", true)] {
        let exe = scratch.path().join(if no_gc {
            "toml_no_gc.exe"
        } else {
            "toml_gc.exe"
        });
        let mut build = Command::new(&tn);
        build.arg("build").arg(opt).arg(&source).arg("-o").arg(&exe);
        if no_gc {
            build.arg("--no-gc");
        }
        let built = build.output().unwrap();
        assert!(
            built.status.success(),
            "{opt} no_gc={no_gc}: {}",
            String::from_utf8_lossy(&built.stderr)
        );
        let run = Command::new(exe).output().unwrap();
        assert_eq!(
            run.status.code(),
            Some(0),
            "{opt} no_gc={no_gc}: {} {}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
    }
}
