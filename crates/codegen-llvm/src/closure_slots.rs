//! Frame slots for closure environments with a single, synchronous owner.
//! This is a placement decision on final MIR. It does not change capture modes
//! or the diagnostic escape analysis. Unknown uses retain descriptor allocation.

use super::*;
use std::collections::HashSet;

#[derive(Clone, Copy)]
pub(super) struct Slot {
    pub root: LocalId,
    pub id: u32,
}

fn local(op: &Operand) -> Option<LocalId> {
    match op {
        Operand::Copy(l) | Operand::Move(l) => Some(*l),
        Operand::Const(..) => None,
    }
}

impl Generator<'_> {
    pub(super) fn plan_closure_slots(&mut self, body: &MirBody) {
        self.closure_slots.clear();
        if self.async_mode.is_some()
            || !body.blocks.iter().any(|bb| {
                bb.stmts
                    .iter()
                    .any(|s| matches!(s, Stmt::Assign(_, Rvalue::ClosureCtor { .. })))
            })
        {
            return;
        }
        let mut rejected = HashSet::new();
        let mut assigned = HashSet::new();
        let mut calls = HashSet::new();
        let mut candidates = Vec::new();
        for bb in &body.blocks {
            for (index, stmt) in bb.stmts.iter().enumerate() {
                if let Stmt::Assign(dst, rv) = stmt {
                    if !assigned.insert(*dst) || (*dst as usize) < body.arg_count {
                        rejected.insert(*dst);
                    }
                    if let Rvalue::ClosureCtor { id, captures, .. } = rv {
                        // A let binding receives its temporary by move. Only
                        // follow the adjacent transfer, never through a join.
                        let dest = match bb.stmts.get(index + 1) {
                            Some(Stmt::Assign(to, Rvalue::Use(Operand::Move(from))))
                                if from == dst =>
                            {
                                Some(*to)
                            }
                            _ => None,
                        };
                        candidates.push((*dst, dest, *id, captures));
                    }
                }
                let callee = match stmt {
                    Stmt::Assign(_, Rvalue::CallClosure { callee, .. }) => Some(callee),
                    // The library invokes this callback synchronously under
                    // the partition lock. It never stores or returns it.
                    Stmt::Assign(_, Rvalue::Call { def, args, .. })
                        if self.defs.concurrent_map_callback(*def) =>
                    {
                        args.get(2)
                    }
                    Stmt::Assign(
                        _,
                        Rvalue::CriticalSection { closure, .. }
                        | Rvalue::ParallelFor { closure, .. },
                    ) => Some(closure),
                    _ => None,
                };
                for op in mir::stmt_operands(stmt) {
                    let Some(l) = local(op) else { continue };
                    if callee.is_some_and(|c| std::ptr::eq(c, op)) {
                        calls.insert(l);
                    } else if !matches!(stmt, Stmt::Assign(_, Rvalue::Use(Operand::Move(from)))
                        if index>0 && matches!(&bb.stmts[index-1], Stmt::Assign(dst,Rvalue::ClosureCtor{..}) if dst==from))
                    {
                        // Includes passing as an argument (even to itself),
                        // taking an address, storing, copying and recapturing.
                        rejected.insert(l);
                    }
                }
            }
            if let Terminator::Return(Some(op)) = &bb.term {
                if let Some(l) = local(op) {
                    rejected.insert(l);
                }
            }
        }
        // Bound the additional frame space, including loop-invariant slots.
        let mut budget = 16 * 1024u64;
        for (root, dest, id, captures) in candidates {
            let owner = dest.unwrap_or(root);
            if !self.sync_closures.contains(&id)
                || !calls.contains(&owner)
                || rejected.contains(&root)
                || rejected.contains(&owner)
            {
                continue;
            }
            let size = captures.iter().fold(8u64, |sum, op| {
                let (bytes, align) = self.layout_of(self.operand_ty(op));
                sum.saturating_add(bytes as u64)
                    .saturating_add(align as u64)
            });
            if size > budget {
                continue;
            }
            budget -= size;
            let slot = Slot { root, id };
            self.closure_slots.insert(root, slot);
            self.closure_slots.insert(owner, slot);
        }
    }

    // MIR drop flags still decide when to release moved captures. The
    // descriptor destructor takes the payload, not a heap allocation header.
    pub(super) fn drop_closure_slot(&mut self, local: LocalId) -> bool {
        let Some(&Slot { root, id }) = self.closure_slots.get(&local) else {
            return false;
        };
        let _ = writeln!(
            self.body,
            "  call void @tn_drop_env{id}(ptr %stack_env{root}, i64 0)"
        );
        true
    }
}
