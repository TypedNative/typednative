//! Per-item type collection, extracted from `collect_item_types` (CR-ty-14).
//!
//! Each method is one arm of the main `match item` in `collect_item_types`, moved verbatim. The
//! order in which `collect_item_types` visits item kinds is unchanged.

use super::*;

impl<'a> Checker<'a> {
    /// Store logical output once, while exposing the cold Task at every call site.
    fn callable_result(
        &mut self,
        def: DefId,
        is_async: bool,
        output: TyId,
        access: Option<Access>,
        span: Span,
    ) -> TyId {
        if is_async {
            self.tables.async_outputs.insert(def, output);
            let qualified = match access {
                Some(access @ (Access::Read | Access::Write)) => {
                    self.cx.mk(TyKind::QualifiedOutput(output, access))
                }
                _ => output,
            };
            match self.tables.task_def {
                Some(task) => self.cx.mk(TyKind::Struct(task, vec![qualified].into())),
                None => {
                    self.errors.push(
                        Diagnostic::error("E0301", "async function requires the core.task module")
                            .with_primary(span, "load core.task before type checking"),
                    );
                    self.cx.error()
                }
            }
        } else {
            output
        }
    }

    /// Phase 41 rev 15 (BLK-3 slice 3): a receiver access may name the field it covers
    /// (`write self.velocity`). The names are resolved in `finish`, once every struct's
    /// fields are collected; here only the declaration is recorded.
    pub(crate) fn note_receiver_path(&mut self, def: DefId, params: &[Param], slot: bool) {
        let Some(first) = params.first() else {
            return;
        };
        if first.path.is_empty() {
            return;
        }
        self.pending_receiver_paths.push(PendingReceiverPath {
            def,
            names: first.path.clone(),
            access: first.access.unwrap_or(Access::Read),
            span: first.span,
            slot,
        });
    }

    /// One method declared in a type's own body -- a `class` (Phase 25) or, since
    /// S21 (Phase 24 §5.5), a `struct`.
    ///
    /// The registration is the class rule (a generic type's parameters precede
    /// the method's own generics, Phase 22 C2, the `extension<T>` order) plus the
    /// receiver-less rule the `interface`/`implements` blocks already have: a
    /// method without the `self` shorthand is an **associated function**
    /// (`Type.name(args)`), so it is `static_methods` and `assoc_functions` --
    /// the tables the type-level call resolves through.
    pub(crate) fn collect_inherent_method(&mut self, owner: DefId, method: &MethodDecl) {
        let Some(mdef) = self.res.def_of(method.id) else {
            return;
        };
        if method.body.is_none() {
            if method.overload_members.is_some() {
                self.tables
                    .methods
                    .insert((owner, method.name.clone()), mdef);
            }
            return;
        }
        let params: Vec<TyId> = method
            .params
            .iter()
            .map(|p| self.lower_type(&p.ty))
            .collect();
        let ret = match &method.ret {
            Some(ty) => self.lower_type(ty),
            None => self.cx.unit(),
        };
        let ret = self.callable_result(mdef, method.is_async, ret, method.ret_access, method.span);
        let receiverless = !method
            .params
            .first()
            .is_some_and(|p| is_self_shorthand_type(&p.ty));
        self.tables
            .methods
            .insert((owner, method.name.clone()), mdef);
        if receiverless {
            self.tables.static_methods.insert(mdef);
            self.tables
                .assoc_functions
                .insert((owner, method.name.clone()), mdef);
        }
        if let Some(access) = method.ret_access {
            self.tables.fn_ret_access.insert(mdef, access);
        }
        self.note_receiver_path(mdef, &method.params, false);
        self.tables.fn_sigs.insert(
            mdef,
            FnSig {
                abi: FunctionAbi::Internal,
                param_access: declared_param_access(&method.params),
                params,
                ret,
                // Phase 22 C2: a generic type's parameters precede the method's
                // own generics (the `extension<T>` order).
                generics: self
                    .tables
                    .struct_generics
                    .get(&owner)
                    .into_iter()
                    .flatten()
                    .copied()
                    .chain(method.generics.iter().filter_map(|g| self.res.def_of(g.id)))
                    .collect(),
            },
        );
        let param_defs: Vec<DefId> = method
            .params
            .iter()
            .filter_map(|p| self.res.def_of(p.id))
            .collect();
        self.tables.fn_param_defs.insert(mdef, param_defs);
        // Phase 48 I1-C: record a method's own `where` and generic bounds,
        // mirroring `extension`.
        if let Some(wc) = &method.where_clause {
            self.tables.where_clauses.insert(mdef, wc.clone());
        }
        for g in &method.generics {
            if let Some(gdef) = self.res.def_of(g.id) {
                self.record_bounds(gdef, g);
            }
        }
        self.record_param_access(&method.params);
        self.tables
            .method_recv_access
            .insert(mdef, method.params.first().and_then(|p| p.access));
    }

    /// A free `function`: its signature (Phase 03).
    ///
    /// One arm of `collect_item_types`, moved verbatim (CR-ty-14). Returns `false` when the
    /// function is unresolved: the caller then skips the nested-item recursion, as the original
    /// `continue` did.
    pub(crate) fn collect_fn_types(&mut self, decl: &FnDecl) -> bool {
        let def = match self.res.def_of(decl.id) {
            Some(def) => def,
            None => return false,
        };
        self.record_effect_ceiling(def, &decl.attributes);
        if let Some(wc) = &decl.where_clause {
            self.tables.where_clauses.insert(def, wc.clone());
        }
        if !decl.contract.is_empty() {
            let mut contract = FunctionContract::default();
            for clause in &decl.contract {
                let Some(storage) = self.res.def_of(clause.pred.name_node) else {
                    continue;
                };
                if !matches!(
                    self.defs.get(storage).kind,
                    DefKind::Global | DefKind::Static
                ) {
                    continue;
                }
                let pred = ContractPredicate {
                    storage,
                    state: clause.pred.state,
                    span: clause.span,
                };
                match clause.kind {
                    ContractKind::Requires => contract.requires.push(pred),
                    ContractKind::Ensures => contract.ensures.push(pred),
                }
            }
            self.tables.contracts.insert(def, contract);
        }
        if decl.is_meta {
            let params: Vec<DefId> = decl
                .params
                .iter()
                .filter_map(|p| self.res.def_of(p.id))
                .collect();
            let param_tys = decl.params.iter().map(|p| self.lower_type(&p.ty)).collect();
            let ret = match &decl.ret {
                Some(ty) => self.lower_type(ty),
                None => self.cx.unit(),
            };
            self.tables.meta_fns.insert(
                def,
                MetaInfo {
                    params,
                    param_tys,
                    ret,
                    body: decl.body.clone(),
                },
            );
        }
        let params: Vec<TyId> = decl.params.iter().map(|p| self.lower_type(&p.ty)).collect();
        let ret = match &decl.ret {
            Some(ty) => self.lower_type(ty),
            None => self.cx.unit(),
        };
        let ret = self.callable_result(def, decl.is_async, ret, decl.ret_access, decl.span);
        // Phase 41 rev 8: `: read T` / `: write T` returns a view.
        if let Some(access) = decl.ret_access {
            self.tables.fn_ret_access.insert(def, access);
        }
        self.tables.fn_sigs.insert(
            def,
            FnSig {
                abi: FunctionAbi::Internal,
                param_access: declared_param_access(&decl.params),
                params,
                ret,
                generics: decl
                    .generics
                    .iter()
                    .filter_map(|g| self.res.def_of(g.id))
                    .collect(),
            },
        );
        let param_defs: Vec<DefId> = decl
            .params
            .iter()
            .filter_map(|p| self.res.def_of(p.id))
            .collect();
        self.tables.fn_param_defs.insert(def, param_defs);
        self.record_param_access(&decl.params);
        true
    }

