//! The selected-declaration input IR for Phase 49D.
//!
//! The caller supplies the **explicitly selected** set of TypedNative
//! declarations to expose in a C header (spec §8.2). Selection is
//! implementation-defined but deterministic: the request preserves declaration
//! order, and the generator never invents or reorders declarations beyond a
//! stable forward-declaration pass.
//!
//! Types are spelled with a **closed** allow-list ([`TnType`]) that mirrors the
//! 49A direct-value surface. Anything outside it has no variant and therefore
//! cannot be handed to the generator; anything inside is still validated by the
//! real Phase 49A validator (`ty::abi`) before a byte is emitted, so an
//! ineligible declaration is rejected rather than approximated (spec §8.4).

use span::{BytePos, SourceId, Span};
use ty::abi::TargetProfile;
// The Phase 49A calling-convention identity (spec §2.6); referenced directly so
// there is no parallel function-pointer ABI type.
use ty::kind::FunctionAbi;

/// A target-correct C integer alias (spec §3.8, Table 3.8; Design §30).
///
/// These are the only target-dependent C spellings: `c_long`/`c_ulong` are
/// **LLP64 vs LP64** and therefore resolve and spell differently per profile.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum CInt {
    Char,
    SChar,
    UChar,
    Short,
    UShort,
    Int,
    UInt,
    Long,
    ULong,
    LongLong,
    ULongLong,
    SizeT,
    PtrdiffT,
}

impl CInt {
    /// The `c_*` alias this spelling exposes (Phase 49 §6.6).
    pub fn alias(self) -> &'static str {
        match self {
            CInt::Char => "c_char",
            CInt::SChar => "c_schar",
            CInt::UChar => "c_uchar",
            CInt::Short => "c_short",
            CInt::UShort => "c_ushort",
            CInt::Int => "c_int",
            CInt::UInt => "c_uint",
            CInt::Long => "c_long",
            CInt::ULong => "c_ulong",
            CInt::LongLong => "c_longlong",
            CInt::ULongLong => "c_ulonglong",
            CInt::SizeT => "c_size_t",
            CInt::PtrdiffT => "c_ptrdiff_t",
        }
    }

    /// Resolves the alias to its concrete TypedNative type for `target`
    /// (spec §3.8, Table 3.8). This is the width the 49A validator sees.
    pub fn resolve(self, target: TargetProfile) -> TnType {
        match self {
            CInt::Char | CInt::SChar => TnType::I8,
            CInt::UChar => TnType::U8,
            CInt::Short => TnType::I16,
            CInt::UShort => TnType::U16,
            CInt::Int => TnType::I32,
            CInt::UInt => TnType::U32,
            // LLP64 (MSVC) `long` is 32-bit; LP64 (GNU) `long` is 64-bit.
            CInt::Long => match target {
                TargetProfile::WindowsMsvc | TargetProfile::WindowsGnu => TnType::I32,
                TargetProfile::LinuxGnu | TargetProfile::LinuxMusl => TnType::I64,
            },
            CInt::ULong => match target {
                TargetProfile::WindowsMsvc | TargetProfile::WindowsGnu => TnType::U32,
                TargetProfile::LinuxGnu | TargetProfile::LinuxMusl => TnType::U64,
            },
            CInt::LongLong => TnType::I64,
            CInt::ULongLong => TnType::U64,
            CInt::SizeT => TnType::Usize,
            CInt::PtrdiffT => TnType::Isize,
        }
    }
}

/// An `extern(ABI) function(…) -> T` function-pointer type (spec §2.6, §3.4
/// `FnPtr` cells). Its signature positions are validated recursively by the
/// real 49A `direct_compatible`; `abi` is the existing
/// [`ty::kind::FunctionAbi`] identity, so an `extern(C)` pointer is accepted
/// while `Native`/`Internal` are rejected (**E4905**) by the validator rather
/// than being approximated.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FnPtrSig {
    pub abi: FunctionAbi,
    pub params: Vec<TnType>,
    pub ret: TnType,
}

impl FnPtrSig {
    /// An `extern(C)` function-pointer signature.
    pub fn c(params: Vec<TnType>, ret: TnType) -> FnPtrSig {
        FnPtrSig {
            abi: FunctionAbi::C,
            params,
            ret,
        }
    }

    /// A signature with an explicit calling-convention ABI.
    pub fn new(abi: FunctionAbi, params: Vec<TnType>, ret: TnType) -> FnPtrSig {
        FnPtrSig { abi, params, ret }
    }
}

