//! Statement and block parsing (pure move from `lib.rs`).

use ast::*;
use diag::Diagnostic;
use lexer::{Keyword, Punct, TokenKind};
use span::Span;
use symbol::{sym, Symbol};

use super::{binop_of, is_projected, item_span, pattern_has_move, Parser};

/// The `let` modifier of Phase 47 increment E. The `reduce` form parses its
/// `with <combine>` after the initializer, so the modifier is decided first.
enum ParallelLetModifier {
    Plain,
    Local,
    Reduce,
}

impl Parser {
    pub(crate) fn parse_block(&mut self) -> Block {
        if !self.enter_nesting() {
            let span = self.span();
            return Block {
                id: self.next_id(),
                span,
                stmts: Vec::new(),
            };
        }
        let block = self.parse_block_body();
        self.leave_nesting();
        block
    }

    fn parse_block_body(&mut self) -> Block {
        let start = self.expect_punct(Punct::LBrace, "`{` to begin a block");
        let mut stmts = Vec::new();
        while !self.at_punct(Punct::RBrace) && !self.is_eof() {
            let before = self.pos;
            if let Some(stmt) = self.parse_stmt() {
                stmts.push(stmt);
            } else {
                self.synchronize_stmt();
            }
            if self.pos == before {
                // Guarantee progress so malformed input cannot loop forever.
                self.bump();
            }
        }
        let end = self.expect_punct(Punct::RBrace, "`}` to close the block");
        Block {
            id: self.next_id(),
            span: start.merge(end),
            stmts,
        }
    }

