//! Per-module type-result reuse (Phase 56 rev 70).
//!
//! The compilation-level type cache (rev 63) is exact: any source change misses
//! and the whole crate is checked again. This module supplies the two
//! fingerprints the incremental path needs:
//!
//! - [`declaration_hash`] hashes a module's text with its function and method
//!   bodies blanked. A body-only edit leaves it unchanged; a signature, field,
//!   type, import or `const` edit changes it. A free function whose body
//!   declares a nested item is hashed whole, because nested declarations reach
//!   the crate tables.
//! - [`definition_sequence`] hashes the resolved definition order. It catches
//!   a nested item that was added or removed (the body was blanked) and any
//!   other reordering that would move `DefId`s.
//!
//! `meta function` bodies stay in the hash: their result can decide a
//! declaration type (an array length, a `static if`), so a body edit there is a
//! declaration change.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use ast::{Block, ClassMember, Item, MethodDecl, Stmt, StmtKind};
use resolve::DefTable;
use span::SourceId;

/// A declaration fingerprint of one module. `text` is the module's effective
/// text (the overlay when present); `source` selects which body spans belong to
/// it.
pub(crate) fn declaration_hash(krate: &ast::Crate, source: SourceId, text: &str) -> u64 {
    let mut ranges = Vec::new();
    collect_item_bodies(&krate.items, source, &mut ranges);
    ranges.sort_unstable();

    let bytes = text.as_bytes();
    let mut hasher = DefaultHasher::new();
    let mut cursor = 0usize;
    for (lo, hi) in ranges {
        let lo = (lo as usize).min(bytes.len());
        let hi = (hi as usize).min(bytes.len());
        if lo >= hi || lo < cursor {
            continue;
        }
        hasher.write(&bytes[cursor..lo]);
        // One marker stands for every blanked body, so a body that grows or
        // shrinks does not move the hash.
        hasher.write(b"\x00body\x00");
        cursor = hi;
    }
    hasher.write(&bytes[cursor..]);
    hasher.finish()
}

/// A fingerprint of the resolved definition order: the `DefId` a declaration
/// receives depends on it, so a cached body may only be replayed when it
/// matches.
pub(crate) fn definition_sequence(defs: &DefTable) -> u64 {
    let mut hasher = DefaultHasher::new();
    defs.len().hash(&mut hasher);
    for def in defs.iter() {
        format!("{:?}", def.kind).hash(&mut hasher);
        def.name.hash(&mut hasher);
        def.parent.hash(&mut hasher);
        def.index.hash(&mut hasher);
    }
    hasher.finish()
}

fn collect_item_bodies(items: &[Item], source: SourceId, out: &mut Vec<(u32, u32)>) {
    for item in items {
        match item {
            Item::Fn(decl) => {
                // A `meta function` body is declaration input, and a body that
                // declares a nested item contributes to the crate tables; both
                // stay in the hash. A plain body is checked output only.
                if !decl.is_meta && !block_has_nested_item(&decl.body) {
                    push_body(out, decl.body.span, source);
                }
            }
            Item::Struct(decl) => collect_methods(&decl.methods, source, out),
            Item::Extend(decl) => collect_methods(&decl.methods, source, out),
            Item::Implements(decl) => collect_methods(&decl.methods, source, out),
            Item::Interface(decl) => collect_methods(&decl.methods, source, out),
            Item::Class(decl) => {
                for member in &decl.members {
                    if let ClassMember::Method(method) = member {
                        collect_method(method, source, out);
                    }
                }
            }
            Item::Export(decl) => {
                collect_item_bodies(std::slice::from_ref(decl.item.as_ref()), source, out)
            }
            Item::Internal(decl) => {
                collect_item_bodies(std::slice::from_ref(decl.item.as_ref()), source, out)
            }
            Item::ItemWhen(decl) => {
                for (_, items, _) in &decl.arms {
                    collect_item_bodies(items, source, out);
                }
                if let Some((items, _)) = &decl.else_items {
                    collect_item_bodies(items, source, out);
                }
            }
            Item::ForType(decl) => collect_item_bodies(&decl.body, source, out),
            Item::BuildGenerator(decl) => collect_item_bodies(&decl.body, source, out),
            _ => {}
        }
    }
}

