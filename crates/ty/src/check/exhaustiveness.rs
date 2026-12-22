//! `match` exhaustiveness checking (finite domains, tuples, enums, fallback).
//!
//! Extracted verbatim from `check/mod.rs` (CR-ty-14); the methods are one
//! coherent group and stay inherent methods on `Checker`.

use super::*;

impl<'a> Checker<'a> {
    /// Coverage engine entry point (Phase 46 Ã‚Â§5.5 / P46.6.1b): a `match` is
    /// exhaustive iff `R(P) = Ã¢Ë†â€¦` or a final `else`/irrefutable fallback covers
    /// the whole outer domain. The domain decides how coverage is computed:
    /// a user enum by its variants (rev 4), a finite scalar domain
    /// (`Optional`/`Result`/`bool`) by its values, and a scalar domain with no
    /// enumerable coverage (`i32`, `char`, `string`, floats) only by an
    /// irrefutable fallback. Before this slice only `Enum` scrutinees were
    /// checked; every other domain was lenient, which let the HIR treat the
    /// final non-literal arm as an unconditional fallback and miscompile
    /// (`match opt { some(x) => Ã¢â‚¬Â¦ }` for `none`). Unrecognized scrutinees
    /// (`Unknown`/`Infer`/`Error`/pointers/tuples/Ã¢â‚¬Â¦) stay lenient.
    pub(crate) fn check_match_exhaustive(&mut self, scrut_ty: TyId, arms: &[MatchArm], span: Span) {
        let resolved = self.default_numeric(self.cx.resolve(scrut_ty));
        match self.cx.kind(resolved).clone() {
            TyKind::Enum(def, _) => {
                let Some(variants) = self.tables.enum_variants.get(&def).cloned() else {
                    return;
                };
                self.check_enum_match_exhaustive(resolved, def, &variants, arms, span);
            }
            TyKind::Optional(_) | TyKind::Result(..) | TyKind::Bool => {
                self.check_finite_match_exhaustive(&self.cx.kind(resolved).clone(), arms, span);
            }
            TyKind::Int(_) | TyKind::Uint(_) | TyKind::Float(_) | TyKind::Char | TyKind::Str => {
                self.check_fallback_match_exhaustive(resolved, arms, span);
            }
            TyKind::Tuple(elems) => {
                self.check_tuple_match_exhaustive(&elems, arms, span);
            }
            // Struct/class/interface scrutinees are not a finitely-enumerable
            // product here; a single-constructor struct pattern is out of the
            // tuple coverage matrix's modeled shapes.
            _ => {}
        }
    }

    /// Phase 46 rev 19 (A46-01): `match` over a **tuple** uses the standard
    /// coverage matrix. A tuple is a **product** domain: exhaustiveness is the
    /// union of the arms' products against `Ã¢Ë†Â D(TÃ¡ÂµÂ¢)` and an arm no value can
    /// select is unreachable Ã¢â‚¬â€ the same rules the enum path applies. The
    /// algorithm is the classic usefulness recursion (Maranget): a finitely
    /// enumerable column is split by its constructors, an infinite column only
    /// admits a wildcard row, and a tuple element is the single tuple
    /// constructor. A pattern shape outside the modeled set (a struct pattern,
    /// a non-`bool` literal) leaves the check lenient rather than risking a
    /// false diagnostic.
    pub(crate) fn check_tuple_match_exhaustive(
        &mut self,
        elems: &[TyId],
        arms: &[MatchArm],
        span: Span,
    ) {
        if !Self::tuple_match_is_modeled(elems, arms) {
            return;
        }
        let types: Vec<TyId> = elems.to_vec();
        let mut matrix: Vec<Vec<CoverCell>> = Vec::new();
        let mut irrefutable_seen = false;
        for arm in arms {
            if irrefutable_seen {
                self.errors.push(
                    Diagnostic::error("E4602", "unreachable `match` arm").with_primary(
                        arm.pat.span,
                        "this arm can never be selected: an earlier arm already matches every value",
                    ),
                );
                continue;
            }
            if arm.is_else {
                if arm.guard.is_none() {
                    irrefutable_seen = true;
                }
                continue;
            }
            let q = Self::tuple_pattern_cells(elems, &arm.pat);
            let irrefutable = q
                .iter()
                .zip(types.iter())
                .all(|(cell, ty)| self.is_wild_cell(*ty, cell));
            if !self.cover_useful(&matrix, &types, &q) {
                self.errors.push(
                    Diagnostic::error("E4602", "unreachable `match` arm").with_primary(
                        arm.pat.span,
                        "this arm can never be selected: earlier arms already cover every \
                         value it matches",
                    ),
                );
            }
            if arm.guard.is_none() {
                if irrefutable {
                    irrefutable_seen = true;
                }
                for row in Self::tuple_row_specializations(&q) {
                    matrix.push(row);
                }
            }
        }
        if irrefutable_seen {
            return;
        }
        let wild: Vec<CoverCell> = vec![CoverCell::Wild; types.len()];
        if self.cover_useful(&matrix, &types, &wild) {
            self.errors.push(
                Diagnostic::error(
                    "E0311",
                    "non-exhaustive `match`: the tuple values are not fully covered",
                )
                .with_primary(span, "add a `_` arm or match the remaining values"),
            );
        }
    }

