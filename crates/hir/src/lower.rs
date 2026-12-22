//! HIR lowering: AST -> HIR (pure move from `lib.rs`).

use std::collections::{HashMap, HashSet};

use ast::{Access, BinOp, ForDomain, Literal, NodeId, PredicateExpr, StorageIntent, UnOp};
use resolve::{DefId, DefKind, DefTable, Resolution};
use symbol::{sym, Symbol};
use ty::{CheckResult, GenericArgs, TyId, TyKind};

use crate::data::*;
use crate::escape::{assigned_locals, capture_usage, closure_escape_scan};
use crate::report::expr_type;

/// The product of lowering (P04.4.1): the HIR and the errors that stopped an
/// expression from being lowered.
///
/// Lowering runs after a successful type check, so a non-empty `errors` means an
/// internal inconsistency (a shape the checker accepted that the lowerer cannot
/// represent). It is reported as **E9000** instead of silently substituting an
/// error expression — `Expr::Error` used to propagate through analyses and
/// codegen with nothing telling the user (A04-06).
pub struct Lowered {
    pub hir: Hir,
    pub errors: Vec<diag::Diagnostic>,
}

impl Lowered {
    /// The HIR for a caller that already knows the check succeeded (tests and
    /// analyses helpers). A lowering error is a bug and panics here; the driver
    /// inspects [`Lowered::errors`] and reports E9000 instead.
    pub fn into_hir(self) -> Hir {
        assert!(
            self.errors.is_empty(),
            "HIR lowering reported {} error(s): {:?}",
            self.errors.len(),
            self.errors
        );
        self.hir
    }
}

/// Lowers an AST that has already passed resolution and type checking.
pub fn lower(
    krate: &ast::Crate,
    check: &CheckResult,
    defs: &DefTable,
    res: &Resolution,
) -> Lowered {
    lower_cached(krate, check, defs, res, HashMap::new())
}

/// The caller certifies the definition and type universe. Closure owners
/// always lower again so their ordinal allocation remains in source order.
pub fn lower_cached(
    krate: &ast::Crate,
    check: &CheckResult,
    defs: &DefTable,
    res: &Resolution,
    cached: HashMap<DefId, HirFn>,
) -> Lowered {
    let mut lowerer = Lowerer {
        protected_maps: Default::default(),
        cached,
        check,
        defs,
        res,
        functions: Vec::new(),
        closures: Vec::new(),
        ufcs_lowering: None,
        next_closure: 0,
        current_fn: resolve::DefId(u32::MAX),
        next_closure_in_fn: 0,
        params_read: HashSet::new(),
        view_locals: HashSet::new(),
        pending_view: false,
        errors: Vec::new(),
        locals: Vec::new(),
        local_map: HashMap::new(),
        capture_index: HashMap::new(),
        next_local: 0,
        comptime_subst: HashMap::new(),
        comptime_index: HashMap::new(),
        non_escaping: std::collections::HashSet::new(),
        fn_assigned: std::collections::HashSet::new(),
        capture_by_ref: Vec::new(),
        capture_tys: Vec::new(),
        reducers: HashMap::new(),
        pooled_views: HashMap::new(),
        loop_stack: Vec::new(),
        in_pooled_body: false,
        serial_step_loop: false,
        field_stack: Vec::new(),
        item_stack: Vec::new(),
        field_path: Vec::new(),
        match_result: None,
        fixed_address_moves: Vec::new(),
        unlowered: 0,
    };
    lowerer.lower_items(&krate.items);
    let mut errors = lowerer.errors;
    if lowerer.unlowered > 0 {
        errors.push(diag::Diagnostic::error(
            "E9000",
            format!(
                "internal compiler error: {} expression(s) could not be lowered after a successful \
                 type check (phase-04 §4)",
                lowerer.unlowered
            ),
        ));
    }
    Lowered {
        hir: Hir {
            protected_maps: lowerer.protected_maps.finish(res),
            functions: lowerer.functions,
            closures: lowerer.closures,
            fixed_address_moves: lowerer.fixed_address_moves,
        },
        errors,
    }
}

struct Lowerer<'a> {
    protected_maps: crate::protected_maps::ProtectedMaps,
    cached: HashMap<DefId, HirFn>,
    check: &'a CheckResult,
    defs: &'a DefTable,
    res: &'a Resolution,
    functions: Vec<HirFn>,
    closures: Vec<ClosureFn>,
    /// Root id of the UFCS rewrite being lowered (it shares the original call's id).
    ufcs_lowering: Option<ast::NodeId>,
    next_closure: u32,
    /// The function whose body is being lowered, and the next closure ordinal
    /// within it (CR-mir-06: stable `BodyKey` identity for lifted closures).
    current_fn: resolve::DefId,
    next_closure_in_fn: u32,
    /// A52-10 (phase-52 Â§48): places that are **read-only views** â€” a `read`
    /// parameter, and every pattern binding that extracted from one. A store
    /// through one of these is a mutation through a `read` access (E1001).
    params_read: HashSet<HirLocalId>,
    view_locals: HashSet<HirLocalId>,
    /// True while the pattern bindings of the scrutinee being lowered extract from a
    /// read-only view, so `bind_pattern` marks them.
    pending_view: bool,
    /// Diagnostics the lowering itself decides (E1001 for a store through a view);
    /// `lower()` merges them with the E9000 accounting.
    errors: Vec<diag::Diagnostic>,
    locals: Vec<LocalDecl>,
    local_map: HashMap<DefId, HirLocalId>,
    capture_index: HashMap<DefId, u32>,
    next_local: HirLocalId,
    /// Substitution applied to types while unrolling a `for type` body.
    comptime_subst: HashMap<TyId, TyId>,
    /// `E.index` of the `for type` variables being expanded here (Phase 35 rev 12).
    comptime_index: HashMap<DefId, i64>,
    /// Non-escaping closure literals in the function currently being lowered
    /// (Phase 17).
    non_escaping: std::collections::HashSet<NodeId>,
    /// Locals assigned, or passed by `write`, anywhere in the function being lowered
    /// (Phase 17 §5.2, A47-07): a non-escaping closure captures these by reference.
    fn_assigned: std::collections::HashSet<DefId>,
    /// Per-capture `by_ref` flag for the closure currently being lowered.
    /// Phase 47 increment E: the `let reduce` bindings in scope, by local, so an
    /// update to one lowers through its declared combine operator.
    reducers: HashMap<HirLocalId, ast::ReduceCombine>,
    capture_by_ref: Vec<bool>,
    /// The value type of each capture of the closure body being lowered (parallel to `capture_by_ref`).
    capture_tys: Vec<TyId>,
    /// Phase 47 increment I: the per-slot views of the pooled body being
    /// outlined, by the enclosing binding's `DefId`. Active only while that
    /// body is lowered, so every access inside it reaches the cell block.
    pooled_views: HashMap<DefId, PooledView>,
    /// Phase 13 §5.4b (A13-02): the enclosing source loops, innermost last.
    /// `Some(store_back)` marks a `for write … of` loop over a slice with a
    /// plain binding, so an early exit of the body (`continue`, `break`,
    /// `return`, and the `try … else`/`?` residual) writes the current element
    /// back before it leaves the loop.
    loop_stack: Vec<Option<Stmt>>,
    /// Phase 47 rev 67 (H3a): lowering the outlined body of a pooled `parallel for` (not a closure
    /// or nested function inside it).
    in_pooled_body: bool,
    /// Phase 47 rev 69: set while lowering the serial schedule of a `parallel for`, so the next
    /// plain `for` publishes the iteration index (`std.parallel.step_failures`) before each
    /// iteration. Consumed (cleared) by the loop it applies to.
    serial_step_loop: bool,
    /// Phase 55 §2.1 item 7: the `for field` iterations being lowered,
    /// innermost last. A handle member, a projection and a `f.Type` read take
    /// their field from here.
    field_stack: Vec<ty::check::FieldContext>,
    /// Phase 55 §2.3 item 7: the `for item` iterations being lowered,
    /// innermost last. A handle member and a handle call read their member.
    item_stack: Vec<ty::check::ItemContext>,
    /// Phase 55 §2.1 item 7: the path of the iteration being lowered (outer
    /// loop first), which keys the checker's retained per-field type layer.
    field_path: ty::FieldPath,
    /// Phase 46 §2 (P46.2.u7): the result temp of the value `match` currently
    /// being lowered. While set, each arm body's trailing expression is assigned
    /// to it. Saved and restored around a nested match expression.
    match_result: Option<(HirLocalId, TyId)>,
    /// Expressions the lowerer could not represent after a successful check
    /// (A04-06). Counted, never silently substituted: `lower` reports E9000.
    unlowered: usize,
    /// Phase 40 P40.4.10: closure literals that capture a live `@fixed_address`
    /// value by move, recorded with the closure's span for E4010.
    fixed_address_moves: Vec<span::Span>,
}

/// Phase 47 increment I: one per-slot view of an enclosing `let local` /
/// `let reduce` binding inside a pooled `parallel for`. The storage is one typed
/// cell block in the enclosing frame, captured into the outline by reference, so
/// the body reads and writes exactly the cell its own pool slot owns rather than
/// sharing the binding between slots.
#[derive(Clone, Copy)]
struct PooledView {
    /// The enclosing binding, as the outline names it.
    def: DefId,
    /// The enclosing frame's binding local (the initializer and the join target).
    source: HirLocalId,
    /// The view's element type.
    elem: TyId,
    /// The cell block's type (`RawColumn<T>`, the slice-shaped typed storage).
    column: TyId,
    /// The cell block's local in the enclosing frame.
    cells: HirLocalId,
    /// The outline's capture index for the cell block.
    capture: u32,
    /// Slot-local or reducer (5 E; 23).
    storage: ParallelStorage,
    /// A reducer's declared combine (21); absent for a slot-local.
    combine: Option<ast::ReduceCombine>,
}

/// One `(pattern, value, type)` conjunct of a recursive decision-tree path
/// (phase-46 rev 12): `pat` is tested against the value expression `val` of
/// type `ty`. `val` is a pure projection of the scrutinee local
/// (`Payload`/`TupleField`), so reusing it across conjuncts is side-effect free.
#[derive(Clone)]
struct PatternConjunct<'a> {
    pat: &'a ast::Pat,
    val: Expr,
    ty: TyId,
}

/// The continuation an arm runs once its pattern matches (phase-46 rev 12):
/// the optional guard, the arm body, and the already-lowered fallback taken on
/// a failed sub-test (the remaining arms, or the rejection/`break` path of a
/// conditional).
struct ArmContext<'a> {
    guard: Option<&'a ast::Expr>,
    body: &'a ast::Block,
    fail: &'a [Stmt],
}

impl<'a> Lowerer<'a> {
    /// The locals assigned or passed by `write` anywhere in the function body `body`.
    fn assigned_in_fn(&self, body: &ast::Block) -> std::collections::HashSet<DefId> {
        assigned_locals(body, self.res, &|call| self.write_arg_ids(call))
    }

    /// The argument expressions of `call` that the callee takes by `write` (the receiver of
    /// a method call included), by node id (Phase 17 A47-07).
    fn write_arg_ids(&self, call: &ast::Expr) -> Vec<NodeId> {
        use ast::{Access, ExprKind};
        let ExprKind::Call { callee, args } = &call.kind else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let tables = &self.check.tables;
        if let Some(&def) = self.check.method_calls.get(&call.id) {
            let Some(sig) = tables.fn_sigs.get(&def) else {
                return out;
            };
            // Parameter index of each argument: a qualified extension call carries its
            // receiver as `args[0]`; an associated function has none; a method's receiver is
            // the callee's base and is parameter 0.
            let (offset, receiver) = if self.check.qualified_extension_calls.contains(&call.id)
                || tables.static_methods.contains(&def)
            {
                (0, None)
            } else {
                (
                    1,
                    match &callee.kind {
                        ExprKind::Field { base, .. } => Some(&**base),
                        _ => None,
                    },
                )
            };
            if let Some(receiver) = receiver {
                if sig.param_access.first() == Some(&Access::Write) {
                    out.push(receiver.id);
                }
            }
            for (i, arg) in args.iter().enumerate() {
                if sig.param_access.get(i + offset) == Some(&Access::Write) {
                    out.push(arg.id);
                }
            }
        } else if let Some(def) = self.res.def_of(callee.id) {
            if let Some(sig) = tables.fn_sigs.get(&def) {
                for (i, arg) in args.iter().enumerate() {
                    if sig.param_access.get(i) == Some(&Access::Write) {
                        out.push(arg.id);
                    }
                }
            }
        }
        out
    }

