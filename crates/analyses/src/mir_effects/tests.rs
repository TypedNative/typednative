use super::*;
use mir::{BasicBlock, Operand, Rvalue, Stmt, Terminator};

fn body(name: &str, stmts: Vec<Stmt>) -> mir::MirBody {
    let mut body = mir::test_support::sample_body();
    body.name = name.into();
    body.key = mir::body_key(name, 0);
    body.blocks[0].stmts = stmts;
    body
}

fn call(name: &str) -> Stmt {
    Stmt::Assign(
        0,
        Rvalue::Call {
            output_access: None,
            def: resolve::DefId(0),
            name: name.into(),
            args: vec![],
            ty: ty::TyId(0),
            span: mir::test_support::sample_body().locals[0].span,
        },
    )
}

fn program(bodies: Vec<mir::MirBody>) -> mir::Mir {
    mir::Mir {
        bodies,
        destructor_glue: Default::default(),
        instance_names: Default::default(),
        generation: 0,
    }
}

fn no_writes() -> Boundary {
    Boundary {
        task_writes: Some(vec![]),
        ..Boundary::default()
    }
}

// The synthetic fixtures have no hidden destructors or writable captures.
fn pure_boundaries(mir: &mir::Mir) -> Contracts {
    let mut contracts = Contracts::default();
    for body in &mir.bodies {
        if body.async_task.is_some() {
            contracts.task_cleanup.insert(body.key.clone(), no_writes());
        }
        for (block_id, block) in body.blocks.iter().enumerate() {
            for statement in 0..=block.stmts.len() {
                contracts.boundaries.insert(
                    Site {
                        body: body.key.clone(),
                        block: block_id as u32,
                        statement: statement as u32,
                    },
                    no_writes(),
                );
            }
        }
    }
    contracts
}

#[test]
fn transitive_instances_do_not_union_by_definition() {
    let mut safe = body("helper_safe", vec![]);
    let mut io = body("helper_io", vec![call("os_read")]);
    safe.key = mir::body_key("helper", 1);
    io.key = mir::body_key("helper", 2);
    let main = body("main", vec![call("helper_safe")]);
    let mir = program(vec![safe, io, main]);
    let report = analyze(&mir, &Contracts::default());
    assert_eq!(report.callables[&mir.bodies[0].key].call, Effects::NONE);
    assert_eq!(report.callables[&mir.bodies[1].key].call, Effects::UNKNOWN);
    assert_eq!(report.callables[&mir.bodies[2].key].call, Effects::NONE);
}

#[test]
fn cold_factory_and_execution_are_separate_through_return_and_move() {
    let mut task = body("task", vec![call("os_read")]);
    task.async_task = Some(ty::TyId(0));
    let mut factory = body("factory", vec![call("task")]);
    factory.blocks[0].term = Terminator::Return(Some(Operand::Move(0)));
    let cold = body("cold", vec![call("factory")]);
    let drive = body(
        "drive",
        vec![
            call("factory"),
            Stmt::Assign(
                0,
                Rvalue::AsyncRun {
                    view: false,
                    task: Operand::Move(0),
                    ty: ty::TyId(0),
                },
            ),
        ],
    );
    let mir = program(vec![task, factory, cold, drive]);
    let report = analyze(&mir, &Contracts::default());
    assert_eq!(report.callables[&mir.bodies[0].key].call, Effects::NONE);
    assert_eq!(report.callables[&mir.bodies[1].key].call, Effects::NONE);
    assert_eq!(report.callables[&mir.bodies[2].key].call, Effects::NONE);
    assert_eq!(report.callables[&mir.bodies[3].key].call, Effects::UNKNOWN);
}

#[test]
fn parallel_rejects_helpers_but_async_spawn_is_allowed() {
    let helper = body("helper", vec![call("os_read")]);
    let parallel = body(
        "parallel",
        vec![
            Stmt::ParallelEnter {
                iteration: false,
                request: Default::default(),
            },
            call("helper"),
            Stmt::ParallelExit,
        ],
    );
    let mut task = body("task", vec![call("helper")]);
    task.async_task = Some(ty::TyId(0));
    let concurrent = body(
        "concurrent",
        vec![call("task"), Stmt::AsyncSpawn(Operand::Move(0))],
    );
    let mir = program(vec![helper, parallel, task, concurrent]);
    let report = analyze(&mir, &Contracts::default());
    assert_eq!(report.violations.len(), 1);
    assert_eq!(report.violations[0].site.body, mir.bodies[1].key);
}

#[test]
fn initial_suspend_is_not_execution_and_real_suspend_is() {
    let mut task = body("task", vec![]);
    task.async_task = Some(ty::TyId(0));
    task.blocks[0].term = Terminator::AsyncSuspend {
        resume: 1,
        cleanup: 2,
        initial: true,
    };
    task.blocks.push(BasicBlock {
        stmts: vec![],
        term: Terminator::Return(None),
    });
    task.blocks.push(BasicBlock {
        stmts: vec![],
        term: Terminator::AsyncDestroy,
    });
    let mut mir = program(vec![task]);
    let contracts = pure_boundaries(&mir);
    assert_eq!(
        analyze(&mir, &contracts).callables[&mir.bodies[0].key].latent,
        Effects::NONE
    );
    mir.bodies[0].blocks[0].term = Terminator::AsyncSuspend {
        resume: 1,
        cleanup: 2,
        initial: false,
    };
    assert_eq!(
        analyze(&mir, &contracts).callables[&mir.bodies[0].key].latent,
        Effects::SUSPEND
    );
}

fn site(body: &mir::MirBody, statement: u32) -> Site {
    Site {
        body: body.key.clone(),
        block: 0,
        statement,
    }
}

fn enter() -> Stmt {
    Stmt::ParallelEnter {
        iteration: false,
        request: Default::default(),
    }
}

