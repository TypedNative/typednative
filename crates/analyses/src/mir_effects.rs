//! Static suspension/I/O effects of concrete MIR callables (Phase 47 §15).
//!
//! Summaries are keyed by BodyKey, never DefId. Cold construction and latent
//! execution have separate contracts. The frontend supplies external contracts
//! and dynamic ceilings; missing contracts conservatively mean both effects.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::effect_contracts::concurrent_map::{HasherCalls, Hooks};
use mir::{BodyKey, LocalId, Mir, MirBody, Operand, Rvalue, Stmt, Terminator};

/// The two effects forbidden in CPU work by DESIGN-3.11.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Effects {
    pub may_suspend: bool,
    pub opaque_io: bool,
}

impl Effects {
    pub const NONE: Self = Self {
        may_suspend: false,
        opaque_io: false,
    };
    pub const SUSPEND: Self = Self {
        may_suspend: true,
        opaque_io: false,
    };
    pub const IO: Self = Self {
        may_suspend: false,
        opaque_io: true,
    };
    pub const UNKNOWN: Self = Self {
        may_suspend: true,
        opaque_io: true,
    };

    pub fn union(self, other: Self) -> Self {
        Self {
            may_suspend: self.may_suspend || other.may_suspend,
            opaque_io: self.opaque_io || other.opaque_io,
        }
    }

    pub fn is_empty(self) -> bool {
        self == Self::NONE
    }

    pub fn exceeds(self, ceiling: Self) -> bool {
        (self.may_suspend && !ceiling.may_suspend) || (self.opaque_io && !ceiling.opaque_io)
    }
}

/// Immediate call effects and execution effects of a returned cold task.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CallableEffects {
    pub call: Effects,
    pub latent: Effects,
}

impl CallableEffects {
    pub const UNKNOWN: Self = Self {
        call: Effects::UNKNOWN,
        latent: Effects::UNKNOWN,
    };

    fn exceeds(self, ceiling: Self) -> bool {
        self.call.exceeds(ceiling.call) || self.latent.exceeds(ceiling.latent)
    }
}

/// A concrete MIR point. Rebuild contracts after a rewrite changes point indices.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Site {
    pub body: BodyKey,
    pub block: u32,
    /// `stmts.len()` denotes the terminator.
    pub statement: u32,
}

/// Dynamic dispatch uses its declared ceiling even when current targets are known.
/// Targets are concrete BodyKeys, not a union of generic instances by DefId.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynamicContract {
    pub ceiling: CallableEffects,
    pub implementations: Vec<BodyKey>,
}

/// Complete effects of an implicit cleanup or an additional execution boundary.
/// `callees` names concrete cleanup callbacks (including recursive field drops),
/// never the latent async body merely because its handle is being destroyed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Boundary {
    pub effects: Effects,
    pub callees: Vec<BodyKey>,
    /// Complete may-write roots in this caller. None invalidates every task-
    /// capable local; Some([]) proves no task storage is changed. Roots expand
    /// through ValueFacts::aliases. This includes writes through captured aliases.
    pub task_writes: Option<Vec<LocalId>>,
}

/// Canonical type/alias facts supplied after specialization. Only storage proven
/// incapable of containing tasks may be listed as non-task; a scalar pointer
/// into task storage still needs its referent in `aliases`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ValueFacts {
    pub non_task_locals: HashSet<LocalId>,
    /// Direct Task storage and compiler raw handles carrying Task provenance.
    /// These take precedence over non-task narrowing facts.
    pub task_locals: HashSet<LocalId>,
    pub non_task_return: bool,
    /// May-alias pairs, expanded transitively in both directions.
    pub aliases: HashMap<LocalId, Vec<LocalId>>,
}

/// Boundary facts supplied from canonical type/declaration metadata. Names here
/// are exact MIR call symbols, not source-name heuristics. OS I/O contracts must
/// retain both effects irrespective of the selected runtime backend.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Contracts {
    pub external: HashMap<String, CallableEffects>,
    pub dynamic: HashMap<Site, DynamicContract>,
    /// Specialize only the library operations whose user hooks are resolved.
    pub(crate) map_calls: HashMap<Site, Hooks>,
    pub(crate) map_hasher_calls: HashMap<BodyKey, HasherCalls>,
    pub ceilings: HashMap<BodyKey, CallableEffects>,
    /// Non-Task drops and scope-exit additional cleanup are
    /// UNKNOWN without a complete contract. Direct Task drops use origin cleanup
    /// instead. AsyncDestroy itself only releases compiler frame state.
    /// On calls/polls/spawns this adds effects and refines default write havoc.
    pub boundaries: HashMap<Site, Boundary>,
    pub values: HashMap<BodyKey, ValueFacts>,
    /// Additional capture/frame/result destructor union for each concrete task.
    /// Missing metadata is UNKNOWN. Visible cleanup MIR is inferred separately.
    /// Some([]) task_writes proves these additional callbacks cannot mutate
    /// caller Task storage; nonempty origin-relative roots conservatively havoc
    /// caller storage unless the drop's own Site supplies mapped caller roots.
    pub task_cleanup: HashMap<BodyKey, Boundary>,
    /// Cleanup of a native factory's returned raw Task handle (e.g. yield_now).
    pub external_cleanup: HashMap<String, Boundary>,
    /// Adapter proof that a DropIfFlag's nearest flag assignment in the SAME
    /// block is ConstBool(false), with no intervening writes. Only DropIfFlag
    /// sites are eligible. Rebuild these proofs after MIR mutation.
    pub inactive_drops: HashSet<Site>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViolationKind {
    CpuWork,
    MissingDynamicCeiling,
    CeilingExceeded { implementation: BodyKey },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    pub site: Site,
    pub span: Option<span::Span>,
    pub effects: CallableEffects,
    pub kind: ViolationKind,
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Report {
    pub callables: HashMap<BodyKey, CallableEffects>,
    /// Destruction-only effects of each concrete async origin.
    pub cleanups: HashMap<BodyKey, Effects>,
    pub violations: Vec<Violation>,
}

// A value may contain a task, including through aggregate wrapping. Tracking its
// originating bodies rather than recursively embedding summaries makes recursive
// task factories and nested Task<Task<T>> a finite monotone fixed point.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Value {
    tasks: BTreeSet<usize>,
    external: Effects,
    unknown: bool,
    external_cleanup: Effects,
    cleanup_may_write: bool,
}

