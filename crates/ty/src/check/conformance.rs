//! Interface conformance checking.
//!
//! Extracted verbatim from `check/mod.rs` (CR-ty-14); the methods are one
//! coherent group and stay inherent methods on `Checker`.

use super::*;

impl<'a> Checker<'a> {
    /// Ordered method names of an interface (own methods, then super-interfaces).
    pub(crate) fn interface_ordered_methods(&self, iface: DefId) -> Vec<Symbol> {
        let mut out: Vec<Symbol> = Vec::new();
        let mut seen: HashSet<DefId> = HashSet::new();
        let mut stack = vec![iface];
        while let Some(def) = stack.pop() {
            if !seen.insert(def) {
                continue;
            }
            if let Some(info) = self.tables.interfaces.get(&def) {
                for method in &info.methods {
                    if !out.iter().any(|n| n == &method.name) {
                        out.push(method.name.clone());
                    }
                }
                for sup in &info.supers {
                    stack.push(*sup);
                }
            }
        }
        out
    }

    /// Assigns interface dispatch slots and records their ordered method names.
    pub(crate) fn assign_interface_slots(&mut self, _krate: &Crate) {
        let ifaces: Vec<DefId> = self.tables.interfaces.keys().copied().collect();
        for iface in ifaces {
            let names = self.interface_ordered_methods(iface);
            for (index, name) in names.iter().enumerate() {
                self.tables
                    .interface_slots
                    .insert((iface, name.clone()), index as u32);
            }
            self.tables.interface_method_order.insert(iface, names);
        }
    }

    /// Phase 50 I2 Ã‚Â§3.2: the substitution that maps a required interface
    /// method's synthetic `Self` parameter to the implementer's concrete type
    /// for conformance comparison, and an `implements Interface<Args>`
    /// instantiation into the interface's generic parameters. A method with no
    /// synthetic `Self` and a non-generic interface yields an empty map,
    /// leaving the historical structural comparison unchanged.
    pub(crate) fn conformance_self_map(
        &mut self,
        type_def: DefId,
        iface: DefId,
        im: &InterfaceMethod,
    ) -> HashMap<DefId, TyId> {
        let mut map = HashMap::new();
        if let Some(self_param) = self.res.method_self.get(&im.def).copied() {
            let concrete = self.ty_of_def(type_def);
            map.insert(self_param, concrete);
        }
        // Phase 50 I2: substitute `implements Interface<Args>` (for example
        // `Iterator<i32>`) into the interface method signatures.
        if let Some(args) = self.tables.impl_iface_args.get(&(type_def, iface)).cloned() {
            if let Some(generics) = self.tables.interface_generics.get(&iface).cloned() {
                for (generic, arg) in generics.iter().zip(args.iter()) {
                    map.insert(*generic, *arg);
                }
            }
        }
        if let Some(owner) = self.defs.get(im.def).parent {
            let mut seen = HashSet::new();
            if let Some(inherited) =
                self.inherited_interface_map(iface, owner, map.clone(), &mut seen)
            {
                return inherited;
            }
        }
        map
    }

    pub(crate) fn inherited_interface_map(
        &mut self,
        current: DefId,
        target: DefId,
        map: HashMap<DefId, TyId>,
        seen: &mut HashSet<DefId>,
    ) -> Option<HashMap<DefId, TyId>> {
        if current == target {
            return Some(map);
        }
        if !seen.insert(current) {
            return None;
        }
        let supers = self.tables.interfaces.get(&current)?.supers.clone();
        for sup in supers {
            let mut next = map.clone();
            if let (Some(params), Some(args)) = (
                self.tables.interface_generics.get(&sup).cloned(),
                self.tables
                    .interface_super_args
                    .get(&(current, sup))
                    .cloned(),
            ) {
                for (param, arg) in params.iter().zip(args.iter()) {
                    next.insert(*param, self.substitute(*arg, &map));
                }
            }
            if let Some(found) = self.inherited_interface_map(sup, target, next, seen) {
                return Some(found);
            }
        }
        None
    }

