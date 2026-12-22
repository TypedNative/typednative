//! Move checking over MIR (Phase 9, MIR-based; Phase 28 increment I1).
//!
//! Forward ownership dataflow over the MIR control-flow graph. Since Phase 28
//! I1 the state is keyed by **move path** (`MovePath`: a base local plus a
//! field projection), so a sub-place can move independently of its aggregate.
//! Whole-local behavior is preserved: with empty projections the path-keyed
//! lattice is exactly the previous `LocalId`-keyed state.
//!
//! Phase 28 I2 adds partial field moves (`Rvalue::MoveField`), field reads of a
//! moved sub-place (E2507), whole-aggregate use while partially moved (E2508),
//! and reinitialization of a moved sub-place (I4).

use std::collections::{HashMap, HashSet};

use diag::{Diagnostic, Label};
use mir::{BlockId, LocalId, Mir, Operand, ReadTarget, Rvalue, Stmt, Terminator, VariantRef};
use resolve::{DefId, DefTable};
use span::Span;
use ty::{CheckResult, TyId};

use crate::cfg;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum OwnState {
    Init,
    Moved,
    MaybeMoved,
}

impl OwnState {
    fn join(self, other: OwnState) -> OwnState {
        if self == other {
            self
        } else {
            OwnState::MaybeMoved
        }
    }
}

/// A move path: a base local plus a projection of sub-places (Phase 28 §3
/// `MovePath = { base, path }`). An empty `path` is the whole local,
/// preserving Phase 9's whole-local granularity. A projection step is a
/// struct field or an enum/`Result`/`Optional` payload field (Phase 28 I7).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct MovePath {
    pub base: LocalId,
    pub path: Vec<Projection>,
}

/// One projection step of a [`MovePath`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Projection {
    /// A struct field.
    Field(DefId),
    /// A payload field of an enum/`Result`/`Optional` variant (Phase 28 I7).
    Payload { variant: VariantRef, index: u32 },
    /// A fixed-array element at a compile-time index (Phase 54 §2.7 item 2).
    Index(u64),
}

impl MovePath {
    fn whole(base: LocalId) -> MovePath {
        MovePath {
            base,
            path: Vec::new(),
        }
    }
}

/// Per-sub-place ownership state. Only non-`Init` entries are stored, so an
/// empty map is "every path initialized".
#[derive(Clone, PartialEq, Eq, Debug, Default)]
struct State {
    map: HashMap<MovePath, OwnState>,
}

impl State {
    fn get(&self, path: &MovePath) -> OwnState {
        self.map.get(path).copied().unwrap_or(OwnState::Init)
    }

    fn set(&mut self, path: MovePath, state: OwnState) {
        if state == OwnState::Init {
            self.map.remove(&path);
        } else {
            self.map.insert(path, state);
        }
    }

    /// Drops every entry for `base` (whole local and all sub-places).
    fn clear(&mut self, base: LocalId) {
        self.map.retain(|path, _| path.base != base);
    }

    /// The joined state of every non-empty sub-path of `base`, if any is
    /// tracked. `None` means no sub-place is known to be moved.
    fn descendant_state(&self, base: LocalId) -> Option<OwnState> {
        let mut found: Option<OwnState> = None;
        for (path, state) in &self.map {
            if path.base == base && !path.path.is_empty() {
                found = Some(match found {
                    Some(prev) => prev.join(*state),
                    None => *state,
                });
            }
        }
        found
    }

    /// Pointwise least-upper-bound of two states (`Init` is the bottom).
    fn join(&self, other: &State) -> State {
        let mut keys: HashSet<&MovePath> = self.map.keys().collect();
        keys.extend(other.map.keys());
        let mut out = State::default();
        for key in keys {
            let joined = self.get(key).join(other.get(key));
            if joined != OwnState::Init {
                out.map.insert(key.clone(), joined);
            }
        }
        out
    }
}

/// Checks ownership for every MIR body; returns diagnostics.
///
/// `defs` names the field projections of a sub-place so a diagnostic can print
/// the place (`o.a`) instead of only its base binding (`o`).
pub fn check_ownership(mir: &Mir, check: &CheckResult, defs: &DefTable) -> Vec<Diagnostic> {
    check_ownership_except(mir, check, defs, &Default::default())
}

/// Skip only validated clean bodies. Global summaries still see the full program.
#[allow(clippy::too_many_arguments)]
pub fn check_ownership_except(
    mir: &Mir,
    check: &CheckResult,
    defs: &DefTable,
    clean: &std::collections::HashSet<String>,
) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    for body in &mir.bodies {
        if clean.contains(&body.name) {
            continue;
        }
        diag::cancel::checkpoint();
        check_body(body, check, defs, &mut errors);
    }
    errors
}

