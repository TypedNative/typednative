//! Definite-initialization, contract, and lifecycle checks over MIR (Phase 45,
//! E4505/E4507/E4509).
//!
//! Thin orchestrator: the three error families live in [`crate::init`]
//! (definite initialization, E4505), [`crate::contracts`] (resource-state
//! contracts E4507 and the program-exit obligation E4508), and
//! [`crate::lifecycle`] (program-storage lifecycle, E4509). This module
//! runs them in issue order and concatenates the diagnostics, so the
//! pipeline call site is unchanged.

use diag::Diagnostic;
use mir::Mir;
use resolve::DefTable;
use ty::TypeTables;

/// Reports reads of bindings that are not definitely initialized on every
/// path reaching them (**E4505**), unmet resource-state contracts
/// (**E4507**): a `requires` predicate the caller cannot prove at a call, or
/// an `ensures` predicate the callee's body does not establish at some exit,
/// `NeedsDrop` program storage left `live`/`initializing` at normal program
/// exit (**E4508**), and reads/moves of program storage whose lifecycle
/// state makes them unavailable (**E4509**).
pub fn check(
    mir: &Mir,
    tables: &TypeTables,
    defs: &DefTable,
    cx: &ty::TyCtx,
    struct_instances: &[ty::StructInstance],
) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    let entry_owner = mir.entry_body(defs).map(|body| body.owner);
    let calls = crate::lifecycle::call_summaries(mir);
    // CR-analyses-09: solve each body's must-dataflow once and share it with
    // the init, contract and lifecycle passes (each pass used to re-solve the
    // identical fixpoint). The family order of the diagnostics is preserved.
    let solved: Vec<crate::init::Solved> = mir
        .bodies
        .iter()
        .map(|body| crate::init::solve_body(body, tables, defs, entry_owner, &calls))
        .collect();
    for (body, solved) in mir.bodies.iter().zip(&solved) {
        crate::init::check_init_solved(body, tables, defs, solved, &calls, &mut errors);
    }
    for (body, solved) in mir.bodies.iter().zip(&solved) {
        crate::contracts::check_contracts_solved(
            body,
            tables,
            defs,
            entry_owner,
            solved,
            &calls,
            &mut errors,
        );
    }
    if let Some(entry) = mir.entry_body(defs) {
        if let Some(index) = mir.bodies.iter().position(|body| body.owner == entry.owner) {
            errors.extend(crate::contracts::check_program_exit_solved(
                entry,
                tables,
                defs,
                cx,
                struct_instances,
                &solved[index],
                &calls,
            ));
        }
    }
    for (body, solved) in mir.bodies.iter().zip(&solved) {
        crate::lifecycle::check_lifecycle_solved(body, tables, defs, solved, &calls, &mut errors);
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    use hir::{Const, HirAccess};
    use mir::{
        AccessDecl, BasicBlock, LocalDecl, MirBody, Operand, ReadTarget, Rvalue, Stmt, Terminator,
    };
    use resolve::{DefId, DefTable};
    use span::{BytePos, Span};
    use symbol::sym;
    use ty::{TyCtx, TyId, TypeTables};

    use crate::init::rvalue_uses;

    fn span(lo: u32, hi: u32) -> Span {
        Span::new(span::SourceId(0), BytePos(lo), BytePos(hi))
    }

    fn local(id: u32, name: &str, ty: TyId, span: Span) -> LocalDecl {
        LocalDecl {
            id,
            name: sym(name),
            ty,
            access: HirAccess::Owned,
            storage: None,
            span,
            align: None,
            parallel: None,
            scope: u32::MAX,
        }
    }

    fn i32_const(v: i64) -> Rvalue {
        Rvalue::Use(Operand::Const(Const::Int(v), TyId(0)))
    }

    fn setup() -> (TypeTables, DefTable, Span) {
        let mut tables = TypeTables::default();
        let decl = span(20, 25);
        tables.uninit_let_spans.insert(decl);
        (tables, DefTable::default(), decl)
    }

    /// A one-param body: `%0: bool` (param), `%1: i32` (the tracked binding,
    /// declared at `decl`), `%2: i32` (result temp). The then/else arms join
    /// at bb3, which optionally reads `%1`.
    fn join_body(
        decl: Span,
        then_stmts: Vec<Stmt>,
        else_stmts: Vec<Stmt>,
        read_after: bool,
    ) -> Mir {
        let mut cx = TyCtx::new();
        let bool_ty = cx.bool();
        let i32_ty = cx.i32_id();
        let locals = vec![
            local(0, "cond", bool_ty, span(0, 5)),
            local(1, "value", i32_ty, decl),
            local(2, "tmp", i32_ty, span(50, 53)),
        ];
        let tail_stmts = if read_after {
            vec![Stmt::Assign(2, Rvalue::Use(Operand::Copy(1)))]
        } else {
            vec![]
        };
        let body = MirBody {
            return_access: None,
            async_task: None,
            owner: DefId(0),
            key: mir::body_key("test", 0),
            name: "tn_f0".to_string(),
            closure: None,
            capture_tys: Vec::new(),
            has_env: false,
            ret: i32_ty,
            arg_count: 1,
            locals,
            access: Vec::<AccessDecl>::new(),
            blocks: vec![
                BasicBlock {
                    stmts: Vec::new(),
                    term: Terminator::Branch {
                        cond: Operand::Copy(0),
                        then_block: 1,
                        else_block: 2,
                    },
                },
                BasicBlock {
                    stmts: then_stmts,
                    term: Terminator::Goto(3),
                },
                BasicBlock {
                    stmts: else_stmts,
                    term: Terminator::Goto(3),
                },
                BasicBlock {
                    stmts: tail_stmts,
                    term: Terminator::Return(Some(Operand::Copy(2))),
                },
            ],
            entry: 0,
            read_spans: HashMap::new(),
        };
        Mir {
            bodies: vec![body],
            destructor_glue: HashMap::new(),
            generation: 0,
            instance_names: Default::default(),
        }
    }

    #[test]
    fn if_without_else_leaves_join_maybe_uninitialized() {
        let (tables, defs, decl) = setup();
        let mir = join_body(decl, vec![Stmt::Assign(1, i32_const(10))], Vec::new(), true);
        let errors = check(&mir, &tables, &defs, &TyCtx::new(), &[]);
        assert_eq!(errors.len(), 1, "{:?}", errors);
        assert_eq!(errors[0].code, "E4505");
        assert!(errors[0].message.contains("`value`"), "{:?}", errors[0]);
    }

    #[test]
    fn if_with_else_initializing_on_both_paths_is_clean() {
        let (tables, defs, decl) = setup();
        let mir = join_body(
            decl,
            vec![Stmt::Assign(1, i32_const(10))],
            vec![Stmt::Assign(1, i32_const(20))],
            true,
        );
        let errors = check(&mir, &tables, &defs, &TyCtx::new(), &[]);
        assert!(errors.is_empty(), "{:?}", errors);
    }

    #[test]
    fn loop_carried_assignment_does_not_initialize_after_the_loop() {
        let (tables, defs, decl) = setup();
        let mut cx = TyCtx::new();
        let bool_ty = cx.bool();
        let i32_ty = cx.i32_id();
        // bb1 (the backedge block) assigns `%1`, so `%1` is initialized only
        // on the loop path — never on the entry path that reaches bb2.
        let body = MirBody {
            return_access: None,
            async_task: None,
            owner: DefId(0),
            key: mir::body_key("test", 0),
            name: "tn_f0".to_string(),
            closure: None,
            capture_tys: Vec::new(),
            has_env: false,
            ret: i32_ty,
            arg_count: 1,
            locals: vec![
                local(0, "cond", bool_ty, span(0, 5)),
                local(1, "value", i32_ty, decl),
                local(2, "tmp", i32_ty, span(50, 53)),
            ],
            access: Vec::new(),
            blocks: vec![
                BasicBlock {
                    stmts: Vec::new(),
                    term: Terminator::Branch {
                        cond: Operand::Copy(0),
                        then_block: 1,
                        else_block: 2,
                    },
                },
                BasicBlock {
                    stmts: vec![Stmt::Assign(1, i32_const(1))],
                    term: Terminator::Goto(0),
                },
                BasicBlock {
                    stmts: vec![Stmt::Assign(2, Rvalue::Use(Operand::Copy(1)))],
                    term: Terminator::Return(Some(Operand::Copy(2))),
                },
            ],
            entry: 0,
            read_spans: HashMap::new(),
        };
        let mir = Mir {
            bodies: vec![body],
            destructor_glue: HashMap::new(),
            generation: 0,
            instance_names: Default::default(),
        };
        let errors = check(&mir, &tables, &defs, &TyCtx::new(), &[]);
        assert_eq!(errors.len(), 1, "{:?}", errors);
        assert_eq!(errors[0].code, "E4505");
    }

    #[test]
    fn assignment_before_the_loop_stays_initialized_after_it() {
        let (tables, defs, decl) = setup();
        let mut cx = TyCtx::new();
        let bool_ty = cx.bool();
        let i32_ty = cx.i32_id();
        // bb0 assigns first, so both the loop path and the exit path see `%1`
        // initialized.
        let body = MirBody {
            return_access: None,
            async_task: None,
            owner: DefId(0),
            key: mir::body_key("test", 0),
            name: "tn_f0".to_string(),
            closure: None,
            capture_tys: Vec::new(),
            has_env: false,
            ret: i32_ty,
            arg_count: 1,
            locals: vec![
                local(0, "cond", bool_ty, span(0, 5)),
                local(1, "value", i32_ty, decl),
                local(2, "tmp", i32_ty, span(50, 53)),
            ],
            access: Vec::new(),
            blocks: vec![
                BasicBlock {
                    stmts: vec![Stmt::Assign(1, i32_const(1))],
                    term: Terminator::Branch {
                        cond: Operand::Copy(0),
                        then_block: 1,
                        else_block: 2,
                    },
                },
                BasicBlock {
                    stmts: vec![Stmt::Assign(1, i32_const(2))],
                    term: Terminator::Goto(2),
                },
                BasicBlock {
                    stmts: vec![Stmt::Assign(2, Rvalue::Use(Operand::Copy(1)))],
                    term: Terminator::Return(Some(Operand::Copy(2))),
                },
            ],
            entry: 0,
            read_spans: HashMap::new(),
        };
        let mir = Mir {
            bodies: vec![body],
            destructor_glue: HashMap::new(),
            generation: 0,
            instance_names: Default::default(),
        };
        let errors = check(&mir, &tables, &defs, &TyCtx::new(), &[]);
        assert!(errors.is_empty(), "{:?}", errors);
    }

    #[test]
    fn untracked_bindings_are_never_reported() {
        let (mut tables, defs, _decl) = setup();
        tables.uninit_let_spans.clear();
        let mut cx = TyCtx::new();
        let bool_ty = cx.bool();
        let i32_ty = cx.i32_id();
        // A read of `%1` with no dominating assignment — but `%1` is not a
        // participant, so there is no E4505.
        let body = MirBody {
            return_access: None,
            async_task: None,
            owner: DefId(0),
            key: mir::body_key("test", 0),
            name: "tn_f0".to_string(),
            closure: None,
            capture_tys: Vec::new(),
            has_env: false,
            ret: i32_ty,
            arg_count: 1,
            locals: vec![
                local(0, "cond", bool_ty, span(0, 5)),
                local(1, "value", i32_ty, span(20, 25)),
            ],
            access: Vec::new(),
            blocks: vec![BasicBlock {
                stmts: vec![Stmt::Assign(0, Rvalue::Use(Operand::Copy(1)))],
                term: Terminator::Return(None),
            }],
            entry: 0,
            read_spans: HashMap::new(),
        };
        let mir = Mir {
            bodies: vec![body],
            destructor_glue: HashMap::new(),
            generation: 0,
            instance_names: Default::default(),
        };
        let errors = check(&mir, &tables, &defs, &TyCtx::new(), &[]);
        assert!(errors.is_empty(), "{:?}", errors);
    }

    // -- resource-state contracts (Phase 45 increment 5, E4507) ------------

    /// Runs the whole front end on `text` and returns the definite-
    /// initialization / contract diagnostics.
    fn contract_errors(text: &str) -> Vec<Diagnostic> {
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
        check(
            &mir.mir,
            &checked.tables,
            &resolved.defs,
            &checked.cx,
            &checked.struct_instances,
        )
    }

    fn codes(errors: &[Diagnostic]) -> Vec<String> {
        errors.iter().map(|e| e.code.clone()).collect()
    }

    #[test]
    fn unmet_requires_reports_e4507_without_e4505() {
        // The callee's read is covered by the `requires` the caller must
        // prove — so the only diagnostic is the unmet precondition at the
        // call, never a spurious E4505 inside the callee.
        let errors = contract_errors(
            "let db: i32 = undefined;\n\
             function use_db(): i32 requires db is live { return db; }\n\
             function main(): void { print(use_db()); }\n",
        );
        assert_eq!(codes(&errors), ["E4507"], "{errors:?}");
        assert!(
            errors[0].message.contains("`db is live`"),
            "{:?}",
            errors[0]
        );
    }

    #[test]
    fn valid_requires_ensures_pair_is_clean() {
        // `ensures` discharges the later read in `main`, and `requires`
        // discharges the callee's read: no E4505 and no E4507 anywhere.
        let errors = contract_errors(
            "let db: i32 = undefined;\n\
             function init_db(): void ensures db is live { db = 1; }\n\
             function use_db(): i32 requires db is live { return db; }\n\
             function main(): void { init_db(); print(use_db()); print(db); }\n",
        );
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn unestablished_ensures_reports_e4507() {
        let errors = contract_errors(
            "let db: i32 = undefined;\n\
             function init_db(): void ensures db is live { }\n\
             function main(): void { init_db(); }\n",
        );
        assert_eq!(codes(&errors), ["E4507"], "{errors:?}");
        assert!(
            errors[0].message.contains("postcondition"),
            "{:?}",
            errors[0]
        );
    }

    #[test]
    fn requires_uninitialized_is_proven_at_program_start() {
        let errors = contract_errors(
            "let db: i32 = undefined;\n\
             function init_db(): void requires db is uninitialized ensures db is live { db = 7; }\n\
             function main(): void { init_db(); print(db); }\n",
        );
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn entry_requires_live_must_be_proved_at_program_start() {
        // The entry function has no caller to establish this precondition.
        // Even without a read in `main`, an undefined global cannot be Live.
        let errors = contract_errors(
            "let db: i32 = undefined;\n\
             function main(): void requires db is live { }\n",
        );
        assert_eq!(codes(&errors), ["E4507"], "{errors:?}");
        assert!(errors[0].message.contains("`db is live`"), "{errors:?}");
    }

    #[test]
    fn entry_requires_matching_startup_state_is_clean() {
        let errors = contract_errors(
            "let ready: i32 = 1;\n\
             let pending: i32 = undefined;\n\
             function main(): void requires ready is live requires pending is uninitialized { }\n",
        );
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn requires_uninitialized_is_refuted_after_the_call() {
        let errors = contract_errors(
            "let db: i32 = undefined;\n\
             function init_db(): void requires db is uninitialized ensures db is live { db = 7; }\n\
             function main(): void { init_db(); init_db(); }\n",
        );
        assert_eq!(codes(&errors), ["E4507"], "{errors:?}");
    }

    #[test]
    fn contract_check_terminates_on_mutually_recursive_pair() {
        // `ping`/`pong` form a call cycle; each declared contract is assumed
        // while the per-body state proof iterates its monotone fixpoint over
        // the finite `(Init, Uninit)` subset-lattice, so checking returns.
        let errors = contract_errors(
            "let db: i32 = undefined;\n\
             function ping(): void requires db is live ensures db is live { pong(); }\n\
             function pong(): void requires db is live ensures db is live { ping(); }\n\
             function main(): void { db = 1; ping(); }\n",
        );
        assert!(errors.is_empty(), "{errors:?}");
    }

    // -- lifecycle move-state (Phase 45 increment 6, E4509) ------------

    #[test]
    fn read_after_move_reports_e4509() {
        let errors = contract_errors(
            "let g: i32 = 0;\n\
             function main(): void { let x: i32 = move g; print(g); print(x); }\n",
        );
        assert_eq!(codes(&errors), ["E4509"], "{errors:?}");
        assert!(errors[0].message.contains("it is moved"), "{:?}", errors[0]);
    }

    #[test]
    fn move_then_reassign_restores_live_state() {
        // `Moved` is restored to `Live` by a re-assignment, so the read
        // after it is clean (design §11).
        let errors = contract_errors(
            "let g: i32 = 0;\n\
             function main(): void {\n\
                 g = 41;\n\
                 let x: i32 = move g;\n\
                 g = 42;\n\
                 print(g);\n\
                 print(x);\n\
             }\n",
        );
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn move_from_uninitialized_reports_e4509() {
        let errors = contract_errors(
            "let pending: i32;\n\
             function main(): void { let x: i32 = move pending; print(x); }\n",
        );
        assert_eq!(codes(&errors), ["E4509"], "{errors:?}");
        assert!(
            errors[0].message.contains("it is uninitialized"),
            "{:?}",
            errors[0]
        );
    }

    #[test]
    fn second_move_reports_e4509() {
        let errors = contract_errors(
            "let g: i32 = 0;\n\
             function main(): void {\n\
                 let x: i32 = move g;\n\
                 let y: i32 = move g;\n\
                 print(x);\n\
                 print(y);\n\
             }\n",
        );
        assert_eq!(codes(&errors), ["E4509"], "{errors:?}");
        assert!(
            errors[0].message.contains("cannot move out of `g`"),
            "{:?}",
            errors[0]
        );
    }

    #[test]
    fn read_after_conditional_move_reports_e4509() {
        // The `if` without `else` moves the storage on one path only: at the
        // join it may be `Moved`, so the read is E4509 rather than accepted.
        let errors = contract_errors(
            "let g: i32 = 0;\n\
             function main(): void {\n\
                 let go = true;\n\
                 if (go) { let x: i32 = move g; print(x); }\n\
                 print(g);\n\
             }\n",
        );
        assert_eq!(codes(&errors), ["E4509"], "{errors:?}");
        assert!(
            errors[0].message.contains("it may be moved"),
            "{:?}",
            errors[0]
        );
    }

    // -- lifecycle contract states (Phase 45 increment 6, E4507/E4509) ----

    #[test]
    fn valid_moved_contract_chain_is_clean() {
        // The move in `take`'s body establishes its `ensures g is moved`,
        // which discharges `observe`'s `requires g is moved` — the previously
        // inert `moved` state now proves instead of always refusing.
        let errors = contract_errors(
            "let g: i32 = 0;\n\
             function take(): i32 ensures g is moved { let x: i32 = move g; return x; }\n\
             function observe(): void requires g is moved { print(1); }\n\
             function main(): void { g = 1; print(take()); observe(); }\n",
        );
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn read_after_ensures_moved_reports_e4509() {
        let errors = contract_errors(
            "let g: i32 = 0;\n\
             function take(): i32 ensures g is moved { let x: i32 = move g; return x; }\n\
             function main(): void { g = 1; print(take()); print(g); }\n",
        );
        assert_eq!(codes(&errors), ["E4509"], "{errors:?}");
        assert!(errors[0].message.contains("it is moved"), "{:?}", errors[0]);
    }

    #[test]
    fn requires_moved_seeds_entry_state_for_e4509() {
        // The call site proves `look`'s precondition (no E4507), and the
        // seeded state makes the callee's read E4509 instead of accepted. The
        // call itself is E4509 too (Phase 45 rev 16): `look` may read `g`, which
        // `main` moved out before the call.
        let errors = contract_errors(
            "let g: i32 = 0;\n\
             function look(): i32 requires g is moved { return g; }\n\
             function main(): void { g = 1; let x: i32 = move g; print(look()); print(x); }\n",
        );
        assert_eq!(codes(&errors), ["E4509", "E4509"], "{errors:?}");
        assert!(errors[0].message.contains("it is moved"), "{:?}", errors[0]);
        assert!(
            errors[1].message.contains("cannot call `look`"),
            "{:?}",
            errors[1]
        );
    }

    #[test]
    fn requires_moved_is_decidable_and_unmet_without_a_move() {
        // `moved` is tracked now (E4509): an unmet `requires … moved`
        // reports E4507 with the precondition wording — no "not tracked"
        // inert note, and never a false accept.
        let errors = contract_errors(
            "let db: i32 = undefined;\n\
             function take(): void requires db is moved { }\n\
             function main(): void { db = 1; take(); }\n",
        );
        assert_eq!(codes(&errors), ["E4507"], "{errors:?}");
        assert!(
            errors[0].message.contains("`db is moved`"),
            "{:?}",
            errors[0]
        );
        assert!(
            errors[0].message.contains("precondition"),
            "{:?}",
            errors[0]
        );
        assert!(
            !errors[0].message.contains("not tracked"),
            "{:?}",
            errors[0]
        );
    }

    #[test]
    fn requires_dropped_and_initializing_are_decidable() {
        // No statement produces `Dropped`/`Initializing`, so `main` cannot
        // establish either precondition (E4507, decidable wording), while
        // each callee proves its own `ensures` from its `requires` seed —
        // only main's two unmet calls are reported.
        let errors = contract_errors(
            "let g: i32 = 0;\n\
             function hold(): void requires g is dropped ensures g is dropped { print(1); }\n\
             function prep(): void requires g is initializing ensures g is initializing {\n\
                 print(2);\n\
             }\n\
             function main(): void { hold(); prep(); }\n",
        );
        assert_eq!(codes(&errors), ["E4507", "E4507"], "{errors:?}");
        assert!(
            errors[0].message.contains("`g is dropped`")
                && errors[0].message.contains("precondition"),
            "{:?}",
            errors[0]
        );
        assert!(
            errors[1].message.contains("`g is initializing`")
                && errors[1].message.contains("precondition"),
            "{:?}",
            errors[1]
        );
    }

    // -- program-exit obligation (Phase 45 increment 11, E4508) ----

    #[test]
    fn needs_drop_global_live_at_exit_reports_e4508() {
        let errors = contract_errors(
            "let greeting: [i32] = [1, 2];\n\
             function main(): void { print(1); }\n",
        );
        assert_eq!(codes(&errors), ["E4508"], "{errors:?}");
        assert!(
            errors[0].message.contains("`greeting`") && errors[0].message.contains("live"),
            "{:?}",
            errors[0]
        );
        assert!(
            errors[0].message.contains("normal program exit"),
            "{:?}",
            errors[0]
        );
    }

    #[test]
    fn needs_drop_global_moved_before_exit_is_clean() {
        // Design §20's blessed path: the move transfers the destruction
        // obligation out of program storage before `main` returns.
        let errors = contract_errors(
            "let greeting: string = \"hello\";\n\
             function main(): void {\n\
                 let owned: string = move greeting;\n\
                 print(owned);\n\
             }\n",
        );
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn needs_drop_global_uninitialized_at_exit_is_clean() {
        let errors = contract_errors("let pending: string;\nfunction main(): void { print(1); }\n");
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn conditional_move_without_else_reports_e4508_may_be_live() {
        // Multi-path join: the storage is `Moved` on one path and `live` on
        // the other, so the exit obligation is unprovable — the
        // proof-based rejection (phase §6 invariant 6 discipline).
        let errors = contract_errors(
            "let handle: [i32] = [1, 2];\n\
             function main(): void {\n\
                 let go = true;\n\
                 if (go) {\n\
                     let taken: [i32] = move handle;\n\
                     print(taken[0]);\n\
                 }\n\
             }\n",
        );
        assert_eq!(codes(&errors), ["E4508"], "{errors:?}");
        assert!(
            errors[0].message.contains("may be left `live`"),
            "{:?}",
            errors[0]
        );
    }

    #[test]
    fn contract_discharge_settles_the_exit_obligation() {
        // The §22.6 teardown shape: `retire`'s body moves the value,
        // establishing its `ensures … moved`, which the caller's state
        // carries past the program exit.
        let errors = contract_errors(
            "let handle: string = \"x\";\n\
             function retire(): void requires handle is live ensures handle is moved {\n\
                 let taken: string = move handle;\n\
                 print(taken);\n\
             }\n\
             function main(): void { retire(); }\n",
        );
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn scalar_globals_have_no_exit_obligation() {
        let errors =
            contract_errors("let counter: i32 = 1;\nfunction main(): void { print(counter); }\n");
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn exit_obligation_reports_once_per_storage_across_returns() {
        // Two reachable normal exits, one deterministic report (first
        // violating exit in block order).
        let errors = contract_errors(
            "let handle: [i32] = [1, 2];\n\
             function main(): void {\n\
                 let go = true;\n\
                 if (go) {\n\
                     return;\n\
                 }\n\
                 return;\n\
             }\n",
        );
        assert_eq!(codes(&errors), ["E4508"], "{errors:?}");
    }

    #[test]
    fn rvalue_uses_matches_pre_split_coverage_per_variant() {
        // Expectations transcribed from the pre-Task-5 `rvalue_uses` match
        // (`git show 9d4d6b0:crates/analyses/src/mir_init.rs`): the exact
        // use-set per `Rvalue` variant, so walker delegation cannot silently
        // gain or drop coverage (contrast the shared `cfg::narrow_rvalue_operands`
        // used by the other passes, which returns the canonical operand set).
        use ast::{BinOp, UnOp};
        use hir::{MaskTestOp, MathBinaryOp, MathUnaryOp, ReduceOp};
        use mir::{LocalId, StaticId, VariantRef, VecSplat};

        fn uses_of(rvalue: &Rvalue) -> HashSet<ReadTarget> {
            let mut out = Vec::new();
            rvalue_uses(rvalue, &mut out);
            out.into_iter().collect()
        }
        fn locals(ids: &[LocalId]) -> HashSet<ReadTarget> {
            ids.iter().map(|&id| ReadTarget::Local(id)).collect()
        }

        let ty = TyId(0);
        let copy = |id: LocalId| Operand::Copy(id);
        let span = Span::new(span::SourceId(0), BytePos(0), BytePos(1));
        let empty: HashSet<ReadTarget> = HashSet::new();
        let cases: Vec<(Rvalue, HashSet<ReadTarget>)> = vec![
            (Rvalue::Use(copy(0)), locals(&[0])),
            (Rvalue::Use(Operand::Move(1)), locals(&[1])),
            (
                Rvalue::Use(Operand::Const(Const::Int(0), ty)),
                empty.clone(),
            ),
            (
                Rvalue::GlobalLoad {
                    def: DefId(0),
                    ty,
                    by_move: true,
                },
                HashSet::from([ReadTarget::Global(DefId(0))]),
            ),
            (
                Rvalue::StaticLoad {
                    id: StaticId {
                        def: DefId(1),
                        ty,
                        name: String::new(),
                    },
                    by_move: true,
                },
                HashSet::from([ReadTarget::Static(DefId(1))]),
            ),
            (
                // `address_of(storage)` names its target directly (Phase 45
                // increment 9) — no local operands.
                Rvalue::StorageAddr {
                    target: mir::StorageRef::Global(mir::GlobalId::host(DefId(0))),
                },
                HashSet::from([ReadTarget::Global(DefId(0))]),
            ),
            (
                Rvalue::StorageAddr {
                    target: mir::StorageRef::Static(StaticId {
                        def: DefId(1),
                        ty,
                        name: String::new(),
                    }),
                },
                HashSet::from([ReadTarget::Static(DefId(1))]),
            ),
            (
                Rvalue::Binary(BinOp::Add, copy(0), Operand::Move(1)),
                locals(&[0, 1]),
            ),
            (Rvalue::Unary(UnOp::Neg, copy(0)), locals(&[0])),
            (Rvalue::Field(copy(0), DefId(2), ty), locals(&[0])),
            (Rvalue::Index(copy(0), copy(1), ty), locals(&[0, 1])),
            (
                Rvalue::Call {
                    output_access: None,
                    def: DefId(0),
                    name: String::new(),
                    args: vec![copy(0)],
                    ty,
                    span,
                },
                locals(&[0]),
            ),
            (Rvalue::Print(copy(0)), locals(&[0])),
            (
                Rvalue::StructCtor {
                    def: DefId(0),
                    args: vec![copy(0)],
                    ty,
                },
                locals(&[0]),
            ),
            (
                Rvalue::ArrayCtor {
                    elems: vec![copy(0), copy(1)],
                    ty,
                },
                locals(&[0, 1]),
            ),
            (
                Rvalue::VectorCtor {
                    args: vec![copy(0)],
                    splat: false,
                    ty,
                },
                locals(&[0]),
            ),
            (
                Rvalue::VectorBinOp {
                    op: BinOp::Add,
                    lhs: copy(0),
                    rhs: copy(1),
                    splat: VecSplat::None,
                    ty,
                },
                locals(&[0, 1]),
            ),
            (
                Rvalue::VectorSwizzle {
                    value: copy(0),
                    lanes: vec![0],
                    ty,
                },
                locals(&[0]),
            ),
            (Rvalue::VectorReduceAdd { value: copy(0), ty }, locals(&[0])),
            (Rvalue::FloatSqrt { value: copy(0), ty }, locals(&[0])),
            (
                Rvalue::MatrixCtor {
                    cols: vec![copy(0)],
                    ty,
                },
                locals(&[0]),
            ),
            (
                Rvalue::MatrixColumn {
                    value: copy(0),
                    index: 0,
                    ty,
                },
                locals(&[0]),
            ),
            (
                Rvalue::MathUnary {
                    op: MathUnaryOp::Abs,
                    value: copy(0),
                    ty,
                },
                locals(&[0]),
            ),
            (
                Rvalue::MathBinary {
                    op: MathBinaryOp::Min,
                    lhs: copy(0),
                    rhs: copy(1),
                    ty,
                },
                locals(&[0, 1]),
            ),
            (
                Rvalue::SimdCompare {
                    op: BinOp::Eq,
                    lhs: copy(0),
                    rhs: copy(1),
                    ty,
                },
                locals(&[0, 1]),
            ),
            (
                Rvalue::SimdSelect {
                    mask: copy(0),
                    a: copy(1),
                    b: copy(2),
                    ty,
                },
                locals(&[0, 1, 2]),
            ),
            (
                Rvalue::SimdReduce {
                    op: ReduceOp::Add,
                    value: copy(0),
                    ty,
                },
                locals(&[0]),
            ),
            (
                Rvalue::MaskTest {
                    op: MaskTestOp::Any,
                    value: copy(0),
                    ty,
                },
                locals(&[0]),
            ),
            (
                Rvalue::SimdLoad {
                    slice: copy(0),
                    index: copy(1),
                    ty,
                },
                locals(&[0, 1]),
            ),
            (
                Rvalue::SimdStore {
                    slice: copy(0),
                    index: copy(1),
                    value: copy(2),
                    ty,
                },
                locals(&[0, 1, 2]),
            ),
            (
                Rvalue::Gather {
                    slice: copy(0),
                    indices: copy(1),
                    ty,
                },
                locals(&[0, 1]),
            ),
            (
                Rvalue::Scatter {
                    slice: copy(0),
                    indices: copy(1),
                    values: copy(2),
                    ty,
                },
                locals(&[0, 1, 2]),
            ),
            // `address_of(local)` is not a read of the local (Phase 45 rev 22).
            (Rvalue::AddressOf(copy(0)), empty.clone()),
            (
                Rvalue::LayoutOf {
                    of: ty,
                    is_align: false,
                },
                empty.clone(),
            ),
            (Rvalue::TypeIdOf { of: ty }, empty.clone()),
            (Rvalue::TypeNameOf { of: ty }, empty.clone()),
            (
                Rvalue::TypeMeta {
                    of: ty,
                    field: 0,
                    index: 0,
                    arg_index: 0,
                    name: String::new(),
                },
                empty.clone(),
            ),
            (Rvalue::TypeInfo { of: ty, ty }, empty.clone()),
            (Rvalue::Reflection { of: ty, ty }, empty.clone()),
            (
                Rvalue::RawRead {
                    of: ty,
                    addr: copy(0),
                },
                locals(&[0]),
            ),
            (
                Rvalue::RawWrite {
                    of: ty,
                    addr: copy(0),
                    value: copy(1),
                },
                locals(&[0, 1]),
            ),
            (
                Rvalue::IndexUnchecked(copy(0), copy(1), ty),
                locals(&[0, 1]),
            ),
            (Rvalue::IntToPtr { addr: copy(0) }, locals(&[0])),
            (Rvalue::PtrToInt { value: copy(0) }, locals(&[0])),
            (
                Rvalue::PtrRead {
                    value: copy(0),
                    of: ty,
                },
                locals(&[0]),
            ),
            (
                Rvalue::PtrWrite {
                    value: copy(0),
                    stored: copy(1),
                    of: ty,
                },
                locals(&[0, 1]),
            ),
            (
                Rvalue::PtrOffset {
                    value: copy(0),
                    index: copy(1),
                    of: ty,
                },
                locals(&[0, 1]),
            ),
            (
                Rvalue::Pin {
                    value: copy(0),
                    of: ty,
                },
                locals(&[0]),
            ),
            (
                Rvalue::Relocate {
                    value: copy(0),
                    of: ty,
                },
                locals(&[0]),
            ),
            (
                Rvalue::MemCopy {
                    dst: copy(0),
                    src: copy(1),
                    count: copy(2),
                    moving: false,
                    elem: None,
                },
                locals(&[0, 1, 2]),
            ),
            (
                Rvalue::SliceFromParts {
                    ptr: copy(0),
                    len: copy(1),
                    ty,
                },
                locals(&[0, 1]),
            ),
            (
                Rvalue::ColumnAlloc {
                    of: ty,
                    count: copy(0),
                    ty,
                },
                locals(&[0]),
            ),
            (
                Rvalue::IndexSet {
                    base: copy(0),
                    index: copy(1),
                    value: copy(2),
                    unchecked: false,
                },
                locals(&[0, 1, 2]),
            ),
            (
                Rvalue::ColumnPush {
                    base: copy(0),
                    value: copy(1),
                    ty,
                },
                locals(&[0, 1]),
            ),
            (Rvalue::Convert { value: copy(0), ty }, locals(&[0])),
            (
                Rvalue::Saturating {
                    sub: false,
                    lhs: copy(0),
                    rhs: copy(1),
                    ty,
                },
                locals(&[0, 1]),
            ),
            (
                Rvalue::TupleCtor {
                    elems: vec![copy(0)],
                    ty,
                },
                locals(&[0]),
            ),
            (
                Rvalue::TupleField {
                    value: copy(0),
                    index: 0,
                    ty,
                },
                locals(&[0]),
            ),
            (
                Rvalue::MaybeCtor {
                    some: true,
                    value: Some(copy(0)),
                    ty,
                },
                locals(&[0]),
            ),
            (
                Rvalue::MaybeCtor {
                    some: false,
                    value: None,
                    ty,
                },
                empty.clone(),
            ),
            (
                Rvalue::ResultCtor {
                    is_ok: true,
                    value: copy(0),
                    ty,
                },
                locals(&[0]),
            ),
            (Rvalue::Format(vec![copy(0), copy(1)], ty), locals(&[0, 1])),
            (
                Rvalue::HasVariant {
                    value: copy(0),
                    variant: VariantRef::OptionalSome,
                    ty,
                },
                locals(&[0]),
            ),
            (
                Rvalue::Payload {
                    by_ref: false,
                    value: copy(0),
                    variant: VariantRef::OptionalSome,
                    index: 0,
                    ty,
                },
                locals(&[0]),
            ),
            (Rvalue::Len(copy(0), ty), locals(&[0])),
            (
                Rvalue::ReadElement {
                    value: copy(0),
                    index: copy(1),
                    ty,
                },
                locals(&[0, 1]),
            ),
            (
                Rvalue::Range {
                    start: Some(copy(0)),
                    end: Some(copy(1)),
                    inclusive: true,
                    ty,
                },
                locals(&[0, 1]),
            ),
            (
                Rvalue::Range {
                    start: None,
                    end: None,
                    inclusive: false,
                    ty,
                },
                empty.clone(),
            ),
            (
                Rvalue::Is {
                    value: copy(0),
                    target: ty,
                    ty,
                },
                locals(&[0]),
            ),
            (
                Rvalue::AccessRef {
                    by_ref: false,
                    base: copy(0),
                    path: Vec::new(),
                    kind: HirAccess::Owned,
                },
                locals(&[0]),
            ),
            (
                Rvalue::ClosureCtor {
                    id: 0,
                    captures: vec![copy(0), copy(1)],
                    ty,
                },
                locals(&[0, 1]),
            ),
            (
                Rvalue::EnvLoad {
                    index: 0,
                    by_ref: false,
                    ty,
                },
                empty.clone(),
            ),
            (
                Rvalue::CallClosure {
                    callee: copy(0),
                    args: vec![copy(1)],
                    ty,
                },
                locals(&[0, 1]),
            ),
            (
                Rvalue::VirtualCall {
                    recv: copy(0),
                    slot: 0,
                    args: vec![copy(1)],
                    ty,
                    view: false,
                },
                locals(&[0, 1]),
            ),
            (
                Rvalue::InterfaceCtor {
                    value: copy(0),
                    iface: DefId(0),
                    ty,
                },
                locals(&[0]),
            ),
            (
                Rvalue::InterfaceCall {
                    recv: copy(0),
                    slot: 0,
                    args: vec![copy(1)],
                    arg_access: Vec::new(),
                    ty,
                    view: false,
                },
                locals(&[0, 1]),
            ),
            (Rvalue::Nop, empty.clone()),
        ];
        for (rvalue, expected) in &cases {
            assert_eq!(&uses_of(rvalue), expected, "{rvalue:?}");
        }
    }
}
