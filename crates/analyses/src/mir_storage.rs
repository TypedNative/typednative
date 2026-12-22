//! Storage Analysis over MIR (Phases 15, 19).
//!
//! Classifies each local as `Stack + Local` (frame-bounded), `Heap + Owned`
//! (deterministic single owner), or `Heap + Traced` (managed/GC). Values that
//! escape through a closure cannot be proven deterministic, so the compiler
//! falls back to traced storage and explains the choice (Phase 19). A
//! GC-managed handle (a `class`/`interface` value, or an aggregate that
//! transitively contains one) is traced too, including an allocation site with
//! no binding of its own (e.g. `return Counter(1)`) or one bound only to a
//! `read`/`write` borrow (`let read c = Counter(1)`). In `--strict-memory` mode
//! those implicit fallbacks become errors (Phase 20).

use std::collections::{HashMap, HashSet};

use ast::StorageIntent;
use hir::HirAccess;
use mir::{LocalId, Mir, Operand, Rvalue, Stmt, StorageCandidate, StorageKind};
use ty::{requires_traced_storage, CheckResult, TyId, TyKind};

use crate::mir_escape::{escape_reason, EscapeInfo, EscapeKind};

mod array_copy;
pub mod construction;
mod owner_return;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Location {
    Stack,
    Heap,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lifetime {
    Local,
    Owned,
    Traced,
}

#[derive(Clone, Debug)]
pub struct StorageEntry {
    /// The body this decision belongs to, by its stable MIR [`mir::BodyKey`]
    /// (CR-analyses-07). A position would silently misattribute after any
    /// reordering of `Mir::bodies`.
    pub function: mir::BodyKey,
    pub local: LocalId,
    pub name: String,
    pub ty: TyId,
    pub access: HirAccess,
    pub location: Location,
    pub lifetime: Lifetime,
    pub reason: String,
    pub escaping: bool,
    /// Source span of the binding, for boundary diagnostics (E1501).
    pub span: span::Span,
    /// True when the compiler selected traced storage implicitly (GC fallback)
    /// rather than by an explicit `managed` intent.
    pub fallback: bool,
    /// True when the binding carries an explicit `managed` intent (Phase 20
    /// rev 3, P20.5.1c). Every explicit `managed` is legal and selects
    /// `Heap + Traced`, so it is reported with the N2003 note.
    pub explicit: bool,
}

/// Locals whose value is *stored into* an owning local: the source of a direct
/// assignment or aggregate construction, or the value of a field store. Used to
/// deduplicate an allocation site (a compiler temporary) against the named
/// binding that receives it (Phase 19 §6.1: one note per binding).
///
/// A call argument is deliberately *not* a store: the callee borrows or
/// consumes the value, so the temporary is the only place the obligation is
/// visible (e.g. `use(Counter(1))`).
///
/// Only a binding that *owns* the value (`owner`/`move`) carries the storage
/// obligation; a `read`/`write` borrow does not (Phase 27 §5.4). A value that
/// is only ever bound to a borrow (`let read c = Counter(1)`) therefore stays
/// at the allocation site, which is the only place the obligation is visible —
/// the same reasoning as a call argument. Deduplicating it against the borrow
/// would drop the obligation silently (A19-01).
fn consumed_locals(body: &mir::MirBody) -> HashSet<LocalId> {
    let owns: HashMap<LocalId, bool> = body
        .locals
        .iter()
        .map(|l| (l.id, matches!(l.access, HirAccess::Owned | HirAccess::Move)))
        .collect();
    fn note(
        consumed: &mut HashSet<LocalId>,
        owns: &HashMap<LocalId, bool>,
        dest: LocalId,
        operands: &[&Operand],
    ) {
        if !owns.get(&dest).copied().unwrap_or(false) {
            return;
        }
        for operand in operands {
            if let Operand::Copy(src) | Operand::Move(src) = operand {
                if *src != dest {
                    consumed.insert(*src);
                }
            }
        }
    }

    let mut consumed = HashSet::new();
    for block in &body.blocks {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            match stmt {
                Stmt::Assign(dest, Rvalue::Use(op)) => note(&mut consumed, &owns, *dest, &[op]),
                Stmt::Assign(dest, Rvalue::StructCtor { args, .. })
                | Stmt::Assign(dest, Rvalue::TupleCtor { elems: args, .. })
                | Stmt::Assign(dest, Rvalue::ArrayCtor { elems: args, .. })
                | Stmt::Assign(dest, Rvalue::EnumCtor { args, .. }) => {
                    let refs: Vec<&Operand> = args.iter().collect();
                    note(&mut consumed, &owns, *dest, &refs);
                }
                Stmt::Assign(
                    dest,
                    Rvalue::MaybeCtor {
                        value: Some(value), ..
                    },
                )
                | Stmt::Assign(dest, Rvalue::ResultCtor { value, .. })
                | Stmt::Assign(dest, Rvalue::InterfaceCtor { value, .. }) => {
                    note(&mut consumed, &owns, *dest, &[value]);
                }
                Stmt::StoreField { base, value, .. }
                | Stmt::StoreTupleField { base, value, .. } => {
                    note(&mut consumed, &owns, *base, &[value]);
                }
                _ => {}
            }
        }
    }
    consumed
}

/// Locals defined by an object construction (`StructCtor`): the MIR form of
/// `Class(...)` (and of a struct aggregate). A traced local in this set that is
/// not consumed by another binding is the allocation site of a GC-managed object
/// with no owner to carry the obligation — `return Counter(1)` or
/// `use(Counter(1))` — and is reported under `--strict-memory`.
fn constructed_locals(body: &mir::MirBody) -> HashSet<LocalId> {
    let mut constructed = HashSet::new();
    for block in &body.blocks {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            if let Stmt::Assign(dest, Rvalue::StructCtor { .. }) = stmt {
                constructed.insert(*dest);
            }
        }
    }
    constructed
}

/// Maps an allocation-site temporary to the named binding that receives it.
/// The storage obligation stays on the temporary when the binding is only a
/// `read`/`write` borrow (A19-01), but the *diagnostic* should still name the
/// user-visible local, not `$t` (A20-04).
fn allocation_consumers(body: &mir::MirBody) -> HashMap<LocalId, LocalId> {
    let named: HashMap<LocalId, bool> = body
        .locals
        .iter()
        .map(|local| (local.id, !local.name.starts_with('$')))
        .collect();
    let mut consumers = HashMap::new();
    for block in &body.blocks {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            if let Stmt::Assign(dest, Rvalue::Use(Operand::Copy(src) | Operand::Move(src))) = stmt {
                if named.get(dest).copied().unwrap_or(false)
                    && !named.get(src).copied().unwrap_or(false)
                {
                    consumers.insert(*src, *dest);
                }
            }
        }
    }
    consumers
}