impl Value {
    fn unknown() -> Self {
        Self {
            unknown: true,
            ..Self::default()
        }
    }

    fn union(&mut self, other: &Self) -> bool {
        let before = self.clone();
        self.tasks.extend(&other.tasks);
        self.external = self.external.union(other.external);
        self.unknown |= other.unknown;
        self.external_cleanup = self.external_cleanup.union(other.external_cleanup);
        self.cleanup_may_write |= other.cleanup_may_write;
        *self != before
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Summary {
    execution: Effects,
    /// Execution of this hash implementation with a fresh DefaultHasher.
    map_hash: Effects,
    cleanup: Effects,
    cleanup_may_write: bool,
    returned: Value,
}

struct Inference<'a> {
    mir: &'a Mir,
    contracts: &'a Contracts,
    names: HashMap<&'a str, usize>,
    keys: HashMap<&'a BodyKey, usize>,
    closures: HashMap<u32, Vec<usize>>,
    summaries: Vec<Summary>,
    reads: Option<std::cell::RefCell<Vec<usize>>>,
}

impl Inference<'_> {
    // Record actual summary reads, including latent tasks obtained from
    // another factory, cleanup callbacks and indirect calls.
    fn summary(&self, index: usize) -> &Summary {
        if let Some(reads) = &self.reads {
            reads.borrow_mut().push(index);
        }
        &self.summaries[index]
    }

    fn solve(
        &mut self,
        mut active: Vec<bool>,
        mut readers: Vec<HashSet<usize>>,
    ) -> Vec<HashSet<usize>> {
        let n = self.mir.bodies.len();
        readers.resize_with(n, HashSet::new);
        // Point diagnostics are collected once, after convergence.
        self.reads = Some(Default::default());
        loop {
            let mut updates = Vec::new();
            for (i, dirty) in active.iter_mut().enumerate() {
                if !std::mem::take(dirty) {
                    continue;
                }
                diag::cancel::checkpoint();
                let next = self.body(&self.mir.bodies[i]).summary;
                for dep in self.reads.as_mut().unwrap().get_mut().drain(..) {
                    readers[dep].insert(i);
                }
                if next != self.summaries[i] {
                    updates.push((i, next));
                }
            }
            if updates.is_empty() {
                break;
            }
            // Publish a whole round together, as in the full fixed point.
            // Keep earlier edges: a later round may refine task provenance.
            for (i, next) in updates {
                self.summaries[i] = next;
                for &caller in &readers[i] {
                    active[caller] = true;
                }
            }
        }
        self.reads = None;
        readers
    }
    fn non_task_local(&self, body: &MirBody, local: LocalId) -> bool {
        self.contracts.values.get(&body.key).is_some_and(|facts| {
            facts.non_task_locals.contains(&local) && !facts.task_locals.contains(&local)
        })
    }

    fn non_task_return(&self, body: &MirBody) -> bool {
        self.contracts
            .values
            .get(&body.key)
            .is_some_and(|facts| facts.non_task_return)
    }

    fn boundary_effects(&self, site: &Site, cleanup: bool) -> Effects {
        let Some(boundary) = self.contracts.boundaries.get(site) else {
            return if cleanup {
                Effects::UNKNOWN
            } else {
                Effects::NONE
            };
        };
        self.contract_effects(boundary)
    }

    fn contract_effects(&self, boundary: &Boundary) -> Effects {
        boundary
            .callees
            .iter()
            .fold(boundary.effects, |effects, key| {
                effects.union(
                    self.keys
                        .get(key)
                        .map(|index| self.invoke(*index).0)
                        .unwrap_or(Effects::UNKNOWN),
                )
            })
    }

    fn cleanup(&self, value: &Value) -> Effects {
        value.tasks.iter().fold(
            if value.unknown {
                Effects::UNKNOWN
            } else {
                value.external_cleanup
            },
            |effects, index| effects.union(self.summary(*index).cleanup),
        )
    }

    fn cleanup_may_write(&self, value: &Value) -> bool {
        value.unknown
            || value.cleanup_may_write
            || value
                .tasks
                .iter()
                .any(|index| self.summary(*index).cleanup_may_write)
    }

    fn drive(&self, value: &Value) -> Effects {
        self.execution(value).union(self.cleanup(value))
    }

