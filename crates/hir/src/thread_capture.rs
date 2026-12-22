//! Phase 47 §6.4/§7 (`E4702`/`E4703`): thread-property capture validation.
//!
//! Increment A derived `ThreadTransferable`/`ThreadShareable` (design §§28–29,
//! `ty::meta::derive_thread_properties_of`) and `@thread_bound` derives the
//! negative. Nothing consulted them at a concurrency boundary, so a `@thread_bound`
//! value, a raw pointer, or a confined `Rc<T>` crossed a worker boundary with no
//! diagnostic (A47-02 / A50-owning-storage-02).
//!
//! Two captured/outlined forms cross a worker boundary and are validated here:
//!
//! - A `spawn` body owns the work it runs, so every enclosing place it names
//!   crosses an execution-worker boundary by value and must be
//!   `ThreadTransferable` — otherwise **E4702** (§7: "value not computable
//!   cross-worker"). The `spawn` kind does not matter: the surface resolves one
//!   keyword by the nearest structured scope, and both a CPU DAG item and a
//!   suspensible child task are execution workers.
//! - A pooled `parallel for` body is outlined and every capture is taken by
//!   reference (Phase 47 increment I, `hir::lower::lower_pooled_for`), so a
//!   captured place read on another worker must be `ThreadShareable` —
//!   otherwise **E4703** (§7: "reference not shareable"). A by-`move` capture
//!   would instead require `ThreadTransferable` (E4702).
//!
//! A per-slot `local`/`reduce` view is captured as its own cell block (a
//! compiler temporary named `$cells…`), which only the capturing slot touches;
//! it is not an outer place, so it is skipped like the lowering's other scratch.
//!
//! Recorded boundary: the inline `parallel { }` region and the serial
//! `parallel for … of` form are not validated here. Their accesses are attributed
//! to the region's DAG (which orders conflicting pairs) rather than to a capture,
//! and the audit's reproductions are the captured/outlined forms.

use std::collections::HashSet;

use diag::Diagnostic;
use ty::{CheckResult, TyId, TyKind};

use crate::data::{Expr, Hir, HirLocalId, LocalDecl, Stmt};

/// `E4702`/`E4703` for every capture of an outlined/captured concurrency body in
/// `hir`, in source order.
pub fn check(hir: &Hir, check: &CheckResult) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for function in &hir.functions {
        walk_stmts(
            &function.body.stmts,
            &function.body.locals,
            check,
            &hir.protected_maps,
            &mut out,
        );
    }
    // Closure bodies (a `spawn` or `parallel for` nested in one) carry their own
    // local numbering; the pooled outline is one such body.
    for closure in &hir.closures {
        walk_stmts(
            &closure.body.stmts,
            &closure.body.locals,
            check,
            &hir.protected_maps,
            &mut out,
        );
    }
    out
}

/// True when a type is resolved enough to classify: an unresolved
/// `Param`/`Infer`/`Unknown`/`Error` derives as neither property and would make
/// every generic capture a false positive.
fn concrete(check: &CheckResult, ty: TyId) -> bool {
    !matches!(
        check.cx.kind(check.cx.resolve(ty)),
        TyKind::Awaited(_) | TyKind::Param(_) | TyKind::Infer(_) | TyKind::Unknown | TyKind::Error
    )
}

fn properties(check: &CheckResult, ty: TyId) -> ty::ThreadProperties {
    ty::derive_thread_properties_of(&check.cx, &check.tables, &check.struct_instances, ty)
}

/// Whether a `@thread_bound` reason should be cited for a non-transferable type.
fn is_thread_bound(check: &CheckResult, ty: TyId) -> bool {
    let def = match check.cx.kind(check.cx.resolve(ty)) {
        TyKind::Struct(def, _)
        | TyKind::Enum(def, _)
        | TyKind::Class(def, _)
        | TyKind::Distinct(def) => *def,
        _ => return false,
    };
    check.tables.type_attrs.get(&def).is_some_and(|attrs| {
        attrs
            .iter()
            .any(|attr| attr.path.as_ref() == "thread_bound")
    })
}