    pub(crate) fn parse_stmt(&mut self) -> Option<Stmt> {
        match self.kind().clone() {
            TokenKind::Keyword(Keyword::Let) => Some(self.parse_let(Vec::new())),
            TokenKind::Keyword(Keyword::Const) => Some(self.parse_local_const(Vec::new())),
            // Phase 47 §24: `join;` — the lexical phase boundary of a `parallel`
            // region. `join` stays a contextual name (an ordinary identifier followed
            // by `;` is a statement of that value), so the statement form is
            // recognized by the following `;` and nothing else.
            TokenKind::Ident(name)
                if name.as_ref() == "join" && self.nth_at_punct(1, Punct::Semi) =>
            {
                let span = self.span();
                self.bump();
                self.bump();
                Some(Stmt {
                    id: self.next_id(),
                    span,
                    kind: StmtKind::Join,
                })
            }
            // Phase 47 §4: `concurrent { … }` — the structured async lifetime.
            // `concurrent` stays a contextual name; the statement form is the
            // identifier followed by the scope's block.
            TokenKind::Ident(name)
                if name.as_ref() == "concurrent" && self.nth_at_punct(1, Punct::LBrace) =>
            {
                let start = self.span();
                self.bump();
                let body = self.parse_block();
                let span = start.merge(body.span);
                Some(Stmt {
                    id: self.next_id(),
                    span,
                    kind: StmtKind::Concurrent { body },
                })
            }
            // Phase 47 §4.1: `spawn { … }` and `spawn f(args);` — one surface keyword
            // whose kind the checker resolves from the nearest enclosing structured
            // scope. It stays contextual: the item form is recognized when an
            // identifier follows, so a call through a value named `spawn` (`spawn(x)`)
            // remains an ordinary expression.
            TokenKind::Ident(name)
                if name.as_ref() == "spawn"
                    && (self.nth_at_punct(1, Punct::LBrace)
                        || matches!(
                            self.tokens.get(self.pos + 1).map(|t| &t.kind),
                            Some(TokenKind::Ident(_))
                        )) =>
            {
                let start = self.span();
                self.bump();
                let body = if self.at_punct(Punct::LBrace) {
                    // The block form may keep the statement's own `;` (design §25
                    // writes `spawn { ... };`), so it is optional here.
                    let block = self.parse_block();
                    if self.at_punct(Punct::Semi) {
                        self.bump();
                    }
                    block
                } else {
                    // The item form: the spawned work is that one call.
                    let expr = self.parse_expr();
                    let span = expr.span;
                    if self.at_punct(Punct::Semi) {
                        self.bump();
                    } else if !self.at_punct(Punct::RBrace) && !self.is_eof() {
                        self.error("E0002", "expected `;` after `spawn`");
                    }
                    Block {
                        id: self.next_id(),
                        span,
                        stmts: vec![Stmt {
                            id: self.next_id(),
                            span,
                            kind: StmtKind::Expr(expr),
                        }],
                    }
                };
                let span = start.merge(body.span);
                Some(Stmt {
                    id: self.next_id(),
                    span,
                    kind: StmtKind::Spawn { body },
                })
            }
            // `static let …` — a local static (Phase 45). `static` is a
            // contextual keyword here (a storage-duration modifier), so it does
            // not become reserved elsewhere.
            TokenKind::Ident(name)
                if name.as_ref() == "static" && self.nth_at_keyword(1, Keyword::Let) =>
            {
                let start = self.span();
                self.bump();
                Some(self.parse_let_spanned(Vec::new(), Some(start)))
            }
            TokenKind::Punct(Punct::At) => {
                let attrs = self.parse_attributes();
                if self.at_keyword(Keyword::Let) {
                    Some(self.parse_let(attrs))
                } else if matches!(self.kind(), TokenKind::Ident(name) if name.as_ref() == "static")
                    && self.nth_at_keyword(1, Keyword::Let)
                {
                    let start = self.span();
                    self.bump();
                    Some(self.parse_let_spanned(attrs, Some(start)))
                } else {
                    self.parse_item_after(attrs).map(|item| {
                        let span = item_span(&item);
                        Stmt {
                            id: self.next_id(),
                            span,
                            kind: StmtKind::Item(item),
                        }
                    })
                }
            }
            TokenKind::Keyword(Keyword::If) => Some(self.parse_if_stmt()),
            TokenKind::Keyword(Keyword::When) if self.at_when_statement() => {
                Some(self.parse_when())
            }
            TokenKind::Keyword(Keyword::While) => Some(self.parse_while()),
            TokenKind::Keyword(Keyword::Region) if self.at_region_block() => {
                let start = self.bump().span;
                let body = self.parse_block();
                let span = start.merge(body.span);
                Some(Stmt {
                    id: self.next_id(),
                    span,
                    kind: StmtKind::Region { body },
                })
            }
            // Phase 47 §5: `parallel { … }` — a structured CPU region whose
            // closing brace is an implicit join. The region may legally run
            // fully sequentially, which is exactly what v1 returns; the
            // options (`workers`/`on`/`require`) and `parallel for` are the
            // following increments.
            TokenKind::Keyword(Keyword::Parallel) if self.at_parallel_form() => {
                let start = self.bump().span;
                // Phase 47 §5: the region's executor request, when written as
                // `parallel (workers: 8, require: true) { … }`. A `(` right after the
                // keyword is always this list: the data-parallel form's parenthesized
                // header comes after its `for`, so there is nothing to disambiguate.
                let options = self.parse_parallel_options();
                // Phase 47 §5: `parallel for` — the data-parallel form. The
                // frozen language spells the header as the ordinary `for` header
                // (`parallel for item of items { … }`); the design's parenthesized
                // `parallel for (item of items)` maps onto it. v1 lowers the form
                // to the canonical serial schedule — the region's one node is the
                // loop, which runs its iterations in logical order — and the
                // per-iteration nodes, chunking, the `grainsize` hint and the
                // cross-iteration conflict rejection are increment D's remaining
                // analysis half. A consuming header (`for move item of …`) is
                // already rejected by `parse_for` (E0010), which is the recorded
                // G06 dependency of D's ownership-decomposition half.
                if self.at_keyword(Keyword::For) {
                    let loop_stmt = self.parse_for();
                    let span = start.merge(loop_stmt.span);
                    let block = Block {
                        id: self.next_id(),
                        span,
                        stmts: vec![loop_stmt],
                    };
                    return Some(Stmt {
                        id: self.next_id(),
                        span,
                        kind: StmtKind::Parallel {
                            body: block,
                            iteration: true,
                            options,
                        },
                    });
                }
                let body = self.parse_block();
                let span = start.merge(body.span);
                Some(Stmt {
                    id: self.next_id(),
                    span,
                    kind: StmtKind::Parallel {
                        body,
                        iteration: false,
                        options,
                    },
                })
            }
            TokenKind::Keyword(Keyword::For) => Some(self.parse_for()),
            TokenKind::Ident(name)
                if name.as_ref() == "comptime" && self.nth_at_keyword(1, Keyword::For) =>
            {
                self.error(
                    "E3511",
                    "`comptime for` was renamed to `for type` (`for type T of <domain>`)",
                );
                self.bump();
                Some(self.parse_for())
            }
            TokenKind::Keyword(Keyword::Match) => Some(self.parse_match()),
            TokenKind::Keyword(Keyword::Break) => {
                let span = self.bump().span;
                // Phase 01 §5.3: the grammar is `break ';'` - a value form is
                // not part of the surface, and the terminator is mandatory.
                self.expect_punct(Punct::Semi, "`;` after `break`");
                Some(Stmt {
                    id: self.next_id(),
                    span,
                    kind: StmtKind::Break,
                })
            }
            TokenKind::Keyword(Keyword::Continue) => {
                let span = self.bump().span;
                self.expect_punct(Punct::Semi, "`;` after `continue`");
                Some(Stmt {
                    id: self.next_id(),
                    span,
                    kind: StmtKind::Continue,
                })
            }
            TokenKind::Keyword(Keyword::Return) => {
                let start = self.bump().span;
                let value = if self.at_punct(Punct::Semi) || self.at_punct(Punct::RBrace) {
                    None
                } else {
                    Some(self.parse_expr())
                };
                let end = if self.at_punct(Punct::Semi) {
                    self.bump().span
                } else {
                    self.expect_punct(Punct::Semi, "`;` after `return`")
                };
                Some(Stmt {
                    id: self.next_id(),
                    span: start.merge(end),
                    kind: StmtKind::Return(value),
                })
            }
            TokenKind::Keyword(Keyword::Struct)
            | TokenKind::Keyword(Keyword::Enum)
            | TokenKind::Keyword(Keyword::Function)
            | TokenKind::Keyword(Keyword::Class)
            | TokenKind::Keyword(Keyword::Interface)
            | TokenKind::Keyword(Keyword::Extension) => {
                let item = self.parse_item()?;
                let span = item_span(&item);
                Some(Stmt {
                    id: self.next_id(),
                    span,
                    kind: StmtKind::Item(item),
                })
            }
            TokenKind::Ident(name)
                if self.at_function_modifier()
                    || (name.as_ref() == "extend" && self.at_legacy_extend()) =>
            {
                let item = self.parse_item()?;
                let span = item_span(&item);
                Some(Stmt {
                    id: self.next_id(),
                    span,
                    kind: StmtKind::Item(item),
                })
            }
            TokenKind::Punct(Punct::LBrace) => {
                let block = self.parse_block();
                let span = block.span;
                let expr = Expr {
                    id: self.next_id(),
                    span,
                    kind: ExprKind::Block(block),
                };
                Some(Stmt {
                    id: self.next_id(),
                    span,
                    kind: StmtKind::Expr(expr),
                })
            }
            _ => {
                let expr = self.parse_expr();
                let span = expr.span;
                if self.at_punct(Punct::Semi) {
                    self.bump();
                } else if !self.at_punct(Punct::RBrace) && !self.is_eof() {
                    self.error("E0002", "expected `;` after expression statement");
                }
                Some(Stmt {
                    id: self.next_id(),
                    span,
                    kind: StmtKind::Expr(expr),
                })
            }
        }
    }

