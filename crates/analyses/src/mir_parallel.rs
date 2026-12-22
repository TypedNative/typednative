//! Phase 47 increment C.2b: the **static DAG** of a `parallel` region.
//!
//! A region's statements are its DAG nodes (`Stmt::ParallelNode`) and its edges
//! come from the region's semantic accesses, per the frozen edge table: read/read
//! never orders two nodes, any other overlapping pair does, and a proven-disjoint
//! pair stays independent (design §7/§9). An access is attributed to a node the
//! way the access checker attributes it to a program point — through the body's
//! `AccessDecl` table and the live interval of the binding's local (`def_point`,
//! `last_use`; a loop-carried binding covers the region) — so the DAG and the
//! access checker read the same model.
//!
//! The summary is deliberately conservative where that model is: a call whose
//! effects cannot be localized to the node's own places keeps ordering against
//! every node it could touch, driven by the queryable `FnEffects` that G04 landed.
//! Refining the localized case against a call's argument mapping, and an unknown
//! callee against declared FFI/raw summaries, is Phase 49's increment-A
//! sub-deferral.
//!
//! The DAG is analysis structure, not a scheduling requirement: v1 lowers a
//! region to the legal sequential schedule, which is the canonical serial
//! interpretation every edge must preserve (frozen §6 item 2).
//!
//! Recorded boundary: the places a node owns come from the body's access
//! declarations (a `read`/`write` view binding or a bare global/`static` path)
//! and from per-statement direct indexed accesses (`items[0]`, `items[0] = 4`,
//! and an indexed receiver bound by reference), which name the base local; a
//! literal index is part of the place, so `a[0]` and `a[1]` are disjoint. A
//! whole-local or field assignment with no index registers no declaration, so (Phase 47
//! H2b) a plain read or write of a named local is its own per-statement place: two nodes that
//! touch the same local are ordered unless both only read it, and a local defined and used
//! inside one node never orders anything. A move of a non-`Copy` local is a write, a move of a
//! `Copy` one a read (see `direct_local_spans`).
//! A view binding's region also covers the whole aggregate it names, so two nodes
//! writing *different fields* of one view stay ordered even though the checker's
//! effect paths could separate them; per-statement field places are the same
//! refinement.
//! Attribution is "the binding is live across the node", so a view created
//! *before* the region and last used in one node orders that node against its
//! siblings — sound, and the conservative half of the same refinement.

use hir::HirAccess;
use std::collections::HashSet;

use mir::{BlockId, LocalId, MirBody, Operand, Rvalue, Stmt, Terminator};
use resolve::{DefId, DefTable};
use ty::TyKind;

use crate::alias::{self, ConflictResult, EffectMap, FnEffects, OpaqueEffects};
use crate::cfg;
use crate::mir_liveness::{FnLive, MirLiveness};

/// A program point: `(block index, statement index)` (the terminator of a block
/// is at `stmts.len()`), matching the checker's live-interval model.
type Point = (u32, u32);

/// One node of a region's static DAG.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParallelNode {
    /// The region-local canonical id the MIR marker carries (`N0`, `N1`, …).
    pub canonical_id: u32,
    /// Phase 47 §39's `reads` **region set**: the access declarations the node owns
    /// (its own and its nested regions'), by index into the body's access list —
    /// the identity the region model uses. The summary carries the set, not its
    /// cardinality, so a consumer can ask which regions a node touches.
    pub reads: Vec<usize>,
    /// §39's `writes` region set, the same way.
    pub writes: Vec<usize>,
    /// §39's `EffectSet(∪ CancellationObservable)`, joined over the node's calls.
    pub effects: NodeEffects,
}

/// Phase 47 §39's `EffectSet(∪ CancellationObservable)`, joined over one DAG node.
/// The edge table's conservative fallback reads it: a node whose effects cannot be
/// localized to its own places orders against every sibling, which is the
/// `ConflictResult::Unknown` the shared query would return for it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct NodeEffects {
    /// The unlocalized effects (opaque memory/I/O/global) the node's calls carry.
    pub opaque: OpaqueEffects,
    /// The transitive `CancellationObservable` effect (§8/§35.2).
    pub cancellation_observable: bool,
    /// A callee whose summary names *localized* reads/writes/storage effects: its
    /// places are its own parameters, which this DAG cannot attribute to the
    /// caller's access declarations, so the node counts as unlocalized too — the
    /// conservative rule the landed table already took.
    pub touches_state: bool,
    /// The part of `touches_state` that *writes*: the callee modifies a localized place or has a
    /// storage effect. A callee that only reads its own parameters (a pure scalar function) writes
    /// nothing a sibling iteration could race with, so the iteration-conflict check asks this, not
    /// `touches_state` (a read-write race is reported at the write itself).
    pub writes_state: bool,
}

impl NodeEffects {
    /// The effects a resolved callee brings to its node.
    fn of(fx: &FnEffects) -> NodeEffects {
        NodeEffects {
            opaque: fx.opaque,
            cancellation_observable: fx.cancellation_observable,
            touches_state: !fx.reads.is_empty()
                || !fx.modifies.is_empty()
                || !fx.storage.is_empty(),
            writes_state: !fx.modifies.is_empty() || !fx.storage.is_empty(),
        }
    }

    /// A call with no resolvable summary at all (no body, indirect or dynamic
    /// dispatch): everything about it is unknown.
    fn unknown() -> NodeEffects {
        NodeEffects {
            touches_state: true,
            writes_state: true,
            ..NodeEffects::default()
        }
    }

    fn join(&mut self, other: NodeEffects) {
        self.opaque.memory |= other.opaque.memory;
        self.opaque.io |= other.opaque.io;
        self.opaque.global |= other.opaque.global;
        self.cancellation_observable |= other.cancellation_observable;
        self.touches_state |= other.touches_state;
        self.writes_state |= other.writes_state;
    }

    /// Whether the node must order against every sibling of its region.
    pub fn unlocalized(self) -> bool {
        self.opaque.any() || self.cancellation_observable || self.touches_state
    }

    /// Whether the node may write something a sibling iteration could also touch: the
    /// iteration-conflict question. A call that only reads its own parameters is not one.
    pub fn may_write(self) -> bool {
        self.opaque.any() || self.cancellation_observable || self.writes_state
    }
}

/// One dependency edge: `from` must precede `to`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParallelEdge {
    pub from: u32,
    pub to: u32,
}

/// The kind of data dependence between two nodes of a region, by what the earlier node (in source
/// order) and the later one do to the shared place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DependenceKind {
    /// The earlier node writes what the later one reads.
    ReadAfterWrite,
    /// The earlier node reads what the later one writes.
    WriteAfterRead,
    /// Both write it.
    WriteAfterWrite,
}

/// Why a node's effects could not be tied to a place, so it orders against every sibling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnlocalizedCause {
    /// An opaque effect (memory, I/O or global state a callee may touch).
    Opaque,
    /// A cancellation checkpoint: the node may stop early.
    Cancellation,
    /// A call whose effects touch state no place names (an unresolved or dynamic callee, or
    /// program storage).
    State,
}

/// Why one edge of a region's DAG exists (Phase 47 rev 69). One reason per edge, chosen in a fixed
/// priority so the report is deterministic: a `join;` boundary, then an unlocalized effect, then
/// the first conflicting access pair in canonical order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeReason {
    /// The nodes conflict on one place: `from_access` and `to_access` index the report's access
    /// table (`access_labels`), the earlier node's access and the later node's.
    Data {
        kind: DependenceKind,
        from_access: usize,
        to_access: usize,
    },
    /// A `join;` separates the two nodes.
    Phase,
    /// `node` has effects no place names and so orders against every sibling.
    Unlocalized { node: u32, cause: UnlocalizedCause },
}

/// A region's static DAG, with its nodes in canonical order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParallelRegion {
    pub nodes: Vec<ParallelNode>,
    pub edges: Vec<ParallelEdge>,
    /// The reason of each edge, in the order of `edges`.
    pub edge_reasons: Vec<EdgeReason>,
    /// The `parallel for` form, whose single node is the loop (design §5). The
    /// report distinguishes the two forms; the DAG is the same shape either way.
    pub iteration: bool,
    /// §5's executor request the region carries, resolved by the checker (E4713 for a
    /// request a static capacity cannot honor). Descriptive on the serial schedule.
    pub request: ast::RegionRequest,
    /// The node of an enclosing region this region sits inside (Phase 47 rev 70), when it is
    /// nested: the index of that region in the body's list and the node's own canonical id.
    pub parent: Option<RegionParent>,
    /// The path that names this region's nodes (`N1` for a region inside node 1 of a top-level
    /// region, `N1.N0` one level deeper); empty for a top-level region.
    pub id_prefix: String,
}

/// The enclosing node of a nested region (Phase 47 rev 70).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegionParent {
    /// Index of the enclosing region in the body's region list.
    pub region: usize,
    /// Canonical id of the enclosing node within that region.
    pub node: u32,
}

impl ParallelRegion {
    /// The path of one of this region's nodes: `N2` at the top level, `N1.N2` inside node 1 of
    /// the enclosing region, and so on. Ordering by path is lexicographic on the numbers.
    pub fn node_name(&self, id: u32) -> String {
        if self.id_prefix.is_empty() {
            format!("N{id}")
        } else {
            format!("{}.N{id}", self.id_prefix)
        }
    }
}

/// One access declaration's live span: the place it names, whether it writes it,
/// and the program points over which it is live.
#[derive(Clone, PartialEq, Eq)]
struct AccessSpan {
    base: LocalId,
    path: Vec<DefId>,
    /// A constant element index, when the place is a direct `base[i]`/`base[i] = v`
    /// with a literal `i`. Two different constants are disjoint places.
    index: Option<u64>,
    write: bool,
    /// A plain use of a named local (Phase 47 H2b), as opposed to a declared access.
    direct: bool,
    start: Point,
    end: Point,
}

#[derive(Default)]
struct NodeBuild {
    canonical_id: u32,
    /// The region phase this node belongs to (Phase 47 §24): a `join;` ends one
    /// phase and begins the next, and the nodes on either side of that boundary are
    /// ordered against each other whatever their accesses do.
    phase: u32,
    effects: NodeEffects,
    /// The program points the node actually covers. A `parallel for` is walked
    /// by CFG, so its blocks are not contiguous in block order; an interval
    /// would include the continuation (A47-13), while this set is exact.
    points: HashSet<Point>,
}

#[derive(Default)]
struct RegionBuild {
    nodes: Vec<NodeBuild>,
    current: Option<usize>,
    /// The phase the walk is in.
    phase: u32,
}

impl RegionBuild {
    /// Opens the node the following statements belong to. A nested region opens
    /// its own nodes; every statement is also recorded on each enclosing
    /// region's current node, which is what makes a parent node's summary cover
    /// the nested region it contains.
    fn open_node(&mut self, canonical_id: u32) {
        self.nodes.push(NodeBuild {
            canonical_id,
            phase: self.phase,
            ..NodeBuild::default()
        });
        self.current = Some(self.nodes.len() - 1);
    }

    /// Phase 47 §24: close the current phase and open the next. Every node opened
    /// before the boundary happens-before every node opened after it.
    fn next_phase(&mut self) {
        self.phase += 1;
    }

    fn touch(&mut self, point: Point) {
        if let Some(index) = self.current {
            self.nodes[index].points.insert(point);
        }
    }

    fn mark_effects(&mut self, effects: NodeEffects) {
        if let Some(index) = self.current {
            self.nodes[index].effects.join(effects);
        }
    }

    fn finish(
        self,
        spans: &[AccessSpan],
        first_def: &std::collections::HashMap<LocalId, Point>,
        iteration: bool,
        request: ast::RegionRequest,
    ) -> ParallelRegion {
        let nodes = self.nodes;
        // Phase 47 H2b: a named local defined inside one node and used only there (the loop
        // binding of a `parallel for`, a `let` of one statement) belongs to that node alone; it
        // can never order two nodes, so its plain uses are not owned (a local defined in one
        // node and used in another is an ordinary dependency and stays).
        let private: HashSet<LocalId> = spans
            .iter()
            .filter(|span| span.direct)
            .map(|span| span.base)
            .filter(|base| {
                let touching: Vec<usize> = nodes
                    .iter()
                    .enumerate()
                    .filter(|(_, node)| {
                        spans
                            .iter()
                            .any(|s| s.direct && s.base == *base && node.points.contains(&s.start))
                    })
                    .map(|(index, _)| index)
                    .collect();
                touching.len() == 1
                    && first_def
                        .get(base)
                        .is_some_and(|point| nodes[touching[0]].points.contains(point))
            })
            .collect();
        // The accesses a node owns: those whose live interval contains one of
        // the points the node covers. A binding live across the node it does
        // not name is attributed too, which is the same over-approximation the
        // region model takes.
        let owned: Vec<Vec<usize>> = nodes
            .iter()
            .map(|node| {
                spans
                    .iter()
                    .enumerate()
                    // A `parallel for` is one node (no pair to order) and its lowering's own
                    // plain uses of outer locals are not the source's places.
                    .filter(|(_, span)| {
                        !(span.direct && (iteration || private.contains(&span.base)))
                    })
                    .filter(|(_, span)| {
                        node.points
                            .iter()
                            .any(|point| span.start <= *point && *point <= span.end)
                    })
                    .map(|(index, _)| index)
                    .collect()
            })
            .collect();
        let mut edges = Vec::new();
        let mut edge_reasons = Vec::new();
        for i in 0..nodes.len() {
            diag::cancel::checkpoint();
            for j in (i + 1)..nodes.len() {
                diag::cancel::checkpoint();
                // §9's edge table, now through the shared, queryable
                // `ConflictResult` rather than a private overlap test: either node's
                // unlocalized effects are the conservative `Unknown`, an access pair
                // is classified by the same engine the access checker uses, and §24's
                // `join;` boundary orders the two sides whatever they read.
                let reason = if nodes[i].phase < nodes[j].phase {
                    Some(EdgeReason::Phase)
                } else {
                    pair_reason(&nodes[i], &nodes[j], &owned[i], &owned[j], spans)
                };
                if let Some(reason) = reason {
                    edges.push(ParallelEdge {
                        from: nodes[i].canonical_id,
                        to: nodes[j].canonical_id,
                    });
                    edge_reasons.push(reason);
                }
            }
        }
        let nodes = nodes
            .into_iter()
            .zip(owned)
            .map(|(node, owned)| ParallelNode {
                canonical_id: node.canonical_id,
                reads: owned
                    .iter()
                    .copied()
                    .filter(|index| !spans[*index].write)
                    .collect(),
                writes: owned
                    .iter()
                    .copied()
                    .filter(|index| spans[*index].write)
                    .collect(),
                effects: node.effects,
            })
            .collect();
        ParallelRegion {
            nodes,
            edges,
            edge_reasons,
            iteration,
            request,
            parent: None,
            id_prefix: String::new(),
        }
    }
}

/// The frozen edge table: read/read never conflicts; any other overlapping pair
/// orders the two nodes; a proven-disjoint pair (a different base, or paths that
/// do not overlap) stays independent; an unlocalized-effect node orders against
/// everything.
/// One node pair's verdict, through the queryable `ConflictResult`: an unlocalized effect on
/// either side is the conservative `Unknown` (the reason names the earlier such node and its
/// cause); otherwise the overlapping access declarations are classified pairwise by the shared
/// engine — read/read is `NoConflict`, and the first pair with a write (in canonical order of the
/// two nodes' accesses) orders them and names the dependence. A proven-disjoint pair (a different
/// base, or paths that do not overlap) stays independent, which is `None`.
fn pair_reason(
    a: &NodeBuild,
    b: &NodeBuild,
    owned_a: &[usize],
    owned_b: &[usize],
    spans: &[AccessSpan],
) -> Option<EdgeReason> {
    for node in [a, b] {
        if node.effects.unlocalized() {
            let effects = node.effects;
            let cause = if effects.opaque.any() {
                UnlocalizedCause::Opaque
            } else if effects.cancellation_observable {
                UnlocalizedCause::Cancellation
            } else {
                UnlocalizedCause::State
            };
            return Some(EdgeReason::Unlocalized {
                node: node.canonical_id,
                cause,
            });
        }
    }
    // Of all conflicting pairs the strongest names the edge (write/write, then read-after-write,
    // then write-after-read), the first in canonical order among equals: a call that both reads
    // and modifies one place is a write dependence, not the read it also does.
    let rank = |kind: DependenceKind| match kind {
        DependenceKind::WriteAfterWrite => 0,
        DependenceKind::ReadAfterWrite => 1,
        DependenceKind::WriteAfterRead => 2,
    };
    let mut best: Option<(DependenceKind, usize, usize)> = None;
    for x in owned_a {
        for y in owned_b {
            diag::cancel::checkpoint();
            let left = &spans[*x];
            let right = &spans[*y];
            if left.base != right.base || !alias::paths_overlap(&left.path, &right.path) {
                continue;
            }
            // Two distinct literal indices are disjoint elements.
            if let (Some(a), Some(b)) = (left.index, right.index) {
                if a != b {
                    continue;
                }
            }
            // `left` is the live access and `right` the effect on the same place.
            if alias::classify_conflict(left.write, true, right.write) != ConflictResult::NoConflict
            {
                let kind = match (left.write, right.write) {
                    (true, false) => DependenceKind::ReadAfterWrite,
                    (false, true) => DependenceKind::WriteAfterRead,
                    _ => DependenceKind::WriteAfterWrite,
                };
                if best.is_none_or(|(held, _, _)| rank(kind) < rank(held)) {
                    best = Some((kind, *x, *y));
                }
            }
        }
    }
    best.map(|(kind, from_access, to_access)| EdgeReason::Data {
        kind,
        from_access,
        to_access,
    })
}

