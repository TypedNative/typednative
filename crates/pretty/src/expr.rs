//! Expression printing (pure move from `lib.rs`).

use ast::*;

use super::Printer;

impl Printer {
    pub(crate) fn print_expr(&mut self, expr: &Expr, parent_prec: u8) {
        let prec = expr_precedence(&expr.kind);
        let needs_parens = prec < parent_prec;
        if needs_parens {
            self.write("(");
        }
        match &expr.kind {
            ExprKind::Literal(lit) => self.print_literal(lit),
            ExprKind::Path(name) => self.write(name),
            ExprKind::Binary { op, lhs, rhs } => {
                // `??` is right-associative: a left-nested `(a ?? b) ?? c`
                // needs parentheses, a right-nested `a ?? (b ?? c)` does not.
                if matches!(op, BinOp::Coalesce) {
                    self.print_expr(lhs, prec + 1);
                    self.write(" ");
                    self.write(binop_str(*op));
                    self.write(" ");
                    self.print_expr(rhs, prec);
                } else {
                    self.print_expr(lhs, prec);
                    self.write(" ");
                    self.write(binop_str(*op));
                    self.write(" ");
                    self.print_expr(rhs, prec + 1);
                }
            }
            ExprKind::Unary { op, operand } => {
                self.write(unop_str(*op));
                self.print_expr(operand, prec);
            }
            ExprKind::Call { callee, args } => {
                self.print_expr(callee, prec);
                self.write("(");
                for (i, arg) in args.iter().enumerate() {
                    if i > 0 {
                        self.write(", ");
                    }
                    self.print_expr(arg, 0);
                }
                self.write(")");
            }
            ExprKind::TypeRef(ty) => self.print_type(ty),
            // S16: the argument's access mark is part of the spelling, so the
            // printer keeps it (`f(write x)` round-trips).
            ExprKind::Arg { access, value } => {
                if matches!(access, Access::Write) {
                    self.write("write ");
                }
                self.print_expr(value, prec);
            }
            ExprKind::Field { base, name, .. } => {
                self.print_expr(base, prec);
                // Adjacent numeric projections must not form a floating-point
                // token: `pair.1.0` is different from `pair.1 .0`.
                if name.as_bytes().first().is_some_and(u8::is_ascii_digit)
                    && matches!(&base.kind, ExprKind::Field { name, .. }
                        if name.as_bytes().first().is_some_and(u8::is_ascii_digit))
                {
                    self.write(" ");
                }
                self.write(".");
                self.write(name);
            }
            ExprKind::Index { base, index } => {
                self.print_expr(base, prec);
                self.write("[");
                self.print_expr(index, 0);
                self.write("]");
            }
            ExprKind::Projection { base, handle } => {
                self.print_expr(base, prec);
                self.write(".(");
                self.print_expr(handle, 0);
                self.write(")");
            }
            ExprKind::StructLit { path, fields, .. } => {
                self.write(path);
                self.write(" {");
                for (i, field) in fields.iter().enumerate() {
                    if i > 0 {
                        self.write(",");
                    }
                    self.write(" ");
                    self.write(&field.name);
                    // A shorthand entry (`P { x }`) carries a value spanned like the
                    // field itself (parser `parse_field_inits`); print it bare.
                    if let Some(value) = field.value.as_ref().filter(|v| v.span != field.span) {
                        self.write(": ");
                        self.print_expr(value, 0);
                    }
                }
                self.write(" }");
            }
            ExprKind::VariantStructLit {
                base,
                variant,
                fields,
                ..
            } => {
                self.print_expr(base, 0);
                self.write(".");
                self.write(variant);
                self.write(" {");
                for (i, field) in fields.iter().enumerate() {
                    if i > 0 {
                        self.write(",");
                    }
                    self.write(" ");
                    self.write(&field.name);
                    // A shorthand entry (`P { x }`) carries a value spanned like the
                    // field itself (parser `parse_field_inits`); print it bare.
                    if let Some(value) = field.value.as_ref().filter(|v| v.span != field.span) {
                        self.write(": ");
                        self.print_expr(value, 0);
                    }
                }
                self.write(" }");
            }
            ExprKind::ContextualVariant { name, .. } => {
                self.write(".");
                self.write(name);
            }
            ExprKind::Template { parts } => {
                self.write("`");
                for part in parts {
                    match part {
                        TemplatePart::Text(text) => self.write(&escape_template_text(text)),
                        TemplatePart::Interp(expr) => {
                            self.write("${");
                            self.print_expr(expr, 0);
                            self.write("}");
                        }
                    }
                }
                self.write("`");
            }
            ExprKind::Is { scrutinee, ty } => {
                self.print_expr(scrutinee, prec);
                self.write(" is ");
                self.print_type(ty);
            }
            ExprKind::TryElse { operand, residual } => {
                self.write("try ");
                self.print_expr(operand, 0);
                self.write(" else ");
                match residual {
                    ElseResidual::Return => self.write("return"),
                    ElseResidual::Bind { name, body, .. } => {
                        self.write("(let ");
                        self.write(name);
                        self.write(") ");
                        self.print_block(body);
                    }
                    ElseResidual::Fallback(expr) => match &expr.kind {
                        ExprKind::Block(block) => self.print_block(block),
                        _ => self.print_expr(expr, 0),
                    },
                }
            }
            ExprKind::Move(inner) => {
                self.write("move ");
                self.print_expr(inner, prec);
            }
            // Phase 47 §3: the task's suspension point prints as written.
            // Phase 47 rev 64 (H1): the loop prints as written, not as lowered.
            ExprKind::ParallelFor { original, .. } => self.print_stmt(original),
            ExprKind::Await(inner) => {
                self.write("await ");
                self.print_expr(inner, prec);
            }
            ExprKind::Closure { params, body, .. } => {
                self.write("(");
                for (i, param) in params.iter().enumerate() {
                    if i > 0 {
                        self.write(", ");
                    }
                    self.print_param(param);
                }
                self.write(") => ");
                self.print_block(body);
            }
            ExprKind::Tuple(elems) => {
                self.write("(");
                for (i, elem) in elems.iter().enumerate() {
                    if i > 0 {
                        self.write(", ");
                    }
                    self.print_expr(elem, 0);
                }
                if elems.len() == 1 {
                    self.write(",");
                }
                self.write(")");
            }
            ExprKind::Array(elems) => {
                self.write("[");
                for (i, elem) in elems.iter().enumerate() {
                    if i > 0 {
                        self.write(", ");
                    }
                    self.print_expr(elem, 0);
                }
                self.write("]");
            }
            ExprKind::ArrayRepeat { value, count } => {
                self.write("[");
                self.print_expr(value, 0);
                self.write("; ");
                self.print_expr(count, 0);
                self.write("]");
            }
            ExprKind::Block(block) => self.print_block(block),
            ExprKind::If { cond, then, els } => {
                self.write("if (");
                self.print_expr(cond, 0);
                self.write(") ");
                self.print_block(then);
                if let Some(els) = els {
                    self.write(" else ");
                    match &els.kind {
                        ExprKind::Block(block) => self.print_block(block),
                        _ => self.print_expr(els, 0),
                    }
                }
            }
            ExprKind::Match { scrutinee, arms } => {
                self.write("match (");
                self.print_expr(scrutinee, 0);
                self.write(") { ");
                for arm in arms {
                    if arm.is_else {
                        self.write("else");
                    } else {
                        self.print_pat(&arm.pat);
                    }
                    if let Some(guard) = &arm.guard {
                        self.write(" if ");
                        self.print_expr(guard, 0);
                    }
                    self.write(" => ");
                    // A single-expression arm body prints bare; a block arm keeps
                    // its braces (both are blocks in the AST).
                    let mut bare = false;
                    if let [stmt] = &arm.body.stmts[..] {
                        if let StmtKind::Expr(e) = &stmt.kind {
                            self.print_expr(e, 0);
                            bare = true;
                        }
                    }
                    if !bare {
                        self.print_block(&arm.body);
                    }
                    // Every arm ends with a comma (design-alignment rule 3).
                    self.write(",");
                    self.write(" ");
                }
                self.write("}");
            }
            ExprKind::ResultCtor { is_ok, value } => {
                self.write(if *is_ok { "Ok(" } else { "Err(" });
                self.print_expr(value, 0);
                self.write(")");
            }
            ExprKind::Range {
                start,
                end,
                inclusive,
            } => {
                if let Some(start) = start {
                    self.print_expr(start, prec + 1);
                }
                self.write(if *inclusive { "..=" } else { ".." });
                if let Some(end) = end {
                    self.print_expr(end, prec + 1);
                }
            }
            ExprKind::Error => self.write("<error>"),
            ExprKind::Assign { target, value, op } => {
                self.print_expr(target, prec + 1);
                self.write(" ");
                match op {
                    Some(operator) => {
                        self.write(binop_str(*operator));
                        self.write("=");
                    }
                    None => self.write("="),
                }
                self.write(" ");
                self.print_expr(value, prec);
            }
        }
        if needs_parens {
            self.write(")");
        }
    }

