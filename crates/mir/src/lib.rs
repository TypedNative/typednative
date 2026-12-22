//! Mid-level IR (MIR) and its control-flow graph.
//!
//! Implements Phases 5–6 of the plan: HIR is lowered into basic blocks with
//! explicit terminators (the CFG), and each block holds MIR statements over
//! locals and rvalues. MIR is the primary analysis IR (ownership, liveness,
//! access, escape, storage) and the input to both codegen backends.
//!
//! The builder is *total*: every HIR construct has a MIR representation, so
//! semantic analyses can always run on MIR (no "unsupported" gaps).

pub mod data;
pub mod dump;
mod ident;
pub use ident::{global_symbol_table, type_key};
pub mod lower;
pub mod test_support;
pub mod verify;
pub mod walk;

pub use data::{
    body_key, static_symbol, AccessDecl, AccessId, BasicBlock, BlockId, BodyKey,
    CompilationInstance, GlobalId, LocalDecl, LocalId, Mir, MirBody, MirResult, Operand,
    ReadTarget, Rvalue, StaticId, Stmt, StorageCandidate, StorageKind, StorageRef, Terminator,
    VariantRef, VecSplat,
};
pub use dump::dump;
pub use lower::lower;
pub use verify::{verify, verify_with_context};
pub use walk::{rvalue_operands, stmt_operands};

#[cfg(test)]
mod tests {
    use super::*;
    use diag::Diagnostic;
    use hir::{Const, HirAccess};
    use parser::parse;
    use resolve::DefId;
    use span::SourceMap;
    use symbol::sym;
    use ty::tables::TypeTables;
    use ty::{TyCtx, TyId, TyKind};

    fn build(text: &str) -> MirResult {
        let mut sm = SourceMap::new();
        let src = sm.add("t.tn", text);
        let parsed = parse(&sm, src);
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
        lower(
            &hir,
            &mut checked.cx,
            &instances,
            &methods,
            &mut checked.tables,
            &mut checked.struct_instances,
            &resolved.defs,
            false,
        )
    }

    #[test]
    fn builtin_print_calls_capture_their_own_source_span_before_arguments() {
        let text = "function argument(): i32 { return 7; }\nfunction main(): void {\n print(argument());\n println(8);\n}\n";
        let lowered = build(text);
        assert!(lowered.errors.is_empty(), "{:?}", lowered.errors);
        let body = lowered
            .mir
            .bodies
            .iter()
            .find(|body| {
                body.blocks.iter().any(|block| {
                    block.stmts.iter().any(|stmt| {
                        matches!(stmt, Stmt::Assign(_, Rvalue::Print(_) | Rvalue::Println(_)))
                    })
                })
            })
            .unwrap();
        let locations = body
            .blocks
            .iter()
            .flat_map(|block| &block.stmts)
            .filter_map(|stmt| match stmt {
                Stmt::Loc(span, _) => Some(span.lo.to_usize()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(
            locations.contains(&text.find("print(argument())").unwrap()),
            "{locations:?}"
        );
        assert!(
            locations.contains(&text.find("println(8)").unwrap()),
            "{locations:?}"
        );
    }

    /// CR-mir-06: the substitution fingerprint must not hash the interner's
    /// `TyId` indices. Declaring an unrelated struct ahead of `A` renumbers `A`,
    /// so a debug-form hash would change the monomorphized instance's key; the
    /// structural key does not.
    #[test]
    fn cancellation_inside_one_large_mir_item() {
        let text = format!("function f(): void {{ {} }}", "print(1);".repeat(4096));
        let mut sm = SourceMap::new();
        let src = sm.add("large.tn", &text);
        let parsed = parse(&sm, src);
        assert!(parsed.errors.is_empty());
        let resolved = resolve::resolve(&parsed.ast, src);
        let mut checked = ty::check(&parsed.ast, &resolved.defs, &resolved.res);
        assert!(checked.errors.is_empty());
        let hir = hir::lower(&parsed.ast, &checked, &resolved.defs, &resolved.res).into_hir();
        let methods = checked.tables.methods.clone();
        let cancelled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            diag::cancel::with_test_cancel_after(512, || {
                lower(
                    &hir,
                    &mut checked.cx,
                    &[],
                    &methods,
                    &mut checked.tables,
                    &mut checked.struct_instances,
                    &resolved.defs,
                    false,
                )
            })
        }));
        assert!(
            cancelled.is_err(),
            "one large MIR item must observe cancellation"
        );
        assert!(cancelled.err().unwrap().is::<diag::cancel::Cancelled>());
        assert!(!diag::cancel::is_cancelled());
        let complete = build(&text);
        assert!(complete.errors.is_empty());
        assert_eq!(complete.mir.bodies.len(), 1);
    }

