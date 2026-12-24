use crate::const_generic::ConstSubsts;
use crate::cx::TyCtx;
use crate::kind::{FloatTy, FunctionAbi, IntTy, TyId, TyKind, UintTy};
use crate::meta::type_def;
use crate::tables::{CheckResult, ClassField, StructInstance, TypeTables};
use resolve::DefId;

pub(crate) fn align_up(value: u32, align: u32) -> u32 {
    if align <= 1 {
        value
    } else {
        // `value + (align - 1)`, never `(value + align) - 1`: the latter
        // overflows for a `value` that is already a multiple of `align` near
        // `u32::MAX` (e.g. `vec<i8, 4294967280>`). A genuine overflow — the
        // rounded size past `u32::MAX` — is rejected by the checker (E0314)
        // before a layout is requested; this saturates as a backstop.
        value
            .checked_add(align - 1)
            .map_or(u32::MAX, |v| v & !(align - 1))
    }
}

/// The next power of two `>= n` (1 for `n <= 1`), saturating rather than
/// panicking on a value past `2^31`.
fn next_pow2(n: u32) -> u32 {
    n.max(1).checked_next_power_of_two().unwrap_or(u32::MAX)
}

/// The layout of a `vec`/`mat`/`simd` element run (Phase 30 rev 5, D2):
/// `total = elem_size · lanes`, `align = min(next_power_of_2(total), 16)`,
/// `size = round_up(total, align)`. The interior is flat and contiguous with
/// padding only at the end. `lanes` is the element count (a matrix's
/// `rows · cols`).
fn vector_like_size_align(elem_size: u32, lanes: u64) -> (u32, u32) {
    if let Some(layout) = vector_like_size_align_checked(elem_size, lanes) {
        return layout;
    }
    // Defensive backstop: an overflowing layout is **E0314** at the constructor
    // (see [`vector_like_size_align_checked`]), so a layout request that still
    // reaches here saturates rather than panicking.
    let total = elem_size.saturating_mul(lanes.min(u32::MAX as u64) as u32);
    let align = next_pow2(total).min(16);
    (align_up(total, align), align)
}

/// As [`vector_like_size_align`], but `None` when the element run does not fit
/// the 32-bit layout limit — the **E0314** condition (Phase 30 rev 5). `lanes`
/// past `u32::MAX`, a `elem_size · lanes` product past `u32::MAX`, and a rounded
/// size past `u32::MAX` all overflow.
pub(crate) fn vector_like_size_align_checked(elem_size: u32, lanes: u64) -> Option<(u32, u32)> {
    let lanes = u32::try_from(lanes).ok()?;
    let total = elem_size.checked_mul(lanes)?;
    let align = next_pow2(total).min(16);
    let size = total.checked_add(align - 1)? & !(align - 1);
    Some((size, align))
}

/// Byte size and alignment of a type (design "four axes": ABI/representation).
///
/// This is the **non-emission** query (the checker's `size_of`/`align_of`
/// constant folding, layout predicates, array/vector bounds): it keeps a
/// defensive value so a still-parametric type encountered while checking a
/// generic body does not abort the compiler. A backend that asks for a layout
/// **at emission** must use [`emission_size_align`] instead, which reports the
/// internal **E2203** for a bare unresolved type rather than a silent
/// `(8, 8)` (A22-02).
pub fn size_align(tables: &TypeTables, cx: &TyCtx, ty: TyId) -> (u32, u32) {
    size_align_inner(tables, cx, ty, 0)
}

/// Byte size and alignment of a type **at emission** (Phase 22 §5.2 / §7).
///
/// A backend may only lay out a type whose own resolved kind is a *bare*
/// unresolved type — `Param`, `Infer`, `Error`, or `Never`, exactly
/// the kinds [`size_align`] has no layout arm for and silently answers
/// `(8, 8)`. `unknown` is a resolved type since Phase 52 (it is the two-pointer
/// box) and lays out like any other. That is the internal **E2203** ("unresolved generic parameter in
/// codegen", Phase 22 §7), returned as `Err` rather than the silent fallback.
///
/// This is deliberately *narrower* than [`concreteness`]/[`is_concrete`]: a
/// composite whose layout does not depend on the parameter is a real codegen
/// type. `Ptr<T>` and a generic `class Base<T>` are emitted at their
/// declaration parameters on the LLVM backend (their layout is a fixed 8-byte
/// handle), so the recursive concreteness predicate — which treats any
/// reachable `Param` as non-concrete, per the instance-keying rule of Phase 22
/// §5.1 — must not reject them. `TooDeep` is not this condition either: it is
/// **E2204**, reported at the instantiation point.
pub fn emission_size_align(
    tables: &TypeTables,
    cx: &TyCtx,
    ty: TyId,
) -> Result<(u32, u32), diag::Diagnostic> {
    let resolved = cx.resolve(ty);
    if matches!(
        cx.kind(resolved),
        TyKind::Awaited(_) | TyKind::Param(_) | TyKind::Infer(_) | TyKind::Error | TyKind::Never
    ) {
        return Err(diag::Diagnostic::error(
            "E2203",
            format!(
                "unresolved generic parameter in codegen: `{}`",
                cx.display(resolved)
            ),
        ));
    }
    Ok(size_align(tables, cx, ty))
}

