//! Phase 49D — C header generation.
//!
//! This crate is a self-contained library implementation of the 49D surface
//! described by `docs/plans/phase-49-ffi-native-abi.md` §8:
//!
//! ```text
//! selected TypedNative declarations
//!     -> Phase 49 ABI validation (ty::abi)
//!     -> CHeader IR
//!     -> .h output
//! ```
//!
//! It is not blind textual conversion (Design §69): the **same** Phase 49A
//! predicates that gate C import gate header generation (Design §70, §87.40).
//! Every selected declaration is lowered onto a synthetic resolved surface and
//! handed to the real `ty::abi` validator. An ineligible declaration is
//! rejected with its 49A code — `E4905`–`E4908`, reusing the 49A range with no
//! separate 49D codes (spec §8.4) — and generation is all-or-nothing: a failure
//! produces no partial or approximate header.
//!
//! The emitted header is target-specific for the three v1 profiles
//! (`x86_64-pc-windows-msvc`, `x86_64-w64-windows-gnu`, `x86_64-unknown-linux-gnu`; spec §3.8), honours
//! `@symbol("…")` propagation (spec §8.3), and emits `@opaque` records as
//! forward declarations usable only through pointers.
//!
//! # Selection
//!
//! Selection is implementation-defined but deterministic (spec §8.2): the
//! caller supplies the explicitly selected declaration set in [`HeaderRequest`].
//! Only declarations that are selected **and** linker-visible under §2.8 are
//! emitted; selected bodyful definitions whose linkage is `Internal` are
//! validated but reported in [`HeaderOutput::not_emitted`].

pub mod emit;
pub mod ir;
pub mod spell;
pub mod validate;

pub use emit::{render, CHeader, CItem};
pub use ir::{
    dummy_span, Attribute, CInt, Declaration, EnumType, FieldDecl, FnPtrSig, FunctionDecl,
    HeaderRequest, Linkage, ParamDecl, RecordDecl, TnType,
};
pub use ty::abi::TargetProfile;
pub use ty::kind::FunctionAbi;
pub use validate::{generate_header, resolve_target, HeaderOutput};
