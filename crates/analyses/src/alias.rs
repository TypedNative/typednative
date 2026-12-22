//! Alias analysis (Phase 23, rev 2).
//!
//! Level 2 alias reasoning: **field-sensitive abstract locations** plus
//! interprocedural **function effects**. Level 1 (binding identity) is subsumed
//! as an empty path. Effects are place-path summaries (`reads`, `modifies`)
//! plus whole-param `escapes` and returned-allocation `fresh`, computed with a
//! monotone whole-graph fixpoint over the call graph and exposed as a
//! deterministic `EffectMap` queried through `ConflictResult`.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use mir::{LocalId, Operand, ReadTarget, Rvalue, Stmt, Terminator};
use resolve::DefId;

use crate::cfg;

/// A field path relative to a formal parameter (empty = whole value).
pub type PlacePath = Vec<DefId>;

/// A formal parameter place: parameter index plus field path.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct ParamPlace {
    pub param: usize,
    pub path: PlacePath,
}

/// A field-sensitive abstract location: a base local plus a field path.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct AbstractLoc {
    pub base: LocalId,
    pub path: Vec<DefId>,
}

/// The mode of a program-storage effect (Phase 45 increment 10, E4506):
/// one of `Read/Write/Move(StorageId)` from frozen decision 7.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum StorageEffectKind {
    Read,
    Write,
    Move,
}

/// One program-storage effect in a function summary (Phase 45 increment
/// 10, E4506): derived from the callee body's loads, stores, `move`s, and
/// `address_of` over a global/local static — never declared in source.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct StorageEffect {
    pub target: ReadTarget,
    pub kind: StorageEffectKind,
}

impl StorageEffect {
    /// The effect of one program-storage access (loads/stores/moves and
    /// `address_of`, which counts as a read).
    pub fn of_access(target: ReadTarget, by_move: bool) -> StorageEffect {
        StorageEffect {
            target,
            kind: if by_move {
                StorageEffectKind::Move
            } else {
                StorageEffectKind::Read
            },
        }
    }

    pub fn write(target: ReadTarget) -> StorageEffect {
        StorageEffect {
            target,
            kind: StorageEffectKind::Write,
        }
    }
}

impl AbstractLoc {
    pub fn new(base: LocalId, path: Vec<DefId>) -> AbstractLoc {
        AbstractLoc { base, path }
    }
}

/// Two field paths may refer to overlapping state when one is a prefix of
/// the other (an empty path is the whole value and overlaps everything).
pub fn paths_overlap(a: &[DefId], b: &[DefId]) -> bool {
    let n = a.len().min(b.len());
    a[..n] == b[..n]
}

/// Two abstract locations may refer to overlapping state when they share a base
/// and one path is a prefix of the other.
pub fn overlap(a: &AbstractLoc, b: &AbstractLoc) -> bool {
    if a.base != b.base {
        return false;
    }
    paths_overlap(&a.path, &b.path)
}

/// Conservative opaque effects (Phase 47 increment A, design §§8/§10): present
/// when a body calls an unknown/raw/FFI boundary whose memory, I/O, and global
/// effects cannot be localized to a place. A consumer building a parallel DAG
/// must treat any of these as conflicting with every access.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct OpaqueEffects {
    pub memory: bool,
    pub io: bool,
    pub global: bool,
}

impl OpaqueEffects {
    /// True when any opaque effect is present.
    pub fn any(self) -> bool {
        self.memory || self.io || self.global
    }
}

/// Interprocedural summary: place-path reads/modifies per formal parameter,
/// whole-param escapes, and body-scoped locals returned to the caller.
/// Path sets are ordered (`BTreeSet`) so summaries — and diagnostics derived
/// from them — are deterministic.
#[derive(Clone, Default, Debug)]
pub struct FnEffects {
    pub reads: BTreeSet<ParamPlace>,
    pub modifies: BTreeSet<ParamPlace>,
    pub escapes: BTreeSet<usize>,
    pub fresh: BTreeSet<LocalId>,
    /// Program-storage effects `Read/Write/Move(StorageId)` (Phase 45
    /// frozen decision 7; increment 10, E4506), derived from the body's
    /// loads/stores/moves over globals and local statics.
    pub storage: BTreeSet<StorageEffect>,
    /// Conservative unlocalized effects (Phase 47 increment A).
    pub opaque: OpaqueEffects,
    /// The transitive `CancellationObservable` effect (Phase 47 §8/§35.2):
    /// set when a function observes cancellation directly or transitively.
    /// The producer (`cancellation.check()`) is increment H; this flag and its
    /// union/classification land here so the summary is complete.
    pub cancellation_observable: bool,
}

impl FnEffects {
    /// A check consumer may preserve an already-proven header/index range
    /// across this call. This is not a purity or noalias attribute: unknown
    /// targets and all state-changing/retaining summaries remain barriers.
    /// Internal program-storage reads do not change an existing range.
    pub fn preserves_index_bounds(&self) -> bool {
        !self.has_unlocalized_effects()
            && self.modifies.is_empty()
            && self.escapes.is_empty()
            && self.fresh.is_empty()
            && self
                .storage
                .iter()
                .all(|s| s.kind == StorageEffectKind::Read)
    }

    fn union_with(&mut self, other: &FnEffects) -> bool {
        let before = self.reads.len()
            + self.modifies.len()
            + self.escapes.len()
            + self.fresh.len()
            + self.storage.len()
            + usize::from(self.opaque.memory)
            + usize::from(self.opaque.io)
            + usize::from(self.opaque.global)
            + usize::from(self.cancellation_observable);
        self.reads.extend(other.reads.iter().cloned());
        self.modifies.extend(other.modifies.iter().cloned());
        self.escapes.extend(other.escapes.iter().copied());
        // `fresh` unions too: local ids are body-scoped, so this
        // over-approximates across instances — sound for may-analysis.
        self.fresh.extend(other.fresh.iter().copied());
        self.storage.extend(other.storage.iter().copied());
        self.opaque.memory |= other.opaque.memory;
        self.opaque.io |= other.opaque.io;
        self.opaque.global |= other.opaque.global;
        self.cancellation_observable |= other.cancellation_observable;
        self.reads.len()
            + self.modifies.len()
            + self.escapes.len()
            + self.fresh.len()
            + self.storage.len()
            + usize::from(self.opaque.memory)
            + usize::from(self.opaque.io)
            + usize::from(self.opaque.global)
            + usize::from(self.cancellation_observable)
            != before
    }

    /// True when the summary carries an effect that must conservatively
    /// conflict with every access (Phase 47 §8/§10): opaque memory/I/O/global
    /// effects or a transitive cancellation observation.
    pub fn has_unlocalized_effects(&self) -> bool {
        self.opaque.any() || self.cancellation_observable
    }
}

/// Effect summaries keyed by owner definition (Phase 23 §4 interface).
/// Monomorphized instances sharing an owner contribute a union, which is the
/// sound over-approximation for a call resolved only to its `DefId`.
/// `closures` carries the same union per lifted closure id (Phase 23
/// closure-target union, §5.3): every body with `closure == Some(id)`
/// contributes, so an indirect call resolved to a statically-known target
/// set translates each target's summary through the call arguments.
#[derive(Clone, Default, Debug)]
pub struct EffectMap {
    pub map: HashMap<DefId, FnEffects>,
    pub closures: BTreeMap<u32, FnEffects>,
    /// The enumerated targets of the dynamic calls whose receiver has the given type, slot and
    /// kind (`true` = interface), when every target has a summary (Phase 47 rev 77).
    pub dynamic: HashMap<(ty::TyId, u32, bool), Vec<DefId>>,
    /// What each closure that touches its environment by reference does to the captures it holds:
    /// capture index -> written. `None` when the body can pass the environment on (it constructs
    /// another closure), so the captures cannot be named as places (Phase 47 rev 79).
    pub env: BTreeMap<u32, Option<BTreeMap<u32, bool>>>,
}

