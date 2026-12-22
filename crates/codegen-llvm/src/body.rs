//! LLVM backend body emission: blocks, statements, rvalues, terminators (moved from `lib.rs`).

use super::*;
use crate::items::Thunk;
use std::collections::HashSet;

impl Generator<'_> {
    pub(crate) fn emit_body(&mut self, body: &MirBody) {
        if body.async_task.is_some() {
            self.emit_async_body(body);
        } else {
            self.emit_ordinary_body(body);
        }
    }
    pub(super) fn emit_ordinary_body(&mut self, body: &MirBody) {
        if self.async_mode.is_none() {
            self.configure_slots(body);
        } else {
            self.slot_aliases.clear();
            self.slot_calls.clear();
        }
        self.active_dynamic = None;
        self.dynamic_snapshots.clear();
        self.bounds_body = Some(body.key.clone());
        let emitted_name = if let Some(mode) = self.async_mode {
            async_codegen::async_symbol(
                &body.name,
                if mode == async_codegen::AsyncMode::Resume {
                    "resume"
                } else {
                    "destroy"
                },
            )
        } else if let Some(name) = &self.scalar_clone {
            name.clone()
        } else if self.slot_clone.is_some() {
            format!("tn_i4_slot_v1_{}", body.name)
        } else {
            body.name.clone()
        };
        // CR-codegen-llvm-07: a backend failure inside this body anchors at the
        // declaration it was generated from. A synthetic body (a generated drop
        // glue, the `@main` wrapper) has a sentinel `owner` that is not in the
        // table, so it stays unlocated instead of panicking.
        self.current_span = self.defs.try_get(body.owner).map(|def| def.span);
        self.local_ty = body.locals.iter().map(|l| (l.id, l.ty)).collect();
        self.local_align.clear();
        self.temp = 0;
        self.current_fast = self.tables.fast_math.contains(&body.owner);
        self.current_ret = body.ret;
        self.current_closure = body.closure;
        self.capture_tys = body.capture_tys.clone();
        self.heap_block_locals.clear();
        self.plan_closure_slots(body);
        self.heap_block_free_flags.clear();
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
                    Rvalue::AccessRef { by_ref: true, .. }
                    | Rvalue::Payload { by_ref: true, .. }
                    | Rvalue::AccessIndexRef { .. }
                    | Rvalue::EnvAddr { .. }
                    | Rvalue::GlobalAddr { .. }
                    | Rvalue::PlaceFromPtr { .. },
                ) = stmt
                {
                    self.indirect.insert(*local);
                }
            }
        }

        // Phase 15 §5.4 / A15-02: a `Heap + Owned` local's value lives in a
        // `tn_alloc_desc` block; the slot itself holds the pointer, which is
        // exactly the `indirect` representation the by-reference locals already
        // use. The descriptor traces the block's fields (a raw pointer is a
        // conservative slot), so an aggregate's referents stay alive. Parameters
        // keep their ABI slot: `Heap + Owned` on a parameter records that the
        // callee owns the argument, not that the callee reallocates it.
        let mut heap_locals: Vec<LocalId> = Vec::new();
        let mut heap_traced: HashSet<LocalId> = HashSet::new();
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
        self.heap_block_locals = heap_locals.iter().copied().collect();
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
                        if ty::type_has_pointer(
                            self.cx,
                            self.tables,
                            self.struct_instances,
                            decl.ty,
                        ) {
                            heap_traced.insert(*local);
                        }
                        traced_locals.push(*local);
                        self.indirect.insert(*local);
                    }
                }
            }
        }

        if self.async_mode.is_some() {
            self.prepare_async_slots(body, &heap_locals);
        }
        let ret = if let Some(mode) = self.async_mode {
            if mode == async_codegen::AsyncMode::Resume {
                "i64".into()
            } else {
                "void".into()
            }
        } else if self.slot_clone.is_some() {
            "void".into()
        } else {
            self.llvm_type(body.ret)
        };
        let mut params: Vec<String> = Vec::new();
        if let Some(index) = self.slot_clone {
            params.push(format!(
                "ptr align {} %owner_out",
                self.owner_slots[index].align
            ));
        }
        let body_start = self.body.len();
        if body.has_env {
            params.push("ptr %env".to_string());
        }
        params.extend(
            body.locals
                .iter()
                .take(body.arg_count)
                .enumerate()
                .map(|(i, l)| {
                    if self.is_indirect_param(l) {
                        format!("ptr %a{i}")
                    } else {
                        format!("{} %a{i}", self.llvm_type(l.ty))
                    }
                }),
        );
        // Phase 32 §2 (A32-12): `@align(N)` on a function item is the minimum
        // alignment of its entry address. `align N` goes after the function
        // attributes and before the metadata `debug.rs` appends.
        if let Some(mode) = self.async_mode {
            params = vec!["ptr %async_frame".into(), "ptr %async_output".into()];
            if mode == async_codegen::AsyncMode::Destroy {
                params.push("i64 %async_mode".into());
            }
        }
        let entry_align = self
            .tables
            .fn_align
            .get(&body.owner)
            .map(|n| format!(" align {n}"))
            .unwrap_or_default();
        let _ = writeln!(
            self.body,
            "define {} {ret} @{}({}){}{} {{",
            if self.slot_clone.is_some() || self.scalar_clone.is_some() {
                "internal"
            } else {
                "dso_local"
            },
            emitted_name,
            params.join(", "),
            self.target_attrs,
            entry_align
        );
        self.current_env = if body.has_env {
            Some("%env".to_string())
        } else {
            None
        };

        // Entry block: allocas for every local, then store arguments.
        if self.async_mode.is_some() {
            self.body.push_str("async_entry:\n");
            self.emit_async_slot_addresses();
        } else {
            self.body.push_str("bb0:\n");
            self.emit_slot_aliases();
            // One alloca per construction site, never one per loop iteration.
            for local in &body.locals {
                if let Some(slot) = self.closure_slots.get(&local.id) {
                    if slot.root == local.id {
                        let _ = writeln!(
                            self.body,
                            "  %stack_env{} = alloca %tn_env{}",
                            slot.root, slot.id
                        );
                    }
                }
            }
        }
        for local in &body.locals {
            if self.async_mode.is_some() {
                continue;
            }
            if self.slot_aliases.contains_key(&local.id) {
                self.local_align
                    .insert(local.id, self.layout_of(local.ty).1);
                continue;
            }
            let indirect = self.indirect.contains(&local.id);
            let ty = if indirect {
                "ptr".to_string()
            } else {
                self.llvm_type(local.ty)
            };
            if ty == "void" {
                continue;
            }
            // The object alignment is the canonical layout alignment: it
            // already includes a struct's own `@align(N)` and any by-value
            // field that raises it (Phase 32 §5.3 / P32.2.19), so a local of a
            // padded struct is aligned to its canonical alignment just as C's
            // `_Alignas`-derived member alignment makes it. An explicit
            // `@align(N)` on the binding raises it further (a minimum, never
            // weaker).
            let layout_align = self.layout_of(local.ty).1.max(1);
            let align = Some(match local.align {
                Some(b) => layout_align.max(b),
                None => layout_align,
            });
            match align {
                Some(n) => {
                    let _ = writeln!(self.body, "  %l{} = alloca {ty}, align {n}", local.id);
                    self.local_align.insert(local.id, n);
                }
                None => {
                    let _ = writeln!(self.body, "  %l{} = alloca {ty}", local.id);
                }
            }
        }
        for (i, local) in body.locals.iter().take(body.arg_count).enumerate() {
            if self.async_mode.is_some() {
                continue;
            }
            let align = self.local_access_align(local.id);
            if self.indirect.contains(&local.id) {
                let _ = writeln!(self.body, "  store ptr %a{i}, ptr %l{}{align}", local.id);
            } else {
                let ty = self.llvm_type(local.ty);
                let _ = writeln!(self.body, "  store {ty} %a{i}, ptr %l{}{align}", local.id);
            }
        }
        if self.async_mode.is_some() {
            if self.async_mode == Some(async_codegen::AsyncMode::Destroy) {
                self.body
                    .push_str("  br label %async_dispatch_setup\nasync_unused_setup:\n");
            } else {
                self.body.push_str("  %async_first_pc = load i64, ptr %async_frame, align 8\n  %async_first = icmp eq i64 %async_first_pc, 0\n  br i1 %async_first, label %async_first_setup, label %async_dispatch_setup\nasync_first_setup:\n");
            }
        }
        // P16.5.6: allocate the `Heap + Owned` local's block and point its slot
        // at it. The body's first store initializes the value, as before.
        for local in &heap_locals {
            let ty = self.local_ty.get(local).copied().unwrap_or(TyId(0));
            let (size, align) = self.layout_of(ty);
            let block = self.fresh();
            let _ = writeln!(
                self.body,
                "  {block} = call ptr @tn_alloc(i64 {size}, i64 {align})"
            );
            let _ = writeln!(self.body, "  store ptr {block}, ptr %l{local}, align 8");
            // One release flag per block: every path frees the block at most
            // once, and the function's return releases a block whose local was
            // moved out.
            let flag = if self.async_mode.is_some() {
                self.heap_block_free_flags[local].clone()
            } else {
                let flag = self.fresh();
                let _ = writeln!(self.body, "  {flag} = alloca i1");
                flag
            };
            let _ = writeln!(self.body, "  store i1 false, ptr {flag}");
            self.heap_block_free_flags.insert(*local, flag);
        }
        for local in &traced_locals {
            let ty = self.local_ty.get(local).copied().unwrap_or(TyId(0));
            let (size, align) = self.layout_of(ty);
            let block = self.fresh();
            if heap_traced.contains(local) {
                let _ = writeln!(
                    self.body,
                    "  {block} = call ptr @tn_alloc_desc(i64 {size}, i64 {align}, ptr @tn_desc_type_local{})",
                    ty.0
                );
            } else {
                let _ = writeln!(
                    self.body,
                    "  {block} = call ptr @tn_alloc(i64 {size}, i64 {align})"
                );
            }
            let _ = writeln!(self.body, "  store ptr {block}, ptr %l{local}, align 8");
        }
        // MIR `entry` is always block 0; jump to the first *non-entry* content
        // by falling through. MIR block 0 already contains the body.
        // Phase 08 §5.2 (A08-10): blocks are emitted in reverse post-order, not
        // in MIR creation order. Every block ends with an explicit terminator,
        // so the order is semantic-free; RPO is the spec's required shape.
        if self.async_mode.is_some() {
            self.body
                .push_str("  br label %async_dispatch_setup\nasync_dispatch_setup:\n");
            self.emit_async_dispatch(body);
        }
        for (position, &index) in block_rpo(body).iter().enumerate() {
            if self.async_mode.is_some() && index == body.entry as usize {
                continue;
            }
            if self.async_mode.is_some() || (position != 0 && index != body.entry as usize) {
                let _ = writeln!(self.body, "bb{index}:");
            }
            self.emit_block(body.owner, index as BlockId, &body.blocks[index]);
        }
        if !self.dynamic_loops.is_empty() {
            self.emit_dynamic_copies(body);
        }
        // Hoist every `alloca` into the entry block (Phase 18 §10: "locals are
        // memory-resident across allocation calls — entry-block alloca"). A
        // scratch slot emitted inside a loop body would otherwise re-allocate
        // stack space on every iteration — an unbounded frame growth in a
        // long-running loop — and leave each iteration's stale pointer words
        // on the conservatively scanned stack, which a working scan retains,
        // turning low-threshold GC runs quadratic. Every scratch slot stores
        // before it loads, so sharing one entry-block slot across executions
        // of the same statement is safe.
        let func = self.body.split_off(body_start);
        let mut allocas = String::new();
        let mut kept = String::with_capacity(func.len());
        for line in func.split_inclusive('\n') {
            if line.contains(" = alloca ") {
                allocas.push_str(line);
            } else {
                kept.push_str(line);
            }
        }
        let entry_label = if self.async_mode.is_some() {
            "async_entry:\n"
        } else {
            "bb0:\n"
        };
        if let Some(at) = kept.find(entry_label) {
            kept.insert_str(at + entry_label.len(), &allocas);
        } else {
            kept.push_str(&allocas);
        }
        self.body.push_str(&kept);
        self.body.push_str("}\n\n");
        self.current_closure = None;
        self.current_env = None;
        self.capture_tys.clear();
        // Phase-08 §5.11: record what the emitted text proves about this body.
        // Runtime driving can reenter a callback through another concrete task.
        // The ordinary direct-call graph cannot prove coroutine callback attributes.
        if self.async_mode.is_none() {
            let (direct_calls, indirect, memory) = scan_body_facts(&self.body[body_start..]);
            self.body_facts.push(BodyFacts {
                define_at: body_start,
                name: emitted_name,
                acyclic: body_cfg_acyclic(body),
                direct_calls,
                indirect,
                memory,
            });
        }
        // Phase-08 §5.8: minimal debug info for this body.
        if self.async_mode.is_none() && self.slot_clone.is_none() && self.scalar_clone.is_none() {
            self.record_dbg_region(body);
        }
    }

    pub(crate) fn emit_block(&mut self, owner: resolve::DefId, index: BlockId, block: &BasicBlock) {
        for (position, stmt) in block.stmts.iter().enumerate() {
            if matches!(stmt, Stmt::Loc(..)) {
                // The debug pass reads this comment to give the following
                // instructions their source line, and removes it again (rev 72).
                let _ = writeln!(self.body, "  ; @stmt {position}");
                if let Stmt::Loc(span, _) = stmt {
                    let executable = block.stmts[position + 1..].iter().find(|next| {
                        !matches!(
                            next,
                            Stmt::StorageLive(_) | Stmt::StorageDead(_) | Stmt::Nop
                        )
                    });
                    if !matches!(executable, Some(Stmt::Loc(..)))
                        && (executable.is_some() || !matches!(block.term, Terminator::Unreachable))
                    {
                        if let Some(id) = self
                            .coverage
                            .as_mut()
                            .and_then(|coverage| coverage.location(*span, self.source_map))
                        {
                            let _ = writeln!(
                                self.body,
                                "  call void @tn_coverage_hit(ptr @tn_coverage_build_id, i64 {id})"
                            );
                        }
                    }
                }
            }
            self.elide_index_bounds = matches!(stmt, Stmt::Assign(_, Rvalue::Index(..)))
                && self.bounds_body.as_ref().is_some_and(|key| {
                    self.proven_bounds.contains(&(key.clone(), index, position))
                });
            self.elide_store_bounds = matches!(
                stmt,
                Stmt::Assign(
                    _,
                    Rvalue::IndexSet {
                        unchecked: false,
                        ..
                    }
                )
            ) && self
                .bounds_body
                .as_ref()
                .is_some_and(|key| self.proven_bounds.contains(&(key.clone(), index, position)));
            if self.active_dynamic.is_some() {
                let fast = self.dynamic_access(index, position);
                self.elide_index_bounds |=
                    fast && matches!(stmt, Stmt::Assign(_, Rvalue::Index(..)));
                self.elide_store_bounds |=
                    fast && matches!(stmt, Stmt::Assign(_, Rvalue::IndexSet { .. }));
            }
            self.scalar_call_target = self.scalar_target(index, position, stmt);
            self.emit_stmt(stmt);
            self.scalar_call_target = None;
            self.elide_index_bounds = false;
            self.elide_store_bounds = false;
        }
        if !self.dynamic_loops.is_empty() && self.emit_dynamic_entry(index, &block.term) {
            return;
        }
        let gate = if let Some(plan) = self.active_dynamic {
            let header = self.dynamic_loops[plan].header;
            matches!(&block.term,Terminator::Goto(t) if *t==header).then_some(true)
        } else {
            self.loop_gating.get(&(owner, index)).copied()
        };
        self.emit_term(&block.term, gate);
    }

    /// Allocates a `!llvm.loop` metadata node expressing the vectorization gate.
    pub(crate) fn loop_md(&mut self, vectorize: bool) -> String {
        let id = 10 + self.next_loop_meta;
        self.next_loop_meta += 1;
        let attr = 10_000 + id;
        self.loop_meta
            .push(format!("!{id} = distinct !{{!{id}, !{attr}}}"));
        self.loop_meta.push(format!(
            "!{attr} = !{{!\"llvm.loop.vectorize.enable\", i1 {}}}",
            if vectorize { "true" } else { "false" }
        ));
        format!("!{id}")
    }

    /// A15-08: a counted array fill `[value; count]` is an IR loop, not `count`
    /// stores; a large literal must not expand into a huge body.
    fn emit_array_repeat(&mut self, dest: LocalId, value: &Operand, count: u64, ty: TyId) {
        let array_ty = self.llvm_type(ty);
        let elem_ty = match self.cx.kind(self.cx.resolve(ty)).clone() {
            TyKind::Array(elem, _) => elem,
            _ => ty,
        };
        let elem_llvm = self.llvm_type(elem_ty);
        let val = self.operand(value);
        let dest_ptr = self.addr_of(&Operand::Copy(dest));
        let site = self.temp;
        self.temp += 1;
        let counter = self.fresh();
        let _ = writeln!(self.body, "  {counter} = alloca i64, align 8");
        let _ = writeln!(self.body, "  store i64 0, ptr {counter}, align 8");
        let _ = writeln!(self.body, "  br label %repl.cond{site}");
        let _ = writeln!(self.body, "repl.cond{site}:");
        let index = self.fresh();
        let _ = writeln!(self.body, "  {index} = load i64, ptr {counter}, align 8");
        let done = self.fresh();
        let _ = writeln!(self.body, "  {done} = icmp ult i64 {index}, {count}");
        let _ = writeln!(
            self.body,
            "  br i1 {done}, label %repl.body{site}, label %repl.end{site}"
        );
        let _ = writeln!(self.body, "repl.body{site}:");
        let slot = self.fresh();
        let _ = writeln!(
            self.body,
            "  {slot} = getelementptr {array_ty}, ptr {dest_ptr}, i64 0, i64 {index}"
        );
        let _ = writeln!(self.body, "  store {elem_llvm} {val}, ptr {slot}");
        let next = self.fresh();
        let _ = writeln!(self.body, "  {next} = add i64 {index}, 1");
        let _ = writeln!(self.body, "  store i64 {next}, ptr {counter}, align 8");
        let _ = writeln!(self.body, "  br label %repl.cond{site}");
        let _ = writeln!(self.body, "repl.end{site}:");
    }

    pub(crate) fn emit_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::AsyncScopeExit(scope) => {
                let scope = self.operand(scope);
                let _ = writeln!(self.body, "  call void @tn_async_scope_leave(i64 {scope})");
            }
            Stmt::AsyncSpawn(task) => {
                let h = self.async_handle(task);
                let _ = writeln!(self.body, "  call void @tn_async_spawn(i64 {h})");
            }
            Stmt::Assign(local, Rvalue::ArrayRepeat { value, count, ty }) => {
                self.emit_array_repeat(*local, value, *count, *ty);
            }
            Stmt::Assign(local, rvalue) => {
                if self.emit_slot_assignment(*local, rvalue) {
                    return;
                }
                if let Rvalue::Use(Operand::Copy(src) | Operand::Move(src)) = rvalue {
                    let ty = self.local_ty.get(local).copied().unwrap_or(TyId(0));
                    // The receipt proves a completed, byte-compatible I4 result.
                    // Preserve its existing ownership flags and avoid expanding
                    // a large result-to-binding move into scalar SSA fields.
                    if matches!(rvalue, Rvalue::Use(Operand::Move(_)))
                        && self.slot_calls.contains_key(src)
                        && !self.indirect.contains(local)
                        && !self.indirect.contains(src)
                        && !self.slot_aliases.contains_key(local)
                        && !self.slot_aliases.contains_key(src)
                        && self
                            .local_ty
                            .get(src)
                            .is_some_and(|t| self.cx.resolve(*t) == self.cx.resolve(ty))
                        && ty::derive_relocation_of(self.cx, self.tables, self.struct_instances, ty)
                            .trivially_relocatable
                    {
                        let dst = self.addr_of(&Operand::Copy(*local));
                        let source = self.addr_of(&Operand::Copy(*src));
                        let size = self.layout_of(ty).0;
                        let _ = writeln!(self.body,"  call void @llvm.memmove.p0.p0.i64(ptr {dst}, ptr {source}, i64 {size}, i1 false)");
                        return;
                    }
                    // A15-08: avoid a 16 MB SSA value for large indirect copies.
                    if self.indirect.contains(local)
                        && self.indirect.contains(src)
                        && self.layout_of(ty).0 > 64 * 1024
                    {
                        let dst_ptr = self.addr_of(&Operand::Copy(*local));
                        let src_ptr = self.addr_of(&Operand::Copy(*src));
                        let size = self.layout_of(ty).0;
                        let _ = writeln!(
                            self.body,
                            "  call void @llvm.memcpy.p0.p0.i64(ptr {dst_ptr}, ptr {src_ptr}, i64 {size}, i1 false)"
                        );
                        return;
                    }
                }
                if let Rvalue::Payload {
                    by_ref: true,
                    value,
                    variant,
                    index,
                    ..
                } = rvalue
                {
                    let ptr = self
                        .payload_slot(value, *variant, *index)
                        .expect("pattern payload place");
                    let _ = writeln!(self.body, "  store ptr {ptr}, ptr %l{local}");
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
                        let _ = writeln!(self.body, "  store ptr {ptr}, ptr %l{local}");
                        return;
                    }
                }
                // An indexed place is bound by reference the same way: the temp is
                // given the element address, computed with the bounds check the
                // checked indexing form performs.
                if let Rvalue::AccessIndexRef {
                    base,
                    index,
                    unchecked,
                    ty,
                    path,
                } = rvalue
                {
                    if self.indirect.contains(local) {
                        let base_resolved = self.cx.resolve(self.operand_ty(base));
                        // Tuple indices are checked statically and must remain constants
                        // in a struct GEP. Use the actual slot, including an indirect
                        // write parameter or a previously bound projected parent.
                        if let (TyKind::Tuple(elements), Operand::Const(hir::Const::Int(i), _)) =
                            (self.cx.kind(base_resolved).clone(), index)
                        {
                            let elem_ty = elements[*i as usize];
                            let tuple_ty = self.llvm_type(base_resolved);
                            let base_ptr = self.addr_of(base);
                            let addr = self.fresh();
                            let _ = writeln!(self.body,
                                "  {addr} = getelementptr {tuple_ty}, ptr {base_ptr}, i32 0, i32 {i}");
                            let ptr = self.path_addr_from(addr, elem_ty, path);
                            let _ = writeln!(self.body, "  store ptr {ptr}, ptr %l{local}");
                            return;
                        }
                        // The element type seeds the GEP and the tail stepping; `ty`
                        // is the place type after that tail.
                        let elem_ty = match self.cx.kind(base_resolved).clone() {
                            TyKind::Slice(e) | TyKind::OwnedSlice(e) | TyKind::RawColumn(e) => e,
                            TyKind::Array(e, _) => e,
                            _ => *ty,
                        };
                        let ety = self.elem_memory_type(elem_ty);
                        let i = self.operand(index);
                        let idx_ty = self.llvm_type(self.operand_ty(index));
                        let i = if idx_ty == "i64" {
                            i
                        } else {
                            let extended = self.fresh();
                            let _ = writeln!(self.body, "  {extended} = sext {idx_ty} {i} to i64");
                            extended
                        };
                        let addr = if let TyKind::Array(_, n) = self.cx.kind(base_resolved).clone()
                        {
                            // A fixed-array element place steps into the aggregate
                            // storage; the bound is the static `N` (Phase 54 §2.8).
                            let array_ty = self.llvm_type(self.operand_ty(base));
                            let ptr = self.addr_of(base);
                            if !*unchecked {
                                let len = self.concrete_array_len(self.operand_ty(base), &n);
                                let _ = writeln!(
                                    self.body,
                                    "  call void @tn_bounds_check(i64 {i}, i64 {len})"
                                );
                            }
                            let addr = self.fresh();
                            let _ = writeln!(
                                self.body,
                                "  {addr} = getelementptr {array_ty}, ptr {ptr}, i64 0, i64 {i}"
                            );
                            addr
                        } else {
                            // A slice view: the element address is `ptr[index]`.
                            let col_ty = "{ ptr, i64 }";
                            let b = self.operand(base);
                            let p = self.fresh();
                            let _ = writeln!(self.body, "  {p} = extractvalue {col_ty} {b}, 0");
                            let l = self.fresh();
                            let _ = writeln!(self.body, "  {l} = extractvalue {col_ty} {b}, 1");
                            if !*unchecked {
                                let _ = writeln!(
                                    self.body,
                                    "  call void @tn_bounds_check(i64 {i}, i64 {l})"
                                );
                            }
                            let addr = self.fresh();
                            let _ = writeln!(
                                self.body,
                                "  {addr} = getelementptr {ety}, ptr {p}, i64 {i}"
                            );
                            addr
                        };
                        // The element may itself be an aggregate, so the field tail is
                        // stepped from the element pointer as a local place is.
                        let ptr = self.path_addr_from(addr, elem_ty, path);
                        let _ = writeln!(self.body, "  store ptr {ptr}, ptr %l{local}");
                        return;
                    }
                }
                let ty = self.local_ty.get(local).copied().unwrap_or(TyId(0));
                let llvm_ty = self.llvm_type(ty);
                // The address-valued capture binding (Phase 47 increment I) stores the raw
                // pointer into the indirect local, as the place bindings above do.
                if let Rvalue::EnvAddr { .. }
                | Rvalue::GlobalAddr { .. }
                | Rvalue::PlaceFromPtr { .. } = rvalue
                {
                    if self.indirect.contains(local) {
                        let ptr = self.rvalue(rvalue);
                        let _ = writeln!(self.body, "  store ptr {ptr}, ptr %l{local}");
                        return;
                    }
                }
                if let Rvalue::Print(op) = rvalue {
                    self.emit_print(op);
                    return;
                }
                if let Rvalue::Println(op) = rvalue {
                    self.emit_print(op);
                    self.emit_newline();
                    return;
                }
                if let Rvalue::Relocate { value, of } = rvalue {
                    self.emit_relocate(*local, value, *of);
                    return;
                }
                // Slice literals allocate a GC buffer and build `{ptr, i64}`.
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
                        let elem_ty = self.elem_memory_type(elem);
                        let n = elems.len();
                        let elem_size = self.size_of_ty(elem);
                        let elem_align = self.layout_of(elem).1;
                        // Phase 54 rev 17 (54-B1) §5: an empty `[T]` is `null`/`0`
                        // with no block, and a zero-sized element with `len > 0`
                        // uses a non-null sentinel and owns no block.
                        let buf = if n == 0 {
                            "null".to_string()
                        } else if elem_size == 0 {
                            let sentinel = self.fresh();
                            let _ = writeln!(
                                self.body,
                                "  {sentinel} = inttoptr i64 {elem_align} to ptr"
                            );
                            sentinel
                        } else {
                            let bytes = n as u32 * elem_size;
                            let align = elem_align.max(8);
                            let buf = self.fresh();
                            let _ = writeln!(
                                self.body,
                                "  {buf} = call ptr @tn_alloc_desc(i64 {bytes}, i64 {align}, ptr @tn_desc_slice{})",
                                elem.0
                            );
                            buf
                        };
                        if elem_size > 0 {
                            for (index, op) in elems.iter().enumerate() {
                                let value = self.operand(op);
                                let value = self.elem_to_memory(&value, elem);
                                let gep = self.fresh();
                                let _ = writeln!(
                                    self.body,
                                    "  {gep} = getelementptr {elem_ty}, ptr {buf}, i64 {index}"
                                );
                                let _ = writeln!(self.body, "  store {elem_ty} {value}, ptr {gep}");
                            }
                        }
                        let s0 = self.fresh();
                        let _ = writeln!(
                            self.body,
                            "  {s0} = insertvalue {{ ptr, i64 }} undef, ptr {buf}, 0"
                        );
                        let s1 = self.fresh();
                        let _ = writeln!(
                            self.body,
                            "  {s1} = insertvalue {{ ptr, i64 }} {s0}, i64 {n}, 1"
                        );
                        let _ = writeln!(self.body, "  store {{ ptr, i64 }} {s1}, ptr %l{local}");
                        return;
                    }
                }
                if llvm_ty == "void" {
                    self.emit_rvalue_void(rvalue);
                    return;
                }
                let value = match rvalue {
                    Rvalue::ClosureCtor { id, captures, .. }
                        if self.closure_slots.contains_key(local) =>
                    {
                        self.init_closure(*id, captures, format!("%stack_env{local}"))
                    }
                    _ => self.rvalue(rvalue),
                };
                if self.indirect.contains(local) {
                    let pointer = self.fresh();
                    let _ = writeln!(self.body, "  {pointer} = load ptr, ptr %l{local}");
                    let _ = writeln!(
                        self.body,
                        "  store {llvm_ty} {value}, ptr {pointer}, align 1"
                    );
                } else {
                    let align = self.local_access_align(*local);
                    let _ = writeln!(self.body, "  store {llvm_ty} {value}, ptr %l{local}{align}");
                }
            }
            Stmt::StoreField { base, field, value } => {
                if let Some(base_ty) = self.local_ty.get(base).copied() {
                    let resolved = self.cx.resolve(base_ty);
                    if let TyKind::Class(cdef, csubs) = self.cx.kind(resolved).clone() {
                        if let Some(index) = self.class_field_index(cdef, *field) {
                            let key = self.class_key(cdef, &csubs);
                            let addr = self.addr_of(&Operand::Copy(*base));
                            let pointer = self.fresh();
                            let _ =
                                writeln!(self.body, "  {pointer} = load ptr, ptr {addr}, align 1");
                            let gep = self.fresh();
                            let _ = writeln!(
                                self.body,
                                "  {gep} = getelementptr %tn_c{key}, ptr {pointer}, i32 0, i32 {}",
                                index + 1
                            );
                            let field_ty = self.llvm_type(self.operand_ty(value));
                            let value = self.operand(value);
                            let _ = writeln!(self.body, "  store {field_ty} {value}, ptr {gep}");
                            return;
                        }
                    }
                }
                let index = self.defs.get(*field).index.unwrap_or(0);
                let struct_ty = self
                    .local_ty
                    .get(base)
                    .map(|t| self.llvm_type(*t))
                    .unwrap_or_else(|| "%tn_s0".to_string());
                // A packed struct's field offsets are not naturally aligned,
                // so the ABI-alignment default would overestimate (phase-08 §5.3).
                let packed = self.local_ty.get(base).is_some_and(|t| {
                    matches!(
                        self.cx.kind(self.cx.resolve(*t)),
                        TyKind::Struct(def, _) if self.tables.struct_packed.contains(def)
                    )
                });
                let field_align = if packed || self.indirect.contains(base) {
                    ", align 1"
                } else {
                    ""
                };
                let logical = self.operand_ty(value);
                let mask_lanes = self.mask_lanes(logical);
                let mut value = self.operand(value);
                let mut field_ty = self.llvm_type(logical);
                // Field assignments must use the same physical layout as construction.
                if let Some((elem, rows, cols)) = self.matrix_parts(logical) {
                    let row_major = self.local_ty.get(base).and_then(|ty| {
                        match self.cx.kind(self.cx.resolve(*ty)) {
                            TyKind::Struct(def, _)
                                if ty::physical_matrix_dims(
                                    self.cx,
                                    self.tables,
                                    *def,
                                    logical,
                                )
                                .is_some() =>
                            {
                                Some(*def)
                            }
                            _ => None,
                        }
                    });
                    if let Some(def) = row_major {
                        field_ty = self.field_llvm_type(def, logical);
                        let elem_ty = self.llvm_type(elem);
                        value = self.transpose_to_physical_llvm(&value, rows, cols, &elem_ty);
                    }
                }
                let base_ptr = if self.indirect.contains(base) {
                    let pointer = self.fresh();
                    let _ = writeln!(self.body, "  {pointer} = load ptr, ptr %l{base}");
                    pointer
                } else {
                    format!("%l{base}")
                };
                let gep = self.fresh();
                let inbounds = if self.indirect.contains(base) {
                    ""
                } else {
                    " inbounds"
                };
                let _ = writeln!(
                    self.body,
                    "  {gep} = getelementptr{inbounds} {struct_ty}, ptr {base_ptr}, i32 0, i32 {index}"
                );
                if mask_lanes > 0 {
                    // A mask field is N bytes in memory (spec P31.2.12a): widen the
                    // `<N x i1>` lanes to bytes, then store them unaligned-safe.
                    let bytes = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {bytes} = zext <{mask_lanes} x i1> {value} to <{mask_lanes} x i8>"
                    );
                    let _ = writeln!(
                        self.body,
                        "  store <{mask_lanes} x i8> {bytes}, ptr {gep}, align 1"
                    );
                } else {
                    let _ = writeln!(
                        self.body,
                        "  store {field_ty} {value}, ptr {gep}{field_align}"
                    );
                }
            }
            Stmt::StoreTupleField { base, index, value } => {
                // A tuple element store through a gep on the tuple's struct type.
                let struct_ty = self
                    .local_ty
                    .get(base)
                    .map(|t| self.llvm_type(*t))
                    .unwrap_or_else(|| "%tn_s0".to_string());
                let field_align = if self.indirect.contains(base) {
                    ", align 1"
                } else {
                    ""
                };
                let field_ty = self.llvm_type(self.operand_ty(value));
                let mask_lanes = self.mask_lanes(self.operand_ty(value));
                let value = self.operand(value);
                let base_ptr = if self.indirect.contains(base) {
                    let pointer = self.fresh();
                    let _ = writeln!(self.body, "  {pointer} = load ptr, ptr %l{base}");
                    pointer
                } else {
                    format!("%l{base}")
                };
                let gep = self.fresh();
                let inbounds = if self.indirect.contains(base) {
                    ""
                } else {
                    " inbounds"
                };
                let _ = writeln!(
                    self.body,
                    "  {gep} = getelementptr{inbounds} {struct_ty}, ptr {base_ptr}, i32 0, i32 {index}"
                );
                if mask_lanes > 0 {
                    // A mask element is N bytes in memory (spec P31.2.12a).
                    let bytes = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {bytes} = zext <{mask_lanes} x i1> {value} to <{mask_lanes} x i8>"
                    );
                    let _ = writeln!(
                        self.body,
                        "  store <{mask_lanes} x i8> {bytes}, ptr {gep}, align 1"
                    );
                } else {
                    let _ = writeln!(
                        self.body,
                        "  store {field_ty} {value}, ptr {gep}{field_align}"
                    );
                }
            }
            Stmt::StoreEnv {
                index,
                by_ref,
                value,
            } => {
                let id = self.current_closure.unwrap_or(0);
                let env = self
                    .current_env
                    .clone()
                    .unwrap_or_else(|| "null".to_string());
                let cty = self.llvm_type(self.operand_ty(value));
                let value = self.operand(value);
                let slot = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {slot} = getelementptr %tn_env{id}, ptr {env}, i32 0, i32 {index}"
                );
                if *by_ref {
                    // The env field is the raw `i64` address of the frame local.
                    let addr = self.fresh();
                    let _ = writeln!(self.body, "  {addr} = load i64, ptr {slot}");
                    let field = self.fresh();
                    let _ = writeln!(self.body, "  {field} = inttoptr i64 {addr} to ptr");
                    let _ = writeln!(self.body, "  store {cty} {value}, ptr {field}");
                } else {
                    let _ = writeln!(self.body, "  store {cty} {value}, ptr {slot}");
                }
            }
            Stmt::GlobalStore { def, value } => {
                let ty = self.tables.global_tys.get(def).copied().unwrap_or(TyId(0));
                let llvm_ty = self.llvm_type(ty);
                let align = self.layout_of(ty).1;
                let value = self.operand(value);
                let sym = self.global_symbol(*def);
                let _ = writeln!(
                    self.body,
                    "  store {llvm_ty} {value}, ptr @{sym}, align {align}"
                );
            }
            Stmt::StaticStore { id, value } => {
                let llvm_ty = self.llvm_type(id.ty);
                let align = self.layout_of(id.ty).1;
                let value = self.operand(value);
                let _ = writeln!(
                    self.body,
                    "  store {llvm_ty} {value}, ptr @{}, align {align}",
                    id.name
                );
            }
            // Drops end value lifetimes, including on overwrite. The prologue
            // allocates one backing slot for all stores and loop iterations.
            // Only terminal exits release it, after loading any return value.
            Stmt::Drop(local) | Stmt::DropOld(local) => {
                if self.drop_closure_slot(*local) {
                    return;
                }
                if let Some(ty) = self.local_ty.get(local).copied() {
                    // `emit_drop_value` takes the value's address; `addr_of`
                    // resolves an indirect (heap-owned) local to its block.
                    let ptr = self.addr_of(&Operand::Copy(*local));
                    // Phase 54 rev 17 (54-B1): `string` is drop-free (S17), but the
                    // no-GC level-1 scan inserts this explicit drop for a clone's
                    // fresh buffer. The aggregate glue must **not** free a `string`
                    // field (it may be a static literal or a borrowed buffer), so
                    // the release is emitted only for the explicit statement.
                    if matches!(self.cx.kind(self.cx.resolve(ty)), TyKind::Str) {
                        let value = self.fresh();
                        let _ = writeln!(self.body, "  {value} = load %tn_string, ptr {ptr}");
                        let inner = self.fresh();
                        let _ =
                            writeln!(self.body, "  {inner} = extractvalue %tn_string {value}, 0");
                        let _ = writeln!(self.body, "  call void @tn_dealloc(ptr {inner})");
                    } else {
                        self.emit_drop_value(ty, &ptr, 0);
                    }
                }
            }
            Stmt::DropIfFlag {
                local,
                flag,
                moved,
                moved_elements,
            } => {
                if let Some(ty) = self.local_ty.get(local).copied() {
                    // Labels are unique per drop site: the drop analysis may
                    // place `DropIfFlag` for one local on several paths (e.g. a
                    // `try … else` residual binding live at a join), so naming
                    // them by `local` would emit duplicate LLVM labels.
                    let site = self.temp;
                    self.temp += 1;
                    let cond = self.fresh();
                    let _ = writeln!(self.body, "  {cond} = load i1, ptr %l{flag}");
                    let _ = writeln!(
                        self.body,
                        "  br i1 {cond}, label %dfd{site}, label %dfc{site}"
                    );
                    let _ = writeln!(self.body, "dfd{site}:");
                    if !self.drop_closure_slot(*local) {
                        let ptr = self.addr_of(&Operand::Copy(*local));
                        self.emit_drop_value_moved(ty, &ptr, moved, moved_elements, 0);
                    }
                    let _ = writeln!(self.body, "  br label %dfc{site}");
                    let _ = writeln!(self.body, "dfc{site}:");
                }
            }
            Stmt::RegionEnter => {
                self.body.push_str("  call void @tn_region_enter()\n");
            }
            Stmt::RegionExit => {
                self.body.push_str("  call void @tn_region_exit()\n");
            }
            // Phase 47 increment B: the runtime owns the region's worker slot,
            // granted as one (the §46 sequential fallback), and the exit is
            // the implicit join. A node marker is canonical identity for the
            // analysis, not runtime work, so it stays inert for now.
            Stmt::ParallelEnter { request, .. } => {
                // §5/§46: the request is emitted and the runtime grants min(request, capacity).
                self.body.push_str(&format!(
                    "  call void @tn_parallel_region_enter(i64 {})\n",
                    request.workers.unwrap_or(1)
                ));
            }
            Stmt::ParallelExit => {
                self.body
                    .push_str("  call void @tn_parallel_region_exit()\n");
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
            Stmt::StorageLive(local) => {
                self.emit_lifetime(*local, "start");
            }
            Stmt::StorageDead(local) => {
                self.emit_lifetime(*local, "end");
            }
            Stmt::ReadAccess(_, _)
            | Stmt::WriteAccess(_, _)
            | Stmt::EndAccess(_)
            | Stmt::Alloc { .. }
            | Stmt::ResolveStorage(_, _)
            | Stmt::Loc(..)
            | Stmt::BeginLoan(_)
            | Stmt::Nop => {}
        }
    }

    /// Phase 47 §19: a compiler-owned critical section — lock / run the closure
    /// against the protected place / unlock. The recognized `Shared<T, Policy>`
    /// is `{ lock: i32, value: T }`: field 0 is the lock word, field 1 the
    /// protected value. The closure is an internal function value, so it is
    /// called through its `%tn_closure` pair with the access its own type
    /// declares, exactly as `call_function_value` does.
    fn emit_critical_section(
        &mut self,
        base: &Operand,
        closure: &Operand,
        write: bool,
        policy: hir::SyncPolicy,
        of: TyId,
    ) {
        let struct_ty = self.llvm_type(self.operand_ty(base));
        let base_ptr = self.addr_of(base);
        let lock = self.fresh();
        let _ = writeln!(
            self.body,
            "  {lock} = getelementptr inbounds {struct_ty}, ptr {base_ptr}, i32 0, i32 0"
        );
        // The policy chooses the algorithm over the one lock word: a `Mutex` takes it
        // exclusively, an `RwLock` takes a shared slot for the read operation and the
        // exclusive one for the write (Phase 47 §19).
        let (lock_fn, unlock_fn) = match (policy, write) {
            (hir::SyncPolicy::RwLock, false) => ("tn_rwlock_read_lock", "tn_rwlock_read_unlock"),
            (hir::SyncPolicy::RwLock, true) => ("tn_rwlock_write_lock", "tn_rwlock_write_unlock"),
            (hir::SyncPolicy::Mutex, _) => ("tn_mutex_lock", "tn_mutex_unlock"),
        };
        let _ = writeln!(self.body, "  call void @{lock_fn}(ptr {lock})");
        let slot = self.fresh();
        let _ = writeln!(
            self.body,
            "  {slot} = getelementptr inbounds {struct_ty}, ptr {base_ptr}, i32 0, i32 1"
        );
        let value_ty = self.llvm_type(of);
        let by_ref = write
            && !matches!(
                self.cx.kind(self.cx.resolve(of)).clone(),
                TyKind::Class(_, _)
            );
        let callee = self.operand(closure);
        let fnptr = self.fresh();
        let _ = writeln!(
            self.body,
            "  {fnptr} = extractvalue %tn_closure {callee}, 0"
        );
        let env = self.fresh();
        let _ = writeln!(self.body, "  {env} = extractvalue %tn_closure {callee}, 1");
        let mut args: Vec<String> = vec![format!("ptr {env}")];
        if by_ref {
            args.push(format!("ptr {slot}"));
        } else {
            let loaded = self.fresh();
            let _ = writeln!(self.body, "  {loaded} = load {value_ty}, ptr {slot}");
            args.push(format!("{value_ty} {loaded}"));
        }
        let _ = self.emit_indirect_call(fnptr, "void".to_string(), &args);
        let _ = writeln!(self.body, "  call void @{unlock_fn}(ptr {lock})");
    }

    pub(crate) fn emit_rvalue_void(&mut self, rvalue: &Rvalue) {
        if let Rvalue::CriticalSection {
            base,
            closure,
            write,
            policy,
            of,
        } = rvalue
        {
            self.emit_critical_section(base, closure, *write, *policy, *of);
        }
        if let Rvalue::CallClosure { callee, args, .. } = rvalue {
            self.call_function_value(callee, args);
        }
        if let Rvalue::Call {
            def, name, args, ..
        } = rvalue
        {
            let lowered = self.call_args(*def, args);
            let name = self.scalar_call_target.as_deref().unwrap_or(name);
            let _ = writeln!(self.body, "  call void @{name}({})", lowered.join(", "));
        }
        // Phase 50 I4 (P50-07-R4): a **void-returning** dynamic call
        // (`InterfaceCall`/`VirtualCall`) is a statement, not a value. The
        // value path emits the call and discards the result; before this it was
        // silently dropped for a `void` callee, so e.g. an allocator
        // `deallocate` was never called.
        if matches!(
            rvalue,
            Rvalue::InterfaceCall { .. }
                | Rvalue::VirtualCall { .. }
                | Rvalue::AsyncTake { .. }
                | Rvalue::AsyncRun { .. }
        ) {
            let _ = self.rvalue(rvalue);
        }
        // Phase 47 increment I: the pooled loop is a unit-typed statement too, and the
        // runtime runs the body for its side effects, so the value path must not be skipped.
        if matches!(rvalue, Rvalue::ParallelFor { .. }) {
            let _ = self.rvalue(rvalue);
        }
        if let Rvalue::SimdStore {
            slice,
            index,
            value,
            ..
        } = rvalue
        {
            self.emit_simd_store(slice, index, value);
        }
        if let Rvalue::Scatter {
            slice,
            indices,
            values,
            ..
        } = rvalue
        {
            self.emit_scatter(slice, indices, values);
        }
        if let Rvalue::RawWrite { of, addr, value } = rvalue {
            let cty = self.llvm_type(*of);
            let a = self.operand(addr);
            let v = self.operand(value);
            let p = self.fresh();
            let _ = writeln!(self.body, "  {p} = inttoptr i64 {a} to ptr");
            let _ = writeln!(self.body, "  store {cty} {v}, ptr {p}");
        }
        if let Rvalue::PtrWrite { value, stored, of } = rvalue {
            let cty = self.llvm_type(*of);
            let p = self.operand(value);
            let v = self.operand(stored);
            let _ = writeln!(self.body, "  store {cty} {v}, ptr {p}");
        }
        if let Rvalue::Atomic {
            op: hir::AtomicOp::Store,
            place,
            value,
            expected: _,
            order,
            of,
        } = rvalue
        {
            // Phase 47 §20: the recognized `Atomic<T>` is the library struct
            // with one field, so the operation targets field 0 of the place.
            let struct_ty = self.llvm_type(self.operand_ty(place));
            let (_, align) = self.layout_of(*of);
            let base = self.addr_of(place);
            let slot = self.fresh();
            let _ = writeln!(
                self.body,
                "  {slot} = getelementptr inbounds {struct_ty}, ptr {base}, i32 0, i32 0"
            );
            let elem = self.llvm_type(*of);
            let stored = value
                .as_ref()
                .map(|value| self.operand(value))
                .unwrap_or_else(|| "0".to_string());
            let order = match order {
                hir::AtomicOrder::Relaxed => "monotonic",
                hir::AtomicOrder::Acquire => "acquire",
                hir::AtomicOrder::Release => "release",
                hir::AtomicOrder::AcqRel => "acq_rel",
                hir::AtomicOrder::SeqCst => "seq_cst",
            };
            let _ = writeln!(
                self.body,
                "  store atomic {elem} {stored}, ptr {slot} {order}, align {align}"
            );
        }
        if let Rvalue::MemCopy {
            dst,
            src,
            count,
            moving,
            elem,
        } = rvalue
        {
            let d = self.operand(dst);
            let s = self.operand(src);
            let c = self.operand(count);
            let dp = self.fresh();
            let _ = writeln!(self.body, "  {dp} = inttoptr i64 {d} to ptr");
            let sp = self.fresh();
            let _ = writeln!(self.body, "  {sp} = inttoptr i64 {s} to ptr");
            let range_elem = elem
                .as_ref()
                .map(|e| self.cx.resolve(*e))
                .filter(|resolved| self.range_move_needs_helper(*resolved));
            if let Some(resolved) = range_elem {
                let _ = writeln!(
                    self.body,
                    "  call void @tn_move_range_{}(ptr {dp}, ptr {sp}, i64 {c})",
                    resolved.0
                );
            } else {
                let f = if *moving {
                    "llvm.memmove.p0.p0.i64"
                } else {
                    "llvm.memcpy.p0.p0.i64"
                };
                let _ = writeln!(
                    self.body,
                    "  call void @{f}(ptr {dp}, ptr {sp}, i64 {c}, i1 false)"
                );
            }
        }
        // Phase 50 I4 (P50-07-R4): typed in-place drop glue — run the element's
        // drop glue for `count` elements starting at the address.
        if let Rvalue::DropRange { of, addr, count } = rvalue {
            let a = self.operand(addr);
            let c = self.operand(count);
            let elem_ty = self.llvm_type(*of);
            let base = self.fresh().trim_start_matches('%').to_string();
            let data = self.fresh();
            let _ = writeln!(self.body, "  {data} = inttoptr i64 {a} to ptr");
            let counter = self.fresh();
            let _ = writeln!(self.body, "  {counter} = alloca i64");
            // Descend from `count - 1` to 0 (reverse order; `count == 0` skips).
            let last = self.fresh();
            let _ = writeln!(self.body, "  {last} = sub i64 {c}, 1");
            let _ = writeln!(self.body, "  store i64 {last}, ptr {counter}");
            let _ = writeln!(self.body, "  br label %dr{base}");
            let _ = writeln!(self.body, "dr{base}:");
            let index = self.fresh();
            let _ = writeln!(self.body, "  {index} = load i64, ptr {counter}");
            let more = self.fresh();
            let _ = writeln!(self.body, "  {more} = icmp sge i64 {index}, 0");
            let _ = writeln!(
                self.body,
                "  br i1 {more}, label %db{base}, label %dd{base}"
            );
            let _ = writeln!(self.body, "db{base}:");
            let slot = self.fresh();
            let _ = writeln!(
                self.body,
                "  {slot} = getelementptr {elem_ty}, ptr {data}, i64 {index}"
            );
            self.emit_drop_value(*of, &slot, 0);
            let next = self.fresh();
            let _ = writeln!(self.body, "  {next} = sub i64 {index}, 1");
            let _ = writeln!(self.body, "  store i64 {next}, ptr {counter}");
            let _ = writeln!(self.body, "  br label %dr{base}");
            let _ = writeln!(self.body, "dd{base}:");
        }
        if let Rvalue::IndexSet {
            base,
            index,
            value,
            unchecked,
        } = rvalue
        {
            if let Some((_, _, cols)) = self.matrix_parts(self.operand_ty(base)) {
                let ptr = self.matrix_column_ptr(base, index, cols);
                let column = self.typed_operand(value);
                let _ = writeln!(self.body, "  store {column}, ptr {ptr}");
                return;
            }
            // Lane writes update the private vector slot built by HIR. Guard
            // dynamic indices before insertelement (an invalid lane is poison).
            let base_ty = self.operand_ty(base);
            if let TyKind::Vector(elem, lanes) = self.cx.kind(self.cx.resolve(base_ty)).clone() {
                let vec_ty = self.llvm_type(base_ty);
                let elem_ty = self.llvm_type(elem);
                let idx = self.index_as_i64(index);
                if !unchecked {
                    let _ = writeln!(
                        self.body,
                        "  call void @tn_bounds_check(i64 {idx}, i64 {lanes})"
                    );
                }
                let old = self.operand(base);
                let v = self.operand(value);
                let ptr = self.addr_of(base);
                let new = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {new} = insertelement {vec_ty} {old}, {elem_ty} {v}, i64 {idx}"
                );
                let _ = writeln!(self.body, "  store {vec_ty} {new}, ptr {ptr}");
                return;
            }
            // Phase 54 §2.8 item 1: a fixed-array **local** stores through a gep on
            // the array type with the static bound `N` (the MIR lowering picks the
            // array form only for a local base, so the write reaches the local).
            if let TyKind::Array(elem, n) =
                self.cx.kind(self.cx.resolve(self.operand_ty(base))).clone()
            {
                let array_ty = self.llvm_type(self.operand_ty(base));
                let elem_ty = self.elem_memory_type(elem);
                let n = self.concrete_array_len(self.operand_ty(base), &n);
                let idx = self.index_as_i64(index);
                let ptr = self.addr_of(base);
                if !unchecked && !self.elide_store_bounds {
                    let _ = writeln!(
                        self.body,
                        "  call void @tn_bounds_check(i64 {idx}, i64 {n})"
                    );
                }
                let v = self.operand(value);
                let v = self.elem_to_memory(&v, elem);
                let gep = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {gep} = getelementptr {array_ty}, ptr {ptr}, i64 0, i64 {idx}"
                );
                let _ = writeln!(self.body, "  store {elem_ty} {v}, ptr {gep}");
                return;
            }
            let col_ty = "{ ptr, i64 }";
            let b = self.operand(base);
            // Read and store proofs refer to the same normalized integer index.
            let i = self.index_as_i64(index);
            let v = self.operand(value);
            let p = self.fresh();
            let _ = writeln!(self.body, "  {p} = extractvalue {col_ty} {b}, 0");
            let l = self.fresh();
            let _ = writeln!(self.body, "  {l} = extractvalue {col_ty} {b}, 1");
            if !unchecked && !self.elide_store_bounds {
                let _ = writeln!(self.body, "  call void @tn_bounds_check(i64 {i}, i64 {l})");
            }
            // `IndexSet` stores into a `{ ptr, i64 }` sequence: a Phase 41
            // `RawColumn` or a slice (`col.set`, and the `for write` element
            // store-back, G22).
            let elem = match self.cx.kind(self.cx.resolve(self.operand_ty(base))).clone() {
                TyKind::RawColumn(e) | TyKind::Slice(e) | TyKind::OwnedSlice(e) => e,
                _ => self.cx.i64_id(),
            };
            let ety = self.elem_memory_type(elem);
            let v = self.elem_to_memory(&v, elem);
            let addr = self.fresh();
            let _ = writeln!(
                self.body,
                "  {addr} = getelementptr {ety}, ptr {p}, i64 {i}"
            );
            let _ = writeln!(self.body, "  store {ety} {v}, ptr {addr}");
        }
    }

    /// Scatters a `simd` value into a slice at per-lane indices (bounds-checked).
    pub(crate) fn emit_scatter(&mut self, slice: &Operand, indices: &Operand, values: &Operand) {
        let (lanes, elem) = self.vec_shape(self.operand_ty(values));
        let elem_ty = self.llvm_type(elem);
        let vec_ty = self.llvm_type(self.operand_ty(values));
        let idx_ty = self.llvm_type(self.operand_ty(indices));
        let idx_elem = self.elem_of(self.operand_ty(indices));
        let idx_elem_ty = self.llvm_type(idx_elem);
        let s = self.operand(slice);
        let ptr = self.fresh();
        let len = self.fresh();
        let _ = writeln!(self.body, "  {ptr} = extractvalue {{ ptr, i64 }} {s}, 0");
        let _ = writeln!(self.body, "  {len} = extractvalue {{ ptr, i64 }} {s}, 1");
        let iv = self.operand(indices);
        let v = self.operand(values);
        for j in 0..lanes.max(0) {
            let idx = self.fresh();
            let _ = writeln!(self.body, "  {idx} = extractelement {idx_ty} {iv}, i32 {j}");
            // An unsigned lane index is zero-extended (A34-08).
            let idx64 = self.lane_index_as_i64(&idx, &idx_elem_ty, idx_elem);
            let _ = writeln!(
                self.body,
                "  call void @tn_bounds_check(i64 {idx64}, i64 {len})"
            );
            let lane = self.fresh();
            let _ = writeln!(self.body, "  {lane} = extractelement {vec_ty} {v}, i32 {j}");
            let gp = self.fresh();
            let _ = writeln!(
                self.body,
                "  {gp} = getelementptr {elem_ty}, ptr {ptr}, i64 {idx64}"
            );
            let _ = writeln!(self.body, "  store {elem_ty} {lane}, ptr {gp}");
        }
    }

    /// Stores a `simd` value into a slice with a range bounds check.
    pub(crate) fn emit_simd_store(&mut self, slice: &Operand, index: &Operand, value: &Operand) {
        let (lanes, elem) = self.vec_shape(self.operand_ty(value));
        let vec_ty = self.llvm_type(self.operand_ty(value));
        let elem_ty = self.llvm_type(elem);
        let s = self.operand(slice);
        let ptr = self.fresh();
        let len = self.fresh();
        let _ = writeln!(self.body, "  {ptr} = extractvalue {{ ptr, i64 }} {s}, 0");
        let _ = writeln!(self.body, "  {len} = extractvalue {{ ptr, i64 }} {s}, 1");
        // The index may be narrower than `i64` (a variable `i32`); the bounds
        // check and the gep are always `i64`, as in `index_slice`.
        let idx = self.index_as_i64(index);
        let _ = writeln!(
            self.body,
            "  call void @tn_simd_bounds_check_range(i64 {idx}, i64 {lanes}, i64 {len})"
        );
        let inner = self.fresh();
        let _ = writeln!(
            self.body,
            "  {inner} = getelementptr {elem_ty}, ptr {ptr}, i64 {idx}"
        );
        let v = self.operand(value);
        let _ = writeln!(self.body, "  store {vec_ty} {v}, ptr {inner}, align 1");
    }

    /// Lowers call arguments, passing a pointer for by-reference (`write`)
    /// parameters.
    pub(crate) fn call_args(&mut self, def: resolve::DefId, args: &[Operand]) -> Vec<String> {
        let mut lowered: Vec<String> = Vec::with_capacity(args.len());
        for (index, arg) in args.iter().enumerate() {
            // A class handle is passed by value whatever the declared access: the instance's own
            // parameter is not indirect (`is_indirect_param`). The declared type of an interface
            // default method's receiver is the unknown `Self`, so the argument decides (A24-10).
            let class_arg = matches!(
                self.cx.kind(self.cx.resolve(self.operand_ty(arg))),
                TyKind::Class(_, _)
            );
            if !class_arg && self.param_is_by_ref(def, index) {
                let pointer = self.addr_of(arg);
                lowered.push(format!("ptr {pointer}"));
            } else {
                lowered.push(self.typed_operand(arg));
            }
        }
        lowered
    }

    /// True when the callee parameter `index` is passed by reference: a `write`
    /// value parameter (class handles are excluded).
    pub(crate) fn param_is_by_ref(&self, def: resolve::DefId, index: usize) -> bool {
        if let Some(deps) = &self.ir_dependencies {
            deps.calls.borrow_mut().insert(def);
        }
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

    pub(crate) fn emit_term(&mut self, term: &Terminator, gate: Option<bool>) {
        match term {
            Terminator::AsyncSuspend {
                cleanup, initial, ..
            } => {
                let pc = if *initial { 0 } else { *cleanup as u64 + 1 };
                let _ = writeln!(self.body, "  store i64 {pc}, ptr %async_frame, align 8");
                if self.async_mode == Some(async_codegen::AsyncMode::Destroy) {
                    self.body.push_str("  ret void\n");
                } else {
                    self.body.push_str("  ret i64 0\n");
                }
            }
            Terminator::AsyncDestroy => {
                self.emit_all_heap_block_frees();
                self.emit_async_env_release();
                if self.async_mode == Some(async_codegen::AsyncMode::Destroy) {
                    self.body.push_str("  ret void\n");
                } else {
                    self.body.push_str("  ret i64 0\n");
                }
            }
            Terminator::Goto(block) => {
                let md = gate
                    .map(|v| format!(", !llvm.loop {}", self.loop_md(v)))
                    .unwrap_or_default();
                let target = if self.active_dynamic.is_some() {
                    self.dynamic_label(*block)
                } else {
                    format!("bb{block}")
                };
                let _ = writeln!(self.body, "  br label %{target}{md}");
            }
            Terminator::Branch {
                cond,
                then_block,
                else_block,
            } => {
                let value = self.operand(cond);
                let md = gate
                    .map(|v| format!(", !llvm.loop {}", self.loop_md(v)))
                    .unwrap_or_default();
                let then_label = if self.active_dynamic.is_some() {
                    self.dynamic_label(*then_block)
                } else {
                    format!("bb{then_block}")
                };
                let else_label = if self.active_dynamic.is_some() {
                    self.dynamic_label(*else_block)
                } else {
                    format!("bb{else_block}")
                };
                let _ = writeln!(
                    self.body,
                    "  br i1 {value}, label %{then_label}, label %{else_label}{md}"
                );
            }
            Terminator::Return(Some(op)) => {
                if self.async_mode.is_some() {
                    let value = self.operand(op);
                    let ty = self.llvm_type(self.current_ret);
                    if ty != "void" {
                        let align = self.layout_of(self.current_ret).1.max(1);
                        let _ = writeln!(
                            self.body,
                            "  store {ty} {value}, ptr %async_output, align {align}"
                        );
                    }
                    self.emit_all_heap_block_frees();
                    if self.async_mode == Some(async_codegen::AsyncMode::Destroy) {
                        self.body.push_str("  ret void\n");
                    } else {
                        self.body.push_str("  ret i64 1\n");
                    }
                    return;
                }
                if self.slot_clone.is_some() {
                    self.emit_all_heap_block_frees();
                    self.body.push_str("  ret void\n");
                    return;
                }
                let ty = self.operand_ty(op);
                let operand_unit = matches!(
                    self.cx.kind(self.cx.resolve(ty)),
                    TyKind::Unit | TyKind::Never
                );
                let declared_unit = matches!(
                    self.cx.kind(self.cx.resolve(self.current_ret)),
                    TyKind::Unit | TyKind::Never
                );
                // A unit operand has no SSA value, so it is still evaluated for
                // its effect (the arrow-body rewrite makes a void call the
                // operand) and the return carries no value.
                let value = self.operand(op);
                // The value is loaded; now a block the return named can be
                // released (and every other block left for the exit).
                self.emit_all_heap_block_frees();
                // The function's *declared* return type decides `ret void`,
                // never the operand's type (CR-codegen-llvm-09): a unit operand
                // in a value-returning body is a dead path and must not emit
                // `ret void` into a function that declares a value.
                match return_shape(declared_unit, operand_unit) {
                    ReturnShape::Void => {
                        if !operand_unit {
                            self.error(
                                "E9003",
                                "return operand does not match the declared unit return type \
                                 (CR-codegen-llvm-09)",
                            );
                        }
                        self.body.push_str("  ret void\n");
                    }
                    ReturnShape::Dead => {
                        self.error(
                            "E9003",
                            "unit-valued return in a value-returning body \
                             (CR-codegen-llvm-09)",
                        );
                        self.body.push_str("  unreachable\n");
                    }
                    ReturnShape::Value => {
                        let llvm_ty = self.llvm_type(self.current_ret);
                        let _ = writeln!(self.body, "  ret {llvm_ty} {value}");
                    }
                }
            }
            Terminator::Return(None) => {
                if self.async_mode.is_some() {
                    self.emit_all_heap_block_frees();
                    if self.async_mode == Some(async_codegen::AsyncMode::Destroy) {
                        self.body.push_str("  ret void\n");
                    } else {
                        self.body.push_str("  ret i64 1\n");
                    }
                    return;
                }
                // A value-less `return` in a body whose declared type carries a
                // value is only ever reached on a dead path: frozen Phase 05
                // **E0502** makes a reachable fallthrough a missing-return error.
                // The exit of an always-true loop is such a path (`ArcWeak`'s CAS
                // retry), and LLVM requires the value, so mark it dead.
                self.emit_all_heap_block_frees();
                let unit = matches!(
                    self.cx.kind(self.cx.resolve(self.current_ret)),
                    TyKind::Unit | TyKind::Never
                );
                if unit {
                    self.body.push_str("  ret void\n");
                } else {
                    self.body.push_str("  unreachable\n");
                }
            }
            Terminator::Unreachable => {
                self.body.push_str("  unreachable\n");
            }
        }
    }
    /// The `end` an **open-start** range value carries (Phase 50 §3.3): a
    /// `start..` range stops at the element type's domain maximum, never a
    /// silent wraparound, so the aggregate materializes that maximum. Any other
    /// missing end keeps the zero sentinel (a range without an end is not
    /// iterable, and the bound descriptors are rejected before codegen), and a
    /// non-integer element has no such bound.
    fn range_missing_end(&self, ty: TyId) -> String {
        let elem = match self.cx.kind(self.cx.resolve(ty)).clone() {
            TyKind::RangeFrom(elem) => self.cx.resolve(elem),
            _ => return "0".to_string(),
        };
        match self.cx.kind(elem) {
            TyKind::Int(IntTy::I8) => "127".to_string(),
            TyKind::Int(IntTy::I16) => "32767".to_string(),
            TyKind::Int(IntTy::I32) => "2147483647".to_string(),
            TyKind::Int(IntTy::I64) => "9223372036854775807".to_string(),
            TyKind::Uint(UintTy::U8) => "255".to_string(),
            TyKind::Uint(UintTy::U16) => "65535".to_string(),
            TyKind::Uint(UintTy::U32) => "4294967295".to_string(),
            // `u64` is an `i64` in LLVM: all ones is its maximum.
            TyKind::Uint(UintTy::U64) => "-1".to_string(),
            _ => "0".to_string(),
        }
    }

    /// Emits `llvm.lifetime.start/end` for a local's storage markers (Phase 8
    /// §5.5). Skipped for indirect (pointer) parameters and zero-sized locals,
    /// where the marker is meaningless.
    pub(crate) fn emit_lifetime(&mut self, local: LocalId, kind: &str) {
        if self.indirect.contains(&local) || self.slot_aliases.contains_key(&local) {
            return;
        }
        let Some(ty) = self.local_ty.get(&local).copied() else {
            return;
        };
        let (size, _) = self.layout_of(ty);
        if size == 0 {
            return;
        }
        self.intrinsic_decls.insert(format!(
            "declare void @llvm.lifetime.{kind}.p0(i64 immarg, ptr nocapture)"
        ));
        let _ = writeln!(
            self.body,
            "  call void @llvm.lifetime.{kind}.p0(i64 {size}, ptr %l{local})"
        );
    }

    // -- expressions -------------------------------------------------------

    pub(crate) fn fresh(&mut self) -> String {
        let n = self.temp;
        self.temp += 1;
        format!("%t{n}")
    }

    /// True when a parameter is passed by reference: a `write` value parameter
    /// (class handles already are references).
    pub(crate) fn is_indirect_param(&self, l: &mir::LocalDecl) -> bool {
        l.access == hir::HirAccess::Write
            && !matches!(self.cx.kind(self.cx.resolve(l.ty)), TyKind::Class(_, _))
    }

    /// The pointer to a value: an operand local's alloca address, or the pointer
    /// stored in an indirect (by-reference) parameter local.
    pub(crate) fn addr_of(&mut self, op: &Operand) -> String {
        match op {
            Operand::Copy(local) | Operand::Move(local) => {
                if let Some(pointer) = self.slot_aliases.get(local) {
                    return pointer.clone();
                }
                if self.indirect.contains(local) {
                    let pointer = self.fresh();
                    let _ = writeln!(self.body, "  {pointer} = load ptr, ptr %l{local}");
                    pointer
                } else {
                    format!("%l{local}")
                }
            }
            Operand::Const(_, _) => self.operand(op),
        }
    }

    fn access_place_addr(&mut self, base: &Operand, path: &[(resolve::DefId, TyId)]) -> String {
        // The arguments are read before the call, since both borrow `self` mutably.
        let ptr = self.addr_of(base);
        let ty = self.operand_ty(base);
        self.path_addr_from(ptr, ty, path)
    }

    /// Steps a field `path` from an already-computed pointer, so a local place and an
    /// indexed element place (an element reference with a field tail) share one routine.
    fn path_addr_from(
        &mut self,
        mut ptr: String,
        mut ty: TyId,
        path: &[(resolve::DefId, TyId)],
    ) -> String {
        for (field, field_ty) in path {
            let next = self.fresh();
            match self.cx.kind(self.cx.resolve(ty)).clone() {
                TyKind::Class(def, dsubs) => {
                    let key = self.class_key(def, &dsubs);
                    let object = self.fresh();
                    let _ = writeln!(self.body, "  {object} = load ptr, ptr {ptr}, align 1");
                    let index = self.class_field_index(def, *field).unwrap_or(0) + 1;
                    let _ = writeln!(
                        self.body,
                        "  {next} = getelementptr %tn_c{key}, ptr {object}, i32 0, i32 {index}"
                    );
                }
                _ => {
                    let index = self.defs.get(*field).index.unwrap_or(0);
                    let llvm_ty = self.llvm_type(ty);
                    let _ = writeln!(
                        self.body,
                        "  {next} = getelementptr {llvm_ty}, ptr {ptr}, i32 0, i32 {index}"
                    );
                }
            }
            ptr = next;
            ty = *field_ty;
        }
        ptr
    }

    pub(super) fn local_access_align(&self, local: LocalId) -> String {
        self.local_align
            .get(&local)
            .map_or_else(String::new, |align| format!(", align {align}"))
    }

    /// LLVM 22's min/max intrinsics specify -0 for min and +0 for max, but
    /// the x86 lowering can choose the other zero on an equality. Preserve
    /// the specified sign whenever both scalar operands are zero.
    fn correct_minmax_zero_pair(
        &mut self,
        is_min: bool,
        float_ty: &str,
        lhs: &str,
        rhs: &str,
        result: &str,
    ) -> String {
        let int_ty = if float_ty == "double" { "i64" } else { "i32" };
        let left_zero = self.fresh();
        let right_zero = self.fresh();
        let both_zero = self.fresh();
        let left_bits = self.fresh();
        let right_bits = self.fresh();
        let zero_bits = self.fresh();
        let zero = self.fresh();
        let corrected = self.fresh();
        let op = if is_min { "or" } else { "and" };
        let _ = writeln!(self.body, "  {left_zero} = fcmp oeq {float_ty} {lhs}, 0.0");
        let _ = writeln!(self.body, "  {right_zero} = fcmp oeq {float_ty} {rhs}, 0.0");
        let _ = writeln!(
            self.body,
            "  {both_zero} = and i1 {left_zero}, {right_zero}"
        );
        let _ = writeln!(
            self.body,
            "  {left_bits} = bitcast {float_ty} {lhs} to {int_ty}"
        );
        let _ = writeln!(
            self.body,
            "  {right_bits} = bitcast {float_ty} {rhs} to {int_ty}"
        );
        let _ = writeln!(
            self.body,
            "  {zero_bits} = {op} {int_ty} {left_bits}, {right_bits}"
        );
        let _ = writeln!(
            self.body,
            "  {zero} = bitcast {int_ty} {zero_bits} to {float_ty}"
        );
        let _ = writeln!(
            self.body,
            "  {corrected} = select i1 {both_zero}, {float_ty} {zero}, {float_ty} {result}"
        );
        corrected
    }

    /// Correct the sign of a zero returned by a float vector reduction using
    /// only its zero-valued lanes; NaNs and nonzero lanes do not affect it.
    fn correct_minmax_zero_vector(
        &mut self,
        is_min: bool,
        lanes: i64,
        float_ty: &str,
        vector_ty: &str,
        value: &str,
        result: &str,
    ) -> String {
        let (int_ty, sign_bit) = if float_ty == "double" {
            ("i64", i64::MIN.to_string())
        } else {
            ("i32", i32::MIN.to_string())
        };
        let int_vector_ty = format!("<{lanes} x {int_ty}>");
        let mask_ty = format!("<{lanes} x i1>");
        let identity = if is_min {
            "zeroinitializer".to_string()
        } else {
            format!(
                "<{}>",
                (0..lanes)
                    .map(|_| format!("{int_ty} {sign_bit}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        let zero_lanes = self.fresh();
        let bits = self.fresh();
        let selected = self.fresh();
        let zero_bits = self.fresh();
        let zero = self.fresh();
        let is_zero = self.fresh();
        let corrected = self.fresh();
        let op = if is_min { "or" } else { "and" };
        let intrinsic = format!("llvm.vector.reduce.{op}.v{lanes}{int_ty}");
        self.intrinsic_decls
            .insert(format!("declare {int_ty} @{intrinsic}({int_vector_ty})"));
        let _ = writeln!(
            self.body,
            "  {zero_lanes} = fcmp oeq {vector_ty} {value}, zeroinitializer"
        );
        let _ = writeln!(
            self.body,
            "  {bits} = bitcast {vector_ty} {value} to {int_vector_ty}"
        );
        let _ = writeln!(
            self.body,
            "  {selected} = select {mask_ty} {zero_lanes}, {int_vector_ty} {bits}, {int_vector_ty} {identity}"
        );
        let _ = writeln!(
            self.body,
            "  {zero_bits} = call {int_ty} @{intrinsic}({int_vector_ty} {selected})"
        );
        let _ = writeln!(
            self.body,
            "  {zero} = bitcast {int_ty} {zero_bits} to {float_ty}"
        );
        let _ = writeln!(self.body, "  {is_zero} = fcmp oeq {float_ty} {result}, 0.0");
        let _ = writeln!(
            self.body,
            "  {corrected} = select i1 {is_zero}, {float_ty} {zero}, {float_ty} {result}"
        );
        corrected
    }

    pub(crate) fn operand(&mut self, op: &Operand) -> String {
        if let (Some(plan), Operand::Copy(local) | Operand::Move(local)) = (self.active_dynamic, op)
        {
            if let Some(value) = self.dynamic_snapshots.get(&plan).and_then(|s| s.get(local)) {
                return value.clone();
            }
        }
        match op {
            Operand::Copy(local) | Operand::Move(local) => {
                let ty = self.local_ty.get(local).copied().unwrap_or(TyId(0));
                let llvm_ty = self.llvm_type(ty);
                // A unit-typed operand has no LLVM value: its local is not
                // allocated, and every consumer — interpolation, a
                // unit-payload slot — ignores it, so a no-op constant stands in
                // (§6.3 `Result<void, E>`).
                if llvm_ty == "void" {
                    return "undef".to_string();
                }
                if self.indirect.contains(local) {
                    let pointer = self.fresh();
                    let _ = writeln!(self.body, "  {pointer} = load ptr, ptr %l{local}");
                    let value = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {value} = load {llvm_ty}, ptr {pointer}, align 1"
                    );
                    value
                } else {
                    let temp = self.fresh();
                    let align = self.local_access_align(*local);
                    let ptr = self
                        .slot_aliases
                        .get(local)
                        .cloned()
                        .unwrap_or_else(|| format!("%l{local}"));
                    let _ = writeln!(self.body, "  {temp} = load {llvm_ty}, ptr {ptr}{align}");
                    temp
                }
            }
            Operand::Const(constant, ty) => self.const_value(constant, *ty),
        }
    }

    pub(crate) fn typed_operand(&mut self, op: &Operand) -> String {
        let ty = self.operand_ty(op);
        let llvm_ty = self.llvm_type(ty);
        let value = self.operand(op);
        format!("{llvm_ty} {value}")
    }

    pub(crate) fn const_value(&mut self, constant: &hir::Const, ty: TyId) -> String {
        match constant {
            hir::Const::Int(value) => format!("{}", value),
            hir::Const::Float(value) => {
                let single = matches!(
                    self.cx.kind(self.cx.resolve(ty)),
                    TyKind::Float(FloatTy::F32)
                );
                llvm_float(*value, single)
            }
            hir::Const::Bool(value) => {
                if *value {
                    "true".to_string()
                } else {
                    "false".to_string()
                }
            }
            hir::Const::Char(value) => format!("{}", *value as u32),
            hir::Const::Str(value) => {
                let out = self.str_value(value);
                let _ = ty;
                out
            }
            hir::Const::Unit => "0".to_string(),
            // `undefined`: materialized as zero-filled storage (Phase 45).
            hir::Const::Undef => self.zero_init_value(ty),
        }
    }

    pub(crate) fn string_global(&mut self, bytes: &[u8]) -> (String, usize) {
        let name = format!(".str{}", self.string_counter);
        self.string_counter += 1;
        let mut escaped = String::new();
        for byte in bytes {
            let _ = write!(escaped, "\\{byte:02X}");
        }
        let global = format!(
            "@{name} = private unnamed_addr constant [{} x i8] c\"{escaped}\\00\"\n",
            bytes.len() + 1
        );
        self.globals.push(global);
        (name, bytes.len())
    }

    /// Builds an owned (`malloc`-backed) string by concatenating parts. Always
    /// allocates, even for a single part, so the result can be safely freed.
    ///
    /// The running accumulator is kept in an `alloca`, not an SSA value: the
    /// conservative GC roots values it finds on the stack, so the buffer must
    /// stay stack-resident while later parts allocate.
    pub(crate) fn format_value(&mut self, parts: &[Operand]) -> String {
        let slot = self.fresh();
        let _ = writeln!(self.body, "  {slot} = alloca %tn_string");
        let empty = self.str_value("");
        if parts.is_empty() {
            let owned = self.concat2(&empty, &empty);
            let _ = writeln!(self.body, "  store %tn_string {owned}, ptr {slot}");
        } else {
            // A static empty string seeds the accumulator: no allocation, so
            // there is no heap buffer to root until the first concat.
            let _ = writeln!(self.body, "  store %tn_string {empty}, ptr {slot}");
        }
        // Each concat allocates a new buffer. The previous accumulator buffer is
        // dead after the copy, so release it: under `TN_NO_GC` this is the real
        // free that keeps the formatter's intermediates from leaking; under the
        // collecting runtime `tn_dealloc` is a no-op. The final buffer is the
        // temporary's value, released by its statement-end drop.
        let mut owned_accumulator = false;
        for part in parts {
            let right = self.string_operand(part);
            let cur = self.fresh();
            let _ = writeln!(self.body, "  {cur} = load %tn_string, ptr {slot}");
            let next = self.concat2(&cur, &right);
            if owned_accumulator {
                let old = self.fresh();
                let _ = writeln!(self.body, "  {old} = extractvalue %tn_string {cur}, 0");
                let _ = writeln!(self.body, "  call void @tn_dealloc(ptr {old})");
            }
            let _ = writeln!(self.body, "  store %tn_string {next}, ptr {slot}");
            owned_accumulator = true;
        }
        let out = self.fresh();
        let _ = writeln!(self.body, "  {out} = load %tn_string, ptr {slot}");
        out
    }

    /// Concatenates two `%tn_string` values into a fresh owned buffer.
    fn concat2(&mut self, a: &str, b: &str) -> String {
        let ap = self.fresh();
        let al = self.fresh();
        let _ = writeln!(self.body, "  {ap} = extractvalue %tn_string {a}, 0");
        let _ = writeln!(self.body, "  {al} = extractvalue %tn_string {a}, 1");
        let bp = self.fresh();
        let bl = self.fresh();
        let _ = writeln!(self.body, "  {bp} = extractvalue %tn_string {b}, 0");
        let _ = writeln!(self.body, "  {bl} = extractvalue %tn_string {b}, 1");
        let out = self.fresh();
        let _ = writeln!(self.body, "  {out} = alloca %tn_string");
        let _ = writeln!(
            self.body,
            "  call void @tn_concat_str(ptr {out}, ptr {ap}, i64 {al}, ptr {bp}, i64 {bl})"
        );
        let res = self.fresh();
        let _ = writeln!(self.body, "  {res} = load %tn_string, ptr {out}");
        res
    }

    /// Duplicates a `%tn_string` into a fresh owned buffer (`string.clone`, Phase 03 §5.10).
    fn string_clone(&mut self, source: &Operand) -> String {
        let v = self.operand(source);
        let p = self.fresh();
        let l = self.fresh();
        let _ = writeln!(self.body, "  {p} = extractvalue %tn_string {v}, 0");
        let _ = writeln!(self.body, "  {l} = extractvalue %tn_string {v}, 1");
        let out = self.fresh();
        let _ = writeln!(self.body, "  {out} = alloca %tn_string");
        let _ = writeln!(
            self.body,
            "  call void @tn_string_clone(ptr {out}, ptr {p}, i64 {l})"
        );
        let res = self.fresh();
        let _ = writeln!(self.body, "  {res} = load %tn_string, ptr {out}");
        res
    }

    /// A `%tn_string` value for a literal piece of text (the frozen §4.8
    /// delimiters and field labels).
    fn str_value(&mut self, text: &str) -> String {
        let (name, len) = self.string_global(text.as_bytes());
        let first = self.fresh();
        let _ = writeln!(
            self.body,
            "  {first} = insertvalue %tn_string undef, ptr @{name}, 0"
        );
        let second = self.fresh();
        let _ = writeln!(
            self.body,
            "  {second} = insertvalue %tn_string {first}, i64 {len}, 1"
        );
        second
    }

    /// Emits a `tn_*_to_str` out-parameter call and loads the result.
    fn call_to_str(&mut self, helper: &str, arg: &str) -> String {
        let out = self.fresh();
        let _ = writeln!(self.body, "  {out} = alloca %tn_string");
        let _ = writeln!(self.body, "  call void @{helper}(ptr {out}, {arg})");
        let loaded = self.fresh();
        let _ = writeln!(self.body, "  {loaded} = load %tn_string, ptr {out}");
        loaded
    }

    /// `extractvalue` of element `index` from an aggregate SSA value.
    fn extract_element(&mut self, value: &str, agg: &str, index: usize) -> String {
        let out = self.fresh();
        let _ = writeln!(self.body, "  {out} = extractvalue {agg} {value}, {index}");
        out
    }

    /// Appends the `%tn_string` `right` to the accumulator kept in `slot`.
    /// The accumulator lives in memory so the conservative GC can see it
    /// while later pieces allocate.
    fn append_concat(&mut self, slot: &str, right: &str) {
        let cur = self.fresh();
        let _ = writeln!(self.body, "  {cur} = load %tn_string, ptr {slot}");
        let next = self.concat2(&cur, right);
        let _ = writeln!(self.body, "  store %tn_string {next}, ptr {slot}");
    }

    /// Produces a `%tn_string` value for a template-interpolation part:
    /// primitives through the runtime helpers, composites formatted per the
    /// frozen Phase 7 §4.8 surface (identical to the C backend).
    pub(crate) fn string_operand(&mut self, part: &Operand) -> String {
        let ty = self.operand_ty(part);
        let value = self.operand(part);
        self.string_of_value(value, ty, 0)
    }

    /// Converts an already-materialized SSA `value` of type `ty` to text.
    pub(crate) fn string_of_value(&mut self, value: String, ty: TyId, depth: u32) -> String {
        if depth > 32 {
            // Unreachable: `ty::check` rejects non-stringable (including
            // self-referential) types at the template definition.
            self.note_unsupported(ty);
            return self.str_value("");
        }
        let resolved = self.cx.resolve(ty);
        match self.cx.kind(resolved).clone() {
            TyKind::Str => value,
            TyKind::Bool => {
                let byte = self.fresh();
                let _ = writeln!(self.body, "  {byte} = zext i1 {value} to i8");
                self.call_to_str("tn_bool_to_str", &format!("i8 {byte}"))
            }
            TyKind::Float(float_ty) => {
                let wide = if matches!(float_ty, FloatTy::F32) {
                    let extended = self.fresh();
                    let _ = writeln!(self.body, "  {extended} = fpext float {value} to double");
                    extended
                } else {
                    value
                };
                self.call_to_str("tn_f64_to_str", &format!("double {wide}"))
            }
            TyKind::Int(_) | TyKind::Uint(_) | TyKind::Char => {
                let wide = self.llvm_type(resolved);
                let src = if wide == "i64" {
                    value
                } else {
                    let ext = self.fresh();
                    let signed = matches!(self.cx.kind(resolved), TyKind::Int(_));
                    let _ = writeln!(
                        self.body,
                        "  {ext} = {} {wide} {value} to i64",
                        if signed { "sext" } else { "zext" }
                    );
                    ext
                };
                let helper = if matches!(self.cx.kind(resolved), TyKind::Uint(UintTy::U64)) {
                    "tn_u64_to_str"
                } else {
                    "tn_i64_to_str"
                };
                self.call_to_str(helper, &format!("i64 {src}"))
            }
            TyKind::Struct(_, _) => {
                let fields =
                    ty::type_fields_of(self.cx, self.tables, self.struct_instances, resolved);
                if fields.is_empty() {
                    return self.str_value("{}");
                }
                let agg = self.llvm_type(resolved);
                let slot = self.fresh();
                let _ = writeln!(self.body, "  {slot} = alloca %tn_string");
                let open = self.str_value("{ ");
                let _ = writeln!(self.body, "  store %tn_string {open}, ptr {slot}");
                for (index, (name, fty)) in fields.iter().enumerate() {
                    if index > 0 {
                        let sep = self.str_value(", ");
                        self.append_concat(&slot, &sep);
                    }
                    let label = self.str_value(&format!("{name}: "));
                    self.append_concat(&slot, &label);
                    let child = self.extract_element(&value, &agg, index);
                    let text = self.string_of_value(child, *fty, depth + 1);
                    self.append_concat(&slot, &text);
                }
                let close = self.str_value(" }");
                self.append_concat(&slot, &close);
                let out = self.fresh();
                let _ = writeln!(self.body, "  {out} = load %tn_string, ptr {slot}");
                out
            }
            TyKind::Tuple(elems) => {
                let agg = self.llvm_type(resolved);
                // (An empty tuple is the unit value and takes the arm below.)
                let slot = self.fresh();
                let _ = writeln!(self.body, "  {slot} = alloca %tn_string");
                let open = self.str_value("(");
                let _ = writeln!(self.body, "  store %tn_string {open}, ptr {slot}");
                for (index, ety) in elems.iter().enumerate() {
                    if index > 0 {
                        let sep = self.str_value(", ");
                        self.append_concat(&slot, &sep);
                    }
                    let child = self.extract_element(&value, &agg, index);
                    let text = self.string_of_value(child, *ety, depth + 1);
                    self.append_concat(&slot, &text);
                }
                let close = self.str_value(")");
                self.append_concat(&slot, &close);
                let out = self.fresh();
                let _ = writeln!(self.body, "  {out} = load %tn_string, ptr {slot}");
                out
            }
            // The unit value is the empty composite: it renders as `()`
            // (frozen §4.8), and the `()` literal is that same value.
            TyKind::Unit => self.str_value("()"),
            TyKind::Array(elem, n) => {
                let agg = self.llvm_type(resolved);
                let slot = self.fresh();
                let _ = writeln!(self.body, "  {slot} = alloca %tn_string");
                let open = self.str_value("[");
                let _ = writeln!(self.body, "  store %tn_string {open}, ptr {slot}");
                let len = self.concrete_array_len(resolved, &n);
                for index in 0..len {
                    if index > 0 {
                        let sep = self.str_value(", ");
                        self.append_concat(&slot, &sep);
                    }
                    let child = self.extract_element(&value, &agg, index);
                    let text = self.string_of_value(child, elem, depth + 1);
                    self.append_concat(&slot, &text);
                }
                let close = self.str_value("]");
                self.append_concat(&slot, &close);
                let out = self.fresh();
                let _ = writeln!(self.body, "  {out} = load %tn_string, ptr {slot}");
                out
            }
            TyKind::Slice(elem) | TyKind::OwnedSlice(elem) => {
                self.string_of_slice(&value, resolved, elem, depth)
            }
            _ => {
                self.note_unsupported(ty);
                self.str_value("")
            }
        }
    }

    /// `[` + a runtime loop over the slice (`, ` between elements) + `]`,
    /// mirroring the C backend: the accumulator and index live in allocas, so
    /// the loop needs no phis (the same memory-based shape as
    /// `emit_drop_value`'s slice loop).
    fn string_of_slice(&mut self, value: &str, resolved: TyId, elem: TyId, depth: u32) -> String {
        let slice_ty = self.llvm_type(resolved);
        let elem_ty = self.llvm_type(self.cx.resolve(elem));
        let ptr = self.fresh();
        let _ = writeln!(self.body, "  {ptr} = extractvalue {slice_ty} {value}, 0");
        let len = self.fresh();
        let _ = writeln!(self.body, "  {len} = extractvalue {slice_ty} {value}, 1");
        // Exact element stride as the LLVM type sees it (covers padding).
        let one = self.fresh();
        let _ = writeln!(
            self.body,
            "  {one} = getelementptr {elem_ty}, ptr {ptr}, i64 1"
        );
        let addr0 = self.fresh();
        let _ = writeln!(self.body, "  {addr0} = ptrtoint ptr {ptr} to i64");
        let addr1 = self.fresh();
        let _ = writeln!(self.body, "  {addr1} = ptrtoint ptr {one} to i64");
        let stride = self.fresh();
        let _ = writeln!(self.body, "  {stride} = sub i64 {addr1}, {addr0}");
        let open = self.str_value("[");
        let acc_slot = self.fresh();
        let _ = writeln!(self.body, "  {acc_slot} = alloca %tn_string");
        let _ = writeln!(self.body, "  store %tn_string {open}, ptr {acc_slot}");
        let counter = self.fresh();
        let _ = writeln!(self.body, "  {counter} = alloca i64");
        let _ = writeln!(self.body, "  store i64 0, ptr {counter}");
        let base = self.fresh().trim_start_matches('%').to_string();
        let _ = writeln!(self.body, "  br label %sl{base}");
        let _ = writeln!(self.body, "sl{base}:");
        let index = self.fresh();
        let _ = writeln!(self.body, "  {index} = load i64, ptr {counter}");
        let cmp = self.fresh();
        let _ = writeln!(self.body, "  {cmp} = icmp slt i64 {index}, {len}");
        let _ = writeln!(self.body, "  br i1 {cmp}, label %sb{base}, label %sd{base}");
        // Body: prepend `, ` when this is not the first element.
        let _ = writeln!(self.body, "sb{base}:");
        let is_first = self.fresh();
        let _ = writeln!(self.body, "  {is_first} = icmp eq i64 {index}, 0");
        let _ = writeln!(
            self.body,
            "  br i1 {is_first}, label %sn{base}, label %ss{base}"
        );
        let _ = writeln!(self.body, "ss{base}:");
        let cur = self.fresh();
        let _ = writeln!(self.body, "  {cur} = load %tn_string, ptr {acc_slot}");
        let sep = self.str_value(", ");
        let sepped = self.concat2(&cur, &sep);
        let _ = writeln!(self.body, "  store %tn_string {sepped}, ptr {acc_slot}");
        let _ = writeln!(self.body, "  br label %sc{base}");
        let _ = writeln!(self.body, "sn{base}:");
        let _ = writeln!(self.body, "  br label %sc{base}");
        // Element: load it, stringify (recursion may branch), append.
        let _ = writeln!(self.body, "sc{base}:");
        let gep = self.fresh();
        let _ = writeln!(
            self.body,
            "  {gep} = getelementptr {elem_ty}, ptr {ptr}, i64 {index}"
        );
        let elem_val = self.fresh();
        let _ = writeln!(self.body, "  {elem_val} = load {elem_ty}, ptr {gep}");
        let elem_text = self.string_of_value(elem_val, elem, depth + 1);
        let cur2 = self.fresh();
        let _ = writeln!(self.body, "  {cur2} = load %tn_string, ptr {acc_slot}");
        let appended = self.concat2(&cur2, &elem_text);
        let _ = writeln!(self.body, "  store %tn_string {appended}, ptr {acc_slot}");
        let next = self.fresh();
        let _ = writeln!(self.body, "  {next} = add i64 {index}, 1");
        let _ = writeln!(self.body, "  store i64 {next}, ptr {counter}");
        let _ = writeln!(self.body, "  br label %sl{base}");
        let _ = writeln!(self.body, "sd{base}:");
        let out = self.fresh();
        let _ = writeln!(self.body, "  {out} = load %tn_string, ptr {acc_slot}");
        let close = self.str_value("]");
        self.concat2(&out, &close)
    }

    // Never emit e.g. call i32 @tn_tan_f32(i32 ...), even for malformed MIR.
    fn math_float_suffix(&mut self, ty: TyId) -> Option<&'static str> {
        match self.cx.kind(self.cx.resolve(ty)) {
            TyKind::Float(FloatTy::F32) => Some("f32"),
            TyKind::Float(FloatTy::F64) => Some("f64"),
            _ => {
                self.error("E3001", "floating-point primitive requires f32 or f64");
                None
            }
        }
    }

    pub(crate) fn rvalue(&mut self, rvalue: &Rvalue) -> String {
        match rvalue {
            Rvalue::CaptureTake { index, ty } => self.env_load(*index, false, *ty),
            Rvalue::AsyncPoll { task } => {
                let h = self.async_handle(task);
                let n = self.fresh();
                let ready = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {n} = call i64 @tn_async_step(i64 {h})\n  {ready} = icmp ne i64 {n}, 0"
                );
                ready
            }
            Rvalue::AsyncTake { task, ty, .. } => self.async_take_value(task, *ty, false),
            Rvalue::AsyncRun { task, ty, .. } => self.async_take_value(task, *ty, true),
            Rvalue::AsyncScopeEnter => {
                let h = self.fresh();
                let _ = writeln!(self.body, "  {h} = call i64 @tn_async_scope_enter()");
                h
            }
            Rvalue::Use(op) => self.operand(op),
            // BLK-3 slice 1: a place binding stores the pointer it was given; the
            // local is `indirect` (the marking pass above), so reads through it load
            // the pointee and `addr_of` returns this same pointer.
            Rvalue::PlaceFromPtr { ptr, .. } => self.operand(ptr),
            Rvalue::StringClone(op) => self.string_clone(op),
            Rvalue::GlobalLoad { def, ty, .. } => {
                let llvm_ty = self.llvm_type(*ty);
                let align = self.layout_of(*ty).1;
                let sym = self.global_symbol(*def);
                let temp = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {temp} = load {llvm_ty}, ptr @{sym}, align {align}"
                );
                temp
            }
            Rvalue::StaticLoad { id, .. } => {
                let llvm_ty = self.llvm_type(id.ty);
                let align = self.layout_of(id.ty).1;
                let temp = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {temp} = load {llvm_ty}, ptr @{}, align {align}",
                    id.name
                );
                temp
            }
            // Phase 49 §2.6: a materialized `extern(ABI)` function item is the
            // address of its function symbol (`ptr`), stored like any other
            // value.
            Rvalue::FnAddr { name, .. } => format!("@{name}"),
            // `address_of(storage)` (Phase 45 increment 9): the address of
            // the persistent symbol. Class-typed storage mirrors the
            // class-local `AddressOf` rule — the handle's pointee, not the
            // storage cell.
            Rvalue::StorageAddr { target } => {
                let (sym, ty) = match target {
                    mir::StorageRef::Global(g) => (
                        self.global_symbol(g.decl),
                        self.tables
                            .global_tys
                            .get(&g.decl)
                            .copied()
                            .unwrap_or(TyId(0)),
                    ),
                    mir::StorageRef::Static(id) => (id.name.clone(), id.ty),
                };
                let is_class = matches!(self.cx.kind(self.cx.resolve(ty)), TyKind::Class(_, _));
                let ptr = if is_class {
                    let align = self.layout_of(ty).1;
                    let handle = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {handle} = load ptr, ptr @{sym}, align {align}"
                    );
                    handle
                } else {
                    format!("@{sym}")
                };
                let out = self.fresh();
                let _ = writeln!(self.body, "  {out} = ptrtoint ptr {ptr} to i64");
                out
            }
            Rvalue::Binary(op, a, b) => self.binary(*op, a, b),
            Rvalue::Unary(op, a) => self.unary(*op, a),
            Rvalue::Field(op, field, ty) => self.field(op, *field, *ty),
            Rvalue::MoveField { base, path, ty } => {
                let field = path.first().copied().unwrap_or(resolve::DefId(0));
                self.move_field(base, field, *ty)
            }
            // Pattern-level payload move (Phase 28 I7): read the payload, then
            // zero the source payload field so the enum's tag-directed drop
            // glue cannot double-drop it.
            Rvalue::MovePayload {
                base,
                variant,
                index,
                ty,
            } => {
                let enum_ty = self.llvm_type(self.operand_ty(base));
                let operand = self.operand(base);
                let value = match *variant {
                    VariantRef::OptionalSome | VariantRef::ResultOk => {
                        let temp = self.fresh();
                        let _ =
                            writeln!(self.body, "  {temp} = extractvalue {enum_ty} {operand}, 1");
                        temp
                    }
                    VariantRef::ResultErr => {
                        let temp = self.fresh();
                        let _ =
                            writeln!(self.body, "  {temp} = extractvalue {enum_ty} {operand}, 2");
                        temp
                    }
                    VariantRef::User(v) => self.enum_payload(base, v, *index, *ty),
                };
                self.zero_payload_slot(base, *variant, *index, *ty);
                value
            }
            // Element partial move (Phase 54 §2.7 item 2): read the element, then
            // zero the source element so the array's drop glue cannot double-drop.
            Rvalue::MoveIndex { base, index, ty } => self.move_index(base, *index, *ty),
            Rvalue::Call {
                def,
                name,
                args,
                ty,
                ..
            } => {
                let ret = self.llvm_type(*ty);
                let lowered = self.call_args(*def, args);
                let routed = self.scalar_call_target.clone();
                let name = routed.as_deref().unwrap_or(name);
                if ret == "void" {
                    let _ = writeln!(self.body, "  call void @{name}({})", lowered.join(", "));
                    "0".to_string()
                } else {
                    let temp = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {temp} = call {ret} @{name}({})",
                        lowered.join(", ")
                    );
                    temp
                }
            }
            Rvalue::Print(_) | Rvalue::Println(_) | Rvalue::Nop | Rvalue::Relocate { .. } => {
                self.error("E9003", "unmapped MIR construct reached the LLVM backend");
                "0".to_string()
            }
            Rvalue::AccessRef { base, .. } => self.operand(base),
            Rvalue::AccessIndexRef { base, .. } => self.operand(base),
            Rvalue::MaybeCtor { some, value, ty } => {
                let opt_ty = self.llvm_type(*ty);
                let payload = match self.cx.kind(self.cx.resolve(*ty)) {
                    TyKind::Optional(inner) => Some(*inner),
                    _ => None,
                };
                let inner = payload
                    .map(|payload| self.llvm_type(payload))
                    .unwrap_or_else(|| "i8".to_string());
                let mut current = self.fresh();
                let flag = if *some { 1 } else { 0 };
                let _ = writeln!(
                    self.body,
                    "  {current} = insertvalue {opt_ty} undef, i1 {flag}, 0"
                );
                if *some {
                    if let Some(op) = value {
                        let mut operand = self.operand(op);
                        // Phase 52 52B (P52-03): the checked conversion's operand
                        // keeps its source width, and `insertvalue` needs the exact
                        // element type, so convert it here — a wider payload
                        // extends (an unsigned source zero-extends) and a narrower
                        // one truncates, which is exact because the range test
                        // admitted the value.
                        if let Some(payload) = payload {
                            let source = self.operand_ty(op);
                            // A `@repr` enum payload *is* its representation, so the
                            // element type's width comes from that representation (the
                            // enum itself has no integer kind of its own).
                            let payload_bits = match self.cx.kind(self.cx.resolve(payload)) {
                                TyKind::Enum(def, _) => ty::enum_repr(self.tables, *def)
                                    .map(|repr| self.int_bits(repr))
                                    .unwrap_or(0),
                                _ => self.int_bits(payload),
                            };
                            let (from, to) = (self.int_bits(source), payload_bits);
                            if from > 0 && to > 0 && from != to {
                                let cast = if from < to {
                                    match self.cx.kind(self.cx.resolve(source)) {
                                        TyKind::Uint(_) => "zext",
                                        _ => "sext",
                                    }
                                } else {
                                    "trunc"
                                };
                                let source_ty = self.llvm_type(source);
                                let converted = self.fresh();
                                let _ = writeln!(
                                    self.body,
                                    "  {converted} = {cast} {source_ty} {operand} to {inner}"
                                );
                                operand = converted;
                            }
                        }
                        let next = self.fresh();
                        let _ = writeln!(
                            self.body,
                            "  {next} = insertvalue {opt_ty} {current}, {inner} {operand}, 1"
                        );
                        current = next;
                    }
                }
                current
            }
            Rvalue::HasVariant { value, variant, .. } => {
                // A bare binding on an enum scrutinee always matches and
                // binds the whole value (G07 core); only the test is
                // vacuous, the binding itself is a plain copy.
                if matches!(variant, VariantRef::OptionalSome)
                    && self.enum_parts(self.operand_ty(value)).is_some()
                {
                    return "true".to_string();
                }
                // A `@repr` enum is a scalar: its value is the discriminant
                // integer, tested directly (Phase 46/§3.2).
                if let VariantRef::User(v) = variant {
                    if let Some((def, _)) = self.enum_parts(self.operand_ty(value)) {
                        if let Some(repr) = ty::enum_repr(self.tables, def) {
                            let repr_ty = self.llvm_type(repr);
                            let disc = ty::enum_discriminant(self.defs, self.tables, *v);
                            let operand = self.operand(value);
                            let out = self.fresh();
                            let _ = writeln!(
                                self.body,
                                "  {out} = icmp eq {repr_ty} {operand}, {disc}"
                            );
                            return out;
                        }
                    }
                }
                let opt_ty = self.llvm_type(self.operand_ty(value));
                let operand = self.operand(value);
                let temp = self.fresh();
                let _ = writeln!(self.body, "  {temp} = extractvalue {opt_ty} {operand}, 0");
                match variant {
                    VariantRef::OptionalSome | VariantRef::ResultOk => temp,
                    VariantRef::ResultErr => {
                        let neg = self.fresh();
                        let _ = writeln!(self.body, "  {neg} = xor i1 {temp}, true");
                        neg
                    }
                    // User-defined enum discriminant test (G07 core): the
                    // tag is field 0 of the canonical layout.
                    VariantRef::User(v) => {
                        let disc = ty::enum_discriminant(self.defs, self.tables, *v);
                        let out = self.fresh();
                        let _ = writeln!(self.body, "  {out} = icmp eq i32 {temp}, {disc}");
                        out
                    }
                }
            }
            Rvalue::Payload { by_ref: true, .. } => {
                unreachable!("payload address handled by assignment")
            }
            Rvalue::Payload {
                by_ref: false,
                value,
                variant,
                index,
                ty,
            } => {
                let opt_ty = self.llvm_type(self.operand_ty(value));
                let operand = self.operand(value);
                match variant {
                    VariantRef::OptionalSome | VariantRef::ResultOk => {
                        let temp = self.fresh();
                        let _ =
                            writeln!(self.body, "  {temp} = extractvalue {opt_ty} {operand}, 1");
                        temp
                    }
                    VariantRef::ResultErr => {
                        let temp = self.fresh();
                        let _ =
                            writeln!(self.body, "  {temp} = extractvalue {opt_ty} {operand}, 2");
                        temp
                    }
                    // User-defined enum payload read (G07 core): spill to
                    // a scratch alloca with the canonical alignment, then
                    // load the field at its canonical offset.
                    VariantRef::User(v) => self.enum_payload(value, *v, *index, *ty),
                }
            }
            Rvalue::ResultCtor { is_ok, value, ty } => {
                let res_ty = self.llvm_type(*ty);
                let (payload, index) = match self.cx.kind(self.cx.resolve(*ty)) {
                    TyKind::Result(ok, err) => {
                        if *is_ok {
                            (Some(*ok), 1)
                        } else {
                            (Some(*err), 2)
                        }
                    }
                    _ => (None, 1),
                };
                // A unit payload is the placeholder byte the aggregate declares;
                // there is no value to load for it (§6.3 `Result<void, E>`).
                let unit_payload = payload.is_some_and(|ty| {
                    matches!(
                        self.cx.kind(self.cx.resolve(ty)),
                        TyKind::Unit | TyKind::Never
                    )
                });
                let payload_ty = payload
                    .map(|ty| self.result_payload_type(ty))
                    .unwrap_or_else(|| "i8".to_string());
                let operand = if unit_payload {
                    "0".to_string()
                } else {
                    self.operand(value)
                };
                let tag = self.fresh();
                let flag = if *is_ok { 1 } else { 0 };
                let _ = writeln!(
                    self.body,
                    "  {tag} = insertvalue {res_ty} undef, i1 {flag}, 0"
                );
                let out = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {out} = insertvalue {res_ty} {tag}, {payload_ty} {operand}, {index}"
                );
                out
            }
            // User-defined enum construction (G07 core): store the tag and
            // each payload field into a scratch alloca with the canonical
            // alignment, then load the whole value.
            Rvalue::EnumCtor { variant, args, ty } => self.enum_ctor(*variant, args, *ty),
            Rvalue::Format(parts, _) => self.format_value(parts),
            Rvalue::ClosureCtor { id, captures, .. } => self.closure_ctor(*id, captures),
            Rvalue::EnvLoad { index, by_ref, ty } => self.env_load(*index, *by_ref, *ty),
            Rvalue::EnvAddr { index, ty } => self.env_addr(*index, *ty),
            Rvalue::GlobalAddr { def, .. } => format!("@{}", self.global_symbol(*def)),
            Rvalue::CallClosure { callee, args, .. } => self.call_function_value(callee, args),
            Rvalue::VirtualCall {
                recv,
                slot,
                args,
                ty,
                ..
            } => {
                let recv_value = self.operand(recv);
                let vtable = self.fresh();
                let _ = writeln!(self.body, "  {vtable} = load ptr, ptr {recv_value}");
                let slot_ptr = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {slot_ptr} = getelementptr ptr, ptr {vtable}, i32 {slot}"
                );
                let method = self.fresh();
                let _ = writeln!(self.body, "  {method} = load ptr, ptr {slot_ptr}");
                let mut typed: Vec<String> = vec![format!("ptr {recv_value}")];
                typed.extend(args.iter().map(|a| {
                    format!("{} {}", self.llvm_type(self.operand_ty(a)), self.operand(a))
                }));
                let ret = self.llvm_type(*ty);
                if ret == "void" {
                    let _ = writeln!(self.body, "  call void {method}({})", typed.join(", "));
                    "0".to_string()
                } else {
                    let result = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {result} = call {ret} {method}({})",
                        typed.join(", ")
                    );
                    result
                }
            }
            Rvalue::InterfaceCtor { value, iface, .. } => {
                let (concrete, substs, is_class) = match self
                    .cx
                    .kind(self.cx.resolve(self.operand_ty(value)))
                    .clone()
                {
                    TyKind::Class(def, substs) => (def, substs, true),
                    TyKind::Struct(def, substs) => (def, substs, false),
                    _ => (
                        resolve::DefId(u32::MAX),
                        GenericArgs::types_only(Vec::new()),
                        false,
                    ),
                };
                // Class handles are already pointers; struct values are
                // addressed (the interface stores a pointer to the object).
                let data = if is_class {
                    self.operand(value)
                } else {
                    self.addr_of(value)
                };
                let first = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {first} = insertvalue {{ ptr, ptr }} undef, ptr {data}, 0"
                );
                let second = self.fresh();
                // A generic implementer has one table per instantiation
                // (Phase 50 I4 / P50-I4-R2); a nominal one has a single table.
                let inst = substs.interface_key(self.cx);
                if let Some(deps) = &mut self.ir_dependencies {
                    deps.instances.insert((concrete, *iface, inst.clone()));
                }
                let itable = self
                    .itable_names_inst
                    .get(&(concrete, *iface, inst))
                    .or_else(|| self.itable_names.get(&(concrete, *iface)))
                    .cloned()
                    .unwrap_or_else(|| format!("@tn_it_{}_{}", concrete.0, iface.0));
                let _ = writeln!(
                    self.body,
                    "  {second} = insertvalue {{ ptr, ptr }} {first}, ptr {itable}, 1"
                );
                second
            }
            Rvalue::InterfaceData { value, ty } => {
                // Phase 52 52C §49: the object an interface value carries is `data`,
                // field 0 of the `{{ ptr, ptr }}` pair (the itable is field 1). The
                // target's own type needs no cast — pointers are opaque.
                let recv = self.operand(value);
                let out = self.fresh();
                let _ = writeln!(self.body, "  {out} = extractvalue {{ ptr, ptr }} {recv}, 0");
                // A class target *is* that pointer; a struct target stores the object
                // itself, so the value is loaded through it (the checker admitted the
                // copy, §49).
                if matches!(self.cx.kind(self.cx.resolve(*ty)), TyKind::Struct(..)) {
                    let loaded = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {loaded} = load {}, ptr {out}",
                        self.llvm_type(*ty)
                    );
                    loaded
                } else {
                    out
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
                let recv_value = self.operand(recv);
                let data = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {data} = extractvalue {{ ptr, ptr }} {recv_value}, 0"
                );
                let itable = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {itable} = extractvalue {{ ptr, ptr }} {recv_value}, 1"
                );
                let slot_ptr = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {slot_ptr} = getelementptr ptr, ptr {itable}, i32 {slot}"
                );
                let method = self.fresh();
                let _ = writeln!(self.body, "  {method} = load ptr, ptr {slot_ptr}");
                let mut typed: Vec<String> = vec![format!("ptr {data}")];
                for (index, a) in args.iter().enumerate() {
                    // A by-reference contract parameter receives the
                    // argument's address, as a static call passes it.
                    if matches!(arg_access.get(index), Some(hir::HirAccess::Write)) {
                        let pointer = self.addr_of(a);
                        typed.push(format!("ptr {pointer}"));
                    } else {
                        typed.push(format!(
                            "{} {}",
                            self.llvm_type(self.operand_ty(a)),
                            self.operand(a)
                        ));
                    }
                }
                let ret = self.llvm_type(*ty);
                if ret == "void" {
                    let _ = writeln!(self.body, "  call void {method}({})", typed.join(", "));
                    "0".to_string()
                } else {
                    let result = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {result} = call {ret} {method}({})",
                        typed.join(", ")
                    );
                    result
                }
            }
            Rvalue::ArrayRepeat { ty, .. } => {
                // The statement form is emitted by `emit_array_repeat`; the
                // lowering always assigns the fill to a temp.
                self.note_unsupported(*ty);
                "0".to_string()
            }
            Rvalue::ArrayCtor { elems, ty } => {
                // Phase 54 §2.6 item 1: a `[T; N]`-typed literal is an aggregate
                // value. A slice literal stays statement-lowered, so it is still
                // E9003 in value position.
                if let TyKind::Array(elem, _) = self.cx.kind(self.cx.resolve(*ty)).clone() {
                    let arr_ty = self.llvm_type(*ty);
                    let elem_ty = self.elem_memory_type(elem);
                    let mut current = "undef".to_string();
                    for (index, op) in elems.iter().enumerate() {
                        let value = self.operand(op);
                        let value = self.elem_to_memory(&value, elem);
                        let temp = self.fresh();
                        let _ = writeln!(
                            self.body,
                            "  {temp} = insertvalue {arr_ty} {current}, {elem_ty} {value}, {index}"
                        );
                        current = temp;
                    }
                    current
                } else {
                    // Slice literals are lowered as statements (see `emit_stmt`).
                    self.error("E9003", "slice literal in value position is unsupported");
                    "0".to_string()
                }
            }
            Rvalue::TupleCtor { elems, ty } => {
                let tup_ty = self.llvm_type(*ty);
                let elem_tys: Vec<String> = match self.cx.kind(self.cx.resolve(*ty)).clone() {
                    TyKind::Tuple(e) => e.iter().map(|t| self.llvm_type(*t)).collect(),
                    _ => Vec::new(),
                };
                // A mask element is N bytes in memory (spec P31.2.12a), so a tuple
                // holding one is built through a slot, not `insertvalue`.
                let has_mask = elems
                    .iter()
                    .any(|op| self.mask_lanes(self.operand_ty(op)) > 0);
                let slot = has_mask.then(|| {
                    let slot = self.fresh();
                    let _ = writeln!(self.body, "  {slot} = alloca {tup_ty}");
                    slot
                });
                let mut current = "undef".to_string();
                for (index, op) in elems.iter().enumerate() {
                    let value = self.operand(op);
                    let elem_ty = elem_tys
                        .get(index)
                        .cloned()
                        .unwrap_or_else(|| self.llvm_type(self.operand_ty(op)));
                    if let Some(slot) = &slot {
                        let gep = self.fresh();
                        let _ = writeln!(
                            self.body,
                            "  {gep} = getelementptr {tup_ty}, ptr {slot}, i32 0, i32 {index}"
                        );
                        let lanes = self.mask_lanes(self.operand_ty(op));
                        if lanes > 0 {
                            let bytes = self.fresh();
                            let _ = writeln!(
                                self.body,
                                "  {bytes} = zext <{lanes} x i1> {value} to <{lanes} x i8>"
                            );
                            let _ = writeln!(
                                self.body,
                                "  store <{lanes} x i8> {bytes}, ptr {gep}, align 1"
                            );
                        } else {
                            let _ = writeln!(self.body, "  store {elem_ty} {value}, ptr {gep}");
                        }
                        continue;
                    }
                    let temp = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {temp} = insertvalue {tup_ty} {current}, {elem_ty} {value}, {index}"
                    );
                    current = temp;
                }
                if let Some(slot) = slot {
                    let out = self.fresh();
                    let _ = writeln!(self.body, "  {out} = load {tup_ty}, ptr {slot}");
                    return out;
                }
                current
            }
            Rvalue::TupleField { value, index, ty } => {
                let tup_ty = self.llvm_type(self.operand_ty(value));
                let operand = self.operand(value);
                let temp = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {temp} = extractvalue {tup_ty} {operand}, {index}"
                );
                let lanes = self.mask_lanes(*ty);
                if lanes > 0 {
                    return self.mask_from_storage(&temp, lanes);
                }
                temp
            }
            Rvalue::VectorCtor { args, splat, ty } => {
                let vec_ty = self.llvm_type(*ty);
                let (lanes, elem) = self.vec_shape(*ty);
                let elem_ty = self.llvm_type(elem);
                // Calls were evaluated into distinct MIR temporaries already.
                // Only repeated reads of the same scalar value share a load.
                let repeated = args.first().is_some_and(|first| {
                    args.iter().all(|arg| {
                    matches!((first, arg), (Operand::Copy(a), Operand::Copy(b)) if a == b)
                })
                });
                let vals: Vec<String> = if *splat || repeated {
                    let v = args
                        .first()
                        .map(|a| self.operand(a))
                        .unwrap_or_else(|| "0".to_string());
                    return self.splat_vector(v, &elem_ty, lanes, &vec_ty);
                } else {
                    args.iter().map(|a| self.operand(a)).collect()
                };
                let mut current = "poison".to_string();
                for (index, value) in vals.iter().enumerate() {
                    let next = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {next} = insertelement {vec_ty} {current}, {elem_ty} {value}, i32 {index}"
                    );
                    current = next;
                }
                current
            }
            Rvalue::VectorSwizzle { value, lanes, ty } => {
                let src_ty = self.llvm_type(self.operand_ty(value));
                let src = self.operand(value);
                let result_is_aggregate = matches!(
                    self.cx.kind(self.cx.resolve(*ty)),
                    TyKind::Vector(_, _) | TyKind::Simd(_, _)
                );
                if !result_is_aggregate && lanes.len() == 1 {
                    let out = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {out} = extractelement {src_ty} {src}, i32 {}",
                        lanes[0]
                    );
                    out
                } else {
                    let mask: Vec<String> = lanes.iter().map(|l| format!("i32 {l}")).collect();
                    let out = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {out} = shufflevector {src_ty} {src}, {src_ty} poison, <{} x i32> <{}>",
                        lanes.len(),
                        mask.join(", ")
                    );
                    out
                }
            }
            // Phase 30 §2.14 (rev 8): an integer vector `+`/`-`/`*` **wraps** (a plain
            // vector `add`/`sub`/`mul`), unlike the scalar forms, which trap (Phase 03
            // rev 17, D3). Division/remainder by a zero lane, `MIN / -1` and an
            // out-of-range shift count trap, via `guard_vector_int_op` below.
            Rvalue::VectorBinOp {
                op,
                lhs,
                rhs,
                splat,
                ty,
            } => {
                let vec_ty = self.llvm_type(*ty);
                let (lanes, elem) = self.vec_shape(*ty);
                let elem_ty = self.llvm_type(elem);
                let mut l = self.operand(lhs);
                let mut r = self.operand(rhs);
                if matches!(splat, mir::VecSplat::Left) {
                    l = self.splat_vector(l, &elem_ty, lanes, &vec_ty);
                }
                if matches!(splat, mir::VecSplat::Right) {
                    r = self.splat_vector(r, &elem_ty, lanes, &vec_ty);
                }
                // A30-11 (Phase 30 rev 8): integer `+ - *` wrap, but `/ %` by a zero lane,
                // `MIN / -1` and a shift count >= the width trap, as the scalar forms do.
                if let Some((bits, signed)) = self.int_kind_of(elem) {
                    self.guard_vector_int_op(*op, &l, &r, &vec_ty, &elem_ty, lanes, bits, signed);
                }
                let op_name = self.vec_binop_name(*op, elem);
                let out = self.fresh();
                let fast = if self.current_fast
                    && matches!(self.cx.kind(self.cx.resolve(elem)), TyKind::Float(_))
                {
                    " fast"
                } else {
                    ""
                };
                let _ = writeln!(self.body, "  {out} = {op_name}{fast} {vec_ty} {l}, {r}");
                out
            }
            Rvalue::VectorReduceAdd { value, .. } => {
                let src_ty = self.operand_ty(value);
                let vec_ty = self.llvm_type(src_ty);
                let (lanes, elem) = self.vec_shape(src_ty);
                let elem_ty = self.llvm_type(elem);
                let op_name = self.vec_binop_name(ast::BinOp::Add, elem);
                let loaded = self.operand(value);
                if matches!(
                    self.cx.kind(self.cx.resolve(elem)),
                    TyKind::Int(_) | TyKind::Uint(_) | TyKind::Char
                ) {
                    let intrinsic = format!("llvm.vector.reduce.add.v{lanes}{elem_ty}");
                    self.intrinsic_decls
                        .insert(format!("declare {elem_ty} @{intrinsic}({vec_ty})"));
                    let out = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {out} = call {elem_ty} @{intrinsic}({vec_ty} {loaded})"
                    );
                    return out;
                }
                // Float lanes only (integers returned above): the phase-33
                // `@fast_math` banner covers all float arithmetic, so the
                // ordered reduction chain is flagged like any `fadd`.
                let fast = if self.current_fast { " fast" } else { "" };
                let mut acc: Option<String> = None;
                for index in 0..lanes.max(0) {
                    let lane = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {lane} = extractelement {vec_ty} {loaded}, i32 {index}"
                    );
                    acc = Some(match acc {
                        None => lane,
                        Some(prev) => {
                            let sum = self.fresh();
                            let _ = writeln!(
                                self.body,
                                "  {sum} = {op_name}{fast} {elem_ty} {prev}, {lane}"
                            );
                            sum
                        }
                    });
                }
                acc.unwrap_or_else(|| "0".to_string())
            }
            Rvalue::IntToFloat { value, ty } => {
                let operand = self.operand(value);
                let source = self.operand_ty(value);
                // Phase 52 52B §32: the source's signedness picks the operation, and
                // the target's own rounding is what §32 accepts (ties-to-even).
                let op = match self.cx.kind(self.cx.resolve(source)) {
                    TyKind::Uint(_) => "uitofp",
                    _ => "sitofp",
                };
                let out = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {out} = {op} {} {operand} to {}",
                    self.llvm_type(source),
                    self.llvm_type(*ty)
                );
                out
            }
            Rvalue::FloatToInt { value, ty } => {
                let operand = self.operand(value);
                let source = self.operand_ty(value);
                // Phase 52 52B §19: the guard proved the value integral and in
                // range, so the conversion is exact; the target's signedness picks
                // the operation.
                let op = match self.cx.kind(self.cx.resolve(*ty)) {
                    TyKind::Uint(_) => "fptoui",
                    _ => "fptosi",
                };
                let out = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {out} = {op} {} {operand} to {}",
                    self.llvm_type(source),
                    self.llvm_type(*ty)
                );
                out
            }
            Rvalue::FloatResize { value, ty } => {
                let operand = self.operand(value);
                let source = self.operand_ty(value);
                let source_f32 = matches!(
                    self.cx.kind(self.cx.resolve(source)),
                    TyKind::Float(FloatTy::F32)
                );
                let target_f32 = matches!(
                    self.cx.kind(self.cx.resolve(*ty)),
                    TyKind::Float(FloatTy::F32)
                );
                if source_f32 == target_f32 {
                    return operand;
                }
                // Phase 52 52B §19: the exactness test that precedes it proved the
                // resize lossless, so this is `fpext` to a wider type and `fptrunc` to
                // a narrower one.
                let op = if source_f32 { "fpext" } else { "fptrunc" };
                let out = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {out} = {op} {} {operand} to {}",
                    self.llvm_type(source),
                    self.llvm_type(*ty)
                );
                out
            }
            Rvalue::IntWrap { value, ty } => {
                let operand = self.operand(value);
                let source = self.operand_ty(value);
                let (from, to) = (self.int_bits(source), self.int_bits(*ty));
                if from == 0 || to == 0 || from == to {
                    return operand;
                }
                // Phase 52 52B (§24): a narrowing truncates the high bits, and a
                // widening extends by the *source's* signedness, so the same bit
                // pattern is read in the target.
                let cast = if from < to {
                    match self.cx.kind(self.cx.resolve(source)) {
                        TyKind::Uint(_) => "zext",
                        _ => "sext",
                    }
                } else {
                    "trunc"
                };
                let converted = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {converted} = {cast} {} {operand} to {}",
                    self.llvm_type(source),
                    self.llvm_type(*ty)
                );
                converted
            }
            Rvalue::FloatSqrt { value, ty } => {
                let value = self.operand(value);
                let Some(sfx) = self.math_float_suffix(*ty) else {
                    return "poison".into();
                };
                let fty = self.llvm_type(*ty);
                let intrinsic = format!("llvm.sqrt.{sfx}");
                self.intrinsic_decls
                    .insert(format!("declare {fty} @{intrinsic}({fty})"));
                let out = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {out} = call {fty} @{intrinsic}({fty} {value})"
                );
                out
            }
            Rvalue::MatrixCtor { cols, ty } => {
                let mat_ty = self.llvm_type(*ty);
                let mut current = "undef".to_string();
                for (j, col) in cols.iter().enumerate() {
                    let col_ty = self.llvm_type(self.operand_ty(col));
                    let value = self.operand(col);
                    let next = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {next} = insertvalue {mat_ty} {current}, {col_ty} {value}, {j}"
                    );
                    current = next;
                }
                current
            }
            Rvalue::MatrixColumn { value, index, .. } => {
                let mat_ty = self.llvm_type(self.operand_ty(value));
                let loaded = self.operand(value);
                let out = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {out} = extractvalue {mat_ty} {loaded}, {index}"
                );
                out
            }
            Rvalue::SimdCompare { op, lhs, rhs, .. } => {
                let src = self.operand_ty(lhs);
                let simd_ty = self.llvm_type(src);
                let (_, elem) = self.vec_shape(src);
                let is_float = matches!(self.cx.kind(self.cx.resolve(elem)), TyKind::Float(_));
                let is_unsigned = matches!(
                    self.cx.kind(self.cx.resolve(elem)),
                    TyKind::Uint(_) | TyKind::Char
                );
                let inst = if is_float { "fcmp" } else { "icmp" };
                let pred = self.cmp_predicate(*op, is_float, is_unsigned);
                let l = self.operand(lhs);
                let r = self.operand(rhs);
                let out = self.fresh();
                let _ = writeln!(self.body, "  {out} = {inst} {pred} {simd_ty} {l}, {r}");
                out
            }
            Rvalue::SimdSelect { mask, a, b, ty } => {
                let mask_ty = self.llvm_type(self.operand_ty(mask));
                let simd_ty = self.llvm_type(*ty);
                let m = self.operand(mask);
                let x = self.operand(a);
                let y = self.operand(b);
                let out = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {out} = select {mask_ty} {m}, {simd_ty} {x}, {simd_ty} {y}"
                );
                out
            }
            Rvalue::SimdReduce { op, value, .. } => {
                let src = self.operand_ty(value);
                let (lanes, elem) = self.vec_shape(src);
                let simd_ty = self.llvm_type(src);
                let elem_ty = self.llvm_type(elem);
                let v = self.operand(value);
                let is_float = matches!(self.cx.kind(self.cx.resolve(elem)), TyKind::Float(_));
                if matches!(
                    self.cx.kind(self.cx.resolve(elem)),
                    TyKind::Int(_) | TyKind::Uint(_) | TyKind::Char
                ) {
                    let unsigned = matches!(
                        self.cx.kind(self.cx.resolve(elem)),
                        TyKind::Uint(_) | TyKind::Char
                    );
                    let kind = match op {
                        hir::ReduceOp::Min if unsigned => "umin",
                        hir::ReduceOp::Min => "smin",
                        hir::ReduceOp::Max if unsigned => "umax",
                        hir::ReduceOp::Max => "smax",
                        hir::ReduceOp::And => "and",
                        hir::ReduceOp::Or => "or",
                        hir::ReduceOp::Add => "add",
                    };
                    let intrinsic = format!("llvm.vector.reduce.{kind}.v{lanes}{elem_ty}");
                    self.intrinsic_decls
                        .insert(format!("declare {elem_ty} @{intrinsic}({simd_ty})"));
                    let out = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {out} = call {elem_ty} @{intrinsic}({simd_ty} {v})"
                    );
                    return out;
                }
                if is_float && matches!(op, hir::ReduceOp::Min | hir::ReduceOp::Max) {
                    let kind = if matches!(op, hir::ReduceOp::Min) {
                        "fmin"
                    } else {
                        "fmax"
                    };
                    let suffix = if matches!(
                        self.cx.kind(self.cx.resolve(elem)),
                        TyKind::Float(FloatTy::F64)
                    ) {
                        "f64"
                    } else {
                        "f32"
                    };
                    let intrinsic = format!("llvm.vector.reduce.{kind}.v{lanes}{suffix}");
                    self.intrinsic_decls
                        .insert(format!("declare {elem_ty} @{intrinsic}({simd_ty})"));
                    let out = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {out} = call {elem_ty} @{intrinsic}({simd_ty} {v})"
                    );
                    return self.correct_minmax_zero_vector(
                        matches!(op, hir::ReduceOp::Min),
                        lanes,
                        &elem_ty,
                        &simd_ty,
                        &v,
                        &out,
                    );
                }
                // Bitwise reductions (`reduce_and`/`reduce_or`).
                if matches!(op, hir::ReduceOp::And | hir::ReduceOp::Or) {
                    let inst = if matches!(op, hir::ReduceOp::And) {
                        "and"
                    } else {
                        "or"
                    };
                    let first = self.fresh();
                    let _ = writeln!(self.body, "  {first} = extractelement {simd_ty} {v}, i32 0");
                    let mut acc = first;
                    for i in 1..lanes.max(0) {
                        let lane = self.fresh();
                        let _ = writeln!(
                            self.body,
                            "  {lane} = extractelement {simd_ty} {v}, i32 {i}"
                        );
                        let out = self.fresh();
                        let _ = writeln!(self.body, "  {out} = {inst} {elem_ty} {acc}, {lane}");
                        acc = out;
                    }
                    return acc;
                }
                // A float `Add` (A31-10): an ordered `fadd` chain, the same order as the
                // `VecReduceAdd` path. The source forms reach `VecReduceAdd`, so this arm is
                // defensive, but it must not fall through to the min/max chain below.
                if is_float && matches!(op, hir::ReduceOp::Add) {
                    let fast = if self.current_fast { " fast" } else { "" };
                    let first = self.fresh();
                    let _ = writeln!(self.body, "  {first} = extractelement {simd_ty} {v}, i32 0");
                    let mut acc = first;
                    for i in 1..lanes.max(0) {
                        let lane = self.fresh();
                        let _ = writeln!(
                            self.body,
                            "  {lane} = extractelement {simd_ty} {v}, i32 {i}"
                        );
                        let sum = self.fresh();
                        let _ = writeln!(self.body, "  {sum} = fadd{fast} {elem_ty} {acc}, {lane}");
                        acc = sum;
                    }
                    return acc;
                }
                let inst = if is_float { "fcmp" } else { "icmp" };
                let unsigned = matches!(
                    self.cx.kind(self.cx.resolve(elem)),
                    TyKind::Uint(_) | TyKind::Char
                );
                let pred = match (op, is_float) {
                    (hir::ReduceOp::Min, true) => "olt",
                    (hir::ReduceOp::Min, false) if unsigned => "ult",
                    (hir::ReduceOp::Min, false) => "slt",
                    (_, true) => "ogt",
                    (_, false) if unsigned => "ugt",
                    (_, false) => "sgt",
                };
                let first = self.fresh();
                let _ = writeln!(self.body, "  {first} = extractelement {simd_ty} {v}, i32 0");
                let mut acc = first;
                for i in 1..lanes.max(0) {
                    let lane = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {lane} = extractelement {simd_ty} {v}, i32 {i}"
                    );
                    let cmp = self.fresh();
                    let _ = writeln!(self.body, "  {cmp} = {inst} {pred} {elem_ty} {acc}, {lane}");
                    let sel = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {sel} = select i1 {cmp}, {elem_ty} {acc}, {elem_ty} {lane}"
                    );
                    acc = sel;
                }
                acc
            }
            Rvalue::PlaceAddr { base, path } => {
                let ptr = self.access_place_addr(base, path);
                let out = self.fresh();
                let _ = writeln!(self.body, "  {out} = ptrtoint ptr {ptr} to i64");
                out
            }
            Rvalue::IndexAddr {
                base,
                index,
                unchecked,
            } => {
                let base_ty = self.operand_ty(base);
                let i = self.index_as_i64(index);
                let (p, l, elem) = match self.cx.kind(self.cx.resolve(base_ty)).clone() {
                    TyKind::Array(elem, n) => {
                        // Inline storage starts at element zero, with no slice header.
                        let len = self.concrete_array_len(base_ty, &n);
                        (self.addr_of(base), len.to_string(), elem)
                    }
                    kind => {
                        let b = self.operand(base);
                        let p = self.fresh();
                        let l = self.fresh();
                        let _ = writeln!(self.body, "  {p} = extractvalue {{ ptr, i64 }} {b}, 0");
                        let _ = writeln!(self.body, "  {l} = extractvalue {{ ptr, i64 }} {b}, 1");
                        let elem = match kind {
                            TyKind::RawColumn(e) | TyKind::Slice(e) | TyKind::OwnedSlice(e) => e,
                            _ => self.cx.i64_id(),
                        };
                        (p, l, elem)
                    }
                };
                if !unchecked {
                    let _ = writeln!(self.body, "  call void @tn_bounds_check(i64 {i}, i64 {l})");
                }
                let ety = self.elem_memory_type(elem);
                let addr = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {addr} = getelementptr {ety}, ptr {p}, i64 {i}"
                );
                let out = self.fresh();
                let _ = writeln!(self.body, "  {out} = ptrtoint ptr {addr} to i64");
                out
            }
            Rvalue::AddressOf(op) => match op {
                Operand::Copy(l) | Operand::Move(l) => {
                    let ty = self.local_ty.get(l).copied().unwrap_or(TyId(0));
                    let is_class = matches!(self.cx.kind(self.cx.resolve(ty)), TyKind::Class(_, _));
                    // A class handle is itself the address; any other local's address is its
                    // storage, which for a by-reference parameter is the pointer it was passed
                    // (`addr_of` loads it), not the value it points to.
                    let ptr = if is_class {
                        self.operand(op)
                    } else {
                        self.addr_of(op)
                    };
                    let out = self.fresh();
                    let _ = writeln!(self.body, "  {out} = ptrtoint ptr {ptr} to i64");
                    out
                }
                _ => "0".to_string(),
            },
            Rvalue::LayoutOf { of, is_align } => {
                let (size, align) = self.layout_of(*of);
                let value = if *is_align { align } else { size };
                format!("{value}")
            }
            Rvalue::TypeIdOf { of } => {
                let of = self.cx.resolve(*of);
                format!("{}", of.0)
            }
            Rvalue::TypeNameOf { of } => {
                let of = self.cx.resolve(*of);
                let name = ty::type_name(self.cx, self.defs, of);
                let op = Operand::Const(hir::Const::Str(name), self.cx.str_id());
                self.operand(&op)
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
                    ty::MetaValue::Int(n) => format!("{n}"),
                    ty::MetaValue::Bool(b) => (if b { "1" } else { "0" }).to_string(),
                    ty::MetaValue::Str(text) => {
                        let op = Operand::Const(hir::Const::Str(text), self.cx.str_id());
                        self.operand(&op)
                    }
                }
            }
            Rvalue::TypeInfo { of, .. } => {
                let of = self.cx.resolve(*of);
                format!("@tn_typeinfo_{}", of.0)
            }
            Rvalue::Reflection { of, .. } => {
                let of = self.cx.resolve(*of);
                format!("@tn_reflection_{}", of.0)
            }
            Rvalue::Convert { value, ty } => {
                let from_ty = self.operand_ty(value);
                let from_elem = self.elem_of(from_ty);
                let to_elem = self.elem_of(*ty);
                let from_llvm = self.llvm_type(from_ty);
                let to_llvm = self.llvm_type(*ty);
                let from_k = self.cx.kind(self.cx.resolve(from_elem)).clone();
                let to_k = self.cx.kind(self.cx.resolve(to_elem)).clone();
                let bits = |k: &TyKind| -> i64 {
                    match k {
                        TyKind::Int(i) => match i {
                            IntTy::I8 => 8,
                            IntTy::I16 => 16,
                            IntTy::I32 => 32,
                            IntTy::I64 => 64,
                            IntTy::Isize => self.cx.pointer_bits() as i64,
                        },
                        TyKind::Uint(u) => match u {
                            UintTy::U8 => 8,
                            UintTy::U16 => 16,
                            UintTy::U32 => 32,
                            UintTy::U64 => 64,
                            UintTy::Usize => self.cx.pointer_bits() as i64,
                        },
                        TyKind::Float(f) => match f {
                            FloatTy::F32 => 32,
                            FloatTy::F64 => 64,
                        },
                        _ => 0,
                    }
                };
                let mnemonic = match (&from_k, &to_k) {
                    (TyKind::Int(_), TyKind::Int(_)) => {
                        if bits(&to_k) > bits(&from_k) {
                            "sext"
                        } else {
                            "trunc"
                        }
                    }
                    (TyKind::Uint(_), TyKind::Uint(_)) => {
                        if bits(&to_k) > bits(&from_k) {
                            "zext"
                        } else {
                            "trunc"
                        }
                    }
                    (TyKind::Float(_), TyKind::Float(_)) => {
                        if bits(&to_k) > bits(&from_k) {
                            "fpext"
                        } else {
                            "fptrunc"
                        }
                    }
                    // Phase 52 rev 3 (P52-02): the implicit lossless pairs the element-wise
                    // widening never needed.
                    (TyKind::Uint(_), TyKind::Int(_)) => {
                        if bits(&to_k) > bits(&from_k) {
                            "zext"
                        } else {
                            "trunc"
                        }
                    }
                    (TyKind::Int(_), TyKind::Float(_)) => "sitofp",
                    (TyKind::Uint(_), TyKind::Float(_)) => "uitofp",
                    _ => "bitcast",
                };
                let v = self.operand(value);
                if from_llvm == to_llvm {
                    return v;
                }
                let out = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {out} = {mnemonic} {from_llvm} {v} to {to_llvm}"
                );
                out
            }
            Rvalue::Wrapping { mul, lhs, rhs, ty } => {
                // Phase 47 §21.1: the modular combine. LLVM's `add`/`mul` without
                // `nsw`/`nuw` *are* the wrap, so the flags are the whole difference
                // between this and a checked operation — emitting them would be the
                // promise the combine does not make.
                let ty_text = self.llvm_type(*ty);
                let l = self.operand(lhs);
                let r = self.operand(rhs);
                let op = if *mul { "mul" } else { "add" };
                let out = self.fresh();
                let _ = writeln!(self.body, "  {out} = {op} {ty_text} {l}, {r}");
                out
            }
            Rvalue::Saturating { sub, lhs, rhs, ty } => {
                let elem = self.elem_of(*ty);
                let signed = matches!(self.cx.kind(self.cx.resolve(elem)), TyKind::Int(_));
                let base = match (signed, sub) {
                    (true, false) => "llvm.sadd.sat",
                    (true, true) => "llvm.ssub.sat",
                    (false, false) => "llvm.uadd.sat",
                    (false, true) => "llvm.usub.sat",
                };
                let suffix = match self.cx.kind(self.cx.resolve(*ty)).clone() {
                    TyKind::Simd(e, n) => format!("v{}i{}", n, self.int_bits(e)),
                    _ => format!("i{}", self.int_bits(elem)),
                };
                let name = format!("{base}.{suffix}");
                let llvm_ty = self.llvm_type(*ty);
                self.intrinsic_decls
                    .insert(format!("declare {llvm_ty} @{name}({llvm_ty}, {llvm_ty})"));
                let l = self.operand(lhs);
                let r = self.operand(rhs);
                let out = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {out} = call {llvm_ty} @{name}({llvm_ty} {l}, {llvm_ty} {r})"
                );
                out
            }
            Rvalue::SimdLoad { slice, index, ty } => {
                let (lanes, elem) = self.vec_shape(*ty);
                let vec_ty = self.llvm_type(*ty);
                let elem_ty = self.llvm_type(elem);
                let s = self.operand(slice);
                let ptr = self.fresh();
                let len = self.fresh();
                let _ = writeln!(self.body, "  {ptr} = extractvalue {{ ptr, i64 }} {s}, 0");
                let _ = writeln!(self.body, "  {len} = extractvalue {{ ptr, i64 }} {s}, 1");
                // The index may be narrower than `i64` (a variable `i32`); the
                // bounds check and the gep are always `i64`, as in `index_slice`.
                let idx = self.index_as_i64(index);
                let _ = writeln!(
                    self.body,
                    "  call void @tn_simd_bounds_check_range(i64 {idx}, i64 {lanes}, i64 {len})"
                );
                let inner = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {inner} = getelementptr {elem_ty}, ptr {ptr}, i64 {idx}"
                );
                let out = self.fresh();
                let _ = writeln!(self.body, "  {out} = load {vec_ty}, ptr {inner}, align 1");
                out
            }
            Rvalue::Gather { slice, indices, ty } => {
                let (lanes, elem) = self.vec_shape(*ty);
                let vec_ty = self.llvm_type(*ty);
                let elem_ty = self.llvm_type(elem);
                let idx_ty = self.llvm_type(self.operand_ty(indices));
                let idx_elem = self.elem_of(self.operand_ty(indices));
                let idx_elem_ty = self.llvm_type(idx_elem);
                let s = self.operand(slice);
                let ptr = self.fresh();
                let len = self.fresh();
                let _ = writeln!(self.body, "  {ptr} = extractvalue {{ ptr, i64 }} {s}, 0");
                let _ = writeln!(self.body, "  {len} = extractvalue {{ ptr, i64 }} {s}, 1");
                let iv = self.operand(indices);
                let mut result = "undef".to_string();
                for j in 0..lanes.max(0) {
                    let idx = self.fresh();
                    let _ = writeln!(self.body, "  {idx} = extractelement {idx_ty} {iv}, i32 {j}");
                    // An unsigned lane index is zero-extended (A34-08).
                    let idx64 = self.lane_index_as_i64(&idx, &idx_elem_ty, idx_elem);
                    let _ = writeln!(
                        self.body,
                        "  call void @tn_bounds_check(i64 {idx64}, i64 {len})"
                    );
                    let gp = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {gp} = getelementptr {elem_ty}, ptr {ptr}, i64 {idx64}"
                    );
                    let e = self.fresh();
                    let _ = writeln!(self.body, "  {e} = load {elem_ty}, ptr {gp}");
                    let nv = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {nv} = insertelement {vec_ty} {result}, {elem_ty} {e}, i32 {j}"
                    );
                    result = nv;
                }
                result
            }
            Rvalue::SimdStore { .. } | Rvalue::Scatter { .. } => "0".to_string(),
            Rvalue::RawRead { of, addr } => {
                let cty = self.llvm_type(*of);
                let a = self.operand(addr);
                let p = self.fresh();
                let _ = writeln!(self.body, "  {p} = inttoptr i64 {a} to ptr");
                let v = self.fresh();
                let _ = writeln!(self.body, "  {v} = load {cty}, ptr {p}");
                v
            }
            Rvalue::RawWrite { .. } => "0".to_string(),
            Rvalue::IntToPtr { addr } => {
                let a = self.operand(addr);
                let out = self.fresh();
                let _ = writeln!(self.body, "  {out} = inttoptr i64 {a} to ptr");
                out
            }
            Rvalue::PtrToInt { value } => {
                let v = self.operand(value);
                let out = self.fresh();
                let _ = writeln!(self.body, "  {out} = ptrtoint ptr {v} to i64");
                out
            }
            Rvalue::PtrRead { value, of } => {
                let cty = self.llvm_type(*of);
                let p = self.operand(value);
                let out = self.fresh();
                let _ = writeln!(self.body, "  {out} = load {cty}, ptr {p}");
                out
            }
            Rvalue::PtrWrite { .. } => "0".to_string(),
            Rvalue::Atomic {
                op,
                place,
                value,
                expected,
                order,
                of,
            } => match op {
                hir::AtomicOp::Store => "0".to_string(),
                _ => {
                    let struct_ty = self.llvm_type(self.operand_ty(place));
                    let (_, align) = self.layout_of(*of);
                    let base = self.addr_of(place);
                    let slot = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {slot} = getelementptr inbounds {struct_ty}, ptr {base}, i32 0, i32 0"
                    );
                    let elem = self.llvm_type(*of);
                    let order = match order {
                        hir::AtomicOrder::Relaxed => "monotonic",
                        hir::AtomicOrder::Acquire => "acquire",
                        hir::AtomicOrder::Release => "release",
                        hir::AtomicOrder::AcqRel => "acq_rel",
                        hir::AtomicOrder::SeqCst => "seq_cst",
                    };
                    // A *failing* compare-exchange performs no store, so its ordering is
                    // the load half of the operation's — LLVM rejects `release`/`acq_rel`
                    // as failure orderings outright, and the C backend derives the same two.
                    let failure = match order {
                        "release" => "monotonic",
                        "acq_rel" => "acquire",
                        other => other,
                    };
                    let out = self.fresh();
                    if matches!(op, hir::AtomicOp::CompareExchange) {
                        // `cmpxchg` yields `{ T, i1 }`, and the operation reports that i1 —
                        // the same answer the C backend's `__atomic_compare_exchange_n`
                        // gives. The operation carries one ordering, so it is the success
                        // *and* the failure ordering.
                        let expected = expected
                            .as_ref()
                            .map(|value| self.operand(value))
                            .unwrap_or_else(|| "0".to_string());
                        let desired = value
                            .as_ref()
                            .map(|value| self.operand(value))
                            .unwrap_or_else(|| "0".to_string());
                        let pair = self.fresh();
                        let _ = writeln!(
                            self.body,
                            "  {pair} = cmpxchg ptr {slot}, {elem} {expected}, {elem} {desired} {order} {failure}"
                        );
                        let _ = writeln!(
                            self.body,
                            "  {out} = extractvalue {{ {elem}, i1 }} {pair}, 1"
                        );
                    } else if matches!(op, hir::AtomicOp::Load) {
                        let _ = writeln!(
                            self.body,
                            "  {out} = load atomic {elem}, ptr {slot} {order}, align {align}"
                        );
                    } else {
                        let which = if matches!(op, hir::AtomicOp::FetchAdd) {
                            "add"
                        } else {
                            "sub"
                        };
                        let delta = value
                            .as_ref()
                            .map(|value| self.operand(value))
                            .unwrap_or_else(|| "0".to_string());
                        let _ = writeln!(
                            self.body,
                            "  {out} = atomicrmw {which} ptr {slot}, {elem} {delta} {order}"
                        );
                    }
                    out
                }
            },
            Rvalue::CriticalSection {
                base,
                closure,
                write,
                policy,
                of,
            } => {
                self.emit_critical_section(base, closure, *write, *policy, *of);
                "0".to_string()
            }
            Rvalue::CancelPoll { .. } => {
                // Phase 47 rev 67 (H3a): `tn_cancel_poll` answers whether this iteration was cancelled.
                let raw = self.fresh();
                let flag = self.fresh();
                let _ = writeln!(self.body, "  {raw} = call i64 @tn_cancel_poll()");
                let _ = writeln!(self.body, "  {flag} = icmp ne i64 {raw}, 0");
                flag
            }
            Rvalue::ParallelSlot { .. } => {
                // Phase 47 increment E: the slot this pooled body is running under.
                let slot = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {slot} = call i64 @tn_parallel_current_worker()"
                );
                slot
            }
            Rvalue::ParallelWorkers {
                count, grainsize, ..
            } => {
                // Phase 47 increment E: the participating slot count this range will use.
                let n = self.operand(count);
                let workers = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {workers} = call i64 @tn_parallel_workers(i64 {n}, i64 {grainsize})"
                );
                workers
            }
            Rvalue::ParallelFor {
                count,
                closure,
                grainsize,
            } => {
                // Phase 47 increment I: the outlined body's closure pair goes to the runtime
                // by address (code then environment), the layout every closure call uses.
                let n = self.operand(count);
                let pair = self.addr_of(closure);
                let _ = writeln!(
                    self.body,
                    "  call void @tn_parallel_for(i64 {n}, i64 {grainsize}, ptr {pair})"
                );
                "0".to_string()
            }
            Rvalue::Pin { value, of } => {
                let cty = self.llvm_type(*of);
                let (size, align) = self.layout_of(*of);
                let v = self.operand(value);
                let p = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {p} = call ptr @tn_alloc(i64 {size}, i64 {align})"
                );
                let _ = writeln!(self.body, "  store {cty} {v}, ptr {p}");
                p
            }
            Rvalue::SliceFromParts { ptr, len, ty } => {
                let slice_ty = self.llvm_type(*ty);
                let addr = self.operand(ptr);
                let p = self.fresh();
                let _ = writeln!(self.body, "  {p} = inttoptr i64 {addr} to ptr");
                let l = self.operand(len);
                let a = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {a} = insertvalue {slice_ty} undef, ptr {p}, 0"
                );
                let b = self.fresh();
                let _ = writeln!(self.body, "  {b} = insertvalue {slice_ty} {a}, i64 {l}, 1");
                b
            }
            Rvalue::SliceTail { base, start } => {
                let slice_ty = self.llvm_type(self.operand_ty(base));
                let b = self.operand(base);
                let s = self.operand(start);
                let idx_ty = self.llvm_type(self.operand_ty(start));
                let s64 = if idx_ty == "i64" {
                    s
                } else {
                    let extended = self.fresh();
                    let _ = writeln!(self.body, "  {extended} = sext {idx_ty} {s} to i64");
                    extended
                };
                let len = self.fresh();
                let _ = writeln!(self.body, "  {len} = extractvalue {slice_ty} {b}, 1");
                // A zero-width range check accepts a start equal to the length
                // and rejects a start past the end (the sub-view precondition).
                let _ = writeln!(
                    self.body,
                    "  call void @tn_bounds_check_range(i64 {s64}, i64 0, i64 {len})"
                );
                let ptr = self.fresh();
                let _ = writeln!(self.body, "  {ptr} = extractvalue {slice_ty} {b}, 0");
                let elem = match self.cx.kind(self.cx.resolve(self.operand_ty(base))).clone() {
                    TyKind::Slice(e) | TyKind::OwnedSlice(e) => e,
                    _ => self.cx.i64_id(),
                };
                let ety = self.elem_memory_type(elem);
                let np = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {np} = getelementptr {ety}, ptr {ptr}, i64 {s64}"
                );
                let nl = self.fresh();
                let _ = writeln!(self.body, "  {nl} = sub i64 {len}, {s64}");
                let one = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {one} = insertvalue {slice_ty} undef, ptr {np}, 0"
                );
                let two = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {two} = insertvalue {slice_ty} {one}, i64 {nl}, 1"
                );
                two
            }
            Rvalue::SliceRange { base, start, end } => {
                // Phase 54 §2.8 item 3: an array base contributes its storage
                // address and static length; a slice keeps `.ptr`/`.len`.
                let base_ty = self.operand_ty(base);
                let base_kind = self.cx.kind(self.cx.resolve(base_ty)).clone();
                let (slice_ty, ptr, len, elem) = match base_kind {
                    TyKind::Array(elem, n) => (
                        "{ ptr, i64 }".to_string(),
                        self.addr_of(base),
                        format!("{n}"),
                        elem,
                    ),
                    TyKind::Slice(elem) | TyKind::OwnedSlice(elem) => {
                        let slice_ty = self.llvm_type(base_ty);
                        let b = self.operand(base);
                        let ptr = self.fresh();
                        let _ = writeln!(self.body, "  {ptr} = extractvalue {slice_ty} {b}, 0");
                        let len = self.fresh();
                        let _ = writeln!(self.body, "  {len} = extractvalue {slice_ty} {b}, 1");
                        (slice_ty, ptr, len, elem)
                    }
                    _ => (
                        self.llvm_type(base_ty),
                        "null".to_string(),
                        "0".to_string(),
                        self.cx.i64_id(),
                    ),
                };
                let widen = |this: &mut Self, op: &Operand| {
                    let v = this.operand(op);
                    let ty = this.llvm_type(this.operand_ty(op));
                    if ty == "i64" {
                        v
                    } else {
                        let x = this.fresh();
                        let _ = writeln!(this.body, "  {x} = sext {ty} {v} to i64");
                        x
                    }
                };
                let s = match start {
                    Some(start) => widen(self, start),
                    None => "0".to_string(),
                };
                let e = match end {
                    Some(end) => widen(self, end),
                    None => len.clone(),
                };
                let count = self.fresh();
                let _ = writeln!(self.body, "  {count} = sub i64 {e}, {s}");
                // Phase 50 §3.3: one (index, count, len) check covers
                // `0 <= start`, `start <= end` and `end <= len`.
                let _ = writeln!(
                    self.body,
                    "  call void @tn_bounds_check_range(i64 {s}, i64 {count}, i64 {len})"
                );
                let ety = self.elem_memory_type(elem);
                let np = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {np} = getelementptr {ety}, ptr {ptr}, i64 {s}"
                );
                let one = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {one} = insertvalue {slice_ty} undef, ptr {np}, 0"
                );
                let two = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {two} = insertvalue {slice_ty} {one}, i64 {count}, 1"
                );
                two
            }
            Rvalue::MemCopy { .. } => "0".to_string(),
            Rvalue::DropRange { .. } => "0".to_string(),
            Rvalue::ColumnAlloc { of, count, ty } => {
                let elem = self.cx.resolve(*of);
                let (size, align) = self.layout_of(elem);
                let col_ty = self.llvm_type(*ty);
                let n = self.operand(count);
                let bytes = self.fresh();
                let _ = writeln!(self.body, "  {bytes} = mul i64 {n}, {size}");
                let p = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {p} = call ptr @tn_alloc_desc(i64 {bytes}, i64 {align}, ptr @tn_desc_slice{})",
                    elem.0
                );
                let _ = writeln!(
                    self.body,
                    "  call void @llvm.memset.p0.i64(ptr {p}, i8 0, i64 {bytes}, i1 false)"
                );
                let a = self.fresh();
                let _ = writeln!(self.body, "  {a} = insertvalue {col_ty} undef, ptr {p}, 0");
                let b = self.fresh();
                let _ = writeln!(self.body, "  {b} = insertvalue {col_ty} {a}, i64 {n}, 1");
                b
            }
            Rvalue::IndexSet { .. } => "0".to_string(),
            Rvalue::ColumnPush { base, value, ty } => {
                let elem = match self.cx.kind(self.cx.resolve(*ty)).clone() {
                    TyKind::RawColumn(e) => self.cx.resolve(e),
                    _ => self.cx.i64_id(),
                };
                let ety = self.llvm_type(elem);
                let col_ty = self.llvm_type(*ty);
                let (size, align) = self.layout_of(elem);
                let b = self.operand(base);
                let v = self.operand(value);
                let old_ptr = self.fresh();
                let _ = writeln!(self.body, "  {old_ptr} = extractvalue {col_ty} {b}, 0");
                let old_len = self.fresh();
                let _ = writeln!(self.body, "  {old_len} = extractvalue {col_ty} {b}, 1");
                let new_len = self.fresh();
                let _ = writeln!(self.body, "  {new_len} = add i64 {old_len}, 1");
                let old_bytes = self.fresh();
                let _ = writeln!(self.body, "  {old_bytes} = mul i64 {old_len}, {size}");
                let new_bytes = self.fresh();
                let _ = writeln!(self.body, "  {new_bytes} = mul i64 {new_len}, {size}");
                let p = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {p} = call ptr @tn_alloc(i64 {new_bytes}, i64 {align})"
                );
                let _ = writeln!(
                    self.body,
                    "  call void @llvm.memcpy.p0.p0.i64(ptr {p}, ptr {old_ptr}, i64 {old_bytes}, i1 false)"
                );
                let slot = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {slot} = getelementptr {ety}, ptr {p}, i64 {old_len}"
                );
                let _ = writeln!(self.body, "  store {ety} {v}, ptr {slot}");
                let a = self.fresh();
                let _ = writeln!(self.body, "  {a} = insertvalue {col_ty} undef, ptr {p}, 0");
                let c = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {c} = insertvalue {col_ty} {a}, i64 {new_len}, 1"
                );
                c
            }
            Rvalue::PtrOffset { value, index, of } => {
                let cty = self.llvm_type(*of);
                let p = self.operand(value);
                let i = self.operand(index);
                let out = self.fresh();
                let _ = writeln!(self.body, "  {out} = getelementptr {cty}, ptr {p}, i64 {i}");
                out
            }
            Rvalue::MaskTest { op, value, .. } => {
                let mask_ty = self.llvm_type(self.operand_ty(value));
                let lanes = self.mask_lanes(self.operand_ty(value));
                let combine = if matches!(op, hir::MaskTestOp::All) {
                    "and"
                } else {
                    "or"
                };
                let m = self.operand(value);
                let mut acc: Option<String> = None;
                for i in 0..lanes.max(0) {
                    let lane = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {lane} = extractelement {mask_ty} {m}, i32 {i}"
                    );
                    acc = Some(match acc {
                        None => lane,
                        Some(prev) => {
                            let out = self.fresh();
                            let _ = writeln!(self.body, "  {out} = {combine} i1 {prev}, {lane}");
                            out
                        }
                    });
                }
                let base = acc.unwrap_or_else(|| "false".to_string());
                if matches!(op, hir::MaskTestOp::None) {
                    let out = self.fresh();
                    let _ = writeln!(self.body, "  {out} = xor i1 {base}, true");
                    out
                } else {
                    base
                }
            }
            Rvalue::MathUnary { op, value, ty } => {
                let value = self.operand(value);
                let fty = self.llvm_type(*ty);
                let out = self.fresh();
                // Component math is scalarized in HIR. Only signed integers
                // need abs. With poison disabled, MIN is the only negative result.
                if matches!(op, hir::MathUnaryOp::Abs) {
                    match self.cx.kind(self.cx.resolve(*ty)) {
                        TyKind::Uint(_) => return value,
                        TyKind::Int(_) => {
                            let name = format!("llvm.abs.{fty}");
                            self.intrinsic_decls
                                .insert(format!("declare {fty} @{name}({fty}, i1)"));
                            let _ = writeln!(
                                self.body,
                                "  {out} = call {fty} @{name}({fty} {value}, i1 false)"
                            );
                            let overflow = self.fresh();
                            let _ = writeln!(self.body, "  {overflow} = icmp slt {fty} {out}, 0");
                            self.trap_if(&overflow, 0);
                            return out;
                        }
                        _ => {}
                    }
                }
                let Some(sfx) = self.math_float_suffix(*ty) else {
                    return "poison".into();
                };
                // Prefer the LLVM intrinsic where one exists (`llvm.fabs`,
                // `llvm.sin`, …); `tan` remains a runtime/libm call.
                let intrinsic = match op.mnemonic() {
                    "abs" => Some("llvm.fabs"),
                    "sin" => Some("llvm.sin"),
                    "cos" => Some("llvm.cos"),
                    "floor" => Some("llvm.floor"),
                    "ceil" => Some("llvm.ceil"),
                    "round" => Some("llvm.round"),
                    // Phase 52 52B §26: toward zero, so it differs from `floor`
                    // for a negative value.
                    "trunc" => Some("llvm.trunc"),
                    _ => None,
                };
                match intrinsic {
                    Some(base) => {
                        let intrinsic = format!("{base}.{sfx}");
                        self.intrinsic_decls
                            .insert(format!("declare {fty} @{intrinsic}({fty})"));
                        let _ = writeln!(
                            self.body,
                            "  {out} = call {fty} @{intrinsic}({fty} {value})"
                        );
                    }
                    None => {
                        let name = format!("tn_{}_{}", op.mnemonic(), sfx);
                        let _ = writeln!(self.body, "  {out} = call {fty} @{name}({fty} {value})");
                    }
                }
                out
            }
            Rvalue::MathBinary { op, lhs, rhs, ty } => {
                let l = self.operand(lhs);
                let r = self.operand(rhs);
                let fty = self.llvm_type(*ty);
                // Phase 47 increment E gap-fill: `min`/`max` over an *integral*
                // type has no NaN or signed-zero question, so it takes the
                // integer intrinsic (`smin`/`smax`, `umin`/`umax`). The float
                // path below was invalid IR for an integer operand: it emitted
                // `llvm.minnum.f32(i32, i32)` and compared the operands with
                // `fcmp ... 0.0`.
                let integral = matches!(
                    self.cx.kind(self.cx.resolve(*ty)),
                    TyKind::Int(_) | TyKind::Uint(_)
                );
                if integral {
                    let prefix = if matches!(self.cx.kind(self.cx.resolve(*ty)), TyKind::Uint(_)) {
                        "u"
                    } else {
                        "s"
                    };
                    let name = format!("llvm.{prefix}{}.{fty}", op.mnemonic());
                    self.intrinsic_decls
                        .insert(format!("declare {fty} @{name}({fty}, {fty})"));
                    let out = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {out} = call {fty} @{name}({fty} {l}, {fty} {r})"
                    );
                    out
                } else {
                    let sfx = if matches!(
                        self.cx.kind(self.cx.resolve(*ty)),
                        TyKind::Float(FloatTy::F64)
                    ) {
                        "f64"
                    } else {
                        "f32"
                    };
                    let name = format!("llvm.{}num.{sfx}", op.mnemonic());
                    self.intrinsic_decls
                        .insert(format!("declare {fty} @{name}({fty}, {fty})"));
                    let out = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {out} = call {fty} @{name}({fty} {l}, {fty} {r})"
                    );
                    self.correct_minmax_zero_pair(
                        matches!(op, hir::MathBinaryOp::Min),
                        &fty,
                        &l,
                        &r,
                        &out,
                    )
                }
            }
            Rvalue::Len(value, ty) => {
                let want = self.llvm_type(*ty);
                if let Some(inclusive) = self.range_kind(value) {
                    // Range length = end - start (+1 if inclusive).
                    let range_ty = self.llvm_type(self.operand_ty(value));
                    let elem_ty = match self
                        .cx
                        .kind(self.cx.resolve(self.operand_ty(value)))
                        .clone()
                    {
                        TyKind::Range(inner, _)
                        | TyKind::RangeTo(inner, _)
                        | TyKind::RangeFrom(inner) => self.llvm_type(inner),
                        _ => "i64".to_string(),
                    };
                    let loaded = self.operand(value);
                    let start = self.fresh();
                    let _ = writeln!(self.body, "  {start} = extractvalue {range_ty} {loaded}, 0");
                    let end = self.fresh();
                    let _ = writeln!(self.body, "  {end} = extractvalue {range_ty} {loaded}, 1");
                    let diff = self.fresh();
                    let _ = writeln!(self.body, "  {diff} = sub {elem_ty} {end}, {start}");
                    let with_inc = if inclusive {
                        let inc = self.fresh();
                        let _ = writeln!(self.body, "  {inc} = add {elem_ty} {diff}, 1");
                        inc
                    } else {
                        diff
                    };
                    if want == elem_ty {
                        with_inc
                    } else {
                        // Phase 50 §3.3: a range over a *narrow* integer kind is
                        // iterable, so the count computed in the element type
                        // widens to the index type (an unsigned element
                        // zero-extends, a signed one sign-extends) — emitting
                        // `trunc i8 ... to i32` is not a widening cast.
                        let cast = match self
                            .cx
                            .kind(self.cx.resolve(self.operand_ty(value)))
                            .clone()
                        {
                            TyKind::Range(inner, _)
                            | TyKind::RangeTo(inner, _)
                            | TyKind::RangeFrom(inner)
                                if self.int_bits(*ty) > self.int_bits(inner) =>
                            {
                                match self.cx.kind(self.cx.resolve(inner)).clone() {
                                    TyKind::Uint(_) => "zext",
                                    _ => "sext",
                                }
                            }
                            _ => "trunc",
                        };
                        let narrowed = self.fresh();
                        let _ = writeln!(
                            self.body,
                            "  {narrowed} = {cast} {elem_ty} {with_inc} to {want}"
                        );
                        narrowed
                    }
                } else if let TyKind::Array(_, n) = self
                    .cx
                    .kind(self.cx.resolve(self.operand_ty(value)))
                    .clone()
                {
                    // A fixed array has no length word: its length is the constant `N`
                    // (defect D4: the slice path took `extractvalue ..., 1` of the array).
                    let n = self.concrete_array_len(self.operand_ty(value), &n);
                    format!("{n}")
                } else {
                    let slice_ty = self.llvm_type(self.operand_ty(value));
                    let loaded = self.operand(value);
                    let len = self.fresh();
                    let _ = writeln!(self.body, "  {len} = extractvalue {slice_ty} {loaded}, 1");
                    if want == "i64" {
                        len
                    } else {
                        let narrowed = self.fresh();
                        let _ = writeln!(self.body, "  {narrowed} = trunc i64 {len} to {want}");
                        narrowed
                    }
                }
            }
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
                // placeholder of the unit's shape, not a two-field aggregate.
                if matches!(self.cx.kind(self.cx.resolve(*ty)), TyKind::RangeFull) {
                    return "0".to_string();
                }
                let range_ty = self.llvm_type(*ty);
                let elem_ty = match self.cx.kind(self.cx.resolve(*ty)).clone() {
                    TyKind::Range(inner, _)
                    | TyKind::RangeTo(inner, _)
                    | TyKind::RangeFrom(inner) => self.llvm_type(inner),
                    _ => "i64".to_string(),
                };
                let start = match start {
                    Some(op) => self.operand(op),
                    None => "0".to_string(),
                };
                let end = match end {
                    Some(op) => self.operand(op),
                    None => self.range_missing_end(*ty),
                };
                let s0 = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {s0} = insertvalue {range_ty} undef, {elem_ty} {start}, 0"
                );
                let s1 = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {s1} = insertvalue {range_ty} {s0}, {elem_ty} {end}, 1"
                );
                s1
            }
            Rvalue::Is { value, target, .. } => {
                let resolved = self.cx.resolve(self.operand_ty(value));
                if matches!(self.cx.kind(resolved), TyKind::Unknown) {
                    // Phase 52: an `unknown` value carries the `TypeInfo`
                    // pointer of its concrete type, so the test is the identity
                    // of that descriptor (design §2.5).
                    let box_ty = self.llvm_type(resolved);
                    let v = self.operand(value);
                    let info = self.fresh();
                    let _ = writeln!(self.body, "  {info} = extractvalue {box_ty} {v}, 0");
                    let cmp = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {cmp} = icmp eq ptr {info}, @tn_typeinfo_{}",
                        target.0
                    );
                    cmp
                } else if matches!(self.cx.kind(resolved), TyKind::Class(_, _)) {
                    let ptr = self.operand(value);
                    let vt = self.fresh();
                    let _ = writeln!(self.body, "  {vt} = load ptr, ptr {ptr}");
                    let mut acc = "false".to_string();
                    for key in self.is_vtable_keys(*target) {
                        let cmp = self.fresh();
                        let _ = writeln!(self.body, "  {cmp} = icmp eq ptr {vt}, @tn_vt{key}");
                        let or = self.fresh();
                        let _ = writeln!(self.body, "  {or} = or i1 {acc}, {cmp}");
                        acc = or;
                    }
                    acc
                } else if let TyKind::Interface(source_iface, _) = self.cx.kind(resolved).clone() {
                    // Phase 52 52C §46/§49: an interface value carries the itable of
                    // its (concrete type, source interface) pair, and that pointer
                    // identifies the concrete type — the trampolines are named per
                    // implementer — so the candidates are the types that are an
                    // instance of `target` *and* implement the source interface.
                    let value = self.operand(value);
                    let itable = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {itable} = extractvalue {{ ptr, ptr }} {value}, 1"
                    );
                    let mut acc = "false".to_string();
                    // C5c: a generic class instance's table is keyed by its arguments;
                    // an instance with no table cannot be the value's itable.
                    if let Some(deps) = &mut self.ir_dependencies {
                        deps.dynamic = true;
                    }
                    for (d, args) in self.iface_is_objects(*target, source_iface) {
                        let inst = args.interface_key(self.cx);
                        // The construction site's rule: the instance table, else the
                        // single table of a nominal implementer.
                        let table = self
                            .itable_names_inst
                            .get(&(d, source_iface, inst.clone()))
                            .or_else(|| self.itable_names.get(&(d, source_iface)))
                            .cloned();
                        let name = match table {
                            Some(name) => name,
                            None if inst.is_empty() => {
                                format!("@tn_it_{}_{}", d.0, source_iface.0)
                            }
                            None => continue,
                        };
                        let cmp = self.fresh();
                        let _ = writeln!(self.body, "  {cmp} = icmp eq ptr {itable}, {name}");
                        let or = self.fresh();
                        let _ = writeln!(self.body, "  {or} = or i1 {acc}, {cmp}");
                        acc = or;
                    }
                    acc
                } else {
                    "false".to_string()
                }
            }
            Rvalue::UnknownCtor { value, of, ty } => {
                // Phase 52 (§2.1): allocate the payload with its own size and
                // alignment, store one bitwise copy, then build the box.
                let of = self.cx.resolve(*of);
                let box_ty = self.llvm_type(self.cx.resolve(*ty));
                let (size, align) = self.layout_of(of);
                let payload = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {payload} = call ptr @tn_alloc(i64 {size}, i64 {align})"
                );
                let value_ty = self.llvm_type(of);
                let v = self.operand(value);
                let _ = writeln!(self.body, "  store {value_ty} {v}, ptr {payload}");
                let info = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {info} = insertvalue {box_ty} undef, ptr @tn_typeinfo_{}, 0",
                    of.0
                );
                let s1 = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {s1} = insertvalue {box_ty} {info}, ptr {payload}, 1"
                );
                s1
            }
            Rvalue::UnknownPayload { value, of, .. } => {
                // Phase 52: the narrowed read - the payload is a `Copy` value,
                // so loading it copies; the box stays owned by the local.
                let box_ty = self.llvm_type(self.cx.unknown_id());
                let v = self.operand(value);
                let payload = self.fresh();
                let _ = writeln!(self.body, "  {payload} = extractvalue {box_ty} {v}, 1");
                let value_ty = self.llvm_type(self.cx.resolve(*of));
                let out = self.fresh();
                let _ = writeln!(self.body, "  {out} = load {value_ty}, ptr {payload}");
                out
            }
            Rvalue::StructCtor { def, args, ty } => {
                let resolved = self.cx.resolve(*ty);
                if let TyKind::Class(cdef, csubs) = self.cx.kind(resolved).clone() {
                    let key = self.class_key(cdef, &csubs);
                    // Phase 30 rev 5 (D2): the size includes the vtable. Computed
                    // from the class's field types at emission time (A34-14, RC-11,
                    // `ty::class_object_size_align` is the single owner; a generic
                    // instance uses its registry layout), so it matches the emitted
                    // `%tn_c{key}` aggregate. The alignment (a `vec`/`mat`/`simd`
                    // field raises it) is the alloc's minimum.
                    let (size, align) = self.class_object_layout(cdef, &csubs);
                    let ptr = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {ptr} = call ptr @tn_alloc_desc(i64 {size}, i64 {align}, ptr @tn_desc_class{key})"
                    );
                    let header = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {header} = getelementptr %tn_c{key}, ptr {ptr}, i32 0, i32 0"
                    );
                    let _ = writeln!(self.body, "  store ptr @tn_vt{key}, ptr {header}");
                    let own = self.class_own_fields(cdef);
                    for (j, (index, _)) in own.iter().enumerate() {
                        let Some(arg) = args.get(j) else {
                            break;
                        };
                        let arg_ty = self.llvm_type(self.operand_ty(arg));
                        let value = self.operand(arg);
                        let gep = self.fresh();
                        let _ = writeln!(
                            self.body,
                            "  {gep} = getelementptr %tn_c{key}, ptr {ptr}, i32 0, i32 {}",
                            index + 1
                        );
                        let _ = writeln!(self.body, "  store {arg_ty} {value}, ptr {gep}");
                    }
                    let _ = def;
                    return ptr;
                }
                let struct_ty = self.llvm_type(*ty);
                let fields = self
                    .tables
                    .struct_fields
                    .get(def)
                    .cloned()
                    .unwrap_or_default();
                let mut current = "undef".to_string();
                // A mask field is N bytes in memory (spec P31.2.12a), so an
                // aggregate holding one is built through a slot, not `insertvalue`.
                let has_mask = args.iter().any(|a| self.mask_lanes(self.operand_ty(a)) > 0);
                let slot = has_mask.then(|| {
                    let slot = self.fresh();
                    let _ = writeln!(self.body, "  {slot} = alloca {struct_ty}");
                    slot
                });
                for (index, arg) in args.iter().enumerate() {
                    let value = self.operand(arg);
                    // Row-major matrix field: transpose the logical value to
                    // physical storage before inserting.
                    let (ins_ty, ins_value) = match fields.get(index).and_then(|(_, _, ft)| {
                        ty::physical_matrix_dims(self.cx, self.tables, *def, *ft)
                            .map(|dims| (dims, *ft))
                    }) {
                        Some(((pr, pc), ft)) => {
                            let elem = self.matrix_parts(ft).map(|(e, _, _)| e).unwrap_or(TyId(0));
                            let elem_ty = self.llvm_type(elem);
                            let phys = self.transpose_to_physical_llvm(&value, pc, pr, &elem_ty);
                            (self.field_llvm_type(*def, ft), phys)
                        }
                        None => (self.llvm_type(self.operand_ty(arg)), value),
                    };
                    if let Some(slot) = &slot {
                        let gep = self.fresh();
                        let _ = writeln!(
                            self.body,
                            "  {gep} = getelementptr {struct_ty}, ptr {slot}, i32 0, i32 {index}"
                        );
                        let lanes = self.mask_lanes(self.operand_ty(arg));
                        if lanes > 0 {
                            let bytes = self.fresh();
                            let _ = writeln!(
                                self.body,
                                "  {bytes} = zext <{lanes} x i1> {ins_value} to <{lanes} x i8>"
                            );
                            let _ = writeln!(
                                self.body,
                                "  store <{lanes} x i8> {bytes}, ptr {gep}, align 1"
                            );
                        } else {
                            let _ = writeln!(self.body, "  store {ins_ty} {ins_value}, ptr {gep}");
                        }
                        continue;
                    }
                    let temp = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {temp} = insertvalue {struct_ty} {current}, {ins_ty} {ins_value}, {index}"
                    );
                    current = temp;
                }
                if let Some(slot) = slot {
                    let out = self.fresh();
                    let _ = writeln!(self.body, "  {out} = load {struct_ty}, ptr {slot}");
                    return out;
                }
                current
            }
        }
    }

    /// Builds a user-defined enum value (G07 core): the tag and each
    /// payload field are stored into a scratch alloca carrying the
    /// canonical alignment (so every field store is naturally aligned),
    /// then the whole value is loaded.
    pub(crate) fn enum_ctor(
        &mut self,
        variant: resolve::DefId,
        args: &[Operand],
        ty: TyId,
    ) -> String {
        let enum_ty = self.llvm_type(ty);
        let (def, substs) = match self.enum_parts(ty) {
            Some(parts) => parts,
            None => {
                self.error("E9003", "unmapped MIR construct reached the LLVM backend");
                return "0".to_string();
            }
        };
        let disc = ty::enum_discriminant(self.defs, self.tables, variant);
        // A `@repr` enum is a scalar: its value is the discriminant
        // (Phase 46/§3.2). Fieldless, so `args` is always empty.
        if ty::enum_repr(self.tables, def).is_some() {
            return disc.to_string();
        }
        let layout = ty::enum_layout(self.tables, self.cx, def, &substs);
        let slot = self.fresh();
        let _ = writeln!(
            self.body,
            "  {slot} = alloca {enum_ty}, align {}",
            layout.align
        );
        let tag_ptr = self.fresh();
        let _ = writeln!(
            self.body,
            "  {tag_ptr} = getelementptr {enum_ty}, ptr {slot}, i32 0, i32 0"
        );
        let _ = writeln!(self.body, "  store i32 {disc}, ptr {tag_ptr}");
        for (index, arg) in args.iter().enumerate() {
            let field_ty = self.llvm_type(self.operand_ty(arg));
            let value = self.operand(arg);
            let off = layout.payload_base
                + layout
                    .variants
                    .get(disc as usize)
                    .and_then(|v| v.field_offsets.get(index).copied())
                    .unwrap_or(0);
            let ptr = self.fresh();
            let _ = writeln!(
                self.body,
                "  {ptr} = getelementptr i8, ptr {slot}, i64 {off}"
            );
            // Opaque pointers need no cast to the field type before a store;
            // `bitcast ptr … to ptr*` is invalid for pointer-typed fields
            // (class/interface) and redundant otherwise.
            // A mask payload is N bytes in memory (spec P31.2.12a).
            let lanes = self.mask_lanes(self.operand_ty(arg));
            if lanes > 0 {
                let bytes = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {bytes} = zext <{lanes} x i1> {value} to <{lanes} x i8>"
                );
                let _ = writeln!(
                    self.body,
                    "  store <{lanes} x i8> {bytes}, ptr {ptr}, align 1"
                );
            } else {
                let _ = writeln!(self.body, "  store {field_ty} {value}, ptr {ptr}");
            }
        }
        let out = self.fresh();
        let _ = writeln!(self.body, "  {out} = load {enum_ty}, ptr {slot}");
        out
    }

    /// Reads payload field `index` of `variant` from an enum value (G07
    /// core): spill to a canonically-aligned scratch alloca, then load
    /// the field at its canonical offset. `ty` is the field type.
    pub(crate) fn enum_payload(
        &mut self,
        value: &Operand,
        variant: resolve::DefId,
        index: u32,
        ty: TyId,
    ) -> String {
        let base_ty = self.operand_ty(value);
        let enum_ty = self.llvm_type(base_ty);
        let operand = self.operand(value);
        let field_ty = self.llvm_type(ty);
        let (def, substs) = match self.enum_parts(base_ty) {
            Some(parts) => parts,
            None => {
                self.error("E9003", "unmapped MIR construct reached the LLVM backend");
                return "0".to_string();
            }
        };
        let layout = ty::enum_layout(self.tables, self.cx, def, &substs);
        let off = self.enum_field_offset(def, &substs, variant, index);
        let slot = self.fresh();
        let _ = writeln!(
            self.body,
            "  {slot} = alloca {enum_ty}, align {}",
            layout.align
        );
        let _ = writeln!(self.body, "  store {enum_ty} {operand}, ptr {slot}");
        let ptr = self.fresh();
        let _ = writeln!(
            self.body,
            "  {ptr} = getelementptr i8, ptr {slot}, i64 {off}"
        );
        // Opaque pointers need no cast to the field type before a load (see
        // `enum_ctor`); `bitcast ptr … to ptr*` is invalid for pointer-typed
        // fields.
        // A mask payload is N bytes in memory (spec P31.2.12a): load the lanes,
        // then narrow them to `<N x i1>`.
        let lanes = self.mask_lanes(ty);
        if lanes > 0 {
            let bytes = self.fresh();
            let _ = writeln!(
                self.body,
                "  {bytes} = load <{lanes} x i8>, ptr {ptr}, align 1"
            );
            let out = self.fresh();
            let _ = writeln!(
                self.body,
                "  {out} = trunc <{lanes} x i8> {bytes} to <{lanes} x i1>"
            );
            return out;
        }
        let out = self.fresh();
        let _ = writeln!(self.body, "  {out} = load {field_ty}, ptr {ptr}");
        out
    }

    /// Allocates a closure environment on the heap and builds `{fn, env}`.
    pub(crate) fn closure_ctor(&mut self, id: u32, captures: &[Operand]) -> String {
        let gep = self.fresh();
        let _ = writeln!(
            self.body,
            "  {gep} = getelementptr %tn_env{id}, ptr null, i32 1"
        );
        let size = self.fresh();
        let _ = writeln!(self.body, "  {size} = ptrtoint ptr {gep} to i64");
        let env = self.fresh();
        let _ = writeln!(
            self.body,
            "  {env} = call ptr @tn_alloc_desc(i64 {size}, i64 8, ptr @tn_desc_env{id})"
        );
        self.init_closure(id, captures, env)
    }

    fn init_closure(&mut self, id: u32, captures: &[Operand], env: String) -> String {
        for (index, capture) in captures.iter().enumerate() {
            let cty = self.llvm_type(self.operand_ty(capture));
            let value = self.operand(capture);
            let slot = self.fresh();
            let _ = writeln!(
                self.body,
                "  {slot} = getelementptr %tn_env{id}, ptr {env}, i32 0, i32 {index}"
            );
            let _ = writeln!(self.body, "  store {cty} {value}, ptr {slot}");
        }
        let first = self.fresh();
        let _ = writeln!(
            self.body,
            "  {first} = insertvalue %tn_closure undef, ptr @tn_c{id}, 0"
        );
        let second = self.fresh();
        let _ = writeln!(
            self.body,
            "  {second} = insertvalue %tn_closure {first}, ptr {env}, 1"
        );
        second
    }

    /// The address capture `index` holds (Phase 47 increment I): a by-reference env field
    /// is the enclosing frame local's address as an `i64`, so it is cast back to `ptr` -
    /// the place a compiler-known operation on a captured receiver acts on. The receiving
    /// local is `indirect`, so the result is an address rather than a load from one.
    pub(crate) fn env_addr(&mut self, index: u32, _ty: TyId) -> String {
        let id = self.current_closure.unwrap_or(0);
        let env = self
            .current_env
            .clone()
            .unwrap_or_else(|| "null".to_string());
        let slot = self.fresh();
        let _ = writeln!(
            self.body,
            "  {slot} = getelementptr %tn_env{id}, ptr {env}, i32 0, i32 {index}"
        );
        let addr = self.fresh();
        let _ = writeln!(self.body, "  {addr} = load i64, ptr {slot}");
        let ptr = self.fresh();
        let _ = writeln!(self.body, "  {ptr} = inttoptr i64 {addr} to ptr");
        ptr
    }

    pub(crate) fn env_load(&mut self, index: u32, by_ref: bool, ty: TyId) -> String {
        let id = self.current_closure.unwrap_or(0);
        let env = self
            .current_env
            .clone()
            .unwrap_or_else(|| "null".to_string());
        let slot = self.fresh();
        let _ = writeln!(
            self.body,
            "  {slot} = getelementptr %tn_env{id}, ptr {env}, i32 0, i32 {index}"
        );
        if by_ref {
            // The env field is the raw `i64` address of the frame local.
            let addr = self.fresh();
            let _ = writeln!(self.body, "  {addr} = load i64, ptr {slot}");
            let ptr = self.fresh();
            let _ = writeln!(self.body, "  {ptr} = inttoptr i64 {addr} to ptr");
            let cty = self.llvm_type(ty);
            let value = self.fresh();
            let _ = writeln!(self.body, "  {value} = load {cty}, ptr {ptr}");
            value
        } else {
            let cty = self.llvm_type(
                self.capture_tys
                    .get(index as usize)
                    .copied()
                    .unwrap_or(TyId(0)),
            );
            let value = self.fresh();
            let _ = writeln!(self.body, "  {value} = load {cty}, ptr {slot}");
            value
        }
    }

    /// Phase 53 section 2.19: a stack slot for the wire form of `ty` (a cell passed
    /// to or returned from a public function pointer).
    fn public_wire_slot(&mut self, ty: TyId) -> String {
        let (size, align) = self.wire_layout(ty);
        let slot = self.fresh();
        let _ = writeln!(
            self.body,
            "  {slot} = alloca [{} x i8], align {}",
            size.max(1),
            align.max(1)
        );
        slot
    }

    /// Gives back the pins taken for the interface arguments of a public pointer call.
    fn unpin_public_args(&mut self, slots: &[String]) {
        for slot in slots {
            let ctx = self.fresh();
            let _ = writeln!(self.body, "  {ctx} = load ptr, ptr {slot}");
            let _ = writeln!(self.body, "  call void @tn_gc_unpin(ptr {ctx})");
        }
    }

    /// A base for the fresh names of one spliced wire sequence; distinct for every
    /// splice in the function, so no two sequences share a name.
    fn next_wire_base(&mut self) -> u32 {
        self.temp += 1;
        (self.temp + 1) << 12
    }

    /// Appends a wire sequence built by the thunk helpers to the current block. Its
    /// validation failures branch to a trap block placed right after it.
    fn splice_wire(&mut self, t: Thunk) {
        let trap = self.fresh_label("wtrap");
        let cont = self.fresh_label("wcont");
        let text = t.text.strip_prefix("call:\n").unwrap_or(&t.text);
        self.body
            .push_str(&text.replace("%rtrap", &format!("%{trap}")));
        if t.trap {
            let _ = writeln!(
                self.body,
                "  br label %{cont}\n{trap}:\n  call void @tn_arith_trap(i32 3)\n  unreachable\n{cont}:"
            );
        }
    }

    /// Emits an indirect call through a function *value*: either the internal
    /// closure (`%tn_closure` fat pointer, called with the environment) or a
    /// direct `extern(ABI)` function pointer (`Phase 49 §2.6`, called with no
    /// environment argument).
    pub(crate) fn call_function_value(&mut self, callee: &Operand, args: &[Operand]) -> String {
        let ty = self.cx.resolve(self.operand_ty(callee));
        let (ret_ty, params, access, abi) = match self.cx.kind(ty).clone() {
            TyKind::Func(sig) => (sig.ret, sig.params, sig.param_access, sig.abi),
            _ => (TyId(0), Vec::new(), Vec::new(), ty::FunctionAbi::Internal),
        };
        // Phase 53 section 2.19: a call through a public function pointer projects
        // the arguments to the wire form (a `bool` is one byte) and validates the
        // result like any inbound value: a `bool` byte other than 0/1 or an enum
        // value that is not a declared discriminant terminates (section 2.15).
        if abi == ty::FunctionAbi::Public {
            let value = self.operand(callee);
            let is_cell = |g: &Self, ty: TyId| {
                matches!(
                    g.cx.kind(g.cx.resolve(ty)),
                    TyKind::Optional(_) | TyKind::Result(_, _) | TyKind::Struct(_, _)
                )
            };
            let mut call_args: Vec<String> = Vec::new();
            // Interface arguments are pinned for the call and unpinned after it.
            let mut unpin_slots: Vec<String> = Vec::new();
            // A cell result is written through a leading out-pointer (section 2.15).
            let ret_cell = if is_cell(self, ret_ty) {
                let slot = self.public_wire_slot(ret_ty);
                call_args.push(format!("ptr {slot}"));
                Some(slot)
            } else {
                None
            };
            for (param, arg) in params.iter().zip(args.iter()) {
                let v = self.operand(arg);
                let kind = self.cx.kind(self.cx.resolve(*param)).clone();
                if matches!(kind, TyKind::Bool) {
                    let wide = self.fresh();
                    let _ = writeln!(self.body, "  {wide} = zext i1 {v} to i8");
                    call_args.push(format!("i8 {wide}"));
                } else if matches!(kind, TyKind::Interface(_, _)) {
                    // Rev 32: the pair `{ context*, vtable* }` is built in a slot (the
                    // context is pinned) and passed by pointer; the pin is given back
                    // after the call because the borrow ends with it.
                    let slot = self.public_wire_slot(*param);
                    let mut t = Thunk::at(self.next_wire_base());
                    self.wire_encode(&mut t, *param, &v, &slot);
                    self.splice_wire(t);
                    call_args.push(format!("ptr {slot}"));
                    unpin_slots.push(slot);
                } else if is_cell(self, *param) {
                    // A cell is passed as a pointer to its wire layout.
                    let slot = self.public_wire_slot(*param);
                    let mut t = Thunk::at(self.next_wire_base());
                    self.wire_encode(&mut t, *param, &v, &slot);
                    self.splice_wire(t);
                    call_args.push(format!("ptr {slot}"));
                } else if matches!(kind, TyKind::Slice(_)) {
                    // A slice is two wire arguments: the pointer and the length.
                    let p = self.fresh();
                    let l = self.fresh();
                    let _ = writeln!(self.body, "  {p} = extractvalue {{ ptr, i64 }} {v}, 0");
                    let _ = writeln!(self.body, "  {l} = extractvalue {{ ptr, i64 }} {v}, 1");
                    call_args.push(format!("ptr {p}"));
                    call_args.push(format!("i64 {l}"));
                } else {
                    call_args.push(format!("{} {v}", self.llvm_type(*param)));
                }
            }
            let ret_kind = self.cx.kind(self.cx.resolve(ret_ty)).clone();
            let ret = self.llvm_type(ret_ty);
            if let Some(slot) = ret_cell {
                let _ = self.emit_indirect_call(value, "void".to_string(), &call_args);
                self.unpin_public_args(&unpin_slots);
                let mut t = Thunk::at(self.next_wire_base());
                let decoded = self.wire_decode(&mut t, ret_ty, &slot);
                self.splice_wire(t);
                return decoded;
            }
            let wire_ret = if matches!(ret_kind, TyKind::Bool) {
                "i8".to_string()
            } else {
                ret.clone()
            };
            let result = self.emit_indirect_call(value, wire_ret, &call_args);
            self.unpin_public_args(&unpin_slots);
            let check = match &ret_kind {
                TyKind::Bool => Some(format!(
                    "  {result}.bad = icmp ugt i8 {result}, 1
"
                )),
                TyKind::Enum(e, _) => {
                    let name = format!("pbad{}", self.temp);
                    self.temp += 1;
                    Some(format!(
                        "{}  {result}.bad = or i1 %{name}, false
",
                        self.public_enum_bad(*e, &ret, &result, &name)
                    ))
                }
                _ => None,
            };
            if let Some(text) = check {
                let trap = self.fresh_label("ptrap");
                let ok = self.fresh_label("pok");
                self.body.push_str(&text);
                let _ = writeln!(
                    self.body,
                    "  br i1 {result}.bad, label %{trap}, label %{ok}
{trap}:
  call void @tn_arith_trap(i32 3)
  unreachable
{ok}:"
                );
            }
            if matches!(ret_kind, TyKind::Bool) {
                let narrow = self.fresh();
                let _ = writeln!(self.body, "  {narrow} = icmp ne i8 {result}, 0");
                return narrow;
            }
            return result;
        }
        // Phase 49 §2.6: an `extern(ABI)` function pointer is called directly
        // through the pointer, with no hidden environment argument.
        if abi != ty::FunctionAbi::Internal {
            let value = self.operand(callee);
            let ret = self.llvm_type(ret_ty);
            let mut call_args: Vec<String> = Vec::new();
            for (index, (param, arg)) in params.iter().zip(args.iter()).enumerate() {
                if self.param_access_is_by_ref(&access, index, *param) {
                    let pointer = self.addr_of(arg);
                    call_args.push(format!("ptr {pointer}"));
                } else {
                    let v = self.operand(arg);
                    call_args.push(format!("{} {v}", self.llvm_type(*param)));
                }
            }
            return self.emit_indirect_call(value, ret, &call_args);
        }
        let closure = self.operand(callee);
        let fnptr = self.fresh();
        let _ = writeln!(
            self.body,
            "  {fnptr} = extractvalue %tn_closure {closure}, 0"
        );
        let env = self.fresh();
        let _ = writeln!(self.body, "  {env} = extractvalue %tn_closure {closure}, 1");
        let ret = self.llvm_type(ret_ty);
        let mut call_args: Vec<String> = vec![format!("ptr {env}")];
        for (index, (param, arg)) in params.iter().zip(args.iter()).enumerate() {
            if self.param_access_is_by_ref(&access, index, *param) {
                let pointer = self.addr_of(arg);
                call_args.push(format!("ptr {pointer}"));
            } else {
                let value = self.operand(arg);
                call_args.push(format!("{} {value}", self.llvm_type(*param)));
            }
        }
        self.emit_indirect_call(fnptr, ret, &call_args)
    }

    /// Emits an indirect call through `callee` and returns the result register
    /// (`"0"` for a `void` result).
    fn emit_indirect_call(&mut self, callee: String, ret: String, args: &[String]) -> String {
        if ret == "void" {
            let _ = writeln!(self.body, "  call void {callee}({})", args.join(", "));
            "0".to_string()
        } else {
            let result = self.fresh();
            let _ = writeln!(
                self.body,
                "  {result} = call {ret} {callee}({})",
                args.join(", ")
            );
            result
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

    /// A fresh label name (no `%`; callers write `%{name}` when referencing it).
    fn fresh_label(&mut self, tag: &str) -> String {
        let n = self.temp;
        self.temp += 1;
        format!("{tag}{n}")
    }

    /// Emit a checked integer `+`/`-`/`*` via `llvm.{s,u}{add,sub,mul}.with.overflow`
    /// and branch to `tn_arith_trap` on overflow (Phase 03 rev 17, D3/RC-10). The
    /// result SSA name is returned; the caller's following instructions land in
    /// the merge block, which the pre-branch block dominates.
    fn checked_int_arith(
        &mut self,
        op: ast::BinOp,
        left: &str,
        right: &str,
        llvm_ty: &str,
        bits: u32,
        signed: bool,
    ) -> String {
        let opname = match op {
            ast::BinOp::Add => "add",
            ast::BinOp::Sub => "sub",
            ast::BinOp::Mul => "mul",
            _ => unreachable!("checked_int_arith called for a non-arithmetic operator"),
        };
        let s = if signed { "s" } else { "u" };
        let intr = format!("llvm.{s}{opname}.with.overflow.i{bits}");
        let pair = format!("{{ {llvm_ty}, i1 }}");
        self.intrinsic_decls
            .insert(format!("declare {pair} @{intr}({llvm_ty}, {llvm_ty})"));
        let ov = self.fresh();
        let _ = writeln!(
            self.body,
            "  {ov} = call {pair} @{intr}({llvm_ty} {left}, {llvm_ty} {right})"
        );
        let res = self.fresh();
        let _ = writeln!(self.body, "  {res} = extractvalue {pair} {ov}, 0");
        let flag = self.fresh();
        let _ = writeln!(self.body, "  {flag} = extractvalue {pair} {ov}, 1");
        let trap = self.fresh_label("ovt");
        let ok = self.fresh_label("ovo");
        let _ = writeln!(self.body, "  br i1 {flag}, label %{trap}, label %{ok}");
        let _ = writeln!(self.body, "{trap}:");
        let _ = writeln!(self.body, "  call void @tn_arith_trap(i32 0)");
        let _ = writeln!(self.body, "  unreachable");
        let _ = writeln!(self.body, "{ok}:");
        res
    }

    /// The traps of a component-wise integer `/`, `%`, `<<` or `>>` (A30-11). Each guard
    /// compares every lane at once and traps when any lane fails, with the scalar kinds:
    /// 1 division by zero, 0 `MIN / -1`, 2 shift count >= width.
    #[allow(clippy::too_many_arguments)]
    fn guard_vector_int_op(
        &mut self,
        op: ast::BinOp,
        left: &str,
        right: &str,
        vec_ty: &str,
        elem_ty: &str,
        lanes: i64,
        bits: u32,
        signed: bool,
    ) {
        let splat = |value: i64| -> String {
            let one = format!("{elem_ty} {value}");
            format!("<{}>", vec![one; lanes.max(1) as usize].join(", "))
        };
        match op {
            ast::BinOp::Div | ast::BinOp::Rem => {
                let zero = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {zero} = icmp eq {vec_ty} {right}, zeroinitializer"
                );
                self.trap_if_any(&zero, lanes, 1);
                if signed {
                    let min: i64 = match bits {
                        8 => -128,
                        16 => -32768,
                        32 => -2147483648,
                        _ => i64::MIN,
                    };
                    let is_min = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {is_min} = icmp eq {vec_ty} {left}, {}",
                        splat(min)
                    );
                    let is_neg1 = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {is_neg1} = icmp eq {vec_ty} {right}, {}",
                        splat(-1)
                    );
                    let both = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {both} = and <{lanes} x i1> {is_min}, {is_neg1}"
                    );
                    self.trap_if_any(&both, lanes, 0);
                }
            }
            ast::BinOp::Shl | ast::BinOp::Shr => {
                let wide = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {wide} = icmp uge {vec_ty} {right}, {}",
                    splat(i64::from(bits))
                );
                self.trap_if_any(&wide, lanes, 2);
            }
            _ => {}
        }
    }

    /// Traps with `kind` when any lane of the `<lanes x i1>` value `cond` is set.
    fn trap_if_any(&mut self, cond: &str, lanes: i64, kind: u32) {
        let packed = self.fresh();
        let _ = writeln!(
            self.body,
            "  {packed} = bitcast <{lanes} x i1> {cond} to i{lanes}"
        );
        let any = self.fresh();
        let _ = writeln!(self.body, "  {any} = icmp ne i{lanes} {packed}, 0");
        self.trap_if(&any, kind);
    }

    /// Branch to `tn_arith_trap(kind)` when `cond` is true, otherwise continue in
    /// a fresh merge block (Phase 03 rev 17, D3/RC-10).
    fn trap_if(&mut self, cond: &str, kind: u32) {
        let trap = self.fresh_label("trt");
        let ok = self.fresh_label("tro");
        let _ = writeln!(self.body, "  br i1 {cond}, label %{trap}, label %{ok}");
        let _ = writeln!(self.body, "{trap}:");
        let _ = writeln!(self.body, "  call void @tn_arith_trap(i32 {kind})");
        let _ = writeln!(self.body, "  unreachable");
        let _ = writeln!(self.body, "{ok}:");
    }

    pub(crate) fn binary(&mut self, op: ast::BinOp, a: &Operand, b: &Operand) -> String {
        let a_ty = self.operand_ty(a);
        let llvm_ty = self.llvm_type(a_ty);
        let is_float = matches!(self.cx.kind(self.cx.resolve(a_ty)), TyKind::Float(_));
        // Unsigned integers (and `char`) require `udiv/urem/lshr` and the
        // `u*` comparison predicates instead of the signed forms.
        let is_unsigned = matches!(
            self.cx.kind(self.cx.resolve(a_ty)),
            TyKind::Uint(_) | TyKind::Char
        );
        let left = self.operand(a);
        let right = self.operand(b);
        // Phase 03 rev 17 (D3/RC-10): a runtime `+`/`-`/`*` overflow on a scalar
        // integer **traps** instead of wrapping (unsigned included). The C
        // backend uses `__builtin_*_overflow`; both call the same
        // `tn_arith_trap`, so C and LLVM abort identically at `-O0` and `-O2`.
        if matches!(op, ast::BinOp::Add | ast::BinOp::Sub | ast::BinOp::Mul) {
            if let Some((bits, signed)) = self.int_kind_of(a_ty) {
                return self.checked_int_arith(op, &left, &right, &llvm_ty, bits, signed);
            }
        }
        // Phase 03 rev 17 (D3/RC-10): division by zero, `MIN / -1`, and a shift
        // count >= the width also trap. A float `fdiv`/`frem` never traps.
        if let Some((bits, signed)) = self.int_kind_of(a_ty) {
            match op {
                ast::BinOp::Div | ast::BinOp::Rem => {
                    let zero = self.fresh();
                    let _ = writeln!(self.body, "  {zero} = icmp eq {llvm_ty} {right}, 0");
                    self.trap_if(&zero, 1);
                    if signed {
                        let min: i64 = match bits {
                            8 => -128,
                            16 => -32768,
                            32 => -2147483648,
                            _ => i64::MIN,
                        };
                        let is_min = self.fresh();
                        let _ = writeln!(self.body, "  {is_min} = icmp eq {llvm_ty} {left}, {min}");
                        let is_neg1 = self.fresh();
                        let _ = writeln!(self.body, "  {is_neg1} = icmp eq {llvm_ty} {right}, -1");
                        let both = self.fresh();
                        let _ = writeln!(self.body, "  {both} = and i1 {is_min}, {is_neg1}");
                        self.trap_if(&both, 0);
                    }
                }
                ast::BinOp::Shl | ast::BinOp::Shr => {
                    // An unsigned compare also rejects a negative count (which
                    // reads as a huge value), matching the C `(uint64_t)` cast.
                    let wide = self.fresh();
                    let _ = writeln!(self.body, "  {wide} = icmp uge {llvm_ty} {right}, {bits}");
                    self.trap_if(&wide, 2);
                }
                _ => {}
            }
        }
        let temp = self.fresh();
        let instruction = match op {
            ast::BinOp::Add => {
                if is_float {
                    "fadd"
                } else {
                    "add"
                }
            }
            ast::BinOp::Sub => {
                if is_float {
                    "fsub"
                } else {
                    "sub"
                }
            }
            ast::BinOp::Mul => {
                if is_float {
                    "fmul"
                } else {
                    "mul"
                }
            }
            ast::BinOp::Div => {
                if is_float {
                    "fdiv"
                } else if is_unsigned {
                    "udiv"
                } else {
                    "sdiv"
                }
            }
            ast::BinOp::Rem => {
                if is_float {
                    "frem"
                } else if is_unsigned {
                    "urem"
                } else {
                    "srem"
                }
            }
            ast::BinOp::And => "and",
            ast::BinOp::Or => "or",
            ast::BinOp::BitAnd => "and",
            ast::BinOp::BitOr => "or",
            ast::BinOp::BitXor => "xor",
            ast::BinOp::Shl => "shl",
            ast::BinOp::Shr => {
                if is_unsigned {
                    "lshr"
                } else {
                    "ashr"
                }
            }
            ast::BinOp::Coalesce => {
                self.error(
                    "E9003",
                    "internal: `??` reached LLVM codegen; HIR lowers it to `if let`",
                );
                "add"
            }
            ast::BinOp::Eq
            | ast::BinOp::Ne
            | ast::BinOp::Lt
            | ast::BinOp::Le
            | ast::BinOp::Gt
            | ast::BinOp::Ge => {
                // Phase 30 §2.14 (rev 4): `vec == vec`/`!=` compare all lanes and
                // yield a `bool`; the element-wise compare produces a `<N x i1>`
                // mask, which the all-lanes (`and`) or any-lane (`or`) reduction
                // collapses to `i1`. The ordering operators never reach here for a
                // vector (the checker rejects them).
                // Phase 03 §5.11: string equality compares the bytes (runtime helper).
                if matches!(op, ast::BinOp::Eq | ast::BinOp::Ne)
                    && matches!(self.cx.kind(self.cx.resolve(a_ty)), TyKind::Str)
                {
                    let (ap, al, bp, bl) = (self.fresh(), self.fresh(), self.fresh(), self.fresh());
                    let _ = writeln!(self.body, "  {ap} = extractvalue %tn_string {left}, 0");
                    let _ = writeln!(self.body, "  {al} = extractvalue %tn_string {left}, 1");
                    let _ = writeln!(self.body, "  {bp} = extractvalue %tn_string {right}, 0");
                    let _ = writeln!(self.body, "  {bl} = extractvalue %tn_string {right}, 1");
                    let eq = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {eq} = call i8 @tn_string_eq(ptr {ap}, i64 {al}, ptr {bp}, i64 {bl})"
                    );
                    let pred = if matches!(op, ast::BinOp::Eq) {
                        "ne"
                    } else {
                        "eq"
                    };
                    let temp = self.fresh();
                    let _ = writeln!(self.body, "  {temp} = icmp {pred} i8 {eq}, 0");
                    return temp;
                }
                if matches!(op, ast::BinOp::Eq | ast::BinOp::Ne) {
                    if let TyKind::Vector(e, n) = self.cx.kind(self.cx.resolve(a_ty)).clone() {
                        let is_f = matches!(self.cx.kind(self.cx.resolve(e)), TyKind::Float(_));
                        let eq = matches!(op, ast::BinOp::Eq);
                        let (cmp, pred) = match (is_f, eq) {
                            (true, true) => ("fcmp", "oeq"),
                            (true, false) => ("fcmp", "une"),
                            (false, true) => ("icmp", "eq"),
                            (false, false) => ("icmp", "ne"),
                        };
                        let reduce = if eq { "and" } else { "or" };
                        let mask = self.fresh();
                        let _ = writeln!(
                            self.body,
                            "  {mask} = {cmp} {pred} {llvm_ty} {left}, {right}"
                        );
                        let mask_ty = format!("<{n} x i1>");
                        let name = format!("llvm.vector.reduce.{reduce}.v{n}i1");
                        self.intrinsic_decls
                            .insert(format!("declare i1 @{name}({mask_ty})"));
                        let _ = writeln!(self.body, "  {temp} = call i1 @{name}({mask_ty} {mask})");
                        return temp;
                    }
                }
                let predicate = if is_float {
                    match op {
                        ast::BinOp::Eq => "oeq",
                        // IEEE `!=` is *unordered* or not equal: a NaN is unequal
                        // to everything (including itself), which `one` would make
                        // false. The C backend's `!=` is already `une`, so the two
                        // must agree here or a NaN comparison diverges by backend
                        // (found by the float saturating slice, which tests NaN).
                        ast::BinOp::Ne => "une",
                        ast::BinOp::Lt => "olt",
                        ast::BinOp::Le => "ole",
                        ast::BinOp::Gt => "ogt",
                        ast::BinOp::Ge => "oge",
                        _ => {
                            self.error(
                                "E9003",
                                "internal: non-comparison operator in a comparison",
                            );
                            "oeq"
                        }
                    }
                } else {
                    match op {
                        ast::BinOp::Eq => "eq",
                        ast::BinOp::Ne => "ne",
                        ast::BinOp::Lt if is_unsigned => "ult",
                        ast::BinOp::Le if is_unsigned => "ule",
                        ast::BinOp::Gt if is_unsigned => "ugt",
                        ast::BinOp::Ge if is_unsigned => "uge",
                        ast::BinOp::Lt => "slt",
                        ast::BinOp::Le => "sle",
                        ast::BinOp::Gt => "sgt",
                        ast::BinOp::Ge => "sge",
                        _ => {
                            self.error(
                                "E9003",
                                "internal: non-comparison operator in a comparison",
                            );
                            "eq"
                        }
                    }
                };
                let cmp = if is_float { "fcmp" } else { "icmp" };
                let _ = writeln!(
                    self.body,
                    "  {temp} = {cmp} {predicate} {llvm_ty} {left}, {right}"
                );
                return temp;
            }
        };
        let fast = if is_float && self.current_fast {
            " fast"
        } else {
            ""
        };
        let _ = writeln!(
            self.body,
            "  {temp} = {instruction}{fast} {llvm_ty} {left}, {right}"
        );
        temp
    }

    pub(crate) fn unary(&mut self, op: ast::UnOp, a: &Operand) -> String {
        let ty = self.operand_ty(a);
        let llvm_ty = self.llvm_type(ty);
        let value = self.operand(a);
        let temp = self.fresh();
        // Phase 30 §2.16: a vector operand negates lane-wise — `fneg` for float
        // lanes, `sub` against a **zero vector** for integer lanes (the scalar
        // `0` the scalar path uses is not a vector operand, and emitted invalid
        // IR). The scalar paths keep their constants.
        let (float_lanes, is_vector, elem, lanes) = match self.cx.kind(self.cx.resolve(ty)).clone()
        {
            TyKind::Vector(e, n) | TyKind::Simd(e, n) => (
                matches!(self.cx.kind(self.cx.resolve(e)), TyKind::Float(_)),
                true,
                e,
                n,
            ),
            TyKind::Float(_) => (true, false, ty, 0),
            _ => (false, false, ty, 0),
        };
        match op {
            ast::UnOp::Neg => {
                if float_lanes {
                    let fast = if self.current_fast { " fast" } else { "" };
                    let _ = writeln!(self.body, "  {temp} = fneg{fast} {llvm_ty} {value}");
                } else if is_vector {
                    let _ = writeln!(
                        self.body,
                        "  {temp} = sub {llvm_ty} zeroinitializer, {value}"
                    );
                } else {
                    let _ = writeln!(self.body, "  {temp} = sub {llvm_ty} 0, {value}");
                }
            }
            ast::UnOp::Not => {
                let _ = writeln!(self.body, "  {temp} = xor i1 {value}, true");
            }
            ast::UnOp::BitNot => {
                // Phase 30 §2.17 / Phase 31 §3: `~v` is `xor v, -1` lane-wise; a
                // scalar `-1` is not a vector operand (invalid IR).
                if is_vector {
                    let elem_llvm = self.llvm_type(elem);
                    let ones: Vec<String> = (0..lanes.max(0))
                        .map(|_| format!("{elem_llvm} -1"))
                        .collect();
                    let _ = writeln!(
                        self.body,
                        "  {temp} = xor {llvm_ty} {value}, <{}>",
                        ones.join(", ")
                    );
                } else {
                    let _ = writeln!(self.body, "  {temp} = xor {llvm_ty} {value}, -1");
                }
            }
        }
        temp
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

    /// Column GEP uses the actual LLVM vector stride, including padding.
    fn matrix_column_ptr(&mut self, base: &Operand, index: &Operand, cols: i64) -> String {
        let matrix = self.llvm_type(self.operand_ty(base));
        let idx = self.index_as_i64(index);
        let addr = self.addr_of(base);
        let _ = writeln!(
            self.body,
            "  call void @tn_bounds_check(i64 {idx}, i64 {cols})"
        );
        let ptr = self.fresh();
        let _ = writeln!(
            self.body,
            "  {ptr} = getelementptr {matrix}, ptr {addr}, i64 0, i64 {idx}"
        );
        ptr
    }

    pub(crate) fn index_any(&mut self, base: &Operand, index: &Operand) -> String {
        if let Some((elem, rows, cols)) = self.matrix_parts(self.operand_ty(base)) {
            let ptr = self.matrix_column_ptr(base, index, cols);
            let element = self.llvm_type(elem);
            let result = self.fresh();
            let _ = writeln!(
                self.body,
                "  {result} = load <{rows} x {element}>, ptr {ptr}"
            );
            return result;
        }
        let base_resolved = self.cx.resolve(self.operand_ty(base));
        if matches!(
            self.cx.kind(base_resolved),
            TyKind::Vector(_, _) | TyKind::Simd(_, _)
        ) {
            let vec_ty = self.llvm_type(self.operand_ty(base));
            let loaded = self.operand(base);
            let idx_ty = self.llvm_type(self.operand_ty(index));
            let idx = self.operand(index);
            // Phase 30 §2.11/§2.12 / Phase 31 §2.14: a runtime lane index is
            // bounds-checked against the lane count (a constant one is E0301);
            // `extractelement` with an out-of-range index is poison.
            let lanes = self.vec_shape(self.operand_ty(base)).0;
            let idx64 = self.index_as_i64(index);
            let _ = writeln!(
                self.body,
                "  call void @tn_bounds_check(i64 {idx64}, i64 {lanes})"
            );
            let out = self.fresh();
            let _ = writeln!(
                self.body,
                "  {out} = extractelement {vec_ty} {loaded}, {idx_ty} {idx}"
            );
            return out;
        }
        if self.range_kind(base).is_some() {
            let range_ty = self.llvm_type(self.operand_ty(base));
            let elem_ty = match self.cx.kind(self.cx.resolve(self.operand_ty(base))).clone() {
                TyKind::Range(inner, _) | TyKind::RangeTo(inner, _) | TyKind::RangeFrom(inner) => {
                    self.llvm_type(inner)
                }
                _ => "i64".to_string(),
            };
            let loaded = self.operand(base);
            let start = self.fresh();
            let _ = writeln!(self.body, "  {start} = extractvalue {range_ty} {loaded}, 0");
            let idx_ty = self.llvm_type(self.operand_ty(index));
            let idx = self.operand(index);
            let idx = if idx_ty == elem_ty {
                idx
            } else if idx_ty == "i32" && elem_ty == "i64" {
                let ext = self.fresh();
                let _ = writeln!(self.body, "  {ext} = sext i32 {idx} to i64");
                ext
            } else if idx_ty == "i64" && elem_ty == "i32" {
                let tr = self.fresh();
                let _ = writeln!(self.body, "  {tr} = trunc i64 {idx} to i32");
                tr
            } else {
                idx
            };
            let sum = self.fresh();
            let _ = writeln!(self.body, "  {sum} = add {elem_ty} {start}, {idx}");
            sum
        } else if matches!(self.cx.kind(base_resolved), TyKind::Array(..)) {
            // Phase 54 §2.8 item 1: a fixed-array index has a static bound; a
            // runtime index is checked against `N` (a constant OOB is rejected at
            // check time, E0301).
            self.index_array(base, index)
        } else {
            self.index_slice(base, index)
        }
    }

    /// Loads element `index` from a fixed array value.
    pub(crate) fn index_array(&mut self, base: &Operand, index: &Operand) -> String {
        let array_ty = self.llvm_type(self.operand_ty(base));
        let (elem, elem_mem, n) = match self.cx.kind(self.cx.resolve(self.operand_ty(base))).clone()
        {
            TyKind::Array(elem, n) => {
                let len = self.concrete_array_len(self.operand_ty(base), &n);
                (Some(elem), self.elem_memory_type(elem), len)
            }
            _ => (None, "i8".to_string(), 0),
        };
        let idx_ty = self.llvm_type(self.operand_ty(index));
        let idx = self.operand(index);
        let idx = if idx_ty == "i64" {
            idx
        } else {
            let extended = self.fresh();
            let _ = writeln!(self.body, "  {extended} = sext {idx_ty} {idx} to i64");
            extended
        };
        let ptr = self.addr_of(base);
        if !self.elide_index_bounds {
            let _ = writeln!(
                self.body,
                "  call void @tn_bounds_check(i64 {idx}, i64 {n})"
            );
        }
        let gep = self.fresh();
        let _ = writeln!(
            self.body,
            "  {gep} = getelementptr {array_ty}, ptr {ptr}, i64 0, i64 {idx}"
        );
        let value = self.fresh();
        let _ = writeln!(self.body, "  {value} = load {elem_mem}, ptr {gep}");
        match elem {
            Some(elem) => self.elem_from_memory(&value, elem),
            None => value,
        }
    }

    /// Loads element `index` from a slice value.
    /// The index operand widened to `i64` from its **own** integer width. A slice
    /// index may be any integer type (`i8`..`u64`); extending as a fixed `i32`
    /// produced invalid IR for every width other than `i32`/`i64`. An unsigned
    /// index is zero-extended so that, for example, a `u8` of 200 stays 200.
    fn index_as_i64(&mut self, index: &Operand) -> String {
        let ty = self.operand_ty(index);
        let llvm = self.llvm_type(ty);
        let value = self.operand(index);
        if llvm == "i64" {
            return value;
        }
        let unsigned = matches!(self.cx.kind(self.cx.resolve(ty)), TyKind::Uint(_));
        let extended = self.fresh();
        let op = if unsigned { "zext" } else { "sext" };
        let _ = writeln!(self.body, "  {extended} = {op} {llvm} {value} to i64");
        extended
    }

    /// Widens an already-extracted gather/scatter lane index to `i64` from the
    /// **lane's own** signedness: an unsigned lane (`u8`/`u16`/`u32`) is
    /// zero-extended, so `simd<u8, 4>(200, …)` stays 200 instead of reading as
    /// -56 and tripping the bounds check (A34-08). The same rule as
    /// [`Self::index_as_i64`], on a lane rather than a whole operand.
    fn lane_index_as_i64(&mut self, idx: &str, idx_elem_ty: &str, lane: TyId) -> String {
        if idx_elem_ty == "i64" {
            return idx.to_string();
        }
        let unsigned = matches!(self.cx.kind(self.cx.resolve(lane)), TyKind::Uint(_));
        let extended = self.fresh();
        let op = if unsigned { "zext" } else { "sext" };
        let _ = writeln!(self.body, "  {extended} = {op} {idx_elem_ty} {idx} to i64");
        extended
    }

    pub(crate) fn index_slice(&mut self, base: &Operand, index: &Operand) -> String {
        let slice_ty = self.llvm_type(self.operand_ty(base));
        let elem = match self.cx.kind(self.cx.resolve(self.operand_ty(base))).clone() {
            TyKind::Slice(elem) | TyKind::OwnedSlice(elem) | TyKind::RawColumn(elem) => Some(elem),
            _ => None,
        };
        let elem_ty = elem.map_or_else(|| "i8".to_string(), |e| self.elem_memory_type(e));
        let loaded = self.operand(base);
        let ptr = self.fresh();
        let _ = writeln!(self.body, "  {ptr} = extractvalue {slice_ty} {loaded}, 0");
        let idx = self.index_as_i64(index);
        let len = self.fresh();
        let _ = writeln!(self.body, "  {len} = extractvalue {slice_ty} {loaded}, 1");
        if !self.elide_index_bounds {
            let _ = writeln!(
                self.body,
                "  call void @tn_bounds_check(i64 {idx}, i64 {len})"
            );
        }
        let gep = self.fresh();
        let _ = writeln!(
            self.body,
            "  {gep} = getelementptr {elem_ty}, ptr {ptr}, i64 {idx}"
        );
        let value = self.fresh();
        let _ = writeln!(self.body, "  {value} = load {elem_ty}, ptr {gep}");
        match elem {
            Some(elem) => self.elem_from_memory(&value, elem),
            None => value,
        }
    }

    /// Loads element `index` from a slice value **without** a bounds check
    /// (`slice.get_unchecked(i)`, trusted-only).
    pub(crate) fn index_slice_unchecked(&mut self, base: &Operand, index: &Operand) -> String {
        let slice_ty = self.llvm_type(self.operand_ty(base));
        let elem = match self.cx.kind(self.cx.resolve(self.operand_ty(base))).clone() {
            TyKind::Slice(elem) | TyKind::OwnedSlice(elem) | TyKind::RawColumn(elem) => Some(elem),
            _ => None,
        };
        let elem_ty = elem.map_or_else(|| "i8".to_string(), |e| self.elem_memory_type(e));
        let loaded = self.operand(base);
        let ptr = self.fresh();
        let _ = writeln!(self.body, "  {ptr} = extractvalue {slice_ty} {loaded}, 0");
        let idx = self.index_as_i64(index);
        let gep = self.fresh();
        let _ = writeln!(
            self.body,
            "  {gep} = getelementptr {elem_ty}, ptr {ptr}, i64 {idx}"
        );
        let value = self.fresh();
        let _ = writeln!(self.body, "  {value} = load {elem_ty}, ptr {gep}");
        match elem {
            Some(elem) => self.elem_from_memory(&value, elem),
            None => value,
        }
    }

    /// Narrows an `[N x i8]` mask storage value (spec P31.2.12a) to the `<N x i1>`
    /// SSA lanes: spill it to a byte slot, reload the lanes, and truncate.
    pub(crate) fn mask_from_storage(&mut self, storage: &str, lanes: i64) -> String {
        let slot = self.fresh();
        let _ = writeln!(self.body, "  {slot} = alloca [{lanes} x i8], align 1");
        let _ = writeln!(
            self.body,
            "  store [{lanes} x i8] {storage}, ptr {slot}, align 1"
        );
        let bytes = self.fresh();
        let _ = writeln!(
            self.body,
            "  {bytes} = load <{lanes} x i8>, ptr {slot}, align 1"
        );
        let out = self.fresh();
        let _ = writeln!(
            self.body,
            "  {out} = trunc <{lanes} x i8> {bytes} to <{lanes} x i1>"
        );
        out
    }

    /// Widens the `<N x i1>` lanes of a mask element to its `[N x i8]` memory form
    /// (spec P31.2.12a) before the element is stored in an array or slice. Other
    /// element types pass through unchanged.
    pub(crate) fn elem_to_memory(&mut self, value: &str, elem: TyId) -> String {
        let lanes = self.mask_lanes(elem);
        if lanes == 0 {
            return value.to_string();
        }
        let bytes = self.fresh();
        let _ = writeln!(
            self.body,
            "  {bytes} = zext <{lanes} x i1> {value} to <{lanes} x i8>"
        );
        let slot = self.fresh();
        let _ = writeln!(self.body, "  {slot} = alloca [{lanes} x i8], align 1");
        let _ = writeln!(
            self.body,
            "  store <{lanes} x i8> {bytes}, ptr {slot}, align 1"
        );
        let out = self.fresh();
        let _ = writeln!(
            self.body,
            "  {out} = load [{lanes} x i8], ptr {slot}, align 1"
        );
        out
    }

    /// Converts an element loaded from memory (its [`Self::elem_memory_type`]) to the
    /// element's SSA value; the inverse of [`Self::elem_to_memory`].
    pub(crate) fn elem_from_memory(&mut self, loaded: &str, elem: TyId) -> String {
        let lanes = self.mask_lanes(elem);
        if lanes == 0 {
            return loaded.to_string();
        }
        self.mask_from_storage(loaded, lanes)
    }

    pub(crate) fn field(&mut self, op: &Operand, field: resolve::DefId, ty: TyId) -> String {
        let Some(local) = self.copy_local(op) else {
            self.error(
                "E9003",
                "field access on a non-addressable value is unsupported",
            );
            return "0".to_string();
        };
        // Class handle: the local holds a pointer; dereference it first.
        let base_ty = self.operand_ty(op);
        let resolved = self.cx.resolve(base_ty);
        if let TyKind::Class(cdef, csubs) = self.cx.kind(resolved).clone() {
            if let Some(index) = self.class_field_index(cdef, field) {
                let key = self.class_key(cdef, &csubs);
                let pointer = self.fresh();
                let addr = self.addr_of(op);
                let _ = writeln!(self.body, "  {pointer} = load ptr, ptr {addr}, align 1");
                let gep = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {gep} = getelementptr %tn_c{key}, ptr {pointer}, i32 0, i32 {}",
                    index + 1
                );
                let field_ty = self.llvm_type(ty);
                let value = self.fresh();
                let _ = writeln!(self.body, "  {value} = load {field_ty}, ptr {gep}");
                return value;
            }
        }
        let index = self.defs.get(field).index.unwrap_or(0);
        let struct_ty = self.llvm_type(self.operand_ty(op));
        let struct_def = match self.cx.kind(resolved).clone() {
            TyKind::Struct(def, _) => Some(def),
            _ => None,
        };
        let field_ty = match struct_def {
            Some(def) => self.field_llvm_type(def, ty),
            None => self.llvm_type(ty),
        };
        let base_ptr = if self.indirect.contains(&local) {
            let pointer = self.fresh();
            let _ = writeln!(self.body, "  {pointer} = load ptr, ptr %l{local}");
            pointer
        } else {
            format!("%l{local}")
        };
        let gep = self.fresh();
        let inbounds = if self.indirect.contains(&local) {
            ""
        } else {
            " inbounds"
        };
        let _ = writeln!(
            self.body,
            "  {gep} = getelementptr{inbounds} {struct_ty}, ptr {base_ptr}, i32 0, i32 {index}"
        );
        // Packed field offsets are not naturally aligned; claim only 1
        // (phase-08 §5.3).
        let field_align = if self.indirect.contains(&local)
            || struct_def.is_some_and(|d| self.tables.struct_packed.contains(&d))
        {
            ", align 1"
        } else {
            ""
        };
        // A mask field is N bytes in memory (spec P31.2.12a): load the lanes and
        // narrow them to the `<N x i1>` SSA value.
        let lanes = self.mask_lanes(ty);
        if lanes > 0 {
            let bytes = self.fresh();
            let _ = writeln!(
                self.body,
                "  {bytes} = load <{lanes} x i8>, ptr {gep}, align 1"
            );
            let value = self.fresh();
            let _ = writeln!(
                self.body,
                "  {value} = trunc <{lanes} x i8> {bytes} to <{lanes} x i1>"
            );
            return value;
        }
        let value = self.fresh();
        let _ = writeln!(
            self.body,
            "  {value} = load {field_ty}, ptr {gep}{field_align}"
        );
        // Row-major matrix field: transpose the physical storage to logical.
        if let Some(def) = struct_def {
            if let Some((pr, pc)) = ty::physical_matrix_dims(self.cx, self.tables, def, ty) {
                if let Some((elem, _, _)) = self.matrix_parts(ty) {
                    let elem_ty = self.llvm_type(elem);
                    return self.transpose_to_logical_llvm(&value, pc, pr, &elem_ty);
                }
            }
        }
        value
    }

    /// Reads field `field` from `base` by value and neutralizes (zeroes) the
    /// source slot so the aggregate's drop glue cannot double-drop it
    /// (Phase 28 I2). Class/matrix fields are out of scope and are not
    /// neutralized (lowering rejects them).
    pub(crate) fn move_field(&mut self, base: &Operand, field: resolve::DefId, ty: TyId) -> String {
        let value = self.field(base, field, ty);
        if let Some((slot, field_ty)) = self.move_field_slot(base, field, ty) {
            let _ = writeln!(self.body, "  store {field_ty} zeroinitializer, ptr {slot}");
        }
        value
    }

    /// Reads element `index` out of a fixed array and zeroes the source element
    /// (Phase 54 §2.7 item 2 element partial move), mirroring
    /// [`Self::move_field`]. `index` is a compile-time constant, so no bounds
    /// check is emitted (a constant OOB is rejected at check time).
    pub(crate) fn move_index(&mut self, base: &Operand, index: u64, _ty: TyId) -> String {
        let array_ty = self.llvm_type(self.operand_ty(base));
        let elem = match self.cx.kind(self.cx.resolve(self.operand_ty(base))).clone() {
            TyKind::Array(elem, _) => Some(elem),
            _ => None,
        };
        let elem_mem = elem.map_or_else(|| "i8".to_string(), |e| self.elem_memory_type(e));
        let ptr = self.addr_of(base);
        let gep = self.fresh();
        let _ = writeln!(
            self.body,
            "  {gep} = getelementptr {array_ty}, ptr {ptr}, i64 0, i64 {index}"
        );
        let value = self.fresh();
        let _ = writeln!(self.body, "  {value} = load {elem_mem}, ptr {gep}");
        let _ = writeln!(self.body, "  store {elem_mem} zeroinitializer, ptr {gep}");
        match elem {
            Some(elem) => self.elem_from_memory(&value, elem),
            None => value,
        }
    }

    /// Zeroes the source payload field of a pattern-level move (Phase 28 I7),
    /// mirroring [`Self::move_field`] at payload granularity. A non-local base
    /// emits nothing (lowering rejects the form with E2509).
    fn zero_payload_slot(&mut self, base: &Operand, variant: VariantRef, index: u32, ty: TyId) {
        if let Some(slot) = self.payload_slot(base, variant, index) {
            let field_ty = self.llvm_type(ty);
            let _ = writeln!(self.body, "  store {field_ty} zeroinitializer, ptr {slot}");
        }
    }

    fn payload_slot(&mut self, base: &Operand, variant: VariantRef, index: u32) -> Option<String> {
        let local = self.copy_local(base)?;
        let base_ty = self.operand_ty(base);
        let base_llvm = self.llvm_type(base_ty);
        let base_ptr = if self.indirect.contains(&local) {
            let pointer = self.fresh();
            let _ = writeln!(self.body, "  {pointer} = load ptr, ptr %l{local}");
            pointer
        } else {
            format!("%l{local}")
        };
        let slot = match variant {
            VariantRef::OptionalSome | VariantRef::ResultOk => {
                let gep = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {gep} = getelementptr {base_llvm}, ptr {base_ptr}, i32 0, i32 1"
                );
                gep
            }
            VariantRef::ResultErr => {
                let gep = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {gep} = getelementptr {base_llvm}, ptr {base_ptr}, i32 0, i32 2"
                );
                gep
            }
            VariantRef::User(v) => {
                let (def, substs) = self.enum_parts(base_ty)?;
                let off = self.enum_field_offset(def, &substs, v, index);
                let gep = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {gep} = getelementptr i8, ptr {base_ptr}, i64 {off}"
                );
                gep
            }
        };
        Some(slot)
    }

    /// The address and LLVM type of a single struct field slot for
    /// neutralization. `None` for class handles, matrices, and non-local bases.
    fn move_field_slot(
        &mut self,
        base: &Operand,
        field: resolve::DefId,
        ty: TyId,
    ) -> Option<(String, String)> {
        let local = self.copy_local(base)?;
        let resolved = self.cx.resolve(self.operand_ty(base));
        if matches!(self.cx.kind(resolved), TyKind::Class(..)) {
            return None;
        }
        let TyKind::Struct(struct_def, _) = self.cx.kind(resolved).clone() else {
            return None;
        };
        if ty::physical_matrix_dims(self.cx, self.tables, struct_def, ty).is_some() {
            return None;
        }
        let index = self.defs.get(field).index.unwrap_or(0);
        let struct_ty = self.llvm_type(self.operand_ty(base));
        let field_ty = self.field_llvm_type(struct_def, ty);
        let base_ptr = if self.indirect.contains(&local) {
            let pointer = self.fresh();
            let _ = writeln!(self.body, "  {pointer} = load ptr, ptr %l{local}");
            pointer
        } else {
            format!("%l{local}")
        };
        let inbounds = if self.indirect.contains(&local) {
            ""
        } else {
            " inbounds"
        };
        let gep = self.fresh();
        let _ = writeln!(
            self.body,
            "  {gep} = getelementptr{inbounds} {struct_ty}, ptr {base_ptr}, i32 0, i32 {index}"
        );
        let align = if self.tables.struct_packed.contains(&struct_def) {
            ", align 1"
        } else {
            ""
        };
        Some((format!("{gep}{align}"), field_ty))
    }

    pub(crate) fn copy_local(&self, op: &Operand) -> Option<LocalId> {
        match op {
            Operand::Copy(local) | Operand::Move(local) => Some(*local),
            Operand::Const(_, _) => None,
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

    pub(crate) fn emit_print(&mut self, op: &Operand) {
        let ty = self.operand_ty(op);
        let resolved = self.cx.resolve(ty);
        match self.cx.kind(resolved).clone() {
            TyKind::Str => {
                let value = self.operand(op);
                let ptr = self.fresh();
                let len = self.fresh();
                let _ = writeln!(self.body, "  {ptr} = extractvalue %tn_string {value}, 0");
                let _ = writeln!(self.body, "  {len} = extractvalue %tn_string {value}, 1");
                let _ = writeln!(self.body, "  call void @tn_print_str(ptr {ptr}, i64 {len})");
            }
            // A54-10: `isize`/`usize` print through the 64-bit printers; on a
            // 32-bit target their LLVM type is `i32`, so the widening is real.
            // A widening to the same type is invalid IR, so it is emitted only
            // when the two widths differ.
            TyKind::Int(IntTy::I64 | IntTy::Isize) if self.llvm_type(resolved) == "i64" => {
                let value = self.operand(op);
                let _ = writeln!(self.body, "  call void @tn_print_i64(i64 {value})");
            }
            TyKind::Int(IntTy::Isize) => {
                let value = self.operand(op);
                let wide = self.fresh();
                let llvm_ty = self.llvm_type(resolved);
                let _ = writeln!(self.body, "  {wide} = sext {llvm_ty} {value} to i64");
                let _ = writeln!(self.body, "  call void @tn_print_i64(i64 {wide})");
            }
            // Unsigned integers print unsigned decimal through the 64-bit
            // printer; narrower widths zero-extend so no value is narrowed or
            // sign-read (phase-08 §5.12).
            TyKind::Uint(UintTy::U64 | UintTy::Usize) if self.llvm_type(resolved) == "i64" => {
                let value = self.operand(op);
                let _ = writeln!(self.body, "  call void @tn_print_u64(i64 {value})");
            }
            TyKind::Uint(_) => {
                let value = self.operand(op);
                let wide = self.fresh();
                let llvm_ty = self.llvm_type(resolved);
                let _ = writeln!(self.body, "  {wide} = zext {llvm_ty} {value} to i64");
                let _ = writeln!(self.body, "  call void @tn_print_u64(i64 {wide})");
            }
            TyKind::Int(IntTy::I8 | IntTy::I16) => {
                let value = self.operand(op);
                let wide = self.fresh();
                let llvm_ty = self.llvm_type(resolved);
                let _ = writeln!(self.body, "  {wide} = sext {llvm_ty} {value} to i32");
                let _ = writeln!(self.body, "  call void @tn_print_i32(i32 {wide})");
            }
            TyKind::Int(IntTy::I32) => {
                let value = self.operand(op);
                let _ = writeln!(self.body, "  call void @tn_print_i32(i32 {value})");
            }
            TyKind::Float(f) => {
                let mut value = self.operand(op);
                if matches!(f, FloatTy::F32) {
                    let ext = self.fresh();
                    let _ = writeln!(self.body, "  {ext} = fpext float {value} to double");
                    value = ext;
                }
                let _ = writeln!(self.body, "  call void @tn_print_f64(double {value})");
            }
            TyKind::Bool => {
                let value = self.operand(op);
                let wide = self.fresh();
                let _ = writeln!(self.body, "  {wide} = zext i1 {value} to i8");
                let _ = writeln!(self.body, "  call void @tn_print_bool(i8 {wide})");
            }
            _ => {
                self.error("E9003", "cannot print this type with the LLVM backend");
            }
        }
    }

    /// Phase 20 §13 item 6: the line break of a scalar `println`, as a direct
    /// call, so the statement builds no temporary string.
    pub(crate) fn emit_newline(&mut self) {
        let (name, len) = self.string_global(b"\n");
        let _ = writeln!(
            self.body,
            "  call void @tn_print_str(ptr @{name}, i64 {len})"
        );
    }

    /// Emits recursive drop code for an owned value of `ty` at `ptr`: frees
    /// `string` buffers and closure environments reachable through struct
    /// fields (Phase 16). Aggregates without such leaves produce no code.
    /// Drops an aggregate `ptr` whose sub-places `moved` were moved out
    /// (Phase 28 §5.6, per-field drop flags): a listed field is dropped only
    /// when its flag is still set, so the neutralized slot does not run its
    /// destructor. A value with no moved sub-place uses the ordinary
    /// type-directed glue.
    pub(crate) fn emit_drop_value_moved(
        &mut self,
        ty: TyId,
        ptr: &str,
        moved: &[(resolve::DefId, LocalId)],
        elements: &[(u64, LocalId)],
        depth: u32,
    ) {
        let resolved = self.cx.resolve(ty);
        // Phase 54 §2.7 item 3: a moved element is skipped by its own flag; the others
        // destroy in reverse index order, as the whole-array glue does.
        if let TyKind::Array(elem, n) = self.cx.kind(resolved).clone() {
            let len = self.concrete_array_len(ty, &n);
            if elements.is_empty() || len == 0 {
                self.emit_drop_value(ty, ptr, depth);
                return;
            }
            let array_ty = self.llvm_type(resolved);
            for index in (0..len).rev() {
                let slot = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {slot} = getelementptr {array_ty}, ptr {ptr}, i64 0, i64 {index}"
                );
                match elements.iter().find(|(i, _)| *i == index as u64) {
                    Some((_, flag)) => {
                        let site = self.temp;
                        self.temp += 1;
                        let cond = self.fresh();
                        let _ = writeln!(self.body, "  {cond} = load i1, ptr %l{flag}");
                        let _ = writeln!(
                            self.body,
                            "  br i1 {cond}, label %mfd{site}, label %mfc{site}"
                        );
                        let _ = writeln!(self.body, "mfd{site}:");
                        self.emit_drop_value(elem, &slot, depth + 1);
                        let _ = writeln!(self.body, "  br label %mfc{site}");
                        let _ = writeln!(self.body, "mfc{site}:");
                    }
                    None => self.emit_drop_value(elem, &slot, depth + 1),
                }
            }
            return;
        }
        let TyKind::Struct(def, _) = self.cx.kind(resolved).clone() else {
            self.emit_drop_value(ty, ptr, depth);
            return;
        };
        if moved.is_empty() {
            self.emit_drop_value(ty, ptr, depth);
            return;
        }
        let field_defs: Vec<resolve::DefId> = self
            .tables
            .struct_fields
            .get(&def)
            .map(|fields| fields.iter().map(|(_, d, _)| *d).collect())
            .unwrap_or_default();
        let struct_ty = self.llvm_type(resolved);
        let fields = ty::type_fields_of(self.cx, self.tables, self.struct_instances, resolved);
        for index in (0..fields.len()).rev() {
            let field_ty = fields[index].1;
            let slot = self.fresh();
            let _ = writeln!(
                self.body,
                "  {slot} = getelementptr {struct_ty}, ptr {ptr}, i32 0, i32 {index}"
            );
            let flag = field_defs
                .get(index)
                .and_then(|d| moved.iter().find(|(f, _)| f == d).map(|(_, fl)| *fl));
            match flag {
                Some(flag) => {
                    let site = self.temp;
                    self.temp += 1;
                    let cond = self.fresh();
                    let _ = writeln!(self.body, "  {cond} = load i1, ptr %l{flag}");
                    let _ = writeln!(
                        self.body,
                        "  br i1 {cond}, label %mfd{site}, label %mfc{site}"
                    );
                    let _ = writeln!(self.body, "mfd{site}:");
                    self.emit_drop_value(field_ty, &slot, depth + 1);
                    let _ = writeln!(self.body, "  br label %mfc{site}");
                    let _ = writeln!(self.body, "mfc{site}:");
                }
                None => self.emit_drop_value(field_ty, &slot, depth + 1),
            }
        }
    }

    /// Phase 20 §13 item 2: release the block the prologue allocated for a
    /// `Heap + Owned` local once its value has been dropped or moved out. The
    /// collecting runtime's `tn_dealloc` is a no-op (the collector owns the
    /// block); under `TN_NO_GC` it is the real free that pairs with the
    /// prologue's `tn_alloc`. The per-block flag makes the release idempotent,
    /// including when an async frame is destroyed after completion.
    fn emit_heap_block_free(&mut self, local: LocalId) {
        let Some(flag) = self.heap_block_free_flags.get(&local).cloned() else {
            return;
        };
        let done = self.fresh();
        let site = self.temp;
        self.temp += 1;
        let _ = writeln!(self.body, "  {done} = load i1, ptr {flag}");
        let _ = writeln!(
            self.body,
            "  br i1 {done}, label %hfd{site}, label %hfc{site}"
        );
        let _ = writeln!(self.body, "hfc{site}:");
        let block = self.fresh();
        let _ = writeln!(self.body, "  {block} = load ptr, ptr %l{local}");
        let _ = writeln!(self.body, "  store i1 true, ptr {flag}");
        let _ = writeln!(self.body, "  call void @tn_dealloc(ptr {block})");
        let _ = writeln!(self.body, "  br label %hfe{site}");
        let _ = writeln!(self.body, "hfd{site}:");
        let _ = writeln!(self.body, "  br label %hfe{site}");
        let _ = writeln!(self.body, "hfe{site}:");
    }

    /// Releases every heap block still held at a function exit. Runs after the
    /// return value has been loaded, so a `return <heap local>` copies first and
    /// frees after.
    fn emit_all_heap_block_frees(&mut self) {
        let mut locals: Vec<LocalId> = self.heap_block_locals.iter().copied().collect();
        locals.sort_by_key(|l| *l);
        for local in locals {
            self.emit_heap_block_free(local);
        }
    }

    pub(crate) fn emit_drop_value(&mut self, ty: TyId, ptr: &str, depth: u32) {
        if depth > 32 {
            // Past the glue depth cap the owned content below would be dropped
            // silently; report it (E2204). A subtree that owns nothing needs no glue.
            if ty::needs_drop_of(self.cx, self.tables, self.struct_instances, ty) {
                self.error(
                    "E2204",
                    "type nesting exceeds the drop/trace glue limit (32)",
                );
            }
            return;
        }
        let resolved = self.cx.resolve(ty);
        // Phase 54 rev 17 (54-B1): a type with no drop obligation has no glue,
        // whatever its shape. In particular a `Slice<T>` view inside an aggregate
        // must not run the owner's block release: the `Slice | OwnedSlice` arm
        // below is shared, and `needs_drop_of` is true only for the owner. A
        // `string` field is drop-free too (S17); the explicit no-GC clone release
        // is emitted by the `Stmt::Drop` arm, never by the aggregate glue.
        if !ty::needs_drop_of(self.cx, self.tables, self.struct_instances, resolved) {
            return;
        }
        match self.cx.kind(resolved).clone() {
            TyKind::Str => {
                let value = self.fresh();
                let _ = writeln!(self.body, "  {value} = load %tn_string, ptr {ptr}");
                let inner = self.fresh();
                let _ = writeln!(self.body, "  {inner} = extractvalue %tn_string {value}, 0");
                let _ = writeln!(self.body, "  call void @tn_dealloc(ptr {inner})");
            }
            // Phase 52 (`unknown`): the box owns its payload allocation and
            // itself. The payload is `Copy` (the conversion refuses anything
            // else), so it has no drop of its own.
            TyKind::Unknown => {
                let box_ty = self.llvm_type(self.cx.unknown_id());
                let value = self.fresh();
                let _ = writeln!(self.body, "  {value} = load {box_ty}, ptr {ptr}");
                let payload = self.fresh();
                let _ = writeln!(self.body, "  {payload} = extractvalue {box_ty} {value}, 1");
                let _ = writeln!(self.body, "  call void @tn_dealloc(ptr {payload})");
                let _ = writeln!(self.body, "  call void @tn_dealloc(ptr {ptr})");
            }
            TyKind::Func(f) => {
                // A closure owns its environment; an `extern(ABI)` function
                // pointer is non-owning (Phase 49 §2.6).
                if f.abi == ty::FunctionAbi::Internal {
                    let value = self.fresh();
                    let _ = writeln!(self.body, "  {value} = load %tn_closure, ptr {ptr}");
                    let env = self.fresh();
                    let _ = writeln!(self.body, "  {env} = extractvalue %tn_closure {value}, 1");
                    // Phase 17 §6.6 (A17-01): the environment's captures are
                    // released by the descriptor's destructor — the closure type
                    // erases the environment's layout — then the storage.
                    let _ = writeln!(self.body, "  call void @tn_drop_desc(ptr {env})");
                    let _ = writeln!(self.body, "  call void @tn_dealloc(ptr {env})");
                }
            }
            TyKind::Distinct(def) => {
                if let Some(base) = self.tables.distinct_base.get(&def).copied() {
                    self.emit_drop_value(base, ptr, depth + 1);
                }
            }
            // A `Pinned<T>` handle owns the stable-address storage `pin`
            // allocated for its pointee: drop the pointee (Phase 40 §5.6, a
            // whole-object `drop` for a `Live` value), then release the storage.
            // The handle's representation is `ptr`.
            TyKind::Pinned(inner) => {
                let p = self.fresh();
                let _ = writeln!(self.body, "  {p} = load ptr, ptr {ptr}");
                self.emit_drop_value(inner, &p, depth + 1);
                let _ = writeln!(self.body, "  call void @tn_dealloc(ptr {p})");
            }
            TyKind::Optional(inner) => {
                let opt_ty = self.llvm_type(resolved);
                let tag = self.fresh();
                let _ = writeln!(self.body, "  {tag} = load i1, ptr {ptr}");
                let base = self.fresh().trim_start_matches('%').to_string();
                let _ = writeln!(self.body, "  br i1 {tag}, label %od{base}, label %oc{base}");
                let _ = writeln!(self.body, "od{base}:");
                let slot = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {slot} = getelementptr {opt_ty}, ptr {ptr}, i32 0, i32 1"
                );
                self.emit_drop_value(inner, &slot, depth + 1);
                let _ = writeln!(self.body, "  br label %oc{base}");
                let _ = writeln!(self.body, "oc{base}:");
            }
            TyKind::Result(ok, err) => {
                let res_ty = self.llvm_type(resolved);
                let tag = self.fresh();
                let _ = writeln!(self.body, "  {tag} = load i1, ptr {ptr}");
                let base = self.fresh().trim_start_matches('%').to_string();
                let _ = writeln!(self.body, "  br i1 {tag}, label %rd{base}, label %re{base}");
                let _ = writeln!(self.body, "rd{base}:");
                let ok_slot = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {ok_slot} = getelementptr {res_ty}, ptr {ptr}, i32 0, i32 1"
                );
                self.emit_drop_value(ok, &ok_slot, depth + 1);
                let _ = writeln!(self.body, "  br label %rc{base}");
                let _ = writeln!(self.body, "re{base}:");
                let err_slot = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {err_slot} = getelementptr {res_ty}, ptr {ptr}, i32 0, i32 2"
                );
                self.emit_drop_value(err, &err_slot, depth + 1);
                let _ = writeln!(self.body, "  br label %rc{base}");
                let _ = writeln!(self.body, "rc{base}:");
            }
            TyKind::Slice(elem) | TyKind::OwnedSlice(elem) => {
                let slice_ty = self.llvm_type(resolved);
                let elem_ty = self.llvm_type(elem);
                let elem_size = self.size_of_ty(elem);
                let elem_needs_drop =
                    ty::needs_drop_of(self.cx, self.tables, self.struct_instances, elem);
                let ptr_slot = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {ptr_slot} = getelementptr {slice_ty}, ptr {ptr}, i32 0, i32 0"
                );
                let data = self.fresh();
                let _ = writeln!(self.body, "  {data} = load ptr, ptr {ptr_slot}");
                let len_slot = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {len_slot} = getelementptr {slice_ty}, ptr {ptr}, i32 0, i32 1"
                );
                let len = self.fresh();
                let _ = writeln!(self.body, "  {len} = load i64, ptr {len_slot}");
                // Only a droppable element needs the per-element loop: a `string`
                // handle (drop-free) or a scalar must not run a drop glue that
                // could reach the element's own allocator.
                if elem_needs_drop {
                    let counter = self.fresh();
                    let _ = writeln!(self.body, "  {counter} = alloca i64");
                    // Reverse order (Phase 16 settled 2026-10-07): `len - 1` down to 0.
                    let last = self.fresh();
                    let _ = writeln!(self.body, "  {last} = sub i64 {len}, 1");
                    let _ = writeln!(self.body, "  store i64 {last}, ptr {counter}");
                    let base = self.fresh().trim_start_matches('%').to_string();
                    let _ = writeln!(self.body, "  br label %sl{base}");
                    let _ = writeln!(self.body, "sl{base}:");
                    let index = self.fresh();
                    let _ = writeln!(self.body, "  {index} = load i64, ptr {counter}");
                    let cmp = self.fresh();
                    let _ = writeln!(self.body, "  {cmp} = icmp sge i64 {index}, 0");
                    let _ = writeln!(self.body, "  br i1 {cmp}, label %sb{base}, label %sd{base}");
                    let _ = writeln!(self.body, "sb{base}:");
                    let slot = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {slot} = getelementptr {elem_ty}, ptr {data}, i64 {index}"
                    );
                    self.emit_drop_value(elem, &slot, depth + 1);
                    let next = self.fresh();
                    let _ = writeln!(self.body, "  {next} = sub i64 {index}, 1");
                    let _ = writeln!(self.body, "  store i64 {next}, ptr {counter}");
                    let _ = writeln!(self.body, "  br label %sl{base}");
                    let _ = writeln!(self.body, "sd{base}:");
                }
                // Phase 54 rev 17 (54-B1) §5: only a real block is released; an
                // empty `[T]` (len 0) and a zero-sized element have none.
                if elem_size > 0 {
                    let has = self.fresh();
                    let _ = writeln!(self.body, "  {has} = icmp sgt i64 {len}, 0");
                    let site = self.temp;
                    self.temp += 1;
                    let _ = writeln!(self.body, "  br i1 {has}, label %sf{site}, label %se{site}");
                    let _ = writeln!(self.body, "sf{site}:");
                    let _ = writeln!(self.body, "  call void @tn_dealloc(ptr {data})");
                    let _ = writeln!(self.body, "  br label %se{site}");
                    let _ = writeln!(self.body, "se{site}:");
                }
            }
            // User-defined enum (G07): switch on the tag and drop exactly the
            // active variant's owned payload fields at the canonical layout
            // offsets. Mirrors the precise trace; `tn_dealloc` is currently a
            // no-op, but the obligation and glue are structural and verified.
            TyKind::Enum(def, substs) => {
                if !ty::needs_drop_of(self.cx, self.tables, self.struct_instances, resolved) {
                    return;
                }
                let tag = self.fresh();
                let _ = writeln!(self.body, "  {tag} = load i32, ptr {ptr}");
                let base = self.fresh().trim_start_matches('%').to_string();
                let payloads = ty::enum_payload_tys(self.tables, self.cx, def, &substs);
                let layout = ty::enum_layout(self.tables, self.cx, def, &substs);
                for (disc, payload) in payloads.iter().enumerate() {
                    let is_last = disc + 1 == payloads.len();
                    let test = self.fresh();
                    let _ = writeln!(self.body, "  {test} = icmp eq i32 {tag}, {disc}");
                    let done = format!("dc{base}");
                    let arm = if is_last {
                        done.clone()
                    } else {
                        format!("dt{base}_{disc}")
                    };
                    let _ = writeln!(
                        self.body,
                        "  br i1 {test}, label %ed{base}_{disc}, label %{arm}"
                    );
                    let _ = writeln!(self.body, "ed{base}_{disc}:");
                    for (field, ty) in payload.iter().enumerate().rev() {
                        let off = layout.payload_base
                            + layout
                                .variants
                                .get(disc)
                                .and_then(|v| v.field_offsets.get(field).copied())
                                .unwrap_or(0);
                        let slot = self.fresh();
                        let _ = writeln!(
                            self.body,
                            "  {slot} = getelementptr i8, ptr {ptr}, i64 {off}"
                        );
                        self.emit_drop_value(*ty, &slot, depth + 1);
                    }
                    let _ = writeln!(self.body, "  br label %{done}");
                    if !is_last {
                        let _ = writeln!(self.body, "{arm}:");
                    }
                }
                let _ = writeln!(self.body, "dc{base}:");
            }
            TyKind::Struct(def, _) => {
                let struct_ty = self.llvm_type(resolved);
                let fields =
                    ty::type_fields_of(self.cx, self.tables, self.struct_instances, resolved);
                // Phase 50 I4 (P50-07-R4): a declared destructor runs first —
                // its generated glue is the monomorphized `drop` body; the
                // fields are then dropped as usual, since the destructor may
                // assume them intact.
                if let Some(deps) = &mut self.ir_dependencies {
                    deps.drops.insert(resolved);
                }
                if let Some(name) = self.destructor_glue.get(&resolved).cloned() {
                    let dtor = self.tables.destructors.get(&def).copied();
                    if dtor.is_some_and(|m| self.param_is_by_ref(m, 0)) {
                        let _ = writeln!(self.body, "  call void @{name}(ptr {ptr})");
                    } else {
                        let value = self.fresh();
                        let _ = writeln!(self.body, "  {value} = load {struct_ty}, ptr {ptr}");
                        let _ = writeln!(self.body, "  call void @{name}({struct_ty} {value})");
                    }
                }
                // Phase 16 (settled 2026-10-07): members destroy in **reverse
                // declaration order**, after the whole-object destructor.
                for (index, (_, field)) in fields.into_iter().enumerate().rev() {
                    let slot = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {slot} = getelementptr {struct_ty}, ptr {ptr}, i32 0, i32 {index}"
                    );
                    self.emit_drop_value(field, &slot, depth + 1);
                }
            }
            TyKind::Tuple(elems) => {
                let tuple_ty = self.llvm_type(resolved);
                for (index, elem) in elems.iter().enumerate().rev() {
                    let slot = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {slot} = getelementptr {tuple_ty}, ptr {ptr}, i32 0, i32 {index}"
                    );
                    self.emit_drop_value(*elem, &slot, depth + 1);
                }
            }
            TyKind::Array(elem, n) => {
                let array_ty = self.llvm_type(resolved);
                // Phase 54 §2.7 item 3: live elements destroy in **reverse** index
                // order (construction runs in increasing order).
                let len = self.concrete_array_len(resolved, &n);
                for index in (0..len).rev() {
                    let slot = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {slot} = getelementptr {array_ty}, ptr {ptr}, i64 0, i64 {index}"
                    );
                    self.emit_drop_value(elem, &slot, depth + 1);
                }
            }
            _ => {}
        }
    }

    /// Emits a physical relocation: `memmove` for trivially-relocatable types,
    /// else a call to the generated `tn_move_<T>` helper (Phase 37).
    pub(crate) fn emit_relocate(&mut self, local: LocalId, value: &Operand, of: TyId) {
        let resolved = self.cx.resolve(of);
        let llvm_ty = self.llvm_type(resolved);
        if llvm_ty == "void" {
            return;
        }
        let dst = if self.indirect.contains(&local) {
            let pointer = self.fresh();
            let _ = writeln!(self.body, "  {pointer} = load ptr, ptr %l{local}");
            pointer
        } else {
            format!("%l{local}")
        };
        if matches!(value, Operand::Const(_, _)) {
            let v = self.operand(value);
            let _ = writeln!(self.body, "  store {llvm_ty} {v}, ptr {dst}");
            return;
        }
        let src = self.addr_of(value);
        let (size, _) = self.layout_of(resolved);
        if ty::derive_relocation_of(self.cx, self.tables, self.struct_instances, resolved)
            .trivially_relocatable
        {
            let _ = writeln!(
                self.body,
                "  call void @llvm.memmove.p0.p0.i64(ptr {dst}, ptr {src}, i64 {size}, i1 false)"
            );
        } else {
            let _ = writeln!(
                self.body,
                "  call void @tn_move_{}(ptr {dst}, ptr {src})",
                resolved.0
            );
        }
    }

    /// Transposes physical (row-major) matrix storage to the logical matrix.
    pub(crate) fn transpose_to_logical_llvm(
        &mut self,
        phys: &str,
        logical_rows: i64,
        logical_cols: i64,
        elem_ty: &str,
    ) -> String {
        let (r, c) = (logical_rows, logical_cols);
        let phys_ty = format!("[{} x <{} x {}>]", r, c, elem_ty);
        let logical_ty = format!("[{} x <{} x {}>]", c, r, elem_ty);
        let mut res = "undef".to_string();
        for ci in 0..c.max(0) {
            let mut col = "undef".to_string();
            for ri in 0..r.max(0) {
                let physcol = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {physcol} = extractvalue {phys_ty} {phys}, {ri}"
                );
                let e = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {e} = extractelement <{c} x {elem_ty}> {physcol}, i32 {ci}"
                );
                let nv = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {nv} = insertelement <{r} x {elem_ty}> {col}, {elem_ty} {e}, i32 {ri}"
                );
                col = nv;
            }
            let nr = self.fresh();
            let _ = writeln!(
                self.body,
                "  {nr} = insertvalue {logical_ty} {res}, <{r} x {elem_ty}> {col}, {ci}"
            );
            res = nr;
        }
        res
    }

    /// Transposes a logical matrix to physical (row-major) storage.
    pub(crate) fn transpose_to_physical_llvm(
        &mut self,
        log: &str,
        logical_rows: i64,
        logical_cols: i64,
        elem_ty: &str,
    ) -> String {
        let (r, c) = (logical_rows, logical_cols);
        let log_ty = format!("[{} x <{} x {}>]", c, r, elem_ty);
        let phys_ty = format!("[{} x <{} x {}>]", r, c, elem_ty);
        let mut res = "undef".to_string();
        for ri in 0..r.max(0) {
            let mut col = "undef".to_string();
            for ci in 0..c.max(0) {
                let logcol = self.fresh();
                let _ = writeln!(self.body, "  {logcol} = extractvalue {log_ty} {log}, {ci}");
                let e = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {e} = extractelement <{r} x {elem_ty}> {logcol}, i32 {ri}"
                );
                let nv = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {nv} = insertelement <{c} x {elem_ty}> {col}, {elem_ty} {e}, i32 {ci}"
                );
                col = nv;
            }
            let nr = self.fresh();
            let _ = writeln!(
                self.body,
                "  {nr} = insertvalue {phys_ty} {res}, <{c} x {elem_ty}> {col}, {ri}"
            );
            res = nr;
        }
        res
    }
}

