//! extension.
//!
//! Extracted verbatim from `check.rs` (CR-ty-14); the methods are one
//! coherent group and stay inherent methods on `Checker`.

use super::*;

impl<'a> Checker<'a> {
    /// Suggest a concrete signature only after resolution fails. Never probe
    /// coercions here: diagnostics must not bind an inference variable.
    fn math_overload_error(
        &self,
        group: DefId,
        args: &[Expr],
        actual: &[TyId],
        span: Span,
    ) -> Diagnostic {
        let name = &self.defs.get(group).name;
        let mut diagnostic =
            Diagnostic::error("E2701", format!("no matching overload for `{name}`"));
        let fits = |a: TyId, b: TyId| {
            let (a, b) = (self.cx.resolve(a), self.cx.resolve(b));
            a == b
                || match (self.cx.kind(a), self.cx.kind(b)) {
                    (TyKind::Infer(v), TyKind::Float(_)) => self.cx.is_float_var(*v),
                    (TyKind::Infer(v), TyKind::Int(_) | TyKind::Uint(_)) => self.cx.is_int_var(*v),
                    _ => false,
                }
        };
        let nearest = self
            .res
            .overload_groups
            .get(&group)
            .into_iter()
            .flatten()
            .filter_map(|def| {
                let sig = self.tables.fn_sigs.get(def)?;
                let mismatch = actual
                    .iter()
                    .zip(&sig.params)
                    .position(|(&a, &b)| !fits(a, b));
                let cost = (
                    args.len().abs_diff(sig.params.len()),
                    std::cmp::Reverse(mismatch.unwrap_or(args.len())),
                );
                Some((cost, *def, sig, mismatch))
            })
            .min_by_key(|entry| entry.0);
        let Some((_, def, sig, mismatch)) = nearest else {
            return diagnostic.with_primary(span, "no candidate matches");
        };
        let params = sig
            .params
            .iter()
            .enumerate()
            .map(|(i, &ty)| {
                let text = type_name(&self.cx, self.defs, ty);
                match self
                    .tables
                    .fn_param_defs
                    .get(&def)
                    .and_then(|ids| ids.get(i))
                {
                    Some(id) => format!("{}: {text}", self.defs.get(*id).name),
                    None => text,
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        diagnostic = match mismatch {
            Some(i) => diagnostic.with_primary(
                args[i].span,
                format!(
                    "argument {} expects {}",
                    i + 1,
                    type_name(&self.cx, self.defs, sig.params[i])
                ),
            ),
            None => diagnostic.with_primary(span, format!("got {} arguments", args.len())),
        }
        .with_note(Diagnostic::note(format!(
            "closest signature: {name}({params})"
        )));
        let hint = match (name.as_ref(), args.len(), mismatch) {
            ("pow", 2, Some(1))
                if matches!(
                    self.cx.kind(self.cx.resolve(actual[1])),
                    TyKind::Int(IntTy::I32)
                ) || matches!(self.cx.kind(self.cx.resolve(actual[1])),
                TyKind::Infer(v) if self.cx.is_int_var(*v)) =>
            {
                "use `math.powi(base, exponent)` for an i32 exponent"
            }
            ("round_to", 2, None) => {
                "supply a rounding mode, e.g. `math.round_to(1.25, 1, .HalfEven)`"
            }
            ("approx_equal", 3, Some(2)) => {
                "pass a Tolerance, e.g. `math.tolerance().absolute(0.02)`"
            }
            _ => return diagnostic,
        };
        diagnostic.with_note(Diagnostic::note(hint))
    }

    pub(crate) fn check_overload_call(
        &mut self,
        group: DefId,
        callee: &Expr,
        args: &[Expr],
        span: Span,
        node: NodeId,
    ) -> TyId {
        let members = self
            .res
            .overload_groups
            .get(&group)
            .cloned()
            .unwrap_or_default();
        let arg_tys: Vec<TyId> = args.iter().map(|a| self.check_expr(a)).collect();
        let has_int_literal = arg_tys.iter().any(|&ty| {
            matches!(self.cx.kind(self.cx.resolve(ty)), TyKind::Infer(v) if self.cx.is_int_var(*v))
        });
        let mut best: Option<((u8, bool, usize), DefId)> = None;
        let mut ambiguous = false;
        for mdef in members {
            let Some(sig) = self.tables.fn_sigs.get(&mdef).cloned() else {
                continue;
            };
            if sig.params.len() != args.len() {
                continue;
            }
            let mut converts_integer = false;
            let mut nondefault_literals = 0;
            let rank = if !sig.generics.is_empty() {
                // Phase 24 rev 7 (G08): frozen §5.4 orders `exact concrete >
                // constrained generic > allowed conversion > unconstrained
                // generic` and validates declared bounds before ordering. A
                // satisfiable bounded candidate is the constrained generic; a
                // provably unmet bound filters the candidate out; a
                // `where`-only or not-yet-decidable candidate is treated as an
                // unconstrained generic. Equal ranks still report E2702 — this
                // introduces no hidden tie-break.
                match self.probe_generic_bounds(&sig, &arg_tys) {
                    GenericBoundProbe::Unmet => continue,
                    GenericBoundProbe::Satisfied => 1,
                    GenericBoundProbe::Unconstrained | GenericBoundProbe::Undecided => 3,
                }
            } else {
                let mut exact = true;
                let mut ok = true;
                for (arg, (at, p)) in args.iter().zip(arg_tys.iter().zip(sig.params.iter())) {
                    // Defer contextual variants until the other arguments select
                    // a concrete enum. Equally ranked candidates remain ambiguous.
                    if matches!(arg.kind, ExprKind::ContextualVariant { .. })
                        && matches!(self.cx.kind(self.cx.resolve(*p)), TyKind::Enum(..))
                    {
                        continue;
                    }
                    if self.cx.resolve(*at) == self.cx.resolve(*p) {
                        continue;
                    }
                    exact = false;
                    // Delay float literal binding too. A later argument may
                    // reject this candidate (e.g. fma(2.0, vec3, vec3)).
                    if matches!(self.cx.kind(self.cx.resolve(*at)), TyKind::Infer(v) if self.cx.is_float_var(*v))
                    {
                        if let TyKind::Float(width) = self.cx.kind(self.cx.resolve(*p)) {
                            if *width != FloatTy::F64 {
                                nondefault_literals += 1;
                            }
                            continue;
                        }
                    }
                    // A losing candidate must not bind an integer literal. Among
                    // conversions, prefer matching typed operands (i64 vs isize,
                    // for example), then the default i32 for free literals.
                    if has_int_literal {
                        let actual = self.cx.kind(self.cx.resolve(*at));
                        let param = self.cx.kind(self.cx.resolve(*p));
                        if matches!(param, TyKind::Int(_) | TyKind::Uint(_)) {
                            if matches!(actual, TyKind::Infer(v) if self.cx.is_int_var(*v)) {
                                if !matches!(param, TyKind::Int(IntTy::I32)) {
                                    nondefault_literals += 1;
                                }
                                continue;
                            }
                            if matches!(actual, TyKind::Int(_) | TyKind::Uint(_)) {
                                converts_integer = true;
                            }
                        }
                    }
                    // Phase 24 rev 6 (G08): an array literal against an
                    // interface-element slice parameter is an allowed
                    // conversion (per-element implementer check).
                    if !self.coerce_ok(*at, *p) && !self.array_literal_coerces_to(arg, *p) {
                        ok = false;
                        break;
                    }
                }
                if !ok {
                    continue;
                }
                if exact {
                    0
                } else {
                    // Phase 24 rev 7 (G08): an allowed widening/conversion
                    // ranks below a satisfied constrained generic (1) and
                    // above an unconstrained generic (3), per frozen §5.4.
                    2
                }
            };
            // Phase 24 rev 4 (G08): exclude candidates demanding more
            // access than the call site offers. Unknown availability never
            // excludes. Access-only elimination falls through to E2701.
            if let Some(pdefs) = self.tables.fn_param_defs.get(&mdef).cloned() {
                if self.args_access_excluded(args, &pdefs) {
                    continue;
                }
            }
            let rank = (rank, converts_integer, nondefault_literals);
            match best {
                None => {
                    best = Some((rank, mdef));
                    ambiguous = false;
                }
                Some((brank, _)) => {
                    if rank < brank {
                        best = Some((rank, mdef));
                        ambiguous = false;
                    } else if rank == brank {
                        ambiguous = true;
                    }
                }
            }
        }
        let name = self.defs.get(group).name.clone();
        if ambiguous {
            self.errors.push(
                Diagnostic::error("E2702", format!("ambiguous overload for `{name}`"))
                    .with_primary(span, "more than one candidate matches"),
            );
            return self.cx.error();
        }
        let Some((_, mdef)) = best else {
            let diagnostic = if self
                .defs
                .module_path(group)
                .is_some_and(|path| path.ends_with("::std::math"))
            {
                self.math_overload_error(group, args, &arg_tys, span)
            } else {
                Diagnostic::error("E2701", format!("no matching overload for `{name}`"))
                    .with_primary(span, "no candidate matches")
            };
            self.errors.push(diagnostic);
            return self.cx.error();
        };
        self.call_targets.insert(node, mdef);
        if let Some(callee_span) = overload_callee_span(callee) {
            self.overload_calls.insert(node, mdef);
            self.overload_call_spans.insert(node, callee_span);
        }
        let Some(sig) = self.tables.fn_sigs.get(&mdef).cloned() else {
            return self.cx.error();
        };
        if !sig.generics.is_empty() {
            return self.check_generic_call(mdef, &sig, args, span, node, callee);
        }
        for (arg, param) in args.iter().zip(sig.params.iter()) {
            let at = self
                .types
                .get(&arg.id)
                .copied()
                .unwrap_or_else(|| self.check_expr(arg));
            self.expect_coerce_value(arg, at, *param, arg.span);
        }
        self.types.insert(node, sig.ret);
        sig.ret
    }

    /// Resolves a method-call overload group by ranking members (receiver at
    /// `sig.params[0]`), recording the chosen method for codegen (Phase 24).
    pub(crate) fn check_method_overload(
        &mut self,
        members: &[DefId],
        recv: MethodRecv,
        base: &Expr,
        args: &[Expr],
        span: Span,
        node: NodeId,
    ) -> TyId {
        let arg_tys: Vec<TyId> = args.iter().map(|a| self.check_expr(a)).collect();
        let recv_ty = recv.ty;
        let recv_span = recv.span;
        let recv_access = recv.access;
        let mut best: Option<(u8, DefId)> = None;
        let mut ambiguous = false;
        let mut access_blocked = false;
        for mdef in members {
            let Some(sig) = self.tables.fn_sigs.get(mdef).cloned() else {
                continue;
            };
            if sig.params.is_empty() || sig.params.len() != arg_tys.len() + 1 {
                continue;
            }
            // Infer the member's method generics so its (substituted) parameter
            // types can be compared and ranked (Phase 48 I1-B).
            let mut member_map: HashMap<DefId, TyId> = HashMap::new();
            for g in &sig.generics {
                let var = self.fresh_for_generic(*g);
                member_map.insert(*g, var);
            }
            let block_params: Vec<TyId> = sig.params.clone();
            let member_params: Vec<TyId> = block_params
                .iter()
                .map(|p| self.substitute(*p, &member_map))
                .collect();
            if !self.coerce_ok(recv_ty, member_params[0]) {
                continue;
            }
            // Phase 24 rev 4 (G08): receiver access compatibility.
            let recv_demand = self.tables.method_recv_access.get(mdef).copied().flatten();
            if access_rank(recv_demand) > access_rank(recv_access) {
                access_blocked = true;
                continue;
            }
            // Phase 24 rev 7 (G08) / Phase 48 §5.4: rank generic members by
            // the frozen specificity order; concrete members keep exact vs
            // allowed-conversion ranking.
            let rank = if !sig.generics.is_empty() {
                let probe_access: Vec<Access> = sig
                    .param_access
                    .iter()
                    .skip(1)
                    .copied()
                    .take(block_params.len().saturating_sub(1))
                    .collect();
                let probe_sig = FnSig {
                    abi: FunctionAbi::Internal,
                    param_access: probe_access,
                    params: block_params[1..].to_vec(),
                    ret: sig.ret,
                    generics: sig.generics.clone(),
                };
                match self.probe_generic_bounds(&probe_sig, &arg_tys) {
                    GenericBoundProbe::Unmet => continue,
                    GenericBoundProbe::Satisfied => 1,
                    GenericBoundProbe::Unconstrained | GenericBoundProbe::Undecided => 3,
                }
            } else {
                let mut exact = true;
                let mut ok = true;
                for (arg, (at, p)) in args
                    .iter()
                    .zip(arg_tys.iter().zip(member_params[1..].iter()))
                {
                    if self.cx.resolve(*at) == self.cx.resolve(*p) {
                        continue;
                    }
                    exact = false;
                    // Phase 24 rev 6 (G08): per-element interface-slice literal
                    // conversion ranks as an allowed conversion.
                    if !self.coerce_ok(*at, *p) && !self.array_literal_coerces_to(arg, *p) {
                        ok = false;
                        break;
                    }
                }
                if !ok {
                    continue;
                }
                if exact {
                    0
                } else {
                    2
                }
            };
            // Phase 24 rev 4 (G08): non-receiver parameter access demands
            // (`fn_param_defs` parallels `sig.params`, receiver first).
            if let Some(pdefs) = self.tables.fn_param_defs.get(mdef).cloned() {
                let rest: &[DefId] = pdefs.get(1..).unwrap_or(&[]);
                if self.args_access_excluded(args, rest) {
                    access_blocked = true;
                    continue;
                }
            }
            match best {
                None => {
                    best = Some((rank, *mdef));
                    ambiguous = false;
                }
                Some((brank, _)) => {
                    if rank < brank {
                        best = Some((rank, *mdef));
                        ambiguous = false;
                    } else if rank == brank {
                        ambiguous = true;
                    }
                }
            }
        }
        let _ = recv_span;
        if best.is_none() && !ambiguous && access_blocked {
            self.errors.push(
                Diagnostic::error(
                    "E2803",
                    "no overload candidate accepts this receiver access",
                )
                .with_primary(span, "receiver access not satisfied"),
            );
            return self.cx.error();
        }
        if ambiguous {
            self.errors.push(
                Diagnostic::error("E2702", "ambiguous method overload")
                    .with_primary(span, "more than one candidate matches"),
            );
            return self.cx.error();
        }
        let Some((_, chosen)) = best else {
            self.errors.push(
                Diagnostic::error("E2701", "no matching method overload")
                    .with_primary(span, "no candidate matches"),
            );
            return self.cx.error();
        };
        // Phase 40 §7 rev 9 (E4009): an overload member may carry
        // `@trusted_access`.
        self.reject_trusted_access_call(chosen, span);
        self.reject_write_return_receiver(
            self.tables
                .method_recv_access
                .get(&chosen)
                .copied()
                .flatten(),
            base,
        );
        self.reject_fixed_address_receiver(
            self.tables
                .method_recv_access
                .get(&chosen)
                .copied()
                .flatten(),
            base,
            recv_ty,
        );
        let Some(sig) = self.tables.fn_sigs.get(&chosen).cloned() else {
            return self.cx.error();
        };
        // Rebuild the chosen member's substitution map for the finalizing
        // coercion and monomorphization (Phase 48 I1-B).
        let mut map: HashMap<DefId, TyId> = HashMap::new();
        for g in &sig.generics {
            let var = self.fresh_for_generic(*g);
            map.insert(*g, var);
        }
        let inst_params: Vec<TyId> = sig
            .params
            .get(1.min(sig.params.len())..)
            .unwrap_or(&[])
            .iter()
            .map(|t| self.substitute(*t, &map))
            .collect();
        // Phase 24 rev 6 (G08): claim per-element interface-slice literals for
        // the chosen member; the ranking probe above is read-only. Mirrors the
        // free-group resolver's post-selection coercion.
        for (arg, param) in args.iter().zip(inst_params.iter()) {
            let at = self
                .types
                .get(&arg.id)
                .copied()
                .unwrap_or_else(|| self.check_expr(arg));
            self.expect_coerce_value(arg, at, *param, arg.span);
        }
        self.check_inferred_param_bounds(&sig.generics, &map);
        self.check_method_where_clause(chosen, &map, &HashMap::new(), span);
        let substs: GenericArgs = GenericArgs::types_only(
            sig.generics
                .iter()
                .map(|g| self.cx.resolve(map[g]))
                .collect(),
        );
        self.call_substs.insert(node, substs.clone());
        if !substs.types().is_empty()
            && !self
                .instances
                .iter()
                .any(|(d, s)| *d == chosen && s == &substs)
        {
            self.instances.push((chosen, substs));
        }
        self.method_calls.insert(node, chosen);
        self.method_use_spans.insert(node, span);
        self.overload_calls.insert(node, chosen);
        self.overload_call_spans.insert(node, span);
        let ret = self.substitute(sig.ret, &map);
        self.types.insert(node, ret);
        ret
    }

    /// Phase 48 I2 §5.8: the base of a qualified call qualifier, if it names an
    /// extension declaration. Resolution binds a bare/defaulted extension name
    /// (`Name` / `module.Name`) to its `DefKind::Extension` def on the base
    /// node, so this is a simple table lookup.
    pub(crate) fn extension_qualifier(&self, base: &Expr) -> Option<DefId> {
        let def = self.res.def_of(base.id)?;
        if self.defs.get(def).kind == DefKind::Extension {
            Some(def)
        } else {
            None
        }
    }

    /// Phase 48 §5.8: `Name.method(receiver, …)` selects a named extension
    /// method **without** activating receiver-dot lookup. The receiver is the
    /// explicit first argument; the rest are ordinary method arguments. All
    /// receiver compatibility, inference, predicate, access, and argument checks
    /// still run.
    pub(crate) fn check_qualified_extension_call(
        &mut self,
        ext_def: DefId,
        name: &Symbol,
        args: &[Expr],
        span: Span,
        node: NodeId,
    ) -> TyId {
        let Some(ext) = self.tables.extensions.get(&ext_def).cloned() else {
            // The extension declaration itself failed to register (e.g. an
            // unresolved receiver type already reported upstream): report an
            // explicit activation/registration failure rather than silently
            // yielding the error type.
            let ext_name = self.defs.get(ext_def).name.clone();
            self.errors.push(
                Diagnostic::error(
                    "E4806",
                    format!("extension `{ext_name}` is not active in this module"),
                )
                .with_primary(span, "extension is not registered / not accessible here")
                .with_note(Diagnostic::note(
                    "the extension declaration could not be resolved; check its receiver type \
                     and that it is in scope",
                )),
            );
            self.types.insert(node, self.cx.error());
            return self.cx.error();
        };
        if args.is_empty() {
            self.errors.push(
                Diagnostic::error(
                    "E0303",
                    format!("extension method `{name}` requires a receiver argument"),
                )
                .with_primary(span, "missing receiver argument"),
            );
            self.types.insert(node, self.cx.error());
            return self.cx.error();
        }
        let base = &args[0];
        let base_ty = self.check_expr(base);
        let mut candidates: Vec<DefId> = self
            .tables
            .extension_candidates
            .get(&(ext.target_def, name.clone()))
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|mdef| self.tables.method_extension.get(mdef) == Some(&ext_def))
            .collect();
        if candidates.is_empty() {
            candidates = self
                .tables
                .method_extension
                .iter()
                .filter(|(mdef, e)| **e == ext_def && self.defs.get(**mdef).name == *name)
                .map(|(mdef, _)| *mdef)
                .collect();
            candidates.sort();
        }
        if candidates.is_empty() {
            let ext_name = self.defs.get(ext_def).name.clone();
            self.errors.push(
                Diagnostic::error(
                    "E4806",
                    format!("extension `{ext_name}` declares no method `{name}`"),
                )
                .with_primary(span, "no such method on this extension"),
            );
            self.types.insert(node, self.cx.error());
            return self.cx.error();
        }
        self.qualified_extension_calls.insert(node);
        self.check_extension_call(
            name,
            &candidates,
            base_ty,
            base,
            &args[1..],
            span,
            node,
            false,
        )
    }

    /// Phase 24 rev 23 (A24-04), UFCS tier 3: when no method tier applies to `x.f(args)` and a free
    /// function `f` is visible, check the equivalent call `f(x, args)` that the resolver kept aside
    /// (`Resolution::ufcs_rewrites`). The call is a UFCS call only when that rewrite type-checks
    /// cleanly: a free function that does not accept the receiver leaves the ordinary "no method"
    /// error (the caller reports it).
    pub(crate) fn try_ufcs_call(&mut self, node: NodeId) -> Option<TyId> {
        let rewrite = self.res.ufcs_rewrites.get(&node)?.clone();
        let errors_before = self.errors.len();
        // S16: a *warning* the attempt emits (an unmarked `write` argument, W1101)
        // does not make the rewritten call fail - only an error does. Counting every
        // diagnostic made `s.bump(5)` fall back to E2801 once the lint existed.
        let error_count =
            |all: &[diag::Diagnostic]| all.iter().filter(|d| d.level == diag::Level::Error).count();
        let errors_at_start = error_count(&self.errors);
        // S16: the receiver of a tier-3 call is not marked (see `check_arg_mark`).
        self.ufcs_receiver_arg = match &rewrite.kind {
            ast::ExprKind::Call { args, .. } => args.first().map(|arg| arg.id),
            _ => None,
        };
        let ty = self.check_expr(&rewrite);
        self.ufcs_receiver_arg = None;
        if error_count(&self.errors) > errors_at_start {
            self.errors.truncate(errors_before);
            return None;
        }
        self.ufcs_calls.insert(node);
        self.types.insert(node, ty);
        Some(ty)
    }

    /// Phase 48 I2 §5.6: true when `ext` is in the active set of the module
    /// whose source is `src`, or is a prelude extension (active everywhere).
    pub(crate) fn extension_is_active(&self, ext: DefId, src: SourceId) -> bool {
        if self.res.global_extensions.contains(&ext) {
            return true;
        }
        self.res
            .active_extensions
            .get(&src)
            .is_some_and(|set| set.contains(&ext))
    }

    /// Reports **E4806** for a receiver-dot call whose same-name extension
    /// candidates are all inactive at the call site. Distinguishes an exported
    /// extension that merely needs an explicit import from a non-exported or
    /// anonymous one (Phase 48 §5.8).
    pub(crate) fn report_inactive_extension(
        &mut self,
        name: &Symbol,
        candidates: &[DefId],
        span: Span,
    ) {
        let mut representative: Option<DefId> = None;
        let mut exported_named: Option<DefId> = None;
        for &mdef in candidates {
            let Some(&ext) = self.tables.method_extension.get(&mdef) else {
                continue;
            };
            let def = self.defs.get(ext);
            let is_named = def.name.as_ref() != "extension";
            if is_named && self.res.exported.contains(&ext) {
                exported_named = Some(ext);
                break;
            }
            if representative.is_none() {
                representative = Some(ext);
            }
        }
        if exported_named.or(representative).is_none() {
            self.errors.push(
                Diagnostic::error("E2801", format!("no method `{name}` on this type"))
                    .with_primary(span, "unknown method"),
            );
            return;
        }
        let exported = exported_named.is_some();
        let ext = exported_named.or(representative).unwrap();
        let ext_name = self.defs.get(ext).name.clone();
        // Phase 50 I1 §2.5 / Phase 48 rev 15: an extension pack that extends a
        // type of **another** module is never activated by importing a library
        // module; the implicit activation is **E5004** rather than the generic
        // E4806. A pack of its receiver type's own module is active here and
        // never reaches this branch.
        if self.res.library_extensions.contains(&ext) {
            self.errors.push(
                Diagnostic::error(
                    "E5004",
                    format!("standard-library extension `{ext_name}` is not active in this module"),
                )
                .with_primary(span, "extension method is not active at this call site")
                .with_note(Diagnostic::note(format!(
                    "`{ext_name}` belongs to the standard library and extends a type of \
                     another module, so importing a library module does not activate it and \
                     the prelude never does; activate it explicitly (Phase 50 §2.5, Phase 48 \
                     §5.6)"
                ))),
            );
            return;
        }
        let mut diag = Diagnostic::error(
            "E4806",
            format!("extension `{ext_name}` is not active in this module"),
        )
        .with_primary(span, "extension method is not active at this call site");
        if exported {
            diag = diag.with_note(Diagnostic::note(format!(
                "`{ext_name}` is exported; activate it with an explicit \
                 `import <module>.{ext_name}` — a pack declared by another module is not \
                 activated by importing the module that declares its receiver type (Phase 48 \
                 §5.6 rev 15)"
            )));
        } else {
            diag = diag.with_note(Diagnostic::note(format!(
                "`{ext_name}` is not visible here; anonymous and non-exported extensions \
                 are active only in their declaring module"
            )));
        }
        self.errors.push(diag);
    }

    /// True when at least one **active**, applicable extension candidate of
    /// `name` applies to `base_ty` (receiver-pattern unification + extension
    /// predicates + receiver access — Phase 48 §5.3 steps 3–8). Used only to
    /// detect an inherent/extension collision: an inherent method does not
    /// outrank an active extension, so two applicable same-tier candidates tie
    /// (**E4805**). The real dispatch and its diagnostics live in
    /// [`Self::check_extension_call`].
    pub(crate) fn any_extension_applicable(
        &mut self,
        candidates: &[DefId],
        base_ty: TyId,
        base: &Expr,
        enforce_active: bool,
    ) -> bool {
        let recv_access = self.call_site_access(base);
        for &mdef in candidates {
            if enforce_active {
                if let Some(&ext) = self.tables.method_extension.get(&mdef) {
                    if !self.extension_is_active(ext, base.span.src) {
                        continue;
                    }
                }
            }
            let Some(ext_def) = self.tables.method_extension.get(&mdef).copied() else {
                continue;
            };
            let Some(ext) = self.tables.extensions.get(&ext_def).cloned() else {
                continue;
            };
            let Some((map, const_map)) = self.match_extension_receiver(&ext, base_ty) else {
                continue;
            };
            if !self.extension_predicates_hold(&ext, &map, &const_map) {
                continue;
            }
            let demand = self.tables.method_recv_access.get(&mdef).copied().flatten();
            if access_rank(demand) > access_rank(recv_access) {
                continue;
            }
            return true;
        }
        false
    }

    /// Phase 48 §5.3: receiver-first candidate selection for an extension
    /// method call (`x.m(args)`). `candidates` are the extension methods named
    /// `name` on `target_def`; block generics are inferred by structurally
    /// unifying the receiver against each candidate's receiver pattern, then
    /// the extension predicates are checked. Exactly one applicable candidate
    /// must remain (an overload group is ranked internally).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn check_extension_call(
        &mut self,
        name: &Symbol,
        candidates: &[DefId],
        base_ty: TyId,
        base: &Expr,
        args: &[Expr],
        span: Span,
        node: NodeId,
        enforce_active: bool,
    ) -> TyId {
        // Phase 48 I2 §5.6: only extensions active in the call site's module
        // participate in receiver-dot lookup. A call that names only inactive
        // candidates is **E4806**, not "no method". Qualified calls
        // (`Name.method(recv, …)`) pass `enforce_active = false`: they select
        // the declaration directly without activating receiver-dot lookup.
        let filtered: Vec<DefId>;
        let candidates: &[DefId] = if enforce_active {
            let active: Vec<DefId> = candidates
                .iter()
                .copied()
                .filter(|mdef| match self.tables.method_extension.get(mdef) {
                    Some(&ext) => self.extension_is_active(ext, span.src),
                    None => true,
                })
                .collect();
            if active.is_empty() && !candidates.is_empty() {
                self.report_inactive_extension(name, candidates, span);
                self.types.insert(node, self.cx.error());
                return self.cx.error();
            }
            filtered = active;
            &filtered
        } else {
            candidates
        };
        let recv_access = self.call_site_access(base);
        // Phase 48 I3 / Phase 54: an applicable extension candidate — its method,
        // block, and inferred block type/const substitutions.
        type Candidate = (
            DefId,
            ExtensionBlock,
            HashMap<DefId, TyId>,
            HashMap<u32, crate::const_generic::ConstTerm>,
        );
        let mut applicable: Vec<Candidate> = Vec::new();
        let mut predicate_blocked: Option<(Span, String)> = None;
        let mut access_blocked = false;
        for &mdef in candidates {
            // An explicit overload group on an extension is ranked by
            // `check_extension_overload`; it is one receiver-pattern candidate.
            if let Some(members) = self.tables.method_overloads.get(&mdef).cloned() {
                if let Some(ext_def) = self.tables.method_extension.get(&mdef).copied() {
                    if let Some(ext) = self.tables.extensions.get(&ext_def).cloned() {
                        let Some((map, const_map)) = self.match_extension_receiver(&ext, base_ty)
                        else {
                            continue;
                        };
                        if let Some(constraint) =
                            self.failing_extension_constraint(&ext, &map, &const_map)
                        {
                            predicate_blocked = Some((ext.span, constraint));
                            continue;
                        }
                        return self.check_extension_overload(
                            &members,
                            &ext,
                            map,
                            const_map,
                            recv_access,
                            base_ty,
                            base,
                            args,
                            span,
                            node,
                        );
                    }
                }
                continue;
            }
            let Some(ext_def) = self.tables.method_extension.get(&mdef).copied() else {
                continue;
            };
            let Some(ext) = self.tables.extensions.get(&ext_def).cloned() else {
                continue;
            };
            let Some((map, const_map)) = self.match_extension_receiver(&ext, base_ty) else {
                continue;
            };
            if let Some(constraint) = self.failing_extension_constraint(&ext, &map, &const_map) {
                predicate_blocked = Some((ext.span, constraint));
                continue;
            }
            // Phase 48 §5.3 step 8 / §5.5: receiver access is part of
            // applicability, so an access-incompatible candidate is excluded
            // before the uniqueness check (not an ambiguity).
            let demand = self.tables.method_recv_access.get(&mdef).copied().flatten();
            if access_rank(demand) > access_rank(recv_access) {
                access_blocked = true;
                continue;
            }
            applicable.push((mdef, ext, map, const_map));
        }

        match applicable.len() {
            0 => {
                if let Some((ext_span, constraint)) = predicate_blocked {
                    let receiver = self.display_type(base_ty);
                    self.errors.push(
                        Diagnostic::error(
                            "E4803",
                            format!(
                                "no applicable extension method `{name}`: {constraint} is not \
                                 satisfied by `{receiver}`"
                            ),
                        )
                        .with_primary(span, "extension predicate not satisfied")
                        .with_note(
                            Diagnostic::note(
                                "an active extension method of this name exists, but its \
                             extension-level constraint rejects this receiver",
                            )
                            .with_primary(ext_span, "extension declared here"),
                        ),
                    );
                } else if access_blocked {
                    self.errors.push(
                        Diagnostic::error(
                            "E2803",
                            format!(
                                "method `{name}` requires a stronger receiver access than \
                                 the call site provides"
                            ),
                        )
                        .with_primary(span, "receiver access not satisfied"),
                    );
                } else {
                    if let Some(ty) = self.try_ufcs_call(node) {
                        return ty;
                    }
                    self.errors.push(
                        Diagnostic::error("E2801", format!("no method `{name}` on this type"))
                            .with_primary(span, "unknown method"),
                    );
                }
                self.types.insert(node, self.cx.error());
                self.cx.error()
            }
            1 => {
                let (mdef, ext, map, const_map) = applicable.pop().unwrap();
                // Phase 40 §7 rev 9 (E4009): an extension method may carry
                // `@trusted_access`.
                self.reject_trusted_access_call(mdef, span);
                self.finish_extension_method(
                    mdef,
                    &ext,
                    map,
                    const_map,
                    recv_access,
                    base_ty,
                    base,
                    args,
                    span,
                    node,
                    name,
                )
            }
            _ => {
                self.errors.push(
                    Diagnostic::error(
                        "E4805",
                        format!(
                            "ambiguous extension method `{name}`: more than one active \
                             extension applies"
                        ),
                    )
                    .with_primary(span, "multiple applicable same-tier extensions")
                    .with_note(Diagnostic::note(
                        "no implicit priority is applied; qualify the receiver's extension \
                         explicitly or relate the declarations with an explicit overload group",
                    )),
                );
                self.types.insert(node, self.cx.error());
                self.cx.error()
            }
        }
    }

    /// Unifies `recv` against an extension's receiver pattern to infer the
    /// block generic substitutions (repeated generics express structural
    /// equality). Returns the block substitution maps on a match: the type
    /// generics to `TyId`s and the **const** generics (Phase 48 I3 / Phase 54)
    /// to const terms.
    pub(crate) fn match_extension_receiver(
        &mut self,
        ext: &ExtensionBlock,
        recv: TyId,
    ) -> Option<(
        HashMap<DefId, TyId>,
        HashMap<u32, crate::const_generic::ConstTerm>,
    )> {
        let mut map: HashMap<DefId, TyId> = HashMap::new();
        let mut const_map: HashMap<u32, crate::const_generic::ConstTerm> = HashMap::new();
        for g in &ext.generics {
            // A const block generic binds from the receiver's const arguments, not
            // a fresh type variable.
            if self.tables.const_param_defs.contains(g) {
                continue;
            }
            let var = self.fresh_for_generic(*g);
            map.insert(*g, var);
        }
        self.bind_extension_consts(ext, recv, &mut const_map);
        let pattern = self.substitute_const(ext.receiver_pattern, &map, &const_map);
        if self.cx.unify(recv, pattern) {
            return Some((map, const_map));
        }
        // Phase 48 §5.5: an extension declared on an *interface* receiver pattern

        // applies to a concrete implementer that implements it. The receiver's

        // implemented interface arguments (recorded per implementing type) bind

        // the block generics, so a *parameterized* pattern

        // (`extension<T> IteratorMethods for Iterator<T>`, Phase 50 §3.4) infers `T`

        // from `ArrayIter<i32> implements Iterator<i32>`. A pattern with no

        // arguments needs no inference, so it matches a generic-free block.

        let recv_kind = self.cx.kind(self.cx.resolve(recv)).clone();
        let pat_kind = self.cx.kind(self.cx.resolve(pattern)).clone();
        if let TyKind::Interface(iface, _) = pat_kind {
            let recv_nominal = match recv_kind {
                TyKind::Struct(def, _) | TyKind::Class(def, _) => Some(def),

                _ => None,
            };

            if let Some(def) = recv_nominal {
                if implements_interface(&self.tables, def, iface) {
                    if ext.receiver_args.is_empty() {
                        if ext.generics.is_empty() {
                            return Some((map, const_map));
                        }
                    } else {
                        let decl_map = self.decl_param_map(recv);

                        if let Some(args) = self.tables.impl_iface_args.get(&(def, iface)).cloned()
                        {
                            if args.len() == ext.receiver_args.len() {
                                for (pattern_arg, recv_arg) in
                                    ext.receiver_args.iter().zip(args.iter())
                                {
                                    let pattern_arg = self.substitute(*pattern_arg, &map);

                                    let recv_arg = self.substitute(*recv_arg, &decl_map);

                                    if !self.cx.unify(pattern_arg, recv_arg) {
                                        return None;
                                    }
                                }

                                if !self.map_has_unbound(&map) {
                                    return Some((map, const_map));
                                }
                            }
                        }
                    }
                }
            }
        }

        // Class receivers accept a subtype (inherited extension methods),

        // matching the ordinary class upcast used by `expect_coerce`. The base

        // class's type arguments are not recoverable from `class_base`, so only

        // accept when every block generic is already bound; otherwise the

        // candidate is genuinely inapplicable (do not record an unresolved

        // instance).

        let recv_kind = self.cx.kind(self.cx.resolve(recv)).clone();
        let pat_kind = self.cx.kind(self.cx.resolve(pattern)).clone();
        if let TyKind::Interface(iface, _) = pat_kind {
            if let TyKind::Struct(def, _) | TyKind::Class(def, _) = recv_kind {
                if implements_interface(&self.tables, def, iface) {
                    return Some((map, const_map));
                }
            }
        }
        // matching the ordinary class upcast used by `expect_coerce`. The base
        // class's type arguments are not recoverable from `class_base`, so only
        // accept when every block generic is already bound; otherwise the
        // candidate is genuinely inapplicable (do not record an unresolved
        // instance).
        let recv_kind = self.cx.kind(self.cx.resolve(recv)).clone();
        let pat_kind = self.cx.kind(self.cx.resolve(pattern)).clone();
        if let (TyKind::Class(sub, _), TyKind::Class(sup, _)) = (recv_kind, pat_kind) {
            if self.is_class_subtype(sub, sup) && !self.map_has_unbound(&map) {
                return Some((map, const_map));
            }
        }
        None
    }

    /// True when any substitution in `map` is still an unresolved inference
    /// variable (so recording it would produce a broken instance).
    pub(crate) fn map_has_unbound(&self, map: &HashMap<DefId, TyId>) -> bool {
        map.values().any(|ty| {
            matches!(
                self.cx.kind(self.cx.resolve(*ty)),
                TyKind::Infer(_) | TyKind::Unknown
            )
        })
    }

    /// Phase 48 I3 / Phase 54 §6 I5: bind an extension's const block generics from
    /// the receiver's const arguments, positionally against the receiver pattern's
    /// const terms — `extension<const N: usize> Buf<N>` matches `Buf<3>` with `N = 3`.
    /// A repeated const generic (`mat<T, N, N>`) binds from its first occurrence,
    /// so the substituted pattern's second occurrence must still unify.
    pub(crate) fn bind_extension_consts(
        &mut self,
        ext: &ExtensionBlock,
        recv: TyId,
        out: &mut HashMap<u32, crate::const_generic::ConstTerm>,
    ) {
        use crate::const_generic::ConstTerm;
        let pat_consts = match self.cx.kind(self.cx.resolve(ext.receiver_pattern)).clone() {
            TyKind::Struct(_, a) | TyKind::Class(_, a) => a.consts,
            _ => return,
        };
        let recv_consts = match self.cx.kind(self.cx.resolve(recv)).clone() {
            TyKind::Struct(_, a) | TyKind::Class(_, a) => a.consts,
            _ => return,
        };
        for (p, r) in pat_consts.iter().zip(recv_consts.iter()) {
            if let ConstTerm::Param(id) = p {
                if ext.generics.iter().any(|g| g.0 == *id) {
                    out.insert(*id, r.clone());
                }
            }
        }
    }

    /// Checks an extension's applicability predicates (block generic bounds
    /// and the extension-level `where`) against an inferred block substitution.
    /// Undecidable predicates do not exclude the candidate; only a provably
    /// failed predicate does.
    pub(crate) fn extension_predicates_hold(
        &mut self,
        ext: &ExtensionBlock,
        map: &HashMap<DefId, TyId>,
        const_env: &HashMap<u32, crate::const_generic::ConstTerm>,
    ) -> bool {
        self.failing_extension_constraint(ext, map, const_env)
            .is_none()
    }

    /// The constraint that rejects this receiver, spelled as the extension
    /// declared it (A48-01): the failing generic bound, or the `where` clause,
    /// so E4803 names what is not satisfied instead of only saying that *some*
    /// constraint is.
    pub(crate) fn failing_extension_constraint(
        &mut self,
        ext: &ExtensionBlock,
        map: &HashMap<DefId, TyId>,
        const_env: &HashMap<u32, crate::const_generic::ConstTerm>,
    ) -> Option<String> {
        for g in &ext.generics {
            let Some(bounds) = self.tables.param_bounds.get(g).cloned() else {
                continue;
            };
            let Some(concrete) = map.get(g).copied() else {
                return Some(format!("the type parameter `{}`", self.defs.get(*g).name));
            };
            for bound in bounds {
                let required = self.bound_required_args(*g, bound, map);
                if matches!(
                    self.check_bound(concrete, bound, &required),
                    BoundCheck::Unsatisfied
                ) {
                    return Some(format!("the bound on `{}`", self.defs.get(*g).name));
                }
            }
        }
        if let Some(clause) = &ext.where_clause {
            if self.eval_predicate(clause, map, const_env) == Some(false) {
                return Some(format!("`{}`", predicate_text(clause)));
            }
        }
        None
    }

    /// Whether the *arguments* of a parameterized interface bound match.
    ///
    /// Phase 50 §3.4: a parameterized interface's arguments are part of the
    /// contract, so `Counter implements Iterator<u8>` must not satisfy
    /// `I: Iterator<i32>` — a body that read `i32` elements through the bound
    /// would be reading the implementer's `u8`. Unification both binds an
    /// inference variable and rejects a concrete mismatch. A comparison that
    /// involves an unresolved parameter (or an arity mismatch) is **not** a
    /// rejection: it is left to the def-only rule, which is the recorded
    /// conservative boundary for a bound written in terms of an enclosing
    /// parameter.
    pub(crate) fn bound_args_match(&mut self, declared: &[TyId], required: &[TyId]) -> bool {
        if declared.is_empty() || required.is_empty() || declared.len() != required.len() {
            return true;
        }
        let unresolved = |kind: &TyKind| {
            matches!(
                kind,
                TyKind::Awaited(_)
                    | TyKind::Param(_)
                    | TyKind::Infer(_)
                    | TyKind::Unknown
                    | TyKind::Error
            )
        };
        let mut pairs = Vec::with_capacity(declared.len());
        for (declared, required) in declared.iter().zip(required.iter()) {
            let declared = self.cx.resolve(*declared);
            let required = self.cx.resolve(*required);
            if unresolved(&self.cx.kind(declared).clone())
                || unresolved(&self.cx.kind(required).clone())
            {
                continue;
            }
            pairs.push((declared, required));
        }
        pairs
            .into_iter()
            .all(|(declared, required)| self.cx.unify(declared, required))
    }

    /// The declared arguments of `param`'s `iface` bound, read through the
    /// instantiation `map` (an enclosing parameter may appear in them, and a
    /// bound written before it resolves is filled in at the use site).
    pub(crate) fn bound_required_args(
        &mut self,
        param: DefId,
        iface: DefId,
        map: &HashMap<DefId, TyId>,
    ) -> Vec<TyId> {
        self.tables
            .param_bound_args
            .get(&(param, iface))
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|arg| self.substitute(arg, map))
            .collect()
    }

