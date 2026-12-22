//! Per-module type-result reuse (Phase 56 rev 70).
//!
//! A compilation-level type-cache hit skips the whole check. When only a
//! function body changes, the declarations are identical and the unchanged
//! modules' checked results are still valid. [`IncrementalCheck`] carries a
//! completed result; [`check_configured_incremental`] seeds the fresh checker
//! with it, absorbs the cached `TyCtx` universe after the (validated) declaration
//! prefix, and checks only the changed sources. Everything else is the full
//! path, so a rejected reuse has no effect on the result.

use std::collections::HashSet;

use diag::Diagnostic;
use resolve::{DefTable, Resolution};
use span::SourceId;

use super::{init_checker, CheckResult, Checker};
use crate::typemap::TypeMap;

/// The retained result and metadata of a previous check, when its declaration
/// layout still matches the current compilation.
pub struct IncrementalCheck<'a> {
    pub cached: &'a CheckResult,
    /// Body-check and finish diagnostics of `cached` (declaration-level
    /// diagnostics are recomputed).
    pub reused_diagnostics: &'a [Diagnostic],
    /// `cached.cx.type_count()` after its declaration phase.
    pub declaration_type_count: usize,
    /// The sources whose text changed. Their cached diagnostics are dropped and
    /// their top-level items are checked again.
    pub changed_sources: &'a HashSet<SourceId>,
}

/// The result of a check plus what the persistent cache has to retain for a
/// later body-only edit.
pub struct CheckOutcome {
    pub checked: CheckResult,
    /// Body and finish diagnostics, in emission order.
    pub reused_diagnostics: Vec<Diagnostic>,
    /// The declaration phase's type count.
    pub declaration_type_count: usize,
    /// True when the unchanged modules' results were actually reused.
    pub reused: bool,
}

/// Checks `krate`, optionally reusing `incremental` for unchanged modules.
pub fn check_configured_incremental(
    krate: &ast::Crate,
    defs: &DefTable,
    res: &Resolution,
    deny_unknown_attrs: bool,
    native_lanes_f32: i64,
    target_triple: Option<&str>,
    incremental: Option<&IncrementalCheck<'_>>,
) -> CheckOutcome {
    let mut checker = init_checker(
        krate,
        defs,
        res,
        deny_unknown_attrs,
        native_lanes_f32,
        target_triple,
    );
    let declaration_type_count = checker.cx.type_count();
    let body_start = checker.errors.len();
    let mut reused = false;
    if let Some(incremental) = incremental {
        if checker.seed_incremental(incremental) {
            checker.check_items_changed(&krate.items, incremental.changed_sources);
            reused = true;
        }
    }
    if !reused {
        checker.check_items(&krate.items);
    }
    let body_end = checker.errors.len();
    checker.validate_ffi(krate);
    let cacheable_finish = checker.finish_parts();
    let mut reused_diagnostics: Vec<Diagnostic> = checker.errors[body_start..body_end].to_vec();
    reused_diagnostics.extend(cacheable_finish);
    CheckOutcome {
        checked: checker.into_result(),
        reused_diagnostics,
        declaration_type_count,
        reused,
    }
}

impl Checker<'_> {
    /// Seeds the fresh checker with an unchanged compilation's recorded state.
    /// Returns false (and leaves the checker untouched) when the declaration
    /// phase does not reproduce the cached prefix; the caller then runs the
    /// full check.
    fn seed_incremental(&mut self, incremental: &IncrementalCheck<'_>) -> bool {
        if self.tables.effect_ceilings != incremental.cached.tables.effect_ceilings
            || self.cx.type_count() != incremental.declaration_type_count
            || !self
                .cx
                .prefix_matches(&incremental.cached.cx, incremental.declaration_type_count)
        {
            return false;
        }
        if !self
            .cx
            .absorb_after(&incremental.cached.cx, incremental.declaration_type_count)
        {
            return false;
        }
        // The declarations are identical, so the recorded tables (including the
        // instance-derived entries a body check adds) are still valid.
        self.tables = incremental.cached.tables.clone();
        self.types = TypeMap::from_parts(
            incremental.cached.types.clone(),
            incremental.cached.field_types.clone(),
        );
        self.call_substs = incremental.cached.call_substs.clone();
        self.instances = incremental.cached.instances.clone();
        self.struct_instances = incremental.cached.struct_instances.clone();
        self.method_calls = incremental.cached.method_calls.clone();
        self.method_use_defs = incremental.cached.method_use_defs.clone();
        self.field_accesses = incremental.cached.field_accesses.clone();
        self.operator_equals = incremental.cached.operator_equals.clone();
        self.operator_compares = incremental.cached.operator_compares.clone();
        self.unknown_boxes = incremental.cached.unknown_boxes.clone();
        self.string_conversions = incremental.cached.string_conversions.clone();
        self.spawn_kinds = incremental.cached.spawn_kinds.clone();
        self.parallel_requests = incremental.cached.parallel_requests.clone();
        self.cancel_checks = incremental.cached.cancel_checks.clone();
        self.slice_len_nodes = incremental.cached.slice_len_nodes.clone();
        self.str_len_nodes = incremental.cached.str_len_nodes.clone();
        self.array_len_nodes = incremental.cached.array_len_nodes.clone();
        self.slice_tail_nodes = incremental.cached.slice_tail_nodes.clone();
        self.array_to_slice = incremental.cached.array_to_slice.clone();
        self.slice_range_nodes = incremental.cached.slice_range_nodes.clone();
        self.range_fields = incremental.cached.range_fields.clone();
        self.value_receiver_fields = incremental.cached.value_receiver_fields.clone();
        self.method_use_spans = incremental.cached.method_use_spans.clone();
        self.call_targets = incremental.cached.call_targets.clone();
        self.overload_calls = incremental.cached.overload_calls.clone();
        self.overload_call_spans = incremental.cached.overload_call_spans.clone();
        self.bound_calls = incremental.cached.bound_calls.clone();
        self.static_bound_calls = incremental.cached.static_bound_calls.clone();
        self.numeric_coercions = incremental.cached.numeric_coercions.clone();
        self.static_ifs = incremental.cached.static_ifs.clone();
        self.target_facts = incremental.cached.target_facts.clone();
        self.default_calls = incremental.cached.default_calls.clone();
        self.virtual_calls = incremental.cached.virtual_calls.clone();
        self.interface_calls = incremental.cached.interface_calls.clone();
        self.place_calls = incremental.cached.place_calls.clone();
        self.interface_arg_access = incremental.cached.interface_arg_access.clone();
        self.for_protocols = incremental.cached.for_protocols.clone();
        self.for_mut_protocols = incremental.cached.for_mut_protocols.clone();
        self.for_index_protocols = incremental.cached.for_index_protocols.clone();
        self.is_static = incremental.cached.is_static.clone();
        self.is_variant = incremental.cached.is_variant.clone();
        self.matrix_cols = incremental.cached.matrix_cols.clone();
        self.local_align = incremental.cached.local_align.clone();
        self.qualified_extension_calls = incremental.cached.qualified_extension_calls.clone();
        self.ufcs_calls = incremental.cached.ufcs_calls.clone();
        // A diagnostic from an unchanged module is still valid. A changed
        // module's diagnostics are emitted again by its fresh check.
        self.errors.extend(
            incremental
                .reused_diagnostics
                .iter()
                .filter(|diagnostic| {
                    !diagnostic
                        .labels
                        .first()
                        .is_some_and(|label| incremental.changed_sources.contains(&label.span.src))
                })
                .cloned(),
        );
        true
    }
}
