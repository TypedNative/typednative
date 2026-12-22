//! Item and statement printing (pure move from `lib.rs`).

use ast::*;

use super::expr::binop_str;
use super::Printer;

impl Printer {
    pub(crate) fn print_item(&mut self, item: &Item) {
        match item {
            Item::Struct(decl) => self.print_struct(decl),
            Item::Enum(decl) => self.print_enum(decl),
            Item::Fn(decl) => self.print_fn(decl),
            Item::Class(decl) => self.print_class(decl),
            Item::Distinct(decl) => {
                self.print_attributes(&decl.attributes);
                self.write(&format!("distinct {} = ", decl.name));
                self.print_type(&decl.base);
                self.write(";");
            }
            Item::Interface(decl) => self.print_interface(decl),
            Item::Extend(decl) => self.print_extend(decl),
            Item::Implements(decl) => self.print_implements(decl),
            Item::Overload(decl) => self.print_overload(decl),
            Item::TypeAlias(decl) => {
                self.write(&format!("type {} = ", decl.name));
                self.print_type(&decl.ty);
                self.write(";");
            }
            Item::ItemWhen(decl) => {
                self.print_attributes(&decl.attrs);
                for (index, (predicate, items, span)) in decl.arms.iter().enumerate() {
                    if index == 0 {
                        self.write("when (");
                    } else {
                        self.write(" else when (");
                    }
                    self.print_predicate(predicate);
                    self.write(") ");
                    self.print_item_block(items, *span);
                }
                if let Some((items, span)) = &decl.else_items {
                    self.write(" else ");
                    self.print_item_block(items, *span);
                }
            }
            Item::ForType(decl) => {
                self.print_attributes(&decl.attrs);
                self.write("for type ");
                self.write(&decl.binding);
                self.write(" of ");
                self.print_for_type_domain(&decl.types, decl.domain);
                self.write(" ");
                self.print_item_block(&decl.body, decl.body_span);
            }
            Item::TypePredicate(decl) => {
                self.write(&format!("type predicate {}", decl.name));
                self.print_generics(&decl.generics);
                self.write(" = ");
                self.print_predicate(&decl.formula);
                self.write(";");
            }
            Item::Const(decl) => {
                self.print_attributes(&decl.attributes);
                self.write(&format!("const {}", decl.name));
                if let Some(ty) = &decl.ty {
                    self.write(": ");
                    self.print_type(ty);
                }
                if let Some(init) = &decl.init {
                    self.write(" = ");
                    self.print_expr(init, 0);
                }
                self.write(";");
            }
            Item::Global(decl) => {
                self.print_attributes(&decl.attributes);
                if let Some(abi) = decl.extern_abi {
                    self.write("extern(");
                    self.write(match abi {
                        ExternAbi::C => "C",
                        ExternAbi::Native => "native",
                        ExternAbi::Public => "public",
                    });
                    self.write(") ");
                }
                self.write(&format!("let {}", decl.name));
                if let Some(ty) = &decl.ty {
                    self.write(": ");
                    self.print_type(ty);
                }
                if let Some(init) = &decl.init {
                    self.write(" = ");
                    self.print_expr(init, 0);
                }
                self.write(";");
            }
            Item::BuildInput(decl) => {
                self.write(&format!("build input {} = ", decl.name));
                match &decl.capability {
                    BuildCapability::ItemsWithAttribute { attr, .. } => {
                        self.write(&format!("items_with_attribute(@{attr})"));
                    }
                    BuildCapability::File { path, .. } => {
                        self.write(&format!("file(\"{path}\")"));
                    }
                    BuildCapability::Other { name, .. } => self.write(name.as_ref()),
                }
                self.write(";");
            }
            Item::BuildGenerator(decl) => {
                self.write(&format!("build generator {}(", decl.name));
                for (i, input) in decl.inputs.iter().enumerate() {
                    if i > 0 {
                        self.write(", ");
                    }
                    self.write(input.as_ref());
                }
                self.write(") {");
                for item in &decl.body {
                    self.write(" ");
                    self.print_item(item);
                }
                self.write("}");
            }
            Item::Import(decl) => {
                // S22: a re-export keeps its `export` prefix.
                if decl.exported {
                    self.write("export ");
                }
                self.write("import ");
                for (i, segment) in decl.path.iter().enumerate() {
                    if i > 0 {
                        self.write(".");
                    }
                    self.write(segment);
                }
                if let Some(alias) = &decl.alias {
                    self.write(" as ");
                    self.write(alias);
                }
                self.write(";");
            }
            Item::CImport(decl) => {
                self.write("import c \"");
                self.write(&decl.header.replace('\\', "\\\\").replace('"', "\\\""));
                self.write("\" as ");
                self.write(&decl.alias);
                self.write(";");
            }
            Item::Export(decl) => {
                // The source grammar puts the attributes **before** the
                // wrapper (`@marker export struct S {}`); printing
                // `export @marker struct` does not re-parse (A29-02).
                self.print_item_attributes_before_wrapper(&decl.item, "export");
            }
            Item::Internal(decl) => {
                self.print_item_attributes_before_wrapper(&decl.item, "internal");
            }
        }
    }