    pub(crate) fn parse_let(&mut self, attributes: Vec<Attribute>) -> Stmt {
        self.parse_let_spanned(attributes, None)
    }

    /// `let …` (or `static let …` when `static_start` is set): a local static is
    /// a `let` binding with a `static` storage duration (Phase 45).
    pub(crate) fn parse_let_spanned(
        &mut self,
        attributes: Vec<Attribute>,
        static_start: Option<Span>,
    ) -> Stmt {
        self.parse_binding_stmt(attributes, static_start, false)
    }

    /// Phase 45 rev 19: a block-scope `const NAME: T = e;`, a `read` binding whose
    /// initializer the checker folds.
    pub(crate) fn parse_local_const(&mut self, attributes: Vec<Attribute>) -> Stmt {
        self.parse_binding_stmt(attributes, None, true)
    }

    fn parse_binding_stmt(
        &mut self,
        attributes: Vec<Attribute>,
        static_start: Option<Span>,
        is_const: bool,
    ) -> Stmt {
        let let_span = self.bump().span;
        let start = static_start.unwrap_or(let_span);
        let (mut storage, access) = if is_const {
            (None, Some(Access::Read))
        } else {
            self.parse_intents()
        };
        if static_start.is_some() {
            storage = Some(StorageIntent::Static);
        }
        // Phase 47 §5 (increment E): `let local x = e;` and
        // `let reduce acc = e with <combine>;`. Both names stay usable as
        // binding names, so they only count as modifiers when a name follows.
        let parallel_modifier = if is_const {
            ParallelLetModifier::Plain
        } else {
            self.parse_parallel_let_modifier()
        };
        let (name, name_span, pat) =
            if self.at_punct(Punct::LParen) || self.at_punct(Punct::Underscore) {
                let pat = self.parse_pattern_atom();
                (sym("<tuple>"), pat.span, Some(pat))
            } else {
                let (name, span) = self.expect_ident("binding name");
                (name, span, None)
            };
        // CR-ast-03: `placeholder_name` is a sentinel exactly when a pattern
        // carries the bindings. The assertion keeps the two in step, so a reader
        // that skips `pat` cannot resolve `<tuple>` as an identifier by accident.
        debug_assert_eq!(
            pat.is_some(),
            name.as_ref() == "<tuple>",
            "the `placeholder_name` sentinel must agree with `pat`"
        );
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
        let parallel = match parallel_modifier {
            ParallelLetModifier::Plain => None,
            ParallelLetModifier::Local => Some(ParallelLet::Local),
            ParallelLetModifier::Reduce => {
                let combine = self.parse_reduce_combine();
                Some(ParallelLet::Reduce { combine })
            }
        };
        if access == Some(Access::Move) && !self.features.partial_moves {
            if let Some(expr) = &init {
                if is_projected(expr) {
                    self.error("E0012", "partial moves are not supported in this version");
                }
            }
        }
        let end = if self.at_punct(Punct::Semi) {
            self.bump().span
        } else {
            self.expect_punct(Punct::Semi, "`;` after `let`");
            self.span()
        };
        Stmt {
            id: self.next_id(),
            span: start.merge(end),
            kind: StmtKind::Let {
                storage,
                access,
                placeholder_name: name,
                name_span,
                ty,
                init,
                attributes,
                pat,
                parallel,
                is_const,
            },
        }
    }

