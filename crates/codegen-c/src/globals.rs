//! C backend globals and slice-descriptor emission (moved from `lib.rs`).

use super::*;

impl Generator<'_> {
    /// Emits module-level storage for top-level `let` globals (Phase 45). Each
    /// global is a static initialized from its folded compile-time value.
    pub(crate) fn emit_globals(&mut self) {
        let mut defs: Vec<DefId> = self.tables.global_values.keys().copied().collect();
        defs.sort_by_key(|d| d.0);
        if defs.is_empty() {
            return;
        }
        for def in defs {
            let Some(ty) = self.tables.global_tys.get(&def).copied() else {
                continue;
            };
            let Some(value) = self.tables.global_values.get(&def).cloned() else {
                continue;
            };
            let symbol = self.global_name(def);
            let decl = self.c_declarator(ty, &symbol);
            let init = self.global_init_expr(&value, ty, &symbol, "");
            let _ = writeln!(self.out, "static {decl} = {init};");
            // A18-03: a global whose type has managed slots also gets a precise
            // trace + descriptor, registered as a GC root by `main`.
            if self.has_traced_slots(ty) {
                self.emit_storage_trace(ty, &symbol, "global");
            }
        }
        self.out.push('\n');
    }

    /// Emits one persistent module-level static per local `static let` instance
    /// (Phase 45). Statics are discovered from MIR so each substitution of a
    /// generic function yields its own storage; the folded initial value comes
    /// from the declaration's `LocalStaticDefId`.
    pub(crate) fn emit_statics(&mut self, mir: &Mir) {
        let statics = collect_local_statics(mir);
        if statics.is_empty() {
            return;
        }
        for (name, id) in statics {
            let Some(value) = self.tables.local_static_values.get(&id.def).cloned() else {
                continue;
            };
            let decl = self.c_declarator(id.ty, &name);
            let init = self.global_init_expr(&value, id.ty, &name, "");
            let _ = writeln!(self.out, "static {decl} = {init};");
            if self.has_traced_slots(id.ty) {
                self.emit_storage_trace(id.ty, &name, "static");
            }
        }
        self.out.push('\n');
    }

    /// The `tn_gc_add_root` statements a generated `main` runs before its first
    /// allocation (A18-03): one per global/`static let` whose type has managed
    /// slots, reusing the descriptor emitted by [`emit_storage_trace`].
    pub(crate) fn storage_root_setup(&self, mir: &Mir) -> String {
        let mut setup = String::new();
        let mut defs: Vec<DefId> = self.tables.global_values.keys().copied().collect();
        defs.sort_by_key(|d| d.0);
        for def in defs {
            let Some(ty) = self.tables.global_tys.get(&def).copied() else {
                continue;
            };
            if !self.has_traced_slots(ty) {
                continue;
            }
            let symbol = self.global_name(def);
            let _ = write!(
                setup,
                "tn_gc_add_root(&{symbol}, sizeof({symbol}), &tn_desc_global_{symbol}); "
            );
        }
        for (name, id) in collect_local_statics(mir) {
            if !self.has_traced_slots(id.ty) {
                continue;
            }
            let _ = write!(
                setup,
                "tn_gc_add_root(&{name}, sizeof({name}), &tn_desc_static_{name}); "
            );
        }
        setup
    }

    /// Folded initial value of one piece of program storage (Phase 45).
    /// `symbol` is the storage's C symbol and `path` identifies this value
    /// within it (empty at the root); slice-shaped contents intern a private
    /// element buffer named `{symbol}_b{path}`, emitted into `out` just
    /// before the storage line that references it (increment 8). Takes
    /// `&mut self` only for those buffer declarations.
    pub(crate) fn global_init_expr(
        &mut self,
        value: &ty::ConstVal,
        ty: TyId,
        symbol: &str,
        path: &str,
    ) -> String {
        match value {
            ty::ConstVal::Int(n) => format!("(({}){})", self.c_type(ty), n),
            ty::ConstVal::Float(v) => format!("(({}){})", self.c_type(ty), v),
            ty::ConstVal::Bool(b) => format!("((uint8_t){})", u8::from(*b)),
            ty::ConstVal::Char(c) => format!("((uint32_t){})", *c as u32),
            ty::ConstVal::Str(s) => format!(
                "((tn_string){{ (const char*){}, (int64_t){} }})",
                c_string_literal(s),
                s.len()
            ),
            // Folded struct/tuple/slice contents (Phase 45 increment 8):
            // positional brace initializers over the existing typedefs,
            // with compound literals for nested strings (accepted at file
            // scope by the C11 toolchain the backends target).
            ty::ConstVal::Aggregate(elems) => self.aggregate_init_expr(elems, ty, symbol, path),
            // `undefined`: materialized as zero-filled storage (Phase 45).
            ty::ConstVal::Undef => self.zero_init_expr(ty),
        }
    }

    /// Emitted contents of one folded aggregate value (Phase 45 increment
    /// 8). Elements are placed positionally against the storage type's
    /// fields / tuple elements; `distinct` unwraps to its base; a
    /// slice-shaped node emits its private element buffer first.
    pub(crate) fn aggregate_init_expr(
        &mut self,
        elems: &[ty::ConstVal],
        ty: TyId,
        symbol: &str,
        path: &str,
    ) -> String {
        let resolved = self.cx.resolve(ty);
        match self.cx.kind(resolved).clone() {
            TyKind::Distinct(def) => match self.tables.distinct_base.get(&def) {
                Some(base) => self.aggregate_init_expr(elems, *base, symbol, path),
                None => self.zero_init_expr(ty),
            },
            TyKind::Struct(_, _) => {
                let fields =
                    ty::type_fields_of(self.cx, self.tables, self.struct_instances, resolved);
                if fields.len() != elems.len() {
                    return self.zero_init_expr(ty);
                }
                let parts: Vec<String> = fields
                    .iter()
                    .zip(elems)
                    .enumerate()
                    .map(|(i, ((_, fty), value))| {
                        self.global_init_expr(value, *fty, symbol, &format!("{path}_{i}"))
                    })
                    .collect();
                format!("{{ {} }}", parts.join(", "))
            }
            TyKind::Tuple(tys) => {
                if tys.len() != elems.len() {
                    return self.zero_init_expr(ty);
                }
                let parts: Vec<String> = tys
                    .iter()
                    .zip(elems)
                    .enumerate()
                    .map(|(i, (ety, value))| {
                        self.global_init_expr(value, *ety, symbol, &format!("{path}_{i}"))
                    })
                    .collect();
                format!("{{ {} }}", parts.join(", "))
            }
            // Slice-shaped storage (an array literal's language type is
            // `[]T`): the elements live in a private buffer emitted just
            // ahead of this storage; the value is `{ buffer, length }`.
            TyKind::Slice(elem) | TyKind::OwnedSlice(elem) => {
                if elems.is_empty() {
                    return self.zero_init_expr(ty);
                }
                let parts: Vec<String> = elems
                    .iter()
                    .enumerate()
                    .map(|(i, value)| {
                        self.global_init_expr(value, elem, symbol, &format!("{path}_{i}"))
                    })
                    .collect();
                let buf = format!("{symbol}_b{path}");
                let cty = self.c_type(elem);
                let _ = writeln!(
                    self.out,
                    "static {cty} {buf}[] = {{ {} }};",
                    parts.join(", ")
                );
                format!("{{ {}, {} }}", buf, elems.len())
            }
            // Fixed-array storage (A42-09): the C type wraps the elements in a
            // struct whose single member is `f[N]`, so the initializer is the
            // element list inside one more brace pair. A count that disagrees
            // with the type falls back to zero like the other arms.
            TyKind::Array(elem, n) => {
                let declared =
                    ty::const_generic::as_usize(&n).and_then(|n| usize::try_from(n).ok());
                if declared != Some(elems.len()) || elems.is_empty() {
                    return self.zero_init_expr(ty);
                }
                let parts: Vec<String> = elems
                    .iter()
                    .enumerate()
                    .map(|(i, value)| {
                        self.global_init_expr(value, elem, symbol, &format!("{path}_{i}"))
                    })
                    .collect();
                format!("{{ {{ {} }} }}", parts.join(", "))
            }
            _ => self.zero_init_expr(ty),
        }
    }

    /// Zero-filled materialization of `undefined` storage (Phase 45, frozen
    /// decision 4): scalars and pointers cast from `0`, aggregates use a
    /// `{0}` compound literal. No runtime state flag is emitted — state
    /// metadata elision is open (phase-45 §12).
    pub(crate) fn zero_init_expr(&self, ty: TyId) -> String {
        match self.cx.kind(self.cx.resolve(ty)) {
            TyKind::Unit | TyKind::Never => "0".to_string(),
            TyKind::Class(..)
            | TyKind::Ptr(..)
            | TyKind::NonNull(..)
            | TyKind::Pinned(..)
            | TyKind::AlignedPtr(..) => "((void*)0)".to_string(),
            TyKind::Distinct(def) => match self.tables.distinct_base.get(def) {
                Some(base) => self.zero_init_expr(*base),
                None => format!("(({})0)", self.c_type(ty)),
            },
            TyKind::Bool | TyKind::Int(_) | TyKind::Uint(_) | TyKind::Float(_) | TyKind::Char => {
                format!("(({})0)", self.c_type(ty))
            }
            // User-defined enums zero-initialize like aggregates: tag 0 is
            // the first variant (G07 core).
            _ => format!("(({}){})", self.c_type(ty), self.aggregate_zero_braces(ty)),
        }
    }

    /// The braced zero-initializer of an aggregate *type*: `{}` when the
    /// aggregate has no members and `{0}` otherwise. C requires explicit braces
    /// for an aggregate with no elements, so `{0}` is an error for a field-less
    /// struct, an empty tuple or a zero-length array.
    pub(crate) fn aggregate_zero_braces(&self, ty: TyId) -> &'static str {
        let resolved = self.cx.resolve(ty);
        let empty = match self.cx.kind(resolved) {
            TyKind::Struct(def, _) => self
                .tables
                .struct_fields
                .get(def)
                .map(|fields| fields.is_empty())
                .unwrap_or(true),
            TyKind::Tuple(elems) => elems.is_empty(),
            TyKind::Array(_, n) => ty::const_generic::as_usize(n).unwrap_or(0) == 0,
            TyKind::PackTuple { fixed, pack } => fixed.is_empty() && pack.is_none(),
            _ => false,
        };
        if empty {
            "{}"
        } else {
            "{0}"
        }
    }

    /// Precise descriptors for slice/column element buffers (Phase 18): the
    /// element count is derived from the allocation size at trace time. Phase 54
    /// rev 17 (54-B1): the owned `[T]` allocates through the same slice
    /// descriptor as the view, so both element sets must be emitted.
    pub(crate) fn emit_slice_descs(&mut self) {
        if self.slices.is_empty() && self.owned_slices.is_empty() {
            return;
        }
        let mut slices: Vec<TyId> = self
            .slices
            .iter()
            .chain(self.owned_slices.iter())
            .copied()
            .collect();
        slices.sort_unstable();
        slices.dedup();
        for elem in slices {
            let cty = self.c_type(elem);
            let _ = writeln!(
                self.out,
                "static void tn_trace_slice{}(void* p, size_t __size, void (*marker)(void*)) {{",
                elem.0
            );
            let _ = writeln!(self.out, "    (void)p; (void)__size; (void)marker;");
            let _ = writeln!(self.out, "    size_t __n = __size / sizeof({cty});");
            let _ = writeln!(self.out, "    for (size_t __i = 0; __i < __n; __i++) {{");
            self.emit_trace_value(elem, &format!("(({cty}*)p)[__i]"), 0);
            self.out.push_str("    }\n");
            let _ = writeln!(self.out, "}}");
            let _ = writeln!(
                self.out,
                "static tn_typedesc tn_desc_slice{} = {{ 0, 1, tn_trace_slice{}, 0 }};",
                elem.0, elem.0
            );
        }
        self.out.push('\n');
    }
}

/// Discovers the local `static let` instances a body uses, keyed by their C
/// symbol (Phase 45): a load/store, or `address_of(static)`, names storage that
/// must be emitted. Shared by the storage emission and the root registration so
/// the two always agree (A18-03).
fn collect_local_statics(mir: &Mir) -> BTreeMap<String, StaticId> {
    let mut statics: BTreeMap<String, StaticId> = BTreeMap::new();
    for body in &mir.bodies {
        for block in &body.blocks {
            for stmt in &block.stmts {
                match stmt {
                    Stmt::Assign(_, Rvalue::StaticLoad { id, .. })
                    | Stmt::StaticStore { id, .. } => {
                        statics.entry(id.name.clone()).or_insert_with(|| id.clone());
                    }
                    // `address_of(static)` names storage without loading it
                    // (Phase 45 increment 9): still a storage use.
                    Stmt::Assign(
                        _,
                        Rvalue::StorageAddr {
                            target: mir::StorageRef::Static(id),
                        },
                    ) => {
                        statics.entry(id.name.clone()).or_insert_with(|| id.clone());
                    }
                    _ => {}
                }
            }
        }
    }
    statics
}
