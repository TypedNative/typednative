//! Type, pattern, and predicate parsing (pure move from `lib.rs`).

use ast::*;
use diag::Diagnostic;
use lexer::{Keyword, Punct, Token, TokenKind};
use span::Span;
use symbol::Symbol;

use super::Parser;

impl Parser {
    /// `where <predicate>` structural input constraint (Phase 42).
    pub(crate) fn parse_where_clause(&mut self) -> Option<PredicateExpr> {
        if !self.eat_keyword(Keyword::Where) {
            return None;
        }
        Some(self.parse_predicate())
    }

    /// Parses the restricted structural predicate grammar (design §9).
    pub(crate) fn parse_predicate(&mut self) -> PredicateExpr {
        self.parse_predicate_or()
    }

    pub(crate) fn parse_predicate_or(&mut self) -> PredicateExpr {
        let mut lhs = self.parse_predicate_and();
        while self.at_punct(Punct::PipePipe) {
            let span = self.bump().span;
            let rhs = self.parse_predicate_and();
            let full = lhs.span().merge(rhs.span());
            lhs = PredicateExpr::Or(Box::new(lhs), Box::new(rhs), full.merge(span));
        }
        lhs
    }

    pub(crate) fn parse_predicate_and(&mut self) -> PredicateExpr {
        let mut lhs = self.parse_predicate_unary();
        while self.at_punct(Punct::AmpAmp) {
            let span = self.bump().span;
            let rhs = self.parse_predicate_unary();
            let full = lhs.span().merge(rhs.span());
            lhs = PredicateExpr::And(Box::new(lhs), Box::new(rhs), full.merge(span));
        }
        lhs
    }

    pub(crate) fn parse_predicate_unary(&mut self) -> PredicateExpr {
        if self.at_punct(Punct::Bang) {
            let span = self.bump().span;
            let operand = self.nested(
                |p| PredicateExpr::Literal {
                    value: false,
                    span: p.span(),
                },
                |p| p.parse_predicate_unary(),
            );
            return PredicateExpr::Not(Box::new(operand), span);
        }
        self.parse_predicate_primary()
    }

    pub(crate) fn parse_predicate_primary(&mut self) -> PredicateExpr {
        let start = self.span();
        if self.eat_punct(Punct::LParen) {
            let inner = self.nested(
                |p| PredicateExpr::Literal {
                    value: false,
                    span: p.span(),
                },
                |p| p.parse_predicate(),
            );
            let end = self.expect_punct(Punct::RParen, "`)` to close the predicate group");
            return PredicateExpr::Paren(Box::new(inner), start.merge(end));
        }
        if self.eat_keyword(Keyword::True) {
            return PredicateExpr::Literal {
                value: true,
                span: start,
            };
        }
        if self.eat_keyword(Keyword::False) {
            return PredicateExpr::Literal {
                value: false,
                span: start,
            };
        }
        // `T.Property` (structural query), `N <op> 0` (a const comparison,
        // Phase 54 §2.4), or `PredicateName<T, …>` (application).
        let ty = self.parse_type_no_dot();
        // Phase 54 §2.4 / Phase 42 §3: a *const comparison* — a bare const operand
        // (a parameter or a `const` name) compared with another const operand
        // (`N > 0`, `R == C`, `N >= 2`). A `.` instead is the property form below.
        if !self.at_punct(Punct::Dot) {
            if let Some(op) = self.predicate_cmp_op() {
                self.bump();
                let right = self.parse_predicate_const_operand();
                let span = start.merge(right.span);
                return PredicateExpr::ConstCompare {
                    left: ty,
                    op,
                    right,
                    span,
                };
            }
        }
        let name_span = self.span();
        if self.eat_punct(Punct::Dot) {
            let (name, span) = self.expect_ident("a structural property name");
            // Phase 42 §14: `target.<fact> <op> <literal>` compares a target fact.
            if self.is_target_path(&ty) {
                return self.parse_target_predicate(start, name, span);
            }
            // Interface satisfaction: `T.Implements(I)` (Phase 42).
            if name.as_ref() == "Implements" && self.at_punct(Punct::LParen) {
                self.bump();
                let iface = self.parse_type();
                self.expect_punct(Punct::RParen, "`)` after the interface");
                return PredicateExpr::Satisfies {
                    ty,
                    iface,
                    span: start.merge(span),
                };
            }
            // Phase 55 §2.1 item 4 / §2.3 item 6: the predicate grammar accepts no
            // call. `when (f.has_attr("x"))` is P55-07 (DEFERRED): report it once,
            // with a note, consume the argument list and recover, instead of an
            // E0002 plus a cascade at the `;`.
            if self.at_punct(Punct::LParen) {
                let open = self.bump().span;
                let mut depth = 1usize;
                while !self.is_eof() && depth > 0 {
                    if self.at_punct(Punct::LParen) {
                        depth += 1;
                    } else if self.at_punct(Punct::RParen) {
                        depth -= 1;
                    }
                    self.bump();
                }
                self.report(
                    Diagnostic::error("E0002", "a `when` predicate accepts no call")
                        .with_primary(open, "call in a predicate")
                        .with_note(Diagnostic::note(
                            "calls in a predicate are P55-07 (DEFERRED); use an `if` for \
                             `has_attr`",
                        )),
                );
                return PredicateExpr::Literal {
                    value: false,
                    span: start.merge(open),
                };
            }
            // Phase 35 rev 12 / Phase 42 rev 27: `E.index <op> <const operand>` - the element
            // index of a `for type` variable is a const operand, kept as the path `E.index`.
            if name.as_ref() == "index" && self.predicate_cmp_op().is_some() {
                let op = self.predicate_cmp_op().unwrap();
                self.bump();
                let right = self.parse_predicate_const_operand();
                let mut left = ty;
                if let TypeRefKind::Path { segments } = &mut left.kind {
                    segments.push(TypeSegment {
                        name: name.clone(),
                        args: Vec::new(),
                        span: left.span,
                        args_span: None,
                    });
                }
                let span = start.merge(right.span);
                return PredicateExpr::ConstCompare {
                    left,
                    op,
                    right,
                    span,
                };
            }
            // Const comparison over a compiler-known value (`T.Size <= 16`).
            let op = match self.kind().clone() {
                TokenKind::Punct(Punct::Lt) => Some(BinOp::Lt),
                TokenKind::Punct(Punct::Le) => Some(BinOp::Le),
                TokenKind::Punct(Punct::Gt) => Some(BinOp::Gt),
                TokenKind::Punct(Punct::Ge) => Some(BinOp::Ge),
                TokenKind::Punct(Punct::EqEq) => Some(BinOp::Eq),
                TokenKind::Punct(Punct::NotEq) => Some(BinOp::Ne),
                _ => None,
            };
            if let Some(op) = op {
                self.bump();
                let negate = self.eat_punct(Punct::Minus);
                let (raw, base) = match self.kind().clone() {
                    TokenKind::IntLit { raw, base } => (raw, base),
                    _ => {
                        self.error("E4203", "a const comparison requires an integer literal");
                        return PredicateExpr::Literal {
                            value: false,
                            span: start.merge(span),
                        };
                    }
                };
                self.bump();
                let digits = raw
                    .trim_start_matches("0x")
                    .trim_start_matches("0o")
                    .trim_start_matches("0b");
                let value = i64::from_str_radix(&digits.replace('_', ""), base).unwrap_or(0);
                let value = if negate { -value } else { value };
                return PredicateExpr::Compare {
                    ty,
                    prop: name,
                    op,
                    value,
                    span: start.merge(span),
                };
            }
            return PredicateExpr::Property {
                ty,
                name,
                span: start.merge(span),
            };
        }
        let name = match &ty.kind {
            TypeRefKind::Path { segments } if segments.len() == 1 => segments[0].name.clone(),
            _ => {
                self.error(
                    "E4203",
                    "a type predicate must be a structural property (`T.Name`) or a \
                     declared predicate application",
                );
                return PredicateExpr::Literal {
                    value: false,
                    span: start,
                };
            }
        };
        let args = match &ty.kind {
            TypeRefKind::Path { segments } => segments[0].args.clone(),
            _ => Vec::new(),
        };
        let _ = name_span;
        PredicateExpr::Apply {
            name,
            args,
            span: start,
        }
    }

