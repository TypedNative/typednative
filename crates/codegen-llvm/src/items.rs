//! LLVM backend item emission: runtime decls, move/typeinfo/reflection/drop helpers (moved from `lib.rs`).

use super::*;

impl Generator<'_> {
    pub(crate) fn emit_runtime_decls(&mut self) {
        self.header.push_str("declare i64 @tn_async_new(ptr)\ndeclare ptr @tn_async_data(i64)\ndeclare ptr @tn_async_output(i64)\ndeclare i64 @tn_async_step(i64)\ndeclare void @tn_async_run(i64)\ndeclare ptr @tn_async_take(i64)\ndeclare i64 @tn_async_scope_enter()\ndeclare void @tn_async_scope_leave(i64)\ndeclare void @tn_async_spawn(i64)\n");
        self.header
            .push_str("declare void @tn_print_str(ptr, i64) nounwind nosync\n");
        self.header
            .push_str("declare void @tn_print_i32(i32) nounwind nosync\n");
        self.header
            .push_str("declare void @tn_print_i64(i64) nounwind nosync\n");
        self.header
            .push_str("declare void @tn_print_u64(i64) nounwind nosync\n");
        self.header
            .push_str("declare void @tn_print_f64(double) nounwind nosync\n");
        self.header
            .push_str("declare void @tn_print_bool(i8) nounwind nosync\n");
        self.header
            .push_str("declare void @tn_concat_str(ptr, ptr, i64, ptr, i64) nounwind nosync\n");
        self.header
            .push_str("declare void @tn_string_clone(ptr, ptr, i64) nounwind nosync\n");
        self.header
            .push_str("declare i8 @tn_string_eq(ptr, i64, ptr, i64) nounwind nosync\n");
        self.header
            .push_str("declare void @tn_i64_to_str(ptr, i64) nounwind nosync\n");
        self.header
            .push_str("declare void @tn_u64_to_str(ptr, i64) nounwind nosync\n");
        self.header
            .push_str("declare void @tn_bool_to_str(ptr, i8) nounwind nosync\n");
        self.header
            .push_str("declare void @tn_f64_to_str(ptr, double) nounwind nosync\n");
        self.header
            .push_str("declare void @tn_dealloc(ptr) nounwind nosync\n");
        self.header
            .push_str("declare void @tn_drop_desc(ptr) nounwind nosync\n");
        self.header
            .push_str("declare ptr @tn_alloc(i64, i64) nounwind nosync\n");
        self.header
            .push_str("declare ptr @tn_alloc_desc(i64, i64, ptr) nounwind nosync\n");
        self.header
            .push_str("declare void @llvm.memcpy.p0.p0.i64(ptr, ptr, i64, i1 immarg)\n");
        self.header
            .push_str("declare void @llvm.memset.p0.i64(ptr, i8, i64, i1 immarg)\n");
        self.header
            .push_str("declare void @llvm.memmove.p0.p0.i64(ptr, ptr, i64, i1 immarg)\n");
        self.header
            .push_str("declare void @tn_gc_init(ptr) nounwind nosync\n");
        self.header
            .push_str("declare void @tn_process_init(i32, ptr)\n");
        self.header.push_str(
            "declare void @tn_gc_pin(ptr) nounwind\ndeclare void @tn_gc_unpin(ptr) nounwind\n",
        );
        self.header.push_str(
            "declare i32 @tn_public_enter(ptr, ptr)\ndeclare void @tn_public_leave(i32)\ndeclare ptr @tn_public_proxy_new(ptr, ptr, ptr)\ndeclare void @tn_public_drain_leaks()\ndeclare void @tn_public_shutdown()\ndeclare i32 @tn_public_set_policy(i32)\ndeclare i64 @tn_public_pending()\n",
        );
        self.header
            .push_str("declare void @tn_gc_add_root(ptr, i64, ptr) nounwind nosync\n");
        self.header
            .push_str("declare void @tn_region_enter() nounwind nosync\n");
        self.header
            .push_str("declare void @tn_region_exit() nounwind nosync\n");
        self.header
            .push_str("declare void @tn_parallel_region_enter(i64) nounwind nosync\n");
        self.header
            .push_str("declare void @tn_parallel_region_exit() nounwind nosync\n");
        self.header
            .push_str("declare void @tn_parallel_for(i64, i64, ptr) nounwind\n");
        self.header
            .push_str("declare i64 @tn_parallel_current_worker() nounwind nosync\n");
        self.header
            .push_str("declare i64 @tn_cancel_poll() nounwind nosync\n");
        self.header
            .push_str("declare i64 @tn_parallel_workers(i64, i64) nounwind nosync\n");
        self.header
            .push_str("declare void @tn_bounds_fail() noreturn cold nounwind nosync\n");
        // The in-bounds test is part of the module so the optimizer can inline it: a call into
        // the runtime object per indexing was a fixed cost the optimizer could not remove. One
        // unsigned compare covers both `index < 0` and `index >= len`; the failure path is the
        // runtime's, so the message and the abort are unchanged.
        self.header.push_str(
            "define internal void @tn_bounds_check(i64 %index, i64 %len) alwaysinline nounwind nosync {\n\
             entry:\n  %ok = icmp ult i64 %index, %len\n  br i1 %ok, label %in, label %out\n\
             in:\n  ret void\n\
             out:\n  call void @tn_bounds_fail()\n  unreachable\n}\n",
        );
        self.header
            .push_str("declare void @tn_bounds_check_range(i64, i64, i64) nounwind nosync\n");
        // SIMD accesses keep their original check position. Subtraction without overflow flags
        // is defined even for rejected inputs; nonnegative operands and index <= len make the
        // accepted remaining length exact, without the runtime range helper's signed addition.
        self.header.push_str(
            "define internal void @tn_simd_bounds_check_range(i64 %index, i64 %count, i64 %len) alwaysinline nounwind nosync {\n\
             entry:\n\
               %index_ok = icmp sge i64 %index, 0\n\
               %count_ok = icmp sge i64 %count, 0\n\
               %len_ok = icmp sge i64 %len, 0\n\
               %nonnegative_args = and i1 %index_ok, %count_ok\n\
               %nonnegative = and i1 %nonnegative_args, %len_ok\n\
               %start_ok = icmp ule i64 %index, %len\n\
               %remaining = sub i64 %len, %index\n\
               %fits = icmp ule i64 %count, %remaining\n\
               %valid_start = and i1 %nonnegative, %start_ok\n\
               %ok = and i1 %valid_start, %fits\n\
               br i1 %ok, label %in, label %out\n\
             in:\n  ret void\n\
             out:\n  call void @tn_bounds_fail()\n  unreachable\n}\n",
        );
        self.header
            .push_str("declare void @tn_arith_trap(i32) nounwind nosync\n");
        self.header
            .push_str("declare float @tn_sqrt_f32(float) nounwind nosync\n");
        self.header
            .push_str("declare double @tn_sqrt_f64(double) nounwind nosync\n");
        // Phase 52 52B §26 adds `trunc` to the component-wise family.
        for op in [
            "abs", "sin", "cos", "tan", "floor", "ceil", "round", "trunc",
        ] {
            self.header.push_str(&format!(
                "declare float @tn_{op}_f32(float) nounwind nosync\n"
            ));
            self.header.push_str(&format!(
                "declare double @tn_{op}_f64(double) nounwind nosync\n"
            ));
        }
        self.header
            .push_str("declare float @tn_min_f32(float, float) nounwind nosync\n");
        self.header
            .push_str("declare double @tn_min_f64(double, double) nounwind nosync\n");
        self.header
            .push_str("declare float @tn_max_f32(float, float) nounwind nosync\n");
        self.header
            .push_str("declare double @tn_max_f64(double, double) nounwind nosync\n");
    }

    /// Phase 53 §2.15: the exported symbol of every `extern(public)` function is
    /// a boundary thunk around the internal body `tn_f<def>`. It takes the wire
    /// representation of each parameter, validates what the foreign side
    /// produced (a `bool` byte other than 0/1 terminates the process, §2.8/§2.9),
    /// converts to the internal representation, calls the body and converts the
    /// result back. Integer and float scalars are their own wire form.
    /// Field index paths of every `bool` (`None`) and public enum (`Some(def)`)
    /// inside a `@repr(public)` record: the leaves whose inbound bytes need
    /// validating.
    fn public_checked_leaves(
        &self,
        ty: TyId,
        prefix: Vec<usize>,
        out: &mut Vec<(Vec<usize>, Option<resolve::DefId>)>,
    ) {
        let TyKind::Struct(def, _) = self.cx.kind(self.cx.resolve(ty)).clone() else {
            return;
        };
        let Some(fields) = self.tables.struct_fields.get(&def).cloned() else {
            return;
        };
        for (k, (_, _, fty)) in fields.iter().enumerate() {
            let mut path = prefix.clone();
            path.push(k);
            match self.cx.kind(self.cx.resolve(*fty)) {
                TyKind::Bool => out.push((path, None)),
                TyKind::Enum(e, _) => out.push((path, Some(*e))),
                TyKind::Struct(_, _) => self.public_checked_leaves(*fty, path, out),
                _ => {}
            }
        }
    }

    /// LLVM text defining `%{name}` as an `i1` that is true when `value` (of
    /// integer type `llvm`) is not a declared discriminant of the public enum.
    pub(crate) fn public_enum_bad(
        &self,
        def: resolve::DefId,
        llvm: &str,
        value: &str,
        name: &str,
    ) -> String {
        let mut text = String::new();
        let mut any = "false".to_string();
        for (k, v) in self
            .tables
            .public_enum_values
            .get(&def)
            .cloned()
            .unwrap_or_default()
            .iter()
            .enumerate()
        {
            text.push_str(&format!(
                "  %{name}e{k} = icmp eq {llvm} {value}, {v}
"
            ));
            text.push_str(&format!(
                "  %{name}a{k} = or i1 {any}, %{name}e{k}
"
            ));
            any = format!("%{name}a{k}");
        }
        text.push_str(&format!(
            "  %{name} = xor i1 {any}, true
"
        ));
        text
    }

    /// Decodes the wire value at `ptr` (a non-null pointer to its C layout) into
    /// the internal value of `ty`, validating what the foreign side produced: a
    /// `bool` byte, an optional or `Result` tag, an enum discriminant. A present
    /// optional payload and the active `Result` arm are validated; the others are
    /// not looked at. Returns the operand holding the internal value.
    pub(crate) fn wire_decode(&self, t: &mut Thunk, ty: TyId, ptr: &str) -> String {
        let k = t.id();
        let v = format!("%d{k}");
        match self.cx.kind(self.cx.resolve(ty)).clone() {
            TyKind::Bool => {
                t.line(&format!("  {v}b = load i8, ptr {ptr}"));
                t.line(&format!("  {v}x = icmp ugt i8 {v}b, 1"));
                t.trap_if(&format!("{v}x"));
                t.line(&format!("  {v} = icmp ne i8 {v}b, 0"));
            }
            TyKind::Enum(e, _) => {
                let repr = self.llvm_type(ty);
                t.line(&format!("  {v} = load {repr}, ptr {ptr}"));
                let check = self.public_enum_bad(e, &repr, &v, &format!("d{k}x"));
                t.text.push_str(&check);
                t.trap_if(&format!("%d{k}x"));
            }
            TyKind::Struct(_, _) => {
                let record = self.llvm_type(ty);
                let mut leaves = Vec::new();
                self.public_checked_leaves(ty, Vec::new(), &mut leaves);
                for (n, (path, en)) in leaves.iter().enumerate() {
                    let idx: String = path.iter().map(|f| format!(", i32 {f}")).collect();
                    t.line(&format!(
                        "  %d{k}p{n} = getelementptr inbounds {record}, ptr {ptr}, i32 0{idx}"
                    ));
                    if let Some(e) = en {
                        let repr = ty::enum_repr(self.tables, *e)
                            .map(|r| self.llvm_type(r))
                            .unwrap_or_else(|| "i32".to_string());
                        t.line(&format!("  %d{k}v{n} = load {repr}, ptr %d{k}p{n}"));
                        let check = self.public_enum_bad(
                            *e,
                            &repr,
                            &format!("%d{k}v{n}"),
                            &format!("d{k}x{n}"),
                        );
                        t.text.push_str(&check);
                        t.trap_if(&format!("%d{k}x{n}"));
                    } else {
                        t.line(&format!("  %d{k}v{n} = load i8, ptr %d{k}p{n}"));
                        t.line(&format!("  %d{k}x{n} = icmp ugt i8 %d{k}v{n}, 1"));
                        t.trap_if(&format!("%d{k}x{n}"));
                    }
                }
                t.line(&format!("  {v} = load {record}, ptr {ptr}"));
            }
            TyKind::Interface(iface, _) => {
                // The wire pair `{ context*, vtable* }` (section 2.18 item 12,
                // section 2.19 item 5): a vtable this library produced maps back to
                // its internal itable; any other non-null vtable is the host's own,
                // reached through a stack proxy and the foreign itable. A null
                // pointer or a null context is an invalid inbound value.
                t.line(&format!("  {v}c = load ptr, ptr {ptr}"));
                t.line(&format!("  {v}vp = getelementptr i8, ptr {ptr}, i64 8"));
                t.line(&format!("  {v}t = load ptr, ptr {v}vp"));
                let mut it = "null".to_string();
                for (n, global) in self.public_itables_for(iface).iter().enumerate() {
                    let tag = global.trim_start_matches('@');
                    t.line(&format!("  {v}e{n} = icmp eq ptr {v}t, @tn_pvt_{tag}"));
                    t.line(&format!(
                        "  {v}s{n} = select i1 {v}e{n}, ptr {global}, ptr {it}"
                    ));
                    it = format!("{v}s{n}");
                }
                t.line(&format!("  {v}n1 = icmp eq ptr {v}c, null"));
                t.line(&format!("  {v}n2 = icmp eq ptr {v}t, null"));
                t.line(&format!("  {v}bad = or i1 {v}n1, {v}n2"));
                t.trap_if(&format!("{v}bad"));
                t.line(&format!("  {v}k = icmp ne ptr {it}, null"));
                if self.decode_move.get() {
                    // A `move`d interface (section 2.24): a vtable of this library
                    // gives its pin back; the host's own object is held by a managed
                    // proxy `{ context, vtable, flags, release }` that outlives the
                    // call and hands the object back through `release`.
                    let release_slot = self
                        .tables
                        .interfaces
                        .get(&iface)
                        .and_then(|i| i.methods.iter().position(|m| m.name.as_ref() == "release"))
                        .map(|j| j + 1)
                        .unwrap_or(1);
                    let m = t.id();
                    t.line(&format!("  br i1 {v}k, label %mvk{m}, label %mvh{m}"));
                    t.label(&format!("mvh{m}"));
                    t.line(&format!(
                        "  {v}rs = getelementptr ptr, ptr {v}t, i64 {release_slot}"
                    ));
                    t.line(&format!("  {v}rf = load ptr, ptr {v}rs"));
                    t.line(&format!(
                        "  {v}hp = call ptr @tn_public_proxy_new(ptr {v}c, ptr {v}t, ptr {v}rf)"
                    ));
                    t.line(&format!("  br label %mvj{m}"));
                    t.label(&format!("mvk{m}"));
                    t.line(&format!("  call void @tn_gc_unpin(ptr {v}c)"));
                    t.line(&format!("  br label %mvj{m}"));
                    t.label(&format!("mvj{m}"));
                    t.line(&format!(
                        "  {v}d = phi ptr [ {v}hp, %mvh{m} ], [ {v}c, %mvk{m} ]"
                    ));
                } else {
                    // Borrowed: a stack proxy whose flags word is "not owned", so a
                    // `release` call through it does nothing.
                    t.line(&format!("  {v}px = alloca {{ ptr, ptr, i64, ptr }}"));
                    t.line(&format!("  store ptr {v}c, ptr {v}px"));
                    t.line(&format!("  {v}pv = getelementptr i8, ptr {v}px, i64 8"));
                    t.line(&format!("  store ptr {v}t, ptr {v}pv"));
                    t.line(&format!("  {v}pf = getelementptr i8, ptr {v}px, i64 16"));
                    t.line(&format!("  store i64 1, ptr {v}pf"));
                    t.line(&format!("  {v}d = select i1 {v}k, ptr {v}c, ptr {v}px"));
                }
                t.line(&format!(
                    "  {v}i = select i1 {v}k, ptr {it}, ptr @tn_fit_{}",
                    iface.0
                ));
                t.line(&format!(
                    "  {v}a = insertvalue {{ ptr, ptr }} undef, ptr {v}d, 0"
                ));
                t.line(&format!(
                    "  {v} = insertvalue {{ ptr, ptr }} {v}a, ptr {v}i, 1"
                ));
            }
            TyKind::Optional(inner) => {
                let off = self.layout_of(inner).1.max(1);
                let inner_llvm = self.llvm_type(inner);
                let internal = self.llvm_type(ty);
                t.line(&format!("  {v}t = load i8, ptr {ptr}"));
                t.line(&format!("  {v}tb = icmp ugt i8 {v}t, 1"));
                t.trap_if(&format!("{v}tb"));
                t.line(&format!("  {v}p = icmp eq i8 {v}t, 1"));
                let before = t.cur.clone();
                t.line(&format!("  br i1 {v}p, label %d{k}pr, label %d{k}j"));
                t.label(&format!("d{k}pr"));
                t.line(&format!("  {v}vp = getelementptr i8, ptr {ptr}, i64 {off}"));
                let val = self.wire_decode(t, inner, &format!("{v}vp"));
                let after = t.cur.clone();
                t.line(&format!("  br label %d{k}j"));
                t.label(&format!("d{k}j"));
                t.line(&format!(
                    "  {v}v = phi {inner_llvm} [ undef, %{before} ], [ {val}, %{after} ]"
                ));
                t.line(&format!(
                    "  {v}a = insertvalue {internal} undef, i1 {v}p, 0"
                ));
                t.line(&format!(
                    "  {v} = insertvalue {internal} {v}a, {inner_llvm} {v}v, 1"
                ));
            }
            TyKind::Result(ok, err) => {
                let is_unit = |g: &Self, ty: TyId| {
                    matches!(g.cx.kind(g.cx.resolve(ty)), TyKind::Unit | TyKind::Never)
                };
                let off = [ok, err]
                    .iter()
                    .filter(|p| !is_unit(self, **p))
                    .map(|p| self.layout_of(*p).1)
                    .max()
                    .unwrap_or(1)
                    .max(1);
                let internal = self.llvm_type(ty);
                t.line(&format!("  {v}t = load i8, ptr {ptr}"));
                t.line(&format!("  {v}tb = icmp ugt i8 {v}t, 1"));
                t.trap_if(&format!("{v}tb"));
                t.line(&format!("  {v}ok = icmp eq i8 {v}t, 0"));
                t.line(&format!("  br i1 {v}ok, label %d{k}o, label %d{k}e"));
                let mut arms = Vec::new();
                for (label, payload) in [("o", ok), ("e", err)] {
                    t.label(&format!("d{k}{label}"));
                    let val = if is_unit(self, payload) {
                        None
                    } else {
                        t.line(&format!(
                            "  {v}{label}p = getelementptr i8, ptr {ptr}, i64 {off}"
                        ));
                        Some(self.wire_decode(t, payload, &format!("{v}{label}p")))
                    };
                    arms.push((t.cur.clone(), val));
                    t.line(&format!("  br label %d{k}j"));
                }
                t.label(&format!("d{k}j"));
                let mut fields = Vec::new();
                for (n, payload) in [ok, err].iter().enumerate() {
                    let pty = self.result_payload_type(*payload);
                    if let Some(val) = &arms[n].1 {
                        let other = &arms[1 - n].0;
                        t.line(&format!(
                            "  {v}f{n} = phi {pty} [ {val}, %{} ], [ undef, %{other} ]",
                            arms[n].0
                        ));
                        fields.push(format!("{pty} {v}f{n}"));
                    } else {
                        fields.push(format!("{pty} 0"));
                    }
                }
                t.line(&format!(
                    "  {v}a = insertvalue {internal} undef, i1 {v}ok, 0"
                ));
                t.line(&format!(
                    "  {v}b = insertvalue {internal} {v}a, {}, 1",
                    fields[0]
                ));
                t.line(&format!(
                    "  {v} = insertvalue {internal} {v}b, {}, 2",
                    fields[1]
                ));
            }
            _ => {
                let llvm = self.llvm_type(ty);
                t.line(&format!("  {v} = load {llvm}, ptr {ptr}"));
            }
        }
        v
    }

    /// Encodes the internal value `val` of `ty` into the wire layout at `ptr`.
    pub(crate) fn wire_encode(&self, t: &mut Thunk, ty: TyId, val: &str, ptr: &str) {
        let k = t.id();
        match self.cx.kind(self.cx.resolve(ty)).clone() {
            TyKind::Bool => {
                t.line(&format!("  %w{k} = zext i1 {val} to i8"));
                t.line(&format!("  store i8 %w{k}, ptr {ptr}"));
            }
            TyKind::Interface(iface, _) => {
                // The wire pair is `{ context*, vtable* }` (section 2.18): pin the
                // object, then select the public vtable that matches the itable.
                t.line(&format!("  %w{k}d = extractvalue {{ ptr, ptr }} {val}, 0"));
                t.line(&format!("  %w{k}i = extractvalue {{ ptr, ptr }} {val}, 1"));
                t.line(&format!("  call void @tn_gc_pin(ptr %w{k}d)"));
                let mut vt = "null".to_string();
                for (n, global) in self.public_itables_for(iface).iter().enumerate() {
                    let tag = global.trim_start_matches('@');
                    t.line(&format!("  %w{k}c{n} = icmp eq ptr %w{k}i, {global}"));
                    t.line(&format!(
                        "  %w{k}s{n} = select i1 %w{k}c{n}, ptr @tn_pvt_{tag}, ptr {vt}"
                    ));
                    vt = format!("%w{k}s{n}");
                }
                t.line(&format!("  store ptr %w{k}d, ptr {ptr}"));
                t.line(&format!("  %w{k}p = getelementptr i8, ptr {ptr}, i64 8"));
                t.line(&format!("  store ptr {vt}, ptr %w{k}p"));
            }
            TyKind::Optional(inner) => {
                let off = self.layout_of(inner).1.max(1);
                let internal = self.llvm_type(ty);
                let inner_llvm = self.llvm_type(inner);
                t.line(&format!("  %w{k}t = extractvalue {internal} {val}, 0"));
                t.line(&format!("  %w{k}v = extractvalue {internal} {val}, 1"));
                t.line(&format!("  %w{k}z = zext i1 %w{k}t to i8"));
                t.line(&format!("  store i8 %w{k}z, ptr {ptr}"));
                t.line(&format!(
                    "  %w{k}p = getelementptr i8, ptr {ptr}, i64 {off}"
                ));
                let _ = inner_llvm;
                if matches!(
                    self.cx.kind(self.cx.resolve(inner)),
                    TyKind::Interface(_, _)
                ) {
                    // An absent interface has no object to pin: encode only when
                    // present.
                    t.line(&format!("  br i1 %w{k}t, label %w{k}y, label %w{k}n"));
                    t.label(&format!("w{k}y"));
                    self.wire_encode(t, inner, &format!("%w{k}v"), &format!("%w{k}p"));
                    t.line(&format!("  br label %w{k}n"));
                    t.label(&format!("w{k}n"));
                } else {
                    self.wire_encode(t, inner, &format!("%w{k}v"), &format!("%w{k}p"));
                }
            }
            TyKind::Result(ok, err) => {
                let is_unit = |g: &Self, ty: TyId| {
                    matches!(g.cx.kind(g.cx.resolve(ty)), TyKind::Unit | TyKind::Never)
                };
                let off = [ok, err]
                    .iter()
                    .filter(|p| !is_unit(self, **p))
                    .map(|p| self.layout_of(*p).1)
                    .max()
                    .unwrap_or(1)
                    .max(1);
                let internal = self.llvm_type(ty);
                // The internal tag is 1 for ok; the wire tag is 0 for ok.
                t.line(&format!("  %w{k}t = extractvalue {internal} {val}, 0"));
                t.line(&format!("  %w{k}x = xor i1 %w{k}t, true"));
                t.line(&format!("  %w{k}z = zext i1 %w{k}x to i8"));
                t.line(&format!("  store i8 %w{k}z, ptr {ptr}"));
                t.line(&format!("  br i1 %w{k}t, label %w{k}o, label %w{k}e"));
                for (label, index, payload) in [("o", 1, ok), ("e", 2, err)] {
                    t.label(&format!("w{k}{label}"));
                    if !is_unit(self, payload) {
                        let pty = self.result_payload_type(payload);
                        t.line(&format!(
                            "  %w{k}{label}v = extractvalue {internal} {val}, {index}"
                        ));
                        t.line(&format!(
                            "  %w{k}{label}p = getelementptr i8, ptr {ptr}, i64 {off}"
                        ));
                        let _ = pty;
                        self.wire_encode(
                            t,
                            payload,
                            &format!("%w{k}{label}v"),
                            &format!("%w{k}{label}p"),
                        );
                    }
                    t.line(&format!("  br label %w{k}j"));
                }
                t.label(&format!("w{k}j"));
            }
            _ => {
                let llvm = self.llvm_type(ty);
                t.line(&format!("  store {llvm} {val}, ptr {ptr}"));
            }
        }
    }

    /// Interfaces that appear in a public signature type, also as the payload of
    /// a `T?` or a `Result`.
    fn collect_public_ifaces(&self, ty: TyId, out: &mut Vec<resolve::DefId>) {
        match self.cx.kind(self.cx.resolve(ty)).clone() {
            TyKind::Interface(d, _) => out.push(d),
            TyKind::Optional(inner) => self.collect_public_ifaces(inner, out),
            TyKind::Result(ok, err) => {
                self.collect_public_ifaces(ok, out);
                self.collect_public_ifaces(err, out);
            }
            _ => {}
        }
    }

    /// Size and alignment of the wire form of `ty` (section 2.15): a `bool` is one
    /// byte, a cell is `{ tag, payload }` with the payload at the alignment of its
    /// widest member, an interface is a pair of pointers.
    pub(crate) fn wire_layout(&self, ty: TyId) -> (u32, u32) {
        let round = |n: u32, a: u32| n.div_ceil(a.max(1)) * a.max(1);
        match self.cx.kind(self.cx.resolve(ty)).clone() {
            TyKind::Bool => (1, 1),
            TyKind::Unit | TyKind::Never => (0, 1),
            TyKind::Interface(_, _) => (16, 8),
            TyKind::Optional(inner) => {
                let (s, a) = self.wire_layout(inner);
                let off = a.max(1);
                (round(off + s, off), off)
            }
            TyKind::Result(ok, err) => {
                let (s1, a1) = self.wire_layout(ok);
                let (s2, a2) = self.wire_layout(err);
                let off = a1.max(a2).max(1);
                (round(off + s1.max(s2), off), off)
            }
            _ => self.layout_of(ty),
        }
    }

    /// Phase 53 section 2.19 item 5 (I3d): for each public interface, the
    /// **foreign itable** `@tn_fit_<iface>`. A host-implemented interface reaches the
    /// body as `{ proxy*, @tn_fit }` where the proxy holds the host's `{ context*,
    /// vtable* }`; slot `j` converts the internal arguments to the wire form, calls
    /// slot `j + 1` of the host's vtable and validates the result.
    fn emit_foreign_itables(&mut self, ifaces: &[resolve::DefId]) {
        for iface in ifaces {
            let Some(info) = self.tables.interfaces.get(iface).cloned() else {
                continue;
            };
            let mut slots = Vec::new();
            for (j, m) in info.methods.iter().enumerate() {
                let is_cell = |g: &Self, ty: TyId| {
                    matches!(
                        g.cx.kind(g.cx.resolve(ty)),
                        TyKind::Optional(_) | TyKind::Result(_, _) | TyKind::Struct(_, _)
                    )
                };
                let mut t = Thunk::new();
                let mut sig = vec!["ptr %data".to_string()];
                let mut wire_args: Vec<String> = Vec::new();
                if m.name.as_ref() == "release" {
                    // Section 2.24: hand the object back exactly once. Bit 0 of the
                    // proxy's flags word is set by the first release (and is set
                    // from the start on a borrowed proxy, where the library never
                    // owned the object), so a second call does nothing.
                    t.line("  %rfl = getelementptr i8, ptr %data, i64 16");
                    t.line("  %rold = atomicrmw or ptr %rfl, i64 1 seq_cst");
                    t.line("  %rwas = and i64 %rold, 1");
                    t.line("  %rdone = icmp ne i64 %rwas, 0");
                    t.line("  br i1 %rdone, label %rskip, label %rgo");
                    t.text.push_str("rskip:\n  ret void\n");
                    t.label("rgo");
                }
                t.line("  %c = load ptr, ptr %data");
                t.line("  %vtp = getelementptr i8, ptr %data, i64 8");
                t.line("  %vt = load ptr, ptr %vtp");
                t.line(&format!(
                    "  %fp = getelementptr ptr, ptr %vt, i64 {}",
                    j + 1
                ));
                t.line("  %f = load ptr, ptr %fp");
                for (k, a) in m.sig.params.iter().skip(1).enumerate() {
                    let llvm = self.llvm_type(*a);
                    sig.push(format!("{llvm} %a{k}"));
                    if is_cell(self, *a) {
                        let (size, align) = self.wire_layout(*a);
                        t.line(&format!("  %cell{k} = alloca [{size} x i8], align {align}"));
                        self.wire_encode(&mut t, *a, &format!("%a{k}"), &format!("%cell{k}"));
                        wire_args.push(format!("ptr %cell{k}"));
                    } else if matches!(self.cx.kind(self.cx.resolve(*a)), TyKind::Bool) {
                        t.line(&format!("  %w{k} = zext i1 %a{k} to i8"));
                        wire_args.push(format!("i8 %w{k}"));
                    } else {
                        wire_args.push(format!("{llvm} %a{k}"));
                    }
                }
                let ret = m.sig.ret;
                let ret_llvm = self.llvm_type(ret);
                let kind = self.cx.kind(self.cx.resolve(ret)).clone();
                let body_ret;
                if matches!(kind, TyKind::Unit) {
                    body_ret = "void".to_string();
                    t.line(&format!(
                        "  call void %f(ptr %c{})",
                        Self::comma(&wire_args)
                    ));
                    t.line("  ret void");
                } else if is_cell(self, ret) {
                    body_ret = ret_llvm.clone();
                    let (size, align) = self.wire_layout(ret);
                    t.line(&format!("  %out = alloca [{size} x i8], align {align}"));
                    t.line(&format!(
                        "  call void %f(ptr %out, ptr %c{})",
                        Self::comma(&wire_args)
                    ));
                    let val = self.wire_decode(&mut t, ret, "%out");
                    t.line(&format!("  ret {ret_llvm} {val}"));
                } else if matches!(kind, TyKind::Bool) {
                    body_ret = "i1".to_string();
                    t.line(&format!(
                        "  %r = call i8 %f(ptr %c{})",
                        Self::comma(&wire_args)
                    ));
                    t.line("  %bad = icmp ugt i8 %r, 1");
                    t.trap_if("%bad");
                    t.line("  %v = icmp ne i8 %r, 0");
                    t.line("  ret i1 %v");
                } else if let TyKind::Enum(e, _) = kind {
                    body_ret = ret_llvm.clone();
                    t.line(&format!(
                        "  %r = call {ret_llvm} %f(ptr %c{})",
                        Self::comma(&wire_args)
                    ));
                    let check = self.public_enum_bad(e, &ret_llvm, "%r", "bad");
                    t.text.push_str(&check);
                    t.trap_if("%bad");
                    t.line(&format!("  ret {ret_llvm} %r"));
                } else {
                    body_ret = ret_llvm.clone();
                    t.line(&format!(
                        "  %r = call {ret_llvm} %f(ptr %c{})",
                        Self::comma(&wire_args)
                    ));
                    t.line(&format!("  ret {ret_llvm} %r"));
                }
                let name = format!("@tn_fm_{}_{}", iface.0, j);
                let mut text = format!(
                    "define internal {body_ret} {name}({}) {{\nentry:\n  br label %call\n",
                    sig.join(", ")
                );
                text.push_str(&t.text);
                if t.trap {
                    text.push_str("rtrap:\n  call void @tn_arith_trap(i32 3)\n  unreachable\n");
                }
                text.push_str("}\n\n");
                self.body.push_str(&text);
                slots.push(format!("ptr {name}"));
            }
            self.globals.push(format!(
                "@tn_fit_{} = internal constant [{} x ptr] [{}]\n",
                iface.0,
                slots.len(),
                slots.join(", ")
            ));
        }
    }

    fn comma(args: &[String]) -> String {
        args.iter().map(|a| format!(", {a}")).collect()
    }

    /// The distinct itable globals of the class implementers of `iface` (the
    /// objects a public function may hand out as that interface), sorted.
    fn public_itables_for(&self, iface: resolve::DefId) -> Vec<String> {
        let mut out: Vec<String> = self
            .itable_names
            .iter()
            .filter(|((def, i), _)| *i == iface && self.tables.class_layout.contains_key(def))
            .map(|(_, g)| g.clone())
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// Phase 53 section 2.18 items 9-10: emits, for each public interface in a
    /// result position, the shared drop thunk and one read-only public vtable per
    /// itable global: slot 0 unpins `context`, slot `j + 1` is a boundary thunk
    /// that validates its arguments and calls the internal itable's slot `j`.
    fn emit_public_vtables(&mut self, ifaces: &[resolve::DefId]) {
        if ifaces.is_empty() {
            return;
        }
        self.body.push_str(
            "define internal void @tn_pvd(ptr %c) {\n  call void @tn_gc_unpin(ptr %c)\n  ret void\n}\n\n",
        );
        for iface in ifaces {
            let Some(info) = self.tables.interfaces.get(iface).cloned() else {
                continue;
            };
            let n = info.methods.len();
            for global in self.public_itables_for(*iface) {
                let tag = global.trim_start_matches('@').to_string();
                let mut slots = vec!["ptr @tn_pvd".to_string()];
                for (j, m) in info.methods.iter().enumerate() {
                    let args: Vec<TyId> = m.sig.params.iter().skip(1).copied().collect();
                    let is_cell = |g: &Self, ty: TyId| {
                        matches!(
                            g.cx.kind(g.cx.resolve(ty)),
                            TyKind::Optional(_) | TyKind::Result(_, _) | TyKind::Struct(_, _)
                        )
                    };
                    let ret_unit = matches!(self.cx.kind(self.cx.resolve(m.sig.ret)), TyKind::Unit);
                    let ret_bool = matches!(self.cx.kind(self.cx.resolve(m.sig.ret)), TyKind::Bool);
                    let ret_cell = is_cell(self, m.sig.ret);
                    let mut t = Thunk::new();
                    // A cell result goes through a leading out-pointer (rev 22),
                    // then the receiver, then the arguments.
                    let mut wire: Vec<String> = Vec::new();
                    if ret_cell {
                        wire.push("ptr %out".to_string());
                    }
                    wire.push("ptr %ctx".to_string());
                    let mut head = String::from("  %bad = icmp eq ptr %ctx, null\n");
                    let mut checks = vec!["%bad".to_string()];
                    let mut call = vec!["ptr %ctx".to_string()];
                    for (k, a) in args.iter().enumerate() {
                        if is_cell(self, *a) {
                            let internal = self.llvm_type(*a);
                            wire.push(format!("ptr %a{k}"));
                            head.push_str(&format!("  %b{k} = icmp eq ptr %a{k}, null\n"));
                            checks.push(format!("%b{k}"));
                            let val = self.wire_decode(&mut t, *a, &format!("%a{k}"));
                            call.push(format!("{internal} {val}"));
                            continue;
                        }
                        match self.cx.kind(self.cx.resolve(*a)).clone() {
                            TyKind::Bool => {
                                wire.push(format!("i8 %a{k}"));
                                head.push_str(&format!(
                                    "  %b{k} = icmp ugt i8 %a{k}, 1\n  %v{k} = icmp ne i8 %a{k}, 0\n"
                                ));
                                checks.push(format!("%b{k}"));
                                call.push(format!("i1 %v{k}"));
                            }
                            TyKind::Enum(e, _) => {
                                let llvm = self.llvm_type(*a);
                                wire.push(format!("{llvm} %a{k}"));
                                head.push_str(&self.public_enum_bad(
                                    e,
                                    &llvm,
                                    &format!("%a{k}"),
                                    &format!("b{k}"),
                                ));
                                checks.push(format!("%b{k}"));
                                call.push(format!("{llvm} %a{k}"));
                            }
                            _ => {
                                let llvm = self.llvm_type(*a);
                                wire.push(format!("{llvm} %a{k}"));
                                call.push(format!("{llvm} %a{k}"));
                            }
                        }
                    }
                    let ret_llvm = if ret_unit {
                        "void".to_string()
                    } else {
                        self.llvm_type(m.sig.ret)
                    };
                    let wire_ret = if ret_cell {
                        "void".to_string()
                    } else if ret_bool {
                        "i8".to_string()
                    } else {
                        ret_llvm.clone()
                    };
                    let name = format!("@tn_pvm_{tag}_{j}");
                    let mut text = format!(
                        "define internal {wire_ret} {name}({}) {{\nentry:\n{head}",
                        wire.join(", ")
                    );
                    let mut any = checks[0].clone();
                    for (c, chk) in checks.iter().enumerate().skip(1) {
                        text.push_str(&format!("  %any{c} = or i1 {any}, {chk}\n"));
                        any = format!("%any{c}");
                    }
                    text.push_str(&format!(
                        "  br i1 {any}, label %trap, label %call\ntrap:\n  call void @tn_arith_trap(i32 3)\n  unreachable\n"
                    ));
                    t.line(&format!(
                        "  %sp = getelementptr [{n} x ptr], ptr {global}, i64 0, i64 {j}"
                    ));
                    t.line("  %f = load ptr, ptr %sp");
                    if ret_unit {
                        t.line(&format!("  call void %f({})", call.join(", ")));
                        t.line("  ret void");
                    } else {
                        t.line(&format!("  %r = call {ret_llvm} %f({})", call.join(", ")));
                        if ret_cell {
                            self.wire_encode(&mut t, m.sig.ret, "%r", "%out");
                            t.line("  ret void");
                        } else if ret_bool {
                            t.line("  %w = zext i1 %r to i8");
                            t.line("  ret i8 %w");
                        } else {
                            t.line(&format!("  ret {ret_llvm} %r"));
                        }
                    }
                    text.push_str(&bracket_public_entry(&t.text));
                    if t.trap {
                        text.push_str("rtrap:\n  call void @tn_arith_trap(i32 3)\n  unreachable\n");
                    }
                    text.push_str("}\n\n");
                    self.body.push_str(&text);
                    slots.push(format!("ptr {name}"));
                }
                self.globals.push(format!(
                    "@tn_pvt_{tag} = internal constant [{} x ptr] [{}]\n",
                    slots.len(),
                    slots.join(", ")
                ));
            }
        }
    }

    /// Phase 53 I4a (section 2.16 item 1): the one data symbol of a public
    /// library, `tn_public_descriptor_v1`, holding the binary descriptor built
    /// from the same canonical text `tn abi` prints.
    /// `dllexport` for a shared library on a Windows target, where nothing is
    /// exported by default; empty everywhere else.
    fn export_attr(&self) -> &'static str {
        let windows = match &self.triple {
            Some(t) => t.contains("windows"),
            None => cfg!(target_os = "windows"),
        };
        if self.shared && windows {
            " dllexport"
        } else {
            ""
        }
    }

    fn emit_public_descriptor(&mut self) {
        let defs = self.defs;
        let name_of = |def: resolve::DefId| defs.get(def).name.to_string();
        let triple = self
            .triple
            .clone()
            .or_else(|| super::runtime::host_triple_name().map(str::to_string));
        let Ok(manifest) =
            ty::public_manifest::build_manifest(self.cx, self.tables, &name_of, triple.as_deref())
        else {
            return;
        };
        let bytes = manifest.descriptor_bytes();
        let mut lit = String::new();
        for byte in &bytes {
            lit.push_str(&format!("\\{byte:02X}"));
        }
        self.globals.push(format!(
            "@{} ={} constant [{} x i8] c\"{lit}\", align 8
",
            ty::public_manifest::DESCRIPTOR_SYMBOL,
            self.export_attr(),
            bytes.len()
        ));
    }

    pub(crate) fn emit_public_thunks(&mut self, mir: &Mir) {
        let mut publics: Vec<(resolve::DefId, String, Vec<TyId>, TyId)> = self
            .tables
            .extern_fns
            .iter()
            .filter(|(_, info)| info.abi == ast::ExternAbi::Public && !info.is_import)
            .map(|(def, info)| (*def, info.symbol.clone(), info.params.clone(), info.ret))
            .collect();
        publics.sort_by(|a, b| a.1.cmp(&b.1));
        self.emit_public_descriptor();
        // Rev 32: interfaces that cross through a public function pointer need their
        // public vtables (and the boundary thunks in them need the runtime roots) even
        // in a program that declares no public function.
        let mut ptr_ifaces: Vec<resolve::DefId> = Vec::new();
        for body in &mir.bodies {
            for local in &body.locals {
                if let TyKind::Func(sig) = self.cx.kind(self.cx.resolve(local.ty)).clone() {
                    if sig.abi == ty::FunctionAbi::Public {
                        for p in &sig.params {
                            self.collect_public_ifaces(*p, &mut ptr_ifaces);
                        }
                    }
                }
            }
        }
        if publics.is_empty() && !ptr_ifaces.is_empty() {
            let roots = self.storage_root_setup(mir);
            self.body.push_str(&format!(
                "define internal void @tn_public_roots() {{{roots}
  ret void
}}

"
            ));
        }
        if !publics.is_empty() {
            let export = self.export_attr();
            self.body.push_str(&format!(
                "define dso_local{export} void @tn_public_drain_leaks_v1() {{\n  %pe_slot = alloca i8\n  %pe = call i32 @tn_public_enter(ptr %pe_slot, ptr @tn_public_roots)\n  call void @tn_public_drain_leaks()\n  call void @tn_public_leave(i32 %pe)\n  ret void\n}}\n\n"
            ));
            // Section 2.25: shutdown runs host releases, so it enters the runtime like a
            // thunk; the policy switch and the pending count touch only runtime state.
            self.body.push_str(&format!(
                "define dso_local{export} void @tn_public_shutdown_v1() {{\n  %pe_slot = alloca i8\n  %pe = call i32 @tn_public_enter(ptr %pe_slot, ptr @tn_public_roots)\n  call void @tn_public_shutdown()\n  call void @tn_public_leave(i32 %pe)\n  ret void\n}}\n\n\
define dso_local{export} i32 @tn_public_set_policy_v1(i32 %p) {{\n  %r = call i32 @tn_public_set_policy(i32 %p)\n  ret i32 %r\n}}\n\n\
define dso_local{export} i64 @tn_public_pending_v1() {{\n  %r = call i64 @tn_public_pending()\n  ret i64 %r\n}}\n\n"
            ));
            let roots = self.storage_root_setup(mir);
            self.body.push_str(&format!(
                "define internal void @tn_public_roots() {{{roots}\n  ret void\n}}\n\n"
            ));
        }
        let mut ifaces: Vec<resolve::DefId> = Vec::new();
        for (_, _, params, ret) in &publics {
            for ty in params.iter().chain(std::iter::once(ret)) {
                self.collect_public_ifaces(*ty, &mut ifaces);
            }
        }
        ifaces.extend(ptr_ifaces);
        ifaces.sort();
        ifaces.dedup();
        self.emit_public_vtables(&ifaces);
        self.emit_foreign_itables(&ifaces);
        for (def, symbol, params, ret) in publics {
            let Some(body) = mir
                .bodies
                .iter()
                .find(|b| b.owner == def && b.closure.is_none())
            else {
                continue;
            };
            let is_bool = |g: &Self, ty: TyId| matches!(g.cx.kind(g.cx.resolve(ty)), TyKind::Bool);
            let is_cell = |g: &Self, ty: TyId| {
                matches!(
                    g.cx.kind(g.cx.resolve(ty)),
                    TyKind::Optional(_)
                        | TyKind::Result(_, _)
                        | TyKind::Struct(_, _)
                        | TyKind::Interface(_, _)
                )
            };
            let mut wire_params = Vec::new();
            let mut checks = Vec::new();
            let mut call_args = Vec::new();
            let mut prologue = String::new();
            // Cell parameters (`T?`, `Result`, records) arrive by pointer; they
            // are decoded after the null check, inside the `call` block.
            let mut t = Thunk::new();
            for (i, ty) in params.iter().enumerate() {
                let indirect = body
                    .locals
                    .get(i)
                    .map(|l| self.is_indirect_param(l))
                    .unwrap_or(false);
                let is_slice = matches!(self.cx.kind(self.cx.resolve(*ty)), TyKind::Slice(_));
                let is_iface =
                    matches!(self.cx.kind(self.cx.resolve(*ty)), TyKind::Interface(_, _));
                if indirect && !is_slice && !is_iface {
                    wire_params.push(format!("ptr %p{i}"));
                    call_args.push(format!("ptr %p{i}"));
                } else if is_cell(self, *ty) {
                    let internal = self.llvm_type(*ty);
                    wire_params.push(format!("ptr %p{i}"));
                    checks.push(format!("%bad{i}"));
                    prologue.push_str(&format!("  %bad{i} = icmp eq ptr %p{i}, null\n"));
                    let moved = self
                        .tables
                        .fn_sigs
                        .get(&def)
                        .and_then(|sig| sig.param_access.get(i))
                        .is_some_and(|a| *a == ast::Access::Move);
                    self.decode_move.set(moved);
                    let val = self.wire_decode(&mut t, *ty, &format!("%p{i}"));
                    self.decode_move.set(false);
                    if indirect {
                        // A `write` interface is passed to the body by address.
                        t.line(&format!("  %ia{i} = alloca {internal}"));
                        t.line(&format!("  store {internal} {val}, ptr %ia{i}"));
                        call_args.push(format!("ptr %ia{i}"));
                    } else {
                        call_args.push(format!("{internal} {val}"));
                    }
                } else if let TyKind::Slice(_) = self.cx.kind(self.cx.resolve(*ty)) {
                    // (ptr, len: u64) on the wire; a null pointer with a
                    // non-zero length is an invalid inbound value (§2.15 item 2).
                    wire_params.push(format!("ptr %p{i}p"));
                    wire_params.push(format!("i64 %p{i}l"));
                    checks.push(format!("%bad{i}"));
                    let slice = self.llvm_type(*ty);
                    prologue.push_str(&format!(
                        "  %nul{i} = icmp eq ptr %p{i}p, null\n  %nz{i} = icmp ne i64 %p{i}l, 0\n  %bad{i} = and i1 %nul{i}, %nz{i}\n"
                    ));
                    prologue.push_str(&format!(
                        "  %s{i}a = insertvalue {slice} undef, ptr %p{i}p, 0\n  %s{i} = insertvalue {slice} %s{i}a, i64 %p{i}l, 1\n"
                    ));
                    if indirect {
                        // A `write` slice view is passed to the body by address.
                        prologue.push_str(&format!(
                            "  %sa{i} = alloca {slice}
  store {slice} %s{i}, ptr %sa{i}
"
                        ));
                        call_args.push(format!("ptr %sa{i}"));
                    } else {
                        call_args.push(format!("{slice} %s{i}"));
                    }
                } else if let TyKind::Enum(e, _) = self.cx.kind(self.cx.resolve(*ty)).clone() {
                    // The wire value is the enum's integer; only a declared
                    // discriminant is a valid inbound value (§2.15 item 2).
                    let llvm = self.llvm_type(*ty);
                    wire_params.push(format!("{llvm} %p{i}"));
                    checks.push(format!("%bad{i}"));
                    let check =
                        self.public_enum_bad(e, &llvm, &format!("%p{i}"), &format!("bad{i}"));
                    prologue.push_str(&check);
                    call_args.push(format!("{llvm} %p{i}"));
                } else if matches!(
                    self.cx.kind(self.cx.resolve(*ty)),
                    TyKind::Func(sig) if sig.abi == ty::FunctionAbi::Public
                ) {
                    // A public function pointer is never null (section 2.19 item 3).
                    wire_params.push(format!("ptr %p{i}"));
                    checks.push(format!("%bad{i}"));
                    prologue.push_str(&format!(
                        "  %bad{i} = icmp eq ptr %p{i}, null
"
                    ));
                    call_args.push(format!("ptr %p{i}"));
                } else if is_bool(self, *ty) {
                    wire_params.push(format!("i8 %p{i}"));
                    checks.push(format!("%bad{i}"));
                    prologue.push_str(&format!(
                        "  %bad{i} = icmp ugt i8 %p{i}, 1\n  %v{i} = icmp ne i8 %p{i}, 0\n"
                    ));
                    call_args.push(format!("i1 %v{i}"));
                } else {
                    let llvm = self.llvm_type(*ty);
                    wire_params.push(format!("{llvm} %p{i}"));
                    call_args.push(format!("{llvm} %p{i}"));
                }
            }
            let ret_llvm = self.llvm_type(ret);
            let ret_cell = is_cell(self, ret);
            if ret_cell {
                // The result cell is written through a leading out-pointer, so
                // the wire form does not depend on how a target ABI returns
                // small aggregates.
                wire_params.insert(0, "ptr %out".to_string());
            }
            let wire_ret = if ret_cell {
                "void".to_string()
            } else if is_bool(self, ret) {
                "i8".to_string()
            } else {
                ret_llvm.clone()
            };
            let mut head = format!(
                "define dso_local{} {wire_ret} @{symbol}({}){} {{\nentry:\n",
                self.export_attr(),
                wire_params.join(", "),
                self.target_attrs
            );
            head.push_str(&prologue);
            if checks.is_empty() {
                head.push_str("  br label %call\n");
            } else {
                let mut any = checks[0].clone();
                for (n, c) in checks.iter().enumerate().skip(1) {
                    head.push_str(&format!("  %any{n} = or i1 {any}, {c}\n"));
                    any = format!("%any{n}");
                }
                head.push_str(&format!("  br i1 {any}, label %trap, label %call\n"));
                head.push_str("trap:\n  call void @tn_arith_trap(i32 3)\n  unreachable\n");
            }
            if ret_llvm == "void" {
                t.line(&format!(
                    "  call void @tn_f{}({})",
                    def.0,
                    call_args.join(", ")
                ));
                t.line("  ret void");
            } else {
                t.line(&format!(
                    "  %r = call {ret_llvm} @tn_f{}({})",
                    def.0,
                    call_args.join(", ")
                ));
                if ret_cell {
                    self.wire_encode(&mut t, ret, "%r", "%out");
                    t.line("  ret void");
                } else if is_bool(self, ret) {
                    t.line("  %w = zext i1 %r to i8");
                    t.line("  ret i8 %w");
                } else {
                    t.line(&format!("  ret {ret_llvm} %r"));
                }
            }
            let mut text = head;
            text.push_str(&bracket_public_entry(&t.text));
            if t.trap {
                text.push_str("rtrap:\n  call void @tn_arith_trap(i32 3)\n  unreachable\n");
            }
            text.push_str("}\n\n");
            self.body.push_str(&text);
        }
    }

    /// Emits `declare` prototypes for bodyless `extern(ABI)` imports
    /// (Phase 49 §2.2). Calls are already routed through the linker symbol by
    /// MIR; LLVM requires the declaration to resolve the call.
    ///
    /// SPEC-GAP (Phase 49): an `extern(native)` import is declared with the C
    /// ABI here. `extern(native)` is a distinct ABI (§1/§5) whose
    /// `NativeAbiKey`/epoch metadata (E4913/E4914) is not implemented, so a
    /// native import is *not* ABI-verified by this path.
    pub(crate) fn emit_extern_decls(&mut self) {
        let imports: Vec<(String, TyId, Vec<TyId>)> = self
            .tables
            .extern_fns
            .values()
            .filter(|info| {
                info.is_import
                    && !matches!(
                        info.symbol.as_str(),
                        "tn_global_allocator_context"
                            | "tn_global_allocator_itable"
                            | "tn_scope_table_ptr"
                            | "tn_scope_table_len"
                    )
            })
            .map(|info| (info.symbol.clone(), info.ret, info.params.clone()))
            .collect();
        for (symbol, ret, params) in imports {
            let ret = self.llvm_type(ret);
            let params: Vec<String> = params.iter().map(|ty| self.llvm_type(*ty)).collect();
            self.header
                .push_str(&format!("declare {ret} @{symbol}({})\n", params.join(", ")));
        }
    }

    /// Emits `external global` declarations for `extern(ABI) let` foreign
    /// globals (Phase 49 §2.7). The storage is foreign-owned; the declaration
    /// gives the linker the external symbol's type so loads/stores resolve
    /// against the provider rather than internal storage.
    pub(crate) fn emit_extern_global_decls(&mut self) {
        let globals: Vec<(String, TyId)> = self
            .tables
            .extern_globals
            .values()
            .map(|info| (info.symbol.clone(), info.ty))
            .collect();
        for (symbol, ty) in globals {
            let llvm_ty = self.llvm_type(ty);
            let align = self.layout_of(ty).1;
            self.header.push_str(&format!(
                "@{symbol} = external global {llvm_ty}, align {align}\n"
            ));
        }
    }

    /// Collects resolved types needing a generated `tn_move_<T>` helper.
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
            let (size, _) = self.layout_of(*ty);
            self.temp = 0;
            let _ = writeln!(
                self.body,
                "define internal void @tn_move_range_{}(ptr %dst, ptr %src, i64 %bytes) {{",
                ty.0
            );
            self.body.push_str("entry:\n");
            let zero = self.fresh();
            let _ = writeln!(self.body, "  {zero} = icmp eq i64 %bytes, 0");
            let _ = writeln!(
                self.body,
                "  br i1 {zero}, label %tn_rm_done, label %tn_rm_dir"
            );
            // Overlap-safe (memmove semantics): when the destination is above
            // the source, move elements backward.
            self.body.push_str("tn_rm_dir:\n");
            let gt = self.fresh();
            let _ = writeln!(self.body, "  {gt} = icmp ugt ptr %dst, %src");
            let _ = writeln!(
                self.body,
                "  br i1 {gt}, label %tn_rm_bent, label %tn_rm_fent"
            );
            // Forward loop.
            self.body.push_str("tn_rm_fent:\n");
            let fend = self.fresh();
            let _ = writeln!(
                self.body,
                "  {fend} = getelementptr i8, ptr %dst, i64 %bytes"
            );
            self.body.push_str("  br label %tn_rm_fcond\n");
            self.body.push_str("tn_rm_fcond:\n");
            let fd = self.fresh();
            let fs = self.fresh();
            let _ = writeln!(
                self.body,
                "  {fd} = phi ptr [ %dst, %tn_rm_fent ], [ %tn_rm_fdn, %tn_rm_fbody ]"
            );
            let _ = writeln!(
                self.body,
                "  {fs} = phi ptr [ %src, %tn_rm_fent ], [ %tn_rm_fsn, %tn_rm_fbody ]"
            );
            let fcmp = self.fresh();
            let _ = writeln!(self.body, "  {fcmp} = icmp ult ptr {fd}, {fend}");
            let _ = writeln!(
                self.body,
                "  br i1 {fcmp}, label %tn_rm_fbody, label %tn_rm_done"
            );
            self.body.push_str("tn_rm_fbody:\n");
            let _ = writeln!(
                self.body,
                "  call void @tn_move_{}(ptr {fd}, ptr {fs})",
                ty.0
            );
            let _ = writeln!(
                self.body,
                "  %tn_rm_fdn = getelementptr i8, ptr {fd}, i64 {size}"
            );
            let _ = writeln!(
                self.body,
                "  %tn_rm_fsn = getelementptr i8, ptr {fs}, i64 {size}"
            );
            self.body.push_str("  br label %tn_rm_fcond\n");
            // Backward loop.
            self.body.push_str("tn_rm_bent:\n");
            let last = self.fresh();
            let _ = writeln!(self.body, "  {last} = sub i64 %bytes, {size}");
            let bd0 = self.fresh();
            let bs0 = self.fresh();
            let _ = writeln!(
                self.body,
                "  {bd0} = getelementptr i8, ptr %dst, i64 {last}"
            );
            let _ = writeln!(
                self.body,
                "  {bs0} = getelementptr i8, ptr %src, i64 {last}"
            );
            self.body.push_str("  br label %tn_rm_bcond\n");
            self.body.push_str("tn_rm_bcond:\n");
            let bd = self.fresh();
            let bs = self.fresh();
            let _ = writeln!(
                self.body,
                "  {bd} = phi ptr [ {bd0}, %tn_rm_bent ], [ %tn_rm_bdn, %tn_rm_bbody ]"
            );
            let _ = writeln!(
                self.body,
                "  {bs} = phi ptr [ {bs0}, %tn_rm_bent ], [ %tn_rm_bsn, %tn_rm_bbody ]"
            );
            let bcmp = self.fresh();
            let _ = writeln!(self.body, "  {bcmp} = icmp uge ptr {bd}, %dst");
            let _ = writeln!(
                self.body,
                "  br i1 {bcmp}, label %tn_rm_bbody, label %tn_rm_done"
            );
            self.body.push_str("tn_rm_bbody:\n");
            let _ = writeln!(
                self.body,
                "  call void @tn_move_{}(ptr {bd}, ptr {bs})",
                ty.0
            );
            let _ = writeln!(
                self.body,
                "  %tn_rm_bdn = getelementptr i8, ptr {bd}, i64 -{size}"
            );
            let _ = writeln!(
                self.body,
                "  %tn_rm_bsn = getelementptr i8, ptr {bs}, i64 -{size}"
            );
            self.body.push_str("  br label %tn_rm_bcond\n");
            self.body.push_str("tn_rm_done:\n");
            self.body.push_str("  ret void\n}\n\n");
        }
    }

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
            self.temp = 0;
            let _ = writeln!(
                self.body,
                "define internal void @tn_move_{}(ptr %dst, ptr %src) {{",
                ty.0
            );
            self.body.push_str("entry:\n");
            self.emit_move_helper_body(*ty);
            self.body.push_str("  ret void\n}\n\n");
        }
    }

    pub(crate) fn emit_move_helper_body(&mut self, ty: TyId) {
        let resolved = self.cx.resolve(ty);
        match self.cx.kind(resolved).clone() {
            TyKind::Struct(_, _) => {
                let struct_ty = self.llvm_type(resolved);
                let fields =
                    ty::type_fields_of(self.cx, self.tables, self.struct_instances, resolved);
                for (index, (_, field)) in fields.into_iter().enumerate() {
                    let dp = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {dp} = getelementptr {struct_ty}, ptr %dst, i32 0, i32 {index}"
                    );
                    let sp = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {sp} = getelementptr {struct_ty}, ptr %src, i32 0, i32 {index}"
                    );
                    self.emit_move_component(field, &dp, &sp);
                }
            }
            TyKind::Tuple(elems) => {
                let struct_ty = self.llvm_type(resolved);
                for (index, elem) in elems.iter().enumerate() {
                    let dp = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {dp} = getelementptr {struct_ty}, ptr %dst, i32 0, i32 {index}"
                    );
                    let sp = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {sp} = getelementptr {struct_ty}, ptr %src, i32 0, i32 {index}"
                    );
                    self.emit_move_component(*elem, &dp, &sp);
                }
            }
            TyKind::Array(elem, n) => {
                let array_ty = self.llvm_type(resolved);
                let len = self.concrete_array_len(resolved, &n);
                for index in 0..len {
                    let dp = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {dp} = getelementptr {array_ty}, ptr %dst, i64 0, i64 {index}"
                    );
                    let sp = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {sp} = getelementptr {array_ty}, ptr %src, i64 0, i64 {index}"
                    );
                    self.emit_move_component(elem, &dp, &sp);
                }
            }
            TyKind::Optional(inner) => {
                let opt_ty = self.llvm_type(resolved);
                let tag = self.fresh();
                let _ = writeln!(self.body, "  {tag} = load i1, ptr %src");
                let _ = writeln!(self.body, "  store i1 {tag}, ptr %dst");
                let base = self.fresh().trim_start_matches('%').to_string();
                let _ = writeln!(
                    self.body,
                    "  br i1 {tag}, label %omd{base}, label %omc{base}"
                );
                let _ = writeln!(self.body, "omd{base}:");
                let dp = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {dp} = getelementptr {opt_ty}, ptr %dst, i32 0, i32 1"
                );
                let sp = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {sp} = getelementptr {opt_ty}, ptr %src, i32 0, i32 1"
                );
                self.emit_move_component(inner, &dp, &sp);
                let _ = writeln!(self.body, "  br label %omc{base}");
                let _ = writeln!(self.body, "omc{base}:");
            }
            TyKind::Result(ok, err) => {
                let res_ty = self.llvm_type(resolved);
                let tag = self.fresh();
                let _ = writeln!(self.body, "  {tag} = load i1, ptr %src");
                let _ = writeln!(self.body, "  store i1 {tag}, ptr %dst");
                let base = self.fresh().trim_start_matches('%').to_string();
                let _ = writeln!(
                    self.body,
                    "  br i1 {tag}, label %rmd{base}, label %rme{base}"
                );
                let _ = writeln!(self.body, "rmd{base}:");
                let dp = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {dp} = getelementptr {res_ty}, ptr %dst, i32 0, i32 1"
                );
                let sp = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {sp} = getelementptr {res_ty}, ptr %src, i32 0, i32 1"
                );
                self.emit_move_component(ok, &dp, &sp);
                let _ = writeln!(self.body, "  br label %rmc{base}");
                let _ = writeln!(self.body, "rme{base}:");
                let dp = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {dp} = getelementptr {res_ty}, ptr %dst, i32 0, i32 2"
                );
                let sp = self.fresh();
                let _ = writeln!(
                    self.body,
                    "  {sp} = getelementptr {res_ty}, ptr %src, i32 0, i32 2"
                );
                self.emit_move_component(err, &dp, &sp);
                let _ = writeln!(self.body, "  br label %rmc{base}");
                let _ = writeln!(self.body, "rmc{base}:");
            }
            // A user-defined enum moves its tag, then dispatches on it to move
            // the active variant's payload fields at their canonical offsets
            // (G21). Mirrors the drop/trace arms.
            TyKind::Enum(def, substs) => {
                let payloads = ty::enum_payload_tys(self.tables, self.cx, def, &substs);
                let layout = ty::enum_layout(self.tables, self.cx, def, &substs);
                let tag = self.fresh();
                let _ = writeln!(self.body, "  {tag} = load i32, ptr %src");
                let _ = writeln!(self.body, "  store i32 {tag}, ptr %dst");
                if !payloads.is_empty() {
                    let base = self.fresh().trim_start_matches('%').to_string();
                    for (disc, payload) in payloads.iter().enumerate() {
                        let is_last = disc + 1 == payloads.len();
                        let test = self.fresh();
                        let _ = writeln!(self.body, "  {test} = icmp eq i32 {tag}, {disc}");
                        let done = format!("emc{base}");
                        let arm_next = if is_last {
                            done.clone()
                        } else {
                            format!("emt{base}_{disc}")
                        };
                        let _ = writeln!(
                            self.body,
                            "  br i1 {test}, label %emv{base}_{disc}, label %{arm_next}"
                        );
                        let _ = writeln!(self.body, "emv{base}_{disc}:");
                        for (field, ty) in payload.iter().enumerate() {
                            let off = layout.payload_base
                                + layout
                                    .variants
                                    .get(disc)
                                    .and_then(|v| v.field_offsets.get(field).copied())
                                    .unwrap_or(0);
                            let dp = self.fresh();
                            let _ = writeln!(
                                self.body,
                                "  {dp} = getelementptr i8, ptr %dst, i64 {off}"
                            );
                            let sp = self.fresh();
                            let _ = writeln!(
                                self.body,
                                "  {sp} = getelementptr i8, ptr %src, i64 {off}"
                            );
                            self.emit_move_component(*ty, &dp, &sp);
                        }
                        let _ = writeln!(self.body, "  br label %{done}");
                        if !is_last {
                            let _ = writeln!(self.body, "{arm_next}:");
                        }
                    }
                    let _ = writeln!(self.body, "emc{base}:");
                }
            }
            TyKind::Range(inner, _) | TyKind::RangeTo(inner, _) | TyKind::RangeFrom(inner) => {
                let range_ty = self.llvm_type(resolved);
                for index in 0..2 {
                    let dp = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {dp} = getelementptr {range_ty}, ptr %dst, i32 0, i32 {index}"
                    );
                    let sp = self.fresh();
                    let _ = writeln!(
                        self.body,
                        "  {sp} = getelementptr {range_ty}, ptr %src, i32 0, i32 {index}"
                    );
                    self.emit_move_component(inner, &dp, &sp);
                }
            }
            TyKind::Distinct(def) => {
                if let Some(base) = self.tables.distinct_base.get(&def).copied() {
                    let base = self.cx.resolve(base);
                    if self.move_helpers.contains(&base) {
                        let _ = writeln!(
                            self.body,
                            "  call void @tn_move_{}(ptr %dst, ptr %src)",
                            base.0
                        );
                    } else {
                        let (size, _) = self.layout_of(resolved);
                        let _ = writeln!(
                            self.body,
                            "  call void @llvm.memmove.p0.p0.i64(ptr %dst, ptr %src, i64 {size}, i1 false)"
                        );
                    }
                } else {
                    let (size, _) = self.layout_of(resolved);
                    let _ = writeln!(
                        self.body,
                        "  call void @llvm.memmove.p0.p0.i64(ptr %dst, ptr %src, i64 {size}, i1 false)"
                    );
                }
            }
            // An access-qualified pack element is ABI-equal to its inner type;
            // move the wrapped element with its own glue.
            TyKind::PackElement(inner, _) => {
                self.emit_move_component(inner, "%dst", "%src");
            }
            _ => {
                let (size, _) = self.layout_of(resolved);
                let _ = writeln!(
                    self.body,
                    "  call void @llvm.memmove.p0.p0.i64(ptr %dst, ptr %src, i64 {size}, i1 false)"
                );
            }
        }
    }

    /// Moves one inline component: bytewise when trivially relocatable, else a
    /// recursive call to its generated helper.
    pub(crate) fn emit_move_component(&mut self, ty: TyId, dst: &str, src: &str) {
        let resolved = self.cx.resolve(ty);
        let (size, _) = self.layout_of(resolved);
        if ty::derive_relocation_of(self.cx, self.tables, self.struct_instances, resolved)
            .trivially_relocatable
            || !self.move_helpers.contains(&resolved)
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

    /// Collects resolved types whose runtime `TypeInfo` descriptor is requested
    /// (`Rvalue::TypeInfo`, Phase 38). Descriptors are emitted on demand only.
    pub(crate) fn collect_typeinfos(&mut self, mir: &Mir) {
        let mut roots: Vec<TyId> = Vec::new();
        for body in &mir.bodies {
            for block in &body.blocks {
                for stmt in &block.stmts {
                    match stmt {
                        Stmt::Assign(_, Rvalue::TypeInfo { of, .. }) => roots.push(*of),
                        // Phase 52: the box stores the descriptor pointer of its
                        // payload type, and the `is` test compares against the
                        // target's descriptor, so both need an emitted global.
                        Stmt::Assign(_, Rvalue::UnknownCtor { of, .. }) => roots.push(*of),
                        Stmt::Assign(_, Rvalue::Is { value, target, .. }) => {
                            let unknown = match value {
                                Operand::Copy(local) | Operand::Move(local) => {
                                    body.locals.get(*local as usize).is_some_and(|decl| {
                                        matches!(
                                            self.cx.kind(self.cx.resolve(decl.ty)),
                                            TyKind::Unknown
                                        )
                                    })
                                }
                                Operand::Const(_, ty) => {
                                    matches!(self.cx.kind(self.cx.resolve(*ty)), TyKind::Unknown)
                                }
                            };
                            if unknown {
                                roots.push(*target);
                            }
                        }
                        _ => {}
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
            self.temp = 0;
            let _ = writeln!(
                self.body,
                "define internal void @tn_drop_{}(ptr %value) {{",
                ty.0
            );
            self.body.push_str("entry:\n");
            self.emit_drop_value(*ty, "%value", 0);
            self.body.push_str("  ret void\n}\n\n");
        }
    }

    /// Emits the deduplicated compact `@tn_typeinfo_<T>` descriptors (Phase 38).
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
                format!("ptr @tn_move_{}", resolved.0)
            } else {
                "ptr null".to_string()
            };
            let drop_fn = if self.drop_helpers.contains(&resolved) {
                format!("ptr @tn_drop_{}", resolved.0)
            } else {
                "ptr null".to_string()
            };
            self.globals.push(format!(
                "@tn_typeinfo_{} = internal global {{ i64, i64, i64, i64, ptr, ptr }} \
                 {{ i64 {}, i64 {size}, i64 {align}, i64 {flags}, {move_fn}, {drop_fn} }}, align 8\n",
                resolved.0, resolved.0
            ));
        }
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

    /// The `(pointer operand, length)` of a `%tn_string` constant for `bytes`; an empty
    /// string has a null pointer and length 0.
    fn tn_string_value(&mut self, bytes: &[u8]) -> (String, usize) {
        if bytes.is_empty() {
            return ("null".to_string(), 0);
        }
        let (g, len) = self.string_global(bytes);
        (format!("@{g}"), len)
    }

    /// Emits the deduplicated `@tn_reflection_<T>` descriptors (Phase 38): field
    /// names as `%tn_string`s and pointers to the field `tn_typeinfo` globals.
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
                ("ptr null".to_string(), "ptr null".to_string())
            } else {
                let mut elems: Vec<String> = Vec::with_capacity(count);
                for (name, _) in &fields {
                    let (g, len) = self.string_global(name.as_bytes());
                    elems.push(format!("%tn_string {{ ptr @{g}, i64 {len} }}"));
                }
                self.globals.push(format!(
                    "@tn_reflection_names_{} = internal global [{} x %tn_string] [ {} ], align 8\n",
                    resolved.0,
                    count,
                    elems.join(", ")
                ));
                let type_ptrs: Vec<String> = fields
                    .iter()
                    .map(|(_, field_ty)| {
                        format!("ptr @tn_typeinfo_{}", self.cx.resolve(*field_ty).0)
                    })
                    .collect();
                self.globals.push(format!(
                    "@tn_reflection_types_{} = internal global [{} x ptr] [ {} ], align 8\n",
                    resolved.0,
                    count,
                    type_ptrs.join(", ")
                ));
                (
                    format!("ptr @tn_reflection_names_{}", resolved.0),
                    format!("ptr @tn_reflection_types_{}", resolved.0),
                )
            };
            // Phase 38 P38.2.15: the retained attributes, each with its encodable arguments.
            let retained = ty::retained_attrs_of(self.cx, self.tables, resolved);
            let attr_count = retained.len();
            let attrs = if retained.is_empty() {
                "ptr null".to_string()
            } else {
                let mut records: Vec<String> = Vec::with_capacity(attr_count);
                for (k, attr) in retained.iter().enumerate() {
                    let args = if attr.args.is_empty() {
                        "ptr null".to_string()
                    } else {
                        let mut values: Vec<String> = Vec::with_capacity(attr.args.len());
                        for arg in &attr.args {
                            let (np, nl) = self.tn_string_value(arg.name.as_bytes());
                            // The `union { i64; tn_string }` slot is `[2 x i64]`; a string
                            // stores its pointer as an integer constant.
                            let (kind, word) = match &arg.value {
                                ty::RetainedValue::Bool(b) => {
                                    (0, format!("i64 {}, i64 0", i64::from(*b)))
                                }
                                ty::RetainedValue::Int(v) => (1, format!("i64 {v}, i64 0")),
                                ty::RetainedValue::Str(s) => {
                                    let (sp, sl) = self.tn_string_value(s.as_bytes());
                                    (2, format!("i64 ptrtoint (ptr {sp} to i64), i64 {sl}"))
                                }
                            };
                            values.push(format!(
                                "%tn_attr_arg {{ %tn_string {{ ptr {np}, i64 {nl} }}, i64 {kind}, [2 x i64] [{word}] }}"
                            ));
                        }
                        let name = format!("@tn_reflection_args_{}_{k}", resolved.0);
                        self.globals.push(format!(
                            "{name} = internal global [{} x %tn_attr_arg] [ {} ], align 8\n",
                            values.len(),
                            values.join(", ")
                        ));
                        format!("ptr {name}")
                    };
                    let (pp, pl) = self.tn_string_value(attr.path.as_bytes());
                    records.push(format!(
                        "%tn_attribute {{ %tn_string {{ ptr {pp}, i64 {pl} }}, i64 {}, {args} }}",
                        attr.args.len()
                    ));
                }
                self.globals.push(format!(
                    "@tn_reflection_attrs_{} = internal global [{} x %tn_attribute] [ {} ], align 8\n",
                    resolved.0,
                    attr_count,
                    records.join(", ")
                ));
                format!("ptr @tn_reflection_attrs_{}", resolved.0)
            };
            self.globals.push(format!(
                "@tn_reflection_{} = internal global %tn_reflection \
                 {{ i64 {count}, {names}, {types}, i64 {attr_count}, {attrs} }}, align 8\n",
                resolved.0
            ));
        }
    }
}

