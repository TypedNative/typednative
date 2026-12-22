use analysis::{AnalysisOptions, Overlay, Project};

fn count(source: &str) -> usize {
    count_with(source, |_| {})
}

fn with_lowered<T>(
    source: &str,
    run: impl FnOnce(&mut mir::Mir, &ty::CheckResult, &resolve::DefTable, &span::SourceMap) -> T,
) -> T {
    let path = std::env::current_dir()
        .unwrap()
        .join("owner_construction_virtual.tn");
    let mut overlay = Overlay::new();
    overlay.set(&path, source);
    let frontend =
        Project::new_virtual(path, AnalysisOptions::default()).analyze_frontend(&overlay);
    assert!(!frontend.has_errors(), "{:?}", frontend.diagnostics);
    let mut data = frontend.data.unwrap();
    let hir = hir::lower(&data.flat_ast, &data.check, &data.defs, &data.resolution).into_hir();
    let instances = data
        .check
        .instances
        .iter()
        .map(|(d, a)| (*d, a.clone()))
        .collect::<Vec<_>>();
    let methods = data.check.tables.methods.clone();
    let mut lowered = mir::lower(
        &hir,
        &mut data.check.cx,
        &instances,
        &methods,
        &mut data.check.tables,
        &mut data.check.struct_instances,
        &data.defs,
        false,
    );
    run(&mut lowered.mir, &data.check, &data.defs, &frontend.sources)
}

fn count_with(source: &str, mutate: impl FnOnce(&mut mir::Mir)) -> usize {
    with_lowered(source, |mir, check, defs, sources| {
        mutate(mir);
        mir.bodies
            .iter()
            .map(|body| {
                body.blocks
                    .iter()
                    .enumerate()
                    .map(|(b, bb)| {
                        bb.stmts
                            .iter()
                            .enumerate()
                            .filter(|(i, _)| {
                                let plan = analyses::mir_storage::construction::candidate(
                                    mir,
                                    body,
                                    (b as u32, *i),
                                    check,
                                    defs,
                                    sources,
                                );
                                if let Some(plan) = &plan {
                                    assert!(!plan.source_owners.is_empty());
                                    assert!(plan
                                        .fields
                                        .iter()
                                        .all(|field| !plan.source_owners.contains(&field.local)));
                                    assert!(!plan.source_owners.contains(&plan.returned_local));
                                }
                                plan.is_some()
                            })
                            .count()
                    })
                    .sum::<usize>()
            })
            .sum()
    })
}
const PREFIX:&str="import alloc.array; struct Owner { rows: array.Array<u64>, pad: [u64;506], } function make(x:u64):Owner { let rows=array.Array<u64>.with_capacity(1); rows.push(x); return Owner(rows,[x+1;506]); } ";
#[test]
fn actual_stdlib_factory_and_fresh_caller() {
    assert_eq!(
        count(&format!(
            "{PREFIX} function main():void {{ let out=make(7); }}"
        )),
        1
    );
}
#[test]
fn call_temporary_is_renewed_after_its_scope_ends() {
    assert_eq!(
        count(&format!(
            "{PREFIX} function main():void {{ let i=0; while(i<2) {{let out=make(7);i=i+1;}} }}"
        )),
        1
    );
}
#[test]
fn numeric_owner_without_pod_field_is_not_a_candidate() {
    assert_eq!(count("import alloc.array; struct Owner { rows:array.Array<u64>,tag:u64, } function make(x:u64):Owner {let rows=array.Array<u64>.with_capacity(1); rows.push(x);return Owner(rows,x);} function main():void {let out=make(7);}"),0);
}

#[test]
fn scalar_read_access_fence_is_preserved() {
    let source = PREFIX.replace("[x+1;506]", "[x;506]");
    assert_eq!(
        count(&format!(
            "{source} function main():void {{let out=make(7);}}"
        )),
        0
    );
}
#[test]
fn oversized_owner_is_not_planned() {
    let source = PREFIX.replace("506", "9000");
    assert_eq!(
        count(&format!(
            "{source} function main():void {{let out=make(7);}}"
        )),
        0
    );
}
#[test]
fn repeated_pod_source_cannot_be_redirected_to_two_fields() {
    assert_eq!(count("import alloc.array; struct Owner {rows:array.Array<u64>,a:[u64;2],b:[u64;2],} function make(x:u64):Owner {let rows=array.Array<u64>.with_capacity(1); let values=[x+1;2];return Owner(rows,values,values);} function main():void {let out=make(7);}"),0);
}