    /// Phase 54 §2.4: one operand of a const comparison — an integer literal
    /// (represented as a `TypeRefKind::Const`) or a const/parameter name.
    fn parse_predicate_const_operand(&mut self) -> TypeRef {
        if self.at_punct(Punct::Minus) || matches!(self.kind(), TokenKind::IntLit { .. }) {
            let c = self.parse_const();
            return TypeRef {
                id: c.id,
                span: c.span,
                kind: TypeRefKind::Const(c),
            };
        }
        let mut operand = self.parse_type_no_dot();
        // `E.index` (Phase 35 rev 12): the element index of a `for type` variable.
        if self.at_punct(Punct::Dot)
            && matches!(self.tokens.get(self.pos + 1), Some(t) if matches!(&t.kind, TokenKind::Ident(n) if n.as_ref() == "index"))
        {
            self.bump();
            let (name, span) = self.expect_ident("`index`");
            if let TypeRefKind::Path { segments } = &mut operand.kind {
                segments.push(TypeSegment {
                    name,
                    args: Vec::new(),
                    span,
                    args_span: None,
                });
            }
            operand.span = operand.span.merge(span);
        }
        operand
    }

    /// Whether `ty` is the bare name `target` (no arguments): the base of a target fact.
    fn is_target_path(&self, ty: &TypeRef) -> bool {
        matches!(&ty.kind, TypeRefKind::Path { segments }
            if segments.len() == 1 && segments[0].args.is_empty() && segments[0].name.as_ref() == "target")
    }

