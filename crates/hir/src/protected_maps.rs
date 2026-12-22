//! A local proof for a synchronized default-allocator Map. Neither raw Map
//! storage nor an arbitrary Shared<T> acquires a new type-level property.
//! Resolve uses by DefId (including captures), not by identifier spelling.

use ast::{Expr, ExprKind, NodeId};
use resolve::{DefId, DefTable, Resolution};
use std::collections::{HashMap, HashSet};
use ty::{CheckResult, TyKind};

#[derive(Default)]
pub(super) struct ProtectedMaps {
    defaults: HashSet<DefId>,
    candidates: HashMap<DefId, Option<DefId>>,
    callbacks: HashMap<DefId, DefId>,
    payloads: Vec<(DefId, DefId, Option<DefId>)>,
    permitted: HashSet<NodeId>,
}

fn owner(e: &Expr) -> &Expr {
    if let ExprKind::Move(inner) = &e.kind {
        inner
    } else {
        e
    }
}

fn method<'a>(e: &Expr, check: &CheckResult, defs: &'a DefTable, module: &str) -> Option<&'a str> {
    let def = *check.method_calls.get(&e.id)?;
    defs.module_path(def)?
        .ends_with(module)
        .then(|| defs.get(def).name.as_ref())
}

impl ProtectedMaps {
    fn default_map(e: &Expr, check: &CheckResult, defs: &DefTable) -> bool {
        matches!(
            method(e, check, defs, "::alloc::collections"),
            Some("new" | "with_capacity")
        )
    }

    pub(super) fn binding(
        &mut self,
        node: NodeId,
        init: &Expr,
        check: &CheckResult,
        defs: &DefTable,
        res: &Resolution,
    ) {
        let Some(id) = res.def_of(node) else { return };
        let init = owner(init);
        if let ExprKind::Closure { params, .. } = &init.kind {
            if let [param] = params.as_slice() {
                if let Some(def) = res.def_of(param.id) {
                    self.callbacks.insert(id, def);
                    self.permitted.insert(node);
                    self.permitted.insert(param.id);
                }
            }
            return;
        }
        if Self::default_map(init, check, defs) {
            self.defaults.insert(id);
            self.permitted.insert(node);
            return;
        }
        if method(init, check, defs, "::std::sync") != Some("new") {
            return;
        }
        let ExprKind::Call { args, .. } = &init.kind else {
            return;
        };
        let [arg] = args.as_slice() else { return };
        let Some(ty) = check.types.get(&node) else {
            return;
        };
        let TyKind::Struct(shared, params) = check.cx.kind(check.cx.resolve(*ty)) else {
            return;
        };
        if Some(*shared) != res.shared_type {
            return;
        }
        let Some(&value) = params.types().first() else {
            return;
        };
        let TyKind::Struct(map, kv) = check.cx.kind(check.cx.resolve(value)) else {
            return;
        };
        if defs.get(*map).name.as_ref() != "Map"
            || !defs
                .module_path(*map)
                .is_some_and(|p| p.ends_with("::alloc::collections"))
        {
            return;
        }
        // Keys and values cross the worker boundary and RwLock permits
        // simultaneous readers. No such assumption is made for custom allocators.
        if !kv.types().iter().all(|&ty| {
            let p = ty::derive_thread_properties_of(
                &check.cx,
                &check.tables,
                &check.struct_instances,
                ty,
            );
            p.shareable && p.transferable
        }) {
            return;
        }
        let input = owner(arg);
        let source = if Self::default_map(input, check, defs) {
            None
        } else {
            let Some(local) = res.def_of(input.id) else {
                return;
            };
            if !matches!(input.kind, ExprKind::Path(_)) || !self.defaults.contains(&local) {
                return;
            }
            self.permitted.insert(input.id);
            Some(local)
        };
        self.permitted.insert(node);
        self.candidates.insert(id, source);
    }

    // Map operations preserve its allocator. A whole-map store, a call to
    // unknown code or an unprotected field projection invalidates the proof.
    pub(super) fn map_call(&mut self, base: &Expr, method: DefId, defs: &DefTable) {
        if matches!(base.kind, ExprKind::Path(_))
            && defs
                .module_path(method)
                .is_some_and(|p| p.ends_with("::alloc::collections"))
            && matches!(
                defs.get(method).name.as_ref(),
                "insert"
                    | "remove"
                    | "clear"
                    | "get"
                    | "contains_key"
                    | "len"
                    | "capacity"
                    | "is_empty"
                    | "iter"
                    | "keys"
                    | "values"
            )
        {
            self.permitted.insert(base.id);
        }
    }

    pub(super) fn section(&mut self, base: &Expr, callback: &Expr, res: &Resolution) {
        let Some(local) = res.def_of(base.id) else {
            return;
        };
        if !self.candidates.contains_key(&local) || !matches!(base.kind, ExprKind::Path(_)) {
            return;
        }
        let (payload, binding) = match &callback.kind {
            ExprKind::Closure { params, .. } => {
                let [param] = params.as_slice() else { return };
                let Some(def) = res.def_of(param.id) else {
                    return;
                };
                self.permitted.insert(param.id);
                (def, None)
            }
            ExprKind::Path(_) => {
                let Some(id) = res.def_of(callback.id) else {
                    return;
                };
                let Some(&def) = self.callbacks.get(&id) else {
                    return;
                };
                self.permitted.insert(callback.id);
                (def, Some(id))
            }
            _ => return,
        };
        self.permitted.insert(base.id);
        self.payloads.push((local, payload, binding));
    }

    pub(super) fn finish(self, res: &Resolution) -> HashSet<DefId> {
        if self.candidates.is_empty() {
            return HashSet::new();
        }
        // Every reference must be accounted for, even inside a nested closure.
        let tracked: HashSet<_> = self
            .candidates
            .keys()
            .chain(self.defaults.iter())
            .chain(self.callbacks.keys())
            .chain(self.payloads.iter().map(|(_, p, _)| p))
            .copied()
            .collect();
        let mut invalid: HashSet<_> = res
            .node_def
            .iter()
            .filter_map(|(node, def)| {
                (tracked.contains(def) && !self.permitted.contains(node)).then_some(*def)
            })
            .collect();
        for (shared, payload, binding) in self.payloads {
            if invalid.contains(&payload) || binding.is_some_and(|b| invalid.contains(&b)) {
                invalid.insert(shared);
            }
        }
        self.candidates
            .into_iter()
            .filter_map(|(def, source)| {
                (!invalid.contains(&def) && !source.is_some_and(|s| invalid.contains(&s)))
                    .then_some(def)
            })
            .collect()
    }
}
