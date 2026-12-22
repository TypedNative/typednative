//! HIR data types (pure move from `lib.rs`).

use ast::{Access, BinOp, StorageIntent, UnOp};
use resolve::DefId;
use span::Span;
use symbol::Symbol;
use ty::{GenericArgs, TyId};

pub type HirLocalId = u32;

/// Access intent in HIR. `Owned` is the default for plain bindings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HirAccess {
    Owned,
    Read,
    Write,
    Move,
}

pub(crate) fn hir_access(access: Option<Access>) -> HirAccess {
    match access {
        None => HirAccess::Owned,
        Some(Access::Read) => HirAccess::Read,
        Some(Access::Write) => HirAccess::Write,
        Some(Access::Move) => HirAccess::Move,
    }
}

/// The access of a **parameter** (S13, Phase 09 rev 6): an unmarked parameter is a
/// `read` access. `let` keeps [`hir_access`], where the unmarked form is an owner.
pub(crate) fn hir_param_access(access: Option<Access>) -> HirAccess {
    match access {
        None => HirAccess::Read,
        Some(a) => hir_access(Some(a)),
    }
}

pub struct Hir {
    /// Local bindings proven to access a default-allocator map only under its lock.
    pub(crate) protected_maps: std::collections::HashSet<DefId>,
    pub functions: Vec<HirFn>,
    /// Lifted closure bodies (Phase 17).
    pub closures: Vec<ClosureFn>,
    /// Closure literals whose environment captures a live `@fixed_address`
    /// value by move (Phase 40 P40.4.10 / design §13). A by-reference capture
    /// borrows the value and is not recorded. The spans are reported as E4010
    /// by [`crate::fixed_address::check`].
    pub fixed_address_moves: Vec<span::Span>,
}

pub struct HirFn {
    pub def: DefId,
    /// Canonical lowered availability constraint, evaluated per MIR instance.
    pub where_clause: Option<HirPredicate>,
    /// Generic parameter defs (empty when not generic).
    pub generics: Vec<DefId>,
    pub body: Body,
}

/// A lifted closure body. Captured values live in a heap environment; the
/// closure's index space is separate from function `DefId`s.
pub struct ClosureFn {
    /// Cold async outline: callable result is Task<body.ret>.
    pub is_async: bool,
    /// A range worker executes within an implicit parallel region.
    pub is_parallel_worker: bool,
    pub id: u32,
    /// The function whose body contains this closure literal (CR-mir-06): the
    /// `BodyKey` path is `owner::closure#<ordinal>`, so a key never depends on a
    /// program-order allocation counter.
    pub owner: resolve::DefId,
    /// The closure's ordinal among the closures of `owner`, in lowering order.
    pub ordinal: u32,
    pub params: Vec<HirLocalId>,
    pub captures: Vec<CaptureMeta>,
    pub body: Body,
}

#[derive(Clone, Copy, Debug)]
pub struct CaptureMeta {
    /// Environment field type: the value type, or `Ptr(value)` for a
    /// by-reference capture (Phase 17).
    pub ty: TyId,
    pub by_move: bool,
    /// `ByRead`/`ByWrite`: the env field is a pointer to the enclosing frame
    /// local (only for non-escaping closures).
    pub by_ref: bool,
}

/// An enclosing closure's capture index, and whether it holds an address (by reference).
#[derive(Clone, Copy, Debug)]
pub struct EnvSource {
    pub index: u32,
    pub by_ref: bool,
}

/// A closure literal at a use site: the captures that must be copied/moved into
#[derive(Clone, Debug)]
/// the environment.
pub struct CaptureUse {
    /// The enclosing frame's local (unused when `env` is set).
    pub source: HirLocalId,
    /// Set when the enclosing closure body captured the variable itself: the capture is read from
    /// that closure's environment (Phase 54 rev 9, condition 7 (d)), not from the enclosing frame.
    pub env: Option<EnvSource>,
    /// The captured value type (for materializing a by-ref address).
    pub value_ty: TyId,
    pub by_move: bool,
    pub by_ref: bool,
    /// The body mutates this capture or passes it to a write parameter.
    pub write: bool,
    /// Where the capture happens (the closure literal or the pooled loop), so a diagnostic about
    /// consuming the captured local (E2510) is anchored there and not at the module start.
    pub span: span::Span,
}

pub struct Body {
    pub params: Vec<HirLocalId>,
    pub locals: Vec<LocalDecl>,
    pub stmts: Vec<Stmt>,
    pub ret: TyId,
}

/// Phase 47 increment E: a `let local` / `let reduce` binding, as the parallel
/// storage rules see it. A slot-local is one instance per participating
/// execution slot of its region (not thread-local storage); a reducer is the
/// region accumulator, updated through its declared combine.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ParallelStorage {
    Slot,
    Reducer,
}

#[derive(Clone)]
pub struct LocalDecl {
    pub id: HirLocalId,
    pub def: Option<DefId>,
    pub name: Symbol,
    pub ty: TyId,
    pub access: HirAccess,
    pub storage: Option<StorageIntent>,
    pub span: span::Span,
    /// Explicit `@align(N)` minimum alignment, if any.
    pub align: Option<u32>,
    /// Phase 47 increment E: the `let local` / `let reduce` modifier, if any.
    pub parallel: Option<ParallelStorage>,
}

