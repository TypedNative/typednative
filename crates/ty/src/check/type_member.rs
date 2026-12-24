//! Member forms of a type used as a receiver (`T.member(args)`), extracted from
//! `check_type_member` (CR-ty-14).
//!
//! Each method is a group of consecutive branches moved verbatim; the order in which
//! `check_type_member` tries them is part of the member-resolution contract.

use super::*;

impl<'a> Checker<'a> {
    /// Trusted pointer, raw-memory and typed-storage operations on a type (Phases 40 and 41).
    ///
    /// Extracted verbatim from `check_type_member` (CR-ty-14): `Some(ty)` when one of its
    /// forms applies, `None` to let the caller continue.
    pub(crate) fn check_type_member_raw(
        &mut self,
        name: &str,
        of: TyId,
        args: &[Expr],
        span: Span,
    ) -> Option<TyId> {
        // Phase 53 section 2.26: a public function value from an address, and the
        // canonical text a host requires of the member it calls.
        if name == "function_at" || name == "public_required" {
            // A type parameter is accepted here and checked when the instance exists
            // (MIR lowering reports a non-public instance).
            // `public_required<Api>()` also takes a struct of public function pointers
            // (section 2.27); MIR lowering checks its fields.
            let is_public_fn = matches!(
                self.cx.kind(self.cx.resolve(of)),
                TyKind::Func(sig) if sig.abi == FunctionAbi::Public
            ) || matches!(self.cx.kind(self.cx.resolve(of)), TyKind::Param(..))
                || (name == "public_required"
                    && matches!(self.cx.kind(self.cx.resolve(of)), TyKind::Struct(..)));
            if !is_public_fn {
                self.errors.push(
                    Diagnostic::error(
                        "E0302",
                        format!("`{name}` requires an `extern(public)` function type"),
                    )
                    .with_primary(span, "not a public function type"),
                );
                return Some(self.cx.error());
            }
            if name == "function_at" {
                if self.trusted_depth == 0 {
                    self.errors.push(
                        Diagnostic::error("E4001", "`function_at` requires a `trusted` boundary")
                            .with_primary(span, "raw operation outside `trusted`"),
                    );
                    return Some(self.cx.error());
                }
                if args.len() != 1 {
                    self.errors.push(
                        Diagnostic::error("E3506", "`function_at` takes 1 argument")
                            .with_primary(span, "wrong number of arguments"),
                    );
                    return Some(self.cx.error());
                }
                let addr = self.check_expr(&args[0]);
                self.expect(addr, self.cx.usize_id(), args[0].span);
                if self.statically_zero_address(&args[0]) {
                    self.errors.push(
                        Diagnostic::error("E4004", "a public function pointer is never null")
                            .with_primary(args[0].span, "null address"),
                    );
                    return Some(self.cx.error());
                }
                return Some(of);
            }
            if !args.is_empty() {
                self.errors.push(
                    Diagnostic::error("E3506", "`public_required` takes no arguments")
                        .with_primary(span, "wrong number of arguments"),
                );
                return Some(self.cx.error());
            }
            return Some(self.cx.str_id());
        }
        // Pointer construction `Ptr<T>.from_address(addr)` (trusted-only).
        if name == "from_address" {
            if !matches!(
                self.cx.kind(self.cx.resolve(of)),
                TyKind::Ptr(_) | TyKind::NonNull(_) | TyKind::AlignedPtr(_, _)
            ) {
                self.errors.push(
                    Diagnostic::error("E0302", "`from_address` requires a `Ptr<T>`/`NonNull<T>`")
                        .with_primary(span, "not a pointer type"),
                );
                return Some(self.cx.error());
            }
            if self.trusted_depth == 0 {
                self.errors.push(
                    Diagnostic::error("E4001", "`from_address` requires a `trusted` boundary")
                        .with_primary(span, "raw operation outside `trusted`"),
                );
                return Some(self.cx.error());
            }
            if args.len() != 1 {
                self.errors.push(
                    Diagnostic::error("E3506", "`from_address` takes 1 argument")
                        .with_primary(span, "wrong number of arguments"),
                );
                return Some(self.cx.error());
            }
            let addr = self.check_expr(&args[0]);
            self.expect(addr, self.cx.usize_id(), args[0].span);
            if matches!(self.cx.kind(self.cx.resolve(of)), TyKind::NonNull(_))
                && self.statically_zero_address(&args[0])
            {
                self.errors.push(
                    Diagnostic::error("E4004", "`NonNull<T>` cannot be constructed from null")
                        .with_primary(args[0].span, "null address"),
                );
                return Some(self.cx.error());
            }
            return Some(of);
        }
        // Pointer cast / aligned assumption on `Ptr<T>` / `NonNull<T>`.
        if name == "from_ptr" || name == "from_ptr_unchecked" || name == "assume_aligned" {
            if !matches!(
                self.cx.kind(self.cx.resolve(of)),
                TyKind::Ptr(_) | TyKind::NonNull(_) | TyKind::AlignedPtr(_, _)
            ) {
                self.errors.push(
                    Diagnostic::error(
                        "E0302",
                        format!("`{name}` requires a `Ptr<T>`/`NonNull<T>`"),
                    )
                    .with_primary(span, "not a pointer type"),
                );
                return Some(self.cx.error());
            }
            if name == "from_ptr_unchecked"
                && !matches!(self.cx.kind(self.cx.resolve(of)), TyKind::NonNull(_))
            {
                self.errors.push(
                    Diagnostic::error(
                        "E4004",
                        "`from_ptr_unchecked` requires a `NonNull<T>` receiver",
                    )
                    .with_primary(span, "not a `NonNull<T>`"),
                );
                return Some(self.cx.error());
            }
            if self.trusted_depth == 0 {
                self.errors.push(
                    Diagnostic::error("E4001", format!("`{name}` requires a `trusted` boundary"))
                        .with_primary(span, "raw operation outside `trusted`"),
                );
                return Some(self.cx.error());
            }
            let want = if name == "assume_aligned" { 2 } else { 1 };
            if args.len() != want {
                self.errors.push(
                    Diagnostic::error("E3506", format!("`{name}` takes {want} argument(s)"))
                        .with_primary(span, "wrong number of arguments"),
                );
                return Some(self.cx.error());
            }
            if name == "assume_aligned" {
                // Obligation: the alignment is a positive power of two (E4003).
                match int_literal_value(&args[1]) {
                    Some(n) if n > 0 && (n & (n - 1)) == 0 => {}
                    Some(_) => {
                        self.errors.push(
                            Diagnostic::error(
                                "E4003",
                                "`assume_aligned` requires a positive power-of-two alignment",
                            )
                            .with_primary(args[1].span, "not a power of two"),
                        );
                        return Some(self.cx.error());
                    }
                    None => {
                        self.errors.push(
                            Diagnostic::error(
                                "E4003",
                                "`assume_aligned` requires a constant power-of-two alignment",
                            )
                            .with_primary(args[1].span, "not a constant"),
                        );
                        return Some(self.cx.error());
                    }
                }
            }
            let cast = self.check_expr(&args[0]);
            if name != "assume_aligned" {
                // Obligation: the operand is a pointer value (E4004).
                let operand = self.cx.resolve(cast);
                if !matches!(
                    self.cx.kind(operand),
                    TyKind::Ptr(_)
                        | TyKind::NonNull(_)
                        | TyKind::AlignedPtr(_, _)
                        | TyKind::Int(_)
                        | TyKind::Uint(_)
                ) {
                    self.errors.push(
                        Diagnostic::error(
                            "E4004",
                            format!("`{name}` requires a pointer or integer operand"),
                        )
                        .with_primary(args[0].span, "invalid trusted conversion"),
                    );
                    return Some(self.cx.error());
                }
            } else {
                let _ = cast;
                let align = self.check_expr(&args[1]);
                self.expect(align, self.cx.usize_id(), args[1].span);
            }
            if matches!(self.cx.kind(self.cx.resolve(of)), TyKind::NonNull(_))
                && self.statically_zero_address(&args[0])
            {
                self.errors.push(
                    Diagnostic::error("E4004", "`NonNull<T>` cannot be constructed from null")
                        .with_primary(args[0].span, "null address"),
                );
                return Some(self.cx.error());
            }
            // Phase 54 §2.11: `assume_aligned` now discharges its obligation into
            // the *type* `AlignedPtr<T, N>` rather than returning a bare `Ptr<T>`.
            if name == "assume_aligned" {
                let n = int_literal_value(&args[1]).unwrap_or(1);
                if let TyKind::Ptr(e) | TyKind::NonNull(e) =
                    self.cx.kind(self.cx.resolve(of)).clone()
                {
                    return Some(self.cx.mk(TyKind::AlignedPtr(e, n)));
                }
            }
            return Some(of);
        }
        // Raw byte operations (trusted-only).
        if name == "raw_copy" || name == "raw_move" {
            if self.trusted_depth == 0 {
                self.errors.push(
                    Diagnostic::error("E4001", format!("`{name}` requires a `trusted` boundary"))
                        .with_primary(span, "raw operation outside `trusted`"),
                );
                return Some(self.cx.error());
            }
            if args.len() != 3 {
                self.errors.push(
                    Diagnostic::error("E3506", format!("`{name}` takes 3 argument(s)"))
                        .with_primary(span, "wrong number of arguments"),
                );
                return Some(self.cx.error());
            }
            // Obligation: the pointee has no destructor responsibility (E4005).
            if type_properties_of(&self.cx, &self.tables, &self.struct_instances, of).needs_drop {
                self.errors.push(
                    Diagnostic::error(
                        "E4005",
                        format!("`{name}` would bypass the drop responsibility of `T`"),
                    )
                    .with_primary(span, "use a typed move instead of raw bytes"),
                );
                return Some(self.cx.error());
            }
            // Obligation: a zero-size element has no byte range to copy (E4007).
            if self.reject_zero_size_raw(name, of, span) {
                return Some(self.cx.error());
            }
            // Obligation: source and destination do not overlap (E4008). A purely
            // syntactic identity misses two ranges on the same base with a known
            // offset (`a`, `a + 1`); decompose each address into (base, offset)
            // and compare the byte intervals (A40-06).
            if self.raw_ranges_overlap(&args[0], &args[1], &args[2]) {
                self.errors.push(
                    Diagnostic::error(
                        "E4008",
                        format!("`{name}` with overlapping source and destination"),
                    )
                    .with_primary(span, "source and destination overlap"),
                );
                return Some(self.cx.error());
            }
            // Obligation: a raw byte relocation must not revoke the address
            // guarantee of a `@fixed_address`/`Pinned` element (P40.6.1, design §53).
            if let Some(err) = self.raw_element_address_guarantee(name, of, span) {
                return Some(err);
            }
            let usizety = self.cx.usize_id();
            for arg in args {
                let at = self.check_expr(arg);
                self.expect(at, usizety, arg.span);
            }
            return Some(self.cx.unit());
        }
        // `T.raw_slice_from_parts(addr, len)` -> `[T]` (trusted-only).
        if name == "raw_slice_from_parts" {
            if self.trusted_depth == 0 {
                self.errors.push(
                    Diagnostic::error(
                        "E4001",
                        "`raw_slice_from_parts` requires a `trusted` boundary",
                    )
                    .with_primary(span, "raw operation outside `trusted`"),
                );
                return Some(self.cx.error());
            }
            if args.len() != 2 {
                self.errors.push(
                    Diagnostic::error("E3506", "`raw_slice_from_parts` takes 2 argument(s)")
                        .with_primary(span, "wrong number of arguments"),
                );
                return Some(self.cx.error());
            }
            if self.reject_zero_size_raw(name, of, span) {
                return Some(self.cx.error());
            }
            let usizety = self.cx.usize_id();
            for arg in args {
                let at = self.check_expr(arg);
                self.expect(at, usizety, arg.span);
            }
            return Some(self.cx.mk(TyKind::Slice(of)));
        }
        // Typed allocation `T.allocate(count) -> RawColumn<T>` (Phase 41). The
        // elements are zero-initialized; capacity equals length.
        if name == "allocate" {
            if args.len() != 1 {
                self.errors.push(
                    Diagnostic::error("E3506", "`allocate` takes 1 argument (a count)")
                        .with_primary(span, "wrong number of arguments"),
                );
                return Some(self.cx.error());
            }
            if matches!(
                self.cx.kind(self.cx.resolve(of)),
                TyKind::Error | TyKind::Never | TyKind::Unknown
            ) {
                self.errors.push(
                    Diagnostic::error(
                        "E4103",
                        "`allocate` requires a type with a representable layout",
                    )
                    .with_primary(span, "no layout"),
                );
                return Some(self.cx.error());
            }
            let count = self.check_expr(&args[0]);
            self.expect_coerce(count, self.cx.usize_id(), args[0].span);
            return Some(self.cx.mk(TyKind::RawColumn(of)));
        }
        // Typed range relocation helpers (Phase 41): `T.move_range(dst, src, n)`,
        // `T.relocate_range(dst, src, n)`, `T.drop_range(addr, n)`.
        if name == "move_range" || name == "relocate_range" || name == "drop_range" {
            if self.trusted_depth == 0 {
                self.errors.push(
                    Diagnostic::error("E4001", format!("`{name}` requires a `trusted` boundary"))
                        .with_primary(span, "raw operation outside `trusted`"),
                );
                return Some(self.cx.error());
            }
            // alloc.array's checked consuming conversion supplies two typed
            // places. Derive the count from the destination, never from a caller.
            if name == "move_range"
                && args.len() == 2
                && self.current_callable.is_some_and(|id| {
                    self.defs.get(id).name.as_ref() == "into_fixed"
                        && self
                            .defs
                            .module_path(id)
                            .is_some_and(|p| p.ends_with("::alloc::array"))
                })
            {
                let dst = self.check_expr(&args[0]);
                let src = self.check_expr(&args[1]);
                if !matches!(self.cx.kind(self.cx.resolve(dst)), TyKind::Array(t, _) if *t==of)
                    || !matches!(self.cx.kind(self.cx.resolve(src)), TyKind::NonNull(t) if *t==of)
                    || !matches!(args[0].kind, ExprKind::Path(_))
                {
                    self.errors.push(
                        Diagnostic::error(
                            "E0301",
                            "expected a fixed array and matching element storage",
                        )
                        .with_primary(span, "incompatible move"),
                    );
                }
                return Some(self.cx.unit());
            }
            if name == "drop_range" {
                if args.len() != 2 {
                    self.errors.push(
                        Diagnostic::error("E3506", "`drop_range` takes 2 argument(s)")
                            .with_primary(span, "wrong number of arguments"),
                    );
                    return Some(self.cx.error());
                }
            } else if args.len() != 3 {
                self.errors.push(
                    Diagnostic::error("E3506", format!("`{name}` takes 3 argument(s)"))
                        .with_primary(span, "wrong number of arguments"),
                );
                return Some(self.cx.error());
            }
            let reloc = derive_relocation_of(&self.cx, &self.tables, &self.struct_instances, of);
            if name == "relocate_range" && !reloc.movable {
                self.errors.push(
                    Diagnostic::error(
                        "E4101",
                        "cannot `relocate_range` a non-movable element type",
                    )
                    .with_primary(span, "requires stable-address storage"),
                );
                return Some(self.cx.error());
            }
            if name == "move_range" && !reloc.movable {
                self.errors.push(
                    Diagnostic::error("E3701", "cannot `move_range` a non-movable element type")
                        .with_primary(span, "element type is not movable"),
                );
                return Some(self.cx.error());
            }
            let usizety = self.cx.usize_id();
            for arg in args {
                let at = self.check_expr(arg);
                self.expect_coerce(at, usizety, arg.span);
            }
            return Some(self.cx.unit());
        }
        // Raw memory operations (Phase 40): only inside a `trusted` boundary.
        if name == "raw_read" || name == "raw_write" || name == "raw_offset" {
            if self.trusted_depth == 0 {
                self.errors.push(
                    Diagnostic::error("E4001", format!("`{name}` requires a `trusted` boundary"))
                        .with_primary(span, "raw operation outside `trusted`"),
                );
                return Some(self.cx.error());
            }
            let want = if name == "raw_read" { 1 } else { 2 };
            if args.len() != want {
                self.errors.push(
                    Diagnostic::error("E3506", format!("`{name}` takes {want} argument(s)"))
                        .with_primary(span, "wrong number of arguments"),
                );
                return Some(self.cx.error());
            }
            // Obligation: the pointee has a valid, non-empty layout (E4007).
            if self.reject_zero_size_raw(name, of, span) {
                return Some(self.cx.error());
            }
            let addr = self.check_expr(&args[0]);
            self.expect(addr, self.cx.usize_id(), args[0].span);
            if name == "raw_read" {
                // Obligation: a raw read materializes a value at a new address,
                // so it must not revoke a `@fixed_address`/`Pinned` guarantee
                // (P40.6.1, design §53).
                if let Some(err) = self.raw_element_address_guarantee(name, of, span) {
                    return Some(err);
                }
                return Some(of);
            }
            if name == "raw_offset" {
                let index = self.check_expr(&args[1]);
                let i64ty = self.cx.i64_id();
                self.expect_coerce(index, i64ty, args[1].span);
                return Some(self.cx.usize_id());
            }
            let value = self.check_expr(&args[1]);
            self.expect(value, of, args[1].span);
            return Some(self.cx.unit());
        }
        None
    }