    /// True when every arm's pattern shape is modeled by the tuple coverage
    /// matrix. A struct pattern, a non-`bool` literal, or an or-pattern nested
    /// below a tuple element leaves the check lenient (no false diagnostic).
    pub(crate) fn tuple_match_is_modeled(elems: &[TyId], arms: &[MatchArm]) -> bool {
        /// Or-free shapes (the recursion into sub-patterns).
        fn no_or(pat: &Pat) -> bool {
            match &pat.kind {
                PatKind::Wild | PatKind::None | PatKind::Binding { .. } => true,
                PatKind::Literal(Literal::Bool(_)) => true,
                PatKind::Result { sub, .. } => no_or(sub),
                PatKind::Tuple(es) => es.iter().all(no_or),
                PatKind::Enum { args, .. } => args.iter().all(no_or),
                PatKind::Or(_) | PatKind::Struct { .. } | PatKind::Literal(_) => false,
                PatKind::Range { .. } => false,
            }
        }
        /// A tuple element: an or-pattern is allowed at the element's own top
        /// level, its alternatives being or-free.
        fn element(pat: &Pat) -> bool {
            match &pat.kind {
                PatKind::Or(alts) => alts.iter().all(no_or),
                _ => no_or(pat),
            }
        }
        arms.iter().all(|arm| match &arm.pat.kind {
            PatKind::Tuple(ps) if ps.len() == elems.len() => ps.iter().all(element),
            PatKind::Wild | PatKind::Binding { .. } => true,
            _ => false,
        })
    }