/// Runtime declarations whose calls provably come back (phase-08 §5.11):
/// every runtime helper except `tn_bounds_check*`, whose failure path calls
/// `abort()` without returning. Generated glue (`tn_move_*`/`tn_drop_*`/
/// `tn_trace_*`) is intentionally absent — its bodies are not proven.
const WILLRETURN_RUNTIME: &[&str] = &[
    "tn_print_str",
    "tn_print_i32",
    "tn_print_i64",
    "tn_print_u64",
    "tn_print_f64",
    "tn_print_bool",
    "tn_concat_str",
    "tn_string_clone",
    "tn_string_eq",
    "tn_i64_to_str",
    "tn_u64_to_str",
    "tn_bool_to_str",
    "tn_f64_to_str",
    "tn_dealloc",
    "tn_alloc",
    "tn_alloc_desc",
    "tn_gc_init",
    "tn_process_init",
    "tn_region_enter",
    "tn_region_exit",
    "tn_parallel_region_enter",
    "tn_parallel_region_exit",
    "tn_sqrt_f32",
    "tn_sqrt_f64",
    "tn_min_f32",
    "tn_min_f64",
    "tn_max_f32",
    "tn_max_f64",
    "tn_abs_f32",
    "tn_abs_f64",
    "tn_sin_f32",
    "tn_sin_f64",
    "tn_cos_f32",
    "tn_cos_f64",
    "tn_tan_f32",
    "tn_tan_f64",
    "tn_floor_f32",
    "tn_floor_f64",
    "tn_ceil_f32",
    "tn_ceil_f64",
    "tn_round_f32",
    "tn_round_f64",
    "tn_trunc_f32",
    "tn_trunc_f64",
];

