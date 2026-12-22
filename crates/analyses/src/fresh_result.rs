//! Conservative caller-side freshness evidence for future destination construction.
//! This query does not authorize an ABI change, resource relocation or root publication.
use hir::HirAccess;
use mir::{LocalId, MirBody, Operand, Rvalue, Stmt, Terminator};
use std::collections::HashSet;

fn mentions(op: &Operand, local: LocalId) -> bool {
    matches!(op, Operand::Copy(id) | Operand::Move(id) if *id == local)
}

/// Prove that a direct call is the first observable operation on an owned local
/// on every incoming CFG path. A backedge through that call is an earlier write
/// and therefore fails. Cleanup, accesses and unmodelled statements are barriers.
/// Callee eligibility, layout, post-call aliasing and GC roots are separate proofs.
pub fn first_call_initialization(body: &MirBody, block: u32, statement: usize) -> bool {
    if !matches!(
        body.blocks
            .get(block as usize)
            .and_then(|b| b.stmts.get(statement)),
        Some(Stmt::Assign(_, Rvalue::Call { .. }))
    ) {
        return false;
    }
    first_assignment_initialization(body, block, statement)
}

/// The same first-touch proof for a constructor destination inside a factory.
pub(crate) fn first_assignment_initialization(
    body: &MirBody,
    block: u32,
    statement: usize,
) -> bool {
    let Some(bb) = body.blocks.get(block as usize) else {
        return false;
    };
    let Some(Stmt::Assign(dest, value)) = bb.stmts.get(statement) else {
        return false;
    };
    let Some(decl) = body.locals.get(*dest as usize) else {
        return false;
    };
    if (*dest as usize) < body.arg_count
        || body.has_env
        || body.closure.is_some()
        || decl.access != HirAccess::Owned
        || decl.storage.is_some()
        || mir::walk::rvalue_operands(value)
            .iter()
            .any(|op| mentions(op, *dest))
    {
        return false;
    }
    let mut reachable = HashSet::new();
    let mut pending = vec![body.entry];
    while let Some(id) = pending.pop() {
        if !reachable.insert(id) {
            continue;
        }
        let Some(node) = body.blocks.get(id as usize) else {
            return false;
        };
        pending.extend(crate::cfg::successors(node));
    }
    if !reachable.contains(&block) {
        return false;
    }
    let mut predecessors = vec![Vec::new(); body.blocks.len()];
    for &id in &reachable {
        for next in crate::cfg::successors(&body.blocks[id as usize]) {
            predecessors[next as usize].push(id);
        }
    }
    let mut seen = HashSet::new();
    let mut work = vec![(block, statement)];
    while let Some((id, end)) = work.pop() {
        if !seen.insert((id, end)) {
            continue;
        }
        let node = &body.blocks[id as usize];
        for stmt in &node.stmts[..end] {
            match stmt {
                Stmt::Assign(local, value) => {
                    if local == dest
                        || mir::walk::rvalue_operands(value)
                            .iter()
                            .any(|op| mentions(op, *dest))
                    {
                        return false;
                    }
                }
                Stmt::Loc(..) | Stmt::Nop => {}
                Stmt::ScopeEnd(id) if id != dest => {}
                // No lifetime reset can erase an earlier publication for this proof.
                _ => return false,
            }
        }
        for &previous in &predecessors[id as usize] {
            let pred = &body.blocks[previous as usize];
            let used = match &pred.term {
                Terminator::Branch { cond, .. } => mentions(cond, *dest),
                Terminator::Return(Some(op)) => mentions(op, *dest),
                _ => false,
            };
            if used {
                return false;
            }
            work.push((previous, pred.stmts.len()));
        }
    }
    true
}