    pub(crate) fn print_predicate(&mut self, expr: &PredicateExpr) {
        match expr {
            PredicateExpr::Property { ty, name, .. } => {
                self.print_type(ty);
                self.write(&format!(".{name}"));
            }
            PredicateExpr::Literal { value, .. } => {
                self.write(if *value { "true" } else { "false" });
            }
            PredicateExpr::Not(inner, _) => {
                self.write("!");
                self.print_predicate(inner);
            }
            PredicateExpr::And(a, b, _) => {
                self.print_predicate(a);
                self.write(" && ");
                self.print_predicate(b);
            }
            PredicateExpr::Or(a, b, _) => {
                self.print_predicate(a);
                self.write(" || ");
                self.print_predicate(b);
            }
            PredicateExpr::Paren(inner, _) => {
                self.write("(");
                self.print_predicate(inner);
                self.write(")");
            }
            PredicateExpr::Compare {
                ty,
                prop,
                op,
                value,
                ..
            } => {
                self.print_type(ty);
                self.write(&format!(".{prop} {} {value}", binop_str(*op)));
            }
            PredicateExpr::Satisfies { ty, iface, .. } => {
                self.print_type(ty);
                self.write(".Implements(");
                self.print_type(iface);
                self.write(")");
            }
            // Phase 54 §2.4: a const comparison (`N > 0`, `R == C`).
            PredicateExpr::ConstCompare {
                left, op, right, ..
            } => {
                self.print_type(left);
                self.write(&format!(" {} ", binop_str(*op)));
                self.print_type(right);
            }
            PredicateExpr::Target {
                fact, op, value, ..
            } => {
                let literal = match value {
                    TargetOperand::Int(number) => number.to_string(),
                    TargetOperand::Str(text) => format!("{text:?}"),
                };
                self.write(&format!("target.{fact} {} {literal}", binop_str(*op)));
            }
            PredicateExpr::Apply { name, args, .. } => {
                self.write(name.as_ref());
                if !args.is_empty() {
                    self.write("<");
                    for (i, arg) in args.iter().enumerate() {
                        if i > 0 {
                            self.write(", ");
                        }
                        self.print_type(arg);
                    }
                    self.write(">");
                }
            }
        }
    }

    pub(crate) fn print_generics(&mut self, generics: &[GenericParam]) {
        if generics.is_empty() {
            return;
        }
        self.write("<");
        for (i, param) in generics.iter().enumerate() {
            if i > 0 {
                self.write(", ");
            }
            if param.const_ty.is_some() {
                self.write("const ");
            }
            if param.is_pack {
                self.write("...");
            }
            self.write(&param.name);
            if let Some(ty) = &param.const_ty {
                self.write(": ");
                self.print_type(ty);
            } else if !param.bounds.is_empty() {
                self.write(": ");
                for (j, bound) in param.bounds.iter().enumerate() {
                    if j > 0 {
                        self.write(" + ");
                    }
                    self.print_type(bound);
                }
            }
        }
        self.write(">");
    }

    pub(crate) fn print_class(&mut self, decl: &ClassDecl) {
        self.print_attributes(&decl.attributes);
        self.write("class ");
        self.write(&decl.name);
        self.print_generics(&decl.generics);
        if let Some(base) = &decl.base {
            self.write(" extends ");
            self.print_type(base);
        }
        if !decl.interfaces.is_empty() {
            self.write(" implements ");
            for (i, iface) in decl.interfaces.iter().enumerate() {
                if i > 0 {
                    self.write(", ");
                }
                self.print_type(iface);
            }
        }
        if decl.members.is_empty() {
            self.write(" {}");
            return;
        }
        self.write(" {");
        self.indent += 1;
        self.note_emitted(decl.span.lo.0);
        for member in &decl.members {
            let span = match member {
                ClassMember::Field(field) => field.span,
                ClassMember::Method(method) => method.span,
            };
            self.begin_construct(span.lo.0, false);
            match member {
                ClassMember::Field(field) => {
                    self.print_attributes(&field.attributes);
                    self.write(&format!("{}: ", field.name));
                    self.print_type(&field.ty);
                    self.write(",");
                }
                ClassMember::Method(method) => self.print_method(method),
            }
            self.flush_trailing(span.hi.0);
            self.note_emitted(span.hi.0);
        }
        self.flush_leading_comments(decl.span.hi.0, false);
        self.indent -= 1;
        self.start_line(decl.span.hi.0, false);
        self.write("}");
    }

    pub(crate) fn print_interface(&mut self, decl: &InterfaceDecl) {
        self.write("interface ");
        self.write(&decl.name);
        self.print_generics(&decl.generics);
        if !decl.supers.is_empty() {
            self.write(" extends ");
            for (i, sup) in decl.supers.iter().enumerate() {
                if i > 0 {
                    self.write(", ");
                }
                self.print_type(sup);
            }
        }
        if decl.methods.is_empty() {
            self.write(" {}");
            return;
        }
        self.write(" {");
        self.indent += 1;
        self.note_emitted(decl.span.lo.0);
        for method in &decl.methods {
            self.begin_construct(method.span.lo.0, false);
            self.print_method(method);
            self.flush_trailing(method.span.hi.0);
            self.note_emitted(method.span.hi.0);
        }
        self.flush_leading_comments(decl.span.hi.0, false);
        self.indent -= 1;
        self.start_line(decl.span.hi.0, false);
        self.write("}");
    }

