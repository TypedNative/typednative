//! Attribute validation (`@repr`, `@align`, placement rules).
//!
//! Extracted verbatim from `check/mod.rs` (CR-ty-14); the methods are one
//! coherent group and stay inherent methods on `Checker`.

use super::*;

impl<'a> Checker<'a> {
    pub(crate) fn record_effect_ceiling(&mut self, def: DefId, attrs: &[Attribute]) {
        let mut ceilings = attrs.iter().filter(|a| a.path.as_ref() == "effect_ceiling");
        let Some(attr) = ceilings.next() else {
            return;
        };
        let duplicate = ceilings.next().is_some();
        let parse = |arg: &AttributeArg| match arg {
            AttributeArg::Positional(ConstValue::Str(value)) => match value.as_str() {
                "none" => Some(EffectSet::default()),
                "may_suspend" => Some(EffectSet {
                    may_suspend: true,
                    opaque_io: false,
                }),
                "opaque_io" => Some(EffectSet {
                    may_suspend: false,
                    opaque_io: true,
                }),
                "may_suspend,opaque_io" => Some(EffectSet {
                    may_suspend: true,
                    opaque_io: true,
                }),
                _ => None,
            },
            _ => None,
        };
        let ceiling = match attr.args.as_slice() {
            [call] => parse(call).map(|call| EffectCeiling {
                call,
                latent: EffectSet::default(),
            }),
            [call, latent] => parse(call)
                .zip(parse(latent))
                .map(|(call, latent)| EffectCeiling { call, latent }),
            _ => None,
        };
        if let Some(ceiling) = ceiling.filter(|_| !duplicate) {
            self.tables.effect_ceilings.insert(def, ceiling);
        } else {
            self.errors.push(Diagnostic::error("E4722", "`@effect_ceiling` requires one or two positional strings: `none`, `may_suspend`, `opaque_io`, or `may_suspend,opaque_io`; declare it only once")
                .with_primary(attr.span, "malformed effect ceiling"));
        }
    }

    pub(crate) fn reject_effect_ceiling_placement(&mut self, attrs: &[Attribute]) {
        for attr in attrs.iter().filter(|a| a.path.as_ref() == "effect_ceiling") {
            self.errors.push(
                Diagnostic::error(
                    "E4722",
                    "`@effect_ceiling` is only valid on callable declarations",
                )
                .with_primary(attr.span, "unsupported placement"),
            );
        }
    }

    pub(crate) fn record_experimental_opts(&mut self, def: DefId, attrs: &[Attribute]) {
        for arg in attrs
            .iter()
            .filter(|a| a.path.as_ref() == "experimental_opt")
            .flat_map(|a| &a.args)
        {
            if let AttributeArg::Positional(ConstValue::Symbol(name)) = arg {
                match name.as_ref() {
                    "dynamic_loop" => {
                        self.tables.experimental_dynamic_loop.insert(def);
                    }
                    "owner_return_slots" => {
                        self.tables.experimental_owner_return_slots.insert(def);
                    }
                    _ => {}
                }
            }
        }
    }
    pub(crate) fn reject_experimental_placement(&mut self, attr: &Attribute) {
        self.errors.push(
            Diagnostic::error(
                "E3211",
                "`@experimental_opt` is only valid on function/method declarations",
            )
            .with_primary(attr.span, "unsupported placement"),
        );
    }

    /// The primitive integer type, bit width, and signedness for an explicit
    /// enum representation name (`i8`..`i64`, `u8`..`u64`), or `None` for any
    /// other `@repr` argument.
    pub(crate) fn repr_int_ty(&mut self, name: &str) -> Option<(TyId, u32, bool)> {
        Some(match name {
            "i8" => (self.cx.mk(TyKind::Int(IntTy::I8)), 8, true),
            "i16" => (self.cx.mk(TyKind::Int(IntTy::I16)), 16, true),
            "i32" => (self.cx.mk(TyKind::Int(IntTy::I32)), 32, true),
            "i64" => (self.cx.mk(TyKind::Int(IntTy::I64)), 64, true),
            "u8" => (self.cx.mk(TyKind::Uint(UintTy::U8)), 8, false),
            "u16" => (self.cx.mk(TyKind::Uint(UintTy::U16)), 16, false),
            "u32" => (self.cx.mk(TyKind::Uint(UintTy::U32)), 32, false),
            "u64" => (self.cx.mk(TyKind::Uint(UintTy::U64)), 64, false),
            _ => return None,
        })
    }