    /// The bound verdict for a **nominal implementer def** (a declared type or a
    /// seeded builtin scalar), reading its `implements` clause arguments through
    /// `recv`'s instantiation when the bound is parameterized.
    pub(crate) fn nominal_bound(
        &mut self,
        d: DefId,
        recv: TyId,
        bound: DefId,
        required_args: &[TyId],
    ) -> BoundCheck {
        if !implements_interface(&self.tables, d, bound) {
            return BoundCheck::Unsatisfied;
        }
        if required_args.is_empty() {
            return BoundCheck::Satisfied;
        }
        let Some(declared) = self.tables.impl_iface_args.get(&(d, bound)).cloned() else {
            return BoundCheck::Undecided;
        };
        let map = self.decl_param_map(recv);
        let declared: Vec<TyId> = declared.iter().map(|a| self.substitute(*a, &map)).collect();
        if self.bound_args_match(&declared, required_args) {
            BoundCheck::Satisfied
        } else {
            BoundCheck::Unsatisfied
        }
    }

    /// Checks an inferred concrete type against a declared interface bound,
    /// including the bound's arguments when it is parameterized. See
    /// [`BoundCheck`].
    pub(crate) fn check_bound(
        &mut self,
        concrete: TyId,
        bound: DefId,
        required_args: &[TyId],
    ) -> BoundCheck {
        let concrete = self.cx.resolve(concrete);
        match self.cx.kind(concrete).clone() {
            TyKind::Struct(d, _) | TyKind::Enum(d, _) | TyKind::Class(d, _) => {
                self.nominal_bound(d, concrete, bound, required_args)
            }
            // An enclosing generic parameter: satisfiable only if it declares
            // this bound, and only if its own declared arguments agree when the
            // bound is parameterized.
            TyKind::Param(p) => {
                let ok = self
                    .tables
                    .param_bounds
                    .get(&p)
                    .map(|bs| bs.contains(&bound))
                    .unwrap_or(false);
                if !ok {
                    return BoundCheck::Unsatisfied;
                }
                if required_args.is_empty() {
                    return BoundCheck::Satisfied;
                }
                let declared = self
                    .tables
                    .param_bound_args
                    .get(&(p, bound))
                    .cloned()
                    .unwrap_or_default();
                if self.bound_args_match(&declared, required_args) {
                    BoundCheck::Satisfied
                } else {
                    BoundCheck::Unsatisfied
                }
            }
            // An interface *value* type (Phase 50 I4-R2 rev 57) is the existential
            // implementer of its own contract: a DecodeCodec value stands where the
            // bound DecodeCodec is required, which is what lets the type-erased
            // adapter carry a codec the fluent surface selected at run time. A
            // different interface is not satisfied - that question is the runtime
            // identity of Phase 52 52C, not a static bound.
            TyKind::Interface(d, args) => {
                if d != bound {
                    return BoundCheck::Unsatisfied;
                }
                if required_args.is_empty() {
                    return BoundCheck::Satisfied;
                }
                if self.bound_args_match(args.types(), required_args) {
                    BoundCheck::Satisfied
                } else {
                    BoundCheck::Unsatisfied
                }
            }
            TyKind::Awaited(_) | TyKind::Infer(_) | TyKind::Unknown | TyKind::Error => {
                BoundCheck::Undecided
            }
            // A primitive scalar's conformance is registered under its seeded
            // builtin def (Phase 50 §3.2/§3.5), exactly as the receiver path
            // resolves it; a scalar has no declaration parameters.
            kind => match crate::tables::builtin_type_def(self.defs, &kind) {
                Some(d) => self.nominal_bound(d, concrete, bound, required_args),
                // Any other concrete type (tuple, function, slice, …) cannot
                // implement a nominal interface.
                None => BoundCheck::Unsatisfied,
            },
        }
    }