    /// Phase 47 §5 (increment E): the contextual `local`/`reduce` modifier of a
    /// `let`.
    /// Phase 47 §5: a `parallel` region's option list — `(workers: 8, require: true)`,
    /// with the design's multiline spelling (a trailing comma is allowed). The names are
    /// contextual, so a region that writes no options keeps the plain `parallel { … }`
    /// spelling. The values stay as written here: the checker decides which of them a
    /// static capacity can be (`workers`/`grainsize` are constants, `require` a constant
    /// bool) and reports **E4713** for the rest.
    pub(crate) fn parse_parallel_options(&mut self) -> ParallelOptions {
        let mut options = ParallelOptions::default();
        if !self.at_punct(Punct::LParen) {
            return options;
        }
        self.bump();
        while !self.at_punct(Punct::RParen) && !self.is_eof() {
            let name_span = self.span();
            let name = match self.kind().clone() {
                TokenKind::Ident(name) => name,
                _ => {
                    self.error("E0002", "expected a `parallel` option name");
                    self.synchronize_stmt();
                    break;
                }
            };
            self.bump();
            if !self.eat_punct(Punct::Colon) {
                self.error("E0002", "expected `:` after the option name");
            }
            let value = self.parse_expr();
            let slot = match name.as_ref() {
                "workers" => &mut options.workers,
                "require" => &mut options.require,
                "grainsize" => &mut options.grainsize,
                "on" => &mut options.on,
                _ => {
                    let _ = name_span;
                    self.error("E4713", "unknown `parallel` option");
                    if !self.eat_punct(Punct::Comma) {
                        break;
                    }
                    continue;
                }
            };
            if slot.is_none() {
                *slot = Some(Box::new(value));
            } else {
                self.error("E4713", "duplicate `parallel` option");
            }
            if !self.eat_punct(Punct::Comma) {
                break;
            }
        }
        self.expect_punct(Punct::RParen, "`)` to close the `parallel` options");
        options
    }

