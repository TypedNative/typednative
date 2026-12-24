//! Closure escape/capture analysis (pure move from `lib.rs`).

use std::collections::HashMap;
use std::collections::HashSet;

use ast::NodeId;
use diag::Diagnostic;
use resolve::{DefId, Resolution};

use super::data::{Callee, ElseResidual, Expr, Hir, HirLocalId, Stmt};
use super::report::expr_type;

/// Non-escaping closure literals in `body` (Phase 17). A closure is
/// non-escaping when it is bound by a `let`, every direct use of that binding
/// is as the callee of a call, and no transitively-escaping closure calls it
/// (rev 3 transitive rule: a closure called from an escaping closure may run
/// after the frame dies). Any other use (return, store, pass, capture) makes
/// it escaping, as does a call from inside a stored/returned closure literal
/// or a nested function item.
pub(crate) fn closure_escape_scan(
    body: &ast::Block,
    res: &Resolution,
) -> std::collections::HashSet<NodeId> {
    fn find_candidates(block: &ast::Block, res: &Resolution, out: &mut HashMap<DefId, NodeId>) {
        use ast::ExprKind;
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            if let ast::StmtKind::Let {
                init: Some(init), ..
            } = &stmt.kind
            {
                let mut e = init;
                while let ExprKind::Move(inner) = &e.kind {
                    e = inner;
                }
                if matches!(e.kind, ExprKind::Closure { .. }) {
                    if let Some(def) = res.def_of(stmt.id) {
                        out.insert(def, e.id);
                    }
                }
                // A closure nested in a closure body is a candidate of that body (its own escape
                // is decided there, not by default).
                if let ExprKind::Closure { body, .. } = &e.kind {
                    find_candidates(body, res, out);
                }
            }
            scan_nested_stmts(stmt, res, out);
        }
    }

    fn scan_nested_stmts(stmt: &ast::Stmt, res: &Resolution, out: &mut HashMap<DefId, NodeId>) {
        use ast::StmtKind;
        match &stmt.kind {
            StmtKind::Item(ast::Item::Fn(decl)) => {
                find_candidates(&decl.body, res, out);
            }
            StmtKind::If { then, els, .. } | StmtKind::IfLet { then, els, .. } => {
                find_candidates(then, res, out);
                if let Some(els) = els {
                    scan_nested_stmts(els, res, out);
                }
            }
            StmtKind::While { body, .. }
            | StmtKind::WhileLet { body, .. }
            | StmtKind::For { body, .. }
            | StmtKind::ForType { body, .. }
            | StmtKind::ForField { body, .. }
            | StmtKind::ForItem { body, .. }
            | StmtKind::Region { body }
            | StmtKind::Parallel { body, .. }
            | StmtKind::Concurrent { body }
            | StmtKind::Spawn { body } => find_candidates(body, res, out),
            StmtKind::When { arms, else_block } => {
                for (_, b) in arms {
                    find_candidates(b, res, out);
                }
                if let Some(b) = else_block {
                    find_candidates(b, res, out);
                }
            }
            StmtKind::Match { arms, .. } => {
                for arm in arms {
                    find_candidates(&arm.body, res, out);
                }
            }
            _ => {}
        }
    }

    // Classify each use of a candidate binding: `call_callee` or escaping.
    fn scan_expr(
        expr: &ast::Expr,
        res: &Resolution,
        candidates: &HashMap<DefId, NodeId>,
        callee: bool,
        escaping: &mut HashSet<NodeId>,
    ) {
        diag::cancel::checkpoint();
        use ast::ExprKind;
        if let ExprKind::Path(_) = &expr.kind {
            if let Some(def) = res.def_of(expr.id) {
                if let Some(node) = candidates.get(&def) {
                    if !callee {
                        escaping.insert(*node);
                    }
                }
            }
            return;
        }
        if let ExprKind::Closure { body, .. } = &expr.kind {
            scan_block(body, res, candidates, escaping);
            return;
        }
        if let ExprKind::Block(block) = &expr.kind {
            scan_block(block, res, candidates, escaping);
            return;
        }
        if let ExprKind::If { cond, then, els } = &expr.kind {
            scan_expr(cond, res, candidates, false, escaping);
            scan_block(then, res, candidates, escaping);
            if let Some(els) = els {
                scan_expr(els, res, candidates, false, escaping);
            }
            return;
        }
        // `try … else`: the handler may contain escaping closures, so scan the
        // `else (let error)` body and the fallback body too.
        if let ExprKind::TryElse { operand, residual } = &expr.kind {
            scan_expr(operand, res, candidates, false, escaping);
            match residual {
                ast::ElseResidual::Return => {}
                ast::ElseResidual::Bind { body, .. } => scan_block(body, res, candidates, escaping),
                ast::ElseResidual::Fallback(e) => scan_expr(e, res, candidates, false, escaping),
            }
            return;
        }
        // Call: only the callee position is non-escaping.
        if let ExprKind::Call { callee: c, args } = &expr.kind {
            scan_expr(c, res, candidates, true, escaping);
            for a in args {
                scan_expr(a, res, candidates, false, escaping);
            }
            return;
        }
        // Every other form: recurse over sub-expressions, none in callee position.
        for child in expr_children(expr) {
            scan_expr(child, res, candidates, false, escaping);
        }
    }

    /// Immediate sub-expressions of an expression (used for escape scanning).
    fn expr_children(expr: &ast::Expr) -> Vec<&ast::Expr> {
        use ast::{ExprKind, TemplatePart};
        let mut out: Vec<&ast::Expr> = Vec::new();
        match &expr.kind {
            ExprKind::Binary { lhs, rhs, .. } => {
                out.push(lhs);
                out.push(rhs);
            }
            ExprKind::Unary { operand, .. } => out.push(operand),
            ExprKind::Field { base, .. } => out.push(base),
            ExprKind::Index { base, index } => {
                out.push(base);
                out.push(index);
            }
            ExprKind::StructLit { fields, .. } => {
                out.extend(fields.iter().filter_map(|f| f.value.as_ref()));
            }
            ExprKind::VariantStructLit { base, fields, .. } => {
                out.push(base);
                out.extend(fields.iter().filter_map(|f| f.value.as_ref()));
            }
            ExprKind::ContextualVariant { .. } => {}
            ExprKind::Template { parts } => {
                out.extend(parts.iter().filter_map(|p| match p {
                    TemplatePart::Interp(e) => Some(e),
                    TemplatePart::Text(_) => None,
                }));
            }
            ExprKind::Is { scrutinee, .. } => out.push(scrutinee),
            ExprKind::TryElse { operand, residual } => {
                out.push(operand);
                match residual {
                    // The `else (let error)` handler is a block; flatten its
                    // statement expressions so callers (`call_edges::walk_expr`)
                    // still see calls/nested closures inside the handler.
                    ast::ElseResidual::Return => {}
                    ast::ElseResidual::Bind { body, .. } => collect_block_exprs(body, &mut out),
                    ast::ElseResidual::Fallback(e) => out.push(e),
                }
            }
            ExprKind::Move(operand) => out.push(operand),
            // CR-hir-04: an `await` operand can hold an escaping closure/call.
            ExprKind::Await(operand) => out.push(operand),
            ExprKind::ParallelFor { lowered, .. } => out.push(lowered),
            ExprKind::Tuple(elems) | ExprKind::Array(elems) => out.extend(elems.iter()),
            ExprKind::ArrayRepeat { value, count } => {
                out.push(value);
                out.push(count);
            }
            ExprKind::ResultCtor { value, .. } => out.push(value),
            ExprKind::Range { start, end, .. } => {
                out.extend(start.as_deref());
                out.extend(end.as_deref());
            }
            ExprKind::Assign { target, value, .. } => {
                out.push(target);
                out.push(value);
            }
            // Phase 46 §2 (P46.2.u7): expose a match expression's scrutinee,
            // guards and arm bodies to the escape scan.
            ExprKind::Match { scrutinee, arms } => {
                out.push(scrutinee);
                for arm in arms {
                    if let Some(guard) = &arm.guard {
                        out.push(guard);
                    }
                    collect_block_exprs(&arm.body, &mut out);
                }
            }
            _ => {}
        }
        out
    }

    /// Flattens every sub-expression reachable through a block's statements,
    /// so `expr_children` can expose calls/nested closures inside block-shaped
    /// residual bodies (e.g. an `else (let error) { … }` handler).
    fn collect_block_exprs<'a>(block: &'a ast::Block, out: &mut Vec<&'a ast::Expr>) {
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            collect_stmt_exprs(stmt, out);
        }
    }

    fn collect_stmt_exprs<'a>(stmt: &'a ast::Stmt, out: &mut Vec<&'a ast::Expr>) {
        use ast::StmtKind;
        match &stmt.kind {
            StmtKind::Let {
                init: Some(init), ..
            } => out.push(init),
            StmtKind::Let { init: None, .. }
            | StmtKind::Break
            | StmtKind::Continue
            | StmtKind::Item(_)
            | StmtKind::Join => {}
            // Phase 47 §4: the async scope and its spawned work hold expressions too.
            StmtKind::Concurrent { body } | StmtKind::Spawn { body } => {
                collect_block_exprs(body, out)
            }
            StmtKind::Expr(e) => out.push(e),
            StmtKind::If { cond, then, els } => {
                out.push(cond);
                collect_block_exprs(then, out);
                if let Some(s) = els {
                    collect_stmt_exprs(s, out);
                }
            }
            StmtKind::IfLet {
                scrutinee,
                then,
                els,
                ..
            } => {
                out.push(scrutinee);
                collect_block_exprs(then, out);
                if let Some(s) = els {
                    collect_stmt_exprs(s, out);
                }
            }
            StmtKind::Match { scrutinee, arms } => {
                out.push(scrutinee);
                for arm in arms {
                    if let Some(guard) = &arm.guard {
                        out.push(guard);
                    }
                    collect_block_exprs(&arm.body, out);
                }
            }
            StmtKind::While { cond, body } => {
                out.push(cond);
                collect_block_exprs(body, out);
            }
            StmtKind::WhileLet {
                scrutinee, body, ..
            } => {
                out.push(scrutinee);
                collect_block_exprs(body, out);
            }
            StmtKind::Region { body } | StmtKind::Parallel { body, .. } => {
                collect_block_exprs(body, out)
            }
            StmtKind::For { iter, body, .. } => {
                out.push(iter);
                collect_block_exprs(body, out);
            }
            StmtKind::ForType { body, .. }
            | StmtKind::ForField { body, .. }
            | StmtKind::ForItem { body, .. } => collect_block_exprs(body, out),
            StmtKind::When { arms, else_block } => {
                for (_, body) in arms {
                    collect_block_exprs(body, out);
                }
                if let Some(block) = else_block {
                    collect_block_exprs(block, out);
                }
            }
            StmtKind::Return(Some(e)) => out.push(e),
            StmtKind::Return(None) => {}
        }
    }

    fn scan_block(
        block: &ast::Block,
        res: &Resolution,
        candidates: &HashMap<DefId, NodeId>,
        escaping: &mut HashSet<NodeId>,
    ) {
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            scan_stmt(stmt, res, candidates, escaping);
        }
    }

    fn scan_stmt(
        stmt: &ast::Stmt,
        res: &Resolution,
        candidates: &HashMap<DefId, NodeId>,
        escaping: &mut HashSet<NodeId>,
    ) {
        use ast::StmtKind;
        match &stmt.kind {
            StmtKind::Let {
                init: Some(init), ..
            } => {
                scan_expr(init, res, candidates, false, escaping);
            }
            StmtKind::Expr(e) => scan_expr(e, res, candidates, false, escaping),
            StmtKind::If { cond, then, els } => {
                scan_expr(cond, res, candidates, false, escaping);
                scan_block(then, res, candidates, escaping);
                if let Some(els) = els {
                    scan_stmt(els, res, candidates, escaping);
                }
            }
            StmtKind::IfLet {
                scrutinee,
                then,
                els,
                ..
            } => {
                scan_expr(scrutinee, res, candidates, false, escaping);
                scan_block(then, res, candidates, escaping);
                if let Some(els) = els {
                    scan_stmt(els, res, candidates, escaping);
                }
            }
            StmtKind::While { cond, body } => {
                scan_expr(cond, res, candidates, false, escaping);
                scan_block(body, res, candidates, escaping);
            }
            StmtKind::WhileLet {
                scrutinee, body, ..
            } => {
                scan_expr(scrutinee, res, candidates, false, escaping);
                scan_block(body, res, candidates, escaping);
            }
            StmtKind::Region { body }
            | StmtKind::Parallel { body, .. }
            | StmtKind::ForType { body, .. }
            | StmtKind::ForField { body, .. }
            | StmtKind::ForItem { body, .. }
            | StmtKind::Concurrent { body }
            | StmtKind::Spawn { body } => scan_block(body, res, candidates, escaping),
            StmtKind::For { iter, body, .. } => {
                scan_expr(iter, res, candidates, false, escaping);
                scan_block(body, res, candidates, escaping);
            }
            StmtKind::Return(Some(e)) => scan_expr(e, res, candidates, false, escaping),
            StmtKind::When { arms, else_block } => {
                for (_, b) in arms {
                    scan_block(b, res, candidates, escaping);
                }
                if let Some(b) = else_block {
                    scan_block(b, res, candidates, escaping);
                }
            }
            StmtKind::Match { scrutinee, arms } => {
                scan_expr(scrutinee, res, candidates, false, escaping);
                for arm in arms {
                    scan_block(&arm.body, res, candidates, escaping);
                }
            }
            _ => {}
        }
    }

    /// Call edges between let-bound closure candidates in one function body.
    ///
    /// Returns `(edges, late_calls)`: `edges[caller]` holds the candidates called
    /// anywhere inside `caller`'s body; `late_calls` holds candidates called from
    /// a context that may outlive the frame (inside a stored/returned closure
    /// literal, or inside a nested function item whose own call sites are
    /// unknown). Calls at the frame top level execute while the frame is alive
    /// and produce no edge. A nested candidate literal owns its interior calls.
    fn call_edges(
        body: &ast::Block,
        res: &Resolution,
        candidates: &HashMap<DefId, NodeId>,
    ) -> (HashMap<NodeId, Vec<NodeId>>, HashSet<NodeId>) {
        use ast::{ExprKind, StmtKind};

        /// Node ids of let-bound closure literals (edge owners and targets).
        fn is_candidate(expr_id: NodeId, candidates: &HashMap<DefId, NodeId>) -> bool {
            candidates.values().any(|node| *node == expr_id)
        }

        fn callee_candidate(
            expr: &ast::Expr,
            res: &Resolution,
            candidates: &HashMap<DefId, NodeId>,
        ) -> Option<NodeId> {
            if let ExprKind::Path(_) = &expr.kind {
                if let Some(def) = res.def_of(expr.id) {
                    return candidates.get(&def).copied();
                }
            }
            None
        }

        #[allow(clippy::too_many_arguments)]
        fn walk_expr(
            expr: &ast::Expr,
            res: &Resolution,
            candidates: &HashMap<DefId, NodeId>,
            callee_pos: bool,
            current: Option<NodeId>,
            late_ctx: bool,
            edges: &mut HashMap<NodeId, Vec<NodeId>>,
            late_calls: &mut HashSet<NodeId>,
        ) {
            diag::cancel::checkpoint();
            // Direct callee use of a candidate: safe at the live frame top
            // level, an edge inside an owner, immediately late otherwise.
            if callee_pos {
                if let Some(node) = callee_candidate(expr, res, candidates) {
                    if late_ctx {
                        late_calls.insert(node);
                    } else if let Some(owner) = current {
                        edges.entry(owner).or_default().push(node);
                    }
                    return;
                }
            }
            match &expr.kind {
                ExprKind::Call { callee, args } => {
                    walk_expr(
                        callee, res, candidates, true, current, late_ctx, edges, late_calls,
                    );
                    for a in args {
                        walk_expr(
                            a, res, candidates, false, current, late_ctx, edges, late_calls,
                        );
                    }
                }
                ExprKind::Closure { body: inner, .. } => {
                    if is_candidate(expr.id, candidates) {
                        // A candidate owns its interior calls; its own lateness
                        // propagates through the fixpoint.
                        walk_block(
                            inner,
                            res,
                            candidates,
                            Some(expr.id),
                            false,
                            edges,
                            late_calls,
                        );
                    } else if callee_pos && !late_ctx {
                        // Immediately invoked: runs during the enclosing execution.
                        walk_block(inner, res, candidates, current, false, edges, late_calls);
                    } else {
                        // Stored/returned/passed literal: may run after the frame.
                        walk_block(inner, res, candidates, None, true, edges, late_calls);
                    }
                }
                ExprKind::Block(block) => {
                    walk_block(block, res, candidates, current, late_ctx, edges, late_calls);
                }
                ExprKind::If { cond, then, els } => {
                    walk_expr(
                        cond, res, candidates, false, current, late_ctx, edges, late_calls,
                    );
                    walk_block(then, res, candidates, current, late_ctx, edges, late_calls);
                    if let Some(els) = els {
                        walk_expr(
                            els, res, candidates, false, current, late_ctx, edges, late_calls,
                        );
                    }
                }
                _ => {
                    for child in expr_children(expr) {
                        walk_expr(
                            child, res, candidates, false, current, late_ctx, edges, late_calls,
                        );
                    }
                }
            }
        }

        fn walk_block(
            block: &ast::Block,
            res: &Resolution,
            candidates: &HashMap<DefId, NodeId>,
            current: Option<NodeId>,
            late_ctx: bool,
            edges: &mut HashMap<NodeId, Vec<NodeId>>,
            late_calls: &mut HashSet<NodeId>,
        ) {
            for stmt in &block.stmts {
                diag::cancel::checkpoint();
                walk_stmt(stmt, res, candidates, current, late_ctx, edges, late_calls);
            }
        }

        #[allow(clippy::too_many_arguments)]
        fn walk_stmt(
            stmt: &ast::Stmt,
            res: &Resolution,
            candidates: &HashMap<DefId, NodeId>,
            current: Option<NodeId>,
            late_ctx: bool,
            edges: &mut HashMap<NodeId, Vec<NodeId>>,
            late_calls: &mut HashSet<NodeId>,
        ) {
            match &stmt.kind {
                StmtKind::Let {
                    init: Some(init), ..
                } => walk_expr(
                    init, res, candidates, false, current, late_ctx, edges, late_calls,
                ),
                StmtKind::Expr(e) => walk_expr(
                    e, res, candidates, false, current, late_ctx, edges, late_calls,
                ),
                StmtKind::If { cond, then, els } => {
                    walk_expr(
                        cond, res, candidates, false, current, late_ctx, edges, late_calls,
                    );
                    walk_block(then, res, candidates, current, late_ctx, edges, late_calls);
                    if let Some(els) = els {
                        walk_stmt(els, res, candidates, current, late_ctx, edges, late_calls);
                    }
                }
                StmtKind::IfLet {
                    scrutinee,
                    then,
                    els,
                    ..
                } => {
                    walk_expr(
                        scrutinee, res, candidates, false, current, late_ctx, edges, late_calls,
                    );
                    walk_block(then, res, candidates, current, late_ctx, edges, late_calls);
                    if let Some(els) = els {
                        walk_stmt(els, res, candidates, current, late_ctx, edges, late_calls);
                    }
                }
                StmtKind::While { cond, body } => {
                    walk_expr(
                        cond, res, candidates, false, current, late_ctx, edges, late_calls,
                    );
                    walk_block(body, res, candidates, current, late_ctx, edges, late_calls);
                }
                StmtKind::WhileLet {
                    scrutinee, body, ..
                } => {
                    walk_expr(
                        scrutinee, res, candidates, false, current, late_ctx, edges, late_calls,
                    );
                    walk_block(body, res, candidates, current, late_ctx, edges, late_calls);
                }
                StmtKind::Region { body }
                | StmtKind::Parallel { body, .. }
                | StmtKind::ForType { body, .. }
                | StmtKind::ForField { body, .. }
                | StmtKind::ForItem { body, .. } => {
                    walk_block(body, res, candidates, current, late_ctx, edges, late_calls)
                }
                // CR-hir-04: a spawn/task body is a distinct execution context:
                // a candidate called there may run after the frame dies, so the
                // call is a late call even at the body's top level.
                StmtKind::Concurrent { body } | StmtKind::Spawn { body } => {
                    walk_block(body, res, candidates, current, true, edges, late_calls)
                }
                StmtKind::For { iter, body, .. } => {
                    walk_expr(
                        iter, res, candidates, false, current, late_ctx, edges, late_calls,
                    );
                    walk_block(body, res, candidates, current, late_ctx, edges, late_calls);
                }
                StmtKind::Return(Some(e)) => walk_expr(
                    e, res, candidates, false, current, late_ctx, edges, late_calls,
                ),
                StmtKind::When { arms, else_block } => {
                    for (_, b) in arms {
                        walk_block(b, res, candidates, current, late_ctx, edges, late_calls);
                    }
                    if let Some(b) = else_block {
                        walk_block(b, res, candidates, current, late_ctx, edges, late_calls);
                    }
                }
                StmtKind::Match { scrutinee, arms } => {
                    walk_expr(
                        scrutinee, res, candidates, false, current, late_ctx, edges, late_calls,
                    );
                    for arm in arms {
                        walk_block(
                            &arm.body, res, candidates, current, late_ctx, edges, late_calls,
                        );
                    }
                }
                // Nested function items execute in an unknown (possibly late)
                // context: a nested item cannot be returned or stored as a value,
                // but it may be called from an escaping closure, so calls inside
                // it mark their targets late. (Over-conservative when the nested
                // item is only frame-called; sound either way.)
                StmtKind::Item(_) => {
                    if let StmtKind::Item(ast::Item::Fn(decl)) = &stmt.kind {
                        walk_block(&decl.body, res, candidates, None, true, edges, late_calls);
                    }
                }
                _ => {}
            }
        }

        let mut edges: HashMap<NodeId, Vec<NodeId>> = HashMap::new();
        let mut late_calls: HashSet<NodeId> = HashSet::new();
        walk_block(
            body,
            res,
            candidates,
            None,
            false,
            &mut edges,
            &mut late_calls,
        );
        (edges, late_calls)
    }
    let mut candidates: HashMap<DefId, NodeId> = HashMap::new();
    find_candidates(body, res, &mut candidates);
    let mut escaping: HashSet<NodeId> = HashSet::new();
    scan_block(body, res, &candidates, &mut escaping);
    // Rev 3 (Phase 17, G03): transitive closure-call rule. A closure called
    // from an escaping closure may execute after the frame dies, so it is
    // escaping for capture-kind purposes. Fixpoint over intra-body edges.
    let (edges, late_calls) = call_edges(body, res, &candidates);
    let mut late: HashSet<NodeId> = escaping;
    for node in late_calls {
        late.insert(node);
    }
    loop {
        diag::cancel::checkpoint();
        let mut added = false;
        for (caller, callees) in &edges {
            if !late.contains(caller) {
                continue;
            }
            for callee in callees {
                added |= late.insert(*callee);
            }
        }
        if !added {
            break;
        }
    }
    candidates
        .values()
        .copied()
        .filter(|node| !late.contains(node))
        .collect()
}

