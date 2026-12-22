//! Flow-sensitive root sets for slice views (Phase 54 rev 9, condition 3).
//!
//! A view local maps to the set of locals whose storage it may denote (its
//! *roots*) and to the least permission among them. The analysis is a
//! "may" dataflow: a join unions the root sets and takes the minimum
//! permission. Ancestor/descendant paths joined for one root widen to a sticky
//! whole-root summary, bounding recursive projections. It is separate from the
//! class-handle union-find (`HandleGroups`), because roots depend on the program point.
//!
//! This module computes the states only. `mir_access` consults them when it
//! decides whether a write through one root conflicts with a live view.
//!
//! A *copy* is derived from its source, never a new root (Phase 54 rev 9,
//! condition 3). MIR lowers every consumed local as `Operand::Move`, including a
//! copy of a `Copy` type (the ownership analysis is the authority on that
//! distinction); the caller passes `copies`, the locals whose type is `Copyable`,
//! so the transfer can tell a copy from an ownership transfer.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use hir::HirAccess;
use mir::data::{BlockId, LocalId, MirBody, Operand, Rvalue, Stmt, Terminator};
use resolve::DefId;

use crate::cfg;

/// The permission a view carries. `Read` is the bottom of the order, so the
/// minimum of two permissions is `Read` whenever either side is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Perm {
    /// A `read` binding: the view may not be written through.
    Read,
    /// An owned value, writable through its own binding. It conflicts like a read:
    /// a copy of an owned value does not write the owner.
    Own,
    /// A `write` binding.
    Write,
}

/// A root: a local, and the field path from it (empty for the local itself). A
/// field of a view's base is a root with a longer path (Phase 54 rev 10).
pub type Root = (LocalId, Vec<DefId>);

/// The roots of one view local at one program point.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Roots {
    /// Actual consuming await provenance, distinct from symbolic parameter metadata.
    pub task_result: bool,
    /// Compiler structured-task scope depth; zero denotes an ordinary value.
    pub async_scope: usize,
    /// Pending task captures: permissions are held per external root, separate
    /// from authority to write through this value (`perm`).
    pub loans: BTreeMap<Root, Perm>,
    /// External roots carried by the logical result after consuming the task.
    pub after_await: BTreeMap<Root, Perm>,
    /// The locals whose storage this value's storage may be (its own roots): what a write
    /// through the value conflicts with (Phase 54 rev 9, condition 7 (a)).
    pub own: BTreeSet<Root>,
    /// The roots this value carries: the owners its views depend on (what a read or a view
    /// of it conflicts with). Equal to `own` until the constructors split them (stage 2).
    pub set: BTreeSet<Root>,
    /// Whole-root subtree summaries. Further projections must not narrow these roots.
    pub broad: BTreeSet<LocalId>,
    /// A root the analysis could not resolve (a procedence the transfer does
    /// not model). Conservative: it conflicts with any write.
    pub unknown: bool,
    /// The least permission among the roots (a store needs `Write`).
    pub perm: Perm,
}

impl Roots {
    /// The roots of an access to `local`'s field `path` (empty path: the whole local).
    pub fn at(local: LocalId, path: Vec<DefId>) -> Self {
        let set = BTreeSet::from([(local, path)]);
        Roots {
            task_result: false,
            async_scope: 0,
            loans: Default::default(),
            after_await: Default::default(),
            own: set.clone(),
            set,
            broad: BTreeSet::new(),
            unknown: false,
            perm: Perm::Own,
        }
    }

    /// The roots of a value that views nothing (a constant operand).
    pub fn constant() -> Self {
        Roots {
            task_result: false,
            async_scope: 0,
            loans: Default::default(),
            after_await: Default::default(),
            own: BTreeSet::new(),
            set: BTreeSet::new(),
            broad: BTreeSet::new(),
            unknown: false,
            perm: Perm::Read,
        }
    }

    pub fn owner(local: LocalId, perm: Perm) -> Self {
        Roots {
            task_result: false,
            async_scope: 0,
            loans: Default::default(),
            after_await: Default::default(),
            own: BTreeSet::from([(local, Vec::new())]).clone(),
            set: BTreeSet::from([(local, Vec::new())]),
            broad: BTreeSet::new(),
            unknown: false,
            perm,
        }
    }

    fn join(&self, other: &Roots) -> Roots {
        let mut set: BTreeSet<Root> = self.set.union(&other.set).cloned().collect();
        let mut broad: BTreeSet<LocalId> = self.broad.union(&other.broad).copied().collect();
        // Paths are lexicographically ordered: an ancestor immediately precedes
        // one of its descendants. Widen the entire root, and keep that fact sticky.
        let mut previous: Option<&Root> = None;
        for root in &set {
            if let Some((local, path)) = previous {
                if *local == root.0 && root.1.starts_with(path) {
                    broad.insert(*local);
                }
            }
            previous = Some(root);
        }
        set.retain(|(local, _)| !broad.contains(local));
        set.extend(broad.iter().map(|local| (*local, Vec::new())));
        let merge = |a: &BTreeMap<Root, Perm>, b: &BTreeMap<Root, Perm>| {
            let mut merged = BTreeMap::new();
            for ((local, path), permission) in a.iter().chain(b) {
                let key = (
                    *local,
                    if broad.contains(local) {
                        Vec::new()
                    } else {
                        path.clone()
                    },
                );
                merged
                    .entry(key)
                    .and_modify(|p: &mut Perm| *p = (*p).max(*permission))
                    .or_insert(*permission);
            }
            merged
        };
        Roots {
            task_result: self.task_result || other.task_result,
            async_scope: self.async_scope.min(other.async_scope),
            loans: merge(&self.loans, &other.loans),
            after_await: merge(&self.after_await, &other.after_await),
            own: set.clone(),
            set,
            broad,
            unknown: self.unknown || other.unknown,
            perm: self.perm.min(other.perm),
        }
    }

    fn project(&self, path: &[DefId]) -> Roots {
        let set: BTreeSet<Root> = self
            .set
            .iter()
            .map(|(local, base_path)| {
                let mut full = base_path.clone();
                if !self.broad.contains(local)
                    && !self.loans.contains_key(&(*local, base_path.clone()))
                {
                    full.extend_from_slice(path);
                }
                (*local, full)
            })
            .collect();
        Roots {
            own: set.clone(),
            set,
            ..self.clone()
        }
    }
}

/// One assignment of a local, with the roots of the assigned local right after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewDef {
    pub block: BlockId,
    pub index: usize,
    pub local: LocalId,
    pub roots: Roots,
    /// The assignment binds a `read`/`write` access (`AccessRef`), which the
    /// access collector already records as a declaration.
    pub is_access: bool,
    /// The assignment builds an aggregate (an array, struct or tuple). The aggregate's own
    /// writes go through its elements, which carry the roots; the aggregate is a read of them.
    pub is_aggregate: bool,
}

/// A store through a local (`base[i] = v`, `base.f = v`), with the roots of the
/// stored-through local just before the store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewStore {
    pub block: BlockId,
    pub index: usize,
    pub local: LocalId,
    pub roots: Roots,
}

/// The root state of every view local at one point.
pub type State = HashMap<LocalId, Roots>;

