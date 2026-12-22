//! The larger pattern forms, extracted from `check_pattern` (CR-ty-14).
//!
//! Each method is one arm of `check_pattern`, moved verbatim; it re-destructures its pattern.

use super::*;

impl<'a> Checker<'a> {
    /// A binding pattern, including the canonical extraction binding (Phase 46).
    ///
    /// One arm of `check_pattern`, moved verbatim (CR-ty-14).
    pub(crate) fn check_binding_pattern(
        &mut self,
        pat: &Pat,
        scrut_ty: TyId,
        positive: bool,
        source: Option<&Expr>,
        conditional_root: bool,
    ) {
        let PatKind::Binding { .. } = &pat.kind else {
            unreachable!("check_binding_pattern is called for its own pattern kind");
        };
        // Phase 46 rev 13: at the root of a conditional, a bare
        // identifier is a canonical extraction binding — it binds the
        // enum's `@extraction_target` payload (one layer, post
        // substitution) rather than the whole value. Nested bindings
        // are ordinary payload bindings, so extraction is only applied
        // when `conditional_root` is set.
        let extraction = if conditional_root {
            self.extraction_target_of(scrut_ty)
        } else {
            None
        };
        let bound = match extraction {
            Some(variant) => {
                let payloads = self.enum_variant_payload_subst(scrut_ty, variant);
                let payload_ty = payloads
                    .first()
                    .copied()
                    .unwrap_or_else(|| self.cx.error_id());
                if self.res.def_of(pat.id).is_some() {
                    self.tables.pattern_extraction.insert(pat.id, variant);
                    self.tables.pattern_payload_tys.insert(pat.id, payload_ty);
                }
                payload_ty
            }
            None => {
                // The `some`/`Ok`/`Err` and user-enum branches record the
                // payload type of every sub-pattern; a plain binding must
                // use that record. Re-deriving it here leaves the bound
                // value `unknown`, so a field access or method call on a
                // struct payload is rejected (a scalar payload only works
                // because `unknown` unifies with anything).
                self.tables
                    .pattern_payload_tys
                    .get(&pat.id)
                    .copied()
                    .unwrap_or_else(|| self.payload_type(scrut_ty, positive))
            }
        };
        // Phase 56 rev 16 (LSP F13): the binding's resolved type at the
        // pattern node, so an editor can show it without re-deriving it.
        self.types.insert(pat.id, bound);
        if let Some(def) = self.res.def_of(pat.id) {
            self.local_types.insert(def, bound);
            if self.pattern_binds_read {
                self.read_bindings.insert(def);
            }
            if source.is_some_and(|source| self.expr_is_read_alias(source)) {
                self.explicit_read_bindings.insert(def);
            }
            // Phase 27 rev 3 fix: a binding whose value may carry
            // struct-`data` interface values is tracked like a plain
            // `let` target, so returning it is E0301. The type gate
            // keeps scalar leaves destructured out of a carrying
            // composite clean.
            let carries = source
                .map(|s| self.value_carries_struct_data(s))
                .unwrap_or(false);
            if carries && self.ty_may_carry_struct_data(bound) {
                self.struct_data_locals.insert(def);
            }
        }
    }

