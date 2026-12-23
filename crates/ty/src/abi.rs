//! Phase 49A ABI / layout validation predicates (spec §3).
//!
//! This module realizes the v1 direct-value policy for the two supported
//! x86-64 profiles. It is deliberately narrow: it accepts integer/float
//! scalars and `Ptr<T>`, rejects function values/closures, direct
//! `bool`/`char`, aggregates by value, opaque records by value, and
//! invariant-bearing wrappers, and reports each rejected cell with exactly one
//! primary **E49xx** code. The match enumerates every `TyKind` (explicit
//! allow-list), so no variant is silently accepted.
//!
//! `CReprEligible` (§3.3) is checked for `@repr(C)` records: the enclosing
//! record must be `TriviallyRelocatable`, not `NeedsDrop`, and not
//! `FixedAddress`; a lifecycle failure is **E4907** at the offending field.
//!
//! Foreign globals (spec §2.7) are validated here by
//! [`validate_extern_global`]; link-time **E4904** for a required import with
//! no definition is diagnosed by the driver from the linker's own output
//! (a link-stage concern that does not belong in `ty`).
//!
//! Not yet implemented (recorded as spec gaps in the report): full codegen for
//! calling through and materializing `extern(ABI)` function-pointer *values*
//! and explicit integer `@repr` enums. Function-pointer ABI *identity*
//! (`extern(C)`/`extern(native)` vs internal in `FnSig::abi`), its 8-byte
//! layout, and its direct-value validation are implemented here. `@repr(C)` and
//! `@opaque` are recorded so codegen/49D can consume them later.

use ast::{Attribute, AttributeArg, ConstValue, ExternAbi, FnDecl, GlobalDecl, Item};
use diag::Diagnostic;
use resolve::DefId;
use span::Span;

use crate::const_::fixed_address_of;
use crate::cx::TyCtx;
use crate::kind::{FunctionAbi, TyId, TyKind};
use crate::meta::{derive_relocation_of, needs_drop_of};
use crate::tables::{StructInstance, TypeTables};

/// The supported v1 target profiles (spec §3.8).
pub const TARGET_WINDOWS_MSVC: &str = "x86_64-pc-windows-msvc";
pub const TARGET_WINDOWS_GNU: &str = "x86_64-w64-windows-gnu";
pub const TARGET_LINUX_GNU: &str = "x86_64-unknown-linux-gnu";
pub const TARGET_LINUX_MUSL: &str = "x86_64-unknown-linux-musl";

/// The selected v1 target profile (spec §3.8). v1 supports the four
/// x86-64 profiles; every other target that reaches an FFI
/// boundary is **E4909** (P49-15).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TargetProfile {
    WindowsMsvc,
    /// Windows GNU has LLP64 widths and a distinct ABI identity.
    WindowsGnu,
    LinuxGnu,
    LinuxMusl,
}

impl TargetProfile {
    /// The profile's `--target-triple` spelling.
    pub fn triple(self) -> &'static str {
        match self {
            TargetProfile::WindowsGnu => TARGET_WINDOWS_GNU,
            TargetProfile::WindowsMsvc => TARGET_WINDOWS_MSVC,
            TargetProfile::LinuxGnu => TARGET_LINUX_GNU,
            TargetProfile::LinuxMusl => TARGET_LINUX_MUSL,
        }
    }

    /// Resolves the v1 profile for a `--target-triple` value.
    ///
    /// An absent or empty triple means the host default. The host is one of the
    /// four v1 profiles when the compiler is built for a supported host and
    /// unsupported otherwise, so an FFI boundary on a non-v1 host is **E4909**
    /// exactly as an explicit unsupported triple would be.
    pub fn of_triple(triple: Option<&str>) -> Option<TargetProfile> {
        match triple {
            Some(TARGET_WINDOWS_GNU | "x86_64-pc-windows-gnu" | "x86_64-unknown-windows-gnu") => {
                Some(TargetProfile::WindowsGnu)
            }
            Some(TARGET_WINDOWS_MSVC) => Some(TargetProfile::WindowsMsvc),
            Some(TARGET_LINUX_GNU) => Some(TargetProfile::LinuxGnu),
            Some(TARGET_LINUX_MUSL | "x86_64-pc-linux-musl") => Some(TargetProfile::LinuxMusl),
            Some("") | None => host_profile(),
            Some(_) => None,
        }
    }
}