fn check_body(
    body: &mir::MirBody,
    check: &CheckResult,
    defs: &DefTable,
    errors: &mut Vec<Diagnostic>,
) {
    let block_count = body.blocks.len();
    let local_ty: HashMap<LocalId, TyId> = body.locals.iter().map(|l| (l.id, l.ty)).collect();
    let local_span: HashMap<LocalId, Span> = body.locals.iter().map(|l| (l.id, l.span)).collect();
    let local_name: HashMap<LocalId, String> = body
        .locals
        .iter()
        .map(|l| (l.id, l.name.to_string()))
        .collect();
    let locals_copy = |local: LocalId| -> bool {
        local_ty
            .get(&local)
            .map(|t| ty::is_copy(check, *t))
            .unwrap_or(false)
    };
    let predecessors = predecessor_map(body);

    // A block's state is `None` until the fixpoint reaches it. `None` is the
    // bottom of the block lattice and the identity of `join`: joining an
    // unreached predecessor with a state yields that state. Before A09-09 the
    // accumulator started as the initial all-`Init` state, so
    // `join(Init, Moved)` collapsed a definitely-moved value to `MaybeMoved`
    // and every use after a block edge became E0803.
    let mut in_state: Vec<Option<State>> = vec![None; block_count];
    let mut out_state: Vec<Option<State>> = vec![None; block_count];

    // CR-analyses-01: run the fixpoint without emitting diagnostics. Emitting
    // inside the loop re-reports every finding once per round (and once per
    // block visit), so a single use-after-move produced two E0801s.
    let mut changed = true;
    let mut sink: Vec<Diagnostic> = Vec::new();
    // The fixpoint never reports; a use-site span is only meaningful for the
    // reporting pass below.
    let no_uses: HashMap<LocalId, Span> = HashMap::new();
    // A09-02: lowering records the source span of a move as a read span at the
    // move point; collect it once so a use-after-move can point back at the move.
    let move_sites = move_sites(body);
    while changed {
        diag::cancel::checkpoint();
        changed = false;
        for b in 0..block_count {
            let mut entry: Option<State> = None;
            for &pred in &predecessors[b] {
                if let Some(pred_out) = &out_state[pred as usize] {
                    entry = Some(match entry {
                        Some(acc) => acc.join(pred_out),
                        None => pred_out.clone(),
                    });
                }
            }
            // The entry block has no predecessor; it starts from the initial
            // state (every local `Init`). A block with no reached predecessor is
            // unreachable and stays bottom.
            let entry = match entry {
                Some(entry) => entry,
                None if b == body.entry as usize => State::default(),
                None => continue,
            };
            let mut state = entry.clone();
            sink.clear();
            let spans = Spans {
                decls: &local_span,
                uses: &no_uses,
                names: &local_name,
                moves: &move_sites,
                defs,
            };
            let stmts = &body.blocks[b].stmts;
            for (i, stmt) in stmts.iter().enumerate() {
                diag::cancel::checkpoint();
                if is_replaced_read(stmts, i) {
                    transfer_replaced_read(stmt, &mut state, &spans, &mut sink);
                } else {
                    transfer(stmt, &mut state, &locals_copy, &spans, &mut sink);
                }
            }
            transfer_term(
                &body.blocks[b].term,
                &mut state,
                &locals_copy,
                &spans,
                &mut sink,
            );
            if Some(&entry) != in_state[b].as_ref() || Some(&state) != out_state[b].as_ref() {
                in_state[b] = Some(entry);
                out_state[b] = Some(state);
                changed = true;
            }
        }
    }

    // Report once per block, from the converged entry state, so each finding is
    // emitted exactly once.
    for (b, block) in body.blocks.iter().enumerate() {
        diag::cancel::checkpoint();
        // Unreachable blocks keep the pre-fix reporting behavior: they are
        // walked from the initial state rather than skipped.
        let mut state = in_state[b].clone().unwrap_or_default();
        for (i, stmt) in block.stmts.iter().enumerate() {
            diag::cancel::checkpoint();
            let uses = point_uses(body, (b as u32, i as u32));
            let spans = Spans {
                decls: &local_span,
                uses: &uses,
                names: &local_name,
                moves: &move_sites,
                defs,
            };
            if is_replaced_read(&block.stmts, i) {
                transfer_replaced_read(stmt, &mut state, &spans, errors);
            } else {
                transfer(stmt, &mut state, &locals_copy, &spans, errors);
            }
        }
        let uses = point_uses(body, (b as u32, block.stmts.len() as u32));
        let spans = Spans {
            decls: &local_span,
            uses: &uses,
            names: &local_name,
            moves: &move_sites,
            defs,
        };
        transfer_term(&block.term, &mut state, &locals_copy, &spans, errors);
    }
}

/// The use-site spans recorded for `point` (`(block, statement index)`), keyed
/// by the local they read. Lowering records these in `MirBody::read_spans`
/// (Phase 45); ownership reuses them so a diagnostic can point at the use.
fn point_uses(body: &mir::MirBody, point: (u32, u32)) -> HashMap<LocalId, Span> {
    let mut uses = HashMap::new();
    if let Some(reads) = body.read_spans.get(&point) {
        for (target, span) in reads {
            if let ReadTarget::Local(local) = target {
                if span.lo < span.hi {
                    uses.entry(*local).or_insert(*span);
                }
            }
        }
    }
    uses
}

/// The move site of each whole-local move (`Rvalue::Use(Operand::Move(local))`),
/// from the read span lowering records at the move point (A09-02). The first
/// move wins; a later use-after-move can still point back at the move.
fn move_sites(body: &mir::MirBody) -> HashMap<LocalId, Span> {
    let mut out = HashMap::new();
    for (b, block) in body.blocks.iter().enumerate() {
        diag::cancel::checkpoint();
        for (i, stmt) in block.stmts.iter().enumerate() {
            diag::cancel::checkpoint();
            let Stmt::Assign(_, Rvalue::Use(Operand::Move(src))) = stmt else {
                continue;
            };
            if let Some(span) = point_uses(body, (b as u32, i as u32)).get(src).copied() {
                out.entry(*src).or_insert(span);
            }
        }
    }
    out
}

