//! Phase 28 §9.5 (A28-07): the whole corpus runs with `--partial-moves` on as well as off.
//!
//! The flag only *enables* gated source forms (E0010-E0012 off), so turning it on must not
//! change any program that does not use them. The fixtures that expect the gate's own
//! diagnostics are the only ones allowed to differ; every other fixture must give the same
//! verdict as in the default run.

use std::path::Path;
use std::process::Command;

fn run_corpus(flag: Option<&str>) -> (String, String) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
    command
        .arg("test")
        .arg(root.join("tests"))
        .current_dir(&root);
    if let Some(flag) = flag {
        command.env("TN_TEST_EXTRA_FLAGS", flag);
    }
    let out = command.output().expect("launch tn");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn failed_files(stderr: &str) -> Vec<String> {
    stderr
        .lines()
        .filter_map(|l| l.strip_prefix("FAILED: "))
        .map(|l| l.trim().replace('\\', "/"))
        .collect()
}

#[test]
fn the_corpus_gives_the_same_verdicts_with_partial_moves_on_except_the_gate_fixtures() {
    // The two runs are independent processes, so they go side by side.
    let ((_, off_err), (_, on_err)) = std::thread::scope(|scope| {
        let off = scope.spawn(|| run_corpus(None));
        let on = scope.spawn(|| run_corpus(Some("--partial-moves")));
        (
            off.join().expect("default run"),
            on.join().expect("partial-moves run"),
        )
    });
    let off = failed_files(&off_err);
    assert!(off.is_empty(), "the default run must be clean:\n{off_err}");

    let on = failed_files(&on_err);
    // A fixture may differ only when it pins the gate itself (E0010-E0012).
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let pins_the_gate = |file: &str| {
        let text = std::fs::read_to_string(root.join(file)).unwrap_or_default();
        text.lines().any(|l| {
            l.contains("//~ ERROR")
                && (l.contains("E0010") || l.contains("E0011") || l.contains("E0012"))
        })
    };
    let unexpected: Vec<&String> = on.iter().filter(|f| !pins_the_gate(f)).collect();
    assert!(
        !on.is_empty(),
        "the gate fixtures must differ with the flag on"
    );
    assert!(
        unexpected.is_empty(),
        "fixtures that changed verdict with --partial-moves on and do not pin the gate:\n{unexpected:#?}\n\nfull stderr:\n{on_err}"
    );
}
