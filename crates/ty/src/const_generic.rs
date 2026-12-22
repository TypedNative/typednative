//! Phase 54 increment 54.1 — the canonical const-value model.
//!
//! One normalized representation for a value used as a generic const argument
//! (`docs/plans/phase-54-fixed-arrays-const-generics.md` §2.2–§2.3). This is the
//! identity half of the const core: two const arguments identify the same
//! instantiation exactly when their canonical forms are equal.
//!
//! The v1 const domain is `usize` only (§2.2 item 2), so [`ConstValue`] carries
//! one typed scalar and the "declared scalar type" is part of the value, not an
//! afterthought — `2usize` and a (future) `2i32` are different values. Rejecting
//! a non-`usize` argument at the const-parameter boundary (**E5402**) is the
//! caller's job, not this model's.
//!
//! A const argument is not always a literal: a generic declaration may spell
//! `Array<T, N>` or `Array<T, N + 1>`. [`ConstTerm`] keeps that expression, and
//! [`normalize`] applies the *limited* normalization §2.3 item 4 freezes —
//! constant folding, overflow-checked arithmetic, canonical literals, and only
//! the named identity eliminations `N + 0 → N`, `0 + N → N`, `N * 1 → N`. It
//! deliberately does not reorder (`N + 1` and `1 + N` stay distinct) and does
//! not solve (`N + 1 = 5` is not inferred); §2.3 item 4 forbids promising either.

use std::fmt;

use resolve::DefId;

/// A canonical compile-time value usable as a generic const argument.
///
/// v1 has exactly one kind (`usize`); further kinds are added only through a
/// Phase 54 revision (P54-02/P54-03), so this is an enum rather than a bare
/// integer to keep the identity rule explicit at every use.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ConstValue {
    /// A non-negative integer in the canonical size domain (§2.2 item 4).
    Usize(u64),
}

impl ConstValue {
    /// The canonical display form used in diagnostics and instance names (§2.3
    /// item 1). A typed rendering so a future second kind cannot collide with a
    /// `usize` of the same numeric value.
    pub fn render(self) -> String {
        match self {
            ConstValue::Usize(v) => format!("{v}"),
        }
    }
}

/// A const argument: a canonical value, a generic const parameter, or a
/// recognized operation over either.
///
/// Only the operators §2.3 item 4 names are represented (`+`, `*`); any richer
/// expression is evaluated before it becomes a const argument.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum ConstTerm {
    Value(ConstValue),
    /// A generic const parameter, by stable parameter id (54.2 assigns these).
    Param(u32),
    Add(Box<ConstTerm>, Box<ConstTerm>),
    Mul(Box<ConstTerm>, Box<ConstTerm>),
    /// The byte size of a type (`T.Size`, Phase 54 §2.3 item 1 / 1b). **Opaque**
    /// to [`normalize`]: the pure normal form has no layout context, so a
    /// context-aware [`materialize_const_term`] folds it to a `Value` once the
    /// operand is concrete.
    SizeOf(crate::kind::TyId),
    /// The byte alignment of a type (`T.Align`) — the [`ConstTerm::SizeOf`]
    /// counterpart.
    AlignOf(crate::kind::TyId),
}

/// The canonical form of `term` under §2.3 item 4's limited normalization.
///
/// Sub-terms are normalized first; then, for `+`, two literal operands fold with
/// checked arithmetic and `N + 0`/`0 + N` collapse to `N`; for `*`, two literals
/// fold and `N * 1` collapses to `N`. An overflowing literal fold is *not*
/// performed (the caller reports **E0314**/**E5403**); the term is left as-is so
/// no silent wrap can enter identity.
pub fn normalize(term: &ConstTerm) -> ConstTerm {
    match term {
        ConstTerm::Value(v) => ConstTerm::Value(*v),
        ConstTerm::Param(id) => ConstTerm::Param(*id),
        ConstTerm::Add(a, b) => {
            let a = normalize(a);
            let b = normalize(b);
            if let (Some(ConstValue::Usize(x)), Some(ConstValue::Usize(y))) =
                (as_value(&a), as_value(&b))
            {
                if let Some(sum) = x.checked_add(y) {
                    return ConstTerm::Value(ConstValue::Usize(sum));
                }
            }
            // Identity elimination, in the exact set §2.3 item 4 names. No
            // operand reordering: `N + 1` and `1 + N` must not identify.
            if is_usize(&b, 0) {
                return a;
            }
            if is_usize(&a, 0) {
                return b;
            }
            ConstTerm::Add(Box::new(a), Box::new(b))
        }
        ConstTerm::Mul(a, b) => {
            let a = normalize(a);
            let b = normalize(b);
            if let (Some(ConstValue::Usize(x)), Some(ConstValue::Usize(y))) =
                (as_value(&a), as_value(&b))
            {
                if let Some(product) = x.checked_mul(y) {
                    return ConstTerm::Value(ConstValue::Usize(product));
                }
            }
            // Only `N * 1 → N` is named by §2.3 item 4 (not `1 * N`, which would
            // be a commutativity promise the spec withholds).
            if is_usize(&b, 1) {
                return a;
            }
            ConstTerm::Mul(Box::new(a), Box::new(b))
        }
        // Phase 54 §2.3 item 1 / 1b: a layout-dependent term is opaque here.
        ConstTerm::SizeOf(ty) => ConstTerm::SizeOf(*ty),
        ConstTerm::AlignOf(ty) => ConstTerm::AlignOf(*ty),
    }
}

