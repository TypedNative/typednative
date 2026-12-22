//! High-level IR (HIR) for TypedNative.
//!
//! HIR is resolved and desugared: `if let`, `while let`, `for...of`, and
//! `for...in` are expanded into a small core; template strings become `Format`;
//! access intents are explicit on locals.
//!
//! Follows `docs/plans/phase-04-hir.md`.

pub mod data;
pub mod escape;
pub mod fixed_address;
pub mod lower;
mod protected_maps;
pub mod report;
pub mod surface;
pub mod thread_capture;

pub use data::{
    AtomicOp, AtomicOrder, Body, Callee, CaptureMeta, CaptureUse, ClosureFn, Const, ConstOperand,
    ElseResidual, EnvSource, Expr, Hir, HirAccess, HirFn, HirLocalId, HirPredicate, LocalDecl,
    LoopKind, MaskTestOp, MathBinaryOp, MathUnaryOp, ParallelStorage, PredOperand, ReduceOp, Stmt,
    SyncPolicy, VariantRef,
};
pub use lower::{lower, lower_cached, Lowered};
pub use report::{dump, expr_type};

#[cfg(test)]
mod tests {
    use super::*;
    use parser::parse;
    use span::SourceMap;

    #[test]
    fn generic_task_extractor_call_binds_place_but_keeps_qualified_call_type() {
        let (hir, checked) = lower_async_modules("import core.task; struct V { n: i32 } trusted async function borrow(write v: V): write V { return place(Ptr<V>.from_address(address_of(v))); } function extract<T>(move t: task.Task<T>): T { return await t; } trusted function main(): void { let v = V(41); let write r = extract(borrow(write v)); r.n = 42; }");
        assert_eq!(checked.place_calls.len(), 1);
        let (value, logical) = hir
            .functions
            .iter()
            .flat_map(|f| &f.body.stmts)
            .find_map(|s| match s {
                Stmt::Let {
                    init: Some(Expr::Place { value, ty }),
                    ..
                } if matches!(value.as_ref(), Expr::Call { .. }) => Some((value, ty)),
                _ => None,
            })
            .expect("non-owning extractor binding");
        let Expr::Call {
            callee: Callee::Direct { def, .. },
            ty,
            ..
        } = value.as_ref()
        else {
            panic!("extractor call")
        };
        assert!(
            matches!(checked.cx.kind(*ty), ty::TyKind::QualifiedOutput(t, ast::Access::Write) if t == logical)
        );
        assert_ne!(
            ty, logical,
            "call keeps the access descriptor; binding uses the pointee value type"
        );
        let output = ty::call_output_info(&checked.cx, &checked.tables, *def, *ty);
        assert_eq!(output.ty, *logical);
        assert!(output.is_place(&checked.cx));
    }

    #[test]
    fn async_output_access_await_binds_a_place_in_hir() {
        let (hir, checked) = lower_async_modules("struct V { n: i32 } trusted async function borrow(write v: V): write V { return place(Ptr<V>.from_address(address_of(v))); } function id<T>(move x: T): T { return x; } trusted function main(): void { let v = V(41); let t = id(borrow(write v)); let write r = await t; r.n = 42; }");
        let (&def, &logical) = checked.tables.async_outputs.iter().next().unwrap();
        let constructor = checked.tables.fn_sigs[&def].ret;
        let output = ty::task_output_info(&checked.cx, &checked.tables, constructor).unwrap();
        assert_eq!(output.ty, logical);
        assert_eq!(output.access, Some(ast::Access::Write));
        assert!(output.is_place(&checked.cx));
        assert_eq!(
            ty::logical_output_info(&checked.cx, &checked.tables, def),
            Some(output)
        );
        assert!(ty::tables::logical_returns_place(
            &checked.cx,
            &checked.tables,
            def
        ));
        assert!(
            !ty::tables::returns_place(&checked.cx, &checked.tables, def),
            "the constructor returns an owned Task, never a place"
        );
        assert!(!ty::returns_view(&checked, def));
        assert!(
            ty::needs_drop(&checked, constructor),
            "the borrowed output does not make the Task handle borrowed"
        );
        assert_eq!(checked.place_calls.len(), 1);
        assert!(hir.functions.iter().flat_map(|f| &f.body.stmts).any(|s| matches!(s, Stmt::Let { init: Some(Expr::Place { value, .. }), .. } if matches!(value.as_ref(), Expr::Await { .. }))), "await must produce the existing non-owning place-binding shape");
    }

