//! Phase 44 increment 4: typed `build.tn` analysis.
//!
//! A package root may contain an optional `build.tn` (design §28–§32). It is
//! ordinary TypedNative parsed with the ordinary parser; its
//! `export function build(write b: build.Context)` entry point is evaluated at
//! **analysis** time to construct a per-package [`CustomTarget`] set that the
//! shared [`crate::buildgraph`] IR lowers alongside the default convention
//! (design §32, §79).
//!
//! Evaluation is deliberately restricted: it is not a general interpreter and
//! never executes build actions, reads the filesystem, or runs user code
//! (design §2.3, §90). It supports a straight-line sequence of builder calls
//! (`b.executable`/`b.library`/`b.dependency`/`b.source`,
//! `target.namespace`/`target.namespace_path`, `dep.namespace`) with `let`
//! bindings; anything else is rejected with **E4432** rather than silently
//! misbehaving. See `docs/plans/phase-44-build-packages.md` §16 for the frozen
//! surface and its restrictions.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use ast::{
    BinOp, Block, Crate, Expr, ExprKind, FnDecl, Item, Literal, Stmt, StmtKind, TypeRef,
    TypeRefKind, UnOp,
};
use diag::Diagnostic;
use span::{BytePos, SourceMap, Span};
use symbol::{sym, Symbol};

use crate::actions::{
    ActionArg, ActionInput, DeclaredAction, ExecutionConstraint, ToolRef, UNDECLARED_ENV_INPUT,
    UNDECLARED_FS_INPUT,
};
use crate::buildgraph::{
    CustomNamespaceRoot, CustomRootProvider, CustomScope, CustomTarget, NamespaceRootProvider,
    TargetKind,
};
use crate::target_facts::{FactValue, TargetFacts};
use pkg::graph::{PackageData, PackageGraph, PackageId};
use pkg::manifest::{DependencyClass, PackageDependency};

/// A malformed or unsupported `build.tn` (Phase 44 §16). This code is added to
/// the frozen E44xx table by increment 4.
pub(crate) const INVALID_BUILD_TN: &str = "E4432";
const BUILD_DEPENDENCY_UNAVAILABLE: &str = "E4410";
const BUILD_IMPORTS_TARGET: &str = "E4411";
const UNDECLARED_PACKAGE: &str = "E4412";
/// Phase 44 §20.2 item 5: a declared C path that does not exist.
pub const C_PATH_MISSING: &str = "E4435";
/// Phase 44 §20.2 item 2: a file given to a directory operation (or the
/// reverse), or a source that is not `.c`.
pub const C_PATH_WRONG_KIND: &str = "E4436";
/// Phase 44 §26 item 2: an invalid `scope_path` name (empty, with whitespace or a separator,
/// repeated in one target, or the reserved `project`).
pub const SCOPE_NAME_INVALID: &str = "E4440";
/// Phase 44 §27 item 2: an `install_dir` that equals, contains or lies inside a scope directory.
pub const INSTALL_OVERLAPS_SCOPE: &str = "E4442";
/// Phase 44 §20.2 item 5: `exclude_source` of a path the expansion did not
/// produce.
pub const C_EXCLUDE_UNKNOWN: &str = "W4435";
/// Phase 44 §7 / design §6.5: a target fact was compared with a string the
/// compiler does not recognize as a value of that fact. A warning, never an
/// error, so `"ps5"` and future targets keep working while `"windwos"` is
/// reported.
pub const UNKNOWN_FACT_VALUE: &str = "W4436";
/// Phase 44 §20.1: a `link_c_*` call given the wrong kind of C
/// library.
pub const C_WRONG_LIBRARY_KIND: &str = "E4438";
/// Phase 44 §20.2: a declared path leaves the package - lexically in the
/// evaluator, or through a symbolic link at expansion time.
pub const ROOT_ESCAPES_PACKAGE: &str = "E4414";
const HOST_TARGET_MISUSE: &str = "E4427";

/// The optional typed build configuration file at a package root (design §28).
pub const BUILD_FILE: &str = "build.tn";

/// The build analysis result: custom targets and declared actions per package
/// plus diagnostics.
#[derive(Default)]
pub struct BuildAnalysis {
    pub custom: HashMap<PackageId, Vec<CustomTarget>>,
    /// The `b.c` declarations per package, unexpanded (§20.1, §20.3).
    pub c_libraries: HashMap<PackageId, Vec<CPlan>>,
    pub actions: HashMap<PackageId, Vec<DeclaredAction>>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Evaluates every package's `build.tn`, if present, into custom targets and
/// declared actions. The result is deterministic: packages are visited in
/// [`PackageGraph`] order.
///
/// `facts` are the configured target's facts (Phase 44 §20.6): the evaluator
/// folds `if` conditions on them, so the graph depends on the target.
pub fn analyze(packages: &PackageGraph, sm: &mut SourceMap, facts: &TargetFacts) -> BuildAnalysis {
    analyze_with_fs(packages, sm, facts, &pkg::fs::Host)
}

/// Analyze supplied build files without executing user code or build actions.
pub fn analyze_with_fs(
    packages: &PackageGraph,
    sm: &mut SourceMap,
    facts: &TargetFacts,
    fs: &dyn pkg::fs::FileSystem,
) -> BuildAnalysis {
    let mut analysis = BuildAnalysis::default();
    for package in packages.iter() {
        let path = package.root.join(BUILD_FILE);
        if !fs.is_regular_file(&path) {
            continue;
        }
        let (targets, actions, c_libraries, diagnostics) =
            analyze_package(package, sm, &path, facts, fs);
        analysis.custom.insert(package.id, targets);
        analysis.c_libraries.insert(package.id, c_libraries);
        analysis.actions.insert(package.id, actions);
        analysis.diagnostics.extend(diagnostics);
    }
    analysis
}

fn analyze_package(
    package: &PackageData,
    sm: &mut SourceMap,
    path: &Path,
    facts: &TargetFacts,
    fs: &dyn pkg::fs::FileSystem,
) -> (
    Vec<CustomTarget>,
    Vec<DeclaredAction>,
    Vec<CPlan>,
    Vec<Diagnostic>,
) {
    let text = match fs.read_to_string(path) {
        Ok(text) => text,
        Err(error) => {
            return (
                Vec::new(),
                Vec::new(),
                Vec::new(),
                vec![Diagnostic::error(
                    INVALID_BUILD_TN,
                    format!("cannot read `{}`: {error}", path.display()),
                )],
            );
        }
    };
    let src = sm.add(path.to_string_lossy().into_owned(), text);
    let parsed = parser::parse(sm, src);
    let mut diagnostics = parsed.errors;
    if !diagnostics.is_empty() {
        return (Vec::new(), Vec::new(), Vec::new(), diagnostics);
    }

    check_imports(package, &parsed.ast, &mut diagnostics);
    let file_span = Span::new(src, BytePos(0), BytePos(0));
    let Some(function) = find_build_fn(&parsed.ast, file_span, &mut diagnostics) else {
        return (Vec::new(), Vec::new(), Vec::new(), diagnostics);
    };
    let Some(param) = check_signature(function, &mut diagnostics) else {
        return (Vec::new(), Vec::new(), Vec::new(), diagnostics);
    };

    let mut env = HashMap::new();
    env.insert(param, Value::Context);
    let mut evaluator = Evaluator {
        package,
        facts: facts.clone(),
        targets: Vec::new(),
        actions: Vec::new(),
        c_libraries: Vec::new(),
        diagnostics,
        env,
    };
    evaluator.eval_block(&function.body);
    evaluator.require_typednative_hosts();
    (
        std::mem::take(&mut evaluator.targets),
        std::mem::take(&mut evaluator.actions),
        std::mem::take(&mut evaluator.c_libraries),
        std::mem::take(&mut evaluator.diagnostics),
    )
}

/// `export function build(write b: build.Context): void { ... }`, unwrapped
/// from its `export` item. A missing, unexported, or duplicated `build` entry
/// point is **E4432**.
fn find_build_fn<'a>(
    krate: &'a Crate,
    file_span: Span,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<&'a FnDecl> {
    let mut found: Option<&FnDecl> = None;
    for item in &krate.items {
        let Item::Export(decl) = item else {
            continue;
        };
        let Item::Fn(function) = decl.item.as_ref() else {
            continue;
        };
        if function.name.as_ref() != "build" {
            continue;
        }
        if found.is_some() {
            diagnostics.push(
                invalid(function.span, "duplicate `build` entry point in build.tn")
                    .with_primary(function.span, "second `build` entry point")
                    .with_note(Diagnostic::note("exactly one is required")),
            );
            return None;
        }
        found = Some(function);
    }
    if found.is_none() {
        diagnostics.push(
            Diagnostic::error(
                INVALID_BUILD_TN,
                "build.tn must define `export function build(b: build.Context)`",
            )
            .with_primary(file_span, "expected the `build` entry point")
            .with_note(Diagnostic::note("add the `build` entry point")),
        );
    }
    found
}

/// The entry point takes exactly one `build.Context` parameter. The owner of
/// the function stays free to declare other, unevaluated helpers.
fn check_signature(function: &FnDecl, diagnostics: &mut Vec<Diagnostic>) -> Option<Symbol> {
    if function.params.len() != 1 {
        diagnostics.push(
            invalid(
                function.span,
                "`build` must take exactly one `build.Context` parameter",
            )
            .with_primary(function.span, "invalid `build` signature"),
        );
        return None;
    }
    let param = &function.params[0];
    if !is_context_type(&param.ty) {
        diagnostics.push(
            invalid(
                param.span,
                format!(
                    "`build` parameter `{}` must have type `build.Context`",
                    param.name
                ),
            )
            .with_primary(param.span, "expected `build.Context`"),
        );
        return None;
    }
    Some(param.name.clone())
}

