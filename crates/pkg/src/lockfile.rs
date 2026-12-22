//! Phase 44 increment 2: the `tn.lock` lockfile, content identity, and
//! `--locked` verification.
//!
//! `package.tn.json` declares requirements; `tn.lock` records the exact
//! resolution of the frozen `PackageGraph` (design §20–§23): canonical name,
//! exact version, source identity, a SHA-256 content digest of the package
//! source, and every resolved dependency of each package. The file lives next
//! to the root package's manifest and is UTF-8 JSON:
//!
//! ```json
//! {
//!   "version": 1,
//!   "packages": [
//!     {
//!       "name": "app",
//!       "version": "0.2.0",
//!       "source": "path+.",
//!       "hash": "sha256:<hex>",
//!       "dependencies": [
//!         { "name": "lib", "version": "0.1.0", "source": "path+../lib" }
//!       ]
//!     }
//!   ]
//! }
//! ```
//!
//! Entries are sorted by canonical name, then semantic version, then source,
//! so identical graphs render byte-identical lockfiles. `source` is
//! `path+<relative>` (relative to the lockfile's directory, `.` for the root
//! package) or `workspace` (reserved for the workspace increment). `hash` is
//! `sha256:<lowercase-hex>` from [`crate::manifest::package_hash`].
//!
//! [`verify`] is the graph check: with `--locked`, an absent or structurally
//! different lockfile is **E4408** and a recorded hash that differs from the
//! current source digest is **E4409**. A malformed lockfile is **E4401**
//! regardless of `--locked`. Without `--locked` the lockfile is parsed (so
//! corruption is still reported) but no drift is reported and no file is
//! written; updating it is a later increment.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Component, Path, PathBuf};

use diag::Diagnostic;
use span::{BytePos, SourceId, SourceMap, Span};
use symbol::{sym, Symbol};

use crate::graph::PackageGraph;
use crate::manifest::{json, valid_package_name, INVALID_METADATA};
use crate::version::Version;
use span::hash::portable;

/// The lockfile name (design §20).
pub const LOCKFILE_FILE: &str = "tn.lock";

const LOCKFILE_DRIFT: &str = "E4408";
const CONTENT_MISMATCH: &str = "E4409";
const FORMAT_VERSION: &str = "1";

/// One resolved package recorded in `tn.lock`.
#[derive(Clone, Debug)]
pub struct LockedPackage {
    pub name: Symbol,
    pub version: Version,
    pub source: LockedSource,
    pub hash: String,
    pub dependencies: Vec<LockedDependency>,
    /// Span of the whole entry (`None` when built from a resolved graph).
    pub span: Option<Span>,
    /// Span of the `hash` string (`None` when built from a resolved graph).
    pub hash_span: Option<Span>,
}

/// One resolved dependency of a locked package, by canonical identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockedDependency {
    pub name: Symbol,
    pub version: Version,
    pub source: LockedSource,
}

/// Where a locked package's source comes from (design §24).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LockedSource {
    /// A directory relative to the lockfile's directory.
    Path(PathBuf),
    /// A workspace member; reserved until workspace resolution lands.
    Workspace,
}

/// The parsed contents of one `tn.lock`.
#[derive(Clone, Debug)]
pub struct Lockfile {
    pub packages: Vec<LockedPackage>,
}

impl Lockfile {
    /// The canonical lockfile for `graph`, with sources expressed relative to
    /// `lock_dir` (the root package's directory).
    pub fn from_graph(graph: &PackageGraph, lock_dir: &Path) -> Lockfile {
        let mut packages: Vec<LockedPackage> = graph
            .iter()
            .map(|package| {
                let mut dependencies: Vec<LockedDependency> = package
                    .dependencies
                    .iter()
                    .filter_map(|dependency| {
                        let target = graph.get(dependency.resolved?);
                        Some(LockedDependency {
                            name: target.metadata.name.clone(),
                            version: target.metadata.version.clone(),
                            source: LockedSource::Path(relative_path(lock_dir, &target.root)),
                        })
                    })
                    .collect();
                dependencies.sort_by(compare_dependencies);
                dependencies.dedup();
                LockedPackage {
                    name: package.metadata.name.clone(),
                    version: package.metadata.version.clone(),
                    source: LockedSource::Path(relative_path(lock_dir, &package.root)),
                    hash: package.content_hash.clone().unwrap_or_default(),
                    dependencies,
                    span: None,
                    hash_span: None,
                }
            })
            .collect();
        packages.sort_by(compare_packages);
        Lockfile { packages }
    }

    /// Writes the canonical rendering of `graph` to `tn.lock` in `lock_dir` (the
    /// root manifest's directory; the workspace root for a workspace),
    /// replacing any existing file. Returns the written path; the caller
    /// reports IO failures. See phase-44 §13 (rev 11).
    pub fn write(graph: &PackageGraph, lock_dir: &Path) -> Result<PathBuf, String> {
        let path = lock_dir.join(LOCKFILE_FILE);
        let contents = Lockfile::from_graph(graph, lock_dir).to_json();
        // CR-pkg-03: stage beside the target and rename into place, so a reader
        // (or a crash) never observes a half-written lockfile.
        let staged = lock_dir.join(format!(".{LOCKFILE_FILE}.{}.tmp", std::process::id()));
        std::fs::write(&staged, contents)
            .map_err(|error| format!("cannot write `{}`: {error}", staged.display()))?;
        match std::fs::rename(&staged, &path) {
            Ok(()) => Ok(path),
            Err(error) => {
                let _ = std::fs::remove_file(&staged);
                Err(format!("cannot write `{}`: {error}", path.display()))
            }
        }
    }

