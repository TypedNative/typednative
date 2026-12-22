//! MIR data types (pure move from `lib.rs`).

use std::collections::HashMap;

use ast::{BinOp, UnOp};
use diag::Diagnostic;
use hir::{Const, HirAccess};
use resolve::{DefId, DefTable};
use symbol::Symbol;
use ty::{GenericArgs, TyId};

pub type BlockId = u32;
pub type LocalId = u32;
pub type AccessId = u32;

/// Which variant a builtin `Optional`/`Result` operation targets, or a user
/// enum variant.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum VariantRef {
    OptionalSome,
    ResultOk,
    ResultErr,
    User(DefId),
}

/// Storage candidate before Storage Analysis resolves it (Phases 15â€“16).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StorageCandidate {
    Unresolved,
    Fixed(StorageKind),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StorageKind {
    StackLocal,
    HeapOwned,
    HeapTraced,
    Static,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Operand {
    Copy(LocalId),
    Move(LocalId),
    Const(Const, TyId),
}

/// Which side of a `VectorBinOp` is a scalar to be broadcast.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VecSplat {
    None,
    Left,
    Right,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct StaticId {
    /// The `LocalStaticDefId`.
    pub def: DefId,
    /// The concrete (post-substitution) storage type.
    pub ty: TyId,
    /// The deterministic per-`StaticId` symbol. Because MIR bodies are already
    /// monomorphized, this name encodes the enclosing function's `Substs`, so a
    /// static inside a generic function gets one distinct storage instance per
    /// substitution (`StaticId = FunctionDefId + Substs + LocalStaticDefId`).
    pub name: String,
}

/// The compilation-instance axis of physical storage identity (Phase 44's
/// `CompilationInstanceId`; phase-45 §3 `GlobalId = CompilationInstanceId +
/// GlobalDeclId`). One instance exists per compilation today (HOST); a
/// HOST/TARGET split of one declaration becomes observable only when G11
/// (Phase 44 build action execution) populates real CIIDs — rev-11
/// CHANGELOG deferral (design §17.2/§17.4).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CompilationInstance {
    Host,
    Target,
}

/// Physical storage identity of a top-level `let` global (phase-45 §3,
/// design §17.2): the declaration composed with the compilation instance.
/// The declaration identity is the `DefId` alone — phase §6 invariant 11:
/// HOST and TARGET share `GlobalDeclId` but receive distinct `GlobalId`s.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GlobalId {
    pub ciid: CompilationInstance,
    pub decl: DefId,
}

impl GlobalId {
    /// The physical identity under the single-instance (HOST) compilation
    /// the compiler performs today.
    pub fn host(decl: DefId) -> GlobalId {
        GlobalId {
            ciid: CompilationInstance::Host,
            decl,
        }
    }

    /// The deterministic physical symbol. HOST keeps the historical
    /// `tn_g<def>` spelling (bit-for-bit output stability); a TARGET
    /// instance of the same declaration never collides with it.
    pub fn symbol(&self) -> String {
        match self.ciid {
            CompilationInstance::Host => format!("tn_g{}", self.decl.0),
            CompilationInstance::Target => format!("tn_gT{}", self.decl.0),
        }
    }
}

/// The deterministic physical symbol of one local-static storage instance
/// (phase-45 §3, design §17.4): `static_symbol(ciid, owner, def)`. MIR
/// bodies are monomorphized, so `owner` already encodes the enclosing
/// function's `Substs`; the CIID axis separates HOST/TARGET compilations of
/// the same substitution (today always HOST).
pub fn static_symbol(ciid: CompilationInstance, owner: &str, def: DefId) -> String {
    match ciid {
        CompilationInstance::Host => format!("tn_ls_{}_{}", owner, def.0),
        CompilationInstance::Target => format!("tn_lsT_{}_{}", owner, def.0),
    }
}

/// Program storage named by its physical identity (Phase 45 increment 9):
/// a top-level `let` global or one post-substitution local-static instance
/// — the target of `address_of(storage)`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum StorageRef {
    Global(GlobalId),
    Static(StaticId),
}