/// The v1 profile of the host this compiler binary was built for, if any
/// (spec §3.8). Mirrors [`pkg::native::TargetAbi`] for the `ty` layer, which
/// cannot depend on the build/packaging crate.
pub fn host_profile() -> Option<TargetProfile> {
    if cfg!(all(
        target_arch = "x86_64",
        target_os = "windows",
        target_env = "gnu"
    )) {
        Some(TargetProfile::WindowsGnu)
    } else if cfg!(all(target_arch = "x86_64", target_os = "windows")) {
        Some(TargetProfile::WindowsMsvc)
    } else if cfg!(all(target_arch = "x86_64", target_os = "linux")) {
        if cfg!(target_env = "musl") {
            Some(TargetProfile::LinuxMusl)
        } else {
            Some(TargetProfile::LinuxGnu)
        }
    } else {
        None
    }
}

/// A C boundary position (spec §3.1).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Position {
    Field,
    Parameter,
    Return,
    Global,
    FunctionPointer,
}

/// The boundary direction (spec §3.1).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Direction {
    /// TypedNative → C (outbound call / bodyful definition return).
    Outbound,
    /// C → TypedNative (bodyless import return / bodyful definition parameter).
    Inbound,
}

/// A rejected direct C value: the primary E49xx code and its message.
pub struct AbiReject {
    pub code: &'static str,
    pub message: String,
}

fn reject(code: &'static str, message: impl Into<String>) -> AbiReject {
    AbiReject {
        code,
        message: message.into(),
    }
}

