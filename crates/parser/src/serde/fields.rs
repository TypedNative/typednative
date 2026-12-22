//! One input namespace and one output namespace per physical object/table.
//! Flattening emits ordinary field conversions into the parent's buffers.
//! A catch-all map reads the remaining entries directly from the same DOM.
use super::*;
use std::collections::HashMap;
mod types;

#[derive(Default)]
pub(super) struct Fields {
    pub(super) input: HashMap<String, Span>,
    readable: Vec<String>,
    map_read: bool,
    map_write: bool,
    pub(super) check: String,
    needs_presence: bool,
    pub(super) output: HashMap<String, Span>,
    expansions: usize,
    strict: bool,
    pub(super) encode: String,
    pub(super) decode: String,
    stack: Vec<(NodeId, Span)>,
}

// Each direction has at most one catch-all. Its reserved names are known
// only after expansion, including later fields. Debug-quoted wire names
// escape NUL, so this marker cannot match a user-supplied key.
fn resolve_keys(body: &mut String, names: &[&String]) {
    *body = body
        .replace('\0', &names.len().to_string())
        .replace('\u{1}', &format!("{names:?}"));
}

pub(super) fn struct_methods(
    context: &Context<'_>,
    decl: &StructDecl,
    bounds: &mut Bounds,
    suffix: &str,
    variant: &str,
) -> Result<String, Diagnostic> {
    let mut fields = Fields::default();
    let args = fields.expand(context, decl, bounds, "self", "__serde", context.sm)?;
    let m = context.module;
    let format = context.format;
    let name = type_name(&decl.name, &decl.generics);
    let capacity = fields.output.len();
    // An optional group may skip every field reader. Check the wire kind
    // independently of presence, even if a catch-all consumes unknown keys.
    let validate = if fields.map_read {
        let shape = Options::validation(m, false, std::iter::empty());
        let keys = &fields.readable;
        resolve_keys(&mut fields.decode, &keys.iter().collect::<Vec<_>>());
        if fields.needs_presence {
            format!(
                "{shape} let __extras = {m}.has_extra_key<{}>(__value, {keys:?});",
                keys.len()
            )
        } else {
            shape
        }
    } else if fields.strict {
        Options::validation(m, true, fields.input.keys())
    } else {
        Options::validation(m, false, std::iter::empty())
    };
    if fields.map_write {
        let mut names: Vec<_> = fields.output.keys().chain(fields.input.keys()).collect();
        names.sort_unstable();
        names.dedup();
        resolve_keys(&mut fields.check, &names);
    }
    let check = validation_methods(context, suffix, &name, &fields.check);
    let Fields { encode, decode, .. } = fields;
    Ok(check + &methods(
        context, &name, suffix,
        &format!("let __fields = {m}.new_fields({capacity}); {encode} return {m}.{format}Value.{variant}(__fields);"),
        &format!("{validate} {decode} return Ok({name}({args}));"),
    ))
}