    fn parse_parallel_let_modifier(&mut self) -> ParallelLetModifier {
        let name = match self.kind() {
            TokenKind::Ident(name) => name.clone(),
            _ => return ParallelLetModifier::Plain,
        };
        let reduce = match name.as_ref() {
            "local" => false,
            "reduce" => true,
            _ => return ParallelLetModifier::Plain,
        };
        if !self.nth_is_name(1) {
            return ParallelLetModifier::Plain;
        }
        self.bump();
        if reduce {
            ParallelLetModifier::Reduce
        } else {
            ParallelLetModifier::Local
        }
    }

    /// `with <combine>` — the combine operator of a `let reduce` (Phase 47 §21).
    fn parse_reduce_combine(&mut self) -> CombineOp {
        if matches!(self.kind(), TokenKind::Ident(name) if name.as_ref() == "with") {
            self.bump();
        } else {
            self.error(
                "E4709",
                "expected `with <combine>` after the reduction's initial value",
            );
        }
        if let TokenKind::Ident(name) = self.kind() {
            let name = name.clone();
            let span = self.bump().span;
            return CombineOp::Named { name, span };
        }
        // Any binary-operator token is accepted here so the *checker* reports
        // the illegal ones with the frozen remedy (E4709: only the pure,
        // associative operators are legal combines).
        if let Some((op, _)) = binop_of(self.kind()) {
            let span = self.bump().span;
            return CombineOp::Binary { op, span };
        }
        let span = self.span();
        self.error(
            "E4709",
            "expected a combine operator (`saturating_add`, `saturating_sub`, `min`, `max`, `&`, `|`, `^`)",
        );
        CombineOp::Named {
            name: sym(""),
            span,
        }
    }

    pub(crate) fn parse_if_stmt(&mut self) -> Stmt {
        let start = self.bump().span;
        // Phase 46 rev 20: the conditional binding is `if (let p = e) block`.
        if let Some((pat, scrutinee)) = self.parse_conditional_binding("if") {
            let then = self.parse_block();
            let els = self.parse_else_stmt();
            // Phase 28 I7: a consuming pattern (`move`) is gated behind
            // `--partial-moves`; without it the form stays rejected.
            if !self.features.partial_moves && pattern_has_move(&pat) {
                self.error(
                    "E0011",
                    "consuming patterns (`move`) are not supported in this version",
                );
            }
            let end = els.as_ref().map(|s| s.span).unwrap_or(then.span);
            Stmt {
                id: self.next_id(),
                span: start.merge(end),
                kind: StmtKind::IfLet {
                    pat,
                    scrutinee,
                    then,
                    els,
                },
            }
        } else {
            let cond = self.parse_paren_condition("if");
            let then = self.parse_block();
            let els = self.parse_else_stmt();
            let end = els.as_ref().map(|s| s.span).unwrap_or(then.span);
            Stmt {
                id: self.next_id(),
                span: start.merge(end),
                kind: StmtKind::If { cond, then, els },
            }
        }
    }

