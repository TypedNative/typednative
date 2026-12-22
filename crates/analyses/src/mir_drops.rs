//! Drop elaboration and exactly-once verification over MIR (Phase 16).
//!
//! Drop obligations are whole *user* locals (`name` not starting with `$`)
//! whose type needs dropping (a `string`, a closure, a slice, or an aggregate
//! that contains one) and whose value is owned — produced by an allocating
//! rvalue, an aggregate constructor, a `pin`, or a call, seeing through
//! temporary copies. String literals and borrowed projections are not owned and
//! are never dropped. Every obligation gets a `bool` drop flag (set on
//! assignment, cleared on move) and is dropped, guarded by that flag, before
//! every `return`; drop order is reverse declaration.
//!
//! Recursive field drop glue is emitted by codegen from the same predicate;
//! path-dependent moves and partial-field drops require drop flags (Phase 16
//! follow-up) and whole-local rules (Phase 28). The runtime allocator is
//! GC-owned, so `tn_dealloc` is currently a nop; the verifier keeps obligations
//! sound until deterministic reclamation lands.

use std::collections::{HashMap, HashSet};

use diag::Diagnostic;
use hir::HirAccess;
use mir::{BlockId, LocalId, Mir, Operand, Rvalue, Stmt, Terminator};
use resolve::DefId;
use ty::{CheckResult, TyId};

use crate::mir_liveness::MirLiveness;

use ty::needs_drop;

/// Phase 28 §5.6: a local's sub-places that were moved out (and the
/// re-initializations that restore them), each at its statement position.
type FieldSites = HashMap<LocalId, Vec<(DefId, (BlockId, usize))>>;

/// Phase 54 §2.7 item 3: the constant element indices moved out of a fixed array, each at
/// its statement position.
type ElementSites = HashMap<LocalId, Vec<(u64, (BlockId, usize))>>;

/// The defining rvalue of each assigned local.
fn def_rvalues(body: &mir::MirBody) -> HashMap<LocalId, &Rvalue> {
    let mut out = HashMap::new();
    for block in &body.blocks {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            if let Stmt::Assign(local, rvalue) = stmt {
                out.entry(*local).or_insert(rvalue);
            }
        }
    }
    out
}

/// True when evaluating `rvalue` produces an owned value. Aggregates are owned
/// only when at least one component operand is owned, so string *literals*
/// stored in fields are never freed.
#[allow(clippy::too_many_arguments)]
fn produced_owned(
    defs: &HashMap<LocalId, &Rvalue>,
    local_tys: &HashMap<LocalId, TyId>,
    needs_drop: &impl Fn(TyId) -> bool,
    view: &impl Fn(DefId, TyId, bool) -> bool,
    memo: &mut HashMap<LocalId, bool>,
    stack: &mut Vec<LocalId>,
    rvalue: &Rvalue,
    result_ty: TyId,
) -> bool {
    fn owned_operand(
        defs: &HashMap<LocalId, &Rvalue>,
        local_tys: &HashMap<LocalId, TyId>,
        needs_drop: &impl Fn(TyId) -> bool,
        view: &impl Fn(DefId, TyId, bool) -> bool,
        memo: &mut HashMap<LocalId, bool>,
        stack: &mut Vec<LocalId>,
        op: &Operand,
    ) -> bool {
        match op {
            Operand::Move(local) | Operand::Copy(local) => {
                owned_local(defs, local_tys, needs_drop, view, memo, stack, *local)
            }
            Operand::Const(_, _) => false,
        }
    }
    /// True when an aggregate component carries no state the aggregate does not
    /// own: an owned value, a constant that owns nothing, or a value whose type
    /// has no drop obligation (a raw pointer, an integer, a non-droppable
    /// const). A string literal or a borrowed view of a droppable type is not
    /// safe — dropping it would free memory the aggregate does not own.
    fn safe_operand(
        defs: &HashMap<LocalId, &Rvalue>,
        local_tys: &HashMap<LocalId, TyId>,
        needs_drop: &impl Fn(TyId) -> bool,
        view: &impl Fn(DefId, TyId, bool) -> bool,
        memo: &mut HashMap<LocalId, bool>,
        stack: &mut Vec<LocalId>,
        op: &Operand,
    ) -> bool {
        let ty = match op {
            // A constant that owns nothing is always safe; a `string` literal
            // is a droppable-typed constant the aggregate does not own.
            Operand::Const(c, ty) => {
                return !matches!(c, hir::Const::Str(_)) || !needs_drop(*ty);
            }
            Operand::Move(local) | Operand::Copy(local) => match local_tys.get(local) {
                Some(ty) => *ty,
                None => return false,
            },
        };
        if !needs_drop(ty) {
            return true;
        }
        owned_operand(defs, local_tys, needs_drop, view, memo, stack, op)
    }
    /// True when the *place* `op` names is an owned value, seeing through the
    /// empty-path access temp a pattern extraction read its payload through
    /// (`let read v = …`). An `AccessRef` on its own is a view and owns
    /// nothing — a `read` alias must not add a drop obligation beside its
    /// source's — but the `MoveField`/`MovePayload` that *consumes* the place
    /// does transfer the source's ownership to the destination binding.
    #[allow(clippy::too_many_arguments)]
    fn owned_place(
        defs: &HashMap<LocalId, &Rvalue>,
        local_tys: &HashMap<LocalId, TyId>,
        needs_drop: &impl Fn(TyId) -> bool,
        view: &impl Fn(DefId, TyId, bool) -> bool,
        memo: &mut HashMap<LocalId, bool>,
        stack: &mut Vec<LocalId>,
        op: &Operand,
        depth: u32,
    ) -> bool {
        if depth > 32 {
            return false;
        }
        if let Operand::Move(local) | Operand::Copy(local) = op {
            if let Some(Rvalue::AccessRef { base, path, .. }) = defs.get(local) {
                if path.is_empty() {
                    return owned_place(
                        defs,
                        local_tys,
                        needs_drop,
                        view,
                        memo,
                        stack,
                        base,
                        depth + 1,
                    );
                }
            }
        }
        owned_operand(defs, local_tys, needs_drop, view, memo, stack, op)
    }
    match rvalue {
        Rvalue::Format(_, _) | Rvalue::ClosureCtor { .. } | Rvalue::Pin { .. } => true,
        // `string.clone` allocates a new buffer that the result owns (Phase 03 §5.10).
        Rvalue::StringClone(_) | Rvalue::CaptureTake { .. } => true,
        // A value moved out of program storage (`move g`) is owned by its destination:
        // a move from a global follows the normal move model (Phase 45 P45.5.4).
        Rvalue::GlobalLoad { by_move: true, .. } | Rvalue::StaticLoad { by_move: true, .. } => true,
        // A call whose callee declares a `read`/`write` return yields a *view*
        // (Phase 41 rev 8), so the binding it initializes owns nothing — the
        // same shape as an access binding. Phase 41 rev 16 (A41-09) extends the
        // same rule to a `Slice<T>` result and to a `read`/`write` result that
        // is not `Copyable` or not pointer-free: the result borrows the
        // receiver's storage, so dropping the binding must not release the
        // receiver's buffer (the drop glue's `tn_dealloc` is real under
        // `TN_NO_GC`). A dynamic (`VirtualCall`/`InterfaceCall`) callee is not
        // yet resolvable to a declaration here, so it keeps the owned treatment
        // (recorded limitation).
        Rvalue::Call {
            def,
            args,
            output_access,
            ..
        } => {
            !matches!(output_access, Some(ast::Access::Read | ast::Access::Write))
                && !view(*def, result_ty, !args.is_empty())
        }
        // BLK-3 slice 1: a place binding owns nothing - its local holds the
        // pointee's address (an `indirect` local), so it carries no drop
        // obligation and is never dropped. Assigning through it drops the
        // replaced pointee at the store (`DropOld`), not here.
        Rvalue::PlaceFromPtr { .. } => false,
        // A dynamic call of a view-returning slot owns nothing (Phase 41 §4.1:
        // the declaration decides, not the dispatch form); lowering resolves
        // the slot and records `view`. A dynamic call whose slot is not a view
        // still owns its result.
        Rvalue::VirtualCall { view, .. } | Rvalue::InterfaceCall { view, .. } => !*view,
        Rvalue::CallClosure { .. } => true,
        Rvalue::AsyncTake { view, .. } | Rvalue::AsyncRun { view, .. } => !*view,
        // A partial field move transfers ownership of the sub-place into the
        // destination only when the source aggregate is itself owned
        // (Phase 28 I2). This mirrors the all-or-nothing aggregate rule, so a
        // field moved out of a literal-only aggregate is not a drop
        // obligation and a static string is never freed.
        Rvalue::MoveField { base, .. } => {
            owned_place(defs, local_tys, needs_drop, view, memo, stack, base, 0)
        }
        // A pattern-level payload move transfers ownership of the payload into
        // the destination when the source aggregate is owned (Phase 28 I7),
        // mirroring `MoveField`.
        Rvalue::MovePayload { base, .. } => {
            owned_place(defs, local_tys, needs_drop, view, memo, stack, base, 0)
        }
        // An element partial move transfers ownership of the element into the
        // destination when the source array is owned (Phase 54 §2.7 item 2),
        // mirroring `MoveField`.
        Rvalue::MoveIndex { base, .. } => {
            owned_place(defs, local_tys, needs_drop, view, memo, stack, base, 0)
        }
        Rvalue::Use(op) | Rvalue::Relocate { value: op, .. } => {
            owned_operand(defs, local_tys, needs_drop, view, memo, stack, op)
        }
        Rvalue::StructCtor { args, .. } => {
            // A fieldless struct with a declared destructor is still an
            // obligation (Phase 54 rev 17 54-B1, the ZST element); a fieldless
            // enum or an empty tuple/array owns nothing.
            (!args.is_empty()
                && args
                    .iter()
                    .all(|op| safe_operand(defs, local_tys, needs_drop, view, memo, stack, op)))
                || (args.is_empty() && needs_drop(result_ty))
        }
        Rvalue::TupleCtor { elems: args, .. }
        | Rvalue::ArrayCtor { elems: args, .. }
        | Rvalue::EnumCtor { args, .. } => {
            !args.is_empty()
                && args
                    .iter()
                    .all(|op| safe_operand(defs, local_tys, needs_drop, view, memo, stack, op))
        }
        Rvalue::MaybeCtor {
            value: Some(value), ..
        }
        | Rvalue::ResultCtor { value, .. }
        | Rvalue::InterfaceCtor { value, .. } => {
            owned_operand(defs, local_tys, needs_drop, view, memo, stack, value)
        }
        // `unpin(pinned)` consumes the `Pinned<T>` handle and moves the pointee
        // out of its stable-address storage (`HirExpr::PtrRead { value: Move(..) }`,
        // Phase 40 §5.6), so the result owns it. `Pinned::get` and `raw_read`
        // lower to the same rvalue but *borrow* the base, and own nothing.
        Rvalue::PtrRead {
            value: Operand::Move(base),
            ..
        } => owned_operand(
            defs,
            local_tys,
            needs_drop,
            view,
            memo,
            stack,
            &Operand::Move(*base),
        ),
        _ => false,
    }
}

