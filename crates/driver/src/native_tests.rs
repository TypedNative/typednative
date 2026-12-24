//! Native tests: `@test` functions and `expect_abort` (Phase 32 section 5.6-5.7), and the
//! `tn test` mode that runs them (Phase 44 section 25).
//!
//! The mechanism is a source-level pass over the file the user named, before the ordinary
//! pipeline sees it:
//!
//! * [`scan`] lexes and parses the file, validates every `@test` (**E3208**) and every
//!   `expect_abort` (**E3209**), and records each test's display name and expectation;
//! * a normal `tn check`/`build`/`run` blanks the `@test` functions out (`blank`), so a test body
//!   is never checked or emitted and the attribute changes nothing about a build;
//! * test mode blanks the file's own `main`, keeps the tests and appends a generated `main`
//!   that selects one test by `TN_TEST_INDEX`, writes the start marker and calls it.
//!
//! Blanking keeps every byte offset, so spans in a diagnostic still point into the user's file.
//!
//! Recorded limits of this first implementation, each a deviation to lift later: the unit is the
//! **file** the user names (a package's other modules are not scanned), the marker and the
//! attribute are found by name rather than by the owning module of `core.testing`, and a test
//! file may import library modules and its own relative modules but the tests themselves must
//! live in that one file.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use ast::{Attribute, AttributeArg, ConstValue, ExprKind, FnDecl, Item, Literal, StmtKind};
use diag::Diagnostic;
use lexer::{Punct, TokenKind};
use span::{SourceId, SourceMap, Span};
use test_support::par;

use crate::cli::Options;
use crate::session::Session;

/// What a native test declares it will do (Phase 32 section 5.7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expect {
    Pass,
    /// The process must end with the platform abort status and a stderr line
    /// `typednative: ...` that contains the message.
    Abort(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestParam {
    Context,
    Env,
}

#[derive(Clone, Debug)]
pub struct NativeTest {
    pub display: String,
    pub function: String,
    pub expect: Expect,
    pub line: u32,
    /// The file the test was declared in, as the source map names it.
    pub file: String,
    /// Where `export ` goes to make the function reachable from the generated root.
    pub export_at: usize,
    /// The recognized parameters, in declaration order (Phase 51 OS-D16).
    pub params: Vec<TestParam>,
}

/// The result of scanning one file.
#[derive(Default)]
pub struct Scan {
    pub tests: Vec<NativeTest>,
    pub diagnostics: Vec<Diagnostic>,
    /// Byte ranges of the valid `@test` functions, attribute included.
    pub test_ranges: Vec<(usize, usize)>,
    /// The byte range of the file's own `main`, if it has one.
    pub main_range: Option<(usize, usize)>,
}

fn range_of(span: Span) -> (usize, usize) {
    (span.lo.to_usize(), span.hi.to_usize())
}

fn attr_name(attr: &Attribute) -> &str {
    attr.path.as_ref()
}

/// Scans a registered file. `module` is the module name used for default display names.
pub fn scan(sm: &SourceMap, src: SourceId, module: &str) -> Scan {
    let mut out = Scan::default();
    let lexed = lexer::lex(sm, src);
    let tokens = &lexed.tokens;

    // Every `@ test` and every `expect_abort (` in the token stream.
    let mut at_test: Vec<Span> = Vec::new();
    let mut marker_uses: Vec<Span> = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        match &token.kind {
            TokenKind::Punct(Punct::At) => {
                if let Some(next) = tokens.get(i + 1) {
                    if matches!(&next.kind, TokenKind::Ident(name) if name.as_ref() == "test") {
                        at_test.push(token.span);
                    }
                }
            }
            TokenKind::Ident(name) if name.as_ref() == "expect_abort" => {
                let called = matches!(
                    tokens.get(i + 1).map(|t| &t.kind),
                    Some(TokenKind::Punct(Punct::LParen))
                );
                let declared = i > 0
                    && matches!(
                        tokens[i - 1].kind,
                        TokenKind::Keyword(lexer::Keyword::Function)
                    );
                if called && !declared {
                    marker_uses.push(token.span);
                }
            }
            _ => {}
        }
    }
    let parsed = parser::parse(sm, src);
    // Attribute syntax/placement and fatal nesting errors must survive source
    // blanking, even if valid siblings expanded into a removable @test marker.
    out.diagnostics.extend(
        parsed
            .errors
            .iter()
            .filter(|d| matches!(d.code.as_str(), "E3211" | "E3212" | "E3213" | "E0015"))
            .cloned(),
    );
    if at_test.is_empty() && marker_uses.is_empty() {
        out.main_range = main_range(&parsed.ast.items);
        return out;
    }

    let mut handled_attrs: Vec<(usize, usize)> = Vec::new();
    let mut valid_markers: Vec<(usize, usize)> = Vec::new();
    let mut names: HashMap<String, ()> = HashMap::new();
    let imports: Vec<&ast::ImportDecl> = parsed
        .ast
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Import(decl) => Some(decl),
            _ => None,
        })
        .collect();

    for item in &parsed.ast.items {
        let (decl, wrapped) = match item {
            Item::Fn(decl) => (Some(decl), false),
            Item::Export(wrapper) => match &*wrapper.item {
                Item::Fn(decl) => (Some(decl), true),
                _ => (None, false),
            },
            Item::Internal(wrapper) => match &*wrapper.item {
                Item::Fn(decl) => (Some(decl), true),
                _ => (None, false),
            },
            _ => (None, false),
        };
        let Some(decl) = decl else { continue };
        let test_attrs: Vec<&Attribute> = decl
            .attributes
            .iter()
            .filter(|a| attr_name(a) == "test")
            .collect();
        if test_attrs.is_empty() {
            continue;
        }
        for attr in &test_attrs {
            handled_attrs.push(range_of(attr.span));
        }
        let problem = shape_problem(decl, &test_attrs, wrapped, &imports);
        let params = match problem {
            Ok(params) => params,
            Err(message) => {
                out.diagnostics.push(
                    Diagnostic::error("E3208", message)
                        .with_primary(decl_anchor(decl), "not a valid `@test` function"),
                );
                continue;
            }
        };
        let display = match display_name(test_attrs[0]) {
            Ok(Some(name)) => name,
            Ok(None) => format!("{module}::{}", decl.name.as_ref()),
            Err(message) => {
                out.diagnostics.push(
                    Diagnostic::error("E3208", message)
                        .with_primary(test_attrs[0].span, "invalid `@test` argument"),
                );
                continue;
            }
        };
        if names.insert(display.clone(), ()).is_some() {
            out.diagnostics.push(
                Diagnostic::error(
                    "E3208",
                    format!("two tests of this file are named `{display}`"),
                )
                .with_primary(decl_anchor(decl), "duplicate test display name"),
            );
            continue;
        }
        let (expect, marker_span) = expectation(decl);
        if let Some(span) = marker_span {
            valid_markers.push(range_of(span));
        }
        let lo = test_attrs[0]
            .span
            .lo
            .to_usize()
            .min(decl.span.lo.to_usize());
        out.test_ranges.push((lo, decl.span.hi.to_usize()));
        let line = sm.lookup(src, decl.span.lo).line;
        let after_attr = test_attrs
            .iter()
            .map(|a| a.span.hi.to_usize())
            .max()
            .unwrap_or(0);
        let export_at = tokens
            .iter()
            .map(|t| t.span.lo.to_usize())
            .find(|lo| *lo >= after_attr)
            .unwrap_or(decl.span.lo.to_usize());
        out.tests.push(NativeTest {
            display,
            function: decl.name.as_ref().to_string(),
            expect,
            line,
            file: sm.file(src).name().to_string(),
            export_at,
            params,
        });
    }

    // A `@test` that is not on a valid free function is E3208.
    for at in &at_test {
        let pos = at.lo.to_usize();
        if !handled_attrs.iter().any(|(lo, hi)| *lo <= pos && pos < *hi) {
            out.diagnostics.push(
                Diagnostic::error(
                    "E3208",
                    "`@test` is valid only on a free function declared at module scope",
                )
                .with_primary(*at, "not a free function"),
            );
        }
    }
    // An `expect_abort` that is not the first statement of a valid test is E3209.
    for use_span in &marker_uses {
        let pos = use_span.lo.to_usize();
        if !valid_markers.iter().any(|(lo, hi)| *lo <= pos && pos < *hi) {
            out.diagnostics.push(
                Diagnostic::error(
                    "E3209",
                    "`expect_abort(\"message\")` must be the first top-level statement of an `@test` function and take a non-empty string literal",
                )
                .with_primary(*use_span, "misplaced expectation marker"),
            );
        }
    }
    out.main_range = main_range(&parsed.ast.items);
    out
}

