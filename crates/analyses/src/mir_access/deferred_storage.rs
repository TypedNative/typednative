//! Canonical immediate and returned-Task storage effects, per concrete MIR body.
use super::*;
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone, Default, PartialEq, Eq)]
struct TaskEffects {
    storage: BTreeSet<alias::StorageEffect>,
    params: BTreeSet<usize>,
    captures: BTreeSet<usize>,
    unknown: bool,
}

impl TaskEffects {
    fn unknown() -> Self {
        Self {
            unknown: true,
            ..Self::default()
        }
    }
    fn join(&mut self, other: &Self) {
        self.storage.extend(&other.storage);
        self.params.extend(&other.params);
        self.captures.extend(&other.captures);
        self.unknown |= other.unknown;
    }
    fn unresolved(&self) -> bool {
        self.unknown || !self.params.is_empty() || !self.captures.is_empty()
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
struct Summary {
    // Executing this body, not constructing an async body's cold frame.
    execution: TaskEffects,
    // Executing the Task carried by its logical return value.
    returned: TaskEffects,
}

#[derive(Default)]
struct BodyFacts {
    summary: Summary,
    sites: Vec<Vec<TaskEffects>>,
}

#[derive(Default)]
pub(super) struct Analysis {
    bodies: HashMap<mir::BodyKey, BodyFacts>,
}

type Values = HashMap<LocalId, TaskEffects>;

fn operand(values: &Values, op: &Operand) -> TaskEffects {
    operand_local(op)
        .and_then(|id| values.get(&id))
        .cloned()
        .unwrap_or_default()
}

fn instantiate(
    fx: &TaskEffects,
    args: &[Operand],
    captures: &[Option<LocalId>],
    values: &Values,
) -> TaskEffects {
    let mut result = TaskEffects {
        storage: fx.storage.clone(),
        unknown: fx.unknown,
        ..TaskEffects::default()
    };
    for index in &fx.params {
        match args.get(*index) {
            Some(arg) => result.join(&operand(values, arg)),
            None => result.unknown = true,
        }
    }
    for index in &fx.captures {
        match captures.get(*index).copied().flatten() {
            Some(local) => result.join(&operand(values, &Operand::Copy(local))),
            None => result.unknown = true,
        }
    }
    result
}

struct Query<'a> {
    mir: &'a Mir,
    names: HashMap<&'a str, usize>,
    closures: HashMap<u32, usize>,
    cx: &'a ty::TyCtx,
    tables: &'a ty::TypeTables,
}

impl Query<'_> {
    fn call(
        &self,
        index: usize,
        args: &[Operand],
        captures: &[Option<LocalId>],
        values: &Values,
        summaries: &HashMap<mir::BodyKey, Summary>,
    ) -> (TaskEffects, TaskEffects) {
        let body = &self.mir.bodies[index];
        let summary = &summaries[&body.key];
        if body.async_task.is_some() {
            (
                TaskEffects::default(),
                instantiate(&summary.execution, args, captures, values),
            )
        } else {
            (
                instantiate(&summary.execution, args, captures, values),
                instantiate(&summary.returned, args, captures, values),
            )
        }
    }