/// As [`size_align`], carrying the by-value recursion depth. A type that
/// contains itself without indirection has infinite size (Phase 22 §5.2 /
/// P22.5.2.4, **E2201**, reported by the checker's declaration pass); the cap
/// is a defensive backstop so a layout request that still reaches such a type
/// returns a finite value instead of overflowing the compiler stack.
fn size_align_inner(tables: &TypeTables, cx: &TyCtx, ty: TyId, depth: u32) -> (u32, u32) {
    // Defensive: a type nested past the ceiling is reported as **E2204** at its
    // instantiation point (Phase 22 rev 10) before a layout is requested, so a
    // layout that still reaches here returns a finite value rather than
    // overflowing the compiler stack.
    if depth > MAX_INSTANTIATION_DEPTH {
        return (8, 8);
    }
    let resolved = cx.resolve(ty);
    match cx.kind(resolved).clone() {
        TyKind::QualifiedOutput(inner, access) => {
            if (crate::TaskOutput {
                ty: inner,
                access: Some(access),
            })
            .is_place(cx)
            {
                (8, 8)
            } else {
                size_align_inner(tables, cx, inner, depth + 1)
            }
        }
        TyKind::Bool => (1, 1),
        TyKind::Int(IntTy::I8) | TyKind::Uint(UintTy::U8) => (1, 1),
        TyKind::Int(IntTy::I16) | TyKind::Uint(UintTy::U16) => (2, 2),
        TyKind::Int(IntTy::I32)
        | TyKind::Uint(UintTy::U32)
        | TyKind::Float(FloatTy::F32)
        | TyKind::Char => (4, 4),
        TyKind::Int(IntTy::I64) | TyKind::Uint(UintTy::U64) | TyKind::Float(FloatTy::F64) => (8, 8),
        // A54-10: `usize`/`isize` are the target's pointer-sized integers. The
        // width comes from the compilation target (`--target-triple`), never from
        // the host evaluator; a 32-bit target lays them out as 4 bytes.
        TyKind::Int(IntTy::Isize) | TyKind::Uint(UintTy::Usize) => {
            let bytes = cx.pointer_bytes();
            (bytes, bytes)
        }
        TyKind::Str => (16, 8),
        // Phase 52 (unknown): the box is { info: *const TypeInfo, payload:
        // *mut u8 } - two pointer-sized fields (design §2.1).
        TyKind::Unknown => {
            let bytes = cx.pointer_bytes();
            (bytes * 2, bytes)
        }
        // Phase 49 §2.6: an `extern(ABI)` function pointer is a plain 8-byte
        // machine pointer, distinct from the 16-byte `{fn, env}` closure.
        TyKind::Func(f) => match f.abi {
            FunctionAbi::Internal => (16, 8),
            FunctionAbi::C | FunctionAbi::Native | FunctionAbi::Public => (8, 8),
        },
        // An interface value is a fat pointer `{ data, itable }`.
        TyKind::Interface(_, _) => (16, 8),
        TyKind::Class(_, _) => (8, 8),
        TyKind::Struct(def, substs) => aggregate_size_align(tables, cx, def, &substs, depth),
        TyKind::Vector(elem, lanes) => {
            let (size, _) = size_align_inner(tables, cx, elem, depth + 1);
            vector_like_size_align(size, lanes.max(1) as u64)
        }
        TyKind::Matrix(elem, rows, cols) => {
            let (size, _) = size_align_inner(tables, cx, elem, depth + 1);
            let lanes = (rows.max(1) as u64).saturating_mul(cols.max(1) as u64);
            vector_like_size_align(size, lanes)
        }
        TyKind::Simd(elem, lanes) => {
            let (size, _) = size_align_inner(tables, cx, elem, depth + 1);
            vector_like_size_align(size, lanes.max(1) as u64)
        }
        TyKind::Mask(lanes) => (align_up(lanes.max(1) as u32, 1), 1),
        TyKind::PackElement(inner, _) => size_align_inner(tables, cx, inner, depth + 1),
        TyKind::Ptr(_) | TyKind::NonNull(_) => (8, 8),
        TyKind::Pinned(_) | TyKind::AlignedPtr(_, _) => (8, 8),
        // A slice is `{ ptr, len }`.
        TyKind::Slice(_) | TyKind::OwnedSlice(_) => (16, 8),
        TyKind::Array(elem, n) => {
            let (size, align) = size_align_inner(tables, cx, elem, depth + 1);
            array_size_align(size, align, crate::const_generic::as_usize(&n).unwrap_or(0))
        }
        // `TypeSet<…>` is a heap slice of `TypeId`s: `{ ptr, len }`.
        TyKind::TypeSet(_) => (16, 8),
        // `RawColumn<T>` shares the slice ABI (`{ T* ptr, int64_t len }`).
        TyKind::RawColumn(_) => (16, 8),
        TyKind::Distinct(def) => match tables.distinct_base.get(&def) {
            Some(base) => size_align_inner(tables, cx, *base, depth + 1),
            None => (0, 1),
        },
        TyKind::Tuple(elems) => {
            let mut size = 0u32;
            let mut align = 1u32;
            for elem in elems {
                let (s, a) = size_align_inner(tables, cx, elem, depth + 1);
                size = align_up(size, a) + s;
                align = align.max(a);
            }
            (align_up(size, align), align)
        }
        TyKind::PackTuple { fixed, pack } => {
            let mut elems = fixed.clone();
            if let Some(pack) = pack {
                elems.push(pack);
            }
            let mut size = 0u32;
            let mut align = 1u32;
            for elem in elems {
                let (s, a) = size_align_inner(tables, cx, elem, depth + 1);
                size = align_up(size, a) + s;
                align = align.max(a);
            }
            (align_up(size, align), align)
        }
        TyKind::Optional(inner) => {
            let (size, align) = size_align_inner(tables, cx, inner, depth + 1);
            let align = align.max(1);
            (align_up(1, align) + size, align)
        }
        TyKind::Enum(def, substs) => {
            // Phase 46/Phase 49 §3.2: an explicit integer representation
            // (`@repr(iN|uN)`) stores the fieldless enum as that integer, not
            // the canonical `tag`+payload aggregate.
            if let Some(repr) = enum_repr(tables, def) {
                return size_align_inner(tables, cx, repr, depth + 1);
            }
            let layout = enum_layout(tables, cx, def, &substs);
            (layout.size, layout.align)
        }
        // `Result<T,E>` is `{ i1 is_ok, ok, err }` (both payloads inline — the
        // backends' actual representation), so `Result<i32,i32>` is 12/4, not
        // the old `(8, 8)` fallback.
        TyKind::Result(ok, err) => {
            let (ok_size, ok_align) = size_align_inner(tables, cx, ok, depth + 1);
            let (err_size, err_align) = size_align_inner(tables, cx, err, depth + 1);
            let align = ok_align.max(err_align).max(1);
            let size = align_up(align_up(1, ok_align) + ok_size, err_align) + err_size;
            (align_up(size, align), align)
        }
        // A range is a plain aggregate (Phase 50 §3.3): `{ start, end }` for
        // `Range`, `{ start }` for `RangeFrom`, `{ end }` for `RangeTo`, and a
        // zero-sized `RangeFull`. The old fallback gave every one `(8, 8)`.
        TyKind::Range(e, _) => {
            let (size, align) = size_align_inner(tables, cx, e, depth + 1);
            let align = align.max(1);
            (align_up(size, align) + size, align)
        }
        TyKind::RangeFrom(e) | TyKind::RangeTo(e, _) => size_align_inner(tables, cx, e, depth + 1),
        TyKind::RangeFull => (0, 1),
        _ => (8, 8),
    }
}