/// Whether a local's value is owned (produced by an owning rvalue), seeing
/// through temporary copies/moves. String literals and borrowed projections are
/// not owned.
fn owned_local(
    defs: &HashMap<LocalId, &Rvalue>,
    local_tys: &HashMap<LocalId, TyId>,
    needs_drop: &impl Fn(TyId) -> bool,
    view: &impl Fn(DefId, TyId, bool) -> bool,
    memo: &mut HashMap<LocalId, bool>,
    stack: &mut Vec<LocalId>,
    local: LocalId,
) -> bool {
    if let Some(value) = memo.get(&local) {
        return *value;
    }
    if stack.contains(&local) {
        return false;
    }
    stack.push(local);
    let result_ty = local_tys.get(&local).copied().unwrap_or(TyId(0));
    let result = match defs.get(&local) {
        Some(rvalue) => produced_owned(
            defs, local_tys, needs_drop, view, memo, stack, rvalue, result_ty,
        ),
        None => false,
    };
    stack.pop();
    memo.insert(local, result);
    result
}

/// The temporary that holds the **replaced value** of a store
/// (`temp = <place>; DropOld(temp)`): the lowering reads the old value into a
/// temporary and `DropOld` drops it at the store. It is dropped by that statement,
/// not by a scope end, so it is not an obligation of its own (A16-14).
fn replaced_value_snapshots(body: &mir::MirBody) -> HashSet<LocalId> {
    let mut out = HashSet::new();
    for block in &body.blocks {
        diag::cancel::checkpoint();
        for pair in block.stmts.windows(2) {
            diag::cancel::checkpoint();
            if let [mir::Stmt::Assign(temp, _), mir::Stmt::DropOld(old)] = pair {
                if temp == old {
                    out.insert(*temp);
                }
            }
        }
    }
    out
}

/// The locals whose **whole value** is copied or moved into another owner by a
/// transfer that is **unconditional** - an assignment (`Use`/`Relocate`), a
/// result/interface/maybe constructor, a pointer read, or a store. Such a local
/// transferred its value (and its drop obligation) to the destination, so it is
/// not an obligation of its own (A16-14).
///
/// A **multi-operand** site - an aggregate constructor (`Struct`, `Tuple`,
/// `Array`, `Enum`) or a call argument list - is deliberately *not* listed. Its
/// operands are evaluated left to right, and a later one can leave the function
/// before the site is reached (`try f() else return`), so an earlier temporary is
/// still the owner on that path (A54-16). Those temporaries stay obligations and
/// the `Move` operand clears their flag at the site, which is exact on both paths.
///
/// An operand in a *borrow* position is not listed either: `print`, a field or
/// index read, an arithmetic operand, an `AccessRef` view and a `read` call
/// argument all keep the source the owner. This is the distinction the drop
/// elaboration needs to add a temporary as an obligation without double-dropping
/// the value it copied into a destination.
fn consumed_value_locals(body: &mir::MirBody) -> HashSet<LocalId> {
    fn whole(out: &mut HashSet<LocalId>, op: &mir::Operand) {
        if let mir::Operand::Move(local) | mir::Operand::Copy(local) = op {
            out.insert(*local);
        }
    }
    let mut out = HashSet::new();
    for block in &body.blocks {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            match stmt {
                mir::Stmt::Assign(_, rvalue) => match rvalue {
                    mir::Rvalue::Use(op)
                    | mir::Rvalue::Relocate { value: op, .. }
                    | mir::Rvalue::ResultCtor { value: op, .. }
                    | mir::Rvalue::InterfaceCtor { value: op, .. } => whole(&mut out, op),
                    mir::Rvalue::MaybeCtor {
                        value: Some(op), ..
                    } => whole(&mut out, op),
                    mir::Rvalue::PtrRead {
                        value: op @ mir::Operand::Move(_),
                        ..
                    } => whole(&mut out, op),
                    // A constructor or a call consumes its operands only when it
                    // is **reached**. The components are evaluated left to right
                    // and a later one can leave the function (`try f() else
                    // return`), so the temporary that holds an earlier component
                    // is still its owner on that path. Those temporaries stay
                    // obligations, each with its own drop flag; the `Move` operand
                    // clears the flag at the constructor/call on the completing
                    // path (A16-14's flag machinery), so no value drops twice.
                    // Listing them as consumed here unconditionally was A54-16.
                    mir::Rvalue::ArrayRepeat { value: op, .. } => whole(&mut out, op),
                    // Everything else reads its operands: `Print`, `Field`,
                    // `Index`, `Len`, `AccessRef`, the arithmetic and vector
                    // rvalues, `Is`, `Format`, ...
                    _ => {}
                },
                mir::Stmt::StoreField { value, .. }
                | mir::Stmt::StoreTupleField { value, .. }
                | mir::Stmt::StoreEnv { value, .. }
                | mir::Stmt::GlobalStore { value, .. }
                | mir::Stmt::StaticStore { value, .. } => whole(&mut out, value),
                _ => {}
            }
        }
        match &block.term {
            mir::Terminator::Return(Some(op)) => whole(&mut out, op),
            mir::Terminator::Branch { cond, .. } => {
                if let mir::Operand::Move(_) = cond {
                    whole(&mut out, cond);
                }
            }
            _ => {}
        }
    }
    out
}

/// The user locals that hold an owned, droppable value.
/// Temporaries read as a whole place by a pattern: the `AccessRef` of an empty path over
/// the temporary, which a conditional or `match` scrutinee produces.
fn scrutinee_temps(body: &mir::MirBody) -> HashSet<LocalId> {
    body.blocks
        .iter()
        .flat_map(|block| block.stmts.iter())
        .filter_map(|stmt| match stmt {
            Stmt::Assign(
                _,
                Rvalue::AccessRef {
                    base: Operand::Copy(local) | Operand::Move(local),
                    path,
                    ..
                },
            ) if path.is_empty() => Some(*local),
            _ => None,
        })
        .collect()
}

pub fn obligations(
    body: &mir::MirBody,
    needs_drop: &impl Fn(TyId) -> bool,
    view: &impl Fn(DefId, TyId, bool) -> bool,
) -> HashSet<LocalId> {
    let defs = def_rvalues(body);
    let local_tys: HashMap<LocalId, TyId> = body
        .locals
        .iter()
        .map(|local| (local.id, local.ty))
        .collect();
    let mut memo = HashMap::new();
    // A by-value parameter owns its value (the caller transferred the obligation) but has no defining
    // rvalue, so `owned_local` would answer `false` for it and a local initialised from it
    // (`let a = q;`) would receive the value without an obligation: its drop was lost
    // (OWN-MOVE-PARAM-REBIND). Seeding the memo makes every transfer see the parameter as an owner.
    for local in &body.locals {
        if (local.id as usize) < body.arg_count
            && matches!(local.access, hir::HirAccess::Move | hir::HirAccess::Owned)
            && needs_drop(local.ty)
        {
            memo.insert(local.id, true);
        }
    }
    let mut out = HashSet::new();
    // A16-14: a compiler temporary is an obligation when it owns a droppable value
    // that no `move` consumes - a discarded rvalue (`H(1);`) or a value only
    // borrowed by a call (`take(H(2))`). The temporary holds the only owner, so it
    // must drop it. A temporary that is moved into its destination transfers the
    // obligation there (`owned_local` sees through the move) and must not drop too;
    // a pattern scrutinee is the same case and keeps its `AccessRef`/payload reads
    // (a `Copy` base, never a `Move`).
    let consumed = consumed_value_locals(body);
    let replaced = replaced_value_snapshots(body);
    let scrutinees = scrutinee_temps(body);
    for local in &body.locals {
        if local.name.starts_with('$') && !scrutinees.contains(&local.id) {
            // Only a value that no owner consumed, and that is not the replaced
            // value of a store, stays the temporary's obligation.
            if consumed.contains(&local.id) || replaced.contains(&local.id) {
                continue;
            }
        }
        if !needs_drop(local.ty) {
            continue;
        }
        // A by-value parameter **owns** its value: the caller transferred the
        // drop obligation, so the callee must discharge it. A parameter has no
        // defining rvalue, so `owned_local` answers `false` for it (P1); a
        // `read`/`write` parameter is a view and owns nothing.
        if (local.id as usize) < body.arg_count
            && matches!(local.access, hir::HirAccess::Move | hir::HirAccess::Owned)
        {
            out.insert(local.id);
            continue;
        }
        // Any other parameter is a view of the caller's storage. Assigning to it
        // (`h = v` on a `write h`) replaces the caller's value, which the caller
        // still owns, so the assignment does not make the parameter an owner.
        if (local.id as usize) < body.arg_count {
            continue;
        }
        // Access intent does not decide ownership: `let write x = make()`
        // owns the result, while a place-backed access has a non-owning
        // `AccessRef` defining rvalue.
        let mut stack = Vec::new();
        if owned_local(
            &defs, &local_tys, needs_drop, view, &mut memo, &mut stack, local.id,
        ) {
            out.insert(local.id);
        }
    }
    out
}

/// Inserts `Drop` statements into every MIR body that owns heap values.
pub fn elaborate(
    mir: &mut Mir,
    liveness: &MirLiveness,
    check: &CheckResult,
    defs: &resolve::DefTable,
) {
    // Phase 41 rev 16 (A41-09): the receiver-view rule applies to a *method*'s
    // result, not to a free function's. A free `make(n): [T]` builds a fresh
    // buffer; a receiver-less associated function has no receiver to borrow.
    let is_receiver_method = |def: DefId| {
        defs.try_get(def)
            .is_some_and(|d| d.kind == resolve::DefKind::Method)
            && !check.tables.static_methods.contains(&def)
    };
    elaborate_with(
        mir,
        liveness,
        &|ty| needs_drop(check, ty),
        &|def, ty, has_receiver| {
            ty::returns_view(check, def)
                || (has_receiver
                    && is_receiver_method(def)
                    && ty::returns_receiver_view(
                        &check.cx,
                        &check.tables,
                        &check.struct_instances,
                        def,
                        ty,
                    ))
        },
        check.cx.bool_id(),
    );
}

