//! `ForeignDecl IR` (Phase 49 §6.1, Design §46) and the v1 target profiles.
//!
//! The C frontend normalizes a C translation unit into this IR; translation
//! (49B) and, later, integrated import (49C) share it. The IR is deliberately
//! name-based: C forward references and the tag/typedef namespaces are resolved
//! during analysis, not while parsing.

use std::collections::BTreeMap;

/// The supported v1 `TargetAbi` profiles (Phase 49 §3.8). Any other target
/// is **E4909**.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TargetProfile {
    /// `x86_64-pc-windows-msvc` (LLP64: `long` is 32-bit).
    WindowsMsvc,
    /// Windows GNU has LLP64 widths and a distinct ABI identity.
    WindowsGnu,
    /// `x86_64-unknown-linux-gnu` (LP64: `long` is 64-bit).
    LinuxGnu,
    LinuxMusl,
}

impl TargetProfile {
    /// Supported triple spellings, in spec order.
    pub const SUPPORTED: [&'static str; 4] = [
        "x86_64-pc-windows-msvc",
        "x86_64-w64-windows-gnu",
        "x86_64-unknown-linux-gnu",
        "x86_64-unknown-linux-musl",
    ];

    /// Parses a `--target` spelling; `None` means unsupported (**E4909**).
    pub fn parse(name: &str) -> Option<TargetProfile> {
        match name {
            "x86_64-w64-windows-gnu" | "x86_64-pc-windows-gnu" | "x86_64-unknown-windows-gnu" => {
                Some(TargetProfile::WindowsGnu)
            }
            "x86_64-pc-windows-msvc" => Some(TargetProfile::WindowsMsvc),
            "x86_64-unknown-linux-gnu" => Some(TargetProfile::LinuxGnu),
            "x86_64-unknown-linux-musl" | "x86_64-pc-linux-musl" => Some(TargetProfile::LinuxMusl),
            _ => None,
        }
    }

    pub fn triple(self) -> &'static str {
        match self {
            TargetProfile::WindowsGnu => "x86_64-w64-windows-gnu",
            TargetProfile::WindowsMsvc => "x86_64-pc-windows-msvc",
            TargetProfile::LinuxGnu => "x86_64-unknown-linux-gnu",
            TargetProfile::LinuxMusl => "x86_64-unknown-linux-musl",
        }
    }

    /// Width of C `long`/`unsigned long` in bytes (Table 3.8).
    pub fn long_bytes(self) -> u8 {
        match self {
            TargetProfile::WindowsMsvc | TargetProfile::WindowsGnu => 4,
            TargetProfile::LinuxGnu | TargetProfile::LinuxMusl => 8,
        }
    }

    /// GNU and musl profiles use unsigned int for in-range nonnegative enums.
    pub fn enum_nonnegative_unsigned(self) -> bool {
        matches!(
            self,
            TargetProfile::WindowsGnu | TargetProfile::LinuxGnu | TargetProfile::LinuxMusl
        )
    }
}

/// A concrete TypedNative scalar produced by the target table.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Scalar {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    F32,
    F64,
}

impl Scalar {
    /// The TypedNative spelling emitted in generated source.
    pub fn tn(self) -> &'static str {
        match self {
            Scalar::I8 => "i8",
            Scalar::I16 => "i16",
            Scalar::I32 => "i32",
            Scalar::I64 => "i64",
            Scalar::U8 => "u8",
            Scalar::U16 => "u16",
            Scalar::U32 => "u32",
            Scalar::U64 => "u64",
            Scalar::F32 => "f32",
            Scalar::F64 => "f64",
        }
    }

    pub fn is_float(self) -> bool {
        matches!(self, Scalar::F32 | Scalar::F64)
    }
}

