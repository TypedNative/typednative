//! F0b: `tn build`/`tn run` consume the analysis result for the ordinary
//! source-only path. Build-action execution, codegen and linking stay in the
//! driver.
//!
//! The analysis re-runs package/build-graph evaluation and the `import c`
//! pre-discovery stage. The driver's persisted [`build::GenerationState`] is
//! shared with it, so a generated namespace recorded by a previous build is
//! visible (and a new one is persisted after the run). Native-test bodies are
//! blanked through the analysis text filter, exactly as the old pipeline's
//! loader filter did.
//!
//! The path is deliberately conservative: surfaces that still need the old
//! pipeline (dumps, `tn lint`, `--keep-native-tests`, `--emit-c` and the frozen
//! C backend) are rejected by [`applicable`] or fall back here before the
//! caller's state is touched. `--trusted-report` is answered from the analysis
//! result (Phase 56 rev 71).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use analysis::{AnalysisOptions, Overlay};
use diag::Handler;
use span::SourceMap;

use crate::cli::{Backend, Command, Options};

/// Whether the driver may run the build/run front end through the analysis.
/// The caller passes the already-lowered build facts so this check adds no work.
pub(crate) fn applicable(opts: &Options) -> bool {
    matches!(opts.command, Command::Build | Command::Run)
        && opts.backend == Backend::Llvm
        && opts.input.is_some()
        && !opts.emit_tokens
        && !opts.emit_ast
        && !opts.emit_hir
        && !opts.emit_mir
        && !opts.emit_resolution
        && !opts.emit_alias
        && !opts.emit_loops
        && !opts.emit_c
        && !opts.emit_build_graph
        && !opts.emit_namespace_roots
        && !opts.explain_memory
        && !opts.explain_parallel
        && opts.lint.is_none()
}

