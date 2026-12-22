use super::*;

impl Generator<'_> {
    pub(crate) fn configure_slots(&mut self, body: &MirBody) {
        self.slot_calls.clear();
        self.slot_aliases.clear();
        if let Some(index) = self.slot_clone {
            let slot = &self.owner_slots[index];
            self.slot_aliases.insert(slot.returned, "%owner_out".into());
            for (field, target) in slot.fields.iter().enumerate() {
                if let Some(local) = target.source {
                    self.slot_aliases
                        .insert(local, format!("%owner_field{field}"));
                }
            }
        } else {
            for (index, slot) in self.owner_slots.iter().enumerate() {
                if slot.caller == body.key {
                    self.slot_calls.insert(slot.destination, index);
                }
            }
        }
    }
    pub(crate) fn emit_slot_aliases(&mut self) {
        if let Some(index) = self.slot_clone {
            for (field, target) in self.owner_slots[index].fields.iter().enumerate() {
                if target.source.is_some() {
                    let _ = writeln!(
                        self.body,
                        "  %owner_field{field} = getelementptr i8, ptr %owner_out, i64 {}",
                        target.offset
                    );
                }
            }
        }
    }
    pub(crate) fn emit_slot_assignment(&mut self, local: LocalId, value: &Rvalue) -> bool {
        if let (Some(index), Rvalue::Call { def, args, .. }) =
            (self.slot_calls.get(&local).copied(), value)
        {
            let slot = self.owner_slots[index].clone();
            let pointer = self.addr_of(&Operand::Copy(local));
            let mut args = self.call_args(*def, args);
            args.insert(0, format!("ptr align {} {pointer}", slot.align));
            let _ = writeln!(
                self.body,
                "  call void @tn_i4_slot_v1_{}({})",
                slot.name,
                args.join(", ")
            );
            return true;
        }
        let Some(index) = self.slot_clone else {
            return false;
        };
        let slot = self.owner_slots[index].clone();
        let Rvalue::StructCtor { args, .. } = value else {
            return false;
        };
        if local != slot.returned {
            return false;
        }
        for (target, arg) in slot.fields.iter().zip(args) {
            if target.source.is_some() {
                continue;
            }
            let value = self.operand(arg);
            let ty = self.llvm_type(target.ty);
            let ptr = self.fresh();
            let _ = writeln!(
                self.body,
                "  {ptr} = getelementptr i8, ptr %owner_out, i64 {}",
                target.offset
            );
            let _ = writeln!(
                self.body,
                "  store {ty} {value}, ptr {ptr}, align {}",
                target.align
            );
        }
        true
    }
}