/// `CAbiCompatible<T, Position, Direction>` for the v1 direct-value set.
///
/// Every rejected cell maps to exactly one primary code (§3.4 notes):
/// **E4905** position-ineligible direct type, **E4906** aggregate by value,
/// **E4908** opaque/incomplete by value, **E4910** invariant-bearing inbound
/// value, **E4901** generic/unresolved type.
///
/// The match is an explicit allow-list: every `TyKind` is enumerated, so a new
/// variant cannot silently become FFI-accepted. `TyKind::Func` is the closure
/// fat pointer (`{fn, env}`) in this compiler, **not** a C function pointer, and
/// is rejected until a calling convention participates in function-type
/// identity (§2.6).
pub fn direct_compatible(
    cx: &TyCtx,
    tables: &TypeTables,
    ty: TyId,
    pos: Position,
    dir: Direction,
) -> Result<(), AbiReject> {
    let resolved = cx.resolve(ty);
    let name = cx.display(resolved);
    // `bool`, `char`, `Slice`, and `String` are direct-ineligible outbound
    // (**E4905**) and invariant-bearing inbound (**E4910**, §3.6).
    let invariant = |what: &str| {
        if dir == Direction::Inbound {
            reject(
                "E4910",
                format!(
                    "`{name}` is an invariant-bearing inbound C value and cannot be \
                     materialized directly ({what}; Phase 49 §3.6)"
                ),
            )
        } else {
            reject(
                "E4905",
                format!("`{name}` is not a direct C value in v1 ({what})"),
            )
        }
    };
    match cx.kind(resolved).clone() {
        TyKind::Int(_)
        | TyKind::Uint(_)
        | TyKind::Float(_)
        | TyKind::Ptr(_)
        | TyKind::AlignedPtr(_, _) => Ok(()),
        // A function value is a 16-byte `{fn, env}` closure, not a C function
        // pointer (Critical: §2.6/§3.4). Only an `extern(C)` function pointer
        // with the C calling convention is a direct C value; the internal
        // closure type and `extern(native)` pointers are rejected here.
        TyKind::Func(sig) => match sig.abi {
            // §3.4: the signature of an `extern(C)` function pointer is itself
            // a validated position (the primary code is **E4905/E4906**). A
            // nested closure, an aggregate by value, or an `extern(native)`
            // pointer inside a C callback is rejected here rather than silently
            // accepted.
            FunctionAbi::C => {
                // §3.4 "FnPtr sig out"/"FnPtr sig in": the signature inherits
                // the direction of the function-pointer value itself, so an
                // inbound callback whose signature names a non-total `@repr`
                // enum is **E4911** while an outbound one is accepted.
                for param in &sig.params {
                    direct_compatible(cx, tables, *param, Position::FunctionPointer, dir)?;
                }
                direct_compatible(cx, tables, sig.ret, Position::FunctionPointer, dir)
            }
            FunctionAbi::Public => Err(reject(
                "E4905",
                format!(
                    "`{name}` is an `extern(public)` function pointer, which is not a C value; \n                     it belongs to the Public ABI (Phase 53 section 2.19)"
                ),
            )),
            FunctionAbi::Native => Err(reject(
                "E4905",
                format!(
                    "`{name}` is an `extern(native)` function pointer and is not a direct C \
                     value; use an `extern(C)` function pointer (Phase 49 §2.6/§3.4)"
                ),
            )),
            FunctionAbi::Internal => Err(reject(
                "E4905",
                format!(
                    "a function value (`{name}`) is a closure fat pointer, not a C function \
                     pointer, and is not a direct C value in v1 (Phase 49 §2.6/§3.4)"
                ),
            )),
        },
        TyKind::Bool => Err(invariant(
            "direct `bool` is rejected at the C v1 boundary; use a target `c_*` \
             integer alias and convert explicitly (P49-10f)",
        )),
        TyKind::Char => Err(invariant(
            "direct `char` is rejected at the C v1 boundary; use a target `c_*` \
             integer alias and convert explicitly (P49-10f)",
        )),
        TyKind::Str => Err(invariant("`String` has no C ABI representation")),
        TyKind::Slice(_) => Err(invariant("`Slice<T>` has no C ABI representation")),
        TyKind::OwnedSlice(_) => Err(invariant(
            "the owned array `[T]` has no C ABI representation",
        )),
        TyKind::NonNull(_) => {
            if dir == Direction::Inbound {
                Err(reject(
                    "E4910",
                    "`NonNull<T>` is not a valid direct inbound C value; receive \
                     `Ptr<T>` and establish non-nullness explicitly (Phase 49 §4.3)",
                ))
            } else {
                Err(reject(
                    "E4905",
                    "`NonNull<T>` is not a direct C value; use `Ptr<T>`",
                ))
            }
        }
        // An invariant-bearing handle whose storage is address-stable but which
        // is not a raw pointer (§3.4 rejects `Pinned<T>`).
        TyKind::Pinned(_) => Err(reject(
            "E4905",
            format!("`{name}` (pinned handle) is not a direct C value in v1; use `Ptr<T>`"),
        )),
        // Compile-time-only shapes with no runtime representation.
        TyKind::PackTuple { .. } | TyKind::PackElement(_, _) => Err(reject(
            "E4905",
            format!("`{name}` is a compile-time-only type and has no C ABI representation"),
        )),
        TyKind::Optional(_)
        | TyKind::Result(_, _)
        | TyKind::Range(_, _)
        | TyKind::RangeFrom(_)
        | TyKind::RangeTo(_, _)
        | TyKind::RangeFull
        | TyKind::RawColumn(_)
        | TyKind::TypeSet(_) => Err(reject(
            "E4905",
            format!("`{name}` is not a direct C value in v1 (no C ABI representation)"),
        )),
        TyKind::Array(elem, _) => {
            if pos == Position::Field {
                // A fixed array field is allowed only when its element is a
                // direct field type (Phase 49 §3.4 note).
                direct_compatible(cx, tables, elem, Position::Field, dir)
            } else {
                Err(reject(
                    "E4906",
                    format!(
                        "aggregate `{name}` cannot cross the C boundary by value in v1; \
                         pass `Ptr<{name}>` instead"
                    ),
                ))
            }
        }
        TyKind::Tuple(_) => Err(reject(
            "E4906",
            format!("aggregate `{name}` cannot cross the C boundary by value in v1"),
        )),
        TyKind::Struct(def, _) => {
            if tables.struct_opaque.contains(&def) {
                Err(reject(
                    "E4908",
                    format!(
                        "`{name}` is `@opaque`/incomplete and cannot be used by value; \
                         use `Ptr<{name}>` (Phase 49 §2.4)"
                    ),
                ))
            } else if pos == Position::Field && tables.struct_repr_c.contains(&def) {
                // A field of a `@repr(C)` record: field-level compatibility was
                // validated when the record declaration was validated.
                Ok(())
            } else {
                Err(reject(
                    "E4906",
                    format!(
                        "aggregate `{name}` cannot cross the C boundary by value in v1; \
                         pass `Ptr<{name}>` instead"
                    ),
                ))
            }
        }
        TyKind::Enum(def, _) => {
            if tables.enum_repr.contains_key(&def) {
                // §3.4 table: a fieldless enum with an explicit integer
                // representation is direct-compatible by that integer.
                // Inbound direct materialization additionally requires the
                // enum to be **total over its representation** (every
                // representable value maps to a declared variant); otherwise
                // **E4911** (§3.4 note, §10.2 item 14).
                if dir == Direction::Inbound && !enum_total_over_repr(cx, tables, def) {
                    Err(reject(
                        "E4911",
                        format!(
                            "`{name}` is not total over its `@repr` integer representation, \
                             so arbitrary C bits cannot be materialized directly; receive the \
                             backing integer and convert explicitly (Phase 49 §3.4)"
                        ),
                    ))
                } else {
                    Ok(())
                }
            } else {
                Err(reject(
                    "E4905",
                    format!(
                        "`{name}` (enum) is not a direct C value in v1 without an explicit \
                         integer `@repr` (Phase 49 §3.4)"
                    ),
                ))
            }
        }
        TyKind::Vector(_, _) | TyKind::Matrix(_, _, _) | TyKind::Simd(_, _) | TyKind::Mask(_) => {
            Err(reject(
                "E4906",
                format!("aggregate `{name}` cannot cross the C boundary by value in v1"),
            ))
        }
        TyKind::Class(_, _) | TyKind::Interface(_, _) => Err(reject(
            "E4905",
            format!("`{name}` is not a direct C value in v1"),
        )),
        TyKind::Distinct(def) => match tables.distinct_base.get(&def) {
            Some(base) => direct_compatible(cx, tables, *base, pos, dir),
            // A `distinct` whose base was not recorded has no known ABI; reject
            // rather than silently accepting it.
            None => Err(reject(
                "E4905",
                format!(
                    "`{name}` is a `distinct` type with an unresolved base and is not a \
                     direct C value in v1"
                ),
            )),
        },
        TyKind::QualifiedOutput(_, _) | TyKind::Awaited(_) | TyKind::Param(_) | TyKind::Infer(_) => Err(reject(
            "E4901",
            "a generic or unresolved type cannot be a direct external symbol type",
        )),
        // A `void` return and the `never` type are ABI-legal; `unknown`/`error`
        // already carry their own diagnostic, so they are skipped here.
        TyKind::Unit | TyKind::Never | TyKind::Unknown | TyKind::Error => Ok(()),
    }
}

