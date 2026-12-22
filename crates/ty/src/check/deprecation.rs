//! Deprecation markers (`@deprecated`, Phase 32 rev 12) and the warning their
//! uses produce (W3202). Phase 56 rev 64 maps that warning to the LSP's
//! `DiagnosticTag.Deprecated`.
//!
//! The marker is recorded on declarations that introduce a named entity: a
//! free function or method, a struct/class/enum/distinct type, an enum variant,
//! a struct/class field, a `const`, or a top-level `let` global. It does not
//! change identity, layout, codegen or the declaration's usability; only the
//! use sites warn. A local `let` cannot be deprecated (E3210).

use super::*;

impl<'a> Checker<'a> {
    /// Records every declaration marked `@deprecated` and validates the shape of
    /// the marker (**E3210** for a repeated marker or a non-string argument).
    /// Runs before any body is checked, so a use anywhere in the crate can be
    /// matched against the map.
    pub(crate) fn collect_deprecations(&mut self, krate: &Crate) {
        for item in &krate.items {
            self.collect_item_deprecations(item);
        }
    }

    fn collect_item_deprecations(&mut self, item: &Item) {
        match item {
            Item::Struct(decl) => {
                self.note_deprecated(decl.id, &decl.attributes);
                for field in &decl.fields {
                    self.note_deprecated(field.id, &field.attributes);
                }
                for method in &decl.methods {
                    self.note_deprecated(method.id, &method.attributes);
                }
            }
            Item::Class(decl) => {
                self.note_deprecated(decl.id, &decl.attributes);
                for member in &decl.members {
                    match member {
                        ClassMember::Field(field) => {
                            self.note_deprecated(field.id, &field.attributes)
                        }
                        ClassMember::Method(method) => {
                            self.note_deprecated(method.id, &method.attributes)
                        }
                    }
                }
            }
            Item::Enum(decl) => {
                self.note_deprecated(decl.id, &decl.attributes);
                for variant in &decl.variants {
                    self.note_deprecated(variant.id, &variant.attributes);
                }
            }
            Item::Distinct(decl) => self.note_deprecated(decl.id, &decl.attributes),
            Item::Fn(decl) => self.note_deprecated(decl.id, &decl.attributes),
            Item::Const(decl) => self.note_deprecated(decl.id, &decl.attributes),
            Item::Global(decl) => self.note_deprecated(decl.id, &decl.attributes),
            Item::Extend(decl) => {
                for method in &decl.methods {
                    self.note_deprecated(method.id, &method.attributes);
                }
            }
            Item::Implements(decl) => {
                for method in &decl.methods {
                    self.note_deprecated(method.id, &method.attributes);
                }
            }
            Item::Interface(decl) => {
                for method in &decl.methods {
                    self.note_deprecated(method.id, &method.attributes);
                }
            }
            _ => {}
        }
    }

    /// Records one declaration, if it carries a valid `@deprecated` marker.
    /// A malformed or repeated marker is E3210 at the attribute.
    fn note_deprecated(&mut self, node: NodeId, attrs: &[Attribute]) {
        let mut message: Option<Option<String>> = None;
        for attr in attrs
            .iter()
            .filter(|attr| attr.path.as_ref() == "deprecated")
        {
            let parsed = match attr.args.as_slice() {
                [] => Some(None),
                [AttributeArg::Positional(ConstValue::Str(text))] => Some(Some(text.clone())),
                _ => {
                    self.errors.push(
                        Diagnostic::error(
                            "E3210",
                            "`@deprecated` takes no arguments or a single string message",
                        )
                        .with_primary(attr.span, "malformed deprecation message"),
                    );
                    None
                }
            };
            if message.is_some() {
                self.errors.push(
                    Diagnostic::error("E3210", "`@deprecated` is repeated on this declaration")
                        .with_primary(attr.span, "repeated attribute"),
                );
            } else if let Some(value) = parsed {
                message = Some(value);
            }
        }
        if let Some(message) = message {
            if let Some(def) = self.res.def_of(node) {
                self.deprecated.insert(def, message);
            }
        }
    }

    /// Emits **W3202** at every recorded use of a deprecated declaration. The
    /// declaration's own name is not a use, and several records of one span
    /// collapse to one warning.
    pub(crate) fn emit_deprecation_warnings(&mut self) {
        if self.deprecated.is_empty() {
            return;
        }
        let mut seen: HashSet<(DefId, Span)> = HashSet::new();
        let mut warnings: Vec<(Span, Diagnostic)> = Vec::new();
        for index in 0..self.res.uses.len() {
            let site = self.res.uses[index];
            if let Some(warning) = self.deprecation_warning(site, &mut seen) {
                warnings.push(warning);
            }
        }
        for index in 0..self.field_accesses.len() {
            let site = self.field_accesses[index];
            if let Some(warning) = self.deprecation_warning(site, &mut seen) {
                warnings.push(warning);
            }
        }
        // A group call spells the group's name but the checker selected one
        // member; a deprecated member reached that way still warns.
        let mut overloads: Vec<(NodeId, DefId, Span)> = self
            .overload_calls
            .iter()
            .filter_map(|(&node, &def)| {
                self.overload_call_spans
                    .get(&node)
                    .map(|&span| (node, def, span))
            })
            .collect();
        overloads.sort_by_key(|(node, _, span)| (span.src.0, span.lo.0, span.hi.0, node.0));
        for (node, def, span) in overloads {
            let site = resolve::UseSite {
                def,
                node,
                span,
                exact: true,
                kind: resolve::UseKind::OverloadCall,
                via_alias: false,
            };
            if let Some(warning) = self.deprecation_warning(site, &mut seen) {
                warnings.push(warning);
            }
        }
        // Report in source order, regardless of which index recorded the use.
        warnings.sort_by_key(|(span, _)| (span.src.0, span.lo.0, span.hi.0));
        self.errors
            .extend(warnings.into_iter().map(|(_, diagnostic)| diagnostic));
    }

    fn deprecation_warning(
        &self,
        site: resolve::UseSite,
        seen: &mut HashSet<(DefId, Span)>,
    ) -> Option<(Span, Diagnostic)> {
        let message = self.deprecated.get(&site.def)?.clone();
        let definition = self.defs.get(site.def);
        if site.span == definition.name_span || !seen.insert((site.def, site.span)) {
            return None;
        }
        let kind = deprecated_kind(definition.kind);
        let mut diagnostic = Diagnostic::warning(
            "W3202",
            format!("use of deprecated {kind} `{}`", definition.name),
        )
        .with_primary(site.span, "deprecated");
        if let Some(message) = message {
            if !message.is_empty() {
                diagnostic = diagnostic.with_note(Diagnostic::note(message));
            }
        }
        Some((site.span, diagnostic))
    }
}

fn deprecated_kind(kind: DefKind) -> &'static str {
    match kind {
        DefKind::Fn | DefKind::Method => "function",
        DefKind::Struct
        | DefKind::Class
        | DefKind::Enum
        | DefKind::Distinct
        | DefKind::Interface => "type",
        DefKind::Variant => "variant",
        DefKind::Field => "field",
        DefKind::Const => "constant",
        DefKind::Global => "global",
        _ => "declaration",
    }
}