fn decl_anchor(decl: &FnDecl) -> Span {
    decl.span
}

fn main_range(items: &[Item]) -> Option<(usize, usize)> {
    for item in items {
        if let Item::Fn(decl) = item {
            if decl.name.as_ref() == "main"
                && decl.attributes.iter().all(|a| attr_name(a) != "test")
            {
                let lo = decl
                    .attributes
                    .iter()
                    .map(|a| a.span.lo.to_usize())
                    .min()
                    .unwrap_or(usize::MAX)
                    .min(decl.span.lo.to_usize());
                return Some((lo, decl.span.hi.to_usize()));
            }
        }
    }
    None
}

/// Phase 32 section 5.6 items 1-3 and 5 for one `@test` function. Returns the
/// recognized parameters in declaration order, or the E3208 message.
fn shape_problem(
    decl: &FnDecl,
    attrs: &[&Attribute],
    wrapped: bool,
    imports: &[&ast::ImportDecl],
) -> Result<Vec<TestParam>, String> {
    let name = decl.name.as_ref();
    if attrs.len() > 1 {
        return Err(format!("`{name}` carries `@test` more than once"));
    }
    if wrapped {
        return Err(format!(
            "`@test` function `{name}` cannot be `export` or `internal`"
        ));
    }
    if name == "main" {
        return Err("`main` cannot be a test".to_string());
    }
    if !decl.generics.is_empty() || decl.where_clause.is_some() {
        return Err(format!(
            "`@test` function `{name}` takes no generic parameters"
        ));
    }
    let params = test_params(decl, imports)?;
    if let Some(ret) = &decl.ret {
        let is_void = matches!(&ret.kind, ast::TypeRefKind::Path { segments }
            if segments.len() == 1 && segments[0].name.as_ref() == "void");
        if !is_void {
            return Err(format!("`@test` function `{name}` must return `void`"));
        }
    }
    if decl.is_meta || decl.is_async || decl.extern_abi.is_some() || !decl.has_body {
        return Err(format!(
            "`@test` function `{name}` cannot be `meta`, `async` or `extern`"
        ));
    }
    if decl.attributes.iter().any(|a| attr_name(a) != "test") {
        return Err(format!(
            "`@test` function `{name}` cannot carry another function attribute"
        ));
    }
    Ok(params)
}

/// Phase 51 OS-D16: the recognized test parameter types, in declaration order.
fn test_params(decl: &FnDecl, imports: &[&ast::ImportDecl]) -> Result<Vec<TestParam>, String> {
    let name = decl.name.as_ref();
    let mut params = Vec::new();
    for param in &decl.params {
        if matches!(param.access, Some(ast::Access::Write | ast::Access::Move)) {
            return Err(format!(
                "`@test` function `{name}` parameter `{}` must be a read parameter",
                param.name
            ));
        }
        let Some(kind) = test_param_kind(&param.ty, imports) else {
            return Err(format!(
                "`@test` function `{name}` parameter `{}` must be `std.context.ProcessContext` \
                 or `std.testing.TestEnv`",
                param.name
            ));
        };
        if params.contains(&kind) {
            return Err(format!(
                "`@test` function `{name}` takes each test parameter type at most once"
            ));
        }
        params.push(kind);
    }
    Ok(params)
}