    /// `target.<fact> <op> <literal>` after the fact name (Phase 42 §14): a string literal for
    /// the textual facts, an integer for `pointer_bits`. The kinds are checked later.
    fn parse_target_predicate(
        &mut self,
        start: Span,
        fact: Symbol,
        fact_span: Span,
    ) -> PredicateExpr {
        let Some(op) = self.predicate_cmp_op() else {
            self.error(
                "E4203",
                "a target fact in a predicate must be compared with a literal (`target.os == \"linux\"`)",
            );
            return PredicateExpr::Literal {
                value: false,
                span: start.merge(fact_span),
            };
        };
        self.bump();
        let negate = self.eat_punct(Punct::Minus);
        let (value, end) = match self.kind().clone() {
            TokenKind::StrLit(text) => {
                let end = self.bump().span;
                (TargetOperand::Str(text.to_string()), end)
            }
            TokenKind::IntLit { raw, base } => {
                let end = self.bump().span;
                let digits = raw
                    .trim_start_matches("0x")
                    .trim_start_matches("0o")
                    .trim_start_matches("0b");
                let number = i64::from_str_radix(&digits.replace('_', ""), base).unwrap_or(0);
                (
                    TargetOperand::Int(if negate { -number } else { number }),
                    end,
                )
            }
            _ => {
                self.error(
                    "E4203",
                    "a target fact is compared with a string or an integer literal",
                );
                return PredicateExpr::Literal {
                    value: false,
                    span: start.merge(fact_span),
                };
            }
        };
        PredicateExpr::Target {
            fact,
            op,
            value,
            span: start.merge(end),
        }
    }

    /// The operator of a `PredicateExpr::ConstCompare` (Phase 54 §2.4).
    fn predicate_cmp_op(&self) -> Option<BinOp> {
        match self.kind() {
            TokenKind::Punct(Punct::Lt) => Some(BinOp::Lt),
            TokenKind::Punct(Punct::Le) => Some(BinOp::Le),
            TokenKind::Punct(Punct::Gt) => Some(BinOp::Gt),
            TokenKind::Punct(Punct::Ge) => Some(BinOp::Ge),
            TokenKind::Punct(Punct::EqEq) => Some(BinOp::Eq),
            TokenKind::Punct(Punct::NotEq) => Some(BinOp::Ne),
            _ => None,
        }
    }

    pub(crate) fn parse_type(&mut self) -> TypeRef {
        if !self.enter_nesting() {
            return self.overflow_type();
        }
        let ty = self.parse_type_body();
        self.leave_nesting();
        ty
    }

    fn parse_type_body(&mut self) -> TypeRef {
        let mut ty = self.parse_type_primary();
        loop {
            if self.at_punct(Punct::Question) {
                let qspan = self.bump().span;
                let span = ty.span.merge(qspan);
                ty = TypeRef {
                    id: self.next_id(),
                    span,
                    kind: TypeRefKind::Optional(Box::new(ty)),
                };
            } else if self.at_punct(Punct::QuestionQuestion) {
                // Phase 01 §5.4: `postfix ('?')*` is right-nested. The lexer
                // emits `??` as one token when the markers are adjacent, so a
                // type position reads that token as two optional markers
                // (`T??` is `Optional(Optional(T))`); expression position reads
                // it as the coalescing operator.
                let qspan = self.bump().span;
                let span = ty.span.merge(qspan);
                // A consumer slicing the source for the inner type (e.g.
                // serde) must see only the first marker of the token.
                let inner = TypeRef {
                    id: self.next_id(),
                    span: Span::new(span.src, span.lo, span::BytePos(qspan.lo.0 + 1)),
                    kind: TypeRefKind::Optional(Box::new(ty)),
                };
                ty = TypeRef {
                    id: self.next_id(),
                    span,
                    kind: TypeRefKind::Optional(Box::new(inner)),
                };
            } else if self.at_punct(Punct::DotDotDot) {
                let espan = self.bump().span;
                let span = ty.span.merge(espan);
                ty = TypeRef {
                    id: self.next_id(),
                    span,
                    kind: TypeRefKind::PackExpansion(Box::new(ty)),
                };
            } else {
                break;
            }
        }
        ty
    }

    /// Parses a type without letting a following `.` continue it as a qualified
    /// `module.Type` path. Used where `.` belongs to the enclosing construct
    /// (type-receiver `T<..>.member`, predicate `T.Property`, `for type T.Domain`).
    pub(crate) fn parse_type_no_dot(&mut self) -> TypeRef {
        let saved = self.type_dot;
        self.type_dot = false;
        let ty = self.parse_type();
        self.type_dot = saved;
        ty
    }

