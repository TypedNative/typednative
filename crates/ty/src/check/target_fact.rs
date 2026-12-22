//! The target facts as compiler-known values (Phase 33 §13, Phase 42 §14).
//!
//! `target.os`, `target.arch`, `target.abi`, `target.endian` (a `string`) and
//! `target.pointer_bits` (a `usize`) describe the platform the program is compiled **for**,
//! read from the configured `--target-triple` text. They are not definitions: the resolver
//! leaves an unbound `target` alone (a user binding of that name wins) and this module
//! types, and the constant evaluator and the lowering fold, the five names. The closed set
//! comes from the shared `target-facts` crate, which `build.tn` uses as well.

use ast::{BinOp, Expr, ExprKind, Literal, TargetOperand};
use target_facts::FactValue;
use target_facts::TargetFacts;

use super::*;

impl Checker<'_> {
    /// Whether `base` is the name `target` with no binding behind it, the base of a fact.
    pub(crate) fn is_target_base(&self, base: &Expr) -> bool {
        matches!(&base.kind, ExprKind::Path(name) if name.as_ref() == "target")
            && self.res.def_of(base.id).is_none()
    }

    /// The compile-time value of `target.<name>`, when `base` is the bare `target` and `name`
    /// is one of the five facts.
    pub(crate) fn target_fact_value(&self, base: &Expr, name: &Symbol) -> Option<ConstVal> {
        if !self.is_target_base(base) {
            return None;
        }
        Some(match self.target_facts.fact(name.as_ref())? {
            FactValue::Text(text) => ConstVal::Str(text),
            FactValue::Int(value) => ConstVal::Int(value),
        })
    }

    /// Types `target.<name>`: a `string` for the textual facts, a `usize` for `pointer_bits`.
    /// An unknown name is reported once, naming the closed set.
    pub(crate) fn check_target_fact(&mut self, name: &Symbol, span: Span, node: NodeId) -> TyId {
        let ty = match self.target_facts.fact(name.as_ref()) {
            Some(FactValue::Text(_)) => self.cx.str_id(),
            Some(FactValue::Int(_)) => self.cx.usize_id(),
            None => {
                self.errors.push(
                    Diagnostic::error("E0304", format!("`{name}` is not a target fact"))
                        .with_primary(span, "unknown member of `target`")
                        .with_note(Diagnostic::note(
                            "the facts are `os`, `arch`, `abi`, `pointer_bits` and `endian` (Phase 33 §13)",
                        )),
                );
                return self.cx.error();
            }
        };
        self.types.insert(node, ty);
        ty
    }

    /// **W4436**: `target.<fact> == "value"` (or `!=`) where the compiler does not recognize the
    /// value for that fact, so a misspelling such as `"windwos"` is reported. The comparison is
    /// still an ordinary one, so a target with an OS of its own keeps working (Phase 33 §13
    /// item 5; design §6.5).
    pub(crate) fn warn_unknown_target_value(&mut self, op: BinOp, lhs: &Expr, rhs: &Expr) {
        if !matches!(op, BinOp::Eq | BinOp::Ne) {
            return;
        }
        let side = |this: &Self, fact: &Expr, other: &Expr| -> Option<(String, String, Span)> {
            let ExprKind::Field { base, name, .. } = &fact.kind else {
                return None;
            };
            if !this.is_target_base(base) {
                return None;
            }
            let value = match &other.kind {
                ExprKind::Literal(Literal::Str(text)) => text.to_string(),
                ExprKind::Literal(Literal::Int { raw, .. }) => raw.to_string(),
                _ => return None,
            };
            Some((name.to_string(), value, other.span))
        };
        let Some((fact, value, span)) = side(self, lhs, rhs).or_else(|| side(self, rhs, lhs))
        else {
            return;
        };
        if self.target_facts.fact(&fact).is_none() || self.target_facts.recognizes(&fact, &value) {
            return;
        }
        let accepted = self.target_facts.accepted_values(&fact).join(", ");
        self.errors.push(
            Diagnostic::warning(
                "W4436",
                format!(
                    "`target.{fact}` is compared with `{value}`, which is not a value the compiler recognizes for that fact; the comparison is still an ordinary one"
                ),
            )
            .with_primary(span, format!("not a known `target.{fact}` value"))
            .with_note(Diagnostic::note(format!(
                "recognized values for `target.{fact}`: {accepted}"
            ))),
        );
    }
}

