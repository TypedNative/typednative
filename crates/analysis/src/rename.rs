//! Rename planning for the editor (LSP F3, Phase 56 Section 5.8).
//!
//! The plan is derived from the resolved definitions and the use index; there is
//! no textual search. A declaration rename edits the declaration, its exact
//! unaliased uses and the import path segments that name it; an explicit import
//! alias and its uses stay untouched. An alias rename edits the alias and the
//! uses bound through it. Every edit must be in the root package and in a real
//! source file, and the request is all-or-nothing.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::path::PathBuf;

use ast::{ClassMember, Item, MethodDecl, StmtKind};
use resolve::{DefId, DefKind, ImportBinding, UseKind};
use span::{BytePos, SourceId, Span};
use symbol::Symbol;

use crate::frontend::{Frontend, FrontendData};

/// One replacement in one source file. `text` is the replacement: the new name
/// for an identifier edit, or the whole duplicated declaration for the split of
/// a shared implementer (Phase 56 rev 18).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenameEdit {
    pub span: Span,
    pub text: String,
}

/// A rename plan, grouped by file in path order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenamePlan {
    pub files: Vec<RenameFile>,
}

/// The edits of one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenameFile {
    pub path: PathBuf,
    pub edits: Vec<RenameEdit>,
}

/// The identifier a `prepareRename` request reports (Phase 56 Section 5.8.7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenameTarget {
    /// The exact identifier span at the requested position.
    pub span: Span,
    /// The identifier's current source text.
    pub name: String,
}

/// The target and the spans a rename edits.
struct RenameSelection {
    target: RenameTarget,
    edits: Vec<Span>,
}

/// Why a rename was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenameRefusal {
    /// The position does not name a declaration or an import alias.
    NoDefinition,
    /// The declaration category is outside F3.
    Unsupported(String),
    /// The new name is not a valid identifier or is reserved.
    InvalidName(String),
    /// The declaration or an edit is outside the root package.
    OutsideRootPackage,
    /// The declaration or an edit has no real source file.
    NoSource,
    /// A use has no exact identifier span.
    Inexact,
}

impl fmt::Display for RenameRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RenameRefusal::NoDefinition => {
                formatter.write_str("no renameable declaration at this position")
            }
            RenameRefusal::Unsupported(kind) => {
                write!(formatter, "rename of {kind} is not supported in F3")
            }
            RenameRefusal::InvalidName(reason) => write!(formatter, "invalid new name: {reason}"),
            RenameRefusal::OutsideRootPackage => formatter
                .write_str("the rename would edit a declaration or file outside the root package"),
            RenameRefusal::NoSource => {
                formatter.write_str("the rename would edit a generated or synthetic source")
            }
            RenameRefusal::Inexact => {
                formatter.write_str("a use has no exact identifier span; the edit is refused")
            }
        }
    }
}

impl Frontend {
    /// Plans a rename at `byte` (F3, Phase 56 Section 5.8). The plan is
    /// all-or-nothing; nothing is edited.
    pub fn rename_plan(
        &self,
        src: SourceId,
        byte: u32,
        new_name: &str,
    ) -> Result<RenamePlan, RenameRefusal> {
        self.rename_data(src)?;
        validate_name(new_name)?;
        if self.options.rename_split_shared_implementers {
            if let Some(split) = self.split_selection(src, byte)? {
                return self.split_plan(split, new_name);
            }
        }
        let selection = self.rename_selection(src, byte)?;
        build_plan(
            self,
            selection
                .edits
                .into_iter()
                .map(|span| (span, new_name.to_string()))
                .collect(),
        )
    }

    /// The renameable identifier at `byte` without a new name (Phase 56
    /// Section 5.8.7). `rename_plan` uses the same selection, so prepare
    /// accepts exactly the positions a rename accepts.
    pub fn prepare_rename(&self, src: SourceId, byte: u32) -> Result<RenameTarget, RenameRefusal> {
        self.rename_data(src)?;
        if self.options.rename_split_shared_implementers {
            // A shared implementer is ambiguous under the split policy; the
            // contract must be selected instead (rev 18).
            let _ = self.split_selection(src, byte)?;
        }
        Ok(self.rename_selection(src, byte)?.target)
    }

    /// The data and the source both exist; the shared precondition of the two
    /// queries. `rename_plan` validates the new name before resolving the
    /// target, the order it has always used.
    fn rename_data(&self, src: SourceId) -> Result<&FrontendData, RenameRefusal> {
        let data = self.data.as_ref().ok_or(RenameRefusal::NoDefinition)?;
        if self.sources.try_file(src).is_none() {
            return Err(RenameRefusal::NoDefinition);
        }
        if self.source_is_read_only(src) {
            return Err(RenameRefusal::NoSource);
        }
        Ok(data)
    }

    fn rename_selection(&self, src: SourceId, byte: u32) -> Result<RenameSelection, RenameRefusal> {
        let data = self.data.as_ref().ok_or(RenameRefusal::NoDefinition)?;
        let edits = if let Some(binding) = alias_at(data, src, byte) {
            alias_spans(self, data, binding)?
        } else if let Some(spans) = type_alias_spans(self, data, src, byte) {
            spans?
        } else {
            definition_spans(self, data, src, byte)?
        };
        let target = identifier_at(self, src, byte).ok_or(RenameRefusal::NoDefinition)?;
        Ok(RenameSelection { target, edits })
    }
}