/// Whether two const terms are the *same* const argument after normalization.
/// This is the relation generic instance identity keys on (§2.3 item 5): equal
/// canonical forms dedup to one instance, different ones must never alias.
pub fn canonical_eq(a: &ConstTerm, b: &ConstTerm) -> bool {
    normalize(a) == normalize(b)
}

/// The canonical value of a fully-concrete term, or `None` for a term that still
/// mentions a parameter (or an unperformed overflow fold).
pub fn as_value(term: &ConstTerm) -> Option<ConstValue> {
    match normalize(term) {
        ConstTerm::Value(v) => Some(v),
        _ => None,
    }
}

impl ConstTerm {
    /// A concrete `usize` const argument — the canonical form of an integer
    /// literal or an evaluated fixed-array length. `n` is clamped at 0: a
    /// negative length is **E5403**, reported before it reaches this constructor.
    pub fn usize(n: i64) -> ConstTerm {
        ConstTerm::Value(ConstValue::Usize(n.max(0) as u64))
    }
}

/// The concrete `usize` value of a term, or `None` when it still mentions a
/// parameter (a symbolic length or const argument, phase-54 §2.8 item 2).
pub fn as_usize(term: &ConstTerm) -> Option<i64> {
    as_value(term).map(|ConstValue::Usize(v)| v as i64)
}

/// Phase 54 §2.3 item 1 / 1b: folds an opaque [`ConstTerm::SizeOf`] /
/// [`ConstTerm::AlignOf`] to a value once its operand is **concrete**, recursing
/// through `Add`/`Mul`; a still-symbolic or unmaterialized term is left as-is.
///
/// This is the one place a layout-dependent term meets the layout context, so
/// [`normalize`] stays a pure, context-free normal form. Callers run it after a
/// substitution (checker, instance registry, MIR) — a bare `Opt` of `Value`.
pub fn materialize_const_term(
    cx: &crate::cx::TyCtx,
    tables: &crate::tables::TypeTables,
    term: &ConstTerm,
) -> ConstTerm {
    match term {
        ConstTerm::Value(v) => ConstTerm::Value(*v),
        ConstTerm::Param(p) => ConstTerm::Param(*p),
        ConstTerm::SizeOf(ty) | ConstTerm::AlignOf(ty) => {
            let is_align = matches!(term, ConstTerm::AlignOf(_));
            let resolved = cx.resolve(*ty);
            if !crate::layout::is_concrete(cx, resolved) {
                return term.clone();
            }
            let (size, align) = crate::layout::size_align(tables, cx, resolved);
            ConstTerm::Value(ConstValue::Usize(if is_align {
                align as u64
            } else {
                size as u64
            }))
        }
        ConstTerm::Add(a, b) => normalize(&ConstTerm::Add(
            Box::new(materialize_const_term(cx, tables, a)),
            Box::new(materialize_const_term(cx, tables, b)),
        )),
        ConstTerm::Mul(a, b) => normalize(&ConstTerm::Mul(
            Box::new(materialize_const_term(cx, tables, a)),
            Box::new(materialize_const_term(cx, tables, b)),
        )),
    }
}

fn is_usize(term: &ConstTerm, want: u64) -> bool {
    matches!(term, ConstTerm::Value(ConstValue::Usize(v)) if *v == want)
}