#[test]
fn closure_helper_and_pooled_spawn_reject_transitive_io() {
    let mut closure = body("closure", vec![call("helper")]);
    closure.closure = Some(17);
    let helper = body("helper", vec![call("os_read")]);
    let caller = body(
        "caller",
        vec![
            Stmt::Assign(
                0,
                Rvalue::ClosureCtor {
                    id: 17,
                    captures: vec![],
                    ty: ty::TyId(0),
                },
            ),
            enter(),
            Stmt::Spawn {
                kind: ast::SpawnKind::Parallel,
            },
            Stmt::Assign(
                1,
                Rvalue::CallClosure {
                    callee: Operand::Copy(0),
                    args: vec![],
                    ty: ty::TyId(0),
                },
            ),
            Stmt::ParallelExit,
            Stmt::Assign(
                1,
                Rvalue::ParallelFor {
                    count: Operand::Copy(1),
                    closure: Operand::Copy(0),
                    grainsize: 0,
                },
            ),
        ],
    );
    let mir = program(vec![caller, closure, helper]);
    let report = analyze(&mir, &Contracts::default());
    assert_eq!(report.violations.len(), 2, "{:?}", report.violations);
    assert!(report
        .violations
        .iter()
        .all(|v| v.kind == ViolationKind::CpuWork));
}

#[test]
fn interface_ceiling_is_used_even_if_current_implementation_is_pure() {
    let pure = body("pure", vec![]);
    let caller = body(
        "caller",
        vec![
            enter(),
            Stmt::Assign(
                0,
                Rvalue::InterfaceCall {
                    recv: Operand::Copy(0),
                    slot: 0,
                    args: vec![],
                    arg_access: vec![],
                    ty: ty::TyId(0),
                    view: false,
                },
            ),
            Stmt::ParallelExit,
        ],
    );
    let mut contracts = Contracts::default();
    contracts.dynamic.insert(
        site(&caller, 1),
        DynamicContract {
            ceiling: CallableEffects {
                call: Effects::UNKNOWN,
                latent: Effects::NONE,
            },
            implementations: vec![pure.key.clone()],
        },
    );
    let mir = program(vec![caller, pure]);
    let report = analyze(&mir, &contracts);
    assert_eq!(report.violations.len(), 1);
    assert_eq!(report.violations[0].kind, ViolationKind::CpuWork);
    assert_eq!(report.callables[&mir.bodies[0].key].call, Effects::UNKNOWN);
}

#[test]
fn implementations_must_fit_immediate_and_latent_ceilings() {
    let mut imp = body("implementation", vec![call("os_read")]);
    imp.async_task = Some(ty::TyId(0));
    let caller = body(
        "caller",
        vec![Stmt::Assign(
            0,
            Rvalue::VirtualCall {
                recv: Operand::Copy(0),
                slot: 0,
                args: vec![],
                ty: ty::TyId(0),
                view: false,
            },
        )],
    );
    let mut contracts = Contracts::default();
    contracts.dynamic.insert(
        site(&caller, 0),
        DynamicContract {
            ceiling: CallableEffects::default(),
            implementations: vec![imp.key.clone()],
        },
    );
    let mir = program(vec![caller, imp]);
    let report = analyze(&mir, &contracts);
    assert_eq!(report.violations.len(), 1);
    assert_eq!(
        report.violations[0].kind,
        ViolationKind::CeilingExceeded {
            implementation: mir.bodies[1].key.clone()
        }
    );
    contracts
        .ceilings
        .insert(mir.bodies[1].key.clone(), CallableEffects::default());
    assert_eq!(analyze(&mir, &contracts).violations.len(), 2);
}

#[test]
fn missing_interface_ceiling_is_explicit_and_unknown_closure_is_conservative() {
    let caller = body(
        "caller",
        vec![
            enter(),
            Stmt::Assign(
                0,
                Rvalue::CallClosure {
                    callee: Operand::Copy(0),
                    args: vec![],
                    ty: ty::TyId(0),
                },
            ),
            Stmt::Assign(
                0,
                Rvalue::InterfaceCall {
                    recv: Operand::Copy(0),
                    slot: 0,
                    args: vec![],
                    arg_access: vec![],
                    ty: ty::TyId(0),
                    view: false,
                },
            ),
            Stmt::ParallelExit,
        ],
    );
    let report = analyze(&program(vec![caller]), &Contracts::default());
    assert_eq!(report.violations.len(), 3);
    assert_eq!(
        report
            .violations
            .iter()
            .filter(|v| v.kind == ViolationKind::MissingDynamicCeiling)
            .count(),
        1
    );
}

#[test]
fn cpu_region_follows_cfg_and_stops_at_exit() {
    let mut caller = body("caller", vec![enter()]);
    caller.blocks[0].term = Terminator::Goto(2);
    // Block number order differs from execution order.
    caller.blocks.push(BasicBlock {
        stmts: vec![Stmt::ParallelExit, call("os_read")],
        term: Terminator::Return(None),
    });
    caller.blocks.push(BasicBlock {
        stmts: vec![call("os_read")],
        term: Terminator::Goto(1),
    });
    caller.blocks.push(BasicBlock {
        stmts: vec![enter(), call("os_read")],
        term: Terminator::Return(None),
    });
    let report = analyze(&program(vec![caller]), &Contracts::default());
    assert_eq!(report.violations.len(), 1);
    assert_eq!(report.violations[0].site.block, 2);
}

#[test]
fn nested_tasks_keep_the_execution_effect_of_each_layer() {
    let mut inner = body("inner", vec![call("os_read")]);
    inner.async_task = Some(ty::TyId(0));
    let mut outer = body("outer", vec![call("inner")]);
    outer.async_task = Some(ty::TyId(0));
    outer.blocks[0].term = Terminator::Return(Some(Operand::Move(0)));
    let once = body(
        "once",
        vec![
            call("outer"),
            Stmt::Assign(
                1,
                Rvalue::AsyncRun {
                    view: false,
                    task: Operand::Move(0),
                    ty: ty::TyId(0),
                },
            ),
        ],
    );
    let twice = body(
        "twice",
        vec![
            call("outer"),
            Stmt::Assign(
                1,
                Rvalue::AsyncRun {
                    view: false,
                    task: Operand::Move(0),
                    ty: ty::TyId(0),
                },
            ),
            Stmt::Assign(
                2,
                Rvalue::AsyncRun {
                    view: false,
                    task: Operand::Move(1),
                    ty: ty::TyId(0),
                },
            ),
        ],
    );
    let mir = program(vec![inner, outer, once, twice]);
    let report = analyze(&mir, &pure_boundaries(&mir));
    assert_eq!(report.callables[&mir.bodies[2].key].call, Effects::NONE);
    assert_eq!(report.callables[&mir.bodies[3].key].call, Effects::UNKNOWN);
}