/// Computes storage decisions for every user local.
pub fn analyze(mir: &Mir, escape: &EscapeInfo, check: &CheckResult) -> Vec<StorageEntry> {
    analyze_inner(mir, escape, check, None)
}

/// Source-aware bounded owner placement; unknown source provenance stays conservative.
pub fn analyze_with_sources(
    mir: &Mir,
    escape: &EscapeInfo,
    check: &CheckResult,
    defs: &resolve::DefTable,
    sources: &span::SourceMap,
) -> Vec<StorageEntry> {
    analyze_inner(
        mir,
        escape,
        check,
        Some(&owner_return::Context { defs, sources }),
    )
}

fn analyze_inner(
    mir: &Mir,
    escape: &EscapeInfo,
    check: &CheckResult,
    owners: Option<&owner_return::Context<'_>>,
) -> Vec<StorageEntry> {
    let mut entries = Vec::new();
    let native_calls = array_copy::NativeCalls::analyze(mir, check);
    for body in mir.bodies.iter() {
        diag::cancel::checkpoint();
        let escapes: HashMap<LocalId, HashSet<EscapeKind>> =
            escape.escapes.get(&body.key).cloned().unwrap_or_default();
        // An address into another place never owns the pointed-to block.
        // Promoting the address slot would overwrite an allocation on bind
        // and free the referent a second time when the view leaves scope.
        let place_refs: HashSet<LocalId> = body
            .blocks
            .iter()
            .flat_map(|block| &block.stmts)
            .filter_map(|stmt| match stmt {
                Stmt::Assign(
                    id,
                    Rvalue::Payload { by_ref: true, .. }
                    | Rvalue::AccessRef { by_ref: true, .. }
                    | Rvalue::AccessIndexRef { .. }
                    | Rvalue::PlaceFromPtr { .. }
                    | Rvalue::EnvAddr { .. }
                    | Rvalue::GlobalAddr { .. },
                ) => Some(*id),
                _ => None,
            })
            .collect();
        let consumed = consumed_locals(body);
        let constructed = constructed_locals(body);
        let consumers = allocation_consumers(body);
        let array_return_body = array_copy::eligible_body(body, check, &native_calls);
        let owner_return_body = owners.is_some_and(|o| o.eligible_body(mir, body, check));
        for local in &body.locals {
            diag::cancel::checkpoint();
            let is_closure = matches!(
                check.cx.kind(check.cx.resolve(local.ty)),
                TyKind::Func(sig) if sig.abi == ty::FunctionAbi::Internal
            );
            let traced_ty = requires_traced_storage(check, local.ty);
            // A15-03 / P15.5.1b: a local above the frame bound is a stack
            // hazard, including a compiler temporary (a constructor or move
            // temp of a large value), so it must not be skipped below.
            let frame_limit = 64 * 1024;
            let (static_size, _) = ty::layout::size_align(&check.tables, &check.cx, local.ty);
            let oversized = static_size > frame_limit;
            // Skip compiler temporaries, except closures (whose storage the
            // user-visible behavior depends on) and traced allocation sites. A
            // traced temporary that is merely the initializer of another local
            // is skipped: that binding carries the obligation. One that
            // constructs an object and is returned or passed straight to a call
            // (e.g. `return Counter(1)` or `use(Counter(1))`) has no other
            // binding, so it is the allocation site that must be reported.
            let allocation_site =
                traced_ty && constructed.contains(&local.id) && !consumed.contains(&local.id);
            if local.name.starts_with("$") && !is_closure && !allocation_site && !oversized {
                continue;
            }
            let escape_kinds = escapes.get(&local.id);
            let escaping = escape_kinds.is_some();
            let explicit = matches!(local.storage, Some(StorageIntent::Managed));

            // Phase 27 rev 5 (G08): the initial class/interface runtime
            // allocates class objects with tracing GC (`tn_gc_alloc_desc`) and
            // emits no deterministic drop for a handle (`needs_drop` is false
            // for `class`/`interface`). A handle that carries a storage
            // obligation (an `owner`/`move` binding, including an aggregate
            // that transitively contains a handle) therefore requires managed
            // storage: `Heap + Traced` with the implicit-fallback flag, so
            // default mode notes it (P1900) and `--strict-memory` reports
            // E2001. Borrowed `read`/`write` handles do not own the object and
            // keep their frame-bounded decision; the allocation site carries
            // the obligation. A traced allocation site with no other binding
            // (e.g. `return Counter(1)` or `use(Counter(1))`) is itself kept
            // above, so the obligation is never dropped silently.
            //
            // SPEC-GAP: this carve-out precedes phase-15 §5.1's frozen
            // `Stack + Local` step; see the phase-27 rev-5 CHANGELOG entry /
            // G08 delivery report (`spec_gaps_found`). Phase 15 itself is
            // unchanged.
            let handle_owner =
                traced_ty && matches!(local.access, HirAccess::Owned | HirAccess::Move);
            // A15-03 / P15.5.1b: a large owning local is a frame hazard. The
            // static size is known here, so it moves to the heap instead of
            // becoming an oversized stack slot.
            let owns = matches!(local.access, HirAccess::Owned | HirAccess::Move);
            // A plain `Copy` value (Phase 15 §5.1a: a scalar, a `string`, or an
            // aggregate of those) has no owned storage to promote, so copying it
            // out of the frame is enough. An escaping closure owns its captured local
            // (P14.5.1h), so a captured scalar keeps the owned decision.
            let captured = escape_kinds.is_some_and(|kinds| kinds.contains(&EscapeKind::Closure));
            let scalar_copy = is_plain_copy(check, local.ty, false);
            let array_copy = array_return_body
                && owns
                && array_copy::eligible_type(check, local.ty)
                && escape_kinds.is_none_or(|kinds| {
                    kinds
                        .iter()
                        .all(|kind| matches!(kind, EscapeKind::Return | EscapeKind::HeapStore))
                });

            let owner_return = owner_return_body
                && owns
                && (local.id as usize) >= body.arg_count
                && owners.is_some_and(|o| o.eligible_type(check, local.ty))
                && escape_kinds.is_none_or(|kinds| {
                    kinds
                        .iter()
                        .all(|k| matches!(k, EscapeKind::Return | EscapeKind::HeapStore))
                });
            let (location, lifetime, reason, fallback) = if place_refs.contains(&local.id) {
                (
                    Location::Stack,
                    Lifetime::Local,
                    "borrowed place address".to_string(),
                    false,
                )
            } else if explicit {
                (
                    Location::Heap,
                    Lifetime::Traced,
                    "explicit `managed` storage: Heap + Traced".to_string(),
                    false,
                )
            } else if handle_owner {
                (
                    Location::Heap,
                    Lifetime::Traced,
                    "class/interface handle requires managed storage (GC-managed object)"
                        .to_string(),
                    true,
                )
            } else if static_size > frame_limit && (owns || local.name.starts_with('$')) {
                // A15-03: an owning local above the frame bound, and the
                // lowering's own oversized temporary (a large repeat/literal
                // staging slot), go to the heap instead of a giant stack slot.
                (
                    Location::Heap,
                    Lifetime::Owned,
                    format!("frame bound: static size {static_size} bytes exceeds 64 KiB"),
                    false,
                )
            } else if scalar_copy && !captured {
                // P15.5.1c / §5.1a: a plain `Copy` value has no owned storage to
                // promote; copying it out of the frame is enough.
                (
                    Location::Stack,
                    Lifetime::Local,
                    "frame-bounded (Copy value)".to_string(),
                    false,
                )
            } else if array_copy && !captured {
                (
                    Location::Stack,
                    Lifetime::Local,
                    "frame-bounded (fixed-array Copy value)".to_string(),
                    false,
                )
            } else if owner_return && !captured {
                (
                    Location::Stack,
                    Lifetime::Local,
                    "frame-bounded (owned value return)".to_string(),
                    false,
                )
            } else if !escaping {
                (
                    Location::Stack,
                    Lifetime::Local,
                    "frame-bounded".to_string(),
                    false,
                )
            } else if is_closure {
                (
                    Location::Heap,
                    Lifetime::Traced,
                    "escaping closure requires managed storage".to_string(),
                    true,
                )
            } else {
                let reason = escape_kinds
                    .map(escape_reason)
                    .unwrap_or_else(|| "escapes its frame".to_string());
                (Location::Heap, Lifetime::Owned, reason, false)
            };

            // A20-04: an allocation-site temporary has no user-visible name of
            // its own. Name the borrow that receives it when there is one, and
            // otherwise call it the allocation site; in both cases the span is
            // the real constructor (or binding) location, never `<unknown>`.
            let (name, entry_span) = if allocation_site {
                match consumers.get(&local.id) {
                    Some(binding) => match body.locals.get(*binding as usize) {
                        Some(binding) => (binding.name.to_string(), binding.span),
                        None => (local.name.to_string(), local.span),
                    },
                    None => ("allocation site".to_string(), local.span),
                }
            } else {
                (local.name.to_string(), local.span)
            };

            entries.push(StorageEntry {
                function: body.key.clone(),
                local: local.id,
                name,
                ty: local.ty,
                access: local.access,
                location,
                lifetime,
                reason,
                escaping,
                span: entry_span,
                fallback,
                explicit,
            });
        }
    }
    entries
}

