//! Conditional, final-MIR legality for dynamic Slice loops (Phase34rev9).
use super::*;

#[path = "mir_loop_calls.rs"]
mod calls;
pub use calls::CallPoint;

#[derive(Clone, Debug)]
pub struct Buffer {
    pub local: LocalId,
    pub bytes: u64,
    pub write: bool,
}
#[derive(Clone, Debug)]
pub struct Access {
    pub block: BlockId,
    pub statement: usize,
}
#[derive(Clone)]
pub struct GuardedLoop<'a> {
    source: &'a Mir,
    pub generation: u64,
    pub body: mir::BodyKey,
    pub preheader: BlockId,
    pub header: BlockId,
    pub blocks: Vec<BlockId>,
    pub bound: LocalId,
    pub induction: LocalId,
    pub buffers: Vec<Buffer>,
    pub accesses: Vec<Access>,
    pub scalar_calls: Vec<CallPoint>,
    /// Valid only on the true edge of all emitted runtime predicates.
    pub fast_verdict: Verdict,
}

impl<'a> GuardedLoop<'a> {
    /// Immutable borrow prevents mutation and distinguishes equal-generation MIRs.
    pub fn source(&self) -> &'a Mir {
        self.source
    }
}

pub fn analyze<'a>(mir: &'a Mir, cx: &ty::TyCtx) -> Vec<GuardedLoop<'a>> {
    analyze_selected(mir, cx, None)
}

/// Filter before loop discovery; DefId selects every monomorphized instance.
pub fn analyze_selected<'a>(
    mir: &'a Mir,
    cx: &ty::TyCtx,
    selected: Option<&HashSet<resolve::DefId>>,
) -> Vec<GuardedLoop<'a>> {
    let helpers = helpers::analyze(mir, cx);
    let mut plans: Vec<_> = mir
        .bodies
        .iter()
        .filter(|body| selected.is_none_or(|s| s.contains(&body.owner)))
        .flat_map(|body| {
            analyze_body(body)
                .iter()
                .filter_map(|lp| prove(mir, body, lp, cx, &helpers))
                .collect::<Vec<_>>()
        })
        .collect();
    calls::classify(mir, cx, &mut plans, &helpers);
    plans
}

