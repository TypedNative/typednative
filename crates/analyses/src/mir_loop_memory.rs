//! Bounded memory-loop certificates, under Phase 34's existing legality rules.

use super::*;

#[path = "mir_loop_origins.rs"]
mod origins;

#[derive(Debug)]
pub struct MemoryProof {
    pub induction: LocalId,
    pub start: u64,
    pub bound: u64,
    /// Each access has index `induction`, stride one and scalar alignment;
    /// origin, scalar width and length are proven at this statement.
    pub accesses: Vec<MemoryAccess>,
}

#[derive(Debug)]
pub struct MemoryAccess {
    pub base: LocalId,
    pub root: LocalId,
    pub length: u64,
    pub write: bool,
    pub element_bytes: u64,
    pub offset: u64,
}

struct CountedLoop {
    iv: LocalId,
    start: u64,
    bound: u64,
    step: LocalId,
    cond: LocalId,
    taken: BlockId,
    order: Vec<BlockId>,
    dom: Vec<HashSet<BlockId>>,
}

/// Control shape only; the dynamic bound carries no memory-range proof.
pub(super) struct CountedShape {
    pub iv: LocalId,
    pub start: u64,
    pub limit: Operand,
    pub step: LocalId,
    pub cond: LocalId,
    pub taken: BlockId,
    pub order: Vec<BlockId>,
    pub dom: Vec<HashSet<BlockId>>,
}

pub(super) fn scalar_exposed(body: &MirBody, local: LocalId) -> bool {
    origins::exposed_scalar(body, local)
}

pub fn prove(body: &MirBody, lp: &LoopInfo, cx: &ty::TyCtx) -> Option<MemoryProof> {
    prove_with_helpers(body, lp, cx, &helpers::Pointwise::default())
}

