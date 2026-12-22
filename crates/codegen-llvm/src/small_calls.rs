//! Phase29 §5.6a: bounded linkage decisions over this final immutable module.
use super::*;

fn scalar(cx: &ty::TyCtx, ty: TyId) -> bool {
    matches!(
        cx.kind(cx.resolve(ty)),
        TyKind::Int(_) | TyKind::Uint(_) | TyKind::Float(_) | TyKind::Bool
    )
}

fn eligible(body: &MirBody, inputs: &BackendInputs<'_>) -> bool {
    let Some(def) = inputs.defs.try_get(body.owner) else {
        return false;
    };
    def.kind == resolve::DefKind::Fn
        && def.name.as_ref() != "main"
        && !inputs.source_map.file(def.span.src).name().starts_with('<')
        && !inputs.tables.extern_fns.contains_key(&body.owner)
        && inputs
            .tables
            .fn_sigs
            .get(&body.owner)
            .is_some_and(|s| s.abi == ty::FunctionAbi::Internal)
        && !matches!(
            inputs.tables.fn_ret_access.get(&body.owner),
            Some(ast::Access::Read | ast::Access::Write)
        )
        && !body.has_env
        && body.closure.is_none()
        && body.access.is_empty()
        && body.locals.len() <= 32
        && body.blocks.len() <= 4
        && scalar(inputs.cx, body.ret)
        && body.locals.iter().all(|l| {
            scalar(inputs.cx, l.ty)
                && l.storage.is_none()
                && l.parallel.is_none()
                && l.access != hir::HirAccess::Write
        })
        && super::body::body_cfg_acyclic(body)
        && body
            .blocks
            .iter()
            .flat_map(|b| &b.stmts)
            .filter(|s| matches!(s, Stmt::Assign(..)))
            .count()
            <= 16
        && body.blocks.iter().flat_map(|b| &b.stmts).all(|s| {
            matches!(
                s,
                Stmt::Assign(_, Rvalue::Use(_) | Rvalue::Binary(..) | Rvalue::Unary(..))
                    | Stmt::Loc(..)
                    | Stmt::Nop
                    | Stmt::ScopeEnd(_)
                    | Stmt::ResolveStorage(_, mir::StorageKind::StackLocal)
            )
        })
}

#[derive(Default, Debug, PartialEq, Eq)]
struct Uses {
    definitions: usize,
    calls: usize,
    other: usize,
}

/// Inspect every occurrence, including tables, glue, metadata and strings.
/// Spurious occurrences conservatively reject. Only unquoted identifiers qualify.
fn uses(ir: &str, names: &std::collections::HashSet<&str>) -> HashMap<String, Uses> {
    // Quoted identifiers can encode the same symbol with hexadecimal escapes.
    // Reject the entire module rather than adding a second LLVM name decoder.
    if ir.contains("@\"") {
        return names
            .iter()
            .map(|n| {
                (
                    n.to_string(),
                    Uses {
                        other: 1,
                        ..Uses::default()
                    },
                )
            })
            .collect();
    }
    let mut found: HashMap<String, Uses> = HashMap::new();
    for line in ir.lines() {
        for (at, _) in line.match_indices('@') {
            let rest = &line[at + 1..];
            let len = rest
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || b"_.$-".contains(b))
                .count();
            let name = &rest[..len];
            if !names.contains(name) {
                continue;
            }
            let entry = found.entry(name.to_string()).or_default();
            let prefix = &line[..at];
            let first_symbol = !prefix.contains('@');
            let invocation = rest[len..].starts_with('(');
            let t = line.trim_start();
            let call = t.strip_prefix("call ").or_else(|| {
                t.strip_prefix('%')
                    .and_then(|s| s.split_once(" = call ").map(|(_, c)| c))
            });
            let direct = call.is_some_and(|c| {
                c.find('@')
                    .is_some_and(|a| c.find('(').is_some_and(|p| a < p))
            });
            if first_symbol && invocation && line.starts_with("define dso_local ") {
                entry.definitions += 1;
            } else if first_symbol && invocation && direct {
                entry.calls += 1;
            } else {
                entry.other += 1;
            }
        }
    }
    found
}

