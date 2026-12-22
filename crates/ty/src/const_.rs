use std::collections::HashSet;

use crate::cx::TyCtx;
use crate::kind::{TyId, TyKind};
use crate::meta::{needs_drop_of, type_attr_present, type_fields_of};
use crate::tables::{StructInstance, TypeTables};

/// A folded compile-time constant value (Phase 42, Layer B).
#[derive(Clone, Debug, PartialEq)]
pub enum ConstVal {
    Int(i64),
    Float(f64),
    Bool(bool),
    Char(char),
    Str(String),
    /// A folded aggregate value (struct/tuple/array elements in declaration
    /// order; Phase 45 increment 8). Only program-storage initializers may
    /// carry it today — a `const` declaration rejects it with **E4213**
    /// (aggregate `const` materialization is deferred, G10).
    Aggregate(Vec<ConstVal>),
    /// The `Uninitialized` lifecycle state as a compile-time value — the
    /// folded form of `undefined` (Phase 45, frozen decision 4). It is never
    /// an observable runtime value; codegen materializes it as zero-filled
    /// storage.
    Undef,
}

impl ConstVal {
    /// True for folded struct/tuple/array values (Phase 45 increment 8).
    pub fn is_aggregate(&self) -> bool {
        matches!(self, ConstVal::Aggregate(_))
    }
}

/// Why a type fails `ConstEligible<T>` (Phase 45, design §3.3).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConstIneligible {
    /// The type has (or transitively contains) `@fixed_address` identity.
    FixedAddress,
    /// The type requires destruction (`NeedsDrop`).
    NeedsDrop,
    /// The type is a view of heap storage that its owner keeps alive (a slice, Phase 54
    /// §2.2 item 3). Static storage cannot hold it, though it needs no drop.
    HeapView,
}

impl ConstIneligible {
    /// The systemic reason cited by **E4503**.
    pub fn reason(self) -> &'static str {
        match self {
            ConstIneligible::FixedAddress => {
                "a `@fixed_address` type has stable address identity and may not be a `const`"
            }
            ConstIneligible::NeedsDrop => {
                "a `NeedsDrop` type has a destruction obligation and may not be a `const`"
            }
            ConstIneligible::HeapView => "a type that refers to heap storage may not be a `const`",
        }
    }

    /// The reason a local static of this type is rejected (Phase 45, **E4510**).
    pub fn local_static_reason(self) -> &'static str {
        match self {
            ConstIneligible::FixedAddress => {
                "a `@fixed_address` type has stable address identity; `static` does not imply \
                 `@fixed_address`"
            }
            ConstIneligible::NeedsDrop => {
                "a `NeedsDrop` type has a destruction obligation and is not valid local-static \
                 storage in this increment"
            }
            ConstIneligible::HeapView => {
                "a type that refers to heap storage; static storage cannot hold it"
            }
        }
    }
}