/// Accepts `Context`, `build.Context`, or `std.build.Context`.
fn is_context_type(ty: &TypeRef) -> bool {
    let TypeRefKind::Path { segments } = &ty.kind else {
        return false;
    };
    match segments.as_slice() {
        [name] => name.name.as_ref() == "Context",
        [module, name] => module.name.as_ref() == "build" && name.name.as_ref() == "Context",
        [root, module, name] => {
            root.name.as_ref() == "std"
                && module.name.as_ref() == "build"
                && name.name.as_ref() == "Context"
        }
        _ => false,
    }
}

/// `build.tn` sees only declared build dependencies and the `std.build`
/// surface (design §29, invariant "build.tn sees only declared build
/// dependencies"). Imports of normal target dependencies are **E4411**;
/// undeclared packages are **E4412**; declared build dependencies are not
/// evaluable in this increment (**E4410**).
fn check_imports(package: &PackageData, krate: &Crate, diagnostics: &mut Vec<Diagnostic>) {
    for item in &krate.items {
        let Item::Import(decl) = item else {
            continue;
        };
        let segments: Vec<&str> = decl.path.iter().map(|segment| segment.as_ref()).collect();
        if segments == ["std", "build"] {
            continue;
        }
        let Some(first) = decl.path.first() else {
            continue;
        };
        let declared = package
            .dependencies
            .iter()
            .find(|dependency| &dependency.local_name == first);
        match declared {
            Some(dependency) => match dependency.class {
                DependencyClass::Build => diagnostics.push(
                    Diagnostic::error(
                        BUILD_DEPENDENCY_UNAVAILABLE,
                        format!(
                            "build dependency `{}` cannot be evaluated at analysis time",
                            dependency.local_name
                        ),
                    )
                    .with_primary(
                        decl.span,
                        "invoking build dependencies is deferred; only `std.build` is available",
                    ),
                ),
                DependencyClass::Normal | DependencyClass::Dev => diagnostics.push(
                    Diagnostic::error(
                        BUILD_IMPORTS_TARGET,
                        format!(
                            "build.tn cannot import target dependency `{}`",
                            dependency.local_name
                        ),
                    )
                    .with_primary(decl.span, "target dependencies are not visible to build.tn")
                    .with_note(Diagnostic::note(
                        "declare it under `buildDependencies` only if the builder needs it",
                    )),
                ),
            },
            None => diagnostics.push(
                Diagnostic::error(
                    UNDECLARED_PACKAGE,
                    format!(
                        "build.tn imports undeclared package `{}`",
                        decl.path
                            .first()
                            .map(|segment| segment.as_ref())
                            .unwrap_or("<error>")
                    ),
                )
                .with_primary(decl.span, "not a declared dependency")
                .with_note(Diagnostic::note(
                    "declare it in `buildDependencies` to make it visible",
                )),
            ),
        }
    }
}

/// Phase 44 §20.1: the kind an artifact's name states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CLibraryKind {
    Static,
    Shared,
    ObjectSet,
    Executable,
    PrebuiltStatic,
    PrebuiltShared,
    System,
}

impl CLibraryKind {
    pub fn as_str(self) -> &'static str {
        match self {
            CLibraryKind::Static => "static-library",
            CLibraryKind::Shared => "shared-library",
            CLibraryKind::ObjectSet => "object-set",
            CLibraryKind::Executable => "c-executable",
            CLibraryKind::PrebuiltStatic => "prebuilt-static-library",
            CLibraryKind::PrebuiltShared => "prebuilt-shared-library",
            CLibraryKind::System => "system-library",
        }
    }

    /// Whether the artifact compiles C sources (the `add_source_*` family).
    pub fn compiles_sources(self) -> bool {
        matches!(
            self,
            CLibraryKind::Static
                | CLibraryKind::Shared
                | CLibraryKind::ObjectSet
                | CLibraryKind::Executable
        )
    }
}

/// One recorded C source path (Phase 44 §20.2). The evaluator records it and
/// never touches the file system; the stage that freezes the graph expands it
/// (§20.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CSourceEntry {
    /// One `.c` file.
    File(PathBuf),
    /// The `.c` files directly inside a directory.
    Directory(PathBuf),
    /// The `.c` files of a directory and its subdirectories.
    Tree(PathBuf),
}

/// A `b.c` declaration, as `build.tn` recorded it.
#[derive(Clone, Debug)]
pub struct CPlan {
    /// Where `build.tn` declared it: the anchor of every diagnostic the
    /// expansion reports (§20.3).
    pub span: Span,
    pub name: String,
    pub kind: CLibraryKind,
    /// `prebuilt_*`: the archive or shared library to link as given.
    pub prebuilt: Option<PathBuf>,
    pub sources: Vec<CSourceEntry>,
    pub excluded: Vec<PathBuf>,
    pub includes: Vec<PathBuf>,
    pub defines: Vec<(String, Option<String>)>,
    pub standard: Option<String>,
    pub headers: Vec<PathBuf>,
    /// `link_typednative_library` (§20.5 item 4): the index of the
    /// TypedNative library target in `Evaluator::targets` this C host links.
    pub typednative: Option<usize>,
    /// `link_c_*` on a `b.c.executable` (rev 24): indices into
    /// `Evaluator::c_libraries`, in call order. The host links them after its
    /// TypedNative import library.
    pub links: Vec<usize>,
}

/// One evaluated builder value. Values flow only between builder calls; there
/// are no user-visible values (design §32, "build.tn constructs a graph").
#[derive(Clone)]
enum Value {
    Context,
    Str(String),
    /// `b.c`, the group every C declaration belongs to (§20.1).
    Toolchain,
    /// A declared `b.c.*` artifact: its index in `Evaluator::c_libraries`.
    CLibrary(usize),
    /// `export_header(...)`: a header handle, not a builder.
    CHeader,
    Source(PathBuf),
    Dependency {
        package: PackageId,
    },
    Namespace(NamespacePlan),
    Target(usize),
    BuildDependency {
        package: PackageId,
    },
    Tool(ToolRef),
    Input(ActionInput),
    /// A declared action handle: the index of the action in this package's
    /// declaration order (Phase 44 §18).
    Action(usize),
    /// `action.namespace()`: a generated-source provider for a target root.
    GeneratedNamespace {
        action: usize,
    },
}

#[derive(Clone)]
struct NamespacePlan {
    package: PackageId,
    source_root: PathBuf,
    relative: Option<PathBuf>,
}

struct Evaluator<'a> {
    package: &'a PackageData,
    /// The configured target's facts (Phase 44 §20.6): the only input an `if`
    /// condition may fold on besides literals.
    facts: TargetFacts,
    targets: Vec<CustomTarget>,
    actions: Vec<DeclaredAction>,
    c_libraries: Vec<CPlan>,
    diagnostics: Vec<Diagnostic>,
    env: HashMap<Symbol, Value>,
}