/// Text of one boundary thunk after the entry block, with the label of the block
/// being written (a `phi` needs its predecessor labels) and fresh-name counter.
pub(crate) struct Thunk {
    pub(crate) text: String,
    cur: String,
    pub(crate) trap: bool,
    n: u32,
}

impl Thunk {
    fn new() -> Self {
        Self::at(0)
    }

    /// A builder whose fresh names start at `base`, so that several of them spliced
    /// into one function body never reuse a name (a call site through a public
    /// function pointer, section 2.19).
    pub(crate) fn at(base: u32) -> Self {
        Thunk {
            text: "call:\n".to_string(),
            cur: "call".to_string(),
            trap: false,
            n: base,
        }
    }

    fn id(&mut self) -> u32 {
        self.n += 1;
        self.n
    }

    fn line(&mut self, text: &str) {
        self.text.push_str(text);
        self.text.push('\n');
    }

    fn label(&mut self, name: &str) {
        self.text.push_str(&format!("{name}:\n"));
        self.cur = name.to_string();
    }

    /// Branches to the shared trap block when `cond` is true, else continues.
    fn trap_if(&mut self, cond: &str) {
        let k = self.id();
        self.line(&format!("  br i1 {cond}, label %rtrap, label %ok{k}"));
        self.trap = true;
        self.label(&format!("ok{k}"));
    }
}

/// Phase 53 section 2.23: a public thunk brackets its call with the runtime
/// entry and exit. The stack base is a local of the thunk frame; the roots
/// function registers the program's global roots on the first entry.
fn bracket_public_entry(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 256);
    for line in text.lines() {
        if line.trim_start().starts_with("ret ") {
            out.push_str("  call void @tn_public_leave(i32 %pe)\n");
        }
        out.push_str(line);
        out.push('\n');
        if line == "call:" {
            out.push_str(
                "  %pe_slot = alloca i8\n  %pe = call i32 @tn_public_enter(ptr %pe_slot, ptr @tn_public_roots)\n",
            );
        }
    }
    out
}
