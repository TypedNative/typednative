//! Public declarations shared by IDE queries and the offline manual generator.
//! Parse each requested embedded module once. Never execute build actions.
use crate::CompletionKind as Kind;
use ast::{ClassMember, Item, MethodDecl};
use resolve::stdlib::{canonical_module, source_by_name, MODULES};
use span::{SourceFile, SourceMap, Span};
use std::collections::BTreeMap;
use std::sync::OnceLock;

pub struct Entry {
    pub name: String,
    pub kind: Kind,
    pub signature: String,
    pub documentation: Option<String>,
    pub members: Vec<Entry>,
    offset: u32,
}

impl Entry {
    pub fn description(&self) -> String {
        match &self.documentation {
            Some(doc) => format!("{}\n\n{doc}", self.signature),
            None => self.signature.clone(),
        }
    }
}

#[derive(Default)]
pub struct Module {
    pub exports: BTreeMap<String, Entry>,
    pub(crate) groups: BTreeMap<String, String>,
    offsets: BTreeMap<u32, (String, Option<usize>)>,
}

impl Module {
    fn insert(&mut self, entry: Entry) {
        self.offsets
            .insert(entry.offset, (entry.name.clone(), None));
        for (i, member) in entry.members.iter().enumerate() {
            self.offsets
                .insert(member.offset, (entry.name.clone(), Some(i)));
        }
        self.exports.insert(entry.name.clone(), entry);
    }

    pub(crate) fn at(&self, offset: u32) -> Option<&Entry> {
        let (name, member) = self.offsets.get(&offset)?;
        let entry = self.exports.get(name)?;
        match member {
            Some(i) => entry.members.get(*i),
            None => Some(entry),
        }
    }
}

pub fn module(name: &str) -> Option<&'static Module> {
    static INDEX: OnceLock<BTreeMap<&str, OnceLock<Module>>> = OnceLock::new();
    let name = canonical_module(name);
    let slot = INDEX
        .get_or_init(|| MODULES.iter().map(|&m| (m, OnceLock::new())).collect())
        .get(name)?;
    Some(slot.get_or_init(|| parse(name, source_by_name(name).expect("registered module"))))
}

pub(crate) fn description(module_name: &str, name: &str) -> Option<String> {
    Some(module(module_name)?.exports.get(name)?.description())
}

fn parse(name: &str, text: &str) -> Module {
    let mut sources = SourceMap::new();
    let src = sources.add(format!("<stdlib:{name}>"), text.to_owned());
    let parsed = parser::parse_with(
        &sources,
        src,
        parser::ParseFeatures {
            partial_moves: true,
        },
    );
    assert!(
        parsed.errors.is_empty(),
        "cannot index {name}: {:?}",
        parsed.errors.first()
    );
    let mut result = Module::default();
    collect(&mut result, sources.file(src), &parsed.ast.items);
    if name == "std.math" {
        for &builtin in resolve::prelude::MATH_EXPORTS {
            result.exports.entry(builtin.into()).or_insert_with(|| {
                let info = crate::members::BUILTINS.iter().find(|b| b.name == builtin);
                Entry {
                    name: builtin.into(),
                    kind: Kind::Function,
                    signature: info
                        .map(|b| {
                            b.signature
                                .replacen("function(", &format!("function {builtin}("), 1)
                        })
                        .unwrap_or_else(|| format!("{builtin} (compiler intrinsic)")),
                    documentation: info.map(|b| b.documentation.into()),
                    members: vec![],
                    offset: u32::MAX,
                }
            });
        }
    }
    result
}

fn entry(file: &SourceFile, span: Span, name: Span, kind: Kind) -> Entry {
    let text = &file.text()[span.lo.0 as usize..span.hi.0 as usize];
    let signature = match kind {
        Kind::Struct | Kind::Class | Kind::Enum | Kind::Interface | Kind::Module => {
            text.split_once('{').map_or(text, |(head, _)| head)
        }
        _ => text,
    };
    Entry {
        name: file.text()[name.lo.0 as usize..name.hi.0 as usize].into(),
        kind,
        signature: signature.trim().trim_end_matches([';', ',']).to_owned(),
        documentation: crate::query::comment_above(file, name),
        members: Vec::new(),
        offset: name.lo.0,
    }
}

fn method(file: &SourceFile, decl: &MethodDecl) -> Entry {
    let mut span = decl.span;
    if let Some(body) = &decl.body {
        span.hi = body.span.lo;
    }
    entry(file, span, decl.name_span, Kind::Method)
}