/// Deterministic conflict classification for one live access against one
/// resolved call effect (Phase 23 §4 `refine_access` query surface).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConflictResult {
    /// The effect provably does not touch the accessed place.
    NoConflict,
    /// A read effect overlaps a live `write` access, or a modifying effect
    /// overlaps a live `read` access (E1101).
    ReadWrite,
    /// A modifying effect overlaps a live `write` access (E1102).
    WriteWrite,
    /// The callee is unknown (no MIR body) or indirectly/dynamic dispatched;
    /// the conservative fallback that consumers must treat as a conflict.
    Unknown,
}

/// Pure conflict classification: `access_write` is the live access kind,
/// `effect_read`/`effect_modify` describe the resolved effect on the same
/// place. Read/read is compatible; anything else touching is a conflict.
pub fn classify_conflict(
    access_write: bool,
    effect_read: bool,
    effect_modify: bool,
) -> ConflictResult {
    if effect_modify {
        if access_write {
            ConflictResult::WriteWrite
        } else {
            ConflictResult::ReadWrite
        }
    } else if effect_read && access_write {
        ConflictResult::ReadWrite
    } else {
        ConflictResult::NoConflict
    }
}

/// Conflict classification for a whole call summary (Phase 47 increment A,
/// design §8): a summary carrying unlocalized effects (opaque memory/I/O/global
/// or a transitive cancellation observation) must conservatively conflict with
/// any access; otherwise fall back to the place-based read/modify
/// classification.
pub fn classify_effect_conflict(fx: &FnEffects, access_write: bool) -> ConflictResult {
    if fx.has_unlocalized_effects() {
        return ConflictResult::Unknown;
    }
    classify_conflict(access_write, !fx.reads.is_empty(), !fx.modifies.is_empty())
}

/// Static overlap for class handles: the same class, or base-chain related in
/// either direction (upcasts preserve identity, Phase 25 §5.2). Used to gate
/// handle-group membership (Phase 25 rev 4, G08).
pub fn class_overlap(
    cx: &ty::TyCtx,
    class_base: &HashMap<DefId, DefId>,
    a: ty::TyId,
    b: ty::TyId,
) -> bool {
    let (adef, bdef) = match (cx.kind(cx.resolve(a)), cx.kind(cx.resolve(b))) {
        (ty::TyKind::Class(adef, _), ty::TyKind::Class(bdef, _)) => (*adef, *bdef),
        _ => return false,
    };
    if adef == bdef {
        return true;
    }
    // Either direction along the base chain.
    let mut current = Some(adef);
    while let Some(def) = current {
        if def == bdef {
            return true;
        }
        current = class_base.get(&def).copied();
    }
    let mut current = Some(bdef);
    while let Some(def) = current {
        if def == adef {
            return true;
        }
        current = class_base.get(&def).copied();
    }
    false
}

/// The declared receiver access of a dynamically dispatched method (virtual or
/// interface), resolved through the dispatch contract (Phase 23 §5.3.2).
///
/// Returns `Some(None)` when the method is found but declares no receiver
/// access, and `None` when the receiver type, slot, or contract cannot be
/// resolved (the effect is then unknown, not read-only). Shared by the
/// interprocedural summary (`summarize_body`) and the call-point access check
/// (`mir_access::push_dynamic_receiver_effect`).
pub(crate) fn dynamic_receiver_declared_access(
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    recv_ty: ty::TyId,
    slot: u32,
    interface: bool,
) -> Option<Option<ast::Access>> {
    match cx.kind(cx.resolve(recv_ty)) {
        ty::TyKind::Interface(iface, _) if interface => {
            interface_method_receiver_access(tables, *iface, slot)
        }
        ty::TyKind::Class(cdef, _) if !interface => {
            let mdef = tables.vtable_entries.get(&(*cdef, slot))?;
            Some(tables.method_recv_access.get(mdef).copied().flatten())
        }
        _ => None,
    }
}

