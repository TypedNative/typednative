//! Item and declaration parsing (pure move from `lib.rs`).

use ast::*;
use diag::Diagnostic;
use lexer::{Keyword, Punct, TokenKind};
use symbol::{sym, Symbol};

use super::{item_span, legacy_extend_error, visibility_conflict, Parser};

/// One member of `import a.b.{X, Y as Z}`: the name and its span, plus the
/// optional alias and its span.
type GroupMember = (Symbol, span::Span, Option<(Symbol, span::Span)>);

impl Parser {
    /// True when the cursor starts a file-level `@abi(...);` (Phase 53 rev 35): an attribute
    /// whose argument list is followed directly by `;` instead of a declaration.
    fn at_file_abi(&self) -> bool {
        let tok = |i: usize| self.tokens.get(self.pos + i).map(|t| &t.kind);
        if !matches!(tok(0), Some(TokenKind::Punct(Punct::At)))
            || !matches!(tok(1), Some(TokenKind::Ident(n)) if matches!(n.as_ref(), "abi" | "group_attr"))
            || !matches!(tok(2), Some(TokenKind::Punct(Punct::LParen)))
        {
            return false;
        }
        let mut depth = 0usize;
        let mut i = 2;
        while let Some(kind) = tok(i) {
            match kind {
                TokenKind::Punct(Punct::LParen) => depth += 1,
                TokenKind::Punct(Punct::RParen) => {
                    depth -= 1;
                    if depth == 0 {
                        return matches!(tok(i + 1), Some(TokenKind::Punct(Punct::Semi)));
                    }
                }
                TokenKind::Eof => return false,
                _ => {}
            }
            i += 1;
        }
        false
    }

    pub(crate) fn parse_crate(&mut self) -> Crate {
        let mut items = Vec::new();
        let mut file_abi: Option<Attribute> = None;
        while !self.is_eof() {
            if diag::cancel::is_cancelled() {
                break;
            }
            if self.at_file_abi() {
                let attrs = self.parse_attributes();
                self.expect_punct(Punct::Semi, "`;` after the file-level `@abi`");
                if attrs.len() != 1 || attrs[0].path.as_ref() != "abi" {
                    self.reject_experimental_item_attrs(&attrs);
                    self.error(
                        "E3212",
                        "a standalone attribute group must expand to exactly one file-level `@abi`",
                    );
                    continue;
                }
                if let Some(attr) = attrs.into_iter().next() {
                    if file_abi.is_some() {
                        self.report(
                            Diagnostic::error(
                                "E5311",
                                "a file declares one library identity: a second file-level `@abi`",
                            )
                            .with_primary(attr.span, "second file-level `@abi`"),
                        );
                    } else {
                        file_abi = Some(attr);
                    }
                }
                continue;
            }
            // A new top-level item is the sync point where diagnostics resume (P01.5.6.2).
            self.recovering = false;
            let before = self.pos;
            if self.at_top_level_statement() {
                let start = self.span();
                let _ = self.parse_stmt();
                self.report(
                    Diagnostic::error(
                        "E4314",
                        "a top-level executable statement is not allowed",
                    )
                    .with_primary(start, "only declarations may appear at module top level")
                    .with_note(Diagnostic::note(
                        "move this statement into a function; importing a module never executes code",
                    )),
                );
            } else if let Some(item) = self.parse_module_item() {
                items.push(item);
                items.append(&mut self.pending_items);
            } else {
                self.synchronize_item();
            }
            if self.pos == before {
                self.bump();
            }
        }
        if let Some(attr) = file_abi {
            for item in &mut items {
                self.apply_file_abi(item, &attr);
            }
        }
        Crate { items }
    }

    /// Gives every `extern(public)` function of the file that has no `@abi` of its own the
    /// file-level identity (Phase 53 rev 35).
    fn apply_file_abi(&mut self, item: &mut Item, attr: &Attribute) {
        match item {
            Item::Export(decl) => self.apply_file_abi(&mut decl.item, attr),
            Item::Internal(decl) => self.apply_file_abi(&mut decl.item, attr),
            Item::Fn(decl)
                if decl.extern_abi == Some(ExternAbi::Public)
                    && !decl.attributes.iter().any(|a| a.path.as_ref() == "abi") =>
            {
                let mut copy = attr.clone();
                copy.id = self.next_id();
                decl.attributes.push(copy);
            }
            _ => {}
        }
    }

    /// Contextual free-function modifiers must end at a function head;
    /// identifiers named `async` or `trusted` remain ordinary expressions.
    pub(crate) fn at_function_modifier(&self) -> bool {
        let mut pos = self.pos;
        while matches!(self.tokens.get(pos).map(|t| &t.kind),
            Some(TokenKind::Ident(name)) if matches!(name.as_ref(), "trusted" | "async"))
        {
            pos += 1;
        }
        pos > self.pos
            && matches!(
                self.tokens.get(pos).map(|t| &t.kind),
                Some(TokenKind::Keyword(Keyword::Function))
            )
    }

    /// True when the cursor begins a statement rather than a declaration
    /// (Phase 43 §32). `Type implements I { ... }` is the only item form that
    /// also starts with an identifier, so it is probed speculatively.
    pub(crate) fn at_top_level_statement(&mut self) -> bool {
        // Phase 55 §2.2 (I2): at item position a `when` and a `for type` are the
        // item-level blocks (an executable statement there is E4314); the
        // statement forms stay available inside a body.
        if self.at_keyword(Keyword::When) || self.at_item_for_type() {
            return false;
        }
        if self.at_punct(Punct::At) {
            let saved_pos = self.pos;
            let saved_errors = self.errors.len();
            let saved_node = self.next_node;
            let saved_nesting = self.nesting;
            let saved_recovering = self.recovering;
            let _ = self.attribute_list();
            let is_statement = self.at_top_level_statement();
            self.pos = saved_pos;
            self.errors.truncate(saved_errors);
            self.next_node = saved_node;
            // Attribute lookahead must not leave overflow recovery active;
            // its speculative diagnostic was just discarded.
            self.nesting = saved_nesting;
            self.recovering = saved_recovering;
            return is_statement;
        }
        match self.kind() {
            TokenKind::Keyword(Keyword::If)
            | TokenKind::Keyword(Keyword::While)
            | TokenKind::Keyword(Keyword::For)
            | TokenKind::Keyword(Keyword::Match)
            | TokenKind::Keyword(Keyword::Break)
            | TokenKind::Keyword(Keyword::Continue)
            | TokenKind::Keyword(Keyword::Return)
            | TokenKind::Keyword(Keyword::Move)
            | TokenKind::Keyword(Keyword::True)
            | TokenKind::Keyword(Keyword::False)
            | TokenKind::Keyword(Keyword::Try) => true,
            TokenKind::Keyword(Keyword::Meta) => !self.nth_at_keyword(1, Keyword::Function),
            TokenKind::Keyword(Keyword::When) => self.at_when_statement(),
            TokenKind::Keyword(Keyword::Region) => self.at_region_block(),
            TokenKind::Keyword(Keyword::Parallel) => self.at_parallel_form(),
            TokenKind::Punct(Punct::LBrace)
            | TokenKind::Punct(Punct::LParen)
            | TokenKind::Punct(Punct::Minus)
            | TokenKind::Punct(Punct::Bang) => true,
            TokenKind::IntLit { .. }
            | TokenKind::FloatLit(_)
            | TokenKind::StrLit(_)
            | TokenKind::CharLit(_)
            | TokenKind::TemplateStart => true,
            TokenKind::Ident(name) => match name.as_ref() {
                "distinct" | "type" | "internal" => false,
                // The retired `extend` block keyword is a declaration (S02).
                "extend" if self.at_legacy_extend() => false,
                // `extern(ABI) function …` is a declaration (Phase 49).
                "extern" if self.at_extern_abi() => false,
                // Phase 47 §3: `async function …` is the async declaration modifier,
                // so it begins a declaration rather than an expression.
                "async" | "trusted" if self.at_function_modifier() => false,
                "trusted" => {
                    !self.nth_at_keyword(1, Keyword::Function)
                        && !self.nth_at_keyword(1, Keyword::Virtual)
                        && !self.nth_at_keyword(1, Keyword::Override)
                }
                _ => !self.at_implements_item(),
            },
            _ => false,
        }
    }

    /// Probes whether the cursor begins `Type implements ...` without keeping
    /// any speculative tokens, node ids, or diagnostics.
    pub(crate) fn at_implements_item(&mut self) -> bool {
        let saved_pos = self.pos;
        let saved_errors = self.errors.len();
        let saved_node = self.next_node;
        let saved_type_dot = self.type_dot;
        let _ = self.parse_type();
        let is_item = self.at_keyword(Keyword::Implements);
        self.pos = saved_pos;
        self.errors.truncate(saved_errors);
        self.next_node = saved_node;
        self.type_dot = saved_type_dot;
        is_item
    }

    pub(crate) fn parse_item(&mut self) -> Option<Item> {
        let attrs = self.parse_attributes();
        self.parse_item_after(attrs)
    }

    // Other positions may discard attributes (for example imports). Reject
    // the marker there before it can disappear from the AST.
    fn parse_module_item(&mut self) -> Option<Item> {
        let attrs = self.attribute_list();
        let marker = attrs
            .iter()
            .find(|a| a.path.as_ref() == "constant_time")
            .map(|a| (a.span, a.args.is_empty() && attrs.len() == 1));
        let item = self.parse_item_after(attrs)?;
        if let Some((span, standalone)) = marker {
            let inner = match &item {
                Item::Export(e) => e.item.as_ref(),
                Item::Internal(i) => i.item.as_ref(),
                other => other,
            };
            if !standalone || !matches!(inner, Item::Fn(_)) {
                self.report(
                    Diagnostic::error("E3213", "invalid `@constant_time` declaration")
                        .with_primary(
                            span,
                            "use this attribute alone, without arguments, on a module function",
                        ),
                );
            }
        }
        Some(item)
    }

