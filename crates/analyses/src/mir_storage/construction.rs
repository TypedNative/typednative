//! Candidate planning only: these facts do not authorize a return-slot ABI.
use mir::{LocalId, Mir, MirBody, Operand, Rvalue, Stmt, Terminator};
use resolve::DefTable;
use span::SourceMap;
use ty::CheckResult;

pub mod destination;
pub mod receipt;
pub mod transport;

#[derive(Debug)]
pub struct PodField {
    pub local: LocalId,
    pub field: usize,
}
#[derive(Debug)]
pub struct Candidate {
    /// Ephemeral evidence for this exact MIR; consumers must invalidate on mutation.
    pub generation: u64,
    pub caller: mir::BodyKey,
    pub callee: mir::BodyKey,
    pub destination: LocalId,
    pub returned_local: LocalId,
    pub fields: Vec<PodField>,
    /// Resource-bearing source locals must retain the original initialization,
    /// ownership transfer and stack/register root behavior; never coalesce them.
    pub source_owners: Vec<LocalId>,
}
fn local(op: &Operand) -> Option<LocalId> {
    match op {
        Operand::Copy(id) | Operand::Move(id) => Some(*id),
        _ => None,
    }
}

/// Inspect typed MIR before storage/drop rewriting. Caller freshness and the
/// existing source-aware owner factory fence must both hold. Roots, cleanup
/// commit timing, ABI/cache/debug compatibility remain consumer obligations.
pub fn candidate(
    mir: &Mir,
    caller: &MirBody,
    point: (u32, usize),
    check: &CheckResult,
    defs: &DefTable,
    sources: &SourceMap,
) -> Option<Candidate> {
    if !crate::fresh_result::call_result_lifetime(caller, point.0, point.1) {
        return None;
    }
    let Stmt::Assign(destination, Rvalue::Call { def, name, ty, .. }) =
        &caller.blocks[point.0 as usize].stmts[point.1]
    else {
        return None;
    };
    let mut bodies = mir
        .bodies
        .iter()
        .filter(|b| b.owner == *def && b.name == *name);
    let callee = bodies.next()?;
    if bodies.next().is_some()
        || callee.locals.iter().any(|local| {
            local.storage.is_some() || local.align.is_some() || local.parallel.is_some()
        })
        || check.cx.resolve(*ty) != check.cx.resolve(callee.ret)
        || check.cx.resolve(caller.locals[*destination as usize].ty) != check.cx.resolve(callee.ret)
        || !(super::owner_return::Context { defs, sources }).eligible_body(mir, callee, check)
    {
        return None;
    }
    let (size, _) = ty::layout::size_align(&check.tables, &check.cx, callee.ret);
    if size > 64 * 1024 {
        return None;
    }
    let mut returned = None;
    for (id, block) in callee.blocks.iter().enumerate() {
        if let Terminator::Return(op) = &block.term {
            if returned.is_some() {
                return None;
            }
            returned = Some((id, local(op.as_ref()?)?));
        }
    }
    let (return_block, returned_local) = returned?;
    let writes: Vec<_> = callee
        .blocks
        .iter()
        .enumerate()
        .flat_map(|(b, block)| {
            block
                .stmts
                .iter()
                .enumerate()
                .filter_map(move |(i, s)| match s {
                    Stmt::Assign(id, v) if *id == returned_local => Some((b, i, v)),
                    _ => None,
                })
        })
        .collect();
    if writes.len() != 1 {
        return None;
    }
    let (block, constructor, Rvalue::StructCtor { args, ty, .. }) = writes[0] else {
        return None;
    };
    if !crate::fresh_result::first_assignment_initialization(callee, block as u32, constructor) {
        return None;
    }
    // No entry-to-return path may bypass construction of the result.
    let mut seen = std::collections::HashSet::new();
    let mut work = vec![callee.entry];
    while let Some(id) = work.pop() {
        if id as usize == block || !seen.insert(id) {
            continue;
        }
        if id as usize == return_block {
            return None;
        }
        work.extend(crate::cfg::successors(&callee.blocks[id as usize]));
    }
    if check.cx.resolve(*ty) != check.cx.resolve(callee.ret) {
        return None;
    }
    let mut fields = Vec::new();
    for (field, op) in args.iter().enumerate() {
        let Some(id) = local(op) else {
            continue;
        };
        let decl = callee.locals.get(id as usize)?;
        if !super::array_copy::eligible_type(check, decl.ty) {
            continue;
        }
        let definitions: Vec<_> = callee
            .blocks
            .iter()
            .enumerate()
            .flat_map(|(b, bb)| {
                bb.stmts
                    .iter()
                    .enumerate()
                    .filter_map(move |(i, s)| match s {
                        Stmt::Assign(dst, v) if *dst == id => Some((b, i, v)),
                        _ => None,
                    })
            })
            .collect();
        if definitions.len() != 1 {
            continue;
        }
        let (b, i, Rvalue::ArrayRepeat { .. }) = definitions[0] else {
            continue;
        };
        if b != block || i >= constructor {
            continue;
        }
        let uses = callee
            .blocks
            .iter()
            .flat_map(|bb| &bb.stmts)
            .map(|s| {
                mir::walk::stmt_operands(s)
                    .iter()
                    .filter(|op| local(op) == Some(id))
                    .count()
            })
            .sum::<usize>();
        let terminal_use = callee.blocks.iter().any(|bb| match &bb.term {
            Terminator::Return(Some(op)) | Terminator::Branch { cond: op, .. } => {
                local(op) == Some(id)
            }
            _ => false,
        });
        if uses == 1 && !terminal_use {
            fields.push(PodField { local: id, field });
        }
    }
    if fields.is_empty() {
        return None;
    }
    let source_owners = callee
        .locals
        .iter()
        .filter(|local| {
            local.id != returned_local
                && ty::needs_drop_of(&check.cx, &check.tables, &check.struct_instances, local.ty)
        })
        .map(|local| local.id)
        .collect();
    Some(Candidate {
        generation: mir.generation,
        caller: caller.key.clone(),
        callee: callee.key.clone(),
        destination: *destination,
        returned_local,
        fields,
        source_owners,
    })
}