fn walk_stmts(
    stmts: &[Stmt],
    locals: &[LocalDecl],
    check: &CheckResult,
    protected: &HashSet<resolve::DefId>,
    out: &mut Vec<Diagnostic>,
) {
    for stmt in stmts {
        diag::cancel::checkpoint();
        match stmt {
            Stmt::Spawn { body, kind } => {
                if *kind == ast::SpawnKind::Parallel {
                    check_spawn_body(body, locals, check, out);
                }
                // A nested `spawn`/`parallel for` inside the spawned work.
                walk_stmts(body, locals, check, protected, out);
            }
            Stmt::Concurrent { body } => walk_stmts(body, locals, check, protected, out),
            Stmt::If { then, els, .. } => {
                walk_stmts(then, locals, check, protected, out);
                walk_stmts(els, locals, check, protected, out);
            }
            Stmt::Loop { body, .. } => walk_stmts(body, locals, check, protected, out),
            // A `parallel for` region that is not the pooled form (a `… of`
            // iteration or a range with a destructuring binding) keeps its
            // body inline. Its enclosing places are read on other iterations
            // exactly as a pooled capture is, so the same shareability rule
            // applies; the pooled form is handled at its `Expr::ParallelFor`
            // captures below.
            Stmt::Parallel {
                body,
                locals: region_locals,
                iteration: true,
                ..
            } => {
                if !body_has_parallel_for(body) {
                    check_iteration_body(body, region_locals, locals, check, protected, out);
                }
                walk_stmts(body, locals, check, protected, out);
            }
            Stmt::Block(body) => walk_stmts(body, locals, check, protected, out),
            Stmt::Region { body, .. } | Stmt::Parallel { body, .. } => {
                walk_stmts(body, locals, check, protected, out)
            }
            Stmt::ForTypePack { body, .. }
            | Stmt::ForTypeFields { body, .. }
            | Stmt::InstanceExpansion { body, .. }
            | Stmt::ForTypeInterfaces { body, .. }
            | Stmt::ForTypeGenericArgs { body, .. }
            | Stmt::ForTypeElements { body, .. } => walk_stmts(body, locals, check, protected, out),
            Stmt::When { arms, else_block } => {
                for (_, body) in arms {
                    walk_stmts(body, locals, check, protected, out);
                }
                walk_stmts(else_block, locals, check, protected, out);
            }
            // The pooled dispatch is always a direct statement expression
            // (`lower_pooled_for` pushes `Stmt::Expr(Expr::ParallelFor { .. })`).
            Stmt::Expr(expr) => check_parallel_for(expr, locals, check, protected, out),
            _ => {}
        }
    }
}

/// A `spawn` body's free locals: every enclosing place the work names crosses the
/// boundary by value and must be `ThreadTransferable` (E4702).
fn check_spawn_body(
    body: &[Stmt],
    locals: &[LocalDecl],
    check: &CheckResult,
    out: &mut Vec<Diagnostic>,
) {
    let mut used = Vec::new();
    let mut declared = HashSet::new();
    collect_used_declared(body, &mut used, &mut declared);
    for id in used {
        if declared.contains(&id) {
            continue;
        }
        let Some(decl) = locals.iter().find(|local| local.id == id) else {
            continue;
        };
        // Compiler-minted scratch is per-body by construction; only user places
        // cross the boundary.
        if decl.name.as_ref().starts_with('$') {
            continue;
        }
        let ty = check.cx.resolve(decl.ty);
        if !concrete(check, ty) {
            continue;
        }
        if properties(check, ty).transferable {
            continue;
        }
        let reason = if is_thread_bound(check, ty) {
            " (the type is `@thread_bound`)"
        } else {
            ""
        };
        out.push(
            Diagnostic::error(
                "E4702",
                format!(
                    "`{}` is not `ThreadTransferable`, so a `spawn` body cannot carry it \
                     across a worker boundary{reason}",
                    decl.name
                ),
            )
            .with_primary(decl.span, "this place crosses the worker boundary by value"),
        );
    }
}

/// An inline (non-pooled) `parallel for` body's free locals: each is read by
/// iterations that may run on different workers, so it must be `ThreadShareable`
/// (E4703). The region's own locals (the loop binding and its cursors) are not
/// outer places.
fn check_iteration_body(
    body: &[Stmt],
    region_locals: &[HirLocalId],
    locals: &[LocalDecl],
    check: &CheckResult,
    protected: &HashSet<resolve::DefId>,
    out: &mut Vec<Diagnostic>,
) {
    let mut used = Vec::new();
    let mut declared: HashSet<HirLocalId> = region_locals.iter().copied().collect();
    collect_used_declared(body, &mut used, &mut declared);
    for id in used {
        if declared.contains(&id) {
            continue;
        }
        let Some(decl) = locals.iter().find(|local| local.id == id) else {
            continue;
        };
        if decl.name.as_ref().starts_with('$') {
            continue;
        }
        let ty = check.cx.resolve(decl.ty);
        if !concrete(check, ty) {
            continue;
        }
        if properties(check, ty).shareable || decl.def.is_some_and(|d| protected.contains(&d)) {
            continue;
        }
        let reason = if is_thread_bound(check, ty) {
            " (the type is `@thread_bound`)"
        } else {
            ""
        };
        out.push(
            Diagnostic::error(
                "E4703",
                format!(
                    "`{}` is not `ThreadShareable`, so a `parallel for` iteration cannot \
                     read it concurrently across a worker boundary{reason}",
                    decl.name
                ),
            )
            .with_primary(decl.span, "this place is captured across iterations"),
        );
    }
}

