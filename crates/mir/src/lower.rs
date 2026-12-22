//! MIR lowering: HIR -> CFG (pure move from `lib.rs`).

use std::collections::HashMap;

use ast::BinOp;
use diag::Diagnostic;
use hir::{Callee, Const, Expr as HirExpr, Hir, HirAccess, HirFn, Stmt as HirStmt};
use resolve::{DefId, DefTable};
use symbol::Symbol;
use ty::{GenericArgs, StructInstance, TyCtx, TyId, TyKind, TypeTables};

use crate::data::*;
use crate::ident::{body_path, const_key, type_key};

#[path = "async_lower.rs"]
mod async_lower;

// Both the slot count and the dispatch must use the same plan. A negative
// runtime grain is reserved for the test schedule, outside the u32 source
// range. Keep it in MIR so it also participates in object fingerprints.
fn dispatch_grain(grainsize: u32) -> i64 {
    if std::env::var_os("TN_PARALLEL_SERIAL").is_some() {
        -1
    } else {
        i64::from(grainsize)
    }
}

/// Phase 47 increment F.2: the HIR access of a written access qualifier, so a
/// function *value*'s by-reference parameter is lowered exactly as a declared
/// parameter's is.
fn hir_access_of(access: ast::Access) -> HirAccess {
    match access {
        ast::Access::Read => HirAccess::Read,
        ast::Access::Write => HirAccess::Write,
        ast::Access::Move => HirAccess::Move,
    }
}

fn parameter_access(hir: &Hir) -> HashMap<DefId, Vec<HirAccess>> {
    let mut param_access = HashMap::new();
    for function in &hir.functions {
        diag::cancel::checkpoint();
        let accesses = function
            .body
            .params
            .iter()
            .filter_map(|p| {
                diag::cancel::checkpoint();
                function.body.locals.iter().find(|l| {
                    diag::cancel::checkpoint();
                    l.id == *p
                })
            })
            .map(|l| l.access)
            .collect();
        param_access.insert(function.def, accesses);
    }
    param_access
}

/// Lowers HIR into MIR, monomorphizing generic function instances.
#[allow(clippy::too_many_arguments)]
pub fn lower(
    hir: &Hir,
    cx: &mut TyCtx,
    instances: &[(DefId, GenericArgs)],
    methods: &HashMap<(DefId, Symbol), DefId>,
    tables: &mut TypeTables,
    struct_instances: &mut Vec<StructInstance>,
    defs: &DefTable,
    partial_moves: bool,
) -> MirResult {
    lower_cached(
        hir,
        cx,
        instances,
        methods,
        tables,
        struct_instances,
        defs,
        partial_moves,
        None,
    )
}

/// Reuse only bodies from the same type/definition lineage, before any
/// ownership or drop rewrites. Restore instance numbering before emitting calls.
#[allow(clippy::too_many_arguments)]
pub fn lower_cached(
    hir: &Hir,
    cx: &mut TyCtx,
    instances: &[(DefId, GenericArgs)],
    methods: &HashMap<(DefId, Symbol), DefId>,
    tables: &mut TypeTables,
    struct_instances: &mut Vec<StructInstance>,
    defs: &DefTable,
    partial_moves: bool,
    cached: Option<Mir>,
) -> MirResult {
    lower_replaying(
        hir,
        cx,
        instances,
        methods,
        tables,
        struct_instances,
        defs,
        partial_moves,
        cached,
        &mut Default::default(),
    )
}

