//! Guarded loop copies; the original MIR path and its traps remain intact.
use super::*;
impl Generator<'_> {
    pub(crate) fn configure_scalar_clones(&mut self, mir: &Mir) {
        for plan in self.dynamic_loops {
            if plan.scalar_calls.is_empty() || self.scalar_names.contains_key(&plan.body) {
                continue;
            }
            let Some(body) = mir.bodies.iter().find(|b| b.key == plan.body) else {
                continue;
            };
            let base = format!("tn_dlv_scalar_v1_{}", body.name);
            let mut name = base.clone();
            let mut suffix = 0;
            while mir.bodies.iter().any(|b| b.name == name)
                || self.scalar_names.values().any(|n| *n == name)
                || self.tables.public_members.values().any(|p| p.name == name)
                || self.tables.extern_fns.values().any(|p| p.symbol == name)
                || [&self.header, &self.body]
                    .iter()
                    .any(|s| s.contains(&format!("@{name}")))
                || self.globals.iter().any(|s| s.contains(&format!("@{name}")))
            {
                suffix += 1;
                name = format!("{base}_{suffix}");
            }
            for (caller, block, statement) in &plan.scalar_calls {
                self.scalar_routes
                    .entry(caller.clone())
                    .or_default()
                    .insert(
                        (*block, *statement),
                        ScalarRoute {
                            owner: body.owner,
                            original: body.name.clone(),
                            target: name.clone(),
                        },
                    );
            }
            self.scalar_names.insert(plan.body.clone(), name);
        }
    }

    pub(crate) fn scalar_target(
        &self,
        block: BlockId,
        statement: usize,
        stmt: &Stmt,
    ) -> Option<String> {
        if self.scalar_clone.is_some() || self.active_dynamic.is_some() {
            return None;
        }
        let Stmt::Assign(_, Rvalue::Call { def, name, .. }) = stmt else {
            return None;
        };
        let route = self
            .scalar_routes
            .get(self.bounds_body.as_ref()?)?
            .get(&(block, statement))?;
        (route.owner == *def && route.original == *name).then(|| route.target.clone())
    }

    pub(crate) fn dynamic_label(&self, block: BlockId) -> String {
        if let Some(i) = self.active_dynamic {
            if self.dynamic_loops[i].blocks.contains(&block) {
                return format!("dlv{i}_bb{block}");
            }
        }
        format!("bb{block}")
    }
    pub(crate) fn dynamic_access(&self, block: BlockId, statement: usize) -> bool {
        self.active_dynamic
            .is_some_and(|i| self.dynamic_loops[i].accesses.contains(&(block, statement)))
    }
    pub(crate) fn emit_dynamic_copies(&mut self, body: &MirBody) {
        let indices: Vec<_> = self
            .dynamic_loops
            .iter()
            .enumerate()
            .filter(|(_, p)| p.body == body.key)
            .map(|(i, _)| i)
            .collect();
        for index in indices {
            if !self.dynamic_snapshots.contains_key(&index) {
                continue;
            }
            self.active_dynamic = Some(index);
            for block in self.dynamic_loops[index].blocks.clone() {
                let label = self.dynamic_label(block);
                let _ = writeln!(self.body, "{label}:");
                self.emit_block(body.owner, block, &body.blocks[block as usize]);
            }
        }
        self.active_dynamic = None;
    }
    fn dynamic_test(&mut self, op: &str, a: &str, b: &str) -> String {
        let v = self.fresh();
        let _ = writeln!(self.body, "  {v} = icmp {op} i64 {a}, {b}");
        v
    }
    fn dynamic_bool(&mut self, op: &str, a: &str, b: &str) -> String {
        let v = self.fresh();
        let _ = writeln!(self.body, "  {v} = {op} i1 {a}, {b}");
        v
    }
    fn dynamic_checked(&mut self, op: &str, a: &str, b: &str) -> (String, String) {
        let name = format!("llvm.u{op}.with.overflow.i64");
        self.intrinsic_decls
            .insert(format!("declare {{ i64, i1 }} @{name}(i64, i64)"));
        let pair = self.fresh();
        let value = self.fresh();
        let overflow = self.fresh();
        let _ = writeln!(
            self.body,
            "  {pair} = call {{ i64, i1 }} @{name}(i64 {a}, i64 {b})"
        );
        let _ = writeln!(
            self.body,
            "  {value} = extractvalue {{ i64, i1 }} {pair}, 0"
        );
        let _ = writeln!(
            self.body,
            "  {overflow} = extractvalue {{ i64, i1 }} {pair}, 1"
        );
        let valid = self.dynamic_bool("xor", &overflow, "true");
        (value, valid)
    }
    fn dynamic_integer_ptr(&mut self, ptr: &str) -> String {
        let v = self.fresh();
        let _ = writeln!(self.body, "  {v} = ptrtoint ptr {ptr} to i64");
        v
    }
    fn dynamic_disjoint(&mut self, a: &(String, String), b: &(String, String)) -> String {
        let before = self.dynamic_test("ule", &a.1, &b.0);
        let after = self.dynamic_test("ule", &b.1, &a.0);
        self.dynamic_bool("or", &before, &after)
    }
    pub(crate) fn emit_dynamic_entry(&mut self, block: BlockId, term: &Terminator) -> bool {
        if self.active_dynamic.is_some() || self.scalar_clone.is_some() {
            return false;
        }
        let Some(index) = self.dynamic_loops.iter().position(|p| {
            Some(&p.body) == self.bounds_body.as_ref()
                && p.preheader == block
                && matches!(term,Terminator::Goto(h) if *h==p.header)
        }) else {
            return false;
        };
        let plan = self.dynamic_loops[index].clone();
        let n = self.operand(&Operand::Copy(plan.bound));
        let nonempty = self.dynamic_test("ne", &n, "0");
        let _ = writeln!(
            self.body,
            "  br i1 {nonempty}, label %dlv{index}_guard, label %bb{}",
            plan.header
        );
        let _ = writeln!(self.body, "dlv{index}_guard:");
        let mut snapshots = HashMap::new();
        snapshots.insert(plan.bound, n.clone());
        let mut ranges = Vec::new();
        let mut headers = Vec::new();
        let mut valid = "true".to_string();
        for b in &plan.buffers {
            let value = self.operand(&Operand::Copy(b.local));
            let ptr = self.fresh();
            let len = self.fresh();
            let _ = writeln!(
                self.body,
                "  {ptr} = extractvalue {{ ptr, i64 }} {value}, 0"
            );
            let _ = writeln!(
                self.body,
                "  {len} = extractvalue {{ ptr, i64 }} {value}, 1"
            );
            snapshots.insert(b.local, value);
            let fits = self.dynamic_test("ule", &n, &len);
            valid = self.dynamic_bool("and", &valid, &fits);
            let (bytes, ok) = self.dynamic_checked("mul", &n, &b.bytes.to_string());
            valid = self.dynamic_bool("and", &valid, &ok);
            let start = self.dynamic_integer_ptr(&ptr);
            let (end, ok) = self.dynamic_checked("add", &start, &bytes);
            valid = self.dynamic_bool("and", &valid, &ok);
            ranges.push((start, end));
            let address = self.addr_of(&Operand::Copy(b.local));
            let start = self.dynamic_integer_ptr(&address);
            let (end, ok) = self.dynamic_checked("add", &start, "16");
            valid = self.dynamic_bool("and", &valid, &ok);
            headers.push((start, end));
        }
        // Also protect the stable bound and controlling local from payload stores.
        for l in [plan.bound, plan.induction] {
            let ptr = self.addr_of(&Operand::Copy(l));
            let start = self.dynamic_integer_ptr(&ptr);
            let (end, ok) = self.dynamic_checked("add", &start, "8");
            valid = self.dynamic_bool("and", &valid, &ok);
            headers.push((start, end));
        }
        for a in 0..ranges.len() {
            for b in a + 1..ranges.len() {
                if plan.buffers[a].write || plan.buffers[b].write {
                    let ok = self.dynamic_disjoint(&ranges[a], &ranges[b]);
                    valid = self.dynamic_bool("and", &valid, &ok);
                }
            }
            if plan.buffers[a].write {
                for header in &headers {
                    let ok = self.dynamic_disjoint(&ranges[a], header);
                    valid = self.dynamic_bool("and", &valid, &ok);
                }
            }
        }
        self.dynamic_snapshots.insert(index, snapshots);
        let _ = writeln!(
            self.body,
            "  br i1 {valid}, label %dlv{index}_bb{}, label %bb{}",
            plan.header, plan.header
        );
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn mir() -> Mir {
        Mir {
            bodies: Vec::new(),
            destructor_glue: HashMap::new(),
            instance_names: HashMap::new(),
            generation: 7,
        }
    }
    #[test]
    fn certificates_reject_stale_generation_and_equal_generation_replay() {
        let a = mir();
        let b = mir();
        let mut plan = DynamicLoop {
            source: &a,
            generation: a.generation,
            body: mir::BodyKey {
                path: "test".into(),
                substs_fp: 0,
            },
            preheader: 0,
            header: 1,
            blocks: vec![1],
            bound: 0,
            induction: 1,
            buffers: Vec::new(),
            accesses: Vec::new(),
            scalar_calls: Vec::new(),
        };
        assert!(plan.is_for(&a));
        assert!(!plan.is_for(&b));
        plan.generation += 1;
        assert!(!plan.is_for(&a));
    }
}
