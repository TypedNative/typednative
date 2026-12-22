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
            #[cfg(windows)]
            {
                let marker = b"BCryptGenRandom";
                let binary = std::fs::read(&exe).unwrap();
                let linked = binary.windows(marker.len()).any(|bytes| bytes == marker);
                assert_eq!(
                    linked,
                    name == "tn_rand_system",
                    "{label}: OS provider linkage"
                );
            }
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
fn seeded_stream() {
    matrix("tn_rand_seeded", include_str!("rand_seeded.tn"));
}

#[test]
fn operating_system() {
    matrix("tn_rand_system", include_str!("rand_system.tn"));
}

#[test]
fn partial_failure_discards_the_prefix() {
    // Substitute only the provider in an isolated copy. The production
    // runtime has no environment switch or fallback for entropy failures.
    let source = include_str!("../../resolve/src/std_rand.tn");
    let declaration = r#"@effect_ceiling("may_suspend,opaque_io")
extern(native) function tn_rand_fill(output: Ptr<u8>, len: usize): i32;"#;
    let source = source.replace("\r\n", "\n");
    assert_eq!(source.matches(declaration).count(), 1);
    let mut program = source
        .replace(declaration, "")
        .replace("tn_rand_fill(", "fake_fill(");
    program.push_str(include_str!("rand_failure.tn"));
    matrix("tn_rand_failure", &program);
}