/// As [`elaborate`], with an explicit droppability predicate and `bool` type.
pub fn elaborate_with(
    mir: &mut Mir,
    liveness: &MirLiveness,
    needs_drop: &impl Fn(TyId) -> bool,
    view: &impl Fn(DefId, TyId, bool) -> bool,
    bool_ty: TyId,
) {
    mir.touch();
    for body in mir.bodies.iter_mut() {
        diag::cancel::checkpoint();
        if !liveness.functions.contains_key(&body.key) {
            continue;
        }

        let mut owned: Vec<LocalId> = obligations(body, needs_drop, view).into_iter().collect();
        if owned.is_empty() {
            continue;
        }
        owned.sort_unstable();

        // Points where each local is assigned or moved. An `assigns` site is the
        // statement index of the assignment; a `moves` site is the insertion
        // point of the flag-clearing assignment: just after the consuming
        // statement, or the returned local's final scope-exit drop (falling back
        // to the terminator when there is no such marker). Inserting the clear
        // at the same point as that scope-exit drop makes the clear precede it, so
        // the value returned to the caller is not dropped in the callee.
        let mut assigns: HashMap<LocalId, Vec<(BlockId, usize)>> = HashMap::new();
        let mut moves: HashMap<LocalId, Vec<(BlockId, usize)>> = HashMap::new();
        // Phase 28 §5.6: the sub-places moved out of an owned aggregate, and the
        // re-initializations that restore them.
        let mut field_moves: FieldSites = HashMap::new();
        let mut field_reinits: FieldSites = HashMap::new();
        // Phase 54 §2.7 item 3: the constant element indices moved out of an owned fixed
        // array, each element with its own drop flag.
        let mut element_moves: ElementSites = HashMap::new();
        for (b, block) in body.blocks.iter().enumerate() {
            diag::cancel::checkpoint();
            for (s, stmt) in block.stmts.iter().enumerate() {
                diag::cancel::checkpoint();
                if let Stmt::Assign(local, _) = stmt {
                    assigns.entry(*local).or_default().push((b as BlockId, s));
                }
                // A pattern-level payload move consumes the aggregate's only
                // live payload (Phase 28 I7), so the aggregate's own drop is
                // skipped on the path that took it. Zeroing the payload slot is
                // not enough for a payload whose destructor is observable on a
                // moved-from value (an owning handle's declared destructor still
                // runs); the flag is the same guard a whole-local move clears.
                if let Stmt::Assign(
                    _,
                    Rvalue::MovePayload {
                        base: Operand::Copy(local) | Operand::Move(local),
                        ..
                    },
                ) = stmt
                {
                    moves.entry(*local).or_default().push((b as BlockId, s));
                }
                // A partial field move of an owned aggregate (Phase 28 §5.6): the
                // moved field's destructor must not run on the neutralized slot,
                // so the field gets its own drop flag.
                if let Stmt::Assign(
                    _,
                    Rvalue::MoveField {
                        base: Operand::Copy(local) | Operand::Move(local),
                        path,
                        ..
                    },
                ) = stmt
                {
                    if let [field] = path.as_slice() {
                        field_moves
                            .entry(*local)
                            .or_default()
                            .push((*field, (b as BlockId, s)));
                    }
                }
                if let Stmt::Assign(
                    _,
                    Rvalue::MoveIndex {
                        base: Operand::Copy(local) | Operand::Move(local),
                        index,
                        ..
                    },
                ) = stmt
                {
                    element_moves
                        .entry(*local)
                        .or_default()
                        .push((*index, (b as BlockId, s)));
                }
                // Re-initializing the moved sub-place (`obj.f = …`, Phase 28 I4)
                // restores the field's obligation.
                if let Stmt::StoreField { base, field, .. } = stmt {
                    field_reinits
                        .entry(*base)
                        .or_default()
                        .push((*field, (b as BlockId, s)));
                }
                // A raw store (`T.raw_write` / `<ptr>.raw_write`) writes the
                // value's bits into raw memory, so the operand is consumed. A
                // generic body keeps it a plain read because the `T` reached
                // through a bound the analysis does not see may be `Copyable`;
                // here the instance type is concrete, so `needs_drop` decides: a
                // value that needs drop is genuinely moved into the storage and
                // the source's obligation is discharged (otherwise the source
                // and the raw storage would both drop it).
                let stored = match stmt {
                    Stmt::Assign(_, Rvalue::RawWrite { value, .. }) => Some(value),
                    Stmt::Assign(_, Rvalue::PtrWrite { stored, .. }) => Some(stored),
                    _ => None,
                };
                if let Some(Operand::Copy(local) | Operand::Move(local)) = stored {
                    let ty = body.locals.iter().find(|l| l.id == *local).map(|l| l.ty);
                    if ty.is_some_and(needs_drop) {
                        moves.entry(*local).or_default().push((b as BlockId, s + 1));
                    }
                }
                for operand in mir::stmt_operands(stmt) {
                    if let Operand::Move(local) = operand {
                        moves.entry(*local).or_default().push((b as BlockId, s + 1));
                    }
                }
            }
            if let Terminator::Return(Some(Operand::Copy(local) | Operand::Move(local))) =
                &block.term
            {
                // Return consumes the final value before its scope-exit drop,
                // which may precede other locals' ScopeEnds in this block.
                // Earlier lifetimes of a reinitialized binding must still drop.
                let last_assign = block
                    .stmts
                    .iter()
                    .rposition(|stmt| matches!(stmt, Stmt::Assign(id, _) if id == local));
                let at = block
                    .stmts
                    .iter()
                    .enumerate()
                    .rev()
                    .find_map(|(i, stmt)| {
                        (matches!(stmt, Stmt::ScopeEnd(id) if id == local)
                            && last_assign.is_none_or(|assignment| assignment < i))
                        .then_some(i + 1)
                    })
                    .unwrap_or(block.stmts.len());
                moves.entry(*local).or_default().push((b as BlockId, at));
            }
        }

        let false_const = Operand::Const(hir::Const::Bool(false), bool_ty);
        let true_const = Operand::Const(hir::Const::Bool(true), bool_ty);

        // Every obligation gets a fresh flag local, initialized false at the
        // entry block. Drops are guarded by the flag and placed before every
        // `return`, which is sound for conditional initialization/moves and for
        // uses of values derived from the local (dropping after the last direct
        // use could free a buffer still referenced by a field/slice view).
        let base_local = body.locals.iter().map(|l| l.id).max().unwrap_or(0) + 1;
        let mut flag_for: HashMap<LocalId, LocalId> = HashMap::new();
        let mut edits: Vec<(BlockId, usize, Stmt)> = Vec::new();
        for (offset, local) in owned.iter().enumerate() {
            let flag = base_local + offset as LocalId;
            let span = body
                .locals
                .iter()
                .find(|l| l.id == *local)
                .map(|l| l.span)
                .unwrap_or_else(|| {
                    span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0))
                });
            body.locals.push(mir::LocalDecl {
                id: flag,
                name: format!("$df{local}").into(),
                ty: bool_ty,
                access: HirAccess::Owned,
                storage: None,
                span,
                align: None,
                parallel: None,
                scope: u32::MAX,
            });
            flag_for.insert(*local, flag);
            // A by-value **parameter** is owned from the entry block, so its
            // guard starts set; every other obligation starts unset and is set by
            // its defining assignment (P1).
            let initial = if (*local as usize) < body.arg_count {
                true_const.clone()
            } else {
                false_const.clone()
            };
            edits.push((body.entry, 0, Stmt::Assign(flag, Rvalue::Use(initial))));
        }

        // Phase 28 §5.6: a per-field drop flag for each sub-place moved out of an
        // owned aggregate. The flag starts set (the field is owned), is cleared by
        // the move and set again by a re-initialization; the aggregate's drop
        // consults it, so the neutralized slot does not run the field's
        // destructor.
        let mut field_flag_for: HashMap<(LocalId, DefId), LocalId> = HashMap::new();
        let mut next_flag = base_local + owned.len() as LocalId;
        for local in &owned {
            let Some(moved) = field_moves.get(local) else {
                continue;
            };
            let span = body
                .locals
                .iter()
                .find(|l| l.id == *local)
                .map(|l| l.span)
                .unwrap_or_else(|| {
                    span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0))
                });
            let mut seen: HashSet<DefId> = HashSet::new();
            for (field, _) in moved {
                if !seen.insert(*field) {
                    continue;
                }
                let flag = next_flag;
                next_flag += 1;
                body.locals.push(mir::LocalDecl {
                    id: flag,
                    name: format!("$dff{local}_{}", field.0).into(),
                    ty: bool_ty,
                    access: HirAccess::Owned,
                    storage: None,
                    span,
                    align: None,
                    parallel: None,
                    scope: u32::MAX,
                });
                field_flag_for.insert((*local, *field), flag);
                edits.push((
                    body.entry,
                    0,
                    Stmt::Assign(flag, Rvalue::Use(true_const.clone())),
                ));
            }
        }

        // Phase 54 §2.7 item 3: a per-element drop flag for each constant index moved out
        // of an owned fixed array. It starts set, is cleared by the move and set again by
        // a whole re-assignment of the array (element stores after a move are E2508).
        let mut element_flag_for: HashMap<(LocalId, u64), LocalId> = HashMap::new();
        for local in &owned {
            let Some(moved) = element_moves.get(local) else {
                continue;
            };
            let span = body
                .locals
                .iter()
                .find(|l| l.id == *local)
                .map(|l| l.span)
                .unwrap_or_else(|| {
                    span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0))
                });
            let mut seen: HashSet<u64> = HashSet::new();
            for (index, _) in moved {
                if !seen.insert(*index) {
                    continue;
                }
                let flag = next_flag;
                next_flag += 1;
                body.locals.push(mir::LocalDecl {
                    id: flag,
                    name: format!("$dfe{local}_{index}").into(),
                    ty: bool_ty,
                    access: HirAccess::Owned,
                    storage: None,
                    span,
                    align: None,
                    parallel: None,
                    scope: u32::MAX,
                });
                element_flag_for.insert((*local, *index), flag);
                edits.push((
                    body.entry,
                    0,
                    Stmt::Assign(flag, Rvalue::Use(true_const.clone())),
                ));
            }
        }

        // The moved elements of an obligation, each with its flag (Phase 54 §2.7 item 3).
        let moved_element_flags = |local: &LocalId| -> Vec<(u64, LocalId)> {
            let mut out: Vec<(u64, LocalId)> = element_flag_for
                .iter()
                .filter(|((l, _), _)| l == local)
                .map(|((_, index), flag)| (*index, *flag))
                .collect();
            out.sort_unstable();
            out
        };

        // P16.5.2b: the replaced value of a store to a field that has a per-field
        // flag is dropped only while that flag is set, so a field moved out on the
        // path that reaches the store is not dropped again. The read and the
        // `DropOld` keep their positions, so the edit indices below stay valid.
        for block in body.blocks.iter_mut() {
            diag::cancel::checkpoint();
            for s in 1..block.stmts.len() {
                diag::cancel::checkpoint();
                let guarded = match (&block.stmts[s - 1], &block.stmts[s]) {
                    (
                        Stmt::Assign(temp, Rvalue::Field(Operand::Copy(base), field, _)),
                        Stmt::DropOld(old),
                    ) if temp == old => field_flag_for.get(&(*base, *field)).map(|f| (*old, *f)),
                    _ => None,
                };
                if let Some((old, flag)) = guarded {
                    block.stmts[s] = Stmt::DropIfFlag {
                        local: old,
                        flag,
                        moved: Vec::new(),
                        moved_elements: Vec::new(),
                    };
                }
            }
        }

        // The field flag is cleared by the move and set again by a
        // re-initialization — of the field itself (`obj.f = …`) or of the whole
        // aggregate (which initializes every field, §5.6's `init(p)`).
        for local in &owned {
            for (index, (b, s)) in element_moves.get(local).into_iter().flatten() {
                if let Some(flag) = element_flag_for.get(&(*local, *index)).copied() {
                    edits.push((
                        *b,
                        s + 1,
                        Stmt::Assign(flag, Rvalue::Use(false_const.clone())),
                    ));
                }
            }
            for (b, s) in assigns.get(local).into_iter().flatten() {
                for (_, flag) in moved_element_flags(local) {
                    edits.push((
                        *b,
                        s + 1,
                        Stmt::Assign(flag, Rvalue::Use(true_const.clone())),
                    ));
                }
            }
            for (field, (b, s)) in field_moves.get(local).into_iter().flatten() {
                if let Some(flag) = field_flag_for.get(&(*local, *field)).copied() {
                    edits.push((
                        *b,
                        s + 1,
                        Stmt::Assign(flag, Rvalue::Use(false_const.clone())),
                    ));
                }
            }
            for (field, (b, s)) in field_reinits.get(local).into_iter().flatten() {
                if let Some(flag) = field_flag_for.get(&(*local, *field)).copied() {
                    edits.push((
                        *b,
                        s + 1,
                        Stmt::Assign(flag, Rvalue::Use(true_const.clone())),
                    ));
                }
            }
            let field_flags: Vec<LocalId> = field_flag_for
                .iter()
                .filter(|((l, _), _)| l == local)
                .map(|(_, flag)| *flag)
                .collect();
            for (b, s) in assigns.get(local).into_iter().flatten() {
                for flag in &field_flags {
                    edits.push((
                        *b,
                        s + 1,
                        Stmt::Assign(*flag, Rvalue::Use(true_const.clone())),
                    ));
                }
            }
        }

        // The moved sub-places of an obligation, each with its flag, for the
        // guarded drop statement.
        let moved_fields = |local: &LocalId| -> Vec<(DefId, LocalId)> {
            let mut out: Vec<(DefId, LocalId)> = field_moves
                .get(local)
                .into_iter()
                .flatten()
                .filter_map(|(field, _)| {
                    field_flag_for
                        .get(&(*local, *field))
                        .map(|flag| (*field, *flag))
                })
                .collect();
            out.sort_unstable();
            out.dedup();
            out
        };

        // Set the flag on every assignment and clear it on every move.
        for local in &owned {
            let flag = flag_for[local];
            for (b, s) in assigns.get(local).into_iter().flatten() {
                edits.push((
                    *b,
                    s + 1,
                    Stmt::Assign(flag, Rvalue::Use(true_const.clone())),
                ));
            }
            for (b, at) in moves.get(local).into_iter().flatten() {
                edits.push((
                    *b,
                    *at,
                    Stmt::Assign(flag, Rvalue::Use(false_const.clone())),
                ));
            }
        }

        // Drop placement (Phase 16 §5.1). A drop goes at the end of the
        // innermost scope containing the binding — its `ScopeEnd` marker — in
        // reverse declaration order (the markers are emitted innermost-scope
        // first, reverse declaration within a scope); every exit path emits a
        // `ScopeEnd` for each scope it leaves, so these cover them all. An
        // obligation with no `ScopeEnd` (a by-value parameter) keeps a guarded
        // drop before every `return` as a net. Each drop clears its flag, so a
        // value is dropped at most once on a path.
        for local in owned.iter().rev() {
            let flag = flag_for[local];
            let moved = moved_fields(local);
            let moved_elements = moved_element_flags(local);
            let mut scope_ended = false;
            for (b, block) in body.blocks.iter().enumerate() {
                diag::cancel::checkpoint();
                for (s, stmt) in block.stmts.iter().enumerate() {
                    diag::cancel::checkpoint();
                    if matches!(stmt, Stmt::ScopeEnd(l) if l == local) {
                        scope_ended = true;
                        edits.push((
                            b as BlockId,
                            s + 1,
                            Stmt::DropIfFlag {
                                local: *local,
                                flag,
                                moved: moved.clone(),
                                moved_elements: moved_elements.clone(),
                            },
                        ));
                        edits.push((
                            b as BlockId,
                            s + 1,
                            Stmt::Assign(flag, Rvalue::Use(false_const.clone())),
                        ));
                    }
                }
            }
            {
                for (b, block) in body.blocks.iter().enumerate() {
                    diag::cancel::checkpoint();
                    if matches!(block.term, Terminator::AsyncDestroy)
                        || (!scope_ended && matches!(block.term, Terminator::Return(_)))
                    {
                        edits.push((
                            b as BlockId,
                            block.stmts.len(),
                            Stmt::DropIfFlag {
                                local: *local,
                                flag,
                                moved: moved.clone(),
                                moved_elements: moved_elements.clone(),
                            },
                        ));
                    }
                }
            }
        }

        // Drop on overwrite (Phase 16 §5.1): the replaced value's lifetime ends
        // at the reassignment, so a guarded drop releases it there. It is
        // skipped when the assignment's own operand moved the local — that move
        // cleared the flag, and the flag clears are pushed before these edits.
        // A local with a single assignment is its own initializer, whose flag is
        // false on every path that reaches it (the scope-exit drop cleared it on
        // a previous iteration), so only two or more assignment sites can
        // replace a live value.
        for local in owned.iter() {
            let flag = flag_for[local];
            if assigns.get(local).map_or(0, Vec::len) <= 1 {
                continue;
            }
            for (b, s) in assigns.get(local).into_iter().flatten() {
                edits.push((
                    *b,
                    *s,
                    Stmt::DropIfFlag {
                        local: *local,
                        flag,
                        moved: moved_fields(local),
                        moved_elements: moved_element_flags(local),
                    },
                ));
                edits.push((*b, *s, Stmt::Assign(flag, Rvalue::Use(false_const.clone()))));
            }
        }

        // Apply edits so that, at a shared point, flag writes precede drops and
        // drops are in reverse declaration order.
        edits.sort_by_key(|(b, i, _)| (*b, *i));
        for (block, position, stmt) in edits.into_iter().rev() {
            let stmts = &mut body.blocks[block as usize].stmts;
            let at = position.min(stmts.len());
            stmts.insert(at, stmt);
        }
    }
}