    pub(crate) fn parse_type_primary(&mut self) -> TypeRef {
        let start = self.span();
        // Phase 49 §2.6: an `extern(ABI) function(...) -> T` function-pointer
        // type. The calling convention participates in type identity, so it is a
        // distinct type from the internal `function(...) -> T` closure type.
        // Checked before the path branch because `extern` is a contextual
        // identifier, not a reserved keyword.
        if self.at_extern_abi() {
            let abi = self.parse_extern_abi();
            if !matches!(self.kind(), TokenKind::Keyword(Keyword::Function)) {
                self.error(
                    "E0002",
                    "expected `function` after an `extern(ABI)` type prefix",
                );
                return TypeRef {
                    id: self.next_id(),
                    span: start,
                    kind: TypeRefKind::Error,
                };
            }
            return self.parse_function_type(abi);
        }
        if let Some(name) = self.path_ident() {
            let name_span = self.span();
            self.bump();
            // In `vec<T, N>` / `simd<T, N>` / `mat<T, R, C>` the trailing
            // numeric arguments may be `const` names (Phase 42 staging).
            let const_at: &[usize] = match name.as_ref() {
                // Only builtins have fixed dimension slots. User types such as
                // Matrix<T, N> need normal resolution of symbolic arguments.
                "vec" | "simd" => &[1],
                "mat" => &[1, 2],
                // Phase 54 §2.11: `AlignedPtr<T, N>` — the alignment is a const.
                "AlignedPtr" => &[1],
                _ => &[],
            };
            let (args, args_span) = self.parse_optional_type_args_const(const_at);
            let mut segments = vec![TypeSegment {
                name,
                args,
                span: name_span,
                args_span,
            }];
            // A qualified type path (`render.camera.Camera`) — Phase 43.
            while self.type_dot && self.at_punct(Punct::Dot) {
                self.bump();
                let (name, name_span) = self.expect_ident("module or type segment after `.`");
                let (args, args_span) = self.parse_optional_type_args_const(&[]);
                segments.push(TypeSegment {
                    name,
                    args,
                    span: name_span,
                    args_span,
                });
            }
            let span = self.span_after_primary(start);
            return TypeRef {
                id: self.next_id(),
                span,
                kind: TypeRefKind::Path { segments },
            };
        }
        match self.kind().clone() {
            TokenKind::Keyword(Keyword::Function) => self.parse_function_type(None),
            TokenKind::Punct(Punct::LParen) => {
                let lparen = self.bump().span;
                if self.at_punct(Punct::RParen) {
                    let rparen = self.bump().span;
                    return TypeRef {
                        id: self.next_id(),
                        span: lparen.merge(rparen),
                        kind: TypeRefKind::Tuple(Vec::new()),
                    };
                }
                let first = self.parse_type();
                if self.at_punct(Punct::Comma) {
                    let mut elems = vec![first];
                    while self.eat_punct(Punct::Comma) {
                        if self.at_punct(Punct::RParen) {
                            break;
                        }
                        elems.push(self.parse_type());
                    }
                    let rparen = self.expect_punct(Punct::RParen, "`)` in a tuple type");
                    return TypeRef {
                        id: self.next_id(),
                        span: lparen.merge(rparen),
                        kind: TypeRefKind::Tuple(elems),
                    };
                }
                // Grouped type: keep the inner type but extend its span.
                let rparen = self.expect_punct(Punct::RParen, "`)` to close the type");
                TypeRef {
                    span: first.span.merge(rparen),
                    ..first
                }
            }
            TokenKind::Punct(Punct::LBracket) => {
                let lbr = self.bump().span;
                let elem = self.parse_type();
                if self.eat_punct(Punct::Semi) {
                    let len = self.parse_const();
                    let rbr = self.expect_punct(Punct::RBracket, "`]` to close the array type");
                    TypeRef {
                        id: self.next_id(),
                        span: lbr.merge(rbr),
                        kind: TypeRefKind::Array {
                            elem: Box::new(elem),
                            len,
                        },
                    }
                } else {
                    let rbr = self.expect_punct(Punct::RBracket, "`]` to close the slice type");
                    TypeRef {
                        id: self.next_id(),
                        span: lbr.merge(rbr),
                        kind: TypeRefKind::Slice(Box::new(elem)),
                    }
                }
            }
            _ => {
                self.error("E0002", "expected a type");
                TypeRef {
                    id: self.next_id(),
                    span: start,
                    kind: TypeRefKind::Error,
                }
            }
        }
    }

    /// Parses the `function(P0, …) -> R` tail of a function type, with an
    /// optional `extern(ABI)` prefix already consumed (Phase 49 §2.6).
    pub(crate) fn parse_function_type(&mut self, abi: Option<ExternAbi>) -> TypeRef {
        let fstart = self.bump().span; // `function`
        self.expect_punct(Punct::LParen, "`(` in a function type");
        let mut params = Vec::new();
        while !self.at_punct(Punct::RParen) && !self.is_eof() {
            // Phase 47 increment F.2: a function type may qualify a parameter access
            // (`function(write T) -> R`). Through a function *value* there is no
            // declaration to consult, so this is what decides whether an argument is
            // passed as a place.
            let (_, access) = self.parse_intents();
            let ty = self.parse_type();
            params.push(match access {
                Some(access) => {
                    let span = ty.span;
                    TypeRef {
                        id: self.next_id(),
                        span,
                        kind: TypeRefKind::Access {
                            access,
                            ty: Box::new(ty),
                        },
                    }
                }
                None => ty,
            });
            if !self.eat_punct(Punct::Comma) {
                break;
            }
        }
        self.expect_punct(Punct::RParen, "`)` in a function type");
        let ret = if self.eat_punct(Punct::Arrow) {
            self.parse_type()
        } else {
            self.error("E0002", "expected `->` in a function type");
            TypeRef {
                id: self.next_id(),
                span: self.span(),
                kind: TypeRefKind::Error,
            }
        };
        let span = fstart.merge(ret.span);
        TypeRef {
            id: self.next_id(),
            span,
            kind: TypeRefKind::Func {
                abi,
                params,
                ret: Box::new(ret),
            },
        }
    }

    /// Extension used for the span of a path type after its arguments.
    pub(crate) fn span_after_primary(&self, start: Span) -> Span {
        let prev_end = if self.pos > 0 {
            self.tokens[self.pos - 1].span
        } else {
            start
        };
        start.merge(prev_end)
    }