    /// Renders the canonical lockfile text. Deterministic for a given model.
    pub fn to_json(&self) -> String {
        let mut out = String::from("{\n  \"version\": 1,\n  \"packages\": [");
        if self.packages.is_empty() {
            out.push_str("]\n}\n");
            return out;
        }
        out.push('\n');
        for (index, package) in self.packages.iter().enumerate() {
            out.push_str("    {\n");
            let _ = writeln!(out, "      \"name\": {},", json_string(&package.name));
            let _ = writeln!(
                out,
                "      \"version\": {},",
                json_string(&package.version.to_string())
            );
            let _ = writeln!(
                out,
                "      \"source\": {},",
                json_string(&source_text(&package.source))
            );
            let _ = writeln!(out, "      \"hash\": {},", json_string(&package.hash));
            if package.dependencies.is_empty() {
                out.push_str("      \"dependencies\": []\n");
            } else {
                out.push_str("      \"dependencies\": [\n");
                for (dep_index, dependency) in package.dependencies.iter().enumerate() {
                    let comma = if dep_index + 1 < package.dependencies.len() {
                        ","
                    } else {
                        ""
                    };
                    let _ = writeln!(
                        out,
                        "        {{ \"name\": {}, \"version\": {}, \"source\": {} }}{comma}",
                        json_string(&dependency.name),
                        json_string(&dependency.version.to_string()),
                        json_string(&source_text(&dependency.source))
                    );
                }
                out.push_str("      ]\n");
            }
            let comma = if index + 1 < self.packages.len() {
                ","
            } else {
                ""
            };
            let _ = writeln!(out, "    }}{comma}");
        }
        out.push_str("  ]\n}\n");
        out
    }
}

/// Verifies `tn.lock` against the resolved graph. See the module docs for the
/// `--locked` and `--malformed` behavior.
pub fn verify(sm: &mut SourceMap, graph: &PackageGraph, locked: bool) -> Vec<Diagnostic> {
    verify_with_fs(sm, graph, locked, &crate::fs::Host)
}

/// Verify a lock from the same read-only input tree as the package graph.
pub fn verify_with_fs(
    sm: &mut SourceMap,
    graph: &PackageGraph,
    locked: bool,
    fs: &dyn crate::fs::FileSystem,
) -> Vec<Diagnostic> {
    if graph.is_synthetic() {
        return Vec::new();
    }
    let root = graph.get(graph.root());
    let lock_path = root.root.join(LOCKFILE_FILE);
    if !fs.is_file(&lock_path) {
        if !locked {
            return Vec::new();
        }
        let mut diagnostic = Diagnostic::error(
            LOCKFILE_DRIFT,
            format!(
                "`tn.lock` is out of date: `{}` does not exist",
                lock_path.display()
            ),
        );
        if let Some(span) = root.manifest_span {
            diagnostic = diagnostic.with_primary(span, "expected a lockfile beside this manifest");
        }
        return vec![diagnostic.with_note(Diagnostic::note(
            "`--locked` requires `tn.lock` to record the resolved package graph",
        ))];
    }
    let text = match fs.read_to_string(&lock_path) {
        Ok(text) => text,
        Err(error) => {
            return vec![Diagnostic::error(
                INVALID_METADATA,
                format!("cannot read `{}`: {error}", lock_path.display()),
            )]
        }
    };
    let src = sm.add(lock_path.to_string_lossy().into_owned(), text.clone());
    let recorded = match parse(src, &text) {
        Ok(lockfile) => lockfile,
        Err(diagnostics) => return diagnostics,
    };
    if !locked {
        return Vec::new();
    }
    compare(graph, &root.root, &recorded, src)
}

/// The `--locked` comparison: structural drift is **E4408**, and a content
/// hash that differs for an otherwise matching entry is **E4409**.
fn compare(
    graph: &PackageGraph,
    lock_dir: &Path,
    recorded: &Lockfile,
    src: SourceId,
) -> Vec<Diagnostic> {
    let current = Lockfile::from_graph(graph, lock_dir);
    let mut recorded = recorded.packages.clone();
    recorded.sort_by(compare_packages);

    let mut diagnostics = Vec::new();
    let mut left = 0;
    let mut right = 0;
    while left < recorded.len() || right < current.packages.len() {
        let name = match (recorded.get(left), current.packages.get(right)) {
            (Some(a), Some(b)) => {
                if a.name <= b.name {
                    a.name.clone()
                } else {
                    b.name.clone()
                }
            }
            (Some(a), None) => a.name.clone(),
            (None, Some(b)) => b.name.clone(),
            (None, None) => break,
        };
        let mut recorded_group = Vec::new();
        while left < recorded.len() && recorded[left].name == name {
            recorded_group.push(recorded[left].clone());
            left += 1;
        }
        let mut current_group = Vec::new();
        while right < current.packages.len() && current.packages[right].name == name {
            current_group.push(current.packages[right].clone());
            right += 1;
        }
        compare_group(&recorded_group, &current_group, src, &mut diagnostics);
    }
    diagnostics
}

