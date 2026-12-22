//! Phase 58 section 2.7: `std.date.now()` reads the real-time clock.
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use test_support::scratch::Scratch;

const PROGRAM: &str = r#"import std.date as dt;

function main(): void {
    let t = dt.now();
    println(dt.unix_millis(t));
    println(dt.nanosecond(t) < 1000000000);
}
"#;

fn tn_path() -> PathBuf {
    match std::env::var_os("TN_TEST_TN") {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(env!("CARGO_BIN_EXE_tn")),
    }
}

#[test]
fn now_reads_the_wall_clock() {
    let s = Scratch::new("date_now");
    let source = s.path().join("now.tn");
    std::fs::write(&source, PROGRAM).unwrap();
    let exe = s.path().join("now.exe");
    let out = Command::new(tn_path())
        .current_dir(s.path())
        .args(["build", "-o"])
        .arg(&exe)
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let before = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let run = Command::new(&exe).output().unwrap();
    let after = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let text = String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    let millis: i64 = lines[0].parse().unwrap();
    assert!(
        millis >= before - 5000 && millis <= after + 5000,
        "{millis} not in [{before}, {after}]"
    );
    assert_eq!(lines[1], "true");
}
