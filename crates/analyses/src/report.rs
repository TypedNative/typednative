//! Human-readable storage reporting (`--explain-memory`, design §39).
//!
//! Rendering moved out of [`crate::mir_storage`] so analysis (storage
//! decisions) and reporting (text output) have separate owners.

use hir::HirAccess;
use ty::{CheckResult, TyId};

use crate::mir_storage::{Lifetime, Location, StorageEntry};

/// Render static effect violations using Phase 47 rev82 §15.1 codes.
pub fn effect_diagnostics(report: &crate::mir_effects::Report) -> Vec<diag::Diagnostic> {
    use crate::mir_effects::ViolationKind;
    report.violations.iter().map(|violation| {
        let message = match &violation.kind {
            ViolationKind::CpuWork => "CPU parallel work may suspend or perform opaque I/O".to_string(),
            ViolationKind::MissingDynamicCeiling => "dynamic dispatch requires an explicit conservative effect ceiling".to_string(),
            ViolationKind::CeilingExceeded { implementation } => format!(
                "inferred effects of `{}` exceed the declared effect ceiling", implementation.path),
        };
        let code = match violation.kind {
            ViolationKind::CpuWork => "E4720",
            ViolationKind::MissingDynamicCeiling => "E4721",
            ViolationKind::CeilingExceeded { .. } => "E4722",
        };
        let mut diagnostic = diag::Diagnostic::error(code, message);
        if let Some(span) = violation.span {
            diagnostic = diagnostic.with_primary(span, "effect restriction violated here");
        } else {
            diagnostic = diagnostic.unlocated();
        }
        diagnostic.with_note(diag::Diagnostic::note(format!(
            "{} [instance {:016x}], bb{}:{}; call: MaySuspend={}, OpaqueIO={}; latent: MaySuspend={}, OpaqueIO={}",
            violation.site.body.path, violation.site.body.substs_fp,
            violation.site.block, violation.site.statement,
            violation.effects.call.may_suspend, violation.effects.call.opaque_io,
            violation.effects.latent.may_suspend, violation.effects.latent.opaque_io,
        )))
    }).collect()
}

/// Renders the human-readable `--explain-memory` report (design §39).
pub fn explain_storage(
    entries: &[StorageEntry],
    check: &CheckResult,
    defs: &resolve::DefTable,
) -> String {
    // Phase 15 §5.5: the report is stable and sorted by the binding's identity,
    // never by the analysis' discovery order (CR-analyses-13): `(body path,
    // substitution fingerprint, local)`.
    let mut entries: Vec<&StorageEntry> = entries.iter().collect();
    entries.sort_by(|a, b| {
        (a.function.path.as_str(), a.function.substs_fp, a.local).cmp(&(
            b.function.path.as_str(),
            b.function.substs_fp,
            b.local,
        ))
    });
    let mut out = String::new();
    for entry in entries {
        out.push_str(&format!("{}:\n", entry.name));
        out.push_str(&format!("  type: {}\n", type_string(check, defs, entry.ty)));
        out.push_str(&format!("  access: {}\n", access_str(entry.access)));
        out.push_str(&format!("  location: {}\n", location_str(entry.location)));
        out.push_str(&format!("  lifetime: {}\n", lifetime_str(entry.lifetime)));
        out.push_str(&format!("  reason: {}\n", entry.reason));
    }
    out
}

/// Phase 19/20: explain implicit GC fallback, or reject it in strict mode.
/// Emits **E2001** in `--strict-memory`, and a **P1900** perf note otherwise.
///
/// Phase 20 rev 3 (P20.5.1c/§7): an explicit `managed` binding is never an
/// implicit fallback, but it is marked with the **N2003** note — in both compile
/// modes — recording the `Heap + Traced` selection at the binding's span. No
/// type is non-manageable in v1, so this note is the observable effect of every
/// explicit `managed`.
pub fn emit_storage_policy(
    entries: &[StorageEntry],
    strict_memory: &dyn Fn(span::SourceId) -> bool,
    no_gc: &dyn Fn(span::SourceId) -> bool,
    handler: &diag::Handler,
) {
    for entry in entries {
        // Phase 20 §13 item 3: the mode subsumes strict memory; a traced
        // decision is E2004 and a heap-owned promotion is E2005 (level 0).
        if no_gc(entry.span.src) {
            let mut diagnostics = Vec::new();
            crate::mir_no_gc::storage_policy(std::slice::from_ref(entry), no_gc, &mut diagnostics);
            for diagnostic in diagnostics {
                handler.emit(diagnostic);
            }
            continue;
        }
        if entry.explicit {
            handler.emit(
                diag::Diagnostic::new(
                    diag::Level::Note,
                    "N2003",
                    format!(
                        "`{}` uses explicit managed storage: Heap + Traced",
                        entry.name
                    ),
                )
                .with_primary(entry.span, "explicit `managed` storage selected"),
            );
            continue;
        }
        if !entry.fallback {
            continue;
        }
        if strict_memory(entry.span.src) {
            handler.emit(
                diag::Diagnostic::error(
                    "E2001",
                    format!("`{}` requires managed storage", entry.name),
                )
                .with_primary(entry.span, "implicit managed storage is selected here")
                .with_note(diag::Diagnostic::note(
                    "implicit GC fallback is disabled; restructure to a provable \
                     lifetime, use owned storage, or opt in with `managed`",
                )),
            );
        } else {
            handler.emit(
                diag::Diagnostic::perf_note(
                    "P1900",
                    format!(
                        "`{}` requires managed storage; selected storage: Heap + Traced ({})",
                        entry.name, entry.reason
                    ),
                )
                .with_primary(entry.span, "implicit managed storage is selected here"),
            );
        }
    }
}

