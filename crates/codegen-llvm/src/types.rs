//! LLVM backend type emission: struct/class/vtable/itable/env types and traces (moved from `lib.rs`).

use super::*;

impl Generator<'_> {
    pub(crate) fn emit_struct_types(&mut self) {
        let mut defs: Vec<resolve::DefId> = self.tables.struct_tys.keys().copied().collect();
        defs.sort_by_key(|d| d.0);
        for def in defs {
            if self
                .tables
                .struct_generics
                .get(&def)
                .map(|g| !g.is_empty())
                .unwrap_or(false)
            {
                continue;
            }
            let fields = self
                .tables
                .struct_fields
                .get(&def)
                .cloned()
                .unwrap_or_default();
            let packed = self.tables.struct_packed.contains(&def);
            let requested = self.tables.struct_align.get(&def).copied();
            let field_tys: Vec<TyId> = fields.iter().map(|(_, _, ty)| *ty).collect();
            let field_types: Vec<String> = fields
                .iter()
                .map(|(_, _, ty)| self.field_llvm_type(def, *ty))
                .collect();
            let body = self.padded_struct_type(&field_types, &field_tys, packed, requested);
            let line = format!("%tn_s{} = type {body}\n", def.0);
            self.header.push_str(&line);
            self.struct_defined.insert(def, true);
        }
        // Generic struct instances: the substituted fields, honoring the
        // declaration's `@repr(packed)`/`@align(N)` (Phase 32 §5.3 / P32.5.1).
        for (index, inst) in self.struct_instances.iter().enumerate() {
            let name = format!("%tn_s{}_{}", inst.def.0, index);
            let packed = self.tables.struct_packed.contains(&inst.def);
            let requested = self.tables.struct_align.get(&inst.def).copied();
            let field_types: Vec<String> = inst
                .fields
                .iter()
                .map(|ty| {
                    self.mask_field_storage_type(*ty)
                        .unwrap_or_else(|| self.llvm_type(*ty))
                })
                .collect();
            let body = self.padded_struct_type(&field_types, &inst.fields, packed, requested);
            let line = format!("{name} = type {body}\n");
            self.header.push_str(&line);
        }
    }

    /// LLVM text of a struct body, matching the canonical layout (Phase 32 §5.3
    /// / P32.2.19). A struct with `@align(N)` carries a trailing zero-length
    /// `[0 x <N x i8>]`: the array's alignment is `N`, so the struct's ABI
    /// alignment becomes `N` and LLVM's own field placement, size rounding, and
    /// nested/array stride then reproduce the canonical layout. A struct whose
    /// alignment is raised only by a field inherits that field's alignment, so
    /// it needs no extra member. A `@repr(packed)` struct keeps the packed
    /// `<{ … }>` body, whose size is already exact. The zero-length member is
    /// last, so no field index shifts.
    fn padded_struct_type(
        &self,
        field_types: &[String],
        field_tys: &[TyId],
        packed: bool,
        requested: Option<u32>,
    ) -> String {
        if packed {
            return format!("<{{ {} }}>", field_types.join(", "));
        }
        let mut parts: Vec<String> = field_types.to_vec();
        let (_, align) = ty::struct_layout(self.tables, self.cx, field_tys, false, requested);
        if requested.is_some() && align > 1 {
            parts.push(format!("[0 x <{align} x i8>]"));
        }
        format!("{{ {} }}", parts.join(", "))
    }

    /// Class object aggregate types (`%tn_c{def}`), base-first field layout.
    /// A generic class declaration has no object of its own; its instances
    /// are emitted per instance (`%tn_c{def}_{index}`, class monomorphization C4).
    pub(crate) fn emit_class_types(&mut self) {
        for def in self.plain_class_defs() {
            let fields: Vec<TyId> = self
                .tables
                .class_layout
                .get(&def)
                .map(|layout| layout.iter().map(|f| f.ty).collect())
                .unwrap_or_default();
            // Precise type descriptor + trace for the class object (Phase 18).
            // Phase 30 rev 5 (D2): the size includes the vtable pointer and is
            // rounded to the object's alignment (the layout starts the fields
            // after the vtable). Computed from the class's field types here by
            // `ty::class_object_size_align`, the single owner, after the
            // generic-instance field resolves (`class Holder { a: Array<i32> }`,
            // A34-14, RC-11). This matches the emitted `%tn_c{def}` aggregate.
            let (_, align) = ty::class_object_size_align(self.tables, self.cx, def);
            self.emit_class_object(&def.0.to_string(), &fields, align);
        }
        for index in self.generic_class_instances() {
            let inst = &self.struct_instances[index];
            let (def, substs, consts) = (inst.def, inst.substs.clone(), inst.consts.clone());
            if ty::layout::class_instance_needs_c5(self.tables, def) {
                // A declaration-level failure: anchor at the class declaration.
                let span = self.defs.get(def).span;
                self.error_at(
                    Some(span),
                    "E0701",
                    format!(
                        "cannot generate LLVM for class `{}`: an `implements` block at concrete type arguments of a generic class is not supported yet (class monomorphization C5c)",
                        self.defs.get(def).name.as_ref()
                    ),
                );
                continue;
            }
            let Some(layout) = ty::layout::class_instance_layout(
                self.tables,
                self.cx,
                self.struct_instances,
                def,
                &substs,
                &consts,
            ) else {
                self.unsupported.borrow_mut().insert(format!(
                    "generic class `{}` (unregistered instance layout)",
                    self.defs.get(def).name.as_ref()
                ));
                continue;
            };
            let fields: Vec<TyId> = layout.iter().map(|f| f.ty).collect();
            let (_, align) = ty::layout::class_instance_object_size_align(
                self.tables,
                self.cx,
                self.struct_instances,
                def,
                &substs,
                &consts,
            )
            .unwrap_or((8, 8));
            self.emit_class_object(&class_instance_key(def, index), &fields, align);
        }
    }

    /// The `%tn_c<key>` aggregate, its descriptor and its trace function, shared by
    /// a non-generic class (`<def>`) and a generic instance (`<def>_<index>`).
    fn emit_class_object(&mut self, key: &str, fields: &[TyId], align: u32) {
        let mut line = format!("%tn_c{key} = type {{ ptr");
        for ty in fields {
            line.push_str(", ");
            line.push_str(&self.llvm_type(*ty));
        }
        line.push_str(" }\n");
        self.header.push_str(&line);
        // Phase 18 descriptor: `{ size, align, trace, drop }`. The size is the
        // emitted `%tn_c{key}` aggregate's own size (`getelementptr … i32 1`
        // from null), not the canonical layout value: the aggregate is what the
        // allocation carves out, and the two can differ when the emitted type
        // pads differently (CR-codegen-llvm-06). The C backend uses
        // `sizeof(tn_c{key})`, so each backend reports the size of the type it
        // emits; the field is inert today (the runtime reads `o->size` and
        // `d->trace`, never `d->size`).
        self.globals.push(format!(
            "@tn_desc_class{key} = internal global {TYPEDESC} \
             {{ i64 ptrtoint (ptr getelementptr (%tn_c{key}, ptr null, i32 1) to i64), \
             i64 {align}, ptr @tn_trace_class{key}, ptr null }}, align 8\n",
            TYPEDESC = runtime_c::TN_TYPEDESC_IR
        ));
        self.temp = 0;
        let _ = writeln!(
            self.body,
            "define internal void @tn_trace_class{key}(ptr %p, i64 %size, ptr %marker) {{"
        );
        self.body.push_str("bb0:\n");
        for (index, ty) in fields.iter().enumerate() {
            let slot = self.fresh();
            let _ = writeln!(
                self.body,
                "  {slot} = getelementptr %tn_c{key}, ptr %p, i32 0, i32 {}",
                index + 1
            );
            self.emit_trace_value(*ty, &slot, 0);
        }
        self.body.push_str("  ret void\n}\n\n");
    }

    /// Vtable globals of every class object (C5b): a non-generic class `<def>` and
    /// each generic instance `<def>_<index>`, one entry per slot naming the method
    /// that fills it.
    pub(crate) fn emit_vtables(&mut self, mir: &mir::Mir) {
        for def in self.plain_class_defs() {
            let args = GenericArgs::types_only(Vec::new());
            self.emit_vtable(mir, def, &args, &def.0.to_string());
        }
        for index in self.generic_class_instances() {
            let inst = &self.struct_instances[index];
            let def = inst.def;
            let args = GenericArgs {
                types: inst.substs.iter().map(|t| self.cx.resolve(*t)).collect(),
                consts: inst.consts.clone(),
            };
            self.emit_vtable(mir, def, &args, &class_instance_key(def, index));
        }
    }

    /// One class object's vtable global `@tn_vt<key>`.
    fn emit_vtable(&mut self, mir: &mir::Mir, def: resolve::DefId, args: &GenericArgs, key: &str) {
        let size = self.tables.vtable_size.get(&def).copied().unwrap_or(0);
        let plan = self
            .tables
            .class_vtables
            .get(&(def, args.clone()))
            .cloned()
            .unwrap_or_default();
        let entries: Vec<String> = (0..size.max(1))
            .map(|slot| match plan.get(slot as usize).cloned().flatten() {
                Some((method, margs)) if slot < size => {
                    format!("ptr {}", self.method_instance_name(mir, method, &margs))
                }
                _ => "ptr null".to_string(),
            })
            .collect();
        self.globals.push(format!(
            "@tn_vt{key} = internal global [{} x ptr] [{}]\n",
            size.max(1),
            entries.join(", ")
        ));
    }

    /// The symbol of a method instance a vtable names: `@tn_f<def>` for a method of
    /// a non-generic class, else the instance's body symbol from the MIR.
    fn method_instance_name(
        &self,
        mir: &mir::Mir,
        method: resolve::DefId,
        args: &GenericArgs,
    ) -> String {
        if args.types.is_empty() && args.consts.is_empty() {
            return format!("@tn_f{}", method.0);
        }
        match mir.instance_names.get(&(method, args.clone())) {
            Some(name) => format!("@{name}"),
            None => {
                self.unsupported.borrow_mut().insert(format!(
                    "virtual method `{}` of a generic class (uninstantiated)",
                    self.defs.get(method).name.as_ref()
                ));
                "null".to_string()
            }
        }
    }

    /// Non-generic class definitions in definition order (the keys `<def>`). A
    /// generic class declaration is excluded: its instances are listed by
    /// `generic_class_instances`.
    pub(crate) fn plain_class_defs(&self) -> Vec<resolve::DefId> {
        let mut defs: Vec<resolve::DefId> = self
            .tables
            .class_layout
            .keys()
            .copied()
            .filter(|d| !self.is_generic_class_def(*d))
            .collect();
        defs.sort_by_key(|d| d.0);
        defs
    }

    /// Whether a class declaration carries type or const parameters.
    pub(crate) fn is_generic_class_def(&self, def: resolve::DefId) -> bool {
        self.tables
            .struct_generics
            .get(&def)
            .is_some_and(|g| !g.is_empty())
    }

    /// Indices of the generic class instances in `struct_instances`. A
    /// non-generic class is also registered there with empty arguments; those
    /// are excluded (they keep the `<def>` names).
    pub(crate) fn generic_class_instances(&self) -> Vec<usize> {
        self.struct_instances
            .iter()
            .enumerate()
            .filter(|(_, inst)| {
                self.tables.class_layout.contains_key(&inst.def)
                    && (!inst.substs.is_empty() || !inst.consts.is_empty())
            })
            .map(|(index, _)| index)
            .collect()
    }

    /// The LLVM spelling key of a class type: `<def>` for a non-generic class (the
    /// historical names), `<def>_<index>` for a generic instance by its
    /// `struct_instances` index (class monomorphization C4).
    pub(crate) fn class_key(&self, def: resolve::DefId, substs: &GenericArgs) -> String {
        if substs.types().is_empty() && substs.consts.is_empty() {
            return def.0.to_string();
        }
        match self.class_instance_index(def, substs) {
            Some(index) => class_instance_key(def, index),
            None => {
                self.unsupported.borrow_mut().insert(format!(
                    "generic class `{}` (unrecorded instantiation)",
                    self.defs.get(def).name.as_ref()
                ));
                format!("{}_missing", def.0)
            }
        }
    }

    /// Index of a generic class instance in `struct_instances`, matched on the
    /// definition, the resolved type arguments and the const arguments.
    fn class_instance_index(&self, def: resolve::DefId, substs: &GenericArgs) -> Option<usize> {
        let resolved: Vec<TyId> = substs.types().iter().map(|t| self.cx.resolve(*t)).collect();
        self.struct_instances.iter().position(|inst| {
            inst.def == def
                && inst.consts == substs.consts
                && inst.substs.len() == resolved.len()
                && inst
                    .substs
                    .iter()
                    .zip(&resolved)
                    .all(|(a, b)| self.cx.resolve(*a) == *b)
        })
    }

    /// Size and alignment of a class object: a non-generic class, or a generic
    /// instance from its registry (`class_instance_object_size_align`).
    pub(crate) fn class_object_layout(
        &self,
        def: resolve::DefId,
        substs: &GenericArgs,
    ) -> (u32, u32) {
        if substs.types().is_empty() && substs.consts.is_empty() {
            return ty::class_object_size_align(self.tables, self.cx, def);
        }
        ty::layout::class_instance_object_size_align(
            self.tables,
            self.cx,
            self.struct_instances,
            def,
            substs.types(),
            &substs.consts,
        )
        .unwrap_or((8, 8))
    }

    /// The vtable keys (`@tn_vt<key>`) identifying an instance of `target` in an
    /// `is` test: the candidate class objects of a class target (C5b), or the
    /// implementers of an interface target.
    pub(crate) fn is_vtable_keys(&self, target: TyId) -> Vec<String> {
        let resolved = self.cx.resolve(target);
        if let TyKind::Class(tdef, tsubs) = self.cx.kind(resolved).clone() {
            return self.class_is_keys(tdef, &tsubs);
        }
        self.is_candidates(target)
            .into_iter()
            .map(|d| d.0.to_string())
            .collect()
    }

    /// The vtable keys of the class objects an `is` test on the class `tdef` at
    /// `tsubs` matches (C5b): the candidate plan of the target, each object's key.
    pub(crate) fn class_is_keys(&self, tdef: resolve::DefId, tsubs: &GenericArgs) -> Vec<String> {
        let resolved = GenericArgs {
            types: tsubs.types.iter().map(|t| self.cx.resolve(*t)).collect(),
            consts: tsubs.consts.clone(),
        };
        match self.tables.class_is_candidates.get(&(tdef, resolved)) {
            Some(candidates) => candidates
                .iter()
                .map(|(def, args)| self.class_key(*def, args))
                .collect(),
            None => vec![self.class_key(tdef, tsubs)],
        }
    }

    /// Interface implementation tables: per `(concrete, interface)` pair, a
    /// trampoline per interface slot. Trampolines take `ptr %data` and forward
    /// to the concrete method (loading for struct receivers).
    pub(crate) fn emit_itables(&mut self, mir: &mir::Mir) {
        let tables = self.tables;
        let mut pairs: Vec<(resolve::DefId, resolve::DefId)> = tables
            .impls
            .iter()
            .flat_map(|(def, ifaces)| {
                ifaces.iter().flat_map(move |(i, _)| {
                    ty::interface_closure(tables, *i)
                        .into_iter()
                        .map(move |iface| (*def, iface))
                })
            })
            .collect();
        pairs.sort();
        pairs.dedup();

        let mut emitted: Vec<(resolve::DefId, resolve::DefId)> = Vec::new();
        // Per-instantiation tables and the trampolines they need (Phase 50 I4).
        let mut emitted_inst: Vec<(resolve::DefId, resolve::DefId, String)> = Vec::new();
        let mut instance_globals: Vec<(Vec<String>, String)> = Vec::new();
        // Itables with identical method-pointer contents share one global
        // (Phase 27 dedup).
        let mut by_content: HashMap<Vec<String>, String> = HashMap::new();
        let mut tables: Vec<(Vec<String>, String)> = Vec::new();
        let no_gc_gc = self.no_gc_gc_allocator();
        for (def, iface) in pairs {
            if Some(def) == no_gc_gc {
                continue;
            }
            if ty::layout::class_instance_needs_c5(self.tables, def) {
                continue; // reported by `emit_class_instance_agg`
            }
            // Phase 50 I4: an implementer whose `implements` block is at its
            // own declaration parameters has no declaration-time itable — its
            // method pointers depend on the receiver instantiation, so the
            // trampoline cannot be emitted here. Dynamic use of such an
            // implementer is a registered residual; it fails loudly at the
            // construction site (the table global is then undeclared) rather
            // than emitting a wrong-typed or uninstantiated table.
            if self.tables.impl_receiver_params.contains_key(&def) {
                // Phase 50 I4 / P50-I4-R2: an implementer whose block is at its
                // own declaration parameters has no declaration-time itable, since
                // its method pointers depend on the receiver instantiation, so it
                // gets one per *concrete* instantiation, with the instantiation in
                // the table's name (which the construction site looks up from the
                // receiver's substitution).
                if ty::interface_declares_generic_method(self.tables, iface) {
                    continue;
                }
                let names = self
                    .tables
                    .interface_method_order
                    .get(&iface)
                    .cloned()
                    .unwrap_or_default();
                if names.is_empty() {
                    continue;
                }
                let insts: Vec<GenericArgs> = self
                    .struct_instances
                    .iter()
                    .filter(|i| i.def == def && (!i.substs.is_empty() || !i.consts.is_empty()))
                    .map(|i| GenericArgs {
                        types: i.substs.iter().map(|t| self.cx.resolve(*t)).collect(),
                        consts: i.consts.clone(),
                    })
                    .collect();
                for substs in insts {
                    let identity = substs.interface_key(self.cx);
                    let suffix = format!("_{identity}");
                    let mut entries: Vec<String> = Vec::new();
                    let mut complete = true;
                    for name in &names {
                        let concrete = ty::find_concrete_method_in(self.tables, def, name);
                        let method = concrete.or_else(|| {
                            ty::tables::find_interface_default_in(self.tables, iface, name)
                        });
                        match method {
                            // Phase 52 rev 2: a receiver-less method is an associated function,
                            // never dispatched through an itable.
                            Some(mdef) if self.tables.static_methods.contains(&mdef) => {
                                entries.push("ptr null".to_string());
                            }
                            Some(mdef) => {
                                // A default method is instantiated at its receiver type (C5c).
                                let target = if concrete.is_some() {
                                    mir.instance_names
                                        .get(&(mdef, substs.clone()))
                                        .cloned()
                                } else {
                                    mir.generic_default_instance(self.cx, def, &substs, mdef)
                                };
                                let Some(target) = target else {
                                    // No body was instantiated for this method, so
                                    // this slot cannot be filled.
                                    complete = false;
                                    break;
                                };
                                let key = (def, mdef, identity.clone());
                                if !emitted_inst.contains(&key) {
                                    let Some(body) = mir.bodies.iter().find(|b| b.name == target)
                                    else {
                                        complete = false;
                                        break;
                                    };
                                    let recv = body.locals.first().map(|l| l.ty).unwrap_or(TyId(0));
                                    let args: Vec<TyId> = body
                                        .locals
                                        .iter()
                                        .take(body.arg_count)
                                        .skip(1)
                                        .map(|l| l.ty)
                                        .collect();
                                    emitted_inst.push(key);
                                    self.emit_itable_trampoline_for(
                                        def, mdef, &target, &suffix, recv, body.ret, &args,
                                    );
                                }
                                entries.push(format!("ptr @tn_itf_{}_{}{}", def.0, mdef.0, suffix));
                            }
                            None => entries.push("ptr null".to_string()),
                        }
                    }
                    if !complete {
                        continue;
                    }
                    let table = format!("@tn_it_{}_{}{}", def.0, iface.0, suffix);
                    self.itable_names_inst
                        .insert((def, iface, identity), table.clone());
                    instance_globals.push((entries, table));
                }
                continue;
            }
            // Phase 48 §5.10: an interface declaring a generic method is not
            // object-safe (E2506), so it can never form a dynamic value and no
            // itable/trampoline is representable for it. Skip it (the dynamic
            // use was already rejected during type checking).
            if ty::interface_declares_generic_method(self.tables, iface) {
                continue;
            }
            let names = self
                .tables
                .interface_method_order
                .get(&iface)
                .cloned()
                .unwrap_or_default();
            if names.is_empty() {
                continue;
            }
            let entries: Vec<String> = names
                .iter()
                .map(|name| {
                    let concrete = ty::find_concrete_method_in(self.tables, def, name);
                    let method = concrete.or_else(|| {
                        ty::tables::find_interface_default_in(self.tables, iface, name)
                    });
                    match method {
                        // Phase 52 rev 2: a receiver-less method is never dispatched through an itable.
                        Some(mdef) if self.tables.static_methods.contains(&mdef) => {
                            "ptr null".to_string()
                        }
                        Some(mdef) => {
                            let target = if concrete.is_some() {
                                format!("tn_f{}", mdef.0)
                            } else if let Some(body) = mir.default_method_body(self.cx, def, mdef) {
                                body.name.clone()
                            } else {
                                self.error(
                                    "E9003",
                                    "missing concrete default-method instance for itable",
                                );
                                return "ptr null".to_string();
                            };
                            let key = (def, mdef);
                            if !emitted.contains(&key) {
                                emitted.push(key);
                                self.emit_itable_trampoline(def, mdef, &target);
                            }
                            format!("ptr @tn_itf_{}_{}", def.0, mdef.0)
                        }
                        None => "ptr null".to_string(),
                    }
                })
                .collect();
            let global = match by_content.get(&entries) {
                Some(existing) => existing.clone(),
                None => {
                    let name = format!("@tn_it_{}_{}", def.0, iface.0);
                    by_content.insert(entries.clone(), name.clone());
                    tables.push((entries, name.clone()));
                    name
                }
            };
            self.itable_names.insert((def, iface), global);
        }
        for (entries, name) in &tables {
            self.globals.push(format!(
                "{name} = internal global [{} x ptr] [{}]\n",
                entries.len(),
                entries.join(", ")
            ));
        }
        for (entries, name) in &instance_globals {
            self.globals.push(format!(
                "{name} = internal global [{} x ptr] [{}]\n",
                entries.len(),
                entries.join(", ")
            ));
        }
    }

    /// Emits a trampoline forwarding to `mdef`, for an implementer whose
    /// block is at its own declaration parameters (no instantiation suffix).
    pub(crate) fn emit_itable_trampoline(
        &mut self,
        def: resolve::DefId,
        mdef: resolve::DefId,
        target: &str,
    ) {
        let Some(sig) = self.tables.fn_sigs.get(&mdef).cloned() else {
            return;
        };
        self.emit_itable_trampoline_for(
            def,
            mdef,
            target,
            "",
            sig.params[0],
            sig.ret,
            &sig.params[1..],
        );
    }

    /// As `emit_itable_trampoline`, but for one concrete instantiation:
    /// the receiver, result, and argument types are the instantiated ones (a
    /// declaration signature may still mention the implementer's parameters) and
    /// the trampoline name carries `suffix`, so each instantiation gets its own
    /// (Phase 50 I4 / P50-I4-R2).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn emit_itable_trampoline_for(
        &mut self,
        def: resolve::DefId,
        mdef: resolve::DefId,
        target: &str,
        suffix: &str,
        recv_param: TyId,
        ret_param: TyId,
        arg_params: &[TyId],
    ) {
        let is_class = self.tables.class_layout.contains_key(&def);
        // Phase 41 rev 13 (BLK-3 slice 1): a slot that returns a place carries the
        // pointer, exactly as its implementation's definition does.
        let ret = if ty::tables::returns_place(self.cx, self.tables, mdef) {
            "ptr".to_string()
        } else {
            self.llvm_type(ret_param)
        };
        let arg_types: Vec<String> = arg_params.iter().map(|t| self.llvm_type(*t)).collect();
        let mut sig_params: Vec<String> = vec!["ptr %data".to_string()];
        for (index, ty) in arg_types.iter().enumerate() {
            // A write-access parameter is passed by reference: the concrete
            // definition declares it as a pointer, so the trampoline's own
            // parameter is that same pointer and the forwarding call passes it
            // through unchanged (the C backend's emit_itable_trampoline_for
            // does the same; without it the trampoline forwards a slice value
            // into a pointer parameter and the callee reads garbage).
            if self.param_is_by_ref(mdef, index + 1) {
                sig_params.push(format!("ptr %a{index}"));
            } else {
                sig_params.push(format!("{ty} %a{index}"));
            }
        }
        self.temp = 0;
        let _ = writeln!(
            self.body,
            "define internal {ret} @tn_itf_{}_{}{}({}) {{",
            def.0,
            mdef.0,
            suffix,
            sig_params.join(", ")
        );
        let (recv_ty, recv) = if is_class || self.param_is_by_ref(mdef, 0) {
            ("ptr".to_string(), "%data".to_string())
        } else {
            // A primitive implementer (`i32 implements cmp.Equatable`) passes
            // its receiver by value as a scalar, not as a nominal `%tn_s{def}`
            // (Phase 50 §3.5). A `Self`-typed default-method signature keeps
            // the nominal spelling.
            let value_ty = match self.cx.kind(self.cx.resolve(recv_param)).clone() {
                TyKind::Bool
                | TyKind::Char
                | TyKind::Int(_)
                | TyKind::Uint(_)
                | TyKind::Float(_)
                | TyKind::Str => self.llvm_type(recv_param),
                TyKind::Enum(..) => self.llvm_type(recv_param),
                // A declaration-parameter receiver spells the generic aggregate;
                // an instantiated one spells the instance aggregate.
                _ if suffix.is_empty() => format!("%tn_s{}", def.0),
                _ => self.llvm_type(recv_param),
            };
            let loaded = self.fresh();
            let _ = writeln!(self.body, "  {loaded} = load {value_ty}, ptr %data");
            (value_ty, loaded)
        };
        let mut call_args: Vec<String> = vec![format!("{recv_ty} {recv}")];
        for (index, ty) in arg_types.iter().enumerate() {
            if self.param_is_by_ref(mdef, index + 1) {
                call_args.push(format!("ptr %a{index}"));
            } else {
                call_args.push(format!("{ty} %a{index}"));
            }
        }
        if ret == "void" {
            let _ = writeln!(self.body, "  call void @{target}({})", call_args.join(", "));
            self.body.push_str("  ret void\n}\n");
        } else {
            let result = self.fresh();
            let _ = writeln!(
                self.body,
                "  {result} = call {ret} @{target}({})",
                call_args.join(", ")
            );
            let _ = writeln!(self.body, "  ret {ret} {result}");
            self.body.push_str("}\n");
        }
    }

    pub(crate) fn emit_env_types(&mut self, mir: &Mir) {
        let envs: Vec<(u32, Vec<TyId>)> = mir
            .bodies
            .iter()
            .filter_map(|body| body.closure.map(|id| (id, body.capture_tys.clone())))
            .collect();
        for (id, capture_tys) in &envs {
            let mut line = format!("%tn_env{id} = type {{ ");
            for (index, ty) in capture_tys.iter().enumerate() {
                if index > 0 {
                    line.push_str(", ");
                }
                line.push_str(&self.llvm_type(*ty));
            }
            line.push_str(" }\n");
            self.header.push_str(&line);
            // Precise type descriptor (Phase 18): `{ size, align, trace, drop }`.
            // The size is the emitted `%tn_env{id}` aggregate's own size, not the
            // sum of the capture sizes, which ignores the aggregate's padding
            // (captures `i8` + `i64` sum to 9 while the object is 16 bytes) —
            // CR-codegen-llvm-06. The C backend uses `sizeof(tn_env{id})`, so
            // both report the size of the type they emit; the field is inert
            // today (the runtime reads `o->size`/`d->trace`, never `d->size`).
            self.globals.push(format!(
                "@tn_desc_env{id} = internal global {TYPEDESC} \
                 {{ i64 ptrtoint (ptr getelementptr (%tn_env{id}, ptr null, i32 1) to i64), \
                 i64 8, ptr @tn_trace_env{id}, ptr @tn_drop_env{id} }}, align 8\n",
                TYPEDESC = runtime_c::TN_TYPEDESC_IR
            ));
        }
        for (id, capture_tys) in &envs {
            self.emit_env_trace(*id, capture_tys);
        }
        for (id, capture_tys) in &envs {
            self.emit_env_drop(*id, capture_tys);
        }
        self.header.push('\n');
    }

    /// Emits the environment's deterministic destructor (Phase 17 §6.6,
    /// A17-01): the by-value captures that need drop, in reverse environment
    /// order. A by-reference capture is an `i64` address and never needs drop.
    pub(crate) fn emit_env_drop(&mut self, id: u32, capture_tys: &[TyId]) {
        self.temp = 0;
        let _ = writeln!(
            self.body,
            "define internal void @tn_drop_env{id}(ptr %p, i64 %size) {{"
        );
        self.body.push_str("bb0:\n");
        for (index, ty) in capture_tys.iter().enumerate().rev() {
            if !ty::needs_drop_of(self.cx, self.tables, self.struct_instances, *ty) {
                continue;
            }
            let slot = self.fresh();
            let _ = writeln!(
                self.body,
                "  {slot} = getelementptr %tn_env{id}, ptr %p, i32 0, i32 {index}"
            );
            self.emit_drop_value(*ty, &slot, 0);
        }
        self.body.push_str("  ret void\n}\n\n");
    }

    /// Emits the precise GC trace function for a closure environment.
    pub(crate) fn emit_env_trace(&mut self, id: u32, capture_tys: &[TyId]) {
        self.temp = 0;
        let _ = writeln!(
            self.body,
            "define internal void @tn_trace_env{id}(ptr %p, i64 %size, ptr %marker) {{"
        );
        self.body.push_str("bb0:\n");
        for (index, ty) in capture_tys.iter().enumerate() {
            let slot = self.fresh();
            let _ = writeln!(
                self.body,
                "  {slot} = getelementptr %tn_env{id}, ptr %p, i32 0, i32 {index}"
            );
            self.emit_trace_value(*ty, &slot, 0);
        }
        self.body.push_str("  ret void\n}\n\n");
    }

    /// Emits `marker(&slot)` calls for the managed-pointer slots of a value of
    /// `ty` located at pointer `ptr` (Phase 18).
    pub(crate) fn emit_trace_value(&mut self, ty: TyId, ptr: &str, depth: u32) {
        if depth > 32 {
            // Past the glue depth cap a managed slot below would go untraced;
            // report it (E2204) instead. A subtree with no slot needs no glue.
            if self.has_traced_slots(ty) {
                self.error(
                    "E2204",
                    "type nesting exceeds the drop/trace glue limit (32)",
                );
            }
            return;
        }
        // A unit payload has no value to trace: its aggregate member is the
        // placeholder byte (§6.3 `Result<void, E>`).
        if matches!(
            self.cx.kind(self.cx.resolve(ty)),
            TyKind::Unit | TyKind::Never
        ) {
            return;
        }
        let resolved = self.cx.resolve(ty);
        match self.cx.kind(resolved).clone() {
            TyKind::QualifiedOutput(inner, access) => {
                if (ty::TaskOutput {
                    ty: inner,
                    access: Some(access),
                })
                .is_place(self.cx)
                {
                    let _ = writeln!(self.body, "  call void %marker(ptr {ptr})");
                } else {
                    self.emit_trace_value(inner, ptr, depth + 1);
                }
            }
            TyKind::Str => {
                let slot = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {slot} = getelementptr %tn_string, ptr {ptr}, i32 0, i32 0"
                );
                let _ = writeln!(self.body, "  call void %marker(ptr {slot})");
            }
            TyKind::Func(f) => {
                // Only a closure owns a traced environment (Phase 49 §2.6).
                if f.abi == ty::FunctionAbi::Internal {
                    let slot = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {slot} = getelementptr %tn_closure, ptr {ptr}, i32 0, i32 1"
                    );
                    let _ = writeln!(self.body, "  call void %marker(ptr {slot})");
                }
            }
            // A class value is itself a managed pointer; `ptr` is its slot.
            TyKind::Class(_, _) => {
                let _ = writeln!(self.body, "  call void %marker(ptr {ptr})");
            }
            TyKind::Interface(_, _) => {
                let slot = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {slot} = getelementptr {{ ptr, ptr }}, ptr {ptr}, i32 0, i32 0"
                );
                let _ = writeln!(self.body, "  call void %marker(ptr {slot})");
            }
            TyKind::Slice(_) | TyKind::OwnedSlice(_) | TyKind::RawColumn(_) => {
                let slot = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {slot} = getelementptr {{ ptr, i64 }}, ptr {ptr}, i32 0, i32 0"
                );
                let _ = writeln!(self.body, "  call void %marker(ptr {slot})");
            }
            // A raw pointer is a conservative slot (Phase 18 §5.4/§6.4, A18-02):
            // `ptr` is the pointer-sized slot itself; `tn_gc_mark_slot` marks
            // only when the value lands in a managed object, so a raw pointer
            // into the managed heap keeps its object alive and otherwise only
            // over-retains.
            TyKind::Ptr(_) | TyKind::NonNull(_) | TyKind::Pinned(_) | TyKind::AlignedPtr(_, _) => {
                let _ = writeln!(self.body, "  call void %marker(ptr {ptr})");
            }
            TyKind::Distinct(def) => {
                if let Some(base) = self.tables.distinct_base.get(&def).copied() {
                    self.emit_trace_value(base, ptr, depth + 1);
                }
            }
            TyKind::Optional(inner) => {
                let opt_ty = self.llvm_type(resolved);
                let tag = self.fresh();
                let _ = writeln!(self.body, "  {tag} = load i1, ptr {ptr}");
                let base = self.fresh().trim_start_matches('%').to_string();
                let _ = writeln!(self.body, "  br i1 {tag}, label %od{base}, label %oc{base}");
                let _ = writeln!(self.body, "od{base}:");
                let slot = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {slot} = getelementptr {opt_ty}, ptr {ptr}, i32 0, i32 1"
                );
                self.emit_trace_value(inner, &slot, depth + 1);
                let _ = writeln!(self.body, "  br label %oc{base}");
                let _ = writeln!(self.body, "oc{base}:");
            }
            TyKind::Result(ok, err) => {
                let res_ty = self.llvm_type(resolved);
                let tag = self.fresh();
                let _ = writeln!(self.body, "  {tag} = load i1, ptr {ptr}");
                let base = self.fresh().trim_start_matches('%').to_string();
                let _ = writeln!(self.body, "  br i1 {tag}, label %rd{base}, label %re{base}");
                let _ = writeln!(self.body, "rd{base}:");
                let ok_slot = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {ok_slot} = getelementptr {res_ty}, ptr {ptr}, i32 0, i32 1"
                );
                self.emit_trace_value(ok, &ok_slot, depth + 1);
                let _ = writeln!(self.body, "  br label %rc{base}");
                let _ = writeln!(self.body, "re{base}:");
                let err_slot = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {err_slot} = getelementptr {res_ty}, ptr {ptr}, i32 0, i32 2"
                );
                self.emit_trace_value(err, &err_slot, depth + 1);
                let _ = writeln!(self.body, "  br label %rc{base}");
                let _ = writeln!(self.body, "rc{base}:");
            }
            // User-defined enum payloads (G07 core): switch on the tag and
            // trace the active variant's fields (the depth cap above bounds
            // by-value cycles).
            TyKind::Enum(def, substs) => {
                // A `@repr` enum is a fieldless scalar with no traced payload.
                if ty::enum_repr(self.tables, def).is_some() {
                    return;
                }
                let tag = self.fresh();
                let _ = writeln!(self.body, "  {tag} = load i32, ptr {ptr}");
                let base = self.fresh().trim_start_matches('%').to_string();
                let payloads = ty::enum_payload_tys(self.tables, self.cx, def, &substs);
                let layout = ty::enum_layout(self.tables, self.cx, def, &substs);
                for (disc, payload) in payloads.iter().enumerate() {
                    let is_last = disc + 1 == payloads.len();
                    let test = self.fresh();
                    let _ = writeln!(self.body, "  {test} = icmp eq i32 {tag}, {disc}");
                    let done = format!("ec{base}");
                    let arm = if is_last {
                        done.clone()
                    } else {
                        format!("et{base}_{disc}")
                    };
                    let _ = writeln!(
                        self.body,
                        "  br i1 {test}, label %ev{base}_{disc}, label %{arm}"
                    );
                    let _ = writeln!(self.body, "ev{base}_{disc}:");
                    for (field, ty) in payload.iter().enumerate() {
                        let off = layout.payload_base
                            + layout
                                .variants
                                .get(disc)
                                .and_then(|v| v.field_offsets.get(field).copied())
                                .unwrap_or(0);
                        let slot = self.fresh();
                        let _ = writeln!(
                            self.body,
                            "  {slot} = getelementptr i8, ptr {ptr}, i64 {off}"
                        );
                        self.emit_trace_value(*ty, &slot, depth + 1);
                    }
                    let _ = writeln!(self.body, "  br label %{done}");
                    if !is_last {
                        let _ = writeln!(self.body, "{arm}:");
                    }
                }
                let _ = writeln!(self.body, "ec{base}:");
            }
            TyKind::Struct(_, _) => {
                let struct_ty = self.llvm_type(resolved);
                let fields =
                    ty::type_fields_of(self.cx, self.tables, self.struct_instances, resolved);
                for (index, (_, field)) in fields.into_iter().enumerate() {
                    let slot = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {slot} = getelementptr {struct_ty}, ptr {ptr}, i32 0, i32 {index}"
                    );
                    self.emit_trace_value(field, &slot, depth + 1);
                }
            }
            TyKind::Tuple(elems) => {
                let tuple_ty = self.llvm_type(resolved);
                for (index, elem) in elems.iter().enumerate() {
                    let slot = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {slot} = getelementptr {tuple_ty}, ptr {ptr}, i32 0, i32 {index}"
                    );
                    self.emit_trace_value(*elem, &slot, depth + 1);
                }
            }
            TyKind::Array(elem, n) => {
                let array_ty = self.llvm_type(resolved);
                let len = self.concrete_array_len(resolved, &n);
                for index in 0..len {
                    let slot = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {slot} = getelementptr {array_ty}, ptr {ptr}, i64 0, i64 {index}"
                    );
                    self.emit_trace_value(elem, &slot, depth + 1);
                }
            }
            _ => {}
        }
    }

    /// True when [`emit_trace_value`](Self::emit_trace_value) would emit at
    /// least one managed-pointer slot for `ty` — the predicate that decides
    /// whether a global/`static let` needs a registered GC root (A18-03). It
    /// mirrors `emit_trace_value`'s match exactly, so the two never disagree.
    pub(crate) fn has_traced_slots(&self, ty: TyId) -> bool {
        self.traced_slots_in(ty, &mut std::collections::HashSet::new())
    }

    /// The exact walk behind [`has_traced_slots`](Self::has_traced_slots): a type
    /// already explored without a hit cannot hit later (every composition is an OR),
    /// so `seen` terminates by-value cycles without a depth cap.
    fn traced_slots_in(&self, ty: TyId, seen: &mut std::collections::HashSet<TyId>) -> bool {
        let resolved = self.cx.resolve(ty);
        if !seen.insert(resolved) {
            return false;
        }
        match self.cx.kind(resolved).clone() {
            TyKind::QualifiedOutput(inner, access) => {
                (ty::TaskOutput {
                    ty: inner,
                    access: Some(access),
                })
                .is_place(self.cx)
                    || self.traced_slots_in(inner, seen)
            }
            TyKind::Unit | TyKind::Never => false,
            TyKind::Str => true,
            TyKind::Func(f) => f.abi == ty::FunctionAbi::Internal,
            TyKind::Class(_, _) | TyKind::Interface(_, _) => true,
            TyKind::Slice(_) | TyKind::OwnedSlice(_) | TyKind::RawColumn(_) => true,
            TyKind::Ptr(_) | TyKind::NonNull(_) | TyKind::Pinned(_) | TyKind::AlignedPtr(_, _) => {
                true
            }
            TyKind::Distinct(def) => self
                .tables
                .distinct_base
                .get(&def)
                .copied()
                .is_some_and(|base| self.traced_slots_in(base, seen)),
            TyKind::Optional(inner) => self.traced_slots_in(inner, seen),
            TyKind::Result(ok, err) => {
                self.traced_slots_in(ok, seen) || self.traced_slots_in(err, seen)
            }
            TyKind::Enum(def, substs) => {
                if ty::enum_repr(self.tables, def).is_some() {
                    return false;
                }
                ty::enum_payload_tys(self.tables, self.cx, def, &substs)
                    .iter()
                    .any(|payload| {
                        payload
                            .iter()
                            .any(|field| self.traced_slots_in(*field, seen))
                    })
            }
            TyKind::Struct(_, _) => {
                ty::type_fields_of(self.cx, self.tables, self.struct_instances, resolved)
                    .iter()
                    .any(|(_, field)| self.traced_slots_in(*field, seen))
            }
            TyKind::Tuple(elems) => elems.iter().any(|elem| self.traced_slots_in(*elem, seen)),
            // A symbolic length keeps the element traced (conservative is
            // safe); only a known zero length has nothing to trace (A16-07).
            TyKind::Array(elem, n) => match ty::const_generic::as_usize(&n) {
                Some(0) => false,
                _ => self.traced_slots_in(elem, seen),
            },
            _ => false,
        }
    }

    /// The concrete length of a fixed array at codegen (A16-07).
    ///
    /// Monomorphization must have substituted `N`; a symbolic term here is the
    /// same backend invariant `llvm_type` reports as **E9003**. Returning 0
    /// would silently skip the drops, moves and traces of every element.
    pub(crate) fn concrete_array_len(
        &mut self,
        ty: TyId,
        n: &ty::const_generic::ConstTerm,
    ) -> usize {
        match ty::const_generic::as_usize(n) {
            Some(len) => len.max(0) as usize,
            None => {
                self.note_unsupported(ty);
                0
            }
        }
    }

    /// Emits a precise trace function and descriptor for one piece of program
    /// storage (a top-level global or a local `static let`), so the registered
    /// GC root is traced precisely instead of conservatively (A18-03).
    pub(crate) fn emit_storage_trace(&mut self, ty: TyId, symbol: &str, kind: &str) {
        let size = self.layout_of(ty).0;
        let align = self.layout_of(ty).1;
        self.globals.push(format!(
            "@tn_desc_{kind}_{symbol} = internal global {TYPEDESC} \
             {{ i64 {size}, i64 {align}, ptr @tn_trace_{kind}_{symbol}, ptr null }}, align 8\n",
            TYPEDESC = runtime_c::TN_TYPEDESC_IR
        ));
        self.temp = 0;
        let _ = writeln!(
            self.body,
            "define internal void @tn_trace_{kind}_{symbol}(ptr %p, i64 %size, ptr %marker) {{"
        );
        self.body.push_str("bb0:\n");
        self.emit_trace_value(ty, "%p", 0);
        self.body.push_str("  ret void\n}\n\n");
    }

    /// The LLVM type of a `Result` payload. A unit payload cannot be an
    /// aggregate member (LLVM rejects `void` there), so it is materialised as an
    /// unused `i8`: `Result<void, E>` is a legal signature (§6.3 `Flush`).
    pub(crate) fn result_payload_type(&self, ty: TyId) -> String {
        match self.cx.kind(self.cx.resolve(ty)) {
            TyKind::Unit | TyKind::Never => "i8".to_string(),
            _ => self.llvm_type(ty),
        }
    }

    /// The LLVM integer type of the target's pointer (`usize`/`isize`, A54-10).
    fn pointer_type(&self) -> &'static str {
        if self.cx.pointer_bits() == 32 {
            "i32"
        } else {
            "i64"
        }
    }

    pub(crate) fn llvm_type(&self, ty: TyId) -> String {
        let resolved = self.cx.resolve(ty);
        match self.cx.kind(resolved) {
            TyKind::Bool => "i1".to_string(),
            TyKind::Int(i) => match i {
                IntTy::I8 => "i8",
                IntTy::I16 => "i16",
                IntTy::I32 => "i32",
                IntTy::I64 => "i64",
                // A54-10: the target's pointer width, so a 32-bit target emits
                // `i32` and the type's size matches `layout::size_align`.
                IntTy::Isize => self.pointer_type(),
            }
            .to_string(),
            TyKind::Uint(u) => match u {
                UintTy::U8 => "i8",
                UintTy::U16 => "i16",
                UintTy::U32 => "i32",
                UintTy::U64 => "i64",
                UintTy::Usize => self.pointer_type(),
            }
            .to_string(),
            TyKind::Float(f) => match f {
                FloatTy::F32 => "float",
                FloatTy::F64 => "double",
            }
            .to_string(),
            TyKind::Char => "i32".to_string(),
            TyKind::Str => "%tn_string".to_string(),
            TyKind::Unit | TyKind::Never => "void".to_string(),
            TyKind::Struct(def, substs) => self.struct_type_name(*def, substs),
            TyKind::Class(_, _) => "ptr".to_string(),
            TyKind::Interface(_, _) => "{ ptr, ptr }".to_string(),
            TyKind::Optional(inner) => format!("{{ i1, {} }}", self.llvm_type(*inner)),
            TyKind::Result(ok, err) => format!(
                "{{ i1, {}, {} }}",
                self.result_payload_type(*ok),
                self.result_payload_type(*err)
            ),
            TyKind::Array(elem, n) => {
                // Phase 54 §2.3 item 1 / 1b backend guard: an array length that is
                // still a symbolic term must never reach the IR as a raw term
                // (which clang rejects) — report `E9003` instead.
                if ty::const_generic::as_usize(n).is_none() {
                    self.note_unsupported(ty);
                    return "i32".to_string();
                }
                format!("[{} x {}]", n, self.elem_memory_type(*elem))
            }
            TyKind::Vector(elem, n) => format!("<{} x {}>", n, self.llvm_type(*elem)),
            TyKind::Matrix(elem, r, c) => {
                format!("[{} x <{} x {}>]", c, r, self.llvm_type(*elem))
            }
            TyKind::Simd(elem, n) => format!("<{} x {}>", n, self.llvm_type(*elem)),
            TyKind::Mask(n) => format!("<{n} x i1>"),
            TyKind::Slice(_) | TyKind::OwnedSlice(_) => "{ ptr, i64 }".to_string(),
            TyKind::TypeSet(_) => "{ ptr, i64 }".to_string(),
            TyKind::RawColumn(_) => "{ ptr, i64 }".to_string(),
            TyKind::Range(inner, _) | TyKind::RangeTo(inner, _) | TyKind::RangeFrom(inner) => {
                format!(
                    "{{ {}, {} }}",
                    self.llvm_type(*inner),
                    self.llvm_type(*inner)
                )
            }
            // The full range is fieldless (§3.3): a zero-sized value, the same
            // placeholder byte the unit uses.
            TyKind::RangeFull => "i8".to_string(),
            TyKind::Tuple(elems) => {
                let parts: Vec<String> = elems
                    .iter()
                    .map(|t| {
                        self.mask_field_storage_type(*t)
                            .unwrap_or_else(|| self.llvm_type(*t))
                    })
                    .collect();
                format!("{{ {} }}", parts.join(", "))
            }
            TyKind::QualifiedOutput(inner, access) => {
                if (ty::TaskOutput {
                    ty: *inner,
                    access: Some(*access),
                })
                .is_place(self.cx)
                {
                    "ptr".to_string()
                } else {
                    self.llvm_type(*inner)
                }
            }
            TyKind::PackElement(inner, _) => self.llvm_type(*inner),
            TyKind::Ptr(_) | TyKind::NonNull(_) | TyKind::Pinned(_) | TyKind::AlignedPtr(_, _) => {
                "ptr".to_string()
            }
            TyKind::Distinct(def) => match self.tables.distinct_base.get(def) {
                Some(base) => self.llvm_type(*base),
                None => {
                    self.note_unsupported(ty);
                    "i32".to_string()
                }
            },
            // Enums lower to the canonical tag+payload struct (G07 core,
            // Phase 46 rev 2). Previously `note_unsupported` + `i32`
            // (P0-2/P1-3). A by-value cycle is unrepresentable and loud
            // (E9003) rather than silently truncated.
            TyKind::Enum(def, substs) => {
                // Phase 46/Phase 49 §3.2: an explicit integer representation
                // (`@repr(iN|uN)`) lowers the fieldless enum to that integer.
                if let Some(repr) = ty::enum_repr(self.tables, *def) {
                    return self.llvm_type(repr);
                }
                if ty::enum_layout_truncated(self.tables, self.cx, *def, &substs) {
                    self.note_unsupported(ty);
                    return "i32".to_string();
                }
                self.enum_llvm_type(*def, &substs)
            }
            TyKind::PackTuple { fixed, pack } => {
                let mut elems: Vec<TyId> = fixed.clone();
                if let Some(pack) = pack {
                    let resolved = self.cx.resolve(*pack);
                    match self.cx.kind(resolved).clone() {
                        TyKind::Tuple(inner) => elems.extend(inner),
                        _ => elems.push(resolved),
                    }
                }
                let parts: Vec<String> = elems.iter().map(|t| self.llvm_type(*t)).collect();
                format!("{{ {} }}", parts.join(", "))
            }
            TyKind::Func(f) => match f.abi {
                // Phase 49 §2.6: an `extern(ABI)` function pointer is a plain
                // pointer; the internal closure is a fat `%tn_closure`.
                ty::FunctionAbi::Internal => "%tn_closure".to_string(),
                ty::FunctionAbi::C | ty::FunctionAbi::Native | ty::FunctionAbi::Public => {
                    "ptr".to_string()
                }
            },
            // Phase 52 (`unknown`): the box `{ info: *const TypeInfo, payload:
            // *mut u8 }` (docs/design/unknown-runtime-representation-proposal.md
            // §2.1). Both halves are pointer-sized.
            TyKind::Unknown => {
                // The two halves are opaque pointers, the same spelling the other
                // pointer-like types use (`ptr`, not the integer width).
                "{ ptr, ptr }".to_string()
            }
            _ => {
                // Param/Infer/Error: an internal invariant violation rather than
                // a silently-typed `i32`.
                self.note_unsupported(ty);
                "i32".to_string()
            }
        }
    }

    /// Keep the canonical alignment even when the enum is nested in a Result,
    /// optional or struct. Byte arrays lower to independent i8 values: LLVM
    /// can scatter a live pointer across several spills at an allocation.
    /// The conservative collector needs one intact, aligned word instead.
    pub(crate) fn enum_llvm_type(&self, def: resolve::DefId, substs: &GenericArgs) -> String {
        let layout = ty::enum_layout(self.tables, self.cx, def, substs);
        let word = self.cx.pointer_bytes();
        let mut parts = vec!["i32".to_string()];
        if layout.align > word {
            // A zero-length vector array aligns the next field without
            // packing pointer lanes together into SIMD registers.
            parts.push(format!("[0 x <{} x i8>]", layout.align));
        }
        let bytes = layout.size - layout.payload_base;
        if bytes != 0 {
            if layout.align >= word {
                debug_assert_eq!(bytes % word, 0);
                parts.push(format!("[{} x {}]", bytes / word, self.pointer_type()));
            } else {
                // Under-aligned variants cannot contain a managed pointer.
                parts.push(format!("[{bytes} x i8]"));
            }
        }
        format!("{{ {} }}", parts.join(", "))
    }

    /// Absolute byte offset of payload field `field` of `variant` within
    /// the enum value (G07 core): payload base plus the variant-relative
    /// field offset from the canonical layout.
    pub(crate) fn enum_field_offset(
        &self,
        def: resolve::DefId,
        substs: &GenericArgs,
        variant: resolve::DefId,
        field: u32,
    ) -> u32 {
        let layout = ty::enum_layout(self.tables, self.cx, def, substs);
        let disc = ty::enum_discriminant(self.defs, self.tables, variant) as usize;
        layout.payload_base
            + layout
                .variants
                .get(disc)
                .and_then(|v| v.field_offsets.get(field as usize).copied())
                .unwrap_or(0)
    }

    /// Splits an enum `TyId` into its definition and substitutions (G07 core).
    pub(crate) fn enum_parts(&self, ty: TyId) -> Option<(resolve::DefId, GenericArgs)> {
        match self.cx.kind(self.cx.resolve(ty)).clone() {
            TyKind::Enum(def, substs) => Some((def, substs)),
            _ => None,
        }
    }

    /// LLVM type of a struct field, applying row-major matrix storage.
    /// Memory form of a `mask<N>` struct field: `N` bytes, alignment 1 (spec
    /// P31.2.12a). The SSA value stays `<N x i1>`; the field load and store
    /// convert between the two. `None` for a non-mask type.
    pub(crate) fn mask_field_storage_type(&self, ty: TyId) -> Option<String> {
        let lanes = self.mask_lanes(ty);
        (lanes > 0).then(|| format!("[{lanes} x i8]"))
    }

    /// Memory type of an element of a fixed array or a slice (spec P31.2.12a, the
    /// stride of `[mask<N>; K]` is N): a `mask<N>` element is `[N x i8]`, as a struct
    /// field is. Other element types are their SSA type.
    pub(crate) fn elem_memory_type(&self, elem: TyId) -> String {
        self.mask_field_storage_type(elem)
            .unwrap_or_else(|| self.llvm_type(elem))
    }

    pub(crate) fn field_llvm_type(&self, struct_def: resolve::DefId, field_ty: TyId) -> String {
        if let Some(storage) = self.mask_field_storage_type(field_ty) {
            return storage;
        }
        if let Some((pr, pc)) = ty::physical_matrix_dims(self.cx, self.tables, struct_def, field_ty)
        {
            if let Some((elem, _, _)) = self.matrix_parts(field_ty) {
                let elem_ty = self.llvm_type(elem);
                return format!("[{} x <{} x {}>]", pc, pr, elem_ty);
            }
        }
        self.llvm_type(field_ty)
    }

    /// The emitted aggregate name for a struct application. A non-generic struct
    /// (and a generic struct used inside its declaration, with no registered
    /// instance) falls back to `%tn_s{def}`; a concrete instance is named by its
    /// registered index. The registry key includes the const substitutions so
    /// `Fixed<2>` and `Fixed<3>` do not alias (Phase 54 §2.3 item 5).
    pub(crate) fn struct_type_name(&self, def: resolve::DefId, args: &GenericArgs) -> String {
        let resolved: Vec<TyId> = args.types().iter().map(|t| self.cx.resolve(*t)).collect();
        self.struct_names
            .get(&(def, resolved, args.consts.clone()))
            .cloned()
            .unwrap_or_else(|| format!("%tn_s{}", def.0))
    }

    /// Byte size from the canonical layout (for heap buffers and descriptors).
    pub(crate) fn size_of_ty(&self, ty: TyId) -> u32 {
        self.layout_of(ty).0
    }

    /// `(element, rows, cols)` of a matrix type.
    pub(crate) fn matrix_parts(&self, ty: TyId) -> Option<(TyId, i64, i64)> {
        match self.cx.kind(self.cx.resolve(ty)) {
            TyKind::Matrix(e, r, c) => Some((*e, *r, *c)),
            _ => None,
        }
    }

    /// Element type of a scalar or SIMD value.
    pub(crate) fn elem_of(&self, ty: TyId) -> TyId {
        match self.cx.kind(self.cx.resolve(ty)) {
            TyKind::Simd(e, _) | TyKind::Vector(e, _) => *e,
            _ => ty,
        }
    }

    /// Bit width of an integer element type (0 otherwise).
    pub(crate) fn int_bits(&self, elem: TyId) -> i64 {
        match self.cx.kind(self.cx.resolve(elem)) {
            TyKind::Int(IntTy::I8) | TyKind::Uint(UintTy::U8) => 8,
            TyKind::Int(IntTy::I16) | TyKind::Uint(UintTy::U16) => 16,
            TyKind::Int(IntTy::I32) | TyKind::Uint(UintTy::U32) => 32,
            TyKind::Int(IntTy::I64) | TyKind::Uint(UintTy::U64) => 64,
            // The pointer-width kinds are their own kinds (A54-10): the target's width.
            TyKind::Int(IntTy::Isize) | TyKind::Uint(UintTy::Usize) => {
                i64::from(self.cx.pointer_bits())
            }
            _ => 0,
        }
    }

    /// `(lanes, element)` of a vector or simd type.
    pub(crate) fn vec_shape(&self, ty: TyId) -> (i64, TyId) {
        match self.cx.kind(self.cx.resolve(ty)) {
            TyKind::Vector(elem, lanes) | TyKind::Simd(elem, lanes) => (*lanes, *elem),
            _ => (0, ty),
        }
    }

    /// Only lane zero is read; the second poison vector contributes no lanes.
    pub(crate) fn splat_vector(
        &mut self,
        value: String,
        elem_ty: &str,
        lanes: i64,
        vec_ty: &str,
    ) -> String {
        if lanes <= 0 {
            return "poison".into();
        }
        let inserted = self.fresh();
        let _ = writeln!(
            self.body,
            "  {inserted} = insertelement {vec_ty} poison, {elem_ty} {value}, i32 0"
        );
        if lanes == 1 {
            return inserted;
        }
        let out = self.fresh();
        let _ = writeln!(self.body, "  {out} = shufflevector {vec_ty} {inserted}, {vec_ty} poison, <{lanes} x i32> zeroinitializer");
        out
    }

    /// The LLVM comparison predicate for a scalar/vector compare.
    pub(crate) fn cmp_predicate(
        &self,
        op: ast::BinOp,
        is_float: bool,
        is_unsigned: bool,
    ) -> &'static str {
        match (op, is_float) {
            (ast::BinOp::Eq, true) => "oeq",
            // IEEE `!=` is *unordered* or not equal: a NaN is unequal to
            // everything (including itself), which `one` would make false. The C
            // backend's `!=` is already `une`, so the two must agree here or a
            // NaN comparison diverges by backend (A31-03).
            (ast::BinOp::Ne, true) => "une",
            (ast::BinOp::Lt, true) => "olt",
            (ast::BinOp::Le, true) => "ole",
            (ast::BinOp::Gt, true) => "ogt",
            (ast::BinOp::Ge, true) => "oge",
            (ast::BinOp::Eq, false) => "eq",
            (ast::BinOp::Ne, false) => "ne",
            (ast::BinOp::Lt, false) if is_unsigned => "ult",
            (ast::BinOp::Le, false) if is_unsigned => "ule",
            (ast::BinOp::Gt, false) if is_unsigned => "ugt",
            (ast::BinOp::Ge, false) if is_unsigned => "uge",
            (ast::BinOp::Lt, false) => "slt",
            (ast::BinOp::Le, false) => "sle",
            (ast::BinOp::Gt, false) => "sgt",
            (ast::BinOp::Ge, false) => "sge",
            _ => "eq",
        }
    }

    /// Lane count of a `mask` type (0 otherwise).
    pub(crate) fn mask_lanes(&self, ty: TyId) -> i64 {
        match self.cx.kind(self.cx.resolve(ty)) {
            TyKind::Mask(n) => *n,
            _ => 0,
        }
    }

    /// The LLVM vector mnemonic for a component-wise binary operation.
    pub(crate) fn vec_binop_name(&self, op: ast::BinOp, elem: TyId) -> &'static str {
        let float = matches!(self.cx.kind(self.cx.resolve(elem)), TyKind::Float(_));
        let unsigned = matches!(
            self.cx.kind(self.cx.resolve(elem)),
            TyKind::Uint(_) | TyKind::Char
        );
        match op {
            ast::BinOp::Add => {
                if float {
                    "fadd"
                } else {
                    "add"
                }
            }
            ast::BinOp::Sub => {
                if float {
                    "fsub"
                } else {
                    "sub"
                }
            }
            ast::BinOp::Mul => {
                if float {
                    "fmul"
                } else {
                    "mul"
                }
            }
            ast::BinOp::Div => {
                if float {
                    "fdiv"
                } else if unsigned {
                    "udiv"
                } else {
                    "sdiv"
                }
            }
            ast::BinOp::Rem => {
                if float {
                    "frem"
                } else if unsigned {
                    "urem"
                } else {
                    "srem"
                }
            }
            ast::BinOp::And | ast::BinOp::BitAnd => "and",
            ast::BinOp::Or | ast::BinOp::BitOr => "or",
            ast::BinOp::BitXor => "xor",
            ast::BinOp::Shl => "shl",
            ast::BinOp::Shr => {
                if unsigned {
                    "lshr"
                } else {
                    "ashr"
                }
            }
            _ => "add",
        }
    }

    /// The flattened field index of `field` within class `cdef`.
    pub(crate) fn class_field_index(
        &self,
        cdef: resolve::DefId,
        field: resolve::DefId,
    ) -> Option<u32> {
        self.tables
            .class_layout
            .get(&cdef)
            .and_then(|layout| layout.iter().position(|f| f.def == field))
            .map(|index| index as u32)
    }

    /// Fields of `cdef` in flattened layout order: `(index, type)`.
    pub(crate) fn class_own_fields(&self, cdef: resolve::DefId) -> Vec<(u32, TyId)> {
        self.tables
            .class_layout
            .get(&cdef)
            .map(|layout| {
                layout
                    .iter()
                    .enumerate()
                    .map(|(index, f)| (index as u32, f.ty))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Classes whose object header vtable identifies them as an instance of
    /// `target` (a class subtype or an interface implementer), sorted by id.
    pub(crate) fn is_candidates(&self, target: TyId) -> Vec<resolve::DefId> {
        let resolved = self.cx.resolve(target);
        let mut ids: Vec<resolve::DefId> = match self.cx.kind(resolved).clone() {
            TyKind::Class(tdef, _) => self
                .plain_class_defs()
                .into_iter()
                .filter(|d| ty::is_subclass(self.tables, *d, tdef))
                .collect(),
            TyKind::Interface(idef, _) => self
                .plain_class_defs()
                .into_iter()
                .filter(|d| ty::implements_interface(self.tables, *d, idef))
                .collect(),
            // A struct target is its own identity: nothing else can be that
            // struct, so the candidate set is the declaration itself (Phase 52
            // 52C §46, from an interface-side `is`/downcast).
            TyKind::Struct(sdef, _) => vec![sdef],
            _ => Vec::new(),
        };
        ids.sort_by_key(|d| d.0);
        ids
    }

    /// The class objects an `is` test on an interface value of `iface` matches
    /// (C5c): a class target's candidate objects that implement `iface`, generic
    /// instances included, with their arguments. Other targets keep
    /// `is_candidates`, whose objects are declarations (no arguments).
    pub(crate) fn iface_is_objects(
        &self,
        target: TyId,
        iface: resolve::DefId,
    ) -> Vec<(resolve::DefId, GenericArgs)> {
        let resolved = self.cx.resolve(target);
        match self.cx.kind(resolved).clone() {
            TyKind::Class(tdef, tsubs) => {
                let tsubs = GenericArgs {
                    types: tsubs.types.iter().map(|t| self.cx.resolve(*t)).collect(),
                    consts: tsubs.consts.clone(),
                };
                let objects = match self.tables.class_is_candidates.get(&(tdef, tsubs.clone())) {
                    Some(candidates) => candidates.clone(),
                    None => vec![(tdef, tsubs)],
                };
                objects
                    .into_iter()
                    .filter(|(d, _)| ty::implements_interface(self.tables, *d, iface))
                    .collect()
            }
            _ => self
                .is_candidates(target)
                .into_iter()
                .filter(|d| ty::implements_interface(self.tables, *d, iface))
                .map(|d| (d, GenericArgs::types_only(Vec::new())))
                .collect(),
        }
    }
}

/// The LLVM key of a generic class instance: `<def>_<index>` (class monomorphization
/// C4). The index is the instance's position in `struct_instances`, as in the C
/// backend.
pub(crate) fn class_instance_key(def: resolve::DefId, index: usize) -> String {
    format!("{}_{}", def.0, index)
}