    pub(crate) fn print_extend(&mut self, decl: &ExtendBlock) {
        self.write("extension");
        self.print_generics(&decl.generics);
        self.write(" ");
        if let Some(name) = &decl.name {
            self.write(name);
            self.write(" for ");
        }
        self.print_type(&decl.target);
        if let Some(clause) = &decl.where_clause {
            self.write(" where ");
            self.print_predicate(clause);
        }
        self.write(" {");
        self.indent += 1;
        self.note_emitted(decl.span.lo.0);
        for method in &decl.methods {
            self.begin_construct(method.span.lo.0, false);
            self.print_method(method);
            self.flush_trailing(method.span.hi.0);
            self.note_emitted(method.span.hi.0);
        }
        self.flush_leading_comments(decl.span.hi.0, false);
        self.indent -= 1;
        self.start_line(decl.span.hi.0, false);
        self.write("}");
    }

    pub(crate) fn print_implements(&mut self, decl: &ImplementsDecl) {
        self.print_type(&decl.ty);
        self.write(" implements ");
        for (i, iface) in decl.interfaces.iter().enumerate() {
            if i > 0 {
                self.write(", ");
            }
            self.print_type(iface);
        }
        self.write(" {");
        self.indent += 1;
        self.note_emitted(decl.span.lo.0);
        for method in &decl.methods {
            self.begin_construct(method.span.lo.0, false);
            self.print_method(method);
            self.flush_trailing(method.span.hi.0);
            self.note_emitted(method.span.hi.0);
        }
        self.flush_leading_comments(decl.span.hi.0, false);
        self.indent -= 1;
        self.start_line(decl.span.hi.0, false);
        self.write("}");
    }

    pub(crate) fn print_overload(&mut self, decl: &OverloadDecl) {
        self.write("function ");
        self.write(&decl.name);
        self.write(" = overload { ");
        for (i, (member, _)) in decl.members.iter().enumerate() {
            if i > 0 {
                self.write(", ");
            }
            self.write(member);
        }
        self.write(" };");
    }

    pub(crate) fn print_method(&mut self, method: &MethodDecl) {
        self.print_attributes(&method.attributes);
        // CR-pretty-03: `trusted` is load-bearing (it gates `--deny-trusted`
        // builds), so the formatter must not drop it.
        if method.is_trusted {
            self.write("trusted ");
        }
        if method.is_virtual {
            self.write("virtual ");
        }
        if method.is_override {
            self.write("override ");
        }
        if method.is_async {
            self.write("async ");
        }
        self.write("function ");
        self.write(&method.name);
        self.print_generics(&method.generics);
        self.write("(");
        for (i, param) in method.params.iter().enumerate() {
            if i > 0 {
                self.write(", ");
            }
            self.print_param(param);
        }
        self.write(")");
        if let Some(ret) = &method.ret {
            self.write(": ");
            if let Some(access) = method.ret_access {
                self.write(access_str(access));
                self.write(" ");
            }
            self.print_type(ret);
        }
        if let Some(clause) = &method.where_clause {
            self.write(" where ");
            self.print_predicate(clause);
        }
        match &method.body {
            Some(block) => {
                self.write(" ");
                self.print_block(block);
            }
            None => self.write(";"),
        }
    }

    pub(crate) fn print_struct(&mut self, decl: &StructDecl) {
        self.print_attributes(&decl.attributes);
        self.write(&format!("struct {}", decl.name));
        self.print_generics(&decl.generics);
        if decl.fields.is_empty() && decl.methods.is_empty() {
            self.write(" {}");
            return;
        }
        self.write(" {");
        self.indent += 1;
        self.note_emitted(decl.span.lo.0);
        for field in &decl.fields {
            self.begin_construct(field.span.lo.0, false);
            self.print_attributes(&field.attributes);
            self.write(&format!("{}: ", field.name));
            self.print_type(&field.ty);
            self.write(",");
            self.flush_trailing(field.span.hi.0);
            self.note_emitted(field.span.hi.0);
        }
        // S21: the body's `function` members stay where they were written.
        for method in &decl.methods {
            self.begin_construct(method.span.lo.0, false);
            self.print_method(method);
            self.flush_trailing(method.span.hi.0);
            self.note_emitted(method.span.hi.0);
        }
        self.flush_leading_comments(decl.span.hi.0, false);
        self.indent -= 1;
        self.start_line(decl.span.hi.0, false);
        self.write("}");
    }

    /// Prints an `export`/`internal`-wrapped item: its attributes first, then
    /// the wrapper keyword, then the item without them.
    ///
    /// A29-02: the wrapper is printed outside the item's own printer, so an
    /// item that carries attributes (`@marker export struct S {}`) used to come
    /// back as `export @marker struct S {}`, which the parser rejects.
    fn print_item_attributes_before_wrapper(&mut self, item: &Item, wrapper: &str) {
        self.print_attributes(item_attributes(item));
        let mut inner = item.clone();
        clear_item_attributes(&mut inner);
        self.write(wrapper);
        self.write(" ");
        self.print_item(&inner);
    }