    pub(crate) fn print_literal(&mut self, lit: &Literal) {
        match lit {
            Literal::Int { raw, .. } => self.write(raw),
            Literal::Float(raw) => self.write(raw),
            Literal::Str(value) => self.write(&escape_string(value)),
            Literal::Char(value) => self.write(&format!("'{}'", escape_char(*value))),
            Literal::Bool(value) => self.write(if *value { "true" } else { "false" }),
        }
    }

    // -- patterns ----------------------------------------------------------
}

pub(crate) fn binop_str(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Rem => "%",
        BinOp::Eq => "==",
        BinOp::Ne => "!=",
        BinOp::Lt => "<",
        BinOp::Le => "<=",
        BinOp::Gt => ">",
        BinOp::Ge => ">=",
        BinOp::And => "&&",
        BinOp::Or => "||",
        BinOp::Coalesce => "??",
        BinOp::BitAnd => "&",
        BinOp::BitOr => "|",
        BinOp::BitXor => "^",
        BinOp::Shl => "<<",
        BinOp::Shr => ">>",
    }
}

pub(crate) fn unop_str(op: UnOp) -> &'static str {
    match op {
        UnOp::Neg => "-",
        UnOp::Not => "!",
        UnOp::BitNot => "~",
    }
}

pub(crate) fn expr_precedence(kind: &ExprKind) -> u8 {
    match kind {
        ExprKind::Range { .. } => 0,
        ExprKind::Assign { .. } => 0,
        ExprKind::Binary { op, .. } => match op {
            BinOp::Coalesce => 1,
            BinOp::Or => 2,
            BinOp::And => 3,
            BinOp::Eq | BinOp::Ne => 4,
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => 5,
            BinOp::BitOr => 6,
            BinOp::BitXor => 7,
            BinOp::BitAnd => 8,
            BinOp::Shl | BinOp::Shr => 9,
            BinOp::Add | BinOp::Sub => 10,
            BinOp::Mul | BinOp::Div | BinOp::Rem => 11,
        },
        ExprKind::Is { .. } => 5,
        ExprKind::Unary { .. } => 12,
        ExprKind::Move(_) => 12,
        ExprKind::TryElse { .. } => 0,
        ExprKind::Call { .. } | ExprKind::Field { .. } | ExprKind::Index { .. } => 13,
        _ => 13,
    }
}

pub(crate) fn escape_string(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\0' => out.push_str("\\0"),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

pub(crate) fn escape_char(value: char) -> String {
    match value {
        '\'' => "\\'".to_string(),
        '\\' => "\\\\".to_string(),
        '\n' => "\\n".to_string(),
        '\t' => "\\t".to_string(),
        '\r' => "\\r".to_string(),
        '\0' => "\\0".to_string(),
        ch => ch.to_string(),
    }
}

pub(crate) fn escape_template_text(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        match ch {
            '`' => out.push_str("\\`"),
            '\\' => out.push_str("\\\\"),
            '$' => out.push_str("\\$"),
            ch => out.push(ch),
        }
    }
    out
}