/// True for intrinsic calls that neither access memory outside allocas nor
/// touch unknown state (whitelist — a future memory-touching intrinsic
/// defaults to `false`).
fn intrinsic_memory_neutral(name: &str) -> bool {
    [
        "llvm.lifetime.",
        "llvm.sqrt.",
        "llvm.fabs.",
        "llvm.abs.",
        "llvm.sin.",
        "llvm.cos.",
        "llvm.floor.",
        "llvm.ceil.",
        "llvm.round.",
        "llvm.trunc.",
        "llvm.minnum.",
        "llvm.maxnum.",
        "llvm.vector.reduce.",
        "llvm.sadd.sat",
        "llvm.ssub.sat",
        "llvm.uadd.sat",
        "llvm.usub.sat",
    ]
    .iter()
    .any(|p| name.starts_with(p))
}

/// True for intrinsic calls that provably return (phase-08 §5.11): the
/// memory-neutral whitelist plus the memcpy family, all of which complete.
fn intrinsic_always_returns(name: &str) -> bool {
    intrinsic_memory_neutral(name)
        || name.starts_with("llvm.memcpy")
        || name.starts_with("llvm.memmove")
        || name.starts_with("llvm.memset")
}

/// True when the body's MIR CFG has no cycle (no intra-procedural loop).
pub(super) fn body_cfg_acyclic(body: &MirBody) -> bool {
    let n = body.blocks.len();
    let mut edges: Vec<Vec<usize>> = Vec::with_capacity(n);
    for block in &body.blocks {
        edges.push(match &block.term {
            Terminator::Goto(t) => vec![*t as usize],
            Terminator::Branch {
                then_block,
                else_block,
                ..
            } => vec![*then_block as usize, *else_block as usize],
            Terminator::AsyncSuspend {
                resume, cleanup, ..
            } => vec![*resume as usize, *cleanup as usize],
            Terminator::Return(_) | Terminator::AsyncDestroy | Terminator::Unreachable => {
                Vec::new()
            }
        });
    }
    let mut color = vec![0u8; n];
    for start in 0..n {
        if color[start] != 0 {
            continue;
        }
        color[start] = 1;
        let mut stack = vec![(start, 0usize)];
        while let Some((node, i)) = stack.pop() {
            if i < edges[node].len() {
                stack.push((node, i + 1));
                let next = edges[node][i];
                if next >= n {
                    continue;
                }
                match color[next] {
                    1 => return false,
                    0 => {
                        color[next] = 1;
                        stack.push((next, 0));
                    }
                    _ => {}
                }
            } else {
                color[node] = 2;
            }
        }
    }
    true
}