    /// Writes each declaration attribute as `@name`/`@name(args) ` in source
    /// order. The Phase 46/Phase 49 `@repr(iN|uN)` enum representation is
    /// ABI-significant, so dropping it here would silently change the ABI on
    /// `tn fmt`; enum declarations emit their attributes (Phase 46).
    pub(crate) fn print_attributes(&mut self, attrs: &[Attribute]) {
        for attr in attrs {
            self.write("@");
            self.write(&attr.path);
            if !attr.args.is_empty() {
                self.write("(");
                for (index, arg) in attr.args.iter().enumerate() {
                    if index > 0 {
                        self.write(", ");
                    }
                    self.print_attribute_arg(arg);
                }
                self.write(")");
            }
            self.write(" ");
        }
    }

    fn print_attribute_arg(&mut self, arg: &AttributeArg) {
        match arg {
            AttributeArg::Positional(value) => self.print_const_value(value),
            AttributeArg::Named { name, value } => {
                self.write(name);
                self.write(" = ");
                self.print_const_value(value);
            }
        }
    }

    fn print_const_value(&mut self, value: &ConstValue) {
        match value {
            ConstValue::Bool(b) => self.write(if *b { "true" } else { "false" }),
            ConstValue::Int(i) => self.write(&i.to_string()),
            ConstValue::Float(f) => self.write(&format!("{f}")),
            ConstValue::Str(s) => {
                let escaped = super::expr::escape_string(s);
                self.write(&escaped);
            }
            ConstValue::Symbol(s) => self.write(s),
            ConstValue::Type(t) => self.print_type(t),
        }
    }

    pub(crate) fn print_enum(&mut self, decl: &EnumDecl) {
        self.print_attributes(&decl.attributes);
        self.write(&format!("enum {}", decl.name));
        if decl.variants.is_empty() {
            self.write(" {}");
            return;
        }
        self.write(" {");
        self.indent += 1;
        self.note_emitted(decl.span.lo.0);
        for variant in &decl.variants {
            self.begin_construct(variant.span.lo.0, false);
            self.print_variant(variant);
            self.write(",");
            self.flush_trailing(variant.span.hi.0);
            self.note_emitted(variant.span.hi.0);
        }
        self.flush_leading_comments(decl.span.hi.0, false);
        self.indent -= 1;
        self.start_line(decl.span.hi.0, false);
        self.write("}");
    }

    pub(crate) fn print_variant(&mut self, variant: &VariantDecl) {
        self.print_attributes(&variant.attributes);
        self.write(&variant.name);
        if let Some(names) = &variant.field_names {
            self.write(" { ");
            for (i, (name, ty)) in names.iter().zip(&variant.payload).enumerate() {
                if i > 0 {
                    self.write(", ");
                }
                self.print_attributes(&variant.field_attributes[i]);
                self.write(name);
                self.write(": ");
                self.print_type(ty);
            }
            self.write(" }");
        } else if !variant.payload.is_empty() {
            self.write("(");
            for (i, ty) in variant.payload.iter().enumerate() {
                if i > 0 {
                    self.write(", ");
                }
                self.print_type(ty);
            }
            self.write(")");
        }
    }

    pub(crate) fn print_fn(&mut self, decl: &FnDecl) {
        self.print_attributes(&decl.attributes);
        // CR-pretty-03: keep the load-bearing modifiers (`--deny-trusted`
        // audits `trusted`; `async` carries the suspension contract). The
        // printer uses the canonical order: trusted, async, meta.
        if decl.is_trusted {
            self.write("trusted ");
        }
        if decl.is_async {
            self.write("async ");
        }
        if decl.is_meta {
            self.write("meta ");
        }
        if let Some(abi) = decl.extern_abi {
            self.write("extern(");
            self.write(match abi {
                ExternAbi::C => "C",
                ExternAbi::Native => "native",
                ExternAbi::Public => "public",
            });
            self.write(") ");
        }
        self.write("function ");
        self.write(&decl.name);
        self.print_generics(&decl.generics);
        self.write("(");
        for (i, param) in decl.params.iter().enumerate() {
            if i > 0 {
                self.write(", ");
            }
            self.print_param(param);
        }
        self.write(")");
        if let Some(ret) = &decl.ret {
            self.write(": ");
            if let Some(access) = decl.ret_access {
                self.write(access_str(access));
                self.write(" ");
            }
            self.print_type(ret);
        }
        for clause in &decl.contract {
            self.write(" ");
            self.write(match clause.kind {
                ContractKind::Requires => "requires",
                ContractKind::Ensures => "ensures",
            });
            self.write(" ");
            self.write(&clause.pred.name);
            self.write(" is ");
            self.write(clause.pred.state.as_str());
        }
        if decl.has_body {
            self.write(" ");
            self.print_block(&decl.body);
        } else {
            self.write(";");
        }
    }