fn test_param_kind(ty: &ast::TypeRef, imports: &[&ast::ImportDecl]) -> Option<TestParam> {
    let ast::TypeRefKind::Path { segments } = &ty.kind else {
        return None;
    };
    if segments.iter().any(|segment| !segment.args.is_empty()) {
        return None;
    }
    let names: Vec<&str> = segments
        .iter()
        .map(|segment| segment.name.as_ref())
        .collect();
    match names.as_slice() {
        ["std", "context", "ProcessContext"] => Some(TestParam::Context),
        ["std", "testing", "TestEnv"] => Some(TestParam::Env),
        [local] => imports
            .iter()
            .find_map(|import| import_param_kind(import, local)),
        [module, name] => imports
            .iter()
            .find_map(|import| module_alias_param_kind(import, module, name)),
        _ => None,
    }
}

fn module_alias_param_kind(
    import: &ast::ImportDecl,
    module: &str,
    name: &str,
) -> Option<TestParam> {
    let bound = import
        .alias
        .as_ref()
        .map(|alias| alias.as_ref())
        .or_else(|| import.path.last().map(|segment| segment.as_ref()))?;
    if bound != module {
        return None;
    }
    let path: Vec<&str> = import.path.iter().map(|segment| segment.as_ref()).collect();
    match (path.as_slice(), name) {
        (["std", "context"], "ProcessContext") => Some(TestParam::Context),
        (["std", "testing"], "TestEnv") => Some(TestParam::Env),
        _ => None,
    }
}

fn import_param_kind(import: &ast::ImportDecl, local: &str) -> Option<TestParam> {
    let bound = import
        .alias
        .as_ref()
        .map(|alias| alias.as_ref())
        .or_else(|| import.path.last().map(|name| name.as_ref()))?;
    if bound != local {
        return None;
    }
    let path: Vec<&str> = import.path.iter().map(|segment| segment.as_ref()).collect();
    match path.as_slice() {
        ["std", "context", "ProcessContext"] => Some(TestParam::Context),
        ["std", "testing", "TestEnv"] => Some(TestParam::Env),
        _ => None,
    }
}

/// The optional `name = "..."` argument.
fn display_name(attr: &Attribute) -> Result<Option<String>, String> {
    match attr.args.as_slice() {
        [] => Ok(None),
        [AttributeArg::Named { name, value }] if name.as_ref() == "name" => match value {
            ConstValue::Str(text) if !text.is_empty() => Ok(Some(text.clone())),
            ConstValue::Str(_) => Err("a test name cannot be empty".to_string()),
            _ => Err("the `name` of a test is a string literal".to_string()),
        },
        _ => Err("`@test` takes one optional argument, `name = \"...\"`".to_string()),
    }
}

/// The expectation a test declares: a valid first-statement `expect_abort("...")`.
fn expectation(decl: &FnDecl) -> (Expect, Option<Span>) {
    let Some(first) = decl.body.stmts.first() else {
        return (Expect::Pass, None);
    };
    let StmtKind::Expr(expr) = &first.kind else {
        return (Expect::Pass, None);
    };
    let ExprKind::Call { callee, args } = &expr.kind else {
        return (Expect::Pass, None);
    };
    let callee_is_marker = match &callee.kind {
        ExprKind::Path(name) => name.as_ref() == "expect_abort",
        ExprKind::Field { name, .. } => name.as_ref() == "expect_abort",
        _ => false,
    };
    if !callee_is_marker || args.len() != 1 {
        return (Expect::Pass, None);
    }
    match &args[0].kind {
        ExprKind::Literal(Literal::Str(text)) if !text.is_empty() => {
            (Expect::Abort(text.clone()), Some(expr.span))
        }
        _ => (Expect::Pass, None),
    }
}

/// Replaces each byte of every range with a space (newlines stay), keeping all offsets.
pub fn blank(text: &str, ranges: &[(usize, usize)]) -> String {
    let mut bytes = text.as_bytes().to_vec();
    for (lo, hi) in ranges {
        for byte in bytes.iter_mut().take((*hi).min(text.len())).skip(*lo) {
            if *byte != b'\n' && *byte != b'\r' {
                *byte = b' ';
            }
        }
    }
    String::from_utf8(bytes).unwrap_or_else(|_| text.to_string())
}

/// The text a normal build sees: the `@test` functions are gone.
pub fn for_build(text: &str, scan: &Scan) -> String {
    // Imported-module filters cannot transport diagnostics from their private
    // SourceMap. Keep malformed source so the real loader reports it instead
    // of erasing the error inside a valid sibling @test declaration.
    if scan.test_ranges.is_empty()
        || scan
            .diagnostics
            .iter()
            .any(|d| matches!(d.code.as_str(), "E3211" | "E3212" | "E3213" | "E0015"))
    {
        return text.to_string();
    }
    blank(text, &scan.test_ranges)
}

/// The text of an imported module in a normal build: its `@test` functions are blanked out.
pub fn strip_for_build(text: &str) -> String {
    if !may_have_native_tests(text) {
        return text.to_string();
    }
    let mut sm = SourceMap::new();
    let src = sm.add("<module>", text.to_string());
    let scanned = scan(&sm, src, "");
    for_build(text, &scanned)
}

/// The imports a generated test dispatcher needs when a test declares parameters
/// (Phase 51 OS-D16). Module aliases keep the generated names away from user ones.
const TEST_IMPORTS: &str = "\
import std.context.ProcessContext as tn_test_context_type;
import std.fs.FileSystemAuthority as tn_test_fs_authority;
import std.process.ProcessAuthority as tn_test_process_authority;
import std.env.EnvironmentView as tn_test_env_view_type;
import std.stdio.StdioAuthority as tn_test_stdio_authority;
import std.net.NetAuthority as tn_test_net_authority;
import std.process.SignalAuthority as tn_test_signal_authority;
import std.testing.TestEnv as tn_test_env_type;
import core.testing as tn_test_core_testing;
";

const TEST_CONTEXT_LOCAL: &str = "\
        let tn_context = tn_test_context_type {
            filesystem: tn_test_fs_authority(),
            processes: tn_test_process_authority(),
            environment: tn_test_env_view_type(),
            stdio: tn_test_stdio_authority(),
            net: tn_test_net_authority(0),
            signals: tn_test_signal_authority(),
        };
";

const TEST_ENV_LOCAL: &str = "\
        let tn_env = try tn_test_env_type.new(tn_context) else {
            tn_test_core_testing.assert_condition(false);
            return;
        };
";

fn any_test_params(tests: &[NativeTest]) -> bool {
    tests.iter().any(|test| !test.params.is_empty())
}

