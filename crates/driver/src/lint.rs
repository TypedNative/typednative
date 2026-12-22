//! `tn lint context` (Phase 51 P51.2.1.u4, A51-07): the bootstrap context is not a
//! library parameter type.
//!
//! A reusable API receives the context's *slices* (`FileSystemAuthority`,
//! `ProcessAuthority`, `EnvironmentView`); only the entry point `main` takes the whole
//! `std.context.ProcessContext`. The rule is a lint, not a type-system prohibition, so
//! the report is a warning (**W5101**) and the exit status stays 0.

use ast::{ClassMember, Item, Param};
use resolve::{DefId, Resolution};
use symbol::Symbol;
use ty::{CheckResult, TyId, TyKind};

/// One exported parameter that names the bootstrap context.
pub(crate) struct ContextUse {
    pub span: span::Span,
    pub owner: Symbol,
}

/// Whether `ty` is, or is built from, the recognized `ProcessContext` (`ProcessContext?`,
/// `[ProcessContext]`, `Result<ProcessContext, E>`, a tuple holding it).
fn mentions(check: &CheckResult, ty: TyId, context: DefId) -> bool {
    let resolved = check.cx.resolve(ty);
    match check.cx.kind(resolved).clone() {
        TyKind::Struct(def, args) => {
            def == context || args.types().iter().any(|t| mentions(check, *t, context))
        }
        TyKind::Enum(_, args) | TyKind::Class(_, args) | TyKind::Interface(_, args) => {
            args.types().iter().any(|t| mentions(check, *t, context))
        }
        TyKind::Optional(inner)
        | TyKind::Slice(inner)
        | TyKind::OwnedSlice(inner)
        | TyKind::Array(inner, _)
        | TyKind::Ptr(inner)
        | TyKind::NonNull(inner) => mentions(check, inner, context),
        TyKind::Result(ok, err) => mentions(check, ok, context) || mentions(check, err, context),
        TyKind::Tuple(items) => items.iter().any(|t| mentions(check, *t, context)),
        _ => false,
    }
}

fn scan(
    res: &Resolution,
    check: &CheckResult,
    context: DefId,
    id: ast::NodeId,
    name: &Symbol,
    params: &[Param],
    out: &mut Vec<ContextUse>,
) {
    let Some(def) = res.def_of(id) else {
        return;
    };
    let Some(sig) = check.tables.fn_sigs.get(&def) else {
        return;
    };
    // A method signature may carry the receiver first; align the declared parameters
    // with the end of the signature.
    let offset = sig.params.len().saturating_sub(params.len());
    for (index, param) in params.iter().enumerate() {
        if let Some(ty) = sig.params.get(offset + index) {
            if mentions(check, *ty, context) {
                out.push(ContextUse {
                    span: param.ty.span,
                    owner: name.clone(),
                });
            }
        }
    }
}

/// Reports every exported parameter of the bootstrap `ProcessContext` as **W5101** and
/// prints the summary line. Shared by the old pipeline and the analysis-driven
/// `tn lint context`, so both report the same diagnostics in the same order.
/// Returns the number of parameters reported.
pub(crate) fn report_context_uses(
    handler: &diag::Handler,
    items: &[Item],
    res: &Resolution,
    check: &CheckResult,
) -> usize {
    let uses = library_context_uses(items, res, check);
    for found in &uses {
        handler.emit(
            diag::Diagnostic::warning(
                "W5101",
                format!(
                    "`{}` takes the bootstrap `ProcessContext` as a parameter",
                    found.owner.as_ref()
                ),
            )
            .with_primary(
                found.span,
                "a reusable API receives a context slice instead",
            )
            .with_note(diag::Diagnostic::note(
                "take `FileSystemAuthority`, `ProcessAuthority` or `EnvironmentView`; \
                 only the entry point `main` receives the whole `ProcessContext`",
            )),
        );
    }
    println!(
        "{} exported parameter(s) of type ProcessContext",
        uses.len()
    );
    uses.len()
}

/// The exported functions and methods that take the bootstrap context as (part of) a
/// parameter type. The entry point `main` is never reported.
pub(crate) fn library_context_uses(
    items: &[Item],
    res: &Resolution,
    check: &CheckResult,
) -> Vec<ContextUse> {
    let Some(context) = res.process_context else {
        return Vec::new();
    };
    let mut out = Vec::new();
    // The flattened program has no `export` wrappers: visibility is `Resolution::exported`.
    let exported = |id: ast::NodeId| {
        res.def_of(id)
            .is_some_and(|def| res.exported.contains(&def))
    };
    for item in items {
        match item {
            Item::Fn(decl) if decl.name.as_ref() != "main" && exported(decl.id) => {
                scan(
                    res,
                    check,
                    context,
                    decl.id,
                    &decl.name,
                    &decl.params,
                    &mut out,
                );
            }
            Item::Extend(decl) if exported(decl.id) => {
                for m in &decl.methods {
                    scan(res, check, context, m.id, &m.name, &m.params, &mut out);
                }
            }
            Item::Implements(decl) if exported(decl.id) => {
                for m in &decl.methods {
                    scan(res, check, context, m.id, &m.name, &m.params, &mut out);
                }
            }
            Item::Interface(decl) if exported(decl.id) => {
                for m in &decl.methods {
                    scan(res, check, context, m.id, &m.name, &m.params, &mut out);
                }
            }
            Item::Class(decl) if exported(decl.id) => {
                for member in &decl.members {
                    if let ClassMember::Method(m) = member {
                        scan(res, check, context, m.id, &m.name, &m.params, &mut out);
                    }
                }
            }
            _ => {}
        }
    }
    out
}
