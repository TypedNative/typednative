//! C backend entry point: `emit` and the `run` driver (moved from `lib.rs`).

use super::*;

/// Emits C for a whole MIR program.
pub fn emit(mir: &Mir, inputs: &BackendInputs) -> CodegenResult {
    if let Some(body) = mir.bodies.iter().find(|body| {
        body.async_task.is_some()
            || body.blocks.iter().flat_map(|b| &b.stmts).any(|stmt| {
                matches!(
                    stmt,
                    Stmt::AsyncSpawn(_)
                        | Stmt::AsyncScopeExit(_)
                        | Stmt::Assign(
                            _,
                            Rvalue::AsyncScopeEnter
                                | Rvalue::AsyncPoll { .. }
                                | Rvalue::AsyncRun { .. }
                                | Rvalue::AsyncTake { .. }
                        )
                )
            })
    }) {
        let diagnostic = Diagnostic::error(
            "E0701",
            "async task execution requires the LLVM backend; the C backend is frozen",
        );
        let diagnostic = match inputs.defs.try_get(body.owner) {
            Some(def) => diagnostic.with_primary(def.span, "this callable uses async tasks"),
            None => diagnostic.unlocated(),
        };
        return CodegenResult {
            source: String::new(),
            errors: vec![diagnostic],
        };
    }
    let mut gen = Generator {
        cx: inputs.cx,
        tables: inputs.tables,
        struct_instances: inputs.struct_instances,
        defs: inputs.defs,
        global_syms: mir::global_symbol_table(inputs.defs),
        out: String::new(),
        errors: Vec::new(),
        local_ty: HashMap::new(),
        c_temp: 0,
        current_closure: None,
        capture_tys: Vec::new(),
        struct_names: HashMap::new(),
        optionals: BTreeSet::new(),
        results: BTreeSet::new(),
        slices: BTreeSet::new(),
        owned_slices: BTreeSet::new(),
        arrays: BTreeSet::new(),
        ranges: BTreeSet::new(),
        tuples: BTreeMap::new(),
        vectors: BTreeSet::new(),
        matrices: BTreeSet::new(),
        simds: BTreeSet::new(),
        masks: BTreeSet::new(),
        current_ret: TyId(0),
        indirect: std::collections::HashSet::new(),
        fn_access: HashMap::new(),
        unsupported: std::cell::RefCell::new(BTreeSet::new()),
        unindexed_fields: std::cell::RefCell::new(BTreeSet::new()),
        unresolved: std::cell::RefCell::new(BTreeSet::new()),
        move_helpers: BTreeSet::new(),
        range_move_helpers: BTreeSet::new(),
        typeinfos: BTreeSet::new(),
        reflections: BTreeSet::new(),
        heap_local_types: BTreeSet::new(),
        drop_helpers: BTreeSet::new(),
        destructor_glue: HashMap::new(),
        enum_seen: HashSet::new(),
        enum_collect_depth: 0,
    };
    for body in &mir.bodies {
        let accesses: Vec<hir::HirAccess> = body
            .locals
            .iter()
            .take(body.arg_count)
            .map(|l| l.access)
            .collect();
        gen.fn_access.insert(body.owner, accesses);
    }
    gen.run(mir);
    let unsupported: Vec<String> = gen.unsupported.borrow().iter().cloned().collect();
    for ty in unsupported {
        if ty == ty::UNKNOWN_TYPE_TEXT {
            gen.errors.push(ty::unknown_unrepresentable());
            continue;
        }
        if ty == ty::PLACE_TYPE_TEXT {
            gen.errors.push(ty::place_unrepresentable());
            continue;
        }
        gen.errors.push(Diagnostic::error(
            "E0701",
            format!("cannot generate C for type `{ty}`"),
        ));
    }
    // A field the layout does not index (CR-codegen-c-09) is a backend invariant, not a
    // silent read of `.f0`.
    let unindexed: Vec<String> = gen.unindexed_fields.borrow().iter().cloned().collect();
    for field in unindexed {
        gen.errors.push(Diagnostic::error(
            "E9003",
            format!("field `{field}` has no layout index in the C backend"),
        ));
    }
    // A layout requested at emission for a still-non-concrete type is the
    // internal **E2203** (A22-02, Phase 22 §5.2/§7), not a silent `(8, 8)`.
    let unresolved: Vec<String> = gen.unresolved.borrow().iter().cloned().collect();
    for ty in unresolved {
        gen.errors.push(Diagnostic::error(
            "E2203",
            format!("unresolved generic parameter in codegen: `{ty}`"),
        ));
    }
    CodegenResult {
        source: gen.out,
        errors: gen.errors,
    }
}

