//! The larger type forms, extracted from `lower_type_kind` (CR-ty-14).
//!
//! Each method is one arm of `lower_type_kind`, moved verbatim; it re-destructures its type.

use super::*;

impl<'a> Checker<'a> {
    /// A path type: the built-in spellings, then the nominal types (Phases 22, 24, 50 and 54).
    ///
    /// One arm of `lower_type_kind`, moved verbatim (CR-ty-14).
    pub(crate) fn lower_path_type(&mut self, ty: &TypeRef) -> TyId {
        let TypeRefKind::Path { segments } = &ty.kind else {
            unreachable!("lower_path_type is called for its own type kind");
        };
        // Phase 55 §2.1 item 4: `f.Type` names the current field's type. The
        // resolver recorded the handle, because the first segment is not a type.
        if let Some(&handle) = self.res.field_type_refs.get(&ty.id) {
            if let Some(context) = self.field_context(handle) {
                let field = context.field;
                if segments.len() == 2 {
                    return field.ty;
                }
                // The field's type has no member *types*, so `f.Type.X` cannot be
                // a type; the members of a type (`f.Type.Size`) are expressions.
                self.errors.push(
                    Diagnostic::error("E0202", "`f.Type` names a type; it has no member types")
                        .with_primary(ty.span, "not a type"),
                );
                return self.cx.error();
            }
        }
        // Phase 55 §2.3 item 5: `c.Type` names the current member's type, and only
        // a type member has one (E5505 otherwise).
        if let Some(&handle) = self.res.item_type_refs.get(&ty.id) {
            if let Some(context) = self.item_context(handle) {
                if context.member.kind == ItemMemberKind::Type {
                    if segments.len() == 2 {
                        return self.ty_of_def(context.member.def);
                    }
                    self.errors.push(
                        Diagnostic::error("E0202", "`c.Type` names a type; it has no member types")
                            .with_primary(ty.span, "not a type"),
                    );
                    return self.cx.error();
                }
                self.errors.push(
                    Diagnostic::error(
                        "E5505",
                        format!(
                            "`{}` is not a type, so `c.Type` has no type",
                            context.member.name
                        ),
                    )
                    .with_primary(ty.span, "not a type member"),
                );
                return self.cx.error();
            }
        }
        let Some(segment) = segments.first() else {
            return self.cx.error();
        };
        let name = segment.name.to_string();
        if name == "Result" && segment.args.len() == 2 {
            let ok = self.lower_type(&segment.args[0]);
            let err = self.lower_type(&segment.args[1]);
            return self.cx.mk(TyKind::Result(ok, err));
        }
        if (name == "Range" || name == "RangeInclusive") && segment.args.len() == 1 {
            let inner = self.lower_type(&segment.args[0]);
            return self.cx.mk(TyKind::Range(inner, name == "RangeInclusive"));
        }
        // Phase 50 §3.3: the rest of the range family, seeded as
        // compiler-known types exactly like `Range`/`RangeInclusive` (the
        // `core.range` module is a placeholder — see the recorded divergence in
        // `resolve::prelude`). The forms differ: the open-start one carries a
        // start, the two `..end` forms carry an end (inclusive or not).
        if name == "RangeFrom" && segment.args.len() == 1 {
            let inner = self.lower_type(&segment.args[0]);
            return self.cx.mk(TyKind::RangeFrom(inner));
        }
        if (name == "RangeTo" || name == "RangeToInclusive") && segment.args.len() == 1 {
            let inner = self.lower_type(&segment.args[0]);
            return self
                .cx
                .mk(TyKind::RangeTo(inner, name == "RangeToInclusive"));
        }
        // The full range is fieldless (§3.3: `struct RangeFull {}`), so it takes
        // no arguments and names the zero-sized form.
        if name == "RangeFull" {
            return self.cx.mk(TyKind::RangeFull);
        }
        // Phase 50 §3.5: `Slice<T>` names the compiler slice view type
        // (`[T]`); `Hasher::write_bytes(bytes: Slice<u8>)` needs the
        // generic spelling.
        if name == "Slice" && segment.args.len() == 1 {
            let inner = self.lower_type(&segment.args[0]);
            return self.cx.mk(TyKind::Slice(inner));
        }
        if (name == "Ptr" || name == "NonNull" || name == "Pinned") && segment.args.len() == 1 {
            let inner = self.lower_type(&segment.args[0]);
            return match name.as_str() {
                "Ptr" => self.cx.mk(TyKind::Ptr(inner)),
                "NonNull" => self.cx.mk(TyKind::NonNull(inner)),
                _ => self.cx.mk(TyKind::Pinned(inner)),
            };
        }
        if name == "RawColumn" && segment.args.len() == 1 {
            let inner = self.lower_type(&segment.args[0]);
            return self.cx.mk(TyKind::RawColumn(inner));
        }
        // Phase 54 §2.11: `AlignedPtr<T, N>` — a raw pointer carrying an
        // alignment invariant. `N` is a legal alignment or **E5405**.
        if name == "AlignedPtr" && segment.args.len() == 2 {
            let inner = self.lower_type(&segment.args[0]);
            let align = self.lower_alignment(&segment.args[1]);
            return self.cx.mk(TyKind::AlignedPtr(inner, align));
        }
        if name == "TypeSet" {
            let elems: Vec<TyId> = segment.args.iter().map(|a| self.lower_type(a)).collect();
            return self.canonical_type_set(elems);
        }
        if let Some(ty) = self.lower_vector_type(&name, segment, ty.span) {
            return ty;
        }
        // Phase 54 rev 14 (A54-02): `Array<T, N>` is the alias of `[T; N]` when `Array` is the
        // library `alloc.array.Array`; the one-argument `Array<T>` stays that struct. The
        // length is a literal or a named `const` (a const parameter included).
        if name == "Array"
            && segment.args.len() == 2
            && self.res.fixed_array_alias.is_some()
            && self.res.def_of(ty.id) == self.res.fixed_array_alias
        {
            let length = &segment.args[1];
            let len = match &length.kind {
                TypeRefKind::Const(expr) => Some(expr.clone()),
                TypeRefKind::Path { segments }
                    if segments.len() == 1 && segments[0].args.is_empty() =>
                {
                    Some(ConstExpr {
                        id: length.id,
                        span: length.span,
                        value: 0,
                        name: Some(segments[0].name.clone()),
                        meta: None,
                    })
                }
                _ => None,
            };
            if let Some(len) = len {
                let array = TypeRef {
                    id: ty.id,
                    span: ty.span,
                    kind: TypeRefKind::Array {
                        elem: Box::new(segment.args[0].clone()),
                        len,
                    },
                };
                return self.lower_type_kind(&array);
            }
        }
        if let Some(def) = self.res.def_of(ty.id) {
            return self.lower_nominal_type(ty, segment, def);
        }
        self.cx.error()
    }