/// The `if (selected == i) { ... }` body shared by the single-file and package dispatchers.
/// `call` is `(test, path)`, where `path` is the function to call (a package test also names
/// its module alias).
fn dispatcher_body(calls: &[(&NativeTest, String)]) -> String {
    let mut out = String::new();
    for (index, (test, call)) in calls.iter().enumerate() {
        out.push_str(&format!(
            "    if (selected == {index}) {{\n        tn_test_start();\n"
        ));
        let needs_context = test
            .params
            .iter()
            .any(|param| matches!(param, TestParam::Context | TestParam::Env));
        if needs_context {
            out.push_str(TEST_CONTEXT_LOCAL);
        }
        if test.params.contains(&TestParam::Env) {
            out.push_str(TEST_ENV_LOCAL);
        }
        let args: Vec<&str> = test
            .params
            .iter()
            .map(|param| match param {
                TestParam::Context => "tn_context",
                TestParam::Env => "tn_env",
            })
            .collect();
        out.push_str(&format!(
            "        {call}({});\n        return;\n    }}\n",
            args.join(", ")
        ));
    }
    out
}

/// The text test mode compiles: the file's `main` replaced by a dispatcher.
pub fn for_test_mode(text: &str, scan: &Scan) -> String {
    let mut ranges = Vec::new();
    if let Some(range) = scan.main_range {
        ranges.push(range);
    }
    let mut out = String::new();
    out.push_str(&blank(text, &ranges));
    if any_test_params(&scan.tests) {
        out.push('\n');
        out.push_str(TEST_IMPORTS);
    }
    out.push_str("\n\nextern(native) function tn_test_index(): i64;\n");
    out.push_str("extern(native) function tn_test_start(): void;\n\n");
    let calls: Vec<(&NativeTest, String)> = scan
        .tests
        .iter()
        .map(|test| (test, test.function.clone()))
        .collect();
    if any_test_params(&scan.tests) {
        out.push_str("trusted function main(): void {\n");
    } else {
        out.push_str("function main(): void {\n");
    }
    out.push_str("    let selected = tn_test_index();\n");
    out.push_str(&dispatcher_body(&calls));
    out.push_str("}\n");
    out
}

// ---------------------------------------------------------------------------
// The runner (Phase 44 section 25).
// ---------------------------------------------------------------------------

const START_MARKER: &str = "tn-test: start";
#[cfg(windows)]
const ABORT_CODE: Option<i32> = Some(-1_073_740_791);
#[cfg(not(any(unix, windows)))]
const ABORT_CODE: Option<i32> = None;

/// Whether the text of a file may carry native tests (a cheap filter before parsing).
pub fn may_have_native_tests(text: &str) -> bool {
    text.contains("@test") || text.contains("expect_abort")
}

fn module_name(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "main".to_string())
}

fn selected(opts: &Options, test: &NativeTest) -> bool {
    let t = &opts.test;
    if let Some(filter) = &t.filter {
        let hit = if t.exact {
            &test.display == filter
        } else {
            test.display.contains(filter.as_str())
        };
        if !hit {
            return false;
        }
    }
    !t.skip.iter().any(|s| test.display.contains(s.as_str()))
}

/// Result of running one test.
enum Outcome {
    Ok,
    Fail(String),
    Unknown(String),
}

/// How long a child may take to reach its start marker, counted from `spawn` (Phase 44 rev 32).
/// A new executable is scanned by the operating system and a suite starts many at once, so the
/// time to start is not the test's own and must not be charged to its timeout.
const STARTUP_LIMIT: Duration = Duration::from_secs(60);

/// The two clocks of one test: the per-test `timeout` (from the start marker) and the `startup`
/// limit (from `spawn`).
#[derive(Clone, Copy)]
struct Limits {
    timeout: Duration,
    startup: Duration,
}

struct TestOutput<'a> {
    no_capture: bool,
    coverage: Option<&'a codegen_llvm::CoverageMap>,
}

/// What ran out of time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Expired {
    /// The child never reached its start marker.
    Startup,
    /// The test ran longer than its timeout.
    Test,
}

/// Decides whether a child is out of time. `now` is the time since `spawn`; `marker_at` is the time
/// since `spawn` at which the start marker was seen, if it was. The per-test clock runs from the
/// marker; before it only the start-up limit applies.
fn expired(
    now: Duration,
    marker_at: Option<Duration>,
    startup: Duration,
    timeout: Duration,
) -> Option<Expired> {
    match marker_at {
        None => (now > startup).then_some(Expired::Startup),
        Some(at) => (now.saturating_sub(at) > timeout).then_some(Expired::Test),
    }
}

/// `--test-jobs` and `--no-capture` ride on the variable the shared worker pool reads. The
/// manifest's worker count only applies when neither the flag nor the variable chose one.
fn apply_jobs(opts: &Options) {
    let jobs = if opts.test.no_capture {
        Some(1)
    } else {
        opts.test.jobs.or_else(|| {
            if std::env::var_os("TN_TEST_JOBS").is_none() {
                opts.test.manifest_jobs
            } else {
                None
            }
        })
    };
    if let Some(n) = jobs {
        std::env::set_var("TN_TEST_JOBS", n.to_string());
    }
}

