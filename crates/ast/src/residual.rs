//! The failure rewrite of a `parallel for` expression (Phase 47 rev 64, increment H1).
//!
//! In the body of a `parallel for` that is used as a value, the residual form
//! `try e else return` means "this iteration fails with that error". The rewrite
//! turns each such residual into
//! `try e else (let failure) { std.parallel.record_failure(handle, failure); continue; }`
//! so the checker, the analyses and the lowering see only constructs they already
//! handle: a `continue` of the iteration (which an outlined body lowers to a return) and
//! one library call that stores the error in the loop's failure frame.
//!
//! The walk stops at every construct a `continue` or a residual must not cross: an
//! inner loop (a `continue` there would end only the inner iteration), a closure, a
//! nested item, a `region`/`parallel`/`concurrent`/`spawn` scope. A residual left
//! behind in one of them stays the plain `try ... else return`, which the checker
//! rejects as E4719 inside a `parallel for` body.

use crate::node::{Block, ElseResidual, Expr, ExprKind, MatchArm, NodeId, Stmt, StmtKind};
use span::Span;
use symbol::{sym, Symbol};

/// Rewrites every iteration-level `try ... else return` of `body`. Returns how many
/// residuals were rewritten.
pub fn rewrite_failures(
    body: &mut Block,
    handle: Symbol,
    failure: Symbol,
    next_id: &mut dyn FnMut() -> NodeId,
) -> usize {
    let mut rewriter = Rewriter {
        handle,
        failure,
        next_id,
        count: 0,
        node: None,
    };
    rewriter.block(body);
    rewriter.count
}

/// The region form (Phase 47 rev 66): the same rewrite for the statements of a `parallel { }`
/// region's body. The `k`-th node (the `k`-th statement that is not a `join;`) records its failure
/// under the canonical id `k` with `record_node_failure` and leaves the region with `break` (the
/// caller wraps the region in a one-shot loop), so no later node starts.
pub fn rewrite_node_failures(
    body: &mut Block,
    handle: Symbol,
    failure: Symbol,
    next_id: &mut dyn FnMut() -> NodeId,
) -> usize {
    let mut count = 0;
    let mut node = 0u32;
    for stmt in &mut body.stmts {
        if matches!(stmt.kind, StmtKind::Join) {
            continue;
        }
        let mut rewriter = Rewriter {
            handle: handle.clone(),
            failure: failure.clone(),
            next_id,
            count: 0,
            node: Some(node),
        };
        rewriter.stmt(stmt);
        count += rewriter.count;
        node += 1;
    }
    count
}

/// `std.parallel.<name>` as a path expression.
pub fn std_parallel_path(name: &str, span: Span, next_id: &mut dyn FnMut() -> NodeId) -> Expr {
    let mut expr = Expr {
        id: next_id(),
        span,
        kind: ExprKind::Path(sym("std")),
    };
    for segment in ["parallel", name] {
        expr = Expr {
            id: next_id(),
            span,
            kind: ExprKind::Field {
                base: Box::new(expr),
                name: sym(segment),
                name_span: span,
            },
        };
    }
    expr
}

struct Rewriter<'a> {
    handle: Symbol,
    failure: Symbol,
    next_id: &'a mut dyn FnMut() -> NodeId,
    count: usize,
    /// `Some(k)` for the `k`-th node of a region (record under `k`, then `break`); `None` for a
    /// `parallel for` body (record under the iteration index, then `continue`).
    node: Option<u32>,
}