/// The whole-value operations of `Atomic<T>` (Phase 47 §20). Each one is a
/// single atomic step on the binding, so a region can recognize it: it is a
/// primitive, not a library call (E4701's "Atomic" remedy).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AtomicOp {
    /// `load()` — read the whole value.
    Load,
    /// `store(value)` — write the whole value.
    Store,
    /// `fetch_add(value)` — add and return the *previous* value.
    FetchAdd,
    /// `fetch_sub(value)` — subtract and return the *previous* value.
    FetchSub,
    /// `compare_exchange(expected, desired)` — write `desired` only when the stored
    /// value is `expected`, reporting whether it did. The shipped `core.atomic`
    /// wrapper of the runtime's own primitive (`cas_usize`) already has this shape and
    /// this result (`bool`), so the compiler-known operation mirrors it rather than
    /// inventing a second spelling (the F row's recorded assumption).
    CompareExchange,
}

/// A `core.atomic.AtomicOrdering` variant, resolved to the immediate each
/// backend spells as its own ordering. `SeqCst` is the design's default when an
/// operation does not name one (Phase 47 §20).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum AtomicOrder {
    Relaxed,
    Acquire,
    Release,
    AcqRel,
    #[default]
    SeqCst,
}

/// The recognized locking policy of a `std.sync.Shared<T, Policy>` critical section
/// (Phase 47 §19). A `Mutex` takes its single lock word exclusively for both the
/// read and the write operation; an `RwLock` splits that same word into a writer flag
/// and a reader count, so `read` is a shared acquisition and `write` the exclusive one.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SyncPolicy {
    #[default]
    Mutex,
    RwLock,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Const {
    Int(i64),
    Float(f64),
    Str(String),
    Char(char),
    Bool(bool),
    Unit,
    /// The `Uninitialized` lifecycle state as a value — the lowered form of
    /// `undefined` (Phase 45, frozen decision 4). Codegen materializes it as
    /// zero-filled storage; an observable read is rejected with E4505.
    Undef,
}

#[derive(Clone, Copy, Debug)]
pub enum VariantRef {
    OptionalSome,
    ResultOk,
    ResultErr,
    User(DefId),
}

/// The residual path of a lowered `try … else` (Phase 1/3).
#[derive(Clone)]
pub enum ElseResidual {
    /// `else return` — propagate the residual unchanged from the enclosing
    /// function (`none` for `T?`; `.Err(error)` for `Result<T,E>`). `stmts` are
    /// the enclosing `for write … of` store-backs that run on this exit before
    /// the function returns (Phase 13 §5.4b, A13-02).
    Return { stmts: Vec<Stmt> },
    /// `else (let error) { … }` — the `Result` residual payload is bound into
    /// `local`; `stmts`/`value` are the handler body (its value, if present,
    /// is unified with the success type).
    Bind {
        local: HirLocalId,
        stmts: Vec<Stmt>,
        value: Option<Box<Expr>>,
    },
    /// `else { … }` / `else expr` — fallback value unified with the success
    /// type (or a diverging block).
    Fallback {
        stmts: Vec<Stmt>,
        value: Option<Box<Expr>>,
    },
}

/// Component-wise unary math built-ins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MathUnaryOp {
    Abs,
    Sin,
    Cos,
    Tan,
    Floor,
    Ceil,
    Round,
    /// Phase 52 52B §26: the fraction toward zero, which the float-to-int
    /// compositions name.
    Trunc,
}

impl MathUnaryOp {
    pub fn mnemonic(self) -> &'static str {
        match self {
            MathUnaryOp::Abs => "abs",
            MathUnaryOp::Sin => "sin",
            MathUnaryOp::Cos => "cos",
            MathUnaryOp::Tan => "tan",
            MathUnaryOp::Floor => "floor",
            MathUnaryOp::Ceil => "ceil",
            MathUnaryOp::Round => "round",
            MathUnaryOp::Trunc => "trunc",
        }
    }
}

/// Component-wise binary math built-ins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MathBinaryOp {
    Min,
    Max,
}

impl MathBinaryOp {
    pub fn mnemonic(self) -> &'static str {
        match self {
            MathBinaryOp::Min => "min",
            MathBinaryOp::Max => "max",
        }
    }
}

/// REDUCTION operations for `simd` values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReduceOp {
    Add,
    Min,
    Max,
    And,
    Or,
}

/// Mask tests (`any`/`all`/`none`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskTestOp {
    Any,
    All,
    None,
}

#[derive(Clone)]
pub enum Callee {
    Direct {
        def: DefId,
        /// Concrete substitutions for a monomorphized instance (empty when the
        /// callee is not generic).
        substs: GenericArgs,
    },
    Indirect(Box<Expr>),
    BuiltinPrint,
    /// The scalar `println` (Phase 20 §13 item 6): print the value, then one
    /// line break, without building a temporary string.
    BuiltinPrintln,
    /// A method call on a generic parameter bound by an interface:
    /// `value.m(args)` where `T: I`. Resolved to a concrete method per
    /// monomorphized instance.
    Bound {
        param: DefId,
        name: Symbol,
    },
    /// A call to an interface default method instantiated for a concrete type.
    /// `method_substs` are the method's own generic substitutions (empty when
    /// the default method is not generic); the receiver is the trailing `Self`
    /// substitution. The order matches `HirFn::generics` for the method.
    Default {
        def: DefId,
        for_type: TyId,
        method_substs: Vec<TyId>,
    },
    /// A dynamically-dispatched (virtual) method call: `recv.slot(args)`.
    Virtual {
        slot: u32,
        /// Phase 41 rev 13: the method returns a place (`-> write T`), so the
        /// call's result is a `Ptr<T>`.
        place: bool,
    },
    /// A dynamic call through an interface value's itable. arg_access carries
    /// the contract's declared parameter accesses (aligned with the arguments
    /// after the receiver), so a write argument is passed as a place
    /// (Phase 47 F.2).
    Interface {
        slot: u32,
        arg_access: Vec<HirAccess>,
        /// Phase 41 rev 13: the slot returns a place (`-> write T`), so the
        /// call's result is a `Ptr<T>`.
        place: bool,
    },
}