/// The explicit integer backing type of a fieldless enum from `@repr(iN|uN)`
/// (Phase 46 representation attribute; consumed by Phase 49 §3.2), if any.
/// When present the enum's runtime value is this integer and the canonical
/// `tag`+payload aggregate layout does not apply.
pub fn enum_repr(tables: &TypeTables, def: DefId) -> Option<TyId> {
    tables.enum_repr.get(&def).copied()
}

/// Size/alignment of a value aggregate with the given element size/align and
/// element count (used for fixed-size arrays).
fn array_size_align(elem_size: u32, elem_align: u32, n: i64) -> (u32, u32) {
    let elem_align = elem_align.max(1);
    if n <= 0 {
        return (0, elem_align);
    }
    let total = elem_size.saturating_mul(n as u32);
    (align_up(total, elem_align), elem_align)
}

/// Alignment of a type.
pub fn align_of(tables: &TypeTables, cx: &TyCtx, ty: TyId) -> u32 {
    size_align(tables, cx, ty).1
}

/// The instantiation-depth ceiling (Phase 22 rev 10): a generic instantiation
/// nested deeper than this is **E2204** ("instantiation depth exceeds the
/// limit"). One owner, so the concreteness predicate and the layout backstops
/// use the same limit.
pub const MAX_INSTANTIATION_DEPTH: u32 = 64;

/// Concreteness of a type (Phase 22 §5.1, G20; rev 10). [`is_concrete`] is
/// exactly `Concreteness::Concrete`; the `TooDeep` outcome is the **E2204**
/// condition and is reported at the type's instantiation point.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Concreteness {
    /// Fully substituted and within the depth ceiling.
    Concrete,
    /// A `Param`, `Infer`, `Unknown`, `Error`, or `Never` is reachable (or an
    /// array length is not a materialized value): not an instantiation.
    NotConcrete,
    /// Fully substituted but nested deeper than [`MAX_INSTANTIATION_DEPTH`].
    TooDeep,
}

/// The `@opaque` record `ty` names, or `None` (Phase 49 §3.7, `CompleteLayout = false`).
/// `struct_opaque` is filled after the bodies are checked, so an `@opaque` declaration is
/// also recognized from its recorded attributes. A generic parameter is `None`.
pub fn opaque_record_def(cx: &TyCtx, tables: &TypeTables, ty: TyId) -> Option<DefId> {
    let TyKind::Struct(def, _) = cx.kind(cx.resolve(ty)).clone() else {
        return None;
    };
    let opaque = tables.struct_opaque.contains(&def)
        || tables
            .type_attrs
            .get(&def)
            .is_some_and(|attrs| attrs.iter().any(|a| a.path.to_string() == "opaque"));
    opaque.then_some(def)
}

/// True when `ty` is fully substituted: no reachable `Param`, `Infer`,
/// `Unknown`, `Error`, or `Never` remains (Phase 22 §5.1, G20).
///
/// The canonical concreteness predicate. It has exactly one owner so that
/// instance collection (the checker), layout, and per-instance metadata
/// emission (both backends) agree on what "concrete" means; a generic
/// declaration's parametric type such as `Slice(Param)` (a generic body's
/// `[T]`, or a `struct Bag<T> { items: [T] }` field) must never seed an
/// aggregate, slice, or element-buffer descriptor.
pub fn is_concrete(cx: &TyCtx, ty: TyId) -> bool {
    concreteness(cx, ty) == Concreteness::Concrete
}

