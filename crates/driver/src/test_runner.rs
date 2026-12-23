//! `tn test`: a directive-driven runner over `.tn` files (Phase 29 tooling).
//!
//! Mirrors the integration-test harness: each file declares `//@ run-pass`,
//! `//@ compile-fail`, or `//@ runtime-fail`, and `//~ ERROR EXXXX` expectations.
//! The runner type-checks each file in-process and reports a summary.
//!
//! **Output contract (2026-10-07, incremental):** this in-process runner stays
//! check-only. A `//@ run-pass` fixture may instead (or also) declare its expected
//! stdout with a sibling `<file>.expected` sidecar; such fixtures are built and
//! run on **both** backends by `crates/driver/tests/codegen.rs`
//! (`run_pass_expected_sidecars`), which asserts the output and the backend
//! differential. A fixture without a sidecar is **check-only** by design. Rule
//! going forward: a behavior fixture requires an expected output; a check-only
//! fixture carries a documented reason. See `docs/IMPLEMENTATION_PLAN.md` §2.2.

use std::fs;
use std::path::{Path, PathBuf};

use build::{buildgraph, buildtn};
use test_support::directives::{
    check_expectations, parse_directives, ExpectLevel, ObservedDiagnostic,
};
use test_support::par;

use crate::cli::Command;
use crate::session::Session;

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

fn run_one(session: &mut Session, path: &Path, locked: bool) -> Result<(), String> {
    let text = fs::read_to_string(path).map_err(|e| format!("read error: {e}"))?;
    let directives = parse_directives(&text);
    // CR-test-support-01..04: a malformed directive (`//~` shape, conflicting
    // modes, a `run-env:` without `=`) fails every kind, not only compile-fail,
    // so a typo cannot silently weaken the test.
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
    if directives.expect_stdout.is_some() {
        // The check-based runner never builds or executes a binary, so stdout
        // assertions belong to `tests/ui.rs`. This used to be silently
        // ignored; say so explicitly instead.
        eprintln!(
            "warning: {}: test_runner ignores expect-stdout; use tests/ui.rs",
            path.display()
        );
    }
    let path_text = path.to_string_lossy().into_owned();
    // Fingerprint first: a changed file bumps the analysis revision so no
    // cached result from an earlier file leaks into this one.
    if session.note_file(&path_text, text.as_bytes()) {
        session.edit();
    }
    // Fresh diagnostic sink per file: the pipeline gates on the absolute
    // error count, so a shared sink would short-circuit every file after the
    // first failure. Fingerprints, `Db`, and generations are still reused.
    session.handler = diag::Handler::new();
    let src = session.sm.add(path_text.clone(), text);
    // CR-driver-07: route the fixture's `//@ compile-flags` through the same
    // CLI parser the `tn` binary uses (`cli::parse`), so `tn test` and
    // `tests/ui.rs` cannot silently diverge: a flag either affects both or
    // fails both. Previously a hand-maintained allow-list dropped any flag it
    // did not map (e.g. `--emit-c`), while `ui.rs` forwarded every flag.
    let mut argv: Vec<String> = vec!["check".to_string()];
    // Flags every fixture is run with in addition to its own, for suite-wide on/off
    // checks of a compiler gate (Phase 28 §9.5: `--partial-moves` on and off).
    if let Ok(extra) = std::env::var("TN_TEST_EXTRA_FLAGS") {
        argv.extend(extra.split_whitespace().map(str::to_string));
    }
    argv.extend(directives.compile_flags.iter().cloned());
    argv.push(path_text.clone());
    let mut opts = match crate::cli::parse(&argv) {
        Ok(opts) => opts,
        Err(message) => return Err(format!("invalid `//@ compile-flags`: {message}")),
    };
    opts.command = Command::Check;
    opts.locked = locked || opts.locked;
    crate::pipeline::run(session, src, &opts);
    let success = session.handler.error_count() == 0;
    match kind {
        Kind::RunPass => {
            if !success {
                return Err(format!(
                    "expected success ({} error(s))",
                    session.handler.error_count()
                ));
            }
        }
        Kind::CompileFail => {
            if success {
                return Err("expected failure, but checking succeeded".to_string());
            }
            if let Some((line, text)) = directives.malformed.first() {
                return Err(format!("malformed `//~` on line {line}: `{text}`"));
            }
            let mut observed: Vec<ObservedDiagnostic> = Vec::new();
            for diagnostic in session.handler.diagnostics() {
                collect_observed(session, src, &diagnostic, &mut observed);
            }
            check_expectations(&directives.expectations, &observed)?;
        }
        Kind::RuntimeFail => {
            // The compile half: the program must build. The execution half (a
            // non-zero exit when run) is asserted by `codegen.rs`'s
            // `runtime_fail_fixtures_exit_nonzero`, since this runner is
            // check-only.
            if !success {
                return Err("expected compile success for runtime-fail".to_string());
            }
        }
    }
    Ok(())
}