#[test]
fn recursive_helper_cycle_and_external_contracts_converge() {
    let a = body("a", vec![call("b")]);
    let b = body("b", vec![call("a"), call("os_read")]);
    let mir = program(vec![a, b]);
    let mut contracts = Contracts::default();
    contracts.external.insert(
        "os_read".into(),
        CallableEffects {
            call: Effects::UNKNOWN,
            latent: Effects::NONE,
        },
    );
    let report = analyze(&mir, &contracts);
    assert!(report
        .callables
        .values()
        .all(|e| e.call == Effects::UNKNOWN));
    contracts
        .external
        .insert("os_read".into(), CallableEffects::default());
    assert!(analyze(&mir, &contracts)
        .callables
        .values()
        .all(|e| e.call == Effects::NONE));
}

#[test]
fn ready_generic_instance_can_run_in_cpu_work_while_driving_instance_cannot() {
    let ready = body(
        "ready_instance",
        vec![Stmt::Assign(
            0,
            Rvalue::Use(Operand::Const(hir::Const::Int(42), ty::TyId(0))),
        )],
    );
    let drive = body(
        "drive_instance",
        vec![
            call("yield_now"),
            Stmt::Assign(
                1,
                Rvalue::AsyncRun {
                    view: false,
                    task: Operand::Move(0),
                    ty: ty::TyId(0),
                },
            ),
        ],
    );
    let caller = body(
        "caller",
        vec![
            enter(),
            call("ready_instance"),
            call("drive_instance"),
            Stmt::ParallelExit,
        ],
    );
    let mir = program(vec![ready, drive, caller]);
    let mut contracts = pure_boundaries(&mir);
    contracts
        .external_cleanup
        .insert("yield_now".into(), no_writes());
    contracts.external.insert(
        "yield_now".into(),
        CallableEffects {
            call: Effects::NONE,
            latent: Effects::SUSPEND,
        },
    );
    let report = analyze(&mir, &contracts);
    assert_eq!(report.violations.len(), 1);
    assert_eq!(report.violations[0].site.statement, 2);
    assert_eq!(report.violations[0].effects.call, Effects::SUSPEND);
}

#[test]
fn poll_observes_latent_effects_take_only_extracts_result() {
    let mut task = body("task", vec![call("os_read")]);
    task.async_task = Some(ty::TyId(0));
    let poll = body(
        "poll",
        vec![
            call("task"),
            Stmt::Assign(
                1,
                Rvalue::AsyncPoll {
                    task: Operand::Copy(0),
                },
            ),
        ],
    );
    let take = body(
        "take",
        vec![
            call("task"),
            Stmt::Assign(
                1,
                Rvalue::AsyncTake {
                    view: false,
                    task: Operand::Copy(0),
                    ty: ty::TyId(0),
                },
            ),
        ],
    );
    let mir = program(vec![task, poll, take]);
    let report = analyze(&mir, &pure_boundaries(&mir));
    assert_eq!(report.callables[&mir.bodies[1].key].call, Effects::UNKNOWN);
    assert_eq!(report.callables[&mir.bodies[2].key].call, Effects::NONE);
}

#[test]
fn latent_tasks_survive_aggregate_tuple_store_and_projection() {
    let mut task = body("task", vec![call("os_read")]);
    task.async_task = Some(ty::TyId(0));
    let caller = body(
        "caller",
        vec![
            call("task"),
            Stmt::StoreTupleField {
                base: 1,
                index: 0,
                value: Operand::Move(0),
            },
            Stmt::Assign(
                2,
                Rvalue::Field(Operand::Move(1), resolve::DefId(0), ty::TyId(0)),
            ),
            enter(),
            Stmt::Assign(
                3,
                Rvalue::AsyncRun {
                    view: false,
                    task: Operand::Move(2),
                    ty: ty::TyId(0),
                },
            ),
            Stmt::ParallelExit,
        ],
    );
    let report = analyze(&program(vec![task, caller]), &Contracts::default());
    assert_eq!(report.violations.len(), 1);
    assert_eq!(report.violations[0].site.statement, 4);
}

#[test]
fn diagnostics_use_cpu_effect_code_and_concrete_call_span() {
    let caller = body("caller", vec![enter(), call("unknown"), Stmt::ParallelExit]);
    let expected_span = match &caller.blocks[0].stmts[1] {
        Stmt::Assign(_, Rvalue::Call { span, .. }) => *span,
        _ => unreachable!(),
    };
    let report = analyze(&program(vec![caller]), &Contracts::default());
    let diagnostics = crate::report::effect_diagnostics(&report);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code, "E4720");
    assert_eq!(diagnostics[0].labels[0].span, expected_span);
    assert!(diagnostics[0].message.contains("opaque I/O"));
}

#[test]
fn cancellation_interrupts_inference_without_publishing_a_partial_report() {
    let mir = program(vec![body("large", vec![Stmt::Nop; 8192])]);
    let cancelled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        diag::cancel::with_test_cancel_after(512, || analyze(&mir, &Contracts::default()))
    }));
    assert!(cancelled.is_err());
    assert!(cancelled.err().unwrap().is::<diag::cancel::Cancelled>());
}