    pub(crate) fn parse_attributes(&mut self) -> Vec<Attribute> {
        let attrs = self.attribute_list();
        for attr in &attrs {
            if attr.path.as_ref() == "constant_time" {
                self.report(
                    Diagnostic::error("E3213", "misplaced `@constant_time`")
                        .with_primary(attr.span, "only module functions support this attribute"),
                );
            }
        }
        attrs
    }

    /// Parses zero or more `@name` / `@name(args…)` attributes.
    fn attribute_list(&mut self) -> Vec<Attribute> {
        let mut attrs = Vec::new();
        while self.at_punct(Punct::At) {
            attrs.extend(self.parse_one_attribute());
        }
        attrs
    }

    fn parse_one_attribute(&mut self) -> Vec<Attribute> {
        let start = self.bump().span;
        let (path, name_span) = self.expect_ident("attribute name");
        if path.as_ref() == "group_attr" {
            if !self.eat_punct(Punct::LParen) {
                self.error(
                    "E3212",
                    "`@group_attr` requires a nonempty parenthesized list of attributes",
                );
                return Vec::new();
            }
            if !self.enter_nesting() {
                return Vec::new();
            }
            let mut attrs = Vec::new();
            while !self.at_punct(Punct::RParen) && !self.is_eof() {
                if !self.at_punct(Punct::At) {
                    self.error("E3212", "each `@group_attr` member must start with `@`");
                    // Existing overflow recovery consumes the malformed balanced
                    // member, leaving the enclosing closing delimiter to us.
                    self.skip_overflowed();
                    break;
                }
                attrs.extend(self.parse_one_attribute());
                if !self.eat_punct(Punct::Comma) {
                    break;
                }
            }
            if !self.eat_punct(Punct::RParen) {
                self.error("E3212", "expected `,` or `)` after grouped attribute");
            }
            self.leave_nesting();
            let end = self.tokens[self.pos.saturating_sub(1)].span;
            if attrs.is_empty() {
                self.report(
                    Diagnostic::error("E3212", "`@group_attr` must contain at least one attribute")
                        .with_primary(start.merge(end), "empty attribute group"),
                );
            }
            // Native-test removal starts at the first attribute. Include the
            // outer wrapper while retaining each name_span for precise names.
            if let Some(first) = attrs.first_mut() {
                first.span = start.merge(end);
            }
            return attrs;
        }
        let mut args = Vec::new();
        if self.eat_punct(Punct::LParen) {
            while !self.at_punct(Punct::RParen) && !self.is_eof() {
                args.push(self.parse_attribute_arg());
                if !self.eat_punct(Punct::Comma) {
                    break;
                }
            }
            self.expect_punct(Punct::RParen, "`)` after the attribute arguments");
        }
        let end = self.tokens[self.pos.saturating_sub(1)].span;
        vec![Attribute {
            id: self.next_id(),
            span: start.merge(end),
            name_span,
            path,
            args,
        }]
    }

    /// Parses one attribute argument: `name = value` (named) or `value`.
    pub(crate) fn parse_attribute_arg(&mut self) -> AttributeArg {
        if let TokenKind::Ident(name) = self.kind().clone() {
            let next_is_eq = matches!(
                self.tokens.get(self.pos + 1).map(|t| &t.kind),
                Some(TokenKind::Punct(Punct::Eq))
            );
            if next_is_eq {
                self.bump(); // name
                self.bump(); // `=`
                return AttributeArg::Named {
                    name,
                    value: self.parse_attr_value(),
                };
            }
        }
        AttributeArg::Positional(self.parse_attr_value())
    }

    /// Parses a structured constant attribute value.
    pub(crate) fn parse_attr_value(&mut self) -> ConstValue {
        match self.kind().clone() {
            TokenKind::Keyword(Keyword::True) => {
                self.bump();
                ConstValue::Bool(true)
            }
            TokenKind::Keyword(Keyword::False) => {
                self.bump();
                ConstValue::Bool(false)
            }
            TokenKind::IntLit { .. } => {
                let c = self.parse_const();
                ConstValue::Int(c.value)
            }
            TokenKind::Punct(Punct::Minus) => {
                // Negative integer.
                let start = self.bump().span;
                if let TokenKind::IntLit { .. } = self.kind() {
                    let c = self.parse_const();
                    let _ = start;
                    ConstValue::Int(-c.value)
                } else {
                    self.error("E0004", "expected an integer constant");
                    ConstValue::Int(0)
                }
            }
            TokenKind::FloatLit(raw) => {
                self.bump();
                ConstValue::Float(raw.parse().unwrap_or(0.0))
            }
            TokenKind::StrLit(s) => {
                self.bump();
                ConstValue::Str(s)
            }
            TokenKind::Ident(name) => {
                self.bump();
                ConstValue::Symbol(name)
            }
            _ => ConstValue::Type(self.parse_type()),
        }
    }

    /// Consumes a contextual `trusted` modifier before `function` (or before
    /// `virtual`/`override` on a method).
    pub(crate) fn eat_trusted(&mut self) -> bool {
        if let TokenKind::Ident(name) = self.kind() {
            if name.as_ref() == "trusted" {
                let next_is_fn = matches!(
                    self.tokens.get(self.pos + 1).map(|t| &t.kind),
                    Some(TokenKind::Keyword(Keyword::Function))
                        | Some(TokenKind::Keyword(Keyword::Virtual))
                        | Some(TokenKind::Keyword(Keyword::Override))
                ) || matches!(
                    self.tokens.get(self.pos + 1).map(|t| &t.kind),
                    Some(TokenKind::Ident(name)) if name.as_ref() == "async"
                );
                if next_is_fn {
                    self.bump();
                    return true;
                }
            }
        }
        false
    }

    /// True at a contextual `extern ( ABI )` prefix (Phase 49 §2.1). `extern`
    /// is not a reserved keyword, so the lookahead requires the `(`.
    pub(crate) fn at_extern_abi(&self) -> bool {
        matches!(self.kind(), TokenKind::Ident(name) if name.as_ref() == "extern")
            && matches!(
                self.tokens.get(self.pos + 1).map(|t| &t.kind),
                Some(TokenKind::Punct(Punct::LParen))
            )
    }

    /// Parses `extern ( C | native )`. An unknown ABI name is **E4901**; the
    /// tokens are still consumed so parsing can continue.
    pub(crate) fn parse_extern_abi(&mut self) -> Option<ExternAbi> {
        self.bump(); // `extern`
        self.expect_punct(Punct::LParen, "`(` after `extern`");
        let (name, _) = self.expect_ident("an ABI name (`C` or `native`)");
        let abi = match name.as_ref() {
            "C" => Some(ExternAbi::C),
            "native" => Some(ExternAbi::Native),
            // Phase 53 §2.14: the Public ABI. Where it may appear (a function
            // definition; never a `let`, a function-pointer type is I3) is
            // decided by the caller of this function.
            "public" => Some(ExternAbi::Public),
            _ => {
                self.error(
                    "E4901",
                    &format!("unknown `extern` ABI name `{name}` (expected `C` or `native`)"),
                );
                // Fall back to the C ABI so the rest of the declaration still
                // parses as an `extern` function; the E4901 above is fatal.
                Some(ExternAbi::C)
            }
        };
        self.expect_punct(Punct::RParen, "`)` after the ABI name");
        abi
    }

    /// Phase 55 §2.2 (I2): the cursor begins `for type NAME of …`, the
    /// item-level repetition. A plain `for` is still a statement at item position
    /// (E4314), so the two tokens after `for` decide.
    fn at_item_for_type(&self) -> bool {
        self.at_keyword(Keyword::For)
            && matches!(
                self.tokens.get(self.pos + 1).map(|t| &t.kind),
                Some(TokenKind::Ident(name)) if name.as_ref() == "type"
            )
            && matches!(
                self.tokens.get(self.pos + 2).map(|t| &t.kind),
                Some(TokenKind::Ident(_))
            )
    }

    /// Parses an item-level `for type` block (phase 55 §2.2, I2).
    fn parse_item_for_type(&mut self, attrs: Vec<Attribute>) -> Item {
        let start = self.bump().span;
        // `type` is a contextual name, not a reserved word (Phase 01 §3.1).
        self.bump();
        let (name_id, binding, binding_span, types, domain) = self.parse_for_type_head();
        let (body, body_span) = self.parse_item_block("an item-level `for type` body");
        let end = self.tokens[self.pos.saturating_sub(1)].span;
        Item::ForType(ItemForTypeDecl {
            id: self.next_id(),
            span: start.merge(end),
            attrs,
            name_id,
            binding,
            binding_span,
            types,
            domain,
            body,
            body_span,
        })
    }