impl Generator<'_> {
    pub(crate) fn run(&mut self, mir: &Mir) {
        // Phase 50 I4 (P50-07-R4): the destructor glue symbols MIR generated.
        self.destructor_glue = mir.destructor_glue.clone();
        for (index, inst) in self.struct_instances.iter().enumerate() {
            self.struct_names.insert(
                (inst.def, inst.substs.clone(), inst.consts.clone()),
                format!("tn_s{}_{}", inst.def.0, index),
            );
        }
        self.emit_prelude();
        // Types are collected first, then emitted in dependency order: a struct
        // field (or any aggregate component) referencing a later-emitted
        // typedef must have that component defined first.
        self.collect_vectors(mir);
        self.collect_optionals(mir);
        self.emit_aggregates();
        self.collect_heap_local_types(mir);
        self.emit_heap_local_traces();
        self.emit_slice_descs();
        self.collect_move_helpers(mir);
        self.collect_range_move_helpers(mir);
        self.collect_typeinfos(mir);
        self.collect_reflections(mir);
        self.emit_move_helpers();
        self.emit_range_move_helpers();
        self.emit_drop_helpers();
        self.emit_typeinfos();
        self.emit_reflections();
        self.emit_envs(mir);
        self.emit_globals();
        self.emit_statics(mir);
        self.emit_prototypes(mir);
        // The environment destructors call the captures' destructor glues, so
        // they are defined after the prototypes declare them (Phase 17 §6.6).
        self.emit_env_drops(mir);
        self.emit_extern_prototypes();
        self.emit_extern_global_decls();
        self.emit_vtables(mir);
        self.emit_itables(mir);
        self.emit_class_constructors();
        for body in &mir.bodies {
            self.emit_body(body);
        }
        self.emit_main(mir);
    }

    /// A15-02: collect the types of locals materialized as heap blocks (Heap +
    /// Owned, and an explicit `managed` Heap + Traced); each gets one descriptor.
    fn collect_heap_local_types(&mut self, mir: &Mir) {
        for body in &mir.bodies {
            for block in &body.blocks {
                for stmt in &block.stmts {
                    let Stmt::ResolveStorage(local, kind) = stmt else {
                        continue;
                    };
                    if (*local as usize) < body.arg_count {
                        continue;
                    }
                    let Some(decl) = body.locals.get(*local as usize) else {
                        continue;
                    };
                    let materialized = matches!(kind, mir::StorageKind::HeapTraced)
                        && matches!(decl.storage, Some(ast::StorageIntent::Managed));
                    if materialized
                        && ty::type_has_pointer(
                            self.cx,
                            self.tables,
                            self.struct_instances,
                            decl.ty,
                        )
                    {
                        self.heap_local_types.insert(decl.ty);
                    }
                }
            }
        }
    }

    fn emit_heap_local_traces(&mut self) {
        for ty in self.heap_local_types.clone() {
            self.emit_storage_trace(ty, &format!("local{}", ty.0), "type");
        }
    }

    pub(crate) fn emit_main(&mut self, mir: &Mir) {
        // Phase 51 51A: the C setup statement and argument expression for an entry
        // that takes the bootstrap context (both empty when it takes none).
        fn entry_context_setup(this: &Generator<'_>, body: &crate::MirBody) -> (String, String) {
            match (body.arg_count, body.locals.first()) {
                (1, Some(local)) => {
                    let decl = this.c_declarator(local.ty, "__ctx");
                    (
                        format!("{decl} = {}; ", this.aggregate_zero_braces(local.ty)),
                        "__ctx".to_string(),
                    )
                }
                _ => (String::new(), String::new()),
            }
        }
        let entry = mir.entry_body(self.defs);
        match entry {
            Some(body) => {
                let name = body.owner;
                let ret_is_unit = matches!(self.cx.kind(self.cx.resolve(body.ret)), TyKind::Unit);
                // Phase 51 51A (Design §3.1): an entry that takes the bootstrap
                // context is called with a zero-initialized one — the MVP runtime
                // grants no capability, so the handles carry no provider. The driver
                // rejects every other entry parameter (E5101), so no other arity
                // reaches this point.
                let (setup, arg) = entry_context_setup(self, body);
                let roots = self.storage_root_setup(mir);
                if ret_is_unit {
                    let _ = writeln!(
                        self.out,
                        "int main(void) {{ void* __gc_root = 0; tn_gc_init(&__gc_root); {roots}{setup}tn_f{}({arg}); return 0; }}",
                        name.0
                    );
                } else {
                    let _ = writeln!(
                        self.out,
                        "int main(void) {{ void* __gc_root = 0; tn_gc_init(&__gc_root); {roots}{setup}return (int)tn_f{}({arg}); }}",
                        name.0
                    );
                }
            }
            None => {
                let roots = self.storage_root_setup(mir);
                let _ = writeln!(
                    self.out,
                    "int main(void) {{ void* __gc_root = 0; tn_gc_init(&__gc_root); {roots}return 0; }}"
                );
            }
        }
    }
}
