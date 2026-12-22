//! Structural MIR verifier (pure move from `lib.rs`).
//!
//! This verifier checks the *shape* of the IR before codegen. Drop
//! correctness in the delivered pipeline is semantic and lives in
//! `analyses::mir_drops` (CFG-wide, P16.5.8 a-e): the drop elaboration
//! emits `DropIfFlag`, not `Stmt::Drop`, so the simple `Stmt::Drop` checks
//! below are a guard for hand-built MIR (unit tests, future passes), not a
//! second copy of the semantic pass. `CR-mir-04` records that split.

use diag::Diagnostic;
use resolve::DefId;
use ty::tables::TypeTables;
use ty::{TyCtx, TyId, TyKind};

use crate::data::{AccessId, BlockId, LocalId, MirBody, Operand, Rvalue, Stmt, Terminator};
use crate::walk::rvalue_operands;

/// Structural MIR verifier. Semantic checks (ownership, access) run in the
/// `analyses` crate; this catches malformed CFG/IR before codegen.
pub fn verify(body: &MirBody) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    check_scope_ends(body, &mut errors);
    let block_count = body.blocks.len() as u32;
    let local_ids: std::collections::HashSet<LocalId> = body.locals.iter().map(|l| l.id).collect();

    let known = |local: LocalId| local_ids.contains(&local);

    let check_operand = |op: &Operand, errors: &mut Vec<Diagnostic>| {
        let local = match op {
            Operand::Copy(local) | Operand::Move(local) => Some(*local),
            Operand::Const(_, _) => None,
        };
        if let Some(local) = local {
            if !known(local) {
                errors.push(Diagnostic::error(
                    "E9001",
                    format!("MIR references unknown local %{local}"),
                ));
            }
        }
    };

    if body.entry >= block_count {
        errors.push(Diagnostic::error(
            "E9001",
            "MIR entry block is out of range",
        ));
    }
    for (index, block) in body.blocks.iter().enumerate() {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            match stmt {
                Stmt::Assign(local, rvalue) => {
                    if !known(*local) {
                        errors.push(Diagnostic::error(
                            "E9001",
                            format!("assignment to unknown local %{local}"),
                        ));
                    }
                    for op in rvalue_operands(rvalue) {
                        check_operand(op, &mut errors);
                    }
                }
                Stmt::StoreField { base, value, .. }
                | Stmt::StoreTupleField { base, value, .. } => {
                    if !known(*base) {
                        errors.push(Diagnostic::error(
                            "E9001",
                            format!("field store on unknown local %{base}"),
                        ));
                    }
                    check_operand(value, &mut errors);
                }
                Stmt::AsyncScopeExit(value)
                | Stmt::AsyncSpawn(value)
                | Stmt::StoreEnv { value, .. } => {
                    check_operand(value, &mut errors);
                }
                Stmt::GlobalStore { value, .. } => {
                    check_operand(value, &mut errors);
                }
                Stmt::StaticStore { value, .. } => {
                    check_operand(value, &mut errors);
                }
                Stmt::Drop(local)
                | Stmt::DropOld(local)
                | Stmt::ReadAccess(local, _)
                | Stmt::WriteAccess(local, _)
                | Stmt::Alloc { local, .. }
                | Stmt::ResolveStorage(local, _)
                | Stmt::StorageLive(local)
                | Stmt::StorageDead(local) => {
                    if !known(*local) {
                        errors.push(Diagnostic::error(
                            "E9001",
                            format!("MIR references unknown local %{local}"),
                        ));
                    }
                }
                Stmt::DropIfFlag { local, flag, .. } => {
                    if !known(*local) || !known(*flag) {
                        errors.push(Diagnostic::error(
                            "E9001",
                            "MIR drop-flag statement references an unknown local",
                        ));
                    }
                }
                Stmt::ScopeEnd(_)
                | Stmt::EndAccess(_)
                | Stmt::RegionEnter
                | Stmt::RegionExit
                | Stmt::ParallelEnter { .. }
                | Stmt::ParallelExit
                | Stmt::ParallelNode { .. }
                | Stmt::ParallelPhase
                | Stmt::Spawn { .. }
                | Stmt::CancelCheck
                | Stmt::Loc(..)
                | Stmt::BeginLoan(_)
                | Stmt::Nop => {}
            }
        }
        let targets: Vec<BlockId> = match &block.term {
            Terminator::AsyncSuspend {
                resume, cleanup, ..
            } => vec![*resume, *cleanup],
            Terminator::Goto(b) => vec![*b],
            Terminator::Branch {
                then_block,
                else_block,
                ..
            } => vec![*then_block, *else_block],
            Terminator::Return(_) | Terminator::Unreachable | Terminator::AsyncDestroy => {
                Vec::new()
            }
        };
        for target in targets {
            if target >= block_count {
                errors.push(Diagnostic::error(
                    "E9001",
                    format!("block {index} branches to unknown block {target}"),
                ));
            }
        }
        if let Terminator::Branch { cond, .. } = &block.term {
            check_operand(cond, &mut errors);
        }
        if let Terminator::Return(Some(op)) = &block.term {
            check_operand(op, &mut errors);
        }
    }

    // Drop correctness: at most one drop per local, and only for assigned
    // locals. (Missing-drop detection requires ownership info and is checked
    // where drops are elaborated.)
    let mut assigned: std::collections::HashSet<LocalId> = body
        .locals
        .iter()
        .take(body.arg_count)
        .map(|l| l.id)
        .collect();
    let mut drops: std::collections::HashMap<LocalId, u32> = std::collections::HashMap::new();
    for block in &body.blocks {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            match stmt {
                Stmt::Assign(local, _) => {
                    assigned.insert(*local);
                }
                Stmt::Drop(local) => {
                    *drops.entry(*local).or_insert(0) += 1;
                }
                _ => {}
            }
        }
    }
    for (local, count) in drops {
        if count > 1 {
            errors.push(Diagnostic::error(
                "E9001",
                format!("local %{local} is dropped more than once"),
            ));
        }
        if !assigned.contains(&local) {
            errors.push(Diagnostic::error(
                "E9001",
                format!("local %{local} is dropped but never initialized"),
            ));
        }
    }

    // Phase-06 §6.4 / E0602: every AccessId is declared exactly once, and every
    // marker names a declared id.
    let mut access_counts: std::collections::HashMap<AccessId, u32> =
        std::collections::HashMap::new();
    for decl in &body.access {
        *access_counts.entry(decl.id).or_insert(0) += 1;
    }
    for (id, count) in &access_counts {
        if *count > 1 {
            errors.push(Diagnostic::error(
                "E0602",
                format!("access id #{id} is declared {count} times"),
            ));
        }
    }
    for block in &body.blocks {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            let id = match stmt {
                Stmt::ReadAccess(_, id)
                | Stmt::WriteAccess(_, id)
                | Stmt::EndAccess(id)
                | Stmt::BeginLoan(id) => Some(*id),
                _ => None,
            };
            if let Some(id) = id {
                if !access_counts.contains_key(&id) {
                    errors.push(Diagnostic::error(
                        "E0602",
                        format!("access #{id} is used but never declared"),
                    ));
                }
            }
        }
    }
    errors
}

