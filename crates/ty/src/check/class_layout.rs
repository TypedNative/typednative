//! Class hierarchy, vtable and layout passes: subtyping, inheritance checks,
//! virtual dispatch classification, vtable slots, class layouts, recursive-type
//! detection and alignment collection.
//!
//! Extracted verbatim from `check/mod.rs` (CR-ty-14); the methods are one
//! coherent group and stay inherent methods on `Checker`.

use super::*;

impl<'a> Checker<'a> {
    /// True when class `sub` is `sup` or derives (transitively) from it.
    pub(crate) fn is_class_subtype(&self, sub: DefId, sup: DefId) -> bool {
        if sub == sup {
            return true;
        }
        let mut current = self.tables.class_base.get(&sub).copied();
        let mut depth = 0;
        while let Some(d) = current {
            if d == sup {
                return true;
            }
            depth += 1;
            if depth > 64 {
                break;
            }
            current = self.tables.class_base.get(&d).copied();
        }
        false
    }

    /// Phase 22 C5b / Phase 54: the type and const maps of `ancestor` of `cdef`, in
    /// `cdef`'s own parameters: each base edge's `class_base_args` substituted by
    /// the map so far (`M<U> extends B<U>`, `L extends M<i32>` gives `B`'s `T` as
    /// `i32`). Empty when `ancestor` is not reached or not generic.
    pub(crate) fn ancestor_maps(
        &mut self,
        cdef: DefId,
        ancestor: DefId,
    ) -> (
        HashMap<DefId, TyId>,
        HashMap<u32, crate::const_generic::ConstTerm>,
    ) {
        let Some(&view) = self.tables.class_tys.get(&cdef) else {
            return Default::default();
        };
        let Some(args) = self.class_ancestor_args(view, ancestor) else {
            return Default::default();
        };
        let base = self.cx.mk(TyKind::Class(ancestor, args));
        (self.decl_param_map(base), self.decl_const_map(base))
    }

    /// Classifies a method call as dynamic (virtual) dispatch through the
    /// receiver class's vtable slot when a subclass overrides the method; a call
    /// whose receiver's method is never overridden stays static.
    pub(crate) fn classify_virtual_call(
        &mut self,
        node: NodeId,
        class: DefId,
        mdef: DefId,
        name: &Symbol,
    ) {
        if self.tables.virtual_defs.contains(&mdef) {
            if let Some(slot) = self.tables.vtable_slot.get(&(class, name.clone())).copied() {
                if self.has_subclass_override(class, name) {
                    if crate::tables::returns_place(&self.cx, &self.tables, mdef) {
                        self.place_dyn.insert(node, mdef);
                    }
                    self.virtual_calls.insert(node, slot);
                }
            }
        }
    }

    pub(crate) fn has_subclass_override(&self, base: DefId, name: &Symbol) -> bool {
        self.tables
            .override_names
            .iter()
            .any(|(class, n)| n == name && *class != base && self.is_class_subtype(*class, base))
    }

    /// Rejects cyclic class inheritance (E2603).
    pub(crate) fn check_inheritance(&mut self) {
        // Source order, not `class_base`'s hash order: for a cycle the first
        // start to reach the repeated class reports there, so A <-> B used to
        // anchor E2603 on A or B depending on the per-analysis hash seed. The
        // diagnostic must be deterministic (and the editor compares two
        // analyses of the same fixture).
        let mut starts: Vec<DefId> = self.tables.class_base.keys().copied().collect();
        starts.sort_by_key(|id| self.defs.get(*id).span.lo.0);
        let mut reported: HashSet<DefId> = HashSet::new();
        for start in starts {
            let mut path: Vec<DefId> = Vec::new();
            let mut seen: HashSet<DefId> = HashSet::new();
            let mut current = Some(start);
            while let Some(d) = current {
                if seen.contains(&d) {
                    if !reported.contains(&d) {
                        self.errors.push(
                            Diagnostic::error("E2603", "cyclic class inheritance")
                                .with_primary(self.defs.get(d).span, "inheritance cycle"),
                        );
                        reported.insert(d);
                        reported.extend(path.iter().copied());
                    }
                    break;
                }
                seen.insert(d);
                path.push(d);
                current = self.tables.class_base.get(&d).copied();
            }
        }
    }

