use std::process::Command;
use test_support::scratch::Scratch;

#[test]
fn csv_scalar_and_native_match_at_vector_boundaries() {
    if !Command::new("clang")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let scratch = Scratch::new("csv_scan");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for scalar in [false, true] {
        let exe = scratch.path().join(format!("scan-{scalar}.exe"));
        let mut clang = Command::new("clang");
        if scalar {
            clang.arg("-DTN_CSV_SCALAR");
        }
        let build = clang
            .args(["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror", "-I"])
            .arg(root.join("src"))
            .arg(root.join("tests/csv_boundaries.c"))
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        assert!(
            Command::new(&exe).status().unwrap().success(),
            "scalar={scalar}"
        );
    }
}