/// The value of `target.<fact> <op> <literal>` for the configured target, or `None` when the
/// fact is unknown, the literal has the wrong kind, or the operator is an ordering on a string.
/// Both the checker and the lowering decide a target predicate through this one function.
pub fn eval_target_compare(
    facts: &TargetFacts,
    fact: &str,
    op: BinOp,
    operand: &TargetOperand,
) -> Option<bool> {
    match (facts.fact(fact)?, operand) {
        (FactValue::Text(have), TargetOperand::Str(want)) => match op {
            BinOp::Eq => Some(&have == want),
            BinOp::Ne => Some(&have != want),
            _ => None,
        },
        (FactValue::Int(have), TargetOperand::Int(want)) => match op {
            BinOp::Eq => Some(have == *want),
            BinOp::Ne => Some(have != *want),
            BinOp::Lt => Some(have < *want),
            BinOp::Le => Some(have <= *want),
            BinOp::Gt => Some(have > *want),
            BinOp::Ge => Some(have >= *want),
            _ => None,
        },
        _ => None,
    }
}

impl Checker<'_> {
    /// Validates `target.<fact> <op> <literal>` inside a type predicate (Phase 42 §14 item 2):
    /// an unknown fact is E0304, a string against an integer (or an ordering between strings)
    /// is E4203, and a value the compiler does not recognize for the fact is W4436.
    pub(crate) fn check_target_predicate(
        &mut self,
        fact: &Symbol,
        op: BinOp,
        operand: &TargetOperand,
        span: Span,
    ) {
        let Some(have) = self.target_facts.fact(fact.as_ref()) else {
            self.errors.push(
                Diagnostic::error("E0304", format!("`{fact}` is not a target fact"))
                    .with_primary(span, "unknown member of `target`")
                    .with_note(Diagnostic::note(
                        "the facts are `os`, `arch`, `abi`, `pointer_bits` and `endian` (Phase 33 §13)",
                    )),
            );
            return;
        };
        let mismatch = match (&have, operand) {
            (FactValue::Text(_), TargetOperand::Int(_)) => {
                Some("a string fact is compared with a string literal")
            }
            (FactValue::Int(_), TargetOperand::Str(_)) => {
                Some("`pointer_bits` is compared with an integer literal")
            }
            (FactValue::Text(_), _) if !matches!(op, BinOp::Eq | BinOp::Ne) => {
                Some("a string fact compares with `==` and `!=` only")
            }
            _ => None,
        };
        if let Some(why) = mismatch {
            self.errors.push(
                Diagnostic::error("E4203", "invalid comparison in a type predicate")
                    .with_primary(span, why),
            );
            return;
        }
        let value = match operand {
            TargetOperand::Str(text) => text.clone(),
            TargetOperand::Int(number) => number.to_string(),
        };
        if matches!(op, BinOp::Eq | BinOp::Ne)
            && !self.target_facts.recognizes(fact.as_ref(), &value)
        {
            let accepted = self.target_facts.accepted_values(fact.as_ref()).join(", ");
            self.errors.push(
                Diagnostic::warning(
                    "W4436",
                    format!(
                        "`target.{fact}` is compared with `{value}`, which is not a value the compiler recognizes for that fact; the comparison is still an ordinary one"
                    ),
                )
                .with_primary(span, format!("not a known `target.{fact}` value"))
                .with_note(Diagnostic::note(format!(
                    "recognized values for `target.{fact}`: {accepted}"
                ))),
            );
        }
    }
}
