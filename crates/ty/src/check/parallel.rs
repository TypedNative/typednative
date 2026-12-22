//! parallel.
//!
//! Extracted verbatim from `check.rs` (CR-ty-14); the methods are one
//! coherent group and stay inherent methods on `Checker`.

use super::*;

impl<'a> Checker<'a> {
    /// Phase 47 §21 (increment E): validate a `let local` / `let reduce … with
    /// op` declaration and register the reducer, so every update to it is checked
    /// as a combine of its declared operator (E4709).
    pub(crate) fn check_parallel_let(
        &mut self,
        stmt: &Stmt,
        parallel: &ParallelLet,
        ty: TyId,
        name: &Symbol,
        name_span: Span,
    ) {
        // Phase 47 increment I: a pooled body's per-slot views need one typed cell
        // block each (`RawColumn<T>`, the slice-shaped storage); the HIR lowerer
        // shares the type context read-only, so the block type is interned here,
        // where every `let local`/`let reduce` binding is already validated.
        let elem = self.cx.resolve(ty);
        self.cx.mk(TyKind::RawColumn(elem));
        let ParallelLet::Reduce { combine } = parallel else {
            // `let local` — one instance per participating execution slot; in v1
            // it is an ordinary binding with the storage marker its region needs.
            // §23 (E4707): the slot's storage is the region's, so the scope records
            // the binding for the address check.
            self.record_region_binding(stmt);
            return;
        };
        let Some(normalized) = combine.combine() else {
            self.errors.push(
                Diagnostic::error(
                    "E4709",
                    "a reduction needs an operator that is pure and associative under its \
                     real runtime semantics (Phase 47 §21.1)",
                )
                .with_primary(
                    combine.span(),
                    "use `wrapping_add`, `wrapping_mul`, `saturating_add`, \
                     `saturating_sub`, `min`, `max`, `&`, `|` or `^`; \
                     trapping/checked arithmetic is not associative",
                ),
            );
            return;
        };
        if !matches!(
            self.cx.kind(self.cx.resolve(ty)),
            TyKind::Int(_) | TyKind::Uint(_)
        ) {
            self.errors.push(
                Diagnostic::error(
                    "E4709",
                    format!(
                        "`{name}` is a floating-point reduction, which needs an explicit \
                         relaxed policy (Phase 47 §22)"
                    ),
                )
                .with_primary(name_span, "v1 reduces integer accumulators only"),
            );
            return;
        }
        if let Some(def) = self.res.def_of(stmt.id) {
            self.reducers.insert(def, normalized);
        }
    }

    /// Phase 47 §23 (increment E, **E4707**): remember a region-local binding of the
    /// innermost `parallel` region, when there is one.
    pub(crate) fn record_region_binding(&mut self, stmt: &Stmt) {
        let Some(def) = self.res.def_of(stmt.id) else {
            return;
        };
        if let Some(scope) = self.parallel_scopes.last_mut() {
            scope.push(def);
        }
    }

    /// Phase 47 §21 (increment E): an update of a reducer must be a combine
    /// update of its declared operator — the compound form (`acc += term`, which
    /// the lowering turns into the declared combine) or the explicit application
    /// (`acc = min(acc, term)`, the only form `min`/`max` have).
    pub(crate) fn check_reduce_update(
        &mut self,
        def: DefId,
        target: &Expr,
        value: &Expr,
        op: Option<BinOp>,
        span: Span,
    ) {
        let Some(combine) = self.reducers.get(&def).copied() else {
            return;
        };
        let ok = match op {
            // The written operator is sugar for the *declared* combine (`acc += term`
            // applies whatever the reduction declared), so it is the declared combine's
            // own compound spelling that must match — which is what lets a
            // `with wrapping_add` accumulator take `+=` the way a `with saturating_add`
            // one does (both declare `Add`).
            Some(written) => combine.compound() == Some(written),
            None => self.is_combine_application(combine, def, value),
        };
        if ok {
            return;
        }
        let _ = target;
        self.errors.push(
            Diagnostic::error(
                "E4709",
                "a reduction accumulator is only combined into (Phase 47 §21)",
            )
            .with_primary(
                span,
                "write the declared combine, e.g. `acc += term` or `acc = min(acc, term)`",
            ),
        );
    }

    /// True when `value` is the declared combine applied to the accumulator
    /// itself: `min(acc, term)` (a builtin call) or `acc & term` (a bitwise
    /// operator).
    pub(crate) fn is_combine_application(
        &self,
        combine: ReduceCombine,
        def: DefId,
        value: &Expr,
    ) -> bool {
        if let Some(name) = combine.builtin() {
            if let ExprKind::Call { callee, args } = &value.kind {
                if let ExprKind::Path(callee_name) = &callee.kind {
                    if callee_name.as_ref() == name && args.len() == 2 {
                        return self.is_accumulator_path(def, &args[0]);
                    }
                }
            }
            return false;
        }
        if let Some(op) = combine.bit() {
            if let ExprKind::Binary {
                op: written, lhs, ..
            } = &value.kind
            {
                return *written == op && self.is_accumulator_path(def, lhs);
            }
        }
        false
    }

