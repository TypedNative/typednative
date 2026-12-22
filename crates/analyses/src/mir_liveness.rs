//! Liveness / last-use over MIR (Phase 10, MIR-based).
//!
//! Standard backward dataflow over the MIR control-flow graph, plus last-use,
//! definition points, and loop-carried detection for access regions.

use std::collections::{HashMap, HashSet};

use mir::{BlockId, BodyKey, LocalId, Mir, Operand, Stmt, Terminator};

use crate::cfg;

/// A program point: (basic block, statement index within the block).
pub type Point = (u32, u32);

pub const ENTRY_POINT: Point = (0, 0);

#[derive(Default, Debug)]
pub struct MirLiveness {
    pub functions: HashMap<BodyKey, FnLive>,
}

#[derive(Default, Debug)]
pub struct FnLive {
    pub last_use: HashMap<LocalId, Point>,
    /// The **declaring** definition of each local: the earliest point, kept by
    /// the backward statement scan, so a later reassignment is distinguishable.
    pub def_point: HashMap<LocalId, Point>,
    /// The first definition of each local in execution order (A10-05); a local
    /// defined before a region and reassigned inside it is still outer to the
    /// region.
    pub first_def: HashMap<LocalId, Point>,
    pub loop_carried: HashSet<LocalId>,
    pub live_in: HashMap<BlockId, HashSet<LocalId>>,
    pub live_out: HashMap<BlockId, HashSet<LocalId>>,
    /// For each `read`/`write` binding (`body.access`): the program points at which it is
    /// live immediately before the statement (the terminator point is `(b, stmts.len())`).
    /// Phase 11 §5.1: the access region is `{ p : h ∈ live(p) }`.
    pub region_points: HashMap<LocalId, HashSet<Point>>,
}

/// Computes liveness for every MIR body, keyed by the body's stable
/// [`BodyKey`].
pub fn analyze(mir: &Mir) -> MirLiveness {
    let mut result = MirLiveness::default();
    for body in mir.bodies.iter() {
        diag::cancel::checkpoint();
        result
            .functions
            .insert(body.key.clone(), analyze_body(body));
    }
    result
}