/// The effect set one region statement contributes to its node, or `None` when the
/// statement is not a call at all. A call with no resolvable summary (no body,
/// indirect or dynamic dispatch) contributes the conservative unknown effect, and a
/// provably pure callee contributes the empty set — which orders against nothing.
fn stmt_effects(rvalue: &Rvalue, effects: &EffectMap) -> Option<NodeEffects> {
    let fx = match rvalue {
        Rvalue::CallClosure { .. } | Rvalue::VirtualCall { .. } | Rvalue::InterfaceCall { .. } => {
            return Some(NodeEffects::unknown())
        }
        Rvalue::Call { def, .. } => match effects.map.get(def) {
            Some(fx) => fx,
            None => return Some(NodeEffects::unknown()),
        },
        _ => return None,
    };
    Some(NodeEffects::of(fx))
}

/// True when a statement's effects cannot be localized: the conservative predicate
/// the region rules use for a call they must treat as touching anything.
fn call_may_write_anything(rvalue: &Rvalue, effects: &EffectMap) -> bool {
    stmt_effects(rvalue, effects).is_some_and(NodeEffects::may_write)
}

/// A47-16: true when `callee` resolves to closure constructions only, none of which touches its
/// environment by reference, and whose summaries write nothing carried across iterations.
fn closure_call_is_local(
    body: &MirBody,
    callee: &Operand,
    effects: &EffectMap,
    borrows_env: &std::collections::BTreeSet<u32>,
) -> bool {
    let Some(targets) = crate::queries::closure_call_targets(body, callee) else {
        return false;
    };
    targets.iter().all(|t| {
        !borrows_env.contains(&t.id)
            && effects
                .closures
                .get(&t.id)
                .is_some_and(|fx| !NodeEffects::of(fx).may_write())
    })
}

/// The live spans of a body's `read`/`write` access declarations, in declaration
/// order (mirroring the access checker's region model).
fn access_spans(
    mir: &mir::Mir,
    body: &MirBody,
    live: &FnLive,
    effects: &EffectMap,
    copies: &HashSet<LocalId>,
) -> Vec<AccessSpan> {
    let mut spans = Vec::new();
    for decl in &body.access {
        let write = match decl.kind {
            HirAccess::Read => false,
            HirAccess::Write => true,
            _ => continue,
        };
        if live.loop_carried.contains(&decl.local) {
            // A loop-carried binding wraps the back edge, so its region cannot be
            // a single interval; treat it as covering the body (the conservative
            // union the checker also takes for such a binding). This keeps the
            // loop's own read; a later sibling region may also own it (the
            // documented over-approximation, sound for the edge table).
            spans.push(AccessSpan {
                base: decl.base,
                path: decl.path.clone(),
                index: None,
                write,
                direct: false,
                start: (0, 0),
                end: (u32::MAX, u32::MAX),
            });
            continue;
        }
        let start = live.def_point.get(&decl.local).copied().unwrap_or((0, 0));
        let Some(end) = live.last_use.get(&decl.local).copied() else {
            continue;
        };
        spans.push(AccessSpan {
            base: decl.base,
            path: decl.path.clone(),
            index: None,
            write,
            direct: false,
            start,
            end,
        });
    }
    // A pooled `parallel for` runs its outlined body within the statement, so each capture of an
    // outer place is an access of that place at the statement: the same model the access checker
    // takes (`mir_access.rs`). Appended after the declarations, so their indices are unchanged.
    for (source, point, written) in pooled_capture_points(mir, body) {
        spans.push(AccessSpan {
            base: source,
            path: Vec::new(),
            index: None,
            write: written,
            direct: false,
            start: point,
            end: point,
        });
    }
    // A47-13: a direct indexed access (`items[0]`, `items[0] = 4`) names a place
    // by its base local even when the binding registered no access declaration
    // (its initializer was not a place). One point span per operation, so a read
    // and a write of the same base order their nodes.
    for span in direct_index_spans(body) {
        if !spans.contains(&span) {
            spans.push(span);
        }
    }
    // Phase 47 H2b: a plain use of a named local (`x = 5`, `y = x + 1`, `p.f = v`, a move) is
    // an access of that place at its statement, so two nodes that touch the same local are
    // ordered (read/read stays free).
    // A localized call names the places it touches through its arguments (below), which replace
    // the whole-value read its operand list would otherwise record.
    let borrows_env = body_borrows_env(mir, body);
    for span in flow_spans(body, &borrows_env, effects, copies) {
        if !spans.contains(&span) {
            spans.push(span);
        }
    }
    spans
}

/// The places the statements of a body use and define: the plain uses of named locals
/// (`direct_local_spans`) and the places a resolved call touches through its arguments
/// (`call_argument_spans`, limit 2b), which replace the whole-value read a localized call's operand
/// list would record. The model both the edge table and the edge-completeness verifier read.
fn flow_spans(
    body: &MirBody,
    borrows_env: &std::collections::BTreeSet<u32>,
    effects: &EffectMap,
    copies: &HashSet<LocalId>,
) -> Vec<AccessSpan> {
    let localized = localized_call_arguments(body, borrows_env, effects, copies);
    let mut spans: Vec<AccessSpan> = Vec::new();
    for span in direct_local_spans(body, copies) {
        if !span.write && localized.contains(&(span.start, span.base)) {
            continue;
        }
        if !spans.contains(&span) {
            spans.push(span);
        }
    }
    for span in storage_spans(body) {
        if !spans.contains(&span) {
            spans.push(span);
        }
    }
    for span in call_argument_spans(body, borrows_env, effects, copies) {
        if !spans.contains(&span) {
            spans.push(span);
        }
    }
    spans
}

/// The closures whose body may touch their captured environment by reference. Only a body with a
/// region needs it, so the scan over the whole MIR is paid there and nowhere else.
fn body_borrows_env(mir: &mir::Mir, body: &MirBody) -> std::collections::BTreeSet<u32> {
    let has_region = body
        .blocks
        .iter()
        .flat_map(|block| block.stmts.iter())
        .any(|stmt| matches!(stmt, Stmt::ParallelEnter { .. }));
    if has_region {
        crate::queries::closure_borrows_env(mir)
    } else {
        std::collections::BTreeSet::new()
    }
}

/// What a call statement brings to its node, when its callee is known: the call's arguments and the
/// summaries that apply to them. A direct call has the summary of its definition; a closure call
/// has the summaries of every closure it may reach (rev 76), provided none of them touches its
/// environment by reference and all of them have one. `None` keeps the call an effect no place
/// names.
fn call_summaries<'a>(
    body: &MirBody,
    borrows_env: &std::collections::BTreeSet<u32>,
    effects: &'a EffectMap,
    rvalue: &'a Rvalue,
) -> Option<(Vec<Operand>, Vec<FnEffects>)> {
    match rvalue {
        Rvalue::Call { def, args, .. } => Some((args.clone(), vec![effects.map.get(def)?.clone()])),
        Rvalue::VirtualCall {
            recv, slot, args, ..
        }
        | Rvalue::InterfaceCall {
            recv, slot, args, ..
        } => {
            let interface = matches!(rvalue, Rvalue::InterfaceCall { .. });
            let local = match recv {
                Operand::Copy(local) | Operand::Move(local) => *local,
                Operand::Const(..) => return None,
            };
            let recv_ty = body.locals.iter().find(|l| l.id == local)?.ty;
            let targets = effects.dynamic.get(&(recv_ty, *slot, interface))?;
            let mut summaries = Vec::new();
            for target in targets {
                summaries.push(effects.map.get(target)?.clone());
            }
            let mut all = vec![recv.clone()];
            all.extend(args.iter().cloned());
            Some((all, summaries))
        }
        Rvalue::CallClosure { callee, args, .. } => {
            let targets = crate::queries::closure_call_targets(body, callee)?;
            if targets.is_empty() {
                return None;
            }
            // A target that touches its environment by reference acts on the locals the closure
            // was built over (rev 79): they join the call as extra arguments, after the explicit
            // ones, each capture it reads or writes being a read or a write of that local.
            let mut all: Vec<Operand> = args.clone();
            let mut summaries = Vec::new();
            for target in &targets {
                let mut summary = effects.closures.get(&target.id)?.clone();
                if borrows_env.contains(&target.id) {
                    let accesses = effects.env.get(&target.id)?.as_ref()?;
                    for (index, write) in accesses {
                        let capture = (*target.captures.get(*index as usize)?)?;
                        let local = address_source(body, capture)?;
                        let operand = Operand::Copy(local);
                        let position = match all
                            .iter()
                            .position(|op| operand_local_of(op) == Some(local))
                        {
                            Some(position) => position,
                            None => {
                                all.push(operand);
                                all.len() - 1
                            }
                        };
                        let place = alias::ParamPlace {
                            param: position,
                            path: Vec::new(),
                        };
                        summary.reads.insert(place.clone());
                        if *write {
                            summary.modifies.insert(place);
                        }
                    }
                }
                summaries.push(summary);
            }
            Some((all, summaries))
        }
        _ => None,
    }
}

/// The frame local a by-reference capture holds the address of: the closure construction passes
/// a temporary defined by one `AddressOf(local)`. `None` when the capture is anything else (an
/// environment forwarded from an outer closure, a value computed otherwise).
fn address_source(body: &MirBody, capture: LocalId) -> Option<LocalId> {
    let mut found = None;
    for stmt in body.blocks.iter().flat_map(|block| block.stmts.iter()) {
        diag::cancel::checkpoint();
        let Stmt::Assign(dst, rvalue) = stmt else {
            continue;
        };
        if *dst != capture {
            continue;
        }
        let Rvalue::AddressOf(op) = rvalue else {
            return None;
        };
        let source = operand_local_of(op)?;
        if found.is_some_and(|previous| previous != source) {
            return None;
        }
        found = Some(source);
    }
    found
}

/// The synthetic base a program-storage place (a top-level `let` global or a local `static let`)
/// takes in the span table (Phase 47 rev 75): a value no frame local can have, derived from the
/// definition so every statement and every callee summary that names the storage agrees on it.
const GLOBAL_BASE: LocalId = 0x8000_0000;
const STATIC_BASE: LocalId = 0xC000_0000;

fn storage_base(target: mir::ReadTarget) -> Option<LocalId> {
    match target {
        mir::ReadTarget::Local(_) => None,
        mir::ReadTarget::Global(def) => Some(GLOBAL_BASE | def.0),
        mir::ReadTarget::Static(def) => Some(STATIC_BASE | def.0),
    }
}

/// The definition a synthetic storage base names.
fn storage_def(base: LocalId) -> Option<DefId> {
    if base >= STATIC_BASE {
        Some(DefId(base & !STATIC_BASE))
    } else if base >= GLOBAL_BASE {
        Some(DefId(base & !GLOBAL_BASE))
    } else {
        None
    }
}

/// The program-storage places the statements of a body touch directly: a load is a read, a store
/// (or a move out of the storage) a write, and `address_of` counts as a write because the address
/// may be used to write. A `GlobalAddr` operation receiver (atomics) is not recorded.
fn storage_spans(body: &MirBody) -> Vec<AccessSpan> {
    let fields = storage_field_temps(body);
    let mut spans: Vec<AccessSpan> = Vec::new();
    let mut add = |target: mir::ReadTarget, path: Vec<DefId>, write: bool, point: Point| {
        let Some(base) = storage_base(target) else {
            return;
        };
        let span = AccessSpan {
            base,
            path,
            index: None,
            write,
            direct: true,
            start: point,
            end: point,
        };
        if !spans.contains(&span) {
            spans.push(span);
        }
    };
    // The paths a temporary loaded from storage stands for: the fields it reads (a load) or
    // writes (a write-back), the whole storage when it is not a refined temporary or names none.
    let paths = |temp: Option<LocalId>, write: bool| -> Vec<Vec<DefId>> {
        let Some(entry) = temp.and_then(|temp| fields.get(&temp)) else {
            return vec![Vec::new()];
        };
        let set = if write { &entry.writes } else { &entry.reads };
        if write && set.is_empty() {
            return vec![Vec::new()];
        }
        set.iter().map(|field| vec![*field]).collect()
    };
    for (block_index, block) in body.blocks.iter().enumerate() {
        diag::cancel::checkpoint();
        for (stmt_index, stmt) in block.stmts.iter().enumerate() {
            diag::cancel::checkpoint();
            let point = (block_index as u32, stmt_index as u32);
            match stmt {
                Stmt::GlobalStore { def, value, .. } => {
                    for path in paths(operand_local_of(value), true) {
                        add(mir::ReadTarget::Global(*def), path, true, point);
                    }
                }
                Stmt::StaticStore { id, value, .. } => {
                    for path in paths(operand_local_of(value), true) {
                        add(mir::ReadTarget::Static(id.def), path, true, point);
                    }
                }
                Stmt::Assign(dst, Rvalue::GlobalLoad { def, by_move, .. }) => {
                    for path in paths(Some(*dst), false) {
                        add(mir::ReadTarget::Global(*def), path, *by_move, point);
                    }
                }
                Stmt::Assign(dst, Rvalue::StaticLoad { id, by_move }) => {
                    for path in paths(Some(*dst), false) {
                        add(mir::ReadTarget::Static(id.def), path, *by_move, point);
                    }
                }
                Stmt::Assign(_, Rvalue::StorageAddr { target }) => {
                    let target = match target {
                        mir::StorageRef::Global(global) => mir::ReadTarget::Global(global.decl),
                        mir::StorageRef::Static(id) => mir::ReadTarget::Static(id.def),
                    };
                    add(target, Vec::new(), true, point)
                }
                _ => {}
            }
        }
    }
    spans
}

/// The fields a temporary loaded from program storage reads and writes.
#[derive(Default)]
struct StorageFields {
    reads: std::collections::BTreeSet<DefId>,
    writes: std::collections::BTreeSet<DefId>,
}

/// The temporaries that hold a copy of a global or static (a load) and are used only to read or
/// store fields and to be written back to that same storage (Phase 47 rev 80). The lowering of
/// `g.a = v` is a load of the whole aggregate, a field store on the copy and a store of the whole
/// copy back, so such a temporary stands for the fields it touches, not for the whole storage. A
/// temporary that is passed anywhere else, moved, or defined twice is not in the map and keeps the
/// whole storage.
fn storage_field_temps(body: &MirBody) -> std::collections::HashMap<LocalId, StorageFields> {
    use std::collections::{HashMap, HashSet};
    let mut definitions: HashMap<LocalId, usize> = HashMap::new();
    let mut loads: HashMap<LocalId, mir::ReadTarget> = HashMap::new();
    for stmt in body.blocks.iter().flat_map(|block| block.stmts.iter()) {
        diag::cancel::checkpoint();
        if let Stmt::Assign(dst, rvalue) = stmt {
            *definitions.entry(*dst).or_default() += 1;
            match rvalue {
                Rvalue::GlobalLoad {
                    def,
                    by_move: false,
                    ..
                } => {
                    loads.insert(*dst, mir::ReadTarget::Global(*def));
                }
                Rvalue::StaticLoad { id, by_move: false } => {
                    loads.insert(*dst, mir::ReadTarget::Static(id.def));
                }
                _ => {}
            }
        }
    }
    loads.retain(|temp, _| definitions.get(temp) == Some(&1));
    let mut leaked: HashSet<LocalId> = HashSet::new();
    let mut fields: HashMap<LocalId, StorageFields> = loads
        .keys()
        .map(|temp| (*temp, StorageFields::default()))
        .collect();
    for stmt in body.blocks.iter().flat_map(|block| block.stmts.iter()) {
        diag::cancel::checkpoint();
        // The one use of a loaded copy that is not a leak, besides a field read: its write-back.
        let written_back = match stmt {
            Stmt::GlobalStore { def, value, .. } => operand_local_of(value)
                .filter(|temp| loads.get(temp) == Some(&mir::ReadTarget::Global(*def))),
            Stmt::StaticStore { id, value, .. } => operand_local_of(value)
                .filter(|temp| loads.get(temp) == Some(&mir::ReadTarget::Static(id.def))),
            _ => None,
        };
        if let Stmt::Assign(_, Rvalue::Field(op, field, ..)) = stmt {
            if let Some(temp) = operand_local_of(op).filter(|temp| loads.contains_key(temp)) {
                if let Some(entry) = fields.get_mut(&temp) {
                    entry.reads.insert(*field);
                }
                continue;
            }
        }
        if let Stmt::StoreField { base, field, .. } = stmt {
            if let Some(entry) = fields.get_mut(base) {
                entry.writes.insert(*field);
            }
        }
        for operand in mir::walk::stmt_operands(stmt) {
            if let Some(temp) = operand_local_of(operand).filter(|t| loads.contains_key(t)) {
                if written_back != Some(temp) {
                    leaked.insert(temp);
                }
            }
        }
    }
    for block in &body.blocks {
        diag::cancel::checkpoint();
        let operand = match &block.term {
            Terminator::Branch { cond, .. } => Some(cond),
            Terminator::Return(Some(op)) => Some(op),
            _ => None,
        };
        if let Some(temp) = operand
            .and_then(operand_local_of)
            .filter(|temp| loads.contains_key(temp))
        {
            leaked.insert(temp);
        }
    }
    fields.retain(|temp, _| !leaked.contains(temp));
    fields
}

