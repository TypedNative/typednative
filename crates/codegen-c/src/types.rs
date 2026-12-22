//! C backend type emission: struct/class/vtable/itable/env types (moved from `lib.rs`).

use super::*;

impl Generator<'_> {
    /// A single non-generic struct typedef, including `@repr(packed)` and
    /// `@align(N)` annotations.
    pub(crate) fn emit_struct_agg(&mut self, def: DefId) {
        let fields = match self.tables.struct_fields.get(&def) {
            Some(fields) => fields.clone(),
            None => return,
        };
        let packed = self.tables.struct_packed.contains(&def);
        let attr = if packed {
            "__attribute__((packed)) "
        } else {
            ""
        };
        let _ = writeln!(self.out, "typedef struct {attr}tn_s{} {{", def.0);
        let align = self.tables.struct_align.get(&def).copied();
        for (index, (_, _, ty)) in fields.iter().enumerate() {
            let decl = self.field_declarator(def, *ty, &format!("f{index}"));
            let a = match align {
                Some(n) if index == 0 => format!("_Alignas({n}) "),
                _ => String::new(),
            };
            let _ = writeln!(self.out, "    {a}{decl};");
        }
        if fields.is_empty() {
            // C has no empty struct, and an aggregate with no members cannot be
            // initialized (`{0}` is an error). A field-less struct keeps a
            // placeholder member, exactly as a capture-less closure environment
            // does.
            let _ = writeln!(self.out, "    uint8_t __empty;");
        }
        self.out.push_str("} tn_s");
        let _ = writeln!(self.out, "{};", def.0);
    }

    /// Class object structs. A class value is a GC-allocated object accessed
    /// through a pointer handle; it carries a leading `__vtable` pointer and its
    /// fields, laid out base-first (`class_layout`).
    pub(crate) fn emit_class_agg(&mut self, def: DefId) {
        let layout = self
            .tables
            .class_layout
            .get(&def)
            .cloned()
            .unwrap_or_default();
        let fields: Vec<TyId> = layout.iter().map(|f| f.ty).collect();
        let align = ty::class_object_size_align(self.tables, self.cx, def).1;
        self.emit_class_object(&def.0.to_string(), &fields, align);
    }

    /// The struct, trace function and descriptor of one generic class instance
    /// (C3, class monomorphization P22.2.c2): the substituted field layout from
    /// `class_instance_layout`, emitted under the instance key `<def>_<index>`.
    pub(crate) fn emit_class_instance_agg(&mut self, index: usize) {
        let Some(inst) = self.struct_instances.get(index) else {
            return;
        };
        let (def, substs, consts) = (inst.def, inst.substs.clone(), inst.consts.clone());
        let key = class_instance_key(def, index);
        if ty::layout::class_instance_needs_c5(self.tables, def) {
            self.errors.push(diag::Diagnostic::error(
                "E0701",
                format!(
                    "cannot generate C for class `{}`: an `implements` block at concrete type arguments of a generic class is not supported yet (class monomorphization C5c)",
                    self.defs.get(def).name.as_ref()
                ),
            ));
            return;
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
            return;
        };
        let align = ty::layout::class_instance_object_size_align(
            self.tables,
            self.cx,
            self.struct_instances,
            def,
            &substs,
            &consts,
        )
        .map(|(_, a)| a)
        .unwrap_or(8);
        let fields: Vec<TyId> = layout.iter().map(|f| f.ty).collect();
        self.emit_class_object(&key, &fields, align);
    }

    /// Emits a class object struct, its trace function and its descriptor under
    /// `key` (`<def>` or `<def>_<index>`). Shared by the non-generic class and a
    /// generic instance; the text for a non-generic class is unchanged.
    fn emit_class_object(&mut self, key: &str, fields: &[TyId], align: u32) {
        let _ = writeln!(self.out, "typedef struct tn_c{key} {{");
        self.out.push_str("    void* __vtable;\n");
        for (index, ty) in fields.iter().enumerate() {
            let decl = self.c_declarator(*ty, &format!("f{}", index + 1));
            let _ = writeln!(self.out, "    {decl};");
        }
        let _ = writeln!(self.out, "}} tn_c{key};");
        let _ = writeln!(
            self.out,
            "static void tn_trace_class{key}(void* p, size_t __size, void (*marker)(void*)) {{",
        );
        let _ = writeln!(self.out, "    (void)p; (void)__size; (void)marker;");
        for (index, ty) in fields.iter().enumerate() {
            self.emit_trace_value(*ty, &format!("((tn_c{key}*)p)->f{}", index + 1), 0);
        }
        let _ = writeln!(self.out, "}}");
        // `sizeof(tn_c{key})` is the emitted object's own size. The LLVM backend
        // derives the same value from its `%tn_c{key}` aggregate
        // (`ptrtoint (ptr getelementptr (…, ptr null, i32 1) to i64)`), so the
        // two descriptors agree whenever the two emitted types do (CR-codegen-llvm-06).
        let _ = writeln!(
            self.out,
            "static tn_typedesc tn_desc_class{key} = {{ sizeof(tn_c{key}), {align}, tn_trace_class{key}, 0 }};",
        );
    }

    /// The C spelling key of a class type: `<def>` for a non-generic class (the
    /// historical names), `<def>_<index>` for a generic instance by its
    /// `struct_instances` index (class monomorphization C3, A08-07).
    pub(crate) fn class_key(&self, def: DefId, substs: &GenericArgs) -> String {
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
    pub(crate) fn class_instance_index(&self, def: DefId, substs: &GenericArgs) -> Option<usize> {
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

    /// Non-generic class definitions in definition order (the emitted keys
    /// `<def>`). A generic class declaration has no object of its own; its
    /// instances are listed by `generic_class_instances`.
    pub(crate) fn plain_class_defs(&self) -> Vec<DefId> {
        let mut defs: Vec<DefId> = self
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
    pub(crate) fn is_generic_class_def(&self, def: DefId) -> bool {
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
        self.out.push('\n');
    }

    /// One class object's vtable global `tn_vt<key>`.
    fn emit_vtable(&mut self, mir: &mir::Mir, def: DefId, args: &GenericArgs, key: &str) {
        let size = self.tables.vtable_size.get(&def).copied().unwrap_or(0);
        let plan = self
            .tables
            .class_vtables
            .get(&(def, args.clone()))
            .cloned()
            .unwrap_or_default();
        let entries: Vec<String> = (0..size)
            .map(|slot| match plan.get(slot as usize).cloned().flatten() {
                Some((method, margs)) => {
                    format!("(void*){}", self.method_instance_name(mir, method, &margs))
                }
                None => "0".to_string(),
            })
            .collect();
        let body = if entries.is_empty() {
            "0".to_string()
        } else {
            entries.join(", ")
        };
        let _ = writeln!(
            self.out,
            "static void* tn_vt{}[{}] = {{ {} }};",
            key,
            size.max(1),
            body
        );
    }

    /// The symbol of a method instance a vtable names: `tn_f<def>` for a method of
    /// a non-generic class, else the instance's body symbol from the MIR.
    fn method_instance_name(&self, mir: &mir::Mir, method: DefId, args: &GenericArgs) -> String {
        if args.types.is_empty() && args.consts.is_empty() {
            return format!("tn_f{}", method.0);
        }
        match mir.instance_names.get(&(method, args.clone())) {
            Some(name) => name.clone(),
            None => {
                self.unsupported.borrow_mut().insert(format!(
                    "virtual method `{}` of a generic class (uninstantiated)",
                    self.defs.get(method).name.as_ref()
                ));
                "0".to_string()
            }
        }
    }

    /// The vtable keys of the class objects an `is` test on the class `tdef` at
    /// `tsubs` matches (C5b): the candidate plan of the target, each object's key.
    pub(crate) fn class_is_keys(&self, tdef: DefId, tsubs: &GenericArgs) -> Vec<String> {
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
    /// trampoline per interface slot. Trampolines take a `void* data` and
    /// forward to the concrete method (by value for `read` structs, by
    /// reference for `write` structs, reinterpreting class handles).
    pub(crate) fn emit_itables(&mut self, mir: &mir::Mir) {
        let tables = self.tables;
        let mut pairs: Vec<(DefId, DefId)> = tables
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

        let mut emitted: BTreeSet<(DefId, DefId)> = BTreeSet::new();
        let mut tables: Vec<(DefId, DefId, Vec<String>)> = Vec::new();
        // Per-instantiation tables and the trampolines they need (Phase 50 I4).
        let mut emitted_inst: BTreeSet<(DefId, DefId, String)> = BTreeSet::new();
        let mut instance_tables: Vec<(DefId, DefId, String, Vec<String>)> = Vec::new();
        for (def, iface) in pairs {
            if ty::layout::class_instance_needs_c5(self.tables, def) {
                continue; // reported by `emit_class_instance_agg`
            }
            // Phase 50 I4: an implementer whose `implements` block is at its
            // own declaration parameters has no declaration-time itable — its
            // method pointers depend on the receiver instantiation. Dynamic use
            // is a registered residual and fails loudly at the construction
            // site (the table is then undeclared) rather than emitting a
            // wrong-typed or uninstantiated table. Mirrors the LLVM backend.
            if self.tables.impl_receiver_params.contains_key(&def) {
                // Phase 50 I4 / P50-I4-R2: an implementer whose block is at its
                // own declaration parameters has no declaration-time itable, since
                // its method pointers depend on the receiver instantiation, so it
                // gets one per *concrete* instantiation, with the instantiation in
                // the table's name (which the construction site derives from the
                // receiver's substitution). Mirrors the LLVM backend.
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
                            // Phase 52 rev 2: a receiver-less method is never dispatched through an itable.
                            Some(mdef) if self.tables.static_methods.contains(&mdef) => {
                                entries.push("0".to_string());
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
                                    complete = false;
                                    break;
                                };
                                let key = (def, mdef, identity.clone());
                                if emitted_inst.insert(key) {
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
                                    self.emit_itable_trampoline_for(
                                        def, mdef, &target, &suffix, recv, body.ret, &args,
                                    );
                                }
                                entries
                                    .push(format!("(void*)tn_itf_{}_{}{}", def.0, mdef.0, suffix));
                            }
                            None => entries.push("0".to_string()),
                        }
                    }
                    if !complete {
                        continue;
                    }
                    instance_tables.push((def, iface, suffix, entries));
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
                        Some(mdef) if self.tables.static_methods.contains(&mdef) => "0".to_string(),
                        Some(mdef) => {
                            let target = if concrete.is_some() {
                                format!("tn_f{}", mdef.0)
                            } else if let Some(body) = mir.default_method_body(self.cx, def, mdef) {
                                body.name.clone()
                            } else {
                                self.errors.push(diag::Diagnostic::error(
                                    "E9003",
                                    "missing concrete default-method instance for itable",
                                ));
                                return "0".to_string();
                            };
                            if emitted.insert((def, mdef)) {
                                // A generic class's implementer at concrete arguments
                                // (C5c): the body's receiver is the instance itself.
                                match mir.bodies.iter().find(|b| b.name == target) {
                                    Some(body) if self.tables.class_layout.contains_key(&def) => {
                                        let recv =
                                            body.locals.first().map(|l| l.ty).unwrap_or(TyId(0));
                                        let args: Vec<TyId> = body
                                            .locals
                                            .iter()
                                            .take(body.arg_count)
                                            .skip(1)
                                            .map(|l| l.ty)
                                            .collect();
                                        self.emit_itable_trampoline_for(
                                            def, mdef, &target, "", recv, body.ret, &args,
                                        );
                                    }
                                    _ => self.emit_itable_trampoline(def, mdef, &target),
                                }
                            }
                            format!("(void*)tn_itf_{}_{}", def.0, mdef.0)
                        }
                        None => "0".to_string(),
                    }
                })
                .collect();
            tables.push((def, iface, entries));
        }
        for (def, iface, entries) in &tables {
            let _ = writeln!(
                self.out,
                "static void* tn_it_{}_{}[{}] = {{ {} }};",
                def.0,
                iface.0,
                entries.len(),
                entries.join(", ")
            );
        }
        for (def, iface, suffix, entries) in &instance_tables {
            let _ = writeln!(
                self.out,
                "static void* tn_it_{}_{}{}[{}] = {{ {} }};",
                def.0,
                iface.0,
                suffix,
                entries.len(),
                entries.join(", ")
            );
        }
        self.out.push('\n');
    }

    /// Emits a trampoline that forwards to `mdef`, for an implementer whose
    /// block is at its own declaration parameters (no instantiation suffix).
    pub(crate) fn emit_itable_trampoline(&mut self, def: DefId, mdef: DefId, target: &str) {
        let sig = match self.tables.fn_sigs.get(&mdef).cloned() {
            Some(sig) => sig,
            None => return,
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

    /// As `emit_itable_trampoline`, but for one concrete instantiation: the
    /// receiver, result, and argument types are the instantiated ones (a
    /// declaration signature may still mention the implementer's parameters) and
    /// the trampoline name carries `suffix` (Phase 50 I4 / P50-I4-R2).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn emit_itable_trampoline_for(
        &mut self,
        def: DefId,
        mdef: DefId,
        target: &str,
        suffix: &str,
        recv_param: TyId,
        ret_param: TyId,
        arg_params: &[TyId],
    ) {
        let is_class = self.tables.class_layout.contains_key(&def);
        let ret = self.c_type(ret_param);
        // A `write`-access parameter is passed by reference: the real function
        // definition declares it as a pointer (`*l{id}`), so the trampoline's
        // own parameter must be that same pointer (`*a{i}`) and the forwarding
        // call passes it through unchanged. Non-receiver parameters are the
        // case the receiver-only handling below does not cover.
        let args: Vec<String> = arg_params
            .iter()
            .enumerate()
            .map(|(i, ty)| {
                let name = if self.param_is_by_ref(mdef, i + 1) {
                    format!("*a{i}")
                } else {
                    format!("a{i}")
                };
                self.c_declarator(*ty, &name)
            })
            .collect();
        let mut params: Vec<String> = vec!["void* data".to_string()];
        params.extend(args.iter().cloned());
        // A method returning a function pointer needs a nested declarator.
        let decl = self.c_declarator(
            ret_param,
            &format!(
                "tn_itf_{}_{}{}({})",
                def.0,
                mdef.0,
                suffix,
                params.join(", ")
            ),
        );
        let _ = writeln!(self.out, "static {decl} {{");
        let recv = if is_class {
            // A generic class instance spells its instance struct (C5c), whether the
            // table is per instantiation or the `implements` block is at concrete
            // arguments; a non-generic class keeps `tn_c<def>`.
            let has_args = matches!(
                self.cx.kind(self.cx.resolve(recv_param)),
                TyKind::Class(_, args) if !args.types().is_empty()
            );
            let class_ty = if suffix.is_empty() && !has_args {
                format!("tn_c{}*", def.0)
            } else {
                self.c_type(recv_param)
            };
            format!("(({class_ty})data)")
        } else {
            // A primitive implementer (`i32 implements cmp.Equatable`) passes
            // its receiver by value as a scalar, not as a nominal `tn_s{def}`
            // (Phase 50 §3.5). A `Self`-typed default-method signature keeps
            // the nominal spelling.
            let recv_ty = match self.cx.kind(self.cx.resolve(recv_param)).clone() {
                TyKind::Bool
                | TyKind::Char
                | TyKind::Int(_)
                | TyKind::Uint(_)
                | TyKind::Float(_) => self.c_type(recv_param),
                TyKind::Enum(..) => self.c_type(recv_param),
                // A declaration-parameter receiver spells the generic aggregate;
                // an instantiated one spells the instance aggregate.
                _ if suffix.is_empty() => format!("tn_s{}", def.0),
                _ => self.c_type(recv_param),
            };
            if self.param_is_by_ref(mdef, 0) {
                format!("(({recv_ty}*)data)")
            } else {
                format!("(*({recv_ty}*)data)")
            }
        };
        let mut call_args: Vec<String> = vec![recv];
        call_args.extend((0..args.len()).map(|i| format!("a{i}")));
        if ret == "void" {
            let _ = writeln!(self.out, "    {target}({});", call_args.join(", "));
        } else {
            let _ = writeln!(self.out, "    return {target}({});", call_args.join(", "));
        }
        self.out.push_str("}\n");
    }

    /// Per-class constructors. Only own fields are parameters; inherited fields
    /// stay zero-initialized (the GC allocator zeroes the object).
    pub(crate) fn emit_class_constructors(&mut self) {
        for def in self.plain_class_defs() {
            let fields: Vec<TyId> = self
                .tables
                .class_layout
                .get(&def)
                .map(|layout| layout.iter().map(|f| f.ty).collect())
                .unwrap_or_default();
            let align = ty::class_object_size_align(self.tables, self.cx, def).1;
            self.emit_class_constructor(&def.0.to_string(), &fields, align);
        }
        for index in self.generic_class_instances() {
            let inst = &self.struct_instances[index];
            let (def, substs, consts) = (inst.def, inst.substs.clone(), inst.consts.clone());
            if ty::layout::class_instance_needs_c5(self.tables, def) {
                continue; // reported by `emit_class_instance_agg`
            }
            let Some(layout) = ty::layout::class_instance_layout(
                self.tables,
                self.cx,
                self.struct_instances,
                def,
                &substs,
                &consts,
            ) else {
                continue; // reported by `emit_class_instance_agg`
            };
            let align = ty::layout::class_instance_object_size_align(
                self.tables,
                self.cx,
                self.struct_instances,
                def,
                &substs,
                &consts,
            )
            .map(|(_, a)| a)
            .unwrap_or(8);
            let fields: Vec<TyId> = layout.iter().map(|f| f.ty).collect();
            self.emit_class_constructor(&class_instance_key(def, index), &fields, align);
        }
        self.out.push('\n');
    }

    /// The constructor `tn_cnew_<key>` of a class object: every flattened field
    /// (base first) is a parameter `a<j>` stored into `f<j+1>`.
    fn emit_class_constructor(&mut self, key: &str, fields: &[TyId], align: u32) {
        let params: Vec<String> = fields
            .iter()
            .enumerate()
            .map(|(j, ty)| self.c_declarator(*ty, &format!("a{j}")))
            .collect();
        let params = if params.is_empty() {
            "void".to_string()
        } else {
            params.join(", ")
        };
        let _ = writeln!(self.out, "static tn_c{key}* tn_cnew_{key}({params}) {{");
        let _ = writeln!(
            self.out,
            "    tn_c{key}* p = (tn_c{key}*)tn_gc_alloc_desc(sizeof(tn_c{key}), {align}, &tn_desc_class{key});",
        );
        let _ = writeln!(self.out, "    p->__vtable = (void*)tn_vt{key};");
        for j in 0..fields.len() {
            let _ = writeln!(self.out, "    p->f{} = a{j};", j + 1);
        }
        self.out.push_str("    return p;\n");
        self.out.push_str("}\n");
    }

    /// Environment structs for lifted closures.
    pub(crate) fn emit_envs(&mut self, mir: &Mir) {
        for body in &mir.bodies {
            if let Some(id) = body.closure {
                let _ = writeln!(self.out, "typedef struct {{");
                for (index, ty) in body.capture_tys.iter().enumerate() {
                    let decl = self.c_declarator(*ty, &format!("f{index}"));
                    let _ = writeln!(self.out, "    {decl};");
                }
                if body.capture_tys.is_empty() {
                    let _ = writeln!(self.out, "    char _empty;");
                }
                let _ = writeln!(self.out, "}} tn_env{id};");
                let _ = writeln!(
                    self.out,
                    "static void tn_trace_env{id}(void* p, size_t __size, void (*marker)(void*)) {{"
                );
                let _ = writeln!(self.out, "    (void)p; (void)__size; (void)marker;");
                for (index, ty) in body.capture_tys.iter().enumerate() {
                    self.emit_trace_value(*ty, &format!("((tn_env{id}*)p)->f{index}"), 0);
                }
                let _ = writeln!(self.out, "}}");
                // Phase 17 §6.6 (A17-01): the environment's deterministic
                // destructor — the by-value captures that need drop, in reverse
                // environment order. A by-reference capture is an `i64` address,
                // so it never needs drop. Declared here (the descriptor below
                // takes its address) and defined by `emit_env_drops` after the
                // prototypes, since it calls the captures' destructor glues.
                let _ = writeln!(self.out, "static void tn_drop_env{id}(void* p, size_t __size);");
                // `sizeof(tn_env{id})` keeps the aggregate's padding; the LLVM
                // backend derives the same value from its `%tn_env{id}` type
                // instead of summing the capture sizes (CR-codegen-llvm-06).
                let _ = writeln!(
                    self.out,
                    "static tn_typedesc tn_desc_env{id} = {{ sizeof(tn_env{id}), 8, tn_trace_env{id}, tn_drop_env{id} }};"
                );
            }
        }
        self.out.push('\n');
    }

    /// Defines the environment destructors declared by [`Self::emit_envs`]
    /// (Phase 17 §6.6, A17-01). Emitted after the prototypes so the captures'
    /// destructor glues are already declared.
    pub(crate) fn emit_env_drops(&mut self, mir: &Mir) {
        for body in &mir.bodies {
            let Some(id) = body.closure else { continue };
            let _ = writeln!(
                self.out,
                "static void tn_drop_env{id}(void* p, size_t __size) {{"
            );
            let _ = writeln!(self.out, "    (void)__size;");
            for (index, ty) in body.capture_tys.iter().enumerate().rev() {
                if !ty::needs_drop_of(self.cx, self.tables, self.struct_instances, *ty) {
                    continue;
                }
                self.emit_drop_value(*ty, &format!("((tn_env{id}*)p)->f{index}"), 0);
            }
            let _ = writeln!(self.out, "}}");
        }
        self.out.push('\n');
    }

    /// Emits precise GC tracing for the managed-pointer slots of an owned value
    /// of `ty` (Phase 18): calls `marker(&slot)` for each reachable managed
    /// pointer, recursing through aggregates and honouring tags.
    pub(crate) fn emit_trace_value(&mut self, ty: TyId, expr: &str, depth: u32) {
        if depth > 32 {
            // Past the glue depth cap a managed slot below would go untraced;
            // report it (E2204) instead. A subtree with no slot needs no glue.
            if self.has_traced_slots(ty) {
                self.errors.push(diag::Diagnostic::error(
                    "E2204",
                    "type nesting exceeds the drop/trace glue limit (32)",
                ));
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
            TyKind::Str => {
                let _ = writeln!(self.out, "    marker((void*)&({expr}).ptr);");
            }
            TyKind::Func(f) => {
                // Only a closure owns an environment worth tracing (Phase 49
                // §2.6): an `extern(ABI)` function pointer is a plain pointer.
                if f.abi == ty::FunctionAbi::Internal {
                    let _ = writeln!(self.out, "    marker((void*)&({expr}).env);");
                }
            }
            // A class value is a handle: the value itself is a managed pointer.
            TyKind::Class(_, _) => {
                let _ = writeln!(self.out, "    marker((void*)&({expr}));");
            }
            TyKind::Interface(_, _) => {
                let _ = writeln!(self.out, "    marker((void*)&({expr}).data);");
            }
            TyKind::Slice(_) | TyKind::OwnedSlice(_) | TyKind::RawColumn(_) => {
                let _ = writeln!(self.out, "    marker((void*)&({expr}).ptr);");
            }
            // A raw pointer is a conservative slot (Phase 18 §5.4/§6.4, A18-02):
            // the pointer itself is the value, and `tn_gc_mark_slot` marks only
            // when it lands in a managed object, so a raw pointer into the
            // managed heap keeps its object alive and otherwise only
            // over-retains. Before this, `Ptr<T>`/`NonNull<T>`/`Pinned<T>`/
            // `AlignedPtr<T, N>` fields were not traced at all, so the GC block
            // behind a raw pointer inside a descriptor'd object was swept.
            TyKind::Ptr(_) | TyKind::NonNull(_) | TyKind::Pinned(_) | TyKind::AlignedPtr(_, _) => {
                let _ = writeln!(self.out, "    marker((void*)&({expr}));");
            }
            TyKind::Distinct(def) => {
                if let Some(base) = self.tables.distinct_base.get(&def).copied() {
                    self.emit_trace_value(base, expr, depth + 1);
                }
            }
            TyKind::Optional(inner) => {
                let _ = writeln!(self.out, "    if (({expr}).present) {{");
                self.emit_trace_value(inner, &format!("({expr}).value"), depth + 1);
                self.out.push_str("    }\n");
            }
            TyKind::Result(ok, err) => {
                let _ = writeln!(self.out, "    if (({expr}).is_ok) {{");
                self.emit_trace_value(ok, &format!("({expr}).ok"), depth + 1);
                self.out.push_str("    } else {\n");
                self.emit_trace_value(err, &format!("({expr}).err"), depth + 1);
                self.out.push_str("    }\n");
            }
            // User-defined enum payloads (G07 core): switch on the tag and
            // trace the active variant's fields (the depth cap above bounds
            // by-value cycles).
            TyKind::Enum(def, substs) => {
                // A `@repr` enum is a fieldless scalar with no traced payload.
                if ty::enum_repr(self.tables, def).is_some() {
                    return;
                }
                let substs = substs.clone();
                let payloads = ty::enum_payload_tys(self.tables, self.cx, def, &substs);
                let _ = writeln!(self.out, "    switch (({expr}).tag) {{");
                for (index, payload) in payloads.iter().enumerate() {
                    let _ = writeln!(self.out, "    case {index}: {{");
                    for (field, ty) in payload.iter().enumerate() {
                        self.emit_trace_value(
                            *ty,
                            &format!("({expr}).payload.v{index}.f{field}"),
                            depth + 1,
                        );
                    }
                    self.out.push_str("        break;\n    }\n");
                }
                self.out.push_str("    default: break;\n    }\n");
            }
            TyKind::Struct(_, _) => {
                let fields =
                    ty::type_fields_of(self.cx, self.tables, self.struct_instances, resolved);
                for (index, (_, field)) in fields.into_iter().enumerate() {
                    self.emit_trace_value(field, &format!("({expr}).f{index}"), depth + 1);
                }
            }
            TyKind::Tuple(elems) => {
                for (index, elem) in elems.iter().enumerate() {
                    self.emit_trace_value(*elem, &format!("({expr}).f{index}"), depth + 1);
                }
            }
            TyKind::Array(elem, n) if ty::const_generic::as_usize(&n).unwrap_or(0) > 0 => {
                let index = format!("__trace_i{depth}");
                let _ = writeln!(
                    self.out,
                    "    for (int64_t {index} = 0; {index} < {n}; {index}++) {{"
                );
                self.emit_trace_value(elem, &format!("({expr}).f[{index}]"), depth + 1);
                self.out.push_str("    }\n");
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
            TyKind::Array(elem, n) if ty::const_generic::as_usize(&n).unwrap_or(0) > 0 => {
                self.traced_slots_in(elem, seen)
            }
            _ => false,
        }
    }

    /// Emits a precise trace function and descriptor for one piece of program
    /// storage (a top-level global or a local `static let`), so the registered
    /// GC root can be traced precisely instead of conservatively (A18-03). The
    /// descriptor reuses the same `tn_typedesc`/`emit_trace_value` machinery the
    /// heap objects use; the storage address is the payload.
    pub(crate) fn emit_storage_trace(&mut self, ty: TyId, symbol: &str, kind: &str) {
        let cty = self.c_type(ty);
        let align = self.layout_of(ty).1;
        let _ = writeln!(
            self.out,
            "static void tn_trace_{kind}_{symbol}(void* p, size_t __size, void (*marker)(void*)) {{"
        );
        let _ = writeln!(self.out, "    (void)__size;");
        self.emit_trace_value(ty, &format!("(*(({cty}*)p))"), 0);
        let _ = writeln!(self.out, "}}");
        let _ = writeln!(
            self.out,
            "static tn_typedesc tn_desc_{kind}_{symbol} = {{ sizeof({cty}), {align}, tn_trace_{kind}_{symbol}, 0 }};"
        );
    }

    /// Use the target width and preserve the sign of pointer-sized integers.
    fn pointer_type(&self, signed: bool) -> &'static str {
        match (self.cx.pointer_bits(), signed) {
            (32, true) => "int32_t",
            (32, false) => "uint32_t",
            (_, true) => "int64_t",
            (_, false) => "uint64_t",
        }
    }

    pub(crate) fn c_type(&self, ty: TyId) -> String {
        let resolved = self.cx.resolve(ty);
        match self.cx.kind(resolved) {
            TyKind::Bool => "uint8_t".to_string(),
            TyKind::Int(i) => match i {
                ty::IntTy::I8 => "int8_t",
                ty::IntTy::I16 => "int16_t",
                ty::IntTy::I32 => "int32_t",
                ty::IntTy::I64 => "int64_t",
                // A54-10: the target's pointer width.
                ty::IntTy::Isize => self.pointer_type(true),
            }
            .to_string(),
            TyKind::Uint(u) => match u {
                ty::UintTy::U8 => "uint8_t",
                ty::UintTy::U16 => "uint16_t",
                ty::UintTy::U32 => "uint32_t",
                ty::UintTy::U64 => "uint64_t",
                ty::UintTy::Usize => self.pointer_type(false),
            }
            .to_string(),
            TyKind::Float(f) => match f {
                ty::FloatTy::F32 => "float",
                ty::FloatTy::F64 => "double",
            }
            .to_string(),
            TyKind::Char => "uint32_t".to_string(),
            TyKind::Str => "tn_string".to_string(),
            TyKind::Unit | TyKind::Never => "void".to_string(),
            TyKind::Struct(def, substs) => self.struct_type_name(*def, substs),
            TyKind::Class(def, substs) => format!("tn_c{}*", self.class_key(*def, substs)),
            TyKind::Interface(_, _) => "tn_iface".to_string(),
            TyKind::Optional(inner) => format!("tn_opt_{}", self.cx.resolve(*inner).0),
            TyKind::Result(ok, err) => format!(
                "tn_res_{}_{}",
                self.cx.resolve(*ok).0,
                self.cx.resolve(*err).0
            ),
            TyKind::Array(elem, n) => {
                // Phase 54 §2.3 item 1 / 1b backend guard: an array length that is
                // still a symbolic term is non-emittable (`E0701`).
                if ty::const_generic::as_usize(n).is_none() {
                    self.note_unsupported(ty);
                    return "int32_t".to_string();
                }
                format!("tn_arr_{}_{}", self.cx.resolve(*elem).0, n)
            }
            TyKind::Vector(elem, n) => {
                format!("tn_vec_{}_{}", self.cx.resolve(*elem).0, n)
            }
            TyKind::Matrix(elem, r, c) => {
                format!("tn_mat_{}_{}_{}", self.cx.resolve(*elem).0, r, c)
            }
            TyKind::Simd(elem, n) => format!("tn_simd_{}_{}", self.cx.resolve(*elem).0, n),
            TyKind::Mask(n) => format!("tn_mask_{n}"),
            TyKind::Slice(elem) => format!("tn_slice_{}", self.cx.resolve(*elem).0),
            TyKind::OwnedSlice(elem) => format!("tn_oslice_{}", self.cx.resolve(*elem).0),
            TyKind::TypeSet(_) => format!("tn_slice_{}", self.cx.resolve(self.cx.i64_id()).0),
            TyKind::RawColumn(elem) => {
                format!("tn_slice_{}", self.cx.resolve(*elem).0)
            }
            TyKind::Range(inner, _) | TyKind::RangeTo(inner, _) | TyKind::RangeFrom(inner) => {
                format!("tn_range_{}", self.cx.resolve(*inner).0)
            }
            // The full range is fieldless (§3.3), so it is a zero-sized value
            // materialised as an unused byte, exactly like the unit.
            TyKind::RangeFull => "uint8_t".to_string(),
            TyKind::Tuple(elems) => {
                let resolved: Vec<TyId> = elems.iter().map(|e| self.cx.resolve(*e)).collect();
                self.tuple_name(&resolved)
            }
            TyKind::PackElement(inner, _) => self.c_type(*inner),
            TyKind::Ptr(_) | TyKind::NonNull(_) | TyKind::Pinned(_) | TyKind::AlignedPtr(_, _) => {
                "void*".to_string()
            }
            TyKind::Distinct(def) => match self.tables.distinct_base.get(def) {
                Some(base) => self.c_type(*base),
                None => {
                    self.note_unsupported(ty);
                    "int32_t".to_string()
                }
            },
            TyKind::PackTuple { fixed, pack } => {
                let mut elems: Vec<TyId> = fixed.iter().map(|t| self.cx.resolve(*t)).collect();
                if let Some(pack) = pack {
                    let resolved = self.cx.resolve(*pack);
                    match self.cx.kind(resolved).clone() {
                        TyKind::Tuple(inner) => elems.extend(inner),
                        _ => elems.push(resolved),
                    }
                }
                self.tuple_name(&elems)
            }
            TyKind::Func(f) => match f.abi {
                // Phase 49 §2.6: an `extern(ABI)` function pointer is a plain
                // C function pointer; the internal closure is a fat pointer.
                ty::FunctionAbi::Internal => "tn_closure".to_string(),
                ty::FunctionAbi::C | ty::FunctionAbi::Native | ty::FunctionAbi::Public => {
                    self.fnptr_c_spelling(&f.params, f.ret)
                }
            },
            // User-defined enums: `{ int32_t tag; union { … } }` (G07 core,
            // Phase 46 rev 2). Previously `note_unsupported` + `int32_t`
            // (P0-2/P1-3). A by-value cycle is unrepresentable and loud
            // (E0701) rather than a recursive typedef.
            TyKind::Enum(def, substs) => {
                if ty::enum_repr(self.tables, *def).is_none()
                    && ty::enum_layout_truncated(self.tables, self.cx, *def, &substs)
                {
                    self.note_unsupported(ty);
                    return "int32_t".to_string();
                }
                self.enum_type_name(*def, &substs)
            }
            _ => {
                self.note_unsupported(ty);
                "int32_t".to_string()
            }
        }
    }

    /// C spelling of an `extern(ABI)` function-pointer type (Phase 49 §2.6),
    /// e.g. `void (*)(int32_t)`. This is an **abstract declarator**, valid only
    /// in type-only positions (a parameter type list, a cast, `sizeof`); use
    /// [`c_declarator`](Self::c_declarator) for named declarations.
    pub(crate) fn fnptr_c_spelling(&self, params: &[TyId], ret: TyId) -> String {
        let ret = self.c_type(ret);
        let params: Vec<String> = params.iter().map(|t| self.c_type(*t)).collect();
        let params = if params.is_empty() {
            "void".to_string()
        } else {
            params.join(", ")
        };
        format!("{ret} (*)({params})")
    }

    /// C declaration of `name` with type `ty`, correct in named-declarator
    /// positions (parameters, locals, fields, globals, and function returns).
    ///
    /// For an `extern(ABI)` function pointer this builds `RET (*name)(PARAMS)`
    /// and nests correctly when the pointed-to function itself returns a
    /// function pointer (`RET (*(*name)(PARAMS))(RETPARAMS)`), which an abstract
    /// declarator cannot express in a named position (Phase 49 §2.6). `name`
    /// may carry a leading `*` (indirect/`write` parameter).
    /// The declaration of a `Result` payload member. A unit payload has no C
    /// object type, so it is materialised as an unused byte (§6.3 `Flush`).
    pub(crate) fn payload_declarator(&self, ty: TyId, name: &str) -> String {
        match self.cx.kind(self.cx.resolve(ty)) {
            TyKind::Unit | TyKind::Never => format!("uint8_t {name}"),
            _ => self.c_declarator(ty, name),
        }
    }

    pub(crate) fn c_declarator(&self, ty: TyId, name: &str) -> String {
        self.c_declarator_inner(self.cx.resolve(ty), name)
    }

    fn c_declarator_inner(&self, resolved: TyId, name: &str) -> String {
        if let TyKind::Func(sig) = self.cx.kind(resolved).clone() {
            if sig.abi != ty::FunctionAbi::Internal {
                let params: Vec<String> = sig.params.iter().map(|t| self.c_type(*t)).collect();
                let params = if params.is_empty() {
                    "void".to_string()
                } else {
                    params.join(", ")
                };
                let inner = format!("(*{name})({params})");
                return self.c_declarator_inner(sig.ret, &inner);
            }
        }
        format!("{} {name}", self.c_type(resolved))
    }

    /// C declaration of a struct field named `name`, honouring row-major matrix
    /// storage (which changes the physical element type, so it is not a plain
    /// function-pointer declarator).
    pub(crate) fn field_declarator(&self, struct_def: DefId, field_ty: TyId, name: &str) -> String {
        if ty::physical_matrix_dims(self.cx, self.tables, struct_def, field_ty).is_some() {
            format!("{} {name}", self.field_c_type(struct_def, field_ty))
        } else {
            self.c_declarator(field_ty, name)
        }
    }

    /// C type name of a struct field, applying row-major matrix storage.
    pub(crate) fn field_c_type(&self, struct_def: DefId, field_ty: TyId) -> String {
        if let Some((pr, pc)) = ty::physical_matrix_dims(self.cx, self.tables, struct_def, field_ty)
        {
            if let Some((elem, _, _)) = self.matrix_parts(field_ty) {
                return format!("tn_mat_{}_{}_{}", elem.0, pr, pc);
            }
        }
        self.c_type(field_ty)
    }

    /// The emitted aggregate name for a struct application. A non-generic struct
    /// (and a generic struct used inside its declaration, with no registered
    /// instance) falls back to `tn_s{def}`; a concrete instance is named by its
    /// registered index. The registry key includes the const substitutions so
    /// `Fixed<2>` and `Fixed<3>` do not alias (Phase 54 §2.3 item 5).
    pub(crate) fn struct_type_name(&self, def: DefId, args: &GenericArgs) -> String {
        let resolved: Vec<TyId> = args.types().iter().map(|t| self.cx.resolve(*t)).collect();
        self.struct_names
            .get(&(def, resolved, args.consts.clone()))
            .cloned()
            .unwrap_or_else(|| format!("tn_s{}", def.0))
    }

    /// Canonical C type name for a tuple with the given (resolved) elements.
    pub(crate) fn tuple_name(&self, elems: &[TyId]) -> String {
        let mut name = String::from("tn_tup");
        for elem in elems {
            name.push('_');
            name.push_str(&self.cx.resolve(*elem).0.to_string());
        }
        name
    }

    /// A tuple whose element types require no aggregate definitions.
    pub(crate) fn tuple_is_simple(&self, elems: &[TyId]) -> bool {
        elems.iter().all(|e| self.scalar_like(*e))
    }

    pub(crate) fn scalar_like(&self, ty: TyId) -> bool {
        match self.cx.kind(self.cx.resolve(ty)).clone() {
            TyKind::Bool
            | TyKind::Int(_)
            | TyKind::Uint(_)
            | TyKind::Float(_)
            | TyKind::Char
            | TyKind::Str
            | TyKind::Unit
            | TyKind::Never => true,
            TyKind::Vector(inner, _) | TyKind::Simd(inner, _) | TyKind::Matrix(inner, _, _) => {
                self.scalar_like(inner)
            }
            _ => false,
        }
    }

    /// `(element, rows, cols)` of a matrix type.
    pub(crate) fn matrix_parts(&self, ty: TyId) -> Option<(TyId, i64, i64)> {
        match self.cx.kind(self.cx.resolve(ty)) {
            TyKind::Matrix(e, r, c) => Some((*e, *r, *c)),
            _ => None,
        }
    }

    pub(crate) fn class_field_index(&self, cdef: DefId, field: DefId) -> Option<u32> {
        self.tables
            .class_layout
            .get(&cdef)
            .and_then(|layout| layout.iter().position(|f| f.def == field))
            .map(|index| index as u32)
    }

    /// Flattened field index of `field` within class `cdef`.
    /// Classes whose object header vtable identifies them as an instance of
    /// `target` (a class subtype or an interface implementer), sorted by id.
    pub(crate) fn is_candidates(&self, target: TyId) -> Vec<DefId> {
        let resolved = self.cx.resolve(target);
        let mut ids: Vec<DefId> = match self.cx.kind(resolved).clone() {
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
            // A struct target is its own identity (Phase 52 52C §46).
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
    pub(crate) fn iface_is_objects(&self, target: TyId, iface: DefId) -> Vec<(DefId, GenericArgs)> {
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

    /// The table-name suffix of a class object's interface table (C5c): empty for
    /// a non-generic class, `_<substs>` for a generic implementer's instance (the
    /// same suffix the construction site uses).
    pub(crate) fn itable_suffix(&self, def: DefId, args: &GenericArgs) -> String {
        let inst = args.interface_key(self.cx);
        if inst.is_empty() || !self.tables.impl_receiver_params.contains_key(&def) {
            String::new()
        } else {
            format!("_{inst}")
        }
    }
}

/// The C key of a generic class instance: `<def>_<index>` (class monomorphization
/// C3). The index is the instance's position in `struct_instances`.
pub(crate) fn class_instance_key(def: DefId, index: usize) -> String {
    format!("{}_{}", def.0, index)
}