    /// Parses an item-level `when` block (phase 55 §2.2, I2).
    fn parse_item_when(&mut self, attrs: Vec<Attribute>) -> Item {
        let start = self.bump().span;
        self.expect_punct(Punct::LParen, "`(` after `when`");
        let predicate = self.parse_predicate();
        self.expect_punct(Punct::RParen, "`)` after the `when` predicate");
        let body = self.parse_item_block("an item-level `when` body");
        let mut arms = vec![(predicate, body.0, body.1)];
        let mut else_items = None;
        while self.at_keyword(Keyword::Else) {
            self.bump();
            if self.at_keyword(Keyword::When) {
                self.bump();
                self.expect_punct(Punct::LParen, "`(` after `when`");
                let predicate = self.parse_predicate();
                self.expect_punct(Punct::RParen, "`)` after the `when` predicate");
                let body = self.parse_item_block("an item-level `when` body");
                arms.push((predicate, body.0, body.1));
            } else {
                else_items = Some(self.parse_item_block("the `else` body"));
                break;
            }
        }
        if else_items.is_none() {
            // Anchored at the `when` (the arm chain starts there), not at the
            // token after the last parsed block.
            self.report(
                diag::Diagnostic::error(
                    "E4202",
                    "a `when` chain must end with `else` (structural selection is exhaustive)",
                )
                .with_primary(start, "this item-level `when` needs a final `else`"),
            );
        }
        let end = self.tokens[self.pos.saturating_sub(1)].span;
        Item::ItemWhen(ItemWhenDecl {
            id: self.next_id(),
            span: start.merge(end),
            attrs,
            arms,
            else_items,
        })
    }

    /// Parses one item-level block body: `{` declarations `}`, with the span of
    /// the braces.
    fn parse_item_block(&mut self, what: &str) -> (Vec<Item>, span::Span) {
        let open = self.expect_punct(Punct::LBrace, &format!("`{{` to begin {what}"));
        let mut items = Vec::new();
        while !self.at_punct(Punct::RBrace) && !self.is_eof() {
            let before = self.pos;
            if let Some(item) = self.parse_item() {
                items.push(item);
            } else {
                self.error("E0002", "expected a declaration in the item-level block");
                self.synchronize_item();
            }
            if self.pos == before {
                self.bump();
            }
        }
        let close = self.expect_punct(Punct::RBrace, "`}` to close the item-level block");
        (items, open.merge(close))
    }

    fn reject_experimental_item_attrs(&mut self, attrs: &[Attribute]) {
        for attr in attrs
            .iter()
            .filter(|a| matches!(a.path.as_ref(), "experimental_opt" | "effect_ceiling"))
        {
            self.report(
                Diagnostic::error(
                    if attr.path.as_ref() == "effect_ceiling" {
                        "E4722"
                    } else {
                        "E3211"
                    },
                    format!(
                        "`@{}` is only valid on function/method declarations",
                        attr.path
                    ),
                )
                .with_primary(attr.span, "unsupported placement"),
            );
        }
    }

    pub(crate) fn parse_item_after(&mut self, attrs: Vec<Attribute>) -> Option<Item> {
        if self.at_keyword(Keyword::When) {
            self.reject_experimental_item_attrs(&attrs);
            return Some(self.parse_item_when(attrs));
        }
        if self.at_item_for_type() {
            self.reject_experimental_item_attrs(&attrs);
            return Some(self.parse_item_for_type(attrs));
        }
        // Consume both contextual modifier orders without reserving either name.
        loop {
            if self.eat_trusted() {
                self.pending_trusted = true;
            } else if matches!(self.kind(), TokenKind::Ident(name) if name.as_ref() == "async")
                && self.at_function_modifier()
            {
                self.bump();
                self.pending_async = true;
            } else {
                break;
            }
        }
        if self.eat_keyword(Keyword::Meta) {
            self.pending_meta = true;
        }
        // These forms discard attribute lists in the AST. Diagnose the new
        // compiler option before that information can disappear.
        let retains_attrs = matches!(
            self.kind(),
            TokenKind::Keyword(
                Keyword::Struct
                    | Keyword::Enum
                    | Keyword::Function
                    | Keyword::Class
                    | Keyword::Const
                    | Keyword::Let
                    | Keyword::Export
            )
        ) || matches!(self.kind(),TokenKind::Ident(n) if n.as_ref()=="distinct")
            || self.at_internal()
            || self.at_extern_abi();
        if !retains_attrs {
            self.reject_experimental_item_attrs(&attrs);
        }
        if self.at_internal() {
            return self.parse_internal(attrs);
        }
        if self.at_keyword(Keyword::Export) {
            return self.parse_export(attrs);
        }
        if self.at_keyword(Keyword::Import) {
            return Some(self.parse_import_item(false));
        }
        if self.at_extern_abi() {
            self.pending_extern = self.parse_extern_abi();
            if !matches!(
                self.kind(),
                TokenKind::Keyword(Keyword::Function) | TokenKind::Keyword(Keyword::Let)
            ) {
                // `extern(ABI)` is defined only on a function declaration or a
                // declaration-only foreign `let` (Phase 49 §2.1/§2.7).
                self.error(
                    "E4902",
                    "`extern(ABI)` must precede a `function` or `let` declaration",
                );
                self.pending_extern = None;
            }
        }
        match self.kind() {
            TokenKind::Keyword(Keyword::Struct) => Some(Item::Struct(self.parse_struct(attrs))),
            TokenKind::Keyword(Keyword::Enum) => Some(Item::Enum(self.parse_enum(attrs))),
            TokenKind::Keyword(Keyword::Function) => self.parse_function_or_overload(attrs),
            TokenKind::Keyword(Keyword::Class) => Some(Item::Class(self.parse_class(attrs))),
            TokenKind::Keyword(Keyword::Interface) => Some(Item::Interface(self.parse_interface())),
            TokenKind::Keyword(Keyword::Extension) => Some(Item::Extend(self.parse_extend())),
            TokenKind::Ident(name) if name.as_ref() == "extend" && self.at_legacy_extend() => {
                self.report(legacy_extend_error(self.span()));
                Some(Item::Extend(self.parse_extend()))
            }
            TokenKind::Ident(name) if name.as_ref() == "distinct" => {
                Some(Item::Distinct(self.parse_distinct(attrs)))
            }
            // `type predicate Name<T> = <formula>;` (Phase 42).
            TokenKind::Ident(name) if name.as_ref() == "type" => Some(self.parse_type_predicate()),
            TokenKind::Keyword(Keyword::Const) => Some(Item::Const(self.parse_const_item(attrs))),
            // A top-level `let` is a global declaration, not a statement
            // (Phase 45).
            TokenKind::Keyword(Keyword::Let) => Some(Item::Global(self.parse_global_item(attrs))),
            TokenKind::Keyword(Keyword::Build) => Some(self.parse_build_item()),
            TokenKind::Ident(_) => self.parse_implements_block(),
            _ => {
                let _ = attrs;
                self.error(
                    "E0002",
                    "expected an item (`struct`, `enum`, `function`, `class`, `interface`, \
                     `extension`, `const`, `let`, or a type conformance block)",
                );
                None
            }
        }
    }

    /// `export <item>` (Phase 43). `export import a.b.Name;` is a **re-export**
    /// of one declaration (S22, §5.7): the name is published by this module as
    /// well, under the defining name. Any other shape is **E4306**.
    pub(crate) fn parse_export(&mut self, attrs: Vec<Attribute>) -> Option<Item> {
        let start = self.bump().span;
        if self.at_keyword(Keyword::Import) {
            self.reject_experimental_item_attrs(&attrs);
            let import = self.parse_import_item(true);
            if let Item::CImport(decl) = &import {
                self.report(
                    Diagnostic::error("E4306", "a generated C namespace cannot be re-exported")
                        .with_primary(decl.span, "not a declaration")
                        .with_note(Diagnostic::note(
                            "`export import c \"...\" as name;` publishes a namespace, not a \
                             declaration; import it where it is used",
                        )),
                );
            }
            return Some(import);
        }
        let inner = self.parse_item_after(attrs)?;
        if let Item::Internal(decl) = &inner {
            self.report(visibility_conflict(decl.span));
        }
        let span = start.merge(item_span(&inner));
        Some(Item::Export(ExportDecl {
            id: self.next_id(),
            span,
            item: Box::new(inner),
        }))
    }

    /// True when the cursor begins `internal <item>` (Phase 44). `internal` is
    /// a contextual modifier, so the following token must begin a declaration.
    pub(crate) fn at_internal(&self) -> bool {
        if !matches!(self.kind(), TokenKind::Ident(name) if name.as_ref() == "internal") {
            return false;
        }
        match self.tokens.get(self.pos + 1).map(|token| &token.kind) {
            Some(TokenKind::Keyword(
                Keyword::Struct
                | Keyword::Enum
                | Keyword::Function
                | Keyword::Class
                | Keyword::Interface
                | Keyword::Extension
                | Keyword::Const
                | Keyword::Let
                | Keyword::Build
                | Keyword::Import
                | Keyword::Export
                | Keyword::Meta,
            )) => true,
            Some(TokenKind::Ident(name)) => {
                matches!(
                    name.as_ref(),
                    "distinct" | "type" | "trusted" | "async" | "internal" | "extend"
                )
            }
            Some(TokenKind::Punct(Punct::At)) => true,
            _ => false,
        }
    }

    /// `internal <item>` (Phase 44). `internal` and `export` are mutually
    /// exclusive (**E4431**), and visibility does not apply to `import`.
    pub(crate) fn parse_internal(&mut self, attrs: Vec<Attribute>) -> Option<Item> {
        let start = self.bump().span;
        if self.at_keyword(Keyword::Import) {
            let import = self.parse_import_item(false);
            self.report(
                Diagnostic::error("E4431", "`internal` cannot modify an `import`")
                    .with_primary(item_span(&import), "visibility does not apply to imports"),
            );
            return Some(import);
        }
        let inner = self.parse_item_after(attrs)?;
        if let Item::Export(decl) = &inner {
            self.report(visibility_conflict(decl.span));
        }
        let span = start.merge(item_span(&inner));
        Some(Item::Internal(InternalDecl {
            id: self.next_id(),
            span,
            item: Box::new(inner),
        }))
    }

