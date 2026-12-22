//! Phase-00 §7 (A00-03): an internal compiler panic is reported as the
//! structured ICE `E9000` diagnostic with a report note, and the driver exits
//! 101 instead of printing the raw Rust panic message.

use std::process::Command;

#[test]
fn an_internal_panic_reports_e9000_and_exits_101() {
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("ignored.tn")
        .env("TN_ICE_TEST", "1")
        .output()
        .expect("launch tn");
    let code = output.status.code();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(code, Some(101), "stderr:\n{stderr}");
    assert!(
        stderr.contains("error[E9000]: internal compiler error: forced internal compiler error"),
        "{stderr}"
    );
    assert!(stderr.contains("please report it"), "{stderr}");
    assert!(
        stderr.contains("(at "),
        "the ICE detail must carry a location: {stderr}"
    );
    assert!(
        !stderr.contains("thread 'tn' panicked"),
        "the raw Rust panic must be suppressed: {stderr}"
    );
}
