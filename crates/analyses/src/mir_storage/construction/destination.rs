//! Stack destination requirements; not an emitted-address or ABI certificate.
use super::transport::Relocated;
use mir::{LocalId, Mir, MirBody, Stmt, StorageKind};
use ty::{CheckResult, TyKind};

pub struct FieldRange {
    pub field: usize,
    pub offset: u32,
    pub bytes: u32,
    pub align: u32,
}
pub struct Layout<'a> {
    bytes: u32,
    align: u32,
    fields: Vec<FieldRange>,
    _candidate: &'a Relocated,
}
impl Layout<'_> {
    pub fn bytes(&self) -> u32 {
        self.bytes
    }
    pub fn align(&self) -> u32 {
        self.align
    }
    pub fn fields(&self) -> &[FieldRange] {
        &self.fields
    }
}

pub(super) fn analyze<'a>(
    mir: &Mir,
    check: &CheckResult,
    candidate: &'a Relocated,
) -> Option<Layout<'a>> {
    let plan = candidate.plan();
    if plan.generation != mir.generation {
        return None;
    }
    let caller = mir.bodies.iter().find(|b| b.key == plan.caller)?;
    let callee = mir.bodies.iter().find(|b| b.key == plan.callee)?;
    let decl = caller.locals.get(plan.destination as usize)?;
    if (plan.destination as usize) < caller.arg_count
        || decl.storage.is_some()
        || decl.align.is_some()
        || decl.parallel.is_some()
        || !stack_slot(caller, plan.destination)
        || caller
            .access
            .iter()
            .any(|access| access.local == plan.destination)
    {
        return None;
    }
    // A single Call definition excludes all address-backed local representations
    // selected by LLVM from AccessRef/EnvAddr/GlobalAddr/PlaceFromPtr assignments.
    let definitions: Vec<_> = caller
        .blocks
        .iter()
        .flat_map(|b| &b.stmts)
        .filter(|s| matches!(s,Stmt::Assign(id,_) if *id==plan.destination))
        .collect();
    if definitions.len() != 1
        || !matches!(definitions[0], Stmt::Assign(_, mir::Rvalue::Call { .. }))
    {
        return None;
    }
    let ret = check.cx.resolve(callee.ret);
    if check.cx.resolve(decl.ty) != ret {
        return None;
    }
    let TyKind::Struct(def, _) = check.cx.kind(ret) else {
        return None;
    };
    if check.tables.struct_packed.contains(def) || check.tables.struct_row_major.contains(def) {
        return None;
    }
    let (bytes, align) = ty::layout::emission_size_align(&check.tables, &check.cx, ret).ok()?;
    if bytes == 0 || bytes > 64 * 1024 || !align.is_power_of_two() {
        return None;
    }
    let fields = ty::type_fields_of(&check.cx, &check.tables, &check.struct_instances, ret);
    let types: Vec<_> = fields.iter().map(|f| f.1).collect();
    let mut ranges: Vec<FieldRange> = Vec::new();
    for field in &plan.fields {
        let field_ty = *types.get(field.field)?;
        let source = callee.locals.get(field.local as usize)?;
        if check.cx.resolve(source.ty) != check.cx.resolve(field_ty)
            || !stack_slot(callee, field.local)
        {
            return None;
        }
        let offset =
            ty::layout::struct_field_offset(&check.tables, &check.cx, &types, false, field.field)?;
        let (size, field_align) =
            ty::layout::emission_size_align(&check.tables, &check.cx, field_ty).ok()?;
        if !fits(bytes, align, offset, size, field_align)
            || ranges
                .iter()
                .any(|r| offset < r.offset + r.bytes && r.offset < offset + size)
        {
            return None;
        }
        ranges.push(FieldRange {
            field: field.field,
            offset,
            bytes: size,
            align: field_align,
        });
    }
    Some(Layout {
        bytes,
        align,
        fields: ranges,
        _candidate: candidate,
    })
}

fn fits(bytes: u32, align: u32, offset: u32, size: u32, field_align: u32) -> bool {
    size > 0
        && field_align.is_power_of_two()
        && align.is_power_of_two()
        && align >= field_align
        && offset.is_multiple_of(field_align)
        && offset.checked_add(size).is_some_and(|end| end <= bytes)
}

pub(super) fn stack_slot(body: &MirBody, local: LocalId) -> bool {
    let mut found = false;
    for (block, bb) in body.blocks.iter().enumerate() {
        let mut prefix = true;
        for stmt in &bb.stmts {
            match stmt {
                Stmt::ResolveStorage(id, kind) if *id == local => {
                    if found
                        || !prefix
                        || block as u32 != body.entry
                        || *kind != StorageKind::StackLocal
                    {
                        return false;
                    }
                    found = true;
                }
                Stmt::Alloc { local: id, .. } if *id == local => return false,
                Stmt::ResolveStorage(..) | Stmt::Alloc { .. } | Stmt::Loc(..) | Stmt::Nop => {}
                _ => prefix = false,
            }
        }
    }
    found
        || body
            .locals
            .get(local as usize)
            .is_some_and(|decl| decl.name.starts_with('$'))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounds_and_alignment_are_independent_requirements() {
        assert!(fits(4096, 32, 40, 4048, 8));
        for args in [
            (4096, 4, 40, 4048, 8),
            (4096, 32, 41, 4048, 8),
            (4096, 32, 40, 4057, 8),
            (4096, 32, u32::MAX, 16, 8),
            (4096, 32, 40, 0, 8),
            (4096, 32, 40, 8, 0),
        ] {
            assert!(!fits(args.0, args.1, args.2, args.3, args.4));
        }
    }
    #[test]
    fn storage_must_be_unique_direct_and_in_the_entry_prefix() {
        let mut body = mir::test_support::sample_body();
        assert!(!stack_slot(&body, 0));
        body.locals[0].name = "$t".into();
        assert!(stack_slot(&body, 0));
        body.blocks[0]
            .stmts
            .push(Stmt::ResolveStorage(0, StorageKind::StackLocal));
        assert!(stack_slot(&body, 0));
        body.blocks[0]
            .stmts
            .push(Stmt::ResolveStorage(0, StorageKind::StackLocal));
        assert!(!stack_slot(&body, 0));
        body.blocks[0].stmts = vec![Stmt::ResolveStorage(0, StorageKind::HeapOwned)];
        assert!(!stack_slot(&body, 0));
        body.blocks[0].stmts = vec![
            Stmt::Assign(0, mir::Rvalue::Use(mir::Operand::Copy(0))),
            Stmt::ResolveStorage(0, StorageKind::StackLocal),
        ];
        assert!(!stack_slot(&body, 0));
    }
}