    /// Splits a `>>` token into two `>` tokens so nested generic type arguments
    /// (`Wrap<Wrap<i32>>`) close correctly. Each half keeps its own one-byte
    /// span, so the AST records the exact closing delimiters (Phase 56 rev 43).
    pub(crate) fn split_gt_punct(&mut self) {
        if self.at_punct(Punct::Shr) {
            let span = self.tokens[self.pos].span;
            let first = span::Span::new(span.src, span.lo, span::BytePos(span.lo.0 + 1));
            let second = span::Span::new(span.src, span::BytePos(span.lo.0 + 1), span.hi);
            self.tokens[self.pos] = Token {
                kind: TokenKind::Punct(Punct::Gt),
                span: first,
            };
            self.tokens.insert(
                self.pos + 1,
                Token {
                    kind: TokenKind::Punct(Punct::Gt),
                    span: second,
                },
            );
        }
    }

    pub(crate) fn parse_optional_type_args(&mut self) -> (Vec<TypeRef>, Option<Span>) {
        self.parse_optional_type_args_const(&[])
    }

    /// Parses type arguments; an argument whose index is in `const_at` may be a
    /// `const` name as well as an integer literal (Phase 42 staging, design §23).
    /// The second result is the `<...>` span, when the source wrote arguments.
    pub(crate) fn parse_optional_type_args_const(
        &mut self,
        const_at: &[usize],
    ) -> (Vec<TypeRef>, Option<Span>) {
        let mut args = Vec::new();
        if !self.eat_punct(Punct::Lt) {
            return (args, None);
        }
        let open = self.tokens[self.pos - 1].span;
        // A `.` inside the argument list belongs to the argument, not to the
        // enclosing receiver: `size_of<f.Type>()` (phase 55 §2.1 item 4) is a
        // call of `size_of` on the field's type, not the member `Type` of a
        // receiver `size_of<f>`, and `Buf<render.camera.Camera>` is a qualified
        // type. `parse_type_no_dot` turned the flag off for the whole recursive
        // parse, so it is restored for the arguments.
        let saved_type_dot = self.type_dot;
        self.type_dot = true;
        loop {
            self.split_gt_punct();
            if self.at_punct(Punct::Gt) || self.is_eof() {
                break;
            }
            let access = if self.at_keyword(Keyword::Read) {
                self.bump();
                Some(Access::Read)
            } else if self.at_keyword(Keyword::Write) {
                self.bump();
                Some(Access::Write)
            } else if self.at_keyword(Keyword::Move) {
                self.bump();
                Some(Access::Move)
            } else {
                None
            };
            let index = args.len();
            if let Some(access) = access {
                let inner = self.parse_type();
                let span = inner.span;
                args.push(TypeRef {
                    id: self.next_id(),
                    span,
                    kind: TypeRefKind::Access {
                        access,
                        ty: Box::new(inner),
                    },
                });
            } else if matches!(self.kind(), TokenKind::IntLit { .. })
                || self.at_punct(Punct::Minus)
                || (const_at.contains(&index) && matches!(self.kind(), TokenKind::Ident(_)))
            {
                let c = self.parse_const();
                args.push(TypeRef {
                    id: c.id,
                    span: c.span,
                    kind: TypeRefKind::Const(c),
                });
            } else {
                let ty = self.parse_type();
                let span = ty.span;
                // Phase 54 §2.3 item 1: a const argument whose form is
                // `Type.Size`/`Type.Align` in a position the parser cannot know is
                // const — a user generic's argument (`Buf<i32.Size>`). With
                // `type_dot` on, the `.Size` was folded into a qualified path; with
                // it off (an expression's type arguments), the `.Size` is pending.
                // A type argument whose last segment is literally `Size`/`Align`
                // is therefore reserved (read as the meta producer).
                let is_split = matches!(
                    &ty.kind,
                    TypeRefKind::Path { segments }
                        if segments.len() >= 2
                            && matches!(segments.last().map(|s| &*s.name), Some("Size") | Some("Align"))
                            && segments.last().map(|s| s.args.is_empty()).unwrap_or(false)
                );
                let meta = if is_split {
                    if let TypeRefKind::Path { segments } = &ty.kind {
                        let prop = segments.last().map(|s| s.name.clone()).unwrap_or_default();
                        let operand = TypeRef {
                            id: self.next_id(),
                            span,
                            kind: TypeRefKind::Path {
                                segments: segments[..segments.len() - 1].to_vec(),
                            },
                        };
                        Some((operand, prop))
                    } else {
                        None
                    }
                } else if self.at_punct(Punct::Dot) {
                    self.bump();
                    let (prop, _) = self.expect_ident("`Size` or `Align`");
                    Some((ty.clone(), prop))
                } else {
                    None
                };
                if let Some((operand, prop)) = meta {
                    let c = ConstExpr {
                        id: self.next_id(),
                        span,
                        value: 0,
                        name: None,
                        meta: Some((Box::new(operand), prop)),
                    };
                    args.push(TypeRef {
                        id: c.id,
                        span,
                        kind: TypeRefKind::Const(c),
                    });
                } else {
                    args.push(ty);
                }
            }
            if !self.eat_punct(Punct::Comma) {
                break;
            }
        }
        self.split_gt_punct();
        let close = self.expect_punct(Punct::Gt, "`>` to close type arguments");
        self.type_dot = saved_type_dot;
        (args, Some(open.merge(close)))
    }

