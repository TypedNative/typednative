//! Loop Analysis and auto-vectorization legality (Phase 34; design §39–§40).
//!
//! Loops are recovered from the MIR CFG: a natural loop is headed by the target
//! of a back edge (an edge whose target dominates its source). The analysis
//! reports the header, body, exits, preheader, and induction variables, and
//! `vectorize_legal` gives a conservative untyped verdict. The typed production
//! query additionally admits memory loops with a [`memory::MemoryProof`]. Stores
//! without this proof, address escapes, synchronization, calls, allocation/drop
//! and unproven carried dependencies block vectorization. Reductions require
//! order/trap proof, not merely recognition of their syntactic shape. Every
//! unknown is `Skip` (Phase 34 §4: "no transformation without a Verdict", §5.2
//! step 2: a cross-iteration dependence blocks vectorization).
//!
//! Actual vectorization is performed by LLVM's loop/SLP vectorizers at `-O2`
//! (Phase 33 wired the optimization level through to clang). The compiler's own
//! verdict gates whether a loop is considered eligible.

use std::collections::{HashMap, HashSet};

#[path = "mir_loop_helpers.rs"]
mod helpers;

use crate::cfg;
use mir::{BlockId, LocalId, Mir, MirBody, Operand, Rvalue, Stmt};

/// Loop information for every function body.
#[derive(Clone, Debug, Default)]
pub struct Loops {
    pub functions: Vec<FnLoops>,
}

/// Loops of one function body.
#[derive(Clone, Debug)]
pub struct FnLoops {
    pub owner: resolve::DefId,
    pub loops: Vec<LoopInfo>,
}

/// One natural loop.
#[derive(Clone, Debug)]
pub struct LoopInfo {
    pub header: BlockId,
    /// The unique predecessor of the header outside the loop, if any.
    pub preheader: Option<BlockId>,
    /// Loop blocks, sorted ascending, including the header.
    pub body: Vec<BlockId>,
    /// Loop blocks with a successor outside the loop.
    pub exits: Vec<BlockId>,
    /// Best-effort induction variables (locals incremented in the loop).
    pub induction: Vec<InductionVar>,
    /// Syntactically recognized reduction accumulators (`acc = acc + x`).
    /// Recognition alone proves neither strict FP order nor integer trap order.
    pub reductions: Vec<LocalId>,
}

