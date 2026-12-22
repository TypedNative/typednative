//! Stable coroutine slots, callbacks and owned runtime handles.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AsyncMode {
    Resume,
    Destroy,
}
#[derive(Clone)]
pub(super) struct AsyncSlot {
    pub local: LocalId,
    pub offset: u64,
    pub ty: TyId,
    pub indirect: bool,
}
#[derive(Clone, Default)]
pub(super) struct AsyncLayout {
    pub slots: Vec<AsyncSlot>,
    pub flags: Vec<(LocalId, u64)>,
    pub size: u64,
    pub align: u32,
    pub env: Option<u64>,
}
pub(super) fn async_symbol(name: &str, suffix: &str) -> String {
    if let Some(inner) = name.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        format!("\"{inner}.{suffix}\"")
    } else {
        format!("{name}_async_{suffix}")
    }
}
fn aligned(n: u64, align: u32) -> u64 {
    (n + u64::from(align) - 1) & !(u64::from(align) - 1)
}

impl Generator<'_> {
    pub(super) fn emit_async_body(&mut self, body: &MirBody) {
        self.async_mode = Some(AsyncMode::Resume);
        self.emit_ordinary_body(body);
        self.async_mode = Some(AsyncMode::Destroy);
        self.emit_ordinary_body(body);
        self.async_mode = None;
        let layout = self.async_layout.take().expect("async frame layout");
        self.emit_async_constructor(body, &layout);
    }
    pub(super) fn prepare_async_slots(&mut self, body: &MirBody, heap: &[LocalId]) {
        let mut layout = AsyncLayout {
            size: 8,
            align: 8,
            ..AsyncLayout::default()
        };
        if body.has_env {
            layout.env = Some(layout.size);
            layout.size += 8;
        }
        for local in &body.locals {
            let indirect = self.indirect.contains(&local.id);
            let (size, align) = if indirect {
                (8, 8)
            } else {
                self.layout_of(local.ty)
            };
            let align = align.max(local.align.unwrap_or(1)).max(1);
            layout.align = layout.align.max(align);
            layout.size = aligned(layout.size, align);
            layout.slots.push(AsyncSlot {
                local: local.id,
                offset: layout.size,
                ty: local.ty,
                indirect,
            });
            layout.size += u64::from(size.max(1));
        }
        for local in heap {
            layout.flags.push((*local, layout.size));
            layout.size += 1;
        }
        layout.size = aligned(layout.size, layout.align);
        self.async_layout = Some(layout);
    }
    pub(super) fn emit_async_slot_addresses(&mut self) {
        let layout = self.async_layout.clone().expect("async slots");
        for slot in &layout.slots {
            let _ = writeln!(
                self.body,
                "  %l{} = getelementptr i8, ptr %async_frame, i64 {}",
                slot.local, slot.offset
            );
            let align = if slot.indirect {
                8
            } else {
                self.layout_of(slot.ty).1.max(1)
            };
            self.local_align.insert(slot.local, align);
        }
        for (local, offset) in layout.flags {
            let name = format!("%async_free_{local}");
            let _ = writeln!(
                self.body,
                "  {name} = getelementptr i8, ptr %async_frame, i64 {offset}"
            );
            self.heap_block_free_flags.insert(local, name);
        }
        if let Some(offset) = layout.env.filter(|_| self.async_mode.is_some()) {
            let _ = writeln!(
                self.body,
                "  %async_env = getelementptr i8, ptr %async_frame, i64 {offset}
  %env = load ptr, ptr %async_env, align 8"
            );
        }
    }
    pub(super) fn emit_async_env_release(&mut self) {
        if let Some(env) = self.current_env.clone() {
            let _ = writeln!(self.body, "  call void @tn_dealloc(ptr {env})");
        }
    }
    pub(super) fn emit_async_dispatch(&mut self, body: &MirBody) {
        let mut states = Vec::new();
        for block in &body.blocks {
            if let Terminator::AsyncSuspend {
                resume,
                cleanup,
                initial,
            } = block.term
            {
                let id = if initial { 0 } else { cleanup as u64 + 1 };
                let target = if self.async_mode == Some(AsyncMode::Destroy) {
                    cleanup
                } else {
                    resume
                };
                states.push((id, target));
            }
        }
        let _ = writeln!(
            self.body,
            "  %async_pc = load i64, ptr %async_frame, align 8"
        );
        if self.async_mode == Some(AsyncMode::Destroy) {
            self.body.push_str(
                "  %async_unfinished = icmp eq i64 %async_mode, 0
  br i1 %async_unfinished, label %async_dispatch, label %async_complete
async_complete:
  %async_kept = icmp eq i64 %async_mode, 1
  br i1 %async_kept, label %async_drop_result, label %async_destroy_done
async_drop_result:
",
            );
            let borrowed = body
                .async_task
                .and_then(|task| ty::task_output_info(self.cx, self.tables, task))
                .is_some_and(|output| {
                    matches!(output.access, Some(ast::Access::Read | ast::Access::Write))
                });
            if !borrowed {
                self.emit_drop_value(body.ret, "%async_output", 0);
            }
            self.body
                .push_str("  br label %async_destroy_done\nasync_destroy_done:\n");
            self.emit_async_env_release();
            self.body.push_str(
                "  ret void
async_dispatch:
",
            );
        }
        self.body.push_str(
            "  switch i64 %async_pc, label %async_bad_state [
",
        );
        for (id, target) in states {
            let _ = writeln!(self.body, "    i64 {id}, label %bb{target}");
        }
        self.body.push_str(
            "  ]
async_bad_state:
  call void @llvm.trap()
  unreachable
",
        );
    }
    pub(super) fn emit_async_constructor(&mut self, body: &MirBody, layout: &AsyncLayout) {
        let task_ty = body.async_task.expect("async task type");
        let task = self.llvm_type(task_ty);
        let (output_size, output_align) = self.layout_of(body.ret);
        let name = &body.name;
        let spec = async_symbol(name, "spec");
        let trace = async_symbol(name, "trace");
        let output_trace = async_symbol(name, "output_trace");
        let data_desc = async_symbol(name, "data_desc");
        let output_desc = async_symbol(name, "output_desc");
        let resume = async_symbol(name, "resume");
        let destroy = async_symbol(name, "destroy");
        self.temp = 0;
        let mut params = Vec::new();
        if body.has_env {
            params.push("ptr %env".to_string());
        }
        for (i, local) in body.locals.iter().take(body.arg_count).enumerate() {
            let ty = if self.is_indirect_param(local) {
                "ptr".into()
            } else {
                self.llvm_type(local.ty)
            };
            params.push(format!("{ty} %a{i}"));
        }
        let _ = writeln!(
            self.body,
            "define {task} @{name}({}) {{
entry:
  %async_handle = call i64 @tn_async_new(ptr @{spec})
  %async_frame = call ptr @tn_async_data(i64 %async_handle)",
            params.join(", ")
        );
        self.async_layout = Some(layout.clone());
        self.current_closure = body.closure;
        self.capture_tys = body.capture_tys.clone();
        self.current_env = body.has_env.then(|| "%env".to_string());
        self.emit_async_slot_addresses();
        if let Some(offset) = layout.env {
            let _ = writeln!(
                self.body,
                "  %async_env_store = getelementptr i8, ptr %async_frame, i64 {offset}
  store ptr %env, ptr %async_env_store, align 8"
            );
        }
        for (i, local) in body.locals.iter().take(body.arg_count).enumerate() {
            let ty = if self.is_indirect_param(local) {
                "ptr".into()
            } else {
                self.llvm_type(local.ty)
            };
            let align = self.local_access_align(local.id);
            let _ = writeln!(self.body, "  store {ty} %a{i}, ptr %l{}{align}", local.id);
        }
        // Only elaborated entry initialization executes during cold construction.
        for stmt in &body.blocks[body.entry as usize].stmts {
            self.emit_stmt(stmt);
        }
        let _ = writeln!(
            self.body,
            "  %async_pointer = inttoptr i64 %async_handle to ptr
  %async_task = insertvalue {task} zeroinitializer, ptr %async_pointer, 0
  ret {task} %async_task
}}
"
        );
        self.temp = 0;
        let _ = writeln!(
            self.body,
            "define internal void @{trace}(ptr %async_frame, i64 %size, ptr %marker) {{
entry:"
        );
        for slot in &layout.slots {
            let ptr = self.fresh();
            let _ = writeln!(
                self.body,
                "  {ptr} = getelementptr i8, ptr %async_frame, i64 {}",
                slot.offset
            );
            if slot.indirect {
                let _ = writeln!(self.body, "  call void %marker(ptr {ptr})");
            } else {
                self.emit_trace_value(slot.ty, &ptr, 0);
            }
        }
        if let Some(offset) = layout.env {
            let ptr = self.fresh();
            let _ = writeln!(
                self.body,
                "  {ptr} = getelementptr i8, ptr %async_frame, i64 {offset}
  call void %marker(ptr {ptr})"
            );
        }
        self.body.push_str(
            "  ret void
}

