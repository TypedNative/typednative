//! Expand annotated structs and enums into ordinary interface implementations. Keep the
//! normal resolver, type checker and drop elaboration on the generated path.
use super::*;
use std::collections::HashSet;
use std::fmt::Write;
mod csv;
mod enums;
mod fields;

pub type SerdeModules<'a> = std::collections::HashMap<Vec<Symbol>, &'a [Item]>;

fn unwrapped(item: &Item) -> &Item {
    match item {
        Item::Export(e) => e.item.as_ref(),
        Item::Internal(e) => e.item.as_ref(),
        other => other,
    }
}

fn import_path<'a>(items: &'a [Item], name: &Symbol) -> Option<&'a [Symbol]> {
    items.iter().find_map(|item| {
        let Item::Import(i) = item else { return None };
        (i.alias.as_ref().or_else(|| i.path.last()) == Some(name)).then_some(i.path.as_slice())
    })
}

/// A cached parse must not bake in the schema of a different file.
pub fn deferred_serde(ast: &Crate) -> bool {
    for item in &ast.items {
        let Item::Struct(d) = unwrapped(item) else {
            continue;
        };
        if !d.attributes.iter().any(|a| a.path.as_ref() == "derive") {
            continue;
        }
        for field in &d.fields {
            let flatten = field.attributes.iter().any(|a| {
                a.path.as_ref() == "serde" && a.args.iter().any(|arg| {
                    matches!(arg, AttributeArg::Positional(ConstValue::Symbol(s)) if s.as_ref()=="flatten")
                })
            });
            if !flatten {
                continue;
            }
            let ty = match &field.ty.kind {
                TypeRefKind::Optional(inner) => inner,
                _ => &field.ty,
            };
            if let TypeRefKind::Path { segments } = &ty.kind {
                if container(&ast.items, ty).is_none()
                    && (segments.len() > 1
                        || segments
                            .first()
                            .is_some_and(|s| import_path(&ast.items, &s.name).is_some()))
                {
                    return true;
                }
            }
        }
    }
    false
}

fn invalid(at: Span, msg: &str) -> Diagnostic {
    Diagnostic::error("E3212", msg.to_owned()).with_primary(at, "invalid serialization attribute")
}

fn module(items: &[Item], name: &str) -> Option<String> {
    items.iter().find_map(|item| {
        let Item::Import(import) = item else {
            return None;
        };
        let [root, leaf] = import.path.as_slice() else {
            return None;
        };
        if root.as_ref() != "std" || leaf.as_ref() != name {
            return None;
        }
        Some(
            import
                .alias
                .as_ref()
                .map_or_else(|| format!("std.{name}"), ToString::to_string),
        )
    })
}

fn container<'a>(items: &[Item], ty: &'a TypeRef) -> Option<(&'static str, &'a TypeRef)> {
    let TypeRefKind::Path { segments } = &ty.kind else {
        return None;
    };
    let (last, path) = segments.split_last()?;
    let (module, kind, elem) = match (last.name.as_ref(), last.args.as_slice()) {
        ("Array", [elem]) => ("array", "array", elem),
        ("Map", [_, elem]) => ("collections", "map", elem),
        _ => return None,
    };
    alloc_module(items, path, module).then_some((kind, elem))
}

fn alloc_module(items: &[Item], path: &[TypeSegment], module: &str) -> bool {
    match path {
        [a,b]=>a.name.as_ref()=="alloc" && b.name.as_ref()==module,
        [a] => items.iter().any(|item| {
            let Item::Import(i) = item else { return false };
            i.alias.as_ref() == Some(&a.name)
                && matches!(i.path.as_slice(), [root, leaf] if root.as_ref()=="alloc" && leaf.as_ref()==module)
        }),
        _=>false,
    }
}

fn spelling<'a>(sm: &'a SourceMap, ty: &TypeRef) -> &'a str {
    let span = ty.span;
    &sm.file(span.src).text()[span.lo.to_usize()..span.hi.to_usize()]
}

fn layer<'a>(
    sm: &SourceMap,
    items: &[Item],
    ty: &'a TypeRef,
) -> Option<(&'static str, &'a TypeRef, String)> {
    match &ty.kind {
        TypeRefKind::Array { elem, len } => {
            let n = &sm.file(len.span.src).text()[len.span.lo.to_usize()..len.span.hi.to_usize()];
            Some(("fixed", elem, format!("{}, {n}", spelling(sm, elem))))
        }
        TypeRefKind::Optional(elem) => Some(("option", elem, spelling(sm, elem).into())),
        _ => container(items, ty).map(|(kind, elem)| (kind, elem, spelling(sm, elem).into())),
    }
}

// Build one conversion per layer. The leaf still dispatches through the
// user's To/From implementation, including hand-written implementations.
fn codec(
    sm: &SourceMap,
    items: &[Item],
    ty: &TypeRef,
    m: &str,
    format: &str,
    depth: usize,
) -> (String, String) {
    let t = spelling(sm, ty);
    let var = format!("__v{depth}");
    let (enc, dec) = if let Some((container_kind, elem, inner)) = layer(sm, items, ty) {
        let (write, read) = codec(sm, items, elem, m, format, depth + 1);
        (
            format!("{m}.encode_{container_kind}<{inner}>({var}, {write})"),
            format!("{m}.read_{container_kind}<{inner}>({var}, {read})"),
        )
    } else {
        (
            format!("{m}.to_value<{t}>({var})"),
            format!("{m}.read_leaf<{t}>({var}, {t:?})"),
        )
    };
    (
        format!("(read {var}: {t}) => {enc}"),
        format!("(read {var}: {m}.{format}Value) => {dec}"),
    )
}

fn type_name(name: &str, params: &[GenericParam]) -> String {
    if params.is_empty() {
        return name.to_owned();
    }
    let args = params
        .iter()
        .map(|p| p.name.as_ref())
        .collect::<Vec<_>>()
        .join(", ");
    format!("{name}<{args}>")
}

#[derive(Default)]
struct Options<'a> {
    tag: Option<&'a str>,
    content: Option<&'a str>,
    external: bool,
    untagged: bool,
    strict: bool,
    case: Option<&'a str>,
}