impl LoopInfo {
    /// A syntactically recognized recurrence, not a semantic legality proof.
    fn is_recurrence(&self, local: LocalId) -> bool {
        self.induction.iter().any(|i| i.local == local) || self.reductions.contains(&local)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InductionVar {
    pub local: LocalId,
}

/// Whether a loop may be vectorized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Vectorize,
    Skip,
}

/// Analyzes every function body in `mir`.
pub fn analyze(mir: &Mir) -> Loops {
    Loops {
        functions: mir
            .bodies
            .iter()
            .map(|body| FnLoops {
                owner: body.owner,
                loops: analyze_body(body),
            })
            .collect(),
    }
}

/// Natural loops of one body, ordered by header.
#[allow(clippy::needless_range_loop)]
pub fn analyze_body(body: &MirBody) -> Vec<LoopInfo> {
    let n = body.blocks.len();
    let succ = |b: usize| cfg::successors(&body.blocks[b]);
    let preds = predecessors(body);

    let dominators = dominators(body, &preds, n);

    // Back edges: `b -> h` where `h` dominates `b`.
    let mut groups: HashMap<BlockId, HashSet<BlockId>> = HashMap::new();
    for b in 0..n {
        for s in succ(b) {
            if dominators[b].contains(&s) {
                let loop_blocks = natural_loop(&preds, b as BlockId, s);
                groups.entry(s).or_default().extend(loop_blocks);
            }
        }
    }

    let mut infos: Vec<LoopInfo> = Vec::new();
    for (header, set) in groups {
        let mut blocks: Vec<BlockId> = set.into_iter().collect();
        blocks.sort_unstable();
        blocks.dedup();
        let exits: Vec<BlockId> = blocks
            .iter()
            .copied()
            .filter(|b| {
                cfg::successors(&body.blocks[*b as usize])
                    .iter()
                    .any(|s| !blocks.contains(s))
            })
            .collect();
        let preheader = preds.get(&header).and_then(|ps| {
            let outside: Vec<BlockId> =
                ps.iter().copied().filter(|p| !blocks.contains(p)).collect();
            if outside.len() == 1 {
                Some(outside[0])
            } else {
                None
            }
        });
        let (induction, reductions) = recurrences(body, &blocks);
        infos.push(LoopInfo {
            header,
            preheader,
            body: blocks,
            exits,
            induction,
            reductions,
        });
    }
    infos.sort_by_key(|l| l.header);
    infos
}

/// A conservative vectorization verdict: a loop is eligible only if it contains
/// no side-effecting statements (calls, prints, stores, allocations, drops, atomics,
/// address escapes) and no loop-carried dependence outside a recognized induction
/// variable. Reductions require typed order/trap proof that this untyped query
/// does not have. Access markers and storage bookkeeping are ignored.
pub fn vectorize_legal(body: &MirBody, loop_info: &LoopInfo) -> Verdict {
    // A34-15: LLVM reduction recognition is not strict-order proof. A forced
    // hint reassociated f32 cancellation even without fast-math flags. Until
    // typed FP/order and integer-trap proofs exist, no reduction is eligible.
    if !loop_info.reductions.is_empty() {
        return Verdict::Skip;
    }
    for &b in &loop_info.body {
        for stmt in &body.blocks[b as usize].stmts {
            if stmt_is_effect(stmt) {
                return Verdict::Skip;
            }
        }
    }
    if has_unproven_carried_dependence(body, loop_info) {
        return Verdict::Skip;
    }
    Verdict::Vectorize
}

/// Maps `(function, latch block)` to whether the loop may be vectorized
/// (Phase 34): the latch is a loop block with a back edge to the header.
/// The verdict reuses [`vectorize_legal`], so gating never diverges from it.
///
/// `analyze` preserves body order, so `functions[i]` describes
/// `mir.bodies[i]`; the pairing must not be a `find` by owner, because one
/// generic function has one body per monomorphized instance and the instances
/// can differ in the very statement shapes the verdict reads (CR-analyses-04).
/// The map key is still `(DefId, BlockId)` for the backends; when two instances
/// of one owner share a latch block id, the entry is the **conjunction** of
/// their verdicts, so an instance that must skip disables the gate.
pub fn gating(mir: &Mir) -> HashMap<(resolve::DefId, BlockId), bool> {
    gating_by(mir, vectorize_legal)
}

/// Typed production gate: memory writes need a bounded independence proof;
/// syntactic recurrences alone never authorize strict FP reassociation.
pub fn vectorize_legal_with_types(body: &MirBody, lp: &LoopInfo, cx: &ty::TyCtx) -> Verdict {
    vectorize_with_helpers(body, lp, cx, &helpers::Pointwise::default())
}

fn vectorize_with_helpers(
    body: &MirBody,
    lp: &LoopInfo,
    cx: &ty::TyCtx,
    helpers: &helpers::Pointwise,
) -> Verdict {
    if lp.induction.iter().any(|iv| {
        !body
            .locals
            .iter()
            .find(|d| d.id == iv.local)
            .is_some_and(|d| {
                matches!(
                    cx.kind(cx.resolve(d.ty)),
                    ty::TyKind::Uint(_) | ty::TyKind::Int(_)
                )
            })
            || !is_control_induction(body, lp, iv.local)
    }) {
        return Verdict::Skip;
    }
    if vectorize_legal(body, lp) == Verdict::Vectorize
        || memory::prove_with_helpers(body, lp, cx, helpers).is_some()
    {
        Verdict::Vectorize
    } else {
        Verdict::Skip
    }
}

pub fn gating_with_types(mir: &Mir, cx: &ty::TyCtx) -> HashMap<(resolve::DefId, BlockId), bool> {
    let helpers = helpers::analyze(mir, cx);
    gating_by(mir, |body, lp| {
        vectorize_with_helpers(body, lp, cx, &helpers)
    })
}

/// Per-instance remarks use the same helper context as production gating.
pub fn typed_verdicts(mir: &Mir, cx: &ty::TyCtx) -> HashMap<(mir::BodyKey, BlockId), Verdict> {
    let helpers = helpers::analyze(mir, cx);
    let loops = analyze(mir);
    let mut result = HashMap::new();
    for (body, f) in mir.bodies.iter().zip(&loops.functions) {
        for lp in &f.loops {
            result.insert(
                (body.key.clone(), lp.header),
                vectorize_with_helpers(body, lp, cx, &helpers),
            );
        }
    }
    result
}

fn is_control_induction(body: &MirBody, lp: &LoopInfo, iv: LocalId) -> bool {
    lp.body.iter().any(|b| {
        let mir::Terminator::Branch { cond: Operand::Copy(cond), .. } = &body.blocks[*b as usize].term else { return false; };
        body.blocks[*b as usize].stmts.iter().any(|s| matches!(s,
            Stmt::Assign(d, Rvalue::Binary(ast::BinOp::Lt | ast::BinOp::Le | ast::BinOp::Gt | ast::BinOp::Ge | ast::BinOp::Eq | ast::BinOp::Ne, a, b))
                if d == cond && [a, b].iter().any(|o| matches!(o, Operand::Copy(l) | Operand::Move(l) if *l == iv))))
    })
}

fn gating_by(
    mir: &Mir,
    verdict: impl Fn(&MirBody, &LoopInfo) -> Verdict,
) -> HashMap<(resolve::DefId, BlockId), bool> {
    let mut out: HashMap<(resolve::DefId, BlockId), bool> = HashMap::new();
    let loops = analyze(mir);
    for (body, func) in mir.bodies.iter().zip(&loops.functions) {
        debug_assert_eq!(body.owner, func.owner);
        for lp in &func.loops {
            let latch = lp
                .body
                .iter()
                .copied()
                .find(|b| cfg::successors(&body.blocks[*b as usize]).contains(&lp.header));
            if let Some(latch) = latch {
                let gate = verdict(body, lp) == Verdict::Vectorize;
                out.entry((func.owner, latch))
                    .and_modify(|existing| *existing &= gate)
                    .or_insert(gate);
            }
        }
    }
    out
}

/// A loop-carried dependence that is not a recognized recurrence.
///
/// Every local written inside the loop and read there creates a dependence
/// across iterations unless the read is dominated by a write in the same
/// iteration. Recognized induction variables and reductions are exempt from
/// this structural check; reduction semantics are rejected separately by
/// `vectorize_legal`. Any other carried value — a recurrence through a second local,
/// a step that depends on the accumulator, an unproven mix — is `Skip`
/// (Phase 34 §5.2 step 2).
fn has_unproven_carried_dependence(body: &MirBody, loop_info: &LoopInfo) -> bool {
    let assigned = assigned_locals(body, &loop_info.body);
    if assigned.is_empty() {
        return false;
    }
    let preds = predecessors(body);
    let dom = dominators(body, &preds, body.blocks.len());
    for &b in &loop_info.body {
        let mut written_earlier: HashSet<LocalId> = HashSet::new();
        for stmt in &body.blocks[b as usize].stmts {
            for op in mir::walk::stmt_operands(stmt) {
                let (Operand::Copy(local) | Operand::Move(local)) = op else {
                    continue;
                };
                if !assigned.contains(local) || loop_info.is_recurrence(*local) {
                    continue;
                }
                if written_earlier.contains(local)
                    || written_on_every_path(body, &dom, &loop_info.body, b, *local)
                {
                    continue;
                }
                return true;
            }
            collect_written(stmt, &mut written_earlier);
        }
    }
    false
}

/// Locals stored inside `blocks` (`Assign` and projected stores).
fn assigned_locals(body: &MirBody, blocks: &[BlockId]) -> HashSet<LocalId> {
    let mut out = HashSet::new();
    for &b in blocks {
        for stmt in &body.blocks[b as usize].stmts {
            collect_written(stmt, &mut out);
        }
    }
    out
}

fn collect_written(stmt: &Stmt, out: &mut HashSet<LocalId>) {
    match stmt {
        Stmt::Assign(local, _) => {
            out.insert(*local);
        }
        Stmt::StoreField { base, .. }
        | Stmt::StoreTupleField { base, .. }
        | Stmt::StorageLive(base)
        | Stmt::StorageDead(base) => {
            out.insert(*base);
        }
        _ => {}
    }
}

/// Whether some block that dominates `b` writes `local` unconditionally before
/// `b` runs (blocks are straight-line, so a write anywhere in a dominating block
/// executes before `b`).
fn written_on_every_path(
    body: &MirBody,
    dom: &[HashSet<BlockId>],
    loop_blocks: &[BlockId],
    b: BlockId,
    local: LocalId,
) -> bool {
    for p in dom[b as usize].iter().copied() {
        // A preheader initializer is a previous-iteration value, not evidence
        // that this iteration has already assigned the local (A34-15).
        if p == b || !loop_blocks.contains(&p) {
            continue;
        }
        if body.blocks[p as usize]
            .stmts
            .iter()
            .any(|stmt| stmt_writes(stmt, local))
        {
            return true;
        }
    }
    false
}

fn stmt_writes(stmt: &Stmt, local: LocalId) -> bool {
    match stmt {
        Stmt::Assign(dst, _) => *dst == local,
        Stmt::StoreField { base, .. }
        | Stmt::StoreTupleField { base, .. }
        | Stmt::StorageLive(base)
        | Stmt::StorageDead(base) => *base == local,
        _ => false,
    }
}

fn stmt_is_effect(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Assign(_, rv) => rvalue_is_effect(rv),
        Stmt::AsyncScopeExit(_) | Stmt::AsyncSpawn(_) => true,
        Stmt::StoreField { .. }
        | Stmt::StoreTupleField { .. }
        | Stmt::StoreEnv { .. }
        | Stmt::GlobalStore { .. }
        | Stmt::StaticStore { .. }
        | Stmt::RegionEnter
        | Stmt::RegionExit
        | Stmt::ParallelEnter { .. }
        | Stmt::ParallelExit
        | Stmt::ScopeEnd(_)
        | Stmt::ParallelNode { .. }
        | Stmt::ParallelPhase
        | Stmt::Spawn { .. }
        // Phase 47 §35.2: a cancellation checkpoint *is* an observable effect of the
        // iteration it sits in.
        | Stmt::CancelCheck
        | Stmt::Drop(_)
        | Stmt::DropOld(_)
        | Stmt::DropIfFlag { .. } => true,
        // Access markers, storage bookkeeping, and `Nop` are not effects.
        Stmt::StorageLive(_)
        | Stmt::StorageDead(_)
        | Stmt::ReadAccess(_, _)
        | Stmt::WriteAccess(_, _)
        | Stmt::EndAccess(_)
        | Stmt::Alloc { .. }
        | Stmt::ResolveStorage(_, _)
        | Stmt::Loc(..)
        | Stmt::BeginLoan(_) | Stmt::Nop => false,
    }
}