/// A C integer spelling before target resolution (Table 3.8).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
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
    /// The `c_*` alias this spelling exposes (Phase 49 §6.6, Table 3.8).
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

    /// Target-correct concrete width (Table 3.8). `long` differs by profile
    /// (LLP64 vs LP64); `char` is signed on both v1 profiles.
    pub fn resolve(self, target: TargetProfile) -> Scalar {
        match self {
            CInt::Char | CInt::SChar => Scalar::I8,
            CInt::UChar => Scalar::U8,
            CInt::Short => Scalar::I16,
            CInt::UShort => Scalar::U16,
            CInt::Int => Scalar::I32,
            CInt::UInt => Scalar::U32,
            CInt::Long => {
                if target.long_bytes() == 8 {
                    Scalar::I64
                } else {
                    Scalar::I32
                }
            }
            CInt::ULong => {
                if target.long_bytes() == 8 {
                    Scalar::U64
                } else {
                    Scalar::U32
                }
            }
            CInt::LongLong => Scalar::I64,
            CInt::ULongLong => Scalar::U64,
            CInt::SizeT => Scalar::U64,
            CInt::PtrdiffT => Scalar::I64,
        }
    }
}

/// A C function signature (used for declarations and function-pointer types).
#[derive(Clone, PartialEq, Debug)]
pub struct ForeignFnSig {
    pub params: Vec<(String, ForeignType)>,
    pub ret: ForeignType,
    pub variadic: bool,
}

/// A normalized C type.
#[derive(Clone, PartialEq, Debug)]
pub enum ForeignType {
    Void,
    Scalar(Scalar),
    /// A C integer spelling that carries a target-correct `c_*` alias
    /// (Phase 49 §3.8/§6.6, Table 3.8). The emitted source spells the alias, so
    /// the generated binding stays target-independent; the width is selected by
    /// the compiler for the target being compiled.
    CInt(CInt),
    Ptr(Box<ForeignType>),
    /// A named record, enum, or typedef; resolved during analysis.
    Named(String),
    FixedArray(Box<ForeignType>, u64),
    /// A C function-pointer type. Strict 49B v1 rejects these (**E4922**)
    /// because the TypedNative calling-convention-in-identity surface (§2.6) is
    /// not yet implemented; the IR keeps them so the diagnostic is precise.
    FunctionPointer(Box<ForeignFnSig>),
}

impl ForeignType {
    /// The TypedNative spelling of a fully resolved type (no `Named`).
    pub fn tn(&self) -> String {
        match self {
            ForeignType::Void => "void".to_string(),
            ForeignType::Scalar(s) => s.tn().to_string(),
            ForeignType::CInt(c) => c.alias().to_string(),
            ForeignType::Ptr(inner) => format!("Ptr<{}>", inner.tn()),
            ForeignType::Named(name) => name.clone(),
            ForeignType::FixedArray(elem, n) => format!("[{}; {}]", elem.tn(), n),
            ForeignType::FunctionPointer(_) => "<function-pointer>".to_string(),
        }
    }

    /// True when this type is (or points to) a C function type. Strict 49B
    /// rejects such a type (**E4922**) until the calling convention participates
    /// in TypedNative function-type identity (Phase 49 §2.6).
    pub fn contains_function_pointer(&self) -> bool {
        match self {
            ForeignType::FunctionPointer(_) => true,
            ForeignType::Ptr(inner) | ForeignType::FixedArray(inner, _) => {
                inner.contains_function_pointer()
            }
            _ => false,
        }
    }
}

/// Where a declaration came from. Top-level declarations of the primary header
/// are candidates for binding (selected); declarations pulled in from a
/// transitive include are only examined when a selected declaration requires
/// their type (P49-11a).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum Origin {
    #[default]
    Primary,
    Included(String),
}

impl Origin {
    pub fn is_primary(&self) -> bool {
        matches!(self, Origin::Primary)
    }

    pub fn describe(&self) -> String {
        match self {
            Origin::Primary => "primary header".to_string(),
            Origin::Included(path) => format!("included header `{path}`"),
        }
    }
}

/// A `@repr(C)` record (complete) or an `@opaque` incomplete record.
#[derive(Clone, Debug)]
pub struct ForeignRecord {
    pub name: String,
    /// `false` for an incomplete/forward-declared struct (maps to `@opaque`).
    pub complete: bool,
    pub fields: Vec<ForeignField>,
    pub origin: Origin,
}

#[derive(Clone, Debug)]
pub struct ForeignField {
    pub name: String,
    pub ty: ForeignType,
}