/// Runs the native tests of `file`. Returns the process exit code (0 when all pass).
pub fn run_native(file: &Path, text: &str, opts: &Options) -> u8 {
    let retained = opts
        .output
        .as_ref()
        .map(|path| crate::native_artifact::absolute(Path::new(path)))
        .transpose();
    let retained = match retained {
        Ok(path) => path,
        Err(e) => {
            eprintln!("error: {e}");
            return 2;
        }
    };
    let report = opts.test.coverage.as_deref().map(Path::new);
    for path in retained
        .as_ref()
        .map(|exe| crate::native_artifact::manifest_path(exe))
        .into_iter()
        .chain(report.map(Path::to_path_buf))
    {
        if let Err(e) = crate::native_artifact::invalidate(&path) {
            eprintln!("error: cannot invalidate artifact: {e}");
            return 2;
        }
    }
    let mut session = Session::new();
    let package_root = match crate::native_artifact::package_root(file) {
        Ok(root) => root,
        Err(error) => {
            eprintln!("error: native package root: {error}");
            return 2;
        }
    };
    let path = match crate::native_artifact::absolute(file) {
        Ok(path) => path.to_string_lossy().into_owned(),
        Err(error) => {
            eprintln!("error: source path: {error}");
            return 2;
        }
    };
    let src = session.sm.add(path.clone(), text.to_string());
    let scanned = scan(&session.sm, src, &module_name(file));
    if !scanned.diagnostics.is_empty() {
        eprint!("{}", diag::render_human(&scanned.diagnostics, &session.sm));
        println!("0 passed, {} failed", scanned.diagnostics.len());
        return 1;
    }
    let chosen: Vec<(usize, &NativeTest)> = scanned
        .tests
        .iter()
        .enumerate()
        .filter(|(_, t)| selected(opts, t))
        .collect();

    if opts.test.list {
        for (_, test) in &chosen {
            let expect = match &test.expect {
                Expect::Pass => "pass".to_string(),
                Expect::Abort(message) => format!("abort \"{message}\""),
            };
            println!("{} [{expect}] {}:{}", test.display, path, test.line);
        }
        return 0;
    }
    if chosen.is_empty() && (retained.is_some() || report.is_some()) {
        eprintln!("error: no native tests selected for artifact/coverage");
        return 2;
    }
    if scanned.tests.is_empty() {
        println!("0 tests");
        return 0;
    }

    // Build the one binary.
    let work = std::env::temp_dir().join(format!("tn-native-tests-{}", std::process::id()));
    let _ = fs::create_dir_all(&work);
    let exe = retained
        .clone()
        .unwrap_or_else(|| work.join(if cfg!(windows) { "tests.exe" } else { "tests" }));
    let harness = for_test_mode(text, &scanned);
    let built = session.sm.add(path.clone(), harness);
    let mut build_opts = opts.clone();
    if opts.test.coverage.is_some() {
        build_opts.test.coverage_origin =
            Some(codegen_llvm::CoverageOrigin::from_text(path.clone(), text));
    }
    build_opts.command = crate::cli::Command::Build;
    build_opts.keep_native_tests = true;
    build_opts.input = Some(path.clone());
    build_opts.output = Some(exe.to_string_lossy().into_owned());
    crate::pipeline::run(&mut session, built, &build_opts);
    let diagnostics = session.handler.diagnostics();
    if diagnostics.iter().any(|d| d.level == diag::Level::Error) {
        eprint!("{}", diag::render_human(&diagnostics, &session.sm));
        let _ = fs::remove_dir_all(&work);
        return 1;
    }
    if opts.test.no_run {
        if retained.is_some() {
            if let Err(e) = crate::native_artifact::retain(&exe, file, &chosen, &package_root) {
                eprintln!("error: cannot publish retained artifact: {e}");
                let _ = fs::remove_dir_all(&work);
                return 2;
            }
        }
        println!("{} tests built", scanned.tests.len());
        let _ = fs::remove_dir_all(&work);
        return 0;
    }

    let items: Vec<(usize, NativeTest)> = chosen.iter().map(|(i, t)| (*i, (*t).clone())).collect();
    let counts = execute(&exe, &work, &package_root, &items, opts);
    let counts = match counts {
        Ok(counts) => counts,
        Err(()) => {
            let _ = fs::remove_dir_all(&work);
            return 2;
        }
    };
    println!("{} passed, {} failed", counts.passed, counts.failed);
    let _ = fs::remove_dir_all(&work);
    u8::from(counts.failed != 0)
}