/// A storage location read by a statement or terminator: a frame local, a
/// top-level `let` global, or a local `static let` (Phase 45). Used both for
/// definite-initialization keys and for looking up the read's source span.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum ReadTarget {
    Local(LocalId),
    Global(DefId),
    Static(DefId),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Rvalue {
    /// Transfers an owning capture from a consumed async outline environment into its frame.
    CaptureTake {
        index: u32,
        ty: TyId,
    },
    AsyncPoll {
        task: Operand,
    },
    AsyncTake {
        task: Operand,
        ty: TyId,
        /// Borrowed logical output: extraction transfers no Drop obligation.
        view: bool,
    },
    AsyncRun {
        task: Operand,
        ty: TyId,
        /// Borrowed logical output: extraction transfers no Drop obligation.
        view: bool,
    },
    AsyncScopeEnter,
    Use(Operand),
    /// Reads a top-level `let` global's program storage (Phase 45).
    GlobalLoad {
        def: DefId,
        ty: TyId,
        /// Set by an explicit `move` of the storage: the load consumes it and
        /// transitions its lifecycle to `Moved` (Phase 45, E4509).
        by_move: bool,
    },
    /// The *address* of a top-level `let` global's program storage (A45-10): an
    /// address-valued (`indirect`) local, so a compiler-known operation on a
    /// global receiver (`Atomic<T>`) acts on the storage instead of a copy.
    GlobalAddr {
        def: DefId,
        ty: TyId,
    },
    /// A **place** bound by `let write v = place(p)` (Phase 41 rev 13, BLK-3 slice
    /// 1): the destination local holds the pointer `ptr`, so reads and stores
    /// through `v` reach the pointee. The local is `indirect` in both backends,
    /// exactly like `GlobalAddr`/`EnvAddr` (A45-10); unlike `PlaceAddr` above
    /// (the *integer* address of a projected place), this is the binding form.
    PlaceFromPtr {
        ptr: Operand,
        ty: TyId,
    },
    /// Reads a local `static let`'s persistent program storage (Phase 45).
    StaticLoad {
        id: StaticId,
        /// Set by an explicit `move` of the storage: the load consumes it and
        /// transitions its lifecycle to `Moved` (Phase 45, E4509).
        by_move: bool,
    },
    Binary(BinOp, Operand, Operand),
    Unary(UnOp, Operand),
    Field(Operand, DefId, TyId),
    /// Moves the field projection `base.path` out of a local aggregate
    /// (Phase 28 I2). Reads the sub-place into the destination and neutralizes
    /// (zeroes) the source sub-place, so the aggregate's type-directed drop
    /// glue cannot drop the moved value a second time. `path` is the field
    /// projection from `base`; `ty` is the moved field's type.
    ///
    /// SPEC-GAP: phase-28 §5.6 is realized by sub-place neutralization rather
    /// than per-field flag locals (see phase-28 §13.4(3)).
    MoveField {
        base: Operand,
        path: Vec<DefId>,
        ty: TyId,
    },
    /// Moves one payload field out of an enum/`Result`/`Optional` sub-place
    /// (Phase 28 I7 / Phase 46 pattern-level `move`). Reads the payload into
    /// the destination and neutralizes (zeroes) the source payload field, so
    /// the aggregate's tag-directed drop glue cannot drop the moved value a
    /// second time. Mirrors [`Rvalue::MoveField`] at payload granularity,
    /// generalizing the I3 sub-place-neutralization model to enum payloads.
    MovePayload {
        base: Operand,
        variant: VariantRef,
        index: u32,
        ty: TyId,
    },
    /// Moves one element of a fixed array out of a local aggregate at a
    /// compile-time index (the Phase 54 §2.7 item 2 index sub-place). Mirrors
    /// [`Rvalue::MoveField`]: reads the element into the destination and
    /// neutralizes (zeroes) the source element, so the array's type-directed
    /// drop glue cannot drop the moved value a second time. `index` is the
    /// constant element index (a runtime index is rejected — **E5408**).
    MoveIndex {
        base: Operand,
        index: u64,
        ty: TyId,
    },
    Index(Operand, Operand, TyId),
    Call {
        /// Logical result access after substitution, independent of physical ABI type.
        output_access: Option<ast::Access>,
        /// The callee definition (for analyses and escape summaries).
        def: DefId,
        /// Mangled target name (`tn_f12` or `tn_f12_0` for an instance).
        name: String,
        args: Vec<Operand>,
        /// The concrete result type (substituted).
        ty: TyId,
        /// The call expression's span (Phase 45, E4507 diagnostics).
        span: span::Span,
    },
    Print(Operand),
    /// Phase 20 §13 item 6: print the value and one line break, without
    /// materializing a temporary string.
    Println(Operand),
    StructCtor {
        def: DefId,
        args: Vec<Operand>,
        ty: TyId,
    },
    /// Builds an array value `[elems...]` of type `Array(elem, N)`.
    ArrayCtor {
        elems: Vec<Operand>,
        ty: TyId,
    },
    /// Counted array fill `[value; count]` (A15-08): one operand, not `count`
    /// copies, so a large `N` stays one MIR instruction.
    ArrayRepeat {
        value: Operand,
        count: u64,
        ty: TyId,
    },
    /// Builds a vector value (`vec3(a,b,c)`); `splat` means one scalar arg.
    VectorCtor {
        args: Vec<Operand>,
        splat: bool,
        ty: TyId,
    },
    /// Component-wise vector arithmetic; `splat` marks a scalar operand.
    VectorBinOp {
        op: BinOp,
        lhs: Operand,
        rhs: Operand,
        splat: VecSplat,
        ty: TyId,
    },
    /// Extract one lane (`v.x`) or shuffle lanes (`v.zyx`).
    VectorSwizzle {
        value: Operand,
        lanes: Vec<u32>,
        ty: TyId,
    },
    /// Horizontal sum of a vector to a scalar (`dot`, `length_squared`).
    VectorReduceAdd {
        value: Operand,
        ty: TyId,
    },
    /// Scalar floating-point square root (`length`).
    FloatSqrt {
        value: Operand,
        ty: TyId,
    },
    /// Integer width conversion under the **wrapping** policy (`wrapping_cast<T>`,
    /// Phase 52 52B §24): the value modulo `ty`'s width. A narrowing truncates the
    /// high bits by design, and a widening extends by the *source's* signedness, which
    /// is the same bit pattern read in `ty`. The source width is the operand's own
    /// type, so no separate `from` is carried.
    IntWrap {
        value: Operand,
        ty: TyId,
    },
    /// A **float-to-integer** conversion (`try_cast<T>(float)`, Phase 52 52B §19).
    /// The guard that precedes it proved the value integral and inside `ty`'s
    /// range, so the conversion is exact; `ty`'s signedness picks the conversion
    /// the target uses (`fptosi`/`fptoui`).
    FloatToInt {
        value: Operand,
        ty: TyId,
    },
    /// A **float resize** (`try_cast<f32>(f64)`, Phase 52 52B §19): `fpext` to a
    /// wider type and `fptrunc` to a narrower one, which the exactness test that
    /// precedes it proved lossless.
    FloatResize {
        value: Operand,
        ty: TyId,
    },
    /// An **integer-to-floating-point** conversion (`round_cast<f32>(integer)`,
    /// Phase 52 52B §32): the target's own rounding is the accepted consequence, so
    /// the source's signedness picks the conversion (`sitofp`/`uitofp`) and nothing
    /// is tested first.
    IntToFloat {
        value: Operand,
        ty: TyId,
    },
    /// The object an interface value carries (`value.data`, Phase 52 52C §49): the
    /// erased pointer a class- or struct-backed interface value holds, retyped to `ty`
    /// (a class handle for the checked downcast from an interface).
    InterfaceData {
        value: Operand,
        ty: TyId,
    },
    /// Builds a matrix from its column vectors (`mat3(c0, c1, c2)`).
    MatrixCtor {
        cols: Vec<Operand>,
        ty: TyId,
    },
    /// Extracts column `index` of a matrix as a vector.
    MatrixColumn {
        value: Operand,
        index: u32,
        ty: TyId,
    },
    /// Component-wise unary math built-in (`sin`, `abs`, `floor`, â€¦).
    MathUnary {
        op: hir::MathUnaryOp,
        value: Operand,
        ty: TyId,
    },
    /// Component-wise binary math built-in (`min`, `max`).
    MathBinary {
        op: hir::MathBinaryOp,
        lhs: Operand,
        rhs: Operand,
        ty: TyId,
    },
    /// Lane-wise comparison of two `simd` values -> `mask<N>`.
    SimdCompare {
        op: BinOp,
        lhs: Operand,
        rhs: Operand,
        ty: TyId,
    },
    /// Per-lane `select(mask, a, b)`.
    SimdSelect {
        mask: Operand,
        a: Operand,
        b: Operand,
        ty: TyId,
    },
    /// Horizontal reduction of a `simd` value to a scalar.
    SimdReduce {
        op: hir::ReduceOp,
        value: Operand,
        ty: TyId,
    },
    /// `any`/`all`/`none` over a `mask`.
    MaskTest {
        op: hir::MaskTestOp,
        value: Operand,
        ty: TyId,
    },
    /// `simd_load<N>(slice, index)` -> `simd<T, N>` (bounds-checked).
    SimdLoad {
        slice: Operand,
        index: Operand,
        ty: TyId,
    },
    /// `simd_store(slice, index, values)` (bounds-checked); yields unit.
    SimdStore {
        slice: Operand,
        index: Operand,
        value: Operand,
        ty: TyId,
    },
    /// `gather(slice, indices)` -> `simd<T,N>` (bounds-checked).
    Gather {
        slice: Operand,
        indices: Operand,
        ty: TyId,
    },
    /// `scatter(slice, indices, values)` (bounds-checked); yields unit.
    Scatter {
        slice: Operand,
        indices: Operand,
        values: Operand,
        ty: TyId,
    },
    /// The address of a value as an integer (`address_of`).
    AddressOf(Operand),
    /// The address of a *projected place* as an integer (`address_of(x.a.b)`,
    /// Phase 40). `path` is the field projection from `base` in the same
    /// (field, field-type) shape `Rvalue::AccessRef` and `MoveField` carry, so both
    /// backends reuse their existing path-address lowering.
    PlaceAddr {
        base: Operand,
        path: Vec<(DefId, TyId)>,
    },
    /// The stable address of program storage as an integer
    /// (`address_of(global|static)`, Phase 45 increment 9): the address of
    /// the persistent symbol itself — the supported address-taking form of
    /// design §3.4 (a `const` stays E4504). The analyses treat it as a
    /// storage read (E4505/E4509 gate it like any other access); the
    /// canonical walker reports no operands.
    StorageAddr {
        target: StorageRef,
    },
    /// Compile-time `size_of`/`align_of` of a type.
    LayoutOf {
        of: TyId,
        is_align: bool,
    },
    /// Build-local type identity of a type (`typeid_of`).
    TypeIdOf {
        of: TyId,
    },
    /// User-facing name of a type (`type_name_of`).
    TypeNameOf {
        of: TyId,
    },
    /// Compile-time `TypeMeta<T>` query (`field_count::<T>()`, ...).
    TypeMeta {
        of: TyId,
        field: u8,
        index: i64,
        arg_index: i64,
        /// Constant string argument (`has_attr`/`attr_index_of`).
        name: String,
    },
    /// Runtime `TypeInfo<T>` descriptor value `(id, size, alignment, flags)`.
    TypeInfo {
        of: TyId,
        ty: TyId,
    },
    /// Runtime `ReflectionData<T>` descriptor pointer (Phase 38, `@reflect`).
    Reflection {
        of: TyId,
        ty: TyId,
    },
    /// Raw memory read `T.raw_read(addr)` (trusted-only, Phase 40).
    RawRead {
        of: TyId,
        addr: Operand,
    },
    /// Raw memory write `T.raw_write(addr, value)` (trusted-only, Phase 40).
    RawWrite {
        of: TyId,
        addr: Operand,
        value: Operand,
    },
    /// Unchecked slice element read `slice.get_unchecked(i)` (no bounds check).
    IndexUnchecked(Operand, Operand, TyId),
    /// `Ptr<T>.from_address(addr)` â€” integer address to raw pointer.
    IntToPtr {
        addr: Operand,
    },
    /// `<ptr>.address()` â€” raw pointer to integer address.
    PtrToInt {
        value: Operand,
    },
    /// `<ptr>.raw_read()` (trusted-only).
    PtrRead {
        value: Operand,
        of: TyId,
    },
    /// `<ptr>.raw_write(value)` (trusted-only, unit result).
    /// Phase 47 §20: one whole-value atomic operation on a place — the
    /// compiler-known half of `Atomic<T>` (increment F). It is deliberately *not*
    /// a call: a region's cross-iteration check recognizes the operation, which is
    /// what makes the canonical `counter.fetch_add(1)` inside a `parallel for` the
    /// legal path E4701's remedy names. `place` is the atomic binding itself.
    Atomic {
        op: hir::AtomicOp,
        place: Operand,
        value: Option<Operand>,
        /// The compare-exchange's expected value; `None` for every other operation.
        expected: Option<Operand>,
        order: hir::AtomicOrder,
        of: TyId,
    },
    /// Phase 47 §19 (increment F.2): a guarded critical section — the
    /// compiler-owned `Shared<T, Policy>.read`/`.write`. `base` is the
    /// `Shared` place (its `f0` is the lock word, `f1` the protected value),
    /// `closure` the body, and `of` the protected type. It is a primitive for
    /// the same reason the atomic operations are: a library body cannot express
    /// it, because handing the protected place to a closure under `write self`
    /// is E1102. Both backends emit lock / call the closure with the place /
    /// unlock, so the closure's accesses happen under the lock and are not
    /// cross-iteration conflicts.
    CriticalSection {
        base: Operand,
        closure: Operand,
        write: bool,
        /// The locking policy the receiver's second type argument names: a `Mutex`
        /// takes the word exclusively, an `RwLock` splits it into a writer flag and a
        /// reader count (Phase 47 §19).
        policy: hir::SyncPolicy,
        of: TyId,
    },
    PtrWrite {
        value: Operand,
        stored: Operand,
        of: TyId,
    },
    /// `<ptr>.raw_offset(n)` â€” element-indexed pointer arithmetic.
    PtrOffset {
        value: Operand,
        index: Operand,
        of: TyId,
    },
    /// `pin(value)` â€” construct in stable-address storage, yield a pointer.
    Pin {
        value: Operand,
        of: TyId,
    },
    /// `relocate(value)` — physical relocation of a live value into the
    /// destination assignment local (Phase 37). Lowers to a byte `memmove` when
    /// `of` is trivially relocatable, else to the generated move helper.
    Relocate {
        value: Operand,
        of: TyId,
    },
    /// Raw byte copy/move `T.raw_copy(dst, src, count)` (trusted-only).
    ///
    /// `elem` is `Some(T)` for the element-aware range helpers
    /// `T.move_range`/`T.relocate_range` (Phase 37 increment 3): codegen picks
    /// bulk `memmove` for trivially relocatable elements and a per-element loop
    /// over the generated `tn_move_<T>` otherwise.
    MemCopy {
        dst: Operand,
        src: Operand,
        count: Operand,
        moving: bool,
        elem: Option<TyId>,
    },
    /// `T.drop_range(addr, count)` — runs `T`'s drop glue for
    /// `count` elements at `addr` (trusted-only, Phase 41; real from
    /// Phase 50 I4).
    DropRange {
        of: TyId,
        addr: Operand,
        count: Operand,
    },
    /// `T.raw_slice_from_parts(addr, len)` -> slice value (trusted-only).
    SliceFromParts {
        ptr: Operand,
        len: Operand,
        ty: TyId,
    },
    /// `Slice<T>.tail(start)`: the sub-view from `start` to the end, the
    /// base advanced and the length reduced (Phase 50 §6.3.2). Bounds-checked
    /// (`start <= len`) and producing the same `{ ptr, len }` layout.
    SliceTail {
        base: Operand,
        start: Operand,
    },
    /// `values[a..b]`: the sub-view of a slice base between two range
    /// endpoints (Phase 50 §3.3). A `None` endpoint is the base's start (0)
    /// or its length; the emission bounds-checks `0 <= start <= end <= len`.
    SliceRange {
        base: Operand,
        start: Option<Operand>,
        end: Option<Operand>,
    },
    /// `T.allocate(count)` â€” typed zero-initialized column allocation (Phase 41).
    ColumnAlloc {
        of: TyId,
        count: Operand,
        ty: TyId,
    },
    /// `col.set(i, v)` / `col.set_unchecked(i, v)` (Phase 41). Produces unit.
    IndexSet {
        base: Operand,
        index: Operand,
        value: Operand,
        unchecked: bool,
    },
    /// The address of the `index`-th element of a `{ ptr, len }` sequence as an
    /// integer (`address_of(col[i])`, Phase 40 projected place). The checked
    /// form bounds-checks exactly as `IndexSet` does; `unchecked` mirrors
    /// `get_unchecked`.
    IndexAddr {
        base: Operand,
        index: Operand,
        unchecked: bool,
    },
    /// `col.push(v)` â€” append to a column, yielding the (possibly grown) column.
    ColumnPush {
        base: Operand,
        value: Operand,
        ty: TyId,
    },
    /// Element widening/narrowing conversion (`widen`/`narrow`).
    Convert {
        value: Operand,
        ty: TyId,
    },
    /// Saturating integer add/subtract.
    Saturating {
        sub: bool,
        lhs: Operand,
        rhs: Operand,
        ty: TyId,
    },
    /// Modular integer add/multiply (`wrapping_add`/`wrapping_mul`, Phase 47
    /// §21.1): the operator's value modulo the width, which is the arithmetic the
    /// backends' unchecked operators already perform.
    Wrapping {
        mul: bool,
        lhs: Operand,
        rhs: Operand,
        ty: TyId,
    },
    /// Builds a tuple value `(a, b, ...)`.
    TupleCtor {
        elems: Vec<Operand>,
        ty: TyId,
    },
    /// Reads tuple element `index`.
    TupleField {
        value: Operand,
        index: u32,
        ty: TyId,
    },
    MaybeCtor {
        some: bool,
        value: Option<Operand>,
        ty: TyId,
    },
    ResultCtor {
        is_ok: bool,
        value: Operand,
        ty: TyId,
    },
    /// User-defined enum construction `Enum.Variant(args)` (G07 core,
    /// Phase 46 rev 2): `variant` is the `Variant` def, `args` the payload
    /// operands in declaration order.
    EnumCtor {
        variant: DefId,
        args: Vec<Operand>,
        ty: TyId,
    },
    Format(Vec<Operand>, TyId),
    HasVariant {
        value: Operand,
        variant: VariantRef,
        ty: TyId,
    },
    Payload {
        /// Bind a borrowed pattern local to the payload slot, not a snapshot.
        by_ref: bool,
        value: Operand,
        variant: VariantRef,
        index: u32,
        ty: TyId,
    },
    Len(Operand, TyId),
    /// The built-in `string.clone` (Phase 03 §5.10): a new buffer with the operand's bytes.
    /// The result is a fresh owner (the drop elaboration counts it as owned).
    StringClone(Operand),
    ReadElement {
        value: Operand,
        index: Operand,
        ty: TyId,
    },
    Range {
        start: Option<Operand>,
        end: Option<Operand>,
        inclusive: bool,
        ty: TyId,
    },
    Is {
        value: Operand,
        target: TyId,
        ty: TyId,
    },
    /// Phase 52 (`unknown`): boxes a `Copy`, self-contained value of type `of`
    /// into a fresh heap box `{ info: *const TypeInfo, payload: *mut u8 }` of
    /// type `ty`. The descriptor identifies `of` at runtime (`is`/`try_cast`).
    UnknownCtor {
        value: Operand,
        of: TyId,
        ty: TyId,
    },
    /// Phase 52 (`unknown`): reads the payload of the box `value` as `ty`, the
    /// narrowed type of an `if (v is T)` true branch.
    UnknownPayload {
        value: Operand,
        of: TyId,
        ty: TyId,
    },
    /// The defining rvalue of a `read`/`write` binding. A local-place `write`
    /// handle aliases `base.path`; each path entry carries its result type.
    AccessRef {
        /// Physical representation, independent of the access permission.
        /// A read reborrow of an owning payload must retain its address.
        by_ref: bool,
        base: Operand,
        path: Vec<(DefId, TyId)>,
        kind: HirAccess,
    },
    /// The address of an *indexed* place (`items[0]`), typed as the element `ty`. A
    /// by-reference argument and a compiler-known receiver are bound by reference exactly
    /// as a field path is, and an element is not a field path, so it takes its own form;
    /// `unchecked` skips the bounds check the checked form performs. A tuple
    /// component uses a statically checked constant index and its aggregate slot.
    AccessIndexRef {
        base: Operand,
        index: Operand,
        unchecked: bool,
        /// The field tail *inside* the element, root to leaf: `items[0].hits` gives
        /// `[hits]` and an element that is itself an aggregate is addressed through it
        /// exactly as a field path from a local is.
        path: Vec<(DefId, TyId)>,
        ty: TyId,
    },
    /// Constructs a closure value `{ fn_ptr, env_ptr }`, allocating the
    /// environment and storing the captures (Phase 17).
    ClosureCtor {
        id: u32,
        captures: Vec<Operand>,
        ty: TyId,
    },
    /// Phase 49 §2.6: materializes an `extern(C)`/`extern(native)` function
    /// item as its 8-byte function-pointer address (`name` is the linker or
    /// internal symbol, matching [`Rvalue::Call`]). Both backends emit the
    /// symbol as a value; a non-`extern` function item never produces this.
    FnAddr {
        name: String,
        ty: TyId,
    },
    /// Reads capture `index` from the current closure's environment. `by_ref`
    /// means the env field is a pointer to the enclosing frame local.
    EnvLoad {
        index: u32,
        by_ref: bool,
        ty: TyId,
    },
    /// The *address* capture `index` holds (Phase 47 increment I). A by-reference
    /// capture's env field is the enclosing frame local's address as an `i64`
    /// (Phase 17), and this operation yields that address as an address-valued local -
    /// an `indirect` local in both backends - so a compiler-known operation on a
    /// *captured* receiver (`Atomic<T>`, `Shared<T, Policy>`, a by-reference argument)
    /// acts on the enclosing storage instead of on a copy of it.
    EnvAddr {
        index: u32,
        ty: TyId,
    },
    /// Calls a closure value (indirect).
    CallClosure {
        callee: Operand,
        args: Vec<Operand>,
        ty: TyId,
    },
    /// Phase 47 increment I: runs the outlined `closure` over `count` indices on the
    /// runtime's worker pool, `grainsize` iterations per chunk (0 = auto,
    /// -1 = caller only). Compiler-owned because neither call form can name a runtime
    /// symbol; the runtime receives the closure pair by address, whose two-word layout
    /// (code then environment) is the one the backends already use for every closure call.
    ParallelFor {
        count: Operand,
        closure: Operand,
        grainsize: i64,
    },
    /// Phase 47 increment E: the slot the running pooled body executes under, as the
    /// runtime's pool reports it (`tn_parallel_current_worker`). Compiler-owned for the
    /// same reason `ParallelFor` is - the symbol is not a declaration the language can
    /// name - and it is what indexes a per-slot `local`/`reduce` view, so a body reads
    /// exactly the instance its own slot owns.
    ParallelSlot {
        ty: TyId,
    },
    /// Phase 47 rev 67 (H3a): whether the pooled iteration running now has been cancelled
    /// (`tn_cancel_poll`): a failure was recorded at a lower index. A `bool`.
    CancelPoll {
        ty: TyId,
    },
    /// Phase 47 increment E: the participating slot count a pooled call over `count`
    /// with `grainsize` will use (`tn_parallel_workers`), asked before the call so
    /// per-slot storage can be sized and its cells combined afterwards.
    ParallelWorkers {
        count: Operand,
        grainsize: i64,
        ty: TyId,
    },
    /// A dynamically-dispatched (virtual) method call: loads the method from the
    /// receiver's vtable slot and calls it with the receiver and `args`.
    VirtualCall {
        recv: Operand,
        slot: u32,
        args: Vec<Operand>,
        ty: TyId,
        /// The declaration is a view of the receiver (`read`/`write` result), so
        /// the result owns nothing (Phase 41 §4.1). A writable place (`-> write T`
        /// plain) is a `Ptr<T>` and is handled by `PlaceFromPtr`, not here.
        view: bool,
    },
    /// Builds an interface value (fat pointer `{data, itable}`) from a concrete
    /// value.
    InterfaceCtor {
        value: Operand,
        iface: DefId,
        ty: TyId,
    },
    /// A call through an interface value's itable: loads the method at `slot`
    /// and calls it with the interface's `data` and `args`. `arg_access` is the
    /// contract's declared access per argument (after the receiver): a `write`
    /// argument is passed as its address, exactly as a static call passes a
    /// by-reference parameter (Phase 47 F.2).
    InterfaceCall {
        recv: Operand,
        slot: u32,
        args: Vec<Operand>,
        arg_access: Vec<hir::HirAccess>,
        ty: TyId,
        /// As `VirtualCall::view`: the slot's declared result is a view.
        view: bool,
    },
    /// No producer.
    Nop,
}

