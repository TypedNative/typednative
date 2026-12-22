//! Analysis configuration (the compiler-side subset of the driver's CLI).
//!
//! The analysis crate never chooses a build action, backend or output path.
//! The caller passes the target facts and the semantic switches; the defaults
//! are the driver's `tn check` defaults.

use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct AnalysisOptions {
    /// Stop after name resolution and the prelude checks, before the type check (F0b: the
    /// `tn lint trusted` listing needs the resolution only). The trusted declarations are then
    /// read with `Project::resolved_trusted`.
    pub stop_after_resolution: bool,
    /// `--target-triple` (`None` = the host profile).
    pub target_triple: Option<String>,
    /// `--target-cpu` (`None` = no `-march`).
    pub target_cpu: Option<String>,
    /// `--target-feature` entries, in order.
    pub target_features: Vec<(String, bool)>,
    /// The target's native `f32` SIMD lane count (`link::native_simd_lanes`
    /// answers this for the driver). The default is the AVX2/AArch64 width;
    /// callers that need an exact lower bound pass the target value.
    pub native_simd_lanes: i64,
    pub partial_moves: bool,
    pub no_gc: bool,
    pub strict_memory: bool,
    pub deny_unknown_attrs: bool,
    pub deny_trusted: bool,
    pub trusted_budget: Option<u32>,
    /// `--locked`: require `tn.lock` to match the resolved package graph.
    pub locked: bool,
    /// `import c` include roots and preprocessor options (Phase 49C).
    pub c_include_paths: Vec<String>,
    pub c_defines: Vec<(String, Option<String>)>,
    pub c_std: Option<String>,
    pub c_lang: Option<String>,
    pub c_sysroot: Option<String>,
    /// The action-cache directory `import c` may write; `None` uses the
    /// compiler's default cache location when the generator is added.
    pub cache_dir: Option<PathBuf>,
    /// A `--shared` build never builds the hosts that link it; the analysis
    /// only validates declarations, so this is passed through to the graph
    /// lowering in a later slice.
    pub shared: bool,
    pub require_hermetic: bool,
    pub allow_dependency_actions: bool,
    /// Phase 56 rev 18: an editor opt-in that lets `rename` edit a
    /// dependency package's real source files. A synthetic/generated source
    /// (the embedded standard library) still refuses the edit.
    pub rename_outside_root_package: bool,
    /// Phase 56 rev 18: an editor opt-in that makes a rename of an interface
    /// contract split a shared implementer (a method that fills unrelated
    /// same-name interfaces) by duplicating it, instead of renaming both
    /// interfaces together.
    pub rename_split_shared_implementers: bool,
    /// F0b: a text filter applied to every loaded source (the driver passes
    /// `native_tests::strip_for_build` for an ordinary build). `None` keeps the
    /// text unchanged, which is the editor and `tn check` default.
    pub text_filter: Option<fn(&str) -> String>,
    /// F0b: the persisted build generation state shared with the driver. When
    /// present, the analysis reuses and updates it (generated namespace roots
    /// recorded by a previous build); `None` starts a fresh state. The mutex
    /// keeps `AnalysisOptions` `Send + Sync`, which the LSP backend requires.
    pub generations: Option<std::sync::Arc<std::sync::Mutex<build::GenerationState>>>,
    /// F0b: `tn build` prunes stale generated namespaces; a read-only command
    /// generates what it needs but never removes another run's output.
    pub prune_generated: bool,
    /// Phase 44 §26: the names of the scopes the program's target declares (`project` included).
    /// When present, a string-literal `open_scope` argument outside it is **E4441**; `None`
    /// (the editor, a check without a build target) does not check it.
    pub scope_names: Option<Vec<String>>,
}

impl Default for AnalysisOptions {
    fn default() -> AnalysisOptions {
        AnalysisOptions {
            stop_after_resolution: false,
            target_triple: None,
            target_cpu: None,
            target_features: Vec::new(),
            native_simd_lanes: 8,
            partial_moves: false,
            no_gc: false,
            strict_memory: false,
            deny_unknown_attrs: false,
            deny_trusted: false,
            trusted_budget: None,
            locked: false,
            c_include_paths: Vec::new(),
            c_defines: Vec::new(),
            c_std: None,
            c_lang: None,
            c_sysroot: None,
            cache_dir: None,
            shared: false,
            require_hermetic: false,
            allow_dependency_actions: false,
            rename_outside_root_package: false,
            rename_split_shared_implementers: false,
            text_filter: None,
            generations: None,
            prune_generated: false,
            scope_names: None,
        }
    }
}