    /// A tuple type, with its pack expansion (Phase 35).
    ///
    /// One arm of `lower_type_kind`, moved verbatim (CR-ty-14).
    pub(crate) fn lower_tuple_type(&mut self, ty: &TypeRef) -> TyId {
        let TypeRefKind::Tuple(elems) = &ty.kind else {
            unreachable!("lower_tuple_type is called for its own type kind");
        };
        // Phase 03 rev 35: `void` is the one unit type and `()` is its value, so the
        // empty tuple has no type spelling.
        if elems.is_empty() {
            self.errors.push(
                Diagnostic::error("E0301", "`()` is a value, not a type")
                    .with_primary(ty.span, "not a type")
                    .with_note(Diagnostic::note(
                        "the unit type is spelled `void`; `()` is its value",
                    )),
            );
            return self.cx.error();
        }
        if !elems
            .iter()
            .any(|e| matches!(e.kind, TypeRefKind::PackExpansion(_)))
        {
            let lowered: Vec<TyId> = elems.iter().map(|t| self.lower_type(t)).collect();
            return self.cx.mk(TyKind::Tuple(lowered));
        }
        let mut fixed = Vec::new();
        let mut pack = None;
        let mut ok = true;
        for elem in elems {
            if let TypeRefKind::PackExpansion(inner) = &elem.kind {
                match self.pack_expansion_ty(inner, elem.span) {
                    Some(ty) => {
                        if pack.is_some() {
                            self.errors.push(
                                Diagnostic::error(
                                    "E3502",
                                    "only one pack expansion is allowed in a tuple type",
                                )
                                .with_primary(elem.span, "duplicate expansion"),
                            );
                            ok = false;
                        }
                        pack = Some(ty);
                    }
                    None => ok = false,
                }
            } else {
                if pack.is_some() {
                    self.errors.push(
                        Diagnostic::error(
                            "E3502",
                            "a pack expansion must be the last tuple element",
                        )
                        .with_primary(elem.span, "after the expansion"),
                    );
                }
                fixed.push(self.lower_type(elem));
            }
        }
        if !ok {
            return self.cx.error();
        }
        self.cx.mk(TyKind::PackTuple { fixed, pack })
    }