/// Computes liveness for a single MIR body (the per-[`BodyKey`] demand query
/// of [`crate::db::Db::liveness`]). `analyze` is the whole-program form.
pub fn analyze_body(body: &mir::MirBody) -> FnLive {
    let block_count = body.blocks.len();
    let successors: Vec<Vec<BlockId>> = body.blocks.iter().map(cfg::successors).collect();
    // Block creation order is not execution order: `last_use`, `def_point` and
    // `first_def` compare program points across blocks, so they use the body's
    // RPO linearization (A10-05).
    let order = cfg::execution_order(body);

    // Compute each statement's operands once. Offsets refer to a single
    // contiguous buffer, also used by the backward last-use scan.
    let mut operands = Vec::new();
    let mut ranges = Vec::with_capacity(block_count);
    let mut defs = vec![HashSet::new(); block_count];
    let mut live_in = vec![HashSet::new(); block_count];
    let mut live_out = vec![HashSet::new(); block_count];
    let mut predecessors = vec![Vec::new(); block_count];
    let mut pending = Vec::new();
    for (b, block) in body.blocks.iter().enumerate() {
        diag::cancel::checkpoint();
        for &target in &successors[b] {
            predecessors[target as usize].push(b);
        }
        let mut offsets = Vec::with_capacity(block.stmts.len() + 1);
        offsets.push(operands.len());
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            let start = operands.len();
            append_uses(stmt, &mut operands);
            offsets.push(operands.len());
            // Reads of the destination in its own RHS precede the kill.
            for &local in &operands[start..] {
                if !defs[b].contains(&local) && live_in[b].insert(local) {
                    pending.push((b, local));
                }
            }
            if let Stmt::Assign(local, _) = stmt {
                defs[b].insert(*local);
            }
        }
        if let Some(local) = term_use(&block.term) {
            if !defs[b].contains(&local) && live_in[b].insert(local) {
                pending.push((b, local));
            }
        }
        ranges.push(offsets);
    }

    // A new live-in fact propagates to each predecessor exactly once.
    // Local definitions kill propagation, even on loop backedges. Seed
    // every block, including unreachable blocks as in the full solver.
    while let Some((b, local)) = pending.pop() {
        diag::cancel::checkpoint();
        for &pred in &predecessors[b] {
            if live_out[pred].insert(local)
                && !defs[pred].contains(&local)
                && live_in[pred].insert(local)
            {
                pending.push((pred, local));
            }
        }
    }
    let mut fn_live = FnLive::default();

    for local in body.locals.iter().take(body.arg_count) {
        fn_live.def_point.insert(local.id, ENTRY_POINT);
        fn_live.first_def.insert(local.id, ENTRY_POINT);
    }

    // Last-use and definition points, scanning each block backward. The terminator runs
    // after every statement, so its operands are checked against `live_out` first and are
    // live before it; checking them after the statement scan would test a set that already
    // holds the block's statement uses, and a handle used by a statement and then by the
    // terminator would lose its last use (A11-04).
    let tracked: Vec<LocalId> = body.access.iter().map(|a| a.local).collect();
    for (b, block) in body.blocks.iter().enumerate() {
        diag::cancel::checkpoint();
        let mut live = live_out[b].clone();
        let term = term_use(&block.term);
        if let Some(local) = term {
            if !live.contains(&local) {
                let point = (b as u32, block.stmts.len() as u32);
                let entry = fn_live.last_use.entry(local).or_insert(point);
                if cfg::point_after(&order, point, *entry) {
                    *entry = point;
                }
            }
        }
        live.extend(term);
        note_region_points(
            &mut fn_live,
            &tracked,
            &live,
            (b as u32, block.stmts.len() as u32),
        );
        for i in (0..block.stmts.len()).rev() {
            diag::cancel::checkpoint();
            let stmt = &block.stmts[i];
            let uses = &operands[ranges[b][i]..ranges[b][i + 1]];
            for &local in uses {
                if !live.contains(&local) {
                    let point = (b as u32, i as u32);
                    let entry = fn_live.last_use.entry(local).or_insert(point);
                    if cfg::point_after(&order, point, *entry) {
                        *entry = point;
                    }
                }
            }
            if let Stmt::Assign(local, _) = stmt {
                let local = *local;
                let point = (b as u32, i as u32);
                // The **declaring** definition: the statement scan runs backward
                // and iterates blocks forward, so this keeps the earliest point,
                // which `check_stmt` relies on to tell a binding's declaration
                // from a later reassignment (a mutation). `first_def` keeps the
                // first definition in execution order (A10-05).
                fn_live.def_point.insert(local, point);
                match fn_live.first_def.get(&local).copied() {
                    Some(previous) if !cfg::point_after(&order, previous, point) => {}
                    _ => {
                        fn_live.first_def.insert(local, point);
                    }
                }
                live.remove(&local);
            }
            live.extend(uses.iter().copied());
            note_region_points(&mut fn_live, &tracked, &live, (b as u32, i as u32));
        }
    }

    // Loop-carried: locals live at the target of a backedge.
    for (b, succs) in successors.iter().enumerate() {
        for &s in succs {
            if s <= b as u32 {
                for local in &live_in[s as usize] {
                    fn_live.loop_carried.insert(*local);
                }
            }
        }
    }

    // Transfer ownership of the sets after the last-use and loop scans.
    fn_live.live_in = live_in
        .into_iter()
        .enumerate()
        .map(|(i, set)| (i as u32, set))
        .collect();
    fn_live.live_out = live_out
        .into_iter()
        .enumerate()
        .map(|(i, set)| (i as u32, set))
        .collect();
    fn_live
}

/// Records `point` in the region of each tracked access binding live before it.
fn note_region_points(
    fn_live: &mut FnLive,
    tracked: &[LocalId],
    live: &HashSet<LocalId>,
    point: Point,
) {
    for local in tracked {
        if live.contains(local) {
            fn_live
                .region_points
                .entry(*local)
                .or_default()
                .insert(point);
        }
    }
}

fn operand_local(op: &Operand) -> Option<LocalId> {
    match op {
        Operand::Copy(local) | Operand::Move(local) => Some(*local),
        Operand::Const(_, _) => None,
    }
}

