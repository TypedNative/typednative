//! CSV has a single flat header, shared by all records in a stream.
use super::*;

pub(super) fn methods(context: &Context<'_>, item: &Item, at: Span) -> Result<String, Diagnostic> {
    let Item::Struct(decl) = item else {
        return Err(invalid(at, "CSV requires a flat struct"));
    };
    if !decl.generics.is_empty() || context.options.strict {
        return Err(invalid(
            at,
            "CSV requires a concrete struct without deny_unknown_fields",
        ));
    }
    let m = context.module;
    let name = &decl.name;
    let mut names = HashSet::new();
    let (mut labels, mut values, mut reads) = (String::new(), String::new(), String::new());
    let mut aliases = String::new();
    let mut quotes = String::new();
    let mut args = Vec::new();
    for (i, field) in decl.fields.iter().enumerate() {
        let opts = FieldOptions::parse(
            context.options,
            &field.attributes,
            &field.name,
            false,
            "Csv",
        )?;
        let key = &opts.key;
        if opts.flatten
            || opts.skip_serializing
            || opts.skip_deserializing
            || opts.skip_serializing_if.is_some()
            || opts.hooks.encode.is_some()
            || opts.hooks.decode.is_some()
        {
            return Err(invalid(
                field.span,
                "CSV fields support rename, alias and defaults",
            ));
        }
        let input_names = opts.aliases.iter().filter(|_| context.directions.read);
        for label in std::iter::once(key).chain(input_names) {
            if label.trim_matches([' ', '\t', '\r', '\n']).is_empty()
                || !names.insert(label.clone())
            {
                return Err(invalid(
                    field.span,
                    &format!("empty or duplicate CSV header or alias {label:?}"),
                ));
            }
        }
        let (base, optional) = match &field.ty.kind {
            TypeRefKind::Optional(inner) => (inner.as_ref(), true),
            _ => (&field.ty, false),
        };
        if matches!(
            base.kind,
            TypeRefKind::Optional(_) | TypeRefKind::Array { .. }
        ) {
            return Err(invalid(field.span, "CSV requires a single cell per field"));
        }
        let ty = spelling(context.sm, base);
        let put = if optional { "put_optional" } else { "put" };
        writeln!(labels, "{m}.label(write __row, {key:?});").unwrap();
        writeln!(values, "{m}.{put}<{ty}>(write __row, self.{});", field.name).unwrap();
        if optional {
            writeln!(
                quotes,
                "if (__column == {i}) {{ match (self.{}) {{
                some(_) => {{ return true; }}, none => {{ return false; }},
            }} }}",
                field.name
            )
            .unwrap();
        }
        if !context.directions.read {
            continue;
        }
        if !opts.aliases.is_empty() {
            writeln!(
                aliases,
                "try {m}.bind_aliases<{}>(write __header, {key:?}, {:?}) else return;",
                opts.aliases.len(),
                opts.aliases
            )
            .unwrap();
        }
        let getter = if optional { "optional_as" } else { "value_as" };
        let read = format!("try {m}.{getter}<{ty}>(__row, {key:?}) else return");
        if let Some(fallback) = &opts.fallback {
            let declared = spelling(context.sm, &field.ty);
            let init = if optional && matches!(fallback, Fallback::Default) {
                format!("let __fallback: {declared} = none; __fallback")
            } else {
                let value = skipped_init(context.sm, context.items, base, Some(fallback))?;
                // Coerce literals to the cell type before optional promotion,
                // especially for string -> alloc.string.String -> String?.
                if optional && matches!(fallback, Fallback::Literal(_)) {
                    format!(
                        "let __base: {ty} = {value}; let __fallback: {declared} = __base; __fallback"
                    )
                } else {
                    format!("let __fallback: {declared} = {value}; __fallback")
                }
            };
            writeln!(
                reads,
                "let __v{i}: {declared} = if (__row.cell_state({key:?}) is .Missing) {{
                {init}
            }} else {{ let __provided = {read}; __provided }};"
            )
            .unwrap();
        } else {
            writeln!(reads, "let __v{i} = {read};").unwrap();
        }
        args.push(format!("__v{i}"));
    }
    let mut body = String::new();
    if context.directions.write {
        write!(body, "function csv_header(): {m}.CsvRow {{ let __row = {m}.row(); {labels} return __row; }}
            function to_csv(read self): {m}.CsvRow {{ let __row = {m}.row(); {values} return __row; }}").unwrap();
        if !quotes.is_empty() {
            writeln!(body, "function quote_empty(read self, __column: usize): bool {{ {quotes} return false; }}").unwrap();
        }
    }
    if context.directions.read {
        if !aliases.is_empty() {
            writeln!(body, "function prepare_header(write __header: {m}.CsvRow): Result<void, {m}.FieldError> {{
                {aliases} return Ok(());
            }}").unwrap();
        }
        write!(
            body,
            "function from_csv(read __row: {m}.Row): Result<Self, {m}.FieldError> {{
            {reads} return Ok({name}({})); }}",
            args.join(", ")
        )
        .unwrap();
    }
    Ok(body)
}