fn target<'a>(
    context: &Context<'a>,
    ty: &TypeRef,
    active: &Directions,
    at: Span,
) -> Result<(&'a StructDecl, types::Names), Diagnostic> {
    let unsupported = || invalid(at, "flatten requires a visible derived struct");
    let TypeRefKind::Path { segments } = &ty.kind else {
        return Err(unsupported());
    };
    let segment = segments.last().ok_or_else(unsupported)?;
    let mut path: Vec<_> = segments.iter().map(|s| s.name.clone()).collect();
    if let Some(import) = import_path(context.items, &path[0]) {
        path.splice(0..1, import.iter().cloned());
    }
    let name = path.pop().ok_or_else(unsupported)?;
    let mut visited = HashSet::new();
    let (decl, items) = loop {
        let items = if path.is_empty() {
            context.items
        } else {
            *context.modules.get(&path).ok_or_else(unsupported)?
        };
        if let Some(decl) = items.iter().find_map(|item| match unwrapped(item) {
            Item::Struct(d)
                if d.name == name && (path.is_empty() || matches!(item, Item::Export(_))) =>
            {
                Some(d)
            }
            _ => None,
        }) {
            break (decl, items);
        }
        // Only explicit single-name re-exports cross a module boundary.
        // Use the defining module's imports and predicates when expanding.
        if path.is_empty() || !visited.insert(path) {
            return Err(unsupported());
        }
        path = items
            .iter()
            .find_map(|item| match item {
                Item::Import(i)
                    if i.exported && i.path.len() >= 2 && i.path.last() == Some(&name) =>
                {
                    Some(i.path[..i.path.len() - 1].to_vec())
                }
                _ => None,
            })
            .ok_or_else(unsupported)?;
    };
    if decl.generics.len() != segment.args.len() {
        return Err(invalid(at, "wrong number of flatten type arguments"));
    }
    let derive = decl
        .attributes
        .iter()
        .find(|a| a.path.as_ref() == "derive")
        .ok_or_else(unsupported)?;
    let formats = Directions::parse(derive)?;
    let available = &formats[usize::from(context.format == "Toml")];
    if active.read && !available.read || active.write && !available.write {
        return Err(invalid(
            at,
            &format!(
                "flatten requires matching {} derive directions",
                context.format
            ),
        ));
    }
    Ok((decl, types::names(&path, items)))
}

struct Group<'a> {
    field: &'a FieldDecl,
    active: &'a Directions,
    input: &'a str,
    local: &'a str,
}
impl Group<'_> {
    fn ty(&self) -> &TypeRef {
        match &self.field.ty.kind {
            TypeRefKind::Optional(t) => t.as_ref(),
            _ => &self.field.ty,
        }
    }
    fn optional(&self) -> bool {
        matches!(self.field.ty.kind, TypeRefKind::Optional(_))
    }
}

pub(super) struct Leaf<'a> {
    pub ty: &'a TypeRef,
    pub span: Span,
    pub tree: &'a str,
}

impl Fields {
    fn expand(
        &mut self,
        context: &Context<'_>,
        decl: &StructDecl,
        bounds: &mut Bounds,
        receiver: &str,
        prefix: &str,
        source: &SourceMap,
    ) -> Result<String, Diagnostic> {
        // SPEC-GAP: serde-backlog.md. All flattened fields share a single
        // object, so a strict declaration validates the union of readable keys.
        self.strict |= context.directions.read && context.options.strict;
        let mut args = Vec::new();
        for (i, field) in decl.fields.iter().enumerate() {
            let opts = FieldOptions::parse(
                context.options,
                &field.attributes,
                &field.name,
                false,
                context.format,
            )?;
            let active = Directions {
                write: context.directions.write && !opts.skip_serializing,
                read: context.directions.read && !opts.skip_deserializing,
            };
            let local = format!("{prefix}_{i}");
            let input = format!("{receiver}.{}", field.name);
            if context.directions.read {
                args.push(local.clone());
            }
            if !opts.flatten {
                let automatic = Directions {
                    read: active.read && opts.hooks.decode.is_none(),
                    write: active.write && opts.hooks.encode.is_none(),
                };
                self.leaf(
                    context,
                    Leaf {
                        ty: &field.ty,
                        span: field.span,
                        tree: "tree",
                    },
                    opts,
                    &active,
                    &input,
                    &local,
                )
                .map_err(|mut error| {
                    // Reparsed type spans belong to a temporary source map.
                    if !std::ptr::eq(source, context.sm) {
                        for label in &mut error.labels {
                            if label.span == field.ty.span {
                                label.span = field.span;
                            }
                        }
                    }
                    error
                })?;
                bounds.field(&field.ty, &automatic);
                continue;
            }
            let group = Group {
                field,
                active: &active,
                input: &input,
                local: &local,
            };
            if let Some(("map", item)) = container(context.items, group.ty()) {
                self.map(context, &group, item)?;
                bounds.field(item, &active);
            } else {
                self.group(context, &group, decl.id, bounds, source)?;
            }
        }
        Ok(args.join(", "))
    }

