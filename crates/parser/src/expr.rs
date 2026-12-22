//! Expression parsing: Pratt operators, postfix, primary, closures, templates (pure move from `lib.rs`).

use ast::*;
use lexer::{Keyword, Punct, TokenKind};
use span::Span;
use symbol::{sym, Symbol};

use super::{
    assign_op, binop_of, is_expr_start, is_move_target, is_positional_keyword, is_projected,
    pattern_has_move, Parser,
};

impl Parser {
    pub(crate) fn parse_expr(&mut self) -> Expr {
        if !self.enter_nesting() {
            return self.overflow_expr();
        }
        let expr = self.parse_assign();
        self.leave_nesting();
        expr
    }

    /// Parses an expression that a block immediately follows — `for … of/in <expr>
    /// { … }` and the scrutinee of a conditional binding. The head primary
    /// may not read `IDENT { … }` as a shorthand struct literal, because that `{`
    /// opens the body; a nested literal keeps the shorthand.
    pub(crate) fn parse_expr_before_block(&mut self) -> Expr {
        self.leading_block_expr = true;
        let expr = self.parse_expr();
        self.leading_block_expr = false;
        expr
    }

    pub(crate) fn parse_assign(&mut self) -> Expr {
        let lhs = self.parse_range();
        if let Some(op) = assign_op(self.kind()) {
            self.bump();
            let rhs = self.nested(Self::overflow_expr, Self::parse_assign);
            let span = lhs.span.merge(rhs.span);
            let id = self.next_id();
            return Expr {
                id,
                span,
                kind: ExprKind::Assign {
                    target: Box::new(lhs),
                    value: Box::new(rhs),
                    op,
                },
            };
        }
        lhs
    }

    pub(crate) fn parse_range(&mut self) -> Expr {
        let start = self.span();
        // Leading `..` / `..=`.
        if self.at_punct(Punct::DotDot) || self.at_punct(Punct::DotDotEq) {
            let inclusive = self.at_punct(Punct::DotDotEq);
            self.bump();
            let end = if is_expr_start(self.kind()) {
                Some(Box::new(self.parse_binary(0)))
            } else {
                None
            };
            let span = match &end {
                Some(e) => start.merge(e.span),
                None => start,
            };
            let id = self.next_id();
            self.check_range_chain();
            return Expr {
                id,
                span,
                kind: ExprKind::Range {
                    start: None,
                    end,
                    inclusive,
                },
            };
        }

        let lhs = self.parse_binary(0);
        if self.at_punct(Punct::DotDot) || self.at_punct(Punct::DotDotEq) {
            let inclusive = self.at_punct(Punct::DotDotEq);
            self.bump();
            let end = if is_expr_start(self.kind()) {
                Some(Box::new(self.parse_binary(0)))
            } else {
                None
            };
            let span = match &end {
                Some(e) => lhs.span.merge(e.span),
                None => lhs.span,
            };
            let id = self.next_id();
            self.check_range_chain();
            return Expr {
                id,
                span,
                kind: ExprKind::Range {
                    start: Some(Box::new(lhs)),
                    end,
                    inclusive,
                },
            };
        }
        lhs
    }

    pub(crate) fn check_range_chain(&mut self) {
        if self.at_punct(Punct::DotDot) || self.at_punct(Punct::DotDotEq) {
            self.error("E0006", "range operator `..` is non-associative");
        }
    }

