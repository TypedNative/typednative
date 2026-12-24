//! The checker's finish pass (CR-ty-14, H1): pending bounds, receiver paths,
//! place-return receivers, inference defaults/canonicalization, literal
//! validation and the instance closure.
//!
//! Extracted verbatim from `check/mod.rs`; `finish` stays the one entry point
//! `check_configured` calls.

use super::*;

impl<'a> Checker<'a> {
    fn check_place_return_receivers(&mut self) {
        let mut defs: Vec<DefId> = self.tables.fn_ret_access.keys().copied().collect();
        defs.sort_by_key(|d| d.0);
        for def in defs {
            if !crate::tables::logical_returns_place(&self.cx, &self.tables, def) {
                continue;
            }
            let Some(sig) = self.tables.fn_sigs.get(&def) else {
                continue;
            };
            // A function with no parameter borrows from nothing the caller holds.
            let Some(first) = sig.param_access.first().copied() else {
                continue;
            };
            if first == Access::Write {
                continue;
            }
            let info = self.defs.get(def);
            self.errors.push(
                Diagnostic::error(
                    "E4110",
                    format!(
                        "`{}` returns a place (`-> write T`) but does not take `write` access to what it borrows from",
                        info.name
                    ),
                )
                .with_primary(info.span, "the first parameter must be `write`")
                .with_note(Diagnostic::note(
                    "a place result borrows for write from its first parameter; a `read` one would let a caller that only reads write through it (Phase 41 P41.3.8)",
                )),
            );
        }
    }

    /// A50-owning-storage-11: a type argument must meet the bounds its parameter declares
    /// (`Set<T: Hashable>` rejects `Set<Plain>`). A not-satisfied bound is **E2406** (Phase 24
    /// rev 17), reported at the argument instead of surfacing as an unresolved bound call
    /// inside the library once the instance is generated.
    fn check_pending_type_bounds(&mut self) {
        let mut reported: Vec<Span> = Vec::new();
        for (decl, params) in std::mem::take(&mut self.pending_type_bounds) {
            let map: HashMap<DefId, TyId> = params.iter().map(|(g, t, _)| (*g, *t)).collect();
            for (generic, concrete, span) in &params {
                let resolved = self.cx.resolve(*concrete);
                if matches!(
                    self.cx.kind(resolved),
                    TyKind::Infer(_) | TyKind::Error | TyKind::Unknown
                ) {
                    continue;
                }
                let Some(bounds) = self.tables.param_bounds.get(generic).cloned() else {
                    continue;
                };
                for bound in bounds {
                    let required = self.bound_required_args(*generic, bound, &map);
                    if !matches!(
                        self.check_bound(*concrete, bound, &required),
                        BoundCheck::Unsatisfied
                    ) || reported.contains(span)
                    {
                        continue;
                    }
                    reported.push(*span);
                    let subject = match self.cx.kind(resolved).clone() {
                        TyKind::Struct(d, _) | TyKind::Enum(d, _) | TyKind::Class(d, _) => {
                            self.defs.get(d).name.to_string()
                        }
                        _ => self.cx.display(resolved),
                    };
                    self.errors.push(
                        Diagnostic::error(
                            "E2406",
                            format!(
                                "`{subject}` does not satisfy the generic bound `{}`",
                                self.defs.get(bound).name
                            ),
                        )
                        .with_primary(
                            *span,
                            format!(
                                "`{}` requires `{}`",
                                self.defs.get(decl).name,
                                self.defs.get(bound).name
                            ),
                        ),
                    );
                }
            }
        }
    }

    pub(crate) fn finish(&mut self) {
        let _ = self.finish_parts();
    }