/// Compares one canonical package name's entries; versions are paired in order
/// so a changed version reads as one drift diagnostic rather than an
/// add/remove pair.
fn compare_group(
    recorded: &[LockedPackage],
    current: &[LockedPackage],
    src: SourceId,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut recorded: Vec<&LockedPackage> = recorded.iter().collect();
    recorded.sort_by(|a, b| compare_packages(a, b));
    let mut current: Vec<&LockedPackage> = current.iter().collect();
    current.sort_by(|a, b| compare_packages(a, b));

    for index in 0..recorded.len().max(current.len()) {
        match (recorded.get(index), current.get(index)) {
            (Some(recorded_package), Some(current_package)) => {
                let span = entry_span(recorded_package, src);
                if recorded_package.version != current_package.version {
                    diagnostics.push(
                        Diagnostic::error(
                            LOCKFILE_DRIFT,
                            format!(
                                "package `{}` is version `{}` in `tn.lock` but resolves to `{}`",
                                current_package.name,
                                recorded_package.version,
                                current_package.version
                            ),
                        )
                        .with_primary(span, "the recorded version no longer matches"),
                    );
                } else if recorded_package.source != current_package.source {
                    diagnostics.push(
                        Diagnostic::error(
                            LOCKFILE_DRIFT,
                            format!(
                                "package `{}` records source `{}` in `tn.lock` but resolves from `{}`",
                                display(current_package),
                                source_text(&recorded_package.source),
                                source_text(&current_package.source)
                            ),
                        )
                        .with_primary(span, "the recorded source no longer matches"),
                    );
                } else {
                    compare_entry(recorded_package, current_package, span, diagnostics);
                }
            }
            (Some(recorded_package), None) => {
                diagnostics.push(
                    Diagnostic::error(
                        LOCKFILE_DRIFT,
                        format!(
                            "package `{}` is recorded in `tn.lock` but is not part of the resolved graph",
                            display(recorded_package)
                        ),
                    )
                    .with_primary(entry_span(recorded_package, src), "recorded here"),
                );
            }
            (None, Some(current_package)) => {
                diagnostics.push(
                    Diagnostic::error(
                        LOCKFILE_DRIFT,
                        format!(
                            "package `{}` is missing from `tn.lock`",
                            display(current_package)
                        ),
                    )
                    .with_primary(file_span(src), "the resolved graph contains this package"),
                );
            }
            (None, None) => {}
        }
    }
}

fn compare_entry(
    recorded: &LockedPackage,
    current: &LockedPackage,
    span: Span,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if recorded.dependencies != current.dependencies {
        diagnostics.push(
            Diagnostic::error(
                LOCKFILE_DRIFT,
                format!(
                    "the dependencies recorded for `{}` do not match the resolved graph",
                    display(current)
                ),
            )
            .with_primary(span, "recorded dependencies differ")
            .with_note(Diagnostic::note(format!(
                "recorded: {}",
                dependency_list(&recorded.dependencies)
            )))
            .with_note(Diagnostic::note(format!(
                "resolved: {}",
                dependency_list(&current.dependencies)
            ))),
        );
    } else if recorded.hash != current.hash {
        diagnostics.push(
            Diagnostic::error(
                CONTENT_MISMATCH,
                format!("content hash mismatch for package `{}`", display(current)),
            )
            .with_primary(
                recorded.hash_span.unwrap_or(span),
                "the source no longer matches the locked content",
            )
            .with_note(Diagnostic::note(format!(
                "recorded hash: {}",
                recorded.hash
            )))
            .with_note(Diagnostic::note(format!("current hash:  {}", current.hash))),
        );
    }
}

/// Parses one `tn.lock`, returning every diagnostic on failure.
fn parse(src: SourceId, text: &str) -> Result<Lockfile, Vec<Diagnostic>> {
    let root = match json::parse(text) {
        Ok(value) => value,
        Err(error) => return Err(vec![invalid(span_at(src, error.offset), error.message)]),
    };
    let Some(entries) = root.object() else {
        return Err(vec![invalid(
            span_of(src, &root),
            "`tn.lock` must be a JSON object",
        )]);
    };

    let mut parser = LockParser {
        src,
        diagnostics: Vec::new(),
    };
    let mut saw_version = false;
    let mut packages = None;
    for (key, value) in entries {
        match key.name.as_str() {
            "version" => {
                saw_version = true;
                let is_one =
                    matches!(&value.kind, json::Kind::Number(number) if number == FORMAT_VERSION);
                if !is_one {
                    parser.error(
                        span_of(src, value),
                        format!("`version` must be the number {FORMAT_VERSION}"),
                    );
                }
            }
            "packages" => packages = Some(value),
            other => parser.error(
                span_range(src, key.start, key.end),
                format!("unknown field `{other}` in `tn.lock`"),
            ),
        }
    }
    if !saw_version {
        parser.error(
            span_range(src, 0, 0),
            "missing required field `version` in `tn.lock`",
        );
    }

    let mut out = Vec::new();
    match packages {
        Some(value) => match value.array() {
            Some(items) => {
                for item in items {
                    if let Some(package) = parser.package(item) {
                        out.push(package);
                    }
                }
            }
            None => parser.error(
                span_of(src, value),
                "`packages` must be an array of package entries",
            ),
        },
        None => parser.error(
            span_range(src, 0, 0),
            "missing required field `packages` in `tn.lock`",
        ),
    }

    let mut seen = HashSet::new();
    for package in &out {
        let key = (
            package.name.clone(),
            package.version.to_string(),
            source_text(&package.source),
        );
        if !seen.insert(key) {
            parser.error(
                package.span.unwrap_or_else(|| file_span(src)),
                format!(
                    "duplicate package entry `{}` in `tn.lock`",
                    display(package)
                ),
            );
        }
    }

    if !parser.diagnostics.is_empty() {
        return Err(parser.diagnostics);
    }
    Ok(Lockfile { packages: out })
}