#[derive(Clone)]
pub enum Expr {
    Const(Const, TyId),
    /// Fixed array type and result type. Resolve symbolic lengths at specialization.
    ArrayLen(TyId, TyId),
    /// A read of a local binding. The span is the read site (synthetic reads
    /// introduced by desugaring carry a zero-width sentinel span), so
    /// definite-initialization diagnostics point at the use (Phase 45).
    Local(HirLocalId, TyId, span::Span),
    /// A read of a top-level `let` global's program storage (Phase 45); the
    /// span is the read site.
    Global(DefId, TyId, span::Span),
    /// A read of a local `static let`'s program storage (Phase 45). The `DefId`
    /// is the `LocalStaticDefId`; per-substitution storage identity is assigned
    /// during MIR lowering. The span is the read site.
    Static(DefId, TyId, span::Span),
    /// Phase 49 §2.6: an `extern(C)`/`extern(native)` function item used as a
    /// value, materialized as its 8-byte function-pointer address. `substs`
    /// mirror `Callee::Direct` (empty for the non-generic extern functions that
    /// may materialize; a generic extern is E4901). `ty` is the function-
    /// pointer type. Non-`extern` function items never reach this node — they
    /// remain **E4924**.
    FnRef {
        def: DefId,
        substs: GenericArgs,
        ty: TyId,
    },
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        ty: TyId,
    },
    Unary {
        op: UnOp,
        operand: Box<Expr>,
        ty: TyId,
    },
    Field {
        base: Box<Expr>,
        field: DefId,
        ty: TyId,
        /// The source span of the whole `base.field` expression (A28-09), or the
        /// span of the node a synthesized access stands for.
        span: span::Span,
    },
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
        ty: TyId,
    },
    /// `Slice<T>.tail(start)`: the sub-view from `start` to the end
    /// (pointer advanced by `start`, length reduced by it), bounds-checked
    /// (Phase 50 §6.3.2).
    SliceTail {
        base: Box<Expr>,
        start: Box<Expr>,
        ty: TyId,
    },
    /// `values[a..b]`: the sub-view of a slice base between two range
    /// endpoints (Phase 50 §3.3). A missing endpoint is the base's start (0) or
    /// its length; the lowering bounds-checks `0 <= start <= end <= len`.
    SliceRange {
        base: Box<Expr>,
        start: Option<Box<Expr>>,
        end: Option<Box<Expr>>,
        ty: TyId,
    },
    Call {
        callee: Callee,
        args: Vec<Expr>,
        ty: TyId,
        /// The call expression's span (Phase 45, E4507 diagnostics).
        span: span::Span,
    },
    StructCtor {
        def: DefId,
        args: Vec<Expr>,
        ty: TyId,
        /// The constructor expression's span. Kept through MIR lowering so an
        /// allocation-site temporary (a GC object with no binding of its own)
        /// can carry the real source location into storage diagnostics.
        span: span::Span,
    },
    /// A vector constructor: `vec3(a, b, c)` or `vec4(x)` (splat).
    VecCtor {
        args: Vec<Expr>,
        splat: bool,
        ty: TyId,
    },
    /// A component access or swizzle: `v.x` (one lane) or `v.zyx` (many).
    VecSwizzle {
        value: Box<Expr>,
        lanes: Vec<u32>,
        ty: TyId,
    },
    /// A component-wise vector operation with scalar broadcasting.
    VecBinOp {
        op: ast::BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        ty: TyId,
    },
    /// Horizontal sum of a float vector to a scalar (`dot`, `length_squared`).
    VecReduceAdd {
        value: Box<Expr>,
        ty: TyId,
    },
    /// Scalar floating-point square root (`length`).
    FloatSqrt {
        value: Box<Expr>,
        ty: TyId,
    },
    /// Builds a matrix from column vectors.
    MatCtor {
        cols: Vec<Expr>,
        ty: TyId,
    },
    /// Extracts column `index` of a matrix as a vector.
    MatColumn {
        value: Box<Expr>,
        index: u32,
        ty: TyId,
    },
    /// A component-wise unary math built-in (`sin`, `abs`, `floor`, …).
    MathUnary {
        op: MathUnaryOp,
        value: Box<Expr>,
        ty: TyId,
    },
    /// A component-wise binary math built-in (`min`, `max`).
    MathBinary {
        op: MathBinaryOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        ty: TyId,
    },
    /// Lane-wise comparison of two `simd` values -> `mask<N>`.
    SimdCompare {
        op: ast::BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        ty: TyId,
    },
    /// Per-lane `select(mask, a, b)`.
    SimdSelect {
        mask: Box<Expr>,
        a: Box<Expr>,
        b: Box<Expr>,
        ty: TyId,
    },
    /// Horizontal reduction of a `simd` value to a scalar.
    SimdReduce {
        op: ReduceOp,
        value: Box<Expr>,
        ty: TyId,
    },
    /// `any`/`all`/`none` over a `mask`.
    MaskTest {
        op: MaskTestOp,
        value: Box<Expr>,
        ty: TyId,
    },
    /// `simd_load<N>(slice, index)` -> `simd<T, N>` (bounds-checked).
    SimdLoad {
        slice: Box<Expr>,
        index: Box<Expr>,
        ty: TyId,
    },
    /// `simd_store(slice, index, values)` (bounds-checked).
    SimdStore {
        slice: Box<Expr>,
        index: Box<Expr>,
        value: Box<Expr>,
        ty: TyId,
    },
    /// `gather(slice, indices)` -> `simd<T,N>` (bounds-checked).
    Gather {
        slice: Box<Expr>,
        indices: Box<Expr>,
        ty: TyId,
    },
    /// `scatter(slice, indices, values)` (bounds-checked).
    Scatter {
        slice: Box<Expr>,
        indices: Box<Expr>,
        values: Box<Expr>,
        ty: TyId,
    },
    /// `address_of(x)` -> i64 (used to observe alignment).
    AddressOf {
        value: Box<Expr>,
        ty: TyId,
    },
    /// `place(p)` (Phase 41 rev 13, BLK-3 slice 1): the **place** at `p`, typed as
    /// the pointee. It is not a value: the checker accepts it only as the
    /// initializer of a `let write` binding or the `return` of a `-> write T`
    /// function, so the only consumer is the place binding (MIR `PlaceAddr`).
    Place {
        value: Box<Expr>,
        ty: TyId,
    },
    /// `compile_error("message")` (Phase 42 rev 25): a diagnostic, reported by the MIR lowering
    /// only when the arm or loop body that holds it is selected for an instantiation.
    CompileError {
        message: String,
        span: span::Span,
        ty: TyId,
    },
    /// A value that **holds a write loan on the receiver of the call that produced it**
    /// (Phase 24 rev 27, BLK-3 slice 2): the iterator `coll.iter_mut()` returns points into
    /// `coll`, so for as long as it is live the collection is write-borrowed. Only the
    /// initializer of the synthesized iterator local of a `for write` uses it; MIR registers
    /// the loan (`register_access(local, receiver, [], Write)`) like the place binding does.
    Loaned {
        value: Box<Expr>,
        ty: TyId,
    },
    /// Compile-time `size_of(x)` / `align_of(x)` -> i64.
    LayoutOf {
        of: TyId,
        is_align: bool,
        ty: TyId,
    },
    /// Build-local type identity of the argument's static type (`typeid_of`).
    TypeIdOf {
        of: TyId,
        ty: TyId,
    },
    /// User-facing name of the argument's static type (`type_name_of`).
    TypeNameOf {
        of: TyId,
        ty: TyId,
    },
    /// Access code of the current `for type T of Pack` element
    /// (`pack_access()`): 0 = none, 1 = read, 2 = write, 3 = move.
    PackAccess {
        ty: TyId,
    },
    /// Compile-time `TypeMeta<T>` query (`field_count::<T>()`, ...).
    TypeMeta {
        of: TyId,
        field: ty::MetaField,
        index: i64,
        arg_index: i64,
        /// Constant string argument (`has_attr::<T>("component")`).
        name: String,
        ty: TyId,
    },
    /// Runtime `TypeInfo<T>` descriptor value `(id, size, alignment, flags)`.
    /// `span` locates a per-instance **E3801** (an `@opaque` receiver of a generic `T`).
    TypeInfo {
        of: TyId,
        ty: TyId,
        span: Span,
    },
    /// `public_required<F>()` (Phase 53 section 2.26): the canonical text a host requires of
    /// a member called through the public function type `of`. Resolved when the instance's
    /// type is known (MIR lowering), so a generic `F` works.
    PublicRequired {
        of: TyId,
        ty: TyId,
        span: Span,
    },
    /// Runtime `ReflectionData<T>` descriptor pointer (Phase 38, `@reflect`).
    Reflection {
        of: TyId,
        ty: TyId,
        span: Span,
    },
    /// `distinct::<D>(x)` / `underlying::<D>(x)`: an ABI-equal retag.
    Distinct {
        value: Box<Expr>,
        ty: TyId,
    },
    /// Raw memory read `T.raw_read(addr)` (trusted-only, Phase 40).
    RawRead {
        of: TyId,
        addr: Box<Expr>,
        ty: TyId,
    },
    /// Raw memory write `T.raw_write(addr, value)` (trusted-only, Phase 40).
    RawWrite {
        of: TyId,
        addr: Box<Expr>,
        value: Box<Expr>,
        ty: TyId,
    },
    /// Unchecked slice element read `slice.get_unchecked(i)` (trusted-only).
    IndexUnchecked {
        base: Box<Expr>,
        index: Box<Expr>,
        ty: TyId,
    },
    /// `Ptr<T>.from_address(addr)` / `NonNull<T>.from_address(addr)` (trusted).
    PtrFromAddress {
        addr: Box<Expr>,
        ty: TyId,
    },
    /// `<ptr>.address()` -> `i64`.
    PtrAddress {
        value: Box<Expr>,
        ty: TyId,
    },
    /// Phase 47 §20: one whole-value atomic operation on a place — the
    /// compiler-known half of `Atomic<T>`. `place` is the atomic binding itself
    /// (a local; a projected or temporary receiver is a recorded v1 limit) and
    /// `elem` is its `T`. `value` is the stored value for `Store`, or the
    /// operand for `FetchAdd`/`FetchSub`.
    Atomic {
        op: AtomicOp,
        place: Box<Expr>,
        value: Option<Box<Expr>>,
        /// The compare-exchange's *expected* value; `None` for every other operation.
        expected: Option<Box<Expr>>,
        order: AtomicOrder,
        elem: TyId,
        ty: TyId,
    },
    /// Phase 47 §19: a guarded critical section — `shared.read((value) => …)` /
    /// `shared.write((value) => …)` on a recognized `std.sync.Shared<T, Policy>`.
    /// The section is compiler-owned: a library body cannot express it, because
    /// calling a closure under an active access is E1102. So it is a primitive —
    /// `base` is the `Shared` place, `closure` receives the protected value by
    /// the access `write` selects, and `of` is the value type `T`.
    CriticalSection {
        base: Box<Expr>,
        closure: Box<Expr>,
        write: bool,
        /// The policy the receiver's second type argument names. It selects the
        /// runtime lock the backends take around the closure.
        policy: SyncPolicy,
        of: TyId,
        ty: TyId,
    },
    /// `try_cast<T>(value)` — the adopted **exact** conversion slice (Phase 52
    /// 52B, P52-03): `some` exactly when `value` is representable in `T`, and
    /// `none` otherwise, never a truncation. `from` is the operand's type and
    /// `ty` the `T?` result.
    TryCast {
        value: Box<Expr>,
        from: TyId,
        to: TyId,
        ty: TyId,
    },
    /// `wrapping_cast<T>(value)` — the intentional **modular** conversion (Phase 52
    /// 52B, §24): the value modulo `T`'s width, so an integer narrowing discards the
    /// high bits *by design* and a widening interprets the same bit pattern in `T`.
    /// `ty` is the `T` result; the operand keeps its own type.
    WrappingCast {
        value: Box<Expr>,
        ty: TyId,
    },
    /// `saturating_cast<T>(value)` — the intentional **clamping** conversion (Phase
    /// 52 52B, §29): the value pinned into `T`'s range, so an out-of-range source
    /// becomes `T`'s nearest bound instead of failing. `ty` is the `T` result.
    SaturatingCast {
        value: Box<Expr>,
        ty: TyId,
    },
    /// `round_cast<T>(value)` — the intentional **representational-rounding**
    /// conversion (Phase 52 52B, §32): the destination is a floating-point type, so a
    /// narrower target takes its own rounding (ties-to-even, the §32 default) and an
    /// integer source converts under the same rule. `ty` is the `T` result.
    RoundCast {
        value: Box<Expr>,
        ty: TyId,
    },
    /// `<ptr>.raw_read()` (trusted).
    PtrRead {
        value: Box<Expr>,
        elem: TyId,
        ty: TyId,
    },
    /// `<ptr>.raw_write(value)` (trusted).
    PtrWrite {
        value: Box<Expr>,
        stored: Box<Expr>,
        elem: TyId,
        ty: TyId,
    },
    /// `<ptr>.raw_offset(n)` -> same pointer type (trusted).
    PtrOffset {
        value: Box<Expr>,
        index: Box<Expr>,
        elem: TyId,
        ty: TyId,
    },
    /// `pin(value)` — construct the value directly in stable-address storage and
    /// yield a `Pinned<T>` handle (Phase 40).
    Pin {
        value: Box<Expr>,
        of: TyId,
        ty: TyId,
    },
    /// `relocate(value)` — physically relocate a live value (Phase 37). Codegen
    /// selects `memmove` for trivially-relocatable types and the generated
    /// `tn_move_<T>` helper for movable-but-non-trivial types.
    Relocate {
        value: Box<Expr>,
        of: TyId,
        ty: TyId,
    },
    /// `T.raw_copy(dst, src, count)` / `T.raw_move(dst, src, count)` (trusted).
    ///
    /// `elem` is `Some(T)` for the element-aware range helpers
    /// `T.move_range`/`T.relocate_range` (Phase 37 increment 3): codegen selects
    /// bulk `memmove` when `T` is trivially relocatable and a per-element loop
    /// over the generated `tn_move_<T>` otherwise. Raw byte copy/move leaves it
    /// `None` (always bulk).
    MemCopy {
        dst: Box<Expr>,
        src: Box<Expr>,
        count: Box<Expr>,
        moving: bool,
        elem: Option<TyId>,
        ty: TyId,
    },
    /// `T.drop_range(addr, count)` — runs `T`'s drop glue for `count`
    /// elements at `addr` (trusted, Phase 41). Phase 50 I4 (**P50-07-R4**)
    /// makes it real, so a library destructor can destroy its pointee exactly
    /// once before releasing the storage.
    DropRange {
        of: TyId,
        addr: Box<Expr>,
        count: Box<Expr>,
        ty: TyId,
    },
    /// `T.raw_slice_from_parts(addr, len)` -> `[T]` (trusted).
    SliceFromParts {
        ptr: Box<Expr>,
        len: Box<Expr>,
        ty: TyId,
    },
    /// `T.allocate(count)` — typed, zero-initialized column allocation (Phase 41).
    ColumnAlloc {
        of: TyId,
        count: Box<Expr>,
        ty: TyId,
    },
    /// `col.set(i, v)` / `col.set_unchecked(i, v)` — store into a column
    /// (Phase 41). `unchecked` skips the bounds check. `replaces` is the element
    /// type of a surface `s[i] = v` store to a slice, which drops the replaced
    /// element (Phase 16 P16.5.2b); the column and loop-internal stores carry
    /// `None` and drop nothing. `store_back` marks the `for write` loop store-back,
    /// the only store whose value may be a borrowed `read`/`write` binding (Phase 16).
    IndexSet {
        base: Box<Expr>,
        index: Box<Expr>,
        value: Box<Expr>,
        unchecked: bool,
        replaces: Option<TyId>,
        store_back: bool,
        ty: TyId,
    },
    /// `col.push(v)` — append to a column, yielding the (possibly grown) column
    /// (Phase 41).
    ColumnPush {
        base: Box<Expr>,
        value: Box<Expr>,
        ty: TyId,
    },
    /// The built-in `string.clone(read self)` (Phase 03 §5.10): a new buffer with the
    /// same bytes. It allocates, so a freestanding target refuses it (Phase 50 §2.6).
    StringClone {
        value: Box<Expr>,
        ty: TyId,
        /// The AST expression's span (Phase 20 §13 E2005 diagnostics).
        span: span::Span,
    },
    /// Element widening/narrowing conversion (`widen`/`narrow`), on a scalar or
    /// SIMD value.
    Convert {
        value: Box<Expr>,
        ty: TyId,
    },
    /// Saturating integer add/subtract (`saturating_add`/`saturating_sub`) on a
    /// scalar or SIMD value.
    Saturating {
        sub: bool,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        ty: TyId,
    },
    /// Modular integer add/multiply (`wrapping_add`/`wrapping_mul`, Phase 47
    /// §21.1): the result is the operator's value modulo the width, which is what
    /// the language's own integer operators do without a check. Scalar integer
    /// operands only in v1 (the accumulator E4709 admits).
    Wrapping {
        mul: bool,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        ty: TyId,
    },
    /// An array literal `[a, b, c]` with type `Array(elem, N)`.
    Array {
        elems: Vec<Expr>,
        ty: TyId,
        /// The AST expression's span (Phase 20 §13 E2005 diagnostics).
        span: span::Span,
    },
    /// `[value; N]` after `value` is evaluated once (Phase 54 §2.6 item 3). The
    /// counted fill stays one node so a large `N` does not expand to `N`
    /// operands (A15-08).
    ArrayRepeat {
        value: Box<Expr>,
        count: u64,
        ty: TyId,
        /// The AST expression's span (Phase 20 §13 E2005 diagnostics).
        span: span::Span,
    },
    /// A tuple literal `(a, b, c)`.
    Tuple {
        elems: Vec<Expr>,
        ty: TyId,
    },
    /// Tuple element access `t.0`.
    TupleField {
        value: Box<Expr>,
        index: u32,
        ty: TyId,
        /// The source span of the whole `t.N` expression (A28-09).
        span: span::Span,
    },
    /// Wraps a concrete value into an interface value (fat pointer).
    InterfaceCtor {
        value: Box<Expr>,
        iface: DefId,
        ty: TyId,
    },
    MaybeCtor {
        some: bool,
        value: Option<Box<Expr>>,
        ty: TyId,
    },
    ResultCtor {
        is_ok: bool,
        value: Box<Expr>,
        ty: TyId,
    },
    /// User-defined enum construction `Enum.Variant(args)` (G07 core,
    /// Phase 46 rev 2): `variant` is the `Variant` def, `args` the lowered
    /// payload arguments in declaration order.
    EnumCtor {
        variant: DefId,
        args: Vec<Expr>,
        ty: TyId,
    },
    Format {
        parts: Vec<Expr>,
        ty: TyId,
        /// The AST expression's span (Phase 20 §13 E2005 diagnostics).
        span: span::Span,
    },
    HasVariant {
        value: Box<Expr>,
        variant: VariantRef,
        ty: TyId,
    },
    Payload {
        value: Box<Expr>,
        variant: VariantRef,
        index: u32,
        ty: TyId,
        /// Phase 03 rev 20 (§5.4n): a **consuming** extraction, used by `??`'s
        /// by-value `match`. A non-`Copy` payload is moved out
        /// (`Rvalue::MovePayload`) instead of the borrowing read a pattern
        /// binding performs. `false` is the pattern-binding read. Required
        /// extraction uses the same consuming extraction through its own path.
        by_move: bool,
    },
    /// Phase 52 (`unknown`): `T -> unknown` - a heap box
    /// `{ info: *const TypeInfo, payload: *mut u8 }` holding one bitwise copy
    /// of a `Copy`, self-contained value (`Expr::UnknownBox`'s `ty` is
    /// `unknown`; the box's payload type is the value's own type).
    UnknownBox {
        value: Box<Expr>,
        ty: TyId,
        /// The AST expression's span (Phase 20 §13 E2004 diagnostics).
        span: span::Span,
    },
    /// Phase 52 (`unknown`): the narrowed read `unknown -> T` inside an
    /// `if (v is T)` true branch (the checker's refinement types `v` as `T`
    /// while the local still holds the box). Reads the box's payload.
    UnknownPayload {
        value: Box<Expr>,
        ty: TyId,
    },
    Len {
        value: Box<Expr>,
        ty: TyId,
    },
    ReadElement {
        value: Box<Expr>,
        index: Box<Expr>,
        ty: TyId,
    },
    Range {
        start: Option<Box<Expr>>,
        end: Option<Box<Expr>>,
        inclusive: bool,
        ty: TyId,
    },
    Is {
        value: Box<Expr>,
        target: TyId,
        /// `value is Enum.Variant` (A03-20): the variant whose tag is tested; the
        /// `target` is then the scrutinee's own enum type.
        variant: Option<DefId>,
        ty: TyId,
    },
    TryElse {
        value: Box<Expr>,
        residual: ElseResidual,
        ty: TyId,
    },
    Closure {
        id: u32,
        captures: Vec<CaptureUse>,
        ty: TyId,
        /// The closure literal's span (Phase 20 §13 E2004 diagnostics).
        span: span::Span,
    },
    /// Reads capture `index` from the closure environment. `by_ref` means the
    /// env field is a pointer to the enclosing frame local (Phase 17).
    EnvLoad {
        index: u32,
        by_ref: bool,
        ty: TyId,
    },
    /// Phase 47 increment I: a pooled `parallel for` over an indexable range. The
    /// outlined body (`id`, with `captures` at this use site, exactly as `Closure`
    /// carries them) runs over `count` indices on the runtime's worker pool, `grainsize`
    /// iterations per chunk (0 means one). The node is compiler-owned because neither
    /// call form can name the runtime symbol (`tn_parallel_for` is not a language
    /// declaration); `ty` is the unit result.
    ParallelFor {
        count: Box<Expr>,
        grainsize: u32,
        id: u32,
        captures: Vec<CaptureUse>,
        ty: TyId,
    },
    /// Phase 47 increment I: the pool slot the running outlined body executes
    /// under, as the runtime` pool reports it (`tn_parallel_current_worker`).
    /// Compiler-owned for the reason `ParallelFor` is: the symbol is not a
    /// declaration the language can name.
    ParallelSlot {
        ty: TyId,
    },
    /// Phase 47 increment I: the participating slot count a pooled call over
    /// `count` with `grainsize` will use (`tn_parallel_workers`), asked before
    /// the call so the per-slot views can size their storage.
    ParallelWorkers {
        count: Box<Expr>,
        grainsize: u32,
        ty: TyId,
    },
    /// Writes capture `index` in the closure environment.
    EnvStore {
        index: u32,
        by_ref: bool,
        value: Box<Expr>,
        ty: TyId,
    },
    /// Suspension or synchronous driving boundary.
    Await {
        value: Box<Expr>,
        ty: TyId,
    },
    Move {
        value: Box<Expr>,
        ty: TyId,
    },
    Assign {
        target: Box<Expr>,
        value: Box<Expr>,
        ty: TyId,
    },
    Block {
        stmts: Vec<Stmt>,
        tail: Option<Box<Expr>>,
        ty: TyId,
    },
    /// Phase 47 §35.2: the recognized cancellation checkpoint
    /// (`cancellation.check()`), as an expression. Its runtime work is nothing on v1 —
    /// no cancellation requester exists yet — and what it carries is the effect: a body
    /// containing one is `CancellationObservable`, which is what makes its region node
    /// order against its siblings.
    CancelCheck {
        ty: TyId,
        /// Phase 47 rev 67 (H3a): the checkpoint sits directly in the body of a pooled
        /// `parallel for`, so a cancelled iteration leaves through the body's own exit.
        exit: bool,
    },
    Error(TyId),
}