    /// `import ...;` — either an ordinary module/declaration import (Phase 43)
    /// or an integrated C import `import c "header.h" as name;` (Phase 49
    /// §7.1, 49C). `c` is a contextual provider kind, recognized only when
    /// immediately followed by a string literal.
    pub(crate) fn parse_import_item(&mut self, exported: bool) -> Item {
        let start = self.bump().span;
        if self.at_c_import_clause() {
            Item::CImport(self.parse_c_import_after(start))
        } else {
            Item::Import(self.parse_import_after(start, exported))
        }
    }

    /// True when the cursor begins the `c "header.h"` provider clause of an
    /// integrated C import (Phase 49 §7.1).
    fn at_c_import_clause(&self) -> bool {
        matches!(self.kind(), TokenKind::Ident(name) if name.as_ref() == "c")
            && matches!(
                self.tokens.get(self.pos + 1).map(|token| &token.kind),
                Some(TokenKind::StrLit(_))
            )
    }

    /// `c "header.h" as name;` after the leading `import` (Phase 49 §7.1). A
    /// malformed provider clause, a missing `as` name, or a namespace name that
    /// cannot be a generated root is **E4923**.
    fn parse_c_import_after(&mut self, start: span::Span) -> CImportDecl {
        self.bump(); // `c`
        let mut valid = true;
        let header = match self.kind().clone() {
            TokenKind::StrLit(text) => {
                let span = self.span();
                self.bump();
                if text.is_empty() {
                    self.errors
                        .push(c_import_error(span, "the header path is empty"));
                    valid = false;
                }
                text
            }
            _ => {
                self.report(c_import_error(
                    self.span(),
                    "expected a quoted header path after `c`",
                ));
                valid = false;
                String::new()
            }
        };
        let mut alias: Option<Symbol> = None;
        let mut alias_span = start;
        if valid && self.at_contextual_as() {
            self.bump(); // `as`
            match self.kind().clone() {
                TokenKind::Ident(name) => {
                    let span = self.span();
                    alias_span = span;
                    if name.as_ref() == "std" {
                        self.report(c_import_error(
                            span,
                            "`std` is reserved and cannot name a generated namespace",
                        ));
                        valid = false;
                    } else {
                        alias = Some(name);
                        self.bump();
                    }
                }
                _ => {
                    self.report(c_import_error(
                        self.span(),
                        "expected a namespace name after `as`",
                    ));
                    valid = false;
                }
            }
        } else if valid {
            self.report(c_import_error(
                self.span(),
                "an integrated C import requires `as <namespace>`",
            ));
            valid = false;
        }
        // §7.1 lists a duplicate `as` name as E4923 too: `as a as b`.
        if valid && matches!(self.kind(), TokenKind::Ident(name) if name.as_ref() == "as") {
            self.errors
                .push(c_import_error(self.span(), "duplicate `as` name"));
            valid = false;
        }
        if !valid {
            self.skip_import_to_semi();
        }
        let end = self.expect_punct(Punct::Semi, "`;` after the import");
        CImportDecl {
            id: self.next_id(),
            span: start.merge(end),
            header,
            alias: alias.unwrap_or_else(|| sym("<error>")),
            alias_span,
        }
    }

    /// `import path (as alias)? ;` (Phase 43). Rejections: **E4302** string path,
    /// **E4312** invalid/empty/`-` segment, **E4315** wildcard, **E4316** relative.
    fn parse_import_after(&mut self, start: span::Span, exported: bool) -> ImportDecl {
        let mut path: Vec<Symbol> = Vec::new();
        let mut path_spans: Vec<span::Span> = Vec::new();
        let mut alias: Option<Symbol> = None;
        let mut alias_span: Option<span::Span> = None;
        let mut valid = true;

        if matches!(self.kind(), TokenKind::StrLit(_)) {
            let span = self.span();
            self.report(
                Diagnostic::error("E4302", "invalid module path")
                    .with_primary(span, "module names are identifiers separated by `.`"),
            );
            valid = false;
        } else if self.at_punct(Punct::DotDot) {
            let span = self.span();
            self.report(
                Diagnostic::error("E4316", "filesystem-relative imports are not supported")
                    .with_primary(span, "use the logical module path from the source root"),
            );
            valid = false;
        } else if let Some(name) = self.path_ident() {
            path_spans.push(self.span());
            path.push(name);
            self.bump();
            if self.at_punct(Punct::Minus) {
                self.invalid_module_segment("a segment may not contain `-`");
                valid = false;
            }
        } else {
            self.invalid_module_segment("expected an identifier");
            valid = false;
        }

        // Phase 43 rev 13: `import a.b.{X, Y as Z};` is sugar for one import per name.
        let mut group: Vec<GroupMember> = Vec::new();
        let mut grouped = false;
        while valid && (self.at_punct(Punct::Dot) || self.at_punct(Punct::DotDot)) {
            if self.at_punct(Punct::DotDot) {
                self.invalid_module_segment("empty module segment");
                valid = false;
                break;
            }
            self.bump(); // `.`
            if self.at_punct(Punct::LBrace) && !path.is_empty() {
                self.bump();
                grouped = true;
                while !self.at_punct(Punct::RBrace) && !self.is_eof() {
                    let Some(name) = self.path_ident() else {
                        self.invalid_module_segment("expected an identifier");
                        valid = false;
                        break;
                    };
                    let name_span = self.span();
                    self.bump();
                    let mut member_alias = None;
                    if self.at_contextual_as() {
                        self.bump();
                        if let TokenKind::Ident(a) = self.kind().clone() {
                            member_alias = Some((a, self.span()));
                            self.bump();
                        } else {
                            self.error("E0002", "expected an alias name after `as`");
                        }
                    }
                    group.push((name, name_span, member_alias));
                    if !self.eat_punct(Punct::Comma) {
                        break;
                    }
                }
                if valid && !self.eat_punct(Punct::RBrace) {
                    self.error("E0002", "expected `}` after the grouped import names");
                    valid = false;
                }
                if valid && group.is_empty() {
                    self.invalid_module_segment("an import group needs at least one name");
                    valid = false;
                }
                break;
            }
            if self.at_punct(Punct::Star) {
                let span = self.span();
                self.report(
                    Diagnostic::error("E4315", "wildcard imports are not supported")
                        .with_primary(span, "import the declaration directly instead"),
                );
                valid = false;
                break;
            }
            if let Some(name) = self.path_ident() {
                path_spans.push(self.span());
                path.push(name);
                self.bump();
                if self.at_punct(Punct::Minus) {
                    self.invalid_module_segment("a segment may not contain `-`");
                    valid = false;
                }
            } else {
                self.invalid_module_segment("expected an identifier");
                valid = false;
            }
        }

        if valid && !grouped && self.at_contextual_as() {
            self.bump(); // `as`
            if let TokenKind::Ident(name) = self.kind().clone() {
                alias_span = Some(self.span());
                alias = Some(name);
                self.bump();
            } else {
                self.error("E0002", "expected an alias name after `as`");
            }
        }

        if !valid {
            self.skip_import_to_semi();
        }
        let end = self.expect_punct(Punct::Semi, "`;` after the import");
        if grouped && valid && exported {
            // S22 (§5.7): a re-export publishes exactly one name, so the brace
            // form and a member alias are **E4306** - the group is one import per
            // name, and each of them would publish under its own name.
            if group.len() != 1 || group.iter().any(|(_, _, alias)| alias.is_some()) {
                self.report(
                    Diagnostic::error(
                        "E4306",
                        "a re-export takes exactly one name and no alias",
                    )
                    .with_primary(
                        start.merge(end),
                        "`export import a.b.Name;` is the re-export form",
                    )
                    .with_note(Diagnostic::note(
                        "import the other names normally, or re-export each one on its own line",
                    )),
                );
            }
        }
        if grouped && valid {
            let mut decls: Vec<ImportDecl> = Vec::new();
            for (name, name_span, member_alias) in group {
                let mut full = path.clone();
                full.push(name);
                let mut spans = path_spans.clone();
                spans.push(name_span);
                let (alias, alias_span) = match member_alias {
                    Some((alias, span)) => (Some(alias), Some(span)),
                    None => (None, None),
                };
                decls.push(ImportDecl {
                    id: self.next_id(),
                    span: start.merge(end),
                    path: full,
                    segment_spans: spans,
                    alias,
                    alias_span,
                    exported,
                });
            }
            let first = decls.remove(0);
            for d in decls {
                self.pending_items.push(Item::Import(d));
            }
            return first;
        }
        if exported && valid && alias.is_some() {
            self.report(
                Diagnostic::error(
                    "E4306",
                    "a re-export does not take an alias: it publishes the declaration's own name",
                )
                .with_primary(start.merge(end), "aliased re-export")
                .with_note(Diagnostic::note(
                    "the declaration is published as `Name`; import it under an alias where it is used",
                )),
            );
        }
        ImportDecl {
            id: self.next_id(),
            span: start.merge(end),
            path,
            segment_spans: path_spans,
            alias,
            alias_span,
            exported,
        }
    }

    pub(crate) fn invalid_module_segment(&mut self, label: &str) {
        let span = self.span();
        self.errors
            .push(Diagnostic::error("E4312", "invalid module segment").with_primary(span, label));
    }

    /// Recognizes the contextual `as` keyword: an identifier immediately
    /// followed by an alias identifier, only meaningful in the import grammar.
    pub(crate) fn at_contextual_as(&self) -> bool {
        matches!(self.kind(), TokenKind::Ident(name) if name.as_ref() == "as")
            && matches!(
                self.tokens.get(self.pos + 1).map(|t| &t.kind),
                Some(TokenKind::Ident(_))
            )
    }

    pub(crate) fn skip_import_to_semi(&mut self) {
        while !self.is_eof() && !self.at_punct(Punct::Semi) {
            self.bump();
        }
    }

    pub(crate) fn expect_keyword(&mut self, keyword: Keyword, what: &str) {
        if !self.eat_keyword(keyword) {
            self.error("E0002", &format!("expected {what}"));
        }
    }

