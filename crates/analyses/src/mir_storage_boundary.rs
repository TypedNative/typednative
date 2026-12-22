//! Managed-to-local storage boundary (Phase 15 §5.3, E1501).
//!
//! For a `Heap + Traced` object `A` that references a `Stack + Local` value
//! `B` with a shorter lifetime, the frozen rule rejects (promotion/copy are
//! Phase 19). The violation must be *certain* from existing facts — storage
//! decisions, MIR value flow, and types — so this check fires only when:
//!
//! - `A` is `Heap + Traced` **and** escapes its frame (otherwise `A` dies
//!   with the frame and no lifetime inversion exists), and
//! - a frame-backed slice value provably flows into `A`'s bytes: either `A`
//!   itself is a managed slice view into frame storage, or an aggregate `A`
//!   is constructed (transitively, through copies and whole-value borrows)
//!   from a `Stack + Local` slice rooted at a frame array.
//!
//! A slice value is a `{ptr, len}` pair, so copying it copies the frame
//! address: after the frame dies the managed object dangles. Scalar and
//! inline-aggregate copies are safe (no address is retained) and never fire.
//!
//! Deliberately out of scope (kept as current behavior, no invented
//! verdicts):
//! - escaping closures: Phase 17 §5.2 never captures by reference when
//!   escaping (E1701 invariant), and MIR escape propagation marks every
//!   capture escaping, so a captured frame slice is `Heap + Owned`, never
//!   `Stack + Local` — the rule's letter does not apply;
//! - struct-backed escaping interfaces: owned by Phase 27 (`E0301`);
//! - `StoreField` into an escaping aggregate: escape propagation marks the
//!   stored value escaping (`Heap + Owned`), so the rule's letter does not
//!   apply (the residual imprecision is Phase 23 field-sensitivity);
//! - nested containment (a struct/array holding a slice) and
//!   projection-out (`h.field`): placing a specific frame address needs
//!   field-sensitive provenance (Phase 23/G03);
//! - integer addresses (`address_of` locals, `Ptr<T>`): no taint facts exist;
//! - slice sources without frame provenance (parameters, call results,
//!   globals): the target may outlive the frame, so the violation is not
//!   certain.

use std::collections::{HashMap, HashSet};

use mir::{LocalId, Mir, MirBody, Operand, Rvalue, Stmt};
use ty::{CheckResult, TyId, TyKind};

use crate::mir_storage::{Lifetime, StorageEntry};

/// Rejects certain managed-to-local violations with E1501.
pub fn check_boundary(
    mir: &Mir,
    entries: &[StorageEntry],
    check: &CheckResult,
) -> Vec<diag::Diagnostic> {
    let checker = BoundaryChecker {
        check,
        decisions: entries
            .iter()
            .map(|e| ((e.function.clone(), e.local), e))
            .collect(),
    };
    let mut diagnostics = Vec::new();
    for entry in entries {
        if entry.lifetime != Lifetime::Traced || !entry.escaping {
            continue;
        }
        let Some(body) = mir.bodies.iter().find(|body| body.key == entry.function) else {
            continue;
        };
        if let Some(witness) = checker.find_frame_slice(body, entry.local) {
            diagnostics.push(render_e1501(entry, &witness));
        }
    }
    diagnostics
}

/// A frame-backed slice witness: the slice local that provably denotes frame
/// storage (a `SliceRange` over a frame array literal, or a whole-value
/// copy/borrow of such a slice).
struct Witness {
    slice_name: String,
    slice_span: span::Span,
    /// True when the witness is the managed object itself (a view), rather
    /// than a value captured into it.
    is_self: bool,
}

struct BoundaryChecker<'a> {
    check: &'a CheckResult,
    decisions: HashMap<(mir::BodyKey, LocalId), &'a StorageEntry>,
}

