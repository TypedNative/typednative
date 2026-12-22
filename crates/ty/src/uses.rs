//! A derived index from definitions to their source uses (LSP F0a).
//!
//! Resolution records the identifier-level occurrences it resolves
//! (`Resolution::uses`), the type checker records field accesses and method
//! targets, and this module groups them by `DefId`. The declaration site is not
//! stored here: it is `Def::name_span`. The index is derived data - it changes
//! no language rule and no resolved identity.
//!
//! Categories whose use span is not identifier-exact carry `exact: false`
//! (a user-variant constructor and a struct-literal type name); a consumer must
//! not edit them as if the span covered only the name.

use std::collections::HashMap;

use resolve::{DefId, DefTable, Resolution, UseKind, UseSite};
use span::Span;

use crate::tables::CheckResult;

/// Definitions mapped to the occurrences that name them.
#[derive(Clone, Default, Debug)]
pub struct UseIndex {
    by_def: HashMap<DefId, Vec<UseSite>>,
}

impl UseIndex {
    /// Builds the index from a completed resolution and type check.
    ///
    /// The order is deterministic: resolution uses are in traversal order and
    /// the checker's member accesses follow them. A definition with no recorded
    /// use has no entry.
    pub fn build(res: &Resolution, check: &CheckResult) -> UseIndex {
        let mut by_def: HashMap<DefId, Vec<UseSite>> = HashMap::new();
        for site in &res.uses {
            by_def.entry(site.def).or_default().push(*site);
        }
        for site in &check.field_accesses {
            by_def.entry(site.def).or_default().push(*site);
        }
        // An overload-group call spells the group name but the checker selects
        // one member; record it as a use of that member (Phase 56 rev 51). The
        // span text is the group name, so a consumer that edits it checks the
        // context (`UseKind::OverloadCall`).
        let mut overloads: Vec<_> = check
            .overload_calls
            .iter()
            .filter_map(|(&node, &def)| {
                check
                    .overload_call_spans
                    .get(&node)
                    .map(|&span| (node, def, span))
            })
            .collect();
        overloads.sort_by_key(|(node, _, span)| (span.src.0, span.lo.0, span.hi.0, node.0));
        for (node, def, span) in overloads {
            by_def.entry(def).or_default().push(UseSite {
                def,
                node,
                span,
                exact: true,
                kind: UseKind::OverloadCall,
                via_alias: false,
            });
        }
        // A `for field` body is checked once per field, so the same node can be
        // recorded for different definitions; within one definition a node is
        // still one occurrence. Keep the first record (traversal order).
        for sites in by_def.values_mut() {
            sites
                .sort_by_key(|site| (site.span.src.0, site.span.lo.0, site.span.hi.0, site.node.0));
            let mut seen = std::collections::HashSet::new();
            sites.retain(|site| seen.insert((site.node, site.span.lo.0, site.span.hi.0)));
        }
        UseIndex { by_def }
    }

    /// The recorded uses of `def`, in deterministic order.
    pub fn uses(&self, def: DefId) -> &[UseSite] {
        self.by_def.get(&def).map(Vec::as_slice).unwrap_or(&[])
    }

    /// The uses whose span covers only the identifier, suitable for an edit.
    pub fn exact_uses(&self, def: DefId) -> impl Iterator<Item = &UseSite> {
        self.uses(def).iter().filter(|site| site.exact)
    }