    /// Phase 50 §3.4: reports **E2406** for each declared interface bound an
    /// inferred generic argument does not satisfy, reading the bound's arguments
    /// as well. The free-function, class-overload, and interface-default call
    /// paths each carried a copy of a def-only test, so a
    /// `Counter implements Iterator<u8>` implementer satisfied `I: Iterator<i32>` and
    /// a body read the implementer's element type as the bound's.
    ///
    /// An argument that is still a numeric literal variable (`free(7)`) cannot be decided
    /// before the literal defaults, so the call is kept in `pending_call_bounds` and checked
    /// again in `finish` (BOUND-INT-LITERAL-UNCHECKED). The diagnostic is anchored at the
    /// call, with the bound declaration as a secondary label.
    pub(crate) fn check_call_param_bounds(
        &mut self,
        generics: &[DefId],
        map: &HashMap<DefId, TyId>,
        span: Span,
    ) {
        let deferred: Vec<DefId> = generics
            .iter()
            .copied()
            .filter(|g| {
                self.tables.param_bounds.contains_key(g)
                    && map.get(g).is_some_and(|t| {
                        let t = self.cx.resolve(*t);
                        matches!(self.cx.kind(t), TyKind::Infer(v)
                            if self.cx.is_int_var(*v) || self.cx.is_float_var(*v))
                    })
            })
            .collect();
        if !deferred.is_empty() {
            self.pending_call_bounds.push((deferred, map.clone(), span));
        }
        self.report_call_param_bounds(generics, map, span);
    }