/// The argument expressions a call passes by `write` (the receiver of a method call
/// included), by node id. Supplied by the lowering, which knows the callee's parameters.
pub(crate) type WriteArgs<'a> = &'a dyn Fn(&ast::Expr) -> Vec<NodeId>;

/// Whether a captured free variable `def` is mutated or moved inside the
/// closure `body` (Phase 17 capture-kind analysis). Async outlines enable
/// `await_moves` so awaiting a captured root transfers it into the child.
pub(crate) fn capture_usage(
    body: &ast::Block,
    res: &Resolution,
    def: DefId,
    write_args: WriteArgs,
    await_moves: bool,
) -> (bool, bool) {
    let (mutated, moved) = walk_uses(body, res, Some(def), write_args, await_moves);
    (mutated.contains(&def), moved.contains(&def))
}

/// Every local assigned (or passed by `write`) anywhere in `body`, nested closures
/// included (Phase 17 §5.2, A47-07): a Copy capture of such a local is by reference.
pub(crate) fn assigned_locals(
    body: &ast::Block,
    res: &Resolution,
    write_args: WriteArgs,
) -> HashSet<DefId> {
    walk_uses(body, res, None, write_args, false).0
}

/// The locals mutated and the locals moved in `body`: all of them when `def` is `None`,
/// otherwise only `def` can enter the sets.
fn walk_uses(
    body: &ast::Block,
    res: &Resolution,
    def: Option<DefId>,
    write_args: WriteArgs,
    await_moves: bool,
) -> (HashSet<DefId>, HashSet<DefId>) {
    let mut mutated = HashSet::new();
    let mut moved = HashSet::new();

    fn children(expr: &ast::Expr) -> Vec<&ast::Expr> {
        use ast::{ExprKind, TemplatePart};
        let mut out: Vec<&ast::Expr> = Vec::new();
        match &expr.kind {
            ExprKind::Binary { lhs, rhs, .. } => {
                out.push(lhs);
                out.push(rhs);
            }
            ExprKind::Arg { value: operand, .. }
            | ExprKind::Unary { operand, .. }
            | ExprKind::Field { base: operand, .. }
            | ExprKind::Is {
                scrutinee: operand, ..
            }
            | ExprKind::Move(operand) => out.push(operand),
            ExprKind::TryElse { operand, residual } => {
                out.push(operand);
                if let ast::ElseResidual::Fallback(e) = residual {
                    out.push(e);
                }
            }
            ExprKind::Index { base, index } => {
                out.push(base);
                out.push(index);
            }
            ExprKind::StructLit { fields, .. } => {
                out.extend(fields.iter().filter_map(|f| f.value.as_ref()));
            }
            ExprKind::VariantStructLit { base, fields, .. } => {
                out.push(base);
                out.extend(fields.iter().filter_map(|f| f.value.as_ref()));
            }
            ExprKind::Template { parts } => {
                out.extend(parts.iter().filter_map(|p| match p {
                    TemplatePart::Interp(e) => Some(e),
                    TemplatePart::Text(_) => None,
                }));
            }
            ExprKind::Tuple(elems) | ExprKind::Array(elems) => out.extend(elems.iter()),
            ExprKind::ArrayRepeat { value, count } => {
                out.push(value);
                out.push(count);
            }
            ExprKind::ResultCtor { value, .. } => out.push(value),
            ExprKind::Range { start, end, .. } => {
                out.extend(start.as_deref());
                out.extend(end.as_deref());
            }
            ExprKind::Assign { target, value, .. } => {
                out.push(target);
                out.push(value);
            }
            // A call's callee and arguments are walked, so a mutation or a closure inside an
            // argument is seen (A47-07: `write` arguments are found by the `Call` arm of `walk_expr`).
            ExprKind::Call { callee, args } => {
                out.push(callee);
                out.extend(args.iter());
            }
            // CR-hir-04: a mutation/move inside an awaited operand is still a
            // use of the captured variable.
            ExprKind::Await(operand) => out.push(operand),
            ExprKind::ParallelFor { lowered, .. } => out.push(lowered),
            _ => {}
        }
        out
    }

    /// The path expression an assignment target is a projection of (`c` in `c.n` or `c[i]`).
    fn assign_root(target: &ast::Expr) -> Option<&ast::Expr> {
        use ast::ExprKind;
        match &target.kind {
            ExprKind::Path(_) => Some(target),
            ExprKind::Arg { value, .. } => assign_root(value),
            ExprKind::Field { base, .. } | ExprKind::Index { base, .. } => assign_root(base),
            _ => None,
        }
    }

    fn walk_expr(
        expr: &ast::Expr,
        res: &Resolution,
        def: Option<DefId>,
        write_args: WriteArgs,
        await_moves: bool,
        mutated: &mut HashSet<DefId>,
        moved: &mut HashSet<DefId>,
    ) {
        use ast::ExprKind;
        if let ExprKind::Assign { target, .. } = &expr.kind {
            // A store through a projection (`c.n = …`, `c[i] = …`) mutates its root local, so a
            // by-value capture of that local would lose the write.
            if let Some(root) = assign_root(target) {
                mark(root, res, def, mutated);
            }
        }
        if let ExprKind::Move(inner) = &expr.kind {
            if let ExprKind::Path(_) = &inner.kind {
                mark(inner, res, def, moved);
            }
        }
        if await_moves {
            if let ExprKind::Await(operand) = &expr.kind {
                // The child must own a consumed capture even before T specializes
                // to Task<U>; Copy immediate instances still copy during lowering.
                if let Some(root) = assign_root(operand) {
                    mark(root, res, def, moved);
                }
            }
        }
        // An argument passed to a `write` parameter (or a `write self` receiver) is mutated
        // by the callee, so its root local is mutated here (Phase 17 §5.2, A47-07).
        if let ExprKind::Call { callee, args } = &expr.kind {
            let passed = write_args(expr);
            let receiver = match &callee.kind {
                ExprKind::Field { base, .. } => Some(&**base),
                _ => None,
            };
            for arg in args.iter().chain(receiver) {
                if passed.contains(&arg.id) {
                    if let Some(root) = assign_root(arg) {
                        mark(root, res, def, mutated);
                    }
                }
            }
        }
        // Block-shaped expressions do not traverse through `children`; walk
        // their statements so a mutation inside an `if`/`try … else` handler
        // block is seen (and the capture is by-reference, not by-value).
        if let ExprKind::Block(block) = &expr.kind {
            walk_block(block, res, def, write_args, await_moves, mutated, moved);
            return;
        }
        if let ExprKind::If { cond, then, els } = &expr.kind {
            walk_expr(cond, res, def, write_args, await_moves, mutated, moved);
            walk_block(then, res, def, write_args, await_moves, mutated, moved);
            if let Some(e) = els {
                walk_expr(e, res, def, write_args, await_moves, mutated, moved);
            }
            return;
        }
        // Phase 46 §2 (P46.2.u7): a value `match` is block-shaped; walk its
        // scrutinee, guards and arm bodies so a mutation/move inside an arm is
        // seen (the capture is then by-reference, not by-value).
        if let ExprKind::Match { scrutinee, arms } = &expr.kind {
            walk_expr(scrutinee, res, def, write_args, await_moves, mutated, moved);
            for arm in arms {
                if let Some(g) = &arm.guard {
                    walk_expr(g, res, def, write_args, await_moves, mutated, moved);
                }
                walk_block(&arm.body, res, def, write_args, await_moves, mutated, moved);
            }
            return;
        }
        if let ExprKind::TryElse { operand, residual } = &expr.kind {
            walk_expr(operand, res, def, write_args, await_moves, mutated, moved);
            match residual {
                ast::ElseResidual::Return => {}
                ast::ElseResidual::Bind { body, .. } => {
                    walk_block(body, res, def, write_args, await_moves, mutated, moved)
                }
                ast::ElseResidual::Fallback(e) => {
                    walk_expr(e, res, def, write_args, await_moves, mutated, moved)
                }
            }
            return;
        }
        // A closure nested in this body captures through it: a mutation or move in the nested
        // body is the enclosing closure's too (Phase 54 rev 9, condition 7 (d)).
        if let ExprKind::Closure { body: nested, .. } = &expr.kind {
            walk_block(nested, res, def, write_args, await_moves, mutated, moved);
            return;
        }
        for child in children(expr) {
            walk_expr(child, res, def, write_args, await_moves, mutated, moved);
        }
    }

    fn walk_block(
        block: &ast::Block,
        res: &Resolution,
        def: Option<DefId>,
        write_args: WriteArgs,
        await_moves: bool,
        mutated: &mut HashSet<DefId>,
        moved: &mut HashSet<DefId>,
    ) {
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            walk_stmt(stmt, res, def, write_args, await_moves, mutated, moved);
        }
    }

    fn walk_stmt(
        stmt: &ast::Stmt,
        res: &Resolution,
        def: Option<DefId>,
        write_args: WriteArgs,
        await_moves: bool,
        mutated: &mut HashSet<DefId>,
        moved: &mut HashSet<DefId>,
    ) {
        use ast::StmtKind;
        match &stmt.kind {
            StmtKind::Let { init: Some(e), .. } => {
                walk_expr(e, res, def, write_args, await_moves, mutated, moved);
            }
            StmtKind::Expr(e) => walk_expr(e, res, def, write_args, await_moves, mutated, moved),
            StmtKind::If { cond, then, els } => {
                walk_expr(cond, res, def, write_args, await_moves, mutated, moved);
                walk_block(then, res, def, write_args, await_moves, mutated, moved);
                if let Some(s) = els {
                    walk_stmt(s, res, def, write_args, await_moves, mutated, moved);
                }
            }
            StmtKind::IfLet {
                scrutinee,
                then,
                els,
                ..
            } => {
                walk_expr(scrutinee, res, def, write_args, await_moves, mutated, moved);
                walk_block(then, res, def, write_args, await_moves, mutated, moved);
                if let Some(s) = els {
                    walk_stmt(s, res, def, write_args, await_moves, mutated, moved);
                }
            }
            StmtKind::While { cond, body } => {
                walk_expr(cond, res, def, write_args, await_moves, mutated, moved);
                walk_block(body, res, def, write_args, await_moves, mutated, moved);
            }
            StmtKind::WhileLet {
                scrutinee, body, ..
            } => {
                walk_expr(scrutinee, res, def, write_args, await_moves, mutated, moved);
                walk_block(body, res, def, write_args, await_moves, mutated, moved);
            }
            StmtKind::Parallel {
                body,
                iteration: true,
                ..
            } => {
                // The outlined body reads its captures through their address (every pooled capture is
                // by reference), so any use of `def` in it makes the capture by reference.
                if let Some(def) = def {
                    if crate::lower::references_free(body, res, def) {
                        mutated.insert(def);
                    }
                }
                walk_block(body, res, def, write_args, await_moves, mutated, moved);
            }
            StmtKind::Region { body }
            | StmtKind::Parallel { body, .. }
            | StmtKind::ForType { body, .. }
            | StmtKind::ForField { body, .. }
            | StmtKind::ForItem { body, .. }
            | StmtKind::Concurrent { body }
            | StmtKind::Spawn { body } => {
                walk_block(body, res, def, write_args, await_moves, mutated, moved)
            }
            StmtKind::For { iter, body, .. } => {
                walk_expr(iter, res, def, write_args, await_moves, mutated, moved);
                walk_block(body, res, def, write_args, await_moves, mutated, moved);
            }
            StmtKind::Return(Some(e)) => {
                walk_expr(e, res, def, write_args, await_moves, mutated, moved)
            }
            StmtKind::When { arms, else_block } => {
                for (_, b) in arms {
                    walk_block(b, res, def, write_args, await_moves, mutated, moved);
                }
                if let Some(b) = else_block {
                    walk_block(b, res, def, write_args, await_moves, mutated, moved);
                }
            }
            StmtKind::Match { scrutinee, arms } => {
                walk_expr(scrutinee, res, def, write_args, await_moves, mutated, moved);
                for arm in arms {
                    walk_block(&arm.body, res, def, write_args, await_moves, mutated, moved);
                }
            }
            _ => {}
        }
    }

    /// Records `expr`'s local in `set` when it is a path to `def` (or to any local, in whole-body mode).
    fn mark(expr: &ast::Expr, res: &Resolution, def: Option<DefId>, set: &mut HashSet<DefId>) {
        if let Some(d) = res.def_of(expr.id) {
            if def.is_none_or(|x| x == d) {
                set.insert(d);
            }
        }
    }

    walk_block(
        body,
        res,
        def,
        write_args,
        await_moves,
        &mut mutated,
        &mut moved,
    );
    (mutated, moved)
}