/// [`is_concrete`] with the depth outcome kept (Phase 22 rev 10): a
/// fully-substituted type nested past the ceiling is [`Concreteness::TooDeep`].
pub fn concreteness(cx: &TyCtx, ty: TyId) -> Concreteness {
    concreteness_inner(cx, ty, 0)
}

/// The worse of two concreteness outcomes: a still-parametric argument makes the
/// whole non-concrete; otherwise a too-deep one makes it too deep.
fn merge_concreteness(a: Concreteness, b: Concreteness) -> Concreteness {
    match (a, b) {
        (Concreteness::NotConcrete, _) | (_, Concreteness::NotConcrete) => {
            Concreteness::NotConcrete
        }
        (Concreteness::TooDeep, _) | (_, Concreteness::TooDeep) => Concreteness::TooDeep,
        _ => Concreteness::Concrete,
    }
}

fn combine_concreteness<'a>(
    cx: &TyCtx,
    children: impl IntoIterator<Item = &'a TyId>,
    depth: u32,
) -> Concreteness {
    let mut result = Concreteness::Concrete;
    for child in children {
        result = merge_concreteness(result, concreteness_inner(cx, *child, depth + 1));
        // A non-concrete argument cannot be improved by a later one.
        if result == Concreteness::NotConcrete {
            break;
        }
    }
    result
}

fn concreteness_inner(cx: &TyCtx, ty: TyId, depth: u32) -> Concreteness {
    if depth > MAX_INSTANTIATION_DEPTH {
        return Concreteness::TooDeep;
    }
    let resolved = cx.resolve(ty);
    match cx.kind(resolved) {
        TyKind::Awaited(_)
        | TyKind::Param(_)
        | TyKind::Infer(_)
        | TyKind::Unknown
        | TyKind::Error
        | TyKind::Never => Concreteness::NotConcrete,
        TyKind::Struct(_, s) | TyKind::Enum(_, s) | TyKind::Class(_, s) => {
            // A type such as Pair<N> has no type arguments. Its layout is
            // still symbolic until every const argument is materialized.
            if s.consts
                .iter()
                .any(|c| crate::const_generic::as_value(c).is_none())
            {
                return Concreteness::NotConcrete;
            }
            combine_concreteness(cx, s.types(), depth)
        }
        TyKind::Tuple(s) => combine_concreteness(cx, s, depth),
        // Phase 54 §2.3 item 1 / 1b: an array's *length* is concrete only when it
        // is a materialized value — a `Param` or an unmaterialized `SizeOf`/
        // `AlignOf` makes the type non-concrete (so it is never emitted).
        TyKind::Array(e, len) => {
            if crate::const_generic::as_value(len).is_none() {
                Concreteness::NotConcrete
            } else {
                concreteness_inner(cx, *e, depth + 1)
            }
        }
        TyKind::Slice(e)
        | TyKind::OwnedSlice(e)
        | TyKind::Vector(e, _)
        | TyKind::Simd(e, _)
        | TyKind::RawColumn(e)
        | TyKind::Optional(e)
        | TyKind::QualifiedOutput(e, _)
        | TyKind::PackElement(e, _)
        | TyKind::Ptr(e)
        | TyKind::NonNull(e)
        | TyKind::Pinned(e)
        | TyKind::AlignedPtr(e, _) => concreteness_inner(cx, *e, depth + 1),
        TyKind::Matrix(e, _, _)
        | TyKind::Range(e, _)
        | TyKind::RangeTo(e, _)
        | TyKind::RangeFrom(e) => concreteness_inner(cx, *e, depth + 1),
        TyKind::Result(ok, err) => combine_concreteness(cx, [*ok, *err].iter(), depth),
        TyKind::TypeSet(es) => combine_concreteness(cx, es, depth),
        TyKind::PackTuple { fixed, pack } => {
            let mut result = combine_concreteness(cx, fixed, depth);
            if let Some(p) = pack {
                result = merge_concreteness(result, concreteness_inner(cx, *p, depth + 1));
            }
            result
        }
        TyKind::Func(f) => {
            let mut result = combine_concreteness(cx, f.params.iter(), depth);
            result = merge_concreteness(result, concreteness_inner(cx, f.ret, depth + 1));
            result
        }
        _ => Concreteness::Concrete,
    }
}

/// Concrete field types of a generic struct instantiation, if recorded (G19).
/// A monomorphic `Struct(def, substs)` lays out its *substituted* fields; the
/// declared `struct_fields` still carry the definition's parameters and are
/// only a fallback for the uninstantiated generic body. `record_struct_instance`
/// records the substituted list in `TypeTables::struct_instance_fields` (the
/// field-type mirror of `enum_payloads`).
fn struct_instance_field_tys<'a>(
    tables: &'a TypeTables,
    cx: &TyCtx,
    def: DefId,
    substs: &crate::GenericArgs,
) -> Option<&'a [TyId]> {
    if substs.types.is_empty() && substs.consts.is_empty() {
        return None;
    }
    let resolved: Vec<TyId> = substs.types.iter().map(|t| cx.resolve(*t)).collect();
    tables
        .struct_instance_fields
        .get(&(def, resolved, substs.consts.clone()))
        .map(|fields| fields.as_slice())
}