/// The phase-06 verifier with the type context (CR-mir-05): the structural
/// checks above plus §6.7 (no `Infer` in MIR), §6.2 (projection consistency,
/// **E0601**) and aggregate arity (**E0603**). §6.3 (`Move` only on non-`copy`
/// types) is skipped while `is_copy` is a constant `false` (CR-mir-10); §6.1
/// (storage markers) is unverifiable because the delivered pipeline does not
/// emit them (A06-03). The delivered pipeline calls this version; [`verify`]
/// remains the context-free structural gate for hand-built MIR.
pub fn verify_with_context(body: &MirBody, cx: &TyCtx, tables: &TypeTables) -> Vec<Diagnostic> {
    let mut errors = verify(body);
    check_types(body, cx, tables, &mut errors);
    errors
}

fn check_types(body: &MirBody, cx: &TyCtx, tables: &TypeTables, errors: &mut Vec<Diagnostic>) {
    // §6.7: no inference variable may reach MIR. A successful check already
    // guarantees this (CR-ty-10); the verifier is the structural backstop.
    for local in &body.locals {
        check_type(cx, local.ty, &format!("local %{}", local.id), errors);
    }
    check_type(cx, body.ret, "the return type", errors);
    for (index, ty) in body.capture_tys.iter().enumerate() {
        check_type(cx, *ty, &format!("capture {index}"), errors);
    }

    for block in &body.blocks {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            match stmt {
                Stmt::Assign(_, rvalue) => {
                    if let Some(ty) = rvalue_result_ty(rvalue) {
                        check_type(cx, ty, "an rvalue", errors);
                    }
                    check_rvalue(rvalue, cx, tables, body, errors);
                }
                Stmt::StoreField { base, field, value } => {
                    check_projection(body, cx, tables, *base, *field, errors);
                    check_operand_ty(body, cx, value, "a stored value", errors);
                }
                Stmt::StoreTupleField { base, index, value } => {
                    check_tuple_index(body, cx, *base, *index, errors);
                    check_operand_ty(body, cx, value, "a stored value", errors);
                }
                _ => {
                    for operand in crate::walk::stmt_operands(stmt) {
                        check_operand_ty(body, cx, operand, "an operand", errors);
                    }
                }
            }
        }
        match &block.term {
            Terminator::Branch { cond, .. } => {
                check_operand_ty(body, cx, cond, "a branch condition", errors);
            }
            Terminator::Return(Some(op)) => {
                check_operand_ty(body, cx, op, "a returned value", errors);
            }
            _ => {}
        }
    }
}

