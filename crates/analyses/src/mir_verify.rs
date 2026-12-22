//! MIR verifier for the Phase 17 E1701 invariant.
//!
//! `hir::lower` chooses a by-reference capture only for a closure it believes
//! is non-escaping (P17.5.2), and Phase 17 rev 3 makes the escaping
//! combination unreachable by construction. The old `debug_assert!` was
//! tautological (the `by_ref` flag is set only in the non-escaping branch), so
//! it could not catch a misclassification of the *escape* itself. This pass
//! is the independent check: it uses Phase 14's MIR escape classification and
//! the closure body's `EnvLoad`/`EnvAddr` by-reference flags, and reports the
//! reserved E1701 if an escaping closure still holds a frame capture.

use std::collections::HashMap;

use diag::Diagnostic;
use mir::{Mir, Rvalue, Stmt};

use crate::mir_escape::EscapeInfo;

/// Checks the E1701 invariant over a lowered program. Returns the diagnostics
/// to emit; valid programs produce none.
pub fn verify_escaping_closure_captures(mir: &Mir, escape: &EscapeInfo) -> Vec<Diagnostic> {
    // A lifted closure body remembers its closure id; the environment loads in
    // that body tell which captures are by-reference (the `capture_by_ref` flag
    // is not carried by `Rvalue::ClosureCtor`).
    let mut by_ref: HashMap<u32, bool> = HashMap::new();
    for body in &mir.bodies {
        diag::cancel::checkpoint();
        if let Some(id) = body.closure {
            by_ref.insert(id, closure_body_has_by_ref(body));
        }
    }

    let mut out = Vec::new();
    for body in mir.bodies.iter() {
        diag::cancel::checkpoint();
        for block in &body.blocks {
            diag::cancel::checkpoint();
            for stmt in &block.stmts {
                diag::cancel::checkpoint();
                let Stmt::Assign(dest, Rvalue::ClosureCtor { id, .. }) = stmt else {
                    continue;
                };
                if !by_ref.get(id).copied().unwrap_or(false) {
                    continue;
                }
                let escapes = escape
                    .escapes
                    .get(&body.key)
                    .is_some_and(|locals| locals.contains_key(dest));
                if !escapes {
                    continue;
                }
                let Some(local) = body.locals.get(*dest as usize) else {
                    continue;
                };
                out.push(
                    Diagnostic::error("E1701", "escaping closure captures frame storage")
                        .with_primary(
                            local.span,
                            "this closure escapes with a by-reference (frame) capture",
                        )
                        .with_note(Diagnostic::note(
                            "capture by move/owned, keep the closure non-escaping, or move the \
                             state to managed storage (Phase 17 §5.5)",
                        )),
                );
            }
        }
    }
    out
}

/// True when the closure body loads or takes the address of a by-reference
/// capture (the environment field is the enclosing frame local's address).
fn closure_body_has_by_ref(body: &mir::MirBody) -> bool {
    body.blocks
        .iter()
        .flat_map(|block| &block.stmts)
        .any(|stmt| {
            matches!(
                stmt,
                Stmt::Assign(_, Rvalue::EnvLoad { by_ref: true, .. })
                    | Stmt::Assign(_, Rvalue::EnvAddr { .. })
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mir_escape::EscapeKind;
    use mir::LocalId;
    use parser::parse;
    use span::SourceMap;

    fn analyze_with_mir(text: &str) -> (Mir, EscapeInfo) {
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
        (mir.mir, escape)
    }

    fn closure_ctor(mir: &Mir) -> Option<(&mir::MirBody, LocalId)> {
        for body in mir.bodies.iter() {
            for block in &body.blocks {
                for stmt in &block.stmts {
                    if let Stmt::Assign(dest, Rvalue::ClosureCtor { .. }) = stmt {
                        return Some((body, *dest));
                    }
                }
            }
        }
        None
    }

    #[test]
    fn a_by_ref_capture_in_an_escaping_closure_is_e1701() {
        // Non-escaping by construction; flip the Phase 14 classification to
        // simulate a misclassified escape (the verifier is the safety net).
        let (mir, mut escape) =
            analyze_with_mir("function f(): void { let c = 0; let g = () => { c += 1; }; g(); }");
        let (body, dest) = closure_ctor(&mir).expect("closure ctor");
        escape
            .escapes
            .entry(body.key.clone())
            .or_default()
            .insert(dest, [EscapeKind::Return].into_iter().collect());
        let diagnostics = verify_escaping_closure_captures(&mir, &escape);
        assert!(
            diagnostics.iter().any(|d| d.code == "E1701"),
            "{diagnostics:?}"
        );
    }

    #[test]
    fn a_non_escaping_by_ref_capture_is_not_reported() {
        let (mir, escape) =
            analyze_with_mir("function f(): void { let c = 0; let g = () => { c += 1; }; g(); }");
        assert!(
            verify_escaping_closure_captures(&mir, &escape).is_empty(),
            "{:?}",
            verify_escaping_closure_captures(&mir, &escape)
        );
    }
}