#[test]
fn alias_written_task_facts_are_sticky_across_copies_and_cold_assignments() {
    let mut task = body("pure_task", vec![]);
    task.async_task = Some(ty::TyId(0));
    let writer = body("writer", vec![]);
    let mut invoke_writer = call("writer");
    if let Stmt::Assign(dst, _) = &mut invoke_writer {
        *dst = 2;
    }
    let caller = body(
        "caller",
        vec![
            call("pure_task"),
            invoke_writer,
            call("pure_task"),
            enter(),
            Stmt::Assign(
                3,
                Rvalue::AsyncPoll {
                    task: Operand::Copy(0),
                },
            ),
            Stmt::ParallelExit,
        ],
    );
    let mut contracts = Contracts::default();
    contracts.values.insert(
        caller.key.clone(),
        ValueFacts {
            non_task_locals: HashSet::from([1, 2, 3]),
            aliases: HashMap::from([(1, vec![0])]),
            ..ValueFacts::default()
        },
    );
    contracts.boundaries.insert(
        site(&caller, 1),
        Boundary {
            task_writes: Some(vec![1]),
            ..Boundary::default()
        },
    );
    contracts.boundaries.insert(site(&caller, 4), no_writes());
    let mir = program(vec![caller, task, writer]);
    let report = analyze(&mir, &contracts);
    assert_eq!(report.violations.len(), 1);
    assert_eq!(report.violations[0].effects.call, Effects::UNKNOWN);
}

#[test]
fn unknown_write_contract_havocs_task_storage_but_pure_contract_does_not() {
    let mut task = body("pure_task", vec![]);
    task.async_task = Some(ty::TyId(0));
    let writer = body("writer", vec![]);
    let mut invoke_writer = call("writer");
    if let Stmt::Assign(dst, _) = &mut invoke_writer {
        *dst = 2;
    }
    let caller = body(
        "caller",
        vec![
            call("pure_task"),
            invoke_writer,
            enter(),
            Stmt::Assign(
                3,
                Rvalue::AsyncPoll {
                    task: Operand::Copy(0),
                },
            ),
            Stmt::ParallelExit,
        ],
    );
    let mut contracts = Contracts::default();
    contracts.boundaries.insert(
        site(&caller, 3),
        Boundary {
            task_writes: Some(vec![]),
            ..Boundary::default()
        },
    );
    let call_site = site(&caller, 1);
    let mir = program(vec![caller, task, writer]);
    assert_eq!(analyze(&mir, &contracts).violations.len(), 1);
    contracts.boundaries.insert(
        call_site,
        Boundary {
            task_writes: Some(vec![]),
            ..Boundary::default()
        },
    );
    assert!(analyze(&mir, &contracts).violations.is_empty());
}

#[test]
fn destructor_callbacks_contribute_transitively_and_missing_cleanup_is_unknown() {
    let destructor = body("destructor", vec![call("helper")]);
    let helper = body("helper", vec![call("os_read")]);
    let caller = body("caller", vec![enter(), Stmt::Drop(0), Stmt::ParallelExit]);
    let mut contracts = Contracts::default();
    let drop_site = site(&caller, 1);
    contracts.boundaries.insert(
        drop_site.clone(),
        Boundary {
            callees: vec![destructor.key.clone()],
            task_writes: Some(vec![]),
            ..Boundary::default()
        },
    );
    let mir = program(vec![caller, destructor, helper]);
    let report = analyze(&mir, &contracts);
    assert_eq!(report.violations.len(), 1);
    assert_eq!(report.callables[&mir.bodies[0].key].call, Effects::UNKNOWN);
    contracts.boundaries.remove(&drop_site);
    assert_eq!(analyze(&mir, &contracts).violations.len(), 1);
    contracts.boundaries.insert(
        drop_site,
        Boundary {
            task_writes: Some(vec![]),
            ..Boundary::default()
        },
    );
    assert!(analyze(&mir, &contracts).violations.is_empty());
}

#[test]
fn cold_task_drop_charges_cleanup_not_latent_body() {
    let mut task = body("task", vec![call("os_read")]);
    task.async_task = Some(ty::TyId(0));
    let caller = body(
        "caller",
        vec![enter(), call("task"), Stmt::DropOld(0), Stmt::ParallelExit],
    );
    let mut contracts = Contracts::default();
    contracts.task_cleanup.insert(task.key.clone(), no_writes());
    contracts.values.insert(
        caller.key.clone(),
        ValueFacts {
            task_locals: HashSet::from([0]),
            ..ValueFacts::default()
        },
    );
    contracts.boundaries.insert(
        site(&caller, 2),
        Boundary {
            task_writes: Some(vec![]),
            ..Boundary::default()
        },
    );
    let mir = program(vec![caller, task]);
    let report = analyze(&mir, &contracts);
    assert_eq!(
        report.callables[&mir.bodies[1].key].latent,
        Effects::UNKNOWN
    );
    assert_eq!(report.callables[&mir.bodies[0].key].call, Effects::NONE);
    assert!(report.violations.is_empty());
}

#[test]
fn scalar_type_facts_remove_false_latent_effects_without_changing_call_effects() {
    let mut scalar = body("scalar", vec![]);
    scalar.arg_count = 1;
    scalar.blocks[0].term = Terminator::Return(Some(Operand::Copy(0)));
    let mut contracts = Contracts::default();
    let mir = program(vec![scalar]);
    assert_eq!(
        analyze(&mir, &contracts).callables[&mir.bodies[0].key].latent,
        Effects::UNKNOWN
    );
    contracts.values.insert(
        mir.bodies[0].key.clone(),
        ValueFacts {
            non_task_return: true,
            non_task_locals: HashSet::from([0]),
            ..ValueFacts::default()
        },
    );
    let report = analyze(&mir, &contracts);
    assert_eq!(
        report.callables[&mir.bodies[0].key],
        CallableEffects::default()
    );
}

#[test]
fn diagnostic_codes_distinguish_cpu_missing_and_exceeded_ceilings() {
    let caller = body(
        "caller",
        vec![
            enter(),
            Stmt::Assign(
                0,
                Rvalue::InterfaceCall {
                    recv: Operand::Copy(0),
                    slot: 0,
                    args: vec![],
                    arg_access: vec![],
                    ty: ty::TyId(0),
                    view: false,
                },
            ),
            Stmt::ParallelExit,
        ],
    );
    let mut contracts = Contracts::default();
    contracts
        .ceilings
        .insert(caller.key.clone(), CallableEffects::default());
    let report = analyze(&program(vec![caller]), &contracts);
    let codes: HashSet<_> = crate::report::effect_diagnostics(&report)
        .into_iter()
        .map(|d| d.code)
        .collect();
    assert_eq!(
        codes,
        HashSet::from(["E4720".into(), "E4721".into(), "E4722".into()])
    );
}