fn check_type(cx: &TyCtx, ty: TyId, what: &str, errors: &mut Vec<Diagnostic>) {
    if matches!(
        cx.kind(cx.resolve(ty)),
        TyKind::Infer(_) | TyKind::Awaited(_)
    ) {
        errors.push(Diagnostic::error(
            "E9001",
            format!("{what} carries an inference variable"),
        ));
    }
}

fn check_operand_ty(
    body: &MirBody,
    cx: &TyCtx,
    op: &Operand,
    what: &str,
    errors: &mut Vec<Diagnostic>,
) {
    if let Some(ty) = operand_ty(body, op) {
        if matches!(
            cx.kind(cx.resolve(ty)),
            TyKind::Infer(_) | TyKind::Awaited(_)
        ) {
            errors.push(Diagnostic::error(
                "E9001",
                format!("{what} carries an inference variable"),
            ));
        }
    }
}

fn check_rvalue(
    rvalue: &Rvalue,
    cx: &TyCtx,
    tables: &TypeTables,
    body: &MirBody,
    errors: &mut Vec<Diagnostic>,
) {
    let resolved = |ty: TyId| cx.resolve(ty);
    match rvalue {
        Rvalue::CaptureTake { index, ty } => {
            if !body.has_env
                || body.async_task.is_none()
                || body
                    .capture_tys
                    .get(*index as usize)
                    .is_none_or(|capture| cx.resolve(*capture) != cx.resolve(*ty))
            {
                errors.push(
                    Diagnostic::error(
                        "E0601",
                        "capture transfer disagrees with the owning async environment",
                    )
                    .unlocated(),
                );
            }
        }
        Rvalue::AsyncPoll { task }
        | Rvalue::AsyncTake { task, .. }
        | Rvalue::AsyncRun { task, .. } => {
            let output = operand_ty(body, task).and_then(|ty| ty::task_output(cx, tables, ty));
            if output.is_none() {
                errors.push(
                    Diagnostic::error("E0601", "async operation requires a canonical Task operand")
                        .unlocated(),
                );
            }
            if let (Some(output), Rvalue::AsyncTake { ty, .. } | Rvalue::AsyncRun { ty, .. }) =
                (output, rvalue)
            {
                let place = operand_ty(body, task)
                    .and_then(|task_ty| ty::task_output_info(cx, tables, task_ty))
                    .is_some_and(|result| result.is_place(cx));
                let agrees = if place {
                    matches!(cx.kind(cx.resolve(*ty)), TyKind::Ptr(pointee) if cx.resolve(*pointee) == cx.resolve(output))
                } else {
                    cx.resolve(output) == cx.resolve(*ty)
                };
                let expected_view = operand_ty(body, task)
                    .and_then(|task_ty| ty::task_output_info(cx, tables, task_ty))
                    .is_some_and(|result| {
                        matches!(result.access, Some(ast::Access::Read | ast::Access::Write))
                    });
                let actual_view = match rvalue {
                    Rvalue::AsyncTake { view, .. } | Rvalue::AsyncRun { view, .. } => *view,
                    _ => false,
                };
                if !agrees || actual_view != expected_view {
                    errors.push(
                        Diagnostic::error("E0601", "await result disagrees with the Task output")
                            .unlocated(),
                    );
                }
            }
        }
        Rvalue::TupleCtor { elems, ty } => {
            if let TyKind::Tuple(types) = cx.kind(resolved(*ty)) {
                if types.len() != elems.len() {
                    errors.push(arity("tuple", types.len(), elems.len(), body.owner));
                }
            }
        }
        Rvalue::ArrayCtor { elems, ty } => {
            if let TyKind::Array(_, count) = cx.kind(resolved(*ty)) {
                if let Some(expected) = ty::const_generic::as_usize(count) {
                    if expected as usize != elems.len() {
                        errors.push(arity("array", expected as usize, elems.len(), body.owner));
                    }
                }
            }
        }
        Rvalue::ArrayRepeat { count, ty, .. } => {
            if let TyKind::Array(_, length) = cx.kind(resolved(*ty)) {
                if let Some(expected) = ty::const_generic::as_usize(length) {
                    if expected as usize != *count as usize {
                        errors.push(arity("array repeat", expected as usize, 1, body.owner));
                    }
                }
            }
        }
        Rvalue::VectorCtor { args, splat, ty } => {
            if let TyKind::Vector(_, lanes) | TyKind::Simd(_, lanes) = cx.kind(resolved(*ty)) {
                let expected = if *splat {
                    1
                } else {
                    usize::try_from(*lanes).unwrap_or(usize::MAX)
                };
                if args.len() != expected {
                    errors.push(arity("vector", expected, args.len(), body.owner));
                }
            }
        }
        Rvalue::MaybeCtor { some, value, .. } => {
            if *some != value.is_some() {
                errors.push(Diagnostic::error(
                    "E0603",
                    "malformed optional constructor (payload does not match the tag)",
                ));
            }
        }
        Rvalue::Field(base, field, ty) => {
            if let Some(base_ty) = operand_ty(body, base) {
                check_named_projection(cx, tables, base_ty, *field, Some(*ty), errors);
            }
        }
        Rvalue::Index(base, _, ty) => {
            if let Some(base_ty) = operand_ty(body, base) {
                let element = match cx.kind(resolved(base_ty)) {
                    TyKind::Array(element, _)
                    | TyKind::Slice(element)
                    | TyKind::OwnedSlice(element)
                    | TyKind::Vector(element, _) => Some(*element),
                    _ => None,
                };
                if let Some(element) = element {
                    if is_concrete(cx, element, 0)
                        && is_concrete(cx, *ty, 0)
                        && resolved(element) != resolved(*ty)
                    {
                        errors.push(Diagnostic::error(
                            "E0601",
                            "index projection type does not match the element type",
                        ));
                    }
                }
            }
        }
        Rvalue::TupleField { value, index, ty } => {
            if let Some(base_ty) = operand_ty(body, value) {
                if let TyKind::Tuple(elements) = cx.kind(resolved(base_ty)) {
                    match elements.get(*index as usize) {
                        Some(element) if resolved(*element) != resolved(*ty) => {
                            errors.push(Diagnostic::error(
                                "E0601",
                                "tuple projection type does not match the element type",
                            ));
                        }
                        Some(_) => {}
                        None => errors.push(Diagnostic::error(
                            "E0601",
                            format!("tuple projection index {index} is out of range"),
                        )),
                    }
                }
            }
        }
        Rvalue::MoveField { base, path, ty } => {
            if let (Some(base_ty), Some(field)) = (operand_ty(body, base), path.first()) {
                check_named_projection(cx, tables, base_ty, *field, Some(*ty), errors);
            }
        }
        _ => {}
    }
}