#[test]
fn explicit_managed_storage_is_not_redirected() {
    let source = PREFIX.replace("let rows=", "let managed rows=");
    assert_eq!(
        count(&format!(
            "{source} function main():void {{let out=make(7);}}"
        )),
        0
    );
}

#[test]
fn multiple_return_sites_do_not_produce_a_plan() {
    let source = PREFIX.replace(
        "return Owner(rows,[x+1;506]);",
        "if(x>0){return Owner(rows,[x+1;506]);} return Owner(rows,[x+2;506]);",
    );
    assert_eq!(
        count(&format!(
            "{source} function main():void {{let out=make(7);}}"
        )),
        0
    );
}

#[test]
fn missing_scope_end_does_not_renew_a_result() {
    let source =
        format!("{PREFIX} function main():void {{let i=0;while(i<2){{let out=make(7);i=i+1;}}}}");
    assert_eq!(
        count_with(&source, |mir| {
            for body in &mut mir.bodies {
                let calls = body
                    .blocks
                    .iter()
                    .flat_map(|b| &b.stmts)
                    .filter_map(|s| match s {
                        mir::Stmt::Assign(id, mir::Rvalue::Call { .. }) => Some(*id),
                        _ => None,
                    })
                    .collect::<std::collections::HashSet<_>>();
                for block in &mut body.blocks {
                    block
                        .stmts
                        .retain(|s| !matches!(s,mir::Stmt::ScopeEnd(id) if calls.contains(id)));
                }
            }
        }),
        0
    );
}

#[test]
fn producer_payload_loop_and_caller_loop_are_both_supported() {
    let producer = PREFIX.replace("rows.push(x);", "let j=0;while(j<2){rows.push(x+1);j=j+1;}");
    assert_eq!(
        count(&format!(
            "{producer} function main():void {{let i=0;while(i<2){{let out=make(7);i=i+1;}}}}"
        )),
        1
    );
}

#[test]
fn transport_relocates_points_after_real_drop_and_storage_passes() {
    for (source, shifts) in [(format!("{PREFIX} function main():void {{ let out=make(7); }}"), true), (format!("{PREFIX} function main():void {{ let i=0; while(i<2) {{ let out=make(7);i=i+1; }} }}"), false)] {
    with_lowered(&source, |mir, check, defs, sources| {
        let before = mir.generation;
        let validated = analyses::mir_storage::construction::transport::prepare(mir, check, defs, sources)
            .expect("fresh factory candidate").lower().expect("canonical passes preserve identities");
        assert_eq!(validated.mir().generation, before.wrapping_add(2));
        assert_eq!(validated.candidates().len(), 1);
        for moved in validated.candidates() {
            assert_eq!(moved.plan().generation, validated.mir().generation);
            let caller = validated.mir().bodies.iter().find(|b| b.key == moved.plan().caller).unwrap();
            assert!(matches!(&caller.blocks[moved.call().0 as usize].stmts[moved.call().1], mir::Stmt::Assign(id, mir::Rvalue::Call{..}) if *id == moved.plan().destination));
            let callee = validated.mir().bodies.iter().find(|b| b.key == moved.plan().callee).unwrap();
            let (b,s) = moved.constructor();
            assert!(matches!(&callee.blocks[b as usize].stmts[s], mir::Stmt::Assign(id, mir::Rvalue::StructCtor{..}) if *id == moved.plan().returned_local));
            assert_eq!(moved.fields().len(), moved.plan().fields.len());
            for (field, &(b,s)) in moved.plan().fields.iter().zip(moved.fields()) {
                assert!(matches!(&callee.blocks[b as usize].stmts[s], mir::Stmt::Assign(id, mir::Rvalue::ArrayRepeat{..}) if *id == field.local));
            }
            if shifts { assert_ne!(moved.call(), moved.original_call(), "entry storage prefix must shift the call"); }
            assert!(caller.blocks.iter().flat_map(|b| &b.stmts).any(|s| matches!(s, mir::Stmt::ResolveStorage(..))));
            assert!(validated.mir().bodies.iter().flat_map(|b| &b.blocks).flat_map(|b| &b.stmts).any(|s| matches!(s, mir::Stmt::DropIfFlag{..})));
        }
        assert!(analyses::mir_drops::verify(validated.mir(), check, defs).is_empty());
        drop(validated);
        let after = mir.generation;
        assert!(analyses::mir_storage::construction::transport::prepare(mir, check, defs, sources).is_none(), "never elaborate twice");
        assert_eq!(mir.generation, after);
    });
    }
}