#[test]
fn cleanup_graph_is_separate_from_latent_body_and_result_callbacks_are_transitive() {
    let mut task = body("task", vec![call("os_read")]);
    task.async_task = Some(ty::TyId(0));
    task.blocks.push(BasicBlock {
        stmts: vec![],
        term: Terminator::AsyncDestroy,
    });
    task.blocks.push(BasicBlock {
        stmts: vec![],
        term: Terminator::AsyncSuspend {
            resume: 0,
            cleanup: 1,
            initial: true,
        },
    });
    task.entry = 2;
    let caller = body(
        "caller",
        vec![enter(), call("task"), Stmt::Drop(0), Stmt::ParallelExit],
    );
    let result_drop = body("result_drop", vec![call("result_helper")]);
    let helper = body("result_helper", vec![call("os_read")]);
    let mir = program(vec![caller, task, result_drop, helper]);
    let mut contracts = Contracts::default();
    contracts.values.insert(
        mir.bodies[0].key.clone(),
        ValueFacts {
            task_locals: HashSet::from([0]),
            ..ValueFacts::default()
        },
    );
    contracts
        .task_cleanup
        .insert(mir.bodies[1].key.clone(), no_writes());
    let report = analyze(&mir, &contracts);
    assert_eq!(report.cleanups[&mir.bodies[1].key], Effects::NONE);
    assert_eq!(
        report.callables[&mir.bodies[1].key].latent,
        Effects::UNKNOWN
    );
    assert!(report.violations.is_empty());
    contracts
        .task_cleanup
        .get_mut(&mir.bodies[1].key)
        .unwrap()
        .callees
        .push(mir.bodies[2].key.clone());
    let report = analyze(&mir, &contracts);
    assert_eq!(report.cleanups[&mir.bodies[1].key], Effects::UNKNOWN);
    assert_eq!(report.violations.len(), 1);
}

#[test]
fn visible_suspended_cleanup_effects_are_inferred_from_each_destroy_entry() {
    let mut task = body("task", vec![]);
    task.async_task = Some(ty::TyId(0));
    task.blocks[0].term = Terminator::AsyncSuspend {
        resume: 1,
        cleanup: 2,
        initial: true,
    };
    task.blocks.push(BasicBlock {
        stmts: vec![],
        term: Terminator::AsyncSuspend {
            resume: 3,
            cleanup: 4,
            initial: false,
        },
    });
    task.blocks.push(BasicBlock {
        stmts: vec![],
        term: Terminator::AsyncDestroy,
    });
    task.blocks.push(BasicBlock {
        stmts: vec![],
        term: Terminator::Return(None),
    });
    task.blocks.push(BasicBlock {
        stmts: vec![Stmt::DropIfFlag {
            local: 0,
            flag: 1,
            moved: vec![],
            moved_elements: vec![],
        }],
        term: Terminator::AsyncDestroy,
    });
    let mir = program(vec![task]);
    let mut contracts = pure_boundaries(&mir);
    let drop_site = Site {
        body: mir.bodies[0].key.clone(),
        block: 4,
        statement: 0,
    };
    contracts.boundaries.get_mut(&drop_site).unwrap().effects = Effects::IO;
    let report = analyze(&mir, &contracts);
    assert_eq!(report.cleanups[&mir.bodies[0].key], Effects::IO);
    assert_eq!(report.callables[&mir.bodies[0].key].call, Effects::NONE);
    assert_eq!(
        report.callables[&mir.bodies[0].key].latent,
        Effects::UNKNOWN
    );
}

#[test]
fn spawn_includes_discarded_output_destructor_even_when_body_is_pure() {
    let mut task = body("task", vec![]);
    task.async_task = Some(ty::TyId(0));
    let parent = body(
        "parent",
        vec![
            call("task"),
            Stmt::AsyncSpawn(Operand::Move(0)),
            Stmt::AsyncScopeExit(Operand::Copy(1)),
        ],
    );
    let helper = body("helper", vec![call("os_read")]);
    let mir = program(vec![parent, task, helper]);
    let mut contracts = pure_boundaries(&mir);
    contracts
        .task_cleanup
        .get_mut(&mir.bodies[1].key)
        .unwrap()
        .callees
        .push(mir.bodies[2].key.clone());
    let report = analyze(&mir, &contracts);
    assert_eq!(report.callables[&mir.bodies[0].key].call, Effects::UNKNOWN);
    assert!(report.violations.is_empty());
}

#[test]
fn native_task_handle_provenance_survives_struct_constructor_and_scalar_narrowing() {
    let caller = body(
        "caller",
        vec![
            call("tn_async_yield_task"),
            Stmt::Assign(
                1,
                Rvalue::StructCtor {
                    def: resolve::DefId(7),
                    args: vec![Operand::Move(0)],
                    ty: ty::TyId(0),
                },
            ),
            enter(),
            Stmt::Assign(
                2,
                Rvalue::AsyncPoll {
                    task: Operand::Copy(1),
                },
            ),
            Stmt::ParallelExit,
        ],
    );
    let mir = program(vec![caller]);
    let mut contracts = pure_boundaries(&mir);
    contracts.external.insert(
        "tn_async_yield_task".into(),
        CallableEffects {
            call: Effects::NONE,
            latent: Effects::SUSPEND,
        },
    );
    contracts
        .external_cleanup
        .insert("tn_async_yield_task".into(), no_writes());
    contracts.values.insert(
        mir.bodies[0].key.clone(),
        ValueFacts {
            non_task_locals: HashSet::from([0, 2]),
            task_locals: HashSet::from([0, 1]),
            ..ValueFacts::default()
        },
    );
    let report = analyze(&mir, &contracts);
    assert_eq!(report.violations.len(), 1);
    assert_eq!(report.violations[0].effects.call, Effects::SUSPEND);
}