    pub(crate) fn print_param(&mut self, param: &Param) {
        if let Some(storage) = param.storage {
            self.write(storage_str(storage));
            self.write(" ");
        }
        if let Some(access) = param.access {
            self.write(access_str(access));
            self.write(" ");
        }
        self.write(&param.name);
        for field in &param.path {
            self.write(".");
            self.write(field);
        }
        // An inferred closure parameter has no written type (`TypeRefKind::
        // Error`); printing `: <error>` would make the formatter's output
        // unparseable and non-idempotent (P29.6.1). A declared parameter always
        // carries a real type.
        if !matches!(param.ty.kind, TypeRefKind::Error) {
            self.write(": ");
            self.print_type(&param.ty);
        }
    }

    // -- types -------------------------------------------------------------

    pub(crate) fn print_type(&mut self, ty: &TypeRef) {
        match &ty.kind {
            TypeRefKind::Path { segments } => {
                for (i, segment) in segments.iter().enumerate() {
                    if i > 0 {
                        // Design registry A2 / design-alignment §19: `.` is the
                        // only path/member separator; TypedNative has no `::`.
                        self.write(".");
                    }
                    self.write(&segment.name);
                    if !segment.args.is_empty() {
                        self.write("<");
                        for (j, arg) in segment.args.iter().enumerate() {
                            if j > 0 {
                                self.write(", ");
                            }
                            self.print_type(arg);
                        }
                        self.write(">");
                    }
                }
            }
            TypeRefKind::Tuple(elems) => {
                if elems.is_empty() {
                    self.write("()");
                } else {
                    self.write("(");
                    for (i, elem) in elems.iter().enumerate() {
                        if i > 0 {
                            self.write(", ");
                        }
                        self.print_type(elem);
                    }
                    if elems.len() == 1 {
                        self.write(",");
                    }
                    self.write(")");
                }
            }
            TypeRefKind::Array { elem, len } => {
                self.write("[");
                self.print_type(elem);
                match &len.name {
                    Some(name) => self.write(&format!("; {name}]")),
                    None => self.write(&format!("; {}]", len.value)),
                }
            }
            TypeRefKind::Slice(elem) => {
                self.write("[");
                self.print_type(elem);
                self.write("]");
            }
            TypeRefKind::Func { abi, params, ret } => {
                match abi {
                    Some(ExternAbi::C) => self.write("extern(C) "),
                    Some(ExternAbi::Native) => self.write("extern(native) "),
                    Some(ExternAbi::Public) => self.write("extern(public) "),
                    None => {}
                }
                self.write("function(");
                for (i, param) in params.iter().enumerate() {
                    if i > 0 {
                        self.write(", ");
                    }
                    self.print_type(param);
                }
                self.write(") -> ");
                self.print_type(ret);
            }
            TypeRefKind::Optional(inner) => {
                self.print_type(inner);
                self.write("?");
            }
            TypeRefKind::Const(c) => match (&c.name, &c.meta) {
                // Phase 54 §2.3 item 1: a `Type.Size` / `Type.Align` producer.
                (_, Some((ty, prop))) => {
                    self.print_type(ty);
                    self.write(&format!(".{prop}"));
                }
                (Some(name), None) => self.write(name.as_ref()),
                (None, None) => self.write(&c.value.to_string()),
            },
            TypeRefKind::Access { access, ty } => {
                self.write(match access {
                    Access::Read => "read ",
                    Access::Write => "write ",
                    Access::Move => "move ",
                });
                self.print_type(ty);
            }
            TypeRefKind::PackExpansion(inner) => {
                self.print_type(inner);
                self.write("...");
            }
            TypeRefKind::Error => self.write("<error>"),
        }
    }

    // -- blocks and statements --------------------------------------------

    /// The domain of a `for type` form, spelled for both the statement loop and
    /// the item-level block (phase 55 §2.2).
    fn print_for_type_domain(&mut self, types: &[TypeRef], domain: ForDomain) {
        match domain {
            ForDomain::Fields
            | ForDomain::Interfaces
            | ForDomain::GenericArguments
            | ForDomain::Elements => {
                if let Some(ty) = types.first() {
                    self.print_type(ty);
                }
                self.write(match domain {
                    ForDomain::Fields => ".Fields",
                    ForDomain::Interfaces => ".Interfaces",
                    ForDomain::GenericArguments => ".GenericArguments",
                    _ => ".Elements",
                });
            }
            ForDomain::Pack => {
                if let Some(ty) = types.first() {
                    self.print_type(ty);
                }
            }
            ForDomain::List => {
                self.write("[");
                for (i, ty) in types.iter().enumerate() {
                    if i > 0 {
                        self.write(", ");
                    }
                    self.print_type(ty);
                }
                self.write("]");
            }
        }
    }

    /// An item-level block body (phase 55 §2.2): `{` declarations `}`.
    fn print_item_block(&mut self, items: &[Item], span: span::Span) {
        if items.is_empty() {
            self.write("{}");
            self.note_emitted(span.hi.0);
            return;
        }
        self.write("{");
        self.note_emitted(span.lo.0);
        self.indent += 1;
        for item in items {
            self.begin_construct(item.span().lo.0, false);
            self.print_item(item);
            self.flush_trailing(item.span().hi.0);
            self.note_emitted(item.span().hi.0);
        }
        self.indent -= 1;
        self.start_line(span.hi.0, false);
        self.write("}");
        self.note_emitted(span.hi.0);
    }

