//! Wire layouts for enum derives. Every payload keeps the ordinary field
//! codec, including aliases, collection layers and borrowed validation.
use super::*;

pub(super) fn enum_methods(
    context: &Context<'_>,
    d: &EnumDecl,
    bounds: &mut Bounds,
    suffix: &str,
    variant: &str,
) -> Result<String, Diagnostic> {
    let m = context.module;
    let format = context.format;
    let name = type_name(&d.name, &d.generics);
    let mut encode = String::new();
    let mut decode = String::new();
    let opts = context.options;
    let tag_key = opts.tag.unwrap_or("variant");
    let internal = !opts.external && !opts.untagged && opts.content.is_none();
    let mut tags = HashSet::new();
    let mut checks = String::new();
    let mut needs_check = false;
    for (idx, v) in d.variants.iter().enumerate() {
        let tag = &v.name;
        let FieldOptions {
            key: wire, aliases, ..
        } = FieldOptions::parse(context.options, &v.attributes, tag, true, format)?;
        let mut conditions = Vec::new();
        for external in std::iter::once(&wire).chain(&aliases) {
            if !tags.insert(external.clone()) {
                return Err(invalid(
                    v.span,
                    "duplicate serialized variant name or alias",
                ));
            }
            conditions.push(format!("{m}.variant_is(__tag, {external:?})"));
        }
        let condition = conditions.join(" || ");
        let mut fields = fields::Fields::default();
        let mut bindings = Vec::new();
        let mut values = Vec::new();
        let tree = if opts.external || opts.content.is_some() {
            "__payload"
        } else {
            "tree"
        };
        for (i, ty) in v.payload.iter().enumerate() {
            let local = format!("__p{i}");
            let (key, attrs) = if let Some(names) = &v.field_names {
                let k = &names[i];
                bindings.push(format!("{k}: let {local}"));
                values.push(format!("{k}: {local}"));
                (k.to_string(), v.field_attributes[i].as_slice())
            } else {
                bindings.push(format!("let {local}"));
                values.push(local.clone());
                (format!("value{i}"), &[][..])
            };
            let mut policy = FieldOptions::parse(opts, attrs, &key, false, format)?;
            if v.field_names.is_none() {
                policy.key = key;
            }
            let span = attrs.first().map_or(ty.span, |a| a.span);
            if policy.flatten {
                return Err(invalid(span, "flatten requires a struct field"));
            }
            let active = Directions {
                write: context.directions.write && !policy.skip_serializing,
                read: context.directions.read && !policy.skip_deserializing,
            };
            if internal
                && (((active.read || active.write) && policy.key == tag_key)
                    || (active.read && policy.aliases.iter().any(|alias| alias == tag_key)))
            {
                return Err(invalid(
                    span,
                    "field name or alias is reserved for the enum tag",
                ));
            }
            bounds.field(
                ty,
                &Directions {
                    write: active.write && policy.hooks.encode.is_none(),
                    read: active.read && policy.hooks.decode.is_none(),
                },
            );
            fields.leaf(
                context,
                fields::Leaf { ty, span, tree },
                policy,
                &active,
                &local,
                &local,
            )?;
        }
        if internal {
            fields.input.insert(tag_key.to_owned(), v.span);
        }
        let capacity = fields.output.len() + usize::from(internal);
        let validate = if opts.strict {
            Options::validation(m, true, fields.input.keys())
        } else {
            Options::validation(m, false, std::iter::empty())
        };
        let fields::Fields {
            encode: put,
            decode: get,
            mut check,
            ..
        } = fields;
        let args = |parts: Vec<String>| {
            let body = parts.join(", ");
            if v.field_names.is_some() {
                format!(" {{ {body} }}")
            } else if parts.is_empty() {
                String::new()
            } else {
                format!("({body})")
            }
        };
        needs_check |= !check.is_empty();
        let pattern = args(bindings);
        if !check.is_empty() && (opts.external || opts.content.is_some()) {
            let offset = usize::from(opts.content.is_some());
            check = format!("match (tree) {{ .{variant}(__wrapper) => {{ let __entries = {m}.variant_entries(__wrapper); if (__entries.len() <= {offset}) {{ return false; }} let read __payload = __entries[{offset}].value; {check} }}, _ => {{ return false; }}, }}");
        }
        writeln!(checks, ".{tag}{pattern} => {{ {check} }},").unwrap();

        let payload = format!("{m}.{format}Value.{variant}(__fields)");
        let constructor = format!("{name}.{tag}{}", args(values));
        let body = format!("{validate} {get} return Ok({constructor});");
        let build = if internal {
            format!("let __fields = {m}.tagged_fields({tag_key:?}, {wire:?}, {}); {put} return {payload};", capacity)
        } else {
            let fields = format!("let __fields = {m}.new_fields({}); {put}", capacity);
            if opts.untagged {
                format!("{fields} return {payload};")
            } else {
                let (wrapper, slot) = match opts.content {
                    Some(key) => (format!("{m}.tagged_fields({tag_key:?}, {wire:?}, 2)"), key),
                    None => (format!("{m}.new_fields(1)"), wire.as_str()),
                };
                format!(
                    "{fields} let __wrapper = {wrapper};
                    {m}.put_value(write __wrapper, {slot:?}, {payload});
                    return {m}.{format}Value.{variant}(__wrapper);"
                )
            }
        };
        writeln!(encode, ".{tag}{pattern} => {{ {build} }},").unwrap();
        if internal {
            writeln!(decode, "if ({condition}) {{ {body} }}").unwrap();
        } else {
            let attempt = format!("(read __value: {m}.{format}Value) => {{ {body} }}");
            if opts.untagged {
                let previous = if idx == 0 {
                    "none".to_owned()
                } else {
                    format!("move __choice{idx}")
                };
                writeln!(decode, "let __choice{} = try {m}.try_variant<{name}>(__root, {previous}, {attempt}) else (let e) {{ return Err(e); }};",idx+1).unwrap();
            } else {
                let slot = if let Some(content) = opts.content {
                    format!("{content:?}")
                } else {
                    format!("try {m}.select_key<{}>(__root, {wire:?}, {aliases:?}) else (let e) {{ return Err(e); }}",aliases.len())
                };
                writeln!(
                    decode,
                    "if ({condition}) {{
                    let __slot = {slot};
                    return {m}.read_required<{name}>(__root, __slot, {wire:?}, {attempt});
                }}"
                )
                .unwrap();
            }
        }
    }
    let decode = if opts.untagged {
        format!("{decode} let __chosen = try __choice{} else {{ return Err({m}.unmatched_variant()); }}; return Ok(__chosen);", d.variants.len())
    } else {
        let read = if opts.external {
            format!("{m}.external_tag(__root)")
        } else if let Some(content) = opts.content {
            if opts.strict {
                decode = format!("try {m}.validate_keys<2>(__root, [{tag_key:?},{content:?}],true) else (let e) {{ return Err(e); }}; {decode}");
            }
            format!("{m}.read_discriminant(__root, {tag_key:?})")
        } else {
            format!("{m}.read_discriminant(__value, {tag_key:?})")
        };
        let unknown = if opts.external {
            format!("{m}.unmatched_variant()")
        } else {
            format!("{m}.unknown_discriminant({tag_key:?})")
        };
        format!("let __tag = try {read} else (let e) {{ return Err(e); }}; {decode} return Err({unknown});")
    };
    let validate = if needs_check {
        validation_methods(
            context,
            suffix,
            &name,
            &format!("match (self_value) {{ {checks} }}"),
        )
    } else {
        String::new()
    };
    Ok(validate
        + &methods(
            context,
            &name,
            suffix,
            &format!("match (self) {{ {encode} }}"),
            &decode,
        ))
}