impl<'a> Options<'a> {
    fn parse(attrs: &'a [Attribute]) -> Result<Self, Diagnostic> {
        let mut opts = Self::default();
        for a in attrs.iter().filter(|a| a.path.as_ref() == "serde") {
            if a.args.is_empty() {
                return Err(invalid(a.span, "empty serde options"));
            }
            for arg in &a.args {
                match arg {
                    AttributeArg::Named {
                        name,
                        value: ConstValue::Str(s),
                    } if name.as_ref() == "tag" && !s.is_empty() && opts.tag.is_none() => {
                        opts.tag = Some(s)
                    }
                    AttributeArg::Named {
                        name,
                        value: ConstValue::Str(s),
                    } if name.as_ref() == "content" && !s.is_empty() && opts.content.is_none() => {
                        opts.content = Some(s)
                    }
                    AttributeArg::Positional(ConstValue::Symbol(s))
                        if s.as_ref() == "external" && !opts.external =>
                    {
                        opts.external = true
                    }
                    AttributeArg::Positional(ConstValue::Symbol(s))
                        if s.as_ref() == "untagged" && !opts.untagged =>
                    {
                        opts.untagged = true
                    }
                    AttributeArg::Positional(ConstValue::Symbol(s))
                        if s.as_ref() == "deny_unknown_fields" && !opts.strict =>
                    {
                        opts.strict = true
                    }
                    AttributeArg::Named {
                        name,
                        value: ConstValue::Str(rule),
                    } if name.as_ref() == "rename_all" && opts.case.is_none() => {
                        if !matches!(
                            rule.as_str(),
                            "lowercase"
                                | "UPPERCASE"
                                | "PascalCase"
                                | "camelCase"
                                | "snake_case"
                                | "SCREAMING_SNAKE_CASE"
                                | "kebab-case"
                                | "SCREAMING-KEBAB-CASE"
                        ) {
                            return Err(invalid(a.span, "unsupported rename_all rule"));
                        }
                        opts.case = Some(rule);
                    }
                    _ => {
                        return Err(invalid(
                            a.span,
                            "invalid or repeated serde container option",
                        ))
                    }
                }
            }
        }
        Ok(opts)
    }

    fn validation<'k>(
        module: &str,
        strict: bool,
        keys: impl ExactSizeIterator<Item = &'k String>,
    ) -> String {
        if !strict && keys.len() != 0 {
            return String::new();
        }
        // Stable declaration-independent output, including for the incremental compiler.
        let mut names: Vec<_> = keys.collect();
        names.sort_unstable();
        format!("try {module}.validate_keys<{}>(__value, {names:?}, {}) else (let e) {{ return Err(e); }};",names.len(),strict)
    }

    fn external(&self, name: &str) -> String {
        let Some(rule) = self.case else {
            return name.to_owned();
        };
        let mut words = Vec::new();
        for part in name.split('_').filter(|w| !w.is_empty()) {
            let mut start = 0;
            let mut prev_upper = false;
            let mut chars = part.char_indices().peekable();
            while let Some((i, ch)) = chars.next() {
                // Keep acronym runs together, splitting HTTPServer at the S.
                if i > 0
                    && ch.is_uppercase()
                    && (!prev_upper || chars.peek().is_some_and(|(_, next)| next.is_lowercase()))
                {
                    words.push(part[start..i].to_lowercase());
                    start = i;
                }
                prev_upper = ch.is_uppercase();
            }
            words.push(part[start..].to_lowercase());
        }
        match rule {
            "snake_case" => words.join("_"),
            "SCREAMING_SNAKE_CASE" => words.join("_").to_uppercase(),
            "kebab-case" => words.join("-"),
            "SCREAMING-KEBAB-CASE" => words.join("-").to_uppercase(),
            "lowercase" => words.concat(),
            "UPPERCASE" => words.concat().to_uppercase(),
            _ => {
                let mut out = String::new();
                for (i, word) in words.iter().enumerate() {
                    if i == 0 && rule == "camelCase" {
                        out.push_str(word);
                        continue;
                    }
                    let mut chars = word.chars();
                    if let Some(first) = chars.next() {
                        out.extend(first.to_uppercase());
                    }
                    out.push_str(chars.as_str());
                }
                out
            }
        }
    }
}

fn is_identifier(name: &str) -> bool {
    let mut source = SourceMap::new();
    let id = source.add("<serde predicate>", name);
    let lexed = lex(&source, id);
    lexed.errors.is_empty()
        && matches!(lexed.tokens.first().map(|t| &t.kind),
        Some(TokenKind::Ident(s)) if s.as_ref() == name)
}

#[derive(Default)]
struct Hooks {
    encode: Option<String>,
    decode: Option<String>,
}

fn function_path(value: &ConstValue, span: Span) -> Result<String, Diagnostic> {
    let name = match value {
        ConstValue::Symbol(s) => s.as_ref(),
        ConstValue::Str(s) => s.as_str(),
        _ => "",
    };
    if !name.split('.').all(is_identifier) {
        return Err(invalid(span, "expected a function name"));
    }
    Ok(name.to_owned())
}

enum Fallback {
    Default,
    Factory(String),
    Literal(String),
}

struct FieldOptions {
    hooks: Hooks,
    flatten: bool,
    skip_serializing: bool,
    skip_deserializing: bool,
    skip_serializing_if: Option<String>,
    key: String,
    aliases: Vec<String>,
    fallback: Option<Fallback>,
}