/// Canonical size and alignment of an ordered field list under a struct's
/// `@repr(packed)` and `@align(N)`. This is the single owner of the struct
/// layout rule: the `size_align` computation and the backends' aggregate
/// emission read it, so a padded LLVM aggregate reproduces the canonical size
/// and alignment exactly (Phase 32 §5.3 / P32.2.19).
fn struct_layout_inner(
    tables: &TypeTables,
    cx: &TyCtx,
    fields: &[TyId],
    packed: bool,
    requested_align: Option<u32>,
    depth: u32,
) -> (u32, u32) {
    let mut end = 0u32;
    let mut max_align = 1u32;
    for ty in fields {
        let (size, align) = size_align_inner(tables, cx, *ty, depth + 1);
        let align = if packed { 1 } else { align };
        max_align = max_align.max(align);
        end = align_up(end, align) + size;
    }
    // `@align(N)` raises the minimum alignment of the type (design §25).
    if let Some(requested) = requested_align {
        max_align = max_align.max(requested);
    }
    (align_up(end, max_align), max_align)
}

/// As [`struct_layout_inner`], for an already-concrete field list.
pub fn struct_layout(
    tables: &TypeTables,
    cx: &TyCtx,
    fields: &[TyId],
    packed: bool,
    requested_align: Option<u32>,
) -> (u32, u32) {
    struct_layout_inner(tables, cx, fields, packed, requested_align, 0)
}

/// Offset of a declared field, without rounding a field prefix to record size.
pub fn struct_field_offset(
    tables: &TypeTables,
    cx: &TyCtx,
    fields: &[TyId],
    packed: bool,
    index: usize,
) -> Option<u32> {
    fields.get(index)?;
    let mut end = 0u32;
    for (i, field) in fields.iter().enumerate().take(index + 1) {
        let (size, align) = emission_size_align(tables, cx, *field).ok()?;
        let offset = align_up(end, if packed { 1 } else { align });
        if offset == u32::MAX {
            return None;
        }
        if i == index {
            return Some(offset);
        }
        end = offset.checked_add(size)?;
    }
    None
}

/// Byte size and alignment of a class object: the vtable pointer followed by
/// the class's flattened fields, rounded to the object's alignment. This is the
/// layout the backends' emitted aggregate (`tn_c{def}` / `%tn_c{def}`) has, so
/// the heap allocation and the type descriptor must agree with it.
///
/// This is the single owner of a class object's size and alignment. It is
/// evaluated on demand (at emission time), after the generic-instance field
/// mirror is resolved, so a class field of a generic-instance struct
/// (`class Holder { a: Array<i32> }`) therefore lays out to its real size
/// instead of 0 — a heap overflow and a short descriptor (A34-14, RC-11).
pub fn class_object_size_align(tables: &TypeTables, cx: &TyCtx, def: DefId) -> (u32, u32) {
    let mut end = 8u32; // the vtable pointer
    let mut align = 8u32;
    if let Some(fields) = tables.class_layout.get(&def) {
        for field in fields {
            let (size, field_align) = size_align_inner(tables, cx, field.ty, 0);
            end = align_up(end, field_align) + size;
            align = align.max(field_align);
        }
    }
    (align_up(end, align), align)
}

/// A generic class whose `implements` block is at concrete type arguments
/// (`Pair<i32> implements I`) is the one C5c shape still rejected by both
/// backends: its method has no declaration parameter to instantiate it at. A
/// block at the declaration parameters (standalone or inline) has per-instance
/// interface tables, and a non-generic class is never rejected here.
pub fn class_instance_needs_c5(tables: &TypeTables, def: DefId) -> bool {
    tables
        .struct_generics
        .get(&def)
        .is_some_and(|generics| !generics.is_empty())
        && tables
            .impls
            .get(&def)
            .is_some_and(|ifaces| !ifaces.is_empty())
        && !tables.impl_receiver_params.contains_key(&def)
}

/// The flattened, base-first layout of a generic class instance (phase 22
/// P22.2.c2, C1): the `class_layout` fields with the declaration's parameters
/// substituted by the instance's registered field types (see
/// `tables::push_class_instance`), at the offsets `compute_class_layouts` uses.
/// `None` when the instance is not registered (a generic base, C5).
pub fn class_instance_layout(
    tables: &TypeTables,
    cx: &TyCtx,
    instances: &[StructInstance],
    def: DefId,
    substs: &[TyId],
    consts: &ConstSubsts,
) -> Option<Vec<ClassField>> {
    let resolved: Vec<TyId> = substs.iter().map(|t| cx.resolve(*t)).collect();
    let instance = instances
        .iter()
        .find(|i| i.def == def && i.substs == resolved && i.consts == *consts)?;
    let flat = tables.class_layout.get(&def)?;
    if flat.len() != instance.fields.len() {
        return None;
    }
    let mut end = 8u32; // the vtable pointer
    let mut out = Vec::with_capacity(flat.len());
    for (field, ty) in flat.iter().zip(&instance.fields) {
        let (size, align) = size_align_inner(tables, cx, *ty, 0);
        end = align_up(end, align);
        out.push(ClassField {
            name: field.name.clone(),
            def: field.def,
            ty: *ty,
            offset: end,
        });
        end += size;
    }
    Some(out)
}

