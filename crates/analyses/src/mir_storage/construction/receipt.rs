//! Exact canonical-pass replay for the opt-in driver path; never persisted.
use mir::{BodyKey, LocalId, Mir, MirBody};
use resolve::DefTable;
use span::SourceMap;
use ty::CheckResult;

pub struct Field {
    pub source: Option<LocalId>,
    pub ty: ty::TyId,
    pub offset: u32,
    pub align: u32,
}
pub struct Slot {
    pub caller: BodyKey,
    pub destination: LocalId,
    pub callee: BodyKey,
    pub name: String,
    pub returned: LocalId,
    pub align: u32,
    pub fields: Vec<Field>,
}
struct Entry {
    slot: Slot,
    caller: String,
    callee: String,
}
pub struct Receipt {
    generation: u64,
    entries: Vec<Entry>,
}

impl Receipt {
    pub fn capture(
        mir: &Mir,
        check: &CheckResult,
        defs: &DefTable,
        sources: &SourceMap,
    ) -> Option<Self> {
        let mut replay = copy_mir(mir);
        let proof = super::transport::prepare(&mut replay, check, defs, sources)?.lower()?;
        let mut entries = Vec::new();
        for (index, candidate) in proof.candidates().iter().enumerate() {
            let Some(layout) = proof.destination(index) else {
                continue;
            };
            let plan = candidate.plan();
            let caller = proof.mir().bodies.iter().find(|b| b.key == plan.caller)?;
            let callee = proof.mir().bodies.iter().find(|b| b.key == plan.callee)?;
            if callee
                .locals
                .iter()
                .take(callee.arg_count)
                .any(|arg| arg.access == hir::HirAccess::Write)
            {
                continue;
            }
            if !super::destination::stack_slot(callee, plan.returned_local) {
                continue;
            }
            let types = ty::type_fields_of(
                &check.cx,
                &check.tables,
                &check.struct_instances,
                callee.ret,
            );
            let tys: Vec<_> = types.iter().map(|f| f.1).collect();
            // First emitter family has no mask/row-major/native memory conversion.
            // Reuse canonical Array provenance instead of recognizing a user name.
            let provenance = super::super::owner_return::Context { defs, sources };
            let scalar = |ty| {
                matches!(
                    check.cx.kind(check.cx.resolve(ty)),
                    ty::TyKind::Int(_)
                        | ty::TyKind::Uint(_)
                        | ty::TyKind::Float(_)
                        | ty::TyKind::Bool
                        | ty::TyKind::Char
                )
            };
            let repeat = |ty| {
                let ty::TyKind::Array(elem, count) = check.cx.kind(check.cx.resolve(ty)) else {
                    return false;
                };
                ty::const_generic::as_usize(count).is_some_and(|n| n > 0)
                    && (scalar(*elem)
                        || matches!(check.cx.kind(check.cx.resolve(*elem)),
                        ty::TyKind::Array(leaf,n) if scalar(*leaf) && ty::const_generic::as_usize(n).is_some_and(|n|n>0)))
            };
            if tys.iter().enumerate().any(|(index, ty)| {
                if plan.fields.iter().any(|field| field.field == index) {
                    !repeat(*ty)
                } else {
                    !scalar(*ty) && provenance.array(check, *ty).is_none()
                }
            }) {
                continue;
            }
            let mut fields = Vec::new();
            for (field, ty) in tys.iter().enumerate() {
                fields.push(Field {
                    source: plan
                        .fields
                        .iter()
                        .find(|f| f.field == field)
                        .map(|f| f.local),
                    ty: *ty,
                    offset: ty::layout::struct_field_offset(
                        &check.tables,
                        &check.cx,
                        &tys,
                        false,
                        field,
                    )?,
                    align: ty::layout::emission_size_align(&check.tables, &check.cx, *ty)
                        .ok()?
                        .1,
                });
            }
            entries.push(Entry {
                slot: Slot {
                    caller: plan.caller.clone(),
                    destination: plan.destination,
                    callee: plan.callee.clone(),
                    name: callee.name.clone(),
                    returned: plan.returned_local,
                    align: layout.align(),
                    fields,
                },
                caller: image(caller),
                callee: image(callee),
            });
        }
        Some(Self {
            generation: proof.mir().generation.wrapping_add(1),
            entries,
        })
    }
    /// Only the single subsequent no-GC pass is allowed, and it must not alter
    /// a candidate body. The immutable borrow binds returned facts to this MIR.
    pub fn validate<'a>(&'a self, mir: &'a Mir) -> Vec<&'a Slot> {
        if mir.generation != self.generation {
            return Vec::new();
        }
        self.entries
            .iter()
            .filter_map(|entry| {
                let caller = unique(mir, &entry.slot.caller)?;
                let callee = unique(mir, &entry.slot.callee)?;
                (image(caller) == entry.caller && image(callee) == entry.callee)
                    .then_some(&entry.slot)
            })
            .collect()
    }
}
fn unique<'a>(mir: &'a Mir, key: &BodyKey) -> Option<&'a MirBody> {
    let mut bodies = mir.bodies.iter().filter(|b| &b.key == key);
    let body = bodies.next()?;
    bodies.next().is_none().then_some(body)
}
fn image(body: &MirBody) -> String {
    // Debug prints every NaN as NaN; retain exact floating payload bits too.
    let mut bits = Vec::new();
    let mut record = |op: &mir::Operand| {
        if let mir::Operand::Const(hir::Const::Float(value), _) = op {
            bits.push(value.to_bits());
        }
    };
    for block in &body.blocks {
        for stmt in &block.stmts {
            for op in mir::walk::stmt_operands(stmt) {
                record(op);
            }
        }
        match &block.term {
            mir::Terminator::Branch { cond, .. } | mir::Terminator::Return(Some(cond)) => {
                record(cond)
            }
            _ => {}
        }
    }
    format!(
        "{:?}{bits:?}",
        (
            &body.owner,
            &body.key,
            &body.name,
            &body.closure,
            &body.capture_tys,
            body.has_env,
            body.ret,
            body.arg_count,
            body.entry,
            &body.access,
            &body.locals,
            &body.blocks
        )
    )
}
fn copy_mir(mir: &Mir) -> Mir {
    Mir {
        generation: mir.generation,
        destructor_glue: mir.destructor_glue.clone(),
        instance_names: mir.instance_names.clone(),
        bodies: mir
            .bodies
            .iter()
            .map(|b| MirBody {
                return_access: None,
                async_task: None,
                owner: b.owner,
                key: b.key.clone(),
                name: b.name.clone(),
                closure: b.closure,
                capture_tys: b.capture_tys.clone(),
                has_env: b.has_env,
                ret: b.ret,
                arg_count: b.arg_count,
                locals: b.locals.clone(),
                access: b.access.clone(),
                blocks: b.blocks.clone(),
                entry: b.entry,
                read_spans: b.read_spans.clone(),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replay_image_distinguishes_nan_payload_bits() {
        let mut body = mir::test_support::sample_body();
        body.blocks[0].stmts.push(mir::Stmt::Assign(
            0,
            mir::Rvalue::Use(mir::Operand::Const(
                hir::Const::Float(f64::from_bits(0x7ff8_0000_0000_0001)),
                ty::TyId(0),
            )),
        ));
        let before = image(&body);
        body.blocks[0].stmts[0] = mir::Stmt::Assign(
            0,
            mir::Rvalue::Use(mir::Operand::Const(
                hir::Const::Float(f64::from_bits(0x7ff8_0000_0000_0002)),
                ty::TyId(0),
            )),
        );
        assert_ne!(before, image(&body));
    }
}