    /// Phase 32 rev 10: `@global_allocator` is only valid on a top-level `let`.
    /// This helper covers item kinds whose attributes are not run through
    /// [`Self::validate_attrs_for`] (a `const`, a `distinct`).
    pub(crate) fn reject_global_allocator_attr(&mut self, attrs: &[Attribute]) {
        self.reject_effect_ceiling_placement(attrs);
        for attr in attrs {
            if attr.path.as_ref() == "experimental_opt" {
                self.reject_experimental_placement(attr);
            }
            if attr.path.as_ref() == "global_allocator" {
                self.errors.push(
                    Diagnostic::error(
                        "E3207",
                        "`@global_allocator` is only valid on a top-level `let` (Phase 32 §5.5)",
                    )
                    .with_primary(attr.span, "unsupported placement"),
                );
            }
        }
    }

    pub(crate) fn validate_block_attrs(&mut self, block: &Block) {
        for stmt in &block.stmts {
            match &stmt.kind {
                StmtKind::Let { attributes, .. } => {
                    // The placement rule for `@align` is enforced by `check_stmt`
                    // (`validate_let_attrs`), which sees every `let` including a
                    // `static let`; this pre-pass validates the other attributes.
                    // `@global_allocator` is also the `let` path's (E3207), so it
                    // is filtered here to keep one diagnostic per mistake.
                    let attrs: Vec<Attribute> = attributes
                        .iter()
                        .filter(|a| a.path.as_ref() != "global_allocator")
                        .cloned()
                        .collect();
                    let _ = self.validate_attrs(&attrs);
                }
                StmtKind::If { then, els, .. } | StmtKind::IfLet { then, els, .. } => {
                    self.validate_block_attrs(then);
                    if let Some(els) = els {
                        self.validate_stmt_attrs(els);
                    }
                }
                StmtKind::While { body, .. }
                | StmtKind::WhileLet { body, .. }
                | StmtKind::For { body, .. }
                | StmtKind::Region { body }
                | StmtKind::Parallel { body, .. } => self.validate_block_attrs(body),
                StmtKind::Match { arms, .. } => {
                    for arm in arms {
                        self.validate_block_attrs(&arm.body);
                    }
                }
                _ => {}
            }
        }
    }

    pub(crate) fn validate_stmt_attrs(&mut self, stmt: &Stmt) {
        match &stmt.kind {
            StmtKind::If { then, els, .. } | StmtKind::IfLet { then, els, .. } => {
                self.validate_block_attrs(then);
                if let Some(els) = els {
                    self.validate_stmt_attrs(els);
                }
            }
            _ => {}
        }
    }

    /// Validates a list of attributes; returns the requested alignment (if any).
    /// Compiler-known attributes are validated; unknown/library-defined
    /// attributes are preserved unless strict checking is enabled.
    ///
    /// `@fast_math` is rejected here (**E3303**, Phase 33): the only
    /// supported position is a function declaration (see
    /// [`Self::validate_fn_attrs`]).
    /// Validates a `let`'s attributes. A local `static let` is program storage
    /// with lexical scope (Phase 45), so `@align` on it is rejected exactly like
    /// a global (Phase 32 rev 5, D6/A32-03); a bare local keeps its stack-slot
    /// alignment.
    pub(crate) fn validate_let_attrs(
        &mut self,
        attrs: &[Attribute],
        storage: Option<ast::StorageIntent>,
    ) -> Option<u32> {
        // Phase 32 rev 12: deprecation marks a declaration that other code can
        // name; a local binding is not such a declaration.
        for attr in attrs {
            if attr.path.as_ref() == "deprecated" {
                self.errors.push(
                    Diagnostic::error(
                        "E3210",
                        "`@deprecated` is only valid on a top-level or member declaration, \
                         not a local binding",
                    )
                    .with_primary(attr.span, "local binding"),
                );
            }
        }
        if matches!(storage, Some(ast::StorageIntent::Static)) {
            self.validate_attrs_for(attrs, false, false, false, false, false)
        } else {
            self.validate_attrs(attrs)
        }
    }

    pub(crate) fn validate_attrs(&mut self, attrs: &[Attribute]) -> Option<u32> {
        self.validate_attrs_for(attrs, false, false, true, false, false)
    }