/// Appends `diagnostic` and every child note to `observed`, so a `//~ NOTE`
/// expectation can match a remediation note exactly as `tests/ui.rs` (which reads
/// the rendered stderr) already could (A20-06).
fn collect_observed(
    session: &crate::session::Session,
    src: span::SourceId,
    diagnostic: &diag::Diagnostic,
    observed: &mut Vec<ObservedDiagnostic>,
) {
    let level = match diagnostic.level {
        diag::Level::Error => ExpectLevel::Error,
        diag::Level::Warning => ExpectLevel::Warn,
        diag::Level::Note | diag::Level::PerfNote => ExpectLevel::Note,
    };
    let line = diagnostic
        .anchor()
        .filter(|span| span.src == src)
        .map(|span| session.sm.lookup(span.src, span.lo).line as usize);
    observed.push(ObservedDiagnostic {
        level,
        code: diagnostic.code.clone(),
        line,
        message: diagnostic.message.clone(),
    });
    for child in &diagnostic.children {
        collect_observed(session, src, child, observed);
    }
}

/// Runs `tn test`. Returns a process exit code.
///
/// Two modes keyed by the package (§21 item 5, `docs/design/phase44-tests-runner.md`):
/// an input whose owning package has a manifest whose `build.tn` declares a test
/// target or suite runs **package mode**; everything else keeps the corpus
/// contract exactly - the in-process, check-only sweep this function has always
/// been.
pub fn run(opts: &crate::cli::Options) -> u8 {
    let root = opts.input.as_deref();
    let locked = opts.locked;
    let default_input = root.is_none();
    let input = root.unwrap_or(".");
    if opts.test.coverage.is_some() || opts.output.is_some() {
        if opts
            .test
            .coverage
            .as_ref()
            .is_some_and(|report| !Path::new(report).is_absolute())
        {
            eprintln!("error: --coverage requires an absolute report path");
            return 2;
        }
        let file = Path::new(input);
        if !file.is_file()
            || !fs::read_to_string(file).is_ok_and(|text| {
                crate::native_tests::may_have_native_tests(&text)
                    && !text
                        .lines()
                        .any(|line| line.trim_start().starts_with("//@"))
            })
        {
            eprintln!(
                "error: retained output/coverage requires an explicit single native .tn file"
            );
            return 2;
        }
        if opts.test.coverage.is_some()
            && (opts.test.no_run
                || opts.test.list
                || opts.output.is_some()
                || opts.backend != crate::cli::Backend::Llvm
                || opts.opt_level != 0)
        {
            eprintln!("error: coverage requires executing native tests on LLVM/O0, without --list, --no-run or -o");
            return 2;
        }
        if opts.output.is_some() && (!opts.test.no_run || opts.test.list) {
            eprintln!("error: retained native output requires --no-run, without --list");
            return 2;
        }
    }
    // Phase 44 section 25: the native tests of a package (every module under its `src`).
    let mut native_counts: Option<crate::native_tests::Counts> = None;
    if Path::new(input).is_dir() && crate::native_tests::is_package_dir(Path::new(input)) {
        match crate::native_tests::run_package(Path::new(input), opts) {
            Ok(counts) => {
                if opts.test.list {
                    return 0;
                }
                native_counts = counts;
            }
            Err(code) => return code,
        }
    }
    // Phase 44 section 25: a single file that carries `@test` is a native test package of one file.
    if let Some(file) = root.map(Path::new).filter(|p| p.is_file()) {
        if let Ok(text) = fs::read_to_string(file) {
            if crate::native_tests::may_have_native_tests(&text) {
                return crate::native_tests::run_native(file, &text, opts);
            }
        }
    }
    match package_tests(input, locked) {
        Ok(Some(package)) => {
            let native = native_counts.as_ref().map(|c| (c.passed, c.failed));
            return run_package(package, input, locked, native);
        }
        Ok(None) => {}
        Err(code) => return code,
    }
    if let Some(counts) = native_counts {
        println!("{} passed, {} failed", counts.passed, counts.failed);
        return u8::from(counts.failed != 0);
    }
    // `tn test` with no argument keeps the documented default: `tests`.
    let root = if default_input { "tests" } else { input };
    let mut files = Vec::new();
    let fallback;
    let root = if opts.test.implicit_package {
        fallback = Path::new(input).join("tests");
        fallback.as_path()
    } else {
        Path::new(root)
    };
    collect_tn_files(root, &mut files);
    files.sort();
    if files.is_empty() {
        eprintln!("no `.tn` tests found under `{}`", root.display());
        return 2;
    }

    let mut passed = 0usize;
    let mut failures = Vec::new();
    let mut session = Session::new();
    for file in &files {
        if fs::read_to_string(file).is_ok_and(|t| crate::native_tests::may_have_native_tests(&t)) {
            failures.push(format!(
                "{}
  native test outside a package: run `tn test <file>` on a file that carries `@test`",
                file.display()
            ));
            continue;
        }
        match run_one(&mut session, file, locked) {
            Ok(()) => passed += 1,
            Err(message) => failures.push(format!("{}\n  {message}", file.display())),
        }
    }
    for failure in &failures {
        eprintln!("FAILED: {failure}");
    }
    println!("{passed} passed, {} failed", failures.len());
    if failures.is_empty() {
        0
    } else {
        1
    }
}

