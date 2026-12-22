//! Directive-driven UI test harness.
//!
//! Scans the repository `tests/` tree for `*.tn` files, parses `//@` and `//~`
//! directives, invokes the `tn` binary, and compares the result.
//!
//! **Output contract (2026-10-07, incremental):** a `//@ run-pass` fixture with a
//! sibling `<file>.expected` sidecar is built and run on **both** backends by
//! `crates/driver/tests/codegen.rs` (`run_pass_expected_sidecars`); a fixture
//! without a sidecar stays check-only here.
//!
//! Supported directives:
//! ```text
//! //@ run-pass
//! //@ compile-fail
//! //@ runtime-fail
//! //@ compile-flags: --strict-memory --json
//! //@ expect-stdout: some line
//! //~ ERROR E0001
//! //~ WARN W0501 optional note text
//! //~ NOTE N0000
//! ```

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use test_support::directives::{
    check_expectations, parse_directives, ExpectLevel, ObservedDiagnostic,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    RunPass,
    CompileFail,
    RuntimeFail,
}

fn collect_tn_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_tn_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("tn") {
            out.push(path);
        }
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn json_observed(text: &str) -> Vec<ObservedDiagnostic> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("\"level\":\"") {
        rest = &rest[at + "\"level\":\"".len()..];
        let Some(end) = rest.find('"') else { break };
        let level = match &rest[..end] {
            "error" => ExpectLevel::Error,
            "warning" => ExpectLevel::Warn,
            _ => ExpectLevel::Note,
        };
        let Some(code_at) = rest.find("\"code\":\"") else {
            break;
        };
        let code_rest = &rest[code_at + "\"code\":\"".len()..];
        let Some(code_end) = code_rest.find('"') else {
            break;
        };
        let code = code_rest[..code_end].to_string();
        let message = rest
            .find("\"message\":\"")
            .and_then(|m| {
                let m = &rest[m + "\"message\":\"".len()..];
                let end = m.find("\",\"")?;
                Some(m[..end].to_string())
            })
            .unwrap_or_default();
        out.push(ObservedDiagnostic {
            level,
            code,
            line: None,
            message,
        });
        rest = code_rest;
    }
    out
}

/// Normalizes the rendered stderr into the diagnostics the `//~` expectations
/// match: level, code, line (when the location is real) and message.
fn observed_diagnostics(stderr: &str, path: &Path) -> Vec<ObservedDiagnostic> {
    let trimmed = stderr.trim_start();
    if trimmed.starts_with('[') || trimmed.starts_with('{') {
        // `--json`: level/code/message, line unverified (the shape differs).
        return json_observed(trimmed);
    }
    let fixture = path.file_name().and_then(|n| n.to_str());
    let mut out = Vec::new();
    for raw in stderr.lines() {
        let line = raw.trim_start();
        let (tag, level) = if let Some(at) = line.find("performance note[") {
            (&line[at..], ExpectLevel::Note)
        } else if let Some(at) = line.find("error[") {
            (&line[at..], ExpectLevel::Error)
        } else if let Some(at) = line.find("warning[") {
            (&line[at..], ExpectLevel::Warn)
        } else if let Some(at) = line.find("note[") {
            (&line[at..], ExpectLevel::Note)
        } else {
            continue;
        };
        let at = line.len() - tag.len();
        // The location ends with `: ` before the level tag; trim the space
        // first, then the separator colon (A00-01).
        let prefix = line[..at].trim_end();
        let prefix = prefix.trim_end_matches(':');
        let (location, line_no) = {
            let mut parts = prefix.rsplitn(3, ':');
            let _col = parts.next();
            let line = parts.next().and_then(|s| s.trim().parse::<usize>().ok());
            let file = parts.next().unwrap_or("");
            (file, line)
        };
        // A diagnostic anchored in another file (e.g. a stdlib declaration)
        // has no line in this fixture; only level/code/text apply.
        let line_no = if fixture.is_some_and(|name| location.ends_with(name)) {
            line_no
        } else {
            None
        };
        let Some(close) = tag.find(']') else {
            continue;
        };
        let code = tag[tag.find('[').map_or(0, |i| i + 1)..close].to_string();
        let message = tag[close + 1..].trim_start_matches(':').trim().to_string();
        out.push(ObservedDiagnostic {
            level,
            code,
            line: line_no,
            message,
        });
    }
    out
}