/// Checks region escape rules across a lowered HIR (Phase 21).
///
/// A `region { ... }` block owns the heap values allocated inside it. Those
/// values must not outlive the block: using a region-owned local after the
/// region exits, returning one from inside the region, or **storing one into a
/// place that outlives the region** (Phase 21 §5.5) is rejected with **E2101**.
/// This is a scope-based check over HIR.
pub fn check_regions(hir: &Hir, check: &ty::CheckResult) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    // Outlining must not hide stores to an outer receiver. A worker has
    // its own local numbering, and captures refer to the enclosing frame.
    let functions = hir.functions.iter().map(|f| (&f.body, false));
    let workers = hir
        .closures
        .iter()
        .filter(|c| c.is_parallel_worker)
        .map(|c| (&c.body, true));
    for (body, is_worker) in functions.chain(workers) {
        let mut owned = HashSet::new();
        collect_owned(&body.stmts, &mut owned);
        let local_spans: HashMap<HirLocalId, span::Span> = body
            .locals
            .iter()
            .map(|local| (local.id, local.span))
            .collect();
        let mut active: Vec<HashSet<HirLocalId>> = Vec::new();
        if is_worker {
            active.push(body.locals.iter().map(|local| local.id).collect());
        }
        walk_stmts(
            &body.stmts,
            &owned,
            &mut active,
            check,
            &local_spans,
            &mut errors,
        );
    }
    errors
}