/// The interfaces a split renames together: the selected interface and every
/// same-name interface related to it in the component (a super- or
/// sub-interface). An unrelated same-name interface is left for the duplicated
/// implementer (Phase 56 rev 18).
struct SplitSelection {
    interfaces: BTreeSet<DefId>,
    name: Symbol,
}

impl Frontend {
    /// The split policy's view of the target: `None` when the ordinary
    /// component rename applies (one interface, a related hierarchy, a plain
    /// method), `Some` when unrelated same-name interfaces must be separated,
    /// and an error when the selection itself is ambiguous (a shared
    /// implementer method).
    fn split_selection(
        &self,
        src: SourceId,
        byte: u32,
    ) -> Result<Option<SplitSelection>, RenameRefusal> {
        let Some(data) = self.data.as_ref() else {
            return Ok(None);
        };
        let Some(def) = rename_def_at(self, data, src, byte) else {
            return Ok(None);
        };
        let Some(entry) = data.defs.try_get(def) else {
            return Ok(None);
        };
        if entry.kind != DefKind::Method {
            return Ok(None);
        }
        let tables = &data.check.tables;
        let Some(parent) = entry.parent else {
            return Ok(None);
        };
        if !tables.interfaces.contains_key(&parent) {
            let filled = filled_interfaces(data, def, &entry.name);
            if filled.len() > 1 {
                return Err(RenameRefusal::Unsupported(
                    "a shared implementer method (select an interface contract to split it)"
                        .to_string(),
                ));
            }
            return Ok(None);
        }
        let component = slot_interfaces(data, def);
        let interfaces: BTreeSet<DefId> = component
            .iter()
            .copied()
            .filter(|interface| related_interfaces(tables, *interface, parent))
            .collect();
        if interfaces.len() == component.len() {
            return Ok(None);
        }
        Ok(Some(SplitSelection {
            interfaces,
            name: entry.name.clone(),
        }))
    }

    /// The edits of a split: the selected side's contracts/defaults and
    /// implementers are renamed; a method that also fills an unrelated
    /// interface is duplicated (the original keeps the old name for the other
    /// side, the copy takes the new name for the selected side).
    fn split_plan(
        &self,
        split: SplitSelection,
        new_name: &str,
    ) -> Result<RenamePlan, RenameRefusal> {
        let data = self.data.as_ref().ok_or(RenameRefusal::NoDefinition)?;
        let tables = &data.check.tables;
        let mut edits: Vec<(Span, String)> = Vec::new();
        for interface in &split.interfaces {
            let Some(info) = tables.interfaces.get(interface) else {
                continue;
            };
            for method in &info.methods {
                if method.name != split.name {
                    continue;
                }
                for span in declaration_spans(self, data, method.def)? {
                    edits.push((span, new_name.to_string()));
                }
            }
        }
        for ty in tables.impls.keys() {
            if tables.interfaces.contains_key(ty) {
                continue;
            }
            let implements_side = split
                .interfaces
                .iter()
                .any(|interface| ty::implements_interface(tables, *ty, *interface));
            if !implements_side {
                continue;
            }
            let Some(method) = tables.methods.get(&(*ty, split.name.clone())).copied() else {
                continue;
            };
            let filled = filled_interfaces(data, method, &split.name);
            let shared = filled
                .iter()
                .any(|interface| !split.interfaces.contains(interface));
            if shared {
                edits.push(duplicate_method(self, data, method, new_name)?);
            } else {
                for span in declaration_spans(self, data, method)? {
                    edits.push((span, new_name.to_string()));
                }
            }
        }
        build_plan(self, edits)
    }
}

/// The declaration a rename targets at `byte`. `Frontend::def_at` reports the
/// innermost definition; a required interface method's synthetic `Self` generic
/// parameter shares the method's name span and is allocated first, so the
/// method declaration is preferred when both cover the position.
fn rename_def_at(
    frontend: &Frontend,
    data: &FrontendData,
    src: SourceId,
    byte: u32,
) -> Option<DefId> {
    let def = frontend.def_at(src, byte)?;
    let entry = data.defs.try_get(def)?;
    if entry.kind == DefKind::GenericParam && entry.name.as_ref() == "Self" {
        let span = entry.name_span;
        if let Some(method) = data
            .defs
            .iter()
            .find(|candidate| candidate.kind == DefKind::Method && candidate.name_span == span)
        {
            return Some(method.id);
        }
    }
    Some(def)
}