    /// A top-level `let` (Phase 44 §24): the only position where
    /// `@global_allocator` is valid.
    pub(crate) fn validate_global_attrs(&mut self, attrs: &[Attribute]) -> Option<u32> {
        self.validate_attrs_for(attrs, false, false, false, false, true)
    }

    /// As [`Self::validate_attrs`], for a nominal type declaration (`struct`):
    /// admits the Phase 36 type attributes (`@fixed_address`, `@fixed_after_pin`,
    /// `@reflect`, `@type_guid`), which are E3606 anywhere else.
    pub(crate) fn validate_type_decl_attrs(&mut self, attrs: &[Attribute]) -> Option<u32> {
        self.validate_attrs_for(attrs, false, false, true, true, false)
    }

    /// Phase 36 rev 5 (E3606): the type-only attributes on a declaration that is
    /// not a `struct`, `class`, `enum` or `distinct` (a method, an extension method).
    pub(crate) fn reject_type_attrs(&mut self, attrs: &[Attribute]) {
        for attr in attrs {
            if matches!(
                attr.path.to_string().as_str(),
                "fixed_after_pin" | "fixed_address" | "reflect" | "type_guid"
            ) {
                self.push_type_attr_placement(attr);
            }
        }
    }

    pub(crate) fn push_type_attr_placement(&mut self, attr: &Attribute) {
        self.errors.push(
            Diagnostic::error(
                "E3606",
                format!(
                    "`@{}` is only valid on a `struct`, `class`, `enum` or `distinct` declaration",
                    attr.path
                ),
            )
            .with_primary(attr.span, "not a type declaration"),
        );
    }

    /// As [`Self::validate_attrs`], but for a function declaration: admits
    /// `@fast_math` (Phase 33), which `collect_alignments` records into
    /// `tables.fast_math` for the backend.
    pub(crate) fn validate_fn_attrs(&mut self, attrs: &[Attribute]) -> Option<u32> {
        self.validate_attrs_for(attrs, false, true, true, false, false)
    }