    /// Reports **E2406** for each decided bound of `generics` the substitution `map` does not
    /// satisfy. A still-open argument is `Undecided` and skipped here.
    pub(crate) fn report_call_param_bounds(
        &mut self,
        generics: &[DefId],
        map: &HashMap<DefId, TyId>,
        span: Span,
    ) {
        for generic in generics {
            let Some(bounds) = self.tables.param_bounds.get(generic).cloned() else {
                continue;
            };
            let Some(&concrete) = map.get(generic) else {
                continue;
            };
            let concrete = self.cx.resolve(concrete);
            for bound in bounds {
                let required = self.bound_required_args(*generic, bound, map);
                if !matches!(
                    self.check_bound(concrete, bound, &required),
                    BoundCheck::Unsatisfied
                ) {
                    continue;
                }
                let subject = match self.cx.kind(concrete).clone() {
                    TyKind::Struct(d, _) | TyKind::Enum(d, _) | TyKind::Class(d, _) => {
                        self.defs.get(d).name.to_string()
                    }
                    kind => crate::tables::builtin_type_def(self.defs, &kind)
                        .map(|d| self.defs.get(d).name.to_string())
                        .unwrap_or_else(|| self.cx.display(concrete)),
                };
                // A parameterized bound is named with its arguments, or a
                // mismatch reads as "does not satisfy the bound Iterator" when
                // the def *is* implemented (with other arguments).
                let bound_text = if required.is_empty() {
                    self.defs.get(bound).name.to_string()
                } else {
                    let args: Vec<String> = required.iter().map(|a| self.cx.display(*a)).collect();
                    format!("{}<{}>", self.defs.get(bound).name, args.join(", "))
                };
                let generic_name = self.defs.get(*generic).name.to_string();
                self.errors.push(
                    Diagnostic::error(
                        "E2406",
                        format!("`{subject}` does not satisfy the generic bound `{bound_text}`"),
                    )
                    .with_primary(
                        span,
                        format!("`{generic_name}` is inferred as `{subject}` here"),
                    )
                    .with_note(
                        Diagnostic::note(format!("the bound `{bound_text}` is declared here"))
                            .with_primary(self.defs.get(bound).span, "bound declared here"),
                    ),
                );
            }
        }
    }