/// The spans a declaration rename edits (Sections 5.8.1-5.8.6), or the reason
/// the target is refused. The declaration category, the entry point, an
/// external ABI, the root package and every use are checked here.
fn definition_spans(
    frontend: &Frontend,
    data: &FrontendData,
    src: SourceId,
    byte: u32,
) -> Result<Vec<Span>, RenameRefusal> {
    let def = match rename_def_at(frontend, data, src, byte) {
        Some(def) => def,
        // The last path segment of a named import names the imported
        // declaration (Section 5.8.3).
        None => match import_path_def(data, src, byte) {
            Some(def) => def,
            None => return Err(RenameRefusal::NoDefinition),
        },
    };
    let entry = data.defs.try_get(def).ok_or(RenameRefusal::NoDefinition)?;
    category_allowed(entry.kind)?;
    if entry.kind == DefKind::Method {
        // Rename follows the whole interface/virtual slot: every declaration
        // that fills it is edited together (Section 5.8.3).
        let mut spans = Vec::new();
        for member in slot_members(data, def) {
            spans.extend(declaration_spans(frontend, data, member)?);
        }
        Ok(spans)
    } else {
        declaration_spans(frontend, data, def)
    }
}

/// The spans one declaration rename edits (Sections 5.8.1-5.8.6): the
/// declaration name, its exact unaliased uses and the import path segments
/// that name it. The entry point, an external ABI, the root package and every
/// use are checked here.
fn declaration_spans(
    frontend: &Frontend,
    data: &FrontendData,
    def: DefId,
) -> Result<Vec<Span>, RenameRefusal> {
    let entry = data.defs.try_get(def).ok_or(RenameRefusal::NoDefinition)?;
    category_allowed(entry.kind)?;
    if is_entry_main(data, entry.name_span) {
        return Err(RenameRefusal::Unsupported("the entry `main`".to_string()));
    }
    if abi_sensitive(data, def) {
        return Err(RenameRefusal::Unsupported(
            "an external-ABI name (`extern(…)`, `@repr(C)`, `@repr(public)` or `@symbol`)"
                .to_string(),
        ));
    }
    if !declaration_in_root_package(frontend, data, def) {
        return Err(RenameRefusal::OutsideRootPackage);
    }

    let old_name = entry.name.clone();
    let mut spans: Vec<Span> = vec![entry.name_span];
    for site in frontend.references(def) {
        if site.kind == UseKind::OverloadCall {
            if !site.exact {
                return Err(RenameRefusal::Inexact);
            }
            // The call spells the group name. Replacing it with the member
            // name is valid only in the member's own source, where the member
            // is in scope; in another module the group may be exported while
            // the member is private, so the call stays reference-only.
            if site.span.src == entry.name_span.src {
                spans.push(site.span);
            }
            continue;
        }
        if !site.exact {
            return Err(RenameRefusal::Inexact);
        }
        if site.via_alias {
            // An explicit alias is an independent local name.
            continue;
        }
        // A use span must spell the declaration it names; anything else is
        // an inexact record, never a source of an edit.
        if !span_text_is(frontend, site.span, &old_name) {
            return Err(RenameRefusal::Inexact);
        }
        spans.push(site.span);
    }
    if entry.kind == DefKind::Fn {
        // An `overload` group names its members by identifier, not by a use
        // site the resolver indexes.
        spans.extend(overload_member_spans(data, def, &old_name));
    }
    for binding in &data.resolution.imports {
        let target = data
            .resolution
            .import_targets
            .get(&(binding.span.src, binding.local_name.clone()));
        if target == Some(&def) {
            if let Some(span) = binding.path_spans.last() {
                spans.push(*span);
            }
        }
    }
    for span in &spans {
        if !span_in_root_package(frontend, data, *span) {
            return Err(RenameRefusal::OutsideRootPackage);
        }
    }
    Ok(spans)
}

/// The member-list spans naming `def` in an `overload` declaration whose group
/// resolves to it. Group membership is recorded by `DefId`, not by a use site,
/// so the AST supplies the exact member identifier spans.
fn overload_member_spans(data: &FrontendData, def: DefId, name: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    for item in &data.flat_ast.items {
        let ast::Item::Overload(decl) = item else {
            continue;
        };
        let Some(group) = data.resolution.def_of(decl.id) else {
            continue;
        };
        let is_member = data
            .resolution
            .overload_groups
            .get(&group)
            .is_some_and(|members| members.contains(&def));
        if !is_member {
            continue;
        }
        for (member, span) in &decl.members {
            if member.as_ref() == name {
                spans.push(*span);
            }
        }
    }
    spans
}

/// The explicit alias whose identifier or qualified use covers `byte` in `src`.
fn alias_at(data: &FrontendData, src: SourceId, byte: u32) -> Option<&ImportBinding> {
    data.resolution
        .imports
        .iter()
        .find(|binding| {
            binding.span.src == src
                && binding
                    .alias_span
                    .is_some_and(|span| span.lo.0 <= byte && byte < span.hi.0)
        })
        .or_else(|| {
            let alias =
                data.resolution
                    .module_alias_uses
                    .iter()
                    .find_map(|((source, alias), spans)| {
                        (*source == src
                            && spans
                                .iter()
                                .any(|span| span.lo.0 <= byte && byte < span.hi.0))
                        .then_some(alias)
                    })?;
            data.resolution
                .imports
                .iter()
                .find(|binding| binding.span.src == src && &binding.local_name == alias)
        })
}