/// As [`class_object_size_align`], for a generic class instance (C1): the size
/// and alignment of its [`class_instance_layout`]. `None` when not registered.
pub fn class_instance_object_size_align(
    tables: &TypeTables,
    cx: &TyCtx,
    instances: &[StructInstance],
    def: DefId,
    substs: &[TyId],
    consts: &ConstSubsts,
) -> Option<(u32, u32)> {
    let fields = class_instance_layout(tables, cx, instances, def, substs, consts)?;
    let mut end = 8u32; // the vtable pointer
    let mut align = 8u32;
    for field in &fields {
        let (size, field_align) = size_align_inner(tables, cx, field.ty, 0);
        end = align_up(end, field_align) + size;
        align = align.max(field_align);
    }
    Some((align_up(end, align), align))
}

/// Size/alignment of a struct type, honoring `@repr(packed)` and `@align(N)`.
/// For a concrete generic instance the substituted fields are used; the
/// declared fields are the uninstantiated fallback.
fn aggregate_size_align(
    tables: &TypeTables,
    cx: &TyCtx,
    def: DefId,
    substs: &crate::GenericArgs,
    depth: u32,
) -> (u32, u32) {
    let packed = tables.struct_packed.contains(&def);
    let requested = tables.struct_align.get(&def).copied();
    let fields: Vec<TyId> = if let Some(fields) = struct_instance_field_tys(tables, cx, def, substs)
    {
        fields.to_vec()
    } else if let Some(fields) = tables.struct_fields.get(&def) {
        fields.iter().map(|(_, _, ty)| *ty).collect()
    } else {
        Vec::new()
    };
    struct_layout_inner(tables, cx, &fields, packed, requested, depth)
}

/// Canonical tag+payload layout of one enum variant (G07 core): the payload
/// field offsets relative to the payload base, and the variant's own
/// tuple-style payload size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumVariantLayout {
    pub variant: DefId,
    /// Byte offset of each payload field, relative to the payload base.
    pub field_offsets: Vec<u32>,
    /// Tuple-style size of this variant's payload fields.
    pub payload_size: u32,
}

/// Canonical tag+payload layout of a user-defined enum (G07 core, Phase 46
/// rev 2): tag `i32` at offset 0 plus a payload of max over variants.
/// The discriminant of a variant is its lexical index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumLayout {
    pub def: DefId,
    pub variants: Vec<EnumVariantLayout>,
    /// Byte offset of the payload base from the start of the value.
    pub payload_base: u32,
    /// Max over variants of the variant payload size.
    pub payload_size: u32,
    pub size: u32,
    pub align: u32,
}

/// Payload types per variant in lexical order, with generic substitution
/// applied when `substs` is concrete and recorded, else the declared
/// payloads (which already carry the enum's own generic parameters, so the
/// fallback is exact for non-generic enums and for checking inside generic
/// bodies — mirroring how `aggregate_size_align` uses declared fields).
pub fn enum_payload_tys(
    tables: &TypeTables,
    cx: &TyCtx,
    def: DefId,
    substs: &crate::GenericArgs,
) -> Vec<Vec<TyId>> {
    let declared: Vec<Vec<TyId>> = tables
        .enum_variants
        .get(&def)
        .map(|variants| {
            variants
                .iter()
                .map(|v| tables.variant_tys.get(v).cloned().unwrap_or_default())
                .collect()
        })
        .unwrap_or_default();
    if substs.types.is_empty() && substs.consts.is_empty() {
        return declared;
    }
    let resolved: Vec<TyId> = substs.types.iter().map(|t| cx.resolve(*t)).collect();
    tables
        .enum_payloads
        .get(&(def, resolved, substs.consts.clone()))
        .cloned()
        .unwrap_or(declared)
}

/// Canonical layout of `Enum(def, substs)` (G07 core). Recursion through the
/// payload (a by-value cycle, which no existing phase rejects — a directly
/// recursive struct already overflows the compiler stack) contributes
/// nothing for the back-edge instead of hanging; direct cycles then fail
/// loudly at clang (C recursive typedef), like recursive structs. A depth
/// cap bounds instantiation chains whose substitutions grow without bound.
pub fn enum_layout(
    tables: &TypeTables,
    cx: &TyCtx,
    def: DefId,
    substs: &crate::GenericArgs,
) -> EnumLayout {
    let mut visited: Vec<crate::tables::InstanceKey> = Vec::new();
    let mut truncated = false;
    enum_layout_inner(tables, cx, def, substs, &mut visited, 0, &mut truncated)
}

/// True when the canonical layout of `Enum(def, substs)` is truncated by a
/// by-value cycle or the instantiation-depth cap (G07 core): the type is
/// unrepresentable at a finite size, so both backends reject it loudly
/// (E0701/E0801) instead of diverging.
pub fn enum_layout_truncated(
    tables: &TypeTables,
    cx: &TyCtx,
    def: DefId,
    substs: &crate::GenericArgs,
) -> bool {
    let mut visited: Vec<crate::tables::InstanceKey> = Vec::new();
    let mut truncated = false;
    enum_layout_inner(tables, cx, def, substs, &mut visited, 0, &mut truncated);
    truncated
}