    fn body(&self, body: &mir::MirBody, summaries: &HashMap<mir::BodyKey, Summary>) -> BodyFacts {
        let holds: HashSet<_> = body
            .locals
            .iter()
            .filter(|l| contains_task(self.cx, self.tables, l.ty, 0))
            .map(|l| l.id)
            .collect();
        let mut values = Values::new();
        for (index, local) in body.locals.iter().take(body.arg_count).enumerate() {
            if holds.contains(&local.id) {
                values.insert(
                    local.id,
                    TaskEffects {
                        params: BTreeSet::from([index]),
                        ..TaskEffects::default()
                    },
                );
            }
        }
        let mut facts = BodyFacts {
            sites: body
                .blocks
                .iter()
                .map(|b| vec![TaskEffects::default(); b.stmts.len()])
                .collect(),
            ..BodyFacts::default()
        };
        let mut blocks = cfg::reachable(body);
        let order = cfg::execution_order(body);
        blocks.sort_by_key(|b| order[*b as usize]);
        loop {
            diag::cancel::checkpoint();
            let before = values.clone();
            for block_id in &blocks {
                let block = &body.blocks[*block_id as usize];
                for (index, stmt) in block.stmts.iter().enumerate() {
                    let mut execution = TaskEffects::default();
                    let mut external_call = false;
                    match stmt {
                        Stmt::GlobalStore { def, .. } => {
                            execution
                                .storage
                                .insert(alias::StorageEffect::write(ReadTarget::Global(*def)));
                        }
                        Stmt::StaticStore { id, .. } => {
                            execution
                                .storage
                                .insert(alias::StorageEffect::write(ReadTarget::Static(id.def)));
                        }
                        Stmt::Assign(dst, rv) => {
                            let mut result = TaskEffects::default();
                            match rv {
                                Rvalue::Call { name, args, .. } => {
                                    if let Some(callee) = self.names.get(name.as_str()) {
                                        (execution, result) =
                                            self.call(*callee, args, &[], &values, summaries);
                                    } else {
                                        execution = TaskEffects::unknown();
                                        external_call = true;
                                        if holds.contains(dst) {
                                            result = TaskEffects::unknown();
                                        }
                                    }
                                }
                                Rvalue::CallClosure { callee, args, .. } => {
                                    match queries::closure_call_targets(body, callee) {
                                        Some(targets) if !targets.is_empty() => {
                                            for target in targets {
                                                if let Some(callee) = self.closures.get(&target.id)
                                                {
                                                    let (call, returned) = self.call(
                                                        *callee,
                                                        args,
                                                        &target.captures,
                                                        &values,
                                                        summaries,
                                                    );
                                                    execution.join(&call);
                                                    result.join(&returned);
                                                } else {
                                                    execution.unknown = true;
                                                    result.unknown = true;
                                                }
                                            }
                                        }
                                        _ => {
                                            execution.unknown = true;
                                            result.unknown = true;
                                        }
                                    }
                                }
                                Rvalue::VirtualCall { .. } | Rvalue::InterfaceCall { .. } => {
                                    execution.unknown = true;
                                    result.unknown = holds.contains(dst);
                                }
                                Rvalue::AsyncRun { task, .. } | Rvalue::AsyncPoll { task } => {
                                    execution = operand(&values, task);
                                    if holds.contains(dst) {
                                        result.unknown = true;
                                    }
                                }
                                Rvalue::EnvLoad { index, .. }
                                | Rvalue::CaptureTake { index, .. } => {
                                    if holds.contains(dst) {
                                        result.captures.insert(*index as usize);
                                    }
                                }
                                Rvalue::EnvAddr { index, .. } => {
                                    result.captures.insert(*index as usize);
                                }
                                Rvalue::Use(op) => {
                                    result = operand(&values, op);
                                }
                                Rvalue::AddressOf(_)
                                | Rvalue::AccessRef { .. }
                                | Rvalue::PlaceAddr { .. }
                                | Rvalue::PtrToInt { .. }
                                | Rvalue::IntToPtr { .. } => {
                                    for op in mir::walk::rvalue_operands(rv) {
                                        result.join(&operand(&values, op));
                                    }
                                }
                                Rvalue::Field(..)
                                | Rvalue::TupleField { .. }
                                | Rvalue::MoveField { .. }
                                | Rvalue::MovePayload { .. }
                                | Rvalue::Payload { .. }
                                | Rvalue::Index(..)
                                | Rvalue::StructCtor { .. }
                                | Rvalue::TupleCtor { .. }
                                | Rvalue::ArrayCtor { .. } => {
                                    if holds.contains(dst) {
                                        for op in mir::walk::rvalue_operands(rv) {
                                            result.join(&operand(&values, op));
                                        }
                                    }
                                }
                                Rvalue::GlobalLoad { def, by_move, .. } => {
                                    execution.storage.insert(alias::StorageEffect::of_access(
                                        ReadTarget::Global(*def),
                                        *by_move,
                                    ));
                                    result.unknown = holds.contains(dst);
                                }
                                Rvalue::StaticLoad { id, by_move, .. } => {
                                    execution.storage.insert(alias::StorageEffect::of_access(
                                        ReadTarget::Static(id.def),
                                        *by_move,
                                    ));
                                    result.unknown = holds.contains(dst);
                                }
                                Rvalue::StorageAddr { target } => {
                                    let target = match target {
                                        mir::StorageRef::Global(g) => ReadTarget::Global(g.decl),
                                        mir::StorageRef::Static(id) => ReadTarget::Static(id.def),
                                    };
                                    execution
                                        .storage
                                        .insert(alias::StorageEffect::of_access(target, false));
                                }
                                _ => {
                                    result.unknown = holds.contains(dst);
                                }
                            }
                            values.entry(*dst).or_default().join(&result);
                        }
                        Stmt::StoreField { base, value, .. }
                        | Stmt::StoreTupleField { base, value, .. } => {
                            let result = operand(&values, value);
                            values.entry(*base).or_default().join(&result);
                        }
                        Stmt::AsyncSpawn(task) => execution = operand(&values, task),
                        _ => {}
                    }
                    facts.sites[*block_id as usize][index].join(&execution);
                    // Preserve the existing named-body storage contract: an external
                    // call remains an unknown barrier at its own site. It does not
                    // invent named StorageIds in a wrapper's transitive summary.
                    if external_call {
                        execution.unknown = false;
                    }
                    facts.summary.execution.join(&execution);
                }
                if let Terminator::Return(Some(op)) = &block.term {
                    if contains_task(self.cx, self.tables, body.ret, 0) {
                        facts.summary.returned.join(&operand(&values, op));
                    }
                }
            }
            if values == before {
                break;
            }
        }
        facts
    }
}