/// For each callee with a body: the parameters its result may derive from, each
/// with the declared permission of that parameter.
#[derive(Clone, Default)]
pub struct CallSigs {
    pub pushes: HashSet<String>,
    pub functions: HashMap<DefId, Vec<(usize, Perm)>>,
    pub closures: HashMap<u32, (Vec<(usize, Perm)>, bool)>,
    pub tasks: HashMap<String, TaskSig>,
    pub task_closures: HashMap<u32, TaskSig>,
    pub task_types: HashSet<ty::TyId>,
    pub task_outputs: HashMap<ty::TyId, Perm>,
    pub direct_tasks: HashSet<ty::TyId>,
    /// Borrowed logical outputs of concrete ordinary callables, never DefId unions.
    pub borrowed: HashMap<String, BorrowSig>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BorrowSig {
    pub params: BTreeMap<(usize, Vec<DefId>), Perm>,
    /// Sticky whole-parameter widening for recursive/overlapping result projections.
    pub broad_params: BTreeSet<usize>,
    /// These indices denote the consumed task's external result, not its handle.
    pub awaited: BTreeSet<usize>,
}

impl BorrowSig {
    pub(crate) fn add_param(&mut self, index: usize, path: Vec<DefId>, mode: Perm, broad: bool) {
        let overlaps = self.params.keys().any(|(old_index, old_path)| {
            *old_index == index
                && *old_path != path
                && (old_path.starts_with(&path) || path.starts_with(old_path))
        });
        if broad || self.broad_params.contains(&index) || overlaps {
            let mode = self
                .params
                .iter()
                .filter(|((old_index, _), _)| *old_index == index)
                .map(|(_, old)| *old)
                .fold(mode, Perm::max);
            self.params.retain(|(old_index, _), _| *old_index != index);
            self.params.insert((index, Vec::new()), mode);
            self.broad_params.insert(index);
        } else {
            self.params
                .entry((index, path))
                .and_modify(|old| *old = (*old).max(mode))
                .or_insert(mode);
        }
    }
}

/// Per-concrete returned-task captures, inferred through ordinary factories.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskSig {
    pub params: BTreeMap<usize, Perm>,
    pub captures: BTreeMap<usize, Perm>,
    pub result_params: BTreeMap<usize, Perm>,
    pub result_captures: BTreeMap<usize, Perm>,
    pub forwarded_params: BTreeSet<usize>,
}

impl CallSigs {
    #[cfg(test)]
    fn new() -> Self {
        Self::default()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ValueKind {
    Independent,
    ManagedHandle,
}

/// The analysis result: the state on entry to each reachable block.
pub struct ViewRoots<'s> {
    entry: Vec<Option<State>>,
    perms: HashMap<LocalId, Perm>,
    /// The state after the statements of each returning block.
    exits: Vec<Option<State>>,
    params: HashSet<LocalId>,
    views: HashSet<LocalId>,
    sigs: &'s CallSigs,
    /// The roots of each capture of this body's closure environment (empty when unknown).
    env: Vec<Roots>,
    /// The locals whose type is `Copyable`: MIR lowers their copy as a `Move`, so the
    /// transfer must not read that `Move` as an ownership transfer (condition 3).
    copies: HashSet<LocalId>,
    /// Deterministic owners without borrowed components (including library owners):
    /// a factory result is its own root, not a loan of its capacity/allocator arguments.
    owners: HashSet<LocalId>,
    /// Independent copied values and owned managed handle slots. Carried roots remain loans.
    values: HashMap<LocalId, ValueKind>,
}

impl ViewRoots<'_> {
    /// Every assignment in a reachable block, with the roots of the assigned local
    /// right after it. The roots are derived by replaying the transfer from the
    /// block entry state, so they are the same states the fixed point computed.
    pub fn defs(&self, body: &MirBody) -> Vec<ViewDef> {
        self.replay::<true, false>(body).0
    }
    pub(crate) fn defs_and_stores(&self, body: &MirBody) -> (Vec<ViewDef>, Vec<ViewStore>) {
        self.replay::<true, true>(body)
    }
    fn replay<const DEFS: bool, const STORES: bool>(
        &self,
        body: &MirBody,
    ) -> (Vec<ViewDef>, Vec<ViewStore>) {
        let mut stores = Vec::new();
        let mut out = Vec::new();
        for (b, block) in body.blocks.iter().enumerate() {
            diag::cancel::checkpoint();
            let Some(entry) = self.entry_of(b as BlockId) else {
                continue;
            };
            let mut state = entry.clone();
            for (i, stmt) in block.stmts.iter().enumerate() {
                diag::cancel::checkpoint();
                if STORES {
                    let target = match stmt {
                        Stmt::Assign(_, Rvalue::IndexSet { base, .. }) => operand_local(base),
                        Stmt::StoreField { base, .. } | Stmt::StoreTupleField { base, .. } => {
                            Some(*base)
                        }
                        _ => None,
                    };
                    if let Some(local) = target {
                        stores.push(ViewStore {
                            block: b as BlockId,
                            index: i,
                            local,
                            roots: {
                                let r = roots_of(&state, local, &self.perms);
                                Roots {
                                    set: r.own.clone(),
                                    ..r
                                }
                            },
                        });
                    }
                }
                transfer(
                    body,
                    stmt,
                    &mut state,
                    &self.perms,
                    &self.params,
                    &self.views,
                    self.sigs,
                    &self.env,
                    &self.copies,
                    &self.owners,
                    &self.values,
                );
                if !DEFS {
                    continue;
                }
                if let Stmt::Assign(dst, rvalue) = stmt {
                    if let Rvalue::Call { name, args, .. } = rvalue {
                        if self.sigs.pushes.contains(name) {
                            if let Some(local) = operand_local(&args[0]) {
                                out.push(ViewDef {
                                    block: b as BlockId,
                                    index: i,
                                    local,
                                    roots: roots_of(&state, local, &self.perms),
                                    is_access: false,
                                    is_aggregate: true,
                                });
                            }
                        }
                    }
                    out.push(ViewDef {
                        block: b as BlockId,
                        index: i,
                        local: *dst,
                        roots: roots_of(&state, *dst, &self.perms),
                        is_access: matches!(rvalue, Rvalue::AccessRef { .. }),
                        is_aggregate: matches!(
                            rvalue,
                            Rvalue::ArrayCtor { .. }
                                | Rvalue::StructCtor { .. }
                                | Rvalue::TupleCtor { .. }
                                | Rvalue::ClosureCtor { .. }
                        ),
                    });
                } else if matches!(stmt, Stmt::AsyncSpawn(_)) {
                    if let Some((&scope, roots)) = state
                        .iter()
                        .filter(|(_, roots)| roots.async_scope > 0)
                        .max_by_key(|(_, roots)| roots.async_scope)
                    {
                        out.push(ViewDef {
                            block: b as BlockId,
                            index: i,
                            local: scope,
                            roots: roots.clone(),
                            is_access: false,
                            is_aggregate: true,
                        });
                    }
                }
            }
        }
        (out, stores)
    }

    /// The roots of each returned local, at its return point (the state after the block's
    /// statements). Used to refuse a view of a local that escapes the function (E5410).
    pub fn returns(&self, body: &MirBody) -> Vec<((BlockId, u32), LocalId, Roots)> {
        let mut out = Vec::new();
        for (b, block) in body.blocks.iter().enumerate() {
            diag::cancel::checkpoint();

            let Terminator::Return(op) = &block.term else {
                continue;
            };
            let Some(state) = self.exits[b].as_ref() else {
                continue;
            };
            let Some(returned) = op.as_ref().and_then(operand_local) else {
                continue;
            };
            out.push((
                (b as BlockId, block.stmts.len() as u32),
                returned,
                roots_of(state, returned, &self.perms),
            ));
        }
        out
    }

    /// Every store through a local in a reachable block, with the local's roots
    /// before the store.
    pub fn stores(&self, body: &MirBody) -> Vec<ViewStore> {
        self.replay::<false, true>(body).1
    }

    /// The root state just before statement `index` of `block`: the entry state, replayed.
    pub fn state_before(&self, body: &MirBody, block: BlockId, index: usize) -> State {
        let Some(entry) = self.entry_of(block) else {
            return State::new();
        };
        let mut state = entry.clone();
        for stmt in body.blocks[block as usize].stmts.iter().take(index) {
            diag::cancel::checkpoint();
            transfer(
                body,
                stmt,
                &mut state,
                &self.perms,
                &self.params,
                &self.views,
                self.sigs,
                &self.env,
                &self.copies,
                &self.owners,
                &self.values,
            );
        }
        state
    }

    /// Calls `visit(index, state)` with the root state just before each statement of
    /// `block`, replaying the block once (CR-ty-11: `state_before` per statement is
    /// quadratic in the block length). Does nothing for an unreachable block.
    pub fn for_each_state_before(
        &self,
        body: &MirBody,
        block: BlockId,
        mut visit: impl FnMut(usize, &State),
    ) {
        let Some(entry) = self.entry_of(block) else {
            return;
        };
        let mut state = entry.clone();
        for (index, stmt) in body.blocks[block as usize].stmts.iter().enumerate() {
            diag::cancel::checkpoint();
            visit(index, &state);
            transfer(
                body,
                stmt,
                &mut state,
                &self.perms,
                &self.params,
                &self.views,
                self.sigs,
                &self.env,
                &self.copies,
                &self.owners,
                &self.values,
            );
        }
    }

