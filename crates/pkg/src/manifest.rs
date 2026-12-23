//! Package manifests, content digests, and the embedded JSON parser.
//!
//! Validated `package.tn.json` metadata (design §6): parse and validate one
//! manifest, including the embedded JSON value parser ([`json`]). The SHA-256
//! source digest over a package root ([`package_hash`]) and the per-input
//! digest ([`file_hash`]) live here too, built on [`span::hash`] (the `hex` and
//! `Sha256` helpers are re-exported below for downstream hashing users).

use std::path::{Path, PathBuf};

use diag::Diagnostic;
use span::{BytePos, SourceId, Span};
use symbol::{sym, Symbol};

pub use span::hash::{hex, Sha256};
use span::hash::{normalize_line_endings, portable};

use crate::graph::PackageId;
use crate::version::{Version, VersionRequirement};

pub(crate) const INVALID_METADATA: &str = "E4401";
pub(crate) const INVALID_PACKAGE_NAME: &str = "E4402";
pub(crate) const INVALID_VERSION: &str = "E4403";
pub(crate) const INCOMPATIBLE_COMPILER: &str = "E4404";

/// The declarative metadata file (design §4; the filename stays provisional).
pub(crate) const MANIFEST_FILE: &str = "package.tn.json";

/// The three dependency classes (design §14).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DependencyClass {
    Normal,
    Dev,
    Build,
}

impl DependencyClass {
    fn order(self) -> u8 {
        match self {
            DependencyClass::Normal => 0,
            DependencyClass::Dev => 1,
            DependencyClass::Build => 2,
        }
    }

    /// The manifest key the class was declared under, for diagnostics.
    fn label(self) -> &'static str {
        match self {
            DependencyClass::Normal => "dependencies",
            DependencyClass::Dev => "devDependencies",
            DependencyClass::Build => "buildDependencies",
        }
    }
}

/// Where a dependency's source comes from (design §24). Registry and
/// git/revision sources stay reserved for later increments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DependencySource {
    Path(PathBuf),
    Workspace,
}

/// S25 (Phase 44 rev 21): the **semantic switches** a package declares, instead
/// of the invocation. A flag that changes which programs are valid belongs to
/// the code, not to the command line: a dependency written for `strict_memory`
/// must be checked that way whoever builds it. The command-line flags remain as
/// a build-wide override (they can only turn a switch **on**).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PackageSemantics {
    /// `--partial-moves` (Phase 28 I2): accept a projected move
    /// (`let move f = obj.f`, a `move` pattern) in this package's sources.
    pub partial_moves: bool,
    /// `--strict-memory` (Phase 20): the implicit managed fallback is **E2001**
    /// in this package's sources instead of the **P1900** perf note.
    pub strict_memory: bool,
    /// `--no-gc` (Phase 20 §13): this package's sources are compiled for the
    /// collector-free mode. A construct that needs collector-managed storage is
    /// **E2004** and a level-0 allocation without an owner is **E2005**.
    pub no_gc: bool,
}

/// How the native tests of a package are scheduled (Phase 44 rev 32, `tests.test_mode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestMode {
    /// One test at a time.
    Sequential,
    /// Tests run side by side (the default).
    Parallel,
}

/// The `tests` block of `package.tn.json` (Phase 44 rev 32): the native test runner's own
/// settings. Every field is optional; an absent one leaves the runner's default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackageTests {
    /// Package-relative directory scanned for native tests (default: `src`, else the root).
    pub root_dir: Option<String>,
    /// Per-test timeout in whole seconds, at least 1.
    pub timeout: Option<u64>,
    /// Number of tests run at once, at least 1.
    pub max_threads: Option<usize>,
    pub test_mode: Option<TestMode>,
}

/// Validated `package.tn.json` metadata (design §6).
#[derive(Clone, Debug)]
pub struct PackageMetadata {
    pub name: Symbol,
    pub version: Version,
    pub description: Option<String>,
    pub license: Option<String>,
    pub repository: Option<String>,
    pub private: bool,
    pub compiler: Option<VersionRequirement>,
    pub files: Vec<String>,
    pub workspaces: Vec<String>,
    /// Phase 44 rev 12: the package's **declared** layer (Phase 50 §2.1),
    /// `core`/`alloc`/`std`. A declared layer is the package's assignment;
    /// the reserved-package-name convention is the fallback when it is absent.
    pub layer: Option<Symbol>,
    /// S25 (Phase 44 rev 21): the `semantics` block, absent = every switch off.
    pub semantics: PackageSemantics,
    /// Phase 44 rev 32: the `tests` block, absent = every setting at the runner's default.
    pub tests: PackageTests,
}

/// One declared dependency, with its resolved target once the graph is built.
#[derive(Clone, Debug)]
pub struct PackageDependency {
    /// The local binding (manifest key), independent of the canonical name.
    pub local_name: Symbol,
    pub class: DependencyClass,
    /// The canonical package name this dependency requires.
    pub package: Symbol,
    pub requirement: Option<VersionRequirement>,
    pub source: Option<DependencySource>,
    pub resolved: Option<PackageId>,
    /// Span of the dependency declaration in its declaring manifest.
    pub span: Span,
}

/// The validated contents of one manifest.
pub(crate) struct Manifest {
    pub(crate) metadata: PackageMetadata,
    pub(crate) dependencies: Vec<PackageDependency>,
    /// The span of each `workspaces` entry, parallel to
    /// `metadata.workspaces`.
    pub(crate) workspace_spans: Vec<Span>,
}