    /// A tuple pattern (Phase 46).
    ///
    /// One arm of `check_pattern`, moved verbatim (CR-ty-14).
    pub(crate) fn check_tuple_pattern(
        &mut self,
        pat: &Pat,
        scrut_ty: TyId,
        positive: bool,
        source: Option<&Expr>,
    ) {
        let PatKind::Tuple(elems) = &pat.kind else {
            unreachable!("check_tuple_pattern is called for its own pattern kind");
        };
        let resolved = self.cx.resolve(scrut_ty);
        // Positional sources for tuple literals of matching arity;
        // otherwise every sub-pattern shares the whole source (a
        // tracked non-literal source still carries on doubt, with the
        // Binding type gate keeping scalar leaves clean).
        let positional: Option<&[Expr]> = match source {
            Some(src) => match &src.kind {
                ExprKind::Tuple(src_elems) if src_elems.len() == elems.len() => Some(src_elems),
                _ => None,
            },
            None => None,
        };
        match self.cx.kind(resolved).clone() {
            TyKind::Tuple(tys) => {
                if elems.len() != tys.len() {
                    self.errors.push(
                        Diagnostic::error(
                            "E3901",
                            format!(
                                "tuple pattern has {} element(s) but the value has {}",
                                elems.len(),
                                tys.len()
                            ),
                        )
                        .with_primary(pat.span, "tuple arity mismatch"),
                    );
                    return;
                }
                for (index, (p, t)) in elems.iter().zip(tys.iter()).enumerate() {
                    let sub = positional
                        .and_then(|src_elems| src_elems.get(index))
                        .map_or(source, Some);
                    self.check_pattern(p, *t, positive, sub, false);
                }
            }
            TyKind::PackTuple { fixed, pack } => {
                // A pending pack expansion has unknown arity; check the
                // fixed prefix and treat the rest as unknown.
                let mut tys = fixed;
                if pack.is_some() {
                    while tys.len() < elems.len() {
                        tys.push(self.cx.unknown());
                    }
                }
                if elems.len() != tys.len() {
                    self.errors.push(
                        Diagnostic::error(
                            "E3901",
                            format!(
                                "tuple pattern has {} element(s) but the value has {}",
                                elems.len(),
                                tys.len()
                            ),
                        )
                        .with_primary(pat.span, "tuple arity mismatch"),
                    );
                    return;
                }
                for (index, (p, t)) in elems.iter().zip(tys.iter()).enumerate() {
                    let sub = positional
                        .and_then(|src_elems| src_elems.get(index))
                        .map_or(source, Some);
                    self.check_pattern(p, *t, positive, sub, false);
                }
            }
            _ => {
                self.errors.push(
                    Diagnostic::error("E3901", "a tuple pattern requires a tuple value")
                        .with_primary(pat.span, "not a tuple"),
                );
            }
        }
    }