    /// The conditional-binding head of `if` and `while`: `(let p = e)` (phase 46
    /// rev 20). Returns `None` for a plain condition. The unparenthesized
    /// `let p = e` is **E0014**, the code of the other missing-parenthesis
    /// conditions, with a note showing the parenthesized form. It is then read as
    /// if it were parenthesized, so the body still parses and no cascade follows.
    fn parse_conditional_binding(&mut self, construct: &str) -> Option<(Pat, Expr)> {
        let parenthesized = self.at_punct(Punct::LParen) && self.nth_at_keyword(1, Keyword::Let);
        if !parenthesized && !self.at_keyword(Keyword::Let) {
            return None;
        }
        if parenthesized {
            self.bump(); // `(`
        } else {
            let message = format!("`{construct}` requires parentheses around its condition");
            let note = format!("write `{construct} (let p = e) {{ … }}`");
            self.error_with_note("E0014", &message, &note);
        }
        self.bump(); // `let`
        let pat = self.parse_pattern();
        self.expect_punct(Punct::Eq, &format!("`=` in `{construct} (let …)`"));
        let scrutinee = if parenthesized {
            self.parse_expr()
        } else {
            // Recovery: the body block follows the scrutinee directly.
            self.parse_expr_before_block()
        };
        if parenthesized {
            self.expect_punct(
                Punct::RParen,
                &format!("`)` after the `{construct} (let …)` binding"),
            );
        }
        Some((pat, scrutinee))
    }

    /// Parses `else` as a statement: either a block expression statement or a
    /// nested `if` statement.
    pub(crate) fn parse_else_stmt(&mut self) -> Option<Box<Stmt>> {
        if !self.eat_keyword(Keyword::Else) {
            return None;
        }
        if self.at_keyword(Keyword::If) {
            Some(self.nested(
                |p| Box::new(p.overflow_stmt()),
                |p| Box::new(p.parse_if_stmt()),
            ))
        } else {
            let block = self.parse_block();
            let span = block.span;
            let expr = Expr {
                id: self.next_id(),
                span,
                kind: ExprKind::Block(block),
            };
            Some(Box::new(Stmt {
                id: self.next_id(),
                span,
                kind: StmtKind::Expr(expr),
            }))
        }
    }

    /// Requires parentheses around a control-flow condition/scrutinee
    /// (`if (…)`, `while (…)`, `match (…)`).
    pub(crate) fn parse_paren_condition(&mut self, construct: &str) -> Expr {
        if self.eat_punct(Punct::LParen) {
            let cond = self.parse_expr();
            self.expect_punct(Punct::RParen, "`)` after the condition");
            return cond;
        }
        self.error(
            "E0014",
            &format!("`{construct}` requires parentheses around its condition"),
        );
        self.parse_expr()
    }

    /// `when (pred) { … } else when (pred) { … } else { … }` (Phase 42).
    /// Every `when` chain must end with `else` (**E4202**).
    pub(crate) fn parse_when(&mut self) -> Stmt {
        let start = self.bump().span;
        self.expect_punct(Punct::LParen, "`(` after `when`");
        let predicate = self.parse_predicate();
        self.expect_punct(Punct::RParen, "`)` after the `when` predicate");
        let body = self.parse_block();
        let mut arms = vec![(predicate, body)];
        let mut else_block = None;
        while self.at_keyword(Keyword::Else) {
            self.bump();
            if self.at_keyword(Keyword::When) {
                self.bump();
                self.expect_punct(Punct::LParen, "`(` after `when`");
                let predicate = self.parse_predicate();
                self.expect_punct(Punct::RParen, "`)` after the `when` predicate");
                let body = self.parse_block();
                arms.push((predicate, body));
            } else {
                else_block = Some(self.parse_block());
                break;
            }
        }
        let end = match &else_block {
            Some(block) => block.span,
            None => arms.last().map(|(_, b)| b.span).unwrap_or(start),
        };
        if else_block.is_none() {
            self.error(
                "E4202",
                "a `when` chain must end with `else` (structural selection is exhaustive)",
            );
        }
        Stmt {
            id: self.next_id(),
            span: start.merge(end),
            kind: StmtKind::When { arms, else_block },
        }
    }

    pub(crate) fn parse_while(&mut self) -> Stmt {
        let start = self.bump().span;
        // Phase 46 rev 20: the conditional binding is `while (let p = e) block`.
        if let Some((pat, scrutinee)) = self.parse_conditional_binding("while") {
            let body = self.parse_block();
            let span = start.merge(body.span);
            // Phase 28 I7: gate a consuming pattern behind `--partial-moves`.
            if !self.features.partial_moves && pattern_has_move(&pat) {
                self.error(
                    "E0011",
                    "consuming patterns (`move`) are not supported in this version",
                );
            }
            Stmt {
                id: self.next_id(),
                span,
                kind: StmtKind::WhileLet {
                    pat,
                    scrutinee,
                    body,
                },
            }
        } else {
            let cond = self.parse_paren_condition("while");
            let body = self.parse_block();
            let span = start.merge(body.span);
            Stmt {
                id: self.next_id(),
                span,
                kind: StmtKind::While { cond, body },
            }
        }
    }