    /// Union unknown provenance; never overwrite an origin set after alias writes.
    /// A narrowed scalar alias is skipped only after its task referents are found.
    fn havoc(&self, body: &MirBody, site: &Site, locals: &mut HashMap<LocalId, Value>) -> bool {
        let roots = self
            .contracts
            .boundaries
            .get(site)
            .and_then(|b| b.task_writes.as_ref());
        let mut work: Vec<_> = match roots {
            Some(roots) => roots.clone(),
            None => body
                .locals
                .iter()
                .map(|local| local.id)
                .chain(locals.keys().copied())
                .collect(),
        };
        let facts = self.contracts.values.get(&body.key);
        let mut seen = HashSet::new();
        let mut changed = false;
        while let Some(local) = work.pop() {
            diag::cancel::checkpoint();
            if !seen.insert(local) {
                continue;
            }
            if let Some(facts) = facts {
                if let Some(aliases) = facts.aliases.get(&local) {
                    work.extend(aliases);
                }
                work.extend(
                    facts
                        .aliases
                        .iter()
                        .filter_map(|(root, aliases)| aliases.contains(&local).then_some(*root)),
                );
            }
            if !self.non_task_local(body, local) {
                changed |= locals.entry(local).or_default().union(&Value::unknown());
            }
        }
        changed
    }

    fn executes(&self, stmt: &Stmt) -> bool {
        match stmt {
            Stmt::Assign(_, Rvalue::Call { name, .. }) => self
                .names
                .get(name.as_str())
                .is_none_or(|index| self.mir.bodies[*index].async_task.is_none()),
            _ => executes_indirectly(stmt),
        }
    }

    fn execution(&self, value: &Value) -> Effects {
        value.tasks.iter().fold(
            if value.unknown {
                Effects::UNKNOWN
            } else {
                value.external
            },
            |effects, index| effects.union(self.summary(*index).execution),
        )
    }

    fn take(&self, value: &Value) -> Value {
        let mut result = Value {
            unknown: value.unknown || !value.external.is_empty(),
            ..Value::default()
        };
        for index in &value.tasks {
            result.union(&self.summary(*index).returned);
        }
        result
    }

    fn callable(&self, index: usize) -> CallableEffects {
        let summary = self.summary(index);
        if self.mir.bodies[index].async_task.is_some() {
            CallableEffects {
                call: Effects::NONE,
                latent: summary.execution.union(summary.cleanup),
            }
        } else {
            CallableEffects {
                call: summary.execution,
                latent: self.drive(&summary.returned),
            }
        }
    }

    fn invoke(&self, index: usize) -> (Effects, Value) {
        if self.mir.bodies[index].async_task.is_some() {
            let mut value = Value::default();
            value.tasks.insert(index);
            (Effects::NONE, value)
        } else {
            (
                self.summary(index).execution,
                self.summary(index).returned.clone(),
            )
        }
    }

    fn declared(contract: CallableEffects) -> (Effects, Value) {
        (
            contract.call,
            Value {
                external: contract.latent,
                external_cleanup: if contract.latent.is_empty() {
                    Effects::NONE
                } else {
                    Effects::UNKNOWN
                },
                cleanup_may_write: true,
                ..Value::default()
            },
        )
    }

    fn invoke_closure(&self, body: &MirBody, callee: &Operand) -> (Effects, Value) {
        let Some(targets) = crate::queries::closure_call_targets(body, callee) else {
            return Self::declared(CallableEffects::UNKNOWN);
        };
        let mut result = (Effects::NONE, Value::default());
        for target in targets {
            let Some(indices) = self.closures.get(&target.id) else {
                return Self::declared(CallableEffects::UNKNOWN);
            };
            // A closure id must identify its concrete lifted body. If
            // lowering reuses it across instances, require a site contract.
            let [index] = indices.as_slice() else {
                return Self::declared(CallableEffects::UNKNOWN);
            };
            let (effects, value) = self.invoke(*index);
            result.0 = result.0.union(effects);
            result.1.union(&value);
        }
        result
    }

    fn call(&self, body: &MirBody, site: &Site, rvalue: &Rvalue) -> Option<(Effects, Value)> {
        match rvalue {
            Rvalue::Call { args, .. } if self.contracts.map_calls.contains_key(site) => {
                let hooks = &self.contracts.map_calls[site];
                let mut effects = Effects::NONE;
                if let Some(hash) = &hooks.hash {
                    let Some(&index) = self.keys.get(hash) else {
                        return Some(Self::declared(CallableEffects::UNKNOWN));
                    };
                    effects = self.summary(index).map_hash;
                }
                for key in &hooks.callees {
                    let Some(&index) = self.keys.get(key) else {
                        return Some(Self::declared(CallableEffects::UNKNOWN));
                    };
                    effects = effects.union(self.invoke(index).0);
                }
                if hooks.has_callback {
                    effects = effects.union(args.get(2).map_or(Effects::UNKNOWN, |callback| {
                        self.invoke_closure(body, callback).0
                    }));
                }
                Some((effects, Value::default()))
            }
            Rvalue::Call { name, .. } => Some(match self.names.get(name.as_str()) {
                Some(index) => self.invoke(*index),
                None => {
                    let mut declared = Self::declared(
                        self.contracts
                            .external
                            .get(name)
                            .copied()
                            .unwrap_or(CallableEffects::UNKNOWN),
                    );
                    if let Some(cleanup) = self.contracts.external_cleanup.get(name) {
                        declared.1.external_cleanup = self.contract_effects(cleanup);
                        declared.1.cleanup_may_write = cleanup
                            .task_writes
                            .as_ref()
                            .is_none_or(|writes| !writes.is_empty());
                    }
                    declared
                }
            }),
            Rvalue::CallClosure { callee, .. }
            | Rvalue::ParallelFor {
                closure: callee, ..
            } => {
                if let Some(contract) = self.contracts.dynamic.get(site) {
                    return Some(Self::declared(contract.ceiling));
                }
                Some(self.invoke_closure(body, callee))
            }
            Rvalue::InterfaceCall { .. } | Rvalue::VirtualCall { .. } => Some(Self::declared(
                self.contracts
                    .dynamic
                    .get(site)
                    .map(|c| c.ceiling)
                    .unwrap_or(CallableEffects::UNKNOWN),
            )),
            _ => None,
        }
    }