fn collect_owned(stmts: &[Stmt], owned: &mut HashSet<HirLocalId>) {
    for stmt in stmts {
        diag::cancel::checkpoint();
        match stmt {
            Stmt::Region { body, locals } | Stmt::Parallel { body, locals, .. } => {
                owned.extend(locals.iter().copied());
                collect_owned(body, owned);
            }
            Stmt::If { then, els, .. } => {
                collect_owned(then, owned);
                collect_owned(els, owned);
            }
            Stmt::Block(body) => collect_owned(body, owned),
            Stmt::Loop { body, .. } => collect_owned(body, owned),
            _ => {}
        }
    }
}

fn walk_stmts(
    stmts: &[Stmt],
    owned: &HashSet<HirLocalId>,
    active: &mut Vec<HashSet<HirLocalId>>,
    check: &ty::CheckResult,
    local_spans: &HashMap<HirLocalId, span::Span>,
    errors: &mut Vec<Diagnostic>,
) {
    for stmt in stmts {
        diag::cancel::checkpoint();
        match stmt {
            Stmt::Region { body, locals } | Stmt::Parallel { body, locals, .. } => {
                active.push(locals.iter().copied().collect());
                walk_stmts(body, owned, active, check, local_spans, errors);
                active.pop();
            }
            Stmt::Block(body) => {
                walk_stmts(body, owned, active, check, local_spans, errors);
            }
            // Phase 47 §24: `join;` holds no storage, so it binds nothing.
            Stmt::Join => {}
            // Phase 47 §4: a `concurrent`/`spawn` body is walked in place; its locals
            // are locals of the enclosing body's walk.
            Stmt::Concurrent { body } | Stmt::Spawn { body, .. } => {
                walk_stmts(body, owned, active, check, local_spans, errors)
            }
            Stmt::Let { init, .. } => {
                if let Some(init) = init {
                    check_expr(init, owned, active, local_spans, errors);
                }
            }
            Stmt::Assign { target, value } => {
                check_expr(value, owned, active, local_spans, errors);
                check_expr(target, owned, active, local_spans, errors);
                check_region_store(target, value, active, check, local_spans, errors);
            }
            Stmt::Expr(expr) => {
                check_expr(expr, owned, active, local_spans, errors);
                match expr {
                    // A source-level assignment is an `Expr::Assign` in statement position.
                    Expr::Assign { target, value, .. } => {
                        check_region_store(target, value, active, check, local_spans, errors)
                    }
                    // A call whose receiver outlives the region may store a region argument.
                    Expr::Call { callee, args, .. } => {
                        check_region_call(callee, args, active, check, local_spans, errors)
                    }
                    _ => {}
                }
            }
            Stmt::If { cond, then, els } => {
                check_expr(cond, owned, active, local_spans, errors);
                walk_stmts(then, owned, active, check, local_spans, errors);
                walk_stmts(els, owned, active, check, local_spans, errors);
            }
            Stmt::Loop { body, .. } => walk_stmts(body, owned, active, check, local_spans, errors),
            Stmt::ForTypePack { body, .. } => {
                walk_stmts(body, owned, active, check, local_spans, errors)
            }
            Stmt::ForTypeFields { body, .. } | Stmt::InstanceExpansion { body, .. } => {
                walk_stmts(body, owned, active, check, local_spans, errors)
            }
            Stmt::ForTypeInterfaces { body, .. } => {
                walk_stmts(body, owned, active, check, local_spans, errors)
            }
            Stmt::ForTypeGenericArgs { body, .. } => {
                walk_stmts(body, owned, active, check, local_spans, errors)
            }
            Stmt::ForTypeElements { body, .. } => {
                walk_stmts(body, owned, active, check, local_spans, errors)
            }
            Stmt::When { arms, else_block } => {
                for (_, body) in arms {
                    walk_stmts(body, owned, active, check, local_spans, errors);
                }
                walk_stmts(else_block, owned, active, check, local_spans, errors);
            }
            Stmt::Break | Stmt::Continue => {}
            Stmt::Return(value) => {
                if let Some(value) = value {
                    check_expr(value, owned, active, local_spans, errors);
                    // Returning a region-owned value from inside its region
                    // escapes the arena.
                    if let Some(current) = active.last() {
                        if expr_uses_any(value, current) {
                            errors.push(region_escape_error(escape_span(
                                value,
                                active,
                                local_spans,
                            )));
                        }
                    }
                }
            }
        }
    }
}