#[derive(Clone)]
pub enum Stmt {
    Let {
        local: HirLocalId,
        init: Option<Expr>,
    },
    Assign {
        target: Expr,
        value: Expr,
    },
    Expr(Expr),
    If {
        cond: Expr,
        then: Vec<Stmt>,
        els: Vec<Stmt>,
    },
    Loop {
        body: Vec<Stmt>,
        kind: LoopKind,
    },
    /// A statement list with its own scope (phase 55 rev 8).
    ///
    /// An unrolled expansion of a structural loop body is one: the body's locals
    /// end - and drop - at the end of their own expansion, as they would on one
    /// iteration of a real loop, instead of at the end of the enclosing function.
    /// Lowering it in the same list as its sibling expansions declared one MIR
    /// local per expansion and dropped it at the function's end (measured: two
    /// `Handle` values printed after the body, in reverse order).
    Block(Vec<Stmt>),
    /// Region (arena) scope. `locals` are the locals defined inside it.
    Region {
        body: Vec<Stmt>,
        locals: Vec<HirLocalId>,
    },
    /// A `parallel` region (Phase 47 §5/§6). `body` is the region's statement
    /// list — its DAG nodes in source order — and `locals` are the locals it
    /// defines. The region's closing brace is the implicit join; v1 lowers it
    /// to the legal sequential schedule, and the DAG/conflict edges are the
    /// next increment's analysis structure over the same nodes.
    Parallel {
        body: Vec<Stmt>,
        locals: Vec<HirLocalId>,
        /// True for the `parallel for` form: its single node is the loop, and
        /// the cross-iteration conflict check keys off this.
        iteration: bool,
        /// §5's executor request, resolved by the checker.
        request: ast::RegionRequest,
        /// Phase 47 increment I: true when the region is the `parallel for` form, whose one
        /// node is the loop (D.1) - the lowering expands it either way (a pooled dispatch
        /// with its storage and join fold, or the serial loop), and canonical node identity
        /// (C.2a) emits *one* node for the region rather than one per produced statement.
        one_node: bool,
    },
    /// Phase 47 §24: `join;` — the region's lexical phase boundary. It is not a
    /// node of the region's DAG; it is what orders the nodes on either side of it.
    Join,
    /// Phase47 rev81: a structured async lifetime; admitted children join at scope exit.
    Concurrent {
        body: Vec<Stmt>,
    },
    /// Phase 47 §4.1: the surface `spawn`, resolved to its enclosing scope's kind.
    /// `body` is the spawned work: one call for the item form, a block for the block
    /// form. Async work is enqueued and cannot outlive its region.
    Spawn {
        body: Vec<Stmt>,
        kind: ast::SpawnKind,
    },
    /// Compile-time iteration over a variadic type pack parameter. Expanded at
    /// monomorphization once the pack's concrete elements are known.
    ForTypePack {
        /// The pack's (generic-parameter) type, substituted per instance.
        pack_param: TyId,
        /// The loop variable's generic-parameter def.
        var_def: DefId,
        body: Vec<Stmt>,
        /// The `for type` statement's span (Phase 35 §7 **E3504**: a domain that
        /// is not a pack at monomorphization).
        span: span::Span,
    },
    /// Structural iteration over a type parameter's fields (`T.Fields`), expanded
    /// at monomorphization (Phase 42).
    ForTypeFields {
        /// The iterated (possibly generic-parameter) type.
        of: TyId,
        var_def: DefId,
        body: Vec<Stmt>,
    },
    /// One instantiation's expansion of a structural loop body (phase 55 rev 9).
    ///
    /// A `for field` over a type parameter is expanded once per instantiation of
    /// the enclosing function. HIR lowers every instantiation - it has the types
    /// the checker recorded per (instance, field) - and tags each expansion with
    /// its position in `CheckResult::instances`; MIR, which lowers this one body
    /// once per instantiation, keeps the block whose tag matches and skips the
    /// rest, so no body carries another instantiation's code.
    InstanceExpansion {
        /// Position in `CheckResult::instances`.
        instance: u32,
        /// The loop's span, for an internal diagnostic.
        span: span::Span,
        body: Vec<Stmt>,
    },
    /// Structural iteration over the interfaces a type implements
    /// (`T.Interfaces`), expanded at monomorphization (Phase 35).
    ForTypeInterfaces {
        /// The iterated (possibly generic-parameter) type.
        of: TyId,
        var_def: DefId,
        body: Vec<Stmt>,
    },
    /// Structural iteration over a type's generic arguments
    /// (`T.GenericArguments`), expanded at monomorphization (Phase 35).
    ForTypeGenericArgs {
        /// The iterated (possibly generic-parameter) type.
        of: TyId,
        var_def: DefId,
        body: Vec<Stmt>,
    },
    /// Structural iteration over a tuple's element types (`T.Elements`),
    /// expanded at monomorphization (Phase 35).
    ForTypeElements {
        /// The iterated (possibly generic-parameter) type.
        of: TyId,
        var_def: DefId,
        body: Vec<Stmt>,
    },
    Break,
    Continue,
    Return(Option<Expr>),
    /// `when` — structural compile-time selection, decided at monomorphization
    /// once generic arguments are concrete (Phase 42, Layer A).
    When {
        arms: Vec<(HirPredicate, Vec<Stmt>)>,
        else_block: Vec<Stmt>,
    },
}

