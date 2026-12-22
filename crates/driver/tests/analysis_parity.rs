//! F0b characterization: the analysis API reports the same error codes as the
//! real `tn check` on a fixture set. Warnings and notes are compared separately
//! by the corpus harness; this test guards the front-end/semantic sequence.

use std::path::{Path, PathBuf};
use std::process::Command;

use analysis::{AnalysisOptions, Overlay, Project};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("workspace root")
}

fn driver_error_codes(path: &Path, flags: &[&str]) -> (Vec<String>, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--json")
        .args(flags)
        .arg(path)
        .output()
        .expect("run tn check");
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    let mut codes = Vec::new();
    for chunk in text.split("\"level\":\"error\"").skip(1) {
        if let Some(start) = chunk.find("\"code\":\"") {
            let rest = &chunk[start + "\"code\":\"".len()..];
            if let Some(end) = rest.find('"') {
                codes.push(rest[..end].to_string());
            }
        }
    }
    codes.sort();
    codes.dedup();
    (codes, text)
}

fn analysis_error_codes(path: &Path, options: AnalysisOptions) -> Vec<String> {
    let project = Project::new(path, options);
    let semantic = project.analyze(&Overlay::default()).expect("analysis");
    let mut codes: Vec<String> = semantic
        .all_diagnostics()
        .into_iter()
        .filter(|diagnostic| diagnostic.level == diag::Level::Error)
        .map(|diagnostic| diagnostic.code)
        .collect();
    codes.sort();
    codes.dedup();
    codes
}

#[test]
fn analysis_matches_tn_check_error_codes() {
    let root = workspace_root();
    let cases: &[(&str, &[&str], AnalysisOptions)] = &[
        (
            "tests/move/use_after_move.tn",
            &[],
            AnalysisOptions::default(),
        ),
        (
            "tests/typecheck/unknown_field.tn",
            &[],
            AnalysisOptions::default(),
        ),
        (
            "tests/typecheck/break_outside_loop.tn",
            &[],
            AnalysisOptions::default(),
        ),
        (
            "tests/typecheck/assign_let_read_e0305.tn",
            &[],
            AnalysisOptions::default(),
        ),
        (
            "tests/typecheck/array_length_mismatch.tn",
            &[],
            AnalysisOptions::default(),
        ),
        (
            "tests/access/call_args_write_write_same_local.tn",
            &[],
            AnalysisOptions::default(),
        ),
        (
            "tests/access/call_args_receiver_and_argument.tn",
            &[],
            AnalysisOptions::default(),
        ),
        (
            "tests/access/array_of_views_write_array.tn",
            &[],
            AnalysisOptions::default(),
        ),
        (
            "tests/move/partial_field_requires_owned.tn",
            &[],
            AnalysisOptions::default(),
        ),
        (
            "tests/storage/strict_class_handle.tn",
            &["--strict-memory"],
            AnalysisOptions {
                strict_memory: true,
                ..AnalysisOptions::default()
            },
        ),
        (
            "tests/layers/equatable_operator.tn",
            &[],
            AnalysisOptions::default(),
        ),
        (
            "tests/no_gc/global_allocator_two_e4439.tn",
            &[],
            AnalysisOptions::default(),
        ),
        (
            "tests/no_gc/global_allocator_gc_e2005.tn",
            &["--no-gc"],
            AnalysisOptions {
                no_gc: true,
                ..AnalysisOptions::default()
            },
        ),
    ];
    let mut failures = Vec::new();
    for (fixture, flags, options) in cases {
        let path = root.join(fixture);
        let (driver, raw) = driver_error_codes(&path, flags);
        let analysis = analysis_error_codes(&path, options.clone());
        if driver != analysis {
            failures.push(format!(
                "{fixture}: tn check {driver:?}, analysis {analysis:?}\n{raw}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

fn collect_tn_files(directory: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_tn_files(&path, out);
        } else if path.extension().and_then(|extension| extension.to_str()) == Some("tn") {
            out.push(path);
        }
    }
}

/// The flags that affect what the front end checks. A dump, code-generation or
/// explanation flag selects a different pipeline and is irrelevant to
/// diagnostic parity (it is covered by its own test).
fn semantic_flags(flags: &[String]) -> Vec<String> {
    flags
        .iter()
        .filter(|flag| {
            !flag.starts_with("--emit-")
                && !flag.starts_with("--explain-")
                && *flag != "--json"
                && *flag != "--trusted-report"
                && !flag.starts_with("-O")
        })
        .cloned()
        .collect()
}

/// The header lines of the human renderer: `error[E0201]: ...`,
/// `warning[W1101]: ...`, `note[N0000]: ...` and `performance note[P1900]: ...`.
/// The location prefix and the source excerpt are ignored; the message is not.
fn diagnostic_headers(stderr: &str) -> Vec<String> {
    let prefixes = ["error[", "warning[", "note[", "performance note["];
    stderr
        .lines()
        .filter_map(|line| {
            let line = line.trim_start();
            for prefix in prefixes {
                if line.starts_with(prefix) {
                    return Some(line.to_string());
                }
                if let Some(at) = line.find(&format!(": {prefix}")) {
                    return Some(line[at + 2..].to_string());
                }
            }
            None
        })
        .collect()
}

fn run_check(path: &Path, flags: &[String], force_old_pipeline: bool) -> Vec<String> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
    command.arg("check");
    if force_old_pipeline {
        command.arg("--emit-tokens");
    }
    command.args(flags).arg(path);
    let output = command.output().expect("run tn check");
    let mut headers = diagnostic_headers(&String::from_utf8_lossy(&output.stderr));
    headers.sort();
    headers
}

#[test]
fn every_corpus_fixture_reports_the_same_diagnostics_as_the_compiler() {
    let root = workspace_root();
    let mut files = Vec::new();
    collect_tn_files(&root.join("tests"), &mut files);
    files.sort();
    let cases: Vec<(PathBuf, Vec<String>)> = files
        .into_iter()
        .filter_map(|path| {
            let text = std::fs::read_to_string(&path).ok()?;
            let directives = test_support::directives::parse_directives(&text);
            if directives.mode.is_empty() {
                return None;
            }
            Some((path, semantic_flags(&directives.compile_flags)))
        })
        .collect();
    let failures: Vec<String> = test_support::par::par_map(&cases, |_, (path, flags)| {
        let analysis = run_check(path, flags, false);
        let compiler = run_check(path, flags, true);
        if analysis == compiler {
            None
        } else {
            Some(format!(
                "{}:\n  analysis/check: {analysis:#?}\n  compiler:       {compiler:#?}",
                path.display()
            ))
        }
    })
    .into_iter()
    .flatten()
    .collect();
    assert!(
        failures.is_empty(),
        "{} of {} fixtures disagree:\n\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n\n")
    );
}