    /// The tuple-pattern cells of an arm over a tuple scrutinee: the element
    /// sub-patterns of a `(p0, p1, Ã¢â‚¬Â¦)` pattern, or a wildcard per element for a
    /// bare binding/`_` (which matches the whole tuple).
    pub(crate) fn tuple_pattern_cells<'p>(elems: &[TyId], pat: &'p Pat) -> Vec<CoverCell<'p>> {
        match &pat.kind {
            PatKind::Tuple(ps) if ps.len() == elems.len() => {
                ps.iter().map(CoverCell::Pat).collect()
            }
            _ => vec![CoverCell::Wild; elems.len()],
        }
    }

    /// The or-free rows a query cell vector expands to: a Cartesian expansion of
    /// an or-pattern at each cell's own top level. An or-pattern is a
    /// disjunction over the *same* column, so no constructor specialization
    /// happens here (that is `cover_useful`'s job); the rows keep the tuple
    /// elements' types.
    pub(crate) fn tuple_row_specializations<'p>(q: &[CoverCell<'p>]) -> Vec<Vec<CoverCell<'p>>> {
        let mut rows: Vec<Vec<CoverCell<'p>>> = vec![Vec::new()];
        for cell in q {
            let heads = Self::expand_head(cell);
            let mut next = Vec::new();
            for row in &rows {
                for head in &heads {
                    let mut r = row.clone();
                    r.push(head.clone());
                    next.push(r);
                }
            }
            rows = next;
        }
        rows
    }

    /// Or-free heads of a query cell (an or-pattern at the head expands to its
    /// alternatives).
    pub(crate) fn expand_head<'p>(cell: &CoverCell<'p>) -> Vec<CoverCell<'p>> {
        match cell {
            CoverCell::Wild => vec![CoverCell::Wild],
            CoverCell::Pat(p) => match &p.kind {
                PatKind::Or(alts) => alts
                    .iter()
                    .flat_map(|a| Self::expand_head(&CoverCell::Pat(a)))
                    .collect(),
                _ => vec![CoverCell::Pat(p)],
            },
        }
    }

    /// True when the cell matches every value of `ty`: `_`, or a bare binding
    /// (except over `Optional`/`Result`, where a bare binding extracts the
    /// payload and means `some`/`Ok`).
    pub(crate) fn is_wild_cell(&self, ty: TyId, cell: &CoverCell) -> bool {
        match cell {
            CoverCell::Wild => true,
            CoverCell::Pat(p) => match &p.kind {
                PatKind::Wild => true,
                PatKind::Binding { .. } => !matches!(
                    self.cx.kind(self.cx.resolve(ty)),
                    TyKind::Optional(_) | TyKind::Result(..)
                ),
                _ => false,
            },
        }
    }

    /// The constructor a non-wild cell denotes under `ty`, or `None` for a
    /// pattern that does not name a constructor of `ty`.
    pub(crate) fn cell_ctor(&self, ty: TyId, cell: &CoverCell) -> Option<CoverCtor> {
        let CoverCell::Pat(p) = cell else {
            return None;
        };
        match &p.kind {
            PatKind::Literal(Literal::Bool(b)) => Some(CoverCtor::Bool(*b)),
            PatKind::None => Some(CoverCtor::None),
            PatKind::Result { is_ok, .. } => Some(if *is_ok {
                CoverCtor::Ok
            } else {
                CoverCtor::Err
            }),
            PatKind::Tuple(_) => Some(CoverCtor::Tuple),
            PatKind::Enum { path, .. } => match self.cx.kind(self.cx.resolve(ty)).clone() {
                TyKind::Optional(_) => Some(CoverCtor::Some),
                TyKind::Enum(def, _) => {
                    find_enum_variant(self.defs, &self.tables, def, path).map(CoverCtor::Variant)
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// The finitely-enumerable constructors of `ty`, or `None` for a domain with
    /// no finite signature (integers, strings, floats, `char`, structs, classes,
    /// interfaces, `unknown`, Ã¢â‚¬Â¦). A tuple has a single constructor.
    pub(crate) fn cover_ctors(&self, ty: TyId) -> Option<Vec<CoverCtor>> {
        match self.cx.kind(self.cx.resolve(ty)).clone() {
            TyKind::Bool => Some(vec![CoverCtor::Bool(true), CoverCtor::Bool(false)]),
            TyKind::Optional(_) => Some(vec![CoverCtor::None, CoverCtor::Some]),
            TyKind::Result(..) => Some(vec![CoverCtor::Ok, CoverCtor::Err]),
            TyKind::Enum(def, _) => self
                .tables
                .enum_variants
                .get(&def)
                .map(|vs| vs.iter().map(|v| CoverCtor::Variant(*v)).collect()),
            TyKind::Tuple(_) => Some(vec![CoverCtor::Tuple]),
            _ => None,
        }
    }

    /// The number of fields of `ctor` under scrutinee type `ty`.
    pub(crate) fn cover_ctor_field_count(&self, ty: TyId, ctor: &CoverCtor) -> usize {
        match self.cx.kind(self.cx.resolve(ty)).clone() {
            TyKind::Optional(_) => usize::from(matches!(ctor, CoverCtor::Some)),
            TyKind::Result(..) => usize::from(matches!(ctor, CoverCtor::Ok | CoverCtor::Err)),
            TyKind::Enum(_, _) => match ctor {
                CoverCtor::Variant(v) => {
                    self.tables.variant_tys.get(v).map(|v| v.len()).unwrap_or(0)
                }
                _ => 0,
            },
            TyKind::Tuple(elems) => match ctor {
                CoverCtor::Tuple => elems.len(),
                _ => 0,
            },
            _ => 0,
        }
    }

    /// A wildcard for every field of `ctor`.
    pub(crate) fn wild_fields<'p>(&self, ty: TyId, ctor: &CoverCtor) -> Vec<CoverCell<'p>> {
        vec![CoverCell::Wild; self.cover_ctor_field_count(ty, ctor)]
    }

    /// The field types of `ctor` under scrutinee type `ty`.
    pub(crate) fn cover_ctor_fields(&mut self, ty: TyId, ctor: &CoverCtor) -> Vec<TyId> {
        match self.cx.kind(self.cx.resolve(ty)).clone() {
            TyKind::Optional(inner) => match ctor {
                CoverCtor::Some => vec![inner],
                _ => Vec::new(),
            },
            TyKind::Result(ok, err) => match ctor {
                CoverCtor::Ok => vec![ok],
                CoverCtor::Err => vec![err],
                _ => Vec::new(),
            },
            TyKind::Enum(_, _) => match ctor {
                CoverCtor::Variant(v) => self.enum_variant_payload_subst(ty, *v),
                _ => Vec::new(),
            },
            TyKind::Tuple(elems) => match ctor {
                CoverCtor::Tuple => elems,
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    /// The ways `cell` matches `ctor` under `ty`: one entry per matching
    /// alternative, each a vector of the constructor's field sub-cells. Empty
    /// when the pattern cannot match the constructor.
    pub(crate) fn cell_specializations<'p>(
        &self,
        ty: TyId,
        cell: &CoverCell<'p>,
        ctor: &CoverCtor,
    ) -> Vec<Vec<CoverCell<'p>>> {
        match cell {
            CoverCell::Wild => vec![self.wild_fields(ty, ctor)],
            CoverCell::Pat(p) => match &p.kind {
                PatKind::Or(alts) => alts
                    .iter()
                    .flat_map(|a| self.cell_specializations(ty, &CoverCell::Pat(a), ctor))
                    .collect(),
                PatKind::Wild => vec![self.wild_fields(ty, ctor)],
                PatKind::Binding { .. } => match self.cx.kind(self.cx.resolve(ty)).clone() {
                    TyKind::Optional(_) => {
                        if matches!(ctor, CoverCtor::Some) {
                            vec![vec![CoverCell::Pat(p)]]
                        } else {
                            Vec::new()
                        }
                    }
                    TyKind::Result(..) => {
                        if matches!(ctor, CoverCtor::Ok) {
                            vec![vec![CoverCell::Pat(p)]]
                        } else {
                            Vec::new()
                        }
                    }
                    _ => vec![self.wild_fields(ty, ctor)],
                },
                PatKind::Literal(Literal::Bool(b)) => {
                    if matches!(ctor, CoverCtor::Bool(c) if c == b) {
                        vec![Vec::new()]
                    } else {
                        Vec::new()
                    }
                }
                PatKind::None => {
                    if matches!(ctor, CoverCtor::None) {
                        vec![Vec::new()]
                    } else {
                        Vec::new()
                    }
                }
                PatKind::Enum {
                    path, args, fields, ..
                } => match ctor {
                    CoverCtor::Some => {
                        if path.as_ref() == "some" {
                            vec![args.iter().map(CoverCell::Pat).collect()]
                        } else {
                            Vec::new()
                        }
                    }
                    CoverCtor::Variant(v) => {
                        if self.defs.get(*v).name == *path {
                            // A structured pattern's product is its fields in declaration order.
                            let payload = crate::meta::payload_in_decl_order(
                                &self.tables,
                                *v,
                                fields.as_deref(),
                                args,
                            );
                            // A payload of the wrong arity is already reported (E0307/E0303/E0206)
                            // and covers the whole variant; a bare binding binds its field whole.
                            if payload.len() != self.cover_ctor_field_count(ty, ctor) {
                                vec![self.wild_fields(ty, ctor)]
                            } else {
                                vec![payload
                                    .into_iter()
                                    .map(|p| match p.kind {
                                        PatKind::Binding { .. } => CoverCell::Wild,
                                        _ => CoverCell::Pat(p),
                                    })
                                    .collect()]
                            }
                        } else {
                            Vec::new()
                        }
                    }
                    _ => Vec::new(),
                },
                PatKind::Result { is_ok, sub } => match ctor {
                    CoverCtor::Ok if *is_ok => vec![vec![CoverCell::Pat(sub)]],
                    CoverCtor::Err if !*is_ok => vec![vec![CoverCell::Pat(sub)]],
                    _ => Vec::new(),
                },
                PatKind::Tuple(ps) => {
                    if matches!(ctor, CoverCtor::Tuple) {
                        vec![ps.iter().map(CoverCell::Pat).collect()]
                    } else {
                        Vec::new()
                    }
                }
                _ => Vec::new(),
            },
        }
    }

    /// The constructors appearing in the matrix's first column (excluding
    /// wildcard rows).
    pub(crate) fn matrix_constructors(
        &self,
        matrix: &[Vec<CoverCell>],
        ty0: TyId,
    ) -> Vec<CoverCtor> {
        let mut out: Vec<CoverCtor> = Vec::new();
        for row in matrix {
            if self.is_wild_cell(ty0, &row[0]) {
                continue;
            }
            if let Some(c) = self.cell_ctor(ty0, &row[0]) {
                if !out.contains(&c) {
                    out.push(c);
                }
            }
        }
        out
    }

    /// True when `sigma` is the full constructor set of `ty` (a finite domain
    /// with every constructor present).
    pub(crate) fn cover_signature_complete(&self, ty: TyId, sigma: &[CoverCtor]) -> bool {
        match self.cover_ctors(ty) {
            Some(all) => all.iter().all(|c| sigma.contains(c)),
            None => false,
        }
    }

    /// The matrix specialized to `ctor`: rows whose first cell matches the
    /// constructor contribute the constructor's field sub-cells plus the rest.
    pub(crate) fn specialize_matrix<'p>(
        &self,
        matrix: &[Vec<CoverCell<'p>>],
        ctor: &CoverCtor,
        ty0: TyId,
    ) -> Vec<Vec<CoverCell<'p>>> {
        let mut out = Vec::new();
        for row in matrix {
            for sub in self.cell_specializations(ty0, &row[0], ctor) {
                let mut r = sub;
                r.extend(row[1..].iter().cloned());
                out.push(r);
            }
        }
        out
    }

    /// The default matrix: rows whose first cell is a wildcard, with that cell
    /// dropped.
    pub(crate) fn default_matrix<'p>(
        &self,
        matrix: &[Vec<CoverCell<'p>>],
        ty0: TyId,
    ) -> Vec<Vec<CoverCell<'p>>> {
        matrix
            .iter()
            .filter(|row| self.is_wild_cell(ty0, &row[0]))
            .map(|row| row[1..].to_vec())
            .collect()
    }

    /// The usefulness recursion (Maranget): true when some value matching `q` is
    /// matched by no row of `matrix`.
    pub(crate) fn cover_useful(
        &mut self,
        matrix: &[Vec<CoverCell>],
        types: &[TyId],
        q: &[CoverCell],
    ) -> bool {
        if types.is_empty() {
            return matrix.is_empty();
        }
        // A row's head may be an or-pattern once it is specialized into a payload
        // (`.Wrap(.A() | .B())`): expand it into one row per alternative so the
        // constructor scan sees only or-free heads.
        let expanded: Vec<Vec<CoverCell>> = matrix
            .iter()
            .flat_map(|row| {
                Self::expand_head(&row[0]).into_iter().map(move |head| {
                    let mut r = vec![head];
                    r.extend(row[1..].iter().cloned());
                    r
                })
            })
            .collect();
        let matrix = &expanded[..];
        let ty0 = types[0];
        for head in Self::expand_head(&q[0]) {
            if self.is_wild_cell(ty0, &head) {
                let sigma = self.matrix_constructors(matrix, ty0);
                if self.cover_signature_complete(ty0, &sigma) {
                    for c in &sigma {
                        let m = self.specialize_matrix(matrix, c, ty0);
                        let mut qq = self.wild_fields(ty0, c);
                        qq.extend(q[1..].iter().cloned());
                        let mut tt = self.cover_ctor_fields(ty0, c);
                        tt.extend(types[1..].iter().copied());
                        if self.cover_useful(&m, &tt, &qq) {
                            return true;
                        }
                    }
                } else {
                    let d = self.default_matrix(matrix, ty0);
                    if self.cover_useful(&d, &types[1..], &q[1..]) {
                        return true;
                    }
                }
            } else if let Some(c) = self.cell_ctor(ty0, &head) {
                let m = self.specialize_matrix(matrix, &c, ty0);
                let mut qq = self
                    .cell_specializations(ty0, &head, &c)
                    .into_iter()
                    .next()
                    .unwrap_or_default();
                qq.extend(q[1..].iter().cloned());
                let mut tt = self.cover_ctor_fields(ty0, &c);
                tt.extend(types[1..].iter().copied());
                if self.cover_useful(&m, &tt, &qq) {
                    return true;
                }
            } else {
                // shortcut: a sub-pattern with no constructor here (a literal, range or
                // struct pattern) is assumed reachable, so it is never reported E4602; the
                // matrix drops such rows, which only under-covers an infinite domain.
                return true;
            }
        }
        false
    }

    /// The finite outer domain of a scalar scrutinee, as `(label, bit)` pairs in
    /// a stable order. `None` when the domain is not enumerable here.
    pub(crate) fn scalar_domain(kind: &TyKind) -> Option<&'static [(&'static str, u8)]> {
        match kind {
            TyKind::Optional(_) => Some(&[("none", 1 << 0), ("some", 1 << 1)]),
            TyKind::Result(..) => Some(&[("Ok", 1 << 0), ("Err", 1 << 1)]),
            TyKind::Bool => Some(&[("true", 1 << 0), ("false", 1 << 1)]),
            _ => None,
        }
    }

    /// The outer-domain values a finite-domain pattern matches, as a bitmask
    /// over [`Self::scalar_domain`], plus whether the pattern is irrefutable for
    /// the scrutinee (a `_` or a bare binding over a non-`Optional`/`Result`
    /// scrutinee). A bare binding over `Optional`/`Result` extracts a payload,
    /// so it is refutable and covers only the present/`Ok` value; a guarded
    /// pattern contributes nothing (the caller passes `contributes`).
    pub(crate) fn scalar_pattern_coverage(kind: &TyKind, pat: &Pat) -> (bool, u8) {
        match &pat.kind {
            PatKind::Wild => (true, 0b11),
            PatKind::Binding { .. } => match kind {
                TyKind::Optional(_) => (false, 1 << 1),
                TyKind::Result(..) => (false, 1 << 0),
                _ => (true, 0b11),
            },
            PatKind::None => (false, 1 << 0),
            PatKind::Enum { path, .. } => match kind {
                TyKind::Optional(_) => match path.as_ref() {
                    "some" => (false, 1 << 1),
                    // Phase 46 rev 27: a dotted `.none` is E4614, but it still
                    // covers the absent value, so one mistake is one error.
                    "none" => (false, 1 << 0),
                    _ => (false, 0),
                },
                TyKind::Result(..) => match path.as_ref() {
                    "Ok" => (false, 1 << 0),
                    "Err" => (false, 1 << 1),
                    _ => (false, 0),
                },
                _ => (false, 0),
            },
            PatKind::Result { is_ok, .. } => {
                if *is_ok {
                    (false, 1 << 0)
                } else {
                    (false, 1 << 1)
                }
            }
            PatKind::Literal(Literal::Bool(b)) => (false, if *b { 1 << 0 } else { 1 << 1 }),
            PatKind::Or(alts) => {
                let mut bits = 0;
                let mut irrefutable = false;
                for alt in alts {
                    let (i, b) = Self::scalar_pattern_coverage(kind, alt);
                    bits |= b;
                    irrefutable |= i;
                }
                (irrefutable, bits)
            }
            _ => (false, 0),
        }
    }

    /// Coverage over a finite scalar domain (`Optional`/`Result`/`bool`). An
    /// irrefutable `_`/bare binding or an `else` fallback covers the whole
    /// domain; otherwise every value must be covered explicitly. Missing values
    /// are **E0311**; an arm after an established fallback is **E4602**.
    pub(crate) fn check_finite_match_exhaustive(
        &mut self,
        kind: &TyKind,
        arms: &[MatchArm],
        span: Span,
    ) {
        let Some(domain) = Self::scalar_domain(kind) else {
            return;
        };
        let all: u8 = domain.iter().fold(0, |acc, (_, bit)| acc | bit);
        let mut covered: u8 = 0;
        let mut irrefutable_seen = false;
        for arm in arms {
            if irrefutable_seen {
                self.errors.push(
                    Diagnostic::error("E4602", "unreachable `match` arm").with_primary(
                        arm.pat.span,
                        "this arm can never be selected: an earlier arm already matches every value",
                    ),
                );
                continue;
            }
            if arm.is_else {
                if arm.guard.is_none() {
                    irrefutable_seen = true;
                }
                continue;
            }
            // A guarded arm may fail: it never contributes coverage.
            if arm.guard.is_some() {
                continue;
            }
            let (irrefutable, bits) = Self::scalar_pattern_coverage(kind, &arm.pat);
            covered |= bits;
            if irrefutable {
                irrefutable_seen = true;
            }
        }
        if irrefutable_seen || covered == all {
            return;
        }
        let missing: Vec<&str> = domain
            .iter()
            .filter(|(_, bit)| covered & bit == 0)
            .map(|(name, _)| *name)
            .collect();
        let names = missing
            .iter()
            .map(|n| format!("`{n}`"))
            .collect::<Vec<_>>()
            .join(", ");
        let message = if missing.len() == 1 {
            format!("non-exhaustive `match`: {} is not covered", names)
        } else {
            format!("non-exhaustive `match`: {names} are not covered")
        };
        self.errors.push(
            Diagnostic::error("E0311", message)
                .with_primary(span, "add a `_` arm or match the remaining values"),
        );
    }

    /// True when `pat` matches every value of a scalar/tuple scrutinee, so it
    /// can stand as the coverage fallback: `_`, a bare binding over a
    /// non-`Optional`/`Result` scrutinee, or a tuple whose every element is
    /// irrefutable. A literal, a variant, `some`/`Ok`/`Err`/`none`, and a
    /// refutable tuple element make the pattern refutable.
    pub(crate) fn pattern_irrefutable_for(&mut self, pat: &Pat, scrut_ty: TyId) -> bool {
        let resolved = self.cx.resolve(scrut_ty);
        match &pat.kind {
            PatKind::Wild => true,
            PatKind::Binding { .. } => !matches!(
                self.cx.kind(resolved),
                TyKind::Optional(_) | TyKind::Result(..)
            ),
            PatKind::Tuple(elems) => match self.cx.kind(resolved).clone() {
                TyKind::Tuple(tys) if tys.len() == elems.len() => elems
                    .iter()
                    .zip(tys.iter())
                    .all(|(p, t)| self.pattern_irrefutable_for(p, *t)),
                _ => false,
            },
            _ => false,
        }
    }

    /// Coverage for a scalar domain with no enumerable coverage: only an
    /// irrefutable `_`/bare binding or an `else` fallback satisfies
    /// exhaustiveness. Missing it is **E0311**.
    pub(crate) fn check_fallback_match_exhaustive(
        &mut self,
        scrut_ty: TyId,
        arms: &[MatchArm],
        span: Span,
    ) {
        let mut irrefutable_seen = false;
        for arm in arms {
            if irrefutable_seen {
                self.errors.push(
                    Diagnostic::error("E4602", "unreachable `match` arm").with_primary(
                        arm.pat.span,
                        "this arm can never be selected: an earlier arm already matches every value",
                    ),
                );
                continue;
            }
            if arm.is_else {
                if arm.guard.is_none() {
                    irrefutable_seen = true;
                }
                continue;
            }
            if arm.guard.is_some() {
                continue;
            }
            if self.pattern_irrefutable_for(&arm.pat, scrut_ty) {
                irrefutable_seen = true;
            }
        }
        if irrefutable_seen {
            return;
        }
        self.errors.push(
            Diagnostic::error("E0311", "non-exhaustive `match`")
                .with_primary(span, "add a `_` arm or an `else` fallback"),
        );
    }

    /// Coverage over a user-defined enum (Phase 46 Ã‚Â§5.5, rev 5; gap A46-11).
    /// The scrutinee is one column of the usefulness matrix ([`Self::cover_useful`]),
    /// so a variant is covered only by the payload values its arms match: `.Pair(a, 0)`
    /// does not cover `Pair` (`Pair(_, 1)` is missed) and `.Move(.Up, let n)` does not
    /// cover `Move` (`Move(.Down, _)` is missed). Missing values are **E0311**, listing
    /// the variants that still have an uncovered value; an arm no value can select is
    /// **E4602**.
    ///
    /// A guarded arm does not contribute to coverage (Phase 46 Ã‚Â§5.5, conservative): it
    /// may fail, so it covers nothing and establishes no irrefutable fallback. It is
    /// still unreachable after an earlier irrefutable arm (E4602), and a guarded variant
    /// arm no value can select is reported too.
    ///
    /// Phase 46 rev 8: an unguarded `else` fallback arm (`arm.is_else`) covers the whole
    /// domain exactly like an irrefutable `_`/bare binding; a single trailing `else` is
    /// permitted even when the domain is already covered, while any arm after an
    /// established fallback (including a second `else`) is E4602. An `else` with a guard
    /// is rejected at parse time (E4612) and defensively does not establish the fallback.
    pub(crate) fn check_enum_match_exhaustive(
        &mut self,
        scrut: TyId,
        def: DefId,
        variants: &[DefId],
        arms: &[MatchArm],
        span: Span,
    ) {
        let types = [scrut];
        let mut matrix: Vec<Vec<CoverCell>> = Vec::new();
        // Once an irrefutable `_`/bare binding or an `else` fallback is seen it
        // matches every remaining value, so no later arm can be selected.
        let mut irrefutable_seen = false;
        for arm in arms {
            if irrefutable_seen {
                self.errors.push(
                    Diagnostic::error("E4602", "unreachable `match` arm").with_primary(
                        arm.pat.span,
                        "this arm can never be selected: an earlier arm already matches every value",
                    ),
                );
                continue;
            }
            // Phase 46 rev 8: the `else` fallback covers the whole outer domain.
            // SPEC-GAP: invariant 1 says "an unreachable `else` arm is
            // permitted" without distinguishing an `else` that is final and
            // merely redundant (permitted, e.g. `A() B() else`) from an `else`
            // that follows an already-established irrefutable fallback. The
            // conservative reading chosen here: only the final `else` whose
            // earlier arms are all specific is permitted; any arm after an
            // established fallback, including a second `else`, is E4602. See
            // the G07 `else`-arm delivery report.
            if arm.is_else {
                if arm.guard.is_none() {
                    irrefutable_seen = true;
                }
                continue;
            }
            // A guarded arm may fail: it never covers a value and never
            // establishes the irrefutable fallback.
            let contributes = arm.guard.is_none();
            // An or-pattern covers the union of its alternatives; an irrefutable
            // alternative (`_`/bare binding) covers the whole domain, and every
            // alternative after it is unreachable.
            let alts: Vec<&Pat> = match &arm.pat.kind {
                PatKind::Or(alts) => alts.iter().collect(),
                _ => vec![&arm.pat],
            };
            let mut or_irrefutable = false;
            for alt in alts {
                if or_irrefutable {
                    self.errors.push(
                        Diagnostic::error("E4602", "unreachable or-pattern alternative")
                            .with_primary(
                                alt.span,
                                "an earlier alternative already matches every value",
                            ),
                    );
                    continue;
                }
                let variant = match &alt.kind {
                    PatKind::Wild | PatKind::Binding { .. } => {
                        or_irrefutable = true;
                        continue;
                    }
                    PatKind::Enum { path, .. } => {
                        match find_enum_variant(self.defs, &self.tables, def, path) {
                            Some(variant) => variant,
                            None => continue,
                        }
                    }
                    // Literal/tuple/struct/`None`/`Result` arms cover no enum
                    // variant (a `None`/`Result` head against an enum is already
                    // not a variant match).
                    _ => continue,
                };
                if !self.cover_useful(&matrix, &types, &[CoverCell::Pat(alt)]) {
                    let name = self.defs.get(variant).name.clone();
                    let detail = if alt.span == arm.pat.span {
                        "this variant was matched by an earlier arm"
                    } else {
                        "this variant was matched by an earlier arm or alternative"
                    };
                    self.errors.push(
                        Diagnostic::error("E4602", format!("variant `{name}` is already covered"))
                            .with_primary(alt.span, detail),
                    );
                }
                if contributes {
                    matrix.push(vec![CoverCell::Pat(alt)]);
                }
            }
            if contributes && or_irrefutable {
                irrefutable_seen = true;
            }
        }
        if irrefutable_seen {
            // The fallback (an irrefutable `_`/bare binding or the `else`
            // fallback, Phase 46 rev 8) covers the whole outer domain; no
            // missing variants. A trailing fallback after full explicit
            // coverage is permitted (invariant 1: an unreachable `else` arm is
            // permitted), so it is not reported here.
            return;
        }
        if !self.cover_useful(&matrix, &types, &[CoverCell::Wild]) {
            return;
        }
        // A variant is missing when some value of its payload is still uncovered.
        let mut missing: Vec<Symbol> = Vec::new();
        for v in variants {
            let ctor = CoverCtor::Variant(*v);
            let rows = self.specialize_matrix(&matrix, &ctor, scrut);
            let fields = self.cover_ctor_fields(scrut, &ctor);
            let wild = self.wild_fields(scrut, &ctor);
            if self.cover_useful(&rows, &fields, &wild) {
                missing.push(self.defs.get(*v).name.clone());
            }
        }
        if missing.is_empty() {
            return;
        }
        let message = if missing.len() == 1 {
            format!(
                "non-exhaustive `match`: variant `{}` is not covered",
                missing[0]
            )
        } else {
            let names = missing
                .iter()
                .map(|n| format!("`{n}`"))
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "non-exhaustive `match`: {} variants are not covered ({names})",
                missing.len()
            )
        };
        self.errors.push(
            Diagnostic::error("E0311", message)
                .with_primary(span, "add a `_` arm or match the remaining variants"),
        );
    }
}