/// An operand of a structural predicate: a generic parameter or a concrete type.
#[derive(Clone, Copy, Debug)]
pub enum PredOperand {
    Param(DefId),
    Ty(TyId),
}

/// A predicate formula with declared predicate applications inlined and all
/// generic operands resolved to `DefId`s / `TyId`s (Phase 42, Layer A).
#[derive(Clone, Debug)]
pub enum HirPredicate {
    Property {
        of: PredOperand,
        name: String,
        span: Span,
    },
    Literal(bool),
    Not(Box<HirPredicate>),
    And(Box<HirPredicate>, Box<HirPredicate>),
    Or(Box<HirPredicate>, Box<HirPredicate>),
    /// A const comparison over a compiler-known value (`T.Size <= 16`).
    Compare {
        of: PredOperand,
        prop: String,
        op: BinOp,
        value: i64,
    },
    /// Interface satisfaction (`T.Implements(I)`).
    Satisfies {
        of: PredOperand,
        iface: PredOperand,
    },
    /// A const comparison of a const parameter or literal (`N > 0`, `N == 3`),
    /// evaluated at monomorphization — the `when` selection of Phase 54 §2.10.
    ConstCompare {
        left: ConstOperand,
        op: BinOp,
        right: ConstOperand,
    },
    /// Type identity between two types (`A == B`, `A != B`; Phase 42 rev 26).
    TypeIdentity {
        left: PredOperand,
        right: PredOperand,
        negate: bool,
    },
}

/// A const operand of a lowered const comparison (Phase 54 §2.4/§2.10).
#[derive(Clone, Copy, Debug)]
pub enum ConstOperand {
    /// A const parameter, by its declaration `DefId`.
    Param(DefId),
    /// An integer literal (a `const` declaration folds to its value).
    Literal(i64),
    /// `E.index` of a `for type` variable whose loop is expanded at monomorphization
    /// (Phase 35 rev 12); the MIR lowering knows the current element position.
    LoopIndex(DefId),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LoopKind {
    While,
    Loop,
}
