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
            let exe = scratch.path().join(format!("case{opt}-{no_gc}.exe"));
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
                .expect(&label);
            assert_eq!(
                run.status.code(),
                Some(0),
                "{label}: {}",
                String::from_utf8_lossy(&run.stderr)
            );
            eprintln!("{label} passed");
        }
    }
}

#[test]
fn similarity() {
    matrix("tn_text_similarity", include_str!("text_similarity.tn"));
}

#[test]
fn literal() {
    matrix("tn_text_literal", include_str!("text_literal.tn"));
}

#[test]
fn shape() {
    matrix("tn_text_shape", include_str!("text_shape.tn"));
}

#[test]
fn casing() {
    matrix("tn_text_casing", include_str!("text_casing.tn"));
}

#[test]
fn words() {
    matrix("tn_text_words", include_str!("text_words.tn"));
}