/// Phase 15 §5.4 (P15.3.4/P15.4.2): write the storage decision into MIR.
///
/// Each classified local gets `ResolveStorage(local, kind)` at the top of its
/// body, before its allocation; a `Heap + Owned` local also gets the `Alloc`
/// that both backends lower to a `tn_alloc` block (P16.5.6). The statements are
/// the traceable record of the decision; the backends consume the kind to pick
/// the local's representation.
pub fn apply(mir: &mut Mir, entries: &[StorageEntry]) {
    mir.touch();
    let index_of: HashMap<mir::BodyKey, usize> = mir
        .bodies
        .iter()
        .enumerate()
        .map(|(index, body)| (body.key.clone(), index))
        .collect();
    let mut by_body: HashMap<usize, Vec<Stmt>> = HashMap::new();
    for entry in entries {
        let kind = match (entry.location, entry.lifetime) {
            (Location::Stack, Lifetime::Local) => StorageKind::StackLocal,
            (Location::Heap, Lifetime::Owned) => StorageKind::HeapOwned,
            (Location::Heap, Lifetime::Traced) => StorageKind::HeapTraced,
            // `Heap + Region`/`Static` have no selection yet (A15-07).
            _ => continue,
        };
        let Some(index) = index_of.get(&entry.function).copied() else {
            continue;
        };
        let stmts = by_body.entry(index).or_default();
        stmts.push(Stmt::ResolveStorage(entry.local, kind));
        if kind == StorageKind::HeapOwned {
            stmts.push(Stmt::Alloc {
                local: entry.local,
                storage: StorageCandidate::Fixed(kind),
            });
        }
    }
    for (function, prefix) in by_body {
        let Some(body) = mir.bodies.get_mut(function) else {
            continue;
        };
        let Some(entry_block) = body.blocks.first_mut() else {
            continue;
        };
        let mut stmts = prefix;
        stmts.append(&mut entry_block.stmts);
        entry_block.stmts = stmts;
    }
}

/// Phase 15 §5.1a: a plain `Copy` value is `Copyable`, needs no drop, and is a scalar, a
/// `string`, or a tuple/struct/enum whose every field or payload is one.
/// The bounded §5.1b predicate additionally admits fixed arrays and native values.
fn is_plain_copy(check: &CheckResult, ty: TyId, fixed_arrays: bool) -> bool {
    fn go(check: &CheckResult, ty: TyId, depth: u32, fixed_arrays: bool) -> bool {
        if depth > 16 {
            return false;
        }
        let resolved = check.cx.resolve(ty);
        match check.cx.kind(resolved).clone() {
            TyKind::Int(_)
            | TyKind::Uint(_)
            | TyKind::Float(_)
            | TyKind::Bool
            | TyKind::Char
            | TyKind::Ptr(_)
            | TyKind::NonNull(_)
            | TyKind::AlignedPtr(_, _)
            | TyKind::Unit
            | TyKind::Str => true,
            TyKind::Array(elem, count) if fixed_arrays => {
                ty::const_generic::as_value(&count).is_some()
                    && go(check, elem, depth + 1, fixed_arrays)
            }
            TyKind::Vector(elem, lanes) | TyKind::Simd(elem, lanes) if fixed_arrays => {
                lanes > 0 && go(check, elem, depth + 1, fixed_arrays)
            }
            TyKind::Matrix(elem, rows, cols) if fixed_arrays => {
                rows > 0 && cols > 0 && go(check, elem, depth + 1, fixed_arrays)
            }
            TyKind::Mask(lanes) if fixed_arrays => lanes > 0,
            TyKind::Tuple(elems) => elems.iter().all(|e| go(check, *e, depth + 1, fixed_arrays)),
            TyKind::Struct(_, _) => {
                ty::type_fields_of(&check.cx, &check.tables, &check.struct_instances, resolved)
                    .iter()
                    .all(|(_, f)| go(check, *f, depth + 1, fixed_arrays))
            }
            TyKind::Enum(def, substs) => {
                ty::layout::enum_payload_tys(&check.tables, &check.cx, def, &substs)
                    .iter()
                    .flatten()
                    .all(|f| go(check, *f, depth + 1, fixed_arrays))
            }
            _ => false,
        }
    }
    ty::type_copyable_of(&check.cx, &check.tables, &check.struct_instances, ty)
        && !ty::needs_drop_of(&check.cx, &check.tables, &check.struct_instances, ty)
        && go(check, ty, 0, fixed_arrays)
}