/// Whether an `Rvalue` has an observable effect that makes iterations of a loop
/// containing it non-independent.
///
/// Exhaustive on purpose: a new `Rvalue` variant must be classified here rather
/// than silently defaulting to "pure" (A34-06 — the verdict used to call
/// `index_set`, `scatter`, atomics and address escapes vectorizable).
fn rvalue_is_effect(rv: &Rvalue) -> bool {
    match rv {
        Rvalue::AsyncPoll { .. } | Rvalue::AsyncTake { .. } | Rvalue::AsyncRun { .. } | Rvalue::AsyncScopeEnter => true,
        // Pure value computation.
        Rvalue::CaptureTake { .. } | Rvalue::Use(_)
        | Rvalue::Binary(..)
        | Rvalue::Unary(..)
        | Rvalue::Field(..)
        | Rvalue::Index(..)
        | Rvalue::VectorCtor { .. }
        | Rvalue::VectorBinOp { .. }
        | Rvalue::VectorSwizzle { .. }
        | Rvalue::VectorReduceAdd { .. }
        | Rvalue::FloatSqrt { .. }
        | Rvalue::IntWrap { .. }
        | Rvalue::FloatToInt { .. }
        | Rvalue::FloatResize { .. }
        | Rvalue::IntToFloat { .. }
        | Rvalue::InterfaceData { .. }
        | Rvalue::MatrixCtor { .. }
        | Rvalue::MatrixColumn { .. }
        | Rvalue::MathUnary { .. }
        | Rvalue::MathBinary { .. }
        | Rvalue::SimdCompare { .. }
        | Rvalue::SimdSelect { .. }
        | Rvalue::SimdReduce { .. }
        | Rvalue::MaskTest { .. }
        | Rvalue::Convert { .. }
        | Rvalue::Saturating { .. }
        | Rvalue::Wrapping { .. }
        | Rvalue::TupleCtor { .. }
        | Rvalue::TupleField { .. }
        | Rvalue::MaybeCtor { .. }
        | Rvalue::ResultCtor { .. }
        | Rvalue::EnumCtor { .. }
        | Rvalue::HasVariant { .. }
        | Rvalue::Payload { .. }
        | Rvalue::Len(..)
        | Rvalue::Range { .. }
        | Rvalue::Is { .. }
        | Rvalue::LayoutOf { .. }
        | Rvalue::TypeIdOf { .. }
        | Rvalue::TypeNameOf { .. }
        | Rvalue::TypeMeta { .. }
        | Rvalue::TypeInfo { .. }
        | Rvalue::Reflection { .. }
        | Rvalue::IntToPtr { .. }
        | Rvalue::PtrToInt { .. }
        | Rvalue::PtrOffset { .. }
        | Rvalue::FnAddr { .. }
        | Rvalue::SliceFromParts { .. }
        | Rvalue::SliceTail { .. }
        | Rvalue::SliceRange { .. }
        | Rvalue::ParallelWorkers { .. }
        | Rvalue::AccessRef { .. }
        | Rvalue::AccessIndexRef { .. }
        | Rvalue::Nop => false,

        // Reads and local-only moves: they observe memory but do not change it
        // (a projection move zeroes a *local* sub-place only).
        Rvalue::GlobalLoad { .. }
        | Rvalue::GlobalAddr { .. }
        // BLK-3 slice 1: binding a place writes a pointer into a local; a store
        // through it is a separate statement the analysis classifies on its own.
        | Rvalue::PlaceFromPtr { .. }
        | Rvalue::StaticLoad { .. }
        | Rvalue::MoveField { .. }
        | Rvalue::MovePayload { .. }
        | Rvalue::MoveIndex { .. }
        | Rvalue::SimdLoad { .. }
        | Rvalue::Gather { .. }
        | Rvalue::ReadElement { .. }
        | Rvalue::IndexUnchecked(..)
        | Rvalue::RawRead { .. }
        | Rvalue::PtrRead { .. }
        | Rvalue::EnvLoad { .. }
        | Rvalue::UnknownPayload { .. } => false,

        // Calls, output, allocation, drops, memory writes, atomics/locks and
        // address escapes: iterations cannot be proven independent.
        Rvalue::Call { .. }
        | Rvalue::VirtualCall { .. }
        | Rvalue::InterfaceCall { .. }
        | Rvalue::CallClosure { .. }
        | Rvalue::Print(_)
        | Rvalue::Println(_)
        | Rvalue::Format(..)
        | Rvalue::StringClone(_)
        | Rvalue::UnknownCtor { .. }
        | Rvalue::StructCtor { .. }
        | Rvalue::ArrayCtor { .. }
        | Rvalue::ArrayRepeat { .. }
        | Rvalue::ClosureCtor { .. }
        | Rvalue::InterfaceCtor { .. }
        | Rvalue::SimdStore { .. }
        | Rvalue::Scatter { .. }
        | Rvalue::AddressOf(..)
        | Rvalue::PlaceAddr { .. }
        | Rvalue::StorageAddr { .. }
        | Rvalue::RawWrite { .. }
        | Rvalue::PtrWrite { .. }
        | Rvalue::Atomic { .. }
        | Rvalue::CriticalSection { .. }
        | Rvalue::Pin { .. }
        | Rvalue::Relocate { .. }
        | Rvalue::MemCopy { .. }
        | Rvalue::DropRange { .. }
        | Rvalue::ColumnAlloc { .. }
        | Rvalue::IndexSet { .. }
        | Rvalue::IndexAddr { .. }
        | Rvalue::ColumnPush { .. }
        | Rvalue::EnvAddr { .. }
        | Rvalue::ParallelFor { .. }
        | Rvalue::ParallelSlot { .. }
        | Rvalue::CancelPoll { .. } => true,
    }
}

