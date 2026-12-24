use ast::Access;
use resolve::DefId;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct TyId(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum IntTy {
    I8,
    I16,
    I32,
    I64,
    /// `isize`: the target's pointer-sized signed integer (A54-10). Its layout,
    /// and therefore its range, come from the active compilation target
    /// (`TyCtx::pointer_bits`), never from the host.
    Isize,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum UintTy {
    U8,
    U16,
    U32,
    U64,
    /// `usize`: the target's pointer-sized unsigned integer (A54-10). A
    /// distinct kind - not `U64` - so `size_align` can answer for the target and
    /// an out-of-range constant is refused instead of truncated.
    Usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FloatTy {
    F32,
    F64,
}

/// The calling-convention ABI that participates in function-type identity
/// (Phase 49 §2.6). `Internal` is the closure type `function(...)` (a 16-byte
/// `{fn, env}` fat pointer); `C`/`Native` are the 8-byte `extern(ABI)`
/// function-pointer types, distinct from the closure type.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FunctionAbi {
    Internal,
    C,
    Native,
    /// Phase 53 section 2.19: the Public calling convention.
    Public,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct FnSig {
    pub params: Vec<TyId>,
    pub ret: TyId,
    /// Phase 47 increment F.2: each parameter access qualifier, positionally (a
    /// parameter written without one is `read`). A function *value* has no
    /// declaration to consult, so the access that decides how an argument is passed
    /// must be part of the type — which is also why it participates in
    /// function-type identity.
    pub param_access: Vec<Access>,
    /// Generic parameter defs, in declaration order (empty if not generic).
    pub generics: Vec<DefId>,
    /// The function's calling-convention ABI (Phase 49 §2.6). Ordinary
    /// functions and closures are `Internal`; `extern(ABI)` function pointers
    /// carry `C`/`Native` and are a distinct type.
    pub abi: FunctionAbi,
}

/// Phase 54 (§2.3 item 5): a generic application's arguments. `consts` is
/// always empty until the const channel lands; it exists so a const argument
/// is part of type identity rather than a side table.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct GenericArgs {
    pub types: Vec<TyId>,
    pub consts: crate::const_generic::ConstSubsts,
}

impl GenericArgs {
    /// Shared C/LLVM interface-table identity. Keep the original type-only
    /// spelling and delimit constants so e.g. <T, 12> cannot alias <T, 1, 2>.
    pub fn interface_key(&self, cx: &crate::TyCtx) -> String {
        let mut parts: Vec<_> = self
            .types
            .iter()
            .map(|t| cx.resolve(*t).0.to_string())
            .collect();
        parts.extend(self.consts.iter().map(|n| format!("n{n}")));
        parts.join("_")
    }

    /// A type-only argument list (the shape every site passes today).
    pub fn types_only(types: Vec<TyId>) -> Self {
        GenericArgs {
            types,
            consts: crate::const_generic::ConstSubsts::default(),
        }
    }
    /// The type arguments.
    pub fn types(&self) -> &[TyId] {
        &self.types
    }
}

impl From<Vec<TyId>> for GenericArgs {
    fn from(types: Vec<TyId>) -> Self {
        GenericArgs::types_only(types)
    }
}

/// A resolved `extern(ABI) let` **foreign global** (Phase 49 §2.7).
///
/// The storage is foreign-owned: TypedNative emits an external declaration under
/// [`symbol`](Self::symbol) instead of allocating internal program storage, does
/// not initialize or drop it, and accesses it as a distinct
/// `ForeignStorageId = AbiKind + ExternalSymbol + TargetAbi`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ExternGlobal {
    /// `extern(C)` or `extern(native)`.
    pub abi: ast::ExternAbi,
    /// The linker-visible symbol: `@symbol("…")` override or the source name.
    pub symbol: String,
    /// The global's value type (the direct C value set of §3 applies).
    pub ty: TyId,
}

/// A resolved `extern(ABI)` function declaration (Phase 49 §2).
///
/// Codegen reads this to emit an external symbol declaration and to route calls
/// through the linker symbol rather than the internal `tn_f<def>` name. It is
/// also the carrier for the ABI classification consumed by 49D in later
/// increments.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ExternFn {
    /// `extern(C)` or `extern(native)`.
    pub abi: ast::ExternAbi,
    /// The linker-visible symbol: `@symbol("…")` override or the source name.
    pub symbol: String,
    /// `true` for a bodyless import (`LinkageKind::ExternalImport`); `false`
    /// for a bodyful definition (`LinkageKind::Internal` by default).
    pub is_import: bool,
    /// Resolved parameter types, in order.
    pub params: Vec<TyId>,
    /// Resolved return type (`unit` for `void`).
    pub ret: TyId,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum TyKind {
    /// First-class logical output access, only stored as canonical Task type argument.
    QualifiedOutput(TyId, Access),
    /// Generic await-result projection, normalized after substitution.
    Awaited(TyId),
    Bool,
    Int(IntTy),
    Uint(UintTy),
    Float(FloatTy),
    Char,
    Str,
    Unit,
    Never,
    Struct(DefId, GenericArgs),
    /// A `class` type: identity/reference semantics (runtime gated).
    Class(DefId, GenericArgs),
    /// An interface used as a value type (a fat pointer `{data, itable}`), with
    /// the interface's type arguments when they are named (`Iterator<i32>`) or
    /// carried by a receiver pattern (Phase 50 I4 / P50-I4-R2).
    Interface(DefId, GenericArgs),
    /// A `distinct` strong type: ABI-equal to its base, type-distinct.
    Distinct(DefId),
    /// Raw pointer `Ptr<T>` (Phase 40); ABI = machine pointer.
    Ptr(TyId),
    /// Non-null raw pointer `NonNull<T>` (Phase 40); ABI = machine pointer.
    NonNull(TyId),
    /// A pinned value: stable-address storage holding a `T` (Phase 40). ABI = a
    /// machine pointer to the storage; `Pinned<T>` is not immutability.
    Pinned(TyId),
    /// A raw pointer carrying an alignment invariant `AlignedPtr<T, N>`
    /// (Phase 54 §2.11; closes the Phase 40 deferral). ABI = a machine pointer
    /// exactly like `Ptr<T>`; `N` is the byte alignment carried in the type
    /// identity.
    AlignedPtr(TyId, i64),
    /// A compile-time set of types: `TypeSet<A, B, …>` (Phase 41). ABI is a
    /// heap slice of the element `TypeId`s (`{ ptr, len }`); membership and set
    /// operations are resolved at compile time from the carried pack.
    TypeSet(Vec<TyId>),
    /// A typed column of `T` (`RawColumn<T>`, Phase 41). ABI is a heap slice
    /// (`{ T* ptr, int64_t len }`); capacity equals length in this increment.
    RawColumn(TyId),
    Enum(DefId, GenericArgs),
    Tuple(Vec<TyId>),
    /// A tuple type with an explicit pack expansion (`(A, Ts...)`); the pack
    /// element is spliced during substitution and never reaches codegen.
    PackTuple {
        fixed: Vec<TyId>,
        pack: Option<TyId>,
    },
    /// An access-qualified type-pack element (`read T` etc.). Access codes:
    /// 0 = none, 1 = read, 2 = write, 3 = move. Compile-time only.
    PackElement(TyId, u8),
    /// A fixed array `[T; N]` / `Array<T, N>` (Phase 54 §2.1). The length is a
    /// const term: a concrete value, or a symbolic const parameter inside a
    /// generic declaration (`[T; N]`) until monomorphization substitutes it.
    Array(TyId, crate::const_generic::ConstTerm),
    /// The view `Slice<T>`: a non-owning handle onto elements it does not own. It has no drop
    /// obligation whatever `T` is; it is **move-only** in the Phase 54 rev 17 (54-B1) slice, and
    /// becoming `Copyable` waits for the E5410 alias model (G12-G14).
    Slice(TyId),
    /// The owned array `[T]` (an array literal's type): a dynamic array that owns its block; its drop
    /// runs the initialized elements in reverse order and then releases the block. It is not
    /// `Copyable` and converts implicitly to `Slice(T)` at the Phase 03 §5.9a sites. Distinct from
    /// the view since Phase 54 rev 17 (54-B1).
    OwnedSlice(TyId),
    /// A mathematical vector: element type and lane count (design §2.1).
    Vector(TyId, i64),
    /// A mathematical matrix: element type, rows, columns (design §2.2).
    Matrix(TyId, i64, i64),
    /// Explicit SIMD: `N` independent lanes of `element` (design §2.3).
    Simd(TyId, i64),
    /// A SIMD comparison mask of `N` lanes (design §30).
    Mask(i64),
    Func(FnSig),
    Optional(TyId),
    Result(TyId, TyId),
    Range(TyId, bool),
    /// Phase 50 §3.3: the open-start iterable form `start..`, which carries only
    /// a start; its iteration runs to the element type's domain maximum.
    RangeFrom(TyId),
    /// Phase 50 §3.3: the `..end` (`false`) / `..=end` (`true`) **bound
    /// descriptor**. It is used for index/slice bounds and is **not iterable on
    /// its own** (**E2401**), never an implicit start.
    RangeTo(TyId, bool),
    /// Phase 50 §3.3: the `..` **bound descriptor**, which carries no endpoint
    /// (its operand is unconstrained). Also not iterable on its own.
    RangeFull,
    Unknown,
    Param(DefId),
    Infer(u32),
    Error,
}

/// Resolves a swizzle/component field name (`x`,`xy`,`wzyx`, …) to lane indices.
/// Returns `None` if the name is not a valid swizzle or a lane is out of range.
pub fn vec_swizzle_lanes(name: &str, lanes: i64) -> Option<Vec<u32>> {
    let component = |c: char| match c {
        'x' | 'r' => Some(0u32),
        'y' | 'g' => Some(1),
        'z' | 'b' => Some(2),
        'w' | 'a' => Some(3),
        _ => None,
    };
    let chars: Vec<char> = name.chars().collect();
    if chars.is_empty() || chars.len() > 4 {
        return None;
    }
    let mut out = Vec::with_capacity(chars.len());
    for c in chars {
        let idx = component(c)?;
        if (idx as i64) >= lanes {
            return None;
        }
        out.push(idx);
    }
    Some(out)
}

/// Access code for a pack element qualifier.
pub fn access_code(access: Access) -> u8 {
    match access {
        Access::Read => 1,
        Access::Write => 2,
        Access::Move => 3,
    }
}