    /// The state on entry to `block`, if the block is reachable.
    pub fn entry_of(&self, block: BlockId) -> Option<&State> {
        self.entry.get(block as usize).and_then(|s| s.as_ref())
    }

    /// The state at the end of each block that returns, merged by join. Used by
    /// the unit tests and the dump; `mir_access` queries `entry_of` per point.
    pub fn exit_state(&self) -> State {
        let mut merged: Option<State> = None;
        for exit in self.exits.iter().flatten() {
            merged = Some(match merged {
                None => exit.clone(),
                Some(acc) => join_states(&acc, exit, &self.perms),
            });
        }
        merged.unwrap_or_default()
    }
}

/// The permission a local's own binding grants: `write` grants `Write`; an
/// owned or `read` binding grants `Read`.
pub fn perm_of_access(access: HirAccess) -> Perm {
    match access {
        HirAccess::Read => Perm::Read,
        HirAccess::Write => Perm::Write,
        HirAccess::Owned | HirAccess::Move => Perm::Own,
    }
}

/// The permission of a `read`/`write` binding over a base with `base` permission.
/// A `write` binding over an owned (`Own`) base is a write view: `Own` means
/// "writable through its own binding", not "read-only". `Own` is only the
/// permission of an owned *value* (a copy of which conflicts as a read), so the
/// ordinary `min` would wrongly demote a `write` reborrow of an owned local.
pub(crate) fn borrow_perm(base: Perm, requested: Perm) -> Perm {
    match requested {
        Perm::Read => Perm::Read,
        Perm::Write if base == Perm::Read => Perm::Read,
        Perm::Write => Perm::Write,
        Perm::Own => base.min(Perm::Own),
    }
}

fn join_states(a: &State, b: &State, perms: &HashMap<LocalId, Perm>) -> State {
    // A missing local denotes its own storage. Visit the union of the
    // sparse maps once, without constructing default roots on common keys.
    let mut out = State::with_capacity(a.len().max(b.len()));
    let owner = |local| Roots::owner(local, perms.get(&local).copied().unwrap_or(Perm::Own));
    for (&local, left) in a {
        if !perms.contains_key(&local) {
            continue;
        }
        let roots = match b.get(&local) {
            Some(right) => left.join(right),
            None => left.join(&owner(local)),
        };
        out.insert(local, roots);
    }
    for (&local, right) in b {
        if !a.contains_key(&local) && perms.contains_key(&local) {
            out.insert(local, owner(local).join(right));
        }
    }
    out
}

fn operand_local(op: &Operand) -> Option<LocalId> {
    match op {
        Operand::Copy(local) | Operand::Move(local) => Some(*local),
        Operand::Const(..) => None,
    }
}

/// The roots of an operand at a point: a tracked view's roots, or the owner
/// default for a local that is not tracked (its own storage).
fn roots_of(state: &State, local: LocalId, perms: &HashMap<LocalId, Perm>) -> Roots {
    state
        .get(&local)
        .cloned()
        .unwrap_or_else(|| Roots::owner(local, perms.get(&local).copied().unwrap_or(Perm::Own)))
}