/// The definition named by the last path segment of a named import at `byte`.
fn import_path_def(data: &FrontendData, src: SourceId, byte: u32) -> Option<DefId> {
    let binding = data.resolution.imports.iter().find(|binding| {
        binding.span.src == src
            && binding
                .path_spans
                .last()
                .is_some_and(|span| !span.is_empty() && span.lo.0 <= byte && byte < span.hi.0)
    })?;
    data.resolution
        .import_targets
        .get(&(binding.span.src, binding.local_name.clone()))
        .copied()
}

/// The spans a `type` alias rename edits, or `None` when the position names
/// neither an alias declaration nor an alias use. Aliases are module-local and
/// have no `DefId`, so the declaration is found in the AST and each use is a
/// `Resolution::type_alias_uses` entry whose preserved span spells the name.
fn type_alias_spans(
    frontend: &Frontend,
    data: &FrontendData,
    src: SourceId,
    byte: u32,
) -> Option<Result<Vec<Span>, RenameRefusal>> {
    let mut aliases = Vec::new();
    collect_type_aliases(&data.flat_ast.items, src, &mut aliases);
    let alias = aliases
        .iter()
        .copied()
        .find(|alias| covers(alias.name_span, byte))
        .or_else(|| {
            data.resolution
                .type_alias_uses
                .values()
                .find(|target| target.span.src == src && covers(target.span, byte))
                .and_then(|target| {
                    let text = span_text(frontend, target.span)?;
                    aliases
                        .iter()
                        .find(|alias| alias.name.as_ref() == text)
                        .copied()
                })
        })?;
    let name = alias.name.as_ref();
    let mut spans = vec![alias.name_span];
    for target in data.resolution.type_alias_uses.values() {
        if target.span.src == src && span_text_is(frontend, target.span, name) {
            spans.push(target.span);
        }
    }
    for span in &spans {
        if !span_in_root_package(frontend, data, *span) {
            return Some(Err(RenameRefusal::OutsideRootPackage));
        }
    }
    Some(Ok(spans))
}

/// Every `type` alias declared in `src`, including one contributed by an
/// item-level `when` or `for type` block.
fn collect_type_aliases<'a>(
    items: &'a [ast::Item],
    src: SourceId,
    out: &mut Vec<&'a ast::TypeAliasDecl>,
) {
    for item in items {
        match item {
            ast::Item::TypeAlias(decl) if decl.name_span.src == src => out.push(decl),
            ast::Item::Export(decl) => {
                collect_type_aliases(std::slice::from_ref(decl.item.as_ref()), src, out)
            }
            ast::Item::Internal(decl) => {
                collect_type_aliases(std::slice::from_ref(decl.item.as_ref()), src, out)
            }
            ast::Item::ItemWhen(decl) => {
                for (_, items, _) in &decl.arms {
                    collect_type_aliases(items, src, out);
                }
                if let Some((items, _)) = &decl.else_items {
                    collect_type_aliases(items, src, out);
                }
            }
            ast::Item::ForType(decl) => collect_type_aliases(&decl.body, src, out),
            _ => {}
        }
    }
}

fn covers(span: Span, byte: u32) -> bool {
    !span.is_empty() && span.lo.0 <= byte && byte < span.hi.0
}

fn span_text(frontend: &Frontend, span: Span) -> Option<&str> {
    let file = frontend.sources.try_file(span.src)?;
    Some(text_at(file.text(), span))
}

/// The spans an import-alias rename edits (Section 5.8.4), or the reason the
/// alias is refused.
fn alias_spans(
    frontend: &Frontend,
    data: &FrontendData,
    binding: &ImportBinding,
) -> Result<Vec<Span>, RenameRefusal> {
    let Some(old_name) = binding.alias.clone() else {
        return Err(RenameRefusal::Unsupported(
            "an import without an explicit alias".to_string(),
        ));
    };
    let Some(target) = data
        .resolution
        .import_targets
        .get(&(binding.span.src, binding.local_name.clone()))
        .copied()
    else {
        // A module alias has no declaration target; its qualified uses are the
        // first segment of `m.Name` (Phase 56 rev 36).
        let uses = data
            .resolution
            .module_alias_uses
            .get(&(binding.span.src, binding.local_name.clone()))
            .cloned()
            .unwrap_or_default();
        let Some(alias_span) = binding.alias_span else {
            return Err(RenameRefusal::NoSource);
        };
        let mut spans = vec![alias_span];
        for span in uses {
            if !span_text_is(frontend, span, &old_name) {
                return Err(RenameRefusal::Inexact);
            }
            spans.push(span);
        }
        for span in &spans {
            if !span_in_root_package(frontend, data, *span) {
                return Err(RenameRefusal::OutsideRootPackage);
            }
        }
        return Ok(spans);
    };
    if !span_in_root_package(frontend, data, binding.span) {
        return Err(RenameRefusal::OutsideRootPackage);
    }
    let Some(alias_span) = binding.alias_span else {
        return Err(RenameRefusal::NoSource);
    };
    let mut spans = vec![alias_span];
    for site in frontend.references(target) {
        // Uses of another binding, including the declaration and its unaliased
        // uses, are untouched (Section 5.8.4).
        if site.span.src != binding.span.src || !site.via_alias {
            continue;
        }
        if !site.exact || !span_text_is(frontend, site.span, &old_name) {
            return Err(RenameRefusal::Inexact);
        }
        spans.push(site.span);
    }
    for span in &spans {
        if !span_in_root_package(frontend, data, *span) {
            return Err(RenameRefusal::OutsideRootPackage);
        }
    }
    Ok(spans)
}