fn enum_layout_inner(
    tables: &TypeTables,
    cx: &TyCtx,
    def: DefId,
    substs: &crate::GenericArgs,
    visited: &mut Vec<crate::tables::InstanceKey>,
    depth: u32,
    truncated: &mut bool,
) -> EnumLayout {
    let empty = EnumLayout {
        def,
        variants: Vec::new(),
        payload_base: 4,
        payload_size: 0,
        size: 4,
        align: 4,
    };
    if depth > MAX_INSTANTIATION_DEPTH {
        *truncated = true;
        return empty;
    }
    let resolved: Vec<TyId> = substs.types.iter().map(|t| cx.resolve(*t)).collect();
    if visited.contains(&(def, resolved.clone(), substs.consts.clone())) {
        *truncated = true;
        return empty;
    }
    visited.push((def, resolved, substs.consts.clone()));
    let payloads = enum_payload_tys(tables, cx, def, substs);
    let variant_defs: Vec<DefId> = tables.enum_variants.get(&def).cloned().unwrap_or_default();
    let mut variants = Vec::new();
    let mut max_align = 1u32;
    let mut max_size = 0u32;
    for (index, payload) in payloads.iter().enumerate() {
        let mut offsets = Vec::new();
        let mut end = 0u32;
        let mut variant_align = 1u32;
        for field in payload {
            let (size, align) =
                enum_field_size_align(tables, cx, *field, visited, depth + 1, truncated);
            variant_align = variant_align.max(align);
            let offset = align_up(end, align);
            end = offset + size;
            offsets.push(offset);
        }
        let payload_size = align_up(end, variant_align);
        max_align = max_align.max(variant_align);
        max_size = max_size.max(payload_size);
        if let Some(variant) = variant_defs.get(index).copied() {
            variants.push(EnumVariantLayout {
                variant,
                field_offsets: offsets,
                payload_size,
            });
        }
    }
    visited.pop();
    let align = 4u32.max(max_align);
    let payload_base = align_up(4, max_align);
    let size = align_up(payload_base + max_size, align);
    EnumLayout {
        def,
        variants,
        payload_base,
        payload_size: max_size,
        size,
        align,
    }
}

/// Size/alignment of one enum payload field, cycle-guarded: a by-value
/// occurrence of an enum already on the layout stack contributes nothing.
fn enum_field_size_align(
    tables: &TypeTables,
    cx: &TyCtx,
    ty: TyId,
    visited: &mut Vec<crate::tables::InstanceKey>,
    depth: u32,
    truncated: &mut bool,
) -> (u32, u32) {
    let resolved = cx.resolve(ty);
    if let TyKind::Enum(def, substs) = cx.kind(resolved).clone() {
        let substs_resolved: Vec<TyId> = substs.types().iter().map(|t| cx.resolve(*t)).collect();
        if depth > MAX_INSTANTIATION_DEPTH
            || visited.contains(&(def, substs_resolved, substs.consts.clone()))
        {
            *truncated = true;
            return (0, 1);
        }
        let layout = enum_layout_inner(tables, cx, def, &substs, visited, depth, truncated);
        return (layout.size, layout.align);
    }
    size_align_guarded(tables, cx, resolved, visited, depth, truncated)
}

/// Like [`size_align`] but threads the enum-layout cycle guard through
/// aggregates that may contain a guarded enum by value.
fn size_align_guarded(
    tables: &TypeTables,
    cx: &TyCtx,
    ty: TyId,
    visited: &mut Vec<crate::tables::InstanceKey>,
    depth: u32,
    truncated: &mut bool,
) -> (u32, u32) {
    if depth > MAX_INSTANTIATION_DEPTH {
        *truncated = true;
        return (8, 8);
    }
    let resolved = cx.resolve(ty);
    match cx.kind(resolved).clone() {
        TyKind::Struct(def, substs) => {
            let mut end = 0u32;
            let mut max_align = 1u32;
            let packed = tables.struct_packed.contains(&def);
            // A concrete generic instance lays out its substituted fields
            // (G19); the declared fields remain the uninstantiated fallback.
            if let Some(fields) = struct_instance_field_tys(tables, cx, def, &substs) {
                for ty in fields {
                    let (size, align) =
                        enum_field_size_align(tables, cx, *ty, visited, depth + 1, truncated);
                    let align = if packed { 1 } else { align };
                    max_align = max_align.max(align);
                    end = align_up(end, align) + size;
                }
            } else if let Some(fields) = tables.struct_fields.get(&def) {
                for (_, _, ty) in fields {
                    let (size, align) =
                        enum_field_size_align(tables, cx, *ty, visited, depth + 1, truncated);
                    let align = if packed { 1 } else { align };
                    max_align = max_align.max(align);
                    end = align_up(end, align) + size;
                }
            }
            if let Some(&requested) = tables.struct_align.get(&def) {
                max_align = max_align.max(requested);
            }
            (align_up(end, max_align), max_align)
        }
        TyKind::Tuple(elems) => {
            let mut size = 0u32;
            let mut align = 1u32;
            for elem in elems {
                let (s, a) = enum_field_size_align(tables, cx, elem, visited, depth + 1, truncated);
                size = align_up(size, a) + s;
                align = align.max(a);
            }
            (align_up(size, align), align)
        }
        TyKind::Array(elem, n) => {
            let (size, align) =
                enum_field_size_align(tables, cx, elem, visited, depth + 1, truncated);
            array_size_align(size, align, crate::const_generic::as_usize(&n).unwrap_or(0))
        }
        // By-value wrappers mirror `size_align` exactly, recursing through
        // the guard so indirect cycles (`E?`, `vec<E, N>`, …) terminate.
        TyKind::Optional(inner) => {
            let (size, align) =
                enum_field_size_align(tables, cx, inner, visited, depth + 1, truncated);
            let align = align.max(1);
            (align_up(1, align) + size, align)
        }
        TyKind::Distinct(def) => match tables.distinct_base.get(&def) {
            Some(base) => enum_field_size_align(tables, cx, *base, visited, depth + 1, truncated),
            None => (0, 1),
        },
        TyKind::PackElement(inner, _) => {
            enum_field_size_align(tables, cx, inner, visited, depth + 1, truncated)
        }
        TyKind::Vector(elem, lanes) => {
            let (size, _) = enum_field_size_align(tables, cx, elem, visited, depth + 1, truncated);
            vector_like_size_align(size, lanes.max(1) as u64)
        }
        TyKind::Matrix(elem, rows, cols) => {
            let (size, _) = enum_field_size_align(tables, cx, elem, visited, depth + 1, truncated);
            let lanes = (rows.max(1) as u64).saturating_mul(cols.max(1) as u64);
            vector_like_size_align(size, lanes)
        }
        TyKind::Simd(elem, lanes) => {
            let (size, _) = enum_field_size_align(tables, cx, elem, visited, depth + 1, truncated);
            vector_like_size_align(size, lanes.max(1) as u64)
        }
        TyKind::PackTuple { fixed, pack } => {
            let mut elems = fixed;
            if let Some(pack) = pack {
                elems.push(pack);
            }
            let mut size = 0u32;
            let mut align = 1u32;
            for elem in elems {
                let (s, a) = enum_field_size_align(tables, cx, elem, visited, depth + 1, truncated);
                size = align_up(size, a) + s;
                align = align.max(a);
            }
            (align_up(size, align), align)
        }
        _ => size_align(tables, cx, resolved),
    }
}