#[allow(clippy::too_many_arguments)]
fn transfer(
    body: &MirBody,
    stmt: &Stmt,
    state: &mut State,
    perms: &HashMap<LocalId, Perm>,
    params: &HashSet<LocalId>,
    views: &HashSet<LocalId>,
    sigs: &CallSigs,
    env: &[Roots],
    copies: &HashSet<LocalId>,
    owners: &HashSet<LocalId>,
    values: &HashMap<LocalId, ValueKind>,
) {
    if let Stmt::AsyncScopeExit(op) = stmt {
        if let Some(local) = operand_local(op) {
            state.remove(&local);
        }
        return;
    }
    if let Stmt::AsyncSpawn(task) = stmt {
        if let Some((&scope, current)) = state
            .iter()
            .filter(|(_, roots)| roots.async_scope > 0)
            .max_by_key(|(_, roots)| roots.async_scope)
        {
            let mut joined = current.join(
                &operand_local(task)
                    .map(|local| roots_of(state, local, perms))
                    .unwrap_or_else(Roots::constant),
            );
            joined.async_scope = current.async_scope;
            joined.own = BTreeSet::from([(scope, Vec::new())]);
            joined.after_await.clear();
            state.insert(scope, joined);
        }
        return;
    }
    let Stmt::Assign(dst, rvalue) = stmt else {
        return;
    };
    if let Rvalue::Call { name, args, .. } = rvalue {
        if sigs.pushes.contains(name) {
            if let (Some(owner), Some(value)) = (operand_local(&args[0]), operand_local(&args[1])) {
                let source = roots_of(state, value, perms);
                let mut carried = state.get(&owner).cloned().unwrap_or_else(Roots::constant);
                if carried.perm == Perm::Own && carried.set == carried.own {
                    carried.set.clear();
                }
                carried.set.extend(source.set);
                carried.unknown |= source.unknown;
                carried.perm = Perm::Read;
                state.insert(owner, carried);
            }
        }
    }
    let tracks_task_output = body.return_access.is_some()
        && (body.async_task.is_some() || sigs.borrowed.contains_key(&body.name));
    if matches!(rvalue, Rvalue::AsyncScopeEnter) {
        let mut roots = Roots::constant();
        roots.async_scope = (1 + state
            .iter()
            .filter(|(local, _)| **local != *dst)
            .map(|(_, roots)| roots.async_scope)
            .max()
            .unwrap_or(0))
        .min(body.locals.len() + 1);
        state.insert(*dst, roots);
        return;
    }
    // Phase 54 rev 17 (54-B1): a call that produces an **owning** value (an owned
    // `[T]`, or an aggregate carrying one) returns a fresh owner. The result is
    // its own root: a view of it (`h.xs`, `make().xs`) derives from that root, so
    // a return/store/move that outlives the temporary is caught instead of the
    // result being rootless (which made `return make()` and `let h = make();
    // return h.xs` accept a view of freed storage).
    if owners.contains(dst)
        && !matches!(
            rvalue,
            Rvalue::Call {
                output_access: Some(_),
                ..
            }
        )
        && matches!(
            rvalue,
            Rvalue::Call { .. }
                | Rvalue::CallClosure { .. }
                | Rvalue::VirtualCall { .. }
                | Rvalue::InterfaceCall { .. }
        )
    {
        state.insert(
            *dst,
            Roots::owner(*dst, perms.get(dst).copied().unwrap_or(Perm::Own)),
        );
        return;
    }
    let call_roots = |local: LocalId, declared: Perm, consuming: bool| {
        if !views.contains(&local) {
            return None;
        }
        let roots = roots_of(state, local, perms);
        if consuming && declared == Perm::Own && values.get(&local) == Some(&ValueKind::Independent)
        {
            return None;
        }
        // A consumed owner or plain copied value moves into the result; its old
        // local is not borrowed. Carried/unknown roots and borrowed parameters stay.
        if consuming
            && declared == Perm::Own
            && !roots.unknown
            && roots.broad.is_empty()
            && roots.set == BTreeSet::from([(local, Vec::new())])
            && (values.contains_key(&local) || (owners.contains(&local) && roots.perm == Perm::Own))
        {
            return None;
        }
        Some(Roots {
            perm: roots.perm.min(declared),
            ..roots
        })
    };
    if let Rvalue::Call {
        name,
        args,
        output_access: Some(access),
        ..
    } = rvalue
    {
        if let Some(sig) = sigs.borrowed.get(name) {
            let declared = match access {
                ast::Access::Read => Perm::Read,
                ast::Access::Write => Perm::Write,
                ast::Access::Move => Perm::Own,
            };
            let mut result = Roots::constant();
            result.perm = declared;
            for ((index, path), mode) in &sig.params {
                let Some(local) = args.get(*index).and_then(operand_local) else {
                    continue;
                };
                let source = roots_of(state, local, perms);
                result.unknown |= source.unknown;
                result.broad.extend(source.broad.iter().copied());
                result.task_result |= sig.awaited.contains(index);
                let selected: BTreeMap<_, _> = if sig.awaited.contains(index) {
                    source.after_await
                } else {
                    let set = if body
                        .locals
                        .iter()
                        .any(|decl| decl.id == local && sigs.direct_tasks.contains(&decl.ty))
                    {
                        source.set.union(&source.own).cloned().collect()
                    } else {
                        source.set
                    };
                    set.into_iter().map(|root| (root, source.perm)).collect()
                };
                for (mut root, authority) in selected {
                    if sig.broad_params.contains(index) || result.broad.contains(&root.0) {
                        result.broad.insert(root.0);
                        root.1.clear();
                    } else {
                        root.1.extend(path.iter().copied());
                    }
                    let permission = borrow_perm(authority, (*mode).min(declared));
                    result.perm = result.perm.min(permission);
                    result.set.insert(root.clone());
                    result
                        .after_await
                        .entry(root)
                        .and_modify(|p| *p = (*p).min(permission))
                        .or_insert(permission);
                }
            }
            result.own = result.set.clone();
            state.insert(*dst, result);
            return;
        }
    }
    let task_roots = |sig: &TaskSig, args: &[Operand], captures: &[Option<LocalId>]| {
        let mut result = Roots::constant();
        result.own = BTreeSet::from([(*dst, Vec::new())]);
        for (index, declared, capture) in sig
            .params
            .iter()
            .map(|(i, p)| (*i, *p, false))
            .chain(sig.captures.iter().map(|(i, p)| (*i, *p, true)))
        {
            let local = if capture {
                captures.get(index).copied().flatten().map(|local| {
                    body.blocks
                        .iter()
                        .flat_map(|block| &block.stmts)
                        .find_map(|stmt| match stmt {
                            Stmt::Assign(dst, Rvalue::AddressOf(op)) if *dst == local => {
                                operand_local(op)
                            }
                            _ => None,
                        })
                        .unwrap_or(local)
                })
            } else {
                args.get(index).and_then(operand_local)
            };
            let Some(local) = local else {
                continue;
            };
            let roots = if declared == Perm::Own {
                let consuming = capture || matches!(args.get(index), Some(Operand::Move(_)));
                let Some(roots) = call_roots(local, declared, consuming) else {
                    continue;
                };
                roots
            } else {
                roots_of(state, local, perms)
            };
            result.unknown |= roots.unknown;
            for (root, permission) in &roots.loans {
                result
                    .loans
                    .entry(root.clone())
                    .and_modify(|p| *p = (*p).max(*permission))
                    .or_insert(*permission);
            }
            let borrowed: BTreeSet<_> = if declared == Perm::Own {
                roots.set.clone()
            } else {
                roots.set.union(&roots.own).cloned().collect()
            };
            for root in borrowed {
                let permission = if declared == Perm::Own {
                    Perm::Read
                } else {
                    borrow_perm(roots.perm, declared)
                };
                result
                    .loans
                    .entry(root)
                    .and_modify(|p| *p = (*p).max(permission))
                    .or_insert(permission);
            }
        }
        for (index, permission, capture) in sig
            .result_params
            .iter()
            .map(|(i, p)| (*i, *p, false))
            .chain(sig.result_captures.iter().map(|(i, p)| (*i, *p, true)))
        {
            let local = if capture {
                captures.get(index).copied().flatten().map(|local| {
                    body.blocks
                        .iter()
                        .flat_map(|block| &block.stmts)
                        .find_map(|stmt| match stmt {
                            Stmt::Assign(dst, Rvalue::AddressOf(op)) if *dst == local => {
                                operand_local(op)
                            }
                            _ => None,
                        })
                        .unwrap_or(local)
                })
            } else {
                args.get(index).and_then(operand_local)
            };
            let Some(local) = local else {
                continue;
            };
            let roots = roots_of(state, local, perms);
            for root in &roots.set {
                let permission = borrow_perm(roots.perm, permission);
                result
                    .after_await
                    .entry(root.clone())
                    .and_modify(|p| *p = (*p).max(permission))
                    .or_insert(permission);
            }
        }
        result.set = result.loans.keys().cloned().collect();
        for index in &sig.forwarded_params {
            if let Some(local) = args.get(*index).and_then(operand_local) {
                for (root, permission) in roots_of(state, local, perms).after_await {
                    result
                        .after_await
                        .entry(root)
                        .and_modify(|p| *p = (*p).max(permission))
                        .or_insert(permission);
                }
            }
        }
        result
    };
    if let Rvalue::Call { name, args, .. } = rvalue {
        if let Some(sig) = sigs.tasks.get(name) {
            state.insert(*dst, task_roots(sig, args, &[]));
            return;
        }
    }
    if let Rvalue::CallClosure { callee, args, .. } = rvalue {
        if let Some(targets) = crate::queries::closure_call_targets(body, callee) {
            if targets
                .iter()
                .all(|target| sigs.task_closures.contains_key(&target.id))
            {
                let mut roots = Roots::constant();
                for target in targets {
                    roots = roots.join(&task_roots(
                        &sigs.task_closures[&target.id],
                        args,
                        &target.captures,
                    ));
                }
                roots.own = BTreeSet::from([(*dst, Vec::new())]);
                state.insert(*dst, roots);
                return;
            }
        }
    }
    let next = match rvalue {
        // A copy inherits the roots and the permission of its source.
        Rvalue::Use(op) => match operand_local(op) {
            Some(src)
                if matches!(op, Operand::Move(_))
                    && !copies.contains(&src)
                    && !params.contains(&src)
                    && body
                        .locals
                        .iter()
                        .any(|l| l.id == *dst && sigs.task_types.contains(&l.ty)) =>
            {
                let mut roots = roots_of(state, src, perms);
                roots.own = BTreeSet::from([(*dst, Vec::new())]);
                roots
            }
            // A move of an owner (a local that is its own root, not a borrowed parameter)
            // transfers the ownership: the destination is its own root. A `Move` of a
            // `Copyable` local is a copy, not a transfer, so it stays derived (condition 3).
            Some(src)
                if (matches!(op, Operand::Move(_))
                    || (owners.contains(dst)
                        && !roots_of(state, src, perms).unknown
                        && roots_of(state, src, perms).perm == Perm::Own
                        && body
                            .locals
                            .iter()
                            .any(|l| l.id == src && l.name.as_ref().starts_with('$'))))
                    && !params.contains(&src)
                    && !copies.contains(&src)
                    && roots_of(state, src, perms).broad.is_empty()
                    && roots_of(state, src, perms).set == BTreeSet::from([(src, Vec::new())]) =>
            {
                Roots::owner(*dst, perms.get(dst).copied().unwrap_or(Perm::Own))
            }
            Some(src)
                if state.contains_key(&src) || params.contains(&src) || copies.contains(&src) =>
            {
                roots_of(state, src, perms)
            }
            // An owned local moved into `dst` transfers its ownership: `dst` is its own root.
            Some(_) => Roots::owner(*dst, perms.get(dst).copied().unwrap_or(Perm::Own)),
            None => Roots {
                task_result: false,
                async_scope: 0,
                loans: Default::default(),
                after_await: Default::default(),
                own: BTreeSet::new().clone(),
                set: BTreeSet::new(),
                broad: BTreeSet::new(),
                unknown: false,
                perm: Perm::Read,
            },
        },
        // A `read` or `write` binding borrows its base: its roots are the base's,
        // and its permission is the lesser of the mode it asks for and the base's.
        Rvalue::AccessRef {
            base, path, kind, ..
        } => {
            let base_roots = match operand_local(base) {
                Some(local) => roots_of(state, local, perms),
                None => Roots {
                    task_result: false,
                    async_scope: 0,
                    loans: Default::default(),
                    after_await: Default::default(),
                    own: BTreeSet::new().clone(),
                    set: BTreeSet::new(),
                    broad: BTreeSet::new(),
                    unknown: true,
                    perm: Perm::Read,
                },
            };
            // A reference to a field path (`self.storage`) is a view of that path.
            let path: Vec<DefId> = path.iter().map(|(field, _)| *field).collect();
            Roots {
                perm: borrow_perm(base_roots.perm, perm_of_access(*kind)),
                ..base_roots.project(&path)
            }
        }
        // Extracting a payload keeps the loans carried by its wrapper. Moving an
        // owning payload transfers its storage, without dropping external loans.
        Rvalue::Payload { value, .. } | Rvalue::MovePayload { base: value, .. } => {
            if values.get(dst) == Some(&ValueKind::Independent) {
                Roots::constant()
            } else {
                match operand_local(value) {
                    Some(src) => {
                        let roots = roots_of(state, src, perms);
                        if matches!(rvalue, Rvalue::MovePayload { .. })
                            && !roots.unknown
                            && roots.broad.is_empty()
                            && roots.set == BTreeSet::from([(src, Vec::new())])
                        {
                            Roots::owner(*dst, perms.get(dst).copied().unwrap_or(Perm::Own))
                        } else {
                            roots
                        }
                    }
                    None => Roots::constant(),
                }
            }
        }
        Rvalue::TupleField { value, .. }
        | Rvalue::ReadElement { value, .. }
        | Rvalue::MoveField { base: value, .. }
            if operand_local(value)
                .is_some_and(|local| !roots_of(state, local, perms).loans.is_empty())
                || body
                    .locals
                    .iter()
                    .any(|local| local.id == *dst && sigs.task_types.contains(&local.ty)) =>
        {
            operand_local(value)
                .map(|local| roots_of(state, local, perms))
                .unwrap_or_else(Roots::constant)
        }
        // A field of a struct (`b.v`) inherits its base's roots and permission (Phase 54
        // rev 9, condition 4). The field path is not tracked, so this over-approximates
        // (a sibling field conflicts with the base); it is the sound choice.
        Rvalue::PlaceFromPtr { ptr: base, .. }
            if tracks_task_output
                || operand_local(base)
                    .is_some_and(|local| !roots_of(state, local, perms).after_await.is_empty()) =>
        {
            operand_local(base)
                .map(|local| roots_of(state, local, perms))
                .unwrap_or_else(Roots::constant)
        }
        Rvalue::IntToPtr { addr: base }
        | Rvalue::PtrToInt { value: base }
        | Rvalue::PtrRead { value: base, .. }
            if tracks_task_output =>
        {
            operand_local(base)
                .map(|local| roots_of(state, local, perms))
                .unwrap_or_else(Roots::constant)
        }
        Rvalue::AddressOf(base)
            if tracks_task_output
                || body
                    .async_task
                    .is_some_and(|task| sigs.task_outputs.contains_key(&task)) =>
        {
            operand_local(base)
                .map(|local| roots_of(state, local, perms))
                .unwrap_or_else(Roots::constant)
        }
        Rvalue::PlaceAddr { base, path }
            if tracks_task_output
                || body
                    .async_task
                    .is_some_and(|task| sigs.task_outputs.contains_key(&task)) =>
        {
            let roots = operand_local(base)
                .map(|local| roots_of(state, local, perms))
                .unwrap_or_else(Roots::constant);
            roots.project(&path.iter().map(|(field, _)| *field).collect::<Vec<_>>())
        }
        Rvalue::Field(base, field, _) => match operand_local(base) {
            Some(src) => roots_of(state, src, perms).project(&[*field]),
            None => Roots {
                task_result: false,
                async_scope: 0,
                loans: Default::default(),
                after_await: Default::default(),
                own: BTreeSet::new().clone(),
                set: BTreeSet::new(),
                broad: BTreeSet::new(),
                unknown: true,
                perm: Perm::Read,
            },
        },
        // A range of a view or of an owner (`x[0..n]`, `x.tail(n)`) is a view of the
        // same roots (§2.8).
        Rvalue::SliceRange { base, .. } | Rvalue::SliceTail { base, .. } => {
            match operand_local(base) {
                Some(src) => roots_of(state, src, perms),
                None => Roots {
                    task_result: false,
                    async_scope: 0,
                    loans: Default::default(),
                    after_await: Default::default(),
                    own: BTreeSet::new().clone(),
                    set: BTreeSet::new(),
                    broad: BTreeSet::new(),
                    unknown: true,
                    perm: Perm::Read,
                },
            }
        }
        // An element of a view (`outer[0]`) is a view of the same roots.
        Rvalue::Index(base, _, _) => match operand_local(base) {
            Some(src) => {
                let r = roots_of(state, src, perms);
                Roots {
                    task_result: r.task_result,
                    async_scope: 0,
                    loans: r.loans,
                    after_await: r.after_await,
                    own: r.set.clone(),
                    set: r.set,
                    broad: r.broad,
                    unknown: r.unknown,
                    perm: r.perm,
                }
            }
            None => Roots {
                task_result: false,
                async_scope: 0,
                loans: Default::default(),
                after_await: Default::default(),
                own: BTreeSet::new().clone(),
                set: BTreeSet::new(),
                broad: BTreeSet::new(),
                unknown: true,
                perm: Perm::Read,
            },
        },
        // A call result of view type may derive from any view-typed argument, and its
        // permission is bounded by the least of theirs (Phase 54 rev 10, condition 5): a
        // `read` argument gives a `read` result, a `write` argument may give a `write`
        // one. A call with no view argument gives a read-only result.
        Rvalue::AsyncTake { task, view, .. } | Rvalue::AsyncRun { task, view, .. } => {
            let mut result = Roots::constant();
            if *view || values.get(dst) != Some(&ValueKind::Independent) {
                if let Some(local) = operand_local(task) {
                    let source = roots_of(state, local, perms);
                    result.task_result = true;
                    if let Some(permission) = body
                        .locals
                        .iter()
                        .find(|decl| decl.id == local)
                        .and_then(|decl| sigs.task_outputs.get(&decl.ty))
                    {
                        result.perm = *permission;
                    }
                    result.set = source.after_await.keys().cloned().collect();
                    result.own = result.set.clone();
                    result.unknown = source.unknown;
                    if !*view && owners.contains(dst) && result.set.is_empty() {
                        result = Roots::owner(*dst, perms.get(dst).copied().unwrap_or(Perm::Own));
                    }
                    result.after_await = source.after_await.clone();
                    if body
                        .locals
                        .iter()
                        .any(|l| l.id == *dst && sigs.task_types.contains(&l.ty))
                    {
                        result.loans = source.after_await.clone();
                    }
                }
            }
            result
        }
        Rvalue::Call { def, args, .. } => match sigs.functions.get(def) {
            // A callee without a body (or a dynamic call) gives a read-only result.
            None => Roots {
                task_result: false,
                async_scope: 0,
                loans: Default::default(),
                after_await: Default::default(),
                own: BTreeSet::new().clone(),
                set: BTreeSet::new(),
                broad: BTreeSet::new(),
                unknown: true,
                perm: Perm::Read,
            },
            Some(params) => {
                let mut acc = Roots {
                    task_result: false,
                    async_scope: 0,
                    loans: Default::default(),
                    after_await: Default::default(),
                    own: BTreeSet::new().clone(),
                    set: BTreeSet::new(),
                    broad: BTreeSet::new(),
                    unknown: false,
                    perm: Perm::Write,
                };
                let mut any = false;
                for &(index, declared) in params {
                    let Some(local) = args.get(index).and_then(operand_local) else {
                        continue;
                    };
                    if let Some(roots) =
                        call_roots(local, declared, matches!(args[index], Operand::Move(_)))
                    {
                        any = true;
                        acc = acc.join(&roots);
                    }
                }
                if any {
                    acc
                } else {
                    Roots {
                        task_result: false,
                        async_scope: 0,
                        loans: Default::default(),
                        after_await: Default::default(),
                        own: BTreeSet::new().clone(),
                        set: BTreeSet::new(),
                        broad: BTreeSet::new(),
                        unknown: false,
                        perm: Perm::Read,
                    }
                }
            }
        },
        // A resolved indirect call carries the union of every target's loans.
        Rvalue::CallClosure { callee, args, .. } => {
            let targets = crate::queries::closure_call_targets(body, callee);
            let mut acc = Roots::constant();
            let mut sources = Vec::new();
            if let Some(targets) = targets {
                for target in targets {
                    if let Some((parameters, captures)) = sigs.closures.get(&target.id) {
                        for &(index, permission) in parameters {
                            if let Some(local) = args.get(index).and_then(operand_local) {
                                sources.push((
                                    local,
                                    permission,
                                    matches!(args[index], Operand::Move(_)),
                                ));
                            }
                        }
                        if *captures {
                            sources.extend(
                                target
                                    .captures
                                    .into_iter()
                                    .flatten()
                                    .map(|l| (l, Perm::Read, false)),
                            );
                        }
                    } else {
                        acc.unknown = true;
                    }
                }
            } else {
                acc.unknown = true;
                sources.extend(
                    args.iter()
                        .filter_map(operand_local)
                        .map(|l| (l, Perm::Read, false)),
                );
            }
            let mut any = false;
            for (local, permission, consuming) in sources {
                let Some(mut roots) = call_roots(local, permission, consuming) else {
                    continue;
                };
                if any {
                    acc = acc.join(&roots);
                } else {
                    roots.unknown |= acc.unknown;
                    acc = roots;
                    any = true;
                }
            }
            acc
        }
        // An aggregate that holds a view carries the view's roots (Phase 54 rev 9, E5410).
        // (An array of views is not propagated: the array is its own storage, and a field
        // path through its elements is not tracked.)
        // An aggregate owns its own storage (`own` is the aggregate itself); the owners its
        // view components depend on are its carried roots (Phase 54 rev 9, condition 7 (a)).
        // A closure is an aggregate of its captures (condition 7 (d)): a captured view carries
        // its owners, so a closure that outlives an owner is an escape like a struct field.
        Rvalue::StructCtor { .. }
        | Rvalue::InterfaceCtor { .. }
        | Rvalue::TupleCtor { .. }
        | Rvalue::ArrayCtor { .. }
        | Rvalue::EnumCtor { .. }
        | Rvalue::MaybeCtor { .. }
        | Rvalue::ResultCtor { .. }
        | Rvalue::ClosureCtor { .. } => {
            let elems = mir::walk::rvalue_operands(rvalue);
            // An element that owns itself (an owned value moved in) is not a view: its ownership
            // moves into the aggregate, so it carries nothing (Phase 54 rev 9, condition 7 (d)).
            let view_elems: Vec<LocalId> = elems
                .into_iter()
                .filter_map(operand_local)
                .filter(|l| {
                    views.contains(l)
                        && values.get(l) != Some(&ValueKind::Independent)
                        && (state.contains_key(l) || params.contains(l))
                        && {
                            let roots = roots_of(state, *l, perms);
                            roots.unknown
                                || !roots.broad.is_empty()
                                || roots.set != BTreeSet::from([(*l, Vec::new())])
                                || (params.contains(l)
                                    && !values.contains_key(l)
                                    && (roots.perm != Perm::Own || !owners.contains(l)))
                        }
                })
                .collect();
            if view_elems.is_empty() {
                state.remove(dst);
                return;
            }
            let mut carried = Roots {
                task_result: false,
                async_scope: 0,
                loans: Default::default(),
                after_await: Default::default(),
                own: BTreeSet::new(),
                set: BTreeSet::new(),
                broad: BTreeSet::new(),
                unknown: false,
                perm: Perm::Write,
            };
            for local in view_elems {
                let r = roots_of(state, local, perms);
                carried = carried.join(&r);
            }
            let own = BTreeSet::from([(*dst, Vec::new())]);
            Roots {
                task_result: carried.task_result,
                async_scope: 0,
                loans: carried.loans,
                after_await: carried.after_await,
                own,
                set: carried.set,
                broad: carried.broad,
                unknown: carried.unknown,
                perm: carried.perm,
            }
        }
        // A value loaded from a closure's environment carries the roots of its capture at the
        // creation site (Phase 54 rev 9, condition 7 (d)). Without that environment it may view
        // a local of any enclosing scope, which this body cannot see: unknown roots.
        Rvalue::EnvLoad { index, .. } | Rvalue::CaptureTake { index, .. }
            if env.get(*index as usize).is_some() =>
        {
            env[*index as usize].clone()
        }
        Rvalue::EnvLoad { .. } | Rvalue::CaptureTake { .. } => Roots {
            task_result: false,
            async_scope: 0,
            loans: Default::default(),
            after_await: Default::default(),
            own: BTreeSet::new(),
            set: BTreeSet::new(),
            broad: BTreeSet::new(),
            unknown: true,
            perm: Perm::Read,
        },
        // Any other value (an array literal, an arithmetic result) owns its storage.
        _ => {
            state.remove(dst);
            return;
        }
    };
    let mut next = next;
    if values.get(dst) == Some(&ValueKind::Independent)
        && matches!(
            rvalue,
            Rvalue::Field(..)
                | Rvalue::Index(..)
                | Rvalue::TupleField { .. }
                | Rvalue::ReadElement { .. }
        )
    {
        next = Roots::constant();
    }
    state.insert(*dst, next);
}