    /// As [`Self::validate_attrs`], but `is_enum` admits the Phase 46/Phase 49
    /// `@repr(iN|uN)` integer representation (valid on a fieldless enum only);
    /// on any other declaration kind it stays an unknown representation
    /// (**E3202**).
    ///
    /// `allow_fast_math` admits `@fast_math` (valid on function declarations
    /// only); anywhere else it reports **E3303**, since the attribute would
    /// otherwise silently do nothing.
    ///
    /// `align_here` is `false` where `@align` is not supported (a field, a class
    /// declaration, a global): the attribute is **E3206** instead of being
    /// validated and silently discarded (Phase 32 rev 4).
    ///
    /// `type_decl` is `true` for a `struct`, `class` or `enum` declaration: the
    /// Phase 36 type attributes (`@fixed_address`, `@fixed_after_pin`, `@reflect`,
    /// `@type_guid`) are valid there and **E3606** anywhere else.
    pub(crate) fn validate_attrs_for(
        &mut self,
        attrs: &[Attribute],
        is_enum: bool,
        allow_fast_math: bool,
        align_here: bool,
        type_decl: bool,
        global_here: bool,
    ) -> Option<u32> {
        let mut align = None;
        let mut seen_global_allocator = false;
        // Only two valid option names. Keep the ordinary attribute path free
        // of per-list hash-seed initialization and allocate only on opt-in.
        let mut experimental = Vec::new();
        for attr in attrs {
            let name = attr.path.to_string();
            match name.as_str() {
                "experimental_opt" => {
                    if !allow_fast_math {
                        self.reject_experimental_placement(attr);
                        continue;
                    }
                    if attr.args.is_empty() {
                        self.errors.push(
                            Diagnostic::error(
                                "E3211",
                                "`@experimental_opt` requires at least one optimization name",
                            )
                            .with_primary(attr.span, "empty option list"),
                        );
                    }
                    for arg in &attr.args {
                        match arg {
                            AttributeArg::Positional(ConstValue::Symbol(name)) if matches!(name.as_ref(),"dynamic_loop"|"owner_return_slots") => {
                                if experimental.contains(name) {self.errors.push(Diagnostic::error("E3211",format!("repeated experimental optimization `{name}`")).with_primary(attr.span,"duplicate option"));} else {experimental.push(name.clone());}
                            }
                            _=>self.errors.push(Diagnostic::error("E3211","expected an experimental optimization name: `dynamic_loop` or `owner_return_slots`").with_primary(attr.span,"unknown or malformed option")),
                        }
                    }
                }
                "global_allocator" => {
                    // Phase 32 rev 10 / Phase 44 §24: the marker is valid on a
                    // top-level `let` only, takes no arguments, and appears once.
                    if !global_here {
                        self.errors.push(
                            Diagnostic::error(
                                "E3207",
                                "`@global_allocator` is only valid on a top-level `let` \
                                 (Phase 32 §5.5)",
                            )
                            .with_primary(attr.span, "unsupported placement"),
                        );
                    } else if !attr.args.is_empty() {
                        self.errors.push(
                            Diagnostic::error(
                                "E3207",
                                "`@global_allocator` takes no arguments (Phase 32 §5.5)",
                            )
                            .with_primary(attr.span, "unexpected arguments"),
                        );
                    } else if seen_global_allocator {
                        self.errors.push(
                            Diagnostic::error(
                                "E3207",
                                "`@global_allocator` is repeated on this declaration \
                                 (Phase 32 §5.5)",
                            )
                            .with_primary(attr.span, "repeated attribute"),
                        );
                    } else {
                        seen_global_allocator = true;
                    }
                }
                "align" => {
                    if !align_here {
                        self.errors.push(
                            Diagnostic::error(
                                "E3206",
                                "`@align` is not supported on this item (Phase 32 rev 5: a \
                                 field, a class declaration, a global, or a local `static`)",
                            )
                            .with_primary(attr.span, "unsupported placement"),
                        );
                    } else if let Some(n) = self.attr_align(attr) {
                        align = Some(n);
                    }
                }
                "repr" => self.validate_repr(attr, is_enum),
                "fast_math" => {
                    if !attr.args.is_empty() {
                        self.errors.push(
                            Diagnostic::error("E3303", "`@fast_math` takes no arguments")
                                .with_primary(attr.span, "unexpected arguments"),
                        );
                    } else if !allow_fast_math {
                        self.errors.push(
                            Diagnostic::error(
                                "E3303",
                                "`@fast_math` is only supported on function declarations (Phase 33)",
                            )
                            .with_primary(attr.span, "not a function declaration"),
                        );
                    }
                }
                "extraction_target" | "must_handle" => {
                    // Phase 46 rev 13: variant-only annotations placed anywhere
                    // the generic attribute path reaches (struct/field/enum
                    // declaration/let/function/Ã¢â‚¬Â¦) are invalid (E4606). For an
                    // enum declaration, `record_enum_attrs` already reports
                    // this, so skip here to keep one diagnostic per misuse.
                    if !is_enum {
                        self.errors.push(
                            Diagnostic::error(
                                "E4606",
                                format!("invalid attribute placement: `@{name}` is variant-only"),
                            )
                            .with_primary(attr.span, "place this attribute on an enum variant"),
                        );
                    }
                }
                "fixed_after_pin" | "fixed_address" | "reflect" | "type_guid" if !type_decl => {
                    self.push_type_attr_placement(attr);
                }
                "fixed_after_pin" | "fixed_address" | "reflect" | "type_guid" | "thread_bound"
                | "thread_safe" | "thread_follows" => {}
                // Phase 40 Ã‚Â§7 rev 9: `@trusted_access` is recognized here so
                // `--deny-unknown-attrs` accepts it; its placement (function/
                // method/struct) and its effect are recorded and checked by
                // `record_trusted_access`.
                // Placement is checked by the parser, the body by check_constant_time.
                "constant_time" => {}
                "effect_ceiling" => {
                    if !allow_fast_math {
                        self.reject_effect_ceiling_placement(std::slice::from_ref(attr));
                    }
                }
                "borrowed_resource" if !type_decl => self.push_type_attr_placement(attr),
                "trusted_access" | "borrowed_resource" => {}
                // Phase 32 rev 12: `@deprecated` is compiler-known and
                // recognized on every declaration that carries attributes. The
                // supported positions and the message shape are validated by
                // `collect_deprecations` (E3210); a local binding is rejected by
                // `validate_let_attrs`.
                "deprecated" => {}
                // Phase 49 FFI attributes: recognized here (placement is
                // validated by the 49A ABI validator, E4902).
                "symbol" | "opaque" => {}
                // Phase 53 Ã‚Â§2.14: `@abi` identifies a public declaration; its
                // placement is validated with the rest of the Public ABI surface.
                "abi" => {}
                "address_sensitive" | "non_movable" => {
                    let replacement = if name == "address_sensitive" {
                        "fixed_after_pin"
                    } else {
                        "fixed_address"
                    };
                    self.errors.push(
                        Diagnostic::error(
                            "E3605",
                            format!("`@{name}` was removed; use `@{replacement}`"),
                        )
                        .with_primary(attr.span, "removed attribute"),
                    );
                }
                _ => {
                    if self.deny_unknown_attrs {
                        self.errors.push(
                            Diagnostic::error("E3204", format!("unknown attribute `@{name}`"))
                                .with_primary(attr.span, "unknown attribute"),
                        );
                    } else if let Some(candidate) = attribute_near_miss(&name) {
                        // S24 (Phase 32 rev 8): an unknown name one edit away
                        // from a compiler-known one is most likely a typo. The
                        // attribute stays preserved (a library may declare its
                        // own); the opt-in `--deny-unknown-attrs` policy
                        // supersedes this warning with E3204.
                        self.errors.push(
                            Diagnostic::warning(
                                "W3201",
                                format!(
                                    "unknown attribute `@{name}`; did you mean `@{candidate}`?"
                                ),
                            )
                            .with_primary(attr.span, "unknown attribute")
                            .with_note(Diagnostic::note(
                                "the attribute is preserved; `--deny-unknown-attrs` makes an \
                                 unknown attribute an error (E3204)",
                            )),
                        );
                    }
                    // Otherwise: preserved silently for library consumers.
                }
            }
        }
        align
    }