    /// Finalizes a uniquely-selected extension method: infers method generics
    /// from the arguments, checks receiver access, coerces the receiver and
    /// arguments, checks the method bounds/`where`, and records the combined
    /// block+method substitution for monomorphization.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn finish_extension_method(
        &mut self,
        mdef: DefId,
        ext: &ExtensionBlock,
        mut map: HashMap<DefId, TyId>,
        const_map: HashMap<u32, crate::const_generic::ConstTerm>,
        recv_access: Option<Access>,
        base_ty: TyId,
        base: &Expr,
        args: &[Expr],
        span: Span,
        node: NodeId,
        name: &Symbol,
    ) -> TyId {
        let Some(sig) = self.tables.fn_sigs.get(&mdef).cloned() else {
            return self.cx.error();
        };
        let demand = self.tables.method_recv_access.get(&mdef).copied().flatten();
        self.reject_write_return_receiver(demand, base);
        if self.reject_weak_receiver_access(name, demand, recv_access, span) {
            self.types.insert(node, self.cx.error());
            return self.cx.error();
        }
        self.reject_fixed_address_receiver(demand, base, base_ty);
        // Method generics are inferred from the remaining arguments.
        for g in &sig.generics {
            let var = self.fresh_for_generic(*g);
            map.insert(*g, var);
        }
        let recv_param = sig
            .params
            .first()
            .map(|p| self.substitute_const(*p, &map, &const_map))
            .unwrap_or_else(|| self.cx.unit());
        self.expect_coerce(base_ty, recv_param, base.span);
        let inst_params: Vec<TyId> = sig
            .params
            .get(1..)
            .unwrap_or(&[])
            .iter()
            .map(|t| self.substitute_const(*t, &map, &const_map))
            .collect();
        if inst_params.len() != args.len() {
            self.errors.push(
                Diagnostic::error(
                    "E0303",
                    format!(
                        "this method takes {} argument(s) but {} were supplied",
                        inst_params.len(),
                        args.len()
                    ),
                )
                .with_primary(span, "wrong number of arguments"),
            );
        }
        for (index, (arg, param)) in args.iter().zip(inst_params.iter()).enumerate() {
            let access = sig.param_access.get(1 + index).copied();
            let _ = self.check_arg_coerced(arg, *param, arg.span, access);
        }
        self.check_inferred_param_bounds(&sig.generics, &map);
        self.check_method_where_clause(mdef, &map, &const_map, span);

        let mut types: Vec<TyId> = ext
            .generics
            .iter()
            .filter(|g| !self.tables.const_param_defs.contains(g))
            .map(|g| self.cx.resolve(map[g]))
            .collect();
        types.extend(sig.generics.iter().map(|g| self.cx.resolve(map[g])));
        // Phase 48 I3 / Phase 54: the const block generics are part of the
        // instance identity, so the instance carries their inferred values.
        let consts = crate::const_generic::ConstSubsts::new(
            ext.generics
                .iter()
                .filter(|g| self.tables.const_param_defs.contains(g))
                .map(|g| {
                    const_map
                        .get(&g.0)
                        .cloned()
                        .unwrap_or(crate::const_generic::ConstTerm::Value(
                            crate::const_generic::ConstValue::Usize(0),
                        ))
                })
                .collect(),
        );
        let substs: GenericArgs = GenericArgs { types, consts };
        self.call_substs.insert(node, substs.clone());
        if !self
            .instances
            .iter()
            .any(|(d, s)| *d == mdef && s == &substs)
        {
            self.instances.push((mdef, substs));
        }
        self.method_calls.insert(node, mdef);
        self.method_use_spans.insert(node, span);
        let ret = self.substitute_const(sig.ret, &map, &const_map);
        self.types.insert(node, ret);
        ret
    }

    /// Ranks the members of an extension method overload group (Phase 24 §5.4,
    /// Phase 48 §5.3–§5.5). Generic members are ranked by the frozen specificity
    /// order (`exact concrete > constrained generic > allowed conversion >
    /// unconstrained generic`); block generics are already inferred from the
    /// receiver. Lifts the I1-A **E4808** guard.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn check_extension_overload(
        &mut self,
        members: &[DefId],
        ext: &ExtensionBlock,
        block_map: HashMap<DefId, TyId>,
        const_map: HashMap<u32, crate::const_generic::ConstTerm>,
        recv_access: Option<Access>,
        recv_ty: TyId,
        base: &Expr,
        args: &[Expr],
        span: Span,
        node: NodeId,
    ) -> TyId {
        let recv_span = span;
        let arg_tys: Vec<TyId> = args.iter().map(|a| self.check_expr(a)).collect();
        let mut best: Option<(u8, DefId)> = None;
        let mut ambiguous = false;
        let mut access_blocked = false;
        for mdef in members {
            let Some(sig) = self.tables.fn_sigs.get(mdef).cloned() else {
                continue;
            };
            if sig.params.len() != arg_tys.len() + 1 || sig.params.is_empty() {
                continue;
            }
            // Infer this member's method generics on top of the block map, so
            // its parameter types can be compared against the arguments.
            let mut map = block_map.clone();
            for g in &sig.generics {
                let var = self.fresh_for_generic(*g);
                map.insert(*g, var);
            }
            // Block-substituted parameters keep method generics as `Param`, so
            // `probe_generic_bounds` can still locate them.
            let block_params: Vec<TyId> = sig
                .params
                .iter()
                .map(|p| self.substitute_const(*p, &block_map, &const_map))
                .collect();
            let member_params: Vec<TyId> = block_params
                .iter()
                .map(|p| self.substitute_const(*p, &map, &const_map))
                .collect();
            if !self.coerce_ok(recv_ty, member_params[0]) {
                continue;
            }
            let recv_demand = self.tables.method_recv_access.get(mdef).copied().flatten();
            if access_rank(recv_demand) > access_rank(recv_access) {
                access_blocked = true;
                continue;
            }
            let rank = if !sig.generics.is_empty() {
                let probe_access: Vec<Access> = sig
                    .param_access
                    .iter()
                    .skip(1)
                    .copied()
                    .take(block_params.len().saturating_sub(1))
                    .collect();
                let probe_sig = FnSig {
                    abi: FunctionAbi::Internal,
                    param_access: probe_access,
                    params: block_params[1..].to_vec(),
                    ret: sig.ret,
                    generics: sig.generics.clone(),
                };
                match self.probe_generic_bounds(&probe_sig, &arg_tys) {
                    GenericBoundProbe::Unmet => continue,
                    GenericBoundProbe::Satisfied => 1,
                    GenericBoundProbe::Unconstrained | GenericBoundProbe::Undecided => 3,
                }
            } else {
                let mut exact = true;
                let mut ok = true;
                for (arg, (at, p)) in args
                    .iter()
                    .zip(arg_tys.iter().zip(member_params[1..].iter()))
                {
                    if self.cx.resolve(*at) == self.cx.resolve(*p) {
                        continue;
                    }
                    exact = false;
                    if !self.coerce_ok(*at, *p) && !self.array_literal_coerces_to(arg, *p) {
                        ok = false;
                        break;
                    }
                }
                if !ok {
                    continue;
                }
                if exact {
                    0
                } else {
                    2
                }
            };
            if let Some(pdefs) = self.tables.fn_param_defs.get(mdef).cloned() {
                let rest: &[DefId] = pdefs.get(1..).unwrap_or(&[]);
                if self.args_access_excluded(args, rest) {
                    access_blocked = true;
                    continue;
                }
            }
            match best {
                None => {
                    best = Some((rank, *mdef));
                    ambiguous = false;
                }
                Some((brank, _)) => {
                    if rank < brank {
                        best = Some((rank, *mdef));
                        ambiguous = false;
                    } else if rank == brank {
                        ambiguous = true;
                    }
                }
            }
        }
        if best.is_none() && !ambiguous && access_blocked {
            self.errors.push(
                Diagnostic::error(
                    "E2803",
                    "no overload candidate accepts this receiver access",
                )
                .with_primary(recv_span, "receiver access not satisfied"),
            );
            return self.cx.error();
        }
        if ambiguous {
            self.errors.push(
                Diagnostic::error("E2702", "ambiguous method overload")
                    .with_primary(span, "more than one candidate matches"),
            );
            return self.cx.error();
        }
        let Some((_, chosen)) = best else {
            self.errors.push(
                Diagnostic::error("E2701", "no matching method overload")
                    .with_primary(span, "no candidate matches"),
            );
            return self.cx.error();
        };
        // Phase 40 §7 rev 9 (E4009): an overload member may carry
        // `@trusted_access`.
        self.reject_trusted_access_call(chosen, span);
        self.reject_write_return_receiver(
            self.tables
                .method_recv_access
                .get(&chosen)
                .copied()
                .flatten(),
            base,
        );
        self.reject_fixed_address_receiver(
            self.tables
                .method_recv_access
                .get(&chosen)
                .copied()
                .flatten(),
            base,
            recv_ty,
        );
        let Some(sig) = self.tables.fn_sigs.get(&chosen).cloned() else {
            return self.cx.error();
        };
        // Rebuild the chosen member's map and finalize it.
        let mut map = block_map;
        for g in &sig.generics {
            let var = self.fresh_for_generic(*g);
            map.insert(*g, var);
        }
        let inst_params: Vec<TyId> = sig
            .params
            .get(1..)
            .unwrap_or(&[])
            .iter()
            .map(|t| self.substitute_const(*t, &map, &const_map))
            .collect();
        for (arg, param) in args.iter().zip(inst_params.iter()) {
            let at = self
                .types
                .get(&arg.id)
                .copied()
                .unwrap_or_else(|| self.check_expr(arg));
            self.expect_coerce_value(arg, at, *param, arg.span);
        }
        self.check_inferred_param_bounds(&sig.generics, &map);
        self.check_method_where_clause(chosen, &map, &const_map, span);
        let mut substs: Vec<TyId> = ext
            .generics
            .iter()
            .map(|g| self.cx.resolve(map[g]))
            .collect();
        substs.extend(sig.generics.iter().map(|g| self.cx.resolve(map[g])));
        let substs: GenericArgs = GenericArgs::types_only(substs);
        self.call_substs.insert(node, substs.clone());
        if !self
            .instances
            .iter()
            .any(|(d, s)| *d == chosen && s == &substs)
        {
            self.instances.push((chosen, substs));
        }
        self.method_calls.insert(node, chosen);
        self.method_use_spans.insert(node, span);
        self.overload_calls.insert(node, chosen);
        self.overload_call_spans.insert(node, span);
        let ret = self.substitute(sig.ret, &map);
        self.types.insert(node, ret);
        ret
    }

    /// The shared body of a type-member call, given the already-lowered receiver
    /// type `of` (from `T.member(Ã¢â‚¬Â¦)` or `member::<T>(Ã¢â‚¬Â¦)`).
    /// Phase 48 rev 9: type-checks an associated-function call `Type.name(args)`
    /// against a receiver-less extension function (all parameters are ordinary
    /// arguments; there is no receiver).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn check_static_extension_call(
        &mut self,
        name: &str,
        mdef: DefId,
        of: TyId,
        args: &[Expr],
        span: Span,
        node: NodeId,
        explicit: Option<&[TypeRef]>,
    ) -> TyId {
        self.reject_trusted_access_call(mdef, span);
        let Some(sig) = self.tables.fn_sigs.get(&mdef).cloned() else {
            self.errors.push(
                Diagnostic::error("E3506", format!("`{name}` has no signature"))
                    .with_primary(span, "unknown associated function"),
            );
            return self.cx.error();
        };
        // Phase 50 I4: an associated function declared by a **generic**
        // extension (`extension<T> UniquePtr<T>`) binds the block generics from
        // the receiver **type** written at the call site
        // (`UniquePtr<i32>.try_with_allocator(Ã¢â‚¬Â¦)`). HIR orders the instance
        // substitution as the block generics followed by the method's own
        // (mirroring a receiver-dot extension call).
        let ext = self
            .tables
            .method_extension
            .get(&mdef)
            .and_then(|ext_def| self.tables.extensions.get(ext_def))
            .cloned();
        let mut map: HashMap<DefId, TyId> = HashMap::new();
        let mut block_substs: Vec<TyId> = Vec::new();
        if let Some(ext) = ext {
            let Some((block_map, _const_map)) = self.match_extension_receiver(&ext, of) else {
                self.errors.push(Diagnostic::error("E0303", format!(
                    "associated function `{name}`: receiver does not match the declaring extension's pattern"
                )).with_primary(span, "receiver type does not match"));
                return self.cx.error();
            };
            for generic in &ext.generics {
                // A const parameter of the extension block (`extension<T,
                // const N: usize>`) has no `TyId` substitution here, and the
                // instance substitution below is type-only; report instead of
                // panicking on the missing key (A47-08).
                let Some(arg) = block_map.get(generic).copied() else {
                    self.errors.push(
                        Diagnostic::error(
                            "E3506",
                            format!(
                                "associated function `{name}`: the declaring extension has a \
                                     const parameter, which an associated-function call does not \
                                     bind yet; construct the value directly or use a free function"
                            ),
                        )
                        .with_primary(span, "const-generic extension"),
                    );
                    return self.cx.error();
                };
                let arg = self.cx.resolve(arg);
                map.insert(*generic, arg);
                block_substs.push(arg);
            }
            if let Some(constraint) = self.failing_extension_constraint(&ext, &map, &HashMap::new())
            {
                self.errors.push(Diagnostic::error("E4803", format!(
                    "associated function `{name}`: extension constraint {constraint} is not satisfied"
                )).with_primary(span, "extension predicate not satisfied"));
                return self.cx.error();
            }
        }
        // A generic method of an associated function has no receiver to infer
        // from, so its own type arguments must be written
        // (`Type.member<T>(Ã¢â‚¬Â¦)`).
        if !sig.generics.is_empty() {
            let Some(type_args) = explicit else {
                self.errors.push(
                    Diagnostic::error(
                        "E3506",
                        format!(
                            "associated function `{name}` declares its own generics; supply \
                             them explicitly (`Type.{name}<T>(Ã¢â‚¬Â¦)`)"
                        ),
                    )
                    .with_primary(span, "generic associated function"),
                );
                return self.cx.error();
            };
            if type_args.len() != sig.generics.len() {
                self.errors.push(
                    Diagnostic::error(
                        "E3506",
                        format!(
                            "`{name}` takes {} type argument(s) but {} were supplied",
                            sig.generics.len(),
                            type_args.len()
                        ),
                    )
                    .with_primary(span, "wrong number of type arguments"),
                );
            }
            for (generic, type_arg) in sig.generics.iter().zip(type_args.iter()) {
                let ty = self.lower_type(type_arg);
                self.types.insert(type_arg.id, ty);
                map.insert(*generic, ty);
            }
        }
        self.check_inferred_param_bounds(&sig.generics, &map);
        self.check_method_where_clause(mdef, &map, &HashMap::new(), span);
        let inst_params: Vec<TyId> = sig
            .params
            .iter()
            .map(|param| self.substitute(*param, &map))
            .collect();
        if inst_params.len() != args.len() {
            self.errors.push(
                Diagnostic::error(
                    "E0303",
                    format!(
                        "associated function `{name}` takes {} argument(s) but {} were supplied",
                        inst_params.len(),
                        args.len()
                    ),
                )
                .with_primary(span, "wrong number of arguments"),
            );
            return self.cx.error();
        }
        for (index, (arg, param)) in args.iter().zip(inst_params.iter()).enumerate() {
            let access = sig.param_access.get(index).copied();
            self.check_arg_coerced(arg, *param, arg.span, access);
        }
        if !sig.generics.is_empty() || !block_substs.is_empty() {
            let mut substs = block_substs;
            substs.extend(
                sig.generics
                    .iter()
                    .map(|generic| self.cx.resolve(map[generic])),
            );
            let substs: GenericArgs = GenericArgs::types_only(substs);
            self.call_substs.insert(node, substs.clone());
            if !self
                .instances
                .iter()
                .any(|(def, s)| *def == mdef && s == &substs)
            {
                self.instances.push((mdef, substs));
            }
        }
        self.method_calls.insert(node, mdef);
        let ret = self.substitute(sig.ret, &map);
        self.types.insert(node, ret);
        ret
    }
}

/// The identifier span of an overload-group call's callee. A bare group call
/// is a path; a qualified one is a field whose name is the last segment. Any
/// other callee shape (an explicit type-application expression) contributes no
/// reference, so the rename never edits a span that includes arguments.
fn overload_callee_span(callee: &Expr) -> Option<Span> {
    match &callee.kind {
        ExprKind::Path(_) => Some(callee.span),
        ExprKind::Field { name_span, .. } => Some(*name_span),
        _ => None,
    }
}