impl FieldOptions {
    fn parse(
        options: &Options<'_>,
        attrs: &[Attribute],
        name: &str,
        variant: bool,
        format: &str,
    ) -> Result<Self, Diagnostic> {
        let mut hooks = Hooks::default();
        let mut custom = false;
        let mut flatten = false;
        let mut rename = None;
        let mut aliases = Vec::new();
        let mut skip_serializing = false;
        let mut skip_deserializing = false;
        let mut skip_serializing_if = None;
        let mut fallback = None;
        for a in attrs.iter().filter(|a| a.path.as_ref() == "serde") {
            if a.args.is_empty() {
                return Err(invalid(a.span, "empty serde field options"));
            }
            for option in &a.args {
                if let AttributeArg::Positional(ConstValue::Symbol(flag)) = option {
                    if flag.as_ref() == "default" && !variant && fallback.is_none() {
                        fallback = Some(Fallback::Default);
                        continue;
                    }
                    if flag.as_ref() == "flatten" {
                        if variant || flatten {
                            return Err(invalid(
                                a.span,
                                "flatten is only allowed once on a struct field",
                            ));
                        }
                        flatten = true;
                        continue;
                    }
                    let (write, read) = match flag.as_ref() {
                        "skip" => (true, true),
                        "skip_serializing" => (true, false),
                        "skip_deserializing" => (false, true),
                        _ => return Err(invalid(a.span, "invalid serde field flag")),
                    };
                    if variant || (write && skip_serializing) || (read && skip_deserializing) {
                        return Err(invalid(
                            a.span,
                            "skip is only allowed once on a struct field per direction",
                        ));
                    }
                    skip_serializing |= write;
                    skip_deserializing |= read;
                    continue;
                }
                let AttributeArg::Named { name, value } = option else {
                    return Err(invalid(a.span, "expected a named serde option"));
                };
                match (name.as_ref(), value) {
                    ("rename", ConstValue::Str(s)) if rename.is_none() => rename = Some(s.as_str()),
                    ("alias", ConstValue::Str(s)) => aliases.push(s.clone()),
                    ("skip_serializing_if", value) if !variant && skip_serializing_if.is_none() => {
                        // Re-emit only a function name, never an expression copied from a string.
                        let predicate = match value {
                            ConstValue::Symbol(s) => s.to_string(),
                            ConstValue::Str(s) if s.split('.').all(is_identifier) => s.clone(),
                            _ => {
                                return Err(invalid(
                                    a.span,
                                    "skip_serializing_if expects a predicate name",
                                ))
                            }
                        };
                        skip_serializing_if = Some(predicate);
                    }
                    ("default_with", value) if !variant && fallback.is_none() => {
                        fallback = Some(Fallback::Factory(function_path(value, a.span)?));
                    }
                    (
                        "serialize_with"
                        | "deserialize_with"
                        | "json_serialize_with"
                        | "toml_serialize_with"
                        | "json_deserialize_with"
                        | "toml_deserialize_with",
                        value,
                    ) if !variant => {
                        custom = true;
                        let path = function_path(value, a.span)?;
                        if (name.starts_with("json_") && format != "Json")
                            || (name.starts_with("toml_") && format != "Toml")
                        {
                            continue;
                        }
                        let slot = if name.ends_with("deserialize_with") {
                            &mut hooks.decode
                        } else {
                            &mut hooks.encode
                        };
                        if slot.replace(path).is_some() {
                            return Err(invalid(a.span, "duplicate custom converter"));
                        }
                    }
                    ("default", v) if !variant && fallback.is_none() => {
                        fallback = Some(Fallback::Literal(match v {
                            ConstValue::Int(n) => n.to_string(),
                            ConstValue::Float(n) if n.is_finite() => format!("{n:?}"),
                            ConstValue::Bool(b) => b.to_string(),
                            ConstValue::Str(s) => format!("{s:?}"),
                            _ => {
                                return Err(invalid(
                                    a.span,
                                    "expected a number, bool or string default",
                                ));
                            }
                        }))
                    }
                    _ => return Err(invalid(a.span, "invalid or repeated serde option")),
                }
            }
        }

        if flatten
            && (custom
                || rename.is_some()
                || !aliases.is_empty()
                || fallback.is_some()
                || skip_deserializing
                || skip_serializing_if.is_some())
        {
            return Err(invalid(attrs[0].span, "flatten only supports skip_serializing on the wrapper; apply other policies to its fields"));
        }
        let key = rename
            .map(str::to_owned)
            .unwrap_or_else(|| options.external(name));
        if skip_serializing && skip_serializing_if.is_some() {
            return Err(invalid(
                attrs[0].span,
                "skip_serializing_if conflicts with unconditional omission",
            ));
        }
        if skip_deserializing && !aliases.is_empty() {
            return Err(invalid(
                attrs[0].span,
                "skip cannot be combined with an input alias when deserialization is disabled",
            ));
        }
        if skip_serializing && skip_deserializing && rename.is_some() {
            return Err(invalid(
                attrs[0].span,
                "skip cannot be combined with rename or alias",
            ));
        }
        if (skip_serializing && hooks.encode.is_some())
            || (skip_deserializing && hooks.decode.is_some())
        {
            return Err(invalid(
                attrs[0].span,
                "custom converter conflicts with skipped direction",
            ));
        }
        Ok(Self {
            hooks,
            flatten,
            key,
            aliases,
            fallback,
            skip_serializing,
            skip_deserializing,
            skip_serializing_if,
        })
    }
}

// Skipping must never manufacture an uninitialized owner. Other types
// need an explicit literal default or an optional field.
fn skipped_init(
    sm: &SourceMap,
    items: &[Item],
    ty: &TypeRef,
    fallback: Option<&Fallback>,
) -> Result<String, Diagnostic> {
    if matches!(ty.kind, TypeRefKind::Optional(_)) {
        if fallback.is_some() {
            return Err(invalid(
                ty.span,
                "an optional field already defaults to none",
            ));
        }
        return Ok("none".into());
    }
    match fallback {
        Some(Fallback::Literal(value)) => return Ok(value.clone()),
        Some(Fallback::Factory(path)) => return Ok(format!("{path}()")),
        Some(Fallback::Default) | None => {}
    }
    let t = spelling(sm, ty);
    let owned_string = match &ty.kind {
        TypeRefKind::Path { segments } => segments.split_last().is_some_and(|(last, path)| {
            last.name.as_ref() == "String"
                && last.args.is_empty()
                && alloc_module(items, path, "string")
        }),
        _ => false,
    };
    let init = match t {
        "bool" => "false".to_owned(),
        "i8" | "i16" | "i32" | "i64" | "isize" | "u8" | "u16" | "u32" | "u64" | "usize" => {
            "0".into()
        }
        "f32" | "f64" => "0.0".into(),
        "string" => format!("{:?}", ""),
        _ if container(items, ty).is_some() || owned_string => format!("{t}.new()"),
        _ => {
            return Err(invalid(
                ty.span,
                "skipped field needs a default or an optional type",
            ))
        }
    };
    Ok(init)
}

struct Context<'a> {
    modules: &'a SerdeModules<'a>,
    directions: &'a Directions,
    options: &'a Options<'a>,
    sm: &'a SourceMap,
    items: &'a [Item],
    module: &'a str,
    format: &'a str,
}

struct FieldCodec<'a> {
    fallback: Option<Fallback>,
    hooks: &'a Hooks,
}