    /// An `extension` block: its receiver and methods (Phases 24 and 48).
    ///
    /// One arm of `collect_item_types`, moved verbatim (CR-ty-14).
    pub(crate) fn collect_extension_types(&mut self, decl: &ExtendBlock) {
        let Some(target_def) = self.res.def_of(decl.target.id) else {
            return;
        };
        // Phase 48: register the extension block, its lowered
        // receiver pattern (block generics as `Param`), and its
        // extension-level predicates. The block `DefId` is the
        // declaration identity.
        let ext_def = self.res.def_of(decl.id);
        let receiver_pattern = self.lower_type(&decl.target);

        // The pattern's own type arguments, when it names a

        // parameterized interface (`for Iterator<T>`): a concrete

        // implementer's interface arguments bind the block generics

        // through them (Phase 50 §3.4).

        let receiver_args: Vec<TyId> = match &decl.target.kind {
            TypeRefKind::Path { segments } => segments
                .first()
                .map(|segment| segment.args.iter().map(|a| self.lower_type(a)).collect())
                .unwrap_or_default(),

            _ => Vec::new(),
        };
        let block_generics: Vec<DefId> = decl
            .generics
            .iter()
            .filter_map(|g| self.res.def_of(g.id))
            .collect();
        if let Some(ext_def) = ext_def {
            self.tables.extensions.insert(
                ext_def,
                ExtensionBlock {
                    def: ext_def,
                    target_def,
                    generics: block_generics.clone(),
                    receiver_pattern,
                    receiver_args,
                    where_clause: decl.where_clause.clone(),
                    span: decl.span,
                },
            );
        }
        for g in &decl.generics {
            if let Some(gdef) = self.res.def_of(g.id) {
                self.record_bounds(gdef, g);
            }
        }
        for method in &decl.methods {
            let Some(mdef) = self.res.def_of(method.id) else {
                continue;
            };
            if self.defs.concurrent_map_operation(mdef).is_some() {
                self.tables
                    .concurrent_map_ops
                    .insert(mdef, self.defs.concurrent_map_callback(mdef));
            }
            let params: Vec<TyId> = method
                .params
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    // Phase 48: the receiver shorthand `read self`
                    // denotes the extension's receiver pattern, so
                    // block generics flow into `Self`.
                    if i == 0 && is_self_shorthand_type(&p.ty) {
                        receiver_pattern
                    } else {
                        self.lower_type(&p.ty)
                    }
                })
                .collect();
            let ret = match &method.ret {
                Some(ty) => self.lower_type(ty),
                None => self.cx.unit(),
            };
            let ret =
                self.callable_result(mdef, method.is_async, ret, method.ret_access, method.span);
            // Phase 48 rev 9: a method whose first parameter is not
            // the `self` shorthand has no receiver — an associated
            // function, called as `Type.name(args)`.
            let has_receiver = method
                .params
                .first()
                .is_some_and(|p| is_self_shorthand_type(&p.ty));
            self.tables
                .methods
                .entry((target_def, method.name.clone()))
                .or_insert(mdef);
            if let Some(ext_def) = ext_def {
                self.tables.method_extension.insert(mdef, ext_def);
                self.tables
                    .extension_candidates
                    .entry((target_def, method.name.clone()))
                    .or_default()
                    .push(mdef);
                if !has_receiver {
                    self.tables.static_methods.insert(mdef);
                }
            }
            self.tables.fn_sigs.insert(
                mdef,
                FnSig {
                    abi: FunctionAbi::Internal,
                    param_access: declared_param_access(&method.params),
                    params,
                    ret,
                    generics: method
                        .generics
                        .iter()
                        .filter_map(|g| self.res.def_of(g.id))
                        .collect(),
                },
            );
            if let Some(access) = method.ret_access {
                self.tables.fn_ret_access.insert(mdef, access);
            }
            self.note_receiver_path(mdef, &method.params, false);
            let param_defs: Vec<DefId> = method
                .params
                .iter()
                .filter_map(|p| self.res.def_of(p.id))
                .collect();
            self.tables.fn_param_defs.insert(mdef, param_defs);
            if let Some(wc) = &method.where_clause {
                self.tables.where_clauses.insert(mdef, wc.clone());
            }
            for g in &method.generics {
                if let Some(gdef) = self.res.def_of(g.id) {
                    self.record_bounds(gdef, g);
                }
            }
            self.record_param_access(&method.params);
            self.tables
                .method_recv_access
                .insert(mdef, method.params.first().and_then(|p| p.access));
        }
        self.collect_method_groups(target_def, &decl.methods);
    }

    // Resolve groups only after their sibling methods, including forward references.
    pub(crate) fn collect_method_groups<'m>(
        &mut self,
        target_def: DefId,
        methods: impl IntoIterator<Item = &'m MethodDecl>,
    ) {
        for method in methods {
            let Some(group) = self.res.def_of(method.id) else {
                continue;
            };
            let Some(members) = &method.overload_members else {
                continue;
            };
            let mut resolved = Vec::new();
            for (name, span) in members {
                match self
                    .tables
                    .methods
                    .get(&(target_def, name.clone()))
                    .copied()
                {
                    Some(mdef) => resolved.push(mdef),
                    None => self.errors.push(
                        Diagnostic::error(
                            "E2703",
                            format!(
                                "`{name}` is not a method of this type and cannot be \
                                 an overload member"
                            ),
                        )
                        .with_primary(*span, "not a method"),
                    ),
                }
            }
            self.tables.method_overloads.insert(group, resolved);
        }
    }

    /// An `interface`: its requirements and supers (Phases 24 and 27).
    ///
    /// One arm of `collect_item_types`, moved verbatim (CR-ty-14).
    pub(crate) fn collect_interface_types(&mut self, decl: &InterfaceDecl) {
        let Some(idef) = self.res.def_of(decl.id) else {
            return;
        };
        // Phase 50 I2: record the interface's generic parameters so
        // an `implements Interface<Args>` clause can be substituted
        // into the interface method signatures during conformance.
        let iface_generics: Vec<DefId> = decl
            .generics
            .iter()
            .filter_map(|g| self.res.def_of(g.id))
            .collect();
        if !iface_generics.is_empty() {
            self.tables.interface_generics.insert(idef, iface_generics);
        }
        let mut supers = Vec::new();
        for super_ty in &decl.supers {
            if !self.reject_raw_pointer_relation(super_ty) {
                if let Some(def) = self.res.def_of(super_ty.id) {
                    supers.push(def);
                }
            }
        }
        for super_ty in &decl.supers {
            let Some(super_def) = self.res.def_of(super_ty.id) else {
                continue;
            };
            if let TypeRefKind::Path { segments } = &super_ty.kind {
                if let Some(segment) = segments.last() {
                    let args = segment.args.iter().map(|a| self.lower_type(a)).collect();
                    self.tables
                        .interface_super_args
                        .insert((idef, super_def), args);
                }
            }
        }
        let mut methods = Vec::new();
        for method in &decl.methods {
            if method.overload_members.is_some() {
                continue;
            }
            let Some(mdef) = self.res.def_of(method.id) else {
                continue;
            };
            let params: Vec<TyId> = method
                .params
                .iter()
                .map(|p| self.lower_type(&p.ty))
                .collect();
            let ret = match &method.ret {
                Some(ty) => self.lower_type(ty),
                None => self.cx.unit(),
            };
            let ret =
                self.callable_result(mdef, method.is_async, ret, method.ret_access, method.span);
            let sig = FnSig {
                abi: FunctionAbi::Internal,
                param_access: declared_param_access(&method.params),
                params,
                ret,
                generics: method
                    .generics
                    .iter()
                    .filter_map(|g| self.res.def_of(g.id))
                    .collect(),
            };
            self.tables.fn_sigs.insert(mdef, sig.clone());
            if let Some(access) = method.ret_access {
                self.tables.fn_ret_access.insert(mdef, access);
            }
            self.note_receiver_path(mdef, &method.params, true);
            let param_defs: Vec<DefId> = method
                .params
                .iter()
                .filter_map(|p| self.res.def_of(p.id))
                .collect();
            self.tables.fn_param_defs.insert(mdef, param_defs);
            // Phase 48 I1-C: record a method's own `where` and
            // generic bounds/satisfied-predicates, mirroring the
            // `extension`/`implements` tables.
            if let Some(wc) = &method.where_clause {
                self.tables.where_clauses.insert(mdef, wc.clone());
            }
            for g in &method.generics {
                if let Some(gdef) = self.res.def_of(g.id) {
                    self.record_bounds(gdef, g);
                }
            }
            self.record_param_access(&method.params);
            let recv_access = method.params.first().and_then(|p| p.access);
            self.tables.method_recv_access.insert(mdef, recv_access);
            // Phase 52 rev 2: a receiver-less interface method is an associated
            // function of the implementers, reached as `T.name(args)` through a bound.
            if !method
                .params
                .first()
                .is_some_and(|p| is_self_shorthand_type(&p.ty))
            {
                self.tables.static_methods.insert(mdef);
            }
            // A default method is generic over its synthetic `Self`
            // parameter, which is bounded by this interface.
            if let Some(self_param) = self.res.method_self.get(&mdef).copied() {
                self.tables.param_bounds.insert(self_param, vec![idef]);
            }
            methods.push(InterfaceMethod {
                def: mdef,
                name: method.name.clone(),
                sig,
                has_default: method.body.is_some(),
                recv_access,
                span: method.span,
            });
        }
        self.tables
            .interfaces
            .insert(idef, InterfaceInfo { methods, supers });
    }

    /// An `implements` block: the conformance it records (Phases 24 and 50).
    ///
    /// One arm of `collect_item_types`, moved verbatim (CR-ty-14).
    pub(crate) fn collect_implements_types(&mut self, decl: &ImplementsDecl) {
        let Some(type_def) = self.res.def_of(decl.ty.id) else {
            return;
        };
        // Phase 50 I4: `Wrap<T> implements I<T>` — the receiver is
        // the implementing type at its own declaration parameters,
        // so its methods are monomorphized per receiver
        // instantiation (like an `extension<T>` block generic,
        // Phase 48). A concrete receiver is not generic.
        let decl_params = self
            .tables
            .struct_generics
            .get(&type_def)
            .or_else(|| self.tables.enum_generics.get(&type_def))
            .cloned()
            .unwrap_or_default();
        let recv = self.lower_type(&decl.ty);
        let canonical = self.ty_of_def(type_def);
        let receiver_at_decl_params = !decl_params.is_empty()
            && self.cx.kind(self.cx.resolve(recv)) == self.cx.kind(self.cx.resolve(canonical));
        if receiver_at_decl_params {
            self.tables
                .impl_receiver_params
                .insert(type_def, decl_params.clone());
        } else {
            // Conformance is recorded per type definition, not per
            // instantiation: `Box2<i32> implements I` would leave `self`
            // typed at the free declaration parameters inside the methods.
            let recv = self.lower_type(&decl.ty);
            let concrete = matches!(
                self.cx.kind(self.cx.resolve(recv)),
                TyKind::Struct(d, _) | TyKind::Class(d, _) | TyKind::Enum(d, _)
                    if *d == type_def && !decl_params.is_empty()
            );
            if concrete {
                self.rejected_implements.insert(decl.id);
                self.errors.push(
                    Diagnostic::error(
                        "E2407",
                        format!(
                            "`implements` for a generic type must use the type's own parameters, not concrete arguments (write `{}<{}> implements ...`)",
                            self.defs.get(type_def).name,
                            decl_params
                                .iter()
                                .map(|p| self.defs.get(*p).name.to_string())
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                    )
                    .with_primary(decl.ty.span, "concrete arguments here"),
                );
            }
        }
        let mut ifaces = Vec::new();
        for iface in &decl.interfaces {
            if !self.reject_raw_pointer_relation(iface) {
                if let Some(def) = self.res.def_of(iface.id) {
                    ifaces.push((def, iface.span));
                }
            }
        }
        // Phase 50 I2: record an `implements Interface<Args>`
        // instantiation so conformance can substitute the interface
        // generics into its method signatures.
        for iface_ty in &decl.interfaces {
            let Some(idef) = self.res.def_of(iface_ty.id) else {
                continue;
            };
            let args: Vec<TyId> = match &iface_ty.kind {
                TypeRefKind::Path { segments } => segments
                    .first()
                    .map(|segment| segment.args.iter().map(|a| self.lower_type(a)).collect())
                    .unwrap_or_default(),
                _ => Vec::new(),
            };
            if !args.is_empty() {
                self.tables
                    .impl_iface_args
                    .entry((type_def, idef))
                    .or_insert(args);
            }
        }
        for method in &decl.methods {
            let Some(mdef) = self.res.def_of(method.id) else {
                continue;
            };
            let params: Vec<TyId> = method
                .params
                .iter()
                .map(|p| self.lower_type(&p.ty))
                .collect();
            let ret = match &method.ret {
                Some(ty) => self.lower_type(ty),
                None => self.cx.unit(),
            };
            let ret =
                self.callable_result(mdef, method.is_async, ret, method.ret_access, method.span);
            self.tables
                .methods
                .insert((type_def, method.name.clone()), mdef);
            // Phase 52 rev 2: a receiver-less `implements` method is an associated
            // function of the type (`Type.name(args)`).
            if !method
                .params
                .first()
                .is_some_and(|p| is_self_shorthand_type(&p.ty))
            {
                self.tables.static_methods.insert(mdef);
                self.tables
                    .assoc_functions
                    .insert((type_def, method.name.clone()), mdef);
            }
            if let Some(access) = method.ret_access {
                self.tables.fn_ret_access.insert(mdef, access);
            }
            self.note_receiver_path(mdef, &method.params, false);
            self.tables.fn_sigs.insert(
                mdef,
                FnSig {
                    abi: FunctionAbi::Internal,
                    param_access: declared_param_access(&method.params),
                    params,
                    ret,
                    generics: method
                        .generics
                        .iter()
                        .filter_map(|g| self.res.def_of(g.id))
                        .collect(),
                },
            );
            let param_defs: Vec<DefId> = method
                .params
                .iter()
                .filter_map(|p| self.res.def_of(p.id))
                .collect();
            self.tables.fn_param_defs.insert(mdef, param_defs);
            if let Some(wc) = &method.where_clause {
                self.tables.where_clauses.insert(mdef, wc.clone());
            }
            for g in &method.generics {
                if let Some(gdef) = self.res.def_of(g.id) {
                    self.record_bounds(gdef, g);
                }
            }
            self.record_param_access(&method.params);
            self.tables
                .method_recv_access
                .insert(mdef, method.params.first().and_then(|p| p.access));
        }
        self.tables
            .impls
            .entry(type_def)
            .or_default()
            .extend(ifaces.iter().copied());
        // Phase 50 I4 (P50-07-R4): conformance to the compiler-known
        // destructor protocol makes the type `NeedsDrop` and not
        // `Copyable`, and its `drop` method the whole-object
        // destructor (read by the property derivations in
        // `meta`/`tables`).
        if let Some(dtor_iface) = self.tables.destructor_iface {
            if ifaces.iter().any(|(iface, _)| *iface == dtor_iface)
                && self.defs.get(type_def).kind == resolve::DefKind::Struct
            {
                if let Some(drop_method) = decl
                    .methods
                    .iter()
                    .find(|m| m.name.as_ref() == "drop")
                    .and_then(|m| self.res.def_of(m.id))
                {
                    self.tables.destructors.insert(type_def, drop_method);
                    // Explicit teardown keeps the owner's later drop obligation: only
                    // trusted code may call it (P50.4.3.3 rev114), including concrete dispatch.
                    self.tables.trusted_access_fns.insert(drop_method);
                }
            }
        }
    }

    /// A `class`: fields, base, methods and dispatch tables (Phase 25).
    ///
    /// One arm of `collect_item_types`, moved verbatim (CR-ty-14).
    pub(crate) fn collect_class_types(&mut self, decl: &ClassDecl) {
        let Some(class_def) = self.res.def_of(decl.id) else {
            return;
        };
        if let Some(base) = &decl.base {
            if !self.reject_raw_pointer_relation(base) {
                if let Some(bdef) = self.res.def_of(base.id) {
                    // Phase 25 §7 / P25.5.2.3: the base of a `class`
                    // must itself be a `class` (**E2602**). A
                    // `struct`/`enum`/`interface`/`distinct` base was
                    // recorded as a class base in silence, so the
                    // relation was accepted and only failed later (or
                    // not at all) instead of at the declaration.
                    if self.defs.get(bdef).kind != DefKind::Class {
                        let name = self.defs.get(bdef).name.clone();
                        self.errors.push(
                            Diagnostic::error(
                                "E2602",
                                format!(
                                    "base `{name}` is not a class; a `class` can \
                                     only extend another `class`"
                                ),
                            )
                            .with_primary(base.span, "not a class"),
                        );
                    } else {
                        self.tables.class_base.insert(class_def, bdef);
                        let base_ty = self.lower_type(base);
                        if let TyKind::Class(_, args) =
                            self.cx.kind(self.cx.resolve(base_ty)).clone()
                        {
                            self.tables.class_base_args.insert(class_def, args);
                        }
                    }
                }
            }
        }
        // Fields (reuse struct field tables).
        let mut fields = Vec::new();
        for member in &decl.members {
            if let ClassMember::Field(field) = member {
                let ty = self.lower_type(&field.ty);
                if let Some(fdef) = self.res.def_of(field.id) {
                    self.tables.field_tys.insert(fdef, ty);
                    // Phase 55 §2.1 item 4: the names `f.has_attr` tests.
                    let attrs: Vec<Symbol> =
                        field.attributes.iter().map(|a| a.path.clone()).collect();
                    self.tables.field_attrs.insert(fdef, attrs);
                }
                fields.push((
                    field.name.clone(),
                    self.res.def_of(field.id).unwrap_or(class_def),
                    ty,
                ));
            }
        }
        self.tables.struct_fields.insert(class_def, fields);
        // Methods.
        for member in &decl.members {
            if let ClassMember::Method(method) = member {
                self.collect_inherent_method(class_def, method);
            }
        }
        self.collect_method_groups(
            class_def,
            decl.members.iter().filter_map(|member| match member {
                ClassMember::Method(method) => Some(method),
                _ => None,
            }),
        );
        // Implemented interfaces (reuse the impls table).
        let mut ifaces = Vec::new();
        for iface in &decl.interfaces {
            if !self.reject_raw_pointer_relation(iface) {
                if let Some(def) = self.res.def_of(iface.id) {
                    ifaces.push((def, iface.span));
                }
            }
        }
        // Phase 50 I2: record `implements Interface<Args>` for
        // conformance substitution, as for structs.
        for iface_ty in &decl.interfaces {
            let Some(idef) = self.res.def_of(iface_ty.id) else {
                continue;
            };
            let args: Vec<TyId> = match &iface_ty.kind {
                TypeRefKind::Path { segments } => segments
                    .first()
                    .map(|segment| segment.args.iter().map(|a| self.lower_type(a)).collect())
                    .unwrap_or_default(),
                _ => Vec::new(),
            };
            if !args.is_empty() {
                self.tables
                    .impl_iface_args
                    .entry((class_def, idef))
                    .or_insert(args);
            }
        }
        // Phase 22 C5c: an inline `implements` clause on a generic class
        // reads the class's methods at its declaration parameters, which
        // are instantiated per class instance (C2), so its interface
        // tables are per instance too (as for `Wrap<T> implements I<T>`).
        let class_params = self
            .tables
            .struct_generics
            .get(&class_def)
            .cloned()
            .unwrap_or_default();
        if !ifaces.is_empty() && !class_params.is_empty() {
            self.tables
                .impl_receiver_params
                .insert(class_def, class_params);
        }
        self.tables
            .impls
            .entry(class_def)
            .or_default()
            .extend(ifaces);
    }

    /// A `const`: its type and folded value (Phases 42 and 45).
    ///
    /// One arm of `collect_item_types`, moved verbatim (CR-ty-14).
    pub(crate) fn collect_const_types(&mut self, decl: &ConstDecl) {
        let Some(def) = self.res.def_of(decl.id) else {
            return;
        };
        let annotated = decl.ty.as_ref().map(|t| self.lower_type(t));
        let Some(init) = &decl.init else {
            self.errors.push(
                Diagnostic::error("E4501", "a `const` requires an initializer")
                    .with_primary(decl.name_span, "missing constant initializer"),
            );
            let ty = annotated.unwrap_or_else(|| self.cx.error());
            self.tables.const_tys.insert(def, ty);
            return;
        };
        if let Some((raw, base, negative)) = integer_literal_parts(init) {
            let ty = annotated.unwrap_or_else(|| self.cx.i64_id());
            if !self.validate_integer_literal(raw, base, ty, negative, init.span) {
                self.tables.const_tys.insert(def, ty);
                return;
            }
        }
        let range_errors_before = self.const_range_errors;
        self.layer_b_depth += 1;
        let folded = self.eval_const_expr(init, &HashMap::new(), annotated);
        self.layer_b_depth -= 1;
        match folded {
            // A folded *aggregate* is immutable program storage
            // (A42-09): the `const` keeps the value in
            // `global_values` and a reference reads it like a global.
            Some((value_ty, value)) if value.is_aggregate() && annotated.is_some() => {
                let ty = annotated.unwrap_or(value_ty);
                if self.const_fits(&value, ty) {
                    self.check_const_eligibility(decl, ty);
                    self.tables.const_tys.insert(def, ty);
                    self.tables.global_tys.insert(def, ty);
                    self.tables.global_values.insert(def, value);
                } else {
                    self.errors.push(
                        Diagnostic::error(
                            "E4213",
                            "the constant initializer is not a compile-time constant",
                        )
                        .with_primary(decl.span, "does not fit the declared type"),
                    );
                    self.tables.const_tys.insert(def, ty);
                }
            }
            Some((value_ty, value)) if !value.is_aggregate() => {
                let ty = annotated.unwrap_or(value_ty);
                if let Some(integer_ty) = self.folded_storage_range_issue(&value, value_ty, ty) {
                    self.report_folded_integer_range(integer_ty, init.span);
                    self.tables.const_tys.insert(def, ty);
                    return;
                }
                // A `const` is `Live` by construction: it can
                // never be `undefined` (Phase 45, frozen decision
                // 4 / design §3) — `undefined` supplies no value.
                if value == ConstVal::Undef {
                    self.errors.push(
                        Diagnostic::error("E4501", "`const` can never be `undefined`")
                            .with_primary(init.span, "not a definite value"),
                    );
                    self.tables.const_tys.insert(def, ty);
                    return;
                }
                self.check_const_eligibility(decl, ty);
                self.tables.const_tys.insert(def, ty);
                self.tables.const_values.insert(def, value);
            }
            _ => {
                if self.const_range_errors != range_errors_before {
                    self.tables
                        .const_tys
                        .insert(def, annotated.unwrap_or_else(|| self.cx.error()));
                    return;
                }
                self.errors.push(
                    Diagnostic::error(
                        "E4213",
                        "the constant initializer is not a compile-time constant",
                    )
                    .with_primary(decl.span, "not a constant expression"),
                );
                if self.expr_requires_runtime(init) {
                    self.errors.push(
                        Diagnostic::error(
                            "E4502",
                            "the constant initializer requires runtime execution",
                        )
                        .with_primary(init.span, "not constructible at compile time"),
                    );
                }
                let declared = decl.ty.is_some();
                let ty = annotated.unwrap_or_else(|| self.cx.error());
                if declared {
                    self.check_const_eligibility(decl, ty);
                }
                self.tables.const_tys.insert(def, ty);
            }
        }
    }

    /// A top-level `let` global: its type, folded initializer and storage (Phase 45).
    ///
    /// One arm of `collect_item_types`, moved verbatim (CR-ty-14).
    pub(crate) fn collect_global_types(&mut self, decl: &GlobalDecl) {
        let Some(def) = self.res.def_of(decl.id) else {
            return;
        };
        // A foreign global (`extern(ABI) let`) has external storage
        // and no TypedNative initializer (Phase 49 §2.7); its value
        // type is validated at the FFI boundary by `validate_ffi`.
        // It is deliberately absent from `global_values`, so codegen
        // emits an external declaration rather than internal
        // zero-filled storage.
        if decl.extern_abi.is_some() {
            let ty = match decl.ty.as_ref() {
                Some(t) => self.lower_type(t),
                None => self.cx.error(),
            };
            self.tables.global_tys.insert(def, ty);
            return;
        }
        let annotated = decl.ty.as_ref().map(|t| self.lower_type(t));
        match &decl.init {
            Some(init) => {
                if let Some((raw, base, negative)) = integer_literal_parts(init) {
                    let ty = annotated.unwrap_or_else(|| self.cx.i64_id());
                    if !self.validate_integer_literal(raw, base, ty, negative, init.span) {
                        self.tables.global_tys.insert(def, ty);
                        return;
                    }
                }
                let range_errors_before = self.const_range_errors;
                match self.eval_storage_init(init, &HashMap::new(), annotated) {
                    Some((value_ty, value)) => {
                        let ty = annotated.unwrap_or(value_ty);
                        if annotated.is_none() && value == ConstVal::Undef {
                            self.untyped_undefined
                                .push((decl.name.clone(), ty, decl.name_span));
                        }
                        self.tables.global_tys.insert(def, ty);
                        if let Some(integer_ty) =
                            self.folded_storage_range_issue(&value, value_ty, ty)
                        {
                            self.report_folded_integer_range(integer_ty, init.span);
                        } else if self.const_fits(&value, ty) {
                            self.tables.global_values.insert(def, value);
                        } else {
                            self.errors.push(
                                Diagnostic::error(
                                    "E4502",
                                    "the global initializer requires runtime execution",
                                )
                                .with_primary(init.span, "not constructible at compile time")
                                .with_note(Diagnostic::note(
                                    "only compile-time scalar, `string`, and \
                                         aggregate initializers are supported",
                                )),
                            );
                        }
                    }
                    None => {
                        if self.const_range_errors == range_errors_before {
                            self.errors.push(
                                Diagnostic::error(
                                    "E4502",
                                    "the global initializer requires runtime execution",
                                )
                                .with_primary(init.span, "not constructible at compile time"),
                            );
                        }
                        let ty = annotated.unwrap_or_else(|| self.cx.error());
                        self.tables.global_tys.insert(def, ty);
                    }
                }
            }
            None => {
                // No initializer: `Uninitialized` program storage,
                // equivalent to `= undefined` (design §4.2/§13,
                // Phase 45 increment 4). The slot is folded as
                // `ConstVal::Undef` and materialized zero-filled.
                match annotated {
                    Some(ty) => {
                        self.tables.global_tys.insert(def, ty);
                        self.tables.global_values.insert(def, ConstVal::Undef);
                    }
                    None => {
                        self.errors.push(
                            Diagnostic::error(
                                "E0306",
                                format!("cannot infer the type of `{}`", decl.name),
                            )
                            .with_primary(decl.name_span, "add a type annotation"),
                        );
                        self.tables.global_tys.insert(def, self.cx.error());
                    }
                }
            }
        }
    }

    pub(crate) fn build_tables(&mut self, krate: &Crate) {
        // Phase 50 I4 (P50-07-R4): the compiler-known destructor protocol,
        // recognized by owning module path during resolution.
        self.tables.task_def = self.res.task_def;
        self.tables.owned_string_type = self.res.owned_string_type;
        self.tables.library_array = self.res.fixed_array_alias;
        self.cx.task_def = self.res.task_def;
        self.tables.destructor_iface = self.res.destructor_iface;
        self.tables.equatable_iface = self.res.equatable_iface;
        self.tables.map_hasher = self.res.map_hasher;
        self.tables.comparable_iface = self.res.comparable_iface;
        // Phase 55 §2.3 item 3: an item set's `.count` is a compile-time value,
        // so every set's members are collected before an initializer that may
        // name it is folded (the declaration may come after its use).
        self.collect_item_set_members(&krate.items);
        for item in &krate.items {
            match item {
                Item::Struct(d) => {
                    self.validate_pack_params(&d.generics);
                    if let Some(def) = self.res.def_of(d.id) {
                        self.record_type_attrs(def, &d.attributes);
                    }
                }
                Item::Enum(d) => {
                    self.validate_pack_params(&d.generics);
                    // Phase 46 rev 13: variant-only annotations
                    // (`@extraction_target`/`@must_handle`) are validated at the
                    // declaration site once variant defs exist.
                    if let Some(def) = self.res.def_of(d.id) {
                        self.record_enum_attrs(def, &d.attributes, &d.variants);
                        // Phase 47 (the increment-A sub-deferral): structural type
                        // attributes are recorded for every nominal declaration, not
                        // only structs, so `@thread_bound` derives from an
                        // enum/class/distinct as well.
                        self.record_type_attrs(def, &d.attributes);
                    }
                }
                Item::Class(d) => {
                    self.validate_pack_params(&d.generics);
                    // Phase 47 increment A's recording half, for classes: the declaration
                    // carries its attributes now, so `@thread_bound` (and the other
                    // structural attributes) derive from one instead of being silently
                    // dropped at parse time.
                    if let Some(def) = self.res.def_of(d.id) {
                        self.record_type_attrs(def, &d.attributes);
                    }
                }
                Item::Distinct(d) => {
                    if let Some(def) = self.res.def_of(d.id) {
                        self.record_type_attrs(def, &d.attributes);
                    }
                }
                Item::Fn(d) => {
                    self.validate_pack_params(&d.generics);
                    // Phase 49 Ã‚Â§2.6: record an `extern(ABI)` function's calling
                    // convention so a function item used as a value has the
                    // correct function-pointer type identity.
                    if let (Some(abi), Some(def)) = (d.extern_abi, self.res.def_of(d.id)) {
                        let abi = match abi {
                            ExternAbi::C => FunctionAbi::C,
                            ExternAbi::Public => FunctionAbi::Public,
                            ExternAbi::Native => FunctionAbi::Native,
                        };
                        self.tables.extern_fn_abis.insert(def, abi);
                    }
                }
                Item::Interface(d) => self.validate_pack_params(&d.generics),
                // Phase 49 Ã‚Â§2.7: register foreign globals before body checking
                // so the bind-time `move` half of E4915 can recognize them.
                Item::Global(d) if d.extern_abi.is_some() => {
                    if let Some(def) = self.res.def_of(d.id) {
                        self.tables.extern_global_defs.insert(def);
                    }
                }
                _ => {}
            }
        }
        // Record each struct/enum's generic parameter defs.
        for item in &krate.items {
            match item {
                Item::Struct(decl) => {
                    if let Some(def) = self.res.def_of(decl.id) {
                        let generics: Vec<DefId> = decl
                            .generics
                            .iter()
                            .filter_map(|g| self.res.def_of(g.id))
                            .collect();
                        self.tables.struct_generics.insert(def, generics);
                    }
                }
                Item::Enum(decl) => {
                    if let Some(def) = self.res.def_of(decl.id) {
                        let generics: Vec<DefId> = decl
                            .generics
                            .iter()
                            .filter_map(|g| self.res.def_of(g.id))
                            .collect();
                        self.tables.enum_generics.insert(def, generics);
                    }
                }
                Item::Class(decl) => {
                    if let Some(def) = self.res.def_of(decl.id) {
                        let generics: Vec<DefId> = decl
                            .generics
                            .iter()
                            .filter_map(|g| self.res.def_of(g.id))
                            .collect();
                        self.tables.struct_generics.insert(def, generics);
                    }
                }
                // Phase 50 I4 (P50-I4-R2): record an interface's generic
                // parameters before the nominal pass builds its type, so
                // `Iterator<i32>` can carry its arguments as substitution.
                Item::Interface(decl) => {
                    if let Some(def) = self.res.def_of(decl.id) {
                        let generics: Vec<DefId> = decl
                            .generics
                            .iter()
                            .filter_map(|g| self.res.def_of(g.id))
                            .collect();
                        if !generics.is_empty() {
                            self.tables.interface_generics.insert(def, generics);
                        }
                    }
                }
                _ => {}
            }
        }
        // Phase 54 symbolic-const layer 4: record which generic parameters are
        // const, so `push_struct_instance` can pair `args.consts` with them.
        self.tables.const_param_defs = self.res.const_params.clone();
        // Pass 1: nominal types (generic ones carry their parameters as substs).
        for def in self.defs.iter() {
            match def.kind {
                DefKind::Struct => {
                    let generics = self
                        .tables
                        .struct_generics
                        .get(&def.id)
                        .cloned()
                        .unwrap_or_default();
                    let params: Vec<TyId> = generics
                        .iter()
                        .filter(|g| !self.tables.const_param_defs.contains(*g))
                        .map(|g| self.cx.mk(TyKind::Param(*g)))
                        .collect();
                    let consts = crate::const_generic::ConstSubsts::new(
                        generics
                            .iter()
                            .filter(|g| self.tables.const_param_defs.contains(*g))
                            .map(|g| crate::const_generic::ConstTerm::Param(g.0))
                            .collect(),
                    );
                    let ty = self.cx.mk(TyKind::Struct(
                        def.id,
                        GenericArgs {
                            types: params,
                            consts,
                        },
                    ));
                    self.tables.struct_tys.insert(def.id, ty);
                }
                DefKind::Enum => {
                    let generics = self
                        .tables
                        .enum_generics
                        .get(&def.id)
                        .cloned()
                        .unwrap_or_default();
                    let params: Vec<TyId> = generics
                        .iter()
                        .filter(|g| !self.tables.const_param_defs.contains(*g))
                        .map(|g| self.cx.mk(TyKind::Param(*g)))
                        .collect();
                    let consts = crate::const_generic::ConstSubsts::new(
                        generics
                            .iter()
                            .filter(|g| self.tables.const_param_defs.contains(*g))
                            .map(|g| crate::const_generic::ConstTerm::Param(g.0))
                            .collect(),
                    );
                    let ty = self.cx.mk(TyKind::Enum(
                        def.id,
                        GenericArgs {
                            types: params,
                            consts,
                        },
                    ));
                    self.tables.enum_tys.insert(def.id, ty);
                }
                DefKind::Class => {
                    let generics = self
                        .tables
                        .struct_generics
                        .get(&def.id)
                        .cloned()
                        .unwrap_or_default();
                    let params: Vec<TyId> = generics
                        .iter()
                        .filter(|g| !self.tables.const_param_defs.contains(*g))
                        .map(|g| self.cx.mk(TyKind::Param(*g)))
                        .collect();
                    let consts = crate::const_generic::ConstSubsts::new(
                        generics
                            .iter()
                            .filter(|g| self.tables.const_param_defs.contains(*g))
                            .map(|g| crate::const_generic::ConstTerm::Param(g.0))
                            .collect(),
                    );
                    let ty = self.cx.mk(TyKind::Class(
                        def.id,
                        GenericArgs {
                            types: params,
                            consts,
                        },
                    ));
                    self.tables.class_tys.insert(def.id, ty);
                }
                DefKind::Interface => {
                    let generics = self
                        .tables
                        .interface_generics
                        .get(&def.id)
                        .cloned()
                        .unwrap_or_default();
                    let params: Vec<TyId> = generics
                        .iter()
                        .map(|g| self.cx.mk(TyKind::Param(*g)))
                        .collect();
                    let ty = self
                        .cx
                        .mk(TyKind::Interface(def.id, GenericArgs::types_only(params)));
                    self.tables.interface_tys.insert(def.id, ty);
                }
                DefKind::Distinct => {
                    let ty = self.cx.mk(TyKind::Distinct(def.id));
                    self.tables.distinct_tys.insert(def.id, ty);
                }
                DefKind::GenericParam => {
                    let ty = self.cx.mk(TyKind::Param(def.id));
                    self.tables.param_tys.insert(def.id, ty);
                }
                _ => {}
            }
        }
        // Interface bounds on generic parameters (`<T: I>`).
        for item in &krate.items {
            let generics: &[GenericParam] = match item {
                Item::Fn(decl) => &decl.generics,
                Item::Struct(decl) => &decl.generics,
                Item::Enum(decl) => &decl.generics,
                Item::Interface(decl) => &decl.generics,
                Item::Class(decl) => &decl.generics,
                _ => &[],
            };
            for g in generics {
                if let Some(gdef) = self.res.def_of(g.id) {
                    self.record_bounds(gdef, g);
                }
            }
        }
        // Pass 2: fields, variants, signatures.
        self.collect_item_types(&krate.items);
        // Phase 40 Ã‚Â§7 rev 9: record the `@trusted_access` declarations (calls
        // and aggregate construction/writes are checked against them).
        self.record_trusted_access(&krate.items);
    }

    pub(crate) fn collect_item_types(&mut self, items: &[Item]) {
        for item in items {
            if let Item::Struct(decl) = item.unexport() {
                if let Some(def) = self.res.def_of(decl.id) {
                    self.pending_structs.insert(def, decl.clone());
                }
            }
        }
        // Record every `const`/global initializer so an initializer may refer
        // to a `const` or global declared later (order-independent evaluation).
        for item in items {
            match item {
                Item::Const(decl) => {
                    if let (Some(def), Some(init)) = (self.res.def_of(decl.id), &decl.init) {
                        self.decl_inits.insert(def, init.clone());
                    }
                }
                Item::Global(decl) => {
                    if let (Some(def), Some(init)) = (self.res.def_of(decl.id), &decl.init) {
                        self.decl_inits.insert(def, init.clone());
                    }
                }
                Item::Fn(decl) if decl.is_meta => {
                    // Register `meta function`s first so an initializer may call
                    // one declared later in the module.
                    if let Some(def) = self.res.def_of(decl.id) {
                        let params: Vec<DefId> = decl
                            .params
                            .iter()
                            .filter_map(|p| self.res.def_of(p.id))
                            .collect();
                        let param_tys =
                            decl.params.iter().map(|p| self.lower_type(&p.ty)).collect();
                        let ret = match &decl.ret {
                            Some(ty) => self.lower_type(ty),
                            None => self.cx.unit(),
                        };
                        self.tables.meta_fns.entry(def).or_insert_with(|| MetaInfo {
                            params,
                            param_tys,
                            ret,
                            body: decl.body.clone(),
                        });
                    }
                }
                _ => {}
            }
        }
        for item in items {
            match item {
                // Phase 55 §2.2: the item-level expansion runs before resolution.
                Item::ItemWhen(_) => {}
                Item::ForType(_) => {}
                Item::Struct(decl) => self.collect_struct_fields(decl),
                Item::Distinct(decl) => {
                    if let Some(def) = self.res.def_of(decl.id) {
                        let base = self.lower_type(&decl.base);
                        self.tables.distinct_base.insert(def, base);
                    }
                }
                Item::Enum(decl) => {
                    let def = match self.res.def_of(decl.id) {
                        Some(def) => def,
                        None => continue,
                    };
                    let mut variants = Vec::new();
                    for variant in &decl.variants {
                        let payload: Vec<TyId> =
                            variant.payload.iter().map(|t| self.lower_type(t)).collect();
                        if let Some(vdef) = self.res.def_of(variant.id) {
                            self.tables.variant_tys.insert(vdef, payload);
                            if let Some(names) = &variant.field_names {
                                self.tables.variant_field_names.insert(vdef, names.clone());
                            }
                            variants.push(vdef);
                        }
                    }
                    self.tables.enum_variants.insert(def, variants);
                    let _ = def;
                }
                Item::Fn(decl) => {
                    if !self.collect_fn_types(decl) {
                        continue;
                    }
                }
                Item::Extend(decl) => self.collect_extension_types(decl),
                Item::Interface(decl) => self.collect_interface_types(decl),
                Item::Implements(decl) => self.collect_implements_types(decl),
                Item::Class(decl) => self.collect_class_types(decl),
                Item::Overload(_) => {}
                Item::TypeAlias(_) => {}
                // Type predicates are formulas checked where they are used;
                // their acyclicity is validated separately (E4204).
                Item::TypePredicate(decl) => {
                    if let Some(def) = self.res.def_of(decl.id) {
                        let generics: Vec<DefId> = decl
                            .generics
                            .iter()
                            .filter_map(|g| self.res.def_of(g.id))
                            .collect();
                        self.tables
                            .predicate_decls
                            .insert(def, (generics, decl.formula.clone()));
                    }
                }
                // A generator's body is expanded into top-level items by the
                // driver before checking (Phase 42, Layer C).
                Item::BuildGenerator(_) => {}
                // Phase 55 §2.3: an item set is not a value; its `.count` is
                // collected by `collect_item_set_counts` before the item pass.
                Item::BuildInput(_) => {}
                Item::Const(decl) => self.collect_const_types(decl),
                Item::Global(decl) => self.collect_global_types(decl),
                // `export` is transparent here; imports declare no types.
                Item::Export(decl) => {
                    self.collect_item_types(std::slice::from_ref(decl.item.as_ref()))
                }
                // `internal` is transparent here; imports declare no types.
                Item::Internal(decl) => {
                    self.collect_item_types(std::slice::from_ref(decl.item.as_ref()))
                }
                Item::Import(_) | Item::CImport(_) => {}
            }
            // Recurse into nested items in function bodies.
            if let Item::Fn(decl) = item.unexport() {
                self.collect_nested_types(&decl.body);
            }
        }
    }

    /// Records an explicit integer representation for a **fieldless** enum
    /// from `@repr(iN|uN)` (the Phase 46 representation attribute, consumed by
    /// Phase 49 Ã‚Â§3.2). A payload-carrying enum, or more than one integer
    /// representation argument, is invalid discriminant usage (**E4608**);
    /// the enum keeps its canonical tagged-union representation in that case.
    pub(crate) fn record_enum_repr(&mut self, def: DefId, decl: &EnumDecl) {
        let mut repr: Option<(TyId, u32, bool, Span)> = None;
        for attr in &decl.attributes {
            if attr.path.as_ref() != "repr" {
                continue;
            }
            for arg in &attr.args {
                let name = match arg {
                    AttributeArg::Positional(ConstValue::Symbol(id)) => id.as_ref(),
                    AttributeArg::Named {
                        value: ConstValue::Symbol(id),
                        ..
                    } => id.as_ref(),
                    _ => continue,
                };
                let Some((ty, bits, signed)) = self.repr_int_ty(name) else {
                    continue;
                };
                if repr.is_some() {
                    self.errors.push(
                        Diagnostic::error(
                            "E4608",
                            "an enum may declare at most one explicit integer \
                             representation (Phase 46)",
                        )
                        .with_primary(attr.span, "duplicate discriminant representation"),
                    );
                    continue;
                }
                repr = Some((ty, bits, signed, attr.span));
            }
        }
        let Some((ty, bits, signed, span)) = repr else {
            return;
        };
        // The effective discriminant of each variant is its explicit value when
        // declared, else its lexical index (0..variants-1). It must be
        // representable in the backing integer: a signed type holds
        // `-2^(bits-1) ..= 2^(bits-1)-1`, an unsigned type `0 ..= 2^bits-1`.
        // Otherwise codegen would emit an out-of-range discriminant and the C
        // and LLVM backends would disagree (Phase 46, invalid discriminant
        // usage).
        let variant_defs = self
            .tables
            .enum_variants
            .get(&def)
            .cloned()
            .unwrap_or_default();
        let (lo, hi) = if signed {
            let hi = if bits >= 64 {
                i64::MAX
            } else {
                (1i64 << (bits - 1)) - 1
            };
            let lo = if bits >= 64 {
                i64::MIN
            } else {
                -(1i64 << (bits - 1))
            };
            (lo, hi)
        } else {
            let hi = if bits >= 64 {
                i64::MAX
            } else {
                (1i64 << bits) - 1
            };
            (0, hi)
        };
        let fits = variant_defs.iter().enumerate().all(|(index, variant)| {
            let disc = self
                .tables
                .variant_discriminants
                .get(variant)
                .copied()
                .unwrap_or(index as i64);
            disc >= lo && disc <= hi
        });
        if !fits {
            self.errors.push(
                Diagnostic::error(
                    "E4608",
                    format!(
                        "an enum discriminant is outside the range its `@repr` \
                         representation can hold (Phase 46): [{lo}, {hi}]",
                    ),
                )
                .with_primary(span, "representation cannot hold every discriminant"),
            );
            return;
        }
        if decl.variants.iter().any(|v| !v.payload.is_empty()) {
            self.errors.push(
                Diagnostic::error(
                    "E4608",
                    "`@repr(iN|uN)` is only valid on a fieldless enum (Phase 46); \
                     a payload-carrying enum keeps the tagged-union representation",
                )
                .with_primary(span, "invalid discriminant representation"),
            );
            return;
        }
        self.tables.enum_repr.insert(def, ty);
    }
}