/// P16.5.2b: a store to an array element that is moved out somewhere in the body
/// keeps no replaced-value drop. A fixed-array element has no drop flag of its own,
/// and reading a moved place is an error, so the read of the replaced value and its
/// `DropOld` (the pair the lowering emits right before the store) are removed. The
/// store itself is kept. A store to a field moved out somewhere gets a field-flag
/// guard instead (`elaborate_with`). The pass runs before the ownership check, which
/// would otherwise see the read of the moved place.
pub fn strip_moved_replacements(mir: &mut Mir) {
    mir.touch();
    for body in mir.bodies.iter_mut() {
        diag::cancel::checkpoint();
        let moved_elements: HashSet<LocalId> = body
            .blocks
            .iter()
            .flat_map(|block| block.stmts.iter())
            .filter_map(|stmt| match stmt {
                Stmt::Assign(
                    _,
                    Rvalue::MoveIndex {
                        base: Operand::Copy(local) | Operand::Move(local),
                        ..
                    },
                ) => Some(*local),
                _ => None,
            })
            .collect();
        if !moved_elements.is_empty() {
            for block in body.blocks.iter_mut() {
                diag::cancel::checkpoint();
                let mut dead: HashSet<usize> = HashSet::new();
                for s in 0..block.stmts.len().saturating_sub(2) {
                    diag::cancel::checkpoint();
                    let Stmt::Assign(temp, _) = &block.stmts[s] else {
                        continue;
                    };
                    if !matches!(&block.stmts[s + 1], Stmt::DropOld(local) if local == temp) {
                        continue;
                    }
                    let moved_target = matches!(
                        &block.stmts[s + 2],
                        Stmt::Assign(
                            _,
                            Rvalue::IndexSet {
                                base: Operand::Copy(local) | Operand::Move(local),
                                ..
                            },
                        ) if moved_elements.contains(local)
                    );
                    if moved_target {
                        dead.insert(s);
                        dead.insert(s + 1);
                    }
                }
                if !dead.is_empty() {
                    let stmts = std::mem::take(&mut block.stmts);
                    block.stmts = stmts
                        .into_iter()
                        .enumerate()
                        .filter(|(i, _)| !dead.contains(i))
                        .map(|(_, stmt)| stmt)
                        .collect();
                }
            }
        }
    }
}