#[cfg(test)]
mod tests {
    use super::*;
    use parser::parse;
    use span::SourceMap;

    fn analyze_text(text: &str) -> (Vec<StorageEntry>, CheckResult) {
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
        let escape = crate::mir_escape::analyze(&mir.mir);
        let entries = analyze(&mir.mir, &escape, &checked);
        (entries, checked)
    }

    fn analyze_text_mir(text: &str) -> (mir::Mir, Vec<StorageEntry>) {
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
        let escape = crate::mir_escape::analyze(&mir.mir);
        let entries = analyze(&mir.mir, &escape, &checked);
        (mir.mir, entries)
    }

    /// CR-analyses-07: the escape/storage maps are keyed by the body's stable
    /// `BodyKey`, so reordering `Mir::bodies` between the analysis and its
    /// consumers cannot misattribute a decision, and `apply` writes each body's
    /// statements into the body the key names.
    #[test]
    fn storage_entries_follow_the_body_key_when_bodies_reorder() {
        let text = "function f(): i32 { let a = 1; return a; }\n\
                    function g(): i32 { let b = 2; return b; }\n\
                    function main(): void { print(f()); print(g()); }";
        let (mut mir, entries) = analyze_text_mir(text);
        assert!(!entries.is_empty(), "no storage entries for the program");
        for entry in &entries {
            let body = mir
                .bodies
                .iter()
                .find(|body| body.key == entry.function)
                .unwrap_or_else(|| panic!("entry names no body: {entry:?}"));
            assert!(
                body.locals.iter().any(|local| local.id == entry.local),
                "entry {entry:?} names a local of a different body"
            );
        }
        // Reverse the body list: positional keys would now point at the wrong
        // body; the `BodyKey` keys still resolve.
        mir.bodies.reverse();
        for entry in &entries {
            let body = mir
                .bodies
                .iter()
                .find(|body| body.key == entry.function)
                .unwrap_or_else(|| panic!("entry names no body after reorder: {entry:?}"));
            assert!(
                body.locals.iter().any(|local| local.id == entry.local),
                "entry {entry:?} was misattributed after the reorder"
            );
        }
        apply(&mut mir, &entries);
        for body in &mir.bodies {
            let expected: Vec<LocalId> = entries
                .iter()
                .filter(|entry| entry.function == body.key)
                .map(|entry| entry.local)
                .collect();
            let written: Vec<LocalId> = body.blocks[0]
                .stmts
                .iter()
                .filter_map(|stmt| match stmt {
                    Stmt::ResolveStorage(local, _) => Some(*local),
                    _ => None,
                })
                .collect();
            for local in &expected {
                assert!(
                    written.contains(local),
                    "body {} is missing ResolveStorage(%{local}); wrote {written:?}",
                    body.key.path
                );
            }
        }
    }