/// True when a `@repr(iN|uN)` fieldless enum declares a variant for **every**
/// representable value of its backing integer (the Phase 49 §3.4 inbound
/// `cond`, §10.2 item 14). The discriminant of a variant is its lexical index
/// (`enum_discriminant`), so only an unsigned representation whose variant
/// count equals the full range can be total; any signed representation leaves
/// the negative half unmapped, and `u64` is never total.
fn enum_total_over_repr(cx: &TyCtx, tables: &TypeTables, def: DefId) -> bool {
    let Some(&repr) = tables.enum_repr.get(&def) else {
        return false;
    };
    // Only an unsigned backing type can cover its full range with the
    // non-negative lexical discriminants; a signed representation leaves the
    // negative half unmapped.
    if !matches!(cx.kind(cx.resolve(repr)), TyKind::Uint(_)) {
        return false;
    }
    let bits = crate::layout::size_align(tables, cx, repr).0 * 8;
    if bits == 0 || bits as usize >= usize::BITS as usize {
        return false;
    }
    // Total iff the discriminants are exactly `0 .. 2^bits`: an explicit
    // discriminant may make a same-size variant set non-total (sparse) or, with
    // duplicates, not a bijection.
    let Some(variants) = tables.enum_variants.get(&def) else {
        return false;
    };
    let full = 1usize << bits;
    if variants.len() != full {
        return false;
    }
    let mut seen = vec![false; full];
    for (index, variant) in variants.iter().enumerate() {
        let disc = tables
            .variant_discriminants
            .get(variant)
            .copied()
            .unwrap_or(index as i64);
        if disc < 0 || disc as usize >= full || seen[disc as usize] {
            return false;
        }
        seen[disc as usize] = true;
    }
    true
}

/// The reject of a written ordinary-position type (P49.3.4.9): the first failing direction, outbound
/// before inbound, so a type that fails both reports only its outbound code. `None` when both pass.
pub fn ordinary_position_error(
    cx: &TyCtx,
    tables: &TypeTables,
    ty: TyId,
    pos: Position,
) -> Option<AbiReject> {
    [Direction::Outbound, Direction::Inbound]
        .into_iter()
        .find_map(|dir| direct_compatible(cx, tables, ty, pos, dir).err())
}