/// Verifies drop correctness; returns internal (`E0903`) diagnostics.
/// Phase 28 §8 (`mir-check`): the per-field drop flags and exactly-once drops
/// at sub-place granularity. For every body, a sub-place moved out of an owned
/// aggregate must be listed in that aggregate's guarded drop
/// (`Stmt::DropIfFlag { moved }`), and the flag listed for it must be cleared by
/// the move — otherwise the aggregate's glue would drop the moved sub-place (a
/// second time) or skip a live one. A listed sub-place the body never moves, or
/// a listed flag that is not a declared local, is an internal inconsistency.
fn verify_partial_drops(
    body: &mir::MirBody,
    obligations: &HashSet<LocalId>,
    span_of: &impl Fn(LocalId) -> Option<span::Span>,
    errors: &mut Vec<Diagnostic>,
) {
    let mut moved: HashMap<LocalId, HashSet<DefId>> = HashMap::new();
    let mut listed: HashMap<LocalId, HashSet<(DefId, LocalId)>> = HashMap::new();
    let mut cleared: HashSet<LocalId> = HashSet::new();
    for block in &body.blocks {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            match stmt {
                Stmt::Assign(
                    _,
                    Rvalue::MoveField {
                        base: Operand::Copy(local) | Operand::Move(local),
                        path,
                        ..
                    },
                ) => {
                    if let [field] = path.as_slice() {
                        moved.entry(*local).or_default().insert(*field);
                    }
                }
                Stmt::Assign(flag, Rvalue::Use(Operand::Const(hir::Const::Bool(false), _))) => {
                    cleared.insert(*flag);
                }
                Stmt::DropIfFlag {
                    local,
                    moved: guards,
                    ..
                } => {
                    for (field, flag) in guards {
                        listed.entry(*local).or_default().insert((*field, *flag));
                    }
                }
                _ => {}
            }
        }
    }

    let report = |local: LocalId, message: &str, errors: &mut Vec<Diagnostic>| {
        if let Some(span) = span_of(local) {
            errors.push(
                Diagnostic::error(
                    "E0903",
                    format!("partial drop verification failed: {message} `%{local}`"),
                )
                .with_primary(span, message.to_string()),
            );
        }
    };

    // A moved sub-place of an obligation must be guarded by the aggregate's
    // drop, and its flag must be cleared by the move.
    for (local, fields) in &moved {
        if !obligations.contains(local) {
            continue;
        }
        let guards = listed.get(local);
        for field in fields {
            let Some((_, flag)) = guards.and_then(|g| g.iter().find(|(f, _)| f == field)) else {
                report(
                    *local,
                    "a moved sub-place is not guarded by the aggregate's drop",
                    errors,
                );
                continue;
            };
            if !cleared.contains(flag) {
                report(
                    *local,
                    "a moved sub-place's drop flag is never cleared by the move",
                    errors,
                );
            }
        }
    }

    // A listed guard must name a sub-place the body really moves, with a
    // declared flag local.
    for (local, guards) in &listed {
        for (field, flag) in guards {
            if !moved.get(local).is_some_and(|m| m.contains(field)) {
                report(*local, "a guarded sub-place is never moved", errors);
            }
            if !body.locals.iter().any(|l| l.id == *flag) {
                report(
                    *local,
                    "a sub-place drop flag is not a declared local",
                    errors,
                );
            }
        }
    }
}

pub fn verify(mir: &Mir, check: &CheckResult, defs: &resolve::DefTable) -> Vec<Diagnostic> {
    let is_receiver_method = |def: DefId| {
        defs.try_get(def)
            .is_some_and(|d| d.kind == resolve::DefKind::Method)
            && !check.tables.static_methods.contains(&def)
    };
    verify_with(
        mir,
        &|ty| needs_drop(check, ty),
        &|def, ty, has_receiver| {
            ty::returns_view(check, def)
                || (has_receiver
                    && is_receiver_method(def)
                    && ty::returns_receiver_view(
                        &check.cx,
                        &check.tables,
                        &check.struct_instances,
                        def,
                        ty,
                    ))
        },
    )
}

/// As [`verify`], with an explicit droppability predicate.
pub fn verify_with(
    mir: &Mir,
    needs_drop: &impl Fn(TyId) -> bool,
    view: &impl Fn(DefId, TyId, bool) -> bool,
) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    for body in &mir.bodies {
        diag::cancel::checkpoint();
        let obligations = obligations(body, needs_drop, view);
        let span_of = |local: LocalId| body.locals.iter().find(|l| l.id == local).map(|l| l.span);
        verify_drop_cfg(body, &obligations, &span_of, &mut errors);
        verify_partial_drops(body, &obligations, &span_of, &mut errors);
    }
    errors
}

// Drop-state bits. A local may be in several states at a CFG join; the verifier
// reports when an unguarded drop can observe a state that is not Init.
const UNINIT: u8 = 1;
const INIT: u8 = 2;
const MOVED: u8 = 4;
const DROPPED: u8 = 8;

fn initial_drop_state(body: &mir::MirBody, obligations: &HashSet<LocalId>) -> Vec<u8> {
    let mut state = vec![UNINIT; body.locals.len()];
    for local in obligations {
        let index = *local as usize;
        if index < body.arg_count {
            if let Some(decl) = body.locals.get(index) {
                if matches!(decl.access, HirAccess::Move | HirAccess::Owned) {
                    state[index] = INIT;
                }
            }
        }
    }
    state
}

fn join_state(a: Option<Vec<u8>>, b: &[u8]) -> Option<Vec<u8>> {
    Some(match a {
        None => b.to_vec(),
        Some(mut a) => {
            for (slot, bit) in a.iter_mut().zip(b) {
                *slot |= *bit;
            }
            a
        }
    })
}

fn drop_message(bits: u8) -> Option<&'static str> {
    if bits & UNINIT != 0 {
        Some("drop of uninitialized value")
    } else if bits & MOVED != 0 {
        Some("drop of moved value")
    } else if bits & DROPPED != 0 {
        Some("double drop")
    } else if bits & INIT == 0 {
        Some("drop of uninitialized value")
    } else {
        None
    }
}

/// A guarded drop removes the initialized paths; moved/uninitialized paths keep
/// their state (the flag is false there).
fn guarded_drop(bits: u8) -> u8 {
    let init = bits & INIT;
    let rest = bits & !INIT;
    rest | if init != 0 { DROPPED } else { 0 }
}

fn is_replaced_read(stmts: &[Stmt], s: usize, local: LocalId) -> bool {
    s > 0
        && matches!(
            &stmts[s - 1],
            Stmt::Assign(temp, Rvalue::Field(Operand::Copy(_), _, _)) if *temp == local
        )
}

fn transfer_drop_stmt(
    stmt: &Stmt,
    stmts: &[Stmt],
    s: usize,
    state: &mut [u8],
    obligations: &HashSet<LocalId>,
    span_of: &impl Fn(LocalId) -> Option<span::Span>,
    errors: &mut Vec<Diagnostic>,
) {
    match stmt {
        Stmt::Drop(local) => {
            let index = *local as usize;
            if !obligations.contains(local) {
                if let Some(span) = span_of(*local) {
                    errors.push(
                        Diagnostic::error(
                            "E0903",
                            format!(
                                "drop obligation verification failed: drop of a value that \
                                 does not need dropping `%{local}`"
                            ),
                        )
                        .with_primary(span, "does not need dropping".to_string()),
                    );
                }
            } else if let Some(bits) = state.get(index).copied() {
                if let Some(message) = drop_message(bits) {
                    if let Some(span) = span_of(*local) {
                        errors.push(
                            Diagnostic::error(
                                "E0903",
                                format!(
                                    "drop obligation verification failed: {message} `%{local}`"
                                ),
                            )
                            .with_primary(span, message.to_string()),
                        );
                    }
                }
                if let Some(slot) = state.get_mut(index) {
                    *slot = DROPPED;
                }
            }
        }
        Stmt::DropIfFlag { local, .. } => {
            if !obligations.contains(local) && !is_replaced_read(stmts, s, *local) {
                if let Some(span) = span_of(*local) {
                    errors.push(
                        Diagnostic::error(
                            "E0903",
                            format!(
                                "drop obligation verification failed: drop of a value that \
                                 does not need dropping `%{local}`"
                            ),
                        )
                        .with_primary(span, "does not need dropping".to_string()),
                    );
                }
            } else if let Some(slot) = state.get_mut(*local as usize) {
                *slot = guarded_drop(*slot);
            }
        }
        Stmt::Assign(dest, _) if obligations.contains(dest) => {
            if let Some(slot) = state.get_mut(*dest as usize) {
                *slot = INIT;
            }
        }
        _ => {}
    }
    for operand in mir::stmt_operands(stmt) {
        if let Operand::Move(local) = operand {
            if obligations.contains(local) {
                if let Some(slot) = state.get_mut(*local as usize) {
                    *slot = MOVED;
                }
            }
        }
    }
}

fn transfer_drop_term(
    term: &Terminator,
    state: &mut [u8],
    obligations: &HashSet<LocalId>,
    span_of: &impl Fn(LocalId) -> Option<span::Span>,
    errors: Option<&mut Vec<Diagnostic>>,
) {
    if matches!(term, Terminator::Return(_) | Terminator::AsyncDestroy) {
        let op = match term {
            Terminator::Return(op) => op.as_ref(),
            _ => None,
        };
        if let Some(Operand::Move(local)) = op {
            if obligations.contains(local) {
                if let Some(slot) = state.get_mut(*local as usize) {
                    *slot = MOVED;
                }
            }
        }
        if let Some(errors) = errors {
            for local in obligations {
                let initialized = state
                    .get(*local as usize)
                    .is_some_and(|bits| bits & INIT != 0);
                if initialized {
                    if let Some(span) = span_of(*local) {
                        errors.push(
                            Diagnostic::error(
                                "E0903",
                                format!(
                                    "drop obligation verification failed: missing drop `%{local}`"
                                ),
                            )
                            .with_primary(span, "missing drop".to_string()),
                        );
                    }
                }
            }
        }
    }
}