    /// Validates `virtual`/`override` placement and override compatibility.
    /// Only class methods may be `virtual`/`override`, and an `override` must
    /// match an inherited virtual method with a compatible signature and a
    /// receiver access no stronger than the base's.
    pub(crate) fn check_class_dispatch(&mut self, krate: &Crate) {
        // `virtual`/`override` are only meaningful inside a class.
        for item in &krate.items {
            let methods: &[MethodDecl] = match item {
                Item::Interface(decl) => &decl.methods,
                Item::Extend(decl) => &decl.methods,
                Item::Implements(decl) => &decl.methods,
                // S21: a struct body takes methods but no dispatch, so
                // `virtual`/`override` there is E2605 like in an extension.
                Item::Struct(decl) => &decl.methods,
                _ => &[],
            };
            for method in methods {
                if method.is_virtual || method.is_override {
                    let what = if method.is_virtual {
                        "virtual"
                    } else {
                        "override"
                    };
                    self.errors.push(
                        Diagnostic::error(
                            "E2605",
                            format!("`{what}` is only allowed on class methods"),
                        )
                        .with_primary(method.span, "not a class method"),
                    );
                }
            }
        }

        // Phase 48 Ã‚Â§5.10: no generic virtual dispatch. A class method that
        // declares its own generics cannot be `virtual`/`override`, because no
        // bounded vtable family is introduced. This also avoids a misleading
        // override signature mismatch (base/derived generics are distinct
        // `DefId`s) for a construct that is not supported anyway.
        for item in &krate.items {
            if let Item::Class(decl) = item {
                for member in &decl.members {
                    if let ClassMember::Method(method) = member {
                        if (method.is_virtual || method.is_override) && !method.generics.is_empty()
                        {
                            self.errors.push(
                                Diagnostic::error(
                                    "E4809",
                                    "a generic method cannot be `virtual` or `override` \
                                     (no generic virtual dispatch)",
                                )
                                .with_primary(method.name_span, "generic virtual method"),
                            );
                        }
                    }
                }
            }
        }

        let mut own_virtual: HashMap<DefId, HashSet<Symbol>> = HashMap::new();
        for item in &krate.items {
            if let Item::Class(decl) = item {
                if let Some(cdef) = self.res.def_of(decl.id) {
                    for member in &decl.members {
                        if let ClassMember::Method(method) = member {
                            if method.is_virtual {
                                own_virtual
                                    .entry(cdef)
                                    .or_default()
                                    .insert(method.name.clone());
                            }
                        }
                    }
                }
            }
        }

        // Phase 26 rev 3: a derived method that redefines a base `virtual`
        // without `override` is rejected Ã¢â‚¬â€ there is no hiding. The vtable slot
        // is only written by an explicit `override` (P26.5.2.1), so an unmarked
        // redefinition would silently change dispatch and skip the E2608
        // signature / E2502 access checks. A method that shares a name with a
        // base *non-virtual* method stays ordinary static hiding.
        for item in &krate.items {
            let Item::Class(decl) = item else {
                continue;
            };
            let Some(cdef) = self.res.def_of(decl.id) else {
                continue;
            };
            for member in &decl.members {
                let ClassMember::Method(method) = member else {
                    continue;
                };
                if method.is_override {
                    continue;
                }
                let mut redefines_virtual = false;
                let mut current = self.tables.class_base.get(&cdef).copied();
                while let Some(base) = current {
                    if own_virtual
                        .get(&base)
                        .map(|names| names.contains(&method.name))
                        .unwrap_or(false)
                    {
                        redefines_virtual = true;
                        break;
                    }
                    current = self.tables.class_base.get(&base).copied();
                }
                if redefines_virtual {
                    self.errors.push(
                        Diagnostic::error(
                            "E2609",
                            format!(
                                "method `{}` redefines a base virtual method; add `override`",
                                method.name
                            ),
                        )
                        .with_primary(method.name_span, "missing `override`"),
                    );
                }
            }
        }

        // Validate overrides against the base chain.
        for item in &krate.items {
            let Item::Class(decl) = item else {
                continue;
            };
            let Some(cdef) = self.res.def_of(decl.id) else {
                continue;
            };
            for member in &decl.members {
                let ClassMember::Method(method) = member else {
                    continue;
                };
                if !method.is_override {
                    continue;
                }
                // Phase 48 Ã‚Â§5.10: a generic `override` is rejected with E4809
                // above; skip the compatibility check so the distinct generic
                // parameter `DefId`s do not produce a misleading E2608.
                if !method.generics.is_empty() {
                    continue;
                }
                let base_method = {
                    let mut found = None;
                    let mut current = self.tables.class_base.get(&cdef).copied();
                    while let Some(base) = current {
                        if own_virtual
                            .get(&base)
                            .map(|names| names.contains(&method.name))
                            .unwrap_or(false)
                        {
                            found = self
                                .tables
                                .methods
                                .get(&(base, method.name.clone()))
                                .map(|m| (base, *m));
                            break;
                        }
                        current = self.tables.class_base.get(&base).copied();
                    }
                    found
                };
                let Some((base_class, base_def)) = base_method else {
                    self.errors.push(
                        Diagnostic::error(
                            "E2604",
                            format!(
                                "`override` has no matching virtual method `{}` in a base class",
                                method.name
                            ),
                        )
                        .with_primary(method.name_span, "no compatible virtual method"),
                    );
                    continue;
                };
                let (Some(base_sig), Some(sig)) = (
                    self.tables.fn_sigs.get(&base_def).cloned(),
                    self.res
                        .def_of(method.id)
                        .and_then(|d| self.tables.fn_sigs.get(&d).cloned()),
                ) else {
                    continue;
                };
                // Phase 22 C5b: the base signature is read at the base's arguments
                // (`extends B<i32>` makes `get(): T` a `get(): i32`).
                let (base_map, const_map) = self.ancestor_maps(cdef, base_class);
                let base_params: Vec<TyId> = base_sig
                    .params
                    .iter()
                    .map(|t| self.substitute_const(*t, &base_map, &const_map))
                    .collect();
                let base_ret = self.substitute_const(base_sig.ret, &base_map, &const_map);
                let base_args = &base_params[1.min(base_params.len())..];
                let args = &sig.params[1.min(sig.params.len())..];
                if base_args != args || base_ret != sig.ret {
                    self.errors.push(
                        Diagnostic::error(
                            "E2608",
                            format!(
                                "`override` of `{}` is not signature-compatible",
                                method.name
                            ),
                        )
                        .with_primary(method.name_span, "signature mismatch"),
                    );
                }
                let base_access = self
                    .tables
                    .method_recv_access
                    .get(&base_def)
                    .copied()
                    .flatten();
                let access = self
                    .res
                    .def_of(method.id)
                    .and_then(|d| self.tables.method_recv_access.get(&d).copied())
                    .flatten();
                if access_rank(access) > access_rank(base_access) {
                    self.errors.push(
                        Diagnostic::error(
                            "E2502",
                            format!(
                                "`override` of `{}` requires a stronger receiver access \
                                 than the base method",
                                method.name
                            ),
                        )
                        .with_primary(method.name_span, "receiver access strengthened"),
                    );
                }
            }
        }
    }