fn append_uses(stmt: &Stmt, uses: &mut Vec<LocalId>) {
    match stmt {
        Stmt::Assign(_, rvalue) => {
            // Phase 54 rev 17 (54-B1): the type split leaves the narrow operand coverage
            // unchanged; widening it is a separate spec change.
            uses.extend(
                cfg::narrow_rvalue_operands(rvalue)
                    .into_iter()
                    .filter_map(operand_local),
            );
        }
        // `stmt_operands` covers the stored value; the field base is an
        // additional implicit use.
        Stmt::StoreField { base, .. } | Stmt::StoreTupleField { base, .. } => {
            uses.push(*base);
            uses.extend(
                mir::walk::stmt_operands(stmt)
                    .into_iter()
                    .filter_map(operand_local),
            );
        }
        Stmt::StoreEnv { .. }
        | Stmt::GlobalStore { .. }
        | Stmt::StaticStore { .. }
        | Stmt::AsyncScopeExit(_)
        | Stmt::AsyncSpawn(_) => {
            uses.extend(
                mir::walk::stmt_operands(stmt)
                    .into_iter()
                    .filter_map(operand_local),
            );
        }
        Stmt::Drop(local)
        | Stmt::DropOld(local)
        | Stmt::ReadAccess(local, _)
        | Stmt::WriteAccess(local, _) => {
            uses.push(*local);
        }
        Stmt::DropIfFlag { local, flag, .. } => {
            uses.push(*local);
            uses.push(*flag);
        }
        Stmt::StorageLive(_)
        | Stmt::StorageDead(_)
        | Stmt::EndAccess(_)
        | Stmt::Alloc { .. }
        | Stmt::ResolveStorage(_, _)
        | Stmt::RegionEnter
        | Stmt::RegionExit
        | Stmt::ParallelEnter { .. }
        | Stmt::ParallelExit
        | Stmt::ScopeEnd(_)
        | Stmt::ParallelNode { .. }
        | Stmt::ParallelPhase
        | Stmt::Spawn { .. }
        | Stmt::CancelCheck
        | Stmt::Loc(..)
        | Stmt::BeginLoan(_)
        | Stmt::Nop => {}
    }
}