/// Parses and validates one manifest, returning every diagnostic on failure.
pub(crate) fn parse_manifest(src: SourceId, text: &str) -> Result<Manifest, Vec<Diagnostic>> {
    let root = match json::parse(text) {
        Ok(value) => value,
        Err(error) => {
            return Err(vec![Diagnostic::error(INVALID_METADATA, error.message)
                .with_primary(
                    Span::new(
                        src,
                        BytePos(error.offset as u32),
                        BytePos(error.offset as u32),
                    ),
                    "invalid JSON",
                )]);
        }
    };
    let Some(entries) = root.object() else {
        return Err(vec![Diagnostic::error(
            INVALID_METADATA,
            "package metadata must be a JSON object",
        )
        .with_primary(span_of(src, &root), "expected `{ ... }`")]);
    };

    let mut fields = Fields {
        src,
        diagnostics: Vec::new(),
        saw_name: false,
        saw_version: false,
        name: None,
        version: None,
        compiler: None,
        description: None,
        license: None,
        repository: None,
        private: None,
        files: Vec::new(),
        workspaces: Vec::new(),
        layer: None,
        semantics: PackageSemantics::default(),
        tests: PackageTests::default(),
        workspace_spans: Vec::new(),
        dependencies: Vec::new(),
    };
    for (key, value) in entries {
        match key.name.as_str() {
            "name" => {
                fields.saw_name = true;
                fields.name = fields.name_field(value);
            }
            "version" => {
                fields.saw_version = true;
                fields.version = fields.version_field(value);
            }
            "description" => {
                fields.description = fields.optional_string("description", value);
            }
            "license" => fields.license = fields.optional_string("license", value),
            "repository" => fields.repository = fields.optional_string("repository", value),
            "private" => fields.private = fields.optional_bool("private", value),
            // The launcher selects this pin before parsing. Explicit +VERSION
            // overrides it, unlike the independent compiler compatibility check.
            "sdk" => {
                if !value.string().is_some_and(|s| {
                    s.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                        && Version::parse(s).is_ok_and(|v| v.to_string() == s)
                }) {
                    fields.invalid_metadata(
                        fields.span(value),
                        "expected an exact SDK version X.Y.Z".into(),
                    );
                }
            }
            "compiler" => fields.compiler = fields.compiler_field(value),
            "layer" => fields.layer = fields.layer_field(value),
            "semantics" => fields.semantics = fields.semantics_field(value),
            "tests" => fields.tests = fields.tests_field(value),
            "files" => fields.files = fields.string_array("files", value),
            "workspaces" => fields.workspace_patterns(value),
            "dependencies" => {
                fields.dependencies_field("dependencies", DependencyClass::Normal, value);
            }
            "devDependencies" => {
                fields.dependencies_field("devDependencies", DependencyClass::Dev, value);
            }
            "buildDependencies" => {
                fields.dependencies_field("buildDependencies", DependencyClass::Build, value);
            }
            other => {
                let span = fields.key_span(key);
                fields
                    .invalid_metadata(span, format!("unknown field `{other}` in package metadata"));
            }
        }
    }
    fields.dependencies.sort_by(|a, b| {
        a.class
            .order()
            .cmp(&b.class.order())
            .then_with(|| a.local_name.cmp(&b.local_name))
    });
    if !fields.saw_name {
        fields.missing_field("name");
    }
    if !fields.saw_version {
        fields.missing_field("version");
    }
    if !fields.diagnostics.is_empty() {
        return Err(fields.diagnostics);
    }
    let (Some(name), Some(version)) = (fields.name, fields.version) else {
        return Err(fields.diagnostics);
    };
    Ok(Manifest {
        metadata: PackageMetadata {
            name,
            version,
            description: fields.description,
            license: fields.license,
            repository: fields.repository,
            private: fields.private.unwrap_or(false),
            compiler: fields.compiler,
            files: fields.files,
            workspaces: fields.workspaces,
            layer: fields.layer,
            semantics: fields.semantics,
            tests: fields.tests,
        },
        dependencies: fields.dependencies,
        workspace_spans: fields.workspace_spans,
    })
}

struct Fields {
    src: SourceId,
    diagnostics: Vec<Diagnostic>,
    saw_name: bool,
    saw_version: bool,
    name: Option<Symbol>,
    version: Option<Version>,
    compiler: Option<VersionRequirement>,
    description: Option<String>,
    license: Option<String>,
    repository: Option<String>,
    private: Option<bool>,
    files: Vec<String>,
    workspaces: Vec<String>,
    /// Phase 44 rev 12: the declared `layer` key (validated vocabulary).
    layer: Option<Symbol>,
    /// S25: the declared `semantics` block (validated key by key).
    semantics: PackageSemantics,
    tests: PackageTests,
    workspace_spans: Vec<Span>,
    dependencies: Vec<PackageDependency>,
}

impl Fields {
    fn span(&self, value: &json::Value) -> Span {
        span_of(self.src, value)
    }

    fn key_span(&self, key: &json::Key) -> Span {
        span_range(self.src, key.start, key.end)
    }

    fn file_span(&self) -> Span {
        Span::new(self.src, BytePos(0), BytePos(0))
    }

    fn invalid_metadata(&mut self, span: Span, message: String) {
        self.diagnostics.push(
            Diagnostic::error(INVALID_METADATA, message)
                .with_primary(span, "invalid package metadata"),
        );
    }

    fn invalid_name(&mut self, span: Span, name: &str) {
        self.diagnostics.push(
            Diagnostic::error(
                INVALID_PACKAGE_NAME,
                format!("invalid package name `{name}`"),
            )
            .with_primary(
                span,
                "expected `name` or `@scope/name` (lowercase letters, digits, `-`, `_`)",
            ),
        );
    }

    fn invalid_version(&mut self, span: Span, text: &str, reason: &str) {
        self.diagnostics.push(
            Diagnostic::error(INVALID_VERSION, format!("invalid package version `{text}`"))
                .with_primary(span, format!("expected `MAJOR.MINOR.PATCH`; {reason}")),
        );
    }

    fn missing_field(&mut self, key: &str) {
        self.diagnostics.push(
            Diagnostic::error(
                INVALID_METADATA,
                format!("missing required field `{key}` in package metadata"),
            )
            .with_primary(self.file_span(), format!("add a `{key}` field")),
        );
    }

