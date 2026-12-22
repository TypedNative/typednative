//! Source-level allowlist, checked before any body can be skipped by incremental
//! checking. This makes no timing claim about the optimizer, CPU or caller.
use super::*;

fn reject(span: Span, reason: &str) -> Diagnostic {
    Diagnostic::error("E3213", "unsupported code in `@constant_time` function")
        .with_primary(span, reason.to_owned())
}

// Check both operands even when a constant would make one unreachable.
// A work list also handles long left-associated expressions without recursion.
fn check_value(expr: &Expr, res: &Resolution, allowed: &HashSet<DefId>) -> Result<(), Diagnostic> {
    let mut pending = vec![expr];
    while let Some(value) = pending.pop() {
        match &value.kind {
            ExprKind::Path(_) => {
                if !res.def_of(value.id).is_some_and(|id| allowed.contains(&id)) {
                    return Err(reject(
                        value.span,
                        "use only parameters and preceding local bindings",
                    ));
                }
            }
            ExprKind::Literal(Literal::Int { .. } | Literal::Bool(_)) => {}
            ExprKind::Unary {
                op: UnOp::Not | UnOp::BitNot,
                operand,
            } => pending.push(operand),
            ExprKind::Binary {
                op: BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor,
                lhs,
                rhs,
            } => {
                pending.push(rhs);
                pending.push(lhs);
            }
            _ => {
                return Err(reject(
                    value.span,
                    "only integer and boolean literals, local names, &, |, ^, ~ and ! are allowed",
                ))
            }
        }
    }
    Ok(())
}

impl Checker<'_> {
    pub(super) fn check_constant_time(&mut self, item: &Item) {
        let decl = match item {
            Item::Export(e) => return self.check_constant_time(&e.item),
            Item::Internal(i) => return self.check_constant_time(&i.item),
            Item::Fn(decl) => decl,
            _ => return,
        };
        if !decl
            .attributes
            .iter()
            .any(|a| a.path.as_ref() == "constant_time")
        {
            return;
        }
        if let Err(error) = self.constant_time_body(decl) {
            self.errors.push(error);
        }
    }

    fn constant_time_body(&self, decl: &FnDecl) -> Result<(), Diagnostic> {
        if !decl.has_body
            || decl.extern_abi.is_some()
            || decl.is_meta
            || decl.is_async
            || decl.is_trusted
            || !decl.generics.is_empty()
            || decl.where_clause.is_some()
            || !decl.contract.is_empty()
            || decl.ret_access.is_some()
        {
            return Err(reject(
                decl.name_span,
                "expected a plain non-generic function with a body",
            ));
        }
        let sig = self
            .res
            .def_of(decl.id)
            .and_then(|id| self.tables.fn_sigs.get(&id))
            .ok_or_else(|| reject(decl.name_span, "missing resolved signature"))?;
        let scalar = |ty| {
            matches!(
                self.cx.kind(self.cx.resolve(ty)),
                TyKind::Bool
                    | TyKind::Int(IntTy::I8 | IntTy::I16 | IntTy::I32 | IntTy::I64)
                    | TyKind::Uint(UintTy::U8 | UintTy::U16 | UintTy::U32 | UintTy::U64)
            )
        };
        if sig.params.len() != decl.params.len() || !scalar(sig.ret) {
            return Err(reject(
                decl.name_span,
                "expected a fixed-width integer or bool result",
            ));
        }
        let mut allowed = HashSet::new();
        for (param, &ty) in decl.params.iter().zip(&sig.params) {
            if !scalar(ty)
                || param.access.is_some()
                || param.storage.is_some()
                || !param.path.is_empty()
            {
                return Err(reject(
                    param.span,
                    "expected a by-value fixed-width integer or bool parameter",
                ));
            }
            allowed.insert(
                self.res
                    .def_of(param.id)
                    .ok_or_else(|| reject(param.span, "unresolved parameter"))?,
            );
        }
        for (i, stmt) in decl.body.stmts.iter().enumerate() {
            match &stmt.kind {
                StmtKind::Let {
                    init: Some(value),
                    attributes,
                    storage: None,
                    access: None,
                    ty: None,
                    pat: None,
                    parallel: None,
                    is_const: false,
                    ..
                } if attributes.is_empty() => {
                    check_value(value, self.res, &allowed)?;
                    allowed.insert(
                        self.res
                            .def_of(stmt.id)
                            .ok_or_else(|| reject(stmt.span, "unresolved local"))?,
                    );
                }
                StmtKind::Return(Some(value)) if i + 1 == decl.body.stmts.len() => {
                    return check_value(value, self.res, &allowed);
                }
                _ => {
                    return Err(reject(
                        stmt.span,
                        "expected a simple inferred let or a single final return",
                    ))
                }
            }
        }
        Err(reject(decl.body.span, "missing final return value"))
    }
}