/// A local's root place: the root local, the field path, and a literal element index when the view
/// addresses `items[<literal>]` (the path then lies inside the element).
type ViewRoots = std::collections::HashMap<LocalId, (LocalId, Vec<DefId>, Option<u64>)>;

/// Each local's root place: a view bound by `AccessRef`/`AccessIndexRef` resolves to the local it
/// aliases with the field path it names; every other local is its own root.
fn view_roots(body: &MirBody) -> ViewRoots {
    let mut roots: ViewRoots = std::collections::HashMap::new();
    let mut changed = true;
    while changed {
        diag::cancel::checkpoint();
        changed = false;
        for stmt in body.blocks.iter().flat_map(|block| block.stmts.iter()) {
            diag::cancel::checkpoint();
            let Stmt::Assign(dst, rvalue) = stmt else {
                continue;
            };
            if roots.contains_key(dst) {
                continue;
            }
            let (base, tail, element): (&Operand, Vec<DefId>, Option<u64>) = match rvalue {
                Rvalue::AccessRef { base, path, .. } => {
                    (base, path.iter().map(|(field, _)| *field).collect(), None)
                }
                Rvalue::AccessIndexRef {
                    base, index, path, ..
                } => (
                    base,
                    path.iter().map(|(field, _)| *field).collect(),
                    const_index(index),
                ),
                _ => continue,
            };
            let Some(local) = operand_local_of(base) else {
                continue;
            };
            let (root, mut path, inherited) =
                roots
                    .get(&local)
                    .cloned()
                    .unwrap_or((local, Vec::new(), None));
            path.extend(tail);
            roots.insert(*dst, (root, path, element.or(inherited)));
            changed = true;
        }
    }
    roots
}

/// One caller place a call touches: root local, field path, literal element index, written.
type CallPlace = (LocalId, Vec<DefId>, Option<u64>, bool);

/// The caller places a resolved direct call touches through its arguments, as
/// `(root local, path, write)`. `None` when any effect cannot be tied to a named caller place -
/// an escaping parameter, a program-storage effect, an unresolvable argument - so the call stays an
/// unlocalized effect of its node (the conservative rule).
fn call_places(
    body: &MirBody,
    roots: &ViewRoots,
    copies: &HashSet<LocalId>,
    args: &[Operand],
    summaries: &[FnEffects],
) -> Option<Vec<CallPlace>> {
    let mut out = Vec::new();
    for fx in summaries {
        out.extend(summary_places(body, roots, copies, args, fx)?);
    }
    Some(out)
}

/// The places one callee summary touches through the call's arguments and program storage.
fn summary_places(
    body: &MirBody,
    roots: &ViewRoots,
    copies: &HashSet<LocalId>,
    args: &[Operand],
    fx: &FnEffects,
) -> Option<Vec<CallPlace>> {
    if !fx.escapes.is_empty() {
        return None;
    }
    let named = |local: LocalId| {
        body.locals
            .iter()
            .find(|decl| decl.id == local)
            .is_some_and(|decl| !decl.name.starts_with('$') && decl.parallel.is_none())
    };
    let mut out = Vec::new();
    for (place, write) in fx
        .reads
        .iter()
        .map(|place| (place, false))
        .chain(fx.modifies.iter().map(|place| (place, true)))
    {
        let operand = args.get(place.param)?;
        let Some(local) = operand_local_of(operand) else {
            // A constant argument names no place.
            continue;
        };
        let (root, mut path, element) =
            roots
                .get(&local)
                .cloned()
                .unwrap_or((local, Vec::new(), None));
        if !named(root) {
            // A scratch value copied into the call carries no place a sibling could touch; a
            // read of one is free, anything else may alias and stays unlocalized.
            if !write && copies.contains(&local) {
                continue;
            }
            return None;
        }
        path.extend(place.path.iter().copied());
        out.push((root, path, element, write));
    }
    // Program storage the callee touches is a place of its own (rev 75): a read is a read, a write
    // or a move a write.
    for effect in &fx.storage {
        if let Some(base) = storage_base(effect.target) {
            out.push((
                base,
                Vec::new(),
                None,
                effect.kind != alias::StorageEffectKind::Read,
            ));
        }
    }
    Some(out)
}

/// The `(point, argument local)` pairs of the resolved calls whose effects map onto caller places.
fn localized_call_arguments(
    body: &MirBody,
    borrows_env: &std::collections::BTreeSet<u32>,
    effects: &EffectMap,
    copies: &HashSet<LocalId>,
) -> HashSet<(Point, LocalId)> {
    let roots = view_roots(body);
    let mut out = HashSet::new();
    for (block_index, block) in body.blocks.iter().enumerate() {
        diag::cancel::checkpoint();
        for (stmt_index, stmt) in block.stmts.iter().enumerate() {
            diag::cancel::checkpoint();
            let Stmt::Assign(_, rvalue) = stmt else {
                continue;
            };
            let Some((args, summaries)) = call_summaries(body, borrows_env, effects, rvalue) else {
                continue;
            };
            if call_places(body, &roots, copies, &args, &summaries).is_none() {
                continue;
            }
            let point = (block_index as u32, stmt_index as u32);
            out.extend(args.iter().filter_map(operand_local_of).map(|l| (point, l)));
        }
    }
    out
}

/// The point spans of every resolved call's argument places (see `call_places`).
fn call_argument_spans(
    body: &MirBody,
    borrows_env: &std::collections::BTreeSet<u32>,
    effects: &EffectMap,
    copies: &HashSet<LocalId>,
) -> Vec<AccessSpan> {
    let roots = view_roots(body);
    let mut spans = Vec::new();
    for (block_index, block) in body.blocks.iter().enumerate() {
        diag::cancel::checkpoint();
        for (stmt_index, stmt) in block.stmts.iter().enumerate() {
            diag::cancel::checkpoint();
            let Stmt::Assign(_, rvalue) = stmt else {
                continue;
            };
            let Some((args, summaries)) = call_summaries(body, borrows_env, effects, rvalue) else {
                continue;
            };
            let Some(places) = call_places(body, &roots, copies, &args, &summaries) else {
                continue;
            };
            let point = (block_index as u32, stmt_index as u32);
            for (base, path, index, write) in places {
                let span = AccessSpan {
                    base,
                    path,
                    index,
                    write,
                    direct: true,
                    start: point,
                    end: point,
                };
                if !spans.contains(&span) {
                    spans.push(span);
                }
            }
        }
    }
    spans
}

/// A call's effects for the region DAG: the iteration-conflict question keeps `stmt_effects`
/// (conservative); here a resolved call whose parameter effects map onto named caller places is
/// localized, so only the opaque and cancellation parts of it order the node against every sibling.
fn region_call_effects(
    body: &MirBody,
    borrows_env: &std::collections::BTreeSet<u32>,
    roots: &ViewRoots,
    copies: &HashSet<LocalId>,
    rvalue: &Rvalue,
    effects: &EffectMap,
) -> Option<NodeEffects> {
    if let Some((args, summaries)) = call_summaries(body, borrows_env, effects, rvalue) {
        if call_places(body, roots, copies, &args, &summaries).is_some() {
            let mut node = NodeEffects::default();
            for fx in summaries {
                node.opaque.memory |= fx.opaque.memory;
                node.opaque.io |= fx.opaque.io;
                node.opaque.global |= fx.opaque.global;
                node.cancellation_observable |= fx.cancellation_observable;
            }
            return Some(node);
        }
    }
    stmt_effects(rvalue, effects)
}

/// The per-statement places of plain uses of named locals (Phase 47 H2b): a read of the
/// whole local, a write to it (an assignment, a field or tuple-field store, a drop), and a
/// move (recorded below as a read). Compiler scratch (`$`), `local`/`reduce`
/// storage (legal combine targets) and the base of an indexed access (a literal index is part of
/// the place, handled by `direct_index_spans`) are not recorded. A path is kept for a field
/// store so the report can name it; overlap is decided on the base, so the result is an
/// over-approximation, which only costs parallelism.
fn direct_local_spans(body: &MirBody, copies: &HashSet<LocalId>) -> Vec<AccessSpan> {
    let named = |local: LocalId| -> bool {
        body.locals
            .iter()
            .find(|decl| decl.id == local)
            .is_some_and(|decl| !decl.name.starts_with('$') && decl.parallel.is_none())
    };
    let mut spans: Vec<AccessSpan> = Vec::new();
    let add = |spans: &mut Vec<AccessSpan>,
               base: LocalId,
               path: Vec<DefId>,
               write: bool,
               point: Point| {
        if !named(base) {
            return;
        }
        let span = AccessSpan {
            base,
            path,
            index: None,
            write,
            direct: true,
            start: point,
            end: point,
        };
        if !spans.contains(&span) {
            spans.push(span);
        }
    };
    for (block_index, block) in body.blocks.iter().enumerate() {
        diag::cancel::checkpoint();
        for (stmt_index, stmt) in block.stmts.iter().enumerate() {
            diag::cancel::checkpoint();
            let point = (block_index as u32, stmt_index as u32);
            let operands: Vec<&Operand> = match stmt {
                Stmt::Assign(target, rvalue) => {
                    add(&mut spans, *target, Vec::new(), true, point);
                    match rvalue {
                        Rvalue::Index(_, index, _) => vec![index],
                        Rvalue::IndexSet { index, value, .. } => vec![index, value],
                        Rvalue::AccessIndexRef { index, .. } => vec![index],
                        other => mir::walk::rvalue_operands(other),
                    }
                }
                Stmt::StoreField { base, field, value } => {
                    add(&mut spans, *base, vec![*field], true, point);
                    vec![value]
                }
                Stmt::StoreTupleField { base, value, .. } => {
                    add(&mut spans, *base, Vec::new(), true, point);
                    vec![value]
                }
                Stmt::Drop(local) | Stmt::DropOld(local) => {
                    add(&mut spans, *local, Vec::new(), true, point);
                    Vec::new()
                }
                other => mir::walk::stmt_operands(other),
            };
            for operand in operands {
                match operand {
                    Operand::Copy(local) => add(&mut spans, *local, Vec::new(), false, point),
                    // The lowering spells a copy of a `Copy` local as a move too, so `copies` (the
                    // `Copyable` named locals) tells them apart: a move of anything else consumes
                    // the value, which orders it after every earlier reader (a write).
                    Operand::Move(local) => {
                        let write = !copies.contains(local);
                        add(&mut spans, *local, Vec::new(), write, point)
                    }
                    Operand::Const(..) => {}
                }
            }
        }
    }
    spans
}

/// The per-statement places of direct indexed reads/writes rooted at a named local.
fn direct_index_spans(body: &MirBody) -> Vec<AccessSpan> {
    let named = |op: &Operand| -> Option<LocalId> {
        match op {
            Operand::Copy(local) | Operand::Move(local) => {
                let local = *local;
                body.locals
                    .iter()
                    .find(|decl| decl.id == local && !decl.name.starts_with('$'))
                    .map(|_| local)
            }
            Operand::Const(_, _) => None,
        }
    };
    let mut spans = Vec::new();
    for (block_index, block) in body.blocks.iter().enumerate() {
        diag::cancel::checkpoint();
        for (stmt_index, stmt) in block.stmts.iter().enumerate() {
            diag::cancel::checkpoint();
            let Stmt::Assign(_, rvalue) = stmt else {
                continue;
            };
            let (base, path, index, write) = match rvalue {
                Rvalue::Index(base, index, _) => (base, Vec::new(), const_index(index), false),
                Rvalue::IndexSet { base, index, .. } => {
                    (base, Vec::new(), const_index(index), true)
                }
                // A receiver bound by reference (`counters[0].bump()`) names the
                // indexed element's base and path; the call acts on that place.
                Rvalue::AccessIndexRef {
                    base, index, path, ..
                } => (
                    base,
                    path.iter().map(|(field, _)| *field).collect(),
                    const_index(index),
                    true,
                ),
                _ => continue,
            };
            let Some(base) = named(base) else {
                continue;
            };
            let point = (block_index as u32, stmt_index as u32);
            let span = AccessSpan {
                base,
                path,
                index,
                write,
                direct: false,
                start: point,
                end: point,
            };
            if !spans.contains(&span) {
                spans.push(span);
            }
        }
    }
    spans
}

/// A literal element index, when the operand is a non-negative integer constant.
fn const_index(op: &Operand) -> Option<u64> {
    match op {
        Operand::Const(hir::Const::Int(value), _) if *value >= 0 => Some(*value as u64),
        _ => None,
    }
}

/// The static DAG of every `parallel` region in `body`, in source order.
pub fn parallel_regions(
    mir: &mir::Mir,
    body: &MirBody,
    live: &FnLive,
    effects: &EffectMap,
    copies: &HashSet<LocalId>,
) -> Vec<ParallelRegion> {
    regions_with_points(mir, body, live, effects, copies).0
}

/// `parallel_regions` plus, per region, its `ParallelEnter` point and the points each node covers
/// (what the edge-completeness verifier attributes a statement to a node with).
fn regions_with_points(
    mir: &mir::Mir,
    body: &MirBody,
    live: &FnLive,
    effects: &EffectMap,
    copies: &HashSet<LocalId>,
) -> (Vec<ParallelRegion>, Vec<RegionEnter>) {
    let spans = access_spans(mir, body, live, effects, copies);
    let roots = view_roots(body);
    let borrows_env = body_borrows_env(mir, body);
    let mut out = Vec::new();
    let mut enters: Vec<RegionEnter> = Vec::new();
    for (block_index, block) in body.blocks.iter().enumerate() {
        diag::cancel::checkpoint();
        for (stmt_index, stmt) in block.stmts.iter().enumerate() {
            diag::cancel::checkpoint();
            // The marker carries the form and the executor request, which the
            // report reads; the walk below only needs the region's boundaries.
            let Stmt::ParallelEnter { iteration, request } = stmt else {
                continue;
            };
            // Region blocks come from the CFG, not from block order: the lowering
            // emits `ParallelExit` before the body blocks a `parallel for` form
            // appends afterwards, so a block-order walk ends the region before its
            // own statements.
            let Some(exit) = region_exit_block(body, block_index as BlockId) else {
                continue;
            };
            let mut build = RegionBuild::default();
            let mut depth: u32 = 0;
            for b in region_blocks(body, block_index as BlockId, exit) {
                let entry = b == block_index as BlockId;
                for (index, stmt) in body.blocks[b as usize].stmts.iter().enumerate() {
                    diag::cancel::checkpoint();
                    if entry && index <= stmt_index {
                        continue;
                    }
                    let point: Point = (b, index as u32);
                    match stmt {
                        Stmt::ParallelEnter { .. } => depth += 1,
                        Stmt::ParallelExit => {
                            if depth == 0 {
                                break;
                            }
                            depth -= 1;
                        }
                        // Nodes of a nested region belong to the nested DAG; the
                        // enclosing node covers its accesses, not its identity.
                        Stmt::ParallelNode { canonical_id } => {
                            if depth == 0 {
                                build.open_node(*canonical_id);
                            }
                        }
                        // Phase 47 §24: `join;` is not a node; it ends the phase the
                        // nodes so far belong to and begins the next one.
                        Stmt::ParallelPhase => {
                            if depth == 0 {
                                build.next_phase();
                            }
                        }
                        Stmt::Assign(_, rvalue) => {
                            if let Some(node_effects) = region_call_effects(
                                body,
                                &borrows_env,
                                &roots,
                                copies,
                                rvalue,
                                effects,
                            ) {
                                build.mark_effects(node_effects);
                            }
                        }
                        _ => {}
                    }
                    build.touch(point);
                }
            }
            let node_points: Vec<(u32, HashSet<Point>)> = build
                .nodes
                .iter()
                .map(|node| (node.canonical_id, node.points.clone()))
                .collect();
            enters.push(((block_index as u32, stmt_index as u32), node_points));
            out.push(build.finish(&spans, &live.first_def, *iteration, *request));
        }
    }
    assign_parents(&mut out, &enters);
    (out, enters)
}