/// Report only raw bodies moved into the final lowering round. Earlier
/// rounds may be discarded when monomorphization discovers more instances.
#[allow(clippy::too_many_arguments)]
pub fn lower_replaying(
    hir: &Hir,
    cx: &mut TyCtx,
    instances: &[(DefId, GenericArgs)],
    methods: &HashMap<(DefId, Symbol), DefId>,
    tables: &mut TypeTables,
    struct_instances: &mut Vec<StructInstance>,
    defs: &DefTable,
    partial_moves: bool,
    cached: Option<Mir>,
    replayed: &mut std::collections::HashSet<String>,
) -> MirResult {
    let param_access = parameter_access(hir);

    // Phase 50 I4 (P50-07-R4): a concrete type with a declared destructor gets
    // a generated drop-glue instance — the destructor body monomorphized for
    // that type — so a drop site can run it instead of dropping fields only.
    // The concrete types with a declared destructor: every recorded generic
    // instantiation plus every non-generic owning type (which
    // `struct_instances` does not record).
    let mut destructor_types: Vec<TyId> = Vec::new();
    for inst in struct_instances.iter() {
        if tables.destructors.contains_key(&inst.def) {
            destructor_types.push(cx.mk(TyKind::Struct(
                inst.def,
                GenericArgs {
                    types: inst.substs.clone(),
                    consts: inst.consts.clone(),
                },
            )));
        }
    }
    // Pending instance ordinals become part of LLVM symbols. HashMap
    // iteration would rename drop glue across processes, invalidating
    // every native unit that calls it. Order before interning types too.
    let mut owners: Vec<_> = tables.destructors.keys().copied().collect();
    owners.sort_unstable_by_key(|def| def.0);
    for def in &owners {
        if tables
            .struct_generics
            .get(def)
            .is_none_or(|generics| generics.is_empty())
        {
            destructor_types.push(cx.mk(TyKind::Struct(*def, GenericArgs::types_only(Vec::new()))));
        }
    }
    // Only a concrete instantiation gets a glue body; a parametric declaration
    // instance (a generic body's `UniquePtr<T>`) has none.
    destructor_types.retain(|ty| ty::is_concrete(cx, *ty));
    let mut instances: Vec<(DefId, GenericArgs)> = instances.to_vec();
    // An itable can call a default body even when no source call mentions the
    // concrete receiver. Seed those Self instances before assigning names.
    // A generic implementer (C5c) has one seed per instance of it, keyed by the
    // instance's own receiver type.
    let mut default_instances: Vec<(DefId, GenericArgs, DefId)> = Vec::new();
    for (&def, ifaces) in &tables.impls {
        let receivers: Vec<GenericArgs> = if tables.impl_receiver_params.contains_key(&def) {
            struct_instances
                .iter()
                .filter(|i| i.def == def && (!i.substs.is_empty() || !i.consts.is_empty()))
                .map(|i| GenericArgs {
                    types: i.substs.clone(),
                    consts: i.consts.clone(),
                })
                .collect()
        } else {
            vec![GenericArgs::default()]
        };
        for (iface, _) in ifaces {
            for iface in ty::interface_closure(tables, *iface) {
                if ty::interface_declares_generic_method(tables, iface) {
                    continue;
                }
                if let Some(names) = tables.interface_method_order.get(&iface) {
                    for name in names {
                        if ty::find_concrete_method_in(tables, def, name).is_none() {
                            if let Some(method) =
                                ty::tables::find_interface_default_in(tables, iface, name)
                            {
                                for substs in &receivers {
                                    default_instances.push((def, substs.clone(), method));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    default_instances.sort_by_key(|(def, substs, method)| {
        (
            def.0,
            method.0,
            substs.types.iter().map(|t| t.0).collect::<Vec<_>>(),
            substs.consts.to_string(),
        )
    });
    default_instances.dedup();
    for (def, args, method) in default_instances {
        // A primitive implementing a default method uses its scalar Self
        // type, never a synthetic struct with the builtin's definition id.
        let recv = if defs.get(def).kind == resolve::DefKind::BuiltinType {
            let name = defs.get(def).name.as_ref();
            let Some(id) = (0..cx.type_count())
                .map(|i| TyId(i as u32))
                .find(|&id| ty::builtin_type_name(cx.kind(id)) == Some(name))
            else {
                continue;
            };
            id
        } else if tables.class_layout.contains_key(&def) {
            cx.mk(TyKind::Class(def, args))
        } else if tables.enum_variants.contains_key(&def) {
            cx.mk(TyKind::Enum(def, args))
        } else {
            cx.mk(TyKind::Struct(def, args))
        };
        instances.push((method, GenericArgs::types_only(vec![recv])));
    }
    let mut destructor_glue: HashMap<TyId, String> = HashMap::new();
    let mut glue_keys: std::collections::HashSet<(DefId, GenericArgs)> =
        std::collections::HashSet::new();
    for ty in &destructor_types {
        let (def, args) = match cx.kind(cx.resolve(*ty)).clone() {
            TyKind::Struct(def, args) => (def, args),
            _ => continue,
        };
        let dtor = tables.destructors[&def];
        if glue_keys.insert((dtor, args.clone())) {
            instances.push((dtor, args));
        }
    }

    // Phase 22 (transitive monomorphization): the instances the checker recorded
    // are its *syntactic* call sites, so a generic body's call to a generic
    // function with a parameter of its own (`inner<T>(x)`; `Layout.of<T>()` in
    // a library constructor) carries a `Param` substitution and can never be
    // emitted. Keep only the concrete instantiations here and discover the ones
    // the lowered bodies imply, to a fixed point: a concrete body substitutes
    // the `Param`, the miss is recorded while lowering, and the next round gives
    // it a name and a body.
    let mut pending: Vec<(DefId, GenericArgs)> = Vec::new();
    let mut seen: std::collections::HashSet<(DefId, GenericArgs)> =
        std::collections::HashSet::new();
    for (def, substs) in &instances {
        if substs.types().iter().all(|t| ty::is_concrete(cx, *t))
            && substs
                .consts
                .iter()
                .all(|c| ty::const_generic::as_value(c).is_some())
            && seen.insert((*def, substs.clone()))
        {
            pending.push((*def, substs.clone()));
        }
    }

    let mut cache = HashMap::new();
    if let Some(old) = cached {
        let mut ordered: Vec<_> = old.instance_names.into_iter().collect();
        // Instance symbols are assigned below, in pending order.
        ordered.sort_by_key(|(_, name)| {
            name.rsplit_once('_')
                .and_then(|(_, n)| n.parse::<usize>().ok())
                .expect("MIR instance ordinal")
        });
        let saved: Vec<_> = ordered.into_iter().map(|(key, _)| key).collect();
        {
            let extra = std::mem::replace(&mut pending, saved);
            seen.clear();
            seen.extend(pending.iter().cloned());
            for key in extra {
                if seen.insert(key.clone()) {
                    pending.push(key);
                }
            }
            cache.extend(
                old.bodies
                    .into_iter()
                    .filter(|b| b.closure.is_none())
                    .map(|b| (b.name.clone(), b)),
            );
        }
    }
    let mut bodies = Vec::new();
    let mut errors = Vec::new();
    let mut instance_names: HashMap<(DefId, GenericArgs), String> = HashMap::new();
    let mut vtable_plan;
    loop {
        // Instance key -> deterministic codegen name. Rebuilt each round so a
        // discovered instantiation is nameable by every call site.
        instance_names.clear();
        for (index, (def, substs)) in pending.iter().enumerate() {
            instance_names.insert((*def, substs.clone()), format!("tn_f{}_{}", def.0, index));
        }
        destructor_glue.clear();
        for ty in &destructor_types {
            let (def, args) = match cx.kind(cx.resolve(*ty)).clone() {
                TyKind::Struct(def, args) => (def, args),
                _ => continue,
            };
            let dtor = tables.destructors[&def];
            if let Some(name) = instance_names.get(&(dtor, args)) {
                destructor_glue.insert(*ty, name.clone());
            }
        }

        // Diagnostics are re-emitted per round; the last round is the one that
        // describes the delivered MIR.
        bodies.clear();
        replayed.clear();
        errors.clear();
        let mut missing: Vec<(DefId, GenericArgs)> = Vec::new();
        // Phase 50 I5: the concrete aggregates this round's monomorphized
        // bodies mint are registered at the round's end.
        let round_types = cx.type_count();
        let mut closure_instances = HashMap::new();
        let mut next_closure = hir.closures.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        for closure in &hir.closures {
            closure_instances.insert((closure.id, None), closure.id);
            for (index, (owner, _)) in pending.iter().enumerate() {
                if *owner == closure.owner {
                    closure_instances.insert((closure.id, Some(index as u32)), next_closure);
                    next_closure += 1;
                }
            }
        }
        let env = Env {
            closure_instances: &closure_instances,
            param_access: &param_access,
            instance_names: &instance_names,
            methods,
            tables: &*tables,
            struct_instances: &struct_instances[..],
            defs,
            partial_moves,
        };

        // Non-generic functions.
        for function in &hir.functions {
            if !function.generics.is_empty() {
                continue;
            }
            // `meta function`s are compile-time only: they produce no runtime body
            // (Phase 42, Layer B).
            if tables.meta_fns.contains_key(&function.def) {
                continue;
            }

            let name = linker_symbol_of(tables, function.def)
                .unwrap_or_else(|| format!("tn_f{}", function.def.0));
            if let Some(body) = cache.remove(&name) {
                replayed.insert(body.name.clone());
                bodies.push(body);
                continue;
            }
            let key = body_key(&body_path(defs, function.def), 0);
            bodies.push(lower_fn(
                function,
                env,
                &mut errors,
                &mut missing,
                cx,
                Inst::default(),
                BodyId {
                    // Phase 49 rev 19 (A49-17): an `extern(ABI)` body is emitted
                    // under its linker symbol, the same name its callers use.
                    name,
                    key,
                },
            ));
        }

        // Generic instances (one body each).
        for (index, (def, substs)) in pending.iter().enumerate() {
            if let Some(function) = hir.functions.iter().find(|f| f.def == *def) {
                if let Some(body) = cache.remove(&format!("tn_f{}_{}", def.0, index)) {
                    replayed.insert(body.name.clone());
                    bodies.push(body);
                    continue;
                }
                let subst: HashMap<DefId, TyId> = function
                    .generics
                    .iter()
                    .filter(|g| !tables.const_param_defs.contains(*g))
                    .cloned()
                    .zip(substs.types().iter().cloned())
                    .collect();
                // Phase 54 symbolic-const layer 4c: pair the function's const
                // parameters with the instance's const arguments, so the body's
                // `Buf<N>` becomes `Buf<3>` at monomorphization.
                let const_subst: HashMap<u32, ty::const_generic::ConstTerm> = function
                    .generics
                    .iter()
                    .filter(|g| tables.const_param_defs.contains(*g))
                    .cloned()
                    .zip(substs.consts.iter().cloned())
                    .map(|(def, term)| (def.0, term))
                    .collect();
                let key = body_key(
                    &body_path(defs, *def),
                    substs_fingerprint(&*cx, defs, substs),
                );
                bodies.push(lower_fn(
                    function,
                    env,
                    &mut errors,
                    &mut missing,
                    cx,
                    Inst {
                        subst,
                        const_subst,
                        instance: Some(index as u32),
                    },
                    BodyId {
                        name: format!("tn_f{}_{}", def.0, index),
                        key,
                    },
                ));
            }
        }

        // Lifted closures (CR-mir-06): the key names the enclosing function
        // and the closure's ordinal *within that function*, not the
        // program-order allocation counter, so a body key survives an edit in a
        // different function.
        for closure in &hir.closures {
            let owner = hir.functions.iter().find(|f| f.def == closure.owner);
            let path = format!(
                "{}::{{closure#{}}}",
                body_path(defs, closure.owner),
                closure.ordinal
            );
            if let Some(owner) = owner.filter(|f| !f.generics.is_empty()) {
                for (index, (def, args)) in pending
                    .iter()
                    .enumerate()
                    .filter(|(_, (def, _))| *def == owner.def)
                {
                    let inst = Inst {
                        subst: owner
                            .generics
                            .iter()
                            .copied()
                            .zip(args.types().iter().copied())
                            .collect(),
                        const_subst: owner
                            .generics
                            .iter()
                            .filter(|g| tables.const_param_defs.contains(*g))
                            .copied()
                            .zip(args.consts.iter().cloned())
                            .map(|(g, c)| (g.0, c))
                            .collect(),
                        instance: Some(index as u32),
                    };
                    let _ = def;
                    let id = closure_instances[&(closure.id, inst.instance)];
                    let key = body_key(&path, substs_fingerprint(cx, defs, args));
                    bodies.push(lower_closure(
                        closure,
                        env,
                        &mut errors,
                        &mut missing,
                        cx,
                        inst,
                        (id, key),
                    ));
                }
            } else {
                bodies.push(lower_closure(
                    closure,
                    env,
                    &mut errors,
                    &mut missing,
                    cx,
                    Inst::default(),
                    (closure.id, body_key(&path, 0)),
                ));
            }
        }

        // Phase 22 C5b: a method instance that a class object's vtable names is
        // instantiated even when no call site names it, so its symbol exists.
        // Sorted for a deterministic instance numbering.
        vtable_plan = ty::tables::class_vtable_plan(cx, &*tables, struct_instances);
        let mut vtable_methods: Vec<(DefId, GenericArgs)> = vtable_plan
            .values()
            .flatten()
            .flatten()
            .filter(|(_, args)| !(args.types.is_empty() && args.consts.is_empty()))
            .cloned()
            .collect();
        vtable_methods
            .sort_by_key(|(def, args)| (def.0, args.types.iter().map(|t| t.0).collect::<Vec<_>>()));
        vtable_methods.dedup();
        missing.extend(vtable_methods);

        // Instantiate what the bodies above asked for and repeat until stable.
        let mut grew = false;
        for (def, substs) in missing {
            if !substs.types().iter().all(|t| ty::is_concrete(cx, *t))
                || substs
                    .consts
                    .iter()
                    .any(|c| ty::const_generic::as_value(c).is_none())
            {
                continue;
            }
            if !hir.functions.iter().any(|f| f.def == def) {
                continue;
            }
            if seen.insert((def, substs.clone())) {
                pending.push((def, substs));
                grew = true;
            }
        }
        // Phase 50 I5: close the aggregate-instantiation registry over the
        // types this round created. A generic body's call to another generic
        // function substitutes the aggregate that callee's signature names
        // (`read_to_end`'s `ReadToEndError<E>` inside `read_all`), which the
        // checker never saw concretely. Take another round with the complete
        // registry: a stale entry lays the aggregate out from its parametric
        // payloads (the C backend reports the unregistered instantiation,
        // E0701, and LLVM silently emits a mis-laid-out type).
        let instance_count = struct_instances.len();
        // An uncalled async constructor still emits its concrete Task<T>.
        // Its type can already be interned without a registered layout.
        for task in bodies.iter().filter_map(|body| body.async_task) {
            ty::tables::record_instance(cx, tables, struct_instances, task);
        }
        ty::register_new_instances(cx, tables, struct_instances, round_types);
        // A generic decoder can introduce Array<T> only after substitution.
        // Register its destructor in the same fixed point as its layout.
        for inst in &struct_instances[instance_count..] {
            let Some(&dtor) = tables.destructors.get(&inst.def) else {
                continue;
            };
            let args = GenericArgs {
                types: inst.substs.clone(),
                consts: inst.consts.clone(),
            };
            let ty = cx.mk(TyKind::Struct(inst.def, args.clone()));
            if ty::is_concrete(cx, ty) && glue_keys.insert((dtor, args.clone())) {
                destructor_types.push(ty);
                if seen.insert((dtor, args.clone())) {
                    pending.push((dtor, args));
                    grew = true;
                }
            }
        }
        if !grew && struct_instances.len() == instance_count {
            break;
        }
    }
    // Phase 22 C5b: the vtables and `is` candidates of the final registry, the
    // tables the backends emit from.
    let class_keys: Vec<(DefId, GenericArgs)> = vtable_plan.keys().cloned().collect();
    tables.class_is_candidates = ty::tables::class_is_candidate_plan(cx, &*tables, &class_keys);
    tables.class_vtables = vtable_plan;

    MirResult {
        mir: Mir {
            bodies,
            destructor_glue,
            generation: 0,
            instance_names,
        },
        errors,
    }
}

/// The read-only context every body is lowered against (CR-mir-11).
#[derive(Clone, Copy)]
struct Env<'a> {
    closure_instances: &'a HashMap<(u32, Option<u32>), u32>,
    param_access: &'a HashMap<DefId, Vec<HirAccess>>,
    instance_names: &'a HashMap<(DefId, GenericArgs), String>,
    methods: &'a HashMap<(DefId, Symbol), DefId>,
    tables: &'a TypeTables,
    struct_instances: &'a [StructInstance],
    defs: &'a DefTable,
    partial_moves: bool,
}

/// The substitution of one monomorphized instance (empty for a plain body).
#[derive(Default)]
struct Inst {
    subst: HashMap<DefId, TyId>,
    const_subst: HashMap<u32, ty::const_generic::ConstTerm>,
    /// Position in `CheckResult::instances` for a monomorphized body (phase 55
    /// rev 9): a deferred structural loop's expansion is tagged with it, and only
    /// the matching block is lowered.
    instance: Option<u32>,
}

/// The emitted name and stable key of a body.
struct BodyId {
    name: String,
    key: BodyKey,
}

impl<'a> FnBuilder<'a> {
    fn new(
        env: Env<'a>,
        errors: &'a mut Vec<Diagnostic>,
        missing: &'a mut Vec<(DefId, GenericArgs)>,
        cx: &'a mut TyCtx,
        inst: Inst,
        owner_name: String,
        arg_count: usize,
    ) -> FnBuilder<'a> {
        FnBuilder {
            locals: Vec::new(),
            access: Vec::new(),
            blocks: vec![BasicBlock {
                stmts: Vec::new(),
                term: Terminator::Unreachable,
            }],
            current: 0,
            loops: Vec::new(),
            loop_depths: Vec::new(),
            region_depths: Vec::new(),
            is_async: false,
            async_scopes: Vec::new(),
            parallel_depths: Vec::new(),
            scopes: Vec::new(),
            scope_ids: Vec::new(),
            next_scope_id: 0,
            pending_lets: Vec::new(),
            place_locals: std::collections::HashSet::new(),
            suppress_view_loan: false,
            finished: false,
            local_ty: HashMap::new(),
            owned_captures: Vec::new(),
            capture_locals: HashMap::new(),
            capture_initializers: Vec::new(),
            next_access: 0,
            param_access: env.param_access,
            instance_names: env.instance_names,
            closure_instances: env.closure_instances,
            missing,
            methods: env.methods,
            tables: env.tables,
            struct_instances: env.struct_instances,
            defs: env.defs,
            errors,
            subst: inst.subst,
            const_subst: inst.const_subst,
            loop_index: HashMap::new(),
            instance: inst.instance,
            ret: TyId(0),
            returns_view: false,
            return_access: None,
            unavailable_instance: false,
            current_pack_access: Vec::new(),
            cx,
            owner_name,
            read_spans: HashMap::new(),
            pending_reads: Vec::new(),
            stmt_first_span: None,
            local_bases: HashMap::new(),
            read_projections: HashMap::new(),
            payload_owners: HashMap::new(),
            partial_moves: env.partial_moves,
            arg_count,
        }
    }

    /// Declares the body's locals, lowers its statements and closes the last
    /// block. `keep_parallel` is false for a closure, whose locals never carry
    /// a parallel-storage marker.
    fn lower_hir_body(&mut self, body: &hir::Body, keep_parallel: bool) {
        for local in &body.locals {
            diag::cancel::checkpoint();
            let ty = self.subst_ty(local.ty);
            self.locals.push(LocalDecl {
                id: local.id,
                name: local.name.clone(),
                ty,
                access: local.access,
                storage: local.storage,
                span: local.span,
                align: local.align,
                parallel: if keep_parallel { local.parallel } else { None },
                scope: u32::MAX,
            });
            self.local_ty.insert(local.id, ty);
        }
        for (index, ty) in self.owned_captures.clone() {
            let ty = self.subst_ty(ty);
            let local = self.temp_unscoped(ty);
            self.capture_locals.insert(index, local);
            self.capture_initializers
                .push(Stmt::Assign(local, Rvalue::CaptureTake { index, ty }));
        }
        let logical_ret = self.subst_ty(body.ret);
        self.ret = self.output_storage_ty(ty::TaskOutput {
            ty: ty::output_info(self.cx, logical_ret).ty,
            access: self.return_access,
        });

        self.lower_stmts(&body.stmts);
        if !self.finished {
            self.set_term(Terminator::Return(None));
        }
    }
}

fn lower_fn(
    function: &HirFn,
    env: Env<'_>,
    errors: &mut Vec<Diagnostic>,
    missing: &mut Vec<(DefId, GenericArgs)>,
    cx: &mut TyCtx,
    inst: Inst,
    id: BodyId,
) -> MirBody {
    let arg_count = function.body.params.len();
    let mut f = FnBuilder::new(env, errors, missing, cx, inst, id.name.clone(), arg_count);
    let async_task = env
        .tables
        .async_outputs
        .get(&function.def)
        .map(|_| f.subst_ty(env.tables.fn_sigs[&function.def].ret));
    let logical_ret = f.subst_ty(function.body.ret);
    let logical_output = async_task
        .and_then(|task| ty::task_output_info(f.cx, f.tables, task))
        .unwrap_or_else(|| ty::call_output_info(f.cx, f.tables, function.def, logical_ret));
    f.return_access = logical_output.access;
    f.returns_view = matches!(
        logical_output.access,
        Some(ast::Access::Read | ast::Access::Write)
    );
    f.unavailable_instance = function
        .where_clause
        .as_ref()
        .is_some_and(|clause| f.eval_hir_predicate(clause) == Some(false));
    f.is_async = async_task.is_some();
    f.lower_hir_body(&function.body, true);
    let entry = if async_task.is_some() {
        let cleanup = f.new_block();
        f.blocks[cleanup as usize].term = Terminator::AsyncDestroy;
        let entry = f.new_block();
        f.blocks[entry as usize].term = Terminator::AsyncSuspend {
            resume: 0,
            cleanup,
            initial: true,
        };
        entry
    } else {
        0
    };
    let output = async_task
        .and_then(|task| ty::task_output_info(f.cx, f.tables, task))
        .unwrap_or(logical_output);
    let ret = f.output_storage_ty(output);

    MirBody {
        return_access: output.access,
        async_task,
        owner: function.def,
        key: id.key,
        name: id.name,
        closure: None,
        capture_tys: Vec::new(),
        has_env: false,
        ret,
        arg_count,
        locals: f.locals,
        access: f.access,
        blocks: f.blocks,
        entry,
        read_spans: f.read_spans,
    }
}

fn lower_closure(
    closure: &hir::ClosureFn,
    env: Env<'_>,
    errors: &mut Vec<Diagnostic>,
    missing: &mut Vec<(DefId, GenericArgs)>,
    cx: &mut TyCtx,
    inst: Inst,
    identity: (u32, BodyKey),
) -> MirBody {
    let (closure_id, key) = identity;
    // Environment field types: by-reference captures hold the raw address of
    // the enclosing frame local as an `i64` (Phase 17).
    let i64ty = cx.i64_id();
    let arg_count = closure.body.params.len();
    let name = format!("tn_c{closure_id}");
    let mut f = FnBuilder::new(env, errors, missing, cx, inst, name.clone(), arg_count);
    let capture_tys: Vec<TyId> = closure
        .captures
        .iter()
        .map(|c| if c.by_ref { i64ty } else { f.subst_ty(c.ty) })
        .collect();
    f.is_async = closure.is_async;
    if closure.is_async {
        f.owned_captures = closure
            .captures
            .iter()
            .enumerate()
            .filter(|(_, c)| c.by_move && !c.by_ref)
            .map(|(i, c)| (i as u32, c.ty))
            .collect();
    }
    let logical_ret = f.subst_ty(closure.body.ret);
    let output = ty::output_info(f.cx, logical_ret);
    f.return_access = output.access;
    f.returns_view = matches!(output.access, Some(ast::Access::Read | ast::Access::Write));
    f.lower_hir_body(&closure.body, false);
    let async_task = if closure.is_async {
        let task = env.tables.task_def.expect("async closure task declaration");
        Some(f.cx.mk(TyKind::Struct(
            task,
            GenericArgs::types_only(vec![logical_ret]),
        )))
    } else {
        None
    };
    let entry = if closure.is_async {
        let cleanup = f.new_block();
        f.blocks[cleanup as usize].term = Terminator::AsyncDestroy;
        let ramp = f.new_block();
        f.blocks[ramp as usize].stmts = std::mem::take(&mut f.capture_initializers);
        f.blocks[ramp as usize].term = Terminator::AsyncSuspend {
            resume: 0,
            cleanup,
            initial: true,
        };
        ramp
    } else {
        0
    };

    MirBody {
        return_access: output.access,
        async_task,
        owner: DefId(u32::MAX),
        key,
        name,
        closure: Some(closure_id),
        capture_tys,
        has_env: true,
        ret: f.ret,
        arg_count,
        locals: f.locals,
        access: f.access,
        blocks: f.blocks,
        entry,
        read_spans: f.read_spans,
    }
}

struct FnBuilder<'a> {
    locals: Vec<LocalDecl>,
    access: Vec<AccessDecl>,
    blocks: Vec<BasicBlock>,
    current: BlockId,
    loops: Vec<(BlockId, BlockId)>,
    /// The scope depth at each enclosing loop (for `break`/`continue` to end the scopes they leave).
    loop_depths: Vec<usize>,
    /// The scope depth at each enclosing `region {}` (Phase 21 §5.4): an early exit must emit
    /// `RegionExit` for every region it leaves, so the arena is freed on every path.
    region_depths: Vec<usize>,
    is_async: bool,
    async_scopes: Vec<(usize, LocalId)>,
    /// The scope depth at each enclosing `parallel {}` (Phase 47 §5/§6): an early exit must emit
    /// `ParallelExit` for every region it leaves, so the runtime frame is popped on every path
    /// and the stack stays balanced with the `ParallelEnter`s it passes.
    parallel_depths: Vec<usize>,
    /// The statement-declared locals of each open statement list (its scope), innermost last.
    scopes: Vec<Vec<LocalId>>,
    /// Identity of each open scope, parallel to `scopes` (A16-04/P16.5.8e).
    scope_ids: Vec<u32>,
    next_scope_id: u32,
    /// The locals whose `let` is being lowered: not yet declared on the path, so an early exit
    /// from their own initializer does not end them.
    pending_lets: Vec<LocalId>,
    /// `let write v = place(p)` bindings (Phase 41 rev 13, BLK-3 slice 1): the
    /// local holds the pointee's address, so assigning through it replaces the
    /// pointee - which the pointee's owner would otherwise never destroy.
    place_locals: std::collections::HashSet<LocalId>,
    /// True while lowering the initializer of a `Loaned` binding: the `Loaned` arm
    /// registers the loan itself, so the inner `Let` must not register a second one.
    suppress_view_loan: bool,
    finished: bool,
    local_ty: HashMap<LocalId, TyId>,
    owned_captures: Vec<(u32, TyId)>,
    capture_locals: HashMap<u32, LocalId>,
    capture_initializers: Vec<Stmt>,
    current_pack_access: Vec<u8>,
    next_access: AccessId,
    param_access: &'a HashMap<DefId, Vec<HirAccess>>,
    instance_names: &'a HashMap<(DefId, GenericArgs), String>,
    closure_instances: &'a HashMap<(u32, Option<u32>), u32>,
    /// Instance keys this body needed but that have no body yet (Phase 22
    /// transitive monomorphization): a concrete call in a generic body whose
    /// instantiation was only recorded parametrically.
    missing: &'a mut Vec<(DefId, GenericArgs)>,
    /// Method lookup for bound calls on generic parameters: `(type, name)`.
    methods: &'a HashMap<(DefId, Symbol), DefId>,
    errors: &'a mut Vec<Diagnostic>,
    subst: HashMap<DefId, TyId>,
    /// The instantiation this body is being lowered for (phase 55 rev 9): a
    /// deferred structural loop keeps only its matching expansion.
    instance: Option<u32>,
    /// Phase 54 symbolic-const layer 4c: const-parameter substitution for this
    /// monomorphized body (a const param's `DefId.0` → its instantiated term).
    const_subst: HashMap<u32, ty::const_generic::ConstTerm>,
    /// `E.index` of each `for type` variable being expanded (Phase 35 rev 12).
    loop_index: HashMap<DefId, i64>,
    ret: TyId,
    /// Derived from the declaration's canonical fn_ret_access table.
    returns_view: bool,
    return_access: Option<ast::Access>,
    /// Eager method instances can have false constraints; source calls to them
    /// are rejected by the checker, so they cannot consume a borrowed value.
    unavailable_instance: bool,
    cx: &'a mut TyCtx,
    /// Type tables/instances for structural when decisions (Phase 42).
    tables: &'a TypeTables,
    struct_instances: &'a [StructInstance],
    /// Definition table, for ownership `Copy`/move classification (Phase 16).
    defs: &'a DefTable,
    /// The monomorphized body name; prefixes local-static storage symbols so
    /// each function substitution receives a distinct storage instance
    /// (Phase 45).
    owner_name: String,
    /// Source spans of storage reads by program point `(block, stmt index)`;
    /// see [`MirBody::read_spans`] (Phase 45).
    read_spans: HashMap<(u32, u32), Vec<(ReadTarget, span::Span)>>,
    /// Reads recorded while lowering the statement/terminator that has not
    /// been pushed yet; flushed by `push`/`set_term`.
    pending_reads: Vec<(ReadTarget, span::Span)>,
    /// The first source span met while lowering the current HIR statement: the
    /// line a debugger shows for it (rev 72). Saved and restored around nested
    /// statements, so a nested statement never lends its span to its parent.
    stmt_first_span: Option<span::Span>,
    /// For an access-read temp (`tmp = AccessRef(base, …)`), the base local and
    /// projection it borrows. Lets a pattern-level payload move (Phase 28 I7)
    /// attribute the move to the owned aggregate behind a read temp.
    local_bases: HashMap<LocalId, (LocalId, Vec<DefId>)>,
    /// Typed paths for read snapshots that may become pattern scrutinees.
    read_projections: HashMap<LocalId, Vec<(DefId, TyId)>>,
    /// Index of the access borrowing the enclosing aggregate. A payload
    /// reborrow can outlive the last direct use of its pattern binding.
    payload_owners: HashMap<LocalId, usize>,
    /// `--partial-moves` (Phase 28 §13.2). Off keeps a non-`Copy` field consumed
    /// in value position at **E0012**; on lowers it to `Rvalue::MoveField`
    /// (§5.2, rev 11).
    partial_moves: bool,
    /// The number of parameters: the first `arg_count` locals (P16.5.2b view parameters).
    arg_count: usize,
}

impl FnBuilder<'_> {
    fn new_block(&mut self) -> BlockId {
        let id = self.blocks.len() as BlockId;
        self.blocks.push(BasicBlock {
            stmts: Vec::new(),
            term: Terminator::Unreachable,
        });
        id
    }

    fn switch_to(&mut self, block: BlockId) {
        self.current = block;
        self.finished = false;
    }

    fn set_term(&mut self, term: Terminator) {
        self.flush_reads();
        self.blocks[self.current as usize].term = term;
    }

    /// Starts the next unrolled expansion of a structural loop body
    /// (`for type`, `for type` over interfaces, `for field` over a parameter) in a
    /// fresh MIR block.
    ///
    /// Each expansion ends its own scope, emitting `ScopeEnd` for the body's
    /// locals, and the next expansion redefines those locals - the shape a loop
    /// body has. Unrolled into a single block, the second expansion's use of a
    /// local came after the first expansion's `ScopeEnd`, which `check_scope_ends`
    /// reports as E9001 (a use after the marker within one block), and the drops
    /// ran once at the end of the function instead of once per expansion.
    fn begin_expansion(&mut self, first: bool) {
        if first {
            return;
        }
        let next = self.new_block();
        // A previous expansion that ended with `return`/`break` left its block
        // terminated; the next expansion still needs a block to exist.
        if !self.finished {
            self.set_term(Terminator::Goto(next));
        }
        self.switch_to(next);
    }

    fn push(&mut self, stmt: Stmt) {
        self.flush_reads();
        if let Stmt::Assign(_, Rvalue::Call { span, .. }) = &stmt {
            self.note_stmt_span(*span);
        }
        self.blocks[self.current as usize].stmts.push(stmt);
    }

    /// Records `span` as the current statement's source position when it is the
    /// first real one (an empty span is a desugaring sentinel).
    fn note_stmt_span(&mut self, span: span::Span) {
        if self.stmt_first_span.is_none() && span.lo != span.hi {
            self.stmt_first_span = Some(span);
        }
    }

    /// Inserts a `Loc` marker at statement `position` of `block` and moves the
    /// read spans recorded at or after it (they are keyed by statement index).
    fn insert_loc(&mut self, block: u32, position: usize, span: span::Span, scopes: Vec<u32>) {
        self.blocks[block as usize]
            .stmts
            .insert(position, Stmt::Loc(span, scopes));
        let moved: Vec<(u32, u32)> = self
            .read_spans
            .keys()
            .filter(|(b, index)| *b == block && *index as usize >= position)
            .copied()
            .collect();
        let mut shifted = Vec::with_capacity(moved.len());
        for key in moved {
            if let Some(value) = self.read_spans.remove(&key) {
                shifted.push(((key.0, key.1 + 1), value));
            }
        }
        self.read_spans.extend(shifted);
    }

    /// Records a read of `target` at source `span`; flushed with the next
    /// pushed statement or terminator (Phase 45).
    fn note_read(&mut self, target: ReadTarget, span: span::Span) {
        self.note_stmt_span(span);
        self.pending_reads.push((target, span));
    }

    /// Attaches pending read spans to the point the next statement/terminator
    /// occupies (Phase 45).
    fn flush_reads(&mut self) {
        if self.pending_reads.is_empty() {
            return;
        }
        let point = (
            self.current,
            self.blocks[self.current as usize].stmts.len() as u32,
        );
        let pending = std::mem::take(&mut self.pending_reads);
        self.read_spans.entry(point).or_default().extend(pending);
    }

    /// Evaluates a lowered structural predicate against the current
    /// substitution (Phase 42, Layer A). `None` means undecidable here.
    fn eval_hir_predicate(&mut self, pred: &hir::HirPredicate) -> Option<bool> {
        match pred {
            hir::HirPredicate::Literal(v) => Some(*v),
            hir::HirPredicate::Not(inner) => self.eval_hir_predicate(inner).map(|v| !v),
            hir::HirPredicate::And(a, b) => {
                let a = self.eval_hir_predicate(a);
                if a == Some(false) {
                    return Some(false);
                }
                let b = self.eval_hir_predicate(b);
                match (a, b) {
                    (Some(true), Some(true)) => Some(true),
                    (_, Some(false)) => Some(false),
                    _ => None,
                }
            }
            hir::HirPredicate::Or(a, b) => {
                let a = self.eval_hir_predicate(a);
                if a == Some(true) {
                    return Some(true);
                }
                let b = self.eval_hir_predicate(b);
                match (a, b) {
                    (_, Some(true)) => Some(true),
                    (Some(false), Some(false)) => Some(false),
                    _ => None,
                }
            }
            hir::HirPredicate::Compare {
                of,
                prop,
                op,
                value,
            } => {
                let ty = match of {
                    hir::PredOperand::Param(def) => {
                        let ty = self.subst.get(def).copied()?;
                        self.subst_ty(ty)
                    }
                    hir::PredOperand::Ty(ty) => self.subst_ty(*ty),
                };
                let (size, align) = ty::size_align(self.tables, self.cx, ty);
                let lhs = match prop.as_str() {
                    "Size" => size as i64,
                    "Align" => align as i64,
                    _ => return None,
                };
                Some(match op {
                    BinOp::Lt => lhs < *value,
                    BinOp::Le => lhs <= *value,
                    BinOp::Gt => lhs > *value,
                    BinOp::Ge => lhs >= *value,
                    BinOp::Eq => lhs == *value,
                    BinOp::Ne => lhs != *value,
                    _ => return None,
                })
            }
            hir::HirPredicate::ConstCompare { left, op, right } => {
                let a = self.const_operand_value(left)?;
                let b = self.const_operand_value(right)?;
                Some(match op {
                    BinOp::Lt => a < b,
                    BinOp::Le => a <= b,
                    BinOp::Gt => a > b,
                    BinOp::Ge => a >= b,
                    BinOp::Eq => a == b,
                    BinOp::Ne => a != b,
                    _ => return None,
                })
            }
            // Phase 42 rev 26: type identity, decided once both operands are concrete.
            hir::HirPredicate::TypeIdentity {
                left,
                right,
                negate,
            } => {
                let resolve = |b: &mut Self, op: &hir::PredOperand| -> Option<TyId> {
                    let ty = match op {
                        hir::PredOperand::Param(def) => {
                            let ty = b.subst.get(def).copied()?;
                            b.subst_ty(ty)
                        }
                        hir::PredOperand::Ty(ty) => b.subst_ty(*ty),
                    };
                    let ty = b.cx.resolve(ty);
                    match b.cx.kind(ty) {
                        TyKind::Param(_) | TyKind::Infer(_) | TyKind::Unknown | TyKind::Error => {
                            None
                        }
                        _ => Some(ty::canonicalize_type(b.cx, ty)),
                    }
                };
                let a = resolve(self, left)?;
                let b = resolve(self, right)?;
                Some((a == b) != *negate)
            }
            hir::HirPredicate::Satisfies { of, iface } => {
                let resolve = |b: &mut Self, op: &hir::PredOperand| -> Option<TyId> {
                    match op {
                        hir::PredOperand::Param(def) => {
                            let ty = b.subst.get(def).copied()?;
                            Some(b.subst_ty(ty))
                        }
                        hir::PredOperand::Ty(ty) => Some(b.subst_ty(*ty)),
                    }
                };
                let arg = resolve(self, of)?;
                let iface_ty = resolve(self, iface)?;
                let iface_def = match self.cx.kind(self.cx.resolve(iface_ty)).clone() {
                    TyKind::Interface(def, _) => def,
                    _ => return None,
                };
                let def = match self.cx.kind(self.cx.resolve(arg)).clone() {
                    TyKind::Struct(d, _) | TyKind::Enum(d, _) | TyKind::Class(d, _) => d,
                    _ => return None,
                };
                Some(
                    self.tables
                        .impls
                        .get(&def)
                        .map(|v| v.iter().any(|(i, _)| *i == iface_def))
                        .unwrap_or(false),
                )
            }
            hir::HirPredicate::Property { of, name, .. } => {
                let ty = match of {
                    hir::PredOperand::Param(def) => {
                        let ty = self.subst.get(def).copied()?;
                        self.subst_ty(ty)
                    }
                    hir::PredOperand::Ty(ty) => self.subst_ty(*ty),
                };
                ty::property_of(self.cx, self.tables, self.struct_instances, ty, name)
            }
        }
    }

    /// Phase 54 §2.10: the value of a lowered const-comparison operand — a
    /// literal, or a const parameter resolved through this body's const
    /// substitution.
    fn const_operand_value(&self, operand: &hir::ConstOperand) -> Option<i64> {
        match operand {
            hir::ConstOperand::Literal(v) => Some(*v),
            hir::ConstOperand::LoopIndex(def) => self.loop_index.get(def).copied(),
            hir::ConstOperand::Param(def) => {
                let term = self.const_subst.get(&def.0)?;
                ty::const_generic::as_usize(term)
            }
        }
    }

    fn operand_ty(&self, op: &Operand) -> TyId {
        match op {
            Operand::Copy(local) | Operand::Move(local) => {
                self.local_ty.get(local).copied().unwrap_or(TyId(0))
            }
            Operand::Const(_, ty) => *ty,
        }
    }

    /// A constructor consumes its arguments. Optional promotion introduces
    /// a fresh temporary after lower_operand has already marked the source
    /// as consumed. Transfer that owner into the field as well.
    fn coerce_ctor_field(&mut self, op: Operand, target: TyId) -> Operand {
        let wraps = self.cx.wraps_into_optional(self.operand_ty(&op), target);
        match self.coerce(op, target) {
            Operand::Copy(id) if wraps && !self.is_copy_ty(target) => Operand::Move(id),
            other => other,
        }
    }

    /// Widens a `T` operand to `T?` when the target is optional, including the
    /// extra-level case `T? -> T??`, and builds an interface fat pointer from a
    /// concrete struct/class operand when the target is an interface value
    /// (Phase 27 rev 4).
    fn coerce(&mut self, op: Operand, target: TyId) -> Operand {
        let target = self.cx.resolve(target);
        // The rule lives in `TyCtx::wraps_into_optional`, shared with the HIR
        // argument wrap so every site agrees.
        let op_ty = self.operand_ty(&op);
        if self.cx.wraps_into_optional(op_ty, target) {
            let temp = self.temp(target);
            self.push(Stmt::Assign(
                temp,
                Rvalue::MaybeCtor {
                    some: true,
                    value: Some(op),
                    ty: target,
                },
            ));
            return Operand::Copy(temp);
        }
        // Phase 22 C5a: an upcast to a generic base instance (`B<i32>` from
        // `D<i32>`) goes through a temporary of the instance type. The backends
        // cast a class value to its declared parameter type, which for a generic
        // base is the uninstantiated `B<T>`; the temporary already names the
        // instance, so no cast to the declaration is needed.
        if let (TyKind::Class(tdef, targs), TyKind::Class(sdef, _)) = (
            self.cx.kind(target).clone(),
            self.cx.kind(self.cx.resolve(op_ty)).clone(),
        ) {
            if tdef != sdef && (!targs.types().is_empty() || !targs.consts.is_empty()) {
                let temp = self.temp(target);
                self.push(Stmt::Assign(temp, Rvalue::Use(op)));
                return Operand::Copy(temp);
            }
        }
        // Concrete struct/class value -> interface fat pointer (Phase 27
        // rev 4). This is the single coercion point shared by `let`,
        // assignment (local/global/`static`), `return`, and struct/class
        // field stores, so it covers every single-value site. Struct values
        // are addressed; class handles already are pointers. An operand that
        // is already an interface value (the HIR call-argument and
        // per-element array-literal wrapping) is left untouched, and a
        // non-`Struct`/`Class` operand is not wrapped (the type checker
        // rejects such coercions before MIR).
        if let TyKind::Interface(iface, _) = self.cx.kind(target).clone() {
            let op_ty = self.cx.resolve(self.operand_ty(&op));
            if matches!(
                self.cx.kind(op_ty),
                TyKind::Struct(_, _) | TyKind::Class(_, _)
            ) {
                let temp = self.temp(target);
                self.push(Stmt::Assign(
                    temp,
                    Rvalue::InterfaceCtor {
                        value: op,
                        iface,
                        ty: target,
                    },
                ));
                return Operand::Copy(temp);
            }
        }
        op
    }

    /// True when a `write` binding of a projected place (`h.field`) would
    /// re-type the value instead of aliasing it in place: the declared type
    /// wraps the leaf field type the way [`coerce`](Self::coerce) would (an
    /// interface fat pointer over a struct/class field that implements it, or
    /// `T` -> `T?`). A write view cannot both hold the re-typed value and
    /// store back into the concrete place, so the binding is rejected. An
    /// already-interface (or otherwise identical) projection is the identity
    /// and keeps the in-place alias.
    fn projection_retypes(&mut self, init: &HirExpr, target: TyId) -> bool {
        let Some((_, leaf)) = access_typed_path(init).last().copied() else {
            return false;
        };
        let actual = {
            let leaf = self.subst_ty(leaf);
            self.cx.resolve(leaf)
        };
        let expected = self.cx.resolve(target);
        if let TyKind::Optional(inner) = self.cx.kind(expected).clone() {
            let inner = self.cx.resolve(inner);
            let actual_is_optional = matches!(self.cx.kind(actual), TyKind::Optional(_));
            if !actual_is_optional || (actual != expected && actual == inner) {
                return true;
            }
        }
        if let TyKind::Interface(iface, _) = self.cx.kind(expected).clone() {
            match self.cx.kind(actual).clone() {
                TyKind::Struct(def, _) | TyKind::Class(def, _) => {
                    return ty::implements_interface(self.tables, def, iface);
                }
                _ => {}
            }
        }
        false
    }

    fn subst_ty(&mut self, ty: TyId) -> TyId {
        let ty = if self.subst.is_empty() && self.const_subst.is_empty() {
            ty
        } else {
            ty::substitute_type_consts(&mut *self.cx, ty, &self.subst, &self.const_subst)
        };
        // Phase 54 §2.3 item 1 / 1b: fold a now-concrete `SizeOf`/`AlignOf` a
        // substitution exposed (a generic function's `[u8; T.Size]` return type
        // at `f<i32>`), or a generic callee's result type in a non-generic
        // caller (whose own `subst` is empty).
        ty::cx::materialize_type_consts(&mut *self.cx, self.tables, ty)
    }

    /// Builds the physical storage identity of a local `static let`. The body
    /// already carries the monomorphized substitution, so `owner_name` yields
    /// one distinct storage instance per `StaticId` (Phase 45); the symbol
    /// goes through [`static_symbol`] so the CIID axis stays explicit
    /// (increment 9) and the HOST spelling is unchanged.
    fn static_id(&mut self, def: DefId, ty: TyId) -> StaticId {
        let ty = self.subst_ty(ty);
        let name = static_symbol(CompilationInstance::Host, &self.owner_name, def);
        StaticId { def, ty, name }
    }

    /// The parameter types of a direct callee, instantiated at the call's generic
    /// arguments (`substs` may name the caller's own parameters, so they are
    /// substituted first). Each argument is coerced to its instantiated parameter,
    /// which is what makes a `T` passed to a `T?` parameter wrap, generic or not.
    fn instantiated_params(&mut self, def: DefId, substs: &GenericArgs) -> Vec<TyId> {
        let Some(sig) = self.tables.fn_sigs.get(&def) else {
            return Vec::new();
        };
        let params = sig.params.clone();
        let generics = sig.generics.clone();
        if generics.is_empty() {
            return params;
        }
        let args: Vec<TyId> = substs.types.iter().map(|t| self.subst_ty(*t)).collect();
        let map: HashMap<DefId, TyId> = generics.into_iter().zip(args).collect();
        params
            .into_iter()
            .map(|p| ty::substitute_type(&mut *self.cx, p, &map))
            .collect()
    }

    /// Coerces a lowered call argument to its parameter type through the one
    /// coercion funnel (`coerce`). A by-reference (`write`) argument is a place and
    /// is passed as it is.
    fn coerce_arg(
        &mut self,
        access: Option<HirAccess>,
        op: Operand,
        param: Option<TyId>,
    ) -> Operand {
        match param {
            Some(target) if !matches!(access, Some(HirAccess::Write)) => self.coerce(op, target),
            _ => op,
        }
    }

    fn call_name(&mut self, def: DefId, args: &GenericArgs, span: span::Span) -> String {
        // Phase 49 rev 19 (A49-17): every `extern(ABI)` function, bodyless or
        // bodyful, is called through its linker symbol (§2.5), not the internal
        // `tn_f<def>` name. `body_name_of` names the bodies with the same rule.
        if let Some(symbol) = linker_symbol_of(self.tables, def) {
            return symbol;
        }
        if args.types().is_empty() && args.consts.is_empty() {
            return format!("tn_f{}", def.0);
        }
        let types: Vec<TyId> = args.types().iter().map(|t| self.subst_ty(*t)).collect();
        // Phase 54 symbolic-const layer 4c: the call's const arguments are
        // substituted too, so a nested `Fixed<N>` inside a generic body names the
        // concrete instance.
        let mut const_terms = Vec::with_capacity(args.consts.len());
        for t in args.consts.iter() {
            const_terms.push(ty::substitute_const_term(
                &mut *self.cx,
                t,
                &self.subst,
                &self.const_subst,
            ));
        }
        let consts = ty::const_generic::ConstSubsts::new(const_terms);
        self.instance_name(def, GenericArgs { types, consts }, span)
    }

    /// The interface default method `name` that `concrete` inherits because it does not
    /// declare the method itself, if any of the interfaces it implements has one.
    fn implementer_default(&self, concrete: TyId, name: &str) -> Option<DefId> {
        let def = match self.cx.kind(concrete).clone() {
            TyKind::Struct(d, _) | TyKind::Enum(d, _) | TyKind::Class(d, _) => d,
            kind => ty::builtin_type_def(self.defs, &kind)?,
        };
        let symbol = Symbol::from(name);
        let ifaces = self.tables.impls.get(&def)?;
        for (iface, _) in ifaces {
            for iface in ty::interface_closure(self.tables, *iface) {
                if let Some(method) =
                    ty::tables::find_interface_default_in(self.tables, iface, &symbol)
                {
                    return Some(method);
                }
            }
        }
        None
    }

    /// The codegen name of `(def, substs)`, recording a concrete instantiation
    /// that has no body yet so the next round can emit it (Phase 22 transitive
    /// monomorphization). A still-parametric substitution has no instance and
    /// keeps the declaration name.
    fn instance_name(&mut self, def: DefId, args: GenericArgs, span: span::Span) -> String {
        match self.instance_names.get(&(def, args.clone())) {
            Some(name) => name.clone(),
            None => {
                // Phase 22 rev 10 (A22-03): a discovered instantiation nested
                // past the depth ceiling is **E2204** at this call site, not a
                // silent drop. A still-parametric argument is not an
                // instantiation at all (no diagnostic).
                let mut not_concrete = false;
                let mut too_deep = false;
                for t in args.types() {
                    match ty::concreteness(self.cx, *t) {
                        ty::Concreteness::Concrete => {}
                        ty::Concreteness::TooDeep => too_deep = true,
                        ty::Concreteness::NotConcrete => not_concrete = true,
                    }
                }
                if not_concrete {
                    // still parametric: not an instantiation yet
                } else if too_deep {
                    self.errors.push(
                        Diagnostic::error("E2204", "instantiation depth exceeds the limit")
                            .with_primary(span, "instantiation too deep"),
                    );
                } else {
                    self.missing.push((def, args));
                }
                format!("tn_f{}", def.0)
            }
        }
    }

    fn temp(&mut self, ty: TyId) -> LocalId {
        self.temp_at(ty, dummy_span())
    }

    /// A compiler temporary with a real source span. An allocation site that
    /// has no binding of its own (`return Counter(1)`) keeps this span so the
    /// storage diagnostic points at the constructor rather than `<unknown>`.
    fn temp_at(&mut self, ty: TyId, span: span::Span) -> LocalId {
        let id = self.locals.len() as LocalId;
        // A16-14: a temporary that owns a droppable value belongs to the scope
        // it is created in, so `ScopeEnd` gives it a drop point. Before this,
        // every `$t` was scope-less and the drop elaboration treats a
        // scope-less local as a parameter (a guarded drop before `return`), so
        // a discarded rvalue (`H(1);`) or a value only borrowed by a call
        // (`take(H(2))`) never dropped at all.
        let droppable = ty::needs_drop_of(self.cx, self.tables, self.struct_instances, ty);
        let scope = if droppable {
            self.scope_ids.last().copied().unwrap_or(u32::MAX)
        } else {
            u32::MAX
        };
        self.locals.push(LocalDecl {
            id,
            name: symbol::sym("$t"),
            ty,
            access: HirAccess::Owned,
            storage: None,
            span,
            align: None,
            parallel: None,
            scope,
        });
        if droppable {
            if let Some(open) = self.scopes.last_mut() {
                open.push(id);
            }
        }
        self.local_ty.insert(id, ty);
        id
    }

    /// A temporary whose value is about to escape an inner scope: it is allocated
    /// while that scope is still open (so the transfer happens before the marker)
    /// and declared in the enclosing scope by [`Self::declare_temp`] afterwards.
    fn temp_unscoped(&mut self, ty: TyId) -> LocalId {
        let id = self.locals.len() as LocalId;
        self.locals.push(LocalDecl {
            id,
            name: symbol::sym("$t"),
            ty,
            access: HirAccess::Owned,
            storage: None,
            span: dummy_span(),
            align: None,
            parallel: None,
            scope: u32::MAX,
        });
        self.local_ty.insert(id, ty);
        id
    }

    /// Declares a [`Self::temp_unscoped`] local in the now-current (enclosing)
    /// scope, so a droppable value that was not consumed still drops there.
    fn declare_temp(&mut self, local: LocalId) {
        let droppable =
            self.local_ty.get(&local).copied().is_some_and(|ty| {
                ty::needs_drop_of(self.cx, self.tables, self.struct_instances, ty)
            });
        if !droppable {
            return;
        }
        if let Some(open) = self.scopes.last_mut() {
            open.push(local);
        }
        if let Some(id) = self.scope_ids.last().copied() {
            if let Some(decl) = self.locals.get_mut(local as usize) {
                decl.scope = id;
            }
        }
    }

    /// A fresh write-access temporary: an indirect local holding the address of
    /// a projected place (assigned through Rvalue::AccessRef with the Write
    /// kind). Passing it to a by-reference parameter hands the callee the place
    /// itself, not a copy of it.
    fn temp_write(&mut self, ty: TyId) -> LocalId {
        let id = self.locals.len() as LocalId;
        self.locals.push(LocalDecl {
            id,
            name: symbol::sym("$w"),
            ty,
            access: HirAccess::Write,
            storage: None,
            span: dummy_span(),
            align: None,
            parallel: None,
            scope: u32::MAX,
        });
        self.local_ty.insert(id, ty);
        id
    }

    /// Lowers one call argument for a parameter with the given access mode.
    /// A by-reference (write) parameter needs a *place*: a bare local already is
    /// one, but a projected place (x.field, x.a.b) would otherwise be copied, so
    /// the callee would write into the copy. The projection is bound by
    /// reference first, exactly as a write-access binding of it does.
    fn lower_arg(&mut self, access: Option<HirAccess>, arg: &HirExpr) -> Operand {
        let consume = matches!(access, Some(HirAccess::Owned) | Some(HirAccess::Move));
        if matches!(access, Some(HirAccess::Write)) {
            // HIR wraps concrete arguments before MIR knows their access mode.
            // A write interface parameter borrows its implementer; constructing
            // the fat pointer must not consume a non-Copy owner underneath it.
            if let HirExpr::InterfaceCtor { value, ty, .. } = arg {
                let op = match self.bind_place_by_ref(value, true) {
                    Some(place) => place,
                    None => self.lower_operand(value, false),
                };
                let target = self.subst_ty(*ty);
                return self.coerce(op, target);
            }
            if let Some(place) = self.bind_place_by_ref(arg, true) {
                return place;
            }
        }
        self.lower_operand(arg, consume)
    }

    /// Binds a *projected* place by reference for a by-reference use — a `write` argument
    /// or a compiler-known operation's receiver. A field path goes through `AccessRef` (the
    /// codegen discovers that temp through the body's registered access regions, so it is
    /// registered); an *indexed* element goes through `AccessIndexRef` (the codegen
    /// discovers that one from the assignment itself, as it does for a projected receiver).
    /// Either way the temp is indirect — the backends dereference it — which is what keeps
    /// the callee or the operation acting on the place instead of on a copy of it. The
    /// indexed case is the silent wrong answer this fixes: `bump(items[0])` with
    /// `function bump(write x: P)` used to mutate a copy and leave the element unchanged.
    fn bind_place_by_ref(&mut self, expr: &HirExpr, register: bool) -> Option<Operand> {
        if let HirExpr::EnvLoad {
            index,
            by_ref: false,
            ty,
        } = expr
        {
            if let Some(&base) = self.capture_locals.get(index) {
                let ty = self.subst_ty(*ty);
                let temp = self.temp_write(ty);
                if register {
                    self.register_access(
                        temp,
                        base,
                        Vec::new(),
                        HirAccess::Write,
                        dummy_span(),
                        None,
                    );
                }
                self.push(Stmt::Assign(
                    temp,
                    Rvalue::AccessRef {
                        by_ref: true,
                        base: Operand::Copy(base),
                        path: Vec::new(),
                        kind: HirAccess::Write,
                    },
                ));
                return Some(Operand::Copy(temp));
            }
        }
        // Phase 47 increment I: a by-reference capture *is* a place - the environment holds
        // the enclosing frame local's address (Phase 17) - so a compiler-known operation on
        // a captured receiver binds that address instead of reading the value into a copy.
        // The by-reference *argument* path keeps its previous behaviour: registering an
        // access needs a base local of this frame, which a capture does not have.
        if !register {
            if let HirExpr::EnvLoad {
                index,
                by_ref: true,
                ty,
            } = expr
            {
                let pointee = self.subst_ty(*ty);
                let temp = self.temp_write(pointee);
                self.push(Stmt::Assign(
                    temp,
                    Rvalue::EnvAddr {
                        index: *index,
                        ty: pointee,
                    },
                ));
                return Some(Operand::Copy(temp));
            }
        }
        if let Some((base, path)) = access_base(expr) {
            if !path.is_empty() {
                let typed = access_typed_path(expr);
                let ty = typed
                    .last()
                    .map(|(_, t)| self.subst_ty(*t))
                    .unwrap_or(TyId(0));
                let temp = self.temp_write(ty);
                // A by-reference *argument* registers the region so the callee's write is
                // part of the access model; a compiler-known receiver does not, because its
                // place binding is discovered from the assignment itself (and a synthetic
                // region there conflicts with the receiver binding's own access).
                if register {
                    self.register_access(temp, base, path, HirAccess::Write, dummy_span(), None);
                }
                let typed_path: Vec<(DefId, TyId)> = typed
                    .into_iter()
                    .map(|(field, t)| (field, self.subst_ty(t)))
                    .collect();
                self.push(Stmt::Assign(
                    temp,
                    Rvalue::AccessRef {
                        by_ref: true,
                        base: Operand::Copy(base),
                        path: typed_path,
                        kind: HirAccess::Write,
                    },
                ));
                return Some(Operand::Copy(temp));
            }
            return None;
        }
        if let HirExpr::TupleField {
            value: base,
            index,
            ty,
            ..
        } = expr
        {
            let base = self
                .bind_place_by_ref(base, register)
                .unwrap_or_else(|| self.place_receiver(base));
            let index_ty = self.cx.mk(TyKind::Int(ty::IntTy::I32));
            let ty = self.subst_ty(*ty);
            let temp = self.temp_write(ty);
            self.push(Stmt::Assign(
                temp,
                Rvalue::AccessIndexRef {
                    base,
                    index: Operand::Const(Const::Int(i64::from(*index)), index_ty),
                    unchecked: true,
                    path: Vec::new(),
                    ty,
                },
            ));
            return Some(Operand::Copy(temp));
        }
        // A named field can follow a tuple component (or another projected place).
        // Bind its parent first so the field address never refers to an aggregate copy.
        if let HirExpr::Field {
            base, field, ty, ..
        } = expr
        {
            if let Some(base) = self.bind_place_by_ref(base, register) {
                let ty = self.subst_ty(*ty);
                let temp = self.temp_write(ty);
                self.push(Stmt::Assign(
                    temp,
                    Rvalue::AccessRef {
                        by_ref: true,
                        base,
                        path: vec![(*field, ty)],
                        kind: HirAccess::Write,
                    },
                ));
                return Some(Operand::Copy(temp));
            }
        }
        if let Some(place) = indexed_place(expr) {
            let elem = self.subst_ty(place.elem);
            let final_ty = place
                .path
                .last()
                .map(|(_, t)| self.subst_ty(*t))
                .unwrap_or(elem);
            let b = self.place_receiver(place.base);
            let i = self.lower_operand(place.index, false);
            let temp = self.temp_write(final_ty);
            // The substitution needs `self` before the push takes it, so the tail is
            // typed first.
            let typed_path: Vec<(DefId, TyId)> = place
                .path
                .into_iter()
                .map(|(field, ty)| (field, self.subst_ty(ty)))
                .collect();
            self.push(Stmt::Assign(
                temp,
                Rvalue::AccessIndexRef {
                    base: b,
                    index: i,
                    unchecked: false,
                    path: typed_path,
                    ty: final_ty,
                },
            ));
            return Some(Operand::Copy(temp));
        }
        None
    }

    /// The operand denoting a receiver place a compiler-known operation acts on
    /// (Phase 47 §19/§20): a binding already is one, and a field path from one
    /// (`obj.hits`, `self.hits`) is bound by reference exactly as a by-reference
    /// argument is — the operation has to act on the storage, or it would read the
    /// projection as a copy and update that. The checker admits those two shapes, so
    /// the fallback below is unreachable for a well-formed program.
    /// The payload of a successful exact integer conversion, in the *target* width
    /// (A52-11): the range tests have already passed, so the conversion is the exact
    /// `IntWrap`. A same-width conversion keeps the operand, since a sign change at one
    /// width is the same bits.
    fn exact_payload(&mut self, v: Operand, to: TyId) -> Operand {
        let from = self.operand_ty(&v);
        if self.int_bits(from) == self.int_bits(to) {
            return v;
        }
        self.assign_temp(to, Rvalue::IntWrap { value: v, ty: to })
    }

    fn place_receiver(&mut self, expr: &HirExpr) -> Operand {
        // A top-level `let` global is a place of program storage: bind its address
        // (A45-10), so the operation acts on the storage and not on a loaded copy.
        if let HirExpr::Global(def, ty, span) = expr {
            self.note_read(ReadTarget::Global(*def), *span);
            let ty = self.subst_ty(*ty);
            let temp = self.temp_write(ty);
            self.push(Stmt::Assign(temp, Rvalue::GlobalAddr { def: *def, ty }));
            return Operand::Copy(temp);
        }
        // A binding is already a place; a projected one — a field path or an indexed
        // element — is bound by reference by the shared binder, so the operation acts on
        // the storage instead of on a copy of it.
        self.bind_place_by_ref(expr, false)
            .unwrap_or_else(|| self.lower_expr(expr))
    }

    fn access_kind(&self, local: LocalId) -> HirAccess {
        self.locals
            .iter()
            .find(|l| l.id == local)
            .map(|l| l.access)
            .unwrap_or(HirAccess::Owned)
    }

    fn register_access(
        &mut self,
        local: LocalId,
        base: LocalId,
        path: Vec<DefId>,
        kind: HirAccess,
        span: span::Span,
        storage: Option<ReadTarget>,
    ) {
        let id = self.next_access;
        self.next_access += 1;
        self.access.push(AccessDecl {
            local,
            base,
            path,
            kind,
            id,
            span,
            storage,
            loan_only: false,
        });
        if let Some(&owner) = self.payload_owners.get(&base) {
            // Keep the original aggregate live through derived accesses.
            // The write still targets the payload, not the entire enum:
            // separate payload fields may be borrowed independently.
            self.payload_owners.insert(local, owner);
            let root = &self.access[owner];
            self.register_loan(local, root.base, root.path.clone(), HirAccess::Read, span);
        }
    }

    /// A loan on `base` that lives as long as `local` does, without making `local` an
    /// alias of it: the iterator a `for write` holds on its collection (`Write`), or a
    /// library view such as `Array.slice`/`iter`/`get` (Phase 41 rev 16, A41-09), whose
    /// permission is the receiver's declared access.
    fn register_loan(
        &mut self,
        local: LocalId,
        base: LocalId,
        path: Vec<DefId>,
        kind: HirAccess,
        span: span::Span,
    ) {
        let id = self.next_access;
        self.next_access += 1;
        self.access.push(AccessDecl {
            local,
            base,
            path,
            kind,
            id,
            span,
            storage: None,
            loan_only: true,
        });
    }

    /// The base local and enclosing field path of a *per-element* read place
    /// (Phase 12 §5.5): an `Index` whose base is a local or a field path of one
    /// and whose result is not itself a slice view (`xs[i]`, `a.b[i]`,
    /// `xs[i].f`). The index is dropped — a dynamic index is not statically
    /// distinguishable, so the access is conservatively over the base at the
    /// enclosing field path. `None` for a slice/range view (handled by the
    /// view analysis) or any non-indexed shape (`access_base` covers the pure
    /// field case).
    fn indexed_access_base(&mut self, expr: &HirExpr) -> Option<(LocalId, Vec<DefId>)> {
        match expr {
            HirExpr::Index { base, ty, .. } => {
                let ty = self.subst_ty(*ty);
                if matches!(
                    self.cx.kind(self.cx.resolve(ty)),
                    TyKind::Slice(_) | TyKind::OwnedSlice(_)
                ) {
                    return None;
                }
                access_base(base)
            }
            HirExpr::Field { base, field, .. } => {
                self.indexed_access_base(base).map(|(local, mut path)| {
                    path.push(*field);
                    (local, path)
                })
            }
            _ => None,
        }
    }

    /// Lowers `place.field = value` when `place` is program storage — a
    /// global or local `static let` (Phase 45 increment 8). The write is a
    /// read-modify-write over existing statements: load the aggregate, store
    /// the field into the temporary, write the aggregate back. One field
    /// level only, exactly the `Local`-base capability; nested projections
    /// keep the pre-existing limitation shared with locals. The load is a
    /// storage read (E4505/E4509) whose span points at the assignment.
    /// Returns `true` when `base` was program storage and the write lowered.
    /// Refuses a store the lowering cannot represent. A store is never dropped silently: a
    /// dropped store is a miscompile on every backend, and the escape checks cannot see it
    /// either (Phase 54 rev 9, condition 7 (d)). Internal code E9002, the lowering's ICE class.
    fn unlowered_store(&mut self, what: &str, span: Option<span::Span>) {
        let diagnostic = diag::Diagnostic::error(
            "E9002",
            format!("{what} is not lowered yet; the store is refused"),
        );
        // A refusal must be a well-formed diagnostic: without a label it trips
        // `Handler::emit`'s invariant and the compiler reports E9000 instead of
        // the intended code (A06-06).
        self.errors.push(match span {
            Some(span) => diagnostic.with_primary(span, "the store is refused"),
            None => diagnostic.unlocated(),
        });
    }

    /// Phase 38 P38.2.12 (**E3801**), deferred to instantiation: a generic `T.typeinfo()` /
    /// `T.reflection()` whose substituted receiver is an `@opaque` record (no complete layout).
    /// The definition-site check in `ty` covers a concrete receiver; this covers each instance.
    fn reject_incomplete_receiver(&mut self, of: TyId, span: span::Span, query: &str) {
        if let Some(def) = ty::layout::opaque_record_def(self.cx, self.tables, of) {
            let name = self.defs.get(def).name.clone();
            self.errors.push(
                Diagnostic::error(
                    "E3801",
                    format!(
                        "`{query}` requires a type with a complete layout; `{name}` is `@opaque`"
                    ),
                )
                .with_primary(span, "incomplete type"),
            );
        }
    }

    /// A capture of a variable the enclosing closure captured, read from that closure's environment
    /// (Phase 54 rev 9, condition 7 (d)). A by-reference capture passes the address the enclosing
    /// environment holds, so that capture must itself be by reference; a by-value capture reads the
    /// environment's value. A move out of an enclosing capture, and a by-reference capture of a
    /// by-value enclosing capture, are not lowered yet and are refused (E9002), never built without.
    fn forward_capture(
        &mut self,
        value_ty: TyId,
        by_ref: bool,
        by_move: bool,
        env: hir::EnvSource,
    ) -> Operand {
        if let Some(&local) = self.capture_locals.get(&env.index) {
            if by_ref {
                let ty = self.cx.i64_id();
                return self.assign_temp(ty, Rvalue::AddressOf(Operand::Copy(local)));
            }
            return if by_move {
                Operand::Move(local)
            } else {
                Operand::Copy(local)
            };
        }
        if by_move || (by_ref && !env.by_ref) {
            self.unlowered_capture(None);
            return Operand::Const(Const::Unit, value_ty);
        }
        if by_ref {
            let i64ty = self.cx.i64_id();
            return self.assign_temp(
                i64ty,
                Rvalue::EnvLoad {
                    index: env.index,
                    by_ref: false,
                    ty: i64ty,
                },
            );
        }
        self.assign_temp(
            value_ty,
            Rvalue::EnvLoad {
                index: env.index,
                by_ref: env.by_ref,
                ty: value_ty,
            },
        )
    }

    /// Refuses a nested capture the lowering does not represent (E9002, internal).
    fn unlowered_capture(&mut self, span: Option<span::Span>) {
        let diagnostic = diag::Diagnostic::error(
            "E9002",
            "a nested closure captures a variable of its enclosing closure in a way that is not lowered yet",
        );
        self.errors.push(match span {
            Some(span) => diagnostic.with_primary(span, "the capture is refused"),
            None => diagnostic.unlocated(),
        });
    }

    fn store_field_through_storage(
        &mut self,
        base: &HirExpr,
        field: DefId,
        value: &HirExpr,
        field_ty: TyId,
    ) -> bool {
        let field_ty = self.subst_ty(field_ty);
        self.store_through_storage(base, field, Some(field_ty), |this| {
            this.lower_operand(value, true)
        })
    }

    /// Loads `base` into a temporary, stores `value` into `base.field`, and writes
    /// the temporary back — the read-modify-write `base.field = value` uses when
    /// `base` is program storage (a global or local `static let`), a captured
    /// aggregate, or a projected field place. `lower_value` runs after the load, so
    /// the stored value is evaluated in source order. Returns `false` when `base` is
    /// not one of those kinds, without emitting anything.
    fn store_through_storage(
        &mut self,
        base: &HirExpr,
        field: DefId,
        replaced: Option<TyId>,
        lower_value: impl FnOnce(&mut Self) -> Operand,
    ) -> bool {
        // CR-hir-05: a field store through an indexed element (`items[i].x = v`)
        // has no storage root to read back; bind the element as a write view (the
        // same view `let write e = items[i]` produces) and store the field through
        // it, so the store is lowered instead of refused. Both backends already
        // write through an `AccessIndexRef` view (`items[i]` receiver writes).
        if matches!(base, HirExpr::Index { .. }) {
            // Only a place whose element storage is directly addressable is
            // writable through the view: a local's element, or a slice element
            // (slices share their backing storage). A field/array *value* is
            // read into a copy, so a view into it would store into the copy —
            // refuse instead of silently dropping the store (CR-hir-05).
            if !self.indexed_view_is_writable(base) {
                return false;
            }
            let Some(Operand::Copy(view)) = self.bind_place_by_ref(base, false) else {
                return false;
            };
            let value = lower_value(self);
            if let Some(ty) = replaced {
                self.drop_replaced(ty, Rvalue::Field(Operand::Copy(view), field, ty));
            }
            self.push(Stmt::StoreField {
                base: view,
                field,
                value,
            });
            return true;
        }
        let storage_ty = match base {
            HirExpr::Global(_, ty, _)
            | HirExpr::Static(_, ty, _)
            | HirExpr::EnvLoad { ty, .. }
            | HirExpr::Field { ty, .. } => *ty,
            _ => return false,
        };
        match base {
            HirExpr::Global(def, _, span) => {
                self.note_read(ReadTarget::Global(*def), *span);
                let ty = self.subst_ty(storage_ty);
                let tmp = match self.assign_temp(
                    ty,
                    Rvalue::GlobalLoad {
                        def: *def,
                        ty,
                        by_move: false,
                    },
                ) {
                    Operand::Copy(tmp) => tmp,
                    _ => return false,
                };
                let value = lower_value(self);
                if let Some(ty) = replaced {
                    self.drop_replaced(ty, Rvalue::Field(Operand::Copy(tmp), field, ty));
                }
                self.push(Stmt::StoreField {
                    base: tmp,
                    field,
                    value,
                });
                self.push(Stmt::GlobalStore {
                    def: *def,
                    value: Operand::Copy(tmp),
                });
            }
            HirExpr::Static(def, _, span) => {
                self.note_read(ReadTarget::Static(*def), *span);
                let id = self.static_id(*def, storage_ty);
                let ty = id.ty;
                let tmp = match self.assign_temp(ty, Rvalue::StaticLoad { id, by_move: false }) {
                    Operand::Copy(tmp) => tmp,
                    _ => return false,
                };
                let value = lower_value(self);
                self.push(Stmt::StoreField {
                    base: tmp,
                    field,
                    value,
                });
                let id = self.static_id(*def, storage_ty);
                self.push(Stmt::StaticStore {
                    id,
                    value: Operand::Copy(tmp),
                });
            }
            // A field of a local struct, at any depth (`o.i.s = v`, `o.i.j.s = v`): the store
            // writes through a write view of the field place `o.i(.j)`, the same view
            // `let write v = o.i.j` binds (no copy of the struct, so no view of the owner is
            // held while it is written). `access_base` walks the whole field path.
            HirExpr::Field { .. }
                if access_base(base).is_some_and(|(_, path)| !path.is_empty()) =>
            {
                let Some(Operand::Copy(view)) = self.bind_place_by_ref(base, false) else {
                    return false;
                };
                let value = lower_value(self);
                if let Some(ty) = replaced {
                    self.drop_replaced(ty, Rvalue::Field(Operand::Copy(view), field, ty));
                }
                self.push(Stmt::StoreField {
                    base: view,
                    field,
                    value,
                });
            }
            // A captured struct is read, updated, and written back whole (the read-modify-write
            // `EnvStore` uses for a whole-value store): the environment holds the storage's
            // address, and the struct is not an owner here, so the copy carries no drop obligation.
            HirExpr::EnvLoad { index, by_ref, ty } => {
                if !*by_ref {
                    if let Some(&local) = self.capture_locals.get(index) {
                        let value = lower_value(self);
                        if let Some(ty) = replaced {
                            self.drop_replaced(ty, Rvalue::Field(Operand::Copy(local), field, ty));
                        }
                        self.push(Stmt::StoreField {
                            base: local,
                            field,
                            value,
                        });
                        return true;
                    }
                }
                let ty = self.subst_ty(*ty);
                let tmp = match self.assign_temp(
                    ty,
                    Rvalue::EnvLoad {
                        index: *index,
                        by_ref: *by_ref,
                        ty,
                    },
                ) {
                    Operand::Copy(tmp) => tmp,
                    _ => return false,
                };
                let value = lower_value(self);
                if let Some(ty) = replaced {
                    self.drop_replaced(ty, Rvalue::Field(Operand::Copy(tmp), field, ty));
                }
                self.push(Stmt::StoreField {
                    base: tmp,
                    field,
                    value,
                });
                self.push(Stmt::StoreEnv {
                    index: *index,
                    by_ref: *by_ref,
                    value: Operand::Copy(tmp),
                });
            }
            _ => return false,
        }
        true
    }

    /// Whether a store through an indexed element can go through a write view
    /// without copying the element's owner. A local's element is addressable in
    /// place, and a slice element shares its backing storage; an array held in a
    /// field is a value copy here, so the write-back needs the read-modify-write
    /// form `store_index_through_storage` provides (not supported for a field
    /// store yet — CR-hir-05 records the shape).
    fn indexed_view_is_writable(&mut self, expr: &HirExpr) -> bool {
        let Some(place) = indexed_place(expr) else {
            return false;
        };
        let base_ty = match place.base {
            HirExpr::Local(..) => return true,
            HirExpr::Index { ty, .. }
            | HirExpr::Field { ty, .. }
            | HirExpr::Global(_, ty, _)
            | HirExpr::Static(_, ty, _)
            | HirExpr::EnvLoad { ty, .. } => *ty,
            _ => return false,
        };
        let ty = self.subst_ty(base_ty);
        let resolved = self.cx.resolve(ty);
        matches!(
            self.cx.kind(resolved),
            TyKind::Slice(_) | TyKind::OwnedSlice(_)
        )
    }

    /// `base[index] = value` where `base` is an array place: a local, program
    /// storage (a global or a local `static let`), a field place, or an **indexed
    /// element** of one of those (`rows[i][j] = v`, at any depth). MIR has no
    /// indexed *place*, so the read is done into temporaries and the updated
    /// element is written back with the same bounds-checked `IndexSet` rvalue —
    /// the read-modify-write shape a field or global store already uses, applied
    /// recursively: the whole array is copied per level, O(N) in each array
    /// length (acceptable for the small fixed arrays this covers; a native
    /// indexed place in MIR is the recorded follow-up). The element store is
    /// never dropped. The index chain is evaluated **once**, in source order,
    /// so an index expression with a side effect is not run twice by the
    /// write-back. Returns `false` (emitting nothing) for any other base kind —
    /// a deref/pointer base keeps its own gap.
    fn store_index_through_storage(
        &mut self,
        base: &HirExpr,
        index: &HirExpr,
        value: &HirExpr,
        unit_ty: TyId,
    ) -> bool {
        // Flatten the target chain: `base` is the array being indexed and may
        // itself be an `Index` (`a[i][j] = v`). `nodes` holds the `Index` nodes
        // from the root outward; `indices` the corresponding index expressions
        // followed by the outer one, so `indices[0]` indexes the root and
        // `indices[n - 1]` the innermost array.
        let mut nodes = Vec::new();
        let mut indices = vec![index];
        let mut root = base;
        while let HirExpr::Index {
            base: inner,
            index: inner_index,
            ..
        } = root
        {
            nodes.push(root);
            indices.push(inner_index);
            root = inner;
        }
        nodes.reverse();
        indices.reverse();

        // Validate the whole chain up front, so a refused form leaves no
        // partial MIR. Every level but the last is an array; the root must be a
        // place this lowering can write back to.
        let root_ty = match root {
            HirExpr::Local(_, ty, _)
            | HirExpr::Global(_, ty, _)
            | HirExpr::Static(_, ty, _)
            | HirExpr::Field { ty, .. } => self.subst_ty(*ty),
            _ => return false,
        };
        if !matches!(
            self.cx.kind(self.cx.resolve(root_ty)).clone(),
            TyKind::Array(..)
        ) {
            return false;
        }
        if let HirExpr::Field { base: parent, .. } = root {
            if !write_back_field_supported(parent) {
                return false;
            }
        }
        for &node in &nodes {
            let HirExpr::Index { ty, .. } = node else {
                return false;
            };
            let ty = self.subst_ty(*ty);
            if !matches!(self.cx.kind(self.cx.resolve(ty)).clone(), TyKind::Array(..)) {
                return false;
            }
        }

        // 1. Load the root array. A local is used **in place** (the same
        //    indexed store the top-level `a[i] = v` uses); program storage and
        //    a field are copied into a temporary that is written back at the end.
        let root_val = match root {
            HirExpr::Local(local, _, span) => {
                self.note_read(ReadTarget::Local(*local), *span);
                Operand::Copy(*local)
            }
            HirExpr::Global(def, ty, span) => {
                self.note_read(ReadTarget::Global(*def), *span);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::GlobalLoad {
                        def: *def,
                        ty,
                        by_move: false,
                    },
                )
            }
            HirExpr::Static(def, ty, span) => {
                self.note_read(ReadTarget::Static(*def), *span);
                let id = self.static_id(*def, *ty);
                let ty = id.ty;
                self.assign_temp(ty, Rvalue::StaticLoad { id, by_move: false })
            }
            HirExpr::Field { .. } => self.lower_expr(root),
            _ => return false,
        };

        // 2. Evaluate the index chain once, in source order.
        let index_ops: Vec<Operand> = indices.iter().map(|e| self.lower_expr(e)).collect();

        // 3. Read each element into a temporary, outermost first, before the
        //    value is evaluated (the base is read before the RHS in source order).
        let mut containers = vec![root_val.clone()];
        for (k, &node) in nodes.iter().enumerate() {
            let HirExpr::Index { ty, .. } = node else {
                return false;
            };
            let ty = self.subst_ty(*ty);
            containers.push(self.assign_temp(
                ty,
                Rvalue::Index(containers[k].clone(), index_ops[k].clone(), ty),
            ));
        }

        // 4. The value, then the innermost element store and the write-backs
        //    outward — each is the same bounds-checked `IndexSet`.
        let v = self.lower_element_value(value, false);
        self.assign_temp(
            unit_ty,
            Rvalue::IndexSet {
                base: containers[containers.len() - 1].clone(),
                index: index_ops[index_ops.len() - 1].clone(),
                value: v,
                unchecked: false,
            },
        );
        for k in (0..nodes.len()).rev() {
            self.assign_temp(
                unit_ty,
                Rvalue::IndexSet {
                    base: containers[k].clone(),
                    index: index_ops[k].clone(),
                    value: containers[k + 1].clone(),
                    unchecked: false,
                },
            );
        }

        // 5. Write the updated root back to its storage. A local was mutated in
        //    place by the outermost `IndexSet`, so it needs no write-back.
        match root {
            HirExpr::Local(..) => {}
            HirExpr::Global(def, _, _) => self.push(Stmt::GlobalStore {
                def: *def,
                value: root_val,
            }),
            HirExpr::Static(def, ty, _) => {
                let id = self.static_id(*def, *ty);
                self.push(Stmt::StaticStore {
                    id,
                    value: root_val,
                });
            }
            HirExpr::Field {
                base: parent,
                field,
                ..
            } => {
                if let HirExpr::Local(base_local, _, span) = parent.as_ref() {
                    self.note_read(ReadTarget::Local(*base_local), *span);
                    self.push(Stmt::StoreField {
                        base: *base_local,
                        field: *field,
                        value: root_val,
                    });
                } else if !self.store_through_storage(parent, *field, None, |_| root_val.clone()) {
                    return false;
                }
            }
            _ => return false,
        }
        true
    }

    // -- statements --------------------------------------------------------

    fn lower_stmts(&mut self, stmts: &[HirStmt]) {
        self.push_scope();
        self.lower_stmts_in_scope(stmts);
        self.end_scope_normally();
    }

    /// Lowers a statement list whose scope is already open (the caller pushed it and ends it
    /// with [`end_scope_normally`]), so a value that follows the list can use its locals.
    fn lower_stmts_in_scope(&mut self, stmts: &[HirStmt]) {
        for stmt in stmts {
            if self.finished {
                let block = self.new_block();
                self.switch_to(block);
            }
            self.lower_stmt(stmt);
        }
    }

    fn push_scope(&mut self) {
        self.scopes.push(Vec::new());
        self.scope_ids.push(self.next_scope_id);
        self.next_scope_id += 1;
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
        self.scope_ids.pop();
    }

    /// The normal exit of the innermost scope: its locals end here, unless an early exit on
    /// this path already ended them. Pops the scope.
    fn end_scope_normally(&mut self) {
        if !self.finished {
            self.end_scopes_from(self.scopes.len() - 1);
        }
        self.pop_scope();
    }

    /// Emits `ScopeEnd` for every local of the scopes from depth `from` outward, innermost
    /// first. An early exit calls this with the depth it leaves; a normal end with its own.
    fn end_scopes_from(&mut self, from: usize) {
        let joins: Vec<_> = self
            .async_scopes
            .iter()
            .rev()
            .filter(|(depth, _)| *depth >= from)
            .map(|(_, scope)| *scope)
            .collect();
        for scope in joins {
            self.push(Stmt::AsyncScopeExit(Operand::Copy(scope)));
        }
        let pending = self.pending_lets.clone();
        // Reverse declaration order. A compiler temporary is created *before* the
        // user binding its initializer feeds, so push order is not declaration
        // order once temporaries are scope locals (A16-14); `LocalId` is the
        // declaration order, and `verify_drop_order` checks it.
        let mut locals: Vec<LocalId> = self.scopes[from..]
            .iter()
            .rev()
            .flat_map(|scope| scope.iter().copied())
            .filter(|local| !pending.contains(local))
            .collect();
        locals.sort_unstable_by(|a, b| b.cmp(a));
        for local in locals {
            self.push(Stmt::ScopeEnd(local));
        }
    }

    /// Emits `RegionExit` for every `region {}` entered at or inside scope depth `from`,
    /// innermost first (Phase 21 §5.4). An early exit (`return`/`break`/`continue`) leaves the
    /// regions it crosses, so the arena is freed on that path too and the region stack stays
    /// balanced with the `RegionEnter`s it passes. Emitted after the scopes' `ScopeEnd`s, so a
    /// region local's drop runs before its arena is freed.
    fn exit_regions_from(&mut self, from: usize) {
        let count = self
            .region_depths
            .iter()
            .filter(|&&depth| depth >= from)
            .count();
        for _ in 0..count {
            self.push(Stmt::RegionExit);
        }
    }

    /// Emits `ParallelExit` for every `parallel {}` entered at or inside scope depth `from`,
    /// innermost first (Phase 47 §5/§6). An early exit (`return`/`break`/`continue`) leaves the
    /// regions it crosses, so the runtime frame is popped on that path too and the stack stays
    /// balanced with the `ParallelEnter`s it passes. The parallel frame stack is independent of
    /// the arena region stack, so the relative order of the two exits does not matter; emitted
    /// after the scopes' `ScopeEnd`s, like `exit_regions_from`.
    fn exit_parallels_from(&mut self, from: usize) {
        let count = self
            .parallel_depths
            .iter()
            .filter(|&&depth| depth >= from)
            .count();
        for _ in 0..count {
            self.push(Stmt::ParallelExit);
        }
    }

    fn lower_stmt(&mut self, stmt: &HirStmt) {
        diag::cancel::checkpoint();
        // Rev 72: remember where this statement starts, collect the first source
        // span lowering meets, and insert a `Loc` marker there afterwards.
        let outer_span = self.stmt_first_span.take();
        let start_block = self.current;
        let start_position = self.blocks[self.current as usize].stmts.len();
        if let HirStmt::Let { local, .. } = stmt {
            if let Some(decl) = self.locals.iter().find(|l| l.id == *local) {
                if !decl.name.starts_with('$') {
                    let span = decl.span;
                    self.note_stmt_span(span);
                }
            }
        }
        self.lower_stmt_marked(stmt);
        if let Some(span) = self.stmt_first_span.take() {
            let scopes = self.scope_ids.clone();
            self.insert_loc(start_block, start_position, span, scopes);
        }
        self.stmt_first_span = outer_span;
    }

    fn lower_stmt_marked(&mut self, stmt: &HirStmt) {
        let depth = self.pending_lets.len();
        if let HirStmt::Let { local, .. } = stmt {
            self.pending_lets.push(*local);
        }
        self.lower_stmt_body(stmt);
        self.pending_lets.truncate(depth);
        // The local is declared once its `let` is lowered: from here it ends with its scope.
        // A compiler temporary (`$tmp`) that owns a droppable value is a scope-local of the
        // innermost block too (Phase 16 rev 15, §5.1): the `match`/`if let` wrappers and a
        // loop operand only scope their temporaries if the temporary itself ends there.
        if let HirStmt::Let { local, .. } = stmt {
            let decl = self.locals.iter().find(|l| l.id == *local);
            let temp = decl.is_some_and(|l| l.name.starts_with('$'));
            let droppable = decl.is_some_and(|l| {
                ty::needs_drop_of(self.cx, self.tables, self.struct_instances, l.ty)
            });
            if !temp || droppable {
                if let Some(scope) = self.scopes.last_mut() {
                    scope.push(*local);
                }
                if let Some(id) = self.scope_ids.last().copied() {
                    if let Some(decl) = self.locals.get_mut(*local as usize) {
                        decl.scope = id;
                    }
                }
            }
        }
    }

    /// Phase 41 rev 13 (BLK-3 slice 1): the MIR type of a call's result. A callee
    /// that returns a place (`-> write T`, plain `T`) produces a `Ptr<T>`; every
    /// other call keeps its HIR type. The decision is `ty::tables::returns_place`,
    /// the same one the body's return type, the LLVM signature and the interface
    /// slot read.
    fn output_storage_ty(&mut self, output: ty::TaskOutput) -> TyId {
        if output.is_place(self.cx) {
            self.cx.mk(TyKind::Ptr(output.ty))
        } else {
            output.ty
        }
    }

    fn call_result_ty(&mut self, def: DefId, ty: TyId) -> TyId {
        let output = ty::call_output_info(self.cx, self.tables, def, ty);
        self.output_storage_ty(output)
    }

    /// Phase 41 rev 16 (A41-09): a call whose result is declared as a view of its
    /// receiver - a `read`/`write` result, a `Slice<T>`, or a `Copyable` iterator or
    /// aggregate that carries a pointer (`Array.slice`/`iter`/`get`).
    fn declared_view_call(&self, def: DefId, ty: TyId) -> bool {
        let output = ty::call_output_info(self.cx, self.tables, def, ty);
        let propagated_borrow = ty::output_info(self.cx, ty).access.is_some()
            && !(ty::type_copyable_of(self.cx, self.tables, self.struct_instances, output.ty)
                && ty::meta::pointer_free_of(
                    self.cx,
                    self.tables,
                    self.struct_instances,
                    output.ty,
                ));
        output.is_place(self.cx)
            || propagated_borrow
            || ty::meta::returns_receiver_view(self.cx, self.tables, self.struct_instances, def, ty)
    }

    /// Registers the library-view loan of a `let` binding whose initializer is a
    /// declared-view call: the result borrows the call's first argument (the receiver)
    /// for as long as the binding is live, with the receiver's access permission.
    fn register_declared_view_loan(&mut self, local: LocalId, init: &HirExpr, span: span::Span) {
        if self.suppress_view_loan {
            return;
        }
        if let HirExpr::TryElse { value, .. } = init {
            let ty = self.subst_ty(hir::expr_type(init));
            let aliases =
                !ty::meta::type_copyable_of(self.cx, self.tables, self.struct_instances, ty)
                    || !ty::meta::pointer_free_of(self.cx, self.tables, self.struct_instances, ty);
            if aliases && self.is_borrowed_try_source(value) {
                if let Some((mut base, mut path)) =
                    access_base(value).or_else(|| self.indexed_access_base(value))
                {
                    let kind = self.access_kind(base);
                    while let Some((parent, parent_path)) = self.local_bases.get(&base) {
                        let mut full = parent_path.clone();
                        full.extend(path);
                        path = full;
                        base = *parent;
                    }
                    self.register_loan(local, base, path, kind, span);
                    return;
                }
            }
            self.register_declared_view_loan(local, value, span);
            return;
        }
        let HirExpr::Call {
            callee, args, ty, ..
        } = init
        else {
            return;
        };
        // Phase 41 §4.1: the declaration decides. A dynamically dispatched call
        // of a view-returning slot carries the same loan a static call to the
        // concrete method does (the slot is what the contract declares).
        let (def, ty) = match callee {
            Callee::Direct { def, .. } => (*def, *ty),
            Callee::Interface { slot, .. } | Callee::Virtual { slot, .. } => {
                let interface = matches!(callee, Callee::Interface { .. });
                let recv_ty = args
                    .first()
                    .map(|a| self.subst_ty(hir::expr_type(a)))
                    .unwrap_or(TyId(0));
                let Some(def) =
                    ty::tables::dynamic_method_def(self.cx, self.tables, recv_ty, *slot, interface)
                else {
                    return;
                };
                (def, self.subst_ty(*ty))
            }
            _ => return,
        };
        if self.tables.async_outputs.contains_key(&def) {
            let accesses = self.param_access.get(&def).cloned().unwrap_or_default();
            for (arg, access) in args.iter().zip(accesses) {
                let arg_ty = self.subst_ty(hir::expr_type(arg));
                if access == HirAccess::Write
                    || (access == HirAccess::Read
                        && !ty::meta::type_copyable_of(
                            self.cx,
                            self.tables,
                            self.struct_instances,
                            arg_ty,
                        ))
                {
                    if let Some((base, path)) = access_base(arg) {
                        self.register_loan(local, base, path, access, span);
                    }
                }
            }
            return;
        }
        if !self.declared_view_call(def, ty) {
            return;
        }
        let Some((base, path)) = args.first().and_then(access_base) else {
            return;
        };
        let kind = self
            .param_access
            .get(&def)
            .and_then(|params| params.first().copied())
            .or_else(|| {
                self.tables
                    .method_recv_access
                    .get(&def)
                    .copied()
                    .flatten()
                    .map(hir_access_of)
            })
            .unwrap_or(HirAccess::Read);
        self.register_loan(local, base, path, kind, span);
    }

    fn lower_stmt_body(&mut self, stmt: &HirStmt) {
        match stmt {
            HirStmt::Let { local, init } => {
                // Phase 41 rev 13 (BLK-3 slice 1): `let write v = place(p)` binds
                // the **place**. The local holds the pointer (an `indirect` local in
                // both backends, like `GlobalAddr`/`EnvAddr`), so reads and stores
                // through `v` reach the pointee; the binding owns nothing and is
                // never dropped. The loan (`register_access`) is a later step.
                // Phase 24 rev 27 (BLK-3 slice 2): the iterator `coll.iter_mut()` returns points
                // into `coll`, so the local that holds it keeps a write loan on the call's
                // receiver for as long as it is live - the whole `for write` loop.
                if let Some(HirExpr::Loaned { value, .. }) = init {
                    let owner = match &**value {
                        HirExpr::Call { args, .. } => args.first().and_then(access_base),
                        _ => None,
                    };
                    let suppress = self.suppress_view_loan;
                    self.suppress_view_loan = true;
                    self.lower_stmt_body(&HirStmt::Let {
                        local: *local,
                        init: Some((**value).clone()),
                    });
                    self.suppress_view_loan = suppress;
                    if let Some((base, path)) = owner {
                        let span = self
                            .locals
                            .iter()
                            .find(|l| l.id == *local)
                            .map(|l| l.span)
                            .unwrap_or_else(dummy_span);
                        self.register_loan(*local, base, path, HirAccess::Write, span);
                    }
                    return;
                }
                if let Some(HirExpr::Place { value, ty }) = init {
                    // The loan: a place that came from a **call** borrows the
                    // call's receiver (`u` in `u.deref_write()`) for as long as the
                    // place is live, so a second `write` on `u`, a read of `u` or a
                    // move of `u` while `v` is used is a conflict (E1101/E1102) -
                    // the access analysis derives the end from `v`'s last use. An
                    // inline `place(p)` has no tracked owner and registers nothing.
                    // Phase 41 rev 15 (BLK-3 slice 3): a callee whose receiver access names a
                    // field path (`write self.velocity`) borrows that path only, so two
                    // accessors of one owner with disjoint paths do not conflict.
                    let owner = match &**value {
                        HirExpr::Call { callee, args, .. } => {
                            args.first().and_then(access_base).map(|(base, mut path)| {
                                if let Callee::Direct { def, .. } = callee {
                                    if let Some(extra) = self.tables.receiver_paths.get(def) {
                                        path.extend(extra.iter().copied());
                                    }
                                }
                                (base, path)
                            })
                        }
                        _ => None,
                    };
                    let ptr = self.lower_expr(value);
                    let pointee = self.subst_ty(*ty);
                    self.push(Stmt::Assign(
                        *local,
                        Rvalue::PlaceFromPtr { ptr, ty: pointee },
                    ));
                    self.place_locals.insert(*local);
                    if let Some((base, path)) = owner {
                        let span = self
                            .locals
                            .iter()
                            .find(|l| l.id == *local)
                            .map(|l| l.span)
                            .unwrap_or_else(dummy_span);
                        self.local_bases.insert(*local, (base, path.clone()));
                        self.register_access(*local, base, path, HirAccess::Write, span, None);
                    }
                    return;
                }
                let access = self.access_kind(*local);
                let span = self
                    .locals
                    .iter()
                    .find(|l| l.id == *local)
                    .map(|l| l.span)
                    .unwrap_or_else(dummy_span);
                if let Some(init) = init {
                    if matches!(access, HirAccess::Read | HirAccess::Write) {
                        if self.bind_pattern_place(*local, init, access, span) {
                            return;
                        }
                        // Program storage (Phase 45 increment 10, E4506): a
                        // bare global or local-`static` path registers an
                        // access whose place is the storage itself; the
                        // binding still receives the loaded snapshot (the
                        // region is pure semantics, Phase 11 §5.6). The
                        // defining load precedes the region, so it never
                        // conflicts with itself.
                        if let Some(target) = storage_access_target(init) {
                            let operand = self.lower_operand(init, false);
                            let base = match operand {
                                Operand::Copy(base) => base,
                                other => {
                                    // Defensive: a bare storage path always
                                    // lowers to a fresh copy temp.
                                    self.push(Stmt::Assign(*local, Rvalue::Use(other)));
                                    return;
                                }
                            };
                            self.register_access(
                                *local,
                                base,
                                Vec::new(),
                                access,
                                span,
                                Some(target),
                            );
                            self.push(Stmt::Assign(
                                *local,
                                Rvalue::AccessRef {
                                    by_ref: access == HirAccess::Write,
                                    base: Operand::Copy(base),
                                    path: Vec::new(),
                                    kind: access,
                                },
                            ));
                            return;
                        }
                        if let Some((base, path)) = access_base(init) {
                            // A bare-local binding whose declared type coerces
                            // the source value (Phase 27 rev 4 interface fat
                            // pointer, `T` -> `T?`) cannot alias the source
                            // place in situ: representations differ. Route
                            // through the single coercion point into a temp
                            // and reference the temp. When the coercion is the
                            // identity the temp is the source itself and the
                            // existing in-place alias below is preserved.
                            if path.is_empty() {
                                let target = self.local_ty.get(local).copied().unwrap_or(TyId(0));
                                if let Operand::Copy(temp) =
                                    self.coerce(Operand::Copy(base), target)
                                {
                                    if temp != base {
                                        self.local_bases.insert(*local, (temp, Vec::new()));
                                        self.register_access(
                                            *local,
                                            temp,
                                            Vec::new(),
                                            access,
                                            span,
                                            None,
                                        );
                                        self.note_read(ReadTarget::Local(base), span);
                                        self.push(Stmt::Assign(
                                            *local,
                                            Rvalue::AccessRef {
                                                by_ref: access == HirAccess::Write,
                                                base: Operand::Copy(temp),
                                                path: Vec::new(),
                                                kind: access,
                                            },
                                        ));
                                        return;
                                    }
                                }
                            }
                            // The permission stays Read, but copying a payload
                            // here would detach a later write reborrow from Drop.
                            let payload_alias = access == HirAccess::Read
                                && self.payload_owners.contains_key(&base)
                                && self.local_ty.get(local).copied().is_some_and(|ty| {
                                    ty::needs_drop_of(
                                        self.cx,
                                        self.tables,
                                        self.struct_instances,
                                        ty,
                                    ) && !self.projection_retypes(init, ty)
                                });
                            // Projected sources (Phase 51 §7.3 residual): a
                            // `read` binding of `h.field` whose declared type
                            // coerces the field value (Phase 27 rev 4
                            // interface fat pointer, `T` -> `T?`) reads through
                            // the single coercion point into a temp exactly
                            // like the bare-local fix above — no write-back is
                            // owed, so dispatch goes through the itable.
                            // Identity projections keep the in-place alias
                            // below.
                            if !path.is_empty()
                                && matches!(access, HirAccess::Read)
                                && !payload_alias
                            {
                                let target = self.local_ty.get(local).copied().unwrap_or(TyId(0));
                                let value = self.lower_operand(init, false);
                                let coerced = self.coerce(value.clone(), target);
                                let wrapped = match (&value, &coerced) {
                                    (Operand::Copy(before), Operand::Copy(after)) => {
                                        before != after
                                    }
                                    (_, Operand::Copy(_)) => true,
                                    _ => false,
                                };
                                if wrapped {
                                    if let Operand::Copy(temp) = coerced {
                                        self.local_bases.insert(*local, (temp, Vec::new()));
                                        self.register_access(
                                            *local,
                                            temp,
                                            Vec::new(),
                                            access,
                                            span,
                                            None,
                                        );
                                        self.note_read(ReadTarget::Local(base), span);
                                        self.push(Stmt::Assign(
                                            *local,
                                            Rvalue::AccessRef {
                                                by_ref: access == HirAccess::Write,
                                                base: Operand::Copy(temp),
                                                path: Vec::new(),
                                                kind: access,
                                            },
                                        ));
                                        return;
                                    }
                                }
                                if ty::needs_drop_of(
                                    self.cx,
                                    self.tables,
                                    self.struct_instances,
                                    target,
                                ) {
                                    let typed = access_typed_path(init)
                                        .into_iter()
                                        .map(|(field, ty)| (field, self.subst_ty(ty)))
                                        .collect();
                                    self.read_projections.insert(*local, typed);
                                }
                                self.local_bases.insert(*local, (base, path.clone()));
                                self.register_access(*local, base, path, access, span, None);
                                self.note_read(ReadTarget::Local(base), span);
                                self.push(Stmt::Assign(
                                    *local,
                                    Rvalue::AccessRef {
                                        by_ref: false,
                                        base: value,
                                        path: Vec::new(),
                                        kind: access,
                                    },
                                ));
                                return;
                            }
                            // A `write` binding of a projected place that would
                            // re-type the value (interface fat pointer, `T` ->
                            // `T?`) is rejected: the write view cannot both hold
                            // the coerced value and store back into the concrete
                            // place (E0301, the binding-formation mismatch code
                            // already covering this path). Identity projections
                            // keep the in-place alias below.
                            if !path.is_empty() && matches!(access, HirAccess::Write) {
                                let target = self.local_ty.get(local).copied().unwrap_or(TyId(0));
                                if self.projection_retypes(init, target) {
                                    self.errors.push(
                                        diag::Diagnostic::error(
                                            "E0301",
                                            "a `write` binding cannot re-type a projected place: \
                                             the coerced value cannot store back into the \
                                             concrete field",
                                        )
                                        .with_primary(
                                            span,
                                            "declare the binding with the projected type, \
                                             or bind the value by copy",
                                        ),
                                    );
                                    return;
                                }
                            }
                            let by_ref = access == HirAccess::Write || payload_alias;
                            let typed_path = if by_ref {
                                access_typed_path(init)
                                    .into_iter()
                                    .map(|(field, ty)| (field, self.subst_ty(ty)))
                                    .collect()
                            } else {
                                Vec::new()
                            };
                            self.local_bases.insert(*local, (base, path.clone()));
                            self.register_access(*local, base, path, access, span, None);
                            self.note_read(ReadTarget::Local(base), span);
                            self.push(Stmt::Assign(
                                *local,
                                Rvalue::AccessRef {
                                    by_ref,
                                    base: Operand::Copy(base),
                                    path: typed_path,
                                    kind: access,
                                },
                            ));
                            return;
                        }
                        // Phase 12 §5.5 (conservative per-element access): a
                        // `read` binding of an indexed element (`let read r =
                        // xs[i]`) reads the element place, but a dynamic index
                        // is not statically distinguishable, so the access is
                        // conservatively over the base (whole base at the
                        // enclosing field path). The binding stays a by-value
                        // copy — the element is read by value — so it is not an
                        // alias (`local_bases`) and owes no store-back.
                        if matches!(access, HirAccess::Read) {
                            if let Some((base, path)) = self.indexed_access_base(init) {
                                let value = self.lower_operand(init, false);
                                let target = self.local_ty.get(local).copied().unwrap_or(TyId(0));
                                let value = self.coerce(value, target);
                                self.register_access(
                                    *local,
                                    base,
                                    path,
                                    HirAccess::Read,
                                    span,
                                    None,
                                );
                                self.push(Stmt::Assign(*local, Rvalue::Use(value)));
                                return;
                            }
                        }
                    }
                    // Partial field move (Phase 28 I2): `let move f = obj.f`
                    // where `f` is a non-`Copy` field of an owned local struct.
                    if matches!(access, HirAccess::Move) {
                        if let Some(value) = self.try_field_move(init) {
                            let target = self.local_ty.get(local).copied().unwrap_or(TyId(0));
                            let value = self.coerce(value, target);
                            self.push(Stmt::Assign(*local, Rvalue::Use(value)));
                            return;
                        }
                        // Pattern-level payload move (Phase 28 I7): a `move`
                        // binding of a payload of an owned local enum/`Result`/
                        // `Optional` scrutinee (`.Variant(move x)`, `Ok(move x)`,
                        // `if (let move x = e)`, …).
                        if let Some(value) = self.try_payload_move(init) {
                            let target = self.local_ty.get(local).copied().unwrap_or(TyId(0));
                            let value = self.coerce(value, target);
                            self.push(Stmt::Assign(*local, Rvalue::Use(value)));
                            return;
                        }
                        // Element partial move (Phase 54 §2.7 item 2):
                        // `let move s = a[K]` for a compile-time `K`.
                        if let Some(value) = self.try_index_move(init) {
                            let target = self.local_ty.get(local).copied().unwrap_or(TyId(0));
                            let value = self.coerce(value, target);
                            self.push(Stmt::Assign(*local, Rvalue::Use(value)));
                            return;
                        }
                        // A whole-value pattern `move` binding (`move x` over an
                        // enum without an extraction target) reads the scrutinee
                        // through an access-read temp; move the owned base so the
                        // source is marked `Moved` rather than copying the temp.
                        if let HirExpr::Local(tmp, _, _) = init {
                            if let Some((base, path)) = self.local_bases.get(tmp).cloned() {
                                if path.is_empty()
                                    && matches!(
                                        self.access_kind(base),
                                        HirAccess::Owned | HirAccess::Move
                                    )
                                {
                                    self.note_read(ReadTarget::Local(base), span);
                                    self.push(Stmt::Assign(
                                        *local,
                                        Rvalue::Use(Operand::Move(base)),
                                    ));
                                    return;
                                }
                            }
                        }
                    }
                    let consume = matches!(access, HirAccess::Move | HirAccess::Owned);
                    // A `move` binding of a projection already went through the
                    // dedicated partial-move paths above. If one of them
                    // declined, it either reported the E2509/E0012 boundary or
                    // the projection is a `Copy`; lower it as a copy for
                    // recovery instead of letting `lower_operand` retry the
                    // value-position move (which would report a second time).
                    let attempted_projection = matches!(access, HirAccess::Move)
                        && matches!(
                            init,
                            HirExpr::Field { .. }
                                | HirExpr::TupleField { .. }
                                | HirExpr::Index { .. }
                                | HirExpr::Payload { .. }
                        );
                    let value = if attempted_projection {
                        self.refuse_borrowed_place(init);
                        self.lower_consumed_rvalue(init)
                    } else {
                        self.lower_operand(init, consume)
                    };
                    let target = self.local_ty.get(local).copied().unwrap_or(TyId(0));
                    let value = self.coerce(value, target);
                    self.push(Stmt::Assign(*local, Rvalue::Use(value)));
                    self.register_declared_view_loan(*local, init, span);
                }
            }
            HirStmt::Assign { target, value } => {
                match target {
                    HirExpr::Local(local, _, _) => {
                        let value = self.lower_operand(value, true);
                        let target = self.local_ty.get(local).copied().unwrap_or(TyId(0));
                        let value = self.coerce(value, target);
                        self.drop_replaced_view_param(*local, target);
                        // BLK-3 slice 1: a place owns nothing, so `v = value` replaces
                        // the **pointee**; the owner that allocated it would never
                        // destroy the overwritten value. Load it through the place and
                        // drop it immediately before the store (the field-store rule).
                        if self.place_locals.contains(local) {
                            self.touch_place(*local, target);
                        }
                        self.push(Stmt::Assign(*local, Rvalue::Use(value)));
                    }
                    HirExpr::Field {
                        base, field, ty, ..
                    } => {
                        if let HirExpr::Local(base_local, _, span) = base.as_ref() {
                            self.note_read(ReadTarget::Local(*base_local), *span);
                            let value = self.lower_operand(value, true);
                            let field_ty = self.subst_ty(*ty);
                            let value = self.coerce(value, field_ty);
                            self.drop_replaced(
                                field_ty,
                                Rvalue::Field(Operand::Copy(*base_local), *field, field_ty),
                            );
                            self.push(Stmt::StoreField {
                                base: *base_local,
                                field: *field,
                                value,
                            });
                        } else if !self.store_field_through_storage(base, *field, value, *ty) {
                            {
                                let span = Self::move_expr_span(target);
                                self.unlowered_store("a field store through this base", span);
                            }
                        }
                    }
                    HirExpr::Global(def, ty, _) => {
                        let value = self.lower_operand(value, true);
                        let target = self.subst_ty(*ty);
                        let value = self.coerce(value, target);
                        self.drop_replaced(
                            target,
                            Rvalue::GlobalLoad {
                                def: *def,
                                ty: target,
                                by_move: false,
                            },
                        );
                        self.push(Stmt::GlobalStore { def: *def, value });
                    }
                    HirExpr::Static(def, ty, _) => {
                        let id = self.static_id(*def, *ty);
                        let target = id.ty;
                        let value = self.lower_operand(value, true);
                        let value = self.coerce(value, target);
                        self.push(Stmt::StaticStore { id, value });
                    }
                    HirExpr::TupleField {
                        value: base,
                        index,
                        ty,
                        ..
                    } => {
                        // Phase 30/06: `t.0 = v` on a local tuple.
                        if let HirExpr::Local(base_local, _, span) = base.as_ref() {
                            self.note_read(ReadTarget::Local(*base_local), *span);
                            let value = self.lower_operand(value, true);
                            let elem_ty = self.subst_ty(*ty);
                            self.drop_replaced(
                                elem_ty,
                                Rvalue::TupleField {
                                    value: Operand::Copy(*base_local),
                                    index: *index,
                                    ty: elem_ty,
                                },
                            );
                            self.push(Stmt::StoreTupleField {
                                base: *base_local,
                                index: *index,
                                value,
                            });
                        } else {
                            self.lower_expr(value);
                            {
                                let span = Self::move_expr_span(target);
                                self.unlowered_store(
                                    "a tuple-element store through this base",
                                    span,
                                );
                            }
                        }
                    }
                    HirExpr::Index { .. } => {
                        // Indexed stores are not yet represented in MIR: refuse, never drop the store.
                        self.lower_expr(value);
                        {
                            let span = Self::move_expr_span(target);
                            self.unlowered_store("an indexed store statement", span);
                        }
                    }
                    _ => {
                        let span = Self::move_expr_span(target);
                        self.unlowered_store("this assignment target", span)
                    }
                }
            }
            HirStmt::Expr(expr) => {
                self.lower_expr(expr);
            }
            HirStmt::If { cond, then, els } => {
                let cond = self.lower_expr(cond);
                let then_block = self.new_block();
                let else_block = self.new_block();
                let join_block = self.new_block();
                self.set_term(Terminator::Branch {
                    cond,
                    then_block,
                    else_block,
                });
                self.switch_to(then_block);
                self.lower_stmts(then);
                let mut falls_through = false;
                if !self.finished {
                    self.set_term(Terminator::Goto(join_block));
                    falls_through = true;
                }
                self.switch_to(else_block);
                self.lower_stmts(els);
                if !self.finished {
                    self.set_term(Terminator::Goto(join_block));
                    falls_through = true;
                }
                self.switch_to(join_block);
                if !falls_through {
                    self.finished = true;
                }
            }
            HirStmt::Loop { body, .. } => {
                let header = self.new_block();
                let body_block = self.new_block();
                let exit = self.new_block();
                self.set_term(Terminator::Goto(header));
                self.switch_to(header);
                self.set_term(Terminator::Goto(body_block));
                self.loops.push((exit, header));
                self.loop_depths.push(self.scopes.len());
                self.switch_to(body_block);
                self.lower_stmts(body);
                if !self.finished {
                    self.set_term(Terminator::Goto(header));
                }
                self.loops.pop();
                self.loop_depths.pop();
                self.switch_to(exit);
            }
            HirStmt::Block(body) => {
                // Its own scope: the expansion's locals end (and drop) here.
                self.lower_stmts(body);
            }
            HirStmt::Region { body, .. } => {
                self.push(Stmt::RegionEnter);
                self.region_depths.push(self.scopes.len());
                self.lower_stmts(body);
                self.region_depths.pop();
                // An early exit inside the body already emitted its `RegionExit`
                // (`exit_regions_from`); only the normal fall-through needs one here.
                if !self.finished {
                    self.push(Stmt::RegionExit);
                }
            }
            // Phase 47 §24: the region's phase boundary. A misplaced `join;` is
            // already E4708 in the checker, and the marker is inert outside a
            // region walk.
            HirStmt::Join => self.push(Stmt::ParallelPhase),
            // Phase 47 §4: the structured async scope lowers to its body — v1's serial
            // schedule joins at the closing brace, which is the scope's own invariant.
            HirStmt::Concurrent { body } => {
                self.push_scope();
                let handle_ty = self.cx.usize_id();
                let handle = self.assign_temp(handle_ty, Rvalue::AsyncScopeEnter);
                let Operand::Copy(handle) = handle else {
                    unreachable!("scope handle temp")
                };
                self.async_scopes.push((self.scopes.len() - 1, handle));
                self.lower_stmts_in_scope(body);
                self.end_scope_normally();
                self.async_scopes.pop();
            }
            // Phase 47 §4.1: the resolved spawn keeps its kind as a marker and runs its
            // work inline.
            HirStmt::Spawn { body, kind } => {
                if *kind == ast::SpawnKind::Async && matches!(body.as_slice(), [HirStmt::Expr(_)]) {
                    let HirStmt::Expr(expr) = &body[0] else {
                        unreachable!()
                    };
                    let task = if let HirExpr::Call {
                        callee: Callee::Indirect(closure),
                        args,
                        ty,
                        ..
                    } = expr
                    {
                        if matches!(closure.as_ref(), HirExpr::Closure { .. }) && args.is_empty() {
                            let callee = self.lower_expr(closure);
                            let callee = match callee {
                                Operand::Copy(l) | Operand::Move(l) => Operand::Move(l),
                                other => other,
                            };
                            let ty = self.subst_ty(*ty);
                            self.assign_temp(
                                ty,
                                Rvalue::CallClosure {
                                    callee,
                                    args: Vec::new(),
                                    ty,
                                },
                            )
                        } else {
                            self.lower_expr(expr)
                        }
                    } else {
                        self.lower_expr(expr)
                    };
                    if ty::task_output(self.cx, self.tables, self.operand_ty(&task)).is_some() {
                        let task = match task {
                            Operand::Copy(l) | Operand::Move(l) => Operand::Move(l),
                            other => other,
                        };
                        self.push(Stmt::AsyncSpawn(task));
                        self.register_spawn_loans(expr);
                    }
                } else {
                    self.push(Stmt::Spawn { kind: *kind });
                    self.lower_stmts(body);
                }
            }
            // Phase 47 §5: the sequential schedule — the region's statements
            // in source order, bracketed by the markers that keep the region
            // visible to the DAG analysis.
            HirStmt::Parallel {
                body,
                iteration,
                request,
                one_node,
                locals: _,
            } => {
                self.push(Stmt::ParallelEnter {
                    iteration: *iteration,
                    request: *request,
                });
                // The region is open for the body's statements: an early exit from
                // inside emits its own `ParallelExit` (`exit_parallels_from`).
                self.parallel_depths.push(self.scopes.len());
                // Canonical node identity (Phase 47 §3/§9): each region
                // statement is one DAG node, numbered in source order. The
                // markers carry no runtime work yet, and the sequential
                // schedule below is the canonical serial interpretation the
                // DAG's edges must preserve.
                // A `join;` is not a node of the region: it is what orders the
                // nodes on either side of it (design §24), so it takes a phase
                // marker instead and the node ids stay dense over the real nodes.
                // A pooled body (`one_node`) is *one* source statement the
                // lowering expanded into a sequence, so the region keeps that
                // source's node shape: one node, no phase marker.
                if *one_node {
                    self.push(Stmt::ParallelNode { canonical_id: 0 });
                    for node in body {
                        self.lower_stmt(node);
                    }
                } else {
                    let mut canonical_id: u32 = 0;
                    for node in body {
                        if matches!(node, HirStmt::Join) {
                            self.push(Stmt::ParallelPhase);
                            continue;
                        }
                        self.push(Stmt::ParallelNode { canonical_id });
                        canonical_id += 1;
                        self.lower_stmt(node);
                    }
                }
                self.parallel_depths.pop();
                // An early exit inside the body already emitted its `ParallelExit`
                // (`exit_parallels_from`); only the normal fall-through needs one here.
                if !self.finished {
                    self.push(Stmt::ParallelExit);
                }
            }
            HirStmt::ForTypePack {
                pack_param,
                var_def,
                body,
                span,
            } => {
                let pack_ty = self.subst_ty(*pack_param);
                // Phase 35 §7 (**E3504**): the domain must be a **pack** at
                // monomorphization. An empty pack *is* a pack — it unfolds zero
                // times legitimately; anything else is outside the supported
                // domain and used to unfold zero times **silently**, dropping the
                // whole body.
                let elems = match self.cx.kind(self.cx.resolve(pack_ty)).clone() {
                    TyKind::Tuple(elems) => elems,
                    _ => {
                        self.errors.push(
                            diag::Diagnostic::error(
                                "E3504",
                                "structural expression outside the supported domain",
                            )
                            .with_primary(*span, "the `for type` domain is not a type pack"),
                        );
                        Vec::new()
                    }
                };
                let saved = self.subst.get(var_def).copied();
                let mut first = true;
                for (idx, elem) in elems.into_iter().enumerate() {
                    self.begin_expansion(first);
                    first = false;
                    self.loop_index.insert(*var_def, idx as i64);
                    let access = match self.cx.kind(self.cx.resolve(elem)).clone() {
                        TyKind::PackElement(_, code) => code,
                        _ => 0,
                    };
                    self.subst.insert(*var_def, elem);
                    self.current_pack_access.push(access);
                    self.lower_stmts(body);
                    self.current_pack_access.pop();
                }
                match saved {
                    Some(value) => {
                        self.subst.insert(*var_def, value);
                    }
                    None => {
                        self.subst.remove(var_def);
                    }
                }
            }
            HirStmt::When { arms, else_block } => {
                // Structural selection: decide each arm's predicate against the
                // current substitution (Phase 42, Layer A).
                let mut chosen = None;
                for (pred, body) in arms {
                    if self.eval_hir_predicate(pred) == Some(true) {
                        chosen = Some(body);
                        break;
                    }
                }
                match chosen {
                    Some(body) => self.lower_stmts(body),
                    None => self.lower_stmts(else_block),
                }
            }
            HirStmt::InstanceExpansion {
                instance,
                span,
                body,
            } => {
                // Phase 55 rev 9 (P55-11): one instantiation's expansion of a
                // deferred structural loop. This body is lowered once per
                // instantiation, so exactly one tag matches; the others belong to
                // sibling instantiations and are skipped.
                match self.instance {
                    Some(current) if current == *instance => self.lower_stmts(body),
                    Some(_) => {}
                    None => self.errors.push(
                        Diagnostic::error(
                            "E9002",
                            "a deferred `for field` expansion reached a body without an instantiation",
                        )
                        .with_primary(*span, "internal: missing instantiation"),
                    ),
                }
            }
            HirStmt::ForTypeFields { of, var_def, body } => {
                // Expand over the concrete field types of the substituted type
                // (Phase 42, structural field iteration).
                let of = self.subst_ty(*of);
                let fields = ty::type_fields_of(self.cx, self.tables, self.struct_instances, of);
                let mut first = true;
                for (idx, (_, field_ty)) in fields.into_iter().enumerate() {
                    self.begin_expansion(first);
                    first = false;
                    self.loop_index.insert(*var_def, idx as i64);
                    let field_ty = self.subst_ty(field_ty);
                    let saved = self.subst.get(var_def).copied();
                    self.subst.insert(*var_def, field_ty);
                    self.lower_stmts(body);
                    match saved {
                        Some(value) => {
                            self.subst.insert(*var_def, value);
                        }
                        None => {
                            self.subst.remove(var_def);
                        }
                    }
                }
            }
            HirStmt::ForTypeInterfaces { of, var_def, body } => {
                // Expand over the interfaces implemented by the substituted type
                // (Phase 35, structural interface iteration).
                let of = self.subst_ty(*of);
                let ifaces = ty::type_interfaces_of(self.cx, self.tables, of);
                let mut first = true;
                for (idx, iface_ty) in ifaces.into_iter().enumerate() {
                    self.begin_expansion(first);
                    first = false;
                    self.loop_index.insert(*var_def, idx as i64);
                    let saved = self.subst.get(var_def).copied();
                    self.subst.insert(*var_def, iface_ty);
                    self.lower_stmts(body);
                    match saved {
                        Some(value) => {
                            self.subst.insert(*var_def, value);
                        }
                        None => {
                            self.subst.remove(var_def);
                        }
                    }
                }
            }
            HirStmt::ForTypeGenericArgs { of, var_def, body } => {
                // Expand over the generic arguments of the substituted type
                // (Phase 35, structural generic-argument iteration).
                let of = self.subst_ty(*of);
                let args = ty::type_generic_args_of(self.cx, of);
                let mut first = true;
                for (idx, arg_ty) in args.into_iter().enumerate() {
                    self.begin_expansion(first);
                    first = false;
                    self.loop_index.insert(*var_def, idx as i64);
                    let saved = self.subst.get(var_def).copied();
                    self.subst.insert(*var_def, arg_ty);
                    self.lower_stmts(body);
                    match saved {
                        Some(value) => {
                            self.subst.insert(*var_def, value);
                        }
                        None => {
                            self.subst.remove(var_def);
                        }
                    }
                }
            }
            HirStmt::ForTypeElements { of, var_def, body } => {
                // Expand over the element types of the substituted tuple
                // (Phase 35, structural tuple-element iteration).
                let of = self.subst_ty(*of);
                let elems = ty::type_elements_of(self.cx, of);
                let mut first = true;
                for (idx, elem_ty) in elems.into_iter().enumerate() {
                    self.begin_expansion(first);
                    first = false;
                    self.loop_index.insert(*var_def, idx as i64);
                    let elem_ty = self.subst_ty(elem_ty);
                    let saved = self.subst.get(var_def).copied();
                    self.subst.insert(*var_def, elem_ty);
                    self.lower_stmts(body);
                    match saved {
                        Some(value) => {
                            self.subst.insert(*var_def, value);
                        }
                        None => {
                            self.subst.remove(var_def);
                        }
                    }
                }
            }
            HirStmt::Break => {
                if let Some((exit, _)) = self.loops.last().copied() {
                    let depth = self.loop_depths.last().copied().unwrap_or(0);
                    self.end_scopes_from(depth);
                    self.exit_regions_from(depth);
                    self.exit_parallels_from(depth);
                    self.set_term(Terminator::Goto(exit));
                    self.finished = true;
                }
            }
            HirStmt::Continue => {
                if let Some((_, header)) = self.loops.last().copied() {
                    let depth = self.loop_depths.last().copied().unwrap_or(0);
                    self.end_scopes_from(depth);
                    self.exit_regions_from(depth);
                    self.exit_parallels_from(depth);
                    self.set_term(Terminator::Goto(header));
                    self.finished = true;
                }
            }
            HirStmt::Return(value) => {
                let ret = self.ret;
                let operand = match value {
                    Some(e) => {
                        if !self.returns_view {
                            self.refuse_borrowed_place(e);
                        }
                        // `return x` after `if (x is T)` returns the payload of an owned
                        // optional: a move, so the source's drop flag is cleared before its
                        // scope-exit drop runs.
                        let moved = if matches!(e, HirExpr::Payload { .. })
                            && self.is_owned_payload_source(e)
                        {
                            self.try_payload_move(e)
                        } else {
                            None
                        };
                        let mut op = match moved {
                            Some(op) => op,
                            None => self.lower_expr(e),
                        };
                        // Optional promotion constructs a new owner; unlike a
                        // direct return, its source is not the returned local.
                        // Transfer the source before scope-exit drop elaboration.
                        if !self.returns_view
                            && self.cx.wraps_into_optional(self.operand_ty(&op), ret)
                        {
                            if let Operand::Copy(local) = op {
                                if matches!(
                                    self.access_kind(local),
                                    HirAccess::Owned | HirAccess::Move
                                ) && !self.is_copy_ty(self.operand_ty(&op))
                                {
                                    op = Operand::Move(local);
                                }
                            }
                        }
                        // A read result may narrow a propagated writable place. Its
                        // ABI is the borrowed value, so read the checked pointee once.
                        if self.return_access == Some(ast::Access::Read)
                            && matches!(self.cx.kind(self.cx.resolve(self.operand_ty(&op))),
                                TyKind::Ptr(pointee) if self.cx.resolve(*pointee) == self.cx.resolve(ret))
                        {
                            let ptr = match op {
                                Operand::Move(local) => Operand::Copy(local),
                                other => other,
                            };
                            op = self.assign_temp(
                                ret,
                                Rvalue::PtrRead {
                                    value: ptr,
                                    of: ret,
                                },
                            );
                        }
                        Some(self.coerce(op, ret))
                    }
                    None => None,
                };
                self.end_scopes_from(0);
                self.exit_regions_from(0);
                self.exit_parallels_from(0);
                self.set_term(Terminator::Return(operand));
                self.finished = true;
            }
        }
    }

    // -- expressions -------------------------------------------------------

    /// Lowers an expression as an operand. `consume` forces a move when the
    /// expression is a non-trivial local (call arguments with owned params,
    /// owned bindings, explicit `move`).
    /// Lowers a single-field partial move (Phase 28 I2). `expr` must be a
    /// single field projection of an owned local struct whose field type is
    /// not `Copy`; the result is an `Rvalue::MoveField` operand that reads the
    /// field and neutralizes the source sub-place. Returns `None` when `expr`
    /// is not a partial move (the caller falls back to ordinary lowering), and
    /// reports **E2509** for a projected form outside the bounded slice.
    fn try_field_move(&mut self, expr: &HirExpr) -> Option<Operand> {
        let (ty, is_tuple) = match expr {
            HirExpr::Field { ty, .. } => (*ty, false),
            HirExpr::TupleField { ty, .. } => (*ty, true),
            _ => return None,
        };
        let field_ty = self.subst_ty(ty);
        if self.is_copy_ty(field_ty) {
            // A `Copy` field is an ordinary copy (Phase 28 §5.2).
            return None;
        }
        if is_tuple {
            // SPEC-GAP: tuple/nested/indexed/non-local partial moves are the
            // bounded slice boundary (phase-28 §13.6).
            self.report_e2509(
                expr,
                "tuple partial moves are not supported in this version",
            );
            return None;
        }
        let Some((base, path)) = access_base(expr) else {
            self.report_e2509(expr, "partial move requires a local aggregate");
            return None;
        };
        if path.is_empty() {
            return None;
        }
        let base_owned = matches!(self.access_kind(base), HirAccess::Owned | HirAccess::Move);
        let base_ty = self.local_ty.get(&base).copied().unwrap_or(TyId(0));
        let base_is_struct = matches!(
            self.cx.kind(self.cx.resolve(base_ty)).clone(),
            TyKind::Struct(_, _)
        );
        // Phase 28 §13.6 (rev 10): a type with a declared destructor
        // (`core.ops.Drop`, Phase 50 §4.3) assumes its fields are intact when
        // the destructor runs, so a field cannot be moved out of it — the
        // destructor would run on the partially-moved value.
        let base_has_dtor = match self.cx.kind(self.cx.resolve(base_ty)).clone() {
            TyKind::Struct(def, _) => self.tables.destructors.contains_key(&def),
            _ => false,
        };
        if path.len() != 1 || !base_owned || !base_is_struct || base_has_dtor {
            let message = if path.len() > 1 {
                "nested partial moves are not supported in this version"
            } else if !base_owned {
                "partial move requires an owned aggregate"
            } else if base_has_dtor {
                "partial move out of a type with a declared destructor"
            } else {
                "partial move requires a local struct aggregate"
            };
            self.report_e2509(expr, message);
            return None;
        }
        let span = Self::move_expr_span(expr)
            .or_else(|| self.locals.iter().find(|l| l.id == base).map(|l| l.span))
            .unwrap_or_else(dummy_span);
        // Phase 28 §5.2 (rev 11): consuming a non-`Copy` field in a value
        // position is the same partial move as `let move f = obj.f`, so it goes
        // through the same `--partial-moves` gate. Off is the frontend's
        // deferred form, E0012.
        if !self.partial_moves {
            let message = "partial move deferred: a non-`Copy` field in value position requires `--partial-moves`";
            self.errors
                .push(diag::Diagnostic::error("E0012", message).with_primary(span, message));
            return None;
        }
        self.note_read(ReadTarget::Local(base), span);
        Some(self.assign_temp(
            field_ty,
            Rvalue::MoveField {
                base: Operand::Copy(base),
                path,
                ty: field_ty,
            },
        ))
    }

    /// Lowers a constant-index element partial move (Phase 54 §2.7 item 2).
    /// `expr` must be an `Index` of an owned local fixed array at a
    /// **compile-time** index whose element type is not `Copy`; the result is an
    /// `Rvalue::MoveIndex` operand that reads the element and neutralizes the
    /// source element. Returns `None` when `expr` is not such a move (the caller
    /// falls back), reporting **E2509** for a runtime index or a non-local base.
    fn try_index_move(&mut self, expr: &HirExpr) -> Option<Operand> {
        let HirExpr::Index { base, index, ty } = expr else {
            return None;
        };
        let elem_ty = self.subst_ty(*ty);
        if self.is_copy_ty(elem_ty) {
            // A `Copy` element is an ordinary copy.
            return None;
        }
        let Some(k) = hir_const_index(index) else {
            self.report_e2509(expr, "indexed partial moves require a compile-time index");
            return None;
        };
        let Some((base_local, path)) = access_base(base) else {
            self.report_e2509(expr, "partial move requires a local aggregate");
            return None;
        };
        let base_owned = matches!(
            self.access_kind(base_local),
            HirAccess::Owned | HirAccess::Move
        );
        let base_ty = self.local_ty.get(&base_local).copied().unwrap_or(TyId(0));
        let base_is_array = matches!(
            self.cx.kind(self.cx.resolve(base_ty)).clone(),
            TyKind::Array(..)
        );
        if !path.is_empty() || !base_owned || !base_is_array {
            let message = if !path.is_empty() {
                "nested partial moves are not supported in this version"
            } else if !base_owned {
                "partial move requires an owned aggregate"
            } else {
                "partial move requires a local fixed array"
            };
            self.report_e2509(expr, message);
            return None;
        }
        let span = self
            .locals
            .iter()
            .find(|l| l.id == base_local)
            .map(|l| l.span)
            .unwrap_or_else(dummy_span);
        self.note_read(ReadTarget::Local(base_local), span);
        Some(self.assign_temp(
            elem_ty,
            Rvalue::MoveIndex {
                base: Operand::Copy(base_local),
                index: k,
                ty: elem_ty,
            },
        ))
    }

    /// Lowers a pattern-level payload move (Phase 28 I7 / Phase 46
    /// pattern-level `move`). `expr` must be a payload projection of an owned
    /// local enum/`Result`/`Optional`; the result is an `Rvalue::MovePayload`
    /// operand that reads the payload and neutralizes the source payload field.
    /// Returns `None` when `expr` is not a payload move (the caller falls back),
    /// reporting **E2509** for a payload move outside the bounded slice.
    fn try_payload_move(&mut self, expr: &HirExpr) -> Option<Operand> {
        let HirExpr::Payload {
            value,
            variant,
            index,
            ty,
            ..
        } = expr
        else {
            return None;
        };
        let field_ty = self.subst_ty(*ty);
        // A `Copy` payload is a copy, not a move (Phase 28 §5.2).
        if self.is_copy_ty(field_ty) {
            return None;
        }
        let HirExpr::Local(tmp, _, _) = value.as_ref() else {
            self.report_e2509(expr, "partial payload move requires a local aggregate");
            return None;
        };
        // A pattern binding reads the scrutinee through an access-read temp;
        // resolve it to the owned base local.
        let (base, path) = match self.local_bases.get(tmp) {
            Some((base, path)) => (*base, path.clone()),
            None => (*tmp, Vec::new()),
        };
        if !path.is_empty() {
            self.report_e2509(
                expr,
                "nested partial moves are not supported in this version",
            );
            return None;
        }
        let base_owned = matches!(self.access_kind(base), HirAccess::Owned | HirAccess::Move);
        let base_name = self
            .locals
            .iter()
            .find(|l| l.id == base)
            .map(|l| l.name.to_string())
            .unwrap_or_default();
        let base_ty = self.local_ty.get(&base).copied().unwrap_or(TyId(0));
        let base_is_aggregate = matches!(
            self.cx.kind(self.cx.resolve(base_ty)).clone(),
            TyKind::Enum(..) | TyKind::Result(..) | TyKind::Optional(..)
        );
        // SPEC-GAP (phase-28 §13.6): the bounded I7 slice requires the
        // *aggregate itself* to be an owned source local. A compiler
        // materialized scrutinee temp (`$…`, e.g. a call result or a field
        // projection) or a borrowing projection has no independent ownership,
        // so a move out of it would double-own the underlying aggregate; those
        // forms report E2509.
        if base_name.starts_with('$') || !base_owned || !base_is_aggregate {
            let message = if base_name.starts_with('$') {
                "partial payload move requires a local aggregate"
            } else if !base_owned {
                "partial move requires an owned aggregate"
            } else {
                "partial move requires a local enum aggregate"
            };
            self.report_e2509(expr, message);
            return None;
        }
        let span = self
            .locals
            .iter()
            .find(|l| l.id == base)
            .map(|l| l.span)
            .unwrap_or_else(dummy_span);
        self.note_read(ReadTarget::Local(base), span);
        Some(self.assign_temp(
            field_ty,
            Rvalue::MovePayload {
                base: Operand::Copy(base),
                variant: hir_variant(*variant),
                index: *index,
                ty: field_ty,
            },
        ))
    }

    /// E2510: a consuming use of a `read`/`write` binding (a parameter, a `let read`, or a
    /// pattern binding without `move`) is refused when its type needs drop and is not
    /// `Copy`. Such a binding does not own its value, so moving it out would leave two
    /// owners and a double drop. The
    /// fix is `clone` (Phase 03 §5.10) or a binding made with `move` under
    /// `--partial-moves` (Phase 28). Used by every consuming use: a consumed operand and
    /// a `return`.
    /// The local at the root of a field chain (`x`, `x.a`, `x.a.b`), when the chain
    /// projects only fields. An index or a call is not a field chain.
    fn field_chain_root(expr: &HirExpr) -> Option<(LocalId, span::Span)> {
        match expr {
            HirExpr::Local(id, _, span) => Some((*id, *span)),
            HirExpr::Field { base, .. } => Self::field_chain_root(base),
            _ => None,
        }
    }

    /// The best available source span for a projected move expression. A field
    /// chain carries no span of its own in HIR, so this is the root local's read
    /// site; a non-local base (`make(1).f`, `User(…).f`) falls back to the
    /// call/constructor span.
    fn move_expr_span(expr: &HirExpr) -> Option<span::Span> {
        match expr {
            HirExpr::Local(_, _, span)
            | HirExpr::Global(_, _, span)
            | HirExpr::Static(_, _, span) => Some(*span),
            // The projection being moved is reported whole (`o.inner.s`), not at its
            // root local (A28-09).
            HirExpr::Field { span, .. } | HirExpr::TupleField { span, .. } => Some(*span),
            HirExpr::Index { base, .. } | HirExpr::Payload { value: base, .. } => {
                Self::move_expr_span(base)
            }
            HirExpr::Call { span, .. } | HirExpr::StructCtor { span, .. } => Some(*span),
            _ => None,
        }
    }

    /// Reports an **E2509** bounded-slice boundary at the projection being moved
    /// instead of at no source location (`<unknown>`).
    fn report_e2509(&mut self, expr: &HirExpr, message: &str) {
        let diagnostic = diag::Diagnostic::error("E2509", message);
        let diagnostic = match Self::move_expr_span(expr) {
            Some(span) => diagnostic.with_primary(span, message),
            None => diagnostic,
        };
        self.errors.push(diagnostic);
    }

    /// Refuses a consuming use of the place `expr` when it projects a field of a borrowed
    /// binding: `x.f` with `x` a `read`/`write` binding is a move out of `x`'s storage.
    fn refuse_borrowed_place(&mut self, expr: &HirExpr) {
        if let Some((local, span)) = Self::field_chain_root(expr) {
            let ty = match expr {
                HirExpr::Local(_, ty, _) | HirExpr::Field { ty, .. } => *ty,
                _ => return,
            };
            self.refuse_borrowed_move(local, ty, span);
        }
    }

    fn refuse_borrowed_move(&mut self, local: LocalId, moved_ty: TyId, span: span::Span) {
        if !matches!(self.access_kind(local), HirAccess::Read | HirAccess::Write) {
            return;
        }
        if self.unavailable_instance {
            return;
        }
        // Generic parameters and pattern bindings remain borrows after
        // monomorphization; classify the concrete value they would consume.
        let moved_ty = self.subst_ty(moved_ty);
        // Only a value the drop elaboration releases can be double-dropped. A class handle or
        // an interface value is collector-managed (Phase 25/27) and carries no drop obligation,
        // so reading it out of a `read` binding aliases the reference and is not refused here.
        // A closure value is excluded: its environment is collector-owned, and whether it is
        // a drop obligation is an open question (gap ledger, closures), not decided here.
        // A `Slice<T>` value is a non-owning view of storage its array keeps (Phase 54 §2.2
        // item 3), so copying a view field out of a borrow is not a move of ownership. An
        // owned `[T]` is **not** a view: it owns its block and has a drop (Phase 54 rev 17
        // 54-B1), so moving it out of a `read`/`write` binding is E2510.
        let view = matches!(
            self.cx.kind(self.cx.resolve(moved_ty)),
            TyKind::Func(_) | TyKind::Slice(_)
        );
        let owning = !view
            && !self.is_copy_ty(moved_ty)
            && ty::needs_drop_of(self.cx, self.tables, self.struct_instances, moved_ty);
        if owning {
            self.errors.push(
                diag::Diagnostic::error(
                    "E2510",
                    "cannot move out of a borrowed binding: a `read` or `write` binding does not own its value",
                )
                .with_primary(span, "consuming use of a borrowed binding"),
            );
        }
    }

    /// The value an element store writes (`a[i] = v`). It is consumed like any
    /// assigned value (Phase 16 rev 11), so a `read`/`write` borrowed binding is
    /// refused (E2510). The only exception is the `for write` store-back
    /// (`store_back`), which writes its loop binding back into the slot as a copy.
    fn lower_element_value(&mut self, expr: &HirExpr, store_back: bool) -> Operand {
        if store_back {
            if let HirExpr::Local(id, _, _) = expr {
                if matches!(self.access_kind(*id), HirAccess::Read | HirAccess::Write) {
                    return self.lower_expr(expr);
                }
            }
        }
        self.lower_operand(expr, true)
    }

    fn lower_operand(&mut self, expr: &HirExpr, consume: bool) -> Operand {
        if consume {
            self.refuse_borrowed_place(expr);
            if let HirExpr::Local(id, _, span) = expr {
                // MIR does not classify copyability here: `Operand::Move` is
                // emitted for every consumed local, and the ownership analysis
                // (the authoritative `Copy`/move classification) treats a
                // `Move` of a `Copy` local as a copy (phase-06 invariant 3,
                // CR-mir-10). Class handles are therefore tracked as moves
                // (Phase 25): moving one transfers ownership and invalidates
                // the source.
                self.note_read(ReadTarget::Local(*id), *span);
                return Operand::Move(*id);
            }
            // Phase 28 §5.2 (rev 11): a non-`Copy` field consumed in a value
            // position is the same partial move as `let move f = obj.f`. A
            // `read`/`write` borrow does not move (E2510 already fired above).
            if matches!(expr, HirExpr::Field { .. } | HirExpr::TupleField { .. })
                && !self.is_borrowed_place(expr)
            {
                if let Some(op) = self.try_field_move(expr) {
                    return op;
                }
            }
            // A narrowed optional read (`if (x is T) { return x; }`) names the payload of an
            // owned local. Consuming it moves the payload out, which clears the source's drop
            // flag; otherwise the source's scope-exit drop frees what the caller received.
            if matches!(expr, HirExpr::Payload { .. }) && self.is_owned_payload_source(expr) {
                if let Some(op) = self.try_payload_move(expr) {
                    return op;
                }
            }
            return self.lower_consumed_rvalue(expr);
        }
        self.lower_expr(expr)
    }

    /// Whether `expr` is a field chain rooted at a `read`/`write` binding.
    fn is_borrowed_place(&self, expr: &HirExpr) -> bool {
        Self::field_chain_root(expr).is_some_and(|(base, _)| {
            matches!(self.access_kind(base), HirAccess::Read | HirAccess::Write)
        })
    }

    /// The consumed-rvalue fallback: lower the value to a temporary and move a
    /// non-`Copy` temporary into the destination (Phase 16). Used only after the
    /// partial-move paths declined, so it never reports a second time.
    fn lower_consumed_rvalue(&mut self, expr: &HirExpr) -> Operand {
        // A consumed rvalue of a non-`Copy` type transfers ownership of the
        // temporary into the destination (Phase 16).
        let operand = self.lower_expr(expr);
        if let Operand::Copy(tmp) = operand {
            let ty = self.local_ty.get(&tmp).copied().unwrap_or(TyId(0));
            if !self.is_copy_ty(ty) {
                return Operand::Move(tmp);
            }
        }
        operand
    }

    /// Lowers the value a raw write stores into memory. An owned place is
    /// consumed exactly like a by-value call argument; a `read`/`write` binding
    /// is not owned, so the write reads it instead (E2510 still fires when that
    /// borrow holds a non-`Copy` value with a drop obligation).
    fn lower_stored_value(&mut self, value: &HirExpr) -> Operand {
        if self.is_borrowed_place(value) {
            self.refuse_borrowed_place(value);
            self.lower_expr(value)
        } else {
            self.consume_value(value)
        }
    }

    /// Lowers `value` as a consumed operand, honouring the Phase 28/54 partial
    /// moves: a field/tuple-field projection of an owned local struct becomes a
    /// `MoveField` (the source sub-place is neutralized) and a compile-time
    /// element projection of an owned local array becomes a `MoveIndex`, exactly
    /// as the `move(obj.f)` / `move(a[K])` forms do. Anything else — including a
    /// plain local — falls back to `lower_operand(.., true)`.
    fn consume_value(&mut self, value: &HirExpr) -> Operand {
        match value {
            HirExpr::Field { .. } | HirExpr::TupleField { .. } => {
                match self.try_field_move(value) {
                    Some(op) => op,
                    None => {
                        self.refuse_borrowed_place(value);
                        self.lower_consumed_rvalue(value)
                    }
                }
            }
            HirExpr::Index { .. } => match self.try_index_move(value) {
                Some(op) => op,
                None => self.lower_operand(value, true),
            },
            _ => self.lower_operand(value, true),
        }
    }

    /// Whether `expr` is a payload projection of a user-named owned local aggregate, the one
    /// shape `try_payload_move` accepts without reporting E2509.
    fn is_owned_payload_source(&mut self, expr: &HirExpr) -> bool {
        let HirExpr::Payload { value, ty, .. } = expr else {
            return false;
        };
        let field_ty = self.subst_ty(*ty);
        if self.is_copy_ty(field_ty) {
            return false;
        }
        let HirExpr::Local(tmp, _, _) = value.as_ref() else {
            return false;
        };
        let (base, path) = match self.local_bases.get(tmp) {
            Some((base, path)) => (*base, path.clone()),
            None => (*tmp, Vec::new()),
        };
        if !path.is_empty() {
            return false;
        }
        let named = self
            .locals
            .iter()
            .find(|l| l.id == base)
            .is_some_and(|l| !l.name.starts_with('$'));
        let owned = matches!(self.access_kind(base), HirAccess::Owned | HirAccess::Move);
        let base_ty = self.local_ty.get(&base).copied().unwrap_or(TyId(0));
        let aggregate = matches!(
            self.cx.kind(self.cx.resolve(base_ty)).clone(),
            TyKind::Enum(..) | TyKind::Result(..) | TyKind::Optional(..)
        );
        named && owned && aggregate
    }

    /// Ownership `Copy`/move classification of a type. One owner for the rule
    /// (D6 / CR-ty-07): delegate to `ty::type_copyable_of`, the same predicate
    /// the checker and the ownership analysis use, so a consumed rvalue of a
    /// non-`Copy` type is the only thing that transfers ownership of its
    /// temporary. (The former local walk kept the pre-split narrow answer for
    /// `Vector`/`Matrix`/`Simd`/`Mask`; those have no drop obligation, so the
    /// unified answer is unobservable.)
    fn is_copy_ty(&self, ty: TyId) -> bool {
        ty::type_copyable_of(self.cx, self.tables, self.struct_instances, ty)
    }

    fn lower_expr(&mut self, expr: &HirExpr) -> Operand {
        diag::cancel::checkpoint();
        match expr {
            // BLK-3 slice 1: a bare `place(p)` is unreachable (the checker accepts it
            // only as a `let write` initializer, handled by the `Let` arm, or as a
            // `-> write T` return); lowering the pointer is the honest fallback.
            HirExpr::Place { value, .. } => self.lower_expr(value),
            // Phase 42 rev 25: reached only when its `when` arm is selected or its structural
            // loop body is instantiated for this instance (an unselected arm is never lowered).
            HirExpr::CompileError { message, span, ty } => {
                let mut bound: Vec<(DefId, TyId)> =
                    self.subst.iter().map(|(d, t)| (*d, *t)).collect();
                bound.sort_by_key(|(def, _)| def.0);
                let mut diagnostic = Diagnostic::error("E4215", message.clone())
                    .with_primary(*span, "`compile_error` was selected");
                if !bound.is_empty() {
                    let spelled: Vec<String> = bound
                        .iter()
                        .map(|(def, ty)| {
                            format!(
                                "{} = {}",
                                self.defs.get(*def).name,
                                ty::type_name(self.cx, self.defs, *ty)
                            )
                        })
                        .collect();
                    diagnostic = diagnostic.with_note(Diagnostic::note(format!(
                        "in the instantiation {}",
                        spelled.join(", ")
                    )));
                }
                self.errors.push(diagnostic);
                let ty = self.subst_ty(*ty);
                Operand::Const(Const::Unit, ty)
            }
            HirExpr::Loaned { value, .. } => self.lower_expr(value),
            HirExpr::ArrayLen(array, ty) => {
                let array = self.subst_ty(*array);
                let n = match self.cx.kind(self.cx.resolve(array)) {
                    TyKind::Array(_, term) => ty::const_generic::as_usize(term),
                    _ => None,
                };
                Operand::Const(
                    hir::Const::Int(n.expect("fixed length after specialization")),
                    *ty,
                )
            }
            HirExpr::Const(constant, ty) => {
                let ty = self.subst_ty(*ty);
                Operand::Const(constant.clone(), ty)
            }
            HirExpr::Local(local, _, span) => {
                self.note_read(ReadTarget::Local(*local), *span);
                Operand::Copy(*local)
            }
            HirExpr::Global(def, ty, span) => {
                self.note_read(ReadTarget::Global(*def), *span);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::GlobalLoad {
                        def: *def,
                        ty,
                        by_move: false,
                    },
                )
            }
            HirExpr::Static(def, ty, span) => {
                self.note_read(ReadTarget::Static(*def), *span);
                let id = self.static_id(*def, *ty);
                let ty = id.ty;
                self.assign_temp(ty, Rvalue::StaticLoad { id, by_move: false })
            }
            HirExpr::Binary { op, lhs, rhs, ty } => {
                // Phase 05 §5.2: `&&`/`||` are lazy, so they lower to branch
                // edges rather than an eager operand pair.
                if matches!(op, BinOp::And | BinOp::Or) {
                    return self.lower_short_circuit(*op, lhs, rhs, *ty);
                }
                let l = self.lower_expr(lhs);
                let r = self.lower_expr(rhs);
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::Binary(*op, l, r))
            }
            HirExpr::Unary { op, operand, ty } => {
                let v = self.lower_expr(operand);
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::Unary(*op, v))
            }
            HirExpr::Field {
                base, field, ty, ..
            } => {
                let v = self.lower_expr(base);
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::Field(v, *field, ty))
            }
            HirExpr::VecCtor { args, splat, ty } => {
                let lowered: Vec<Operand> = args.iter().map(|a| self.lower_expr(a)).collect();
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::VectorCtor {
                        args: lowered,
                        splat: *splat,
                        ty,
                    },
                )
            }
            HirExpr::VecSwizzle { value, lanes, ty } => {
                let v = self.lower_expr(value);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::VectorSwizzle {
                        value: v,
                        lanes: lanes.clone(),
                        ty,
                    },
                )
            }
            HirExpr::VecReduceAdd { value, ty } => {
                let v = self.lower_expr(value);
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::VectorReduceAdd { value: v, ty })
            }
            HirExpr::FloatSqrt { value, ty } => {
                let v = self.lower_expr(value);
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::FloatSqrt { value: v, ty })
            }
            HirExpr::MatCtor { cols, ty } => {
                let lowered: Vec<Operand> = cols.iter().map(|c| self.lower_expr(c)).collect();
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::MatrixCtor { cols: lowered, ty })
            }
            HirExpr::MatColumn { value, index, ty } => {
                let v = self.lower_expr(value);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::MatrixColumn {
                        value: v,
                        index: *index,
                        ty,
                    },
                )
            }
            HirExpr::MathUnary { op, value, ty } => {
                let v = self.lower_expr(value);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::MathUnary {
                        op: *op,
                        value: v,
                        ty,
                    },
                )
            }
            HirExpr::MathBinary { op, lhs, rhs, ty } => {
                let l = self.lower_expr(lhs);
                let r = self.lower_expr(rhs);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::MathBinary {
                        op: *op,
                        lhs: l,
                        rhs: r,
                        ty,
                    },
                )
            }
            HirExpr::SimdCompare { op, lhs, rhs, ty } => {
                let l = self.lower_expr(lhs);
                let r = self.lower_expr(rhs);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::SimdCompare {
                        op: *op,
                        lhs: l,
                        rhs: r,
                        ty,
                    },
                )
            }
            HirExpr::SimdSelect { mask, a, b, ty } => {
                let m = self.lower_expr(mask);
                let x = self.lower_expr(a);
                let y = self.lower_expr(b);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::SimdSelect {
                        mask: m,
                        a: x,
                        b: y,
                        ty,
                    },
                )
            }
            HirExpr::SimdReduce { op, value, ty } => {
                let v = self.lower_expr(value);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::SimdReduce {
                        op: *op,
                        value: v,
                        ty,
                    },
                )
            }
            HirExpr::MaskTest { op, value, ty } => {
                let v = self.lower_expr(value);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::MaskTest {
                        op: *op,
                        value: v,
                        ty,
                    },
                )
            }
            HirExpr::SimdLoad { slice, index, ty } => {
                let s = self.lower_expr(slice);
                let i = self.lower_expr(index);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::SimdLoad {
                        slice: s,
                        index: i,
                        ty,
                    },
                )
            }
            HirExpr::AddressOf { value, ty } => {
                let ty = self.subst_ty(*ty);
                // `address_of(storage)`: the stable address of the persistent
                // symbol itself (Phase 45 increment 9, design §3.4). It is a
                // storage read — E4505/E4509 gate it like any other access.
                match value.as_ref() {
                    HirExpr::Global(def, _, span) => {
                        self.note_read(ReadTarget::Global(*def), *span);
                        return self.assign_temp(
                            ty,
                            Rvalue::StorageAddr {
                                target: StorageRef::Global(GlobalId::host(*def)),
                            },
                        );
                    }
                    HirExpr::Static(def, gty, span) => {
                        self.note_read(ReadTarget::Static(*def), *span);
                        let id = self.static_id(*def, *gty);
                        return self.assign_temp(
                            ty,
                            Rvalue::StorageAddr {
                                target: StorageRef::Static(id),
                            },
                        );
                    }
                    HirExpr::Field { .. } => {
                        if let Some((base, _)) = access_base(value) {
                            let path = access_typed_path(value)
                                .into_iter()
                                .map(|(field, ty)| (field, self.subst_ty(ty)))
                                .collect();
                            return self.assign_temp(
                                ty,
                                Rvalue::PlaceAddr {
                                    base: Operand::Copy(base),
                                    path,
                                },
                            );
                        }
                    }
                    HirExpr::Index { base, index, .. }
                    | HirExpr::IndexUnchecked { base, index, .. } => {
                        // A fixed array stores its elements inline. Loading a projected
                        // array by value would give us the address of a temporary.
                        let base_ty = self.subst_ty(hir::expr_type(base));
                        let b = if matches!(
                            self.cx.kind(self.cx.resolve(base_ty)),
                            TyKind::Array(..)
                        ) {
                            self.place_receiver(base)
                        } else {
                            self.lower_expr(base)
                        };
                        let i = self.lower_expr(index);
                        return self.assign_temp(
                            ty,
                            Rvalue::IndexAddr {
                                base: b,
                                index: i,
                                unchecked: matches!(value.as_ref(), HirExpr::IndexUnchecked { .. }),
                            },
                        );
                    }
                    _ => {}
                }
                let v = self.lower_expr(value);
                self.assign_temp(ty, Rvalue::AddressOf(v))
            }
            HirExpr::LayoutOf { of, is_align, ty } => {
                let ty = self.subst_ty(*ty);
                let of = self.subst_ty(*of);
                self.assign_temp(
                    ty,
                    Rvalue::LayoutOf {
                        of,
                        is_align: *is_align,
                    },
                )
            }
            HirExpr::TypeIdOf { of, ty } => {
                let ty = self.subst_ty(*ty);
                let of = self.subst_ty(*of);
                self.assign_temp(ty, Rvalue::TypeIdOf { of })
            }
            HirExpr::TypeNameOf { of, ty } => {
                let ty = self.subst_ty(*ty);
                let of = self.subst_ty(*of);
                self.assign_temp(ty, Rvalue::TypeNameOf { of })
            }
            HirExpr::PackAccess { ty } => {
                let code = self.current_pack_access.last().copied().unwrap_or(0);
                let ty = self.subst_ty(*ty);
                Operand::Const(Const::Int(code as i64), ty)
            }
            HirExpr::TypeMeta {
                of,
                field,
                index,
                arg_index,
                name,
                ty,
            } => {
                let ty = self.subst_ty(*ty);
                let of = self.subst_ty(*of);
                self.assign_temp(
                    ty,
                    Rvalue::TypeMeta {
                        of,
                        field: field.code(),
                        index: *index,
                        arg_index: *arg_index,
                        name: name.clone(),
                    },
                )
            }
            HirExpr::TypeInfo { of, ty, span } => {
                let ty = self.subst_ty(*ty);
                let of = self.subst_ty(*of);
                self.reject_incomplete_receiver(of, *span, "typeinfo");
                self.assign_temp(ty, Rvalue::TypeInfo { of, ty })
            }
            HirExpr::PublicRequired { of, ty, span } => {
                let ty = self.subst_ty(*ty);
                let of = self.subst_ty(*of);
                let defs = self.defs;
                // Section 2.27: for a struct of public function pointers the text is
                // the member table `<name_len>:<name><text_len>:<text>` per field, in
                // declaration order.
                if let TyKind::Struct(sdef, _) = self.cx.kind(self.cx.resolve(of)).clone() {
                    let fields = self
                        .tables
                        .struct_fields
                        .get(&sdef)
                        .cloned()
                        .unwrap_or_default();
                    let mut blob = String::new();
                    // The first field that is not a public function type, if any.
                    let mut offender: Option<(String, DefId, TyId)> = None;
                    for (name, field_def, fty) in &fields {
                        match ty::public_manifest::required_text(
                            &*self.cx,
                            self.tables,
                            &|d| defs.get(d).name.to_string(),
                            *fty,
                            "\u{1}",
                        ) {
                            Some(text) => {
                                let name = name.to_string();
                                blob.push_str(&format!(
                                    "{}:{}{}:{}",
                                    name.len(),
                                    name,
                                    text.len(),
                                    text
                                ));
                            }
                            None => {
                                if offender.is_none() {
                                    offender = Some((name.to_string(), *field_def, *fty));
                                }
                            }
                        }
                    }
                    if fields.is_empty() || offender.is_some() {
                        // Point at the user's own declaration, not at the standard-library
                        // call that instantiated it (section 2.27 item 1).
                        let struct_name = defs.get(sdef).name.to_string();
                        let (message, at, label) = match &offender {
                            Some((field, field_def, fty)) => (
                                format!(
                                    "field `{field}` of the API struct `{struct_name}` has type `{}`, which is not an `extern(public)` function type",
                                    self.cx.display(*fty)
                                ),
                                defs.get(*field_def).span,
                                "not an `extern(public)` function pointer",
                            ),
                            None => (
                                format!("the API struct `{struct_name}` has no fields"),
                                defs.get(sdef).span,
                                "an API struct needs at least one field",
                            ),
                        };
                        self.errors.push(
                            Diagnostic::error("E5313", message)
                                .with_primary(at, label)
                                .with_note(Diagnostic::note(
                                    "every field of a struct passed to `load<Api>` is bound by its own name; write it as `name: extern(public) function(...) -> R` (Phase 53 section 2.27)",
                                )),
                        );
                        blob.clear();
                    }
                    return Operand::Const(hir::Const::Str(blob), ty);
                }
                // The `fn` line carries the marker `\u{1}` where the member's name goes;
                // the runtime fills it in (section 2.26 item 2).
                let text = ty::public_manifest::required_text(
                    &*self.cx,
                    self.tables,
                    &|d| defs.get(d).name.to_string(),
                    of,
                    "\u{1}",
                );
                match text {
                    Some(text) => Operand::Const(hir::Const::Str(text), ty),
                    None => {
                        self.errors.push(
                            Diagnostic::error(
                                "E0302",
                                "`public_required` requires an `extern(public)` function type",
                            )
                            .with_primary(*span, "not a public function type"),
                        );
                        Operand::Const(hir::Const::Str("".into()), ty)
                    }
                }
            }
            HirExpr::Reflection { of, ty, span } => {
                let ty = self.subst_ty(*ty);
                let of = self.subst_ty(*of);
                self.reject_incomplete_receiver(of, *span, "reflection");
                self.assign_temp(ty, Rvalue::Reflection { of, ty })
            }
            HirExpr::RawRead { of, addr, ty } => {
                let of = self.subst_ty(*of);
                let addr = self.lower_expr(addr);
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::RawRead { of, addr })
            }
            HirExpr::RawWrite {
                of,
                addr,
                value,
                ty,
            } => {
                let of = self.subst_ty(*of);
                let addr = self.lower_expr(addr);
                // `raw_write` stores its value and therefore consumes it, the
                // same way a by-value (`move`/`owned`) call argument does. This
                // holds in a generic body too: the instance is lowered with its
                // substitution, and the ownership analysis still treats a
                // `Move` of a `Copy` type as a copy, so no bound is needed here.
                let value = self.lower_stored_value(value);
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::RawWrite { of, addr, value })
            }
            HirExpr::Distinct { value, ty } => {
                let op = self.lower_expr(value);
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::Use(op))
            }
            HirExpr::Convert { value, ty } => {
                let v = self.lower_expr(value);
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::Convert { value: v, ty })
            }
            HirExpr::Saturating { sub, lhs, rhs, ty } => {
                let l = self.lower_expr(lhs);
                let r = self.lower_expr(rhs);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::Saturating {
                        sub: *sub,
                        lhs: l,
                        rhs: r,
                        ty,
                    },
                )
            }
            // Phase 47 §35.2: the checkpoint is a marker, not a call — the effect is
            // the whole operation on v1 — and its value is unit.
            HirExpr::CancelCheck { ty, exit } => {
                let ty = self.subst_ty(*ty);
                self.push(Stmt::CancelCheck);
                if *exit {
                    // Phase 47 rev 67 (H3a): in the body of a pooled `parallel for` the checkpoint
                    // observes the cancellation of the iteration. A cancelled iteration leaves through
                    // the body's own exit, so the drops a `return` runs run here exactly once.
                    let bool_ty = self.cx.bool();
                    let flag = self.assign_temp(bool_ty, Rvalue::CancelPoll { ty: bool_ty });
                    let stop = self.new_block();
                    let go = self.new_block();
                    self.set_term(Terminator::Branch {
                        cond: flag,
                        then_block: stop,
                        else_block: go,
                    });
                    self.switch_to(stop);
                    self.end_scopes_from(0);
                    self.exit_regions_from(0);
                    self.exit_parallels_from(0);
                    self.set_term(Terminator::Return(None));
                    self.switch_to(go);
                }
                Operand::Const(Const::Unit, ty)
            }
            HirExpr::Wrapping { mul, lhs, rhs, ty } => {
                let l = self.lower_expr(lhs);
                let r = self.lower_expr(rhs);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::Wrapping {
                        mul: *mul,
                        lhs: l,
                        rhs: r,
                        ty,
                    },
                )
            }
            HirExpr::SimdStore {
                slice,
                index,
                value,
                ty,
            } => {
                let s = self.lower_expr(slice);
                let i = self.lower_expr(index);
                let v = self.lower_expr(value);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::SimdStore {
                        slice: s,
                        index: i,
                        value: v,
                        ty,
                    },
                )
            }
            HirExpr::Gather { slice, indices, ty } => {
                let s = self.lower_expr(slice);
                let idx = self.lower_expr(indices);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::Gather {
                        slice: s,
                        indices: idx,
                        ty,
                    },
                )
            }
            HirExpr::Scatter {
                slice,
                indices,
                values,
                ty,
            } => {
                let s = self.lower_expr(slice);
                let idx = self.lower_expr(indices);
                let v = self.lower_expr(values);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::Scatter {
                        slice: s,
                        indices: idx,
                        values: v,
                        ty,
                    },
                )
            }
            HirExpr::VecBinOp { op, lhs, rhs, ty } => {
                let l = self.lower_expr(lhs);
                let r = self.lower_expr(rhs);
                let ty = self.subst_ty(*ty);
                let is_vec = |this: &Self, op: &Operand| -> bool {
                    let t = this.cx.resolve(this.operand_ty(op));
                    matches!(this.cx.kind(t), TyKind::Vector(_, _))
                };
                let splat = match (is_vec(self, &l), is_vec(self, &r)) {
                    (true, true) => VecSplat::None,
                    (true, false) => VecSplat::Right,
                    (false, true) => VecSplat::Left,
                    (false, false) => VecSplat::None,
                };
                self.assign_temp(
                    ty,
                    Rvalue::VectorBinOp {
                        op: *op,
                        lhs: l,
                        rhs: r,
                        splat,
                        ty,
                    },
                )
            }
            HirExpr::Index { base, index, ty } => {
                let v = self.lower_expr(base);
                let i = self.lower_expr(index);
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::Index(v, i, ty))
            }
            HirExpr::IndexUnchecked { base, index, ty } => {
                let b = self.lower_expr(base);
                let i = self.lower_expr(index);
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::IndexUnchecked(b, i, ty))
            }
            HirExpr::PtrFromAddress { addr, ty } => {
                let a = self.lower_expr(addr);
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::IntToPtr { addr: a })
            }
            HirExpr::PtrAddress { value, ty } => {
                let v = self.lower_expr(value);
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::PtrToInt { value: v })
            }
            HirExpr::Atomic {
                op,
                place,
                value,
                expected,
                order,
                elem,
                ty,
            } => {
                // §19/§20: the receiver is a *place* — a projected one is bound by
                // reference so the operation acts on the storage, not on a copy.
                let p = self.place_receiver(place);
                let v = value.as_ref().map(|value| self.lower_expr(value));
                let e = expected.as_ref().map(|value| self.lower_expr(value));
                let of = self.subst_ty(*elem);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::Atomic {
                        op: *op,
                        place: p,
                        value: v,
                        expected: e,
                        order: *order,
                        of,
                    },
                )
            }
            HirExpr::CriticalSection {
                base,
                closure,
                write,
                policy,
                of,
                ty,
            } => {
                // §19: the section locks the *place*'s word and hands the closure the
                // place's protected value, so a projected receiver is bound by
                // reference like the atomic operation's.
                let b = self.place_receiver(base);
                let c = self.lower_expr(closure);
                let of = self.subst_ty(*of);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::CriticalSection {
                        base: b,
                        closure: c,
                        write: *write,
                        policy: *policy,
                        of,
                    },
                )
            }
            HirExpr::PtrRead { value, elem, ty } => {
                let v = self.lower_expr(value);
                let of = self.subst_ty(*elem);
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::PtrRead { value: v, of })
            }
            HirExpr::PtrWrite {
                value,
                stored,
                elem,
                ty,
            } => {
                let v = self.lower_expr(value);
                let of = self.subst_ty(*elem);
                // Consumed (moved into the pointee) exactly as `RawWrite` does.
                let s = self.lower_stored_value(stored);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::PtrWrite {
                        value: v,
                        stored: s,
                        of,
                    },
                )
            }
            HirExpr::PtrOffset {
                value,
                index,
                elem,
                ty,
            } => {
                let v = self.lower_expr(value);
                let i = self.lower_expr(index);
                let of = self.subst_ty(*elem);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::PtrOffset {
                        value: v,
                        index: i,
                        of,
                    },
                )
            }
            HirExpr::Pin { value, of, ty } => {
                // `pin(v)` consumes `v` (Phase 40): the value is moved into the
                // pinned storage, so a later use or a second `pin` is a
                // use-after-move.
                let v = self.lower_operand(value, true);
                let of = self.subst_ty(*of);
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::Pin { value: v, of })
            }
            HirExpr::Relocate { value, of, ty } => {
                // `relocate` consumes its operand (Phase 37 §2/§6.6): a
                // field/element projection must neutralize the source sub-place
                // exactly as `move(obj.f)` does (Phase 28 I2 / Phase 54 §2.7
                // item 2). `lower_operand` alone copies the projection into a
                // `Field` temp that `produced_owned` treats as a borrowed view,
                // so the destination was never a drop obligation (the relocated
                // value leaked) and the source sub-place stayed owned (its drop
                // glue ran on moved-from bytes).
                let v = self.consume_value(value);
                let of = self.subst_ty(*of);
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::Relocate { value: v, of })
            }
            HirExpr::MemCopy {
                dst,
                src,
                count,
                moving,
                elem,
                ty,
            } => {
                let d = self.lower_expr(dst);
                let s = self.lower_expr(src);
                let c = self.lower_expr(count);
                let ty = self.subst_ty(*ty);
                let elem = elem.map(|e| self.subst_ty(e));
                self.assign_temp(
                    ty,
                    Rvalue::MemCopy {
                        dst: d,
                        src: s,
                        count: c,
                        moving: *moving,
                        elem,
                    },
                )
            }
            HirExpr::DropRange {
                of,
                addr,
                count,
                ty,
            } => {
                // Phase 50 I4 (P50-07-R4): typed in-place drop glue; the
                // operation is a statement-like unit rvalue, like `MemCopy`.
                let a = self.lower_expr(addr);
                let c = self.lower_expr(count);
                let of = self.subst_ty(*of);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::DropRange {
                        of,
                        addr: a,
                        count: c,
                    },
                )
            }
            HirExpr::SliceFromParts { ptr, len, ty } => {
                let p = self.lower_expr(ptr);
                let l = self.lower_expr(len);
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::SliceFromParts { ptr: p, len: l, ty })
            }
            HirExpr::SliceTail { base, start, ty } => {
                let b = self.lower_expr(base);
                let s = self.lower_expr(start);
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::SliceTail { base: b, start: s })
            }
            HirExpr::SliceRange {
                base,
                start,
                end,
                ty,
            } => {
                let b = self.lower_expr(base);
                let s = start.as_ref().map(|e| self.lower_expr(e));
                let e = end.as_ref().map(|e| self.lower_expr(e));
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::SliceRange {
                        base: b,
                        start: s,
                        end: e,
                    },
                )
            }
            HirExpr::ColumnAlloc { of, count, ty } => {
                let c = self.lower_expr(count);
                let of = self.subst_ty(*of);
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::ColumnAlloc { of, count: c, ty })
            }
            HirExpr::IndexSet {
                base,
                index,
                value,
                unchecked,
                replaces,
                store_back,
                ty,
            } => {
                let b = self.lower_expr(base);
                let i = self.lower_expr(index);
                let v = self.lower_element_value(value, *store_back);
                let ty = self.subst_ty(*ty);
                if let Some(elem) = replaces {
                    let elem = self.subst_ty(*elem);
                    self.drop_replaced(elem, Rvalue::Index(b.clone(), i.clone(), elem));
                }
                self.assign_temp(
                    ty,
                    Rvalue::IndexSet {
                        base: b,
                        index: i,
                        value: v,
                        unchecked: *unchecked,
                    },
                )
            }
            HirExpr::ColumnPush { base, value, ty } => {
                let b = self.lower_expr(base);
                let v = self.lower_expr(value);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::ColumnPush {
                        base: b,
                        value: v,
                        ty,
                    },
                )
            }
            HirExpr::Call {
                callee,
                args,
                ty,
                span,
            } => match callee {
                Callee::Direct { def, substs } => {
                    let accesses = self.param_access.get(def).cloned().unwrap_or_default();
                    let params = self.instantiated_params(*def, substs);
                    let lowered: Vec<Operand> = args
                        .iter()
                        .enumerate()
                        .map(|(i, a)| {
                            let access = accesses.get(i).copied();
                            let op = self.lower_arg(access, a);
                            self.coerce_arg(access, op, params.get(i).copied())
                        })
                        .collect();
                    let name = self.call_name(*def, substs, *span);
                    let ty = self.subst_ty(*ty);
                    let output = ty::call_output_info(self.cx, self.tables, *def, ty);
                    let ty = self.output_storage_ty(output);
                    self.assign_temp(
                        ty,
                        Rvalue::Call {
                            output_access: output.access,
                            def: *def,
                            name,
                            args: lowered,
                            ty,
                            span: *span,
                        },
                    )
                }
                Callee::Bound { param, name } => {
                    // Bound method on a generic parameter: resolve to the
                    // concrete implementation for this instance's substitution.
                    let concrete = self.subst.get(param).copied().unwrap_or(TyId(0));
                    let concrete = self.cx.resolve(concrete);
                    // A bound call whose monomorphization instantiates the parameter
                    // with an interface *value* type dispatches through that value's
                    // itable: the contract's own slot is what the static bound promised,
                    // which is how a contract-typed value drives a generic adapter
                    // (Phase 24 5.5, Phase 50 I4-R2).
                    if let TyKind::Interface(iface, _) = self.cx.kind(concrete).clone() {
                        let Some(&slot) = self.tables.interface_slots.get(&(iface, name.clone()))
                        else {
                            self.errors.push(
                                diag::Diagnostic::error("E9002", "unresolved bound method call")
                                    .with_primary(
                                        *span,
                                        format!(
                                            "no {name} slot on the contract this value implements"
                                        ),
                                    ),
                            );
                            return Operand::Const(Const::Unit, TyId(0));
                        };
                        // The contract's declared accesses, so a write argument
                        // reaches the callee as its address (the same shape a
                        // static call to the concrete codec passes).
                        let arg_access: Vec<HirAccess> = self
                            .tables
                            .interfaces
                            .get(&iface)
                            .and_then(|info| {
                                info.methods.iter().find(|m| m.name == *name).map(|m| m.def)
                            })
                            .and_then(|def| self.tables.fn_param_defs.get(&def).cloned())
                            .map(|defs| {
                                defs.iter()
                                    .skip(1)
                                    .map(|pd| match self.tables.binding_access.get(pd) {
                                        Some(Some(access)) => hir_access_of(*access),
                                        _ => HirAccess::Read,
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        let recv = args
                            .first()
                            .map(|a| self.lower_expr(a))
                            .unwrap_or(Operand::Const(Const::Unit, TyId(0)));
                        let rest: Vec<Operand> =
                            args.iter().skip(1).map(|a| self.lower_expr(a)).collect();
                        let ty = self.subst_ty(*ty);
                        // Phase 41 rev 13: a slot that returns a place yields a `Ptr<T>`.
                        let slot_def = ty::tables::interface_method_def(self.tables, iface, slot);
                        // Phase 41 §4.1: a `read`/`write` result is a view of the
                        // receiver whatever the dispatch form is.
                        let view = slot_def.is_some_and(|def| self.declared_view_call(def, ty));
                        let ty = match slot_def {
                            Some(def) => self.call_result_ty(def, ty),
                            None => ty,
                        };
                        return self.assign_temp(
                            ty,
                            Rvalue::InterfaceCall {
                                recv,
                                slot,
                                args: rest,
                                arg_access,
                                ty,
                                view,
                            },
                        );
                    }
                    let def = match self.cx.kind(concrete).clone() {
                        TyKind::Struct(d, _) | TyKind::Enum(d, _) | TyKind::Class(d, _) => {
                            self.methods.get(&(d, name.clone())).copied()
                        }
                        // Phase 50 §3.2/§3.5: a primitive receiver implements
                        // the v1 protocols through the seeded `BuiltinType` def
                        // its `implements` block is declared on, so the
                        // monomorphized bound call resolves to that method. The
                        // primitive carries no substitution, so the instance
                        // key stays empty below.
                        kind => ty::builtin_type_def(self.defs, &kind)
                            .and_then(|d| self.methods.get(&(d, name.clone())).copied()),
                    };
                    let Some(def) = def else {
                        // A default method the implementer does not override (a default body
                        // that calls another default of its own interface): call the
                        // monomorphized default instance for this receiver, the one the
                        // implementer's seeds already generate.
                        if let Some(method) = self.implementer_default(concrete, name) {
                            let key = (method, GenericArgs::types_only(vec![concrete]));
                            let callee_name = self.instance_name(method, key.1.clone(), *span);
                            let accesses =
                                self.param_access.get(&method).cloned().unwrap_or_default();
                            let lowered: Vec<Operand> = args
                                .iter()
                                .enumerate()
                                .map(|(i, a)| self.lower_arg(accesses.get(i).copied(), a))
                                .collect();
                            let ty = self.subst_ty(*ty);
                            let output = ty::call_output_info(self.cx, self.tables, method, ty);
                            let ty = self.output_storage_ty(output);
                            return self.assign_temp(
                                ty,
                                Rvalue::Call {
                                    output_access: output.access,
                                    def: method,
                                    name: callee_name,
                                    args: lowered,
                                    ty,
                                    span: *span,
                                },
                            );
                        }
                        self.errors.push(
                            diag::Diagnostic::error("E9002", "unresolved bound method call")
                                .with_primary(
                                    *span,
                                    format!("the concrete type has no {name} method"),
                                ),
                        );
                        return Operand::Const(Const::Unit, TyId(0));
                    };
                    let accesses = self.param_access.get(&def).cloned().unwrap_or_default();
                    let lowered: Vec<Operand> = args
                        .iter()
                        .enumerate()
                        .map(|(i, a)| self.lower_arg(accesses.get(i).copied(), a))
                        .collect();
                    // A generic class's method takes the class arguments as its leading
                    // generics (C2), so a bound call on an instance names that instance.
                    // A generic struct or enum implementer is the same case: its method
                    // instance is keyed by the receiver's arguments (A50-owning-storage-12).
                    let method_args = match self.cx.kind(concrete).clone() {
                        TyKind::Class(_, class_args)
                        | TyKind::Struct(_, class_args)
                        | TyKind::Enum(_, class_args) => GenericArgs {
                            types: class_args
                                .types
                                .iter()
                                .map(|t| self.cx.resolve(*t))
                                .collect(),
                            consts: class_args.consts.clone(),
                        },
                        _ => GenericArgs::types_only(Vec::new()),
                    };
                    let name = self.call_name(def, &method_args, *span);
                    let ty = self.subst_ty(*ty);
                    let output = ty::call_output_info(self.cx, self.tables, def, ty);
                    let ty = self.output_storage_ty(output);
                    self.assign_temp(
                        ty,
                        Rvalue::Call {
                            output_access: output.access,
                            def,
                            name,
                            args: lowered,
                            ty,
                            span: *span,
                        },
                    )
                }
                Callee::Default {
                    def,
                    for_type,
                    method_substs,
                } => {
                    // Interface default method instantiated for a concrete type:
                    // call the monomorphized instance `tn_f{def}_{i}`. The
                    // substitution order is the method's own generics followed by
                    // `Self` (the receiver), matching HIR `lower_method`.
                    let substs: Vec<TyId> = method_substs
                        .iter()
                        .cloned()
                        .chain(std::iter::once(*for_type))
                        .collect();
                    let key = (*def, GenericArgs::types_only(substs));
                    let name = self.instance_name(*def, key.1.clone(), *span);
                    let accesses = self.param_access.get(def).cloned().unwrap_or_default();
                    let lowered: Vec<Operand> = args
                        .iter()
                        .enumerate()
                        .map(|(i, a)| self.lower_arg(accesses.get(i).copied(), a))
                        .collect();
                    let ty = self.subst_ty(*ty);
                    let output = ty::call_output_info(self.cx, self.tables, *def, ty);
                    let ty = self.output_storage_ty(output);
                    self.assign_temp(
                        ty,
                        Rvalue::Call {
                            output_access: output.access,
                            def: *def,
                            name,
                            args: lowered,
                            ty,
                            span: *span,
                        },
                    )
                }
                Callee::Virtual { slot, place } => {
                    let recv_ty = args
                        .first()
                        .map(|a| self.subst_ty(hir::expr_type(a)))
                        .unwrap_or(TyId(0));
                    let def =
                        ty::tables::dynamic_method_def(self.cx, self.tables, recv_ty, *slot, false);
                    let recv = args
                        .first()
                        .map(|a| self.lower_expr(a))
                        .unwrap_or(Operand::Const(Const::Unit, TyId(0)));
                    let rest: Vec<Operand> =
                        args.iter().skip(1).map(|a| self.lower_expr(a)).collect();
                    let ty = self.subst_ty(*ty);
                    // Phase 41 §4.1: the slot's declared result decides whether the
                    // call yields a view, exactly as a static call to the same method.
                    let view = !*place && def.is_some_and(|def| self.declared_view_call(def, ty));
                    let ty = if *place {
                        self.cx.mk(TyKind::Ptr(ty))
                    } else {
                        ty
                    };
                    self.assign_temp(
                        ty,
                        Rvalue::VirtualCall {
                            recv,
                            slot: *slot,
                            args: rest,
                            ty,
                            view,
                        },
                    )
                }
                Callee::Interface {
                    slot,
                    arg_access,
                    place,
                } => {
                    let recv_ty = args
                        .first()
                        .map(|a| self.subst_ty(hir::expr_type(a)))
                        .unwrap_or(TyId(0));
                    let def =
                        ty::tables::dynamic_method_def(self.cx, self.tables, recv_ty, *slot, true);
                    let recv = args
                        .first()
                        .map(|a| self.lower_expr(a))
                        .unwrap_or(Operand::Const(Const::Unit, TyId(0)));
                    // The operands are values, as on the static path; the
                    // backends take an address for a by-reference (write)
                    // contract parameter.
                    let rest: Vec<Operand> =
                        args.iter().skip(1).map(|a| self.lower_expr(a)).collect();
                    let ty = self.subst_ty(*ty);
                    let view = !*place && def.is_some_and(|def| self.declared_view_call(def, ty));
                    let ty = if *place {
                        self.cx.mk(TyKind::Ptr(ty))
                    } else {
                        ty
                    };
                    self.assign_temp(
                        ty,
                        Rvalue::InterfaceCall {
                            recv,
                            slot: *slot,
                            args: rest,
                            arg_access: arg_access.clone(),
                            ty,
                            view,
                        },
                    )
                }
                Callee::BuiltinPrint => {
                    self.note_stmt_span(*span);
                    let ty = self.subst_ty(*ty);
                    if let Some(arg) = args.first() {
                        let value = self.lower_expr(arg);
                        let temp = self.temp(ty);
                        self.push(Stmt::Assign(temp, Rvalue::Print(value)));
                    }
                    Operand::Const(Const::Unit, ty)
                }
                Callee::BuiltinPrintln => {
                    self.note_stmt_span(*span);
                    let ty = self.subst_ty(*ty);
                    if let Some(arg) = args.first() {
                        let value = self.lower_expr(arg);
                        let temp = self.temp(ty);
                        self.push(Stmt::Assign(temp, Rvalue::Println(value)));
                    }
                    Operand::Const(Const::Unit, ty)
                }
                Callee::Indirect(expr) => {
                    let callee = self.lower_expr(expr);
                    // Phase 47 increment F.2: the callee is a function *value*, so its
                    // parameter access comes from its type (`function(write T) -> R`). A
                    // by-reference parameter receives the argument as a place, exactly as a
                    // declared parameter does; without this a function value could only ever
                    // be called with by-value arguments.
                    let accesses: Vec<Option<HirAccess>> =
                        match self.cx.kind(self.cx.resolve(hir::expr_type(expr))).clone() {
                            ty::TyKind::Func(sig) => sig
                                .param_access
                                .iter()
                                .map(|access| Some(hir_access_of(*access)))
                                .collect(),
                            _ => Vec::new(),
                        };
                    let params: Vec<TyId> =
                        match self.cx.kind(self.cx.resolve(hir::expr_type(expr))).clone() {
                            ty::TyKind::Func(sig) => sig.params,
                            _ => Vec::new(),
                        };
                    let lowered: Vec<Operand> = args
                        .iter()
                        .enumerate()
                        .map(|(index, arg)| {
                            let access = accesses.get(index).copied().flatten();
                            let op = self.lower_arg(access, arg);
                            self.coerce_arg(access, op, params.get(index).copied())
                        })
                        .collect();
                    let ty = self.subst_ty(*ty);
                    self.assign_temp(
                        ty,
                        Rvalue::CallClosure {
                            callee,
                            args: lowered,
                            ty,
                        },
                    )
                }
            },
            HirExpr::StructCtor {
                def,
                args,
                ty,
                span,
            } => {
                let mut lowered: Vec<Operand> =
                    args.iter().map(|a| self.lower_operand(a, true)).collect();
                let ty = self.subst_ty(*ty);
                let fields: Vec<TyId> =
                    ty::type_fields_of(self.cx, self.tables, self.struct_instances, ty)
                        .into_iter()
                        .map(|(_, t)| t)
                        .collect();
                for (op, field_ty) in lowered.iter_mut().zip(fields.iter()) {
                    *op = self.coerce_ctor_field(op.clone(), *field_ty);
                }
                self.assign_temp_at(
                    ty,
                    Rvalue::StructCtor {
                        def: *def,
                        args: lowered,
                        ty,
                    },
                    *span,
                )
            }
            HirExpr::Array { elems, ty, span } => {
                let lowered: Vec<Operand> =
                    elems.iter().map(|e| self.lower_operand(e, true)).collect();
                let ty = self.subst_ty(*ty);
                self.assign_temp_at(ty, Rvalue::ArrayCtor { elems: lowered, ty }, *span)
            }
            HirExpr::ArrayRepeat {
                value,
                count,
                ty,
                span,
            } => {
                let value = self.lower_operand(value, true);
                let ty = self.subst_ty(*ty);
                // Bound interface calls can select a generic implementation only
                // after type checking. Never duplicate an owning element there.
                if let TyKind::Array(elem, _) = self.cx.kind(self.cx.resolve(ty)) {
                    if !ty::type_copyable_of(self.cx, self.tables, self.struct_instances, *elem) {
                        self.errors.push(
                            diag::Diagnostic::error(
                                "E5411",
                                "array repetition requires a Copyable element",
                            )
                            .with_primary(*span, "this specialization owns its elements"),
                        );
                    }
                }
                self.assign_temp_at(
                    ty,
                    Rvalue::ArrayRepeat {
                        value,
                        count: match self.cx.kind(self.cx.resolve(ty)) {
                            TyKind::Array(_, term) => ty::const_generic::as_usize(term)
                                .and_then(|n| u64::try_from(n).ok())
                                .unwrap_or(*count),
                            _ => *count,
                        },
                        ty,
                    },
                    *span,
                )
            }
            HirExpr::Tuple { elems, ty } => {
                let lowered: Vec<Operand> =
                    elems.iter().map(|e| self.lower_operand(e, true)).collect();
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::TupleCtor { elems: lowered, ty })
            }
            HirExpr::TupleField {
                value, index, ty, ..
            } => {
                let lowered = self.lower_expr(value);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::TupleField {
                        value: lowered,
                        index: *index,
                        ty,
                    },
                )
            }
            HirExpr::InterfaceCtor { value, iface, ty } => {
                let lowered = self.lower_operand(value, true);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::InterfaceCtor {
                        value: lowered,
                        iface: *iface,
                        ty,
                    },
                )
            }
            HirExpr::MaybeCtor { some, value, ty } => {
                let lowered = value.as_ref().map(|v| self.lower_operand(v, true));
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::MaybeCtor {
                        some: *some,
                        value: lowered,
                        ty,
                    },
                )
            }
            HirExpr::TryCast {
                value,
                from,
                to,
                ty,
            } => {
                // Phase 52 52B (P52-03/P52-09): the exact checked conversion, so
                // `some` is selected precisely when the value lies in the target's
                // range and `none` otherwise — never a truncation, at any width.
                // Which bounds need a test follows from the reachable ranges: a
                // narrower target always loses some source values, while at an
                // equal or wider width only the sign can put one out of range (a
                // signed source below an unsigned target's `MIN`, or an unsigned
                // source above a signed target's `MAX`). An operand of a different
                // width keeps its source type here; the backends convert it at the
                // payload store.
                let ty = self.subst_ty(*ty);
                let to = self.subst_ty(*to);
                let from = self.subst_ty(*from);
                // A downcast *views* the same object, so a class source is read, not
                // consumed (§48 keeps the access and ownership mode, and the operand
                // stays usable); every other source is a value the conversion takes.
                // A52-12: an `unknown` source is read the same way - the downcast compares the
                // box's `TypeInfo` and copies the payload out, so the box stays owned by the
                // operand (`unknown` is not `Copyable`, and a consuming read would move it).
                let borrows = matches!(
                    self.cx.kind(self.cx.resolve(from)),
                    TyKind::Class(..) | TyKind::Interface(..) | TyKind::Unknown
                );
                let v = self.lower_operand(value, !borrows);
                let bool_ty = self.cx.bool();
                let result = self.temp(ty);
                if matches!(self.cx.kind(self.cx.resolve(from)), TyKind::Unknown) {
                    // Phase 52 (`unknown`): the checked downcast reads the box's
                    // `TypeInfo` identity (the same comparison `is` performs) and
                    // copies the payload out; the box itself stays owned by `v`.
                    let cond = self.assign_temp(
                        bool_ty,
                        Rvalue::Is {
                            value: v.clone(),
                            target: to,
                            ty: bool_ty,
                        },
                    );
                    let payload = self.assign_temp(
                        to,
                        Rvalue::UnknownPayload {
                            value: v.clone(),
                            of: to,
                            ty: to,
                        },
                    );
                    let some_block = self.new_block();
                    let none_block = self.new_block();
                    let join_block = self.new_block();
                    self.set_term(Terminator::Branch {
                        cond,
                        then_block: some_block,
                        else_block: none_block,
                    });
                    self.switch_to(some_block);
                    self.push(Stmt::Assign(
                        result,
                        Rvalue::MaybeCtor {
                            some: true,
                            value: Some(payload),
                            ty,
                        },
                    ));
                    self.set_term(Terminator::Goto(join_block));
                    self.switch_to(none_block);
                    self.push(Stmt::Assign(
                        result,
                        Rvalue::MaybeCtor {
                            some: false,
                            value: None,
                            ty,
                        },
                    ));
                    self.set_term(Terminator::Goto(join_block));
                    self.switch_to(join_block);
                    return Operand::Copy(result);
                }
                if matches!(self.cx.kind(self.cx.resolve(from)), TyKind::Interface(..)) {
                    // Phase 52 52C §49: the checked downcast from an interface value. The
                    // decision is the `is` test that already reads the value's itable —
                    // which identifies the concrete type — and the result is the object
                    // that value carries: its data pointer, a class handle, so §48's
                    // access mode carries over.
                    let cond = self.assign_temp(
                        bool_ty,
                        Rvalue::Is {
                            value: v.clone(),
                            target: to,
                            ty: bool_ty,
                        },
                    );
                    let payload = self.assign_temp(
                        to,
                        Rvalue::InterfaceData {
                            value: v.clone(),
                            ty: to,
                        },
                    );
                    let some_block = self.new_block();
                    let none_block = self.new_block();
                    let join_block = self.new_block();
                    self.set_term(Terminator::Branch {
                        cond,
                        then_block: some_block,
                        else_block: none_block,
                    });
                    self.switch_to(some_block);
                    self.push(Stmt::Assign(
                        result,
                        Rvalue::MaybeCtor {
                            some: true,
                            value: Some(payload),
                            ty,
                        },
                    ));
                    self.set_term(Terminator::Goto(join_block));
                    self.switch_to(none_block);
                    self.push(Stmt::Assign(
                        result,
                        Rvalue::MaybeCtor {
                            some: false,
                            value: None,
                            ty,
                        },
                    ));
                    self.set_term(Terminator::Goto(join_block));
                    self.switch_to(join_block);
                    return Operand::Copy(result);
                }
                if matches!(self.cx.kind(self.cx.resolve(from)), TyKind::Class(..)) {
                    // The payload is the value itself: a class target holds the same
                    // object, so the result keeps the operand's access and ownership mode
                    // and no copy of a `NeedsDrop` payload appears (§48).
                    let payload = v.clone();
                    // 52C (§47–§48): the checked downcast. The identity is the one the
                    // `is` test already compares — a class object's header vtable against
                    // the candidate vtables of the target — and the value itself is kept,
                    // so the result has the same access and ownership mode. A pair the
                    // compiler can decide needs no runtime test: a target the source
                    // already is (an upcast, or an interface it implements) is always
                    // `some`, and one it can never be is always `none`.
                    let folded = match (
                        self.cx.kind(self.cx.resolve(from)).clone(),
                        self.cx.kind(self.cx.resolve(to)).clone(),
                    ) {
                        (TyKind::Class(cdef, _), TyKind::Class(tdef, _)) => {
                            if ty::is_subclass(self.tables, cdef, tdef) {
                                Some(true)
                            } else if ty::is_subclass(self.tables, tdef, cdef) {
                                None
                            } else {
                                Some(false)
                            }
                        }
                        (TyKind::Class(cdef, _), TyKind::Interface(idef, _)) => {
                            if ty::implements_interface(self.tables, cdef, idef) {
                                Some(true)
                            } else {
                                None
                            }
                        }
                        _ => Some(false),
                    };
                    match folded {
                        Some(known) => self.push(Stmt::Assign(
                            result,
                            Rvalue::MaybeCtor {
                                some: known,
                                value: if known { Some(payload) } else { None },
                                ty,
                            },
                        )),
                        None => {
                            let cond = self.assign_temp(
                                bool_ty,
                                Rvalue::Is {
                                    value: v.clone(),
                                    target: to,
                                    ty: bool_ty,
                                },
                            );
                            let some_block = self.new_block();
                            let none_block = self.new_block();
                            let join_block = self.new_block();
                            self.set_term(Terminator::Branch {
                                cond,
                                then_block: some_block,
                                else_block: none_block,
                            });
                            self.switch_to(some_block);
                            self.push(Stmt::Assign(
                                result,
                                Rvalue::MaybeCtor {
                                    some: true,
                                    value: Some(payload),
                                    ty,
                                },
                            ));
                            self.set_term(Terminator::Goto(join_block));
                            self.switch_to(none_block);
                            self.push(Stmt::Assign(
                                result,
                                Rvalue::MaybeCtor {
                                    some: false,
                                    value: None,
                                    ty,
                                },
                            ));
                            self.set_term(Terminator::Goto(join_block));
                            self.switch_to(join_block);
                        }
                    }
                    return Operand::Copy(result);
                }
                let from_float = matches!(self.cx.kind(self.cx.resolve(from)), TyKind::Float(_));
                if from_float || matches!(self.cx.kind(self.cx.resolve(to)), TyKind::Float(_)) {
                    // 52B §19/§37: every pair with a floating-point *target*. §19's
                    // float half: a resize is exact exactly when it reproduces the
                    // value (`f64(f32(0.1_f64))` is not `0.1_f64`, so `none`), which
                    // also settles NaN, since a NaN is equal to nothing. An integer
                    // target additionally needs an integral value inside its range: the
                    // bounds are the exact powers of two about the target, and the
                    // strict upper bound excludes the first unrepresentable value
                    // (`128` for `i8`). §37's integer source is the mirror image and is
                    // handled below.
                    let to_float = matches!(self.cx.kind(self.cx.resolve(to)), TyKind::Float(_));
                    let some_block = self.new_block();
                    let none_block = self.new_block();
                    let join_block = self.new_block();
                    let payload = if !from_float {
                        // 52B §37: the *exact* integer-to-float conversion, the direction
                        // §37 requires for the pairs whose whole domain is not exactly
                        // representable (`i32 → f32`, `i64 → f64`, `u64 → f64`). §19's
                        // test is the resize's: convert, then require the value to come
                        // back as the same integer. `(F)v` is within half an ULP of `v`,
                        // so the only value the back-conversion cannot take is the
                        // source's own power-of-two limit — which is a rounding of the
                        // source's `MAX` — and that limit is exactly representable in
                        // the target, so one strict test keeps the `fptosi`/`fptoui`
                        // clear of the range LLVM leaves poison.
                        let from_bits = self.int_bits(from);
                        let from_signed =
                            matches!(self.cx.kind(self.cx.resolve(from)), TyKind::Int(_));
                        let limit = if from_signed {
                            2.0f64.powi(from_bits as i32 - 1)
                        } else {
                            2.0f64.powi(from_bits as i32)
                        };
                        let converted = self.assign_temp(
                            to,
                            Rvalue::IntToFloat {
                                value: v.clone(),
                                ty: to,
                            },
                        );
                        let in_range = self.assign_temp(
                            bool_ty,
                            Rvalue::Binary(
                                BinOp::Lt,
                                converted.clone(),
                                Operand::Const(Const::Float(limit), to),
                            ),
                        );
                        let back_test = self.new_block();
                        self.set_term(Terminator::Branch {
                            cond: in_range,
                            then_block: back_test,
                            else_block: none_block,
                        });
                        self.switch_to(back_test);
                        let back = self.assign_temp(
                            from,
                            Rvalue::FloatToInt {
                                value: converted.clone(),
                                ty: from,
                            },
                        );
                        let exact =
                            self.assign_temp(bool_ty, Rvalue::Binary(BinOp::Eq, back, v.clone()));
                        self.set_term(Terminator::Branch {
                            cond: exact,
                            then_block: some_block,
                            else_block: none_block,
                        });
                        converted
                    } else if to_float {
                        let converted = self.assign_temp(
                            to,
                            Rvalue::FloatResize {
                                value: v.clone(),
                                ty: to,
                            },
                        );
                        let back = self.assign_temp(
                            from,
                            Rvalue::FloatResize {
                                value: converted.clone(),
                                ty: from,
                            },
                        );
                        let cond =
                            self.assign_temp(bool_ty, Rvalue::Binary(BinOp::Eq, back, v.clone()));
                        self.set_term(Terminator::Branch {
                            cond,
                            then_block: some_block,
                            else_block: none_block,
                        });
                        converted
                    } else {
                        let to_bits = self.int_bits(to);
                        let to_signed = matches!(self.cx.kind(self.cx.resolve(to)), TyKind::Int(_));
                        let bound = 2.0f64.powi(to_bits as i32 - 1);
                        let (low, high) = if to_signed {
                            (-bound, bound)
                        } else {
                            (0.0, bound * 2.0)
                        };
                        let floored = self.assign_temp(
                            from,
                            Rvalue::MathUnary {
                                op: hir::MathUnaryOp::Floor,
                                value: v.clone(),
                                ty: from,
                            },
                        );
                        let integral = self
                            .assign_temp(bool_ty, Rvalue::Binary(BinOp::Eq, v.clone(), floored));
                        let low_test = self.new_block();
                        self.set_term(Terminator::Branch {
                            cond: integral,
                            then_block: low_test,
                            else_block: none_block,
                        });
                        self.switch_to(low_test);
                        let above_low = self.assign_temp(
                            bool_ty,
                            Rvalue::Binary(
                                BinOp::Ge,
                                v.clone(),
                                Operand::Const(Const::Float(low), from),
                            ),
                        );
                        let high_test = self.new_block();
                        self.set_term(Terminator::Branch {
                            cond: above_low,
                            then_block: high_test,
                            else_block: none_block,
                        });
                        self.switch_to(high_test);
                        let below_high = self.assign_temp(
                            bool_ty,
                            Rvalue::Binary(
                                BinOp::Lt,
                                v.clone(),
                                Operand::Const(Const::Float(high), from),
                            ),
                        );
                        let converted = self.assign_temp(
                            to,
                            Rvalue::FloatToInt {
                                value: v.clone(),
                                ty: to,
                            },
                        );
                        self.set_term(Terminator::Branch {
                            cond: below_high,
                            then_block: some_block,
                            else_block: none_block,
                        });
                        converted
                    };
                    self.switch_to(some_block);
                    self.push(Stmt::Assign(
                        result,
                        Rvalue::MaybeCtor {
                            some: true,
                            value: Some(payload),
                            ty,
                        },
                    ));
                    self.set_term(Terminator::Goto(join_block));
                    self.switch_to(none_block);
                    self.push(Stmt::Assign(
                        result,
                        Rvalue::MaybeCtor {
                            some: false,
                            value: None,
                            ty,
                        },
                    ));
                    self.set_term(Terminator::Goto(join_block));
                    self.switch_to(join_block);
                    return Operand::Copy(result);
                }
                let from_signed = matches!(self.cx.kind(self.cx.resolve(from)), TyKind::Int(_));
                let enum_target = match self.cx.kind(self.cx.resolve(to)).clone() {
                    TyKind::Enum(def, _) if ty::enum_repr(self.tables, def).is_some() => Some(def),
                    _ => None,
                };
                if let Some(def) = enum_target {
                    // Phase 52 52B (§52–53): the checked representation → enum
                    // conversion, so `some` is membership in the enum's discriminants
                    // and the stored payload is the representation itself (a `@repr`
                    // enum is a scalar of that representation). A discriminant the
                    // source type cannot hold is unreachable from it and needs no test.
                    let from_bits = self.int_bits(from);
                    let from_signed = matches!(self.cx.kind(self.cx.resolve(from)), TyKind::Int(_));
                    let mut reachable: Vec<i64> = Vec::new();
                    for variant in self
                        .tables
                        .enum_variants
                        .get(&def)
                        .cloned()
                        .unwrap_or_default()
                    {
                        let disc = ty::enum_discriminant(self.defs, self.tables, variant) as i64;
                        let fits = if from_bits == 0 {
                            false
                        } else if from_signed {
                            from_bits >= 64 || disc < (1i64 << (from_bits - 1))
                        } else {
                            from_bits >= 64 || (disc as u64) < (1u64 << from_bits)
                        };
                        if fits {
                            reachable.push(disc);
                        }
                    }
                    if reachable.is_empty() {
                        // No discriminant is reachable from the source type.
                        self.push(Stmt::Assign(
                            result,
                            Rvalue::MaybeCtor {
                                some: false,
                                value: None,
                                ty,
                            },
                        ));
                        return Operand::Copy(result);
                    }
                    let some_block = self.new_block();
                    let none_block = self.new_block();
                    let join_block = self.new_block();
                    for (index, disc) in reachable.iter().enumerate() {
                        let cond = self.assign_temp(
                            bool_ty,
                            Rvalue::Binary(
                                BinOp::Eq,
                                v.clone(),
                                Operand::Const(Const::Int(*disc), from),
                            ),
                        );
                        let last = index + 1 == reachable.len();
                        let next = if last { none_block } else { self.new_block() };
                        self.set_term(Terminator::Branch {
                            cond,
                            then_block: some_block,
                            else_block: next,
                        });
                        if !last {
                            self.switch_to(next);
                        }
                    }
                    self.switch_to(some_block);
                    self.push(Stmt::Assign(
                        result,
                        Rvalue::MaybeCtor {
                            some: true,
                            value: Some(v),
                            ty,
                        },
                    ));
                    self.set_term(Terminator::Goto(join_block));
                    self.switch_to(none_block);
                    self.push(Stmt::Assign(
                        result,
                        Rvalue::MaybeCtor {
                            some: false,
                            value: None,
                            ty,
                        },
                    ));
                    self.set_term(Terminator::Goto(join_block));
                    self.switch_to(join_block);
                    return Operand::Copy(result);
                }
                let to_signed = matches!(self.cx.kind(self.cx.resolve(to)), TyKind::Int(_));
                let to_bits = self.int_bits(to);
                let narrows = to_bits < self.int_bits(from);
                let test_min = from_signed && (narrows || !to_signed);
                let test_max = narrows || (!from_signed && to_signed);
                if !test_min && !test_max {
                    let payload = self.exact_payload(v, to);
                    self.push(Stmt::Assign(
                        result,
                        Rvalue::MaybeCtor {
                            some: true,
                            value: Some(payload),
                            ty,
                        },
                    ));
                } else {
                    // Each bound the source can leave gets its own test, and a
                    // failed one is the `none` arm. The bounds are expressed in
                    // the source type, so a comparison never mixes widths.
                    let some_block = self.new_block();
                    let none_block = self.new_block();
                    let join_block = self.new_block();
                    let after_min = if test_max {
                        self.new_block()
                    } else {
                        some_block
                    };
                    if test_min {
                        // The target's `MIN`: `-2^(bits-1)` when it is signed, and
                        // `0` otherwise.
                        let min = if to_signed {
                            i64::MIN >> (64 - to_bits)
                        } else {
                            0
                        };
                        let cond = self.assign_temp(
                            bool_ty,
                            Rvalue::Binary(
                                BinOp::Ge,
                                v.clone(),
                                Operand::Const(Const::Int(min), from),
                            ),
                        );
                        self.set_term(Terminator::Branch {
                            cond,
                            then_block: after_min,
                            else_block: none_block,
                        });
                        self.switch_to(after_min);
                    }
                    if test_max {
                        // The target's `MAX`: `2^(bits-1) - 1` when it is signed,
                        // and `2^bits - 1` otherwise.
                        let max = if to_signed {
                            i64::MAX >> (64 - to_bits)
                        } else {
                            (u64::MAX >> (64 - to_bits)) as i64
                        };
                        let cond = self.assign_temp(
                            bool_ty,
                            Rvalue::Binary(
                                BinOp::Le,
                                v.clone(),
                                Operand::Const(Const::Int(max), from),
                            ),
                        );
                        self.set_term(Terminator::Branch {
                            cond,
                            then_block: some_block,
                            else_block: none_block,
                        });
                    }
                    self.switch_to(some_block);
                    let payload = self.exact_payload(v, to);
                    self.push(Stmt::Assign(
                        result,
                        Rvalue::MaybeCtor {
                            some: true,
                            value: Some(payload),
                            ty,
                        },
                    ));
                    self.set_term(Terminator::Goto(join_block));
                    self.switch_to(none_block);
                    self.push(Stmt::Assign(
                        result,
                        Rvalue::MaybeCtor {
                            some: false,
                            value: None,
                            ty,
                        },
                    ));
                    self.set_term(Terminator::Goto(join_block));
                    self.switch_to(join_block);
                }
                Operand::Copy(result)
            }
            HirExpr::WrappingCast { value, ty } => {
                // Phase 52 52B (§24): the modular conversion, so the conversion *is*
                // the operation — there is no exactness test and no `none` arm.
                let v = self.lower_operand(value, true);
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::IntWrap { value: v, ty })
            }
            HirExpr::SaturatingCast { value, ty } => {
                // Phase 52 52B (§29): the clamping conversion. A bound needs a test
                // only where it lies inside the *source* range — a widening never
                // clamps, and an equal-or-wider sign change clamps on one side —
                // which is also exactly where that bound's value fits the source
                // type, so neither comparison needs a wider constant.
                let v = self.lower_operand(value, true);
                let ty = self.subst_ty(*ty);
                let bool_ty = self.cx.bool();
                let from = self.operand_ty(&v);
                if matches!(self.cx.kind(self.cx.resolve(from)), TyKind::Float(_)) {
                    // §31's float half: `+Infinity` clamps to the target's `MAX` and
                    // `-Infinity` to its `MIN`, a value below an unsigned target's `0`
                    // clamps to `0`, and a fraction is dropped toward zero by the
                    // conversion itself (§30 keeps the fraction policy the caller's and
                    // §33 keeps mathematical rounding out of it). The design leaves NaN
                    // open between `0` and a rejection; recorded assumption: `0`, since
                    // §23 makes this cast total and §31 notes that `0` is the choice that
                    // does. A NaN is the one value unequal to itself, so it is tested
                    // first.
                    let to_signed = matches!(self.cx.kind(self.cx.resolve(ty)), TyKind::Int(_));
                    let to_bits = self.int_bits(ty);
                    let bound = 2.0f64.powi(to_bits as i32 - 1);
                    let (low, high) = if to_signed {
                        (-bound, bound)
                    } else {
                        (0.0, bound * 2.0)
                    };
                    let min_value = if to_signed {
                        i64::MIN >> (64 - to_bits)
                    } else {
                        0
                    };
                    let max_value = if to_signed {
                        i64::MAX >> (64 - to_bits)
                    } else {
                        (u64::MAX >> (64 - to_bits)) as i64
                    };
                    let result = self.temp(ty);
                    let join_block = self.new_block();
                    let nan_block = self.new_block();
                    let high_test = self.new_block();
                    let high_block = self.new_block();
                    let low_test = self.new_block();
                    let low_block = self.new_block();
                    let in_range = self.new_block();
                    let nan =
                        self.assign_temp(bool_ty, Rvalue::Binary(BinOp::Ne, v.clone(), v.clone()));
                    self.set_term(Terminator::Branch {
                        cond: nan,
                        then_block: nan_block,
                        else_block: high_test,
                    });
                    self.switch_to(nan_block);
                    self.push(Stmt::Assign(
                        result,
                        Rvalue::Use(Operand::Const(Const::Int(0), ty)),
                    ));
                    self.set_term(Terminator::Goto(join_block));
                    self.switch_to(high_test);
                    let above = self.assign_temp(
                        bool_ty,
                        Rvalue::Binary(
                            BinOp::Ge,
                            v.clone(),
                            Operand::Const(Const::Float(high), from),
                        ),
                    );
                    self.set_term(Terminator::Branch {
                        cond: above,
                        then_block: high_block,
                        else_block: low_test,
                    });
                    self.switch_to(high_block);
                    self.push(Stmt::Assign(
                        result,
                        Rvalue::Use(Operand::Const(Const::Int(max_value), ty)),
                    ));
                    self.set_term(Terminator::Goto(join_block));
                    self.switch_to(low_test);
                    let below = self.assign_temp(
                        bool_ty,
                        Rvalue::Binary(
                            BinOp::Le,
                            v.clone(),
                            Operand::Const(Const::Float(low), from),
                        ),
                    );
                    self.set_term(Terminator::Branch {
                        cond: below,
                        then_block: low_block,
                        else_block: in_range,
                    });
                    self.switch_to(low_block);
                    self.push(Stmt::Assign(
                        result,
                        Rvalue::Use(Operand::Const(Const::Int(min_value), ty)),
                    ));
                    self.set_term(Terminator::Goto(join_block));
                    self.switch_to(in_range);
                    self.push(Stmt::Assign(
                        result,
                        Rvalue::FloatToInt {
                            value: v.clone(),
                            ty,
                        },
                    ));
                    self.set_term(Terminator::Goto(join_block));
                    self.switch_to(join_block);
                    return Operand::Copy(result);
                }
                let from_signed = matches!(self.cx.kind(self.cx.resolve(from)), TyKind::Int(_));
                let to_signed = matches!(self.cx.kind(self.cx.resolve(ty)), TyKind::Int(_));
                let from_bits = self.int_bits(from);
                let to_bits = self.int_bits(ty);
                let narrows = to_bits < from_bits;
                let clamp_low = from_signed && (!to_signed || narrows);
                let clamp_high = narrows || (!from_signed && to_signed && to_bits <= from_bits);
                if !clamp_low && !clamp_high {
                    // The whole source range fits the target: the value converts.
                    self.assign_temp(ty, Rvalue::IntWrap { value: v, ty })
                } else {
                    let join_block = self.new_block();
                    let in_range = self.new_block();
                    let result = self.temp(ty);
                    let after_low = if clamp_low && clamp_high {
                        Some(self.new_block())
                    } else {
                        None
                    };
                    if clamp_low {
                        // Everything below the target's `MIN` becomes that bound.
                        let min = if to_signed {
                            i64::MIN >> (64 - to_bits)
                        } else {
                            0
                        };
                        let low_block = self.new_block();
                        let cond = self.assign_temp(
                            bool_ty,
                            Rvalue::Binary(
                                BinOp::Lt,
                                v.clone(),
                                Operand::Const(Const::Int(min), from),
                            ),
                        );
                        self.set_term(Terminator::Branch {
                            cond,
                            then_block: low_block,
                            else_block: after_low.unwrap_or(in_range),
                        });
                        self.switch_to(low_block);
                        self.push(Stmt::Assign(
                            result,
                            Rvalue::Use(Operand::Const(Const::Int(min), ty)),
                        ));
                        self.set_term(Terminator::Goto(join_block));
                        self.switch_to(after_low.unwrap_or(in_range));
                    }
                    if clamp_high {
                        // Everything above the target's `MAX` becomes that bound.
                        let max = if to_signed {
                            i64::MAX >> (64 - to_bits)
                        } else {
                            (u64::MAX >> (64 - to_bits)) as i64
                        };
                        let high_block = self.new_block();
                        let cond = self.assign_temp(
                            bool_ty,
                            Rvalue::Binary(
                                BinOp::Gt,
                                v.clone(),
                                Operand::Const(Const::Int(max), from),
                            ),
                        );
                        self.set_term(Terminator::Branch {
                            cond,
                            then_block: high_block,
                            else_block: in_range,
                        });
                        self.switch_to(high_block);
                        self.push(Stmt::Assign(
                            result,
                            Rvalue::Use(Operand::Const(Const::Int(max), ty)),
                        ));
                        self.set_term(Terminator::Goto(join_block));
                    }
                    self.switch_to(in_range);
                    self.push(Stmt::Assign(result, Rvalue::IntWrap { value: v, ty }));
                    self.set_term(Terminator::Goto(join_block));
                    self.switch_to(join_block);
                    Operand::Copy(result)
                }
            }
            HirExpr::RoundCast { value, ty } => {
                // Phase 52 52B (§32): the representational-rounding conversion, so
                // the conversion *is* the operation — a narrower float target rounds
                // (`fptrunc`, ties-to-even under the default FP environment) and an
                // integer source converts by its own signedness. No exactness test
                // exists (that is §19's `try_cast`) and nothing clamps (§29's).
                let v = self.lower_operand(value, true);
                let ty = self.subst_ty(*ty);
                let from = self.operand_ty(&v);
                if matches!(self.cx.kind(self.cx.resolve(from)), TyKind::Float(_)) {
                    self.assign_temp(ty, Rvalue::FloatResize { value: v, ty })
                } else {
                    self.assign_temp(ty, Rvalue::IntToFloat { value: v, ty })
                }
            }
            HirExpr::ResultCtor { is_ok, value, ty } => {
                let lowered = self.lower_operand(value, true);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::ResultCtor {
                        is_ok: *is_ok,
                        value: lowered,
                        ty,
                    },
                )
            }
            HirExpr::EnumCtor { variant, args, ty } => {
                let mut lowered: Vec<Operand> =
                    args.iter().map(|a| self.lower_operand(a, true)).collect();
                let ty = self.subst_ty(*ty);
                // Optional-widening per payload field, mirroring StructCtor.
                if let TyKind::Enum(def, substs) = self.cx.kind(self.cx.resolve(ty)).clone() {
                    let index = self
                        .tables
                        .enum_variants
                        .get(&def)
                        .and_then(|vs| vs.iter().position(|v| v == variant));
                    if let Some(fields) = index.and_then(|i| {
                        ty::enum_payload_tys(self.tables, self.cx, def, &substs)
                            .get(i)
                            .cloned()
                    }) {
                        for (op, field_ty) in lowered.iter_mut().zip(fields.iter()) {
                            *op = self.coerce_ctor_field(op.clone(), *field_ty);
                        }
                    }
                }
                self.assign_temp(
                    ty,
                    Rvalue::EnumCtor {
                        variant: *variant,
                        args: lowered,
                        ty,
                    },
                )
            }
            HirExpr::Format { parts, ty, span } => {
                let lowered: Vec<Operand> = parts.iter().map(|p| self.lower_expr(p)).collect();
                let ty = self.subst_ty(*ty);
                self.assign_temp_at(ty, Rvalue::Format(lowered, ty), *span)
            }
            HirExpr::HasVariant { value, variant, ty } => {
                let lowered = self.lower_expr(value);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::HasVariant {
                        value: lowered,
                        variant: hir_variant(*variant),
                        ty,
                    },
                )
            }
            HirExpr::Payload {
                value,
                variant,
                index,
                ty,
                by_move,
            } => {
                let lowered = self.lower_expr(value);
                let ty = self.subst_ty(*ty);
                // A pattern binding reads the payload (`pattern_binding`); a
                // consuming extraction (`??`'s by-value `match`, required
                // extraction) moves a non-`Copy` payload out.
                self.extract_payload(lowered, hir_variant(*variant), *index, ty, !*by_move)
            }
            HirExpr::UnknownBox { value, ty, span } => {
                let inner = self.lower_expr(value);
                let of = self.subst_ty(hir::expr_type(value));
                let ty = self.subst_ty(*ty);
                self.assign_temp_at(
                    ty,
                    Rvalue::UnknownCtor {
                        value: inner,
                        of,
                        ty,
                    },
                    *span,
                )
            }
            HirExpr::UnknownPayload { value, ty } => {
                // The box is borrowed: the narrowed read does not move it out of
                // the local (a `Copy` payload is copied, and the box stays owned).
                let inner = self.lower_operand(value, false);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::UnknownPayload {
                        value: inner,
                        of: ty,
                        ty,
                    },
                )
            }
            HirExpr::Len { value, ty } => {
                let lowered = self.lower_expr(value);
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::Len(lowered, ty))
            }
            HirExpr::StringClone { value, ty, span } => {
                // The source is read, not consumed: `clone` takes `read self`.
                let source = self.lower_operand(value, false);
                let ty = self.subst_ty(*ty);
                self.assign_temp_at(ty, Rvalue::StringClone(source), *span)
            }
            HirExpr::ReadElement { value, index, ty } => {
                let v = self.lower_expr(value);
                let i = self.lower_expr(index);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::ReadElement {
                        value: v,
                        index: i,
                        ty,
                    },
                )
            }
            HirExpr::Range {
                start,
                end,
                inclusive,
                ty,
            } => {
                let start = start.as_ref().map(|e| self.lower_expr(e));
                let end = end.as_ref().map(|e| self.lower_expr(e));
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::Range {
                        start,
                        end,
                        inclusive: *inclusive,
                        ty,
                    },
                )
            }
            HirExpr::Is {
                value,
                target,
                variant,
                ty,
            } => {
                let lowered = self.lower_expr(value);
                let ty = self.subst_ty(*ty);
                if let Some(variant) = variant {
                    // `value is Enum.Variant` (Phase 03 §5.7): the tag test `match` uses.
                    return self.assign_temp(
                        ty,
                        Rvalue::HasVariant {
                            value: lowered,
                            variant: VariantRef::User(*variant),
                            ty,
                        },
                    );
                }
                let target = self.subst_ty(*target);
                // Phase 03 §5.7 `refine`: an optional tested against its payload is
                // the present/absent tag test (A03-19); the backends test only a
                // class or interface identity, so this one never reaches them.
                let source_ty = self.subst_ty(hir::expr_type(value));
                if let TyKind::Optional(payload) = self.cx.kind(self.cx.resolve(source_ty)).clone()
                {
                    return self.lower_optional_is(lowered, payload, target, ty);
                }
                self.assign_temp(
                    ty,
                    Rvalue::Is {
                        value: lowered,
                        target,
                        ty,
                    },
                )
            }
            HirExpr::TryElse {
                value,
                residual,
                ty,
            } => {
                // `try value else residual` (Phase 3 §5.4): evaluate the
                // operand once, then branch on the success variant
                // (`.Ok`/present -> payload; residual -> the `else` handler).
                let lowered = self.lower_expr(value);
                let source_ty = self.subst_ty(hir::expr_type(value));
                let result_ty = self.subst_ty(*ty);
                let is_result = matches!(
                    self.cx.kind(self.cx.resolve(source_ty)).clone(),
                    TyKind::Result(_, _)
                );
                let success_variant = if is_result {
                    VariantRef::ResultOk
                } else {
                    VariantRef::OptionalSome
                };
                let bool_ty = self.cx.bool_id();
                let tag = self.assign_temp(
                    bool_ty,
                    Rvalue::HasVariant {
                        value: lowered.clone(),
                        variant: success_variant,
                        ty: bool_ty,
                    },
                );
                let result_local = self.temp(result_ty);
                let success_block = self.new_block();
                let residual_block = self.new_block();
                let join_block = self.new_block();
                self.set_term(Terminator::Branch {
                    cond: tag,
                    then_block: success_block,
                    else_block: residual_block,
                });
                // Success: move the payload out of the operand.
                self.switch_to(success_block);
                let borrowed = self.is_borrowed_try_source(value);
                let payload =
                    self.extract_payload(lowered.clone(), success_variant, 0, result_ty, borrowed);
                self.push(Stmt::Assign(result_local, Rvalue::Use(payload)));
                self.set_term(Terminator::Goto(join_block));
                // Residual path.
                self.switch_to(residual_block);
                self.lower_try_residual(
                    &lowered,
                    source_ty,
                    is_result,
                    result_local,
                    result_ty,
                    residual,
                );
                if !self.finished {
                    self.set_term(Terminator::Goto(join_block));
                }
                // Join: the extracted/fallback value.
                self.switch_to(join_block);
                Operand::Copy(result_local)
            }
            HirExpr::FnRef { def, substs, ty } => {
                // Phase 49 §2.6: materialize an `extern(ABI)` function item as
                // its function-pointer address. `call_name` yields the linker
                // symbol (bodyless or bodyful, rev 19), matching `Rvalue::Call`.
                let mut name = self.call_name(*def, substs, dummy_span());
                // Phase 53 section 2.19: the value of a public function is the
                // address of its boundary thunk, not of the internal body.
                if let Some(info) = self.tables.extern_fns.get(def) {
                    if info.abi == ast::ExternAbi::Public {
                        name = info.symbol.clone();
                    }
                }
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::FnAddr { name, ty })
            }
            HirExpr::Closure {
                id,
                captures,
                ty,
                span,
            } => {
                let lowered: Vec<Operand> = captures
                    .iter()
                    .map(|cap| {
                        if let Some(env) = cap.env {
                            return self.forward_capture(
                                cap.value_ty,
                                cap.by_ref,
                                cap.by_move,
                                env,
                            );
                        }
                        if cap.by_ref {
                            // Capture the address of the enclosing frame local
                            // as a raw `i64` (Phase 17 by-reference capture).
                            let i64ty = self.cx.i64_id();
                            self.assign_temp(i64ty, Rvalue::AddressOf(Operand::Copy(cap.source)))
                        } else if cap.by_move {
                            // A by-move capture consumes the outer local: refused (E2510) when it is a
                            // borrowed binding of a value that needs drop.
                            self.refuse_borrowed_move(cap.source, cap.value_ty, cap.span);
                            Operand::Move(cap.source)
                        } else {
                            Operand::Copy(cap.source)
                        }
                    })
                    .collect();
                let ty = self.subst_ty(*ty);
                self.assign_temp_at(
                    ty,
                    Rvalue::ClosureCtor {
                        id: self
                            .closure_instances
                            .get(&(*id, self.instance))
                            .copied()
                            .unwrap_or(*id),
                        captures: lowered,
                        ty,
                    },
                    *span,
                )
            }
            HirExpr::ParallelFor {
                count,
                grainsize,
                id,
                captures,
                ty,
            } => {
                let count = self.lower_expr(count);
                let lowered: Vec<Operand> = captures
                    .iter()
                    .map(|cap| {
                        if let Some(env) = cap.env {
                            return self.forward_capture(
                                cap.value_ty,
                                cap.by_ref,
                                cap.by_move,
                                env,
                            );
                        }
                        if cap.by_ref {
                            // A by-reference capture is the enclosing frame local's address,
                            // the same shape a closure literal's capture takes.
                            let i64ty = self.cx.i64_id();
                            self.assign_temp(i64ty, Rvalue::AddressOf(Operand::Copy(cap.source)))
                        } else if cap.by_move {
                            // A by-move capture consumes the outer local: refused (E2510) when it is a
                            // borrowed binding of a value that needs drop.
                            self.refuse_borrowed_move(cap.source, cap.value_ty, cap.span);
                            Operand::Move(cap.source)
                        } else {
                            Operand::Copy(cap.source)
                        }
                    })
                    .collect();
                // The outlined body's function type is minted here: the HIR lowerer only
                // borrows the checker's context, and the closure the checker never saw has
                // no recorded type of its own.
                let unit = self.cx.unit_id();
                let i64ty = self.cx.i64_id();
                let fn_ty = self.cx.mk(TyKind::Func(ty::FnSig {
                    params: vec![i64ty],
                    param_access: vec![ast::Access::Read],
                    ret: unit,
                    generics: Vec::new(),
                    abi: ty::FunctionAbi::Internal,
                }));
                let closure = self.assign_temp(
                    fn_ty,
                    Rvalue::ClosureCtor {
                        id: self
                            .closure_instances
                            .get(&(*id, self.instance))
                            .copied()
                            .unwrap_or(*id),
                        captures: lowered,
                        ty: fn_ty,
                    },
                );
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::ParallelFor {
                        count,
                        closure,
                        grainsize: dispatch_grain(*grainsize),
                    },
                )
            }
            // Phase 47 increment I: the pool slot and the participating count are
            // compiler-known values; each backend hard-codes the runtime symbol.
            HirExpr::ParallelSlot { ty } => {
                let ty = self.subst_ty(*ty);
                self.assign_temp(ty, Rvalue::ParallelSlot { ty })
            }
            HirExpr::ParallelWorkers {
                count,
                grainsize,
                ty,
            } => {
                let count = self.lower_expr(count);
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::ParallelWorkers {
                        count,
                        grainsize: dispatch_grain(*grainsize),
                        ty,
                    },
                )
            }
            HirExpr::EnvLoad { index, by_ref, ty } => {
                if !*by_ref {
                    if let Some(&local) = self.capture_locals.get(index) {
                        return Operand::Copy(local);
                    }
                }
                let ty = self.subst_ty(*ty);
                self.assign_temp(
                    ty,
                    Rvalue::EnvLoad {
                        index: *index,
                        by_ref: *by_ref,
                        ty,
                    },
                )
            }
            HirExpr::EnvStore {
                index,
                by_ref,
                value,
                ty,
            } => {
                if !*by_ref {
                    if let Some(&local) = self.capture_locals.get(index) {
                        let value = self.lower_operand(value, true);
                        self.push(Stmt::Assign(local, Rvalue::Use(value)));
                        return Operand::Const(Const::Unit, self.subst_ty(*ty));
                    }
                }
                // A captured binding is live whenever a closure body runs (a capture is
                // initialized, and a captured local cannot be moved while captured), so
                // the replaced value is dropped.
                let value_ty = self.subst_ty(hir::expr_type(value));
                let value = self.lower_operand(value, true);
                self.drop_replaced(
                    value_ty,
                    Rvalue::EnvLoad {
                        index: *index,
                        by_ref: *by_ref,
                        ty: value_ty,
                    },
                );
                self.push(Stmt::StoreEnv {
                    index: *index,
                    by_ref: *by_ref,
                    value,
                });
                let ty = self.subst_ty(*ty);
                Operand::Const(Const::Unit, ty)
            }
            HirExpr::Await { value, ty } => self.lower_async_await(value, *ty),
            HirExpr::Move { value, .. } => match value.as_ref() {
                HirExpr::Global(def, ty, span) => {
                    self.note_read(ReadTarget::Global(*def), *span);
                    let ty = self.subst_ty(*ty);
                    self.assign_temp(
                        ty,
                        Rvalue::GlobalLoad {
                            def: *def,
                            ty,
                            by_move: true,
                        },
                    )
                }
                HirExpr::Static(def, ty, span) => {
                    self.note_read(ReadTarget::Static(*def), *span);
                    let id = self.static_id(*def, *ty);
                    let ty = id.ty;
                    self.assign_temp(ty, Rvalue::StaticLoad { id, by_move: true })
                }
                // Partial field move as an expression: `move(obj.f)` (Phase 28
                // I2) and the compile-time element form `move(a[K])`
                // (Phase 54 §2.7 item 2). A `Copy` field falls back to the
                // ordinary copy.
                other => self.consume_value(other),
            },
            HirExpr::Assign { target, value, ty } => {
                // The assigned value is consumed, as in `let` (Phase 16 rev 11): a
                // non-`Copy` place or local moves into the target.
                if let HirExpr::Local(local, _, _) = target.as_ref() {
                    let value = self.lower_operand(value, true);
                    let target_ty = self.local_ty.get(local).copied().unwrap_or(TyId(0));
                    let value = self.coerce(value, target_ty);
                    self.drop_replaced_view_param(*local, target_ty);
                    // BLK-3 slice 1: a place owns nothing, so `v = value` replaces the
                    // **pointee**; the owner that allocated it would never destroy the
                    // overwritten value. Load it through the place and drop it
                    // immediately before the store (the field-store rule).
                    if self.place_locals.contains(local) {
                        self.touch_place(*local, target_ty);
                    }
                    self.push(Stmt::Assign(*local, Rvalue::Use(value)));
                } else if let HirExpr::Field {
                    base, field, ty, ..
                } = target.as_ref()
                {
                    if let HirExpr::Local(base_local, _, span) = base.as_ref() {
                        self.note_read(ReadTarget::Local(*base_local), *span);
                        let value = self.lower_operand(value, true);
                        let field_ty = self.subst_ty(*ty);
                        let value = self.coerce(value, field_ty);
                        self.drop_replaced(
                            field_ty,
                            Rvalue::Field(Operand::Copy(*base_local), *field, field_ty),
                        );
                        self.push(Stmt::StoreField {
                            base: *base_local,
                            field: *field,
                            value,
                        });
                    } else if !self.store_field_through_storage(base, *field, value, *ty) {
                        {
                            let span = Self::move_expr_span(target);
                            self.unlowered_store("a field store through this base", span);
                        }
                    }
                } else if let HirExpr::Global(def, ty, _) = target.as_ref() {
                    let value = self.lower_operand(value, true);
                    let target_ty = self.subst_ty(*ty);
                    let value = self.coerce(value, target_ty);
                    self.drop_replaced(
                        target_ty,
                        Rvalue::GlobalLoad {
                            def: *def,
                            ty: target_ty,
                            by_move: false,
                        },
                    );
                    self.push(Stmt::GlobalStore { def: *def, value });
                } else if let HirExpr::Static(def, ty, _) = target.as_ref() {
                    let id = self.static_id(*def, *ty);
                    let target_ty = id.ty;
                    let value = self.lower_operand(value, true);
                    let value = self.coerce(value, target_ty);
                    self.push(Stmt::StaticStore { id, value });
                } else if let HirExpr::TupleField {
                    value: base,
                    index,
                    ty,
                    ..
                } = target.as_ref()
                {
                    // Phase 30/06: `t.0 = v` on a local tuple.
                    if let HirExpr::Local(base_local, _, span) = base.as_ref() {
                        self.note_read(ReadTarget::Local(*base_local), *span);
                        let value = self.lower_operand(value, true);
                        let elem_ty = self.subst_ty(*ty);
                        self.drop_replaced(
                            elem_ty,
                            Rvalue::TupleField {
                                value: Operand::Copy(*base_local),
                                index: *index,
                                ty: elem_ty,
                            },
                        );
                        self.push(Stmt::StoreTupleField {
                            base: *base_local,
                            index: *index,
                            value,
                        });
                    } else {
                        {
                            let span = Self::move_expr_span(target);
                            self.unlowered_store("a tuple-element store through this base", span);
                        }
                    }
                } else if let HirExpr::Index {
                    base,
                    index,
                    ty: elem_ty,
                } = target.as_ref()
                {
                    // Phase 54 §2.8 item 1: `a[i] = v` on a fixed-array **local**
                    // routes through the same bounds-checked `IndexSet` rvalue the
                    // slice store and `col.set` use.
                    if let HirExpr::Local(base_local, base_ty, span) = base.as_ref() {
                        let bty = self.subst_ty(*base_ty);
                        if matches!(
                            self.cx.kind(self.cx.resolve(bty)).clone(),
                            TyKind::Array(..)
                        ) {
                            self.note_read(ReadTarget::Local(*base_local), *span);
                            let i = self.lower_expr(index);
                            let v = self.lower_element_value(value, false);
                            let uty = self.subst_ty(*ty);
                            let elem = self.subst_ty(*elem_ty);
                            self.drop_replaced(
                                elem,
                                Rvalue::Index(Operand::Copy(*base_local), i.clone(), elem),
                            );
                            self.assign_temp(
                                uty,
                                Rvalue::IndexSet {
                                    base: Operand::Copy(*base_local),
                                    index: i,
                                    value: v,
                                    unchecked: false,
                                },
                            );
                            return Operand::Const(Const::Unit, uty);
                        }
                    }
                    // A non-local base — a field (`b.a[i] = v`), a global, a local
                    // `static let`, or an indexed element of any of those
                    // (`a[i][j] = v`, recursively) — has no indexed MIR *place*,
                    // so load the array(s) into temporaries, apply the
                    // bounds-checked `IndexSet`, and write the updated element
                    // back (the read-modify-write shape a field of program
                    // storage uses). A deref/pointer base is still refused
                    // (E9002, its own gap).
                    let uty = self.subst_ty(*ty);
                    if !self.store_index_through_storage(base, index, value, uty) {
                        {
                            let span = Self::move_expr_span(target);
                            self.unlowered_store("an indexed store through this base", span);
                        }
                    }
                    return Operand::Const(Const::Unit, uty);
                } else {
                    {
                        let span = Self::move_expr_span(target);
                        self.unlowered_store("this assignment target", span);
                    }
                }
                let ty = self.subst_ty(*ty);
                Operand::Const(Const::Unit, ty)
            }
            HirExpr::Block { stmts, tail, ty } => {
                self.push_scope();
                self.lower_stmts_in_scope(stmts);
                let value = match tail {
                    Some(tail) => self.lower_expr(tail),
                    None => {
                        let ty = self.subst_ty(*ty);
                        Operand::Const(Const::Unit, ty)
                    }
                };
                // A block's value escapes its scope. When it names a local declared
                // inside the block (a `$tmp` or a user binding), transfer it into a
                // temporary of the enclosing scope *before* the marker: otherwise the
                // caller's store would be a use after the block's `ScopeEnd`.
                let escaping = match &value {
                    Operand::Copy(local) | Operand::Move(local)
                        if self
                            .scopes
                            .last()
                            .is_some_and(|scope| scope.contains(local)) =>
                    {
                        Some(*local)
                    }
                    _ => None,
                };
                let value = match escaping {
                    Some(local) => {
                        let ty = self
                            .local_ty
                            .get(&local)
                            .copied()
                            .unwrap_or_else(|| self.cx.unit_id());
                        let outer = self.temp_unscoped(ty);
                        // The block's local dies with the block: transfer the value
                        // (a copy only for a `Copyable` type, whose value owns nothing).
                        let transfer = if self.is_copy_ty(ty) {
                            Operand::Copy(local)
                        } else {
                            Operand::Move(local)
                        };
                        self.push(Stmt::Assign(outer, Rvalue::Use(transfer)));
                        self.end_scope_normally();
                        self.declare_temp(outer);
                        Operand::Copy(outer)
                    }
                    None => {
                        self.end_scope_normally();
                        value
                    }
                };
                value
            }
            HirExpr::Error(ty) => {
                // A04-06 promises no caller can observe this placeholder
                // without the E9000 `hir::lower` records, so reaching it here
                // means that promise broke. Emitting `unit` silently would hide
                // it (A06-07); report the ICE and keep the tree total.
                self.errors.push(
                    diag::Diagnostic::error(
                        "E9000",
                        "internal compiler error: MIR lowering reached an \
                         `Expr::Error` placeholder that a successful type check and \
                         HIR lowering should never produce (phase-04 §4, A04-06)",
                    )
                    .unlocated(),
                );
                let ty = self.subst_ty(*ty);
                Operand::Const(Const::Unit, ty)
            }
        }
    }

    fn assign_temp(&mut self, ty: TyId, rvalue: Rvalue) -> Operand {
        self.assign_temp_at(ty, rvalue, dummy_span())
    }

    /// Phase 16 P16.5.2b: a store that overwrites a value of a type that needs
    /// drop drops the replaced value. `read` loads the replaced place into a
    /// temporary, which is dropped here, so the caller emits this after the
    /// right-hand side and immediately before the store. A no-drop type emits
    /// nothing.
    /// A whole assignment `v = value` through a place `v` (BLK-3). It must count as a **use** of
    /// the place for liveness, otherwise the loan on the owner ends at the binding and a
    /// conflicting access between the binding and the store goes undetected: a plain store to
    /// an indirect local reads as a definition. The replaced value is read (and dropped when it
    /// owns state); for a value that owns nothing the read is a dead load the optimizer removes.
    fn touch_place(&mut self, local: LocalId, ty: TyId) {
        if ty::needs_drop_of(self.cx, self.tables, self.struct_instances, ty) {
            self.drop_replaced(ty, Rvalue::Use(Operand::Copy(local)));
        } else {
            let _ = self.assign_temp(ty, Rvalue::Use(Operand::Copy(local)));
        }
    }

    fn drop_replaced(&mut self, replaced_ty: TyId, read: Rvalue) {
        if !ty::needs_drop_of(self.cx, self.tables, self.struct_instances, replaced_ty) {
            return;
        }
        if let Operand::Copy(old) = self.assign_temp(replaced_ty, read) {
            self.push(Stmt::DropOld(old));
        }
    }

    /// P16.5.2b: an assignment to a `write` parameter replaces the caller's value, which
    /// the caller still owns (the parameter is a view), so the replaced value is dropped
    /// before the store.
    fn drop_replaced_view_param(&mut self, local: LocalId, value_ty: TyId) {
        if (local as usize) < self.arg_count && matches!(self.access_kind(local), HirAccess::Write)
        {
            self.drop_replaced(value_ty, Rvalue::Use(Operand::Copy(local)));
        }
    }

    fn assign_temp_at(&mut self, ty: TyId, rvalue: Rvalue, span: span::Span) -> Operand {
        let temp = self.temp_at(ty, span);
        self.push(Stmt::Assign(temp, rvalue));
        Operand::Copy(temp)
    }

    /// The bit width of an integer type. `try_cast` is admitted only between
    /// equal widths, so this is what the exactness range check needs.
    fn int_bits(&self, ty: TyId) -> u32 {
        match self.cx.kind(self.cx.resolve(ty)).clone() {
            TyKind::Int(t) => match t {
                ty::IntTy::I8 => 8,
                ty::IntTy::I16 => 16,
                ty::IntTy::I32 => 32,
                ty::IntTy::I64 => 64,
                ty::IntTy::Isize => self.cx.pointer_bits(),
            },
            TyKind::Uint(t) => match t {
                ty::UintTy::U8 => 8,
                ty::UintTy::U16 => 16,
                ty::UintTy::U32 => 32,
                ty::UintTy::U64 => 64,
                ty::UintTy::Usize => self.cx.pointer_bits(),
            },
            _ => 64,
        }
    }

    /// Phase 05 §5.2: lowers `a && b` / `a || b` with **branch edges**, so the
    /// right operand is evaluated only when the left does not decide the result:
    ///
    /// ```text
    ///   eval a -> branch a, bb_right, bb_const
    ///   bb_right: result = eval b      ; goto join
    ///   bb_const: result = false|true  ; goto join    (false for `&&`, true for `||`)
    ///   join:    result
    /// ```
    fn lower_short_circuit(
        &mut self,
        op: BinOp,
        lhs: &HirExpr,
        rhs: &HirExpr,
        ty: TyId,
    ) -> Operand {
        let ty = self.subst_ty(ty);
        let result = self.temp(ty);
        let left = self.lower_expr(lhs);
        let rhs_block = self.new_block();
        let const_block = self.new_block();
        let join_block = self.new_block();
        // `&&` evaluates the right operand when the left is true and otherwise
        // yields false; `||` evaluates it when the left is false and otherwise
        // yields true.
        let (then_block, else_block) = match op {
            BinOp::And => (rhs_block, const_block),
            _ => (const_block, rhs_block),
        };
        self.set_term(Terminator::Branch {
            cond: left,
            then_block,
            else_block,
        });
        let mut falls_through = false;
        self.switch_to(rhs_block);
        let right = self.lower_expr(rhs);
        self.push(Stmt::Assign(result, Rvalue::Use(right)));
        if !self.finished {
            self.set_term(Terminator::Goto(join_block));
            falls_through = true;
        }
        self.switch_to(const_block);
        let deciding = matches!(op, BinOp::Or);
        self.push(Stmt::Assign(
            result,
            Rvalue::Use(Operand::Const(Const::Bool(deciding), ty)),
        ));
        if !self.finished {
            self.set_term(Terminator::Goto(join_block));
            falls_through = true;
        }
        self.switch_to(join_block);
        if !falls_through {
            self.finished = true;
        }
        Operand::Copy(result)
    }

    /// Reads a payload out of an owned aggregate operand. A non-`Copy` payload
    /// is **moved** (`Rvalue::MovePayload`), neutralizing the source field so
    /// the aggregate's drop glue cannot drop it again; a `Copy` payload is an
    /// ordinary read. `pattern_binding` marks the place read for a pattern
    /// binding rather than a consuming extraction (`?`/`try` residual): the
    /// binding does not consume the scrutinee, so a language-`Copyable` payload
    /// is read too. A pattern binding that is not `move` never consumes its scrutinee,
    /// whatever the payload's copyability: it reads the payload as an alias, which
    /// defines a non-owning local (no drop obligation; `mir_drops::produced_owned`).
    /// `opt is T` (Phase 03 §5.7, A03-19): true iff the optional holds a value.
    /// When `T` is a narrower class or interface than the payload's static type
    /// the held value's dynamic identity must also match, which is the ordinary
    /// `Is` test on the payload, read without moving it.
    fn lower_optional_is(
        &mut self,
        value: Operand,
        payload: TyId,
        target: TyId,
        bool_ty: TyId,
    ) -> Operand {
        let present = self.assign_temp(
            bool_ty,
            Rvalue::HasVariant {
                value: value.clone(),
                variant: VariantRef::OptionalSome,
                ty: bool_ty,
            },
        );
        let payload_r = self.cx.resolve(payload);
        let narrower = matches!(
            self.cx.kind(payload_r),
            TyKind::Class(..) | TyKind::Interface(..)
        ) && payload_r != self.cx.resolve(target);
        if !narrower {
            return present;
        }
        let result = self.temp(bool_ty);
        let test_block = self.new_block();
        let absent_block = self.new_block();
        let join_block = self.new_block();
        self.set_term(Terminator::Branch {
            cond: present,
            then_block: test_block,
            else_block: absent_block,
        });
        self.switch_to(test_block);
        let held = self.extract_payload(value, VariantRef::OptionalSome, 0, payload, true);
        self.push(Stmt::Assign(
            result,
            Rvalue::Is {
                value: held,
                target,
                ty: bool_ty,
            },
        ));
        self.set_term(Terminator::Goto(join_block));
        self.switch_to(absent_block);
        self.push(Stmt::Assign(
            result,
            Rvalue::Use(Operand::Const(Const::Bool(false), bool_ty)),
        ));
        self.set_term(Terminator::Goto(join_block));
        self.switch_to(join_block);
        Operand::Copy(result)
    }

    /// A pattern borrow can be reborrowed for mutation. Binding it to the
    /// read snapshot would leave the owner dropping stale buffers after a
    /// resize. Keep the owner intact (a guard can still reject the arm).
    fn bind_pattern_place(
        &mut self,
        local: LocalId,
        init: &HirExpr,
        access: HirAccess,
        span: span::Span,
    ) -> bool {
        let HirExpr::Payload {
            value,
            variant,
            index,
            ty,
            by_move: false,
        } = init
        else {
            return false;
        };
        let HirExpr::Local(source, _, _) = value.as_ref() else {
            return false;
        };
        let ty = self.subst_ty(*ty);
        if self.is_copy_ty(ty)
            || !ty::needs_drop_of(self.cx, self.tables, self.struct_instances, ty)
        {
            return false;
        }

        // Walk through the scrutinee's read temporaries. A write handle
        // already addresses its place. Project fields only after a successful
        // variant test and use the same addressing as a write argument.
        let mut base = *source;
        let mut path = Vec::new();
        while let Some((parent, fields)) = self.local_bases.get(&base) {
            if self.access_kind(base) == HirAccess::Write {
                break;
            }
            if !fields.is_empty() {
                let Some(typed) = self.read_projections.get(&base) else {
                    break;
                };
                path.extend(typed.iter().rev().copied());
            }
            base = *parent;
        }
        path.reverse();
        let owner = self.access.len();
        self.register_access(
            local,
            base,
            path.iter().map(|p| p.0).collect(),
            access,
            span,
            None,
        );
        self.payload_owners.entry(local).or_insert(owner);
        if let Some(&(_, projected_ty)) = path.last() {
            let place = self.temp_write(projected_ty);
            self.push(Stmt::Assign(
                place,
                Rvalue::AccessRef {
                    by_ref: true,
                    base: Operand::Copy(base),
                    path,
                    kind: HirAccess::Write,
                },
            ));
            base = place;
        }
        self.push(Stmt::Assign(
            local,
            Rvalue::Payload {
                by_ref: true,
                value: Operand::Copy(base),
                variant: hir_variant(*variant),
                index: *index,
                ty,
            },
        ));
        true
    }

    fn extract_payload(
        &mut self,
        value: Operand,
        variant: VariantRef,
        index: u32,
        ty: TyId,
        pattern_binding: bool,
    ) -> Operand {
        if self.is_copy_ty(ty) || pattern_binding {
            self.assign_temp(
                ty,
                Rvalue::Payload {
                    by_ref: false,
                    value,
                    variant,
                    index,
                    ty,
                },
            )
        } else {
            // A pattern reads the scrutinee through an access temp; the move
            // must target the owned place that temp views, or codegen zeroes
            // the temp's slot while the aggregate's own slot stays droppable.
            let base = match value {
                Operand::Copy(base) | Operand::Move(base) => {
                    let view = self
                        .local_bases
                        .get(&base)
                        .and_then(|(base, path)| path.is_empty().then_some(*base));
                    let target = match view {
                        Some(base)
                            if matches!(
                                self.access_kind(base),
                                HirAccess::Owned | HirAccess::Move
                            ) =>
                        {
                            base
                        }
                        _ => base,
                    };
                    Operand::Copy(target)
                }
                other => other,
            };
            self.assign_temp(
                ty,
                Rvalue::MovePayload {
                    base,
                    variant,
                    index,
                    ty,
                },
            )
        }
    }

    fn is_borrowed_try_source(&mut self, value: &HirExpr) -> bool {
        match value {
            HirExpr::Field { base, .. } | HirExpr::Index { base, .. } => {
                self.is_borrowed_try_source(base)
            }
            HirExpr::Local(local, _, _) => {
                matches!(self.access_kind(*local), HirAccess::Read | HirAccess::Write)
            }
            HirExpr::TryElse { value, .. } => self.is_borrowed_try_source(value),
            HirExpr::Call {
                callee, args, ty, ..
            } => {
                let ty = self.subst_ty(*ty);
                let def = match callee {
                    Callee::Direct { def, .. } => Some(*def),
                    Callee::Interface { slot, .. } | Callee::Virtual { slot, .. } => {
                        let recv = args
                            .first()
                            .map(|arg| self.subst_ty(hir::expr_type(arg)))
                            .unwrap_or(TyId(0));
                        ty::tables::dynamic_method_def(
                            self.cx,
                            self.tables,
                            recv,
                            *slot,
                            matches!(callee, Callee::Interface { .. }),
                        )
                    }
                    _ => None,
                };
                def.is_some_and(|def| {
                    ty::meta::returns_alias_view(
                        self.cx,
                        self.tables,
                        self.struct_instances,
                        def,
                        ty,
                    )
                })
            }
            _ => false,
        }
    }

    /// Lowers the residual path of `try … else` in the already-entered
    /// residual block. `source` is the operand value; `source_ty` its
    /// aggregate type.
    #[allow(clippy::too_many_arguments)]
    fn lower_try_residual(
        &mut self,
        source: &Operand,
        source_ty: TyId,
        is_result: bool,
        result_local: LocalId,
        result_ty: TyId,
        residual: &hir::ElseResidual,
    ) {
        match residual {
            hir::ElseResidual::Return { stmts } => {
                let ret_ty = self.ret;
                let value = if is_result {
                    let err_ty = match self.cx.kind(self.cx.resolve(source_ty)).clone() {
                        TyKind::Result(_, err) => self.subst_ty(err),
                        _ => TyId(0),
                    };
                    let err = self.extract_payload(
                        source.clone(),
                        VariantRef::ResultErr,
                        0,
                        err_ty,
                        false,
                    );
                    self.assign_temp(
                        ret_ty,
                        Rvalue::ResultCtor {
                            is_ok: false,
                            value: err,
                            ty: ret_ty,
                        },
                    )
                } else {
                    self.assign_temp(
                        ret_ty,
                        Rvalue::MaybeCtor {
                            some: false,
                            value: None,
                            ty: ret_ty,
                        },
                    )
                };
                // Phase 13 §5.4b (A13-02): the enclosing `for write … of`
                // store-backs run on this residual exit too, before the function
                // returns, so the current element's mutation is not discarded.
                if !stmts.is_empty() {
                    self.push_scope();
                    self.lower_stmts_in_scope(stmts);
                    self.end_scope_normally();
                }
                self.end_scopes_from(0);
                self.exit_regions_from(0);
                self.exit_parallels_from(0);
                self.set_term(Terminator::Return(Some(value)));
                self.finished = true;
            }
            hir::ElseResidual::Bind {
                local,
                stmts,
                value,
            } => {
                let target = self.local_ty.get(local).copied().unwrap_or(result_ty);
                let err =
                    self.extract_payload(source.clone(), VariantRef::ResultErr, 0, target, false);
                let err = self.coerce(err, target);
                self.push(Stmt::Assign(*local, Rvalue::Use(err)));
                self.push_scope();
                self.lower_stmts_in_scope(stmts);
                if let Some(v) = value {
                    let v = self.lower_operand(v, true);
                    let v = self.coerce(v, result_ty);
                    self.push(Stmt::Assign(result_local, Rvalue::Use(v)));
                }
                self.end_scope_normally();
            }
            hir::ElseResidual::Fallback { stmts, value } => {
                self.push_scope();
                self.lower_stmts_in_scope(stmts);
                if let Some(v) = value {
                    let v = self.lower_operand(v, true);
                    let v = self.coerce(v, result_ty);
                    self.push(Stmt::Assign(result_local, Rvalue::Use(v)));
                }
                self.end_scope_normally();
            }
        }
    }
}

