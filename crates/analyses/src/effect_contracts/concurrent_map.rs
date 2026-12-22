//! A ConcurrentMap call uses the library allocator and a fresh DefaultHasher.
//! Keep all user code in the effect graph, including implicit entry destruction.
//! If a hook or a layout cannot be resolved, use ordinary call inference.
use super::local;
use crate::mir_effects::Contracts;
use mir::{BodyKey, Mir, MirBody, Rvalue, Stmt};
use std::collections::{HashMap, HashSet};
use ty::{CheckResult, TyId, TyKind};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Hooks {
    pub has_callback: bool,
    pub hash: Option<BodyKey>,
    pub callees: Vec<BodyKey>,
}

pub(crate) type HasherCalls = HashMap<(u32, u32), BodyKey>;

fn method<'a>(
    mir: &'a Mir,
    checked: &CheckResult,
    owner: resolve::DefId,
    recv: TyId,
    name: &symbol::Symbol,
) -> Option<&'a MirBody> {
    let def = ty::tables::find_concrete_method(checked, owner, name)?;
    let mut bodies = mir.bodies.iter().filter(|body| {
        body.owner == def
            && body.closure.is_none()
            && body.async_task.is_none()
            && body.arg_count > 0
            && checked.cx.resolve(body.locals[0].ty) == recv
    });
    let body = bodies.next()?;
    bodies.next().is_none().then_some(body)
}

// Only dispatch directly through the original write parameter. If it is
// reassigned, aliased or passed elsewhere, retain the full interface ceiling.
fn hasher_calls(mir: &Mir, checked: &CheckResult, hash: &MirBody) -> Option<HasherCalls> {
    let tables = &checked.tables;
    let (iface, default) = tables.map_hasher?;
    let hasher = checked.cx.resolve(hash.locals.get(1)?.ty);
    if !matches!(checked.cx.kind(hasher), TyKind::Interface(id, _) if *id == iface) {
        return None;
    }
    let mut calls = HashMap::new();
    for (block, bb) in hash.blocks.iter().enumerate() {
        for (statement, stmt) in bb.stmts.iter().enumerate() {
            match stmt {
                Stmt::Assign(1, _) => return None,
                Stmt::Assign(
                    _,
                    Rvalue::InterfaceCall {
                        recv, slot, args, ..
                    },
                ) if local(recv) == Some(1) && !args.iter().any(|op| local(op) == Some(1)) => {
                    let name = tables
                        .interface_method_order
                        .get(&iface)?
                        .get(*slot as usize)?;
                    let target = method(
                        mir,
                        checked,
                        default,
                        *tables.struct_tys.get(&default)?,
                        name,
                    )?;
                    calls.insert((block as u32, statement as u32), target.key.clone());
                }
                _ if mir::stmt_operands(stmt)
                    .iter()
                    .any(|op| local(op) == Some(1)) =>
                {
                    return None
                }
                _ => {}
            }
        }
    }
    Some(calls)
}

// Do not shortcut task transport, dynamic dispatch or unknown layouts.
// Visit concrete fields once, even for repeatedly nested generic aggregates.
fn data_hooks(mir: &Mir, checked: &CheckResult, roots: &[TyId], hooks: &mut Hooks) -> Option<()> {
    let tables = &checked.tables;
    let mut pending = roots.to_vec();
    let mut seen = HashSet::new();
    while let Some(ty) = pending.pop() {
        let ty = checked.cx.resolve(ty);
        if !seen.insert(ty) {
            continue;
        }
        if ty::task_output(&checked.cx, tables, ty).is_some() {
            return None;
        }
        match checked.cx.kind(ty) {
            TyKind::Int(_)
            | TyKind::Uint(_)
            | TyKind::Bool
            | TyKind::Char
            | TyKind::Float(_)
            | TyKind::Unit => {}
            TyKind::Struct(def, _) => {
                if tables.struct_opaque.contains(def) || !tables.struct_fields.contains_key(def) {
                    return None;
                }
                if let Some(drop) = tables.destructors.get(def) {
                    let name = mir.destructor_glue.get(&ty)?;
                    let glue = mir
                        .bodies
                        .iter()
                        .find(|b| b.name == *name && b.owner == *drop)?;
                    hooks.callees.push(glue.key.clone());
                }
                pending.extend(ty::type_fields(checked, ty).into_iter().map(|(_, t)| t));
            }
            TyKind::Enum(def, args) => {
                if !tables.enum_variants.contains_key(def) || tables.destructors.contains_key(def) {
                    return None;
                }
                pending.extend(
                    ty::enum_payload_tys(tables, &checked.cx, *def, args)
                        .into_iter()
                        .flatten(),
                );
            }
            TyKind::Tuple(ts) => pending.extend(ts),
            TyKind::Array(t, _) | TyKind::Optional(t) => pending.push(*t),
            TyKind::Result(a, b) => pending.extend([*a, *b]),
            _ => return None,
        }
    }
    Some(())
}

pub(super) fn resolve(
    mir: &Mir,
    checked: &CheckResult,
    recv: TyId,
    contracts: &mut Contracts,
) -> Option<Hooks> {
    let cx = &checked.cx;
    let TyKind::Struct(_, params) = cx.kind(recv) else {
        return None;
    };
    let [key, _] = params.types() else {
        return None;
    };
    let mut hooks = Hooks::default();
    data_hooks(mir, checked, params.types(), &mut hooks)?;
    let key = cx.resolve(*key);
    match cx.kind(key) {
        TyKind::Int(_) | TyKind::Uint(_) | TyKind::Bool | TyKind::Char | TyKind::Float(_) => {}
        TyKind::Struct(def, _) | TyKind::Enum(def, _) => {
            let equals = method(mir, checked, *def, key, &symbol::sym("equals"))?;
            let hash = method(mir, checked, *def, key, &symbol::sym("hash"))?;
            hooks.callees.push(equals.key.clone());
            if let Some(calls) = hasher_calls(mir, checked, hash) {
                contracts.map_hasher_calls.insert(hash.key.clone(), calls);
                hooks.hash = Some(hash.key.clone());
            } else {
                hooks.callees.push(hash.key.clone());
            }
        }
        _ => return None,
    }
    Some(hooks)
}
