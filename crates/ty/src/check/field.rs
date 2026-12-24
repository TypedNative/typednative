//! Field projection checking (CR-ty-14, H1). Extracted verbatim from
//! `check/mod.rs`.

use super::*;

impl<'a> Checker<'a> {
    pub(crate) fn check_field(
        &mut self,
        base: &Expr,
        name: &Symbol,
        span: Span,
        name_span: Span,
        node: NodeId,
    ) -> TyId {
        self.note_self_projection(base, name);
        // Phase 33 §13: `target.os` and the other target facts are compiler-known values.
        if self.is_target_base(base) {
            return self.check_target_fact(name, span, node);
        }
        // Phase 55 §2.1 item 4: `f.name`, `f.index` and `f.Type` on a field
        // handle. This runs before the base is checked: the handle has no type.
        if let Some(handle) = self.field_handle_of(base) {
            return self.check_field_handle_member(handle, name, span, node);
        }
        // Phase 55 §2.3 item 5: `c.name`, `c.IsFunction`, `c.IsType` and `c.Type`
        // on an item handle. This runs before the base is checked: the handle has
        // no type.
        if let Some(handle) = self.item_handle_of(base) {
            return self.check_item_handle_member(handle, name, span, node);
        }
        // Phase 55 §2.3 item 3: `name.count` of an item set is a `usize`
        // compile-time constant (folded by HIR and by the const evaluator).
        if let ExprKind::Path(_) = &base.kind {
            if let Some(def) = self.res.def_of(base.id) {
                if self.defs.get(def).kind == DefKind::BuildInput {
                    let set = self.defs.get(def).name.clone();
                    if name.as_ref() == "count" {
                        let ty = self.cx.usize_id();
                        self.types.insert(node, ty);
                        return ty;
                    }
                    self.errors.push(
                        Diagnostic::error(
                            "E5506",
                            format!(
                                "`{name}` is not a member of the item set `{set}`; use \
                                 `{set}.count`"
                            ),
                        )
                        .with_primary(span, "unknown item-set member"),
                    );
                    return self.cx.error();
                }
            }
        }
        // Type-as-receiver property: `T.Size`, `T.Align`, `T.Movable`, Ã¢â‚¬Â¦.
        if let Some(of) = self.type_receiver_ty(base) {
            self.types.insert(base.id, of);
            // User-defined enum fieldless construction `Color.Red` (G07 core,
            // Phase 46 rev 2): a bare variant with no payload is the value.
            // A payload-carrying variant without a call is an arity error.
            if let TyKind::Enum(def, _) = self.cx.kind(self.cx.resolve(of)).clone() {
                if let Some(variant) = find_enum_variant(self.defs, &self.tables, def, name) {
                    self.field_accesses.push(resolve::UseSite {
                        def: variant,
                        node,
                        span: name_span,
                        exact: true,
                        kind: resolve::UseKind::Variant,
                        via_alias: false,
                    });
                    let payloads = self
                        .tables
                        .variant_tys
                        .get(&variant)
                        .cloned()
                        .unwrap_or_default();
                    if payloads.is_empty() {
                        // Fresh inference variables for the enum's own
                        // generic parameters, so `let e: Box<i32> =
                        // Box.Empty;` unifies (G07 core).
                        let (_, result_substs) = self.enum_receiver_substs(def, of);
                        if result_substs.is_empty() {
                            return of;
                        }
                        let resolved: Vec<TyId> =
                            result_substs.iter().map(|t| self.cx.resolve(*t)).collect();
                        let ty = self.cx.mk(TyKind::Enum(
                            def,
                            GenericArgs {
                                types: resolved,
                                consts: self.enum_constants(of),
                            },
                        ));
                        self.record_struct_instance(def, ty);
                        return ty;
                    }
                    self.errors.push(
                        Diagnostic::error(
                            "E0307",
                            format!(
                                "variant `{name}` takes {} argument(s); write `{name}(Ã¢â‚¬Â¦)`",
                                payloads.len(),
                            ),
                        )
                        .with_primary(span, "missing variant arguments"),
                    );
                    return self.cx.error();
                }
            }
            let name = name.to_string();
            // Phase 49 Ã‚Â§3.7 (rev 11, E4908): `T.Size` / `T.Align` need a complete layout.
            if matches!(name.as_str(), "Size" | "Align")
                && self.reject_incomplete_layout(of, span, &name)
            {
                return self.cx.error();
            }
            if let Some(field) = property_field_of(&name) {
                return match meta_field_result(field) {
                    MetaResult::Str => self.cx.str_id(),
                    MetaResult::Bool => self.cx.bool(),
                    MetaResult::Int => self.cx.i64_id(),
                };
            }
            self.errors.push(
                Diagnostic::error(
                    "E3513",
                    format!("`{name}` is not a structural member of a type"),
                )
                .with_primary(span, "unknown type member"),
            );
            return self.cx.error();
        }
        let base_ty = self.check_expr(base);
        let resolved = self.cx.resolve(base_ty);
        // An access-qualified pack element (`read Position` in `(i32, read Position)`) is
        // a view of its inner type, so its fields are the inner type's fields.
        let resolved = match self.cx.kind(resolved).clone() {
            TyKind::PackElement(inner, _) => self.cx.resolve(inner),
            _ => resolved,
        };
        // Even a read of a partition can race with mutation under its lock.
        if let TyKind::Struct(def, _) = self.cx.kind(resolved) {
            if self.defs.is_concurrent_map(*def)
                && self.trusted_depth == 0
                && self.defs.get(*def).span.src != span.src
            {
                self.errors.push(
                    Diagnostic::error(
                        "E4009",
                        "ConcurrentMap storage requires synchronized access",
                    )
                    .with_primary(name_span, "use the map operations"),
                );
                return self.cx.error();
            }
        }
        // Vector component access / swizzle (`v.x`, `v.xyz`).
        if let TyKind::Vector(elem, lanes) = self.cx.kind(resolved).clone() {
            if let Some(sel) = vec_swizzle_lanes(name.as_ref(), lanes) {
                let ty = if sel.len() == 1 {
                    elem
                } else {
                    self.cx.mk(TyKind::Vector(elem, sel.len() as i64))
                };
                self.types.insert(node, ty);
                return ty;
            }
            // A `vec`/`mat` has no fields, only components/swizzles, and Phase 30
            // Ã‚Â§7 owns that surface: a bad component/swizzle is the specific
            // **E3004** ("invalid swizzle lane"), which wins over the generic
            // field-lookup E0206 (Phase 02 Ã‚Â§7) Ã¢â‚¬â€ the same "specific code wins"
            // rule as E1301/E0309.
            let mut diagnostic =
                Diagnostic::error("E3004", format!("invalid component or swizzle `{name}`"))
                    .with_primary(span, "invalid component or swizzle");
            if matches!(
                name.as_ref(),
                "length" | "length_squared" | "normalize" | "normalize_or_zero"
            ) {
                diagnostic = diagnostic.with_note(Diagnostic::note(format!(
                    "use the free function `{name}(v)` for a vector `v`"
                )));
            }
            self.errors.push(diagnostic);
            return self.cx.error();
        }
        // Phase 50 Ã‚Â§3.3: a range value's **endpoint members**. The seeded forms
        // are the sugar's own types, so `start`/`end` are available exactly where
        // the form's spec struct declares them (`RangeTo` has only an end,
        // `RangeFrom` only a start, `RangeFull` neither), and the lowered
        // value is the `{ start, end }` aggregate, so a read is a
        // tuple-field extraction of field 0 or 1.
        if let Some((has_start, has_end, elem)) = match self.cx.kind(resolved).clone() {
            TyKind::Range(elem, _) => Some((true, true, elem)),
            TyKind::RangeFrom(elem) => Some((true, false, elem)),
            TyKind::RangeTo(elem, _) => Some((false, true, elem)),
            TyKind::RangeFull => Some((false, false, self.cx.unknown())),
            _ => None,
        } {
            let index = match name.as_ref() {
                "start" if has_start => Some(0u32),
                "end" if has_end => Some(1u32),
                _ => None,
            };
            let Some(index) = index else {
                self.errors.push(
                    Diagnostic::error(
                        "E0302",
                        format!("`{name}` is not an endpoint of this range form"),
                    )
                    .with_primary(span, "no such endpoint")
                    .with_note(Diagnostic::note(
                        "the forms carry the endpoints their spec struct declares: \
                         `Range`/`RangeInclusive` both, `RangeFrom` a start,
                         `RangeTo`/`RangeToInclusive` an end, `RangeFull` neither
                         (Phase 50 Ã‚Â§3.3)",
                    )),
                );
                return self.cx.error();
            };
            self.range_fields.insert(node, (index, elem));
            self.types.insert(node, elem);
            return elem;
        }
        // Tuple element access `t.0`.
        if let TyKind::Tuple(elems) = self.cx.kind(resolved).clone() {
            if let Ok(index) = name.parse::<usize>() {
                if let Some(ty) = elems.get(index).copied() {
                    self.types.insert(node, ty);
                    return ty;
                }
            }
            self.errors.push(
                Diagnostic::error("E0206", format!("no element `{name}` in this tuple"))
                    .with_primary(span, "unknown tuple element"),
            );
            return self.cx.error();
        }
        if let TyKind::Struct(def, substs) | TyKind::Class(def, substs) =
            self.cx.kind(resolved).clone()
        {
            // Phase 22 C5a: an inherited field is typed through the arguments of
            // the base that declares it.
            let (def, substs) = match self.field_view(resolved, name) {
                Some(view) => match self.cx.kind(view).clone() {
                    TyKind::Class(d, args) => (d, args),
                    _ => (def, substs),
                },
                None => (def, substs),
            };
            let field_ty = self.find_field_ty(def, name);
            if let Some((field_def, fty)) = field_ty {
                self.field_accesses.push(resolve::UseSite {
                    def: field_def,
                    node,
                    span: name_span,
                    exact: true,
                    kind: resolve::UseKind::Field,
                    via_alias: false,
                });
                let generics = self
                    .tables
                    .struct_generics
                    .get(&def)
                    .cloned()
                    .unwrap_or_default();
                let map: HashMap<DefId, TyId> = generics
                    .iter()
                    .cloned()
                    .zip(substs.types().iter().cloned())
                    .collect();
                // Phase 54 symbolic-const layer 4b: a field type that names a
                // const parameter (`data: [i32; N]`) substitutes to its concrete
                // instantiation even when there are no type arguments (a
                // const-only instantiation like `Buf<3>`).
                let const_map: HashMap<u32, crate::const_generic::ConstTerm> = generics
                    .iter()
                    .filter(|g| self.tables.const_param_defs.contains(*g))
                    .cloned()
                    .zip(substs.consts.iter().cloned())
                    .map(|(def, term)| (def.0, term))
                    .collect();
                let ty = self.substitute_const(fty, &map, &const_map);
                self.types.insert(node, ty);
                return ty;
            }
            self.errors.push(
                Diagnostic::error("E0206", format!("no field `{name}` on this type"))
                    .with_primary(span, "unknown field"),
            );
            return self.cx.error();
        }
        self.errors.push(
            Diagnostic::error("E0302", "field access on a non-struct type")
                .with_primary(base.span, "not a struct"),
        );
        self.cx.error()
    }
}