pub(super) fn apply(ir: &mut String, mir: &Mir, inputs: &BackendInputs<'_>) {
    if !inputs.optimized || inputs.readable_symbols || inputs.shared || ir.len() > 2 * 1024 * 1024 {
        return;
    }
    // Reject ambiguous physical identities before selecting in deterministic MIR order.
    let mut identities = HashMap::new();
    for b in &mir.bodies {
        *identities.entry(b.name.as_str()).or_insert(0usize) += 1;
    }
    let candidates: Vec<_> = mir
        .bodies
        .iter()
        .filter(|b| identities.get(b.name.as_str()) == Some(&1) && eligible(b, inputs))
        .take(64)
        .collect();
    if candidates.is_empty() {
        return;
    }
    let by_name: HashMap<_, _> = candidates.iter().map(|b| (b.name.as_str(), *b)).collect();
    let mut calls = HashMap::<&str, usize>::new();
    for caller in &mir.bodies {
        for stmt in caller.blocks.iter().flat_map(|b| &b.stmts) {
            let Stmt::Assign(
                _,
                Rvalue::Call {
                    def,
                    name,
                    args,
                    ty,
                    ..
                },
            ) = stmt
            else {
                continue;
            };
            let Some(callee) = by_name.get(name.as_str()) else {
                continue;
            };
            let typed = callee.owner == *def
                && callee.arg_count == args.len()
                && inputs.cx.resolve(callee.ret) == inputs.cx.resolve(*ty)
                && args.iter().zip(&callee.locals).all(|(a, param)| {
                    let ty = match a {
                        Operand::Const(_, t) => Some(*t),
                        Operand::Copy(l) | Operand::Move(l) => {
                            caller.locals.get(*l as usize).map(|l| l.ty)
                        }
                    };
                    ty.is_some_and(|t| inputs.cx.resolve(t) == inputs.cx.resolve(param.ty))
                });
            *calls.entry(name.as_str()).or_default() += if typed { 1 } else { 2 };
        }
    }
    let names = by_name.keys().copied().collect();
    let references = uses(ir, &names);
    let selected: std::collections::HashSet<_> = candidates
        .iter()
        .filter(|b| {
            calls.get(b.name.as_str()) == Some(&1)
                && references.get(&b.name).is_some_and(|u| {
                    *u == Uses {
                        definitions: 1,
                        calls: 1,
                        other: 0,
                    }
                })
        })
        .map(|b| b.name.as_str())
        .collect();
    if selected.is_empty() {
        return;
    }
    let mut out = String::with_capacity(ir.len());
    for line in ir.split_inclusive('\n') {
        if let Some(rest) = line.strip_prefix("define dso_local ") {
            let name = rest
                .split_once('@')
                .and_then(|(_, s)| s.split_once('('))
                .map(|(s, _)| s);
            if name.is_some_and(|s| selected.contains(s)) {
                out.push_str("define internal ");
                out.push_str(rest);
                continue;
            }
        }
        out.push_str(line);
    }
    *ir = out;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn complete_symbol_audit_rejects_prefixes_pointers_aliases_and_extra_references() {
        let names = ["tn_f1", "tn_f10"].into_iter().collect();
        let base = "define dso_local i64 @tn_f1(i64 %x) {\n}\n  %x = call i64 @tn_f1(i64 3)\n";
        let expected = Uses {
            definitions: 1,
            calls: 1,
            other: 0,
        };
        assert_eq!(uses(base, &names)["tn_f1"], expected);
        for extra in [
            "@t = constant ptr @tn_f1\n",
            "  call void @consume(ptr @tn_f1)\n",
            "  call void %fp(ptr @tn_f1)\n",
            "  store ptr @tn_f1, ptr %slot\n",
            "!1 = !{!\"@tn_f1\"}\n",
            "@t = constant ptr @\"tn_f1\"\n",
            "@t = constant ptr @\"\\74n_f1\"\n",
            "@x = alias i64 (i64), ptr @tn_f1\n",
        ] {
            assert!(
                uses(&(base.to_string() + extra), &names)["tn_f1"].other > 0,
                "{extra}"
            );
        }
        assert_eq!(
            uses(
                &(base.to_string() + "  %v = call i64 @tn_f10(i64 4)\n"),
                &names
            )["tn_f1"],
            expected
        );
    }
}