fn hir_variant(variant: hir::VariantRef) -> VariantRef {
    match variant {
        hir::VariantRef::OptionalSome => VariantRef::OptionalSome,
        hir::VariantRef::ResultOk => VariantRef::ResultOk,
        hir::VariantRef::ResultErr => VariantRef::ResultErr,
        hir::VariantRef::User(def) => VariantRef::User(def),
    }
}

/// Peels the field segments of a place expression until it reaches an *indexed*
/// element: `items[0].a.b` gives its base, its index, the element type, and the path
/// `[a, b]` root to leaf. `None` when the place has no index at the root — a pure
/// field path is `access_base` with its own base check, and a deeper index chain
/// (`rows[i].cells[j]`) is not covered.
fn indexed_place(expr: &HirExpr) -> Option<IndexedPlace<'_>> {
    let mut path: Vec<(DefId, TyId)> = Vec::new();
    let mut e = expr;
    while let HirExpr::Field {
        base, field, ty, ..
    } = e
    {
        path.push((*field, *ty));
        e = base;
    }
    path.reverse();
    match e {
        HirExpr::Index { base, index, ty } => Some(IndexedPlace {
            base,
            index,
            elem: *ty,
            path,
        }),
        _ => None,
    }
}

/// An indexed place: its base expression, its index, the element type, and the field tail
/// inside the element (root to leaf).
struct IndexedPlace<'a> {
    base: &'a HirExpr,
    index: &'a HirExpr,
    elem: TyId,
    path: Vec<(DefId, TyId)>,
}
fn access_base(expr: &HirExpr) -> Option<(LocalId, Vec<DefId>)> {
    match expr {
        HirExpr::Local(id, ..) => Some((*id, Vec::new())),
        HirExpr::Field { base, field, .. } => access_base(base).map(|(local, mut path)| {
            path.push(*field);
            (local, path)
        }),
        _ => None,
    }
}