    /// The explicit cast family `try_cast`, `wrapping_cast`, `saturating_cast`, `round_cast` (Phase 52 52B).
    ///
    /// Extracted verbatim from `check_type_member` (CR-ty-14): `Some(ty)` when one of its
    /// forms applies, `None` to let the caller continue.
    pub(crate) fn check_type_member_casts(
        &mut self,
        name: &str,
        of: TyId,
        args: &[Expr],
        span: Span,
    ) -> Option<TyId> {
        if name == "try_cast" {
            // Phase 52 52B (P52-03/§19): `try_cast<T>(v)` is exact — `some`
            // precisely when `v` is representable in `T`, `none` otherwise, never a
            // truncation. Every numeric pair the lowering can decide is admitted: an
            // integer pair becomes a runtime range test (an out-of-range value is
            // `none`; Design §19: `try_cast<i16>(100_000_i64)`), and a float source
            // becomes `§19`'s own test (an integral value inside an integer target's
            // range, or a resize that reproduces the value). Integer-to-float
            // checked conversion is implemented (§37: an integer target holds
            // an integral, in-range value and the conversion round-trips;
            // see `IntToFloat` lowering), and the *implicit* range-refinement
            // coercion of §20–22 (a proof that narrows a value in place) is a
            // separate, still-open slice.
            if args.len() != 1 {
                self.errors.push(
                    Diagnostic::error("E0307", "`try_cast` takes 1 argument")
                        .with_primary(span, "wrong number of arguments"),
                );
                return Some(self.cx.error());
            }
            // A bare numeric literal is an inference variable here and has no
            // numeric kind of its own until it is defaulted, so default it first
            // (`3.5` becomes `f64`, `300` becomes `i32`).
            let checked = self.check_expr(&args[0]);
            let from = self.default_numeric(checked);
            let from_kind = self.cx.kind(self.cx.resolve(from)).clone();
            let to_kind = self.cx.kind(self.cx.resolve(of)).clone();
            // Phase 52 (`unknown`): going back to a concrete type is a checked
            // downcast on the box's `TypeInfo` identity. The target must be a
            // self-contained `Copy` value - the payload the box holds a copy of -
            // so a target that owns state is refused with the same E5409 as boxing.
            if matches!(from_kind, TyKind::Unknown) {
                if !crate::meta::unknown_payload_admitted(
                    &self.cx,
                    &self.tables,
                    &self.struct_instances,
                    of,
                ) {
                    let name = self.display_type(of);
                    self.errors.push(
                        Diagnostic::error(
                            "E5409",
                            format!(
                                "`try_cast` from `unknown` to `{name}` is not admitted: the box holds a bitwise copy, so the target must be a `Copy`, self-contained value"
                            ),
                        )
                        .with_primary(span, "not a `Copy`, self-contained value")
                        .with_note(Diagnostic::note(
                            "a value with a destructor, a `Slice` view, a class/interface handle or a closure cannot be read out of the box",
                        )),
                    );
                    return Some(self.cx.error());
                }
                return Some(self.cx.mk(TyKind::Optional(of)));
            }
            // 52C (§47–§48): the other family this conversion serves is the checked
            // *downcast* — a class value tested against a class or an interface
            // target — which reuses the identity the `is` test already compares, and
            // keeps the value (and therefore its access and ownership mode).
            if matches!(from_kind, TyKind::Class(..)) && matches!(to_kind, TyKind::Class(..)) {
                return Some(self.cx.mk(TyKind::Optional(of)));
            }
            // A class source into an *interface* target passes the same identity test,
            // but its payload is the interface *value* (the object plus an itable) and
            // that itable belongs to the value's **dynamic** class, which a statically
            // built value cannot name: the object header records only its own class's
            // vtable, so reaching the right itable needs the interface representation's
            // own link. Refused loudly rather than emitted with the static class's
            // itable - a **decision** of Phase 52 §2.7 item 5, not a missing feature.
            if matches!(from_kind, TyKind::Class(..)) && matches!(to_kind, TyKind::Interface(..)) {
                self.errors.push(
                    Diagnostic::error(
                        "E0302",
                        "`try_cast` to an interface target is refused: the accepted object's \
                         itable belongs to its dynamic class, which a statically built value \
                         does not carry (Phase 52 §2.7 item 5)",
                    )
                    .with_primary(span, "interface target refused"),
                );
                return Some(self.cx.error());
            }
            // §49's direction — from an *interface* value — is the `is` test that
            // already reads the value's itable plus the object that value carries.
            if matches!(from_kind, TyKind::Interface(..)) && matches!(to_kind, TyKind::Class(..)) {
                return Some(self.cx.mk(TyKind::Optional(of)));
            }
            // A *struct* target would need that object dereferenced into a struct
            // value, which the data pointer alone does not give, so it is refused.
            if matches!(from_kind, TyKind::Interface(..)) && matches!(to_kind, TyKind::Struct(..)) {
                // A struct target loads the object the interface value carries, which
                // is a *copy* of it, and §49 admits that only when the struct owns
                // nothing that must be dropped (no implicit copying of a `NeedsDrop`
                // concrete payload), so a copy-eligible struct is accepted and anything
                // else is refused loudly instead of copied.
                if !needs_drop_of(&self.cx, &self.tables, &self.struct_instances, of) {
                    return Some(self.cx.mk(TyKind::Optional(of)));
                }
                self.errors.push(
                    Diagnostic::error(
                        "E0302",
                        "`try_cast` to a struct target needs a copy-eligible struct (52C §49)",
                    )
                    .with_primary(span, "owns state that must be dropped"),
                );
                return Some(self.cx.error());
            }
            if !matches!(
                from_kind,
                TyKind::Int(_) | TyKind::Uint(_) | TyKind::Float(_)
            ) {
                self.errors.push(
                    Diagnostic::error("E0302", "`try_cast` requires a numeric value")
                        .with_primary(args[0].span, "not an integer"),
                );
                return Some(self.cx.error());
            }
            // §50–53: a *fieldless `@repr` enum* is the other admissible target — the
            // checked representation → enum conversion — and it takes an integer
            // source, so an integer the enum does not name is `none` rather than an
            // error. A payload-carrying enum, or one without an integer
            // representation, is not eligible (§53), and neither is the reverse
            // direction (an enum *source*, whose accessor 52C-R2 owns).
            let to_enum = match &to_kind {
                TyKind::Enum(def, _) => enum_repr(&self.tables, *def).is_some(),
                _ => false,
            };
            if !matches!(to_kind, TyKind::Int(_) | TyKind::Uint(_) | TyKind::Float(_)) && !to_enum {
                self.errors.push(
                Diagnostic::error(
                    "E0302",
                    "`try_cast` requires a numeric target type or a fieldless `@repr` enum (§53)",
                )
                    .with_primary(span, "not an integer"),
            );
                return Some(self.cx.error());
            }
            if to_enum && !matches!(from_kind, TyKind::Int(_) | TyKind::Uint(_)) {
                self.errors.push(
                    Diagnostic::error("E0302", "an enum target requires an integer value")
                        .with_primary(args[0].span, "not an integer"),
                );
                return Some(self.cx.error());
            }
            // 52B §37: the *exact* integer-to-float direction, which §37 requires for the
            // pairs whose whole domain is not exactly representable (`i32 → f32`, `i64 →
            // f64`, `u64 → f64`). It needs no admission here: §19's exactness is the test
            // the lowering emits — the converted float must convert back to the same
            // integer — so the pair falls through to the same `T?` result as every other.
            return Some(self.cx.mk(TyKind::Optional(of)));
        }
        if name == "wrapping_cast" {
            // Phase 52 52B (§24): the intentional **modular** conversion — the
            // value modulo `T`'s width, so a narrowing discards the high bits
            // *by design* (the named policy §23 requires) and a widening
            // reinterprets the same bit pattern in `T`. It is total, so the
            // result is `T` rather than `T?`. §24 defines no floating-point
            // wrapping, so a float operand or target is E0302.
            if args.len() != 1 {
                self.errors.push(
                    Diagnostic::error("E0307", "`wrapping_cast` takes 1 argument")
                        .with_primary(span, "wrong number of arguments"),
                );
                return Some(self.cx.error());
            }
            // A bare numeric literal is defaulted before its kind is read.
            let checked = self.check_expr(&args[0]);
            let from = self.default_numeric(checked);
            if !matches!(
                self.cx.kind(self.cx.resolve(from)),
                TyKind::Int(_) | TyKind::Uint(_)
            ) {
                self.errors.push(
                    Diagnostic::error("E0302", "`wrapping_cast` requires an integer value")
                        .with_primary(args[0].span, "not an integer"),
                );
                return Some(self.cx.error());
            }
            if !matches!(
                self.cx.kind(self.cx.resolve(of)),
                TyKind::Int(_) | TyKind::Uint(_)
            ) {
                self.errors.push(
                    Diagnostic::error("E0302", "`wrapping_cast` requires an integer target type")
                        .with_primary(span, "not an integer"),
                );
                return Some(self.cx.error());
            }
            return Some(of);
        }
        if name == "saturating_cast" {
            // Phase 52 52B (§29–§31): the intentional **clamping** conversion —
            // the value pinned into `T`'s range instead of failing. It is total, so
            // the result is `T`. An integer *target* is required (a float target is
            // §32's `round_cast`), and the operand may be a float: §30's composition
            // `saturating_cast<i32>(value.trunc())` is exactly that, and §31 fixes
            // the infinity and unsigned cases while leaving NaN the one open policy
            // (the lowering records the choice it makes).
            if args.len() != 1 {
                self.errors.push(
                    Diagnostic::error("E0307", "`saturating_cast` takes 1 argument")
                        .with_primary(span, "wrong number of arguments"),
                );
                return Some(self.cx.error());
            }
            // A bare numeric literal is defaulted before its kind is read.
            let checked = self.check_expr(&args[0]);
            let from = self.default_numeric(checked);
            if !matches!(
                self.cx.kind(self.cx.resolve(from)),
                TyKind::Int(_) | TyKind::Uint(_) | TyKind::Float(_)
            ) {
                self.errors.push(
                    Diagnostic::error("E0302", "`saturating_cast` requires a numeric value")
                        .with_primary(args[0].span, "not an integer"),
                );
                return Some(self.cx.error());
            }
            if !matches!(
                self.cx.kind(self.cx.resolve(of)),
                TyKind::Int(_) | TyKind::Uint(_)
            ) {
                self.errors.push(
                    Diagnostic::error("E0302", "`saturating_cast` requires an integer target type")
                        .with_primary(span, "not an integer"),
                );
                return Some(self.cx.error());
            }
            return Some(of);
        }
        if name == "round_cast" {
            // Phase 52 52B (§32–33): the **representational-rounding** conversion.
            // Its destination is a floating-point type — a narrower one accepts the
            // target's own rounding (the default ties-to-even §32 recommends, which
            // is what the hardware conversion does) and a wider one is exact — and
            // its source may be an integer, which is the route §32 gives for a value
            // an exact coercion cannot carry. §33 keeps it distinct from
            // float-to-int rounding: `round_cast<i32>(3.9)` is not this form.
            if args.len() != 1 {
                self.errors.push(
                    Diagnostic::error("E0307", "`round_cast` takes 1 argument")
                        .with_primary(span, "wrong number of arguments"),
                );
                return Some(self.cx.error());
            }
            let checked = self.check_expr(&args[0]);
            let from = self.default_numeric(checked);
            if !matches!(
                self.cx.kind(self.cx.resolve(from)),
                TyKind::Int(_) | TyKind::Uint(_) | TyKind::Float(_)
            ) {
                self.errors.push(
                    Diagnostic::error("E0302", "`round_cast` requires a numeric value")
                        .with_primary(args[0].span, "not numeric"),
                );
                return Some(self.cx.error());
            }
            if !matches!(self.cx.kind(self.cx.resolve(of)), TyKind::Float(_)) {
                self.errors.push(
                    Diagnostic::error(
                        "E0302",
                        "`round_cast` requires a floating-point target type",
                    )
                    .with_primary(span, "not a floating-point type"),
                );
                return Some(self.cx.error());
            }
            return Some(of);
        }
        None
    }