    /// A fixed array type `[T; N]` (Phases 30 and 54).
    ///
    /// One arm of `lower_type_kind`, moved verbatim (CR-ty-14).
    pub(crate) fn lower_array_type(&mut self, ty: &TypeRef) -> TyId {
        let TypeRefKind::Array { elem, len } = &ty.kind else {
            unreachable!("lower_array_type is called for its own type kind");
        };
        let inner = self.lower_type(elem);
        self.reject_opaque_by_value(inner, elem.span);
        let n = self.lower_array_length(len);
        // Phase 30 rev 5 (D2) / A54-01: the total size must fit `u32`; an
        // overflow is **E0314**, never a silent saturation (which would
        // make a huge array a zero-size one).
        if let Some(count) = crate::const_generic::as_usize(&n) {
            let (elem_size, _) = self.size_align(inner);
            let overflows = count > 0
                && u32::try_from(count as u64)
                    .ok()
                    .and_then(|c| elem_size.checked_mul(c))
                    .is_none();
            if overflows {
                self.errors.push(
                    Diagnostic::error("E0314", "the array size overflows the 32-bit layout limit")
                        .with_primary(len.span, "size overflow"),
                );
            }
        }
        self.cx.mk(TyKind::Array(inner, n))
    }

    /// A function-pointer type (Phase 49).
    ///
    /// One arm of `lower_type_kind`, moved verbatim (CR-ty-14).
    pub(crate) fn lower_fn_pointer_type(&mut self, ty: &TypeRef) -> TyId {
        let TypeRefKind::Func { abi, params, ret } = &ty.kind else {
            unreachable!("lower_fn_pointer_type is called for its own type kind");
        };
        // Phase 49 P49.2.1.2 (rev 12): an `extern(ABI)` name written in a
        // function-pointer type is subject to the same supported-target check
        // as an extern declaration, in every position (A49-03). Rev 13: the
        // declaration owns its direct parameter, return and global types, and
        // reports them once (its own E4909); each written type reports once.
        let owned = self.extern_sig_spans.contains(&ty.span);
        if abi.is_some()
            && !owned
            && crate::abi::TargetProfile::of_triple(self.target_triple.as_deref()).is_none()
            && self.abi_reported.insert(ty.span)
        {
            self.errors.push(crate::abi::unsupported_target(
                self.target_triple.as_deref(),
                ty.span,
            ));
        }
        let outermost = self.fnptr_depth == 0;
        let ret_span = ret.span;
        self.fnptr_depth += 1;
        let lowered: Vec<TyId> = params.iter().map(|t| self.lower_type(t)).collect();
        let ret = self.lower_type(ret);
        self.fnptr_depth -= 1;
        // Phase 49 §2.6: the calling convention participates in
        // function-pointer type identity; `None` is the internal
        // closure type.
        let abi = match abi {
            None => FunctionAbi::Internal,
            Some(ExternAbi::C) => FunctionAbi::C,
            Some(ExternAbi::Public) => FunctionAbi::Public,
            Some(ExternAbi::Native) => FunctionAbi::Native,
        };
        let param_access: Vec<Access> = params
            .iter()
            .map(|t| match &t.kind {
                TypeRefKind::Access { access, .. } => *access,
                _ => Access::Read,
            })
            .collect();
        let fnptr = self.cx.mk(TyKind::Func(FnSig {
            abi,
            params: lowered,
            param_access,
            ret,
            generics: Vec::new(),
        }));
        // P49.3.4.9: an `extern(C)` function-pointer type in an ordinary
        // position is checked in both directions after lowering, once per
        // written type. An `extern(native)` one is checked against the
        // narrow native set (rev 15, A49-13).
        if outermost
            && !owned
            && matches!(
                abi,
                FunctionAbi::C | FunctionAbi::Native | FunctionAbi::Public
            )
            && self.fnptr_seen.insert(ty.span)
        {
            self.fnptr_sites.push(FnPtrSite {
                ty: fnptr,
                param_spans: params.iter().map(|t| t.span).collect(),
                ret_span,
            });
        }
        fnptr
    }