#[test]
fn missing_task_cleanup_metadata_and_erased_origins_cannot_appear_pure() {
    let mut task = body("task", vec![]);
    task.async_task = Some(ty::TyId(0));
    let mut caller = body("caller", vec![enter(), Stmt::Drop(0), Stmt::ParallelExit]);
    caller.arg_count = 1;
    let mir = program(vec![caller, task]);
    let mut contracts = pure_boundaries(&mir);
    contracts.task_cleanup.remove(&mir.bodies[1].key);
    contracts.values.insert(
        mir.bodies[0].key.clone(),
        ValueFacts {
            task_locals: HashSet::from([0]),
            ..ValueFacts::default()
        },
    );
    let report = analyze(&mir, &contracts);
    assert_eq!(report.cleanups[&mir.bodies[1].key], Effects::UNKNOWN);
    assert_eq!(report.violations.len(), 1);
}

#[test]
fn visible_cleanup_writes_havoc_caller_tasks_even_without_io_or_suspension() {
    let mut safe_task = body("safe_task", vec![]);
    safe_task.async_task = Some(ty::TyId(0));
    let mut mutator = body("mutator", vec![]);
    mutator.async_task = Some(ty::TyId(0));
    mutator.blocks[0].term = Terminator::AsyncSuspend {
        resume: 1,
        cleanup: 2,
        initial: true,
    };
    mutator.blocks.push(BasicBlock {
        stmts: vec![],
        term: Terminator::Return(None),
    });
    mutator.blocks.push(BasicBlock {
        stmts: vec![call("writer")],
        term: Terminator::AsyncDestroy,
    });
    let writer = body("writer", vec![]);
    let mut safe_call = call("safe_task");
    if let Stmt::Assign(dst, _) = &mut safe_call {
        *dst = 1;
    }
    let caller = body(
        "caller",
        vec![
            call("mutator"),
            safe_call,
            Stmt::Drop(0),
            enter(),
            Stmt::Assign(
                2,
                Rvalue::AsyncPoll {
                    task: Operand::Copy(1),
                },
            ),
            Stmt::ParallelExit,
        ],
    );
    let mir = program(vec![caller, mutator, safe_task, writer]);
    let mut contracts = pure_boundaries(&mir);
    contracts.values.insert(
        mir.bodies[0].key.clone(),
        ValueFacts {
            task_locals: HashSet::from([0, 1]),
            ..ValueFacts::default()
        },
    );
    contracts.boundaries.remove(&site(&mir.bodies[0], 2));
    contracts.boundaries.insert(
        Site {
            body: mir.bodies[1].key.clone(),
            block: 2,
            statement: 0,
        },
        Boundary {
            task_writes: Some(vec![1]),
            ..Boundary::default()
        },
    );
    let report = analyze(&mir, &contracts);
    assert_eq!(report.cleanups[&mir.bodies[1].key], Effects::NONE);
    assert_eq!(report.violations.len(), 1);
    assert_eq!(report.violations[0].site.statement, 4);
    // A mapped complete no-write proof restores the pure known origin.
    contracts
        .boundaries
        .insert(site(&mir.bodies[0], 2), no_writes());
    assert!(analyze(&mir, &contracts).violations.is_empty());
}

#[test]
fn virtual_slots_also_require_explicit_ceiling_in_revision_82() {
    let caller = body(
        "caller",
        vec![Stmt::Assign(
            0,
            Rvalue::VirtualCall {
                recv: Operand::Copy(0),
                slot: 0,
                args: vec![],
                ty: ty::TyId(0),
                view: false,
            },
        )],
    );
    let report = analyze(&program(vec![caller]), &Contracts::default());
    assert_eq!(report.violations.len(), 1);
    assert_eq!(
        report.violations[0].kind,
        ViolationKind::MissingDynamicCeiling
    );
    assert_eq!(crate::report::effect_diagnostics(&report)[0].code, "E4721");
}

#[test]
fn consumed_await_transfers_output_drop_effect_to_receiver_outside_cpu_work() {
    let mut task = body("task", vec![]);
    task.async_task = Some(ty::TyId(0));
    let run = body(
        "run",
        vec![
            call("task"),
            enter(),
            Stmt::Assign(
                1,
                Rvalue::AsyncRun {
                    view: false,
                    task: Operand::Move(0),
                    ty: ty::TyId(0),
                },
            ),
            Stmt::ParallelExit,
            Stmt::Drop(1),
        ],
    );
    let take = body(
        "take",
        vec![
            call("task"),
            Stmt::Assign(
                2,
                Rvalue::AsyncPoll {
                    task: Operand::Copy(0),
                },
            ),
            enter(),
            Stmt::Assign(
                1,
                Rvalue::AsyncTake {
                    view: false,
                    task: Operand::Move(0),
                    ty: ty::TyId(0),
                },
            ),
            Stmt::ParallelExit,
            Stmt::Drop(1),
        ],
    );
    let mir = program(vec![task, run, take]);
    let mut contracts = pure_boundaries(&mir);
    contracts
        .task_cleanup
        .get_mut(&mir.bodies[0].key)
        .unwrap()
        .effects = Effects::IO;
    for (index, drop_statement) in [(1, 4), (2, 5)] {
        contracts.values.insert(
            mir.bodies[index].key.clone(),
            ValueFacts {
                task_locals: HashSet::from([0]),
                non_task_locals: HashSet::from([1, 2]),
                non_task_return: true,
                ..ValueFacts::default()
            },
        );
        contracts
            .boundaries
            .get_mut(&site(&mir.bodies[index], drop_statement))
            .unwrap()
            .effects = Effects::IO;
    }
    // No lifecycle callback is invoked by the atomic consuming Take itself.
    contracts.boundaries.remove(&site(&mir.bodies[2], 3));
    let report = analyze(&mir, &contracts);
    assert!(report.violations.is_empty(), "{:?}", report.violations);
    assert_eq!(report.cleanups[&mir.bodies[0].key], Effects::IO);
    assert_eq!(report.callables[&mir.bodies[1].key].call, Effects::IO);
    assert_eq!(report.callables[&mir.bodies[2].key].call, Effects::IO);
}

