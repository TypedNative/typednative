//! The static `if` (Phase 03 §5.12, rev 34).
//!
//! An `if` whose condition is a compile-time constant is **static**: the checker still types
//! both arms (items 2 and 4, first half), and records the folded value so the lowering emits
//! only the selected arm (item 3). The condition is built from literals, `const` values and
//! the target facts of Phase 33 §13, the structural properties of a concrete type (`Point.Size`) and the operators `==`, `!=`, `<`, `<=`, `>`, `>=`, `&&`, `||` and `!`; anything else is an
//! ordinary run-time `if` and nothing is recorded. The shape is checked syntactically before
//! the constant evaluator runs, so a run-time condition never reaches it and reports nothing.

use std::collections::HashMap;

use ast::{BinOp, Expr, ExprKind, Literal, UnOp};
use resolve::DefKind;

use super::*;

impl Checker<'_> {
    /// Records the value of a static `if` condition, keyed by the condition's node. Does
    /// nothing for a condition that is not static.
    pub(crate) fn note_static_if(&mut self, cond: &Expr) {
        if !self.is_static_condition(cond) {
            return;
        }
        // The evaluator reports a range error for an operation it cannot fold (an overflow, a
        // division by zero): that belongs to a `const` initializer. A condition that does not fold
        // is an ordinary run-time `if` (Phase 03 §5.12 item 1), so what the attempt reported is
        // dropped with it.
        let reported = self.errors.len();
        let range_errors = self.const_range_errors;
        match self.eval_const_expr(cond, &HashMap::new(), None) {
            Some((_, ConstVal::Bool(value))) => {
                self.static_ifs.insert(cond.id, value);
            }
            _ => {
                self.errors.truncate(reported);
                self.const_range_errors = range_errors;
            }
        }
    }

    /// Whether `e` has the shape of a static condition: literals, `const` paths, target facts,
    /// type properties and the comparison, logic, negation and integer operators over them.
    fn is_static_condition(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Literal(Literal::Int { .. } | Literal::Bool(_) | Literal::Str(_)) => true,
            ExprKind::Literal(_) => false,
            ExprKind::Field { base, name, .. } => {
                self.target_fact_value(base, name).is_some() || self.is_type_property_shape(e)
            }
            ExprKind::Path(_) => self
                .res
                .def_of(e.id)
                .is_some_and(|def| matches!(self.defs.get(def).kind, DefKind::Const)),
            ExprKind::Unary {
                op: UnOp::Not,
                operand,
            } => self.is_static_condition(operand),
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } => self.is_static_condition(operand),
            ExprKind::Binary { op, lhs, rhs } => {
                matches!(
                    op,
                    BinOp::Eq
                        | BinOp::Ne
                        | BinOp::Lt
                        | BinOp::Le
                        | BinOp::Gt
                        | BinOp::Ge
                        | BinOp::And
                        | BinOp::Or
                        | BinOp::Add
                        | BinOp::Sub
                        | BinOp::Mul
                        | BinOp::Div
                        | BinOp::Rem
                        | BinOp::BitAnd
                        | BinOp::BitOr
                        | BinOp::BitXor
                        | BinOp::Shl
                        | BinOp::Shr
                ) && self.is_static_condition(lhs)
                    && self.is_static_condition(rhs)
            }
            _ => false,
        }
    }
}