    /// Phase 26 Ã‚Â§5.2 / P26.4.u4: the method that fills `slot` for class `cdef` Ã¢â‚¬â€
    /// the nearest method in the base chain that is explicitly `virtual` or
    /// `override`. A derived method that merely shares the name (neither
    /// keyword) is an ordinary static method that hides the base: it does **not**
    /// fill the inherited slot, or it would silently override without the
    /// keyword (and without the E2608 signature check).
    pub(crate) fn vtable_entry_method(
        &self,
        methods: &HashMap<DefId, Vec<(Symbol, bool, bool)>>,
        cdef: DefId,
        name: &Symbol,
    ) -> Option<DefId> {
        let mut current = Some(cdef);
        while let Some(d) = current {
            let participates = methods
                .get(&d)
                .and_then(|list| list.iter().find(|(n, _, _)| n == name))
                .is_some_and(|(_, is_virtual, is_override)| *is_virtual || *is_override);
            if participates {
                return self.tables.methods.get(&(d, name.clone())).copied();
            }
            current = self.tables.class_base.get(&d).copied();
        }
        None
    }

    /// Assigns virtual dispatch slots. Base slots come first; an `override`
    /// reuses the inherited slot; a new `virtual` appends.
    pub(crate) fn assign_vtable_slots(&mut self, krate: &Crate) {
        // Record which methods are virtual and which classes override.
        for item in &krate.items {
            if let Item::Class(decl) = item {
                let Some(cdef) = self.res.def_of(decl.id) else {
                    continue;
                };
                for member in &decl.members {
                    if let ClassMember::Method(method) = member {
                        if let Some(mdef) = self.res.def_of(method.id) {
                            if method.is_virtual || method.is_override {
                                self.tables.virtual_defs.insert(mdef);
                            }
                            if method.is_override {
                                self.tables
                                    .override_names
                                    .insert((cdef, method.name.clone()));
                            }
                        }
                    }
                }
            }
        }
        let mut methods: HashMap<DefId, Vec<(Symbol, bool, bool)>> = HashMap::new();
        for item in &krate.items {
            if let Item::Class(decl) = item {
                if let Some(cdef) = self.res.def_of(decl.id) {
                    let list = decl
                        .members
                        .iter()
                        .filter_map(|member| match member {
                            ClassMember::Method(m) => {
                                Some((m.name.clone(), m.is_virtual, m.is_override))
                            }
                            _ => None,
                        })
                        .collect();
                    methods.insert(cdef, list);
                }
            }
        }
        let mut memo: HashMap<DefId, Vec<Symbol>> = HashMap::new();
        let classes: Vec<DefId> = methods.keys().copied().collect();
        for cdef in classes {
            let slots = compute_class_slots(&self.tables.class_base, &methods, cdef, &mut memo, 0);
            for (index, name) in slots.iter().enumerate() {
                let slot = index as u32;
                self.tables.vtable_slot.insert((cdef, name.clone()), slot);
                if let Some(mdef) = self.vtable_entry_method(&methods, cdef, name) {
                    self.tables.vtable_entries.insert((cdef, slot), mdef);
                }
            }
            self.tables.vtable_size.insert(cdef, slots.len() as u32);
        }
    }

