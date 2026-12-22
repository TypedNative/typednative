use std::process::Command;
use test_support::scratch::Scratch;

fn matrix(name: &str, program: &str) {
    let scratch = Scratch::new(name);
    let source = scratch.path().join("main.tn");
    std::fs::write(&source, program).unwrap();
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            let label = format!("{name} {opt} no_gc={no_gc}");
            let exe = scratch.path().join("test.exe");
            let mut build = Command::new(&tn);
            build
                .args(["build", "--backend", "llvm", opt])
                .arg(&source)
                .arg("-o")
                .arg(&exe);
            if no_gc {
                build.arg("--no-gc");
            }
            let built = build.output().unwrap();
            assert!(
                built.status.success(),
                "{label}: {}",
                String::from_utf8_lossy(&built.stderr)
            );
            let run = Command::new(&exe)
                .env("TN_GC_THRESHOLD", "1")
                .output()
                .unwrap();
            assert_eq!(
                run.status.code(),
                Some(0),
                "{label}: {} {}",
                String::from_utf8_lossy(&run.stdout),
                String::from_utf8_lossy(&run.stderr)
            );
            if no_gc
                && matches!(
                    name,
                    "tn_yaml" | "tn_csv_incremental" | "tn_csv_options" | "tn_csv_typed"
                )
            {
                assert_eq!(
                    String::from_utf8_lossy(&run.stdout).trim(),
                    "balanced",
                    "{label}"
                );
            }
            eprintln!("{label} passed");
        }
    }
}

#[test]
fn yaml_round_trips_and_errors() {
    matrix("tn_yaml", include_str!("yaml_cases.tn"));
}

#[test]
fn yaml_writer_links_without_reader() {
    matrix("tn_yaml_writer", include_str!("yaml_writer.tn"));
}

#[test]
fn csv_round_trips_and_errors() {
    matrix("tn_csv", include_str!("csv_cases.tn"));
}

#[test]
fn csv_arbitrary_byte_boundaries() {
    matrix("tn_csv_incremental", include_str!("csv_incremental.tn"));
}

#[test]
fn csv_delimiters_headers_and_widths() {
    matrix("tn_csv_options", include_str!("csv_options.tn"));
}

#[test]
fn csv_named_rows_decode_incrementally() {
    matrix("tn_csv_typed", include_str!("csv_typed.tn"));
}