#[test]
fn inactive_drop_proof_skips_cleanup_callbacks_and_alias_havoc() {
    let mut io_task = body("io_task", vec![call("os_read")]);
    io_task.async_task = Some(ty::TyId(0));
    let mut pure_task = body("pure_task", vec![]);
    pure_task.async_task = Some(ty::TyId(0));
    let mut pure_call = call("pure_task");
    if let Stmt::Assign(dst, _) = &mut pure_call {
        *dst = 1;
    }
    let caller = body(
        "caller",
        vec![
            call("io_task"),
            pure_call,
            Stmt::Assign(
                3,
                Rvalue::Use(Operand::Const(hir::Const::Bool(false), ty::TyId(0))),
            ),
            enter(),
            Stmt::DropIfFlag {
                local: 0,
                flag: 3,
                moved: vec![],
                moved_elements: vec![],
            },
            Stmt::Assign(
                2,
                Rvalue::AsyncPoll {
                    task: Operand::Copy(1),
                },
            ),
            Stmt::ParallelExit,
        ],
    );
    let mir = program(vec![caller, io_task, pure_task]);
    let mut contracts = pure_boundaries(&mir);
    contracts.values.insert(
        mir.bodies[0].key.clone(),
        ValueFacts {
            task_locals: HashSet::from([0, 1]),
            non_task_locals: HashSet::from([2, 3]),
            ..ValueFacts::default()
        },
    );
    let drop_site = site(&mir.bodies[0], 4);
    contracts.boundaries.insert(
        drop_site.clone(),
        Boundary {
            effects: Effects::UNKNOWN,
            task_writes: Some(vec![1]),
            ..Boundary::default()
        },
    );
    contracts
        .task_cleanup
        .get_mut(&mir.bodies[1].key)
        .unwrap()
        .effects = Effects::IO;
    // Literal false is not itself an inference proof; the adapter owns that proof.
    assert_eq!(analyze(&mir, &contracts).violations.len(), 2);
    contracts.inactive_drops.insert(drop_site);
    let report = analyze(&mir, &contracts);
    assert!(report.violations.is_empty(), "{:?}", report.violations);
    assert_eq!(report.callables[&mir.bodies[0].key].call, Effects::NONE);
}

#[test]
fn inactive_drop_annotation_cannot_disable_an_unconditional_drop() {
    let caller = body("caller", vec![enter(), Stmt::Drop(0), Stmt::ParallelExit]);
    let mut contracts = Contracts::default();
    contracts.inactive_drops.insert(site(&caller, 1));
    assert_eq!(
        analyze(&program(vec![caller]), &contracts).violations.len(),
        1
    );
}

#[test]
fn index_and_pointer_write_boundaries_invalidate_task_container_aliases() {
    for write in [
        Rvalue::IndexSet {
            base: Operand::Copy(1),
            index: Operand::Const(hir::Const::Int(0), ty::TyId(0)),
            value: Operand::Copy(3),
            unchecked: false,
        },
        Rvalue::PtrWrite {
            value: Operand::Copy(1),
            stored: Operand::Copy(3),
            of: ty::TyId(0),
        },
    ] {
        let mut task = body("task", vec![]);
        task.async_task = Some(ty::TyId(0));
        let caller = body(
            "caller",
            vec![
                call("task"),
                Stmt::Assign(2, write),
                enter(),
                Stmt::Assign(
                    2,
                    Rvalue::AsyncPoll {
                        task: Operand::Copy(0),
                    },
                ),
                Stmt::ParallelExit,
            ],
        );
        let mir = program(vec![caller, task]);
        let mut contracts = pure_boundaries(&mir);
        contracts.values.insert(
            mir.bodies[0].key.clone(),
            ValueFacts {
                task_locals: HashSet::from([0]),
                non_task_locals: HashSet::from([1, 2]),
                aliases: HashMap::from([(1, vec![0])]),
                ..ValueFacts::default()
            },
        );
        contracts
            .boundaries
            .get_mut(&site(&mir.bodies[0], 1))
            .unwrap()
            .task_writes = Some(vec![1]);
        assert_eq!(analyze(&mir, &contracts).violations.len(), 1);
    }
}

#[test]
fn inactive_drop_in_destroy_graph_preserves_pure_origin_cleanup() {
    let mut task = body("task", vec![]);
    task.async_task = Some(ty::TyId(0));
    task.blocks[0].term = Terminator::AsyncSuspend {
        resume: 1,
        cleanup: 2,
        initial: true,
    };
    task.blocks.push(BasicBlock {
        stmts: vec![],
        term: Terminator::Return(None),
    });
    task.blocks.push(BasicBlock {
        stmts: vec![
            Stmt::Assign(
                0,
                Rvalue::EnvLoad {
                    index: 0,
                    by_ref: false,
                    ty: ty::TyId(0),
                },
            ),
            Stmt::Assign(
                1,
                Rvalue::Use(Operand::Const(hir::Const::Bool(false), ty::TyId(0))),
            ),
            Stmt::DropIfFlag {
                local: 0,
                flag: 1,
                moved: vec![],
                moved_elements: vec![],
            },
        ],
        term: Terminator::AsyncDestroy,
    });
    let caller = body(
        "caller",
        vec![call("task"), enter(), Stmt::Drop(0), Stmt::ParallelExit],
    );
    let mir = program(vec![task, caller]);
    let mut contracts = pure_boundaries(&mir);
    for body in &mir.bodies {
        contracts.values.insert(
            body.key.clone(),
            ValueFacts {
                task_locals: HashSet::from([0]),
                ..ValueFacts::default()
            },
        );
    }
    let inactive = Site {
        body: mir.bodies[0].key.clone(),
        block: 2,
        statement: 2,
    };
    assert_eq!(
        analyze(&mir, &contracts).cleanups[&mir.bodies[0].key],
        Effects::UNKNOWN
    );
    contracts.inactive_drops.insert(inactive);
    let report = analyze(&mir, &contracts);
    assert_eq!(report.cleanups[&mir.bodies[0].key], Effects::NONE);
    assert!(report.violations.is_empty(), "{:?}", report.violations);
}