/// The interface set of the slot component (rev 18's split view). It mirrors
/// `slot_members` but records only the interfaces; a virtual slot does not
/// contribute, because the split policy covers plain interface methods.
fn slot_interfaces(data: &FrontendData, selected: DefId) -> BTreeSet<DefId> {
    let tables = &data.check.tables;
    let mut interfaces = BTreeSet::new();
    let mut methods = BTreeSet::new();
    let mut queue = VecDeque::from([selected]);
    while let Some(method) = queue.pop_front() {
        if !methods.insert(method) {
            continue;
        }
        let Some(entry) = data.defs.try_get(method) else {
            continue;
        };
        let Some(owner) = entry.parent else {
            continue;
        };
        let name = entry.name.clone();
        if tables.interfaces.contains_key(&owner) {
            add_interface_slot(data, owner, &name, &mut interfaces, &mut queue);
            continue;
        }
        for interface in implemented_interfaces(data, owner) {
            if interface_declares(tables, interface, &name) {
                add_interface_slot(data, interface, &name, &mut interfaces, &mut queue);
            }
        }
    }
    interfaces
}

/// The interfaces a method declaration fills: the interfaces its owner names in
/// an `implements` clause (walking class bases) whose closure declares the name.
fn filled_interfaces(data: &FrontendData, method: DefId, name: &Symbol) -> Vec<DefId> {
    let Some(entry) = data.defs.try_get(method) else {
        return Vec::new();
    };
    let Some(owner) = entry.parent else {
        return Vec::new();
    };
    implemented_interfaces(data, owner)
        .into_iter()
        .filter(|interface| interface_declares(&data.check.tables, *interface, name))
        .collect()
}

/// True when one interface is the other or one is in the other's
/// super-interface closure.
fn related_interfaces(tables: &ty::TypeTables, left: DefId, right: DefId) -> bool {
    left == right
        || ty::interface_closure(tables, left).contains(&right)
        || ty::interface_closure(tables, right).contains(&left)
}

/// The whole-declaration edit that duplicates a shared implementer: the
/// original text is kept and a copy with the new method name follows it. A
/// virtual method or a recursive method (an exact use inside its own
/// declaration) is refused, because the copy would need a different vtable slot
/// or would keep calling the old name.
fn duplicate_method(
    frontend: &Frontend,
    data: &FrontendData,
    method: DefId,
    new_name: &str,
) -> Result<(Span, String), RenameRefusal> {
    if data.check.tables.virtual_defs.contains(&method) {
        return Err(RenameRefusal::Unsupported(
            "a virtual shared implementer (the split supports plain interface methods)".to_string(),
        ));
    }
    let entry = data
        .defs
        .try_get(method)
        .ok_or(RenameRefusal::NoDefinition)?;
    let span = method_decl_span(data, method).ok_or(RenameRefusal::NoSource)?;
    if frontend
        .references(method)
        .iter()
        .any(|site| site.exact && span.lo.0 <= site.span.lo.0 && site.span.hi.0 <= span.hi.0)
    {
        return Err(RenameRefusal::Unsupported(
            "a recursive shared implementer (the copy would keep calling the old name)".to_string(),
        ));
    }
    let Some(file) = frontend.sources.try_file(span.src) else {
        return Err(RenameRefusal::NoSource);
    };
    let source = text_at(file.text(), span);
    let lo = entry.name_span.lo.0.saturating_sub(span.lo.0) as usize;
    let hi = entry.name_span.hi.0.saturating_sub(span.lo.0) as usize;
    if lo >= hi || hi > source.len() {
        return Err(RenameRefusal::NoSource);
    }
    let copy = format!("{}{}{}", &source[..lo], new_name, &source[hi..]);
    Ok((span, format!("{source}\n\n{copy}")))
}

/// The AST declaration span of a method (a `Def::span` for a method is its
/// name span). Methods live in struct/class/interface/extension/implements
/// declarations, including a declaration nested in a function body.
fn method_decl_span(data: &FrontendData, method: DefId) -> Option<Span> {
    let mut found = None;
    for item in &data.flat_ast.items {
        find_method_decl(item, data, method, &mut found);
        if found.is_some() {
            break;
        }
    }
    found
}

