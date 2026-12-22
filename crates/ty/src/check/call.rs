//! The special forms of a call, extracted from `check_call` (CR-ty-14).
//!
//! Each method is one early-exit branch of `check_call`, moved verbatim: it returns `Some(ty)` when
//! its form applies and `None` to let `check_call` try the next one. The order of the branches in
//! `check_call` is part of the call-resolution contract (Phase 24 §5.3, Phase 22, Phase 30).

use super::*;

impl<'a> Checker<'a> {
    /// Type-as-receiver: `T.member(args)` (no `::`).
    ///
    /// Extracted verbatim from `check_call` (CR-ty-14): `Some(ty)` when this form applies,
    /// `None` to let `check_call` continue with the next form.
    pub(crate) fn check_call_type_receiver(
        &mut self,
        args: &[Expr],
        span: Span,
        node: NodeId,
        base: &Expr,
        name: &Symbol,
        name_span: Span,
    ) -> Option<TyId> {
        if let Some(of) = self.type_receiver_ty(base) {
            self.types.insert(base.id, of);
            return Some(self.check_type_member(
                name.as_ref(),
                Some(name_span),
                of,
                args,
                span,
                node,
            ));
        }
        // Compile-time type-set operations (`TypeSet<…>`, Phase 41).
        if matches!(
            name.as_ref(),
            "len"
                | "contains"
                | "union"
                | "intersection"
                | "difference"
                | "is_subset_of"
                | "intersects"
        ) {
            let base_ty = self.check_expr(base);
            let resolved = self.cx.resolve(base_ty);
            if let TyKind::TypeSet(elems) = self.cx.kind(resolved).clone() {
                let i64ty = self.cx.i64_id();
                let bool_ty = self.cx.bool();
                match name.as_ref() {
                    "len" => {
                        if !args.is_empty() {
                            self.errors.push(
                                Diagnostic::error("E3506", "`len` takes no arguments")
                                    .with_primary(span, "wrong number of arguments"),
                            );
                            return Some(self.cx.error());
                        }
                        return Some(i64ty);
                    }
                    "contains" => {
                        if args.len() != 1 {
                            self.errors.push(
                                Diagnostic::error(
                                    "E3506",
                                    "`contains` takes 1 argument (a `TypeId`)",
                                )
                                .with_primary(span, "wrong number of arguments"),
                            );
                            return Some(self.cx.error());
                        }
                        let id = self.check_expr(&args[0]);
                        self.expect_coerce(id, i64ty, args[0].span);
                        return Some(bool_ty);
                    }
                    "is_subset_of" | "intersects" => {
                        if args.len() != 1 {
                            self.errors.push(
                                Diagnostic::error(
                                    "E3506",
                                    format!("`{name}` takes 1 argument (a `TypeSet`)"),
                                )
                                .with_primary(span, "wrong number of arguments"),
                            );
                            return Some(self.cx.error());
                        }
                        let other = self.check_expr(&args[0]);
                        if !matches!(self.cx.kind(self.cx.resolve(other)), TyKind::TypeSet(_)) {
                            self.errors.push(
                                Diagnostic::error(
                                    "E4104",
                                    format!("`{name}` requires a `TypeSet` argument"),
                                )
                                .with_primary(args[0].span, "not a type set"),
                            );
                            return Some(self.cx.error());
                        }
                        return Some(bool_ty);
                    }
                    _ => {
                        if args.len() != 1 {
                            self.errors.push(
                                Diagnostic::error(
                                    "E3506",
                                    format!("`{name}` takes 1 argument (a `TypeSet`)"),
                                )
                                .with_primary(span, "wrong number of arguments"),
                            );
                            return Some(self.cx.error());
                        }
                        let other = self.check_expr(&args[0]);
                        let other = match self.cx.kind(self.cx.resolve(other)).clone() {
                            TyKind::TypeSet(o) => o,
                            _ => {
                                self.errors.push(
                                    Diagnostic::error(
                                        "E4104",
                                        format!("`{name}` requires a `TypeSet` argument"),
                                    )
                                    .with_primary(args[0].span, "not a type set"),
                                );
                                return Some(self.cx.error());
                            }
                        };
                        let result = match name.as_ref() {
                            "union" => {
                                let mut out = elems.clone();
                                out.extend(other);
                                out
                            }
                            "intersection" => elems
                                .iter()
                                .copied()
                                .filter(|e| other.iter().any(|o| o == e))
                                .collect(),
                            _ => elems
                                .iter()
                                .copied()
                                .filter(|e| !other.iter().any(|o| o == e))
                                .collect(),
                        };
                        return Some(self.canonical_type_set(result));
                    }
                }
            }
        }
        // `RawColumn<T>` accessors (Phase 41). `get`/`set` are bounds-checked
        // (`tn_bounds_check`); the `*_unchecked` forms require `trusted`.
        if matches!(
            name.as_ref(),
            "len" | "capacity" | "get" | "set" | "get_unchecked" | "push"
        ) {
            let base_ty = self.check_expr(base);
            let resolved = self.cx.resolve(base_ty);
            if let TyKind::RawColumn(elem) = self.cx.kind(resolved).clone() {
                let i64ty = self.cx.i64_id();
                let unchecked = name.as_ref() == "get_unchecked";
                if unchecked && self.trusted_depth == 0 {
                    self.errors.push(
                        Diagnostic::error(
                            "E4002",
                            format!("`{name}` requires a `trusted` boundary"),
                        )
                        .with_primary(span, "unchecked operation requires `trusted`"),
                    );
                    return Some(self.cx.error());
                }
                return Some(match name.as_ref() {
                    "len" | "capacity" => {
                        if !args.is_empty() {
                            self.errors.push(
                                Diagnostic::error("E3506", format!("`{name}` takes no arguments"))
                                    .with_primary(span, "wrong number of arguments"),
                            );
                            return Some(self.cx.error());
                        }
                        i64ty
                    }
                    "push" => {
                        if args.len() != 1 {
                            self.errors.push(
                                Diagnostic::error("E3506", "`push` takes 1 argument")
                                    .with_primary(span, "wrong number of arguments"),
                            );
                            return Some(self.cx.error());
                        }
                        let value = self.check_expr(&args[0]);
                        self.expect(value, elem, args[0].span);
                        // P41.3.9: `push` consumes its value, like a `move` parameter.
                        self.reject_fixed_address_move(&args[0], elem);
                        self.reject_consuming_element_move(&args[0], args[0].span);
                        resolved
                    }
                    "get" | "get_unchecked" => {
                        if args.len() != 1 {
                            self.errors.push(
                                Diagnostic::error("E3506", format!("`{name}` takes 1 argument"))
                                    .with_primary(span, "wrong number of arguments"),
                            );
                            return Some(self.cx.error());
                        }
                        let index = self.check_expr(&args[0]);
                        if matches!(constant_int(&args[0]), Some(n) if n < 0) {
                            self.errors.push(
                                Diagnostic::error("E4102", "column index is out of bounds")
                                    .with_primary(args[0].span, "negative index"),
                            );
                            return Some(self.cx.error());
                        }
                        self.expect_coerce(index, i64ty, args[0].span);
                        elem
                    }
                    _ => {
                        if args.len() != 2 {
                            self.errors.push(
                                Diagnostic::error("E3506", format!("`{name}` takes 2 arguments"))
                                    .with_primary(span, "wrong number of arguments"),
                            );
                            return Some(self.cx.error());
                        }
                        let index = self.check_expr(&args[0]);
                        if matches!(constant_int(&args[0]), Some(n) if n < 0) {
                            self.errors.push(
                                Diagnostic::error("E4102", "column index is out of bounds")
                                    .with_primary(args[0].span, "negative index"),
                            );
                            return Some(self.cx.error());
                        }
                        self.expect_coerce(index, i64ty, args[0].span);
                        let value = self.check_expr(&args[1]);
                        self.expect(value, elem, args[1].span);
                        // P41.3.9: `set` consumes its value, like a `move` parameter.
                        self.reject_fixed_address_move(&args[1], elem);
                        self.reject_consuming_element_move(&args[1], args[1].span);
                        self.cx.unit()
                    }
                });
            }
        }
        // Safe accessors on a `Pinned<T>` handle (`get`/`set`); pinning is not
        // immutability, so these are ordinary (non-trusted) operations.
        if matches!(name.as_ref(), "get" | "set") {
            let base_ty = self.check_expr(base);
            let resolved = self.cx.resolve(base_ty);
            if let TyKind::Pinned(elem) = self.cx.kind(resolved).clone() {
                return Some(match name.as_ref() {
                    "get" => elem,
                    _ => {
                        if args.len() != 1 {
                            self.errors.push(
                                Diagnostic::error("E3506", "`set` takes 1 argument")
                                    .with_primary(span, "wrong number of arguments"),
                            );
                            return Some(self.cx.error());
                        }
                        let v = self.check_expr(&args[0]);
                        self.expect(v, elem, args[0].span);
                        self.cx.unit()
                    }
                });
            }
        }
        // Phase 47 §19 (increment F.2): the compiler-owned critical section.
        // `Shared<T, Policy>.read`/`.write` run the closure under the lock, so the
        // body cannot be library code — a call under a live write access is the
        // access rule E1102 — and the compiler emits lock / call / unlock instead.
        if matches!(name.as_ref(), "read" | "write") {
            if let Some(shared) = self.res.shared_type {
                let base_ty = self.check_expr(base);
                let resolved = self.cx.resolve(base_ty);
                if let TyKind::Struct(def, substs) = self.cx.kind(resolved).clone() {
                    if def == shared {
                        let value_ty = substs
                            .types()
                            .first()
                            .copied()
                            .unwrap_or_else(|| self.cx.error());
                        // §19: the policy argument picks the runtime lock, so an
                        // unrecognized one is E4718 rather than a silent mutex.
                        if !self.is_recognized_policy(substs.types().get(1).copied()) {
                            self.errors.push(
                                Diagnostic::error(
                                    "E4718",
                                    "this `Shared<T, Policy>` policy is not recognized (v1: `Mutex` or `RwLock`)",
                                )
                                .with_primary(span, "choose a recognized locking policy"),
                            );
                            return Some(self.cx.error());
                        }
                        // The receiver must be a place the section can lock: a
                        // binding or a field path from one (`obj.stats`), which the
                        // lowering binds by reference. An indexed element, a
                        // storage binding and a temporary have no such binding in
                        // v1, and the section would lock a *copy* — the silent wrong
                        // answer rev 26 turned into this refusal.
                        if !self.is_place_receiver(base) {
                            self.errors.push(
                                Diagnostic::error(
                                    "E0302",
                                    "this `Shared<T, Policy>` receiver has no lockable place (v1: a binding or a field path)",
                                )
                                .with_primary(base.span, "bind the protected value to a local first"),
                            );
                            return Some(self.cx.error());
                        }
                        return Some(self.check_critical_section(
                            name.as_ref(),
                            value_ty,
                            args,
                            span,
                        ));
                    }
                }
            }
        }
        // Pointer methods on a `Ptr<T>`/`NonNull<T>` value.
        // Phase 47 §20 (increment F): the `Atomic<T>` operations are
        // compiler-known primitives rather than library calls, so a region can
        // recognize them — which is what makes the canonical
        // `counter.fetch_add(1)` inside a `parallel for` the legal
        // cross-iteration path E4701's remedy names.
        if matches!(
            name.as_ref(),
            "load" | "store" | "fetch_add" | "fetch_sub" | "compare_exchange"
        ) {
            if let Some(atomic) = self.res.atomic_type {
                let base_ty = self.check_expr(base);
                let resolved = self.cx.resolve(base_ty);
                if let TyKind::Struct(def, substs) = self.cx.kind(resolved).clone() {
                    if def == atomic {
                        let elem = substs
                            .types()
                            .first()
                            .copied()
                            .unwrap_or_else(|| self.cx.error());
                        // The same place rule as the critical section: a binding or
                        // a field path from one (`obj.hits`, `self.hits`) is bound by
                        // reference, so the operation acts on the storage; anything
                        // else would update a copy.
                        if !self.is_place_receiver(base) {
                            self.errors.push(
                                Diagnostic::error(
                                    "E0302",
                                    "this `Atomic<T>` receiver has no atomic place (v1: a binding or a field path)",
                                )
                                .with_primary(base.span, "bind the atomic value to a local first"),
                            );
                            return Some(self.cx.error());
                        }
                        return Some(self.check_atomic_op(name.as_ref(), elem, args, span));
                    }
                }
            }
        }
        if matches!(
            name.as_ref(),
            "address" | "is_null" | "raw_read" | "raw_write" | "raw_offset"
        ) {
            let base_ty = self.check_expr(base);
            let resolved = self.cx.resolve(base_ty);
            let elem = match self.cx.kind(resolved).clone() {
                TyKind::Ptr(e) | TyKind::NonNull(e) | TyKind::Pinned(e) => Some(e),
                TyKind::AlignedPtr(e, _) => Some(e),
                _ => None,
            };
            if let Some(elem) = elem {
                if name.as_ref() == "is_null" && matches!(self.cx.kind(resolved), TyKind::Pinned(_))
                {
                    self.errors.push(
                        Diagnostic::error("E0302", "`is_null` requires a raw pointer")
                            .with_primary(span, "not a `Ptr<T>` or `NonNull<T>`"),
                    );
                    return Some(self.cx.error());
                }
                if matches!(name.as_ref(), "address" | "is_null") && !args.is_empty() {
                    self.errors.push(
                        Diagnostic::error("E3506", format!("`{name}` takes no arguments"))
                            .with_primary(span, "unexpected argument"),
                    );
                    return Some(self.cx.error());
                }
                // A39-05: `Pinned<T>::address()` takes the address of the
                // pinned value; a zero-sized pinned value has no storage to
                // address (E3903). `Ptr`/`NonNull`/`AlignedPtr` carry an
                // address value instead, and `read`/`write` views do not
                // demand one, so those contexts stay allowed.
                if name.as_ref() == "address"
                    && matches!(self.cx.kind(resolved), TyKind::Pinned(_))
                    && size_align(&self.tables, &self.cx, elem).0 == 0
                {
                    self.errors.push(
                        Diagnostic::error("E3903", "cannot take the address of a zero-sized value")
                            .with_primary(span, "zero-sized pinned value"),
                    );
                    return Some(self.cx.error());
                }
                if !matches!(name.as_ref(), "address" | "is_null") && self.trusted_depth == 0 {
                    self.errors.push(
                        Diagnostic::error(
                            "E4001",
                            format!("`{}` requires a `trusted` boundary", name),
                        )
                        .with_primary(span, "raw operation outside `trusted`"),
                    );
                    return Some(self.cx.error());
                }
                return Some(match name.as_ref() {
                    "address" => self.cx.usize_id(),
                    "is_null" => self.cx.bool(),
                    "raw_read" => elem,
                    "raw_write" => {
                        if args.len() != 1 {
                            self.errors.push(
                                Diagnostic::error("E3506", "`raw_write` takes 1 argument")
                                    .with_primary(span, "wrong number of arguments"),
                            );
                            return Some(self.cx.error());
                        }
                        let v = self.check_expr(&args[0]);
                        self.expect(v, elem, args[0].span);
                        self.cx.unit()
                    }
                    _ => {
                        if args.len() != 1 {
                            self.errors.push(
                                Diagnostic::error("E3506", "`raw_offset` takes 1 argument")
                                    .with_primary(span, "wrong number of arguments"),
                            );
                            return Some(self.cx.error());
                        }
                        let i = self.check_expr(&args[0]);
                        let i64ty = self.cx.i64_id();
                        self.expect_coerce(i, i64ty, args[0].span);
                        base_ty
                    }
                });
            }
        }
        // Value receiver: `x.get_unchecked(i)` — unchecked slice read.
        if name.as_ref() == "get_unchecked" {
            if self.trusted_depth == 0 {
                self.errors.push(
                    Diagnostic::error("E4002", "`get_unchecked` requires a `trusted` boundary")
                        .with_primary(span, "unchecked operation requires `trusted`"),
                );
                return Some(self.cx.error());
            }
            if args.len() != 1 {
                self.errors.push(
                    Diagnostic::error("E3506", "`get_unchecked` takes 1 argument")
                        .with_primary(span, "wrong number of arguments"),
                );
                return Some(self.cx.error());
            }
            let base_ty = self.check_expr(base);
            let resolved = self.cx.resolve(base_ty);
            let elem = match self.cx.kind(resolved).clone() {
                TyKind::Slice(e) | TyKind::OwnedSlice(e) | TyKind::Array(e, _) => e,
                _ => {
                    self.errors.push(
                        Diagnostic::error("E4002", "`get_unchecked` requires a slice or array")
                            .with_primary(base.span, "not indexable"),
                    );
                    return Some(self.cx.error());
                }
            };
            let index = self.check_expr(&args[0]);
            let index_resolved = self.cx.resolve(index);
            if !matches!(
                self.cx.kind(index_resolved),
                TyKind::Int(_) | TyKind::Uint(_)
            ) {
                self.errors.push(
                    Diagnostic::error("E0301", "slice index must be an integer")
                        .with_primary(args[0].span, "not an integer"),
                );
                return Some(self.cx.error());
            }
            return Some(elem);
        }
        // Value receiver: `x.underlying()` — the nominal → representation
        // direction for a `distinct` value and, since Phase 52 52B §51, for a
        // fieldless `@repr` enum (§51 lists `status.underlying()` among its
        // candidate spellings, and the language already uses exactly that name on
        // `distinct` for the same ABI-equal retag). Both are infallible, which is
        // why neither is a *checked* conversion: the representation is the value.
        if name.as_ref() == "underlying" {
            let t = self.check_expr(base);
            let resolved = self.cx.resolve(t);
            if args.is_empty() {
                if let TyKind::Distinct(def) = self.cx.kind(resolved).clone() {
                    if let Some(base_ty) = self.tables.distinct_base.get(&def).copied() {
                        return Some(base_ty);
                    }
                }
                if let TyKind::Enum(def, _) = self.cx.kind(resolved).clone() {
                    if let Some(repr) = enum_repr(&self.tables, def) {
                        return Some(repr);
                    }
                }
            }
            self.errors.push(
                Diagnostic::error(
                    "E3902",
                    "`underlying()` requires a `distinct` value or a fieldless `@repr` enum",
                )
                .with_primary(span, "no representation to read"),
            );
            return Some(self.cx.error());
        }
        None
    }