/// A region's `ParallelEnter` point and, per node, its canonical id and the points it covers.
type RegionEnter = (Point, Vec<(u32, HashSet<Point>)>);

/// Phase 47 rev 70: ties each nested region to the node that contains its `ParallelEnter` (the
/// innermost one: the node covering the fewest points) and names its nodes by path. The runtime
/// and `ParallelNodeId` are untouched; the path is an analysis and report spelling only.
fn assign_parents(regions: &mut [ParallelRegion], enters: &[RegionEnter]) {
    let parents: Vec<Option<RegionParent>> = (0..regions.len())
        .map(|i| {
            let enter = enters[i].0;
            let mut best: Option<(usize, RegionParent)> = None;
            for (j, (_, nodes)) in enters.iter().enumerate() {
                if j == i {
                    continue;
                }
                for (id, points) in nodes {
                    if points.contains(&enter) && best.is_none_or(|(size, _)| points.len() < size) {
                        best = Some((
                            points.len(),
                            RegionParent {
                                region: j,
                                node: *id,
                            },
                        ));
                    }
                }
            }
            best.map(|(_, parent)| parent)
        })
        .collect();
    // A parent encloses its child strictly, so the chain ends at a top-level region; the depth
    // bound only guards a malformed CFG.
    fn prefix(index: usize, parents: &[Option<RegionParent>], depth: usize) -> String {
        let Some(parent) = parents[index] else {
            return String::new();
        };
        if depth > parents.len() {
            return String::new();
        }
        let above = prefix(parent.region, parents, depth + 1);
        if above.is_empty() {
            format!("N{}", parent.node)
        } else {
            format!("{above}.N{}", parent.node)
        }
    }
    for (index, region) in regions.iter_mut().enumerate() {
        region.parent = parents[index];
        region.id_prefix = prefix(index, &parents, 0);
    }
}

/// The place each entry of a node's `reads`/`writes` index names, as a label
/// (`frame_input`, `stats.hits`), with whether the declaration writes it. Built from
/// the same span table `parallel_regions` indexes into, so a node's indices address it
/// directly — this is what `--explain-parallel` renders (design §55).
pub fn access_labels(
    mir: &mir::Mir,
    body: &MirBody,
    live: &FnLive,
    defs: &DefTable,
    effects: &EffectMap,
    copies: &HashSet<LocalId>,
) -> Vec<(String, bool)> {
    access_spans(mir, body, live, effects, copies)
        .into_iter()
        .map(|span| {
            (
                place_label(body, defs, span.base, &span.path, span.index),
                span.write,
            )
        })
        .collect()
}

/// A place's label: the binding it is rooted at, a literal element index when
/// present, then its field path. An empty label marks a place with no user-level
/// name - the lowering's synthetic temporaries (`$tmp`) - which the report skips
/// rather than showing as a place a program named.
fn place_label(
    body: &MirBody,
    defs: &DefTable,
    base: LocalId,
    path: &[DefId],
    index: Option<u64>,
) -> String {
    if let Some(def) = storage_def(base) {
        let mut out = defs.get(def).name.to_string();
        for field in path {
            out.push('.');
            out.push_str(defs.get(*field).name.as_ref());
        }
        return out;
    }
    let Some(local) = body.locals.iter().find(|local| local.id == base) else {
        return String::new();
    };
    let name = local.name.as_ref();
    if name.starts_with('$') {
        return String::new();
    }
    let mut out = name.to_string();
    if let Some(index) = index {
        out.push_str(&format!("[{index}]"));
    }
    for field in path {
        out.push('.');
        out.push_str(defs.get(*field).name.as_ref());
    }
    out
}

/// The region's **maximum static width** (design §55): the largest number of nodes on one
/// level of the longest-path layering — how many nodes could run at once if every
/// dependency were respected. The edge table only ever orders a source-order pair, so a
/// predecessor's level is final by the time its successor is reached.
pub fn static_width(region: &ParallelRegion) -> u32 {
    let position = |id: u32| region.nodes.iter().position(|node| node.canonical_id == id);
    let mut level = vec![0u32; region.nodes.len()];
    for (index, node) in region.nodes.iter().enumerate() {
        for edge in region
            .edges
            .iter()
            .filter(|edge| edge.to == node.canonical_id)
        {
            if let Some(from) = position(edge.from) {
                level[index] = level[index].max(level[from] + 1);
            }
        }
    }
    let mut counts = vec![
        0u32;
        level
            .iter()
            .copied()
            .max()
            .map_or(0, |top| top as usize + 1)
    ];
    for depth in &level {
        counts[*depth as usize] += 1;
    }
    counts.iter().copied().max().unwrap_or(0)
}

/// The longest dependence chain of a region, as canonical ids from the first node to the last
/// (Phase 47 rev 69, the `E4717` note): the nodes at the deepest level of the layering the static
/// width counts, walked back through the lowest-numbered predecessor one level up.
pub fn critical_chain(region: &ParallelRegion) -> Vec<u32> {
    let position = |id: u32| region.nodes.iter().position(|node| node.canonical_id == id);
    let mut level = vec![0u32; region.nodes.len()];
    for (index, node) in region.nodes.iter().enumerate() {
        for edge in region
            .edges
            .iter()
            .filter(|edge| edge.to == node.canonical_id)
        {
            if let Some(from) = position(edge.from) {
                level[index] = level[index].max(level[from] + 1);
            }
        }
    }
    let Some((mut at, _)) = level
        .iter()
        .enumerate()
        .max_by_key(|(index, depth)| (**depth, std::cmp::Reverse(*index)))
    else {
        return Vec::new();
    };
    let mut chain = vec![region.nodes[at].canonical_id];
    while level[at] > 0 {
        let wanted = level[at] - 1;
        let Some(previous) = region
            .edges
            .iter()
            .filter(|edge| edge.to == region.nodes[at].canonical_id)
            .filter_map(|edge| position(edge.from))
            .filter(|from| level[*from] == wanted)
            .min()
        else {
            break;
        };
        at = previous;
        chain.push(region.nodes[at].canonical_id);
    }
    chain.reverse();
    chain
}

/// The `E4717` performance note of a region (Phase 47 rev 69, shown under `--explain-parallel`):
/// a region of at least two nodes whose dependencies leave a static width of 1 runs serially
/// whatever the executor offers, and the note names the chain that does it. `None` for any other
/// region (a single node, a `parallel for`, or one with independent nodes).
pub fn serialized_note(region: &ParallelRegion) -> Option<String> {
    if region.iteration || region.nodes.len() < 2 || static_width(region) != 1 {
        return None;
    }
    let chain: Vec<String> = critical_chain(region)
        .iter()
        .map(|id| region.node_name(*id))
        .collect();
    Some(format!(
        "performance note[E4717]: the region is serialized by its dependencies (static width 1); critical chain: {}",
        chain.join(" -> ")
    ))
}

/// One edge's reason as report text, naming the place from the report's access table `labels`
/// (`access_labels`): `write after read: x`, `join;`, or `N0 has opaque effects`.
pub fn edge_reason_text(
    region: &ParallelRegion,
    reason: &EdgeReason,
    labels: &[(String, bool)],
) -> String {
    match reason {
        EdgeReason::Data {
            kind,
            from_access,
            to_access,
        } => {
            let what = match kind {
                DependenceKind::ReadAfterWrite => "read after write",
                DependenceKind::WriteAfterRead => "write after read",
                DependenceKind::WriteAfterWrite => "write after write",
            };
            let name = [*from_access, *to_access]
                .iter()
                .filter_map(|index| labels.get(*index))
                .map(|(label, _)| label.as_str())
                .find(|label| !label.is_empty())
                .unwrap_or("a place");
            format!("{what}: {name}")
        }
        EdgeReason::Phase => "join;".to_string(),
        EdgeReason::Unlocalized { node, cause } => {
            let what = match cause {
                UnlocalizedCause::Opaque => "opaque effects",
                UnlocalizedCause::Cancellation => "a cancellation point",
                UnlocalizedCause::State => "effects on state no place names",
            };
            format!("{} has {what}", region.node_name(*node))
        }
    }
}

/// One `parallel for` body write that conflicts across iterations (E4701).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IterationConflict {
    /// The span to report: the offending place, or the offending call.
    pub span: span::Span,
    /// What is written, for the diagnostic message.
    pub place: String,
}

/// The E4701 check: a `parallel for` iteration writes a place carried across
/// iterations, so the loop has no defined parallel meaning. The frozen remedies
/// are reduce, `Atomic`, `Shared`, or disjoint partitioning; the diagnostic names
/// them.
///
/// The accepted primary path is the **disjoint** write — an element store
/// (`items[i] = v`) and any write to a place the iteration itself defines — and a
/// read-only body. Recorded boundary: v1 checks the place (an outer local, a
/// global or local `static`, a field of an outer aggregate, an effectful or
/// indirect call), not whether an element store index depends on the iteration;
pub fn iteration_conflicts(
    body: &MirBody,
    live: &FnLive,
    effects: &EffectMap,
    defs: &DefTable,
    exempt: &[DefId],
    borrows_env: &std::collections::BTreeSet<u32>,
) -> Vec<IterationConflict> {
    // The region markers are emitted in the region *statement order*, while the
    // loop body lives in blocks the lowering appends afterwards, so the blocks
    // that belong to an iteration region are found by walking the CFG from the
    // region entry to the region exit rather than by block order.
    let mut out = Vec::new();
    // Phase 47 increment E: a `let reduce` accumulator and a `let local` slot
    // are legal cross-iteration targets. The checker has already fixed a
    // reducer's update form to its declared combine operator, so a write that
    // reaches MIR here is a combine, not a conflicting ordinary write.
    let parallel_storage: Vec<LocalId> = body
        .locals
        .iter()
        .filter(|l| l.parallel.is_some())
        .map(|l| l.id)
        .collect();
    for (block_index, block) in body.blocks.iter().enumerate() {
        diag::cancel::checkpoint();
        for (stmt_index, stmt) in block.stmts.iter().enumerate() {
            diag::cancel::checkpoint();
            let Stmt::ParallelEnter { iteration, .. } = stmt else {
                continue;
            };
            if !*iteration {
                continue;
            }
            let Some(exit) = region_exit_block(body, block_index as BlockId) else {
                continue;
            };
            let start: Point = (block_index as u32, stmt_index as u32);
            let region = region_blocks(body, block_index as BlockId, exit);
            for b in region {
                // The entry block also holds the statements that precede the
                // region, so only what follows the marker belongs to it; a
                // sibling `ParallelExit` (the same-block case) ends the scan.
                let entry = b == block_index as BlockId;
                let from = if entry { stmt_index + 1 } else { 0 };
                for stmt in body.blocks[b as usize].stmts.iter().skip(from) {
                    diag::cancel::checkpoint();
                    if matches!(stmt, Stmt::ParallelExit) {
                        break;
                    }
                    let conflict = match stmt {
                        Stmt::GlobalStore { def, .. } => {
                            let target = defs.get(*def);
                            Some((target.span, format!("the global `{}`", target.name)))
                        }
                        Stmt::StaticStore { id, .. } => {
                            let target = defs.get(id.def);
                            Some((target.span, format!("the local `static` `{}`", target.name)))
                        }
                        Stmt::Assign(local, rvalue) => {
                            if parallel_storage.contains(local) {
                                None
                            } else {
                                match rvalue {
                                    Rvalue::Call { def, span, .. } => {
                                        // Synchronized library calls keep their ordinary
                                        // CPU-work effects, including callbacks and drops.
                                        if !exempt.contains(def)
                                            && defs.concurrent_map_operation(*def).is_none()
                                            && defs.synchronized_borrows(*def).is_empty()
                                            && call_may_write_anything(rvalue, effects)
                                        {
                                            Some((
                                                *span,
                                                format!("the call to `{}`", defs.get(*def).name),
                                            ))
                                        } else {
                                            None
                                        }
                                    }
                                    // A47-16: a closure whose every target is known and keeps its
                                    // environment by value is judged by its own effects.
                                    Rvalue::CallClosure { callee, .. }
                                        if closure_call_is_local(
                                            body,
                                            callee,
                                            effects,
                                            borrows_env,
                                        ) =>
                                    {
                                        None
                                    }
                                    Rvalue::CallClosure { .. }
                                    | Rvalue::VirtualCall { .. }
                                    | Rvalue::InterfaceCall { .. } => Some((
                                        local_span(body, *local),
                                        "an indirect or dynamic call".to_string(),
                                    )),
                                    Rvalue::IndexSet { base, index, .. } => {
                                        // A store into a slot-local's own element is that
                                        // slot's mutation, not a shared place (increment E).
                                        let slot_base = match base {
                                            Operand::Copy(b) | Operand::Move(b) => {
                                                parallel_storage.contains(b)
                                            }
                                            _ => false,
                                        };
                                        // An element store is the disjoint primary path only when
                                        // its index belongs to the iteration; a constant or an outer
                                        // index can make two iterations write the same element.
                                        if slot_base || iteration_derived(live, index, start) {
                                            None
                                        } else {
                                            Some(match base {
                                                Operand::Copy(local) | Operand::Move(local) => (
                                                    local_span(body, *local),
                                                    format!(
                                                        "an element of `{}`",
                                                        local_name(body, *local)
                                                    ),
                                                ),
                                                _ => (
                                                    dummy_span(),
                                                    "an element stored through an outer index"
                                                        .to_string(),
                                                ),
                                            })
                                        }
                                    }
                                    _ => {
                                        if is_outer_local(body, live, *local, start) {
                                            Some((
                                                local_span(body, *local),
                                                format!("the outer `{}`", local_name(body, *local)),
                                            ))
                                        } else {
                                            None
                                        }
                                    }
                                }
                            }
                        }
                        Stmt::StoreField { base, .. } | Stmt::StoreTupleField { base, .. } => {
                            // A field write into a slot-local is that slot's own
                            // mutation (Phase 47 increment E).
                            if parallel_storage.contains(base) {
                                None
                            } else if is_outer_local(body, live, *base, start) {
                                Some((
                                    local_span(body, *base),
                                    format!("a field of the outer `{}`", local_name(body, *base)),
                                ))
                            } else {
                                None
                            }
                        }
                        _ => None,
                    };
                    if let Some((span, place)) = conflict {
                        out.push(IterationConflict { span, place });
                    }
                }
            }
        }
    }
    out
}

/// The block an iteration region exits through, following the CFG from its entry.
fn region_exit_block(body: &MirBody, entry: BlockId) -> Option<BlockId> {
    let mut seen: Vec<BlockId> = vec![entry];
    let mut index = 0;
    while index < seen.len() {
        let block = seen[index];
        index += 1;
        for stmt in &body.blocks[block as usize].stmts {
            diag::cancel::checkpoint();
            if matches!(stmt, Stmt::ParallelExit) {
                return Some(block);
            }
        }
        for next in cfg::successors(&body.blocks[block as usize]) {
            diag::cancel::checkpoint();
            if !seen.contains(&next) {
                seen.push(next);
            }
        }
    }
    None
}

/// Every block reachable from the region entry without passing through the exit
/// block, including the entry itself.
fn region_blocks(body: &MirBody, entry: BlockId, exit: BlockId) -> Vec<BlockId> {
    let mut seen: Vec<BlockId> = vec![entry];
    let mut index = 0;
    while index < seen.len() {
        let block = seen[index];
        index += 1;
        if block == exit {
            continue;
        }
        for next in cfg::successors(&body.blocks[block as usize]) {
            diag::cancel::checkpoint();
            if next != exit && !seen.contains(&next) {
                seen.push(next);
            }
        }
    }
    seen
}

/// True when `local` was defined before the region that starts at `start`.
fn is_outer_local(body: &MirBody, live: &FnLive, local: LocalId, start: Point) -> bool {
    // Compiler-minted scratch (loop cursors, drop flags, staging temps — the
    // lowering names them with a leading `$`) is per-iteration by construction,
    // so only user places can conflict across iterations.
    if let Some(decl) = body.locals.iter().find(|l| l.id == local) {
        if decl.name.as_ref().starts_with('$') {
            return false;
        }
    }
    match live.first_def.get(&local).copied() {
        Some(def) => def < start,
        // No definition point: a parameter, so it belongs to the enclosing
        // function rather than to one iteration.
        None => true,
    }
}