// ---------------------------------------------------------------------------
// §21: package mode - the tests a package declares in `build.tn`.
// ---------------------------------------------------------------------------

/// One declared test of a package (`docs/design/phase44-tests-runner.md`).
struct DeclaredTest {
    /// The target that declared it: `b.test`'s name, or the suite's.
    suite: String,
    /// Package-relative member path, exactly as the graph lists it.
    member: PathBuf,
}

/// A package's declared tests, resolved once before anything runs.
struct PackageTests {
    root: PathBuf,
    name: String,
    /// Every linker argument the declared targets carry (§20.5, §21 item 2).
    links: Vec<String>,
    tests: Vec<DeclaredTest>,
    /// A suite that expanded to no member: declared, but nothing to run.
    empty_suites: Vec<String>,
}

/// §21 item 5: the package mode of `tn test`. `Ok(None)` means the input does
/// not belong to a package that declares a test, so the caller keeps today's
/// corpus contract; `Err` is an exit code already reported.
fn package_tests(input: &str, locked: bool) -> Result<Option<PackageTests>, u8> {
    let path = Path::new(input);
    // `pkg::resolve` starts from a file's directory, so a directory input is
    // anchored on a name under it: the package that owns the directory is the
    // one that owns anything inside it.
    let anchor = if path.is_dir() {
        path.join("__tn_test_anchor.tn")
    } else {
        path.to_path_buf()
    };
    let mut sm = span::SourceMap::new();
    let resolution = pkg::resolve(&mut sm, &anchor.display().to_string(), locked);
    if !resolution.diagnostics.is_empty() {
        eprint!("{}", diag::render_human(&resolution.diagnostics, &sm));
        return Err(1);
    }
    if resolution.graph.is_synthetic() {
        return Ok(None);
    }
    let owner = match path.is_dir() {
        true => std::fs::canonicalize(path)
            .ok()
            .and_then(|real| resolution.graph.package_for_path(&real)),
        false => resolution
            .graph
            .package_for_path(&std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())),
    };
    let Some(owner) = owner else {
        return Ok(None);
    };
    let package = resolution.graph.get(owner);
    // A package with no manifest is the synthetic root: the corpus.
    if package.manifest.is_none() {
        return Ok(None);
    }
    let analysis = buildtn::analyze(
        &resolution.graph,
        &mut sm,
        &build::target_facts::TargetFacts::of_triple(None),
    );
    if !analysis.diagnostics.is_empty() {
        eprint!("{}", diag::render_human(&analysis.diagnostics, &sm));
        if analysis
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.level == diag::Level::Error)
        {
            return Err(1);
        }
    }
    let Some(targets) = analysis.custom.get(&owner) else {
        return Ok(None);
    };
    let mut tests = Vec::new();
    let mut links = Vec::new();
    let mut empty_suites = Vec::new();
    for target in targets
        .iter()
        .filter(|target| target.kind == buildgraph::TargetKind::Test)
    {
        match buildgraph::test_members(package, target) {
            Ok(members) if members.is_empty() && target.suite => {
                empty_suites.push(target.name.clone());
            }
            Ok(members) => {
                for member in members {
                    tests.push(DeclaredTest {
                        suite: target.name.clone(),
                        member,
                    });
                }
            }
            Err(error) => {
                eprint!(
                    "{}",
                    diag::render_human(&[buildgraph::test_path_diagnostic(target, error)], &sm)
                );
                return Err(1);
            }
        }
        if let Some(libraries) = analysis.c_libraries.get(&owner) {
            for index in &target.link_libraries {
                let Some(library) = libraries.get(*index) else {
                    continue;
                };
                if let Some(argument) =
                    crate::pipeline::library_link_argument(library, &package.root, "")
                {
                    links.push(argument);
                }
            }
        }
    }
    if tests.is_empty() && empty_suites.is_empty() {
        return Ok(None);
    }
    Ok(Some(PackageTests {
        root: package.root.clone(),
        name: package.metadata.name.as_ref().to_string(),
        links,
        tests,
        empty_suites,
    }))
}