/// A fieldless enum with an explicit integer `@repr(iN/uN)` (Phase 49 §3.2,
/// §6.3). `variants` is the number of declared enumerators; it is the only
/// input to the real 49A inbound-totality predicate (`enum_total_over_repr`,
/// **E4911**), which depends on the variant count and the backing width.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EnumType {
    /// The source declaration name (diagnostic aid).
    pub name: String,
    /// The backing integer: `i8`–`i64` or `u8`–`u64` (or a `c_*` alias).
    pub repr: TnType,
    /// The number of declared (fieldless) variants.
    pub variants: usize,
}

impl EnumType {
    pub fn new(name: impl Into<String>, repr: TnType, variants: usize) -> EnumType {
        EnumType {
            name: name.into(),
            repr,
            variants,
        }
    }
}

/// A TypedNative type in the 49A direct-value surface plus field-only fixed
/// arrays (spec §3.4, Table 3.4a). The enum is an explicit allow-list.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum TnType {
    /// `void` / unit.
    Unit,
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    Isize,
    Usize,
    F32,
    F64,
    /// Direct `bool` (position-ineligible; rejected by 49A, kept so tests and
    /// callers can represent the rejected shape).
    Bool,
    /// Direct `char` (position-ineligible; rejected by 49A).
    Char,
    /// `String` (no C ABI representation; rejected by 49A).
    Str,
    /// A target-correct C integer alias.
    CInt(CInt),
    Ptr(Box<TnType>),
    NonNull(Box<TnType>),
    Slice(Box<TnType>),
    /// The owned `[T]` (Phase 54 rev 17, 54-B1): drop-owning and not
    /// C-spellable (E4905/E4907), like the library `String`.
    OwnedSlice(Box<TnType>),
    /// A fixed `Array<T, N>` (field-only; rejected by 49A in call positions).
    Array(Box<TnType>, u64),
    /// A selected `@repr(C)` or `@opaque` record by name.
    Named(String),
    /// An `extern(ABI) function(…) -> T` function-pointer type (spec §2.6).
    FnPtr(Box<FnPtrSig>),
    /// A fieldless enum with an explicit integer `@repr` (spec §3.2, §6.3).
    Enum(Box<EnumType>),
}

impl TnType {
    /// An `extern(C)` function-pointer type.
    pub fn fn_ptr(params: Vec<TnType>, ret: TnType) -> TnType {
        TnType::FnPtr(Box::new(FnPtrSig::c(params, ret)))
    }

    /// A fieldless `@repr`-backed enum type.
    pub fn enum_type(name: impl Into<String>, repr: TnType, variants: usize) -> TnType {
        TnType::Enum(Box::new(EnumType::new(name, repr, variants)))
    }

    /// `Ptr<T>` convenience constructor.
    pub fn ptr(inner: TnType) -> TnType {
        TnType::Ptr(Box::new(inner))
    }

    /// `Slice<T>` convenience constructor.
    pub fn slice(inner: TnType) -> TnType {
        TnType::Slice(Box::new(inner))
    }

    /// `[T]` convenience constructor (the owning dynamic array).
    pub fn owned_slice(inner: TnType) -> TnType {
        TnType::OwnedSlice(Box::new(inner))
    }

    /// `Array<T, N>` convenience constructor.
    pub fn array(inner: TnType, len: u64) -> TnType {
        TnType::Array(Box::new(inner), len)
    }
}

/// A declaration attribute relevant to the 49A FFI surface (spec §2.3–2.5).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Attribute {
    /// `@repr(C)`.
    ReprC,
    /// `@opaque`.
    Opaque,
    /// `@symbol("…")`; the empty string is representable so the 49A **E4902**
    /// arity/emptiness rule can be exercised.
    Symbol(String),
}

impl Attribute {
    pub fn repr_c() -> Attribute {
        Attribute::ReprC
    }

    pub fn opaque() -> Attribute {
        Attribute::Opaque
    }

    pub fn symbol(name: impl Into<String>) -> Attribute {
        Attribute::Symbol(name.into())
    }
}

/// A function parameter.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ParamDecl {
    pub name: String,
    pub ty: TnType,
    pub span: Span,
}

impl ParamDecl {
    pub fn new(name: impl Into<String>, ty: TnType) -> ParamDecl {
        ParamDecl {
            name: name.into(),
            ty,
            span: dummy_span(),
        }
    }
}

/// A record field.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FieldDecl {
    pub name: String,
    pub ty: TnType,
    pub span: Span,
}

impl FieldDecl {
    pub fn new(name: impl Into<String>, ty: TnType) -> FieldDecl {
        FieldDecl {
            name: name.into(),
            ty,
            span: dummy_span(),
        }
    }
}

/// Linkage kind of a function declaration (spec §2.2, §2.8).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Linkage {
    /// A bodyless `extern(C)` import: always linker-visible (`ExternalImport`).
    ExternalImport,
    /// A bodyful definition explicitly selected for export (`ExternalExport`).
    /// The exact source spelling of the export control is the open P49-10a
    /// detail; the library API is that boundary.
    ExternalExport,
    /// A bodyful definition that is `Internal` by default and therefore not
    /// emitted as a declaration (spec §8.2, Plan P49-10a).
    Internal,
}