    /// A variant pattern `Variant(sub...)` (Phase 46).
    ///
    /// One arm of `check_pattern`, moved verbatim (CR-ty-14).
    pub(crate) fn check_enum_pattern(
        &mut self,
        pat: &Pat,
        scrut_ty: TyId,
        positive: bool,
        source: Option<&Expr>,
    ) {
        let PatKind::Enum {
            path,
            path_span,
            args,
            fields,
            dotted,
            ..
        } = &pat.kind
        else {
            unreachable!("check_enum_pattern is called for its own pattern kind");
        };
        // User-defined enum pattern `Variant(sub…)` (G07 core): check
        // the sub-patterns against the variant's substituted payload
        // types. Unresolvable shapes keep the historical lenient
        // behavior (sub-patterns against `unknown`).
        // A bare literal scrutinee (`if let Some(v) = 5`) is still an
        // unresolved numeric `Infer` here; default it first, so the
        // "no variants" test below sees the concrete type the literal
        // would have taken anyway. A real `Optional`/`Enum` is unaffected.
        let resolved = self.default_numeric(self.cx.resolve(scrut_ty));
        let kind = self.cx.kind(resolved).clone();
        // Phase 46 rev 27 (E4614, S23): the leading `.` is the **user-enum**
        // spelling. `Optional` and `Result` are compiler-known and test with
        // their constructor names (`some(v)` / `none`, `Ok(v)` / `Err(e)`);
        // the dotted form is the same test written a second way. It was also
        // half-working: `.none` and `.Ok(v)` did not even cover the absent /
        // `Ok` value (`E0311`). One spelling per position.
        if *dotted {
            let known = match &kind {
                TyKind::Optional(_) => Some("the optional"),
                TyKind::Result(..) => Some("the result"),
                _ => None,
            };
            if let Some(value) = known {
                let note = match path.as_ref() {
                    "some" => "write `some(v)` without the dot",
                    "none" => "write `none` without the dot",
                    "Ok" => "write `Ok(v)` without the dot",
                    _ => "write `Err(e)` without the dot",
                };
                self.errors.push(
                    Diagnostic::error(
                        "E4614",
                        format!(
                            "`.{0}` is not the spelling of {value}; the leading `.` is for a user enum",
                            path.as_ref()
                        ),
                    )
                    .with_primary(pat.span, "the dotted form is the user-enum spelling")
                    .with_note(Diagnostic::note(note)),
                );
                // Keep the payload checked so one mistake gives one error.
                if let TyKind::Result(ok, err) = &kind {
                    let payload = if path.as_ref() == "Ok" { *ok } else { *err };
                    if let Some(arg) = args.first() {
                        self.tables.pattern_payload_tys.insert(arg.id, payload);
                        self.check_pattern(arg, payload, positive, source, false);
                    }
                    return;
                }
            }
        }
        // The parser also represents `some(v)` as an Enum pattern.
        if let TyKind::Optional(inner) = self.cx.kind(resolved).clone() {
            if path.as_ref() == "some" {
                if args.len() != 1 || fields.is_some() {
                    self.errors.push(
                        Diagnostic::error("E0307", "`some` takes 1 argument")
                            .with_primary(pat.span, "wrong number of arguments"),
                    );
                }
                for (index, arg) in args.iter().enumerate() {
                    let ty = if index == 0 { inner } else { self.cx.unknown() };
                    self.tables.pattern_payload_tys.insert(arg.id, ty);
                    self.check_pattern(arg, ty, positive, source, false);
                }
                return;
            }
        }
        let variant = match self.cx.kind(resolved).clone() {
            TyKind::Enum(def, _) => find_enum_variant(self.defs, &self.tables, def, path),
            _ => None,
        };
        let is_enum = matches!(self.cx.kind(resolved), TyKind::Enum(..));
        let Some(variant) = variant else {
            // A misspelled variant against a known enum is a loud
            // error (E0208, the frozen unresolved-variant code), not
            // a silently-true pattern. So is a variant pattern against a
            // **known concrete** type that has no variants at all
            // (`if let Some(v) = 5`), which used to be silently accepted.
            // A scrutinee that is still symbolic (`Infer`/`Unknown`/a
            // `Param`/an `Error`) keeps the lenient behavior, as do the
            // variant-carrying shapes (`Enum` above, `Optional`/`Result`,
            // whose patterns are `None`/`Result`, not `Enum`).
            if is_enum {
                self.errors.push(
                    Diagnostic::error("E0208", format!("unresolved variant `{path}` on this enum"))
                        .with_primary(pat.span, "no such variant"),
                );
            } else if Self::has_no_variants(self.cx.kind(resolved)) {
                self.errors.push(
                    Diagnostic::error("E0208", format!("no variant `{path}` on this type"))
                        .with_primary(pat.span, "this type has no variants"),
                );
            }
            for arg in args {
                let any = self.cx.error();
                self.check_pattern(arg, any, positive, source, false);
            }
            return;
        };
        // The variant name is an exact use of its declaration (LSP F3a).
        self.field_accesses.push(resolve::UseSite {
            def: variant,
            node: pat.id,
            span: *path_span,
            exact: true,
            kind: resolve::UseKind::Variant,
            via_alias: false,
        });
        // A structured variant (phase-46 P46.2.u2) is written only with its braces:
        // `.V { f: p, … }`. Its payload is checked by field name, then in
        // declaration order, so the rest of the arm is the tuple rule.
        let declared_names = self.tables.variant_field_names.get(&variant).cloned();
        match (&declared_names, fields) {
            (Some(declared), Some(written)) => {
                if !self.check_variant_pattern_fields(declared, written, pat.span) {
                    for arg in args {
                        let any = self.cx.error();
                        self.check_pattern(arg, any, positive, source, false);
                    }
                    return;
                }
            }
            (Some(_), None) => {
                self.errors.push(
                    Diagnostic::error(
                        "E0307",
                        format!("variant `{path}` has named fields; write `.{path} {{ … }}`"),
                    )
                    .with_primary(pat.span, "missing the field list"),
                );
                return;
            }
            (None, Some(_)) => {
                self.errors.push(
                    Diagnostic::error(
                        "E0307",
                        format!("variant `{path}` has no named fields; write `.{path}(…)`"),
                    )
                    .with_primary(pat.span, "not a structured variant"),
                );
                return;
            }
            (None, None) => {}
        }
        let substs = self.enum_variant_payload_subst(scrut_ty, variant);
        if substs.len() != args.len() {
            self.errors.push(
                Diagnostic::error(
                    "E0307",
                    format!(
                        "variant `{path}` takes {} argument(s) but {} were supplied",
                        substs.len(),
                        args.len()
                    ),
                )
                .with_primary(pat.span, "wrong number of arguments"),
            );
        }
        let payload =
            crate::meta::payload_in_decl_order(&self.tables, variant, fields.as_deref(), args);
        for (arg, ty) in payload.into_iter().zip(substs.iter()) {
            // HIR lowering cannot substitute (immutable `TyCtx`), so
            // the substituted payload type is recorded for it here
            // (G07 core).
            self.tables.pattern_payload_tys.insert(arg.id, *ty);
            // Phase 46 rev 12: nested nominal/`Result`/or/optional/tuple
            // sub-patterns lower through the recursive HIR decision
            // tree. Phase 46 rev 15 admits nested literal patterns
            // (lowered as a constant-equality test in the decision
            // tree); nested struct patterns remain unsupported (E0401,
            // the frozen unsupported-pattern code): struct patterns
            // have no lowering.
            match &arg.kind {
                PatKind::Binding { .. }
                | PatKind::Wild
                | PatKind::Tuple(_)
                | PatKind::Enum { .. }
                | PatKind::Result { .. }
                | PatKind::None
                | PatKind::Or(_)
                | PatKind::Literal(_)
                | PatKind::Range { .. } => {}
                _ => {
                    self.errors.push(
                        Diagnostic::error(
                            "E0401",
                            "nested patterns in enum variants are not \
                             supported in this increment",
                        )
                        .with_primary(arg.span, "bind a variable or a tuple of variables here"),
                    );
                    continue;
                }
            }
            self.check_pattern(arg, *ty, positive, source, false);
        }
        for arg in args.iter().skip(substs.len()) {
            let any = self.cx.error();
            self.check_pattern(arg, any, positive, source, false);
        }
    }

