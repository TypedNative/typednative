//! Phase 44 §24: the program's global allocator declaration.
//!
//! `@global_allocator` (Phase 32 §5.5) marks one top-level `let` of the root
//! package. This module validates the program-level rules (**E4439**), rejects
//! the collector under the no-GC mode (**E2005**), and returns the declaration
//! the codegen uses for the `DefaultAllocator` facade.

use diag::Handler;
use resolve::{DefId, DefTable, Resolution};
use ty::{StructInstance, TyCtx, TyKind, TypeTables};

/// Validates every `@global_allocator` declaration in the build and returns the
/// one the facade forwards to. `root_package` is the root manifest's name; a
/// synthetic single-file graph has no declared package and its own file is the
/// root by construction.
pub struct Inputs<'a> {
    pub items: &'a [ast::Item],
    pub defs: &'a DefTable,
    pub res: &'a Resolution,
    pub tables: &'a TypeTables,
    pub cx: &'a TyCtx,
    pub instances: &'a [StructInstance],
    pub sm: &'a span::SourceMap,
    pub root_package: &'a str,
    pub no_gc: bool,
}

/// Validates every `@global_allocator` declaration in the build and returns the
/// one the facade forwards to. `inputs.root_package` is the root manifest's
/// name; a synthetic single-file graph has no declared package and its own file
/// is the root by construction.
pub fn validate(inputs: Inputs<'_>, handler: &Handler) -> Option<DefId> {
    let Inputs {
        items,
        defs,
        res,
        tables,
        cx,
        instances,
        sm,
        root_package,
        no_gc,
    } = inputs;
    let mut declarations: Vec<(DefId, &ast::GlobalDecl)> = Vec::new();
    for item in items {
        let ast::Item::Global(decl) = item else {
            continue;
        };
        if !decl
            .attributes
            .iter()
            .any(|a| a.path.as_ref() == "global_allocator")
        {
            continue;
        }
        if let Some(def) = res.def_of(decl.id) {
            declarations.push((def, decl));
        }
    }
    if declarations.is_empty() {
        return None;
    }
    let allocator_iface = stdlib_interface(defs, sm, "ThreadSafeAllocator")?;
    let mut selected = None;
    for (def, decl) in &declarations {
        let attr = decl
            .attributes
            .iter()
            .find(|a| a.path.as_ref() == "global_allocator")
            .expect("the declaration list was filtered by the attribute");
        let package = res
            .def_package
            .get(def)
            .map(String::as_str)
            .unwrap_or(root_package);
        let mut reported = false;
        if decl.extern_abi.is_some() || decl.init.is_none() {
            handler.emit(
                diag::Diagnostic::error(
                    "E4439",
                    "the global allocator must be a program-storage `let` with a foldable initializer",
                )
                .with_primary(attr.span, "this declaration has no folded value")
                .with_note(diag::Diagnostic::note(
                    "declare it as `@global_allocator let NAME: Type = <constant>;` \
                     (Phase 44 §24 item 1)",
                )),
            );
            reported = true;
        }
        if !res.def_package.is_empty() && package != root_package {
            handler.emit(
                diag::Diagnostic::error(
                    "E4439",
                    format!(
                        "a `@global_allocator` must be declared by the root package, not `{package}`"
                    ),
                )
                .with_primary(attr.span, "this declaration is in a dependency")
                .with_note(diag::Diagnostic::note(
                    "move the declaration to the root package, or remove it and let the \
                     mode's default apply (Phase 44 §24)",
                )),
            );
            reported = true;
        }
        if declarations.len() > 1 {
            handler.emit(
                diag::Diagnostic::error("E4439", "a program has exactly one `@global_allocator`")
                    .with_primary(attr.span, "this is an additional declaration")
                    .with_note(diag::Diagnostic::note(
                        "keep one global allocator; a package cannot choose a second one \
                     (Phase 44 §24 item 2)",
                    )),
            );
            reported = true;
        }
        let ty = tables
            .global_tys
            .get(def)
            .copied()
            .unwrap_or_else(|| cx.error_id());
        let resolved = cx.resolve(ty);
        let (implements, type_name) = match cx.kind(resolved) {
            TyKind::Struct(def, _) | TyKind::Class(def, _) => (
                ty::implements_interface(tables, *def, allocator_iface),
                ty::meta::type_name(cx, defs, resolved),
            ),
            _ => (false, ty::meta::type_name(cx, defs, resolved)),
        };
        if !implements {
            handler.emit(
                diag::Diagnostic::error(
                    "E4439",
                    format!(
                        "the global allocator type `{type_name}` does not implement \
                         `ThreadSafeAllocator`"
                    ),
                )
                .with_primary(
                    decl.name_span,
                    "this type cannot be the program's global allocator",
                )
                .with_note(diag::Diagnostic::note(
                    "the allocator is shared across threads; implement \
                     `alloc.allocator.ThreadSafeAllocator` (Phase 44 §24 item 2)",
                )),
            );
            reported = true;
        }
        if ty::needs_drop_of(cx, tables, instances, ty) {
            handler.emit(
                diag::Diagnostic::error(
                    "E4439",
                    format!("the global allocator type `{type_name}` has a destructor"),
                )
                .with_primary(decl.name_span, "program storage must not need drop")
                .with_note(diag::Diagnostic::note(
                    "the global is program storage (Phase 45); use a value with no \
                     destructor (Phase 44 §24 item 1)",
                )),
            );
            reported = true;
        }
        if is_stdlib_named(defs, sm, cx, ty, "DefaultAllocator") {
            handler.emit(
                diag::Diagnostic::error(
                    "E4439",
                    "`DefaultAllocator` cannot be the program's global allocator",
                )
                .with_primary(decl.name_span, "the facade cannot forward to itself")
                .with_note(diag::Diagnostic::note(
                    "name the concrete allocator (`SystemAllocator` or a user type) \
                     (Phase 44 §24 item 2)",
                )),
            );
            reported = true;
        }
        if no_gc && is_stdlib_named(defs, sm, cx, ty, "GcAllocator") {
            handler.emit(
                diag::Diagnostic::error(
                    "E2005",
                    "a `GcAllocator` global allocator is collector-backed",
                )
                .with_primary(
                    decl.name_span,
                    "the no-GC mode has no collector for the program's allocator",
                )
                .with_note(diag::Diagnostic::note(
                    "use `SystemAllocator` or a user allocator (Phase 20 §13 item 5)",
                )),
            );
            reported = true;
        }
        if !reported && selected.is_none() {
            selected = Some(*def);
        }
    }
    selected
}

fn stdlib_interface(defs: &DefTable, sm: &span::SourceMap, name: &str) -> Option<DefId> {
    defs.iter().find_map(|def| {
        if def.kind != resolve::DefKind::Interface || def.name.as_ref() != name {
            return None;
        }
        let file = sm.try_file(def.span.src)?;
        file.name()
            .starts_with("<stdlib:alloc.allocator>")
            .then_some(def.id)
    })
}

fn is_stdlib_named(
    defs: &DefTable,
    sm: &span::SourceMap,
    cx: &TyCtx,
    ty: ty::TyId,
    name: &str,
) -> bool {
    let resolved = cx.resolve(ty);
    let TyKind::Struct(def, _) = cx.kind(resolved) else {
        return false;
    };
    let Some(def) = defs.try_get(*def) else {
        return false;
    };
    def.name.as_ref() == name
        && sm
            .try_file(def.span.src)
            .is_some_and(|file| file.name().starts_with("<stdlib:"))
}