    fn lower_items(&mut self, items: &[ast::Item]) {
        for item in items {
            diag::cancel::checkpoint();
            match item {
                ast::Item::Fn(decl) => self.lower_fn(decl),
                ast::Item::Struct(decl) => {
                    // S21 (Phase 24 §5.5): a struct's body methods are generic
                    // over the struct's parameters, which precede their own
                    // (the class / `extension<T>` order).
                    let struct_generics: Vec<DefId> = self
                        .res
                        .def_of(decl.id)
                        .and_then(|def| self.check.tables.struct_generics.get(&def).cloned())
                        .unwrap_or_default();
                    for method in &decl.methods {
                        self.lower_method_with_receiver_generics(method, &struct_generics);
                    }
                }
                ast::Item::Extend(block) => {
                    for method in &block.methods {
                        self.lower_method(method);
                    }
                }
                ast::Item::Implements(block) => {
                    // Phase 50 I4: a block whose receiver is the implementing
                    // type at its own declaration parameters makes each method
                    // generic over those parameters (monomorphized per
                    // receiver instantiation, like an extension block).
                    let receiver_generics: Vec<DefId> = self
                        .res
                        .def_of(block.ty.id)
                        .and_then(|def| self.check.tables.impl_receiver_params.get(&def).cloned())
                        .unwrap_or_default();
                    for method in &block.methods {
                        self.lower_method_with_receiver_generics(method, &receiver_generics);
                    }
                }
                ast::Item::Interface(block) => {
                    for method in &block.methods {
                        self.lower_method(method);
                    }
                }
                ast::Item::Class(block) => {
                    // Phase 22 C2: a generic class's body methods are generic over
                    // the class's parameters, which precede their own generics.
                    let class_generics: Vec<DefId> = self
                        .res
                        .def_of(block.id)
                        .and_then(|def| self.check.tables.struct_generics.get(&def).cloned())
                        .unwrap_or_default();
                    for member in &block.members {
                        if let ast::ClassMember::Method(method) = member {
                            self.lower_method_with_receiver_generics(method, &class_generics);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn lower_fn(&mut self, decl: &ast::FnDecl) {
        // A bodyless `extern(ABI)` import has no body to lower (Phase 49 §2.2):
        // it contributes only its external symbol and signature.
        if decl.extern_abi.is_some() && !decl.has_body {
            return;
        }
        let Some(def) = self.res.def_of(decl.id) else {
            return;
        };
        if let Some(f) = self.cached.remove(&def) {
            self.functions.push(f);
            return;
        }
        self.locals.clear();
        self.local_map.clear();
        self.reducers.clear();
        self.params_read.clear();
        self.view_locals.clear();
        self.pending_view = false;
        self.next_local = 0;
        self.loop_stack.clear();
        self.current_fn = def;
        self.next_closure_in_fn = 0;
        self.non_escaping = closure_escape_scan(&decl.body, self.res);
        self.fn_assigned = self.assigned_in_fn(&decl.body);

        let sig = self
            .check
            .tables
            .fn_sigs
            .get(&def)
            .cloned()
            .unwrap_or(ty::FnSig {
                params: Vec::new(),
                param_access: Vec::new(),
                ret: TyId(0),
                generics: Vec::new(),
                abi: ty::FunctionAbi::Internal,
            });

        let mut params = Vec::new();
        for (param, ty) in decl.params.iter().zip(sig.params.iter()) {
            let access = hir_param_access(param.access);
            let id = self.alloc_local(
                self.res.def_of(param.id),
                param.name.clone(),
                *ty,
                access,
                param.storage,
                param.span,
            );
            // A52-10: a `read` parameter is a read-only place, so a pattern binding
            // that extracts a payload from it is a view of that place.
            if access == HirAccess::Read {
                self.params_read.insert(id);
            }
            params.push(id);
        }

        let mut stmts = Vec::new();
        self.lower_block_stmts(&decl.body, &mut stmts);

        let body = Body {
            params,
            locals: std::mem::take(&mut self.locals),
            stmts,
            ret: self
                .check
                .tables
                .async_outputs
                .get(&def)
                .copied()
                .unwrap_or(sig.ret),
        };
        let where_clause = self
            .check
            .tables
            .where_clauses
            .get(&def)
            .cloned()
            .map(|clause| self.lower_predicate(&clause, &HashMap::new()));
        self.functions.push(HirFn {
            def,
            where_clause,
            generics: decl
                .generics
                .iter()
                .filter_map(|g| self.res.def_of(g.id))
                .collect(),
            body,
        });
    }

    /// Lowers an `extension` (or class/interface/`implements`) method as a function
    /// whose first parameter is the receiver.
    fn lower_method(&mut self, method: &ast::MethodDecl) {
        self.lower_method_with_receiver_generics(method, &[]);
    }

    /// As `lower_method`, but for an `implements` block (or a generic class body,
    /// Phase 22 C2) whose receiver is the type at its own declaration parameters: those parameters
    /// precede the method's own generics and the synthetic `Self` (Phase 50
    /// I4), matching the checker's call-site substitution order.
    fn lower_method_with_receiver_generics(
        &mut self,
        method: &ast::MethodDecl,
        receiver_generics: &[DefId],
    ) {
        let Some(def) = self.res.def_of(method.id) else {
            return;
        };
        if let Some(f) = self.cached.remove(&def) {
            self.functions.push(f);
            return;
        }
        let Some(body_ast) = &method.body else {
            // Required interface method: no body to lower.
            return;
        };
        self.locals.clear();
        self.local_map.clear();
        self.reducers.clear();
        self.params_read.clear();
        self.view_locals.clear();
        self.pending_view = false;
        self.next_local = 0;
        self.loop_stack.clear();
        self.current_fn = def;
        self.next_closure_in_fn = 0;
        self.non_escaping = closure_escape_scan(body_ast, self.res);
        self.fn_assigned = self.assigned_in_fn(body_ast);

        let sig = self
            .check
            .tables
            .fn_sigs
            .get(&def)
            .cloned()
            .unwrap_or(ty::FnSig {
                params: Vec::new(),
                param_access: Vec::new(),
                ret: TyId(0),
                generics: Vec::new(),
                abi: ty::FunctionAbi::Internal,
            });

        let mut params = Vec::new();
        for (param, ty) in method.params.iter().zip(sig.params.iter()) {
            let access = hir_param_access(param.access);
            let id = self.alloc_local(
                self.res.def_of(param.id),
                param.name.clone(),
                *ty,
                access,
                param.storage,
                param.span,
            );
            if access == HirAccess::Read {
                self.params_read.insert(id);
            }
            params.push(id);
        }

        let mut stmts = Vec::new();
        self.lower_block_stmts(body_ast, &mut stmts);

        let body = Body {
            params,
            locals: std::mem::take(&mut self.locals),
            stmts,
            ret: self
                .check
                .tables
                .async_outputs
                .get(&def)
                .copied()
                .unwrap_or(sig.ret),
        };
        // Phase 48: a generic extension contributes its block generic
        // parameters first, then the method's own generics, then the synthetic
        // `Self` of an interface default method (if any). The order must match
        // `Callee::Direct.substs` recorded by type checking.
        let mut generics: Vec<DefId> = Vec::new();
        if let Some(ext_def) = self.check.tables.method_extension.get(&def).copied() {
            if let Some(ext) = self.check.tables.extensions.get(&ext_def) {
                generics.extend(ext.generics.iter().copied());
            }
        }
        // Phase 50 I4: a method of `Wrap<T> implements I<T>` is generic over
        // the receiver's declaration parameters, whose substituted arguments
        // the checker records first (mirroring the extension block above).
        generics.extend(receiver_generics.iter().copied());
        generics.extend(method.generics.iter().filter_map(|g| self.res.def_of(g.id)));
        if let Some(self_param) = self.res.method_self.get(&def).copied() {
            generics.push(self_param);
        }
        let where_clause = self
            .check
            .tables
            .where_clauses
            .get(&def)
            .cloned()
            .map(|clause| self.lower_predicate(&clause, &HashMap::new()));
        self.functions.push(HirFn {
            def,
            where_clause,
            generics,
            body,
        });
    }

    /// Lifts a closure literal into a synthesized closure body and returns the
    /// `Expr::Closure` that constructs its environment.
    /// Phase 47 increment I: the pooled form of a `parallel for` — one `for i in lo..hi`
    /// over `i64` bounds with a simple binding, whose body the runtime's worker pool runs
    /// as an outlined closure indexed by the iteration. A `local`/`reduce` binding the body
    /// touches becomes a per-slot view: the enclosing frame holds one cell block per view
    /// (see [`PooledView`]), sized by the participating count the pool will use and filled
    /// from the binding's current value, the body reads and writes its own slot's cell, and
    /// a reducer's cells are folded through its declared combine after the join. Returns
    /// `None` for every shape the pool cannot take yet: a destructuring binding, a
    /// non-range iterable, a `local`/`reduce` declared inside the body, an element the
    /// drop analysis cannot duplicate trivially, or a cell-block type the checker did not
    /// register. The outline is built speculatively so those checks hold at any nesting
    /// depth.
    fn lower_pooled_for(
        &mut self,
        region: &ast::Block,
        request: ast::RegionRequest,
    ) -> Option<Vec<Stmt>> {
        let [only] = region.stmts.as_slice() else {
            return None;
        };
        let ast::StmtKind::For {
            access,
            binding,
            binding_span,
            kind: ast::ForKind::In,
            iter,
            body: for_body,
            pat: None,
            ..
        } = &only.kind
        else {
            return None;
        };
        // A bounded range (a bound descriptor is already E2401), and not a custom index
        // protocol (whose `len` is a method, not the `Len` primitive below). The trip count
        // comes from `Len` - the primitive the serial `for` compares its index against - so
        // the bounds' own integer width is irrelevant: a range is chunked by its length, not
        // by its bounds, and the serial form accepts every width.
        let ast::ExprKind::Range { start, end, .. } = &iter.kind else {
            return None;
        };
        if start.is_none() || end.is_none() {
            return None;
        }
        if self.check.for_index_protocols.contains_key(&only.id) {
            return None;
        }
        let i64_id = self.check.cx.i64_id();
        let i32_id = self.i32_ty();
        let iter_ty = self.ty_of(iter.id);
        let span = only.span;
        let unit = self.check.cx.unit_id();
        // Phase 47 increment I: the enclosing `let local`/`let reduce` bindings the body
        // touches become per-slot views. Every cell starts from the binding's current
        // value, so a view's element has to be copyable into its cells; an element with
        // drop glue keeps the serial schedule (recorded) instead of silently sharing one
        // instance between slots.
        let mut free: Vec<DefId> = Vec::new();
        let visible = self.visible_names();
        collect_free_block(for_body, self.res, &visible, &mut free);
        let mut seen: Vec<DefId> = Vec::new();
        free.retain(|def| {
            if seen.contains(def) {
                false
            } else {
                seen.push(*def);
                true
            }
        });
        // The cell block's type is interned by the checker where it validated the
        // binding (HIR cannot mint one); a generic or otherwise unregistered element
        // keeps the serial schedule rather than inventing a type here.
        let mut candidates: Vec<(DefId, HirLocalId, TyId, TyId, ParallelStorage)> = Vec::new();
        for def in &free {
            let Some(source) = self.local_map.get(def).copied() else {
                continue;
            };
            let Some(decl) = self.locals.iter().find(|local| local.id == source) else {
                continue;
            };
            let Some(kind) = decl.parallel else {
                continue;
            };
            if ty::needs_drop(self.check, decl.ty) {
                return None;
            }
            // A reducer needs the combine the checker registered, and
            // `saturating_sub` is not associative, so per-slot accumulation could not
            // reproduce the serial fold at all: both keep the serial schedule rather
            // than produce a value that depends on the slot count.
            if kind == ParallelStorage::Reducer
                && !matches!(
                    self.reducers.get(&source),
                    Some(combine) if !matches!(combine, ast::ReduceCombine::SaturatingSub)
                )
            {
                return None;
            }
            let elem = self.check.cx.resolve(decl.ty);
            let column = self.check.cx.lookup(&TyKind::RawColumn(elem))?;
            if candidates.iter().any(|candidate| candidate.1 == source) {
                continue;
            }
            candidates.push((*def, source, elem, column, kind));
        }
        // The enclosing locals are allocated first (the outline's captures name them); their
        // initializers are lowered only once the outline is accepted.
        let enclosing_locals = self.locals.len();
        let enclosing_next = self.next_local;
        // The iterable is evaluated once, in the enclosing frame (the serial `for`'s own
        // rule), and only its length crosses into the outline.
        let iter_local = self.alloc_local(None, sym("$iter"), iter_ty, HirAccess::Read, None, span);
        // One cell block per view, in the enclosing frame: the outline holds a reference
        // to it, so the storage outlives the synchronous pool call and its cells are
        // there for the combine after the join.
        let mut views: Vec<PooledView> = Vec::new();
        for (def, source, elem, column, storage) in candidates {
            let cells = self.alloc_local(
                None,
                sym(&format!("$cells{}", views.len())),
                column,
                HirAccess::Write,
                None,
                span,
            );
            views.push(PooledView {
                def,
                source,
                elem,
                column,
                cells,
                capture: 0,
                storage,
                combine: self.reducers.get(&source).copied(),
            });
        }
        // The outline's own scope: its locals are numbered from zero, so the enclosing frame
        // is reachable only through the environment.
        let saved_locals = std::mem::take(&mut self.locals);
        let saved_map = std::mem::take(&mut self.local_map);
        let saved_captures = std::mem::take(&mut self.capture_index);
        let saved_by_ref = std::mem::take(&mut self.capture_by_ref);
        let saved_tys = std::mem::take(&mut self.capture_tys);
        let saved_views = std::mem::take(&mut self.pooled_views);
        let saved_reducers = std::mem::take(&mut self.reducers);
        // The pooled body is outlined as its own function: a `return` in it
        // returns from the outline, so the enclosing loops' store-backs must not
        // run (A13-02).
        let saved_loops = std::mem::take(&mut self.loop_stack);
        let saved_pooled = std::mem::replace(&mut self.in_pooled_body, true);
        let saved_next = self.next_local;
        self.next_local = 0;
        // Nothing of the header is captured: the iteration index arrives as the outline's
        // parameter, and the body's free variables are the enclosing bindings it reads.
        let mut captures: Vec<CaptureMeta> = Vec::new();
        let mut uses: Vec<CaptureUse> = Vec::new();
        for def in free {
            // A variable the enclosing closure captured is forwarded from its environment.
            let (source, env) = match saved_map.get(&def).copied() {
                Some(source) => (source, None),
                None => match saved_captures.get(&def).copied() {
                    Some(index) => (
                        0,
                        Some(EnvSource {
                            index,
                            by_ref: saved_by_ref[index as usize],
                        }),
                    ),
                    None => continue,
                },
            };
            if self.capture_index.contains_key(&def)
                || (env.is_none() && uses.iter().any(|use_| use_.source == source))
            {
                continue;
            }
            let index = captures.len() as u32;
            // A per-slot view is captured as its cell block, so the body reaches its own
            // slot's cell through the environment rather than the shared binding.
            if let Some(view) = views.iter_mut().find(|view| view.def == def) {
                view.capture = index;
                captures.push(CaptureMeta {
                    ty: view.column,
                    by_move: false,
                    by_ref: true,
                });
                self.capture_by_ref.push(true);
                self.capture_tys.push(view.column);
                self.capture_index.insert(def, index);
                uses.push(CaptureUse {
                    source: view.cells,
                    value_ty: view.column,
                    by_move: false,
                    by_ref: true,
                    write: true,
                    env: None,
                    span,
                });
                continue;
            }
            let value_ty = match env {
                Some(env) => saved_tys[env.index as usize],
                None => saved_locals
                    .iter()
                    .find(|local| local.id == source)
                    .map(|local| local.ty)
                    .unwrap_or_else(|| self.check.cx.error_id()),
            };
            // A pooled body cannot outlive the synchronous pool call, so every capture is
            // taken by reference: the environment holds the enclosing frame's address.
            captures.push(CaptureMeta {
                ty: value_ty,
                by_move: false,
                by_ref: true,
            });
            self.capture_by_ref.push(true);
            self.capture_tys.push(value_ty);
            self.capture_index.insert(def, index);
            uses.push(CaptureUse {
                source,
                value_ty,
                by_move: false,
                by_ref: true,
                write: capture_usage(
                    for_body,
                    self.res,
                    def,
                    &|call| self.write_arg_ids(call),
                    false,
                )
                .0,
                env,
                span,
            });
        }
        self.pooled_views = views.iter().map(|view| (view.def, *view)).collect();
        let index = self.alloc_local(None, sym("$i"), i64_id, HirAccess::Read, None, span);
        let binding_local = self.alloc_local(
            self.res.def_of(only.id),
            binding.clone(),
            i32_id,
            hir_access(*access),
            None,
            *binding_span,
        );
        // `for ... in` binds the *index* - the rule the serial `for` applies (`in` is the
        // index form, `of` the element form) - so the runtime's i64 index narrows to the
        // binding's own width instead of the pooled path re-deriving an element.
        let element = Expr::Convert {
            value: Box::new(Expr::Local(index, i64_id, span)),
            ty: i32_id,
        };
        let mut stmts = vec![Stmt::Assign {
            target: Expr::Local(binding_local, i32_id, *binding_span),
            value: element,
        }];
        self.lower_block_stmts(for_body, &mut stmts);
        self.in_pooled_body = saved_pooled;
        // A `local`/`reduce` binding declared *inside* the pooled body is initialized per
        // index, not per slot, so it has no per-slot view: discard the outline and let the
        // serial schedule run. Deciding it here, rather than scanning the AST, makes the
        // check hold at any nesting depth.
        let unsupported = self.locals.iter().any(|local| local.parallel.is_some());
        // Restore the enclosing scope in every case; the outline's captures are complete.
        let outline_locals = std::mem::take(&mut self.locals);
        self.locals = saved_locals;
        self.local_map = saved_map;
        self.capture_index = saved_captures;
        self.capture_by_ref = saved_by_ref;
        self.capture_tys = saved_tys;
        self.pooled_views = saved_views;
        self.reducers = saved_reducers;
        self.loop_stack = saved_loops;
        self.next_local = saved_next;
        if unsupported {
            self.locals.truncate(enclosing_locals);
            self.next_local = enclosing_next;
            return None;
        }
        let closure_id = self.next_closure;
        self.next_closure += 1;
        let ordinal = self.next_closure_in_fn;
        self.next_closure_in_fn += 1;
        self.closures.push(ClosureFn {
            is_async: false,
            is_parallel_worker: true,
            id: closure_id,
            owner: self.current_fn,
            ordinal,
            params: vec![index],
            captures,
            body: Body {
                params: vec![index],
                locals: outline_locals,
                stmts,
                ret: unit,
            },
        });
        let mut out = vec![Stmt::Let {
            local: iter_local,
            init: Some(self.lower_expr(iter)),
        }];
        // The trip count is the iterable's length, so the runtime's i64 count is the same
        // `Len` the serial `for` compares its index against - including the inclusive form,
        // and a reversed range (whose negative length the pool runs as no iterations).
        let count = Expr::Len {
            value: Box::new(self.local_expr(iter_local, iter_ty)),
            ty: i64_id,
        };
        let grainsize = request.grainsize.unwrap_or(0);
        if views.is_empty() {
            out.push(Stmt::Expr(Expr::ParallelFor {
                count: Box::new(count),
                grainsize,
                id: closure_id,
                captures: uses,
                ty: unit,
            }));
            return Some(out);
        }
        // With views present the participating count is asked once, before the call, and
        // both the cell blocks and the combine are sized by it (rev 51`s steps 2 and 3).
        let count_local =
            self.alloc_local(None, sym("$count"), i64_id, HirAccess::Read, None, span);
        out.push(Stmt::Let {
            local: count_local,
            init: Some(count),
        });
        let workers = self.alloc_local(None, sym("$workers"), i64_id, HirAccess::Read, None, span);
        out.push(Stmt::Let {
            local: workers,
            init: Some(Expr::ParallelWorkers {
                count: Box::new(self.local_expr(count_local, i64_id)),
                grainsize,
                ty: i64_id,
            }),
        });
        let counter = self.alloc_local(None, sym("$k"), i64_id, HirAccess::Write, None, span);
        for view in &views {
            // An arithmetic reducer's cells start at its combine's identity and the
            // binding's own value enters the fold once at the join, so the result does not
            // depend on how many slots participated (invariant 6). A combine with no
            // identity to start from (`min`/`max`, the bitwise ones) is idempotent, so its
            // cells start at the binding's value and the join's extra application of the
            // combine is that same value. A slot-local has no combine and so no fold.
            out.push(Stmt::Let {
                local: view.cells,
                init: Some(Expr::ColumnAlloc {
                    of: view.elem,
                    count: Box::new(self.local_expr(workers, i64_id)),
                    ty: view.column,
                }),
            });
            let seed = match view.storage {
                ParallelStorage::Reducer => match view.combine.and_then(Self::combine_identity) {
                    Some(identity) => Expr::Const(Const::Int(identity), view.elem),
                    None => self.local_expr(view.source, view.elem),
                },
                ParallelStorage::Slot => self.local_expr(view.source, view.elem),
            };
            let store = self.pooled_cell_store(view, self.local_expr(counter, i64_id), seed);
            out.extend(self.counter_loop(
                counter,
                0,
                workers,
                vec![Stmt::Expr(store), self.counter_step(counter, i64_id)],
                i64_id,
            ));
        }
        out.push(Stmt::Expr(Expr::ParallelFor {
            count: Box::new(self.local_expr(count_local, i64_id)),
            grainsize,
            id: closure_id,
            captures: uses,
            ty: unit,
        }));
        // The canonical combine: fold the cells in slot order through the declared
        // operator, then materialize the binding (invariant 6`s determinism).
        for view in &views {
            if view.storage != ParallelStorage::Reducer {
                continue;
            }
            let Some(combine) = view.combine else {
                continue;
            };
            let acc = self.alloc_local(None, sym("$acc"), view.elem, HirAccess::Write, None, span);
            let first = self.pooled_cell(view, Expr::Const(Const::Int(0), i64_id));
            out.push(Stmt::Let {
                local: acc,
                init: Some(first),
            });
            let term = self.pooled_cell(view, self.local_expr(counter, i64_id));
            let folded = Self::combine_expr(
                combine,
                Box::new(self.local_expr(acc, view.elem)),
                Box::new(term),
                view.elem,
            );
            out.extend(self.counter_loop(
                counter,
                1,
                workers,
                vec![
                    Stmt::Assign {
                        target: self.local_expr(acc, view.elem),
                        value: folded,
                    },
                    self.counter_step(counter, i64_id),
                ],
                i64_id,
            ));
            // The binding's own value joins the fold exactly once: an idempotent combine
            // absorbs the repeat, and an arithmetic one never saw it (its cells started at
            // the identity).
            let joined = Self::combine_expr(
                combine,
                Box::new(self.local_expr(view.source, view.elem)),
                Box::new(self.local_expr(acc, view.elem)),
                view.elem,
            );
            out.push(Stmt::Assign {
                target: self.local_expr(view.source, view.elem),
                value: joined,
            });
        }
        Some(out)
    }

    /// Phase 47 21: the identity a combine's cells start from, when it has one. The
    /// arithmetic combines do, so their cells never absorb the binding's initial value
    /// (the join applies it once); `min`/`max` and the bitwise combines have none to start
    /// from, and their idempotence makes the join's extra application the same value.
    /// `saturating_sub` has neither and is not associative, which is why a
    /// `saturating_sub` reducer never reaches here.
    fn combine_identity(combine: ast::ReduceCombine) -> Option<i64> {
        match combine {
            ast::ReduceCombine::SaturatingAdd | ast::ReduceCombine::WrappingAdd => Some(0),
            ast::ReduceCombine::WrappingMul => Some(1),
            ast::ReduceCombine::SaturatingSub
            | ast::ReduceCombine::Min
            | ast::ReduceCombine::Max
            | ast::ReduceCombine::Bit(_) => None,
        }
    }

    /// Phase 47 increment I: the view's own slot's cell, as the *outline* sees it —
    /// the cell block through the environment, indexed by the running pool slot.
    fn pooled_cell_captured(&self, view: &PooledView, index: Expr) -> Expr {
        Expr::Index {
            base: Box::new(Expr::EnvLoad {
                index: view.capture,
                by_ref: true,
                ty: view.column,
            }),
            index: Box::new(index),
            ty: view.elem,
        }
    }

    /// The same cell in the enclosing frame, where the block is a plain local.
    fn pooled_cell(&self, view: &PooledView, index: Expr) -> Expr {
        Expr::Index {
            base: Box::new(self.local_expr(view.cells, view.column)),
            index: Box::new(index),
            ty: view.elem,
        }
    }

    /// Phase 47 increment I: the same cell as a store target.
    fn pooled_cell_store(&self, view: &PooledView, index: Expr, value: Expr) -> Expr {
        Expr::IndexSet {
            base: Box::new(self.local_expr(view.cells, view.column)),
            index: Box::new(index),
            value: Box::new(value),
            unchecked: false,
            replaces: None,
            store_back: false,
            ty: self.check.cx.unit_id(),
        }
    }

    /// The four-argument-free half of a generated counting loop:
    /// `counter = start; while counter < limit { body }`, the shape the front end's own
    /// `while` takes.
    fn counter_loop(
        &self,
        counter: HirLocalId,
        start: i64,
        limit: HirLocalId,
        body: Vec<Stmt>,
        i64_id: TyId,
    ) -> Vec<Stmt> {
        vec![
            Stmt::Assign {
                target: self.local_expr(counter, i64_id),
                value: Expr::Const(Const::Int(start), i64_id),
            },
            Stmt::Loop {
                body: vec![Stmt::If {
                    cond: Expr::Binary {
                        op: BinOp::Lt,
                        lhs: Box::new(self.local_expr(counter, i64_id)),
                        rhs: Box::new(self.local_expr(limit, i64_id)),
                        ty: self.bool_ty(),
                    },
                    then: body,
                    els: vec![Stmt::Break],
                }],
                kind: LoopKind::While,
            },
        ]
    }

    /// The latch of a generated counting loop.
    fn counter_step(&self, counter: HirLocalId, i64_id: TyId) -> Stmt {
        Stmt::Assign {
            target: self.local_expr(counter, i64_id),
            value: Expr::Binary {
                op: BinOp::Add,
                lhs: Box::new(self.local_expr(counter, i64_id)),
                rhs: Box::new(Expr::Const(Const::Int(1), i64_id)),
                ty: i64_id,
            },
        }
    }

    /// The names a nested closure or outlined body may capture from here: this frame's locals, and
    /// the variables the enclosing closure body captured (which it forwards from its environment).
    fn visible_names(&self) -> HashMap<DefId, HirLocalId> {
        let mut visible = self.local_map.clone();
        for def in self.capture_index.keys() {
            visible.entry(*def).or_insert(0);
        }
        visible
    }

    fn lower_closure(
        &mut self,
        params: &[ast::Param],
        body: &ast::Block,
        span: span::Span,
        ty: TyId,
        node: NodeId,
    ) -> Expr {
        // Free variables: outer locals referenced by the closure body.
        let mut free: Vec<DefId> = Vec::new();
        let visible = self.visible_names();
        collect_free_block(body, self.res, &visible, &mut free);

        let is_async = self.check.spawn_kinds.get(&node) == Some(&ast::SpawnKind::Async);
        // Scope-owned tasks join before their enclosing frame can be destroyed.
        let escapes = !is_async && !self.non_escaping.contains(&node);

        let saved_locals = std::mem::take(&mut self.locals);
        let saved_map = std::mem::take(&mut self.local_map);
        let saved_captures = std::mem::take(&mut self.capture_index);
        let saved_by_ref = std::mem::take(&mut self.capture_by_ref);
        let saved_tys = std::mem::take(&mut self.capture_tys);
        // The closure body is its own function: a `return` in it returns from
        // the closure, so the enclosing loops' store-backs must not run (A13-02).
        let saved_loops = std::mem::take(&mut self.loop_stack);
        let saved_pooled = std::mem::replace(&mut self.in_pooled_body, false);
        let saved_next = self.next_local;
        self.next_local = 0;

        // Captured variables are accessed directly through the environment.
        let mut capture_metas: Vec<CaptureMeta> = Vec::new();
        let mut capture_order: Vec<(DefId, TyId, bool, bool, bool, Option<EnvSource>)> = Vec::new();
        for def in free {
            if capture_order.iter().any(|(d, _, _, _, _, _)| *d == def) {
                continue;
            }
            // A variable the enclosing closure captured is captured from its environment.
            let (outer_ty, env) = match saved_map.get(&def) {
                Some(local) => (
                    saved_locals
                        .iter()
                        .find(|l| l.id == *local)
                        .map(|l| l.ty)
                        .unwrap_or(TyId(0)),
                    None,
                ),
                None => match saved_captures.get(&def).copied() {
                    Some(index) => (
                        saved_tys[index as usize],
                        Some(EnvSource {
                            index,
                            by_ref: saved_by_ref[index as usize],
                        }),
                    ),
                    None => continue,
                },
            };
            let copy = ty::is_copy(self.check, outer_ty);
            let (mutated, moved) = capture_usage(
                body,
                self.res,
                def,
                &|call| self.write_arg_ids(call),
                is_async,
            );
            // Phase 17 §5.2 (A47-07): non-escaping closures capture by reference when the
            // value is non-`Copy`, or is mutated (in the closure or anywhere in the enclosing
            // function, before or after the closure); escaping closures capture by value/move.
            // A variable the enclosing closure holds by value has no address to borrow, so it
            // stays by value here too.
            let assigned = mutated || self.fn_assigned.contains(&def);
            let outer_by_ref = env.as_ref().is_none_or(|e| e.by_ref);
            let (by_move, by_ref) = if moved {
                (true, false)
            } else if !escapes && (assigned || !copy) && outer_by_ref {
                (false, true)
            } else {
                (!copy, false)
            };
            // E1701 is the Phase 17 escaping-capture invariant. Lowering
            // chooses by-reference captures only for a closure it classifies
            // as non-escaping; the independent check is the MIR verifier
            // `analyses::mir_verify::verify_escaping_closure_captures`
            // (E1701), not a tautological assert here.
            let field_ty = outer_ty;
            let index = capture_metas.len() as u32;
            capture_metas.push(CaptureMeta {
                ty: field_ty,
                by_move,
                by_ref,
            });
            self.capture_by_ref.push(by_ref);
            self.capture_tys.push(outer_ty);
            // Phase 40 P40.4.10 / design §13: a by-move capture relocates a live
            // `@fixed_address` value into the closure environment, so it is a
            // move and must be E4010 (the checker cannot decide the capture kind;
            // that is the escape analysis above). A by-reference capture borrows
            // the value and is not recorded.
            if by_move
                && ty::type_properties_of(
                    &self.check.cx,
                    &self.check.tables,
                    &self.check.struct_instances,
                    outer_ty,
                )
                .fixed_address
            {
                self.fixed_address_moves.push(span);
            }
            capture_order.push((def, outer_ty, by_move, by_ref, mutated, env));
            self.capture_index.insert(def, index);
        }

        // Parameters. An unannotated closure parameter has no source type; its
        // checked type comes from the closure's function type, which carries
        // any contextually-inferred parameter type (Phase 48 I4 `map_error`
        // mapper lambda).
        let func_params: Vec<TyId> = match self.check.cx.kind(self.check.cx.resolve(ty)).clone() {
            TyKind::Func(sig) => sig.params,
            _ => Vec::new(),
        };
        let mut params_out = Vec::new();
        for (index, param) in params.iter().enumerate() {
            // The checker's function type is the authority for every parameter,
            // annotated or not: it lowered the annotation with the full type
            // lowering. The HIR's own `lower_type_ref` does not resolve every
            // annotation (`string`, tuples and some optionals came out `unknown`),
            // which is why those closures failed to build.
            let pty = match func_params.get(index).copied() {
                Some(t) => self.check.cx.resolve(t),
                None if matches!(param.ty.kind, ast::TypeRefKind::Error) => {
                    self.check.cx.unknown_id()
                }
                None => match self.lower_type_ref(&param.ty) {
                    ty if ty == self.check.cx.error_id() => self.check.cx.unknown_id(),
                    other => other,
                },
            };
            let access = hir_param_access(param.access);
            let id = self.alloc_local(
                self.res.def_of(param.id),
                param.name.clone(),
                pty,
                access,
                param.storage,
                param.span,
            );
            params_out.push(id);
        }

        let ret = self.check.cx.resolve(ty);
        let ret = match self.check.cx.kind(ret).clone() {
            TyKind::Func(sig) => sig.ret,
            _ => self.check.cx.unit_id(),
        };

        let ret = if is_async {
            self.check.cx.unit_id()
        } else {
            ret
        };

        // A block body that ends in a value expression returns it (defect D3): without
        // this the body fell off its end and the closure never returned its value.
        let mut stmts = Vec::new();
        let returns_tail = !matches!(
            self.check.cx.kind(self.check.cx.resolve(ret)),
            TyKind::Unit | TyKind::Never
        );
        let count = body.stmts.len();
        for (index, stmt) in body.stmts.iter().enumerate() {
            match &stmt.kind {
                ast::StmtKind::Expr(tail) if returns_tail && index + 1 == count => {
                    let value = self.lower_expr(tail);
                    stmts.push(Stmt::Return(Some(value)));
                }
                _ => self.lower_stmt(stmt, &mut stmts),
            }
        }

        let closure_id = self.next_closure;
        self.next_closure += 1;
        let ordinal = self.next_closure_in_fn;
        self.next_closure_in_fn += 1;
        let closure_body = Body {
            params: params_out,
            locals: std::mem::take(&mut self.locals),
            stmts,
            ret,
        };
        self.closures.push(ClosureFn {
            is_async,
            is_parallel_worker: false,
            id: closure_id,
            owner: self.current_fn,
            ordinal,
            params: closure_body.params.clone(),
            captures: capture_metas,
            body: closure_body,
        });

        // Use-site captures refer to the enclosing function's locals.
        let uses: Vec<CaptureUse> = capture_order
            .iter()
            .filter_map(|(def, value_ty, by_move, by_ref, write, env)| match env {
                Some(env) => Some(CaptureUse {
                    source: 0,
                    value_ty: *value_ty,
                    by_move: *by_move,
                    by_ref: *by_ref,
                    write: *write,
                    env: Some(*env),
                    span,
                }),
                None => saved_map.get(def).map(|local| CaptureUse {
                    source: *local,
                    value_ty: *value_ty,
                    by_move: *by_move,
                    by_ref: *by_ref,
                    write: *write,
                    env: None,
                    span,
                }),
            })
            .collect();

        // Restore the enclosing function.
        self.locals = saved_locals;
        self.local_map = saved_map;
        self.capture_index = saved_captures;
        self.capture_by_ref = saved_by_ref;
        self.capture_tys = saved_tys;
        self.loop_stack = saved_loops;
        self.in_pooled_body = saved_pooled;
        self.next_local = saved_next;

        Expr::Closure {
            id: closure_id,
            captures: uses,
            ty,
            span,
        }
    }

    // -- helpers -----------------------------------------------------------

    fn alloc_local(
        &mut self,
        def: Option<DefId>,
        name: Symbol,
        ty: TyId,
        access: HirAccess,
        storage: Option<StorageIntent>,
        span: span::Span,
    ) -> HirLocalId {
        let id = self.next_local;
        self.next_local += 1;
        // Phase 32 §5.1/§6.1 (`effective_align`): an explicit `@align(N)` on a
        // binding is a *minimum* — the effective alignment is never weaker than
        // the type's natural alignment (`effective_align = max(required, declared)`,
        // §6.1). Clamp here, where the value crosses into the backends, so C's
        // `_Alignas` and the LLVM `alloca` agree (A32-06).
        let align = def
            .and_then(|d| self.check.local_align.get(&d).copied())
            .map(|n| {
                n.max(
                    ty::size_align(&self.check.tables, &self.check.cx, ty)
                        .1
                        .max(1),
                )
            });
        self.locals.push(LocalDecl {
            id,
            def,
            name,
            ty,
            access,
            storage,
            span,
            align,
            parallel: None,
        });
        if let Some(def) = def {
            self.local_map.insert(def, id);
        }
        id
    }

    /// Phase 47 increment E: record that `local` is a parallel-storage binding
    /// (`let local` / `let reduce`), so MIR and the conflict analysis see it.
    fn mark_parallel_storage(&mut self, local: HirLocalId, kind: ParallelStorage) {
        if let Some(decl) = self.locals.iter_mut().find(|l| l.id == local) {
            decl.parallel = Some(kind);
        }
    }

    /// Phase 47 increment I: the declared combine of a reducer *view* the pooled
    /// body writes. The outline's own `reducers` map cannot name it, because the
    /// enclosing binding is a capture there, not a local.
    fn pooled_view_combine(&self, target: &ast::Expr) -> Option<ast::ReduceCombine> {
        let def = self.res.def_of(target.id)?;
        self.pooled_views.get(&def).and_then(|view| view.combine)
    }

    /// Phase 47 increment I: the written name denotes an enclosing per-slot view,
    /// so its store is a cell store rather than a binding assignment.
    fn pooled_view_target(&self, target: &ast::Expr) -> bool {
        matches!(self.res.def_of(target.id), Some(def) if self.pooled_views.contains_key(&def))
    }

    /// The declared combine of the reducer an assignment target denotes.
    fn reducer_combine(&self, target: &Expr) -> Option<ast::ReduceCombine> {
        match target {
            Expr::Local(local, ..) => self.reducers.get(local).copied(),
            _ => None,
        }
    }

    /// Phase 47 §21: the combine update of a reducer — the declared operator
    /// applied to the accumulator and the written operand.
    fn apply_combine(
        &mut self,
        combine: ast::ReduceCombine,
        accumulator: &ast::Expr,
        rhs: Expr,
        ty: TyId,
    ) -> Expr {
        let lhs = Box::new(self.lower_expr(accumulator));
        Self::combine_expr(combine, lhs, Box::new(rhs), ty)
    }

    /// Phase 47 21: the declared combine over two already-lowered operands. The
    /// post-join fold applies it to cells, where no AST expression exists.
    fn combine_expr(combine: ast::ReduceCombine, lhs: Box<Expr>, rhs: Box<Expr>, ty: TyId) -> Expr {
        match combine {
            ast::ReduceCombine::SaturatingAdd => Expr::Saturating {
                sub: false,
                lhs,
                rhs,
                ty,
            },
            ast::ReduceCombine::SaturatingSub => Expr::Saturating {
                sub: true,
                lhs,
                rhs,
                ty,
            },
            ast::ReduceCombine::WrappingAdd => Expr::Wrapping {
                mul: false,
                lhs,
                rhs,
                ty,
            },
            ast::ReduceCombine::WrappingMul => Expr::Wrapping {
                mul: true,
                lhs,
                rhs,
                ty,
            },
            ast::ReduceCombine::Min => Expr::MathBinary {
                op: MathBinaryOp::Min,
                lhs,
                rhs,
                ty,
            },
            ast::ReduceCombine::Max => Expr::MathBinary {
                op: MathBinaryOp::Max,
                lhs,
                rhs,
                ty,
            },
            ast::ReduceCombine::Bit(op) => Expr::Binary { op, lhs, rhs, ty },
        }
    }

    /// Phase 47 §19: the protected value's type and locking policy when the receiver
    /// is the recognized `std.sync.Shared<T, Policy>` instantiation. The critical section
    /// is compiler-owned, so the operations are recognized by name on this type, and the
    /// policy argument selects the runtime lock the backends take around the closure.
    fn shared_receiver(&self, base: &ast::Expr) -> Option<(TyId, SyncPolicy)> {
        let ty = self.check.cx.resolve(self.ty_of(base.id));
        let TyKind::Struct(def, substs) = self.check.cx.kind(ty).clone() else {
            return None;
        };
        if Some(def) != self.res.shared_type {
            return None;
        }
        let value = substs.types().first().copied()?;
        // `RwLock` is the recognized shared/exclusive pair; every other policy is the
        // exclusive `Mutex` (the checker rejects a policy that is neither, E4718).
        let policy = match substs.types().get(1).copied() {
            Some(argument) => match self.check.cx.kind(self.check.cx.resolve(argument)).clone() {
                TyKind::Struct(policy, _) if Some(policy) == self.res.rwlock_policy => {
                    SyncPolicy::RwLock
                }
                _ => SyncPolicy::Mutex,
            },
            None => SyncPolicy::Mutex,
        };
        Some((value, policy))
    }

    /// Phase 47 §20: the element type of an `Atomic<T>` receiver, when the
    /// receiver is the recognized `core.atomic.Atomic` instantiation. The type is
    /// a plain library struct, so its single argument is the element.
    fn atomic_elem(&self, base: &ast::Expr) -> Option<TyId> {
        let ty = self.check.cx.resolve(self.ty_of(base.id));
        match self.check.cx.kind(ty).clone() {
            TyKind::Struct(def, substs) if Some(def) == self.res.atomic_type => {
                substs.types().first().copied()
            }
            _ => None,
        }
    }

    /// Phase 47 §20: the ordering immediate of an atomic operation. The
    /// checker has already required an `AtomicOrdering` variant, so the lowered
    /// argument is a fieldless constructor whose variant index is the ordering;
    /// an operation that names no ordering is `SeqCst` (the design's default).
    fn atomic_order(&mut self, arg: Option<&ast::Expr>) -> AtomicOrder {
        let Some(arg) = arg else {
            return AtomicOrder::SeqCst;
        };
        match self.lower_expr(arg) {
            Expr::EnumCtor { variant, .. } => {
                let def = self.defs.get(variant);
                if def.parent != self.res.atomic_ordering {
                    return AtomicOrder::SeqCst;
                }
                match def.index {
                    Some(0) => AtomicOrder::Relaxed,
                    Some(1) => AtomicOrder::Acquire,
                    Some(2) => AtomicOrder::Release,
                    Some(3) => AtomicOrder::AcqRel,
                    _ => AtomicOrder::SeqCst,
                }
            }
            _ => AtomicOrder::SeqCst,
        }
    }

    fn temp(&mut self, span: span::Span, ty: TyId) -> HirLocalId {
        self.alloc_local(None, sym("$tmp"), ty, HirAccess::Owned, None, span)
    }

    /// A temporary that borrows its initializer (never moves the source).
    /// Destructures a tuple pattern into per-binding locals.
    fn destructure(
        &mut self,
        pat: &ast::Pat,
        scrut: HirLocalId,
        scrut_ty: TyId,
        out: &mut Vec<Stmt>,
    ) {
        match &pat.kind {
            ast::PatKind::Wild
            | ast::PatKind::None
            | ast::PatKind::Literal(_)
            | ast::PatKind::Range { .. } => {}
            ast::PatKind::Binding { name, access, .. } => {
                let access = match *access {
                    None => HirAccess::Read,
                    Some(a) => hir_access(Some(a)),
                };
                let local = self.alloc_local(
                    self.res.def_of(pat.id),
                    name.clone(),
                    scrut_ty,
                    access,
                    None,
                    pat.span,
                );
                out.push(Stmt::Let {
                    local,
                    init: Some(self.local_expr(scrut, scrut_ty)),
                });
            }
            ast::PatKind::Tuple(elems) => {
                for (index, elem) in elems.iter().enumerate() {
                    let elem_ty = self.tuple_element_ty(scrut_ty, index);
                    let tmp = self.temp_read(elem.span, elem_ty);
                    out.push(Stmt::Let {
                        local: tmp,
                        init: Some(Expr::TupleField {
                            value: Box::new(self.local_expr(scrut, scrut_ty)),
                            index: index as u32,
                            ty: elem_ty,
                            span: elem.span,
                        }),
                    });
                    if !matches!(elem.kind, ast::PatKind::Wild) {
                        self.destructure(elem, tmp, elem_ty, out);
                    }
                }
            }
            _ => {}
        }
    }

    /// The type of a tuple's `index`-th element (pack tuples are flattened).
    fn tuple_element_ty(&self, ty: TyId, index: usize) -> TyId {
        let resolved = self.check.cx.resolve(ty);
        match self.check.cx.kind(resolved).clone() {
            TyKind::Tuple(elems) => elems
                .get(index)
                .copied()
                .unwrap_or_else(|| self.check.cx.error_id()),
            TyKind::PackTuple { fixed, pack } => {
                let mut elems = fixed;
                if pack.is_some() {
                    elems.push(self.check.cx.error_id());
                }
                elems
                    .get(index)
                    .copied()
                    .unwrap_or_else(|| self.check.cx.error_id())
            }
            _ => self.check.cx.error_id(),
        }
    }

    fn temp_read(&mut self, span: span::Span, ty: TyId) -> HirLocalId {
        self.alloc_local(None, sym("$tmp"), ty, HirAccess::Read, None, span)
    }

    /// Lowers `arg` exactly once into a fresh read temporary, returning the
    /// binding statement and a read of the temporary. A desugared built-in must
    /// lower each operand only once: re-lowering a call expression duplicates
    /// its side effects (A30-03).
    fn lower_once(&mut self, arg: &ast::Expr) -> (Stmt, Expr) {
        let init = self.lower_expr(arg);
        self.bind_once(init, self.ty_of(arg.id), arg.span)
    }

    fn bind_once(&mut self, init: Expr, ty: TyId, span: span::Span) -> (Stmt, Expr) {
        let local = self.temp_read(span, ty);
        let binding = Stmt::Let {
            local,
            init: Some(init),
        };
        (binding, self.local_expr(local, ty))
    }

    /// Prepares the initializer for a read temp over an `if let`/`while let`/
    /// `match` scrutinee. A place projection (`s.o`) is materialized into a
    /// value temp first, so MIR's read-access shortcut borrows the projected
    /// value rather than the whole base (which would drop the projection).
    fn scrutinee_read_init(&mut self, scrutinee: &ast::Expr, ty: TyId) -> (Vec<Stmt>, Expr) {
        let expr = self.lower_expr(scrutinee);
        if matches!(expr, Expr::Local(..)) {
            return (Vec::new(), expr);
        }
        // The materialization borrows the projection (the comment above): use a
        // read temporary, so a `match`/`if let`/`while let` scrutinee does not
        // consume the projected field. An explicit `move` scrutinee still owns.
        let value = if matches!(expr, Expr::Move { .. }) {
            self.temp(scrutinee.span, ty)
        } else {
            self.temp_read(scrutinee.span, ty)
        };
        let init = Stmt::Let {
            local: value,
            init: Some(expr),
        };
        (vec![init], self.local_expr(value, ty))
    }

    /// A temporary with an explicit access intent.
    fn temp_with(&mut self, span: span::Span, ty: TyId, access: HirAccess) -> HirLocalId {
        self.alloc_local(None, sym("$tmp"), ty, access, None, span)
    }

    /// The element store-backs of every enclosing `for write … of` loop,
    /// innermost first (Phase 13 §5.4b, A13-02). A `return` — and the
    /// `try … else`/`?` residual return — leaves all of them, so each writes its
    /// current element back before the function returns.
    fn enclosing_store_backs(&self) -> Vec<Stmt> {
        self.loop_stack
            .iter()
            .rev()
            .filter_map(|ctx| ctx.clone())
            .collect()
    }

    fn ty_of(&self, node: NodeId) -> TyId {
        // Phase 55 §2.1 item 7: inside a `for field` expansion a node's type is
        // the one recorded for this field, which can differ from its base entry
        // (`v.(f)` on a heterogeneous struct). The checker writes a node of an
        // enclosing iteration to that iteration's layer, so the paths are tried
        // from the innermost out.
        if let Some(ty) = self.field_ty(node) {
            return self.comptime_subst.get(&ty).copied().unwrap_or(ty);
        }
        let ty = self
            .check
            .types
            .get(&node)
            .copied()
            .unwrap_or_else(|| self.check.cx.error_id());
        self.comptime_subst.get(&ty).copied().unwrap_or(ty)
    }

    /// The type the checker recorded for `node` in the `for field` iteration being
    /// lowered, or in the innermost enclosing one that saw it (phase 55 §2.1
    /// item 7).
    fn field_ty(&self, node: NodeId) -> Option<TyId> {
        for len in (1..=self.field_path.len()).rev() {
            let path = &self.field_path[..len];
            if let Some(layer) = self.check.field_types.get(path) {
                if let Some(&ty) = layer.get(&node) {
                    return Some(ty);
                }
            }
        }
        None
    }

    /// The `for item` iteration that binds the handle `expr` names, innermost
    /// first (phase 55 §2.3 items 4-6).
    fn item_of_handle(&self, expr: &ast::Expr) -> Option<ty::check::ItemContext> {
        if !matches!(expr.kind, ast::ExprKind::Path(_)) {
            return None;
        }
        let def = self.res.def_of(expr.id)?;
        self.item_context(def)
    }

    /// The `for item` iteration that binds `handle`, innermost first.
    fn item_context(&self, handle: DefId) -> Option<ty::check::ItemContext> {
        self.item_stack
            .iter()
            .rev()
            .find(|context| context.handle == handle)
            .cloned()
    }

    /// The `for field` iteration that binds the handle `expr` names, innermost
    /// first (phase 55 §2.1 items 3-5).
    fn field_of_handle(&self, expr: &ast::Expr) -> Option<(DefId, ty::FieldInfo)> {
        if !matches!(expr.kind, ast::ExprKind::Path(_)) {
            return None;
        }
        let def = self.res.def_of(expr.id)?;
        self.field_stack
            .iter()
            .rev()
            .find(|context| context.handle == def)
            .map(|context| (def, context.field.clone()))
    }

    /// Lowers a value a store consumes (a `RawColumn` element write or push, P41.3.9)
    /// as an owned `move` operand, so a non-`Copy` source is moved rather than copied.
    fn consumed_value(&mut self, value: &ast::Expr) -> Expr {
        let ty = self.ty_of(value.id);
        Expr::Move {
            value: Box::new(self.lower_expr(value)),
            ty,
        }
    }

    fn local_of(&self, def: DefId) -> Option<HirLocalId> {
        self.local_map.get(&def).copied()
    }

    // -- statements --------------------------------------------------------

    fn lower_block_stmts(&mut self, block: &ast::Block, out: &mut Vec<Stmt>) {
        for stmt in &block.stmts {
            self.lower_stmt(stmt, out);
        }
    }

    fn lower_stmt(&mut self, stmt: &ast::Stmt, out: &mut Vec<Stmt>) {
        diag::cancel::checkpoint();
        use ast::StmtKind;
        match &stmt.kind {
            StmtKind::Let {
                placeholder_name: name,
                name_span,
                init,
                access,
                storage,
                pat,
                parallel,
                ..
            } => {
                let ty = self.ty_of(stmt.id);
                if matches!(storage, Some(StorageIntent::Static)) {
                    // A local static's value is folded into a single persistent
                    // module-level storage; the declaration emits no runtime
                    // code (Phase 45).
                    return;
                }
                if let Some(pat) = pat {
                    let init_ty = init
                        .as_ref()
                        .map(|e| self.ty_of(e.id))
                        .unwrap_or_else(|| self.check.cx.error_id());
                    let tmp = self.temp_read(stmt.span, init_ty);
                    out.push(Stmt::Let {
                        local: tmp,
                        init: init.as_ref().map(|e| self.lower_expr(e)),
                    });
                    self.destructure(pat, tmp, init_ty, out);
                    return;
                }
                if let Some(init) = init {
                    self.protected_maps
                        .binding(stmt.id, init, self.check, self.defs, self.res);
                }
                let effective_access = self
                    .res
                    .def_of(stmt.id)
                    .and_then(|def| {
                        self.check
                            .tables
                            .binding_access
                            .get(&def)
                            .copied()
                            .flatten()
                    })
                    .or(*access);
                let access = hir_access(effective_access);
                let local = self.alloc_local(
                    self.res.def_of(stmt.id),
                    name.clone(),
                    ty,
                    access,
                    *storage,
                    *name_span,
                );
                if access == HirAccess::Read {
                    self.view_locals.insert(local);
                }
                // Phase 47 increment E: mark the binding (see the helpers below).
                match parallel {
                    Some(ast::ParallelLet::Local) => {
                        self.mark_parallel_storage(local, ParallelStorage::Slot);
                    }
                    Some(ast::ParallelLet::Reduce { combine }) => {
                        self.mark_parallel_storage(local, ParallelStorage::Reducer);
                        if let Some(combine) = combine.combine() {
                            self.reducers.insert(local, combine);
                        }
                    }
                    None => {}
                }
                let init = init.as_ref().map(|e| {
                    let lowered = self.lower_expr(e);
                    // Phase 41 rev 13 (BLK-3 slice 1): a `let write` bound to a
                    // `-> write T` call is a place binding, the same shape as
                    // `let write v = place(p)`; the call yields the pointer.
                    if self.check.place_calls.contains(&e.id) {
                        Expr::Place {
                            value: Box::new(lowered),
                            ty,
                        }
                    } else {
                        lowered
                    }
                });
                out.push(Stmt::Let { local, init });
            }
            StmtKind::Expr(expr) => {
                let expr = self.lower_expr(expr);
                out.push(Stmt::Expr(expr));
            }
            StmtKind::Item(_) => {
                // Nested items are lowered as separate functions by the caller.
            }
            StmtKind::If { cond, then, els } => {
                // Phase 03 §5.12 item 3: a static `if` lowers only the selected arm; the other
                // leaves no code, storage, obligation or symbol reference.
                if let Some(&selected) = self.check.static_ifs.get(&cond.id) {
                    let mut chosen = Vec::new();
                    if selected {
                        self.lower_block_stmts(then, &mut chosen);
                    } else {
                        chosen = self.lower_else(els);
                    }
                    out.push(Stmt::Block(chosen));
                    return;
                }
                let cond = self.lower_expr(cond);
                let mut then_stmts = Vec::new();
                self.lower_block_stmts(then, &mut then_stmts);
                let els_stmts = self.lower_else(els);
                out.push(Stmt::If {
                    cond,
                    then: then_stmts,
                    els: els_stmts,
                });
            }
            StmtKind::IfLet {
                pat,
                scrutinee,
                then,
                els,
            } => {
                // Phase 16 rev 15 / Phase 54 rev 17 (54-B1): the scrutinee's
                // temporaries belong to the construct, not to the enclosing
                // statement list, so a literal `[T]` view dies after the
                // selected branch.
                let start = out.len();
                self.lower_if_let(pat, scrutinee, then, els, out);
                let block: Vec<Stmt> = out.drain(start..).collect();
                out.push(Stmt::Block(block));
            }
            StmtKind::Match { scrutinee, arms } => {
                let start = out.len();
                self.lower_match(scrutinee, arms, out);
                let block: Vec<Stmt> = out.drain(start..).collect();
                out.push(Stmt::Block(block));
            }
            StmtKind::When { arms, else_block } => {
                // Phase 55 §2.3 item 6: inside a `for item` expansion a `when` over
                // the handle is decided per member, so only the selected arm is
                // lowered (the checker checked only that arm too).
                match self.item_when_selection(arms) {
                    Some(selected) => {
                        let body = selected.map(|index| &arms[index].1).or(else_block.as_ref());
                        if let Some(block) = body {
                            self.lower_block_stmts(block, out);
                        }
                    }
                    None => {
                        let mut lowered = Vec::new();
                        for (predicate, body) in arms {
                            let pred = self.lower_predicate(predicate, &HashMap::new());
                            let mut body_stmts = Vec::new();
                            self.lower_block_stmts(body, &mut body_stmts);
                            lowered.push((pred, body_stmts));
                        }
                        let mut else_stmts = Vec::new();
                        if let Some(block) = else_block {
                            self.lower_block_stmts(block, &mut else_stmts);
                        }
                        out.push(Stmt::When {
                            arms: lowered,
                            else_block: else_stmts,
                        });
                    }
                }
            }
            StmtKind::While { cond, body } => {
                let cond = self.lower_expr(cond);
                let mut body_stmts = Vec::new();
                // A `break`/`continue` here exits *this* loop, not an enclosing
                // `for write … of`, so its context is `None` (A13-02).
                self.loop_stack.push(None);
                self.lower_block_stmts(body, &mut body_stmts);
                self.loop_stack.pop();
                out.push(Stmt::Loop {
                    body: vec![Stmt::If {
                        cond,
                        then: body_stmts,
                        els: vec![Stmt::Break],
                    }],
                    kind: LoopKind::While,
                });
            }
            StmtKind::WhileLet {
                pat,
                scrutinee,
                body,
            } => {
                self.lower_while_let(pat, scrutinee, body, out);
            }
            StmtKind::Region { body } => {
                let before = self.next_local;
                let mut body_stmts = Vec::new();
                self.lower_block_stmts(body, &mut body_stmts);
                let locals: Vec<HirLocalId> = (before..self.next_local).collect();
                out.push(Stmt::Region {
                    body: body_stmts,
                    locals,
                });
            }
            // Phase 47 §5/§6: a `parallel` region is a scoped statement list.
            // The sequential schedule is its lowering, and the DAG is analysis
            // structure built over the same nodes (the next increment).
            StmtKind::Parallel {
                body,
                iteration,
                // §5's executor request: the checker resolved the option list to the
                // values a static capacity admits (E4713 for the rest), and the region
                // marker carries it so the request is visible in MIR.
                options: _,
            } => {
                let before = self.next_local;
                let request = self
                    .check
                    .parallel_requests
                    .get(&stmt.id)
                    .copied()
                    .unwrap_or_default();
                let mut body_stmts = Vec::new();
                // Phase 47 increment I: a `parallel for` the worker pool can run is
                // dispatched instead of evaluated serially; anything else (a
                // destructuring binding, a non-range iterable, a `local`/`reduce`
                // declared in the body, an element the drop analysis cannot duplicate
                // trivially) keeps the serial schedule.
                // Keep the same captures, accesses and effect sites under forced serial
                // execution. The MIR dispatch decides the schedule after HIR analysis.
                let pooled = if *iteration {
                    self.lower_pooled_for(body, request)
                } else {
                    None
                };
                match pooled {
                    Some(pooled) => body_stmts = pooled,
                    None => {
                        self.serial_step_loop = *iteration && self.res.parallel_step.is_some();
                        self.lower_block_stmts(body, &mut body_stmts);
                        self.serial_step_loop = false;
                    }
                }
                let locals: Vec<HirLocalId> = (before..self.next_local).collect();
                out.push(Stmt::Parallel {
                    body: body_stmts,
                    locals,
                    iteration: *iteration,
                    request,
                    // A `parallel for` region@s one node is the loop (D.1), whether the
                    // lowering dispatches it or expands it serially, so the body is one
                    // DAG node rather than one per statement the lowering produced.
                    one_node: *iteration,
                });
            }
            // Phase 47 §24: the phase boundary travels as its own statement so the
            // DAG can order the nodes on either side of it.
            StmtKind::Join => out.push(Stmt::Join),
            // Phase 47 §4: the async scope lowers to its body — v1's serial schedule
            // joins at the closing brace, which is the scope's own invariant.
            StmtKind::Concurrent { body } => {
                let mut body_stmts = Vec::new();
                self.lower_block_stmts(body, &mut body_stmts);
                out.push(Stmt::Concurrent { body: body_stmts });
            }
            // Phase 47 §4.1: the resolved kind keeps the two constructs distinct from
            // here on, and the spawned work lowers inline (it cannot outlive its
            // region). An unresolved `spawn` is already E4704; the fallback only
            // keeps lowering total.
            StmtKind::Spawn { body } => {
                let kind = self
                    .check
                    .spawn_kinds
                    .get(&stmt.id)
                    .copied()
                    .unwrap_or(ast::SpawnKind::Parallel);
                let mut body_stmts = Vec::new();
                if kind == ast::SpawnKind::Async {
                    // A call contributes its existing Task; a block is a cold body.
                    let direct_task = match body.stmts.as_slice() {
                        [ast::Stmt {
                            kind: StmtKind::Expr(expr),
                            ..
                        }] if body.span == expr.span => {
                            self.check.types.get(&expr.id).is_some_and(|ty| {
                                ty::task_output(&self.check.cx, &self.check.tables, *ty).is_some()
                            })
                        }
                        _ => false,
                    };
                    if direct_task {
                        self.lower_block_stmts(body, &mut body_stmts);
                    } else if let Some(&closure_ty) = self.check.types.get(&stmt.id) {
                        let closure = self.lower_closure(&[], body, stmt.span, closure_ty, stmt.id);
                        let TyKind::Func(sig) = self.check.cx.kind(closure_ty) else {
                            unreachable!("checked async spawn closure signature")
                        };
                        body_stmts.push(Stmt::Expr(Expr::Call {
                            callee: Callee::Indirect(Box::new(closure)),
                            args: Vec::new(),
                            ty: sig.ret,
                            span: stmt.span,
                        }));
                    } else {
                        self.errors.push(
                            diag::Diagnostic::error(
                                "E9000",
                                "async spawn requires a checked core.task signature",
                            )
                            .with_primary(stmt.span, "discover core.task before lowering"),
                        );
                    }
                } else {
                    self.lower_block_stmts(body, &mut body_stmts);
                }
                out.push(Stmt::Spawn {
                    body: body_stmts,
                    kind,
                });
            }
            StmtKind::For {
                access,
                binding,
                binding_span,
                kind,
                iter,
                body,
                pat,
                ..
            } => {
                let start = out.len();
                self.lower_for(
                    *access,
                    binding,
                    *binding_span,
                    self.res.def_of(stmt.id),
                    *kind,
                    iter,
                    body,
                    pat.as_ref(),
                    stmt.id,
                    out,
                );
                // Phase 16 rev 15 / Phase 54 rev 17 (54-B1): the loop operand's
                // temporaries belong to the loop, not to the enclosing statement
                // list. The wrapper's scope ends after the loop, so a literal
                // `[T]` consumed by `head([..])` is dropped after it (and the
                // loop's own iterator temps are scoped there too).
                let block: Vec<Stmt> = out.drain(start..).collect();
                out.push(Stmt::Block(block));
            }
            // Phase 55 §2.1: the loop is unrolled, one copy of the body per
            // field, each with that field's path so a node reads its per-field type.
            StmtKind::ForField {
                name_id, of, body, ..
            } => {
                let domain = self.check.cx.resolve(self.ty_of(of.id));
                let fields = ty::type_field_infos(
                    &self.check.cx,
                    &self.check.tables,
                    &self.check.struct_instances,
                    domain,
                );
                if matches!(
                    self.check.cx.kind(domain),
                    TyKind::Param(_) | TyKind::Infer(_)
                ) {
                    // Phase 55 rev 9 (P55-11): the domain is a type parameter, so
                    // the loop is expanded once per instantiation of the enclosing
                    // function, then once per field. The checker's per-instance
                    // layer supplies the substituted domain and every node's type;
                    // MIR keeps only the block of the instantiation it is lowering.
                    if let Some(handle) = self.res.def_of(*name_id) {
                        // A nested loop belongs to the instantiation of the loop
                        // that encloses it: both domains are parameters of the same
                        // invocation.
                        let enclosing = self.field_path.iter().find_map(|step| match step {
                            ty::FieldStep::Instance(index) => Some(*index),
                            ty::FieldStep::Field { .. } => None,
                        });
                        let instances: Vec<u32> = self
                            .check
                            .instances
                            .iter()
                            .enumerate()
                            .filter(|(_, (def, _))| *def == self.current_fn)
                            .map(|(index, _)| index as u32)
                            .filter(|index| enclosing.is_none_or(|only| only == *index))
                            .collect();
                        for instance in instances {
                            self.field_path.push(ty::FieldStep::Instance(instance));
                            let concrete =
                                self.field_ty(of.id).unwrap_or_else(|| self.ty_of(of.id));
                            let infos = ty::type_field_infos(
                                &self.check.cx,
                                &self.check.tables,
                                &self.check.struct_instances,
                                concrete,
                            );
                            let mut block = Vec::new();
                            for (index, field) in infos.into_iter().enumerate() {
                                self.field_path.push(ty::FieldStep::Field {
                                    loop_node: stmt.id,
                                    index: index as u16,
                                });
                                self.field_stack.push(ty::check::FieldContext {
                                    handle,
                                    domain: concrete,
                                    field,
                                });
                                let mut expansion = Vec::new();
                                self.lower_block_stmts(body, &mut expansion);
                                block.push(Stmt::Block(expansion));
                                self.field_stack.pop();
                                self.field_path.pop();
                            }
                            self.field_path.pop();
                            out.push(Stmt::InstanceExpansion {
                                instance,
                                span: stmt.span,
                                body: block,
                            });
                        }
                    }
                } else if let Some(handle) = self.res.def_of(*name_id) {
                    for (index, field) in fields.into_iter().enumerate() {
                        self.field_path.push(ty::FieldStep::Field {
                            loop_node: stmt.id,
                            index: index as u16,
                        });
                        self.field_stack.push(ty::check::FieldContext {
                            handle,
                            domain,
                            field,
                        });
                        // One scope per expansion, so the body's locals end with
                        // their own iteration (phase 55 rev 8).
                        let mut expansion = Vec::new();
                        self.lower_block_stmts(body, &mut expansion);
                        out.push(Stmt::Block(expansion));
                        self.field_stack.pop();
                        self.field_path.pop();
                    }
                }
            }
            // Phase 55 §2.3 item 4: the loop is unrolled, one copy of the body per
            // member, each with that member's path so `c.Type` reads its own type.
            StmtKind::ForItem {
                name_id, of, body, ..
            } => {
                let Some(handle) = self.res.def_of(*name_id) else {
                    return;
                };
                let Some(set) = self.res.def_of(of.id) else {
                    return;
                };
                let members = self
                    .check
                    .tables
                    .item_members
                    .get(&set)
                    .cloned()
                    .unwrap_or_default();
                for (index, member) in members.into_iter().enumerate() {
                    self.field_path.push(ty::FieldStep::Field {
                        loop_node: stmt.id,
                        index: index as u16,
                    });
                    self.item_stack
                        .push(ty::check::ItemContext { handle, member });
                    // One scope per expansion, so the body's locals end with their
                    // own iteration (phase 55 rev 8).
                    let mut expansion = Vec::new();
                    self.lower_block_stmts(body, &mut expansion);
                    out.push(Stmt::Block(expansion));
                    self.item_stack.pop();
                    self.field_path.pop();
                }
            }
            StmtKind::ForType {
                name_id,
                types,
                domain,
                body,
                ..
            } => {
                let param = self
                    .res
                    .def_of(*name_id)
                    .and_then(|def| self.check.tables.param_tys.get(&def).copied());
                let index_var = self.res.def_of(*name_id);
                match domain {
                    ForDomain::Pack => {
                        let mut body_stmts = Vec::new();
                        self.lower_block_stmts(body, &mut body_stmts);
                        let pack_param = types.first().map(|t| self.ty_of(t.id));
                        let var_def = self.res.def_of(*name_id);
                        if let (Some(pack_param), Some(var_def)) = (pack_param, var_def) {
                            out.push(Stmt::ForTypePack {
                                pack_param,
                                var_def,
                                body: body_stmts,
                                span: body.span,
                            });
                        } else {
                            out.extend(body_stmts);
                        }
                    }
                    ForDomain::Fields => {
                        // `for type F of T.Fields`: expand per field when the
                        // base type is concrete; otherwise defer.
                        let of = types
                            .first()
                            .map(|t| self.check.cx.resolve(self.ty_of(t.id)));
                        let var_def = self.res.def_of(*name_id);
                        if let (Some(of), Some(var_def)) = (of, var_def) {
                            let fields = ty::type_fields_of(
                                &self.check.cx,
                                &self.check.tables,
                                &self.check.struct_instances,
                                of,
                            );
                            if matches!(self.check.cx.kind(of), TyKind::Param(_) | TyKind::Infer(_))
                            {
                                let mut body_stmts = Vec::new();
                                self.lower_block_stmts(body, &mut body_stmts);
                                out.push(Stmt::ForTypeFields {
                                    of,
                                    var_def,
                                    body: body_stmts,
                                });
                            } else if let Some(param) = param {
                                for (idx, (_, field_ty)) in fields.into_iter().enumerate() {
                                    self.comptime_subst.insert(param, field_ty);
                                    if let Some(v) = index_var {
                                        self.comptime_index.insert(v, idx as i64);
                                    }
                                    // One scope per expansion (phase 55 rev 8).
                                    let mut expansion = Vec::new();
                                    self.lower_block_stmts(body, &mut expansion);
                                    out.push(Stmt::Block(expansion));
                                    self.comptime_subst.remove(&param);
                                    if let Some(v) = index_var {
                                        self.comptime_index.remove(&v);
                                    }
                                }
                            }
                        }
                    }
                    ForDomain::Interfaces | ForDomain::GenericArguments => {
                        // `for type X of T.Interfaces` / `T.GenericArguments`:
                        // expand once per element when the base is concrete.
                        let of = types
                            .first()
                            .map(|t| self.check.cx.resolve(self.ty_of(t.id)));
                        let var_def = self.res.def_of(*name_id);
                        if let (Some(of), Some(var_def)) = (of, var_def) {
                            let elems = if *domain == ForDomain::Interfaces {
                                ty::type_interfaces_of(&self.check.cx, &self.check.tables, of)
                            } else {
                                ty::type_generic_args_of(&self.check.cx, of)
                            };
                            if matches!(self.check.cx.kind(of), TyKind::Param(_) | TyKind::Infer(_))
                            {
                                let mut body_stmts = Vec::new();
                                self.lower_block_stmts(body, &mut body_stmts);
                                out.push(if *domain == ForDomain::Interfaces {
                                    Stmt::ForTypeInterfaces {
                                        of,
                                        var_def,
                                        body: body_stmts,
                                    }
                                } else {
                                    Stmt::ForTypeGenericArgs {
                                        of,
                                        var_def,
                                        body: body_stmts,
                                    }
                                });
                            } else if let Some(param) = param {
                                for (idx, elem) in elems.into_iter().enumerate() {
                                    self.comptime_subst.insert(param, elem);
                                    if let Some(v) = index_var {
                                        self.comptime_index.insert(v, idx as i64);
                                    }
                                    // One scope per expansion (phase 55 rev 8).
                                    let mut expansion = Vec::new();
                                    self.lower_block_stmts(body, &mut expansion);
                                    out.push(Stmt::Block(expansion));
                                    self.comptime_subst.remove(&param);
                                    if let Some(v) = index_var {
                                        self.comptime_index.remove(&v);
                                    }
                                }
                            }
                        }
                    }
                    ForDomain::List => {
                        let elems: Vec<TyId> = types.iter().map(|t| self.ty_of(t.id)).collect();
                        for (idx, elem) in elems.into_iter().enumerate() {
                            if let Some(v) = index_var {
                                self.comptime_index.insert(v, idx as i64);
                            }
                            if let Some(param) = param {
                                self.comptime_subst.insert(param, elem);
                            }
                            // One scope per expansion (phase 55 rev 8).
                            let mut expansion = Vec::new();
                            self.lower_block_stmts(body, &mut expansion);
                            out.push(Stmt::Block(expansion));
                            if let Some(param) = param {
                                self.comptime_subst.remove(&param);
                            }
                            if let Some(v) = index_var {
                                self.comptime_index.remove(&v);
                            }
                        }
                    }
                    ForDomain::Elements => {
                        // `for type E of T.Elements`: expand per tuple element
                        // when the base is concrete; otherwise defer.
                        let of = types
                            .first()
                            .map(|t| self.check.cx.resolve(self.ty_of(t.id)));
                        let var_def = self.res.def_of(*name_id);
                        if let (Some(of), Some(var_def)) = (of, var_def) {
                            let elems = ty::type_elements_of(&self.check.cx, of);
                            if matches!(self.check.cx.kind(of), TyKind::Param(_) | TyKind::Infer(_))
                            {
                                let mut body_stmts = Vec::new();
                                self.lower_block_stmts(body, &mut body_stmts);
                                out.push(Stmt::ForTypeElements {
                                    of,
                                    var_def,
                                    body: body_stmts,
                                });
                            } else if let Some(param) = param {
                                for (idx, elem) in elems.into_iter().enumerate() {
                                    self.comptime_subst.insert(param, elem);
                                    if let Some(v) = index_var {
                                        self.comptime_index.insert(v, idx as i64);
                                    }
                                    // One scope per expansion (phase 55 rev 8).
                                    let mut expansion = Vec::new();
                                    self.lower_block_stmts(body, &mut expansion);
                                    out.push(Stmt::Block(expansion));
                                    self.comptime_subst.remove(&param);
                                    if let Some(v) = index_var {
                                        self.comptime_index.remove(&v);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            // Phase 13 §5.4b (A13-02): leaving the innermost loop writes its
            // current `for write … of` element back first. A `break`/`continue`
            // exits only the innermost loop, so only its store-back runs (an
            // enclosing `for write` keeps iterating).
            StmtKind::Break => {
                if let Some(Some(store_back)) = self.loop_stack.last() {
                    out.push(store_back.clone());
                }
                out.push(Stmt::Break);
            }
            StmtKind::Continue => {
                if self.loop_stack.is_empty() {
                    // Phase 47 increment H0: the checker accepts `continue` outside any loop only
                    // directly in the body of a pooled `parallel for`, which is outlined as a unit
                    // function with no loop around it (its loop is the runtime's chunk loop), so
                    // the iteration ends by returning from the outlined body. It used to lower to a
                    // `continue` with no loop to target, which the MIR dropped (the rest of the
                    // iteration ran).
                    out.push(Stmt::Return(None));
                } else {
                    if let Some(Some(store_back)) = self.loop_stack.last() {
                        out.push(store_back.clone());
                    }
                    out.push(Stmt::Continue);
                }
            }
            StmtKind::Return(value) => {
                // Phase 13 §5.4b (A13-02): a `return` leaves every enclosing
                // `for write … of` loop, so all their store-backs run, innermost
                // first. The value is evaluated into a temporary first so it
                // observes the state at the `return`, before the store-backs
                // commit the loop bindings back into the collection.
                let store_backs = self.enclosing_store_backs();
                let ret = match value {
                    Some(e) if !store_backs.is_empty() => {
                        let ty = self.ty_of(e.id);
                        let tmp = self.temp(e.span, ty);
                        let init = self.lower_expr(e);
                        out.push(Stmt::Let {
                            local: tmp,
                            init: Some(init),
                        });
                        Some(self.local_expr(tmp, ty))
                    }
                    other => other.as_ref().map(|e| self.lower_expr(e)),
                };
                out.extend(store_backs);
                out.push(Stmt::Return(ret));
            }
        }
    }

    /// The expression form of a static `if` (Phase 03 §5.12): only the selected arm is
    /// lowered, as a block that yields its value (or none, for a `Unit` `if`).
    fn lower_static_if_expr(
        &mut self,
        expr: &ast::Expr,
        then: &ast::Block,
        els: &Option<Box<ast::Expr>>,
        selected: bool,
        ty: TyId,
    ) -> Expr {
        if matches!(self.check.cx.kind(self.check.cx.resolve(ty)), TyKind::Unit) {
            let mut stmts = Vec::new();
            if selected {
                self.lower_block_stmts(then, &mut stmts);
            } else if let Some(els) = els {
                stmts = self.lower_expr_block(els);
            }
            return Expr::Block {
                stmts,
                tail: None,
                ty,
            };
        }
        let tmp = self.temp_read(expr.span, ty);
        let chosen = if selected {
            self.lower_branch_value(then, tmp, ty)
        } else {
            match els {
                Some(els) => self.lower_else_value(els, tmp, ty),
                None => Vec::new(),
            }
        };
        let mut stmts = vec![Stmt::Let {
            local: tmp,
            init: None,
        }];
        stmts.extend(chosen);
        Expr::Block {
            stmts,
            tail: Some(Box::new(self.local_expr(tmp, ty))),
            ty,
        }
    }

    fn lower_else(&mut self, els: &Option<Box<ast::Stmt>>) -> Vec<Stmt> {
        let mut out = Vec::new();
        if let Some(els) = els {
            match &els.kind {
                ast::StmtKind::Expr(ast::Expr {
                    kind: ast::ExprKind::Block(block),
                    ..
                }) => self.lower_block_stmts(block, &mut out),
                _ => self.lower_stmt(els, &mut out),
            }
        }
        out
    }

    /// `lhs ?? rhs` (Phase 03 §5.4n, rev 20): a **by-value `match`** over the
    /// left operand. The operand is consumed exactly like a `let` initializer —
    /// a whole place is moved, a field projection is a partial move, a `Copy`
    /// value is copied — and the `some` arm extracts the payload **by move**.
    /// `if let` would borrow its scrutinee; `??` consumes it. The right operand
    /// is lowered only into the `none` arm, which is what makes evaluation lazy.
    fn lower_coalesce(
        &mut self,
        lhs: &ast::Expr,
        rhs: &ast::Expr,
        ty: TyId,
        span: span::Span,
    ) -> Expr {
        let lhs_ty = self.ty_of(lhs.id);
        let inner_ty = match self.check.cx.kind(self.check.cx.resolve(lhs_ty)).clone() {
            TyKind::Optional(inner) => inner,
            _ => self.check.cx.error_id(),
        };
        // `T? ?? T` yields the payload and `T? ?? T?` re-wraps it. When `T` is itself
        // optional (`i32?? ?? i32?`) the first form's result is an optional too, so the
        // result type alone cannot tell them apart: the second form is the one whose
        // result is the payload type wrapped once more (A03-21).
        let result_is_optional = self.check.cx.resolve(ty) != self.check.cx.resolve(inner_ty)
            && matches!(
                self.check.cx.kind(self.check.cx.resolve(ty)),
                TyKind::Optional(_)
            );
        // Consume the left operand into the match scrutinee through the same
        // initializer path a `let` uses. `move(…)` is what makes a place operand
        // a move (and a field projection a partial move) instead of a borrowing
        // read; a `Copy` operand is still an ordinary copy.
        let scrut = self.temp(lhs.span, lhs_ty);
        let scrut_init = Expr::Move {
            value: Box::new(self.lower_expr(lhs)),
            ty: lhs_ty,
        };
        let result = self.temp(span, ty);
        // A consuming extraction: `Rvalue::MovePayload` for a non-`Copy`
        // payload (the same extraction required extraction uses), a read for a
        // `Copy` one. `by_move` selects the consuming form.
        let payload = self.alloc_local(
            None,
            sym("$coalesce"),
            inner_ty,
            HirAccess::Owned,
            None,
            lhs.span,
        );
        let mut then_stmts = vec![Stmt::Let {
            local: payload,
            init: Some(Expr::Payload {
                value: Box::new(self.local_expr(scrut, lhs_ty)),
                variant: VariantRef::OptionalSome,
                index: 0,
                ty: inner_ty,
                by_move: true,
            }),
        }];
        let payload_value = self.local_expr(payload, inner_ty);
        let then_value = if result_is_optional {
            Expr::MaybeCtor {
                some: true,
                value: Some(Box::new(payload_value)),
                ty,
            }
        } else {
            payload_value
        };
        then_stmts.push(Stmt::Assign {
            target: self.local_expr(result, ty),
            value: then_value,
        });
        let else_stmts = vec![Stmt::Assign {
            target: self.local_expr(result, ty),
            value: self.lower_expr(rhs),
        }];
        let stmts = vec![
            Stmt::Let {
                local: scrut,
                init: Some(scrut_init),
            },
            Stmt::Let {
                local: result,
                init: None,
            },
            Stmt::If {
                cond: Expr::HasVariant {
                    value: Box::new(self.local_expr(scrut, lhs_ty)),
                    variant: VariantRef::OptionalSome,
                    ty: self.bool_ty(),
                },
                then: then_stmts,
                els: else_stmts,
            },
        ];
        Expr::Block {
            stmts,
            tail: Some(Box::new(self.local_expr(result, ty))),
            ty,
        }
    }

    fn lower_if_let(
        &mut self,
        pat: &ast::Pat,
        scrutinee: &ast::Expr,
        then: &ast::Block,
        els: &Option<Box<ast::Stmt>>,
        out: &mut Vec<Stmt>,
    ) {
        let scrut_ty = self.ty_of(scrutinee.id);
        let (pre, init) = self.scrutinee_read_init(scrutinee, scrut_ty);
        out.extend(pre);
        let tmp = self.temp_read(scrutinee.span, scrut_ty);
        out.push(Stmt::Let {
            local: tmp,
            init: Some(init),
        });
        // Phase 46 rev 12: an or-pattern or nested product conditional lowers
        // through the recursive decision tree; the rejection path is `els`.
        if Self::pattern_needs_tree(pat) {
            let fail = self.lower_else(els);
            let conjuncts = [PatternConjunct {
                pat,
                val: self.local_expr(tmp, scrut_ty),
                ty: scrut_ty,
            }];
            let ctx = ArmContext {
                guard: None,
                body: then,
                fail: &fail,
            };
            self.lower_conjuncts(&conjuncts, &ctx, out);
            return;
        }
        // A bare `_`/binding over a scrutinee with no variant to test (a scalar,
        // a struct, a user enum, …) is irrefutable: bind the whole value and run
        // the body unconditionally — mirroring `lower_match_arms`'s irrefutable
        // arm. `Optional`/`Result` keep their presence test + payload bind, and a
        // canonical `@extraction_target` binding keeps its payload bind.
        // (Previously this emitted a spurious `HasVariant(OptionalSome)` test and
        // a `Payload` extraction against the non-variant scrutinee → invalid IR.)
        if matches!(pat.kind, ast::PatKind::Wild | ast::PatKind::Binding { .. })
            && !self.check.tables.pattern_extraction.contains_key(&pat.id)
            && !matches!(
                self.check.cx.kind(self.check.cx.resolve(scrut_ty)).clone(),
                TyKind::Optional(..) | TyKind::Result(..)
            )
        {
            self.bind_pattern(pat, tmp, scrut_ty, out);
            self.lower_block_stmts(then, out);
            return;
        }
        let cond = self.flat_pattern_test(pat, tmp, scrut_ty);
        let mut then_stmts = Vec::new();
        self.bind_pattern(pat, tmp, scrut_ty, &mut then_stmts);
        self.lower_block_stmts(then, &mut then_stmts);
        let els_stmts = self.lower_else(els);
        out.push(Stmt::If {
            cond,
            then: then_stmts,
            els: els_stmts,
        });
    }

    fn lower_while_let(
        &mut self,
        pat: &ast::Pat,
        scrutinee: &ast::Expr,
        body: &ast::Block,
        out: &mut Vec<Stmt>,
    ) {
        let scrut_ty = self.ty_of(scrutinee.id);
        let (pre, init) = self.scrutinee_read_init(scrutinee, scrut_ty);
        let tmp = self.temp_read(scrutinee.span, scrut_ty);
        // Phase 46 rev 12: a tree conditional re-evaluates `pre`/`init` each
        // iteration and `break`s when the pattern fails to match.
        if Self::pattern_needs_tree(pat) {
            let mut iter_stmts = pre;
            iter_stmts.push(Stmt::Let {
                local: tmp,
                init: Some(init),
            });
            let fail = vec![Stmt::Break];
            let conjuncts = [PatternConjunct {
                pat,
                val: self.local_expr(tmp, scrut_ty),
                ty: scrut_ty,
            }];
            let ctx = ArmContext {
                guard: None,
                body,
                fail: &fail,
            };
            // A `break`/`continue` in the body exits *this* loop, not an
            // enclosing `for write … of`, so its context is `None` (A13-02).
            self.loop_stack.push(None);
            self.lower_conjuncts(&conjuncts, &ctx, &mut iter_stmts);
            self.loop_stack.pop();
            out.push(Stmt::Loop {
                body: iter_stmts,
                kind: LoopKind::Loop,
            });
            return;
        }
        let not_has = Expr::Unary {
            op: UnOp::Not,
            operand: Box::new(self.flat_pattern_test(pat, tmp, scrut_ty)),
            ty: self.bool_ty(),
        };
        let mut iter_stmts = pre;
        iter_stmts.push(Stmt::Let {
            local: tmp,
            init: Some(init),
        });
        iter_stmts.push(Stmt::If {
            cond: not_has,
            then: vec![Stmt::Break],
            els: Vec::new(),
        });
        self.bind_pattern(pat, tmp, scrut_ty, &mut iter_stmts);
        // A `break`/`continue` in the body exits *this* loop, not an enclosing
        // `for write … of`, so its context is `None` (A13-02).
        self.loop_stack.push(None);
        self.lower_block_stmts(body, &mut iter_stmts);
        self.loop_stack.pop();
        out.push(Stmt::Loop {
            body: iter_stmts,
            kind: LoopKind::Loop,
        });
    }

    fn lower_match(&mut self, scrutinee: &ast::Expr, arms: &[ast::MatchArm], out: &mut Vec<Stmt>) {
        let scrut_ty = self.ty_of(scrutinee.id);
        let (pre, init) = self.scrutinee_read_init(scrutinee, scrut_ty);
        out.extend(pre);
        let tmp = self.temp_read(scrutinee.span, scrut_ty);
        out.push(Stmt::Let {
            local: tmp,
            init: Some(init),
        });
        // Or-patterns desugar to one arm per alternative sharing the body, so
        // the single-pattern dispatch below is reused unchanged. Each value
        // selects at most one alternative, so the body is evaluated once. The
        // resolver maps a name to one `DefId` across the alternatives, so the
        // body reads the binding produced by whichever alternative fires.
        // A guard applies to the whole arm, so each alternative repeats it.
        //
        // Phase 46 rev 8: the `else` fallback arm carries a synthetic `Wild`
        // pattern, so it flows through this same single-pattern lowering as an
        // irrefutable final fallback (no tag test). `else` cannot carry a guard
        // (rejected at parse time with E4612), so its guard is `None`.
        let mut flat: Vec<(&ast::Pat, Option<&ast::Expr>, &ast::Block)> = Vec::new();
        for arm in arms {
            let guard = arm.guard.as_ref();
            match &arm.pat.kind {
                ast::PatKind::Or(alts) => {
                    for alt in alts {
                        flat.push((alt, guard, &arm.body));
                    }
                }
                _ => flat.push((&arm.pat, guard, &arm.body)),
            }
        }
        let saved_view = self.pending_view;
        self.pending_view = self.expr_is_read_view(scrutinee);
        self.lower_match_arms(tmp, scrut_ty, &flat, out);
        self.pending_view = saved_view;
    }

    /// True when `pat` matches every value of `scrut_ty`, so the flat matcher may
    /// bind it without a test. A `_` and a bare binding over a scalar/struct/enum
    /// scrutinee are irrefutable. A bare binding over `Optional`/`Result` (or a
    /// canonical extraction binding) extracts a payload, so it tests the
    /// present/`Ok` case and is refutable; a tuple is irrefutable only when every
    /// element is. Everything else (literals, variants, `some`/`Ok`/`Err`/`none`)
    /// is refutable. This mirrors `ty::check_pattern`'s payload binding and the
    /// coverage engine's notion of irrefutability.
    fn pattern_is_irrefutable(&self, pat: &ast::Pat, scrut_ty: TyId) -> bool {
        match &pat.kind {
            ast::PatKind::Wild => true,
            ast::PatKind::Binding { .. } => {
                if self.check.tables.pattern_extraction.contains_key(&pat.id) {
                    return false;
                }
                !matches!(
                    self.check.cx.kind(self.check.cx.resolve(scrut_ty)).clone(),
                    TyKind::Optional(..) | TyKind::Result(..)
                )
            }
            ast::PatKind::Tuple(elems) => {
                match self.check.cx.kind(self.check.cx.resolve(scrut_ty)).clone() {
                    TyKind::Tuple(tys) if tys.len() == elems.len() => elems
                        .iter()
                        .zip(tys.iter())
                        .all(|(p, t)| self.pattern_is_irrefutable(p, *t)),
                    _ => false,
                }
            }
            _ => false,
        }
    }

    fn lower_match_arms(
        &mut self,
        tmp: HirLocalId,
        scrut_ty: TyId,
        arms: &[(&ast::Pat, Option<&ast::Expr>, &ast::Block)],
        out: &mut Vec<Stmt>,
    ) {
        let Some(((pat, guard, body), rest)) = arms.split_first() else {
            return;
        };
        // Phase 46 rev 12: a nested product or nested `Or` needs the recursive
        // decision tree. Flat patterns keep the historical lowering verbatim
        // (including the final-unguarded-arm fallback), so prior codegen is
        // unchanged.
        if Self::pattern_needs_tree(pat) {
            // The final unguarded arm is the historical unconditional fallback
            // (coverage guarantees it matches the remaining values); binding it
            // without a test mirrors the flat path and keeps every path
            // terminating. Phase 46 rev 15: a literal-containing pattern is
            // refutable at depth, so the shortcut is skipped and the tree tests
            // the literal (otherwise a trailing `.Wrap(7)` would run its body
            // for every `.Wrap`). A46-01: the shortcut also requires the pattern
            // to be irrefutable for the scrutinee — a refutable tuple arm (whose
            // product domain has no enforced coverage) must be tested, not bound
            // unconditionally, or a non-matching value would run the arm's body.
            if guard.is_none()
                && rest.is_empty()
                && !Self::pattern_mentions_literal(pat)
                && self.pattern_is_irrefutable(pat, scrut_ty)
            {
                self.bind_pattern_value(pat, self.local_expr(tmp, scrut_ty), scrut_ty, out);
                self.lower_arm_body(body, out);
                return;
            }
            let mut fail = Vec::new();
            self.lower_match_arms(tmp, scrut_ty, rest, &mut fail);
            let conjuncts = [PatternConjunct {
                pat,
                val: self.local_expr(tmp, scrut_ty),
                ty: scrut_ty,
            }];
            let ctx = ArmContext {
                guard: *guard,
                body,
                fail: &fail,
            };
            self.lower_conjuncts(&conjuncts, &ctx, out);
            return;
        }
        let irrefutable = self.pattern_is_irrefutable(pat, scrut_ty);
        // A literal test is refutable and never acts as a fallback: a trailing
        // literal arm must still test (phase-46 rev 15).
        let literal = matches!(
            pat.kind,
            ast::PatKind::Literal(_) | ast::PatKind::Range { .. }
        );
        // An unguarded `_`/bare binding, or the final unguarded non-literal arm,
        // acts as the fallback. A guarded arm never does: a false guard must
        // fall through to the remaining arms, so `rest` is lowered into the
        // guard's `else` (and, for a testable pattern, into the test `else`).
        if guard.is_none() && (irrefutable || (rest.is_empty() && !literal)) {
            self.bind_pattern(pat, tmp, scrut_ty, out);
            self.lower_arm_body(body, out);
            return;
        }
        let mut then_stmts = Vec::new();
        let cond = if irrefutable {
            // No test. Bind the whole value first so the guard can read the
            // arm's bindings; a false guard falls into `rest` below.
            self.bind_pattern(pat, tmp, scrut_ty, out);
            None
        } else {
            let cond = self.flat_pattern_test(pat, tmp, scrut_ty);
            self.bind_pattern(pat, tmp, scrut_ty, &mut then_stmts);
            Some(cond)
        };
        if let Some(guard_expr) = guard {
            let guard_cond = self.lower_expr(guard_expr);
            let mut guard_then = Vec::new();
            self.lower_arm_body(body, &mut guard_then);
            let mut els = Vec::new();
            self.lower_match_arms(tmp, scrut_ty, rest, &mut els);
            // SPEC-GAP: a false guard lowers the remaining arms a second time
            // (once here, once in the variant-test `else` below); correct but
            // duplicating. Recorded as a known trade-off in the G07 guard
            // delivery report and phase-46 rev 7.
            then_stmts.push(Stmt::If {
                cond: guard_cond,
                then: guard_then,
                els,
            });
        } else {
            self.lower_arm_body(body, &mut then_stmts);
        }
        match cond {
            Some(cond) => {
                let mut els = Vec::new();
                self.lower_match_arms(tmp, scrut_ty, rest, &mut els);
                out.push(Stmt::If {
                    cond,
                    then: then_stmts,
                    els,
                });
            }
            None => out.extend(then_stmts),
        }
    }

    /// True when `pat` cannot be handled by the flat (one-level) arm matcher and
    /// needs the recursive decision tree: a top-level tuple, an `Or`, or a
    /// nested product (a variant/`Result`/tuple below a variant/`Result`
    /// sub-pattern or inside a tuple). Flat forms keep the historical lowering
    /// verbatim (phase-46 rev 12).
    fn pattern_needs_tree(pat: &ast::Pat) -> bool {
        match &pat.kind {
            ast::PatKind::Tuple(_) | ast::PatKind::Or(_) => true,
            ast::PatKind::Enum { args, .. } => args.iter().any(Self::sub_pattern_needs_tree),
            ast::PatKind::Result { sub, .. } => Self::sub_pattern_needs_tree(sub),
            _ => false,
        }
    }

    /// True when `pat` contains a literal anywhere (phase-46 rev 15). A literal
    /// test may fail even when the outer variant is the arm's target, so a
    /// literal-containing final arm must not use the unconditional-fallback
    /// shortcut.
    fn pattern_mentions_literal(pat: &ast::Pat) -> bool {
        match &pat.kind {
            ast::PatKind::Literal(_) | ast::PatKind::Range { .. } => true,
            ast::PatKind::Or(alts) => alts.iter().any(Self::pattern_mentions_literal),
            ast::PatKind::Enum { args, .. } => args.iter().any(Self::pattern_mentions_literal),
            ast::PatKind::Result { sub, .. } => Self::pattern_mentions_literal(sub),
            ast::PatKind::Tuple(elems) => elems.iter().any(Self::pattern_mentions_literal),
            _ => false,
        }
    }

    /// True when a sub-pattern (already below the arm's outer pattern) needs the
    /// decision tree: a binding/wildcard does not, and a tuple does only when
    /// one of its elements does (a tuple of leaves is handled by the flat
    /// matcher's `destructure`).
    fn sub_pattern_needs_tree(pat: &ast::Pat) -> bool {
        match &pat.kind {
            ast::PatKind::Binding { .. } | ast::PatKind::Wild => false,
            ast::PatKind::Tuple(elems) => elems.iter().any(Self::sub_pattern_needs_tree),
            _ => true,
        }
    }

    fn payload_expr(value: Expr, variant: VariantRef, index: u32, ty: TyId) -> Expr {
        Expr::Payload {
            value: Box::new(value),
            variant,
            index,
            ty,
            by_move: false,
        }
    }

    fn tuple_field_expr(value: Expr, index: u32, ty: TyId, span: span::Span) -> Expr {
        Expr::TupleField {
            value: Box::new(value),
            index,
            ty,
            span,
        }
    }

    /// Binds a pattern to an already-projected value without testing it
    /// (the final-unguarded-arm fallback, matching the flat matcher). Nested
    /// products project their payload elements; an `Or` binds its first
    /// alternative (all alternatives share the same `DefId`s). Used by the
    /// recursive decision tree, where `value` is exactly the payload element a
    /// binding names (phase-46 rev 12); the flat `bind_pattern` path is left
    /// untouched.
    fn bind_pattern_value(&mut self, pat: &ast::Pat, value: Expr, ty: TyId, out: &mut Vec<Stmt>) {
        match &pat.kind {
            ast::PatKind::Binding { name, access, .. } => {
                let access = match *access {
                    None => HirAccess::Read,
                    Some(a) => hir_access(Some(a)),
                };
                let local = self.alloc_local(
                    self.res.def_of(pat.id),
                    name.clone(),
                    ty,
                    access,
                    None,
                    pat.span,
                );
                out.push(Stmt::Let {
                    local,
                    init: Some(value),
                });
            }
            ast::PatKind::Or(alts) => {
                if let Some(first) = alts.first() {
                    self.bind_pattern_value(first, value, ty, out);
                }
            }
            ast::PatKind::Result { is_ok, sub } => {
                let (variant, index) = if *is_ok {
                    (VariantRef::ResultOk, 0)
                } else {
                    (VariantRef::ResultErr, 1)
                };
                let payload_ty = self.payload_type(ty, variant, index);
                let child = Self::payload_expr(value, variant, index, payload_ty);
                self.bind_pattern_value(sub, child, payload_ty, out);
            }
            ast::PatKind::Enum { args, fields, .. } => {
                let variant = self.variant_of(pat, ty);
                let payload = self.enum_pat_payload(variant, fields.as_deref(), args);
                for (index, arg) in payload.into_iter().enumerate() {
                    let payload_ty = self
                        .check
                        .tables
                        .pattern_payload_tys
                        .get(&arg.id)
                        .copied()
                        .unwrap_or_else(|| self.payload_type(ty, variant, index as u32));
                    let child =
                        Self::payload_expr(value.clone(), variant, index as u32, payload_ty);
                    self.bind_pattern_value(arg, child, payload_ty, out);
                }
            }
            ast::PatKind::Tuple(elems) => {
                for (index, elem) in elems.iter().enumerate() {
                    let elem_ty = self.tuple_element_ty(ty, index);
                    let child =
                        Self::tuple_field_expr(value.clone(), index as u32, elem_ty, elem.span);
                    self.bind_pattern_value(elem, child, elem_ty, out);
                }
            }
            // Wildcards bind nothing; a literal/struct shape has no lowering.
            _ => {}
        }
    }

    /// Lowers a `match` arm body. A statement `match` lowers it as a statement
    /// list; a value `match` (Phase 46 §2, P46.2.u7) assigns the body's trailing
    /// expression to the result temp instead.
    fn lower_arm_body(&mut self, body: &ast::Block, out: &mut Vec<Stmt>) {
        if let Some((tmp, ty)) = self.match_result {
            let stmts = self.lower_branch_value(body, tmp, ty);
            out.extend(stmts);
        } else {
            self.lower_block_stmts(body, out);
        }
    }

    /// Finishes a matched arm: runs the body, or the guard and then the body
    /// with the remaining arms as the false-guard fallback.
    fn finish_arm(&mut self, ctx: &ArmContext<'_>, out: &mut Vec<Stmt>) {
        if let Some(guard_expr) = ctx.guard {
            let guard_cond = self.lower_expr(guard_expr);
            let mut then_stmts = Vec::new();
            self.lower_arm_body(ctx.body, &mut then_stmts);
            out.push(Stmt::If {
                cond: guard_cond,
                then: then_stmts,
                els: ctx.fail.to_vec(),
            });
        } else {
            self.lower_arm_body(ctx.body, out);
        }
    }

    /// Recursive pattern decision tree (phase-46 rev 12; design §39). Each
    /// conjunct is a `(pattern, value, type)` tested in order; `fail` is the
    /// already-lowered continuation taken when a test fails (the remaining
    /// arms, or the rejection/`break` path of a conditional). A test failure
    /// clones `fail`, which duplicates the tail the way the guard lowering
    /// already does; patterns are small.
    fn lower_conjuncts(
        &mut self,
        conjuncts: &[PatternConjunct<'_>],
        ctx: &ArmContext<'_>,
        out: &mut Vec<Stmt>,
    ) {
        let Some((first, rest)) = conjuncts.split_first() else {
            self.finish_arm(ctx, out);
            return;
        };
        // A product/or conjunct reads its operand more than once (the test and
        // each child projection). Materialize the projected operand into a temp
        // first so an owned payload is read once and carries a uniform drop
        // obligation; a binding/wildcard reads it exactly once and is left
        // alone (phase-46 rev 12).
        let val = match &first.pat.kind {
            ast::PatKind::Wild | ast::PatKind::Binding { .. } => first.val.clone(),
            _ => self.materialize_projection(first.val.clone(), first.ty, first.pat.span, out),
        };
        match &first.pat.kind {
            ast::PatKind::Wild => self.lower_conjuncts(rest, ctx, out),
            ast::PatKind::Binding { .. } => {
                self.bind_pattern_value(first.pat, val, first.ty, out);
                self.lower_conjuncts(rest, ctx, out);
            }
            ast::PatKind::Or(alts) => {
                self.lower_or(alts, &val, first.ty, rest, ctx, out);
            }
            ast::PatKind::Result { is_ok, sub } => {
                let (variant, index) = if *is_ok {
                    (VariantRef::ResultOk, 0)
                } else {
                    (VariantRef::ResultErr, 1)
                };
                let cond = Expr::HasVariant {
                    value: Box::new(val.clone()),
                    variant,
                    ty: self.bool_ty(),
                };
                let payload_ty = self.payload_type(first.ty, variant, index);
                let mut nested: Vec<PatternConjunct> = Vec::with_capacity(rest.len() + 1);
                nested.push(PatternConjunct {
                    pat: sub,
                    val: Self::payload_expr(val, variant, index, payload_ty),
                    ty: payload_ty,
                });
                nested.extend_from_slice(rest);
                let mut then_stmts = Vec::new();
                self.lower_conjuncts(&nested, ctx, &mut then_stmts);
                out.push(Stmt::If {
                    cond,
                    then: then_stmts,
                    els: ctx.fail.to_vec(),
                });
            }
            ast::PatKind::Enum { args, fields, .. } => {
                let variant = self.variant_of(first.pat, first.ty);
                let cond = Expr::HasVariant {
                    value: Box::new(val.clone()),
                    variant,
                    ty: self.bool_ty(),
                };
                let payload = self.enum_pat_payload(variant, fields.as_deref(), args);
                let mut nested: Vec<PatternConjunct> =
                    Vec::with_capacity(rest.len() + payload.len());
                for (index, arg) in payload.into_iter().enumerate() {
                    let payload_ty = self
                        .check
                        .tables
                        .pattern_payload_tys
                        .get(&arg.id)
                        .copied()
                        .unwrap_or_else(|| self.payload_type(first.ty, variant, index as u32));
                    nested.push(PatternConjunct {
                        pat: arg,
                        val: Self::payload_expr(val.clone(), variant, index as u32, payload_ty),
                        ty: payload_ty,
                    });
                }
                nested.extend_from_slice(rest);
                let mut then_stmts = Vec::new();
                self.lower_conjuncts(&nested, ctx, &mut then_stmts);
                out.push(Stmt::If {
                    cond,
                    then: then_stmts,
                    els: ctx.fail.to_vec(),
                });
            }
            ast::PatKind::Tuple(elems) => {
                let mut nested: Vec<PatternConjunct> = Vec::with_capacity(rest.len() + elems.len());
                for (index, elem) in elems.iter().enumerate() {
                    let elem_ty = self.tuple_element_ty(first.ty, index);
                    nested.push(PatternConjunct {
                        pat: elem,
                        val: Self::tuple_field_expr(val.clone(), index as u32, elem_ty, elem.span),
                        ty: elem_ty,
                    });
                }
                nested.extend_from_slice(rest);
                self.lower_conjuncts(&nested, ctx, out);
            }
            ast::PatKind::None => {
                let some = Expr::HasVariant {
                    value: Box::new(val),
                    variant: VariantRef::OptionalSome,
                    ty: self.bool_ty(),
                };
                let cond = Expr::Unary {
                    op: UnOp::Not,
                    operand: Box::new(some),
                    ty: self.bool_ty(),
                };
                let mut then_stmts = Vec::new();
                self.lower_conjuncts(rest, ctx, &mut then_stmts);
                out.push(Stmt::If {
                    cond,
                    then: then_stmts,
                    els: ctx.fail.to_vec(),
                });
            }
            ast::PatKind::Literal(lit) => {
                // Phase 46 rev 15: an explicit constant-equality test. The
                // operand is materialized above (a literal is a product-ish
                // read), so it is tested once.
                let rhs = Expr::Const(self.lower_literal(lit), first.ty);
                let cond = Expr::Binary {
                    op: BinOp::Eq,
                    lhs: Box::new(val),
                    rhs: Box::new(rhs),
                    ty: self.bool_ty(),
                };
                let mut then_stmts = Vec::new();
                self.lower_conjuncts(rest, ctx, &mut then_stmts);
                out.push(Stmt::If {
                    cond,
                    then: then_stmts,
                    els: ctx.fail.to_vec(),
                });
            }
            ast::PatKind::Range { lo, hi, inclusive } => {
                let cond = self.range_test(lo, hi, *inclusive, val, first.ty);
                let mut then_stmts = Vec::new();
                self.lower_conjuncts(rest, ctx, &mut then_stmts);
                out.push(Stmt::If {
                    cond,
                    then: then_stmts,
                    els: ctx.fail.to_vec(),
                });
            }
            // A struct shape at a nested position is rejected by checking
            // (E0401) and has no lowering; keep lowering total by falling
            // through to `fail`.
            ast::PatKind::Struct { .. } => {
                out.extend(ctx.fail.iter().cloned());
            }
        }
    }

    /// Projects a value expression into a local temp unless it already is one,
    /// so downstream tests and child projections read it once (phase-46 rev 12).
    fn materialize_projection(
        &mut self,
        value: Expr,
        ty: TyId,
        span: span::Span,
        out: &mut Vec<Stmt>,
    ) -> Expr {
        if matches!(value, Expr::Local(..)) {
            return value;
        }
        let tmp = self.temp_read(span, ty);
        out.push(Stmt::Let {
            local: tmp,
            init: Some(value),
        });
        self.local_expr(tmp, ty)
    }

    /// Tries each alternative of an `Or` against the same operand, falling to
    /// the next alternative and finally to `fail`. All alternatives bind the
    /// same `DefId`s (E4611), so each shares one runtime body evaluation.
    fn lower_or(
        &mut self,
        alts: &[ast::Pat],
        operand: &Expr,
        ty: TyId,
        rest: &[PatternConjunct<'_>],
        ctx: &ArmContext<'_>,
        out: &mut Vec<Stmt>,
    ) {
        let Some((alt, tail)) = alts.split_first() else {
            out.extend(ctx.fail.iter().cloned());
            return;
        };
        let mut alt_fail = Vec::new();
        self.lower_or(tail, operand, ty, rest, ctx, &mut alt_fail);
        let mut nested: Vec<PatternConjunct> = Vec::with_capacity(rest.len() + 1);
        nested.push(PatternConjunct {
            pat: alt,
            val: operand.clone(),
            ty,
        });
        nested.extend_from_slice(rest);
        // The alternative's own sub-test failure tries the following
        // alternatives before exhausting to the arm's fallback.
        let alt_ctx = ArmContext {
            guard: ctx.guard,
            body: ctx.body,
            fail: &alt_fail,
        };
        self.lower_conjuncts(&nested, &alt_ctx, out);
    }

    #[allow(clippy::too_many_arguments)]
    fn lower_for(
        &mut self,
        access: Option<Access>,
        binding: &Symbol,
        binding_span: span::Span,
        binding_def: Option<DefId>,
        kind: ast::ForKind,
        iter: &ast::Expr,
        body: &ast::Block,
        pat: Option<&ast::Pat>,
        node: NodeId,
        out: &mut Vec<Stmt>,
    ) {
        // Phase 24 rev 27 (BLK-3 slice 2): `for write x of it` over the mutable
        // iteration protocol (`has_next` + a place-returning `next`).
        if kind == ast::ForKind::Of {
            if let Some(proto) = self.check.for_mut_protocols.get(&node).cloned() {
                self.lower_for_mut_protocol(
                    binding,
                    binding_span,
                    binding_def,
                    iter,
                    body,
                    proto,
                    out,
                );
                return;
            }
        }
        // Custom iterator protocol: `for x of coll` where `coll` has a
        // `next(...) -> Optional<E>` method.
        if kind == ast::ForKind::Of {
            if let Some(proto) = self.check.for_protocols.get(&node).cloned() {
                self.lower_for_protocol(
                    access,
                    binding,
                    binding_span,
                    binding_def,
                    iter,
                    body,
                    proto,
                    pat,
                    out,
                );
                return;
            }
        }
        // Custom index protocol: `for i in coll` where `coll` has `len(...)`.
        if kind == ast::ForKind::In {
            if let Some((len_def, substs)) = self.check.for_index_protocols.get(&node).cloned() {
                self.lower_for_index_protocol(
                    access,
                    binding,
                    binding_span,
                    binding_def,
                    iter,
                    body,
                    len_def,
                    substs,
                    pat,
                    out,
                );
                return;
            }
        }
        let step_loop = std::mem::take(&mut self.serial_step_loop);
        let iter_ty = self.ty_of(iter.id);
        let elem_ty = self.element_type(iter_ty);
        let i32_ty = self.i32_ty();

        let access = match access {
            None => HirAccess::Read,
            Some(a) => hir_access(Some(a)),
        };

        // `for write` takes a mutable access on the collection; other forms
        // borrow it for reading. This is what makes the collection access
        // region span the loop.
        let iter_local = if access == HirAccess::Write {
            self.temp_with(iter.span, iter_ty, HirAccess::Write)
        } else {
            self.temp_read(iter.span, iter_ty)
        };
        out.push(Stmt::Let {
            local: iter_local,
            init: Some(self.lower_expr(iter)),
        });
        let index_local = self.temp(binding_span, i32_ty);
        out.push(Stmt::Let {
            local: index_local,
            init: Some(Expr::Const(Const::Int(0), i32_ty)),
        });

        let binding_ty = match kind {
            ast::ForKind::Of => elem_ty,
            ast::ForKind::In => i32_ty,
        };
        let bind_local = self.alloc_local(
            binding_def,
            binding.clone(),
            binding_ty,
            access,
            None,
            binding_span,
        );

        let len = Expr::Len {
            value: Box::new(self.local_expr(iter_local, iter_ty)),
            ty: i32_ty,
        };
        let cond = Expr::Binary {
            op: BinOp::Lt,
            lhs: Box::new(self.local_expr(index_local, i32_ty)),
            rhs: Box::new(len),
            ty: self.bool_ty(),
        };

        let mut loop_body: Vec<Stmt> = Vec::new();
        let init_value = match kind {
            ast::ForKind::Of => Expr::ReadElement {
                value: Box::new(self.local_expr(iter_local, iter_ty)),
                index: Box::new(self.local_expr(index_local, i32_ty)),
                ty: binding_ty,
            },
            ast::ForKind::In => self.local_expr(index_local, i32_ty),
        };
        loop_body.push(Stmt::Let {
            local: bind_local,
            init: Some(init_value),
        });
        // Advance the index immediately after the element is read, not at the
        // end of the body: a user `continue` jumps to the loop header, so an
        // end-of-body increment would be skipped and the loop would never end.
        // The element store-back below addresses the slot as `index - 1`.
        loop_body.push(Stmt::Assign {
            target: self.local_expr(index_local, i32_ty),
            value: Expr::Binary {
                op: BinOp::Add,
                lhs: Box::new(self.local_expr(index_local, i32_ty)),
                rhs: Box::new(Expr::Const(Const::Int(1), i32_ty)),
                ty: i32_ty,
            },
        });
        // Phase 47 rev 69: the serial schedule of a failing `parallel for` publishes the iteration
        // index and stops once a lower iteration failed (the prefix rule the pool applies).
        if step_loop {
            if let Some(step) = self.res.parallel_step {
                let index_ty = Some(self.check.cx.i64_id());
                let bool_ty = self.bool_ty();
                if let Some(index_ty) = index_ty {
                    let current = Expr::Binary {
                        op: BinOp::Sub,
                        lhs: Box::new(self.local_expr(index_local, i32_ty)),
                        rhs: Box::new(Expr::Const(Const::Int(1), i32_ty)),
                        ty: i32_ty,
                    };
                    loop_body.push(Stmt::If {
                        cond: Expr::Call {
                            callee: Callee::Direct {
                                def: step,
                                substs: GenericArgs::default(),
                            },
                            args: vec![Expr::Convert {
                                value: Box::new(current),
                                ty: index_ty,
                            }],
                            ty: bool_ty,
                            span: binding_span,
                        },
                        then: vec![Stmt::Break],
                        els: Vec::new(),
                    });
                }
            }
        }
        if let Some(pat) = pat {
            self.destructure(pat, bind_local, binding_ty, &mut loop_body);
        }
        // `for write ... of` element store-back (G22, design §53 / Phase 13
        // §5.4b): the binding is a by-value `ReadElement` copy, so leaving the
        // body writes the (possibly mutated) element back into the collection
        // slot. Only `Slice`/`OwnedSlice` collections expose a mutable element
        // place; `for write` over a `Range` has no place to store into and stays
        // a copy (the separate open gap A13-01). A `for write` destructuring
        // pattern binds `read` leaves and never mutates the element, so it needs
        // no store-back.
        //
        // rev 4 (A13-02): the store-back runs on **every** exit of the body, not
        // only the normal end. It is appended below for the normal end and
        // pushed onto `loop_stack` so `break`/`continue`/`return` emit it on
        // their own paths. The index is advanced before the body, so it
        // addresses the current element as `index - 1`.
        // A fixed array is copied into `iter_local`, so its elements are stored back into
        // the **original place** (a local, a field or an element), not into the copy
        // (defect D4: a `for write` over `[T; N]` silently changed nothing).
        let array_place = matches!(
            self.check.cx.kind(self.check.cx.resolve(iter_ty)),
            TyKind::Array(..)
        ) && matches!(
            iter.kind,
            ast::ExprKind::Path(_) | ast::ExprKind::Field { .. } | ast::ExprKind::Index { .. }
        );
        let store_back_stmt = (access == HirAccess::Write
            && kind == ast::ForKind::Of
            && pat.is_none()
            && (matches!(
                self.check.cx.kind(self.check.cx.resolve(iter_ty)),
                TyKind::Slice(_) | TyKind::OwnedSlice(_)
            ) || array_place))
            .then(|| {
                // Reuse the canonical bounds-checked index store (`IndexSet`), the
                // write counterpart of `ReadElement`, so both backends share one
                // element-store lowering (Phase 6; codegen `index_slice`).
                let store_base = if array_place {
                    self.lower_expr(iter)
                } else {
                    self.local_expr(iter_local, iter_ty)
                };
                Stmt::Expr(Expr::IndexSet {
                    base: Box::new(store_base),
                    index: Box::new(Expr::Binary {
                        op: BinOp::Sub,
                        lhs: Box::new(self.local_expr(index_local, i32_ty)),
                        rhs: Box::new(Expr::Const(Const::Int(1), i32_ty)),
                        ty: i32_ty,
                    }),
                    value: Box::new(self.local_expr(bind_local, binding_ty)),
                    unchecked: false,
                    replaces: None,
                    store_back: true,
                    ty: self.check.cx.unit_id(),
                })
            });
        self.loop_stack.push(store_back_stmt.clone());
        self.lower_block_stmts(body, &mut loop_body);
        self.loop_stack.pop();
        if let Some(store_back) = store_back_stmt {
            loop_body.push(store_back);
        }

        out.push(Stmt::Loop {
            body: vec![Stmt::If {
                cond,
                then: loop_body,
                els: vec![Stmt::Break],
            }],
            kind: LoopKind::While,
        });
    }

    /// Lowers `for x of coll` using the custom `next()` protocol: repeatedly
    /// call `next` and bind the payload until it yields `none`.
    /// `for write x of operand` over the **mutable iteration protocol** (Phase 24 rev 27):
    ///
    /// ```text
    /// let it = <operand>            // or `operand.iter_mut()`, which holds a write loan on it
    /// while (true) {
    ///     if (!it.has_next()) { break; }
    ///     let write x = it.next();  // the slice-1 place binding, loan on `it`
    ///     <body>
    /// }
    /// ```
    ///
    /// The element is a place, so nothing is written back: `break`, `continue`, `return` and
    /// `try ... else` need no special path.
    #[allow(clippy::too_many_arguments)]
    fn lower_for_mut_protocol(
        &mut self,
        binding: &Symbol,
        binding_span: span::Span,
        binding_def: Option<DefId>,
        iter: &ast::Expr,
        body: &ast::Block,
        proto: ty::MutProtocol,
        out: &mut Vec<Stmt>,
    ) {
        let iterator_ty = proto.iterator;
        let elem_ty = proto.elem;
        let bool_ty = self.bool_ty();
        let it_local = match proto.iter {
            // The collection form: `iter_mut(write self)` yields the iterator, which holds a
            // write loan on the collection for the whole loop.
            Some(iter_def) => {
                let local = self.temp(iter.span, iterator_ty);
                out.push(Stmt::Let {
                    local,
                    init: Some(Expr::Loaned {
                        value: Box::new(Expr::Call {
                            callee: Callee::Direct {
                                def: iter_def,
                                substs: GenericArgs::types_only(proto.iter_substs.clone()),
                            },
                            args: vec![self.lower_expr(iter)],
                            ty: iterator_ty,
                            span: iter.span,
                        }),
                        ty: iterator_ty,
                    }),
                });
                local
            }
            // The operand is the iterator: an existing variable is advanced in place, any
            // other expression is bound to a temporary.
            None => match self.lower_expr(iter) {
                Expr::Local(local, _, _) => local,
                other => {
                    let local = self.temp(iter.span, iterator_ty);
                    out.push(Stmt::Let {
                        local,
                        init: Some(other),
                    });
                    local
                }
            },
        };
        let bind_local = self.alloc_local(
            binding_def,
            binding.clone(),
            elem_ty,
            HirAccess::Write,
            None,
            binding_span,
        );
        let has_next = Expr::Call {
            callee: Callee::Direct {
                def: proto.has_next,
                substs: GenericArgs::types_only(proto.substs.clone()),
            },
            args: vec![self.local_expr(it_local, iterator_ty)],
            ty: bool_ty,
            span: binding_span,
        };
        let mut then_stmts: Vec<Stmt> = vec![Stmt::Let {
            local: bind_local,
            init: Some(Expr::Place {
                value: Box::new(Expr::Call {
                    callee: Callee::Direct {
                        def: proto.next,
                        substs: GenericArgs::types_only(proto.substs.clone()),
                    },
                    args: vec![self.local_expr(it_local, iterator_ty)],
                    ty: elem_ty,
                    span: binding_span,
                }),
                ty: elem_ty,
            }),
        }];
        // A `break`/`continue` in the body exits *this* loop, not an enclosing `for write`.
        self.loop_stack.push(None);
        self.lower_block_stmts(body, &mut then_stmts);
        self.loop_stack.pop();
        out.push(Stmt::Loop {
            body: vec![Stmt::If {
                cond: has_next,
                then: then_stmts,
                els: vec![Stmt::Break],
            }],
            kind: LoopKind::While,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn lower_for_protocol(
        &mut self,
        access: Option<Access>,
        binding: &Symbol,
        binding_span: span::Span,
        binding_def: Option<DefId>,
        iter: &ast::Expr,
        body: &ast::Block,
        proto: ty::ForProtocol,
        pat: Option<&ast::Pat>,
        out: &mut Vec<Stmt>,
    ) {
        let iter_ty = self.ty_of(iter.id);
        // The checker resolved this synthesized `next` call for the receiver's
        // instantiation (Phase 50 §5.5): the element and optional types and the
        // method-instance arguments come from there, not from the declaration
        // signature — a generic iterator (`ArrayIter<T>`) would otherwise lower
        // a declaration-name call with an unsubstituted `T`.
        let elem_ty = proto.elem;
        let opt_ty = proto.opt;
        let bool_ty = self.bool_ty();
        let access = match access {
            None => HirAccess::Read,
            Some(a) => hir_access(Some(a)),
        };

        // S19 (phase 24 §5.6): when the operand is a **collection**, its `iter()`
        // yields the iterator the loop advances. The checker resolved the pair
        // (the `iter` method and the iterator type), so the synthesized call is
        // lowered exactly as `for v of coll.iter()` would be. The collection is
        // **borrowed**, not consumed: `iter` is `read self` and the operand is
        // the call's argument, so `for x of coll` leaves `coll` usable (the
        // consuming form is `for move`, Phase 28).
        let iterator_ty = proto.iterator;
        let iter_local = match proto.iter {
            Some(iter_def) => {
                let local = self.temp(iter.span, iterator_ty);
                out.push(Stmt::Let {
                    local,
                    init: Some(Expr::Call {
                        callee: Callee::Direct {
                            def: iter_def,
                            substs: GenericArgs::types_only(proto.iter_substs.clone()),
                        },
                        args: vec![self.lower_expr(iter)],
                        ty: iterator_ty,
                        span: iter.span,
                    }),
                });
                local
            }
            // The operand is the iterator itself: bind it to an owned temporary
            // so `next` can advance its state.
            None => {
                let local = self.temp(iter.span, iter_ty);
                out.push(Stmt::Let {
                    local,
                    init: Some(self.lower_expr(iter)),
                });
                local
            }
        };

        let opt_local = self.temp(binding_span, opt_ty);
        let bind_local = self.alloc_local(
            binding_def,
            binding.clone(),
            elem_ty,
            access,
            None,
            binding_span,
        );

        let mut loop_body: Vec<Stmt> = Vec::new();
        loop_body.push(Stmt::Let {
            local: opt_local,
            init: Some(Expr::Call {
                callee: Callee::Direct {
                    def: proto.next,
                    substs: GenericArgs::types_only(proto.substs.clone()),
                },
                args: vec![self.local_expr(iter_local, iterator_ty)],
                ty: opt_ty,
                span: binding_span,
            }),
        });
        let cond = Expr::HasVariant {
            value: Box::new(self.local_expr(opt_local, opt_ty)),
            variant: VariantRef::OptionalSome,
            ty: bool_ty,
        };
        let mut then_stmts: Vec<Stmt> = Vec::new();
        then_stmts.push(Stmt::Let {
            local: bind_local,
            init: Some(Expr::Payload {
                value: Box::new(self.local_expr(opt_local, opt_ty)),
                variant: VariantRef::OptionalSome,
                index: 0,
                ty: elem_ty,
                by_move: false,
            }),
        });
        if let Some(pat) = pat {
            self.destructure(pat, bind_local, elem_ty, &mut then_stmts);
        }
        // A `break`/`continue` in the body exits *this* protocol loop, not an
        // enclosing `for write … of`, so its context is `None` (A13-02).
        self.loop_stack.push(None);
        self.lower_block_stmts(body, &mut then_stmts);
        self.loop_stack.pop();
        loop_body.push(Stmt::If {
            cond,
            then: then_stmts,
            els: vec![Stmt::Break],
        });
        out.push(Stmt::Loop {
            body: loop_body,
            kind: LoopKind::While,
        });
    }

    /// Lowers `for i in coll` using the custom `len()` protocol: iterate
    /// `0..len(coll)`.
    #[allow(clippy::too_many_arguments)]
    fn lower_for_index_protocol(
        &mut self,
        access: Option<Access>,
        binding: &Symbol,
        binding_span: span::Span,
        binding_def: Option<DefId>,
        iter: &ast::Expr,
        body: &ast::Block,
        len_def: DefId,
        substs: Vec<TyId>,
        pat: Option<&ast::Pat>,
        out: &mut Vec<Stmt>,
    ) {
        let iter_ty = self.ty_of(iter.id);
        let i32_ty = self.i32_ty();
        let access = match access {
            None => HirAccess::Read,
            Some(a) => hir_access(Some(a)),
        };
        let iter_local = if access == HirAccess::Write {
            self.temp_with(iter.span, iter_ty, HirAccess::Write)
        } else {
            self.temp_read(iter.span, iter_ty)
        };
        out.push(Stmt::Let {
            local: iter_local,
            init: Some(self.lower_expr(iter)),
        });
        let index_local = self.temp(binding_span, i32_ty);
        out.push(Stmt::Let {
            local: index_local,
            init: Some(Expr::Const(Const::Int(0), i32_ty)),
        });
        let bind_local = self.alloc_local(
            binding_def,
            binding.clone(),
            i32_ty,
            HirAccess::Read,
            None,
            binding_span,
        );

        let len = Expr::Call {
            callee: Callee::Direct {
                def: len_def,
                substs: GenericArgs::types_only(substs),
            },
            args: vec![self.local_expr(iter_local, iter_ty)],
            ty: i32_ty,
            span: binding_span,
        };
        let cond = Expr::Binary {
            op: BinOp::Lt,
            lhs: Box::new(self.local_expr(index_local, i32_ty)),
            rhs: Box::new(len),
            ty: self.bool_ty(),
        };
        let mut loop_body: Vec<Stmt> = Vec::new();
        loop_body.push(Stmt::Let {
            local: bind_local,
            init: Some(self.local_expr(index_local, i32_ty)),
        });
        // Advance before the body so a user `continue` cannot skip the latch.
        loop_body.push(Stmt::Assign {
            target: self.local_expr(index_local, i32_ty),
            value: Expr::Binary {
                op: BinOp::Add,
                lhs: Box::new(self.local_expr(index_local, i32_ty)),
                rhs: Box::new(Expr::Const(Const::Int(1), i32_ty)),
                ty: i32_ty,
            },
        });
        if let Some(pat) = pat {
            self.destructure(pat, bind_local, i32_ty, &mut loop_body);
        }
        // A `break`/`continue` in the body exits *this* protocol loop, not an
        // enclosing `for write … of`, so its context is `None` (A13-02).
        self.loop_stack.push(None);
        self.lower_block_stmts(body, &mut loop_body);
        self.loop_stack.pop();
        out.push(Stmt::Loop {
            body: vec![Stmt::If {
                cond,
                then: loop_body,
                els: vec![Stmt::Break],
            }],
            kind: LoopKind::While,
        });
    }

    fn bind_pattern(
        &mut self,
        pat: &ast::Pat,
        scrut: HirLocalId,
        scrut_ty: TyId,
        out: &mut Vec<Stmt>,
    ) {
        match &pat.kind {
            ast::PatKind::Binding { name, access, .. } => {
                // Phase 46 rev 13: a conditional binding recorded as a
                // canonical extraction binds the target variant's single
                // payload (index 0) rather than the whole value.
                if let Some(variant) = self.check.tables.pattern_extraction.get(&pat.id).copied() {
                    self.bind_payload(pat, scrut, scrut_ty, VariantRef::User(variant), 0, out);
                    return;
                }
                let variant = self.variant_of(pat, scrut_ty);
                // A bare binding on a user enum binds the whole value (there is
                // no canonical payload until Phase 46 extraction lands), and so
                // does any scrutinee with no payload to extract — a scalar, a
                // struct, … Only `Optional`/`Result` extract a payload. This
                // matches `ty::check_pattern`. (Previously a non-enum,
                // non-optional scrutinee fell through to a `Payload` extraction,
                // producing invalid IR.)
                if !matches!(
                    self.check.cx.kind(self.check.cx.resolve(scrut_ty)).clone(),
                    TyKind::Optional(..) | TyKind::Result(..)
                ) {
                    let access = match *access {
                        None => HirAccess::Read,
                        Some(a) => hir_access(Some(a)),
                    };
                    let local = self.alloc_local(
                        self.res.def_of(pat.id),
                        name.clone(),
                        scrut_ty,
                        access,
                        None,
                        pat.span,
                    );
                    if self.pending_view {
                        self.view_locals.insert(local);
                    }
                    out.push(Stmt::Let {
                        local,
                        init: Some(self.local_expr(scrut, scrut_ty)),
                    });
                    return;
                }
                let payload_ty = self.payload_type(scrut_ty, variant, 0);
                let access = match *access {
                    None => HirAccess::Read,
                    Some(a) => hir_access(Some(a)),
                };
                let local = self.alloc_local(
                    self.res.def_of(pat.id),
                    name.clone(),
                    payload_ty,
                    access,
                    None,
                    pat.span,
                );
                if self.pending_view {
                    self.view_locals.insert(local);
                }
                let init = Expr::Payload {
                    value: Box::new(self.local_expr(scrut, scrut_ty)),
                    variant,
                    index: 0,
                    ty: payload_ty,
                    by_move: false,
                };
                out.push(Stmt::Let {
                    local,
                    init: Some(init),
                });
            }
            ast::PatKind::Result { is_ok, sub } => {
                let variant = if *is_ok {
                    VariantRef::ResultOk
                } else {
                    VariantRef::ResultErr
                };
                self.bind_payload(
                    sub,
                    scrut,
                    scrut_ty,
                    variant,
                    if *is_ok { 0 } else { 1 },
                    out,
                );
            }
            // User-defined enum pattern `Variant(sub…)` (G07 core): bind
            // each binding sub-pattern to its positional payload extract;
            // tuple sub-patterns destructure through the existing helper.
            // Anything else was rejected during checking.
            ast::PatKind::Enum { args, fields, .. } => {
                let variant = self.variant_of(pat, scrut_ty);
                let payload = self.enum_pat_payload(variant, fields.as_deref(), args);
                for (index, sub) in payload.into_iter().enumerate() {
                    if matches!(sub.kind, ast::PatKind::Tuple(_)) {
                        let sub_ty = self
                            .check
                            .tables
                            .pattern_payload_tys
                            .get(&sub.id)
                            .copied()
                            .unwrap_or_else(|| self.payload_type(scrut_ty, variant, index as u32));
                        let tmp = self.temp_read(sub.span, sub_ty);
                        out.push(Stmt::Let {
                            local: tmp,
                            init: Some(Expr::Payload {
                                value: Box::new(self.local_expr(scrut, scrut_ty)),
                                variant,
                                index: index as u32,
                                ty: sub_ty,
                                by_move: false,
                            }),
                        });
                        self.destructure(sub, tmp, sub_ty, out);
                        continue;
                    }
                    self.bind_payload(sub, scrut, scrut_ty, variant, index as u32, out);
                }
            }
            _ => {}
        }
    }

    fn bind_payload(
        &mut self,
        pat: &ast::Pat,
        scrut: HirLocalId,
        scrut_ty: TyId,
        variant: VariantRef,
        index: u32,
        out: &mut Vec<Stmt>,
    ) {
        if let ast::PatKind::Binding { name, access, .. } = &pat.kind {
            // Checking records substituted enum payload types per
            // sub-pattern (G07 core); other shapes use the legacy path.
            let payload_ty = self
                .check
                .tables
                .pattern_payload_tys
                .get(&pat.id)
                .copied()
                .unwrap_or_else(|| self.payload_type(scrut_ty, variant, index));
            let access = match *access {
                None => HirAccess::Read,
                Some(a) => hir_access(Some(a)),
            };
            let local = self.alloc_local(
                self.res.def_of(pat.id),
                name.clone(),
                payload_ty,
                access,
                None,
                pat.span,
            );
            // A52-10 (phase-52 §48): the canonical extraction (`some(x)` and friends) is
            // the shape a downcast takes, so it is the binding that must inherit the
            // view of the place it reads.
            if self.pending_view {
                self.view_locals.insert(local);
            }
            let init = Expr::Payload {
                value: Box::new(self.local_expr(scrut, scrut_ty)),
                variant,
                index,
                ty: payload_ty,
                by_move: false,
            };
            out.push(Stmt::Let {
                local,
                init: Some(init),
            });
        }
    }

    /// The sub-patterns of an enum pattern in payload order. A structured pattern's
    /// fields are reordered to the variant's declaration order (phase-46 P46.2.u14),
    /// so the payload index of each sub-pattern is the one the layout uses.
    fn enum_pat_payload<'p>(
        &self,
        variant: VariantRef,
        fields: Option<&[Symbol]>,
        args: &'p [ast::Pat],
    ) -> Vec<&'p ast::Pat> {
        match variant {
            VariantRef::User(def) => {
                ty::payload_in_decl_order(&self.check.tables, def, fields, args)
            }
            _ => args.iter().collect(),
        }
    }

    fn variant_of(&self, pat: &ast::Pat, scrut_ty: TyId) -> VariantRef {
        match &pat.kind {
            ast::PatKind::Result { is_ok, .. } => {
                if *is_ok {
                    VariantRef::ResultOk
                } else {
                    VariantRef::ResultErr
                }
            }
            // Phase 46 rev 13: a conditional bare binding over an enum with an
            // `@extraction_target` tests membership of the target variant
            // (recorded during checking).
            ast::PatKind::Binding { .. } => {
                match self.check.tables.pattern_extraction.get(&pat.id).copied() {
                    Some(variant) => VariantRef::User(variant),
                    None => VariantRef::OptionalSome,
                }
            }
            // User-defined enum pattern `Variant(…)`: the variant of the
            // scrutinee enum with this name (G07 core). Anything
            // unresolvable keeps the historical fallback (checking already
            // rejected unknown variants against a known enum).
            ast::PatKind::Enum { path, .. } => {
                match self.check.cx.kind(self.check.cx.resolve(scrut_ty)).clone() {
                    TyKind::Enum(def, _) => {
                        ty::find_enum_variant(self.defs, &self.check.tables, def, path)
                            .map(VariantRef::User)
                            .unwrap_or(VariantRef::OptionalSome)
                    }
                    _ => VariantRef::OptionalSome,
                }
            }
            _ => VariantRef::OptionalSome,
        }
    }

    /// The refutable test for a flat (one-level) pattern that is neither a bare
    /// binding nor a wildcard: `none` (Optional absence), a literal constant
    /// comparison, or a variant/`Result` tag test. The tested value is read from
    /// the scrutinee local `value` (phase-46 rev 15).
    /// `lo <= value && value < hi` (or `<= hi` for `..=`) for a range pattern
    /// (phase-46 rev 19). `value` is a materialized local or projection read, so
    /// repeating it in both comparisons has no side effect.
    fn range_test(
        &mut self,
        lo: &ast::PatBound,
        hi: &ast::PatBound,
        inclusive: bool,
        value: Expr,
        ty: TyId,
    ) -> Expr {
        let bool_ty = self.bool_ty();
        let lower = Expr::Binary {
            op: BinOp::Le,
            lhs: Box::new(Expr::Const(range_bound_const(lo), ty)),
            rhs: Box::new(value.clone()),
            ty: bool_ty,
        };
        let upper = Expr::Binary {
            op: if inclusive { BinOp::Le } else { BinOp::Lt },
            lhs: Box::new(value),
            rhs: Box::new(Expr::Const(range_bound_const(hi), ty)),
            ty: bool_ty,
        };
        Expr::Binary {
            op: BinOp::And,
            lhs: Box::new(lower),
            rhs: Box::new(upper),
            ty: bool_ty,
        }
    }

    fn flat_pattern_test(&mut self, pat: &ast::Pat, value: HirLocalId, scrut_ty: TyId) -> Expr {
        let bool_ty = self.bool_ty();
        match &pat.kind {
            ast::PatKind::None => {
                let has = Expr::HasVariant {
                    value: Box::new(self.local_expr(value, scrut_ty)),
                    variant: VariantRef::OptionalSome,
                    ty: bool_ty,
                };
                Expr::Unary {
                    op: UnOp::Not,
                    operand: Box::new(has),
                    ty: bool_ty,
                }
            }
            ast::PatKind::Literal(lit) => {
                let rhs = Expr::Const(self.lower_literal(lit), scrut_ty);
                Expr::Binary {
                    op: BinOp::Eq,
                    lhs: Box::new(self.local_expr(value, scrut_ty)),
                    rhs: Box::new(rhs),
                    ty: bool_ty,
                }
            }
            ast::PatKind::Range { lo, hi, inclusive } => {
                let operand = self.local_expr(value, scrut_ty);
                self.range_test(lo, hi, *inclusive, operand, scrut_ty)
            }
            _ => Expr::HasVariant {
                value: Box::new(self.local_expr(value, scrut_ty)),
                variant: self.variant_of(pat, scrut_ty),
                ty: bool_ty,
            },
        }
    }

    fn payload_type(&self, scrut_ty: TyId, variant: VariantRef, index: u32) -> TyId {
        let resolved = self.check.cx.resolve(scrut_ty);
        match (self.check.cx.kind(resolved), variant) {
            (TyKind::Optional(inner), VariantRef::OptionalSome) => *inner,
            (TyKind::Result(ok, _err), VariantRef::ResultOk) => *ok,
            (TyKind::Result(_ok, err), VariantRef::ResultErr) => *err,
            (TyKind::Result(ok, err), _) => {
                if index == 0 {
                    *ok
                } else {
                    *err
                }
            }
            // User-defined enum payload (G07 core): the declared payload
            // type at this index. Generic substitution happens later in MIR
            // lowering (`subst_ty`), as for every other HIR type.
            (TyKind::Enum(_, _), VariantRef::User(variant)) => self
                .check
                .tables
                .variant_tys
                .get(&variant)
                .and_then(|tys| tys.get(index as usize).copied())
                .unwrap_or_else(|| self.check.cx.error_id()),
            _ => self.check.cx.error_id(),
        }
    }

    fn element_type(&self, iter_ty: TyId) -> TyId {
        let resolved = self.check.cx.resolve(iter_ty);
        match self.check.cx.kind(resolved) {
            TyKind::Array(inner, _)
            | TyKind::Slice(inner)
            | TyKind::OwnedSlice(inner)
            | TyKind::Range(inner, _)
            | TyKind::RangeTo(inner, _)
            | TyKind::RangeFrom(inner) => *inner,
            _ => self.check.cx.error_id(),
        }
    }

    fn local_expr(&self, local: HirLocalId, ty: TyId) -> Expr {
        // Desugared reads of synthetic temporaries: no source read site, so
        // they carry the zero-width sentinel span (Phase 45).
        Expr::Local(
            local,
            ty,
            span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0)),
        )
    }

    /// Whether `local` is a read-only place: a `read` parameter, or a pattern binding
    /// that extracted from one (A52-10).
    fn is_view_source(&self, local: HirLocalId) -> bool {
        self.params_read.contains(&local) || self.view_locals.contains(&local)
    }

    /// The root local of a place expression (`a.b[i]` -> `a`).
    fn place_root_local(expr: &Expr) -> Option<HirLocalId> {
        match expr {
            Expr::Local(local, _, _) => Some(*local),
            Expr::Field { base, .. }
            | Expr::Index { base, .. }
            | Expr::IndexUnchecked { base, .. }
            | Expr::VecSwizzle { value: base, .. }
            | Expr::Payload { value: base, .. } => Self::place_root_local(base),
            _ => None,
        }
    }

    /// Whether an expression reads a read-only place, through the shapes that keep a
    /// place (`p`, `p.f`, `xs[i]`) and the checked downcast (`try_cast<T>(p)`), whose
    /// result Â§48 keeps at the operand's access mode.
    fn expr_is_read_view(&self, expr: &ast::Expr) -> bool {
        match &expr.kind {
            ast::ExprKind::Path(_) => self
                .res
                .def_of(expr.id)
                .and_then(|def| self.local_map.get(&def).copied())
                .is_some_and(|local| self.is_view_source(local)),
            ast::ExprKind::Field { base, .. } => self.expr_is_read_view(base),
            ast::ExprKind::Index { base, .. } => self.expr_is_read_view(base),
            // Phase 55 §2.1 item 6: the projection inherits the base's access.
            ast::ExprKind::Projection { base, .. } => self.expr_is_read_view(base),
            ast::ExprKind::Call { callee, args } => {
                // `try_cast<T>(v)` parses the callee as a **type receiver**
                // (`ExprKind::TypeRef`) because the type argument is part of the
                // spelling, so the callee is named by its last segment.
                let named_try_cast = match &callee.kind {
                    ast::ExprKind::TypeRef(ty) => match &ty.kind {
                        ast::TypeRefKind::Path { segments } => segments
                            .last()
                            .is_some_and(|segment| segment.name.as_ref() == "try_cast"),
                        _ => false,
                    },
                    ast::ExprKind::Path(name) => name.as_ref() == "try_cast",
                    _ => self
                        .res
                        .def_of(callee.id)
                        .is_some_and(|def| self.defs.get(def).name.as_ref() == "try_cast"),
                };
                named_try_cast && args.len() == 1 && self.expr_is_read_view(&args[0])
            }
            _ => false,
        }
    }

    /// The declared type of a lowered local, for synthesized receiver
    /// expressions whose node has no checker type (Phase 50 P50-I3-R1).
    fn local_decl_ty(&self, local: HirLocalId) -> TyId {
        self.locals
            .iter()
            .rev()
            .find(|decl| decl.id == local)
            .map(|decl| decl.ty)
            .unwrap_or(TyId(0))
    }

    fn bool_ty(&self) -> TyId {
        self.check.cx.bool_id()
    }

    fn i32_ty(&self) -> TyId {
        self.check.cx.i32_id()
    }

    // -- expressions -------------------------------------------------------

    /// Records that an expression could not be lowered after a successful check
    /// and returns the error expression. `lower` turns the count into E9000
    /// (A04-06); no caller can observe the placeholder without that error.
    fn error_expr(&mut self, ty: TyId) -> Expr {
        self.unlowered += 1;
        Expr::Error(ty)
    }

    fn lower_expr(&mut self, expr: &ast::Expr) -> Expr {
        diag::cancel::checkpoint();
        // A04-05 (phase-04 §9): the structural validator runs on every node as it is
        // built — no surface `Expr::Error`, no surviving inference variable, and a
        // local read names a declared local. A violation is the two layers
        // disagreeing, so it is E9000 through `Lowered::errors`.
        let lowered = self.lower_expr_unchecked(expr);
        let diagnostics = crate::surface::check_expr(&lowered, &self.check.cx, &self.locals);
        self.errors.extend(diagnostics);
        // Surface review A1: a fixed array argument for a `read` slice parameter.
        if let Some(slice_ty) = self.check.array_to_slice.get(&expr.id).copied() {
            return Expr::SliceRange {
                base: Box::new(lowered),
                start: None,
                end: None,
                ty: slice_ty,
            };
        }
        // Phase 03 section 5.11 item 6: the annotated `string -> String` conversion is a call of
        // the library function the checker recorded.
        if let Some(&(def, ty)) = self.check.string_conversions.get(&expr.id) {
            return Expr::Call {
                callee: Callee::Direct {
                    def,
                    substs: Default::default(),
                },
                args: vec![lowered],
                ty,
                span: expr.span,
            };
        }
        // Phase 52 (`unknown`): a `T -> unknown` conversion recorded by the checker.
        if self.check.unknown_boxes.contains_key(&expr.id) {
            return Expr::UnknownBox {
                value: Box::new(lowered),
                ty: self.check.cx.unknown_id(),
                span: expr.span,
            };
        }
        // Phase 52 rev 3 (P52-02): an exact implicit numeric conversion recorded by the checker.
        match self.check.numeric_coercions.get(&expr.id).copied() {
            Some(ty) => Expr::Convert {
                value: Box::new(lowered),
                ty,
            },
            None => lowered,
        }
    }

    fn lower_expr_unchecked(&mut self, expr: &ast::Expr) -> Expr {
        // Phase 24 rev 23 (A24-04): a UFCS tier-3 call lowers as the free-function call the resolver
        // kept aside (`x.f(args)` -> `f(x, args)`).
        if self.ufcs_lowering == Some(expr.id) {
            self.ufcs_lowering = None;
        } else if self.check.ufcs_calls.contains(&expr.id) {
            if let Some(rewrite) = self.res.ufcs_rewrites.get(&expr.id) {
                // The rewrite carries the call's own id; the marker lets its root skip this branch.
                self.ufcs_lowering = Some(expr.id);
                return self.lower_expr_unchecked(rewrite);
            }
        }
        let ty = self.ty_of(expr.id);
        match &expr.kind {
            // Phase 55 §2.1 items 5-6: the projection *is* the named access, so
            // every rule of the named access applies without a second implementation.
            ast::ExprKind::Projection { base, handle } => match self.field_of_handle(handle) {
                Some((_, field)) => Expr::Field {
                    base: Box::new(self.lower_expr(base)),
                    field: field.def,
                    ty,
                    span: expr.span,
                },
                None => self.error_expr(ty),
            },
            ast::ExprKind::Literal(lit) => Expr::Const(self.lower_literal(lit), ty),
            // S16: the call-site mark is a spelling; the value is what lowers.
            // `lower_expr` (not `unchecked`) applies the value's own recorded
            // coercions, which the checker keys on the value node.
            ast::ExprKind::Arg { value, .. } => self.lower_expr(value),
            ast::ExprKind::Path(_) => {
                // Phase 55 §2.3 item 5: a handle whose member is a function
                // denotes that function (a call callee or a function value).
                if let Some(context) = self.item_of_handle(expr) {
                    if context.member.kind == ty::ItemMemberKind::Function {
                        return Expr::FnRef {
                            def: context.member.def,
                            substs: GenericArgs::types_only(Vec::new()),
                            ty,
                        };
                    }
                }
                if let Some(def) = self.res.def_of(expr.id) {
                    if let Some(local) = self.local_of(def) {
                        // D2: inside `if (x is T)` the checker types `x` as `T`
                        // while the local still holds the optional `T?`; read
                        // the payload so the value has the type it is used at.
                        let declared = self.locals.iter().find(|l| l.id == local).map(|l| l.ty);
                        if let Some(declared) = declared {
                            let declared = self.check.cx.resolve(declared);
                            if let TyKind::Optional(inner) = self.check.cx.kind(declared).clone() {
                                let inner = self.check.cx.resolve(inner);
                                let used = self.check.cx.resolve(ty);
                                if used != declared
                                    && !matches!(self.check.cx.kind(used), TyKind::Optional(_))
                                    && self.check.cx.kind(used) == self.check.cx.kind(inner)
                                {
                                    return Expr::Payload {
                                        value: Box::new(Expr::Local(local, declared, expr.span)),
                                        variant: VariantRef::OptionalSome,
                                        index: 0,
                                        ty,
                                        by_move: false,
                                    };
                                }
                            }
                            // Phase 52 (`unknown`): inside `if (v is T)` the checker
                            // types `v` as `T` while the local still holds the
                            // `{ info, payload }` box; read the payload.
                            if matches!(self.check.cx.kind(declared), TyKind::Unknown) {
                                let used = self.check.cx.resolve(ty);
                                if !matches!(self.check.cx.kind(used), TyKind::Unknown) {
                                    return Expr::UnknownPayload {
                                        value: Box::new(Expr::Local(local, declared, expr.span)),
                                        ty,
                                    };
                                }
                            }
                        }
                        return Expr::Local(local, ty, expr.span);
                    }
                    // Phase 47 increment I: inside a pooled body an enclosing
                    // `local`/`reduce` binding is its own slot's cell.
                    if let Some(view) = self.pooled_views.get(&def).copied() {
                        let i64_id = self.check.cx.i64_id();
                        return self.pooled_cell_captured(&view, Expr::ParallelSlot { ty: i64_id });
                    }
                    if let Some(index) = self.capture_index.get(&def).copied() {
                        let by_ref = self
                            .capture_by_ref
                            .get(index as usize)
                            .copied()
                            .unwrap_or(false);
                        return Expr::EnvLoad { index, by_ref, ty };
                    }
                    // A `const` reference folds to its compile-time value
                    // (Phase 42, Layer B). Aggregate values never reach a
                    // `const` (E4213 at the declaration, Phase 45 increment
                    // 8), so that arm declines the fold defensively.
                    if matches!(self.defs.get(def).kind, DefKind::Const) {
                        let folded =
                            self.check.tables.const_values.get(&def).and_then(
                                |value| match value {
                                    ty::ConstVal::Int(n) => Some(Const::Int(*n)),
                                    ty::ConstVal::Float(v) => Some(Const::Float(*v)),
                                    ty::ConstVal::Bool(b) => Some(Const::Bool(*b)),
                                    ty::ConstVal::Char(c) => Some(Const::Char(*c)),
                                    ty::ConstVal::Str(s) => Some(Const::Str(s.clone())),
                                    ty::ConstVal::Undef => Some(Const::Undef),
                                    ty::ConstVal::Aggregate(_) => None,
                                },
                            );
                        if let Some(folded) = folded {
                            return Expr::Const(folded, ty);
                        }
                    }
                    // A global reference reads program storage rather than
                    // folding (Phase 45); so does an aggregate `const`, which is
                    // immutable program storage (A42-09).
                    if self.defs.get(def).kind == DefKind::Global
                        || (self.defs.get(def).kind == DefKind::Const
                            && self.check.tables.global_values.contains_key(&def))
                    {
                        return Expr::Global(def, ty, expr.span);
                    }
                    // A local static reference reads its persistent program
                    // storage (Phase 45).
                    if self.defs.get(def).kind == DefKind::Static {
                        return Expr::Static(def, ty, expr.span);
                    }
                    // `undefined`: the `Uninitialized` lifecycle state, typed
                    // by the surrounding context (Phase 45, frozen decision 4).
                    if self.defs.get(def).kind == DefKind::BuiltinVariant
                        && self.defs.get(def).name.as_ref() == "undefined"
                    {
                        return Expr::Const(Const::Undef, ty);
                    }
                    // `none`: the empty `Optional` value.
                    if self.defs.get(def).kind == DefKind::BuiltinVariant
                        && self.defs.get(def).name.as_ref() == "none"
                    {
                        return Expr::MaybeCtor {
                            some: false,
                            value: None,
                            ty,
                        };
                    }
                    // Phase 49 §2.6: an `extern(C)`/`extern(native)` function
                    // item used as a value materializes as its function-pointer
                    // address. A non-`extern` function item stays E4924 and is
                    // left as `Expr::Error` (never reached in a successful
                    // compile).
                    if self.defs.get(def).kind == DefKind::Fn
                        && matches!(
                            self.check.tables.extern_fn_abis.get(&def),
                            Some(
                                ty::FunctionAbi::C
                                    | ty::FunctionAbi::Native
                                    | ty::FunctionAbi::Public
                            )
                        )
                    {
                        return Expr::FnRef {
                            def,
                            substs: GenericArgs::types_only(Vec::new()),
                            ty,
                        };
                    }
                }
                self.error_expr(ty)
            }
            ast::ExprKind::Binary { op, lhs, rhs } => {
                // S18 (phase 50 rev 101): `<`/`<=`/`>`/`>=` on a type that
                // conforms to `core.cmp.Comparable` call `compare` once and test
                // the returned `Ordering` tag: `<` is `Less`, `<=` is
                // `!Greater`, `>` is `Greater` and `>=` is `!Less`.
                if let Some(info) = self.check.operator_compares.get(&expr.id).copied() {
                    let receiver = self.lower_expr(lhs);
                    let params = self
                        .check
                        .tables
                        .fn_sigs
                        .get(&info.compare)
                        .map(|sig| sig.params.clone())
                        .unwrap_or_default();
                    let mut lowered = vec![receiver];
                    lowered.extend(self.lower_args_coerced(
                        std::slice::from_ref(rhs),
                        params.get(1..).unwrap_or(&[]),
                    ));
                    let call = Expr::Call {
                        callee: Callee::Direct {
                            def: info.compare,
                            substs: self
                                .check
                                .call_substs
                                .get(&expr.id)
                                .cloned()
                                .unwrap_or_default(),
                        },
                        args: lowered,
                        ty: info.ordering,
                        span: expr.span,
                    };
                    let (variant, negate) = match op {
                        ast::BinOp::Lt => (info.less, false),
                        ast::BinOp::Gt => (info.greater, false),
                        ast::BinOp::Le => (info.greater, true),
                        _ => (info.less, true),
                    };
                    let test = Expr::Is {
                        value: Box::new(call),
                        target: info.ordering,
                        variant: Some(variant),
                        ty,
                    };
                    return if negate {
                        Expr::Unary {
                            op: ast::UnOp::Not,
                            operand: Box::new(test),
                            ty,
                        }
                    } else {
                        test
                    };
                }
                // S18 (phase 50 §3.2): `==`/`!=` on a type that conforms to the
                // compiler-known `core.cmp.Equatable` call its `equals` method;
                // `!=` negates the result.
                if let Some(&def) = self.check.operator_equals.get(&expr.id) {
                    let receiver = self.lower_expr(lhs);
                    let params = self
                        .check
                        .tables
                        .fn_sigs
                        .get(&def)
                        .map(|sig| sig.params.clone())
                        .unwrap_or_default();
                    let mut lowered = vec![receiver];
                    lowered.extend(self.lower_args_coerced(
                        std::slice::from_ref(rhs),
                        params.get(1..).unwrap_or(&[]),
                    ));
                    let call = Expr::Call {
                        callee: Callee::Direct {
                            def,
                            substs: self
                                .check
                                .call_substs
                                .get(&expr.id)
                                .cloned()
                                .unwrap_or_default(),
                        },
                        args: lowered,
                        ty,
                        span: expr.span,
                    };
                    return if matches!(op, ast::BinOp::Ne) {
                        Expr::Unary {
                            op: ast::UnOp::Not,
                            operand: Box::new(call),
                            ty,
                        }
                    } else {
                        call
                    };
                }
                // Phase 03 §5.4n: coalescing is a control-flow construct, not
                // a machine binary op; it lowers to `if let` before codegen.
                if matches!(op, ast::BinOp::Coalesce) {
                    return self.lower_coalesce(lhs, rhs, ty, expr.span);
                }
                let resolved = self.check.cx.resolve(ty);
                let l_ty = self.ty_of(lhs.id);
                let r_ty = self.ty_of(rhs.id);
                let l_mat = matches!(
                    self.check.cx.kind(self.check.cx.resolve(l_ty)),
                    TyKind::Matrix(_, _, _)
                );
                let r_mat = matches!(
                    self.check.cx.kind(self.check.cx.resolve(r_ty)),
                    TyKind::Matrix(_, _, _)
                );
                let l_simd = matches!(
                    self.check.cx.kind(self.check.cx.resolve(l_ty)),
                    TyKind::Simd(_, _)
                );
                let r_simd = matches!(
                    self.check.cx.kind(self.check.cx.resolve(r_ty)),
                    TyKind::Simd(_, _)
                );
                if l_simd || r_simd {
                    if matches!(
                        op,
                        ast::BinOp::Eq
                            | ast::BinOp::Ne
                            | ast::BinOp::Lt
                            | ast::BinOp::Le
                            | ast::BinOp::Gt
                            | ast::BinOp::Ge
                    ) {
                        return Expr::SimdCompare {
                            op: *op,
                            lhs: Box::new(self.lower_expr(lhs)),
                            rhs: Box::new(self.lower_expr(rhs)),
                            ty,
                        };
                    }
                    return Expr::VecBinOp {
                        op: *op,
                        lhs: Box::new(self.lower_expr(lhs)),
                        rhs: Box::new(self.lower_expr(rhs)),
                        ty,
                    };
                }
                if l_mat || r_mat {
                    let left = self.lower_once(lhs);
                    let right = self.lower_once(rhs);
                    return self.lower_matrix_binary(*op, left, right, ty);
                }
                if matches!(self.check.cx.kind(resolved), TyKind::Vector(_, _)) {
                    return Expr::VecBinOp {
                        op: *op,
                        lhs: Box::new(self.lower_expr(lhs)),
                        rhs: Box::new(self.lower_expr(rhs)),
                        ty,
                    };
                }
                Expr::Binary {
                    op: *op,
                    lhs: Box::new(self.lower_expr(lhs)),
                    rhs: Box::new(self.lower_expr(rhs)),
                    ty,
                }
            }
            ast::ExprKind::Unary { op, operand } => {
                // The positive magnitude of a signed minimum does not fit its
                // own type. Fold the literal before lowering the unary op so
                // C never evaluates a negation of the minimum value.
                if matches!(op, UnOp::Neg) {
                    if let TyKind::Matrix(_, _, count) =
                        self.check.cx.kind(self.check.cx.resolve(ty)).clone()
                    {
                        let (stmt, read) = self.lower_once(operand);
                        let col_ty = self.matrix_col_ty(ty);
                        let cols = (0..count)
                            .map(|i| Expr::Unary {
                                op: UnOp::Neg,
                                operand: Box::new(Expr::MatColumn {
                                    value: Box::new(read.clone()),
                                    index: i as u32,
                                    ty: col_ty,
                                }),
                                ty: col_ty,
                            })
                            .collect();
                        return Expr::Block {
                            stmts: vec![stmt],
                            tail: Some(Box::new(Expr::MatCtor { cols, ty })),
                            ty,
                        };
                    }
                    if let ast::ExprKind::Literal(Literal::Int { raw, base }) = &operand.kind {
                        let signed_max = match self.check.cx.kind(self.check.cx.resolve(ty)) {
                            TyKind::Int(ty::IntTy::I8) => Some(i8::MAX as u64),
                            TyKind::Int(ty::IntTy::I16) => Some(i16::MAX as u64),
                            TyKind::Int(ty::IntTy::I32) => Some(i32::MAX as u64),
                            TyKind::Int(ty::IntTy::I64) => Some(i64::MAX as u64),
                            _ => None,
                        };
                        if let (Some(max), Some(value)) = (signed_max, parse_int_u64(raw, *base)) {
                            if value == max + 1 {
                                let signed = if value == 1_u64 << 63 {
                                    i64::MIN
                                } else {
                                    -(value as i64)
                                };
                                return Expr::Const(Const::Int(signed), ty);
                            }
                        }
                    }
                }
                Expr::Unary {
                    op: *op,
                    operand: Box::new(self.lower_expr(operand)),
                    ty,
                }
            }
            ast::ExprKind::Call { callee, args } => {
                // Phase 55 §2.1 item 4: `f.has_attr("name")` is a compile-time
                // constant; the checker required a string literal.
                if let ast::ExprKind::Field {
                    base, name: member, ..
                } = &callee.kind
                {
                    if member.as_ref() == "has_attr" {
                        if let Some((_, field)) = self.field_of_handle(base) {
                            let asked = match args.first().map(|arg| &arg.kind) {
                                Some(ast::ExprKind::Literal(Literal::Str(text))) => text.as_str(),
                                _ => "",
                            };
                            let present = field
                                .attrs
                                .iter()
                                .any(|attribute| attribute.as_ref() == asked);
                            return Expr::Const(Const::Bool(present), ty);
                        }
                    }
                }
                // Phase 47 §35.2: the recognized cancellation checkpoint is its own
                // node rather than a call — the marker is what makes the enclosing body
                // `CancellationObservable`, and a call to the library's inert body would
                // say nothing about cancellation.
                if self.check.cancel_checks.contains(&expr.id) {
                    return Expr::CancelCheck {
                        ty: self.ty_of(expr.id),
                        exit: self.in_pooled_body,
                    };
                }
                // Phase 50 §6.3.3: `Slice<T>.len()` reads a view's length half — the
                // second element of the `{ ptr, len }` view the checker typed.
                if self.check.slice_len_nodes.contains(&expr.id) {
                    if let ast::ExprKind::Field { base, .. } = &callee.kind {
                        return Expr::TupleField {
                            value: Box::new(self.lower_expr(base)),
                            index: 1,
                            ty,
                            span: callee.span,
                        };
                    }
                }
                // Phase 03 §5.11: `string.len()` reads the length half of the
                // `{ ptr, len }` value; `is_empty()` compares that half with `0`.
                if self.check.str_len_nodes.contains(&expr.id) {
                    if let ast::ExprKind::Field { base, name, .. } = &callee.kind {
                        let usize_id = self.check.cx.usize_id();
                        let len = Expr::TupleField {
                            value: Box::new(self.lower_expr(base)),
                            index: 1,
                            ty: usize_id,
                            span: callee.span,
                        };
                        if name.as_ref() == "is_empty" {
                            return Expr::Binary {
                                op: BinOp::Eq,
                                lhs: Box::new(len),
                                rhs: Box::new(Expr::Const(Const::Int(0), usize_id)),
                                ty,
                            };
                        }
                        return len;
                    }
                }
                // Phase 54 §2.8 item 4: `Array<T, N>.len()` is the compile-time
                // constant `N` — a fixed array has no runtime length field.
                if self.check.array_len_nodes.contains(&expr.id) {
                    if let ast::ExprKind::Field { base, .. } = &callee.kind {
                        let base_ty = self.ty_of(base.id);
                        if let TyKind::Array(_, n) =
                            self.check.cx.kind(self.check.cx.resolve(base_ty)).clone()
                        {
                            return match ty::const_generic::as_usize(&n) {
                                Some(len) => Expr::Const(Const::Int(len), ty),
                                None => Expr::ArrayLen(base_ty, ty),
                            };
                        }
                    }
                }
                // Phase 50 §6.3.2: `Slice<T>.tail(start)` is the sub-view from
                // `start` to the end — bounds-checked and allocation-free.
                if self.check.slice_tail_nodes.contains(&expr.id) {
                    if let ast::ExprKind::Field { base, .. } = &callee.kind {
                        if let Some(start) = args.first() {
                            return Expr::SliceTail {
                                base: Box::new(self.lower_expr(base)),
                                start: Box::new(self.lower_expr(start)),
                                ty,
                            };
                        }
                    }
                }
                self.lower_call(callee, args, ty, expr.id, expr.span)
            }
            // A bare type in value position has no value (the checker rejects it).
            ast::ExprKind::TypeRef(_) => self.error_expr(ty),
            ast::ExprKind::Field { base, name, .. } => {
                self.lower_field(base, name, ty, expr.id, expr.span)
            }
            ast::ExprKind::Index { base, index } => {
                // Phase 50 §3.3: a *range* index is a bound, so `values[a..b]`
                // lowers to the sub-view of the base rather than an element
                // load. A missing endpoint is the base's start or its length.
                if self.check.slice_range_nodes.contains(&expr.id) {
                    if let ast::ExprKind::Range { start, end, .. } = &index.kind {
                        return Expr::SliceRange {
                            base: Box::new(self.lower_expr(base)),
                            start: start.as_ref().map(|e| Box::new(self.lower_expr(e))),
                            end: end.as_ref().map(|e| Box::new(self.lower_expr(e))),
                            ty,
                        };
                    }
                }
                Expr::Index {
                    base: Box::new(self.lower_expr(base)),
                    index: Box::new(self.lower_expr(index)),
                    ty,
                }
            }
            ast::ExprKind::StructLit { fields, .. } => {
                // The checker validated the field set (every declared field exactly once)
                // and recorded the literal's type here, so the lowering only has to order
                // the values by declaration position — the shape `Expr::StructCtor`'s
                // arguments take, the same node the positional constructor produces.
                let lit = self.check.cx.resolve(self.ty_of(expr.id));
                let (def, is_class) = match self.check.cx.kind(lit).clone() {
                    TyKind::Struct(def, _) => (def, false),
                    TyKind::Class(def, _) => (def, true),
                    _ => return self.error_expr(ty),
                };
                let declared: Vec<Symbol> = if is_class {
                    self.check
                        .tables
                        .class_layout
                        .get(&def)
                        .map(|layout| layout.iter().map(|field| field.name.clone()).collect())
                        .unwrap_or_default()
                } else {
                    self.check
                        .tables
                        .struct_fields
                        .get(&def)
                        .map(|fields| fields.iter().map(|(name, _, _)| name.clone()).collect())
                        .unwrap_or_default()
                };
                let mut args = Vec::with_capacity(declared.len());
                for name in &declared {
                    let value = fields
                        .iter()
                        .find(|field| &field.name == name)
                        .and_then(|field| field.value.as_ref());
                    match value {
                        Some(value) => args.push(self.lower_expr(value)),
                        None => return self.error_expr(ty),
                    }
                }
                Expr::StructCtor {
                    def,
                    args,
                    ty,
                    span: expr.span,
                }
            }
            // `Enum.Variant { f: e, … }` (phase-46 P46.2.u2): the checker validated the
            // field set and recorded the enum type. The values are ordered by the
            // variant's declaration, as a struct literal's are, into the tuple constructor.
            ast::ExprKind::VariantStructLit {
                variant: name,
                fields,
                ..
            } => {
                let resolved = self.check.cx.resolve(self.ty_of(expr.id));
                let TyKind::Enum(def, _) = self.check.cx.kind(resolved).clone() else {
                    return self.error_expr(ty);
                };
                let Some(variant) = ty::find_enum_variant(self.defs, &self.check.tables, def, name)
                else {
                    return self.error_expr(ty);
                };
                let declared = self
                    .check
                    .tables
                    .variant_field_names
                    .get(&variant)
                    .cloned()
                    .unwrap_or_default();
                let mut args = Vec::with_capacity(declared.len());
                for field_name in &declared {
                    let value = fields
                        .iter()
                        .find(|field| &field.name == field_name)
                        .and_then(|field| field.value.as_ref());
                    match value {
                        Some(value) => args.push(self.lower_expr(value)),
                        None => return self.error_expr(ty),
                    }
                }
                Expr::EnumCtor { variant, args, ty }
            }
            // A contextual enum value (Phase 51 §7.1): the checker recorded the
            // enum type it resolved the name against, so the variant is that name
            // in *that* enum.
            ast::ExprKind::ContextualVariant { name, .. } => {
                self.lower_contextual_variant(name, expr)
            }
            ast::ExprKind::Template { parts } => {
                let str_ty = self.check.cx.str_id();
                let mut lowered = Vec::new();
                for part in parts {
                    match part {
                        ast::TemplatePart::Text(text) => {
                            lowered.push(Expr::Const(Const::Str(text.clone()), str_ty));
                        }
                        ast::TemplatePart::Interp(inner) => {
                            lowered.push(self.lower_expr(inner));
                        }
                    }
                }
                Expr::Format {
                    parts: lowered,
                    ty,
                    span: expr.span,
                }
            }
            ast::ExprKind::Is {
                scrutinee,
                ty: target,
            } => {
                if let Some(&known) = self.check.is_static.get(&expr.id) {
                    return Expr::Const(Const::Bool(known), ty);
                }
                if let Some(&variant) = self.check.is_variant.get(&expr.id) {
                    return Expr::Is {
                        value: Box::new(self.lower_expr(scrutinee)),
                        target: self.ty_of(scrutinee.id),
                        variant: Some(variant),
                        ty,
                    };
                }
                let target_ty = self.lower_type_ref(target);
                Expr::Is {
                    value: Box::new(self.lower_expr(scrutinee)),
                    target: target_ty,
                    variant: None,
                    ty,
                }
            }
            ast::ExprKind::TryElse { operand, residual } => {
                let value = self.lower_expr(operand);
                let operand_ty = self.ty_of(operand.id);
                let residual = self.lower_else_residual(residual, operand_ty);
                Expr::TryElse {
                    value: Box::new(value),
                    residual,
                    ty,
                }
            }
            // Keep the boundary for coroutine lowering; a concrete Task is consumed.
            ast::ExprKind::Await(operand) => {
                let operand_ty = self.ty_of(operand.id);
                let mut value = self.lower_expr(operand);
                if ty::task_output(&self.check.cx, &self.check.tables, operand_ty).is_some()
                    && !matches!(value, Expr::Move { .. })
                {
                    value = Expr::Move {
                        value: Box::new(value),
                        ty: operand_ty,
                    };
                }
                Expr::Await {
                    value: Box::new(value),
                    ty,
                }
            }
            ast::ExprKind::ParallelFor { lowered, .. } => self.lower_expr(lowered),
            ast::ExprKind::Move(operand) => Expr::Move {
                value: Box::new(self.lower_expr(operand)),
                ty,
            },
            ast::ExprKind::Closure { params, body, .. } => {
                self.lower_closure(params, body, expr.span, ty, expr.id)
            }
            ast::ExprKind::Tuple(elems) => {
                let values: Vec<Expr> = elems.iter().map(|e| self.lower_expr(e)).collect();
                Expr::Tuple { elems: values, ty }
            }
            ast::ExprKind::Array(elems) => {
                let values: Vec<Expr> = elems.iter().map(|e| self.lower_expr(e)).collect();
                // Phase 27 rev 3 (G08): a literal retargeted to an
                // interface-element slice coerces per element through the
                // existing single-value fat-pointer construction.
                let resolved = self.check.cx.resolve(ty);
                if let TyKind::Slice(elem) | TyKind::OwnedSlice(elem) | TyKind::Array(elem, _) =
                    self.check.cx.kind(resolved).clone()
                {
                    let elem = self.check.cx.resolve(elem);
                    // Interface elements (Phase 27 rev 3) and optional elements (Phase 03
                    // §5.9, site 4) are wrapped per element, by the same rule every
                    // call argument uses.
                    if matches!(
                        self.check.cx.kind(elem),
                        TyKind::Interface(_, _) | TyKind::Optional(_)
                    ) {
                        let values = values
                            .into_iter()
                            .map(|v| self.maybe_wrap_argument(v, Some(elem)))
                            .collect();
                        return Expr::Array {
                            elems: values,
                            ty,
                            span: expr.span,
                        };
                    }
                }
                Expr::Array {
                    elems: values,
                    ty,
                    span: expr.span,
                }
            }
            ast::ExprKind::ArrayRepeat { value, .. } => {
                // Phase 54 §2.6 item 3 (P54.2.6.3): `[value; N]` evaluates
                // `value` **exactly once** into a temp, then reads it `N` times.
                // `T` is `Copyable`, so each read is a copy and the once-only
                // evaluation holds (at `N == 0` the operand is still evaluated
                // and no element is constructed).
                let (elem_ty, n) = match self.check.cx.kind(self.check.cx.resolve(ty)).clone() {
                    TyKind::Array(elem, term) => (
                        elem,
                        ty::const_generic::as_usize(&term).unwrap_or(0).max(0) as usize,
                    ),
                    _ => (self.check.cx.error_id(), 0),
                };
                let tmp = self.temp_read(value.span, elem_ty);
                let init = self.lower_expr(value);
                Expr::Block {
                    stmts: vec![Stmt::Let {
                        local: tmp,
                        init: Some(init),
                    }],
                    tail: Some(Box::new(Expr::ArrayRepeat {
                        value: Box::new(self.local_expr(tmp, elem_ty)),
                        count: n as u64,
                        ty,
                        span: expr.span,
                    })),
                    ty,
                }
            }
            ast::ExprKind::Block(block) => {
                // A block whose last statement is an expression of a non-`Unit` type
                // is a value: that expression is assigned to a temp which the block
                // yields as its tail, like a value `if` branch (defect D3). A block
                // of any other shape is a statement.
                let yields_value = !matches!(
                    self.check.cx.kind(self.check.cx.resolve(ty)),
                    TyKind::Unit | TyKind::Never
                ) && matches!(
                    block.stmts.last().map(|s| &s.kind),
                    Some(ast::StmtKind::Expr(_))
                );
                if yields_value {
                    let tmp = self.temp_read(expr.span, ty);
                    let mut stmts = vec![Stmt::Let {
                        local: tmp,
                        init: None,
                    }];
                    stmts.extend(self.lower_branch_value(block, tmp, ty));
                    return Expr::Block {
                        stmts,
                        tail: Some(Box::new(self.local_expr(tmp, ty))),
                        ty,
                    };
                }
                let mut stmts = Vec::new();
                self.lower_block_stmts(block, &mut stmts);
                Expr::Block {
                    stmts,
                    tail: None,
                    ty,
                }
            }
            ast::ExprKind::If { cond, then, els } => {
                // A `Unit` `if` is a statement; a non-`Unit` one is an expression
                // whose value is the unified branch type (Phase 03; the checker
                // takes a block's value from its last `StmtKind::Expr`). The
                // statement form discards that value, so a value `if` used to
                // yield `Unit` (a silent wrong answer). The value form assigns
                // each branch's value to a temp and yields it as the block tail
                // (MIR honours `Block { tail }`).
                if let Some(&selected) = self.check.static_ifs.get(&cond.id) {
                    return self.lower_static_if_expr(expr, then, els, selected, ty);
                }
                let cond = self.lower_expr(cond);
                if matches!(self.check.cx.kind(self.check.cx.resolve(ty)), TyKind::Unit) {
                    let mut then_stmts = Vec::new();
                    self.lower_block_stmts(then, &mut then_stmts);
                    let els_stmts = match els {
                        Some(els) => self.lower_expr_block(els),
                        None => Vec::new(),
                    };
                    return Expr::Block {
                        stmts: vec![Stmt::If {
                            cond,
                            then: then_stmts,
                            els: els_stmts,
                        }],
                        tail: None,
                        ty,
                    };
                }
                let tmp = self.temp_read(expr.span, ty);
                let then_stmts = self.lower_branch_value(then, tmp, ty);
                let els_stmts = match els {
                    Some(els) => self.lower_else_value(els, tmp, ty),
                    None => Vec::new(),
                };
                Expr::Block {
                    stmts: vec![
                        Stmt::Let {
                            local: tmp,
                            init: None,
                        },
                        Stmt::If {
                            cond,
                            then: then_stmts,
                            els: els_stmts,
                        },
                    ],
                    tail: Some(Box::new(self.local_expr(tmp, ty))),
                    ty,
                }
            }
            ast::ExprKind::Match { scrutinee, arms } => {
                // Phase 46 §2 (P46.2.u7): a value `match`. A `Unit` match is a
                // statement; a non-`Unit` one assigns each arm body's value to a
                // result temp and yields it as the block tail, like a value `if`.
                if matches!(self.check.cx.kind(self.check.cx.resolve(ty)), TyKind::Unit) {
                    let mut stmts = Vec::new();
                    self.lower_match(scrutinee, arms, &mut stmts);
                    return Expr::Block {
                        stmts,
                        tail: None,
                        ty,
                    };
                }
                let tmp = self.temp_read(expr.span, ty);
                let saved = self.match_result.replace((tmp, ty));
                let mut stmts = vec![Stmt::Let {
                    local: tmp,
                    init: None,
                }];
                self.lower_match(scrutinee, arms, &mut stmts);
                self.match_result = saved;
                Expr::Block {
                    stmts,
                    tail: Some(Box::new(self.local_expr(tmp, ty))),
                    ty,
                }
            }
            ast::ExprKind::ResultCtor { is_ok, value } => {
                // The payload widens to the expected side when that side is `T?`
                // (Phase 03 §5.9, site 6); the checker recorded the constructor's type.
                let payload = self.lower_expr(value);
                let slot = match self.check.cx.kind(self.check.cx.resolve(ty)).clone() {
                    TyKind::Result(ok, err) => Some(if *is_ok { ok } else { err }),
                    _ => None,
                };
                let payload = self.maybe_wrap_argument(payload, slot);
                Expr::ResultCtor {
                    is_ok: *is_ok,
                    value: Box::new(payload),
                    ty,
                }
            }
            ast::ExprKind::Range {
                start,
                end,
                inclusive,
            } => Expr::Range {
                start: start.as_ref().map(|e| Box::new(self.lower_expr(e))),
                end: end.as_ref().map(|e| Box::new(self.lower_expr(e))),
                inclusive: *inclusive,
                ty,
            },
            ast::ExprKind::Assign { target, value, op } => {
                let mut target_expr = self.lower_expr(target);
                let mut setup = Vec::new();
                if self.linear_projection(target).is_some()
                    || (op.is_some()
                        && matches!(
                            self.check
                                .cx
                                .kind(self.check.cx.resolve(self.ty_of(target.id))),
                            TyKind::Matrix(..) | TyKind::Vector(..)
                        ))
                {
                    self.bind_place_indices(target, &mut target_expr, &mut setup);
                }
                // A52-10 (phase-52 Â§48): a store through a **view binding** mutates the
                // object the view borrows, so it is the same E1001 the access analysis
                // reports for the place itself. A read parameter is left to that
                // analysis (one diagnostic, not two); the pattern binding a downcast
                // produces is what only this side can see.
                if let Some(root) = Self::place_root_local(&target_expr) {
                    if self.view_locals.contains(&root) {
                        self.errors.push(
                            diag::Diagnostic::error(
                                "E1001",
                                "cannot mutate through a `read` access",
                            )
                            .with_primary(target.span, "mutation through `read`"),
                        );
                    }
                }
                let rhs = self.lower_expr(value);
                let value_expr = match op {
                    // `x += e` becomes `x = x + e`.
                    Some(binop) => {
                        let operand_ty = expr_ty(&target_expr, self.ty_of(target.id));
                        // Phase 47 increment E: an update of a `let reduce`
                        // binding is a combine of the accumulator with the
                        // written operand — `total += x` is the declared
                        // combine, not the written arithmetic operator.
                        match self
                            .reducer_combine(&target_expr)
                            .or_else(|| self.pooled_view_combine(target))
                        {
                            Some(combine) => self.apply_combine(combine, target, rhs, operand_ty),
                            None if matches!(
                                self.check.cx.kind(self.check.cx.resolve(operand_ty)),
                                TyKind::Matrix(..)
                            ) =>
                            {
                                let left =
                                    self.bind_once(target_expr.clone(), operand_ty, target.span);
                                let right = self.bind_once(rhs, self.ty_of(value.id), value.span);
                                self.lower_matrix_binary(*binop, left, right, operand_ty)
                            }
                            None if matches!(
                                self.check.cx.kind(self.check.cx.resolve(operand_ty)),
                                TyKind::Vector(..) | TyKind::Simd(..)
                            ) =>
                            {
                                Expr::VecBinOp {
                                    op: *binop,
                                    lhs: Box::new(target_expr.clone()),
                                    rhs: Box::new(rhs),
                                    ty: operand_ty,
                                }
                            }
                            None => Expr::Binary {
                                op: *binop,
                                lhs: Box::new(target_expr.clone()),
                                rhs: Box::new(rhs),
                                ty: operand_ty,
                            },
                        }
                    }
                    None => rhs,
                };
                let store = self.lower_store(target, target_expr, value_expr, ty);
                if setup.is_empty() {
                    store
                } else {
                    Expr::Block {
                        stmts: setup,
                        tail: Some(Box::new(store)),
                        ty,
                    }
                }
            }
            ast::ExprKind::Error => self.error_expr(ty),
        }
    }

    fn linear_projection<'p>(&self, target: &'p ast::Expr) -> Option<&'p ast::Expr> {
        let base = match &target.kind {
            ast::ExprKind::Field { base, .. } | ast::ExprKind::Index { base, .. } => base,
            _ => return None,
        };
        matches!(
            self.check
                .cx
                .kind(self.check.cx.resolve(self.ty_of(base.id))),
            TyKind::Vector(..) | TyKind::Matrix(..)
        )
        .then_some(base)
    }

    // A read-modify-write can visit a projection more than once. Freeze its
    // indices in source order before evaluating the right-hand side.
    fn bind_place_indices(&mut self, ast: &ast::Expr, place: &mut Expr, setup: &mut Vec<Stmt>) {
        match (&ast.kind, place) {
            (
                ast::ExprKind::Field { base, .. },
                Expr::Field { base: inner, .. } | Expr::VecSwizzle { value: inner, .. },
            ) => self.bind_place_indices(base, inner, setup),
            (
                ast::ExprKind::Index { base, index },
                Expr::Index {
                    base: inner,
                    index: idx,
                    ..
                },
            ) => {
                self.bind_place_indices(base, inner, setup);
                let ty = self.ty_of(index.id);
                let local = self.temp(index.span, ty);
                let init = std::mem::replace(idx.as_mut(), self.local_expr(local, ty));
                setup.push(Stmt::Let {
                    local,
                    init: Some(init),
                });
            }
            _ => {}
        }
    }

    fn lower_store(
        &mut self,
        target: &ast::Expr,
        target_expr: Expr,
        value_expr: Expr,
        ty: TyId,
    ) -> Expr {
        if let Some(base) = self.linear_projection(target) {
            // Snapshot the complete RHS before updating a private copy of
            // the vector or matrix. Commit once via the usual storage path.
            let vt = self.ty_of(base.id);
            let elem = self.vec_elem(vt);
            let (place, indices) = match target_expr {
                Expr::VecSwizzle { value, lanes, .. } => (
                    *value,
                    lanes
                        .into_iter()
                        .map(|i| Expr::Const(Const::Int(i as i64), self.i32_ty()))
                        .collect::<Vec<_>>(),
                ),
                Expr::Index { base, index, .. } => (*base, vec![*index]),
                _ => return self.error_expr(ty),
            };
            let value_ty = self.ty_of(target.id);
            let src = self.temp(target.span, value_ty);
            let dst = self.temp(base.span, vt);
            let mut stmts = vec![
                Stmt::Let {
                    local: src,
                    init: Some(value_expr),
                },
                Stmt::Let {
                    local: dst,
                    init: Some(place.clone()),
                },
            ];
            let multi = indices.len() > 1;
            for (i, index) in indices.into_iter().enumerate() {
                let source = self.local_expr(src, value_ty);
                let value = if multi {
                    Expr::VecSwizzle {
                        value: Box::new(source),
                        lanes: vec![i as u32],
                        ty: elem,
                    }
                } else {
                    source
                };
                stmts.push(Stmt::Expr(Expr::IndexSet {
                    base: Box::new(self.local_expr(dst, vt)),
                    index: Box::new(index),
                    value: Box::new(value),
                    unchecked: matches!(target.kind, ast::ExprKind::Field { .. }),
                    replaces: None,
                    store_back: false,
                    ty,
                }));
            }
            let store = self.lower_store(base, place, self.local_expr(dst, vt), ty);
            return Expr::Block {
                stmts,
                tail: Some(Box::new(store)),
                ty,
            };
        }
        // Phase 50 §6.3.3: `x[i] = v` on a borrowed sequence
        // (`Slice<T>`, or a Phase 41 `RawColumn<T>`) is an indexed
        // store. MIR has no indexed *place* (it drops one), but it
        // has the bounds-checked `IndexSet` rvalue that `col.set` and
        // the `for write` store-back already use, so the operator form
        // routes through it. Any other base kind keeps its old
        // behavior.
        let index_store = if matches!(
            &target_expr,
            Expr::Index { .. } | Expr::IndexUnchecked { .. }
        ) {
            match &target.kind {
                ast::ExprKind::Index { base, .. } => matches!(
                    self.check
                        .cx
                        .kind(self.check.cx.resolve(self.ty_of(base.id)))
                        .clone(),
                    TyKind::Slice(_) | TyKind::OwnedSlice(_) | TyKind::RawColumn(_)
                ),
                // Phase 47 increment I: a written name that denotes a
                // per-slot view is an element of its cell block.
                _ => self.pooled_view_target(target),
            }
        } else {
            false
        };
        match target_expr {
            Expr::Index {
                base,
                index,
                ty: elem_ty,
                ..
            } if index_store => Expr::IndexSet {
                base,
                index,
                value: Box::new(value_expr),
                unchecked: false,
                replaces: Some(elem_ty),
                store_back: false,
                ty,
            },
            Expr::IndexUnchecked {
                base,
                index,
                ty: elem_ty,
                ..
            } if index_store => Expr::IndexSet {
                base,
                index,
                value: Box::new(value_expr),
                unchecked: true,
                replaces: Some(elem_ty),
                store_back: false,
                ty,
            },
            other => {
                if let Expr::EnvLoad { index, by_ref, .. } = other {
                    return Expr::EnvStore {
                        index,
                        by_ref,
                        value: Box::new(value_expr),
                        ty,
                    };
                }
                Expr::Assign {
                    target: Box::new(other),
                    value: Box::new(value_expr),
                    ty,
                }
            }
        }
    }

    /// The value a `then` block contributes to a value `if`: its statements, with
    /// a trailing expression statement assigned to `tmp` (the checker's
    /// block-value rule). A branch that ends in a non-expression statement leaves
    /// `tmp` unassigned; a diverging branch makes that read unreachable.
    fn lower_branch_value(&mut self, block: &ast::Block, tmp: HirLocalId, ty: TyId) -> Vec<Stmt> {
        let mut out = Vec::new();
        let last = block.stmts.len().saturating_sub(1);
        for (i, stmt) in block.stmts.iter().enumerate() {
            if i == last {
                if let ast::StmtKind::Expr(expr) = &stmt.kind {
                    let value = self.lower_expr(expr);
                    out.push(Stmt::Assign {
                        target: self.local_expr(tmp, ty),
                        value,
                    });
                    return out;
                }
            }
            self.lower_stmt(stmt, &mut out);
        }
        out
    }

    /// The value an `else` contributes to a value `if`. A block form mirrors
    /// `lower_branch_value`; any other form — including an `else if`, itself a
    /// value `if` — is lowered as an expression and assigned.
    fn lower_else_value(&mut self, els: &ast::Expr, tmp: HirLocalId, ty: TyId) -> Vec<Stmt> {
        match &els.kind {
            ast::ExprKind::Block(block) => self.lower_branch_value(block, tmp, ty),
            _ => {
                let value = self.lower_expr(els);
                vec![Stmt::Assign {
                    target: self.local_expr(tmp, ty),
                    value,
                }]
            }
        }
    }

    fn lower_expr_block(&mut self, expr: &ast::Expr) -> Vec<Stmt> {
        let mut out = Vec::new();
        match &expr.kind {
            ast::ExprKind::Block(block) => self.lower_block_stmts(block, &mut out),
            _ => out.push(Stmt::Expr(self.lower_expr(expr))),
        }
        out
    }

    /// Lowers a `try … else` residual. `operand_ty` is the resolved operand
    /// type, needed to type the `else (let error)` binding as the `Result`
    /// error payload.
    fn lower_else_residual(
        &mut self,
        residual: &ast::ElseResidual,
        operand_ty: TyId,
    ) -> ElseResidual {
        match residual {
            // Phase 13 §5.4b (A13-02): the residual return leaves the function,
            // so it runs the store-back of every enclosing `for write … of` loop
            // (innermost first) on its way out, exactly like a `return`.
            ast::ElseResidual::Return => ElseResidual::Return {
                stmts: self.enclosing_store_backs(),
            },
            ast::ElseResidual::Bind {
                id,
                name,
                name_span,
                body,
            } => {
                let err_ty = match self
                    .check
                    .cx
                    .kind(self.check.cx.resolve(operand_ty))
                    .clone()
                {
                    TyKind::Result(_, err) => err,
                    _ => self.check.cx.error_id(),
                };
                let local = self.alloc_local(
                    self.res.def_of(*id),
                    name.clone(),
                    err_ty,
                    HirAccess::Owned,
                    None,
                    *name_span,
                );
                let (stmts, value) = self.lower_residual_body(body);
                ElseResidual::Bind {
                    local,
                    stmts,
                    value,
                }
            }
            ast::ElseResidual::Fallback(expr) => {
                let (stmts, value) = self.lower_residual_expr(expr);
                ElseResidual::Fallback { stmts, value }
            }
        }
    }

    /// Lowers a fallback expression: a block contributes its leading
    /// statements plus its trailing expression as the value; any other
    /// expression is the value directly.
    fn lower_residual_expr(&mut self, expr: &ast::Expr) -> (Vec<Stmt>, Option<Box<Expr>>) {
        match &expr.kind {
            ast::ExprKind::Block(block) => self.lower_residual_body(block),
            _ => (Vec::new(), Some(Box::new(self.lower_expr(expr)))),
        }
    }

    /// Lowers a residual handler block, peeling a trailing expression as the
    /// block's value (HIR blocks do not carry a tail).
    fn lower_residual_body(&mut self, block: &ast::Block) -> (Vec<Stmt>, Option<Box<Expr>>) {
        let mut stmts = Vec::new();
        let last = block.stmts.len();
        for (i, stmt) in block.stmts.iter().enumerate() {
            if i + 1 == last {
                if let ast::StmtKind::Expr(expr) = &stmt.kind {
                    let value = self.lower_expr(expr);
                    return (stmts, Some(Box::new(value)));
                }
            }
            self.lower_stmt(stmt, &mut stmts);
        }
        (stmts, None)
    }

    /// True when an expression is a type receiver (`Position`, `Wrapper<i32>`).
    fn is_type_receiver(&self, base: &ast::Expr) -> bool {
        match &base.kind {
            // Phase 55 §2.1 item 4: `f.Type` denotes the current field's type,
            // so `f.Type.Size` and `f.Type.Copyable` are type-member accesses.
            ast::ExprKind::Field {
                base: handle, name, ..
            } if name.as_ref() == "Type" => {
                self.field_of_handle(handle).is_some()
                    || self
                        .item_of_handle(handle)
                        .is_some_and(|item| item.member.kind == ty::ItemMemberKind::Type)
            }
            ast::ExprKind::TypeRef(_) => true,
            ast::ExprKind::Path(_) => self
                .res
                .def_of(base.id)
                .map(|def| {
                    matches!(
                        self.defs.get(def).kind,
                        DefKind::Struct
                            | DefKind::Enum
                            | DefKind::Class
                            | DefKind::Interface
                            | DefKind::Distinct
                            | DefKind::BuiltinType
                            | DefKind::GenericParam
                    )
                })
                .unwrap_or(false),
            _ => false,
        }
    }

    /// Lowers a type-as-receiver member call (`T.typeid()`, `T.field_count()`,
    /// `D.distinct(x)`, `D.underlying(x)`, …).
    fn lower_type_member(
        &mut self,
        name: &str,
        of: TyId,
        args: &[ast::Expr],
        ty: TyId,
        span: span::Span,
    ) -> Option<Expr> {
        // User-defined enum construction `Enum.Variant(args)` (G07 core,
        // Phase 46 rev 2): a member name matching a declared variant builds
        // the enum value (arity/type errors were reported during checking;
        // lowering is best-effort over the given arguments).
        if let TyKind::Enum(def, _) = self.check.cx.kind(self.check.cx.resolve(of)).clone() {
            if let Some(variant) =
                ty::find_enum_variant(self.defs, &self.check.tables, def, &sym(name))
            {
                let lowered = args.iter().map(|a| self.lower_expr(a)).collect();
                return Some(Expr::EnumCtor {
                    variant,
                    args: lowered,
                    ty,
                });
            }
        }
        if name == "typeinfo" {
            return Some(Expr::TypeInfo { of, ty, span });
        }
        if name == "reflection" {
            return Some(Expr::Reflection { of, ty, span });
        }
        if name == "function_at" {
            let addr = args.first()?;
            return Some(Expr::PtrFromAddress {
                addr: Box::new(self.lower_expr(addr)),
                ty,
            });
        }
        if name == "public_required" {
            return Some(Expr::PublicRequired { of, ty, span });
        }
        if name == "from_address" {
            let addr = args.first()?;
            return Some(Expr::PtrFromAddress {
                addr: Box::new(self.lower_expr(addr)),
                ty,
            });
        }
        if name == "try_cast" {
            // Phase 52 52B (P52-03): the exact checked conversion. The checker
            // proved the operand and target are integers; `from` carries the
            // operand type for the exactness test the MIR lowering emits.
            let value = args.first()?;
            let from = self.check.cx.resolve(self.ty_of(value.id));
            return Some(Expr::TryCast {
                value: Box::new(self.lower_expr(value)),
                from,
                to: of,
                ty,
            });
        }
        if name == "wrapping_cast" {
            // Phase 52 52B (§24): the intentional modular conversion. The
            // checker proved the operand and target are integers, so lowering is
            // the conversion itself — there is no exactness test to emit.
            let value = args.first()?;
            return Some(Expr::WrappingCast {
                value: Box::new(self.lower_expr(value)),
                ty,
            });
        }
        if name == "saturating_cast" {
            // Phase 52 52B (§29): the intentional clamping conversion. The
            // MIR lowering derives the source range from the operand and clamps
            // to the target's bounds, so no type is carried beyond the result.
            let value = args.first()?;
            return Some(Expr::SaturatingCast {
                value: Box::new(self.lower_expr(value)),
                ty,
            });
        }
        if name == "round_cast" {
            // Phase 52 52B (§32): the representational-rounding conversion. The
            // lowering picks the conversion from the operand's kind (a float resize
            // or an integer-to-float conversion), so only the result type travels.
            let value = args.first()?;
            return Some(Expr::RoundCast {
                value: Box::new(self.lower_expr(value)),
                ty,
            });
        }
        if name == "from_ptr" || name == "from_ptr_unchecked" {
            let p = args.first()?;
            let i64ty = self.check.cx.i64_id();
            let addr = Expr::PtrAddress {
                value: Box::new(self.lower_expr(p)),
                ty: i64ty,
            };
            return Some(Expr::PtrFromAddress {
                addr: Box::new(addr),
                ty,
            });
        }
        if name == "assume_aligned" {
            let addr = args.first()?;
            return Some(Expr::PtrFromAddress {
                addr: Box::new(self.lower_expr(addr)),
                ty,
            });
        }
        if name == "raw_copy" || name == "raw_move" {
            let dst = args.first()?;
            let src = args.get(1)?;
            let count = args.get(2)?;
            return Some(Expr::MemCopy {
                dst: Box::new(self.lower_expr(dst)),
                src: Box::new(self.lower_expr(src)),
                count: Box::new(self.lower_expr(count)),
                moving: name == "raw_move",
                elem: None,
                ty,
            });
        }
        if name == "raw_slice_from_parts" {
            let ptr = args.first()?;
            let len = args.get(1)?;
            return Some(Expr::SliceFromParts {
                ptr: Box::new(self.lower_expr(ptr)),
                len: Box::new(self.lower_expr(len)),
                ty,
            });
        }
        if name == "allocate" {
            let count = args.first()?;
            return Some(Expr::ColumnAlloc {
                of,
                count: Box::new(self.lower_expr(count)),
                ty,
            });
        }
        if name == "drop_range" {
            // Phase 50 I4 (P50-07-R4): typed in-place drop glue. `T.drop_range`
            // runs `T`'s drop glue for `count` elements at `addr`,
            // which is how a library destructor destroys its pointee before
            // releasing the storage the pointee lived in.
            let addr = args.first()?;
            let count = args.get(1)?;
            return Some(Expr::DropRange {
                of,
                addr: Box::new(self.lower_expr(addr)),
                count: Box::new(self.lower_expr(count)),
                ty,
            });
        }
        if name == "move_range" || name == "relocate_range" {
            let dst = args.first()?;
            let src = args.get(1)?;
            let i64ty = self.check.cx.i64_id();
            let (dst, src, count) = if name == "move_range" && args.len() == 2 {
                let array = self.ty_of(dst.id);
                (
                    Expr::AddressOf {
                        value: Box::new(self.lower_expr(dst)),
                        ty: i64ty,
                    },
                    Expr::PtrAddress {
                        value: Box::new(self.lower_expr(src)),
                        ty: i64ty,
                    },
                    Expr::ArrayLen(array, i64ty),
                )
            } else {
                (
                    self.lower_expr(dst),
                    self.lower_expr(src),
                    self.lower_expr(args.get(2)?),
                )
            };
            let size = Expr::LayoutOf {
                of,
                is_align: false,
                ty: i64ty,
            };
            let bytes = Expr::Binary {
                op: BinOp::Mul,
                lhs: Box::new(count),
                rhs: Box::new(size),
                ty: i64ty,
            };
            return Some(Expr::MemCopy {
                dst: Box::new(dst),
                src: Box::new(src),
                count: Box::new(bytes),
                moving: true,
                elem: Some(of),
                ty,
            });
        }
        if name == "raw_read" {
            let addr = args.first()?;
            return Some(Expr::RawRead {
                of,
                addr: Box::new(self.lower_expr(addr)),
                ty,
            });
        }
        if name == "raw_write" {
            let addr = args.first()?;
            let value = args.get(1)?;
            return Some(Expr::RawWrite {
                of,
                addr: Box::new(self.lower_expr(addr)),
                value: Box::new(self.lower_expr(value)),
                ty,
            });
        }
        if name == "raw_offset" {
            let addr = args.first()?;
            let index = args.get(1)?;
            let addr = self.lower_expr(addr);
            let index = self.lower_expr(index);
            let index = Expr::Convert {
                value: Box::new(index),
                ty,
            };
            let size = Expr::LayoutOf {
                of,
                is_align: false,
                ty,
            };
            let scaled = Expr::Binary {
                op: BinOp::Mul,
                lhs: Box::new(index),
                rhs: Box::new(size),
                ty,
            };
            return Some(Expr::Binary {
                op: BinOp::Add,
                lhs: Box::new(addr),
                rhs: Box::new(scaled),
                ty,
            });
        }
        if name == "distinct" || name == "underlying" {
            let first = args.first()?;
            return Some(Expr::Distinct {
                value: Box::new(self.lower_expr(first)),
                ty,
            });
        }
        // `reflection_*` queries share the `TypeMeta` lowering (their `@reflect`
        // gate is checked during type checking).
        let base = name.strip_prefix("reflection_").unwrap_or(name);
        if let Some(field) = ty::meta_field_of(base) {
            let const_at = |i: usize| args.get(i).and_then(ast::int_literal_value).unwrap_or(0);
            let index = if ty::meta_field_is_indexed(field) {
                const_at(0)
            } else {
                0
            };
            let arg_index = if ty::meta_field_is_two_indexed(field) {
                const_at(1)
            } else {
                0
            };
            let name = if ty::meta_field_takes_str_arg(field) {
                args.first()
                    .and_then(|a| match &a.kind {
                        ast::ExprKind::Literal(ast::Literal::Str(s)) => Some(s.clone()),
                        _ => None,
                    })
                    .unwrap_or_default()
            } else {
                String::new()
            };
            return Some(Expr::TypeMeta {
                of,
                field,
                index,
                arg_index,
                name,
                ty,
            });
        }
        match name {
            "typeid" => Some(Expr::TypeIdOf { of, ty }),
            "type_name" => Some(Expr::TypeNameOf { of, ty }),
            "size_of" => Some(Expr::LayoutOf {
                of,
                is_align: false,
                ty,
            }),
            "align_of" => Some(Expr::LayoutOf {
                of,
                is_align: true,
                ty,
            }),
            _ => None,
        }
    }

    /// Lowers a property-style structural fact (`T.Size`, `T.Movable`, …).
    fn lower_type_property(&mut self, name: &str, of: TyId, ty: TyId) -> Expr {
        if let Some(field) = ty::property_field_of(name) {
            return Expr::TypeMeta {
                of,
                field,
                index: 0,
                arg_index: 0,
                name: String::new(),
                ty,
            };
        }
        self.error_expr(ty)
    }

    /// Lowers a `TypeSet<…>` value to a slice literal of its element `TypeId`s.
    fn lower_type_set_lit(&mut self, elems: &[TyId], ty: TyId, span: span::Span) -> Expr {
        let i64ty = self.check.cx.i64_id();
        let values = elems
            .iter()
            .map(|e| Expr::TypeIdOf { of: *e, ty: i64ty })
            .collect();
        Expr::Array {
            elems: values,
            ty,
            span,
        }
    }

    /// The element pack of a `TypeSet<…>`-typed expression.
    fn type_set_elems(&mut self, e: &ast::Expr) -> Vec<TyId> {
        match self
            .check
            .cx
            .kind(self.check.cx.resolve(self.ty_of(e.id)))
            .clone()
        {
            TyKind::TypeSet(elems) => elems,
            _ => Vec::new(),
        }
    }

    /// Lowers a structural predicate formula, inlining declared predicate
    /// applications and resolving generic operands (Phase 42, Layer A).
    /// Phase 54 §2.4/§2.10: a lowered const-comparison operand — a const
    /// parameter (by def) or an integer literal. A named `const` declaration
    /// folds to its value.
    fn const_pred_operand(&self, operand: &ast::TypeRef) -> ConstOperand {
        use ast::TypeRefKind;
        if let TypeRefKind::Const(c) = &operand.kind {
            return ConstOperand::Literal(c.value);
        }
        // Phase 35 rev 12: `E.index` is the position of the current element.
        if let Some(base) = operand.index_base() {
            return match self.res.def_of(base.id) {
                Some(var) => match self.comptime_index.get(&var) {
                    Some(i) => ConstOperand::Literal(*i),
                    None => ConstOperand::LoopIndex(var),
                },
                None => ConstOperand::Literal(0),
            };
        }
        match self.res.def_of(operand.id) {
            Some(def) => match self.check.tables.const_values.get(&def) {
                Some(ty::ConstVal::Int(v)) => ConstOperand::Literal(*v),
                _ => ConstOperand::Param(def),
            },
            None => ConstOperand::Literal(0),
        }
    }

    fn lower_predicate(
        &mut self,
        expr: &PredicateExpr,
        subst: &HashMap<DefId, PredOperand>,
    ) -> HirPredicate {
        match expr {
            PredicateExpr::Literal { value, .. } => HirPredicate::Literal(*value),
            // Phase 42 §14: a target fact is decided from the configured target here.
            PredicateExpr::Target {
                fact, op, value, ..
            } => HirPredicate::Literal(
                ty::eval_target_compare(&self.check.target_facts, fact.as_ref(), *op, value)
                    .unwrap_or(false),
            ),
            PredicateExpr::Not(inner, _) => {
                HirPredicate::Not(Box::new(self.lower_predicate(inner, subst)))
            }
            PredicateExpr::Paren(inner, _) => self.lower_predicate(inner, subst),
            PredicateExpr::And(a, b, _) => HirPredicate::And(
                Box::new(self.lower_predicate(a, subst)),
                Box::new(self.lower_predicate(b, subst)),
            ),
            PredicateExpr::Or(a, b, _) => HirPredicate::Or(
                Box::new(self.lower_predicate(a, subst)),
                Box::new(self.lower_predicate(b, subst)),
            ),
            PredicateExpr::Property { ty, name, span } => {
                // Phase 55 §2.3 item 6: a `for item` handle's property is a
                // compile-time constant for the member being lowered.
                if let Some(&handle) = self.res.item_property_refs.get(&ty.id) {
                    if let Some(item) = self.item_context(handle) {
                        let answer = match name.as_ref() {
                            "IsFunction" => item.member.kind == ty::ItemMemberKind::Function,
                            "IsType" => item.member.kind == ty::ItemMemberKind::Type,
                            _ => false,
                        };
                        return HirPredicate::Literal(answer);
                    }
                }
                HirPredicate::Property {
                    of: self.predicate_operand(ty, subst),
                    name: name.to_string(),
                    span: *span,
                }
            }
            PredicateExpr::Compare {
                ty,
                prop,
                op,
                value,
                ..
            } => HirPredicate::Compare {
                of: self.predicate_operand(ty, subst),
                prop: prop.to_string(),
                op: *op,
                value: *value,
            },
            PredicateExpr::Satisfies { ty, iface, .. } => HirPredicate::Satisfies {
                of: self.predicate_operand(ty, subst),
                iface: self.predicate_operand(iface, subst),
            },
            // Phase 54 §2.4/§2.10: a const comparison — each operand is a const
            // parameter or an integer literal, evaluated at monomorphization.
            PredicateExpr::ConstCompare {
                left, op, right, ..
            } => {
                use ty::PredOperandClass as Class;
                let lc = ty::classify_predicate_operand(self.res, self.defs, left);
                let rc = ty::classify_predicate_operand(self.res, self.defs, right);
                if lc == Class::Type && rc == Class::Type {
                    // Phase 42 rev 26: identity between two types.
                    return HirPredicate::TypeIdentity {
                        left: self.predicate_operand(left, subst),
                        right: self.predicate_operand(right, subst),
                        negate: matches!(op, ast::BinOp::Ne),
                    };
                }
                HirPredicate::ConstCompare {
                    left: self.const_pred_operand(left),
                    op: *op,
                    right: self.const_pred_operand(right),
                }
            }
            PredicateExpr::Apply { name, args, .. } => {
                let Some(def) = self.res.predicate_defs.get(name).copied() else {
                    return HirPredicate::Literal(false);
                };
                let Some((generics, formula)) =
                    self.check.tables.predicate_decls.get(&def).cloned()
                else {
                    return HirPredicate::Literal(false);
                };
                let mut inner: HashMap<DefId, PredOperand> = HashMap::new();
                for (param, arg) in generics.iter().zip(args.iter()) {
                    let op = self.predicate_operand(arg, subst);
                    inner.insert(*param, op);
                }
                self.lower_predicate(&formula, &inner)
            }
        }
    }

    /// Phase 55 §2.3 item 6: the arm a `when` over an item handle selects in the
    /// member being lowered (`Some(None)` is the `else`), or `None` when a
    /// predicate is not a literal here (the checker then checked every arm).
    fn item_when_selection(
        &mut self,
        arms: &[(PredicateExpr, ast::Block)],
    ) -> Option<Option<usize>> {
        if self.item_stack.is_empty() {
            return None;
        }
        for (index, (predicate, _)) in arms.iter().enumerate() {
            match self.lower_predicate(predicate, &HashMap::new()) {
                HirPredicate::Literal(true) => return Some(Some(index)),
                HirPredicate::Literal(false) => {}
                _ => return None,
            }
        }
        Some(None)
    }

    /// Resolves a predicate operand to a generic parameter or a concrete type.
    fn predicate_operand(
        &mut self,
        ty: &ast::TypeRef,
        subst: &HashMap<DefId, PredOperand>,
    ) -> PredOperand {
        if let ast::TypeRefKind::Path { segments } = &ty.kind {
            if segments.len() == 1 && segments[0].args.is_empty() {
                if let Some(def) = self.res.def_of(ty.id) {
                    if self.defs.get(def).kind == DefKind::GenericParam {
                        // A `for type` loop variable is bound to a concrete type
                        // while its body is unrolled.
                        if let Some(&param_ty) = self.check.tables.param_tys.get(&def) {
                            if let Some(&elem) = self.comptime_subst.get(&param_ty) {
                                return PredOperand::Ty(self.check.cx.resolve(elem));
                            }
                        }
                        if let Some(op) = subst.get(&def) {
                            return *op;
                        }
                        return PredOperand::Param(def);
                    }
                }
            }
        }
        PredOperand::Ty(self.check.cx.resolve(self.ty_of(ty.id)))
    }

    fn lower_call(
        &mut self,
        callee: &ast::Expr,
        args: &[ast::Expr],
        ty: TyId,
        node: NodeId,
        span: span::Span,
    ) -> Expr {
        if let ast::ExprKind::Field { base, name, .. } = &callee.kind {
            if let [index] = args {
                if matches!(name.as_ref(), "col" | "row")
                    && matches!(
                        self.check
                            .cx
                            .kind(self.check.cx.resolve(self.ty_of(base.id))),
                        TyKind::Matrix(..)
                    )
                {
                    if name.as_ref() == "col" {
                        return Expr::Index {
                            base: Box::new(self.lower_expr(base)),
                            index: Box::new(self.lower_expr(index)),
                            ty,
                        };
                    }
                    return self.lower_matrix_row(base, index, ty);
                }
            }
        }
        // Explicit-type-argument construction: `Query<read Position>()`.
        if let ast::ExprKind::TypeRef(type_ref) = &callee.kind {
            // Phase 22 rev 6: a member form `Type.member<T,…>(args)` was
            // resolved to an associated-function call by the checker
            // (`method_calls`), so it is a call, not a constructor.
            if let Some(&mdef) = self.check.method_calls.get(&node) {
                let params = self
                    .check
                    .tables
                    .fn_sigs
                    .get(&mdef)
                    .map(|sig| sig.params.clone())
                    .unwrap_or_default();
                let lowered = self.lower_args_coerced(args, &params);
                return Expr::Call {
                    callee: Callee::Direct {
                        def: mdef,
                        substs: self
                            .check
                            .call_substs
                            .get(&node)
                            .cloned()
                            .unwrap_or_default(),
                    },
                    args: lowered,
                    ty,
                    span,
                };
            }
            // Phase 22 rev N: an explicit-type-argument call whose callee is a
            // type-reference resolving to a *value* (`size_of<i32>()`,
            // `f<i32>(x)`) rather than a type. A function lowers to a direct call
            // (no receiver); a builtin type-op reuses the type-as-receiver
            // lowering with the supplied type argument.
            if let Some(def) = self.res.def_of(type_ref.id) {
                match self.defs.get(def).kind {
                    DefKind::Fn => {
                        let substs = self
                            .check
                            .call_substs
                            .get(&callee.id)
                            .cloned()
                            .unwrap_or_default();
                        let params = self
                            .check
                            .tables
                            .fn_sigs
                            .get(&def)
                            .map(|s| s.params.clone())
                            .unwrap_or_default();
                        let lowered = self.lower_args_coerced(args, &params);
                        return Expr::Call {
                            callee: Callee::Direct { def, substs },
                            args: lowered,
                            ty,
                            span,
                        };
                    }
                    DefKind::BuiltinFn => {
                        if let ast::TypeRefKind::Path { segments } = &type_ref.kind {
                            if let Some(segment) = segments.last() {
                                if let Some(first) = segment.args.first() {
                                    let of = self.ty_of(first.id);
                                    if let Some(expr) = self.lower_type_member(
                                        segment.name.as_ref(),
                                        of,
                                        args,
                                        ty,
                                        span,
                                    ) {
                                        return expr;
                                    }
                                }
                            }
                        }
                        return self.error_expr(ty);
                    }
                    // Phase 50 P50-I3-R1: `x.cast<U>()` on a *binding* receiver.
                    // The address-preserving re-typing is an ABI-equal retag (both
                    // `Ptr<T>` and `NonNull<T>` are raw addresses), so it reuses
                    // the `Distinct` retag node with the receiver as its operand.
                    DefKind::Local | DefKind::Param | DefKind::Static | DefKind::Global => {
                        if let Some(local) = self.local_of(def) {
                            let recv_ty = self.local_decl_ty(local);
                            let mut value = self.local_expr(local, recv_ty);
                            // Phase 50 P50-I3-R1: a *projected* receiver
                            // (`self.ptr.cast<U>()`) reads the field path the
                            // checker resolved, not the base binding.
                            if let Some(fields) =
                                self.check.value_receiver_fields.get(&node).cloned()
                            {
                                for (field, field_ty) in fields {
                                    value = Expr::Field {
                                        base: Box::new(value),
                                        field,
                                        ty: field_ty,
                                        span,
                                    };
                                }
                            }
                            return Expr::Distinct {
                                value: Box::new(value),
                                ty,
                            };
                        }
                        return self.error_expr(ty);
                    }
                    _ => {}
                }
            }
            let ctor_ty = self.check.cx.resolve(self.ty_of(callee.id));
            match self.check.cx.kind(ctor_ty).clone() {
                TyKind::Struct(def, _) | TyKind::Class(def, _) => {
                    let lowered = args.iter().map(|a| self.lower_expr(a)).collect();
                    return Expr::StructCtor {
                        def,
                        args: lowered,
                        ty,
                        span,
                    };
                }
                // `TypeSet<A, B>()` lower to the slice of element `TypeId`s.
                TyKind::TypeSet(elems) => return self.lower_type_set_lit(&elems, ty, span),
                // Explicit `vec<T, N>(…)` / `simd<T, N>(…)` lower like the
                // alias/`simd(…)` forms.
                TyKind::Vector(_, _) => {
                    let lowered = args.iter().map(|a| self.lower_expr(a)).collect();
                    return self.lower_vector_ctor(args, lowered, ty);
                }
                TyKind::Simd(_, _) => {
                    let lowered = args.iter().map(|a| self.lower_expr(a)).collect();
                    return Expr::VecCtor {
                        args: lowered,
                        splat: false,
                        ty,
                    };
                }
                TyKind::Matrix(..) => {
                    let lowered = args.iter().map(|a| self.lower_expr(a)).collect();
                    return self.lower_matrix_ctor(args, lowered, ty);
                }
                _ => return self.error_expr(ty),
            }
        }
        // Phase 48 I2: a qualified extension call
        // (`Name.method(receiver, …)`) carries its receiver as the explicit
        // first argument; the qualifier names the extension, not a value, so it
        // must skip the ordinary receiver/type-receiver special cases.
        if self.check.qualified_extension_calls.contains(&node) {
            if let (Some(&def), Some((receiver, rest))) =
                (self.check.method_calls.get(&node), args.split_first())
            {
                let params = self
                    .check
                    .tables
                    .fn_sigs
                    .get(&def)
                    .map(|s| s.params.clone())
                    .unwrap_or_default();
                let arg_params = params.get(1..).unwrap_or(&[]);
                let mut lowered = vec![self.lower_expr(receiver)];
                lowered.extend(self.lower_args_coerced(rest, arg_params));
                return Expr::Call {
                    callee: Callee::Direct {
                        def,
                        substs: self
                            .check
                            .call_substs
                            .get(&node)
                            .cloned()
                            .unwrap_or_default(),
                    },
                    args: lowered,
                    ty,
                    span,
                };
            }
        }
        // Type-as-receiver: `T.member(args)` (no `::`).
        if let ast::ExprKind::Field { base, name, .. } = &callee.kind {
            if self.is_type_receiver(base) {
                let of = self.check.cx.resolve(self.ty_of(base.id));
                let member = name.to_string();
                if let Some(expr) = self.lower_type_member(&member, of, args, ty, span) {
                    return expr;
                }
            } else if name.as_ref() == "underlying" && args.is_empty() {
                // Value receiver: `x.underlying()` unwraps a `distinct` value.
                return Expr::Distinct {
                    value: Box::new(self.lower_expr(base)),
                    ty,
                };
            } else if name.as_ref() == "get_unchecked" && args.len() == 1 {
                return Expr::IndexUnchecked {
                    base: Box::new(self.lower_expr(base)),
                    index: Box::new(self.lower_expr(&args[0])),
                    ty,
                };
            } else if matches!(name.as_ref(), "get" | "set")
                && matches!(
                    self.check
                        .cx
                        .kind(self.check.cx.resolve(self.ty_of(base.id)))
                        .clone(),
                    TyKind::Pinned(_)
                )
            {
                let elem = match self
                    .check
                    .cx
                    .kind(self.check.cx.resolve(self.ty_of(base.id)))
                    .clone()
                {
                    TyKind::Pinned(e) => e,
                    _ => ty,
                };
                let value = Box::new(self.lower_expr(base));
                return match name.as_ref() {
                    "get" => Expr::PtrRead { value, elem, ty },
                    _ => match args.first() {
                        Some(stored) => {
                            let stored = Box::new(self.lower_expr(stored));
                            Expr::PtrWrite {
                                value,
                                stored,
                                elem,
                                ty,
                            }
                        }
                        None => self.error_expr(ty),
                    },
                };
            } else if matches!(
                name.as_ref(),
                "load" | "store" | "fetch_add" | "fetch_sub" | "compare_exchange"
            ) && self.atomic_elem(base).is_some()
            {
                let elem = self.atomic_elem(base).unwrap_or(ty);
                let op = match name.as_ref() {
                    "store" => AtomicOp::Store,
                    "fetch_add" => AtomicOp::FetchAdd,
                    "fetch_sub" => AtomicOp::FetchSub,
                    "compare_exchange" => AtomicOp::CompareExchange,
                    _ => AtomicOp::Load,
                };
                // §20: `load` reads, `store`/`fetch_add`/`fetch_sub` take one value, and
                // the compare-exchange takes the expected value and then the desired one.
                let takes_value = !matches!(op, AtomicOp::Load);
                let (value, expected) = if matches!(op, AtomicOp::CompareExchange) {
                    let expected = args.first().map(|arg| Box::new(self.lower_expr(arg)));
                    let desired = args.get(1).map(|arg| Box::new(self.lower_expr(arg)));
                    (desired, expected)
                } else if takes_value {
                    (args.first().map(|arg| Box::new(self.lower_expr(arg))), None)
                } else {
                    (None, None)
                };
                let order =
                    self.atomic_order(args.get(if matches!(op, AtomicOp::CompareExchange) {
                        2
                    } else if takes_value {
                        1
                    } else {
                        0
                    }));
                return Expr::Atomic {
                    op,
                    place: Box::new(self.lower_expr(base)),
                    value,
                    expected,
                    order,
                    elem,
                    ty,
                };
            } else if matches!(name.as_ref(), "read" | "write")
                && self.shared_receiver(base).is_some()
            {
                if let Some(callback) = args.first() {
                    self.protected_maps.section(base, callback, self.res);
                }
                // The receiver's policy argument picks the runtime lock (Phase 47 §19).
                let (of, policy) = self
                    .shared_receiver(base)
                    .unwrap_or((ty, SyncPolicy::Mutex));
                let write = name.as_ref() == "write";
                let closure = match args.first() {
                    Some(arg) => Box::new(self.lower_expr(arg)),
                    None => Box::new(self.error_expr(ty)),
                };
                return Expr::CriticalSection {
                    base: Box::new(self.lower_expr(base)),
                    closure,
                    write,
                    policy,
                    of,
                    ty,
                };
            } else if matches!(
                name.as_ref(),
                "address" | "is_null" | "raw_read" | "raw_write" | "raw_offset"
            ) && matches!(
                self.check
                    .cx
                    .kind(self.check.cx.resolve(self.ty_of(base.id)))
                    .clone(),
                TyKind::Ptr(_) | TyKind::NonNull(_) | TyKind::Pinned(_) | TyKind::AlignedPtr(_, _)
            ) {
                let elem = match self
                    .check
                    .cx
                    .kind(self.check.cx.resolve(self.ty_of(base.id)))
                    .clone()
                {
                    TyKind::Ptr(e) | TyKind::NonNull(e) | TyKind::Pinned(e) => e,
                    TyKind::AlignedPtr(e, _) => e,
                    _ => ty,
                };
                let value = Box::new(self.lower_expr(base));
                return match name.as_ref() {
                    "address" => Expr::PtrAddress { value, ty },
                    "is_null" => {
                        let i64_ty = self.check.cx.i64_id();
                        Expr::Binary {
                            op: BinOp::Eq,
                            lhs: Box::new(Expr::PtrAddress { value, ty: i64_ty }),
                            rhs: Box::new(Expr::Const(Const::Int(0), i64_ty)),
                            ty,
                        }
                    }
                    "raw_read" => Expr::PtrRead { value, elem, ty },
                    "raw_write" => match args.first() {
                        Some(stored) => {
                            let stored = Box::new(self.lower_expr(stored));
                            Expr::PtrWrite {
                                value,
                                stored,
                                elem,
                                ty,
                            }
                        }
                        None => self.error_expr(ty),
                    },
                    _ => match args.first() {
                        Some(index) => {
                            let index = Box::new(self.lower_expr(index));
                            Expr::PtrOffset {
                                value,
                                index,
                                elem,
                                ty,
                            }
                        }
                        None => self.error_expr(ty),
                    },
                };
            } else if matches!(
                name.as_ref(),
                "len" | "capacity" | "get" | "set" | "get_unchecked" | "push"
            ) && matches!(
                self.check
                    .cx
                    .kind(self.check.cx.resolve(self.ty_of(base.id)))
                    .clone(),
                TyKind::RawColumn(_)
            ) {
                let base_e = Box::new(self.lower_expr(base));
                return match name.as_ref() {
                    "len" | "capacity" => Expr::Len { value: base_e, ty },
                    "get" => Expr::Index {
                        base: base_e,
                        index: Box::new(self.lower_expr(&args[0])),
                        ty,
                    },
                    "get_unchecked" => Expr::IndexUnchecked {
                        base: base_e,
                        index: Box::new(self.lower_expr(&args[0])),
                        ty,
                    },
                    // P41.3.9: the stored value is consumed (moved), not copied.
                    "push" => Expr::ColumnPush {
                        base: base_e,
                        value: Box::new(self.consumed_value(&args[0])),
                        ty,
                    },
                    _ => Expr::IndexSet {
                        base: base_e,
                        index: Box::new(self.lower_expr(&args[0])),
                        value: Box::new(self.consumed_value(&args[1])),
                        unchecked: false,
                        replaces: None,
                        store_back: false,
                        ty,
                    },
                };
            } else if matches!(
                name.as_ref(),
                "len"
                    | "contains"
                    | "union"
                    | "intersection"
                    | "difference"
                    | "is_subset_of"
                    | "intersects"
            ) && matches!(
                self.check
                    .cx
                    .kind(self.check.cx.resolve(self.ty_of(base.id)))
                    .clone(),
                TyKind::TypeSet(_)
            ) {
                let elems = match self
                    .check
                    .cx
                    .kind(self.check.cx.resolve(self.ty_of(base.id)))
                    .clone()
                {
                    TyKind::TypeSet(e) => e,
                    _ => Vec::new(),
                };
                return match name.as_ref() {
                    "len" => Expr::Len {
                        value: Box::new(self.lower_expr(base)),
                        ty,
                    },
                    "contains" => {
                        let i64ty = self.check.cx.i64_id();
                        let lhs = Box::new(self.lower_expr(&args[0]));
                        let mut tree: Option<Expr> = None;
                        for elem in &elems {
                            let cmp = Expr::Binary {
                                op: BinOp::Eq,
                                lhs: lhs.clone(),
                                rhs: Box::new(Expr::TypeIdOf {
                                    of: *elem,
                                    ty: i64ty,
                                }),
                                ty,
                            };
                            tree = Some(match tree {
                                None => cmp,
                                Some(prev) => Expr::Binary {
                                    op: BinOp::Or,
                                    lhs: Box::new(prev),
                                    rhs: Box::new(cmp),
                                    ty,
                                },
                            });
                        }
                        tree.unwrap_or(Expr::Const(Const::Bool(false), ty))
                    }
                    "union" | "intersection" | "difference" => {
                        let result = match self.check.cx.kind(self.check.cx.resolve(ty)).clone() {
                            TyKind::TypeSet(e) => e,
                            _ => Vec::new(),
                        };
                        self.lower_type_set_lit(&result, ty, span)
                    }
                    "is_subset_of" => {
                        let other = self.type_set_elems(&args[0]);
                        let ok = elems.iter().all(|e| other.contains(e));
                        Expr::Const(Const::Bool(ok), ty)
                    }
                    _ => {
                        let other = self.type_set_elems(&args[0]);
                        let ok = elems.iter().any(|e| other.contains(e));
                        Expr::Const(Const::Bool(ok), ty)
                    }
                };
            }
        }
        // CR-ast-02: `name::<T>(...)` is gone (E3510), so a call always has a
        // real callee and no explicit type arguments.
        let (callee, explicit_args): (&ast::Expr, Option<&[ast::TypeRef]>) = (callee, None);
        // Method call `base.m(args)`: lower the receiver as the first argument.
        if let ast::ExprKind::Field { base, name, .. } = &callee.kind {
            // The built-in `string.clone` (Phase 03 §5.10).
            if name.as_ref() == "clone" && args.is_empty() {
                let base_ty = self.check.cx.resolve(self.ty_of(base.id));
                if matches!(self.check.cx.kind(base_ty), TyKind::Str) {
                    return Expr::StringClone {
                        value: Box::new(self.lower_expr(base)),
                        ty,
                        span: callee.span,
                    };
                }
            }
            // Dynamic (virtual) dispatch takes precedence over static binding.
            if let Some(&slot) = self.check.virtual_calls.get(&node) {
                let receiver = self.lower_expr(base);
                let params = self.class_method_params(self.ty_of(base.id), name);
                let mut lowered = vec![receiver];
                lowered.extend(self.lower_args_coerced(args, &params));
                return Expr::Call {
                    callee: Callee::Virtual {
                        slot,
                        place: self.check.place_calls.contains(&node),
                    },
                    args: lowered,
                    ty,
                    span,
                };
            }
            // Interface-value dynamic dispatch.
            if let Some(&slot) = self.check.interface_calls.get(&node) {
                let receiver = self.lower_expr(base);
                let params = self.interface_method_params(self.ty_of(base.id), name);
                let mut lowered = vec![receiver];
                lowered.extend(self.lower_args_coerced(args, &params));
                let arg_access: Vec<HirAccess> = self
                    .check
                    .interface_arg_access
                    .get(&node)
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .map(hir_access)
                    .collect();
                return Expr::Call {
                    callee: Callee::Interface {
                        slot,
                        arg_access,
                        place: self.check.place_calls.contains(&node),
                    },
                    args: lowered,
                    ty,
                    span,
                };
            }
            if let Some(&def) = self.check.method_calls.get(&node) {
                let params = self
                    .check
                    .tables
                    .fn_sigs
                    .get(&def)
                    .map(|s| s.params.clone())
                    .unwrap_or_default();
                self.protected_maps.map_call(base, def, self.defs);
                // Phase 48 rev 9: an associated function (`Type.name(args)`) has
                // no receiver, so the lowered call carries only the arguments.
                let (mut lowered, arg_params) = if self.check.tables.static_methods.contains(&def) {
                    (Vec::new(), params.as_slice())
                } else {
                    // Phase 48 §5.5/Phase 50 §3.4: an extension declared on an
                    // *interface* receiver pattern is called on a concrete
                    // implementer, so the receiver is wrapped into an interface
                    // value exactly as an interface-typed argument is.
                    let receiver = self.lower_expr(base);
                    let receiver = self.maybe_wrap_interface(receiver, params.first().copied());
                    (vec![receiver], params.get(1..).unwrap_or(&[]))
                };
                lowered.extend(self.lower_args_coerced(args, arg_params));
                return Expr::Call {
                    callee: Callee::Direct {
                        def,
                        substs: self
                            .check
                            .call_substs
                            .get(&node)
                            .cloned()
                            .unwrap_or_default(),
                    },
                    args: lowered,
                    ty,
                    span,
                };
            }
            // Bound method on a generic parameter (`value.m()` where `T: I`).
            if let Some((param, _iface, name)) = self.check.bound_calls.get(&node).cloned() {
                // Phase 52 rev 2: `T.name(args)` for a receiver-less bound method passes no receiver.
                if self.check.static_bound_calls.contains(&node) {
                    let arg_params: Vec<TyId> = self
                        .check
                        .tables
                        .interfaces
                        .get(&_iface)
                        .and_then(|info| info.methods.iter().find(|m| m.name == name).cloned())
                        .map(|im| im.sig.params.clone())
                        .unwrap_or_default();
                    let lowered = self.lower_args_coerced(args, &arg_params);
                    return Expr::Call {
                        callee: Callee::Bound { param, name },
                        args: lowered,
                        ty,
                        span,
                    };
                }
                let receiver = self.lower_expr(base);
                // The contract's own signatures supply the parameter types, so
                // a concrete argument for an interface-typed parameter
                // (`hash(read self, write hasher: Hasher)`) is wrapped exactly
                // like a direct call's argument. Without this the callee is
                // handed the concrete value where it expects an interface fat
                // pointer (the 2026-09-29 `Hashable` slice found the runtime
                // crash).
                let arg_params: Vec<TyId> = self
                    .check
                    .tables
                    .interfaces
                    .get(&_iface)
                    .and_then(|info| info.methods.iter().find(|m| m.name == name).cloned())
                    .map(|im| im.sig.params.get(1..).unwrap_or(&[]).to_vec())
                    .unwrap_or_default();
                let mut lowered = vec![receiver];
                lowered.extend(self.lower_args_coerced(args, &arg_params));
                return Expr::Call {
                    callee: Callee::Bound { param, name },
                    args: lowered,
                    ty,
                    span,
                };
            }
            // Interface default method instantiated for a concrete receiver.
            if let Some((def, for_type, method_substs)) =
                self.check.default_calls.get(&node).cloned()
            {
                let receiver = self.lower_expr(base);
                let params: Vec<TyId> = self
                    .check
                    .tables
                    .fn_sigs
                    .get(&def)
                    .map(|s| s.params.get(1..).unwrap_or(&[]).to_vec())
                    .unwrap_or_default();
                let mut lowered = vec![receiver];
                lowered.extend(self.lower_args_coerced(args, &params));
                return Expr::Call {
                    callee: Callee::Default {
                        def,
                        for_type,
                        method_substs,
                    },
                    args: lowered,
                    ty,
                    span,
                };
            }
        }
        let lowered_args: Vec<Expr> = args.iter().map(|a| self.lower_expr(a)).collect();
        // Explicit overload group: call the member selected by type checking.
        if let Some(&def) = self.check.call_targets.get(&node) {
            let substs = self
                .check
                .call_substs
                .get(&callee.id)
                .cloned()
                .unwrap_or_default();
            return Expr::Call {
                callee: Callee::Direct { def, substs },
                args: lowered_args,
                ty,
                span,
            };
        }
        if let ast::ExprKind::Path(_) = &callee.kind {
            // Phase 55 §2.3 item 5: `c(args)` calls the current member.
            let member = self
                .item_of_handle(callee)
                .map(|context| context.member.def);
            if let Some(def) = member.or_else(|| self.res.def_of(callee.id)) {
                match self.defs.get(def).kind {
                    DefKind::Struct | DefKind::Class => {
                        return Expr::StructCtor {
                            def,
                            args: lowered_args,
                            ty,
                            span,
                        };
                    }
                    DefKind::Fn => {
                        // Section 2.28: a call to a bodyless `extern(public)` import goes
                        // through the address of its linker symbol with the wire
                        // projection of a public function pointer.
                        if self
                            .check
                            .tables
                            .extern_fns
                            .get(&def)
                            .is_some_and(|i| i.abi == ast::ExternAbi::Public && i.is_import)
                        {
                            let callee_ty = self.ty_of(callee.id);
                            return Expr::Call {
                                callee: Callee::Indirect(Box::new(Expr::FnRef {
                                    def,
                                    substs: GenericArgs::types_only(Vec::new()),
                                    ty: callee_ty,
                                })),
                                args: lowered_args,
                                ty,
                                span,
                            };
                        }
                        let substs = self
                            .check
                            .call_substs
                            .get(&callee.id)
                            .cloned()
                            .unwrap_or_default();
                        // Coerce concrete arguments to interface parameters.
                        let params = self
                            .check
                            .tables
                            .fn_sigs
                            .get(&def)
                            .map(|s| s.params.clone())
                            .unwrap_or_default();
                        let coerced = self.lower_args_coerced(args, &params);
                        return Expr::Call {
                            callee: Callee::Direct { def, substs },
                            args: coerced,
                            ty,
                            span,
                        };
                    }
                    DefKind::BuiltinVariant => {
                        // `none(mask)` is the mask test (the value form `none` is
                        // handled as the Optional literal elsewhere).
                        let name = self.defs.get(def).name.to_string();
                        if name == "none" && args.len() == 1 {
                            let value = self.lower_expr(&args[0]);
                            return Expr::MaskTest {
                                op: MaskTestOp::None,
                                value: Box::new(value),
                                ty,
                            };
                        }
                        let _ = ty;
                    }
                    DefKind::BuiltinFn => {
                        let name = self.defs.get(def).name.to_string();
                        if let Some(targs) = explicit_args {
                            if let Some(first) = targs.first() {
                                let of = self.check.cx.resolve(self.ty_of(first.id));
                                if let Some(expr) =
                                    self.lower_type_member(&name, of, args, ty, span)
                                {
                                    return expr;
                                }
                            }
                        }
                        if (name == "widen" || name == "narrow") && args.len() == 1 {
                            return Expr::Convert {
                                value: Box::new(self.lower_expr(&args[0])),
                                ty,
                            };
                        }
                        if (name == "saturating_add" || name == "saturating_sub") && args.len() == 2
                        {
                            return Expr::Saturating {
                                sub: name == "saturating_sub",
                                lhs: Box::new(self.lower_expr(&args[0])),
                                rhs: Box::new(self.lower_expr(&args[1])),
                                ty,
                            };
                        }
                        // Phase 47 §21.1: the modular combines.
                        if (name == "wrapping_add" || name == "wrapping_mul") && args.len() == 2 {
                            return Expr::Wrapping {
                                mul: name == "wrapping_mul",
                                lhs: Box::new(self.lower_expr(&args[0])),
                                rhs: Box::new(self.lower_expr(&args[1])),
                                ty,
                            };
                        }
                        if (name == "size_of" || name == "align_of") && args.len() == 1 {
                            let of = self.ty_of(args[0].id);
                            return Expr::LayoutOf {
                                of,
                                is_align: name == "align_of",
                                ty,
                            };
                        }
                        if name == "typeid_of" && args.len() == 1 {
                            let of = self.check.cx.resolve(self.ty_of(args[0].id));
                            return Expr::TypeIdOf { of, ty };
                        }
                        if name == "type_name_of" && args.len() == 1 {
                            let of = self.check.cx.resolve(self.ty_of(args[0].id));
                            return Expr::TypeNameOf { of, ty };
                        }
                        if name == "pack_access" && args.is_empty() {
                            return Expr::PackAccess { ty };
                        }
                        if name == "from_raw_parts" && args.len() == 2 {
                            let i64ty = self.check.cx.i64_id();
                            let addr = Expr::PtrAddress {
                                value: Box::new(self.lower_expr(&args[0])),
                                ty: i64ty,
                            };
                            return Expr::SliceFromParts {
                                ptr: Box::new(addr),
                                len: Box::new(self.lower_expr(&args[1])),
                                ty,
                            };
                        }
                        if name == "pin" && args.len() == 1 {
                            let of = self.check.cx.resolve(self.ty_of(args[0].id));
                            return Expr::Pin {
                                value: Box::new(self.lower_expr(&args[0])),
                                of,
                                ty,
                            };
                        }
                        if name == "unpin" && args.len() == 1 {
                            let elem = match self
                                .check
                                .cx
                                .kind(self.check.cx.resolve(self.ty_of(args[0].id)))
                                .clone()
                            {
                                TyKind::Pinned(e) => e,
                                _ => ty,
                            };
                            // `unpin(move pinned)` (Phase 40): the `Pinned<T>`
                            // handle is consumed, unlike `Pinned::get`, which is
                            // also a `PtrRead` but borrows.
                            let handle_ty = self.ty_of(args[0].id);
                            return Expr::PtrRead {
                                value: Box::new(Expr::Move {
                                    value: Box::new(self.lower_expr(&args[0])),
                                    ty: handle_ty,
                                }),
                                elem,
                                ty,
                            };
                        }
                        if name == "relocate" && args.len() == 1 {
                            let of = self.check.cx.resolve(self.ty_of(args[0].id));
                            return Expr::Relocate {
                                value: Box::new(self.lower_expr(&args[0])),
                                of,
                                ty,
                            };
                        }
                        if name == "address_of" && args.len() == 1 {
                            return Expr::AddressOf {
                                value: Box::new(self.lower_expr(&args[0])),
                                ty,
                            };
                        }
                        // Phase 41 rev 13 (BLK-3 slice 1): `place(p)` binds the
                        // pointee; the checker keeps it out of every value position,
                        // so the place binding is its only consumer.
                        // Phase 42 rev 25: the message is the literal the checker required.
                        if name == "compile_error" && args.len() == 1 {
                            if let ast::ExprKind::Literal(Literal::Str(message)) = &args[0].kind {
                                return Expr::CompileError {
                                    message: message.clone(),
                                    span,
                                    ty,
                                };
                            }
                        }
                        if name == "place" && args.len() == 1 {
                            return Expr::Place {
                                value: Box::new(self.lower_expr(&args[0])),
                                ty,
                            };
                        }
                        if let Some(expr) = self.lower_simd_builtin(&name, args, ty) {
                            return expr;
                        }
                        if let Some(expr) = self.lower_component_math(&name, args, ty) {
                            return expr;
                        }
                        if let Some(expr) = self.lower_vec_math_builtin(&name, args, ty) {
                            return expr;
                        }
                        if is_vec_ctor_name(&name) {
                            return self.lower_vector_ctor(args, lowered_args, ty);
                        }
                        if is_mat_ctor_name(&name) {
                            return self.lower_matrix_ctor(args, lowered_args, ty);
                        }
                        if name == "println" && args.len() == 1 {
                            // Phase 20 §13 item 6: `println` of a scalar, `bool` or
                            // `string` prints it through the scalar helper and then a
                            // line break. A value outside that set still goes through
                            // the template formatter (E2005 at level 0 of the no-GC
                            // mode, because that formatter allocates).
                            let arg_ty = self.check.cx.resolve(self.ty_of(args[0].id));
                            let scalar_helper = matches!(
                                self.check.cx.kind(arg_ty),
                                TyKind::Str
                                    | TyKind::Bool
                                    | TyKind::Int(_)
                                    | TyKind::Uint(_)
                                    | TyKind::Float(_)
                            );
                            if scalar_helper {
                                return Expr::Call {
                                    callee: Callee::BuiltinPrintln,
                                    args: lowered_args,
                                    ty,
                                    span,
                                };
                            }
                            let str_ty = self.check.cx.str_id();
                            let mut parts = lowered_args;
                            parts.push(Expr::Const(
                                Const::Str(
                                    "
"
                                    .into(),
                                ),
                                str_ty,
                            ));
                            let formatted = Expr::Format {
                                parts,
                                ty: str_ty,
                                span,
                            };
                            return Expr::Call {
                                callee: Callee::BuiltinPrint,
                                args: vec![formatted],
                                ty,
                                span,
                            };
                        }
                        if name == "print" && args.len() == 1 {
                            // `print` shares the frozen Phase 07 §4.8 textual-form
                            // surface with template interpolation (§4.9): a value
                            // that is not one of §4.9's scalar helpers routes
                            // through the *same* formatter the `${x}` template
                            // builds, so both backends reuse their existing
                            // interpolation path rather than a print-specific one.
                            let arg_ty = self.check.cx.resolve(self.ty_of(args[0].id));
                            let scalar_helper = matches!(
                                self.check.cx.kind(arg_ty),
                                TyKind::Str
                                    | TyKind::Bool
                                    | TyKind::Int(_)
                                    | TyKind::Uint(_)
                                    | TyKind::Float(_)
                            );
                            if !scalar_helper {
                                let str_ty = self.check.cx.str_id();
                                let formatted = Expr::Format {
                                    parts: lowered_args,
                                    ty: str_ty,
                                    span,
                                };
                                return Expr::Call {
                                    callee: Callee::BuiltinPrint,
                                    args: vec![formatted],
                                    ty,
                                    span,
                                };
                            }
                        }
                        return Expr::Call {
                            callee: Callee::BuiltinPrint,
                            args: lowered_args,
                            ty,
                            span,
                        };
                    }
                    _ => {}
                }
            }
        }
        Expr::Call {
            callee: Callee::Indirect(Box::new(self.lower_expr(callee))),
            args: lowered_args,
            ty,
            span,
        }
    }

    /// Lowers call arguments, coercing concrete values to interface parameters.
    fn lower_args_coerced(&mut self, args: &[ast::Expr], params: &[TyId]) -> Vec<Expr> {
        let mut out = Vec::new();
        for (index, arg) in args.iter().enumerate() {
            let lowered = self.lower_expr(arg);
            let target = params.get(index).copied();
            out.push(self.maybe_wrap_argument(lowered, target));
        }
        out
    }

    /// Wraps a call argument into its parameter's optional (`T` into `T?`) or
    /// interface value. The optional wrap applies only to a concrete parameter: a
    /// generic callee's `T?` is wrapped in MIR, where the call's generic arguments
    /// are known (`instantiated_params`), so the rule is applied once per site.
    fn maybe_wrap_argument(&mut self, value: Expr, target: Option<TyId>) -> Expr {
        let Some(target) = target else {
            return value;
        };
        if ty::is_concrete(&self.check.cx, target)
            && self.check.cx.wraps_into_optional(expr_type(&value), target)
        {
            let ty = self.check.cx.resolve(target);
            return Expr::MaybeCtor {
                some: true,
                value: Some(Box::new(value)),
                ty,
            };
        }
        self.maybe_wrap_interface(value, Some(target))
    }

    /// The parameter types of the class method `name` called on a receiver of static
    /// class type `recv` (receiver excluded), resolved through the static class and
    /// its bases. A subclass override has the same signature, so the static
    /// declaration is the source of truth. Empty when `recv` is not a class.
    fn class_method_params(&self, recv: TyId, name: &Symbol) -> Vec<TyId> {
        let recv = self.check.cx.resolve(recv);
        let TyKind::Class(class, _) = self.check.cx.kind(recv).clone() else {
            return Vec::new();
        };
        ty::find_concrete_method(self.check, class, name)
            .and_then(|method| self.check.tables.fn_sigs.get(&method))
            .map(|sig| sig.params.get(1..).unwrap_or(&[]).to_vec())
            .unwrap_or_default()
    }

    /// The parameter types of the interface method `name` called on a receiver of
    /// static type `recv`, receiver excluded; empty when `recv` is not an interface
    /// value. The contract's own signature is the source of truth for the arguments.
    fn interface_method_params(&self, recv: TyId, name: &Symbol) -> Vec<TyId> {
        let recv = self.check.cx.resolve(recv);
        let TyKind::Interface(iface, _) = self.check.cx.kind(recv).clone() else {
            return Vec::new();
        };
        self.check
            .tables
            .interfaces
            .get(&iface)
            .and_then(|info| info.methods.iter().find(|m| m.name == *name))
            .map(|m| m.sig.params.get(1..).unwrap_or(&[]).to_vec())
            .unwrap_or_default()
    }

    /// Wraps `value` in an interface fat pointer if the target type is an
    /// interface and the value is not already one.
    fn maybe_wrap_interface(&mut self, value: Expr, target: Option<TyId>) -> Expr {
        let Some(target) = target else {
            return value;
        };
        let target = self.check.cx.resolve(target);
        if let TyKind::Interface(iface, _) = self.check.cx.kind(target).clone() {
            let vty = self.check.cx.resolve(expr_type(&value));
            if !matches!(self.check.cx.kind(vty), TyKind::Interface(_, _)) {
                return Expr::InterfaceCtor {
                    value: Box::new(value),
                    iface,
                    ty: target,
                };
            }
        }
        value
    }

    /// Lowers a leading-`.` contextual enum value (Phase 51 §7.1). The checker
    /// resolved the name against the enum this position expects and recorded that
    /// enum as the node's type, so the variant is that name in *that* enum.
    fn lower_contextual_variant(&mut self, name: &Symbol, expr: &ast::Expr) -> Expr {
        let ty = self.ty_of(expr.id);
        let resolved = self.check.cx.resolve(ty);
        if let TyKind::Enum(def, _) = self.check.cx.kind(resolved).clone() {
            if let Some(variant) = ty::find_enum_variant(self.defs, &self.check.tables, def, name) {
                let payloads = self
                    .check
                    .tables
                    .variant_tys
                    .get(&variant)
                    .cloned()
                    .unwrap_or_default();
                if payloads.is_empty() {
                    return Expr::EnumCtor {
                        variant,
                        args: Vec::new(),
                        ty,
                    };
                }
            }
        }
        self.error_expr(ty)
    }

    fn lower_field(
        &mut self,
        base: &ast::Expr,
        name: &Symbol,
        ty: TyId,
        node: NodeId,
        span: span::Span,
    ) -> Expr {
        // Phase 33 §13: `target.<fact>` is a compile-time constant of the configured target.
        if let ast::ExprKind::Path(base_name) = &base.kind {
            if base_name.as_ref() == "target" && self.res.def_of(base.id).is_none() {
                match self.check.target_facts.fact(name.as_ref()) {
                    Some(target_facts::FactValue::Text(text)) => {
                        return Expr::Const(Const::Str(text), ty);
                    }
                    Some(target_facts::FactValue::Int(value)) => {
                        return Expr::Const(Const::Int(value), ty);
                    }
                    None => {}
                }
            }
        }
        // Phase 55 §2.1 item 4: `f.name` and `f.index` are compile-time
        // constants. (`f.Type` is a type and takes the type-receiver path below.)
        if let Some((_, field)) = self.field_of_handle(base) {
            match name.as_ref() {
                "name" => return Expr::Const(Const::Str(field.name.to_string()), ty),
                "index" => return Expr::Const(Const::Int(i64::from(field.index)), ty),
                _ => {}
            }
        }
        // Phase 55 §2.3 item 5: `c.name`, `c.IsFunction` and `c.IsType` are
        // compile-time constants. (`c.Type` is a type and takes the type-receiver
        // path below.)
        if let Some(item) = self.item_of_handle(base) {
            match name.as_ref() {
                "name" => {
                    return Expr::Const(Const::Str(item.member.name.to_string()), ty);
                }
                "IsFunction" => {
                    let is = item.member.kind == ty::ItemMemberKind::Function;
                    return Expr::Const(Const::Bool(is), ty);
                }
                "IsType" => {
                    let is = item.member.kind == ty::ItemMemberKind::Type;
                    return Expr::Const(Const::Bool(is), ty);
                }
                _ => {}
            }
        }
        // Phase 55 §2.3 item 3: `items.count` folds to its compile-time value,
        // exactly as `T.Size` folds. The base is the item set's name, not a
        // value, so it is not lowered.
        if let ast::ExprKind::Path(_) = &base.kind {
            if let Some(def) = self.res.def_of(base.id) {
                if self.defs.get(def).kind == DefKind::BuildInput && name.as_ref() == "count" {
                    let count = self
                        .check
                        .tables
                        .item_set_counts
                        .get(&def)
                        .copied()
                        .unwrap_or(0);
                    return Expr::Const(Const::Int(count), ty);
                }
            }
        }
        // Type-as-receiver property: `T.Size`, `T.Movable`, ….
        if self.is_type_receiver(base) {
            let of = self.check.cx.resolve(self.ty_of(base.id));
            // User-defined enum fieldless construction `Color.Red` (G07
            // core): a bare variant with no payload is the value; a
            // payload-carrying variant without a call was already rejected
            // during checking, so lowering yields `Error` here.
            if let TyKind::Enum(def, _) = self.check.cx.kind(of).clone() {
                if let Some(variant) =
                    ty::find_enum_variant(self.defs, &self.check.tables, def, name)
                {
                    let payloads = self
                        .check
                        .tables
                        .variant_tys
                        .get(&variant)
                        .cloned()
                        .unwrap_or_default();
                    if payloads.is_empty() {
                        return Expr::EnumCtor {
                            variant,
                            args: Vec::new(),
                            ty,
                        };
                    }
                    return self.error_expr(ty);
                }
            }
            return self.lower_type_property(name.as_ref(), of, ty);
        }
        // Phase 50 §3.3: a range endpoint member reads the `{ start, end }`
        // aggregate the sugar builds — field 0 for `start`, field 1 for `end`.
        if let Some(&(index, field_ty)) = self.check.range_fields.get(&node) {
            return Expr::TupleField {
                value: Box::new(self.lower_expr(base)),
                index,
                ty: field_ty,
                span,
            };
        }
        let base_ty = self.ty_of(base.id);
        let resolved = self.check.cx.resolve(base_ty);
        // An access-qualified pack element is a view of its inner type (ty checks the same).
        let resolved = match self.check.cx.kind(resolved).clone() {
            TyKind::PackElement(inner, _) => self.check.cx.resolve(inner),
            _ => resolved,
        };
        // Vector component access / swizzle (`v.x`, `v.zyx`).
        if let TyKind::Vector(_, lanes) = self.check.cx.kind(resolved).clone() {
            if let Some(sel) = ty::vec_swizzle_lanes(name.as_ref(), lanes) {
                return Expr::VecSwizzle {
                    value: Box::new(self.lower_expr(base)),
                    lanes: sel,
                    ty,
                };
            }
        }
        // Tuple element access `t.0`.
        if matches!(self.check.cx.kind(resolved), TyKind::Tuple(_)) {
            if let Ok(index) = name.parse::<u32>() {
                return Expr::TupleField {
                    value: Box::new(self.lower_expr(base)),
                    index,
                    ty,
                    span,
                };
            }
        }
        let field_def = match self.check.cx.kind(resolved).clone() {
            TyKind::Struct(def, _) | TyKind::Class(def, _) => {
                ty::find_field(self.check, def, name).map(|(fdef, _)| fdef)
            }
            _ => None,
        };
        match field_def {
            Some(field) => Expr::Field {
                base: Box::new(self.lower_expr(base)),
                field,
                ty,
                span,
            },
            None => self.error_expr(ty),
        }
    }

    /// Lowers the vector math built-ins by desugaring (design §11):
    /// Squared length uses the ordinary dot product. Norms rescale first.
    fn lower_vec_math_builtin(&mut self, name: &str, args: &[ast::Expr], ty: TyId) -> Option<Expr> {
        match name {
            "transpose" if args.len() == 1 => {
                let mty = self.ty_of(args[0].id);
                let (elem, rows, cols) = self.mat_shape(mty);
                let col_ty = self.matrix_col_ty(mty);
                let out_col = self.matrix_col_ty(ty);
                let (stmt, read) = self.lower_once(&args[0]);
                let mut out_cols = Vec::new();
                for j in 0..rows {
                    let mut lanes = Vec::new();
                    for i in 0..cols {
                        let col = Expr::MatColumn {
                            value: Box::new(read.clone()),
                            index: i as u32,
                            ty: col_ty,
                        };
                        lanes.push(Expr::VecSwizzle {
                            value: Box::new(col),
                            lanes: vec![j as u32],
                            ty: elem,
                        });
                    }
                    out_cols.push(Expr::VecCtor {
                        args: lanes,
                        splat: false,
                        ty: out_col,
                    });
                }
                let body = Expr::MatCtor { cols: out_cols, ty };
                Some(Expr::Block {
                    stmts: vec![stmt],
                    tail: Some(Box::new(body)),
                    ty,
                })
            }
            "cross" if args.len() == 2 => {
                let vt = self.ty_of(args[0].id);
                let elem = self.vec_elem(vt);
                let (sa, ra) = self.lower_once(&args[0]);
                let (sb, rb) = self.lower_once(&args[1]);
                let swizzle = |read: &Expr, lane: u32| Expr::VecSwizzle {
                    value: Box::new(read.clone()),
                    lanes: vec![lane],
                    ty: elem,
                };
                let mul = |ai: u32, bj: u32| Expr::Binary {
                    op: ast::BinOp::Mul,
                    lhs: Box::new(swizzle(&ra, ai)),
                    rhs: Box::new(swizzle(&rb, bj)),
                    ty: elem,
                };
                let sub = |l: Expr, r: Expr| Expr::Binary {
                    op: ast::BinOp::Sub,
                    lhs: Box::new(l),
                    rhs: Box::new(r),
                    ty: elem,
                };
                let x = sub(mul(1, 2), mul(2, 1));
                let y = sub(mul(2, 0), mul(0, 2));
                let z = sub(mul(0, 1), mul(1, 0));
                let body = Expr::VecCtor {
                    args: vec![x, y, z],
                    splat: false,
                    ty,
                };
                Some(Expr::Block {
                    stmts: vec![sa, sb],
                    tail: Some(Box::new(body)),
                    ty,
                })
            }
            "dot" if args.len() == 2 => {
                let vt = self.ty_of(args[0].id);
                let l = self.lower_expr(&args[0]);
                let r = self.lower_expr(&args[1]);
                let mul = Expr::VecBinOp {
                    op: ast::BinOp::Mul,
                    lhs: Box::new(l),
                    rhs: Box::new(r),
                    ty: vt,
                };
                Some(Expr::VecReduceAdd {
                    value: Box::new(mul),
                    ty,
                })
            }
            "length_squared" if args.len() == 1 => {
                let vt = self.ty_of(args[0].id);
                let (stmt, read) = self.lower_once(&args[0]);
                let mul = Expr::VecBinOp {
                    op: ast::BinOp::Mul,
                    lhs: Box::new(read.clone()),
                    rhs: Box::new(read),
                    ty: vt,
                };
                let body = Expr::VecReduceAdd {
                    value: Box::new(mul),
                    ty,
                };
                Some(Expr::Block {
                    stmts: vec![stmt],
                    tail: Some(Box::new(body)),
                    ty,
                })
            }
            "length" | "normalize" | "normalize_or_zero" if args.len() == 1 => {
                Some(self.lower_norm(name, &args[0], ty))
            }
            _ => None,
        }
    }

    /// Return a value from exactly one branch (in particular, do not divide by
    /// zero in the safe normalization fallback).
    fn branch_value(
        &mut self,
        span: span::Span,
        ty: TyId,
        cond: Expr,
        yes: Expr,
        no: Expr,
    ) -> Expr {
        let local = self.temp_read(span, ty);
        let target = self.local_expr(local, ty);
        Expr::Block {
            stmts: vec![
                Stmt::Let { local, init: None },
                Stmt::If {
                    cond,
                    then: vec![Stmt::Assign {
                        target: target.clone(),
                        value: yes,
                    }],
                    els: vec![Stmt::Assign {
                        target: target.clone(),
                        value: no,
                    }],
                },
            ],
            tail: Some(Box::new(target)),
            ty,
        }
    }

    fn lower_norm(&mut self, name: &str, arg: &ast::Expr, ty: TyId) -> Expr {
        let vt = self.ty_of(arg.id);
        let TyKind::Vector(elem, n) = self.check.cx.kind(self.check.cx.resolve(vt)).clone() else {
            return self.error_expr(ty);
        };
        let (input, v) = self.lower_once(arg);
        let magnitude = |i| Expr::MathUnary {
            op: MathUnaryOp::Abs,
            value: Box::new(Expr::VecSwizzle {
                value: Box::new(v.clone()),
                lanes: vec![i as u32],
                ty: elem,
            }),
            ty: elem,
        };
        let max = (1..n).fold(magnitude(0), |prev, i| Expr::MathBinary {
            op: MathBinaryOp::Max,
            lhs: Box::new(prev),
            rhs: Box::new(magnitude(i)),
            ty: elem,
        });
        let (peak_stmt, peak) = self.bind_once(max, elem, arg.span);
        let scalar = |x| Expr::Const(Const::Float(x), elem);
        let bool_ty = self.bool_ty();
        let positive_finite = |x: &Expr| {
            let binary = |op, lhs, rhs, ty| Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
                ty,
            };
            // For infinity or NaN, x - x is NaN and cannot compare equal to 0.
            let delta = binary(BinOp::Sub, x.clone(), x.clone(), elem);
            binary(
                BinOp::And,
                binary(BinOp::Gt, x.clone(), scalar(0.0), bool_ty),
                binary(BinOp::Eq, delta, scalar(0.0), bool_ty),
                bool_ty,
            )
        };
        // Leave zero and non-finite vectors unscaled for IEEE length/normalize.
        let divisor = self.branch_value(arg.span, elem, positive_finite(&peak), peak, scalar(1.0));
        let (scale_stmt, scale) = self.bind_once(divisor, elem, arg.span);
        let vec_op = |op, lhs, rhs| Expr::VecBinOp {
            op,
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
            ty: vt,
        };
        let scaled = vec_op(BinOp::Div, v, scale.clone());
        let (scaled_stmt, u) = self.bind_once(scaled, vt, arg.span);
        let norm = Expr::FloatSqrt {
            value: Box::new(Expr::VecReduceAdd {
                value: Box::new(vec_op(BinOp::Mul, u.clone(), u.clone())),
                ty: elem,
            }),
            ty: elem,
        };
        let (norm_stmt, len) = self.bind_once(norm, elem, arg.span);
        let result = match name {
            "length" => Expr::Binary {
                op: BinOp::Mul,
                lhs: Box::new(scale),
                rhs: Box::new(len),
                ty: elem,
            },
            "normalize_or_zero" => {
                // Check the reduced norm as max can ignore a NaN lane.
                let zero = Expr::VecCtor {
                    args: vec![scalar(0.0)],
                    splat: true,
                    ty: vt,
                };
                self.branch_value(
                    arg.span,
                    vt,
                    positive_finite(&len),
                    vec_op(BinOp::Div, u, len),
                    zero,
                )
            }
            _ => vec_op(BinOp::Div, u, len),
        };
        Expr::Block {
            stmts: vec![input, peak_stmt, scale_stmt, scaled_stmt, norm_stmt],
            tail: Some(Box::new(result)),
            ty,
        }
    }

    fn vec_elem(&self, ty: TyId) -> TyId {
        match self.check.cx.kind(self.check.cx.resolve(ty)) {
            TyKind::Vector(e, _) => *e,
            _ => ty,
        }
    }

    /// Bind all inputs when flattening a mixed constructor so that a later
    /// argument cannot run before an earlier scalar, or repeat per lane.
    fn lower_vector_ctor(&mut self, args: &[ast::Expr], lowered: Vec<Expr>, ty: TyId) -> Expr {
        if !args.iter().any(|arg| {
            matches!(
                self.check
                    .cx
                    .kind(self.check.cx.resolve(self.ty_of(arg.id))),
                TyKind::Vector(..)
            )
        }) {
            return Expr::VecCtor {
                args: lowered,
                splat: args.len() == 1,
                ty,
            };
        }
        let mut stmts = Vec::new();
        let mut lanes = Vec::new();
        for (arg, value) in args.iter().zip(lowered) {
            let at = self.ty_of(arg.id);
            let (stmt, read) = self.bind_once(value, at, arg.span);
            stmts.push(stmt);
            if let TyKind::Vector(elem, n) = self.check.cx.kind(self.check.cx.resolve(at)) {
                for i in 0..*n {
                    lanes.push(Expr::VecSwizzle {
                        value: Box::new(read.clone()),
                        lanes: vec![i as u32],
                        ty: *elem,
                    });
                }
            } else {
                lanes.push(read);
            }
        }
        Expr::Block {
            stmts,
            tail: Some(Box::new(Expr::VecCtor {
                args: lanes,
                splat: false,
                ty,
            })),
            ty,
        }
    }

    fn lower_matrix_row(&mut self, base: &ast::Expr, index: &ast::Expr, ty: TyId) -> Expr {
        let matrix = self.ty_of(base.id);
        let (elem, _, cols) = self.mat_shape(matrix);
        let col_ty = self.matrix_col_ty(matrix);
        let (sm, value) = self.lower_once(base);
        let (si, lane) = self.lower_once(index);
        let args = (0..cols)
            .map(|i| Expr::Index {
                base: Box::new(Expr::MatColumn {
                    value: Box::new(value.clone()),
                    index: i as u32,
                    ty: col_ty,
                }),
                index: Box::new(lane.clone()),
                ty: elem,
            })
            .collect();
        Expr::Block {
            stmts: vec![sm, si],
            tail: Some(Box::new(Expr::VecCtor {
                args,
                splat: false,
                ty,
            })),
            ty,
        }
    }

    /// Column vector type of a matrix type.
    fn matrix_col_ty(&self, matrix_ty: TyId) -> TyId {
        let resolved = self.check.cx.resolve(matrix_ty);
        self.check
            .matrix_cols
            .get(&resolved)
            .copied()
            .unwrap_or_else(|| self.check.cx.error_id())
    }

    /// Both spellings share one lowering. A single column is still a column,
    /// even if its matrix has just one row.
    fn lower_matrix_ctor(&mut self, args: &[ast::Expr], lowered: Vec<Expr>, ty: TyId) -> Expr {
        let (elem, rows, cols) = self.mat_shape(ty);
        let col_ty = self.matrix_col_ty(ty);
        if rows == cols && cols > 1 && args.len() == 1 {
            let (init, diagonal) =
                self.bind_once(lowered.into_iter().next().unwrap(), elem, args[0].span);
            let mut out_cols = Vec::new();
            for j in 0..cols {
                let mut lanes = vec![Expr::Const(self.zero_const(elem), elem); rows as usize];
                lanes[j as usize] = diagonal.clone();
                out_cols.push(Expr::VecCtor {
                    args: lanes,
                    splat: false,
                    ty: col_ty,
                });
            }
            return Expr::Block {
                stmts: vec![init],
                tail: Some(Box::new(Expr::MatCtor { cols: out_cols, ty })),
                ty,
            };
        }
        if args.len() as i64 == cols {
            let cols = args
                .iter()
                .zip(lowered)
                .map(|(arg, value)| {
                    if matches!(
                        self.check
                            .cx
                            .kind(self.check.cx.resolve(self.ty_of(arg.id))),
                        TyKind::Vector(..)
                    ) {
                        value
                    } else {
                        Expr::VecCtor {
                            args: vec![value],
                            splat: false,
                            ty: col_ty,
                        }
                    }
                })
                .collect();
            return Expr::MatCtor { cols, ty };
        }
        let rows = rows.max(0) as usize;
        let cols = cols.max(0) as usize;
        let mut out_cols = Vec::new();
        for c in 0..cols {
            let mut lanes = Vec::new();
            for r in 0..rows {
                match lowered.get(c * rows + r) {
                    Some(e) => lanes.push(e.clone()),
                    None => lanes.push(Expr::Const(self.zero_const(elem), elem)),
                }
            }
            out_cols.push(Expr::VecCtor {
                args: lanes,
                splat: false,
                ty: col_ty,
            });
        }
        Expr::MatCtor { cols: out_cols, ty }
    }

    /// A zero constant of a primitive element type (for diagonal matrices).
    /// Lowers explicit-SIMD built-ins: `simd(...)`, `select`, `any`/`all`/`none`,
    /// and `reduce_add`/`reduce_min`/`reduce_max`.
    fn lower_simd_builtin(&mut self, name: &str, args: &[ast::Expr], ty: TyId) -> Option<Expr> {
        match name {
            "simd" if !args.is_empty() => {
                let lowered: Vec<Expr> = args.iter().map(|a| self.lower_expr(a)).collect();
                Some(Expr::VecCtor {
                    args: lowered,
                    splat: false,
                    ty,
                })
            }
            "select" if args.len() == 3 => {
                let mask = self.lower_expr(&args[0]);
                let a = self.lower_expr(&args[1]);
                let b = self.lower_expr(&args[2]);
                Some(Expr::SimdSelect {
                    mask: Box::new(mask),
                    a: Box::new(a),
                    b: Box::new(b),
                    ty,
                })
            }
            "any" | "all" | "none" if args.len() == 1 => {
                let op = match name {
                    "any" => MaskTestOp::Any,
                    "all" => MaskTestOp::All,
                    _ => MaskTestOp::None,
                };
                let value = self.lower_expr(&args[0]);
                Some(Expr::MaskTest {
                    op,
                    value: Box::new(value),
                    ty,
                })
            }
            "reduce_add" if args.len() == 1 => {
                let value = self.lower_expr(&args[0]);
                Some(Expr::VecReduceAdd {
                    value: Box::new(value),
                    ty,
                })
            }
            "reduce_min" | "reduce_max" | "reduce_and" | "reduce_or" if args.len() == 1 => {
                let op = match name {
                    "reduce_min" => ReduceOp::Min,
                    "reduce_max" => ReduceOp::Max,
                    "reduce_and" => ReduceOp::And,
                    _ => ReduceOp::Or,
                };
                let value = self.lower_expr(&args[0]);
                Some(Expr::SimdReduce {
                    op,
                    value: Box::new(value),
                    ty,
                })
            }
            "simd_load" if args.len() == 3 => {
                let slice = self.lower_expr(&args[0]);
                let index = self.lower_expr(&args[1]);
                Some(Expr::SimdLoad {
                    slice: Box::new(slice),
                    index: Box::new(index),
                    ty,
                })
            }
            "simd_store" if args.len() == 3 => {
                let slice = self.lower_expr(&args[0]);
                let index = self.lower_expr(&args[1]);
                let value = self.lower_expr(&args[2]);
                Some(Expr::SimdStore {
                    slice: Box::new(slice),
                    index: Box::new(index),
                    value: Box::new(value),
                    ty,
                })
            }
            "gather" if args.len() == 2 => {
                let slice = self.lower_expr(&args[0]);
                let indices = self.lower_expr(&args[1]);
                Some(Expr::Gather {
                    slice: Box::new(slice),
                    indices: Box::new(indices),
                    ty,
                })
            }
            "scatter" if args.len() == 3 => {
                let slice = self.lower_expr(&args[0]);
                let indices = self.lower_expr(&args[1]);
                let values = self.lower_expr(&args[2]);
                Some(Expr::Scatter {
                    slice: Box::new(slice),
                    indices: Box::new(indices),
                    values: Box::new(values),
                    ty,
                })
            }
            "shuffle" if args.len() == 2 => {
                let value = self.lower_expr(&args[0]);
                let idxs: Vec<u32> = match &args[1].kind {
                    ast::ExprKind::Array(elems) => elems
                        .iter()
                        .filter_map(|e| ast::int_literal_value(e).map(|i| i as u32))
                        .collect(),
                    _ => Vec::new(),
                };
                Some(Expr::VecSwizzle {
                    value: Box::new(value),
                    lanes: idxs,
                    ty,
                })
            }
            _ => None,
        }
    }

    /// Lowers the component-wise math built-ins (`sqrt`/`abs`/`sin`/…/`min`/
    /// `max`/`clamp`), applying them lane-wise when the argument is a vector.
    fn lower_component_math(&mut self, name: &str, args: &[ast::Expr], ty: TyId) -> Option<Expr> {
        let unary = match name {
            "sqrt" => Some(None),
            "abs" => Some(Some(MathUnaryOp::Abs)),
            "sin" => Some(Some(MathUnaryOp::Sin)),
            "cos" => Some(Some(MathUnaryOp::Cos)),
            "tan" => Some(Some(MathUnaryOp::Tan)),
            "floor" => Some(Some(MathUnaryOp::Floor)),
            "ceil" => Some(Some(MathUnaryOp::Ceil)),
            "round" => Some(Some(MathUnaryOp::Round)),
            "trunc" => Some(Some(MathUnaryOp::Trunc)),
            _ => None,
        };
        let binary = match name {
            "min" => Some(MathBinaryOp::Min),
            "max" => Some(MathBinaryOp::Max),
            _ => None,
        };
        let is_clamp = name == "clamp";
        if unary.is_none() && binary.is_none() && !is_clamp {
            return None;
        }
        let want = if is_clamp {
            3
        } else if binary.is_some() {
            2
        } else {
            1
        };
        if args.len() != want {
            return None; // arity already reported by the checker
        }
        let resolved = self.check.cx.kind(self.check.cx.resolve(ty)).clone();
        // SIMD and mathematical vectors share component semantics. In particular
        // scalar libm calls must never receive a whole SIMD register.
        if let TyKind::Vector(elem, lanes) | TyKind::Simd(elem, lanes) = resolved {
            // Each operand is evaluated once into a temporary and swizzled
            // per lane; lowering it per lane would repeat its side effects
            // `lanes` times (A30-03).
            let mut stmts = Vec::new();
            let mut reads = Vec::new();
            for arg in args {
                let (stmt, read) = self.lower_once(arg);
                stmts.push(stmt);
                let arg_ty = self.check.cx.resolve(self.ty_of(arg.id));
                // Preserve operand order, including a scalar on the left.
                let broadcast = !matches!(
                    self.check.cx.kind(arg_ty),
                    TyKind::Vector(..) | TyKind::Simd(..)
                );
                reads.push((read, broadcast));
            }
            let mut lanes_out = Vec::new();
            for i in 0..lanes {
                let lane_args = reads
                    .iter()
                    .map(|(read, broadcast)| {
                        if *broadcast {
                            read.clone()
                        } else {
                            Expr::VecSwizzle {
                                value: Box::new(read.clone()),
                                lanes: vec![i as u32],
                                ty: elem,
                            }
                        }
                    })
                    .collect();
                lanes_out.push(self.scalar_math(name, unary, binary, lane_args, elem));
            }
            let body = Expr::VecCtor {
                args: lanes_out,
                splat: false,
                ty,
            };
            Some(Expr::Block {
                stmts,
                tail: Some(Box::new(body)),
                ty,
            })
        } else {
            let lowered: Vec<Expr> = args.iter().map(|a| self.lower_expr(a)).collect();
            Some(self.scalar_math(name, unary, binary, lowered, ty))
        }
    }

    fn scalar_math(
        &mut self,
        name: &str,
        unary: Option<Option<MathUnaryOp>>,
        binary: Option<MathBinaryOp>,
        mut args: Vec<Expr>,
        ty: TyId,
    ) -> Expr {
        if name == "sqrt" {
            return Expr::FloatSqrt {
                value: Box::new(args.remove(0)),
                ty,
            };
        }
        if let Some(Some(op)) = unary {
            return Expr::MathUnary {
                op,
                value: Box::new(args.remove(0)),
                ty,
            };
        }
        if let Some(op) = binary {
            let mut it = args.into_iter();
            let lhs = it.next().unwrap();
            let rhs = it.next().unwrap();
            return Expr::MathBinary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
                ty,
            };
        }
        // clamp(v, lo, hi) == min(max(v, lo), hi)
        let mut it = args.into_iter();
        let v = it.next().unwrap();
        let lo = it.next().unwrap();
        let hi = it.next().unwrap();
        let inner = Expr::MathBinary {
            op: MathBinaryOp::Max,
            lhs: Box::new(v),
            rhs: Box::new(lo),
            ty,
        };
        Expr::MathBinary {
            op: MathBinaryOp::Min,
            lhs: Box::new(inner),
            rhs: Box::new(hi),
            ty,
        }
    }

    fn zero_const(&self, elem: TyId) -> Const {
        match self.check.cx.kind(self.check.cx.resolve(elem)) {
            TyKind::Float(_) => Const::Float(0.0),
            _ => Const::Int(0),
        }
    }

    /// `(element, rows, cols)` of a matrix type.
    fn mat_shape(&self, ty: TyId) -> (TyId, i64, i64) {
        match self.check.cx.kind(self.check.cx.resolve(ty)) {
            TyKind::Matrix(e, r, c) => (*e, *r, *c),
            _ => (self.check.cx.error_id(), 0, 0),
        }
    }

    /// `a * v` for matrix `a` (R×C) and vector `v` (C): column `j` scaled by
    /// `v[j]`, summed. `m` and `v` are already-lowered reads of the operands'
    /// temporaries and are cloned per column; a matrix operand must not be
    /// re-lowered per column, which would repeat its side effects (A30-03).
    fn mat_vec_mul_hir(&self, m: &Expr, mty: TyId, v: &Expr, out_ty: TyId) -> Expr {
        let (elem, _rows, cols) = self.mat_shape(mty);
        let col_ty = self.matrix_col_ty(mty);
        let mut acc: Option<Expr> = None;
        for j in 0..cols {
            let col = Expr::MatColumn {
                value: Box::new(m.clone()),
                index: j as u32,
                ty: col_ty,
            };
            let lane = Expr::VecSwizzle {
                value: Box::new(v.clone()),
                lanes: vec![j as u32],
                ty: elem,
            };
            let splat = Expr::VecCtor {
                args: vec![lane],
                splat: true,
                ty: col_ty,
            };
            let scaled = Expr::VecBinOp {
                op: ast::BinOp::Mul,
                lhs: Box::new(col),
                rhs: Box::new(splat),
                ty: col_ty,
            };
            acc = Some(match acc {
                None => scaled,
                Some(prev) => Expr::VecBinOp {
                    op: ast::BinOp::Add,
                    lhs: Box::new(prev),
                    rhs: Box::new(scaled),
                    ty: col_ty,
                },
            });
        }
        acc.unwrap_or_else(|| Expr::VecCtor {
            args: Vec::new(),
            splat: false,
            ty: out_ty,
        })
    }

    /// Desugars matrix `+`/`-`/`*` into column-wise vector operations and a
    /// `MatCtor`. Operands are bound once in source order.
    fn lower_matrix_binary(
        &mut self,
        op: ast::BinOp,
        (sl, rl): (Stmt, Expr),
        (sr, rr): (Stmt, Expr),
        ty: TyId,
    ) -> Expr {
        let lty = expr_ty(&rl, ty);
        let rty = expr_ty(&rr, ty);
        let lk = self.check.cx.kind(self.check.cx.resolve(lty)).clone();
        let rk = self.check.cx.kind(self.check.cx.resolve(rty)).clone();
        let body = match (lk, rk) {
            (TyKind::Matrix(_, _, _), TyKind::Vector(_, _)) if matches!(op, ast::BinOp::Mul) => {
                self.mat_vec_mul_hir(&rl, lty, &rr, ty)
            }
            (TyKind::Matrix(_, _, _), TyKind::Matrix(_, _, _)) if matches!(op, ast::BinOp::Mul) => {
                let (_e, _r, c2) = self.mat_shape(ty);
                let b_col = self.matrix_col_ty(rty);
                let out_col = self.matrix_col_ty(ty);
                let mut cols = Vec::new();
                for j in 0..c2 {
                    let bcol = Expr::MatColumn {
                        value: Box::new(rr.clone()),
                        index: j as u32,
                        ty: b_col,
                    };
                    cols.push(self.mat_vec_mul_hir(&rl, lty, &bcol, out_col));
                }
                Expr::MatCtor { cols, ty }
            }
            (TyKind::Matrix(_, _, c), TyKind::Matrix(_, _, _)) => {
                let col_ty = self.matrix_col_ty(lty);
                let mut cols = Vec::new();
                for j in 0..c {
                    let a = Expr::MatColumn {
                        value: Box::new(rl.clone()),
                        index: j as u32,
                        ty: col_ty,
                    };
                    let b = Expr::MatColumn {
                        value: Box::new(rr.clone()),
                        index: j as u32,
                        ty: col_ty,
                    };
                    cols.push(Expr::VecBinOp {
                        op,
                        lhs: Box::new(a),
                        rhs: Box::new(b),
                        ty: col_ty,
                    });
                }
                Expr::MatCtor { cols, ty }
            }
            (TyKind::Matrix(_, _, c), _) => {
                let col_ty = self.matrix_col_ty(lty);
                let mut cols = Vec::new();
                for j in 0..c {
                    let m = Expr::MatColumn {
                        value: Box::new(rl.clone()),
                        index: j as u32,
                        ty: col_ty,
                    };
                    cols.push(Expr::VecBinOp {
                        op,
                        lhs: Box::new(m),
                        rhs: Box::new(rr.clone()),
                        ty: col_ty,
                    });
                }
                Expr::MatCtor { cols, ty }
            }
            (_, TyKind::Matrix(_, _, c)) => {
                let col_ty = self.matrix_col_ty(rty);
                let mut cols = Vec::new();
                for j in 0..c {
                    let m = Expr::MatColumn {
                        value: Box::new(rr.clone()),
                        index: j as u32,
                        ty: col_ty,
                    };
                    cols.push(Expr::VecBinOp {
                        op,
                        lhs: Box::new(rl.clone()),
                        rhs: Box::new(m),
                        ty: col_ty,
                    });
                }
                Expr::MatCtor { cols, ty }
            }
            _ => return self.error_expr(ty),
        };
        Expr::Block {
            stmts: vec![sl, sr],
            tail: Some(Box::new(body)),
            ty,
        }
    }

    fn lower_type_ref(&mut self, ty: &ast::TypeRef) -> TyId {
        // The checker lowered every annotation and recorded it by node; read that.
        // Phase 55 §2.1 item 4: `f.Type` was recorded per field.
        if let Some(checked) = self.field_ty(ty.id) {
            return checked;
        }
        if let Some(&checked) = self.check.types.get(&ty.id) {
            return checked;
        }
        // No checked annotation for this node. Only a nominal path can be recovered
        // here. Anything else is the error type, which codegen reports; a structural
        // guess is never made, because one dropped the `?` of `T?` before this fix.
        match &ty.kind {
            ast::TypeRefKind::Path { .. } => match self.res.def_of(ty.id) {
                Some(def) => self.ty_for_def(def),
                None => self.check.cx.error_id(),
            },
            _ => self.check.cx.error_id(),
        }
    }

    fn ty_for_def(&self, def: DefId) -> TyId {
        if let Some(&ty) = self.check.tables.struct_tys.get(&def) {
            return ty;
        }
        if let Some(&ty) = self.check.tables.class_tys.get(&def) {
            return ty;
        }
        if let Some(&ty) = self.check.tables.interface_tys.get(&def) {
            return ty;
        }
        if let Some(&ty) = self.check.tables.enum_tys.get(&def) {
            return ty;
        }
        if let Some(&ty) = self.check.tables.param_tys.get(&def) {
            return ty;
        }
        let name = self.defs.get(def).name.to_string();
        match name.as_str() {
            "bool" => self.check.cx.bool_id(),
            "i32" => self.check.cx.i32_id(),
            "void" => self.check.cx.unit_id(),
            _ => self.check.cx.error_id(),
        }
    }

    fn lower_literal(&mut self, lit: &Literal) -> Const {
        match lit {
            Literal::Int { raw, base } => Const::Int(parse_int(raw, *base)),
            Literal::Float(raw) => Const::Float(raw.parse().unwrap_or(0.0)),
            Literal::Str(s) => Const::Str(s.clone()),
            Literal::Char(c) => Const::Char(*c),
            Literal::Bool(b) => Const::Bool(*b),
        }
    }
}

/// Whether `block` refers to the variable `def` (a free reference in its body).
pub(crate) fn references_free(block: &ast::Block, res: &Resolution, def: DefId) -> bool {
    let outer: HashMap<DefId, HirLocalId> = HashMap::from([(def, 0)]);
    let mut out = Vec::new();
    collect_free_block(block, res, &outer, &mut out);
    out.contains(&def)
}

fn collect_free_block(
    block: &ast::Block,
    res: &Resolution,
    outer: &HashMap<DefId, HirLocalId>,
    out: &mut Vec<DefId>,
) {
    for stmt in &block.stmts {
        collect_free_stmt(stmt, res, outer, out);
    }
}

fn collect_free_stmt(
    stmt: &ast::Stmt,
    res: &Resolution,
    outer: &HashMap<DefId, HirLocalId>,
    out: &mut Vec<DefId>,
) {
    diag::cancel::checkpoint();
    use ast::StmtKind;
    match &stmt.kind {
        StmtKind::Let { init, .. } => {
            if let Some(init) = init {
                collect_free_expr(init, res, outer, out);
            }
        }
        // Phase 47 §24: the phase boundary names nothing.
        StmtKind::Join => {}
        // Phase 47 §4: a `concurrent`/`spawn` body is walked like any block.
        StmtKind::Concurrent { body } | StmtKind::Spawn { body } => {
            for inner in &body.stmts {
                collect_free_stmt(inner, res, outer, out);
            }
        }
        StmtKind::Expr(expr) => collect_free_expr(expr, res, outer, out),
        StmtKind::Item(_) => {}
        StmtKind::If { cond, then, els } => {
            collect_free_expr(cond, res, outer, out);
            collect_free_block(then, res, outer, out);
            if let Some(els) = els {
                collect_free_stmt(els, res, outer, out);
            }
        }
        StmtKind::IfLet {
            scrutinee,
            then,
            els,
            ..
        } => {
            collect_free_expr(scrutinee, res, outer, out);
            collect_free_block(then, res, outer, out);
            if let Some(els) = els {
                collect_free_stmt(els, res, outer, out);
            }
        }
        StmtKind::While { cond, body } => {
            collect_free_expr(cond, res, outer, out);
            collect_free_block(body, res, outer, out);
        }
        StmtKind::Match { scrutinee, arms } => {
            collect_free_expr(scrutinee, res, outer, out);
            for arm in arms {
                collect_free_block(&arm.body, res, outer, out);
            }
        }
        StmtKind::WhileLet {
            scrutinee, body, ..
        } => {
            collect_free_expr(scrutinee, res, outer, out);
            collect_free_block(body, res, outer, out);
        }
        StmtKind::Region { body } | StmtKind::Parallel { body, .. } => {
            collect_free_block(body, res, outer, out)
        }
        StmtKind::For { iter, body, .. } => {
            collect_free_expr(iter, res, outer, out);
            collect_free_block(body, res, outer, out);
        }
        StmtKind::ForType { body, .. }
        | StmtKind::ForField { body, .. }
        | StmtKind::ForItem { body, .. } => collect_free_block(body, res, outer, out),
        StmtKind::When { arms, else_block } => {
            for (_, body) in arms {
                collect_free_block(body, res, outer, out);
            }
            if let Some(block) = else_block {
                collect_free_block(block, res, outer, out);
            }
        }
        StmtKind::Break | StmtKind::Continue => {}
        StmtKind::Return(Some(expr)) => collect_free_expr(expr, res, outer, out),
        StmtKind::Return(None) => {}
    }
}

fn collect_free_expr(
    expr: &ast::Expr,
    res: &Resolution,
    outer: &HashMap<DefId, HirLocalId>,
    out: &mut Vec<DefId>,
) {
    diag::cancel::checkpoint();
    use ast::ExprKind;
    match &expr.kind {
        ExprKind::Literal(_) | ExprKind::Error | ExprKind::TypeRef(_) => {}
        ExprKind::Projection { base, handle } => {
            collect_free_expr(base, res, outer, out);
            collect_free_expr(handle, res, outer, out);
        }
        ExprKind::Path(_) => {
            if let Some(def) = res.def_of(expr.id) {
                if outer.contains_key(&def) && !out.contains(&def) {
                    out.push(def);
                }
            }
        }
        ExprKind::Binary { lhs, rhs, .. } => {
            // `??` is a `Binary` too: both operands are uses in the enclosing
            // scope. The synthetic `some` payload binding is then-arm-only and
            // is introduced by lowering, so it is not a free variable here.
            collect_free_expr(lhs, res, outer, out);
            collect_free_expr(rhs, res, outer, out);
        }
        ExprKind::Unary { operand, .. } => collect_free_expr(operand, res, outer, out),
        ExprKind::Call { callee, args } => {
            collect_free_expr(callee, res, outer, out);
            for arg in args {
                collect_free_expr(arg, res, outer, out);
            }
        }
        ExprKind::Arg { value, .. } => collect_free_expr(value, res, outer, out),
        ExprKind::Field { base, .. } => collect_free_expr(base, res, outer, out),
        ExprKind::Index { base, index } => {
            collect_free_expr(base, res, outer, out);
            collect_free_expr(index, res, outer, out);
        }
        ExprKind::StructLit { fields, .. } => {
            for field in fields {
                if let Some(value) = &field.value {
                    collect_free_expr(value, res, outer, out);
                }
            }
        }
        ExprKind::VariantStructLit { base, fields, .. } => {
            collect_free_expr(base, res, outer, out);
            for field in fields {
                if let Some(value) = &field.value {
                    collect_free_expr(value, res, outer, out);
                }
            }
        }
        ExprKind::ContextualVariant { .. } => {}
        ExprKind::Template { parts } => {
            for part in parts {
                if let ast::TemplatePart::Interp(inner) = part {
                    collect_free_expr(inner, res, outer, out);
                }
            }
        }
        ExprKind::Is { scrutinee, .. } => collect_free_expr(scrutinee, res, outer, out),
        ExprKind::TryElse { operand, residual } => {
            collect_free_expr(operand, res, outer, out);
            match residual {
                ast::ElseResidual::Return => {}
                ast::ElseResidual::Bind { body, .. } => collect_free_block(body, res, outer, out),
                ast::ElseResidual::Fallback(expr) => collect_free_expr(expr, res, outer, out),
            }
        }
        ExprKind::Move(operand) => collect_free_expr(operand, res, outer, out),
        // Phase 47 §3: the awaited operand's free names are its own.
        ExprKind::Await(operand) => collect_free_expr(operand, res, outer, out),
        ExprKind::ParallelFor { lowered, .. } => collect_free_expr(lowered, res, outer, out),
        ExprKind::Closure { body, .. } => collect_free_block(body, res, outer, out),
        ExprKind::Tuple(elems) | ExprKind::Array(elems) => {
            for elem in elems {
                collect_free_expr(elem, res, outer, out);
            }
        }
        ExprKind::ArrayRepeat { value, count } => {
            collect_free_expr(value, res, outer, out);
            collect_free_expr(count, res, outer, out);
        }
        ExprKind::Block(block) => collect_free_block(block, res, outer, out),
        ExprKind::If { cond, then, els } => {
            collect_free_expr(cond, res, outer, out);
            collect_free_block(then, res, outer, out);
            if let Some(els) = els {
                collect_free_expr(els, res, outer, out);
            }
        }
        ExprKind::Match { scrutinee, arms } => {
            collect_free_expr(scrutinee, res, outer, out);
            for arm in arms {
                if let Some(guard) = &arm.guard {
                    collect_free_expr(guard, res, outer, out);
                }
                collect_free_block(&arm.body, res, outer, out);
            }
        }
        ExprKind::ResultCtor { value, .. } => collect_free_expr(value, res, outer, out),
        ExprKind::Range { start, end, .. } => {
            if let Some(start) = start {
                collect_free_expr(start, res, outer, out);
            }
            if let Some(end) = end {
                collect_free_expr(end, res, outer, out);
            }
        }
        ExprKind::Assign { target, value, .. } => {
            collect_free_expr(target, res, outer, out);
            collect_free_expr(value, res, outer, out);
        }
    }
}

/// Best-effort static type of a lowered expression, for compound assignment.
fn expr_ty(expr: &Expr, default: TyId) -> TyId {
    match expr {
        Expr::Local(_, ty, _) | Expr::ArrayLen(_, ty) | Expr::Const(_, ty) => *ty,
        Expr::Global(_, ty, _) => *ty,
        Expr::Static(_, ty, _) => *ty,
        Expr::Field { ty, .. } | Expr::Index { ty, .. } => *ty,
        Expr::EnvLoad { ty, .. } => *ty,
        _ => default,
    }
}
/// The constant of one range-pattern bound (phase-46 rev 19), negated when the
/// bound carries its leading `-`.
fn range_bound_const(bound: &ast::PatBound) -> Const {
    let value = parse_int(&bound.raw, bound.base);
    Const::Int(if bound.negative {
        value.wrapping_neg()
    } else {
        value
    })
}

fn parse_int(raw: &str, base: u32) -> i64 {
    parse_int_u64(raw, base).unwrap_or(0) as i64
}

fn parse_int_u64(raw: &str, base: u32) -> Option<u64> {
    let digits = raw
        .trim_start_matches("0x")
        .trim_start_matches("0X")
        .trim_start_matches("0o")
        .trim_start_matches("0O")
        .trim_start_matches("0b")
        .trim_start_matches("0B")
        .replace('_', "");
    u64::from_str_radix(&digits, base).ok()
}

/// True for the builtin vector constructor names.
fn is_vec_ctor_name(name: &str) -> bool {
    matches!(
        name,
        "vec2" | "vec3" | "vec4" | "ivec2" | "ivec3" | "ivec4" | "uvec2" | "uvec3" | "uvec4"
    )
}

/// True for the builtin matrix constructor names.
fn is_mat_ctor_name(name: &str) -> bool {
    matches!(name, "mat2" | "mat3" | "mat4")
}