/// Persistent identity of a type from `@type_guid`, if any.
pub fn type_guid(check: &CheckResult, ty: TyId) -> Option<String> {
    type_guid_of(&check.cx, &check.tables, ty)
}

/// As [`type_guid`], but from the raw parts (usable during codegen).
pub fn type_guid_of(cx: &TyCtx, tables: &TypeTables, ty: TyId) -> Option<String> {
    type_def(cx, ty).and_then(|def| tables.type_guid.get(&def).cloned())
}

/// Size and alignment of a type, given a finished [`CheckResult`].
pub fn check_size_align(check: &CheckResult, ty: TyId) -> (u32, u32) {
    size_align(&check.tables, &check.cx, ty)
}

/// True when `def` is a struct whose matrix fields are stored row-major.
pub fn struct_is_row_major(tables: &TypeTables, def: DefId) -> bool {
    tables.struct_row_major.contains(&def)
}

/// The physical `(rows, cols)` of a matrix field under a row-major struct
/// (`mat<R,C>` is stored as `mat<C,R>`); `None` if the field is unchanged.
pub fn physical_matrix_dims(
    cx: &TyCtx,
    tables: &TypeTables,
    struct_def: DefId,
    field: TyId,
) -> Option<(i64, i64)> {
    if !struct_is_row_major(tables, struct_def) {
        return None;
    }
    match cx.kind(cx.resolve(field)).clone() {
        TyKind::Matrix(_, r, c) => Some((c, r)),
        _ => None,
    }
}

#[cfg(test)]
mod pointer_width_tests {
    use super::*;

    /// A54-10: `usize`/`isize` lay out at the target's pointer width.
    #[test]
    fn usize_lays_out_at_the_target_pointer_width() {
        let mut cx = TyCtx::new();
        let usize_ty = cx.usize_id();
        let isize_ty = cx.mk(TyKind::Int(IntTy::Isize));
        let u64_ty = cx.mk(TyKind::Uint(UintTy::U64));
        let tables = TypeTables::default();

        cx.set_pointer_bits(64);
        assert_eq!(size_align(&tables, &cx, usize_ty), (8, 8));
        assert_eq!(size_align(&tables, &cx, isize_ty), (8, 8));

        cx.set_pointer_bits(32);
        assert_eq!(size_align(&tables, &cx, usize_ty), (4, 4));
        assert_eq!(size_align(&tables, &cx, isize_ty), (4, 4));
        assert_eq!(size_align(&tables, &cx, u64_ty), (8, 8));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_offsets_do_not_include_prefix_tail_padding() {
        let mut cx = TyCtx::new();
        let a = cx.mk(TyKind::Uint(UintTy::U64));
        let b = cx.mk(TyKind::Uint(UintTy::U8));
        let tables = TypeTables::default();
        let fields = [a, b, b];
        assert_eq!(
            struct_field_offset(&tables, &cx, &fields, false, 2),
            Some(9)
        );
        assert_eq!(
            struct_field_offset(&tables, &cx, &[b, a], false, 1),
            Some(8)
        );
        assert_eq!(struct_field_offset(&tables, &cx, &[b, a], true, 1), Some(1));
        assert_eq!(struct_field_offset(&tables, &cx, &fields, false, 3), None);
    }

    /// Phase 54 rev 17 (54-B1): both handles are `{ ptr, len }`; the split is
    /// type-level, not a layout change.
    #[test]
    fn owned_slice_and_view_lay_out_as_ptr_len() {
        let mut cx = TyCtx::new();
        let elem = cx.i32_id();
        let owned = cx.mk(TyKind::OwnedSlice(elem));
        let view = cx.mk(TyKind::Slice(elem));
        let tables = TypeTables::default();
        assert_eq!(size_align(&tables, &cx, owned), (16, 8));
        assert_eq!(size_align(&tables, &cx, view), (16, 8));
    }
}