fn collect(api: &mut Module, file: &SourceFile, items: &[Item]) {
    for item in items {
        let decl = match item {
            Item::Export(export) => &*export.item,
            Item::Import(import) if import.exported => {
                if let Some(&name) = import.segment_spans.last() {
                    api.insert(entry(file, import.span, name, Kind::Type));
                }
                continue;
            }
            Item::ItemWhen(when) => {
                for (_, branch, _) in &when.arms {
                    collect(api, file, branch);
                }
                if let Some((branch, _)) = &when.else_items {
                    collect(api, file, branch);
                }
                continue;
            }
            Item::ForType(loop_) => {
                collect(api, file, &loop_.body);
                continue;
            }
            _ => continue,
        };
        let mut span = item.span();
        let (name, kind) = match decl {
            Item::Fn(d) => {
                if d.body.span.lo > d.name_span.lo && d.body.span.lo < span.hi {
                    span.hi = d.body.span.lo;
                }
                (d.name_span, Kind::Function)
            }
            Item::Overload(d) => {
                for (member, _) in &d.members {
                    api.groups.insert(member.to_string(), d.name.to_string());
                }
                (d.name_span, Kind::Function)
            }
            Item::Struct(d) => (d.name_span, Kind::Struct),
            Item::Enum(d) => (d.name_span, Kind::Enum),
            Item::Class(d) => (d.name_span, Kind::Class),
            Item::Interface(d) => (d.name_span, Kind::Interface),
            Item::Extend(d) if d.name.is_some() => (d.name_span, Kind::Module),
            Item::Const(d) => (d.name_span, Kind::Constant),
            Item::Global(d) => (d.name_span, Kind::Variable),
            Item::TypeAlias(d) => (d.name_span, Kind::TypeAlias),
            Item::Distinct(d) => (d.name_span, Kind::Type),
            Item::TypePredicate(d) => (d.name_span, Kind::Type),
            _ => continue,
        };
        let mut public = entry(file, span, name, kind);
        let members = &mut public.members;
        match decl {
            Item::Struct(d) => {
                members.extend(
                    d.fields
                        .iter()
                        .map(|f| entry(file, f.span, f.name_span, Kind::Field)),
                );
                members.extend(d.methods.iter().map(|m| method(file, m)));
            }
            Item::Class(d) => members.extend(d.members.iter().map(|m| match m {
                ClassMember::Field(f) => entry(file, f.span, f.name_span, Kind::Field),
                ClassMember::Method(m) => method(file, m),
            })),
            Item::Enum(d) => members.extend(
                d.variants
                    .iter()
                    .map(|v| entry(file, v.span, v.name_span, Kind::EnumMember)),
            ),
            Item::Interface(d) => members.extend(d.methods.iter().map(|m| method(file, m))),
            Item::Extend(d) => members.extend(d.methods.iter().map(|m| method(file, m))),
            _ => {}
        }
        api.insert(public);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exported_surface_preserves_source_and_omits_implementation() {
        let m = parse(
            "std.fixture",
            r#"
internal function hidden(): void {}
function helper(): void {}
// User documentation.
@trusted_access
export struct Widget {
    value: i32,
    // Increments the stored count.
    function bump(write self): void { self.value = self.value + 1; }
}
export enum State { Empty, Value(i32) }
export function make(
    count: i32
): Widget { return Widget(count); }
"#,
        );
        assert_eq!(m.exports.len(), 3);
        let widget = &m.exports["Widget"];
        assert_eq!(widget.documentation.as_deref(), Some("User documentation."));
        assert_eq!(widget.members[0].signature, "value: i32");
        assert_eq!(
            widget.members[1].signature,
            "function bump(write self): void"
        );
        assert_eq!(
            widget.members[1].documentation.as_deref(),
            Some("Increments the stored count.")
        );
        assert_eq!(m.exports["State"].members[1].signature, "Value(i32)");
        assert!(m.exports["make"].signature.ends_with("): Widget"));
    }

    #[test]
    fn catalog_covers_resolver_and_generated_modules() {
        for &name in MODULES {
            let catalog = module(name).unwrap();
            for entry in catalog.exports.values() {
                assert!(!entry.signature.is_empty(), "{name}");
                for method in &entry.members {
                    assert!(!method.signature.is_empty(), "{name}.{}", entry.name);
                }
            }
        }
        assert!(std::ptr::eq(
            module("std.http").unwrap(),
            module("std.net.http").unwrap()
        ));
        assert!(module("std.archive").unwrap().exports.len() > 1);
        assert!(module("std.crypto").unwrap().exports.len() > 1);
        let math = module("std.math").unwrap();
        assert!(math.exports["lerp"].signature.contains("overload"));
        assert!(math.exports["abs"].documentation.is_some());
        assert!(module("std.unknown").is_none());
        let access = &module("alloc.array").unwrap().exports["ArrayAccess"];
        let push = access.members.iter().find(|e| e.name == "push").unwrap();
        assert!(!push.description().contains("mutable cursor"));
    }
}