    pub(crate) fn print_block(&mut self, block: &Block) {
        if block.stmts.is_empty() && !self.has_comment_before(block.span.hi.0) {
            self.write("{}");
            return;
        }
        self.write("{");
        self.indent += 1;
        self.note_emitted(block.span.lo.0);
        for stmt in &block.stmts {
            self.begin_construct(stmt.span.lo.0, false);
            self.print_stmt(stmt);
            self.flush_trailing(stmt.span.hi.0);
            self.note_emitted(stmt.span.hi.0);
        }
        self.flush_leading_comments(block.span.hi.0, false);
        self.indent -= 1;
        self.start_line(block.span.hi.0, false);
        self.write("}");
    }

    /// `(workers: N, require: true, grainsize: M, on: target)` — only the
    /// options present in the AST, in the frozen declaration order.
    fn print_parallel_options(&mut self, options: &ParallelOptions) {
        let entries: [(&str, &Option<Box<Expr>>); 4] = [
            ("workers", &options.workers),
            ("require", &options.require),
            ("grainsize", &options.grainsize),
            ("on", &options.on),
        ];
        let mut first = true;
        for (name, value) in entries {
            let Some(value) = value else { continue };
            self.write(if first { " (" } else { ", " });
            first = false;
            self.write(name);
            self.write(": ");
            self.print_expr(value, 0);
        }
        if !first {
            self.write(")");
        }
    }