/// §21 mode with a narrowed selection: a directory selects the members under
/// it, a file selects exactly that member.
fn select_tests(
    tests: &[DeclaredTest],
    root: &Path,
    name: &str,
    input: &str,
) -> Result<Vec<usize>, String> {
    let path = Path::new(input);
    let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let selected: Vec<usize> = tests
        .iter()
        .enumerate()
        .filter(|(_, test)| {
            let member = std::fs::canonicalize(root.join(&test.member))
                .unwrap_or_else(|_| root.join(&test.member));
            if path.is_dir() {
                member.starts_with(&real)
            } else {
                member == real
            }
        })
        .map(|(index, _)| index)
        .collect();
    // A suite that declared a target but expanded to no member is reported as a
    // failing suite by the caller; a non-empty package whose selection is empty
    // is a bad argument.
    if selected.is_empty() && !tests.is_empty() {
        return Err(format!(
            "E4432: `{input}` selects no declared test of `{name}`; it declares {} (a selection is \
             a suite directory or a member path, Phase 44 §21)",
            tests.len()
        ));
    }
    Ok(selected)
}

/// The program a member builds to, under the package's `target/` (§21 item 4).
fn member_program(root: &Path, test: &DeclaredTest) -> PathBuf {
    let stem = test
        .member
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "test".to_string());
    let name = if cfg!(windows) {
        format!("{stem}.exe")
    } else {
        stem
    };
    root.join("target")
        .join("tests")
        .join(&test.suite)
        .join(name)
}

/// The `.expected` sidecar of a member.
fn sidecar_of(root: &Path, test: &DeclaredTest) -> PathBuf {
    let mut path = root.join(&test.member);
    let name = path
        .file_name()
        .map(|name| format!("{}.expected", name.to_string_lossy()))
        .unwrap_or_else(|| "test.expected".to_string());
    path.set_file_name(name);
    path
}

/// The line-ending normalization the sidecar sweep already uses.
fn normalized(text: &str) -> String {
    text.replace("\r\n", "\n")
        .trim_end_matches('\n')
        .to_string()
}