fn access_typed_path(expr: &HirExpr) -> Vec<(DefId, TyId)> {
    match expr {
        HirExpr::Field {
            base, field, ty, ..
        } => {
            let mut path = access_typed_path(base);
            path.push((*field, *ty));
            path
        }
        _ => Vec::new(),
    }
}

/// Whether [`FnBuilder::store_index_through_storage`] can write a temporary back
/// into `parent.field`: a local place (a local, or a field path rooted at one),
/// program storage (a global or local `static let`), or a captured aggregate.
/// A deref/pointer base has no such place and is refused.
fn write_back_field_supported(parent: &HirExpr) -> bool {
    match parent {
        HirExpr::Local(..)
        | HirExpr::Global(..)
        | HirExpr::Static(..)
        | HirExpr::EnvLoad { .. } => true,
        HirExpr::Field { .. } => access_base(parent).is_some_and(|(_, path)| !path.is_empty()),
        _ => false,
    }
}

/// The program-storage target of an access binding's initializer: a bare
/// global or local-`static` path (Phase 45 increment 10, E4506).
/// Field projections of storage deliberately return `None` — regions are
/// whole-storage only.
fn storage_access_target(expr: &HirExpr) -> Option<ReadTarget> {
    match expr {
        HirExpr::Global(def, ..) => Some(ReadTarget::Global(*def)),
        HirExpr::Static(def, ..) => Some(ReadTarget::Static(*def)),
        _ => None,
    }
}