    /// An or-pattern and its binding-consistency rule (Phase 46).
    ///
    /// One arm of `check_pattern`, moved verbatim (CR-ty-14).
    pub(crate) fn check_or_pattern(
        &mut self,
        pat: &Pat,
        scrut_ty: TyId,
        positive: bool,
        source: Option<&Expr>,
    ) {
        let PatKind::Or(alts) = &pat.kind else {
            unreachable!("check_or_pattern is called for its own pattern kind");
        };
        // Every alternative matches against the same scrutinee; the
        // union coverage is computed by `check_match_exhaustive`.
        // Binding-consistency rule (phase-46 rev 6): all alternatives
        // must bind the same names with equal payload types, so the arm
        // body has one well-typed binding regardless of which
        // alternative selects.
        // SPEC-GAP: the binding-consistency rule was unspecified; rev 6
        // freezes it as E4611. See the G07 or-pattern delivery report.
        let mut expected: Option<Vec<(Symbol, DefId, TyId)>> = None;
        let mut reported = false;
        for alt in alts {
            self.check_pattern(alt, scrut_ty, positive, source, false);
            if reported {
                continue;
            }
            let binds = self.collect_pattern_bindings(alt);
            match &expected {
                None => expected = Some(binds),
                Some(exp) => {
                    if !self.bindings_compatible(exp, &binds) {
                        self.errors.push(
                            Diagnostic::error(
                                "E4611",
                                "or-pattern alternatives must bind the same \
                                 variables with the same types",
                            )
                            .with_primary(
                                pat.span,
                                "the alternatives do not bind the same variables or types",
                            ),
                        );
                        reported = true;
                    }
                }
            }
        }
    }
}