    fn name_field(&mut self, value: &json::Value) -> Option<Symbol> {
        let Some(text) = value.string() else {
            let span = self.span(value);
            self.invalid_metadata(span, "`name` must be a string".to_string());
            return None;
        };
        if !valid_package_name(text) {
            let span = self.span(value);
            self.invalid_name(span, text);
            return None;
        }
        Some(sym(text))
    }

    fn version_field(&mut self, value: &json::Value) -> Option<Version> {
        let Some(text) = value.string() else {
            let span = self.span(value);
            self.invalid_metadata(span, "`version` must be a string".to_string());
            return None;
        };
        match Version::parse(text) {
            Ok(version) => Some(version),
            Err(reason) => {
                let span = self.span(value);
                self.invalid_version(span, text, &reason);
                None
            }
        }
    }

    fn optional_string(&mut self, key: &str, value: &json::Value) -> Option<String> {
        match value.string() {
            Some(text) => Some(text.to_string()),
            None => {
                let span = self.span(value);
                self.invalid_metadata(span, format!("`{key}` must be a string"));
                None
            }
        }
    }

    fn optional_bool(&mut self, key: &str, value: &json::Value) -> Option<bool> {
        match value.boolean() {
            Some(value) => Some(value),
            None => {
                let span = self.span(value);
                self.invalid_metadata(span, format!("`{key}` must be a boolean"));
                None
            }
        }
    }

    /// S25: the optional `semantics` object. Every key is a boolean switch; an
    /// unknown key or a non-boolean value is malformed metadata (**E4401**)
    /// rather than a silently ignored policy (a misspelt switch would otherwise
    /// leave the package checked under the default).
    fn semantics_field(&mut self, value: &json::Value) -> PackageSemantics {
        let mut semantics = PackageSemantics::default();
        let Some(entries) = value.object() else {
            let span = self.span(value);
            self.invalid_metadata(span, "`semantics` must be an object".to_string());
            return semantics;
        };
        for (key, value) in entries {
            match key.name.as_str() {
                "partial_moves" => {
                    semantics.partial_moves = self
                        .optional_bool("semantics.partial_moves", value)
                        .unwrap_or(false);
                }
                "strict_memory" => {
                    semantics.strict_memory = self
                        .optional_bool("semantics.strict_memory", value)
                        .unwrap_or(false);
                }
                "no_gc" => {
                    semantics.no_gc = self
                        .optional_bool("semantics.no_gc", value)
                        .unwrap_or(false);
                }
                other => {
                    let span = self.key_span(key);
                    self.invalid_metadata(
                        span,
                        format!(
                            "unknown field `{other}` in `semantics`: expected \
                             `partial_moves`, `strict_memory` or `no_gc`"
                        ),
                    );
                }
            }
        }
        semantics
    }

    /// Phase 44 rev 32: the optional `tests` object. Every key is validated, so a misspelt
    /// setting is malformed metadata (**E4401**) and not a silently ignored one.
    fn tests_field(&mut self, value: &json::Value) -> PackageTests {
        let mut tests = PackageTests::default();
        let Some(entries) = value.object() else {
            let span = self.span(value);
            self.invalid_metadata(span, "`tests` must be an object".to_string());
            return tests;
        };
        for (key, value) in entries {
            match key.name.as_str() {
                "root_dir" => tests.root_dir = self.tests_root_dir(value),
                "timeout" => {
                    tests.timeout = self.positive_integer("tests.timeout", value);
                }
                "max_threads" => {
                    tests.max_threads = self
                        .positive_integer("tests.max_threads", value)
                        .map(|n| n as usize);
                }
                "test_mode" => match value.string() {
                    Some("sequential") => tests.test_mode = Some(TestMode::Sequential),
                    Some("parallel") => tests.test_mode = Some(TestMode::Parallel),
                    other => {
                        let span = self.span(value);
                        let found = other
                            .map_or("a non-string value".to_string(), |text| format!("`{text}`"));
                        self.invalid_metadata(
                            span,
                            format!(
                                "`tests.test_mode` is {found}: expected \"sequential\" or \"parallel\""
                            ),
                        );
                    }
                },
                other => {
                    let span = self.key_span(key);
                    self.invalid_metadata(
                        span,
                        format!(
                            "unknown field `{other}` in `tests`: expected `root_dir`, `timeout`, \
                             `max_threads` or `test_mode`"
                        ),
                    );
                }
            }
        }
        tests
    }

    /// A JSON number that is an integer of at least 1.
    fn positive_integer(&mut self, key: &str, value: &json::Value) -> Option<u64> {
        let parsed = match &value.kind {
            json::Kind::Number(text) => text.parse::<u64>().ok().filter(|n| *n >= 1),
            _ => None,
        };
        if parsed.is_none() {
            let span = self.span(value);
            self.invalid_metadata(span, format!("`{key}` must be an integer of at least 1"));
        }
        parsed
    }