    /// True when the next tokens begin a method (`function`, `virtual function`,
    /// or `override function`).
    pub(crate) fn at_method_start(&self) -> bool {
        // Skip any leading `@name`/`@name(args)` attribute groups so a method
        // carrying a declaration attribute (`@trusted_access function …`) is
        // still recognized as a method, while an attributed *field*
        // (`@repr(C) x: T`) is not.
        let mut pos = self.pos;
        while matches!(
            self.tokens.get(pos).map(|t| &t.kind),
            Some(TokenKind::Punct(Punct::At))
        ) {
            pos += 1;
            match self.tokens.get(pos).map(|t| &t.kind) {
                Some(TokenKind::Ident(_)) => pos += 1,
                _ => return false,
            }
            if matches!(
                self.tokens.get(pos).map(|t| &t.kind),
                Some(TokenKind::Punct(Punct::LParen))
            ) {
                let mut depth = 0usize;
                loop {
                    match self.tokens.get(pos).map(|t| &t.kind) {
                        Some(TokenKind::Punct(Punct::LParen)) => depth += 1,
                        Some(TokenKind::Punct(Punct::RParen)) => {
                            depth -= 1;
                            if depth == 0 {
                                pos += 1;
                                break;
                            }
                        }
                        Some(TokenKind::Eof) | None => return false,
                        _ => {}
                    }
                    pos += 1;
                }
            }
        }
        // `virtual`/`override` start a method only when a method head follows; `virtual: i32`
        // is a field (K1).
        let next_is_head = |i: usize| {
            matches!(
                self.tokens.get(i).map(|t| &t.kind),
                Some(TokenKind::Keyword(
                    Keyword::Function | Keyword::Virtual | Keyword::Override
                ))
            ) || matches!(
                self.tokens.get(i).map(|t| &t.kind),
                Some(TokenKind::Ident(name)) if matches!(name.as_ref(), "trusted" | "async")
            )
        };
        match self.tokens.get(pos).map(|t| &t.kind) {
            Some(TokenKind::Keyword(Keyword::Function)) => true,
            Some(TokenKind::Keyword(Keyword::Virtual | Keyword::Override)) => next_is_head(pos + 1),
            // `trusted virtual function ...` (the form `tn fmt` prints): `trusted` leads a
            // method only when a method head follows; `trusted: i32` stays a field.
            Some(TokenKind::Ident(name)) if matches!(name.as_ref(), "trusted" | "async") => {
                next_is_head(pos + 1)
            }
            _ => false,
        }
    }

    pub(crate) fn parse_function_or_overload(
        &mut self,
        attributes: Vec<Attribute>,
    ) -> Option<Item> {
        let start = self.bump().span;
        let (name, name_span) = self.expect_ident("function name");
        if self.at_punct(Punct::Eq) {
            self.bump();
            self.reject_experimental_item_attrs(&attributes);
            self.expect_keyword(Keyword::Overload, "`overload` after `function name =`");
            self.expect_punct(Punct::LBrace, "`{` to begin the overload group");
            let mut members = Vec::new();
            while !self.at_punct(Punct::RBrace) && !self.is_eof() {
                let (member, span) = self.expect_ident("overload member name");
                members.push((member, span));
                if !self.eat_punct(Punct::Comma) {
                    break;
                }
            }
            let end = self.expect_punct(Punct::RBrace, "`}` to close the overload group");
            self.eat_punct(Punct::Semi);
            return Some(Item::Overload(OverloadDecl {
                id: self.next_id(),
                span: start.merge(end),
                name,
                name_span,
                members,
            }));
        }
        let generics = self.parse_optional_generics();
        self.expect_punct(Punct::LParen, "`(` after the function name");
        let params = self.parse_fn_params();
        self.expect_punct(Punct::RParen, "`)` after the parameter list");
        let (ret_access, ret) = if self.eat_punct(Punct::Colon) {
            let access = self.parse_ret_access();
            (access, Some(self.parse_type()))
        } else {
            (None, None)
        };
        let where_clause = self.parse_where_clause();
        // `requires`/`ensures` resource-state clauses (Phase 45, E4507): the
        // clause keywords are contextual identifiers between the signature
        // and the body, one predicate per clause, repeatable.
        let mut contract = Vec::new();
        while self.at_contract_clause() {
            if let Some(clause) = self.parse_contract_clause() {
                contract.push(clause);
            }
        }
        let extern_abi = self.pending_extern.take();
        // A bodyless declaration is only legal for an `extern(ABI)` import
        // (Phase 49 §2.2); an ordinary function still requires a body.
        let has_body = if extern_abi.is_some() && self.at_punct(Punct::Semi) {
            self.bump();
            false
        } else {
            true
        };
        let body = if has_body {
            self.parse_block()
        } else {
            Block {
                id: self.next_id(),
                stmts: Vec::new(),
                span: self.tokens[self.pos.saturating_sub(1)].span,
            }
        };
        let span = start.merge(body.span);
        Some(Item::Fn(FnDecl {
            id: self.next_id(),
            span,
            name,
            name_span,
            generics,
            params,
            ret,
            ret_access,
            body,
            attributes,
            is_trusted: std::mem::take(&mut self.pending_trusted),
            is_async: std::mem::take(&mut self.pending_async),
            where_clause,
            is_meta: std::mem::take(&mut self.pending_meta),
            contract,
            extern_abi,
            has_body,
        }))
    }

    /// True at a `requires`/`ensures` contract clause (Phase 45). Both are
    /// contextual identifiers, so no keyword is reserved.
    pub(crate) fn at_contract_clause(&self) -> bool {
        matches!(self.kind(), TokenKind::Ident(name)
            if name.as_ref() == "requires" || name.as_ref() == "ensures")
    }

    /// Parses `("requires" | "ensures") NAME is STATE` (Phase 45, E4507).
    /// Returns `None` after reporting an unknown lifecycle state; every path
    /// consumes at least the clause keyword, so the caller's loop progresses.
    pub(crate) fn parse_contract_clause(&mut self) -> Option<ContractClause> {
        let start = self.span();
        let (keyword, _) = self.expect_ident("a contract clause (`requires`/`ensures`)");
        let kind = if keyword.as_ref() == "requires" {
            ContractKind::Requires
        } else {
            ContractKind::Ensures
        };
        let (name, name_span) = self.expect_ident("a program-storage name");
        let name_node = self.next_id();
        self.expect_keyword(Keyword::Is, "`is` in a resource-state predicate");
        let state_span = self.span();
        let (state_name, _) = self.expect_ident(
            "a lifecycle state (`uninitialized`, `initializing`, `live`, `moved`, `dropped`)",
        );
        let state = match state_name.as_ref() {
            "uninitialized" => LifecycleState::Uninitialized,
            "initializing" => LifecycleState::Initializing,
            "live" => LifecycleState::Live,
            "moved" => LifecycleState::Moved,
            "dropped" => LifecycleState::Dropped,
            _ => {
                self.error(
                    "E0002",
                    "expected a lifecycle state (`uninitialized`, `initializing`, `live`, `moved`, `dropped`)",
                );
                return None;
            }
        };
        Some(ContractClause {
            id: self.next_id(),
            span: start.merge(state_span),
            kind,
            pred: StatePredicate {
                name_node,
                name,
                name_span,
                state,
                state_span,
            },
        })
    }