impl fmt::Display for ConstTerm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match normalize(self) {
            ConstTerm::Value(v) => f.write_str(&v.render()),
            ConstTerm::Param(id) => write!(f, "P{id}"),
            ConstTerm::Add(a, b) => write!(f, "{a} + {b}"),
            ConstTerm::Mul(a, b) => write!(f, "{a} * {b}"),
            ConstTerm::SizeOf(ty) => write!(f, "SizeOf({})", ty.0),
            ConstTerm::AlignOf(ty) => write!(f, "AlignOf({})", ty.0),
        }
    }
}

/// A generic instance's canonical const-substitution list (phase-54 §2.3 item 5)
/// — the const half of [`MonoInstanceId`]. Order is significant: `Array<T, 2, 3>`
/// and `Array<T, 3, 2>` are different argument lists. A term may be symbolic
/// (`Array<T, N>` inside a generic body) or concrete (`Array<u8, 3>`); each is
/// normalized on construction, so equivalent arguments dedup.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct ConstSubsts(Vec<ConstTerm>);

impl ConstSubsts {
    /// Wraps a const-argument list, normalizing each term (§2.3 items 2/4) so
    /// identity compares canonical forms.
    pub fn new(values: Vec<ConstTerm>) -> Self {
        ConstSubsts(values.iter().map(normalize).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn iter(&self) -> std::slice::Iter<'_, ConstTerm> {
        self.0.iter()
    }
}

impl fmt::Display for ConstSubsts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[")?;
        for (i, term) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            write!(f, "{term}")?;
        }
        f.write_str("]")
    }
}

/// The identity key of a monomorphized generic instance (phase-54 §2.3 item 5):
/// `GenericDefId + TypeSubsts + CanonicalConstSubsts`. Two instantiations that
/// differ only in a normalized const argument MUST NOT share this key — the
/// "different `N` never aliases" rule at the representation level. Wiring it into
/// the live generic-instance registry (`TyKind::Struct(def, substs)`) is 54.4.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct MonoInstanceId {
    pub def: DefId,
    pub types: Vec<crate::kind::TyId>,
    pub consts: ConstSubsts,
}

