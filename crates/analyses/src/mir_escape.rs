//! Escape analysis over MIR (Phase 14).
//!
//! Determines which locals/parameters escape their frame. Interprocedural
//! parameter summaries are computed with a monotone fixpoint over the call
//! graph. Returns, return-propagation through parameters, closure-capture
//! escapes (Phase 17), heap stores into escaping aggregates, values embedded in
//! a constructed aggregate or aliased by a constructed view (P14.5.1g), and
//! stores into program storage (globals/statics, Phase 45) are covered.

use std::collections::{HashMap, HashSet};

use hir::HirAccess;
use mir::{BodyKey, LocalId, Mir, Operand, Rvalue, Terminator};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum EscapeKind {
    /// The value is returned from its function.
    Return,
    /// The value is passed to a parameter that itself escapes.
    ParamEscape,
    /// The value is captured by a closure that itself escapes.
    Closure,
    /// The value is stored into a field of an aggregate that escapes.
    HeapStore,
    /// The value is stored into a global/static (program storage survives
    /// the frame by definition).
    Global,
}

impl EscapeKind {
    /// The human-facing reason for this escape kind (P14.5.5,
    /// `--explain-memory`).
    pub fn reason(self) -> &'static str {
        match self {
            EscapeKind::Return => "escapes its frame (returned)",
            EscapeKind::ParamEscape => "passed to an escaping parameter",
            EscapeKind::Closure => "captured by an escaping closure",
            EscapeKind::HeapStore => "retained by an escaping aggregate",
            EscapeKind::Global => "stored into program storage",
        }
    }
}

/// A deterministic, human-readable reason for a set of escape kinds
/// (P14.5.5). The order is fixed because `HashSet` iteration is not.
pub fn escape_reason(kinds: &HashSet<EscapeKind>) -> String {
    const ORDER: [EscapeKind; 5] = [
        EscapeKind::Return,
        EscapeKind::ParamEscape,
        EscapeKind::Closure,
        EscapeKind::HeapStore,
        EscapeKind::Global,
    ];
    let parts: Vec<&str> = ORDER
        .iter()
        .filter(|kind| kinds.contains(kind))
        .map(|kind| kind.reason())
        .collect();
    if parts.is_empty() {
        "escapes its frame".to_string()
    } else {
        parts.join("; ")
    }
}

#[derive(Default, Debug)]
pub struct EscapeInfo {
    /// Escaping locals per function body, keyed by the body's stable
    /// [`BodyKey`] rather than its position in `Mir::bodies` (CR-analyses-07):
    /// `mir_drops::elaborate` already mutates bodies between the escape pass and
    /// its consumers, and positional keys would silently misattribute if the
    /// body list ever gained, lost or reordered an entry.
    pub escapes: HashMap<BodyKey, HashMap<LocalId, HashSet<EscapeKind>>>,
    /// For each function body, which parameter indices escape.
    pub param_escapes: HashMap<BodyKey, HashSet<usize>>,
}