fn predecessors(body: &MirBody) -> HashMap<BlockId, Vec<BlockId>> {
    let mut preds: HashMap<BlockId, Vec<BlockId>> = HashMap::new();
    for (b, block) in body.blocks.iter().enumerate() {
        for s in cfg::successors(block) {
            preds.entry(s).or_default().push(b as BlockId);
        }
    }
    preds
}

/// Iterative dominator sets (`dom(entry) = {entry}`).
#[allow(clippy::needless_range_loop)]
fn dominators(
    body: &MirBody,
    preds: &HashMap<BlockId, Vec<BlockId>>,
    n: usize,
) -> Vec<HashSet<BlockId>> {
    let entry = body.entry as usize;
    let all: HashSet<BlockId> = (0..n as BlockId).collect();
    let mut dom: Vec<HashSet<BlockId>> = vec![all.clone(); n];
    dom[entry] = HashSet::from([body.entry]);
    let mut changed = true;
    while changed {
        changed = false;
        for b in 0..n {
            if b == entry {
                continue;
            }
            let ps = preds.get(&(b as BlockId)).cloned().unwrap_or_default();
            let mut new: Option<HashSet<BlockId>> = None;
            for p in ps {
                let pd = &dom[p as usize];
                new = Some(match new {
                    None => pd.clone(),
                    Some(cur) => cur.intersection(pd).copied().collect(),
                });
            }
            let mut new = new.unwrap_or_default();
            new.insert(b as BlockId);
            if new != dom[b] {
                dom[b] = new;
                changed = true;
            }
        }
    }
    dom
}