impl Context<'_> {
    fn field(
        &self,
        ty: &TypeRef,
        key: &str,
        aliases: &[String],
        input: &str,
        local: &str,
        codec: FieldCodec<'_>,
    ) -> Result<(String, String), Diagnostic> {
        let FieldCodec { fallback, hooks } = codec;
        let Self {
            sm,
            items,
            module: m,
            format,
            ..
        } = *self;
        let mut encode = String::new();
        let mut decode = String::new();
        let read_key = if aliases.is_empty() {
            format!("{key:?}")
        } else {
            writeln!(decode, "let __key_{local} = try {m}.select_key<{}>(__value, {key:?}, {aliases:?}) else (let e) {{ return Err(e); }};", aliases.len()).unwrap();
            format!("__key_{local}")
        };
        let (base, optional) = match &ty.kind {
            TypeRefKind::Optional(inner) => (inner.as_ref(), true),
            _ => (ty, false),
        };
        let t = spelling(sm, base);
        if optional && fallback.is_some() {
            return Err(invalid(
                ty.span,
                "an optional field already defaults to none",
            ));
        }
        // A field can use omission for its outer layer. Within a JSON
        // value there is only one null state, even inside collections.
        if format == "Json"
            && ((self.directions.write && hooks.encode.is_none())
                || (self.directions.read && hooks.decode.is_none()))
        {
            let mut current = base;
            while let Some((kind, elem, _)) = layer(sm, items, current) {
                if kind == "option" && matches!(elem.kind, TypeRefKind::Optional(_)) {
                    return Err(invalid(
                        current.span,
                        "ambiguous JSON optional layers require an explicit converter",
                    ));
                }
                current = elem;
            }
        }
        let source = if optional { "__part" } else { input };
        let (mut wire, mut read) = if let Some((kind, elem, inner)) = layer(sm, items, base) {
            if matches!(fallback, Some(Fallback::Literal(_))) {
                return Err(invalid(
                    ty.span,
                    "collection fields cannot have a scalar default",
                ));
            }
            let (writer, reader) = self::codec(sm, items, elem, m, format, 1);
            (
                format!("{m}.encode_{kind}<{inner}>({source}, {writer})"),
                format!("{m}.read_{kind}<{inner}>(__leaf, {reader})"),
            )
        } else {
            (
                format!("{m}.to_value<{t}>({source})"),
                format!("{m}.read_leaf<{t}>(__leaf, {t:?})"),
            )
        };
        if let Some(func) = &hooks.encode {
            wire = format!("{func}({source})");
        }
        if let Some(func) = &hooks.decode {
            read = format!("{func}(__leaf)");
        }
        let put = format!("{m}.put_value(write __fields, {key:?}, {wire});");
        if optional {
            writeln!(
                encode,
                "match ({input}) {{ some(__part) => {{ {put} }}, none => {{}}, }}"
            )
            .unwrap();
        } else {
            encode.push_str(&put);
        }
        let kind = if !optional {
            "required"
        } else if format == "Json" && matches!(base.kind, TypeRefKind::Optional(_)) {
            "present_optional"
        } else {
            "optional"
        };
        let read = format!("try {m}.read_{kind}<{t}>(__value, {read_key}, {t:?}, (read __leaf: {m}.{format}Value) => {read}) else (let e) {{ return Err(e); }}");
        if fallback.is_some() {
            let init = skipped_init(sm, items, ty, fallback.as_ref())?;
            // Missing only. A malformed or duplicated field must still fail,
            // and a user factory may have side effects or allocate an owner.
            writeln!(
                decode,
                "let {local}: {t} = if ({m}.has_flat_key<1>(__value, [{read_key}])) {{
                let __provided = {read}; __provided
            }} else {{ let __fallback: {t} = {init}; __fallback }};"
            )
            .unwrap();
        } else {
            writeln!(decode, "let {local} = {read};").unwrap();
        }
        Ok((encode, decode))
    }
}

// Mirror the encoder's layers, pairing each borrowed value with the subtree
// it actually produced. A skipped field must not re-run its predicate.
impl Context<'_> {
    fn validator(&self, ty: &TypeRef, depth: usize) -> Option<String> {
        let Self {
            sm,
            items,
            module: m,
            format,
            ..
        } = *self;
        let t = spelling(sm, ty);
        let wire = format!("__wire{depth}");
        let item = format!("__item{depth}");
        let call = if let Some((kind, elem, inner)) = layer(sm, items, ty) {
            let validate = self.validator(elem, depth + 1)?;
            format!("{m}.valid_{kind}<{inner}>({wire}, {item}, {validate})")
        } else {
            // Built-in scalar codecs cannot contain a flattened map.
            if matches!(
                t,
                "bool"
                    | "string"
                    | "i8"
                    | "i16"
                    | "i32"
                    | "i64"
                    | "u8"
                    | "u16"
                    | "u32"
                    | "u64"
                    | "usize"
                    | "isize"
            ) {
                return None;
            }
            if let TypeRefKind::Path { segments } = &ty.kind {
                if let Some((last, path)) = segments.split_last() {
                    if last.name.as_ref() == "String" && alloc_module(items, path, "string") {
                        return None;
                    }
                }
            }
            if format == "Toml" && matches!(t, "f32" | "f64") {
                return None;
            }
            format!("{m}.\u{2}<{t}>({wire}, {item})")
        };
        Some(format!(
            "(read {wire}: {m}.{format}Value, read {item}: {t}) => {call}"
        ))
    }

    fn check_field(&self, tree: &str, ty: &TypeRef, key: &str, input: &str, out: &mut String) {
        if !self.directions.write {
            return;
        }
        let (base, value) = match &ty.kind {
            TypeRefKind::Optional(inner) => (inner.as_ref(), "__part"),
            _ => (ty, input),
        };
        let Some(validate) = self.validator(base, 0) else {
            return;
        };
        let m = self.module;
        let t = spelling(self.sm, base);
        let check = format!(
            "if (!{m}.valid_field<{t}>({tree}, {key:?}, {value}, {validate})) {{ return false; }}"
        );
        if matches!(ty.kind, TypeRefKind::Optional(_)) {
            writeln!(
                out,
                "match ({input}) {{ some(__part) => {{ {check} }}, none => {{}}, }}"
            )
            .unwrap();
        } else {
            out.push_str(&check);
        }
    }
}

// Both passes visit the same emitted fields. A control character is
// escaped in quoted wire names, so names cannot change the leaf dispatch.
fn validation_methods(context: &Context<'_>, suffix: &str, name: &str, body: &str) -> String {
    if body.is_empty() {
        return String::new();
    }
    let m = context.module;
    let format = context.format;
    let generate = |method: &str, leaf: &str| {
        let walk = body.replace('\u{2}', leaf);
        format!(
            "function {method}(read tree: {m}.{format}Value, read self_value: {name}): bool {{
            {walk} return true;
        }}"
        )
    };
    let mut result = generate(&format!("valid_{suffix}_keys"), "valid_leaf");
    if format == "Json" && body.contains('\u{2}') {
        result += &generate("finite_json", "finite_leaf");
    }
    result
}