pub(super) fn analyze(mir: &Mir, cx: &ty::TyCtx, tables: &ty::TypeTables) -> Analysis {
    if !mir
        .bodies
        .iter()
        .any(|b| b.access.iter().any(|a| a.storage.is_some()))
    {
        return Analysis::default();
    }
    let query = Query {
        mir,
        cx,
        tables,
        names: mir
            .bodies
            .iter()
            .enumerate()
            .filter(|(_, b)| b.closure.is_none())
            .map(|(i, b)| (b.name.as_str(), i))
            .collect(),
        closures: mir
            .bodies
            .iter()
            .enumerate()
            .filter_map(|(i, b)| b.closure.map(|id| (id, i)))
            .collect(),
    };
    let mut summaries: HashMap<_, _> = mir
        .bodies
        .iter()
        .map(|b| (b.key.clone(), Summary::default()))
        .collect();
    loop {
        diag::cancel::checkpoint();
        let snapshot = summaries.clone();
        let mut report = Analysis::default();
        for body in &mir.bodies {
            let facts = query.body(body, &snapshot);
            summaries.insert(body.key.clone(), facts.summary.clone());
            report.bodies.insert(body.key.clone(), facts);
        }
        if summaries == snapshot {
            return report;
        }
    }
}

// Each scope owns pending storage effects until its own join. A nested join
// removes only its own handle; CFG joins retain effects from either path.
type Scopes = BTreeMap<LocalId, TaskEffects>;
fn transfer(scopes: &mut Scopes, stmt: &Stmt, execution: &TaskEffects) {
    match stmt {
        Stmt::Assign(local, Rvalue::AsyncScopeEnter) => {
            scopes.insert(*local, TaskEffects::default());
        }
        Stmt::AsyncSpawn(_) => {
            if let Some(mut entry) = scopes.last_entry() {
                entry.get_mut().join(execution);
            }
        }
        Stmt::AsyncScopeExit(op) => {
            if let Some(local) = operand_local(op) {
                scopes.remove(&local);
            }
        }
        _ => {}
    }
}

pub(super) fn check(
    body: &mir::MirBody,
    accesses: &[Access],
    analysis: &Analysis,
    defs: &DefTable,
    errors: &mut Vec<Diagnostic>,
) {
    if !accesses.iter().any(|a| a.storage.is_some()) {
        return;
    }
    let Some(facts) = analysis.bodies.get(&body.key) else {
        return;
    };
    let mut entries: Vec<Option<Scopes>> = vec![None; body.blocks.len()];
    entries[body.entry as usize] = Some(Scopes::new());
    let mut work = VecDeque::from([body.entry]);
    while let Some(block) = work.pop_front() {
        diag::cancel::checkpoint();
        let mut scopes = entries[block as usize].clone().unwrap_or_default();
        for (stmt, fx) in body.blocks[block as usize]
            .stmts
            .iter()
            .zip(&facts.sites[block as usize])
        {
            transfer(&mut scopes, stmt, fx);
        }
        for next in cfg::successors(&body.blocks[block as usize]) {
            let entry = &mut entries[next as usize];
            let mut joined = entry.clone().unwrap_or_default();
            for (scope, fx) in &scopes {
                joined.entry(*scope).or_default().join(fx);
            }
            if entry.as_ref() != Some(&joined) {
                *entry = Some(joined);
                work.push_back(next);
            }
        }
    }
    let mut reported = HashSet::new();
    for (block, entry) in entries.into_iter().enumerate() {
        let Some(mut scopes) = entry else {
            continue;
        };
        let stmts = &body.blocks[block].stmts;
        for index in 0..=stmts.len() {
            let mut fx = facts.sites[block].get(index).cloned().unwrap_or_default();
            for pending in scopes.values() {
                fx.join(pending);
            }
            // Direct loads/stores are diagnosed by the existing statement check;
            // this query adds call/drive effects and pending scope exclusions.
            let own = matches!(
                stmts.get(index),
                Some(
                    Stmt::GlobalStore { .. }
                        | Stmt::StaticStore { .. }
                        | Stmt::Assign(
                            _,
                            Rvalue::GlobalLoad { .. }
                                | Rvalue::StaticLoad { .. }
                                | Rvalue::StorageAddr { .. }
                        )
                )
            );
            if own {
                fx = TaskEffects::default();
                for pending in scopes.values() {
                    fx.join(pending);
                }
            }
            for (id, access) in accesses.iter().enumerate() {
                let Some(target) = access.storage else {
                    continue;
                };
                if active_at(access, (block as u32, index as u32))
                    && (fx.unresolved()
                        || fx.storage.iter().any(|e| {
                            e.target == target && storage_effect_conflicts(access.kind, e.kind)
                        }))
                    && reported.insert(id)
                {
                    errors.push(storage_conflict(defs, target,
                        format!("task or call may conflict with an active access to program storage `{}`", storage_name(defs, target)),
                        "execution overlaps this access", access.span, None));
                }
            }
            if let Some(stmt) = stmts.get(index) {
                transfer(&mut scopes, stmt, &facts.sites[block][index]);
            }
        }
    }
}