struct LockParser {
    src: SourceId,
    diagnostics: Vec<Diagnostic>,
}

impl LockParser {
    fn error(&mut self, span: Span, message: impl Into<String>) {
        self.diagnostics.push(invalid(span, message));
    }

    fn package(&mut self, value: &json::Value) -> Option<LockedPackage> {
        let Some(entries) = value.object() else {
            self.error(span_of(self.src, value), "package entries must be objects");
            return None;
        };
        let span = span_of(self.src, value);
        let mut name = None;
        let mut version = None;
        let mut source = None;
        let mut hash = None;
        let mut hash_span = None;
        let mut dependencies = None;
        for (key, field) in entries {
            match key.name.as_str() {
                "name" => name = self.name_field(field),
                "version" => version = self.version_field(field),
                "source" => source = self.source_field(field),
                "hash" => {
                    hash_span = Some(span_of(self.src, field));
                    hash = self.hash_field(field);
                }
                "dependencies" => dependencies = Some(self.dependencies_field(field)),
                other => self.error(
                    span_range(self.src, key.start, key.end),
                    format!("unknown field `{other}` in a `tn.lock` package"),
                ),
            }
        }
        if name.is_none() {
            self.error(span, "package entry is missing `name`");
        }
        if version.is_none() {
            self.error(span, "package entry is missing `version`");
        }
        if source.is_none() {
            self.error(span, "package entry is missing `source`");
        }
        if hash.is_none() {
            self.error(span, "package entry is missing `hash`");
        }
        let dependencies = match dependencies {
            Some(dependencies) => dependencies,
            None => {
                self.error(span, "package entry is missing `dependencies`");
                Vec::new()
            }
        };
        Some(LockedPackage {
            name: name?,
            version: version?,
            source: source?,
            hash: hash?,
            dependencies,
            span: Some(span),
            hash_span,
        })
    }

    fn name_field(&mut self, value: &json::Value) -> Option<Symbol> {
        let Some(text) = value.string() else {
            self.error(span_of(self.src, value), "`name` must be a string");
            return None;
        };
        if !valid_package_name(text) {
            self.error(
                span_of(self.src, value),
                format!("invalid package name `{text}` in `tn.lock`"),
            );
            return None;
        }
        Some(sym(text))
    }

    fn version_field(&mut self, value: &json::Value) -> Option<Version> {
        let Some(text) = value.string() else {
            self.error(span_of(self.src, value), "`version` must be a string");
            return None;
        };
        match Version::parse(text) {
            Ok(version) => Some(version),
            Err(reason) => {
                self.error(
                    span_of(self.src, value),
                    format!("invalid package version `{text}` in `tn.lock`: {reason}"),
                );
                None
            }
        }
    }

    fn source_field(&mut self, value: &json::Value) -> Option<LockedSource> {
        let Some(text) = value.string() else {
            self.error(span_of(self.src, value), "`source` must be a string");
            return None;
        };
        if text == "workspace" {
            return Some(LockedSource::Workspace);
        }
        if let Some(location) = text.strip_prefix("path+") {
            if !location.is_empty() {
                return Some(LockedSource::Path(PathBuf::from(location)));
            }
        }
        self.error(
            span_of(self.src, value),
            format!("invalid source `{text}`: expected `path+<location>` or `workspace`"),
        );
        None
    }

    fn hash_field(&mut self, value: &json::Value) -> Option<String> {
        let Some(text) = value.string() else {
            self.error(span_of(self.src, value), "`hash` must be a string");
            return None;
        };
        let valid = text.strip_prefix("sha256:").is_some_and(|hex| {
            hex.len() == 64
                && hex
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        });
        if !valid {
            self.error(
                span_of(self.src, value),
                format!("invalid hash `{text}`: expected `sha256:<64 lowercase hex digits>`"),
            );
            return None;
        }
        Some(text.to_string())
    }

    fn dependencies_field(&mut self, value: &json::Value) -> Vec<LockedDependency> {
        let Some(items) = value.array() else {
            self.error(
                span_of(self.src, value),
                "`dependencies` must be an array of dependency entries",
            );
            return Vec::new();
        };
        let mut out = Vec::new();
        for item in items {
            if let Some(dependency) = self.dependency(item) {
                out.push(dependency);
            }
        }
        out
    }