    pub(crate) fn parse_const(&mut self) -> ConstExpr {
        let start = self.span();
        // Phase 54 §2.2: a negative literal is parsed so the checker can reject it
        // in the canonical size domain (**E5403**/`E5402`) rather than the parser
        // reporting a generic error.
        let negative = self.eat_punct(Punct::Minus);
        if let TokenKind::IntLit { raw, base } = self.kind().clone() {
            self.bump();
            let magnitude = i64::from_str_radix(
                &raw.trim_start_matches("0x")
                    .trim_start_matches("0o")
                    .trim_start_matches("0b")
                    .replace('_', ""),
                base,
            )
            .unwrap_or(0);
            let value = if negative { -magnitude } else { magnitude };
            ConstExpr {
                id: self.next_id(),
                span: start.merge(self.tokens[self.pos - 1].span),
                value,
                name: None,
                meta: None,
            }
        } else if !negative {
            if let TokenKind::Ident(name) = self.kind().clone() {
                let name_span = self.span();
                // A named `const` reference (`[i32; N]`, Phase 42 staging) or a
                // `Type.Size` / `Type.Align` producer (Phase 54 §2.3 item 1).
                self.bump();
                if self.at_punct(Punct::Dot) {
                    self.bump();
                    let (prop, prop_span) = self.expect_ident("`Size`, `Align` or `count`");
                    let ty = TypeRef {
                        id: self.next_id(),
                        span: name_span,
                        kind: TypeRefKind::Path {
                            segments: vec![TypeSegment {
                                name,
                                args: Vec::new(),
                                span: name_span,
                                args_span: None,
                            }],
                        },
                    };
                    let span = name_span.merge(prop_span);
                    ConstExpr {
                        id: self.next_id(),
                        span,
                        value: 0,
                        name: None,
                        meta: Some((Box::new(ty), prop)),
                    }
                } else {
                    ConstExpr {
                        id: self.next_id(),
                        span: start.merge(self.tokens[self.pos - 1].span),
                        value: 0,
                        name: Some(name),
                        meta: None,
                    }
                }
            } else {
                self.error("E0004", "expected an integer constant");
                ConstExpr {
                    id: self.next_id(),
                    span: start,
                    value: 0,
                    name: None,
                    meta: None,
                }
            }
        } else {
            self.error("E0004", "expected an integer constant");
            ConstExpr {
                id: self.next_id(),
                span: start,
                value: 0,
                name: None,
                meta: None,
            }
        }
    }

    // -- blocks and statements --------------------------------------------

    // -- patterns ----------------------------------------------------------

    /// A pattern: `pattern ('|' pattern)*`, with `|` at the lowest pattern
    /// precedence. Every pattern position opts in — `match` arms, nested
    /// positions (variant args, tuple elements, struct fields, `Result` sub),
    /// and the `if (let …)`/`while (let …)` conditional positions — so
    /// or-patterns nest (phase-46 rev 12).
    pub(crate) fn parse_pattern(&mut self) -> Pat {
        if !self.enter_nesting() {
            return self.overflow_pat();
        }
        let pat = self.parse_pattern_body();
        self.leave_nesting();
        pat
    }

    fn parse_pattern_body(&mut self) -> Pat {
        let start = self.span();
        let first = self.parse_pattern_atom();
        if !self.at_punct(Punct::Pipe) {
            return first;
        }
        let mut alts = vec![first];
        while self.eat_punct(Punct::Pipe) {
            alts.push(self.parse_pattern_atom());
        }
        let end = if self.pos > 0 {
            self.tokens[self.pos - 1].span
        } else {
            start
        };
        Pat {
            id: self.next_id(),
            span: start.merge(end),
            kind: PatKind::Or(alts),
        }
    }