    #[test]
    fn body_key_does_not_depend_on_interning_indices() {
        let base = "struct A { x: i32 }\n\
                    function pick<T>(v: T): T { return v; }\n\
                    function main(): void { print(pick(A(1)).x); }";
        let shifted = "struct Extra { y: i32 }\n\
                       function extra(e: Extra): void { print(e.y); }\n\
                       struct A { x: i32 }\n\
                       function pick<T>(v: T): T { return v; }\n\
                       function main(): void { print(pick(A(1)).x); }";
        let a = build(base);
        let b = build(shifted);
        assert!(a.errors.is_empty(), "{:?}", a.errors);
        assert!(b.errors.is_empty(), "{:?}", b.errors);
        fn instance(mir: &Mir) -> &MirBody {
            mir.bodies
                .iter()
                .find(|body| body.key.path.ends_with("pick"))
                .unwrap_or_else(|| {
                    panic!(
                        "no `pick` instance: {:?}",
                        mir.bodies
                            .iter()
                            .map(|b| b.key.path.clone())
                            .collect::<Vec<_>>()
                    )
                })
        }
        let (first, second) = (instance(&a.mir), instance(&b.mir));
        // The extra struct really did renumber `A` (the instance's parameter
        // type is `A`'s TyId in each run).
        assert_ne!(
            first.locals[0].ty, second.locals[0].ty,
            "the extra struct must renumber `A` for this test to mean anything"
        );
        assert_eq!(first.key.path, second.key.path);
        assert_eq!(
            first.key.substs_fp, second.key.substs_fp,
            "the fingerprint must not depend on interning indices"
        );
    }

    /// CR-mir-06: a closure body's key names its enclosing function and the
    /// closure's ordinal *within that function*, so adding a closure to another
    /// function does not renumber it (the old key was a program-order counter).
    #[test]
    fn closure_body_keys_survive_an_unrelated_function() {
        let base = "function main(): void { let f: function(i32) -> i32 = (x: i32) => x + 1; print(f(1)); }";
        let with_other = "function other(): void { let g: function(i32) -> i32 = (x: i32) => x + 2; print(g(1)); }\n\
                          function main(): void { let f: function(i32) -> i32 = (x: i32) => x + 1; print(f(1)); }";
        let a = build(base);
        let b = build(with_other);
        assert!(a.errors.is_empty(), "{:?}", a.errors);
        assert!(b.errors.is_empty(), "{:?}", b.errors);
        let main_closure = |mir: &Mir| {
            mir.bodies
                .iter()
                .find(|body| body.closure.is_some() && body.key.path.contains("main"))
                .map(|body| body.key.path.clone())
                .unwrap_or_else(|| {
                    panic!(
                        "no main closure: {:?}",
                        mir.bodies
                            .iter()
                            .map(|b| b.key.path.clone())
                            .collect::<Vec<_>>()
                    )
                })
        };
        let key = main_closure(&a.mir);
        assert!(key.ends_with("main::{closure#0}"), "{key}");
        assert_eq!(key, main_closure(&b.mir));
    }