pub(super) fn prove_with_helpers(
    body: &MirBody,
    lp: &LoopInfo,
    cx: &ty::TyCtx,
    helpers: &helpers::Pointwise,
) -> Option<MemoryProof> {
    let CountedLoop {
        iv,
        start,
        bound,
        step,
        cond,
        taken,
        order,
        dom,
    } = counted_loop(body, lp, cx)?;
    let kind = |l: LocalId| {
        body.locals
            .iter()
            .find(|d| d.id == l)
            .map(|d| cx.kind(cx.resolve(d.ty)))
    };
    let float = |l| matches!(kind(l), Some(ty::TyKind::Float(_)));
    let numeric = |l| kind(l).is_some_and(|k| numeric_bytes(k, cx).is_some());
    let local = operand_local;
    let statements: Vec<_> = order
        .iter()
        .flat_map(|b| {
            body.blocks[*b as usize]
                .stmts
                .iter()
                .enumerate()
                .map(move |(i, s)| (*b, i, s))
        })
        .collect();
    // Locals and roots are different: whole-array borrows/copies carry their
    // backing roots through the existing flow-sensitive view analysis.
    let arrays: HashSet<_> = body
        .locals
        .iter()
        .filter(|d| origins::element(cx.kind(cx.resolve(d.ty))).is_some())
        .map(|d| d.id)
        .collect();
    let sigs = Default::default();
    let roots = crate::view_roots::analyze_env(
        body,
        &arrays,
        &sigs,
        &[],
        &arrays
            .iter()
            .copied()
            .filter(|l| !matches!(kind(*l), Some(ty::TyKind::OwnedSlice(_))))
            .collect(),
        &HashSet::new(),
        &HashMap::new(),
    );
    if !unexposed_arrays(body, &arrays) {
        return None;
    }

    let mut accesses = Vec::new();
    let mut writes = 0;
    let mut updated = false;
    for (block, index, stmt) in statements {
        let Stmt::Assign(dst, rv) = stmt else {
            // ScopeEnd itself emits no work; numeric temporary cleanup has
            // neither Drop nor a carried resource. Actual Drop stays rejected.
            if matches!(stmt, Stmt::ScopeEnd(l) if numeric(*l)) {
                continue;
            }
            if matches!(
                stmt,
                Stmt::Loc(..)
                    | Stmt::Nop
                    | Stmt::ReadAccess(..)
                    | Stmt::WriteAccess(..)
                    | Stmt::EndAccess(_)
                    | Stmt::ResolveStorage(..)
            ) {
                continue;
            }
            return None;
        };
        if updated {
            return None;
        }
        if *dst == iv {
            updated = true;
            continue;
        }
        let access = match rv {
            Rvalue::Index(base, ix, _) if numeric(*dst) => Some((base, ix, false)),
            Rvalue::IndexSet {
                base,
                index,
                value,
                unchecked: false,
            } if operand_kind(value, body, cx).is_some_and(|k| numeric_bytes(k, cx).is_some()) => {
                Some((base, index, true))
            }
            Rvalue::Binary(ast::BinOp::Add, _, _) if *dst == step => None,
            Rvalue::Binary(ast::BinOp::Lt, _, _) if *dst == cond => None,
            Rvalue::Binary(ast::BinOp::Add | ast::BinOp::Sub | ast::BinOp::Mul, a, b)
                if float(*dst) && operand_float(a, body, cx) && operand_float(b, body, cx) =>
            {
                None
            }
            Rvalue::Use(o)
                if !arrays.contains(dst) && !local(o).is_some_and(|l| arrays.contains(&l)) =>
            {
                None
            }
            Rvalue::Len(base, _)
            | Rvalue::TupleField {
                value: base,
                index: 1,
                ..
            } if local(base).is_some_and(|l| arrays.contains(&l)) => None,
            rv @ Rvalue::Call { .. } if float(*dst) && helpers.accepts(body, rv, cx) => None,
            _ => return None,
        };
        let Some((base, ix, write)) = access else {
            continue;
        };
        if !dom[block as usize].contains(&taken) {
            return None;
        }
        if local(ix) != Some(iv) {
            return None;
        }
        let base = local(base)?;
        let origin = origins::trace(body, cx, base, lp, &dom, 0)?;
        let element_bytes = numeric_bytes(cx.kind(cx.resolve(origin.element)), cx)?;
        let length = origin.length;
        if bound > length {
            return None;
        }
        let state = roots.state_before(body, block, index);
        let r = state
            .get(&base)
            .cloned()
            .unwrap_or_else(|| crate::view_roots::Roots::at(base, Vec::new()));
        if r.unknown || r.set.len() != 1 {
            return None;
        }
        let (root, path) = r.set.iter().next()?;
        if !path.is_empty() || (*root as usize) < body.arg_count {
            return None;
        }
        if origins::trace(body, cx, *root, lp, &dom, 0)?.allocation != origin.allocation {
            return None;
        }
        // Every admitted access uses i on a stable root; writes are injective
        // across iterations, and same-root reads are strictly pointwise.
        accesses.push(MemoryAccess {
            base,
            root: origin.allocation,
            length,
            write,
            element_bytes,
            offset: origin.offset,
        });
        writes += usize::from(write);
    }
    if !updated || writes == 0 || has_unproven_carried_dependence(body, lp) {
        return None;
    }
    for a in &accesses {
        for b in &accesses {
            if (a.write || b.write) && a.root == b.root && a.offset != b.offset {
                return None;
            }
        }
    }
    Some(MemoryProof {
        induction: iv,
        start,
        bound,
        accesses,
    })
}

fn counted_loop(body: &MirBody, lp: &LoopInfo, cx: &ty::TyCtx) -> Option<CountedLoop> {
    let shape = counted_shape(body, lp, cx)?;
    let bound = origins::upper_bound(body, cx, &shape.limit, lp, &shape.dom)?;
    if shape.start > bound || (cx.pointer_bits() < 64 && bound > u64::from(u32::MAX)) {
        return None;
    }
    Some(CountedLoop {
        iv: shape.iv,
        start: shape.start,
        bound,
        step: shape.step,
        cond: shape.cond,
        taken: shape.taken,
        order: shape.order,
        dom: shape.dom,
    })
}

