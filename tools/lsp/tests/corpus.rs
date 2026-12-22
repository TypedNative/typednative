//! Corpus parity: every `tests/**/*.tn` fixture is analyzed through the same
//! `Session` the language server uses, and its per-file diagnostics are
//! compared with the compiler's own diagnostic tree from `Project::analyze`.
//!
//! The editor must report the same errors, warnings and notes the compiler
//! does, at the same place and with the same text. The source of truth here is
//! the analysis API (`crates/analysis`), the exact surface the language server
//! consumes; `crates/driver/tests/analysis_parity.rs` independently checks that
//! surface against the old compiler pipeline for the whole corpus. Together
//! they pin `LSP == analysis == compiler`.
//!
//! The sweep runs in-process (no server, no client), one fixture per worker, on
//! the driver's 256 MiB stack: `tests/drop/deep_owned_chain.tn` overflows a
//! default thread.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use analysis::{
    normalize_path, AnalysisOptions, Diagnostic as CompilerDiagnostic, Frontend, Overlay, Project,
};
use test_support::directives::parse_directives;
use test_support::par::par_map;
use typednative_lsp::position::position_of;
use typednative_lsp::protocol::{Diagnostic, Severity};
use typednative_lsp::session::Session;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("workspace root")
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

/// The analysis options the fixture asks the compiler for. The editor has no
/// per-file directive, but a corpus check must validate the fixture under the
/// same switches the test suite uses; flags that only affect code generation or
/// dumps are ignored.
fn options(flags: &[String]) -> AnalysisOptions {
    let mut options = AnalysisOptions::default();
    let mut index = 0;
    while index < flags.len() {
        let flag = flags[index].as_str();
        let mut value = |name: &str| -> Option<String> {
            let prefix = format!("{name}=");
            if let Some(value) = flag.strip_prefix(&prefix) {
                return Some(value.to_string());
            }
            if flag == name {
                index += 1;
                return flags.get(index).cloned();
            }
            None
        };
        if flag == "--partial-moves" {
            options.partial_moves = true;
        } else if flag == "--no-gc" {
            options.no_gc = true;
        } else if flag == "--strict-memory" {
            options.strict_memory = true;
        } else if flag == "--deny-unknown-attrs" {
            options.deny_unknown_attrs = true;
        } else if flag == "--deny-trusted" {
            options.deny_trusted = true;
        } else if flag == "--locked" {
            options.locked = true;
        } else if let Some(budget) = value("--trusted-budget") {
            options.trusted_budget = budget.parse().ok();
        } else if let Some(triple) = value("--target-triple") {
            options.target_triple = Some(triple);
        } else if let Some(cpu) = value("--target-cpu") {
            options.target_cpu = Some(cpu);
        } else if let Some(feature) = value("--target-feature") {
            options.target_features.push((feature, true));
        }
        index += 1;
    }
    options
}

/// One diagnostic as both sides describe it: level, code, message and the
/// primary anchor. `perf-note` is the compiler's `PerfNote` and the LSP's Hint.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Entry {
    level: String,
    code: String,
    message: String,
    path: String,
    line: u32,
    character: u32,
}

fn path_text(path: &Path) -> String {
    normalize_path(path).to_string_lossy().into_owned()
}

fn fallback_anchor(input: &Path) -> (String, u32, u32) {
    (path_text(input), 1, 1)
}

fn compiler_anchor(
    frontend: &Frontend,
    input: &Path,
    diagnostic: &CompilerDiagnostic,
) -> (String, u32, u32) {
    let Some(span) = diagnostic.anchor() else {
        return fallback_anchor(input);
    };
    let Some(file) = frontend.sources.try_file(span.src) else {
        return fallback_anchor(input);
    };
    let name = file.name();
    // The synthetic standard library has no client-side path; the LSP appends
    // such a note to the message instead of publishing it on a file.
    if name.starts_with('<') {
        return fallback_anchor(input);
    }
    let position = position_of(file, span.lo);
    (
        path_text(Path::new(name)),
        position.line + 1,
        position.character + 1,
    )
}

fn compiler_entries(
    frontend: &Frontend,
    input: &Path,
    diagnostics: &[CompilerDiagnostic],
) -> Vec<Entry> {
    fn walk(
        frontend: &Frontend,
        input: &Path,
        diagnostic: &CompilerDiagnostic,
        out: &mut Vec<Entry>,
    ) {
        let (path, line, character) = compiler_anchor(frontend, input, diagnostic);
        out.push(Entry {
            level: diagnostic.level.prefix().to_string(),
            code: diagnostic.code.clone(),
            message: diagnostic.message.clone(),
            path,
            line,
            character,
        });
        for child in &diagnostic.children {
            walk(frontend, input, child, out);
        }
    }
    let mut out = Vec::new();
    for diagnostic in diagnostics {
        walk(frontend, input, diagnostic, &mut out);
    }
    out
}

fn lsp_level(level: Severity) -> &'static str {
    match level {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Information => "note",
        Severity::Hint => "perf-note",
    }
}