fn prove<'a>(
    source: &'a Mir,
    body: &MirBody,
    lp: &LoopInfo,
    cx: &ty::TyCtx,
    helpers: &helpers::Pointwise,
) -> Option<GuardedLoop<'a>> {
    let shape = memory::counted_shape(body, lp, cx)?;
    let Operand::Copy(bound) = shape.limit else {
        return None;
    };
    if shape.taken == lp.header || !cfg::reachable(body).contains(&lp.header) {
        return None;
    }
    if cx.pointer_bits() != 64
        || shape.start != 0
        || body.has_env
        || body.closure.is_some()
        || (bound as usize) >= body.arg_count
        || memory::scalar_exposed(body, bound)
        || !matches!(body.blocks[lp.preheader? as usize].term,mir::Terminator::Goto(h) if h==lp.header)
        || has_unproven_carried_dependence(body, lp)
    {
        return None;
    }
    let kind = |l| {
        body.locals
            .iter()
            .find(|d| d.id == l)
            .map(|d| cx.kind(cx.resolve(d.ty)))
    };
    if !matches!(kind(bound), Some(ty::TyKind::Uint(ty::UintTy::Usize))) {
        return None;
    }
    // Mutable invariant scalars and indirect/captured header aliases are outside
    // this first family. Direct write Slice formals have protected physical headers.
    if body.locals.iter().take(body.arg_count).any(|l| {
        l.access == hir::HirAccess::Write
            && !matches!(cx.kind(cx.resolve(l.ty)), ty::TyKind::Slice(_))
    }) {
        return None;
    }
    // A scalar-looking assignment can store through a place/access binding.
    // Exclude all such origins and address exposure across the entire body;
    // the first family only versions direct scalar temporaries and Slice formals.
    if body.access.iter().any(|a| !a.loan_only)
        || body.blocks.iter().flat_map(|b| &b.stmts).any(|s| {
            matches!(
                s,
                Stmt::Assign(
                    _,
                    Rvalue::PlaceFromPtr { .. }
                        | Rvalue::AccessRef { .. }
                        | Rvalue::AccessIndexRef { .. }
                        | Rvalue::EnvLoad { .. }
                        | Rvalue::EnvAddr { .. }
                        | Rvalue::GlobalAddr { .. }
                        | Rvalue::AddressOf(_)
                        | Rvalue::PlaceAddr { .. }
                        | Rvalue::StorageAddr { .. }
                        | Rvalue::IndexAddr { .. }
                        | Rvalue::Pin { .. }
                        | Rvalue::ClosureCtor { .. }
                )
            )
        })
    {
        return None;
    }
    let mut buffers: Vec<Buffer> = Vec::new();
    let mut accesses = Vec::new();
    let mut updated = false;
    for &block in &shape.order {
        for (statement, stmt) in body.blocks[block as usize].stmts.iter().enumerate() {
            let Stmt::Assign(dst, rv) = stmt else {
                if matches!(
                    stmt,
                    Stmt::Loc(..)
                        | Stmt::Nop
                        | Stmt::ReadAccess(..)
                        | Stmt::WriteAccess(..)
                        | Stmt::EndAccess(_)
                        | Stmt::ResolveStorage(..)
                ) || matches!(stmt,Stmt::ScopeEnd(l) if matches!(kind(*l),Some(ty::TyKind::Float(_)|ty::TyKind::Uint(_))))
                {
                    continue;
                }
                return None;
            };
            if updated {
                return None;
            }
            if *dst == shape.iv {
                updated = true;
                continue;
            }
            let access = match rv {
                Rvalue::Index(base, ix, _) => Some((base, ix, false)),
                Rvalue::IndexSet {
                    base,
                    index,
                    unchecked: false,
                    ..
                } => Some((base, index, true)),
                Rvalue::Binary(ast::BinOp::Add, ..) if *dst == shape.step => None,
                Rvalue::Binary(ast::BinOp::Lt, ..) if *dst == shape.cond => None,
                Rvalue::Binary(ast::BinOp::Add | ast::BinOp::Sub | ast::BinOp::Mul, a, b)
                    if matches!(kind(*dst), Some(ty::TyKind::Float(_)))
                        && [a, b].iter().all(|o| match o {
                            Operand::Const(_, t) => {
                                matches!(cx.kind(cx.resolve(*t)), ty::TyKind::Float(_))
                            }
                            Operand::Copy(l) => matches!(kind(*l), Some(ty::TyKind::Float(_))),
                            _ => false,
                        }) =>
                {
                    None
                }
                Rvalue::Use(Operand::Copy(l) | Operand::Move(l))
                    if matches!(kind(*dst), Some(ty::TyKind::Float(_)))
                        && matches!(kind(*l), Some(ty::TyKind::Float(_))) =>
                {
                    None
                }
                rv @ Rvalue::Call { .. }
                    if matches!(kind(*dst), Some(ty::TyKind::Float(_)))
                        && helpers.accepts(body, rv, cx) =>
                {
                    None
                }
                _ => return None,
            };
            if let Some((Operand::Copy(base), Operand::Copy(ix), write)) = access {
                if *ix != shape.iv || !shape.dom[block as usize].contains(&shape.taken) {
                    return None;
                }
                let Some(ty::TyKind::Slice(elem)) = kind(*base) else {
                    return None;
                };
                let bytes = match cx.kind(cx.resolve(*elem)) {
                    ty::TyKind::Float(ty::FloatTy::F32) => 4,
                    ty::TyKind::Float(ty::FloatTy::F64) => 8,
                    _ => return None,
                };
                if let Some(b) = buffers.iter_mut().find(|b| b.local == *base) {
                    b.write |= write;
                } else {
                    buffers.push(Buffer {
                        local: *base,
                        bytes,
                        write,
                    });
                }
                accesses.push(Access { block, statement });
            } else if access.is_some() {
                return None;
            }
        }
    }
    if !updated || !buffers.iter().any(|b| b.write) {
        return None;
    }
    // Headers and bound must be immutable throughout the body. They must be
    // actual Slice parameters, not a by-reference projection disguised as a local.
    for b in &buffers {
        if (b.local as usize) >= body.arg_count {
            return None;
        }
    }
    let tracked: HashSet<_> = buffers.iter().map(|b| b.local).chain([bound]).collect();
    for block in &body.blocks {
        for stmt in &block.stmts {
            if let Stmt::Assign(dst, rv) = stmt {
                if tracked.contains(dst) {
                    return None;
                }
                let mentions = mir::walk::rvalue_operands(rv)
                    .iter()
                    .any(|o| matches!(o,Operand::Copy(l)|Operand::Move(l) if tracked.contains(l)));
                if mentions
                    && !matches!(
                        rv,
                        Rvalue::Index(..) | Rvalue::IndexSet { .. } | Rvalue::Binary(..)
                    )
                {
                    return None;
                }
            } else if mir::walk::stmt_operands(stmt)
                .iter()
                .any(|o| matches!(o,Operand::Copy(l)|Operand::Move(l) if tracked.contains(l)))
                && !matches!(
                    stmt,
                    Stmt::Loc(..) | Stmt::ResolveStorage(..) | Stmt::ScopeEnd(_)
                )
            {
                return None;
            }
        }
    }
    Some(GuardedLoop {
        source,
        generation: source.generation,
        body: body.key.clone(),
        preheader: lp.preheader?,
        header: lp.header,
        blocks: shape.order,
        bound,
        induction: shape.iv,
        buffers,
        accesses,
        scalar_calls: Vec::new(),
        fast_verdict: Verdict::Vectorize,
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
        !analyze(&mir.mir, &checked.cx).is_empty()
    }

    const BASE:&str="function f(write dst:Slice<f32>,read src:Slice<f32>,read n:usize):void {let i:usize=0;while(i<n){dst[i]=src[i]*2.0+1.0;i=i+1;}}";
    #[test]
    fn parameter_slices_f32_f64_and_pointwise_inplace_are_candidates() {
        for text in [
            BASE.to_string(),
            BASE.replace("f32", "f64"),
            BASE.replace("src[i]", "dst[i]"),
        ] {
            assert!(check(&text), "{text}");
        }
    }
    #[test]
    fn calls_reductions_conditionals_shifted_indices_and_checked_integers_stay_closed() {
        for text in [
            BASE.replace("dst[i]=", "print(i);dst[i]="),
            BASE.replace("let i:usize=0;", "let sum:f32=0.0;let i:usize=0;")
                .replace("dst[i]=src[i]*2.0+1.0;", "sum=sum+src[i];dst[i]=sum;"),
            BASE.replace("dst[i]=src[i]*2.0+1.0;", "if(i==3){dst[i]=src[i];}"),
            BASE.replace("src[i]", "src[i+1]"),
            BASE.replace("f32", "u32").replace("2.0+1.0", "2+1"),
            BASE.replace("let i:usize=0;", "let i:usize=1;"),
            BASE.replace("i=i+1", "i=i+2"),
            BASE.replace("i=i+1;", "i=i+1;if(i==3){break;}"),
            BASE.replace("while(i<n)", "while(i<4)"),
            BASE.replace("read n:usize", "write n:usize"),
            BASE.replace("read n:usize", "write n:usize")
                .replace("dst[i]=src[i]*2.0+1.0;", "n=4;dst[i]=src[i];"),
            BASE.replace("read src", "write src")
                .replace("dst[i]=src[i]*2.0+1.0;", "dst=src;dst[i]=dst[i]+1.0;"),
        ] {
            assert!(!check(&text), "{text}");
        }
    }
    #[test]
    fn indirect_float_assignment_cannot_hide_a_header_write() {
        assert!(!check("trusted function f(write dst:Slice<f64>,read src:Slice<f64>,read n:usize,read p:Ptr<f64>):void {let write t=place(p);let i:usize=0;while(i<n){t=src[i]*0.0;dst[i]=src[i];i=i+1;}}"));
    }
}
