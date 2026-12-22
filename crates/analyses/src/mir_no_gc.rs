//! Phase 20 §13 item 4 (rev 9): the no-GC allocation checks and level-1 release.
//!
//! The mode promises that nothing is left to a collector. Storage decisions
//! reject `Heap + Traced` (E2004) and accept `Heap + Owned` (the owner releases
//! the block at its drop point, including the frame-bound promotion). This pass
//! covers the allocating constructs whose value has no owner in the type:
//! a template string or concatenation, `string.clone`, a `Slice`-typed
//! constructor, the box of `unknown`, and an explicit `GcAllocator` value. The
//! owned `[T]` of Phase 54 rev 17 is **not** a candidate: it owns its block and
//! its drop releases it (design §8, level 2).
//!
//! Level 1 (rev 9) releases a fresh-buffer **temporary** whose whole value is
//! consumed inside the statement that creates it by a non-retaining read
//! (`print`/`println`, `len`, indexing or comparison). The release is a
//! `Stmt::Drop` inserted after the last use, so codegen reuses the existing
//! drop glue (`tn_dealloc`; a slice drops its elements first). Any transfer of
//! the whole value - a binding, a field or aggregate constructor, a call
//! argument, a `return`, a global, or a loop operand - keeps the temporary as
//! **E2005**: `string` and `Slice` are copyable handles, so escaping the
//! statement would leave a dangling alias. The escape fixtures are the
//! soundness test of that boundary.
//!
//! The pass runs over the lowered MIR, so it follows what the program does
//! after monomorphization rather than what a source-level analysis reports. It
//! runs after drop elaboration and the drop verifier: the inserted `Drop` is
//! the release the mode owns, and it replaces the temp's scope-end drop when
//! the drop elaboration had already scheduled one (a slice temporary).

use std::collections::{HashMap, HashSet};

use mir::{LocalId, Operand, Rvalue, Stmt, Terminator};
use ty::TyKind;