    /// A single pattern alternative (no top-level `|`).
    pub(crate) fn parse_pattern_atom(&mut self) -> Pat {
        let start = self.span();
        let kind = match self.kind().clone() {
            TokenKind::Punct(Punct::Underscore) => {
                self.bump();
                PatKind::Wild
            }
            // Canonical leading-`.` variant pattern (phase-46 rev 10):
            // `.Variant` (fieldless) or `.Variant(sub, …)` (payload). Lowers to
            // the same `PatKind::Enum` as the legacy bare `Variant(...)` form
            // (retained as a migration shim). Parses at every position that
            // reaches `parse_pattern_atom`.
            TokenKind::Punct(Punct::Dot) => {
                // SPEC-GAP: a qualified-path constant/value pattern form
                // (`mod.CONST`, `Enum.Variant`) and range patterns are not
                // parsed; variant selection is leading-`.` only (phase-46 §4 /
                // §6 invariant 7), and E4609 has no reachable constant/value
                // pattern surface in this grammar: a bare identifier is always
                // a binding, and literal patterns (rev 15: `0`, `true`, `'c'`)
                // are already explicit. Recorded in the G07 leading-dot and
                // T-G07-SURFACE delivery reports.
                self.bump();
                let (name, name_span) = self.expect_ident("a variant name after `.`");
                if self.at_punct(Punct::LParen) {
                    let args = self.parse_variant_args();
                    PatKind::Enum {
                        path: name,
                        path_span: name_span,
                        dot_span: Some(start),
                        args,
                        fields: None,
                        dotted: true,
                    }
                } else if self.at_punct(Punct::LBrace) {
                    // Structured variant (P46.2.u14): `.V { f: p, let g }`.
                    let (args, names) = self.parse_variant_field_pats();
                    PatKind::Enum {
                        path: name,
                        path_span: name_span,
                        dot_span: Some(start),
                        args,
                        fields: Some(names),
                        dotted: true,
                    }
                } else {
                    PatKind::Enum {
                        path: name,
                        path_span: name_span,
                        dot_span: Some(start),
                        args: Vec::new(),
                        fields: None,
                        dotted: true,
                    }
                }
            }
            // `let x`: an explicit binding (P46.2.u14, "patterns test, `let` introduces
            // bindings"). Its binding is the same as a bare identifier's.
            TokenKind::Keyword(Keyword::Let) => {
                self.bump();
                let (name, name_span) = self.expect_ident("binding name after `let`");
                PatKind::Binding {
                    access: None,
                    name,
                    name_span,
                }
            }
            // S01: `Ok(p)`/`Err(p)` are the Result pattern.
            TokenKind::Ident(name)
                if matches!(name.as_ref(), "Ok" | "Err") && self.nth_at_punct(1, Punct::LParen) =>
            {
                let is_ok = name.as_ref() == "Ok";
                self.bump();
                self.expect_punct(Punct::LParen, "`(` after `Ok`/`Err`");
                let sub = self.parse_pattern();
                self.expect_punct(Punct::RParen, "`)` after the pattern");
                PatKind::Result {
                    is_ok,
                    sub: Box::new(sub),
                }
            }
            // S01: a bare `Ok`/`Err` is not a binding (that would silently match every
            // value). It is an error at the pattern; the pattern becomes a wildcard so
            // the rest of the arm is still checked.
            TokenKind::Ident(name) if matches!(name.as_ref(), "Ok" | "Err") => {
                self.bump();
                let message = format!("`{0}` is a constructor, write `{0}(p)`", name.as_ref());
                self.error("E0201", &message);
                PatKind::Wild
            }
            TokenKind::Keyword(Keyword::Read)
            | TokenKind::Keyword(Keyword::Write)
            | TokenKind::Keyword(Keyword::Move) => {
                let access = if self.at_keyword(Keyword::Read) {
                    Access::Read
                } else if self.at_keyword(Keyword::Write) {
                    Access::Write
                } else {
                    Access::Move
                };
                self.bump();
                let (name, name_span) = self.expect_ident("binding name");
                PatKind::Binding {
                    access: Some(access),
                    name,
                    name_span,
                }
            }
            TokenKind::Ident(name) => {
                self.bump();
                if name.as_ref() == "none"
                    && !self.at_punct(Punct::LParen)
                    && !self.at_punct(Punct::LBrace)
                {
                    PatKind::None
                } else if self.at_punct(Punct::LParen) {
                    // A46-03 / phase-46 invariant 7: variant selection requires
                    // the leading `.`. `some(...)` is the canonical Optional
                    // pattern (phase 46 §2/§6.8) and `none` takes no payload;
                    // every other bare `Variant(...)` is the legacy migration
                    // shim — it still parses the payload (so the arm keeps its
                    // shape), but it is rejected here with E4601.
                    if name.as_ref() != "some" {
                        if name.as_ref() == "none" {
                            self.error("E0002", "`none` does not take a payload");
                        } else {
                            self.error(
                                "E4601",
                                &format!(
                                    "`{0}(...)` does not select a variant; write `.{0}(...)`",
                                    name.as_ref()
                                ),
                            );
                        }
                    }
                    let args = self.parse_variant_args();
                    PatKind::Enum {
                        path: name,
                        path_span: start,
                        dot_span: None,
                        args,
                        fields: None,
                        dotted: false,
                    }
                } else if self.at_punct(Punct::LBrace) {
                    self.bump();
                    let mut fields = Vec::new();
                    while !self.at_punct(Punct::RBrace) && !self.is_eof() {
                        let (fname, _) = self.expect_ident("field name");
                        let sub = if self.eat_punct(Punct::Colon) {
                            Some(self.parse_pattern())
                        } else {
                            None
                        };
                        fields.push((fname, sub));
                        if !self.eat_punct(Punct::Comma) {
                            break;
                        }
                    }
                    self.expect_punct(Punct::RBrace, "`}` after struct patterns");
                    PatKind::Struct { path: name, fields }
                } else {
                    PatKind::Binding {
                        access: None,
                        name,
                        name_span: start,
                    }
                }
            }
            TokenKind::Punct(Punct::LParen) => {
                self.bump();
                let mut elems = Vec::new();
                while !self.at_punct(Punct::RParen) && !self.is_eof() {
                    elems.push(self.parse_pattern());
                    if !self.eat_punct(Punct::Comma) {
                        break;
                    }
                }
                self.expect_punct(Punct::RParen, "`)` after the tuple pattern");
                PatKind::Tuple(elems)
            }
            TokenKind::IntLit { raw, base } => {
                self.bump();
                let lo = PatBound {
                    negative: false,
                    raw,
                    base,
                };
                if self.at_punct(Punct::DotDot) || self.at_punct(Punct::DotDotEq) {
                    self.parse_range_pattern_tail(lo)
                } else {
                    PatKind::Literal(Literal::Int {
                        raw: lo.raw,
                        base: lo.base,
                    })
                }
            }
            // A negative integer is a range bound (`-5..0`, `-5..=-1`) and, since
            // phase-46 rev 28 (S26), a pattern of its own: a bare `-5` is the
            // degenerate inclusive range. Every consumer already handles a
            // negative bound, so the range check (E0314) and the type test apply
            // unchanged, and `tn fmt` prints the bound alone.
            TokenKind::Punct(Punct::Minus) => {
                self.bump();
                match self.kind().clone() {
                    TokenKind::IntLit { raw, base } => {
                        self.bump();
                        let lo = PatBound {
                            negative: true,
                            raw,
                            base,
                        };
                        if self.at_punct(Punct::DotDot) || self.at_punct(Punct::DotDotEq) {
                            self.parse_range_pattern_tail(lo)
                        } else {
                            PatKind::Range {
                                lo: lo.clone(),
                                hi: lo,
                                inclusive: true,
                            }
                        }
                    }
                    _ => {
                        self.error("E0002", "expected a pattern");
                        PatKind::Wild
                    }
                }
            }
            TokenKind::StrLit(value) => {
                self.bump();
                PatKind::Literal(Literal::Str(value))
            }
            TokenKind::CharLit(value) => {
                self.bump();
                PatKind::Literal(Literal::Char(value))
            }
            TokenKind::Keyword(Keyword::True) => {
                self.bump();
                PatKind::Literal(Literal::Bool(true))
            }
            TokenKind::Keyword(Keyword::False) => {
                self.bump();
                PatKind::Literal(Literal::Bool(false))
            }
            _ => {
                self.error("E0002", "expected a pattern");
                PatKind::Wild
            }
        };
        let end = if self.pos > 0 {
            self.tokens[self.pos - 1].span
        } else {
            start
        };
        Pat {
            id: self.next_id(),
            span: start.merge(end),
            kind,
        }
    }