    pub(crate) fn parse_match(&mut self) -> Stmt {
        let start = self.bump().span;
        let scrutinee = self.parse_paren_condition("match");
        self.expect_punct(Punct::LBrace, "`{` after the match scrutinee");
        let arms = self.parse_match_arms();
        let end = self.expect_punct(Punct::RBrace, "`}` after the match arms");
        Stmt {
            id: self.next_id(),
            span: start.merge(end),
            kind: StmtKind::Match { scrutinee, arms },
        }
    }

    /// The head of a `for type` form - `NAME of DOMAIN` - shared by the
    /// statement loop and the item-level block (phase 55 §2.2). The caller
    /// has consumed `for` and `type`.
    pub(crate) fn parse_for_type_head(
        &mut self,
    ) -> (NodeId, Symbol, Span, Vec<TypeRef>, ForDomain) {
        let (binding, binding_span) = self.expect_ident("compile-time loop binding name");
        let name_id = self.next_id();
        if !self.eat_keyword(Keyword::Of) {
            self.error("E0002", "expected `of` in `for type`");
        }
        let mut types = Vec::new();
        let mut domain = ForDomain::Pack;
        if self.at_punct(Punct::LBracket) {
            domain = ForDomain::List;
            self.bump();
            while !self.at_punct(Punct::RBracket) && !self.is_eof() {
                types.push(self.parse_type());
                if !self.eat_punct(Punct::Comma) {
                    break;
                }
            }
            self.expect_punct(Punct::RBracket, "`]` after the type list");
        } else {
            types.push(self.parse_type_no_dot());
            // `for type F of T.Fields` / `for type I of T.Interfaces` —
            // structural list iteration (Phase 42).
            if self.at_punct(Punct::Dot) {
                self.bump();
                let (name, span) =
                    self.expect_ident("`Fields`, `Interfaces`, `GenericArguments`, or `Elements`");
                if name.as_ref() == "Fields" {
                    domain = ForDomain::Fields;
                } else if name.as_ref() == "Interfaces" {
                    domain = ForDomain::Interfaces;
                } else if name.as_ref() == "GenericArguments" {
                    domain = ForDomain::GenericArguments;
                } else if name.as_ref() == "Elements" {
                    domain = ForDomain::Elements;
                } else {
                    self.error(
                        "E3501",
                        "expected `Fields`, `Interfaces`, `GenericArguments`, or `Elements` after \
                         `.` in a `for type` domain",
                    );
                }
                let _ = span;
            }
        }
        (name_id, binding, binding_span, types, domain)
    }

    /// `for type T of [A, B] { ... }` / `for type T of Pack { ... }`.
    pub(crate) fn parse_for_type(&mut self, start: Span) -> Stmt {
        let (name_id, binding, binding_span, types, domain) = self.parse_for_type_head();
        let body = self.parse_block();
        let span = start.merge(body.span);
        Stmt {
            id: self.next_id(),
            span,
            kind: StmtKind::ForType {
                name_id,
                binding,
                binding_span,
                types,
                domain,
                body,
            },
        }
    }

    /// `for field f of T . Fields { … }` (phase 55 §2.1). The domain must be the
    /// `.Fields` form; the handle is bound by the resolver.
    pub(crate) fn parse_for_field(&mut self, start: Span) -> Stmt {
        let (binding, binding_span) = self.expect_ident("field handle name");
        let name_id = self.next_id();
        if !self.eat_keyword(Keyword::Of) {
            self.error("E0002", "expected `of` in `for field`");
        }
        let of = self.parse_type_no_dot();
        if self.at_punct(Punct::Dot) {
            self.bump();
            let (name, _) = self.expect_ident("`Fields`");
            if name.as_ref() != "Fields" {
                self.error(
                    "E3501",
                    "a `for field` domain is `Type.Fields`; other structural domains are `for type`",
                );
            }
        } else {
            self.error(
                "E3501",
                "a `for field` domain is `Type.Fields`; other structural domains are `for type`",
            );
        }
        let body = self.parse_block();
        let span = start.merge(body.span);
        Stmt {
            id: self.next_id(),
            span,
            kind: StmtKind::ForField {
                name_id,
                binding,
                binding_span,
                of,
                body,
            },
        }
    }