/// All nodes of the natural loop of back edge `end -> header`.
fn natural_loop(
    preds: &HashMap<BlockId, Vec<BlockId>>,
    end: BlockId,
    header: BlockId,
) -> HashSet<BlockId> {
    let mut set = HashSet::from([header]);
    let mut stack = vec![end];
    while let Some(node) = stack.pop() {
        if set.insert(node) {
            if let Some(ps) = preds.get(&node) {
                for p in ps {
                    if *p != header {
                        stack.push(*p);
                    }
                }
            }
        }
    }
    set
}

/// Recognizes the loop's legal recurrences: induction variables and reduction
/// accumulators.
///
/// The lowering puts the arithmetic in a fresh temporary and copies it back
/// (`%12 = Add(%3, 1); %3 = %12`), so a self-update is never a single
/// `Assign(local, Binary(..))`; both shapes are recognized. A local is an
/// induction variable when it appears in the operands of its own `Add`/`Sub`
/// and every other operand is loop-invariant (a constant or an unassigned
/// local). When the other operand varies, the shape is a reduction
/// (`acc = acc + x`) if the operator is one the vectorizer reduces and the step
/// does not depend on the accumulator (A34-06: induction detection used to never
/// fire on real MIR, and every other recurrence passed as vectorizable).
fn recurrences(body: &MirBody, blocks: &[BlockId]) -> (Vec<InductionVar>, Vec<LocalId>) {
    let assigned = assigned_locals(body, blocks);
    let bin = binary_defs(body, blocks);
    let mut induction: HashSet<LocalId> = HashSet::new();
    let mut reductions: HashSet<LocalId> = HashSet::new();

    let mut classify = |dst: LocalId, op: ast::BinOp, ops: &[LocalId], has_step: bool| {
        if !ops.contains(&dst) {
            return;
        }
        // `x = x + x` has no step operand; require at least one operand that is
        // not the accumulator itself (a constant counts).
        if !has_step {
            return;
        }
        let others: Vec<LocalId> = ops.iter().copied().filter(|o| *o != dst).collect();
        let invariant_step = others.iter().all(|o| !assigned.contains(o));
        if matches!(op, ast::BinOp::Add | ast::BinOp::Sub) && invariant_step {
            induction.insert(dst);
        } else if matches!(
            op,
            ast::BinOp::Add
                | ast::BinOp::Sub
                | ast::BinOp::Mul
                | ast::BinOp::BitAnd
                | ast::BinOp::BitOr
                | ast::BinOp::BitXor
        ) && others.iter().all(|o| !depends_on(&bin, *o, dst))
        {
            reductions.insert(dst);
        }
    };

    for &b in blocks {
        for stmt in &body.blocks[b as usize].stmts {
            match stmt {
                Stmt::Assign(dst, Rvalue::Binary(..)) => {
                    if let Some((op, ops, has_step)) = bin.get(dst) {
                        classify(*dst, *op, ops, *has_step);
                    }
                }
                // The lowering's `%dst = %tmp` where `%tmp` holds the arithmetic.
                Stmt::Assign(dst, Rvalue::Use(Operand::Copy(src))) => {
                    if let Some((op, ops, has_step)) = bin.get(src) {
                        classify(*dst, *op, ops, *has_step);
                    }
                }
                _ => {}
            }
        }
    }
    induction.retain(|local| {
        // An induction variable must actually be read (it drives the index).
        blocks.iter().any(|b| {
            body.blocks[*b as usize].stmts.iter().any(|stmt| {
                mir::walk::stmt_operands(stmt)
                    .iter()
                    .any(|op| matches!(op, Operand::Copy(l) | Operand::Move(l) if l == local))
            })
        })
    });
    let mut induction: Vec<InductionVar> = induction
        .into_iter()
        .map(|local| InductionVar { local })
        .collect();
    induction.sort_by_key(|i| i.local);
    let induction_locals = induction_set(&induction);
    let mut reductions: Vec<LocalId> = reductions.difference(&induction_locals).copied().collect();
    reductions.sort_unstable();
    (induction, reductions)
}