    #[test]
    fn async_await_capture_covers_task_copy_and_nested_forwarding() {
        for (input, copy) in [("i32", true), ("task.Task<void>", false)] {
            let (hir, checked) = lower_async_modules(&format!("import core.task; function launch(move x: {input}): void {{ concurrent {{ spawn {{ let y = await x; }}; }} }}"));
            let outline = hir.closures.iter().find(|c| c.is_async).unwrap();
            let capture = &outline.captures[0];
            assert!(capture.by_move && !capture.by_ref, "{input}");
            assert_eq!(
                ty::is_copy(&checked, capture.ty),
                copy,
                "specialization retains actual Copy policy"
            );
            let Stmt::Let {
                init: Some(Expr::Await { value, .. }),
                ..
            } = &outline.body.stmts[0]
            else {
                panic!("await")
            };
            assert_eq!(
                matches!(value.as_ref(), Expr::Move { .. }),
                !copy,
                "only concrete Task await consumes its operand in HIR"
            );
        }
        let (hir, _) = lower_async_modules("function launch<T>(move x: T): void { concurrent { spawn { concurrent { spawn { let y = await x; } } } } }");
        assert_eq!(hir.closures.len(), 2);
        assert!(hir.closures.iter().all(|c| c.is_async
            && c.captures.len() == 1
            && c.captures[0].by_move
            && !c.captures[0].by_ref));
        let outer = hir.closures.last().unwrap();
        let Stmt::Concurrent { body } = &outer.body.stmts[0] else {
            panic!("nested scope")
        };
        let Stmt::Spawn { body, .. } = &body[0] else {
            panic!("nested spawn")
        };
        let Stmt::Expr(Expr::Call {
            callee: Callee::Indirect(closure),
            ..
        }) = &body[0]
        else {
            panic!("outline constructor")
        };
        let Expr::Closure { captures, .. } = closure.as_ref() else {
            panic!("capture use")
        };
        assert!(captures[0].by_move && !captures[0].by_ref);
        assert!(
            captures[0].env.is_some_and(|env| !env.by_ref),
            "forward the owned capture, not a borrowed snapshot"
        );
    }

    #[test]
    fn ready_await_does_not_force_sync_closure_capture_to_move() {
        let (hir, _) = lower_async_modules(
            "function run(move x: i32): void { let f = () => { let y = await x; }; f(); }",
        );
        let closure = hir.closures.first().unwrap();
        assert!(!closure.is_async);
        assert_eq!(closure.captures.len(), 1);
        assert!(!closure.captures[0].by_move && !closure.captures[0].by_ref);
    }

    #[test]
    fn async_await_capture_is_consuming_before_generic_specialization() {
        let (hir, checked) = lower_async_modules(
            "function launch<T>(move x: T): void { concurrent { spawn { let y = await x; }; } }",
        );
        let outline = hir
            .closures
            .iter()
            .find(|c| c.is_async)
            .expect("async outline");
        assert_eq!(outline.captures.len(), 1);
        assert!(
            outline.captures[0].by_move,
            "await of generic T must capture ownership for Task specialization"
        );
        assert!(
            !outline.captures[0].by_ref,
            "await must not consume a borrowed environment field"
        );
        assert!(matches!(
            checked.cx.kind(outline.captures[0].ty),
            ty::TyKind::Param(_)
        ));
        let Stmt::Let {
            init: Some(Expr::Await { ty, .. }),
            ..
        } = &outline.body.stmts[0]
        else {
            panic!("retained await")
        };
        assert!(
            matches!(checked.cx.kind(*ty), ty::TyKind::Awaited(_)),
            "capture policy cannot assume that a generic await is ready"
        );
        let launcher = hir
            .functions
            .iter()
            .find(|f| {
                f.body
                    .stmts
                    .iter()
                    .any(|s| matches!(s, Stmt::Concurrent { .. }))
            })
            .unwrap();
        let Stmt::Concurrent { body } = &launcher.body.stmts[0] else {
            panic!("scope")
        };
        let Stmt::Spawn { body, .. } = &body[0] else {
            panic!("spawn")
        };
        let Stmt::Expr(Expr::Call {
            callee: Callee::Indirect(closure),
            ..
        }) = &body[0]
        else {
            panic!("outline call")
        };
        let Expr::Closure { captures, .. } = closure.as_ref() else {
            panic!("capture use")
        };
        assert!(captures[0].by_move && !captures[0].by_ref && !captures[0].write);
    }

