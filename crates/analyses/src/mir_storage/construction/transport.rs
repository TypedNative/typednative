//! Session-only proof transport through canonical Drop/storage passes.
//! No ABI or physical storage authorization is produced here.
use super::{candidate, Candidate};
use mir::{BodyKey, Mir, MirBody, Stmt};
use resolve::DefTable;
use span::SourceMap;
use ty::CheckResult;

pub struct Prepared<'a> {
    mir: &'a mut Mir,
    check: &'a CheckResult,
    defs: &'a DefTable,
    sources: &'a SourceMap,
    plans: Vec<Relocated>,
}

pub struct Relocated {
    plan: Candidate,
    original_call: (u32, usize),
    call: (u32, usize),
    constructor: (u32, usize),
    fields: Vec<(u32, usize)>,
}
impl Relocated {
    pub fn plan(&self) -> &Candidate {
        &self.plan
    }
    pub fn call(&self) -> (u32, usize) {
        self.call
    }
    pub fn original_call(&self) -> (u32, usize) {
        self.original_call
    }
    pub fn constructor(&self) -> (u32, usize) {
        self.constructor
    }
    pub fn fields(&self) -> &[(u32, usize)] {
        &self.fields
    }
}

/// The immutable borrow prevents rewriting this MIR while the facts are used.
///
/// ```compile_fail
/// use analyses::mir_storage::construction::transport::Validated;
/// fn rewrite_while_using_proof(proof: Validated<'_>) {
///     proof.mir().touch(); // immutable while candidates can be observed
/// }
/// ```
pub struct Validated<'a> {
    mir: &'a Mir,
    plans: Vec<Relocated>,
    _check: &'a CheckResult,
    _defs: &'a DefTable,
    _sources: &'a SourceMap,
}
impl Validated<'_> {
    pub fn mir(&self) -> &Mir {
        self.mir
    }
    pub fn candidates(&self) -> &[Relocated] {
        &self.plans
    }
    pub fn destination(&self, index: usize) -> Option<super::destination::Layout<'_>> {
        super::destination::analyze(self.mir, self._check, self.plans.get(index)?)
    }
}

pub fn prepare<'a>(
    mir: &'a mut Mir,
    check: &'a CheckResult,
    defs: &'a DefTable,
    sources: &'a SourceMap,
) -> Option<Prepared<'a>> {
    // A second elaboration is not a supported transport path.
    if mir
        .bodies
        .iter()
        .flat_map(|b| &b.blocks)
        .flat_map(|b| &b.stmts)
        .any(|s| {
            matches!(
                s,
                Stmt::Alloc { .. }
                    | Stmt::ResolveStorage(..)
                    | Stmt::Drop { .. }
                    | Stmt::DropIfFlag { .. }
            )
        })
    {
        return None;
    }
    let mut plans = Vec::new();
    for body in &mir.bodies {
        for (block, bb) in body.blocks.iter().enumerate() {
            for statement in 0..bb.stmts.len() {
                let point = (block as u32, statement);
                if let Some(plan) = candidate(mir, body, point, check, defs, sources) {
                    plans.push(Relocated {
                        plan,
                        original_call: point,
                        call: point,
                        constructor: (0, 0),
                        fields: Vec::new(),
                    });
                }
            }
        }
    }
    if plans.is_empty() {
        return None;
    }
    Some(Prepared {
        mir,
        check,
        defs,
        sources,
        plans,
    })
}

impl<'a> Prepared<'a> {
    /// Run the two canonical passes under an exclusive MIR borrow. Failure
    /// invalidates all facts but does not roll back the passes already executed.
    /// This research adapter is not installed in the production driver pipeline.
    pub fn lower(self) -> Option<Validated<'a>> {
        let Self {
            mir,
            check,
            defs,
            sources,
            mut plans,
        } = self;
        let generation = mir.generation;
        let mut snapshots = std::collections::HashMap::new();
        let mut sites = Vec::new();
        for moved in &plans {
            let caller = unique_body(mir, &moved.plan.caller)?;
            let callee = unique_body(mir, &moved.plan.callee)?;
            for body in [caller, callee] {
                snapshots
                    .entry(body.key.clone())
                    .or_insert_with(|| Snapshot::new(body));
            }
            let mut assignments = vec![
                assignment(caller, moved.plan.destination, Some(moved.call))?,
                assignment(callee, moved.plan.returned_local, None)?,
            ];
            for field in &moved.plan.fields {
                assignments.push(assignment(callee, field.local, None)?);
            }
            sites.push(assignments);
        }
        let escape = crate::mir_escape::analyze(mir);
        let storage = crate::mir_storage::analyze_with_sources(mir, &escape, check, defs, sources);
        if !crate::mir_storage_boundary::check_boundary(mir, &storage, check).is_empty() {
            return None;
        }
        let live = crate::mir_liveness::analyze(mir);
        crate::mir_drops::elaborate(mir, &live, check, defs);
        crate::mir_storage::apply(mir, &storage);
        if mir.generation != generation.wrapping_add(2)
            || !crate::mir_drops::verify(mir, check, defs).is_empty()
        {
            return None;
        }
        for (key, snapshot) in snapshots {
            if !snapshot.matches(unique_body(mir, &key)?) {
                return None;
            }
        }
        for (moved, assignments) in plans.iter_mut().zip(sites) {
            let caller = unique_body(mir, &moved.plan.caller)?;
            let callee = unique_body(mir, &moved.plan.callee)?;
            moved.call = locate(caller, &assignments[0])?;
            moved.constructor = locate(callee, &assignments[1])?;
            moved.fields = assignments[2..]
                .iter()
                .map(|s| locate(callee, s))
                .collect::<Option<_>>()?;
            moved.plan.generation = mir.generation;
        }
        Some(Validated {
            mir,
            plans,
            _check: check,
            _defs: defs,
            _sources: sources,
        })
    }
}