/// `extern(native)` direct type set (spec §5.4 / P49-10c): integer/float
/// scalars, `Ptr<T>`, and `extern(native)` function pointers only.
///
/// `TyKind::Func` is accepted only when its calling-convention ABI is
/// `Native` (§2.6); the internal closure type and `extern(C)` function
/// pointers are rejected. A native function pointer's signature positions are
/// validated recursively against this same set.
pub fn native_direct(cx: &TyCtx, ty: TyId) -> Result<(), AbiReject> {
    let resolved = cx.resolve(ty);
    match cx.kind(resolved) {
        TyKind::Int(_)
        | TyKind::Uint(_)
        | TyKind::Float(_)
        | TyKind::Ptr(_)
        | TyKind::AlignedPtr(_, _) => Ok(()),
        // A `void` return (and the `never`/error sentinels) is ABI-legal, as in
        // `direct_compatible`; `unknown`/`error` carry their own diagnostic.
        TyKind::Unit | TyKind::Never | TyKind::Unknown | TyKind::Error => Ok(()),
        // Phase 49 §2.6/§5.4: an `extern(native)` function pointer is the only
        // function-pointer form admitted by the narrow native set. Its
        // signature positions are validated recursively.
        TyKind::Func(sig) if sig.abi == FunctionAbi::Native => {
            for param in &sig.params {
                native_direct(cx, *param)?;
            }
            native_direct(cx, sig.ret)
        }
        _ => Err(reject(
            "E4912",
            format!(
                "`{}` is outside the narrow v1 `extern(native)` type set \
                 (scalars, `Ptr<T>`, and verifiable `extern(native)` function pointers only)",
                cx.display(resolved)
            ),
        )),
    }
}

/// Reads the linker symbol override `@symbol("…")` from a declaration's
/// attributes. Returns `Err(code)` on misuse (**E4902**):
/// a non-string argument, wrong arity, or an empty name.
pub fn symbol_of(decl: &FnDecl) -> Result<String, &'static str> {
    symbol_from_attrs(&decl.attributes, decl.name.to_string())
}

/// The `@symbol("…")` override on a foreign global (Phase 49 §2.7), with the
/// same misuse rule as [`symbol_of`] (**E4902**).
pub fn symbol_of_global(decl: &GlobalDecl) -> Result<String, &'static str> {
    symbol_from_attrs(&decl.attributes, decl.name.to_string())
}

/// Shared `@symbol("…")` extraction for extern functions and globals
/// (Phase 49 §2.5): exactly one non-empty string literal.
fn symbol_from_attrs(attributes: &[Attribute], default: String) -> Result<String, &'static str> {
    let mut symbol = default;
    for attr in attributes {
        if attr.path.as_ref() == "symbol" {
            match attr.args.as_slice() {
                [AttributeArg::Positional(ConstValue::Str(s))] if !s.is_empty() => {
                    symbol = s.clone();
                }
                _ => return Err("E4902"),
            }
        }
    }
    Ok(symbol)
}

/// Validates one `extern(ABI) function` declaration (spec §2, §3.4).
///
/// Emits **E4901** (generic/unresolved direct symbol), **E4902** (invalid FFI
/// attribute), **E4905/E4906/E4908/E4910** (direct type at the offending
/// parameter/return position), and **E4912** for `extern(native)` types outside
/// the narrow set. `params`/`ret` are the resolved signature types.
pub fn validate_extern_fn(
    cx: &TyCtx,
    tables: &TypeTables,
    decl: &FnDecl,
    params: &[TyId],
    ret: TyId,
    errors: &mut Vec<Diagnostic>,
) {
    let abi = decl.extern_abi.unwrap_or(ExternAbi::C);
    let is_import = !decl.has_body;
    // §2.9 / P49-10c: a generic declaration cannot be a direct external symbol.
    if !decl.generics.is_empty() {
        errors.push(
            Diagnostic::error(
                "E4901",
                "a generic declaration cannot be a direct external symbol \
                 (Phase 49 §2.9); declare a concrete monomorphic wrapper",
            )
            .with_primary(decl.span, "generic `extern` function"),
        );
        // Parameter/return types of a generic declaration mention `Param`
        // types; reporting them too would be redundant noise.
        return;
    }
    // Attribute placement on an extern function (§2.5, E4902). `@opaque`/`@repr`
    // placement is covered by `validate_attribute_placement`.
    for attr in &decl.attributes {
        if attr.path.as_ref() == "symbol" && symbol_of(decl).is_err() {
            errors.push(
                Diagnostic::error(
                    "E4902",
                    "`@symbol` expects exactly one non-empty string literal",
                )
                .with_primary(attr.span, "invalid `@symbol`"),
            );
        }
    }

    let param_dir = if is_import {
        Direction::Outbound
    } else {
        Direction::Inbound
    };
    let ret_dir = if is_import {
        Direction::Inbound
    } else {
        Direction::Outbound
    };

    for (index, param) in decl.params.iter().enumerate() {
        let Some(ty) = params.get(index).copied() else {
            continue;
        };
        let result = if abi == ExternAbi::Native {
            native_direct(cx, ty)
        } else {
            direct_compatible(cx, tables, ty, Position::Parameter, param_dir)
        };
        if let Err(r) = result {
            errors.push(Diagnostic::error(r.code, r.message).with_primary(param.span, "here"));
        }
    }

    let ret_span = decl.ret.as_ref().map(|t| t.span).unwrap_or(decl.span);
    let ret_result = if abi == ExternAbi::Native {
        native_direct(cx, ret)
    } else {
        direct_compatible(cx, tables, ret, Position::Return, ret_dir)
    };
    if let Err(r) = ret_result {
        // `unit`/`void` is a legal C return; `direct_compatible` already
        // accepts `Unit`. Report only real rejections.
        if !matches!(cx.kind(cx.resolve(ret)), TyKind::Unit | TyKind::Error) {
            errors.push(Diagnostic::error(r.code, r.message).with_primary(ret_span, "here"));
        }
    }
}