fn find_method_decl(item: &Item, data: &FrontendData, method: DefId, out: &mut Option<Span>) {
    let mut check = |candidate: &MethodDecl| {
        if out.is_none() && data.resolution.def_of(candidate.id) == Some(method) {
            *out = Some(candidate.span);
        }
    };
    match item {
        Item::Export(decl) => find_method_decl(&decl.item, data, method, out),
        Item::Internal(decl) => find_method_decl(&decl.item, data, method, out),
        Item::ItemWhen(decl) => {
            for (_, items, _) in &decl.arms {
                for item in items {
                    find_method_decl(item, data, method, out);
                }
            }
            if let Some((items, _)) = &decl.else_items {
                for item in items {
                    find_method_decl(item, data, method, out);
                }
            }
        }
        Item::ForType(decl) => {
            for item in &decl.body {
                find_method_decl(item, data, method, out);
            }
        }
        Item::Struct(decl) => decl.methods.iter().for_each(&mut check),
        Item::Class(decl) => {
            for member in &decl.members {
                if let ClassMember::Method(method) = member {
                    check(method);
                }
            }
        }
        Item::Interface(decl) => decl.methods.iter().for_each(&mut check),
        Item::Extend(decl) => decl.methods.iter().for_each(&mut check),
        Item::Implements(decl) => decl.methods.iter().for_each(&mut check),
        Item::Fn(decl) => find_methods_in_block(&decl.body, data, method, out),
        Item::TypePredicate(_)
        | Item::TypeAlias(_)
        | Item::Distinct(_)
        | Item::Enum(_)
        | Item::Overload(_)
        | Item::Const(_)
        | Item::Global(_)
        | Item::BuildInput(_)
        | Item::BuildGenerator(_)
        | Item::Import(_)
        | Item::CImport(_) => {}
    }
}

fn find_methods_in_block(
    block: &ast::Block,
    data: &FrontendData,
    method: DefId,
    out: &mut Option<Span>,
) {
    for stmt in &block.stmts {
        find_methods_in_stmt(stmt, data, method, out);
    }
}

fn find_methods_in_stmt(
    stmt: &ast::Stmt,
    data: &FrontendData,
    method: DefId,
    out: &mut Option<Span>,
) {
    if let StmtKind::Item(item) = &stmt.kind {
        find_method_decl(item, data, method, out);
    }
    for child in ast::visit::walk_stmt(stmt) {
        find_methods_in_stmt(child, data, method, out);
    }
}

/// Every method declaration that fills the selected method's interface/virtual
/// slot, including the selected one. A plain method is alone. The component is
/// the transitive closure of: the interface contracts/defaults with this name
/// (the interface and its super-interfaces), every type method that implements
/// one of those interfaces, every interface that such a method fills (one
/// method can fill several same-name interfaces), and every virtual/override
/// method in the same class vtable slot.
pub(crate) fn slot_members(data: &FrontendData, selected: DefId) -> Vec<DefId> {
    let tables = &data.check.tables;
    let mut methods = BTreeSet::new();
    let mut interfaces = BTreeSet::new();
    let mut queue = VecDeque::from([selected]);
    while let Some(method) = queue.pop_front() {
        if !methods.insert(method) {
            continue;
        }
        let Some(entry) = data.defs.try_get(method) else {
            continue;
        };
        let Some(owner) = entry.parent else {
            continue;
        };
        let name = entry.name.clone();
        if tables.interfaces.contains_key(&owner) {
            add_interface_slot(data, owner, &name, &mut interfaces, &mut queue);
            continue;
        }
        for interface in implemented_interfaces(data, owner) {
            if interface_declares(tables, interface, &name) {
                add_interface_slot(data, interface, &name, &mut interfaces, &mut queue);
            }
        }
        if tables.virtual_defs.contains(&method) {
            for member in virtual_slot_members(data, owner, &name) {
                queue.push_back(member);
            }
        }
    }
    methods.insert(selected);
    methods.into_iter().collect()
}

/// Adds `interface` and its super-interfaces to the component: their same-name
/// contract/default methods and every implementing type's same-name method.
fn add_interface_slot(
    data: &FrontendData,
    interface: DefId,
    name: &Symbol,
    seen: &mut BTreeSet<DefId>,
    queue: &mut VecDeque<DefId>,
) {
    let tables = &data.check.tables;
    for candidate in ty::interface_closure(tables, interface) {
        if !seen.insert(candidate) {
            continue;
        }
        let Some(info) = tables.interfaces.get(&candidate) else {
            continue;
        };
        for method in &info.methods {
            if method.name == *name {
                queue.push_back(method.def);
            }
        }
        for ty in tables.impls.keys() {
            if !ty::implements_interface(tables, *ty, candidate) {
                continue;
            }
            if let Some(method) = tables.methods.get(&(*ty, name.clone())) {
                queue.push_back(*method);
            }
        }
    }
}

/// The interfaces a type names in an `implements` clause, walking class bases.
fn implemented_interfaces(data: &FrontendData, owner: DefId) -> Vec<DefId> {
    let tables = &data.check.tables;
    let mut interfaces = Vec::new();
    let mut current = Some(owner);
    for _ in 0..=64 {
        let Some(ty) = current else {
            break;
        };
        if let Some(list) = tables.impls.get(&ty) {
            interfaces.extend(list.iter().map(|(interface, _)| *interface));
        }
        current = tables.class_base.get(&ty).copied();
    }
    interfaces
}