    fn rvalue(
        &self,
        body: &MirBody,
        site: &Site,
        rv: &Rvalue,
        locals: &HashMap<LocalId, Value>,
    ) -> (Effects, Value) {
        if let Some(call) = self.call(body, site, rv) {
            return call;
        }
        match rv {
            Rvalue::AsyncPoll { task } => {
                (self.execution(&operand(locals, task)), Value::default())
            }
            Rvalue::AsyncRun { task, .. } => {
                let value = operand(locals, task);
                // The consuming load+TAKEN release transfers T to the receiver;
                // it invokes no pending/unconsumed-result cleanup callbacks.
                (self.execution(&value), self.take(&value))
            }
            Rvalue::AsyncTake { task, .. } => (Effects::NONE, self.take(&operand(locals, task))),
            Rvalue::Print(_) | Rvalue::Println(_) => (Effects::UNKNOWN, Value::default()),
            Rvalue::ClosureCtor { .. } | Rvalue::AsyncScopeEnter => {
                (Effects::NONE, Value::default())
            }
            Rvalue::EnvLoad { .. }
            | Rvalue::CaptureTake { .. }
            | Rvalue::GlobalLoad { .. }
            | Rvalue::StaticLoad { .. }
            | Rvalue::RawRead { .. }
            | Rvalue::PtrRead { .. } => (Effects::NONE, Value::unknown()),
            _ => {
                let mut value = Value::default();
                for op in mir::walk::rvalue_operands(rv) {
                    value.union(&operand(locals, op));
                }
                (Effects::NONE, value)
            }
        }
    }

    fn body(&self, body: &MirBody) -> BodyResult {
        let blocks = execution_blocks(body, vec![body.entry]);
        let mut normal = self.region(body, &blocks, &HashMap::new(), None);
        // A hash method can also be called outside a map, with an arbitrary
        // Hasher. Keep the normal summary and its dynamic ceilings intact.
        if let Some(calls) = self.contracts.map_hasher_calls.get(&body.key) {
            normal.summary.map_hash = self
                .region(body, &blocks, &HashMap::new(), Some(calls))
                .summary
                .execution;
        }
        if body.async_task.is_some() {
            let roots = body
                .blocks
                .iter()
                .filter_map(|block| match block.term {
                    Terminator::AsyncSuspend { cleanup, .. } => Some(cleanup),
                    _ => None,
                })
                .collect();
            let cleanup = self.region(body, &execution_blocks(body, roots), &normal.locals, None);
            normal.summary.cleanup = cleanup.summary.execution.union(
                self.contracts
                    .task_cleanup
                    .get(&body.key)
                    .map(|b| self.contract_effects(b))
                    .unwrap_or(Effects::UNKNOWN),
            );
            normal.summary.cleanup_may_write = cleanup.may_write_tasks
                || self
                    .contracts
                    .task_cleanup
                    .get(&body.key)
                    .is_none_or(|boundary| {
                        boundary
                            .task_writes
                            .as_ref()
                            .is_none_or(|writes| !writes.is_empty())
                    });
            normal.points.extend(cleanup.points);
        }
        normal
    }