#[test]
fn transport_rejects_ambiguous_body_identity_before_mutation() {
    with_lowered(
        &format!("{PREFIX} function main():void {{ let out=make(7); }}"),
        |mir, check, defs, sources| {
            let caller_key = mir
                .bodies
                .iter()
                .find_map(|body| {
                    body.blocks.iter().enumerate().find_map(|(b, bb)| {
                        (0..bb.stmts.len()).find_map(|i| {
                            analyses::mir_storage::construction::candidate(
                                mir,
                                body,
                                (b as u32, i),
                                check,
                                defs,
                                sources,
                            )
                            .map(|p| p.caller)
                        })
                    })
                })
                .expect("candidate identifies the monomorphized caller");
            let other = mir.bodies.iter_mut().find(|b| b.key != caller_key).unwrap();
            other.key = caller_key;
            let before = mir.generation;
            let prepared =
                analyses::mir_storage::construction::transport::prepare(mir, check, defs, sources)
                    .unwrap();
            assert!(prepared.lower().is_none());
            assert_eq!(mir.generation, before);
        },
    );
}

#[test]
fn destination_layout_has_explicit_bounds_and_type_alignment() {
    for (prefix, bytes, align) in [
        (PREFIX.to_string(), 4088, 8),
        (
            PREFIX.replace("struct Owner", "@align(32) struct Owner"),
            4096,
            32,
        ),
    ] {
        with_lowered(
            &format!("{prefix} function main():void {{let out=make(7);}}"),
            |mir, check, defs, sources| {
                let proof = analyses::mir_storage::construction::transport::prepare(
                    mir, check, defs, sources,
                )
                .unwrap()
                .lower()
                .unwrap();
                let layout = proof
                    .destination(0)
                    .expect("bounded, direct stack destination");
                assert_eq!((layout.bytes(), layout.align()), (bytes, align));
                assert_eq!(layout.fields().len(), 1);
                let pad = &layout.fields()[0];
                assert_eq!(
                    (pad.field, pad.offset, pad.bytes, pad.align),
                    (1, 40, 4048, 8)
                );
                assert!(proof.destination(99).is_none());
            },
        );
    }
}

#[test]
fn destination_ranges_follow_declared_field_order_and_reject_empty_pod() {
    let variants = [
        (
            PREFIX
                .replace(
                    "rows: array.Array<u64>, pad: [u64;506]",
                    "pad: [u64;506], rows: array.Array<u64>",
                )
                .replace("Owner(rows,[x+1;506])", "Owner([x+1;506],rows)"),
            0,
            0,
            4088,
        ),
        (
            PREFIX
                .replace("struct Owner {", "struct Owner { tag:u8,")
                .replace("Owner(rows,[x+1;506])", "Owner(0,rows,[x+1;506])"),
            2,
            48,
            4096,
        ),
    ];
    for (prefix, field, offset, bytes) in variants {
        with_lowered(
            &format!("{prefix} function main():void {{let out=make(7);}}"),
            |mir, check, defs, sources| {
                let proof = analyses::mir_storage::construction::transport::prepare(
                    mir, check, defs, sources,
                )
                .unwrap()
                .lower()
                .unwrap();
                let layout = proof.destination(0).unwrap();
                assert_eq!(layout.bytes(), bytes);
                assert_eq!(
                    (layout.fields()[0].field, layout.fields()[0].offset),
                    (field, offset)
                );
            },
        );
    }
    with_lowered(
        &format!(
            "{} function main():void {{let out=make(7);}}",
            PREFIX.replace("506", "0")
        ),
        |mir, check, defs, sources| {
            let proof =
                analyses::mir_storage::construction::transport::prepare(mir, check, defs, sources)
                    .unwrap()
                    .lower()
                    .unwrap();
            assert!(
                proof.destination(0).is_none(),
                "zero-sized redirection has no benefit and is excluded"
            );
        },
    );
}