pub(super) fn counted_shape(body: &MirBody, lp: &LoopInfo, cx: &ty::TyCtx) -> Option<CountedShape> {
    use mir::Terminator;
    use ty::{TyKind, UintTy};
    let kind = |l: LocalId| {
        body.locals
            .iter()
            .find(|d| d.id == l)
            .map(|d| cx.kind(cx.resolve(d.ty)))
    };
    let local = |o: &Operand| match o {
        Operand::Copy(l) | Operand::Move(l) => Some(*l),
        _ => None,
    };
    let preheader = lp.preheader?;
    if !lp.reductions.is_empty() || lp.induction.len() != 1 {
        return None;
    }
    let iv = lp.induction[0].local;
    if origins::exposed_scalar(body, iv) {
        return None;
    }
    if !matches!(kind(iv), Some(TyKind::Uint(UintTy::Usize))) {
        return None;
    }

    // One linear cycle with a single exclusive-bound test; no conditional
    // stores, internal exits, multiple latches or nested loops are admitted.
    let mut order = Vec::new();
    let mut at = lp.header;
    let mut condition = None;
    let mut test_site = None;
    loop {
        if order.contains(&at) {
            return None;
        }
        order.push(at);
        let next = match &body.blocks[at as usize].term {
            Terminator::Goto(n) => *n,
            Terminator::Branch {
                cond,
                then_block,
                else_block,
            } if condition.is_none()
                && lp.body.contains(then_block)
                && !lp.body.contains(else_block) =>
            {
                condition = local(cond);
                test_site = Some((at, *then_block));
                *then_block
            }
            _ => return None,
        };
        if next == lp.header {
            break;
        }
        if !lp.body.contains(&next) {
            return None;
        }
        at = next;
    }
    if order.len() != lp.body.len() {
        return None;
    }
    let statements: Vec<_> = order
        .iter()
        .flat_map(|b| {
            body.blocks[*b as usize]
                .stmts
                .iter()
                .enumerate()
                .map(move |(i, s)| (*b, i, s))
        })
        .collect();
    let cond = condition?;
    let cond_defs = definitions(body, cond);
    let [(test_block, Rvalue::Binary(ast::BinOp::Lt, Operand::Copy(test_iv), bound_op))] =
        cond_defs.as_slice()
    else {
        return None;
    };
    let (branch_block, taken) = test_site?;
    if *test_iv != iv || *test_block != branch_block {
        return None;
    }
    let dom = dominators(body, &predecessors(body), body.blocks.len());
    let outside: Vec<_> = definitions(body, iv)
        .into_iter()
        .filter(|(b, _)| !lp.body.contains(b))
        .collect();
    let [(init_block, Rvalue::Use(Operand::Const(hir::Const::Int(initial), _)))] =
        outside.as_slice()
    else {
        return None;
    };
    let start = u64::try_from(*initial).ok()?;
    if !dom[preheader as usize].contains(init_block) {
        return None;
    }

    let updates: Vec<_> = statements
        .iter()
        .filter(|(_, _, s)| matches!(s, Stmt::Assign(d, _) if *d == iv))
        .collect();
    let [(_, _, Stmt::Assign(_, Rvalue::Use(Operand::Copy(step))))] = updates.as_slice() else {
        return None;
    };
    let step = *step;
    let step_defs = definitions(body, step);
    let [(
        step_block,
        Rvalue::Binary(
            ast::BinOp::Add,
            Operand::Copy(step_iv),
            Operand::Const(hir::Const::Int(1), _),
        ),
    )] = step_defs.as_slice()
    else {
        return None;
    };
    if *step_iv != iv
        || !lp.body.contains(step_block)
        || !dom[*step_block as usize].contains(&taken)
    {
        return None;
    }

    Some(CountedShape {
        iv,
        start,
        limit: bound_op.clone(),
        step,
        cond,
        taken,
        order,
        dom,
    })
}

fn definitions(body: &MirBody, l: LocalId) -> Vec<(BlockId, &Rvalue)> {
    body.blocks
        .iter()
        .enumerate()
        .flat_map(|(b, block)| {
            block.stmts.iter().filter_map(move |s| match s {
                Stmt::Assign(d, rv) if *d == l => Some((b as BlockId, rv)),
                _ => None,
            })
        })
        .collect()
}