fn run_one(
    exe: &Path,
    work: &Path,
    package_root: &Path,
    index: usize,
    test: &NativeTest,
    limits: Limits,
    output: TestOutput<'_>,
) -> Outcome {
    let TestOutput {
        no_capture,
        coverage,
    } = output;
    let dir = work.join(format!("t{index}"));
    let _ = fs::create_dir_all(&dir);
    let out_path = dir.join("stdout.txt");
    let err_path = dir.join("stderr.txt");
    let log_path = dir.join("coverage.log");
    if let Some(map) = coverage {
        if let Err(error) = fs::write(&log_path, format!("TN-COV1 {}\n", map.build_id)) {
            return Outcome::Unknown(format!("coverage log: {error}"));
        }
    }
    let (stdout, stderr) = if no_capture && coverage.is_none() {
        (Stdio::inherit(), Stdio::inherit())
    } else {
        match (fs::File::create(&out_path), fs::File::create(&err_path)) {
            (Ok(o), Ok(e)) => (Stdio::from(o), Stdio::from(e)),
            _ => return Outcome::Fail("cannot create the capture files".to_string()),
        }
    };
    let mut command = Command::new(exe);
    if coverage.is_some() {
        command.env("TN_COVERAGE_FILE", &log_path);
    }
    let mut child = match command
        .current_dir(&dir)
        .env("TN_TEST_INDEX", index.to_string())
        .env("TN_NATIVE_TEST_DIR", &dir)
        .env("TN_TEST_PACKAGE_ROOT", package_root)
        .env("TN_PACKAGE_ROOT", package_root)
        .stdout(stdout)
        .stderr(stderr)
        .spawn()
    {
        Ok(child) => child,
        Err(e) => return Outcome::Fail(format!("cannot start the test binary: {e}")),
    };
    let Limits { timeout, startup } = limits;
    let started = Instant::now();
    // The per-test clock runs from the start marker (Phase 44 rev 32). With the streams inherited
    // the marker cannot be observed, so the clock runs from `spawn`.
    let mut marker_at: Option<Duration> =
        (no_capture && coverage.is_none()).then_some(Duration::ZERO);
    let mut offsets = [0u64; 2];
    let mut tee = || {
        if !no_capture || coverage.is_none() {
            return;
        }
        use std::io::{Read, Seek, SeekFrom, Write};
        for (index, path) in [&out_path, &err_path].into_iter().enumerate() {
            if let Ok(mut file) = fs::File::open(path) {
                if file.seek(SeekFrom::Start(offsets[index])).is_ok() {
                    let mut bytes = Vec::new();
                    if file.read_to_end(&mut bytes).is_ok() {
                        offsets[index] += bytes.len() as u64;
                        if index == 0 {
                            let _ = std::io::stdout().write_all(&bytes);
                        } else {
                            let _ = std::io::stderr().write_all(&bytes);
                        }
                    }
                }
            }
        }
    };
    let mut ran_out = None;
    let status = loop {
        tee();
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if marker_at.is_none() {
                    let seen = fs::read_to_string(&err_path)
                        .is_ok_and(|text| text.lines().any(|l| l.trim_end() == START_MARKER));
                    if seen {
                        marker_at = Some(started.elapsed());
                    }
                }
                if let Some(which) = expired(started.elapsed(), marker_at, startup, timeout) {
                    let _ = child.kill();
                    let _ = child.wait();
                    ran_out = Some(which);
                    break None;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(e) => return Outcome::Unknown(format!("cannot wait for the test: {e}")),
        }
    };
    tee();
    let stdout_text = fs::read_to_string(&out_path).unwrap_or_default();
    let stderr_raw = fs::read_to_string(&err_path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    let started_ok =
        (no_capture && coverage.is_none()) || stderr_raw.lines().any(|l| l == START_MARKER);
    let stderr_text: String = stderr_raw
        .lines()
        .filter(|l| *l != START_MARKER)
        .collect::<Vec<_>>()
        .join("\n");
    let detail = |extra: &str| {
        let mut text = String::from(extra);
        if !stdout_text.is_empty() {
            text.push_str(&format!("\nstdout:\n{}", stdout_text.trim_end()));
        }
        if !stderr_text.is_empty() {
            text.push_str(&format!("\nstderr:\n{}", stderr_text.trim_end()));
        }
        text
    };
    let Some(status) = status else {
        return Outcome::Unknown(detail(&match ran_out {
            Some(Expired::Startup) => format!(
                "did not reach the test within {} s (the process was too slow to start)",
                startup.as_secs()
            ),
            _ => format!("timed out after {} s", timeout.as_secs()),
        }));
    };
    if !started_ok {
        return Outcome::Unknown(detail(
            "harness error: the process ended before the test started (a global initializer failed?)",
        ));
    }
    let aborted = is_abort(&status);
    match &test.expect {
        Expect::Pass => {
            if status.success() {
                Outcome::Ok
            } else {
                Outcome::Fail(detail("the test terminated but expected to pass"))
            }
        }
        Expect::Abort(message) => {
            if status.success() {
                return Outcome::Fail(detail(&format!(
                    "expected an abort containing \"{message}\" but the test returned normally"
                )));
            }
            if !aborted {
                return Outcome::Fail(detail(&format!(
                    "expected the abort status of the platform, got {:?}",
                    status.code()
                )));
            }
            let matched = stderr_text
                .lines()
                .filter_map(|l| l.strip_prefix("typednative: "))
                .any(|rest| rest.contains(message.as_str()));
            if matched {
                Outcome::Ok
            } else {
                Outcome::Fail(detail(&format!(
                    "expected an abort message containing \"{message}\""
                )))
            }
        }
    }
}

#[cfg(unix)]
fn is_abort(status: &std::process::ExitStatus) -> bool {
    use std::os::unix::process::ExitStatusExt;
    status.signal() == Some(6)
}

#[cfg(not(unix))]
fn is_abort(status: &std::process::ExitStatus) -> bool {
    status.code() == ABORT_CODE
}

fn expect_text(expect: &Expect) -> String {
    match expect {
        Expect::Pass => "pass".to_string(),
        Expect::Abort(message) => format!("abort \"{message}\""),
    }
}

/// Runs the selected tests of a built binary, prints one line each and returns the counts.
fn execute(
    exe: &Path,
    work: &Path,
    package_root: &Path,
    chosen: &[(usize, NativeTest)],
    opts: &Options,
) -> Result<Counts, ()> {
    let map = if opts.test.coverage.is_some() {
        match fs::read_to_string(crate::native_artifact::map_path(exe))
            .map_err(|e| e.to_string())
            .and_then(|text| codegen_llvm::CoverageMap::decode(&text))
        {
            Ok(map) => Some(map),
            Err(error) => {
                eprintln!("error: coverage map: {error}");
                return Err(());
            }
        }
    } else {
        None
    };
    let timeout = Duration::from_secs(
        opts.test
            .timeout
            .or_else(|| {
                std::env::var("TN_TEST_TIMEOUT")
                    .ok()
                    .and_then(|v| v.parse().ok())
            })
            .or(opts.test.manifest_timeout)
            .unwrap_or(60),
    );
    apply_jobs(opts);
    let results = par::par_map(chosen, |_, (index, test)| {
        let outcome = run_one(
            exe,
            work,
            package_root,
            *index,
            test,
            Limits {
                timeout,
                startup: STARTUP_LIMIT,
            },
            TestOutput {
                no_capture: opts.test.no_capture,
                coverage: map.as_ref(),
            },
        );
        (test.display.clone(), test.file.clone(), test.line, outcome)
    });
    let mut counts = Counts {
        passed: 0,
        failed: 0,
    };
    for (display, file, line, outcome) in &results {
        match outcome {
            Outcome::Ok => {
                counts.passed += 1;
                println!("ok {display}");
            }
            Outcome::Fail(reason) | Outcome::Unknown(reason) => {
                counts.failed += 1;
                println!("FAIL {display} ({file}:{line})");
                for l in reason.lines() {
                    println!("    {l}");
                }
            }
        }
    }
    if let (Some(map), Some(report)) = (&map, &opts.test.coverage) {
        if results
            .iter()
            .any(|(_, _, _, result)| matches!(result, Outcome::Unknown(_)))
        {
            eprintln!("error: coverage unavailable for incomplete test execution");
            return Err(());
        }
        let logs = chosen
            .iter()
            .map(|(index, _)| work.join(format!("t{index}/coverage.log")))
            .collect::<Vec<_>>();
        if let Err(error) = crate::native_artifact::coverage_report(map, &logs, Path::new(report)) {
            eprintln!("error: {error}");
            return Err(());
        }
    }
    Ok(counts)
}

// ---------------------------------------------------------------------------
// Package mode (Phase 44 section 25 items 1-2): the native tests of every module of a package.
// ---------------------------------------------------------------------------

/// How many tests of a run passed and failed.
pub struct Counts {
    pub passed: usize,
    pub failed: usize,
}

struct ModuleTests {
    /// Where the module lives in the staged copy, relative to the package root. It is `file`'s
    /// own place for a module under the module root, and under the staging directory for a test
    /// module outside it (Phase 44 rev 33).
    staged: PathBuf,
    /// The module path relative to the directory the harness lives in (`sub.mod`).
    module: Vec<String>,
    text: String,
    scan: Scan,
}

fn collect_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if name == "target" || name.starts_with('.') {
                continue;
            }
            collect_sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "tn") {
            out.push(path);
        }
    }
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if path.is_dir() {
            if name == "target" || name.starts_with('.') {
                continue;
            }
            copy_tree(&path, &to.join(&name))?;
        } else {
            fs::copy(&path, to.join(&name))?;
        }
    }
    Ok(())
}

