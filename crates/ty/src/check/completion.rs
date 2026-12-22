//! Receiver-only editor queries reuse call-site matching without checking a body.
use super::*;

/// Applicable method signatures with receiver substitutions applied. Method
/// generics remain declared parameters until call arguments are available.
/// All inference and predicate evaluation happens on a private checker.
pub fn completion_methods(
    result: &CheckResult,
    defs: &DefTable,
    res: &Resolution,
    receiver: TyId,
    receiver_expr: Option<&Expr>,
    native_simd_lanes: i64,
    methods: &[DefId],
) -> (TyCtx, HashMap<DefId, FnSig>) {
    let mut checker = Checker::new(defs, res, false, native_simd_lanes, None);
    checker.cx = result.cx.clone();
    checker.tables = result.tables.clone();
    checker.struct_instances = result.struct_instances.clone();
    checker.target_facts = result.target_facts.clone();
    let mut signatures = HashMap::new();
    for &method in methods {
        let saved = checker.cx.clone();
        if let Some(signature) = checker.completion_signature(receiver, receiver_expr, method) {
            signatures.insert(method, signature);
        } else {
            checker.cx = saved;
            // A rejected probe may have recorded derived types while evaluating
            // its predicates; restore their tables with the type context.
            checker.tables = result.tables.clone();
            checker.struct_instances = result.struct_instances.clone();
        }
    }
    (checker.cx, signatures)
}

impl Checker<'_> {
    fn completion_signature(
        &mut self,
        receiver: TyId,
        receiver_expr: Option<&Expr>,
        method: DefId,
    ) -> Option<FnSig> {
        if !self.tables.static_methods.contains(&method) {
            if let Some(base) = receiver_expr {
                let demand = self
                    .tables
                    .method_recv_access
                    .get(&method)
                    .copied()
                    .flatten();
                if access_rank(demand) > access_rank(self.call_site_access(base)) {
                    return None;
                }
            }
        }
        let mut signature = self.tables.fn_sigs.get(&method)?.clone();
        let (mut map, mut const_map) = if let Some(extension) = self
            .tables
            .method_extension
            .get(&method)
            .and_then(|def| self.tables.extensions.get(def))
            .cloned()
        {
            // Type-receiver calls still reject const-generic extension blocks
            // in check_static_extension_call (E3506); do not advertise them.
            if self.tables.static_methods.contains(&method)
                && extension
                    .generics
                    .iter()
                    .any(|param| self.tables.const_param_defs.contains(param))
            {
                return None;
            }
            let (map, const_map) = self.match_extension_receiver(&extension, receiver)?;
            if !self.extension_predicates_hold(&extension, &map, &const_map) {
                return None;
            }
            (map, const_map)
        } else {
            let map = match self.cx.kind(self.cx.resolve(receiver)).clone() {
                TyKind::Interface(iface, args) => self.interface_param_closure(iface, &args.types),
                TyKind::Param(param) => {
                    let mut map = HashMap::new();
                    for iface in self
                        .tables
                        .param_bounds
                        .get(&param)
                        .cloned()
                        .unwrap_or_default()
                    {
                        let args = self
                            .tables
                            .param_bound_args
                            .get(&(param, iface))
                            .cloned()
                            .unwrap_or_default();
                        map.extend(self.interface_param_closure(iface, &args));
                    }
                    map
                }
                _ => self.decl_param_map(receiver),
            };
            (map, self.decl_const_map(receiver))
        };
        if let Some(param) = self.res.method_self.get(&method) {
            map.insert(*param, receiver);
        }
        // Inherited bodies use the base declaration's parameters. Reuse the
        // same ancestry substitution as class conversion and dispatch.
        let view = self.method_receiver_view(receiver, method);
        map.extend(self.decl_param_map(view));
        const_map.extend(self.decl_const_map(view));
        // Default bodies are typed in the interface's parameters, including
        // those of its super-interfaces, rather than the concrete implementer.
        let nominal = match self.cx.kind(self.cx.resolve(receiver)) {
            TyKind::Struct(def, _) | TyKind::Class(def, _) => Some(*def),
            _ => None,
        };
        if let Some(def) = nominal {
            for (iface, _) in self.tables.impls.get(&def).cloned().unwrap_or_default() {
                if let Some(args) = self.implemented_iface_args(receiver, iface) {
                    map.extend(self.interface_param_closure(iface, &args));
                }
            }
        }
        if let Some(clause) = self.tables.where_clauses.get(&method).cloned() {
            if self.eval_predicate(&clause, &map, &const_map) == Some(false) {
                return None;
            }
        }
        signature.params = signature
            .params
            .iter()
            .map(|ty| self.substitute_const(*ty, &map, &const_map))
            .collect();
        signature.ret = self.substitute_const(signature.ret, &map, &const_map);
        Some(signature)
    }
}