    #[test]
    fn async_capture_write_distinguishes_borrowed_reads_from_writes() {
        let (hir, _) = lower_async_modules("import core.task; function read_task(read t: task.Task<void>): void {} function put(write x: i32): void { x = 7; } function main(): void { let t = task.yield_now(); let write x = 1; concurrent { spawn { read_task(t); } spawn { put(write x); } spawn { x = 9; } } }");
        let main = hir
            .functions
            .iter()
            .find(|f| {
                f.body
                    .stmts
                    .iter()
                    .any(|s| matches!(s, Stmt::Concurrent { .. }))
            })
            .unwrap();
        let body = main
            .body
            .stmts
            .iter()
            .find_map(|s| match s {
                Stmt::Concurrent { body } => Some(body),
                _ => None,
            })
            .unwrap();
        for (spawn, write) in body.iter().zip([false, true, true]) {
            let Stmt::Spawn { body, .. } = spawn else {
                panic!("spawn")
            };
            let Stmt::Expr(Expr::Call {
                callee: Callee::Indirect(closure),
                ..
            }) = &body[0]
            else {
                panic!("outline call")
            };
            let Expr::Closure { captures, .. } = closure.as_ref() else {
                panic!("closure")
            };
            assert_eq!(captures.len(), 1);
            assert!(captures[0].by_ref, "including the noncopyable read capture");
            assert_eq!(captures[0].write, write);
        }
    }

    #[test]
    fn async_method_hir_uses_logical_output() {
        let (hir, checked) = lower_async_modules("struct S { async function get(self): i32 { return 42; } } interface I { async function fallback(self): i32 { return 42; } } S implements I {} function main(): void { let s = S(); let x: i32 = await s.get(); let y: i32 = await s.fallback(); }");
        assert_eq!(checked.tables.async_outputs.len(), 2);
        for (&def, &output) in &checked.tables.async_outputs {
            assert_eq!(
                hir.functions
                    .iter()
                    .find(|f| f.def == def)
                    .expect("method body")
                    .body
                    .ret,
                output
            );
        }
    }

    #[test]
    fn async_spawn_without_async_token_and_nested_capture_forwarding() {
        let (hir, checked) = lower_async_modules("function put(write x: i32): void { x = 7; } function main(): void { let write x = 1; concurrent { spawn { concurrent { spawn { put(write x); } } } } }");
        assert_eq!(hir.closures.len(), 2);
        assert!(hir
            .closures
            .iter()
            .all(|c| c.is_async && c.captures.len() == 1 && c.captures[0].by_ref));
        let outer = hir.closures.last().unwrap();
        let Stmt::Concurrent { body } = &outer.body.stmts[0] else {
            panic!("nested scope")
        };
        let Stmt::Spawn { body, .. } = &body[0] else {
            panic!("nested spawn")
        };
        let Stmt::Expr(Expr::Call {
            callee: Callee::Indirect(closure),
            ty,
            ..
        }) = &body[0]
        else {
            panic!("cold constructor")
        };
        assert_eq!(
            ty::task_output(&checked.cx, &checked.tables, *ty),
            Some(checked.cx.unit_id())
        );
        let Expr::Closure { captures, ty, .. } = closure.as_ref() else {
            panic!("closure")
        };
        assert!(captures[0].env.is_some_and(|env| env.by_ref));
        assert!(
            captures[0].write,
            "forwarded write captures retain their loan kind"
        );
        let ty::TyKind::Func(sig) = checked.cx.kind(*ty) else {
            panic!("closure type")
        };
        assert_eq!(
            ty::task_output(&checked.cx, &checked.tables, sig.ret),
            Some(checked.cx.unit_id())
        );
    }