    /// `tests.root_dir`: a package-relative directory, never absolute and never leaving the
    /// package with `..`.
    fn tests_root_dir(&mut self, value: &json::Value) -> Option<String> {
        let Some(text) = value.string() else {
            let span = self.span(value);
            self.invalid_metadata(span, "`tests.root_dir` must be a string".to_string());
            return None;
        };
        let path = Path::new(text);
        let escapes = path.is_absolute()
            || path.has_root()
            || path
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir));
        if text.is_empty() || escapes {
            let span = self.span(value);
            self.invalid_metadata(
                span,
                format!(
                    "`tests.root_dir` `{text}` must be a non-empty path inside the package \
                     (no absolute path, no `..`)"
                ),
            );
            return None;
        }
        Some(text.to_string())
    }

    /// Phase 44 rev 12: the optional `layer` key - a package declaring its
    /// Phase 50 §2.1 layer. The vocabulary is closed, so an unknown value is
    /// malformed metadata (**E4401**) rather than a silently unlabelled package.
    fn layer_field(&mut self, value: &json::Value) -> Option<Symbol> {
        let Some(text) = value.string() else {
            let span = self.span(value);
            self.invalid_metadata(span, "`layer` must be a string".to_string());
            return None;
        };
        match text {
            "core" | "alloc" | "std" => Some(sym(text)),
            other => {
                let span = self.span(value);
                self.invalid_metadata(
                    span,
                    format!("unknown `layer` `{other}`: expected \"core\", \"alloc\", or \"std\""),
                );
                None
            }
        }
    }

    fn compiler_field(&mut self, value: &json::Value) -> Option<VersionRequirement> {
        let Some(text) = value.string() else {
            let span = self.span(value);
            self.invalid_metadata(span, "`compiler` must be a string requirement".to_string());
            return None;
        };
        match VersionRequirement::parse(text) {
            Err(reason) => {
                let span = self.span(value);
                self.invalid_metadata(
                    span,
                    format!("invalid compiler requirement `{text}`: {reason}"),
                );
                None
            }
            Ok(requirement) => {
                let current = compiler_version();
                if !requirement.matches(&current) {
                    let span = self.span(value);
                    self.diagnostics.push(
                        Diagnostic::error(
                            INCOMPATIBLE_COMPILER,
                            format!("package requires compiler `{text}`, but this compiler is {current}"),
                        )
                        .with_primary(span, "unsatisfied compiler requirement"),
                    );
                }
                Some(requirement)
            }
        }
    }

    fn string_array(&mut self, key: &str, value: &json::Value) -> Vec<String> {
        let Some(items) = value.array() else {
            let span = self.span(value);
            self.invalid_metadata(span, format!("`{key}` must be an array of strings"));
            return Vec::new();
        };
        let mut out = Vec::new();
        for item in items {
            match item.string() {
                Some(text) if !text.is_empty() => out.push(text.to_string()),
                _ => {
                    let span = self.span(item);
                    self.invalid_metadata(
                        span,
                        format!("`{key}` entries must be non-empty strings"),
                    );
                }
            }
        }
        out
    }

    /// Parses `workspaces`, keeping each entry's span so member diagnostics
    /// point at the offending pattern.
    fn workspace_patterns(&mut self, value: &json::Value) {
        let Some(items) = value.array() else {
            let span = self.span(value);
            self.invalid_metadata(span, "`workspaces` must be an array of strings".to_string());
            return;
        };
        for item in items {
            match item.string() {
                Some(text) if !text.is_empty() => {
                    let text = text.to_string();
                    let span = self.span(item);
                    self.workspaces.push(text);
                    self.workspace_spans.push(span);
                }
                _ => {
                    let span = self.span(item);
                    self.invalid_metadata(
                        span,
                        "`workspaces` entries must be non-empty strings".to_string(),
                    );
                }
            }
        }
    }

    fn dependencies_field(&mut self, key: &str, class: DependencyClass, value: &json::Value) {
        let Some(entries) = value.object() else {
            let span = self.span(value);
            self.invalid_metadata(span, format!("`{key}` must be an object"));
            return;
        };
        for (entry_key, entry_value) in entries {
            self.dependency(entry_key, entry_value, class);
        }
    }

    fn dependency(&mut self, key: &json::Key, value: &json::Value, class: DependencyClass) {
        let key_span = self.key_span(key);
        let local = key.name.as_str();
        let canonical_looking = local.starts_with('@') || local.contains('/');
        if canonical_looking {
            if !valid_package_name(local) {
                self.invalid_name(key_span, local);
                return;
            }
        } else if !valid_local_binding(local) {
            self.invalid_name(key_span, local);
            return;
        }

        let mut package: Option<Symbol> = None;
        let mut requirement: Option<VersionRequirement> = None;
        let mut source: Option<DependencySource> = None;

        if let Some(text) = value.string() {
            requirement = self.requirement(value, text);
        } else if let Some(entries) = value.object() {
            let mut path: Option<PathBuf> = None;
            let mut workspace = false;
            for (field, field_value) in entries {
                match field.name.as_str() {
                    "package" => match field_value.string() {
                        Some(text) if valid_package_name(text) => package = Some(sym(text)),
                        Some(text) => {
                            let span = self.span(field_value);
                            self.invalid_name(span, text);
                        }
                        None => {
                            let span = self.span(field_value);
                            self.invalid_metadata(
                                span,
                                "dependency `package` must be a string".to_string(),
                            );
                        }
                    },
                    "version" => match field_value.string() {
                        Some(text) => requirement = self.requirement(field_value, text),
                        None => {
                            let span = self.span(field_value);
                            self.invalid_metadata(
                                span,
                                "dependency `version` must be a string requirement".to_string(),
                            );
                        }
                    },
                    "path" => match field_value.string() {
                        Some(text) if !text.is_empty() => path = Some(PathBuf::from(text)),
                        _ => {
                            let span = self.span(field_value);
                            self.invalid_metadata(
                                span,
                                "dependency `path` must be a non-empty string".to_string(),
                            );
                        }
                    },
                    "workspace" => match field_value.boolean() {
                        Some(true) => workspace = true,
                        Some(false) => {}
                        None => {
                            let span = self.span(field_value);
                            self.invalid_metadata(
                                span,
                                "dependency `workspace` must be a boolean".to_string(),
                            );
                        }
                    },
                    other => {
                        let span = self.span(field_value);
                        self.invalid_metadata(span, format!("unknown dependency field `{other}`"));
                    }
                }
            }
            if path.is_some() && workspace {
                let span = self.span(value);
                self.invalid_metadata(
                    span,
                    "a dependency cannot declare both `path` and `workspace`".to_string(),
                );
            }
            source = if let Some(path) = path {
                Some(DependencySource::Path(path))
            } else if workspace {
                Some(DependencySource::Workspace)
            } else {
                None
            };
        } else {
            let span = self.span(value);
            self.invalid_metadata(
                span,
                format!("dependency `{local}` must be a version string or a table"),
            );
            return;
        }

        let canonical = package.unwrap_or_else(|| sym(local));
        if !valid_package_name(&canonical) {
            self.invalid_name(key_span, &canonical);
            return;
        }
        // CR-pkg-02: a local binding is one name in the source, so it cannot be
        // declared in two classes. `dependencies`, `devDependencies` and
        // `buildDependencies` all push into one flat vector sorted by class, and
        // consumers such as `buildtn`'s `find(|d| d.local_name == local)`
        // returned the first (Normal) entry, silently hiding the build
        // dependency. Rejecting the duplicate is explicit; the alternative
        // (class-aware resolution everywhere) leaves two meanings for one name.
        if let Some(existing) = self
            .dependencies
            .iter()
            .find(|dependency| dependency.local_name == sym(local))
        {
            self.invalid_metadata(
                key_span,
                format!(
                    "dependency `{local}` is declared in both `{}` and `{}`; a local binding has exactly one class",
                    existing.class.label(),
                    class.label()
                ),
            );
            return;
        }
        self.dependencies.push(PackageDependency {
            local_name: sym(local),
            class,
            package: canonical,
            requirement,
            source,
            resolved: None,
            span: self.span(value),
        });
    }

    fn requirement(&mut self, value: &json::Value, text: &str) -> Option<VersionRequirement> {
        match VersionRequirement::parse(text) {
            Ok(requirement) => Some(requirement),
            Err(reason) => {
                let span = self.span(value);
                self.invalid_metadata(
                    span,
                    format!("invalid version requirement `{text}`: {reason}"),
                );
                None
            }
        }
    }
}