#[test]
fn receipt_requires_exact_final_body_and_known_generation() {
    with_lowered(
        &format!("{PREFIX} function main():void {{let out=make(7);}}"),
        |mir, check, defs, sources| {
            let receipt = analyses::mir_storage::construction::receipt::Receipt::capture(
                mir, check, defs, sources,
            )
            .unwrap();
            assert!(receipt.validate(mir).is_empty());
            drop(
                analyses::mir_storage::construction::transport::prepare(mir, check, defs, sources)
                    .unwrap()
                    .lower()
                    .unwrap(),
            );
            assert!(
                receipt.validate(mir).is_empty(),
                "no-GC pass not yet applied"
            );
            assert!(analyses::mir_no_gc::check(
                mir,
                defs,
                &check.cx,
                &check.tables,
                sources,
                &|_| false
            )
            .is_empty());
            let slots = receipt.validate(mir);
            assert_eq!(slots.len(), 1);
            let caller = slots[0].caller.clone();
            drop(slots);
            let body = mir.bodies.iter_mut().find(|b| b.key == caller).unwrap();
            body.blocks[0].stmts.push(mir::Stmt::Nop);
            assert!(
                receipt.validate(mir).is_empty(),
                "same-generation edits are not accepted"
            );
            mir.bodies
                .iter_mut()
                .find(|b| b.key == caller)
                .unwrap()
                .blocks[0]
                .stmts
                .pop();
            assert_eq!(receipt.validate(mir).len(), 1);
            mir.touch();
            assert!(
                receipt.validate(mir).is_empty(),
                "no arbitrary generation refresh"
            );
        },
    );
}

#[test]
fn nested_scalar_repeat_receipt_reuses_bounded_outer_layout() {
    for (decl, ctor, bytes, align, field, offset) in [
        (
            "struct Owner {rows:array.Array<u64>,pad:[[u64;4];126],}",
            "rows,[[x+1;4];126]",
            4072,
            8,
            1,
            40,
        ),
        (
            "struct Owner {pad:[[u64;4];126],rows:array.Array<u64>,}",
            "[[x+1;4];126],rows",
            4072,
            8,
            0,
            0,
        ),
        (
            "@align(32) struct Owner {rows:array.Array<u64>,pad:[[u64;4];126],}",
            "rows,[[x+1;4];126]",
            4096,
            32,
            1,
            40,
        ),
    ] {
        let source = format!("import alloc.array;{decl}function make(x:u64):Owner{{let rows=array.Array<u64>.with_capacity(1);rows.push(x);return Owner({ctor});}}function main():void{{let out=make(7);}}");
        with_lowered(&source, |mir, check, defs, sources| {
            let receipt = analyses::mir_storage::construction::receipt::Receipt::capture(
                mir, check, defs, sources,
            )
            .unwrap();
            let proof =
                analyses::mir_storage::construction::transport::prepare(mir, check, defs, sources)
                    .unwrap()
                    .lower()
                    .unwrap();
            let layout = proof.destination(0).unwrap();
            assert_eq!((layout.bytes(), layout.align()), (bytes, align));
            assert_eq!(
                (
                    layout.fields()[0].field,
                    layout.fields()[0].offset,
                    layout.fields()[0].bytes,
                    layout.fields()[0].align
                ),
                (field, offset, 4032, 8)
            );
            drop(proof);
            assert!(analyses::mir_no_gc::check(
                mir,
                defs,
                &check.cx,
                &check.tables,
                sources,
                &|_| false
            )
            .is_empty());
            let slots = receipt.validate(mir);
            assert_eq!(slots.len(), 1);
            assert!(slots[0].fields[field].source.is_some());
            let callee = slots[0].callee.clone();
            drop(slots);
            mir.bodies
                .iter_mut()
                .find(|b| b.key == callee)
                .unwrap()
                .blocks[0]
                .stmts
                .push(mir::Stmt::Nop);
            assert!(
                receipt.validate(mir).is_empty(),
                "nested body mutation invalidates receipt"
            );
            mir.bodies
                .iter_mut()
                .find(|b| b.key == callee)
                .unwrap()
                .blocks[0]
                .stmts
                .pop();
            assert_eq!(receipt.validate(mir).len(), 1);
            mir.touch();
            assert!(receipt.validate(mir).is_empty(), "no generation refresh");
        });
    }
}
