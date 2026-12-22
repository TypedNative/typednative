//! Deterministic text dump of the resolved program (A02-08).
//!
//! The resolution map is the artifact every later stage stands on — typing, HIR, MIR
//! and codegen all consume its `DefId`s — yet it had no observable surface, so a change
//! in *what a name resolves to* was visible only through downstream effects.
//! `--emit-resolution` prints this dump: the modules with their imports and owned
//! exports, then the shape of the definition table. Everything is sorted, so the text
//! is a stable snapshot.

use crate::{DefTable, ImportBinding, Resolution};
use span::SourceMap;

/// The textual name of a definition kind (the dump's vocabulary).
fn kind_name(kind: crate::DefKind) -> &'static str {
    match kind {
        crate::DefKind::Struct => "struct",
        crate::DefKind::Enum => "enum",
        crate::DefKind::Variant => "variant",
        crate::DefKind::Class => "class",
        crate::DefKind::Distinct => "distinct",
        crate::DefKind::Fn => "fn",
        crate::DefKind::Method => "method",
        crate::DefKind::Extension => "extension",
        crate::DefKind::Interface => "interface",
        crate::DefKind::OverloadGroup => "overload",
        crate::DefKind::Param => "param",
        crate::DefKind::Local => "local",
        crate::DefKind::Static => "static",
        crate::DefKind::Field => "field",
        crate::DefKind::GenericParam => "generic-param",
        crate::DefKind::BuiltinType => "builtin-type",
        crate::DefKind::BuiltinFn => "builtin-fn",
        crate::DefKind::BuiltinVariant => "builtin-variant",
        crate::DefKind::Predicate => "predicate",
        crate::DefKind::Const => "const",
        crate::DefKind::Global => "global",
        crate::DefKind::BuildInput => "build-input",
    }
}

/// One module row: path, source file, declared imports and owned exports.
pub struct ModuleRow<'a> {
    pub path: String,
    pub source: span::SourceId,
    pub imports: &'a [ImportBinding],
    pub exports: &'a crate::modules::ExportMap,
}

/// Renders the resolution map: one block per module (sorted by path), then the
/// definition table summary.
pub fn resolution(
    sm: &SourceMap,
    defs: &DefTable,
    res: &Resolution,
    modules: &[ModuleRow<'_>],
) -> String {
    let mut rows: Vec<&ModuleRow<'_>> = modules.iter().collect();
    rows.sort_by(|a, b| a.path.cmp(&b.path));

    let mut out = String::new();
    for row in rows {
        let file = sm
            .try_file(row.source)
            .map(|file| file.name().to_string())
            .unwrap_or_else(|| format!("<source {}>", row.source.0));
        out.push_str(&format!("module {} ({file})\n", row.path));

        let mut imports: Vec<&ImportBinding> = row.imports.iter().collect();
        imports.sort_by(|a, b| a.local_name.as_ref().cmp(b.local_name.as_ref()));
        for import in imports {
            let path = import
                .path
                .iter()
                .map(|segment| segment.as_ref())
                .collect::<Vec<_>>()
                .join(".");
            out.push_str(&format!("  import {} = {}\n", import.local_name, path));
        }

        for (name, def) in row.exports.iter() {
            out.push_str(&format!(
                "  export {} = {} #{}\n",
                name,
                kind_name(defs.get(def).kind),
                def.0
            ));
        }
        out.push('\n');
    }

    let mut counts: std::collections::BTreeMap<&'static str, usize> =
        std::collections::BTreeMap::new();
    for def in defs.iter() {
        *counts.entry(kind_name(def.kind)).or_insert(0) += 1;
    }
    out.push_str(&format!("defs {}\n", defs.len()));
    for (kind, count) in counts {
        out.push_str(&format!("  {kind} {count}\n"));
    }
    out.push_str(&format!("exported {}\n", res.exported.len()));
    out
}