impl BoundaryChecker<'_> {
    fn local_ty(&self, body: &MirBody, local: LocalId) -> Option<TyId> {
        body.locals.iter().find(|l| l.id == local).map(|l| l.ty)
    }

    fn local_span(&self, body: &MirBody, local: LocalId) -> Option<span::Span> {
        body.locals.iter().find(|l| l.id == local).map(|l| l.span)
    }

    fn local_name(&self, body: &MirBody, local: LocalId) -> String {
        body.locals
            .iter()
            .find(|l| l.id == local)
            .map(|l| l.name.as_ref().to_string())
            .unwrap_or_else(|| format!("%{local}"))
    }

    fn is_slice_ty(&self, ty: TyId) -> bool {
        matches!(
            self.check.cx.kind(self.check.cx.resolve(ty)),
            TyKind::Slice(_) | TyKind::OwnedSlice(_)
        )
    }

    fn is_stack_local(&self, body: &MirBody, local: LocalId) -> bool {
        self.decisions
            .get(&(body.key.clone(), local))
            .is_some_and(|e| e.lifetime == Lifetime::Local)
    }

    /// Definitions of `local` in statement order (path-insensitive union).
    fn defs<'b>(&self, body: &'b MirBody, local: LocalId) -> Vec<&'b Rvalue> {
        let mut out = Vec::new();
        for block in &body.blocks {
            diag::cancel::checkpoint();
            for stmt in &block.stmts {
                diag::cancel::checkpoint();
                if let Stmt::Assign(target, rvalue) = stmt {
                    if *target == local {
                        out.push(rvalue);
                    }
                }
            }
        }
        out
    }

    fn operand_local(op: &Operand) -> Option<LocalId> {
        match op {
            Operand::Copy(local) | Operand::Move(local) => Some(*local),
            Operand::Const(_, _) => None,
        }
    }

    /// Follows `Copy`/`Move` chains to terminal locals (union over
    /// redefinitions, cycle-guarded).
    fn resolve_uses(
        &self,
        body: &MirBody,
        local: LocalId,
        seen: &mut HashSet<LocalId>,
    ) -> Vec<LocalId> {
        if !seen.insert(local) {
            return Vec::new();
        }
        let defs = self.defs(body, local);
        if defs.is_empty() {
            return vec![local];
        }
        let mut terminals = Vec::new();
        let mut progressed = false;
        for def in defs {
            if let Rvalue::Use(op) = def {
                if let Some(target) = Self::operand_local(op) {
                    progressed = true;
                    terminals.extend(self.resolve_uses(body, target, seen));
                } else {
                    terminals.push(local);
                }
            } else {
                terminals.push(local);
            }
        }
        if !progressed && terminals.is_empty() {
            terminals.push(local);
        }
        terminals.sort_unstable();
        terminals.dedup();
        terminals
    }

    /// The frame storage root of slice `local`, if it provably denotes frame
    /// storage: a `SliceRange` over a frame array (or sub-slice thereof), a
    /// whole-value copy/borrow of such a slice. Returns the rooting frame
    /// local. Parameters, call results, globals, and projections are
    /// unproven and yield `None`.
    fn frame_slice_root(
        &self,
        body: &MirBody,
        local: LocalId,
        seen: &mut HashSet<LocalId>,
    ) -> Option<LocalId> {
        let ty = self.local_ty(body, local)?;
        if !self.is_slice_ty(ty) {
            return None;
        }
        if !seen.insert(local) {
            return None;
        }
        for def in self.defs(body, local) {
            match def {
                Rvalue::Use(op) => {
                    if let Some(target) = Self::operand_local(op) {
                        if let Some(root) = self.frame_slice_root(body, target, seen) {
                            return Some(root);
                        }
                    }
                }
                Rvalue::AccessRef { base, path, .. } => {
                    if !path.is_empty() {
                        continue;
                    }
                    if let Some(base_local) = Self::operand_local(base) {
                        let mut inner = HashSet::new();
                        for terminal in self.resolve_uses(body, base_local, &mut inner) {
                            if let Some(root) = self.frame_slice_root(body, terminal, seen) {
                                return Some(root);
                            }
                        }
                    }
                }
                Rvalue::SliceRange { base, .. } => {
                    if let Some(base_local) = Self::operand_local(base) {
                        let mut inner = HashSet::new();
                        for terminal in self.resolve_uses(body, base_local, &mut inner) {
                            if let Some(root) = self.frame_storage_root(body, terminal) {
                                return Some(root);
                            }
                        }
                    }
                }
                // An inline array literal is constructed in place: its
                // elements live in the frame, so a slice of it is
                // frame-backed. (Array literals are slice-typed, so this arm
                // lives here rather than only in `frame_storage_root`.)
                Rvalue::ArrayCtor { elems, .. }
                    if elems.iter().all(|e| matches!(e, Operand::Const(_, _))) =>
                {
                    return Some(local);
                }
                _ => {}
            }
        }
        None
    }

    /// The terminal `local` provably denotes frame storage: a `Stack + Local`
    /// decision (excluding parameters, whose storage the callee does not
    /// own), a frame-backed slice, or a fresh inline array literal.
    fn frame_storage_root(&self, body: &MirBody, local: LocalId) -> Option<LocalId> {
        if (local as usize) < body.arg_count {
            return None;
        }
        if self
            .local_ty(body, local)
            .is_some_and(|ty| self.is_slice_ty(ty))
        {
            return self.frame_slice_root(body, local, &mut HashSet::new());
        }
        if self.is_stack_local(body, local) {
            return Some(local);
        }
        // A fresh inline array literal is constructed in place: its elements
        // live in the frame.
        let defs = self.defs(body, local);
        if defs.iter().any(|def| {
            matches!(def, Rvalue::ArrayCtor { elems, .. } if elems.iter().all(|e| matches!(e, Operand::Const(_, _))))
        }) {
            return Some(local);
        }
        None
    }

    /// Value-flow operands: positions where the operand's value is retained
    /// (wholly or by view) in the assigned value. Calls are excluded (a call
    /// result's provenance is unknown); projections are excluded (placing a
    /// field needs field-sensitive provenance, Phase 23); closure captures
    /// are excluded (an escaping closure never captures by reference,
    /// Phase 17 §5.2, and every capture is marked escaping).
    fn flow_operands(rvalue: &Rvalue) -> Vec<LocalId> {
        let mut out = Vec::new();
        let mut push = |op: &Operand| {
            if let Some(local) = Self::operand_local(op) {
                out.push(local);
            }
        };
        match rvalue {
            Rvalue::Use(op) => push(op),
            Rvalue::StructCtor { args, .. } | Rvalue::EnumCtor { args, .. } => {
                for arg in args {
                    push(arg);
                }
            }
            Rvalue::TupleCtor { elems, .. } | Rvalue::ArrayCtor { elems, .. } => {
                for elem in elems {
                    push(elem);
                }
            }
            Rvalue::AccessRef { base, path, .. } => {
                if path.is_empty() {
                    push(base);
                }
            }
            Rvalue::SliceRange { base, .. } => push(base),
            Rvalue::InterfaceCtor { value, .. } => push(value),
            _ => {}
        }
        out
    }

    /// Finds a frame-backed slice flowing into managed object `root`,
    /// searching `root` itself (a managed view) and everything retained in
    /// its value.
    fn find_frame_slice(&self, body: &MirBody, root: LocalId) -> Option<Witness> {
        let mut visited = HashSet::new();
        let mut stack = vec![root];
        while let Some(local) = stack.pop() {
            diag::cancel::checkpoint();
            if !visited.insert(local) {
                continue;
            }
            if self
                .frame_slice_root(body, local, &mut HashSet::new())
                .is_some()
            {
                let witness = Witness {
                    slice_name: self.local_name(body, local),
                    slice_span: self.local_span(body, local)?,
                    is_self: local == root,
                };
                return Some(witness);
            }
            for def in self.defs(body, local) {
                stack.extend(Self::flow_operands(def));
            }
        }
        None
    }
}

