//! The larger statement forms, extracted from `check_stmt` (CR-ty-14).
//!
//! Each method is one arm of `check_stmt`, moved verbatim; it re-destructures its statement and
//! returns without effect for any other kind.

use super::*;

impl<'a> Checker<'a> {
    /// A `let`/`const` binding (Phases 03, 45 and 47).
    ///
    /// One arm of `check_stmt`, moved verbatim (CR-ty-14).
    pub(crate) fn check_let_stmt(&mut self, stmt: &Stmt) {
        let StmtKind::Let {
            placeholder_name: name,
            name_span,
            ty,
            init,
            attributes,
            pat,
            parallel,
            storage,
            access,
            is_const,
            ..
        } = &stmt.kind
        else {
            return;
        };
        let annotated = ty.as_ref().map(|t| self.lower_type(t));
        if let (Some(e), Some(expected)) = (init.as_ref(), annotated) {
            self.seed_closure_params(e, expected);
        }
        // Phase 41 rev 13 (BLK-3 slice 1): a `let write` initializer that is a call
        // may produce a place (`place(p)` or a `-> write T` call); no other
        // position may.
        if matches!(access, Some(Access::Write)) {
            if let Some(e) = init.as_ref() {
                if matches!(e.kind, ExprKind::Call { .. } | ExprKind::Await(_)) {
                    self.place_allowed.insert(e.id);
                }
            }
        }
        let init_ty = init.as_ref().map(|e| self.check_expr(e));
        let read_alias = init.as_ref().is_some_and(|e| self.expr_is_read_alias(e));
        if matches!(access, Some(Access::Write)) {
            if let Some(init) = init {
                self.reject_trusted_access_place_write(init);
            }
        }
        // E4110 (Phase 41 rev 9, BLK-3): remember a local bound to a
        // `-> write T` result so a later store through it is refused.
        if let (Some(e), Some(def)) = (init, self.res.def_of(stmt.id)) {
            let mut read_paths = self.expr_read_alias_paths(e, false);
            read_paths.sort();
            read_paths.dedup();
            if !read_alias && !read_paths.is_empty() {
                self.read_alias_components.insert(def, read_paths);
            }
            if matches!(access, None | Some(Access::Write)) && self.is_write_return_call(e) {
                self.write_return_locals.insert(def);
            }
            // Phase 41 rev 12 (P41.3.7): a binding of a view keeps the view's
            // non-ownership, so a later store of it into an owning place or a
            // `return` of it as an owned value is refused (E2510).
            let contains_view = self.expr_contains_view(e);
            if contains_view {
                self.view_return_locals.insert(def);
            }
            if read_alias {
                self.read_bindings.insert(def);
                self.explicit_read_bindings.insert(def);
                if matches!(access, Some(Access::Write)) {
                    self.errors.push(
                        Diagnostic::error("E1001", "cannot turn a read view into a write access")
                            .with_primary(e.span, "this result is read-only"),
                    );
                }
            }
            // C2: `let move` promises an ownership transfer, but a view owns
            // nothing, so the mark is a silent no-op instead of consuming the
            // owner. Refuse it (the binding still works as `let`/`let read`).
            if matches!(access, Some(Access::Move)) && contains_view {
                self.errors.push(
                    Diagnostic::error(
                        "E2510",
                        "a view owns nothing: `let move` would transfer no ownership",
                    )
                    .with_primary(e.span, "this value is a view")
                    .with_note(Diagnostic::note(
                        "bind it with `let`/`let read`, or use it in place; `move` is for owned values",
                    )),
                );
            }
        }
        // Phase 40 P40.4.10: an owning `let` (`let m = n`, or
        // `let move m = n`) consumes a live `@fixed_address` place;
        // `read`/`write` bindings borrow it and stay accepted.
        if !matches!(access, Some(ast::Access::Read) | Some(ast::Access::Write)) {
            if let (Some(e), Some(t)) = (init, init_ty) {
                self.reject_fixed_address_move(e, t);
            }
        }
        // Phase 54 §2.7 item 2 / rev 5: a `let` that owns its result
        // (`let s = a[i]`) consumes; a `read`/`write` binding borrows.
        if let Some(e) = init {
            // Phase 54 §2.7 item 2 (rev 7): a consuming use of a non-`Copyable`
            // element through an index is refused whatever the index, so
            // `let move s = a[K]` is E5408 too; only `read`/`write` borrow.
            if !matches!(access, Some(ast::Access::Read) | Some(ast::Access::Write)) {
                self.reject_consuming_element_move(e, e.span);
            }
        }
        let ty = match (annotated, init_ty) {
            (Some(a), Some(i)) => {
                match init {
                    Some(e) => {
                        // Phase 54 §2.6 item 1: an array literal against an
                        // `[T; N]` target is retyped to that fixed array.
                        let i = self.retarget_array_literal(e, i, a);
                        if matches!(self.cx.kind(self.cx.resolve(a)), TyKind::Slice(_))
                            && self.expr_carries_literal_loan(e)
                        {
                            self.reject_literal_loan_escape(e, "a `let` binding");
                        }
                        if !self.coerce_string_to_owned(e, i, a) {
                            self.expect_coerce_value(e, i, a, stmt.span);
                        }
                        let target = self.res.def_of(stmt.id);
                        self.track_struct_data_assign(target, e, i, a);
                    }
                    None => self.expect_coerce(i, a, stmt.span),
                }
                a
            }
            (Some(a), None) => a,
            (None, Some(i)) => {
                // Unannotated `let` still transfers struct-`data`
                // tracking (`let ys = xs`), so the chain cannot launder
                // a tracked slice past the return check.
                if let Some(e) = init {
                    let target = self.res.def_of(stmt.id);
                    self.track_struct_data_assign(target, e, i, i);
                    if matches!(self.cx.kind(self.cx.resolve(i)), TyKind::Slice(_))
                        && self.expr_carries_literal_loan(e)
                    {
                        self.reject_literal_loan_escape(e, "a `let` binding");
                    }
                }
                // Phase-03 §4/§6 (CR-ty-10): an unannotated binding
                // cannot stay open once checking ends. Deferred to
                // `finish`, because a later use may still bind it.
                self.open_lets.push((name.clone(), stmt.span, i));
                i
            }
            (None, None) => {
                self.errors.push(
                    Diagnostic::error("E0306", format!("cannot infer the type of `{name}`"))
                        .with_primary(stmt.span, "add a type annotation"),
                );
                self.cx.error()
            }
        };
        // Phase 49 §2.4: an owning `let` of an `@opaque` record is by-value
        // storage (E4908); a `read`/`write` binding borrows and stays accepted.
        if !matches!(access, Some(ast::Access::Read) | Some(ast::Access::Write)) {
            self.reject_opaque_by_value(ty, stmt.span);
        }
        // Phase 47 §21 (increment E): `let local` / `let reduce … with op`.
        if let Some(parallel) = parallel {
            self.check_parallel_let(stmt, parallel, ty, name, *name_span);
        }
        // Phase 49 §2.7 / E4915 (move half): `let move x = GLOBAL` is
        // rejected here; `let x = move(GLOBAL)` is rejected by the
        // `move` expression itself (`reject_foreign_global_move`).
        // A plain read/copy of the global's value remains allowed.
        if let (Some(Access::Move), Some(init)) = (access, init) {
            if !matches!(init.kind, ExprKind::Move(_)) {
                self.reject_foreign_global_move(init);
            }
        }
        // Phase 45 increment 4: a `let` with no initializer or an
        // `undefined` initializer begins `Uninitialized`; the name
        // span marks the binding as a definite-initialization
        // participant for `analyses::mir_init` (E4505).
        if pat.is_none() {
            let uninit = init
                .as_ref()
                .map(|e| self.is_undefined_value(e))
                .unwrap_or(true);
            if uninit {
                self.tables.uninit_let_spans.insert(*name_span);
                if annotated.is_none() && init.is_some() {
                    self.untyped_undefined.push((name.clone(), ty, *name_span));
                }
            }
        }
        if *is_const {
            self.check_local_const(name, init.as_ref(), ty, stmt);
        }
        if matches!(storage, Some(StorageIntent::Static)) {
            if pat.is_some() {
                self.errors.push(
                    Diagnostic::error("E4510", "a local static cannot use a destructuring pattern")
                        .with_primary(stmt.span, "invalid local static"),
                );
            } else {
                self.check_local_static(name, init.as_ref(), ty, attributes, stmt);
            }
        }
        if let Some(pat) = pat {
            self.refinements.push(HashMap::new());
            self.check_pattern(pat, ty, true, init.as_ref(), false);
            self.refinements.pop();
        } else if let Some(def) = self.res.def_of(stmt.id) {
            self.local_types.insert(def, ty);
            if init
                .as_ref()
                .is_some_and(|e| self.statically_zero_address(e))
            {
                self.zero_value_locals.insert(def);
            }
            // Phase 24 rev 4 (G08): record declared binding access
            // for overload access-compatibility filtering.
            self.tables.binding_access.insert(
                def,
                if read_alias {
                    Some(Access::Read)
                } else {
                    *access
                },
            );
            if *access == Some(Access::Read) {
                self.read_bindings.insert(def);
                self.explicit_read_bindings.insert(def);
            }
            if storage.is_none()
                && access.is_none()
                && !matches!(
                    self.cx.kind(self.cx.resolve(ty)),
                    TyKind::Class(..) | TyKind::Infer(..) | TyKind::Unknown
                )
            {
                self.stack_locals.insert(def);
            }
            if init.as_ref().is_some_and(|e| self.is_stack_address(e)) {
                self.stack_address_locals.insert(def);
            }
            if let Some(align) = self.validate_let_attrs(attributes, *storage) {
                self.local_align.insert(def, align);
            }
        }
        self.types.insert(stmt.id, ty);
    }