/// Source spans and display names for ownership diagnostics.
///
/// `decls` is the local table's declaration spans; `uses` is the read spans for
/// the program point being transferred. A use-after-move points at the use and
/// names the binding, instead of pointing at the declaration and naming `%N`
/// (A40-12).
struct Spans<'a> {
    decls: &'a HashMap<LocalId, Span>,
    uses: &'a HashMap<LocalId, Span>,
    names: &'a HashMap<LocalId, String>,
    /// The span of the move that made `local` moved, when the MIR recorded it.
    moves: &'a HashMap<LocalId, Span>,
    /// Names the field steps of a sub-place (`o.a`, `o.inner.a`).
    defs: &'a DefTable,
}

impl Spans<'_> {
    /// The declaration span of `local` (the pre-A40-12 behavior).
    fn decl(&self, local: LocalId) -> Span {
        self.decls.get(&local).copied().unwrap_or_else(dummy_span)
    }

    /// The span of this use of `local`; its declaration when the point has no
    /// recorded read of it.
    fn use_site(&self, local: LocalId) -> Span {
        self.uses
            .get(&local)
            .copied()
            .unwrap_or_else(|| self.decl(local))
    }

    /// The span of the move that made `local` moved, when lowering recorded it.
    fn move_site(&self, local: LocalId) -> Option<Span> {
        self.moves.get(&local).copied().filter(|s| s.lo < s.hi)
    }

    /// The binding's name, or the MIR local for a compiler temporary.
    /// The user-level name of a local, or `None` for a compiler temporary.
    /// Never the MIR spelling `%3` (A50-owning-storage-10): a diagnostic must
    /// not cite a number the source never contains.
    fn name(&self, local: LocalId) -> Option<String> {
        match self.names.get(&local) {
            Some(name) if !name.starts_with('$') => Some(name.clone()),
            _ => None,
        }
    }

    /// The display name of a place: the binding, then each named field step
    /// (`o.a`, `o.inner.a`). A projection step with no user-level name (an enum
    /// payload, a tuple/array index) ends the path: the message keeps the
    /// longer prefix the model names and never invents a spelling.
    fn place(&self, base: LocalId, path: &[Projection]) -> String {
        let mut out = self
            .name(base)
            .unwrap_or_else(|| "a temporary value".to_string());
        for step in path {
            match step {
                Projection::Field(field) => {
                    out.push('.');
                    out.push_str(self.defs.get(*field).name.as_ref());
                }
                Projection::Payload { .. } | Projection::Index(_) => break,
            }
        }
        out
    }
}

fn predecessor_map(body: &mir::MirBody) -> Vec<Vec<BlockId>> {
    let mut preds: Vec<Vec<BlockId>> = vec![Vec::new(); body.blocks.len()];
    for (b, block) in body.blocks.iter().enumerate() {
        diag::cancel::checkpoint();
        for succ in cfg::successors(block) {
            preds[succ as usize].push(b as BlockId);
        }
    }
    preds
}

/// The base-local state only: checks that the aggregate itself is not moved,
/// without treating a moved sibling field as an error. Used for a field read or
/// a field write, where a different sub-place may be moved legally.
/// The read of a store's replaced value (P16.5.2b): `temp = field` directly followed
/// by `DropOld(temp)`. The value is read only to be dropped under the field's flag,
/// so a field moved out on the path that reaches the store is not a use here.
fn is_replaced_read(stmts: &[Stmt], i: usize) -> bool {
    matches!(
        stmts.get(i),
        Some(Stmt::Assign(temp, Rvalue::Field(Operand::Copy(_), _, _)))
            if matches!(stmts.get(i + 1), Some(Stmt::DropOld(old)) if old == temp)
    )
}

/// Transfers a replaced-value read: only the aggregate itself must be live.
fn transfer_replaced_read(
    stmt: &Stmt,
    state: &mut State,
    spans: &Spans,
    errors: &mut Vec<Diagnostic>,
) {
    if let Stmt::Assign(temp, Rvalue::Field(Operand::Copy(base), _, _)) = stmt {
        read_base_only(*base, state, spans, errors);
        state.clear(*temp);
    }
}

fn read_base_only(local: LocalId, state: &State, spans: &Spans, errors: &mut Vec<Diagnostic>) {
    match state.get(&MovePath::whole(local)) {
        OwnState::Init => {}
        OwnState::Moved => errors.push(moved_error(local, spans, "use of moved value", "E0801")),
        OwnState::MaybeMoved => errors.push(moved_error(
            local,
            spans,
            "use of possibly-moved value",
            "E0803",
        )),
    }
}

fn read_whole(local: LocalId, state: &State, spans: &Spans, errors: &mut Vec<Diagnostic>) {
    match state.get(&MovePath::whole(local)) {
        OwnState::Init => {
            // Invariant 6 (Phase 28 §6): the aggregate as a whole may not be
            // used while a sub-place is moved.
            if state.descendant_state(local).is_some() {
                errors.push(path_error(
                    local,
                    &[],
                    spans,
                    "use of a partially moved aggregate",
                    "E2508",
                ));
            }
        }
        OwnState::Moved => errors.push(moved_error(local, spans, "use of moved value", "E0801")),
        OwnState::MaybeMoved => errors.push(moved_error(
            local,
            spans,
            "use of possibly-moved value",
            "E0803",
        )),
    }
}