    /// True when an implementer's method signature matches an interface
    /// method's signature (Phase 48 I1-C). Non-generic methods keep the
    /// original structural equality; generic methods are matched
    /// alpha-equivalently by a canonical positional rename Ã¢â‚¬â€ both signatures'
    /// i-th generic is mapped to the *same* fresh, unbound placeholder and the
    /// argument/return types are then compared structurally with `==`. The
    /// comparison deliberately does **not** use `cx.unify`: unification would
    /// bind the placeholders together and accept a non-bijective rename such as
    /// interface `pair<A, B>(a: A, b: B): A` vs implementer
    /// `pair<X, Y>(a: X, b: X): X`. The receiver is checked separately for
    /// access.
    pub(crate) fn signatures_compatible(
        &mut self,
        impl_sig: &FnSig,
        iface_sig: &FnSig,
        self_map: &HashMap<DefId, TyId>,
    ) -> bool {
        let impl_args = &impl_sig.params[1.min(impl_sig.params.len())..];
        let iface_args = &iface_sig.params[1.min(iface_sig.params.len())..];
        if impl_sig.generics.is_empty() && iface_sig.generics.is_empty() {
            // Phase 50 I2 Ã‚Â§3.2: substitute the contract's synthetic `Self` with
            // the implementer's concrete type before the structural comparison,
            // so `equals(read self, read other: Self)` matches. When the
            // contract mentions no `Self`, the comparison is unchanged.
            if self_map.is_empty() {
                return impl_args == iface_args && impl_sig.ret == iface_sig.ret;
            }
            let impl_args: Vec<TyId> = impl_args
                .iter()
                .map(|t| self.substitute(*t, self_map))
                .collect();
            let iface_args: Vec<TyId> = iface_args
                .iter()
                .map(|t| self.substitute(*t, self_map))
                .collect();
            let impl_ret = self.substitute(impl_sig.ret, self_map);
            let iface_ret = self.substitute(iface_sig.ret, self_map);
            return impl_args == iface_args && impl_ret == iface_ret;
        }
        if impl_sig.generics.len() != iface_sig.generics.len()
            || impl_args.len() != iface_args.len()
        {
            return false;
        }
        let mut map: HashMap<DefId, TyId> = self_map.clone();
        for (ig, fg) in impl_sig.generics.iter().zip(iface_sig.generics.iter()) {
            let placeholder = self.cx.fresh();
            map.insert(*ig, placeholder);
            map.insert(*fg, placeholder);
        }
        let mut ok = true;
        for (a, b) in impl_args.iter().zip(iface_args.iter()) {
            let at = self.substitute(*a, &map);
            let bt = self.substitute(*b, &map);
            if at != bt {
                ok = false;
            }
        }
        let ar = self.substitute(impl_sig.ret, &map);
        let br = self.substitute(iface_sig.ret, &map);
        ok && ar == br
    }

    /// A derived protected slot cannot hide an unprotected ancestor contract.
    fn check_interface_trust(&mut self, type_def: DefId, iface: DefId, span: Span) {
        let mut pending = vec![iface];
        let mut seen = HashSet::new();
        while let Some(current) = pending.pop() {
            if !seen.insert(current) {
                continue;
            }
            let Some(info) = self.tables.interfaces.get(&current).cloned() else {
                continue;
            };
            pending.extend(info.supers);
            for im in info.methods {
                let name = im.name.clone();
                let implementation = self.tables.methods.get(&(type_def, name.clone())).copied();
                let protected_default = || {
                    for (implemented, _) in self.tables.impls.get(&type_def)? {
                        for inherited in interface_closure(&self.tables, *implemented) {
                            let Some(candidate) = crate::tables::find_interface_default_in(
                                &self.tables,
                                inherited,
                                &name,
                            ) else {
                                continue;
                            };
                            if self.tables.trusted_access_fns.contains(&candidate) {
                                return Some(candidate);
                            }
                        }
                    }
                    None
                };
                let Some(mdef) = implementation.or_else(protected_default) else {
                    continue;
                };
                if self.tables.trusted_access_fns.contains(&mdef)
                    && !self.tables.trusted_access_fns.contains(&im.def)
                {
                    let message = format!(
                        "interface method `{name}` would expose a trusted-access implementation"
                    );
                    self.errors.push(
                        Diagnostic::error("E4009", message)
                            .with_primary(span, "unprotected interface slot")
                            .with_note(
                                Diagnostic::note("the implementation requires trusted access")
                                    .with_primary(self.defs.get(mdef).span, "protected method"),
                            )
                            .with_note(
                                Diagnostic::note("protect the interface slot with @trusted_access")
                                    .with_primary(im.span, "interface slot declared here"),
                            ),
                    );
                }
            }
        }
    }

