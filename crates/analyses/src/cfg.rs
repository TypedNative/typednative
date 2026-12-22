// crates/analyses/src/cfg.rs
use mir::{BasicBlock, BlockId, MirBody, Operand, Rvalue, Terminator};

pub fn successors(block: &BasicBlock) -> Vec<BlockId> {
    match &block.term {
        Terminator::AsyncSuspend {
            resume, cleanup, ..
        } => vec![*resume, *cleanup],
        Terminator::Goto(x) => vec![*x],
        Terminator::Branch {
            then_block,
            else_block,
            ..
        } => vec![*then_block, *else_block],
        _ => Vec::new(),
    }
}

pub fn predecessors(body: &MirBody, target: BlockId) -> Vec<BlockId> {
    body.blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| successors(b).contains(&target))
        .map(|(i, _)| i as BlockId)
        .collect()
}

pub fn reachable(body: &MirBody) -> Vec<BlockId> {
    let mut seen = vec![false; body.blocks.len()];
    let mut stack = vec![body.entry];
    while let Some(b) = stack.pop() {
        diag::cancel::checkpoint();
        if seen[b as usize] {
            continue;
        }
        seen[b as usize] = true;
        stack.extend(successors(&body.blocks[b as usize]));
    }
    seen.iter()
        .enumerate()
        .filter(|(_, s)| **s)
        .map(|(i, _)| i as BlockId)
        .collect()
}

/// Position of each block in **execution order** (reverse postorder from the
/// entry), used to compare program points (A10-05).
///
/// Program points are `(block, statement)` pairs and the analyses compare them
/// to pick the last use or the first definition of a local. Block *creation*
/// order is not execution order: a block created earlier may run after a later
/// one, so comparing `(block, index)` numerically can pick a point that is not
/// the latest (or earliest) executed one. RPO is the standard linearization: for
/// every forward edge `a -> b`, `order[a] < order[b]`.
///
/// Blocks unreachable from the entry (kept in the body) sort after every
/// reachable one.
pub fn execution_order(body: &MirBody) -> Vec<u32> {
    let count = body.blocks.len();
    let mut order = vec![u32::MAX; count];
    let mut visited = vec![false; count];
    let mut post: Vec<BlockId> = Vec::with_capacity(count);
    if (body.entry as usize) < count {
        visited[body.entry as usize] = true;
        let mut stack: Vec<(BlockId, usize)> = vec![(body.entry, 0)];
        while let Some((b, index)) = stack.pop() {
            diag::cancel::checkpoint();
            let succ = successors(&body.blocks[b as usize]);
            if index < succ.len() {
                stack.push((b, index + 1));
                let next = succ[index];
                if (next as usize) < count && !visited[next as usize] {
                    visited[next as usize] = true;
                    stack.push((next, 0));
                }
            } else {
                post.push(b);
            }
        }
    }
    let mut position: u32 = 0;
    for b in post.into_iter().rev() {
        order[b as usize] = position;
        position += 1;
    }
    for slot in order.iter_mut() {
        if *slot == u32::MAX {
            *slot = position;
            position += 1;
        }
    }
    order
}

/// True when point `a` executes after point `b` under [`execution_order`]; the
/// statement index breaks ties inside a block.
pub fn point_after(order: &[u32], a: (u32, u32), b: (u32, u32)) -> bool {
    (order[a.0 as usize], a.1) > (order[b.0 as usize], b.1)
}

/// Operands of an rvalue as seen by the dataflow analyses.
///
/// This used to hide the trusted-only raw-pointer rvalues (`RawRead`,
/// `RawWrite`, `PtrRead`, `PtrWrite`, `PtrOffset`, `Pin`, `MemCopy`, ...) to
/// preserve the pre-split per-pass walkers. Hiding them made moves and uses
/// inside those rvalues invisible to ownership, liveness, access and alias
/// analysis (use-after-move and double-drop were accepted: `pin(v)` did not move
/// `v`). All passes now see the canonical operand set.
pub fn narrow_rvalue_operands(rvalue: &Rvalue) -> Vec<&Operand> {
    mir::walk::rvalue_operands(rvalue)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ty::TyId;

    fn copy(id: u32) -> Operand {
        Operand::Copy(id)
    }

    #[test]
    fn raw_ptr_rvalue_operands_are_visible() {
        let ty = TyId(0);
        let raw: Vec<Rvalue> = vec![
            Rvalue::RawRead {
                of: ty,
                addr: copy(0),
            },
            Rvalue::RawWrite {
                of: ty,
                addr: copy(0),
                value: copy(1),
            },
            Rvalue::IndexUnchecked(copy(0), copy(1), ty),
            Rvalue::IntToPtr { addr: copy(0) },
            Rvalue::PtrToInt { value: copy(0) },
            Rvalue::PtrRead {
                value: copy(0),
                of: ty,
            },
            Rvalue::PtrWrite {
                value: copy(0),
                stored: copy(1),
                of: ty,
            },
            Rvalue::PtrOffset {
                value: copy(0),
                index: copy(1),
                of: ty,
            },
            Rvalue::Pin {
                value: copy(0),
                of: ty,
            },
            Rvalue::MemCopy {
                dst: copy(0),
                src: copy(1),
                count: copy(2),
                moving: false,
                elem: None,
            },
            Rvalue::SliceFromParts {
                ptr: copy(0),
                len: copy(1),
                ty,
            },
        ];
        for rv in &raw {
            assert!(
                !narrow_rvalue_operands(rv).is_empty(),
                "operands of {rv:?} must be visible to the analyses"
            );
        }
    }

    #[test]
    fn narrow_shim_delegates_other_rvalues() {
        let rv = Rvalue::Binary(ast::BinOp::Add, copy(0), copy(1));
        assert_eq!(narrow_rvalue_operands(&rv).len(), 2);
        let rv = Rvalue::Relocate {
            value: copy(0),
            of: TyId(0),
        };
        assert_eq!(narrow_rvalue_operands(&rv).len(), 1);
    }
}