fn read_subplace(
    base: LocalId,
    path: &[Projection],
    state: &State,
    spans: &Spans,
    errors: &mut Vec<Diagnostic>,
) {
    // The base must still be a valid aggregate; reads of a *different* field
    // are unaffected by a moved sibling (checked by `read_whole`), but a read
    // of the moved sub-place itself is E2507.
    let full = MovePath {
        base,
        path: path.to_vec(),
    };
    match state.get(&full) {
        OwnState::Init => {}
        OwnState::Moved => errors.push(path_error(
            base,
            path,
            spans,
            "use of a moved field",
            "E2507",
        )),
        OwnState::MaybeMoved => errors.push(path_error(
            base,
            path,
            spans,
            "use of a possibly-moved field",
            "E2507",
        )),
    }
}

fn move_local(
    local: LocalId,
    state: &mut State,
    is_copy: &impl Fn(LocalId) -> bool,
    spans: &Spans,
    errors: &mut Vec<Diagnostic>,
) {
    if is_copy(local) {
        return;
    }
    match state.get(&MovePath::whole(local)) {
        OwnState::Init => {
            if state.descendant_state(local).is_some() {
                errors.push(path_error(
                    local,
                    &[],
                    spans,
                    "use of a partially moved aggregate",
                    "E2508",
                ));
            } else {
                state.clear(local);
                state.set(MovePath::whole(local), OwnState::Moved);
            }
        }
        OwnState::Moved => errors.push(moved_error(local, spans, "use of moved value", "E0801")),
        OwnState::MaybeMoved => errors.push(moved_error(
            local,
            spans,
            "use of possibly-moved value",
            "E0803",
        )),
    }
}

fn moved_error(local: LocalId, spans: &Spans, message: &str, code: &str) -> Diagnostic {
    // A moved temporary has no source name, so the message says only what
    // happened; the spans carry the location (A50-owning-storage-10).
    let message = match spans.name(local) {
        Some(name) => format!("{message} `{name}`"),
        None => message.to_string(),
    };
    let mut diagnostic =
        Diagnostic::error(code, message.clone()).with_primary(spans.use_site(local), message);
    if let Some(span) = spans.move_site(local) {
        diagnostic
            .labels
            .push(Label::secondary(span).with_text("value moved here"));
    }
    diagnostic
}

/// A sub-place diagnostic names the projected place and points at the root
/// local's use when the program point records one (A40-12; extended to
/// E2507/E2508 here). No per-field span exists in MIR (the HIR field nodes carry
/// none), so the primary span stays on the base local's read site or its
/// declaration; the message carries the field path.
fn path_error(
    local: LocalId,
    path: &[Projection],
    spans: &Spans,
    message: &str,
    code: &str,
) -> Diagnostic {
    Diagnostic::error(code, format!("{message} `{}`", spans.place(local, path)))
        .with_primary(spans.use_site(local), message.to_string())
}

fn transfer(
    stmt: &Stmt,
    state: &mut State,
    is_copy: &impl Fn(LocalId) -> bool,
    spans: &Spans,
    errors: &mut Vec<Diagnostic>,
) {
    match stmt {
        Stmt::Assign(local, rvalue) => {
            transfer_rvalue(rvalue, state, is_copy, spans, errors);
            // Assignment re-initializes the whole local (and any sub-places).
            state.clear(*local);
        }
        Stmt::StoreField { base, field, value } => {
            // Re-initialization (I4): writing a sub-place re-initializes it,
            // and a moved sibling does not block the write.
            read_base_only(*base, state, spans, errors);
            transfer_operand(value, state, is_copy, spans, errors);
            state.set(
                MovePath {
                    base: *base,
                    path: vec![Projection::Field(*field)],
                },
                OwnState::Init,
            );
        }
        Stmt::StoreTupleField { base, index, value } => {
            read_base_only(*base, state, spans, errors);
            transfer_operand(value, state, is_copy, spans, errors);
            state.set(
                MovePath {
                    base: *base,
                    path: vec![Projection::Index(*index as u64)],
                },
                OwnState::Init,
            );
        }
        Stmt::StoreEnv { value, .. } | Stmt::AsyncScopeExit(value) | Stmt::AsyncSpawn(value) => {
            transfer_operand(value, state, is_copy, spans, errors);
        }
        Stmt::GlobalStore { value, .. } => {
            transfer_operand(value, state, is_copy, spans, errors);
        }
        Stmt::StaticStore { value, .. } => {
            transfer_operand(value, state, is_copy, spans, errors);
        }
        Stmt::Drop(local)
        | Stmt::DropOld(local)
        | Stmt::ReadAccess(local, _)
        | Stmt::WriteAccess(local, _) => {
            read_whole(*local, state, spans, errors);
        }
        // A guarded drop reads only its flag: the value may legitimately have
        // been moved on the path where the flag is false.
        Stmt::DropIfFlag { flag, .. } => {
            read_whole(*flag, state, spans, errors);
        }
        Stmt::StorageLive(_)
        | Stmt::StorageDead(_)
        | Stmt::EndAccess(_)
        | Stmt::Alloc { .. }
        | Stmt::ResolveStorage(_, _)
        | Stmt::RegionEnter
        | Stmt::RegionExit
        | Stmt::ParallelEnter { .. }
        | Stmt::ParallelExit
        | Stmt::ScopeEnd(_)
        | Stmt::ParallelNode { .. }
        | Stmt::ParallelPhase
        | Stmt::Spawn { .. }
        | Stmt::CancelCheck
        | Stmt::Loc(..)
        | Stmt::BeginLoan(_)
        | Stmt::Nop => {}
    }
}