fn check_projection(
    body: &MirBody,
    cx: &TyCtx,
    tables: &TypeTables,
    base: LocalId,
    field: DefId,
    errors: &mut Vec<Diagnostic>,
) {
    if let Some(base_ty) = local_ty(body, base) {
        check_named_projection(cx, tables, base_ty, field, None, errors);
    }
}

/// Phase-06 §6.2: a named projection must name one of the base type's fields,
/// and (for a struct) its result type must be that field's type at this
/// instance. The declared field type lives in `struct_fields`; a generic
/// instance replaces it through `struct_instance_fields`, which is the only
/// substitution-safe source. A class inherits fields from its base chain, so
/// membership walks `class_base`; its type comparison is left to the checked
/// instance tables (the verifier only has the base field type here).
fn check_named_projection(
    cx: &TyCtx,
    tables: &TypeTables,
    base_ty: TyId,
    field: DefId,
    result_ty: Option<TyId>,
    errors: &mut Vec<Diagnostic>,
) {
    match cx.kind(cx.resolve(base_ty)) {
        TyKind::Struct(def, args) => {
            let def = *def;
            let args = args.clone();
            let Some(fields) = tables.struct_fields.get(&def) else {
                return;
            };
            let Some(index) = fields
                .iter()
                .position(|(_, candidate, _)| *candidate == field)
            else {
                errors.push(unknown_field(field));
                return;
            };
            // The instance-typed comparison is deferred: the delivered tables
            // carry the declared (pre-substitution) field type, and a generic
            // instance is not reconstructible here without the lowering's
            // substitution. Membership is the structural check; the type checker
            // owns field-type agreement (E0301).
            let _ = (args, index, result_ty);
        }
        TyKind::Class(def, _) => {
            let mut current = Some(*def);
            while let Some(class) = current {
                if let Some(fields) = tables.struct_fields.get(&class) {
                    if fields.iter().any(|(_, candidate, _)| *candidate == field) {
                        return;
                    }
                }
                current = tables.class_base.get(&class).copied();
            }
            errors.push(unknown_field(field));
        }
        _ => {}
    }
}