/// Scans one emitted body (post alloca-hoist; instructions are two-space
/// indented) for the phase-08 §5.11 facts: direct callee names, whether any
/// call is indirect, and the proven `memory(...)` tier. Alloca provenance
/// (allocas plus `getelementptr`/`bitcast` from them) decides which loads
/// and stores are stack-local; anything else is a non-alloca read, a
/// non-alloca write, or an unknown call.
fn scan_body_facts(text: &str) -> (Vec<String>, bool, Option<&'static str>) {
    use std::collections::HashSet;
    let mut alloca: HashSet<String> = HashSet::new();
    let mut direct: Vec<String> = Vec::new();
    let mut indirect = false;
    let mut unknown_call = false;
    let mut read = false;
    let mut write = false;

    // The pointer operand of a load/store/gep: the text after the last
    // `, ptr ` (aggregate types and constant values may themselves contain
    // that sequence, but the operand occurrence is always the final one).
    fn ptr_operand(s: &str) -> Option<&str> {
        let at = s.rfind(", ptr ")?;
        let rest = &s[at + ", ptr ".len()..];
        Some(rest.split(',').next().unwrap_or(rest).trim())
    }
    // The location operand of `atomicrmw`/`cmpxchg`: the first `ptr <value>`
    // (neither form uses the `, ptr ` position a load/store does).
    fn first_ptr_operand(s: &str) -> Option<&str> {
        let at = s.find("ptr ")?;
        let rest = &s[at + "ptr ".len()..];
        Some(
            rest.split(|c: char| c == ',' || c.is_whitespace())
                .next()
                .unwrap_or(rest)
                .trim(),
        )
    }
    let classify_call = |call: &str,
                         alloca: &HashSet<String>,
                         direct: &mut Vec<String>,
                         indirect: &mut bool,
                         unknown_call: &mut bool,
                         read: &mut bool,
                         write: &mut bool| {
        let Some(open) = call.find('(') else {
            return;
        };
        let callee = call[..open].trim();
        let args = match call.rfind(')') {
            Some(close) if close > open => &call[open + 1..close],
            _ => "",
        };
        if callee.contains('%') {
            *indirect = true;
            *unknown_call = true;
            return;
        }
        let Some(at) = callee.find('@') else {
            return;
        };
        let name = callee[at + 1..].trim();
        direct.push(name.to_string());
        let ptr_arg = |i: usize| {
            args.split(',')
                .nth(i)
                .map(str::trim)
                .and_then(|t| t.strip_prefix("ptr "))
                .is_some_and(|p| alloca.contains(p))
        };
        if name.starts_with("llvm.memcpy") || name.starts_with("llvm.memmove") {
            *write |= !ptr_arg(0);
            *read |= !ptr_arg(1);
        } else if name.starts_with("llvm.memset") {
            *write |= !ptr_arg(0);
        } else if !intrinsic_memory_neutral(name) {
            *unknown_call = true;
        }
    };

    for line in text.split_inclusive('\n') {
        let line = line.trim_end_matches('\n');
        let Some(t) = line.strip_prefix("  ") else {
            continue;
        };
        if let Some(rest) = t.strip_prefix('%') {
            let Some(eq) = rest.find(" = ") else {
                continue;
            };
            let name = format!("%{}", &rest[..eq]);
            let op = &rest[eq + 3..];
            if op.starts_with("alloca ") {
                alloca.insert(name);
            } else if op.starts_with("getelementptr ") {
                if let Some(base) = ptr_operand(op) {
                    if alloca.contains(base) {
                        alloca.insert(name);
                    }
                }
            } else if let Some(rest) = op.strip_prefix("bitcast ptr ") {
                let base = rest.split(" to ").next().unwrap_or(rest).trim();
                if alloca.contains(base) {
                    alloca.insert(name);
                }
            } else if op.starts_with("load ") {
                if let Some(target) = ptr_operand(op) {
                    read |= !alloca.contains(target);
                }
            } else if op.starts_with("atomicrmw ") || op.starts_with("cmpxchg ") {
                // A read-modify-write reads and writes its location; leaving
                // it unclassified made an atomic-only body claim
                // `memory(none)`, which LangRef makes immediate UB for the
                // write (CR-codegen-llvm-02).
                if let Some(target) = first_ptr_operand(op) {
                    let outside = !alloca.contains(target);
                    read |= outside;
                    write |= outside;
                }
            } else if let Some(call) = op.strip_prefix("call ") {
                classify_call(
                    call,
                    &alloca,
                    &mut direct,
                    &mut indirect,
                    &mut unknown_call,
                    &mut read,
                    &mut write,
                );
            }
        } else if let Some(rest) = t.strip_prefix("store ") {
            if let Some(target) = ptr_operand(rest) {
                write |= !alloca.contains(target);
            }
        } else if let Some(call) = t.strip_prefix("call ") {
            classify_call(
                call,
                &alloca,
                &mut direct,
                &mut indirect,
                &mut unknown_call,
                &mut read,
                &mut write,
            );
        }
    }

    let memory = if unknown_call || write {
        None
    } else if read {
        Some("read")
    } else {
        Some("none")
    };
    (direct, indirect, memory)
}