    /// Runtime type descriptors and `distinct`/`underlying` (Phases 35, 38 and 39).
    ///
    /// Extracted verbatim from `check_type_member` (CR-ty-14): `Some(ty)` when one of its
    /// forms applies, `None` to let the caller continue.
    pub(crate) fn check_type_member_descriptors(
        &mut self,
        name: &str,
        of: TyId,
        args: &[Expr],
        span: Span,
    ) -> Option<TyId> {
        // Runtime `TypeInfo<T>` descriptor pointer: `Ptr<i64>` to the emitted
        // `{ id, size, alignment, flags, move_fn, drop_fn }` global.
        if name == "typeinfo" {
            if !args.is_empty() {
                self.errors.push(
                    Diagnostic::error("E3506", "`typeinfo::<T>()` takes no value arguments")
                        .with_primary(span, "wrong arity"),
                );
                return Some(self.cx.error());
            }
            if self.reject_incomplete_receiver(of, span, "typeinfo") {
                return Some(self.cx.error());
            }
            let i64ty = self.cx.i64_id();
            return Some(self.cx.mk(TyKind::Ptr(i64ty)));
        }
        // Runtime `ReflectionData<T>` descriptor pointer: `Ptr<i64>` to the
        // emitted `tn_reflection_<T>` global (on demand, `@reflect`-gated).
        if name == "reflection" {
            if !args.is_empty() {
                self.errors.push(
                    Diagnostic::error("E3506", "`reflection::<T>()` takes no value arguments")
                        .with_primary(span, "wrong arity"),
                );
                return Some(self.cx.error());
            }
            let reflected = type_def(&self.cx, of)
                .map(|def| self.tables.reflect.contains(&def))
                .unwrap_or(false);
            if !reflected {
                self.errors.push(
                    Diagnostic::error(
                        "E3802",
                        "`reflection` requires the type to be marked `@reflect`",
                    )
                    .with_primary(span, "not reflected"),
                );
                return Some(self.cx.error());
            }
            if self.reject_incomplete_receiver(of, span, "reflection") {
                return Some(self.cx.error());
            }
            // Only aggregates with a concrete field layout expose a reflection
            // descriptor (P0-2); enums and other kinds take this error path.
            // Phase 38 rev 7: this is E3804, not the incomplete-type E3801.
            match self.cx.kind(self.cx.resolve(of)).clone() {
                TyKind::Struct(..) | TyKind::Class(..) | TyKind::Distinct(..) => {}
                _ => {
                    self.errors.push(
                        Diagnostic::error(
                            "E3804",
                            "`reflection` requires a type with a concrete field layout",
                        )
                        .with_primary(span, "no concrete layout"),
                    );
                    return Some(self.cx.error());
                }
            }
            let i64ty = self.cx.i64_id();
            return Some(self.cx.mk(TyKind::Ptr(i64ty)));
        }
        // `distinct::<D>(x)` / `underlying::<D>(x)`: explicit strong-type
        // construction and unwrapping (ABI-equal, no implicit coercion).
        if name == "distinct" || name == "underlying" {
            if args.len() != 1 {
                self.errors.push(
                Diagnostic::error(
                    "E3506",
                    format!("`{name}` takes exactly one value argument: `T.distinct(x)` or `x.underlying()`"),
                )
                .with_primary(span, "wrong arity"),
            );
                return Some(self.cx.error());
            }
            let distinct_def = type_def(&self.cx, of);
            let base = distinct_def.and_then(|def| self.tables.distinct_base.get(&def).copied());
            let Some(base) = base else {
                self.errors.push(
                    Diagnostic::error(
                        "E3902",
                        "`T.distinct(x)` requires `T` to be a `distinct` type",
                    )
                    .with_primary(span, "not a distinct type"),
                );
                return Some(self.cx.error());
            };
            let actual = self.check_expr(&args[0]);
            if name == "distinct" {
                // A39-03 (P39.2.3): a value of *another* `distinct` type is the
                // strong-type conversion failure, not a plain type mismatch; name
                // both types instead of a generic E0301.
                let actual_def = type_def(&self.cx, actual);
                if let Some(other) = actual_def {
                    if Some(other) != distinct_def && self.tables.distinct_base.contains_key(&other)
                    {
                        let target_name = distinct_def
                            .map(|def| self.defs.get(def).name.to_string())
                            .unwrap_or_default();
                        let other_name = self.defs.get(other).name.to_string();
                        self.errors.push(
                        Diagnostic::error(
                            "E3902",
                            format!(
                                "`{target_name}.distinct(x)` cannot take a `{other_name}` value: two `distinct` types have no implicit conversion"
                            ),
                        )
                        .with_primary(
                            args[0].span,
                            format!("this value has type `{other_name}`"),
                        ),
                    );
                        return Some(self.cx.error());
                    }
                }
                self.expect(actual, base, args[0].span);
                return Some(of);
            }
            self.expect(actual, of, args[0].span);
            return Some(base);
        }
        None
    }