    /// Computes the flattened, base-first field layout of each class.
    pub(crate) fn compute_class_layouts(&mut self, krate: &Crate) {
        let mut ast: ClassLayoutInput = ClassLayoutInput::new();
        for item in &krate.items {
            if let Item::Class(decl) = item {
                let Some(cdef) = self.res.def_of(decl.id) else {
                    continue;
                };
                let base = decl.base.as_ref().and_then(|b| self.res.def_of(b.id));
                let mut fields = Vec::new();
                for member in &decl.members {
                    if let ClassMember::Field(field) = member {
                        let fdef = self.res.def_of(field.id).unwrap_or(cdef);
                        let ty = self
                            .tables
                            .field_tys
                            .get(&fdef)
                            .copied()
                            .unwrap_or_else(|| self.lower_type(&field.ty));
                        fields.push((field.name.clone(), fdef, ty));
                    }
                }
                ast.insert(cdef, (base, fields));
            }
        }
        let mut layout: HashMap<DefId, Vec<ClassField>> = HashMap::new();
        let mut remaining: Vec<DefId> = ast.keys().copied().collect();
        loop {
            let mut progress = false;
            let mut still = Vec::new();
            for cdef in remaining {
                let (base, fields) = match ast.get(&cdef) {
                    Some(entry) => entry.clone(),
                    None => continue,
                };
                if let Some(b) = base {
                    if ast.contains_key(&b) && !layout.contains_key(&b) {
                        still.push(cdef);
                        continue;
                    }
                }
                // Phase 22 C5a: a generic base's fields are written in the base's
                // parameters; the base arguments (`class_base_args`, in this
                // class's parameters) replace them, so an instance substitutes
                // the derived class's own parameters once.
                let (base_map, const_map) = base
                    .map(|b| self.ancestor_maps(cdef, b))
                    .unwrap_or_default();
                let mut out: Vec<ClassField> = base
                    .and_then(|b| layout.get(&b).cloned())
                    .unwrap_or_default();
                for field in &mut out {
                    if !base_map.is_empty() || !const_map.is_empty() {
                        field.ty = self.substitute_const(field.ty, &base_map, &const_map);
                    }
                }
                // The object starts with the vtable pointer (8 bytes); the first
                // field is aligned after it (Phase 30 rev 5 / D2 Ã¢â‚¬â€ a `vec`/`mat`/
                // `simd` field needs its own alignment, e.g. 16). Offsets are
                // recomputed over the whole list: the substituted base fields may
                // change size or alignment.
                let mut end = 8;
                for field in &mut out {
                    end = align_up(end, self.align_of(field.ty));
                    field.offset = end;
                    end += self.size_of(field.ty);
                }
                for (name, fdef, ty) in &fields {
                    end = align_up(end, self.align_of(*ty));
                    out.push(ClassField {
                        name: name.clone(),
                        def: *fdef,
                        ty: *ty,
                        offset: end,
                    });
                    end += self.size_of(*ty);
                }
                layout.insert(cdef, out);
                progress = true;
            }
            remaining = still;
            if !progress {
                break;
            }
        }
        self.tables.class_layout = layout;
    }