impl MonoInstanceId {
    pub fn new(def: DefId, types: Vec<crate::kind::TyId>, consts: ConstSubsts) -> Self {
        MonoInstanceId { def, types, consts }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(id: u32) -> ConstTerm {
        ConstTerm::Param(id)
    }
    fn u(v: u64) -> ConstTerm {
        ConstTerm::Value(ConstValue::Usize(v))
    }
    fn add(a: ConstTerm, b: ConstTerm) -> ConstTerm {
        ConstTerm::Add(Box::new(a), Box::new(b))
    }
    fn mul(a: ConstTerm, b: ConstTerm) -> ConstTerm {
        ConstTerm::Mul(Box::new(a), Box::new(b))
    }

    #[test]
    fn materialize_folds_a_concrete_size_of() {
        // Phase 54 §2.3 item 1 / 1b: a concrete `SizeOf`/`AlignOf` folds to a
        // value; an unresolved operand is left opaque.
        let mut cx = crate::cx::TyCtx::new();
        let tables = crate::tables::TypeTables::default();
        let i32_ty = cx.i32_id();
        assert_eq!(
            materialize_const_term(&cx, &tables, &ConstTerm::SizeOf(i32_ty)),
            u(4)
        );
        assert_eq!(
            materialize_const_term(&cx, &tables, &ConstTerm::AlignOf(i32_ty)),
            u(4)
        );
        let opaque = cx.mk(crate::kind::TyKind::Param(resolve::DefId(0)));
        assert_eq!(
            materialize_const_term(&cx, &tables, &ConstTerm::SizeOf(opaque)),
            ConstTerm::SizeOf(opaque)
        );
    }

    #[test]
    fn equal_normalized_constants_are_canonical() {
        // Fully concrete: `2 + 2` denotes the same argument as `4`.
        assert!(canonical_eq(&add(u(2), u(2)), &u(4)));
        // `N + 0` and `0 + N` both denote `N`.
        assert!(canonical_eq(&add(n(0), u(0)), &n(0)));
        assert!(canonical_eq(&add(u(0), n(0)), &n(0)));
        // `N * 1` denotes `N`.
        assert!(canonical_eq(&mul(n(0), u(1)), &n(0)));
    }

    #[test]
    fn different_constants_are_not_canonical() {
        assert!(!canonical_eq(&u(3), &u(4)));
        assert!(!canonical_eq(&n(0), &n(1)));
    }

    #[test]
    fn no_commutative_reordering_is_promised() {
        // §2.3 item 4: `N + 1` and `1 + N` NEED NOT identify.
        assert!(!canonical_eq(&add(n(0), u(1)), &add(u(1), n(0))));
        // And `1 * N` is not the named identity, so it stays distinct from `N`.
        assert!(!canonical_eq(&mul(u(1), n(0)), &n(0)));
    }

    #[test]
    fn no_arithmetic_solving_is_promised() {
        // `N + 1 = 5` must not be inferred (§2.3 item 4 / P54-13).
        assert!(!canonical_eq(&add(n(0), u(1)), &u(5)));
        // A symbolic term has no canonical value.
        assert_eq!(as_value(&add(n(0), u(4))), None);
    }

    #[test]
    fn overflow_is_not_folded_into_identity() {
        // `u64::MAX + 1` must not wrap to `0` and silently alias `Array<_, 0>`.
        let over = add(u(u64::MAX), u(1));
        assert_eq!(normalize(&over), over);
        assert!(!canonical_eq(&over, &u(0)));
        assert_eq!(as_value(&u(7)), Some(ConstValue::Usize(7)));
    }

    #[test]
    fn equivalence_dedups_but_difference_never_aliases() {
        // Equivalent canonical arguments dedup to one term.
        assert_eq!(normalize(&add(u(2), u(2))), u(4));
        // Distinct values stay distinct terms.
        assert_ne!(normalize(&u(4)), normalize(&u(5)));
    }

    #[test]
    fn canonical_display_formats_symbolically() {
        assert_eq!(u(4).to_string(), "4");
        assert_eq!(n(0).to_string(), "P0");
        assert_eq!(add(n(0), u(1)).to_string(), "P0 + 1");
        // Display shows the normalized form.
        assert_eq!(mul(n(0), u(1)).to_string(), "P0");
    }

    #[test]
    fn const_substs_are_canonical_and_ordered() {
        // The const half of generic identity (phase-54 §2.3 item 5): order is
        // significant and values compare by canonical equality.
        let a = ConstSubsts::new(vec![u(4)]);
        assert_eq!(a, ConstSubsts::new(vec![u(4)]));
        assert_ne!(a, ConstSubsts::new(vec![u(5)]));
        assert_ne!(a, ConstSubsts::new(vec![u(4), u(4)]));
        // Normalization is applied on construction: `N + 0` dedups to `N`.
        assert_eq!(
            ConstSubsts::new(vec![add(n(0), u(0))]),
            ConstSubsts::new(vec![n(0)])
        );
        assert_eq!(a.len(), 1);
        assert!(!a.is_empty());
        assert!(ConstSubsts::default().is_empty());
        assert_eq!(a.to_string(), "[4]");
    }

    #[test]
    fn instance_identity_distinguishes_const_arguments() {
        // `Array<T, 3>` and `Array<T, 4>` MUST NOT share an instance
        // (phase-54 §2.1 item 1 / §2.3 item 5): same def and type substs, a
        // different canonical const argument yields a different key.
        let three = MonoInstanceId::new(DefId(7), Vec::new(), ConstSubsts::new(vec![u(3)]));
        let four = MonoInstanceId::new(DefId(7), Vec::new(), ConstSubsts::new(vec![u(4)]));
        assert_ne!(three, four);
        // Equivalent canonical arguments dedup to one key.
        let three_again = MonoInstanceId::new(DefId(7), Vec::new(), ConstSubsts::new(vec![u(3)]));
        assert_eq!(three, three_again);
    }

    #[test]
    fn generic_identity_distinguishes_const_arguments_at_the_type_level() {
        // Phase 54 §2.1 item 1 / §2.3 item 5: `Fixed<3>` and `Fixed<4>` MUST NOT
        // be the same type, while `Fixed<3>` named twice MUST dedup. Interning
        // hashes the whole `GenericArgs`, so the const channel participates in
        // type identity, not a side table.
        use crate::cx::TyCtx;
        use crate::kind::{GenericArgs, TyKind};

        let mut cx = TyCtx::new();
        let def = DefId(1);
        let fixed = |cx: &mut TyCtx, n: u64| {
            cx.mk(TyKind::Struct(
                def,
                GenericArgs {
                    types: Vec::new(),
                    consts: ConstSubsts::new(vec![ConstTerm::Value(ConstValue::Usize(n))]),
                },
            ))
        };
        let three = fixed(&mut cx, 3);
        let four = fixed(&mut cx, 4);
        let three_again = fixed(&mut cx, 3);
        assert_ne!(three, four);
        assert_eq!(three, three_again);
    }
}
