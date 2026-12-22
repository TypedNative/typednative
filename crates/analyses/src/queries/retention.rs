//! Non-return retention, using the return-alias transfer functions of Phase 23.
use super::*;

#[derive(Default)]
pub struct RetentionMap {
    functions: HashMap<DefId, BTreeSet<usize>>,
    instances: HashMap<String, BTreeSet<usize>>,
    closures: HashMap<u32, ClosureRet>,
    dynamic: HashMap<(ty::TyId, u32, bool), Vec<DefId>>,
}

impl RetentionMap {
    pub fn may_retain(&self, body: &MirBody, call: &Rvalue, index: usize) -> bool {
        match call {
            Rvalue::Call { name, .. } => {
                self.instances.get(name).is_none_or(|s| s.contains(&index))
            }
            Rvalue::CallClosure { callee, .. } => {
                closure_call_targets(body, callee).is_none_or(|targets| {
                    targets.iter().any(|t| {
                        self.closures
                            .get(&t.id)
                            .is_none_or(|r| r.params.contains(&index))
                    })
                })
            }
            Rvalue::VirtualCall { recv, slot, .. } => {
                self.dynamic_may_retain(body, recv, *slot, false, index + 1)
            }
            Rvalue::InterfaceCall { recv, slot, .. } => {
                self.dynamic_may_retain(body, recv, *slot, true, index + 1)
            }
            _ => true,
        }
    }

    fn dynamic_may_retain(
        &self,
        body: &MirBody,
        recv: &Operand,
        slot: u32,
        interface: bool,
        index: usize,
    ) -> bool {
        operand_local(recv)
            .and_then(|local| body.locals.iter().find(|l| l.id == local))
            .and_then(|local| self.dynamic.get(&(local.ty, slot, interface)))
            .is_none_or(|targets| {
                targets.iter().any(|target| {
                    self.functions
                        .get(target)
                        .is_none_or(|params| params.contains(&index))
                })
            })
    }
}