impl Rewriter<'_> {
    fn block(&mut self, block: &mut Block) {
        for stmt in &mut block.stmts {
            self.stmt(stmt);
        }
    }

    fn stmt(&mut self, stmt: &mut Stmt) {
        match &mut stmt.kind {
            StmtKind::Expr(expr) => self.expr(expr),
            StmtKind::Let {
                init: Some(init), ..
            } => self.expr(init),
            StmtKind::If {
                cond, then, els, ..
            } => {
                self.expr(cond);
                self.block(then);
                if let Some(els) = els {
                    self.stmt(els);
                }
            }
            StmtKind::IfLet {
                scrutinee,
                then,
                els,
                ..
            } => {
                self.expr(scrutinee);
                self.block(then);
                if let Some(els) = els {
                    self.stmt(els);
                }
            }
            StmtKind::Match { scrutinee, arms } => {
                self.expr(scrutinee);
                self.arms(arms);
            }
            // A loop, a scope or a nested item is a boundary (see the module doc).
            _ => {}
        }
    }

    fn arms(&mut self, arms: &mut [MatchArm]) {
        for arm in arms {
            if let Some(guard) = &mut arm.guard {
                self.expr(guard);
            }
            self.block(&mut arm.body);
        }
    }

    fn expr(&mut self, expr: &mut Expr) {
        if let ExprKind::TryElse { operand, residual } = &mut expr.kind {
            self.expr(operand);
            if matches!(residual, ElseResidual::Return) {
                let span = expr.span;
                *residual = self.record_and_continue(span);
                self.count += 1;
            }
            return;
        }
        match &mut expr.kind {
            ExprKind::Binary { lhs, rhs, .. } => {
                self.expr(lhs);
                self.expr(rhs);
            }
            ExprKind::Unary { operand, .. }
            | ExprKind::Move(operand)
            | ExprKind::Await(operand) => self.expr(operand),
            ExprKind::Call { callee, args } => {
                self.expr(callee);
                for arg in args {
                    self.expr(arg);
                }
            }
            ExprKind::Arg { value, .. } => self.expr(value),
            ExprKind::Field { base, .. } => self.expr(base),
            ExprKind::Index { base, index } => {
                self.expr(base);
                self.expr(index);
            }
            ExprKind::Tuple(items) | ExprKind::Array(items) => {
                for item in items {
                    self.expr(item);
                }
            }
            ExprKind::ResultCtor { value, .. } => self.expr(value),
            ExprKind::Assign { target, value, .. } => {
                self.expr(target);
                self.expr(value);
            }
            ExprKind::Block(block) => self.block(block),
            ExprKind::If { cond, then, els } => {
                self.expr(cond);
                self.block(then);
                if let Some(els) = els {
                    self.expr(els);
                }
            }
            ExprKind::Match { scrutinee, arms } => {
                self.expr(scrutinee);
                self.arms(arms);
            }
            _ => {}
        }
    }

    /// `else (let failure) { std.parallel.record_failure(handle, failure); continue; }`
    fn record_and_continue(&mut self, span: Span) -> ElseResidual {
        let name = if self.node.is_some() {
            "record_node_failure"
        } else {
            "record_failure"
        };
        let callee = std_parallel_path(name, span, self.next_id);
        let handle = Expr {
            id: (self.next_id)(),
            span,
            kind: ExprKind::Path(self.handle.clone()),
        };
        let error = Expr {
            id: (self.next_id)(),
            span,
            kind: ExprKind::Path(self.failure.clone()),
        };
        let mut args = vec![handle];
        if let Some(node) = self.node {
            args.push(Expr {
                id: (self.next_id)(),
                span,
                kind: ExprKind::Literal(crate::node::Literal::Int {
                    raw: node.to_string(),
                    base: 10,
                }),
            });
        }
        args.push(error);
        let call = Expr {
            id: (self.next_id)(),
            span,
            kind: ExprKind::Call {
                callee: Box::new(callee),
                args,
            },
        };
        let record = Stmt {
            id: (self.next_id)(),
            span,
            kind: StmtKind::Expr(call),
        };
        let skip = Stmt {
            id: (self.next_id)(),
            span,
            kind: if self.node.is_some() {
                StmtKind::Break
            } else {
                StmtKind::Continue
            },
        };
        ElseResidual::Bind {
            id: (self.next_id)(),
            name: self.failure.clone(),
            name_span: span,
            body: Block {
                id: (self.next_id)(),
                span,
                stmts: vec![record, skip],
            },
        }
    }
}