/// A module file in test mode: the test functions are exported, so the generated root can call
/// them (a test is private to its module for the user, never for the harness).
fn export_tests(text: &str, scan: &Scan) -> String {
    let mut positions: Vec<usize> = scan.tests.iter().map(|t| t.export_at).collect();
    positions.sort_unstable_by(|a, b| b.cmp(a));
    let mut out = text.to_string();
    for at in positions {
        out.insert_str(at, "export ");
    }
    out
}

/// The generated root of a package's test binary: it imports every module that carries tests and
/// dispatches on `TN_TEST_INDEX` in the order the tests were discovered.
fn package_harness(modules: &[ModuleTests]) -> String {
    let mut out = String::new();
    for (i, m) in modules.iter().enumerate() {
        out.push_str(&format!("import {} as tn_test_m{i};\n", m.module.join(".")));
    }
    let calls: Vec<(&NativeTest, String)> = modules
        .iter()
        .enumerate()
        .flat_map(|(i, m)| {
            m.scan
                .tests
                .iter()
                .map(move |test| (test, format!("tn_test_m{i}.{}", test.function)))
        })
        .collect();
    if calls.iter().any(|(test, _)| !test.params.is_empty()) {
        out.push_str(TEST_IMPORTS);
    }
    out.push_str("\nextern(native) function tn_test_index(): i64;\n");
    out.push_str("extern(native) function tn_test_start(): void;\n\n");
    if calls.iter().any(|(test, _)| !test.params.is_empty()) {
        out.push_str("trusted function main(): void {\n");
    } else {
        out.push_str("function main(): void {\n");
    }
    out.push_str("    let selected = tn_test_index();\n");
    out.push_str(&dispatcher_body(&calls));
    out.push_str("}\n");
    out
}

/// The `tests` block of the manifest of the package at `root` (defaults when it declares none).
fn package_test_settings(root: &Path) -> Result<pkg::PackageTests, u8> {
    let mut sm = span::SourceMap::new();
    let anchor = root.join("__tn_test_anchor.tn");
    let resolution = pkg::resolve(&mut sm, &anchor.display().to_string(), false);
    if !resolution.diagnostics.is_empty() {
        eprint!("{}", diag::render_human(&resolution.diagnostics, &sm));
        return Err(1);
    }
    if resolution.graph.is_synthetic() {
        return Ok(pkg::PackageTests::default());
    }
    let owner = resolution
        .graph
        .package_for_path(root)
        .unwrap_or_else(|| resolution.graph.root());
    Ok(resolution.graph.get(owner).metadata.tests.clone())
}

/// Whether `dir` is a package root (it carries a manifest).
pub fn is_package_dir(dir: &Path) -> bool {
    dir.join("package.tn.json").is_file()
}