    fn region(
        &self,
        body: &MirBody,
        reachable: &[u32],
        seed: &HashMap<LocalId, Value>,
        hasher: Option<&HasherCalls>,
    ) -> BodyResult {
        let mut result = BodyResult::default();
        let mut locals = seed.clone();
        for local in body.locals.iter().take(body.arg_count) {
            locals.insert(
                local.id,
                if self.non_task_local(body, local.id) {
                    Value::default()
                } else {
                    Value::unknown()
                },
            );
        }
        loop {
            let mut changed = false;
            for &block_id in reachable {
                let block = &body.blocks[block_id as usize];
                for (statement, stmt) in block.stmts.iter().enumerate() {
                    diag::cancel::checkpoint();
                    let site = Site {
                        body: body.key.clone(),
                        block: block_id,
                        statement: statement as u32,
                    };
                    if matches!(stmt, Stmt::DropIfFlag { .. })
                        && self.contracts.inactive_drops.contains(&site)
                    {
                        if self.reads.is_none() {
                            result.points.insert(site, Effects::NONE);
                        }
                        continue;
                    }
                    let task_drop = match stmt {
                        Stmt::Drop(local)
                        | Stmt::DropOld(local)
                        | Stmt::DropIfFlag { local, .. }
                            if self
                                .contracts
                                .values
                                .get(&body.key)
                                .is_some_and(|facts| facts.task_locals.contains(local)) =>
                        {
                            Some(*local)
                        }
                        _ => None,
                    };
                    let cleanup = cleanup_statement(stmt) && task_drop.is_none();
                    let boundary = self.contracts.boundaries.contains_key(&site);
                    let drop_writes = task_drop.is_some_and(|local| {
                        self.cleanup_may_write(&operand(&locals, &Operand::Copy(local)))
                    });
                    if self.executes(stmt) || cleanup || boundary || drop_writes {
                        result.may_write_tasks |=
                            self.contracts.boundaries.get(&site).is_none_or(|b| {
                                b.task_writes
                                    .as_ref()
                                    .is_none_or(|writes| !writes.is_empty())
                            });
                        changed |= self.havoc(body, &site, &mut locals);
                    }
                    let effects = match stmt {
                        Stmt::Assign(dst, rv) => {
                            let (effects, value) = match hasher
                                .and_then(|calls| calls.get(&(block_id, statement as u32)))
                            {
                                Some(key) => self.keys.get(key).map_or_else(
                                    || Self::declared(CallableEffects::UNKNOWN),
                                    |&index| self.invoke(index),
                                ),
                                None => self.rvalue(body, &site, rv, &locals),
                            };
                            if !self.non_task_local(body, *dst) {
                                changed |= locals.entry(*dst).or_default().union(&value);
                            }
                            effects
                        }
                        Stmt::StoreField { base, value, .. }
                        | Stmt::StoreTupleField { base, value, .. } => {
                            let value = operand(&locals, value);
                            if !self.non_task_local(body, *base) {
                                changed |= locals.entry(*base).or_default().union(&value);
                            }
                            Effects::NONE
                        }
                        Stmt::AsyncSpawn(task) => self.drive(&operand(&locals, task)),
                        _ => task_drop
                            .map(|local| self.cleanup(&operand(&locals, &Operand::Copy(local))))
                            .unwrap_or_default(),
                    }
                    .union(self.boundary_effects(&site, cleanup));
                    if self.reads.is_none() {
                        result
                            .points
                            .entry(site)
                            .and_modify(|e| *e = e.union(effects))
                            .or_insert(effects);
                    }
                    result.summary.execution = result.summary.execution.union(effects);
                }
                match &block.term {
                    Terminator::Return(Some(op)) => {
                        let value = if self.non_task_return(body) {
                            Value::default()
                        } else {
                            operand(&locals, op)
                        };
                        result.summary.returned.union(&value);
                    }
                    Terminator::AsyncSuspend { initial: false, .. } => {
                        result.summary.execution = result.summary.execution.union(Effects::SUSPEND);
                        if self.reads.is_none() {
                            result.points.insert(
                                Site {
                                    body: body.key.clone(),
                                    block: block_id,
                                    statement: block.stmts.len() as u32,
                                },
                                Effects::SUSPEND,
                            );
                        }
                    }
                    _ => {}
                }
                let site = Site {
                    body: body.key.clone(),
                    block: block_id,
                    statement: block.stmts.len() as u32,
                };
                // The terminator releases compiler frame state. User callbacks
                // are explicit cleanup MIR or task_cleanup metadata.
                if self.contracts.boundaries.contains_key(&site) {
                    result.may_write_tasks |= self.contracts.boundaries[&site]
                        .task_writes
                        .as_ref()
                        .is_none_or(|writes| !writes.is_empty());
                    changed |= self.havoc(body, &site, &mut locals);
                    let effects = self.boundary_effects(&site, false);
                    result.summary.execution = result.summary.execution.union(effects);
                    if self.reads.is_none() {
                        result
                            .points
                            .entry(site)
                            .and_modify(|e| *e = e.union(effects))
                            .or_insert(effects);
                    }
                }
            }
            if !changed {
                break;
            }
        }
        result.locals = locals;
        result
    }
}

fn executes_indirectly(stmt: &Stmt) -> bool {
    matches!(
        stmt,
        Stmt::AsyncSpawn(_)
            | Stmt::AsyncScopeExit(_)
            | Stmt::Assign(
                _,
                Rvalue::CallClosure { .. }
                    | Rvalue::InterfaceCall { .. }
                    | Rvalue::VirtualCall { .. }
                    | Rvalue::ParallelFor { .. }
                    | Rvalue::AsyncPoll { .. }
                    | Rvalue::AsyncRun { .. },
            )
    )
}

pub(crate) fn needs_boundary(stmt: &Stmt) -> bool {
    executes_indirectly(stmt)
        || cleanup_statement(stmt)
        || matches!(stmt, Stmt::Assign(_, Rvalue::Call { .. }))
}

fn cleanup_statement(stmt: &Stmt) -> bool {
    matches!(
        stmt,
        Stmt::Drop(_) | Stmt::DropOld(_) | Stmt::DropIfFlag { .. } | Stmt::AsyncScopeExit(_)
    )
}

fn operand(locals: &HashMap<LocalId, Value>, op: &Operand) -> Value {
    match op {
        Operand::Copy(local) | Operand::Move(local) => {
            locals.get(local).cloned().unwrap_or_default()
        }
        Operand::Const(..) => Value::default(),
    }
}

#[derive(Default)]
struct BodyResult {
    summary: Summary,
    points: HashMap<Site, Effects>,
    locals: HashMap<LocalId, Value>,
    may_write_tasks: bool,
}

/// Execution follows resumptions; destruction-only edges have their own summary.
fn execution_blocks(body: &MirBody, roots: Vec<u32>) -> Vec<u32> {
    let mut seen = BTreeSet::new();
    let mut work = roots;
    while let Some(block) = work.pop() {
        diag::cancel::checkpoint();
        if !seen.insert(block) {
            continue;
        }
        match body.blocks[block as usize].term {
            Terminator::AsyncSuspend { resume, .. } => work.push(resume),
            _ => work.extend(crate::cfg::successors(&body.blocks[block as usize])),
        }
    }
    seen.into_iter().collect()
}