    #[test]
    fn async_spawn_outlines_structured_captures_and_direct_task_calls() {
        let (hir, checked) = lower_async_modules("function put(write x: i32): void { x = 7; } function take(move x: i32): void {} async function child(): void {} function main(): void { let write x = 1; let y = 2; concurrent { spawn { put(write x); } spawn { take(move y); } spawn child(); } }");
        let main = hir
            .functions
            .iter()
            .find(|f| {
                f.body
                    .stmts
                    .iter()
                    .any(|s| matches!(s, Stmt::Concurrent { .. }))
            })
            .unwrap();
        let body = main
            .body
            .stmts
            .iter()
            .find_map(|s| match s {
                Stmt::Concurrent { body } => Some(body),
                _ => None,
            })
            .expect("concurrent");
        assert_eq!(body.len(), 3);
        for spawn in body {
            let Stmt::Spawn {
                body,
                kind: ast::SpawnKind::Async,
            } = spawn
            else {
                panic!("async spawn")
            };
            assert!(
                matches!(body.as_slice(), [Stmt::Expr(Expr::Call { ty, .. })] if ty::task_output(&checked.cx, &checked.tables, *ty).is_some()),
                "spawn must transfer a Task"
            );
        }
        assert_eq!(
            hir.closures.len(),
            2,
            "ordinary spawn bodies require outlines; direct Task calls do not"
        );
        assert!(hir.closures[0].captures[0].by_ref);
        assert!(hir.closures[1].captures[0].by_move);
        for closure in &hir.closures {
            assert!(closure.is_async);
            assert_eq!(closure.body.ret, checked.cx.unit_id());
        }
    }

    #[test]
    fn ready_await_is_retained_in_hir() {
        let hir = lower_text("function f(x: i32): i32 { return await x; }");
        assert!(matches!(
            &hir.functions[0].body.stmts[0],
            Stmt::Return(Some(Expr::Await { .. }))
        ));
    }

    fn lower_async_modules(text: &str) -> (Hir, ty::CheckResult) {
        let mut sm = SourceMap::new();
        let src = sm.add("async.tn", text);
        let mut loader = resolve::loader::FsModuleLoader::new(".");
        let mut found = resolve::loader::discover(&mut loader, &mut sm, src);
        assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
        let resolved = resolve::resolve_modules(&found.graph, &mut found.asts);
        assert!(resolved.errors.is_empty(), "{:?}", resolved.errors);
        let mut ast = found.asts.remove(0);
        for module in found.asts {
            ast.items.extend(module.items);
        }
        ast.items = ast
            .items
            .into_iter()
            .map(|item| item.unexport().clone())
            .collect();
        let checked = ty::check(&ast, &resolved.defs, &resolved.res);
        assert!(checked.errors.is_empty(), "{:?}", checked.errors);
        let lowered = lower(&ast, &checked, &resolved.defs, &resolved.res);
        assert!(lowered.errors.is_empty(), "{:?}", lowered.errors);
        (lowered.into_hir(), checked)
    }

    #[test]
    fn async_hir_keeps_logical_body_and_consumes_task_await_operand() {
        let (hir, check) = lower_async_modules("async function answer(): i32 { return 42; } function main(): i32 { let t = answer(); return await t; }");
        let (&def, &output) = check.tables.async_outputs.iter().next().unwrap();
        let function = hir.functions.iter().find(|f| f.def == def).unwrap();
        assert_eq!(function.body.ret, output);
        let awaiting = hir
            .functions
            .iter()
            .find(|f| {
                f.body
                    .stmts
                    .iter()
                    .any(|s| matches!(s, Stmt::Return(Some(Expr::Await { .. }))))
            })
            .unwrap();
        let Stmt::Return(Some(Expr::Await { value, ty })) = awaiting.body.stmts.last().unwrap()
        else {
            panic!("retained await")
        };
        assert_eq!(*ty, check.cx.i32_id());
        assert!(
            matches!(value.as_ref(), Expr::Move { .. }),
            "Task await must consume its operand"
        );
        let mut used = Vec::new();
        escape::collect_expr_locals(value, &mut used);
        assert!(
            !used.is_empty(),
            "await operand remains visible to capture analysis"
        );
    }