    fn dependency(&mut self, value: &json::Value) -> Option<LockedDependency> {
        let Some(entries) = value.object() else {
            self.error(
                span_of(self.src, value),
                "dependency entries must be objects",
            );
            return None;
        };
        let span = span_of(self.src, value);
        let mut name = None;
        let mut version = None;
        let mut source = None;
        for (key, field) in entries {
            match key.name.as_str() {
                "name" => name = self.name_field(field),
                "version" => version = self.version_field(field),
                "source" => source = self.source_field(field),
                other => self.error(
                    span_range(self.src, key.start, key.end),
                    format!("unknown field `{other}` in a `tn.lock` dependency"),
                ),
            }
        }
        if name.is_none() {
            self.error(span, "dependency entry is missing `name`");
        }
        if version.is_none() {
            self.error(span, "dependency entry is missing `version`");
        }
        if source.is_none() {
            self.error(span, "dependency entry is missing `source`");
        }
        Some(LockedDependency {
            name: name?,
            version: version?,
            source: source?,
        })
    }
}

fn invalid(span: Span, message: impl Into<String>) -> Diagnostic {
    Diagnostic::error(INVALID_METADATA, message).with_primary(span, "invalid lockfile")
}

fn display(package: &LockedPackage) -> String {
    format!("{}@{}", package.name, package.version)
}