/// Parses a note message the server writes: `note[N0000]: text`,
/// `performance note[P1900]: text`, and the error/warning forms for symmetry.
fn note_message(message: &str) -> Option<(&'static str, String, String)> {
    for (prefix, level) in [
        ("performance note[", "perf-note"),
        ("error[", "error"),
        ("warning[", "warning"),
        ("note[", "note"),
    ] {
        let Some(rest) = message.strip_prefix(prefix) else {
            continue;
        };
        let Some((code, text)) = rest.split_once("]: ") else {
            continue;
        };
        if code.len() != 5 || !code.starts_with(['E', 'W', 'N', 'P']) {
            continue;
        }
        return Some((level, code.to_string(), text.to_string()));
    }
    None
}

/// Splits the spanless notes the server appends to the main message from the
/// main text (Section 5.5). A continuation line of a multi-line note stays with
/// the note that introduced it.
fn split_appended_notes(message: &str, input: &Path, out: &mut Vec<Entry>) -> String {
    let mut kept = String::new();
    let mut current: Option<Entry> = None;
    let flush = |current: &mut Option<Entry>, out: &mut Vec<Entry>| {
        if let Some(entry) = current.take() {
            out.push(entry);
        }
    };
    for line in message.lines() {
        if let Some((level, code, text)) = note_message(line) {
            flush(&mut current, out);
            let (path, line, character) = fallback_anchor(input);
            current = Some(Entry {
                level: level.to_string(),
                code,
                message: text,
                path,
                line,
                character,
            });
        } else if let Some(entry) = current.as_mut() {
            entry.message.push('\n');
            entry.message.push_str(line);
        } else {
            if !kept.is_empty() {
                kept.push('\n');
            }
            kept.push_str(line);
        }
    }
    flush(&mut current, out);
    kept
}

fn lsp_entries(input: &Path, diagnostics: &BTreeMap<PathBuf, Vec<Diagnostic>>) -> Vec<Entry> {
    let mut out = Vec::new();
    for (path, items) in diagnostics {
        for diagnostic in items {
            let path = path_text(path);
            let message = split_appended_notes(&diagnostic.message, input, &mut out);
            out.push(Entry {
                level: lsp_level(diagnostic.severity).to_string(),
                code: diagnostic.code.clone(),
                message,
                path: path.clone(),
                line: diagnostic.range.start.line + 1,
                character: diagnostic.range.start.character + 1,
            });
            for related in &diagnostic.related {
                let Some((level, code, message)) = note_message(&related.message) else {
                    // A secondary label is not a separate compiler diagnostic;
                    // its own label text is already on the primary entry.
                    continue;
                };
                out.push(Entry {
                    level: level.to_string(),
                    code,
                    message,
                    path: path_text(&related.location.path),
                    line: related.location.range.start.line + 1,
                    character: related.location.range.start.character + 1,
                });
            }
        }
    }
    out
}

fn check_one(path: &Path) -> Option<String> {
    // The compiler's recursive passes need the driver's stack size; the corpus
    // includes a 33-level owned chain (A16-03) that overflows a default thread.
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(256 * 1024 * 1024)
            .spawn_scoped(scope, || check_one_on_this_thread(path))
            .expect("analysis thread")
            .join()
            .expect("analysis thread panicked")
    })
}

fn check_one_on_this_thread(path: &Path) -> Option<String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => return Some(format!("{}: read error: {error}", path.display())),
    };
    let directives = parse_directives(&text);
    let options = options(&directives.compile_flags);

    let semantic = match Project::new(path, options.clone()).analyze(&Overlay::default()) {
        Ok(semantic) => semantic,
        Err(panic) => {
            return Some(format!(
                "{}: analysis panicked: {}",
                path.display(),
                panic.message
            ))
        }
    };
    let mut expected = compiler_entries(&semantic.frontend, path, &semantic.all_diagnostics());

    let mut session = Session::new(options);
    session.set_input(path);
    let frontend = session
        .analyze_frontend(1, &Overlay::default())
        .expect("the session has an input");
    let published = session.analyze_semantics(1).unwrap_or(frontend);
    let mut actual = lsp_entries(&analysis::normalize_path(path), &published);

    expected.sort();
    actual.sort();
    if expected == actual {
        return None;
    }
    Some(format!(
        "{}:\n  compiler/analysis: {expected:#?}\n  lsp:               {actual:#?}",
        path.display()
    ))
}

#[test]
fn every_corpus_fixture_publishes_the_compilers_diagnostics() {
    let root = repo_root();
    let mut files = Vec::new();
    collect_tn_files(&root.join("tests"), &mut files);
    files.sort();
    let failures: Vec<String> = par_map(&files, |_, path| check_one(path))
        .into_iter()
        .flatten()
        .collect();
    assert!(
        failures.is_empty(),
        "{} of {} fixtures disagree:\n\n{}",
        failures.len(),
        files.len(),
        failures.join("\n\n")
    );
}