    pub(crate) fn print_stmt(&mut self, stmt: &Stmt) {
        match &stmt.kind {
            StmtKind::Let {
                storage,
                access,
                placeholder_name,
                ty,
                init,
                pat,
                parallel,
                is_const,
                ..
            } => {
                if matches!(storage, Some(StorageIntent::Static)) {
                    self.write("static ");
                }
                self.write(if *is_const { "const " } else { "let " });
                // Phase 47 increment E: the parallel-storage modifier.
                match parallel {
                    Some(ParallelLet::Local) => self.write("local "),
                    Some(ParallelLet::Reduce { .. }) => self.write("reduce "),
                    None => {}
                }
                if let Some(storage) = storage {
                    if !matches!(storage, StorageIntent::Static) {
                        self.write(storage_str(*storage));
                        self.write(" ");
                    }
                }
                if let Some(access) = access.filter(|_| !*is_const) {
                    self.write(access_str(access));
                    self.write(" ");
                }
                match pat {
                    Some(pat) => self.print_pat(pat),
                    None => self.write(placeholder_name),
                }
                if let Some(ty) = ty {
                    self.write(": ");
                    self.print_type(ty);
                }
                if let Some(init) = init {
                    self.write(" = ");
                    self.print_expr(init, 0);
                }
                // The reduction's combine operator follows its initial value.
                if let Some(ParallelLet::Reduce { combine }) = parallel {
                    self.write(" with ");
                    match combine {
                        CombineOp::Named { name, .. } => self.write(name),
                        CombineOp::Binary { op, .. } => self.write(binop_str(*op)),
                    }
                }
                self.write(";");
            }
            StmtKind::Expr(expr) => {
                self.print_expr(expr, 0);
                if !matches!(expr.kind, ExprKind::Block(_) | ExprKind::If { .. }) {
                    self.write(";");
                }
            }
            StmtKind::Item(item) => self.print_item(item),
            StmtKind::If { cond, then, els } => {
                self.write("if (");
                self.print_expr(cond, 0);
                self.write(") ");
                self.print_block(then);
                self.print_else(els);
            }
            StmtKind::IfLet {
                pat,
                scrutinee,
                then,
                els,
            } => {
                // Phase 46 rev 20: the conditional binding is parenthesized.
                self.write("if (let ");
                self.print_pat(pat);
                self.write(" = ");
                self.print_expr(scrutinee, 0);
                self.write(") ");
                self.print_block(then);
                self.print_else(els);
            }
            StmtKind::Match { scrutinee, arms } => {
                self.write("match (");
                self.print_expr(scrutinee, 0);
                self.write(") {");
                self.indent += 1;
                self.note_emitted(stmt.span.lo.0);
                for arm in arms {
                    self.begin_construct(arm.pat.span.lo.0, false);
                    if arm.is_else {
                        // Phase 46 rev 8: `else` is an arm-level marker, not a
                        // pattern; print it directly.
                        self.write("else");
                    } else {
                        self.print_pat(&arm.pat);
                    }
                    if let Some(guard) = &arm.guard {
                        self.write(" if ");
                        self.print_expr(guard, 0);
                    }
                    self.write(" => ");
                    self.print_block(&arm.body);
                    // Every arm ends with a comma (design-alignment rule 3).
                    self.write(",");
                    self.flush_trailing(arm.body.span.hi.0);
                    self.note_emitted(arm.body.span.hi.0);
                }
                self.flush_leading_comments(stmt.span.hi.0, false);
                self.indent -= 1;
                self.start_line(stmt.span.hi.0, false);
                self.write("}");
            }
            StmtKind::While { cond, body } => {
                self.write("while (");
                self.print_expr(cond, 0);
                self.write(") ");
                self.print_block(body);
            }
            StmtKind::WhileLet {
                pat,
                scrutinee,
                body,
            } => {
                self.write("while (let ");
                self.print_pat(pat);
                self.write(" = ");
                self.print_expr(scrutinee, 0);
                self.write(") ");
                self.print_block(body);
            }
            StmtKind::Region { body } => {
                self.write("region ");
                self.print_block(body);
            }
            StmtKind::Parallel {
                body,
                iteration,
                options,
            } => {
                // CR-pretty-04: keep the executor request and the data-parallel
                // form; dropping them re-parses as a non-iterating region with
                // empty options and changes the ownership-analysis input.
                self.write("parallel");
                self.print_parallel_options(options);
                self.write(" ");
                if *iteration {
                    match body.stmts.first() {
                        Some(loop_stmt) => self.print_stmt(loop_stmt),
                        None => self.print_block(body),
                    }
                } else {
                    self.print_block(body);
                }
            }
            // Phase 47 §4: the structured async scope, and §4.1's one surface spawn
            // (whose resolved kind is a checker/anlysis property, not a spelling).
            StmtKind::Concurrent { body } => {
                self.write("concurrent ");
                self.print_block(body);
            }
            StmtKind::Spawn { body } => {
                self.write("spawn ");
                // The parser's expression form has no braced block span; HIR
                // uses this distinction to spawn the returned cold Task.
                match body.stmts.as_slice() {
                    [Stmt {
                        kind: StmtKind::Expr(expr),
                        ..
                    }] if body.span == expr.span => {
                        self.print_expr(expr, 0);
                        self.write(";");
                    }
                    _ => self.print_block(body),
                }
            }
            // Phase 47 §24: the region's lexical phase boundary prints as written.
            StmtKind::Join => self.write("join;"),
            StmtKind::ForField {
                binding, of, body, ..
            } => {
                self.write("for field ");
                self.write(binding);
                self.write(" of ");
                self.print_type(of);
                self.write(".Fields ");
                self.print_block(body);
            }
            StmtKind::ForItem {
                binding, of, body, ..
            } => {
                self.write("for item ");
                self.write(binding);
                self.write(" of ");
                self.print_expr(of, 0);
                self.write(" ");
                self.print_block(body);
            }
            StmtKind::ForType {
                binding,
                types,
                domain,
                body,
                ..
            } => {
                self.write("for type ");
                self.write(binding);
                self.write(" of ");
                self.print_for_type_domain(types, *domain);
                self.write(" ");
                self.print_block(body);
            }
            StmtKind::For {
                access,
                binding,
                kind,
                iter,
                body,
                pat,
                ..
            } => {
                self.write("for ");
                if let Some(access) = access {
                    self.write(access_str(*access));
                    self.write(" ");
                }
                match pat {
                    Some(pat) => self.print_pat(pat),
                    None => self.write(binding),
                }
                self.write(match kind {
                    ForKind::Of => " of ",
                    ForKind::In => " in ",
                });
                // A range with no end bound (`..`, `lo..`) directly before the
                // body's `{` would re-parse the `{` as the range's end
                // expression, so the iterable keeps its parentheses
                // (`for i in (..) { … }`); dropping them is what made
                // `format(format(x))` fail to parse (A29-02).
                let needs_parens = matches!(&iter.kind, ExprKind::Range { end: None, .. });
                if needs_parens {
                    self.write("(");
                }
                self.print_expr(iter, 0);
                if needs_parens {
                    self.write(")");
                }
                self.write(" ");
                self.print_block(body);
            }
            StmtKind::Break => self.write("break;"),
            StmtKind::Continue => self.write("continue;"),
            StmtKind::Return(value) => {
                self.write("return");
                if let Some(value) = value {
                    self.write(" ");
                    self.print_expr(value, 0);
                }
                self.write(";");
            }
            StmtKind::When { arms, else_block } => {
                for (index, (predicate, body)) in arms.iter().enumerate() {
                    if index == 0 {
                        self.write("when (");
                        self.print_predicate(predicate);
                        self.write(") ");
                    } else {
                        self.write(" else when (");
                        self.print_predicate(predicate);
                        self.write(") ");
                    }
                    self.print_block(body);
                }
                if let Some(block) = else_block {
                    self.write(" else ");
                    self.print_block(block);
                }
            }
        }
    }

    pub(crate) fn print_else(&mut self, els: &Option<Box<Stmt>>) {
        let Some(els) = els else {
            return;
        };
        self.write(" else ");
        match &els.kind {
            StmtKind::Expr(Expr {
                kind: ExprKind::Block(block),
                ..
            }) => self.print_block(block),
            StmtKind::If { .. } | StmtKind::IfLet { .. } => self.print_stmt(els),
            _ => self.print_stmt(els),
        }
    }

    // -- expressions -------------------------------------------------------

