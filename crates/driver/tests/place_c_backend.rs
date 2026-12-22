//! BLK-3 slice 1 (Phase 41 rev 13, P41.3.8): the frozen C backend (ENG-5.3) does not model a
//! place, so a `let write v = <call -> write T>` (or a `place(p)` binding) is refused with the
//! internal **E9003** "not representable" - never the E9000 internal-compiler-error path -
//! while `tn check` itself stays green. This is the `unknown_unrepresentable` precedent.

use std::path::PathBuf;
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .expect("workspace root")
}

fn tn(args: &[&str]) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .args(args)
        .current_dir(repo_root())
        .output()
        .expect("launch tn");
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    (output.status.success(), text)
}

#[test]
fn the_c_backend_refuses_a_place_with_e9003_and_not_an_ice() {
    for fixture in [
        "tests/layers/write_place_store.tn",
        "tests/layers/place_local_write.tn",
    ] {
        let (checked, text) = tn(&["check", fixture]);
        assert!(checked, "`tn check` must stay green for {fixture}:\n{text}");
        let (ok, text) = tn(&["check", "--emit-c", fixture]);
        assert!(!ok, "--emit-c must refuse a place in {fixture}:\n{text}");
        assert!(text.contains("E9003"), "{fixture}: expected E9003:\n{text}");
        assert!(
            !text.contains("E9000") && !text.contains("E0701"),
            "{fixture}: must not be an ICE or the untyped fallback:\n{text}"
        );
    }
}