/// A C enum. Strict v1 represents it by its target-correct underlying integer
/// and emits each enumerator as a `const` (Phase 49 §3.4 note: a C enum is not
/// total, so it is not a direct inbound enum value).
#[derive(Clone, Debug)]
pub struct ForeignEnum {
    pub name: String,
    pub tag: Option<String>,
    pub underlying: Scalar,
    pub variants: Vec<(String, i64)>,
    pub origin: Origin,
}

/// A bodyless `extern(C)` function import.
#[derive(Clone, Debug)]
pub struct ForeignFunction {
    /// TypedNative declaration name.
    pub name: String,
    /// Linker-visible symbol (`@symbol` when it differs from `name`).
    pub symbol: String,
    pub sig: ForeignFnSig,
    pub origin: Origin,
}

/// A representable object-like macro, emitted as `const NAME = value`.
#[derive(Clone, Debug)]
pub struct ForeignConstant {
    pub name: String,
    /// Literal source text to place on the right-hand side.
    pub literal: String,
    pub origin: Origin,
}

/// A C global variable.
#[derive(Clone, Debug)]
pub struct ForeignGlobal {
    pub name: String,
    pub symbol: String,
    pub ty: ForeignType,
    pub origin: Origin,
    /// True when the value type is an aggregate (record/enum) accessed by value;
    /// selected aggregate globals are **E4915** (Phase 49 §2.7).
    pub aggregate: bool,
}

/// An unsupported declaration recorded by name so a selected binding that
/// requires it can fail deterministically with **E4922**.
#[derive(Clone, Debug)]
pub struct UnsupportedDecl {
    pub kind: UnsupportedKind,
    pub origin: Origin,
}

/// A representable declaration kind, deferred to the analysis pass so
/// reachability (P49-11a) is applied before any diagnostic is emitted.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UnsupportedKind {
    Union,
    Bitfield,
    Variadic,
    Cpp,
    AnonymousStruct,
    FunctionPointer,
    Macro,
    /// A C function *definition* (a body). Strict 49B maps a function
    /// **declaration** to a bodyless `extern(C)` import (§6.3); a definition is
    /// not a binding, and a `static`/`inline` one has no linker symbol at all,
    /// so registering it as an import would reference a symbol that does not
    /// exist.
    FunctionDefinition,
    /// A C enum with an enumerator whose explicit constant is not a
    /// representable integer (overflow, or a reference to an unknown
    /// identifier). Substituting a fallback value would emit a wrong but valid
    /// binding, which strict mode forbids (Design §56).
    EnumConstant,
}

impl UnsupportedKind {
    /// Designs that are announced by a top-level declaration and therefore
    /// diagnostic immediately when they are *selected* (primary header).
    /// `FunctionPointer` is emitted too so an unused function-pointer typedef in
    /// the primary header is still reported; required-type resolution skips the
    /// primary case to avoid a duplicate.
    pub fn is_declaration_construct(self) -> bool {
        !matches!(self, UnsupportedKind::Macro)
    }

    /// The primary diagnostic code for this construct.
    pub fn code(self) -> &'static str {
        match self {
            UnsupportedKind::Union => crate::diagnostics::E_UNION,
            UnsupportedKind::Bitfield => crate::diagnostics::E_BITFIELD,
            UnsupportedKind::Variadic => crate::diagnostics::E_VARIADIC,
            UnsupportedKind::Cpp => crate::diagnostics::E_CPP,
            UnsupportedKind::AnonymousStruct => crate::diagnostics::E_ANON_STRUCT,
            UnsupportedKind::FunctionPointer => crate::diagnostics::E_REQUIRED_UNSUPPORTED,
            UnsupportedKind::Macro => crate::diagnostics::E_MACRO,
            UnsupportedKind::FunctionDefinition => crate::diagnostics::E_REQUIRED_UNSUPPORTED,
            UnsupportedKind::EnumConstant => crate::diagnostics::E_REQUIRED_UNSUPPORTED,
        }
    }

    pub fn describe(self) -> &'static str {
        match self {
            UnsupportedKind::Union => "C union",
            UnsupportedKind::Bitfield => "C bitfield",
            UnsupportedKind::Variadic => "C variadic function",
            UnsupportedKind::Cpp => "C++ declaration",
            UnsupportedKind::AnonymousStruct => "anonymous C struct",
            UnsupportedKind::FunctionPointer => "function-pointer type",
            UnsupportedKind::Macro => "macro",
            UnsupportedKind::FunctionDefinition => "C function definition",
            UnsupportedKind::EnumConstant => "C enum constant",
        }
    }
}