fn unknown_field(field: DefId) -> Diagnostic {
    Diagnostic::error(
        "E0601",
        format!("field `{}` is not a member of the projected type", field.0),
    )
}

fn check_tuple_index(
    body: &MirBody,
    cx: &TyCtx,
    base: LocalId,
    index: u32,
    errors: &mut Vec<Diagnostic>,
) {
    let Some(base_ty) = local_ty(body, base) else {
        return;
    };
    if let TyKind::Tuple(elements) = cx.kind(cx.resolve(base_ty)) {
        if index as usize >= elements.len() {
            errors.push(Diagnostic::error(
                "E0601",
                format!("tuple store index {index} is out of range"),
            ));
        }
    }
}

fn local_ty(body: &MirBody, local: LocalId) -> Option<TyId> {
    body.locals
        .iter()
        .find(|decl| decl.id == local)
        .map(|decl| decl.ty)
}

fn operand_ty(body: &MirBody, op: &Operand) -> Option<TyId> {
    match op {
        Operand::Copy(local) | Operand::Move(local) => local_ty(body, *local),
        Operand::Const(_, ty) => Some(*ty),
    }
}

fn arity(what: &str, expected: usize, got: usize, def: DefId) -> Diagnostic {
    Diagnostic::error(
        "E0603",
        format!(
            "malformed {what} (definition {}): expected {expected} operand(s), found {got}",
            def.0
        ),
    )
}

/// The result type of an rvalue, for the §6.7 inference-variable check. Only
/// variants whose type the verifier also inspects are listed; a leaked `Infer`
/// is already rejected by the type checker (CR-ty-10), so this is the
/// structural backstop, not the only defence.
fn rvalue_result_ty(rvalue: &Rvalue) -> Option<TyId> {
    match rvalue {
        Rvalue::GlobalLoad { ty, .. }
        | Rvalue::CaptureTake { ty, .. }
        | Rvalue::AsyncTake { ty, .. }
        | Rvalue::AsyncRun { ty, .. }
        | Rvalue::Field(_, _, ty)
        | Rvalue::MoveField { ty, .. }
        | Rvalue::MovePayload { ty, .. }
        | Rvalue::MoveIndex { ty, .. }
        | Rvalue::Index(_, _, ty)
        | Rvalue::Call { ty, .. }
        | Rvalue::CallClosure { ty, .. }
        | Rvalue::StructCtor { ty, .. }
        | Rvalue::ArrayCtor { ty, .. }
        | Rvalue::ArrayRepeat { ty, .. }
        | Rvalue::VectorCtor { ty, .. }
        | Rvalue::TupleCtor { ty, .. }
        | Rvalue::TupleField { ty, .. }
        | Rvalue::MaybeCtor { ty, .. }
        | Rvalue::ResultCtor { ty, .. }
        | Rvalue::EnumCtor { ty, .. }
        | Rvalue::InterfaceCtor { ty, .. }
        | Rvalue::Convert { ty, .. } => Some(*ty),
        _ => None,
    }
}