/// Computes escape information for the whole program.
pub fn analyze(mir: &Mir) -> EscapeInfo {
    // The fixpoint runs on positions internally and the result is keyed by
    // `BodyKey` at the end, so the working representation stays indexable while
    // the published map is position-independent.
    let mut param_escapes: Vec<HashSet<usize>> = vec![HashSet::new(); mir.bodies.len()];
    let mut escapes: Vec<HashMap<LocalId, HashSet<EscapeKind>>> =
        vec![HashMap::new(); mir.bodies.len()];
    // A generic definition owns one body per monomorphized instance, so the
    // callee must be located by its mangled instance name, not by its `DefId`
    // (A14-05: keying by `owner` collapsed every instance onto the last body and
    // read the wrong parameter summary). The owner group stays as a conservative
    // fallback for a call whose exact instance name is not in `mir.bodies`.
    let callees = CalleeIndex::new(mir);

    let mut changed = true;
    while changed {
        diag::cancel::checkpoint();
        changed = false;
        for (index, body) in mir.bodies.iter().enumerate() {
            diag::cancel::checkpoint();
            let is_param = |local: LocalId| (local as usize) < body.arg_count;
            let param_index = |local: LocalId| local as usize;

            let mut local_escapes: HashMap<LocalId, HashSet<EscapeKind>> = HashMap::new();
            let mut summary: HashSet<usize> = param_escapes[index].clone();
            // Closures created here and the enclosing locals they capture, plus
            // field stores, resolved after the first walk.
            let mut closures: Vec<(LocalId, Vec<LocalId>)> = Vec::new();
            let mut addr_of: HashMap<LocalId, LocalId> = HashMap::new();
            let mut stores: Vec<(LocalId, LocalId)> = Vec::new();
            // Operands embedded in a constructed aggregate or aliased by a
            // constructed view, per destination local (P14.5.1g), resolved
            // after the first walk like `stores`.
            let mut embeds: Vec<(LocalId, Vec<LocalId>)> = Vec::new();
            // Plain copies (`Assign(dest, Use(src))`). A named view
            // intermediate (`let v = a[0..2]`) lowers as a copy of the
            // constructed view temporary; P14.5.1h propagates its escape back
            // to the view source, so the base is not granted `Stack + Local`.
            let mut copies: Vec<(LocalId, LocalId)> = Vec::new();
            let mut view_locals: HashSet<LocalId> = HashSet::new();

            for block in &body.blocks {
                diag::cancel::checkpoint();
                for stmt in &block.stmts {
                    diag::cancel::checkpoint();
                    match stmt {
                        mir::Stmt::Assign(local, Rvalue::AddressOf(op)) => {
                            if let Some(src) = operand_local(op) {
                                addr_of.insert(*local, src);
                            }
                        }
                        // BLK-3 slice 1: a place binding holds an address too (the
                        // pointee the pointer operand refers to), so it aliases what
                        // the pointer's own address aliases. Recording it keeps the
                        // escape scan on the conservative side: a closure capture of
                        // the binding must not be read as capturing a value.
                        mir::Stmt::Assign(local, Rvalue::PlaceFromPtr { ptr, .. }) => {
                            if let Some(src) = operand_local(ptr) {
                                let root = addr_of.get(&src).copied().unwrap_or(src);
                                addr_of.insert(*local, root);
                            }
                        }
                        mir::Stmt::Assign(local, Rvalue::ClosureCtor { captures, .. }) => {
                            let sources = captures
                                .iter()
                                .filter_map(operand_local)
                                .map(|l| addr_of.get(&l).copied().unwrap_or(l))
                                .collect();
                            closures.push((*local, sources));
                        }
                        mir::Stmt::Assign(dest, rvalue) => {
                            collect_rvalue_escapes(
                                rvalue,
                                &callees,
                                &param_escapes,
                                &is_param,
                                &param_index,
                                &mut summary,
                                &mut local_escapes,
                            );
                            let embedded = embedded_operands(rvalue);
                            if !embedded.is_empty() {
                                embeds.push((*dest, embedded));
                            }
                            if is_view_rvalue(rvalue) {
                                view_locals.insert(*dest);
                            }
                            if let Rvalue::Use(op) = rvalue {
                                if let Some(src) = operand_local(op) {
                                    copies.push((*dest, src));
                                }
                            }
                        }
                        mir::Stmt::StoreField { base, value, .. } => {
                            if let Some(v) = operand_local(value) {
                                stores.push((*base, v));
                            }
                        }
                        mir::Stmt::StoreTupleField { base, value, .. } => {
                            if let Some(v) = operand_local(value) {
                                stores.push((*base, v));
                            }
                        }
                        mir::Stmt::GlobalStore { value, .. }
                        | mir::Stmt::StaticStore { value, .. } => {
                            if let Some(v) = operand_local(value) {
                                if is_param(v) {
                                    summary.insert(param_index(v));
                                } else {
                                    add_kind(&mut local_escapes, v, EscapeKind::Global);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                if let Terminator::Return(Some(op)) = &block.term {
                    if let Some(local) = operand_local(op) {
                        if is_param(local) {
                            summary.insert(param_index(local));
                        } else {
                            add_kind(&mut local_escapes, local, EscapeKind::Return);
                        }
                    }
                }
            }

            // P14.5.1h: a named copy of a view aliases the same storage as the
            // view it copies. Close `view_locals` over the copy edges, then
            // treat each such copy as a view edge so the existing fixpoint
            // carries an escape from the named intermediate back to its base.
            loop {
                diag::cancel::checkpoint();
                let mut added = false;
                for (dest, src) in &copies {
                    if view_locals.contains(src) && view_locals.insert(*dest) {
                        added = true;
                    }
                }
                if !added {
                    break;
                }
            }
            for (dest, src) in &copies {
                if view_locals.contains(dest) {
                    embeds.push((*dest, vec![*src]));
                }
            }

            // A closure that escapes makes its captured locals escaping
            // (conservative baseline, Phase 14 §5.3); a stored value escapes
            // once its aggregate base escapes (§5.1).
            loop {
                diag::cancel::checkpoint();
                let mut added = false;
                for (closure, sources) in &closures {
                    if !local_escapes.contains_key(closure) {
                        continue;
                    }
                    for src in sources {
                        if is_param(*src) {
                            added |= summary.insert(param_index(*src));
                        } else {
                            added |= add_kind(&mut local_escapes, *src, EscapeKind::Closure);
                        }
                    }
                }
                for (base, value) in &stores {
                    // P14.5.1c: a store into a field of an escaping aggregate
                    // retains the value. A `write` parameter is a borrow of
                    // caller storage, so its aggregate escapes even when the
                    // parameter itself is not returned or stored elsewhere; an
                    // owned parameter follows the parameter summary (A14-03).
                    let base_escapes = if is_param(*base) {
                        let by_reference = matches!(
                            body.locals.get(*base as usize).map(|l| l.access),
                            Some(HirAccess::Write) | Some(HirAccess::Read)
                        );
                        by_reference || summary.contains(&param_index(*base))
                    } else {
                        local_escapes.contains_key(base)
                    };
                    if !base_escapes {
                        continue;
                    }
                    if is_param(*value) {
                        added |= summary.insert(param_index(*value));
                    } else {
                        added |= add_kind(&mut local_escapes, *value, EscapeKind::HeapStore);
                    }
                }
                // A value embedded in a constructed aggregate, or aliased by a
                // constructed view, escapes once that aggregate/view escapes
                // (P14.5.1g): the escaping value carries the embedded operand's
                // storage, or the view points into its base. Mirrors the
                // field-store rule above.
                for (dest, embedded) in &embeds {
                    if !local_escapes.contains_key(dest) {
                        continue;
                    }
                    for src in embedded {
                        if is_param(*src) {
                            added |= summary.insert(param_index(*src));
                        } else {
                            added |= add_kind(&mut local_escapes, *src, EscapeKind::HeapStore);
                        }
                    }
                }
                if !added {
                    break;
                }
            }

            if summary != param_escapes[index] {
                param_escapes[index] = summary;
                changed = true;
            }
            if escapes[index] != local_escapes {
                escapes[index] = local_escapes;
                changed = true;
            }
        }
    }

    EscapeInfo {
        escapes: mir
            .bodies
            .iter()
            .zip(escapes)
            .map(|(body, locals)| (body.key.clone(), locals))
            .collect(),
        param_escapes: mir
            .bodies
            .iter()
            .zip(param_escapes)
            .map(|(body, summary)| (body.key.clone(), summary))
            .collect(),
    }
}

fn add_kind(
    map: &mut HashMap<LocalId, HashSet<EscapeKind>>,
    local: LocalId,
    kind: EscapeKind,
) -> bool {
    map.entry(local).or_default().insert(kind)
}

/// Maps a call target onto the bodies that may implement it (A14-05).
///
/// The exact instance is named by `Rvalue::Call::name` (the mangled
/// `tn_f<def>_<n>` of one monomorphization). When the name is absent the whole
/// `owner` group is used, so a call to any instance of a generic definition
/// escapes a parameter if **any** instance's summary does.
struct CalleeIndex {
    by_name: HashMap<String, usize>,
    by_owner: HashMap<u32, Vec<usize>>,
}

impl CalleeIndex {
    fn new(mir: &Mir) -> Self {
        let mut by_name = HashMap::new();
        let mut by_owner: HashMap<u32, Vec<usize>> = HashMap::new();
        for (index, body) in mir.bodies.iter().enumerate() {
            diag::cancel::checkpoint();
            by_name.insert(body.name.clone(), index);
            // A lifted closure body may share its enclosing definition's
            // owner; it is never a direct-call target, so it must not join the
            // owner fallback group.
            if body.closure.is_none() {
                by_owner.entry(body.owner.0).or_default().push(index);
            }
        }
        Self { by_name, by_owner }
    }

    /// The candidate body indices for `(def, name)`; `None` means no body is
    /// known (an extern/FFI callee), which is conservatively escaping.
    fn candidates(&self, def: u32, name: &str) -> Option<&[usize]> {
        if let Some(index) = self.by_name.get(name) {
            return Some(std::slice::from_ref(index));
        }
        self.by_owner.get(&def).map(|v| v.as_slice())
    }
}

fn collect_rvalue_escapes(
    rvalue: &Rvalue,
    callees: &CalleeIndex,
    param_escapes: &[HashSet<usize>],
    is_param: &impl Fn(LocalId) -> bool,
    param_index: &impl Fn(LocalId) -> usize,
    summary: &mut HashSet<usize>,
    local_escapes: &mut HashMap<LocalId, HashSet<EscapeKind>>,
) {
    // Mark one operand escaping (a parameter through the caller's summary, a
    // local directly).
    let mark_escaping =
        |op: &Operand,
         summary: &mut HashSet<usize>,
         local_escapes: &mut HashMap<LocalId, HashSet<EscapeKind>>| {
            if let Some(local) = operand_local(op) {
                if is_param(local) {
                    summary.insert(param_index(local));
                } else {
                    add_kind(local_escapes, local, EscapeKind::ParamEscape);
                }
            }
        };
    match rvalue {
        Rvalue::Call {
            def, name, args, ..
        } => {
            // A callee with no MIR body (extern/FFI) has no parameter summary;
            // conservatively assume every argument escapes (§6.1).
            let candidates = callees.candidates(def.0, name);
            for (i, arg) in args.iter().enumerate() {
                let escapes_here = match candidates {
                    // Any instance that escapes parameter `i` makes the call
                    // escape it: the summaries are an over-approximation.
                    Some(indices) => indices
                        .iter()
                        .filter_map(|index| param_escapes.get(*index))
                        .any(|set| set.contains(&i)),
                    None => true,
                };
                if escapes_here {
                    mark_escaping(arg, summary, local_escapes);
                }
            }
        }
        // An indirect (closure) or dynamically-dispatched (virtual/interface)
        // call has no statically-known callee summary in this analysis, so its
        // explicit arguments are conservatively escaping (§6.1). The callee
        // operand itself is not marked: calling a closure value does not make
        // the value escape.
        Rvalue::CallClosure { args, .. }
        | Rvalue::VirtualCall { args, .. }
        | Rvalue::InterfaceCall { args, .. } => {
            for arg in args {
                mark_escaping(arg, summary, local_escapes);
            }
        }
        _ => {}
    }
}

fn operand_local(op: &Operand) -> Option<LocalId> {
    match op {
        Operand::Copy(local) | Operand::Move(local) => Some(*local),
        Operand::Const(_, _) => None,
    }
}

/// The operand locals whose value a constructed rvalue *retains*: the elements
/// embedded in an aggregate (`StructCtor`, `ArrayCtor`, `TupleCtor`,
/// `EnumCtor`, `MaybeCtor`, `ResultCtor`, `InterfaceCtor`) or the base a
/// constructed view aliases (`SliceRange`, `SliceTail`, `AccessRef`). When the
/// constructed value escapes, these locals escape with it (P14.5.1g, §6.1).
/// Scalar/vector arithmetic and conversions embed no owned storage and are
/// excluded.
/// A constructed view (P14.5.1g/P14.5.1h): it aliases the storage of its base
/// rather than owning a new value.
fn is_view_rvalue(rvalue: &Rvalue) -> bool {
    matches!(
        rvalue,
        Rvalue::SliceRange { .. } | Rvalue::SliceTail { .. } | Rvalue::AccessRef { .. }
    )
}

fn embedded_operands(rvalue: &Rvalue) -> Vec<LocalId> {
    let mut out = Vec::new();
    let mut push = |op: &Operand| {
        if let Some(local) = operand_local(op) {
            out.push(local);
        }
    };
    match rvalue {
        Rvalue::StructCtor { args, .. } | Rvalue::EnumCtor { args, .. } => {
            for arg in args {
                push(arg);
            }
        }
        Rvalue::ArrayCtor { elems, .. } | Rvalue::TupleCtor { elems, .. } => {
            for elem in elems {
                push(elem);
            }
        }
        Rvalue::MaybeCtor {
            value: Some(value), ..
        }
        | Rvalue::ResultCtor { value, .. }
        | Rvalue::InterfaceCtor { value, .. } => push(value),
        Rvalue::SliceRange { base, .. } | Rvalue::SliceTail { base, .. } => push(base),
        Rvalue::AccessRef { base, .. } => push(base),
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use parser::parse;
    use span::SourceMap;

    fn analyze_text(text: &str) -> EscapeInfo {
        analyze_with_mir(text).0
    }

    fn analyze_with_mir(text: &str) -> (EscapeInfo, mir::Mir) {
        analyze_with_mir_inner(text, true)
    }

    /// Phase 54 rev 17 (54-B1): the view-escape analysis is exercised on MIR whose
    /// source the front end rejects (E5410, a local view escaping), so the type
    /// error is allowed here; the escape map is the subject.
    fn analyze_with_mir_allow_errors(text: &str) -> (EscapeInfo, mir::Mir) {
        analyze_with_mir_inner(text, false)
    }

    fn analyze_with_mir_inner(text: &str, require_clean: bool) -> (EscapeInfo, mir::Mir) {
        let mut sm = SourceMap::new();
        let src = sm.add("t.tn", text);
        let parsed = parse(&sm, src);
        assert!(parsed.errors.is_empty(), "parse: {:?}", parsed.errors);
        let resolved = resolve::resolve(&parsed.ast, src);
        assert!(resolved.errors.is_empty(), "resolve: {:?}", resolved.errors);
        let mut checked = ty::check(&parsed.ast, &resolved.defs, &resolved.res);
        if require_clean {
            assert!(checked.errors.is_empty(), "typeck: {:?}", checked.errors);
        }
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
        (analyze(&mir.mir), mir.mir)
    }

    /// True when some body defines a local named `name` that the analysis marks
    /// escaping.
    fn named_escapes(info: &EscapeInfo, mir: &mir::Mir, name: &str) -> bool {
        mir.bodies.iter().any(|body| {
            body.locals.iter().any(|l| {
                l.name.as_ref() == name
                    && info
                        .escapes
                        .get(&body.key)
                        .is_some_and(|m| m.contains_key(&l.id))
            })
        })
    }

    #[test]
    fn returned_local_escapes() {
        let (info, mir) = analyze_with_mir(
            "struct User { name: string }\n\
             function f(): User { let u = User(\"x\"); return u; }",
        );
        let escapes = &info.escapes[&mir.bodies[0].key];
        assert!(!escapes.is_empty(), "{escapes:?}");
    }

    #[test]
    fn returned_param_escapes() {
        let (info, mir) = analyze_with_mir(
            "struct User { name: string }\n\
             function id(u: User): User { return u; }\n\
             function f(u: User): User { return id(u); }",
        );
        assert!(
            info.param_escapes[&mir.bodies[0].key].contains(&0),
            "{:?}",
            info.param_escapes
        );
        assert!(
            info.param_escapes[&mir.bodies[1].key].contains(&0),
            "{:?}",
            info.param_escapes
        );
    }

    #[test]
    fn local_not_returned_does_not_escape() {
        let (info, mir) = analyze_with_mir(
            "struct User { name: string }\n\
             function f(): void { let u = User(\"x\"); print(u); }",
        );
        let escapes = &info.escapes[&mir.bodies[0].key];
        assert!(escapes.is_empty(), "{escapes:?}");
    }

    fn any_closure_escape(info: &EscapeInfo) -> bool {
        info.escapes
            .values()
            .any(|m| m.values().any(|ks| ks.contains(&EscapeKind::Closure)))
    }

    fn has_kind(info: &EscapeInfo, kind: EscapeKind) -> bool {
        info.escapes
            .values()
            .any(|m| m.values().any(|ks| ks.contains(&kind)))
    }

    #[test]
    fn store_into_write_param_field_escapes() {
        let info = analyze_text(
            "struct W { v: i32 }\n\
             function put(write p: W): void { let x = 7; p.v = x; }\n\
             function main(): void { let w = W(0); put(write w); print(w.v); }",
        );
        assert!(has_kind(&info, EscapeKind::HeapStore), "{:?}", info.escapes);
    }

    #[test]
    fn store_into_owned_param_field_stays_local() {
        let info = analyze_text(
            "struct W { v: i32 }\n\
             function put(move p: W): void { let x = 7; p.v = x; }\n\
             function main(): void { put(W(0)); }",
        );
        assert!(
            !has_kind(&info, EscapeKind::HeapStore),
            "{:?}",
            info.escapes
        );
    }

    #[test]
    fn recursive_call_parameter_escapes() {
        // P14.6.2/P14.8.1: the fixpoint must converge across a recursive call;
        // the returned parameter is an escaping parameter of the recursive body.
        let (info, mir) = analyze_with_mir(
            "struct User { name: string }\n\
             function rec(n: i32, u: User): User {\n\
                 if (n > 0) { return rec(n - 1, u); }\n\
                 return u;\n\
             }",
        );
        assert!(
            info.param_escapes[&mir.bodies[0].key].contains(&1),
            "{:?}",
            info.param_escapes
        );
    }

    /// A14-05: `pick` is generic, so `mir.bodies` holds one body per instance and
    /// the two instances escape parameter 0 differently (`when` picks a
    /// `return v` arm only for the relocatable instantiation). The call site must
    /// look the body up by its mangled instance name; keying by `owner` collapsed
    /// both onto whichever body came last, so exactly one caller disagreed.
    #[test]
    fn each_generic_instance_has_its_own_call_site_summary() {
        let (info, mir) = analyze_with_mir(
            "struct User { name: string }\n\
             struct Position { x: i32 }\n\
             @fixed_after_pin\n\
             struct Slot { v: i32 }\n\
             function pick<T>(v: User, m: T): User where T.Movable {\n\
                 when (T.TriviallyRelocatable) {\n\
                     return v;\n\
                 } else {\n\
                     print(v.name);\n\
                     return User(\"z\");\n\
                 }\n\
             }\n\
             function escaping_caller(): void {\n\
                 let ex = User(\"e\");\n\
                 let r = pick(ex, Position(1));\n\
                 print(r.name);\n\
             }\n\
             function plain_caller(): void {\n\
                 let pl = User(\"p\");\n\
                 let r = pick(pl, Slot(2));\n\
                 print(r.name);\n\
             }",
        );
        let pick_bodies = mir
            .bodies
            .iter()
            .filter(|b| b.closure.is_none() && b.name.starts_with("tn_f") && !b.locals.is_empty())
            .filter(|b| {
                // The two `pick` instances are exactly the bodies whose declared
                // return type is `User` and that take two arguments.
                b.arg_count == 2
            })
            .count();
        assert!(pick_bodies >= 2, "expected two `pick` instances");
        assert!(
            named_escapes(&info, &mir, "ex"),
            "the `return v` instance must make its caller's argument escape: {:?}",
            info.param_escapes
        );
        assert!(
            !named_escapes(&info, &mir, "pl"),
            "the non-returning instance must leave its caller's argument local: {:?}",
            info.param_escapes
        );
    }

    #[test]
    fn escape_analysis_is_deterministic() {
        // P14.6.5: repeated analyses of the same MIR yield the same maps.
        let text = "struct User { name: string }\n\
                    function f(): User { let u = User(\"x\"); return u; }";
        let first = analyze_text(text);
        let second = analyze_text(text);
        assert_eq!(first.escapes, second.escapes);
        assert_eq!(first.param_escapes, second.param_escapes);
    }

    #[test]
    fn captured_local_of_escaping_closure_escapes() {
        // `makeCounter` returns the closure, so the captured `count` escapes.
        let info = analyze_text(
            "function makeCounter(): function() -> i32 {\n\
                 let count = 0;\n\
                 return () => { count += 1; return count; };\n\
             }\n\
             function main(): void { let c = makeCounter(); print(c()); }",
        );
        assert!(any_closure_escape(&info), "{:?}", info.escapes);
    }

    #[test]
    fn captured_local_of_non_escaping_closure_does_not_escape() {
        // The closure is called locally and never escapes, so its captured
        // (non-`Copy`) local stays frame-bounded.
        let info = analyze_text(
            "function main(): void {\n\
                 let s = \"hi\";\n\
                 let show = () => { print(s); };\n\
                 show();\n\
             }",
        );
        assert!(!any_closure_escape(&info), "{:?}", info.escapes);
    }

    #[test]
    fn local_stored_to_global_escapes() {
        let info = analyze_text(
            "let g: i32 = 0;\n\
             function f(): void {\n\
                 let v: i32 = 1;\n\
                 g = v;\n\
             }",
        );
        assert!(has_kind(&info, EscapeKind::Global), "{:?}", info.escapes);
    }

    #[test]
    fn param_stored_to_global_escapes() {
        let info = analyze_text(
            "let g: i32 = 0;\n\
             function f(x: i32): void {\n\
                 g = x;\n\
             }",
        );
        assert!(
            info.param_escapes.values().any(|s| s.contains(&0)),
            "{:?}",
            info.param_escapes
        );
    }

    #[test]
    fn local_stored_to_static_escapes() {
        let info = analyze_text(
            "function f(): void {\n\
                 static let s: i32 = 0;\n\
                 let v: i32 = 1;\n\
                 s = v;\n\
             }",
        );
        assert!(has_kind(&info, EscapeKind::Global), "{:?}", info.escapes);
    }

    #[test]
    fn extern_callee_arg_escapes() {
        // P14.5.1f / §6.1: a callee with no MIR body (extern/FFI) has no
        // parameter summary, so every argument is conservatively escaping.
        let info = analyze_text(
            "extern(C) function consume(read u: i32): void;\n\
             function f(): void {\n\
                 let u: i32 = 1;\n\
                 consume(u);\n\
             }",
        );
        assert!(
            has_kind(&info, EscapeKind::ParamEscape),
            "extern argument must escape: {:?}",
            info.escapes
        );
    }

    #[test]
    fn closure_call_arg_escapes() {
        // P14.5.1f: an indirect (closure) call has no statically-known
        // parameter summary in the escape analysis, so its argument escapes.
        let info = analyze_text(
            "struct User { name: string }\n\
             function f(): void {\n\
                 let u = User(\"x\");\n\
                 let g = (v: User) => { print(v); };\n\
                 g(u);\n\
             }",
        );
        assert!(
            has_kind(&info, EscapeKind::ParamEscape),
            "closure-call argument must escape: {:?}",
            info.escapes
        );
    }

    #[test]
    fn dynamic_call_arg_escapes() {
        // P14.5.1f: a virtual/interface call dispatches dynamically, so its
        // explicit argument is conservatively escaping.
        let info = analyze_text(
            "struct User { name: string }\n\
             interface Shape { function combine(read self, other: User): i32; }\n\
             class Circle { r: i32, }\n\
             Circle implements Shape { function combine(read self, other: User): i32 { return self.r; } }\n\
             function f(s: Shape, u: User): i32 {\n\
                 return s.combine(u);\n\
             }",
        );
        assert!(
            info.param_escapes.values().any(|set| set.contains(&1)),
            "dynamic-call argument must escape: {:?}",
            info.param_escapes
        );
    }

    #[test]
    fn embedded_value_in_returned_aggregate_escapes() {
        // P14.5.1g: `a` is embedded in `Wrapper(a)`, which is returned, so `a`
        // escapes with the aggregate even though `a` is never itself returned.
        let (info, mir) = analyze_with_mir(
            "struct Wrapper { name: string }\n\
             function f(): Wrapper {\n\
                 let a = \"x\";\n\
                 return Wrapper(a);\n\
             }\n\
             function main(): void { print(f().name); }",
        );
        assert!(
            named_escapes(&info, &mir, "a"),
            "value embedded in a returned aggregate must escape: {:?}",
            info.escapes
        );
    }

    #[test]
    fn embedded_value_in_non_escaping_aggregate_does_not_escape() {
        // Control for P14.5.1g: the aggregate never escapes, so the embedded
        // value stays frame-bounded.
        let (info, mir) = analyze_with_mir(
            "struct Wrapper { name: string }\n\
             function f(): void {\n\
                 let a = \"x\";\n\
                 let w = Wrapper(a);\n\
                 print(w.name);\n\
             }\n\
             function main(): void { f(); }",
        );
        assert!(
            !named_escapes(&info, &mir, "a"),
            "value embedded in a non-escaping aggregate must not escape: {:?}",
            info.escapes
        );
    }

    #[test]
    fn view_base_of_returned_aggregate_escapes() {
        // P14.5.1g: `a[0..2]` is a view of the frame array `a`; embedding the
        // view in a returned aggregate makes the view escape, so its base `a`
        // escapes with it.
        let (info, mir) = analyze_with_mir_allow_errors(
            "struct H { s: Slice<i32> }\n\
             function f(): H {\n\
                 let a = [1, 2, 3];\n\
                 return H(a[0..2]);\n\
             }\n\
             function main(): void { print(f().s[0]); }",
        );
        assert!(
            named_escapes(&info, &mir, "a"),
            "base of an escaping view must escape: {:?}",
            info.escapes
        );
    }

    #[test]
    fn named_view_intermediate_propagates_escape() {
        // P14.5.1h: `v` is a named copy of the view temporary; passing it to
        // `keep` (whose parameter is returned) must still make the view source
        // `a` escape. Before the copy edge the MIR `%v = %tmp` hid the alias.
        let (info, mir) = analyze_with_mir_allow_errors(
            "function keep(v: Slice<i32>): Slice<i32> { return v; }\n\
             function f(): Slice<i32> {\n\
                 let a = [1, 2, 3];\n\
                 let v = a[0..2];\n\
                 return keep(v);\n\
             }\n\
             function main(): void { print(f()[0]); }",
        );
        assert!(
            named_escapes(&info, &mir, "v"),
            "the named view must escape: {:?}",
            info.escapes
        );
        assert!(
            named_escapes(&info, &mir, "a"),
            "the named view's base must escape: {:?}",
            info.escapes
        );
    }

    #[test]
    fn param_embedded_in_returned_aggregate_escapes() {
        // P14.5.1g through the interprocedural summary: a parameter embedded in
        // a returned aggregate escapes, so callers must mark the argument.
        let info = analyze_text(
            "struct Wrapper { name: string }\n\
             function wrap(u: string): Wrapper { return Wrapper(u); }\n\
             function main(): void { print(wrap(\"x\").name); }",
        );
        assert!(
            info.param_escapes.values().any(|set| set.contains(&0)),
            "parameter embedded in a returned aggregate must escape: {:?}",
            info.param_escapes
        );
    }
}