    /// `for item c of name { … }` (phase 55 §2.3 item 4): a structural loop over
    /// the members of the item set `name`. The handle is bound by the resolver.
    pub(crate) fn parse_for_item(&mut self, start: Span) -> Stmt {
        let (binding, binding_span) = self.expect_ident("item handle name");
        let name_id = self.next_id();
        if !self.eat_keyword(Keyword::Of) {
            self.error("E0002", "expected `of` in `for item`");
        }
        let (set, set_span) = self.expect_ident("item set name");
        let of = Expr {
            id: self.next_id(),
            span: set_span,
            kind: ExprKind::Path(set),
        };
        let _ = start;
        let body = self.parse_block();
        let span = start.merge(body.span);
        Stmt {
            id: self.next_id(),
            span,
            kind: StmtKind::ForItem {
                name_id,
                binding,
                binding_span,
                of,
                body,
            },
        }
    }

    pub(crate) fn parse_for(&mut self) -> Stmt {
        let start = self.bump().span;
        // `for type T of <domain>` — structural type iteration.
        if let TokenKind::Ident(name) = self.kind() {
            if name.as_ref() == "type"
                && matches!(
                    self.tokens.get(self.pos + 1).map(|t| &t.kind),
                    Some(TokenKind::Ident(_))
                )
            {
                self.bump();
                return self.parse_for_type(start);
            }
            // Phase 55 §2.1 item 1: `for field f of T.Fields { … }`. The word
            // `field` introduces this form only when a name and `of` follow, so
            // `for field of xs` stays a loop over a variable named `field`.
            if name.as_ref() == "field"
                && matches!(
                    self.tokens.get(self.pos + 1).map(|t| &t.kind),
                    Some(TokenKind::Ident(_))
                )
                && matches!(
                    self.tokens.get(self.pos + 2).map(|t| &t.kind),
                    Some(TokenKind::Keyword(Keyword::Of))
                )
            {
                self.bump();
                return self.parse_for_field(start);
            }
            // Phase 55 §2.3 item 4: `for item c of name { … }`, recognized by the
            // same shape as `for field` - the word `item`, a name, then `of`.
            if name.as_ref() == "item"
                && matches!(
                    self.tokens.get(self.pos + 1).map(|t| &t.kind),
                    Some(TokenKind::Ident(_))
                )
                && matches!(
                    self.tokens.get(self.pos + 2).map(|t| &t.kind),
                    Some(TokenKind::Keyword(Keyword::Of))
                )
            {
                self.bump();
                return self.parse_for_item(start);
            }
        }
        if self.at_punct(Punct::LParen) && self.for_paren_is_c_style() {
            self.error(
                "E0013",
                "C-style `for` is not supported; use `while`/`loop`/`for...of`",
            );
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
        let (binding, binding_span, pat) = if self.at_punct(Punct::LParen) {
            let pat = self.parse_pattern_atom();
            (sym("<tuple>"), pat.span, Some(pat))
        } else {
            let (name, span) = self.expect_ident("loop binding name");
            (name, span, None)
        };
        let kind = if self.eat_keyword(Keyword::Of) {
            ForKind::Of
        } else if self.eat_keyword(Keyword::In) {
            ForKind::In
        } else {
            self.error("E0002", "expected `of` or `in` in `for`");
            ForKind::Of
        };
        let iter = self.parse_expr_before_block();
        let body = self.parse_block();
        if access == Some(Access::Move) {
            self.report(
                Diagnostic::error("E0010", "`for move` is not supported in this version")
                    .with_primary(start.merge(body.span), "not supported yet"),
            );
        }
        let span = start.merge(body.span);
        Stmt {
            id: self.next_id(),
            span,
            kind: StmtKind::For {
                access,
                binding,
                binding_span,
                kind,
                iter,
                body,
                pat,
            },
        }
    }
}