    fn map(
        &mut self,
        context: &Context<'_>,
        group: &Group<'_>,
        item: &TypeRef,
    ) -> Result<(), Diagnostic> {
        let Group {
            field,
            active,
            input,
            local,
        } = *group;
        let optional = group.optional();
        let t = spelling(context.sm, item).to_owned();
        let m = context.module;
        let (writer, reader) = codec(context.sm, context.items, item, m, context.format, 1);
        if active.read {
            if self.map_read {
                return Err(invalid(
                    field.span,
                    "only one flattened map can receive remaining keys",
                ));
            }
            self.map_read = true;
            let kind = if optional {
                "optional_flat_map"
            } else {
                "flat_map"
            };
            writeln!(self.decode,
                "let {local} = try {m}.read_{kind}<{t}, \0>(__value, \u{1}, {reader}) else (let e) {{ return Err(e); }};"
            ).unwrap();
        }
        if active.write {
            if self.map_write {
                return Err(invalid(
                    field.span,
                    "only one flattened map can write remaining keys",
                ));
            }
            self.map_write = true;
            let check_input = input.replacen("self.", "self_value.", 1);
            let (value, candidate) = if optional {
                writeln!(self.encode, "match ({input}) {{ some(__map) => {{").unwrap();
                writeln!(self.check, "match ({check_input}) {{ some(__map) => {{").unwrap();
                ("__map", "__map")
            } else {
                (input, check_input.as_str())
            };
            writeln!(
                self.encode,
                "{m}.put_flat_map<{t}>(write __fields, {value}, {writer});"
            )
            .unwrap();
            writeln!(
                self.check,
                "if (!{m}.flat_keys_available<{t}, \0>({candidate}, \u{1})) {{ return false; }}"
            )
            .unwrap();
            if let Some(validate) = context.validator(item, 0) {
                writeln!(
                    self.check,
                    "if (!{m}.valid_map<{t}>(tree, {candidate}, {validate})) {{ return false; }}"
                )
                .unwrap();
            }
            if optional {
                self.encode.push_str("}, none => {}, }\n");
                self.check.push_str("}, none => {}, }\n");
            }
        }
        Ok(())
    }