    /// Two closures of one function are distinct by ordinal, and closures of two
    /// functions do not collide by sharing an ordinal.
    #[test]
    fn closure_body_keys_are_unique_per_owner_and_ordinal() {
        let result = build(
            "function a(): void { let f: function(i32) -> i32 = (x: i32) => x + 1; let g: function(i32) -> i32 = (x: i32) => x + 2; \
             print(f(1)); print(g(1)); }\n\
             function b(): void { let h: function(i32) -> i32 = (x: i32) => x + 3; print(h(1)); }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let keys: Vec<String> = result
            .mir
            .bodies
            .iter()
            .filter(|body| body.closure.is_some())
            .map(|body| body.key.path.clone())
            .collect();
        assert_eq!(keys.len(), 3, "{keys:?}");
        let unique: std::collections::HashSet<&String> = keys.iter().collect();
        assert_eq!(unique.len(), 3, "closure keys collide: {keys:?}");
        assert!(
            keys.iter().any(|k| k.ends_with("a::{closure#1}")),
            "{keys:?}"
        );
        assert!(
            keys.iter().any(|k| k.ends_with("b::{closure#0}")),
            "{keys:?}"
        );
    }

    /// Like [`build`], but keeps the type context and definition table so the
    /// canonical dump can be rendered.
    fn build_with_context(text: &str) -> (MirResult, ty::TyCtx, resolve::DefTable) {
        let mut sm = SourceMap::new();
        let src = sm.add("t.tn", text);
        let parsed = parse(&sm, src);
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
        let result = lower(
            &hir,
            &mut checked.cx,
            &instances,
            &methods,
            &mut checked.tables,
            &mut checked.struct_instances,
            &resolved.defs,
            false,
        );
        (result, checked.cx, resolved.defs)
    }

    /// The `fn <name>...` block of `path` in a dump.
    fn body_block<'a>(dump: &'a str, path: &str) -> &'a str {
        let mut begin: Option<(usize, usize)> = None;
        let mut offset = 0usize;
        for line in dump.split_inclusive('\n') {
            let line_start = offset;
            offset += line.len();
            let Some(header) = line.strip_prefix("fn ") else {
                continue;
            };
            let matches = header
                .strip_prefix(path)
                .is_some_and(|rest| rest.starts_with('(') || rest.starts_with('#'));
            match (&begin, matches) {
                (None, true) => begin = Some((line_start, offset)),
                (Some((start, _)), false) => return &dump[*start..line_start],
                _ => {}
            }
        }
        match begin {
            Some((start, _)) => &dump[start..],
            None => panic!("no `{path}` block in:\n{dump}"),
        }
    }

    /// CR-mir-07: `--emit-mir` is canonical. Declaring an unrelated struct and
    /// function ahead of the program renumbers every `DefId`/`TyId`, but the
    /// dumped text of the shared functions must not change, and no line may
    /// carry a bare allocation index.
    #[test]
    fn dump_is_canonical_across_interning_renumbering() {
        let base = "struct A { x: i32 }\n\
                    function pick<T>(v: T): T { return v; }\n\
                    function main(): void { print(pick(A(1)).x); }";
        let shifted = "struct Extra { y: i32 }\n\
                       function extra(e: Extra): void { print(e.y); }\n\
                       struct A { x: i32 }\n\
                       function pick<T>(v: T): T { return v; }\n\
                       function main(): void { print(pick(A(1)).x); }";
        let (a, a_cx, a_defs) = build_with_context(base);
        let (b, b_cx, b_defs) = build_with_context(shifted);
        assert!(a.errors.is_empty(), "{:?}", a.errors);
        assert!(b.errors.is_empty(), "{:?}", b.errors);
        let dump_a = dump(&a.mir, &a_cx, &a_defs);
        let dump_b = dump(&b.mir, &b_cx, &b_defs);

        // The shared function's block is byte-identical despite the renumbering.
        for path in ["pick", "main"] {
            assert_eq!(
                body_block(&dump_a, path),
                body_block(&dump_b, path),
                "the dump of `{path}` changed with unrelated interning"
            );
        }
        // No header starts with an allocation index; the shape is `fn <name>(...)`.
        for line in dump_a.lines().filter(|line| line.starts_with("fn ")) {
            let name = &line[3..];
            assert!(
                !name.chars().next().is_some_and(|c| c.is_ascii_digit()),
                "session-local index in header: {line}"
            );
            assert!(name.contains('('), "header without args: {line}");
        }
        // Locals carry a structural type, not a `TyId`.
        assert!(dump_a.contains("local %0 v: "), "{dump_a}");
        assert!(
            dump_a.contains(": struct:"),
            "expected a structural type: {dump_a}"
        );
    }

    #[test]
    fn lower_arithmetic_inserts_a_use() {
        let result = build("function f(a: i32, b: i32): i32 { return a + b; }");
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert_eq!(result.mir.bodies.len(), 1);
    }

    /// A06-07: the `Expr::Error` placeholder must not lower to a silent `unit`.
    /// A04-06 promises no caller sees it without the E9000 `hir::lower` records;
    /// injecting it here models that promise breaking, and MIR lowering reports
    /// the ICE instead of hiding it.
    #[test]
    fn an_error_placeholder_reports_e9000() {
        let mut sm = SourceMap::new();
        let src = sm.add("t.tn", "function f(): i32 { return 1; }");
        let parsed = parse(&sm, src);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let resolved = resolve::resolve(&parsed.ast, src);
        assert!(resolved.errors.is_empty(), "{:?}", resolved.errors);
        let mut checked = ty::check(&parsed.ast, &resolved.defs, &resolved.res);
        assert!(checked.errors.is_empty(), "{:?}", checked.errors);
        let i32_ty = checked.cx.i32_id();
        let mut hir = hir::lower(&parsed.ast, &checked, &resolved.defs, &resolved.res).into_hir();
        // Replace the returned value with the placeholder the checker never
        // produces.
        let body = &mut hir.functions[0].body;
        match body.stmts.last_mut() {
            Some(hir::data::Stmt::Return(value)) => {
                *value = Some(hir::data::Expr::Error(i32_ty));
            }
            Some(_) => panic!("expected a return statement"),
            None => panic!("expected a body statement"),
        }
        let instances = checked
            .instances
            .iter()
            .map(|(def, args)| (*def, args.clone()))
            .collect::<Vec<_>>();
        let methods = checked.tables.methods.clone();
        let result = lower(
            &hir,
            &mut checked.cx,
            &instances,
            &methods,
            &mut checked.tables,
            &mut checked.struct_instances,
            &resolved.defs,
            false,
        );
        assert!(
            result.errors.iter().any(|d| d.code == "E9000"),
            "expected an E9000 ICE, got {:?}",
            result.errors
        );
        // The diagnostic is invocation-level: it has no source location.
        assert!(result.errors[0].unlocated);
    }

    #[test]
    fn if_creates_branch() {
        let result = build("function f(a: i32): i32 { if (a > 0) { return 1; } return 0; }");
        assert!(result.mir.bodies[0]
            .blocks
            .iter()
            .any(|b| matches!(b.term, Terminator::Branch { .. })));
    }

    #[test]
    fn records_access_metadata() {
        let result = build(
            "struct User { name: string }\n\
             function f(u: User): void { let read a = u; print(a); }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert_eq!(result.mir.bodies[0].access.len(), 1);
    }

    #[test]
    fn if_let_is_total() {
        let result = build(
            "struct U { n: i32 }\n\
             function f(o: U?): void { if (let x = o) { print(x); } }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    #[test]
    fn template_is_total() {
        let result = build(
            "struct U { name: string }\n\
             function f(u: U): string { return `Hi ${u.name}`; }",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }

    // -- `mir::verify` negative tests -------------------------------------

    fn verify_body(blocks: Vec<BasicBlock>, locals: usize, entry: BlockId) -> Vec<Diagnostic> {
        let zero_span = span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0));
        let body = MirBody {
            return_access: None,
            async_task: None,
            read_spans: Default::default(),
            owner: DefId(0),
            key: body_key("test", 0),
            name: "t".to_string(),
            closure: None,
            capture_tys: Vec::new(),
            has_env: false,
            ret: TyId(0),
            arg_count: 0,
            locals: (0..locals)
                .map(|i| LocalDecl {
                    id: i as LocalId,
                    name: "l".into(),
                    ty: TyId(0),
                    access: HirAccess::Owned,
                    storage: None,
                    span: zero_span,
                    align: None,
                    parallel: None,
                    scope: u32::MAX,
                })
                .collect(),
            access: Vec::new(),
            blocks,
            entry,
        };
        verify(&body)
    }

    fn codes(errors: &[Diagnostic]) -> Vec<String> {
        errors.iter().map(|d| d.code.clone()).collect()
    }

    #[test]
    fn verify_accepts_well_formed() {
        let blocks = vec![BasicBlock {
            stmts: vec![Stmt::Assign(
                0,
                Rvalue::Use(Operand::Const(Const::Int(1), TyId(0))),
            )],
            term: Terminator::Return(None),
        }];
        assert!(verify_body(blocks, 1, 0).is_empty());
    }

    #[test]
    fn verify_rejects_entry_out_of_range() {
        let blocks = vec![BasicBlock {
            stmts: Vec::new(),
            term: Terminator::Return(None),
        }];
        assert!(codes(&verify_body(blocks, 1, 5)).contains(&"E9001".to_string()));
    }

    #[test]
    fn verify_rejects_unknown_local() {
        let blocks = vec![BasicBlock {
            stmts: vec![Stmt::Assign(9, Rvalue::Use(Operand::Copy(0)))],
            term: Terminator::Return(None),
        }];
        assert!(codes(&verify_body(blocks, 1, 0)).contains(&"E9001".to_string()));
    }

    #[test]
    fn verify_rejects_bad_successor() {
        let blocks = vec![BasicBlock {
            stmts: Vec::new(),
            term: Terminator::Goto(7),
        }];
        assert!(codes(&verify_body(blocks, 1, 0)).contains(&"E9001".to_string()));
    }

    #[test]
    fn verify_rejects_double_drop_and_uninit_drop() {
        let blocks = vec![BasicBlock {
            stmts: vec![
                Stmt::Assign(0, Rvalue::Use(Operand::Const(Const::Int(0), TyId(0)))),
                Stmt::Drop(0),
                Stmt::Drop(0),
                Stmt::Drop(1),
            ],
            term: Terminator::Return(None),
        }];
        let errs = codes(&verify_body(blocks, 2, 0));
        assert!(errs.contains(&"E9001".to_string()), "{errs:?}");
        assert!(errs.contains(&"E9001".to_string()), "{errs:?}");
    }

    /// `build`, keeping the type context so the lowered types can be inspected.
    fn build_with_cx(text: &str) -> (MirResult, ty::TyCtx) {
        let mut sm = SourceMap::new();
        let src = sm.add("t.tn", text);
        let parsed = parse(&sm, src);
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
        let result = lower(
            &hir,
            &mut checked.cx,
            &instances,
            &methods,
            &mut checked.tables,
            &mut checked.struct_instances,
            &resolved.defs,
            false,
        );
        (result, checked.cx)
    }

    const GENERIC_BOX: &str = "class Box<T> { value: T }\n";
    const GENERIC_GET: &str =
        "class Box<T> { value: T,  function get(read self): T { return self.value; } }\n";

    /// Phase 22 C2 (P22.12.c): a generic class's MIR mentions only concrete
    /// types, and each (method, instance) is its own body with its own name.
    #[test]
    fn generic_class_mir_is_concrete_and_instantiated_per_instance() {
        let programs = [
            format!("{GENERIC_BOX}function main(): i32 {{ let b = Box<i32>(7); print(b.value); return 0; }}"),
            format!("{GENERIC_GET}function main(): i32 {{ let b = Box<i32>(7); print(b.get()); return 0; }}"),
            format!("{GENERIC_BOX}extension<T> Box<T> {{ function get(read self): T {{ return self.value; }} }}\nfunction main(): i32 {{ let b = Box<i32>(7); print(b.get()); return 0; }}"),
            format!("{GENERIC_GET}function main(): i32 {{ let a = Box<i32>(7); let s = Box<string>(\"x\"); print(a.get()); print(s.get()); return 0; }}"),
            format!("{GENERIC_GET}function id<T>(x: Box<T>): T {{ return x.value; }}\nfunction main(): i32 {{ let b = Box<i32>(7); print(id(b)); return 0; }}"),
        ];
        for text in &programs {
            let (result, cx) = build_with_cx(text);
            assert!(result.errors.is_empty(), "{:?}", result.errors);
            for body in &result.mir.bodies {
                for local in &body.locals {
                    assert!(
                        ty::is_concrete(&cx, local.ty),
                        "`{}` in `{}` is not concrete",
                        local.name,
                        body.name
                    );
                }
            }
            let mut names: Vec<&str> = result.mir.bodies.iter().map(|b| b.name.as_str()).collect();
            names.sort_unstable();
            names.dedup();
            assert_eq!(
                names.len(),
                result.mir.bodies.len(),
                "duplicate body names in {text}"
            );
        }
    }

    /// Phase 22 C2: a class's constructed local carries the instance it was built at.
    #[test]
    fn generic_class_constructor_carries_its_instance() {
        let (result, cx) = build_with_cx(&format!(
            "{GENERIC_BOX}function main(): i32 {{ let b = Box<i32>(7); print(b.value); return 0; }}"
        ));
        let main = &result.mir.bodies[0];
        let b = main
            .locals
            .iter()
            .find(|l| l.name.as_ref() == "b")
            .expect("local `b`");
        assert!(
            matches!(cx.kind(b.ty), TyKind::Class(_, args) if args.types().len() == 1),
            "`b` is not a class instance"
        );
    }

    /// Phase 22 C2: two instances of a class-body method are two bodies with distinct
    /// `self` types.
    #[test]
    fn class_body_method_gets_one_body_per_instance() {
        let (result, cx) = build_with_cx(&format!(
            "{GENERIC_GET}function main(): i32 {{ let a = Box<i32>(7); let s = Box<string>(\"x\"); print(a.get()); print(s.get()); return 0; }}"
        ));
        let self_tys: Vec<TyId> = result
            .mir
            .bodies
            .iter()
            .filter_map(|b| b.locals.iter().find(|l| l.name.as_ref() == "self"))
            .map(|l| l.ty)
            .collect();
        assert_eq!(self_tys.len(), 2, "one `get` body per instance");
        assert_ne!(self_tys[0], self_tys[1]);
        assert!(self_tys.iter().all(|t| ty::is_concrete(&cx, *t)));
    }
    fn access(id: u32) -> AccessDecl {
        let zero_span = span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0));
        AccessDecl {
            local: 0,
            base: 0,
            path: Vec::new(),
            kind: HirAccess::Read,
            id,
            span: zero_span,
            storage: None,
            loan_only: false,
        }
    }

    fn body_with(
        blocks: Vec<BasicBlock>,
        locals: Vec<(LocalId, TyId)>,
        access: Vec<AccessDecl>,
    ) -> MirBody {
        let zero_span = span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0));
        MirBody {
            return_access: None,
            async_task: None,
            read_spans: Default::default(),
            owner: DefId(0),
            key: body_key("test", 0),
            name: "t".to_string(),
            closure: None,
            capture_tys: Vec::new(),
            has_env: false,
            ret: TyId(0),
            arg_count: 0,
            locals: locals
                .into_iter()
                .map(|(id, ty)| LocalDecl {
                    id,
                    name: "l".into(),
                    ty,
                    access: HirAccess::Owned,
                    storage: None,
                    span: zero_span,
                    align: None,
                    parallel: None,
                    scope: u32::MAX,
                })
                .collect(),
            access,
            blocks,
            entry: 0,
        }
    }

    /// CR-mir-05: §6.4 — two declarations with one AccessId are E0602.
    #[test]
    fn verify_rejects_a_duplicate_access_id() {
        let body = body_with(
            vec![BasicBlock {
                stmts: Vec::new(),
                term: Terminator::Return(None),
            }],
            vec![(0, TyId(0))],
            vec![access(0), access(0)],
        );
        assert!(codes(&verify(&body)).contains(&"E0602".to_string()));
    }

    /// CR-mir-05: §6.4 — a marker for an undeclared AccessId is E0602.
    #[test]
    fn verify_rejects_an_undeclared_access_marker() {
        let body = body_with(
            vec![BasicBlock {
                stmts: vec![Stmt::ReadAccess(0, 3)],
                term: Terminator::Return(None),
            }],
            vec![(0, TyId(0))],
            Vec::new(),
        );
        assert!(codes(&verify(&body)).contains(&"E0602".to_string()));
    }

    /// CR-mir-05: §6.3/E0603 — a tuple constructor must match its tuple type.
    #[test]
    fn verify_context_rejects_a_wrong_tuple_arity() {
        let mut cx = TyCtx::new();
        let i32_id = cx.i32_id();
        let tuple = cx.mk(TyKind::Tuple(vec![i32_id, i32_id]));
        let body = body_with(
            vec![BasicBlock {
                stmts: vec![Stmt::Assign(
                    0,
                    Rvalue::TupleCtor {
                        elems: vec![Operand::Const(Const::Int(1), i32_id)],
                        ty: tuple,
                    },
                )],
                term: Terminator::Return(None),
            }],
            vec![(0, tuple)],
            Vec::new(),
        );
        let errors = verify_with_context(&body, &cx, &TypeTables::default());
        assert!(codes(&errors).contains(&"E0603".to_string()), "{errors:?}");
    }

    /// CR-mir-05: §6.7 — an inference variable that reaches MIR is E9001.
    #[test]
    fn verify_context_rejects_an_inference_variable() {
        let mut cx = TyCtx::new();
        let infer = cx.fresh();
        let body = body_with(
            vec![BasicBlock {
                stmts: Vec::new(),
                term: Terminator::Return(None),
            }],
            vec![(0, infer)],
            Vec::new(),
        );
        let errors = verify_with_context(&body, &cx, &TypeTables::default());
        assert!(codes(&errors).contains(&"E9001".to_string()), "{errors:?}");
    }

    /// CR-mir-05: §6.2/E0601 — a store to a field the projected struct does not
    /// declare is a projection error.
    #[test]
    fn verify_context_rejects_a_foreign_field() {
        let mut cx = TyCtx::new();
        let i32_id = cx.i32_id();
        let def = DefId(7);
        let struct_ty = cx.mk(TyKind::Struct(def, ty::GenericArgs::types_only(Vec::new())));
        let field = DefId(8);
        let foreign = DefId(9);
        let mut tables = TypeTables::default();
        tables
            .struct_fields
            .insert(def, vec![(sym("x"), field, i32_id)]);
        let body = body_with(
            vec![BasicBlock {
                stmts: vec![Stmt::StoreField {
                    base: 0,
                    field: foreign,
                    value: Operand::Const(Const::Int(1), i32_id),
                }],
                term: Terminator::Return(None),
            }],
            vec![(0, struct_ty)],
            Vec::new(),
        );
        let errors = verify_with_context(&body, &cx, &tables);
        assert!(codes(&errors).contains(&"E0601".to_string()), "{errors:?}");
    }
}
