//! Check the complete examples that introduce the common stdlib workflows.
use std::process::Command;
use test_support::scratch::Scratch;

#[test]
fn public_api_examples_compile_without_shadowing() {
    let scratch = Scratch::new("public-api-examples");
    let manual = include_str!("../../../manual/09-stdlib.md").replace("\r\n", "\n");
    let compiler =
        std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    for heading in [
        "## 9.5 `std` (the hosted layer)",
        "### Bounded channels",
        "#### HTTP client quick start",
        "#### Automatic pooling and HTTPS",
        "#### Typed CSV input",
    ] {
        let section = manual.split_once(heading).unwrap().1;
        let example = section
            .split_once("```tn\n")
            .unwrap()
            .1
            .split_once("```")
            .unwrap()
            .0;
        let mut program = example.to_owned();
        if !program.contains("function main(") {
            program.push_str("\nfunction main(): void {}\n");
        }
        let path = scratch.join("example.tn");
        std::fs::write(&path, program).unwrap();
        let output = Command::new(&compiler)
            .current_dir(&*scratch)
            .arg("check")
            .arg(&path)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success() && !stderr.contains("W4302"),
            "{heading}: {stderr}"
        );
    }
}