/// Whether a region body is the pooled `parallel for` dispatch, whose captures are
/// checked at the `Expr::ParallelFor` node rather than as free locals.
fn body_has_parallel_for(body: &[Stmt]) -> bool {
    body.iter()
        .any(|stmt| matches!(stmt, Stmt::Expr(Expr::ParallelFor { .. })))
}

/// A pooled `parallel for` capture: a by-reference capture read on another worker
/// must be `ThreadShareable` (E4703); a by-`move` capture must be
/// `ThreadTransferable` (E4702).
fn check_parallel_for(
    expr: &Expr,
    locals: &[LocalDecl],
    check: &CheckResult,
    protected: &HashSet<resolve::DefId>,
    out: &mut Vec<Diagnostic>,
) {
    let Expr::ParallelFor { captures, .. } = expr else {
        return;
    };
    for capture in captures {
        // A capture forwarded from an enclosing closure's environment has no
        // enclosing-frame local here (`source` is the 0 sentinel); the enclosing
        // frame validated it when the outer capture was formed.
        if capture.env.is_some() {
            continue;
        }
        let Some(decl) = locals.iter().find(|local| local.id == capture.source) else {
            continue;
        };
        // A per-slot `local`/`reduce` cell block is the capturing slot's own
        // storage, not an outer place.
        if decl.name.as_ref().starts_with('$') {
            continue;
        }
        let ty = check.cx.resolve(capture.value_ty);
        if !concrete(check, ty) {
            continue;
        }
        let props = properties(check, ty);
        if capture.by_ref && !props.shareable && !decl.def.is_some_and(|d| protected.contains(&d)) {
            let reason = if is_thread_bound(check, ty) {
                " (the type is `@thread_bound`)"
            } else {
                ""
            };
            out.push(
                Diagnostic::error(
                    "E4703",
                    format!(
                        "`{}` is not `ThreadShareable`, so a pooled `parallel for` body \
                         cannot read it concurrently across a worker boundary{reason}",
                        decl.name
                    ),
                )
                .with_primary(decl.span, "this place is captured by reference"),
            );
        } else if capture.by_move && !props.transferable {
            let reason = if is_thread_bound(check, ty) {
                " (the type is `@thread_bound`)"
            } else {
                ""
            };
            out.push(
                Diagnostic::error(
                    "E4702",
                    format!(
                        "`{}` is not `ThreadTransferable`, so a pooled `parallel for` body \
                         cannot carry it across a worker boundary{reason}",
                        decl.name
                    ),
                )
                .with_primary(decl.span, "this place is captured by move"),
            );
        }
    }
}

/// Collects the locals referenced by a statement list and the locals declared in
/// it (including the `locals` a nested region owns).
fn collect_used_declared(
    stmts: &[Stmt],
    used: &mut Vec<HirLocalId>,
    declared: &mut HashSet<HirLocalId>,
) {
    for stmt in stmts {
        diag::cancel::checkpoint();
        match stmt {
            Stmt::Let { local, init } => {
                declared.insert(*local);
                if let Some(init) = init {
                    collect_used(init, used);
                }
            }
            Stmt::Assign { target, value } => {
                collect_used(target, used);
                collect_used(value, used);
            }
            Stmt::Expr(expr) => collect_used(expr, used),
            Stmt::If { cond, then, els } => {
                collect_used(cond, used);
                collect_used_declared(then, used, declared);
                collect_used_declared(els, used, declared);
            }
            Stmt::Loop { body, .. } => collect_used_declared(body, used, declared),
            Stmt::Block(body) => collect_used_declared(body, used, declared),
            Stmt::Region { body, locals } | Stmt::Parallel { body, locals, .. } => {
                for local in locals {
                    declared.insert(*local);
                }
                collect_used_declared(body, used, declared);
            }
            Stmt::Concurrent { body } | Stmt::Spawn { body, .. } => {
                collect_used_declared(body, used, declared)
            }
            Stmt::ForTypePack { body, .. }
            | Stmt::ForTypeFields { body, .. }
            | Stmt::InstanceExpansion { body, .. }
            | Stmt::ForTypeInterfaces { body, .. }
            | Stmt::ForTypeGenericArgs { body, .. }
            | Stmt::ForTypeElements { body, .. } => collect_used_declared(body, used, declared),
            Stmt::Return(Some(expr)) => collect_used(expr, used),
            Stmt::When { arms, else_block } => {
                for (_, body) in arms {
                    collect_used_declared(body, used, declared);
                }
                collect_used_declared(else_block, used, declared);
            }
            Stmt::Join | Stmt::Break | Stmt::Continue | Stmt::Return(None) => {}
        }
    }
}

/// The locals an expression references (reusing the closure-capture walker).
fn collect_used(expr: &Expr, out: &mut Vec<HirLocalId>) {
    diag::cancel::checkpoint();
    crate::escape::collect_expr_locals(expr, out);
}