fn local_span(body: &MirBody, local: LocalId) -> span::Span {
    body.locals
        .iter()
        .find(|l| l.id == local)
        .map(|l| l.span)
        .unwrap_or_else(dummy_span)
}

fn local_name(body: &MirBody, local: LocalId) -> String {
    body.locals
        .iter()
        .find(|l| l.id == local)
        .map(|l| l.name.to_string())
        .unwrap_or_else(|| format!("%{local}"))
}

fn dummy_span() -> span::Span {
    span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0))
}

/// True when the index operand belongs to the iteration: a local the iteration
/// itself defines (the loop binding, its cursor, or an element temp). A constant
/// index, or one defined before the region, cannot make two iterations disjoint.
fn iteration_derived(live: &FnLive, index: &Operand, start: Point) -> bool {
    match index {
        Operand::Copy(local) | Operand::Move(local) => {
            matches!(live.def_point.get(local).copied(), Some(def) if def >= start)
        }
        _ => false,
    }
}

/// Whether the captured value at environment `index` of a pooled `parallel for` body
/// may be written by the body. Fail-closed: a use that is not a plain read (an index
/// read, a length, a print, arithmetic, a branch) counts as a write, so an unclassified
/// capture is refused rather than accepted. `EnvAddr` (a compiler-known atomic or shared
/// receiver) is not a plain write: its operations are the remedy E4701 names.
/// Whether the outlined body stores into the captured place at `index`, in any element or field: the
/// region-level write of a `parallel for` (Phase 54 rev 9, condition 6). Unlike `env_capture_written`, an
/// element store at the iteration index counts: a live view of the place in another statement may denote
/// the element that a body writes, so the write is a conflict at the statement.
fn captured_stored(body: &mir::MirBody, index: u32) -> bool {
    let mut temps: HashSet<LocalId> = HashSet::new();
    for block in &body.blocks {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            match stmt {
                Stmt::Assign(dst, Rvalue::EnvLoad { index: ix, .. }) if *ix == index => {
                    temps.insert(*dst);
                }
                Stmt::StoreEnv {
                    index: ix,
                    by_ref: true,
                    ..
                } if *ix == index => return true,
                _ => {}
            }
        }
    }
    loop {
        diag::cancel::checkpoint();
        let before = temps.len();
        for block in &body.blocks {
            diag::cancel::checkpoint();
            for stmt in &block.stmts {
                diag::cancel::checkpoint();
                if let Stmt::Assign(
                    dst,
                    Rvalue::AccessIndexRef { base, .. } | Rvalue::IndexAddr { base, .. },
                ) = stmt
                {
                    if matches!(base, Operand::Copy(l) | Operand::Move(l) if temps.contains(l)) {
                        temps.insert(*dst);
                    }
                }
            }
        }
        if temps.len() == before {
            break;
        }
    }
    body.blocks.iter().any(|block| {
        block.stmts.iter().any(|stmt| match stmt {
            Stmt::Assign(_, Rvalue::IndexSet { base, .. }) => {
                matches!(base, Operand::Copy(l) | Operand::Move(l) if temps.contains(l))
            }
            Stmt::StoreField { base, .. } | Stmt::StoreTupleField { base, .. } => {
                temps.contains(base)
            }
            _ => false,
        })
    })
}

fn env_capture_written(body: &mir::MirBody, index: u32, exempt: &[DefId], defs: &DefTable) -> bool {
    let mut temps: HashSet<LocalId> = HashSet::new();
    for block in &body.blocks {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            match stmt {
                Stmt::Assign(dst, Rvalue::EnvLoad { index: ix, .. }) if *ix == index => {
                    temps.insert(*dst);
                }
                // A by-reference capture is the frame local itself: storing into it writes it.
                Stmt::StoreEnv {
                    index: ix,
                    by_ref: true,
                    ..
                } if *ix == index => return true,
                _ => {}
            }
        }
    }
    if temps.is_empty() {
        return false;
    }
    // An element reference of a captured value (`items[0]`, a field of it) is the same
    // captured storage: track it as well, so a later use of it is classified too.
    loop {
        diag::cancel::checkpoint();
        let before = temps.len();
        for block in &body.blocks {
            diag::cancel::checkpoint();
            for stmt in &block.stmts {
                diag::cancel::checkpoint();
                if let Stmt::Assign(
                    dst,
                    Rvalue::AccessIndexRef { base, .. } | Rvalue::IndexAddr { base, .. },
                ) = stmt
                {
                    if matches!(base, Operand::Copy(l) | Operand::Move(l) if temps.contains(l)) {
                        temps.insert(*dst);
                    }
                }
            }
        }
        if temps.len() == before {
            break;
        }
    }
    // Locals derived from the body's parameters (the iteration index): an element store
    // at such an index is the disjoint primary path, not a conflict across iterations.
    let mut derived: HashSet<LocalId> = body
        .locals
        .iter()
        .take(body.arg_count)
        .map(|l| l.id)
        .collect();
    loop {
        diag::cancel::checkpoint();
        let before = derived.len();
        for block in &body.blocks {
            diag::cancel::checkpoint();
            for stmt in &block.stmts {
                diag::cancel::checkpoint();
                if let Stmt::Assign(dst, rv) = stmt {
                    if matches!(rv, Rvalue::EnvLoad { .. } | Rvalue::EnvAddr { .. }) {
                        continue;
                    }
                    let ops = mir::walk::rvalue_operands(rv);
                    if !ops.is_empty()
                        && ops.iter().all(|op| match op {
                            Operand::Copy(l) | Operand::Move(l) => derived.contains(l),
                            Operand::Const(..) => true,
                        })
                    {
                        derived.insert(*dst);
                    }
                }
            }
        }
        if derived.len() == before {
            break;
        }
    }
    let uses =
        |op: &Operand| matches!(op, Operand::Copy(l) | Operand::Move(l) if temps.contains(l));
    let iteration_index = |op: &Operand| match op {
        Operand::Copy(l) | Operand::Move(l) => derived.contains(l),
        Operand::Const(..) => false,
    };
    for block in &body.blocks {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            match stmt {
                Stmt::Assign(_, Rvalue::EnvLoad { .. } | Rvalue::EnvAddr { .. }) => {}
                // A plain read of the captured value (an index read, a length, a print, a field).
                Stmt::Assign(_, Rvalue::Index(..)) => {}
                // An element reference or address is the captured storage itself; a write
                // through it is classified at its use, not here.
                Stmt::Assign(_, Rvalue::IndexAddr { .. } | Rvalue::AccessIndexRef { .. }) => {}
                // A compiler-known atomic operation on a captured element is the remedy E4701
                // names (`items[0].fetch_add(1)`), not a conflicting write. Its value operands
                // are reads of the captured value, which are fail-closed like any other use.
                Stmt::Assign(
                    _,
                    Rvalue::Atomic {
                        place,
                        value,
                        expected,
                        ..
                    },
                ) if uses(place) => {
                    if value.as_ref().is_some_and(uses) || expected.as_ref().is_some_and(uses) {
                        return true;
                    }
                }
                // An element store at the iteration index is disjoint; a store at any other
                // index (a constant, an outer value) carries across iterations.
                Stmt::Assign(
                    _,
                    Rvalue::IndexSet {
                        base, index, value, ..
                    },
                ) if uses(base) => {
                    if uses(value) || !iteration_index(index) {
                        return true;
                    }
                }
                Stmt::Assign(_, Rvalue::IndexSet { .. }) => {}
                // The failure recorder and ConcurrentMap protect only their receiver.
                // Queue producers also borrow a specific cancellation argument.
                // Check every occurrence, including repeated uses in the same call.
                Stmt::Assign(_, Rvalue::Call { def, args, .. }) => {
                    for (position, arg) in args.iter().enumerate() {
                        if !uses(arg) {
                            continue;
                        }
                        if position == 0
                            && (exempt.contains(def)
                                || defs.concurrent_map_operation(*def).is_some())
                        {
                            continue;
                        }
                        if !matches!(arg, Operand::Copy(_))
                            || !defs.synchronized_borrows(*def).contains(&position)
                        {
                            return true;
                        }
                    }
                }
                Stmt::Assign(_, Rvalue::Len(op, _) | Rvalue::Print(op)) if uses(op) => {}
                Stmt::Assign(_, Rvalue::Field(op, _, _)) if uses(op) => {}
                Stmt::Assign(_, Rvalue::Binary(_, a, b)) if uses(a) || uses(b) => {}
                other => {
                    if mir::walk::stmt_operands(other).iter().any(|op| uses(op)) {
                        return true;
                    }
                    if let Stmt::StoreField { base, .. } | Stmt::StoreTupleField { base, .. } =
                        other
                    {
                        if temps.contains(base) {
                            return true;
                        }
                    }
                }
            }
        }
        if let Terminator::Return(Some(op)) = &block.term {
            if uses(op) {
                return true;
            }
        }
    }
    false
}

/// The frame local a pooled body capture refers to: a by-value capture is the local
/// itself; a by-reference capture is the address of the local.
fn capture_source(body: &mir::MirBody, capture: &Operand) -> Option<LocalId> {
    let local = operand_local_of(capture)?;
    for block in &body.blocks {
        diag::cancel::checkpoint();
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            if let Stmt::Assign(dst, Rvalue::AddressOf(Operand::Copy(src) | Operand::Move(src))) =
                stmt
            {
                if *dst == local {
                    return Some(*src);
                }
            }
        }
    }
    Some(local)
}

fn operand_local_of(op: &Operand) -> Option<LocalId> {
    match op {
        Operand::Copy(l) | Operand::Move(l) => Some(*l),
        Operand::Const(..) => None,
    }
}

/// The captures of each pooled `parallel for` statement in `body` (Phase 54 rev 9, condition 6): the
/// captured source local, the statement's point, and whether the outlined body writes it. The body runs
/// to completion within the statement, so every capture is an access of its source at that point, and a
/// live view of the source conflicts with it as with any other access. A `reduce`/`local` binding (a
/// per-slot combine) and a compiler temporary are not outer places and are left out.
pub fn pooled_capture_points(
    mir: &mir::Mir,
    body: &MirBody,
) -> Vec<(LocalId, (BlockId, u32), bool)> {
    let mut out = Vec::new();
    for (b, block) in body.blocks.iter().enumerate() {
        diag::cancel::checkpoint();
        for (i, stmt) in block.stmts.iter().enumerate() {
            diag::cancel::checkpoint();
            let Stmt::Assign(_, Rvalue::ParallelFor { closure, .. }) = stmt else {
                continue;
            };
            let Some(closure_local) = operand_local_of(closure) else {
                continue;
            };
            let ctor = body
                .blocks
                .iter()
                .flat_map(|b| b.stmts.iter())
                .find_map(|s| match s {
                    Stmt::Assign(dst, Rvalue::ClosureCtor { id, captures, .. })
                        if *dst == closure_local =>
                    {
                        Some((*id, captures.clone()))
                    }
                    _ => None,
                });
            let Some((id, captures)) = ctor else {
                continue;
            };
            let Some(pooled) = mir.bodies.iter().find(|b| b.closure == Some(id)) else {
                continue;
            };
            for (index, capture) in captures.iter().enumerate() {
                let Some(source) = capture_source(body, capture) else {
                    continue;
                };
                let Some(decl) = body.locals.iter().find(|l| l.id == source) else {
                    continue;
                };
                if decl.parallel.is_some() || decl.name.starts_with('$') {
                    continue;
                }
                out.push((
                    source,
                    (b as BlockId, i as u32),
                    captured_stored(pooled, index as u32),
                ));
            }
        }
    }
    out
}

/// E4701 for pooled `parallel for` bodies (Phase 47 §5, Phase 54 rev 10 condition 6).
/// A pooled range body is outlined into a closure, so the serial region checks in
/// `iteration_conflicts` never see its writes. Here the captures of each pooled body
/// are classified: a write to a captured outer place is the same conflict as the
/// serial form. Locals marked `reduce`/`local` are legal combines and are skipped.
pub fn pooled_capture_conflicts(
    mir: &mir::Mir,
    cx: &ty::TyCtx,
    defs: &DefTable,
) -> Vec<IterationConflict> {
    pooled_capture_conflicts_with_codes(mir, cx, defs, &[])
        .into_iter()
        .map(|(_, conflict)| conflict)
        .collect()
}

/// The owner a body local views: follow a reference (`AccessRef`) or a copy of a named
/// local back to the local that owns the storage. A copy from a compiler temporary (an
/// array literal) stops there: that temporary is the owner's initializer, not a view.
fn view_root(body: &MirBody, local: LocalId) -> LocalId {
    let mut current = local;
    for _ in 0..16 {
        let next = body
            .blocks
            .iter()
            .flat_map(|b| b.stmts.iter())
            .find_map(|s| match s {
                Stmt::Assign(
                    dst,
                    Rvalue::AccessRef {
                        base: Operand::Copy(src) | Operand::Move(src),
                        ..
                    },
                ) if *dst == current => Some(*src),
                Stmt::Assign(dst, Rvalue::Use(Operand::Copy(src) | Operand::Move(src)))
                    if *dst == current =>
                {
                    let named = body
                        .locals
                        .iter()
                        .find(|l| l.id == *src)
                        .is_some_and(|l| !l.name.starts_with('$'));
                    named.then_some(*src)
                }
                _ => None,
            });
        match next {
            Some(src) => current = src,
            None => break,
        }
    }
    current
}

/// The pooled captures that conflict, each with the diagnostic code: E4701 for a write to a
/// carried place, and E1101 for a captured view of an owner the same body writes (the
/// serial form reports that pair as a live access; the pooled form agrees with it).
pub fn pooled_capture_conflicts_with_codes(
    mir: &mir::Mir,
    cx: &ty::TyCtx,
    defs: &DefTable,
    exempt: &[DefId],
) -> Vec<(&'static str, IterationConflict)> {
    let is_slice = |body: &MirBody, local: LocalId| {
        body.locals.iter().find(|l| l.id == local).is_some_and(|l| {
            matches!(
                cx.kind(cx.resolve(l.ty)),
                TyKind::Slice(_) | TyKind::OwnedSlice(_)
            )
        })
    };
    let mut out = Vec::new();
    for body in &mir.bodies {
        diag::cancel::checkpoint();
        for block in &body.blocks {
            diag::cancel::checkpoint();
            for stmt in &block.stmts {
                diag::cancel::checkpoint();
                let Stmt::Assign(_, Rvalue::ParallelFor { closure, .. }) = stmt else {
                    continue;
                };
                let Some(closure_local) = operand_local_of(closure) else {
                    continue;
                };
                let ctor = body
                    .blocks
                    .iter()
                    .flat_map(|b| b.stmts.iter())
                    .find_map(|s| match s {
                        Stmt::Assign(dst, Rvalue::ClosureCtor { id, captures, .. })
                            if *dst == closure_local =>
                        {
                            Some((*id, captures.clone()))
                        }
                        _ => None,
                    });
                let Some((id, captures)) = ctor else {
                    continue;
                };
                let Some(pooled) = mir.bodies.iter().find(|b| b.closure == Some(id)) else {
                    continue;
                };
                // The outlined body writes program storage directly: a global or a local
                // `static` is carried across iterations exactly as the serial form's
                // `Stmt::GlobalStore`/`Stmt::StaticStore` arms report it (E4701). The
                // pooled body has no `ParallelEnter` marker, so `iteration_conflicts`
                // never reaches these stores.
                for pooled_block in &pooled.blocks {
                    diag::cancel::checkpoint();
                    for pooled_stmt in &pooled_block.stmts {
                        diag::cancel::checkpoint();
                        let conflict = match pooled_stmt {
                            Stmt::GlobalStore { def, .. } => {
                                let target = defs.get(*def);
                                Some((target.span, format!("the global `{}`", target.name)))
                            }
                            Stmt::StaticStore { id, .. } => {
                                let target = defs.get(id.def);
                                Some((target.span, format!("the local `static` `{}`", target.name)))
                            }
                            _ => None,
                        };
                        if let Some((span, place)) = conflict {
                            out.push(("E4701", IterationConflict { span, place }));
                        }
                    }
                }
                // Per capture: its source local, the source's declaration, whether the body
                // writes it, and (for a by-value capture) the outer local the body receives.
                let mut caps: Vec<(LocalId, bool, bool)> = Vec::new();
                for (index, capture) in captures.iter().enumerate() {
                    let Some(source) = capture_source(body, capture) else {
                        continue;
                    };
                    let Some(decl) = body.locals.iter().find(|l| l.id == source) else {
                        continue;
                    };
                    if decl.parallel.is_some() || decl.name.starts_with('$') {
                        continue;
                    }
                    let written = env_capture_written(pooled, index as u32, exempt, defs);
                    if written {
                        out.push((
                            "E4701",
                            IterationConflict {
                                span: decl.span,
                                place: decl.name.to_string(),
                            },
                        ));
                    }
                    // A view is live for the region whether it is captured by value or by reference.
                    caps.push((source, written, is_slice(body, source)));
                }
                // A captured view of an owner that the body writes: the view is a live read of
                // that owner (condition 6), the same pair the serial form reports as E1101.
                for &(view, _, _) in caps.iter().filter(|c| c.2) {
                    let owner = view_root(body, view);
                    if owner == view {
                        continue;
                    }
                    if !caps.iter().any(|&(s, w, _)| s == owner && w) {
                        continue;
                    }
                    if let Some(decl) = body.locals.iter().find(|l| l.id == owner) {
                        out.push((
                            "E1101",
                            IterationConflict {
                                span: decl.span,
                                place: decl.name.to_string(),
                            },
                        ));
                    }
                }
            }
        }
    }
    out
}