impl Generator<'_> {
    /// Phase-08 §5.11: attach the proven attributes to each emitted body's
    /// `define` line. Read original offsets in emission order and copy each range once.
    pub(crate) fn apply_function_attrs(&mut self) {
        let facts = std::mem::take(&mut self.body_facts);
        let n = facts.len();
        if n == 0 {
            return;
        }
        let mut name_idx: HashMap<&str, usize> = HashMap::new();
        for (i, f) in facts.iter().enumerate() {
            name_idx.entry(f.name.as_str()).or_insert(i);
        }
        // A call to a lock or a parallel dispatch synchronizes with other
        // workers. Propagate that fact to callers, including indirect calls
        // whose targets cannot be proven to exclude those operations.
        let mut sync = vec![false; n];
        let mut callers = vec![Vec::new(); n];
        let mut work = Vec::new();
        for (i, f) in facts.iter().enumerate() {
            sync[i] = f.indirect;
            for call in &f.direct_calls {
                if let Some(&callee) = name_idx.get(call.as_str()) {
                    callers[callee].push(i);
                } else if call.starts_with("tn_mutex_")
                    || call.starts_with("tn_rwlock_")
                    || call == "tn_parallel_for"
                {
                    sync[i] = true;
                }
            }
            if sync[i] {
                work.push(i);
            }
        }
        while let Some(i) = work.pop() {
            for &caller in &callers[i] {
                if !sync[caller] {
                    sync[caller] = true;
                    work.push(caller);
                }
            }
        }
        // `willreturn`: least fixpoint — a body qualifies only when every
        // callee is already proven (runtime whitelist, returning intrinsic,
        // or a proven body); call cycles never seed.
        let mut wr = vec![false; n];
        loop {
            let mut changed = false;
            for i in 0..n {
                if wr[i] || !facts[i].acyclic || facts[i].indirect {
                    continue;
                }
                let ok = facts[i].direct_calls.iter().all(|call| {
                    intrinsic_always_returns(call)
                        || WILLRETURN_RUNTIME.contains(&call.as_str())
                        || name_idx.get(call.as_str()).is_some_and(|&j| wr[j])
                });
                if ok {
                    wr[i] = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        // `norecurse`: no cycle through direct calls, and no body on a call
        // path may make an indirect call (its target set is unknown).
        let mut nr = vec![true; n];
        for i in 0..n {
            if facts[i].indirect {
                nr[i] = false;
                continue;
            }
            let callees = |j: usize| -> Vec<usize> {
                facts[j]
                    .direct_calls
                    .iter()
                    .filter_map(|c| name_idx.get(c.as_str()).copied())
                    .collect()
            };
            let mut seen: std::collections::HashSet<usize> = std::collections::HashSet::new();
            let mut stack = callees(i);
            while let Some(j) = stack.pop() {
                if j == i || facts[j].indirect {
                    nr[i] = false;
                    break;
                }
                if seen.insert(j) {
                    stack.extend(callees(j));
                }
            }
        }
        let mut out = String::with_capacity(self.body.len() + n * 64);
        let mut copied = 0;
        for i in 0..n {
            let define_at = facts[i].define_at;
            let Some(close) = self.body[define_at..].find(')') else {
                continue;
            };
            let at = define_at + close + 1;
            out.push_str(&self.body[copied..at]);
            copied = at;
            out.push_str(if sync[i] {
                " nounwind"
            } else {
                " nounwind nosync"
            });
            if wr[i] {
                out.push_str(" willreturn");
            }
            if nr[i] {
                out.push_str(" norecurse");
            }
            if let Some(tier) = facts[i].memory {
                let _ = write!(out, " memory({tier})");
            }
        }
        out.push_str(&self.body[copied..]);
        self.body = out;
    }
}

/// Successor blocks of a terminator, in the order the terminator names them.
fn term_successors(term: &Terminator, out: &mut Vec<usize>) {
    match term {
        Terminator::Goto(block) => out.push(*block as usize),
        Terminator::Branch {
            then_block,
            else_block,
            ..
        } => {
            out.push(*then_block as usize);
            out.push(*else_block as usize);
        }
        Terminator::AsyncSuspend {
            resume, cleanup, ..
        } => {
            out.push(*resume as usize);
            out.push(*cleanup as usize);
        }
        Terminator::Return(_) | Terminator::AsyncDestroy | Terminator::Unreachable => {}
    }
}

/// Reverse post-order of the body's blocks (Phase 08 §5.2, A08-10): the entry
/// first, then the reachable blocks in reverse post-order. Blocks no path
/// reaches keep their MIR creation order after the reachable ones, so none is
/// dropped from the module.
fn block_rpo(body: &MirBody) -> Vec<usize> {
    let n = body.blocks.len();
    let mut visited = vec![false; n];
    let mut post = Vec::with_capacity(n);
    let entry = body.entry as usize;
    if entry >= n {
        return (0..n).collect();
    }
    // Iterative post-order DFS: (block, successors, next successor index).
    visited[entry] = true;
    let mut first = Vec::new();
    term_successors(&body.blocks[entry].term, &mut first);
    let mut stack: Vec<(usize, Vec<usize>, usize)> = vec![(entry, first, 0)];
    while let Some((_, successors, next)) = stack.last_mut() {
        if *next < successors.len() {
            let successor = successors[*next];
            *next += 1;
            if successor < n && !visited[successor] {
                visited[successor] = true;
                let mut succ = Vec::new();
                term_successors(&body.blocks[successor].term, &mut succ);
                stack.push((successor, succ, 0));
            }
        } else {
            let (finished, _, _) = stack.pop().expect("non-empty");
            post.push(finished);
        }
    }
    post.reverse();
    for (block, reached) in visited.iter().enumerate() {
        if !reached {
            post.push(block);
        }
    }
    post
}

#[cfg(test)]
mod rpo_tests {
    use super::*;

    fn body(blocks: Vec<BasicBlock>) -> MirBody {
        let zero = span::Span::new(span::SourceId(0), span::BytePos(0), span::BytePos(0));
        MirBody {
            return_access: None,
            async_task: None,
            owner: resolve::DefId(0),
            key: mir::body_key("rpo", 0),
            name: "rpo".to_string(),
            closure: None,
            capture_tys: Vec::new(),
            has_env: false,
            ret: TyId(0),
            arg_count: 0,
            locals: vec![mir::LocalDecl {
                id: 0,
                name: "x".into(),
                ty: TyId(0),
                access: hir::HirAccess::Owned,
                storage: None,
                span: zero,
                align: None,
                parallel: None,
                scope: u32::MAX,
            }],
            access: Vec::new(),
            blocks,
            entry: 0,
            read_spans: Default::default(),
        }
    }

    fn block(term: Terminator) -> BasicBlock {
        BasicBlock {
            stmts: Vec::new(),
            term,
        }
    }

    #[test]
    fn rpo_orders_a_diamond_by_finish_order() {
        // 0 -> {1, 2}, 1 -> 3, 2 -> 3; creation order is 0,1,2,3.
        // DFS post-order is 3,1,2,0, so RPO is 0,2,1,3.
        let b = body(vec![
            block(Terminator::Branch {
                cond: Operand::Copy(0),
                then_block: 1,
                else_block: 2,
            }),
            block(Terminator::Goto(3)),
            block(Terminator::Goto(3)),
            block(Terminator::Return(None)),
        ]);
        assert_eq!(block_rpo(&b), vec![0, 2, 1, 3]);
    }

    #[test]
    fn rpo_keeps_a_loop_header_before_its_body() {
        // 0 -> 1, 1 -> {2, 3}, 2 -> 1 (back edge), 3 -> return.
        let b = body(vec![
            block(Terminator::Goto(1)),
            block(Terminator::Branch {
                cond: Operand::Copy(0),
                then_block: 2,
                else_block: 3,
            }),
            block(Terminator::Goto(1)),
            block(Terminator::Return(None)),
        ]);
        let order = block_rpo(&b);
        assert_eq!(order[0], 0);
        assert!(
            order.iter().position(|&b| b == 1) < order.iter().position(|&b| b == 2),
            "the loop header must precede its body: {order:?}"
        );
    }

    #[test]
    fn unreachable_blocks_are_appended_in_creation_order() {
        let b = body(vec![
            block(Terminator::Return(None)),
            block(Terminator::Return(None)),
            block(Terminator::Goto(1)),
        ]);
        assert_eq!(block_rpo(&b), vec![0, 1, 2]);
    }
}

/// How a `Return(Some(op))` spells in LLVM, derived from the function's
/// *declared* return type (CR-codegen-llvm-09). A value-returning body with a
/// unit operand is a dead path (`Dead`): LLVM requires a value there, so the
/// block ends in `unreachable`, never in `ret void`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReturnShape {
    Void,
    Dead,
    Value,
}

fn return_shape(declared_unit: bool, operand_unit: bool) -> ReturnShape {
    match (declared_unit, operand_unit) {
        (true, _) => ReturnShape::Void,
        (false, true) => ReturnShape::Dead,
        (false, false) => ReturnShape::Value,
    }
}

#[cfg(test)]
mod return_shape_tests {
    use super::{return_shape, ReturnShape};

    #[test]
    fn declared_type_decides_the_return_shape() {
        // A unit function returns void whatever the operand's type is.
        assert_eq!(return_shape(true, true), ReturnShape::Void);
        assert_eq!(return_shape(true, false), ReturnShape::Void);
        // A value function never spells `ret void`: a unit operand is a dead
        // path, a value operand returns the declared value.
        assert_eq!(return_shape(false, true), ReturnShape::Dead);
        assert_eq!(return_shape(false, false), ReturnShape::Value);
    }
}