/// CFG-aware whole-local drop verifier (P16.5.8): every `Drop` must see an
/// initialized value that was not moved or dropped on any reaching path, and
/// every `Return` must have discharged (dropped or moved) every obligation.
fn verify_drop_cfg(
    body: &mir::MirBody,
    obligations: &HashSet<LocalId>,
    span_of: &impl Fn(LocalId) -> Option<span::Span>,
    errors: &mut Vec<Diagnostic>,
) {
    verify_drop_order(body, errors);
    let mut preds: Vec<Vec<BlockId>> = vec![Vec::new(); body.blocks.len()];
    for (b, block) in body.blocks.iter().enumerate() {
        diag::cancel::checkpoint();
        for succ in crate::cfg::successors(block) {
            preds[succ as usize].push(b as BlockId);
        }
    }
    let initial = initial_drop_state(body, obligations);
    let mut in_state: Vec<Option<Vec<u8>>> = vec![None; body.blocks.len()];
    let mut out_state: Vec<Option<Vec<u8>>> = vec![None; body.blocks.len()];
    let mut changed = true;
    while changed {
        diag::cancel::checkpoint();
        changed = false;
        for b in 0..body.blocks.len() {
            diag::cancel::checkpoint();
            let mut entry = if b == body.entry as usize {
                Some(initial.clone())
            } else {
                None
            };
            for pred in &preds[b] {
                if let Some(out) = &out_state[*pred as usize] {
                    entry = join_state(entry, out);
                }
            }
            let Some(mut state) = entry.clone() else {
                continue;
            };
            let stmts = &body.blocks[b].stmts;
            let mut sink = Vec::new();
            for (s, stmt) in stmts.iter().enumerate() {
                diag::cancel::checkpoint();
                transfer_drop_stmt(stmt, stmts, s, &mut state, obligations, span_of, &mut sink);
            }
            transfer_drop_term(&body.blocks[b].term, &mut state, obligations, span_of, None);
            if in_state[b] != entry || out_state[b].as_ref() != Some(&state) {
                in_state[b] = entry;
                out_state[b] = Some(state);
                changed = true;
            }
        }
    }

    let cancel_exits = cancellation_exit_blocks(body);
    for (b, (in_state_b, block)) in in_state.iter().zip(&body.blocks).enumerate() {
        diag::cancel::checkpoint();
        let before = errors.len();
        let mut state = in_state_b.clone().unwrap_or_else(|| initial.clone());
        let stmts = &block.stmts;
        for (s, stmt) in stmts.iter().enumerate() {
            diag::cancel::checkpoint();
            transfer_drop_stmt(stmt, stmts, s, &mut state, obligations, span_of, errors);
        }
        transfer_drop_term(&block.term, &mut state, obligations, span_of, Some(errors));
        // Phase 47 rev 68 (H4, E4712): the block a cancelled iteration leaves through is a
        // cancellation cleanup edge. A drop obligation that is wrong there is not an ordinary
        // elaboration slip: the cancelled path would leak, or destroy twice, what the iteration
        // owns. The same verification, reported under the cancellation code.
        if cancel_exits.contains(&(b as BlockId)) {
            for error in &mut errors[before..] {
                error.code = "E4712".to_string();
                error.message = format!(
                    "cancellation cleanup is unsound: {}",
                    error
                        .message
                        .trim_start_matches("drop obligation verification failed: ")
                );
            }
        }
    }
}

/// The blocks a cancelled pooled iteration branches to: the `then` target of a branch on a
/// `CancelPoll` result (Phase 47 rev 67 lowers every checkpoint in a pooled body this way).
fn cancellation_exit_blocks(body: &mir::MirBody) -> HashSet<BlockId> {
    let polls: HashSet<LocalId> = body
        .blocks
        .iter()
        .flat_map(|block| block.stmts.iter())
        .filter_map(|stmt| match stmt {
            Stmt::Assign(local, mir::Rvalue::CancelPoll { .. }) => Some(*local),
            _ => None,
        })
        .collect();
    body.blocks
        .iter()
        .filter_map(|block| match &block.term {
            mir::Terminator::Branch {
                cond: mir::Operand::Copy(local) | mir::Operand::Move(local),
                then_block,
                ..
            } if polls.contains(local) => Some(*then_block),
            _ => None,
        })
        .collect()
}

