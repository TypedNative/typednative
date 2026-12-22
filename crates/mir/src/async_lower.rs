//! Coroutine boundaries preserve the ordinary MIR CFG and Drop facts.
use super::*;

impl FnBuilder<'_> {
    pub(super) fn register_spawn_loans(&mut self, expr: &HirExpr) {
        let Some(&(_, scope)) = self.async_scopes.last() else {
            return;
        };
        let mut captures = Vec::new();
        if let HirExpr::Call {
            callee: Callee::Indirect(closure),
            ..
        } = expr
        {
            if let HirExpr::Closure { captures: uses, .. } = closure.as_ref() {
                for cap in uses.iter().filter(|c| c.by_ref && c.env.is_none()) {
                    captures.push((
                        cap.source,
                        if cap.write {
                            HirAccess::Write
                        } else {
                            HirAccess::Read
                        },
                        cap.span,
                    ));
                }
            }
        }
        // AsyncSpawn already carries the task's roots into the scope. A second
        // read loan of the task would conflict with its own writable captures.
        for (base, kind, span) in captures {
            let id = self.next_access;
            self.register_loan(scope, base, Vec::new(), kind, span);
            self.push(Stmt::BeginLoan(id));
        }
    }

    pub(super) fn lower_async_await(&mut self, value: &HirExpr, output: TyId) -> Operand {
        let task = self.lower_expr(value);
        let task_ty = self.operand_ty(&task);
        if ty::task_output(self.cx, self.tables, task_ty).is_none() {
            return task;
        }
        if let Operand::Copy(local) | Operand::Move(local) = &task {
            self.refuse_borrowed_move(
                *local,
                task_ty,
                Self::move_expr_span(value).unwrap_or_else(|| self.locals[*local as usize].span),
            );
        }
        let held = self.assign_temp(
            task_ty,
            Rvalue::Use(match task {
                Operand::Copy(local) | Operand::Move(local) => Operand::Move(local),
                other => other,
            }),
        );
        let consumed = match held.clone() {
            Operand::Copy(l) | Operand::Move(l) => Operand::Move(l),
            other => other,
        };
        let view = ty::task_output_info(self.cx, self.tables, task_ty).is_some_and(|result| {
            matches!(result.access, Some(ast::Access::Read | ast::Access::Write))
        });
        let output = self.subst_ty(output);
        let output = ty::output_info(self.cx, output).ty;
        let output = if ty::task_output_info(self.cx, self.tables, task_ty)
            .is_some_and(|result| result.is_place(self.cx))
        {
            self.cx.mk(TyKind::Ptr(output))
        } else {
            output
        };
        if self.is_async {
            let poll = self.new_block();
            let take = self.new_block();
            let pending = self.new_block();
            let cleanup = self.new_block();
            self.blocks[cleanup as usize].stmts = self
                .async_scopes
                .iter()
                .rev()
                .map(|(_, scope)| Stmt::AsyncScopeExit(Operand::Copy(*scope)))
                .collect();
            self.blocks[cleanup as usize].term = Terminator::AsyncDestroy;
            self.set_term(Terminator::Goto(poll));
            self.switch_to(poll);
            let bool_ty = self.cx.bool();
            let ready = self.assign_temp(bool_ty, Rvalue::AsyncPoll { task: held.clone() });
            self.set_term(Terminator::Branch {
                cond: ready,
                then_block: take,
                else_block: pending,
            });
            self.switch_to(pending);
            self.set_term(Terminator::AsyncSuspend {
                resume: poll,
                cleanup,
                initial: false,
            });
            self.switch_to(take);
            self.assign_temp(
                output,
                Rvalue::AsyncTake {
                    task: consumed.clone(),
                    ty: output,
                    view,
                },
            )
        } else {
            self.assign_temp(
                output,
                Rvalue::AsyncRun {
                    task: consumed.clone(),
                    ty: output,
                    view,
                },
            )
        }
    }
}