    /// True when `e` is a path that denotes the binding `def`.
    pub(crate) fn is_accumulator_path(&self, def: DefId, e: &Expr) -> bool {
        matches!(e.kind, ExprKind::Path(_)) && self.res.def_of(e.id) == Some(def)
    }
    /// Phase 47 §19 (increment F.2): `Shared<T, Policy>.read`/`.write` — the
    /// compiler-owned critical section. The single argument is a closure whose
    /// parameter *is* the protected reference, so an unannotated parameter is seeded
    /// from the value type and the closure type must carry the matching access
    /// (`write` for `write`, `read` for `read`).
    /// Phase 47 §5: a `parallel` region's executor request. Its values are a *static
    /// capacity*, so each is checked as a compile-time constant, and the request must be
    /// honorable: this build's executor grants exactly one participating slot (the stage
    /// gate's sequential-execution mode), so `workers` is a *desired maximum* — a larger
    /// one is a hint and deliberate degradation is permitted, since the design calls it
    /// "a desired maximum … not an instruction to create N OS threads" — while
    /// `require: true` forbids that degradation and is therefore honorable only when the
    /// requested maximum is one. Anything unsatisfiable is **E4713**, never a silently
    /// inert request. The resolved request is recorded by statement node.
    pub(crate) fn check_parallel_options(
        &mut self,
        node: NodeId,
        options: &ast::ParallelOptions,
        iteration: bool,
        span: Span,
    ) -> ast::RegionRequest {
        let mut request = ast::RegionRequest::default();
        if let Some(value) = &options.workers {
            match constant_int(value) {
                Some(n) if n >= 1 && n <= u32::MAX as i64 => request.workers = Some(n as u32),
                _ => self.errors.push(
                    Diagnostic::error("E4713", "`workers` must be a positive constant capacity")
                        .with_primary(value.span, "the desired maximum of participating slots"),
                ),
            }
        }
        if let Some(value) = &options.require {
            match &value.kind {
                ExprKind::Literal(Literal::Bool(flag)) => request.require = *flag,
                _ => self.errors.push(
                    Diagnostic::error("E4713", "`require` must be a constant `bool`").with_primary(
                        value.span,
                        "`true` forbids degradation to a lesser executor",
                    ),
                ),
            }
        }
        if let Some(value) = &options.grainsize {
            if !iteration {
                self.errors.push(
                    Diagnostic::error("E4713", "`grainsize` needs the `parallel for` form")
                        .with_primary(value.span, "a chunk size belongs to the loop form"),
                );
            } else {
                match constant_int(value) {
                    Some(n) if n >= 1 => request.grainsize = Some(n as u32),
                    _ => self.errors.push(
                        Diagnostic::error("E4713", "`grainsize` must be a positive constant")
                            .with_primary(value.span, "the chunk size, in elements"),
                    ),
                }
            }
        }
        // §5: `on` chooses an Executor, which needs the `SystemTopology`/`CoreGroup`
        // model of increment I's placement half. Refused rather than ignored — a
        // placement request that is silently dropped is the functionally inert form the
        // design's §4.2 reasoning rejects.
        if let Some(value) = &options.on {
            self.errors.push(
                Diagnostic::error(
                    "E4713",
                    "`on` needs the executor model (`CoreGroup`/`SystemTopology`)",
                )
                .with_primary(value.span, "placement targets are increment I's"),
            );
        }
        // The capability check: one slot is this build's capacity, so a `require`
        // request is honorable exactly when the desired maximum is one.
        if request.require && request.workers.unwrap_or(1) > 1 {
            self.errors.push(
                Diagnostic::error(
                    "E4713",
                    "this build's executor grants one participating slot, so the requested capacity cannot be provided",
                )
                .with_primary(span, "`require` forbids degrading to what this build can grant"),
            );
        }
        self.parallel_requests.insert(node, request);
        request
    }

    /// Phase 47 §19: whether a `Shared<T, Policy>` policy argument names a recognized
    /// locking policy (`Mutex` or `RwLock`). An unrecognized policy is **E4718** rather
    /// than a silent mutex, because the compiler chooses the runtime lock from it.
    pub(crate) fn is_recognized_policy(&self, policy: Option<TyId>) -> bool {
        match policy {
            Some(argument) => matches!(
                self.cx.kind(self.cx.resolve(argument)),
                TyKind::Struct(def, _)
                    if Some(*def) == self.res.mutex_policy || Some(*def) == self.res.rwlock_policy
            ),
            None => false,
        }
    }

    pub(crate) fn check_critical_section(
        &mut self,
        name: &str,
        value_ty: TyId,
        args: &[Expr],
        span: Span,
    ) -> TyId {
        if args.len() != 1 {
            self.errors.push(
                Diagnostic::error("E3506", format!("`{name}` takes 1 argument"))
                    .with_primary(span, "wrong number of arguments"),
            );
            return self.cx.error();
        }
        let access = if name == "write" {
            Access::Write
        } else {
            Access::Read
        };
        let unit = self.cx.unit();
        let expected = self.cx.mk(TyKind::Func(FnSig {
            params: vec![value_ty],
            param_access: vec![access],
            ret: unit,
            generics: Vec::new(),
            abi: FunctionAbi::Internal,
        }));
        if let ExprKind::Closure { params, .. } = &args[0].kind {
            if let Some(param) = params.first() {
                if matches!(param.ty.kind, TypeRefKind::Error) {
                    if let Some(def) = self.res.def_of(param.id) {
                        self.local_types.insert(def, value_ty);
                    }
                }
            }
        }
        // §19 (E4715): the closure's parameter *is* the protected reference, so the
        // rule "the protected reference must not escape the critical section" binds
        // exactly while that body is checked. The guard is scoped to the closure (and
        // saved/restored, so nested critical sections each get their own).
        let guard = match &args[0].kind {
            ExprKind::Closure { params, .. } => {
                params.first().and_then(|param| self.res.def_of(param.id))
            }
            _ => None,
        };
        let saved_guard = guard.map(|def| self.critical_guard.replace(def));
        let at = self.check_expr(&args[0]);
        if let Some(saved) = saved_guard {
            self.critical_guard = saved;
        }
        self.expect_coerce_value(&args[0], at, expected, args[0].span);
        self.cx.unit()
    }
}