/// Validates one `extern(ABI) let` **foreign global** declaration
/// (Phase 49 §2.7).
///
/// Emits **E4902** (invalid `@symbol`), **E4915** (foreign storage given an
/// initializer), and the §3 direct-value code for the value type at
/// `Position::Global` (**E4905/E4906/E4908/E4910/E4912**). Foreign globals carry
/// no TypedNative initialization or drop, and `move` of the binding is rejected
/// by default (§2.7).
pub fn validate_extern_global(
    cx: &TyCtx,
    tables: &TypeTables,
    decl: &GlobalDecl,
    ty: TyId,
    errors: &mut Vec<Diagnostic>,
) {
    let abi = decl.extern_abi.unwrap_or(ExternAbi::C);
    // §2.7: the storage is foreign-owned; a TypedNative initializer is a misuse.
    if let Some(init) = &decl.init {
        errors.push(
            Diagnostic::error(
                "E4915",
                "a foreign global has external storage and cannot have a \
                 TypedNative initializer (Phase 49 §2.7)",
            )
            .with_primary(init.span, "remove this initializer"),
        );
    }
    for attr in &decl.attributes {
        if attr.path.as_ref() == "symbol" && symbol_of_global(decl).is_err() {
            errors.push(
                Diagnostic::error(
                    "E4902",
                    "`@symbol` expects exactly one non-empty string literal",
                )
                .with_primary(attr.span, "invalid `@symbol`"),
            );
        }
    }
    // The direct-value set of §3 applies to the global's value type. A read of
    // a foreign global is a C -> TypedNative materialization (§2.7, P49.3.6.1),
    // so the **inbound** direction applies: an invariant-bearing value is
    // E4910 and a non-total `@repr` enum is E4911. The v1 `let` binding is
    // read-only; a future writable global would also need the outbound cell.
    let result = if abi == ExternAbi::Native {
        native_direct(cx, ty)
    } else {
        direct_compatible(cx, tables, ty, Position::Global, Direction::Inbound)
    };
    if let Err(r) = result {
        errors.push(Diagnostic::error(r.code, r.message).with_primary(decl.name_span, "here"));
    }
}

/// Builds the **E4909** diagnostic for an `extern(ABI)` boundary reached on a
/// target outside the four v1 profiles (spec §3.4/§3.8, P49-15).
pub fn unsupported_target(triple: Option<&str>, span: Span) -> Diagnostic {
    let target = match triple {
        Some(t) if !t.is_empty() => t.to_string(),
        _ => "the host default".to_string(),
    };
    Diagnostic::error(
        "E4909",
        format!(
            "target `{target}` is not a supported v1 FFI profile; v1 supports \
             exactly `{TARGET_WINDOWS_MSVC}`, `{TARGET_WINDOWS_GNU}`, `{TARGET_LINUX_GNU}` and `{TARGET_LINUX_MUSL}` (Phase 49 §3.8)"
        ),
    )
    .with_primary(span, "unsupported `TargetAbi` profile at this FFI boundary")
}

/// `true` when the struct/record carries `@repr(C)`.
pub fn is_repr_c(attrs: &[Attribute]) -> bool {
    attrs
        .iter()
        .any(|a| a.path.as_ref() == "repr" && attr_arg_is_symbol(a, "C"))
}

/// `true` when the record carries `@opaque`.
pub fn is_opaque(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| a.path.as_ref() == "opaque")
}