/// The reverse graph records actual reads, including cleanup callbacks and
/// latent task origins. Keep indices private to a single concrete layout.
#[derive(Default)]
pub struct EffectCache {
    // Valid only for unchanged MIR. Declared ceilings are still checked on every build.
    no_point_checks: HashSet<BodyKey>,
    layout: Vec<(String, BodyKey)>,
    contracts: Contracts,
    summaries: Vec<Summary>,
    readers: Vec<HashSet<usize>>,
    pub hits: usize,
}

impl EffectCache {
    pub(crate) fn aliases(
        &self,
        body: &MirBody,
        valid: &HashSet<String>,
    ) -> Option<&HashMap<LocalId, Vec<LocalId>>> {
        if !valid.contains(&body.name) {
            return None;
        }
        Some(&self.contracts.values.get(&body.key)?.aliases)
    }
    // A warm frontend may instantiate additional generic bodies. Embed the
    // previous graph injectively and remap both task origins and reader edges.
    // Removed or rebound symbols still require a fresh solve.
    fn align(&mut self, inf: &Inference<'_>) -> Option<Vec<bool>> {
        let bodies = &inf.mir.bodies;
        if self.layout.len() > bodies.len()
            || inf.names.len() != bodies.len()
            || inf.keys.len() != bodies.len()
        {
            return None;
        }
        let mut map = Vec::with_capacity(bodies.len());
        let mut seen = vec![false; bodies.len()];
        for (name, key) in &self.layout {
            let &i = inf.names.get(name.as_str())?;
            if &bodies[i].key != key || std::mem::replace(&mut seen[i], true) {
                return None;
            }
            map.push(i);
        }
        if map.iter().copied().ne(0..map.len()) {
            let mut summaries = vec![Summary::default(); bodies.len()];
            let mut readers = vec![HashSet::new(); bodies.len()];
            for (i, mut summary) in self.summaries.drain(..).enumerate() {
                summary.returned.tasks = summary.returned.tasks.iter().map(|&j| map[j]).collect();
                summaries[map[i]] = summary;
                readers[map[i]] = self.readers[i].drain().map(|j| map[j]).collect();
            }
            self.summaries = summaries;
            self.readers = readers;
        }
        self.summaries.resize_with(bodies.len(), Summary::default);
        self.readers.resize_with(bodies.len(), HashSet::new);
        Some(seen)
    }
    fn restore(&mut self, inf: &mut Inference<'_>, valid: &HashSet<String>) -> Vec<bool> {
        let bodies = &inf.mir.bodies;
        self.hits = 0;
        if valid.is_empty() {
            self.readers.clear();
            return vec![true; bodies.len()];
        }
        let Some(existing) = self.align(inf) else {
            self.readers.clear();
            return vec![true; bodies.len()];
        };
        let old = &self.contracts;
        let new = inf.contracts;
        // An absent target previously used its external or UNKNOWN contract.
        // There is no reader edge for that lookup in the old graph.
        let grew = self.layout.len() != bodies.len();
        let resolves_new = |boundary: &Boundary| {
            grew && boundary
                .callees
                .iter()
                .any(|key| inf.keys.get(key).is_some_and(|&i| !existing[i]))
        };
        if old.external != new.external
            || old.external_cleanup != new.external_cleanup
            || new.external_cleanup.values().any(resolves_new)
        {
            self.readers.clear();
            return vec![true; bodies.len()];
        }
        let mut changed = HashSet::new();
        if grew {
            for (site, boundary) in &new.boundaries {
                if resolves_new(boundary) {
                    changed.insert(&site.body);
                }
            }
            for (key, boundary) in &new.task_cleanup {
                if resolves_new(boundary) {
                    changed.insert(key);
                }
            }
        }
        for (site, prior) in &old.boundaries {
            if new.boundaries.get(site) != Some(prior) {
                changed.insert(&site.body);
            }
        }
        for site in new.boundaries.keys() {
            if !old.boundaries.contains_key(site) {
                changed.insert(&site.body);
            }
        }
        for site in old.dynamic.keys().chain(new.dynamic.keys()) {
            if old.dynamic.get(site) != new.dynamic.get(site) {
                changed.insert(&site.body);
            }
        }
        for site in old.map_calls.keys().chain(new.map_calls.keys()) {
            if old.map_calls.get(site) != new.map_calls.get(site) {
                changed.insert(&site.body);
            }
        }
        for key in old
            .map_hasher_calls
            .keys()
            .chain(new.map_hasher_calls.keys())
        {
            if old.map_hasher_calls.get(key) != new.map_hasher_calls.get(key) {
                changed.insert(key);
            }
        }
        for site in old.inactive_drops.symmetric_difference(&new.inactive_drops) {
            changed.insert(&site.body);
        }
        let mut dirty = vec![false; bodies.len()];
        let mut work = Vec::new();
        for (i, b) in bodies.iter().enumerate() {
            if !existing[i]
                || !valid.contains(&b.name)
                || (grew
                    && b.blocks.iter().flat_map(|bb| &bb.stmts).any(|s| match s {
                        Stmt::Assign(_, Rvalue::Call { name, .. }) => {
                            inf.names.get(name.as_str()).is_some_and(|&j| !existing[j])
                        }
                        Stmt::Assign(
                            _,
                            Rvalue::CallClosure { .. } | Rvalue::ParallelFor { .. },
                        ) => true,
                        _ => false,
                    }))
                || changed.contains(&b.key)
                || old.values.get(&b.key) != new.values.get(&b.key)
                || old.task_cleanup.get(&b.key) != new.task_cleanup.get(&b.key)
                || old.ceilings.get(&b.key) != new.ceilings.get(&b.key)
            {
                dirty[i] = true;
                work.push(i);
            }
        }
        while let Some(i) = work.pop() {
            for &reader in &self.readers[i] {
                if !std::mem::replace(&mut dirty[reader], true) {
                    work.push(reader);
                }
            }
        }
        for (i, summary) in self.summaries.drain(..).enumerate() {
            if !dirty[i] {
                inf.summaries[i] = summary;
                self.hits += 1;
            }
            self.readers[i].retain(|&j| !dirty[j]);
        }
        dirty
    }
}
/// 'valid' must identify unchanged post-drop MIR with stable call bindings.
/// Supply an empty set on a new project, failed request or incompatible edit.
pub fn analyze_cached(
    mir: &Mir,
    contracts: Contracts,
    valid: &HashSet<String>,
    cache: &mut EffectCache,
) -> Report {
    let report = analyze_inner(mir, &contracts, Some((cache, valid)));
    cache.contracts = contracts;
    report
}
/// Infer to a least fixed point, then check CPU work and declared ceilings.
pub fn analyze(mir: &Mir, contracts: &Contracts) -> Report {
    analyze_inner(mir, contracts, None)
}
fn analyze_inner(
    mir: &Mir,
    contracts: &Contracts,
    mut cache: Option<(&mut EffectCache, &HashSet<String>)>,
) -> Report {
    let mut inference = Inference {
        mir,
        contracts,
        names: HashMap::new(),
        keys: HashMap::new(),
        closures: HashMap::new(),
        summaries: vec![Summary::default(); mir.bodies.len()],
        reads: None,
    };
    for (index, body) in mir.bodies.iter().enumerate() {
        inference.names.insert(&body.name, index);
        inference.keys.insert(&body.key, index);
        if let Some(id) = body.closure {
            inference.closures.entry(id).or_default().push(index);
        }
    }
    let (active, readers) = if let Some((c, valid)) = &mut cache {
        (
            c.restore(&mut inference, valid),
            std::mem::take(&mut c.readers),
        )
    } else {
        (vec![true; mir.bodies.len()], Vec::new())
    };
    let readers = inference.solve(active, readers);
    if cfg!(test) || std::env::var_os("TN_VERIFY_SEMANTIC_CACHE").is_some() {
        let solved = std::mem::replace(
            &mut inference.summaries,
            vec![Summary::default(); mir.bodies.len()],
        );
        loop {
            let next: Vec<_> = mir
                .bodies
                .iter()
                .map(|b| inference.body(b).summary)
                .collect();
            if next == inference.summaries {
                break;
            }
            inference.summaries = next;
        }
        assert_eq!(solved, inference.summaries);
    }
    let mut report = Report::default();
    let mut no_point_checks = HashSet::new();
    let dynamic_bodies: HashSet<_> = contracts.dynamic.keys().map(|site| &site.body).collect();
    for (index, body) in mir.bodies.iter().enumerate() {
        diag::cancel::checkpoint();
        let effects = inference.callable(index);
        report.callables.insert(body.key.clone(), effects);
        if body.async_task.is_some() {
            report
                .cleanups
                .insert(body.key.clone(), inference.summaries[index].cleanup);
        }
        let known_empty = cache.as_ref().is_some_and(|(c, valid)| {
            valid.contains(&body.name) && c.no_point_checks.contains(&body.key)
        });
        if dynamic_bodies.contains(&body.key)
            || (!known_empty
                && body.blocks.iter().flat_map(|b| &b.stmts).any(|stmt| {
                    matches!(
                        stmt,
                        Stmt::ParallelEnter { .. }
                            | Stmt::Assign(
                                _,
                                Rvalue::ParallelFor { .. }
                                    | Rvalue::InterfaceCall { .. }
                                    | Rvalue::VirtualCall { .. }
                            )
                    )
                }))
        {
            check_body(&inference, body, &mut report);
        } else if cache.is_some() {
            no_point_checks.insert(body.key.clone());
        }
        if contracts
            .ceilings
            .get(&body.key)
            .is_some_and(|ceiling| effects.exceeds(*ceiling))
        {
            let site = Site {
                body: body.key.clone(),
                block: body.entry,
                statement: 0,
            };
            report.violations.push(Violation {
                span: site_span(body, &site),
                site,
                effects,
                kind: ViolationKind::CeilingExceeded {
                    implementation: body.key.clone(),
                },
            });
        }
    }
    report.violations.sort_by(|a, b| {
        (
            &a.site.body.path,
            a.site.body.substs_fp,
            a.site.block,
            a.site.statement,
        )
            .cmp(&(
                &b.site.body.path,
                b.site.body.substs_fp,
                b.site.block,
                b.site.statement,
            ))
    });
    if let Some((c, _)) = cache {
        c.no_point_checks = no_point_checks;
        c.layout = mir
            .bodies
            .iter()
            .map(|b| (b.name.clone(), b.key.clone()))
            .collect();
        c.summaries = inference.summaries;
        c.readers = readers;
    }
    report
}