/// The compile-time index of an `Index`, if it is a literal (Phase 54 §2.7
/// item 2).
fn hir_const_index(expr: &HirExpr) -> Option<u64> {
    match expr {
        HirExpr::Const(hir::Const::Int(n), _) if *n >= 0 => Some(*n as u64),
        _ => None,
    }
}

fn dummy_span() -> span::Span {
    span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0))
}

/// Phase 49 rev 19 (A49-17): the linker symbol of an `extern(ABI)` function,
/// bodyless or bodyful (`@symbol` value, else the declaration name). `None` for
/// an ordinary function, which keeps the internal `tn_f<def>` name.
fn linker_symbol_of(tables: &TypeTables, def: DefId) -> Option<String> {
    // Phase 53 §2.15: a public function keeps its internal name; the exported
    // symbol is a boundary thunk the backend emits around it.
    tables
        .extern_fns
        .get(&def)
        .filter(|info| info.abi != ast::ExternAbi::Public)
        .map(|info| info.symbol.clone())
}

/// The fingerprint of a monomorphization's substitutions (CR-mir-06).
///
/// The old version hashed `format!("{substs:?}")`, i.e. the interned [`TyId`]
/// indices — session-local allocation numbers, the exact category a cache key
/// must never contain (`docs/PROJECT_STRUCTURE.md` rule 4). This hashes a
/// **structural** rendering instead: nominal types by their qualified
/// [`def_path`], containers by structure and constants by value, so the same
/// program yields the same fingerprint in every build and a different type never
/// collides with another.
fn substs_fingerprint(cx: &TyCtx, defs: &DefTable, substs: &GenericArgs) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    hasher.write(b"typenative-substs-v2\0");
    for ty in substs.types() {
        type_key(cx, defs, *ty).hash(&mut hasher);
    }
    hasher.write(b"consts\0");
    for term in substs.consts.iter() {
        const_key(cx, defs, term).hash(&mut hasher);
    }
    hasher.finish()
}