use crate::mir_storage::StorageEntry;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FreshKind {
    Format,
    StringClone,
    Slice,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UseKind {
    /// The assignment that defines (or redefines) the temporary.
    Def,
    /// A non-retaining read: `print`/`println`, `len`, indexing or comparison.
    Read,
    /// Any other use: a copy/move into an owner, a field or aggregate store, a
    /// call argument, a return, a branch, ...
    Escape,
}

/// Checks one compilation and inserts the level-1 releases. `no_gc` answers
/// whether a source file is compiled under the mode (Phase 20 §13 item 1: a
/// source that belongs to no package is not diagnosed in itself).
pub fn check(
    mir: &mut mir::Mir,
    defs: &resolve::DefTable,
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    sm: &span::SourceMap,
    no_gc: &dyn Fn(span::SourceId) -> bool,
) -> Vec<diag::Diagnostic> {
    mir.touch();
    let mut out = Vec::new();
    // Phase 20 rev 12: owner-backed view arguments need a non-retention proof;
    // a returned loan is checked by the access analysis.
    out.extend(view_argument_errors(mir, defs, cx, tables, no_gc));
    // Per body: the release points to insert after the rewrite, keyed by the
    // body index and grouped by block.
    let mut releases: Vec<(usize, usize, usize, LocalId)> = Vec::new();

    for (body_index, body) in mir.bodies.iter().enumerate() {
        diag::cancel::checkpoint();
        // The fresh-buffer assignments, in statement order. A local assigned
        // twice is not a single fresh value and is rejected below.
        let mut fresh: Vec<(LocalId, usize, usize, FreshKind)> = Vec::new();
        for (b, block) in body.blocks.iter().enumerate() {
            diag::cancel::checkpoint();
            for (s, stmt) in block.stmts.iter().enumerate() {
                diag::cancel::checkpoint();
                if let Stmt::Assign(dest, rvalue) = stmt {
                    if let Some(kind) = fresh_kind(cx, rvalue) {
                        fresh.push((*dest, b, s, kind));
                    }
                }
            }
        }
        if fresh.is_empty() {
            continue;
        }
        let mut counts: HashMap<LocalId, usize> = HashMap::new();
        for (local, _, _, _) in &fresh {
            *counts.entry(*local).or_default() += 1;
        }

        for (local, def_block, def_index, kind) in fresh {
            let span = body
                .locals
                .get(local as usize)
                .map(|local| local.span)
                .unwrap_or_else(unknown_span);
            if !no_gc(span.src) {
                continue;
            }
            // Only a compiler temporary is a *temporary*. A value written
            // straight into a user binding is the binding's value, not a
            // statement temporary.
            let is_temp = body
                .locals
                .get(local as usize)
                .is_some_and(|local| local.name.starts_with('$'));
            let mut illegal = !is_temp || counts.get(&local).copied().unwrap_or(1) > 1;
            let mut last = def_index;
            for (b, block) in body.blocks.iter().enumerate() {
                diag::cancel::checkpoint();
                for (s, stmt) in block.stmts.iter().enumerate() {
                    diag::cancel::checkpoint();
                    let Some(use_kind) = classify_use(stmt, local) else {
                        continue;
                    };
                    match use_kind {
                        UseKind::Def => {}
                        UseKind::Read => {
                            if b != def_block || s < def_index {
                                illegal = true;
                            } else {
                                last = last.max(s);
                            }
                        }
                        UseKind::Escape => illegal = true,
                    }
                }
                if terminator_uses(&block.term, local) {
                    illegal = true;
                }
            }
            if illegal {
                out.push(escape_error(span, kind));
            } else {
                releases.push((body_index, def_block, last, local));
            }
        }
    }

    // A program with a rejected temporary is not rewritten: the diagnostics
    // are the result and codegen never runs.
    if out.is_empty() {
        // Group the releases per body and block, then rewrite each block once:
        // remove the temp's existing drop (a slice temporary may have a scope-end
        // `Drop` from the drop elaboration) and insert the release after the last
        // use. `Stmt::Drop` reuses the backend's drop glue, which frees the string
        // buffer or drops a slice's elements and frees its block.
        let mut by_body: HashMap<usize, Vec<(usize, usize, LocalId)>> = HashMap::new();
        for (body_index, block, after, local) in releases {
            by_body
                .entry(body_index)
                .or_default()
                .push((block, after, local));
        }
        for (body_index, mut points) in by_body {
            let body = &mut mir.bodies[body_index];
            points.sort_by_key(|(block, after, local)| (*block, *after, *local));
            let released: HashSet<LocalId> = points.iter().map(|(_, _, local)| *local).collect();
            let mut after_map: HashMap<(usize, usize), Vec<LocalId>> = HashMap::new();
            for (block, after, local) in &points {
                after_map.entry((*block, *after)).or_default().push(*local);
            }
            for (b, block) in body.blocks.iter_mut().enumerate() {
                diag::cancel::checkpoint();
                let old = std::mem::take(&mut block.stmts);
                let mut new = Vec::with_capacity(old.len() + points.len());
                for (s, stmt) in old.into_iter().enumerate() {
                    if is_release_of(&stmt, &released) {
                        continue;
                    }
                    new.push(stmt);
                    if let Some(locals) = after_map.get(&(b, s)) {
                        for local in locals {
                            new.push(Stmt::Drop(*local));
                        }
                    }
                }
                block.stmts = new;
            }
        }
    }

    // The `unknown` box and an explicit `GcAllocator` are not buffer
    // temporaries: they keep their E2004/E2005 diagnostics.
    for body in &mir.bodies {
        diag::cancel::checkpoint();
        for block in &body.blocks {
            diag::cancel::checkpoint();
            for stmt in &block.stmts {
                diag::cancel::checkpoint();
                let Stmt::Assign(dest, rvalue) = stmt else {
                    continue;
                };
                let span = body
                    .locals
                    .get(*dest as usize)
                    .map(|local| local.span)
                    .unwrap_or_else(unknown_span);
                if !no_gc(span.src) {
                    continue;
                }
                match rvalue {
                    Rvalue::UnknownCtor { .. } => out.push(
                        diag::Diagnostic::error(
                            "E2004",
                            "boxing into `unknown` needs collector-managed storage",
                        )
                        .with_primary(span, "this conversion allocates an `unknown` box")
                        .with_note(diag::Diagnostic::note(
                            "the no-GC mode has no collector; use a concrete type, a \
                         `struct` with value semantics, or a borrowed `read`/`write` value",
                        )),
                    ),
                    Rvalue::StructCtor { def, .. }
                        if is_stdlib_def(defs, sm, *def, "GcAllocator") =>
                    {
                        out.push(e2005(
                            span,
                            "`GcAllocator` allocates from the collector",
                            "the no-GC mode has no collector; use `SystemAllocator` or a \
                             `with_allocator` form (Phase 20 §13 item 4)",
                        ));
                    }
                    Rvalue::Call {
                        def: _,
                        args,
                        span: call_span,
                        ..
                    } if no_gc(call_span.src)
                        && receiver_is_gc_allocator(body, cx, defs, sm, args) =>
                    {
                        out.push(e2005(
                            *call_span,
                            "a `GcAllocator` method allocates from the collector",
                            "the no-GC mode has no collector; use `SystemAllocator` or a \
                             `with_allocator` form (Phase 20 §13 item 4)",
                        ));
                    }
                    _ => {}
                }
            }
        }
    }
    out
}

/// The fresh-buffer shapes of Phase 20 §13 item 4. `ArrayCtor`/`ArrayRepeat`
/// build a buffer only when the value type is a slice (a fixed array stays a
/// value).
fn fresh_kind(cx: &ty::TyCtx, rvalue: &Rvalue) -> Option<FreshKind> {
    match rvalue {
        Rvalue::Format(..) => Some(FreshKind::Format),
        Rvalue::StringClone(_) => Some(FreshKind::StringClone),
        // Phase 54 rev 17 (54-B1): an array literal produces the **owned**
        // `[T]`, whose drop releases the block, so it is not a level-1
        // temporary. The scan keeps the view case (a `Slice`-typed constructor
        // is not produced by a literal today) and the element case below (a
        // `Format` element stays an escape).
        Rvalue::ArrayCtor { ty, .. } | Rvalue::ArrayRepeat { ty, .. }
            if matches!(cx.kind(cx.resolve(*ty)), ty::TyKind::Slice(_)) =>
        {
            Some(FreshKind::Slice)
        }
        _ => None,
    }
}

/// Classifies one statement's use of `local`. A definition (`Assign(dest, _)`
/// with `dest == local`) is not a use; the read shapes are the only uses that
/// keep the value inside the statement.
fn classify_use(stmt: &Stmt, local: LocalId) -> Option<UseKind> {
    match stmt {
        Stmt::Assign(dest, _) if *dest == local => Some(UseKind::Def),
        Stmt::Assign(_, rvalue) if is_read_rvalue(rvalue, local) => Some(UseKind::Read),
        _ if mir::stmt_operands(stmt)
            .iter()
            .any(|operand| operand_is(operand, local)) =>
        {
            Some(UseKind::Escape)
        }
        _ => None,
    }
}

/// A non-retaining read of the temporary: printing it, taking its length,
/// indexing it, or comparing it. The value is not copied out of the statement.
fn is_read_rvalue(rvalue: &Rvalue, local: LocalId) -> bool {
    match rvalue {
        Rvalue::Print(operand) | Rvalue::Println(operand) | Rvalue::Len(operand, _) => {
            operand_is(operand, local)
        }
        Rvalue::Index(base, index, _) => operand_is(base, local) && !operand_is(index, local),
        // A slice's `len` is the length half of the `{ ptr, len }` view
        // (`TupleField(_, 1)`); the pointer half (field 0) stays an escape.
        Rvalue::TupleField { value, index, .. } if *index == 1 => operand_is(value, local),
        Rvalue::Binary(_, lhs, rhs) => operand_is(lhs, local) || operand_is(rhs, local),
        _ => false,
    }
}

fn operand_is(operand: &Operand, local: LocalId) -> bool {
    matches!(operand, Operand::Copy(l) | Operand::Move(l) if *l == local)
}

/// A return or branch operand always escapes the statement. Everything else is
/// covered by [`classify_use`]; a `Goto`/`Unreachable` has no operand.
fn terminator_uses(term: &Terminator, local: LocalId) -> bool {
    match term {
        Terminator::Branch { cond, .. } => operand_is(cond, local),
        Terminator::Return(Some(operand)) => operand_is(operand, local),
        _ => false,
    }
}

fn is_release_of(stmt: &Stmt, released: &HashSet<LocalId>) -> bool {
    match stmt {
        Stmt::Drop(local) | Stmt::DropOld(local) => released.contains(local),
        Stmt::DropIfFlag { local, .. } => released.contains(local),
        _ => false,
    }
}

/// Emits **E2004** for a traced storage decision. A `Heap + Owned` value is
/// accepted: its owner releases the block at its drop point (the backend's
/// `tn_dealloc` pairing), including the P15.5.1b frame-bound promotion.
pub fn storage_policy(
    entries: &[StorageEntry],
    no_gc: &dyn Fn(span::SourceId) -> bool,
    out: &mut Vec<diag::Diagnostic>,
) {
    for entry in entries {
        if !no_gc(entry.span.src) {
            continue;
        }
        if entry.lifetime == crate::mir_storage::Lifetime::Traced {
            out.push(
                diag::Diagnostic::error(
                    "E2004",
                    format!("`{}` needs collector-managed storage", entry.name),
                )
                .with_primary(entry.span, "this value is selected as Heap + Traced")
                .with_note(diag::Diagnostic::note(
                    "the no-GC mode has no collector; use a `struct` with value semantics, \
                     `UniquePtr<T>`/`Rc<T>`, or a borrowed `read`/`write` value \
                     (Phase 20 §13 item 3)",
                )),
            );
        }
    }
}

fn escape_error(span: span::Span, kind: FreshKind) -> diag::Diagnostic {
    let (message, note) = match kind {
        FreshKind::Format => (
            "a template string or string concatenation allocates",
            "level 1 releases a template temporary only when it is consumed in the \
             statement that creates it; bind the text into an owned `String` (or pass \
             the parts to `print` separately) if it must outlive the statement",
        ),
        FreshKind::StringClone => (
            "`string.clone` allocates a new buffer",
            "level 1 releases a clone only when it is consumed in the statement that \
             creates it; copy the bytes into an owned `String` with an explicit \
             allocator if it must outlive the statement",
        ),
        FreshKind::Slice => (
            "an array literal that builds a slice allocates",
            "level 1 releases a slice literal only when it is consumed in the statement \
             that creates it; fill an `Array` with an explicit allocator if it must \
             outlive the statement",
        ),
    };
    e2005(span, message, note)
}

fn e2005(
    span: span::Span,
    message: impl Into<String>,
    note: impl Into<String>,
) -> diag::Diagnostic {
    diag::Diagnostic::error("E2005", message)
        .with_primary(span, "this allocation has no deterministic owner")
        .with_note(diag::Diagnostic::note(note))
}

/// Phase 20 rev 12: refuse unknown or retaining view calls. A known callee
/// may return a loan; the access analysis keeps its source alive at the caller.
/// An owned `[T]` passed by value is an owner, not a view transfer.
fn view_argument_errors(
    mir: &mir::Mir,
    defs: &resolve::DefTable,
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    no_gc: &dyn Fn(span::SourceId) -> bool,
) -> Vec<diag::Diagnostic> {
    let mut out = Vec::new();
    if !mir
        .bodies
        .iter()
        .any(|b| defs.try_get(b.owner).is_some_and(|d| no_gc(d.span.src)))
    {
        return out;
    }
    let retention = crate::queries::retention_params(mir, cx, tables);
    for body in &mir.bodies {
        diag::cancel::checkpoint();
        // Only a body defined in no-GC user code is checked: a library body's
        // own internal calls are not user transfers, even when a lowered call
        // carries a dummy span.
        let owner_span = defs.try_get(body.owner).map(|def| def.span);
        if !owner_span.is_some_and(|span| span.lo < span.hi && no_gc(span.src)) {
            continue;
        }
        let is_view = |op: &Operand| -> Option<span::Span> {
            let local = match op {
                Operand::Copy(local) | Operand::Move(local) => *local,
                Operand::Const(_, _) => return None,
            };
            let decl = body.locals.get(local as usize)?;
            if !matches!(cx.kind(cx.resolve(decl.ty)), TyKind::Slice(_)) {
                return None;
            }
            Some(decl.span)
        };
        for block in &body.blocks {
            diag::cancel::checkpoint();
            for stmt in &block.stmts {
                diag::cancel::checkpoint();
                let Stmt::Assign(_, rvalue) = stmt else {
                    continue;
                };
                let (args, call_span): (&[Operand], Option<span::Span>) = match rvalue {
                    Rvalue::Call { args, span, .. } => (args, Some(*span)),
                    Rvalue::CallClosure { args, .. }
                    | Rvalue::VirtualCall { args, .. }
                    | Rvalue::InterfaceCall { args, .. } => (args, None),
                    _ => continue,
                };
                for (index, arg) in args.iter().enumerate() {
                    if !retention.may_retain(body, rvalue, index) {
                        continue;
                    }
                    let Some(arg_span) = is_view(arg) else {
                        continue;
                    };
                    // The diagnostic belongs to the call site: a library body's
                    // internal call is not no-GC user code, even when its argument
                    // temporary has a dummy span.
                    let span = call_span.unwrap_or(arg_span);
                    if !no_gc(span.src) {
                        continue;
                    }
                    out.push(e2005(
                        span,
                        "a `Slice<T>` view is transferred as a call argument",
                        "no-GC view arguments require every resolved target to be non-retaining; \
                         unknown targets or storage beyond the call remain rejected, while returned \
                         loans stay tied to their source (Phase 20 rev 12; Phase 54 rev 18)",
                    ));
                }
            }
        }
    }
    out
}

fn is_stdlib_def(
    defs: &resolve::DefTable,
    sm: &span::SourceMap,
    def: resolve::DefId,
    name: &str,
) -> bool {
    let Some(def) = defs.try_get(def) else {
        return false;
    };
    if def.name.as_ref() != name {
        return false;
    }
    // The library's type, not a user type that happens to share the name.
    sm.try_file(def.span.src)
        .is_some_and(|file| file.name().starts_with("<stdlib:"))
}

/// The first argument of a `GcAllocator` method call is the receiver; its type
/// is the allocator struct.
fn receiver_is_gc_allocator(
    body: &mir::MirBody,
    cx: &ty::TyCtx,
    defs: &resolve::DefTable,
    sm: &span::SourceMap,
    args: &[Operand],
) -> bool {
    let Some(receiver) = args.first() else {
        return false;
    };
    let ty = match receiver {
        Operand::Copy(local) | Operand::Move(local) => {
            let Some(local) = body.locals.get(*local as usize) else {
                return false;
            };
            local.ty
        }
        Operand::Const(_, ty) => *ty,
    };
    match cx.kind(cx.resolve(ty)) {
        TyKind::Struct(def, _) => is_stdlib_def(defs, sm, *def, "GcAllocator"),
        _ => false,
    }
}

fn unknown_span() -> span::Span {
    span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0))
}