fn unexposed_arrays(body: &MirBody, arrays: &HashSet<LocalId>) -> bool {
    let local = operand_local;
    // No array address/capture/opaque boundary, even before the loop. An array
    // type or distinct local ids alone never establish fresh payload identity.
    for block in &body.blocks {
        for stmt in &block.stmts {
            let array_operand = mir::walk::stmt_operands(stmt)
                .iter()
                .filter_map(|o| local(o))
                .any(|l| arrays.contains(&l));
            let ordinary = match stmt {
                Stmt::Assign(
                    _,
                    Rvalue::Use(_)
                    | Rvalue::Index(..)
                    | Rvalue::IndexSet { .. }
                    | Rvalue::Len(..)
                    | Rvalue::TupleField { index: 1, .. }
                    | Rvalue::SliceRange { .. }
                    | Rvalue::SliceTail { .. },
                ) => true,
                Stmt::Assign(_, Rvalue::AccessRef { path, .. }) => path.is_empty(),
                _ => false,
            };
            if array_operand && !ordinary {
                // Access markers are bookkeeping, not address exposure.
                if !matches!(
                    stmt,
                    Stmt::ReadAccess(..)
                        | Stmt::WriteAccess(..)
                        | Stmt::EndAccess(_)
                        | Stmt::StorageLive(_)
                        | Stmt::StorageDead(_)
                        | Stmt::ResolveStorage(..)
                        | Stmt::Alloc { .. }
                        | Stmt::ScopeEnd(_)
                        | Stmt::Drop(_)
                        | Stmt::DropIfFlag { .. }
                ) {
                    return false;
                }
            }
        }
    }

    true
}

fn operand_local(op: &Operand) -> Option<LocalId> {
    match op {
        Operand::Copy(l) | Operand::Move(l) => Some(*l),
        _ => None,
    }
}

fn array_len(kind: &ty::TyKind) -> Option<u64> {
    let ty::TyKind::Array(_, n) = kind else {
        return None;
    };
    let ty::const_generic::ConstValue::Usize(n) = ty::const_generic::as_value(n)?;
    Some(n)
}

fn operand_float(op: &Operand, body: &MirBody, cx: &ty::TyCtx) -> bool {
    matches!(operand_kind(op, body, cx), Some(ty::TyKind::Float(_)))
}

fn operand_kind<'a>(op: &Operand, body: &MirBody, cx: &'a ty::TyCtx) -> Option<&'a ty::TyKind> {
    let ty = match op {
        Operand::Const(_, t) => Some(*t),
        Operand::Copy(l) | Operand::Move(l) => {
            body.locals.iter().find(|d| d.id == *l).map(|d| d.ty)
        }
    };
    ty.map(|t| cx.kind(cx.resolve(t)))
}