fn run_one(path: &Path) -> Result<(), String> {
    let source = fs::read_to_string(path).map_err(|e| format!("read error: {e}"))?;
    let directives = parse_directives(&source);
    // CR-test-support-01..04: a malformed directive fails every kind.
    if let Some((line, message)) = directives.malformed.first() {
        return Err(format!(
            "malformed test directive on line {line}: `{message}`"
        ));
    }
    if directives.mode.is_empty() {
        return Err("missing `//@ run-pass|compile-fail|runtime-fail`".to_string());
    }
    let kind = match directives.mode.as_str() {
        "run-pass" => Kind::RunPass,
        "compile-fail" => Kind::CompileFail,
        "runtime-fail" => Kind::RuntimeFail,
        other => return Err(format!("unknown test mode `//@ {other}`")),
    };

    let bin = env!("CARGO_BIN_EXE_tn");
    let mut cmd = Command::new(bin);
    cmd.arg("check");
    for flag in &directives.compile_flags {
        cmd.arg(flag);
    }
    cmd.arg(path);

    let output = cmd
        .output()
        .map_err(|e| format!("failed to launch `tn`: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let success = output.status.success();

    match kind {
        Kind::RunPass => {
            if !success {
                return Err(format!(
                    "expected success, got {:?}\nstdout:\n{stdout}\nstderr:\n{stderr}",
                    output.status.code()
                ));
            }
            if let Some(expected) = &directives.expect_stdout {
                if !stdout.contains(expected) {
                    return Err(format!("stdout missing `{expected}`\nstdout:\n{stdout}"));
                }
            }
            // A `//~ WARN CODE` on a run-pass fixture: the warning must be emitted
            // (the program still compiles); level and code are matched, not a
            // substring of the whole output (A00-01).
            if let Some((line, text)) = directives.malformed.first() {
                return Err(format!("malformed `//~` on line {line}: `{text}`"));
            }
            check_expectations(
                &directives.expectations,
                &observed_diagnostics(&stderr, path),
            )
            .map_err(|e| format!("{e}\nstdout:\n{stdout}\nstderr:\n{stderr}"))?;
        }
        Kind::CompileFail => {
            if success {
                return Err("expected failure, but compilation succeeded".to_string());
            }
            if let Some((line, text)) = directives.malformed.first() {
                return Err(format!("malformed `//~` on line {line}: `{text}`"));
            }
            check_expectations(
                &directives.expectations,
                &observed_diagnostics(&stderr, path),
            )
            .map_err(|e| format!("{e}\nstdout:\n{stdout}\nstderr:\n{stderr}"))?;
        }
        Kind::RuntimeFail => {
            // The compile half: the program must build. The execution half (a
            // non-zero exit when run) is asserted by `codegen.rs`'s
            // `runtime_fail_fixtures_exit_nonzero` on both backends, since this
            // harness only invokes `tn check`.
            if !success {
                return Err(format!(
                    "expected compile success for runtime-fail test\nstdout:\n{stdout}"
                ));
            }
        }
    }
    Ok(())
}

#[test]
fn ui() {
    let tests_dir = repo_root().join("tests");
    let mut files = Vec::new();
    collect_tn_files(&tests_dir, &mut files);
    files.sort();
    assert!(
        !files.is_empty(),
        "no `.tn` tests found under {}",
        tests_dir.display()
    );

    // One `tn check` per fixture, on the shared worker pool; the failures keep the
    // fixture order.
    let root = repo_root();
    let failures: Vec<String> = test_support::par::par_map(&files, |_, file| {
        let relative = file.strip_prefix(&root).unwrap_or(file);
        run_one(file)
            .err()
            .map(|err| format!("{}\n  {err}", relative.display()))
    })
    .into_iter()
    .flatten()
    .collect();
    assert!(
        failures.is_empty(),
        "{} UI test(s) failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

#[cfg(test)]
mod directive_tests {
    use test_support::directives::parse_directives;

    #[test]
    fn parses_observed_diagnostics_with_lines() {
        let stderr = "C:\\x\\a.tn:8:15: error[E1101]: conflicting accesses\n  <unknown>: note[N0000]: indirect call\nC:\\x\\a.tn:7:15: error[E1101]: owner used\n";
        let observed = super::observed_diagnostics(stderr, std::path::Path::new("a.tn"));
        assert_eq!(observed.len(), 3, "{observed:?}");
        assert_eq!(observed[0].line, Some(8));
        assert_eq!(observed[0].level, super::ExpectLevel::Error);
        assert_eq!(observed[1].level, super::ExpectLevel::Note);
        assert_eq!(observed[1].line, None);
        assert_eq!(observed[2].line, Some(7));
        assert_eq!(observed[2].code, "E1101");
    }

    #[test]
    fn parses_run_pass_and_stdout() {
        let d = parse_directives("//@ run-pass\n//@ expect-stdout: hi\n");
        assert_eq!(d.mode, "run-pass");
        assert_eq!(d.expect_stdout.as_deref(), Some("hi"));
    }

    #[test]
    fn parses_compile_fail_codes() {
        let d = parse_directives("//@ compile-fail\n//~ ERROR E0001\n//~ WARN W1\n");
        assert_eq!(d.mode, "compile-fail");
        assert_eq!(
            d.expected_codes,
            vec!["E0001".to_string(), "W1".to_string()]
        );
    }

    #[test]
    fn parses_compile_flags() {
        let d = parse_directives("//@ compile-fail\n//@ compile-flags: --strict-memory --json\n");
        assert_eq!(
            d.compile_flags,
            vec!["--strict-memory".to_string(), "--json".to_string()]
        );
    }

    #[test]
    fn ignores_unknown_directive() {
        let d = parse_directives("//@ run-pass\n//@ whatever\n");
        assert_eq!(d.mode, "run-pass");
    }

    #[test]
    fn missing_kind_leaves_mode_empty() {
        let d = parse_directives("//~ ERROR E0001\n");
        assert!(d.mode.is_empty());
    }
}