#[derive(Default)]
struct Directions {
    write: bool,
    read: bool,
}

impl Directions {
    fn parse(attr: &Attribute) -> Result<[Self; 3], Diagnostic> {
        let mut formats = [Self::default(), Self::default(), Self::default()];
        for arg in &attr.args {
            let AttributeArg::Positional(ConstValue::Symbol(name)) = arg else {
                return Err(invalid(attr.span, "expected a serialization interface"));
            };
            let (index, write, read) = match name.as_ref() {
                "Json" => (0, true, true),
                "ToJson" => (0, true, false),
                "FromJson" => (0, false, true),
                "Toml" => (1, true, true),
                "ToToml" => (1, true, false),
                "FromToml" => (1, false, true),
                "Csv" => (2, true, true),
                "ToCsv" => (2, true, false),
                "FromCsv" => (2, false, true),
                _ => {
                    return Err(invalid(
                        attr.span,
                        "expected Json, Toml or Csv, optionally prefixed with To or From",
                    ))
                }
            };
            let selected = &mut formats[index];
            if (write && selected.write) || (read && selected.read) {
                return Err(invalid(attr.span, "duplicate derive direction"));
            }
            selected.write |= write;
            selected.read |= read;
        }
        Ok(formats)
    }
}

fn methods(context: &Context<'_>, name: &str, suffix: &str, encode: &str, decode: &str) -> String {
    let Context {
        module: m,
        format,
        directions,
        ..
    } = context;
    let opts = context.options;
    let root = if opts.external || opts.untagged || opts.content.is_some() {
        "__root"
    } else {
        "__value"
    };
    let mut out = String::new();
    if directions.write {
        writeln!(
            out,
            "function to_{suffix}(read self): {m}.{format}Value {{ {encode} }}"
        )
        .unwrap();
    }
    if directions.read {
        writeln!(out, "function from_{suffix}(read __value: {m}.{format}Value): Result<{name}, {m}.{format}DecodeError> {{
            let __result = try {m}.from_value_detailed<{name}>(__value) else (let e) {{ return Err({m}.short_error(e)); }};
            return Ok(__result);
        }}
        function from_{suffix}_detailed(read {root}: {m}.{format}Value, __expected: string): Result<{name}, {m}.{format}DecodeIssue> {{
            {decode}
        }}").unwrap();
    }
    out
}

// Record type references from the fields actually converted by each
// interface. Ignore array lengths, module qualifiers and const arguments.
#[derive(Default)]
struct Bounds {
    write: HashSet<Symbol>,
    read: HashSet<Symbol>,
}

impl Bounds {
    fn field(&mut self, ty: &TypeRef, directions: &Directions) {
        if directions.write {
            collect_types(ty, &mut self.write);
        }
        if directions.read {
            collect_types(ty, &mut self.read);
        }
    }

    fn required(&self, interface: &TypeRef, name: &Symbol) -> bool {
        let TypeRefKind::Path { segments } = &interface.kind else {
            return false;
        };
        match segments.last().map(|s| s.name.as_ref()) {
            Some("ToJson" | "ToToml") => self.write.contains(name),
            Some("FromJson" | "FromToml") => self.read.contains(name),
            _ => false,
        }
    }
}

fn collect_types(ty: &TypeRef, used: &mut HashSet<Symbol>) {
    match &ty.kind {
        TypeRefKind::Path { segments } => {
            if let [s] = segments.as_slice() {
                used.insert(s.name.clone());
            }
            for arg in segments.iter().flat_map(|s| &s.args) {
                collect_types(arg, used);
            }
        }
        TypeRefKind::Array { elem, .. }
        | TypeRefKind::Slice(elem)
        | TypeRefKind::Optional(elem)
        | TypeRefKind::Access { ty: elem, .. }
        | TypeRefKind::PackExpansion(elem) => collect_types(elem, used),
        TypeRefKind::Tuple(parts) => {
            for t in parts {
                collect_types(t, used);
            }
        }
        TypeRefKind::Func { params, ret, .. } => {
            for t in params {
                collect_types(t, used);
            }
            collect_types(ret, used);
        }
        TypeRefKind::Const(_) | TypeRefKind::Error => {}
    }
}

fn generate(
    sm: &SourceMap,
    items: &[Item],
    item: &Item,
    attr: &Attribute,
    modules: &SerdeModules<'_>,
    bounds: &mut Bounds,
) -> Result<String, Diagnostic> {
    let (name, params, attrs) = match item {
        Item::Struct(d) if !d.fields.is_empty() => (&d.name, &d.generics, &d.attributes),
        Item::Enum(d) if !d.variants.is_empty() => (&d.name, &d.generics, &d.attributes),
        _ => {
            return Err(invalid(attr.span, "expected a nonempty struct or enum"));
        }
    };
    if params.iter().any(|p| p.is_pack) || attr.args.is_empty() {
        return Err(invalid(
            attr.span,
            "expected @derive(Json, Toml) on a declaration without variadic type packs",
        ));
    }
    let options = Options::parse(attrs)?;
    let modes = usize::from(options.tag.is_some())
        + usize::from(options.external)
        + usize::from(options.untagged);
    if modes > 1
        || (options.content.is_some() && (options.tag.is_none() || options.content == options.tag))
    {
        return Err(invalid(
            attr.span,
            "conflicting enum representation or invalid tag/content keys",
        ));
    }
    if modes > 0 && !matches!(item, Item::Enum(_)) {
        return Err(invalid(
            attr.span,
            "tag, content, external and untagged require an enum",
        ));
    }
    let mut traits = Vec::new();
    let mut generated = String::new();
    let formats = [
        ("Json", "json", "Object"),
        ("Toml", "toml", "Table"),
        ("Csv", "csv", "Row"),
    ];
    for ((format, suffix, variant), directions) in formats.into_iter().zip(Directions::parse(attr)?)
    {
        if !directions.write && !directions.read {
            continue;
        }
        let m = module(items, suffix).ok_or_else(|| {
            invalid(
                attr.span,
                &format!("import std.{suffix} before deriving {format}"),
            )
        })?;
        if directions.write {
            traits.push(format!("{m}.To{format}"));
        }
        if directions.read {
            traits.push(format!("{m}.From{format}"));
        }
        let context = Context {
            modules,
            directions: &directions,
            options: &options,
            sm,
            items,
            module: &m,
            format,
        };
        if format == "Csv" {
            generated.push_str(&csv::methods(&context, item, attr.span)?);
            continue;
        }
        if let Item::Enum(d) = item {
            generated.push_str(&enums::enum_methods(&context, d, bounds, suffix, variant)?);
            continue;
        }
        let Item::Struct(decl) = item else {
            unreachable!()
        };
        generated.push_str(&fields::struct_methods(
            &context, decl, bounds, suffix, variant,
        )?);
    }
    Ok(format!(
        "{} implements {} {{ {generated} }}",
        type_name(name, params),
        traits.join(", ")
    ))
}