/// MIR statements.
///
/// Which variants the pipeline produces (CR-mir-09, Phase 6 rev 6): every variant is
/// produced by `mir::lower` except `StorageLive`, `StorageDead`, `ReadAccess`,
/// `WriteAccess`, `EndAccess` and `Nop`, which no pass constructs (they are accepted by the
/// verifier, the dump and the analyses so a future marker pass can emit them), and
/// `Alloc`/`ResolveStorage`, which `analyses::mir_storage::apply` adds after the storage
/// decision. There is no `SetDiscriminant`: an enum write is `Rvalue::EnumCtor`, a tag test
/// is `Rvalue::HasVariant`.
#[derive(Clone, Debug, PartialEq)]
pub enum Stmt {
    /// Starts a scoped loan after capture construction; identity survives MIR rewrites.
    BeginLoan(AccessId),
    AsyncScopeExit(Operand),
    AsyncSpawn(Operand),
    Assign(LocalId, Rvalue),
    StoreField {
        base: LocalId,
        field: DefId,
        value: Operand,
    },
    /// A store to one element of a tuple local (`t.0 = v`). The named-field store
    /// carries a `DefId`; a tuple element has only its position.
    StoreTupleField {
        base: LocalId,
        index: u32,
        value: Operand,
    },
    /// Writes capture `index` in the current closure's environment.
    StoreEnv {
        index: u32,
        by_ref: bool,
        value: Operand,
    },
    /// Writes a top-level `let` global's program storage (Phase 45).
    GlobalStore {
        def: DefId,
        value: Operand,
    },
    /// Writes a local `static let`'s persistent program storage (Phase 45).
    StaticStore {
        id: StaticId,
        value: Operand,
    },
    /// Enters a region (arena) scope; heap allocations go to it.
    RegionEnter,
    /// Exits the current region, freeing its arena.
    RegionExit,
    /// Phase 47 §5/§6: enters a `parallel` region and its implicit join. v1
    /// lowers the region to the legal sequential schedule, so neither marker
    /// carries runtime work; they keep the region and its boundaries visible
    /// in MIR for the DAG analysis and for tooling.
    ParallelEnter {
        /// True when the region is the `parallel for` form (its single node is the
        /// loop); the cross-iteration conflict check keys off this.
        iteration: bool,
        /// §5's executor request, as the checker resolved it (E4713 for a request a
        /// static capacity cannot honor). It is descriptive on the serial schedule —
        /// this build grants one participating slot — and it keeps the request visible
        /// in `--emit-mir` for the executor increment to consume.
        request: ast::RegionRequest,
    },
    /// The end of the scope of a statement-declared local `LocalId` (Phase 54 rev 9, condition
    /// 7 (b)). The lowering emits one per local on the normal exit of a statement list and on
    /// every early exit that leaves it (`return`, `break`, `continue`, the `?` return). It is a
    /// marker only: no code is generated for it, and it neither moves nor drops anything; the
    /// drop obligations keep their places.
    ScopeEnd(LocalId),
    ParallelExit,
    /// Phase 47 §24: the region's lexical phase boundary (`join;`). Every node the
    /// walk has opened when this marker is reached happens-before every node opened
    /// after it — the DAG's phase edges. The marker carries no runtime work: the
    /// serial schedule is already a legal execution of the boundary.
    ParallelPhase,
    /// Phase 47 §35.2: the recognized cancellation checkpoint
    /// (`cancellation.check()`), the design's MIR `CancelCheck`. It carries no runtime
    /// work on v1 — nothing can request cancellation yet — and it is what the effect
    /// summary reads: a body containing one is `CancellationObservable`.
    CancelCheck,
    /// Phase 47 §4.1: a resolved surface `spawn`. The marker names which structured
    /// scope resolved it — the two constructs are distinct from HIR onward — and the
    /// spawned work follows it inline: a spawned item is owned by the enclosing region
    /// and cannot outlive it, so the sequential schedule is a legal one.
    Spawn {
        kind: ast::SpawnKind,
    },
    /// One DAG node of a `parallel` region: the region statement that follows
    /// it, in the region's canonical (source) order. Ids are region-local and
    /// dense (`N0`, `N1`, …; a nested region restarts them inside itself),
    /// which is the identity the access-summary DAG addresses.
    ParallelNode {
        canonical_id: u32,
    },
    /// No producer (Phase 10 rev 2): liveness, not markers, is the output of that phase.
    StorageLive(LocalId),
    /// No producer (see `StorageLive`).
    StorageDead(LocalId),
    Drop(LocalId),
    /// Drops the value a store is about to overwrite (Phase 16 P16.5.2b). `LocalId`
    /// is a temporary holding a copy of the replaced place, read just before the
    /// store; it is dropped like `Drop`. A store to a place that is moved out
    /// elsewhere in the body has no such statement (`mir_drops`).
    DropOld(LocalId),
    /// Drops `local` only when the drop flag `flag` is still true (Phase 16):
    /// used for locals that may be moved on some paths. `moved` lists the
    /// aggregate's sub-places that were moved out, each with the flag that
    /// guards *that field's* drop (Phase 28 §5.6, per-field drop flags): a
    /// listed field is dropped only when its flag is still set, so a
    /// neutralized (zeroed) slot does not run its destructor.
    DropIfFlag {
        local: LocalId,
        flag: LocalId,
        moved: Vec<(DefId, LocalId)>,
        /// Constant element indices of a fixed array moved out (`MoveIndex`), each with
        /// the flag that guards that element's drop (Phase 54 §2.7 item 3): a listed
        /// element is dropped only when its flag is still set.
        moved_elements: Vec<(u64, LocalId)>,
    },
    /// No producer (Phase 11 rev 3): access regions come from the handle local's live range.
    ReadAccess(LocalId, AccessId),
    /// No producer (see `ReadAccess`).
    WriteAccess(LocalId, AccessId),
    /// No producer (see `ReadAccess`).
    EndAccess(AccessId),
    Alloc {
        local: LocalId,
        storage: StorageCandidate,
    },
    ResolveStorage(LocalId, StorageKind),
    /// A source position (rev 72): the statements that follow, up to the next marker, came
    /// from this span. It emits no code; the LLVM backend turns it into a debug location so
    /// a breakpoint or a step lands on a statement. Lowering inserts one before each HIR
    /// statement that has a span. Being a real statement, it moves with its neighbours
    /// when a pass inserts or removes statements (a side table keyed by index would not).
    Loc(span::Span, Vec<u32>),
    Nop,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Terminator {
    AsyncSuspend {
        resume: BlockId,
        cleanup: BlockId,
        initial: bool,
    },
    AsyncDestroy,
    Goto(BlockId),
    Branch {
        cond: Operand,
        then_block: BlockId,
        else_block: BlockId,
    },
    Return(Option<Operand>),
    Unreachable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BasicBlock {
    pub stmts: Vec<Stmt>,
    pub term: Terminator,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LocalDecl {
    pub id: LocalId,
    pub name: Symbol,
    pub ty: TyId,
    pub access: HirAccess,
    pub storage: Option<ast::StorageIntent>,
    pub span: span::Span,
    /// Explicit `@align(N)` minimum alignment, if any.
    /// Phase 47 increment E: the `let local` / `let reduce` modifier, if any.
    /// The cross-iteration conflict check exempts such a local's writes.
    pub parallel: Option<hir::ParallelStorage>,
    pub align: Option<u32>,
    /// Lexical scope identity (A16-04/P16.5.8e): locals declared in the same
    /// statement-list scope share it, so the verifier can check reverse
    /// declaration order. `u32::MAX` means no lexical scope end (parameters,
    /// compiler temporaries, drop flags).
    pub scope: u32,
}

/// Metadata for a `read`/`write` binding: which owner it refers to.
#[derive(Clone, Debug, PartialEq)]
pub struct AccessDecl {
    pub local: LocalId,
    pub base: LocalId,
    /// Field path from `base` to the accessed place (empty = whole value).
    pub path: Vec<DefId>,
    pub kind: HirAccess,
    pub id: AccessId,
    pub span: span::Span,
    /// Program storage this access is *over* (Phase 45 increment 10,
    /// E4506): set when the binding's initializer was a bare global or
    /// local-`static` path, so the access's place is the `StorageId`
    /// itself rather than the snapshot's frame local. Field projections
    /// of storage keep `None` (whole-storage regions, recorded boundary).
    pub storage: Option<ReadTarget>,
    /// A **loan only** (Phase 24 rev 27): the local does not hold the place's address, it
    /// merely keeps `base` write-borrowed for as long as it is live (the iterator
    /// `coll.iter_mut()` returns). The backends do not treat such a local as an alias.
    pub loan_only: bool,
}

#[derive(Clone, PartialEq)]
pub struct MirBody {
    /// Logical result access after concrete substitution; factories remain owned Tasks.
    pub return_access: Option<ast::Access>,
    /// Callable Task<T> type; ret remains the logical output T.
    pub async_task: Option<TyId>,
    pub owner: DefId,
    /// Stable incremental key: source path + substitution fingerprint.
    /// `owner` is a session-local allocation index and must never be a
    /// cache key; `key` is stable across edits elsewhere.
    pub key: BodyKey,
    /// Unique codegen name (e.g. `tn_f12` or `tn_c3`).
    pub name: String,
    /// Closure id, if this body is a lifted closure (Phase 17).
    pub closure: Option<u32>,
    /// Types of the closure's captured values, in environment order.
    pub capture_tys: Vec<TyId>,
    /// Closure bodies receive a leading environment pointer parameter.
    pub has_env: bool,
    pub ret: TyId,
    pub arg_count: usize,
    pub locals: Vec<LocalDecl>,
    pub access: Vec<AccessDecl>,
    pub blocks: Vec<BasicBlock>,
    pub entry: BlockId,
    /// Source spans of storage reads, keyed by program point
    /// `(block, statement index)`; terminator reads use `(block, stmts.len())`.
    /// Populated by lowering so definite-initialization diagnostics (E4505)
    /// can point at the read itself (Phase 45).
    pub read_spans: HashMap<(u32, u32), Vec<(ReadTarget, span::Span)>>,
}

#[derive(Clone)]
pub struct Mir {
    pub bodies: Vec<MirBody>,
    /// Phase 50 I4 (**P50-07-R4**): a concrete type with a declared destructor
    /// (`core.ops.Drop`) -> the codegen symbol of its generated drop glue (the
    /// destructor body monomorphized for that type). A drop site calls it
    /// instead of dropping fields only.
    pub destructor_glue: HashMap<TyId, String>,
    /// Every emitted generic instance body, keyed by the method and its
    /// substitution, so a consumer that needs the instance (a per-instantiation
    /// itable, Phase 50 I4/P50-I4-R2) can name it.
    pub instance_names: HashMap<(DefId, GenericArgs), String>,
    /// Mutation counter: every pass that rewrites the bodies in place calls
    /// [`Mir::touch`], so a cache keyed on it (`analyses::Db`) can never serve a
    /// result computed before the rewrite. Session identity, never persisted.
    pub generation: u64,
}

impl Mir {
    /// Records that the bodies are about to change (or changed) in place.
    pub fn touch(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }
}

impl Mir {
    /// Monomorphized default body used by an itable for `def`.
    /// The instance of default method `method` for the implementer instance
    /// `(def, substs)` of a generic implementer (C5c, Phase 50 I4): its body is
    /// keyed by the receiver type `Class(def, substs)` or `Struct(def, substs)`,
    /// not by the implementer arguments, so the backends find it through here.
    pub fn generic_default_instance(
        &self,
        cx: &ty::TyCtx,
        def: DefId,
        substs: &ty::GenericArgs,
        method: DefId,
    ) -> Option<String> {
        self.instance_names.iter().find_map(|((m, args), name)| {
            let [recv] = args.types() else {
                return None;
            };
            let (d, a) = match cx.kind(cx.resolve(*recv)) {
                ty::TyKind::Struct(d, a) | ty::TyKind::Enum(d, a) | ty::TyKind::Class(d, a) => {
                    (*d, a)
                }
                _ => return None,
            };
            let same = d == def
                && a.consts == substs.consts
                && a.types().len() == substs.types.len()
                && a.types()
                    .iter()
                    .zip(&substs.types)
                    .all(|(x, y)| cx.resolve(*x) == cx.resolve(*y));
            (*m == method && same).then(|| name.clone())
        })
    }

    pub fn default_method_body(
        &self,
        cx: &ty::TyCtx,
        def: DefId,
        method: DefId,
    ) -> Option<&MirBody> {
        self.bodies.iter().find(|body| {
            body.owner == method
                && body.locals.first().is_some_and(|recv| {
                    matches!(
                        cx.kind(cx.resolve(recv.ty)),
                        ty::TyKind::Struct(d, _) | ty::TyKind::Class(d, _) if *d == def
                    )
                })
        })
    }

    /// The entry body selected by both backends, in MIR emission order.
    pub fn entry_body(&self, defs: &DefTable) -> Option<&MirBody> {
        self.bodies.iter().find(|body| {
            (body.owner.0 as usize) < defs.len() && defs.get(body.owner).name.as_ref() == "main"
        })
    }
}

pub struct MirResult {
    pub mir: Mir,
    pub errors: Vec<Diagnostic>,
}

/// Stable incremental key for a monomorphized MIR body (Task 2, additive).
///
/// `path` is the source path (e.g. `"pkg/mod::fn_name"`), stable across edits
/// elsewhere; `substs_fp` fingerprints the monomorphization substitutions
/// (`0` for non-generic bodies). Replaced by a real fingerprint in Task 11.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct BodyKey {
    pub path: String,
    pub substs_fp: u64,
}

pub fn body_key(owner_path: &str, substs_fp: u64) -> BodyKey {
    BodyKey {
        path: owner_path.to_string(),
        substs_fp,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_key_distinguishes_path_and_substs() {
        assert_eq!(body_key("pkg::f", 0), body_key("pkg::f", 0));
        assert_ne!(body_key("pkg::f", 0), body_key("pkg::f", 1));
        assert_ne!(body_key("pkg::f", 0), body_key("pkg::g", 0));
    }

    #[test]
    fn global_physical_identity_separates_compilation_instances() {
        // Phase-45 §6 invariant 11 / design §17.2: HOST and TARGET share the
        // declaration identity but receive distinct physical storage, and
        // the HOST symbol keeps the historical `tn_g<def>` spelling.
        let host = GlobalId::host(DefId(7));
        let target = GlobalId {
            ciid: CompilationInstance::Target,
            decl: DefId(7),
        };
        assert_eq!(host.decl, target.decl, "declaration identity is shared");
        assert_eq!(host.symbol(), "tn_g7", "HOST spelling is stable");
        assert_ne!(host.symbol(), target.symbol(), "physical identities differ");
    }

    #[test]
    fn static_symbols_carry_the_compilation_instance_axis() {
        // Design §17.4: one physical symbol per (ciid, owner, def); the
        // HOST spelling is the historical `tn_ls_<owner>_<def>`.
        let host = static_symbol(CompilationInstance::Host, "main", DefId(3));
        let target = static_symbol(CompilationInstance::Target, "main", DefId(3));
        assert_eq!(host, "tn_ls_main_3");
        assert_ne!(host, target);
        assert_ne!(
            host,
            static_symbol(CompilationInstance::Host, "other", DefId(3))
        );
    }

    #[test]
    fn body_keys_are_stable_across_lower_runs() {
        let first = lower_keys();
        let second = lower_keys();
        assert!(!first.is_empty());
        assert_eq!(first, second);
    }

    fn lower_keys() -> Vec<BodyKey> {
        let mut sm = span::SourceMap::new();
        let src = sm.add("t.tn", "function f(a: i32): i32 { return a + 1; }");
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
            .map(|(def, args)| (*def, args.clone()))
            .collect::<Vec<_>>();
        let methods = checked.tables.methods.clone();
        let result = crate::lower::lower(
            &hir,
            &mut checked.cx,
            &instances,
            &methods,
            &mut checked.tables,
            &mut checked.struct_instances,
            &resolved.defs,
            false,
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        result.mir.bodies.iter().map(|b| b.key.clone()).collect()
    }
}