fn induction_set(induction: &[InductionVar]) -> HashSet<LocalId> {
    induction.iter().map(|i| i.local).collect()
}

/// The binary operations directly present in the loop (`%tmp = op(a, b)`): the
/// operator, the operand locals, and whether some operand is not the
/// destination itself (a constant counts as a step).
fn binary_defs(
    body: &MirBody,
    blocks: &[BlockId],
) -> HashMap<LocalId, (ast::BinOp, Vec<LocalId>, bool)> {
    let mut out = HashMap::new();
    for &b in blocks {
        for stmt in &body.blocks[b as usize].stmts {
            if let Stmt::Assign(dst, Rvalue::Binary(op, a, b)) = stmt {
                let is_self = |operand: &Operand| matches!(operand, Operand::Copy(l) | Operand::Move(l) if l == dst);
                let has_step = !(is_self(a) && is_self(b));
                out.insert(*dst, (*op, operand_locals([a, b]), has_step));
            }
        }
    }
    out
}

/// Whether `local`'s value is derived from `target` through the loop's binaries.
fn depends_on(
    bin: &HashMap<LocalId, (ast::BinOp, Vec<LocalId>, bool)>,
    local: LocalId,
    target: LocalId,
) -> bool {
    if local == target {
        return true;
    }
    let mut seen: HashSet<LocalId> = HashSet::new();
    let mut stack = vec![local];
    while let Some(current) = stack.pop() {
        if !seen.insert(current) {
            continue;
        }
        if let Some((_, ops, _)) = bin.get(&current) {
            if ops.contains(&target) {
                return true;
            }
            stack.extend(ops.iter().copied());
        }
    }
    false
}