    /// A path type that resolved to a definition: an interface value type, or a (possibly
    /// generic) struct, enum or class instantiation.
    ///
    /// The tail of `lower_path_type`, moved verbatim (CR-ty-14).
    pub(crate) fn lower_nominal_type(
        &mut self,
        ty: &TypeRef,
        segment: &TypeSegment,
        def: DefId,
    ) -> TyId {
        if Some(def) == self.tables.task_def && segment.args.len() == 1 {
            if let TypeRefKind::Access { access, ty: value } = &segment.args[0].kind {
                let value = self.lower_type(value);
                let output = match access {
                    Access::Read | Access::Write => {
                        self.cx.mk(TyKind::QualifiedOutput(value, *access))
                    }
                    Access::Move => value,
                };
                return self.cx.mk(TyKind::Struct(def, vec![output].into()));
            }
        }
        // Using an interface as a value type requires object safety.
        if self.defs.get(def).kind == DefKind::Interface {
            if !self.interface_object_safe(def) && self.unsafe_interfaces.insert(def) {
                self.errors.push(
                    Diagnostic::error(
                        "E2506",
                        format!(
                            "`{}` cannot be used as a value: it is not object-safe",
                            self.defs.get(def).name
                        ),
                    )
                    .with_primary(ty.span, "not object-safe"),
                );
            }
            // Phase 50 I4 (P50-I4-R2): a *parameterized* interface
            // used as a value type carries its arguments, so the
            // itable and the signatures read through them. A bare
            // spelling keeps the interface's own parameters.
            if !segment.args.is_empty() {
                let generics = self
                    .tables
                    .interface_generics
                    .get(&def)
                    .cloned()
                    .unwrap_or_default();
                if !self.check_type_arity(def, &generics, &segment.args, ty.span) {
                    return self.cx.error();
                }
                let args = self.lower_type_args(&generics, &segment.args);
                return self.cx.mk(TyKind::Interface(def, args));
            }
            return self.ty_of_def(def);
        }
        // Generic struct/enum instantiation `Pair<i32, string>`. A generic
        // whose parameters are all type packs also takes the empty spelling
        // (`Query()`, `Query<>()`): its zero-element pack is the empty tuple,
        // so the instance is registered rather than the bare declaration.
        // SPEC-GAP: phase-35 §5.2 binds a pack to a `Vec` and does not state
        // the empty spelling; see the CHANGELOG entry for this slice.
        let packs_only = self
            .tables
            .struct_generics
            .get(&def)
            .or_else(|| self.tables.enum_generics.get(&def))
            .is_some_and(|generics| {
                !generics.is_empty() && generics.iter().all(|g| self.res.pack_params.contains(g))
            });
        if !segment.args.is_empty() || packs_only {
            let generics = self
                .tables
                .struct_generics
                .get(&def)
                .or_else(|| self.tables.enum_generics.get(&def))
                .cloned()
                .unwrap_or_default();
            if !self.check_type_arity(def, &generics, &segment.args, ty.span) {
                return self.cx.error();
            }
            let args = self.lower_type_args(&generics, &segment.args);
            // Only the plain case (one type argument per parameter) is checked:
            // a const or pack parameter has no interface bound to meet.
            if args.types().len() == generics.len() && segment.args.len() == generics.len() {
                let params: Vec<(DefId, TyId, Span)> = generics
                    .iter()
                    .zip(args.types())
                    .zip(&segment.args)
                    .map(|((g, t), a)| (*g, *t, a.span))
                    .collect();
                self.pending_type_bounds.push((def, params));
            }
            match self.defs.get(def).kind {
                DefKind::Struct => {
                    let ty = self.cx.mk(TyKind::Struct(def, args));
                    self.record_struct_instance(def, ty);
                    return ty;
                }
                DefKind::Enum => {
                    let ty = self.cx.mk(TyKind::Enum(def, args));
                    self.record_struct_instance(def, ty);
                    return ty;
                }
                DefKind::Class => {
                    let ty = self.cx.mk(TyKind::Class(def, args));
                    self.record_struct_instance(def, ty);
                    return ty;
                }
                _ => {}
            }
        }
        self.ty_of_def(def)
    }