impl Linkage {
    /// True when the declaration is linker-visible under spec §2.8 and may be
    /// emitted into the header.
    pub fn is_linker_visible(self) -> bool {
        matches!(self, Linkage::ExternalImport | Linkage::ExternalExport)
    }
}

/// A selected record declaration (`@repr(C)`, optionally `@opaque`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RecordDecl {
    pub name: String,
    pub attributes: Vec<Attribute>,
    pub fields: Vec<FieldDecl>,
    pub span: Span,
}

impl RecordDecl {
    /// A complete `@repr(C)` record with the given fields.
    pub fn repr_c(name: impl Into<String>, fields: Vec<FieldDecl>) -> RecordDecl {
        RecordDecl {
            name: name.into(),
            attributes: vec![Attribute::ReprC],
            fields,
            span: dummy_span(),
        }
    }

    /// A fieldless `@opaque @repr(C)` record.
    pub fn opaque(name: impl Into<String>) -> RecordDecl {
        RecordDecl {
            name: name.into(),
            attributes: vec![Attribute::Opaque, Attribute::ReprC],
            fields: Vec::new(),
            span: dummy_span(),
        }
    }
}

/// A selected `extern(ABI)` function declaration.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FunctionDecl {
    pub name: String,
    pub attributes: Vec<Attribute>,
    pub params: Vec<ParamDecl>,
    pub ret: TnType,
    /// The declared binary ABI (`extern(C)` or `extern(native)`; spec §2.1).
    /// The 49A validator branches on it, so an `extern(native)` declaration is
    /// checked against the narrow native set (**E4912**) rather than the C
    /// table; defaulting every declaration to `C` would validate a native
    /// boundary against the wrong rules.
    pub abi: FunctionAbi,
    /// `true` for a bodyful definition (params are inbound); `false` for a
    /// bodyless import (params are outbound) — spec §2.2/§4.
    pub has_body: bool,
    pub linkage: Linkage,
    /// Number of generic parameters; a nonzero value is **E4901** (spec §2.9).
    pub generics: usize,
    pub span: Span,
}

impl FunctionDecl {
    /// A bodyless `extern(C)` import with the given signature.
    pub fn import(name: impl Into<String>, params: Vec<ParamDecl>, ret: TnType) -> FunctionDecl {
        FunctionDecl {
            name: name.into(),
            attributes: Vec::new(),
            params,
            ret,
            abi: FunctionAbi::C,
            has_body: false,
            linkage: Linkage::ExternalImport,
            generics: 0,
            span: dummy_span(),
        }
    }

    /// A bodyful `extern(C)` definition explicitly selected for export.
    pub fn export(name: impl Into<String>, params: Vec<ParamDecl>, ret: TnType) -> FunctionDecl {
        FunctionDecl {
            name: name.into(),
            attributes: Vec::new(),
            params,
            ret,
            abi: FunctionAbi::C,
            has_body: true,
            linkage: Linkage::ExternalExport,
            generics: 0,
            span: dummy_span(),
        }
    }

    /// Overrides the declared ABI (builder convenience for an
    /// `extern(native)` declaration).
    pub fn with_abi(mut self, abi: FunctionAbi) -> FunctionDecl {
        self.abi = abi;
        self
    }
}

/// One selected declaration.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Declaration {
    Record(RecordDecl),
    Function(FunctionDecl),
}

impl Declaration {
    /// The declaration's source name.
    pub fn name(&self) -> &str {
        match self {
            Declaration::Record(r) => &r.name,
            Declaration::Function(f) => &f.name,
        }
    }
}

/// The selected declaration set and its target profile.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct HeaderRequest {
    pub target: TargetProfile,
    pub declarations: Vec<Declaration>,
}

impl HeaderRequest {
    pub fn new(target: TargetProfile) -> HeaderRequest {
        HeaderRequest {
            target,
            declarations: Vec::new(),
        }
    }

    /// Appends one declaration (builder convenience).
    pub fn with(mut self, decl: Declaration) -> HeaderRequest {
        self.declarations.push(decl);
        self
    }

    /// Appends a record declaration (builder convenience).
    pub fn record(mut self, record: RecordDecl) -> HeaderRequest {
        self.declarations.push(Declaration::Record(record));
        self
    }

    /// Appends a function declaration (builder convenience).
    pub fn function(mut self, function: FunctionDecl) -> HeaderRequest {
        self.declarations.push(Declaration::Function(function));
        self
    }
}

/// A zero-length span for programmatically constructed declarations.
pub fn dummy_span() -> Span {
    Span::new(SourceId(0), BytePos(0), BytePos(0))
}