/// Type name with user-defined struct/enum names resolved.
pub fn type_string(check: &CheckResult, defs: &resolve::DefTable, ty: TyId) -> String {
    use ty::TyKind;
    let ty = check.cx.resolve(ty);
    match check.cx.kind(ty) {
        TyKind::Struct(def, _) | TyKind::Enum(def, _) | TyKind::Param(def) => {
            defs.get(*def).name.to_string()
        }
        TyKind::Optional(inner) => format!("{}?", type_string(check, defs, *inner)),
        TyKind::Slice(inner) | TyKind::OwnedSlice(inner) => {
            format!("[{}]", type_string(check, defs, *inner))
        }
        TyKind::Array(inner, n) => format!("[{}; {}]", type_string(check, defs, *inner), n),
        TyKind::Tuple(elems) => {
            let parts: Vec<String> = elems.iter().map(|t| type_string(check, defs, *t)).collect();
            format!("({})", parts.join(", "))
        }
        TyKind::Result(ok, err) => format!(
            "Result<{}, {}>",
            type_string(check, defs, *ok),
            type_string(check, defs, *err)
        ),
        TyKind::Range(inner, _) | TyKind::RangeTo(inner, _) | TyKind::RangeFrom(inner) => {
            format!("Range<{}>", type_string(check, defs, *inner))
        }
        TyKind::Func(_) => "function".to_string(),
        _ => check.cx.display(ty),
    }
}

fn access_str(access: HirAccess) -> &'static str {
    match access {
        HirAccess::Owned => "owner",
        HirAccess::Read => "read",
        HirAccess::Write => "write",
        HirAccess::Move => "move",
    }
}

fn location_str(location: Location) -> &'static str {
    match location {
        Location::Stack => "stack",
        Location::Heap => "heap",
    }
}

fn lifetime_str(lifetime: Lifetime) -> &'static str {
    match lifetime {
        Lifetime::Local => "local",
        Lifetime::Owned => "owned",
        Lifetime::Traced => "traced",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn e2001_carries_the_storage_entry_span() {
        // A20-04: the diagnostic used to have no primary label, so the user saw
        // `<unknown>` and a compiler-temporary name.
        let span = span::Span::new(span::SourceId(0), span::BytePos(3), span::BytePos(9));
        let entry = StorageEntry {
            function: mir::body_key("test", 0),
            local: 0,
            name: "allocation site".to_string(),
            ty: TyId(0),
            access: HirAccess::Owned,
            location: Location::Heap,
            lifetime: Lifetime::Traced,
            reason: "class/interface handle requires managed storage".to_string(),
            escaping: false,
            span,
            fallback: true,
            explicit: false,
        };
        let handler = diag::Handler::new();
        emit_storage_policy(&[entry], &|_| true, &|_| false, &handler);
        let diagnostic = handler
            .diagnostics()
            .into_iter()
            .find(|d| d.code == "E2001")
            .expect("E2001");
        assert_eq!(diagnostic.labels.len(), 1, "{diagnostic:?}");
        assert_eq!(diagnostic.labels[0].span, span);
        assert!(diagnostic.message.contains("allocation site"));
    }

    #[test]
    fn explicit_managed_emits_n2003_in_both_modes() {
        // Phase 20 rev 3: every explicit `managed` is `Heap + Traced` and is
        // marked with N2003; it is never a strict-memory error.
        let span = span::Span::new(span::SourceId(0), span::BytePos(4), span::BytePos(12));
        let entry = StorageEntry {
            function: mir::body_key("test", 0),
            local: 0,
            name: "s".to_string(),
            ty: TyId(0),
            access: HirAccess::Owned,
            location: Location::Heap,
            lifetime: Lifetime::Traced,
            reason: "explicit `managed` storage: Heap + Traced".to_string(),
            escaping: false,
            span,
            fallback: false,
            explicit: true,
        };
        for strict in [false, true] {
            let handler = diag::Handler::new();
            emit_storage_policy(
                std::slice::from_ref(&entry),
                &|_| strict,
                &|_| false,
                &handler,
            );
            assert_eq!(handler.error_count(), 0, "strict={strict}");
            let diagnostic = handler
                .diagnostics()
                .into_iter()
                .find(|d| d.code == "N2003")
                .expect("N2003");
            assert!(
                diagnostic.message.contains("Heap + Traced"),
                "{diagnostic:?}"
            );
            assert_eq!(diagnostic.labels.len(), 1, "{diagnostic:?}");
            assert_eq!(diagnostic.labels[0].span, span);
        }
    }
}