fn unique_body<'a>(mir: &'a Mir, key: &BodyKey) -> Option<&'a MirBody> {
    let mut found = mir.bodies.iter().filter(|b| &b.key == key);
    let body = found.next()?;
    found.next().is_none().then_some(body)
}

// Exact Debug text is an ephemeral equality guard, not a hash or serialized
// certificate. It includes the complete canonical statement/local metadata.
fn assignment(body: &MirBody, local: mir::LocalId, point: Option<(u32, usize)>) -> Option<String> {
    if let Some((b, s)) = point {
        let statement = body.blocks.get(b as usize)?.stmts.get(s)?;
        return matches!(statement, Stmt::Assign(id,_) if *id==local)
            .then(|| format!("{statement:?}"));
    }
    let mut found = body
        .blocks
        .iter()
        .flat_map(|b| &b.stmts)
        .filter(|s| matches!(s,Stmt::Assign(id,_) if *id==local));
    let statement = found.next()?;
    found.next().is_none().then(|| format!("{statement:?}"))
}

fn locate(body: &MirBody, statement: &str) -> Option<(u32, usize)> {
    let mut found = body.blocks.iter().enumerate().flat_map(|(b, bb)| {
        bb.stmts.iter().enumerate().filter_map(move |(s, value)| {
            (format!("{value:?}") == statement).then_some((b as u32, s))
        })
    });
    let point = found.next()?;
    found.next().is_none().then_some(point)
}

struct Snapshot {
    metadata: String,
    locals: Vec<String>,
    terms: Vec<String>,
}
impl Snapshot {
    fn metadata(body: &MirBody) -> String {
        format!(
            "{:?}",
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
                &body.access
            )
        )
    }
    fn new(body: &MirBody) -> Self {
        Self {
            metadata: Self::metadata(body),
            locals: body.locals.iter().map(|l| format!("{l:?}")).collect(),
            terms: body
                .blocks
                .iter()
                .map(|b| format!("{:?}", b.term))
                .collect(),
        }
    }
    fn matches(&self, body: &MirBody) -> bool {
        self.metadata == Self::metadata(body)
            && body.locals.len() >= self.locals.len()
            && body
                .locals
                .iter()
                .enumerate()
                .all(|(index, local)| local.id as usize == index)
            && self
                .locals
                .iter()
                .zip(&body.locals)
                .all(|(old, new)| *old == format!("{new:?}"))
            && self.terms.len() == body.blocks.len()
            && self
                .terms
                .iter()
                .zip(&body.blocks)
                .all(|(old, new)| *old == format!("{:?}", new.term))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn body_identity_and_existing_local_metadata_cannot_change() {
        let mut body = mir::test_support::sample_body();
        let snapshot = Snapshot::new(&body);
        assert!(snapshot.matches(&body));
        body.locals[0].align = Some(32);
        assert!(!snapshot.matches(&body));
        body.locals[0].align = None;
        body.locals[0].id = 1;
        assert!(!snapshot.matches(&body));
        body.locals[0].id = 0;
        body.key.substs_fp = 42;
        assert!(!snapshot.matches(&body));
    }
    #[test]
    fn append_only_flags_are_allowed_but_cfg_changes_are_not() {
        let mut body = mir::test_support::sample_body();
        let snapshot = Snapshot::new(&body);
        let mut flag = body.locals[0].clone();
        flag.id = 1;
        flag.name = "$drop_flag".into();
        body.locals.push(flag);
        assert!(snapshot.matches(&body));
        body.locals[1].id = 0;
        assert!(
            !snapshot.matches(&body),
            "new flags cannot alias an existing local ID"
        );
        body.locals[1].id = 1;
        body.blocks[0].term = mir::Terminator::Unreachable;
        assert!(!snapshot.matches(&body));
    }
    #[test]
    fn moved_instruction_must_be_identical_and_unambiguous() {
        let mut body = mir::test_support::sample_body();
        let statement = Stmt::Assign(0, mir::Rvalue::Use(mir::Operand::Copy(0)));
        body.blocks[0].stmts = vec![Stmt::Nop, statement.clone()];
        let original = assignment(&body, 0, Some((0, 1))).unwrap();
        body.blocks[0].stmts.insert(0, Stmt::Nop);
        assert_eq!(locate(&body, &original), Some((0, 2)));
        body.blocks[0].stmts.push(statement);
        assert_eq!(locate(&body, &original), None);
        body.blocks[0].stmts.clear();
        assert_eq!(locate(&body, &original), None);
    }
}
