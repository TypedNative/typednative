use std::process::Command;
use test_support::scratch::Scratch;

const PROGRAM: &str = include_str!("json_cases.tn");

#[test]
fn json_round_trips_and_rejects_invalid_input_in_both_allocation_modes() {
    build_and_run("tn_json", PROGRAM);
}

fn build_and_run(tag: &str, program: &str) {
    let scratch = Scratch::new(tag);
    let source = scratch.path().join("json_program.tn");
    std::fs::write(&source, program).unwrap();
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());

    for (opt, no_gc) in [("-O0", false), ("-O0", true), ("-O2", false), ("-O2", true)] {
        let exe = scratch.path().join(if no_gc {
            "json_no_gc.exe"
        } else {
            "json_gc.exe"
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
            "{opt} no_gc={no_gc}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
    }
}

const SCANNER: &str = include_str!("json_scanner_cases.tn");

#[test]
fn dom_and_token_scanners_agree_at_unaligned_block_edges() {
    build_and_run("tn_json_scan", SCANNER);
}

const ARENA: &str = include_str!("json_arena_cases.tn");

#[test]
fn typed_values_release_arena_on_success_and_error() {
    build_and_run("tn_json_arena", ARENA);
}

#[test]
fn arena_document_traverses_owned_input_and_preserves_json_errors() {
    build_and_run("tn_json_document", include_str!("json_document_cases.tn"));
}