    /// A `for ... of/in` loop (Phases 13 and 47).
    ///
    /// One arm of `check_stmt`, moved verbatim (CR-ty-14).
    pub(crate) fn check_for_stmt(&mut self, stmt: &Stmt) {
        let StmtKind::For {
            access,
            binding,
            kind,
            iter,
            body,
            pat,
            ..
        } = &stmt.kind
        else {
            return;
        };
        let iter_ty = self.check_expr(iter);
        if matches!(access, Some(Access::Write)) {
            self.reject_write_of_read_binding(Some(Access::Write), iter);
        }
        let resolved = self.cx.resolve(iter_ty);
        // Phase 50 §3.3/§9.2: `..end`/`..=end`/`..` are **bound
        // descriptors** (`RangeTo`/`RangeToInclusive`/`RangeFull`), not
        // iterable on their own; a `for` over one is **E2401**, never an
        // implicit start. `start..` (`RangeFrom`) and the bounded
        // `start..end`/`start..=end` remain iterable. The rule reads the
        // **type**, so a descriptor held in a binding is rejected too (a
        // syntax-only test let `let t = ..3; for i in t` iterate from an
        // implicit 0).
        let bound_descriptor = matches!(
            self.cx.kind(resolved).clone(),
            TyKind::RangeTo(_, _) | TyKind::RangeFull
        );
        // A still-unresolved literal (`for j of 5`) is an integer
        // inference variable, not a generic type variable: it will
        // become a scalar and is not iterable. A genuine type variable
        // stays on the lenient generic path.
        let builtin = !bound_descriptor
            && match self.cx.kind(resolved) {
                TyKind::Array(_, _)
                | TyKind::Slice(_)
                | TyKind::OwnedSlice(_)
                | TyKind::Range(_, _)
                | TyKind::RangeTo(_, _)
                | TyKind::RangeFrom(_)
                | TyKind::Unknown
                | TyKind::Error => true,
                TyKind::Infer(v) => !(self.cx.is_int_var(*v) || self.cx.is_float_var(*v)),
                _ => false,
            };
        // Phase 13 §5.2/§7 (A13-01): `for write` requires a genuinely
        // mutable element place; a range produces its elements and has
        // none, so `for write` over one is **E1301**, never a silent
        // no-op. (A builtin array/slice is writable; a `read` collection
        // is refused by the access analysis.)
        if matches!(access, Some(Access::Write))
            && matches!(
                self.cx.kind(resolved),
                TyKind::Range(_, _) | TyKind::RangeFrom(_)
            )
        {
            self.errors.push(
                Diagnostic::error(
                    "E1301",
                    "`for write` requires a mutable element place; a range has none",
                )
                .with_primary(iter.span, "not writable"),
            );
        }
        let binding_ty = if bound_descriptor {
            self.errors.push(
                Diagnostic::error(
                    "E2401",
                    "a range bound descriptor (`..end`/`..=end`/`..`) is not iterable",
                )
                .with_primary(iter.span, "not iterable")
                .with_note(Diagnostic::note(
                    "`RangeTo`/`RangeToInclusive`/`RangeFull` are bound descriptors \
                     used for index/slice bounds; they are not iterable and never \
                     imply a start (Phase 50 §3.3)",
                )),
            );
            self.cx.error()
        } else {
            match kind {
                ast::ForKind::In => {
                    if builtin {
                        self.cx.i32_id()
                    } else if let Some(len) = self.index_protocol(iter_ty) {
                        self.for_index_protocols.insert(stmt.id, len);
                        self.method_use_spans.insert(stmt.id, stmt.span);
                        self.cx.i32_id()
                    } else {
                        self.errors.push(
                            Diagnostic::error(
                                "E2401",
                                "this value is not iterable (`for...in` requires an array, slice, or a type with a `len` method)",
                            )
                            .with_primary(iter.span, "not iterable"),
                        );
                        self.cx.error()
                    }
                }
                ast::ForKind::Of => {
                    if builtin {
                        self.element_type(iter_ty)
                    } else if matches!(access, Some(Access::Write)) {
                        // Phase 24 rev 27 (BLK-3 slice 2): `for write` over a custom
                        // iterable needs the mutable iteration protocol - the iterator
                        // carries `has_next` and a place-returning `next` (or the
                        // collection's `iter_mut` returns one).
                        match self.mut_iter_protocol(iter_ty) {
                            MutLookup::Found(proto) => {
                                let elem = proto.elem;
                                if pat.is_some() {
                                    self.errors.push(
                                        Diagnostic::error(
                                            "E2402",
                                            "`for write` over the mutable iteration protocol takes a simple binding",
                                        )
                                        .with_primary(iter.span, "a destructuring pattern over a place")
                                        .with_note(Diagnostic::note(
                                            "the element is a place; destructuring one is not defined yet (Phase 24 §5.6.3)",
                                        )),
                                    );
                                }
                                self.for_mut_protocols.insert(stmt.id, proto);
                                self.method_use_spans.insert(stmt.id, stmt.span);
                                elem
                            }
                            MutLookup::Malformed(reason) => {
                                self.errors.push(
                                    Diagnostic::error(
                                        "E2402",
                                        "`for write` needs a well-formed mutable iteration protocol",
                                    )
                                    .with_primary(iter.span, "malformed protocol")
                                    .with_note(Diagnostic::note(reason)),
                                );
                                self.cx.error()
                            }
                            MutLookup::NotFound => {
                                if self.iter_protocol(iter_ty).is_some() {
                                    self.errors.push(
                                        Diagnostic::error(
                                            "E2402",
                                            "`for write` requires the mutable iteration protocol",
                                        )
                                        .with_primary(iter.span, "no mutable iteration protocol")
                                        .with_note(Diagnostic::note(
                                            "a custom `next` iterator yields its element by value; give the iterator `has_next(read self): bool` and `next(write self): write E`, or give the collection `iter_mut(write self)` (Phase 24 §5.6.3)",
                                        )),
                                    );
                                    self.cx.error()
                                } else {
                                    self.errors.push(
                                        Diagnostic::error(
                                            "E2401",
                                            "this value is not iterable (`for write` requires an array, slice, or a type with the mutable iteration protocol)",
                                        )
                                        .with_primary(iter.span, "not iterable"),
                                    );
                                    self.cx.error()
                                }
                            }
                        }
                    } else if let Some(proto) = self.iter_protocol(iter_ty) {
                        let elem = proto.elem;
                        self.for_protocols.insert(stmt.id, proto);
                        self.method_use_spans.insert(stmt.id, stmt.span);
                        elem
                    } else {
                        let mut diag = Diagnostic::error(
                            "E2401",
                            "this value is not iterable (`for...of` requires an array, slice, range, a type with a `next` method, or a collection with an `iter` method whose result has `next`)",
                        )
                        .with_primary(iter.span, "not iterable");
                        if matches!(self.mut_iter_protocol(iter_ty), MutLookup::Found(_)) {
                            diag = diag.with_note(Diagnostic::note(
                                "this iterator has the mutable iteration protocol (a place-returning `next`); iterate it with `for write`",
                            ));
                        }
                        self.errors.push(diag);
                        self.cx.error()
                    }
                }
            }
        };
        // Phase 56 rev 16 (LSP F13): the element/index type at the `for`
        // statement node, so an editor can show the binding's type.
        self.types.insert(stmt.id, binding_ty);
        self.refinements.push(HashMap::new());
        if let Some(pat) = pat {
            // The iterated collection is the provenance for
            // destructured element bindings (positional threading
            // only applies to tuple literals; otherwise the Binding
            // type gate keeps scalar leaves clean).
            if access.unwrap_or(Access::Read) == Access::Read {
                self.check_pattern_read(pat, binding_ty, true, Some(iter), false);
            } else {
                self.check_pattern(pat, binding_ty, true, Some(iter), false);
            }
        } else if let Some(def) = self.res.def_of(stmt.id) {
            self.local_types.insert(def, binding_ty);
            // Phase 24 rev 7 (G08): a non-pattern `for` element/index
            // binding carries the loop's declared access, defaulting
            // to `read`. Phase 13 rev 1 §5.2 ("default element access
            // is read-only") and §11.2 ("default loop access is `read`
            // and never consumes") freeze the default; the AST
            // `Access` doc comment and HIR `lower_for*` resolve a
            // missing access the same way. Without this entry the
            // type table treated the element as an owning binding, so
            // a `write self`/`move self` method call through it
            // escaped E2803. `for write` records `write`.
            self.tables
                .binding_access
                .insert(def, Some((*access).unwrap_or(Access::Read)));
            if access.unwrap_or(Access::Read) == Access::Read {
                self.read_bindings.insert(def);
            }
            if *access == Some(Access::Read) {
                self.explicit_read_bindings.insert(def);
            }
            // Phase 27 rev 3 fix: an element binding drawn from a
            // struct-data-carrying collection is tracked, so
            // returning it (or a slice built from it) is E0301.
            // Index bindings (`for...in`) are integers and never
            // match the type gate.
            if self.ty_may_carry_struct_data(binding_ty) && self.value_carries_struct_data(iter) {
                self.struct_data_locals.insert(def);
            }
            let _ = binding;
        }
        self.check_loop_body(body);
        self.refinements.pop();
    }