fn same_path(a: &TypeRef, b: &TypeRef) -> bool {
    matches!((&a.kind,&b.kind),(TypeRefKind::Path{segments:x},TypeRefKind::Path{segments:y}) if x.iter().map(|s|&s.name).eq(y.iter().map(|s|&s.name)))
}

pub(super) fn expand(
    sm: &SourceMap,
    ast: &mut Crate,
    parser: &mut Parser,
    modules: &SerdeModules<'_>,
) {
    let mut generated = Vec::new();
    for index in 0..ast.items.len() {
        let item = unwrapped(&ast.items[index]);
        let (attrs, generics) = match item {
            Item::Struct(d) => (&d.attributes, &d.generics),
            Item::Enum(d) => (&d.attributes, &d.generics),
            _ => continue,
        };
        let mut attrs = attrs.iter().filter(|a| a.path.as_ref() == "derive");
        let Some(attr) = attrs.next() else { continue };
        if let Some(extra) = attrs.next() {
            parser
                .errors
                .push(invalid(extra.span, "combine formats in one derive"));
            continue;
        }
        let mut bounds = Bounds::default();
        let source = match generate(sm, &ast.items, item, attr, modules, &mut bounds) {
            Ok(s) => s,
            Err(e) => {
                parser.errors.push(e);
                continue;
            }
        };
        let mut temp = SourceMap::new();
        let id = temp.add("<derive>", source);
        let mut lexed = lex(&temp, id);
        if !lexed.errors.is_empty() {
            parser
                .errors
                .push(invalid(attr.span, "cannot encode derived fields"));
            continue;
        }
        // The temporary source never escapes. Attribute spans belong to the
        // original module and the parser continues its unique NodeId sequence.
        for token in &mut lexed.tokens {
            token.span = attr.span;
        }
        parser.tokens = lexed.tokens;
        parser.pos = 0;
        let mut expansion = parser.parse_crate().items;
        // Each inferred bound needs its own node ID. Preserve explicit bounds.
        if !generics.is_empty() {
            if let [Item::Implements(imp)] = expansion.as_slice() {
                let item = match &mut ast.items[index] {
                    Item::Export(e) => e.item.as_mut(),
                    Item::Internal(e) => e.item.as_mut(),
                    other => other,
                };
                let params = match item {
                    Item::Struct(d) => &mut d.generics,
                    Item::Enum(d) => &mut d.generics,
                    _ => unreachable!(),
                };
                for p in params.iter_mut().filter(|p| p.const_ty.is_none()) {
                    for interface in &imp.interfaces {
                        if bounds.required(interface, &p.name)
                            && !p.bounds.iter().any(|b| same_path(b, interface))
                        {
                            let mut bound = interface.clone();
                            bound.id = parser.next_id();
                            p.bounds.push(bound);
                        }
                    }
                }
            }
        }
        generated.append(&mut expansion);
    }
    ast.items.extend(generated);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn case_rules_split_acronyms_and_preserve_digits() {
        for (rule, expected) in [
            ("lowercase", "httpserver2id"),
            ("UPPERCASE", "HTTPSERVER2ID"),
            ("camelCase", "httpServer2Id"),
            ("PascalCase", "HttpServer2Id"),
            ("snake_case", "http_server2_id"),
            ("SCREAMING_SNAKE_CASE", "HTTP_SERVER2_ID"),
            ("kebab-case", "http-server2-id"),
            ("SCREAMING-KEBAB-CASE", "HTTP-SERVER2-ID"),
        ] {
            assert_eq!(
                Options {
                    case: Some(rule),
                    ..Options::default()
                }
                .external("HTTPServer2_id"),
                expected
            );
        }
    }
    #[test]
    fn bounds_follow_fields_and_direction_without_replacing_explicit_bounds() {
        let mut sm = SourceMap::new();
        let id = sm.add(
            "test.tn",
            r#"
            import std.json as j;
            import std.toml as t;
            @derive(Json, ToToml)
            struct Example<A: j.ToJson, B, C, const N: usize> {
                @serde(skip_deserializing) outbound: A?,
                @serde(skip_serializing) inbound: [B; N],
                @serde(skip) transient: C?,
            }
            @derive(FromJson, ToToml)
            enum Choice<T, U> { A([T; 1]), B { item: U? } }
        "#,
        );
        let parsed = parse(&sm, id);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let names = |p: &GenericParam| {
            p.bounds
                .iter()
                .map(|b| {
                    let TypeRefKind::Path { segments } = &b.kind else {
                        panic!()
                    };
                    segments.last().unwrap().name.to_string()
                })
                .collect::<Vec<_>>()
        };
        let Item::Struct(d) = &parsed.ast.items[2] else {
            panic!()
        };
        assert_eq!(names(&d.generics[0]), ["ToJson", "ToToml"]);
        assert_eq!(names(&d.generics[1]), ["FromJson"]);
        assert!(names(&d.generics[2]).is_empty());
        assert!(names(&d.generics[3]).is_empty());
        let Item::Enum(d) = &parsed.ast.items[3] else {
            panic!()
        };
        for p in &d.generics {
            assert_eq!(names(p), ["FromJson", "ToToml"]);
        }
    }

    #[test]
    fn flatten_checks_the_expanded_names_per_direction() {
        let mut sm = SourceMap::new();
        let id = sm.add(
            "flat.tn",
            r#"
            import std.json;
            import std.toml;
            @derive(ToJson, ToToml) struct Out { @serde(alias="other") key:i32 }
            @derive(ToJson, ToToml) struct Writer { other:i32, @serde(flatten) child:Out }
            @derive(FromJson, FromToml) struct In { @serde(skip_deserializing) other:i32, key:i32 }
            @derive(FromJson, FromToml) struct Reader { other:i32, @serde(flatten) child:In }
        "#,
        );
        let parsed = parse(&sm, id);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    }

    #[test]
    fn flatten_conflicts_mark_both_wrappers() {
        let mut sm = SourceMap::new();
        let id = sm.add(
            "conflict.tn",
            r#"
            import std.toml;
            @derive(FromToml) struct Part { name:i32 }
            @derive(FromToml) struct Whole {
                @serde(flatten) first:Part,
                @serde(flatten) second:Part,
            }
        "#,
        );
        let parsed = parse(&sm, id);
        let [error] = parsed.errors.as_slice() else {
            panic!("{:?}", parsed.errors);
        };
        assert!(error.message.contains("name"));
        let [second, first] = error.labels.as_slice() else {
            panic!("{error:?}");
        };
        assert!(first.span.lo < second.span.lo);
    }

    #[test]
    fn flatten_rejects_excessive_depth_before_recursing() {
        let mut sm = SourceMap::new();
        let mut source = String::from("import std.json;\n");
        for i in 0..65 {
            writeln!(
                source,
                "@derive(ToJson) struct Layer{i} {{ @serde(flatten) inner:Layer{} }}",
                i + 1
            )
            .unwrap();
        }
        source.push_str("@derive(ToJson) struct Layer65 { n:i32 }");
        let id = sm.add("deep.tn", source);
        let parsed = parse(&sm, id);
        assert_eq!(parsed.errors.len(), 1, "{:?}", parsed.errors);
        assert!(parsed.errors[0].message.contains("flatten expansion limit"));
    }

    #[test]
    fn flatten_follows_only_public_acyclic_reexports() {
        for (forward, ok) in [
            ("export import model.Part;", true),
            ("import model.Part;", false),
            ("export import outer.Part;", false),
        ] {
            let mut sm = SourceMap::new();
            let mut modules = SerdeModules::new();
            let mut parsed = Vec::new();
            let mut next = 0;
            for (name, source) in [
                (
                    "model",
                    "import std.json; @derive(Json) export struct Part { key:i32 }",
                ),
                ("inner", forward),
                ("outer", "export import inner.Part;"),
            ] {
                let src = sm.add(name, source);
                let module = parse_at(&sm, src, next);
                assert!(module.errors.is_empty(), "{:?}", module.errors);
                next = module.next_node;
                parsed.push((name, module.ast));
            }
            for (name, ast) in &parsed {
                modules.insert(vec![(*name).into()], &ast.items);
            }
            let src = sm.add("main", "import std.json; import outer.Part; @derive(Json) struct Root { @serde(flatten) part: Part }");
            let mut root = parse_at(&sm, src, next);
            assert!(root.errors.is_empty() && deferred_serde(&root.ast));
            let (_, errors) = expand_serde(
                &sm,
                &mut root.ast,
                root.next_node,
                ParseFeatures::default(),
                &modules,
            );
            if ok {
                assert!(errors.is_empty(), "{errors:?}");
            } else {
                assert!(
                    errors
                        .iter()
                        .any(|e| e.message.contains("visible derived struct")),
                    "{errors:?}"
                );
            }
        }
    }

    #[test]
    fn flatten_rejects_ambiguous_groups() {
        for (fields, message) in [
            (
                "@serde(flatten) a: c.Map<s.String,i32>, @serde(flatten) b: c.Map<s.String,i32>",
                "only one flattened map",
            ),
            (
                "@serde(flatten) a: c.Map<s.String,i32>?, @serde(flatten) b: c.Map<s.String,i32>?",
                "only one flattened map",
            ),
            ("@serde(flatten) a: Zero?", "requires a readable field"),
            ("@serde(flatten) a: Part<i32,i32>", "wrong number"),
            (
                "@serde(flatten) a: Part<i32>, @serde(flatten) b: Part<bool>",
                "duplicate serialized",
            ),
        ] {
            let mut sm = SourceMap::new();
            let id = sm.add(
                "bad.tn",
                format!(
                    r#"
                import std.json;
                import alloc.collections as c;
                import alloc.string as s;
                @derive(Json) struct Part<T> {{ n:T }}
                @derive(Json) struct Zero {{ @serde(skip) a:i32 }}
                @derive(Json) struct Record {{ {fields} }}
            "#
                ),
            );
            let result = parse(&sm, id);
            assert!(
                result.errors.iter().any(|e| e.message.contains(message)),
                "{fields}: {:?}",
                result.errors
            );
        }
    }

    #[test]
    fn csv_requires_flat_unique_headers() {
        for (decl, message) in [
            ("@derive(Csv) enum E { A }", "flat struct"),
            (
                "@derive(FromCsv) struct Row { id:[i32; 2]? }",
                "single cell",
            ),
            (
                r#"@derive(ToCsv) struct Row { id:i32, @serde(rename="id") n:i32 }"#,
                "duplicate CSV header",
            ),
            (
                "@derive(ToCsv, Csv) struct Row { n:i32 }",
                "duplicate derive",
            ),
            (
                r#"@derive(Csv) struct Row { @serde(alias="x") n:i32, x:i32 }"#,
                "duplicate CSV header",
            ),
            (
                r#"@derive(FromCsv) struct Row { @serde(alias="old",alias="old") n:i32 }"#,
                "duplicate CSV header",
            ),
            (
                r#"@derive(Csv) struct Row { @serde(alias=" ") n:i32 }"#,
                "empty or duplicate CSV",
            ),
            (
                "@derive(Csv) struct Row { @serde(skip) n:i32 }",
                "CSV fields support",
            ),
        ] {
            let mut sm = SourceMap::new();
            let id = sm.add("test.tn", format!("import std.csv; {decl}"));
            let parsed = parse(&sm, id);
            assert!(
                parsed.errors.iter().any(|e| e.message.contains(message)),
                "{decl}: {:?}",
                parsed.errors
            );
        }
    }

    #[test]
    fn rejects_invalid_serde_attributes() {
        for (decl, message) in [
            ("@derive(Json) struct X { a:i32??? }", "ambiguous JSON"),
            ("@derive(FromJson) struct X { a:[i32??; 2] }", "ambiguous JSON"),
            (r#"@derive(Json) @serde(tag="t",content="t") enum E { A }"#, "conflicting enum"),
            (r#"@derive(Json) @serde(content="body") enum E { A }"#, "conflicting enum"),
            (r#"@derive(Json) @serde(tag="t",external) enum E { A }"#, "conflicting enum"),
            (r#"@derive(Json) @serde(untagged) struct E { n:i32 }"#, "require an enum"),
            (r#"@derive(Json) @serde(tag="kind") enum E { A { kind:i32 } }"#, "reserved"),
            (r#"@derive(Json) enum E { A { @serde(alias="variant") n:i32 } }"#, "reserved"),
            (r#"@derive(Json) enum E { A { @serde(alias="b") a:i32, b:i32 } }"#, "duplicate serialized"),
            (r#"@derive(Json) enum E { A { @serde(rename="b") a:i32, b:i32 } }"#, "duplicate serialized"),
            (r#"@derive(Json) enum E { A { @serde(flatten) a:i32 } }"#, "flatten requires"),
            (r#"@derive(Json) enum E { A { @serde(skip_deserializing,alias="x") a:i32 } }"#, "input alias"),
            (r#"@derive(Json) struct E { @serde(default_with="foo()") n:i32 }"#, "function name"),
            (r#"@derive(Json) struct E { @serde(default,default_with=make) n:i32 }"#, "repeated"),
            (r#"@derive(Json) struct E { @serde(serialize_with=a,json_serialize_with=b) n:i32 }"#, "duplicate custom"),
            (r#"@derive(Json) struct E { @serde(deserialize_with=a,skip_deserializing) n:i32 }"#, "conflicts"),
            (r#"@derive(Json) struct E { @serde(serialize_with="bad()") n:i32 }"#, "function name"),
            (r#"@derive(Json) struct A { @serde(alias="id") n:i32 } @derive(FromJson) struct B { id:i32, @serde(flatten) a:A }"#, "duplicate serialized"),
            (r#"@derive(Json) @serde(rename_all="camelCase") struct A { user_id:i32 } @derive(ToJson) struct B { @serde(flatten) a:A, userId:i32 }"#, "duplicate serialized"),
            (r#"@derive(Json) struct A { @serde(alias="old") a:i32 } @derive(Json) struct B { @serde(alias="old") b:i32 } @derive(Json) struct X { @serde(flatten) a:A, @serde(flatten) b:B }"#, "duplicate serialized"),
            ("@derive(Json) struct X { @serde(flatten) a:i32 }", "flatten requires"),
            ("@derive(Json) struct X { @serde(flatten) a:X? }", "recursive flatten"),
            ("@derive(Json) struct X { @serde(flatten, flatten) a:X }", "flatten"),
            (r#"@derive(Json) struct X { @serde(flatten, rename="n") a:X }"#, "flatten"),
            (r#"@derive(Json) struct X { @serde(alias="n", flatten) a:X }"#, "flatten"),
            ("@derive(Json) enum X { @serde(flatten) A }", "flatten"),
            ("@derive(ToJson) struct A { n:i32 } @derive(Json) struct X { @serde(flatten) a:A }", "derive"),
            ("@derive(Json) struct A { @serde(flatten) b:B } @derive(Json) struct B { @serde(flatten) a:A }", "recursive flatten"),
            ("@derive(Json, ToJson) struct X { a:i32 }", "duplicate derive"),
            ("@derive(FromJson, Json) enum X { A }", "duplicate derive"),
            ("@derive(Json) struct X { @serde(skip, skip_deserializing) a:i32 }", "only allowed once"),
            ("@derive(Json) struct X { @serde(skip_serializing, skip_serializing_if=never) a:i32 }", "conflicts"),
            (r#"@derive(Json) struct X { @serde(skip_deserializing, alias="old") a:i32 }"#, "input alias"),
            ("@derive(FromJson) struct X { @serde(skip_deserializing) a:Custom }", "needs a default"),
            (r#"@derive(Json) struct X { @serde(skip_serializing_if="bad()") a:i32 }"#, "predicate name"),
            (r#"@derive(Json) struct X { @serde(skip_serializing_if="p..f") a:i32 }"#, "predicate name"),
            ("@derive(Json) struct X { @serde(skip_serializing_if=a, skip_serializing_if=b) n:i32 }", "invalid or repeated"),
            (r#"@derive(ToJson) struct X { a:i32, @serde(rename="a", skip_deserializing) b:i32 }"#, "duplicate serialized"),
            (r#"@derive(FromJson) struct X { a:i32, @serde(alias="a", skip_serializing) b:i32 }"#, "duplicate serialized"),
            (
                r#"@derive(Json) @serde(rename_all="unknown") struct X { a:i32 }"#,
                "unsupported rename_all",
            ),
            (
                r#"@derive(Json) @serde(rename_all="camelCase") struct X { a_b:i32, aB:i32 }"#,
                "duplicate serialized",
            ),
            (
                r#"@derive(Json) struct X { @serde(alias="b") a:i32, b:i32 }"#,
                "duplicate serialized",
            ),
            (
                r#"@derive(Json) struct X { @serde(alias="a") a:i32 }"#,
                "duplicate serialized",
            ),
            (
                r#"@derive(Json) enum X { @serde(alias="B") A, B }"#,
                "duplicate serialized variant",
            ),
            (
                r#"@derive(Json) struct X { @serde(skip, alias="b") a:i32 }"#,
                "skip cannot",
            ),
            (
                "@derive(Json) struct X { @serde(skip) a:Custom }",
                "needs a default",
            ),
            (
                "@derive(Json) @serde(deny_unknown_fields, deny_unknown_fields) struct X { a:i32 }",
                "invalid or repeated",
            ),
            (
                "@derive(Json) enum X { @serde(skip) A }",
                "only allowed once on a struct field",
            ),
            (
                "@derive(Json) enum E { A { variant: i32 } }",
                "reserved for the enum tag",
            ),
            (
                "@derive(Json, Json) struct X { a: i32 }",
                "duplicate derive",
            ),
            (
                "@derive(Json) struct X { a: i32, @serde(rename = \"a\") b: i32 }",
                "duplicate serialized",
            ),
            (
                "@derive(Json) struct X { @serde(default = 1) a: i32? }",
                "optional field",
            ),
            (
                "@derive(Json) struct X { @serde(renam = \"b\") a: i32 }",
                "invalid or repeated",
            ),
            ("@derive(Json) struct X<...Ts> { a: i32 }", "variadic type"),
        ] {
            let mut sm = SourceMap::new();
            let id = sm.add("test.tn", format!("import std.json; {decl}"));
            let parsed = parse(&sm, id);
            assert!(
                parsed.errors.iter().any(|e| e.message.contains(message)),
                "{decl}: {:?}",
                parsed.errors
            );
        }
    }
}