/// True when `ty` carries the attribute `name` on its own declaration or on any
/// inline component, structurally and transitively (Phase 36 §5, Phase 45
/// design §3.3). One walk backs [`fixed_address_of`] and [`fixed_after_pin_of`].
fn structural_attr_of(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    ty: TyId,
    name: &str,
) -> bool {
    fn go(
        cx: &TyCtx,
        tables: &TypeTables,
        instances: &[StructInstance],
        ty: TyId,
        name: &str,
        seen: &mut HashSet<TyId>,
    ) -> bool {
        let resolved = cx.resolve(ty);
        // Exact, not depth-capped: every composition here is an OR, so a type
        // already explored without a hit cannot hit now, and a by-value cycle
        // (E2201) terminates at the revisit.
        if !seen.insert(resolved) {
            return false;
        }
        match cx.kind(resolved).clone() {
            TyKind::PackElement(inner, _) => go(cx, tables, instances, inner, name, seen),
            TyKind::Distinct(def) => {
                if type_attr_present(tables, def, name) {
                    return true;
                }
                match tables.distinct_base.get(&def) {
                    Some(base) => go(cx, tables, instances, *base, name, seen),
                    None => false,
                }
            }
            // The slice descriptor is inline `(ptr, len)` and its elements are not
            // moved with it (P37.6.4), so neither an element's `@fixed_address`
            // (A37-02) nor its `@fixed_after_pin` (A37-07, phase 37 rev 8) makes
            // the descriptor fixed. Inline containers still propagate both.
            TyKind::Slice(_) | TyKind::OwnedSlice(_)
                if name == "fixed_address" || name == "fixed_after_pin" =>
            {
                false
            }
            TyKind::Array(inner, _)
            | TyKind::Slice(inner)
            | TyKind::OwnedSlice(inner)
            | TyKind::Optional(inner)
            | TyKind::Vector(inner, _)
            | TyKind::Simd(inner, _)
            | TyKind::Matrix(inner, _, _)
            | TyKind::Range(inner, _)
            | TyKind::RangeTo(inner, _)
            | TyKind::RangeFrom(inner) => go(cx, tables, instances, inner, name, seen),
            TyKind::Result(ok, err) => {
                go(cx, tables, instances, ok, name, seen)
                    || go(cx, tables, instances, err, name, seen)
            }
            TyKind::Tuple(elems)
            | TyKind::PackTuple {
                fixed: elems,
                pack: None,
            } => elems
                .iter()
                .any(|t| go(cx, tables, instances, *t, name, seen)),
            TyKind::PackTuple {
                fixed,
                pack: Some(pack),
            } => {
                fixed
                    .iter()
                    .any(|t| go(cx, tables, instances, *t, name, seen))
                    || go(cx, tables, instances, pack, name, seen)
            }
            TyKind::Struct(def, _) | TyKind::Enum(def, _) => {
                if type_attr_present(tables, def, name) {
                    return true;
                }
                type_fields_of(cx, tables, instances, resolved)
                    .iter()
                    .any(|(_, field)| go(cx, tables, instances, *field, name, seen))
            }
            _ => false,
        }
    }
    go(cx, tables, instances, ty, name, &mut HashSet::new())
}

/// True when `ty` has stable address identity, structurally and transitively
/// (Phase 45, design §3.3): its own `@fixed_address` or any component's.
pub fn fixed_address_of(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    ty: TyId,
) -> bool {
    structural_attr_of(cx, tables, instances, ty, "fixed_address")
}

/// True when `ty` is `@fixed_after_pin` on its own declaration or transitively
/// through any inline component (Phase 36 §5, design address-pinning-relocation
/// §16): a container of a `@fixed_after_pin` value cannot be unpinned either.
/// Parallel to [`fixed_address_of`], which the same walk already backed.
pub fn fixed_after_pin_of(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    ty: TyId,
) -> bool {
    structural_attr_of(cx, tables, instances, ty, "fixed_after_pin")
}

/// The systemic reason `ty` is not `ConstEligible<T>` (Phase 45), or `None`.
pub fn const_ineligible_reason_of(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    ty: TyId,
) -> Option<ConstIneligible> {
    if fixed_address_of(cx, tables, instances, ty) {
        return Some(ConstIneligible::FixedAddress);
    }
    // A `[T]`/`Slice<T>` views heap storage that static storage cannot keep alive, so it
    // reports `HeapView` even when it owns the block (Phase 45 rev 22; the reason is
    // checked before `NeedsDrop` so an owned `[T]` names the heap exclusion).
    if matches!(
        cx.kind(cx.resolve(ty)),
        TyKind::Slice(_) | TyKind::OwnedSlice(_)
    ) {
        return Some(ConstIneligible::HeapView);
    }
    if needs_drop_of(cx, tables, instances, ty) {
        return Some(ConstIneligible::NeedsDrop);
    }
    None
}

/// `ConstEligible<T> = !T.FixedAddress && !T.NeedsDrop` (Phase 45, design §3.3).
pub fn const_eligible_of(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    ty: TyId,
) -> bool {
    const_ineligible_reason_of(cx, tables, instances, ty).is_none()
}