    /// The declaration site of `def`, when the definition table has it.
    ///
    /// A synthesized definition (a prelude builtin) has no source identifier;
    /// its `name_span` equals its (dummy) declaration span, and a consumer that
    /// supports only source declarations must reject it explicitly.
    pub fn declaration(&self, defs: &DefTable, def: DefId) -> Option<Span> {
        defs.try_get(def).map(|definition| definition.name_span)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use span::{SourceId, SourceMap};

    fn analyze(
        text: &str,
    ) -> (
        UseIndex,
        resolve::ResolveResult,
        crate::tables::CheckResult,
        SourceMap,
        SourceId,
    ) {
        let mut sm = SourceMap::new();
        let src = sm.add("t.tn", text);
        let parsed = parser::parse(&sm, src);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let resolved = resolve::resolve(&parsed.ast, src);
        assert!(resolved.errors.is_empty(), "{:?}", resolved.errors);
        let checked = crate::check::check(&parsed.ast, &resolved.defs, &resolved.res);
        assert!(checked.errors.is_empty(), "{:?}", checked.errors);
        let index = UseIndex::build(&resolved.res, &checked);
        (index, resolved, checked, sm, src)
    }

    fn def_of(result: &resolve::ResolveResult, name: &str) -> DefId {
        result
            .defs
            .iter()
            .find(|def| def.name.as_ref() == name)
            .unwrap_or_else(|| panic!("definition `{name}`"))
            .id
    }

    #[test]
    fn locals_types_and_fields_map_to_their_identifier_uses() {
        let text = "struct Point { value: i32 }\n\
                    function read_value(read p: Point): i32 {\n\
                        let total = p.value;\n\
                        return total;\n\
                    }\n";
        let (index, result, _, sm, src) = analyze(text);
        let text_of = |span: Span| &sm.file(src).text()[span.lo.to_usize()..span.hi.to_usize()];

        let p = def_of(&result, "p");
        let p_uses: Vec<&str> = index.exact_uses(p).map(|site| text_of(site.span)).collect();
        assert_eq!(p_uses, ["p"]);

        let total = def_of(&result, "total");
        let total_uses: Vec<&str> = index
            .exact_uses(total)
            .map(|site| text_of(site.span))
            .collect();
        assert_eq!(total_uses, ["total"]);

        let value = def_of(&result, "value");
        let value_uses: Vec<&str> = index
            .exact_uses(value)
            .map(|site| text_of(site.span))
            .collect();
        assert_eq!(value_uses, ["value"]);

        let point = def_of(&result, "Point");
        let point_uses: Vec<&str> = index
            .exact_uses(point)
            .map(|site| text_of(site.span))
            .collect();
        assert_eq!(point_uses, ["Point"]);

        assert_eq!(
            index.declaration(&result.defs, point),
            Some(result.defs.get(point).name_span)
        );
        assert_eq!(text_of(result.defs.get(point).name_span), "Point");
    }

    #[test]
    fn a_method_call_records_the_method_name_span() {
        let text = "struct Counter { n: i32 }\n\
                    extension Counter {\n\
                        function bumped(read self): i32 { return self.n; }\n\
                    }\n\
                    function use_it(read c: Counter): i32 {\n\
                        return c.bumped();\n\
                    }\n";
        let (index, result, _, sm, src) = analyze(text);
        let method = def_of(&result, "bumped");
        let spans: Vec<&str> = index
            .exact_uses(method)
            .map(|site| &sm.file(src).text()[site.span.lo.to_usize()..site.span.hi.to_usize()])
            .collect();
        assert!(spans.contains(&"bumped"), "{spans:?}");
    }

    #[test]
    fn literal_and_pattern_members_are_exact_uses() {
        let text = "struct Point { value: i32 }\n\
                    enum Shape { Circle { radius: i32 }, Empty }\n\
                    enum Tuple { V(i32) }\n\
                    function use_it(): void {\n\
                        let p = Point { value: 1 };\n\
                        let s = Shape.Circle { radius: 2 };\n\
                        let e: Shape = .Empty;\n\
                        let f = Shape.Empty;\n\
                        let t = Tuple.V(1);\n\
                        let tested = s is Shape.Circle;\n\
                        let dotted = s is .Circle;\n\
                        match (s) { .Circle { radius: _ } => {}, .Empty => {} }\n\
                    }\n";
        let (index, result, _, sm, src) = analyze(text);
        let text_of = |span: Span| &sm.file(src).text()[span.lo.to_usize()..span.hi.to_usize()];

        let point = def_of(&result, "Point");
        assert!(index
            .exact_uses(point)
            .any(|site| text_of(site.span) == "Point"));

        let value = def_of(&result, "value");
        assert!(index
            .exact_uses(value)
            .any(|site| text_of(site.span) == "value"));

        let circle = def_of(&result, "Circle");
        let circle_uses: Vec<&str> = index
            .exact_uses(circle)
            .map(|site| text_of(site.span))
            .collect();
        assert!(
            circle_uses.iter().filter(|text| **text == "Circle").count() >= 2,
            "{circle_uses:?}"
        );

        let empty = def_of(&result, "Empty");
        let empty_uses = index
            .exact_uses(empty)
            .filter(|site| text_of(site.span) == "Empty")
            .count();
        assert!(
            empty_uses >= 2,
            "the contextual and fieldless uses: {empty_uses}"
        );

        let tuple_variant = def_of(&result, "V");
        assert!(index
            .exact_uses(tuple_variant)
            .any(|site| text_of(site.span) == "V"));

        assert!(index.uses(point).iter().all(|site| site.exact));
        assert!(index.uses(value).iter().all(|site| site.exact));
        assert!(index.uses(circle).iter().all(|site| site.exact));
        assert!(index.uses(empty).iter().all(|site| site.exact));
    }
}