    pub(crate) fn print_pat(&mut self, pat: &Pat) {
        match &pat.kind {
            PatKind::Wild => self.write("_"),
            PatKind::None => self.write("none"),
            PatKind::Binding { access, name, .. } => {
                if let Some(access) = access {
                    self.write(access_str(*access));
                    self.write(" ");
                }
                self.write(name);
            }
            PatKind::Result { is_ok, sub } => {
                self.write(if *is_ok { "Ok(" } else { "Err(" });
                self.print_pat(sub);
                self.write(")");
            }
            PatKind::Tuple(elems) => {
                self.write("(");
                for (i, elem) in elems.iter().enumerate() {
                    if i > 0 {
                        self.write(", ");
                    }
                    self.print_pat(elem);
                }
                self.write(")");
            }
            PatKind::Struct { path, fields, .. } => {
                self.write(path);
                self.write(" { ");
                for (i, (name, sub)) in fields.iter().enumerate() {
                    if i > 0 {
                        self.write(", ");
                    }
                    self.write(name);
                    if let Some(sub) = sub {
                        self.write(": ");
                        self.print_pat(sub);
                    }
                }
                self.write(" }");
            }
            PatKind::Enum {
                path,
                args,
                fields,
                dotted,
                ..
            } => {
                // Canonical leading-`.` variant pattern (phase-46 rev 10). The
                // legacy bare `Variant(...)` input form is canonicalized to the
                // leading `.`; a fieldless variant prints without payload
                // parentheses (`.Red`). The compiler-known `Optional` test
                // (`some(v)`) is the exception (phase-46 rev 27): printing it
                // back as `.some(v)` would produce the E4614 spelling.
                if *dotted || !matches!(path.as_ref(), "some" | "none") {
                    self.write(".");
                }
                self.write(path);
                if let Some(names) = fields {
                    self.write(" { ");
                    for (i, (name, arg)) in names.iter().zip(args).enumerate() {
                        if i > 0 {
                            self.write(", ");
                        }
                        self.write(name);
                        // Rev 29: a field bound to its own name prints as the
                        // shorthand `f`.
                        let shorthand = matches!(
                            &arg.kind,
                            PatKind::Binding { access: None, name: bound, .. } if bound == name
                        );
                        if !shorthand {
                            self.write(": ");
                            self.print_pat(arg);
                        }
                    }
                    self.write(" }");
                } else if !args.is_empty() {
                    self.write("(");
                    for (i, arg) in args.iter().enumerate() {
                        if i > 0 {
                            self.write(", ");
                        }
                        self.print_pat(arg);
                    }
                    self.write(")");
                }
            }
            PatKind::Or(alts) => {
                for (i, alt) in alts.iter().enumerate() {
                    if i > 0 {
                        self.write(" | ");
                    }
                    self.print_pat(alt);
                }
            }
            PatKind::Literal(lit) => self.print_literal(lit),
            PatKind::Range { lo, hi, inclusive } => {
                // Phase 46 rev 28 (S26): a range whose bounds are the same and
                // inclusive is the canonical short form - the bound alone. That is
                // how a bare `-5` round-trips (`-5..=-5` was never written), and
                // `5..=5` shortens to `5` by the same rule.
                if *inclusive && lo == hi {
                    self.print_pat_bound(lo);
                } else {
                    self.print_pat_bound(lo);
                    self.write(if *inclusive { "..=" } else { ".." });
                    self.print_pat_bound(hi);
                }
            }
        }
    }

    /// One bound of an integer range pattern, with its sign (phase-46 rev 19/28).
    fn print_pat_bound(&mut self, bound: &PatBound) {
        if bound.negative {
            self.write("-");
        }
        self.write(&bound.raw);
    }
}

pub(crate) fn access_str(access: Access) -> &'static str {
    match access {
        Access::Read => "read",
        Access::Write => "write",
        Access::Move => "move",
    }
}

pub(crate) fn storage_str(storage: StorageIntent) -> &'static str {
    match storage {
        StorageIntent::Managed => "managed",
        StorageIntent::Static => "static",
    }
}

/// The declaration attributes of an item kind (none for the kinds that do not
/// carry them).
fn item_attributes(item: &Item) -> &[Attribute] {
    match item {
        Item::Struct(decl) => &decl.attributes,
        Item::Enum(decl) => &decl.attributes,
        Item::Fn(decl) => &decl.attributes,
        Item::Class(decl) => &decl.attributes,
        Item::Distinct(decl) => &decl.attributes,
        Item::Const(decl) => &decl.attributes,
        Item::Global(decl) => &decl.attributes,
        _ => &[],
    }
}

/// Clears an item's declaration attributes, so a wrapper's printer can emit
/// them before the keyword without the item repeating them.
fn clear_item_attributes(item: &mut Item) {
    match item {
        Item::Struct(decl) => decl.attributes.clear(),
        Item::Enum(decl) => decl.attributes.clear(),
        Item::Fn(decl) => decl.attributes.clear(),
        Item::Class(decl) => decl.attributes.clear(),
        Item::Distinct(decl) => decl.attributes.clear(),
        Item::Const(decl) => decl.attributes.clear(),
        Item::Global(decl) => decl.attributes.clear(),
        _ => {}
    }
}