/// A compiler call temporary may be reused only after its lexical scope ends.
/// Its sole value use must be the immediate ownership move to another local;
/// no address, borrow, field access or publication of the temporary is admitted.
/// This does not prove GC rooting or authorize forwarding the final named owner.
pub fn call_result_lifetime(body: &MirBody, block: u32, statement: usize) -> bool {
    if first_call_initialization(body, block, statement) {
        return true;
    }
    let Some(bb) = body.blocks.get(block as usize) else {
        return false;
    };
    let Some(Stmt::Assign(dest, Rvalue::Call { args, .. })) = bb.stmts.get(statement) else {
        return false;
    };
    let Some(decl) = body.locals.get(*dest as usize) else {
        return false;
    };
    if (*dest as usize) < body.arg_count
        || body.has_env
        || body.closure.is_some()
        || decl.access != HirAccess::Owned
        || decl.storage.is_some()
        || args.iter().any(|op| mentions(op, *dest))
    {
        return false;
    }
    let next = bb.stmts[statement + 1..]
        .iter()
        .find(|s| !matches!(s, Stmt::Loc(..) | Stmt::Nop));
    let Some(Stmt::Assign(holder, Rvalue::Use(Operand::Move(source)))) = next else {
        return false;
    };
    if source != dest
        || holder == dest
        || body
            .locals
            .get(*holder as usize)
            .is_none_or(|l| l.access != HirAccess::Owned)
    {
        return false;
    }
    let mut definitions = 0;
    let mut moves = 0;
    for node in &body.blocks {
        for stmt in &node.stmts {
            match stmt {
                Stmt::Assign(id, value) => {
                    if id == dest {
                        definitions += 1;
                    }
                    for op in mir::walk::rvalue_operands(value) {
                        if mentions(op, *dest) {
                            if !matches!(value,Rvalue::Use(Operand::Move(id)) if id==dest) {
                                return false;
                            }
                            moves += 1;
                        }
                    }
                }
                Stmt::Loc(..) | Stmt::Nop | Stmt::ScopeEnd(_) => {}
                _ => return false,
            }
        }
        match &node.term {
            Terminator::Branch { cond, .. } | Terminator::Return(Some(cond))
                if mentions(cond, *dest) =>
            {
                return false
            }
            _ => {}
        }
    }
    if definitions != 1 || moves != 1 {
        return false;
    }
    let mut reached = HashSet::new();
    let mut pending = vec![body.entry];
    while let Some(id) = pending.pop() {
        if !reached.insert(id) {
            continue;
        }
        let Some(node) = body.blocks.get(id as usize) else {
            return false;
        };
        pending.extend(crate::cfg::successors(node));
    }
    if !reached.contains(&block) {
        return false;
    }
    let mut pred = vec![Vec::new(); body.blocks.len()];
    for &id in &reached {
        for successor in crate::cfg::successors(&body.blocks[id as usize]) {
            pred[successor as usize].push(id);
        }
    }
    let mut work = vec![(block, statement)];
    let mut seen = HashSet::new();
    while let Some((id, end)) = work.pop() {
        if !seen.insert((id, end)) {
            continue;
        }
        let node = &body.blocks[id as usize];
        let mut ended = false;
        for stmt in node.stmts[..end].iter().rev() {
            if matches!(stmt,Stmt::ScopeEnd(local) if local==dest) {
                ended = true;
                break;
            }
            if let Stmt::Assign(local, value) = stmt {
                if local == dest
                    || mir::walk::rvalue_operands(value)
                        .iter()
                        .any(|op| mentions(op, *dest))
                {
                    return false;
                }
            }
        }
        if !ended {
            for &previous in &pred[id as usize] {
                work.push((previous, body.blocks[previous as usize].stmts.len()));
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use mir::{BasicBlock, LocalDecl};
    use resolve::DefId;
    use ty::TyId;
    fn body() -> MirBody {
        MirBody {
            return_access: None,
            async_task: None,
            owner: DefId(0),
            key: mir::body_key("fresh-test", 0),
            name: "fresh".into(),
            closure: None,
            capture_tys: vec![],
            has_env: false,
            ret: TyId(0),
            arg_count: 0,
            locals: (0..2)
                .map(|id| LocalDecl {
                    id,
                    name: format!("l{id}").into(),
                    ty: TyId(0),
                    access: HirAccess::Owned,
                    storage: None,
                    span: span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0)),
                    align: None,
                    parallel: None,
                    scope: u32::MAX,
                })
                .collect(),
            access: vec![],
            blocks: vec![],
            entry: 0,
            read_spans: Default::default(),
        }
    }
    fn init() -> Stmt {
        Stmt::Assign(0, Rvalue::Use(Operand::Const(hir::Const::Int(1), TyId(0))))
    }
    fn call() -> Stmt {
        Stmt::Assign(
            0,
            Rvalue::Call {
                output_access: None,
                def: DefId(1),
                args: vec![],
                ty: TyId(0),
                name: "factory".into(),
                span: span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0)),
            },
        )
    }
    fn block(stmts: Vec<Stmt>, term: Terminator) -> BasicBlock {
        BasicBlock { stmts, term }
    }
    #[test]
    fn fresh_and_overwrite() {
        let mut b = body();
        b.blocks = vec![block(vec![call()], Terminator::Return(None))];
        assert!(first_call_initialization(&b, 0, 0));
        b.blocks[0].stmts.insert(0, init());
        assert!(!first_call_initialization(&b, 0, 1));
    }
    #[test]
    fn exposure_and_parameters_are_rejected() {
        let mut b = body();
        b.blocks = vec![block(
            vec![Stmt::Assign(1, Rvalue::AddressOf(Operand::Copy(0))), call()],
            Terminator::Return(None),
        )];
        assert!(!first_call_initialization(&b, 0, 1));
        b.blocks[0].stmts.remove(0);
        b.arg_count = 1;
        assert!(!first_call_initialization(&b, 0, 0));
    }
    #[test]
    fn any_predecessor_write_rejects() {
        let mut b = body();
        b.blocks = vec![
            block(
                vec![],
                Terminator::Branch {
                    cond: Operand::Const(hir::Const::Bool(true), TyId(0)),
                    then_block: 1,
                    else_block: 2,
                },
            ),
            block(vec![init()], Terminator::Goto(3)),
            block(vec![], Terminator::Goto(3)),
            block(vec![call()], Terminator::Return(None)),
        ];
        assert!(!first_call_initialization(&b, 3, 0));
        b.blocks[1].stmts.clear();
        assert!(first_call_initialization(&b, 3, 0));
    }
    #[test]
    fn repeated_call_and_cleanup_are_not_fresh() {
        let mut b = body();
        b.blocks = vec![block(vec![call()], Terminator::Goto(0))];
        assert!(!first_call_initialization(&b, 0, 0));
        b.blocks = vec![block(
            vec![Stmt::ScopeEnd(0), call()],
            Terminator::Return(None),
        )];
        assert!(!first_call_initialization(&b, 0, 1));
    }
    #[test]
    fn backward_proof_matches_forward_histories_on_small_cfgs() {
        // Independent forward state exploration checks prior writes and revisits,
        // rather than reusing the implementation's predecessor scan.
        for graph in 0..27usize {
            let edges = [graph % 3, graph / 3 % 3, graph / 9 % 3];
            for writes in 0..8usize {
                let mut b = body();
                for (id, next) in edges.iter().enumerate() {
                    let mut statements = vec![];
                    if writes & (1 << id) != 0 {
                        statements.push(init());
                    }
                    if id == 2 {
                        statements.push(call());
                    }
                    b.blocks
                        .push(block(statements, Terminator::Goto(*next as u32)));
                }
                let mut pending = vec![(0usize, false)];
                let mut visited = HashSet::new();
                let mut reached = false;
                let mut valid = true;
                while let Some((id, prior)) = pending.pop() {
                    if !visited.insert((id, prior)) {
                        continue;
                    }
                    let mut prior = prior || writes & (1 << id) != 0;
                    if id == 2 {
                        reached = true;
                        if prior {
                            valid = false;
                            break;
                        }
                        prior = true;
                    }
                    pending.push((edges[id], prior));
                }
                assert_eq!(
                    first_call_initialization(&b, 2, b.blocks[2].stmts.len() - 1),
                    reached && valid,
                    "graph={graph}, writes={writes}"
                );
            }
        }
    }
    fn renewing_loop() -> MirBody {
        let mut b = body();
        b.blocks = vec![
            block(vec![], Terminator::Goto(1)),
            block(
                vec![
                    call(),
                    Stmt::Assign(1, Rvalue::Use(Operand::Move(0))),
                    Stmt::ScopeEnd(0),
                ],
                Terminator::Goto(1),
            ),
        ];
        b
    }
    #[test]
    fn renewal_needs_transfer_and_scope_end() {
        let mut b = renewing_loop();
        assert!(call_result_lifetime(&b, 1, 0));
        b.blocks[1].stmts.pop();
        assert!(!call_result_lifetime(&b, 1, 0));
        b = renewing_loop();
        b.blocks[1].stmts.remove(1);
        assert!(!call_result_lifetime(&b, 1, 0));
    }
    #[test]
    fn publication_is_not_erased_by_a_scope_end() {
        let mut b = renewing_loop();
        b.blocks[1]
            .stmts
            .push(Stmt::Assign(1, Rvalue::AddressOf(Operand::Copy(0))));
        assert!(!call_result_lifetime(&b, 1, 0));
    }
    #[test]
    fn every_backedge_needs_the_scope_boundary() {
        let mut b = renewing_loop();
        b.blocks[1].stmts.pop();
        b.blocks[1].term = Terminator::Branch {
            cond: Operand::Const(hir::Const::Bool(true), TyId(0)),
            then_block: 2,
            else_block: 3,
        };
        b.blocks
            .push(block(vec![Stmt::ScopeEnd(0)], Terminator::Goto(1)));
        b.blocks.push(block(vec![], Terminator::Goto(1)));
        assert!(!call_result_lifetime(&b, 1, 0));
        b.blocks[3].stmts.push(Stmt::ScopeEnd(0));
        assert!(call_result_lifetime(&b, 1, 0));
    }
}