fn span_of(src: SourceId, value: &json::Value) -> Span {
    span_range(src, value.start, value.end)
}

fn span_range(src: SourceId, start: usize, end: usize) -> Span {
    Span::new(src, BytePos(start as u32), BytePos(end as u32))
}

fn compiler_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or_default()
}

/// A canonical package name: `name` or `@scope/name` with lowercase letters,
/// digits, `-`, and `_`. Scoped names use exactly one `/`.
pub fn valid_package_name(name: &str) -> bool {
    match name.strip_prefix('@') {
        Some(rest) => match rest.split_once('/') {
            Some((scope, base)) => {
                !base.contains('/') && valid_name_segment(scope) && valid_name_segment(base)
            }
            None => false,
        },
        None => valid_name_segment(name),
    }
}

fn valid_name_segment(segment: &str) -> bool {
    let mut chars = segment.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() || first.is_ascii_digit() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// A dependency's local binding must be usable later as a namespace root, so
/// it follows the TypedNative identifier rule.
fn valid_local_binding(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if first.is_alphabetic() || first == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_alphanumeric() || c == '_')
}

pub(crate) mod json {
    use std::collections::HashSet;

    #[derive(Clone, Debug, PartialEq)]
    pub struct Key {
        pub name: String,
        pub start: usize,
        pub end: usize,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub enum Kind {
        Null,
        Bool(bool),
        Number(String),
        String(String),
        Array(Vec<Value>),
        Object(Vec<(Key, Value)>),
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct Value {
        pub kind: Kind,
        pub start: usize,
        pub end: usize,
    }

    impl Value {
        pub fn string(&self) -> Option<&str> {
            match &self.kind {
                Kind::String(text) => Some(text),
                _ => None,
            }
        }

        pub fn boolean(&self) -> Option<bool> {
            match self.kind {
                Kind::Bool(value) => Some(value),
                _ => None,
            }
        }

        pub fn array(&self) -> Option<&[Value]> {
            match &self.kind {
                Kind::Array(items) => Some(items),
                _ => None,
            }
        }

        pub fn object(&self) -> Option<&[(Key, Value)]> {
            match &self.kind {
                Kind::Object(entries) => Some(entries),
                _ => None,
            }
        }
    }

    /// Maximum accepted JSON nesting depth, so a hostile/generated manifest
    /// reports an error instead of overflowing the stack.
    const MAX_DEPTH: usize = 128;

    #[derive(Debug)]
    pub struct Error {
        pub offset: usize,
        pub message: String,
    }

    pub fn parse(text: &str) -> Result<Value, Error> {
        let mut parser = Parser {
            text,
            pos: 0,
            depth: 0,
        };
        if text.starts_with('\u{feff}') {
            parser.pos = '\u{feff}'.len_utf8();
        }
        let value = parser.parse_value()?;
        parser.skip_ws();
        if parser.pos != text.len() {
            return Err(parser.error("unexpected trailing data"));
        }
        Ok(value)
    }

    struct Parser<'a> {
        text: &'a str,
        pos: usize,
        depth: usize,
    }

    impl Parser<'_> {
        fn peek(&self) -> Option<u8> {
            self.text.as_bytes().get(self.pos).copied()
        }

        fn skip_ws(&mut self) {
            while let Some(byte) = self.peek() {
                if byte.is_ascii_whitespace() {
                    self.pos += 1;
                } else {
                    break;
                }
            }
        }

        fn error(&self, message: impl Into<String>) -> Error {
            Error {
                offset: self.pos,
                message: message.into(),
            }
        }

        fn value(&self, kind: Kind, start: usize) -> Value {
            Value {
                kind,
                start,
                end: self.pos,
            }
        }