    /// Vector constructor builtins: `vec3(...)`, `ivec3(...)`, ... (Phase 30).
    ///
    /// Extracted verbatim from `check_call` (CR-ty-14): `Some(ty)` when this form applies,
    /// `None` to let `check_call` continue with the next form.
    pub(crate) fn check_call_vector_builtins(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        span: Span,
        node: NodeId,
        explicit: Option<&[TypeRef]>,
    ) -> Option<TyId> {
        if let Some(def) = self.res.def_of(callee.id) {
            let is_builtin = self.defs.get(def).kind == DefKind::BuiltinFn;
            let name = self.defs.get(def).name.to_string();
            if is_builtin {
                if let Some(targs) = explicit {
                    return Some(self.check_explicit_type_call(&name, targs, args, span, node));
                }
                if name == "from_raw_parts" {
                    if self.trusted_depth == 0 {
                        self.errors.push(
                            Diagnostic::error(
                                "E4001",
                                "`from_raw_parts` requires a `trusted` boundary",
                            )
                            .with_primary(span, "raw operation outside `trusted`"),
                        );
                        return Some(self.cx.error());
                    }
                    if args.len() != 2 {
                        self.errors.push(
                            Diagnostic::error("E3506", "`from_raw_parts` takes 2 argument(s)")
                                .with_primary(span, "wrong number of arguments"),
                        );
                        return Some(self.cx.error());
                    }
                    let p = self.check_expr(&args[0]);
                    let elem = match self.cx.kind(self.cx.resolve(p)).clone() {
                        TyKind::Ptr(e) | TyKind::NonNull(e) => e,
                        TyKind::AlignedPtr(e, _) => e,
                        _ => {
                            self.errors.push(
                                Diagnostic::error(
                                    "E4004",
                                    "`from_raw_parts` requires a `Ptr<T>`/`NonNull<T>` \
                                     (use `T.raw_slice_from_parts` for a raw address)",
                                )
                                .with_primary(args[0].span, "cannot infer the element type"),
                            );
                            return Some(self.cx.error());
                        }
                    };
                    if self.reject_zero_size_raw(&name, elem, span) {
                        return Some(self.cx.error());
                    }
                    let len = self.check_expr(&args[1]);
                    self.expect(len, self.cx.usize_id(), args[1].span);
                    return Some(self.cx.mk(TyKind::Slice(elem)));
                }
                if name == "pin" {
                    if args.len() != 1 {
                        self.errors.push(
                            Diagnostic::error("E0307", "`pin` takes 1 argument")
                                .with_primary(span, "wrong number of arguments"),
                        );
                        return Some(self.cx.error());
                    }
                    let inner = self.check_expr(&args[0]);
                    // Obligation: `pin(move v)` requires `T.Movable`; a live
                    // `@fixed_address` value may only be pinned by direct
                    // construction `pin(T(…))` (E4003).
                    let props =
                        type_properties_of(&self.cx, &self.tables, &self.struct_instances, inner);
                    if !props.movable && !self.is_direct_construction(&args[0]) {
                        self.errors.push(
                            Diagnostic::error(
                                "E4003",
                                "`pin` requires `T.Movable` for a value argument",
                            )
                            .with_primary(
                                args[0].span,
                                "pin a `@fixed_address` value by constructing it in place",
                            ),
                        );
                        return Some(self.cx.error());
                    }
                    return Some(self.cx.mk(TyKind::Pinned(inner)));
                }
                if name == "unpin" {
                    if args.len() != 1 {
                        self.errors.push(
                            Diagnostic::error("E0307", "`unpin` takes 1 argument")
                                .with_primary(span, "wrong number of arguments"),
                        );
                        return Some(self.cx.error());
                    }
                    let arg = self.check_expr(&args[0]);
                    let resolved = self.cx.resolve(arg);
                    let TyKind::Pinned(inner) = self.cx.kind(resolved).clone() else {
                        self.errors.push(
                            Diagnostic::error("E0307", "`unpin` requires a `Pinned<T>` value")
                                .with_primary(args[0].span, "not pinned"),
                        );
                        return Some(self.cx.error());
                    };
                    // P40.4.7: like E4011 below, the ban follows the
                    // structural property `T.FixedAddress`, not only the
                    // value type's own attribute (A40-14); a by-value holder
                    // of a `@fixed_address` value cannot be unpinned either.
                    // The own-attribute arm keeps the check for kinds the
                    // structural walk does not descend (a class handle).
                    let fixed_address =
                        type_properties_of(&self.cx, &self.tables, &self.struct_instances, inner)
                            .fixed_address
                            || type_def(&self.cx, inner)
                                .map(|d| type_attr_present(&self.tables, d, "fixed_address"))
                                .unwrap_or(false);
                    if fixed_address {
                        self.errors.push(
                            Diagnostic::error(
                                "E4005",
                                "a `@fixed_address` value cannot be unpinned",
                            )
                            .with_primary(span, "fixed-address values are never movable"),
                        );
                        return Some(self.cx.error());
                    }
                    // P40.4.7: the ban follows the structural property
                    // `T.FixedAfterPin`, not only `inner`'s own attribute, so
                    // a by-value holder of a `@fixed_after_pin` value cannot
                    // be unpinned either (G-2). Slices do not contribute
                    // (phase 37 rev 8).
                    if type_properties_of(&self.cx, &self.tables, &self.struct_instances, inner)
                        .fixed_after_pin
                    {
                        self.errors.push(
                            Diagnostic::error(
                                "E4011",
                                "`unpin` is forbidden for a `@fixed_after_pin` type",
                            )
                            .with_primary(span, "pin is permanent"),
                        );
                        return Some(self.cx.error());
                    }
                    return Some(inner);
                }
                if name == "relocate" {
                    if args.len() == 1 {
                        let t = self.check_expr(&args[0]);
                        // Obligation: a pinned value cannot be relocated (E4006).
                        if self.contains_pinned(t) {
                            self.errors.push(
                                Diagnostic::error("E4006", "cannot relocate a pinned value")
                                    .with_primary(args[0].span, "value is pinned"),
                            );
                            return Some(self.cx.error());
                        }
                        let info =
                            derive_relocation_of(&self.cx, &self.tables, &self.struct_instances, t);
                        if !info.movable {
                            // A37-06: the cause is not necessarily the value
                            // itself; a field or payload may pin it. Name the
                            // type and the general rule.
                            let shown = self.cx.display(t);
                            self.errors.push(
                                Diagnostic::error(
                                    "E3701",
                                    format!("cannot `relocate` `{shown}`: the type is not movable"),
                                )
                                .with_primary(
                                    args[0].span,
                                    "a field or payload of this type must keep its address",
                                ),
                            );
                            return Some(self.cx.error());
                        }
                        return Some(t);
                    }
                    self.errors.push(
                        Diagnostic::error("E0307", "`relocate` takes 1 argument")
                            .with_primary(span, "wrong number of arguments"),
                    );
                    return Some(self.cx.error());
                }
                if name == "pack_access" {
                    if args.is_empty() {
                        return Some(self.cx.i64_id());
                    }
                    self.errors.push(
                        Diagnostic::error("E0307", "`pack_access` takes no arguments")
                            .with_primary(span, "wrong number of arguments"),
                    );
                    return Some(self.cx.error());
                }
                if name == "typeid_of" {
                    if args.len() == 1 {
                        self.check_expr(&args[0]);
                        return Some(self.cx.i64_id());
                    }
                    self.errors.push(
                        Diagnostic::error("E0307", "`typeid_of` takes 1 argument")
                            .with_primary(span, "wrong number of arguments"),
                    );
                    return Some(self.cx.error());
                }
                if name == "type_name_of" {
                    if args.len() == 1 {
                        self.check_expr(&args[0]);
                        return Some(self.cx.str_id());
                    }
                    self.errors.push(
                        Diagnostic::error("E0307", "`type_name_of` takes 1 argument")
                            .with_primary(span, "wrong number of arguments"),
                    );
                    return Some(self.cx.error());
                }
                if (name == "saturating_add" || name == "saturating_sub") && args.len() == 2 {
                    let a = self.check_expr(&args[0]);
                    let b = self.check_expr(&args[1]);
                    self.expect(a, b, span);
                    // An unresolved integer literal is an inference variable;
                    // default it before the integer test (a float literal
                    // defaults to `f64` and is then rejected).
                    let a = self.default_numeric(a);
                    // Phase 34: saturating arithmetic is integer arithmetic,
                    // scalar or lane-wise (`simd`), the rule `wrapping_*`
                    // already applies.
                    let integer = match self.cx.kind(self.cx.resolve(a)).clone() {
                        TyKind::Int(_) | TyKind::Uint(_) => true,
                        TyKind::Simd(e, _) => matches!(
                            self.cx.kind(self.cx.resolve(e)),
                            TyKind::Int(_) | TyKind::Uint(_)
                        ),
                        _ => false,
                    };
                    if !integer {
                        self.errors.push(
                            Diagnostic::error("E0307", format!("`{name}` requires integer values"))
                                .with_primary(span, "not an integer"),
                        );
                        return Some(self.cx.error());
                    }
                    return Some(a);
                }
                // Phase 47 §21.1: the modular combines. Their real runtime semantics
                // are what the operator does modulo the width, which is the
                // associativity the row asks for — and `wrapping_add` is what §21's own
                // canonical reduction writes. v1 takes the scalar integer kinds, the
                // accumulator E4709 admits.
                if (name == "wrapping_add" || name == "wrapping_mul") && args.len() == 2 {
                    let a = self.check_expr(&args[0]);
                    let b = self.check_expr(&args[1]);
                    self.expect(a, b, span);
                    let a = self.default_numeric(a);
                    if !matches!(
                        self.cx.kind(self.cx.resolve(a)),
                        TyKind::Int(_) | TyKind::Uint(_)
                    ) {
                        self.errors.push(
                            Diagnostic::error("E0307", format!("`{name}` requires integer values"))
                                .with_primary(span, "not an integer"),
                        );
                        return Some(self.cx.error());
                    }
                    return Some(a);
                }
                if (name == "widen" || name == "narrow") && args.len() == 1 {
                    let t = self.check_expr(&args[0]);
                    let t = self.default_numeric(t);
                    let resolved = self.cx.resolve(t);
                    let widen = name == "widen";
                    let result = match self.cx.kind(resolved).clone() {
                        TyKind::Simd(e, n) => match self.convert_elem(e, widen) {
                            Some(ne) => Some(self.cx.mk(TyKind::Simd(ne, n))),
                            None => None,
                        },
                        _ => self.convert_elem(t, widen),
                    };
                    return Some(match result {
                        Some(ty) => ty,
                        None => {
                            self.errors.push(
                                Diagnostic::error(
                                    "E3003",
                                    format!("cannot `{name}` from this element type"),
                                )
                                .with_primary(args[0].span, "no such conversion"),
                            );
                            self.cx.error()
                        }
                    });
                }
                if name == "size_of" || name == "align_of" {
                    if args.len() == 1 {
                        self.check_expr(&args[0]);
                        // A layout quantity is a `usize` (see §5.1 `Layout`).
                        return Some(self.cx.mk(TyKind::Uint(UintTy::U64)));
                    }
                    self.errors.push(
                        Diagnostic::error("E0307", format!("`{name}` takes 1 argument"))
                            .with_primary(span, "wrong number of arguments"),
                    );
                    return Some(self.cx.error());
                }
                // Phase 41 rev 13 (BLK-3 slice 1): `place(p)` is the only way to
                // produce a `-> write T` result. It is a raw operation (E4001
                // outside `trusted`), it takes a raw pointer, and it is only
                // meaningful where a place is expected - the initializer of a
                // `let write` binding or the `return` of a `-> write T` function
                // (E4110 everywhere else, so no program reaches lowering with a
                // place in a value position).
                if name == "compile_error" {
                    // Phase 42 rev 25: a diagnostic, allowed only where a structural selection
                    // can leave it unselected (E4216 everywhere else).
                    let literal = matches!(
                        args.first().map(|a| &a.kind),
                        Some(ExprKind::Literal(Literal::Str(_)))
                    );
                    if self.structural_depth == 0 || args.len() != 1 || !literal {
                        let why = if self.structural_depth == 0 {
                            "outside a `when` arm or a structural loop body"
                        } else {
                            "it takes exactly one string literal"
                        };
                        self.errors.push(
                            Diagnostic::error("E4216", "`compile_error` is misplaced")
                                .with_primary(span, why)
                                .with_note(Diagnostic::note(
                                    "`compile_error(\"message\")` is allowed in a `when` arm or the body of a `for type`/`for field`/`for item` (Phase 42 rev 25)",
                                )),
                        );
                    }
                    return Some(self.cx.unit());
                }
                if name == "place" {
                    if self.trusted_depth == 0 {
                        self.errors.push(
                            Diagnostic::error("E4001", "`place` requires a `trusted` boundary")
                                .with_primary(span, "raw operation outside `trusted`"),
                        );
                        return Some(self.cx.error());
                    }
                    if args.len() != 1 {
                        self.errors.push(
                            Diagnostic::error("E3506", "`place` takes 1 argument")
                                .with_primary(span, "wrong number of arguments"),
                        );
                        return Some(self.cx.error());
                    }
                    if !self.place_allowed.contains(&node) {
                        self.errors.push(
                            Diagnostic::error(
                                "E4110",
                                "a `place` is only the initializer of a `let write` binding \
                                 or the return of a `-> write T` function",
                            )
                            .with_primary(span, "a place is not a value"),
                        );
                        return Some(self.cx.error());
                    }
                    self.check_place_arg_rooted(&args[0]);
                    let pointer = self.check_expr(&args[0]);
                    let resolved = self.cx.resolve(pointer);
                    return Some(match self.cx.kind(resolved).clone() {
                        TyKind::Ptr(inner) | TyKind::NonNull(inner) => inner,
                        _ => {
                            self.errors.push(
                                Diagnostic::error("E0302", "`place` requires a raw pointer")
                                    .with_primary(args[0].span, "not a `Ptr<T>` or `NonNull<T>`"),
                            );
                            self.cx.error()
                        }
                    });
                }
                if name == "address_of" {
                    if args.len() == 1 {
                        // §19 (E4715): a place rooted at the protected reference is
                        // behind the lock, so its address outliving the unlock is the
                        // escape the design forbids — and it is the *hidden* one, since
                        // what crosses the lock boundary is a bare `usize`. A place that
                        // only dereferences the reference (`value.f`, `value[i]`, a read
                        // of the value itself) is unaffected: that address does not
                        // outlive the closure.
                        if let Some(guard) = self.critical_guard {
                            if self.place_root_def(&args[0]) == Some(guard) {
                                self.errors.push(
                                    Diagnostic::error(
                                        "E4715",
                                        "the protected reference escapes its critical section",
                                    )
                                    .with_primary(
                                        span,
                                        "the address outlives the `Shared` closure",
                                    ),
                                );
                            }
                        }
                        // §21/§23 (E4707): a region accumulator and a slot-local
                        // live only for their `parallel` region — the accumulator's
                        // per-slot views and the slot's storage both end at the join,
                        // so an address taken inside the region outlives what it
                        // points at. The reducer half is a property of the binding
                        // (declared outside the region), so it is read from
                        // `reducers`; the slot-local half is read from the region
                        // scope, since that binding is block-scoped to the region.
                        if let Some(root) = self.place_root_def(&args[0]) {
                            let reducer_in_region = !self.parallel_scopes.is_empty()
                                && self.reducers.contains_key(&root);
                            let slot_local = self
                                .parallel_scopes
                                .iter()
                                .any(|scope| scope.contains(&root));
                            if reducer_in_region || slot_local {
                                self.errors.push(
                                    Diagnostic::error(
                                        "E4707",
                                        "a `local`/reduction view escapes the parallel region",
                                    )
                                    .with_primary(span, "the address outlives the region's join"),
                                );
                            }
                        }
                        if let ExprKind::Path(_) = &args[0].kind {
                            if let Some(def) = self.res.def_of(args[0].id) {
                                if self.defs.get(def).kind == DefKind::Const {
                                    self.errors.push(
                                        Diagnostic::error(
                                            "E4504",
                                            "a `const` has no stable address identity",
                                        )
                                        .with_primary(
                                            args[0].span,
                                            "cannot take the address of a `const`",
                                        ),
                                    );
                                }
                            }
                        }
                        // §40 (rev 7): `address_of` addresses a place. A value that is
                        // not a place has no address identity, and the backends would
                        // otherwise hand out a placeholder `0` (a silent wrong result).
                        if self.place_root_def(&args[0]).is_none() {
                            self.errors.push(
                                Diagnostic::error(
                                    "E4504",
                                    "a value that is not a place has no address identity",
                                )
                                .with_primary(args[0].span, "not a place"),
                            );
                        }
                        let t = self.check_expr(&args[0]);
                        let (size, _) = size_align(&self.tables, &self.cx, t);
                        if size == 0 {
                            self.errors.push(
                                Diagnostic::error(
                                    "E3903",
                                    "cannot take the address of a zero-sized value",
                                )
                                .with_primary(args[0].span, "zero-sized type"),
                            );
                            return Some(self.cx.error());
                        }
                        return Some(self.cx.usize_id());
                    }
                    self.errors.push(
                        Diagnostic::error("E0307", "`address_of` takes 1 argument")
                            .with_primary(span, "wrong number of arguments"),
                    );
                    return Some(self.cx.error());
                }
                if let Some((lanes, elem)) = self.vector_ctor_spec(&name) {
                    self.check_vector_components(elem, lanes, args, span);
                    return Some(self.cx.mk(TyKind::Vector(elem, lanes)));
                }
                if let Some(ty) = self.check_vec_math_builtin(&name, args, span) {
                    return Some(ty);
                }
                if let Some(ty) = self.check_simd_builtin(&name, args, span) {
                    return Some(ty);
                }
                if let Some((rows, cols, elem)) = self.matrix_ctor_spec(&name) {
                    self.check_matrix_ctor(elem, rows, cols, args, span);
                    return Some(self.intern_matrix(elem, rows, cols));
                }
            }
        }
        None
    }