    /// `build input NAME = <capability>;` (Phase 42, Layer C).
    ///
    /// `build generator NAME(inputs) { <items> }` is **retired** (phase 55
    /// §2.4, I4): it is still parsed - so the mistake is one **E5508** and the
    /// parser resynchronizes - but it contributes no declaration.
    pub(crate) fn parse_build_item(&mut self) -> Item {
        let start = self.bump().span;
        let (kind, _) = self.expect_ident("`input` or `generator`");
        if kind.as_ref() == "generator" {
            self.report(
                Diagnostic::error(
                    "E5508",
                    "`build generator` is not available; write the declarations at the top level",
                )
                .with_primary(start, "the form is retired")
                .with_note(Diagnostic::note(
                    "write the declarations at the top level, or select and repeat them with an \
                     item-level `when` or `for type`",
                )),
            );
            let (name, _) = self.expect_ident("a build generator name");
            self.expect_punct(Punct::LParen, "`(` after the generator name");
            let mut inputs = Vec::new();
            while !self.at_punct(Punct::RParen) && !self.is_eof() {
                inputs.push(self.expect_ident("an input name").0);
                if !self.eat_punct(Punct::Comma) {
                    break;
                }
            }
            self.expect_punct(Punct::RParen, "`)` after the generator inputs");
            let brace = self.expect_punct(Punct::LBrace, "`{` to begin the generator body");
            // The body contributes nothing, so it is skipped without item
            // parsing: a second diagnostic from inside a rejected form is noise.
            let mut depth = 0usize;
            while !self.is_eof() {
                if self.at_punct(Punct::LBrace) {
                    depth += 1;
                } else if self.at_punct(Punct::RBrace) {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
                self.bump();
            }
            let end = self.expect_punct(Punct::RBrace, "`}` to close the generator body");
            return Item::BuildGenerator(BuildGeneratorDecl {
                id: self.next_id(),
                span: start.merge(end).merge(brace),
                name,
                inputs,
                body: Vec::new(),
            });
        }
        if kind.as_ref() != "input" {
            self.error("E4209", "expected `input` after `build`");
            return Item::BuildInput(BuildInputDecl {
                id: self.next_id(),
                span: start,
                name: "invalid".into(),
                name_span: start,
                capability: BuildCapability::Other {
                    name: "invalid".into(),
                    span: start,
                },
            });
        }
        let (name, name_span) = self.expect_ident("a build input name");
        self.expect_punct(Punct::Eq, "`=` after the build input name");
        let capability = self.parse_build_capability();
        let end = self.expect_punct(Punct::Semi, "`;` after the build input");
        Item::BuildInput(BuildInputDecl {
            id: self.next_id(),
            span: start.merge(end),
            name,
            name_span,
            capability,
        })
    }

    pub(crate) fn parse_build_capability(&mut self) -> BuildCapability {
        let span = self.span();
        if let TokenKind::Ident(name) = self.kind().clone() {
            self.bump();
            if name.as_ref() == "items_with_attribute" {
                self.expect_punct(Punct::LParen, "`(` after `items_with_attribute`");
                let attr = if self.at_punct(Punct::At) {
                    self.bump();
                    self.expect_ident("an attribute name").0
                } else {
                    self.expect_ident("an attribute name").0
                };
                self.expect_punct(Punct::RParen, "`)` after the attribute");
                return BuildCapability::ItemsWithAttribute { attr, span };
            }
            if name.as_ref() == "file" {
                self.expect_punct(Punct::LParen, "`(` after `file`");
                let path = match self.kind().clone() {
                    TokenKind::StrLit(text) => {
                        self.bump();
                        text
                    }
                    _ => {
                        self.error("E4209", "`file(…)` requires a string path");
                        String::new()
                    }
                };
                self.expect_punct(Punct::RParen, "`)` after the path");
                return BuildCapability::File { path, span };
            }
            // Unknown capability: consume an optional argument list so the item
            // still parses; resolution reports the layer diagnostic.
            if self.at_punct(Punct::LParen) {
                let mut depth = 0usize;
                while !self.is_eof() {
                    match self.kind().clone() {
                        TokenKind::Punct(Punct::LParen) => depth += 1,
                        TokenKind::Punct(Punct::RParen) => {
                            depth -= 1;
                            if depth == 0 {
                                self.bump();
                                break;
                            }
                        }
                        _ => {}
                    }
                    self.bump();
                }
            }
            return BuildCapability::Other { name, span };
        }
        self.error("E4209", "expected a build capability");
        BuildCapability::Other {
            name: "invalid".into(),
            span,
        }
    }

    /// `const NAME: T = <expr>;` (Phase 42, Layer B).
    pub(crate) fn parse_const_item(&mut self, attributes: Vec<Attribute>) -> ConstDecl {
        let start = self.bump().span;
        let (name, name_span) = self.expect_ident("a constant name");
        let ty = if self.eat_punct(Punct::Colon) {
            Some(self.parse_type())
        } else {
            None
        };
        let init = if self.eat_punct(Punct::Eq) {
            Some(self.parse_expr())
        } else {
            None
        };
        let end = self.expect_punct(Punct::Semi, "`;` after the constant declaration");
        ConstDecl {
            id: self.next_id(),
            span: start.merge(end),
            name,
            name_span,
            ty,
            init,
            attributes,
        }
    }

    /// `let NAME: T = <expr>;` at module top level: a global (Phase 45). The
    /// initializer is required for a global to be `Live` by construction; a
    /// missing one is diagnosed during type checking.
    ///
    /// `extern(ABI) let NAME: T;` is a declaration-only **foreign global**
    /// (Phase 49 §2.7): the storage is foreign-owned, so an initializer is
    /// invalid (diagnosed as **E4915**) and the type annotation is required
    /// (grammar in §2.1).
    pub(crate) fn parse_global_item(&mut self, attributes: Vec<Attribute>) -> GlobalDecl {
        let start = self.bump().span;
        let mut extern_abi = self.pending_extern.take();
        if extern_abi == Some(ExternAbi::Public) {
            // Phase 53 §2.11: mutable public globals are not admitted. The
            // declaration continues to parse as a C foreign global so the
            // rejection is the one primary diagnostic.
            self.error(
                "E5301",
                "`extern(public) let` is not admitted: mutable public globals are rejected (Phase 53 §2.11); expose the state through a function or a public-interface method",
            );
            extern_abi = Some(ExternAbi::C);
        }
        let (name, name_span) = self.expect_ident("a global name");
        let ty = if self.eat_punct(Punct::Colon) {
            Some(self.parse_type())
        } else {
            None
        };
        if extern_abi.is_some() && ty.is_none() {
            self.error(
                "E4902",
                "`extern(ABI) let` requires a type annotation (`extern(C) let NAME: T;`)",
            );
        }
        let init = if self.eat_punct(Punct::Eq) {
            Some(self.parse_expr())
        } else {
            None
        };
        let end = self.expect_punct(Punct::Semi, "`;` after the global declaration");
        GlobalDecl {
            id: self.next_id(),
            span: start.merge(end),
            name,
            name_span,
            ty,
            init,
            attributes,
            extern_abi,
        }
    }

    /// `type predicate Name<T> = <formula>;` (Phase 42).
    pub(crate) fn parse_type_predicate(&mut self) -> Item {
        let start = self.bump().span;
        // `type Name = Type;` is an alias (Phase 03 rev 31); `type predicate` is Phase 42.
        if !self.at_keyword(Keyword::Predicate) || self.nth_at_punct(1, Punct::Eq) {
            let (name, name_span) = self.expect_ident("a type alias name");
            self.expect_punct(Punct::Eq, "`=` after the type alias name");
            let ty = self.parse_type();
            let end = self.expect_punct(Punct::Semi, "`;` after the type alias");
            return Item::TypeAlias(TypeAliasDecl {
                id: self.next_id(),
                span: start.merge(end),
                name,
                name_span,
                ty,
            });
        }
        self.expect_keyword(Keyword::Predicate, "`predicate` after `type`");
        let (name, name_span) = self.expect_ident("a type predicate name");
        let generics = self.parse_optional_generics();
        self.expect_punct(Punct::Eq, "`=` after the type predicate name");
        let formula = self.parse_predicate();
        let end = self.expect_punct(Punct::Semi, "`;` after the type predicate formula");
        Item::TypePredicate(TypePredicateDecl {
            id: self.next_id(),
            span: start.merge(end),
            name,
            name_span,
            generics,
            formula,
        })
    }

    pub(crate) fn parse_optional_generics(&mut self) -> Vec<GenericParam> {
        let mut params = Vec::new();
        if !self.eat_punct(Punct::Lt) {
            return params;
        }
        while !self.at_punct(Punct::Gt) && !self.is_eof() {
            self.split_gt_punct();
            if self.at_punct(Punct::Gt) {
                break;
            }
            // Phase 54 §2.2: `const N: usize` declares a const-generic parameter.
            // It has a declared type instead of bounds and is never a pack.
            if self.eat_keyword(Keyword::Const) {
                let (name, span) = self.expect_ident("const parameter name");
                self.expect_punct(Punct::Colon, "`:` after the const parameter name");
                let const_ty = self.parse_type();
                params.push(GenericParam {
                    id: self.next_id(),
                    span,
                    name,
                    bounds: Vec::new(),
                    is_pack: false,
                    const_ty: Some(const_ty),
                });
                if !self.eat_punct(Punct::Comma) {
                    break;
                }
                continue;
            }
            let is_pack = self.eat_punct(Punct::DotDotDot);
            let (name, span) = self.expect_ident("generic parameter name");
            let mut bounds = Vec::new();
            if self.eat_punct(Punct::Colon) {
                loop {
                    bounds.push(self.parse_type());
                    if !self.eat_punct(Punct::Plus) {
                        break;
                    }
                }
            }
            params.push(GenericParam {
                id: self.next_id(),
                span,
                name,
                bounds,
                is_pack,
                const_ty: None,
            });
            if !self.eat_punct(Punct::Comma) {
                break;
            }
        }
        self.split_gt_punct();
        self.expect_punct(Punct::Gt, "`>` to close generic parameters");
        params
    }

    /// `interface Name<T> extends A, B { function m(...): R; ... }`.
    pub(crate) fn parse_interface(&mut self) -> InterfaceDecl {
        let start = self.bump().span;
        let (name, name_span) = self.expect_ident("interface name");
        let generics = self.parse_optional_generics();
        let mut supers = Vec::new();
        if self.eat_keyword(Keyword::Extends) {
            loop {
                supers.push(self.parse_type());
                if !self.eat_punct(Punct::Comma) {
                    break;
                }
            }
        }
        self.expect_punct(Punct::LBrace, "`{` to begin the interface body");
        let mut methods = Vec::new();
        while !self.at_punct(Punct::RBrace) && !self.is_eof() {
            let before = self.pos;
            // Phase 48 I1-C: interface methods may declare their own generics
            // and a method-level `where`, mirroring `extension`/`implements`.
            methods.push(self.parse_method(true));
            if self.pos == before {
                self.bump();
            }
        }
        let end = self.expect_punct(Punct::RBrace, "`}` to close the interface body");
        InterfaceDecl {
            id: self.next_id(),
            span: start.merge(end),
            name,
            name_span,
            generics,
            supers,
            methods,
        }
    }

    /// `class Name<T> extends Base implements I, J { ... }`.
    pub(crate) fn parse_class(&mut self, attributes: Vec<Attribute>) -> ClassDecl {
        let start = self.bump().span;
        let (name, name_span) = self.expect_ident("class name");
        let generics = self.parse_optional_generics();
        let base = if self.eat_keyword(Keyword::Extends) {
            let first = self.parse_type();
            // Phase 25 §7 (E2601): a class may have at most one base class.
            // Parse the rest of a comma-separated base list so a second base is
            // **E2601** instead of the generic parse error the missing `{`
            // produced (A25-02). The first base stays the class's base.
            let mut extra: Option<span::Span> = None;
            while self.eat_punct(Punct::Comma) {
                let ty = self.parse_type();
                extra.get_or_insert(ty.span);
            }
            if let Some(extra) = extra {
                self.report(
                    Diagnostic::error("E2601", "a class may have at most one base class")
                        .with_primary(extra, "additional base class"),
                );
            }
            Some(first)
        } else {
            None
        };
        let interfaces = self.parse_implements_list();
        self.expect_punct(Punct::LBrace, "`{` to begin the class body");
        let mut members = Vec::new();
        while !self.at_punct(Punct::RBrace) && !self.is_eof() {
            let before = self.pos;
            if self.at_method_start() {
                // Phase 48 I1-C: class methods may declare their own generics
                // and a method-level `where`, mirroring `extension`/`implements`.
                members.push(ClassMember::Method(self.parse_method(true)));
            } else {
                members.push(ClassMember::Field(self.parse_field()));
            }
            self.eat_punct(Punct::Comma);
            if self.pos == before {
                self.bump();
            }
        }
        let end = self.expect_punct(Punct::RBrace, "`}` to close the class body");
        ClassDecl {
            id: self.next_id(),
            span: start.merge(end),
            name,
            name_span,
            generics,
            base,
            interfaces,
            members,
            attributes,
        }
    }

    /// `extension Type { ... }` / `extension<T> Type<T> where … { ... }` /
    /// `extension Name for Type { ... }` (Phase 48 I2 named extensions).
    pub(crate) fn parse_extend(&mut self) -> ExtendBlock {
        let start = self.bump().span;
        let generics = self.parse_optional_generics();
        // `extension Name for Receiver`: a leading simple identifier directly
        // followed by the `for` keyword names the extension. Otherwise the
        // block is anonymous and the next type is the receiver pattern.
        let mut name = None;
        let mut name_span = start;
        if matches!(self.kind(), TokenKind::Ident(_)) && self.peek_keyword(Keyword::For) {
            let (n, span) = self.expect_ident("extension name");
            self.eat_keyword(Keyword::For);
            name = Some(n);
            name_span = span;
        }
        let target = self.parse_type();
        let where_clause = self.parse_where_clause();
        self.expect_punct(Punct::LBrace, "`{` to begin the extension body");
        let mut methods = Vec::new();
        while !self.at_punct(Punct::RBrace) && !self.is_eof() {
            let before = self.pos;
            methods.push(self.parse_method(true));
            if self.pos == before {
                self.bump();
            }
        }
        let end = self.expect_punct(Punct::RBrace, "`}` to close the extension body");
        ExtendBlock {
            id: self.next_id(),
            span: start.merge(end),
            generics,
            name,
            name_span,
            target,
            where_clause,
            methods,
        }
    }

    /// True when the token after the current one is `keyword`. Used for the
    /// one-token lookahead that distinguishes `extension Name for R` from
    /// `extension R` (both start with an identifier).
    pub(crate) fn peek_keyword(&self, keyword: Keyword) -> bool {
        matches!(
            self.tokens.get(self.pos + 1).map(|token| &token.kind),
            Some(TokenKind::Keyword(k)) if *k == keyword
        )
    }

    /// `Type implements I, J { ... }` (type-attached conformance block).
    pub(crate) fn parse_implements_block(&mut self) -> Option<Item> {
        let start = self.span();
        let ty = self.parse_type();
        if !self.at_keyword(Keyword::Implements) {
            self.error(
                "E0002",
                "expected `implements` after a type in item position",
            );
            return None;
        }
        let interfaces = self.parse_implements_list();
        self.expect_punct(Punct::LBrace, "`{` to begin the conformance body");
        let mut methods = Vec::new();
        while !self.at_punct(Punct::RBrace) && !self.is_eof() {
            let before = self.pos;
            methods.push(self.parse_method(true));
            if self.pos == before {
                self.bump();
            }
        }
        let end = self.expect_punct(Punct::RBrace, "`}` to close the conformance body");
        Some(Item::Implements(ImplementsDecl {
            id: self.next_id(),
            span: start.merge(end),
            ty,
            interfaces,
            methods,
        }))
    }

    pub(crate) fn parse_implements_list(&mut self) -> Vec<TypeRef> {
        let mut list = Vec::new();
        if self.eat_keyword(Keyword::Implements) {
            loop {
                list.push(self.parse_type());
                if !self.eat_punct(Punct::Comma) {
                    break;
                }
            }
        }
        list
    }

    pub(crate) fn parse_field(&mut self) -> FieldDecl {
        let attributes = self.parse_attributes();
        let fstart = self.span();
        let (fname, fname_span) = self.expect_member("field name");
        self.expect_punct(Punct::Colon, "`:` after the field name");
        let ty = self.parse_type();
        let span = fstart.merge(ty.span);
        FieldDecl {
            id: self.next_id(),
            span,
            name: fname,
            name_span: fname_span,
            ty,
            attributes,
        }
    }

    pub(crate) fn parse_method(&mut self, allow_generics: bool) -> MethodDecl {
        let start = self.span();
        let attributes = self.parse_attributes();
        let mut is_async = false;
        let mut is_virtual = false;
        let mut is_override = false;
        let mut is_trusted = false;
        loop {
            if matches!(self.kind(), TokenKind::Ident(name) if name.as_ref() == "async")
                && self.at_method_modifier_next()
            {
                self.bump();
                is_async = true;
            } else if self.eat_trusted() {
                is_trusted = true;
            } else if self.at_keyword(Keyword::Virtual) && self.at_method_modifier_next() {
                self.bump();
                is_virtual = true;
            } else if self.at_keyword(Keyword::Override) && self.at_method_modifier_next() {
                self.bump();
                is_override = true;
            } else {
                break;
            }
        }
        self.expect_keyword(Keyword::Function, "`function` to begin a method");
        let (name, name_span) = self.expect_member("method name");
        // `function name = overload { a, b };` inside `extension`/`implements`
        // (Phase 24).
        if self.at_punct(Punct::Eq) {
            self.bump();
            self.expect_keyword(Keyword::Overload, "`overload` after `function name =`");
            self.expect_punct(Punct::LBrace, "`{` to begin the overload group");
            let mut members = Vec::new();
            while !self.at_punct(Punct::RBrace) && !self.is_eof() {
                let (member, span) = self.expect_ident("overload member name");
                members.push((member, span));
                if !self.eat_punct(Punct::Comma) {
                    break;
                }
            }
            let end = self.expect_punct(Punct::RBrace, "`}` to close the overload group");
            self.eat_punct(Punct::Semi);
            return MethodDecl {
                id: self.next_id(),
                span: start.merge(end),
                name,
                name_span,
                is_async,
                is_virtual,
                is_override,
                is_trusted,
                attributes,
                params: Vec::new(),
                ret: None,
                ret_access: None,
                body: None,
                generics: Vec::new(),
                where_clause: None,
                overload_members: Some(members),
            };
        }
        let generics = if allow_generics {
            self.parse_optional_generics()
        } else {
            Vec::new()
        };
        self.expect_punct(Punct::LParen, "`(` after the method name");
        let params = self.parse_fn_params();
        self.expect_punct(Punct::RParen, "`)` after the parameter list");
        let (ret_access, ret) = if self.eat_punct(Punct::Colon) {
            let access = self.parse_ret_access();
            (access, Some(self.parse_type()))
        } else {
            (None, None)
        };
        let where_clause = if allow_generics {
            self.parse_where_clause()
        } else {
            None
        };
        let body = if self.at_punct(Punct::LBrace) {
            Some(self.parse_block())
        } else {
            self.eat_punct(Punct::Semi);
            None
        };
        let end = match (&body, &ret) {
            (Some(block), _) => block.span,
            (None, Some(ty)) => ty.span,
            (None, None) => name_span,
        };
        MethodDecl {
            id: self.next_id(),
            span: start.merge(end),
            name,
            name_span,
            is_async,
            is_virtual,
            is_override,
            is_trusted,
            attributes,
            params,
            ret,
            ret_access,
            body,
            generics,
            where_clause,
            overload_members: None,
        }
    }

    /// True when a `for (` is a C-style header (a `;` at paren depth 1 before the
    /// closing `)`), as opposed to a destructuring tuple pattern.
    pub(crate) fn for_paren_is_c_style(&self) -> bool {
        let mut depth = 0usize;
        for offset in 0..64 {
            let Some(token) = self.tokens.get(self.pos + offset) else {
                return false;
            };
            match &token.kind {
                TokenKind::Punct(Punct::LParen) => depth += 1,
                TokenKind::Punct(Punct::RParen) => {
                    if depth == 0 {
                        return false;
                    }
                    depth -= 1;
                    if depth == 0 {
                        return false;
                    }
                }
                TokenKind::Punct(Punct::Semi) if depth == 1 => return true,
                TokenKind::Eof => return false,
                _ => {}
            }
        }
        false
    }

    /// `distinct Name = Base;`.
    pub(crate) fn parse_distinct(&mut self, attributes: Vec<Attribute>) -> DistinctDecl {
        let start = self.bump().span;
        let (name, name_span) = self.expect_ident("distinct type name");
        self.expect_punct(Punct::Eq, "`=` in a `distinct` declaration");
        let base = self.parse_type();
        self.expect_punct(Punct::Semi, "`;` after a `distinct` declaration");
        let span = start.merge(base.span);
        DistinctDecl {
            id: self.next_id(),
            span,
            name,
            name_span,
            base,
            attributes,
        }
    }

    pub(crate) fn parse_struct(&mut self, attributes: Vec<Attribute>) -> StructDecl {
        let start = self.bump().span;
        let (name, name_span) = self.expect_ident("struct name");
        let generics = self.parse_optional_generics();
        self.expect_punct(Punct::LBrace, "`{` to begin the struct body");
        let mut fields = Vec::new();
        let mut methods = Vec::new();
        while !self.at_punct(Punct::RBrace) && !self.is_eof() {
            let before = self.pos;
            // S21 (Phase 24 §5.5): a struct body lists fields and `function`
            // members, like a class body; a method needs no trailing comma.
            if self.at_method_start() {
                methods.push(self.parse_method(true));
            } else {
                fields.push(self.parse_field());
            }
            self.eat_punct(Punct::Comma);
            if self.pos == before {
                self.bump();
            }
        }
        let end = self.expect_punct(Punct::RBrace, "`}` to close the struct body");
        StructDecl {
            id: self.next_id(),
            span: start.merge(end),
            name,
            name_span,
            generics,
            fields,
            methods,
            attributes,
        }
    }

    pub(crate) fn parse_enum(&mut self, attributes: Vec<Attribute>) -> EnumDecl {
        let start = self.bump().span;
        let (name, name_span) = self.expect_ident("enum name");
        let generics = self.parse_optional_generics();
        self.expect_punct(Punct::LBrace, "`{` to begin the enum body");
        let mut variants = Vec::new();
        while !self.at_punct(Punct::RBrace) && !self.is_eof() {
            // Phase 46 rev 13: each variant may carry its own leading
            // attributes (`@extraction_target`, `@must_handle`).
            let vattrs = self.parse_attributes();
            let vstart = self.span();
            let (vname, vname_span) = self.expect_ident("variant name");
            let mut payload = Vec::new();
            let mut field_names = None;
            let mut field_attributes = Vec::new();
            let mut end = vstart;
            if self.eat_punct(Punct::LParen) {
                while !self.at_punct(Punct::RParen) && !self.is_eof() {
                    let ty = self.parse_type();
                    payload.push(ty);
                    if !self.eat_punct(Punct::Comma) {
                        break;
                    }
                }
                end = self.expect_punct(Punct::RParen, "`)` after variant payload");
            } else if self.eat_punct(Punct::LBrace) {
                // Phase 46 P46.2.u2: a structured variant `V { f: T, … }`. Its payload
                // is the field types in declaration order; the names are kept alongside.
                let mut names = Vec::new();
                while !self.at_punct(Punct::RBrace) && !self.is_eof() {
                    let attrs = self.parse_attributes();
                    if attrs.iter().any(|a| a.path.as_ref() != "serde") {
                        self.error("E3212", "expected @serde on a named variant field");
                    }
                    field_attributes.push(attrs);
                    let (fname, _) = self.expect_member("field name");
                    self.expect_punct(Punct::Colon, "`:` after the field name");
                    payload.push(self.parse_type());
                    names.push(fname);
                    if !self.eat_punct(Punct::Comma) {
                        break;
                    }
                }
                end = self.expect_punct(Punct::RBrace, "`}` after the variant fields");
                field_names = Some(names);
            }
            // Phase 46 §2 / design §7: an explicit numeric discriminant
            // (`A = 3`) on a fieldless variant. A negative literal is `-<int>`.
            let mut discriminant = None;
            if self.eat_punct(Punct::Eq) {
                let negative = self.eat_punct(Punct::Minus);
                match self.kind().clone() {
                    TokenKind::IntLit { raw, base } => {
                        let span = self.bump().span;
                        let digits = raw
                            .trim_start_matches("0x")
                            .trim_start_matches("0o")
                            .trim_start_matches("0b");
                        let magnitude =
                            i64::from_str_radix(&digits.replace('_', ""), base).unwrap_or(0);
                        discriminant = Some(if negative { -magnitude } else { magnitude });
                        end = end.merge(span);
                    }
                    _ => {
                        self.error("E0002", "expected an integer discriminant after `=`");
                    }
                }
            }
            variants.push(VariantDecl {
                id: self.next_id(),
                span: vstart.merge(end),
                name: vname,
                name_span: vname_span,
                payload,
                field_names,
                field_attributes,
                discriminant,
                attributes: vattrs,
            });
            if !self.eat_punct(Punct::Comma) {
                break;
            }
        }
        let end = self.expect_punct(Punct::RBrace, "`}` to close the enum body");
        EnumDecl {
            id: self.next_id(),
            span: start.merge(end),
            name,
            name_span,
            generics,
            variants,
            attributes,
        }
    }

    /// Parses an optional **return-access intent** where a return type may be
    /// qualified (`: read T` / `: write T`, Phase 41 rev 8). The caller has
    /// already eaten the `:`. `read`/`write` mark the result a view; an absent
    /// qualifier (or `move`) keeps an ordinary owned result.
    fn parse_ret_access(&mut self) -> Option<Access> {
        let (_, access) = self.parse_intents();
        access
    }

    /// Records the single access modifier of a declaration. A second one is
    /// syntactically invalid (one slot in the grammar), so it is **E0002**; the
    /// first modifier is kept so parsing can continue and surface any further
    /// error. Phase 20 §5.2b.
    fn set_access(&mut self, access: &mut Option<Access>, next: Access) {
        if access.is_some() {
            self.error(
                "E0002",
                "expected a single access modifier (`read`, `write`, or `move`)",
            );
        } else {
            *access = Some(next);
        }
    }

    pub(crate) fn parse_intents(&mut self) -> (Option<StorageIntent>, Option<Access>) {
        let mut storage = None;
        let mut access = None;
        let start = self.span();
        // Phase 20 §5.2: the canonical order is `storage` before `access`
        // (`managed read`). An out-of-order form is still accepted and
        // normalized, but only during the transition and with **N2002**.
        let mut access_before_storage = false;
        // Phase 20 §5.2b: the grammar has a **single** access slot (`read`,
        // `write` or `move`). Two access modifiers (`read write x`,
        // `read move x`, `managed read write`) are syntactically invalid, so
        // the generic parse error **E0002** is the right outcome. It used to
        // accept the form silently and keep the last modifier.
        loop {
            match self.kind() {
                TokenKind::Keyword(Keyword::Managed) => {
                    // `managed` is a storage modifier only before a name or another modifier
                    // (`let managed x`); `let managed = 1;` binds the name (K1).
                    let modifier_next = self.nth_is_name(1)
                        || self.nth_at_keyword(1, Keyword::Move)
                        || self.nth_at_punct(1, Punct::LParen);
                    if storage.is_some() || !modifier_next {
                        break;
                    }
                    storage = Some(StorageIntent::Managed);
                    self.bump();
                }
                TokenKind::Keyword(Keyword::Read) => {
                    if storage.is_none() {
                        access_before_storage = true;
                    }
                    self.set_access(&mut access, Access::Read);
                    self.bump();
                }
                TokenKind::Keyword(Keyword::Write) => {
                    if storage.is_none() {
                        access_before_storage = true;
                    }
                    self.set_access(&mut access, Access::Write);
                    self.bump();
                }
                TokenKind::Keyword(Keyword::Move) => {
                    if storage.is_none() {
                        access_before_storage = true;
                    }
                    self.set_access(&mut access, Access::Move);
                    self.bump();
                }
                _ => break,
            }
        }
        if storage.is_some() && access_before_storage {
            self.report(
                diag::Diagnostic::new(
                    diag::Level::Note,
                    "N2002",
                    "`managed` is normalized before the access modifier \
                     (canonical form: `managed read`/`managed write`)",
                )
                .with_primary(start, "normalized storage/access order"),
            );
        }
        (storage, access)
    }

    pub(crate) fn parse_fn_params(&mut self) -> Vec<Param> {
        let mut params = Vec::new();
        while !self.at_punct(Punct::RParen) && !self.is_eof() {
            let start = self.span();
            let (storage, access) = self.parse_intents();
            let (name, name_span) = self.expect_ident("parameter name");
            let mut path = Vec::new();
            if name.as_ref() == "self" {
                // `read self.position`: the receiver access names its field path.
                while self.at_punct(Punct::Dot) {
                    self.bump();
                    let (field, _) = self.expect_ident("field name after `self.`");
                    path.push(field);
                }
            } else if self.at_punct(Punct::Dot) {
                // Phase 01 rev 22: only the `self` receiver takes a field path.
                let dot = self.span();
                self.report(
                    diag::Diagnostic::error(
                        "E0002",
                        "only `self` takes a field path after its access",
                    )
                    .with_primary(dot, "a field path belongs to the receiver"),
                );
                while self.at_punct(Punct::Dot) {
                    self.bump();
                    let _ = self.expect_ident("field name");
                }
            }
            let ty = if name.as_ref() == "self" && !self.at_punct(Punct::Colon) {
                // Receiver shorthand: `read self` (type inferred as `Self`).
                TypeRef {
                    id: self.next_id(),
                    span: name_span,
                    kind: TypeRefKind::Path {
                        segments: vec![TypeSegment {
                            name: sym("Self"),
                            args: Vec::new(),
                            span: name_span,
                            args_span: None,
                        }],
                    },
                }
            } else {
                self.expect_punct(Punct::Colon, "`:` after the parameter name");
                self.parse_type()
            };
            let span = start.merge(ty.span);
            params.push(Param {
                id: self.next_id(),
                span,
                storage,
                access,
                name,
                name_span,
                path,
                ty,
            });
            if !self.eat_punct(Punct::Comma) {
                break;
            }
        }
        params
    }

    // -- types -------------------------------------------------------------
}

/// The **E4923** diagnostic for an invalid integrated C import clause
/// (Phase 49 §7.1/§9).
fn c_import_error(span: span::Span, label: &str) -> Diagnostic {
    Diagnostic::error("E4923", "invalid `import c` clause")
        .with_primary(span, label)
        .with_note(Diagnostic::note(
            "syntax: `import c \"header.h\" as namespace;` (Phase 49 §7.1)",
        ))
}