/// Phase 21 §5.5: a region value stored into a place that outlives the region escapes it.
/// The destination is longer-lived when its root local is not one of the active regions'
/// locals (or it has no local root: a global or `static let`). The stored value must carry
/// region memory: a read of an active region local whose type owns heap state (`string`,
/// `[T]`, a class handle, or an aggregate containing one). A `Copy` scalar read from a
/// region local stays allowed, since it owns nothing that the arena frees.
fn check_region_store(
    target: &Expr,
    value: &Expr,
    active: &[HashSet<HirLocalId>],
    check: &ty::CheckResult,
    local_spans: &HashMap<HirLocalId, span::Span>,
    errors: &mut Vec<Diagnostic>,
) {
    if active.is_empty() {
        return;
    }
    let dest_inside =
        place_root_local(target).is_some_and(|local| active.iter().any(|set| set.contains(&local)));
    if dest_inside {
        return;
    }
    let reads_region = expr_locals(value)
        .into_iter()
        .any(|local| active.iter().any(|set| set.contains(&local)));
    let allocates = is_fresh_allocation(value);
    if (reads_region || allocates) && owns_heap(check, expr_type(value)) {
        errors.push(region_escape_error(escape_span(value, active, local_spans)));
    }
}

/// True for an expression that produces freshly allocated storage — a call, a format, or a
/// constructor. A constant or a place read (`Local`/`Global`/`Static`/`Field`/`Index`) names
/// storage that already exists and is handled by [`check_expr`] instead.
fn is_fresh_allocation(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Call { .. }
            | Expr::Format { .. }
            | Expr::StructCtor { .. }
            | Expr::ArrayRepeat { .. }
            | Expr::Closure { .. }
    )
}

