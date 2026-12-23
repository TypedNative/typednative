use std::process::Command;
use test_support::scratch::Scratch;

#[test]
fn missing_clang_is_not_an_ownership_error() {
    let dir = Scratch::new("doctor_missing");
    let invoke = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_tn"))
            .current_dir(dir.path())
            .env("PATH", dir.path())
            .env("TN_RUNTIME_CACHE_DIR", dir.path().join("runtime"))
            .args(args)
            .output()
            .unwrap()
    };
    let output = invoke(&["doctor", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    let json = String::from_utf8(output.stdout).unwrap();
    assert!(
        json.contains(r#""ok":false"#) && json.contains(r#""clang":null"#),
        "{json}"
    );
    assert_eq!(invoke(&["doctor", "--typo"]).status.code(), Some(2));
    assert!(invoke(&["doctor", "--help"]).status.success());
    std::fs::write(dir.path().join("hello.tn"), "function main(): void {}").unwrap();
    let failed = invoke(&["build", "hello.tn"]);
    let err = String::from_utf8(failed.stderr).unwrap();
    assert!(
        !failed.status.success()
            && err.contains("E0702")
            && err.contains("tn doctor")
            && !err.contains("E0803"),
        "{err}"
    );
    for (code, text) in [("E0803", "possible move"), ("E0702", "tn doctor")] {
        let explanation = invoke(&["explain", code]);
        assert!(String::from_utf8(explanation.stdout)
            .unwrap()
            .contains(text));
    }
}

#[test]
fn native_toolchain_can_link() {
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .args(["doctor", "--json"])
        .output()
        .unwrap();
    let json = String::from_utf8(out.stdout).unwrap();
    assert!(
        out.status.success() && json.contains(r#""ok":true"#),
        "{json}"
    );
}