fn operand_locals(ops: [&Operand; 2]) -> Vec<LocalId> {
    let mut out = Vec::new();
    for op in ops {
        if let Operand::Copy(l) | Operand::Move(l) = op {
            out.push(*l);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use mir::{BasicBlock, LocalDecl, MirBody, Operand, Rvalue, Stmt, Terminator};
    use resolve::DefId;

    fn body(blocks: Vec<BasicBlock>) -> MirBody {
        MirBody {
            return_access: None,
            async_task: None,
            read_spans: Default::default(),
            owner: DefId(1),
            key: mir::body_key("test", 0),
            name: "f".to_string(),
            closure: None,
            capture_tys: Vec::new(),
            has_env: false,
            ret: ty::TyId(0),
            arg_count: 0,
            locals: vec![LocalDecl {
                id: 0,
                name: symbol::sym("i"),
                ty: ty::TyId(0),
                access: hir::HirAccess::Owned,
                storage: None,
                span: span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0)),
                align: None,
                parallel: None,
                scope: u32::MAX,
            }],
            access: Vec::new(),
            blocks,
            entry: 0,
        }
    }

    fn block(term: Terminator) -> BasicBlock {
        BasicBlock {
            stmts: Vec::new(),
            term,
        }
    }

    #[test]
    fn detects_a_simple_loop() {
        let cond = Operand::Copy(0);
        let m = body(vec![
            block(Terminator::Goto(1)),
            block(Terminator::Branch {
                cond,
                then_block: 2,
                else_block: 4,
            }),
            block(Terminator::Goto(3)),
            block(Terminator::Goto(1)),
            block(Terminator::Return(None)),
        ]);
        let loops = analyze_body(&m);
        assert_eq!(loops.len(), 1);
        assert_eq!(loops[0].header, 1);
        assert_eq!(loops[0].body, vec![1, 2, 3]);
        assert_eq!(loops[0].exits, vec![1]);
        assert_eq!(loops[0].preheader, Some(0));
    }

    #[test]
    fn no_loop_for_straight_line() {
        let m = body(vec![
            block(Terminator::Goto(1)),
            block(Terminator::Return(None)),
        ]);
        assert!(analyze_body(&m).is_empty());
    }

    #[test]
    fn pure_loop_is_vectorizable_but_a_store_is_not() {
        let cond = Operand::Copy(0);
        let mut m = body(vec![
            block(Terminator::Goto(1)),
            block(Terminator::Branch {
                cond,
                then_block: 2,
                else_block: 4,
            }),
            block(Terminator::Goto(3)),
            block(Terminator::Goto(1)),
            block(Terminator::Return(None)),
        ]);
        let lp = analyze_body(&m).remove(0);
        assert_eq!(vectorize_legal(&m, &lp), Verdict::Vectorize);
        // A store in the loop body blocks vectorization.
        m.blocks[2].stmts.push(Stmt::RegionEnter);
        assert_eq!(vectorize_legal(&m, &lp), Verdict::Skip);
    }

    #[test]
    fn detects_induction_variable() {
        let cond = Operand::Copy(0);
        let mut m = body(vec![
            block(Terminator::Goto(1)),
            block(Terminator::Branch {
                cond,
                then_block: 2,
                else_block: 4,
            }),
            block(Terminator::Goto(3)),
            block(Terminator::Goto(1)),
            block(Terminator::Return(None)),
        ]);
        m.blocks[2].stmts.push(Stmt::Assign(
            0,
            Rvalue::Binary(
                ast::BinOp::Add,
                Operand::Copy(0),
                Operand::Const(hir::Const::Int(1), ty::TyId(0)),
            ),
        ));
        let lp = analyze_body(&m);
        assert_eq!(lp[0].induction, vec![InductionVar { local: 0 }]);
    }

    /// A34-06: the lowering writes the step into a temporary and copies it back,
    /// so the direct `Assign(local, Binary(..))` shape never occurs in real MIR.
    #[test]
    fn detects_the_lowered_induction_shape() {
        let cond = Operand::Copy(0);
        let mut m = body(vec![
            block(Terminator::Goto(1)),
            block(Terminator::Branch {
                cond,
                then_block: 2,
                else_block: 4,
            }),
            block(Terminator::Goto(3)),
            block(Terminator::Goto(1)),
            block(Terminator::Return(None)),
        ]);
        // `%1 = Add(%0, 1); %0 = %1`, as `--emit-mir` shows for `i = i + 1`.
        m.blocks[2].stmts.push(Stmt::Assign(
            1,
            Rvalue::Binary(
                ast::BinOp::Add,
                Operand::Copy(0),
                Operand::Const(hir::Const::Int(1), ty::TyId(0)),
            ),
        ));
        m.blocks[2]
            .stmts
            .push(Stmt::Assign(0, Rvalue::Use(Operand::Copy(1))));
        let lp = analyze_body(&m);
        assert_eq!(lp[0].induction, vec![InductionVar { local: 0 }]);
        assert_eq!(vectorize_legal(&m, &lp[0]), Verdict::Vectorize);
    }

    /// A recurrence whose step depends on the accumulator itself is not a
    /// reduction the vectorizer recognizes, so it is not proven independent.
    #[test]
    fn a_recurrence_whose_step_depends_on_the_accumulator_is_skipped() {
        let cond = Operand::Copy(0);
        let mut m = body(vec![
            block(Terminator::Goto(1)),
            block(Terminator::Branch {
                cond,
                then_block: 2,
                else_block: 4,
            }),
            block(Terminator::Goto(3)),
            block(Terminator::Goto(1)),
            block(Terminator::Return(None)),
        ]);
        // `%2 = Add(%0, %0); %1 = Add(%0, %2); %0 = %1` — the step depends on
        // the accumulator, so neither an induction variable nor a reduction.
        m.blocks[2].stmts.push(Stmt::Assign(
            2,
            Rvalue::Binary(ast::BinOp::Add, Operand::Copy(0), Operand::Copy(0)),
        ));
        m.blocks[2].stmts.push(Stmt::Assign(
            1,
            Rvalue::Binary(ast::BinOp::Add, Operand::Copy(0), Operand::Copy(2)),
        ));
        m.blocks[2]
            .stmts
            .push(Stmt::Assign(0, Rvalue::Use(Operand::Copy(1))));
        let lp = analyze_body(&m);
        assert!(lp[0].induction.is_empty(), "{:?}", lp[0].induction);
        assert!(lp[0].reductions.is_empty(), "{:?}", lp[0].reductions);
        assert_eq!(vectorize_legal(&m, &lp[0]), Verdict::Skip);
    }

    /// A34-15: recognizing a reduction is not a proof that reassociation
    /// preserves strict FP order or checked-integer traps.
    #[test]
    fn a_reduction_without_typed_order_and_trap_proof_is_skipped() {
        let cond = Operand::Copy(0);
        let mut m = body(vec![
            block(Terminator::Goto(1)),
            block(Terminator::Branch {
                cond,
                then_block: 2,
                else_block: 4,
            }),
            block(Terminator::Goto(3)),
            block(Terminator::Goto(1)),
            block(Terminator::Return(None)),
        ]);
        // `%3 = Index(..)` (a loop-varying step), `%2 = Add(%1, %3); %1 = %2`.
        m.blocks[2].stmts.push(Stmt::Assign(
            3,
            Rvalue::Index(Operand::Copy(0), Operand::Copy(0), ty::TyId(0)),
        ));
        m.blocks[2].stmts.push(Stmt::Assign(
            2,
            Rvalue::Binary(ast::BinOp::Add, Operand::Copy(1), Operand::Copy(3)),
        ));
        m.blocks[2]
            .stmts
            .push(Stmt::Assign(1, Rvalue::Use(Operand::Copy(2))));
        let owner = m.owner;
        let mut mir = Mir {
            bodies: vec![m],
            destructor_glue: Default::default(),
            generation: 0,
            instance_names: Default::default(),
        };
        for op in [
            ast::BinOp::Add,
            ast::BinOp::Sub,
            ast::BinOp::Mul,
            ast::BinOp::BitAnd,
            ast::BinOp::BitOr,
            ast::BinOp::BitXor,
        ] {
            for lowered in [false, true] {
                let candidate = &mut mir.bodies[0];
                candidate.blocks[2].stmts[1] = Stmt::Assign(
                    if lowered { 2 } else { 1 },
                    Rvalue::Binary(op, Operand::Copy(1), Operand::Copy(3)),
                );
                candidate.blocks[2].stmts.truncate(2);
                if lowered {
                    candidate.blocks[2]
                        .stmts
                        .push(Stmt::Assign(1, Rvalue::Use(Operand::Copy(2))));
                }
                let lp = analyze_body(candidate);
                assert_eq!(lp[0].reductions, vec![1], "{op:?}, lowered={lowered}");
                assert_eq!(vectorize_legal(candidate, &lp[0]), Verdict::Skip);
                assert_eq!(gating(&mir).get(&(owner, 3)), Some(&false));
            }
        }
    }

    #[test]
    fn indexed_store_scatter_and_atomics_are_effects() {
        let index_set = Rvalue::IndexSet {
            base: Operand::Copy(0),
            index: Operand::Copy(0),
            value: Operand::Copy(0),
            unchecked: false,
        };
        let scatter = Rvalue::Scatter {
            slice: Operand::Copy(0),
            indices: Operand::Copy(0),
            values: Operand::Copy(0),
            ty: ty::TyId(0),
        };
        let address = Rvalue::AddressOf(Operand::Copy(0));
        let simd_store = Rvalue::SimdStore {
            slice: Operand::Copy(0),
            index: Operand::Copy(0),
            value: Operand::Copy(0),
            ty: ty::TyId(0),
        };
        assert!(rvalue_is_effect(&index_set), "index_set writes memory");
        assert!(rvalue_is_effect(&scatter), "scatter writes memory");
        assert!(rvalue_is_effect(&address), "an address can escape");
        assert!(rvalue_is_effect(&simd_store), "simd_store writes memory");
        // A read is not an effect.
        let index = Rvalue::Index(Operand::Copy(0), Operand::Copy(0), ty::TyId(0));
        assert!(!rvalue_is_effect(&index));
    }

    #[test]
    fn a_loop_with_a_store_is_not_vectorized() {
        let cond = Operand::Copy(0);
        let mut m = body(vec![
            block(Terminator::Goto(1)),
            block(Terminator::Branch {
                cond,
                then_block: 2,
                else_block: 4,
            }),
            block(Terminator::Goto(3)),
            block(Terminator::Goto(1)),
            block(Terminator::Return(None)),
        ]);
        m.blocks[2].stmts.push(Stmt::Assign(
            1,
            Rvalue::IndexSet {
                base: Operand::Copy(0),
                index: Operand::Copy(0),
                value: Operand::Copy(0),
                unchecked: false,
            },
        ));
        let lp = analyze_body(&m);
        assert_eq!(vectorize_legal(&m, &lp[0]), Verdict::Skip);
    }

    fn body_with_owner(owner: DefId) -> MirBody {
        let mut m = body(vec![
            block(Terminator::Goto(1)),
            block(Terminator::Branch {
                cond: Operand::Copy(0),
                then_block: 2,
                else_block: 4,
            }),
            block(Terminator::Goto(3)),
            block(Terminator::Goto(1)),
            block(Terminator::Return(None)),
        ]);
        m.owner = owner;
        m
    }

    /// CR-analyses-04: two monomorphized instances of one owner are two bodies.
    /// The map cannot separate them, so the entry must be the conjunction of
    /// their verdicts; a `find` by owner used to apply instance A's verdict to
    /// instance B.
    #[test]
    fn gating_pairs_each_body_with_its_own_loops() {
        let owner = DefId(7);
        let pure = body_with_owner(owner);
        let mut dirty = body_with_owner(owner);
        dirty.blocks[2].stmts.push(Stmt::Assign(
            1,
            Rvalue::IndexSet {
                base: Operand::Copy(0),
                index: Operand::Copy(0),
                value: Operand::Copy(0),
                unchecked: false,
            },
        ));
        assert_eq!(
            vectorize_legal(&pure, &analyze_body(&pure)[0]),
            Verdict::Vectorize
        );
        assert_eq!(
            vectorize_legal(&dirty, &analyze_body(&dirty)[0]),
            Verdict::Skip
        );
        let mir = Mir {
            bodies: vec![pure, dirty],
            destructor_glue: Default::default(),
            generation: 0,
            instance_names: Default::default(),
        };
        let gating = gating(&mir);
        assert_eq!(gating.len(), 1, "{gating:?}");
        // The latch of both bodies is bb3; the dirty instance must disable it.
        assert_eq!(gating.get(&(owner, 3)).copied(), Some(false));
    }
}

#[path = "mir_loop_dynamic.rs"]
pub mod dynamic;
#[path = "mir_loop_memory.rs"]
pub mod memory;