    #[test]
    fn generic_await_hir_retains_projection_without_premature_move() {
        let (hir, check) =
            lower_async_modules("function drive<T>(x: T): void { let y = await x; }");
        let function = hir
            .functions
            .iter()
            .find(|f| f.body.locals.iter().any(|l| l.name.as_ref() == "y"))
            .unwrap();
        let Stmt::Let {
            init: Some(Expr::Await { value, ty }),
            ..
        } = &function.body.stmts[0]
        else {
            panic!("generic await")
        };
        assert!(matches!(check.cx.kind(*ty), ty::TyKind::Awaited(_)));
        assert!(!matches!(value.as_ref(), Expr::Move { .. }));
        let mut used = Vec::new();
        escape::collect_expr_locals(
            &Expr::Await {
                value: value.clone(),
                ty: *ty,
            },
            &mut used,
        );
        assert_eq!(used, function.body.params);
    }

    #[test]
    fn async_task_capture_stays_local_but_cpu_spawn_rejects_thread_bound_task() {
        for (scope, rejects) in [("concurrent", false), ("parallel", true)] {
            let (hir, checked) = lower_async_modules(&format!("import core.task; function use_task(read t: task.Task<void>): void {{ }} function main(): void {{ let t = task.yield_now(); {scope} {{ spawn {{ use_task(t); }} }} }}"));
            let errors = thread_capture::check(&hir, &checked);
            assert_eq!(
                errors.iter().any(|e| e.code == "E4702"),
                rejects,
                "{scope}: {errors:?}"
            );
        }
    }

    /// Like [`lower_text`], but keeps the lowering error channel (P04.4.1).
    fn lower_text_lowered(text: &str) -> Lowered {
        let mut sm = SourceMap::new();
        let src = sm.add("t.tn", text);
        let parsed = parse(&sm, src);
        assert!(parsed.errors.is_empty(), "parse: {:?}", parsed.errors);
        let resolved = resolve::resolve(&parsed.ast, src);
        assert!(resolved.errors.is_empty(), "resolve: {:?}", resolved.errors);
        let checked = ty::check(&parsed.ast, &resolved.defs, &resolved.res);
        assert!(checked.errors.is_empty(), "typeck: {:?}", checked.errors);
        lower(&parsed.ast, &checked, &resolved.defs, &resolved.res)
    }

    fn lower_text(text: &str) -> Hir {
        let mut sm = SourceMap::new();
        let src = sm.add("t.tn", text);
        let parsed = parse(&sm, src);
        assert!(parsed.errors.is_empty(), "parse: {:?}", parsed.errors);
        let resolved = resolve::resolve(&parsed.ast, src);
        assert!(resolved.errors.is_empty(), "resolve: {:?}", resolved.errors);
        let checked = ty::check(&parsed.ast, &resolved.defs, &resolved.res);
        assert!(checked.errors.is_empty(), "typeck: {:?}", checked.errors);
        lower(&parsed.ast, &checked, &resolved.defs, &resolved.res).into_hir()
    }