fn term_use(term: &Terminator) -> Option<LocalId> {
    match term {
        Terminator::Branch { cond, .. } | Terminator::Return(Some(cond)) => operand_local(cond),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use hir::HirAccess;
    use mir::{BasicBlock, BlockId, LocalDecl, LocalId, Mir, Operand, Rvalue, Stmt, Terminator};
    use resolve::DefId;
    use ty::TyId;

    use crate::cfg;

    fn local(id: LocalId) -> LocalDecl {
        LocalDecl {
            id,
            name: format!("l{id}").into(),
            ty: TyId(0),
            access: HirAccess::Owned,
            storage: None,
            span: span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0)),
            align: None,
            parallel: None,
            scope: u32::MAX,
        }
    }

    fn const_assign(dst: LocalId) -> Stmt {
        Stmt::Assign(
            dst,
            Rvalue::Use(Operand::Const(hir::Const::Int(1), TyId(0))),
        )
    }

    fn copy_assign(dst: LocalId, src: LocalId) -> Stmt {
        Stmt::Assign(dst, Rvalue::Use(Operand::Copy(src)))
    }

    fn block(stmts: Vec<Stmt>, term: Terminator) -> BasicBlock {
        BasicBlock { stmts, term }
    }

    fn single_body(key: &str, local_count: LocalId, blocks: Vec<BasicBlock>) -> Mir {
        Mir {
            bodies: vec![mir::MirBody {
                return_access: None,
                async_task: None,
                read_spans: Default::default(),
                owner: DefId(0),
                key: mir::body_key(key, 0),
                name: "brute".to_string(),
                closure: None,
                capture_tys: Vec::new(),
                has_env: false,
                ret: TyId(0),
                arg_count: 0,
                locals: (0..local_count).map(local).collect(),
                access: Vec::new(),
                blocks,
                entry: 0,
            }],
            destructor_glue: HashMap::new(),
            generation: 0,
            instance_names: Default::default(),
        }
    }

    fn operand_use(op: &Operand, uses: &mut HashSet<LocalId>) {
        match op {
            Operand::Copy(local) | Operand::Move(local) => {
                uses.insert(*local);
            }
            Operand::Const(_, _) => {}
        }
    }

    /// Block-level uses/defs, computed independently of `append_uses` (the
    /// path-enumeration cross-check reads these, never the analysis). Uses the
    /// shared canonical walker per the layering rules, not the analysis.
    /// The upward-exposed uses and the definitions of a block: a use counts only when no
    /// earlier statement of the block defined the local (standard gen/kill).
    fn block_use_def(block: &BasicBlock) -> (HashSet<LocalId>, HashSet<LocalId>) {
        let mut uses = HashSet::new();
        let mut defs = HashSet::new();
        for stmt in &block.stmts {
            let mut stmt_uses = HashSet::new();
            let mut stmt_defs = HashSet::new();
            match stmt {
                Stmt::Assign(dst, rvalue) => {
                    stmt_defs.insert(*dst);
                    for op in mir::walk::rvalue_operands(rvalue) {
                        operand_use(op, &mut stmt_uses);
                    }
                }
                Stmt::StoreField { base, value, .. }
                | Stmt::StoreTupleField { base, value, .. } => {
                    stmt_uses.insert(*base);
                    operand_use(value, &mut stmt_uses);
                }
                Stmt::StoreEnv { value, .. }
                | Stmt::GlobalStore { value, .. }
                | Stmt::StaticStore { value, .. } => {
                    operand_use(value, &mut stmt_uses);
                }
                Stmt::Drop(local)
                | Stmt::DropOld(local)
                | Stmt::ReadAccess(local, _)
                | Stmt::WriteAccess(local, _) => {
                    stmt_uses.insert(*local);
                }
                Stmt::DropIfFlag { local, flag, .. } => {
                    stmt_uses.insert(*local);
                    stmt_uses.insert(*flag);
                }
                _ => {}
            }
            // A statement's uses happen before its own definition.
            uses.extend(stmt_uses.difference(&defs).copied());
            defs.extend(stmt_defs);
        }
        let mut term_uses = HashSet::new();
        match &block.term {
            Terminator::Branch { cond, .. } => operand_use(cond, &mut term_uses),
            Terminator::Return(Some(op)) => operand_use(op, &mut term_uses),
            _ => {}
        }
        uses.extend(term_uses.difference(&defs).copied());
        (uses, defs)
    }

    /// Independent block-level liveness: a local is live-in at `start` iff some
    /// cycle-free path from `start` uses it before defining it. This enumerates
    /// paths with a DFS (no fixpoint iteration), so agreement with `analyze` is
    /// a genuine cross-check. A cycle can always be excised from a witness path
    /// (same use, fewer kills), so simple paths suffice.
    fn brute_live_in(blocks: &[BasicBlock], start: BlockId) -> HashSet<LocalId> {
        let info: Vec<(HashSet<LocalId>, HashSet<LocalId>)> =
            blocks.iter().map(block_use_def).collect();
        let mut out = HashSet::new();
        let mut visited = vec![false; blocks.len()];
        fn dfs(
            blocks: &[BasicBlock],
            info: &[(HashSet<LocalId>, HashSet<LocalId>)],
            current: BlockId,
            killed: &HashSet<LocalId>,
            visited: &mut [bool],
            out: &mut HashSet<LocalId>,
        ) {
            visited[current as usize] = true;
            let (uses, defs) = &info[current as usize];
            out.extend(
                uses.iter()
                    .filter(|local| !killed.contains(*local))
                    .copied(),
            );
            let mut killed = killed.clone();
            killed.extend(defs.iter().copied());
            for succ in cfg::successors(&blocks[current as usize]) {
                if !visited[succ as usize] {
                    dfs(blocks, info, succ, &killed, visited, out);
                }
            }
            visited[current as usize] = false;
        }
        dfs(
            blocks,
            &info,
            start,
            &HashSet::new(),
            &mut visited,
            &mut out,
        );
        out
    }

    /// Asserts the fixpoint `live_in`/`live_out` of every block equals the
    /// path-enumeration result (`live_out` is the union of the successors'
    /// brute-force `live_in`, matching the analysis equation).
    fn check_brute_force(mir: &Mir) {
        let result = super::analyze(mir);
        let body = &mir.bodies[0];
        let live = &result.functions[&body.key];
        for (index, block) in body.blocks.iter().enumerate() {
            let current = index as BlockId;
            let expected_in = brute_live_in(&body.blocks, current);
            assert_eq!(
                live.live_in.get(&current),
                Some(&expected_in),
                "live_in mismatch at block {current}"
            );
            let mut expected_out = HashSet::new();
            for succ in cfg::successors(block) {
                expected_out.extend(brute_live_in(&body.blocks, succ));
            }
            assert_eq!(
                live.live_out.get(&current),
                Some(&expected_out),
                "live_out mismatch at block {current}"
            );
        }
    }

    fn set(xs: &[LocalId]) -> HashSet<LocalId> {
        xs.iter().copied().collect()
    }

    #[test]
    fn self_use_precedes_kill_and_unreachable_cycle_still_converges() {
        let mir = single_body(
            "self_use",
            3,
            vec![
                block(
                    vec![copy_assign(0, 0)],
                    Terminator::Return(Some(Operand::Copy(0))),
                ),
                block(vec![copy_assign(1, 2)], Terminator::Goto(2)),
                block(vec![copy_assign(2, 1)], Terminator::Goto(1)),
            ],
        );
        check_brute_force(&mir);
        let live = super::analyze_body(&mir.bodies[0]);
        assert_eq!(live.live_in[&0], set(&[0]));
        assert_eq!(live.last_use[&0], (0, 1));
        assert_eq!(live.live_in[&1], set(&[2]));
        assert_eq!(live.live_in[&2], set(&[1]));
        assert!(live.loop_carried.contains(&2));
    }

    /// Branch + merge. Locals: 0 = cond, 1 = x, 2 = y, 3 = z.
    fn diamond() -> Mir {
        single_body(
            "brute_diamond",
            4,
            vec![
                block(
                    vec![const_assign(0), const_assign(1)],
                    Terminator::Branch {
                        cond: Operand::Copy(0),
                        then_block: 1,
                        else_block: 2,
                    },
                ),
                block(vec![copy_assign(2, 1)], Terminator::Goto(3)),
                block(vec![], Terminator::Goto(3)),
                block(
                    vec![copy_assign(3, 2)],
                    Terminator::Return(Some(Operand::Copy(3))),
                ),
            ],
        )
    }

    /// Straight line: definitions before uses in one block. Locals: 0 = a,
    /// 1 = b, 2 = c. A10-06 (P10.8.1): a local defined in the block before its
    /// use is not live-in, so every set is empty even though the block uses
    /// three locals — the property a stubbed "everything is live" analysis fails.
    fn straight_line() -> Mir {
        single_body(
            "brute_straight",
            3,
            vec![block(
                vec![const_assign(0), const_assign(1), copy_assign(2, 1)],
                Terminator::Return(Some(Operand::Copy(2))),
            )],
        )
    }

    #[test]
    fn straight_line_matches_brute_force() {
        let mir = straight_line();
        let result = super::analyze(&mir);
        let live = &result.functions[&mir.bodies[0].key];
        assert_eq!(live.live_in[&0], set(&[]));
        assert_eq!(live.live_out[&0], set(&[]));
        // The last use of `b` is the copy at statement 2, and of `c` the
        // terminator; `a` is defined and never used.
        assert_eq!(live.last_use.get(&1).copied(), Some((0, 2)));
        assert_eq!(live.last_use.get(&2).copied(), Some((0, 3)));
        assert!(!live.last_use.contains_key(&0), "`a` is never used");
        check_brute_force(&mir);
    }

    /// Two `return`s in different blocks. Locals: 0 = cond, 1 = x, 2 = y (both
    /// never defined, hence live at entry). A10-06 (P10.8.2): the two exits are
    /// separate successors, so the entry is live-out on both, and a CFG with one
    /// `Return` (all the older fixtures) cannot show this.
    fn multi_return() -> Mir {
        single_body(
            "brute_multireturn",
            3,
            vec![
                block(
                    vec![const_assign(0)],
                    Terminator::Branch {
                        cond: Operand::Copy(0),
                        then_block: 1,
                        else_block: 2,
                    },
                ),
                block(vec![], Terminator::Return(Some(Operand::Copy(1)))),
                block(vec![], Terminator::Return(Some(Operand::Copy(2)))),
            ],
        )
    }

    #[test]
    fn multi_return_matches_brute_force() {
        let mir = multi_return();
        let result = super::analyze(&mir);
        let live = &result.functions[&mir.bodies[0].key];
        // Local 0 is defined before the branch. The return values are live-in.
        assert_eq!(live.live_in[&0], set(&[1, 2]));
        assert_eq!(live.live_out[&0], set(&[1, 2]));
        assert_eq!(live.live_in[&1], set(&[1]));
        assert_eq!(live.live_out[&1], set(&[]));
        assert_eq!(live.live_in[&2], set(&[2]));
        assert_eq!(live.live_out[&2], set(&[]));
        check_brute_force(&mir);
    }

    #[test]
    fn diamond_matches_brute_force() {
        let mir = diamond();
        let result = super::analyze(&mir);
        let live = &result.functions[&mir.bodies[0].key];
        // Hand-computed block-level expectations, from the standard gen/kill sets: a
        // use counts only before its own block's definition (block 0 defines 0 and 1
        // before its branch reads 0; block 3 defines 3 after reading 2), so a stubbed
        // analysis returning empty sets fails here.
        assert_eq!(live.live_in[&0], set(&[2]));
        assert_eq!(live.live_out[&0], set(&[1, 2]));
        assert_eq!(live.live_in[&1], set(&[1]));
        assert_eq!(live.live_out[&1], set(&[2]));
        assert_eq!(live.live_in[&2], set(&[2]));
        assert_eq!(live.live_out[&2], set(&[2]));
        assert_eq!(live.live_in[&3], set(&[2]));
        assert_eq!(live.live_out[&3], set(&[]));
        check_brute_force(&mir);
    }

    /// Loop with a backedge. Locals: 0 = cond, 1 = x, 2 = y.
    fn loop_backedge() -> Mir {
        single_body(
            "brute_loop",
            3,
            vec![
                block(vec![const_assign(0), const_assign(1)], Terminator::Goto(1)),
                block(
                    vec![copy_assign(2, 1)],
                    Terminator::Branch {
                        cond: Operand::Copy(0),
                        then_block: 2,
                        else_block: 3,
                    },
                ),
                block(vec![copy_assign(1, 2)], Terminator::Goto(1)),
                block(vec![], Terminator::Return(Some(Operand::Copy(1)))),
            ],
        )
    }

    #[test]
    fn loop_matches_brute_force() {
        let mir = loop_backedge();
        let result = super::analyze(&mir);
        let live = &result.functions[&mir.bodies[0].key];
        // Hand-computed: the entry defines both `cond` and `x` before any use,
        // so nothing is live at block 0; `x`/`y` cycle around the backedge.
        assert_eq!(live.live_in[&0], set(&[]));
        assert_eq!(live.live_out[&0], set(&[0, 1]));
        assert_eq!(live.live_in[&1], set(&[0, 1]));
        assert_eq!(live.live_out[&1], set(&[0, 1, 2]));
        assert_eq!(live.live_in[&2], set(&[0, 2]));
        assert_eq!(live.live_out[&2], set(&[0, 1]));
        assert_eq!(live.live_in[&3], set(&[1]));
        assert_eq!(live.live_out[&3], set(&[]));
        // A10-06 (P10.8.3): `cond` and `x` cross the backedge (block 2 -> 1), so
        // both are loop-carried; `y` is only read inside the body.
        assert!(live.loop_carried.contains(&0), "{:?}", live.loop_carried);
        assert!(live.loop_carried.contains(&1), "{:?}", live.loop_carried);
        assert!(!live.loop_carried.contains(&2), "{:?}", live.loop_carried);
        check_brute_force(&mir);
    }

    /// Three predecessors joining at one block. Locals: 0 = cond, 1 = x,
    /// 2 = y (never defined, hence live at entry), 3 = flag.
    fn multi_pred() -> Mir {
        single_body(
            "brute_join3",
            4,
            vec![
                block(
                    vec![const_assign(0), const_assign(3)],
                    Terminator::Branch {
                        cond: Operand::Copy(0),
                        then_block: 1,
                        else_block: 2,
                    },
                ),
                block(vec![copy_assign(1, 2)], Terminator::Goto(4)),
                block(
                    vec![],
                    Terminator::Branch {
                        cond: Operand::Copy(3),
                        then_block: 3,
                        else_block: 4,
                    },
                ),
                block(vec![const_assign(1)], Terminator::Goto(4)),
                block(vec![], Terminator::Return(Some(Operand::Copy(1)))),
            ],
        )
    }

    /// A10-05: block **creation** order is not execution order. This is the
    /// shape the lowering gives a `while` loop (`--emit-mir`): the exit block is
    /// created third, before the body (`bb4`), the failure edge (`bb5`) and the
    /// back edge (`bb6`).
    fn while_loop() -> Mir {
        single_body(
            "while_loop",
            2,
            vec![
                block(vec![const_assign(0)], Terminator::Goto(1)),
                block(vec![], Terminator::Goto(2)),
                block(
                    vec![copy_assign(0, 0)],
                    Terminator::Branch {
                        cond: Operand::Copy(0),
                        then_block: 4,
                        else_block: 5,
                    },
                ),
                block(vec![copy_assign(0, 1)], Terminator::Return(None)),
                block(vec![const_assign(0)], Terminator::Goto(6)),
                block(vec![], Terminator::Goto(3)),
                block(vec![], Terminator::Goto(1)),
            ],
        )
    }

    #[test]
    fn execution_order_follows_the_edges_not_the_block_index() {
        let mir = while_loop();
        let body = &mir.bodies[0];
        let order = cfg::execution_order(body);
        assert_eq!(order[0], 0, "the entry block is first: {order:?}");
        // The invariant the analyses rely on: every edge that is not a back edge
        // goes to a later position, so "after" follows reachability. The order
        // among mutually exclusive blocks is the one deterministic
        // linearization (the same reverse postorder the backends emit).
        let forward = [(0, 1), (1, 2), (2, 4), (2, 5), (5, 3), (4, 6)];
        for (from, to) in forward {
            assert!(
                order[from] < order[to],
                "edge {from} -> {to} is not forward in {order:?}"
            );
        }
        // The back edge (`bb6 -> bb1`) is the only one that goes back.
        assert_eq!(order[6], *order.iter().max().expect("non-empty"));
        // The header precedes its body: the property `block_rpo` pins in codegen.
        assert!(order[2] < order[4]);
    }

    /// A10-05: the last use is the one that executes last in the body's
    /// linearization, not the one in the numerically greatest block. Both arms
    /// of this diamond are dead ends (each returns); the `then` arm is block 1 and
    /// the `else` arm block 2, the lowering's creation order.
    fn a_diamond_with_two_dead_ends() -> Mir {
        single_body(
            "two_dead_ends",
            2,
            vec![
                block(
                    vec![const_assign(0)],
                    Terminator::Branch {
                        cond: Operand::Copy(0),
                        then_block: 1,
                        else_block: 2,
                    },
                ),
                block(vec![copy_assign(0, 1)], Terminator::Return(None)),
                block(vec![copy_assign(0, 1)], Terminator::Return(None)),
            ],
        )
    }

    #[test]
    fn last_use_follows_execution_order_not_block_index() {
        let mir = a_diamond_with_two_dead_ends();
        let order = cfg::execution_order(&mir.bodies[0]);
        assert_eq!(order, vec![0, 2, 1]);
        let result = super::analyze(&mir);
        let live = &result.functions[&mir.bodies[0].key];
        assert_eq!(
            live.last_use.get(&1).copied(),
            Some((1, 0)),
            "block 1 is later than block 2 in the linearization: {:?}",
            live.last_use
        );
    }

    #[test]
    fn multi_predecessor_join_matches_brute_force() {
        let mir = multi_pred();
        let result = super::analyze(&mir);
        let live = &result.functions[&mir.bodies[0].key];
        // Hand-computed: `x` is defined on the b1 and b3 paths but not on the
        // direct b2 -> b4 path, so it stays live into the join from block 2.
        assert_eq!(live.live_in[&0], set(&[1, 2]));
        assert_eq!(live.live_out[&0], set(&[1, 2, 3]));
        assert_eq!(live.live_in[&1], set(&[2]));
        assert_eq!(live.live_out[&1], set(&[1]));
        assert_eq!(live.live_in[&2], set(&[1, 3]));
        assert_eq!(live.live_out[&2], set(&[1]));
        assert_eq!(live.live_in[&3], set(&[]));
        assert_eq!(live.live_out[&3], set(&[1]));
        assert_eq!(live.live_in[&4], set(&[1]));
        assert_eq!(live.live_out[&4], set(&[]));
        check_brute_force(&mir);
    }
}
