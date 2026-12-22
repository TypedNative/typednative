//! Wire grammar and framing checks against the production HTTP fragment.
use std::process::Command;
use test_support::scratch::Scratch;

#[test]
fn http_framing_is_independent_of_input_splits() {
    if !Command::new("clang")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        eprintln!("clang unavailable; skipping native HTTP framing test");
        return;
    }
    let scratch = Scratch::new("http_framing");
    let source = scratch.path().join("http_framing.c");
    let binary = scratch.path().join("http_framing.exe");
    std::fs::write(
        &source,
        format!(
            "{}\n{}",
            runtime_c::HTTP_RUNTIME,
            include_str!("http_framing.c")
        ),
    )
    .unwrap();

    for (optimization, scalar) in [("-O0", false), ("-O2", false), ("-O2", true)] {
        let mut clang = Command::new("clang");
        clang.args(["-std=c11", "-Wall", "-Wextra", "-Werror", optimization]);
        if scalar {
            clang.arg("-DTN_HTTP_SCALAR");
        }
        clang.arg(&source).arg("-o").arg(&binary);
        if cfg!(windows) {
            clang.arg("-lbcrypt");
        }
        let build = clang.output().unwrap();
        assert!(
            build.status.success(),
            "{optimization}, scalar={scalar}: {}",
            String::from_utf8_lossy(&build.stderr)
        );

        let run = Command::new(&binary).output().unwrap();
        assert!(
            run.status.success(),
            "{optimization}, scalar={scalar}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
    }
}