/// An unknown target retains all arguments. Known bodies grow their summaries
/// monotonically; returning a loan is deliberately not a retention sink.
pub fn retention_params(mir: &Mir, cx: &ty::TyCtx, tables: &ty::TypeTables) -> RetentionMap {
    let aliases = return_loan_params(mir);
    let mut result = RetentionMap::default();
    for body in &mir.bodies {
        diag::cancel::checkpoint();
        if let Some(id) = body.closure {
            result.closures.entry(id).or_default();
        } else {
            result.functions.entry(body.owner).or_default();
            result.instances.entry(body.name.clone()).or_default();
        }
        for stmt in body.blocks.iter().flat_map(|block| &block.stmts) {
            let (recv, slot, interface) = match stmt {
                mir::Stmt::Assign(_, Rvalue::VirtualCall { recv, slot, .. }) => {
                    (recv, *slot, false)
                }
                mir::Stmt::Assign(_, Rvalue::InterfaceCall { recv, slot, .. }) => {
                    (recv, *slot, true)
                }
                _ => continue,
            };
            if let Some(local) =
                operand_local(recv).and_then(|id| body.locals.iter().find(|local| local.id == id))
            {
                if let Some(targets) =
                    crate::alias::dynamic_targets(cx, tables, local.ty, slot, interface)
                {
                    result.dynamic.insert((local.ty, slot, interface), targets);
                }
            }
        }
    }
    loop {
        diag::cancel::checkpoint();
        let mut changed = false;
        for body in &mir.bodies {
            diag::cancel::checkpoint();
            let mut defs: HashMap<LocalId, Vec<&Rvalue>> = HashMap::new();
            for block in &body.blocks {
                diag::cancel::checkpoint();
                for stmt in &block.stmts {
                    diag::cancel::checkpoint();
                    if let mir::Stmt::Assign(dst, value) = stmt {
                        defs.entry(*dst).or_default().push(value);
                    }
                }
            }
            let all: BTreeSet<usize> = (0..body.arg_count).collect();
            let origins = |operand: &Operand| {
                operand_local(operand).map_or_else(
                    || (BTreeSet::new(), false),
                    |local| local_alias(body, &defs, &all, &aliases, local, &mut HashSet::new()),
                )
            };
            let reference = |op: &Operand| {
                operand_local(op).is_some_and(|l| {
                    body.locals.get(l as usize).is_some_and(|d| {
                        !matches!(
                            cx.kind(cx.resolve(d.ty)),
                            ty::TyKind::Bool
                                | ty::TyKind::Int(_)
                                | ty::TyKind::Uint(_)
                                | ty::TyKind::Float(_)
                                | ty::TyKind::Char
                                | ty::TyKind::Unit
                                | ty::TyKind::Never
                        )
                    })
                })
            };
            let mut sinks: Vec<Operand> = Vec::new();
            // Stores into local wrappers must flow into a later escaping wrapper too.
            let mut stored = Vec::new();
            for block in &body.blocks {
                diag::cancel::checkpoint();
                for stmt in &block.stmts {
                    diag::cancel::checkpoint();
                    match stmt {
                        mir::Stmt::GlobalStore { value, .. }
                        | mir::Stmt::StaticStore { value, .. } => sinks.push(value.clone()),
                        mir::Stmt::StoreField { base, value, .. }
                        | mir::Stmt::StoreTupleField { base, value, .. } => {
                            let (roots, env) = origins(&Operand::Copy(*base));
                            if !roots.is_empty() || env {
                                sinks.push(value.clone());
                            }
                            stored.push((*base, Rvalue::Use(value.clone())));
                        }
                        mir::Stmt::Assign(_, Rvalue::IndexSet { base, value, .. }) => {
                            let (roots, env) = origins(base);
                            if !roots.is_empty() || env {
                                sinks.push(value.clone());
                            }
                            if let Some(local) = operand_local(base) {
                                stored.push((local, Rvalue::Use(value.clone())));
                            }
                        }
                        // Address exposure and raw stores can hide a reference in
                        // integer bits or unmanaged storage. Do not infer a safe
                        // borrowing contract from those unmodelled effects.
                        mir::Stmt::Assign(_, value)
                            if matches!(
                                value,
                                Rvalue::AddressOf(_)
                                    | Rvalue::PlaceAddr { .. }
                                    | Rvalue::StorageAddr { .. }
                                    | Rvalue::PtrWrite { .. }
                                    | Rvalue::RawWrite { .. }
                            ) =>
                        {
                            sinks.extend(mir::walk::rvalue_operands(value).into_iter().cloned());
                        }
                        mir::Stmt::Assign(
                            _,
                            call @ (Rvalue::Call { args, .. }
                            | Rvalue::CallClosure { args, .. }
                            | Rvalue::VirtualCall { args, .. }
                            | Rvalue::InterfaceCall { args, .. }),
                        ) => {
                            for (i, arg) in args.iter().enumerate() {
                                if result.may_retain(body, call, i) {
                                    sinks.push(arg.clone());
                                }
                            }
                            match call {
                                Rvalue::VirtualCall { recv, slot, .. }
                                    if result.dynamic_may_retain(body, recv, *slot, false, 0) =>
                                {
                                    sinks.push(recv.clone());
                                }
                                Rvalue::InterfaceCall { recv, slot, .. }
                                    if result.dynamic_may_retain(body, recv, *slot, true, 0) =>
                                {
                                    sinks.push(recv.clone());
                                }
                                _ => {}
                            }
                            if let Rvalue::CallClosure { callee, .. } = call {
                                match closure_call_targets(body, callee) {
                                    Some(targets) => {
                                        for target in targets {
                                            if result
                                                .closures
                                                .get(&target.id)
                                                .is_none_or(|r| r.returns_capture)
                                            {
                                                // A capture is a local in the creating body. Resolve it below.
                                                for local in target.captures.into_iter().flatten() {
                                                    sinks.push(Operand::Copy(local));
                                                }
                                            }
                                        }
                                    }
                                    None => sinks.push(callee.clone()),
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            for (base, value) in &stored {
                defs.entry(*base).or_default().push(value);
            }
            let mut retained = BTreeSet::new();
            let mut captured = false;
            for operand in &sinks {
                if !reference(operand) {
                    continue;
                }
                if let Some(local) = operand_local(operand) {
                    let (params, env) =
                        local_alias(body, &defs, &all, &aliases, local, &mut HashSet::new());
                    retained.extend(params);
                    captured |= env;
                }
            }
            if let Some(id) = body.closure {
                let entry = result.closures.entry(id).or_default();
                changed |= union_set(&mut entry.params, &retained);
                changed |= captured && !entry.returns_capture;
                entry.returns_capture |= captured;
            } else {
                changed |= union_set(
                    result.instances.entry(body.name.clone()).or_default(),
                    &retained,
                );
                changed |= union_set(result.functions.entry(body.owner).or_default(), &retained);
            }
        }
        if !changed {
            return result;
        }
    }
}