fn interface_declares(tables: &ty::TypeTables, interface: DefId, name: &Symbol) -> bool {
    ty::interface_closure(tables, interface)
        .into_iter()
        .filter_map(|candidate| tables.interfaces.get(&candidate))
        .any(|info| info.methods.iter().any(|method| method.name == *name))
}

/// The method declarations that fill the vtable slot `name` in `owner`'s class
/// hierarchy: the base virtual, every override and the inheriting entries.
fn virtual_slot_members(data: &FrontendData, owner: DefId, name: &Symbol) -> Vec<DefId> {
    let tables = &data.check.tables;
    let Some(slot) = tables.vtable_slot.get(&(owner, name.clone())).copied() else {
        return Vec::new();
    };
    let mut root = owner;
    for _ in 0..=64 {
        let Some(base) = tables.class_base.get(&root).copied() else {
            break;
        };
        root = base;
    }
    tables
        .vtable_size
        .keys()
        .filter(|class| ty::is_subclass(tables, **class, root))
        .filter_map(|class| tables.vtable_entries.get(&(*class, slot)).copied())
        .collect()
}

fn category_allowed(kind: DefKind) -> Result<(), RenameRefusal> {
    match kind {
        DefKind::Local
        | DefKind::Param
        | DefKind::Static
        | DefKind::GenericParam
        | DefKind::Field
        | DefKind::Struct
        | DefKind::Enum
        | DefKind::Class
        | DefKind::Interface
        | DefKind::Distinct
        | DefKind::Variant
        | DefKind::Fn
        | DefKind::Const
        | DefKind::Global
        | DefKind::Method
        | DefKind::OverloadGroup => Ok(()),
        DefKind::Extension => Err(RenameRefusal::Unsupported("an extension block".to_string())),
        DefKind::Predicate => Err(RenameRefusal::Unsupported("a type predicate".to_string())),
        DefKind::BuildInput => Err(RenameRefusal::Unsupported("a build input".to_string())),
        DefKind::BuiltinType | DefKind::BuiltinFn | DefKind::BuiltinVariant => {
            Err(RenameRefusal::Unsupported("a builtin".to_string()))
        }
    }
}

fn validate_name(name: &str) -> Result<(), RenameRefusal> {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Err(RenameRefusal::InvalidName("the name is empty".to_string()));
    };
    if !(first == '_' || first.is_ascii_alphabetic()) {
        return Err(RenameRefusal::InvalidName(format!(
            "`{name}` does not start with an ASCII letter or `_`"
        )));
    }
    if !chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric()) {
        return Err(RenameRefusal::InvalidName(format!(
            "`{name}` contains a character that is not allowed in an identifier"
        )));
    }
    let contextual = matches!(name, "of" | "build" | "read" | "write");
    if !contextual && lexer::Keyword::from_spelling(name).is_some() {
        return Err(RenameRefusal::InvalidName(format!(
            "`{name}` is a reserved word"
        )));
    }
    Ok(())
}

/// The real source path, or `None` for a synthetic, standard-library or
/// generated source.
fn source_path(frontend: &Frontend, src: SourceId) -> Option<PathBuf> {
    if frontend.source_is_read_only(src) {
        return None;
    }
    Some(PathBuf::from(frontend.sources.try_file(src)?.name()))
}

fn span_in_root_package(frontend: &Frontend, data: &FrontendData, span: Span) -> bool {
    // Phase 56 rev 18: the editor opt-in accepts a dependency package's real
    // source files. A synthetic/generated source is still refused later by
    // `build_plan` (it has no path to edit).
    if frontend.options.rename_outside_root_package {
        return true;
    }
    let Some(path) = source_path(frontend, span.src) else {
        return false;
    };
    data.package_graph.package_for_path(&path) == Some(data.package_graph.root())
}

fn declaration_in_root_package(frontend: &Frontend, data: &FrontendData, def: DefId) -> bool {
    if frontend.options.rename_outside_root_package {
        return true;
    }
    let Some(entry) = data.defs.try_get(def) else {
        return false;
    };
    if !span_in_root_package(frontend, data, entry.span) {
        return false;
    }
    if data.package_graph.is_synthetic() {
        return true;
    }
    let root = &data
        .package_graph
        .get(data.package_graph.root())
        .metadata
        .name;
    data.resolution
        .def_package
        .get(&def)
        .is_none_or(|package| package.as_str() == root.as_ref())
}

/// The root module's entry `main`: the first `main` function of the flat crate
/// (the same rule the front end applies).
fn is_entry_main(data: &FrontendData, name_span: Span) -> bool {
    data.flat_ast.items.iter().find_map(|item| match item {
        ast::Item::Fn(decl) if decl.name.as_ref() == "main" => Some(decl.name_span),
        _ => None,
    }) == Some(name_span)
}

fn item_attributes(item: &ast::Item) -> Option<&[ast::Attribute]> {
    match item {
        ast::Item::Struct(decl) => Some(&decl.attributes),
        ast::Item::Enum(decl) => Some(&decl.attributes),
        ast::Item::Class(decl) => Some(&decl.attributes),
        ast::Item::Fn(decl) => Some(&decl.attributes),
        ast::Item::Distinct(decl) => Some(&decl.attributes),
        ast::Item::Const(decl) => Some(&decl.attributes),
        ast::Item::Global(decl) => Some(&decl.attributes),
        _ => None,
    }
}