        fn parse_value(&mut self) -> Result<Value, Error> {
            self.skip_ws();
            let start = self.pos;
            match self.peek() {
                Some(b'{') => {
                    if self.depth >= MAX_DEPTH {
                        return Err(self.error("JSON nesting too deep"));
                    }
                    self.depth += 1;
                    let kind = self.parse_object();
                    self.depth -= 1;
                    Ok(self.value(kind?, start))
                }
                Some(b'[') => {
                    if self.depth >= MAX_DEPTH {
                        return Err(self.error("JSON nesting too deep"));
                    }
                    self.depth += 1;
                    let kind = self.parse_array();
                    self.depth -= 1;
                    Ok(self.value(kind?, start))
                }
                Some(b'"') => {
                    let text = self.parse_string()?;
                    Ok(self.value(Kind::String(text), start))
                }
                Some(b't') => {
                    self.literal("true")?;
                    Ok(self.value(Kind::Bool(true), start))
                }
                Some(b'f') => {
                    self.literal("false")?;
                    Ok(self.value(Kind::Bool(false), start))
                }
                Some(b'n') => {
                    self.literal("null")?;
                    Ok(self.value(Kind::Null, start))
                }
                Some(b'-') | Some(b'0'..=b'9') => {
                    let number = self.parse_number()?;
                    Ok(self.value(Kind::Number(number), start))
                }
                _ => Err(self.error("expected a JSON value")),
            }
        }

        fn literal(&mut self, text: &str) -> Result<(), Error> {
            if self.text[self.pos..].starts_with(text) {
                self.pos += text.len();
                Ok(())
            } else {
                Err(self.error(format!("expected `{text}`")))
            }
        }

        fn parse_object(&mut self) -> Result<Kind, Error> {
            self.pos += 1;
            let mut entries = Vec::new();
            let mut seen = HashSet::new();
            self.skip_ws();
            if self.peek() == Some(b'}') {
                self.pos += 1;
                return Ok(Kind::Object(entries));
            }
            loop {
                self.skip_ws();
                let key_start = self.pos;
                if self.peek() != Some(b'"') {
                    return Err(self.error("expected a string key"));
                }
                let name = self.parse_string()?;
                let key_end = self.pos;
                if !seen.insert(name.clone()) {
                    return Err(Error {
                        offset: key_start,
                        message: format!("duplicate field `{name}`"),
                    });
                }
                self.skip_ws();
                if self.peek() != Some(b':') {
                    return Err(self.error("expected `:`"));
                }
                self.pos += 1;
                let value = self.parse_value()?;
                entries.push((
                    Key {
                        name,
                        start: key_start,
                        end: key_end,
                    },
                    value,
                ));
                self.skip_ws();
                match self.peek() {
                    Some(b',') => self.pos += 1,
                    Some(b'}') => {
                        self.pos += 1;
                        return Ok(Kind::Object(entries));
                    }
                    _ => return Err(self.error("expected `,` or `}`")),
                }
            }
        }

        fn parse_array(&mut self) -> Result<Kind, Error> {
            self.pos += 1;
            let mut items = Vec::new();
            self.skip_ws();
            if self.peek() == Some(b']') {
                self.pos += 1;
                return Ok(Kind::Array(items));
            }
            loop {
                items.push(self.parse_value()?);
                self.skip_ws();
                match self.peek() {
                    Some(b',') => self.pos += 1,
                    Some(b']') => {
                        self.pos += 1;
                        return Ok(Kind::Array(items));
                    }
                    _ => return Err(self.error("expected `,` or `]`")),
                }
            }
        }

        fn parse_string(&mut self) -> Result<String, Error> {
            self.pos += 1;
            let mut out = String::new();
            loop {
                let Some(byte) = self.peek() else {
                    return Err(self.error("unterminated string"));
                };
                match byte {
                    b'"' => {
                        self.pos += 1;
                        return Ok(out);
                    }
                    b'\\' => {
                        self.pos += 1;
                        self.parse_escape(&mut out)?;
                    }
                    0x00..=0x1f => return Err(self.error("control character in string")),
                    _ => {
                        let ch = self.text[self.pos..]
                            .chars()
                            .next()
                            .expect("position is a char boundary");
                        out.push(ch);
                        self.pos += ch.len_utf8();
                    }
                }
            }
        }

        fn parse_escape(&mut self, out: &mut String) -> Result<(), Error> {
            let Some(byte) = self.peek() else {
                return Err(self.error("unterminated escape"));
            };
            self.pos += 1;
            match byte {
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'/' => out.push('/'),
                b'b' => out.push('\u{0008}'),
                b'f' => out.push('\u{000c}'),
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'u' => {
                    let first = self.hex4()?;
                    let code = if (0xd800..=0xdbff).contains(&first) {
                        if self.peek() != Some(b'\\') {
                            return Err(self.error("unpaired high surrogate"));
                        }
                        self.pos += 1;
                        if self.peek() != Some(b'u') {
                            return Err(self.error("unpaired high surrogate"));
                        }
                        self.pos += 1;
                        let second = self.hex4()?;
                        if !(0xdc00..=0xdfff).contains(&second) {
                            return Err(self.error("invalid low surrogate"));
                        }
                        0x10000 + ((first - 0xd800) << 10) + (second - 0xdc00)
                    } else if (0xdc00..=0xdfff).contains(&first) {
                        return Err(self.error("unpaired low surrogate"));
                    } else {
                        first
                    };
                    match char::from_u32(code) {
                        Some(ch) => out.push(ch),
                        None => return Err(self.error("invalid unicode escape")),
                    }
                }
                _ => return Err(self.error("invalid escape")),
            }
            Ok(())
        }

        fn hex4(&mut self) -> Result<u32, Error> {
            let mut value = 0u32;
            for _ in 0..4 {
                let Some(byte) = self.peek() else {
                    return Err(self.error("truncated unicode escape"));
                };
                let digit = (byte as char)
                    .to_digit(16)
                    .ok_or_else(|| self.error("invalid unicode escape"))?;
                value = value * 16 + digit;
                self.pos += 1;
            }
            Ok(value)
        }

