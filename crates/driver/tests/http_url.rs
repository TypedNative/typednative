mod network_profiles;

use std::process::Command;
use test_support::scratch::Scratch;

#[test]
fn parses_and_normalizes_http_origins() {
    let scratch = Scratch::new("http_url");
    let source = scratch.path().join("main.tn");
    std::fs::write(&source, include_str!("http_url_cases.tn")).unwrap();
    let compiler =
        std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    for opt in [
        network_profiles::flags(false, "-O0"),
        network_profiles::flags(true, "-O2"),
    ] {
        let exe = scratch.path().join(if !opt.contains(&"--no-gc") {
            "url.exe"
        } else {
            "url-nogc.exe"
        });
        let built = Command::new(&compiler)
            .arg("build")
            .args(opt)
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        let run = Command::new(exe).output().unwrap();
        assert!(
            run.status.success(),
            "{:?}: {}",
            run.status.code(),
            String::from_utf8_lossy(&run.stderr)
        );
    }
}
