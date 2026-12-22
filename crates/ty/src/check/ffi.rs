//! FFI and function-pointer validation.
//!
//! Extracted verbatim from `check/mod.rs` (CR-ty-14); the methods are one
//! coherent group and stay inherent methods on `Checker`.

use super::*;

impl<'a> Checker<'a> {
    /// Phase 49A FFI/ABI validation (spec Ã‚Â§2Ã¢â‚¬â€œÃ‚Â§3): records `extern(ABI)`
    /// declarations, validates direct-value compatibility and `@repr(C)` /
    /// `@opaque` placement, and reports duplicate linker symbols (**E4903**).
    ///
    /// Runs after [`Self::check_items`] so every signature and record field is
    /// resolved.
    /// Phase 49 P49.3.4.9 (A49-12, A49-13): each ordinary-position function-pointer
    /// type has its parameter and return types checked. An `extern(C)` one is checked
    /// in both directions and reports the code of its first failing direction,
    /// outbound before inbound; an `extern(native)` one is checked against the narrow
    /// native direct set (P49.5.4.3), direction-free, as on an `extern` declaration.
    pub(crate) fn validate_ordinary_fnptrs(&mut self) {
        for site in std::mem::take(&mut self.fnptr_sites) {
            let TyKind::Func(sig) = self.cx.kind(site.ty).clone() else {
                continue;
            };
            let native = sig.abi == FunctionAbi::Native;
            let positions = sig
                .params
                .iter()
                .zip(site.param_spans.iter())
                .enumerate()
                .map(|(index, (ty, span))| {
                    (
                        *ty,
                        *span,
                        crate::abi::Position::Parameter,
                        sig.param_access.get(index).copied(),
                    )
                })
                .chain(std::iter::once((
                    sig.ret,
                    site.ret_span,
                    crate::abi::Position::Return,
                    None,
                )));
            for (ty, span, pos, access) in positions.collect::<Vec<_>>() {
                let reject = if sig.abi == FunctionAbi::Public {
                    crate::public_abi::fnptr_position_error(
                        &self.cx,
                        &self.tables,
                        ty,
                        pos == crate::abi::Position::Return,
                        access,
                    )
                } else if native {
                    crate::abi::native_direct(&self.cx, ty).err()
                } else {
                    crate::abi::ordinary_position_error(&self.cx, &self.tables, ty, pos)
                };
                if let Some(reject) = reject {
                    self.errors.push(
                        Diagnostic::error(reject.code, reject.message).with_primary(span, "here"),
                    );
                }
            }
        }
    }

