//! C backend aggregate and helper-item emission: prelude, prototypes, moves, typeinfos (moved from `lib.rs`).

use super::*;

impl Generator<'_> {
    pub(crate) fn collect_optionals(&mut self, mir: &Mir) {
        let mut tys: Vec<TyId> = Vec::new();
        for body in &mir.bodies {
            tys.push(body.ret);
            for local in &body.locals {
                tys.push(local.ty);
            }
            // Program-storage types (Phase 45 increment 8): a tuple/array
            // may exist only as a global or local-static storage type, and
            // its typedef must still be emitted.
            for block in &body.blocks {
                for stmt in &block.stmts {
                    match stmt {
                        Stmt::Assign(_, Rvalue::StaticLoad { id, .. })
                        | Stmt::StaticStore { id, .. } => {
                            tys.push(id.ty);
                        }
                        Stmt::Assign(
                            _,
                            Rvalue::StorageAddr {
                                target: mir::StorageRef::Static(id),
                            },
                        ) => {
                            tys.push(id.ty);
                        }
                        _ => {}
                    }
                }
            }
        }
        for ty in self.tables.global_tys.values() {
            tys.push(*ty);
        }
        for fields in self.tables.struct_fields.values() {
            for (_, _, ty) in fields {
                tys.push(*ty);
            }
        }
        // Generic instances carry substituted field types.
        for inst in self.struct_instances {
            for ty in &inst.fields {
                tys.push(*ty);
            }
        }
        for ty in tys {
            self.collect_optional(ty);
        }
    }

    pub(crate) fn collect_optional(&mut self, ty: TyId) {
        // Only concrete types may seed aggregate/typedef metadata: a generic
        // declaration's parametric type (e.g. a `Bag<T>` field `[T]`) is not a
        // codegen type. The concrete instance is supplied separately through
        // monomorphized MIR / `struct_instances` (Phase 22 §5.5, rev 4).
        if !ty::is_concrete(self.cx, ty) {
            return;
        }
        let resolved = self.cx.resolve(ty);
        match self.cx.kind(resolved).clone() {
            TyKind::Optional(inner) => {
                let inner = self.cx.resolve(inner);
                if self.optionals.insert(inner) {
                    self.collect_optional(inner);
                }
            }
            TyKind::Result(ok, err) => {
                let ok = self.cx.resolve(ok);
                let err = self.cx.resolve(err);
                if self.results.insert((ok, err)) {
                    self.collect_optional(ok);
                    self.collect_optional(err);
                }
            }
            TyKind::Slice(elem) => {
                let elem = self.cx.resolve(elem);
                if self.slices.insert(elem) {
                    self.collect_optional(elem);
                }
            }
            TyKind::OwnedSlice(elem) => {
                let elem = self.cx.resolve(elem);
                if self.owned_slices.insert(elem) {
                    self.collect_optional(elem);
                }
            }
            TyKind::Array(elem, n) => {
                let elem = self.cx.resolve(elem);
                if self
                    .arrays
                    .insert((elem.0, ty::const_generic::as_usize(&n).unwrap_or(0)))
                {
                    self.collect_optional(elem);
                }
            }
            TyKind::TypeSet(_) => {
                let i64ty = self.cx.i64_id();
                self.slices.insert(i64ty);
            }
            TyKind::RawColumn(elem) => {
                let elem = self.cx.resolve(elem);
                if self.slices.insert(elem) {
                    self.collect_optional(elem);
                }
            }
            TyKind::Range(inner, _) | TyKind::RangeTo(inner, _) | TyKind::RangeFrom(inner) => {
                let inner = self.cx.resolve(inner);
                if self.ranges.insert(inner) {
                    self.collect_optional(inner);
                }
            }
            TyKind::Tuple(elems) => {
                let resolved_elems: Vec<TyId> = elems.iter().map(|e| self.cx.resolve(*e)).collect();
                let name = self.tuple_name(&resolved_elems);
                self.tuples.entry(name).or_insert(resolved_elems);
                for elem in &elems {
                    self.collect_optional(*elem);
                }
            }
            // User-defined enums: walk the payload types so nested
            // aggregates (optionals, vectors, …) get their typedefs
            // (G07 core). The `enum_seen` guard terminates by-value cycles.
            TyKind::Enum(def, substs) => {
                self.collect_enum_payloads(def, &substs);
            }
            _ => {}
        }
    }

    /// Walks an enum's payload types with both collectors so nested
    /// aggregates (optionals, vectors, slices, …) get their typedefs
    /// (G07 core). The `enum_seen` guard terminates by-value cycles; the
    /// depth cap bounds substitution chains that grow without bound.
    pub(crate) fn collect_enum_payloads(&mut self, def: DefId, substs: &ty::GenericArgs) {
        if self.enum_collect_depth > 32 {
            return;
        }
        let resolved: Vec<TyId> = substs.types.iter().map(|t| self.cx.resolve(*t)).collect();
        if !self
            .enum_seen
            .insert((def, resolved.clone(), substs.consts.clone()))
        {
            return;
        }
        self.enum_collect_depth += 1;
        for payload in ty::enum_payload_tys(self.tables, self.cx, def, substs) {
            for ty in payload {
                self.collect_optional(ty);
                self.collect_vector(ty);
            }
        }
        self.enum_collect_depth -= 1;
    }

    pub(crate) fn collect_vectors(&mut self, mir: &Mir) {
        let mut tys: Vec<TyId> = Vec::new();
        for body in &mir.bodies {
            tys.push(body.ret);
            for local in &body.locals {
                tys.push(local.ty);
            }
        }
        for (def, fields) in &self.tables.struct_fields {
            for (_, _, ty) in fields {
                tys.push(*ty);
                // Row-major structs store `mat<R,C>` physically as `mat<C,R>`.
                if let Some((pr, pc)) = ty::physical_matrix_dims(self.cx, self.tables, *def, *ty) {
                    if let TyKind::Matrix(e, _, _) = self.cx.kind(self.cx.resolve(*ty)) {
                        self.matrices.insert((self.cx.resolve(*e).0, pr, pc));
                    }
                }
            }
        }
        // Generic instances carry substituted field types.
        for inst in self.struct_instances {
            for ty in &inst.fields {
                tys.push(*ty);
            }
        }
        for ty in tys {
            self.collect_vector(ty);
        }
    }

    pub(crate) fn collect_vector(&mut self, ty: TyId) {
        // As `collect_optional`: parametric declaration types are not codegen
        // types (Phase 22 §5.5, rev 4).
        if !ty::is_concrete(self.cx, ty) {
            return;
        }
        let resolved = self.cx.resolve(ty);
        match self.cx.kind(resolved).clone() {
            TyKind::Vector(elem, n) => {
                let elem = self.cx.resolve(elem);
                if self.vectors.insert((elem.0, n)) {
                    self.collect_vector(elem);
                }
            }
            TyKind::Matrix(elem, r, c) => {
                let elem = self.cx.resolve(elem);
                if self.matrices.insert((elem.0, r, c)) {
                    self.collect_vector(elem);
                }
            }
            TyKind::Simd(elem, n) => {
                let elem = self.cx.resolve(elem);
                if self.simds.insert((elem.0, n)) {
                    self.collect_vector(elem);
                }
            }
            TyKind::Mask(n) => {
                self.masks.insert(n);
            }
            TyKind::Optional(inner)
            | TyKind::Slice(inner)
            | TyKind::OwnedSlice(inner)
            | TyKind::Range(inner, _)
            | TyKind::RangeTo(inner, _)
            | TyKind::RangeFrom(inner) => self.collect_vector(inner),
            TyKind::Array(inner, _) => self.collect_vector(inner),
            // User-defined enums: payloads may hold vectors/matrices/simd
            // (G07 core; shares the `enum_seen` guard with `collect_optional`).
            TyKind::Enum(def, substs) => {
                self.collect_enum_payloads(def, &substs);
            }
            _ => {}
        }
    }

    /// Emits every collected aggregate typedef in dependency order (Phase 7).
    ///
    /// A post-order DFS over the aggregate type graph guarantees that a
    /// component's typedef precedes any typedef mentioning it. By-value cycles
    /// are impossible for complete types, and pointer-based containment
    /// (slices, `RawColumn`, `TypeSet`) only requires the component typedef to
    /// exist, so back-edges are skipped via the `on_stack` guard.
    pub(crate) fn emit_aggregates(&mut self) {
        // A class value is a pointer handle `tn_cN*`, so any aggregate that
        // holds one only needs its tag: declare every class typedef up front
        // (`agg_dep` drops class edges), which breaks `Node` <-> `Node?` cycles.
        for def in self.plain_class_defs() {
            let _ = writeln!(self.out, "typedef struct tn_c{0} tn_c{0};", def.0);
        }
        for index in self.generic_class_instances() {
            let key = class_instance_key(self.struct_instances[index].def, index);
            let _ = writeln!(self.out, "typedef struct tn_c{key} tn_c{key};");
        }
        let roots = self.agg_roots();
        let mut visited: BTreeSet<AggKey> = BTreeSet::new();
        let mut on_stack: BTreeSet<AggKey> = BTreeSet::new();
        for root in roots {
            self.emit_agg_ordered(&root, &mut visited, &mut on_stack);
        }
        self.out.push('\n');
    }

    /// Roots for the dependency DFS, in the historical fixed-pass order so that
    /// independent types keep their emitted order.
    pub(crate) fn agg_roots(&self) -> Vec<AggKey> {
        let mut roots = Vec::new();
        roots.extend(self.vectors.iter().map(|(e, n)| AggKey::Vector(*e, *n)));
        roots.extend(
            self.matrices
                .iter()
                .map(|(e, r, c)| AggKey::Matrix(*e, *r, *c)),
        );
        roots.extend(self.simds.iter().map(|(e, n)| AggKey::Simd(*e, *n)));
        roots.extend(self.masks.iter().map(|n| AggKey::Mask(*n)));
        roots.extend(self.arrays.iter().map(|(e, n)| AggKey::Array(*e, *n)));
        // Simple tuples historically precede structs (so struct fields can hold
        // them by value); non-simple ones follow the remaining aggregates.
        for (name, elems) in &self.tuples {
            if self.tuple_is_simple(elems) {
                roots.push(AggKey::Tuple(name.clone()));
            }
        }
        let mut defs: Vec<DefId> = self.tables.struct_tys.keys().copied().collect();
        defs.sort_by_key(|d| d.0);
        for def in defs {
            if self
                .tables
                .struct_generics
                .get(&def)
                .map(|g| !g.is_empty())
                .unwrap_or(false)
            {
                continue;
            }
            if !self.tables.struct_fields.contains_key(&def) {
                continue;
            }
            roots.push(AggKey::Struct(def));
        }
        roots.extend(
            self.struct_instances
                .iter()
                .enumerate()
                .filter(|(_, inst)| {
                    !(self.tables.class_layout.contains_key(&inst.def)
                        && (!inst.substs.is_empty() || !inst.consts.is_empty()))
                })
                .map(|(index, _)| AggKey::StructInstance(index)),
        );
        // User-defined enums (G07 core): every non-generic enum, then the
        // generic instantiations actually used.
        let mut enum_defs: Vec<DefId> = self.tables.enum_tys.keys().copied().collect();
        enum_defs.sort_by_key(|d| d.0);
        for def in enum_defs {
            if self
                .tables
                .enum_generics
                .get(&def)
                .map(|g| !g.is_empty())
                .unwrap_or(false)
            {
                continue;
            }
            roots.push(AggKey::Enum(def));
        }
        for (index, inst) in self.struct_instances.iter().enumerate() {
            if self.tables.enum_variants.contains_key(&inst.def) {
                roots.push(AggKey::EnumInstance(index));
            }
        }
        roots.extend(self.optionals.iter().map(|inner| AggKey::Optional(inner.0)));
        roots.extend(
            self.results
                .iter()
                .map(|(ok, err)| AggKey::Result(ok.0, err.0)),
        );
        roots.extend(self.slices.iter().map(|elem| AggKey::Slice(elem.0)));
        roots.extend(
            self.owned_slices
                .iter()
                .map(|elem| AggKey::OwnedSlice(elem.0)),
        );
        roots.extend(self.ranges.iter().map(|inner| AggKey::Range(inner.0)));
        for (name, elems) in &self.tuples {
            if !self.tuple_is_simple(elems) {
                roots.push(AggKey::Tuple(name.clone()));
            }
        }
        roots.extend(self.plain_class_defs().into_iter().map(AggKey::Class));
        roots.extend(
            self.generic_class_instances()
                .into_iter()
                .map(AggKey::ClassInstance),
        );
        roots
    }

    pub(crate) fn emit_agg_ordered(
        &mut self,
        key: &AggKey,
        visited: &mut BTreeSet<AggKey>,
        on_stack: &mut BTreeSet<AggKey>,
    ) {
        if visited.contains(key) {
            return;
        }
        if !on_stack.insert(key.clone()) {
            // Pointer-based containment can form a cycle (e.g. a struct holding
            // a slice of itself); the back-edge is skipped.
            return;
        }
        for dep in self.agg_deps(key) {
            self.emit_agg_ordered(&dep, visited, on_stack);
        }
        on_stack.remove(key);
        visited.insert(key.clone());
        self.emit_agg(key);
    }

    /// The aggregate typedef a type needs, if any.
    pub(crate) fn agg_node(&self, ty: TyId) -> Option<AggKey> {
        let resolved = self.cx.resolve(ty);
        match self.cx.kind(resolved).clone() {
            TyKind::Vector(elem, n) => Some(AggKey::Vector(self.cx.resolve(elem).0, n)),
            TyKind::Matrix(elem, r, c) => Some(AggKey::Matrix(self.cx.resolve(elem).0, r, c)),
            TyKind::Simd(elem, n) => Some(AggKey::Simd(self.cx.resolve(elem).0, n)),
            TyKind::Mask(n) => Some(AggKey::Mask(n)),
            TyKind::Array(elem, n) => Some(AggKey::Array(
                self.cx.resolve(elem).0,
                ty::const_generic::as_usize(&n).unwrap_or(0),
            )),
            TyKind::Tuple(elems) => {
                let resolved: Vec<TyId> = elems.iter().map(|e| self.cx.resolve(*e)).collect();
                Some(AggKey::Tuple(self.tuple_name(&resolved)))
            }
            TyKind::Struct(def, substs) => {
                if substs.types().is_empty() && substs.consts.is_empty() {
                    return Some(AggKey::Struct(def));
                }
                let resolved: Vec<TyId> =
                    substs.types().iter().map(|t| self.cx.resolve(*t)).collect();
                let index = self.struct_instances.iter().position(|inst| {
                    inst.def == def
                        && inst.consts == substs.consts
                        && inst.substs.len() == resolved.len()
                        && inst
                            .substs
                            .iter()
                            .zip(&resolved)
                            .all(|(a, b)| self.cx.resolve(*a) == *b)
                })?;
                Some(AggKey::StructInstance(index))
            }
            TyKind::Optional(inner) => Some(AggKey::Optional(self.cx.resolve(inner).0)),
            TyKind::Result(ok, err) => Some(AggKey::Result(
                self.cx.resolve(ok).0,
                self.cx.resolve(err).0,
            )),
            // User-defined enums (G07 core): the definition for a plain
            // enum, the `struct_instances` entry for an instantiation.
            TyKind::Enum(def, substs) => self.agg_enum(def, &substs),
            TyKind::Slice(elem) => Some(AggKey::Slice(self.cx.resolve(elem).0)),
            TyKind::OwnedSlice(elem) => Some(AggKey::OwnedSlice(self.cx.resolve(elem).0)),
            TyKind::RawColumn(elem) => Some(AggKey::Slice(self.cx.resolve(elem).0)),
            TyKind::TypeSet(_) => Some(AggKey::Slice(self.cx.resolve(self.cx.i64_id()).0)),
            TyKind::Range(inner, _) | TyKind::RangeTo(inner, _) | TyKind::RangeFrom(inner) => {
                Some(AggKey::Range(self.cx.resolve(inner).0))
            }
            TyKind::Class(def, substs) => {
                if substs.types().is_empty() && substs.consts.is_empty() {
                    return Some(AggKey::Class(def));
                }
                self.class_instance_index(def, &substs)
                    .map(AggKey::ClassInstance)
            }
            TyKind::Distinct(def) => {
                let base = self.tables.distinct_base.get(&def).copied()?;
                self.agg_node(base)
            }
            TyKind::PackElement(inner, _) => self.agg_node(inner),
            _ => None,
        }
    }

    /// A dependency edge for `agg_deps`: a class value is a pointer handle,
    /// so a class needs only its forward typedef (declared up front by
    /// `emit_aggregates`), never its full definition.
    pub(crate) fn agg_dep(&self, ty: TyId) -> Option<AggKey> {
        match self.agg_node(ty)? {
            AggKey::Class(_) | AggKey::ClassInstance(_) => None,
            node => Some(node),
        }
    }

    /// Aggregate components a node requires to be emitted before it.
    pub(crate) fn agg_deps(&self, key: &AggKey) -> Vec<AggKey> {
        let mut deps = Vec::new();
        match key {
            AggKey::Vector(elem, _) | AggKey::Simd(elem, _) | AggKey::Array(elem, _) => {
                if let Some(node) = self.agg_dep(TyId(*elem)) {
                    deps.push(node);
                }
            }
            AggKey::Matrix(elem, _, _) => {
                if let Some(node) = self.agg_dep(TyId(*elem)) {
                    deps.push(node);
                }
            }
            AggKey::Mask(_) => {}
            AggKey::Tuple(name) => {
                if let Some(elems) = self.tuples.get(name) {
                    for elem in elems {
                        if let Some(node) = self.agg_dep(*elem) {
                            deps.push(node);
                        }
                    }
                }
            }
            AggKey::Struct(def) => {
                if let Some(fields) = self.tables.struct_fields.get(def) {
                    for (_, _, ty) in fields {
                        if let Some((pr, pc)) =
                            ty::physical_matrix_dims(self.cx, self.tables, *def, *ty)
                        {
                            if let Some((elem, _, _)) = self.matrix_parts(*ty) {
                                deps.push(AggKey::Matrix(elem.0, pr, pc));
                                continue;
                            }
                        }
                        if let Some(node) = self.agg_dep(*ty) {
                            deps.push(node);
                        }
                    }
                }
            }
            AggKey::StructInstance(index) => {
                if let Some(inst) = self.struct_instances.get(*index) {
                    for ty in &inst.fields {
                        if let Some(node) = self.agg_dep(*ty) {
                            deps.push(node);
                        }
                    }
                }
            }
            AggKey::Optional(inner) => {
                if let Some(node) = self.agg_dep(TyId(*inner)) {
                    deps.push(node);
                }
            }
            AggKey::Result(ok, err) => {
                for id in [*ok, *err] {
                    if let Some(node) = self.agg_dep(TyId(id)) {
                        deps.push(node);
                    }
                }
            }
            // User-defined enum payloads (G07 core): every payload field
            // type must be emitted first. By-value cycles are cut by the
            // shared `on_stack` guard, like recursive structs.
            AggKey::Enum(def) => {
                for payload in ty::enum_payload_tys(
                    self.tables,
                    self.cx,
                    *def,
                    &ty::GenericArgs::types_only(vec![]),
                ) {
                    for ty in payload {
                        if let Some(node) = self.agg_dep(ty) {
                            deps.push(node);
                        }
                    }
                }
            }
            AggKey::EnumInstance(index) => {
                if let Some(inst) = self.struct_instances.get(*index) {
                    for payload in ty::enum_payload_tys(
                        self.tables,
                        self.cx,
                        inst.def,
                        &ty::GenericArgs {
                            types: inst.substs.clone(),
                            consts: inst.consts.clone(),
                        },
                    ) {
                        for ty in payload {
                            if let Some(node) = self.agg_dep(ty) {
                                deps.push(node);
                            }
                        }
                    }
                }
            }
            AggKey::Slice(elem) | AggKey::OwnedSlice(elem) | AggKey::Range(elem) => {
                if let Some(node) = self.agg_dep(TyId(*elem)) {
                    deps.push(node);
                }
            }
            AggKey::Class(def) => {
                if let Some(layout) = self.tables.class_layout.get(def) {
                    for field in layout {
                        if let Some(node) = self.agg_dep(field.ty) {
                            deps.push(node);
                        }
                    }
                }
            }
            AggKey::ClassInstance(index) => {
                if let Some(inst) = self.struct_instances.get(*index) {
                    for ty in &inst.fields {
                        if let Some(node) = self.agg_dep(*ty) {
                            deps.push(node);
                        }
                    }
                }
            }
        }
        deps
    }

    /// The D2 alignment of a `vec`/`mat`/`simd` element run (Phase 30 rev 5):
    /// `min(next_power_of_2(elem_size · lanes), 16)`.
    fn vector_like_align(&self, elem: u32, lanes: u64) -> u32 {
        let size = self.layout_of(TyId(elem)).0;
        let total = size.saturating_mul(lanes.min(u32::MAX as u64) as u32);
        total
            .max(1)
            .checked_next_power_of_two()
            .unwrap_or(u32::MAX)
            .min(16)
    }

    /// Emits a single aggregate typedef. The body text is unchanged from the
    /// fixed passes; only the ordering is now dependency-driven.
    pub(crate) fn emit_agg(&mut self, key: &AggKey) {
        match key {
            AggKey::Vector(elem, n) => {
                let cty = self.c_type(TyId(*elem));
                // Phase 30 rev 5 (D2): the C struct must carry the layout's
                // alignment so its `sizeof` matches `size_of` (and the LLVM
                // `<N x T>`), not `N · sizeof(T)`.
                let align = self.vector_like_align(*elem, (*n).max(1) as u64);
                let _ = writeln!(
                    self.out,
                    "typedef struct {{ _Alignas({align}) {cty} f[{n}]; }} tn_vec_{elem}_{n};"
                );
            }
            AggKey::Matrix(elem, r, c) => {
                let cty = self.c_type(TyId(*elem));
                let lanes = (*r).max(1) as u64 * (*c).max(1) as u64;
                let align = self.vector_like_align(*elem, lanes);
                let _ = writeln!(
                    self.out,
                    "typedef struct {{ _Alignas({align}) {cty} f[{c}][{r}]; }} tn_mat_{elem}_{r}_{c};"
                );
            }
            AggKey::Simd(elem, n) => {
                let cty = self.c_type(TyId(*elem));
                let align = self.vector_like_align(*elem, (*n).max(1) as u64);
                let _ = writeln!(
                    self.out,
                    "typedef struct {{ _Alignas({align}) {cty} f[{n}]; }} tn_simd_{elem}_{n};"
                );
            }
            AggKey::Mask(n) => {
                let _ = writeln!(
                    self.out,
                    "typedef struct {{ uint8_t f[{n}]; }} tn_mask_{n};"
                );
            }
            AggKey::Array(elem, n) => {
                // Phase 54 §2.9 item 1: a fixed array is a C struct wrapping the
                // elements, so it has value semantics (assignment, pass/return) —
                // the same shape `tn_vec_`/`tn_simd_`/`tn_mask_` use. Array sites
                // read elements through `.f[…]`.
                let name = format!("tn_arr_{elem}_{n}");
                let cty = self.c_type(TyId(*elem));
                let count = (*n).max(1);
                let _ = writeln!(self.out, "typedef struct {{ {cty} f[{count}]; }} {name};");
            }
            AggKey::Tuple(name) => {
                if let Some(elems) = self.tuples.get(name).cloned() {
                    let _ = writeln!(self.out, "typedef struct {{");
                    for (index, elem) in elems.iter().enumerate() {
                        let decl = self.c_declarator(*elem, &format!("f{index}"));
                        let _ = writeln!(self.out, "    {decl};");
                    }
                    if elems.is_empty() {
                        let _ = writeln!(self.out, "    uint8_t __empty;");
                    }
                    let _ = writeln!(self.out, "}} {name};");
                }
            }
            AggKey::Struct(def) => self.emit_struct_agg(*def),
            AggKey::StructInstance(index) => {
                if let Some(inst) = self.struct_instances.get(*index) {
                    let name = format!("tn_s{}_{}", inst.def.0, index);
                    // Phase 32 §5.3 / P32.5.1: a generic instance honors its
                    // declaration's `@repr(packed)` and `@align(N)` exactly like
                    // a non-generic struct (`emit_struct_agg`), so its C
                    // `sizeof`/alignment match `size_of`.
                    let packed = self.tables.struct_packed.contains(&inst.def);
                    let attr = if packed {
                        "__attribute__((packed)) "
                    } else {
                        ""
                    };
                    let _ = writeln!(self.out, "typedef struct {attr}{name} {{");
                    let align = self.tables.struct_align.get(&inst.def).copied();
                    for (field, ty) in inst.fields.iter().enumerate() {
                        let decl = self.c_declarator(*ty, &format!("f{field}"));
                        let a = match align {
                            Some(n) if field == 0 => format!("_Alignas({n}) "),
                            _ => String::new(),
                        };
                        let _ = writeln!(self.out, "    {a}{decl};");
                    }
                    if inst.fields.is_empty() {
                        let _ = writeln!(self.out, "    uint8_t __empty;");
                    }
                    let _ = writeln!(self.out, "}} {name};");
                }
            }
            AggKey::Optional(inner) => {
                let name = format!("tn_opt_{inner}");
                let value = self.c_declarator(TyId(*inner), "value");
                let _ = writeln!(
                    self.out,
                    "typedef struct {{ uint8_t present; {value}; }} {name};"
                );
            }
            AggKey::Result(ok, err) => {
                let name = format!("tn_res_{ok}_{err}");
                let ok_decl = self.payload_declarator(TyId(*ok), "ok");
                let err_decl = self.payload_declarator(TyId(*err), "err");
                let _ = writeln!(
                    self.out,
                    "typedef struct {{ uint8_t is_ok; {ok_decl}; {err_decl}; }} {name};"
                );
            }
            AggKey::Enum(def) => self.emit_enum_agg(*def, &ty::GenericArgs::types_only(vec![])),
            AggKey::EnumInstance(index) => {
                if let Some(inst) = self.struct_instances.get(*index) {
                    let (def, substs) = (
                        inst.def,
                        ty::GenericArgs {
                            types: inst.substs.clone(),
                            consts: inst.consts.clone(),
                        },
                    );
                    self.emit_enum_agg(def, &substs);
                }
            }
            AggKey::Slice(elem) => {
                let name = format!("tn_slice_{elem}");
                let ptr = self.c_declarator(TyId(*elem), "*ptr");
                let _ = writeln!(self.out, "typedef struct {{ {ptr}; int64_t len; }} {name};");
            }
            AggKey::OwnedSlice(elem) => {
                let name = format!("tn_oslice_{elem}");
                let ptr = self.c_declarator(TyId(*elem), "*ptr");
                let _ = writeln!(self.out, "typedef struct {{ {ptr}; int64_t len; }} {name};");
            }
            AggKey::Range(inner) => {
                let name = format!("tn_range_{inner}");
                let start = self.c_declarator(TyId(*inner), "start");
                let end = self.c_declarator(TyId(*inner), "end");
                let _ = writeln!(self.out, "typedef struct {{ {start}; {end}; }} {name};");
            }
            AggKey::Class(def) => self.emit_class_agg(*def),
            AggKey::ClassInstance(index) => self.emit_class_instance_agg(*index),
        }
    }

    /// The aggregate node for an enum type (G07 core): the definition for a
    /// plain enum, the `struct_instances` entry for a generic instantiation
    /// (recorded during checking like generic structs).
    pub(crate) fn agg_enum(&self, def: DefId, substs: &ty::GenericArgs) -> Option<AggKey> {
        if substs.types.is_empty() && substs.consts.is_empty() {
            return Some(AggKey::Enum(def));
        }
        self.enum_instance_index(def, substs)
            .map(AggKey::EnumInstance)
    }

    /// Index of the generic enum instantiation in `struct_instances`
    /// (G07 core).
    pub(crate) fn enum_instance_index(
        &self,
        def: DefId,
        substs: &ty::GenericArgs,
    ) -> Option<usize> {
        let resolved: Vec<TyId> = substs.types.iter().map(|t| self.cx.resolve(*t)).collect();
        self.struct_instances.iter().position(|inst| {
            inst.def == def
                && inst.consts == substs.consts
                && inst.substs.len() == resolved.len()
                && inst
                    .substs
                    .iter()
                    .zip(&resolved)
                    .all(|(a, b)| self.cx.resolve(*a) == *b)
        })
    }

    /// The C typedef name of an enum: `tn_enum_<def>`, or
    /// `tn_enum_<def>_<index>` for a generic instantiation (G07 core,
    /// mirroring `tn_s<def>_<index>`). A missing instantiation is loud
    /// (E0701) rather than silently misnamed.
    pub(crate) fn enum_type_name(&self, def: DefId, substs: &ty::GenericArgs) -> String {
        if substs.types.is_empty() && substs.consts.is_empty() {
            return format!("tn_enum_{}", def.0);
        }
        match self.enum_instance_index(def, substs) {
            Some(index) => format!("tn_enum_{}_{}", def.0, index),
            None => {
                self.unsupported.borrow_mut().insert(format!(
                    "generic enum {} (unrecorded instantiation)",
                    self.defs.get(def).name.as_ref()
                ));
                format!("tn_enum_{}_missing", def.0)
            }
        }
    }

    /// Emits one user-defined enum typedef: `{ int32_t tag; union { … } }`
    /// (G07 core). Union members (`.v<lexical>`) exist only for
    /// payload-carrying variants; each holds that variant's fields
    /// (`.f<i>`). Fieldless variants are tag-only, and an all-fieldless
    /// enum is tag-only with no union.
    pub(crate) fn emit_enum_agg(&mut self, def: DefId, substs: &ty::GenericArgs) {
        let name = self.enum_type_name(def, substs);
        // Phase 46/Phase 49 §3.2: a fieldless enum with an explicit integer
        // representation is stored as that integer (a plain typedef), not the
        // canonical `tag`+payload aggregate.
        if let Some(repr) = ty::enum_repr(self.tables, def) {
            let repr = self.c_type(repr);
            let _ = writeln!(self.out, "typedef {repr} {name};");
            return;
        }
        let payloads = ty::enum_payload_tys(self.tables, self.cx, def, substs);
        let mut members = String::new();
        for (index, payload) in payloads.iter().enumerate() {
            if payload.is_empty() {
                continue;
            }
            members.push_str("struct { ");
            for (field, ty) in payload.iter().enumerate() {
                let decl = self.c_declarator(*ty, &format!("f{field}"));
                let _ = write!(members, "{decl}; ");
            }
            let _ = write!(members, "}} v{index}; ");
        }
        if members.is_empty() {
            let _ = writeln!(self.out, "typedef struct {{ int32_t tag; }} {name};");
        } else {
            let _ = writeln!(
                self.out,
                "typedef struct {{ int32_t tag; union {{ {members} }} payload; }} {name};"
            );
        }
    }

    pub(crate) fn emit_prelude(&mut self) {
        self.out.push_str(
            "#if defined(__linux__) && !defined(_GNU_SOURCE)\n\
             #define _GNU_SOURCE 1\n\
             #endif\n\
             #include <stdint.h>\n\
             #include <stdio.h>\n\
             #include <stdlib.h>\n\
             #include <string.h>\n\n\
             typedef struct { const char* ptr; int64_t len; } tn_string;\n\
             typedef struct { void* fn; void* env; } tn_closure;\n\
             typedef struct { void* data; void* itable; } tn_iface;\n\
             typedef struct tn_typeinfo {\n\
                 int64_t id;\n\
                 int64_t size;\n\
                 int64_t alignment;\n\
                 int64_t flags;\n\
                 void (*move_fn)(void* dst, void* src);\n\
                 void (*drop_fn)(void* value);\n\
             } tn_typeinfo;\n\n\
             typedef struct tn_attr_arg { tn_string name; int64_t kind; union { int64_t i; tn_string s; } v; } tn_attr_arg;\n\
             typedef struct tn_attribute { tn_string path; int64_t arg_count; const tn_attr_arg* args; } tn_attribute;\n\n\
             typedef struct tn_reflection {\n\
                 int64_t field_count;\n\
                 const tn_string* field_names;\n\
                 const tn_typeinfo** field_types;\n\
                 int64_t attr_count;\n\
                 const tn_attribute* attrs;\n\
             } tn_reflection;\n\n\
             \n",
        );
        self.out.push_str(runtime_c::GC_RUNTIME);
        // CR-runtime-c-13: the shared wrappers (`tn_alloc`, `tn_alloc_desc`, `tn_dealloc`, `tn_*_to_str`)
        // live in `runtime_c::STD_WRAPPERS`; this backend links them `static`.
        self.out.push_str("\n#define TN_LINK static\n");
        self.out.push_str(runtime_c::STD_WRAPPERS);
        self.out.push_str("#undef TN_LINK\n");
        // Phase 44 §24: the C backend is frozen and does not forward a declared
        // global allocator (the driver refuses the declaration there); the
        // facade's accessors stay null, so `DefaultAllocator` uses the runtime
        // default exactly as before.
        self.out.push_str(
            "\nvoid* tn_global_allocator_context(void) { return 0; }\n\
             void* tn_global_allocator_itable(void) { return 0; }\n",
        );
        // Phase 44 §26: the frozen C backend carries no scope table.
        self.out.push_str(
            "\nvoid* tn_scope_table_ptr(void) { return 0; }\n\
             long long tn_scope_table_len(void) { return 0; }\n",
        );
        self.out.push_str(
            "\n\
             static tn_string tn_string_clone(tn_string s) { char* p = tn_string_bytes(s.len); memcpy(p, s.ptr, (size_t)s.len); return (tn_string){ p, s.len }; }\n\
                 static tn_string tn_concat_str(const char* a, int64_t al, const char* b, int64_t bl) {\n\
                     int64_t n = al + bl;\n\
                     char* p = tn_string_bytes(n);\n\
                     if (al > 0) memcpy(p, a, (size_t)al);\n\
                     if (bl > 0) memcpy(p + al, b, (size_t)bl);\n\
                     tn_string r; r.ptr = p; r.len = n; return r;\n\
                 }\n\
                 static uint8_t tn_string_eq(tn_string a, tn_string b) { return a.len == b.len && (a.len == 0 || memcmp(a.ptr, b.ptr, (size_t)a.len) == 0); }\n\n",
        );
    }

    pub(crate) fn emit_prototypes(&mut self, mir: &Mir) {
        for body in &mir.bodies {
            let mut params: Vec<String> = Vec::new();
            if body.has_env {
                params.push("void* env".to_string());
            }
            params.extend(
                body.locals
                    .iter()
                    .take(body.arg_count)
                    .map(|l| self.param_decl(l)),
            );
            let params = if params.is_empty() {
                "void".to_string()
            } else {
                params.join(", ")
            };
            let decl = self.c_declarator(body.ret, &format!("{}({})", body.name, params));
            let _ = writeln!(self.out, "static {decl};");
        }
        self.out.push('\n');
    }

    /// Emits `extern` declarations for bodyless `extern(ABI)` imports
    /// (Phase 49 §2.2). Calls are already routed through the linker symbol by
    /// MIR; this provides the C prototype so the call type-checks and links.
    ///
    /// SPEC-GAP (Phase 49): an `extern(native)` import is emitted with the C
    /// ABI here. `extern(native)` is a distinct ABI (§1/§5) whose
    /// `NativeAbiKey`/epoch metadata (E4913/E4914) is not implemented, so a
    /// native import is *not* ABI-verified by this path.
    pub(crate) fn emit_extern_prototypes(&mut self) {
        let imports: Vec<(String, TyId, Vec<TyId>)> = self
            .tables
            .extern_fns
            .values()
            .filter(|info| info.is_import)
            .map(|info| (info.symbol.clone(), info.ret, info.params.clone()))
            .collect();
        if imports.is_empty() {
            return;
        }
        for (symbol, ret, params) in imports {
            let params: Vec<String> = params.iter().map(|ty| self.c_type(*ty)).collect();
            let params = if params.is_empty() {
                "void".to_string()
            } else {
                params.join(", ")
            };
            // A function-pointer return nests into the declarator.
            let decl = self.c_declarator(ret, &format!("{symbol}({params})"));
            let _ = writeln!(self.out, "extern {decl};");
        }
        self.out.push('\n');
    }

    /// Emits `extern` declarations for `extern(ABI) let` foreign globals
    /// (Phase 49 §2.7). The storage is foreign-owned; the declaration gives the
    /// C compiler the external symbol's type so loads/stores type-check and
    /// link against the provider.
    pub(crate) fn emit_extern_global_decls(&mut self) {
        let globals: Vec<(String, TyId)> = self
            .tables
            .extern_globals
            .values()
            .map(|info| (info.symbol.clone(), info.ty))
            .collect();
        if globals.is_empty() {
            return;
        }
        for (symbol, ty) in globals {
            let decl = self.c_declarator(ty, &symbol);
            let _ = writeln!(self.out, "extern {decl};");
        }
        self.out.push('\n');
    }

    /// Collects resolved types that need a generated `tn_move_<T>` helper: the
    /// move of a `Movable` but not `TriviallyRelocatable` type is field-wise
    /// (Phase 37, design §38).
    pub(crate) fn collect_move_helpers(&mut self, mir: &Mir) {
        let mut roots: Vec<TyId> = Vec::new();
        for body in &mir.bodies {
            for block in &body.blocks {
                for stmt in &block.stmts {
                    if let Stmt::Assign(_, Rvalue::Relocate { of, .. }) = stmt {
                        roots.push(*of);
                    }
                }
            }
        }
        for ty in roots {
            self.add_move_helper(ty);
        }
    }

    /// Collects element types of element-aware `move_range`/`relocate_range`
    /// needing a generated `tn_move_range_<T>` loop helper (Phase 37 inc 3).
    /// The per-element `tn_move_<T>` is registered via the shared machinery.
    pub(crate) fn collect_range_move_helpers(&mut self, mir: &Mir) {
        let mut roots: Vec<TyId> = Vec::new();
        for body in &mir.bodies {
            for block in &body.blocks {
                for stmt in &block.stmts {
                    if let Stmt::Assign(_, Rvalue::MemCopy { elem: Some(e), .. }) = stmt {
                        roots.push(*e);
                    }
                }
            }
        }
        for ty in roots {
            let resolved = self.cx.resolve(ty);
            if !self.range_move_needs_helper(resolved) {
                continue;
            }
            self.add_move_helper(resolved);
            self.range_move_helpers.insert(resolved);
        }
    }

    /// Whether an element type needs a per-element range helper: movable but not
    /// trivially relocatable, with a positive inline size.
    pub(crate) fn range_move_needs_helper(&self, resolved: TyId) -> bool {
        let (size, _) = self.layout_of(resolved);
        if size == 0 {
            return false;
        }
        let info = ty::derive_relocation_of(self.cx, self.tables, self.struct_instances, resolved);
        info.movable && !info.trivially_relocatable
    }

    pub(crate) fn emit_range_move_helpers(&mut self) {
        if self.range_move_helpers.is_empty() {
            return;
        }
        let helpers: Vec<TyId> = self.range_move_helpers.iter().copied().collect();
        for ty in &helpers {
            let _ = writeln!(
                self.out,
                "static void tn_move_range_{}(void* dst, const void* src, size_t bytes);",
                ty.0
            );
        }
        self.out.push('\n');
        for ty in &helpers {
            let (size, _) = self.layout_of(*ty);
            let _ = writeln!(
                self.out,
                "static void tn_move_range_{}(void* dst, const void* src, size_t bytes) {{",
                ty.0
            );
            self.out.push_str("    char* d = (char*)dst;\n");
            self.out.push_str("    char* s = (char*)src;\n");
            let _ = writeln!(self.out, "    size_t n = bytes / (size_t){size};");
            // Overlap-safe (memmove semantics): when the destination is above
            // the source, move elements backward.
            self.out.push_str("    if (d > s) {\n");
            let _ = writeln!(
                self.out,
                "        for (size_t i = n; i > 0; i--) tn_move_{}((void*)(d + (i - 1) * {size}), (void*)(s + (i - 1) * {size}));",
                ty.0
            );
            self.out.push_str("    } else {\n");
            let _ = writeln!(
                self.out,
                "        for (size_t i = 0; i < n; i++) tn_move_{}((void*)(d + i * {size}), (void*)(s + i * {size}));",
                ty.0
            );
            self.out.push_str("    }\n}\n");
        }
    }

    /// Registers `ty` (and its non-trivial movable fields) for move glue.
    pub(crate) fn add_move_helper(&mut self, ty: TyId) {
        let resolved = self.cx.resolve(ty);
        if !self.needs_move_helper(resolved) {
            return;
        }
        if !self.move_helpers.insert(resolved) {
            return;
        }
        match self.cx.kind(resolved).clone() {
            TyKind::Struct(_, _) => {
                let fields =
                    ty::type_fields_of(self.cx, self.tables, self.struct_instances, resolved);
                for (_, field) in fields {
                    self.add_move_helper(field);
                }
            }
            TyKind::Tuple(elems) => {
                for elem in elems {
                    self.add_move_helper(elem);
                }
            }
            TyKind::Array(elem, _)
            | TyKind::Optional(elem)
            | TyKind::Range(elem, _)
            | TyKind::RangeTo(elem, _)
            | TyKind::RangeFrom(elem) => {
                self.add_move_helper(elem);
            }
            TyKind::Result(ok, err) => {
                self.add_move_helper(ok);
                self.add_move_helper(err);
            }
            // An enum's inline representation includes its per-variant payloads
            // (G21): register nested non-trivial movable payloads.
            TyKind::Enum(def, substs) => {
                for payload in ty::enum_payload_tys(self.tables, self.cx, def, &substs) {
                    for field in payload {
                        self.add_move_helper(field);
                    }
                }
            }
            TyKind::Distinct(def) => {
                if let Some(base) = self.tables.distinct_base.get(&def).copied() {
                    self.add_move_helper(base);
                }
            }
            // An access-qualified pack element is ABI-equal to its inner type, so
            // it needs the same move glue as the element it wraps.
            TyKind::PackElement(inner, _) => {
                self.add_move_helper(inner);
            }
            _ => {}
        }
    }

    /// Whether `ty` has a non-trivial move worth a generated helper: movable but
    /// not trivially relocatable (Phase 37, design §38). Enums are included;
    /// their tag+payload representation is part of the inline representation
    /// (G21).
    pub(crate) fn needs_move_helper(&self, ty: TyId) -> bool {
        let resolved = self.cx.resolve(ty);
        let info = ty::derive_relocation_of(self.cx, self.tables, self.struct_instances, resolved);
        info.movable && !info.trivially_relocatable
    }

    pub(crate) fn emit_move_helpers(&mut self) {
        if self.move_helpers.is_empty() {
            return;
        }
        let helpers: Vec<TyId> = self.move_helpers.iter().copied().collect();
        for ty in &helpers {
            let _ = writeln!(
                self.out,
                "static void tn_move_{}(void* dst, void* src);",
                ty.0
            );
        }
        self.out.push('\n');
        for ty in &helpers {
            self.emit_move_helper(*ty);
        }
    }

    pub(crate) fn emit_move_helper(&mut self, ty: TyId) {
        let resolved = self.cx.resolve(ty);
        let cty = self.c_type(resolved);
        let _ = writeln!(
            self.out,
            "static void tn_move_{}(void* dst, void* src) {{",
            resolved.0
        );
        match self.cx.kind(resolved).clone() {
            TyKind::Struct(_, _) => {
                let fields =
                    ty::type_fields_of(self.cx, self.tables, self.struct_instances, resolved);
                for (index, (_, field)) in fields.into_iter().enumerate() {
                    self.emit_move_component(
                        field,
                        &format!("(({cty}*)dst)->f{index}"),
                        &format!("(({cty}*)src)->f{index}"),
                    );
                }
            }
            TyKind::Tuple(elems) => {
                for (index, elem) in elems.iter().enumerate() {
                    self.emit_move_component(
                        *elem,
                        &format!("(({cty}*)dst)->f{index}"),
                        &format!("(({cty}*)src)->f{index}"),
                    );
                }
            }
            TyKind::Array(elem, n) => {
                if ty::const_generic::as_usize(&n).unwrap_or(0) > 0 {
                    let _ = writeln!(
                        self.out,
                        "    for (int64_t __mi = 0; __mi < {n}; __mi++) {{"
                    );
                    self.emit_move_component(
                        elem,
                        &format!("(({cty}*)dst)[__mi]"),
                        &format!("(({cty}*)src)[__mi]"),
                    );
                    self.out.push_str("    }\n");
                }
            }
            TyKind::Optional(inner) => {
                let _ = writeln!(
                    self.out,
                    "    (({cty}*)dst)->present = (({cty}*)src)->present;"
                );
                let _ = writeln!(self.out, "    if ((({cty}*)src)->present) {{");
                self.emit_move_component(
                    inner,
                    &format!("(({cty}*)dst)->value"),
                    &format!("(({cty}*)src)->value"),
                );
                self.out.push_str("    }\n");
            }
            TyKind::Result(ok, err) => {
                let _ = writeln!(self.out, "    (({cty}*)dst)->is_ok = (({cty}*)src)->is_ok;");
                let _ = writeln!(self.out, "    if ((({cty}*)src)->is_ok) {{");
                self.emit_move_component(
                    ok,
                    &format!("(({cty}*)dst)->ok"),
                    &format!("(({cty}*)src)->ok"),
                );
                self.out.push_str("    } else {\n");
                self.emit_move_component(
                    err,
                    &format!("(({cty}*)dst)->err"),
                    &format!("(({cty}*)src)->err"),
                );
                self.out.push_str("    }\n");
            }
            // A user-defined enum moves its tag, then dispatches on it to move
            // the active variant's payload fields — the inline representation a
            // field-wise move must cover (G21). Mirrors the drop/trace arms.
            TyKind::Enum(def, substs) => {
                let payloads = ty::enum_payload_tys(self.tables, self.cx, def, &substs);
                let _ = writeln!(self.out, "    (({cty}*)dst)->tag = (({cty}*)src)->tag;");
                if !payloads.is_empty() {
                    let _ = writeln!(self.out, "    switch ((({cty}*)src)->tag) {{");
                    for (index, payload) in payloads.iter().enumerate() {
                        let _ = writeln!(self.out, "    case {index}: {{");
                        for (field, ty) in payload.iter().enumerate() {
                            self.emit_move_component(
                                *ty,
                                &format!("(({cty}*)dst)->payload.v{index}.f{field}"),
                                &format!("(({cty}*)src)->payload.v{index}.f{field}"),
                            );
                        }
                        self.out.push_str("        break;\n    }\n");
                    }
                    self.out.push_str("    default: break;\n    }\n");
                }
            }
            TyKind::Range(inner, _) | TyKind::RangeTo(inner, _) | TyKind::RangeFrom(inner) => {
                self.emit_move_component(
                    inner,
                    &format!("(({cty}*)dst)->start"),
                    &format!("(({cty}*)src)->start"),
                );
                self.emit_move_component(
                    inner,
                    &format!("(({cty}*)dst)->end"),
                    &format!("(({cty}*)src)->end"),
                );
            }
            TyKind::Distinct(def) => {
                if let Some(base) = self.tables.distinct_base.get(&def).copied() {
                    self.emit_move_component(
                        base,
                        &format!("(*({cty}*)dst)"),
                        &format!("(*({cty}*)src)"),
                    );
                } else {
                    let _ = writeln!(
                        self.out,
                        "    memmove((void*)dst, (const void*)src, sizeof({cty}));"
                    );
                }
            }
            // An access-qualified pack element is ABI-equal to its inner type;
            // move the wrapped element with its own glue.
            TyKind::PackElement(inner, _) => {
                self.emit_move_component(
                    inner,
                    &format!("(*({cty}*)dst)"),
                    &format!("(*({cty}*)src)"),
                );
            }
            _ => {
                let _ = writeln!(
                    self.out,
                    "    memmove((void*)dst, (const void*)src, sizeof({cty}));"
                );
            }
        }
        self.out.push_str("}\n\n");
    }

    /// Emits the move of one inline component: bytewise when trivially
    /// relocatable, else a call to the component's generated move helper.
    pub(crate) fn emit_move_component(&mut self, ty: TyId, dst: &str, src: &str) {
        let resolved = self.cx.resolve(ty);
        if ty::derive_relocation_of(self.cx, self.tables, self.struct_instances, resolved)
            .trivially_relocatable
            || !self.move_helpers.contains(&resolved)
        {
            let cty = self.c_type(resolved);
            let _ = writeln!(
                self.out,
                "    memmove((void*)&({dst}), (const void*)&({src}), sizeof({cty}));"
            );
        } else {
            let _ = writeln!(
                self.out,
                "    tn_move_{}((void*)&({dst}), (void*)&({src}));",
                resolved.0
            );
        }
    }

    /// Collects resolved types whose runtime `TypeInfo` descriptor is requested
    /// (`Rvalue::TypeInfo`, Phase 38). Descriptors are emitted on demand only.
    pub(crate) fn collect_typeinfos(&mut self, mir: &Mir) {
        let mut roots: Vec<TyId> = Vec::new();
        for body in &mir.bodies {
            for block in &body.blocks {
                for stmt in &block.stmts {
                    if let Stmt::Assign(_, Rvalue::TypeInfo { of, .. }) = stmt {
                        roots.push(*of);
                    }
                }
            }
        }
        for ty in roots {
            self.add_typeinfo(ty);
        }
    }

    /// Registers `ty` for descriptor emission, pulling in the Phase 37 move
    /// helper and a generated drop helper when the type needs them.
    pub(crate) fn add_typeinfo(&mut self, ty: TyId) {
        let resolved = self.cx.resolve(ty);
        if !self.typeinfos.insert(resolved) {
            return;
        }
        if self.needs_move_helper(resolved) {
            self.add_move_helper(resolved);
        }
        if ty::needs_drop_of(self.cx, self.tables, self.struct_instances, resolved) {
            self.add_drop_helper(resolved);
        }
    }

    /// Registers `ty` for generated drop glue. The emitted body inlines the
    /// recursive field drops, so no nested helpers are needed.
    pub(crate) fn add_drop_helper(&mut self, ty: TyId) {
        let resolved = self.cx.resolve(ty);
        self.drop_helpers.insert(resolved);
    }

    /// Emits the generated `tn_drop_<T>` helpers for droppable descriptor types.
    pub(crate) fn emit_drop_helpers(&mut self) {
        if self.drop_helpers.is_empty() {
            return;
        }
        let helpers: Vec<TyId> = self.drop_helpers.iter().copied().collect();
        for ty in &helpers {
            let resolved = self.cx.resolve(*ty);
            let cty = self.c_type(resolved);
            let _ = writeln!(
                self.out,
                "static void tn_drop_{}(void* value) {{",
                resolved.0
            );
            self.emit_drop_value(resolved, &format!("(*({cty}*)value)"), 0);
            self.out.push_str("}\n\n");
        }
    }

    /// Emits the deduplicated compact `tn_typeinfo_<T>` descriptors (Phase 38).
    pub(crate) fn emit_typeinfos(&mut self) {
        if self.typeinfos.is_empty() {
            return;
        }
        let infos: Vec<TyId> = self.typeinfos.iter().copied().collect();
        for ty in &infos {
            let resolved = self.cx.resolve(*ty);
            let (size, align) = self.layout_of(resolved);
            let flags =
                ty::typeinfo_flags_of(self.cx, self.tables, self.struct_instances, resolved);
            let move_fn = if self.move_helpers.contains(&resolved) {
                format!("tn_move_{}", resolved.0)
            } else {
                "0".to_string()
            };
            let drop_fn = if self.drop_helpers.contains(&resolved) {
                format!("tn_drop_{}", resolved.0)
            } else {
                "0".to_string()
            };
            let _ = writeln!(
                self.out,
                "static tn_typeinfo tn_typeinfo_{id} = {{ (int64_t){id}, (int64_t){size}, \
                 (int64_t){align}, (int64_t){flags}, {move_fn}, {drop_fn} }};",
                id = resolved.0
            );
        }
        self.out.push('\n');
    }

    /// Collects resolved `@reflect` types whose `ReflectionData` descriptor is
    /// requested (`Rvalue::Reflection`, Phase 38). Descriptors (and the field
    /// `TypeInfo`s they reference) are emitted on demand only.
    pub(crate) fn collect_reflections(&mut self, mir: &Mir) {
        let mut roots: Vec<TyId> = Vec::new();
        for body in &mir.bodies {
            for block in &body.blocks {
                for stmt in &block.stmts {
                    if let Stmt::Assign(_, Rvalue::Reflection { of, .. }) = stmt {
                        roots.push(*of);
                    }
                }
            }
        }
        for ty in roots {
            let resolved = self.cx.resolve(ty);
            if !self.reflections.insert(resolved) {
                continue;
            }
            let fields = ty::type_fields_of(self.cx, self.tables, self.struct_instances, resolved);
            for (_, field_ty) in fields {
                self.add_typeinfo(field_ty);
            }
        }
    }

    /// Emits the deduplicated `tn_reflection_<T>` descriptors (Phase 38): field
    /// names as `tn_string`s and pointers to the field `tn_typeinfo` globals.
    pub(crate) fn emit_reflections(&mut self) {
        if self.reflections.is_empty() {
            return;
        }
        let refls: Vec<TyId> = self.reflections.iter().copied().collect();
        for ty in &refls {
            let resolved = self.cx.resolve(*ty);
            let fields = ty::type_fields_of(self.cx, self.tables, self.struct_instances, resolved);
            let count = fields.len();
            let (names, types) = if count == 0 {
                ("0".to_string(), "0".to_string())
            } else {
                let names: Vec<String> = fields
                    .iter()
                    .map(|(name, _)| format!("{{ {}, {} }}", c_string_literal(name), name.len()))
                    .collect();
                let _ = writeln!(
                    self.out,
                    "static tn_string tn_reflection_names_{}[] = {{ {} }};",
                    resolved.0,
                    names.join(", ")
                );
                let types: Vec<String> = fields
                    .iter()
                    .map(|(_, field_ty)| format!("&tn_typeinfo_{}", self.cx.resolve(*field_ty).0))
                    .collect();
                let _ = writeln!(
                    self.out,
                    "static const tn_typeinfo* tn_reflection_types_{}[] = {{ {} }};",
                    resolved.0,
                    types.join(", ")
                );
                (
                    format!("tn_reflection_names_{}", resolved.0),
                    format!("tn_reflection_types_{}", resolved.0),
                )
            };
            // Phase 38 P38.2.15: the retained attributes, each with its encodable arguments.
            let retained = ty::retained_attrs_of(self.cx, self.tables, resolved);
            let attr_count = retained.len();
            let attrs = if retained.is_empty() {
                "0".to_string()
            } else {
                let mut records: Vec<String> = Vec::with_capacity(attr_count);
                for (k, attr) in retained.iter().enumerate() {
                    let args = if attr.args.is_empty() {
                        "0".to_string()
                    } else {
                        let values: Vec<String> = attr
                            .args
                            .iter()
                            .map(|arg| {
                                let (kind, value) = match &arg.value {
                                    ty::RetainedValue::Bool(b) => {
                                        (0, format!("{{ .i = {} }}", i64::from(*b)))
                                    }
                                    ty::RetainedValue::Int(v) => {
                                        (1, format!("{{ .i = {} }}", c_int64_literal(*v)))
                                    }
                                    ty::RetainedValue::Str(s) => (
                                        2,
                                        format!(
                                            "{{ .s = {{ {}, {} }} }}",
                                            c_string_literal(s),
                                            s.len()
                                        ),
                                    ),
                                };
                                format!(
                                    "{{ {{ {}, {} }}, {kind}, {value} }}",
                                    c_string_literal(&arg.name),
                                    arg.name.len()
                                )
                            })
                            .collect();
                        let name = format!("tn_reflection_args_{}_{k}", resolved.0);
                        let _ = writeln!(
                            self.out,
                            "static const tn_attr_arg {name}[] = {{ {} }};",
                            values.join(", ")
                        );
                        name
                    };
                    records.push(format!(
                        "{{ {{ {}, {} }}, (int64_t){}, {args} }}",
                        c_string_literal(&attr.path),
                        attr.path.len(),
                        attr.args.len()
                    ));
                }
                let _ = writeln!(
                    self.out,
                    "static const tn_attribute tn_reflection_attrs_{}[] = {{ {} }};",
                    resolved.0,
                    records.join(", ")
                );
                format!("tn_reflection_attrs_{}", resolved.0)
            };
            let _ = writeln!(
                self.out,
                "static tn_reflection tn_reflection_{id} = {{ (int64_t){count}, {names}, \
                 {types}, (int64_t){attr_count}, {attrs} }};",
                id = resolved.0
            );
        }
        self.out.push('\n');
    }
}

/// A C `int64_t` constant expression for `value` (`i64::MIN` has no literal form).
fn c_int64_literal(value: i64) -> String {
    if value == i64::MIN {
        "(-9223372036854775807LL - 1)".to_string()
    } else {
        format!("{value}LL")
    }
}