fn check_body(inference: &Inference<'_>, body: &MirBody, report: &mut Report) {
    let cpu = cpu_points(body);
    // Point effects are consumed only at CPU and pooled execution sites.
    let result = (!cpu.is_empty()
        || body
            .blocks
            .iter()
            .flat_map(|b| &b.stmts)
            .any(|s| matches!(s, Stmt::Assign(_, Rvalue::ParallelFor { .. }))))
    .then(|| inference.body(body));
    for block_id in crate::cfg::reachable(body) {
        let block = &body.blocks[block_id as usize];
        for statement in 0..=block.stmts.len() {
            diag::cancel::checkpoint();
            let site = Site {
                body: body.key.clone(),
                block: block_id,
                statement: statement as u32,
            };
            if matches!(block.stmts.get(statement), Some(Stmt::DropIfFlag { .. }))
                && inference.contracts.inactive_drops.contains(&site)
            {
                continue;
            }
            let effect = result
                .as_ref()
                .and_then(|r| r.points.get(&site))
                .copied()
                .unwrap_or_default();
            let rv = match block.stmts.get(statement) {
                Some(Stmt::Assign(_, rv)) => Some(rv),
                _ => None,
            };
            let pooled = matches!(rv, Some(Rvalue::ParallelFor { .. }));
            if (cpu.contains(&(block_id, statement as u32)) || pooled) && !effect.is_empty() {
                report.violations.push(Violation {
                    span: site_span(body, &site),
                    site: site.clone(),
                    effects: CallableEffects {
                        call: effect,
                        latent: Effects::NONE,
                    },
                    kind: ViolationKind::CpuWork,
                });
            }
            if matches!(
                rv,
                Some(Rvalue::InterfaceCall { .. } | Rvalue::VirtualCall { .. })
            ) && !inference.contracts.dynamic.contains_key(&site)
            {
                report.violations.push(Violation {
                    span: site_span(body, &site),
                    site: site.clone(),
                    effects: CallableEffects::UNKNOWN,
                    kind: ViolationKind::MissingDynamicCeiling,
                });
            }
            if let Some(contract) = inference.contracts.dynamic.get(&site) {
                for key in &contract.implementations {
                    let actual = inference
                        .keys
                        .get(key)
                        .map(|index| inference.callable(*index))
                        .unwrap_or(CallableEffects::UNKNOWN);
                    if actual.exceeds(contract.ceiling) {
                        report.violations.push(Violation {
                            span: site_span(body, &site),
                            site: site.clone(),
                            effects: actual,
                            kind: ViolationKind::CeilingExceeded {
                                implementation: key.clone(),
                            },
                        });
                    }
                }
            }
        }
    }
}