/// Computes the view root states of `body` by a forward worklist to the fixed
/// point. Parameters start as their own roots with their binding permission.
pub fn analyze<'s>(body: &MirBody, views: &HashSet<LocalId>, sigs: &'s CallSigs) -> ViewRoots<'s> {
    analyze_env(
        body,
        views,
        sigs,
        &[],
        &HashSet::new(),
        &HashSet::new(),
        &HashMap::new(),
    )
}

/// `analyze`, with the roots of the closure environment's captures (`env[i]` is capture `i`): an
/// environment load then carries the roots its creation site had, instead of unknown roots
/// (Phase 54 rev 9, condition 7 (d)).
pub fn analyze_env<'s>(
    body: &MirBody,
    views: &HashSet<LocalId>,
    sigs: &'s CallSigs,
    env: &[Roots],
    copies: &HashSet<LocalId>,
    owners: &HashSet<LocalId>,
    values: &HashMap<LocalId, ValueKind>,
) -> ViewRoots<'s> {
    let perms: HashMap<LocalId, Perm> = body
        .locals
        .iter()
        .map(|l| (l.id, perm_of_access(l.access)))
        .collect();
    let params: HashSet<LocalId> = body
        .locals
        .iter()
        .take(body.arg_count)
        .map(|l| l.id)
        .collect();

    let mut entry: Vec<Option<State>> = vec![None; body.blocks.len()];

    let start = body.entry as usize;
    let mut initial = State::new();
    for local in body.locals.iter().take(body.arg_count) {
        if let Some(permission) = sigs.task_outputs.get(&local.ty) {
            let mut roots =
                Roots::owner(local.id, perms.get(&local.id).copied().unwrap_or(Perm::Own));
            roots
                .after_await
                .insert((local.id, Vec::new()), *permission);
            initial.insert(local.id, roots);
        }
    }
    // Keep the last exit of each returning block as it is processed.
    // A changed input will enqueue the block and replace that exit.
    let mut exits = vec![None; body.blocks.len()];
    entry[start] = Some(initial);
    let mut queue: VecDeque<usize> = VecDeque::from([start]);
    // A pending block already reads its latest merged entry when popped.
    let mut queued = vec![false; body.blocks.len()];
    while let Some(b) = queue.pop_front() {
        queued[b] = false;
        diag::cancel::checkpoint();
        let mut state = entry[b].clone().unwrap_or_default();
        for stmt in &body.blocks[b].stmts {
            diag::cancel::checkpoint();
            transfer(
                body, stmt, &mut state, &perms, &params, views, sigs, env, copies, owners, values,
            );
        }
        if matches!(body.blocks[b].term, Terminator::Return(_)) {
            exits[b] = Some(state);
            continue;
        }
        let successors = cfg::successors(&body.blocks[b]);
        if let [only] = successors.as_slice() {
            let next = *only as usize;
            if entry[next].is_none() {
                entry[next] = Some(state);
                queued[next] = true;
                queue.push_back(next);
                continue;
            }
        }
        for succ in successors {
            diag::cancel::checkpoint();
            let s = succ as usize;
            let merged = match &entry[s] {
                None => state.clone(),
                Some(old) => join_states(old, &state, &perms),
            };
            if entry[s].as_ref() != Some(&merged) {
                entry[s] = Some(merged);
                if !std::mem::replace(&mut queued[s], true) {
                    queue.push_back(s);
                }
            }
        }
    }

    ViewRoots {
        entry,
        perms,
        exits,
        params,
        views: views.clone(),
        owners: owners.clone(),
        values: values.clone(),
        sigs,
        env: env.to_vec(),
        copies: copies.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concrete_borrowed_call_uses_task_result_authority_not_def_union_or_handle_slot() {
        let mut body = mir::test_support::sample_body();
        for id in [1, 2] {
            let mut local = body.locals[0].clone();
            local.id = id;
            body.locals.push(local);
        }
        let span = body.locals[0].span;
        let root = (0, Vec::new());
        let perms = HashMap::from([(0, Perm::Own), (1, Perm::Own), (2, Perm::Own)]);
        let mut sigs = CallSigs::default();
        // Same DefId, conflicting union fallback: only the concrete name is valid.
        sigs.functions.insert(DefId(9), Vec::new());
        sigs.borrowed.insert(
            "extract_write".into(),
            BorrowSig {
                params: BTreeMap::from([((0, Vec::new()), Perm::Write)]),
                broad_params: BTreeSet::new(),
                awaited: BTreeSet::from([0]),
            },
        );
        sigs.borrowed.insert(
            "extract_read".into(),
            BorrowSig {
                params: BTreeMap::from([((0, Vec::new()), Perm::Read)]),
                broad_params: BTreeSet::new(),
                awaited: BTreeSet::from([0]),
            },
        );
        for (name, access, authority, expected) in [
            (
                "extract_write",
                ast::Access::Write,
                Perm::Write,
                Perm::Write,
            ),
            ("extract_read", ast::Access::Read, Perm::Write, Perm::Read),
            ("extract_write", ast::Access::Write, Perm::Read, Perm::Read),
        ] {
            let mut task = Roots::constant();
            task.own.insert((1, Vec::new()));
            task.set.insert(root.clone());
            task.loans.insert(root.clone(), authority);
            task.after_await.insert(root.clone(), authority);
            let mut state = State::from([(1, task)]);
            let call = Stmt::Assign(
                2,
                Rvalue::Call {
                    def: DefId(9),
                    name: name.into(),
                    args: vec![Operand::Move(1)],
                    ty: body.ret,
                    span,
                    output_access: Some(access),
                },
            );
            transfer(
                &body,
                &call,
                &mut state,
                &perms,
                &HashSet::new(),
                &HashSet::from([0, 1, 2]),
                &sigs,
                &[],
                &HashSet::new(),
                &HashSet::from([2]),
                &HashMap::new(),
            );
            assert_eq!(state[&2].perm, expected);
            assert_eq!(state[&2].set, BTreeSet::from([root.clone()]));
            assert_eq!(state[&2].own, state[&2].set);
            assert!(
                state[&2].loans.is_empty(),
                "pending task locks end at consumption"
            );
            assert!(
                !state[&2].set.contains(&(1, Vec::new())),
                "no task handle/frame owner"
            );
        }
    }

    #[test]
    fn ancestor_descendant_join_widens_to_the_whole_root() {
        let root = Roots::owner(0, Perm::Write);
        let descendant = Roots::at(0, vec![DefId(1)]);
        let joined = root.join(&descendant);
        assert_eq!(joined.set, root.set);
        assert_eq!(joined.broad, BTreeSet::from([0]));
        assert_eq!(joined.perm, Perm::Own);
        assert_eq!(joined.join(&descendant), joined);
    }

    #[test]
    fn disjoint_field_roots_remain_precise() {
        let left = Roots::at(0, vec![DefId(1)]);
        let right = Roots::at(0, vec![DefId(2)]);
        let joined = left.join(&right);
        assert!(joined.broad.is_empty());
        assert_eq!(joined.set, left.set.union(&right.set).cloned().collect());
        assert_eq!(joined.join(&joined), joined);
    }

    #[test]
    fn widened_projections_stay_whole_root_and_keep_other_fields_precise() {
        let mut roots = Roots::owner(0, Perm::Read).join(&Roots::at(0, vec![DefId(1)]));
        roots = roots.join(&Roots::at(1, vec![DefId(2)]));
        roots.unknown = true;
        let projected = roots.project(&[DefId(3), DefId(4)]);
        assert_eq!(projected.broad, BTreeSet::from([0]));
        assert_eq!(
            projected.set,
            BTreeSet::from([(0, vec![]), (1, vec![DefId(2), DefId(3), DefId(4)])])
        );
        assert_eq!(projected.perm, Perm::Read);
        assert!(projected.unknown);
    }

    #[test]
    fn widened_dependencies_survive_projection_and_ownership_transfers() {
        let mut body =
            body_of("function f(write buffer: Slice<u8>): void { let c = buffer; print(c[0]); }");
        let src = id_of(&body, "c");
        let dst = id_of(&body, "buffer");
        body.locals.iter_mut().find(|l| l.id == src).unwrap().name = symbol::sym("$fresh");
        let ty = body.locals.iter().find(|l| l.id == src).unwrap().ty;
        let roots = Roots::owner(src, Perm::Own).join(&Roots::at(src, vec![DefId(1)]));
        let views = all_locals(&body);
        let perms = body.locals.iter().map(|l| (l.id, Perm::Own)).collect();
        for rvalue in [
            Rvalue::Use(Operand::Move(src)),
            Rvalue::Use(Operand::Copy(src)),
            Rvalue::MovePayload {
                base: Operand::Copy(src),
                variant: mir::VariantRef::OptionalSome,
                index: 0,
                ty,
            },
            Rvalue::Field(Operand::Copy(src), DefId(2), ty),
            Rvalue::AccessRef {
                by_ref: true,
                base: Operand::Copy(src),
                path: vec![(DefId(2), ty)],
                kind: HirAccess::Write,
            },
            Rvalue::TupleCtor {
                elems: vec![Operand::Move(src)],
                ty,
            },
            Rvalue::Call {
                output_access: None,
                def: DefId(99),
                name: "consume".into(),
                args: vec![Operand::Move(src)],
                ty,
                span: body.locals[0].span,
            },
        ] {
            let expected_perm = if matches!(rvalue, Rvalue::AccessRef { .. }) {
                Perm::Write
            } else {
                roots.perm
            };
            let mut state = State::from([(src, roots.clone())]);
            let mut sigs = CallSigs::new();
            sigs.functions.insert(DefId(99), vec![(0, Perm::Own)]);
            let owners = if matches!(rvalue, Rvalue::Call { .. }) {
                HashSet::from([src])
            } else {
                HashSet::from([src, dst])
            };
            transfer(
                &body,
                &Stmt::Assign(dst, rvalue),
                &mut state,
                &perms,
                &HashSet::new(),
                &views,
                &sigs,
                &[],
                &HashSet::new(),
                &owners,
                &HashMap::from([(src, ValueKind::ManagedHandle)]),
            );
            assert_eq!(state[&dst].set, roots.set);
            assert_eq!(state[&dst].broad, roots.broad);
            assert_eq!(state[&dst].perm, expected_perm);
        }
    }

    /// Lowers `text` to MIR the way the access tests do, and returns the body of
    /// the function under test (the one with a `buffer` parameter).
    fn body_of(text: &str) -> MirBody {
        let mut sm = span::SourceMap::new();
        let src = sm.add("t.tn", text);
        let parsed = parser::parse(&sm, src);
        assert!(parsed.errors.is_empty(), "parse: {:?}", parsed.errors);
        let resolved = resolve::resolve(&parsed.ast, src);
        assert!(resolved.errors.is_empty(), "resolve: {:?}", resolved.errors);
        let mut checked = ty::check(&parsed.ast, &resolved.defs, &resolved.res);
        assert!(checked.errors.is_empty(), "typeck: {:?}", checked.errors);
        let hir = hir::lower(&parsed.ast, &checked, &resolved.defs, &resolved.res).into_hir();
        let instances = checked
            .instances
            .iter()
            .map(|(def, args)| (*def, args.clone()))
            .collect::<Vec<_>>();
        let methods = checked.tables.methods.clone();
        let mir = mir::lower(
            &hir,
            &mut checked.cx,
            &instances,
            &methods,
            &mut checked.tables,
            &mut checked.struct_instances,
            &resolved.defs,
            false,
        );
        assert!(mir.errors.is_empty(), "mir: {:?}", mir.errors);
        mir.mir
            .bodies
            .into_iter()
            .find(|b| b.locals.iter().any(|l| l.name.as_ref() == "buffer"))
            .expect("the function under test")
    }

    fn all_locals(body: &MirBody) -> HashSet<LocalId> {
        body.locals.iter().map(|l| l.id).collect()
    }

    /// The named local of `body`, by its source name.
    fn id_of(body: &MirBody, name: &str) -> LocalId {
        body.locals
            .iter()
            .find(|l| l.name.as_ref() == name)
            .unwrap_or_else(|| panic!("local `{name}`"))
            .id
    }

    /// The set of root names of the named view at the function's exit, sorted.
    fn roots_named(text: &str, view: &str) -> Vec<String> {
        let body = body_of(text);
        let sigs = CallSigs::new();
        let analysis = analyze(&body, &all_locals(&body), &sigs);
        let exit = analysis.exit_state();
        let roots = exit
            .get(&id_of(&body, view))
            .unwrap_or_else(|| panic!("no roots for `{view}`"));
        let mut names: Vec<String> = roots
            .set
            .iter()
            .map(|(l, _)| {
                body.locals
                    .iter()
                    .find(|d| d.id == *l)
                    .map(|d| d.name.to_string())
                    .unwrap_or_default()
            })
            .collect();
        names.sort();
        names
    }

    #[test]
    fn cached_returns_match_replay_across_branches() {
        let body = body_of(
            "function f(read buffer: Slice<u8>, read other: Slice<u8>, flag: bool): u8 {
            if (flag) { return buffer[0]; }
            return other[0];
        }",
        );
        let sigs = CallSigs::new();
        let views = analyze(&body, &all_locals(&body), &sigs);
        let mut count = 0;
        for (b, block) in body.blocks.iter().enumerate() {
            if matches!(block.term, Terminator::Return(_)) && views.entry_of(b as BlockId).is_some()
            {
                let replay = views.state_before(&body, b as BlockId, block.stmts.len());
                assert_eq!(views.exits[b].as_ref(), Some(&replay));
                count += 1;
            } else {
                assert!(views.exits[b].is_none());
            }
        }
        assert!(count >= 2);
    }

    #[test]
    fn sparse_join_preserves_implicit_owner_on_either_path() {
        let perms = HashMap::from([(2, Perm::Write), (3, Perm::Read)]);
        let a = State::from([(2, Roots::owner(3, Perm::Read))]);
        let b = State::from([(3, Roots::owner(2, Perm::Write))]);
        let joined = join_states(&a, &b, &perms);
        assert_eq!(joined, join_states(&b, &a, &perms));
        for id in [2, 3] {
            assert_eq!(joined[&id].set, BTreeSet::from([(2, vec![]), (3, vec![])]));
            assert_eq!(joined[&id].perm, Perm::Read);
        }
    }

    /// CR-ty-11: the single replay agrees with `state_before` at every statement.
    #[test]
    fn one_replay_matches_state_before_at_every_statement() {
        let text = "function f(write buffer: Slice<u8>): void {
                    let c1 = buffer;
                    let c2 = c1;
                    if (c2[0] == 1) { let c3 = c2; print(c3[0]); }
                    print(c2[0]);
                    }