/// Runs the native tests of the package at `dir`. `Ok(None)` means the package has none.
pub fn run_package(dir: &Path, opts: &Options) -> Result<Option<Counts>, u8> {
    let root = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let settings = package_test_settings(&root)?;
    let mut opts = opts.clone();
    opts.test.manifest_timeout = settings.timeout;
    opts.test.manifest_jobs = match (settings.test_mode, settings.max_threads) {
        (Some(pkg::TestMode::Sequential), _) => Some(1),
        (_, Some(n)) => Some(n),
        _ => None,
    };
    let opts = &opts;
    // Phase 44 rev 33: the module root is always the package's own (`src`, else the root), so every
    // test module imports the package's modules. `root_dir` only says where test modules are
    // looked for.
    let base = if root.join("src").is_dir() {
        root.join("src")
    } else {
        root.clone()
    };
    let scan_dir = match &settings.root_dir {
        Some(relative) => {
            let chosen = root.join(relative);
            if !chosen.is_dir() {
                eprintln!(
                    "error: `tests.root_dir` `{relative}` of package.tn.json is not a directory of the package"
                );
                return Err(2);
            }
            fs::canonicalize(&chosen).unwrap_or(chosen)
        }
        None => base.clone(),
    };
    // A test module outside the module root is staged under a directory named after the last
    // component of the scanned directory (`__root` for the package root itself).
    let stage_name = if scan_dir == root {
        "__root".to_string()
    } else {
        scan_dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "tests".to_string())
    };
    let mut files = Vec::new();
    collect_sources(&scan_dir, &mut files);
    let scanned_files = files.clone();
    let mut staged_outside = false;

    let mut session = Session::new();
    let mut modules: Vec<ModuleTests> = Vec::new();
    let mut diagnostics = Vec::new();
    for file in files {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        if !may_have_native_tests(&text) {
            continue;
        }
        let shown = file
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .to_string();
        let src = session.sm.add(shown, text.clone());
        let (module, staged): (Vec<String>, PathBuf) = if let Ok(rel) = file.strip_prefix(&base) {
            let module = rel
                .with_extension("")
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            (
                module,
                file.strip_prefix(&root).unwrap_or(&file).to_path_buf(),
            )
        } else {
            staged_outside = true;
            let rel = file.strip_prefix(&scan_dir).unwrap_or(&file);
            let mut module = vec![stage_name.clone()];
            module.extend(
                rel.with_extension("")
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned()),
            );
            let staged = base
                .strip_prefix(&root)
                .unwrap_or(Path::new(""))
                .join(&stage_name)
                .join(rel);
            (module, staged)
        };
        let scanned = scan(&session.sm, src, &module.join("::"));
        diagnostics.extend(scanned.diagnostics.iter().cloned());
        if !scanned.tests.is_empty() {
            modules.push(ModuleTests {
                staged,
                module,
                text,
                scan: scanned,
            });
        }
    }
    if !diagnostics.is_empty() {
        eprint!("{}", diag::render_human(&diagnostics, &session.sm));
        println!("0 passed, {} failed", diagnostics.len());
        return Err(1);
    }
    if modules.is_empty() {
        return Ok(None);
    }
    if staged_outside
        && (base.join(&stage_name).exists() || base.join(format!("{stage_name}.tn")).exists())
    {
        eprintln!(
            "error: the test modules of `tests.root_dir` would be staged as `{stage_name}`, which a module of the package already uses"
        );
        return Err(2);
    }

    // Global indices follow discovery order; the filters pick a subset.
    let mut flat: Vec<(usize, NativeTest)> = Vec::new();
    for m in &modules {
        for test in &m.scan.tests {
            flat.push((flat.len(), test.clone()));
        }
    }
    let chosen: Vec<(usize, NativeTest)> = flat
        .iter()
        .filter(|(_, t)| selected(opts, t))
        .cloned()
        .collect();
    if opts.test.list {
        for (_, test) in &chosen {
            println!(
                "{} [{}] {}:{}",
                test.display,
                expect_text(&test.expect),
                test.file,
                test.line
            );
        }
        return Ok(Some(Counts {
            passed: 0,
            failed: 0,
        }));
    }

    // The package is copied next to itself (so a relative path dependency still resolves), the
    // module files get their tests exported and the generated root is added.
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let scratch_parent = root
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(std::env::temp_dir);
    let scratch = scratch_parent.join(format!(".tn-native-{}-{}", std::process::id(), name));
    let _ = fs::remove_dir_all(&scratch);
    if let Err(error) = copy_tree(&root, &scratch) {
        eprintln!("error: cannot stage the package for test mode: {error}");
        let _ = fs::remove_dir_all(&scratch);
        return Err(2);
    }
    let scratch_base = scratch.join(base.strip_prefix(&root).unwrap_or(Path::new("")));
    for m in &modules {
        let target = scratch.join(&m.staged);
        if let Some(parent) = target.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Err(error) = fs::write(&target, export_tests(&m.text, &m.scan)) {
            eprintln!("error: cannot rewrite `{}`: {error}", target.display());
            let _ = fs::remove_dir_all(&scratch);
            return Err(2);
        }
    }
    // The modules outside the module root that carry no test (helpers) are staged too, so the
    // test modules can import them.
    for file in &scanned_files {
        if file.strip_prefix(&base).is_ok() {
            continue;
        }
        let rel = file.strip_prefix(&scan_dir).unwrap_or(file);
        let target = scratch_base.join(&stage_name).join(rel);
        if !target.exists() {
            if let Some(parent) = target.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::copy(file, &target);
        }
    }
    let harness_path = scratch_base.join("__tn_native_main.tn");
    let harness = package_harness(&modules);
    let _ = fs::write(&harness_path, &harness);

    let work = std::env::temp_dir().join(format!("tn-native-tests-{}", std::process::id()));
    let _ = fs::create_dir_all(&work);
    let exe = work.join(if cfg!(windows) { "tests.exe" } else { "tests" });
    let mut build_session = Session::new();
    let path = harness_path.to_string_lossy().into_owned();
    let built = build_session.sm.add(path.clone(), harness);
    let mut build_opts = opts.clone();
    build_opts.command = crate::cli::Command::Build;
    build_opts.keep_native_tests = true;
    build_opts.input = Some(path);
    build_opts.output = Some(exe.to_string_lossy().into_owned());
    crate::pipeline::run(&mut build_session, built, &build_opts);
    let build_diagnostics = build_session.handler.diagnostics();
    let failed_build = build_diagnostics
        .iter()
        .any(|d| d.level == diag::Level::Error);
    if failed_build {
        eprint!(
            "{}",
            diag::render_human(&build_diagnostics, &build_session.sm)
        );
    }
    let _ = fs::remove_dir_all(&scratch);
    if failed_build {
        let _ = fs::remove_dir_all(&work);
        return Err(1);
    }
    if opts.test.no_run {
        println!("{} tests built", flat.len());
        let _ = fs::remove_dir_all(&work);
        return Ok(Some(Counts {
            passed: 0,
            failed: 0,
        }));
    }
    let counts = execute(&exe, &work, &root, &chosen, opts).map_err(|()| 2)?;
    let _ = fs::remove_dir_all(&work);
    Ok(Some(counts))
}

#[cfg(test)]
mod clock_tests {
    use super::{expired, Expired};
    use std::time::Duration;

    const STARTUP: Duration = Duration::from_secs(60);
    const TIMEOUT: Duration = Duration::from_secs(2);

    fn s(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn a_slow_start_is_not_charged_to_the_test() {
        // 10 s after `spawn` the child has not written its marker: it is starting, not running long.
        assert_eq!(expired(s(10), None, STARTUP, TIMEOUT), None);
    }

    #[test]
    fn the_start_up_limit_ends_a_child_that_never_reaches_its_marker() {
        assert_eq!(
            expired(Duration::from_millis(60_001), None, STARTUP, TIMEOUT),
            Some(Expired::Startup)
        );
    }

    #[test]
    fn the_test_clock_runs_from_the_marker() {
        // The marker came at 10 s; at 11 s the test has run 1 s of its 2 s.
        assert_eq!(expired(s(11), Some(s(10)), STARTUP, TIMEOUT), None);
        assert_eq!(
            expired(Duration::from_millis(12_001), Some(s(10)), STARTUP, TIMEOUT),
            Some(Expired::Test)
        );
    }

    #[test]
    fn an_immediate_marker_behaves_like_the_old_spawn_clock() {
        assert_eq!(expired(s(2), Some(Duration::ZERO), STARTUP, TIMEOUT), None);
        assert_eq!(
            expired(
                Duration::from_millis(2_001),
                Some(Duration::ZERO),
                STARTUP,
                TIMEOUT
            ),
            Some(Expired::Test)
        );
    }
}