    /// Phase 54 Ã‚Â§2.2/Ã‚Â§2.3: lower one const argument into a canonical term. The
    /// producers stay the bounded Phase 42 model Ã¢â‚¬â€ a `const` expression argument
    /// evaluates through [`Self::const_expr_value`] (no second evaluator) Ã¢â‚¬â€ while
    /// a reference to a declared const parameter is a symbolic term. A value
    /// that is not compile-time known is **E5407**.
    pub(crate) fn lower_const_arg(&mut self, arg: &TypeRef) -> crate::const_generic::ConstTerm {
        use crate::const_generic::{ConstTerm, ConstValue};
        if let TypeRefKind::Const(expr) = &arg.kind {
            // Phase 54 Ã‚Â§2.3 item 1: a `Type.Size` / `Type.Align` producer.
            if let Some(term) = self.lower_const_meta(expr) {
                return term;
            }
            return match self.const_expr_value(expr) {
                Some(n) if n >= 0 => ConstTerm::Value(ConstValue::Usize(n as u64)),
                Some(n) => {
                    // Phase 54 Ã‚Â§2.2 item 2: the v1 const domain is `usize`; a
                    // signed (negative) argument is **E5402**.
                    self.errors.push(
                        Diagnostic::error(
                            "E5402",
                            format!(
                                "a const argument must be a non-negative `usize`, but this one is {n}"
                            ),
                        )
                        .with_primary(arg.span, "not a `usize`"),
                    );
                    ConstTerm::Value(ConstValue::Usize(0))
                }
                None => {
                    self.errors.push(
                        Diagnostic::error("E5407", "a const argument must be a compile-time value")
                            .with_primary(arg.span, "not compile-time known"),
                    );
                    ConstTerm::Value(ConstValue::Usize(0))
                }
            };
        }
        if let Some(def) = self.res.def_of(arg.id) {
            if self.res.const_params.contains(&def) {
                return ConstTerm::Param(def.0);
            }
            // Phase 54 Ã‚Â§2.2 item 2: the v1 const domain is `usize` only. A
            // named `const` keeps its declared scalar type, so a non-`usize`
            // declaration (`const K: i32 = 4`) is **E5402** at the const-argument
            // boundary even when the value fits. The checker already recorded
            // the declaration's type in `const_tys`.
            if let Some(declared) = self.tables.const_tys.get(&def).copied() {
                if self.cx.resolve(declared) != self.cx.usize_id() {
                    self.errors.push(
                        Diagnostic::error(
                            "E5402",
                            format!(
                                "a const argument must be declared `usize`, but `{}` is `{}`",
                                self.defs.get(def).name,
                                self.cx.display(self.cx.resolve(declared))
                            ),
                        )
                        .with_primary(arg.span, "not a `usize` const"),
                    );
                    return ConstTerm::Value(ConstValue::Usize(0));
                }
            }
            // Phase 54 Ã‚Â§2.3 item 1: a named `const` declaration is a legal const
            // producer; evaluate it through the existing producer (no new one).
            if let TypeRefKind::Path { segments } = &arg.kind {
                if let Some(segment) = segments.last() {
                    let expr = ConstExpr {
                        id: arg.id,
                        span: arg.span,
                        value: 0,
                        name: Some(segment.name.clone()),
                        meta: None,
                    };
                    return match self.const_expr_value(&expr) {
                        Some(n) if n >= 0 => ConstTerm::Value(ConstValue::Usize(n as u64)),
                        Some(n) => {
                            self.errors.push(
                                Diagnostic::error(
                                    "E5402",
                                    format!(
                                        "a const argument must be a non-negative `usize`, but this one is {n}"
                                    ),
                                )
                                .with_primary(arg.span, "not a `usize`"),
                            );
                            ConstTerm::Value(ConstValue::Usize(0))
                        }
                        None => {
                            self.errors.push(
                                Diagnostic::error(
                                    "E5407",
                                    "a const argument must be a compile-time value",
                                )
                                .with_primary(arg.span, "not compile-time known"),
                            );
                            ConstTerm::Value(ConstValue::Usize(0))
                        }
                    };
                }
            }
        }
        // Phase 54 Ã‚Â§2.3 item 2: a name that is neither a declared const parameter
        // nor a compile-time known value is **E5407** Ã¢â‚¬â€ never a fabricated
        // constant. (A named `const` producer and the typed **E5402** boundary land
        // with the surface that reaches them.)
        self.errors.push(
            Diagnostic::error("E5407", "a const argument must be a compile-time value")
                .with_primary(arg.span, "not compile-time known"),
        );
        ConstTerm::Value(ConstValue::Usize(0))
    }
}