    pub(crate) fn size_of(&self, ty: TyId) -> u32 {
        self.size_align(ty).0
    }

    pub(crate) fn align_of(&self, ty: TyId) -> u32 {
        align_of(&self.tables, &self.cx, ty)
    }

    pub(crate) fn size_align(&self, ty: TyId) -> (u32, u32) {
        size_align(&self.tables, &self.cx, ty)
    }

    /// The nominal definitions a type reaches **by value** without
    /// indirection (Phase 22 Ã‚Â§5.2 / P22.5.2.4). A `struct`/`enum`/`distinct`
    /// occurrence is a successor; a by-value container (tuple, array, optional,
    /// `Result`, range, vector/matrix/simd, pack) is traversed; a pointer,
    /// slice, class handle, closure, or interface breaks the chain.
    pub(crate) fn value_successors(&self, ty: TyId, out: &mut Vec<DefId>) {
        match self.cx.kind(self.cx.resolve(ty)).clone() {
            TyKind::Struct(def, _) | TyKind::Enum(def, _) => out.push(def),
            TyKind::Distinct(def) => out.push(def),
            TyKind::Tuple(elems) => {
                for elem in elems {
                    self.value_successors(elem, out);
                }
            }
            TyKind::PackTuple { fixed, pack } => {
                for elem in fixed {
                    self.value_successors(elem, out);
                }
                if let Some(pack) = pack {
                    self.value_successors(pack, out);
                }
            }
            // A zero-length array is finite and contributes no by-value
            // successor; a non-materialized length cannot be laid out either.
            TyKind::Array(elem, len) => {
                if crate::const_generic::as_usize(&len).is_some_and(|n| n > 0) {
                    self.value_successors(elem, out);
                }
            }
            TyKind::Optional(inner)
            | TyKind::PackElement(inner, _)
            | TyKind::Vector(inner, _)
            | TyKind::Simd(inner, _)
            | TyKind::Matrix(inner, _, _)
            | TyKind::Range(inner, _)
            | TyKind::RangeTo(inner, _)
            | TyKind::RangeFrom(inner) => self.value_successors(inner, out),
            TyKind::Result(ok, err) => {
                self.value_successors(ok, out);
                self.value_successors(err, out);
            }
            // Indirection (`Ptr`/`NonNull`/`Pinned`/`AlignedPtr`/`Slice`/
            // `RawColumn`/`TypeSet`), a class handle, a closure, an interface
            // value, a `Mask`, a primitive, or an unresolved parameter: no
            // by-value successor.
            _ => {}
        }
    }