impl Evaluator<'_> {
    fn error(&mut self, span: Span, message: impl Into<String>) {
        self.diagnostics
            .push(invalid(span, message).with_primary(span, "unsupported build.tn"));
    }

    fn eval_block(&mut self, block: &Block) {
        for stmt in &block.stmts {
            if !self.eval_stmt(stmt) {
                break;
            }
        }
    }

    /// Returns `false` when evaluation must stop (`return`).
    fn eval_stmt(&mut self, stmt: &Stmt) -> bool {
        match &stmt.kind {
            StmtKind::Let {
                placeholder_name: name,
                init: Some(init),
                pat: None,
                ..
            } => {
                if let Some(value) = self.eval_expr(init) {
                    self.env.insert(name.clone(), value);
                }
                true
            }
            StmtKind::Let {
                placeholder_name: name,
                pat: None,
                ..
            } => {
                self.error(
                    stmt.span,
                    format!("`{name}` must be initialized in build.tn"),
                );
                true
            }
            // A destructuring `let` has no single name; build.tn evaluates only
            // named builders, so it is a usage error either way (CR-ast-03).
            StmtKind::Let { pat: Some(_), .. } => {
                self.error(
                    stmt.span,
                    "a destructuring `let` is not supported in build.tn",
                );
                true
            }
            StmtKind::Expr(expr) => {
                self.eval_expr(expr);
                true
            }
            StmtKind::Return(None) => false,
            StmtKind::Return(Some(_)) => {
                self.error(
                    stmt.span,
                    "`build` returns nothing; drop the `return` value",
                );
                false
            }
            // Phase 44 §20.6: an `if` folds on the target facts; only the
            // selected arm is evaluated, and the other one is still validated.
            StmtKind::If { cond, then, els } => {
                self.eval_if(cond, then, els.as_deref());
                true
            }
            _ => {
                self.error(
                    stmt.span,
                    "unsupported construct in build.tn; only straight-line builder calls, `let` and a folding `if` are allowed",
                );
                true
            }
        }
    }

    /// Phase 44 §20.6 item 2: an `if` whose condition folds evaluates **only**
    /// the selected arm. The other arm is still validated - the same builder
    /// surface, arity and literal types - but records nothing: its targets,
    /// actions and `let`s are discarded, so an unselected arm can never reach
    /// the graph.
    fn eval_if(&mut self, cond: &Expr, then: &Block, els: Option<&Stmt>) {
        let Some(taken) = self.eval_cond(cond) else {
            self.error(
                cond.span,
                "the condition of an `if` in build.tn must fold to a constant: literals, \
                 `target.os`/`arch`/`abi`/`pointer_bits`/`endian`, `==`, `!=`, `&&`, `||` and \
                 `!` (Phase 44 §20.6)",
            );
            // Neither arm is known to be selected; validate both.
            self.validate_block(then);
            if let Some(other) = els {
                self.validate_stmt(other);
            }
            return;
        };
        if taken {
            if let Some(other) = els {
                self.validate_stmt(other);
            }
            self.eval_scoped_block(then);
        } else {
            self.validate_block(then);
            if let Some(other) = els {
                self.eval_scoped_stmt(other);
            }
        }
    }

    /// Evaluates a selected arm with the arm's own `let` scope (§20.6 item 3).
    fn eval_scoped_block(&mut self, block: &Block) {
        let env = self.env.clone();
        self.eval_block(block);
        self.env = env;
    }

    fn eval_scoped_stmt(&mut self, stmt: &Stmt) {
        let env = self.env.clone();
        match &stmt.kind {
            StmtKind::If { cond, then, els } => self.eval_if(cond, then, els.as_deref()),
            // The parser spells `else { ... }` as an expression statement whose
            // expression is the block (Phase 44 §20.6 item 1).
            StmtKind::Expr(Expr {
                kind: ExprKind::Block(block),
                ..
            }) => self.eval_block(block),
            _ => {
                self.eval_stmt(stmt);
            }
        }
        self.env = env;
    }

    /// Validates an arm that was not selected: same diagnostics, no effect.
    fn validate_block(&mut self, block: &Block) {
        self.discard_effects(|evaluator| evaluator.eval_block(block));
    }

    fn validate_stmt(&mut self, stmt: &Stmt) {
        match &stmt.kind {
            // An `else if` chain: every arm is validated, none is selected.
            StmtKind::If { then, els, .. } => {
                self.validate_block(then);
                if let Some(other) = els {
                    self.validate_stmt(other);
                }
            }
            StmtKind::Expr(Expr {
                kind: ExprKind::Block(block),
                ..
            }) => self.validate_block(block),
            _ => self.discard_effects(|evaluator| {
                evaluator.eval_stmt(stmt);
            }),
        }
    }

    /// Runs `body` for its diagnostics only, then restores the graph and the
    /// bindings. This is what makes the unselected arm validated but inert.
    fn discard_effects(&mut self, body: impl FnOnce(&mut Self)) {
        let targets = self.targets.len();
        let actions = self.actions.len();
        let env = self.env.clone();
        body(self);
        self.targets.truncate(targets);
        self.actions.truncate(actions);
        self.env = env;
    }

    /// Folds an `if` condition (Phase 44 §20.6 item 1). `None` means the
    /// condition is not constant, which the caller reports as **E4432**.
    fn eval_cond(&mut self, expr: &Expr) -> Option<bool> {
        match &expr.kind {
            ExprKind::Literal(Literal::Bool(value)) => Some(*value),
            ExprKind::Unary {
                op: UnOp::Not,
                operand,
            } => self.eval_cond(operand).map(|value| !value),
            ExprKind::Binary { op, lhs, rhs } => match op {
                BinOp::And | BinOp::Or => {
                    // Both sides must fold: the condition is constant or it is
                    // not, and no short-circuit may hide a non-constant side.
                    let left = self.eval_cond(lhs);
                    let right = self.eval_cond(rhs);
                    match (left, right, op) {
                        (Some(left), Some(right), BinOp::And) => Some(left && right),
                        (Some(left), Some(right), BinOp::Or) => Some(left || right),
                        _ => None,
                    }
                }
                BinOp::Eq | BinOp::Ne => {
                    let (Some(left), Some(right)) =
                        (self.eval_fact_value(lhs), self.eval_fact_value(rhs))
                    else {
                        return None;
                    };
                    // design §6.5: the warning is additive - the fold below is
                    // still the plain comparison.
                    self.warn_unknown_fact_value(lhs, &left, rhs, &right);
                    match (left, right) {
                        (FactValue::Text(left), FactValue::Text(right)) => Some(match op {
                            BinOp::Eq => left == right,
                            _ => left != right,
                        }),
                        (FactValue::Int(left), FactValue::Int(right)) => Some(match op {
                            BinOp::Eq => left == right,
                            _ => left != right,
                        }),
                        (left, right) => {
                            // `build.tn` has no type checker, so a comparison
                            // between a string fact and an integer is reported
                            // here, naming both sides.
                            self.error(
                                expr.span,
                                format!(
                                    "the condition compares {} with {}; the two sides of a \
                                     folded comparison must have the same kind (Phase 44 §20.6)",
                                    fact_kind(&left),
                                    fact_kind(&right)
                                ),
                            );
                            None
                        }
                    }
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// The fact a `target.<fact>` expression names, when `target` is not a
    /// local binding (`let target = ...` stays legal and shadows the facts, so
    /// such an expression is not a fact reference).
    fn fact_reference<'e>(&self, expr: &'e Expr) -> Option<&'e str> {
        match &expr.kind {
            ExprKind::Field { base, name, .. } => match &base.kind {
                ExprKind::Path(root)
                    if root.as_ref() == "target" && !self.env.contains_key(root) =>
                {
                    Some(name.as_ref())
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// design §6.5: comparing a fact with a string the compiler does not know
    /// is **W4436**, anchored at the string. The configured target's own value
    /// always counts as known, so a triple outside the list (a console, a custom
    /// OS) does not warn on a correct comparison, while `"windwos"` does. Called
    /// from both the selected and the dry-run arm: the arm a typo hides in is
    /// usually the one this host does not take.
    fn warn_unknown_fact_value(
        &mut self,
        lhs: &Expr,
        left: &FactValue,
        rhs: &Expr,
        right: &FactValue,
    ) {
        // One side names the fact, the other is the literal. Two literals or two
        // facts are not this mistake (`eval_fact_value` yields only those two
        // shapes).
        let (fact, span, value) = match (self.fact_reference(lhs), self.fact_reference(rhs)) {
            (Some(fact), None) => (fact, rhs.span, right),
            (None, Some(fact)) => (fact, lhs.span, left),
            _ => return,
        };
        // `pointer_bits` is an integer fact, so the literal is an integer: an
        // out-of-range width is the same kind of mistake as a misspelt OS.
        let value = match value {
            FactValue::Text(text) => text.clone(),
            FactValue::Int(number) => number.to_string(),
        };
        if self.facts.recognizes(fact, &value) {
            return;
        }
        let accepted = self.facts.accepted_values(fact).join(", ");
        self.diagnostics.push(
            Diagnostic::warning(
                UNKNOWN_FACT_VALUE,
                format!(
                    "`target.{fact}` is compared with `{value}`, which is not a value the compiler \
                     recognizes for that fact; the comparison is still an ordinary string \
                     comparison (design §6.5)"
                ),
            )
            .with_primary(span, format!("not a known `target.{fact}` value"))
            .with_note(Diagnostic::note(format!(
                "recognized values for `target.{fact}`: {accepted}"
            ))),
        );
    }

    /// One side of a folded comparison: a literal or a `target.<fact>`.
    fn eval_fact_value(&mut self, expr: &Expr) -> Option<FactValue> {
        match &expr.kind {
            ExprKind::Literal(Literal::Str(text)) => Some(FactValue::Text(text.clone())),
            ExprKind::Literal(Literal::Int { raw, base }) => {
                int_literal(raw, *base).map(FactValue::Int)
            }
            ExprKind::Field { base, name, .. } => match &base.kind {
                ExprKind::Path(root) if root.as_ref() == "target" => {
                    if self.env.contains_key(root) {
                        self.error(
                            expr.span,
                            "`target` is bound locally here, so it does not name the target facts",
                        );
                        return None;
                    }
                    self.facts.fact(name.as_ref())
                }
                _ => None,
            },
            _ => None,
        }
    }

    fn eval_expr(&mut self, expr: &Expr) -> Option<Value> {
        match &expr.kind {
            ExprKind::Literal(Literal::Str(text)) => Some(Value::Str(text.clone())),
            ExprKind::Path(name) => match self.env.get(name) {
                Some(value) => Some(value.clone()),
                None => {
                    self.error(expr.span, format!("unknown build.tn binding `{name}`"));
                    None
                }
            },
            ExprKind::Call { callee, args } => self.eval_call(expr.span, callee, args),
            // Phase 44 §20.6: `target.<fact>` is the one field access a condition
            // may read. A local binding named `target` shadows it, because a
            // `let` is an ordinary name and stays legal on purpose.
            ExprKind::Field { base, name, .. } => match &base.kind {
                ExprKind::Path(root) if root.as_ref() == "target" => {
                    if self.env.contains_key(root) {
                        self.error(
                            expr.span,
                            "`target` is bound locally here, so it does not name the target facts",
                        );
                        return None;
                    }
                    match self.facts.fact(name.as_ref()) {
                        Some(FactValue::Text(text)) => Some(Value::Str(text)),
                        // A fact is a condition operand (Phase 44 §20.6 item 1);
                        // an integer one has no builder argument to reach.
                        Some(FactValue::Int(_)) => {
                            self.error(
                                expr.span,
                                "an integer target fact is only usable in an `if` condition",
                            );
                            None
                        }
                        None => {
                            self.error(
                                expr.span,
                                format!(
                                    "`target.{name}` is not a target fact; the facts are `os`, \
                                     `arch`, `abi`, `pointer_bits` and `endian`"
                                ),
                            );
                            None
                        }
                    }
                }
                // Phase 44 §20.1: `b.c` is the one field a context value has.
                _ => match self.eval_expr(base) {
                    Some(Value::Context) if name.as_ref() == "c" => Some(Value::Toolchain),
                    _ => {
                        self.error(expr.span, "unsupported expression in build.tn");
                        None
                    }
                },
            },
            _ => {
                self.error(expr.span, "unsupported expression in build.tn");
                None
            }
        }
    }

    fn eval_call(&mut self, span: Span, callee: &Expr, args: &[Expr]) -> Option<Value> {
        let ExprKind::Field { base, name, .. } = &callee.kind else {
            self.error(span, "build.tn supports only builder method calls");
            return None;
        };
        let receiver = self.eval_expr(base)?;
        let method = name.as_ref();
        match receiver {
            Value::Context => self.context_call(span, method, args),
            Value::Toolchain => self.toolchain_call(span, method, args),
            Value::CLibrary(index) => self.library_call(span, index, method, args),
            Value::CHeader => {
                self.error(
                    span,
                    format!("`{method}` is not a builder: `export_header` returns a header, not an artifact"),
                );
                None
            }
            Value::Target(index) => self.target_call(span, index, method, args),
            Value::Dependency { package } => {
                if method == "namespace" && args.is_empty() {
                    Some(Value::Namespace(NamespacePlan {
                        package,
                        source_root: PathBuf::from("src"),
                        relative: None,
                    }))
                } else {
                    self.error(
                        span,
                        format!("unsupported build.Dependency method `{method}`"),
                    );
                    None
                }
            }
            Value::BuildDependency { package } => {
                if method == "tool" {
                    let values = self.eval_args(args)?;
                    let name = self.expect_str(span, &values, "tool")?;
                    if !valid_name(&name) {
                        self.error(span, format!("invalid tool name `{name}`"));
                        return None;
                    }
                    Some(Value::Tool(ToolRef::BuildDependency {
                        package,
                        tool: name,
                    }))
                } else {
                    self.error(
                        span,
                        format!("unsupported build.BuildDependency method `{method}`"),
                    );
                    None
                }
            }
            // SPEC-GAP: phase-44 §16/§18 rev 10 — the design's builder spellings
            // are explicitly provisional (§12). This freezes `action(...).namespace()`
            // on the increment-4/5 `build.Context` surface instead of the design's
            // `build_dep.generate(...).namespace()` helper form, which stays
            // deferred. (delivery report G11.)
            Value::Action(index) => {
                if method == "namespace" && args.is_empty() {
                    Some(Value::GeneratedNamespace { action: index })
                } else {
                    self.error(span, format!("unsupported build.Action method `{method}`"));
                    None
                }
            }
            Value::GeneratedNamespace { .. } => {
                self.error(
                    span,
                    format!("`{method}` is not a builder method on a generated namespace"),
                );
                None
            }
            _ => {
                self.error(span, format!("`{method}` is not a builder method"));
                None
            }
        }
    }

    fn context_call(&mut self, span: Span, method: &str, args: &[Expr]) -> Option<Value> {
        match method {
            "source" => {
                let values = self.eval_args(args)?;
                let relative = self.expect_str(span, &values, "source")?;
                Some(Value::Source(self.relative_path(span, &relative)?))
            }
            "dependency" => {
                let values = self.eval_args(args)?;
                let name = self.expect_str(span, &values, "dependency")?;
                self.dependency_value(span, &name)
            }
            "executable" | "library" | "test" | "test_suite" => {
                let values = self.eval_args(args)?;
                if values.len() != 2 {
                    self.error(span, format!("`{method}` takes `(name, root)`"));
                    return None;
                }
                let name = self.as_str(span, &values[0])?;
                let root = self.as_source_path(span, &values[1])?;
                if !valid_name(&name) {
                    self.error(span, format!("invalid target name `{name}`"));
                    return None;
                }
                // §21 item 1: `b.test(name, root)` declares one test and
                // `b.test_suite(name, directory)` a suite; both lower to a
                // `TargetKind::Test` target, and the suite's member list is
                // expanded when the graph freezes (§20.3).
                let kind = match method {
                    "executable" => TargetKind::Executable,
                    "library" => TargetKind::Library,
                    _ => TargetKind::Test,
                };
                let index = self.targets.len();
                self.targets.push(CustomTarget {
                    name,
                    kind,
                    span,
                    suite: method == "test_suite",
                    root,
                    namespace_roots: Vec::new(),
                    link_libraries: Vec::new(),
                    abi_baseline: None,
                    scopes: Vec::new(),
                    install: None,
                });
                Some(Value::Target(index))
            }
            "env" => {
                let values = self.eval_args(args)?;
                let name = self.expect_str(span, &values, "env")?;
                if !valid_env_name(&name) {
                    self.error(span, format!("invalid environment variable name `{name}`"));
                    return None;
                }
                Some(Value::Input(ActionInput::Env(sym(&name))))
            }
            "input_file" => {
                let values = self.eval_args(args)?;
                let relative = self.expect_str(span, &values, "input_file")?;
                let path = self.relative_path(span, &relative)?;
                Some(Value::Input(ActionInput::File(path)))
            }
            "system_tool" => {
                let values = self.eval_args(args)?;
                let name = self.expect_str(span, &values, "system_tool")?;
                if !valid_name(&name) {
                    self.error(span, format!("invalid tool name `{name}`"));
                    return None;
                }
                Some(Value::Tool(ToolRef::System { name }))
            }
            "build_dependency" => {
                let values = self.eval_args(args)?;
                let name = self.expect_str(span, &values, "build_dependency")?;
                self.build_dependency_value(span, &name)
            }
            "action" => self.action_call(span, args),
            _ => {
                self.error(span, format!("unsupported build.Context method `{method}`"));
                None
            }
        }
    }

    fn target_call(
        &mut self,
        span: Span,
        index: usize,
        method: &str,
        args: &[Expr],
    ) -> Option<Value> {
        let values = self.eval_args(args)?;
        match method {
            "namespace" => {
                if values.len() != 2 {
                    self.error(span, "`namespace` takes `(name, provider)`");
                    return None;
                }
                let name = self.as_str(span, &values[0])?;
                if !valid_name(&name) {
                    self.error(span, format!("invalid namespace name `{name}`"));
                    return None;
                }
                let provider = match &values[1] {
                    Value::Namespace(plan) => CustomRootProvider::Concrete(match &plan.relative {
                        Some(relative) => NamespaceRootProvider::LocalSubtree {
                            package: plan.package,
                            source_root: plan.source_root.clone(),
                            relative: relative.clone(),
                        },
                        None => NamespaceRootProvider::LocalSourceTree {
                            package: plan.package,
                            source_root: plan.source_root.clone(),
                        },
                    }),
                    Value::GeneratedNamespace { action } => CustomRootProvider::Generated {
                        package: self.package.id,
                        action: *action,
                    },
                    _ => {
                        self.error(
                            span,
                            "`namespace` expects a dependency or generated namespace",
                        );
                        return None;
                    }
                };
                self.targets[index]
                    .namespace_roots
                    .push(CustomNamespaceRoot { name, provider });
                Some(Value::Target(index))
            }
            // Phase 44 §20.1/§20.5 item 1: a target's link inputs, in
            // call order. Nothing is linked here; the frozen graph carries the
            // list.
            "link_c_static" | "link_c_shared" | "link_c_system" => {
                let library = self.link_input(span, method, &values)?;
                self.targets[index].link_libraries.push(library);
                Some(Value::Target(index))
            }
            // Phase 44 §26: a named package directory of a program. Recorded here; the directory is
            // checked where the graph freezes.
            "scope_path" => {
                if self.targets[index].kind == TargetKind::Library {
                    self.error(
                        span,
                        "`scope_path` applies to an executable or test target, not a library",
                    );
                    return None;
                }
                if values.len() != 2 {
                    self.error(span, "`scope_path` takes `(name, relative)`");
                    return None;
                }
                let name = self.as_str(span, &values[0])?;
                let relative = self.as_str(span, &values[1])?;
                let reason = if !valid_name(&name) {
                    Some(format!("invalid scope name `{name}`"))
                } else if name == "project" {
                    Some("`project` is the implicit scope of the package root and cannot be declared".to_string())
                } else if self.targets[index]
                    .scopes
                    .iter()
                    .any(|scope| scope.name == name)
                {
                    Some(format!(
                        "the scope `{name}` was already declared for this target"
                    ))
                } else {
                    None
                };
                if let Some(reason) = reason {
                    self.diagnostics.push(
                        Diagnostic::error(SCOPE_NAME_INVALID, reason)
                            .with_primary(span, "invalid scope name"),
                    );
                    return None;
                }
                let path = self.relative_path(span, &relative)?;
                self.targets[index].scopes.push(CustomScope {
                    name,
                    relative: path,
                    span,
                });
                Some(Value::Target(index))
            }
            // Phase 44 §27: the directory `tn build` installs the executable and its scopes into.
            "install_dir" => {
                if self.targets[index].kind != TargetKind::Executable {
                    self.error(
                        span,
                        "`install_dir` applies to an executable target (Phase 44 section 27)",
                    );
                    return None;
                }
                if values.len() != 1 {
                    self.error(span, "`install_dir` takes `(relative)`");
                    return None;
                }
                if self.targets[index].install.is_some() {
                    self.error(span, "`install_dir` was already declared for this target");
                    return None;
                }
                let relative = self.as_str(span, &values[0])?;
                let path = self.relative_path(span, &relative)?;
                self.targets[index].install = Some((path, span));
                Some(Value::Target(index))
            }
            // Phase 44 §23: the baseline manifest of Phase 53 §2.29. Declared here,
            // read by the build that compares; a second call is refused.
            "abi_baseline" => {
                if self.targets[index].kind == TargetKind::Test {
                    self.error(
                        span,
                        "`abi_baseline` applies to a library or executable, not a test target",
                    );
                    return None;
                }
                if self.targets[index].abi_baseline.is_some() {
                    self.error(span, "`abi_baseline` was already declared for this target");
                    return None;
                }
                if values.len() != 1 {
                    self.error(span, "`abi_baseline` takes one path");
                    return None;
                }
                let text = self.expect_str(span, &values, "abi_baseline")?;
                let path = self.relative_path(span, &text)?;
                self.targets[index].abi_baseline = Some(path);
                Some(Value::Target(index))
            }
            "namespace_path" => {
                if values.len() != 2 {
                    self.error(span, "`namespace_path` takes `(name, relative)`");
                    return None;
                }
                let name = self.as_str(span, &values[0])?;
                let relative = self.as_str(span, &values[1])?;
                if !valid_name(&name) {
                    self.error(span, format!("invalid namespace name `{name}`"));
                    return None;
                }
                let path = self.relative_path(span, &relative)?;
                let (source_root, relative) = split_subtree(&path);
                self.targets[index]
                    .namespace_roots
                    .push(CustomNamespaceRoot {
                        name,
                        provider: CustomRootProvider::Concrete(
                            NamespaceRootProvider::LocalSubtree {
                                package: self.package.id,
                                source_root,
                                relative,
                            },
                        ),
                    });
                Some(Value::Target(index))
            }
            "link_typednative_library" | "link_typenative_library" => {
                self.error(
                    span,
                    "`link_typednative_library` belongs to a `b.c.executable`, which links a \
                     TypedNative library; a TypedNative target does not link one",
                );
                None
            }
            _ => {
                self.error(span, format!("unsupported build.Target method `{method}`"));
                None
            }
        }
    }

    /// A C executable exists to host a TypedNative library (§20.1, rev 23): C is
    /// a complement of TypedNative, not a standalone build target. Checked once
    /// the whole `build` body ran, because `link_typednative_library` may come
    /// after the declaration.
    fn require_typednative_hosts(&mut self) {
        let missing: Vec<(Span, String)> = self
            .c_libraries
            .iter()
            .filter(|plan| {
                matches!(plan.kind, CLibraryKind::Executable) && plan.typednative.is_none()
            })
            .map(|plan| (plan.span, plan.name.clone()))
            .collect();
        for (span, name) in missing {
            self.error(
                span,
                format!(
                    "the C executable `{name}` needs `link_typednative_library`: a C executable \
                     exists to host a TypedNative library, and C is a complement of TypedNative, \
                     not a standalone build target"
                ),
            );
        }
    }

    /// The `link_c_*` validation shared by a TypedNative target (§20.5 item 1)
    /// and a `b.c.executable` (rev 24). Returns the accepted C library.
    fn link_input(&mut self, span: Span, method: &str, values: &[Value]) -> Option<usize> {
        if values.len() != 1 {
            self.error(span, format!("`{method}` takes one C library"));
            return None;
        }
        let library = match &values[0] {
            Value::CLibrary(library) => *library,
            _ => {
                self.error(span, format!("`{method}` takes a `b.c` library"));
                return None;
            }
        };
        let kind = self.c_libraries[library].kind;
        let expected = match method {
            "link_c_static" => {
                matches!(kind, CLibraryKind::Static | CLibraryKind::PrebuiltStatic)
            }
            "link_c_shared" => matches!(kind, CLibraryKind::Shared | CLibraryKind::PrebuiltShared),
            _ => kind == CLibraryKind::System,
        };
        if !expected {
            self.diagnostics.push(
                Diagnostic::error(
                    C_WRONG_LIBRARY_KIND,
                    format!(
                        "`{method}` needs {}, but `{}` is {}",
                        link_expectation(method),
                        self.c_libraries[library].name,
                        kind_phrase(kind)
                    ),
                )
                .with_primary(span, "wrong library kind"),
            );
            return None;
        }
        Some(library)
    }

    /// Phase 44 §20.1: every `b.c` method **declares**; nothing is compiled at
    /// the call, and nothing here reads the file system (§16, §20.3).
    fn toolchain_call(&mut self, span: Span, method: &str, args: &[Expr]) -> Option<Value> {
        let (kind, takes_path) = match method {
            "static_library" => (CLibraryKind::Static, false),
            "shared_library" => (CLibraryKind::Shared, false),
            "object_set" => (CLibraryKind::ObjectSet, false),
            "executable" => (CLibraryKind::Executable, false),
            "prebuilt_static_library" => (CLibraryKind::PrebuiltStatic, true),
            "prebuilt_shared_library" => (CLibraryKind::PrebuiltShared, true),
            "system_library" => (CLibraryKind::System, true),
            _ => {
                self.error(
                    span,
                    format!("unsupported build.CToolchain method `{method}`"),
                );
                return None;
            }
        };
        let values = self.eval_args(args)?;
        if values.len() != 1 {
            self.error(span, format!("`b.c.{method}` takes one argument"));
            return None;
        }
        let text = self.expect_str(span, &values, method)?;
        let (name, prebuilt) = if takes_path {
            let path = self.c_path(span, &text)?;
            // A prebuilt library is named by its file; a system library keeps
            // the platform name the linker resolves (`m`, `ws2_32`).
            let name = if matches!(kind, CLibraryKind::System) {
                text.clone()
            } else {
                path.file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_else(|| text.clone())
            };
            (name, Some(path))
        } else {
            if !valid_name(&text) {
                self.error(span, format!("invalid C library name `{text}`"));
                return None;
            }
            (text, None)
        };
        let plan = CPlan {
            span,
            name,
            kind,
            prebuilt,
            sources: Vec::new(),
            excluded: Vec::new(),
            includes: Vec::new(),
            defines: Vec::new(),
            standard: None,
            headers: Vec::new(),
            typednative: None,
            links: Vec::new(),
        };
        self.c_libraries.push(plan);
        Some(Value::CLibrary(self.c_libraries.len() - 1))
    }

    /// The mutators of a declared artifact (§20.1). They record; the expansion
    /// of the paths happens when the graph freezes (§20.3).
    fn library_call(
        &mut self,
        span: Span,
        index: usize,
        method: &str,
        args: &[Expr],
    ) -> Option<Value> {
        let kind = self.c_libraries[index].kind;
        match method {
            "add_source_file" | "add_source_dir" | "add_source_tree" => {
                if !kind.compiles_sources() {
                    self.error(
                        span,
                        format!(
                            "`{method}` needs an artifact that compiles C sources, not a {}",
                            kind.as_str()
                        ),
                    );
                    return None;
                }
                let values = self.eval_args(args)?;
                if values.len() != 1 {
                    self.error(span, format!("`{method}` takes one path"));
                    return None;
                }
                let text = self.expect_str(span, &values, method)?;
                let path = self.c_path(span, &text)?;
                let entry = match method {
                    "add_source_file" => CSourceEntry::File(path),
                    "add_source_dir" => CSourceEntry::Directory(path),
                    _ => CSourceEntry::Tree(path),
                };
                self.c_libraries[index].sources.push(entry);
                Some(Value::CLibrary(index))
            }
            "exclude_source" => {
                let values = self.eval_args(args)?;
                if values.len() != 1 {
                    self.error(span, "`exclude_source` takes one path");
                    return None;
                }
                let text = self.expect_str(span, &values, "exclude_source")?;
                let path = self.c_path(span, &text)?;
                self.c_libraries[index].excluded.push(path);
                Some(Value::CLibrary(index))
            }
            "add_include_dir" => {
                let values = self.eval_args(args)?;
                if values.len() != 1 {
                    self.error(span, "`add_include_dir` takes one path");
                    return None;
                }
                let text = self.expect_str(span, &values, "add_include_dir")?;
                let path = self.c_path(span, &text)?;
                self.c_libraries[index].includes.push(path);
                Some(Value::CLibrary(index))
            }
            "add_define" => {
                let values = self.eval_args(args)?;
                if values.is_empty() || values.len() > 2 {
                    self.error(span, "`add_define` takes a name and an optional value");
                    return None;
                }
                let name = match &values[0] {
                    Value::Str(text) => text.clone(),
                    _ => {
                        self.error(span, "`add_define` takes a string name");
                        return None;
                    }
                };
                if !valid_env_name(&name) {
                    self.error(span, format!("invalid macro name `{name}`"));
                    return None;
                }
                let value = match values.get(1) {
                    None => None,
                    Some(Value::Str(text)) => Some(text.clone()),
                    Some(_) => {
                        self.error(span, "`add_define` takes a string value");
                        return None;
                    }
                };
                self.c_libraries[index].defines.push((name, value));
                Some(Value::CLibrary(index))
            }
            "set_standard" => {
                let values = self.eval_args(args)?;
                if values.len() != 1 {
                    self.error(span, "`set_standard` takes one name");
                    return None;
                }
                let text = self.expect_str(span, &values, "set_standard")?;
                // v1 compiles with clang (§20.4 item 5); the only spelling the
                // frozen surface names is `c11`.
                if text != "c11" {
                    self.error(
                        span,
                        format!("unsupported C standard `{text}`; v1 compiles with `c11`"),
                    );
                    return None;
                }
                self.c_libraries[index].standard = Some(text);
                Some(Value::CLibrary(index))
            }
            // Phase 44 rev 24: the C host declares the C libraries it links;
            // the link action places them after the TypedNative import library.
            "link_c_static" | "link_c_shared" | "link_c_system" => {
                if !matches!(kind, CLibraryKind::Executable) {
                    self.error(
                        span,
                        format!(
                            "`{method}` belongs to a `b.c.executable`, not a {}",
                            kind.as_str()
                        ),
                    );
                    return None;
                }
                let values = self.eval_args(args)?;
                let library = self.link_input(span, method, &values)?;
                self.c_libraries[index].links.push(library);
                Some(Value::CLibrary(index))
            }
            "link_typednative_library" | "link_typenative_library" => {
                if kind != CLibraryKind::Executable {
                    self.error(
                        span,
                        format!(
                            "`link_typednative_library` needs a `b.c.executable`, not a {}",
                            kind.as_str()
                        ),
                    );
                    return None;
                }
                let values = self.eval_args(args)?;
                if values.len() != 1 {
                    self.error(span, "`link_typednative_library` takes one target");
                    return None;
                }
                let target = match &values[0] {
                    Value::Target(target) => *target,
                    _ => {
                        self.error(
                            span,
                            "`link_typednative_library` takes a `b.library(name, root)` target",
                        );
                        return None;
                    }
                };
                if self.targets[target].kind != TargetKind::Library {
                    self.error(
                        span,
                        format!(
                            "`link_typednative_library` needs a library target, but `{}` is an \
                             executable",
                            self.targets[target].name
                        ),
                    );
                    return None;
                }
                if self.c_libraries[index].typednative.is_some() {
                    self.error(
                        span,
                        "this C executable already links a TypedNative library; \
                         `link_typednative_library` takes one",
                    );
                    return None;
                }
                self.c_libraries[index].typednative = Some(target);
                Some(Value::CLibrary(index))
            }
            "export_header" => {
                let values = self.eval_args(args)?;
                if values.len() != 1 {
                    self.error(span, "`export_header` takes one path");
                    return None;
                }
                let text = self.expect_str(span, &values, "export_header")?;
                let path = self.c_path(span, &text)?;
                self.c_libraries[index].headers.push(path);
                Some(Value::CHeader)
            }
            _ => {
                self.error(span, format!("unsupported C artifact method `{method}`"));
                None
            }
        }
    }

    /// A package-relative path (Phase 44 §20.2 item 1): it may not leave the
    /// package root (**E4414**). Whether it exists is checked when the graph
    /// freezes, because the evaluator reads no file system (§20.3).
    fn c_path(&mut self, span: Span, text: &str) -> Option<PathBuf> {
        let path = PathBuf::from(text);
        let mut depth = 0i32;
        let mut escapes = path.is_absolute();
        for component in path.components() {
            match component {
                Component::ParentDir => {
                    depth -= 1;
                    if depth < 0 {
                        escapes = true;
                    }
                }
                Component::Normal(_) => depth += 1,
                Component::RootDir | Component::Prefix(_) => escapes = true,
                Component::CurDir => {}
            }
        }
        if escapes || text.is_empty() {
            self.diagnostics.push(
                Diagnostic::error(
                    ROOT_ESCAPES_PACKAGE,
                    format!(
                        "`{text}` is not a package-relative path; a build.tn path may not leave                          the package root (Phase 44 §20.2)"
                    ),
                )
                .with_primary(span, "outside the package"),
            );
            return None;
        }
        Some(path)
    }

    fn eval_args(&mut self, args: &[Expr]) -> Option<Vec<Value>> {
        let mut values = Vec::with_capacity(args.len());
        for arg in args {
            values.push(self.eval_expr(arg)?);
        }
        Some(values)
    }

    fn eval_array(&mut self, expr: &Expr) -> Option<Vec<Value>> {
        let ExprKind::Array(elements) = &expr.kind else {
            self.error(expr.span, "expected an array argument");
            return None;
        };
        let mut values = Vec::with_capacity(elements.len());
        for element in elements {
            values.push(self.eval_expr(element)?);
        }
        Some(values)
    }

    /// `b.action(tool, inputs, outputs, args)` (design §40–§41). The design's
    /// struct-literal spelling is provisional, so increment 5 freezes this
    /// positional form. `inputs` declares the filesystem/env inputs the action
    /// may reference; `args` may only reference inputs that were declared and
    /// passed in (**E4421**/**E4422**).
    fn action_call(&mut self, span: Span, args: &[Expr]) -> Option<Value> {
        if args.len() != 4 {
            self.error(span, "`action` takes `(tool, inputs, outputs, args)`");
            return None;
        }
        let Some(Value::Tool(tool)) = self.eval_expr(&args[0]) else {
            self.error(
                args[0].span,
                "`action` expects a tool from `b.system_tool(...)` or `b.build_dependency(...).tool(...)`",
            );
            return None;
        };
        let inputs = self.eval_array(&args[1])?;
        let mut declared_inputs: Vec<ActionInput> = Vec::new();
        for value in &inputs {
            match value {
                Value::Input(input) => {
                    if !declared_inputs.contains(input) {
                        declared_inputs.push(input.clone());
                    }
                }
                Value::Source(_) => {
                    self.diagnostics.push(undeclared_input(
                        args[1].span,
                        UNDECLARED_FS_INPUT,
                        "`b.source(...)` is not a declared build input",
                    ));
                    return None;
                }
                Value::Str(text) if text.starts_with('$') => {
                    self.diagnostics.push(undeclared_input(
                        args[1].span,
                        UNDECLARED_ENV_INPUT,
                        format!("environment input `{text}` was not declared with `b.env(...)`"),
                    ));
                    return None;
                }
                Value::Str(text) => {
                    self.diagnostics.push(undeclared_input(
                        args[1].span,
                        UNDECLARED_FS_INPUT,
                        format!(
                            "filesystem input `{text}` was not declared with `b.input_file(...)`"
                        ),
                    ));
                    return None;
                }
                _ => {
                    self.error(
                        args[1].span,
                        "action inputs must be `b.input_file(...)` or `b.env(...)`",
                    );
                    return None;
                }
            }
        }
        let output_values = self.eval_array(&args[2])?;
        let mut outputs = Vec::new();
        for value in &output_values {
            let Value::Str(text) = value else {
                self.error(args[2].span, "action outputs must be path strings");
                return None;
            };
            let path = self.relative_path(args[2].span, text)?;
            outputs.push(path);
        }
        let arg_values = self.eval_array(&args[3])?;
        let mut declared_args = Vec::new();
        for value in &arg_values {
            match value {
                Value::Str(text) => declared_args.push(ActionArg::Literal(text.clone())),
                Value::Input(input) => {
                    if !declared_inputs.contains(input) {
                        let (code, message) = match input {
                            ActionInput::Env(name) => (
                                UNDECLARED_ENV_INPUT,
                                format!(
                                    "environment input `{name}` was not declared in this action"
                                ),
                            ),
                            ActionInput::File(path) => (
                                UNDECLARED_FS_INPUT,
                                format!(
                                    "filesystem input `{}` was not declared in this action",
                                    path.display()
                                ),
                            ),
                        };
                        self.diagnostics
                            .push(undeclared_input(args[3].span, code, message));
                        return None;
                    }
                    declared_args.push(ActionArg::Input(input.clone()));
                }
                Value::Source(_) => {
                    self.diagnostics.push(undeclared_input(
                        args[3].span,
                        UNDECLARED_FS_INPUT,
                        "`b.source(...)` is not a declared build input",
                    ));
                    return None;
                }
                _ => {
                    self.error(
                        args[3].span,
                        "action arguments must be string literals or declared inputs",
                    );
                    return None;
                }
            }
        }
        let index = self.actions.len();
        self.actions.push(DeclaredAction {
            span,
            tool,
            inputs: declared_inputs,
            outputs,
            args: declared_args,
            execution: ExecutionConstraint::Host,
            failure: None,
            observed: None,
        });
        Some(Value::Action(index))
    }

    /// Resolves a `buildDependencies` entry for `b.build_dependency(...)`.
    fn build_dependency_value(&mut self, span: Span, name: &str) -> Option<Value> {
        let local = sym(name);
        let dependency = self
            .package
            .dependencies
            .iter()
            .find(|dependency| dependency.local_name == local);
        match dependency {
            Some(dependency) => match (dependency.class, dependency.resolved) {
                (DependencyClass::Build, Some(package)) => Some(Value::BuildDependency { package }),
                (DependencyClass::Build, None) => {
                    self.diagnostics.push(
                        Diagnostic::error(
                            BUILD_DEPENDENCY_UNAVAILABLE,
                            format!("build dependency `{name}` was not resolved"),
                        )
                        .with_primary(span, "unresolved build dependency"),
                    );
                    None
                }
                (DependencyClass::Normal | DependencyClass::Dev, _) => {
                    self.diagnostics.push(
                        Diagnostic::error(
                            HOST_TARGET_MISUSE,
                            format!("`{name}` is a target dependency, not a build dependency"),
                        )
                        .with_primary(span, "build tools require a `buildDependencies` entry")
                        .with_note(Diagnostic::note(
                            "declare it under `buildDependencies` to use it as a tool",
                        )),
                    );
                    None
                }
            },
            None => {
                self.diagnostics.push(
                    Diagnostic::error(
                        UNDECLARED_PACKAGE,
                        format!("build.tn requests undeclared package `{name}`"),
                    )
                    .with_primary(span, "not a declared dependency"),
                );
                None
            }
        }
    }

    fn expect_str(&mut self, span: Span, values: &[Value], what: &str) -> Option<String> {
        if values.len() != 1 {
            self.error(span, format!("`{what}` takes one string argument"));
            return None;
        }
        self.as_str(span, &values[0])
    }

    fn as_str(&mut self, span: Span, value: &Value) -> Option<String> {
        match value {
            Value::Str(text) => Some(text.clone()),
            _ => {
                self.error(span, "expected a string literal argument");
                None
            }
        }
    }

    fn as_source_path(&mut self, span: Span, value: &Value) -> Option<PathBuf> {
        match value {
            Value::Source(path) => Some(path.clone()),
            Value::Str(text) => {
                let text = text.clone();
                self.relative_path(span, &text)
            }
            _ => {
                self.error(span, "expected `b.source(\"...\")` or a path string");
                None
            }
        }
    }

    /// Resolves a declared dependency by its local name. Only normal/dev
    /// dependencies are target-visible; a `buildDependencies` entry is
    /// HOST-only and rejected as **E4427** (design §33, §36).
    fn dependency_value(&mut self, span: Span, name: &str) -> Option<Value> {
        let local = sym(name);
        let dependency: Option<&PackageDependency> = self
            .package
            .dependencies
            .iter()
            .find(|dependency| dependency.local_name == local);
        match dependency {
            Some(dependency) => match (dependency.class, dependency.resolved) {
                (DependencyClass::Build, _) => {
                    self.diagnostics.push(
                        Diagnostic::error(
                            HOST_TARGET_MISUSE,
                            format!("`{name}` is a build dependency, not a target dependency"),
                        )
                        .with_primary(span, "build dependencies are HOST-only"),
                    );
                    None
                }
                (_, Some(package)) => Some(Value::Dependency { package }),
                (_, None) => {
                    self.diagnostics.push(
                        Diagnostic::error(
                            UNDECLARED_PACKAGE,
                            format!("dependency `{name}` was not resolved"),
                        )
                        .with_primary(span, "unresolved dependency"),
                    );
                    None
                }
            },
            None => {
                self.diagnostics.push(
                    Diagnostic::error(
                        UNDECLARED_PACKAGE,
                        format!("build.tn requests undeclared package `{name}`"),
                    )
                    .with_primary(span, "not a declared dependency"),
                );
                None
            }
        }
    }

    /// A package-relative path that does not escape the package root
    /// (**E4414**).
    fn relative_path(&mut self, span: Span, text: &str) -> Option<PathBuf> {
        if text.is_empty() {
            self.error(span, "path must not be empty");
            return None;
        }
        let path = Path::new(text);
        for component in path.components() {
            match component {
                Component::Normal(_) | Component::CurDir => {}
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    self.diagnostics.push(
                        Diagnostic::error(
                            ROOT_ESCAPES_PACKAGE,
                            format!("path `{text}` escapes the package root"),
                        )
                        .with_primary(span, "namespace roots stay inside their package"),
                    );
                    return None;
                }
            }
        }
        Some(path.to_path_buf())
    }
}

fn invalid(_span: Span, message: impl Into<String>) -> Diagnostic {
    Diagnostic::error(INVALID_BUILD_TN, message)
}

/// A declared build input (-family) that was referenced without a matching
/// `b.env`/`b.input_file` declaration.
fn undeclared_input(span: Span, code: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::error(code, message)
        .with_primary(span, "not a declared build input")
        .with_note(Diagnostic::note(
            "declare it with `b.env(...)` / `b.input_file(...)` and pass it in the action's inputs",
        ))
}

/// Splits `src/runtime/render` into `src` + `runtime/render`; a single segment
/// is rooted at `.` so the provider never carries an empty source root.
fn split_subtree(path: &Path) -> (PathBuf, PathBuf) {
    let mut components = path.components().filter_map(|component| match component {
        Component::Normal(name) => Some(name.to_os_string()),
        _ => None,
    });
    match components.next() {
        Some(first) => {
            let rest: PathBuf = components.collect();
            if rest.as_os_str().is_empty() {
                (PathBuf::from("."), PathBuf::from(first))
            } else {
                (PathBuf::from(first), rest)
            }
        }
        None => (PathBuf::from("."), PathBuf::from(".")),
    }
}

/// The kind a folded comparison reports when the two sides differ.
fn fact_kind(value: &FactValue) -> &'static str {
    match value {
        FactValue::Text(_) => "a string",
        FactValue::Int(_) => "an integer",
    }
}

/// The value of an integer literal, in its own base. `raw` carries no prefix.
fn int_literal(raw: &str, base: u32) -> Option<i64> {
    let digits: String = raw.chars().filter(|c| *c != '_').collect();
    let digits = digits
        .strip_prefix("0x")
        .or_else(|| digits.strip_prefix("0o"))
        .or_else(|| digits.strip_prefix("0b"))
        .unwrap_or(&digits);
    i64::from_str_radix(digits, base).ok()
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && !name.chars().any(char::is_whitespace) && !name.contains(['/', '\\'])
}

fn valid_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() || first == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The kind of a declared artifact with the article the message needs
/// (`an object-set`, `a c-executable`).
/// ("an object-set", "a c-executable").
pub fn kind_phrase(kind: CLibraryKind) -> String {
    let name = kind.as_str();
    let article = if name.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    };
    format!("{article} {name}")
}

/// The artifact a `link_c_*` method accepts, for the **E4438** message
/// (§20.1): the kind is explicit in the name the caller wrote.
fn link_expectation(method: &str) -> &'static str {
    match method {
        "link_c_static" => "a `b.c.static_library` or `b.c.prebuilt_static_library`",
        "link_c_shared" => "a `b.c.shared_library` or `b.c.prebuilt_shared_library`",
        _ => "a `b.c.system_library`",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use span::SourceMap;
    use std::fs;

    fn tree(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("tn_tests")
            .join("phase44_buildtn")
            .join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for (relative, text) in files {
            let path = dir.join(relative);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(&path, text).unwrap();
        }
        dir
    }

    fn analyze_tree(name: &str, files: &[(&str, &str)]) -> (BuildAnalysis, PackageGraph) {
        let dir = tree(name, files);
        let root_file = dir.join("app").join("src").join("main.tn");
        let mut sm = SourceMap::new();
        let resolution = pkg::resolve(&mut sm, &root_file.to_string_lossy(), false);
        assert!(
            resolution.diagnostics.is_empty(),
            "{:?}",
            resolution.diagnostics
        );
        let analysis = analyze(&resolution.graph, &mut sm, &TargetFacts::host());
        (analysis, resolution.graph)
    }

    const MANIFEST: &str = r#"{ "name": "app", "version": "0.1.0" }"#;

    fn build_ok(analysis: &BuildAnalysis) {
        assert!(
            analysis.diagnostics.is_empty(),
            "{:?}",
            analysis.diagnostics
        );
    }

    #[test]
    fn custom_executable_with_namespace_path() {
        let (analysis, packages) = analyze_tree(
            "custom_exec",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                (
                    "app/build.tn",
                    "import std.build;\n\
                     export function build(write b: build.Context) {\n\
                         let game = b.executable(\"game\", b.source(\"src/main.tn\"));\n\
                         game.namespace_path(\"render\", \"src/runtime/render\");\n\
                     }\n",
                ),
            ],
        );
        build_ok(&analysis);
        let targets = analysis
            .custom
            .get(&packages.root())
            .expect("custom targets");
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].name, "game");
        assert_eq!(targets[0].kind, TargetKind::Executable);
        assert_eq!(targets[0].root, PathBuf::from("src/main.tn"));
        assert_eq!(targets[0].namespace_roots.len(), 1);
        assert_eq!(targets[0].namespace_roots[0].name, "render");
        match &targets[0].namespace_roots[0].provider {
            CustomRootProvider::Concrete(NamespaceRootProvider::LocalSubtree {
                source_root,
                relative,
                ..
            }) => {
                assert_eq!(source_root, &PathBuf::from("src"));
                assert_eq!(relative, &PathBuf::from("runtime/render"));
            }
            other => panic!("expected local-subtree, got {other:?}"),
        }
    }

    #[test]
    fn custom_library_and_dependency_namespace() {
        let (analysis, packages) = analyze_tree(
            "custom_lib",
            &[
                (
                    "app/package.tn.json",
                    r#"{ "name": "app", "version": "0.1.0",
                        "dependencies": { "lib": { "path": "../lib" } } }"#,
                ),
                ("app/src/main.tn", "function main(): void {}\n"),
                (
                    "lib/package.tn.json",
                    r#"{ "name": "lib", "version": "0.1.0" }"#,
                ),
                (
                    "lib/src/lib.tn",
                    "export function value(): i32 { return 1; }\n",
                ),
                (
                    "app/build.tn",
                    "import std.build;\n\
                     export function build(write b: build.Context) {\n\
                         let lib = b.dependency(\"lib\");\n\
                         let core = b.library(\"core\", b.source(\"src\"));\n\
                         core.namespace(\"lib\", lib.namespace());\n\
                     }\n",
                ),
            ],
        );
        build_ok(&analysis);
        let targets = analysis
            .custom
            .get(&packages.root())
            .expect("custom targets");
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].kind, TargetKind::Library);
        assert_eq!(targets[0].namespace_roots.len(), 1);
        match &targets[0].namespace_roots[0].provider {
            CustomRootProvider::Concrete(NamespaceRootProvider::LocalSourceTree {
                package,
                source_root,
            }) => {
                assert_eq!(*package, PackageId(1));
                assert_eq!(source_root, &PathBuf::from("src"));
            }
            other => panic!("expected local-source-tree, got {other:?}"),
        }
    }

    #[test]
    fn unsupported_construct_reports_e4432() {
        let (analysis, _) = analyze_tree(
            "unsupported",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                (
                    "app/build.tn",
                    "import std.build;\n\
                     export function build(write b: build.Context) {\n\
                         while (false) { let t = b.library(\"core\", b.source(\"src\")); }\n\
                     }\n",
                ),
            ],
        );
        assert!(
            has(&analysis, INVALID_BUILD_TN),
            "{:?}",
            analysis.diagnostics
        );
    }

    #[test]
    fn malformed_signature_reports_e4432() {
        let (analysis, _) = analyze_tree(
            "bad_signature",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                (
                    "app/build.tn",
                    "import std.build;\n\
                     export function build(b: i32) {\n\
                     }\n",
                ),
            ],
        );
        assert!(
            has(&analysis, INVALID_BUILD_TN),
            "{:?}",
            analysis.diagnostics
        );
    }

    #[test]
    fn missing_build_entry_point_reports_e4432() {
        let (analysis, _) = analyze_tree(
            "no_entry",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                (
                    "app/build.tn",
                    "import std.build;\nfunction helper(): void {}\n",
                ),
            ],
        );
        assert!(
            has(&analysis, INVALID_BUILD_TN),
            "{:?}",
            analysis.diagnostics
        );
    }

    #[test]
    fn importing_a_target_dependency_reports_e4411() {
        // A44-06: a normal (target) dependency is invisible to build.tn.
        let (analysis, _) = analyze_tree(
            "imports_target",
            &[
                (
                    "app/package.tn.json",
                    r#"{ "name": "app", "version": "0.1.0",
                        "dependencies": { "lib": { "path": "../lib" } } }"#,
                ),
                (
                    "app/src/main.tn",
                    "function main(): void {}
",
                ),
                (
                    "lib/package.tn.json",
                    r#"{ "name": "lib", "version": "0.1.0" }"#,
                ),
                (
                    "lib/src/lib.tn",
                    "export function value(): i32 { return 1; }
",
                ),
                (
                    "app/build.tn",
                    "import lib;
                     export function build(write b: build.Context) {}
",
                ),
            ],
        );
        assert!(
            has(&analysis, BUILD_IMPORTS_TARGET),
            "{:?}",
            analysis.diagnostics
        );
    }

    #[test]
    fn a_build_dependency_used_as_a_target_dependency_reports_e4427() {
        // A44-06: `b.dependency(..)` names target dependencies; a `buildDependencies`
        // entry is HOST-only.
        let (analysis, _) = analyze_tree(
            "host_misuse",
            &[
                (
                    "app/package.tn.json",
                    r#"{ "name": "app", "version": "0.1.0",
                        "buildDependencies": { "tool": { "path": "../tool" } } }"#,
                ),
                (
                    "app/src/main.tn",
                    "function main(): void {}
",
                ),
                (
                    "tool/package.tn.json",
                    r#"{ "name": "tool", "version": "0.1.0" }"#,
                ),
                (
                    "tool/src/lib.tn",
                    "export function value(): i32 { return 1; }
",
                ),
                (
                    "app/build.tn",
                    "import std.build;
                     export function build(write b: build.Context) {
                         let t = b.dependency(\"tool\");
                     }
",
                ),
            ],
        );
        assert!(
            has(&analysis, HOST_TARGET_MISUSE),
            "{:?}",
            analysis.diagnostics
        );
    }

    #[test]
    fn undeclared_dependency_reports_e4412() {
        let (analysis, _) = analyze_tree(
            "undeclared",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                (
                    "app/build.tn",
                    "import std.build;\n\
                     export function build(write b: build.Context) {\n\
                         let lib = b.dependency(\"lib\");\n\
                     }\n",
                ),
            ],
        );
        assert!(
            has(&analysis, UNDECLARED_PACKAGE),
            "{:?}",
            analysis.diagnostics
        );
    }

    #[test]
    fn escaping_namespace_path_reports_e4414() {
        let (analysis, _) = analyze_tree(
            "escapes",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                (
                    "app/build.tn",
                    "import std.build;\n\
                     export function build(write b: build.Context) {\n\
                         let t = b.library(\"core\", b.source(\"src\"));\n\
                         t.namespace_path(\"escape\", \"../outside\");\n\
                     }\n",
                ),
            ],
        );
        assert!(
            has(&analysis, ROOT_ESCAPES_PACKAGE),
            "{:?}",
            analysis.diagnostics
        );
    }

    #[test]
    fn action_surface_is_analyzed() {
        let (analysis, packages) = analyze_tree(
            "action_ok",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                (
                    "app/build.tn",
                    "import std.build;\n\
                     export function build(write b: build.Context) {\n\
                         let glslc = b.system_tool(\"glslc\");\n\
                         let schema = b.input_file(\"schema/api.json\");\n\
                         let sdk = b.env(\"VULKAN_SDK\");\n\
                         let generated = b.action(glslc, [schema, sdk], [\"generated/types.tn\"], [\"--out\", \"types.tn\"]);\n\
                     }\n",
                ),
            ],
        );
        build_ok(&analysis);
        let actions = analysis.actions.get(&packages.root()).expect("actions");
        assert_eq!(actions.len(), 1);
        assert_eq!(
            actions[0].tool,
            crate::actions::ToolRef::System {
                name: "glslc".to_string()
            }
        );
        assert_eq!(actions[0].inputs.len(), 2);
        assert_eq!(
            actions[0].outputs,
            vec![PathBuf::from("generated/types.tn")]
        );
        assert_eq!(actions[0].args.len(), 2);
    }

    #[test]
    fn generated_namespace_binds_a_generated_root() {
        let (analysis, packages) = analyze_tree(
            "generated_root",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                ("app/schema/api.json", "{}\n"),
                (
                    "app/build.tn",
                    "import std.build;\n\
                     export function build(write b: build.Context) {\n\
                         let glslc = b.system_tool(\"glslc\");\n\
                         let schema = b.input_file(\"schema/api.json\");\n\
                         let generated = b.action(glslc, [schema], [\"generated/types.tn\"], []);\n\
                         let game = b.executable(\"game\", b.source(\"src/main.tn\"));\n\
                         game.namespace(\"shaders\", generated.namespace());\n\
                     }\n",
                ),
            ],
        );
        build_ok(&analysis);
        let targets = analysis
            .custom
            .get(&packages.root())
            .expect("custom targets");
        assert_eq!(targets[0].namespace_roots.len(), 1);
        match &targets[0].namespace_roots[0].provider {
            CustomRootProvider::Generated { package, action } => {
                assert_eq!(*package, packages.root());
                assert_eq!(*action, 0);
            }
            other => panic!("expected generated root, got {other:?}"),
        }
    }

    #[test]
    fn action_referencing_undeclared_env_reports_e4421() {
        let (analysis, _) = analyze_tree(
            "action_env",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                (
                    "app/build.tn",
                    "import std.build;\n\
                     export function build(write b: build.Context) {\n\
                         let glslc = b.system_tool(\"glslc\");\n\
                         let sdk = b.env(\"VULKAN_SDK\");\n\
                         b.action(glslc, [], [\"types.tn\"], [sdk]);\n\
                     }\n",
                ),
            ],
        );
        assert!(
            has(&analysis, UNDECLARED_ENV_INPUT),
            "{:?}",
            analysis.diagnostics
        );
    }

    #[test]
    fn action_referencing_undeclared_file_reports_e4422() {
        let (analysis, _) = analyze_tree(
            "action_file",
            &[
                ("app/package.tn.json", MANIFEST),
                ("app/src/main.tn", "function main(): void {}\n"),
                (
                    "app/build.tn",
                    "import std.build;\n\
                     export function build(write b: build.Context) {\n\
                         let glslc = b.system_tool(\"glslc\");\n\
                         let schema = b.input_file(\"schema/api.json\");\n\
                         b.action(glslc, [], [\"types.tn\"], [schema]);\n\
                     }\n",
                ),
            ],
        );
        assert!(
            has(&analysis, UNDECLARED_FS_INPUT),
            "{:?}",
            analysis.diagnostics
        );
    }

    fn has(analysis: &BuildAnalysis, code: &str) -> bool {
        analysis
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == code)
    }
}