    /// The `..` / `..=` and upper bound of a range pattern, after its lower
    /// bound (phase-46 rev 19). Both bounds must be integer literals; open forms
    /// (`lo..`, `..hi`) are not range patterns and report E0002.
    fn parse_range_pattern_tail(&mut self, lo: PatBound) -> PatKind {
        let inclusive = self.at_punct(Punct::DotDotEq);
        self.bump();
        let negative = self.eat_punct(Punct::Minus);
        match self.kind().clone() {
            TokenKind::IntLit { raw, base } => {
                self.bump();
                PatKind::Range {
                    lo,
                    hi: PatBound {
                        negative,
                        raw,
                        base,
                    },
                    inclusive,
                }
            }
            _ => {
                self.error(
                    "E0002",
                    "expected an integer literal as the range upper bound",
                );
                PatKind::Wild
            }
        }
    }

    /// The field list of a structured-variant pattern, after the variant name:
    /// `{ f: sub, let g, … }` (P46.2.u14). `let g` is shorthand for `g: let g`.
    /// Returns the sub-patterns and their field names, both in source order.
    fn parse_variant_field_pats(&mut self) -> (Vec<Pat>, Vec<Symbol>) {
        self.bump(); // `{`
        let mut args = Vec::new();
        let mut names = Vec::new();
        while !self.at_punct(Punct::RBrace) && !self.is_eof() {
            let (fname, sub) = if self.at_keyword(Keyword::Let) {
                self.bump();
                let (fname, fspan) = self.expect_ident("field name after `let`");
                let sub = Pat {
                    id: self.next_id(),
                    span: fspan,
                    kind: PatKind::Binding {
                        access: None,
                        name: fname.clone(),
                        name_span: fspan,
                    },
                };
                (fname, sub)
            } else {
                let (fname, fspan) = self.expect_ident("field name");
                if self.at_punct(Punct::Comma) || self.at_punct(Punct::RBrace) {
                    // Rev 29: a bare field name binds the field, `f` = `f: f`
                    // (rev 24: a bare identifier in a pattern binds).
                    let sub = Pat {
                        id: self.next_id(),
                        span: fspan,
                        kind: PatKind::Binding {
                            access: None,
                            name: fname.clone(),
                            name_span: fspan,
                        },
                    };
                    (fname, sub)
                } else {
                    self.expect_punct(Punct::Colon, "`:` after the field name");
                    (fname, self.parse_pattern())
                }
            };
            names.push(fname);
            args.push(sub);
            if !self.eat_punct(Punct::Comma) {
                break;
            }
        }
        self.expect_punct(Punct::RBrace, "`}` after the variant fields");
        (args, names)
    }

    /// The payload argument list of a variant pattern, after the variant name:
    /// `(sub, …)`. Shared by the bare legacy `Variant(…)` form and the
    /// canonical leading-`.` `.Variant(…)` form (phase-46 rev 10).
    fn parse_variant_args(&mut self) -> Vec<Pat> {
        self.bump(); // `(`
        let mut args = Vec::new();
        while !self.at_punct(Punct::RParen) && !self.is_eof() {
            args.push(self.parse_pattern());
            if !self.eat_punct(Punct::Comma) {
                break;
            }
        }
        self.expect_punct(Punct::RParen, "`)` after variant patterns");
        args
    }

    // -- expressions -------------------------------------------------------
}