/// Phase 21 §5.5: a region value passed into a call whose receiver is a place that outlives
/// the region escapes it. A method call's receiver is its first argument; when that receiver
/// is outside every active region, a heap-owning region value among the remaining arguments
/// may be stored into it (`outer.push(s)`). A free call whose first argument is not an outer
/// place (`print(s)`, `f(s)`) is not this shape, and a `Copy` scalar carries no arena memory.
fn check_region_call(
    callee: &Callee,
    args: &[Expr],
    active: &[HashSet<HirLocalId>],
    check: &ty::CheckResult,
    local_spans: &HashMap<HirLocalId, span::Span>,
    errors: &mut Vec<Diagnostic>,
) {
    if active.is_empty()
        || matches!(callee, Callee::BuiltinPrint | Callee::BuiltinPrintln)
        || args.len() < 2
    {
        return;
    }
    let receiver_outside = match place_root_local(&args[0]) {
        Some(local) => !active.iter().any(|set| set.contains(&local)),
        None => true,
    };
    if !receiver_outside {
        return;
    }
    // ConcurrentMap callbacks are synchronous and never stored.
    // Other arguments still need the normal escape checks.
    let map_op = match callee {
        Callee::Direct { def, .. } => check.tables.concurrent_map_ops.get(def),
        _ => None,
    };
    for (index, arg) in args.iter().enumerate().skip(1) {
        if map_op.is_some() {
            if map_op == Some(&true) && index == 2 {
                continue;
            }
            // A concrete pointer-free entry can have a destructor but cannot
            // carry any storage allocated in the current region.
            let ty = check.cx.resolve(expr_type(arg));
            if matches!(check.cx.kind(ty), ty::TyKind::Struct(_, _))
                && ty::is_concrete(&check.cx, ty)
                && !ty::type_has_pointer(&check.cx, &check.tables, &check.struct_instances, ty)
            {
                continue;
            }
        }
        let reads_region = expr_locals(arg)
            .into_iter()
            .any(|local| active.iter().any(|set| set.contains(&local)));
        if (reads_region || is_fresh_allocation(arg)) && owns_heap(check, expr_type(arg)) {
            errors.push(region_escape_error(escape_span(arg, active, local_spans)));
            return;
        }
    }
}

/// The root local of an assignment target place, if it has one.
fn place_root_local(expr: &Expr) -> Option<HirLocalId> {
    match expr {
        Expr::Local(id, _, _) => Some(*id),
        Expr::Field { base, .. }
        | Expr::Index { base, .. }
        | Expr::SliceTail { base, .. }
        | Expr::SliceRange { base, .. } => place_root_local(base),
        Expr::TupleField { value, .. } | Expr::Payload { value, .. } => place_root_local(value),
        _ => None,
    }
}

/// True when a value of `ty` owns heap state that the region arena would free.
fn owns_heap(check: &ty::CheckResult, ty: ty::TyId) -> bool {
    ty::needs_drop(check, ty) || ty::requires_traced_storage(check, ty)
}

fn check_expr(
    expr: &Expr,
    owned: &HashSet<HirLocalId>,
    active: &[HashSet<HirLocalId>],
    local_spans: &HashMap<HirLocalId, span::Span>,
    errors: &mut Vec<Diagnostic>,
) {
    for local in expr_locals(expr) {
        if owned.contains(&local) && !active.iter().any(|set| set.contains(&local)) {
            errors.push(region_escape_error(local_spans.get(&local).copied()));
        }
    }
}

/// The span E2101 anchors at (P00.6.2): the declaration of the first region-owned
/// local the expression reads, else the expression creating the value.
fn escape_span(
    expr: &Expr,
    active: &[HashSet<HirLocalId>],
    local_spans: &HashMap<HirLocalId, span::Span>,
) -> Option<span::Span> {
    for local in expr_locals(expr) {
        if active.iter().any(|set| set.contains(&local)) {
            if let Some(span) = local_spans.get(&local) {
                return Some(*span);
            }
        }
    }
    match expr {
        Expr::Call { span, .. }
        | Expr::StructCtor { span, .. }
        | Expr::Closure { span, .. }
        | Expr::Format { span, .. }
        | Expr::ArrayRepeat { span, .. } => Some(*span),
        _ => None,
    }
}

fn region_escape_error(span: Option<span::Span>) -> Diagnostic {
    let diagnostic = Diagnostic::error("E2101", "region value escapes its region");
    match span {
        Some(span) => diagnostic.with_primary(
            span,
            "this storage is owned by an enclosing `region` and would dangle after it exits",
        ),
        None => diagnostic.unlocated().with_note(Diagnostic::note(
            "the escaping value has no recorded source span",
        )),
    }
}

fn expr_uses_any(expr: &Expr, set: &HashSet<HirLocalId>) -> bool {
    expr_locals(expr).into_iter().any(|l| set.contains(&l))
}

/// Collects the locals referenced by an expression.
fn expr_locals(expr: &Expr) -> Vec<HirLocalId> {
    let mut out = Vec::new();
    collect_expr_locals(expr, &mut out);
    out
}