    /// Phase 22 Ã‚Â§5.2 / P22.5.2.4: a type that contains itself **without
    /// indirection** has infinite size Ã¢â‚¬â€ **E2201**. Without this declaration
    /// pass the layout computation recurses until the compiler stack overflows
    /// (the C backend aborts) or the backends emit a recursive aggregate that
    /// clang rejects (E0701/E0801). Reported once per offending nominal
    /// declaration, before any layout is requested.
    pub(crate) fn check_recursive_types(&mut self, krate: &Crate) {
        let mut successors: HashMap<DefId, Vec<DefId>> = HashMap::new();
        let mut spans: HashMap<DefId, Span> = HashMap::new();
        for item in &krate.items {
            match item {
                Item::Struct(decl) => {
                    if let Some(def) = self.res.def_of(decl.id) {
                        spans.insert(def, decl.span);
                        let mut out = Vec::new();
                        if let Some(fields) = self.tables.struct_fields.get(&def) {
                            for (_, _, ty) in fields {
                                self.value_successors(*ty, &mut out);
                            }
                        }
                        successors.insert(def, out);
                    }
                }
                Item::Enum(decl) => {
                    if let Some(def) = self.res.def_of(decl.id) {
                        spans.insert(def, decl.span);
                        let mut out = Vec::new();
                        if let Some(variants) = self.tables.enum_variants.get(&def) {
                            for variant in variants {
                                if let Some(payload) = self.tables.variant_tys.get(variant) {
                                    for ty in payload {
                                        self.value_successors(*ty, &mut out);
                                    }
                                }
                            }
                        }
                        successors.insert(def, out);
                    }
                }
                Item::Distinct(decl) => {
                    if let Some(def) = self.res.def_of(decl.id) {
                        spans.insert(def, decl.span);
                        let mut out = Vec::new();
                        if let Some(base) = self.tables.distinct_base.get(&def) {
                            self.value_successors(*base, &mut out);
                        }
                        successors.insert(def, out);
                    }
                }
                _ => {}
            }
        }
        // Colour DFS (0 unvisited, 1 on the current path, 2 finished). A back
        // edge to a node on the current path marks every node from that node to
        // the top of the path as on a cycle.
        let mut color: HashMap<DefId, u8> = HashMap::new();
        let mut on_cycle: HashSet<DefId> = HashSet::new();
        let mut starts: Vec<DefId> = successors.keys().copied().collect();
        starts.sort_by_key(|d| d.0);
        for start in starts {
            if color.get(&start).copied().unwrap_or(0) != 0 {
                continue;
            }
            let mut path: Vec<(DefId, usize)> = vec![(start, 0)];
            color.insert(start, 1);
            while let Some((node, index)) = path.last_mut() {
                let node = *node;
                let children = successors.get(&node).map(Vec::as_slice).unwrap_or(&[]);
                if *index < children.len() {
                    let child = children[*index];
                    *index += 1;
                    if !successors.contains_key(&child) {
                        continue;
                    }
                    match color.get(&child).copied().unwrap_or(0) {
                        0 => {
                            color.insert(child, 1);
                            path.push((child, 0));
                        }
                        1 => {
                            if let Some(pos) = path.iter().position(|(n, _)| *n == child) {
                                for (on_path, _) in &path[pos..] {
                                    on_cycle.insert(*on_path);
                                }
                            }
                        }
                        _ => {}
                    }
                } else {
                    color.insert(node, 2);
                    path.pop();
                }
            }
        }
        let mut report: Vec<DefId> = on_cycle.into_iter().collect();
        report.sort_by_key(|d| d.0);
        for def in report {
            let Some(span) = spans.get(&def).copied() else {
                continue;
            };
            self.errors.push(
                Diagnostic::error("E2201", "recursive type has infinite size")
                    .with_primary(span, "contains itself by value without indirection"),
            );
        }
    }