    #[test]
    fn storage_and_reasons_are_deterministic() {
        // P14.6.5/A14-06: the storage entries and their kind-based reasons are
        // stable across analyses (the reason order is fixed, not HashSet order).
        let text = "function make(): function() -> i32 {\n\
                    let c = 0;\n\
                    return () => { c += 1; return c; };\n\
                    }";
        let (first, _) = analyze_text(text);
        let (second, _) = analyze_text(text);
        let key = |e: &StorageEntry| (e.name.clone(), e.location, e.lifetime, e.reason.clone());
        assert_eq!(
            first.iter().map(key).collect::<Vec<_>>(),
            second.iter().map(key).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_large_owning_local_is_heap_owned_not_stack() {
        // A15-03 / P15.5.1b: the static size is consulted; a local above the
        // frame bound is Heap + Owned instead of a stack slot.
        let (entries, _) = analyze_text("function f(): void { let a: [u8; 70000] = undefined; }");
        let a = entries.iter().find(|e| e.name == "a").expect("a entry");
        assert_eq!(a.location, Location::Heap, "{entries:?}");
        assert_eq!(a.lifetime, Lifetime::Owned, "{entries:?}");
        assert!(a.reason.contains("64 KiB"), "{}", a.reason);
    }

    #[test]
    fn a_closure_captured_scalar_stays_heap_owned() {
        // P14.5.1h: an escaping closure owns its captured local, so a captured
        // scalar is not demoted to the frame even though it is `Copy`.
        let (entries, _) = analyze_text(
            "function makeCounter(): function() -> i32 {\n\
                 let count = 0;\n\
                 return () => { count += 1; return count; };\n\
             }",
        );
        let count = entries
            .iter()
            .find(|e| e.name == "count")
            .expect("count entry");
        assert_eq!(count.location, Location::Heap, "{entries:?}");
        assert_eq!(count.lifetime, Lifetime::Owned, "{entries:?}");
    }

    #[test]
    fn returning_a_matrix_copy_does_not_give_its_write_view_a_heap_block() {
        let (mut mir, entries) = analyze_text_mir(
            "function f(): mat4? {
                let base = mat4(1.0);
                let write view = base;
                view[3] = vec4(2.0);
                return view;
            }",
        );
        let view = entries.iter().find(|e| e.name == "view").unwrap();
        assert_eq!(view.lifetime, Lifetime::Local, "{entries:?}");
        apply(&mut mir, &entries);
        assert!(!mir.bodies[0].blocks[0].stmts.iter().any(|s| {
            matches!(s, Stmt::ResolveStorage(id, StorageKind::HeapOwned) if *id == view.local)
        }));
    }

    #[test]
    fn a_copy_local_is_stack_even_when_returned() {
        // A `Copy` value has no owned storage to promote: copying it out of the
        // frame is enough, so `Heap + Owned` is unnecessary (P15.5.1c).
        let (entries, _) = analyze_text("function f(): i32 { let x = 1; return x; }");
        let x = entries.iter().find(|e| e.name == "x").expect("x entry");
        assert_eq!(x.location, Location::Stack, "{entries:?}");
        assert_eq!(x.lifetime, Lifetime::Local, "{entries:?}");
    }

    #[test]
    fn apply_storage_writes_resolve_storage_and_alloc_for_heap_owned() {
        // P15.5.4 / P15.3.4: the decision is written into MIR, with
        // `ResolveStorage` before the `Alloc` for a heap-owned local.
        let (mut mir, entries) = analyze_text_mir(
            "struct User { xs: [i32] }\n\
             function f(): User { let u = User([1, 2]); return u; }",
        );
        apply(&mut mir, &entries);
        let body = mir.bodies.first().expect("body");
        let first = body.blocks[0].stmts.first().expect("first stmt");
        assert!(
            matches!(
                first,
                mir::Stmt::ResolveStorage(_, mir::StorageKind::HeapOwned)
            ),
            "{:?}",
            body.blocks[0].stmts
        );
        assert!(
            matches!(body.blocks[0].stmts.get(1), Some(mir::Stmt::Alloc { .. })),
            "{:?}",
            body.blocks[0].stmts
        );
    }

    #[test]
    fn apply_storage_marks_a_frame_bounded_local_stack() {
        let (mut mir, entries) = analyze_text_mir(
            "struct User { name: string }\n\
             function f(): void { let u = User(\"x\"); print(u); }",
        );
        apply(&mut mir, &entries);
        let body = mir.bodies.first().expect("body");
        assert!(
            body.blocks[0].stmts.iter().any(|s| matches!(
                s,
                mir::Stmt::ResolveStorage(_, mir::StorageKind::StackLocal)
            )),
            "{:?}",
            body.blocks[0].stmts
        );
    }

    #[test]
    fn returned_local_is_heap_owned() {
        let (entries, _) = analyze_text(
            "struct User { xs: [i32] }\n\
             function f(): User { let u = User([1, 2]); return u; }",
        );
        let u = entries.iter().find(|e| e.name == "u").expect("u entry");
        assert_eq!(u.location, Location::Heap);
        assert_eq!(u.lifetime, Lifetime::Owned);
        assert!(!u.fallback);
    }

    #[test]
    fn a_returned_plain_copy_aggregate_is_stack_not_heap() {
        // Phase 15 §5.1a: a struct/enum of scalars and `string`s is copied out of the
        // frame, so returning it costs no allocation.
        let (entries, _) = analyze_text(
            "struct User { name: string }
             enum E { A, B(i32) }
             function f(): User { let u = User(\"x\"); return u; }
             function g(): E { let e = E.B(3); return e; }",
        );
        for name in ["u", "e"] {
            let entry = entries.iter().find(|e| e.name == name).expect("entry");
            assert_eq!(entry.location, Location::Stack, "{entries:?}");
            assert_eq!(entry.lifetime, Lifetime::Local, "{entries:?}");
        }
    }

    #[test]
    fn native_copy_returns_are_stack_without_alloc_stmts() {
        for (ty, value) in [
            ("vec<f32,4>", "vec4(1.0,2.0,3.0,4.0)"),
            ("mat<f32,2,2>", "mat2(vec2(1.0,2.0),vec2(3.0,4.0))"),
            ("simd<f32,4>", "simd<f32,4>(1.0,2.0,3.0,4.0)"),
            ("mask<4>", "simd(1,2,3,4)>simd(2,2,2,2)"),
            ("[vec<f32,4>;2]", "[vec4(1.0),vec4(2.0)]"),
        ] {
            let (mut mir, entries) = analyze_text_mir(&format!(
                "function f():{ty} {{let value:{ty} = {value};return value;}}"
            ));
            let e = entries.iter().find(|e| e.name == "value").unwrap();
            assert_eq!(e.location, Location::Stack, "{ty}: {entries:?}");
            assert_eq!(e.lifetime, Lifetime::Local);
            apply(&mut mir, &entries);
            assert!(
                mir.bodies
                    .iter()
                    .flat_map(|b| &b.blocks)
                    .flat_map(|b| &b.stmts)
                    .all(|s| !matches!(s, Stmt::Alloc { .. })),
                "{ty}"
            );
        }
    }

    #[test]
    fn native_copy_return_aggregates_and_scalar_calls_are_stack() {
        for text in [
            "struct Row { v:vec<f32,4> } function f():Row {let value=Row(vec4(1.0));return value;}",
            "enum E { V(vec<f32,4>), Empty } function f():E {let value=E.V(vec4(1.0));return value;}",
            "function f():(vec<f32,4>,i32) {let value=(vec4(1.0),2);return value;}",
            "function scalar(x:f32):f32 {return x+1.0;} function f():vec<f32,4> {let value=vec4(scalar(2.0));return value;}",
            "function f(a:vec<f32,4>,b:vec<f32,4>):vec<f32,4> {let value=a*0.5+b;return value;}",
            "function f():[vec<f32,4>;4096] {let value:[vec<f32,4>;4096] = [vec4(1.0);4096];return value;}",
        ] {
            let (entries, _) = analyze_text(text);
            let e = entries.iter().find(|e| e.name == "value").unwrap();
            assert_eq!((e.location,e.lifetime), (Location::Stack,Lifetime::Local), "{entries:?}");
        }
    }

    #[test]
    fn native_value_leaf_calls_keep_named_return_aggregates_on_stack() {
        for text in [
            "function h(read x:vec<f32,4>):vec<f32,4>{return x*0.5+0.125;} function f(read x:vec<f32,4>):mat<f32,4,4>{let a=h(x);let value=mat4(a,a,a,a);return value;}",
            "function h(read x:vec<f32,4>):vec<f32,4>{return x*0.5+0.125;} function f(read x:vec<f32,4>):[vec<f32,4>;2]{let value:[vec<f32,4>;2]=[h(x),h(x)];return value;}",
            "function h(read x:simd<f64,4>):simd<f64,4>{return x;} function f(read x:simd<f64,4>):simd<f64,4>{let value=h(x);return value;}",
            "function h(read x:mask<4>):mask<4>{return x;} function f(read x:mask<4>):mask<4>{let value=h(x);return value;}",
        ] {
            let (mut mir, entries) = analyze_text_mir(text);
            let value = entries.iter().find(|e| e.name == "value").unwrap();
            assert_eq!((value.location, value.lifetime), (Location::Stack, Lifetime::Local), "{text}: {entries:?}");
            apply(&mut mir, &entries);
            assert!(!mir.bodies.iter().flat_map(|b| &b.blocks).flat_map(|b| &b.stmts).any(|s| matches!(s, Stmt::Alloc { .. })));
        }
    }

    #[test]
    fn native_value_leaf_calls_reject_exposure_storage_and_unknown_work() {
        for helper in [
            "trusted function h(read x:vec<f32,4>):usize{return address_of(x);}",
            "let g:f32=1.0;function h(read x:vec<f32,4>):f32{return g;}",
            "let g:f32=1.0;function h(read x:vec<f32,4>):f32{g=x.x;return g;}",
            "function h(read x:vec<f32,4>):vec<f32,4>{let managed y=x;return y;}",
            "function other(read x:vec<f32,4>):vec<f32,4>{return x;}function h(read x:vec<f32,4>):vec<f32,4>{return other(x);}",
            "function h(read x:vec<f32,4>):read vec<f32,4>{return x;}",
            "extern(native) function opaque():f32;function h(read x:vec<f32,4>):f32{return opaque();}",
        ] {
            let text = format!("{helper} function f(read x:vec<f32,4>):vec<f32,4>{{let ignored=h(x);let value=x+1.0;return value;}}");
            let (entries, _) = analyze_text(&text);
            let value = entries.iter().find(|e| e.name == "value").unwrap();
            assert_eq!(value.location, Location::Heap, "{text}: {entries:?}");
        }
    }

    #[test]
    fn native_value_leaf_calls_resolve_generic_instances_separately() {
        let (entries, _) = analyze_text("function h<T>(read x:T):T{return x;} function f32(read x:vec<f32,4>):vec<f32,4>{let a=h<vec<f32,4>>(x);let value=a;return value;} function f64(read x:vec<f64,4>):vec<f64,4>{let a=h<vec<f64,4>>(x);let value=a;return value;}");
        let values: Vec<_> = entries.iter().filter(|e| e.name == "value").collect();
        assert_eq!(values.len(), 2);
        assert!(
            values
                .iter()
                .all(|e| (e.location, e.lifetime) == (Location::Stack, Lifetime::Local)),
            "{entries:?}"
        );
    }

    #[test]
    fn native_value_leaf_calls_do_not_share_approval_with_exposed_const_instance() {
        let text = "trusted function h<const N:usize>(read x:vec<f32,4>):vec<f32,4>{when(N==0){return x;}else{let address=address_of(x);return x;}} function good(read x:vec<f32,4>):vec<f32,4>{let value=h<0>(x);return value;}function bad(read x:vec<f32,4>):vec<f32,4>{let value=h<1>(x);return value;}";
        let (entries, _) = analyze_text(text);
        for (name, location) in [("good", Location::Stack), ("bad", Location::Heap)] {
            let value = entries
                .iter()
                .find(|e| e.name == "value" && e.function.path == name)
                .unwrap();
            assert_eq!(value.location, location, "{name}: {entries:?}");
        }
    }

    #[test]
    fn native_copy_returns_keep_exposure_and_owner_fences() {
        for text in [
            "trusted function f():vec<f32,4> {let value=vec4(1.0);print(address_of(value));return value;}",
            "trusted function f():vec<f32,4> {let value=vec4(1.0);print(address_of(value[0]));return value;}",
            "trusted function addr(read v:vec<f32,4>):usize {return address_of(v);} function f():vec<f32,4> {let value=vec4(1.0);print(addr(value));return value;}",
            "function change(write x:f32):void {x=9.0;} function f():vec<f32,4> {let value=vec4(1.0);change(write value.x);return value;}",
            "function f():read vec<f32,4> {let value=vec4(1.0);return value;}",
            "function f():vec<f32,4> {let value=vec4(1.0);let p=pin(1);return value;}",
            "function f(callback:function()->f32):vec<f32,4> {let value=vec4(callback());return value;}",
            "function f():[vec<f32,4>;2] {let value:[vec<f32,4>;2] = [vec4(1.0),vec4(2.0)];let view=value[0..1];print(view[0].x);return value;}",
            "function f():function()->f32 {let value=vec4(1.0);return ()=>{return value.x;};}",
            "function f():[vec<f32,4>;4097] {let value:[vec<f32,4>;4097] = [vec4(1.0);4097];return value;}",
            "struct Row {v:vec<f32,4>,name:string} function f():Row {let value=Row(vec4(1.0),\"x\");return value;}",
            "struct Row {v:vec<f32,4>,p:Ptr<i32>} function f(p:Ptr<i32>):Row {let value=Row(vec4(1.0),p);return value;}",
            "function f():vec<f32,4> {let managed value=vec4(1.0);return value;}",
        ] {
            let (entries, _) = analyze_text(text);
            let e = entries.iter().find(|e| e.name == "value").unwrap();
            assert_eq!(e.location, Location::Heap, "{entries:?}");
        }
        for attr in ["fixed_address", "fixed_after_pin"] {
            let (entries, check) = analyze_text(&format!(
                "@{attr} struct Row {{v:vec<f32,4>}} function f():void {{let value=Row(vec4(1.0));print(value.v.x);}}"
            ));
            let e = entries.iter().find(|e| e.name == "value").unwrap();
            assert!(!array_copy::eligible_type(&check, e.ty));
        }
    }

    #[test]
    fn a_returned_fixed_array_copy_is_stack() {
        // P15.5.1h: an owned inline copy needs no surviving callee storage.
        let (entries, _) = analyze_text(
            "struct Row { xs: [i32; 2] }
             function f(): Row { let r = Row([1, 2]); return r; }",
        );
        let r = entries.iter().find(|e| e.name == "r").expect("r entry");
        assert_eq!(r.location, Location::Stack, "{entries:?}");
        assert_eq!(r.lifetime, Lifetime::Local);
    }

    #[test]
    fn fixed_array_return_locals_and_nested_values_are_stack() {
        for text in [
            "function f(): [u64; 8] { let words: [u64; 8] = [0; 8]; words[3] = 9; return words; }",
            "function f(): [u64; 0] { let words: [u64; 0] = []; return words; }",
            "struct Row { xs: [[u64; 2]; 2] } function f(): Row { let words: [[u64;2];2] = [[1,2],[3,4]]; return Row(words); }",
        ] {
            let (entries, _) = analyze_text(text);
            let e = entries.iter().find(|e| e.name == "words").expect("words");
            assert_eq!(e.location, Location::Stack, "{entries:?}");
        }
    }

    #[test]
    fn fixed_array_return_keeps_conservative_exposure_fences() {
        for text in [
            "trusted function f(): [u64;2] { let words: [u64;2] = [1,2]; let address = address_of(words); print(address); return words; }",
            "trusted function f(): [u64;2] { let words: [u64;2] = [1,2]; let address = address_of(words[0]); print(address); return words; }",
            "trusted function addr(read x: [u64;2]): usize { return address_of(x); } function f(): [u64;2] { let words: [u64;2] = [1,2]; print(addr(words)); return words; }",
            "function change(write x:u64):void {x=9;} function f():[u64;2] {let words:[u64;2]=[1,2];change(write words[0]);return words;}",
            "function f(): read [u64;2] {let words:[u64;2]=[1,2];return words;}",
            "function f(): [string;2] {let words:[string;2]=[\"a\",\"b\"];return words;}",
            "function f(): [u64;8193] {let words:[u64;8193]=[0;8193];return words;}",
            "function f(callback:function()->u64):[u64;2] {let words:[u64;2]=[1,2];words[0]=callback();return words;}",
            "function f():[u64;2] {let words:[u64;2]=[1,2];let view=words[0..1];print(view[0]);return words;}",
            "function f():function()->u64 {let words:[u64;2]=[1,2];return ()=>{return words[0];};}",
        ] {
            let (entries, _) = analyze_text(text);
            let e = entries.iter().find(|e| e.name == "words").expect("words");
            assert_eq!(e.location, Location::Heap, "{entries:?}");
        }
    }

    #[test]
    fn fixed_array_frame_limit_and_managed_precedence() {
        let (entries, _) =
            analyze_text("function f(): [u64;8192] {let words:[u64;8192]=[0;8192];return words;}");
        let e = entries.iter().find(|e| e.name == "words").unwrap();
        assert_eq!(e.location, Location::Stack, "{entries:?}");
        let (entries, _) =
            analyze_text("function f():[u64;2] {let managed words:[u64;2]=[1,2];return words;}");
        let e = entries.iter().find(|e| e.name == "words").unwrap();
        assert_eq!(e.location, Location::Heap);
        assert_eq!(e.lifetime, Lifetime::Traced);
    }

    #[test]
    fn fixed_array_address_sensitive_types_and_plain_copy_are_unchanged() {
        for attr in ["fixed_address", "fixed_after_pin"] {
            let (entries, check) = analyze_text(&format!(
                "@{attr} struct Row {{xs:[u64;2]}} function f():void {{let words=Row([1,2]);print(words);}}"
            ));
            let e = entries.iter().find(|e| e.name == "words").unwrap();
            assert!(!array_copy::eligible_type(&check, e.ty));
        }
        let (entries, _) =
            analyze_text("trusted function f():u64 {let x:u64=1;print(address_of(x));return x;}");
        let e = entries.iter().find(|e| e.name == "x").unwrap();
        assert_eq!(e.location, Location::Stack);
    }

    #[test]
    fn frame_bounded_local_is_stack() {
        let (entries, _) = analyze_text(
            "struct User { name: string }\n\
             function f(): void { let u = User(\"x\"); print(u); }",
        );
        let u = entries.iter().find(|e| e.name == "u").expect("u entry");
        assert_eq!(u.location, Location::Stack);
        assert_eq!(u.lifetime, Lifetime::Local);
    }

    #[test]
    fn indirect_call_argument_is_heap_owned_not_stack() {
        // A15-01 / P15.5.1b: a local whose escape the phase-14 analysis used to
        // under-estimate (an argument of an indirect/closure call) must not be
        // granted `Stack + Local`.
        let (entries, _) = analyze_text(
            "struct User { xs: [i32; 2] }\n\
             function f(): void {\n\
                 let u = User([1, 2]);\n\
                 let g = (v: User) => { print(v); };\n\
                 g(u);\n\
             }",
        );
        let u = entries.iter().find(|e| e.name == "u").expect("u entry");
        assert_eq!(u.location, Location::Heap, "{entries:?}");
        assert_eq!(u.lifetime, Lifetime::Owned, "{entries:?}");
        assert!(u.escaping, "{entries:?}");
    }

    #[test]
    fn escaping_closure_is_traced_fallback() {
        let (entries, _) = analyze_text(
            "function makeCounter(): function() -> i32 {\n\
                 let count = 0;\n\
                 return () => { count += 1; return count; };\n\
             }",
        );
        assert!(
            entries
                .iter()
                .any(|e| e.fallback && e.lifetime == Lifetime::Traced),
            "{entries:?}"
        );
    }

    #[test]
    fn explicit_managed_is_not_a_fallback() {
        let (entries, _) = analyze_text(
            "struct State { n: i32 }\n\
             function f(): void { let managed s = State(0); print(s); }",
        );
        let s = entries.iter().find(|e| e.name == "s").expect("s entry");
        assert_eq!(s.lifetime, Lifetime::Traced);
        assert!(!s.fallback);
        // Phase 20 rev 3 (P20.5.1c): no type is non-manageable, and the
        // explicit intent is recorded so the report can emit N2003.
        assert!(s.explicit);
        assert_eq!(s.location, Location::Heap);
        assert!(s.reason.contains("Heap + Traced"), "{}", s.reason);
    }

    #[test]
    fn owned_class_handle_is_heap_traced_fallback() {
        // Phase 27 rev 5 (G08): a `class` value is a handle to a GC-managed
        // object, so even a frame-bounded binding requires traced storage.
        let (entries, _) = analyze_text(
            "class Counter { n: i32, }\n\
                          function f(): void { let c = Counter(1); print(c.n); }",
        );
        let c = entries.iter().find(|e| e.name == "c").expect("c entry");
        assert_eq!(c.location, Location::Heap);
        assert_eq!(c.lifetime, Lifetime::Traced);
        assert!(c.fallback);
    }

    #[test]
    fn escaping_class_handle_is_traced_not_owned() {
        // The rev-4 defect: an escaping handle was reported `Heap + Owned`
        // (a deterministic single owner) although the object is traced.
        let (entries, _) = analyze_text(
            "class Counter { n: i32, }\n\
                          function make(): Counter { let c = Counter(1); return c; }\n\
                          function main(): void { print(make().n); }",
        );
        let c = entries.iter().find(|e| e.name == "c").expect("c entry");
        assert_eq!(c.location, Location::Heap);
        assert_eq!(c.lifetime, Lifetime::Traced);
        assert!(c.fallback);
    }

    #[test]
    fn owned_interface_value_is_heap_traced_fallback() {
        let (entries, _) = analyze_text(
            "interface Shape { function area(read self): i32; }\n\
             class Circle { r: i32, }\n\
             Circle implements Shape { function area(read self): i32 { return self.r; } }\n\
             function f(): void { let s: Shape = Circle(1); print(s.area()); }",
        );
        let s = entries.iter().find(|e| e.name == "s").expect("s entry");
        assert_eq!(s.location, Location::Heap);
        assert_eq!(s.lifetime, Lifetime::Traced);
        assert!(s.fallback);
    }

    #[test]
    fn struct_with_class_field_owner_is_heap_traced_fallback() {
        // The obligation is transitive: an owned aggregate holding a handle
        // needs managed storage even though `needs_drop` is false for it.
        let (entries, _) = analyze_text(
            "class Counter { n: i32, }\n\
                          struct Holder { c: Counter, tag: i32 }\n\
                          function f(): void { let h = Holder(Counter(1), 2); print(h.c.n); }",
        );
        let h = entries.iter().find(|e| e.name == "h").expect("h entry");
        assert_eq!(h.location, Location::Heap);
        assert_eq!(h.lifetime, Lifetime::Traced);
        assert!(h.fallback);
    }

    #[test]
    fn read_borrow_of_handle_stays_frame_bounded() {
        // A `read` binding borrows the object; it does not carry the storage
        // obligation, so it stays deterministic and is not a strict-memory error.
        let (entries, _) = analyze_text(
            "class Counter { n: i32, }\n\
                          function f(): void { let c = Counter(1); let read b = c; print(b.n); }",
        );
        let b = entries.iter().find(|e| e.name == "b").expect("b entry");
        assert_eq!(b.location, Location::Stack);
        assert_eq!(b.lifetime, Lifetime::Local);
        assert!(!b.fallback);
    }

    #[test]
    fn explicit_managed_class_handle_is_not_a_fallback() {
        let (entries, _) = analyze_text(
            "class Counter { n: i32, }\n\
                          function f(): void { let managed c = Counter(1); print(c.n); }",
        );
        let c = entries.iter().find(|e| e.name == "c").expect("c entry");
        assert_eq!(c.lifetime, Lifetime::Traced);
        assert!(!c.fallback);
    }

    #[test]
    fn unbound_class_allocation_is_traced_fallback() {
        // A19-01: a class object constructed with no named binding
        // (`return Counter(1)`) is a GC-managed allocation whose only handle is
        // a compiler temporary. It must still be a traced fallback, so default
        // mode notes it (P1900) and `--strict-memory` reports E2001.
        let (entries, _) = analyze_text(
            "class Counter { n: i32, }\n\
             function make(): Counter { return Counter(1); }",
        );
        let temp = entries
            .iter()
            .find(|e| e.name == "allocation site" && e.fallback)
            .expect("allocation temp entry");
        assert_eq!(temp.location, Location::Heap);
        assert_eq!(temp.lifetime, Lifetime::Traced);
        // A20-04: the constructor's real span, not the dummy `$t` one.
        assert!(temp.span.lo.0 > 0, "{temp:?}");
    }

    #[test]
    fn class_allocation_bound_to_a_local_reports_the_binding_once() {
        // The allocation site is deduplicated against the binding that receives
        // it: `let c = Counter(1)` reports `c` and not its initializer temp
        // (Phase 19 §6.1: one note per binding).
        let (entries, _) = analyze_text(
            "class Counter { n: i32, }\n\
             function f(): void { let c = Counter(1); print(c.n); }",
        );
        let fallbacks: Vec<&str> = entries
            .iter()
            .filter(|e| e.fallback)
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(fallbacks, vec!["c"], "{entries:?}");
    }

    #[test]
    fn class_allocation_passed_to_a_read_parameter_is_traced_fallback() {
        // `use(Counter(1))` — the object is constructed inline for a borrowed
        // parameter, so no binding carries the obligation; the allocation site
        // itself must be reported.
        let (entries, _) = analyze_text(
            "class Counter { n: i32, }\n\
             function use(read c: Counter): void { print(c.n); }\n\
             function main(): void { use(Counter(1)); }",
        );
        assert!(
            entries
                .iter()
                .any(|e| e.name == "allocation site" && e.fallback),
            "{entries:?}"
        );
    }

    #[test]
    fn class_allocation_bound_only_to_a_read_borrow_is_traced_fallback() {
        // A19-01: a class object constructed inline for a `read`/`write` borrow
        // has no owner binding, so the borrow does not carry the storage
        // obligation (phase-27 §5.4). The allocation site must stay reported —
        // deduplicating it against the borrow would drop the obligation silently.
        let (entries, _) = analyze_text(
            "class Counter { n: i32, }\n\
             function main(): void { let read c = Counter(1); print(c.n); }",
        );
        let c = entries.iter().find(|e| e.name == "c").expect("c entry");
        assert_eq!(c.location, Location::Stack);
        assert!(!c.fallback);
        // The diagnostic names the real borrow, not the `$t` temporary, and
        // carries the binding's span (A20-04).
        assert!(
            entries
                .iter()
                .any(|e| e.name == "c" && e.fallback && e.span.lo.0 > 0),
            "{entries:?}"
        );
    }

    #[test]
    fn class_allocation_bound_only_to_a_write_borrow_is_traced_fallback() {
        let (entries, _) = analyze_text(
            "class Counter { n: i32, }\n\
             function main(): void { let write c = Counter(1); c.n = 2; print(c.n); }",
        );
        assert!(
            entries
                .iter()
                .any(|e| e.name == "c" && e.fallback && e.span.lo.0 > 0),
            "{entries:?}"
        );
    }

    #[test]
    fn emit_storage_policy_reports_p1900_by_default_and_e2001_under_strict() {
        // Phase 19 §7 / Phase 20 §7: a traced fallback is a P1900 perf note by
        // default and an E2001 error under `--strict-memory`.
        let (entries, _) = analyze_text(
            "class Counter { n: i32, }\n\
             function make(): Counter { return Counter(1); }",
        );

        let default = diag::Handler::new();
        crate::report::emit_storage_policy(&entries, &|_| false, &|_| false, &default);
        assert_eq!(default.error_count(), 0);
        assert!(
            default.diagnostics().iter().any(|d| d.code == "P1900"),
            "{:?}",
            default.diagnostics()
        );

        let strict = diag::Handler::new();
        crate::report::emit_storage_policy(&entries, &|_| true, &|_| false, &strict);
        assert_eq!(strict.error_count(), 1);
        assert!(
            strict.diagnostics().iter().any(|d| d.code == "E2001"),
            "{:?}",
            strict.diagnostics()
        );
    }
}