#[cfg(test)]
mod cancellation_tests {
    use super::*;

    #[test]
    fn parameter_access_cancels_inside_one_long_local_search() {
        let mut sources = span::SourceMap::new();
        let source = sources.add("parameters.tn", "function f(write p: i32): void {}");
        let parsed = parser::parse(&sources, source);
        let resolved = resolve::resolve(&parsed.ast, source);
        let checked = ty::check(&parsed.ast, &resolved.defs, &resolved.res);
        assert!(parsed.errors.is_empty());
        assert!(resolved.errors.is_empty());
        assert!(checked.errors.is_empty());
        let mut hir = hir::lower(&parsed.ast, &checked, &resolved.defs, &resolved.res).into_hir();
        let function = &mut hir.functions[0];
        let parameter = function.body.locals[0].clone();
        function.body.locals = (0..8192)
            .map(|id| {
                let mut local = parameter.clone();
                local.id = id;
                local
            })
            .collect();
        function.body.params = vec![8191];
        let owner = function.def;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            diag::cancel::with_test_cancel_after(512, || parameter_access(&hir))
        }));
        assert!(result
            .expect_err("local lookup must poll within one parameter")
            .is::<diag::cancel::Cancelled>());
        assert!(!diag::cancel::is_cancelled());
        assert_eq!(parameter_access(&hir)[&owner], vec![HirAccess::Write]);
    }
}