pub(crate) fn collect_expr_locals(expr: &Expr, out: &mut Vec<HirLocalId>) {
    diag::cancel::checkpoint();
    match expr {
        Expr::ArrayLen(_, _)
        | Expr::Const(_, _)
        | Expr::Error(_)
        | Expr::EnvLoad { .. }
        | Expr::FnRef { .. }
        | Expr::Global(..)
        | Expr::Static(..) => {}
        Expr::Local(id, ..) => out.push(*id),
        Expr::UnknownBox { value, .. } | Expr::UnknownPayload { value, .. } => {
            collect_expr_locals(value, out)
        }
        Expr::Binary { lhs, rhs, .. } => {
            collect_expr_locals(lhs, out);
            collect_expr_locals(rhs, out);
        }
        Expr::Unary { operand, .. } => collect_expr_locals(operand, out),
        Expr::Field { base, .. } => collect_expr_locals(base, out),
        Expr::Index { base, index, .. } => {
            collect_expr_locals(base, out);
            collect_expr_locals(index, out);
        }
        Expr::SliceTail { base, start, .. } => {
            collect_expr_locals(base, out);
            collect_expr_locals(start, out);
        }
        Expr::SliceRange {
            base, start, end, ..
        } => {
            collect_expr_locals(base, out);
            if let Some(start) = start {
                collect_expr_locals(start, out);
            }
            if let Some(end) = end {
                collect_expr_locals(end, out);
            }
        }
        Expr::Call { callee, args, .. } => {
            if let Callee::Indirect(expr) = callee {
                collect_expr_locals(expr, out);
            }
            for arg in args {
                collect_expr_locals(arg, out);
            }
        }
        Expr::StructCtor { args, .. } => {
            for arg in args {
                collect_expr_locals(arg, out);
            }
        }
        Expr::VecCtor { args, .. } => {
            for arg in args {
                collect_expr_locals(arg, out);
            }
        }
        Expr::VecSwizzle { value, .. } => collect_expr_locals(value, out),
        Expr::VecReduceAdd { value, .. } => collect_expr_locals(value, out),
        Expr::FloatSqrt { value, .. } => collect_expr_locals(value, out),
        Expr::MatCtor { cols, .. } => {
            for col in cols {
                collect_expr_locals(col, out);
            }
        }
        Expr::MatColumn { value, .. } => collect_expr_locals(value, out),
        Expr::MathUnary { value, .. } => collect_expr_locals(value, out),
        Expr::MathBinary { lhs, rhs, .. } => {
            collect_expr_locals(lhs, out);
            collect_expr_locals(rhs, out);
        }
        Expr::SimdCompare { lhs, rhs, .. } => {
            collect_expr_locals(lhs, out);
            collect_expr_locals(rhs, out);
        }
        Expr::SimdSelect { mask, a, b, .. } => {
            collect_expr_locals(mask, out);
            collect_expr_locals(a, out);
            collect_expr_locals(b, out);
        }
        Expr::SimdReduce { value, .. } => collect_expr_locals(value, out),
        Expr::MaskTest { value, .. } => collect_expr_locals(value, out),
        Expr::SimdLoad { slice, index, .. } => {
            collect_expr_locals(slice, out);
            collect_expr_locals(index, out);
        }
        Expr::SimdStore {
            slice,
            index,
            value,
            ..
        } => {
            collect_expr_locals(slice, out);
            collect_expr_locals(index, out);
            collect_expr_locals(value, out);
        }
        Expr::Gather { slice, indices, .. } => {
            collect_expr_locals(slice, out);
            collect_expr_locals(indices, out);
        }
        Expr::Scatter {
            slice,
            indices,
            values,
            ..
        } => {
            collect_expr_locals(slice, out);
            collect_expr_locals(indices, out);
            collect_expr_locals(values, out);
        }
        Expr::AddressOf { value, .. } => collect_expr_locals(value, out),
        // BLK-3 slice 1: the place reads its pointer operand, so the local it
        // names is referenced like any other operand.
        Expr::Place { value, .. } => collect_expr_locals(value, out),
        Expr::CompileError { .. } => {}
        Expr::Loaned { value, .. } => collect_expr_locals(value, out),
        Expr::LayoutOf { .. } => {}
        Expr::TypeIdOf { .. } => {}
        Expr::TypeNameOf { .. } => {}
        Expr::PackAccess { .. } => {}
        Expr::TypeMeta { .. } => {}
        Expr::TypeInfo { .. } => {}
        Expr::PublicRequired { .. } => {}
        Expr::Reflection { .. } => {}
        Expr::Distinct { value, .. } => collect_expr_locals(value, out),
        Expr::RawRead { addr, .. } => collect_expr_locals(addr, out),
        Expr::RawWrite { addr, value, .. } => {
            collect_expr_locals(addr, out);
            collect_expr_locals(value, out);
        }
        Expr::IndexUnchecked { base, index, .. } => {
            collect_expr_locals(base, out);
            collect_expr_locals(index, out);
        }
        Expr::PtrFromAddress { addr, .. } => collect_expr_locals(addr, out),
        Expr::PtrAddress { value, .. } => collect_expr_locals(value, out),
        Expr::TryCast { value, .. } => collect_expr_locals(value, out),
        Expr::WrappingCast { value, .. } => collect_expr_locals(value, out),
        // Phase 47 §35.2: the cancellation checkpoint names no locals of its own.
        Expr::CancelCheck { .. } => {}
        Expr::SaturatingCast { value, .. } => collect_expr_locals(value, out),
        Expr::RoundCast { value, .. } => collect_expr_locals(value, out),
        Expr::PtrRead { value, .. } => collect_expr_locals(value, out),
        Expr::PtrWrite { value, stored, .. } => {
            collect_expr_locals(value, out);
            collect_expr_locals(stored, out);
        }
        Expr::PtrOffset { value, index, .. } => {
            collect_expr_locals(value, out);
            collect_expr_locals(index, out);
        }
        Expr::Pin { value, .. } => collect_expr_locals(value, out),
        Expr::Relocate { value, .. } => collect_expr_locals(value, out),
        Expr::MemCopy {
            dst, src, count, ..
        } => {
            collect_expr_locals(dst, out);
            collect_expr_locals(src, out);
            collect_expr_locals(count, out);
        }
        Expr::SliceFromParts { ptr, len, .. } => {
            collect_expr_locals(ptr, out);
            collect_expr_locals(len, out);
        }
        Expr::DropRange { addr, count, .. } => {
            collect_expr_locals(addr, out);
            collect_expr_locals(count, out);
        }
        Expr::ColumnAlloc { count, .. } => collect_expr_locals(count, out),
        Expr::ColumnPush { base, value, .. } => {
            collect_expr_locals(base, out);
            collect_expr_locals(value, out);
        }
        Expr::StringClone { value, .. } => collect_expr_locals(value, out),
        Expr::IndexSet {
            base, index, value, ..
        } => {
            collect_expr_locals(base, out);
            collect_expr_locals(index, out);
            collect_expr_locals(value, out);
        }
        Expr::Convert { value, .. } => collect_expr_locals(value, out),
        Expr::Saturating { lhs, rhs, .. } => {
            collect_expr_locals(lhs, out);
            collect_expr_locals(rhs, out);
        }
        Expr::Wrapping { lhs, rhs, .. } => {
            collect_expr_locals(lhs, out);
            collect_expr_locals(rhs, out);
        }
        Expr::VecBinOp { lhs, rhs, .. } => {
            collect_expr_locals(lhs, out);
            collect_expr_locals(rhs, out);
        }
        Expr::Array { elems, .. } => {
            for elem in elems {
                collect_expr_locals(elem, out);
            }
        }
        Expr::ArrayRepeat { value, .. } => collect_expr_locals(value, out),
        Expr::Tuple { elems, .. } => {
            for elem in elems {
                collect_expr_locals(elem, out);
            }
        }
        Expr::TupleField { value, .. } => collect_expr_locals(value, out),
        Expr::InterfaceCtor { value, .. } => collect_expr_locals(value, out),
        Expr::MaybeCtor { value, .. } => {
            if let Some(value) = value {
                collect_expr_locals(value, out);
            }
        }
        Expr::ResultCtor { value, .. } => collect_expr_locals(value, out),
        Expr::EnumCtor { args, .. } => {
            for arg in args {
                collect_expr_locals(arg, out);
            }
        }
        Expr::Format { parts, .. } => {
            for part in parts {
                collect_expr_locals(part, out);
            }
        }
        Expr::HasVariant { value, .. } => collect_expr_locals(value, out),
        Expr::Payload { value, .. } => collect_expr_locals(value, out),
        Expr::Len { value, .. } => collect_expr_locals(value, out),
        Expr::ReadElement { value, index, .. } => {
            collect_expr_locals(value, out);
            collect_expr_locals(index, out);
        }
        Expr::Range { start, end, .. } => {
            if let Some(start) = start {
                collect_expr_locals(start, out);
            }
            if let Some(end) = end {
                collect_expr_locals(end, out);
            }
        }
        Expr::Is { value, .. } => collect_expr_locals(value, out),
        Expr::TryElse {
            value, residual, ..
        } => {
            collect_expr_locals(value, out);
            match residual {
                // A residual return now carries its enclosing `for write … of`
                // store-backs (A13-02); they reference enclosing locals, so walk
                // them like the handler bodies.
                ElseResidual::Return { stmts } => {
                    for stmt in stmts {
                        diag::cancel::checkpoint();
                        if let Stmt::Expr(e) = stmt {
                            collect_expr_locals(e, out);
                        }
                    }
                }
                ElseResidual::Bind { stmts, value, .. }
                | ElseResidual::Fallback { stmts, value, .. } => {
                    for stmt in stmts {
                        diag::cancel::checkpoint();
                        if let Stmt::Expr(e) = stmt {
                            collect_expr_locals(e, out);
                        }
                    }
                    if let Some(v) = value {
                        collect_expr_locals(v, out);
                    }
                }
            }
        }
        Expr::Closure { captures, .. } => {
            for capture in captures {
                out.push(capture.source);
            }
        }
        // Phase 47 increment I: a pooled loop reads its count and reaches the enclosing
        // frame through its captures, exactly as a closure literal does.
        Expr::ParallelFor {
            count, captures, ..
        } => {
            collect_expr_locals(count, out);
            for capture in captures {
                out.push(capture.source);
            }
        }
        // Phase 47 increment I: the participating-count node owns the pooled
        // call`s count expression; the slot node owns none.
        Expr::ParallelWorkers { count, .. } => collect_expr_locals(count, out),
        Expr::ParallelSlot { .. } => {}
        Expr::EnvStore { value, .. } => collect_expr_locals(value, out),
        Expr::Await { value, .. } | Expr::Move { value, .. } => collect_expr_locals(value, out),
        Expr::Assign { target, value, .. } => {
            collect_expr_locals(target, out);
            collect_expr_locals(value, out);
        }
        Expr::Block { stmts, tail, .. } => {
            for stmt in stmts {
                diag::cancel::checkpoint();
                if let Stmt::Expr(e) = stmt {
                    collect_expr_locals(e, out);
                }
            }
            if let Some(tail) = tail {
                collect_expr_locals(tail, out);
            }
        }
        Expr::Atomic { place, value, .. } => {
            collect_expr_locals(place, out);
            if let Some(value) = value {
                collect_expr_locals(value, out);
            }
        }
        Expr::CriticalSection { base, closure, .. } => {
            collect_expr_locals(base, out);
            collect_expr_locals(closure, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use parser::parse;
    use span::SourceMap;

    #[test]
    fn collecting_locals_cancels_inside_one_wide_expression() {
        let mut cx = ty::TyCtx::new();
        let elem = cx.i32_id();
        let tuple = cx.mk(ty::TyKind::Tuple(vec![elem; 8192]));
        let span = span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(1));
        let expr = Expr::Tuple {
            elems: vec![Expr::Local(0, elem, span); 8192],
            ty: tuple,
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            diag::cancel::with_test_cancel_after(512, || {
                let mut locals = Vec::new();
                collect_expr_locals(&expr, &mut locals);
            })
        }));
        assert!(result
            .expect_err("wide expression must poll")
            .is::<diag::cancel::Cancelled>());
        assert!(!diag::cancel::is_cancelled());
        let mut locals = Vec::new();
        collect_expr_locals(&expr, &mut locals);
        assert_eq!(locals, vec![0; 8192]);
    }

    fn check_text(text: &str) -> Vec<Diagnostic> {
        let mut sm = SourceMap::new();
        let src = sm.add("t.tn", text);
        let parsed = parse(&sm, src);
        assert!(parsed.errors.is_empty(), "parse: {:?}", parsed.errors);
        let resolved = resolve::resolve(&parsed.ast, src);
        assert!(resolved.errors.is_empty(), "resolve: {:?}", resolved.errors);
        let checked = ty::check(&parsed.ast, &resolved.defs, &resolved.res);
        assert!(checked.errors.is_empty(), "typeck: {:?}", checked.errors);
        let hir = crate::lower(&parsed.ast, &checked, &resolved.defs, &resolved.res).into_hir();
        check_regions(&hir, &checked)
    }

    #[test]
    fn region_local_confined_is_ok() {
        let errors = check_text("function f(): void { region { let s = `a${\"b\"}`; print(s); } }");
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn region_local_escaping_is_e2101() {
        let errors = check_text("function f(): string { region { let s = `a`; return s; } }");
        assert!(errors.iter().any(|e| e.code == "E2101"), "{errors:?}");
    }

    #[test]
    fn region_store_to_outer_is_e2101() {
        let errors = check_text(
            "struct H { f: function(i32) -> i32 } \
             function f(): void { let outer = H((i: i32) => i); region { let s = H((i: i32) => i); outer = s; } print(outer.f(1)); }",
        );
        assert!(errors.iter().any(|e| e.code == "E2101"), "{errors:?}");
    }

    #[test]
    fn region_store_fresh_allocation_to_outer_is_e2101() {
        let errors = check_text(
            "struct H { f: function(i32) -> i32 } \
             function make(): H { return H((i: i32) => i); } \
             function f(): void { let outer = H((i: i32) => i); region { outer = make(); } print(outer.f(1)); }",
        );
        assert!(errors.iter().any(|e| e.code == "E2101"), "{errors:?}");
    }

    #[test]
    fn escaping_closure_has_a_primary_label() {
        let errors = check_text(
            "struct H { f: function(i32) -> i32 } \
             function f(): void { let outer = H((i: i32) => i); region { outer.f = (i: i32) => i + 1; } print(outer.f(1)); }",
        );
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].code, "E2101");
        assert!(errors[0].labels.iter().any(|label| label.primary));
    }

    #[test]
    fn try_else_handler_call_contributes_an_escape_edge() {
        // A closure called only from inside an `else (let error)` handler of an
        // escaping closure must itself escape (Phase 17 transitive rule): the
        // edge is discovered through `expr_children`'s traversal of the handler.
        let text = "function parse(): Result<i32, string> { return Err(\"e\"); }\n\
            function outer(): function() -> i32 {\n\
                let f = () => { return 1; };\n\
                let g = () => {\n\
                    let v = try parse() else (let error) {\n\
                        f();\n\
                        return 0;\n\
                    };\n\
                    return v;\n\
                };\n\
                return g;\n\
            }";
        let mut sm = SourceMap::new();
        let src = sm.add("t.tn", text);
        let parsed = parse(&sm, src);
        assert!(parsed.errors.is_empty(), "parse: {:?}", parsed.errors);
        let resolved = resolve::resolve(&parsed.ast, src);
        assert!(resolved.errors.is_empty(), "resolve: {:?}", resolved.errors);
        let outer = parsed
            .ast
            .items
            .iter()
            .find_map(|item| match item {
                ast::Item::Fn(decl) if decl.name.as_ref() == "outer" => Some(&decl.body),
                _ => None,
            })
            .expect("outer");
        let non_escaping = closure_escape_scan(outer, &resolved.res);
        assert!(
            non_escaping.is_empty(),
            "`f` is called only from an escaping closure's handler and must escape: \
             {non_escaping:?}"
        );
    }

    /// CR-hir-04: a candidate *called* at the top level of a `spawn` body runs
    /// after the frame may have died, so it escapes (the call-edge walker used
    /// to fall through `_ => {}` for `spawn`).
    #[test]
    fn a_closure_called_inside_spawn_escapes() {
        let text = "function outer(): void {\n\
            let f = () => { print(1); };\n\
            spawn { f(); }\n\
        }";
        let mut sm = SourceMap::new();
        let src = sm.add("t.tn", text);
        let parsed = parse(&sm, src);
        assert!(parsed.errors.is_empty(), "parse: {:?}", parsed.errors);
        let resolved = resolve::resolve(&parsed.ast, src);
        assert!(resolved.errors.is_empty(), "resolve: {:?}", resolved.errors);
        let outer = parsed
            .ast
            .items
            .iter()
            .find_map(|item| match item {
                ast::Item::Fn(decl) if decl.name.as_ref() == "outer" => Some(&decl.body),
                _ => None,
            })
            .expect("outer");
        let non_escaping = closure_escape_scan(outer, &resolved.res);
        assert!(
            non_escaping.is_empty(),
            "`f` is called inside `spawn` and must escape: {non_escaping:?}"
        );
    }

    /// CR-hir-04: a call inside an `await` operand is a call edge; the awaited
    /// operand used to be dropped from the expression children.
    #[test]
    fn an_awaited_call_marks_its_callee_escaping() {
        let text = "function outer(): function() -> void {\n\
            let f = () => { print(1); };\n\
            let g = () => {\n\
                await f();\n\
            };\n\
            return g;\n\
        }";
        let mut sm = SourceMap::new();
        let src = sm.add("t.tn", text);
        let parsed = parse(&sm, src);
        assert!(parsed.errors.is_empty(), "parse: {:?}", parsed.errors);
        let resolved = resolve::resolve(&parsed.ast, src);
        assert!(resolved.errors.is_empty(), "resolve: {:?}", resolved.errors);
        let outer = parsed
            .ast
            .items
            .iter()
            .find_map(|item| match item {
                ast::Item::Fn(decl) if decl.name.as_ref() == "outer" => Some(&decl.body),
                _ => None,
            })
            .expect("outer");
        let non_escaping = closure_escape_scan(outer, &resolved.res);
        assert!(
            non_escaping.is_empty(),
            "`f` is called inside an awaited expression of the escaping `g`: \
             {non_escaping:?}"
        );
    }

    #[test]
    fn spawn_use_marks_a_closure_escaping() {
        // P17.5.2f: a closure let-bound in the frame and used inside a
        // `spawn`/`concurrent` body is a use the scan must see (the body is a
        // distinct execution context), exactly as a `parallel` body already is.
        let text = "function take(f: function() -> void): void { f(); }\n\
            function outer(): void {\n\
                let s = \"hi\";\n\
                let show = () => { print(s); };\n\
                spawn { take(show); }\n\
            }";
        let mut sm = SourceMap::new();
        let src = sm.add("t.tn", text);
        let parsed = parse(&sm, src);
        assert!(parsed.errors.is_empty(), "parse: {:?}", parsed.errors);
        let resolved = resolve::resolve(&parsed.ast, src);
        assert!(resolved.errors.is_empty(), "resolve: {:?}", resolved.errors);
        let outer = parsed
            .ast
            .items
            .iter()
            .find_map(|item| match item {
                ast::Item::Fn(decl) if decl.name.as_ref() == "outer" => Some(&decl.body),
                _ => None,
            })
            .expect("outer");
        let non_escaping = closure_escape_scan(outer, &resolved.res);
        assert!(
            non_escaping.is_empty(),
            "`show` is used inside `spawn` and must escape: {non_escaping:?}"
        );
    }
}