fn collect_methods(methods: &[MethodDecl], source: SourceId, out: &mut Vec<(u32, u32)>) {
    for method in methods {
        collect_method(method, source, out);
    }
}

fn collect_method(method: &MethodDecl, source: SourceId, out: &mut Vec<(u32, u32)>) {
    if let Some(body) = &method.body {
        // A method body normally contributes no declarations, but keep a body
        // that declares a nested item in the fingerprint (conservative: the
        // nested declaration must not hide from the hash).
        if !block_has_nested_item(body) {
            push_body(out, body.span, source);
        }
    }
}

fn push_body(out: &mut Vec<(u32, u32)>, span: span::Span, source: SourceId) {
    if span.src == source && span.lo < span.hi {
        out.push((span.lo.0, span.hi.0));
    }
}

/// Mirrors the checker's nested-item scan (`Checker::collect_nested_types`):
/// only items reachable through `if`/`while`/`for` blocks become crate
/// declarations.
fn block_has_nested_item(block: &Block) -> bool {
    block.stmts.iter().any(stmt_has_nested_item)
}

fn stmt_has_nested_item(stmt: &Stmt) -> bool {
    match &stmt.kind {
        StmtKind::Item(_) => true,
        StmtKind::If { then, els, .. } | StmtKind::IfLet { then, els, .. } => {
            block_has_nested_item(then) || els.as_deref().is_some_and(stmt_has_nested_item)
        }
        StmtKind::While { body, .. }
        | StmtKind::WhileLet { body, .. }
        | StmtKind::For { body, .. } => block_has_nested_item(body),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use span::SourceMap;

    fn hash_of(text: &str) -> u64 {
        let mut sm = SourceMap::new();
        let (src, _) = sm.intern("t.tn", text);
        let parsed = parser::parse(&sm, src);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        declaration_hash(&parsed.ast, src, sm.file(src).text())
    }

    #[test]
    fn a_body_only_edit_keeps_the_declaration_hash() {
        let first = "function f(): i32 { return 1; }\n";
        let second = "function f(): i32 {\n    let x = 1;\n    return x + 1;\n}\n";
        assert_eq!(hash_of(first), hash_of(second));
    }

    #[test]
    fn a_method_body_edit_keeps_the_declaration_hash() {
        let first = "struct S { n: i32 }\nextension S { function get(read self): i32 { return self.n; } }\n";
        let second = "struct S { n: i32 }\nextension S { function get(read self): i32 {\n    let n = self.n;\n    return n;\n} }\n";
        assert_eq!(hash_of(first), hash_of(second));
    }

    #[test]
    fn a_signature_or_field_edit_changes_the_declaration_hash() {
        let base = "function f(x: i32): i32 { return x; }\n";
        assert_ne!(
            hash_of(base),
            hash_of("function f(x: i64): i32 { return x; }\n")
        );
        assert_ne!(
            hash_of("struct S { n: i32 }\n"),
            hash_of("struct S { n: i64 }\n")
        );
    }

    #[test]
    fn a_meta_function_body_is_part_of_the_declaration() {
        let first = "meta function f(): i32 { return 1; }\n";
        let second = "meta function f(): i32 { return 2; }\n";
        assert_ne!(hash_of(first), hash_of(second));
    }

    #[test]
    fn a_nested_item_in_a_function_body_is_part_of_the_declaration() {
        let first = "function f(): void { function inner(): i32 { return 1; } }\n";
        let second = "function f(): void { function inner(): i32 { return 2; } }\n";
        assert_ne!(hash_of(first), hash_of(second));
    }
}
