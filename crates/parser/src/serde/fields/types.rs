//! Instantiate only field types. The generated implementation is still
//! resolved and checked normally, including generic and const constraints.
use super::*;

pub(super) type Names = HashMap<Symbol, String>;

// Qualify names in the declaring file before substituting arguments from
// the caller. The two files may use different aliases for the same import.
pub(super) fn names(path: &[Symbol], items: &[Item]) -> Names {
    let mut names = Names::new();
    if path.is_empty() {
        return names;
    }
    let dotted = |parts: &[Symbol]| {
        parts
            .iter()
            .map(Symbol::as_ref)
            .collect::<Vec<_>>()
            .join(".")
    };
    for item in items {
        match unwrapped(item) {
            Item::Import(i) => {
                if let Some(local) = i.alias.as_ref().or_else(|| i.path.last()) {
                    names.insert(local.clone(), dotted(&i.path));
                }
            }
            Item::Fn(d) => {
                names.insert(d.name.clone(), format!("{}.{}", dotted(path), d.name));
            }
            Item::Struct(d) => {
                names.insert(d.name.clone(), format!("{}.{}", dotted(path), d.name));
            }
            Item::Enum(d) => {
                names.insert(d.name.clone(), format!("{}.{}", dotted(path), d.name));
            }
            _ => {}
        }
    }
    names
}

pub(super) fn instantiate(
    source: &SourceMap,
    caller: &SourceMap,
    decl: &StructDecl,
    ty: &TypeRef,
    mut names: Names,
) -> Result<Option<(SourceMap, StructDecl)>, Diagnostic> {
    if decl.generics.is_empty() && names.is_empty() {
        return Ok(None);
    }
    let TypeRefKind::Path { segments } = &ty.kind else {
        unreachable!()
    };
    let args = &segments.last().unwrap().args;
    for (param, arg) in decl.generics.iter().zip(args) {
        names.insert(param.name.clone(), spelling(caller, arg).to_owned());
    }
    let mut text = String::from("struct __Types {");
    for (i, f) in decl.fields.iter().enumerate() {
        let mut replacements = Vec::new();
        references(&f.ty, &names, &mut replacements);
        let mut t = spelling(source, &f.ty).to_owned();
        for (span, actual) in replacements.into_iter().rev() {
            let base = f.ty.span.lo.to_usize();
            t.replace_range(span.lo.to_usize() - base..span.hi.to_usize() - base, actual);
        }
        writeln!(text, "f{i}: {t},").unwrap();
    }
    text.push('}');
    // Reparse as a unit so the normal layer/codec logic sees the substituted
    // AST (including an actual argument that is itself an array or option).
    let mut sm = SourceMap::new();
    let id = sm.add("<flatten types>", text);
    let parsed = parse(&sm, id);
    let mut body = decl.clone();
    if let [Item::Struct(types)] = parsed.ast.items.as_slice() {
        if parsed.errors.is_empty() && types.fields.len() == body.fields.len() {
            for (field, t) in body.fields.iter_mut().zip(&types.fields) {
                field.ty = t.ty.clone();
                qualify_predicates(&mut field.attributes, &names);
            }
            return Ok(Some((sm, body)));
        }
    }
    Err(invalid(decl.span, "cannot instantiate flattened fields"))
}

// A predicate belongs to the declaring module, even when a function with
// the same short name exists in the caller. Preserve qualified suffixes.
fn qualify_predicates(attrs: &mut [Attribute], names: &Names) {
    for attr in attrs.iter_mut().filter(|a| a.path.as_ref() == "serde") {
        for arg in &mut attr.args {
            let AttributeArg::Named { name, value } = arg else {
                continue;
            };
            if name.as_ref() != "skip_serializing_if" && !name.ends_with("_with") {
                continue;
            }
            let path: &str = match &*value {
                ConstValue::Symbol(s) => s.as_ref(),
                ConstValue::Str(s) => s.as_str(),
                _ => continue,
            };
            let head = path.split('.').next().unwrap_or_default();
            if let Some(full) = names.get(&sym(head)) {
                *value = ConstValue::Str(format!("{full}{}", &path[head.len()..]));
            }
        }
    }
}

fn references<'a>(ty: &TypeRef, names: &'a Names, out: &mut Vec<(Span, &'a str)>) {
    match &ty.kind {
        TypeRefKind::Path { segments } => {
            if let Some(s) = segments.first() {
                if let Some(actual) = names.get(&s.name) {
                    out.push((s.span, actual));
                }
            }
            for arg in segments.iter().flat_map(|s| &s.args) {
                references(arg, names, out);
            }
        }
        TypeRefKind::Array { elem, len } => {
            references(elem, names, out);
            if let Some(actual) = len.name.as_ref().and_then(|n| names.get(n)) {
                out.push((len.span, actual));
            }
        }
        TypeRefKind::Optional(elem)
        | TypeRefKind::Slice(elem)
        | TypeRefKind::Access { ty: elem, .. }
        | TypeRefKind::PackExpansion(elem) => references(elem, names, out),
        TypeRefKind::Tuple(parts) => {
            for t in parts {
                references(t, names, out);
            }
        }
        TypeRefKind::Func { params, ret, .. } => {
            for t in params {
                references(t, names, out);
            }
            references(ret, names, out);
        }
        TypeRefKind::Const(_) | TypeRefKind::Error => {}
    }
}