/// §21 item 5: builds and runs the declared tests. Builds are sequential and
/// cached; runs are parallel and never cached (§6).
fn run_package(
    package: PackageTests,
    input: &str,
    locked: bool,
    native: Option<(usize, usize)>,
) -> u8 {
    let selected = match select_tests(&package.tests, &package.root, &package.name, input) {
        Ok(selected) => selected,
        Err(message) => {
            eprintln!("{message}");
            return 1;
        }
    };
    let narrowed = selected.len() != package.tests.len();

    // Phase 1: build (or check) every selected member, in declared order.
    let mut programs: Vec<Option<PathBuf>> = vec![None; package.tests.len()];
    let mut outcomes: Vec<Option<Result<(), String>>> = vec![None; package.tests.len()];
    let mut session = Session::new();
    for &index in &selected {
        let test = &package.tests[index];
        let path = package.root.join(&test.member);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                outcomes[index] = Some(Err(format!("cannot read the member: {error}")));
                continue;
            }
        };
        let directives = parse_directives(&text);
        let kind = match directives.mode.as_str() {
            "run-pass" => Kind::RunPass,
            "compile-fail" => Kind::CompileFail,
            "runtime-fail" => Kind::RuntimeFail,
            "" => {
                outcomes[index] = Some(Err(
                    "declares no `//@ run-pass|compile-fail|runtime-fail` header".to_string(),
                ));
                continue;
            }
            other => {
                outcomes[index] = Some(Err(format!("unknown test mode `//@ {other}`")));
                continue;
            }
        };
        // Compile-fail and check-only members are checked, never built.
        if kind == Kind::CompileFail || directives.check_only.is_some() {
            match run_one(&mut session, &path, locked) {
                Ok(()) => outcomes[index] = Some(Ok(())),
                Err(message) => outcomes[index] = Some(Err(message)),
            }
            continue;
        }
        let program = member_program(&package.root, test);
        if let Some(parent) = program.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let mut command = match std::env::current_exe() {
            Ok(current) => std::process::Command::new(current),
            Err(error) => {
                outcomes[index] = Some(Err(format!("cannot locate the compiler: {error}")));
                continue;
            }
        };
        command.arg("build").arg(&path).arg("-o").arg(&program);
        for argument in &package.links {
            command.arg("--link").arg(argument);
        }
        for flag in &directives.compile_flags {
            command.arg(flag);
        }
        if locked {
            command.arg("--locked");
        }
        match command.output() {
            Ok(output) if output.status.success() => {
                programs[index] = Some(program);
                outcomes[index] = Some(Ok(()));
            }
            Ok(output) => {
                outcomes[index] = Some(Err(format!(
                    "build failed:\n{}{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                )));
            }
            Err(error) => {
                outcomes[index] = Some(Err(format!("cannot run the compiler: {error}")));
            }
        }
    }

    // Phase 2: run every built program, in parallel (§7 of the note).
    let runnable: Vec<usize> = selected
        .iter()
        .copied()
        .filter(|index| programs[*index].is_some() && outcomes[*index] == Some(Ok(())))
        .collect();
    let kinds: Vec<Kind> = runnable
        .iter()
        .map(|index| {
            let text = fs::read_to_string(package.root.join(&package.tests[*index].member))
                .unwrap_or_default();
            match parse_directives(&text).mode.as_str() {
                "runtime-fail" => Kind::RuntimeFail,
                _ => Kind::RunPass,
            }
        })
        .collect();
    let root = package.root.clone();
    let programs_for_run: Vec<PathBuf> = runnable
        .iter()
        .map(|index| programs[*index].clone().expect("built above"))
        .collect();
    let results = par::par_map(&runnable, |slot, &index| {
        let program = &programs_for_run[slot];
        let kind = kinds[slot];
        let output = std::process::Command::new(program)
            .current_dir(&root)
            .output();
        let output = match output {
            Ok(output) => output,
            Err(error) => return Err(format!("cannot execute the program: {error}")),
        };
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        match kind {
            Kind::RuntimeFail => {
                if output.status.success() {
                    Err("expected a non-zero exit, but the program succeeded".to_string())
                } else {
                    Ok(())
                }
            }
            _ => {
                let sidecar = sidecar_of(&root, &package.tests[index]);
                if !sidecar.is_file() {
                    return Err(missing_sidecar(&package.tests[index], &root));
                }
                let expected = fs::read_to_string(&sidecar).unwrap_or_default();
                if normalized(&stdout) == normalized(&expected) {
                    Ok(())
                } else {
                    Err(format!(
                        "stdout mismatch\n  expected: {}\n  observed: {}",
                        normalized(&expected).escape_debug(),
                        normalized(&stdout).escape_debug()
                    ))
                }
            }
        }
    });
    for (slot, result) in results.into_iter().enumerate() {
        outcomes[runnable[slot]] = Some(result);
    }

    // Phase 3: the report, in declared order.
    let mut passed = 0usize;
    let mut failures = 0usize;
    for suite in &package.empty_suites {
        failures += 1;
        println!(
            "FAIL {suite}: the suite declares no test; a member is a `.tn` file that begins with a \
             Phase 00 §5.4 directive header (Phase 44 §21 item 1)"
        );
    }
    for &index in &selected {
        let test = &package.tests[index];
        match outcomes[index].take() {
            Some(Ok(())) => passed += 1,
            Some(Err(reason)) => {
                failures += 1;
                println!(
                    "FAIL {}/{}: {reason}",
                    test.suite,
                    portable_member(&test.member)
                );
            }
            // Not selected, or never reached: not a test of this run.
            None => {}
        }
    }
    if narrowed {
        println!(
            "ran {} of {} declared tests (filtered by {input})",
            selected.len(),
            package.tests.len()
        );
    }
    let (native_passed, native_failed) = native.unwrap_or((0, 0));
    passed += native_passed;
    failures += native_failed;
    println!("{passed} passed, {failures} failed");
    if failures == 0 {
        0
    } else {
        1
    }
}

/// A member path as the graph lists it: `/`-separated, so a report line is the
/// same on every host.
fn portable_member(member: &Path) -> String {
    member
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// §21 item 4 and the design note's fixed line: a declared `run-pass` test is
/// observed, so a missing sidecar is a failure of that test, not a silent
/// check-only run.
fn missing_sidecar(test: &DeclaredTest, _root: &Path) -> String {
    let sidecar = format!("{}.expected", portable_member(&test.member));
    format!(
        "run-pass without {sidecar} - package mode always executes and compares; the corpus is \
         check-only. Create {sidecar} or declare the member `//@ check-only: <reason>`"
    )
}