    pub(crate) fn parse_binary(&mut self, min_bp: u8) -> Expr {
        let base = self.nesting;
        let mut lhs = self.parse_unary();
        loop {
            if self.at_keyword(Keyword::Is) {
                let bp = 5;
                if bp < min_bp {
                    break;
                }
                self.bump();
                // Phase 03 rev 30: `value is .Variant` names the variant of the scrutinee's
                // own enum; the segment keeps the leading dot as a marker.
                let ty = if self.at_punct(Punct::Dot) {
                    let dot = self.bump().span;
                    let (name, name_span) = self.expect_ident("a variant name after `.`");
                    TypeRef {
                        id: self.next_id(),
                        span: dot.merge(name_span),
                        kind: TypeRefKind::Path {
                            segments: vec![TypeSegment {
                                name: Symbol::from(format!(".{name}").as_str()),
                                args: Vec::new(),
                                span: name_span,
                                args_span: None,
                            }],
                        },
                    }
                } else {
                    self.parse_type()
                };
                let span = lhs.span.merge(ty.span);
                let id = self.next_id();
                lhs = Expr {
                    id,
                    span,
                    kind: ExprKind::Is {
                        scrutinee: Box::new(lhs),
                        ty,
                    },
                };
                if !self.enter_nesting() {
                    break;
                }
                continue;
            }
            let Some((op, bp)) = binop_of(self.kind()) else {
                break;
            };
            if bp < min_bp {
                break;
            }
            self.bump();
            // `??` is right-associative: parsing its right operand at the same
            // binding power lets a following `??` nest to the right. Every
            // other operator stays left-associative (min_bp = bp + 1).
            let rhs = if matches!(op, BinOp::Coalesce) {
                self.nested(Self::overflow_expr, |p| p.parse_binary(bp))
            } else {
                self.parse_binary(bp + 1)
            };
            let span = lhs.span.merge(rhs.span);
            let id = self.next_id();
            lhs = Expr {
                id,
                span,
                kind: ExprKind::Binary {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
            };
            if !self.enter_nesting() {
                break;
            }
        }
        self.nesting = base;
        lhs
    }

    /// The operand of a prefix operator: one nesting level deeper (P01.5.6.2).
    fn parse_prefix_operand(&mut self) -> Expr {
        if !self.enter_nesting() {
            return self.overflow_expr();
        }
        let operand = self.parse_unary();
        self.leave_nesting();
        operand
    }

    pub(crate) fn parse_unary(&mut self) -> Expr {
        let start = self.span();
        // Phase 47 §3/§27: `await operand` — the suspension point of an async task.
        // `await` stays a contextual word, and the operand must begin with a *name*:
        // every form the design writes is `await f(…)` or `await module.f(…)`, and
        // requiring a name leaves an ordinary expression that starts with a binding
        // called `await` (`await + 1`) parsing exactly as it did before.
        if matches!(self.kind(), TokenKind::Ident(name) if name.as_ref() == "await")
            && matches!(
                self.tokens.get(self.pos + 1).map(|t| &t.kind),
                Some(TokenKind::Ident(_))
            )
        {
            self.bump();
            let operand = self.parse_prefix_operand();
            let span = start.merge(operand.span);
            return Expr {
                id: self.next_id(),
                span,
                kind: ExprKind::Await(Box::new(operand)),
            };
        }
        if self.at_keyword(Keyword::Try) {
            return self.parse_try_else();
        }
        if self.at_keyword(Keyword::Move) {
            self.bump();
            let operand = self.parse_prefix_operand();
            // Phase 01 §3.4: `move` consumes a place (`call(move file)`); a
            // literal or an arbitrary rvalue is not a move target.
            if !is_move_target(&operand) {
                self.report(
                    diag::Diagnostic::error("E0002", "`move` requires a place expression")
                        .with_primary(operand.span, "not a place"),
                );
            }
            // Phase 28 §13.2: the projected `move` expression form is gated
            // with the same flag as the `let move` binding form.
            if !self.features.partial_moves && is_projected(&operand) {
                let message = "partial moves are not supported in this version";
                self.report(
                    diag::Diagnostic::error("E0012", message).with_primary(operand.span, message),
                );
            }
            let span = start.merge(operand.span);
            let id = self.next_id();
            return Expr {
                id,
                span,
                kind: ExprKind::Move(Box::new(operand)),
            };
        }
        let op = match self.kind() {
            TokenKind::Punct(Punct::Minus) => Some(UnOp::Neg),
            TokenKind::Punct(Punct::Bang) => Some(UnOp::Not),
            TokenKind::Punct(Punct::Tilde) => Some(UnOp::BitNot),
            _ => None,
        };
        if let Some(op) = op {
            self.bump();
            let operand = self.parse_prefix_operand();
            let span = start.merge(operand.span);
            let id = self.next_id();
            return Expr {
                id,
                span,
                kind: ExprKind::Unary {
                    op,
                    operand: Box::new(operand),
                },
            };
        }
        self.parse_postfix()
    }

    /// True at the start of a *generic* type receiver used as an expression
    /// base, i.e. `Type<Args>.member` / `Type<Args>(…)`, or its qualified form
    /// `module.Type<Args>(…)` (the plain `Type.member` case needs no special
    /// handling — resolution decides type vs value).
    ///
    /// An optional `IDENT ('.' IDENT)*` prefix is skipped so the `<` may follow
    /// a dotted path; the generic group must close onto a `.` or `(`, which
    /// keeps `a < b` and `a < b > c` as comparisons (Phase 01 rev 5).
    pub(crate) fn at_type_receiver_start(&self) -> bool {
        if !matches!(self.kind(), TokenKind::Ident(_)) {
            return false;
        }
        // Skip an optional qualified-path prefix: IDENT ('.' IDENT)*.
        let mut start = 1usize;
        loop {
            if start >= 64 {
                return false;
            }
            match self.tokens.get(self.pos + start).map(|t| &t.kind) {
                Some(TokenKind::Punct(Punct::Lt)) => break,
                Some(TokenKind::Punct(Punct::Dot)) => {
                    if !self.nth_is_name(start + 1) {
                        return false;
                    }
                    start += 2;
                }
                _ => return false,
            }
        }
        let mut depth: i32 = 0;
        // Brackets opened *inside* the candidate argument list (tuple and array
        // types). A closer with no opener in the list closes an enclosing group
        // (`(a < b), c > (d)`), so the `<` was a comparison, not a type-argument
        // list. A semicolon inside brackets separates a fixed array length.
        let mut open: i32 = 0;
        // Scan to the matching `>` — no fixed token window. A 64-token cap used
        // to end the scan early on a deeply nested argument list (`size_of<Box<
        // Box<…<i32>…>>>()`, ≈ 2 tokens per level), so the `<` was not
        // recognised and the expression failed to parse (E0002) while the same
        // nesting in a type annotation was fine. `Eof`/`None` still ends the
        // scan, so a `<` that never closes is rejected as before.
        for offset in start..self.tokens.len() {
            match self.tokens.get(self.pos + offset).map(|t| &t.kind) {
                Some(TokenKind::Punct(Punct::LParen | Punct::LBracket)) => open += 1,
                Some(TokenKind::Punct(Punct::RParen | Punct::RBracket)) => {
                    open -= 1;
                    if open < 0 {
                        return false;
                    }
                }
                Some(TokenKind::Punct(Punct::Semi)) if open > 0 => continue,
                Some(TokenKind::Punct(Punct::Semi | Punct::LBrace | Punct::RBrace)) => {
                    return false;
                }
                Some(TokenKind::Punct(Punct::Lt)) => depth += 1,
                Some(TokenKind::Punct(Punct::Gt)) => {
                    depth -= 1;
                    if depth <= 0 {
                        return self.nth_at_punct(offset + 1, Punct::Dot)
                            || self.nth_at_punct(offset + 1, Punct::LParen);
                    }
                }
                Some(TokenKind::Punct(Punct::Shr)) => {
                    depth -= 2;
                    if depth <= 0 {
                        return self.nth_at_punct(offset + 1, Punct::Dot)
                            || self.nth_at_punct(offset + 1, Punct::LParen);
                    }
                }
                Some(TokenKind::Eof) | None => return false,
                _ => {}
            }
        }
        false
    }

    /// Parses a qualified generic type receiver in expression position
    /// (`module.Type<Args>(…)` / `module.Type<Args>.member`), stopping right
    /// after the segment that carries the type arguments. Only called when
    /// [`Parser::at_type_receiver_start`] matched a dotted prefix; the leading
    /// segment therefore carries no arguments.
    fn parse_qualified_type_receiver(&mut self) -> TypeRef {
        let start = self.span();
        let (name, name_span) = self.expect_ident("type name");
        let (args, args_span) = self.parse_optional_type_args();
        let mut segments = vec![TypeSegment {
            name,
            args,
            span: name_span,
            args_span,
        }];
        while self.at_punct(Punct::Dot) {
            self.bump();
            let (name, name_span) = self.expect_ident("type segment after `.`");
            let (args, args_span) = self.parse_optional_type_args();
            let has_args = !args.is_empty();
            segments.push(TypeSegment {
                name,
                args,
                span: name_span,
                args_span,
            });
            if has_args {
                break;
            }
        }
        let span = self.span_after_primary(start);
        TypeRef {
            id: self.next_id(),
            span,
            kind: TypeRefKind::Path { segments },
        }
    }

    /// Whether the current `write` is the access mark of the argument that
    /// follows (S16), rather than the contextual keyword used as a name
    /// (Phase 01 §3.1 rev 15, A01-16).
    ///
    /// `write` stays a name when nothing that starts a value follows it: the
    /// end of the list (`f(write)`), a separator (`f(write, y)`) or a call /
    /// path continuation (`write(x)`, `write.x`). The parenthesised form is
    /// deliberately excluded - a value in parentheses is not a place, so
    /// `f(write (x))` keeps reading as the call.
    fn at_write_mark(&self) -> bool {
        if !self.at_keyword(Keyword::Write) {
            return false;
        }
        match self.tokens.get(self.pos + 1) {
            Some(next) => {
                is_expr_start(&next.kind) && !matches!(next.kind, TokenKind::Punct(Punct::LParen))
            }
            None => false,
        }
    }

    /// An argument, with the optional `write` mark (S16).
    fn parse_arg(&mut self) -> Expr {
        if self.at_write_mark() {
            let start = self.span();
            self.bump();
            let value = self.parse_expr();
            let span = start.merge(value.span);
            let id = self.next_id();
            return Expr {
                id,
                span,
                kind: ExprKind::Arg {
                    access: Access::Write,
                    value: Box::new(value),
                },
            };
        }
        self.parse_expr()
    }

    pub(crate) fn parse_postfix(&mut self) -> Expr {
        // Read before `parse_primary` clears the flag: `Enum.Variant { … }` obeys the
        // same shorthand rule as `Name { … }` (see `at_named_field_start`).
        let allow_shorthand = !self.leading_block_expr;
        let base = self.nesting;
        let mut expr = if self.at_type_receiver_start() {
            let ty = if self.nth_at_punct(1, Punct::Lt) {
                self.parse_type_no_dot()
            } else {
                self.parse_qualified_type_receiver()
            };
            let span = ty.span;
            Expr {
                id: self.next_id(),
                span,
                kind: ExprKind::TypeRef(Box::new(ty)),
            }
        } else {
            self.parse_primary()
        };
        loop {
            if self.at_punct(Punct::LParen) {
                self.bump();
                let mut args = Vec::new();
                while !self.at_punct(Punct::RParen) && !self.is_eof() {
                    args.push(self.parse_arg());
                    if !self.eat_punct(Punct::Comma) {
                        break;
                    }
                }
                let end = self.expect_punct(Punct::RParen, "`)` after arguments");
                let span = expr.span.merge(end);
                let id = self.next_id();
                expr = Expr {
                    id,
                    span,
                    kind: ExprKind::Call {
                        callee: Box::new(expr),
                        args,
                    },
                };
                if !self.enter_nesting() {
                    break;
                }
            } else if self.at_punct(Punct::Colon)
                && self.nth_at_punct(1, Punct::Colon)
                && self.nth_at_punct(2, Punct::Lt)
            {
                self.bump();
                self.bump();
                let _ = self.parse_optional_type_args();
                self.error(
                    "E3510",
                    "`::<…>` was removed; use type-as-receiver (`Type.member(…)`)",
                );
                let span = expr.span.merge(self.span_after_primary(expr.span));
                let id = self.next_id();
                expr = Expr {
                    id,
                    span,
                    kind: ExprKind::Error,
                };
                if !self.enter_nesting() {
                    break;
                }
            } else if self.at_punct(Punct::Dot) && self.nth_at_punct(1, Punct::LParen) {
                // Phase 55 §2.1 item 5: `e.(f)` — the field projection. `f` is a
                // name resolved to a `for field` handle.
                self.bump();
                self.bump();
                let handle = self.parse_expr();
                let end = self.expect_punct(Punct::RParen, "`)` after the field handle");
                let span = expr.span.merge(end);
                let id = self.next_id();
                expr = Expr {
                    id,
                    span,
                    kind: ExprKind::Projection {
                        base: Box::new(expr),
                        handle: Box::new(handle),
                    },
                };
                if !self.enter_nesting() {
                    break;
                }
            } else if self.at_punct(Punct::Dot) {
                self.bump();
                // Field name, or a tuple index (`t.0`).
                // A member name is a name token (an identifier or a contextual
                // keyword such as `of`, Phase 01 rev 6), or a tuple index.
                let (name, name_span) = if let Some(name) = self.member_name() {
                    let span = self.span();
                    self.bump();
                    (name, span)
                } else {
                    match self.kind().clone() {
                        TokenKind::IntLit { raw, .. } => {
                            let span = self.span();
                            self.bump();
                            (sym(&raw), span)
                        }
                        _ => {
                            self.error("E0002", "expected a field name or tuple index after `.`");
                            (sym("<error>"), self.span())
                        }
                    }
                };
                let span = expr.span.merge(name_span);
                // `Enum.Variant { f: e, … }` (P46.2.u2): a structured-variant
                // construction, only on a type receiver, under the struct-literal rule.
                // The receiver may be module-qualified (`fs.Mode.Write { ... }`): a
                // chain of field accesses rooted at a path is resolved like a
                // qualified type receiver.
                if is_type_receiver_candidate(&expr)
                    && self.at_punct(Punct::LBrace)
                    && self.at_named_field_start(allow_shorthand)
                {
                    let (fields, end) = self.parse_field_inits();
                    expr = Expr {
                        id: self.next_id(),
                        span: span.merge(end),
                        kind: ExprKind::VariantStructLit {
                            base: Box::new(expr),
                            variant: name,
                            variant_span: name_span,
                            fields,
                        },
                    };
                    if !self.enter_nesting() {
                        break;
                    }
                    continue;
                }
                let id = self.next_id();
                expr = Expr {
                    id,
                    span,
                    kind: ExprKind::Field {
                        base: Box::new(expr),
                        name,
                        name_span,
                    },
                };
                if !self.enter_nesting() {
                    break;
                }
            } else if self.at_punct(Punct::LBracket) {
                self.bump();
                let index = self.parse_expr();
                let end = self.expect_punct(Punct::RBracket, "`]` after the index");
                let span = expr.span.merge(end);
                let id = self.next_id();
                expr = Expr {
                    id,
                    span,
                    kind: ExprKind::Index {
                        base: Box::new(expr),
                        index: Box::new(index),
                    },
                };
                if !self.enter_nesting() {
                    break;
                }
            } else {
                break;
            }
        }
        self.nesting = base;
        expr
    }

    /// `parallel [options] for ... { ... }` as a value (Phase 47 rev 64, H1). A body with an
    /// iteration-level `try e else return` makes the loop a `Result<void, ParallelFailure<E>>`
    /// expression: each such residual records its error and ends the iteration, the failure
    /// frame opens before the loop and the aggregate is the block's value. Without a residual
    /// the value is the unit block.
    fn parse_parallel_for_expr(&mut self) -> Expr {
        let start = self.bump().span;
        let options = self.parse_parallel_options();
        let is_loop = self.at_keyword(Keyword::For);
        let (block, span) = if is_loop {
            let loop_stmt = self.parse_for();
            let span = start.merge(loop_stmt.span);
            (
                Block {
                    id: self.next_id(),
                    span,
                    stmts: vec![loop_stmt],
                },
                span,
            )
        } else {
            let body = self.parse_block();
            let span = start.merge(body.span);
            (body, span)
        };
        let make = |this: &mut Self, block: Block, options| Stmt {
            id: this.next_id(),
            span,
            kind: StmtKind::Parallel {
                body: block,
                iteration: is_loop,
                options,
            },
        };
        let original = make(self, block.clone(), options.clone());
        let mut lowered_block = block;
        let handle = sym("$failures");
        let failure = sym("$failure");
        let mut next = || {
            let id = NodeId(self.next_node);
            self.next_node += 1;
            id
        };
        let rewritten = if is_loop {
            match lowered_block.stmts.first_mut() {
                Some(Stmt {
                    kind: StmtKind::For { body, .. },
                    ..
                }) => ast::residual::rewrite_failures(body, handle.clone(), failure, &mut next),
                _ => 0,
            }
        } else {
            ast::residual::rewrite_node_failures(
                &mut lowered_block,
                handle.clone(),
                failure,
                &mut next,
            )
        };
        let parallel = make(self, lowered_block, options);
        let mut stmts = Vec::new();
        if rewritten == 0 {
            stmts.push(parallel);
        } else {
            let begin_callee = {
                let mut next = || {
                    let id = NodeId(self.next_node);
                    self.next_node += 1;
                    id
                };
                ast::residual::std_parallel_path("begin_failures", span, &mut next)
            };
            let begin = Expr {
                id: self.next_id(),
                span,
                kind: ExprKind::Call {
                    callee: Box::new(begin_callee),
                    args: Vec::new(),
                },
            };
            stmts.push(Stmt {
                id: self.next_id(),
                span,
                kind: StmtKind::Let {
                    storage: None,
                    access: None,
                    placeholder_name: handle.clone(),
                    name_span: span,
                    ty: None,
                    init: Some(begin),
                    attributes: Vec::new(),
                    pat: None,
                    parallel: None,
                    is_const: false,
                },
            });
            if is_loop {
                stmts.push(parallel);
            } else {
                // A failing node leaves the region with `break`, so the region runs inside a
                // one-shot loop (Phase 47 rev 66: fail-fast, no later node starts).
                let brk = Stmt {
                    id: self.next_id(),
                    span,
                    kind: StmtKind::Break,
                };
                let cond = Expr {
                    id: self.next_id(),
                    span,
                    kind: ExprKind::Literal(Literal::Bool(true)),
                };
                let body = Block {
                    id: self.next_id(),
                    span,
                    stmts: vec![parallel, brk],
                };
                stmts.push(Stmt {
                    id: self.next_id(),
                    span,
                    kind: StmtKind::While { cond, body },
                });
            }
            let finish_callee = {
                let mut next = || {
                    let id = NodeId(self.next_node);
                    self.next_node += 1;
                    id
                };
                ast::residual::std_parallel_path("finish_failures", span, &mut next)
            };
            let arg = Expr {
                id: self.next_id(),
                span,
                kind: ExprKind::Path(handle),
            };
            let finish = Expr {
                id: self.next_id(),
                span,
                kind: ExprKind::Call {
                    callee: Box::new(finish_callee),
                    args: vec![arg],
                },
            };
            stmts.push(Stmt {
                id: self.next_id(),
                span,
                kind: StmtKind::Expr(finish),
            });
        }
        let lowered = Expr {
            id: self.next_id(),
            span,
            kind: ExprKind::Block(Block {
                id: self.next_id(),
                span,
                stmts,
            }),
        };
        Expr {
            id: self.next_id(),
            span,
            kind: ExprKind::ParallelFor {
                original: Box::new(original),
                lowered: Box::new(lowered),
            },
        }
    }

    pub(crate) fn parse_primary(&mut self) -> Expr {
        let start = self.span();
        // The head of an expression a block follows may not open a shorthand struct
        // literal (`for x in xs { y }`): that `{` is the body. Cleared here, so only
        // the head is affected and a nested literal (`f(Position { x, y })`) keeps
        // the shorthand.
        let allow_shorthand = !self.leading_block_expr;
        self.leading_block_expr = false;
        // Phase-01 §3.1 (rev 15): `of`, `build`, `read` and `write` are
        // **contextual** — they may also name a binding, field, member, parameter or
        // type-path segment. In expression position none of their constructs applies
        // (`read`/`write` qualify a declaration, `of` belongs to `for ... of` and
        // `build` to an item), so the head is an ordinary path: `build()` calls a
        // function named `build`. (A01-16: it used to be "expected an expression",
        // which made such a function uncallable.)
        // Phase 47 rev 64 (H1): `parallel for` in expression position is a value.
        if self.at_parallel_form() {
            return self.parse_parallel_for_expr();
        }
        let head = match self.kind() {
            TokenKind::Keyword(Keyword::Of) => TokenKind::Ident(sym("of")),
            TokenKind::Keyword(Keyword::Read) => TokenKind::Ident(sym("read")),
            TokenKind::Keyword(Keyword::Write) => TokenKind::Ident(sym("write")),
            TokenKind::Keyword(Keyword::Build) => TokenKind::Ident(sym("build")),
            TokenKind::Keyword(word) if is_positional_keyword(*word) => {
                TokenKind::Ident(sym(word.as_str()))
            }
            other => other.clone(),
        };
        let kind = match head {
            TokenKind::IntLit { raw, base } => {
                self.bump();
                ExprKind::Literal(Literal::Int { raw, base })
            }
            TokenKind::FloatLit(raw) => {
                self.bump();
                ExprKind::Literal(Literal::Float(raw))
            }
            TokenKind::StrLit(value) => {
                self.bump();
                ExprKind::Literal(Literal::Str(value))
            }
            TokenKind::CharLit(value) => {
                self.bump();
                ExprKind::Literal(Literal::Char(value))
            }
            TokenKind::Keyword(Keyword::True) => {
                self.bump();
                ExprKind::Literal(Literal::Bool(true))
            }
            TokenKind::Keyword(Keyword::False) => {
                self.bump();
                ExprKind::Literal(Literal::Bool(false))
            }
            // S01: `Ok`/`Err` are prelude names. Followed by `(` they build a
            // `Result`; anywhere else they are an ordinary name (the `Ident` arm).
            TokenKind::Ident(name)
                if matches!(name.as_ref(), "Ok" | "Err") && self.nth_at_punct(1, Punct::LParen) =>
            {
                let is_ok = name.as_ref() == "Ok";
                self.bump();
                self.expect_punct(Punct::LParen, "`(` after `Ok`/`Err`");
                let value = self.parse_expr();
                self.expect_punct(Punct::RParen, "`)` after the value");
                ExprKind::ResultCtor {
                    is_ok,
                    value: Box::new(value),
                }
            }
            TokenKind::Ident(name) => {
                self.bump();
                // Phase 03's `Name { field: value, … }` construction (Phase 01's
                // `StructLit`): recognized when the brace opens onto a named field
                // (`IDENT :`) or a shorthand entry (`IDENT ,` / a lone `IDENT }`,
                // Phase 01 rev 2's frozen decision 12). A `:` right after the first
                // identifier inside a block is never valid statement syntax and a
                // block's first statement can never be `IDENT ,`, so neither shape
                // mistakes a block for a field list; the lone `IDENT }` shape is
                // disabled at the head of an expression a block follows
                // (`allow_shorthand`). An empty literal (`Name { }`) is not
                // recognized, since an empty block is (`if (c) { }`).
                if self.at_punct(Punct::LBrace) && self.at_named_field_start(allow_shorthand) {
                    return self.parse_struct_literal(name, start);
                }
                ExprKind::Path(name)
            }
            // Phase 51 §7.1 (P51-09): a leading `.` in expression position is a
            // *contextual enum value* (`file.decode(.base64)`): it names a fieldless
            // variant of the enum the position expects, so it carries no type of
            // its own. `..` is its own token, so a single `Dot` here is unambiguous.
            TokenKind::Punct(Punct::Dot) => {
                self.bump();
                let (name, name_span) = self.expect_ident("a variant name after `.`");
                // A payload is written qualified (`Enum.V(args)` / `Enum.V { f: e }`, phase-46
                // P46.2.u16). The leading form with its payload is E0307, reported once: the
                // payload is consumed and the expression is an error (no E0304/E0306 cascade).
                let payload_form = if self.at_punct(Punct::LParen) {
                    self.bump();
                    while !self.at_punct(Punct::RParen) && !self.is_eof() {
                        let _ = self.parse_expr();
                        if !self.eat_punct(Punct::Comma) {
                            break;
                        }
                    }
                    self.expect_punct(Punct::RParen, "`)` after arguments");
                    Some(format!("`Enum.{name}(args)`"))
                } else if self.at_punct(Punct::LBrace) && self.at_named_field_start(false) {
                    let _ = self.parse_field_inits();
                    Some(format!("`Enum.{name} {{ f: e }}`"))
                } else {
                    None
                };
                if let Some(form) = payload_form {
                    let message = format!(
                        "a payload variant is written qualified, as {form}, not with a leading `.`"
                    );
                    self.report(
                        diag::Diagnostic::error("E0307", message)
                            .with_primary(name_span, "leading `.` on a variant with a payload"),
                    );
                    ExprKind::Error
                } else {
                    ExprKind::ContextualVariant { name, name_span }
                }
            }
            TokenKind::Punct(Punct::LBrace) => {
                let block = self.parse_block();
                ExprKind::Block(block)
            }
            TokenKind::Keyword(Keyword::If) => {
                return self.parse_if_expr();
            }
            // Phase 46 §2 (P46.2.u7): `match` in expression position.
            TokenKind::Keyword(Keyword::Match) => {
                return self.parse_match_expr();
            }
            TokenKind::TemplateStart => {
                return self.parse_template();
            }
            TokenKind::Punct(Punct::LParen) if self.looks_like_closure() => {
                return self.parse_closure();
            }
            TokenKind::Punct(Punct::LParen) => {
                self.bump();
                if self.at_punct(Punct::RParen) {
                    let end = self.bump().span;
                    return Expr {
                        id: self.next_id(),
                        span: start.merge(end),
                        kind: ExprKind::Tuple(Vec::new()),
                    };
                }
                let mut first = self.parse_expr();
                if self.at_punct(Punct::Comma) {
                    let mut elems = vec![first];
                    while self.eat_punct(Punct::Comma) {
                        if self.at_punct(Punct::RParen) {
                            break;
                        }
                        elems.push(self.parse_expr());
                    }
                    let end = self.expect_punct(Punct::RParen, "`)` after the tuple");
                    return Expr {
                        id: self.next_id(),
                        span: start.merge(end),
                        kind: ExprKind::Tuple(elems),
                    };
                }
                let end = self.expect_punct(Punct::RParen, "`)` to close the group");
                first.span = first.span.merge(end);
                return first;
            }
            TokenKind::Punct(Punct::LBracket) => {
                self.bump();
                // Phase 54 §2.6 item 3: `[value; N]` is the repetition form.
                if !self.at_punct(Punct::RBracket) {
                    let first = self.parse_expr();
                    if self.eat_punct(Punct::Semi) {
                        let count = self.parse_expr();
                        let end =
                            self.expect_punct(Punct::RBracket, "`]` after the repetition count");
                        return Expr {
                            id: self.next_id(),
                            span: start.merge(end),
                            kind: ExprKind::ArrayRepeat {
                                value: Box::new(first),
                                count: Box::new(count),
                            },
                        };
                    }
                    let mut elems = vec![first];
                    while self.eat_punct(Punct::Comma) {
                        if self.at_punct(Punct::RBracket) {
                            break;
                        }
                        elems.push(self.parse_expr());
                    }
                    let end = self.expect_punct(Punct::RBracket, "`]` after the array");
                    return Expr {
                        id: self.next_id(),
                        span: start.merge(end),
                        kind: ExprKind::Array(elems),
                    };
                }
                let end = self.bump().span;
                return Expr {
                    id: self.next_id(),
                    span: start.merge(end),
                    kind: ExprKind::Array(Vec::new()),
                };
            }
            _ => {
                self.error("E0002", "expected an expression");
                ExprKind::Error
            }
        };
        let span = if self.pos > 0 {
            start.merge(self.tokens[self.pos - 1].span)
        } else {
            start
        };
        Expr {
            id: self.next_id(),
            span,
            kind,
        }
    }

    /// True when the `{` at the cursor opens a struct-literal field list: a
    /// **named** field (`IDENT :`) or, when `allow_shorthand` is set, a
    /// **shorthand** entry — `IDENT ,` (more entries follow) or a lone `IDENT }`
    /// — which means `IDENT: IDENT`. A `:` after the first identifier inside a
    /// block is never valid statement syntax, and a block's first statement can
    /// never be `IDENT ,`, so neither the named shape nor the multi-entry
    /// shorthand shape can mistake a block for a field list. A lone `IDENT }` is
    /// the one shape a block can also spell (`for x in xs { y }`), so the caller
    /// disables it (`allow_shorthand = false`) where a block follows the
    /// expression.
    fn at_named_field_start(&self, allow_shorthand: bool) -> bool {
        // A01-18: any keyword may name a field (`expect_member`), including the statement
        // starters that `nth_is_name` leaves out (`match`): `KEYWORD :` inside a brace is never
        // a statement, so the named shape is unambiguous.
        if matches!(
            self.tokens.get(self.pos + 1).map(|t| &t.kind),
            Some(TokenKind::Keyword(_))
        ) && matches!(
            self.tokens.get(self.pos + 2).map(|t| &t.kind),
            Some(TokenKind::Punct(Punct::Colon))
        ) {
            return true;
        }
        if !self.nth_is_name(1) {
            return false;
        }
        match self.tokens.get(self.pos + 2).map(|t| &t.kind) {
            Some(TokenKind::Punct(Punct::Colon)) => true,
            Some(TokenKind::Punct(Punct::Comma | Punct::RBrace)) => allow_shorthand,
            _ => false,
        }
    }

    /// `Name { field: value, … }` — Phase 01's `StructLit` expression under Phase 03's
    /// construction rule (every field exactly once, each value unified with its field's
    /// type). A bare field name is the frozen shorthand (`Position { x, y }`, Phase 01
    /// rev 2 decision 12): `x` means `x: x`. The parser synthesises the `Path` for the
    /// value, so every later stage (resolve, check, HIR, codegen) sees the explicit
    /// form and `FieldInit.value` is always `Some` for a parsed literal.
    fn parse_struct_literal(&mut self, path: Symbol, start: Span) -> Expr {
        let (fields, end) = self.parse_field_inits();
        Expr {
            id: self.next_id(),
            span: start.merge(end),
            kind: ExprKind::StructLit {
                path,
                name_span: start,
                fields,
            },
        }
    }

    /// The `{ field: value, … }` list of a struct or structured-variant literal,
    /// with its closing `}` span (shared by both forms, phase-46 P46.2.u2).
    fn parse_field_inits(&mut self) -> (Vec<FieldInit>, Span) {
        self.expect_punct(Punct::LBrace, "`{`");
        let mut fields = Vec::new();
        while !self.at_punct(Punct::RBrace) && !self.is_eof() {
            let (name, name_span) = self.expect_member("field name");
            let value = if self.eat_punct(Punct::Colon) {
                self.parse_expr()
            } else {
                // Shorthand: the value is the field's own name.
                Expr {
                    id: self.next_id(),
                    span: name_span,
                    kind: ExprKind::Path(name.clone()),
                }
            };
            let span = name_span.merge(value.span);
            fields.push(FieldInit {
                span,
                name,
                name_span,
                value: Some(value),
            });
            if !self.eat_punct(Punct::Comma) {
                break;
            }
        }
        let end = self.expect_punct(Punct::RBrace, "`}` after the field list");
        (fields, end)
    }

    pub(crate) fn parse_if_expr(&mut self) -> Expr {
        let start = self.bump().span;
        let cond = self.parse_paren_condition("if");
        let then = self.parse_block();
        let els = self.parse_else_expr();
        let span = start.merge(els.as_ref().map(|e| e.span).unwrap_or(then.span));
        Expr {
            id: self.next_id(),
            span,
            kind: ExprKind::If {
                cond: Box::new(cond),
                then,
                els,
            },
        }
    }

    /// Phase 46 §2 (P46.2.u7): `match` in **expression** position. The scrutinee
    /// is parenthesized like the statement form, and the arms are shared with it.
    pub(crate) fn parse_match_expr(&mut self) -> Expr {
        let start = self.bump().span; // `match`
                                      // A01-18: `match` is a reserved word, so `print(match)`, `let x = match;` and
                                      // `S { match: 3 }` are not names. Without the `(` that opens a scrutinee this is not
                                      // a `match` expression at all: report once and stop, instead of reading arms from
                                      // whatever follows.
        if !self.at_punct(Punct::LParen) {
            self.error(
                "E0002",
                "`match` is a reserved word; expected an expression (a `match` expression is `match (value) { pattern => result, ... }`)",
            );
            return Expr {
                id: self.next_id(),
                span: start,
                kind: ExprKind::Error,
            };
        }
        let scrutinee = self.parse_paren_condition("match");
        self.expect_punct(Punct::LBrace, "`{` after the match scrutinee");
        let arms = self.parse_match_arms();
        let end = self.expect_punct(Punct::RBrace, "`}` after the match arms");
        Expr {
            id: self.next_id(),
            span: start.merge(end),
            kind: ExprKind::Match {
                scrutinee: Box::new(scrutinee),
                arms,
            },
        }
    }

    /// The arms of a `match` in either form, up to (not including) the closing `}`.
    /// Every arm ends with a comma (design-alignment rule 3), and a body is a block
    /// or a single expression (rule 8). An arm after an `else` is not a syntax error:
    /// phase 46 rev 8 reports it as E4602. An expression body is wrapped in a
    /// one-statement block whose value is that expression, so both forms share `MatchArm`.
    pub(crate) fn parse_match_arms(&mut self) -> Vec<MatchArm> {
        let mut arms = Vec::new();
        while !self.at_punct(Punct::RBrace) && !self.is_eof() {
            let arm_start = self.pos;
            let is_else = self.at_keyword(Keyword::Else);
            let pat = if is_else {
                let span = self.bump().span;
                Pat {
                    id: self.next_id(),
                    span,
                    kind: PatKind::Wild,
                }
            } else {
                self.parse_pattern()
            };
            // Phase 46 rev 7: the arm position accepts an optional guard
            // after the whole pattern (so it applies to an or-pattern arm too).
            // Restricted to this position; `if let`/`while let` and nested
            // pattern positions do not parse a guard.
            // Phase 46 rev 8: an `else` fallback cannot carry a guard — a
            // guarded fallback would cover nothing (E4612).
            // SPEC-GAP: the guard's concrete grammar (`pattern if expr =>`) is
            // not frozen in phase-46; see the G07 guard delivery report.
            let guard = if self.at_keyword(Keyword::If) {
                if is_else {
                    self.error("E4612", "an `else` fallback arm cannot carry a guard");
                }
                self.bump();
                Some(self.parse_expr())
            } else {
                None
            };
            self.expect_punct(Punct::FatArrow, "`=>` after the match pattern");
            let block_body = self.at_punct(Punct::LBrace);
            let body = if block_body {
                self.parse_block()
            } else {
                let value = self.parse_expr();
                let span = value.span;
                Block {
                    id: self.next_id(),
                    span,
                    stmts: vec![Stmt {
                        id: self.next_id(),
                        span,
                        kind: StmtKind::Expr(value),
                    }],
                }
            };
            // Phase 28 I7: gate a consuming pattern behind `--partial-moves`.
            if !self.features.partial_moves && pattern_has_move(&pat) {
                self.error(
                    "E0011",
                    "consuming patterns (`move`) are not supported in this version",
                );
            }
            arms.push(MatchArm {
                pat,
                is_else,
                guard,
                body,
            });
            // Phase 04 rev: the comma after an arm whose body is a block is optional.
            if !self.eat_punct(Punct::Comma) && !block_body {
                self.error("E0002", "expected `,` after the match arm");
            }
            // A01-18: every arm consumes a token, so a malformed arm list cannot loop (the
            // parser used to allocate arms without end when no token was taken).
            if self.pos == arm_start {
                self.bump();
            }
        }
        arms
    }

    pub(crate) fn parse_else_expr(&mut self) -> Option<Box<Expr>> {
        if !self.eat_keyword(Keyword::Else) {
            return None;
        }
        if self.at_keyword(Keyword::If) {
            Some(self.nested(
                |p| Box::new(p.overflow_expr()),
                |p| Box::new(p.parse_if_expr()),
            ))
        } else {
            let block = self.parse_block();
            let span = block.span;
            Some(Box::new(Expr {
                id: self.next_id(),
                span,
                kind: ExprKind::Block(block),
            }))
        }
    }

    /// Parses `try expr else residual` (Phase 1 rev 3). The operand is a full
    /// expression; `else` is mandatory. Emits E0315 when it is missing.
    pub(crate) fn parse_try_else(&mut self) -> Expr {
        let start = self.bump().span; // `try`
        let operand = self.parse_expr();
        if !self.eat_keyword(Keyword::Else) {
            let message = "`try` requires an explicit `else` residual path";
            self.report(
                diag::Diagnostic::error("E0315", message)
                    .with_primary(start.merge(operand.span), message),
            );
            // Recovery must not invent the else return the user omitted
            // (CR-parser-08): a consumer that ignores errors would see a valid
            // propagation the source does not state. The expression becomes an
            // error node, as the ::<...> recovery does.
            return Expr {
                id: self.next_id(),
                span: start.merge(operand.span),
                kind: ExprKind::Error,
            };
        }
        let residual = self.parse_else_residual();
        let end = if self.pos > 0 {
            self.tokens[self.pos - 1].span
        } else {
            start
        };
        Expr {
            id: self.next_id(),
            span: start.merge(end),
            kind: ExprKind::TryElse {
                operand: Box::new(operand),
                residual,
            },
        }
    }

    /// The residual forms after `else`: `return`, `(let error) { … }`, or a
    /// fallback block/expression.
    pub(crate) fn parse_else_residual(&mut self) -> ElseResidual {
        if self.at_keyword(Keyword::Return) {
            self.bump();
            return ElseResidual::Return;
        }
        if self.at_punct(Punct::LParen) && self.nth_at_keyword(1, Keyword::Let) {
            self.bump(); // `(`
            self.bump(); // `let`
            let (name, name_span) = self.expect_ident("residual binding name");
            self.expect_punct(Punct::RParen, "`)` after the residual binding");
            let body = self.parse_block();
            let id = self.next_id();
            return ElseResidual::Bind {
                id,
                name,
                name_span,
                body,
            };
        }
        ElseResidual::Fallback(Box::new(self.parse_expr()))
    }

    /// Scans ahead to determine whether a parenthesized form is followed by
    /// `=>` (a closure).
    pub(crate) fn looks_like_closure(&self) -> bool {
        let mut depth = 0i32;
        let mut i = self.pos;
        while i < self.tokens.len() {
            match &self.tokens[i].kind {
                TokenKind::Punct(Punct::LParen) => depth += 1,
                TokenKind::Punct(Punct::RParen) => {
                    depth -= 1;
                    if depth == 0 {
                        return matches!(
                            self.tokens.get(i + 1).map(|t| &t.kind),
                            Some(TokenKind::Punct(Punct::FatArrow))
                        );
                    }
                }
                TokenKind::Eof => return false,
                _ => {}
            }
            i += 1;
        }
        false
    }

    pub(crate) fn parse_closure(&mut self) -> Expr {
        let start = self.expect_punct(Punct::LParen, "`(`");
        let mut params = Vec::new();
        while !self.at_punct(Punct::RParen) && !self.is_eof() {
            let pstart = self.span();
            let (storage, access) = self.parse_intents();
            let (name, name_span) = self.expect_ident("closure parameter name");
            let ty = if self.eat_punct(Punct::Colon) {
                self.parse_type()
            } else {
                TypeRef {
                    id: self.next_id(),
                    span: self.span(),
                    kind: TypeRefKind::Error,
                }
            };
            let span = pstart.merge(self.span());
            params.push(Param {
                id: self.next_id(),
                span,
                storage,
                access,
                name,
                name_span,
                path: Vec::new(),
                ty,
            });
            if !self.eat_punct(Punct::Comma) {
                break;
            }
        }
        self.expect_punct(Punct::RParen, "`)` after closure parameters");
        self.expect_punct(Punct::FatArrow, "`=>` after closure parameters");
        let body = if self.at_punct(Punct::LBrace) {
            self.parse_block()
        } else {
            let expr = self.parse_expr();
            let span = expr.span;
            Block {
                id: self.next_id(),
                span,
                stmts: vec![Stmt {
                    id: self.next_id(),
                    span,
                    // The arrow form's expression **is** the closure's result
                    // (`(x) => x + 1`), so it lowers as a return. Encoded as
                    // an expression statement it discarded the value and left a
                    // value-typed body with no return, which both backends
                    // lowered as a fall-through terminator.
                    kind: StmtKind::Return(Some(expr)),
                }],
            }
        };
        let span = start.merge(body.span);
        Expr {
            id: self.next_id(),
            span,
            kind: ExprKind::Closure {
                params,
                ret: None,
                body,
            },
        }
    }

    pub(crate) fn parse_template(&mut self) -> Expr {
        let start = self.bump().span; // TemplateStart
        let mut parts = Vec::new();
        loop {
            match self.kind().clone() {
                TokenKind::TemplateText(text) => {
                    self.bump();
                    parts.push(TemplatePart::Text(text));
                }
                TokenKind::TemplateExprStart => {
                    self.bump();
                    let expr = self.parse_expr();
                    self.expect_template_expr_end();
                    parts.push(TemplatePart::Interp(expr));
                }
                TokenKind::TemplateExprEnd => {
                    // Tolerate an already-consumed interpolation closer.
                    self.bump();
                }
                TokenKind::TemplateEnd => {
                    let end = self.bump().span;
                    return Expr {
                        id: self.next_id(),
                        span: start.merge(end),
                        kind: ExprKind::Template { parts },
                    };
                }
                TokenKind::Eof => {
                    return Expr {
                        id: self.next_id(),
                        span: start,
                        kind: ExprKind::Template { parts },
                    };
                }
                _ => {
                    self.error("E0002", "expected template text or interpolation");
                    return Expr {
                        id: self.next_id(),
                        span: start,
                        kind: ExprKind::Template { parts },
                    };
                }
            }
        }
    }
}

/// A receiver that may name a type for a structured-variant construction: a path,
/// a type reference, or a field chain rooted at a path (`fs.Mode`).
fn is_type_receiver_candidate(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::TypeRef(_) | ExprKind::Path(_) => true,
        ExprKind::Field { base, .. } => is_type_receiver_candidate(base),
        _ => false,
    }
}