fn numeric_bytes(kind: &ty::TyKind, cx: &ty::TyCtx) -> Option<u64> {
    use ty::{FloatTy as F, IntTy as I, TyKind as T, UintTy as U};
    Some(match kind {
        T::Int(I::I8) | T::Uint(U::U8) => 1,
        T::Int(I::I16) | T::Uint(U::U16) => 2,
        T::Int(I::I32) | T::Uint(U::U32) | T::Float(F::F32) => 4,
        T::Int(I::I64) | T::Uint(U::U64) | T::Float(F::F64) => 8,
        T::Int(I::Isize) | T::Uint(U::Usize) => u64::from(cx.pointer_bits() / 8),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(text: &str) -> bool {
        let mut sm = span::SourceMap::new();
        let src = sm.add("memory.tn", text);
        let parsed = parser::parse(&sm, src);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let resolved = resolve::resolve(&parsed.ast, src);
        assert!(resolved.errors.is_empty(), "{:?}", resolved.errors);
        let mut checked = ty::check(&parsed.ast, &resolved.defs, &resolved.res);
        assert!(checked.errors.is_empty(), "{:?}", checked.errors);
        let hir = hir::lower(&parsed.ast, &checked, &resolved.defs, &resolved.res).into_hir();
        let instances = checked
            .instances
            .iter()
            .map(|(d, a)| (*d, a.clone()))
            .collect::<Vec<_>>();
        let methods = checked.tables.methods.clone();
        let mir = mir::lower(
            &hir,
            &mut checked.cx,
            &instances,
            &methods,
            &mut checked.tables,
            &mut checked.struct_instances,
            &resolved.defs,
            false,
        );
        let body = &mir.mir.bodies[0];
        let loops = analyze_body(body);
        assert_eq!(loops.len(), 1);
        prove(body, &loops[0], &checked.cx).is_some()
    }

    fn source(loop_body: &str, bound: &str) -> String {
        format!("function f():void {{let a:[f32;32]=[1.0;32];let b:[f32;32]=[2.0;32];let i:usize=0;while(i<{bound}){{{loop_body};i=i+1;}}}}")
    }

    #[test]
    fn fixed_disjoint_and_same_element_are_proven() {
        for text in [source("b[i]=a[i]*0.5+b[i]", "32"),
            source("a[i]=a[i]+0.125", "32"),
            source("b[i]=a[i]+a[i]", "17"),
            source("b[i]=a[i]", "0"), source("b[i]=a[i]", "a.len()"),
            "function f():void {let a:[f32;32]=[1.0;32];let b:[f32;32]=[0.0;32];let read x=a;let read y=a;let i:usize=0;while(i<32){b[i]=x[i]+y[i];i=i+1;}}".into(),
            "function f():void {let a:[f32;32]=[1.0;32];let write v=a;let i:usize=0;while(i<32){v[i]=v[i]+0.125;i=i+1;}}".into()] {
            assert!(check(&text), "{text}");
        }
    }

    #[test]
    fn missing_bounds_dependence_and_effects_stay_closed() {
        for text in [source("b[i]=a[i]", "33"),
            source("a[i+1]=a[i]+0.125", "31"),
            source("a[i]=a[i+1]+0.125", "31"),
            source("b[0]=a[i]", "32"), source("b[i]=a[i];print(i)", "32"),
            "function f(write a:[f32;32]):void {let i:usize=0;while(i<32){a[i]=a[i]+0.125;i=i+1;}}".into(),
            "function f():void {let a:[u32;32]=[1;32];let i:usize=0;while(i<32){a[i]=a[i]+1;i=i+1;}}".into(),
            "function f():void {let a:[f32;32]=[1.0;32];let i:usize=0;while(i<32){a[i]=a[i]+0.125;if(i==3){break;}i=i+1;}}".into(),
            "function f():void {let a:[f32;32]=[1.0;32];let i:usize=1;while(i<32){a[i]=a[i]+0.125;i=i+2;}}".into()] {
            assert!(!check(&text), "{text}");
        }
    }

    #[test]
    fn exposure_unknown_origins_and_noncanonical_updates_are_rejected() {
        for text in [
            "trusted function f():void {let a:[f32;32]=[1.0;32];let p=address_of(a);let i:usize=0;while(i<32){a[i]=a[i]+0.125;i=i+1;}print(p);}",
            "function f(read input:[f32;32]):void {let a=input;let i:usize=0;while(i<32){a[i]=a[i]+0.125;i=i+1;}}",
            "function f():void {let a:[f32;32]=[1.0;32];let i:usize=0;while(i<32){a[i]=a[i]+0.125;i=i+2;}}",
            "function f():void {let a:[f32;32]=[1.0;32];let i:usize=0;while(i<32){i=i+1;a[i]=a[i]+0.125;}}",
            "function f():void {let a:[f32;32]=[1.0;32];let callback=()=>{print(a[0]);};let i:usize=0;while(i<32){a[i]=a[i]+0.125;i=i+1;}callback();}",
            "function f():void {let a:[f32;32]=[1.0;32];let b:[f32;32]=[2.0;32];let write v=a;let i:usize=0;while(i<32){v=b;v[i]=v[i]+0.125;i=i+1;}}",
        ] { assert!(!check(text), "{text}"); }
    }

    #[test]
    fn a_preheader_initializer_does_not_prove_current_iteration_assignment() {
        assert!(!check("function f():f32 {let a:[f32;8]=[1.0;8];let b:[f32;8]=[0.0;8];let sum:f32=0.0;let next:f32=0.0;let i:usize=0;while(i<8){next=sum+a[i];sum=next;b[i]=a[i];i=i+1;}return sum;}"));
    }

    #[test]
    fn numeric_copies_f64_and_nonzero_bounded_ranges_are_proven() {
        for text in [
            "function f():void {let a:[f64;33]=[1.0;33];let b:[f64;33]=[2.0;33];let i:usize=3;while(i<32){b[i]=a[i]*0.5+b[i];i=i+1;}}",
            "function f():void {let a:[u32;33]=[1;33];let b:[u32;33]=[2;33];let i:usize=1;while(i<32){b[i]=a[i];i=i+1;}}",
            "function f():void {let a:[i64;33]=[1;33];let b:[i64;33]=[2;33];let i:usize=33;while(i<33){b[i]=a[i];i=i+1;}}",
            "function f():void {let a:[f32;32]=[1.0;32];let i:usize=1;while(i<32){a[i]=a[i]+0.125;i=i+1;}}",
        ] { assert!(check(text), "{text}"); }
    }

    #[test]
    fn direct_slices_of_fresh_owners_and_fixed_arrays_are_proven() {
        for text in [
            "function f():void {let a:[f32]=[1.0,2.0,3.0,4.0];let b:[f32]=[0.0,0.0,0.0,0.0];let x=a[0..4];let write y=b[0..4];let i:usize=0;while(i<4){y[i]=x[i]*0.5+1.0;i=i+1;}}",
            "function f():void {let a:[f64;8]=[1.0;8];let write y=a[1..7];let i:usize=0;while(i<6){y[i]=y[i]+1.0;i=i+1;}}",
        ] { assert!(check(text), "{text}"); }
    }

    #[test]
    fn write_call_cannot_invalidate_a_dominating_bound() {
        assert!(!check("function f(n:usize):void {let a:[f64;8]=[1.0;8];let write s=a[0..8];let count=n;if(count<=8){change(write count);let i:usize=0;while(i<count){s[i]=s[i]+0.5;i=i+1;}}} function change(write value:usize):void {value=16;}"));
    }

    #[test]
    fn indirect_place_bound_has_no_snapshot_range_proof() {
        assert!(!check("struct Cell {value:usize,} trusted function main():void {let holder=Cell(4);let write count=place(Ptr<usize>.from_address(address_of(holder.value)));let a:[f64;8]=[1.0;8];let write s=a[0..8];if(count<=8){holder.value=16;let i:usize=0;while(i<count){s[i]=s[i]+0.5;i=i+1;}}}"));
    }

    #[test]
    fn control_induction_has_no_exposed_alias() {
        assert!(!check("function f():void {let a:[f64;8]=[1.0;8];let i:usize=0;change(write i);while(i<8){a[i]=a[i]+0.5;i=i+1;}} function change(write value:usize):void {value=1;}"));
    }

    #[test]
    fn runtime_trip_bound_requires_a_stable_dominating_guard() {
        let source = "function f(n:usize):void {let a:[f64;8]=[1.0;8];let write s=a[0..8];if(n<=8){let i:usize=1;while(i<n){s[i]=s[i]+0.5;i=i+1;}}}";
        assert!(check(source));
        assert!(!check(&source.replace("if(n<=8)", "if(n<=9)")));
        assert!(!check(&source.replace("if(n<=8)", "if(n>=8)")));
        assert!(!check(&source.replace("if(n<=8){", "if(n<=8){}{")));
        assert!(!check(
            &source
                .replace("if(n<=8)", "let count=n;if(count<=8)")
                .replace("i<n", "i<count")
                .replace("let i:usize=1;", "count=16;let i:usize=1;")
        ));
    }
}
