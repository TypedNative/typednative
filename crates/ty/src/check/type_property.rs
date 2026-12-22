//! The properties of a concrete type as compile-time constants (Phase 42 §3, Phase 03 §5.12).
//!
//! `Point.Size`, `i32.Align`, `Box<i32>.Movable` and the other structural properties are
//! compiler-known values. For a **concrete** type the checker folds them with the same
//! evaluator the backends use (`meta::evaluate_meta_field`), so a `const` initializer and the
//! condition of a static `if` read the value the program would compute at run time. A type
//! that still names a type parameter is not concrete and is left unfolded.

use ast::{Expr, ExprKind};

use super::*;
use crate::meta::{evaluate_meta_field, property_field_of, MetaValue};

impl Checker<'_> {
    /// Whether `e` has the shape `<type>.<property>`: a named type (or a written type) and one
    /// of the structural properties. Free of side effects, so the static `if` can gate on it
    /// before it folds anything.
    pub(crate) fn is_type_property_shape(&self, e: &Expr) -> bool {
        let ExprKind::Field { base, name, .. } = &e.kind else {
            return false;
        };
        if property_field_of(name.as_ref()).is_none() {
            return false;
        }
        match &base.kind {
            ExprKind::TypeRef(_) => true,
            ExprKind::Path(_) => self.res.def_of(base.id).is_some_and(|def| {
                matches!(
                    self.defs.get(def).kind,
                    DefKind::Struct
                        | DefKind::Enum
                        | DefKind::Class
                        | DefKind::Distinct
                        | DefKind::BuiltinType
                )
            }),
            _ => false,
        }
    }

    /// The compile-time value of `<type>.<property>` for a concrete type, with its type;
    /// `None` when the shape does not match or the type is not concrete.
    pub(crate) fn type_property_const(&mut self, e: &Expr) -> Option<(TyId, ConstVal)> {
        if !self.is_type_property_shape(e) {
            return None;
        }
        let ExprKind::Field { base, name, .. } = &e.kind else {
            return None;
        };
        let field = property_field_of(name.as_ref())?;
        let of = self.type_receiver_ty(base)?;
        let of = self.cx.resolve(of);
        if !crate::layout::is_concrete(&self.cx, of) {
            return None;
        }
        let (cx, tables, defs) = (&self.cx, &self.tables, self.defs);
        let layout = |ty: TyId| {
            let (size, align) = size_align(tables, cx, ty);
            (size, align)
        };
        let value = evaluate_meta_field(
            cx,
            tables,
            defs,
            &self.struct_instances,
            &layout,
            of,
            field,
            0,
            0,
            "",
        );
        Some(match value {
            MetaValue::Int(number) => (self.cx.usize_id(), ConstVal::Int(number)),
            MetaValue::Bool(flag) => (self.cx.bool(), ConstVal::Bool(flag)),
            MetaValue::Str(text) => (self.cx.str_id(), ConstVal::Str(text)),
        })
    }
}
