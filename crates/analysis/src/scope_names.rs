//! Phase 51 section 2.21 item 3 / Phase 44 section 26: an `open_scope` whose argument is a string
//! literal naming a scope the program's target does not declare is a build/configuration
//! diagnostic (**E4441**), not a run-time failure.

use ast::{ExprKind, Item, Literal};
use diag::{Diagnostic, Handler};
use resolve::DefTable;
use ty::CheckResult;

/// Reports **E4441** for each `open_scope("name")` call (the standard library's
/// `FileSystemAuthority.open_scope`, as the checker selected it) whose literal `name` is not in
/// `scopes`. A non-literal argument is checked at run time.
pub fn validate(
    items: &[Item],
    defs: &DefTable,
    checked: &CheckResult,
    sm: &span::SourceMap,
    scopes: &[String],
    handler: &Handler,
) {
    for call in crate::ast_walk::calls(items) {
        let ExprKind::Call { args, .. } = &call.kind else {
            continue;
        };
        let Some(definition) = checked.method_calls.get(&call.id) else {
            continue;
        };
        let def = defs.get(*definition);
        if def.name.as_ref() != "open_scope" {
            continue;
        }
        let in_std_fs = sm
            .try_file(def.span.src)
            .is_some_and(|file| file.name().starts_with("<stdlib:std.fs>"));
        if !in_std_fs {
            continue;
        }
        let Some(first) = args.first() else {
            continue;
        };
        let ExprKind::Literal(Literal::Str(name)) = &first.kind else {
            continue;
        };
        if scopes.iter().any(|scope| scope == name) {
            continue;
        }
        handler.emit(
            Diagnostic::error(
                "E4441",
                format!(
                    "the scope `{name}` is not declared by this program's target (Phase 44 section 26)"
                ),
            )
            .with_primary(first.span, "no `scope_path` of that name")
            .with_note(Diagnostic::note(
                "declare it in `build.tn` with `target.scope_path(name, relative)`; `project` is the package root",
            )),
        );
    }
}
