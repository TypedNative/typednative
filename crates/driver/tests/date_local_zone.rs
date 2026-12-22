//! Phase 58 section 2.7 item 1: `local_zone()` is `TZ` when it names a known zone, else the system
//! setting, else UTC. The program prints the zone's canonical name and whether that name resolves.
use std::path::{Path, PathBuf};
use std::process::Command;
use test_support::scratch::Scratch;

const PROGRAM: &str = r#"import std.date as dt;

function main(): void {
    let name = dt.zone_name(dt.local_zone());
    println(name);
    let again = dt.zone(name);
    match (again) {
        Ok(_) => { println("valid"); },
        Err(_) => { println("invalid"); },
    }
}
"#;

const TABLES: &str = include_str!("../../runtime-c/src/tzdata_generated.c");

fn tn_path() -> PathBuf {
    match std::env::var_os("TN_TEST_TN") {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(env!("CARGO_BIN_EXE_tn")),
    }
}

fn build(dir: &Path) -> PathBuf {
    let source = dir.join("local.tn");
    std::fs::write(&source, PROGRAM).unwrap();
    let exe = dir.join("local.exe");
    let out = Command::new(tn_path())
        .current_dir(dir)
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
    exe
}

/// Runs the program with `TZ` set to `tz` (or removed) and returns (name, validity).
fn run(exe: &Path, tz: Option<&str>) -> (String, String) {
    let mut command = Command::new(exe);
    match tz {
        Some(value) => command.env("TZ", value),
        None => command.env_remove("TZ"),
    };
    let out = command.output().unwrap();
    assert!(out.status.success(), "program failed");
    let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    let mut lines = text.lines();
    (
        lines.next().unwrap_or_default().to_string(),
        lines.next().unwrap_or_default().to_string(),
    )
}

/// The string literals of the C array `name[]` in the generated tables, in order.
fn string_array(name: &str) -> Vec<String> {
    let start = TABLES
        .find(&format!("{name}[] = {{"))
        .expect("array present");
    let body = &TABLES[start..];
    let body = &body[..body.find("};").unwrap()];
    body.split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

/// The integers of the C array `name[]` in the generated tables, in order.
fn int_array(name: &str) -> Vec<usize> {
    let start = TABLES
        .find(&format!("{name}[] = {{"))
        .expect("array present");
    let body = &TABLES[start + name.len() + 6..];
    let body = &body[..body.find("};").unwrap()];
    body.split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().unwrap())
        .collect()
}

#[test]
fn local_zone_follows_tz_then_the_system() {
    let s = Scratch::new("date_local_zone");
    let exe = build(s.path());

    assert_eq!(
        run(&exe, Some("Asia/Tokyo")),
        ("Asia/Tokyo".to_string(), "valid".to_string())
    );
    assert_eq!(
        run(&exe, Some(":Europe/Paris")),
        ("Europe/Paris".to_string(), "valid".to_string())
    );
    let (fallback, valid) = run(&exe, Some("Not/AZone"));
    assert_eq!(valid, "valid", "fallback {fallback} is not a zone name");

    let (system, valid) = run(&exe, None);
    assert_eq!(valid, "valid", "system zone {system} is not a zone name");
    if cfg!(windows) {
        let names = string_array("tn_tzdata_zone_names");
        let targets: Vec<&str> = int_array("tn_tzdata_windows_zones")
            .into_iter()
            .map(|i| names[i].as_str())
            .collect();
        assert!(
            targets.contains(&system.as_str()) || system == "Etc/UTC",
            "{system} is neither a windowsZones target nor UTC"
        );
        assert_eq!(
            fallback, system,
            "an unknown TZ falls back to the system zone"
        );
    }
}