/// One open `parallel` region while the verifier walks a body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct OpenRegion {
    /// The canonical id of the last node seen: `-1` before the first, `-2` once two paths
    /// disagree (no claim is made after a join that merges different histories).
    last: i64,
    /// A node of this region recorded its failure, so the region must end before another node.
    failed: bool,
    /// The `parallel for` form, whose single node is the loop.
    iteration: bool,
}

/// Phase 47 rev 71: the **edge-completeness cross-check**. A node that uses a value another node
/// of its region defined must be ordered after it, or a dependent could run on data its producer
/// never made. The edge table decides that from access spans and liveness intervals; this check
/// asks the same question a second way, from reaching definitions on the MIR CFG: for every use in
/// node `j` of a local whose reaching definition lies in an earlier node `i` of the same region
/// (overlapping field paths, equal or unknown element indices), a chain of edges must lead from `i`
/// to `j`. A missing one is an internal error (E4716): the analysis lost an edge. The same holds
/// for a write in node `j` of a place a definition of an earlier node also writes
/// (write-after-write, rev 73), and for a read of that place an earlier node made that reaches the
/// write (write-after-read, rev 74). `join;` and unlocalized effects are the table's own.
pub fn verify_edge_completeness(
    mir: &mir::Mir,
    liveness: &MirLiveness,
    effects: &EffectMap,
    checked: &ty::CheckResult,
) -> Vec<diag::Diagnostic> {
    let mut errors = Vec::new();
    for body in &mir.bodies {
        diag::cancel::checkpoint();
        if !body
            .blocks
            .iter()
            .flat_map(|block| block.stmts.iter())
            .any(|stmt| matches!(stmt, Stmt::ParallelNode { .. }))
        {
            continue;
        }
        let Some(live) = liveness.functions.get(&body.key) else {
            continue;
        };
        let copies = crate::mir_access::copy_locals(
            body,
            &checked.cx,
            &checked.tables,
            &checked.struct_instances,
        );
        let (regions, enters) = regions_with_points(mir, body, live, effects, &copies);
        let borrows_env = body_borrows_env(mir, body);
        verify_body_edges(
            body,
            &borrows_env,
            effects,
            &copies,
            &regions,
            &enters,
            &mut errors,
        );
    }
    errors
}