fn render_e1501(managed: &StorageEntry, witness: &Witness) -> diag::Diagnostic {
    if witness.is_self {
        diag::Diagnostic::error(
            "E1501",
            format!(
                "managed object `{}` would reference shorter-lived storage",
                managed.name
            ),
        )
        .with_primary(
            managed.span,
            format!(
                "`{}` is Heap + Traced and escapes this frame, but it is a frame-bound slice view (Stack + Local)",
                managed.name
            ),
        )
        .with_note(diag::Diagnostic::note(
            "promotion/copy into longer-lived storage is not yet supported (Phase 19); \
             restructure so the referent outlives the managed object",
        ))
    } else {
        diag::Diagnostic::error(
            "E1501",
            format!(
                "managed object `{}` would reference shorter-lived storage",
                managed.name
            ),
        )
        .with_primary(
            managed.span,
            format!(
                "`{}` is Heap + Traced and escapes this frame, but it retains `{}` (Stack + Local), a frame-bound slice",
                managed.name, witness.slice_name
            ),
        )
        .with_secondary(witness.slice_span)
        .with_note(diag::Diagnostic::note(
            "promotion/copy into longer-lived storage is not yet supported (Phase 19); \
             restructure so the referent outlives the managed object",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mir_escape;
    use crate::mir_storage;

    fn check_text(text: &str) -> Vec<diag::Diagnostic> {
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
        let escape = mir_escape::analyze(&mir.mir);
        let entries = mir_storage::analyze(&mir.mir, &escape, &checked);
        check_boundary(&mir.mir, &entries, &checked)
    }

    fn has_e1501(diags: &[diag::Diagnostic]) -> bool {
        diags.iter().any(|d| d.code == "E1501")
    }

    #[test]
    fn managed_struct_capturing_frame_slice_is_e1501() {
        let diags = check_text(
            "struct H { s: Slice<i32> }\n\
             function f(): H {\n\
                 let a = [1, 2, 3];\n\
                 let v = a[0..2];\n\
                 let managed m = H(v);\n\
                 return m;\n\
             }\n\
             function main(): void { print(f().s[0]); }",
        );
        assert!(has_e1501(&diags), "{diags:?}");
    }

    #[test]
    fn managed_slice_view_into_frame_is_e1501() {
        let diags = check_text(
            "function f(): Slice<i32> {\n\
                 let a = [1, 2, 3];\n\
                 let managed s: Slice<i32> = a[0..2];\n\
                 return s;\n\
             }\n\
             function main(): void { print(f()[0]); }",
        );
        assert!(has_e1501(&diags), "{diags:?}");
    }

    #[test]
    fn class_handle_capturing_frame_slice_is_e1501() {
        let diags = check_text(
            "class C { s: Slice<i32>, }\n\
             function f(): C {\n\
                 let a = [1, 2, 3];\n\
                 let v = a[0..2];\n\
                 let c = C(v);\n\
                 return c;\n\
             }\n\
             function main(): void { print(f().s[0]); }",
        );
        assert!(has_e1501(&diags), "{diags:?}");
    }

    #[test]
    fn borrowed_slice_captured_by_managed_is_e1501() {
        let diags = check_text(
            "struct H { s: Slice<i32> }\n\
             function f(): H {\n\
                 let a = [1, 2, 3];\n\
                 let v = a[0..2];\n\
                 let read r = v;\n\
                 let managed m = H(r);\n\
                 return m;\n\
             }\n\
             function main(): void { print(f().s[0]); }",
        );
        assert!(has_e1501(&diags), "{diags:?}");
    }

    #[test]
    fn scalar_copy_into_escaping_managed_is_clean() {
        // A by-value scalar is copied into the object; no frame address is
        // retained, so there is no violation.
        let diags = check_text(
            "struct Counter { n: i32 }\n\
             function f(): Counter {\n\
                 let b = 41;\n\
                 let managed m = Counter(b);\n\
                 return m;\n\
             }\n\
             function main(): void { print(f().n); }",
        );
        assert!(!has_e1501(&diags), "{diags:?}");
    }

    #[test]
    fn non_escaping_managed_slice_is_clean() {
        // Neither object outlives the frame, so no lifetime inversion exists.
        let diags = check_text(
            "struct H { s: Slice<i32> }\n\
             function f(): void {\n\
                 let a = [1, 2, 3];\n\
                 let v = a[0..2];\n\
                 let managed m = H(v);\n\
                 print(m.s[0]);\n\
             }\n\
             function main(): void { f(); }",
        );
        assert!(!has_e1501(&diags), "{diags:?}");
    }

    #[test]
    fn string_into_escaping_managed_is_clean() {
        // String data is not frame storage.
        let diags = check_text(
            "struct Hs { s: string }\n\
             function f(): Hs {\n\
                 let t = \"hello\";\n\
                 let managed m = Hs(t);\n\
                 return m;\n\
             }\n\
             function main(): void { print(f().s); }",
        );
        assert!(!has_e1501(&diags), "{diags:?}");
    }

    #[test]
    fn escaping_closure_capture_is_clean() {
        // Phase 17 §5.2: an escaping closure captures by value/move, never by
        // reference, so no frame address reaches the heap environment.
        let diags = check_text(
            "function makeCounter(): function() -> i32 {\n\
                 let count = 0;\n\
                 return () => { count += 1; return count; };\n\
             }\n\
             function main(): void { let c = makeCounter(); print(c()); }",
        );
        assert!(!has_e1501(&diags), "{diags:?}");
    }

    #[test]
    fn e1501_names_value_and_lifetimes() {
        let diags = check_text(
            "struct H { s: Slice<i32> }\n\
             function f(): H {\n\
                 let a = [1, 2, 3];\n\
                 let v = a[0..2];\n\
                 let managed m = H(v);\n\
                 return m;\n\
             }\n\
             function main(): void { print(f().s[0]); }",
        );
        let diag = diags.iter().find(|d| d.code == "E1501").expect("{diags:?}");
        let text = format!("{diag:?}");
        assert!(
            text.contains('`') && text.contains("Heap + Traced"),
            "{text}"
        );
        assert!(text.contains("Stack + Local"), "{text}");
    }
}