    /// A structural `for type` iteration (Phase 35).
    ///
    /// One arm of `check_stmt`, moved verbatim (CR-ty-14).
    pub(crate) fn check_for_type_stmt(&mut self, stmt: &Stmt) {
        let StmtKind::ForType {
            name_id,
            types,
            domain,
            body,
            ..
        } = &stmt.kind
        else {
            return;
        };
        if *domain == ForDomain::Pack {
            if let Some(ty_ref) = types.first() {
                let pack_ty = self.lower_type(ty_ref);
                self.types.insert(ty_ref.id, pack_ty);
                let is_pack_param = self
                    .res
                    .def_of(ty_ref.id)
                    .map(|d| self.res.pack_params.contains(&d))
                    .unwrap_or(false);
                if !is_pack_param {
                    self.errors.push(
                        Diagnostic::error(
                            "E3501",
                            "`for type` over a pack requires a type-pack parameter",
                        )
                        .with_primary(ty_ref.span, "not a type pack"),
                    );
                }
            }
        } else {
            const LIMIT: usize = 256;
            if types.len() > LIMIT {
                self.errors.push(
                    Diagnostic::error(
                        "E3505",
                        format!(
                            "`for type` iterates over {} types (limit {LIMIT})",
                            types.len()
                        ),
                    )
                    .with_primary(stmt.span, "too many types"),
                );
            }
            for ty_ref in types {
                let ty = self.lower_type(ty_ref);
                self.types.insert(ty_ref.id, ty);
            }
            match domain {
                // `T.Fields` requires a struct/class/type parameter whose
                // fields exist at monomorphization (Phase 42).
                ForDomain::Fields => {
                    if let Some(ty_ref) = types.first() {
                        let lowered = self.lower_type(ty_ref);
                        let base = self.cx.resolve(lowered);
                        let ok = matches!(
                            self.cx.kind(base),
                            TyKind::Struct(_, _) | TyKind::Class(_, _) | TyKind::Param(_)
                        );
                        if !ok {
                            self.errors.push(
                                Diagnostic::error(
                                    "E3501",
                                    "`T.Fields` requires a struct, class, or type \
                                     parameter",
                                )
                                .with_primary(ty_ref.span, "no fields"),
                            );
                        }
                    }
                }
                // `T.Interfaces` / `T.GenericArguments` require a
                // struct/class/enum (or a type parameter resolved at
                // monomorphization).
                ForDomain::Interfaces | ForDomain::GenericArguments => {
                    if let Some(ty_ref) = types.first() {
                        let lowered = self.lower_type(ty_ref);
                        let base = self.cx.resolve(lowered);
                        let ok = matches!(
                            self.cx.kind(base),
                            TyKind::Struct(_, _)
                                | TyKind::Class(_, _)
                                | TyKind::Enum(_, _)
                                | TyKind::Param(_)
                        );
                        if !ok {
                            let (prop, what) = if *domain == ForDomain::Interfaces {
                                ("Interfaces", "no interfaces")
                            } else {
                                ("GenericArguments", "no generic arguments")
                            };
                            self.errors.push(
                                Diagnostic::error(
                                    "E3501",
                                    format!(
                                        "`T.{prop}` requires a struct, class, enum, or \
                                         type parameter"
                                    ),
                                )
                                .with_primary(ty_ref.span, what),
                            );
                        }
                    }
                }
                // `T.Elements` requires a tuple (or a type parameter
                // resolved at monomorphization).
                ForDomain::Elements => {
                    if let Some(ty_ref) = types.first() {
                        let lowered = self.lower_type(ty_ref);
                        let base = self.cx.resolve(lowered);
                        let ok = matches!(
                            self.cx.kind(base),
                            TyKind::Tuple(_) | TyKind::PackTuple { .. } | TyKind::Param(_)
                        );
                        if !ok {
                            self.errors.push(
                                Diagnostic::error(
                                    "E3501",
                                    "`T.Elements` requires a tuple type or a type \
                                     parameter",
                                )
                                .with_primary(ty_ref.span, "no elements"),
                            );
                        } else if let TyKind::Tuple(elems) = self.cx.kind(base) {
                            if elems.len() > LIMIT {
                                let count = elems.len();
                                self.errors.push(
                                    Diagnostic::error(
                                        "E3505",
                                        format!(
                                            "`for type` iterates over {count} types (limit \
                                             {LIMIT})"
                                        ),
                                    )
                                    .with_primary(stmt.span, "too many types"),
                                );
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if comptime_body_has_jump(body) {
            self.errors.push(
                Diagnostic::error(
                    "E3504",
                    "`break`/`continue` are not allowed in a `for type` body",
                )
                .with_primary(stmt.span, "unsupported control flow"),
            );
        }
        let _ = name_id;
        self.refinements.push(HashMap::new());
        // The comptime body is a loop context for **E0312**, so a
        // `break`/`continue` there is reported once, as **E3504** (the
        // specific diagnostic above), not also as "outside a loop".
        self.check_loop_body(body);
        self.refinements.pop();
    }

    /// `for field f of T.Fields` (phase 55 §2.1).
    ///
    /// The domain must be a struct or a class (**E3501**); a bare type parameter
    /// is deferred and is **E3504** (P55-11); more than 256 fields is **E3505**
    /// (item 10). The body is checked once per field, with that field's handle in
    /// scope, and its node types are retained per field path because a node's type
    /// can differ per field (item 7).
    pub(crate) fn check_for_field_stmt(&mut self, stmt: &Stmt) {
        let StmtKind::ForField {
            name_id, body, of, ..
        } = &stmt.kind
        else {
            return;
        };
        let domain = self.lower_type(of);
        if matches!(
            self.cx.kind(self.cx.resolve(domain)),
            TyKind::Param(_) | TyKind::Infer(_)
        ) {
            // Phase 55 rev 9 (§2.1 item 7, P55-11): the field is only known per
            // instantiation, so the body is not checked here - the item pass has
            // no field - and `finish` checks it once per instantiation, which is
            // what HIR then lowers (see `check_deferred_field_loops`).
            let Some(handle) = self.res.def_of(*name_id) else {
                return;
            };
            if comptime_body_has_jump(body) {
                self.errors.push(
                    Diagnostic::error(
                        "E3504",
                        "`break`/`continue` are not allowed in a `for field` body",
                    )
                    .with_primary(stmt.span, "unsupported control flow"),
                );
            }
            if let Some(fn_def) = self.current_callable {
                self.deferred_field_loops.push(DeferredFieldLoop {
                    fn_def,
                    stmt: stmt.clone(),
                    handle,
                    domain,
                    enclosing_path: self.field_path.clone(),
                    refinements: self.refinements.clone(),
                    reducers: self.reducers.clone(),
                    parallel_scopes: self.parallel_scopes.clone(),
                    join_ok: self.join_ok,
                    trusted_depth: self.trusted_depth,
                });
            }
            return;
        }
        if !matches!(
            self.cx.kind(self.cx.resolve(domain)),
            TyKind::Struct(..) | TyKind::Class(..)
        ) {
            self.errors.push(
                Diagnostic::error("E3501", "`for field` requires a struct or a class domain")
                    .with_primary(of.span, "no fields"),
            );
            return;
        }
        let fields = type_field_infos(&self.cx, &self.tables, &self.struct_instances, domain);
        const LIMIT: usize = 256;
        if fields.len() > LIMIT {
            self.errors.push(
                Diagnostic::error(
                    "E3505",
                    format!(
                        "`for field` iterates over {} fields (limit {LIMIT})",
                        fields.len()
                    ),
                )
                .with_primary(stmt.span, "too many fields"),
            );
        }
        if comptime_body_has_jump(body) {
            self.errors.push(
                Diagnostic::error(
                    "E3504",
                    "`break`/`continue` are not allowed in a `for field` body",
                )
                .with_primary(stmt.span, "unsupported control flow"),
            );
        }
        let Some(handle) = self.res.def_of(*name_id) else {
            return;
        };
        // Item 7: a diagnostic produced in one iteration names that field. An
        // error that does not depend on the field is identical in every
        // iteration, so only its first report is kept (limitation L7).
        let mut reported: HashSet<(String, Span, String)> = HashSet::new();
        for (index, field) in fields.into_iter().enumerate() {
            let first = self.errors.len();
            self.types.begin_field();
            // The loop's own node is part of the path, so two sequential loops do
            // not share a key (phase 55 §2.1 item 7).
            self.field_path.push(FieldStep::Field {
                loop_node: stmt.id,
                index: index as u16,
            });
            self.fields.push(FieldContext {
                handle,
                domain,
                field: FieldInfo {
                    def: field.def,
                    index: index as u16,
                    name: field.name.clone(),
                    ty: field.ty,
                    attrs: field.attrs,
                },
            });
            self.refinements.push(HashMap::new());
            // A structural body is a loop context for **E0312**: a jump is
            // reported once, as E3504 above.
            self.check_loop_body(body);
            self.refinements.pop();
            self.fields.pop();
            let path: FieldPath = self.field_path.clone();
            self.field_path.pop();
            self.types.end_field(path);
            let produced: Vec<Diagnostic> = self.errors.split_off(first);
            for mut diagnostic in produced {
                let span = diagnostic
                    .labels
                    .first()
                    .map(|label| label.span)
                    .unwrap_or(stmt.span);
                let key = (diagnostic.code.clone(), span, diagnostic.message.clone());
                if !reported.insert(key) {
                    continue;
                }
                diagnostic
                    .children
                    .push(Diagnostic::note(format!("in field `{}`", field.name)));
                self.errors.push(diagnostic);
            }
        }
    }

    /// `for item c of name` (phase 55 §2.3 item 4).
    ///
    /// The domain must name an item set (**E3501**); more than 256 members is
    /// **E3505** and a jump is **E3504** (item 7 applies §2.1 items 8-10). The
    /// body is checked once per member, with that member's handle in scope, and
    /// its node types are retained per iteration because `c.Type` can differ per
    /// member (§2.1 item 7 through §2.3 item 7).
    pub(crate) fn check_for_item_stmt(&mut self, stmt: &Stmt) {
        let StmtKind::ForItem {
            name_id, body, of, ..
        } = &stmt.kind
        else {
            return;
        };
        let Some(set) = self.res.def_of(of.id) else {
            return;
        };
        if self.defs.get(set).kind != DefKind::BuildInput {
            self.errors.push(
                Diagnostic::error(
                    "E3501",
                    "`for item` requires the name of an item set (`build input`)",
                )
                .with_primary(of.span, "not an item set"),
            );
            return;
        }
        let members = self
            .tables
            .item_members
            .get(&set)
            .cloned()
            .unwrap_or_default();
        const LIMIT: usize = 256;
        if members.len() > LIMIT {
            self.errors.push(
                Diagnostic::error(
                    "E3505",
                    format!(
                        "`for item` iterates over {} members (limit {LIMIT})",
                        members.len()
                    ),
                )
                .with_primary(stmt.span, "too many members"),
            );
        }
        if comptime_body_has_jump(body) {
            self.errors.push(
                Diagnostic::error(
                    "E3504",
                    "`break`/`continue` are not allowed in a `for item` body",
                )
                .with_primary(stmt.span, "unsupported control flow"),
            );
        }
        let Some(handle) = self.res.def_of(*name_id) else {
            return;
        };
        // Item 7: a diagnostic produced in one iteration names that member; one
        // that does not depend on the member is kept once (limitation L7).
        let mut reported: HashSet<(String, Span, String)> = HashSet::new();
        for (index, member) in members.into_iter().enumerate() {
            let first = self.errors.len();
            self.types.begin_field();
            // The loop's own node is part of the path, so two sequential loops do
            // not share a key (phase 55 §2.1 item 7).
            self.field_path.push(FieldStep::Field {
                loop_node: stmt.id,
                index: index as u16,
            });
            self.items.push(ItemContext {
                handle,
                member: member.clone(),
            });
            self.refinements.push(HashMap::new());
            // A structural body is a loop context for **E0312**: a jump is
            // reported once, as E3504 above.
            self.check_loop_body(body);
            self.refinements.pop();
            self.items.pop();
            let path: FieldPath = self.field_path.clone();
            self.field_path.pop();
            self.types.end_field(path);
            let produced: Vec<Diagnostic> = self.errors.split_off(first);
            for mut diagnostic in produced {
                let span = diagnostic
                    .labels
                    .first()
                    .map(|label| label.span)
                    .unwrap_or(stmt.span);
                let key = (diagnostic.code.clone(), span, diagnostic.message.clone());
                if !reported.insert(key) {
                    continue;
                }
                diagnostic
                    .children
                    .push(Diagnostic::note(format!("in item `{}`", member.name)));
                self.errors.push(diagnostic);
            }
        }
    }

    /// Phase 55 rev 9 (§2.1 item 7, P55-11): checks every recorded `for field`
    /// loop over a type parameter once per instantiation of its function.
    ///
    /// Runs in `finish` after the types are final, so an instance's arguments are
    /// concrete; what it creates (literals, layers) is defaulted and canonicalized
    /// by the passes that follow. The instance position is the key, so HIR - which
    /// iterates the same `instances` list - reads the types this pass recorded.
    pub(crate) fn check_deferred_field_loops(&mut self) {
        let mut loops = std::mem::take(&mut self.deferred_field_loops);
        if loops.is_empty() {
            return;
        }
        // A diagnostic that does not depend on the instance is identical in every
        // iteration, so only its first report is kept (limitation L7).
        let mut reported: HashSet<(String, Span, String)> = HashSet::new();
        let mut rounds = 0;
        // A body can hold another deferred loop (nested `for field` over a
        // parameter), which is recorded while this pass runs: the new loops are
        // checked in the next round, so they are not skipped.
        while !loops.is_empty() {
            rounds += 1;
            if rounds > 32 {
                for loop_ in &loops {
                    self.errors.push(
                        Diagnostic::error(
                            "E9002",
                            "deferred `for field` loops nest more deeply than the pass expands",
                        )
                        .with_primary(loop_.stmt.span, "internal: deferred loop not expanded"),
                    );
                }
                break;
            }
            // The list grows while it is walked (a body can instantiate another
            // generic), and an appended instance gets a later, stable index.
            let mut index = 0usize;
            while index < self.instances.len() {
                let (def, args) = self.instances[index].clone();
                for loop_ in loops.iter().filter(|loop_| loop_.fn_def == def) {
                    self.check_deferred_loop_instance(loop_, index as u32, &args, &mut reported);
                }
                index += 1;
            }
            for loop_ in &loops {
                // A `Param` domain belongs to a generic function. Anything left
                // un-instantiated here never became concrete, so the loop has no
                // field list to check against; report it rather than drop the
                // body silently (a generic that is merely unused is L6, and has
                // no instance either, but it is expected to stay unchecked).
                let non_generic = self
                    .tables
                    .fn_sigs
                    .get(&loop_.fn_def)
                    .is_some_and(|sig| sig.generics.is_empty());
                if non_generic {
                    self.errors.push(
                        Diagnostic::error(
                            "E9002",
                            "a `for field` loop over a type parameter is in a function without                              an instantiation",
                        )
                        .with_primary(loop_.stmt.span, "internal: no field list"),
                    );
                }
            }
            loops = std::mem::take(&mut self.deferred_field_loops);
        }
    }

    /// One loop, one instantiation: bind the function's generics and parameters to
    /// the instance, then check the body once per field.
    fn check_deferred_loop_instance(
        &mut self,
        loop_: &DeferredFieldLoop,
        instance: u32,
        args: &GenericArgs,
        reported: &mut HashSet<(String, Span, String)>,
    ) {
        let StmtKind::ForField { body, of, .. } = &loop_.stmt.kind else {
            return;
        };
        // A nested loop belongs to the instantiation of the loop that encloses it:
        // both domains are parameters of the same invocation, so checking the inner
        // loop for another instance would pair two different instantiations.
        if let Some(only) = loop_.enclosing_path.iter().find_map(|step| match step {
            FieldStep::Instance(index) => Some(*index),
            FieldStep::Field { .. } => None,
        }) {
            if only != instance {
                return;
            }
        }
        let Some(sig) = self.tables.fn_sigs.get(&loop_.fn_def).cloned() else {
            return;
        };
        if sig.generics.len() != args.types().len() {
            return;
        }
        let subst: HashMap<DefId, TyId> = sig
            .generics
            .iter()
            .copied()
            .zip(args.types().iter().copied())
            .collect();
        // Bind the generic parameters (so an annotation `T` lowers to the
        // instance's type) and the value parameters (so `v: T` is concrete).
        let saved_params: Vec<(DefId, Option<TyId>)> = subst
            .iter()
            .map(|(param, ty)| (*param, self.tables.param_tys.insert(*param, *ty)))
            .collect();
        let param_defs = self
            .tables
            .fn_param_defs
            .get(&loop_.fn_def)
            .cloned()
            .unwrap_or_default();
        let mut saved_locals: Vec<(DefId, Option<TyId>)> = Vec::new();
        for (pdef, ty) in param_defs.iter().zip(sig.params.iter()) {
            let bound = self.substitute(*ty, &subst);
            let previous = self.local_types.insert(*pdef, bound);
            saved_locals.push((*pdef, previous));
        }
        let ret = self.substitute(sig.ret, &subst);
        self.ret_stack.push(ret);
        let saved_callable = self.current_callable.replace(loop_.fn_def);
        let saved_reducers = std::mem::replace(&mut self.reducers, loop_.reducers.clone());
        let saved_scopes =
            std::mem::replace(&mut self.parallel_scopes, loop_.parallel_scopes.clone());
        let saved_join = std::mem::replace(&mut self.join_ok, loop_.join_ok);
        let saved_trusted = std::mem::replace(&mut self.trusted_depth, loop_.trusted_depth);
        let saved_loops = std::mem::replace(&mut self.loop_depth, 0);
        let saved_refinements = std::mem::replace(&mut self.refinements, loop_.refinements.clone());
        self.field_path = loop_.enclosing_path.clone();

        let domain = self.substitute(loop_.domain, &subst);
        let fields = type_field_infos(&self.cx, &self.tables, &self.struct_instances, domain);
        const LIMIT: usize = 256;
        if fields.len() > LIMIT {
            self.errors.push(
                Diagnostic::error(
                    "E3505",
                    format!(
                        "`for field` iterates over {} fields (limit {LIMIT})",
                        fields.len()
                    ),
                )
                .with_primary(loop_.stmt.span, "too many fields"),
            );
        }

        // The instance's own layer holds the substituted domain, which is what HIR
        // reads to know how many times to expand the loop.
        self.types.begin_field();
        self.field_path.push(FieldStep::Instance(instance));
        self.types.insert(of.id, domain);
        for (index, field) in fields.into_iter().enumerate() {
            let first = self.errors.len();
            self.types.begin_field();
            self.field_path.push(FieldStep::Field {
                loop_node: loop_.stmt.id,
                index: index as u16,
            });
            let name = field.name.clone();
            self.fields.push(FieldContext {
                handle: loop_.handle,
                domain,
                field,
            });
            self.refinements.push(HashMap::new());
            self.check_loop_body(body);
            self.refinements.pop();
            self.fields.pop();
            let path: FieldPath = self.field_path.clone();
            self.field_path.pop();
            self.types.end_field(path);
            let produced: Vec<Diagnostic> = self.errors.split_off(first);
            for mut diagnostic in produced {
                let span = diagnostic
                    .labels
                    .first()
                    .map(|label| label.span)
                    .unwrap_or(loop_.stmt.span);
                let key = (diagnostic.code.clone(), span, diagnostic.message.clone());
                if !reported.insert(key) {
                    continue;
                }
                diagnostic
                    .children
                    .push(Diagnostic::note(format!("in field `{name}`")));
                self.errors.push(diagnostic);
            }
        }
        let instance_path: FieldPath = self.field_path.clone();
        self.field_path.pop();
        self.types.end_field(instance_path);

        // Restore the enclosing state.
        self.refinements = saved_refinements;
        self.loop_depth = saved_loops;
        self.trusted_depth = saved_trusted;
        self.join_ok = saved_join;
        self.parallel_scopes = saved_scopes;
        self.reducers = saved_reducers;
        self.current_callable = saved_callable;
        self.ret_stack.pop();
        for (pdef, ty) in saved_locals {
            match ty {
                Some(value) => {
                    self.local_types.insert(pdef, value);
                }
                None => {
                    self.local_types.remove(&pdef);
                }
            }
        }
        for (param, ty) in saved_params {
            match ty {
                Some(value) => {
                    self.tables.param_tys.insert(param, value);
                }
                None => {
                    self.tables.param_tys.remove(&param);
                }
            }
        }
    }

    /// A `return` statement (Phases 03 and 05).
    ///
    /// One arm of `check_stmt`, moved verbatim (CR-ty-14).
    pub(crate) fn check_return_stmt(&mut self, stmt: &Stmt) {
        let StmtKind::Return(value) = &stmt.kind else {
            return;
        };
        if self.parallel_for_base.is_some() {
            self.errors.push(
                Diagnostic::error(
                    "E4719",
                    "`return` is not allowed in the body of a `parallel for`",
                )
                .with_primary(stmt.span, "the body is outlined; this is not a function return")
                .with_note(Diagnostic::note(
                    "`continue` ends only this iteration; a failure is reported with `try ... else` (Phase 47 increment H)",
                )),
            );
        }
        let value_ty = match value {
            Some(expr) => {
                if let Some(ret) = self.ret_stack.last().copied() {
                    self.seed_closure_params(expr, ret);
                }
                // Phase 41 rev 13 (BLK-3 slice 1): the declared return access is
                // read before the expression, because it decides whether the
                // operand may be a place (`-> write T` only, and only `place(..)`).
                let ret_access = self
                    .current_callable
                    .and_then(|def| self.tables.fn_ret_access.get(&def).copied());
                if matches!(ret_access, Some(Access::Write)) && self.is_place_builtin_call(expr) {
                    self.place_allowed.insert(expr.id);
                }
                let ty = self.check_expr(expr);
                // The body rule: a function that returns a place must end in
                // `place(..)`. Any other operand would be a silent copy.
                if let Some(def) = self.current_callable {
                    if crate::tables::logical_returns_place(&self.cx, &self.tables, def)
                        && !self.is_place_builtin_call(expr)
                        && !self.expr_returns_place(expr)
                    {
                        self.errors.push(
                            Diagnostic::error(
                                "E0301",
                                "a `-> write T` function must return `place(..)`",
                            )
                            .with_primary(expr.span, "this is a value, not a place")
                            .with_note(Diagnostic::note(
                                "the result is a place, never a copy (Phase 41 rev 13)",
                            )),
                        );
                    }
                }
                // Phase 41 rev 12 (P41.3.7): the result of a view call owns
                // nothing, so returning it as an owned value would give the
                // caller a second owner of the same content. A function that
                // declares `: read T`/`: write T` returns the view itself and
                // is accepted.
                let view_return =
                    ret_access.is_some_and(|a| matches!(a, Access::Read | Access::Write));
                if !view_return {
                    self.reject_view_into_owner(expr, ty, "an owned return value");
                }
                // Phase 40 P40.4.10: a `return` consumes its operand,
                // so returning a local place is a move. `return T(...)`
                // constructs at the caller's destination and stays
                // accepted.
                self.reject_fixed_address_move(expr, ty);
                // Phase 40 §7 (E4012): the address of a frame local is dangling
                // once the function returns.
                if self.is_stack_address(expr) {
                    self.errors.push(
                        Diagnostic::error(
                            "E4012",
                            "the address of a stack local escapes its function",
                        )
                        .with_primary(
                            expr.span,
                            "the local's storage ends when the function returns;                                      use a `static let`, a `managed` local or a class instead",
                        ),
                    );
                }
                ty
            }
            None => self.cx.unit(),
        };
        // Phase 54 §2.7 item 2 / rev 5: a `return` operand consumes.
        if let Some(expr) = value {
            self.reject_consuming_element_move(expr, expr.span);
        }
        if let Some(ret) = self.ret_stack.last().copied() {
            match value {
                Some(expr) => {
                    if matches!(self.cx.kind(self.cx.resolve(ret)), TyKind::Slice(_))
                        && self.expr_carries_literal_loan(expr)
                    {
                        self.reject_literal_loan_escape(expr, "a `return`");
                    }
                    self.expect_coerce_value(expr, value_ty, ret, stmt.span);
                    // Phase 27 rev 3/4 fix: struct `data` is a frame
                    // address, so a struct-`data` interface value must
                    // not escape through a return — neither a slice
                    // holding struct elements (rev 3) nor a
                    // single-value struct implementer (rev 4), whether
                    // returned directly or through a tracked binding.
                    // Checking after coercion keeps the literal claimed
                    // (no cascading hetero-array error); the error
                    // below aborts compilation before codegen.
                    if self.value_carries_struct_data(expr)
                        || self.coerce_is_struct_backed(value_ty, ret)
                    {
                        self.struct_data_escape(expr.span);
                    }
                }
                None => self.expect_coerce(value_ty, ret, stmt.span),
            }
        }
    }

    pub(crate) fn check_stmt_kind(&mut self, stmt: &Stmt) {
        match &stmt.kind {
            StmtKind::Let { .. } => self.check_let_stmt(stmt),
            StmtKind::Expr(expr) => {
                let ty = self.check_expr(expr);
                // Surface review B2: a `Result` that is dropped on the floor is almost always a
                // forgotten error; `let _ = f();` says the discard is deliberate.
                let resolved = self.cx.resolve(ty);
                if matches!(self.cx.kind(resolved), TyKind::Result(..)) {
                    self.errors.push(
                        Diagnostic::warning("W0302", "the `Result` of this expression is ignored")
                            .with_primary(
                                expr.span,
                                "handle the error, or discard it with `let _ = Ã¢â‚¬Â¦;`",
                            ),
                    );
                }
            }
            StmtKind::Item(_) => {}
            StmtKind::If { cond, then, els } => {
                let cond_ty = self.check_expr(cond);
                self.expect_condition(cond_ty, cond.span);
                self.note_static_if(cond);
                let refinement = self.narrowing_from_cond(cond);
                self.refinements.push(refinement);
                self.check_block(then);
                self.refinements.pop();
                if let Some(els) = els {
                    self.check_stmt(els);
                }
            }
            StmtKind::IfLet {
                pat,
                scrutinee,
                then,
                els,
            } => {
                let scrut_ty = self.check_expr(scrutinee);
                self.refinements.push(HashMap::new());
                self.check_pattern_read(pat, scrut_ty, true, Some(scrutinee), true);
                // Phase 46 rev 15: a root bare binding whose name matches a
                // scrutinee-enum variant is an ambiguous-looking variant name
                // (E4601).
                self.check_ambiguous_variant_binding(pat, scrut_ty);
                // Phase 46 rev 13: a conditional extraction whose rejected set
                // intersects `H(T)` needs an explicit rejection path.
                self.check_rejection_obligation(pat, scrut_ty, els.as_deref(), stmt.span, false);
                self.check_block(then);
                self.refinements.pop();
                if let Some(els) = els {
                    self.check_stmt(els);
                }
            }
            StmtKind::Match { scrutinee, arms } => {
                let scrut_ty = self.check_expr(scrutinee);
                for arm in arms {
                    let positive = !matches!(arm.pat.kind, PatKind::None);
                    self.refinements.push(HashMap::new());
                    self.check_pattern_read(&arm.pat, scrut_ty, positive, Some(scrutinee), false);
                    // Phase 46 rev 15: a root bare binding whose name matches a
                    // scrutinee-enum variant is an ambiguous-looking variant
                    // name (E4601).
                    self.check_ambiguous_variant_binding(&arm.pat, scrut_ty);
                    // Phase 46 rev 7: the guard is checked after the pattern
                    // so its bindings are in scope, against `bool` with the
                    // existing non-`bool` condition diagnostic.
                    if let Some(guard) = &arm.guard {
                        let guard_ty = self.check_expr(guard);
                        self.expect_condition(guard_ty, guard.span);
                    }
                    self.check_block(&arm.body);
                    self.refinements.pop();
                }
                self.check_match_exhaustive(scrut_ty, arms, stmt.span);
            }
            StmtKind::While { cond, body } => {
                let cond_ty = self.check_expr(cond);
                self.expect_condition(cond_ty, cond.span);
                self.check_loop_body(body);
            }
            StmtKind::When { arms, else_block } => {
                // Predicates are validated during resolution; the taken arm is
                // selected structurally at monomorphization (Phase 42, Layer A).
                // Phase 55 §2.3 item 6: inside a `for item` iteration, a `when`
                // over the handle selects that member's arm, and the unselected
                // arms are not checked for it.
                match self.item_when_selection(arms) {
                    Some(selected) => {
                        if let Some(index) = selected {
                            let (predicate, body) = &arms[index];
                            self.record_predicate_types(predicate);
                            self.check_block(body);
                        } else if let Some(block) = else_block {
                            self.check_block(block);
                        }
                    }
                    None => {
                        for (predicate, body) in arms {
                            // CR-ty-13 exposed this: HIR lowering reads the checked type
                            // of each predicate operand by node id, so `when
                            // (Position.Copyable)` used to fall back to the `Error`
                            // placeholder (and, before the TyCtx fix, silently to `bool`).
                            self.record_predicate_types(predicate);
                            self.check_block(body);
                        }
                        if let Some(block) = else_block {
                            self.check_block(block);
                        }
                    }
                }
            }
            StmtKind::WhileLet {
                pat,
                scrutinee,
                body,
            } => {
                let scrut_ty = self.check_expr(scrutinee);
                self.refinements.push(HashMap::new());
                self.check_pattern_read(pat, scrut_ty, true, Some(scrutinee), true);
                // Phase 46 rev 15: E4601 (ambiguous-looking variant name).
                self.check_ambiguous_variant_binding(pat, scrut_ty);
                // Phase 46 rev 13: a `while (let Ã¢â‚¬Â¦)` permits no rejected
                // `@must_handle` value (E4607).
                self.check_rejection_obligation(pat, scrut_ty, None, stmt.span, true);
                self.check_loop_body(body);
                self.refinements.pop();
            }
            StmtKind::Region { body } => {
                self.check_block(body);
            }
            StmtKind::Parallel {
                body,
                iteration,
                options,
            } => {
                // Ã‚Â§5: the region's executor request is validated here, because it is a
                // static capacity (E4713 when it cannot be honored).
                let request = self.check_parallel_options(stmt.id, options, *iteration, stmt.span);
                let _ = request;
                // Phase 47 Ã‚Â§23 (increment E, **E4707**): a slot-local lives for the
                // region, so its address must not outlive the join. The scope is the
                // region body, which is also the binding's own block scope.
                self.parallel_scopes.push(Vec::new());
                // Ã‚Â§4.1: a `parallel` region is the one structured scope a `spawn`
                // resolves to as a CPU DAG item, and the scope E4705 tests against.
                self.structured_scopes.push(StructuredScope::Parallel);
                // Ã‚Â§24 also makes the region body the one place `join;` is a phase
                // boundary.
                let saved_pf = if *iteration {
                    self.parallel_for_base.replace(self.loop_depth)
                } else {
                    self.parallel_for_base
                };
                self.check_block_in(body, true);
                self.parallel_for_base = saved_pf;
                self.parallel_scopes.pop();
                self.structured_scopes.pop();
            }
            // Phase 47 Ã‚Â§4: the structured async scope. Ã‚Â§4.2 forbids nesting it inside a
            // `parallel` region in v1 (E4705): `await` cannot suspend in a CPU region, so
            // such a scope could only be inert, and the design rejects a functionally
            // inert form outright rather than keeping it syntactically.
            StmtKind::Concurrent { body } => {
                if self.structured_scopes.contains(&StructuredScope::Parallel) {
                    self.errors.push(
                        Diagnostic::error(
                            "E4705",
                            "`concurrent` cannot be nested inside a `parallel` region",
                        )
                        .with_primary(stmt.span, "a scope that could never suspend here"),
                    );
                }
                self.structured_scopes.push(StructuredScope::Concurrent);
                self.check_block(body);
                self.structured_scopes.pop();
            }
            // Phase 47 Ã‚Â§4.1: one surface keyword, resolved by the *nearest* enclosing
            // structured scope. No enclosing scope is E4704 Ã¢â‚¬â€ there is no unscoped
            // `spawn`. The resolved kind keeps the two constructs distinct from HIR
            // onward, so the lowering reads it back by statement node.
            StmtKind::Spawn { body } => {
                match self.structured_scopes.last().copied() {
                    Some(StructuredScope::Parallel) => {
                        self.spawn_kinds.insert(stmt.id, ast::SpawnKind::Parallel);
                    }
                    Some(StructuredScope::Concurrent) => {
                        self.spawn_kinds.insert(stmt.id, ast::SpawnKind::Async);
                        // Intern the outline signature before HIR reads the type arena.
                        if let Some(task) = self.tables.task_def {
                            let unit = self.cx.unit();
                            let ret = self.cx.mk(TyKind::Struct(task, vec![unit].into()));
                            let closure = self.cx.mk(TyKind::Func(FnSig {
                                abi: FunctionAbi::Internal,
                                params: Vec::new(),
                                param_access: Vec::new(),
                                ret,
                                generics: Vec::new(),
                            }));
                            self.types.insert(stmt.id, closure);
                        }
                    }
                    None => {
                        self.errors.push(
                            Diagnostic::error(
                                "E4704",
                                "`spawn` needs an enclosing structured scope",
                            )
                            .with_primary(
                                stmt.span,
                                "no `concurrent` or `parallel` region encloses it",
                            ),
                        );
                    }
                }
                if self.spawn_kinds.get(&stmt.id) == Some(&ast::SpawnKind::Async) {
                    // An outlined child returns to itself, never to the parent.
                    let enclosing_loops = std::mem::replace(&mut self.loop_depth, 0);
                    let enclosing_pf = self.parallel_for_base.take();
                    self.ret_stack.push(self.cx.unit());
                    self.check_block(body);
                    self.ret_stack.pop();
                    self.loop_depth = enclosing_loops;
                    self.parallel_for_base = enclosing_pf;
                } else {
                    self.check_block(body);
                }
            }
            // Phase 47 Ã‚Â§24 (increment G, **E4708**): `join;` is a region's lexical
            // phase boundary, so it must be a *direct* statement of a `parallel`
            // region. The MVP restriction forbids a divergent or conditional
            // boundary (that is what the library `Barrier` is for, design Ã‚Â§25).
            StmtKind::Join => {
                if !self.join_ok {
                    let (message, label) = if self.parallel_scopes.is_empty() {
                        (
                            "`join;` is not inside a `parallel` region",
                            "no region to phase",
                        )
                    } else {
                        (
                            "`join;` must be a direct statement of the `parallel` region",
                            "a conditional or divergent phase boundary",
                        )
                    };
                    self.errors
                        .push(Diagnostic::error("E4708", message).with_primary(stmt.span, label));
                }
            }
            StmtKind::For { .. } => self.check_for_stmt(stmt),
            StmtKind::ForType { .. } => self.check_for_type_stmt(stmt),
            StmtKind::ForField { .. } => self.check_for_field_stmt(stmt),
            StmtKind::ForItem { .. } => self.check_for_item_stmt(stmt),
            StmtKind::Break | StmtKind::Continue => {
                // Phase 03 Ã‚Â§5.4: `break`/`continue` are valid only inside a loop
                // (**E0312**). The loop context is a checker stack, so a jump in
                // a closure body inside a loop is still outside one.
                if matches!(stmt.kind, StmtKind::Break)
                    && self
                        .parallel_for_base
                        .is_some_and(|base| self.loop_depth == base + 1)
                {
                    self.errors.push(
                        Diagnostic::error(
                            "E4719",
                            "`break` cannot leave a `parallel for`: its iterations are not ordered",
                        )
                        .with_primary(stmt.span, "ends the parallel loop")
                        .with_note(Diagnostic::note(
                            "`continue` ends only this iteration; a failure is reported with `try ... else` (Phase 47 increment H)",
                        )),
                    );
                }
                if self.loop_depth == 0 {
                    let word = if matches!(stmt.kind, StmtKind::Break) {
                        "break"
                    } else {
                        "continue"
                    };
                    self.errors.push(
                        Diagnostic::error("E0312", format!("`{word}` outside a loop"))
                            .with_primary(stmt.span, "not inside a loop"),
                    );
                }
            }
            StmtKind::Return(..) => self.check_return_stmt(stmt),
        }
    }
}