fn transfer_term(
    term: &Terminator,
    state: &mut State,
    is_copy: &impl Fn(LocalId) -> bool,
    spans: &Spans,
    errors: &mut Vec<Diagnostic>,
) {
    match term {
        Terminator::Branch { cond, .. } => transfer_operand(cond, state, is_copy, spans, errors),
        Terminator::Return(Some(op)) => transfer_operand(op, state, is_copy, spans, errors),
        _ => {}
    }
}

fn transfer_operand(
    op: &Operand,
    state: &mut State,
    is_copy: &impl Fn(LocalId) -> bool,
    spans: &Spans,
    errors: &mut Vec<Diagnostic>,
) {
    match op {
        Operand::Copy(local) => read_whole(*local, state, spans, errors),
        Operand::Move(local) => move_local(*local, state, is_copy, spans, errors),
        Operand::Const(_, _) => {}
    }
}

fn transfer_rvalue(
    rvalue: &Rvalue,
    state: &mut State,
    is_copy: &impl Fn(LocalId) -> bool,
    spans: &Spans,
    errors: &mut Vec<Diagnostic>,
) {
    // A bare field read is a sub-place access: the base aggregate must be live,
    // and reading a moved *sibling* is fine (only the read field is checked).
    if let Rvalue::Field(Operand::Copy(base), field, _) = rvalue {
        read_base_only(*base, state, spans, errors);
        read_subplace(*base, &[Projection::Field(*field)], state, spans, errors);
        return;
    }
    // A partial field move consumes exactly the projected sub-place.
    if let Rvalue::MoveField {
        base: Operand::Copy(base),
        path,
        ..
    } = rvalue
    {
        read_base_only(*base, state, spans, errors);
        let moved = MovePath {
            base: *base,
            path: path.iter().copied().map(Projection::Field).collect(),
        };
        match state.get(&moved) {
            OwnState::Init => state.set(moved, OwnState::Moved),
            OwnState::Moved => errors.push(path_error(
                *base,
                &moved.path,
                spans,
                "use of a moved field",
                "E2507",
            )),
            OwnState::MaybeMoved => errors.push(path_error(
                *base,
                &moved.path,
                spans,
                "use of a possibly-moved field",
                "E2507",
            )),
        }
        return;
    }
    // A pattern-level payload move consumes exactly the payload sub-place
    // (Phase 28 I7 / Phase 46 pattern-level `move`). The source payload field is
    // neutralized by codegen, so the aggregate's tag-directed drop glue drops
    // only still-owned fields; the other variants' payloads are unaffected.
    if let Rvalue::MovePayload {
        base: Operand::Copy(base),
        variant,
        index,
        ..
    } = rvalue
    {
        read_base_only(*base, state, spans, errors);
        let moved = MovePath {
            base: *base,
            path: vec![Projection::Payload {
                variant: *variant,
                index: *index,
            }],
        };
        match state.get(&moved) {
            OwnState::Init => state.set(moved, OwnState::Moved),
            OwnState::Moved => errors.push(path_error(
                *base,
                &moved.path,
                spans,
                "use of a moved field",
                "E2507",
            )),
            OwnState::MaybeMoved => errors.push(path_error(
                *base,
                &moved.path,
                spans,
                "use of a possibly-moved field",
                "E2507",
            )),
        }
        return;
    }
    // A fixed-array element partial move consumes exactly the element sub-place
    // (Phase 54 §2.7 item 2). The source element is neutralized by codegen, so
    // the array's type-directed drop glue cannot drop the moved value twice.
    if let Rvalue::MoveIndex {
        base: Operand::Copy(base),
        index,
        ..
    } = rvalue
    {
        read_base_only(*base, state, spans, errors);
        let moved = MovePath {
            base: *base,
            path: vec![Projection::Index(*index)],
        };
        match state.get(&moved) {
            OwnState::Init => state.set(moved, OwnState::Moved),
            OwnState::Moved => errors.push(path_error(
                *base,
                &moved.path,
                spans,
                "use of a moved element",
                "E2507",
            )),
            OwnState::MaybeMoved => errors.push(path_error(
                *base,
                &moved.path,
                spans,
                "use of a possibly-moved element",
                "E2507",
            )),
        }
        return;
    }
    // Reading a payload is a sub-place access: a sibling variant's payload is
    // unaffected by a moved payload, and re-reading the moved payload itself is
    // E2507 (Phase 28 I7).
    if let Rvalue::Payload {
        value: Operand::Copy(base),
        variant,
        index,
        ..
    } = rvalue
    {
        read_base_only(*base, state, spans, errors);
        read_subplace(
            *base,
            &[Projection::Payload {
                variant: *variant,
                index: *index,
            }],
            state,
            spans,
            errors,
        );
        return;
    }
    // A tag test reads only the aggregate's discriminant, which stays valid
    // after a payload is moved (Phase 28 I7); a *wholly* moved aggregate is
    // still rejected by `read_base_only`.
    if let Rvalue::HasVariant {
        value: Operand::Copy(base),
        ..
    } = rvalue
    {
        read_base_only(*base, state, spans, errors);
        return;
    }
    // Phase 54 rev 17 (54-B1): the type split leaves the narrow operand coverage
    // unchanged; widening it is a separate spec change.
    for op in cfg::narrow_rvalue_operands(rvalue) {
        transfer_operand(op, state, is_copy, spans, errors);
    }
}