fn verify_body_edges(
    body: &MirBody,
    borrows_env: &std::collections::BTreeSet<u32>,
    effects: &EffectMap,
    copies: &HashSet<LocalId>,
    regions: &[ParallelRegion],
    enters: &[RegionEnter],
    errors: &mut Vec<diag::Diagnostic>,
) {
    let spans = flow_spans(body, borrows_env, effects, copies);
    let defs: Vec<usize> = (0..spans.len()).filter(|i| spans[*i].write).collect();
    if defs.is_empty() {
        return;
    }
    // Statements that overwrite a whole local kill its earlier definitions.
    let kills: HashSet<(Point, LocalId)> = body
        .blocks
        .iter()
        .enumerate()
        .flat_map(|(b, block)| {
            block
                .stmts
                .iter()
                .enumerate()
                .filter_map(move |(i, stmt)| match stmt {
                    Stmt::Assign(target, _) => Some(((b as u32, i as u32), *target)),
                    _ => None,
                })
        })
        .collect();
    // The spans at a point, reads first: a statement reads before it writes, so a whole write
    // clears the reads of its own statement along with the earlier definitions.
    let spans_at = |point: Point| -> Vec<usize> {
        let mut at: Vec<usize> = (0..spans.len())
            .filter(|i| spans[*i].start == point)
            .collect();
        at.sort_by_key(|i| spans[*i].write);
        at
    };
    // Forward reaching accesses: block entry states by local, the spans (definitions and reads)
    // that reach a point with no whole write of the local in between.
    type State = std::collections::HashMap<LocalId, HashSet<usize>>;
    let transfer = |state: &mut State, point: Point| {
        for index in spans_at(point) {
            let span = &spans[index];
            let whole = span.write
                && span.path.is_empty()
                && span.index.is_none()
                && span.direct
                && kills.contains(&(point, span.base));
            let entry = state.entry(span.base).or_default();
            if whole {
                entry.clear();
            }
            entry.insert(index);
        }
    };
    let mut entry: Vec<Option<State>> = vec![None; body.blocks.len()];
    entry[body.entry as usize] = Some(State::new());
    let mut changed = true;
    while changed {
        diag::cancel::checkpoint();
        changed = false;
        for b in 0..body.blocks.len() {
            diag::cancel::checkpoint();
            let Some(mut state) = entry[b].clone() else {
                continue;
            };
            for index in 0..body.blocks[b].stmts.len() {
                diag::cancel::checkpoint();
                transfer(&mut state, (b as u32, index as u32));
            }
            for succ in cfg::successors(&body.blocks[b]) {
                diag::cancel::checkpoint();
                let slot = &mut entry[succ as usize];
                match slot {
                    None => {
                        *slot = Some(state.clone());
                        changed = true;
                    }
                    Some(existing) => {
                        for (local, set) in &state {
                            let into = existing.entry(*local).or_default();
                            for def in set {
                                if into.insert(*def) {
                                    changed = true;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let mut seen: HashSet<(usize, usize, usize, LocalId, u8)> = HashSet::new();
    for (region_index, region) in regions.iter().enumerate() {
        if region.iteration || region.nodes.len() < 2 {
            continue;
        }
        let node_points = &enters[region_index].1;
        let node_of = |point: Point| -> Option<usize> {
            node_points
                .iter()
                .position(|(_, points)| points.contains(&point))
        };
        // The transitive closure of the region's edges, by node position.
        let position = |id: u32| region.nodes.iter().position(|n| n.canonical_id == id);
        let n = region.nodes.len();
        let mut ordered = vec![vec![false; n]; n];
        for edge in &region.edges {
            if let (Some(a), Some(b)) = (position(edge.from), position(edge.to)) {
                ordered[a][b] = true;
            }
        }
        for k in 0..n {
            for a in 0..n {
                for b in 0..n {
                    if ordered[a][k] && ordered[k][b] {
                        ordered[a][b] = true;
                    }
                }
            }
        }
        for (b, block) in body.blocks.iter().enumerate() {
            diag::cancel::checkpoint();
            let Some(mut state) = entry[b].clone() else {
                continue;
            };
            let mut at = None;
            for (index, stmt) in block.stmts.iter().enumerate() {
                diag::cancel::checkpoint();
                let point = (b as u32, index as u32);
                if let Stmt::Loc(span, _) = stmt {
                    at = Some(*span);
                }
                if let Some(user) = node_of(point) {
                    // A read must follow the definition it reads (read-after-write); a write must
                    // follow the definition it overwrites (write-after-write) and every read of
                    // the place that reaches it (write-after-read).
                    for use_index in 0..spans.len() {
                        let used = &spans[use_index];
                        if used.start != point {
                            continue;
                        }
                        let Some(reaching) = state.get(&used.base) else {
                            continue;
                        };
                        for def_index in reaching {
                            let def = &spans[*def_index];
                            // Two reads never order each other.
                            if !def.write && !used.write {
                                continue;
                            }
                            if !alias::paths_overlap(&def.path, &used.path) {
                                continue;
                            }
                            if let (Some(x), Some(y)) = (def.index, used.index) {
                                if x != y {
                                    continue;
                                }
                            }
                            let Some(producer) = node_of(def.start) else {
                                continue;
                            };
                            if producer >= user || ordered[producer][user] {
                                continue;
                            }
                            if !seen.insert((
                                region_index,
                                producer,
                                user,
                                used.base,
                                u8::from(used.write) + u8::from(def.write),
                            )) {
                                continue;
                            }
                            let name = body.locals.iter().find(|decl| decl.id == used.base).map_or(
                                if storage_def(used.base).is_some() {
                                    "program storage"
                                } else {
                                    "a value"
                                },
                                |decl| decl.name.as_ref(),
                            );
                            let (verb, past) = match (used.write, def.write) {
                                (false, _) => ("uses", "defined"),
                                (true, true) => ("writes", "also written"),
                                (true, false) => ("writes", "read"),
                            };
                            let diagnostic = diag::Diagnostic::error(
                                "E4716",
                                format!(
                                    "parallel region edge is missing: {} {verb} `{name}` {past} in {}, and no dependency orders them",
                                    region.node_name(region.nodes[user].canonical_id),
                                    region.node_name(region.nodes[producer].canonical_id),
                                ),
                            );
                            errors.push(match at {
                                Some(span) => {
                                    diagnostic.with_primary(span, "in this region".to_string())
                                }
                                None => diagnostic.unlocated(),
                            });
                        }
                    }
                }
                transfer(&mut state, point);
            }
        }
    }
}

/// Phase 47 rev 68 (increment H4, **E4716**): the node lifecycle of every `parallel` region in
/// `mir`, read from the markers the lowering emits. Two rules, each a violation of design 52:
///
/// - **successor before predecessor**: along any path the canonical ids of a region's nodes are
///   `0, 1, 2, ...` in order (the DAG's edges only go forward, so a node out of order means a
///   successor ran before its predecessor);
/// - **dependent after failed**: once a node recorded its failure (`exempt` names the library's
///   record calls) no other node of that region starts before the region ends (fail-fast, D9).
///
/// A nested region restarts its ids and does not disturb the enclosing one. A hand-written use of
/// `std.parallel.record_node_failure` is the way to reach the second rule; the compiler's own
/// rewrite always leaves the region right after the record.
pub fn verify_regions(mir: &mir::Mir, exempt: &[DefId]) -> Vec<diag::Diagnostic> {
    let mut errors = Vec::new();
    for body in &mir.bodies {
        diag::cancel::checkpoint();
        verify_body_regions(body, exempt, &mut errors);
    }
    errors
}

fn merge_regions(a: Option<Vec<OpenRegion>>, b: &[OpenRegion]) -> Option<Vec<OpenRegion>> {
    match a {
        None => Some(b.to_vec()),
        Some(mut a) if a.len() == b.len() => {
            for (mine, other) in a.iter_mut().zip(b) {
                if mine.last != other.last {
                    mine.last = -2;
                }
                mine.failed |= other.failed;
            }
            Some(a)
        }
        // Different nesting at a join: the regions are malformed for another reason.
        Some(a) => Some(a),
    }
}

fn region_step(
    stmt: &Stmt,
    stack: &mut Vec<OpenRegion>,
    exempt: &[DefId],
    report: &mut dyn FnMut(&str),
) {
    match stmt {
        Stmt::ParallelEnter { iteration, .. } => stack.push(OpenRegion {
            last: -1,
            failed: false,
            iteration: *iteration,
        }),
        Stmt::ParallelExit => {
            stack.pop();
        }
        Stmt::ParallelNode { canonical_id } => {
            if let Some(top) = stack.last_mut() {
                let id = i64::from(*canonical_id);
                if top.failed {
                    report("a node starts after another node of its region recorded its failure");
                }
                if top.last != -2 && id != top.last + 1 {
                    report("region nodes are not started in canonical order");
                }
                top.last = id;
            }
        }
        Stmt::Assign(_, Rvalue::Call { def, .. }) if exempt.contains(def) => {
            if let Some(top) = stack.last_mut() {
                if !top.iteration {
                    top.failed = true;
                }
            }
        }
        _ => {}
    }
}

fn verify_body_regions(body: &MirBody, exempt: &[DefId], errors: &mut Vec<diag::Diagnostic>) {
    if !body
        .blocks
        .iter()
        .flat_map(|block| block.stmts.iter())
        .any(|stmt| matches!(stmt, Stmt::ParallelNode { .. }))
    {
        return;
    }
    let mut entry: Vec<Option<Vec<OpenRegion>>> = vec![None; body.blocks.len()];
    entry[body.entry as usize] = Some(Vec::new());
    let mut changed = true;
    while changed {
        diag::cancel::checkpoint();
        changed = false;
        for b in 0..body.blocks.len() {
            diag::cancel::checkpoint();
            let Some(mut stack) = entry[b].clone() else {
                continue;
            };
            for stmt in &body.blocks[b].stmts {
                diag::cancel::checkpoint();
                region_step(stmt, &mut stack, exempt, &mut |_| {});
            }
            for succ in cfg::successors(&body.blocks[b]) {
                diag::cancel::checkpoint();
                let merged = merge_regions(entry[succ as usize].clone(), &stack);
                if merged != entry[succ as usize] {
                    entry[succ as usize] = merged;
                    changed = true;
                }
            }
        }
    }
    let mut seen: HashSet<String> = HashSet::new();
    for (b, block) in body.blocks.iter().enumerate() {
        diag::cancel::checkpoint();
        let Some(mut stack) = entry[b].clone() else {
            continue;
        };
        let mut at = None;
        for stmt in &block.stmts {
            diag::cancel::checkpoint();
            if let Stmt::Loc(span, _) = stmt {
                at = Some(*span);
            }
            let mut problems: Vec<String> = Vec::new();
            region_step(stmt, &mut stack, exempt, &mut |m| {
                problems.push(m.to_string())
            });
            for message in problems {
                if !seen.insert(format!("{b}:{message}")) {
                    continue;
                }
                let diagnostic = diag::Diagnostic::error(
                    "E4716",
                    format!("parallel node lifecycle violation: {message}"),
                );
                errors.push(match at {
                    Some(span) => diagnostic.with_primary(span, "in this region".to_string()),
                    None => diagnostic.unlocated(),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A body whose single block holds exactly the given statements, then `Return`.
    fn region_body(stmts: Vec<Stmt>) -> mir::Mir {
        mir::Mir {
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
                ret: ty::TyId(0),
                arg_count: 0,
                locals: Vec::new(),
                access: Vec::new(),
                blocks: vec![mir::BasicBlock {
                    stmts,
                    term: Terminator::Return(None),
                }],
                entry: 0,
            }],
            destructor_glue: Default::default(),
            generation: 0,
            instance_names: Default::default(),
        }
    }

    fn enter() -> Stmt {
        Stmt::ParallelEnter {
            iteration: false,
            request: ast::RegionRequest::default(),
        }
    }

    fn record(def: u32) -> Stmt {
        Stmt::Assign(
            0,
            Rvalue::Call {
                output_access: None,
                def: DefId(def),
                name: "record".to_string(),
                args: Vec::new(),
                ty: ty::TyId(0),
                span: span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0)),
            },
        )
    }

    #[test]
    fn region_nodes_in_canonical_order_are_accepted() {
        let ok = region_body(vec![
            enter(),
            Stmt::ParallelNode { canonical_id: 0 },
            Stmt::ParallelNode { canonical_id: 1 },
            Stmt::ParallelExit,
        ]);
        assert!(verify_regions(&ok, &[]).is_empty());
    }

    #[test]
    fn a_successor_before_its_predecessor_is_e4716() {
        let out_of_order = region_body(vec![
            enter(),
            Stmt::ParallelNode { canonical_id: 1 },
            Stmt::ParallelNode { canonical_id: 0 },
            Stmt::ParallelExit,
        ]);
        let errors = verify_regions(&out_of_order, &[]);
        assert!(
            !errors.is_empty() && errors.iter().all(|e| e.code == "E4716"),
            "{errors:?}"
        );
        let skipped = region_body(vec![
            enter(),
            Stmt::ParallelNode { canonical_id: 0 },
            Stmt::ParallelNode { canonical_id: 2 },
            Stmt::ParallelExit,
        ]);
        assert!(!verify_regions(&skipped, &[]).is_empty());
    }

    #[test]
    fn a_node_after_a_recorded_failure_is_e4716_unless_the_region_ended() {
        let exempt = [DefId(7)];
        let dependent = region_body(vec![
            enter(),
            Stmt::ParallelNode { canonical_id: 0 },
            record(7),
            Stmt::ParallelNode { canonical_id: 1 },
            Stmt::ParallelExit,
        ]);
        let errors = verify_regions(&dependent, &exempt);
        assert!(errors.iter().any(|e| e.code == "E4716"), "{errors:?}");
        // The compiler's own rewrite leaves the region right after the record.
        let fail_fast = region_body(vec![
            enter(),
            Stmt::ParallelNode { canonical_id: 0 },
            record(7),
            Stmt::ParallelExit,
            enter(),
            Stmt::ParallelNode { canonical_id: 0 },
            Stmt::ParallelExit,
        ]);
        assert!(verify_regions(&fail_fast, &exempt).is_empty());
    }

    #[test]
    fn a_nested_region_restarts_its_ids() {
        let nested = region_body(vec![
            enter(),
            Stmt::ParallelNode { canonical_id: 0 },
            enter(),
            Stmt::ParallelNode { canonical_id: 0 },
            Stmt::ParallelNode { canonical_id: 1 },
            Stmt::ParallelExit,
            Stmt::ParallelNode { canonical_id: 1 },
            Stmt::ParallelExit,
        ]);
        assert!(verify_regions(&nested, &[]).is_empty());
    }

    /// Lowers `text` and returns every region DAG in it.
    fn dags(text: &str) -> Vec<ParallelRegion> {
        analyzed(text, false).0
    }

    /// The regions of a program and the edge-completeness verdicts over them; `drop_edges` removes
    /// every edge first (the negative control: an analysis that lost its edges).
    fn analyzed(text: &str, drop_edges: bool) -> (Vec<ParallelRegion>, Vec<diag::Diagnostic>) {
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
        let liveness = crate::mir_liveness::analyze(&mir.mir);
        let escape = crate::mir_escape::analyze(&mir.mir);
        let extern_globals: std::collections::BTreeSet<resolve::DefId> =
            checked.tables.extern_globals.keys().copied().collect();
        let effects = alias::compute_effect_map(
            &mir.mir,
            &escape,
            &extern_globals,
            &checked.cx,
            &checked.tables,
        );
        let mut all = Vec::new();
        let mut errors = Vec::new();
        for body in &mir.mir.bodies {
            let Some(live) = liveness.functions.get(&body.key) else {
                continue;
            };
            let copies = crate::mir_access::copy_locals(
                body,
                &checked.cx,
                &checked.tables,
                &checked.struct_instances,
            );
            let (mut regions, enters) =
                regions_with_points(&mir.mir, body, live, &effects, &copies);
            if drop_edges {
                for region in &mut regions {
                    region.edges.clear();
                    region.edge_reasons.clear();
                }
            }
            let borrows_env = body_borrows_env(&mir.mir, body);
            verify_body_edges(
                body,
                &borrows_env,
                &effects,
                &copies,
                &regions,
                &enters,
                &mut errors,
            );
            all.extend(regions);
        }
        (all, errors)
    }

    #[test]
    fn a_use_of_another_nodes_definition_needs_an_edge_to_it() {
        let src = "function main(): void { let a = 0; let b = 0; let c = 0; parallel { a = 1; b = a + 1; c = b + 1; } print(a + b + c); }";
        let (regions, errors) = analyzed(src, false);
        assert_eq!(regions[0].edges.len(), 2, "{:?}", regions[0]);
        assert!(errors.is_empty(), "{errors:?}");
        // Negative control: an analysis that lost its edges is caught, once per producer/consumer.
        let (_, errors) = analyzed(src, true);
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert!(
            errors[0].message.contains("N1 uses `a` defined in N0"),
            "{}",
            errors[0].message
        );
        assert!(errors.iter().all(|e| e.code == "E4716"));
    }

    #[test]
    fn two_nodes_that_write_one_place_need_an_edge() {
        let src = "function incr(write n: i32): void { n = n + 1; } function main(): void { let a = 0; let b = 0; parallel { a = 1; a = 2; } parallel { incr(write b); incr(write b); } print(a + b); }";
        let (regions, errors) = analyzed(src, false);
        assert_eq!(regions.len(), 2, "{regions:?}");
        assert!(errors.is_empty(), "{errors:?}");
        // Negative control: with the edges gone each pair is reported. `a` is a plain
        // write-after-write; the second `incr(write b)` also reads what the first wrote, so `b` is
        // reported as both a read and a write dependence.
        let (_, errors) = analyzed(src, true);
        let has = |text: &str| errors.iter().any(|e| e.message.contains(text));
        assert_eq!(errors.len(), 3, "{errors:?}");
        assert!(has("N1 writes `a` also written in N0"), "{errors:?}");
        assert!(has("N1 writes `b` also written in N0"), "{errors:?}");
        assert!(has("N1 uses `b` defined in N0"), "{errors:?}");
    }

    #[test]
    fn a_write_after_another_nodes_read_needs_an_edge() {
        let src = "function main(): void { let a = 1; let b = 0; let c = 0; parallel { b = a; a = 2; } parallel { c = a + 1; } print(a + b + c); }";
        let (regions, errors) = analyzed(src, false);
        assert_eq!(regions.len(), 2, "{regions:?}");
        assert!(errors.is_empty(), "{errors:?}");
        // Negative control: with the edges gone, the later write of `a` is reported against the
        // earlier node's read; the second region has one node and nothing to order.
        let (_, errors) = analyzed(src, true);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(
            errors[0].message.contains("N1 writes `a` read in N0"),
            "{}",
            errors[0].message
        );
    }

    #[test]
    fn program_storage_is_checked_like_a_local() {
        let src = "let g: i32 = 0; function bump(): void { g = g + 1; } function main(): void { parallel { bump(); bump(); } parallel { g = 1; g = 2; } }";
        let (_, errors) = analyzed(src, false);
        assert!(errors.is_empty(), "{errors:?}");
        // Negative control: with the edges gone both regions are reported against the storage.
        let (_, errors) = analyzed(src, true);
        assert!(!errors.is_empty(), "{errors:?}");
        assert!(
            errors.iter().any(|e| e
                .message
                .contains("N1 writes `program storage` also written in N0")),
            "{errors:?}"
        );
    }

    #[test]
    fn independent_nodes_need_no_edge() {
        // Different locals and a write-only node use nothing another node defined, so even with
        // every edge dropped nothing is missing; the one real flow (`r = x`) is the only report.
        let src = "function main(): void { let x = 0; let y = 0; let z = 0; let r = 0; parallel { x = 1; y = 2; z = 3; r = x; } print(x + y + z + r); }";
        let (_, errors) = analyzed(src, true);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(
            errors[0].message.contains("uses `x`"),
            "{}",
            errors[0].message
        );
        let (_, errors) = analyzed(src, false);
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn a_parallel_for_does_not_own_the_next_regions_places() {
        // The parallel-for node is found by the CFG walk (its `ParallelExit` is
        // emitted before the body blocks), so its range must stop before a
        // later sibling region's statements.
        let regions = dags(
            "function main(): void {\n\
                 let a = [1, 2];\n\
                 let b = [3, 4];\n\
                 parallel for item of a { print(item); }\n\
                 parallel { b[0] = 1; }\n\
             }",
        );
        assert_eq!(regions.len(), 2, "{regions:?}");
        assert!(regions[0].nodes[0].writes.is_empty(), "{regions:?}");
        assert_eq!(regions[0].nodes[0].reads.len(), 1, "{regions:?}");
        assert_eq!(regions[1].nodes[0].writes.len(), 1, "{regions:?}");
    }

    #[test]
    fn a_sibling_region_does_not_own_the_next_regions_places() {
        // A47-13: the parallel-for walk reaches the continuation block, so a
        // later sibling region's indexed places must not be credited to the
        // previous node.
        let regions = dags(
            "function main(): void {\n\
                 let a = [1, 2];\n\
                 let b = [3, 4];\n\
                 parallel { a[0] = 1; }\n\
                 parallel { b[0] = 2; }\n\
             }",
        );
        assert_eq!(regions.len(), 2, "{regions:?}");
        assert_eq!(regions[0].nodes[0].writes.len(), 1, "{regions:?}");
        assert_eq!(regions[1].nodes[0].writes.len(), 1, "{regions:?}");
    }

    #[test]
    fn an_indexed_receiver_owns_its_place() {
        // A47-13: `counters[0].fetch_add` binds the element by reference, so the
        // node must own a place for the receiver as well.
        let regions = dags(
            "struct Counter { n: i32 }\n\
             extension Counter {\n\
                 function bump(write self): void { self.n = self.n + 1; }\n\
             }\n\
             function main(): void {\n\
                 let counters = [Counter(0), Counter(0)];\n\
                 parallel {\n\
                     counters[0].bump();\n\
                     counters[1].bump();\n\
                 }\n\
             }",
        );
        assert_eq!(regions.len(), 1, "{regions:?}");
        let region = &regions[0];
        assert_eq!(region.nodes.len(), 2, "{region:?}");
        assert!(!region.nodes[0].writes.is_empty(), "{region:?}");
        assert!(!region.nodes[1].writes.is_empty(), "{region:?}");
        // The call's summary names the receiver's own element (limit 2b), so two different literal
        // elements are independent.
        assert!(region.edges.is_empty(), "{region:?}");
    }

    #[test]
    fn disjoint_constant_indices_stay_independent() {
        // A47-13: places carry the literal index, so `a[0]` and `a[1]` are
        // disjoint and do not order the nodes.
        let regions = dags(
            "function main(): void {\n\
                 let a = [1, 2];\n\
                 parallel { a[0] = 1; a[1] = 2; }\n\
             }",
        );
        assert_eq!(regions.len(), 1, "{regions:?}");
        let region = &regions[0];
        assert_eq!(region.nodes.len(), 2, "{region:?}");
        assert_eq!(region.nodes[0].writes.len(), 1, "{region:?}");
        assert_eq!(region.nodes[1].writes.len(), 1, "{region:?}");
        assert!(region.edges.is_empty(), "{region:?}");
    }

    #[test]
    fn a_direct_index_access_owns_its_place() {
        // A47-13: a direct `items[0]` has no access declaration (the binding's
        // initializer is not a place), so the node must own a per-statement place
        // for the indexed read/write to order the pair.
        let regions = dags(
            "function main(): void {\n\
                 let items = [1, 2, 3];\n\
                 parallel {\n\
                     items[0] = 4;\n\
                     print(items[0]);\n\
                 }\n\
             }",
        );
        assert_eq!(regions.len(), 1, "{regions:?}");
        let region = &regions[0];
        assert_eq!(region.nodes.len(), 2, "{region:?}");
        assert_eq!(region.nodes[0].writes.len(), 1, "{region:?}");
        assert!(region.nodes[0].reads.is_empty(), "{region:?}");
        assert_eq!(region.nodes[1].reads.len(), 1, "{region:?}");
        assert!(region.nodes[1].writes.is_empty(), "{region:?}");
        assert_eq!(region.edges.len(), 1, "{region:?}");
    }

    #[test]
    fn a_pooled_body_node_owns_its_captured_places() {
        let regions = dags("function main(): void { let items = [0, 0, 0]; let write hi: i64 = 3; parallel for i in 0..hi { items[i] = 4; } }");
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].nodes.len(), 1, "{:?}", regions[0]);
        assert!(!regions[0].nodes[0].writes.is_empty(), "{:?}", regions[0]);
        assert!(regions[0].nodes[0].reads.is_empty(), "{:?}", regions[0]);
    }

    #[test]
    fn read_read_pairs_do_not_order_nodes() {
        let regions = dags("struct P { v: i32, w: i32, } function main(): void { let p = P(0, 0); let read x = p; parallel { print(x.v); print(x.v); } }");
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].nodes.len(), 2, "{:?}", regions[0]);
        assert!(!regions[0].nodes[0].reads.is_empty(), "{:?}", regions[0]);
        assert!(regions[0].edges.is_empty(), "{:?}", regions[0].edges);
    }

    #[test]
    fn plain_local_uses_order_the_nodes_that_share_the_local() {
        // Phase 47 H2b: a write then a read of one local is a dependency, though neither
        // statement registers an access declaration.
        let raw =
            dags("function main(): void { let x = 0; let y = 0; parallel { x = 5; y = x + 1; } }");
        assert_eq!(
            raw[0].edges,
            vec![ParallelEdge { from: 0, to: 1 }],
            "{:?}",
            raw[0]
        );
        // Two writes to one local order too.
        let waw = dags("function main(): void { let x = 0; parallel { x = 1; x = 2; } }");
        assert_eq!(
            waw[0].edges,
            vec![ParallelEdge { from: 0, to: 1 }],
            "{:?}",
            waw[0]
        );
        // A read then a write (anti-dependence) orders as well.
        let war =
            dags("function main(): void { let x = 0; let y = 0; parallel { y = x; x = 2; } }");
        assert_eq!(
            war[0].edges,
            vec![ParallelEdge { from: 0, to: 1 }],
            "{:?}",
            war[0]
        );
    }

    #[test]
    fn plain_local_uses_of_different_locals_stay_independent() {
        let disjoint =
            dags("function main(): void { let x = 0; let y = 0; parallel { x = 1; y = 2; } }");
        assert_eq!(disjoint[0].nodes.len(), 2, "{:?}", disjoint[0]);
        assert!(disjoint[0].edges.is_empty(), "{:?}", disjoint[0]);
        assert_eq!(static_width(&disjoint[0]), 2);
        // Read/read of one local never orders.
        let reads = dags(
            "function main(): void { let x = 3; let a = 0; let b = 0; parallel { a = x; b = x; } }",
        );
        assert!(reads[0].edges.is_empty(), "{:?}", reads[0]);
    }

    #[test]
    fn a_local_defined_in_one_node_and_used_in_a_later_one_is_a_dependency() {
        let region =
            dags("function main(): void { let out = 0; parallel { let t = 4; out = t; } }");
        assert_eq!(region[0].nodes.len(), 2, "{:?}", region[0]);
        assert_eq!(
            region[0].edges,
            vec![ParallelEdge { from: 0, to: 1 }],
            "{:?}",
            region[0]
        );
    }

    #[test]
    fn a_move_of_a_non_copy_local_orders_an_earlier_reader_but_a_copy_does_not() {
        // Limit 1 of H2b: the lowering spells a copy of a `Copy` local as a move, so only the
        // `Copyable` set can tell them apart. Moving a value that is not `Copy` (it holds a function value) consumes it, so a
        // node that read it first must come before the node that moves it.
        let moved = dags(
            "struct W { f: function() -> void, n: i32 } function take(move w: W): void { } function main(): void { let w = W(() => { }, 1); let n = 0; parallel { n = w.n; take(w); } }",
        );
        assert_eq!(
            moved[0].edges,
            vec![ParallelEdge { from: 0, to: 1 }],
            "{:?}",
            moved[0]
        );
        // A `Copy` scalar read by one node and passed by value in the other stays independent.
        let copied = dags(
            "function take(v: i32): void { } function main(): void { let x = 3; let n = 0; parallel { n = x; take(x); } }",
        );
        assert!(copied[0].edges.is_empty(), "{:?}", copied[0]);
    }

    #[test]
    fn each_edge_carries_its_dependence_kind() {
        let reason = |src: &str| {
            let regions = dags(src);
            assert_eq!(regions[0].edges.len(), 1, "{:?}", regions[0]);
            assert_eq!(
                regions[0].edge_reasons.len(),
                regions[0].edges.len(),
                "{:?}",
                regions[0]
            );
            regions[0].edge_reasons[0]
        };
        let kind = |reason: EdgeReason| match reason {
            EdgeReason::Data { kind, .. } => kind,
            other => panic!("not a data dependence: {other:?}"),
        };
        assert_eq!(
            kind(reason(
                "function main(): void { let x = 0; let y = 0; parallel { x = 5; y = x + 1; } }"
            )),
            DependenceKind::ReadAfterWrite
        );
        assert_eq!(
            kind(reason(
                "function main(): void { let x = 0; let y = 0; parallel { y = x; x = 2; } }"
            )),
            DependenceKind::WriteAfterRead
        );
        assert_eq!(
            kind(reason(
                "function main(): void { let x = 0; parallel { x = 1; x = 2; } }"
            )),
            DependenceKind::WriteAfterWrite
        );
        // A `join;` boundary is its own reason, whatever the accesses do.
        let phase = reason(
            "function main(): void { let x = 0; let y = 0; parallel { x = 1; join; y = 2; } }",
        );
        assert_eq!(phase, EdgeReason::Phase);
    }

    #[test]
    fn an_effect_no_place_names_is_an_unlocalized_reason() {
        let regions = dags(
            "function main(): void { let x = 0; let t = 0; let tick = () => { let inner = () => { t = t + 1; }; inner(); }; parallel { tick(); x = 1; } }",
        );
        assert_eq!(regions[0].edges.len(), 1, "{:?}", regions[0]);
        assert!(
            matches!(
                regions[0].edge_reasons[0],
                EdgeReason::Unlocalized {
                    node: 0,
                    cause: UnlocalizedCause::Opaque
                }
            ),
            "{:?}",
            regions[0].edge_reasons
        );
    }

    #[test]
    fn a_call_is_ordered_by_the_places_of_its_arguments_not_by_the_whole_state() {
        // Limit 2b: two calls that modify different arguments are independent; the same argument
        // orders them with a data reason; a read-only callee on a shared argument is free.
        let src = "function incr(write n: i32): void { n = n + 1; } function peek(read n: i32): i32 { return n; }";
        let apart = dags(&format!(
            "{src} function main(): void {{ let a = 0; let b = 0; parallel {{ incr(write a); incr(write b); }} }}"
        ));
        assert!(apart[0].edges.is_empty(), "{:?}", apart[0]);
        let same = dags(&format!(
            "{src} function main(): void {{ let a = 0; parallel {{ incr(write a); incr(write a); }} }}"
        ));
        assert_eq!(same[0].edges.len(), 1, "{:?}", same[0]);
        assert!(
            matches!(
                same[0].edge_reasons[0],
                EdgeReason::Data {
                    kind: DependenceKind::WriteAfterWrite,
                    ..
                }
            ),
            "{:?}",
            same[0].edge_reasons
        );
        let reads = dags(&format!(
            "{src} function main(): void {{ let a = 0; let x = 0; let y = 0; parallel {{ x = peek(a); y = peek(a); }} }}"
        ));
        assert!(reads[0].edges.is_empty(), "{:?}", reads[0]);
    }

    #[test]
    fn a_nested_region_is_tied_to_the_node_that_contains_it() {
        let regions = dags(
            "function main(): void { let a = 0; let b = 0; let c = 0; let d = 0;              parallel { a = 1; parallel { b = 2; parallel { c = 3; d = c + 1; } } }              let e = 0; parallel { e = 5; } }",
        );
        assert_eq!(regions.len(), 4, "{regions:?}");
        assert!(regions[0].parent.is_none() && regions[0].id_prefix.is_empty());
        assert_eq!(regions[1].parent, Some(RegionParent { region: 0, node: 1 }));
        assert_eq!(regions[1].node_name(0), "N1.N0");
        assert_eq!(regions[2].parent, Some(RegionParent { region: 1, node: 1 }));
        assert_eq!(regions[2].node_name(1), "N1.N1.N1");
        // A later top-level region is not inside anything.
        assert!(regions[3].parent.is_none());
        assert_eq!(regions[3].node_name(0), "N0");
    }

    #[test]
    fn the_critical_chain_and_the_serialized_note_follow_the_longest_path() {
        let chain = dags(
            "function main(): void { let a = 0; let b = 0; let c = 0; parallel { a = 1; b = a + 1; c = b + 1; } }",
        );
        assert_eq!(critical_chain(&chain[0]), vec![0, 1, 2]);
        let note = serialized_note(&chain[0]).expect("a chain of width 1 is noted");
        assert!(
            note.contains("E4717") && note.ends_with("N0 -> N1 -> N2"),
            "{note}"
        );
        // Independent nodes are not serialized: no note.
        let wide =
            dags("function main(): void { let x = 0; let y = 0; parallel { x = 1; y = 2; } }");
        assert!(serialized_note(&wide[0]).is_none());
        // A single node never is.
        let single = dags("function main(): void { let x = 0; parallel { x = 1; } }");
        assert!(serialized_note(&single[0]).is_none());
    }

    #[test]
    fn a_node_summary_names_the_regions_it_owns() {
        // Phase 47 §39: the summary carries the `reads`/`writes` *region sets*, not
        // their cardinalities, so a consumer can ask which regions a node owns. Two
        // writes to disjoint fields give the two nodes one write region each — and
        // different ones, which is why the pair stays independent.
        let regions = dags("struct P { v: i32 } function main(): void { let a = P(0); let b = P(0); parallel { let write x = a; x.v = 1; let write y = b; y.v = 2; } }");
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].nodes.len(), 4, "{:?}", regions[0]);
        assert!(!regions[0].nodes[1].writes.is_empty(), "{:?}", regions[0]);
        assert!(!regions[0].nodes[3].writes.is_empty(), "{:?}", regions[0]);
        // The two stores own *different* regions — that is what makes the pair
        // provably disjoint, and what the set (rather than a count) can show.
        assert_ne!(
            regions[0].nodes[1].writes, regions[0].nodes[3].writes,
            "{:?}",
            regions[0]
        );
    }

    #[test]
    fn a_sync_orders_the_nodes_on_either_side_of_it() {
        // Phase 47 §24: `join;` is the region's phase boundary, so the nodes on
        // either side are ordered however their accesses read — here a read/read pair
        // that the access rules alone would leave independent. The boundary is not
        // itself a node, so the region still has two.
        let regions = dags("struct P { v: i32 } function main(): void { let p = P(0); let read x = p; parallel { print(x.v); join; print(x.v); } }");
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].nodes.len(), 2, "{:?}", regions[0]);
        assert_eq!(
            regions[0].edges,
            vec![ParallelEdge { from: 0, to: 1 }],
            "{:?}",
            regions[0]
        );
    }

    #[test]
    fn two_writes_to_one_place_order_the_nodes() {
        // The writes go through a `write` *view* of one place, which is what
        // registers an access declaration for the node to own.
        let regions = dags("struct P { v: i32, w: i32, } function main(): void { let p = P(0, 0); let write x = p; parallel { x.v = 1; x.v = 2; } }");
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].nodes.len(), 2, "{:?}", regions[0]);
        assert!(!regions[0].nodes[0].writes.is_empty(), "{:?}", regions[0]);
        assert!(!regions[0].nodes[1].writes.is_empty(), "{:?}", regions[0]);
        assert_eq!(
            regions[0].edges,
            vec![ParallelEdge { from: 0, to: 1 }],
            "a write/write pair orders the nodes"
        );
    }

    #[test]
    fn disjoint_writes_stay_independent() {
        // Each node makes its own view of its own aggregate: different bases that
        // are not live across the sibling node, so the pair is proven disjoint.
        let regions = dags("struct P { v: i32, w: i32, } function main(): void { let a = P(0, 0); let b = P(0, 0); parallel { let write x = a; x.v = 1; let write y = b; y.v = 2; } }");
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].nodes.len(), 4, "{:?}", regions[0]);
        // Both nodes must own an access, or the case would be vacuous.
        assert!(!regions[0].nodes[0].writes.is_empty(), "{:?}", regions[0]);
        assert!(!regions[0].nodes[1].writes.is_empty(), "{:?}", regions[0]);
        // Each aggregate orders its own view creation before its use; the two
        // aggregates share no base, so nothing crosses between them.
        assert_eq!(
            regions[0].edges,
            vec![
                ParallelEdge { from: 0, to: 1 },
                ParallelEdge { from: 2, to: 3 },
            ],
            "proven-disjoint aggregates add no cross edge"
        );
    }

    #[test]
    fn a_pure_callee_does_not_order_nodes() {
        let regions = dags(
            "function touch(): void { } function main(): void { parallel { touch(); touch(); } }",
        );
        assert_eq!(regions.len(), 1);
        assert!(
            !regions[0].nodes[0].effects.unlocalized(),
            "{:?}",
            regions[0]
        );
        assert!(
            !regions[0].nodes[0].effects.unlocalized(),
            "{:?}",
            regions[0]
        );
        assert!(regions[0].edges.is_empty(), "{:?}", regions[0].edges);
    }

    #[test]
    fn a_callee_that_touches_storage_orders_only_through_that_storage() {
        // Rev 75: the storage effect is a place. Two calls of one writer, and a direct write of the
        // same global, are ordered; a node that touches other storage is independent.
        let regions = dags(
            "let g: i32 = 0; let h: i32 = 0; function bump(): void { g = g + 1; } function main(): void { parallel { bump(); bump(); } parallel { bump(); h = 5; } parallel { g = 1; g = 2; } }",
        );
        assert_eq!(regions.len(), 3, "{regions:?}");
        assert!(
            !regions[0].nodes[0].effects.unlocalized(),
            "{:?}",
            regions[0]
        );
        assert_eq!(regions[0].edges, vec![ParallelEdge { from: 0, to: 1 }]);
        assert!(
            matches!(
                regions[0].edge_reasons[0],
                EdgeReason::Data {
                    kind: DependenceKind::WriteAfterWrite,
                    ..
                }
            ),
            "{:?}",
            regions[0].edge_reasons
        );
        assert!(regions[1].edges.is_empty(), "{:?}", regions[1]);
        // Direct accesses of one global were not ordered at all before rev 75.
        assert_eq!(regions[2].edges.len(), 1, "{:?}", regions[2]);
    }

    #[test]
    fn a_closure_call_with_a_known_target_is_ordered_by_its_own_effects() {
        // Rev 76: a call through a closure value whose targets are known, and none of which
        // touches its environment by reference, is localized like a direct call.
        let regions = dags(
            "let g: i32 = 0; let h: i32 = 0; function main(): void { let x = 0; let y = 0; let pure = (n: i32) => n + 1; let wr = () => { g = g + 1; }; let cap = () => { let inner = () => { x = x + 1; }; inner(); }; parallel { y = pure(3); x = 2; } parallel { wr(); wr(); } parallel { wr(); h = 1; } parallel { cap(); y = 2; } }",
        );
        assert_eq!(regions.len(), 4, "{regions:?}");
        // A pure closure orders against nothing.
        assert!(regions[0].edges.is_empty(), "{:?}", regions[0]);
        // A closure that writes program storage is ordered through that storage only.
        assert_eq!(regions[1].edges.len(), 1, "{:?}", regions[1]);
        assert!(
            matches!(
                regions[1].edge_reasons[0],
                EdgeReason::Data {
                    kind: DependenceKind::WriteAfterWrite,
                    ..
                }
            ),
            "{:?}",
            regions[1].edge_reasons
        );
        assert!(regions[2].edges.is_empty(), "{:?}", regions[2]);
        // A closure that hands its by-reference environment to another closure cannot name it: it stays an unlocalized effect.
        assert!(
            regions[3].nodes[0].effects.unlocalized(),
            "{:?}",
            regions[3]
        );
        assert_eq!(regions[3].edges.len(), 1, "{:?}", regions[3]);
    }

    #[test]
    fn a_function_that_makes_a_dynamic_call_is_ordered_by_what_its_targets_touch() {
        // Rev 77: the effects of the possible targets of an interface call reach the callers of the
        // function that makes it, and a caller is ordered only through what they touch.
        let regions = dags(
            "let g: i32 = 0; interface Go { function go(write self): void; } struct A { n: i32 } A implements Go { function go(write self): void { g = g + 1; } } function run(write s: Go): void { s.go(); } function main(): void { let a = A(0); let d = 0; let s: Go = a; parallel { run(write s); g = 5; } parallel { run(write s); d = 1; } }",
        );
        assert_eq!(regions.len(), 2, "{regions:?}");
        assert_eq!(regions[0].edges.len(), 1, "{:?}", regions[0]);
        assert!(
            matches!(
                regions[0].edge_reasons[0],
                EdgeReason::Data {
                    kind: DependenceKind::WriteAfterWrite,
                    ..
                }
            ),
            "{:?}",
            regions[0].edge_reasons
        );
        assert!(regions[1].edges.is_empty(), "{:?}", regions[1]);
    }

    #[test]
    fn a_call_inherits_the_storage_effects_of_its_callee_transitively() {
        let regions = dags(
            "let g: i32 = 0; function w(): void { g = g + 1; } function run(): void { w(); } function main(): void { parallel { run(); g = 5; } }",
        );
        assert_eq!(regions[0].edges.len(), 1, "{:?}", regions[0]);
    }

    #[test]
    fn a_dynamic_call_in_a_node_is_localized_by_its_targets() {
        let regions = dags(
            "let g: i32 = 0; interface Go { function go(write self): void; } struct A { n: i32 } A implements Go { function go(write self): void { g = g + 1; } } class K { virtual function f(write self): void { } } class L extends K { override function f(write self): void { g = 7; } } function main(): void { let a = A(0); let d = 0; let s: Go = a; let k: K = L(); parallel { s.go(); d = 1; } parallel { s.go(); g = 5; } parallel { k.f(); d = 2; } parallel { k.f(); g = 1; } }",
        );
        assert_eq!(regions.len(), 4, "{regions:?}");
        assert!(regions[0].edges.is_empty(), "{:?}", regions[0]);
        assert_eq!(regions[1].edges.len(), 1, "{:?}", regions[1]);
        assert!(regions[2].edges.is_empty(), "{:?}", regions[2]);
        assert_eq!(regions[3].edges.len(), 1, "{:?}", regions[3]);
    }

    #[test]
    fn a_closure_that_borrows_its_environment_is_ordered_by_the_locals_it_captured() {
        // Rev 79: a by-reference capture is the address of a caller local, so a call through the
        // closure reads or writes exactly that local.
        let regions = dags(
            "function main(): void { let x = 0; let y = 0; let z = 0; let bump = () => { x = x + 1; }; let peek = () => { z = y; }; parallel { bump(); y = 2; } parallel { bump(); x = 5; } parallel { peek(); y = 3; } parallel { peek(); x = 4; } }",
        );
        assert_eq!(regions.len(), 4, "{regions:?}");
        // Another local: independent.
        assert!(regions[0].edges.is_empty(), "{:?}", regions[0]);
        // The captured local itself: a write dependence, named by that local.
        assert_eq!(regions[1].edges.len(), 1, "{:?}", regions[1]);
        assert!(
            matches!(
                regions[1].edge_reasons[0],
                EdgeReason::Data {
                    kind: DependenceKind::WriteAfterWrite,
                    ..
                }
            ),
            "{:?}",
            regions[1].edge_reasons
        );
        // A closure that only reads a capture is a read of it.
        assert_eq!(regions[2].edges.len(), 1, "{:?}", regions[2]);
        assert!(regions[3].edges.is_empty(), "{:?}", regions[3]);
    }

    #[test]
    fn a_field_of_program_storage_is_a_place_of_its_own() {
        // Rev 80: `g.a = 1` loads the aggregate, stores the field on the copy and writes the copy
        // back; the copy stands for the field, so disjoint fields are independent and the same
        // field, or the whole value, is not.
        let src = "struct P { a: i32, b: i32 } let gl: P = P(0, 0); function whole(): P { return gl; } function main(): void { let t = 0; ";
        let regions = dags(&format!(
            "{src}parallel {{ gl.a = 1; gl.b = 2; }} parallel {{ gl.a = 1; gl.a = 2; }} parallel {{ gl.a = 1; t = gl.b; }} parallel {{ gl.a = 1; t = gl.a; }} parallel {{ gl.a = 1; let w = whole(); }} }}"
        ));
        assert_eq!(regions.len(), 5, "{regions:?}");
        assert!(regions[0].edges.is_empty(), "{:?}", regions[0]);
        assert_eq!(regions[1].edges.len(), 1, "{:?}", regions[1]);
        assert!(regions[2].edges.is_empty(), "{:?}", regions[2]);
        assert_eq!(regions[3].edges.len(), 1, "{:?}", regions[3]);
        // A callee names the whole storage: still ordered.
        assert_eq!(regions[4].edges.len(), 1, "{:?}", regions[4]);
    }

    #[test]
    fn a_parallel_for_region_is_walked_by_cfg_not_block_order() {
        // The lowering emits `ParallelExit` before the loop body blocks, so a
        // block-order walk would end the region before the body and miss every
        // body effect.
        let regions = dags(
            "function main(): void { let items = [1, 2, 3]; let t = 0; let tick = () => { let inner = () => { t = t + 1; }; inner(); }; parallel for item of items { tick(); } }",
        );
        assert_eq!(regions.len(), 1, "{:?}", regions);
        assert!(
            regions[0].nodes.iter().any(|n| n.effects.unlocalized()),
            "the body call must mark its node opaque: {:?}",
            regions[0]
        );
        // A `parallel for` region is one node - the loop (D.1) - so there is no sibling
        // for the opaque effect to order against; the edge table's rule for an opaque
        // node is exercised by the `parallel { }` cases above. What this asserts is that
        // the walk reached the *body*, which a block-order walk would miss.
        assert_eq!(regions[0].nodes.len(), 1, "{:?}", regions[0]);
        assert!(regions[0].edges.is_empty(), "{:?}", regions[0]);
    }
}