    fn group(
        &mut self,
        context: &Context<'_>,
        group: &Group<'_>,
        owner: NodeId,
        bounds: &mut Bounds,
        source: &SourceMap,
    ) -> Result<(), Diagnostic> {
        let Group {
            field,
            active,
            input,
            local,
        } = *group;
        let optional = group.optional();
        let ty = group.ty();
        let (child, names) = target(context, ty, active, field.span)?;
        if child.id == owner || self.stack.iter().any(|(id, _)| *id == child.id) {
            return Err(invalid(field.span, "recursive flatten expansion"));
        }
        // Distinct acyclic paths can also grow exponentially, even
        // when every leaf is skipped and no name collision is possible.
        if self.stack.len() >= 64 || self.expansions >= 4096 {
            return Err(invalid(field.span, "flatten expansion limit exceeded"));
        }
        self.expansions += 1;
        self.stack.push((owner, field.span));
        let options = Options::parse(&child.attributes)?;
        let instance = types::instantiate(source, context.sm, child, ty, names)?;
        let (sm, body) = match &instance {
            Some((sm, body)) => (sm, body),
            None => (source, child),
        };
        let nested = Context {
            sm,
            options: &options,
            directions: active,
            ..*context
        };
        let start = self.readable.len();
        let before = self.decode.len();
        let receiver = if optional && active.write {
            writeln!(
                self.encode,
                "match ({input}) {{ some(__present{local}) => {{"
            )
            .unwrap();
            format!("__present{local}")
        } else {
            input.to_owned()
        };
        let had_map = self.map_read;
        let check_start = self.check.len();
        let parts = self.expand(&nested, body, bounds, &receiver, local, source)?;
        self.stack.pop();
        if optional && active.write {
            self.encode.push_str("}, none => {}, }\n");
            if self.check.len() > check_start {
                let child = self.check.split_off(check_start);
                let check_input = input.replacen("self.", "self_value.", 1);
                writeln!(self.check, "match ({check_input}) {{ some(__present{local}) => {{ {child} }}, none => {{}}, }}").unwrap();
            }
        }
        if active.read {
            let name = spelling(context.sm, ty);
            if optional {
                let keys = &self.readable[start..];
                let catches = !had_map && self.map_read;
                if keys.is_empty() && !catches {
                    return Err(invalid(
                        field.span,
                        "optional flatten requires a readable field",
                    ));
                }
                let get = self.decode.split_off(before);
                let m = context.module;
                let mut conditions = Vec::new();
                if catches {
                    self.needs_presence = true;
                    conditions.push("__extras".to_owned());
                }
                if !keys.is_empty() {
                    conditions.push(format!(
                        "{m}.has_flat_key<{}>(__value, {keys:?})",
                        keys.len()
                    ));
                }
                let present = conditions.join(" || ");
                writeln!(
                    self.decode,
                    "let {local}: {name}? = if ({present}) {{
                    {get}
                    let __yes{local}: {name}? = {name}({parts});
                    __yes{local}
                }} else {{ none }};"
                )
                .unwrap();
            } else {
                writeln!(self.decode, "let {local} = {name}({parts});").unwrap();
            }
        }
        Ok(())
    }

    pub(super) fn leaf(
        &mut self,
        context: &Context<'_>,
        field: Leaf<'_>,
        opts: FieldOptions,
        active: &Directions,
        input: &str,
        local: &str,
    ) -> Result<(), Diagnostic> {
        let FieldOptions {
            key,
            aliases,
            fallback,
            hooks,
            skip_serializing_if,
            ..
        } = opts;
        // Anchor a conflict on the wrapper in the enclosing struct. This
        // distinguishes even two expansions of the same child declaration.
        let at = self.stack.first().map_or(field.span, |&(_, span)| span);
        if active.write {
            if let Some(first) = self.output.insert(key.clone(), at) {
                return Err(
                    invalid(at, &format!("duplicate serialized field name {key:?}"))
                        .with_secondary(first),
                );
            }
        }
        if active.read {
            for external in std::iter::once(&key).chain(&aliases) {
                self.readable.push(external.clone());
                if let Some(first) = self.input.insert(external.clone(), at) {
                    return Err(invalid(
                        at,
                        &format!("duplicate serialized field name or alias {external:?}"),
                    )
                    .with_secondary(first));
                }
            }
        } else if context.directions.read {
            let t = spelling(context.sm, field.ty);
            let init = skipped_init(context.sm, context.items, field.ty, fallback.as_ref())?;
            writeln!(self.decode, "let {local}: {t} = {init};").unwrap();
        }
        if !active.read && !active.write {
            return Ok(());
        }
        let (put, get) = context.field(
            field.ty,
            &key,
            &aliases,
            input,
            local,
            FieldCodec {
                fallback,
                hooks: &hooks,
            },
        )?;
        if active.write && hooks.encode.is_none() {
            context.check_field(
                field.tree,
                field.ty,
                &key,
                &input.replacen("self.", "self_value.", 1),
                &mut self.check,
            );
        }
        if active.write {
            if let Some(predicate) = skip_serializing_if {
                // A predicate must not be able to mutate or move the field.
                writeln!(self.encode, "let read __candidate{local} = {input}; if (!{predicate}(__candidate{local})) {{ {put} }}").unwrap();
            } else {
                self.encode.push_str(&put);
            }
        }
        if active.read {
            self.decode.push_str(&get);
        }
        Ok(())
    }
}