/// Follow CFG points from each CPU enter until its matching exit. This handles
/// outlined loop blocks, nested regions and early exits without block-order assumptions.
fn cpu_points(body: &MirBody) -> HashSet<(u32, u32)> {
    let mut points = HashSet::new();
    let reachable = crate::cfg::reachable(body);
    let limit = body
        .blocks
        .iter()
        .flat_map(|b| &b.stmts)
        .filter(|s| matches!(s, Stmt::ParallelEnter { .. }))
        .count()
        + 1;
    for block_id in reachable {
        for (statement, stmt) in body.blocks[block_id as usize].stmts.iter().enumerate() {
            if !matches!(stmt, Stmt::ParallelEnter { .. }) {
                continue;
            }
            let mut work = vec![(block_id, statement as u32 + 1, 1usize)];
            let mut seen = HashSet::new();
            while let Some((block_id, statement, mut depth)) = work.pop() {
                diag::cancel::checkpoint();
                if !seen.insert((block_id, statement, depth)) {
                    continue;
                }
                let block = &body.blocks[block_id as usize];
                match block.stmts.get(statement as usize) {
                    Some(Stmt::ParallelEnter { .. }) => depth = (depth + 1).min(limit),
                    Some(Stmt::ParallelExit) => {
                        depth -= 1;
                        if depth == 0 {
                            continue;
                        }
                    }
                    _ => {}
                }
                points.insert((block_id, statement));
                if (statement as usize) < block.stmts.len() {
                    work.push((block_id, statement + 1, depth));
                } else {
                    work.extend(
                        crate::cfg::successors(block)
                            .into_iter()
                            .map(|next| (next, 0, depth)),
                    );
                }
            }
        }
    }
    points
}

fn site_span(body: &MirBody, site: &Site) -> Option<span::Span> {
    let block = &body.blocks[site.block as usize];
    if let Some(Stmt::Assign(_, Rvalue::Call { span, .. })) =
        block.stmts.get(site.statement as usize)
    {
        return Some(*span);
    }
    block.stmts[..(site.statement as usize).min(block.stmts.len())]
        .iter()
        .rev()
        .find_map(|stmt| match stmt {
            Stmt::Loc(span, _) => Some(*span),
            _ => None,
        })
        .or_else(|| {
            body.blocks
                .iter()
                .flat_map(|block| &block.stmts)
                .find_map(|stmt| match stmt {
                    Stmt::Loc(span, _) if span.lo != span.hi => Some(*span),
                    _ => None,
                })
        })
        .or_else(|| {
            body.locals
                .iter()
                .find(|local| local.span.lo != local.span.hi)
                .map(|local| local.span)
        })
}

#[cfg(test)]
mod tests;