fn attr_arg_is_symbol(attr: &Attribute, name: &str) -> bool {
    attr.args.iter().any(|arg| match arg {
        AttributeArg::Positional(ConstValue::Symbol(s)) => s.as_ref() == name,
        AttributeArg::Named {
            value: ConstValue::Symbol(s),
            ..
        } => s.as_ref() == name,
        _ => false,
    })
}

/// The display name of `ty` when it is a SIMD shape (`vec`, `mat`, `simd`,
/// `mask`), resolving through `distinct` wrappers to their base type.
/// `None` for every other type.
fn simd_shape_of(cx: &TyCtx, tables: &TypeTables, ty: TyId) -> Option<String> {
    let mut current = cx.resolve(ty);
    loop {
        match cx.kind(current).clone() {
            TyKind::Vector(_, _)
            | TyKind::Matrix(_, _, _)
            | TyKind::Simd(_, _)
            | TyKind::Mask(_) => {
                return Some(cx.display(current));
            }
            TyKind::Distinct(def) => {
                let base = tables.distinct_base.get(&def)?;
                current = cx.resolve(*base);
            }
            _ => return None,
        }
    }
}

/// Validates a `@repr(C)` record's fields for the C boundary (spec §3.3):
/// every field is `CAbiCompatible<_, Field, _>` (**E4905/E4906/E4908**) and the
/// record is `CReprEligible` (**E4907**).
///
/// A field whose type is a SIMD shape (`vec`, `mat`, `simd`, `mask`) is
/// rejected with Phase 32 **E3203** instead: SIMD has no stable requested C
/// ABI (Phase 32 invariant 5, §5.4), so each such field reports exactly one
/// primary code.
pub fn validate_repr_c_record(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    record_span: Span,
    fields: &[(symbol::Symbol, DefId, TyId)],
    field_spans: &[Span],
    errors: &mut Vec<Diagnostic>,
) {
    for (index, (name, _, ty)) in fields.iter().enumerate() {
        let span = field_spans.get(index).copied().unwrap_or(record_span);
        if let Some(simd) = simd_shape_of(cx, tables, *ty) {
            errors.push(
                Diagnostic::error(
                    "E3203",
                    format!(
                        "field `{name}` has SIMD type `{simd}`, which has no stable \
                         `@repr(C)` ABI (Phase 32 invariant 5); remove `@repr(C)` or \
                         remove the SIMD field"
                    ),
                )
                .with_primary(span, "SIMD field in `@repr(C)` record"),
            );
            continue;
        }
        let direct = direct_compatible(cx, tables, *ty, Position::Field, Direction::Outbound);
        let removable = direct.is_ok();
        if let Err(r) = direct {
            errors.push(Diagnostic::error(r.code, r.message).with_primary(span, "here"));
        }
        // Lifecycle (`CReprEligible`) failure is reported only when the field is
        // otherwise direct-compatible, so each cell maps to one primary code.
        if removable && field_not_c_repr_eligible(cx, tables, instances, *ty) {
            errors.push(
                Diagnostic::error(
                    "E4907",
                    format!(
                        "field `{}` is `NeedsDrop`, `FixedAddress`, or not trivially \
                         relocatable, so this `@repr(C)` record is not `CReprEligible` \
                         (Phase 49 §3.3)",
                        cx.display(cx.resolve(*ty))
                    ),
                )
                .with_primary(span, "ineligible inline field"),
            );
        }
    }
}

fn field_not_c_repr_eligible(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    ty: TyId,
) -> bool {
    let resolved = cx.resolve(ty);
    needs_drop_of(cx, tables, instances, resolved)
        || fixed_address_of(cx, tables, instances, resolved)
        || !derive_relocation_of(cx, tables, instances, resolved).trivially_relocatable
}

/// Validates `@opaque` misuse (**E4902**) and reports whether the record is a
/// valid opaque record.
///
/// `@opaque` is valid only on a record that carries `@repr(C)` and has no
/// fields (spec §2.4).
pub fn validate_opaque_record(
    decl_span: Span,
    attrs: &[Attribute],
    has_fields: bool,
    errors: &mut Vec<Diagnostic>,
) -> bool {
    if !is_opaque(attrs) {
        return false;
    }
    let span = attrs
        .iter()
        .find(|a| a.path.as_ref() == "opaque")
        .map(|a| a.span)
        .unwrap_or(decl_span);
    if !is_repr_c(attrs) {
        errors.push(
            Diagnostic::error("E4902", "`@opaque` requires `@repr(C)` (Phase 49 §2.4)")
                .with_primary(span, "missing `@repr(C)`"),
        );
        return false;
    }
    if has_fields {
        errors.push(
            Diagnostic::error(
                "E4902",
                "`@opaque` is valid only on a fieldless record (Phase 49 §2.4)",
            )
            .with_primary(span, "record has fields"),
        );
        return false;
    }
    true
}

