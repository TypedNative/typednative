//! The verdict of a `parallel for` fixture must not depend on how the loop is dispatched.
//! A range loop takes the pooled dispatch (its body is outlined into a closure); an
//! iteration over an array takes the serial schedule. `TN_PARALLEL_SERIAL` forces the
//! serial schedule for every loop, so each fixture is checked both ways and the verdicts
//! (accepted or rejected, and the error codes) must match. An analysis that reads the
//! dispatch choice fails here (Phase 47 §5, Phase 54 rev 10 condition 6).

use std::path::Path;
use std::process::Command;
use test_support::scratch::Scratch;

/// The accepted-or-rejected verdict and the sorted error codes of one `tn check`.
fn verdict(file: &Path, serial: bool) -> (bool, Vec<String>) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
    command.arg("check").arg(file);
    if serial {
        command.env("TN_PARALLEL_SERIAL", "1");
    } else {
        command.env_remove("TN_PARALLEL_SERIAL");
    }
    let output = command.output().expect("launch tn check");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let mut codes: Vec<String> = text
        .lines()
        .filter_map(|line| {
            let start = line.find("error[")?;
            let rest = &line[start + "error[".len()..];
            Some(rest[..rest.find(']')?].to_string())
        })
        .collect();
    codes.sort();
    codes.dedup();
    (output.status.success(), codes)
}

#[test]
fn parallel_fixtures_have_the_same_verdict_under_both_dispatches() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/parallel");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .expect("tests/parallel")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|x| x == "tn"))
        .collect();
    files.extend(
        std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| {
                p.extension().is_some_and(|x| x == "tn")
                    && p.file_stem()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("concurrent_map")
            }),
    );
    files.sort();
    let mut mismatches = Vec::new();
    for file in &files {
        let pooled = verdict(file, false);
        let serial = verdict(file, true);
        if pooled != serial {
            mismatches.push(format!(
                "{}: pooled {:?} != serial {:?}",
                file.file_name().unwrap().to_string_lossy(),
                pooled,
                serial
            ));
        }
    }
    assert!(
        mismatches.is_empty(),
        "dispatch-dependent verdicts:\n{}",
        mismatches.join("\n")
    );
}

#[test]
fn concurrent_map_inline_and_outlined_regions_check_escapes() {
    let scratch = Scratch::new("map-region");
    let file = scratch.join("main.tn");
    for serial in [false, true] {
        for form in ["in", "of"] {
            for source in [
                include_str!("concurrent_map_compound.tn"),
                include_str!("concurrent_map_effects.tn"),
                include_str!("concurrent_map_io.tn"),
            ] {
                let program = source.replace("for i in lo", &format!("for i {form} lo"));
                std::fs::write(&file, program).unwrap();
                let expected = if source.contains("// E4720") {
                    (false, vec!["E4720".to_string()])
                } else {
                    (true, vec![])
                };
                assert_eq!(verdict(&file, serial), expected, "{form} serial={serial}");
            }
        }
        // An inserted closure is stored, even though an update callback is not.
        let escape = r#"
import std.sync;
function main(): void {
    let m = sync.ConcurrentMap<i32, function(i32) -> i32>.new();
    let write lo: i64 = 0;
    let write hi: i64 = 4;
    region { m.insert(1, (v: i32) => v + 1); }
}
"#;
        std::fs::write(&file, escape).unwrap();
        assert_eq!(verdict(&file, serial), (false, vec!["E2101".to_string()]));
        let worker = escape.replace("region {", "parallel for i in lo..hi {");
        std::fs::write(&file, worker).unwrap();
        assert_eq!(
            verdict(&file, serial),
            (false, vec!["E2101".to_string(), "E4703".to_string()])
        );
    }
}

#[test]
fn forced_serial_uses_one_participant_even_with_workers_enabled() {
    let scratch = Scratch::new("map-schedule");
    std::fs::write(
        scratch.join("main.tn"),
        r#"
import std.sync;
extern(C) function tn_parallel_last_participants(): i64;
extern(C) function tn_parallel_capacity(): i64;
function main(): void {
    let map = sync.ConcurrentMap<i32, i32>.new();
    map.insert(0, 0);
    let write lo: i64 = 0;
    let write hi: i64 = 1000;
    parallel (grainsize: 1) for i in lo..hi {
        map.update(0, (write v) => { v = v + 1; });
    }
    print(tn_parallel_capacity());
    print("/");
    print(tn_parallel_last_participants());
    print("/");
    print(try map.get(0) else { return; });
}
"#,
    )
    .unwrap();
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            check_schedule(&scratch, opt, no_gc, false);
            check_schedule(&scratch, opt, no_gc, true);
        }
    }
}

fn check_schedule(dir: &Path, opt: &str, no_gc: bool, serial: bool) {
    let label = format!("{opt} no_gc={no_gc} serial={serial}");
    let exe = dir.join(format!("probe{opt}-{no_gc}-{serial}.exe"));
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
    cmd.current_dir(dir)
        .args(["build", "--backend", "llvm", opt, "main.tn", "-o"])
        .arg(&exe);
    if no_gc {
        cmd.arg("--no-gc");
    }
    if serial {
        cmd.env("TN_PARALLEL_SERIAL", "1");
    } else {
        cmd.env_remove("TN_PARALLEL_SERIAL");
    }
    let build = cmd.output().unwrap();
    assert!(
        build.status.success(),
        "{label}: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(exe)
        .env_remove("TN_PARALLEL_SERIAL")
        .env("TN_PARALLEL_WORKERS", "4")
        .env("TN_GC_THRESHOLD", "1")
        .output()
        .unwrap();
    assert!(run.status.success(), "{label}: {run:?}");
    let output = String::from_utf8(run.stdout).unwrap();
    let (capacity, observed) = output.trim().split_once('/').unwrap();
    let expected = if serial { "1" } else { capacity };
    assert_eq!(observed, format!("{expected}/1000"), "{label}");
}