    /// Receiver-less (associated) functions called on a type or a bounded generic parameter (Phases 48 and 52).
    ///
    /// Extracted verbatim from `check_type_member` (CR-ty-14): `Some(ty)` when one of its
    /// forms applies, `None` to let the caller continue.
    pub(crate) fn check_type_member_receiverless(
        &mut self,
        name: &str,
        of: TyId,
        args: &[Expr],
        span: Span,
        node: NodeId,
    ) -> Option<TyId> {
        // Phase 48 rev 9: an extension function declared without a receiver is
        // an associated function, called directly on the type
        // (`Type.name(args)`) — the spelling the Phase 50 library surface uses
        // for constructors (`Layout.new`). Like a qualified extension call
        // (`Name.method(recv, …)`) it selects the declaration directly, so
        // receiver-dot activation does not gate it.
        // Phase 52 rev 2 (A52-08): a primitive implements an interface too
        // (`i32 implements Default`), so the associated-function owner is the
        // builtin type's def when the receiver has no nominal one. Without this
        // `i32.zero()` was E3506 while a user struct resolved.
        let owner = type_def(&self.cx, of).or_else(|| {
            crate::tables::builtin_type_def(self.defs, self.cx.kind(self.cx.resolve(of)))
        });
        if let Some(def) = owner {
            let static_mdef = self
                .tables
                .extension_candidates
                .get(&(def, symbol::sym(name)))
                .and_then(|candidates| {
                    candidates
                        .iter()
                        .find(|mdef| self.tables.static_methods.contains(mdef))
                        .copied()
                });
            if let Some(mdef) = static_mdef {
                return Some(
                    self.check_static_extension_call(name, mdef, of, args, span, node, None),
                );
            }
        }
        // Phase 52 rev 2 (A52-08): a receiver-less method of an `implements` block, called on
        // the type: `C.default()`.
        if let Some(def) = owner {
            if let Some(mdef) = self
                .tables
                .assoc_functions
                .get(&(def, symbol::sym(name)))
                .copied()
            {
                return Some(
                    self.check_static_extension_call(name, mdef, of, args, span, node, None),
                );
            }
        }
        // Phase 52 rev 2 (A52-08): `T.name(args)` on a generic parameter whose bound declares a
        // receiver-less method (`T: Default` and `T.default()`). The call is resolved to the
        // implementer's method per monomorphized instance (`Callee::Bound`, no receiver).
        if let TyKind::Param(param) = self.cx.kind(self.cx.resolve(of)).clone() {
            if let Some(bounds) = self.tables.param_bounds.get(&param).cloned() {
                for iface in bounds {
                    let Some(im) = self.find_interface_method(iface, &symbol::sym(name)) else {
                        continue;
                    };
                    if !self.tables.static_methods.contains(&im.def) {
                        continue;
                    }
                    self.reject_trusted_access_call(im.def, span);
                    if !im.sig.generics.is_empty() {
                        self.errors.push(
                            Diagnostic::error(
                                "E4810",
                                format!(
                                    "generic interface method `{name}` cannot be called through a \
                                 `T: I` static bound yet (I1-C deferral)"
                                ),
                            )
                            .with_primary(span, "generic interface method on a bound"),
                        );
                        return Some(self.cx.error());
                    }
                    let mut self_map: HashMap<DefId, TyId> = HashMap::new();
                    if let (Some(params), Some(args)) = (
                        self.tables.interface_generics.get(&iface).cloned(),
                        self.tables.param_bound_args.get(&(param, iface)).cloned(),
                    ) {
                        for (iface_param, arg) in params.iter().zip(args.iter()) {
                            self_map.insert(*iface_param, *arg);
                        }
                    }
                    if let Some(self_param) = self.res.method_self.get(&im.def).copied() {
                        self_map.insert(self_param, self.cx.mk(TyKind::Param(param)));
                    }
                    let arg_params: Vec<TyId> = im
                        .sig
                        .params
                        .iter()
                        .map(|p| self.substitute(*p, &self_map))
                        .collect();
                    if arg_params.len() != args.len() {
                        self.errors.push(
                            Diagnostic::error(
                                "E0303",
                                format!(
                                    "`{name}` takes {} argument(s) but {} were supplied",
                                    arg_params.len(),
                                    args.len()
                                ),
                            )
                            .with_primary(span, "wrong number of arguments"),
                        );
                        return Some(self.cx.error());
                    }
                    for (index, (arg, param_ty)) in args.iter().zip(arg_params.iter()).enumerate() {
                        let access = im.sig.param_access.get(index).copied();
                        self.check_arg_coerced(arg, *param_ty, arg.span, access);
                    }
                    self.bound_calls
                        .insert(node, (param, iface, symbol::sym(name)));
                    self.static_bound_calls.insert(node);
                    self.method_use_defs.insert(node, im.def);
                    let ret = self.substitute(im.sig.ret, &self_map);
                    self.types.insert(node, ret);
                    return Some(ret);
                }
            }
        }
        None
    }
}