    /// Struct/class constructor `User(...)`.
    ///
    /// Extracted verbatim from `check_call` (CR-ty-14): `Some(ty)` when this form applies,
    /// `None` to let `check_call` continue with the next form.
    pub(crate) fn check_call_constructor(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        span: Span,
        node: NodeId,
        explicit: Option<&[TypeRef]>,
    ) -> Option<TyId> {
        if let Some(def) = self.res.def_of(callee.id) {
            let kind = self.defs.get(def).kind;
            if matches!(kind, DefKind::Struct | DefKind::Class) {
                // Phase 40 §7 rev 9 (E4009): a `@trusted_access` struct is
                // trusted-only to construct outside its defining module.
                self.reject_trusted_access_construction(def, span);
                // Class constructors take the full flattened field list
                // (base fields first), so inherited state is initialized.
                let fields = if matches!(kind, DefKind::Class) {
                    self.tables
                        .class_layout
                        .get(&def)
                        .map(|layout| {
                            layout
                                .iter()
                                .map(|f| (f.name.clone(), f.def, f.ty))
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default()
                } else {
                    self.tables
                        .struct_fields
                        .get(&def)
                        .cloned()
                        .unwrap_or_default()
                };
                if fields.len() != args.len() {
                    self.errors.push(
                        Diagnostic::error(
                            "E0303",
                            format!(
                                "this constructor takes {} field(s) but {} were supplied",
                                fields.len(),
                                args.len()
                            ),
                        )
                        .with_primary(span, "wrong number of arguments"),
                    );
                }
                // Infer generic substitutions from the arguments, or take
                // them from explicit `Type::<…>` arguments.
                let generics = self
                    .tables
                    .struct_generics
                    .get(&def)
                    .cloned()
                    .unwrap_or_default();
                let mut map: HashMap<DefId, TyId> = HashMap::new();
                if let Some(explicit) = explicit {
                    let args = self.lower_type_args(&generics, explicit);
                    // §2.3 item 5: `types` aligns with the *type* parameters
                    // (a const position is skipped), so zip against them.
                    for (generic, sub) in generics
                        .iter()
                        .filter(|g| !self.res.const_params.contains(g))
                        .zip(args.types().iter())
                    {
                        map.insert(*generic, *sub);
                    }
                } else {
                    // A type-pack parameter gets a pack variable: an expected
                    // type or a field may determine it, and otherwise
                    // `finish` defaults it to the empty pack (Phase 35 §5.2).
                    for generic in &generics {
                        let var = self.fresh_for_generic(*generic);
                        map.insert(*generic, var);
                    }
                }
                let mut carries = false;
                for (arg, (_, _, fty)) in args.iter().zip(fields.iter()) {
                    let at = self.check_expr(arg);
                    let inst_fty = substitute_type(&mut self.cx, *fty, &map);
                    self.expect_coerce_value(arg, at, inst_fty, arg.span);
                    // Phase 27 rev 8: a constructor field that receives a
                    // struct-backed interface value makes the aggregate
                    // carry frame-`data` (see `check_ctor_with_type`).
                    if self.value_is_frame_backed(arg) || self.coerce_is_struct_backed(at, inst_fty)
                    {
                        carries = true;
                    }
                    // Phase 40 P40.4.10: a constructor field owns its value.
                    self.reject_fixed_address_move(arg, at);
                }
                let ty = if generics.is_empty() {
                    let base = match kind {
                        DefKind::Class => self.tables.class_tys.get(&def).copied(),
                        _ => self.tables.struct_tys.get(&def).copied(),
                    };
                    base.unwrap_or_else(|| self.cx.error())
                } else {
                    let substs: Vec<TyId> = generics
                        .iter()
                        .map(|g| match map.get(g) {
                            Some(ty) => self.cx.resolve(*ty),
                            None => self.cx.error(),
                        })
                        .collect();
                    match kind {
                        DefKind::Class => self
                            .cx
                            .mk(TyKind::Class(def, GenericArgs::types_only(substs))),
                        _ => self
                            .cx
                            .mk(TyKind::Struct(def, GenericArgs::types_only(substs))),
                    }
                };
                self.record_struct_instance(def, ty);
                // A pack variable is not concrete until `finish` defaults or
                // resolves it, so the instance is registered again there.
                if generics.iter().any(|g| self.res.pack_params.contains(g)) {
                    self.pack_instance_sites.push((def, ty));
                }
                if carries {
                    self.struct_data_literals.insert(node);
                }
                self.types.insert(node, ty);
                return Some(ty);
            }
        }
        None
    }

    /// Method call `base.method(args)` resolved via the type's method table (Phase 24).
    ///
    /// Extracted verbatim from `check_call` (CR-ty-14): `Some(ty)` when this form applies,
    /// `None` to let `check_call` continue with the next form.
    pub(crate) fn check_call_method(
        &mut self,
        args: &[Expr],
        span: Span,
        node: NodeId,
        base: &Expr,
        name: &Symbol,
    ) -> Option<TyId> {
        let base_ty = self.check_expr(base);
        // An unannotated numeric literal receiver (`let x = 7; x.equals(y)`)
        // is still an inference variable here; default it to `i32`/`f64`
        // exactly as the numeric operations do, so a primitive implementer's
        // method (Phase 50 §3.5) is found for the scalar the program uses.
        let base_ty = self.default_numeric(base_ty);
        let resolved = self.cx.resolve(base_ty);
        if let TyKind::Matrix(elem, rows, cols) = self.cx.kind(resolved).clone() {
            if matches!(name.as_ref(), "row" | "col") {
                let [index] = args else {
                    self.errors.push(
                        Diagnostic::error("E0307", format!("`{name}` requires one index"))
                            .with_primary(span, "expected one integer index"),
                    );
                    return Some(self.cx.error());
                };
                let index_ty = self.check_expr(index);
                let (count, width) = if name.as_ref() == "row" {
                    (rows, cols)
                } else {
                    (cols, rows)
                };
                let result = self.check_matrix_index(index, index_ty, elem, count, width);
                self.types.insert(node, result);
                return Some(result);
            }
        }
        // Phase 50 §6.3.3: `Slice<T>.len()` reports a view's length, which the
        // I/O completion algorithms need for the caller-supplied buffer.
        if args.is_empty()
            && name.as_ref() == "len"
            && matches!(
                self.cx.kind(resolved),
                TyKind::Slice(_) | TyKind::OwnedSlice(_)
            )
        {
            self.slice_len_nodes.insert(node);
            let ty = self.cx.mk(TyKind::Uint(UintTy::U64));
            self.types.insert(node, ty);
            return Some(ty);
        }
        // Phase 03 §5.11: `string.len()` is the byte length; `is_empty()` is
        // the comparison of that length with `0`. Neither takes an argument.
        if matches!(self.cx.kind(resolved), TyKind::Str)
            && matches!(name.as_ref(), "len" | "is_empty")
        {
            for arg in args {
                self.check_expr(arg);
            }
            if !args.is_empty() {
                self.errors.push(
                    Diagnostic::error("E3506", format!("`{name}` takes no arguments"))
                        .with_primary(span, "remove the argument"),
                );
                return Some(self.cx.error());
            }
            self.str_len_nodes.insert(node);
            let ty = if name.as_ref() == "len" {
                self.cx.mk(TyKind::Uint(UintTy::U64))
            } else {
                self.cx.bool()
            };
            self.types.insert(node, ty);
            return Some(ty);
        }
        // Phase 54 §2.8 item 4: `Array<T, N>.len()` is the compile-time
        // constant `N` — a fixed array has no runtime length field, so the
        // lowering materializes it rather than reading a view header.
        if args.is_empty()
            && name.as_ref() == "len"
            && matches!(self.cx.kind(resolved), TyKind::Array(..))
        {
            self.array_len_nodes.insert(node);
            let ty = self.cx.mk(TyKind::Uint(UintTy::U64));
            self.types.insert(node, ty);
            return Some(ty);
        }
        // Phase 50 §6.3.2: `Slice<T>.tail(start)` is the sub-view from
        // `start` to the end — bounds-checked (it aborts like an index) and
        // allocation-free, so a library step driver advances through a
        // caller-supplied buffer with no `trusted` boundary. The full
        // `slice(start, end)` surface decision stays with the `Slice<T>` work
        // (Phase 01/54), as with `len()` (rev 49).
        if args.len() == 1 && name.as_ref() == "tail" {
            // Phase 54 rev 17 (54-B1): a sub-range of an **owner** is a view, never an
            // owner — `let t = xs.tail(1)` must not release the interior pointer. The
            // view of a view keeps the same `Slice<T>` type.
            let result = match self.cx.kind(resolved).clone() {
                TyKind::Slice(_) => Some(resolved),
                TyKind::OwnedSlice(elem) => Some(self.cx.mk(TyKind::Slice(elem))),
                _ => None,
            };
            if let Some(result) = result {
                let usize_ty = self.cx.mk(TyKind::Uint(UintTy::U64));
                let arg_ty = self.check_expr(&args[0]);
                self.expect_coerce_value(&args[0], arg_ty, usize_ty, args[0].span);
                self.slice_tail_nodes.insert(node);
                self.types.insert(node, result);
                return Some(result);
            }
        }
        // Bound method on a generic parameter: `value.m(args)` where `T: I`.
        // Phase 24 rev 5/§5.5 (G08): a bound call must satisfy the
        // contract method's declared receiver access at the call site,
        // exactly as the concrete and interface-value paths do (E2803 is
        // call-site; E2502 stays declaration-side).
        if let TyKind::Param(param) = self.cx.kind(resolved).clone() {
            if let Some(bounds) = self.tables.param_bounds.get(&param).cloned() {
                for iface in bounds {
                    // Phase 50 §3.5 flat conformance: the bound's own
                    // interface may only *inherit* the named member
                    // (`T: Hashable` reaches `equals` through
                    // `Hashable extends Equatable`), so the lookup walks
                    // the whole contract, not just the bound's own list.
                    let method = self.find_interface_method(iface, name);
                    if let Some(im) = method {
                        // Phase 40 §7 rev 9 (E4009): the bound contract
                        // method may carry `@trusted_access`.
                        self.reject_trusted_access_call(im.def, span);
                        self.reject_write_return_receiver(im.recv_access, base);
                        let available = self.call_site_access(base);
                        if self.reject_weak_receiver_access(name, im.recv_access, available, span) {
                            self.types.insert(node, self.cx.error());
                            return Some(self.cx.error());
                        }
                        // Phase 48 I1-C: a generic interface method called
                        // through a `T: I` static constraint
                        // (`value.map<U>(x)`) is a recorded deferral (owner
                        // I1-C follow-up; trigger: bound-call generic
                        // methods). Inferring the method generics here would
                        // require instantiating the concrete implementation
                        // during monomorphization, which the MIR bound-call
                        // lowering (`Callee::Bound`) does not carry. Reject
                        // explicitly with E4810 instead of recording a bound
                        // call with no method-generic substitutions (which
                        // would silently accept an `Unknown` argument or a
                        // parameterless generic method and mis-monomorphize).
                        // SPEC-GAP: see the I1-C delivery report.
                        if !im.sig.generics.is_empty() {
                            self.errors.push(
                                Diagnostic::error(
                                    "E4810",
                                    format!(
                                        "generic interface method `{name}` cannot be called \
                                         through a `T: I` static bound yet (I1-C deferral)"
                                    ),
                                )
                                .with_primary(span, "generic interface method on a bound receiver"),
                            );
                            self.types.insert(node, self.cx.error());
                            return Some(self.cx.error());
                        }
                        // Phase 50 §3.2/§3.5: `Self` in a contract method is
                        // the *bound's* receiver, so the method's parameter and
                        // result types are read through that substitution. The
                        // bound carries no interface type arguments here
                        // (parameterized interface bounds are the recorded
                        // P50-I4-R2 gap), so `Self` is the whole map. Without
                        // it a `Self`-typed parameter — `Equatable`'s `equals`,
                        // `Comparable`'s `compare` — mismatches the bound's own
                        // type with `expected `T`, found `T``.
                        let mut self_map: HashMap<DefId, TyId> = HashMap::new();
                        // Phase 50 §6.3.3: a bound that names a parameterized
                        // interface (`R: ReadAt<E>`) supplies that interface's own
                        // arguments, so the contract's signature is read through
                        // them (`... Result<usize, E>`). Without it the instance
                        // body keeps the interface's parameter unsubstituted.
                        if let Some(bound_args) =
                            self.tables.param_bound_args.get(&(param, iface)).cloned()
                        {
                            self_map = self.interface_param_closure(iface, &bound_args);
                        }
                        if let Some(self_param) = self.res.method_self.get(&im.def).copied() {
                            self_map.insert(self_param, self.cx.mk(TyKind::Param(param)));
                        }
                        let arg_params: Vec<TyId> = im
                            .sig
                            .params
                            .iter()
                            .skip(1)
                            .map(|p| self.substitute(*p, &self_map))
                            .collect();
                        if arg_params.len() != args.len() {
                            self.errors.push(
                                Diagnostic::error(
                                    "E0303",
                                    format!(
                                        "this method takes {} argument(s) but {} were supplied",
                                        arg_params.len(),
                                        args.len()
                                    ),
                                )
                                .with_primary(span, "wrong number of arguments"),
                            );
                        }
                        for (index, (arg, param)) in args.iter().zip(arg_params.iter()).enumerate()
                        {
                            let access = im.sig.param_access.get(1 + index).copied();
                            self.check_arg_coerced(arg, *param, arg.span, access);
                        }
                        self.bound_calls.insert(node, (param, iface, name.clone()));
                        self.method_use_defs.insert(node, im.def);
                        let ret = self.substitute(im.sig.ret, &self_map);
                        self.types.insert(node, ret);
                        return Some(ret);
                    }
                }
            }
        }
        // Interface value receiver: dynamic dispatch through the itable.
        if let TyKind::Interface(iface, _) = self.cx.kind(resolved).clone() {
            if let Some(im) = self.find_interface_method(iface, name) {
                // Phase 40 §7 rev 9 (E4009): the contract method (including
                // its interface declaration) carries `@trusted_access`.
                self.reject_trusted_access_call(im.def, span);
                // Phase 24 rev 5 (G08): a bound interface value must satisfy
                // the contract method's declared receiver access. `E2502`
                // remains declaration-side conformance only.
                self.reject_write_return_receiver(im.recv_access, base);
                let available = self.call_site_access(base);
                if self.reject_weak_receiver_access(name, im.recv_access, available, span) {
                    self.types.insert(node, self.cx.error());
                    return Some(self.cx.error());
                }
                // Phase 50 §3.4: inside an extension whose receiver pattern is
                // this interface, the pattern's arguments are the receiver's
                // own. A receiver that carries its own arguments
                // (`Iterator<i32>`) supplies them directly; one that does not
                // (`Self`, or a bare interface spelling) falls back to the
                // pattern's, or the body would keep the interface's own
                // parameter.
                let recv_args = match self.cx.kind(self.cx.resolve(resolved)).clone() {
                    TyKind::Interface(_, args) => args.types,
                    _ => Vec::new(),
                };
                let ctx_args = match &self.current_iface_receiver {
                    Some((ctx_iface, ctx_args)) if *ctx_iface == iface => ctx_args.clone(),
                    _ => Vec::new(),
                };
                let iface_args = if recv_args.is_empty() {
                    ctx_args
                } else {
                    recv_args
                };
                // The interface's own parameters and its supers' (an inherited method
                // is typed in the super's parameters).
                let mut iface_map: HashMap<DefId, TyId> =
                    self.interface_param_closure(iface, &iface_args);
                if let Some(self_param) = self.res.method_self.get(&im.def).copied() {
                    iface_map.insert(self_param, resolved);
                }
                let arg_params: Vec<TyId> = im
                    .sig
                    .params
                    .iter()
                    .skip(1)
                    .map(|p| self.substitute(*p, &iface_map))
                    .collect();
                let arg_params = &arg_params[..];
                if arg_params.len() != args.len() {
                    self.errors.push(
                        Diagnostic::error(
                            "E0303",
                            format!(
                                "this method takes {} argument(s) but {} were supplied",
                                arg_params.len(),
                                args.len()
                            ),
                        )
                        .with_primary(span, "wrong number of arguments"),
                    );
                }
                for (index, (arg, param)) in args.iter().zip(arg_params.iter()).enumerate() {
                    let access = im.sig.param_access.get(1 + index).copied();
                    self.check_arg_coerced(arg, *param, arg.span, access);
                }
                if let Some(slot) = self
                    .tables
                    .interface_slots
                    .get(&(iface, name.clone()))
                    .copied()
                {
                    if crate::tables::returns_place(&self.cx, &self.tables, im.def) {
                        self.place_dyn.insert(node, im.def);
                    }
                    self.interface_calls.insert(node, slot);
                    self.method_use_defs.insert(node, im.def);
                    // The contract's declared accesses of every
                    // argument after the receiver, so the lowering can
                    // pass a write argument as a place.
                    let arg_access: Vec<Option<Access>> = self
                        .tables
                        .fn_param_defs
                        .get(&im.def)
                        .map(|defs| {
                            defs.iter()
                                .skip(1)
                                .map(|pd| self.tables.binding_access.get(pd).copied().flatten())
                                .collect()
                        })
                        .unwrap_or_default();
                    self.interface_arg_access.insert(node, arg_access);
                }
                let ret = self.substitute(im.sig.ret, &iface_map);
                self.types.insert(node, ret);
                return Some(ret);
            }
            // Phase 24 §5.2/§5.3 with Phase 48 §5.5: an extension declared
            // on an interface receiver pattern also applies to an
            // interface-typed receiver (static dispatch through the
            // value). The candidate table is keyed by the pattern's def,
            // so walk the receiver interface's closure (itself + supers)
            // exactly as the concrete-receiver path does for implemented
            // interfaces. Contract methods keep precedence: this runs
            // only when no contract method of this name exists, so
            // ranking and E2803 semantics on working paths are unchanged.
            let mut iface_ext: Vec<DefId> = Vec::new();
            for candidate_iface in interface_closure(&self.tables, iface) {
                if let Some(list) = self
                    .tables
                    .extension_candidates
                    .get(&(candidate_iface, name.clone()))
                {
                    for mdef in list {
                        if !iface_ext.contains(mdef) {
                            iface_ext.push(*mdef);
                        }
                    }
                }
            }
            if !iface_ext.is_empty() {
                return Some(self.check_extension_call(
                    name, &iface_ext, base_ty, base, args, span, node, true,
                ));
            }
        }
        // Phase 50 §3.5: a primitive implementer (`i32 implements
        // cmp.Equatable`) registers its methods under the seeded builtin
        // type def, so a scalar receiver resolves like a nominal one. The
        // builtin def counts only when it actually declares this method:
        // an unknown method on a scalar keeps its `E0302`/`E0304`
        // diagnostics, frozen by `tests/trusted/ptr_cast_not_pointer.tn`
        // and `tests/enums/variant_count_non_enum.tn`.
        let recv_def = match self.cx.kind(resolved).clone() {
            TyKind::Struct(def, _) | TyKind::Class(def, _) | TyKind::Enum(def, _) => Some(def),
            kind => crate::tables::builtin_type_def(self.defs, &kind)
                .filter(|def| self.find_method(*def, name).is_some()),
        };
        if let Some(def) = recv_def {
            if let Some(mdef) = self.find_method(def, name) {
                // Phase 40 §7 rev 9 (E4009): a `@trusted_access` method may
                // only be called from `trusted` code.
                self.reject_trusted_access_call(mdef, span);
                // Phase 48 §5.3 (P48.5.3.e / P48.5.1.6): an inherent method
                // and an active extension of the same name are distinct
                // candidates in the **same tier** and do not outrank each
                // other — two applicable candidates tie (**E4805**). Before
                // this check the registration's `insert`/`or_insert` race
                // let the first registered win silently (the inherent
                // always won, because `Item::Class`/`implements` uses
                // `insert` and `extension` uses `or_insert`).
                if !self.tables.method_extension.contains_key(&mdef) {
                    if let Some(candidates) = self
                        .tables
                        .extension_candidates
                        .get(&(def, name.clone()))
                        .cloned()
                    {
                        if self.any_extension_applicable(&candidates, base_ty, base, true) {
                            self.errors.push(
                                Diagnostic::error(
                                    "E4805",
                                    format!(
                                        "ambiguous method `{name}`: an inherent method \
                                         and an active extension both apply"
                                    ),
                                )
                                .with_primary(
                                    span,
                                    "an inherent method and a same-tier extension collide",
                                )
                                .with_note(Diagnostic::note(
                                    "inherent methods do not outrank active extensions; \
                                     qualify the extension explicitly or relate the \
                                     declarations with an explicit overload group",
                                )),
                            );
                            self.types.insert(node, self.cx.error());
                            return Some(self.cx.error());
                        }
                    }
                }
                // Phase 48 §5.3: an active extension method uses receiver-
                // first candidate selection (block-generic inference,
                // receiver patterns, extension predicates, ambiguity).
                if self.tables.method_extension.contains_key(&mdef) {
                    let candidates = self
                        .tables
                        .extension_candidates
                        .get(&(def, name.clone()))
                        .cloned()
                        .unwrap_or_else(|| vec![mdef]);
                    return Some(self.check_extension_call(
                        name,
                        &candidates,
                        base_ty,
                        base,
                        args,
                        span,
                        node,
                        true,
                    ));
                }
                // Method overload group: rank members and record the choice
                // (Phase 24).
                if let Some(members) = self.tables.method_overloads.get(&mdef).cloned() {
                    let recv = MethodRecv {
                        ty: base_ty,
                        span: base.span,
                        access: self.call_site_access(base),
                    };
                    return Some(
                        self.check_method_overload(&members, recv, base, args, span, node),
                    );
                }
                if let Some(sig) = self.tables.fn_sigs.get(&mdef).cloned() {
                    // Phase 24 rev 5 (G08): single-method call receiver
                    // access satisfaction (the overload path above also
                    // filters by access).
                    let demand = self.tables.method_recv_access.get(&mdef).copied().flatten();
                    self.reject_write_return_receiver(demand, base);
                    let available = self.call_site_access(base);
                    if self.reject_weak_receiver_access(name, demand, available, span) {
                        self.types.insert(node, self.cx.error());
                        return Some(self.cx.error());
                    }
                    self.reject_fixed_address_receiver(demand, base, base_ty);
                    if !sig.generics.is_empty() {
                        // Phase 22 C5b: a generic class's method carries the
                        // class parameters as generics, so it is classified here.
                        self.classify_virtual_call(node, def, mdef, name);
                        return Some(self.check_generic_method_call(
                            mdef,
                            &sig,
                            (base_ty, base.span),
                            args,
                            span,
                            node,
                        ));
                    }
                    // Phase 50 I4: a method declared by a generic type
                    // (`Wrap<T> implements I<T>`) binds the declaration's
                    // parameters from the receiver's instantiation, so the
                    // receiver check and the return type see `Wrap<i32>`.
                    let mut decl_map = self.decl_param_map(base_ty);
                    // Phase 50 §3.2/§3.5: `Self` in the method's own
                    // signature is the receiver type (a primitive
                    // implementer declares `equals(read self, read other:
                    // Self)`), so the parameter and result types are read
                    // through it exactly as the bound path does.
                    if let Some(self_param) = self.res.method_self.get(&mdef).copied() {
                        decl_map.insert(self_param, base_ty);
                    }
                    let recv_ty = sig
                        .params
                        .first()
                        .copied()
                        .map(|t| self.substitute(t, &decl_map))
                        .unwrap_or_else(|| self.cx.unit());
                    self.expect_coerce(base_ty, recv_ty, base.span);
                    let arg_params: Vec<TyId> = sig.params[1.min(sig.params.len())..]
                        .iter()
                        .map(|t| self.substitute(*t, &decl_map))
                        .collect();
                    if arg_params.len() != args.len() {
                        self.errors.push(
                            Diagnostic::error(
                                "E0303",
                                format!(
                                    "this method takes {} argument(s) but {} were supplied",
                                    arg_params.len(),
                                    args.len()
                                ),
                            )
                            .with_primary(span, "wrong number of arguments"),
                        );
                    }
                    for (index, (arg, param)) in args.iter().zip(arg_params.iter()).enumerate() {
                        let access = sig.param_access.get(1 + index).copied();
                        self.check_arg_coerced(arg, *param, arg.span, access);
                    }
                    self.check_method_where_clause(mdef, &decl_map, &HashMap::new(), span);
                    self.method_calls.insert(node, mdef);
                    self.method_use_spans.insert(node, span);
                    self.classify_virtual_call(node, def, mdef, name);
                    // Phase 50 I4: a method of `Wrap<T> implements I<T>` is
                    // monomorphized for the receiver instantiation (the
                    // Phase 22/48 instance model); the declaration body is
                    // not emitted. A partially bound receiver (an
                    // unsubstituted generic caller) keeps the declaration
                    // call, unchanged.
                    let recv_params = self.impl_receiver_params_of(base_ty);
                    if !recv_params.is_empty() {
                        let params = recv_params;
                        let mut substs: Vec<TyId> = Vec::with_capacity(params.len());
                        let mut complete = true;
                        for param in &params {
                            match decl_map.get(param).copied() {
                                Some(arg) => substs.push(self.cx.resolve(arg)),
                                None => {
                                    complete = false;
                                    break;
                                }
                            }
                        }
                        if complete {
                            let substs: GenericArgs = GenericArgs::types_only(substs);
                            self.call_substs.insert(node, substs.clone());
                            if !self
                                .instances
                                .iter()
                                .any(|(d, s)| *d == mdef && s == &substs)
                            {
                                self.instances.push((mdef, substs));
                            }
                        }
                    }
                    let ret = self.substitute(sig.ret, &decl_map);
                    self.types.insert(node, ret);
                    return Some(ret);
                }
            }
            // Phase 48 §5.5/Phase 50 §3.4: a receiver-dot call on a concrete type
            // also admits an extension declared on an *interface* receiver
            // pattern the type implements (`extension IMethods for Marker`).
            // The nominal-pattern lookup above cannot see those, because the
            // candidate table is keyed by the pattern's def.
            let iface_candidates = self.interface_extension_candidates(def, name);
            if !iface_candidates.is_empty() {
                return Some(self.check_extension_call(
                    name,
                    &iface_candidates,
                    base_ty,
                    base,
                    args,
                    span,
                    node,
                    true,
                ));
            } // Not a method: if the struct has no field of this name either,
              // report an unknown method rather than falling through to a
              // misleading "unknown field" error. A real field call (a
              // function-typed field) still falls through below.
            let has_field = self.find_field_ty(def, name).is_some();
            if !has_field {
                // If the type implements an interface with a default method
                // of this name, instantiate it for this receiver type.
                if let Some(im) = self.find_default_method(def, name) {
                    // Phase 40 §7 rev 9 (E4009): a `@trusted_access` default
                    // method may only be called from `trusted` code.
                    self.reject_trusted_access_call(im.def, span);
                    // Phase 24 rev 5 (G08): a default method is a single
                    // candidate too; its declared receiver access must be
                    // satisfiable at the call site.
                    self.reject_write_return_receiver(im.recv_access, base);
                    let available = self.call_site_access(base);
                    if self.reject_weak_receiver_access(name, im.recv_access, available, span) {
                        self.types.insert(node, self.cx.error());
                        return Some(self.cx.error());
                    }
                    self.reject_fixed_address_receiver(im.recv_access, base, base_ty);
                    let recv = self.cx.resolve(base_ty);
                    // Phase 48 I1-C: a generic default method carries its
                    // own method generics in addition to the synthetic
                    // `Self`; infer and monomorphize both.
                    if !im.sig.generics.is_empty() {
                        return Some(self.check_generic_default_call(&im, recv, args, span, node));
                    }
                    let mut map: HashMap<DefId, TyId> = HashMap::new();
                    if let Some(sp) = self.res.method_self.get(&im.def).copied() {
                        map.insert(sp, recv);
                    }
                    let params: Vec<TyId> = im
                        .sig
                        .params
                        .iter()
                        .map(|t| self.substitute(*t, &map))
                        .collect();
                    let ret = self.substitute(im.sig.ret, &map);
                    let arg_params = &params[1.min(params.len())..];
                    if arg_params.len() != args.len() {
                        self.errors.push(
                            Diagnostic::error(
                                "E0303",
                                format!(
                                    "this method takes {} argument(s) but {} were supplied",
                                    arg_params.len(),
                                    args.len()
                                ),
                            )
                            .with_primary(span, "wrong number of arguments"),
                        );
                    }
                    for (index, (arg, param)) in args.iter().zip(arg_params.iter()).enumerate() {
                        let access = im.sig.param_access.get(1 + index).copied();
                        self.check_arg_coerced(arg, *param, arg.span, access);
                    }
                    self.default_calls.insert(node, (im.def, recv, Vec::new()));
                    self.method_use_defs.insert(node, im.def);
                    let substs: GenericArgs = GenericArgs::types_only(vec![recv]);
                    if !self
                        .instances
                        .iter()
                        .any(|(d, s)| *d == im.def && s == &substs)
                    {
                        self.instances.push((im.def, substs));
                    }
                    self.types.insert(node, ret);
                    return Some(ret);
                }
                if let Some(ty) = self.try_ufcs_call(node) {
                    return Some(ty);
                }
                self.errors.push(
                    Diagnostic::error("E2801", format!("no method `{name}` on this type"))
                        .with_primary(span, "unknown method"),
                );
                self.types.insert(node, self.cx.error());
                return Some(self.cx.error());
            }
        }

        // Phase 48 I4 (§5.12): a `Result<T,E>` receiver resolves active
        // extension methods (the prelude `map_error`) through the same
        // receiver-first candidate selection as a struct/class receiver.
        // The prelude `Result` has no inherent methods, so only extensions
        // apply; any other receiver keeps its existing diagnostic.
        //
        // SPEC-GAP: the contextual enum-constructor mapper form
        // (`.map_error(.Fs)`) requires enum-constructor-as-function-value
        // support, which is not available; only the explicit lambda form is
        // supported. See the Phase 48 I4 delivery report.
        if let (Some(def), TyKind::Result(_, _)) = (self.result_def, self.cx.kind(resolved).clone())
        {
            if let Some(mdef) = self.find_method(def, name) {
                if self.tables.method_extension.contains_key(&mdef) {
                    let candidates = self
                        .tables
                        .extension_candidates
                        .get(&(def, name.clone()))
                        .cloned()
                        .unwrap_or_else(|| vec![mdef]);
                    return Some(self.check_extension_call(
                        name,
                        &candidates,
                        base_ty,
                        base,
                        args,
                        span,
                        node,
                        true,
                    ));
                }
            }
        }
        // A method that no `string` or scalar declares (A03-15): one E0302
        // that names the method and the type. Without this arm the call
        // falls through to a field access (E0302) and a call of its error
        // value (E0304), two diagnostics for one mistake. The same applies to
        // a receiver with no inherent methods at all (`Slice`, `Array`,
        // tuple, `RawColumn`, closure): its only legitimate methods are
        // builtins resolved above, so anything reaching here is unknown
        // (A41-07).
        if matches!(
            self.cx.kind(resolved),
            TyKind::Str
                | TyKind::Bool
                | TyKind::Char
                | TyKind::Int(_)
                | TyKind::Uint(_)
                | TyKind::Float(_)
                | TyKind::Slice(_)
                | TyKind::OwnedSlice(_)
                | TyKind::Array(..)
                | TyKind::Tuple(_)
                | TyKind::RawColumn(_)
                | TyKind::Func(_)
        ) {
            for arg in args {
                self.check_expr(arg);
            }
            let type_name = self.cx.display(resolved);
            // A52-05 (design §20-22 / §87): `T.contains(value)` is the
            // range-proof narrowing form, which is **not implemented**. Say
            // that instead of claiming the method does not exist, so the
            // reader does not look for a typo.
            let range_proof = name.as_ref() == "contains"
                && matches!(self.cx.kind(resolved), TyKind::Int(_) | TyKind::Uint(_));
            if range_proof {
                self.errors.push(
                    Diagnostic::error(
                        "E0302",
                        format!(
                            "`{type_name}.contains(value)` is not available: the range \
                             proof that would narrow `{type_name}` is not implemented"
                        ),
                    )
                    .with_primary(span, "range-proof narrowing is not implemented (design §20-22)")
                    .with_note(Diagnostic::note(
                        "write the cast explicitly (`try_cast`/`cast`) and check the bound by hand until the range proof lands",
                    )),
                );
            } else if let Some(ty) = self.try_ufcs_call(node) {
                return Some(ty);
            } else {
                self.errors.push(
                    Diagnostic::error("E0302", format!("no method `{name}` on type `{type_name}`"))
                        .with_primary(span, "unknown method"),
                );
            }
            return Some(self.cx.error());
        }
        None
    }

    /// Explicit-type-argument construction and calls (`Query<read Position>()`,
    /// `size_of<T>()`, `f<T>(args)`, `Type.member<T>(args)`). Returns `None`
    /// when the callee is not a type reference.
    pub(crate) fn check_call_type_ref(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        span: Span,
        node: NodeId,
    ) -> Option<TyId> {
        let ExprKind::TypeRef(type_ref) = &callee.kind else {
            return None;
        };
        // Phase 22: a reference whose name resolved to a value is an explicit
        // type-argument call (`size_of<T>()`, `f<T>(args)`), not a constructor.
        if let Some(def) = self.res.def_of(type_ref.id) {
            if matches!(self.defs.get(def).kind, DefKind::Fn | DefKind::BuiltinFn) {
                return Some(
                    self.check_explicit_type_ref_call(def, type_ref, args, span, node, callee),
                );
            }
            // Phase 50 P50-I3-R1: a binding def on a multi-segment reference
            // with arguments is a value-receiver call with explicit arguments
            // (`p.cast<u8>()`).
            if matches!(
                self.defs.get(def).kind,
                DefKind::Local | DefKind::Param | DefKind::Static | DefKind::Global
            ) {
                return Some(self.check_value_receiver_type_args(def, type_ref, args, span, node));
            }
            // A type def on a multi-segment reference with arguments is the
            // member form `Type.member<T>(args)` (Phase 22 rev 6).
            if let TypeRefKind::Path { segments } = &type_ref.kind {
                if segments.len() >= 2 {
                    if let Some(segment) = segments.last() {
                        if !segment.args.is_empty() && is_type_def_kind(self.defs.get(def).kind) {
                            let of = self.ty_of_def(def);
                            return Some(self.check_type_member_typed(
                                segment.name.as_ref(),
                                of,
                                &segment.args,
                                args,
                                span,
                                node,
                            ));
                        }
                    }
                }
            }
        }
        let ctor_ty = self.lower_type(type_ref);
        self.types.insert(callee.id, ctor_ty);
        Some(self.check_ctor_with_type(ctor_ty, args, span, node))
    }

    /// Item- and field-handle calls (Phase 55 §2.1/§2.3). A handle in callee
    /// position calls the current member when it is a function, and any other
    /// member in call position is one diagnostic. `None` means the callee is not
    /// a handle, so the ordinary call path continues.
    pub(crate) fn check_call_handle(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        span: Span,
        node: NodeId,
    ) -> Option<TyId> {
        // Phase 55 §2.3 items 5-6: calling an item handle calls the current
        // member, which must be a function (**E5505** otherwise). A non-generic
        // member falls through to the ordinary path, where `check_path` types the
        // handle as that function.
        if let Some(handle) = self.item_handle_of(callee) {
            let Some(context) = self.item_context(handle) else {
                return Some(self.cx.error());
            };
            if context.member.kind != ItemMemberKind::Function {
                self.errors.push(
                    Diagnostic::error(
                        "E5505",
                        format!(
                            "`{}` is not a function, so `{}( )` cannot call it",
                            context.member.name,
                            self.defs.get(handle).name
                        ),
                    )
                    .with_primary(span, "not a function member")
                    .with_note(Diagnostic::note(format!(
                        "the member `{}` is not a function",
                        context.member.name
                    ))),
                );
                return Some(self.cx.error());
            }
            self.reject_trusted_access_call(context.member.def, span);
            if let Some(sig) = self.tables.fn_sigs.get(&context.member.def).cloned() {
                if !sig.generics.is_empty() {
                    return Some(self.check_generic_call(
                        context.member.def,
                        &sig,
                        args,
                        span,
                        node,
                        callee,
                    ));
                }
            }
        }
        // Phase 55 §2.1 item 4: `f.has_attr("name")` on a field handle. Any other
        // member in call position is one diagnostic: the member is not callable
        // (a known member), or it is unknown (E5504, with the P55-06 note for an
        // attribute-argument member). Before this the call fell through the
        // method path and reported E5501 + E5504 + E0304 for one mistake.
        if let ExprKind::Field { base, name, .. } = &callee.kind {
            if let Some(handle) = self.field_handle_of(base) {
                if name.as_ref() == "has_attr" {
                    return Some(self.check_handle_has_attr(handle, args, span, node));
                }
                return Some(self.check_handle_member_call(
                    "field",
                    "`name`, `index`, `Type` and `has_attr(\"\u{2026}\")`",
                    name,
                    callee.span,
                ));
            }
            if self.item_handle_of(base).is_some() {
                return Some(self.check_handle_member_call(
                    "item",
                    "`name`, `IsFunction`, `IsType` and `Type`",
                    name,
                    callee.span,
                ));
            }
        }
        None
    }

    /// The tail of a call: a function value or function item. A bare
    /// function-item callee is a call, not a value use, so it is marked before
    /// `check_expr`; the argument checks (arity, coercion, print's E0313) are
    /// the same for a value callee and a function item.
    pub(crate) fn check_call_function_value(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        span: Span,
    ) -> TyId {
        self.callee_path_ids.insert(callee.id);
        let callee_ty = self.check_expr(callee);
        let resolved = self.cx.resolve(callee_ty);
        match self.cx.kind(resolved).clone() {
            TyKind::Func(sig) => {
                // Phase 40 section 7 rev 9 (E4009): a `@trusted_access` function
                // value may only be called from `trusted` code.
                if let Some(def) = self.res.def_of(callee.id) {
                    self.reject_trusted_access_call(def, span);
                }
                if sig.params.len() != args.len() {
                    self.errors.push(
                        Diagnostic::error(
                            "E0303",
                            format!(
                                "this function takes {} argument(s) but {} were supplied",
                                sig.params.len(),
                                args.len()
                            ),
                        )
                        .with_primary(span, "wrong number of arguments"),
                    );
                }
                // Phase 52 (`unknown`): `print`/`println` format their argument
                // by its own type; the builtin's parameter type is the
                // compiler's `unknown`, so the argument must not be boxed.
                if args.len() == 1
                    && self.res.def_of(callee.id).is_some_and(|def| {
                        let info = self.defs.get(def);
                        info.kind == DefKind::BuiltinFn
                            && matches!(info.name.as_ref(), "print" | "println")
                    })
                {
                    self.no_unknown_box.insert(args[0].id);
                }
                for (index, (arg, param)) in args.iter().zip(sig.params.iter()).enumerate() {
                    let access = sig.param_access.get(index).copied();
                    self.check_arg_coerced(arg, *param, arg.span, access);
                }
                // `print` shares the frozen Phase 07 section 4.8 textual-form
                // surface with template interpolation (section 4.9; Phase 08
                // section 5.12): a value without a textual form is E0313 at type
                // check, not a codegen case.
                if args.len() == 1 {
                    if let Some(def) = self.res.def_of(callee.id) {
                        let is_print = {
                            let info = self.defs.get(def);
                            info.kind == DefKind::BuiltinFn
                                && matches!(info.name.as_ref(), "print" | "println")
                        };
                        if is_print {
                            let t = self
                                .types
                                .get(&args[0].id)
                                .copied()
                                .unwrap_or_else(|| self.cx.unknown());
                            if !self.is_stringable(t, 0) {
                                self.errors.push(
                                    Diagnostic::error(
                                        "E0313",
                                        "this value has no textual form; only strings, \
                                         primitives, and aggregates of stringable values \
                                         can be printed",
                                    )
                                    .with_primary(args[0].span, "not stringable"),
                                );
                            }
                        }
                    }
                }
                sig.ret
            }
            // A rejected component access already explains the bad callee.
            TyKind::Error
                if self
                    .errors
                    .last()
                    .is_some_and(|error| error.code == "E3004") =>
            {
                self.cx.error()
            }
            _ => {
                self.errors.push(
                    Diagnostic::error("E0304", "value is not callable")
                        .with_primary(callee.span, "not a function"),
                );
                self.cx.error()
            }
        }
    }

    /// The special forms at the head of a call: the cancellation checkpoint,
    /// vector builtins, `none(mask)` and an explicit `overload` group. `None`
    /// means the callee is not one of them, so the ordinary call path continues.
    pub(crate) fn check_call_special_forms(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        span: Span,
        node: NodeId,
        explicit: Option<&[TypeRef]>,
    ) -> Option<TyId> {
        // Phase 47 section 35.2: the cancellation checkpoint, recognized by
        // owning module path (a user function named `check` carries no
        // semantics). It lowers to the cancellation marker rather than a call,
        // because what the operation carries is the `CancellationObservable`
        // effect: v1 has no cancellation requester for it to observe, so its
        // runtime work is nothing.
        if let Some(def) = self.res.def_of(callee.id) {
            if Some(def) == self.res.cancellation_check {
                if !args.is_empty() {
                    self.errors.push(
                        Diagnostic::error("E3506", "`cancellation.check()` takes no arguments")
                            .with_primary(span, "wrong number of arguments"),
                    );
                    return Some(self.cx.error());
                }
                self.cancel_checks.insert(node);
                return Some(self.cx.unit());
            }
        }
        // Vector constructor builtins: `vec3(...)`, `ivec3(...)`, ...
        if let ExprKind::Path(_) = &callee.kind {
            if let Some(ty) = self.check_call_vector_builtins(callee, args, span, node, explicit) {
                return Some(ty);
            }
        }
        // `none(mask)` reuse: `none` is the Optional literal as a value, but a
        // call form is the mask test (design section 34).
        if let ExprKind::Path(_) = &callee.kind {
            if let Some(def) = self.res.def_of(callee.id) {
                let d = self.defs.get(def);
                if d.kind == DefKind::BuiltinVariant && d.name.as_ref() == "none" && args.len() == 1
                {
                    let m = self.check_expr(&args[0]);
                    // Phase 31 sections 4/9.5: the call form is the mask test;
                    // its argument must be a `mask<N>`.
                    if !matches!(self.cx.kind(self.cx.resolve(m)), TyKind::Mask(_)) {
                        self.errors.push(
                            Diagnostic::error("E3003", "`none` requires a `mask` value")
                                .with_primary(args[0].span, "not a mask"),
                        );
                    }
                    return Some(self.cx.bool());
                }
            }
        }
        // Explicit overload group call: resolve to a single member by
        // arity/type/specificity (exact > coercion > generic).
        if let ExprKind::Path(_) = &callee.kind {
            if let Some(def) = self.res.def_of(callee.id) {
                if self.defs.get(def).kind == DefKind::OverloadGroup {
                    return Some(self.check_overload_call(def, callee, args, span, node));
                }
            }
        }
        None
    }

    /// The call prefix that runs before the ordinary callee resolution: a
    /// qualified extension call, the `string.clone` intrinsic and a type
    /// receiver (`T.member(args)`). `None` means none of them applies.
    pub(crate) fn check_call_prefix(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        span: Span,
        node: NodeId,
    ) -> Option<TyId> {
        // Phase 48 I2 section 5.8: qualified extension call
        // `Name.method(receiver, ...)` (`module.Name.method(receiver, ...)` is
        // normalized by resolution to a bare extension name). The qualifier
        // names an extension declaration, not a value receiver, and the receiver
        // is the explicit first argument.
        if let ExprKind::Field { base, name, .. } = &callee.kind {
            if let Some(ext_def) = self.extension_qualifier(base) {
                return Some(self.check_qualified_extension_call(ext_def, name, args, span, node));
            }
        }
        // The built-in `string.clone(read self) -> string` (Phase 03 section
        // 5.10): the only duplication of a `string`. The receiver is read, and
        // the result owns new storage. It is an intrinsic on the built-in type,
        // not general method dispatch.
        if let ExprKind::Field { base, name, .. } = &callee.kind {
            if name.as_ref() == "clone" && self.type_receiver_ty(base).is_none() {
                let base_ty = self.check_expr(base);
                if matches!(self.cx.kind(self.cx.resolve(base_ty)), TyKind::Str) {
                    if !args.is_empty() {
                        self.errors.push(
                            Diagnostic::error("E3506", "`clone` takes no arguments")
                                .with_primary(span, "wrong number of arguments"),
                        );
                        return Some(self.cx.error());
                    }
                    return Some(self.cx.str());
                }
            }
        }
        // Type-as-receiver: `T.member(args)` (no `::`).
        if let ExprKind::Field {
            base,
            name,
            name_span,
            ..
        } = &callee.kind
        {
            if let Some(ty) =
                self.check_call_type_receiver(args, span, node, base, name, *name_span)
            {
                return Some(ty);
            }
        }
        None
    }

    /// Instantiates a generic function call, recording the inferred
    /// substitutions for monomorphization.
    pub(crate) fn check_generic_call(
        &mut self,
        def: DefId,
        sig: &FnSig,
        args: &[Expr],
        span: Span,
        node: NodeId,
        callee: &Expr,
    ) -> TyId {
        // Explicit type arguments come from a type-reference callee
        // (`f<T>(args)`, the builtin `size_of<T>()`); a plain path callee infers.
        let explicit: Option<Vec<TypeRef>> = match &callee.kind {
            ExprKind::TypeRef(ty) => match &ty.kind {
                TypeRefKind::Path { segments } => segments
                    .last()
                    .filter(|segment| !segment.args.is_empty())
                    .map(|segment| segment.args.clone()),
                _ => None,
            },
            _ => None,
        };
        let mut map: HashMap<DefId, TyId> = HashMap::new();
        let mut consts: Vec<crate::const_generic::ConstTerm> = Vec::new();
        if let Some(type_args) = explicit.as_deref() {
            // Phase 35 rev 9 (Ã‚Â§5 step 2): with a type pack, the leading non-pack
            // parameters take the leading explicit arguments and the rest form the
            // trailing pack (possibly empty). Without a pack the count is exact.
            let pack_index = sig
                .generics
                .iter()
                .position(|g| self.res.pack_params.contains(g));
            let leading = pack_index.unwrap_or(sig.generics.len());
            let arity_ok = match pack_index {
                Some(_) => type_args.len() >= leading,
                None => type_args.len() == sig.generics.len(),
            };
            if !arity_ok {
                let expected = if pack_index.is_some() {
                    format!("at least {leading}")
                } else {
                    sig.generics.len().to_string()
                };
                self.errors.push(
                    Diagnostic::error(
                        "E3506",
                        format!(
                            "`{name}` takes {expected} type argument(s) but {got} were supplied",
                            name = self.defs.get(def).name,
                            got = type_args.len()
                        ),
                    )
                    .with_primary(span, "wrong number of type arguments"),
                );
            }
            for (generic, type_arg) in sig.generics.iter().take(leading).zip(type_args.iter()) {
                // Phase 54 Ã‚Â§2.2: a const parameter consumes a compile-time value,
                // not a type, so it stays out of the type-variable `map`.
                if self.res.const_params.contains(generic) {
                    consts.push(self.lower_const_arg(type_arg));
                    continue;
                }
                let ty = self.lower_type(type_arg);
                self.types.insert(type_arg.id, ty);
                map.insert(*generic, ty);
            }
            if let Some(pi) = pack_index {
                if let Some(pack_ty) = type_args
                    .get(pi..)
                    .and_then(|rest| self.lower_pack_tail(rest))
                {
                    map.insert(sig.generics[pi], pack_ty);
                }
            }
        }
        // Any generic without an explicit argument is inferred. A const parameter
        // has no type variable to infer.
        for generic in &sig.generics {
            if !self.res.const_params.contains(generic) && !map.contains_key(generic) {
                let fresh = self.fresh_for_generic(*generic);
                map.insert(*generic, fresh);
            }
        }
        // Phase 54 Ã‚Â§2.5 (rev 2): a const parameter is not inferred from the
        // arguments (structural inference needs a parameter type that names
        // it), so an omitted const argument is **E5406** Ã¢â‚¬â€ but only when the
        // explicit list did not already miscount the whole generic list. A
        // partial explicit list such as `f<i32>` for `f<T, const N>` fires the
        // existing **E3506** total-arity rule; E5406 stays silent there so one
        // omission is one diagnostic, not two.
        let const_params: Vec<DefId> = sig
            .generics
            .iter()
            .copied()
            .filter(|g| self.res.const_params.contains(g))
            .collect();
        let arity_already_reported = explicit
            .as_deref()
            .is_some_and(|t| t.len() != sig.generics.len());
        // Surface review A2: a const parameter named by an array length of a parameter type
        // (`[i32; N]`) is inferred from the argument's own array type, as a type parameter is.
        let mut inferred_consts: HashMap<DefId, crate::const_generic::ConstTerm> = HashMap::new();
        if const_params.len() > consts.len() && args.len() == sig.params.len() {
            for (arg, param) in args.iter().zip(sig.params.iter()) {
                let param = self.cx.resolve(*param);
                let TyKind::Array(_, len) = self.cx.kind(param).clone() else {
                    continue;
                };
                let crate::const_generic::ConstTerm::Param(pid) = len else {
                    continue;
                };
                let Some(target) = const_params.iter().skip(consts.len()).find(|g| g.0 == pid)
                else {
                    continue;
                };
                // S16: key the precomputed type on the *value* node, which is the
                // node `check_arg_coerced` looks up (the mark is a wrapper).
                let (_, arg) = split_arg(arg);
                let actual = self.check_expr(arg);
                self.precomputed_arg_types.insert(arg.id, actual);
                let actual = self.cx.resolve(actual);
                if let TyKind::Array(_, term) = self.cx.kind(actual).clone() {
                    if matches!(term, crate::const_generic::ConstTerm::Value(_)) {
                        inferred_consts.insert(*target, term);
                    }
                }
            }
        }
        for generic in const_params.iter().skip(consts.len()) {
            if let Some(term) = inferred_consts.get(generic) {
                consts.push(term.clone());
                continue;
            }
            if !arity_already_reported {
                self.errors.push(
                    Diagnostic::error(
                        "E5406",
                        format!(
                            "the const parameter `{}` must be given explicitly",
                            self.defs.get(*generic).name
                        ),
                    )
                    .with_primary(span, "not provided"),
                );
            }
            consts.push(crate::const_generic::ConstTerm::Value(
                crate::const_generic::ConstValue::Usize(0),
            ));
        }
        // Phase 54 symbolic-const layer 4c: the call's signature substitutes the
        // const parameters too, so a parameter type that names one (`Buf<N>`)
        // matches the concrete argument at the call site.
        let const_map: HashMap<u32, crate::const_generic::ConstTerm> = const_params
            .iter()
            .copied()
            .zip(consts.iter().cloned())
            .map(|(def, term)| (def.0, term))
            .collect();
        let inst_params: Vec<TyId> = sig
            .params
            .iter()
            .map(|t| self.substitute_const(*t, &map, &const_map))
            .collect();
        if inst_params.len() != args.len() {
            self.errors.push(
                Diagnostic::error(
                    "E0303",
                    format!(
                        "this function takes {} argument(s) but {} were supplied",
                        inst_params.len(),
                        args.len()
                    ),
                )
                .with_primary(span, "wrong number of arguments"),
            );
        }
        for (index, (arg, param)) in args.iter().zip(inst_params.iter()).enumerate() {
            let access = sig.param_access.get(index).copied();
            self.check_arg_coerced(arg, *param, arg.span, access);
        }
        // Phase 54 Ã‚Â§2.3 item 5: type and const substitutions are separate lists,
        // so `types` covers the type parameters only and `consts` the const ones.
        let substs: GenericArgs = GenericArgs {
            types: sig
                .generics
                .iter()
                .filter(|g| !self.res.const_params.contains(g))
                .map(|g| self.cx.resolve(map[g]))
                .collect(),
            consts: crate::const_generic::ConstSubsts::new(consts),
        };
        self.call_substs.insert(callee.id, substs.clone());
        // Validate interface bounds (`<T: I>`) against the concrete types,
        // including a parameterized bound's arguments (Phase 50 Ã‚Â§3.4).
        self.check_call_param_bounds(&sig.generics, &map, span);
        // Validate the `where` constraint against the instantiated generics
        // (Phase 42, Layer A).
        self.check_where_clause(def, &map, &const_map, span);
        if !self
            .instances
            .iter()
            .any(|(d, s)| *d == def && s == &substs)
        {
            self.instances.push((def, substs));
        }
        let ret = self.substitute_const(sig.ret, &map, &const_map);
        self.types.insert(node, ret);
        ret
    }

    /// Type-checks a struct/class construction whose type was given explicitly
    /// (`Query<read Position>()`).
    pub(crate) fn check_ctor_with_type(
        &mut self,
        ty: TyId,
        args: &[Expr],
        span: Span,
        node: NodeId,
    ) -> TyId {
        let resolved = self.cx.resolve(ty);
        // `TypeSet<A, B, Ã¢â‚¬Â¦>()` carries its pack at compile time and takes no
        // value arguments (Phase 41).
        if let TyKind::TypeSet(_) = self.cx.kind(resolved).clone() {
            if !args.is_empty() {
                self.errors.push(
                    Diagnostic::error("E0303", "`TypeSet<Ã¢â‚¬Â¦>()` takes no arguments")
                        .with_primary(span, "wrong number of arguments"),
                );
                return self.cx.error();
            }
            self.types.insert(node, resolved);
            return resolved;
        }
        let (def, substs, is_class) = match self.cx.kind(resolved).clone() {
            TyKind::Struct(d, s) => (d, s, false),
            TyKind::Class(d, s) => (d, s, true),
            TyKind::Vector(elem, lanes) => {
                self.check_vector_components(elem, lanes, args, span);
                self.types.insert(node, resolved);
                return resolved;
            }
            TyKind::Simd(elem, lanes) => {
                self.check_explicit_lane_ctor((elem, lanes), args, span, node, resolved);
                return resolved;
            }
            TyKind::Matrix(elem, rows, cols) => {
                self.check_matrix_ctor(elem, rows, cols, args, span);
                self.types.insert(node, resolved);
                return resolved;
            }
            _ => {
                self.errors.push(
                    Diagnostic::error(
                        "E0302",
                        "explicit type arguments on a constructor require a struct or class",
                    )
                    .with_primary(span, "not a struct or class"),
                );
                return self.cx.error();
            }
        };
        // Phase 40 Ã‚Â§7 rev 9 (E4009): a `@trusted_access` struct is
        // trusted-only to construct outside its defining module.
        self.reject_trusted_access_construction(def, span);
        let fields = if is_class {
            self.tables
                .class_layout
                .get(&def)
                .map(|layout| {
                    layout
                        .iter()
                        .map(|f| (f.name.clone(), f.def, f.ty))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        } else {
            self.tables
                .struct_fields
                .get(&def)
                .cloned()
                .unwrap_or_default()
        };
        if fields.len() != args.len() {
            self.errors.push(
                Diagnostic::error(
                    "E0303",
                    format!(
                        "this constructor takes {} field(s) but {} were supplied",
                        fields.len(),
                        args.len()
                    ),
                )
                .with_primary(span, "wrong number of arguments"),
            );
        }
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
        // Phase 54 symbolic-const layer 4b: a field type that names a const
        // parameter (`data: [i32; N]`) substitutes to its concrete instantiation,
        // so the constructor's argument coercion sees the fixed array.
        let const_map: HashMap<u32, crate::const_generic::ConstTerm> = generics
            .iter()
            .filter(|g| self.tables.const_param_defs.contains(*g))
            .cloned()
            .zip(substs.consts.iter().cloned())
            .map(|(def, term)| (def.0, term))
            .collect();
        let mut carries = false;
        for (arg, (_, _, fty)) in args.iter().zip(fields.iter()) {
            let at = self.check_expr(arg);
            let inst = self.substitute_const(*fty, &map, &const_map);
            self.expect_coerce_value(arg, at, inst, arg.span);
            // Phase 27 rev 8: a constructor field that receives a frame-backed
            // interface value (a struct implementer coerced to the field's
            // interface type, or a value that already carries one) makes the
            // constructed aggregate carry frame-`data`, so returning the
            // aggregate is E2511.
            if self.value_is_frame_backed(arg) || self.coerce_is_struct_backed(at, inst) {
                carries = true;
            }
            // Phase 40 P40.4.10: a constructor field owns its value, so a live
            // `@fixed_address` place is moved into the new aggregate.
            self.reject_fixed_address_move(arg, at);
            // Phase 54 Ã‚Â§2.7 item 2 / rev 5: a constructor field owns its value
            // (covers both the positional form and the named struct literal).
            self.reject_consuming_element_move(arg, arg.span);
        }
        if carries {
            self.struct_data_literals.insert(node);
        }
        self.record_struct_instance(def, resolved);
        self.types.insert(node, resolved);
        resolved
    }

    /// Generic **method** call (`x.m<U>(args)`), Phase 48. Mirrors
    /// `check_generic_call` but the receiver is `sig.params[0]` and is coerced
    /// first; method generics are inferred from the remaining arguments. The
    /// receiver type/span are bundled (`(TyId, Span)`) to stay within the
    /// 7-parameter lint limit without a suppression.
    pub(crate) fn check_generic_method_call(
        &mut self,
        def: DefId,
        sig: &FnSig,
        recv: (TyId, Span),
        args: &[Expr],
        span: Span,
        node: NodeId,
    ) -> TyId {
        let mut map: HashMap<DefId, TyId> = HashMap::new();
        // Phase 50 I4: a method of `Wrap<T> implements I<T>` is generic over the
        // receiver's declaration parameters as well as its own; those precede
        // its own generics in the instance substitution order (mirroring HIR).
        // A generic class body's method already lists the class's parameters in
        // its own generics (Phase 22 C2); binding them again would duplicate them.
        let decl_params: Vec<DefId> = self
            .impl_receiver_params_of(recv.0)
            .into_iter()
            .filter(|p| !sig.generics.contains(p))
            .collect();
        let view = self.method_receiver_view(recv.0, def);
        let receiver_map = self.decl_param_map(view);
        let mut const_map = self.decl_const_map(view);
        let mut decl_substs: Vec<TyId> = Vec::new();
        let mut decl_complete = true;
        for param in &decl_params {
            match receiver_map.get(param).copied() {
                Some(arg) => {
                    let arg = self.cx.resolve(arg);
                    map.insert(*param, arg);
                    decl_substs.push(arg);
                }
                None => {
                    decl_complete = false;
                    break;
                }
            }
        }
        for generic in &sig.generics {
            if self.tables.const_param_defs.contains(generic) {
                if let std::collections::hash_map::Entry::Vacant(entry) = const_map.entry(generic.0)
                {
                    self.errors.push(
                        Diagnostic::error(
                            "E5406",
                            format!(
                                "the const parameter `{}` must be given explicitly",
                                self.defs.get(*generic).name
                            ),
                        )
                        .with_primary(span, "not provided"),
                    );
                    entry.insert(crate::const_generic::ConstTerm::Value(
                        crate::const_generic::ConstValue::Usize(0),
                    ));
                }
            } else {
                let var = receiver_map
                    .get(generic)
                    .copied()
                    .unwrap_or_else(|| self.fresh_for_generic(*generic));
                map.insert(*generic, var);
            }
        }
        // Receiver first (Phase 48 Ã‚Â§5.3 step 3-4).
        let recv_param = sig
            .params
            .first()
            .map(|p| self.substitute_const(*p, &map, &const_map))
            .unwrap_or_else(|| self.cx.unit());
        self.expect_coerce(recv.0, recv_param, recv.1);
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
            self.check_arg_coerced(arg, *param, arg.span, access);
        }
        let mut substs: Vec<TyId> = decl_substs;
        substs.extend(
            sig.generics
                .iter()
                .filter(|g| !self.tables.const_param_defs.contains(g))
                .map(|g| self.cx.resolve(map[g])),
        );
        let consts = crate::const_generic::ConstSubsts::new(
            sig.generics
                .iter()
                .filter(|g| self.tables.const_param_defs.contains(g))
                .map(|g| const_map[&g.0].clone())
                .collect(),
        );
        let substs = GenericArgs {
            types: substs,
            consts,
        };
        if decl_complete {
            self.call_substs.insert(node, substs.clone());
        }
        self.check_call_param_bounds(&sig.generics, &map, span);
        // A method-level `where` failure is E4804 for every receiver kind (A48-07).
        self.check_method_where_clause(def, &map, &const_map, span);
        if decl_complete
            && !self
                .instances
                .iter()
                .any(|(d, s)| *d == def && s == &substs)
        {
            self.instances.push((def, substs));
        }
        self.method_calls.insert(node, def);
        self.method_use_spans.insert(node, span);
        let ret = self.substitute_const(sig.ret, &map, &const_map);
        self.types.insert(node, ret);
        ret
    }
}