/// A normalized C translation unit.
#[derive(Clone, Debug, Default)]
pub struct ForeignUnit {
    /// Canonical records by name (complete `@repr(C)` or incomplete `@opaque`).
    pub records: BTreeMap<String, ForeignRecord>,
    /// Enums by canonical name.
    pub enums: BTreeMap<String, ForeignEnum>,
    /// Typedef name -> resolved target type.
    pub typedefs: BTreeMap<String, ForeignType>,
    /// Typedef name -> origin, so selection/reachability can distinguish a
    /// primary typedef from one pulled in through an include.
    pub typedef_origins: BTreeMap<String, Origin>,
    pub functions: Vec<ForeignFunction>,
    pub constants: Vec<ForeignConstant>,
    pub globals: Vec<ForeignGlobal>,
    /// Unsupported declarations by name (union/bitfield record/C++/anon).
    pub unsupported: BTreeMap<String, UnsupportedDecl>,
}

impl ForeignUnit {
    /// Resolves a `Named` reference through the typedef table (cycle-safe).
    /// Returns `None` for an unknown name.
    pub fn resolve_name(&self, name: &str) -> Option<ForeignType> {
        let mut current = name.to_string();
        let mut guard = 0;
        loop {
            if let Some(target) = self.typedefs.get(&current) {
                match target {
                    ForeignType::Named(next) => {
                        if next == &current {
                            return Some(target.clone());
                        }
                        current = next.clone();
                    }
                    other => return Some(other.clone()),
                }
            } else {
                return Some(ForeignType::Named(current));
            }
            guard += 1;
            if guard > 256 {
                return Some(ForeignType::Named(current));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_gnu_uses_windows_widths_and_gnu_enums() {
        for vendor in ["pc", "unknown", "w64"] {
            let profile = TargetProfile::parse(&format!("x86_64-{vendor}-windows-gnu")).unwrap();
            assert_eq!(profile.triple(), "x86_64-w64-windows-gnu");
            assert_eq!(CInt::Long.resolve(profile), Scalar::I32);
            assert_eq!(CInt::ULong.resolve(profile), Scalar::U32);
            assert_eq!(CInt::SizeT.resolve(profile), Scalar::U64);
            assert!(profile.enum_nonnegative_unsigned());
        }
        assert!(!TargetProfile::WindowsMsvc.enum_nonnegative_unsigned());
    }

    #[test]
    fn long_widths_follow_profile() {
        assert_eq!(CInt::Long.resolve(TargetProfile::WindowsMsvc), Scalar::I32);
        let musl = TargetProfile::parse("x86_64-unknown-linux-musl").unwrap();
        assert_eq!(musl.triple(), "x86_64-unknown-linux-musl");
        assert_eq!(CInt::Long.resolve(musl), Scalar::I64);
        assert_eq!(CInt::ULong.resolve(musl), Scalar::U64);
        assert_eq!(CInt::Long.resolve(TargetProfile::LinuxGnu), Scalar::I64);
        assert_eq!(CInt::ULong.resolve(TargetProfile::WindowsMsvc), Scalar::U32);
        assert_eq!(CInt::ULong.resolve(TargetProfile::LinuxGnu), Scalar::U64);
        // Plain `char` is signed on all v1 profiles.
        assert_eq!(CInt::Char.resolve(TargetProfile::LinuxGnu), Scalar::I8);
        assert_eq!(CInt::SizeT.resolve(TargetProfile::WindowsMsvc), Scalar::U64);
    }

    #[test]
    fn function_pointer_detection() {
        let bare = ForeignType::FunctionPointer(Box::new(ForeignFnSig {
            params: Vec::new(),
            ret: ForeignType::Void,
            variadic: false,
        }));
        assert!(bare.contains_function_pointer());
        assert!(ForeignType::Ptr(Box::new(bare)).contains_function_pointer());
        assert!(
            !ForeignType::Ptr(Box::new(ForeignType::Scalar(Scalar::I32)))
                .contains_function_pointer()
        );
    }
}