/// The method definitions a dynamic call at `slot` may reach, closed over the program: for an
/// interface value, the method each implementer of the interface (or of a sub-interface) provides,
/// or the interface default; for a class, the vtable entry of the class and of every class derived
/// from it. `None` when the set cannot be enumerated: a host may implement the interface
/// (an `extern(public)` function with a body takes an interface parameter), the receiver is
/// neither, or a class lacks an entry (Phase 47 rev 77).
pub(crate) fn dynamic_targets(
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    recv_ty: ty::TyId,
    slot: u32,
    interface: bool,
) -> Option<Vec<DefId>> {
    let mut out: Vec<DefId> = Vec::new();
    match cx.kind(cx.resolve(recv_ty)) {
        ty::TyKind::Interface(iface, _) if interface => {
            let host = tables.extern_fns.values().any(|info| {
                info.abi == ast::ExternAbi::Public
                    && !info.is_import
                    && info.params.iter().any(|param| {
                        matches!(cx.kind(cx.resolve(*param)), ty::TyKind::Interface(..))
                    })
            });
            if host {
                return None;
            }
            let name = tables
                .interface_method_order
                .get(iface)?
                .get(slot as usize)?;
            let implements = |def: DefId| -> bool {
                tables.impls.get(&def).is_some_and(|ifaces| {
                    ifaces
                        .iter()
                        .any(|(i, _)| ty::interface_closure(tables, *i).contains(iface))
                })
            };
            let mut candidates: Vec<DefId> = tables.impls.keys().copied().collect();
            candidates.extend(tables.class_base.keys().copied());
            candidates.sort();
            candidates.dedup();
            for def in candidates {
                // A class implements the interface through itself or any ancestor.
                let mut current = Some(def);
                let mut found = false;
                while let Some(d) = current {
                    if implements(d) {
                        found = true;
                        break;
                    }
                    current = tables.class_base.get(&d).copied();
                }
                if !found {
                    continue;
                }
                let method = ty::find_concrete_method_in(tables, def, name)
                    .or_else(|| ty::tables::find_interface_default_in(tables, *iface, name));
                match method {
                    Some(m) if tables.static_methods.contains(&m) => {}
                    Some(m) => out.push(m),
                    None => {}
                }
            }
        }
        ty::TyKind::Class(cdef, _) if !interface => {
            let mut classes: Vec<DefId> = vec![*cdef];
            classes.extend(tables.class_base.keys().copied());
            classes.sort();
            classes.dedup();
            for class in classes {
                let mut current = Some(class);
                let mut derived = false;
                while let Some(d) = current {
                    if d == *cdef {
                        derived = true;
                        break;
                    }
                    current = tables.class_base.get(&d).copied();
                }
                if derived {
                    out.push(*tables.vtable_entries.get(&(class, slot))?);
                }
            }
        }
        _ => return None,
    }
    out.sort();
    out.dedup();
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// The declared receiver access of the interface method at `slot`, searching
/// the interface and its super-interfaces. `slot` indexes
/// `interface_method_order`, which is exactly the dispatch order.
///
/// Returns `None` when the slot/name cannot be resolved (contract unknown);
/// `Some(None)` when the method is found but declares no receiver access.
pub(crate) fn interface_method_receiver_access(
    tables: &ty::TypeTables,
    iface: DefId,
    slot: u32,
) -> Option<Option<ast::Access>> {
    let name = tables
        .interface_method_order
        .get(&iface)?
        .get(slot as usize)?;
    let mut seen: std::collections::HashSet<DefId> = std::collections::HashSet::new();
    let mut stack = vec![iface];
    while let Some(def) = stack.pop() {
        diag::cancel::checkpoint();
        if !seen.insert(def) {
            continue;
        }
        if let Some(info) = tables.interfaces.get(&def) {
            if let Some(m) = info.methods.iter().find(|m| m.name == *name) {
                return Some(m.recv_access);
            }
            for sup in &info.supers {
                stack.push(*sup);
            }
        }
    }
    None
}

/// Computes per-owner effect summaries with a monotone whole-graph fixpoint.
/// (Spec §5.3 describes SCC ordering; the implementation iterates all bodies
/// in order until no summary grows. This is equivalent and terminating by
/// monotonicity; SCC ordering remains deferred performance work.)
pub fn compute_effect_map(
    mir: &mir::Mir,
    escape: &crate::mir_escape::EscapeInfo,
    extern_globals: &std::collections::BTreeSet<DefId>,
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
) -> EffectMap {
    let mut per_body: Vec<FnEffects> = mir.bodies.iter().map(|_| FnEffects::default()).collect();

    // Seed escapes from the escape analysis parameter summaries (keyed by
    // `BodyKey`, CR-analyses-07).
    for (index, body) in mir.bodies.iter().enumerate() {
        diag::cancel::checkpoint();
        if let Some(summary) = escape.param_escapes.get(&body.key) {
            if let Some(fx) = per_body.get_mut(index) {
                for p in summary {
                    fx.escapes.insert(*p);
                }
            }
        }
    }

    let mut changed = true;
    // Lifted closure ids whose bodies may touch their environment by
    // reference: calls resolving only to such targets keep the `Unknown`
    // fallback (Phase 23 closure-target union).
    let borrows_env = crate::queries::closure_borrows_env(mir);
    while changed {
        diag::cancel::checkpoint();
        changed = false;
        // Owner unions as currently known (rebuilt each round from per-body
        // summaries so callers of generic owners see every instance).
        let mut owner_union: HashMap<DefId, FnEffects> = HashMap::new();
        for (i, body) in mir.bodies.iter().enumerate() {
            diag::cancel::checkpoint();
            owner_union
                .entry(body.owner)
                .or_default()
                .union_with(&per_body[i]);
        }
        // Per-closure unions, rebuilt each round for the same reason.
        let mut closure_union: HashMap<u32, FnEffects> = HashMap::new();
        for (i, body) in mir.bodies.iter().enumerate() {
            diag::cancel::checkpoint();
            if let Some(id) = body.closure {
                closure_union
                    .entry(id)
                    .or_default()
                    .union_with(&per_body[i]);
            }
        }
        for (index, body) in mir.bodies.iter().enumerate() {
            diag::cancel::checkpoint();
            let local = summarize_body(
                body,
                &owner_union,
                &closure_union,
                &borrows_env,
                extern_globals,
                cx,
                tables,
            );
            if per_body[index].union_with(&local) {
                changed = true;
            }
        }
    }

    let mut map: HashMap<DefId, FnEffects> = HashMap::new();
    for (i, body) in mir.bodies.iter().enumerate() {
        diag::cancel::checkpoint();
        map.entry(body.owner).or_default().union_with(&per_body[i]);
    }
    let mut closures: BTreeMap<u32, FnEffects> = BTreeMap::new();
    for (i, body) in mir.bodies.iter().enumerate() {
        diag::cancel::checkpoint();
        if let Some(id) = body.closure {
            closures.entry(id).or_default().union_with(&per_body[i]);
        }
    }
    let mut dynamic: HashMap<(ty::TyId, u32, bool), Vec<DefId>> = HashMap::new();
    for body in &mir.bodies {
        diag::cancel::checkpoint();
        for stmt in body.blocks.iter().flat_map(|block| block.stmts.iter()) {
            diag::cancel::checkpoint();
            let (recv, slot, interface) = match stmt {
                Stmt::Assign(_, Rvalue::VirtualCall { recv, slot, .. }) => (recv, *slot, false),
                Stmt::Assign(_, Rvalue::InterfaceCall { recv, slot, .. }) => (recv, *slot, true),
                _ => continue,
            };
            let Some(recv_ty) = operand_local(recv)
                .and_then(|local| body.locals.iter().find(|l| l.id == local))
                .map(|l| l.ty)
            else {
                continue;
            };
            if let Some(targets) = dynamic_targets(cx, tables, recv_ty, slot, interface) {
                if targets.iter().all(|t| map.contains_key(t)) {
                    dynamic.insert((recv_ty, slot, interface), targets);
                }
            }
        }
    }
    let env = closure_env_accesses(mir);
    EffectMap {
        map,
        closures,
        dynamic,
        env,
    }
}

/// The by-reference environment accesses of every closure body (see `EffectMap::env`): a load is a
/// read; a store, an `EnvAddr` (the address escapes into an operation that may write) and a store
/// through a loaded value are writes.
fn closure_env_accesses(mir: &mir::Mir) -> BTreeMap<u32, Option<BTreeMap<u32, bool>>> {
    let mut out: BTreeMap<u32, Option<BTreeMap<u32, bool>>> = BTreeMap::new();
    for body in &mir.bodies {
        diag::cancel::checkpoint();
        let Some(id) = body.closure else {
            continue;
        };
        let mut accesses: BTreeMap<u32, bool> = BTreeMap::new();
        let mut loaded: HashMap<LocalId, u32> = HashMap::new();
        let mut passes_on = false;
        let stmts = || body.blocks.iter().flat_map(|block| block.stmts.iter());
        for stmt in stmts() {
            diag::cancel::checkpoint();
            match stmt {
                Stmt::StoreEnv {
                    index,
                    by_ref: true,
                    ..
                } => {
                    accesses.insert(*index, true);
                }
                Stmt::Assign(
                    dst,
                    Rvalue::EnvLoad {
                        index,
                        by_ref: true,
                        ..
                    },
                ) => {
                    accesses.entry(*index).or_insert(false);
                    loaded.insert(*dst, *index);
                }
                Stmt::Assign(_, Rvalue::EnvAddr { index, .. }) => {
                    accesses.insert(*index, true);
                }
                Stmt::Assign(_, Rvalue::ClosureCtor { .. }) => passes_on = true,
                _ => {}
            }
        }
        for stmt in stmts() {
            diag::cancel::checkpoint();
            let base = match stmt {
                Stmt::StoreField { base, .. } | Stmt::StoreTupleField { base, .. } => Some(*base),
                Stmt::Assign(_, Rvalue::IndexSet { base, .. }) => operand_local(base),
                Stmt::Assign(_, Rvalue::AddressOf(op)) => operand_local(op),
                _ => None,
            };
            if let Some(index) = base.and_then(|local| loaded.get(&local)) {
                accesses.insert(*index, true);
            }
        }
        let entry = if passes_on { None } else { Some(accesses) };
        out.insert(id, entry);
    }
    out
}

/// Phase 49 §2.7/§4.7: every access to a foreign global contributes
/// `OpaqueGlobal` in addition to its localized `StorageEffect` — the foreign
/// storage is external and unlocalized, so a parallel/DAG consumer must treat
/// it as conflicting with every access. `OpaqueGlobal` is the `global`
/// component of the existing opaque-effect model (Phase 47 increment A); the
/// local `StorageEffect` alone is insufficient because the provider may touch
/// other globals/state this compiler cannot see.
fn note_foreign_global(
    extern_globals: &std::collections::BTreeSet<DefId>,
    target: ReadTarget,
    fx: &mut FnEffects,
) {
    if let ReadTarget::Global(def) = target {
        if extern_globals.contains(&def) {
            fx.opaque.global = true;
        }
    }
}

/// The parameter place each local of `body` names: the parameters themselves, and every local a
/// `read`/`write` binding (`AccessRef`) or an indexed element binding (`AccessIndexRef`) defines
/// onto one, with the field path it reaches (an indexed element keeps the path of its base, the
/// wider place, since the index is not part of a field path). A local with two different
/// definitions keeps the first, which is the form the lowering emits for a binding.
fn param_origins(body: &mir::MirBody) -> HashMap<LocalId, (usize, Vec<DefId>)> {
    let mut origin: HashMap<LocalId, (usize, Vec<DefId>)> = (0..body.arg_count)
        .map(|p| (p as LocalId, (p, Vec::new())))
        .collect();
    let mut changed = true;
    while changed {
        diag::cancel::checkpoint();
        changed = false;
        for stmt in body.blocks.iter().flat_map(|block| block.stmts.iter()) {
            diag::cancel::checkpoint();
            let Stmt::Assign(dst, rvalue) = stmt else {
                continue;
            };
            if origin.contains_key(dst) {
                continue;
            }
            let derived = match rvalue {
                Rvalue::AccessRef { base, path, .. } => operand_local(base)
                    .and_then(|local| origin.get(&local))
                    .map(|(p, prefix)| {
                        let mut full = prefix.clone();
                        full.extend(path.iter().map(|(field, _)| *field));
                        (*p, full)
                    }),
                Rvalue::AccessIndexRef { base, .. } => operand_local(base)
                    .and_then(|local| origin.get(&local))
                    .cloned(),
                _ => None,
            };
            if let Some(found) = derived {
                origin.insert(*dst, found);
                changed = true;
            }
        }
    }
    origin
}

/// One round of local transfer functions for a body, resolved against the
/// current owner-union summaries. Pure: all growth happens in the caller.
fn summarize_body(
    body: &mir::MirBody,
    owner_union: &HashMap<DefId, FnEffects>,
    closure_union: &HashMap<u32, FnEffects>,
    borrows_env: &BTreeSet<u32>,
    extern_globals: &std::collections::BTreeSet<DefId>,
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
) -> FnEffects {
    let mut fx = FnEffects::default();
    // The parameter place each local names: a parameter itself (empty path) or a `read`/`write`
    // view bound onto one (`let write v = w.p`, an argument bound by reference), with the field
    // path it reaches. An effect on such a local is an effect on that place of the parameter.
    let origin = param_origins(body);
    let param_index =
        |local: LocalId| -> Option<usize> { origin.get(&local).map(|(param, _)| *param) };
    let place_of = |local: LocalId| -> Option<(usize, Vec<DefId>)> { origin.get(&local).cloned() };
    // Locals defined by constructor rvalues (candidates for `fresh`).
    let mut constructed: Vec<LocalId> = Vec::new();

    for block in &body.blocks {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            // A write formal denotes caller storage even for a scalar/header
            // assignment; it is not merely a callee-local rebinding.
            if let Stmt::Assign(dst, _) = stmt {
                if body
                    .locals
                    .iter()
                    .take(body.arg_count)
                    .any(|l| l.id == *dst && l.access == hir::HirAccess::Write)
                {
                    if let Some(param) = param_index(*dst) {
                        fx.modifies.insert(ParamPlace {
                            param,
                            path: Vec::new(),
                        });
                    }
                }
            }
            match stmt {
                // Phase 47 §35.2: the recognized cancellation checkpoint is the producer
                // of the transitive `CancellationObservable` effect — the flag and its
                // union/classification landed with increment A, and this sets it: a body
                // that may stop early cannot be reordered with the work around it.
                Stmt::CancelCheck => fx.cancellation_observable = true,
                Stmt::StoreField { base, field, .. } => {
                    if let Some((p, mut path)) = place_of(*base) {
                        path.push(*field);
                        fx.modifies.insert(ParamPlace { param: p, path });
                    }
                }
                // A tuple element has no `DefId`; record the whole param as
                // modified (conservative).
                Stmt::StoreTupleField { base, .. } => {
                    if let Some((p, path)) = place_of(*base) {
                        fx.modifies.insert(ParamPlace { param: p, path });
                    }
                }
                Stmt::GlobalStore { value, .. } | Stmt::StaticStore { value, .. } => {
                    if let Some(local) = operand_local(value) {
                        if let Some(p) = param_index(local) {
                            fx.escapes.insert(p);
                        }
                    }
                    // Program-storage write effect (Phase 45 increment 10,
                    // E4506): `Write(StorageId)`.
                    let target = match stmt {
                        Stmt::GlobalStore { def, .. } => ReadTarget::Global(*def),
                        _ => match stmt {
                            Stmt::StaticStore { id, .. } => ReadTarget::Static(id.def),
                            _ => unreachable!("matched GlobalStore|StaticStore above"),
                        },
                    };
                    fx.storage.insert(StorageEffect::write(target));
                    note_foreign_global(extern_globals, target, &mut fx);
                }
                Stmt::Assign(_, Rvalue::GlobalLoad { def, by_move, .. }) => {
                    let target = ReadTarget::Global(*def);
                    fx.storage
                        .insert(StorageEffect::of_access(target, *by_move));
                    note_foreign_global(extern_globals, target, &mut fx);
                }
                Stmt::Assign(_, Rvalue::StaticLoad { id, by_move, .. }) => {
                    fx.storage.insert(StorageEffect::of_access(
                        ReadTarget::Static(id.def),
                        *by_move,
                    ));
                }
                // `address_of(storage)` counts as a read of the storage
                // (Phase 45 increment 10, E4506).
                Stmt::Assign(_, Rvalue::StorageAddr { target }) => {
                    let target = match target {
                        mir::StorageRef::Global(g) => ReadTarget::Global(g.decl),
                        mir::StorageRef::Static(id) => ReadTarget::Static(id.def),
                    };
                    fx.storage.insert(StorageEffect::of_access(target, false));
                    note_foreign_global(extern_globals, target, &mut fx);
                }
                Stmt::Assign(dst, Rvalue::Call { def, args, .. }) => {
                    if let Some(p) = param_index(*dst) {
                        fx.modifies.insert(ParamPlace {
                            param: p,
                            path: Vec::new(),
                        });
                    }
                    match owner_union.get(def) {
                        Some(callee) => {
                            translate_callee_effects(callee, args, &place_of, &mut fx);
                        }
                        None => {
                            // Unknown callee (no MIR body): conservative whole
                            // read+modify of every parameter operand, plus
                            // unlocalized opaque effects (Phase 47 increment A,
                            // design §§8/§10) — unknown FFI/raw code may touch
                            // memory, I/O, and globals.
                            fx.opaque = OpaqueEffects {
                                memory: true,
                                io: true,
                                global: true,
                            };
                            for arg in args.iter() {
                                let Some(local) = operand_local(arg) else {
                                    continue;
                                };
                                let Some(p) = param_index(local) else {
                                    continue;
                                };
                                fx.reads.insert(ParamPlace {
                                    param: p,
                                    path: Vec::new(),
                                });
                                fx.modifies.insert(ParamPlace {
                                    param: p,
                                    path: Vec::new(),
                                });
                            }
                        }
                    }
                }
                Stmt::Assign(dst, Rvalue::CallClosure { callee, args, .. }) => {
                    if let Some(p) = param_index(*dst) {
                        fx.modifies.insert(ParamPlace {
                            param: p,
                            path: Vec::new(),
                        });
                    }
                    // The closure value itself is read by the call.
                    if let Some(local) = operand_local(callee) {
                        if let Some(p) = param_index(local) {
                            fx.reads.insert(ParamPlace {
                                param: p,
                                path: Vec::new(),
                            });
                        }
                    }
                    // Closure-target union (Phase 23 §5.3): translate each
                    // statically-known target's summary through the call
                    // arguments. Targets that may touch their environment by
                    // reference, and unresolvable callees, keep the unknown
                    // fallback — the same conservative shape as an unknown
                    // direct callee.
                    // Storage identities do not depend on how the environment is
                    // borrowed. Keep these even when local effects need Unknown.
                    if let Some(targets) = crate::queries::closure_call_targets(body, callee) {
                        for target in targets {
                            if let Some(target_fx) = closure_union.get(&target.id) {
                                fx.storage.extend(target_fx.storage.iter().copied());
                            }
                        }
                    }
                    match crate::queries::closure_call_targets(body, callee) {
                        Some(targets) if !targets.iter().any(|t| borrows_env.contains(&t.id)) => {
                            for target in &targets {
                                match closure_union.get(&target.id) {
                                    Some(target_fx) => translate_callee_effects(
                                        target_fx, args, &place_of, &mut fx,
                                    ),
                                    None => unknown_closure_fallback(args, &param_index, &mut fx),
                                }
                            }
                        }
                        _ => unknown_closure_fallback(args, &param_index, &mut fx),
                    }
                }
                // A dynamically dispatched call (virtual or interface):
                // the receiver contributes the dispatch contract's declared
                // receiver access, and each explicit argument a conservative
                // whole-value read+modify (Phase 23 §5.3.2, A23-01).
                Stmt::Assign(
                    dst,
                    Rvalue::VirtualCall {
                        recv, slot, args, ..
                    },
                ) => {
                    if let Some(p) = param_index(*dst) {
                        fx.modifies.insert(ParamPlace {
                            param: p,
                            path: Vec::new(),
                        });
                    }
                    dynamic_call_effects(
                        recv,
                        *slot,
                        false,
                        args,
                        body,
                        cx,
                        tables,
                        owner_union,
                        &param_index,
                        &mut fx,
                    );
                }
                Stmt::Assign(
                    dst,
                    Rvalue::InterfaceCall {
                        recv, slot, args, ..
                    },
                ) => {
                    if let Some(p) = param_index(*dst) {
                        fx.modifies.insert(ParamPlace {
                            param: p,
                            path: Vec::new(),
                        });
                    }
                    dynamic_call_effects(
                        recv,
                        *slot,
                        true,
                        args,
                        body,
                        cx,
                        tables,
                        owner_union,
                        &param_index,
                        &mut fx,
                    );
                }
                // Phase 54 rev 17 (54-B1): an element store through a view
                // parameter (`s[0] = v`, the `for write` store-back) writes the
                // pointee, so the parameter is **modified**. Without this a
                // `write Slice<T>` callee looked read-only and a caller's live
                // view of the same owner never conflicted with the call.
                Stmt::Assign(
                    _,
                    Rvalue::IndexSet {
                        base, index, value, ..
                    },
                ) => {
                    if let Some(local) = operand_local(base) {
                        if let Some(p) = param_index(local) {
                            let view =
                                body.locals.iter().find(|l| l.id == local).is_some_and(|l| {
                                    matches!(
                                        cx.kind(cx.resolve(l.ty)),
                                        ty::TyKind::Slice(_)
                                            | ty::TyKind::OwnedSlice(_)
                                            | ty::TyKind::RawColumn(_)
                                    )
                                });
                            if view {
                                fx.modifies.insert(ParamPlace {
                                    param: p,
                                    path: Vec::new(),
                                });
                            }
                        }
                    }
                    for op in [base, index, value] {
                        if let Some(p) = operand_local(op).and_then(&param_index) {
                            fx.reads.insert(ParamPlace {
                                param: p,
                                path: Vec::new(),
                            });
                        }
                    }
                }
                Stmt::Assign(dst, rvalue) => {
                    if is_ctor_rvalue(rvalue) && !constructed.contains(dst) {
                        constructed.push(*dst);
                    }
                    // A whole assignment to a parameter or to a view bound onto one (`n = n + 1`
                    // on a `write` scalar, `v = 7` through `let write v = w.p`) writes the place
                    // it stands for. The binding's own defining rvalue is not a write.
                    if !matches!(
                        rvalue,
                        Rvalue::AccessRef { .. } | Rvalue::AccessIndexRef { .. }
                    ) {
                        if let Some((p, path)) = place_of(*dst) {
                            fx.modifies.insert(ParamPlace { param: p, path });
                        }
                    }
                    // Field reads record paths; every other parameter read
                    // records the whole value.
                    let mut field_read: Option<(usize, Vec<DefId>)> = None;
                    if let Rvalue::Field(op, field, ..) = rvalue {
                        if let Some(local) = operand_local(op) {
                            if let Some((p, mut path)) = place_of(local) {
                                path.push(*field);
                                field_read = Some((p, path));
                            }
                        }
                    }
                    match field_read {
                        Some((p, path)) => {
                            fx.reads.insert(ParamPlace { param: p, path });
                        }
                        None => {
                            for local in rvalue_locals(rvalue) {
                                if let Some(p) = param_index(local) {
                                    fx.reads.insert(ParamPlace {
                                        param: p,
                                        path: Vec::new(),
                                    });
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if let Terminator::Return(Some(op)) = &block.term {
            if let Some(local) = operand_local(op) {
                if constructed.contains(&local) {
                    fx.fresh.insert(local);
                }
                if let Some(p) = param_index(local) {
                    fx.escapes.insert(p);
                }
            }
        }
    }
    fx
}

/// Translates one callee summary through a call's actual arguments: formal
/// reads/modifies on parameter `i` become caller effects on the `i`-th
/// argument's local, and escaping formals escape the corresponding caller
/// parameter. Shared by direct calls and resolved closure targets (a lifted
/// closure body takes no environment parameter in MIR — its explicit
/// parameters line up with the call arguments directly).
fn translate_callee_effects(
    callee: &FnEffects,
    args: &[Operand],
    place_of: &impl Fn(LocalId) -> Option<(usize, Vec<DefId>)>,
    fx: &mut FnEffects,
) {
    // These effects belong to the call, not to an actual/formal mapping.
    // In particular a no-argument wrapper must not erase an opaque boundary.
    fx.opaque.memory |= callee.opaque.memory;
    fx.opaque.io |= callee.opaque.io;
    fx.opaque.global |= callee.opaque.global;
    fx.cancellation_observable |= callee.cancellation_observable;
    fx.storage.extend(callee.storage.iter().copied());
    for (i, arg) in args.iter().enumerate() {
        let Some(local) = operand_local(arg) else {
            continue;
        };
        let Some((p, prefix)) = place_of(local) else {
            continue;
        };
        // The callee's path is relative to its parameter, so it extends the path the argument
        // already names (an argument bound onto `w.p` and a callee writing `.a` modifies `w.p.a`).
        let joined = |tail: &[DefId]| -> Vec<DefId> {
            let mut path = prefix.clone();
            path.extend_from_slice(tail);
            path
        };
        for place in callee.reads.iter().filter(|pl| pl.param == i) {
            fx.reads.insert(ParamPlace {
                param: p,
                path: joined(&place.path),
            });
        }
        for place in callee.modifies.iter().filter(|pl| pl.param == i) {
            fx.modifies.insert(ParamPlace {
                param: p,
                path: joined(&place.path),
            });
        }
        if callee.escapes.contains(&i) {
            fx.escapes.insert(p);
        }
    }
}

/// Records a dynamically dispatched call's effects on the caller's parameters
/// (Phase 23 §5.3.2, A23-01): the receiver contributes the dispatch contract's
/// declared receiver access, and each explicit argument a conservative
/// whole-value read+modify. An unresolved receiver contract falls back to
/// whole-value read+modify (the sound upper bound over every possible target).
#[allow(clippy::too_many_arguments)]
fn dynamic_call_effects(
    recv: &Operand,
    slot: u32,
    interface: bool,
    args: &[Operand],
    body: &mir::MirBody,
    cx: &ty::TyCtx,
    tables: &ty::TypeTables,
    owner_union: &HashMap<DefId, FnEffects>,
    param_index: &impl Fn(LocalId) -> Option<usize>,
    fx: &mut FnEffects,
) {
    // What the targets do to program storage, memory and I/O does not depend on the arguments.
    // With every target enumerated and summarized their effects are joined; otherwise the call is
    // unlocalized, so a caller is never ordered only by its parameters (Phase 47 rev 77).
    let recv_ty = operand_local(recv)
        .and_then(|local| body.locals.iter().find(|l| l.id == local))
        .map(|l| l.ty);
    let summaries: Option<Vec<&FnEffects>> = recv_ty
        .and_then(|ty| dynamic_targets(cx, tables, ty, slot, interface))
        .and_then(|targets| targets.iter().map(|t| owner_union.get(t)).collect());
    match summaries {
        Some(summaries) => {
            for callee in summaries {
                fx.storage.extend(callee.storage.iter().copied());
                fx.opaque.memory |= callee.opaque.memory;
                fx.opaque.io |= callee.opaque.io;
                fx.opaque.global |= callee.opaque.global;
                fx.cancellation_observable |= callee.cancellation_observable;
            }
        }
        None => {
            fx.opaque = OpaqueEffects {
                memory: true,
                io: true,
                global: true,
            };
        }
    }
    if let Some(local) = operand_local(recv) {
        if let Some(p) = param_index(local) {
            let declared =
                body.locals.iter().find(|l| l.id == local).and_then(|l| {
                    dynamic_receiver_declared_access(cx, tables, l.ty, slot, interface)
                });
            let (read, modify) = match declared {
                Some(Some(ast::Access::Read)) => (true, false),
                _ => (true, true),
            };
            if read {
                fx.reads.insert(ParamPlace {
                    param: p,
                    path: Vec::new(),
                });
            }
            if modify {
                fx.modifies.insert(ParamPlace {
                    param: p,
                    path: Vec::new(),
                });
            }
        }
    }
    for arg in args {
        if let Some(local) = operand_local(arg) {
            if let Some(p) = param_index(local) {
                fx.reads.insert(ParamPlace {
                    param: p,
                    path: Vec::new(),
                });
                fx.modifies.insert(ParamPlace {
                    param: p,
                    path: Vec::new(),
                });
            }
        }
    }
}

/// The conservative fallback for an indirect call whose targets cannot be
/// resolved (or may touch caller memory through their environment): whole
/// read+modify of every parameter operand plus unlocalized opaque effects —
/// the same shape as an unknown direct callee.
fn unknown_closure_fallback(
    args: &[Operand],
    param_index: &impl Fn(LocalId) -> Option<usize>,
    fx: &mut FnEffects,
) {
    fx.opaque = OpaqueEffects {
        memory: true,
        io: true,
        global: true,
    };
    for arg in args.iter() {
        let Some(local) = operand_local(arg) else {
            continue;
        };
        let Some(p) = param_index(local) else {
            continue;
        };
        fx.reads.insert(ParamPlace {
            param: p,
            path: Vec::new(),
        });
        fx.modifies.insert(ParamPlace {
            param: p,
            path: Vec::new(),
        });
    }
}

/// Constructor rvalues whose result is a freshly allocated value.
fn is_ctor_rvalue(rvalue: &Rvalue) -> bool {
    matches!(
        rvalue,
        Rvalue::StructCtor { .. }
            | Rvalue::ArrayCtor { .. }
            | Rvalue::TupleCtor { .. }
            | Rvalue::ClosureCtor { .. }
    )
}

fn operand_local(op: &Operand) -> Option<LocalId> {
    match op {
        Operand::Copy(local) | Operand::Move(local) => Some(*local),
        Operand::Const(_, _) => None,
    }
}

fn rvalue_locals(rvalue: &Rvalue) -> Vec<LocalId> {
    // Phase 54 rev 17 (54-B1): the type split leaves the narrow operand coverage
    // unchanged; widening it is a separate spec change.
    cfg::narrow_rvalue_operands(rvalue)
        .into_iter()
        .filter_map(operand_local)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use resolve::DefId;

    /// A minimal body whose single block holds `stmts`, for the effect-summary tests.
    fn body_with(stmts: Vec<mir::Stmt>) -> mir::MirBody {
        mir::MirBody {
            return_access: None,
            async_task: None,
            read_spans: Default::default(),
            owner: DefId(1),
            key: mir::body_key("test", 0),
            name: "f".to_string(),
            closure: None,
            capture_tys: Vec::new(),
            has_env: false,
            ret: ty::TyId(0),
            arg_count: 0,
            locals: Vec::new(),
            access: Vec::new(),
            blocks: vec![mir::BasicBlock {
                stmts,
                term: mir::Terminator::Unreachable,
            }],
            entry: 0,
        }
    }

    #[test]
    fn a_cancellation_checkpoint_makes_its_body_observable() {
        // Phase 47 §35.2: the recognized checkpoint is the producer of the transitive
        // `CancellationObservable` effect, so a body holding the marker is not the default
        // summary — and a body without one is, which is what makes the pair discriminate.
        let cx = ty::TyCtx::new();
        let tables = ty::TypeTables::default();
        let plain = summarize_body(
            &body_with(Vec::new()),
            &HashMap::new(),
            &HashMap::new(),
            &BTreeSet::new(),
            &BTreeSet::new(),
            &cx,
            &tables,
        );
        assert!(!plain.cancellation_observable);
        assert!(!plain.has_unlocalized_effects());
        let checkpoint = summarize_body(
            &body_with(vec![mir::Stmt::CancelCheck]),
            &HashMap::new(),
            &HashMap::new(),
            &BTreeSet::new(),
            &BTreeSet::new(),
            &cx,
            &tables,
        );
        assert!(checkpoint.cancellation_observable);
        assert!(checkpoint.has_unlocalized_effects());
    }

    #[test]
    fn raw_pointer_operands_reach_the_effect_summary() {
        // A23-02 / RC-04: the effect summary used to hide the operands of
        // `RawRead`/`RawWrite`/`Ptr*`/`Pin`/`MemCopy`/`SliceFromParts` (the
        // operand walker returned nothing for them), so a raw write through a
        // parameter left no trace in the summary. The canonical operand set is
        // now visible: a raw write through parameter 0 records a read of
        // parameters 0 (the address) and 2 (the stored value).
        let cx = ty::TyCtx::new();
        let tables = ty::TypeTables::default();
        let mut body = body_with(vec![mir::Stmt::Assign(
            1,
            mir::Rvalue::RawWrite {
                of: ty::TyId(0),
                addr: mir::Operand::Copy(0),
                value: mir::Operand::Copy(2),
            },
        )]);
        body.arg_count = 3;
        let fx = summarize_body(
            &body,
            &HashMap::new(),
            &HashMap::new(),
            &BTreeSet::new(),
            &BTreeSet::new(),
            &cx,
            &tables,
        );
        let params: BTreeSet<usize> = fx.reads.iter().map(|p| p.param).collect();
        assert_eq!(
            params,
            BTreeSet::from([0, 2]),
            "raw-pointer operands must reach the effect summary"
        );
    }

    #[test]
    fn same_base_same_path_overlaps() {
        let a = AbstractLoc::new(0, vec![DefId(1)]);
        let b = AbstractLoc::new(0, vec![DefId(1)]);
        assert!(overlap(&a, &b));
    }

    #[test]
    fn disjoint_fields_do_not_overlap() {
        let a = AbstractLoc::new(0, vec![DefId(1)]);
        let b = AbstractLoc::new(0, vec![DefId(2)]);
        assert!(!overlap(&a, &b));
    }

    #[test]
    fn prefix_overlaps_whole() {
        let whole = AbstractLoc::new(0, vec![]);
        let field = AbstractLoc::new(0, vec![DefId(1)]);
        assert!(overlap(&whole, &field));
        assert!(overlap(&field, &whole));
    }

    #[test]
    fn different_base_never_overlaps() {
        let a = AbstractLoc::new(0, vec![DefId(1)]);
        let b = AbstractLoc::new(1, vec![DefId(1)]);
        assert!(!overlap(&a, &b));
    }

    #[test]
    fn classify_conflict_truth_table() {
        use ConflictResult::*;
        // (access_write, effect_read, effect_modify) -> result.
        assert_eq!(classify_conflict(false, false, false), NoConflict);
        assert_eq!(classify_conflict(false, true, false), NoConflict);
        assert_eq!(classify_conflict(true, false, false), NoConflict);
        assert_eq!(classify_conflict(false, false, true), ReadWrite);
        assert_eq!(classify_conflict(true, false, true), WriteWrite);
        assert_eq!(classify_conflict(false, true, true), ReadWrite);
        assert_eq!(classify_conflict(true, true, false), ReadWrite);
        assert_eq!(classify_conflict(true, true, true), WriteWrite);
        // Unknown is the conservative fallback token (constructed here so
        // the query surface stays honest even before indirect targets land).
        assert_ne!(Unknown, NoConflict);
    }

    #[test]
    fn opaque_effects_union_and_classify_conservatively() {
        // Phase 47 increment A: unlocalized effects (opaque memory/I/O/global
        // or a transitive cancellation observation) conflict with every access.
        use ConflictResult::*;

        let opaque_memory = FnEffects {
            opaque: OpaqueEffects {
                memory: true,
                io: false,
                global: false,
            },
            ..Default::default()
        };
        assert!(opaque_memory.has_unlocalized_effects());
        assert_eq!(classify_effect_conflict(&opaque_memory, false), Unknown);

        let cancel = FnEffects {
            cancellation_observable: true,
            ..Default::default()
        };
        assert!(cancel.has_unlocalized_effects());
        assert_eq!(classify_effect_conflict(&cancel, true), Unknown);

        // A precise place summary keeps the ordinary classification.
        let mut precise = FnEffects::default();
        precise.modifies.insert(ParamPlace {
            param: 0,
            path: Vec::new(),
        });
        assert!(!precise.has_unlocalized_effects());
        assert_eq!(classify_effect_conflict(&precise, true), WriteWrite);
        assert_eq!(classify_effect_conflict(&precise, false), ReadWrite);

        // Union is monotone in every opaque/cancellation component, so a
        // summary built from a mix stays conservative.
        assert!(precise.union_with(&opaque_memory));
        assert!(precise.opaque.memory);
        assert!(precise.union_with(&cancel));
        assert!(precise.cancellation_observable);
        assert_eq!(classify_effect_conflict(&precise, false), Unknown);
    }

    fn analyze_source(
        text: &str,
    ) -> (
        mir::Mir,
        resolve::ResolveResult,
        crate::mir_escape::EscapeInfo,
        EffectMap,
    ) {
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
        let escape = crate::mir_escape::analyze(&mir.mir);
        let extern_globals: std::collections::BTreeSet<DefId> =
            checked.tables.extern_globals.keys().copied().collect();
        let map = compute_effect_map(
            &mir.mir,
            &escape,
            &extern_globals,
            &checked.cx,
            &checked.tables,
        );
        (mir.mir, resolved, escape, map)
    }

    fn fn_def(defs: &resolve::DefTable, name: &str) -> resolve::DefId {
        defs.iter()
            .find(|d| d.name.as_ref() == name && matches!(d.kind, resolve::DefKind::Fn))
            .expect("function def")
            .id
    }

    #[test]
    fn modifies_records_field_paths() {
        let (_mir, resolved, _escape, map) = analyze_source(
            "struct S { v: i32, name: string, }\n\
             function bump(s: S): void { s.v = 1; }\n",
        );
        let fx = &map.map[&fn_def(&resolved.defs, "bump")];
        assert!(fx.reads.is_empty(), "{fx:?}");
        assert_eq!(fx.modifies.len(), 1, "{fx:?}");
        let place = fx.modifies.iter().next().unwrap();
        assert_eq!(place.param, 0);
        assert_eq!(place.path.len(), 1);
    }

    #[test]
    fn foreign_global_access_contributes_opaque_global() {
        // Phase 49 §2.7/§4.7: reading a foreign global is an unlocalized
        // opaque-global effect, on top of its localized storage read.
        let (_mir, resolved, _escape, map) = analyze_source(
            "@symbol(\"counter\")\n\
             extern(C) let counter: i32;\n\
             function read_counter(): i32 { return counter; }\n",
        );
        let fx = &map.map[&fn_def(&resolved.defs, "read_counter")];
        assert!(
            fx.opaque.global,
            "foreign-global access must contribute OpaqueGlobal: {fx:?}"
        );
        assert!(
            fx.has_unlocalized_effects(),
            "OpaqueGlobal must be unlocalized: {fx:?}"
        );
        assert!(
            !fx.storage.is_empty(),
            "storage read must still be recorded"
        );
    }

    #[test]
    fn effects_propagate_through_calls() {
        let (_mir, resolved, _escape, map) = analyze_source(
            "struct S { v: i32, name: string, }\n\
             function bump(s: S): void { s.v = 1; }\n\
             function outer(s: S): void { bump(s); }\n",
        );
        let bump_fx = map.map[&fn_def(&resolved.defs, "bump")].clone();
        let outer_fx = &map.map[&fn_def(&resolved.defs, "outer")];
        assert_eq!(outer_fx.modifies, bump_fx.modifies);
    }

    #[test]
    fn closure_target_union_is_indexed_per_id() {
        // Phase 23 closure-target union: a lifted closure's summary is
        // indexed by its closure id, carrying the field-precise modify.
        let (_mir, _resolved, _escape, map) = analyze_source(
            "struct P { v: i32, w: i32, }\n\
             function main(): void {\n\
                 let p = P(0, 0);\n\
                 let bump_w = (write t: P) => { t.w = 1; };\n\
                 bump_w(write p);\n\
             }\n",
        );
        assert_eq!(map.closures.len(), 1, "{map:?}");
        let target_fx = map.closures.values().next().unwrap();
        assert_eq!(target_fx.modifies.len(), 1, "{target_fx:?}");
        let place = target_fx.modifies.iter().next().unwrap();
        assert_eq!(place.param, 0);
        assert_eq!(place.path.len(), 1, "field-precise, not whole-value");
    }

    #[test]
    fn closure_effects_propagate_to_the_calling_body() {
        // The transitive half of the union: a body that calls a known closure
        // target carries the target's translated effects, so callers above it
        // resolve through direct-call translation.
        let (_mir, resolved, _escape, map) = analyze_source(
            "struct P { v: i32, w: i32, }\n\
             function wrap(write p: P): void {\n\
                 let bump_w = (write t: P) => { t.w = 1; };\n\
                 bump_w(write p);\n\
             }\n\
             function main(): void {\n\
                 let p = P(0, 0);\n\
                 wrap(write p);\n\
             }\n",
        );
        let wrap_fx = &map.map[&fn_def(&resolved.defs, "wrap")];
        assert_eq!(wrap_fx.modifies.len(), 1, "{wrap_fx:?}");
        let place = wrap_fx.modifies.iter().next().unwrap();
        assert_eq!(place.param, 0);
        assert_eq!(place.path.len(), 1, "field-precise, not whole-value");
        assert!(!wrap_fx.has_unlocalized_effects(), "{wrap_fx:?}");
    }

    #[test]
    fn unresolvable_closure_call_stays_conservative() {
        // A closure arriving as a parameter keeps the unknown fallback: whole
        // read+modify plus unlocalized opaque effects, exactly as an unknown
        // direct callee.
        let (_mir, resolved, _escape, map) = analyze_source(
            "struct P { v: i32, w: i32, }\n\
             function wrap(f: function(write P) -> void, write p: P): void {\n\
                 f(write p);\n\
             }\n\
             function main(): void { }\n",
        );
        let wrap_fx = &map.map[&fn_def(&resolved.defs, "wrap")];
        assert!(wrap_fx.opaque.any(), "{wrap_fx:?}");
        assert!(
            wrap_fx
                .modifies
                .iter()
                .any(|pl| pl.param == 1 && pl.path.is_empty()),
            "whole-value modify on the argument: {wrap_fx:?}"
        );
    }

    #[test]
    fn virtual_call_modifies_the_receiver() {
        // A23-01 / P23.5.3.2: a virtual call's receiver contributes the dispatch
        // contract's declared receiver access to the callee summary. `scale` is
        // `write self`, so `f` must record a modify of its receiver parameter.
        let (_mir, resolved, _escape, map) = analyze_source(
            "class Base { n: i32, virtual function scale(write self): void { self.n = 1; } }\n\
             class Derived extends Base { override function scale(write self): void { self.n = 2; } }\n\
             function f(c: Base): void { c.scale(); }\n",
        );
        let fx = &map.map[&fn_def(&resolved.defs, "f")];
        assert!(
            fx.modifies.iter().any(|pl| pl.param == 0),
            "virtual call must modify the receiver param: {fx:?}"
        );
    }

    #[test]
    fn interface_call_modifies_the_receiver() {
        // A23-01 / P23.5.3.2: same rule for an interface-dispatched call.
        let (_mir, resolved, _escape, map) = analyze_source(
            "interface Shape { function scale(write self): void; }\n\
             class Circle { r: i32, }\n\
             Circle implements Shape { function scale(write self): void { self.r = 1; } }\n\
             function f(s: Shape): void { s.scale(); }\n",
        );
        let fx = &map.map[&fn_def(&resolved.defs, "f")];
        assert!(
            fx.modifies.iter().any(|pl| pl.param == 0),
            "interface call must modify the receiver param: {fx:?}"
        );
    }

    #[test]
    fn fresh_tracks_returned_allocations() {
        let (_mir, resolved, _escape, map) = analyze_source(
            "struct U { name: string, }\n\
             function mk(): U { return U(\"x\"); }\n\
             function id(x: i32): i32 { return x; }\n",
        );
        let mk_fx = &map.map[&fn_def(&resolved.defs, "mk")];
        assert!(!mk_fx.fresh.is_empty(), "{mk_fx:?}");
        let id_fx = &map.map[&fn_def(&resolved.defs, "id")];
        assert!(id_fx.fresh.is_empty(), "{id_fx:?}");
        assert!(id_fx.escapes.contains(&0), "{id_fx:?}");
    }

    #[test]
    fn class_overlap_same_base_related_and_other() {
        let mut cx = ty::TyCtx::new();
        let a = cx.mk(ty::TyKind::Class(
            resolve::DefId(1),
            ty::GenericArgs::types_only(Vec::new()),
        ));
        let b = cx.mk(ty::TyKind::Class(
            resolve::DefId(2),
            ty::GenericArgs::types_only(Vec::new()),
        ));
        let a2 = cx.mk(ty::TyKind::Class(
            resolve::DefId(1),
            ty::GenericArgs::types_only(Vec::new()),
        ));
        let prim = cx.mk(ty::TyKind::Bool);
        let base: HashMap<DefId, DefId> = HashMap::from([(resolve::DefId(2), resolve::DefId(1))]);
        // Same class overlaps (interning canonicalizes, but the rule holds
        // either way).
        assert!(class_overlap(&cx, &base, a, a2));
        // Subclass related in both directions (upcast preserves identity).
        assert!(class_overlap(&cx, &base, a, b));
        assert!(class_overlap(&cx, &base, b, a));
        // Unrelated without a chain entry.
        assert!(!class_overlap(&cx, &HashMap::new(), a, b));
        // Non-class types never overlap as handles.
        assert!(!class_overlap(&cx, &base, a, prim));
        assert!(!class_overlap(&cx, &base, prim, prim));
    }

    #[test]
    fn storage_effects_are_derived_from_the_body() {
        // Phase 45 frozen decision 7 / increment 10 (E4506): a function's
        // summary carries `Read/Write(StorageId)` derived from its body's
        // load and store over the global — never declared in source.
        let (_mir, resolved, _escape, map) = analyze_source(
            "let counter: i32 = 0;\n\
             function bump(): void { counter += 1; }\n\
             function observe(): i32 { return counter; }\n",
        );
        let counter = resolved
            .defs
            .iter()
            .find(|d| d.name.as_ref() == "counter")
            .expect("counter def")
            .id;
        let target = ReadTarget::Global(counter);
        let bump_fx = &map.map[&fn_def(&resolved.defs, "bump")];
        assert!(
            bump_fx.storage.contains(&StorageEffect {
                target,
                kind: StorageEffectKind::Write
            }),
            "{:?}",
            bump_fx.storage
        );
        assert!(
            bump_fx.storage.contains(&StorageEffect {
                target,
                kind: StorageEffectKind::Read
            }),
            "{:?}",
            bump_fx.storage
        );
        let observe_fx = &map.map[&fn_def(&resolved.defs, "observe")];
        assert_eq!(
            observe_fx.storage.iter().collect::<Vec<_>>(),
            vec![&StorageEffect {
                target,
                kind: StorageEffectKind::Read
            }],
            "a read-only body contributes only Read(StorageId)"
        );
    }
    #[test]
    fn scalar_write_assignments_modify_the_formal() {
        let (_, resolved, _, map) = analyze_source("function bump(write x:usize):void { x=x+1; }");
        let fx = &map.map[&fn_def(&resolved.defs, "bump")];
        assert!(
            fx.modifies.contains(&ParamPlace {
                param: 0,
                path: Vec::new()
            }),
            "{fx:?}"
        );
        assert!(!fx.preserves_index_bounds());
    }

    #[test]
    fn opaque_effects_survive_multiple_no_argument_wrappers() {
        let (_, resolved, _, map)=analyze_source(
            "extern(native) function raw():void; function inner():void{raw();} function outer():void{inner();}",
        );
        let fx = &map.map[&fn_def(&resolved.defs, "outer")];
        assert!(
            fx.opaque.memory && fx.opaque.io && fx.opaque.global,
            "{fx:?}"
        );
        assert!(!fx.preserves_index_bounds());
    }

    #[test]
    fn non_parameter_effects_translate_without_actual_arguments() {
        let mut callee = FnEffects::default();
        callee.opaque.memory = true;
        callee.cancellation_observable = true;
        callee
            .storage
            .insert(StorageEffect::write(ReadTarget::Global(DefId(0))));
        let mut caller = FnEffects::default();
        translate_callee_effects(&callee, &[], &|_| None, &mut caller);
        assert!(caller.opaque.memory && caller.cancellation_observable);
        assert_eq!(caller.storage, callee.storage);
        assert!(!caller.preserves_index_bounds());
        assert!(FnEffects::default().preserves_index_bounds());
    }
}