    /// Phase 56 rev 70: runs the finish phases and returns the diagnostics a
    /// per-module reuse must retain (pending bounds and the body-derived tail).
    /// The deprecation and receiver-path phases are re-derived from the fresh
    /// resolution/tables on every run, so caching them would duplicate them.
    pub(crate) fn finish_parts(&mut self) -> Vec<Diagnostic> {
        self.emit_deprecation_warnings();
        let bounds_start = self.errors.len();
        self.check_pending_type_bounds();
        let bounds_end = self.errors.len();
        self.resolve_receiver_paths();
        self.check_place_return_receivers();
        let tail_start = self.errors.len();
        // W0301 left pending because no expected type decided the rule.
        for (_, _, warning) in std::mem::take(&mut self.pending_coalesce) {
            self.errors.push(warning);
        }
        // Packs first: a pack variable is a `Tuple` of its elements, so it is
        // fixed before numeric defaulting (which never sees a pack).
        self.cx.default_packs();
        for (def, ty) in std::mem::take(&mut self.pack_instance_sites) {
            self.record_struct_instance(def, ty);
        }
        self.cx.default_numeric();
        // BOUND-INT-LITERAL-UNCHECKED: call bounds whose argument was a numeric literal
        // variable are decided now that the literal has its type.
        for (generics, map, span) in std::mem::take(&mut self.pending_call_bounds) {
            self.report_call_param_bounds(&generics, &map, span);
        }
        self.canonicalize_inferred_types();
        // Phase 55 rev 9 (P55-11): a `for field` loop over a type parameter is
        // checked once per instantiation now that the types are final. What it
        // creates is defaulted and canonicalized by the calls below, so the
        // inference postcondition and the literal validation still cover it.
        if !self.deferred_field_loops.is_empty() {
            self.check_deferred_field_loops();
            self.check_pending_type_bounds();
            self.cx.default_numeric();
            self.canonicalize_inferred_types();
        }
        self.check_pending_float_operands();
        // Phase-03 Ã‚Â§4/Ã‚Â§6 (CR-ty-10): an unannotated `let` whose type is still
        // open has no payload to infer (`let o = none;`, `let r = Ok(1);`)
        // unless it is a numeric-class variable, which just defaulted.
        for (name, span, ty) in std::mem::take(&mut self.open_lets) {
            if self.contains_unconstrained_infer(ty) {
                self.errors.push(
                    Diagnostic::error("E0306", format!("cannot infer the type of `{name}`"))
                        .with_primary(span, "add a type annotation")
                        .with_note(Diagnostic::note(
                            "`none`, `Ok`/`Err` and `undefined` take their payload type from the \
                             context; annotate the binding or constrain the value",
                        )),
                );
            }
        }
        // Phase-03 Ã‚Â§4 postcondition / Ã‚Â§6 invariant 2 (CR-ty-10): no inference
        // variable may survive checking. A leak here used to be absorbed
        // silently downstream; in debug builds the checker now refuses it. The
        // postcondition is about a *successful* check: an error program stops
        // early, so an error-path variable may legitimately stay unbound (the
        // diagnostic is the result, not the type).
        debug_assert!(
            !self.errors.is_empty() || {
                let leaked = collect_unbound_infers(
                    &self.cx,
                    self.types.values().copied(),
                    &self.call_substs,
                    &self.struct_instances,
                );
                if !leaked.is_empty() {
                    eprintln!(
                        "phase-03 Ã‚Â§4: inference variable(s) survived checking: {leaked:?}"
                    );
                }
                leaked.is_empty()
            },
            "phase-03 Ã‚Â§4: no `Infer` variable survives a function body"
        );
        // Phase 51 Ã‚Â§7.1: a contextual enum value no expectation ever resolved
        // cannot be given a type. Naming the enum (`Enum.Variant`) is the
        // explicit spelling.
        for (_, name, span) in std::mem::take(&mut self.contextual_values) {
            self.errors.push(
                Diagnostic::error(
                    "E0306",
                    format!(
                        "cannot infer the type of `.{name}`; add a type annotation or name the enum (`Enum.{name}`)"
                    ),
                )
                .with_primary(span, "add a type annotation"),
            );
        }
        // Phase 49 Ã‚Â§2.6: an `extern(C)`/`extern(native)` function item
        // materializes as its function-pointer address (handled in HIR/codegen).
        // A function item of *any other* ABI (an ordinary Internal-ABI function,
        // which is a closure needing a hidden environment) cannot be
        // materialized as a bare function-pointer value and is rejected
        // (E4924) unless it is a call callee. `fn_item_uses` therefore only
        // collects Internal-ABI items.
        let uses = std::mem::take(&mut self.fn_item_uses);
        let mut seen_fn_item: HashSet<NodeId> = HashSet::new();
        for (node, span) in uses {
            if self.callee_path_ids.contains(&node) || !seen_fn_item.insert(node) {
                continue;
            }
            self.errors.push(
                Diagnostic::error(
                    "E4924",
                    "this function item cannot be used as a value; only an \
                     `extern(C)`/`extern(native)` function materializes as a \
                     function-pointer value (Phase 49 Ã‚Â§2.6)",
                )
                .with_primary(span, "function item used as a value"),
            );
        }
        for (node, raw, base, span) in std::mem::take(&mut self.integer_literals) {
            if self.const_range_literal_nodes.contains(&node) {
                continue;
            }
            let Some(&ty) = self.types.get(&node) else {
                continue;
            };
            let negative = self.negated_integer_literals.contains(&node);
            self.validate_integer_literal(&raw, base, ty, negative, span);
        }
        // An `undefined` (or missing) initializer may take its type from its
        // context; only a declaration whose type is still an unconstrained
        // inference variable needs an annotation (Phase 45, E0306).
        let untyped: Vec<(Symbol, TyId, Span)> = std::mem::take(&mut self.untyped_undefined);
        for (name, ty, span) in untyped {
            if matches!(self.cx.kind(self.cx.resolve(ty)), TyKind::Infer(_)) {
                self.errors.push(
                    Diagnostic::error("E0306", format!("cannot infer the type of `{name}`"))
                        .with_primary(span, "add a type annotation"),
                );
            }
        }
        // Collect generic struct/enum instances now that inference variables are
        // resolved.
        // A generic aggregate can be nested behind a `Result` payload, a
        // tuple, or a pointer (e.g. the `Result<usize, ReadAtExactError<E>>`
        // return type of a completion algorithm), so the closure runs from
        // every resolved node type rather than only the bare aggregates.
        let types: Vec<TyId> = self.types.values().copied().collect();
        for ty in types {
            let resolved = self.cx.resolve(ty);
            self.record_instance_type(resolved);
        }
        // Phase 50 I4 / P50-I4-R2: an implementer whose block is at its own
        // declaration parameters gets a per-instantiation itable (emitted by the
        // backends), and that table needs an instance body for every interface
        // method at that instantiation even when no source call mentions it.
        // Record those instances here, with their substituted signature types, so
        // the closure below registers the aggregates those bodies mention.
        let mut iface_seed: Vec<(DefId, usize, DefId)> = Vec::new();
        for (&def, ifaces) in &self.tables.impls {
            if !self.tables.impl_receiver_params.contains_key(&def) {
                continue;
            }
            let insts: Vec<usize> = self
                .struct_instances
                .iter()
                .enumerate()
                .filter(|(_, i)| i.def == def && (!i.substs.is_empty() || !i.consts.is_empty()))
                .map(|(idx, _)| idx)
                .collect();
            if insts.is_empty() {
                continue;
            }
            for (iface, _) in ifaces {
                for iface in interface_closure(&self.tables, *iface) {
                    if crate::tables::interface_declares_generic_method(&self.tables, iface) {
                        continue;
                    }
                    let names = self
                        .tables
                        .interface_method_order
                        .get(&iface)
                        .cloned()
                        .unwrap_or_default();
                    for name in &names {
                        let Some(mdef) =
                            crate::tables::find_concrete_method_in(&self.tables, def, name)
                        else {
                            continue;
                        };
                        for substs in &insts {
                            iface_seed.push((def, *substs, mdef));
                        }
                    }
                }
            }
        }
        iface_seed.sort();
        iface_seed.dedup();
        for (def, idx, mdef) in iface_seed {
            let instance = &self.struct_instances[idx];
            let args = GenericArgs {
                types: instance.substs.clone(),
                consts: instance.consts.clone(),
            };
            let Some(receiver_params) = self.tables.impl_receiver_params.get(&def).cloned() else {
                continue;
            };
            let Some(sig) = self.tables.fn_sigs.get(&mdef).cloned() else {
                continue;
            };
            let map: HashMap<DefId, TyId> = receiver_params
                .iter()
                .cloned()
                .filter(|g| !self.tables.const_param_defs.contains(g))
                .zip(args.types.iter().copied())
                .collect();
            let constants = receiver_params
                .iter()
                .filter(|g| self.tables.const_param_defs.contains(g))
                .map(|g| g.0)
                .zip(args.consts.iter().cloned())
                .collect();
            let mut tys: Vec<TyId> = vec![sig.ret];
            tys.extend(sig.params.iter().copied());
            for t in tys {
                let substituted = self.substitute_const(t, &map, &constants);
                self.record_instance_type(substituted);
            }

            if !self.instances.iter().any(|(d, s)| *d == mdef && s == &args) {
                self.instances.push((mdef, args));
            }
        }

        // Phase 27 rev 3 (G08): heterogeneous array literals are only valid
        // against an interface-element slice target, which claims the
        // literal by retargeting its type during coercion. Anything still
        // unclaimed is E0301 (previously this was silent).
        let hetero = std::mem::take(&mut self.hetero_arrays);
        for (node, first, other, span) in hetero {
            let ty = self
                .types
                .get(&node)
                .copied()
                .unwrap_or_else(|| self.cx.error());
            let resolved = self.cx.resolve(ty);
            if matches!(self.cx.kind(resolved), TyKind::Error) {
                continue;
            }
            // A literal retargeted to an interface or optional element type claims its
            // heterogeneous elements: `coerce_array_literal` already checked each one
            // against that element type (Phase 27 rev 3; Phase 03 Ã‚Â§5.9 site 4).
            let claimed = match self.cx.kind(resolved).clone() {
                TyKind::Slice(elem) | TyKind::OwnedSlice(elem) | TyKind::Array(elem, _) => {
                    matches!(
                        self.cx.kind(self.cx.resolve(elem)),
                        TyKind::Interface(_, _) | TyKind::Optional(_)
                    )
                }
                _ => false,
            };
            if !claimed {
                self.mismatch(other, first, span);
            }
        }
        self.check_instance_layouts();
        self.errors[bounds_start..bounds_end]
            .iter()
            .chain(self.errors[tail_start..].iter())
            .cloned()
            .collect()
    }
}