        fn parse_number(&mut self) -> Result<String, Error> {
            let start = self.pos;
            if self.peek() == Some(b'-') {
                self.pos += 1;
            }
            match self.peek() {
                Some(b'0') => self.pos += 1,
                Some(b'1'..=b'9') => {
                    self.pos += 1;
                    while matches!(self.peek(), Some(b'0'..=b'9')) {
                        self.pos += 1;
                    }
                }
                _ => return Err(self.error("invalid number")),
            }
            if self.peek() == Some(b'.') {
                self.pos += 1;
                if !matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(self.error("invalid number"));
                }
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            if matches!(self.peek(), Some(b'e' | b'E')) {
                self.pos += 1;
                if matches!(self.peek(), Some(b'+' | b'-')) {
                    self.pos += 1;
                }
                if !matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(self.error("invalid number"));
                }
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            Ok(self.text[start..self.pos].to_string())
        }
    }
}

const PREFIX: &[u8] = b"typenative-package-v1\0";

/// The content digest of a package rooted at `root`, as `sha256:<hex>`.
pub fn package_hash(root: &Path) -> Result<String, String> {
    package_hash_with_fs(root, &crate::fs::Host)
}

/// Canonical digest framing over the supplied source tree.
pub fn package_hash_with_fs(root: &Path, fs: &dyn crate::fs::FileSystem) -> Result<String, String> {
    let manifest = root.join(MANIFEST_FILE);
    if !fs.is_file(&manifest) {
        return Err(format!("`{}` is missing", manifest.display()));
    }
    let mut files = Vec::new();
    collect_source_files(root, root, &mut files, fs)?;
    files.sort_by_key(|path| portable(path));

    let mut hasher = Sha256::new();
    hasher.update(PREFIX);
    for relative in files {
        let path = root.join(&relative);
        let bytes = fs
            .read(&path)
            .map_err(|error| format!("cannot read `{}`: {error}", path.display()))?;
        let bytes = normalize_line_endings(bytes);
        hasher.update(b"file\0");
        hasher.update(portable(&relative).as_bytes());
        hasher.update(b"\0");
        hasher.update(&(bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    Ok(format!("sha256:{}", hex(&hasher.finish())))
}

/// The content digest of one declared build-input file, as `sha256:<hex>`.
/// The file is resolved relative to `root`; the digest is domain-separated from
/// the package digest and is newline-normalized like [`package_hash`].
pub fn file_hash(root: &Path, relative: &Path) -> Result<String, String> {
    let path = root.join(relative);
    let bytes = std::fs::read(&path)
        .map_err(|error| format!("cannot read `{}`: {error}", path.display()))?;
    let bytes = normalize_line_endings(bytes);
    let mut hasher = Sha256::new();
    hasher.update(b"typenative-action-input-v1\0");
    hasher.update(portable(relative).as_bytes());
    hasher.update(b"\0");
    hasher.update(&(bytes.len() as u64).to_le_bytes());
    hasher.update(&bytes);
    Ok(format!("sha256:{}", hex(&hasher.finish())))
}

/// Walks the package root and records every `.tn` file and the manifest
/// (`out` is sorted by the caller).
///
/// The walk is **iterative** (CR-pkg-07): a deeply nested source tree must not
/// overflow the native stack, the same reason the build-graph cycle search is
/// iterative (CR-build-09). Directory order follows `read_dir`; the caller sorts,
/// so the package hash does not depend on it.
fn collect_source_files(
    root: &Path,
    dir: &Path,
    out: &mut Vec<PathBuf>,
    fs: &dyn crate::fs::FileSystem,
) -> Result<(), String> {
    let mut pending: Vec<PathBuf> = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let entries = fs
            .read_dir(&dir)
            .map_err(|error| format!("cannot read `{}`: {error}", dir.display()))?;
        for entry in entries {
            if entry.is_symlink {
                continue;
            }
            let path = entry.path.clone();
            if entry.is_dir {
                let name = path.file_name().unwrap_or_default();
                // Phase 44 §13 (rev 13): only the **root** `target/` is the build
                // output directory — a nested `target` is an ordinary source
                // directory and must be hashed (**A44-02**). `.git` is VCS metadata at
                // any depth, and the generator's `.tn-generated/` is output, never
                // source (**CR-pkg-01**: including it made `--locked` unsatisfiable).
                let root_output = dir == root && name == "target";
                if root_output || name == ".git" || name == ".tn-generated" {
                    continue;
                }
                pending.push(path);
                continue;
            }
            if !entry.is_file {
                continue;
            }
            let relative = path
                .strip_prefix(root)
                .map_err(|_| format!("`{}` escapes the package root", path.display()))?;
            let selected = path.extension().and_then(|extension| extension.to_str()) == Some("tn")
                || (relative == Path::new(MANIFEST_FILE));
            if selected {
                if relative.to_str().is_none() {
                    return Err(format!("`{}` is not valid UTF-8", path.display()));
                }
                out.push(relative.to_path_buf());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sdk_pin_requires_three_numeric_components() {
        for (value, valid) in [
            ("0.1.2", true),
            ("latest", false),
            ("1.2", false),
            ("01.2.3", false),
            ("1.2.3-alpha", false),
            ("../1.2.3", false),
        ] {
            let json = format!(r#"{{"name":"app","version":"0.0.1","sdk":"{value}"}}"#);
            assert_eq!(
                parse_manifest(span::SourceId(0), &json).is_ok(),
                valid,
                "{value}"
            );
        }
    }

    /// Phase 44 rev 32: the `tests` block is read key by key.
    #[test]
    fn the_tests_block_is_validated() {
        let manifest =
            |tests: &str| format!(r#"{{ "name": "p", "version": "0.1.0", "tests": {tests} }}"#);
        let ok = parse_manifest(
            span::SourceId(0),
            &manifest(
                r#"{ "root_dir": "./tests", "timeout": 30, "max_threads": 6, "test_mode": "sequential" }"#,
            ),
        )
        .expect("a full block is accepted");
        let tests = ok.metadata.tests;
        assert_eq!(tests.root_dir.as_deref(), Some("./tests"));
        assert_eq!(tests.timeout, Some(30));
        assert_eq!(tests.max_threads, Some(6));
        assert_eq!(tests.test_mode, Some(TestMode::Sequential));

        let none = parse_manifest(span::SourceId(0), r#"{ "name": "p", "version": "0.1.0" }"#)
            .expect("no block");
        assert_eq!(none.metadata.tests, PackageTests::default());

        for bad in [
            r#"{ "timeout": 0 }"#,
            r#"{ "timeout": 1.5 }"#,
            r#"{ "timeout": "9" }"#,
            r#"{ "max_threads": -1 }"#,
            r#"{ "test_mode": "sequencial" }"#,
            r#"{ "root_dir": "/abs" }"#,
            r#"{ "root_dir": "a/../b" }"#,
            r#"{ "root_dir": "" }"#,
            r#"{ "color": true }"#,
            "[]",
        ] {
            let diagnostics = match parse_manifest(span::SourceId(0), &manifest(bad)) {
                Err(diagnostics) => diagnostics,
                Ok(_) => panic!("`{bad}` must be rejected"),
            };
            assert!(
                diagnostics.iter().all(|d| d.code == INVALID_METADATA),
                "`{bad}`: {diagnostics:?}"
            );
        }
    }

    #[test]
    fn missing_manifest_is_an_error() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("tn_tests")
            .join("phase44_lock_digest")
            .join("no_manifest");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let error = package_hash(&dir).expect_err("missing manifest rejected");
        assert!(error.contains("package.tn.json"), "{error}");
    }

    #[test]
    fn line_endings_are_normalized() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("tn_tests")
            .join("phase44_lock_digest")
            .join("line_endings");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let write = |manifest: &str, source: &str| {
            std::fs::write(dir.join("package.tn.json"), manifest).unwrap();
            std::fs::write(dir.join("a.tn"), source).unwrap();
        };
        write(
            "{\"name\":\"p\",\"version\":\"0.1.0\"}\n",
            "function a(): void {}\n",
        );
        let lf = package_hash(&dir).unwrap();
        write(
            "{\"name\":\"p\",\"version\":\"0.1.0\"}\r\n",
            "function a(): void {}\r\n",
        );
        let crlf = package_hash(&dir).unwrap();
        assert_eq!(lf, crlf);
    }

    #[test]
    fn the_root_target_is_skipped_but_a_nested_one_is_hashed() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("tn_tests")
            .join("phase44_lock_digest")
            .join("target_dirs");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src").join("target")).unwrap();
        std::fs::create_dir_all(dir.join(".tn-generated").join("abc")).unwrap();
        std::fs::create_dir_all(dir.join("target")).unwrap();
        std::fs::write(
            dir.join("package.tn.json"),
            "{\"name\":\"p\",\"version\":\"0.1.0\"}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("src").join("target").join("m.tn"),
            "function m(): void {}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join(".tn-generated").join("abc").join("gen.tn"),
            "function g(): void {}\n",
        )
        .unwrap();
        std::fs::write(dir.join("target").join("out.tn"), "function o(): void {}\n").unwrap();

        // A source file under a **nested** `target` is hashed (A44-02).
        let before = package_hash(&dir).unwrap();
        std::fs::write(
            dir.join("src").join("target").join("m.tn"),
            "function m2(): void {}\n",
        )
        .unwrap();
        assert_ne!(
            before,
            package_hash(&dir).unwrap(),
            "a nested `target` must be hashed"
        );

        // The generator's `.tn-generated/` and the **root** `target/` are output,
        // never source (CR-pkg-01 / §13).
        let before = package_hash(&dir).unwrap();
        std::fs::write(
            dir.join(".tn-generated").join("abc").join("gen.tn"),
            "function g2(): void {}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("target").join("out.tn"),
            "function o2(): void {}\n",
        )
        .unwrap();
        assert_eq!(
            before,
            package_hash(&dir).unwrap(),
            "`.tn-generated` and the root `target` must not be hashed"
        );
    }

    /// CR-pkg-02: one local binding cannot be declared in two dependency
    /// classes. The flat `dependencies` vector is sorted by class, so a
    /// duplicate silently resolved to the Normal entry and hid the build
    /// dependency from `build.tn`.
    #[test]
    fn a_binding_declared_in_two_classes_is_rejected() {
        let text = r#"{
            "name": "p",
            "version": "0.1.0",
            "dependencies": { "lib": { "path": "../lib" } },
            "buildDependencies": { "lib": { "path": "../libbuild" } }
        }"#;
        let diagnostics = match parse_manifest(span::SourceId(0), text) {
            Ok(_) => panic!("duplicate binding must be rejected"),
            Err(diagnostics) => diagnostics,
        };
        let error = diagnostics
            .iter()
            .find(|d| d.code == INVALID_METADATA)
            .unwrap_or_else(|| panic!("no E4401 in {diagnostics:?}"));
        assert!(error.message.contains("declared in both"), "{error:?}");
        assert!(error.message.contains("dependencies"), "{error:?}");
        assert!(error.message.contains("buildDependencies"), "{error:?}");
    }

    /// Distinct local bindings may point at the same package in different
    /// classes: only the source-visible name must be unique.
    #[test]
    fn distinct_bindings_in_two_classes_are_accepted() {
        let text = r#"{
            "name": "p",
            "version": "0.1.0",
            "dependencies": { "lib": { "path": "../lib" } },
            "buildDependencies": { "libbuild": { "path": "../lib" } }
        }"#;
        let manifest = parse_manifest(span::SourceId(0), text).expect("two bindings accepted");
        let names: Vec<String> = manifest
            .dependencies
            .iter()
            .map(|dependency| dependency.local_name.to_string())
            .collect();
        assert_eq!(names, vec!["lib".to_string(), "libbuild".to_string()]);
    }
}