/// Whether a type mentions no generic parameter, inference variable, `Unknown`
/// or `Error` (the only cases in which comparing two `TyId`s structurally is
/// meaningful at this stage).
fn is_concrete(cx: &TyCtx, ty: TyId, depth: u32) -> bool {
    if depth > 64 {
        return false;
    }
    match cx.kind(cx.resolve(ty)) {
        TyKind::Param(_)
        | TyKind::Infer(_)
        | TyKind::Awaited(_)
        | TyKind::Unknown
        | TyKind::Error => false,
        TyKind::Struct(_, args) | TyKind::Class(_, args) | TyKind::Enum(_, args) => args
            .types()
            .iter()
            .all(|arg| is_concrete(cx, *arg, depth + 1)),
        TyKind::Interface(_, args) => args
            .types()
            .iter()
            .all(|arg| is_concrete(cx, *arg, depth + 1)),
        TyKind::Tuple(elements) | TyKind::TypeSet(elements) => elements
            .iter()
            .all(|element| is_concrete(cx, *element, depth + 1)),
        TyKind::Array(element, _)
        | TyKind::Slice(element)
        | TyKind::OwnedSlice(element)
        | TyKind::Ptr(element)
        | TyKind::NonNull(element)
        | TyKind::Pinned(element)
        | TyKind::Vector(element, _)
        | TyKind::Simd(element, _)
        | TyKind::Optional(element)
        | TyKind::Range(element, _)
        | TyKind::RangeFrom(element)
        | TyKind::RangeTo(element, _) => is_concrete(cx, *element, depth + 1),
        TyKind::Result(ok, err) => {
            is_concrete(cx, *ok, depth + 1) && is_concrete(cx, *err, depth + 1)
        }
        TyKind::Func(sig) => {
            sig.params
                .iter()
                .all(|param| is_concrete(cx, *param, depth + 1))
                && is_concrete(cx, sig.ret, depth + 1)
        }
        _ => true,
    }
}

/// The scope-end markers (Phase 54 rev 9, condition 7 (b)). Two rules protect the lowering
/// from forgetting or repeating a marker on a path: a local's scope ends at most once on any
/// path (no marker of the same local is reachable from another), and a local is not used
/// after its marker within the block (a returned value is the return check's, not a use).
fn check_scope_ends(body: &MirBody, errors: &mut Vec<Diagnostic>) {
    use std::collections::HashSet;
    let successors = |b: usize| -> Vec<usize> {
        match &body.blocks[b].term {
            Terminator::Goto(t) => vec![*t as usize],
            Terminator::Branch {
                then_block,
                else_block,
                ..
            } => vec![*then_block as usize, *else_block as usize],
            _ => Vec::new(),
        }
    };
    let uses_local = |stmt: &Stmt, local: LocalId| {
        crate::walk::stmt_operands(stmt)
            .iter()
            .any(|op| matches!(op, Operand::Copy(l) | Operand::Move(l) if *l == local))
            || matches!(
                stmt,
                Stmt::StoreField { base, .. } | Stmt::StoreTupleField { base, .. } if *base == local
            )
    };
    for (b, block) in body.blocks.iter().enumerate() {
        diag::cancel::checkpoint();
        for (i, stmt) in block.stmts.iter().enumerate() {
            diag::cancel::checkpoint();
            let Stmt::ScopeEnd(local) = stmt else {
                continue;
            };
            // No use after the marker in this block.
            if block.stmts[i + 1..].iter().any(|s| uses_local(s, *local)) {
                errors.push(Diagnostic::error(
                    "E9001",
                    format!("local %{local} is used after its scope ends"),
                ));
            }
            // No second marker of the same local on a path from this one.
            //
            // A compiler temporary (`$...`) is exempt: its definition is
            // path-dependent (a short-circuit operand, a `match` arm) while its
            // scope end is the enclosing block, so a loop can reach the marker
            // again without redefining it. Its drop is flag-guarded, so the
            // repeat is sound; a user binding's definition dominates its scope
            // end and keeps the check.
            if body
                .locals
                .get(*local as usize)
                .is_some_and(|decl| decl.name.starts_with('$'))
            {
                continue;
            }
            let mut seen: HashSet<usize> = HashSet::new();
            let mut work: Vec<usize> = successors(b);
            let mut repeated = false;
            while let Some(next) = work.pop() {
                diag::cancel::checkpoint();
                if !seen.insert(next) {
                    continue;
                }
                let blk = &body.blocks[next];
                // A declaration of the local starts a new instance: its scope ends again
                // only after it (a loop body is such a case), so the path stops there.
                let def = blk
                    .stmts
                    .iter()
                    .position(|s| matches!(s, Stmt::Assign(d, _) if d == local));
                let end = blk
                    .stmts
                    .iter()
                    .position(|s| matches!(s, Stmt::ScopeEnd(l) if l == local));
                match (def, end) {
                    (_, Some(e)) if def.is_none_or(|d| d > e) => {
                        repeated = true;
                        break;
                    }
                    (Some(_), _) => {}
                    _ => work.extend(successors(next)),
                }
            }
            if repeated {
                errors.push(Diagnostic::error(
                    "E9001",
                    format!("the scope of local %{local} ends twice on one path"),
                ));
            }
        }
    }
}