    /// Checks that every `Type implements I` provides all required methods with
    /// a compatible signature and a receiver access no stronger than the
    /// contract.
    pub(crate) fn check_conformance(&mut self) {
        let impls: Vec<(DefId, Vec<(DefId, Span)>)> = self
            .tables
            .impls
            .iter()
            .map(|(k, v)| (*k, v.clone()))
            .collect();
        let mut effective_by_type = HashMap::new();
        for (type_def, ifaces) in impls {
            // An `extends` path may supply the same interface with a different
            // target argument (for example DerefWrite<A> plus Deref<B>).
            let mut effective: HashMap<DefId, (Vec<TyId>, Span)> = HashMap::new();
            let mut reported = HashSet::new();
            let mut checked_direct = HashSet::new();
            for &(iface, span) in &ifaces {
                if !checked_direct.insert(iface) {
                    continue;
                }
                let mut initial = HashMap::new();
                if let (Some(params), Some(args)) = (
                    self.tables.interface_generics.get(&iface),
                    self.tables.impl_iface_args.get(&(type_def, iface)),
                ) {
                    initial.extend(params.iter().copied().zip(args.iter().copied()));
                }
                let mut stack = vec![(iface, initial, HashSet::new())];
                while let Some((current, map, mut path)) = stack.pop() {
                    if !path.insert(current) {
                        continue;
                    }
                    let Some(args) = self
                        .tables
                        .interface_generics
                        .get(&current)
                        .map(|params| {
                            params
                                .iter()
                                .map(|p| map.get(p).copied())
                                .collect::<Option<Vec<_>>>()
                        })
                        .unwrap_or(Some(Vec::new()))
                    else {
                        continue;
                    };
                    if let Some((first_args, first_span)) = effective.get(&current) {
                        if *first_args != args && reported.insert(current) {
                            self.errors.push(
                                Diagnostic::error("E2403", "conflicting interface targets")
                                    .with_primary(span, "conflicting target here")
                                    .with_note(
                                        Diagnostic::note("first target")
                                            .with_primary(*first_span, "first implemented here"),
                                    ),
                            );
                        }
                    } else {
                        effective.insert(current, (args, span));
                    }
                    if let Some(info) = self.tables.interfaces.get(&current) {
                        let supers = info.supers.clone();
                        for sup in supers {
                            let mut next = map.clone();
                            if let (Some(params), Some(args)) = (
                                self.tables.interface_generics.get(&sup).cloned(),
                                self.tables
                                    .interface_super_args
                                    .get(&(current, sup))
                                    .cloned(),
                            ) {
                                for (param, arg) in params.iter().zip(args.iter()) {
                                    next.insert(*param, self.substitute(*arg, &map));
                                }
                            }
                            stack.push((sup, next, path.clone()));
                        }
                    }
                }
            }
            let mut seen = HashMap::new();
            for (iface, span) in ifaces {
                if let Some(first) = seen.get(&iface).copied() {
                    self.errors.push(
                        Diagnostic::error("E2403", "conflicting implementation of this interface")
                            .with_primary(span, "implemented again here")
                            .with_note(
                                Diagnostic::note("first implementation")
                                    .with_primary(first, "first implemented here"),
                            ),
                    );
                    continue;
                }
                seen.insert(iface, span);
                self.check_interface_trust(type_def, iface, span);
                for (name, im) in self.required_methods(iface) {
                    match self.tables.methods.get(&(type_def, name.clone())).copied() {
                        None => {
                            self.errors.push(
                                Diagnostic::error(
                                    "E2501",
                                    format!("missing required method `{name}` for this interface"),
                                )
                                .with_primary(span, "not implemented"),
                            );
                        }
                        Some(mdef) => {
                            if let Some(mut sig) = self.tables.fn_sigs.get(&mdef).cloned() {
                                // Phase 22 C2: a generic class body's method lists the class's
                                // parameters first; conformance compares only the method's own
                                // generics, as an `implements` method's signature does.
                                let class_params = self
                                    .tables
                                    .struct_generics
                                    .get(&type_def)
                                    .or_else(|| self.tables.enum_generics.get(&type_def))
                                    .cloned()
                                    .unwrap_or_default();
                                sig.generics.retain(|g| !class_params.contains(g));
                                let self_map = self.conformance_self_map(type_def, iface, &im);
                                // Phase 41 rev 13: a slot declared `-> write T` is a place, and
                                // so must its implementation be (the ABI result is a pointer).
                                let place_mismatch =
                                    crate::tables::returns_place(&self.cx, &self.tables, mdef)
                                        != crate::tables::returns_place(
                                            &self.cx,
                                            &self.tables,
                                            im.def,
                                        );
                                if !self.signatures_compatible(&sig, &im.sig, &self_map)
                                    || place_mismatch
                                {
                                    self.errors.push(
                                        Diagnostic::error(
                                            "E2505",
                                            format!(
                                                "method `{name}` does not match the interface signature"
                                            ),
                                        )
                                        // The user's method is the thing to fix; the interface's
                                        // requirement (possibly in the standard library) is the note.
                                        .with_primary(
                                            self.defs.get(mdef).span,
                                            "this signature does not match the interface",
                                        )
                                        .with_note(
                                            Diagnostic::note("the interface requires")
                                                .with_primary(
                                                    im.span,
                                                    "interface requires this signature",
                                                ),
                                        ),
                                    );
                                }
                            }
                            let recv = self.tables.method_recv_access.get(&mdef).copied().flatten();
                            if access_rank(recv) > access_rank(im.recv_access) {
                                self.errors.push(
                                    Diagnostic::error(
                                        "E2502",
                                        format!(
                                            "method `{name}` requires a stronger receiver access \
                                             than the interface allows"
                                        ),
                                    )
                                    .with_primary(im.span, "contract declared here"),
                                );
                            }
                        }
                    }
                }
            }
            effective_by_type.insert(type_def, effective);
        }
        let class_bases: Vec<_> = self
            .tables
            .class_base
            .iter()
            .map(|(&class, &base)| (class, base))
            .collect();
        for (class, base) in class_bases {
            let Some(targets) = effective_by_type.get(&class) else {
                continue;
            };
            let mut current = Some(base);
            let mut seen = HashSet::new();
            let mut reported = HashSet::new();
            while let Some(ancestor) = current {
                if !seen.insert(ancestor) {
                    break;
                }
                let (subst, const_subst) = self.ancestor_maps(class, ancestor);
                if let Some(inherited) = effective_by_type.get(&ancestor) {
                    for (&iface, (args, span)) in targets {
                        if let Some((base_args, base_span)) = inherited.get(&iface) {
                            let inherited_args: Vec<_> = base_args
                                .iter()
                                .map(|arg| self.substitute_const(*arg, &subst, &const_subst))
                                .collect();
                            if args != &inherited_args && reported.insert(iface) {
                                self.errors.push(
                                    Diagnostic::error(
                                        "E2403",
                                        "conflicting inherited interface targets",
                                    )
                                    .with_primary(*span, "conflicting target here")
                                    .with_note(
                                        Diagnostic::note("inherited target").with_primary(
                                            *base_span,
                                            "base class implements this target",
                                        ),
                                    ),
                                );
                            }
                        }
                    }
                }
                current = self.tables.class_base.get(&ancestor).copied();
            }
        }
    }
}
