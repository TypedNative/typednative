//! LLVM backend globals and slice-descriptor emission (moved from `lib.rs`).

use super::*;

impl Generator<'_> {
    /// Collects element types of slice/column buffers from the monomorphized
    /// MIR (the concrete source of truth), the concrete tables, and the AST
    /// node types, keeping only concrete types (Phase 22 §5.5, rev 4).
    ///
    /// The AST node types alone are insufficient: they include a generic
    /// body's parametric `Slice(Param)` (a `Param` that must not reach
    /// metadata) and miss a slice type that exists only after monomorphization
    /// (for example the `[T]` field of `Bag<string>`), so the descriptor would
    /// not be emitted.
    pub(crate) fn collect_slice_elems(&mut self, mir: &Mir) {
        let mut tys: Vec<TyId> = Vec::new();
        for body in &mir.bodies {
            tys.push(body.ret);
            for local in &body.locals {
                tys.push(local.ty);
            }
        }
        tys.extend(self.all_types.iter().copied());
        tys.extend(self.tables.global_tys.values().copied());
        for inst in self.struct_instances {
            tys.extend(inst.fields.iter().copied());
        }
        for ty in tys {
            let resolved = self.cx.resolve(ty);
            if !ty::is_concrete(self.cx, resolved) {
                continue;
            }
            match self.cx.kind(resolved).clone() {
                TyKind::Slice(elem) | TyKind::OwnedSlice(elem) | TyKind::RawColumn(elem) => {
                    let elem = self.cx.resolve(elem);
                    self.slice_elems.insert(elem);
                }
                TyKind::TypeSet(_) => {
                    self.slice_elems.insert(self.cx.i64_id());
                }
                _ => {}
            }
        }
    }

    /// Precise descriptors for slice/column element buffers (Phase 18); the
    /// element count is derived from the allocation size at trace time.
    pub(crate) fn emit_slice_descs(&mut self) {
        let elems: Vec<TyId> = self.slice_elems.iter().copied().collect();
        for elem in elems {
            let size = (self.size_of_ty(elem) as i64).max(1);
            let elem_ty = self.llvm_type(elem);
            self.globals.push(format!(
                "@tn_desc_slice{} = internal global {TYPEDESC} \
                 {{ i64 0, i64 1, ptr @tn_trace_slice{}, ptr null }}, align 8\n",
                elem.0,
                elem.0,
                TYPEDESC = runtime_c::TN_TYPEDESC_IR
            ));
            self.temp = 0;
            let _ = writeln!(
                self.body,
                "define internal void @tn_trace_slice{}(ptr %p, i64 %size, ptr %marker) {{",
                elem.0
            );
            self.body.push_str("bb0:\n");
            let count = self.fresh();
            let _ = writeln!(self.body, "  {count} = udiv i64 %size, {size}");
            let counter = self.fresh();
            let _ = writeln!(self.body, "  {counter} = alloca i64");
            let _ = writeln!(self.body, "  store i64 0, ptr {counter}");
            let base = self.fresh().trim_start_matches('%').to_string();
            let _ = writeln!(self.body, "  br label %sl{base}");
            let _ = writeln!(self.body, "sl{base}:");
            let index = self.fresh();
            let _ = writeln!(self.body, "  {index} = load i64, ptr {counter}");
            let cmp = self.fresh();
            let _ = writeln!(self.body, "  {cmp} = icmp ult i64 {index}, {count}");
            let _ = writeln!(self.body, "  br i1 {cmp}, label %sb{base}, label %sd{base}");
            let _ = writeln!(self.body, "sb{base}:");
            let slot = self.fresh();
            let _ = writeln!(
                self.body,
                "  {slot} = getelementptr {elem_ty}, ptr %p, i64 {index}"
            );
            self.emit_trace_value(elem, &slot, 0);
            let next = self.fresh();
            let _ = writeln!(self.body, "  {next} = add i64 {index}, 1");
            let _ = writeln!(self.body, "  store i64 {next}, ptr {counter}");
            let _ = writeln!(self.body, "  br label %sl{base}");
            let _ = writeln!(self.body, "sd{base}:");
            self.body.push_str("  ret void\n}\n\n");
        }
    }

    /// Emits module-level storage for top-level `let` globals (Phase 45). Each
    /// global is an internal global initialized from its folded compile-time
    /// value; functions load and store it directly.
    pub(crate) fn emit_globals(&mut self) {
        let mut defs: Vec<resolve::DefId> = self.tables.global_values.keys().copied().collect();
        defs.sort_by_key(|d| d.0);
        for def in defs {
            let Some(ty) = self.tables.global_tys.get(&def).copied() else {
                continue;
            };
            let Some(value) = self.tables.global_values.get(&def).cloned() else {
                continue;
            };
            let llvm_ty = self.llvm_type(ty);
            let symbol = self.global_name(def);
            let init = self.global_init_value(&value, ty, &symbol, "");
            // Phase-08 §5.3: module storage declares its alignment explicitly;
            // matching loads/stores claim the same value.
            let align = self.layout_of(ty).1;
            self.globals.push(format!(
                "@{symbol} = internal global {llvm_ty} {init}, align {align}\n"
            ));
            // A18-03: a global whose type has managed slots also gets a precise
            // trace + descriptor, registered as a GC root by `main`.
            if self.has_traced_slots(ty) {
                self.emit_storage_trace(ty, &symbol, "global");
            }
        }
    }

    /// Emits one persistent internal global per local `static let` instance
    /// (Phase 45). Statics are discovered from MIR so each substitution of a
    /// generic function yields its own storage.
    pub(crate) fn emit_statics(&mut self, mir: &Mir) {
        let statics = collect_local_statics(mir);
        for (name, id) in statics {
            let Some(value) = self.tables.local_static_values.get(&id.def).cloned() else {
                continue;
            };
            let llvm_ty = self.llvm_type(id.ty);
            let init = self.global_init_value(&value, id.ty, &name, "");
            let align = self.layout_of(id.ty).1;
            self.globals.push(format!(
                "@{name} = internal global {llvm_ty} {init}, align {align}\n"
            ));
            if self.has_traced_slots(id.ty) {
                self.emit_storage_trace(id.ty, &name, "static");
            }
        }
    }

    /// The `tn_gc_add_root` calls a generated `main` runs before its first
    /// allocation (A18-03): one per global/`static let` whose type has managed
    /// slots, reusing the descriptor emitted by [`emit_storage_trace`]. Each
    /// statement is prefixed with a newline+indent for insertion into `main`.
    pub(crate) fn storage_root_setup(&self, mir: &Mir) -> String {
        let mut setup = String::new();
        let mut defs: Vec<resolve::DefId> = self.tables.global_values.keys().copied().collect();
        defs.sort_by_key(|d| d.0);
        for def in defs {
            let Some(ty) = self.tables.global_tys.get(&def).copied() else {
                continue;
            };
            if !self.has_traced_slots(ty) {
                continue;
            }
            let symbol = self.global_name(def);
            let size = self.layout_of(ty).0;
            let _ = write!(
                setup,
                "\n  call void @tn_gc_add_root(ptr @{symbol}, i64 {size}, ptr @tn_desc_global_{symbol})"
            );
        }
        for (name, id) in collect_local_statics(mir) {
            if !self.has_traced_slots(id.ty) {
                continue;
            }
            let size = self.layout_of(id.ty).0;
            let _ = write!(
                setup,
                "\n  call void @tn_gc_add_root(ptr @{name}, i64 {size}, ptr @tn_desc_static_{name})"
            );
        }
        setup
    }

    /// The literal half of a module-level initializer (Phase 45): the emit
    /// sites write `internal global {llvm_ty} {literal}`. Folded `string`
    /// contents intern a private constant through `string_global`, and
    /// slice-shaped contents intern a private element buffer named
    /// `{symbol}_b{path}` (increment 8) — both pushed ahead of the
    /// referencing global. C and LLVM therefore materialize identical
    /// storage contents.
    pub(crate) fn global_init_value(
        &mut self,
        value: &ty::ConstVal,
        ty: TyId,
        symbol: &str,
        path: &str,
    ) -> String {
        match value {
            ty::ConstVal::Int(n) => format!("{n}"),
            ty::ConstVal::Float(v) => {
                let single = matches!(
                    self.cx.kind(self.cx.resolve(ty)),
                    TyKind::Float(FloatTy::F32)
                );
                llvm_float(*v, single)
            }
            ty::ConstVal::Bool(b) => if *b { "true" } else { "false" }.to_string(),
            ty::ConstVal::Char(c) => format!("{}", *c as u32),
            ty::ConstVal::Str(s) => {
                let (name, len) = self.string_global(s.as_bytes());
                format!("{{ ptr @{name}, i64 {len} }}")
            }
            // Folded struct/tuple/slice contents (Phase 45 increment 8).
            ty::ConstVal::Aggregate(elems) => self.aggregate_init_value(elems, ty, symbol, path),
            // `undefined`: materialized as zero-filled storage (Phase 45).
            ty::ConstVal::Undef => self.zero_init_value(ty),
        }
    }

    /// The literal half of one folded aggregate value (Phase 45 increment
    /// 8). Every element inside the literal is written with its LLVM type
    /// (`{ i32 1, %tn_string { ptr @.str0, i64 2 } }`,
    /// `[ 2 x i64 ] [ i64 1, i64 2 ]`); `distinct` unwraps to its base,
    /// packed structs keep the `<{ … }>` literal form of their type, and a
    /// slice-shaped node interns its element buffer first.
    /// Reports an internal backend invariant (`E9003`): a folded module
    /// initializer reached the LLVM backend in a shape it cannot materialize.
    /// The front end is expected to reject these (E4213/E4502), so reaching
    /// here means the two layers disagree; the value is reported, never
    /// silently zero-filled (A08-08).
    fn unsupported_initializer(&mut self, ty: TyId, detail: &str) -> String {
        let name = self.cx.display(self.cx.resolve(ty));
        self.error(
            "E9003",
            format!(
                "LLVM backend cannot materialize a module initializer for `{name}`: {detail} \
                 (Phase 08 §7)"
            ),
        );
        "zeroinitializer".to_string()
    }

    /// Reports **E9003** for `undefined` storage whose type was never
    /// concretized (`CR-codegen-llvm-08`); returns the neutral initializer so
    /// the emitted module stays parseable while the error is recorded.
    fn unsupported_zero_init(&mut self, ty: TyId) -> String {
        let name = self.cx.display(self.cx.resolve(ty));
        self.error(
            "E9003",
            format!(
                "LLVM backend cannot zero-initialize `undefined` storage of `{name}`: \
                 the type was not monomorphized (Phase 45 decision 4, Phase 08 §7)"
            ),
        );
        "zeroinitializer".to_string()
    }

    pub(crate) fn aggregate_init_value(
        &mut self,
        elems: &[ty::ConstVal],
        ty: TyId,
        symbol: &str,
        path: &str,
    ) -> String {
        let resolved = self.cx.resolve(ty);
        let kind = self.cx.kind(resolved).clone();
        match kind {
            TyKind::Distinct(def) => match self.tables.distinct_base.get(&def) {
                Some(base) => self.aggregate_init_value(elems, *base, symbol, path),
                None => self.unsupported_initializer(ty, "the `distinct` base type is unresolved"),
            },
            TyKind::Struct(_, _) => {
                let fields =
                    ty::type_fields_of(self.cx, self.tables, self.struct_instances, resolved);
                if fields.len() != elems.len() {
                    return self.unsupported_initializer(
                        ty,
                        "the struct field count does not match the folded value",
                    );
                }
                let parts: Vec<String> = fields
                    .iter()
                    .zip(elems)
                    .enumerate()
                    .map(|(i, ((_, fty), value))| {
                        let fty = *fty;
                        let lit =
                            self.global_init_value(value, fty, symbol, &format!("{path}_{i}"));
                        format!("{} {lit}", self.llvm_type(fty))
                    })
                    .collect();
                let inner = parts.join(", ");
                if self.llvm_type(resolved).starts_with('<') {
                    format!("<{{ {inner} }}>")
                } else {
                    format!("{{ {inner} }}")
                }
            }
            TyKind::Tuple(tys) => {
                if tys.len() != elems.len() {
                    return self.unsupported_initializer(
                        ty,
                        "the tuple element count does not match the folded value",
                    );
                }
                let parts: Vec<String> = tys
                    .iter()
                    .zip(elems)
                    .enumerate()
                    .map(|(i, (ety, value))| {
                        let ety = *ety;
                        let lit =
                            self.global_init_value(value, ety, symbol, &format!("{path}_{i}"));
                        format!("{} {lit}", self.llvm_type(ety))
                    })
                    .collect();
                format!("{{ {} }}", parts.join(", "))
            }
            // Slice-shaped storage (an array literal's language type is
            // `[]T`): elements live in a private buffer pushed just ahead of
            // this storage; the value is `{ buffer, length }`.
            TyKind::Slice(elem) | TyKind::OwnedSlice(elem) => {
                if elems.is_empty() {
                    return "zeroinitializer".to_string();
                }
                let buf = format!("{symbol}_b{path}");
                let typed: Vec<String> = elems
                    .iter()
                    .enumerate()
                    .map(|(i, value)| {
                        let lit =
                            self.global_init_value(value, elem, symbol, &format!("{path}_{i}"));
                        format!("{} {lit}", self.llvm_type(elem))
                    })
                    .collect();
                let elem_ty = self.llvm_type(elem);
                let n = elems.len();
                let elem_align = self.layout_of(elem).1;
                self.globals.push(format!(
                    "@{buf} = internal global [{n} x {elem_ty}] [{}], align {elem_align}\n",
                    typed.join(", ")
                ));
                format!("{{ ptr @{buf}, i64 {n} }}")
            }
            // Fixed-array storage (A42-09): the elements are written inline as
            // `[ N x T ] [ T v0, T v1, ... ]`. The checker only folds a literal of
            // exactly `N` fitting elements, so a count mismatch is a disagreement
            // between the layers and is reported (A08-08).
            TyKind::Array(elem, len) => {
                let declared =
                    ty::const_generic::as_usize(&len).and_then(|n| usize::try_from(n).ok());
                if declared != Some(elems.len()) {
                    return self.unsupported_initializer(
                        ty,
                        "the fixed-array length does not match the folded value",
                    );
                }
                if elems.is_empty() {
                    return "zeroinitializer".to_string();
                }
                let elem_ty = self.llvm_type(elem);
                let typed: Vec<String> = elems
                    .iter()
                    .enumerate()
                    .map(|(i, value)| {
                        let lit =
                            self.global_init_value(value, elem, symbol, &format!("{path}_{i}"));
                        format!("{elem_ty} {lit}")
                    })
                    .collect();
                format!("[{}]", typed.join(", "))
            }
            _ => self.unsupported_initializer(ty, "this type has no LLVM module-initializer form"),
        }
    }

    /// Zero-filled materialization of `undefined` storage (Phase 45, frozen
    /// decision 4). No runtime state flag is emitted — state metadata
    /// elision is open (phase-45 §12).
    ///
    /// A still-unsubstituted type (`Infer`/`Unknown`/`Error`/`Param`) is a
    /// backend invariant violation: `llvm_type` rejects the same kinds, so
    /// emitting a silent `0` would hide the disagreement (`CR-codegen-llvm-08`).
    pub(crate) fn zero_init_value(&mut self, ty: TyId) -> String {
        match self.cx.kind(self.cx.resolve(ty)).clone() {
            TyKind::Unit | TyKind::Never => "0".to_string(),
            TyKind::Class(..)
            | TyKind::Ptr(..)
            | TyKind::NonNull(..)
            | TyKind::Pinned(..)
            | TyKind::AlignedPtr(..) => "null".to_string(),
            TyKind::Distinct(def) => match self.tables.distinct_base.get(&def) {
                Some(base) => self.zero_init_value(*base),
                None => "0".to_string(),
            },
            TyKind::Bool => "false".to_string(),
            TyKind::Float(_) => "0.0".to_string(),
            TyKind::Infer(_) | TyKind::Unknown | TyKind::Error | TyKind::Param(_) => {
                self.unsupported_zero_init(ty)
            }
            TyKind::Int(_) | TyKind::Uint(_) | TyKind::Char => "0".to_string(),
            // User-defined enums zero-initialize like aggregates (G07 core).
            TyKind::Enum(..) => "zeroinitializer".to_string(),
            _ => "zeroinitializer".to_string(),
        }
    }
}

/// Discovers the local `static let` instances a body uses, keyed by their LLVM
/// symbol (Phase 45): a load/store, or `address_of(static)`, names storage that
/// must be emitted. Shared by the storage emission and the root registration so
/// the two always agree (A18-03).
fn collect_local_statics(mir: &Mir) -> Vec<(String, StaticId)> {
    let mut statics: Vec<(String, StaticId)> = Vec::new();
    for body in &mir.bodies {
        for block in &body.blocks {
            for stmt in &block.stmts {
                let id = match stmt {
                    Stmt::Assign(_, Rvalue::StaticLoad { id, .. })
                    | Stmt::StaticStore { id, .. } => Some(id),
                    // `address_of(static)` names storage without loading it
                    // (Phase 45 increment 9): still a storage use.
                    Stmt::Assign(
                        _,
                        Rvalue::StorageAddr {
                            target: mir::StorageRef::Static(id),
                        },
                    ) => Some(id),
                    _ => None,
                };
                if let Some(id) = id {
                    if !statics.iter().any(|(name, _)| *name == id.name) {
                        statics.push((id.name.clone(), id.clone()));
                    }
                }
            }
        }
    }
    statics.sort_by(|a, b| a.0.cmp(&b.0));
    statics
}