fn dummy_span() -> Span {
    Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_join_is_per_path() {
        let a = MovePath {
            base: 0,
            path: vec![Projection::Field(DefId(1))],
        };
        let b = MovePath {
            base: 0,
            path: vec![Projection::Field(DefId(2))],
        };
        let mut left = State::default();
        left.set(a.clone(), OwnState::Moved);
        let mut right = State::default();
        right.set(a.clone(), OwnState::Moved);
        right.set(b.clone(), OwnState::MaybeMoved);
        let joined = left.join(&right);
        assert_eq!(joined.get(&a), OwnState::Moved);
        assert_eq!(joined.get(&b), OwnState::MaybeMoved);

        // Disagreement on one path becomes `MaybeMoved` without affecting the
        // agreed path.
        let mut right2 = State::default();
        right2.set(a.clone(), OwnState::Init);
        let joined2 = left.join(&right2);
        assert_eq!(joined2.get(&a), OwnState::MaybeMoved);
    }

    #[test]
    fn descendant_state_is_the_join_of_subpaths() {
        let mut state = State::default();
        state.set(
            MovePath {
                base: 3,
                path: vec![Projection::Field(DefId(1))],
            },
            OwnState::Moved,
        );
        assert_eq!(state.descendant_state(3), Some(OwnState::Moved));
        assert_eq!(state.descendant_state(4), None);

        state.set(
            MovePath {
                base: 3,
                path: vec![Projection::Field(DefId(2))],
            },
            OwnState::MaybeMoved,
        );
        assert_eq!(state.descendant_state(3), Some(OwnState::MaybeMoved));
    }

    #[test]
    fn clearing_a_base_drops_whole_and_subpath_entries() {
        let mut state = State::default();
        state.set(MovePath::whole(1), OwnState::Moved);
        state.set(
            MovePath {
                base: 1,
                path: vec![Projection::Field(DefId(1))],
            },
            OwnState::Moved,
        );
        state.set(
            MovePath {
                base: 2,
                path: vec![Projection::Field(DefId(1))],
            },
            OwnState::Moved,
        );
        state.clear(1);
        assert_eq!(state.get(&MovePath::whole(1)), OwnState::Init);
        assert_eq!(state.descendant_state(1), None);
        assert_eq!(state.descendant_state(2), Some(OwnState::Moved));
    }

    #[test]
    fn payload_projection_is_a_distinct_subpath() {
        // Phase 28 I7: an enum payload sub-place is keyed distinctly from a
        // struct field with the same `DefId`, and either marks the base as
        // partially moved.
        let payload = MovePath {
            base: 5,
            path: vec![Projection::Payload {
                variant: VariantRef::User(DefId(9)),
                index: 0,
            }],
        };
        let field = MovePath {
            base: 5,
            path: vec![Projection::Field(DefId(9))],
        };
        let mut state = State::default();
        state.set(payload.clone(), OwnState::Moved);
        assert_eq!(state.get(&payload), OwnState::Moved);
        assert_eq!(state.get(&field), OwnState::Init);
        assert_eq!(state.descendant_state(5), Some(OwnState::Moved));
    }

    #[test]
    fn reading_a_moved_payload_reports_e2507() {
        let projection = Projection::Payload {
            variant: VariantRef::ResultOk,
            index: 0,
        };
        let mut state = State::default();
        state.set(
            MovePath {
                base: 2,
                path: vec![projection],
            },
            OwnState::Moved,
        );
        let mut errors = Vec::new();
        let decls = HashMap::new();
        let uses = HashMap::new();
        let names = HashMap::new();
        let moves = HashMap::new();
        let defs = DefTable::default();
        let spans = Spans {
            decls: &decls,
            uses: &uses,
            names: &names,
            moves: &moves,
            defs: &defs,
        };
        read_subplace(2, &[projection], &state, &spans, &mut errors);
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].code, "E2507");
    }

    /// The MIR-lowering and ownership diagnostics of a lowered snippet
    /// (Phase 28 I7 tests). Parse features enable `--partial-moves`.
    fn lower_diagnostics(text: &str) -> (Vec<Diagnostic>, Vec<Diagnostic>) {
        let mut sm = span::SourceMap::new();
        let src = sm.add("t.tn", text);
        let parsed = parser::parse_with(
            &sm,
            src,
            parser::ParseFeatures {
                partial_moves: true,
            },
        );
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
        let lowered = mir::lower(
            &hir,
            &mut checked.cx,
            &instances,
            &methods,
            &mut checked.tables,
            &mut checked.struct_instances,
            &resolved.defs,
            true,
        );
        let ownership = check_ownership(&lowered.mir, &checked, &resolved.defs);
        (lowered.errors, ownership)
    }

    fn ownership_diagnostics(text: &str) -> Vec<Diagnostic> {
        lower_diagnostics(text).1
    }

    fn ownership_codes(text: &str) -> Vec<String> {
        ownership_diagnostics(text)
            .into_iter()
            .map(|d| d.code)
            .collect()
    }

    #[test]
    fn use_after_move_points_at_the_use_and_names_the_binding() {
        // A40-12: the diagnostic used to point at the `let move owner = u`
        // declaration and name the MIR local (`%N`). It must point at the use
        // and name the binding.
        let text = "struct User { name: i32, f: function(i32) -> i32 }\n\
                    function f(move u: User): void {\n\
                        let move owner = u;\n\
                        print(owner.name);\n\
                        print(u.name);\n\
                    }";
        let diagnostics = ownership_diagnostics(text);
        let errors: Vec<_> = diagnostics.iter().filter(|d| d.code == "E0801").collect();
        assert_eq!(errors.len(), 1, "{diagnostics:?}");
        assert_eq!(errors[0].message, "use of moved value `u`");
        let primary = errors[0]
            .labels
            .iter()
            .find(|l| l.primary)
            .expect("primary");
        let use_at = text.rfind("print(u.name)").expect("last use") + "print(".len();
        assert_eq!(primary.span.lo.0 as usize, use_at);
        assert_eq!(primary.span.hi.0 as usize, use_at + 1);
        // A09-02: the secondary label points at the move that consumed `u`.
        let secondary = errors[0]
            .labels
            .iter()
            .find(|l| !l.primary)
            .expect("move label");
        let move_at = text.find("let move owner = u").expect("move") + "let move owner = ".len();
        assert_eq!(secondary.span.lo.0 as usize, move_at);
        assert_eq!(secondary.span.hi.0 as usize, move_at + 1);
    }

    #[test]
    fn partially_moved_aggregate_names_the_binding_and_points_at_the_use() {
        // A40-12 extended (piece 1): `path_error` used the MIR local and the
        // declaration span. E2508 must name `u` and point at the whole-aggregate
        // use.
        let text = "struct User { name: function(i32) -> i32, age: i32 }\n\
                    function f(move u: User): void {\n\
                        let move name = u.name;\n\
                        let keep = name;\n\
                        let whole = u;\n\
                    }";
        let diagnostics = ownership_diagnostics(text);
        let errors: Vec<_> = diagnostics.iter().filter(|d| d.code == "E2508").collect();
        assert_eq!(errors.len(), 1, "{diagnostics:?}");
        assert_eq!(errors[0].message, "use of a partially moved aggregate `u`");
        let primary = errors[0]
            .labels
            .iter()
            .find(|l| l.primary)
            .expect("primary");
        let use_at = text.find("let whole = u").expect("whole use") + "let whole = ".len();
        assert_eq!(primary.span.lo.0 as usize, use_at);
        assert_eq!(primary.span.hi.0 as usize, use_at + 1);
    }

    #[test]
    fn moved_field_e2507_names_the_field_path() {
        // E2507 must name the projected place, not the aggregate: `o.a` (the
        // aggregate case is E2508 and keeps naming `o`).
        let text = "struct O { a: function(i32) -> i32, b: i32 }\n\
                    function f(move o: O): void {\n\
                        let move a = o.a;\n\
                        let keep = a;\n\
                        print(o.a(1));\n\
                    }";
        let diagnostics = ownership_diagnostics(text);
        let errors: Vec<_> = diagnostics.iter().filter(|d| d.code == "E2507").collect();
        assert_eq!(errors.len(), 1, "{diagnostics:?}");
        assert_eq!(errors[0].message, "use of a moved field `o.a`");
        // The span behaviour is unchanged: the primary span is still the root
        // local's read site.
        let primary = errors[0]
            .labels
            .iter()
            .find(|l| l.primary)
            .expect("primary");
        let use_at = text.rfind("print(o.a(1))").expect("last use") + "print(".len();
        assert_eq!(primary.span.lo.0 as usize, use_at);
        assert_eq!(primary.span.hi.0 as usize, use_at + 1);
    }

    #[test]
    fn nested_moved_field_e2507_names_the_nested_path() {
        // A nested partial move is refused at lowering (E2509, the Phase 28
        // bounded slice), so a multi-step path is not reachable from a program
        // today. The renderer still handles the shape the model represents:
        // one dotted step per named field.
        let mut sm = span::SourceMap::new();
        let src = sm.add(
            "t.tn",
            "struct Inner { s: string }\nstruct Outer { inner: Inner }",
        );
        let parsed = parser::parse(&sm, src);
        assert!(parsed.errors.is_empty(), "parse: {:?}", parsed.errors);
        let resolved = resolve::resolve(&parsed.ast, src);
        let field = |name: &str| {
            resolved
                .defs
                .iter()
                .find(|def| def.kind == resolve::DefKind::Field && def.name.as_ref() == name)
                .unwrap_or_else(|| panic!("no field `{name}`"))
                .id
        };
        let decls = HashMap::new();
        let uses = HashMap::new();
        let names = HashMap::from([(0u32, "o".to_string())]);
        let moves = HashMap::new();
        let spans = Spans {
            decls: &decls,
            uses: &uses,
            names: &names,
            moves: &moves,
            defs: &resolved.defs,
        };
        assert_eq!(
            spans.place(
                0,
                &[
                    Projection::Field(field("inner")),
                    Projection::Field(field("s")),
                ],
            ),
            "o.inner.s"
        );
    }

    #[test]
    fn nested_partial_move_e2509_points_at_the_projection() {
        // Piece 1: the E2509 boundary diagnostic had no primary span
        // (`<unknown>`). The root local's read site is the projection's
        // available source span.
        let text = "struct Inner { s: function(i32) -> i32 }\n\
                    struct Outer { inner: Inner }\n\
                    function f(o: Outer): void {\n\
                        let move s = o.inner.s;\n\
                        let keep = s;\n\
                    }";
        let (mir_errors, _) = lower_diagnostics(text);
        let errors: Vec<_> = mir_errors.iter().filter(|d| d.code == "E2509").collect();
        assert_eq!(errors.len(), 1, "{mir_errors:?}");
        let primary = errors[0]
            .labels
            .iter()
            .find(|l| l.primary)
            .expect("E2509 must carry a primary span");
        let at = text.find("o.inner.s").expect("projection");
        assert_eq!(primary.span.lo.0 as usize, at);
        // A28-09: the whole projection, not just its root local `o`.
        assert_eq!(primary.span.hi.0 as usize, at + "o.inner.s".len());
    }

    #[test]
    fn tuple_partial_move_e2509_points_at_the_whole_projection() {
        // A28-09: a tuple element move is reported at `t.0`, not at the local `t`.
        let text = "function f(t: (function(i32) -> i32, i32)): void {
                        let move s = t.0;
                        let keep = s;
                    }";
        let (mir_errors, _) = lower_diagnostics(text);
        let errors: Vec<_> = mir_errors.iter().filter(|d| d.code == "E2509").collect();
        assert_eq!(errors.len(), 1, "{mir_errors:?}");
        let primary = errors[0]
            .labels
            .iter()
            .find(|l| l.primary)
            .expect("primary span");
        let at = text.find("t.0").expect("projection");
        assert_eq!(primary.span.lo.0 as usize, at);
        assert_eq!(primary.span.hi.0 as usize, at + "t.0".len());
    }

    #[test]
    fn pattern_payload_move_is_clean() {
        let codes = ownership_codes(
            "enum Token { Word(string), Number(i32) }\n\
             function f(move t: Token): void {\n\
                 match (t) {\n\
                     .Word(move s) => { print(s); },\n\
                     .Number(n) => { print(n); },\n\
                 }\n\
             }",
        );
        assert!(codes.is_empty(), "{codes:?}");
    }

    #[test]
    fn pattern_payload_move_then_whole_use_is_partially_moved() {
        let codes = ownership_codes(
            "enum Token { Word(function(i32) -> i32), Number(i32) }\n\
             function f(move t: Token): void {\n\
                 match (t) {\n\
                     .Word(move s) => { let keep = s; },\n\
                     .Number(n) => { print(n); },\n\
                 }\n\
                 match (t) {\n\
                     .Word(s) => { let keep = s; },\n\
                     .Number(n) => { print(n); },\n\
                 }\n\
             }",
        );
        assert!(codes.contains(&"E2508".to_string()), "{codes:?}");
    }

    #[test]
    fn single_use_after_move_reports_once() {
        // CR-analyses-01: the fixpoint used to re-emit ownership diagnostics
        // once per round, so one use-after-move produced two E0801s. Each
        // finding must be reported exactly once.
        let codes = ownership_codes(
            "struct User { name: i32, f: function(i32) -> i32 }\n\
             function f(move u: User): void {\n\
                 let move owner = u;\n\
                 print(owner.name);\n\
                 print(u.name);\n\
             }",
        );
        assert_eq!(
            codes.iter().filter(|c| *c == "E0801").count(),
            1,
            "{codes:?}"
        );
    }

    #[test]
    fn definite_move_across_a_block_edge_stays_moved() {
        // A09-09: the join accumulator used to start from the initial
        // all-`Init` state, so `join(Init, Moved)` turned a definite move into
        // `MaybeMoved` and the use after the block was E0803.
        let codes = ownership_codes(
            "struct H { f: function(i32) -> i32 }\n\
             function main(): void {\n\
                 let x = H((i: i32) => i);\n\
                 let y = x;\n\
                 if (true) { let keep = y; }\n\
                 let again = x;\n\
             }",
        );
        assert_eq!(codes, vec!["E0801".to_string()]);
    }

    #[test]
    fn conditional_move_across_a_block_edge_stays_maybe_moved() {
        // The non-regression: one branch moves, the other does not, so the join
        // is genuinely `MaybeMoved` and the use after the block is still E0803.
        let codes = ownership_codes(
            "struct H { f: function(i32) -> i32 }\n\
             function main(): void {\n\
                 let x = H((i: i32) => i);\n\
                 let go = true;\n\
                 if (go) { let y = x; let keep = y; }\n\
                 let again = x;\n\
             }",
        );
        assert_eq!(codes, vec!["E0803".to_string()]);
    }

    /// A checked stub for predicate tests.
    fn checked_stub() -> CheckResult {
        let mut sm = span::SourceMap::new();
        let src = sm.add("t.tn", "function f(): void { }");
        let parsed = parser::parse(&sm, src);
        assert!(parsed.errors.is_empty(), "parse: {:?}", parsed.errors);
        let resolved = resolve::resolve(&parsed.ast, src);
        assert!(resolved.errors.is_empty(), "resolve: {:?}", resolved.errors);
        let checked = ty::check(&parsed.ast, &resolved.defs, &resolved.res);
        assert!(checked.errors.is_empty(), "typeck: {:?}", checked.errors);
        checked
    }

    #[test]
    fn vector_matrix_simd_mask_are_copy_for_ownership() {
        // Phase 30/31: these are `copy` types; ownership delegates to `ty::is_copy`.
        let mut checked = checked_stub();
        let i32 = checked.cx.i32_id();
        let vec_ty = checked.cx.mk(ty::TyKind::Vector(i32, 4));
        let mat_ty = checked.cx.mk(ty::TyKind::Matrix(i32, 2, 2));
        let simd_ty = checked.cx.mk(ty::TyKind::Simd(i32, 4));
        let mask_ty = checked.cx.mk(ty::TyKind::Mask(4));
        for ty in [i32, vec_ty, mat_ty, simd_ty, mask_ty] {
            assert!(ty::is_copy(&checked, ty));
        }
    }
}