    /// Validates declaration attributes and records `@align(N)` on structs
    /// (design Ã‚Â§22Ã¢â‚¬â€œÃ‚Â§25). Local `@align` is validated but not yet applied.
    pub(crate) fn collect_alignments(&mut self, krate: &Crate) {
        for item in &krate.items {
            self.check_constant_time(item);
            match item {
                Item::Struct(decl) => {
                    // Phase 32 rev 7 (A32-08): contradictory layout attributes
                    // are rejected instead of being applied with an
                    // undocumented winner. A packed struct's alignment is 1
                    // (LLVM LangRef), so `@align(N)` cannot be honored without
                    // a different representation.
                    let align = self.validate_type_decl_attrs(&decl.attributes);
                    let packed = decl
                        .attributes
                        .iter()
                        .any(|a| a.path.as_ref() == "repr" && repr_has(a, "packed"));
                    let row_major = decl
                        .attributes
                        .iter()
                        .any(|a| a.path.as_ref() == "repr" && repr_has(a, "row_major"));
                    let column_major = decl
                        .attributes
                        .iter()
                        .any(|a| a.path.as_ref() == "repr" && repr_has(a, "column_major"));
                    let packed_align = packed && align.is_some();
                    if packed_align {
                        if let Some(attr) =
                            decl.attributes.iter().find(|a| a.path.as_ref() == "align")
                        {
                            self.errors.push(
                                Diagnostic::error(
                                    "E3202",
                                    "`@repr(packed)` and `@align(N)` cannot be combined: \
                                     packed layout fixes the struct alignment at 1 \
                                     (Phase 32 rev 7)",
                                )
                                .with_primary(attr.span, "conflicting layout attributes"),
                            );
                        }
                    }
                    let matrix_conflict = row_major && column_major;
                    if matrix_conflict {
                        if let Some(attr) =
                            decl.attributes.iter().find(|a| a.path.as_ref() == "repr")
                        {
                            self.errors.push(
                                Diagnostic::error(
                                    "E3202",
                                    "`@repr(row_major)` and `@repr(column_major)` are \
                                     contradictory (Phase 32 rev 7)",
                                )
                                .with_primary(attr.span, "conflicting matrix layouts"),
                            );
                        }
                    }
                    if let Some(def) = self.res.def_of(decl.id) {
                        if let Some(n) = align {
                            if !packed_align {
                                self.tables.struct_align.insert(def, n);
                            }
                        }
                        if packed {
                            self.tables.struct_packed.insert(def);
                        }
                        if row_major && !matrix_conflict {
                            // Matrix fields of this struct are stored row-major
                            // (design Ã‚Â§20): the physical storage of `mat<R,C>` is
                            // the column-major layout of `mat<C,R>`.
                            self.tables.struct_row_major.insert(def);
                        }
                    }
                    for field in &decl.fields {
                        // Phase 32 rev 4: `@align` on a field is E3206 (not
                        // silently discarded); the other attribute validation is
                        // unchanged.
                        let _ = self.validate_attrs_for(
                            &field.attributes,
                            false,
                            false,
                            false,
                            false,
                            false,
                        );
                    }
                    // S21: a struct's body methods validate exactly as an
                    // extension's (`@fast_math`, no type attributes, block attrs).
                    for m in &decl.methods {
                        self.reject_type_attrs(&m.attributes);
                        self.record_method_optimizations(m);
                        if let Some(body) = &m.body {
                            self.validate_block_attrs(body);
                        }
                    }
                }
                Item::Enum(decl) => {
                    if let Some(def) = self.res.def_of(decl.id) {
                        self.record_enum_discriminants(def, decl);
                        self.record_enum_repr(def, decl);
                    }
                    // Validate enum declaration attributes too, so an unknown
                    // `@repr` spelling (E3202), a misplaced variant-only
                    // annotation (E4606), and `--deny-unknown-attrs` (E3204)
                    // all apply to enums exactly as to other items. `is_enum`
                    // admits the integer representation spelling.
                    let _ =
                        self.validate_attrs_for(&decl.attributes, true, false, true, true, false);
                }
                Item::Fn(decl) => {
                    if let Some(def) = self.res.def_of(decl.id) {
                        self.record_experimental_opts(def, &decl.attributes);
                        for attr in &decl.attributes {
                            if attr.path.as_ref() == "fast_math" {
                                self.tables.fast_math.insert(def);
                            }
                        }
                    }
                    let align = self.validate_fn_attrs(&decl.attributes);
                    // Phase 32 Ã‚Â§2 (A32-12): a function item's `@align(N)` is the
                    // minimum alignment of its entry address. It used to be
                    // validated and discarded; record it for the backends.
                    if let (Some(def), Some(n)) = (self.res.def_of(decl.id), align) {
                        self.tables.fn_align.insert(def, n);
                    }
                    self.validate_block_attrs(&decl.body);
                }
                Item::Class(decl) => {
                    // Phase 32 rev 4: a class declaration and its fields do not
                    // support `@align` (E3206); the class carries structural
                    // attributes (`@thread_bound`/`@reflect`/Ã¢â‚¬Â¦), so run the same
                    // validation with `align_here = false`.
                    let _ =
                        self.validate_attrs_for(&decl.attributes, false, false, false, true, false);
                    for member in &decl.members {
                        match member {
                            ClassMember::Method(m) => {
                                self.reject_type_attrs(&m.attributes);
                                self.record_method_optimizations(m);
                                if let Some(body) = &m.body {
                                    self.validate_block_attrs(body);
                                }
                            }
                            ClassMember::Field(field) => {
                                self.validate_attrs_for(
                                    &field.attributes,
                                    false,
                                    false,
                                    false,
                                    false,
                                    false,
                                );
                            }
                        }
                    }
                }
                Item::Extend(decl) => {
                    for m in &decl.methods {
                        self.reject_type_attrs(&m.attributes);
                        self.record_method_optimizations(m);
                        if let Some(body) = &m.body {
                            self.validate_block_attrs(body);
                        }
                    }
                }
                Item::Interface(decl) => {
                    for m in &decl.methods {
                        self.reject_type_attrs(&m.attributes);
                        self.record_method_optimizations(m);
                        if let Some(body) = &m.body {
                            self.validate_block_attrs(body);
                        }
                    }
                }
                Item::Implements(decl) => {
                    for m in &decl.methods {
                        self.reject_type_attrs(&m.attributes);
                        self.record_method_optimizations(m);
                        if let Some(body) = &m.body {
                            self.validate_block_attrs(body);
                        }
                    }
                }
                Item::Global(decl) => {
                    // Phase 32 rev 4: a global does not support `@align` (E3206).
                    let _ = self.validate_global_attrs(&decl.attributes);
                }
                Item::Distinct(decl) => {
                    self.reject_global_allocator_attr(&decl.attributes);
                }
                Item::Const(decl) => {
                    self.reject_type_attrs(&decl.attributes);
                    self.reject_global_allocator_attr(&decl.attributes);
                }
                _ => {}
            }
        }
    }
}