/// **P16.5.8e** (A16-04): drop order is reverse declaration within a scope.
/// The elaborator places each scope-exit drop right after its `ScopeEnd(local)`
/// marker and emits the markers innermost-scope first and, inside one scope, in
/// reverse declaration order. Lowering records the lexical scope in
/// `LocalDecl::scope`, so two `ScopeEnd`s of the same scope in one block must
/// name strictly decreasing locals (`LocalId` is the declaration order). This
/// catches a reordered or hand-built body without relying on a global drop
/// sequence, which crosses sibling scopes and replacement drops.
fn verify_drop_order(body: &mir::MirBody, errors: &mut Vec<Diagnostic>) {
    for block in &body.blocks {
        diag::cancel::checkpoint();
        let mut last: HashMap<u32, LocalId> = HashMap::new();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            let Stmt::ScopeEnd(local) = stmt else {
                continue;
            };
            let Some(decl) = body.locals.get(*local as usize) else {
                continue;
            };
            if decl.scope == u32::MAX {
                continue;
            }
            if let Some(prev) = last.get(&decl.scope) {
                if *local >= *prev {
                    errors.push(
                        Diagnostic::error(
                            "E0903",
                            format!(
                                "drop obligation verification failed: drop order is not \
                                 reverse declaration `%{local}` after `%{prev}`"
                            ),
                        )
                        .with_primary(
                            decl.span,
                            "this local ends after an earlier-declared local in the same scope"
                                .to_string(),
                        ),
                    );
                }
            }
            last.insert(decl.scope, *local);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hir::Const;
    use mir::{BasicBlock, LocalDecl, MirBody, Terminator};
    use resolve::DefId;
    use span::{BytePos, SourceId, Span};

    fn build(text: &str) -> mir::Mir {
        build_with(text, false)
    }

    fn build_with(text: &str, partial_moves: bool) -> mir::Mir {
        let mut sm = span::SourceMap::new();
        let src = sm.add("t.tn", text);
        let parsed = parser::parse_with(&sm, src, parser::ParseFeatures { partial_moves });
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
            partial_moves,
        );
        mir.mir
    }

    fn elaborate_text(text: &str) -> mir::Mir {
        let mut mir = build(text);
        let liveness = crate::mir_liveness::analyze(&mir);
        elaborate_with(&mut mir, &liveness, &|_| true, &|_, _, _| false, TyId(0));
        mir
    }

    fn elaborate_text_partial(text: &str) -> mir::Mir {
        let mut mir = build_with(text, true);
        let liveness = crate::mir_liveness::analyze(&mir);
        elaborate_with(&mut mir, &liveness, &|_| true, &|_, _, _| false, TyId(0));
        mir
    }

    fn has_any_drop(body: &mir::MirBody) -> bool {
        body.blocks.iter().any(|block| {
            block
                .stmts
                .iter()
                .any(|stmt| matches!(stmt, Stmt::Drop(_) | Stmt::DropIfFlag { .. }))
        })
    }

    /// Phase 28 §8 (`mir-check`): the elaborated per-field flags satisfy the
    /// sub-place verifier, and an aggregate drop that lost the guard for a moved
    /// sub-place is rejected.
    #[test]
    fn partial_drop_verifier_checks_the_guards() {
        let source = "struct O { f: function(i32) -> i32 }\n\
            function main(): void { let n = 1; let o = O((i: i32) => i + n); let move f = o.f; let keep = f; }";
        let mut mir = elaborate_text_partial(source);
        assert!(
            verify_with(&mir, &|_| true, &|_, _, _| false).is_empty(),
            "the elaborated partial move must verify"
        );
        // Simulate the regression the verifier exists to catch: the aggregate's
        // drop no longer guards the moved sub-place.
        let mut guards = 0;
        for body in mir.bodies.iter_mut() {
            for block in body.blocks.iter_mut() {
                for stmt in block.stmts.iter_mut() {
                    if let Stmt::DropIfFlag { moved, .. } = stmt {
                        if !moved.is_empty() {
                            guards += 1;
                            moved.clear();
                        }
                    }
                }
            }
        }
        assert!(guards > 0, "expected a guarded partial drop to exist");
        assert!(
            !verify_with(&mir, &|_| true, &|_, _, _| false).is_empty(),
            "an unguarded moved sub-place must be rejected"
        );
    }

    /// Phase 28 §8 (`fuzz`): a deterministic pseudo-random walk over a pool of
    /// partial-move CFG shapes must pass the sub-place verifier, and the walk
    /// must actually exercise every shape.
    #[test]
    fn random_partial_move_cfgs_verify() {
        let shapes: [&str; 6] = [
            // A plain field move.
            "struct O { s: string }\n\
             function main(): void { let n = 1; let o = O(`v=${n}`); let move s = o.s; print(s); }",
            // A conditional field move (the else path never touches the aggregate).
            "struct O { s: string }\n\
             function main(): void { let n = 1; let o = O(`v=${n}`);\n\
                 if (n > 0) { let move s = o.s; print(s); } else { print(n); } }",
            // A reinitialized sub-place.
            "struct O { s: string }\n\
             function main(): void { let n = 1; let o = O(`v=${n}`); let move s = o.s;\n\
                 o.s = `w=${n}`; print(o.s); print(s); }",
            // A loop-local move (one move site, executed per iteration).
            "struct O { s: string }\n\
             function main(): void { let i = 0;\n\
                 while (i < 2) { let o = O(`v=${i}`); let move s = o.s; print(s); i = i + 1; } }",
            // A second field stays owned beside the moved one.
            "struct P { a: string, b: string }\n\
             function main(): void { let n = 1; let p = P(`a=${n}`, `b=${n}`);\n\
                 let move a = p.a; print(a); print(p.b); }",
            // A nested aggregate field move.
            "struct O { s: string }\n\
             struct W { inner: O }\n\
             function main(): void { let n = 1; let w = W(O(`v=${n}`)); let move o = w.inner; print(o.s); }",
        ];
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut seen = [false; 6];
        for _ in 0..24 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let index = (state % shapes.len() as u64) as usize;
            seen[index] = true;
            let source = shapes[index];
            let mir = elaborate_text_partial(source);
            assert!(
                verify_with(&mir, &|_| true, &|_, _, _| false).is_empty(),
                "a partial-move CFG failed the verifier:\n{source}"
            );
        }
        assert!(
            seen.iter().all(|s| *s),
            "the pseudo-random walk must exercise every shape"
        );
    }

    #[test]
    fn format_local_is_dropped() {
        let mir =
            elaborate_text("function main(): void { let n = 1; let s = `v=${n}`; print(s); }");
        assert!(mir.bodies.iter().any(has_any_drop), "expected a drop");
        assert!(verify_with(&mir, &|_| true, &|_, _, _| false).is_empty());
    }

    #[test]
    fn returned_owner_disarms_only_its_final_scope_drop() {
        for reinitialize in [false, true] {
            let mut stmts = vec![format_assign()];
            if reinitialize {
                stmts.extend([Stmt::ScopeEnd(0), format_assign()]);
            }
            stmts.push(Stmt::ScopeEnd(0));
            // Another local ends after the returned local, as in a real return.
            stmts.push(Stmt::ScopeEnd(1));
            let mut mir = drop_body(stmts);
            let mut unrelated = mir.bodies[0].locals[0].clone();
            unrelated.id = 1;
            unrelated.name = "unrelated".into();
            mir.bodies[0].locals.push(unrelated);
            mir.bodies[0].blocks[0].term = Terminator::Return(Some(Operand::Copy(0)));
            let liveness = crate::mir_liveness::analyze(&mir);
            elaborate_with(&mut mir, &liveness, &|_| true, &|_, _, _| false, TyId(0));
            let body = &mir.bodies[0];
            let flag = body
                .locals
                .iter()
                .find(|l| l.name.as_ref() == "$df0")
                .unwrap()
                .id;
            let mut live = false;
            let mut drops = Vec::new();
            for stmt in &body.blocks[0].stmts {
                match stmt {
                    Stmt::Assign(id, Rvalue::Use(Operand::Const(hir::Const::Bool(value), _)))
                        if *id == flag =>
                    {
                        live = *value
                    }
                    Stmt::DropIfFlag { local: 0, .. } => drops.push(live),
                    _ => {}
                }
            }
            let expected = if reinitialize {
                vec![false, true, false, false]
            } else {
                vec![false]
            };
            assert_eq!(
                drops, expected,
                "reinitialize={reinitialize}: {:?}",
                body.blocks[0].stmts
            );
        }
    }

    #[test]
    fn moved_closure_is_not_dropped() {
        let mir =
            elaborate_text("function make(): function() -> i32 { return () => { return 1; }; }");
        let body = mir.bodies.first().expect("make body");
        assert!(!has_any_drop(body), "moved closure should not be dropped");
        assert!(verify_with(&mir, &|_| true, &|_, _, _| false).is_empty());
    }

    fn drop_body(stmts: Vec<Stmt>) -> Mir {
        let zero = Span::new(SourceId(0), BytePos(0), BytePos(0));
        let locals = vec![LocalDecl {
            id: 0,
            name: "s".into(),
            ty: TyId(0),
            access: HirAccess::Owned,
            storage: None,
            span: zero,
            align: None,
            parallel: None,
            scope: u32::MAX,
        }];
        Mir {
            bodies: vec![MirBody {
                return_access: None,
                async_task: None,
                read_spans: Default::default(),
                owner: DefId(0),
                key: mir::body_key("test", 0),
                name: "t".to_string(),
                closure: None,
                capture_tys: Vec::new(),
                has_env: false,
                ret: TyId(0),
                arg_count: 0,
                locals,
                access: Vec::new(),
                blocks: vec![BasicBlock {
                    stmts,
                    term: Terminator::Return(None),
                }],
                entry: 0,
            }],
            destructor_glue: HashMap::new(),
            generation: 0,
            instance_names: Default::default(),
        }
    }

    fn format_assign() -> Stmt {
        Stmt::Assign(0, Rvalue::Format(Vec::new(), TyId(0)))
    }

    fn body_with(locals: Vec<LocalDecl>, blocks: Vec<BasicBlock>) -> Mir {
        Mir {
            bodies: vec![MirBody {
                return_access: None,
                async_task: None,
                read_spans: Default::default(),
                owner: DefId(0),
                key: mir::body_key("test", 0),
                name: "t".to_string(),
                closure: None,
                capture_tys: Vec::new(),
                has_env: false,
                ret: TyId(0),
                arg_count: 0,
                locals,
                access: Vec::new(),
                blocks,
                entry: 0,
            }],
            destructor_glue: HashMap::new(),
            generation: 0,
            instance_names: Default::default(),
        }
    }

    fn drop_body_blocks(blocks: Vec<BasicBlock>) -> Mir {
        let zero = Span::new(SourceId(0), BytePos(0), BytePos(0));
        body_with(
            vec![LocalDecl {
                id: 0,
                name: "s".into(),
                ty: TyId(0),
                access: HirAccess::Owned,
                storage: None,
                span: zero,
                align: None,
                parallel: None,
                scope: u32::MAX,
            }],
            blocks,
        )
    }

    fn codes(mir: &Mir) -> Vec<String> {
        verify_with(mir, &|_| true, &|_, _, _| false)
            .into_iter()
            .map(|d| d.code)
            .collect()
    }

    #[test]
    fn verify_rejects_missing_drop() {
        let mir = drop_body(vec![format_assign()]);
        assert!(codes(&mir).contains(&"E0903".to_string()));
    }

    #[test]
    fn verify_accepts_exactly_one_drop() {
        let mir = drop_body(vec![format_assign(), Stmt::Drop(0)]);
        assert!(verify_with(&mir, &|_| true, &|_, _, _| false).is_empty());
    }

    /// Phase 47 rev 68 (H4): a cancellation exit that drops what the iteration owns is accepted;
    /// one that leaves it undropped is E4712, not the ordinary E0903.
    #[test]
    fn a_cancellation_exit_must_clean_up_what_the_iteration_owns() {
        let zero = Span::new(SourceId(0), BytePos(0), BytePos(0));
        let local = |id: LocalId, ty: u32| LocalDecl {
            id,
            name: "l".into(),
            ty: TyId(ty),
            access: HirAccess::Owned,
            storage: None,
            span: zero,
            align: None,
            parallel: None,
            scope: u32::MAX,
        };
        let body = |exit: Vec<Stmt>| {
            body_with(
                vec![local(0, 0), local(1, 1)],
                vec![
                    BasicBlock {
                        stmts: vec![
                            format_assign(),
                            Stmt::Assign(1, Rvalue::CancelPoll { ty: TyId(1) }),
                        ],
                        term: Terminator::Branch {
                            cond: mir::Operand::Copy(1),
                            then_block: 1,
                            else_block: 2,
                        },
                    },
                    BasicBlock {
                        stmts: exit,
                        term: Terminator::Return(None),
                    },
                    BasicBlock {
                        stmts: vec![Stmt::Drop(0)],
                        term: Terminator::Return(None),
                    },
                ],
            )
        };
        let owned_only = |ty: TyId| ty == TyId(0);
        let clean = body(vec![Stmt::Drop(0)]);
        assert!(verify_with(&clean, &owned_only, &|_, _, _| false).is_empty());
        let leaking = body(Vec::new());
        let errors = verify_with(&leaking, &owned_only, &|_, _, _| false);
        assert!(!errors.is_empty());
        assert!(errors.iter().all(|e| e.code == "E4712"), "{errors:?}");
        let twice = body(vec![Stmt::Drop(0), Stmt::Drop(0)]);
        let errors = verify_with(&twice, &owned_only, &|_, _, _| false);
        assert!(
            !errors.is_empty() && errors.iter().all(|e| e.code == "E4712"),
            "{errors:?}"
        );
    }

    #[test]
    fn verify_rejects_double_drop() {
        let mir = drop_body(vec![format_assign(), Stmt::Drop(0), Stmt::Drop(0)]);
        assert!(codes(&mir).contains(&"E0903".to_string()));
    }

    #[test]
    fn verify_rejects_double_drop_across_blocks() {
        let mir = drop_body_blocks(vec![
            BasicBlock {
                stmts: vec![format_assign()],
                term: Terminator::Goto(1),
            },
            BasicBlock {
                stmts: vec![Stmt::Drop(0)],
                term: Terminator::Goto(2),
            },
            BasicBlock {
                stmts: vec![Stmt::Drop(0)],
                term: Terminator::Return(None),
            },
        ]);
        assert!(codes(&mir).contains(&"E0903".to_string()));
    }

    #[test]
    fn verify_rejects_drop_of_uninitialized_across_blocks() {
        let mir = drop_body_blocks(vec![
            BasicBlock {
                stmts: vec![Stmt::Drop(0)],
                term: Terminator::Goto(1),
            },
            BasicBlock {
                stmts: vec![format_assign()],
                term: Terminator::Return(None),
            },
        ]);
        assert!(codes(&mir).contains(&"E0903".to_string()));
    }

    /// CR-mir-04: the delivered pipeline's drops are `DropIfFlag`; the
    /// structural verifier must accept the elaborated bodies, so the two
    /// layers cannot disagree about a valid program.
    #[test]
    fn elaborated_drops_pass_the_structural_verifier() {
        let source =
            "class Box { value: i32 }\nfunction main(): void { let b = Box(1); print(b.value); }";
        let mir = elaborate_text(source);
        for body in &mir.bodies {
            let errors = mir::verify(body);
            assert!(errors.is_empty(), "{:?}", errors);
        }
    }

    #[test]
    fn verify_rejects_non_reverse_scope_drop_order() {
        let zero = Span::new(SourceId(0), BytePos(0), BytePos(0));
        let local = |id: LocalId| LocalDecl {
            id,
            name: "s".into(),
            ty: TyId(0),
            access: HirAccess::Owned,
            storage: None,
            span: zero,
            align: None,
            parallel: None,
            scope: 7,
        };
        let body = |order: [LocalId; 2]| {
            body_with(
                vec![local(0), local(1)],
                vec![BasicBlock {
                    stmts: vec![Stmt::ScopeEnd(order[0]), Stmt::ScopeEnd(order[1])],
                    term: Terminator::Return(None),
                }],
            )
        };
        // Reverse declaration: the later local ends first.
        let ok = body([1, 0]);
        assert!(verify_with(&ok, &|_| false, &|_, _, _| false).is_empty());
        // Same scope, declaration order: rejected as a drop-order error.
        let bad = body([0, 1]);
        let errors = verify_with(&bad, &|_| false, &|_, _, _| false);
        assert!(
            errors
                .iter()
                .any(|d| d.code == "E0903" && d.message.contains("drop order")),
            "{errors:?}"
        );
    }

    #[test]
    fn verify_rejects_drop_of_moved() {
        let mir = drop_body(vec![
            format_assign(),
            Stmt::Assign(0, Rvalue::Use(Operand::Move(0))),
            Stmt::Drop(0),
        ]);
        assert!(codes(&mir).contains(&"E0903".to_string()));
    }

    #[test]
    fn verify_rejects_drop_of_unowned() {
        let mir = drop_body(vec![Stmt::Drop(0)]);
        assert!(codes(&mir).contains(&"E0903".to_string()));
    }

    #[test]
    fn verify_rejects_allocless_drop() {
        let mir = drop_body(vec![
            Stmt::Assign(0, Rvalue::Use(Operand::Const(Const::Int(1), TyId(0)))),
            Stmt::Drop(0),
        ]);
        assert!(codes(&mir).contains(&"E0903".to_string()));
    }

    fn dropped_text(text: &str) -> bool {
        elaborate_text(text).bodies.iter().any(has_any_drop)
    }

    #[test]
    fn literal_string_is_not_dropped() {
        assert!(!dropped_text(
            "function main(): void { let s = \"hi\"; print(s); }"
        ));
    }

    #[test]
    fn aggregate_with_owned_field_is_dropped() {
        assert!(dropped_text(
            "struct B { s: string }\n\
             function main(): void { let n = 1; let b = B(`v=${n}`); print(b.s); }"
        ));
    }

    #[test]
    fn aggregate_with_literal_field_is_not_dropped() {
        assert!(!dropped_text(
            "struct B { s: string }\n\
             function main(): void { let b = B(\"x\"); print(b.s); }"
        ));
    }

    #[test]
    fn tuple_of_literals_is_not_dropped() {
        assert!(!dropped_text(
            "function main(): void { let t = (1, \"hi\", 3); print(t.1); }"
        ));
    }

    #[test]
    fn tuple_with_owned_element_is_dropped() {
        assert!(dropped_text(
            "function main(): void { let n = 1; let t = (1, `z=${n}`, 4); print(t.1); }"
        ));
    }

    #[test]
    fn struct_field_projection_does_not_move() {
        // Reading a field must not consume the aggregate.
        let mir = elaborate_text(
            "struct U { s: string }\n\
             function main(): void { let n = 1; let u = U(`v=${n}`); print(u.s); print(u.s); }",
        );
        assert!(verify_with(&mir, &|_| true, &|_, _, _| false).is_empty());
        assert!(mir.bodies.iter().any(has_any_drop));
    }

    #[test]
    fn optional_with_owned_payload_is_dropped() {
        assert!(dropped_text(
            "struct U { s: string }\n\
             function wrap(n: i32): U? { return U(`v=${n}`); }\n\
             function main(): void { let m = wrap(1); if (let u = m) { print(u.s); } }"
        ));
    }

    #[test]
    fn enum_ctor_with_owned_payload_is_dropped() {
        // G07 rev 11: `Rvalue::EnumCtor` with an owned payload is an
        // obligation (the predicate is `|_| true` here, so this isolates the
        // ownership rule).
        assert!(dropped_text(
            "enum Holder { S(string), N }\n\
             function main(): void { let n = 1; let h = Holder.S(`v=${n}`); print(1); }"
        ));
    }

    #[test]
    fn enum_ctor_with_literal_payload_is_not_dropped() {
        assert!(!dropped_text(
            "enum Holder { S(string), N }\n\
             function main(): void { let h = Holder.S(\"x\"); print(1); }"
        ));
    }

    #[test]
    fn fieldless_enum_ctor_is_not_dropped() {
        assert!(!dropped_text(
            "enum Holder { S(string), N }\n\
             function main(): void { let h = Holder.N; print(1); }"
        ));
    }

    #[test]
    fn struct_with_owned_enum_is_dropped() {
        assert!(dropped_text(
            "enum Holder { S(string), N }\n\
             struct Wrap { h: Holder }\n\
             function main(): void { let n = 1; let w = Wrap(Holder.S(`v=${n}`)); print(1); }"
        ));
    }

    #[test]
    fn slice_with_owned_elements_is_dropped() {
        assert!(dropped_text(
            "function main(): void { let n = 1; let a = [`x=${n}`, `y=${n}`]; print(a[0]); }"
        ));
    }

    #[test]
    fn slice_of_literals_is_not_dropped() {
        assert!(!dropped_text(
            "function main(): void { let a = [\"x\", \"y\"]; print(a[0]); }"
        ));
    }

    #[test]
    fn conditional_move_uses_drop_flag() {
        let mir = elaborate_text(
            "function main(): void {\n\
                 let n = 1;\n\
                 let s = `v=${n}`;\n\
                 if (n > 0) { print(move s); } else { print(s); }\n\
             }",
        );
        let body = mir.bodies.first().expect("body");
        assert!(
            body.locals
                .iter()
                .any(|l| l.name.to_string().starts_with("$df")),
            "expected a drop flag local"
        );
        assert!(
            body.blocks
                .iter()
                .any(|b| b.stmts.iter().any(|s| matches!(s, Stmt::DropIfFlag { .. }))),
            "expected a guarded drop"
        );
        assert!(verify_with(&mir, &|_| true, &|_, _, _| false).is_empty());
    }

    #[test]
    fn partial_field_move_drops_the_moved_value_and_verifies() {
        // Phase 28 I2/I3: the moved value is a fresh obligation (guarded drop)
        // and the aggregate keeps its own guarded drop over the neutralized
        // sub-place, so the verifier is clean (no missing/double whole drop).
        let mir = elaborate_text_partial(
            "struct U { f: function(i32) -> i32, n: i32 }\n\
             function main(): void {\n\
                 let n = 1;\n\
                 let u = U((i: i32) => i + n, 2);\n\
                 let move f = u.f;\n\
                 print(u.n);\n\
                 let keep = f;\n\
             }",
        );
        assert!(verify_with(&mir, &|_| true, &|_, _, _| false).is_empty());
        let body = mir.bodies.first().expect("body");
        let guarded = body
            .blocks
            .iter()
            .flat_map(|b| &b.stmts)
            .filter(|s| matches!(s, Stmt::DropIfFlag { .. }))
            .count();
        assert!(
            guarded >= 2,
            "expected the moved value and the aggregate to be dropped"
        );
    }

    #[test]
    fn moved_literal_field_is_not_a_drop_obligation() {
        // A field moved out of a literal-only aggregate carries no ownership:
        // the source aggregate is not owned (all-or-nothing rule), so the
        // moved field must not be dropped (and a static string is never freed).
        let mir = elaborate_text_partial(
            "struct B { s: string, n: i32 }\n\
             function main(): void {\n\
                 let b = B(\"lit\", 2);\n\
                 let move s = b.s;\n\
                 print(b.n);\n\
                 print(s);\n\
             }",
        );
        assert!(verify_with(&mir, &|_| true, &|_, _, _| false).is_empty());
        let body = mir.bodies.first().expect("body");
        assert!(!has_any_drop(body), "a literal field must not be dropped");
    }

    #[test]
    fn a_component_built_before_a_diverging_one_is_an_obligation() {
        // A54-16 (phase 54 §2.6.2): a constructor consumes its operands only when
        // it is **reached**. `try fail() else return` leaves the function before
        // the struct literal is constructed, so the component that was already
        // built is still owned by its temporary and must be dropped on that path;
        // the `Move` operand clears the flag only when the constructor runs.
        // Before the fix the operand was listed as consumed unconditionally and
        // the value leaked (defect probe `probes/A54-16.tn`: `prints:7`).
        let mir = build(
            "struct H { id: i32 }\n\
             struct P { a: H, b: i32 }\n\
             function fail(): Result<i32, i32> { return Err(7); }\n\
             function build(): Result<i32, i32> {\n\
                 let p: P = P { a: H(1), b: try fail() else return };\n\
                 return Ok(p.b);\n\
             }\n\
             function main(): void { let r = build(); }",
        );
        let body =
            mir.bodies
                .iter()
                .find(|body| {
                    body.blocks.iter().flat_map(|block| &block.stmts).any(|stmt| {
                    matches!(
                        stmt,
                        Stmt::Assign(_, mir::Rvalue::StructCtor { args, .. }) if args.len() == 1
                    )
                })
                })
                .expect("the body that constructs the component");
        let component = body
            .blocks
            .iter()
            .flat_map(|block| &block.stmts)
            .find_map(|stmt| match stmt {
                Stmt::Assign(local, mir::Rvalue::StructCtor { args, .. }) if args.len() == 1 => {
                    Some(*local)
                }
                _ => None,
            })
            .expect("the component temporary");
        let obligations = obligations(body, &|_| true, &|_, _, _| false);
        assert!(
            obligations.contains(&component),
            "a component constructed before a diverging field is an obligation"
        );
        // The elaborated program still drops every value exactly once on both
        // paths: the completing path clears the component's flag at the
        // constructor, the exiting path drops it.
        let mut mir = mir;
        let liveness = crate::mir_liveness::analyze(&mir);
        elaborate_with(&mut mir, &liveness, &|_| true, &|_, _, _| false, TyId(0));
        assert!(verify_with(&mir, &|_| true, &|_, _, _| false).is_empty());
    }

    #[test]
    fn partial_field_move_cfg_join_verifies() {
        // §5.8: a field moved on one branch only forms a `MaybeMoved`
        // sub-place at the join; reading a sibling field stays legal and the
        // drop obligations remain exactly-once on every path.
        let mir = elaborate_text_partial(
            "struct U { s: string, n: i32 }\n\
             function main(): void {\n\
                 let n = 1;\n\
                 let u = U(`v=${n}`, 2);\n\
                 if (n > 0) {\n\
                     let move s = u.s;\n\
                     print(s);\n\
                 }\n\
                 print(u.n);\n\
             }",
        );
        assert!(verify_with(&mir, &|_| true, &|_, _, _| false).is_empty());
    }

    #[test]
    fn pattern_payload_move_drops_the_moved_value_and_verifies() {
        // Phase 28 I7: the moved payload binding is a fresh obligation dropped
        // by the flag machinery, and the aggregate keeps its own guarded drop
        // over the neutralized payload, so the verifier is clean (no
        // missing/double whole drop).
        let mir = elaborate_text_partial(
            "enum Token { Word(function(i32) -> i32), Number(i32) }\n\
             function main(): void {\n\
                 let n = 1;\n\
                 let t = Token.Word((i: i32) => i + n);\n\
                 match (t) {\n\
                     .Word(move f) => { let keep = f; },\n\
                     .Number(k) => { print(k); },\n\
                 }\n\
             }",
        );
        assert!(verify_with(&mir, &|_| true, &|_, _, _| false).is_empty());
        let body = mir.bodies.first().expect("body");
        let guarded = body
            .blocks
            .iter()
            .flat_map(|b| &b.stmts)
            .filter(|s| matches!(s, Stmt::DropIfFlag { .. }))
            .count();
        assert!(
            guarded >= 2,
            "expected the moved payload and the aggregate to be dropped"
        );
    }
}