";
        let body = body_of(text);
        let sigs = CallSigs::new();
        let analysis = analyze(&body, &all_locals(&body), &sigs);
        assert_eq!(
            analysis.defs_and_stores(&body),
            (analysis.defs(&body), analysis.stores(&body))
        );
        let mut compared = 0;
        for block in 0..body.blocks.len() {
            analysis.for_each_state_before(&body, block as BlockId, |index, state| {
                assert_eq!(
                    *state,
                    analysis.state_before(&body, block as BlockId, index)
                );
                compared += 1;
            });
        }
        assert!(compared > 3, "compared {compared} statements");
    }

    #[test]
    fn a_copy_chain_keeps_the_root() {
        let text = "function f(write buffer: Slice<u8>): void {\n\
                    let c1 = buffer;\n\
                    let c2 = c1;\n\
                    print(c2[0]);\n\
                    }\n";
        assert_eq!(roots_named(text, "c2"), vec!["buffer".to_string()]);
    }

    #[test]
    fn a_copy_of_an_owned_local_keeps_the_root() {
        // MIR lowers `let c = buffer` as a `Move` even when `buffer` is `Copyable`
        // (the ownership analysis treats that `Move` as a copy). With the copy set,
        // the destination must stay derived from the source, not become a new root.
        let text = "function f(read buffer: Slice<u8>): void {\n\
                    let c = buffer;\n\
                    print(c[0]);\n\
                    }\n";
        let body = body_of(text);
        let mut copies = HashSet::new();
        copies.insert(id_of(&body, "buffer"));
        let exit = analyze_env(
            &body,
            &all_locals(&body),
            &CallSigs::new(),
            &[],
            &copies,
            &HashSet::new(),
            &HashMap::new(),
        )
        .exit_state();
        let roots = &exit[&id_of(&body, "c")].set;
        assert_eq!(
            roots.iter().map(|(local, _)| *local).collect::<Vec<_>>(),
            vec![id_of(&body, "buffer")]
        );
    }

    #[test]
    fn a_reassignment_kills_the_old_derivation() {
        let text = "function f(write buffer: Slice<u8>, write other: Slice<u8>): void {\n\
                    let write c = buffer;\n\
                    c = other;\n\
                    print(c[0]);\n\
                    }\n";
        assert_eq!(roots_named(text, "c"), vec!["other".to_string()]);
    }

    #[test]
    fn an_if_join_is_the_union_of_roots() {
        let text =
            "function f(write buffer: Slice<u8>, write other: Slice<u8>, flag: bool): void {\n\
                    let write c = other;\n\
                    if (flag) {\n\
                        c = buffer;\n\
                    }\n\
                    print(c[0]);\n\
                    }\n";
        assert_eq!(
            roots_named(text, "c"),
            vec!["buffer".to_string(), "other".to_string()]
        );
    }

    #[test]
    fn a_loop_reaches_a_fixed_point() {
        let text =
            "function f(write buffer: Slice<u8>, write other: Slice<u8>, flag: bool): void {\n\
                    let write c = other;\n\
                    while (flag) {\n\
                        c = buffer;\n\
                    }\n\
                    print(c[0]);\n\
                    }\n";
        assert_eq!(
            roots_named(text, "c"),
            vec!["buffer".to_string(), "other".to_string()]
        );
    }

    #[test]
    fn a_read_binding_has_read_permission() {
        let text = "function f(write buffer: Slice<u8>): void {\n\
                    let read c = buffer;\n\
                    print(c[0]);\n\
                    }\n";
        let body = body_of(text);
        let exit = analyze(&body, &all_locals(&body), &CallSigs::new()).exit_state();
        assert_eq!(exit[&id_of(&body, "c")].perm, Perm::Read);
    }
    #[test]
    fn borrowed_result_projection_summaries_widen_recursion_and_stay_sticky() {
        let mut sig = BorrowSig::default();
        sig.add_param(0, vec![DefId(1)], Perm::Read, false);
        sig.add_param(0, vec![DefId(2)], Perm::Read, false);
        assert_eq!(sig.params.len(), 2);
        sig.add_param(0, vec![DefId(1), DefId(1)], Perm::Read, false);
        assert_eq!(sig.params, BTreeMap::from([((0, Vec::new()), Perm::Read)]));
        for depth in 1..64 {
            sig.add_param(0, vec![DefId(3); depth], Perm::Read, false);
        }
        assert_eq!(sig.params.len(), 1);
        assert!(sig.broad_params.contains(&0));
        sig.add_param(1, vec![DefId(4)], Perm::Write, false);
        assert_eq!(sig.params.len(), 2);
    }
}