/// Validates FFI-attribute placement across **all** declaration kinds
/// (**E4902**, Phase 49 §2.3–2.5).
///
/// `@symbol` is valid only on an `extern(ABI)` function or foreign global;
/// `@opaque` only on a `@repr(C)` fieldless record; `@repr` is not valid on a
/// function. Cases already reported by [`validate_extern_fn`]/
/// [`validate_opaque_record`] are skipped here so each misuse yields one
/// diagnostic.
///
/// `@repr(C)` is valid only on a record (`struct`) or a fieldless `enum`
/// (Phase 49 §2.3); on a `distinct`, `const`, global, or payload `enum` it is
/// **E4902**.
pub fn validate_attribute_placement(items: &[Item], errors: &mut Vec<Diagnostic>) {
    let symbol_placement = |span: Span| {
        Diagnostic::error(
            "E4902",
            "`@symbol` is only valid on an `extern(ABI)` function or foreign \
             global (Phase 49 §2.5/§2.7)",
        )
        .with_primary(span, "invalid `@symbol` target")
    };
    let opaque_placement = |span: Span| {
        Diagnostic::error(
            "E4902",
            "`@opaque` is only valid on a `@repr(C)` fieldless record (Phase 49 §2.4)",
        )
        .with_primary(span, "invalid `@opaque` target")
    };
    let repr_on_fn = |span: Span| {
        Diagnostic::error(
            "E4902",
            "`@repr` is not valid on a function declaration (Phase 49 §2.3)",
        )
        .with_primary(span, "invalid attribute placement")
    };
    let repr_c_placement = |span: Span| {
        Diagnostic::error(
            "E4902",
            "`@repr(C)` is only valid on a record or a fieldless enum (Phase 49 §2.3)",
        )
        .with_primary(span, "invalid `@repr(C)` target")
    };

    let abi_placement = |span: Span| {
        Diagnostic::error(
            "E5306",
            "`@abi` is only valid on an `extern(public)` function (Phase 53 §2.14)",
        )
        .with_primary(span, "invalid `@abi` target")
    };

    for item in items {
        let is_public_fn = matches!(item, Item::Fn(d) if d.extern_abi == Some(ExternAbi::Public));
        let (attrs, is_extern_decl, is_record, is_fn): (&[Attribute], bool, bool, bool) = match item
        {
            Item::Fn(d) => (&d.attributes, d.extern_abi.is_some(), false, true),
            Item::Struct(d) => (&d.attributes, false, true, false),
            Item::Enum(d) => (&d.attributes, false, false, false),
            Item::Distinct(d) => (&d.attributes, false, false, false),
            Item::Const(d) => (&d.attributes, false, false, false),
            Item::Global(d) => (&d.attributes, d.extern_abi.is_some(), false, false),
            _ => (&[], false, false, false),
        };
        // `@repr(C)` is defined on a record or a fieldless enum (Phase 49 §2.3).
        let repr_c_target = is_record
            || matches!(item, Item::Enum(d) if d.variants.iter().all(|v| v.payload.is_empty()));
        for attr in attrs {
            match attr.path.as_ref() {
                // A malformed `@symbol` on an extern function/global is
                // reported with its arity by `validate_extern_fn`/
                // `validate_extern_global`.
                "abi" if !is_public_fn => errors.push(abi_placement(attr.span)),
                "symbol" if !is_extern_decl => errors.push(symbol_placement(attr.span)),
                // A record's `@opaque` validity is reported by
                // `validate_opaque_record`.
                "opaque" if !is_record => errors.push(opaque_placement(attr.span)),
                "repr" if is_fn => errors.push(repr_on_fn(attr.span)),
                "repr" if !repr_c_target && attr_arg_is_symbol(attr, "C") => {
                    errors.push(repr_c_placement(attr.span));
                }
                _ => {}
            }
        }
        // `@symbol`/`@opaque` on a record field are equally invalid.
        if let Item::Struct(d) = item {
            for field in &d.fields {
                for attr in &field.attributes {
                    match attr.path.as_ref() {
                        "symbol" => errors.push(symbol_placement(attr.span)),
                        "opaque" => errors.push(opaque_placement(attr.span)),
                        _ => {}
                    }
                }
            }
        }
    }
}