fn is_abi_attribute(attr: &ast::Attribute) -> bool {
    if attr.path.as_ref() == "symbol" {
        return true;
    }
    if attr.path.as_ref() != "repr" {
        return false;
    }
    attr.args.iter().any(|arg| {
        matches!(
            arg,
            ast::AttributeArg::Positional(ast::ConstValue::Symbol(value))
                if value.as_ref() == "C" || value.as_ref() == "public"
        )
    })
}

/// True when the declaration's name is part of an external ABI: a function or
/// global with `extern(...)`, a declaration with `@symbol` or `@repr(C/public)`,
/// a field of such a record, or a variant of such an enum (Section 5.8.1).
fn abi_sensitive(data: &FrontendData, def: DefId) -> bool {
    let Some(entry) = data.defs.try_get(def) else {
        return false;
    };
    if declaration_has_abi(data, entry.name_span) {
        return true;
    }
    if matches!(entry.kind, DefKind::Field | DefKind::Variant) {
        if let Some(parent) = entry.parent {
            if let Some(parent_entry) = data.defs.try_get(parent) {
                return declaration_has_abi(data, parent_entry.name_span);
            }
        }
    }
    false
}

fn declaration_has_abi(data: &FrontendData, name_span: Span) -> bool {
    data.flat_ast.items.iter().any(|item| {
        let declares = match item {
            ast::Item::Struct(decl) => decl.name_span,
            ast::Item::Enum(decl) => decl.name_span,
            ast::Item::Class(decl) => decl.name_span,
            ast::Item::Fn(decl) => decl.name_span,
            ast::Item::Interface(decl) => decl.name_span,
            ast::Item::Distinct(decl) => decl.name_span,
            ast::Item::Const(decl) => decl.name_span,
            ast::Item::Global(decl) => decl.name_span,
            ast::Item::Overload(decl) => decl.name_span,
            _ => return false,
        };
        if declares != name_span {
            return false;
        }
        match item {
            ast::Item::Fn(decl) => {
                decl.extern_abi.is_some() || decl.attributes.iter().any(is_abi_attribute)
            }
            ast::Item::Global(decl) => {
                decl.extern_abi.is_some() || decl.attributes.iter().any(is_abi_attribute)
            }
            _ => item_attributes(item).is_some_and(|attrs| attrs.iter().any(is_abi_attribute)),
        }
    })
}

fn is_identifier_byte(byte: u8) -> bool {
    byte == b'_' || byte.is_ascii_alphanumeric()
}

/// The identifier token containing `byte`, or `None` when `byte` is not inside
/// one (Phase 56 Section 5.8.7). The caller has already resolved a target at
/// `byte`, so the token is the declaration name, a use or a path segment.
fn identifier_at(frontend: &Frontend, src: SourceId, byte: u32) -> Option<RenameTarget> {
    let file = frontend.sources.try_file(src)?;
    let text = file.text();
    let bytes = text.as_bytes();
    let position = byte as usize;
    if position >= bytes.len() || !is_identifier_byte(bytes[position]) {
        return None;
    }
    let mut lo = position;
    while lo > 0 && is_identifier_byte(bytes[lo - 1]) {
        lo -= 1;
    }
    let mut hi = position + 1;
    while hi < bytes.len() && is_identifier_byte(bytes[hi]) {
        hi += 1;
    }
    Some(RenameTarget {
        span: Span::new(src, BytePos(lo as u32), BytePos(hi as u32)),
        name: text[lo..hi].to_string(),
    })
}

fn text_at(source: &str, span: Span) -> &str {
    let lo = span.lo.to_usize().min(source.len());
    let hi = span.hi.to_usize().min(source.len());
    if lo > hi {
        return "";
    }
    &source[lo..hi]
}

fn span_text_is(frontend: &Frontend, span: Span, expected: &str) -> bool {
    let Some(file) = frontend.sources.try_file(span.src) else {
        return false;
    };
    text_at(file.text(), span) == expected
}

fn build_plan(frontend: &Frontend, raw: Vec<(Span, String)>) -> Result<RenamePlan, RenameRefusal> {
    let mut by_source: BTreeMap<SourceId, Vec<(Span, String)>> = BTreeMap::new();
    for (span, text) in raw {
        if span.is_empty() || frontend.sources.try_file(span.src).is_none() {
            return Err(RenameRefusal::NoSource);
        }
        by_source.entry(span.src).or_default().push((span, text));
    }
    let mut files = Vec::with_capacity(by_source.len());
    for (src, mut edits) in by_source {
        let path = source_path(frontend, src).ok_or(RenameRefusal::NoSource)?;
        edits.sort_by_key(|(span, _)| (span.lo.0, span.hi.0));
        edits.dedup_by_key(|(span, _)| (span.lo.0, span.hi.0));
        files.push(RenameFile {
            path,
            edits: edits
                .into_iter()
                .map(|(span, text)| RenameEdit { span, text })
                .collect(),
        });
    }
    files.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(RenamePlan { files })
}