    pub(crate) fn validate_ffi(&mut self, krate: &Crate) {
        self.reject_opaque_storage_positions(krate);
        // E4902: `@symbol`/`@opaque`/`@repr` placement across all declaration
        // kinds (finding 3). Per-declaration misuse is reported by the
        // specialized validators below, so this pass is placement-only.
        crate::abi::validate_attribute_placement(&krate.items, &mut self.errors);
        // Phase 49A Ã‚Â§3.8 (P49-15): v1 supports exactly the two host-aligned
        // x86-64 profiles. Any other target that reaches an FFI boundary is
        // E4909; a program with no `extern(ABI)` declaration is unaffected.
        let target_profile = crate::abi::TargetProfile::of_triple(self.target_triple.as_deref());
        let unsupported_target = target_profile.is_none();
        let mut public_registry = crate::public_abi::PublicRegistry::default();
        // Phase 53 Ã‚Â§2.15: `@repr(public)` records, validated once; a function
        // signature refers to them by `DefId`.
        let declared_records: HashSet<DefId> = krate
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Struct(d)
                    if d.attributes
                        .iter()
                        .any(|a| a.path.as_ref() == "repr" && repr_has(a, "public")) =>
                {
                    self.res.def_of(d.id)
                }
                Item::Enum(d)
                    if d.attributes
                        .iter()
                        .any(|a| a.path.as_ref() == "repr" && repr_has(a, "public")) =>
                {
                    self.res.def_of(d.id)
                }
                _ => None,
            })
            .collect();
        for item in &krate.items {
            let (attrs, span) = match item {
                Item::Struct(d) => (&d.attributes, d.span),
                Item::Enum(d) => (&d.attributes, d.span),
                Item::Class(d) => (&d.attributes, d.span),
                _ => continue,
            };
            if !attrs
                .iter()
                .any(|a| a.path.as_ref() == "repr" && repr_has(a, "public"))
            {
                continue;
            }
            match item {
                Item::Struct(decl) => {
                    let Some(def) = self.res.def_of(decl.id) else {
                        continue;
                    };
                    let fields = self
                        .tables
                        .struct_fields
                        .get(&def)
                        .cloned()
                        .unwrap_or_default();
                    if crate::public_abi::validate_public_record(
                        &self.cx,
                        &declared_records,
                        &fields,
                        decl,
                        &mut self.errors,
                    ) {
                        self.tables.public_records.insert(def);
                    }
                }
                Item::Enum(decl) => {
                    let Some(def) = self.res.def_of(decl.id) else {
                        continue;
                    };
                    let variants = self
                        .tables
                        .enum_variants
                        .get(&def)
                        .cloned()
                        .unwrap_or_default();
                    let values: Vec<i64> = variants
                        .iter()
                        .enumerate()
                        .map(|(k, v)| {
                            self.tables
                                .variant_discriminants
                                .get(v)
                                .copied()
                                .unwrap_or(k as i64)
                        })
                        .collect();
                    let has_repr = self.tables.enum_repr.contains_key(&def);
                    if crate::public_abi::validate_public_enum(decl, has_repr, &mut self.errors) {
                        self.tables.public_records.insert(def);
                        self.tables.public_enum_values.insert(def, values);
                    }
                }
                _ => self.errors.push(
                    Diagnostic::error(
                        "E3202",
                        "`@repr(public)` applies to a struct declaration (Phase 53 Ã‚Â§2.15)",
                    )
                    .with_primary(span, "not a struct"),
                ),
            }
        }
        // After the `@repr(public)` records and enums are known: a public pointer type in
        // a body (`bind<extern(public) function(Mode) -> i32>`) names them.
        self.validate_ordinary_fnptrs();
        for item in &krate.items {
            match item {
                Item::Fn(decl) => {
                    if decl.extern_abi.is_none() {
                        continue;
                    }
                    if unsupported_target {
                        self.errors.push(crate::abi::unsupported_target(
                            self.target_triple.as_deref(),
                            decl.span,
                        ));
                        // The boundary's direct types are target-dependent, so
                        // they are not validated against a profile v1 does not
                        // support; E4909 is the single primary diagnostic.
                        continue;
                    }
                    let Some(def) = self.res.def_of(decl.id) else {
                        continue;
                    };
                    if decl.is_async {
                        self.errors.push(
                            Diagnostic::error("E4901", "async functions cannot use a foreign ABI")
                                .with_primary(decl.span, "a cold Task cannot cross this ABI"),
                        );
                    }
                    let abi = decl.extern_abi.unwrap();
                    let symbol = if abi == ExternAbi::Public {
                        crate::public_abi::link_symbol(decl)
                    } else {
                        match crate::abi::symbol_of(decl) {
                            Ok(s) => s,
                            // Misuse is reported by `validate_extern_fn` as E4902;
                            // fall back to the source name for the table.
                            Err(_) => decl.name.to_string(),
                        }
                    };
                    // Phase 49 rev 19 addendum (E4925): a bodyful definition may
                    // not take the C entry symbol `main` or a `tn_` name reserved
                    // for the compiler and runtime. Imports are not checked.
                    // A derived public symbol (Phase 53 Ã‚Â§2.14) lives in the
                    // compiler's own `tn_public.` namespace; only an `@symbol`
                    // override of a public function is subject to the rule.
                    let reserved_applies =
                        abi != ExternAbi::Public || crate::public_abi::has_symbol_override(decl);
                    if decl.has_body
                        && reserved_applies
                        && (symbol == "main" || symbol.starts_with("tn_"))
                    {
                        self.errors.push(
                            Diagnostic::error(
                                "E4925",
                                format!(
                                    "the linker symbol `{symbol}` of a bodyful `extern` \
                                     definition is reserved: `main` is the C entry point and \
                                     `tn_` names belong to the compiler and runtime"
                                ),
                            )
                            .with_primary(decl.span, "reserved linker symbol"),
                        );
                    }
                    let (params, ret) = match self.tables.fn_sigs.get(&def).cloned() {
                        Some(sig) => (sig.params, sig.ret),
                        None => (Vec::new(), self.cx.unit()),
                    };
                    if abi == ExternAbi::Public {
                        crate::public_abi::validate_public_fn(
                            &self.cx,
                            &self.tables,
                            decl,
                            &params,
                            ret,
                            self.res.def_package.get(&def).map(String::as_str),
                            &mut public_registry,
                            &mut self.errors,
                        );
                    } else {
                        crate::abi::validate_extern_fn(
                            &self.cx,
                            &self.tables,
                            decl,
                            &params,
                            ret,
                            &mut self.errors,
                        );
                    }
                    if abi == ExternAbi::Public && decl.has_body {
                        if let crate::public_abi::AbiAttr::Valid(identity, _) =
                            crate::public_abi::read_abi_attribute(&decl.attributes)
                        {
                            self.tables.public_members.insert(
                                def,
                                crate::public_manifest::PublicMember {
                                    identity,
                                    name: decl.name.to_string(),
                                },
                            );
                        }
                    }
                    self.tables.extern_fns.insert(
                        def,
                        ExternFn {
                            abi,
                            symbol,
                            is_import: !decl.has_body,
                            params,
                            ret,
                        },
                    );
                }
                Item::Global(decl) => {
                    if decl.extern_abi.is_none() {
                        continue;
                    }
                    if unsupported_target {
                        self.errors.push(crate::abi::unsupported_target(
                            self.target_triple.as_deref(),
                            decl.span,
                        ));
                        continue;
                    }
                    let Some(def) = self.res.def_of(decl.id) else {
                        continue;
                    };
                    let abi = decl.extern_abi.unwrap();
                    let symbol = match crate::abi::symbol_of_global(decl) {
                        Ok(s) => s,
                        // Misuse is reported by `validate_extern_global` as
                        // E4902; fall back to the source name for the table.
                        Err(_) => decl.name.to_string(),
                    };
                    let ty = self
                        .tables
                        .global_tys
                        .get(&def)
                        .copied()
                        .unwrap_or_else(|| self.cx.unit());
                    crate::abi::validate_extern_global(
                        &self.cx,
                        &self.tables,
                        decl,
                        ty,
                        &mut self.errors,
                    );
                    self.tables
                        .extern_globals
                        .insert(def, ExternGlobal { abi, symbol, ty });
                }
                Item::Struct(decl) => {
                    let Some(def) = self.res.def_of(decl.id) else {
                        continue;
                    };
                    let repr_c = crate::abi::is_repr_c(&decl.attributes);
                    let opaque = crate::abi::validate_opaque_record(
                        decl.span,
                        &decl.attributes,
                        !decl.fields.is_empty(),
                        &mut self.errors,
                    );
                    if opaque {
                        self.tables.struct_opaque.insert(def);
                    }
                    // A generic `@repr(C)` record's fields cannot be validated
                    // against concrete substitutions here, so it is **not**
                    // recorded as C-repr: its instances therefore cannot be
                    // accepted as direct C values (finding 4).
                    if repr_c && decl.generics.is_empty() {
                        self.tables.struct_repr_c.insert(def);
                        let fields = self
                            .tables
                            .struct_fields
                            .get(&def)
                            .cloned()
                            .unwrap_or_default();
                        let spans: Vec<Span> = decl.fields.iter().map(|f| f.span).collect();
                        crate::abi::validate_repr_c_record(
                            &self.cx,
                            &self.tables,
                            &self.struct_instances,
                            decl.span,
                            &fields,
                            &spans,
                            &mut self.errors,
                        );
                    }
                }
                _ => {}
            }
        }
        // Ã‚Â§2.9 (rev 19, A49-17): every linker-visible declaration occupies its
        // symbol: an `extern(ABI)` function (a bodyless import or a bodyful
        // definition, which is `ExternalExport`) or a foreign global. Its symbol
        // is the `@symbol` value when present, else the declaration name. Two
        // such declarations with one symbol in one link unit are E4903, once per
        // pair, at the later declaration in source order.
        let mut decls = Vec::new();
        for (def, info) in &self.tables.extern_fns {
            decls.push((self.defs.get(*def).span, info.symbol.clone(), *def));
        }
        for (def, info) in &self.tables.extern_globals {
            decls.push((self.defs.get(*def).span, info.symbol.clone(), *def));
        }
        decls.sort_by_key(|(span, _, def)| (span.src, span.lo, def.0));
        let mut collisions = Vec::new();
        for j in 0..decls.len() {
            for i in 0..j {
                if decls[i].1 == decls[j].1 {
                    collisions.push((decls[j].0, decls[j].1.clone(), decls[i].2));
                }
            }
        }
        for (span, symbol, earlier) in collisions {
            let earlier_name = self.defs.get(earlier).name.to_string();
            self.errors.push(
                Diagnostic::error(
                    "E4903",
                    format!(
                        "duplicate linker symbol `{symbol}` within one link unit: \
                         `{earlier_name}` already declares it"
                    ),
                )
                .with_primary(span, "second declaration of this symbol"),
            );
        }
    }
}