",
        );
        self.temp = 0;
        let _ = writeln!(
            self.body,
            "define internal void @{output_trace}(ptr %value, i64 %size, ptr %marker) {{
entry:"
        );
        self.emit_trace_value(body.ret, "%value", 0);
        self.body.push_str(
            "  ret void
}

",
        );
        self.globals.push(format!("@{data_desc} = private constant {{i64,i64,ptr,ptr}} {{i64 {},i64 {},ptr @{trace},ptr null}}\n",layout.size,layout.align));
        self.globals.push(format!("@{output_desc} = private constant {{i64,i64,ptr,ptr}} {{i64 {output_size},i64 {output_align},ptr @{output_trace},ptr null}}\n"));
        self.globals.push(format!("@{spec} = private constant {{i64,i64,i64,i64,ptr,ptr,ptr,ptr}} {{i64 {},i64 {},i64 {output_size},i64 {output_align},ptr @{data_desc},ptr @{output_desc},ptr @{resume},ptr @{destroy}}}\n",layout.size,layout.align));
        self.async_layout = None;
        self.current_env = None;
        self.current_closure = None;
        self.capture_tys.clear();
    }
    pub(super) fn async_handle(&mut self, task: &Operand) -> String {
        let ty = self.operand_ty(task);
        let ty = self.llvm_type(ty);
        let value = self.operand(task);
        let ptr = self.fresh();
        let h = self.fresh();
        let _ = writeln!(
            self.body,
            "  {ptr} = extractvalue {ty} {value}, 0
  {h} = ptrtoint ptr {ptr} to i64"
        );
        h
    }
    pub(super) fn async_take_value(&mut self, task: &Operand, ty: TyId, drive: bool) -> String {
        let h = self.async_handle(task);
        if drive {
            let _ = writeln!(self.body, "  call void @tn_async_run(i64 {h})");
        }
        let ptr = self.fresh();
        let _ = writeln!(self.body, "  {ptr} = call ptr @tn_async_take(i64 {h})");
        let llvm = self.llvm_type(ty);
        if llvm == "void" {
            let _ = writeln!(self.body, "  call void @tn_async_release(i64 {h})");
            return "zeroinitializer".into();
        }
        let value = self.fresh();
        let align = self.layout_of(ty).1.max(1);
        let _ = writeln!(
            self.body,
            "  {value} = load {llvm}, ptr {ptr}, align {align}"
        );
        // TAKEN destruction invokes no user Drop or collector safepoint. The
        // result has been moved out before roots and frame storage are released.
        let _ = writeln!(self.body, "  call void @tn_async_release(i64 {h})");
        value
    }
}
