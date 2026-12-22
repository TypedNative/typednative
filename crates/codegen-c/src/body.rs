//! C backend body emission: blocks, statements, rvalues, terminators (moved from `lib.rs`).

use super::*;

impl Generator<'_> {
    /// True when a parameter is passed by reference: a `write` value parameter
    /// (class handles already are references and are excluded).
    pub(crate) fn is_indirect_param(&self, l: &mir::LocalDecl) -> bool {
        l.access == hir::HirAccess::Write
            && !matches!(self.cx.kind(self.cx.resolve(l.ty)), TyKind::Class(_, _))
    }

    pub(crate) fn param_decl(&self, l: &mir::LocalDecl) -> String {
        // A `write` parameter is passed by reference (pointer); for a function
        // pointer that is `RET (**lN)(...)`, which the declarator builds from
        // the `*lN` name (Phase 49 §2.6).
        if self.is_indirect_param(l) {
            self.c_declarator(l.ty, &format!("*l{}", l.id))
        } else {
            self.c_declarator(l.ty, &format!("l{}", l.id))
        }
    }

    /// True when the callee parameter `index` is passed by reference: a `write`
    /// value parameter (class handles are excluded).
    pub(crate) fn param_is_by_ref(&self, def: DefId, index: usize) -> bool {
        let access = self.fn_access.get(&def).and_then(|a| a.get(index)).copied();
        if access != Some(hir::HirAccess::Write) {
            return false;
        }
        match self
            .tables
            .fn_sigs
            .get(&def)
            .and_then(|s| s.params.get(index))
        {
            Some(ty) => !matches!(self.cx.kind(self.cx.resolve(*ty)), TyKind::Class(_, _)),
            None => false,
        }
    }

    /// Phase 47 increment F.2: true when parameter `index` of a *function type* is
    /// passed by reference. A function value has no declaration to consult, so the
    /// access qualifier comes from the type; class handles stay by value, as in
    /// [`Self::param_is_by_ref`].
    pub(crate) fn param_access_is_by_ref(
        &self,
        access: &[ast::Access],
        index: usize,
        ty: TyId,
    ) -> bool {
        if access.get(index).copied() != Some(ast::Access::Write) {
            return false;
        }
        !matches!(self.cx.kind(self.cx.resolve(ty)), TyKind::Class(_, _))
    }

    /// Renders a call argument, taking its address when the callee parameter is
    /// by reference.
    pub(crate) fn ref_arg(&self, op: &Operand) -> String {
        match op {
            Operand::Copy(local) | Operand::Move(local) => {
                if self.indirect.contains(local) {
                    format!("l{local}")
                } else {
                    format!("(&l{local})")
                }
            }
            _ => self.operand_expr(op),
        }
    }

    /// Renders an operand, inserting an upcast pointer cast when a derived class
    /// value is passed where a base class is expected.
    pub(crate) fn class_cast(&self, expected: TyId, op: &Operand) -> String {
        let expr = self.operand_expr(op);
        let expected = self.cx.resolve(expected);
        let actual = self.cx.resolve(self.operand_ty(op));
        if let (TyKind::Class(ed, es), TyKind::Class(ad, _)) =
            (self.cx.kind(expected).clone(), self.cx.kind(actual).clone())
        {
            if ed != ad {
                return format!("((tn_c{}*){expr})", self.class_key(ed, &es));
            }
        }
        expr
    }
    /// The `end` an **open-start** range value carries (Phase 50 §3.3): a
    /// `start..` range's successor step stops at the element type's domain
    /// maximum, never a silent wraparound, so the aggregate materializes that
    /// maximum. Any other missing end keeps the zero sentinel — a range without
    /// an end is not iterable and the bound descriptors are rejected before
    /// codegen — and a non-integer element has no such bound.
    fn range_missing_end(&self, ty: TyId) -> String {
        let elem = match self.cx.kind(self.cx.resolve(ty)).clone() {
            TyKind::RangeFrom(elem) => self.cx.resolve(elem),
            _ => return "0".to_string(),
        };
        match self.cx.kind(elem) {
            TyKind::Int(ty::IntTy::I8) => "127".to_string(),
            TyKind::Int(ty::IntTy::I16) => "32767".to_string(),
            TyKind::Int(ty::IntTy::I32) => "2147483647".to_string(),
            TyKind::Int(ty::IntTy::I64) => "9223372036854775807".to_string(),
            TyKind::Uint(ty::UintTy::U8) => "255".to_string(),
            TyKind::Uint(ty::UintTy::U16) => "65535".to_string(),
            TyKind::Uint(ty::UintTy::U32) => "4294967295U".to_string(),
            TyKind::Uint(ty::UintTy::U64) => "18446744073709551615ULL".to_string(),
            _ => "0".to_string(),
        }
    }

    pub(crate) fn emit_body(&mut self, body: &MirBody) {
        self.local_ty = body.locals.iter().map(|l| (l.id, l.ty)).collect();
        self.current_ret = body.ret;
        self.current_closure = body.closure;
        self.capture_tys = body.capture_tys.clone();
        self.indirect = body
            .locals
            .iter()
            .take(body.arg_count)
            .filter(|l| self.is_indirect_param(l))
            .map(|l| l.id)
            .collect();
        self.indirect.extend(
            body.access
                .iter()
                .filter(|a| a.kind == hir::HirAccess::Write && a.storage.is_none() && !a.loan_only)
                .map(|a| a.local),
        );
        // A local an `AccessRef` assigns holds a place's address — the by-reference
        // temps. The access list above carries only the ones the access model also
        // declares, and a compiler-known operation on a *projected* receiver binds its
        // place this way without declaring an access, so the property is read from the
        // assignments themselves.
        for block in &body.blocks {
            for stmt in &block.stmts {
                // Read reborrows of owning payloads also carry an address.
                if let Stmt::Assign(
                    local,
                    Rvalue::AccessRef {
                        by_ref: true,
                        ..
                    }
                    | Rvalue::Payload { by_ref: true, .. }
                    | Rvalue::AccessIndexRef { .. }
                    | Rvalue::EnvAddr { .. }
                    | Rvalue::GlobalAddr { .. },
                ) = stmt
                {
                    self.indirect.insert(*local);
                }
            }
        }
        // Phase 15 §5.4 / A15-02: a `Heap + Owned` local is a `tn_alloc_desc`
        // block; its C slot is a pointer, the same representation an indirect
        // local already has. The descriptor traces the block's fields (a raw
        // pointer is a conservative slot). Parameters keep their ABI slot.
        let mut heap_locals: Vec<LocalId> = Vec::new();
        for block in &body.blocks {
            for stmt in &block.stmts {
                if let Stmt::ResolveStorage(local, mir::StorageKind::HeapOwned) = stmt {
                    if (*local as usize) < body.arg_count || heap_locals.contains(local) {
                        continue;
                    }
                    let Some(decl) = body.locals.get(*local as usize) else {
                        continue;
                    };
                    if matches!(
                        self.cx.kind(self.cx.resolve(decl.ty)),
                        TyKind::Unit | TyKind::Never
                    ) {
                        continue;
                    }
                    // A15-02: every escaping `Heap + Owned` local is
                    // materialized, including a small one and one with a
                    // pointer field. The block is descriptor-less, so the
                    // collector scans it conservatively; a pointer field stays
                    // visible as a raw word.
                    heap_locals.push(*local);
                    self.indirect.insert(*local);
                }
            }
        }
        // A15-02: an explicit `managed` local is a GC block with a descriptor,
        // so its fields are traced (the descriptor is emitted per type).
        let mut traced_locals: Vec<LocalId> = Vec::new();
        for block in &body.blocks {
            for stmt in &block.stmts {
                if let Stmt::ResolveStorage(local, mir::StorageKind::HeapTraced) = stmt {
                    if (*local as usize) < body.arg_count || traced_locals.contains(local) {
                        continue;
                    }
                    let Some(decl) = body.locals.get(*local as usize) else {
                        continue;
                    };
                    if matches!(decl.storage, Some(ast::StorageIntent::Managed)) {
                        traced_locals.push(*local);
                        self.indirect.insert(*local);
                    }
                }
            }
        }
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
        // The declaration carries the function's own parameter list, so a
        // function-pointer return nests correctly (Phase 49 §2.6).
        let decl = self.c_declarator(body.ret, &format!("{}({})", body.name, params));
        // Phase 32 §2 (A32-12): a function item's `@align(N)` is the minimum
        // alignment of its entry address; clang turns it into `.p2align`.
        let entry_align = self
            .tables
            .fn_align
            .get(&body.owner)
            .map(|n| format!("__attribute__((aligned({n}))) "))
            .unwrap_or_default();
        let _ = writeln!(self.out, "{entry_align}static {decl} {{");
        let mut memset_locals: Vec<LocalId> = Vec::new();
        for local in body.locals.iter().skip(body.arg_count) {
            // A unit-typed local has no C object type, but the statement paths
            // can still name it (`{expr};` for a unit destination, e.g. binding a
            // `Result<void, E>` payload, §6.3), so it is declared as an unused
            // placeholder byte rather than skipped.
            let unit = matches!(
                self.cx.kind(self.cx.resolve(local.ty)),
                TyKind::Unit | TyKind::Never
            );
            let a = local
                .align
                .map(|n| format!("_Alignas({n}) "))
                .unwrap_or_default();
            let name = if self.indirect.contains(&local.id) {
                format!("*l{}", local.id)
            } else {
                format!("l{}", local.id)
            };
            let decl = if unit {
                format!("uint8_t {name}")
            } else {
                self.c_declarator(local.ty, &name)
            };
            // P16.5.6 / A15-02: the heap-owned local's block is a plain
            // `tn_alloc` (frame-bound, pointer-free); an explicit `managed` local
            // is traced through its type descriptor when its type reaches a
            // pointer, and plain otherwise.
            let init = if heap_locals.contains(&local.id) {
                let (size, align) = self.layout_of(local.ty);
                format!(
                    "({}*)tn_alloc((int64_t){size}, (int64_t){align})",
                    self.c_type(local.ty)
                )
            } else if traced_locals.contains(&local.id) {
                let (size, align) = self.layout_of(local.ty);
                if ty::type_has_pointer(self.cx, self.tables, self.struct_instances, local.ty) {
                    format!(
                        "({}*)tn_alloc_desc((int64_t){size}, (int64_t){align}, &tn_desc_type_local{})",
                        self.c_type(local.ty),
                        local.ty.0
                    )
                } else {
                    format!(
                        "({}*)tn_alloc((int64_t){size}, (int64_t){align})",
                        self.c_type(local.ty)
                    )
                }
            } else {
                self.aggregate_zero_braces(local.ty).to_string()
            };
            // A deeply nested aggregate's `{0}` initializer makes clang recurse
            // through every level and abort (A07-11); zero it with `memset`
            // instead. An indirect slot (heap block/access ref) already has its
            // pointer initializer.
            let memset_zero =
                !unit && !self.indirect.contains(&local.id) && self.memset_zeroed(local.ty);
            if memset_zero {
                let _ = writeln!(self.out, "    {a}{decl};");
                memset_locals.push(local.id);
            } else {
                let _ = writeln!(self.out, "    {a}{decl} = {init};");
            }
        }
        for local in &memset_locals {
            let _ = writeln!(self.out, "    memset(&l{local}, 0, sizeof(l{local}));");
        }
        for (index, block) in body.blocks.iter().enumerate() {
            let _ = writeln!(self.out, "bb{index}:");
            self.emit_block(body, block);
        }
        self.out.push_str("}\n\n");
        self.current_closure = None;
        self.capture_tys.clear();
    }

    pub(crate) fn emit_block(&mut self, _body: &MirBody, block: &BasicBlock) {
        for stmt in &block.stmts {
            self.emit_stmt(stmt);
        }
        self.emit_term(&block.term);
    }

    pub(crate) fn emit_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::AsyncScopeExit(_) | Stmt::AsyncSpawn(_) => {
                self.unsupported
                    .borrow_mut()
                    .insert("async suspension (LLVM only)".to_string());
            }
            Stmt::Assign(local, Rvalue::ArrayRepeat { value, count, ty }) => {
                self.emit_array_repeat(*local, value, *count, *ty);
            }
            Stmt::Assign(local, rvalue) => {
                // A07-11: an `undefined` initializer of a deep aggregate is a
                // whole-value zero; `memset` avoids clang's recursive `{0}`.
                if let Rvalue::Use(Operand::Const(hir::Const::Undef, ty)) = rvalue {
                    let target = self.local_ty.get(local).copied().unwrap_or(*ty);
                    if self.memset_zeroed(target) {
                        let addr = self.operand_addr(&Operand::Copy(*local));
                        let cty = self.c_type(target);
                        let _ = writeln!(self.out, "    memset({addr}, 0, sizeof({cty}));");
                        return;
                    }
                }
                if let Rvalue::Payload { by_ref: true, .. } = rvalue {
                    let place = self.rvalue_expr(rvalue);
                    let _ = writeln!(self.out, "    l{local} = &({place});");
                    return;
                }
                if let Rvalue::AccessRef {
                    base,
                    path,
                    by_ref: true,
                    ..
                } = rvalue
                {
                    if self.indirect.contains(local) {
                        let ptr = self.access_place_addr(base, path);
                        let _ = writeln!(self.out, "    l{local} = {ptr};");
                        return;
                    }
                }
                // An indexed place is bound by reference the same way: the temp holds
                // the element address, computed with the bounds check the checked
                // indexing form performs.
                if let Rvalue::AccessIndexRef {
                    base,
                    index,
                    unchecked,
                    ty,
                    path,
                } = rvalue
                {
                    if self.indirect.contains(local) {
                        // The cast is to the *element* type, which the tail is then
                        // stepped from; `ty` is the place type after that tail.
                        let base_kind =
                            self.cx.kind(self.cx.resolve(self.operand_ty(base))).clone();
                        let elem_ty = match base_kind.clone() {
                            TyKind::Slice(e)
                            | TyKind::OwnedSlice(e)
                            | TyKind::RawColumn(e)
                            | TyKind::Array(e, _) => e,
                            _ => *ty,
                        };
                        let elem = self.c_type(elem_ty);
                        let b = self.operand_expr(base);
                        let i = self.operand_expr(index);
                        // Phase 54 §2.8 item 1: a fixed array stores its elements in
                        // the struct field `.f` with the static bound `N`; a slice
                        // keeps `.ptr`/`.len`.
                        let (slot, len) = match base_kind {
                            TyKind::Array(_, n) => (format!("&({b}).f[{i}]"), format!("{n}")),
                            _ => (format!("&({b}).ptr[{i}]"), format!("({b}).len")),
                        };
                        let ptr = if *unchecked {
                            format!("(({elem}*)({slot}))")
                        } else {
                            format!(
                                "(tn_bounds_check((int64_t)({i}), (int64_t)({len})), ({elem}*)({slot}))"
                            )
                        };
                        // The element may itself be an aggregate, so the field tail is
                        // stepped from the element pointer as a local place is.
                        let ptr = self.path_addr_from(ptr, elem_ty, path);
                        let _ = writeln!(self.out, "    l{local} = {ptr};");
                        return;
                    }
                }
                let cty = self
                    .local_ty
                    .get(local)
                    .map(|t| self.c_type(*t))
                    .unwrap_or_else(|| "void".to_string());
                // The address-valued capture binding (Phase 47 increment I) assigns the raw
                // pointer into the indirect local, exactly as the place bindings above do.
                if let Rvalue::EnvAddr { .. } | Rvalue::GlobalAddr { .. } = rvalue {
                    if self.indirect.contains(local) {
                        let expr = self.rvalue_expr(rvalue);
                        let _ = writeln!(self.out, "    l{local} = {expr};");
                        return;
                    }
                }
                // `print` produces no value; emit it as a statement.
                if let Rvalue::Print(op) = rvalue {
                    let call = self.print_call(op);
                    let _ = writeln!(self.out, "    {call};");
                    return;
                }
                if let Rvalue::Println(op) = rvalue {
                    let call = self.print_call(op);
                    let _ = writeln!(self.out, "    {call};");
                    let _ = writeln!(self.out, "    tn_print_str(\"\\n\", 1);");
                    return;
                }
                // Physical relocation writes directly into the destination local.
                if let Rvalue::Relocate { value, of } = rvalue {
                    self.emit_relocate(*local, value, *of);
                    return;
                }
                // Template strings allocate an owned buffer via `tn_concat_str`.
                if let Rvalue::Format(parts, _) = rvalue {
                    self.emit_format(*local, parts);
                    return;
                }
                // Slice literals allocate a GC buffer and build `{ptr, len}`.
                // SIMD store: emit the lane stores as statements (unit value).
                if let Rvalue::SimdStore { .. } = rvalue {
                    let _ = self.rvalue_expr(rvalue);
                    return;
                }
                // Raw write: emit the store as a statement (unit value).
                if let Rvalue::RawWrite { .. } = rvalue {
                    let expr = self.rvalue_expr(rvalue);
                    let _ = writeln!(self.out, "    {expr};");
                    return;
                }
                // Pointer write: emit the store as a statement (unit value).
                if let Rvalue::PtrWrite { .. } = rvalue {
                    let expr = self.rvalue_expr(rvalue);
                    // Phase 47 §20: an atomic store is unit-valued, like the raw
                    // stores above.
                    if let Rvalue::Atomic {
                        op: hir::AtomicOp::Store,
                        ..
                    } = rvalue
                    {
                        let expr = self.rvalue_expr(rvalue);
                        let _ = writeln!(self.out, "    {expr};");
                        return;
                    }
                    let _ = writeln!(self.out, "    {expr};");
                    return;
                }
                // Raw byte copy/move: emit the call as a statement (unit value).
                if let Rvalue::MemCopy { .. } = rvalue {
                    let expr = self.rvalue_expr(rvalue);
                    let _ = writeln!(self.out, "    {expr};");
                    return;
                }
                // Phase 50 I4 (P50-07-R4): typed in-place drop glue — run the
                // element's drop glue for `count` elements at the address.
                // Emitted as a statement (the drop glue is a statement sequence),
                // in its own block so its temporaries stay scoped.
                if let Rvalue::DropRange { of, addr, count } = rvalue {
                    let a = self.operand_expr(addr);
                    let c = self.operand_expr(count);
                    let elem = self.c_type(*of);
                    let site = self.out.len();
                    let _ = writeln!(
                        self.out,
                        "    {{ {elem}* __drp{site} = ({elem}*)(intptr_t)({a});"
                    );
                    let _ = writeln!(
                        self.out,
                        "      for (int64_t __dri{site} = (int64_t)({c}) - 1; __dri{site} >= 0; __dri{site}--) {{"
                    );
                    self.emit_drop_value(*of, &format!("(__drp{site}[__dri{site}])"), 0);
                    self.out.push_str("      }\n    }\n");
                    return;
                }
                // Column store: bounds check (unless unchecked) + element store.
                if let Rvalue::IndexSet {
                    base,
                    index,
                    value,
                    unchecked,
                } = rvalue
                {
                    let i = self.operand_expr(index);
                    let v = self.operand_expr(value);
                    // Phase 54 §2.8 item 1: a fixed-array **local** stores into
                    // `.f[i]` with the static bound `N` (the MIR lowering picks the
                    // array form only for a local base, so the write reaches the
                    // local, never a temporary).
                    if let TyKind::Array(_, n) =
                        self.cx.kind(self.cx.resolve(self.operand_ty(base))).clone()
                    {
                        if !unchecked {
                            let _ = writeln!(
                                self.out,
                                "    tn_bounds_check((int64_t)({i}), (int64_t)({n}));"
                            );
                        }
                        if let Operand::Copy(local) | Operand::Move(local) = base {
                            if self.indirect.contains(local) {
                                let _ = writeln!(self.out, "    l{local}->f[{i}] = {v};");
                            } else {
                                let _ = writeln!(self.out, "    l{local}.f[{i}] = {v};");
                            }
                        }
                        return;
                    }
                    let b = self.operand_expr(base);
                    if !unchecked {
                        let _ = writeln!(
                            self.out,
                            "    tn_bounds_check((int64_t)({i}), (int64_t)(({b}).len));"
                        );
                    }
                    let _ = writeln!(self.out, "    ({b}).ptr[{i}] = {v};");
                    return;
                }
                if let Rvalue::Scatter { .. } = rvalue {
                    let _ = self.rvalue_expr(rvalue);
                    return;
                }
                if let Rvalue::ArrayCtor { elems, ty } = rvalue {
                    let resolved = self.cx.resolve(*ty);
                    let slice_elem = match self.cx.kind(resolved).clone() {
                        TyKind::Slice(elem) | TyKind::OwnedSlice(elem) => Some(elem),
                        // `TypeSet<…>` is a slice of `TypeId`s.
                        TyKind::TypeSet(_) => Some(self.cx.i64_id()),
                        _ => None,
                    };
                    if let Some(elem) = slice_elem {
                        let elem = self.cx.resolve(elem);
                        let name = self.c_type(resolved);
                        let ety = self.c_type(elem);
                        let n = elems.len();
                        let elem_align = self.layout_of(elem).1.max(8);
                        let buf = format!("__arr{}", self.c_temp);
                        self.c_temp += 1;
                        let _ = writeln!(
                            self.out,
                            "    {ety}* {buf} = ({ety}*)tn_gc_alloc_desc((int64_t)({n}) * \
                             (int64_t)sizeof({ety}), {elem_align}, &tn_desc_slice{});",
                            elem.0
                        );
                        for (index, elem_op) in elems.iter().enumerate() {
                            let value = self.operand_expr(elem_op);
                            let _ = writeln!(self.out, "    {buf}[{index}] = {value};");
                        }
                        let _ = writeln!(
                            self.out,
                            "    l{local} = ({name}){{ {buf}, (int64_t){n} }};"
                        );
                        return;
                    }
                }
                // Partial field move (Phase 28 I2): read the sub-place into the
                // destination, then neutralize the source so the aggregate's
                // type-directed drop glue cannot drop the value a second time.
                if let Rvalue::MoveField { base, path, ty } = rvalue {
                    let read = self.rvalue_expr(rvalue);
                    if self.indirect.contains(local) {
                        let _ = writeln!(self.out, "    (*l{local}) = {read};");
                    } else {
                        let _ = writeln!(self.out, "    l{local} = {read};");
                    }
                    if let Some(lvalue) = self.move_field_lvalue(base, path) {
                        let cty = self.c_type(*ty);
                        let _ = writeln!(
                            self.out,
                            "    {lvalue} = ({cty}){};",
                            self.aggregate_zero_braces(*ty)
                        );
                    }
                    return;
                }
                // Element partial move (Phase 54 §2.7 item 2): read the element
                // into the destination, then neutralize the source element so
                // the array's type-directed drop glue cannot drop it twice.
                if let Rvalue::MoveIndex { base, index, ty } = rvalue {
                    let read = self.rvalue_expr(rvalue);
                    if self.indirect.contains(local) {
                        let _ = writeln!(self.out, "    (*l{local}) = {read};");
                    } else {
                        let _ = writeln!(self.out, "    l{local} = {read};");
                    }
                    if let Some(lvalue) = self.move_index_lvalue(base, *index) {
                        let cty = self.c_type(*ty);
                        let _ = writeln!(
                            self.out,
                            "    {lvalue} = ({cty}){};",
                            self.aggregate_zero_braces(*ty)
                        );
                    }
                    return;
                }
                // Pattern-level payload move (Phase 28 I7): read the payload
                // into the destination, then neutralize the source payload
                // field so the enum's tag-directed drop glue cannot drop the
                // moved value a second time.
                if let Rvalue::MovePayload {
                    base,
                    variant,
                    index,
                    ty,
                } = rvalue
                {
                    let read = self.rvalue_expr(rvalue);
                    if self.indirect.contains(local) {
                        let _ = writeln!(self.out, "    (*l{local}) = {read};");
                    } else {
                        let _ = writeln!(self.out, "    l{local} = {read};");
                    }
                    if let Some(lvalue) = self.payload_lvalue(base, *variant, *index) {
                        let cty = self.c_type(*ty);
                        let _ = writeln!(
                            self.out,
                            "    {lvalue} = ({cty}){};",
                            self.aggregate_zero_braces(*ty)
                        );
                    }
                    return;
                }
                let expr = match rvalue {
                    Rvalue::Use(op) => {
                        let target = self.local_ty.get(local).copied().unwrap_or(TyId(0));
                        self.class_cast(target, op)
                    }
                    other => self.rvalue_expr(other),
                };
                if cty == "void" {
                    let _ = writeln!(self.out, "    {expr};");
                } else if self.indirect.contains(local) {
                    let _ = writeln!(self.out, "    (*l{local}) = {expr};");
                } else {
                    let _ = writeln!(self.out, "    l{local} = {expr};");
                }
            }
            Stmt::StoreField { base, field, value } => {
                let expr = self.operand_expr(value);
                if let Some(base_ty) = self.local_ty.get(base).copied() {
                    let resolved = self.cx.resolve(base_ty);
                    if let TyKind::Class(cdef, _) = self.cx.kind(resolved).clone() {
                        if let Some(index) = self.class_field_index(cdef, *field) {
                            let base_expr = self.operand_expr(&Operand::Copy(*base));
                            let _ = writeln!(self.out, "    {base_expr}->f{} = {expr};", index + 1);
                            return;
                        }
                    }
                }
                let index = self.field_index(*field);
                if self.indirect.contains(base) {
                    let _ = writeln!(self.out, "    l{base}->f{index} = {expr};");
                } else {
                    let _ = writeln!(self.out, "    l{base}.f{index} = {expr};");
                }
            }
            Stmt::StoreTupleField { base, index, value } => {
                // A tuple element store: the C tuple's members are `f0..`, the
                // layout `Rvalue::TupleCtor` uses.
                let expr = self.operand_expr(value);
                if self.indirect.contains(base) {
                    let _ = writeln!(self.out, "    l{base}->f{index} = {expr};");
                } else {
                    let _ = writeln!(self.out, "    l{base}.f{index} = {expr};");
                }
            }
            Stmt::StoreEnv {
                index,
                by_ref,
                value,
            } => {
                let expr = self.operand_expr(value);
                let id = self.current_closure.unwrap_or(0);
                if *by_ref {
                    let ty = self.c_type(self.operand_ty(value));
                    let _ = writeln!(
                        self.out,
                        "    *(({ty}*)(intptr_t)((tn_env{id}*)env)->f{index}) = {expr};"
                    );
                } else {
                    let _ = writeln!(self.out, "    ((tn_env{id}*)env)->f{index} = {expr};");
                }
            }
            Stmt::GlobalStore { def, value } => {
                let expr = self.operand_expr(value);
                let sym = self.global_symbol(*def);
                let _ = writeln!(self.out, "    {sym} = {expr};");
            }
            Stmt::StaticStore { id, value } => {
                let expr = self.operand_expr(value);
                let _ = writeln!(self.out, "    {} = {expr};", id.name);
            }
            Stmt::Drop(local) | Stmt::DropOld(local) => {
                if let Some(ty) = self.local_ty.get(local).copied() {
                    // `emit_drop_value` takes the value expression; for an
                    // indirect (heap-owned) local that dereferences the block.
                    let expr = self.operand_expr(&Operand::Copy(*local));
                    self.emit_drop_value(ty, &expr, 0);
                }
            }
            Stmt::DropIfFlag {
                local,
                flag,
                moved,
                moved_elements,
            } => {
                if let Some(ty) = self.local_ty.get(local).copied() {
                    let _ = writeln!(self.out, "    if (l{flag}) {{");
                    let expr = self.operand_expr(&Operand::Copy(*local));
                    self.emit_drop_value_moved(ty, &expr, moved, moved_elements, 0);
                    self.out.push_str("    }\n");
                }
            }
            Stmt::RegionEnter => {
                let _ = writeln!(self.out, "    tn_region_enter();");
            }
            Stmt::RegionExit => {
                let _ = writeln!(self.out, "    tn_region_exit();");
            }
            // Phase 47 increment B: the runtime owns the region's worker slot,
            // granted as one (the §46 sequential fallback), and the exit is
            // the implicit join. A node marker is canonical identity for the
            // analysis, not runtime work, so it stays inert until the pool
            // materializes the node plan together with its DAG edges.
            Stmt::ParallelEnter { request, .. } => {
                // §5/`§46`: the region asks for a desired maximum and the runtime grants
                // what the platform provides, so the request is what is emitted; with no
                // hosted backend the capacity is one and the grant stays the single slot.
                let _ = writeln!(
                    self.out,
                    "    tn_parallel_region_enter({});",
                    request.workers.unwrap_or(1)
                );
            }
            Stmt::ParallelExit => {
                let _ = writeln!(self.out, "    tn_parallel_region_exit();");
            }
            // A scope end is a marker: no code (Phase 54 rev 9, condition 7 (b)).
            Stmt::ScopeEnd(_) => {}
            Stmt::ParallelNode { .. } => {}
            // Phase 47 §24: the region's phase boundary carries no runtime work on
            // the serial schedule; the DAG orders the nodes across it.
            Stmt::ParallelPhase => {}
            // Phase 47 §4.1: the resolved spawn's work follows it inline, so the
            // marker itself carries no runtime work on the serial schedule.
            Stmt::Spawn { .. } => {}
            // Phase 47 §35.2: the cancellation checkpoint's runtime work is nothing on
            // v1 (no requester exists); the marker is what the effect summary reads.
            Stmt::CancelCheck => {}
            Stmt::StorageLive(_)
            | Stmt::StorageDead(_)
            | Stmt::ReadAccess(_, _)
            | Stmt::WriteAccess(_, _)
            | Stmt::EndAccess(_)
            | Stmt::Alloc { .. }
            | Stmt::ResolveStorage(_, _)
            | Stmt::Loc(..)
            | Stmt::BeginLoan(_)
            | Stmt::Nop => {}
        }
    }

    /// Emits the allocation/concat sequence for a template string. The
    /// result is borrowed: consumers use it in place and never free it.
    /// An empty template (`parts` empty) leaves the static `{"", 0}` seed
    /// in place — a static empty buffer in C, while the LLVM backend
    /// materializes its result through an alloca — and a non-empty
    /// template allocates on its first concat.
    ///
    /// Each interpolation part is stringified per the frozen Phase 7 §4.8
    /// surface: scalars through the `tn_*_to_str` helpers, composites by
    /// recursing into their fields/elements in declaration (index) order with
    /// the `{ name: value, … }`, `(a, b)`, and `[a, b]` delimiters.
    pub(crate) fn emit_format(&mut self, local: LocalId, parts: &[Operand]) {
        // Seed with a static empty string (no allocation): the first real
        // concat allocates the result buffer, matching the pre-rev-4
        // allocation pattern for primitive-only templates.
        let mut acc = format!("__fc{}", self.c_temp);
        self.c_temp += 1;
        let _ = writeln!(
            self.out,
            "    tn_string {acc} = ((tn_string){{ \"\", 0 }});"
        );
        for part in parts {
            let expr = self.operand_expr(part);
            let ty = self.operand_ty(part);
            acc = self.concat_format(acc, expr, ty, 0);
        }
        let _ = writeln!(self.out, "    l{local} = {acc};");
    }

    /// Concatenates the text of `expr` (type `ty`) onto `acc`, returning the
    /// new accumulator name.
    fn concat_format(&mut self, acc: String, expr: String, ty: TyId, depth: u32) -> String {
        if depth > 32 {
            // Unreachable: `ty::check` rejects non-stringable (including
            // self-referential) types at the template definition.
            self.note_unsupported(ty);
            return acc;
        }
        let resolved = self.cx.resolve(ty);
        match self.cx.kind(resolved).clone() {
            TyKind::Str
            | TyKind::Bool
            | TyKind::Int(_)
            | TyKind::Uint(_)
            | TyKind::Float(_)
            | TyKind::Char => {
                let name = self.scalar_string(&expr, resolved);
                self.concat_part(acc, &name)
            }
            TyKind::Struct(_, _) => {
                let fields =
                    ty::type_fields_of(self.cx, self.tables, self.struct_instances, resolved);
                if fields.is_empty() {
                    return self.concat_lit(acc, "{}");
                }
                let mut acc = self.concat_lit(acc, "{ ");
                for (index, (name, fty)) in fields.iter().enumerate() {
                    if index > 0 {
                        acc = self.concat_lit(acc, ", ");
                    }
                    acc = self.concat_lit(acc, &format!("{name}: "));
                    acc = self.concat_format(acc, format!("({expr}).f{index}"), *fty, depth + 1);
                }
                self.concat_lit(acc, " }")
            }
            TyKind::Tuple(elems) => {
                let mut acc = self.concat_lit(acc, "(");
                for (index, ety) in elems.iter().enumerate() {
                    if index > 0 {
                        acc = self.concat_lit(acc, ", ");
                    }
                    acc = self.concat_format(acc, format!("({expr}).f{index}"), *ety, depth + 1);
                }
                self.concat_lit(acc, ")")
            }
            // The unit value is the empty composite: it renders as `()`
            // (frozen §4.8), and the `()` literal is that same value.
            TyKind::Unit => self.concat_lit(acc, "()"),
            TyKind::Array(elem, n) => {
                let mut acc = self.concat_lit(acc, "[");
                for index in 0..ty::const_generic::as_usize(&n).unwrap_or(0) {
                    if index > 0 {
                        acc = self.concat_lit(acc, ", ");
                    }
                    acc = self.concat_format(acc, format!("({expr}).f[{index}]"), elem, depth + 1);
                }
                self.concat_lit(acc, "]")
            }
            TyKind::Slice(elem) | TyKind::OwnedSlice(elem) => {
                // `[` + a runtime loop over the slice length (`, ` between
                // elements) + `]`; the loop carries its accumulator in a
                // local so the runtime length needs no unrolling.
                let acc = self.concat_lit(acc, "[");
                let len = format!("__fl{}", self.c_temp);
                self.c_temp += 1;
                let index = format!("__fi{}", self.c_temp);
                self.c_temp += 1;
                let loop_acc = format!("__fa{}", self.c_temp);
                self.c_temp += 1;
                let _ = writeln!(self.out, "    int64_t {len} = ({expr}).len;");
                let _ = writeln!(self.out, "    int64_t {index} = 0;");
                let _ = writeln!(self.out, "    tn_string {loop_acc} = {acc};");
                let _ = writeln!(self.out, "    while ({index} < {len}) {{");
                let sep = format!("__fs{}", self.c_temp);
                self.c_temp += 1;
                let _ = writeln!(
                    self.out,
                    "        if ({index} > 0) {{ tn_string {sep} = tn_concat_str({loop_acc}.ptr, \
                     {loop_acc}.len, \", \", 2); {loop_acc} = {sep}; }}"
                );
                let inner = self.concat_format(
                    loop_acc.clone(),
                    format!("({expr}).ptr[{index}]"),
                    elem,
                    depth + 1,
                );
                let _ = writeln!(self.out, "        {loop_acc} = {inner};");
                let _ = writeln!(self.out, "        {index} = {index} + 1;");
                let _ = writeln!(self.out, "    }}");
                self.concat_lit(loop_acc, "]")
            }
            _ => {
                self.note_unsupported(ty);
                acc
            }
        }
    }

    /// Emits the scalar-to-text conversion for `expr`, returning the temp
    /// `tn_string` name (the frozen §4.8 primitive formatting).
    fn scalar_string(&mut self, expr: &str, ty: TyId) -> String {
        let name = format!("__fmt{}", self.c_temp);
        self.c_temp += 1;
        match self.cx.kind(ty).clone() {
            TyKind::Str => {
                let _ = writeln!(self.out, "    tn_string {name} = {expr};");
            }
            TyKind::Bool => {
                let _ = writeln!(
                    self.out,
                    "    tn_string {name}; tn_bool_to_str(&{name}, (uint8_t)({expr}));"
                );
            }
            TyKind::Float(_) => {
                let _ = writeln!(
                    self.out,
                    "    tn_string {name}; tn_f64_to_str(&{name}, (double)({expr}));"
                );
            }
            TyKind::Uint(ty::UintTy::U64) => {
                let _ = writeln!(
                    self.out,
                    "    tn_string {name}; tn_u64_to_str(&{name}, (uint64_t)({expr}));"
                );
            }
            TyKind::Int(_) | TyKind::Uint(_) | TyKind::Char => {
                let _ = writeln!(
                    self.out,
                    "    tn_string {name}; tn_i64_to_str(&{name}, (int64_t)({expr}));"
                );
            }
            _ => {
                self.note_unsupported(ty);
                let _ = writeln!(
                    self.out,
                    "    tn_string {name} = ((tn_string){{ \"\", 0 }});"
                );
            }
        }
        name
    }

    fn concat_part(&mut self, acc: String, part: &str) -> String {
        let next = format!("__fc{}", self.c_temp);
        self.c_temp += 1;
        let _ = writeln!(
            self.out,
            "    tn_string {next} = tn_concat_str({acc}.ptr, {acc}.len, {part}.ptr, {part}.len);"
        );
        next
    }

    fn concat_lit(&mut self, acc: String, text: &str) -> String {
        let next = format!("__fc{}", self.c_temp);
        self.c_temp += 1;
        let _ = writeln!(
            self.out,
            "    tn_string {next} = tn_concat_str({acc}.ptr, {acc}.len, {}, {});",
            c_string_literal(text),
            text.len()
        );
        next
    }

    /// Allocates a closure environment on the heap and stores the captures.
    pub(crate) fn closure_ctor(&mut self, id: u32, captures: &[Operand]) -> String {
        let env = format!("__env{}", self.c_temp);
        self.c_temp += 1;
        let _ = writeln!(
            self.out,
            "    tn_env{id}* {env} = (tn_env{id}*)tn_alloc_desc((int64_t)sizeof(tn_env{id}), 8, &tn_desc_env{id});"
        );
        for (index, capture) in captures.iter().enumerate() {
            let value = self.operand_expr(capture);
            let _ = writeln!(self.out, "    {env}->f{index} = {value};");
        }
        format!("((tn_closure){{ (void*)&tn_c{id}, (void*){env} }})")
    }

    /// The address capture `index` holds (Phase 47 increment I): a by-reference env field
    /// is the enclosing frame local's address as an `i64`, so the value is cast back to a
    /// pointer - the place a compiler-known operation on a captured receiver acts on. The
    /// receiving local is `indirect`, so no dereference happens here.
    pub(crate) fn env_addr(&self, index: u32, ty: TyId) -> String {
        match self.current_closure {
            Some(id) => {
                let cty = self.c_type(ty);
                format!("(({cty}*)(intptr_t)((tn_env{id}*)env)->f{index})")
            }
            None => "0".to_string(),
        }
    }

    pub(crate) fn env_load(&self, index: u32, by_ref: bool, ty: TyId) -> String {
        match self.current_closure {
            Some(id) if by_ref => {
                let cty = self.c_type(ty);
                format!("(*(({cty}*)(intptr_t)((tn_env{id}*)env)->f{index}))")
            }
            Some(id) => format!("(((tn_env{id}*)env)->f{index})"),
            None => "0".to_string(),
        }
    }

    /// Emits an indirect call through a function *value*: either the internal
    /// closure (`{fn, env}` fat pointer, called with the environment) or a
    /// direct `extern(ABI)` function pointer (`Phase 49 §2.6`, called with no
    /// environment argument).
    pub(crate) fn call_function_value(&mut self, callee: &Operand, args: &[Operand]) -> String {
        let c = self.operand_expr(callee);
        let ty = self.cx.resolve(self.operand_ty(callee));
        let (ret_ty, params, access, abi) = match self.cx.kind(ty).clone() {
            TyKind::Func(sig) => (sig.ret, sig.params, sig.param_access, sig.abi),
            _ => (TyId(0), Vec::new(), Vec::new(), ty::FunctionAbi::Internal),
        };
        // Phase 47 increment F.2: a by-reference parameter of a function *value* is a
        // pointer, exactly as in a named call, so the cast declares `T*` and the
        // argument is the place, which `ref_arg` takes the address of (or forwards
        // when it is already indirect).
        let param_types: Vec<String> = params
            .iter()
            .enumerate()
            .map(|(index, t)| {
                if self.param_access_is_by_ref(&access, index, *t) {
                    format!("{}*", self.c_type(*t))
                } else {
                    self.c_type(*t)
                }
            })
            .collect();
        let args_str: Vec<String> = args
            .iter()
            .enumerate()
            .map(|(index, a)| {
                if self.param_access_is_by_ref(&access, index, self.operand_ty(a)) {
                    self.ref_arg(a)
                } else {
                    self.operand_expr(a)
                }
            })
            .collect();
        if abi != ty::FunctionAbi::Internal {
            // Phase 49 §2.6: an `extern(ABI)` function pointer is called
            // directly, with no hidden environment argument.
            let ret = self.c_type(ret_ty);
            return format!(
                "(({ret} (*)({}))({c}))({})",
                param_types.join(", "),
                args_str.join(", ")
            );
        }
        let ret = self.c_type(ret_ty);
        let mut declared: Vec<String> = vec!["void*".to_string()];
        declared.extend(param_types);
        let mut call_args: Vec<String> = vec![format!("({c}).env")];
        call_args.extend(args_str);
        format!(
            "(({ret} (*)({}))({c}).fn)({})",
            declared.join(", "),
            call_args.join(", ")
        )
    }

    pub(crate) fn emit_term(&mut self, term: &Terminator) {
        match term {
            Terminator::AsyncSuspend { .. } | Terminator::AsyncDestroy => {
                self.unsupported
                    .borrow_mut()
                    .insert("async suspension (LLVM only)".to_string());
            }
            Terminator::Goto(block) => {
                let _ = writeln!(self.out, "    goto bb{block};");
            }
            Terminator::Branch {
                cond,
                then_block,
                else_block,
            } => {
                let cond = self.operand_expr(cond);
                let _ = writeln!(
                    self.out,
                    "    if ({cond}) goto bb{then_block}; else goto bb{else_block};"
                );
            }
            Terminator::Return(Some(op)) => {
                let ret = self.current_ret;
                let expr = self.class_cast(ret, op);
                // A unit operand has no value to return, so it is emitted for
                // its effect only (the arrow-body rewrite makes a void call the
                // operand); returning a void expression is not valid C.
                let unit = matches!(
                    self.cx.kind(self.cx.resolve(self.operand_ty(op))),
                    TyKind::Unit | TyKind::Never
                );
                if unit {
                    let _ = writeln!(self.out, "    {expr};");
                    self.out.push_str("    return;\n");
                } else {
                    let _ = writeln!(self.out, "    return {expr};");
                }
            }
            Terminator::Return(None) => {
                // See the LLVM backend: a value-less `return` in a body that
                // carries a value is a dead path (Phase 05 E0502 covers a
                // reachable one), so it must not fall off the end of the frame.
                let unit = matches!(
                    self.cx.kind(self.cx.resolve(self.current_ret)),
                    TyKind::Unit | TyKind::Never
                );
                if unit {
                    self.out.push_str("    return;\n");
                } else {
                    self.out.push_str("    __builtin_unreachable();\n");
                }
            }
            Terminator::Unreachable => {
                self.out.push_str("    __builtin_unreachable();\n");
            }
        }
    }

    // -- expressions -------------------------------------------------------

    /// A15-08: a counted array fill `[value; count]` is a runtime loop, not a
    /// `count`-element initializer (a large literal must not reach clang as a
    /// giant compound literal).
    fn emit_array_repeat(&mut self, dest: LocalId, value: &Operand, count: u64, _ty: TyId) {
        let value_expr = self.operand_expr(value);
        // A fixed array is emitted as a struct with one `f` array field.
        let dest_expr = if self.indirect.contains(&dest) {
            format!("l{dest}->f")
        } else {
            format!("l{dest}.f")
        };
        let site = self.c_temp;
        self.c_temp += 1;
        let _ = writeln!(
            self.out,
            "    for (int64_t __rep{site} = 0; __rep{site} < {count}; __rep{site}++) {{"
        );
        let _ = writeln!(self.out, "        {dest_expr}[__rep{site}] = {value_expr};");
        self.out.push_str("    }\n");
    }

    /// A07-11: an aggregate whose C zero-initializer (`{0}`) recurses through
    /// nested by-value levels. `memset` zeroes it without that recursion.
    fn memset_zeroed(&self, ty: TyId) -> bool {
        matches!(
            self.cx.kind(self.cx.resolve(ty)),
            TyKind::Struct(..)
                | TyKind::Array(..)
                | TyKind::Tuple(..)
                | TyKind::Enum(..)
                | TyKind::Optional(..)
                | TyKind::Result(..)
                | TyKind::Vector(..)
                | TyKind::Matrix(..)
                | TyKind::Simd(..)
                | TyKind::Mask(..)
                | TyKind::Distinct(_)
        )
    }

    pub(crate) fn operand_expr(&self, op: &Operand) -> String {
        match op {
            Operand::Copy(local) | Operand::Move(local) => {
                if self.indirect.contains(local) {
                    format!("(*l{local})")
                } else {
                    format!("l{local}")
                }
            }
            Operand::Const(constant, ty) => self.const_expr(constant, *ty),
        }
    }

    pub(crate) fn const_expr(&self, constant: &hir::Const, ty: TyId) -> String {
        match constant {
            hir::Const::Int(value) => format!("(({}){})", self.c_type(ty), value),
            hir::Const::Float(value) => {
                // A C floating literal needs a `.` or an exponent: Rust's `Display`
                // spells a large integral value in full (`1e308` becomes 309 digits),
                // which C reads as an out-of-range *integer* literal. `{:?}` keeps the
                // shortest round-tripping form and always spells a float, and the
                // non-finite constants (which no source literal can write) fall back to
                // IEEE division rather than to text C would not accept.
                let literal = if value.is_finite() {
                    format!("{value:?}")
                } else if value.is_nan() {
                    "(0.0 / 0.0)".to_string()
                } else if *value > 0.0 {
                    "(1.0 / 0.0)".to_string()
                } else {
                    "(-1.0 / 0.0)".to_string()
                };
                format!("(({}){})", self.c_type(ty), literal)
            }
            hir::Const::Bool(value) => format!("((uint8_t){})", if *value { 1 } else { 0 }),
            hir::Const::Char(value) => format!("((uint32_t){})", *value as u32),
            hir::Const::Str(value) => {
                format!(
                    "((tn_string){{ (const char*){}, (int64_t){} }})",
                    c_string_literal(value),
                    value.len()
                )
            }
            hir::Const::Unit => "0".to_string(),
            // `undefined`: materialized as zero-filled storage (Phase 45).
            hir::Const::Undef => self.zero_init_expr(ty),
        }
    }

    /// `(bits, signed)` for a scalar integer type (`Int`/`Uint`), `None` for
    /// every other type (a float, a vector, `char`, …).
    fn int_kind_of(&self, ty: TyId) -> Option<(u32, bool)> {
        match self.cx.kind(self.cx.resolve(ty)) {
            TyKind::Int(i) => Some((
                match i {
                    ty::IntTy::I8 => 8,
                    ty::IntTy::I16 => 16,
                    ty::IntTy::I32 => 32,
                    ty::IntTy::I64 => 64,
                    ty::IntTy::Isize => self.cx.pointer_bits(),
                },
                true,
            )),
            TyKind::Uint(u) => Some((
                match u {
                    ty::UintTy::U8 => 8,
                    ty::UintTy::U16 => 16,
                    ty::UintTy::U32 => 32,
                    ty::UintTy::U64 => 64,
                    ty::UintTy::Usize => self.cx.pointer_bits(),
                },
                false,
            )),
            _ => None,
        }
    }

    /// Checked integer arithmetic (Phase 03 rev 17, D3/RC-10): a GNU statement
    /// expression that traps via `tn_arith_trap` before a `+`/`-`/`*` wrap, a
    /// division by zero, `MIN / -1`, or a shift count >= the width. Returns
    /// `None` for an operator that needs no check (a float, a comparison, …).
    fn checked_int_arith(
        &self,
        op: ast::BinOp,
        a: &str,
        b: &str,
        ty: TyId,
        bits: u32,
        signed: bool,
    ) -> Option<String> {
        let cty = self.c_type(ty);
        let body = match op {
            ast::BinOp::Add | ast::BinOp::Sub | ast::BinOp::Mul => {
                let bi = match op {
                    ast::BinOp::Add => "add",
                    ast::BinOp::Sub => "sub",
                    _ => "mul",
                };
                format!(
                    "{cty} __r; if (__builtin_{bi}_overflow(__a, __b, &__r)) \
                     tn_arith_trap(0); __r;"
                )
            }
            ast::BinOp::Div | ast::BinOp::Rem => {
                let o = if matches!(op, ast::BinOp::Div) {
                    "/"
                } else {
                    "%"
                };
                let min = if signed {
                    let m = match bits {
                        8 => "INT8_MIN",
                        16 => "INT16_MIN",
                        32 => "INT32_MIN",
                        _ => "INT64_MIN",
                    };
                    format!("if (__a == {m} && __b == -1) tn_arith_trap(0); ")
                } else {
                    String::new()
                };
                format!("if (__b == 0) tn_arith_trap(1); {min}__a {o} __b;")
            }
            ast::BinOp::Shl => {
                // A signed `<<` whose result overflows is UB in C but defined
                // (modular) in LLVM `shl`; shift through the unsigned type so
                // both backends agree.
                let ucty = match bits {
                    8 => "uint8_t",
                    16 => "uint16_t",
                    32 => "uint32_t",
                    _ => "uint64_t",
                };
                format!(
                    "if ((uint64_t)__b >= {bits}u) tn_arith_trap(2); \
                     ({cty})(({ucty})__a << __b);"
                )
            }
            ast::BinOp::Shr => {
                format!("if ((uint64_t)__b >= {bits}u) tn_arith_trap(2); __a >> __b;")
            }
            _ => return None,
        };
        Some(format!(
            "({{ {cty} __a = ({a}); {cty} __b = ({b}); {body} }})"
        ))
    }

    pub(crate) fn rvalue_expr(&mut self, rvalue: &Rvalue) -> String {
        match rvalue {
            Rvalue::CaptureTake { .. }
            | Rvalue::AsyncPoll { .. }
            | Rvalue::AsyncTake { .. }
            | Rvalue::AsyncRun { .. }
            | Rvalue::AsyncScopeEnter => {
                self.unsupported
                    .borrow_mut()
                    .insert("async suspension (LLVM only)".to_string());
                "0".to_string()
            }
            // Phase 52 (`unknown`): the C backend is frozen (ENG-5.3) and has no
            // representation for the box; `c_type` already reported E0704 for the
            // value, so an accepted program never reaches this arm.
            Rvalue::UnknownCtor { ty, .. } | Rvalue::UnknownPayload { ty, .. } => {
                self.note_unsupported(*ty);
                "0".to_string()
            }
            // BLK-3 slice 1: the C backend is frozen (ENG-5.3) and does not model a
            // place binding. The diagnostic is the internal E9003 (the same
            // "not representable" path `unknown` uses), never an ICE.
            Rvalue::PlaceFromPtr { .. } => {
                self.unsupported
                    .borrow_mut()
                    .insert(ty::PLACE_TYPE_TEXT.to_string());
                "0".to_string()
            }
            // Typed in-place drop glue (Phase 50 I4) is emitted as a statement
            // by `emit_stmt`; it has no value.
            Rvalue::DropRange { .. } => "((void)0)".to_string(),
            Rvalue::Use(op) => self.operand_expr(op),
            Rvalue::GlobalLoad { def, .. } => self.global_symbol(*def),
            Rvalue::GlobalAddr { def, .. } => format!("(&{})", self.global_symbol(*def)),
            Rvalue::StaticLoad { id, .. } => id.name.clone(),
            // Phase 49 §2.6: a materialized `extern(ABI)` function item is its
            // function designator, which decays to the matching C function
            // pointer in any value context.
            Rvalue::FnAddr { name, .. } => name.clone(),
            // `address_of(storage)` (Phase 45 increment 9): the address of
            // the persistent symbol. Class-typed storage mirrors the
            // class-local `AddressOf` rule — the handle's pointee, not the
            // storage cell.
            Rvalue::StorageAddr { target } => match target {
                mir::StorageRef::Global(g) => {
                    let ty = self
                        .tables
                        .global_tys
                        .get(&g.decl)
                        .copied()
                        .unwrap_or(TyId(0));
                    let sym = self.global_symbol(g.decl);
                    if matches!(self.cx.kind(self.cx.resolve(ty)), TyKind::Class(_, _)) {
                        format!("((int64_t){sym})")
                    } else {
                        format!("((int64_t)(&{sym}))")
                    }
                }
                mir::StorageRef::Static(id) => {
                    if matches!(self.cx.kind(self.cx.resolve(id.ty)), TyKind::Class(_, _)) {
                        format!("((int64_t){})", id.name)
                    } else {
                        format!("((int64_t)(&{}))", id.name)
                    }
                }
            },
            Rvalue::Binary(op, a, b) => {
                // Phase 30 §2.14 (rev 4): `vec == vec`/`!=` compare all lanes and
                // yield a `bool`; a plain `(a == b)` on the aggregate is a C error.
                let ty = self.operand_ty(a);
                let resolved = self.cx.kind(self.cx.resolve(ty)).clone();
                if matches!(
                    *op,
                    ast::BinOp::BitAnd | ast::BinOp::BitOr | ast::BinOp::BitXor
                ) && matches!(resolved, TyKind::Mask(_))
                {
                    // Phase 31 §3: `mask<N>` bitwise ops are lane-wise (a compound
                    // literal); a plain `&` on the aggregate is a C error.
                    let name = self.c_type(ty);
                    let lanes = self.lanes_of(ty);
                    let a = self.operand_expr(a);
                    let b = self.operand_expr(b);
                    let op_str = c_binop(*op);
                    let parts: Vec<String> = (0..lanes.max(0))
                        .map(|i| format!("(({a}).f[{i}] {op_str} ({b}).f[{i}])"))
                        .collect();
                    format!("(({name}){{ .f = {{ {} }} }})", parts.join(", "))
                } else if matches!(*op, ast::BinOp::Eq | ast::BinOp::Ne)
                    && matches!(resolved, TyKind::Str)
                {
                    // Phase 03 §5.11: string equality compares the bytes (runtime helper).
                    let a = self.operand_expr(a);
                    let b = self.operand_expr(b);
                    let eq = format!("tn_string_eq({a}, {b})");
                    if matches!(*op, ast::BinOp::Eq) {
                        eq
                    } else {
                        format!("(!{eq})")
                    }
                } else if matches!(*op, ast::BinOp::Eq | ast::BinOp::Ne)
                    && matches!(resolved, TyKind::Vector(_, _))
                {
                    let lanes = self.lanes_of(ty);
                    let a = self.operand_expr(a);
                    let b = self.operand_expr(b);
                    let (op_str, join) = if matches!(*op, ast::BinOp::Eq) {
                        ("==", " && ")
                    } else {
                        ("!=", " || ")
                    };
                    let parts: Vec<String> = (0..lanes.max(0))
                        .map(|i| format!("(({a}).f[{i}] {op_str} ({b}).f[{i}])"))
                        .collect();
                    if parts.is_empty() {
                        "true".to_string()
                    } else {
                        format!("({})", parts.join(join))
                    }
                } else {
                    let a = self.operand_expr(a);
                    let b = self.operand_expr(b);
                    // Phase 03 rev 17 (D3/RC-10): integer `+`/`-`/`*` overflow,
                    // `/`/`%` by zero, `MIN / -1`, and a wide shift trap instead
                    // of wrapping (the LLVM backend calls the same runtime trap).
                    if let Some((bits, signed)) = self.int_kind_of(ty) {
                        if let Some(checked) = self.checked_int_arith(*op, &a, &b, ty, bits, signed)
                        {
                            checked
                        } else {
                            format!("({a} {} {b})", c_binop(*op))
                        }
                    } else {
                        format!("({a} {} {b})", c_binop(*op))
                    }
                }
            }
            Rvalue::Unary(op, a) => {
                // Phase 30 §2.16/§2.17: a vector operand is negated (or
                // complemented) lane-wise, like `Rvalue::VectorBinOp`; a plain
                // `(-a)` on the aggregate is a C error.
                let ty = self.operand_ty(a);
                let vector = matches!(
                    self.cx.kind(self.cx.resolve(ty)),
                    TyKind::Vector(_, _) | TyKind::Simd(_, _)
                );
                if vector {
                    let name = self.c_type(ty);
                    let lanes = self.lanes_of(ty);
                    let a = self.operand_expr(a);
                    let op_str = c_unop(*op);
                    let parts: Vec<String> = (0..lanes.max(0))
                        .map(|i| format!("({op_str}({a}).f[{i}])"))
                        .collect();
                    format!("(({name}){{ .f = {{ {} }} }})", parts.join(", "))
                } else {
                    let a = self.operand_expr(a);
                    format!("({}{a})", c_unop(*op))
                }
            }
            Rvalue::Field(op, field, ty) => self.field_read(op, *field, *ty),
            Rvalue::MoveField { base, path, ty } => {
                let field = path.first().copied().unwrap_or(resolve::DefId(0));
                self.field_read(base, field, *ty)
            }
            Rvalue::MoveIndex { base, index, ty } => self.index_const_read(base, *index, *ty),
            Rvalue::Call {
                def, name, args, ..
            } => {
                let params = self
                    .tables
                    .fn_sigs
                    .get(def)
                    .map(|sig| sig.params.clone())
                    .unwrap_or_default();
                let rendered: Vec<String> = args
                    .iter()
                    .enumerate()
                    .map(|(i, a)| {
                        if self.param_is_by_ref(*def, i) {
                            self.ref_arg(a)
                        } else {
                            match params.get(i) {
                                Some(expected) => self.class_cast(*expected, a),
                                None => self.operand_expr(a),
                            }
                        }
                    })
                    .collect();
                format!("{name}({})", rendered.join(", "))
            }
            Rvalue::Print(op) => self.print_call(op),
            Rvalue::Println(op) => {
                let call = self.print_call(op);
                format!("({call}, tn_print_str(\"\\n\", 1))")
            }
            Rvalue::StringClone(op) => format!("tn_string_clone({})", self.operand_expr(op)),
            Rvalue::StructCtor { def, args, ty } => {
                let resolved = self.cx.resolve(*ty);
                if let TyKind::Class(cdef, csubsts) = self.cx.kind(resolved).clone() {
                    let args: Vec<String> = args.iter().map(|a| self.operand_expr(a)).collect();
                    let key = self.class_key(cdef, &csubsts);
                    return format!("tn_cnew_{key}({})", args.join(", "));
                }
                let mut init = String::new();
                let fields = self
                    .tables
                    .struct_fields
                    .get(def)
                    .cloned()
                    .unwrap_or_default();
                for (index, arg) in args.iter().enumerate() {
                    if index > 0 {
                        init.push_str(", ");
                    }
                    let arg_expr = self.operand_expr(arg);
                    let value = match fields.get(index).and_then(|(_, _, ft)| {
                        ty::physical_matrix_dims(self.cx, self.tables, *def, *ft)
                            .map(|dims| (dims, *ft))
                    }) {
                        Some(((pr, pc), ft)) => {
                            let elem = self.matrix_parts(ft).map(|(e, _, _)| e).unwrap_or(TyId(0));
                            let phys_name = format!("tn_mat_{}_{}_{}", elem.0, pr, pc);
                            self.transpose_to_physical(&arg_expr, &phys_name, pc, pr)
                        }
                        None => arg_expr,
                    };
                    let _ = write!(init, ".f{index} = {value}");
                }
                format!("(({}){{ {init} }})", self.c_type(*ty))
            }
            Rvalue::AccessRef { base, .. } => self.operand_expr(base),
            Rvalue::AccessIndexRef { base, .. } => self.operand_expr(base),
            Rvalue::MaybeCtor { some, value, ty } => {
                let name = self.c_type(*ty);
                match (some, value) {
                    (true, Some(op)) => {
                        // A class payload is a pointer to a *different* nominal type
                        // than a downcast's source operand, and C needs that cast
                        // written out (the LLVM backend's pointers are opaque).
                        let payload_class = match self.cx.kind(self.cx.resolve(*ty)).clone() {
                            TyKind::Optional(inner)
                                if matches!(
                                    self.cx.kind(self.cx.resolve(inner)),
                                    TyKind::Class(..)
                                ) =>
                            {
                                Some(self.c_type(inner))
                            }
                            _ => None,
                        };
                        let expr = self.operand_expr(op);
                        let expr = match payload_class {
                            Some(inner) => format!("(({inner})({expr}))"),
                            None => expr,
                        };
                        format!("(({name}){{ .present = 1, .value = {expr} }})")
                    }
                    _ => format!("(({name}){{ .present = 0 }})"),
                }
            }
            Rvalue::HasVariant { value, variant, .. } => {
                let base = self.operand_expr(value);
                // A bare binding on an enum scrutinee always matches and
                // binds the whole value (G07 core); only the test is
                // vacuous, the binding itself is a plain copy.
                if matches!(variant, VariantRef::OptionalSome)
                    && matches!(
                        self.cx.kind(self.cx.resolve(self.operand_ty(value))),
                        TyKind::Enum(..)
                    )
                {
                    return "(1)".to_string();
                }
                match variant {
                    VariantRef::OptionalSome => format!("(({base}).present)"),
                    VariantRef::ResultOk => format!("(({base}).is_ok)"),
                    VariantRef::ResultErr => format!("(!({base}).is_ok)"),
                    // User-defined enum discriminant test (G07 core). A
                    // `@repr` enum is a scalar, tested directly (Phase 46/§3.2).
                    VariantRef::User(v) => {
                        let disc = ty::enum_discriminant(self.defs, self.tables, *v);
                        let repr = self
                            .defs
                            .get(*v)
                            .parent
                            .is_some_and(|d| self.tables.enum_repr.contains_key(&d));
                        if repr {
                            format!("(({base}) == {disc})")
                        } else {
                            format!("(({base}).tag == {disc})")
                        }
                    }
                }
            }
            Rvalue::Payload {
                value,
                variant,
                index,
                ..
            } => {
                let base = self.operand_expr(value);
                match variant {
                    VariantRef::OptionalSome => format!("(({base}).value)"),
                    VariantRef::ResultOk => format!("(({base}).ok)"),
                    VariantRef::ResultErr => format!("(({base}).err)"),
                    // User-defined enum payload read (G07 core): the
                    // discriminant selects the union member, `index` the
                    // field within the variant.
                    VariantRef::User(v) => {
                        let disc = ty::enum_discriminant(self.defs, self.tables, *v);
                        format!("(({base}).payload.v{disc}.f{index})")
                    }
                }
            }
            // Pattern-level payload move (Phase 28 I7): the read is identical
            // to `Payload`; the source neutralization is emitted by the
            // `Stmt::Assign` path.
            Rvalue::MovePayload {
                base,
                variant,
                index,
                ..
            } => {
                let base = self.operand_expr(base);
                match variant {
                    VariantRef::OptionalSome => format!("(({base}).value)"),
                    VariantRef::ResultOk => format!("(({base}).ok)"),
                    VariantRef::ResultErr => format!("(({base}).err)"),
                    VariantRef::User(v) => {
                        let disc = ty::enum_discriminant(self.defs, self.tables, *v);
                        format!("(({base}).payload.v{disc}.f{index})")
                    }
                }
            }
            Rvalue::ResultCtor { is_ok, value, ty } => {
                let name = self.c_type(*ty);
                // A unit payload has no C object to name, so the member takes the
                // placeholder byte its declaration used (`uint8_t`).
                let unit_payload = match self.cx.kind(self.cx.resolve(*ty)) {
                    TyKind::Result(ok, err) => {
                        let payload = if *is_ok { ok } else { err };
                        matches!(
                            self.cx.kind(self.cx.resolve(*payload)),
                            TyKind::Unit | TyKind::Never
                        )
                    }
                    _ => false,
                };
                let operand = if unit_payload {
                    "0".to_string()
                } else {
                    self.operand_expr(value)
                };
                if *is_ok {
                    format!("(({name}){{ .is_ok = 1, .ok = {operand} }})")
                } else {
                    format!("(({name}){{ .is_ok = 0, .err = {operand} }})")
                }
            }
            // User-defined enum construction (G07 core): tag plus chained
            // designators into the variant's union member. Fieldless
            // variants are tag-only.
            Rvalue::EnumCtor { variant, args, ty } => {
                let name = self.c_type(*ty);
                let disc = ty::enum_discriminant(self.defs, self.tables, *variant);
                // A `@repr` enum is a scalar: the value is its discriminant
                // (Phase 46/§3.2). Fieldless, so `args` is always empty.
                let repr = self
                    .defs
                    .get(*variant)
                    .parent
                    .is_some_and(|d| self.tables.enum_repr.contains_key(&d));
                if repr {
                    format!("(({name}){disc})")
                } else if args.is_empty() {
                    format!("(({name}){{ .tag = {disc} }})")
                } else {
                    let mut init = format!(".tag = {disc}");
                    for (index, arg) in args.iter().enumerate() {
                        let _ = write!(
                            init,
                            ", .payload.v{disc}.f{index} = {}",
                            self.operand_expr(arg)
                        );
                    }
                    format!("(({name}){{ {init} }})")
                }
            }
            Rvalue::ClosureCtor { id, captures, .. } => self.closure_ctor(*id, captures),
            Rvalue::EnvLoad { index, by_ref, ty } => self.env_load(*index, *by_ref, *ty),
            Rvalue::EnvAddr { index, ty } => self.env_addr(*index, *ty),
            Rvalue::CallClosure { callee, args, .. } => self.call_function_value(callee, args),
            Rvalue::VirtualCall {
                recv,
                slot,
                args,
                ty,
                ..
            } => {
                let recv_expr = self.operand_expr(recv);
                let recv_ty = self.operand_ty(recv);
                let vt = format!("__vt{}", self.c_temp);
                self.c_temp += 1;
                let _ = writeln!(self.out, "    void* {vt} = ({recv_expr})->__vtable;");
                let ret = self.c_type(*ty);
                let mut params: Vec<String> = vec![self.c_type(recv_ty)];
                params.extend(args.iter().map(|a| self.c_type(self.operand_ty(a))));
                let mut call_args: Vec<String> = vec![recv_expr.clone()];
                call_args.extend(args.iter().map(|a| self.operand_expr(a)));
                format!(
                    "(({ret} (*)({}))((void**){vt})[{slot}])({})",
                    params.join(", "),
                    call_args.join(", ")
                )
            }
            Rvalue::InterfaceCtor { value, iface, .. } => {
                let (concrete, substs, is_class) = match self
                    .cx
                    .kind(self.cx.resolve(self.operand_ty(value)))
                    .clone()
                {
                    TyKind::Class(def, substs) => (def, substs, true),
                    TyKind::Struct(def, substs) => (def, substs, false),
                    _ => (DefId(u32::MAX), GenericArgs::types_only(Vec::new()), false),
                };
                // Class handles are already pointers; struct values are
                // addressed (the interface stores a pointer to the object).
                let data = if is_class {
                    self.operand_expr(value)
                } else {
                    match value {
                        Operand::Copy(local) | Operand::Move(local) => format!("(&l{local})"),
                        _ => format!("(&({}))", self.operand_expr(value)),
                    }
                };
                // A generic implementer's table is per instantiation
                // (Phase 50 I4 / P50-I4-R2); a nominal one has a single table.
                let suffix = self.itable_suffix(concrete, &substs);
                format!(
                    "((tn_iface){{ .data = (void*)({data}), .itable = (void*)tn_it_{}_{}{} }})",
                    concrete.0, iface.0, suffix
                )
            }
            Rvalue::InterfaceData { value, ty } => {
                // Phase 52 52C §49: the object behind the interface value, cast to the
                // target handle's own type (C wants that written out).
                let recv = self.operand_expr(value);
                let target = self.c_type(*ty);
                if matches!(self.cx.kind(self.cx.resolve(*ty)), TyKind::Struct(..)) {
                    // A struct target is the object that pointer addresses (the
                    // checker admitted the copy, §49).
                    format!("(*(({target}*)(({recv}).data)))")
                } else {
                    format!("(({target})(({recv}).data))")
                }
            }
            Rvalue::InterfaceCall {
                recv,
                slot,
                args,
                arg_access,
                ty,
                ..
            } => {
                let recv_expr = self.operand_expr(recv);
                let ifv = format!("__if{}", self.c_temp);
                self.c_temp += 1;
                let _ = writeln!(self.out, "    tn_iface {ifv} = {recv_expr};");
                let ret = self.c_type(*ty);
                let mut params: Vec<String> = vec!["void*".to_string()];
                let mut call_args: Vec<String> = vec![format!("{ifv}.data")];
                for (index, a) in args.iter().enumerate() {
                    // A by-reference contract parameter receives the
                    // argument's address, as a static call passes it.
                    if matches!(arg_access.get(index), Some(hir::HirAccess::Write)) {
                        params.push(format!("{}*", self.c_type(self.operand_ty(a))));
                        call_args.push(self.ref_arg(a));
                    } else {
                        params.push(self.c_type(self.operand_ty(a)));
                        call_args.push(self.operand_expr(a));
                    }
                }
                format!(
                    "(({ret} (*)({}))((void**){ifv}.itable)[{slot}])({})",
                    params.join(", "),
                    call_args.join(", ")
                )
            }
            Rvalue::Nop => "0".to_string(),
            Rvalue::ArrayRepeat { ty, .. } => {
                // The statement form is emitted by `emit_array_repeat`; a value
                // position here would need a materialized array, which the
                // lowering does not produce (it always assigns to a temp).
                self.note_unsupported(*ty);
                "0".to_string()
            }
            Rvalue::ArrayCtor { elems, ty } => {
                // Phase 54 §2.6 item 1: a `[T; N]`-typed literal is a C compound
                // literal; a slice literal keeps its statement lowering.
                if matches!(self.cx.kind(self.cx.resolve(*ty)), TyKind::Array(..)) {
                    let name = self.c_type(*ty);
                    let init: Vec<String> = elems.iter().map(|e| self.operand_expr(e)).collect();
                    // The array is a struct with one array field.
                    format!("(({name}){{ {{ {} }} }})", init.join(", "))
                } else {
                    elems
                        .first()
                        .map(|e| self.operand_expr(e))
                        .unwrap_or_else(|| "0".to_string())
                }
            }
            Rvalue::TupleCtor { elems, ty } => {
                // The empty tuple is the unit value: `void` is not a C object
                // type, so the placeholder byte stands in (§6.3 `Result<void, E>`).
                if elems.is_empty() {
                    return "0".to_string();
                }
                let name = self.c_type(*ty);
                let init: Vec<String> = elems
                    .iter()
                    .enumerate()
                    .map(|(index, e)| format!(".f{index} = {}", self.operand_expr(e)))
                    .collect();
                format!("(({name}){{ {} }})", init.join(", "))
            }
            Rvalue::TupleField { value, index, .. } => {
                // A slice view is `{ T* ptr; int64_t len; }` with *named* fields,
                // so its length half is `.len` rather than `.f1` (Phase 50 §6.3.3).
                let base = self
                    .cx
                    .kind(self.cx.resolve(self.operand_ty(value)))
                    .clone();
                // A `string` value is the same `{ ptr, len }` shape (Phase 03 §5.11).
                if matches!(
                    base,
                    TyKind::Slice(_) | TyKind::OwnedSlice(_) | TyKind::RawColumn(_) | TyKind::Str
                ) {
                    let field = if *index == 0 { "ptr" } else { "len" };
                    return format!("(({}).{field})", self.operand_expr(value));
                }
                // A range aggregate is `{ start, end }` for the same reason, so an
                // endpoint member reads `.start`/`.end` (Phase 50 §3.3).
                if matches!(
                    base,
                    TyKind::Range(_, _) | TyKind::RangeTo(_, _) | TyKind::RangeFrom(_)
                ) {
                    let field = if *index == 0 { "start" } else { "end" };
                    return format!("(({}).{field})", self.operand_expr(value));
                }
                format!("(({}).f{index})", self.operand_expr(value))
            }
            Rvalue::VectorCtor { args, splat, ty } => {
                let name = self.c_type(*ty);
                let lanes = self.lanes_of(*ty);
                let vals: Vec<String> = if *splat {
                    match args.first() {
                        Some(arg) => {
                            let v = self.operand_expr(arg);
                            vec![v; lanes.max(0) as usize]
                        }
                        None => Vec::new(),
                    }
                } else {
                    args.iter().map(|a| self.operand_expr(a)).collect()
                };
                format!("(({name}){{ .f = {{ {} }} }})", vals.join(", "))
            }
            Rvalue::VectorSwizzle { value, lanes, ty } => {
                let v = self.operand_expr(value);
                let result_is_aggregate = matches!(
                    self.cx.kind(self.cx.resolve(*ty)),
                    TyKind::Vector(_, _) | TyKind::Simd(_, _)
                );
                if !result_is_aggregate && lanes.len() == 1 {
                    format!("(({v}).f[{}])", lanes[0])
                } else {
                    let name = self.c_type(*ty);
                    let parts: Vec<String> =
                        lanes.iter().map(|l| format!("({v}).f[{l}]")).collect();
                    format!("(({name}){{ .f = {{ {} }} }})", parts.join(", "))
                }
            }
            // SPEC-GAP (Phase 30 §2.14): the overflow behaviour of a **vector**
            // integer `+`/`-`/`*` is unspecified, so it stays a plain C lane
            // expression (signed-overflow UB). Scalar integer arithmetic traps
            // (Phase 03 rev 17, D3); this vector path deliberately does not.
            Rvalue::VectorBinOp {
                op,
                lhs,
                rhs,
                splat,
                ty,
            } => {
                let name = self.c_type(*ty);
                let lanes = self.lanes_of(*ty);
                let op_str = c_binop(*op);
                let l = self.operand_expr(lhs);
                let r = self.operand_expr(rhs);
                let mut parts = Vec::new();
                for i in 0..lanes.max(0) {
                    let le = match splat {
                        mir::VecSplat::Left => l.clone(),
                        _ => format!("({l}).f[{i}]"),
                    };
                    let re = match splat {
                        mir::VecSplat::Right => r.clone(),
                        _ => format!("({r}).f[{i}]"),
                    };
                    parts.push(format!("({le} {op_str} {re})"));
                }
                format!("(({name}){{ .f = {{ {} }} }})", parts.join(", "))
            }
            Rvalue::VectorReduceAdd { value, .. } => {
                let v = self.operand_expr(value);
                let lanes = self.lanes_of(self.operand_ty(value));
                let parts: Vec<String> =
                    (0..lanes.max(0)).map(|i| format!("({v}).f[{i}]")).collect();
                format!("({})", parts.join(" + "))
            }
            Rvalue::SimdCompare { op, lhs, rhs, ty } => {
                let name = self.c_type(*ty);
                let lanes = self.lanes_of(*ty);
                let l = self.operand_expr(lhs);
                let r = self.operand_expr(rhs);
                let op_str = c_binop(*op);
                let parts: Vec<String> = (0..lanes.max(0))
                    .map(|i| format!("(({l}).f[{i}] {op_str} ({r}).f[{i}] ? 1u : 0u)"))
                    .collect();
                format!("(({name}){{ .f = {{ {} }} }})", parts.join(", "))
            }
            Rvalue::SimdSelect { mask, a, b, ty } => {
                let name = self.c_type(*ty);
                let lanes = self.lanes_of(*ty);
                let m = self.operand_expr(mask);
                let x = self.operand_expr(a);
                let y = self.operand_expr(b);
                let parts: Vec<String> = (0..lanes.max(0))
                    .map(|i| format!("(({m}).f[{i}] ? ({x}).f[{i}] : ({y}).f[{i}])"))
                    .collect();
                format!("(({name}){{ .f = {{ {} }} }})", parts.join(", "))
            }
            Rvalue::SimdReduce { op, value, ty } => {
                let v = self.operand_expr(value);
                let lanes = self.lanes_of(self.operand_ty(value));
                if matches!(op, hir::ReduceOp::Add) {
                    let parts: Vec<String> =
                        (0..lanes.max(0)).map(|i| format!("({v}).f[{i}]")).collect();
                    return format!("({})", parts.join(" + "));
                }
                if matches!(op, hir::ReduceOp::And) || matches!(op, hir::ReduceOp::Or) {
                    let sym = if matches!(op, hir::ReduceOp::And) {
                        "&"
                    } else {
                        "|"
                    };
                    let parts: Vec<String> =
                        (0..lanes.max(0)).map(|i| format!("({v}).f[{i}]")).collect();
                    return format!("({})", parts.join(&format!(" {sym} ")));
                }
                if let TyKind::Float(float_ty) = self.cx.kind(self.cx.resolve(*ty)) {
                    let name = match (op, float_ty) {
                        (hir::ReduceOp::Min, ty::FloatTy::F32) => "tn_min_f32",
                        (hir::ReduceOp::Min, ty::FloatTy::F64) => "tn_min_f64",
                        (hir::ReduceOp::Max, ty::FloatTy::F32) => "tn_max_f32",
                        (hir::ReduceOp::Max, ty::FloatTy::F64) => "tn_max_f64",
                        _ => unreachable!("non-min/max float reduction"),
                    };
                    let mut acc = format!("({v}).f[0]");
                    for i in 1..lanes.max(1) {
                        acc = format!("{name}({acc}, ({v}).f[{i}])");
                    }
                    return acc;
                }
                let cmp = if matches!(op, hir::ReduceOp::Min) {
                    "<"
                } else {
                    ">"
                };
                let mut acc = format!("({v}).f[0]");
                for i in 1..lanes.max(1) {
                    acc = format!("(({acc} {cmp} ({v}).f[{i}]) ? {acc} : ({v}).f[{i}])");
                }
                acc
            }
            Rvalue::MaskTest { op, value, .. } => {
                let m = self.operand_expr(value);
                let lanes = self.lanes_of(self.operand_ty(value));
                let terms: Vec<String> = (0..lanes.max(0))
                    .map(|i| format!("(({m}).f[{i}] != 0)"))
                    .collect();
                match op {
                    hir::MaskTestOp::All => format!("({})", terms.join(" && ")),
                    hir::MaskTestOp::None => format!("!({})", terms.join(" || ")),
                    hir::MaskTestOp::Any => format!("({})", terms.join(" || ")),
                }
            }
            Rvalue::SimdLoad { slice, index, ty } => {
                let n = self.lanes_of(*ty);
                let sty = self.c_type(*ty);
                let se = self.operand_expr(slice);
                let idx = self.operand_expr(index);
                let tmp = format!("__sl{}", self.c_temp);
                self.c_temp += 1;
                let _ = writeln!(
                    self.out,
                    "    tn_bounds_check_range((int64_t)({idx}), (int64_t)({n}), (int64_t)(({se}).len));"
                );
                let _ = writeln!(self.out, "    {sty} {tmp};");
                for i in 0..n.max(0) {
                    let _ = writeln!(self.out, "    {tmp}.f[{i}] = ({se}).ptr[({idx}) + {i}];");
                }
                tmp
            }
            Rvalue::SimdStore {
                slice,
                index,
                value,
                ..
            } => {
                let n = self.lanes_of(self.operand_ty(value));
                let se = self.operand_expr(slice);
                let idx = self.operand_expr(index);
                let v = self.operand_expr(value);
                let _ = writeln!(
                    self.out,
                    "    tn_bounds_check_range((int64_t)({idx}), (int64_t)({n}), (int64_t)(({se}).len));"
                );
                for i in 0..n.max(0) {
                    let _ = writeln!(self.out, "    ({se}).ptr[({idx}) + {i}] = ({v}).f[{i}];");
                }
                "0".to_string()
            }
            Rvalue::Gather { slice, indices, ty } => {
                let n = self.lanes_of(*ty);
                let sty = self.c_type(*ty);
                let se = self.operand_expr(slice);
                let ie = self.operand_expr(indices);
                let tmp = format!("__g{}", self.c_temp);
                self.c_temp += 1;
                let _ = writeln!(self.out, "    {sty} {tmp};");
                for j in 0..n.max(0) {
                    let _ = writeln!(
                        self.out,
                        "    {{ int64_t __i = (int64_t)(({ie}).f[{j}]); \
                         tn_bounds_check(__i, (int64_t)(({se}).len)); \
                         {tmp}.f[{j}] = ({se}).ptr[__i]; }}"
                    );
                }
                tmp
            }
            Rvalue::Scatter {
                slice,
                indices,
                values,
                ..
            } => {
                let n = self.lanes_of(self.operand_ty(values));
                let se = self.operand_expr(slice);
                let ie = self.operand_expr(indices);
                let ve = self.operand_expr(values);
                for j in 0..n.max(0) {
                    let _ = writeln!(
                        self.out,
                        "    {{ int64_t __i = (int64_t)(({ie}).f[{j}]); \
                         tn_bounds_check(__i, (int64_t)(({se}).len)); \
                         ({se}).ptr[__i] = ({ve}).f[{j}]; }}"
                    );
                }
                "0".to_string()
            }
            Rvalue::PlaceAddr { base, path } => {
                let ptr = self.access_place_addr(base, path);
                format!("((int64_t){ptr})")
            }
            Rvalue::IndexAddr {
                base,
                index,
                unchecked,
            } => {
                let b = self.operand_expr(base);
                let i = self.operand_expr(index);
                let addr = format!("((int64_t)(&({b}).ptr[{i}]))");
                if *unchecked {
                    addr
                } else {
                    format!("(tn_bounds_check((int64_t)({i}), (int64_t)(({b}).len)), {addr})")
                }
            }
            Rvalue::AddressOf(op) => match op {
                Operand::Copy(l) | Operand::Move(l) => {
                    let is_class = self
                        .local_ty
                        .get(l)
                        .map(|t| matches!(self.cx.kind(self.cx.resolve(*t)), TyKind::Class(_, _)))
                        .unwrap_or(false);
                    if self.indirect.contains(l) || is_class {
                        format!("((int64_t)l{l})")
                    } else {
                        format!("((int64_t)(&l{l}))")
                    }
                }
                _ => "0".to_string(),
            },
            Rvalue::LayoutOf { of, is_align } => {
                let (size, align) = self.layout_of(*of);
                let value = if *is_align { align } else { size };
                format!("((int64_t){value})")
            }
            Rvalue::TypeIdOf { of } => {
                let of = self.cx.resolve(*of);
                format!("((int64_t){})", of.0)
            }
            Rvalue::TypeNameOf { of } => {
                let of = self.cx.resolve(*of);
                let name = ty::type_name(self.cx, self.defs, of);
                let op = Operand::Const(hir::Const::Str(name), self.cx.str_id());
                self.operand_expr(&op)
            }
            Rvalue::TypeMeta {
                of,
                field,
                index,
                arg_index,
                name,
            } => {
                let of = self.cx.resolve(*of);
                let field = ty::MetaField::from_code(*field).unwrap_or(ty::MetaField::FieldCount);
                // CR-ty-12: `ty` owns the evaluation; the backend only spells the value.
                let layout = |t: TyId| self.layout_of(t);
                let value = ty::evaluate_meta_field(
                    self.cx,
                    self.tables,
                    self.defs,
                    self.struct_instances,
                    &layout,
                    of,
                    field,
                    *index,
                    *arg_index,
                    name,
                );
                match value {
                    ty::MetaValue::Int(n) => format!("((int64_t){n})"),
                    ty::MetaValue::Bool(b) => format!("((uint8_t){})", if b { 1 } else { 0 }),
                    ty::MetaValue::Str(text) => {
                        let op = Operand::Const(hir::Const::Str(text), self.cx.str_id());
                        self.operand_expr(&op)
                    }
                }
            }
            Rvalue::TypeInfo { of, .. } => {
                let of = self.cx.resolve(*of);
                format!("((void*)&tn_typeinfo_{})", of.0)
            }
            Rvalue::Reflection { of, .. } => {
                let of = self.cx.resolve(*of);
                format!("((void*)&tn_reflection_{})", of.0)
            }
            Rvalue::RawRead { of, addr } => {
                let cty = self.c_type(*of);
                let a = self.operand_expr(addr);
                format!("(*(({cty}*)(intptr_t)({a})))")
            }
            Rvalue::RawWrite { of, addr, value } => {
                let cty = self.c_type(*of);
                let a = self.operand_expr(addr);
                let v = self.operand_expr(value);
                format!("((void)(*(({cty}*)(intptr_t)({a})) = {v}))")
            }
            Rvalue::IntToPtr { addr } => {
                let a = self.operand_expr(addr);
                format!("((void*)(intptr_t)({a}))")
            }
            Rvalue::PtrToInt { value } => {
                let v = self.operand_expr(value);
                format!("((int64_t)(intptr_t)({v}))")
            }
            Rvalue::PtrRead { value, of } => {
                let cty = self.c_type(*of);
                let p = self.operand_expr(value);
                format!("(*(({cty}*)({p})))")
            }
            Rvalue::Atomic {
                op,
                place,
                value,
                expected,
                order,
                of,
            } => {
                // Phase 47 §20: the whole-value operation on the recognized
                // `core.atomic.Atomic<T>` struct, whose single field holds `T`.
                let cty = self.c_type(*of);
                let place = self.operand_expr(place);
                let order = match order {
                    hir::AtomicOrder::Relaxed => "__ATOMIC_RELAXED",
                    hir::AtomicOrder::Acquire => "__ATOMIC_ACQUIRE",
                    hir::AtomicOrder::Release => "__ATOMIC_RELEASE",
                    hir::AtomicOrder::AcqRel => "__ATOMIC_ACQ_REL",
                    hir::AtomicOrder::SeqCst => "__ATOMIC_SEQ_CST",
                };
                // A *failing* compare-exchange performs no store, so its ordering is the
                // load half of the operation's: the C builtins reject `release`/`acq_rel`
                // as failure orderings outright, and the LLVM backend derives the same two.
                let failure = match order {
                    "__ATOMIC_RELEASE" => "__ATOMIC_RELAXED",
                    "__ATOMIC_ACQ_REL" => "__ATOMIC_ACQUIRE",
                    other => other,
                };
                let value = value
                    .as_ref()
                    .map(|value| self.operand_expr(value))
                    .unwrap_or_else(|| "0".to_string());
                match op {
                    hir::AtomicOp::Load => {
                        format!("({cty})__atomic_load_n(&({place}).f0, {order})")
                    }
                    hir::AtomicOp::Store => {
                        format!("__atomic_store_n(&({place}).f0, ({cty})({value}), {order})")
                    }
                    hir::AtomicOp::FetchAdd => format!(
                        "({cty})__atomic_fetch_add(&({place}).f0, ({cty})({value}), {order})"
                    ),
                    hir::AtomicOp::FetchSub => format!(
                        "({cty})__atomic_fetch_sub(&({place}).f0, ({cty})({value}), {order})"
                    ),
                    hir::AtomicOp::CompareExchange => {
                        // The generic builtin wants the expected value as an lvalue, so it
                        // is materialized as a compound literal of the element type (C99
                        // fine, as the rest of this backend's aggregates are); the operation
                        // carries one ordering, so success and failure share it. The result
                        // is the builtin's `_Bool`, which the assignment converts to the
                        // operation's `bool`.
                        let expected = expected
                            .as_ref()
                            .map(|value| self.operand_expr(value))
                            .unwrap_or_else(|| "0".to_string());
                        format!(
                            "__atomic_compare_exchange_n(&({place}).f0, &({cty}){{ ({cty})({expected}) }}, ({cty})({value}), 0, {order}, {failure})"
                        )
                    }
                }
            }
            Rvalue::CriticalSection {
                base,
                closure,
                write,
                policy,
                of,
            } => {
                // Phase 47 §19: lock / run the closure against the protected
                // place / unlock. The recognized `Shared<T, Policy>` is the
                // library struct `{ lock: i32, value: T }`, so field 0 is the
                // lock word the runtime owns the algorithm for and field 1 the
                // protected value. The closure is an internal one, so it is
                // called through its `{fn, env}` pair like any other function
                // value, with the access its type declares (a `write` parameter
                // is the place, exactly as `call_function_value` passes it).
                let place = self.operand_expr(base);
                let c = self.operand_expr(closure);
                let cty = self.c_type(*of);
                let by_ref = *write
                    && !matches!(
                        self.cx.kind(self.cx.resolve(*of)).clone(),
                        TyKind::Class(_, _)
                    );
                // The policy chooses the algorithm over the single lock word: a `Mutex`
                // takes it exclusively, an `RwLock` takes a shared slot for the read
                // operation and the exclusive one for the write (Phase 47 §19).
                let (lock, unlock) = match (*policy, *write) {
                    (hir::SyncPolicy::RwLock, false) => {
                        ("tn_rwlock_read_lock", "tn_rwlock_read_unlock")
                    }
                    (hir::SyncPolicy::RwLock, true) => {
                        ("tn_rwlock_write_lock", "tn_rwlock_write_unlock")
                    }
                    (hir::SyncPolicy::Mutex, _) => ("tn_mutex_lock", "tn_mutex_unlock"),
                };
                let _ = writeln!(self.out, "    {lock}((void*)&({place}).f0);");
                let (param, arg) = if by_ref {
                    (format!("{cty}*"), format!("({cty}*)&({place}).f1"))
                } else {
                    (cty.clone(), format!("({place}).f1"))
                };
                let _ = writeln!(
                    self.out,
                    "    ((void (*)(void*, {param}))({c}).fn)(({c}).env, {arg});"
                );
                let _ = writeln!(self.out, "    {unlock}((void*)&({place}).f0);");
                "0".to_string()
            }
            Rvalue::CancelPoll { .. } => "((int64_t)tn_cancel_poll() != 0)".to_string(),
            Rvalue::ParallelSlot { .. } => {
                // Phase 47 increment E: the slot this pooled body is running under.
                "((int64_t)tn_parallel_current_worker())".to_string()
            }
            Rvalue::ParallelWorkers {
                count, grainsize, ..
            } => {
                // Phase 47 increment E: the participating slot count this range will use.
                let n = self.operand_expr(count);
                format!("((int64_t)tn_parallel_workers((int64_t)({n}), (int64_t)({grainsize})))")
            }
            Rvalue::ParallelFor {
                count,
                closure,
                grainsize,
            } => {
                // Phase 47 increment I: the outlined body's closure pair goes to the
                // runtime by address (code then environment), the layout every closure
                // call already uses.
                let n = self.operand_expr(count);
                let pair = self.operand_addr(closure);
                let _ = writeln!(
                    self.out,
                    "    tn_parallel_for((int64_t)({n}), (int64_t)({grainsize}), (void*)({pair}));"
                );
                "0".to_string()
            }
            Rvalue::PtrWrite { value, stored, of } => {
                let cty = self.c_type(*of);
                let p = self.operand_expr(value);
                let v = self.operand_expr(stored);
                format!("((void)(*(({cty}*)({p})) = {v}))")
            }
            Rvalue::PtrOffset { value, index, of } => {
                let cty = self.c_type(*of);
                let p = self.operand_expr(value);
                let i = self.operand_expr(index);
                format!("((void*)((char*)({p}) + ({i}) * sizeof({cty})))")
            }
            Rvalue::Pin { value, of } => {
                let cty = self.c_type(*of);
                let (size, align) = self.layout_of(*of);
                let v = self.operand_expr(value);
                format!(
                    "({{ {cty}* __p = ({cty}*)tn_alloc((int64_t){size}, (int64_t){align}); \
                     *__p = {v}; (void*)__p; }})"
                )
            }
            Rvalue::MemCopy {
                dst,
                src,
                count,
                moving,
                elem,
            } => {
                let d = self.operand_expr(dst);
                let s = self.operand_expr(src);
                let c = self.operand_expr(count);
                let range_elem = elem
                    .as_ref()
                    .map(|e| self.cx.resolve(*e))
                    .filter(|resolved| self.range_move_needs_helper(*resolved));
                if let Some(resolved) = range_elem {
                    format!(
                        "((void)tn_move_range_{}((void*)(intptr_t)({d}), (const void*)(intptr_t)({s}), (size_t)({c})))",
                        resolved.0
                    )
                } else {
                    let f = if *moving { "memmove" } else { "memcpy" };
                    format!("((void){f}((void*)(intptr_t)({d}), (const void*)(intptr_t)({s}), (size_t)({c})))")
                }
            }
            Rvalue::SliceFromParts { ptr, len, ty } => {
                let name = self.c_type(*ty);
                let elem = match self.cx.kind(self.cx.resolve(*ty)).clone() {
                    TyKind::Slice(e) | TyKind::OwnedSlice(e) => self.c_type(e),
                    _ => "void".to_string(),
                };
                let p = self.operand_expr(ptr);
                let l = self.operand_expr(len);
                format!("(({name}){{ .ptr = ({elem}*)(intptr_t)({p}), .len = (int64_t)({l}) }})")
            }
            Rvalue::SliceTail { base, start } => {
                let name = self.c_type(self.operand_ty(base));
                let elem = match self.cx.kind(self.cx.resolve(self.operand_ty(base))).clone() {
                    TyKind::Slice(e) | TyKind::OwnedSlice(e) => self.c_type(e),
                    _ => "void".to_string(),
                };
                let b = self.operand_expr(base);
                let s = self.operand_expr(start);
                // A zero-width range check accepts a start equal to the length
                // and rejects a start past the end (the sub-view precondition).
                let _ = writeln!(
                    self.out,
                    "    tn_bounds_check_range((int64_t)({s}), 0, (int64_t)(({b}).len));"
                );
                format!(
                    "(({name}){{ .ptr = ({elem}*)(({b}).ptr) + ({s}), .len = ({b}).len - (int64_t)({s}) }})"
                )
            }
            Rvalue::SliceRange { base, start, end } => {
                let base_ty = self.operand_ty(base);
                let b = self.operand_expr(base);
                // Phase 54 §2.8 item 3: an array base contributes its storage
                // address and static length. A range always creates a borrowed
                // Slice<T>, even if the source storage is an owned slice.
                let (name, elem, base_len, base_ptr) =
                    match self.cx.kind(self.cx.resolve(base_ty)).clone() {
                        TyKind::Array(e, n) => (
                            format!("tn_slice_{}", self.cx.resolve(e).0),
                            self.c_type(e),
                            format!("{n}"),
                            format!("({b}).f"),
                        ),
                        TyKind::Slice(e) | TyKind::OwnedSlice(e) => (
                            format!("tn_slice_{}", self.cx.resolve(e).0),
                            self.c_type(e),
                            format!("({b}).len"),
                            format!("({b}).ptr"),
                        ),
                        _ => (
                            self.c_type(base_ty),
                            "void".to_string(),
                            format!("({b}).len"),
                            format!("({b}).ptr"),
                        ),
                    };
                let s = match start {
                    Some(start) => format!("(int64_t)({})", self.operand_expr(start)),
                    None => "0".to_string(),
                };
                let e = match end {
                    Some(end) => format!("(int64_t)({})", self.operand_expr(end)),
                    None => base_len.clone(),
                };
                // Phase 50 §3.3: one (index, count, len) check covers
                // `0 <= start`, `start <= end` and `end <= len` — the sub-view
                // precondition.
                let _ = writeln!(
                    self.out,
                    "    tn_bounds_check_range({s}, ({e}) - ({s}), (int64_t)({base_len}));"
                );
                format!(
                    "(({name}){{ .ptr = ({elem}*)({base_ptr}) + ({s}), .len = ({e}) - ({s}) }})"
                )
            }
            Rvalue::ColumnAlloc { of, count, ty } => {
                let elem = self.cx.resolve(*of);
                let ety = self.c_type(elem);
                let name = self.c_type(*ty);
                let (size, align) = self.layout_of(elem);
                let n = self.operand_expr(count);
                format!(
                    "({{ int64_t __n = (int64_t)({n}); \
                     {ety}* __p = ({ety}*)tn_alloc_desc(__n * (int64_t){size}, (int64_t){align}, &tn_desc_slice{}); \
                     if (__n > 0) {{ memset((void*)__p, 0, (size_t)(__n * (int64_t){size})); }} \
                     ({name}){{ __p, __n }}; }})",
                    elem.0
                )
            }
            Rvalue::ColumnPush { base, value, ty } => {
                let elem = match self.cx.kind(self.cx.resolve(*ty)).clone() {
                    TyKind::RawColumn(e) => self.cx.resolve(e),
                    _ => self.cx.i64_id(),
                };
                let ety = self.c_type(elem);
                let name = self.c_type(*ty);
                let (size, align) = self.layout_of(elem);
                let b = self.operand_expr(base);
                let v = self.operand_expr(value);
                format!(
                    "({{ {name} __c = {b}; int64_t __n = __c.len + 1; \
                     {ety}* __p = ({ety}*)tn_alloc(__n * (int64_t){size}, (int64_t){align}); \
                     if (__c.len > 0) {{ memcpy((void*)__p, (void*)__c.ptr, \
                     (size_t)(__c.len * (int64_t){size})); }} \
                     __p[__c.len] = {v}; ({name}){{ __p, __n }}; }})"
                )
            }
            Rvalue::IndexSet { .. } => "((void)0)".to_string(),
            Rvalue::Convert { value, ty } => {
                let v = self.operand_expr(value);
                let name = self.c_type(*ty);
                if let TyKind::Simd(elem, n) = self.cx.kind(self.cx.resolve(*ty)).clone() {
                    let ety = self.c_type(elem);
                    let parts: Vec<String> = (0..n.max(0))
                        .map(|i| format!("({ety})(({v}).f[{i}])"))
                        .collect();
                    format!("(({name}){{ .f = {{ {} }} }})", parts.join(", "))
                } else {
                    format!("(({name})({v}))")
                }
            }
            Rvalue::Saturating { sub, lhs, rhs, ty } => {
                let op = if *sub { "sub" } else { "add" };
                let l = self.operand_expr(lhs);
                let r = self.operand_expr(rhs);
                let resolved = self.cx.kind(self.cx.resolve(*ty)).clone();
                let elem = match resolved {
                    TyKind::Simd(e, _) | TyKind::Vector(e, _) => e,
                    _ => *ty,
                };
                match self.sat_suffix(elem) {
                    Some(sfx) => {
                        if let TyKind::Simd(_, n) = resolved {
                            let name = self.c_type(*ty);
                            let parts: Vec<String> = (0..n.max(0))
                                .map(|i| format!("tn_sat_{op}_{sfx}(({l}).f[{i}], ({r}).f[{i}])"))
                                .collect();
                            format!("(({name}){{ .f = {{ {} }} }})", parts.join(", "))
                        } else {
                            format!("tn_sat_{op}_{sfx}({l}, {r})")
                        }
                    }
                    None => {
                        let sym = if *sub { "-" } else { "+" };
                        format!("({l} {sym} {r})")
                    }
                }
            }
            Rvalue::Wrapping { mul, lhs, rhs, ty } => {
                // Widen narrow operands to unsigned int before multiplying:
                // C promotes uint16_t to signed int, which can overflow.
                let l = self.operand_expr(lhs);
                let r = self.operand_expr(rhs);
                let sym = if *mul { "*" } else { "+" };
                let (bits, _) = self.int_kind_of(*ty).expect("integer wrapping operation");
                let bits = bits.max(32);
                let u = format!("uint{bits}_t");
                format!("(({c})(({u})({l}) {sym} ({u})({r})))", c = self.c_type(*ty))
            }
            Rvalue::IntToFloat { value, ty } => {
                // Phase 52 52B §32: the C cast performs exactly the accepted
                // representational rounding (ties-to-even under the default FP
                // environment), in both the integer-source and float-target cases.
                format!("(({}) ({}))", self.c_type(*ty), self.operand_expr(value))
            }
            Rvalue::FloatToInt { value, ty } | Rvalue::FloatResize { value, ty } => {
                // Phase 52 52B §19: a C cast is exact here — the guard proved the
                // float value integral and in range (or losslessly representable, for
                // a resize), so no C conversion rule is exercised beyond that.
                format!("(({}) ({}))", self.c_type(*ty), self.operand_expr(value))
            }
            Rvalue::IntWrap { value, ty } => {
                // Phase 52 52B (§24): the modular conversion is a C cast — an
                // unsigned target truncates exactly and a signed one reinterprets
                // the same bit pattern, which is the modulo reading.
                format!("(({}) ({}))", self.c_type(*ty), self.operand_expr(value))
            }
            Rvalue::FloatSqrt { value, ty } => {
                let v = self.operand_expr(value);
                let is_f64 = matches!(
                    self.cx.kind(self.cx.resolve(*ty)),
                    TyKind::Float(ty::FloatTy::F64)
                );
                if is_f64 {
                    format!("tn_sqrt_f64({v})")
                } else {
                    format!("tn_sqrt_f32({v})")
                }
            }
            Rvalue::MatrixCtor { cols, ty } => {
                let name = self.c_type(*ty);
                let (rows, ncols) = match self.cx.kind(self.cx.resolve(*ty)) {
                    TyKind::Matrix(_, r, c) => (*r, *c),
                    _ => (0, 0),
                };
                let mut init = Vec::new();
                for j in 0..ncols.max(0) {
                    let col = cols.get(j as usize);
                    let mut lanes = Vec::new();
                    for i in 0..rows.max(0) {
                        match col {
                            Some(op) => {
                                let v = self.operand_expr(op);
                                lanes.push(format!("({v}).f[{i}]"));
                            }
                            None => lanes.push("0".to_string()),
                        }
                    }
                    init.push(format!("{{ {} }}", lanes.join(", ")));
                }
                format!("(({name}){{ .f = {{ {} }} }})", init.join(", "))
            }
            Rvalue::MatrixColumn { value, index, ty } => {
                let m = self.operand_expr(value);
                let name = self.c_type(*ty);
                let rows = match self.cx.kind(self.cx.resolve(*ty)) {
                    TyKind::Vector(_, r) => *r,
                    _ => 0,
                };
                let parts: Vec<String> = (0..rows.max(0))
                    .map(|i| format!("({m}).f[{index}][{i}]"))
                    .collect();
                format!("(({name}){{ .f = {{ {} }} }})", parts.join(", "))
            }
            Rvalue::MathUnary { op, value, ty } => {
                let v = self.operand_expr(value);
                if op.mnemonic() == "abs" {
                    match self.cx.kind(self.cx.resolve(*ty)) {
                        TyKind::Uint(_) => return v,
                        TyKind::Int(_) => {
                            let cty = self.c_type(*ty);
                            return format!(
                                "({{ {cty} __v = ({v}); {cty} __r = __v; \\
                                 if (__v < 0 && __builtin_sub_overflow(0, __v, &__r)) \\
                                 tn_arith_trap(0); __r; }})"
                            );
                        }
                        _ => {}
                    }
                }
                let sfx = if matches!(
                    self.cx.kind(self.cx.resolve(*ty)),
                    TyKind::Float(ty::FloatTy::F64)
                ) {
                    "f64"
                } else {
                    "f32"
                };
                format!("tn_{}_{}({v})", op.mnemonic(), sfx)
            }
            Rvalue::MathBinary { op, lhs, rhs, ty } => {
                let l = self.operand_expr(lhs);
                let r = self.operand_expr(rhs);
                // Phase 47 increment E gap-fill: an integral `min`/`max` cannot
                // go through the float helpers — a `tn_min_f32(a, b)` on `i64`
                // rounds both operands through `float`. It compares in the
                // operand's own type instead (a statement expression keeps each
                // operand evaluated once, as the other multi-use rvalues do).
                if matches!(
                    self.cx.kind(self.cx.resolve(*ty)),
                    TyKind::Int(_) | TyKind::Uint(_)
                ) {
                    let cty = self.c_type(*ty);
                    let cmp = if op.mnemonic() == "min" { "<" } else { ">" };
                    format!(
                        "({{ {cty} __a = ({l}); {cty} __b = ({r}); __a {cmp} __b ? __a : __b; }})"
                    )
                } else {
                    let sfx = if matches!(
                        self.cx.kind(self.cx.resolve(*ty)),
                        TyKind::Float(ty::FloatTy::F64)
                    ) {
                        "f64"
                    } else {
                        "f32"
                    };
                    format!("tn_{}_{}({l}, {r})", op.mnemonic(), sfx)
                }
            }
            Rvalue::Len(value, _) => self.len_of(value),
            Rvalue::Index(base, index, _) => self.index_any(base, index),
            Rvalue::IndexUnchecked(base, index, _) => self.index_slice_unchecked(base, index),
            Rvalue::ReadElement { value, index, .. } => self.index_any(value, index),
            Rvalue::Range {
                start,
                end,
                inclusive: _,
                ty,
            } => {
                // The full range is fieldless (Phase 50 §3.3): a zero-sized
                // placeholder, not the `{ start, end }` aggregate.
                if matches!(self.cx.kind(self.cx.resolve(*ty)), TyKind::RangeFull) {
                    return "0".to_string();
                }
                let name = self.c_type(*ty);
                let start = start
                    .as_ref()
                    .map(|o| self.operand_expr(o))
                    .unwrap_or_else(|| "0".to_string());
                let end = end
                    .as_ref()
                    .map(|o| self.operand_expr(o))
                    .unwrap_or_else(|| self.range_missing_end(*ty));
                format!("(({name}){{ .start = {start}, .end = {end} }})")
            }
            Rvalue::Is { value, target, .. } => {
                let resolved = self.cx.resolve(self.operand_ty(value));
                let interface_source = match self.cx.kind(resolved).clone() {
                    TyKind::Interface(idef, _) => Some(idef),
                    _ => None,
                };
                if !matches!(self.cx.kind(resolved), TyKind::Class(_, _))
                    && interface_source.is_none()
                {
                    "0".to_string()
                } else {
                    let v = self.operand_expr(value);
                    let cands = self.is_candidates(*target);
                    let checks: Vec<String> = match interface_source {
                        // Phase 52 52C §46/§49: an interface value's *itable* identifies
                        // its (concrete type, source interface) pair, so the candidates
                        // are those that are an instance of `target` and implement the
                        // source interface; a generic implementer's table is per
                        // instantiation and the checker refuses that case.
                        // Phase 22 C5c: a generic class instance's table is named by its
                        // arguments (`iface_is_objects` lists the class objects).
                        Some(source_iface) => self
                            .iface_is_objects(*target, source_iface)
                            .iter()
                            .map(|(d, args)| {
                                format!(
                                    "(({v}).itable == (void*)tn_it_{}_{}{})",
                                    d.0,
                                    source_iface.0,
                                    self.itable_suffix(*d, args)
                                )
                            })
                            .collect(),
                        // Phase 22 C5b: a class target matches the vtables of its
                        // candidate class objects (the target and its subclasses,
                        // generic instances included).
                        None => match self.cx.kind(self.cx.resolve(*target)).clone() {
                            TyKind::Class(tdef, tsubs) => self
                                .class_is_keys(tdef, &tsubs)
                                .iter()
                                .map(|key| format!("(*(void**)({v}) == (void*)tn_vt{key})"))
                                .collect(),
                            _ => cands
                                .iter()
                                .map(|d| format!("(*(void**)({v}) == (void*)tn_vt{})", d.0))
                                .collect(),
                        },
                    };
                    if checks.is_empty() {
                        "0".to_string()
                    } else {
                        format!("({})", checks.join(" || "))
                    }
                }
            }
            Rvalue::Relocate { value, of } => {
                let resolved = self.cx.resolve(*of);
                let cty = self.c_type(resolved);
                if cty == "void" || matches!(value, Operand::Const(_, _)) {
                    self.operand_expr(value)
                } else {
                    let src = self.operand_addr(value);
                    if ty::derive_relocation_of(
                        self.cx,
                        self.tables,
                        self.struct_instances,
                        resolved,
                    )
                    .trivially_relocatable
                    {
                        format!(
                            "({{ {cty} __mv; memmove((void*)&__mv, (const void*)({src}), \
                             sizeof({cty})); __mv; }})"
                        )
                    } else {
                        format!(
                            "({{ {cty} __mv; tn_move_{}((void*)&__mv, (void*)({src})); __mv; }})",
                            resolved.0
                        )
                    }
                }
            }
            // Constructs not yet implemented by the C backend.
            Rvalue::Format(_, _) => {
                self.errors.push(diag::Diagnostic::error(
                    "E0701",
                    "this construct is not yet supported by the C backend",
                ));
                "0".to_string()
            }
        }
    }

    /// Range `inclusive` flag when the operand is a range, else `None`.
    pub(crate) fn range_kind(&self, op: &Operand) -> Option<bool> {
        match self.cx.kind(self.cx.resolve(self.operand_ty(op))).clone() {
            TyKind::Range(_, inclusive) => Some(inclusive),
            TyKind::RangeFrom(_) => Some(false),
            TyKind::RangeTo(_, inclusive) => Some(inclusive),
            TyKind::RangeFull => Some(false),
            _ => None,
        }
    }

    pub(crate) fn len_of(&self, value: &Operand) -> String {
        if let Some(inclusive) = self.range_kind(value) {
            let expr = self.operand_expr(value);
            let extra = if inclusive { 1 } else { 0 };
            format!("((int64_t)(({expr}).end) - (int64_t)(({expr}).start) + {extra})")
        } else {
            format!("({}).len", self.operand_expr(value))
        }
    }

    /// Transposes physical (row-major) matrix storage to the logical matrix.
    pub(crate) fn transpose_to_logical(
        &self,
        stored: &str,
        log_name: &str,
        logical_rows: i64,
        logical_cols: i64,
    ) -> String {
        let mut cols = Vec::new();
        for c in 0..logical_cols.max(0) {
            let mut rows = Vec::new();
            for r in 0..logical_rows.max(0) {
                rows.push(format!("({stored}).f[{r}][{c}]"));
            }
            cols.push(format!("{{ {} }}", rows.join(", ")));
        }
        format!("(({log_name}){{ .f = {{ {} }} }})", cols.join(", "))
    }

    /// Transposes a logical matrix to physical (row-major) storage.
    pub(crate) fn transpose_to_physical(
        &self,
        logical: &str,
        phys_name: &str,
        logical_rows: i64,
        logical_cols: i64,
    ) -> String {
        let mut cols = Vec::new();
        for r in 0..logical_rows.max(0) {
            let mut entries = Vec::new();
            for c in 0..logical_cols.max(0) {
                entries.push(format!("({logical}).f[{c}][{r}]"));
            }
            cols.push(format!("{{ {} }}", entries.join(", ")));
        }
        format!("(({phys_name}){{ .f = {{ {} }} }})", cols.join(", "))
    }

    /// Element suffix (`i8`..`u64`) of a saturating operation, if integral.
    pub(crate) fn sat_suffix(&self, elem: TyId) -> Option<&'static str> {
        match self.int_kind_of(elem)? {
            (8, true) => Some("i8"),
            (16, true) => Some("i16"),
            (32, true) => Some("i32"),
            (64, true) => Some("i64"),
            (8, false) => Some("u8"),
            (16, false) => Some("u16"),
            (32, false) => Some("u32"),
            (64, false) => Some("u64"),
            _ => None,
        }
    }

    /// Lane count of a vector or simd type (0 otherwise).
    pub(crate) fn lanes_of(&self, ty: TyId) -> i64 {
        match self.cx.kind(self.cx.resolve(ty)) {
            TyKind::Vector(_, n) | TyKind::Simd(_, n) | TyKind::Mask(n) => *n,
            _ => 0,
        }
    }

    pub(crate) fn index_any(&mut self, base: &Operand, index: &Operand) -> String {
        let base_ty = self.cx.resolve(self.operand_ty(base));
        if matches!(
            self.cx.kind(base_ty),
            TyKind::Vector(_, _) | TyKind::Simd(_, _)
        ) {
            let expr = self.operand_expr(base);
            let idx = self.operand_expr(index);
            // Phase 30 §2.11/§2.12 / Phase 31 §2.14: a runtime lane index is
            // bounds-checked against the lane count (a constant one is E0301).
            let lanes = self.lanes_of(base_ty);
            let _ = writeln!(
                self.out,
                "    tn_bounds_check((int64_t)({idx}), (int64_t)({lanes}));"
            );
            return format!("(({expr}).f[{idx}])");
        }
        if let TyKind::Array(_, n) = self.cx.kind(base_ty).clone() {
            // Phase 54 §2.8 item 1: a fixed array stores its elements in `.f` with
            // the static bound `N` (a constant OOB is rejected at check time).
            let expr = self.operand_expr(base);
            let idx = self.operand_expr(index);
            let _ = writeln!(
                self.out,
                "    tn_bounds_check((int64_t)({idx}), (int64_t)({n}));"
            );
            return format!("(({expr}).f[{idx}])");
        }
        if self.range_kind(base).is_some() {
            let expr = self.operand_expr(base);
            let idx = self.operand_expr(index);
            format!("(({expr}).start + ({idx}))")
        } else {
            self.index_slice(base, index)
        }
    }

    /// Emits a bounds check and returns the slice element expression.
    pub(crate) fn index_slice(&mut self, base: &Operand, index: &Operand) -> String {
        let base_expr = self.operand_expr(base);
        let idx = self.operand_expr(index);
        let _ = writeln!(
            self.out,
            "    tn_bounds_check((int64_t)({idx}), (int64_t)(({base_expr}).len));"
        );
        format!("({base_expr}).ptr[{idx}]")
    }

    /// Returns the slice element expression **without** a bounds check
    /// (`slice.get_unchecked(i)`, trusted-only).
    pub(crate) fn index_slice_unchecked(&mut self, base: &Operand, index: &Operand) -> String {
        let base_expr = self.operand_expr(base);
        let idx = self.operand_expr(index);
        format!("({base_expr}).ptr[{idx}]")
    }

    pub(crate) fn print_call(&mut self, op: &Operand) -> String {
        let expr = self.operand_expr(op);
        let ty = self.operand_ty(op);
        let resolved = self.cx.resolve(ty);
        match self.cx.kind(resolved) {
            TyKind::Str => format!("tn_print_str(({expr}).ptr, ({expr}).len)"),
            // Print helper selection by integer kind and width (phase-07
            // §4.9): unsigned values print unsigned and no operand is
            // narrowed below its own width.
            TyKind::Int(ty::IntTy::I64) => format!("tn_print_i64((int64_t){expr})"),
            TyKind::Int(_) => format!("tn_print_i32((int32_t){expr})"),
            TyKind::Uint(_) => format!("tn_print_u64((uint64_t){expr})"),
            TyKind::Float(_) => format!("tn_print_f64((double){expr})"),
            TyKind::Bool => format!("tn_print_bool({expr})"),
            // §4.9 defines no helper for any other type. Silently emitting
            // nothing would make the program print less than it says, so the
            // C backend reports it as the LLVM backend does (E9002/E9003).
            _ => {
                self.errors.push(diag::Diagnostic::error(
                    "E9002",
                    "cannot print this type with the C backend",
                ));
                "(void)0".to_string()
            }
        }
    }

    pub(crate) fn operand_ty(&self, op: &Operand) -> TyId {
        match op {
            Operand::Copy(local) | Operand::Move(local) => {
                self.local_ty.get(local).copied().unwrap_or(TyId(0))
            }
            Operand::Const(_, ty) => *ty,
        }
    }

    /// The value expression reading struct/class field `field` from `op`.
    fn field_read(&mut self, op: &Operand, field: resolve::DefId, ty: TyId) -> String {
        let base = self.operand_expr(op);
        let base_ty = self.operand_ty(op);
        let resolved = self.cx.resolve(base_ty);
        if let TyKind::Class(cdef, _) = self.cx.kind(resolved).clone() {
            if let Some(index) = self.class_field_index(cdef, field) {
                return format!("({base}->f{})", index + 1);
            }
        }
        let index = self.field_index(field);
        let stored = format!("{base}.f{index}");
        if let TyKind::Struct(def, _) = self.cx.kind(resolved).clone() {
            if let Some((pr, pc)) = ty::physical_matrix_dims(self.cx, self.tables, def, ty) {
                let log_name = self.c_type(ty);
                return self.transpose_to_logical(&stored, &log_name, pc, pr);
            }
        }
        stored
    }

    /// The assignable lvalue of a single-field move path from `base`, for
    /// neutralizing a moved sub-place (Phase 28 I2). Only length-1 paths are
    /// produced by lowering; a longer path yields `None` (no neutralization).
    fn move_field_lvalue(&self, base: &Operand, path: &[resolve::DefId]) -> Option<String> {
        let [field] = path else {
            return None;
        };
        let Operand::Copy(base_local) = base else {
            return None;
        };
        if let Some(base_ty) = self.local_ty.get(base_local).copied() {
            let resolved = self.cx.resolve(base_ty);
            if let TyKind::Class(cdef, _) = self.cx.kind(resolved).clone() {
                let index = self.class_field_index(cdef, *field)?;
                return Some(format!("l{base_local}->f{}", index + 1));
            }
        }
        let index = self.field_index(*field);
        if self.indirect.contains(base_local) {
            Some(format!("l{base_local}->f{index}"))
        } else {
            Some(format!("l{base_local}.f{index}"))
        }
    }

    /// Reads a fixed-array element at a compile-time index (Phase 54 §2.7 item 2
    /// element partial move). A constant index is in range by construction, so
    /// no bounds check is emitted.
    fn index_const_read(&mut self, base: &Operand, index: u64, _ty: TyId) -> String {
        let expr = self.operand_expr(base);
        format!("(({expr}).f[{index}])")
    }

    /// The assignable lvalue of a fixed-array element for neutralizing a moved
    /// element (Phase 54 §2.7 item 2), mirroring [`Self::move_field_lvalue`].
    fn move_index_lvalue(&self, base: &Operand, index: u64) -> Option<String> {
        let Operand::Copy(base_local) = base else {
            return None;
        };
        if self.indirect.contains(base_local) {
            Some(format!("l{base_local}->f[{index}]"))
        } else {
            Some(format!("l{base_local}.f[{index}]"))
        }
    }

    /// The assignable lvalue of an enum/`Result`/`Optional` payload field for
    /// neutralizing a moved payload (Phase 28 I7). `None` for a non-local base
    /// (no neutralization; lowering rejects the form).
    fn payload_lvalue(&self, base: &Operand, variant: VariantRef, index: u32) -> Option<String> {
        let Operand::Copy(base_local) = base else {
            return None;
        };
        let sep = if self.indirect.contains(base_local) {
            "->"
        } else {
            "."
        };
        match variant {
            VariantRef::OptionalSome => Some(format!("l{base_local}{sep}value")),
            VariantRef::ResultOk => Some(format!("l{base_local}{sep}ok")),
            VariantRef::ResultErr => Some(format!("l{base_local}{sep}err")),
            VariantRef::User(v) => {
                let disc = ty::enum_discriminant(self.defs, self.tables, v);
                Some(format!("l{base_local}{sep}payload.v{disc}.f{index}"))
            }
        }
    }

    /// Emits recursive drop code for an owned value of `ty`: frees `string`
    /// buffers and closure environments reachable through struct fields
    /// (Phase 16). Aggregates without such leaves produce no code.
    /// Drops an aggregate `expr` whose sub-places `moved` were moved out
    /// (Phase 28 §5.6, per-field drop flags): a listed field is dropped only
    /// when its flag is still set, so the neutralized slot does not run its
    /// destructor. A value with no moved sub-place uses the ordinary
    /// type-directed glue.
    pub(crate) fn emit_drop_value_moved(
        &mut self,
        ty: TyId,
        expr: &str,
        moved: &[(DefId, LocalId)],
        elements: &[(u64, LocalId)],
        depth: u32,
    ) {
        let resolved = self.cx.resolve(ty);
        // Phase 54 §2.7 item 3: a moved element is skipped by its own flag; the others
        // destroy in reverse index order, as the whole-array glue does.
        if let TyKind::Array(elem, n) = self.cx.kind(resolved).clone() {
            let len = ty::const_generic::as_usize(&n).unwrap_or(0);
            if elements.is_empty() || len == 0 {
                self.emit_drop_value(ty, expr, depth);
                return;
            }
            for index in (0..len).rev() {
                let element = format!("({expr}).f[{index}]");
                match elements.iter().find(|(i, _)| *i == index as u64) {
                    Some((_, flag)) => {
                        let _ = writeln!(self.out, "    if (l{flag}) {{");
                        self.emit_drop_value(elem, &element, depth + 1);
                        self.out.push_str("    }\n");
                    }
                    None => self.emit_drop_value(elem, &element, depth + 1),
                }
            }
            return;
        }
        let TyKind::Struct(def, _) = self.cx.kind(resolved).clone() else {
            self.emit_drop_value(ty, expr, depth);
            return;
        };
        if moved.is_empty() {
            self.emit_drop_value(ty, expr, depth);
            return;
        }
        let field_defs: Vec<DefId> = self
            .tables
            .struct_fields
            .get(&def)
            .map(|fields| fields.iter().map(|(_, d, _)| *d).collect())
            .unwrap_or_default();
        let fields = ty::type_fields_of(self.cx, self.tables, self.struct_instances, resolved);
        for index in (0..fields.len()).rev() {
            let field_ty = fields[index].1;
            let flag = field_defs
                .get(index)
                .and_then(|d| moved.iter().find(|(f, _)| f == d).map(|(_, fl)| *fl));
            match flag {
                Some(flag) => {
                    let _ = writeln!(self.out, "    if (l{flag}) {{");
                    self.emit_drop_value(field_ty, &format!("({expr}).f{index}"), depth + 1);
                    self.out.push_str("    }\n");
                }
                None => self.emit_drop_value(field_ty, &format!("({expr}).f{index}"), depth + 1),
            }
        }
    }

    pub(crate) fn emit_drop_value(&mut self, ty: TyId, expr: &str, depth: u32) {
        if depth > 32 {
            // Past the glue depth cap the owned content below would be dropped
            // silently; report it (E2204). A subtree that owns nothing needs no glue.
            if ty::needs_drop_of(self.cx, self.tables, self.struct_instances, ty) {
                self.errors.push(diag::Diagnostic::error(
                    "E2204",
                    "type nesting exceeds the drop/trace glue limit (32)",
                ));
            }
            return;
        }
        let resolved = self.cx.resolve(ty);
        match self.cx.kind(resolved).clone() {
            TyKind::Str => {
                let _ = writeln!(self.out, "    tn_dealloc((void*)({expr}).ptr);");
            }
            TyKind::Func(f) => {
                // A closure owns its environment; an `extern(ABI)` function
                // pointer is non-owning (Phase 49 §2.6).
                if f.abi == ty::FunctionAbi::Internal {
                    // Phase 17 §6.6 (A17-01): the environment's captures are
                    // released by the descriptor's destructor — the closure type
                    // erases the environment's layout — then the storage.
                    let _ = writeln!(self.out, "    tn_drop_desc((void*)({expr}).env);");
                    let _ = writeln!(self.out, "    tn_dealloc((void*)({expr}).env);");
                }
            }
            TyKind::Distinct(def) => {
                if let Some(base) = self.tables.distinct_base.get(&def).copied() {
                    self.emit_drop_value(base, expr, depth + 1);
                }
            }
            // A `Pinned<T>` handle owns the stable-address storage `pin`
            // allocated for its pointee: drop the pointee (Phase 40 §5.6, a
            // whole-object `drop` for a `Live` value), then release the storage.
            // The handle's representation is a `void*` (a `T*` erased).
            TyKind::Pinned(inner) => {
                let cty = self.c_type(inner);
                self.emit_drop_value(inner, &format!("(*({cty}*)({expr}))"), depth + 1);
                let _ = writeln!(self.out, "    tn_dealloc((void*)({expr}));");
            }
            TyKind::Optional(inner) => {
                let _ = writeln!(self.out, "    if (({expr}).present) {{");
                self.emit_drop_value(inner, &format!("({expr}).value"), depth + 1);
                self.out.push_str("    }\n");
            }
            TyKind::Slice(elem) | TyKind::OwnedSlice(elem) => {
                let index = format!("__ds{depth}");
                // Reverse order (Phase 16 settled 2026-10-07).
                let _ = writeln!(
                    self.out,
                    "    for (int64_t {index} = (int64_t)(({expr}).len) - 1; {index} >= 0; {index}--) {{"
                );
                self.emit_drop_value(elem, &format!("({expr}).ptr[{index}]"), depth + 1);
                self.out.push_str("    }\n");
                let _ = writeln!(self.out, "    tn_dealloc((void*)({expr}).ptr);");
            }
            TyKind::Result(ok, err) => {
                let _ = writeln!(self.out, "    if (({expr}).is_ok) {{");
                self.emit_drop_value(ok, &format!("({expr}).ok"), depth + 1);
                self.out.push_str("    } else {\n");
                self.emit_drop_value(err, &format!("({expr}).err"), depth + 1);
                self.out.push_str("    }\n");
            }
            // User-defined enum (G07): switch on the tag and drop exactly the
            // active variant's owned payload fields. A fieldless/undroppable
            // enum emits nothing. `tn_dealloc` is currently a no-op, but the
            // obligation and glue are structural and verified.
            TyKind::Enum(def, substs) => {
                if !ty::needs_drop_of(self.cx, self.tables, self.struct_instances, resolved) {
                    return;
                }
                let substs = substs.clone();
                let payloads = ty::enum_payload_tys(self.tables, self.cx, def, &substs);
                let _ = writeln!(self.out, "    switch (({expr}).tag) {{");
                for (index, payload) in payloads.iter().enumerate() {
                    let _ = writeln!(self.out, "    case {index}: {{");
                    for (field, ty) in payload.iter().enumerate().rev() {
                        self.emit_drop_value(
                            *ty,
                            &format!("({expr}).payload.v{index}.f{field}"),
                            depth + 1,
                        );
                    }
                    self.out.push_str("        break;\n    }\n");
                }
                self.out.push_str("    default: break;\n    }\n");
            }
            TyKind::Struct(def, _) => {
                let fields =
                    ty::type_fields_of(self.cx, self.tables, self.struct_instances, resolved);
                // Phase 50 I4 (P50-07-R4): a declared destructor runs first —
                // its generated glue is the monomorphized `drop` body; the
                // fields are then dropped as usual, since the destructor may
                // assume them intact.
                if let Some(name) = self.destructor_glue.get(&resolved).cloned() {
                    if self
                        .tables
                        .destructors
                        .get(&def)
                        .is_some_and(|m| self.param_is_by_ref(*m, 0))
                    {
                        let _ = writeln!(self.out, "    {name}(&({expr}));");
                    } else {
                        let _ = writeln!(self.out, "    {name}(({expr}));");
                    }
                }
                // Phase 16 (settled 2026-10-07): members destroy in **reverse
                // declaration order**, after the whole-object destructor.
                for (index, (_, field)) in fields.into_iter().enumerate().rev() {
                    self.emit_drop_value(field, &format!("({expr}).f{index}"), depth + 1);
                }
            }
            TyKind::Tuple(elems) => {
                for (index, elem) in elems.iter().enumerate().rev() {
                    self.emit_drop_value(*elem, &format!("({expr}).f{index}"), depth + 1);
                }
            }
            TyKind::Array(elem, n) if ty::const_generic::as_usize(&n).unwrap_or(0) > 0 => {
                let index = format!("__drop_i{depth}");
                // Phase 54 §2.7 item 3: live elements destroy in **reverse** index
                // order (construction runs in increasing order).
                let _ = writeln!(
                    self.out,
                    "    for (int64_t {index} = (int64_t)({n}) - 1; {index} >= 0; {index}--) {{"
                );
                self.emit_drop_value(elem, &format!("({expr}).f[{index}]"), depth + 1);
                self.out.push_str("    }\n");
            }
            _ => {}
        }
    }

    /// The address expression of an operand local (or a value for constants).
    pub(crate) fn operand_addr(&self, op: &Operand) -> String {
        match op {
            Operand::Copy(local) | Operand::Move(local) => {
                if self.indirect.contains(local) {
                    format!("l{local}")
                } else {
                    format!("(&l{local})")
                }
            }
            Operand::Const(_, _) => self.operand_expr(op),
        }
    }

    fn access_place_addr(&self, base: &Operand, path: &[(DefId, TyId)]) -> String {
        self.path_addr_from(self.operand_addr(base), self.operand_ty(base), path)
    }

    /// Steps a field `path` from an already-computed pointer, so a local place and an
    /// indexed element place (an element reference with a field tail) share one stepping
    /// routine.
    fn path_addr_from(&self, mut ptr: String, mut ty: TyId, path: &[(DefId, TyId)]) -> String {
        for (field, field_ty) in path {
            ptr = match self.cx.kind(self.cx.resolve(ty)) {
                TyKind::Class(def, _) => {
                    let index = self
                        .class_field_index(*def, *field)
                        .unwrap_or_else(|| self.unindexed_field(*field));
                    format!("&(((*{ptr})->f{}))", index + 1)
                }
                _ => {
                    let index = self.field_index(*field);
                    format!("&(({ptr})->f{index})")
                }
            };
            ty = *field_ty;
        }
        ptr
    }

    /// Emits a physical relocation into `local`: `memmove` for trivially
    /// relocatable types, else a call to the generated `tn_move_<T>` helper.
    pub(crate) fn emit_relocate(&mut self, local: LocalId, value: &Operand, of: TyId) {
        let resolved = self.cx.resolve(of);
        let cty = self.c_type(resolved);
        if cty == "void" {
            return;
        }
        let dst = if self.indirect.contains(&local) {
            format!("l{local}")
        } else {
            format!("(&l{local})")
        };
        if matches!(value, Operand::Const(_, _)) {
            let expr = self.operand_expr(value);
            if self.indirect.contains(&local) {
                let _ = writeln!(self.out, "    (*l{local}) = {expr};");
            } else {
                let _ = writeln!(self.out, "    l{local} = {expr};");
            }
            return;
        }
        let src = self.operand_addr(value);
        if ty::derive_relocation_of(self.cx, self.tables, self.struct_instances, resolved)
            .trivially_relocatable
        {
            let _ = writeln!(
                self.out,
                "    memmove((void*)({dst}), (const void*)({src}), sizeof({cty}));"
            );
        } else {
            let _ = writeln!(
                self.out,
                "    tn_move_{}((void*)({dst}), (void*)({src}));",
                resolved.0
            );
        }
    }
}