fn dependency_list(dependencies: &[LockedDependency]) -> String {
    if dependencies.is_empty() {
        return "(none)".to_string();
    }
    dependencies
        .iter()
        .map(|dependency| {
            format!(
                "{}@{} [{}]",
                dependency.name,
                dependency.version,
                source_text(&dependency.source)
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn source_text(source: &LockedSource) -> String {
    match source {
        LockedSource::Path(path) => format!("path+{}", portable(path)),
        LockedSource::Workspace => "workspace".to_string(),
    }
}

fn entry_span(package: &LockedPackage, src: SourceId) -> Span {
    package.span.unwrap_or_else(|| file_span(src))
}

fn file_span(src: SourceId) -> Span {
    Span::new(src, BytePos(0), BytePos(0))
}

fn span_of(src: SourceId, value: &json::Value) -> Span {
    span_range(src, value.start, value.end)
}

fn span_at(src: SourceId, offset: usize) -> Span {
    span_range(src, offset, offset)
}

fn span_range(src: SourceId, start: usize, end: usize) -> Span {
    Span::new(src, BytePos(start as u32), BytePos(end as u32))
}

fn compare_packages(a: &LockedPackage, b: &LockedPackage) -> Ordering {
    a.name
        .cmp(&b.name)
        .then_with(|| compare_versions(&a.version, &b.version))
        .then_with(|| compare_sources(&a.source, &b.source))
}

fn compare_dependencies(a: &LockedDependency, b: &LockedDependency) -> Ordering {
    a.name
        .cmp(&b.name)
        .then_with(|| compare_versions(&a.version, &b.version))
        .then_with(|| compare_sources(&a.source, &b.source))
}

fn compare_versions(a: &Version, b: &Version) -> Ordering {
    (a.major, a.minor, a.patch)
        .cmp(&(b.major, b.minor, b.patch))
        .then_with(|| a.pre.cmp(&b.pre))
        .then_with(|| a.build.cmp(&b.build))
}

fn compare_sources(a: &LockedSource, b: &LockedSource) -> Ordering {
    match (a, b) {
        (LockedSource::Path(a), LockedSource::Path(b)) => portable(a).cmp(&portable(b)),
        (LockedSource::Workspace, LockedSource::Workspace) => Ordering::Equal,
        (LockedSource::Path(_), LockedSource::Workspace) => Ordering::Less,
        (LockedSource::Workspace, LockedSource::Path(_)) => Ordering::Greater,
    }
}

/// `to` expressed relative to `from` (both canonical). Falls back to the
/// absolute path when the two do not share a root, so lockfiles stay portable
/// within a project tree but never lie about a foreign location.
fn relative_path(from: &Path, to: &Path) -> PathBuf {
    let from_components: Vec<Component> = from.components().collect();
    let to_components: Vec<Component> = to.components().collect();
    let common = from_components
        .iter()
        .zip(to_components.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let rooted = |component: Option<&Component>| {
        matches!(component, Some(Component::Prefix(_) | Component::RootDir))
    };
    if rooted(to_components.get(common)) || rooted(from_components.get(common)) {
        return to.to_path_buf();
    }
    let mut out = PathBuf::new();
    for _ in common..from_components.len() {
        out.push("..");
    }
    for component in &to_components[common..] {
        out.push(component.as_os_str());
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}

fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", ch as u32);
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PackageResolution;
    use std::fs;
    use symbol::sym;

    const APP: &str = r#"{ "name": "app", "version": "0.2.0",
        "dependencies": { "lib": { "path": "../lib", "version": "^0.1.0" } } }"#;
    const LIB: &str = r#"{ "name": "lib", "version": "0.1.0" }"#;

    fn chain_files() -> Vec<(&'static str, &'static str)> {
        vec![
            ("app/main.tn", ""),
            ("app/package.tn.json", APP),
            ("lib/package.tn.json", LIB),
            (
                "lib/src/lib.tn",
                "export function value(): i32 { return 1; }\n",
            ),
        ]
    }

    fn tree(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("tn_tests")
            .join("phase44_lock")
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
        fs::canonicalize(&dir)
            .map(crate::graph::plain_path)
            .unwrap_or(dir)
    }

    fn resolve_root(dir: &Path, locked: bool) -> PackageResolution {
        let root_file = dir.join("app").join("main.tn");
        let mut sm = SourceMap::new();
        crate::resolve(&mut sm, &root_file.to_string_lossy(), locked)
    }

    fn chain_lock(name: &str) -> (PathBuf, Lockfile) {
        let dir = tree(name, &chain_files());
        let resolution = resolve_root(&dir, false);
        assert!(
            resolution.diagnostics.is_empty(),
            "{:?}",
            codes(&resolution)
        );
        let lock = Lockfile::from_graph(&resolution.graph, &dir.join("app"));
        (dir, lock)
    }

    fn codes(resolution: &PackageResolution) -> Vec<String> {
        resolution
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code.clone())
            .collect()
    }

    fn write_lock(dir: &Path, lock: &Lockfile) {
        fs::write(dir.join("app").join(LOCKFILE_FILE), lock.to_json()).unwrap();
    }

    fn verify_locked(name: &str, mutate: impl FnOnce(&mut Lockfile)) -> PackageResolution {
        let (dir, mut lock) = chain_lock(name);
        mutate(&mut lock);
        write_lock(&dir, &lock);
        resolve_root(&dir, true)
    }

    fn entry_mut<'a>(lock: &'a mut Lockfile, name: &str) -> &'a mut LockedPackage {
        lock.packages
            .iter_mut()
            .find(|package| package.name.as_ref() == name)
            .expect("package entry")
    }

    #[test]
    fn write_stages_and_renames_without_leaving_a_temporary() {
        let dir = tree("lock_write", &chain_files());
        let app = dir.join("app");
        let resolution = resolve_root(&dir, false);
        let path = Lockfile::write(&resolution.graph, &app).expect("write");
        assert_eq!(path, app.join(LOCKFILE_FILE));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"version\": 1"), "{text}");
        let temporary = |dir: &Path| -> Vec<String> {
            fs::read_dir(dir)
                .unwrap()
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| name.ends_with(".tmp"))
                .collect()
        };
        assert!(temporary(&app).is_empty(), "temporary file left behind");

        // A failing rename (the destination is a directory) cleans the staged
        // file up and leaves the previous state untouched.
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        let error = Lockfile::write(&resolution.graph, &app).expect_err("rename onto a directory");
        assert!(error.contains("cannot write"), "{error}");
        assert!(temporary(&app).is_empty(), "temporary file left on failure");
    }

    #[test]
    fn round_trips_through_parse() {
        let (dir, lock) = chain_lock("round_trip");
        let text = lock.to_json();
        write_lock(&dir, &lock);
        let mut sm = SourceMap::new();
        let src = sm.add("tn.lock", text.clone());
        let parsed = parse(src, &text).expect("parse");
        assert_eq!(parsed.to_json(), text);
        assert_eq!(parsed.packages.len(), 2);
        assert_eq!(parsed.packages[0].name.as_ref(), "app");
        assert_eq!(
            parsed.packages[0].source,
            LockedSource::Path(PathBuf::from("."))
        );
        assert_eq!(parsed.packages[1].name.as_ref(), "lib");
        assert_eq!(
            parsed.packages[1].source,
            LockedSource::Path(PathBuf::from("../lib"))
        );
        assert_eq!(parsed.packages[0].dependencies.len(), 1);
        assert_eq!(parsed.packages[0].dependencies[0].name.as_ref(), "lib");
        assert_eq!(
            parsed.packages[0].dependencies[0].source,
            LockedSource::Path(PathBuf::from("../lib"))
        );
        assert!(parsed.packages[0].hash.starts_with("sha256:"));
        assert_eq!(parsed.packages[0].hash.len(), "sha256:".len() + 64);
    }

    #[test]
    fn matching_lockfile_is_accepted() {
        let resolution = verify_locked("matching", |_| {});
        assert!(
            resolution.diagnostics.is_empty(),
            "{:?}",
            codes(&resolution)
        );
    }

    #[test]
    fn drift_without_locked_is_silent() {
        let (dir, mut lock) = chain_lock("silent_drift");
        entry_mut(&mut lock, "lib").version = Version::parse("9.9.9").unwrap();
        write_lock(&dir, &lock);
        let resolution = resolve_root(&dir, false);
        assert!(
            resolution.diagnostics.is_empty(),
            "{:?}",
            codes(&resolution)
        );
    }

    #[test]
    fn missing_package_reports_e4408() {
        let resolution = verify_locked("missing_pkg", |lock| {
            lock.packages
                .retain(|package| package.name.as_ref() != "lib");
        });
        assert_eq!(codes(&resolution), vec![LOCKFILE_DRIFT]);
        assert!(
            resolution.diagnostics[0].message.contains("missing from"),
            "{}",
            resolution.diagnostics[0].message
        );
    }

    #[test]
    fn extra_package_reports_e4408() {
        let resolution = verify_locked("extra_pkg", |lock| {
            lock.packages.push(LockedPackage {
                name: sym("ghost"),
                version: Version::parse("1.0.0").unwrap(),
                source: LockedSource::Path(PathBuf::from("../ghost")),
                hash: format!("sha256:{}", "0".repeat(64)),
                dependencies: Vec::new(),
                span: None,
                hash_span: None,
            });
        });
        assert_eq!(codes(&resolution), vec![LOCKFILE_DRIFT]);
        assert!(
            resolution.diagnostics[0].message.contains("ghost@1.0.0"),
            "{}",
            resolution.diagnostics[0].message
        );
    }

    #[test]
    fn changed_version_reports_e4408() {
        let resolution = verify_locked("changed_version", |lock| {
            entry_mut(lock, "lib").version = Version::parse("9.9.9").unwrap();
        });
        assert_eq!(codes(&resolution), vec![LOCKFILE_DRIFT]);
        assert!(
            resolution.diagnostics[0].message.contains("9.9.9"),
            "{}",
            resolution.diagnostics[0].message
        );
    }

    #[test]
    fn changed_source_reports_e4408() {
        let resolution = verify_locked("changed_source", |lock| {
            entry_mut(lock, "lib").source = LockedSource::Path(PathBuf::from("../elsewhere"));
        });
        assert_eq!(codes(&resolution), vec![LOCKFILE_DRIFT]);
        assert!(
            resolution.diagnostics[0].message.contains("elsewhere"),
            "{}",
            resolution.diagnostics[0].message
        );
    }

    #[test]
    fn changed_dependencies_report_e4408() {
        let resolution = verify_locked("changed_deps", |lock| {
            entry_mut(lock, "app").dependencies.clear();
        });
        assert_eq!(codes(&resolution), vec![LOCKFILE_DRIFT]);
        assert!(
            resolution.diagnostics[0].message.contains("dependencies"),
            "{}",
            resolution.diagnostics[0].message
        );
    }

    #[test]
    fn changed_hash_reports_e4409() {
        let resolution = verify_locked("changed_hash", |lock| {
            entry_mut(lock, "lib").hash = format!("sha256:{}", "0".repeat(64));
        });
        assert_eq!(codes(&resolution), vec![CONTENT_MISMATCH]);
        assert!(
            resolution.diagnostics[0].message.contains("lib@0.1.0"),
            "{}",
            resolution.diagnostics[0].message
        );
    }

    #[test]
    fn absent_lockfile_reports_e4408_when_locked() {
        let dir = tree("absent_lock", &chain_files());
        let resolution = resolve_root(&dir, true);
        assert_eq!(codes(&resolution), vec![LOCKFILE_DRIFT]);
    }

    #[test]
    fn malformed_lockfile_reports_e4401() {
        let cases = [
            "{",
            "[]",
            r#"{ "version": 2, "packages": [] }"#,
            r#"{ "packages": [] }"#,
        ];
        for (index, text) in cases.iter().enumerate() {
            let dir = tree(&format!("bad_lock_{index}"), &chain_files());
            fs::write(dir.join("app").join(LOCKFILE_FILE), text).unwrap();
            let resolution = resolve_root(&dir, false);
            assert_eq!(codes(&resolution), vec![INVALID_METADATA], "{text}");
        }
    }

    #[test]
    fn bad_lockfile_fields_report_e4401() {
        let (dir, lock) = chain_lock("bad_fields");
        let text = lock.to_json().replace(
            "\"source\": \"path+../lib\",",
            "\"source\": \"registry+bad\",",
        );
        fs::write(dir.join("app").join(LOCKFILE_FILE), text).unwrap();
        let resolution = resolve_root(&dir, false);
        assert!(!resolution.diagnostics.is_empty());
        assert!(
            codes(&resolution)
                .iter()
                .all(|code| code == INVALID_METADATA),
            "{:?}",
            codes(&resolution)
        );
    }

    #[test]
    fn content_hash_tracks_selected_files() {
        let dir = tree("hash_inputs", &chain_files());
        let first = crate::manifest::package_hash(&dir.join("lib")).unwrap();
        let second = crate::manifest::package_hash(&dir.join("lib")).unwrap();
        assert_eq!(first, second);

        fs::write(dir.join("lib").join("notes.txt"), "not source").unwrap();
        assert_eq!(
            first,
            crate::manifest::package_hash(&dir.join("lib")).unwrap()
        );

        fs::create_dir_all(dir.join("lib").join("target")).unwrap();
        fs::write(
            dir.join("lib").join("target").join("ignored.tn"),
            "function x(): void {}\n",
        )
        .unwrap();
        assert_eq!(
            first,
            crate::manifest::package_hash(&dir.join("lib")).unwrap()
        );

        fs::write(
            dir.join("lib").join("src").join("lib.tn"),
            "export function value(): i32 { return 2; }\n",
        )
        .unwrap();
        let third = crate::manifest::package_hash(&dir.join("lib")).unwrap();
        assert_ne!(first, third);

        fs::write(dir.join("lib").join("extra.tn"), "").unwrap();
        let fourth = crate::manifest::package_hash(&dir.join("lib")).unwrap();
        assert_ne!(third, fourth);
    }

    #[test]
    fn committed_chain_lockfile_is_current() {
        let fixture = fs::canonicalize(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("..")
                .join("tests")
                .join("packages")
                .join("chain"),
        )
        .map(crate::graph::plain_path)
        .unwrap();
        let mut sm = SourceMap::new();
        let root_file = fixture.join("app").join("main.tn");
        let resolution = crate::resolve(&mut sm, &root_file.to_string_lossy(), false);
        assert!(resolution.diagnostics.is_empty());
        let lock = Lockfile::from_graph(&resolution.graph, &fixture.join("app"));
        let committed = fs::read_to_string(fixture.join("app").join(LOCKFILE_FILE))
            .expect("committed chain lockfile")
            .replace("\r\n", "\n");
        assert_eq!(committed, lock.to_json());
    }

    const WS_ROOT: &str = r#"{ "name": "ws", "version": "0.1.0", "private": true,
        "workspaces": ["app", "tools/*"] }"#;

    fn workspace_files() -> Vec<(&'static str, &'static str)> {
        vec![
            ("ws/main.tn", ""),
            ("ws/package.tn.json", WS_ROOT),
            ("ws/app/main.tn", ""),
            (
                "ws/app/package.tn.json",
                r#"{ "name": "app", "version": "0.1.0" }"#,
            ),
            (
                "ws/tools/tool_a/package.tn.json",
                r#"{ "name": "tool-a", "version": "0.1.0" }"#,
            ),
        ]
    }

    fn resolve_file(dir: &Path, file: &str, locked: bool) -> PackageResolution {
        let root_file = dir.join(file);
        let mut sm = SourceMap::new();
        crate::resolve(&mut sm, &root_file.to_string_lossy(), locked)
    }

    #[test]
    fn workspace_lockfile_covers_members() {
        let dir = tree("ws_cover", &workspace_files());
        let resolution = resolve_file(&dir, "ws/main.tn", false);
        assert!(
            resolution.diagnostics.is_empty(),
            "{:?}",
            codes(&resolution)
        );
        assert_eq!(resolution.graph.len(), 3);
        let lock = Lockfile::from_graph(&resolution.graph, &dir.join("ws"));
        let text = lock.to_json();
        assert!(text.contains("\"name\": \"ws\""), "{text}");
        assert!(text.contains("\"name\": \"app\""), "{text}");
        assert!(text.contains("\"name\": \"tool-a\""), "{text}");
        assert!(text.contains("path+tools/tool_a"), "{text}");
        assert!(text.contains("path+."), "{text}");
        fs::write(dir.join("ws").join(LOCKFILE_FILE), text).unwrap();
        let locked = resolve_file(&dir, "ws/main.tn", true);
        assert!(locked.diagnostics.is_empty(), "{:?}", codes(&locked));
    }

    #[test]
    fn workspace_member_drift_reports_e4408() {
        let dir = tree("ws_drift", &workspace_files());
        let resolution = resolve_file(&dir, "ws/main.tn", false);
        let mut lock = Lockfile::from_graph(&resolution.graph, &dir.join("ws"));
        entry_mut(&mut lock, "tool-a").version = Version::parse("9.9.9").unwrap();
        fs::write(dir.join("ws").join(LOCKFILE_FILE), lock.to_json()).unwrap();
        let locked = resolve_file(&dir, "ws/main.tn", true);
        assert_eq!(codes(&locked), vec![LOCKFILE_DRIFT]);
    }

    #[test]
    fn workspace_missing_lockfile_reports_e4408_when_locked() {
        let dir = tree("ws_absent", &workspace_files());
        let locked = resolve_file(&dir, "ws/main.tn", true);
        assert_eq!(codes(&locked), vec![LOCKFILE_DRIFT]);
    }

    #[test]
    fn member_invocation_uses_shared_lockfile() {
        let dir = tree("ws_member_lock", &workspace_files());
        let resolution = resolve_file(&dir, "ws/main.tn", false);
        let lock = Lockfile::from_graph(&resolution.graph, &dir.join("ws"));
        fs::write(dir.join("ws").join(LOCKFILE_FILE), lock.to_json()).unwrap();
        let locked = resolve_file(&dir, "ws/app/main.tn", true);
        assert!(locked.diagnostics.is_empty(), "{:?}", codes(&locked));
        assert!(!dir.join("ws").join("app").join(LOCKFILE_FILE).exists());
    }

    #[test]
    fn member_local_lockfile_does_not_satisfy_locked() {
        let dir = tree("ws_member_local", &workspace_files());
        let resolution = resolve_file(&dir, "ws/main.tn", false);
        let lock = Lockfile::from_graph(&resolution.graph, &dir.join("ws"));
        fs::write(
            dir.join("ws").join("app").join(LOCKFILE_FILE),
            lock.to_json(),
        )
        .unwrap();
        let locked = resolve_file(&dir, "ws/app/main.tn", true);
        assert_eq!(codes(&locked), vec![LOCKFILE_DRIFT]);
    }
}