    #[test]
    fn cancellation_inside_one_large_hir_item() {
        let text = format!("function f(): void {{ {} }}", "print(1);".repeat(4096));
        let mut sm = SourceMap::new();
        let src = sm.add("large.tn", &text);
        let parsed = parse(&sm, src);
        assert!(parsed.errors.is_empty());
        let resolved = resolve::resolve(&parsed.ast, src);
        let checked = ty::check(&parsed.ast, &resolved.defs, &resolved.res);
        assert!(checked.errors.is_empty(), "{:?}", checked.errors);
        let cancelled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            diag::cancel::with_test_cancel_after(512, || {
                lower(&parsed.ast, &checked, &resolved.defs, &resolved.res)
            })
        }));
        assert!(
            cancelled.is_err(),
            "one large HIR item must observe cancellation"
        );
        assert!(cancelled.err().unwrap().is::<diag::cancel::Cancelled>());
        assert!(!diag::cancel::is_cancelled());
        let complete = lower(&parsed.ast, &checked, &resolved.defs, &resolved.res);
        assert!(complete.errors.is_empty());
        assert_eq!(complete.hir.functions.len(), 1);
    }

    fn contains_loop(stmts: &[Stmt]) -> bool {
        stmts.iter().any(|s| match s {
            Stmt::Loop { .. } => true,
            Stmt::Block(body) => contains_loop(body),
            Stmt::If { then, els, .. } => contains_loop(then) || contains_loop(els),
            _ => false,
        })
    }

    fn expr_has_variant(expr: &Expr) -> bool {
        match expr {
            Expr::HasVariant { .. } => true,
            Expr::Unary { operand, .. } => expr_has_variant(operand),
            _ => false,
        }
    }

    fn has_variant(stmts: &[Stmt]) -> bool {
        stmts.iter().any(|s| match s {
            Stmt::If { cond, then, els } => {
                expr_has_variant(cond) || has_variant(then) || has_variant(els)
            }
            Stmt::Loop { body, .. } => has_variant(body),
            Stmt::Block(body) => has_variant(body),
            _ => false,
        })
    }

    /// A04-06: lowering a checked program reports no error, so the E9000
    /// channel stays empty on the happy path.
    #[test]
    fn lowering_reports_no_errors_for_a_checked_program() {
        let lowered = lower_text_lowered("function f(a: i32): i32 { return a + 1; }");
        assert!(lowered.errors.is_empty(), "{:?}", lowered.errors);
        assert_eq!(lowered.hir.functions.len(), 1);
    }

    /// A04-06: a caller that ignores the channel panics instead of silently
    /// handing an `Expr::Error` placeholder to analyses and codegen.
    #[test]
    fn a_lowering_error_cannot_be_ignored() {
        let lowered = lower_text_lowered("function f(): void {}");
        let poisoned = Lowered {
            hir: lowered.hir,
            errors: vec![diag::Diagnostic::error(
                "E9000",
                "internal compiler error: an expression could not be lowered",
            )],
        };
        let outcome =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| poisoned.into_hir()));
        assert!(
            outcome.is_err(),
            "into_hir must refuse a lowered program with errors"
        );
    }

    #[test]
    fn lowers_simple_function() {
        let hir = lower_text("function f(a: i32): i32 { return a + 1; }");
        assert_eq!(hir.functions.len(), 1);
        assert_eq!(hir.functions[0].body.params.len(), 1);
    }

    #[test]
    fn lowers_for_of_to_loop() {
        let hir = lower_text("function f(xs: [i32]): void { for x of xs { print(x); } }");
        assert!(contains_loop(&hir.functions[0].body.stmts));
    }

    #[test]
    fn lowers_if_let_to_has_variant() {
        let hir = lower_text(
            "struct U { n: i32 }\n\
             function f(o: U?): void { if (let u = o) { print(u); } }",
        );
        assert!(has_variant(&hir.functions[0].body.stmts));
    }

    #[test]
    fn lowers_while_let() {
        let hir = lower_text(
            "function pop(t: i32): i32? { return t; }\n\
             function f(t: i32): void { while (let item = pop(t)) { print(item); } }",
        );
        assert!(contains_loop(&hir.functions[1].body.stmts));
        assert!(has_variant(&hir.functions[1].body.stmts));
    }

    #[test]
    fn lowers_template_to_format() {
        let hir = lower_text(
            "struct U { name: string }\n\
             function f(u: U): string { return `Hi ${u.name}`; }",
        );
        fn has_format(stmts: &[Stmt]) -> bool {
            stmts.iter().any(|s| {
                matches!(
                    s,
                    Stmt::Return(Some(Expr::Format { .. })) | Stmt::Expr(Expr::Format { .. })
                )
            })
        }
        assert!(has_format(&hir.functions[0].body.stmts));
    }
}