    pub(crate) fn attr_align(&mut self, attr: &Attribute) -> Option<u32> {
        match attr.args.first() {
            Some(AttributeArg::Positional(ConstValue::Int(v)))
                if *v > 0 && v.count_ones() == 1 && *v <= 4096 =>
            {
                Some(*v as u32)
            }
            // Phase 32 rev 3 (D2): a page is the maximum alignment.
            Some(AttributeArg::Positional(ConstValue::Int(v))) if *v > 4096 => {
                self.errors.push(
                    Diagnostic::error(
                        "E3205",
                        format!("alignment {v} exceeds the maximum of 4096"),
                    )
                    .with_primary(attr.span, "alignment too large"),
                );
                None
            }
            Some(AttributeArg::Positional(ConstValue::Int(v))) => {
                self.errors.push(
                    Diagnostic::error(
                        "E3201",
                        format!("alignment must be a positive power of two (got {v})"),
                    )
                    .with_primary(attr.span, "invalid alignment"),
                );
                None
            }
            // A32-10: the argument is a name, not a non-integer value. Attribute
            // arguments are checked before name resolution, so a named `const`
            // cannot be used; say that instead of "requires a constant integer",
            // which the user's `const` already is (P32.2.27).
            Some(AttributeArg::Positional(ConstValue::Symbol(name))) => {
                self.errors.push(
                    Diagnostic::error(
                        "E3201",
                        format!(
                            "`@align({name})` names a constant, but an attribute argument is \
                             read before name resolution; write the value directly (for \
                             example `@align(16)`)"
                        ),
                    )
                    .with_primary(attr.span, "a named constant cannot be used here"),
                );
                None
            }
            _ => {
                self.errors.push(
                    Diagnostic::error("E3201", "`@align` requires a constant integer")
                        .with_primary(attr.span, "invalid alignment"),
                );
                None
            }
        }
    }

    pub(crate) fn validate_repr(&mut self, attr: &Attribute, is_enum: bool) {
        for arg in &attr.args {
            let name = match arg {
                AttributeArg::Positional(ConstValue::Symbol(id)) => Some(id.as_ref()),
                AttributeArg::Named {
                    value: ConstValue::Symbol(id),
                    ..
                } => Some(id.as_ref()),
                _ => None,
            };
            let int_repr = matches!(
                name,
                Some("i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64")
            );
            if matches!(
                name,
                Some("C" | "packed" | "column_major" | "row_major" | "public")
            )
                // Phase 46/Phase 49 Ã‚Â§3.2: an integer representation is valid on
                // a fieldless enum declaration only.
                || (is_enum && int_repr)
            {
                continue;
            }
            self.errors.push(
                Diagnostic::error(
                    "E3202",
                    "unknown `@repr` (expected `C`, `packed`, `column_major`, `row_major`, `public`, \
                     or an integer representation `i8`..`i64`/`u8`..`u64`)",
                )
                .with_primary(attr.span, "unknown representation"),
            );
        }
    }
}