/// Runs the analysis over `opts.input`. On success it replaces the session's
/// source map, emits the diagnostics and codegens/links the program; it
/// returns `true`. `false` means the caller must use the old pipeline and the
/// session state was left untouched.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run(
    sm: &mut SourceMap,
    handler: &Handler,
    files: &mut HashMap<String, String>,
    generations: &mut build::GenerationState,
    opts: &Options,
    target: &link::Target,
    package_output: Option<&Path>,
    abi_baseline: Option<&Path>,
    native_simd_lanes: i64,
) -> bool {
    let input = opts
        .input
        .clone()
        .expect("the caller checked that the input is present");
    // Phase 44 §26: the scopes this program's target declares (`project` always).
    let scope_names: Vec<String> = if target.scopes.is_empty() {
        vec!["project".to_string()]
    } else {
        target.scopes.iter().map(|(name, _)| name.clone()).collect()
    };
    let analysis_options = analysis_options(opts, generations, native_simd_lanes, scope_names);

    let shared = analysis_options
        .generations
        .clone()
        .expect("the build path always shares its generation state");
    // The driver may have replaced the root's text in the session (native-test mode builds
    // a generated dispatcher; a normal build blanks the test functions), so the analysis
    // starts from the session's text and not from the file on disk.
    let mut overlay = Overlay::default();
    if let Some(file) = sm.files().filter(|file| file.name() == input).last() {
        overlay.set(&input, file.text());
    }
    let outcome =
        crate::daemon::analyze(analysis::Project::new(&input, analysis_options), &overlay);
    // The analysis may have recorded a generated namespace; keep it even when
    // the result falls back or reports an error.
    *generations = match Arc::try_unwrap(shared) {
        Ok(state) => state
            .into_inner()
            .unwrap_or_else(|error| error.into_inner()),
        Err(shared) => shared
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone(),
    };

    let semantic = match outcome {
        Ok(semantic) => semantic,
        Err(panic) => {
            handler.emit(
                diag::Diagnostic::error(
                    "E9000",
                    format!("internal compiler error during analysis: {}", panic.message),
                )
                .unlocated(),
            );
            return true;
        }
    };

    // Owner destination receipts need the canonical pre-storage legacy pass
    // sequence. Fall back before consuming sources/diagnostics or emitting code.
    if semantic.frontend.data.as_ref().is_some_and(|data| {
        crate::pipeline::experimental_mode(
            opts,
            "TN_EXPERIMENTAL_OWNER_SLOTS",
            !data.check.tables.experimental_owner_return_slots.is_empty(),
        ) != 0
    }) {
        return false;
    }
    let frontend = &semantic.frontend;
    let root_src = match frontend.source_id(Path::new(&input)) {
        Some(source) => source,
        None => return false,
    };
    let frontend_error = frontend
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.level == diag::Level::Error);
    let diagnostics = frontend.diagnostics.clone();
    let data = frontend.data.as_ref();
    let mir = semantic.mir.as_ref();
    let mut all = diagnostics;
    all.extend(semantic.diagnostics.iter().cloned());

    *sm = frontend.sources.clone();
    for diagnostic in &all {
        handler.emit(diagnostic.clone());
    }
    if std::env::var_os("TN_F0B_TRACE").is_some() {
        eprintln!("f0b: build/run front end and semantic stages ran through analysis::Project");
    }
    let Some(data) = data else {
        return true;
    };
    // The old pipeline prints the listing after the checker and before HIR; a
    // semantic-stage error therefore does not suppress it, while a front-end
    // error does.
    if opts.trusted_report && !frontend_error {
        crate::pipeline::print_trusted(&data.defs, &data.resolution.trusted);
    }
    if handler.error_count() > 0 {
        return true;
    }
    let Some(mir) = mir else {
        return true;
    };
    if !crate::pipeline::validate_entry(
        &data.flat_ast,
        &data.check,
        &data.resolution,
        true,
        handler,
    ) {
        return true;
    }
    if !crate::pipeline::emit_abi_manifest(
        handler,
        opts,
        package_output,
        true,
        abi_baseline,
        &data.check,
        &data.defs,
    ) {
        return true;
    }
    let import_symbols = crate::pipeline::import_symbols(&data.check, &data.defs);
    let linked = crate::pipeline::emit_llvm_and_link(
        sm,
        files,
        handler,
        opts,
        target,
        package_output,
        &data.check,
        &data.defs,
        mir,
        data.module_graph.as_ref(),
        root_src,
        data.no_gc_mode,
        true,
        &import_symbols,
        &data.header_notes,
        &[],
    );
    if linked {
        crate::pipeline::run_built_program(handler, opts, target, package_output, true);
    }
    true
}

fn analysis_options(
    opts: &Options,
    generations: &mut build::GenerationState,
    native_simd_lanes: i64,
    scope_names: Vec<String>,
) -> AnalysisOptions {
    AnalysisOptions {
        target_triple: opts.target_triple.clone(),
        target_cpu: opts.target_cpu.clone(),
        target_features: opts.target_features.clone(),
        native_simd_lanes,
        partial_moves: opts.partial_moves,
        no_gc: opts.no_gc,
        strict_memory: opts.strict_memory,
        deny_unknown_attrs: opts.deny_unknown_attrs,
        deny_trusted: opts.deny_trusted,
        trusted_budget: opts.trusted_budget,
        locked: opts.locked,
        c_include_paths: opts.c_include_paths.clone(),
        c_defines: opts.c_defines.clone(),
        c_std: opts.c_std.clone(),
        c_lang: opts.c_lang.clone(),
        c_sysroot: opts.c_sysroot.clone(),
        cache_dir: Some(link::cache::action_dir()),
        shared: opts.shared,
        require_hermetic: opts.require_hermetic,
        allow_dependency_actions: opts.allow_dependency_actions,
        rename_outside_root_package: false,
        rename_split_shared_implementers: false,
        stop_after_resolution: false,
        text_filter: (!opts.keep_native_tests).then_some(crate::native_tests::strip_for_build),
        generations: Some(Arc::new(Mutex::new(std::mem::take(generations)))),
        prune_generated: true,
        scope_names: Some(scope_names),
    }
}