#[test]
fn capture_take_reads_unknown_value_without_executing_source_or_metadata_closure() {
    let mut captured_body = body("captured_body", vec![call("os_read")]);
    captured_body.closure = Some(77);
    let metadata = body(
        "metadata",
        vec![
            Stmt::Assign(
                0,
                Rvalue::CaptureTake {
                    index: 0,
                    ty: ty::TyId(0),
                },
            ),
            Stmt::Assign(
                1,
                Rvalue::ClosureCtor {
                    id: 77,
                    captures: vec![Operand::Move(0)],
                    ty: ty::TyId(0),
                },
            ),
        ],
    );
    let drive = body(
        "drive",
        vec![
            Stmt::Assign(
                0,
                Rvalue::CaptureTake {
                    index: 0,
                    ty: ty::TyId(0),
                },
            ),
            enter(),
            Stmt::Assign(
                1,
                Rvalue::AsyncPoll {
                    task: Operand::Copy(0),
                },
            ),
            Stmt::ParallelExit,
        ],
    );
    let mir = program(vec![captured_body, metadata, drive]);
    let contracts = pure_boundaries(&mir);
    let report = analyze(&mir, &contracts);
    assert_eq!(report.callables[&mir.bodies[1].key].call, Effects::NONE);
    assert_eq!(report.violations.len(), 1);
    assert_eq!(report.violations[0].site.body, mir.bodies[2].key);
    assert_eq!(report.violations[0].effects.call, Effects::UNKNOWN);
}

#[test]
fn recursive_consumers_observe_late_effect_changes() {
    let mir = program(vec![
        body("outer", vec![call("first")]),
        body("first", vec![call("second")]),
        body("second", vec![call("first"), call("leaf")]),
        body("leaf", vec![call("external_io")]),
        body("unrelated", vec![]),
    ]);
    let report = analyze(&mir, &Contracts::default());
    for body in &mir.bodies[..4] {
        assert_eq!(report.callables[&body.key].call, Effects::UNKNOWN);
    }
    assert_eq!(report.callables[&mir.bodies[4].key].call, Effects::NONE);
}

#[test]
fn incremental_effects_invalidate_transitive_readers_and_layout() {
    let mut mir = program(vec![
        body("root", vec![call("mid")]),
        body("mid", vec![call("leaf")]),
        body("leaf", vec![]),
        body("other", vec![]),
    ]);
    let valid = mir.bodies.iter().map(|b| b.name.clone()).collect();
    let mut cache = EffectCache::default();
    let run = |m: &Mir, contracts: Contracts, cache: &mut EffectCache| {
        let expected = analyze(m, &contracts);
        let got = analyze_cached(m, contracts, &valid, cache);
        assert_eq!(expected, got);
        got.callables[&mir::body_key("root", 0)].call
    };
    assert_eq!(run(&mir, pure_boundaries(&mir), &mut cache), Effects::NONE);
    assert_eq!(cache.hits, 0);
    for _ in 0..2 {
        run(&mir, pure_boundaries(&mir), &mut cache);
        assert_eq!(cache.hits, 4);
    }
    // Identical source and MIR, different implicit cleanup contract.
    let mut changed = pure_boundaries(&mir);
    changed
        .boundaries
        .get_mut(&Site {
            body: mir.bodies[2].key.clone(),
            block: 0,
            statement: 0,
        })
        .unwrap()
        .effects = Effects::UNKNOWN;
    assert_eq!(run(&mir, changed, &mut cache), Effects::UNKNOWN);
    assert_eq!(cache.hits, 1);
    assert_eq!(run(&mir, pure_boundaries(&mir), &mut cache), Effects::NONE);
    assert_eq!(cache.hits, 1);
    mir.bodies.swap(1, 2);
    run(&mir, pure_boundaries(&mir), &mut cache);
    assert_eq!(cache.hits, 4);
    mir.bodies.pop();
    run(&mir, pure_boundaries(&mir), &mut cache);
    assert_eq!(cache.hits, 0);
}

#[test]
fn growth_remaps_task_origins_and_invalidates_previously_unknown_calls() {
    let mut task = body("work", vec![call("io")]);
    task.async_task = Some(ty::TyId(0));
    let mut factory = body("factory", vec![call("work")]);
    factory.blocks[0].term = Terminator::Return(Some(Operand::Move(0)));
    let mut m = program(vec![
        body("outer", vec![call("caller")]),
        body("caller", vec![call("new")]),
        factory,
        task,
    ]);
    let valid = m.bodies.iter().map(|b| b.name.clone()).collect();
    let mut cache = EffectCache::default();
    let first = analyze_cached(&m, pure_boundaries(&m), &valid, &mut cache);
    assert_eq!(first.callables[&m.bodies[0].key].call, Effects::UNKNOWN);
    m.bodies.insert(0, body("new", vec![]));
    let report = analyze_cached(&m, pure_boundaries(&m), &valid, &mut cache);
    assert_eq!(report, analyze(&m, &pure_boundaries(&m)));
    assert_eq!(report.callables[&m.bodies[1].key].call, Effects::NONE);
    assert_eq!(cache.hits, 2);
    assert_eq!(cache.summaries[3].returned.tasks, BTreeSet::from([4]));
}

#[test]
fn edited_body_can_gain_a_cpu_violation_after_a_negative_cache_hit() {
    let mut m = program(vec![body("root", vec![call("os_read")])]);
    let mut cache = EffectCache::default();
    let valid = HashSet::from([m.bodies[0].name.clone()]);
    for _ in 0..2 {
        let report = analyze_cached(&m, Contracts::default(), &valid, &mut cache);
        assert!(report.violations.is_empty());
        assert!(cache.no_point_checks.contains(&m.bodies[0].key));
    }
    m.bodies[0] = body(
        "root",
        vec![
            Stmt::ParallelEnter {
                iteration: false,
                request: Default::default(),
            },
            call("os_read"),
            Stmt::ParallelExit,
        ],
    );
    let report = analyze_cached(&m, Contracts::default(), &HashSet::new(), &mut cache);
    assert_eq!(report, analyze(&m, &Contracts::default()));
    assert_eq!(report.violations.len(), 1);
}
