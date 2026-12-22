//! Phase 53 Public ABI declaration surface (increment I2, first slice).
//!
//! `extern(public) function` is identified by `@abi("family", major = N)`
//! (§2.14) and its boundary types come from a closed set (§2.15). This module
//! owns the identity grammar, the derived linker symbol, the duplicate
//! registry and the signature check. Nothing here knows about the loader
//! descriptor (I4) or about interfaces (I3).
//!
//! Implemented now: numeric scalars (`i8`..`i64`, `u8`..`u64`, `f32`, `f64`),
//! `bool` and a `read` `Slice<scalar>` parameter (validated by the backend
//! thunk), a scalar `T?` and a `unit` result. The rest of the §2.15 set (
//! `Result<T, E>`, `@repr(public)` records) needs the boundary thunk and is
//! reported as **E5307** (not implemented) rather than accepted without its
//! inbound validation.
//!
//! Diagnostics (assigned by this increment, Phase 53 rev 8):
//! **E5301** `extern(public) let` (parser), **E5302** missing `@abi`,
//! **E5303** malformed `@abi`, **E5304** family not owned by the declaring
//! package, **E5305** duplicate public symbol, **E5306** `@abi` on a
//! declaration that is not `extern(public)`, **E5307** not implemented yet,
//! **E5308** outside the MVP boundary set.

use std::collections::{HashMap, HashSet};

use ast::{Attribute, AttributeArg, ConstValue, FnDecl, StructDecl};
use diag::Diagnostic;
use resolve::DefId;
use span::Span;

use crate::cx::TyCtx;
use crate::kind::{FloatTy, IntTy, TyId, TyKind, UintTy};
use crate::tables::TypeTables;

/// The (family, major) identity of a public declaration (§2.14).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct PublicIdentity {
    pub family: String,
    pub major: u64,
}

/// True when `family` is one or more `.`-separated segments, each matching
/// `[a-z][a-z0-9_]*` (§2.14 item 1).
pub fn family_is_well_formed(family: &str) -> bool {
    !family.is_empty()
        && family.split('.').all(|segment| {
            let mut chars = segment.chars();
            matches!(chars.next(), Some('a'..='z'))
                && chars.all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_'))
        })
}

/// The linker symbol of a public declaration (§2.14 item 4):
/// `tn_public.<family>.<major>.<name>`. A family segment has no `.` and a
/// name is an identifier, so the text is injective in (family, major, name);
/// it uses no `DefId`, path or package instance.
pub fn public_symbol(identity: &PublicIdentity, name: &str) -> String {
    format!("tn_public.{}.{}.{}", identity.family, identity.major, name)
}

/// What reading `@abi` found on a declaration.
pub enum AbiAttr {
    Absent,
    Valid(PublicIdentity, Span),
    Malformed(Span, String),
}

/// Reads `@abi("family", major = N)` (§2.14 items 1-3).
pub fn read_abi_attribute(attrs: &[Attribute]) -> AbiAttr {
    let mut found = attrs.iter().filter(|a| a.path.as_ref() == "abi");
    let Some(attr) = found.next() else {
        return AbiAttr::Absent;
    };
    if let Some(extra) = found.next() {
        return AbiAttr::Malformed(extra.span, "`@abi` appears more than once".to_string());
    }
    let shape =
        "`@abi` takes a family string and `major = N`, as in `@abi(\"acme.imaging\", major = 2)`";
    let [AttributeArg::Positional(ConstValue::Str(family)), AttributeArg::Named { name, value }] =
        attr.args.as_slice()
    else {
        return AbiAttr::Malformed(attr.span, shape.to_string());
    };
    if name.as_ref() != "major" {
        return AbiAttr::Malformed(attr.span, shape.to_string());
    }
    let major = match value {
        ConstValue::Int(n) => u64::try_from(*n).ok(),
        _ => None,
    };
    let Some(major) = major else {
        return AbiAttr::Malformed(
            attr.span,
            "`major` must be a non-negative integer literal".to_string(),
        );
    };
    if !family_is_well_formed(family) {
        return AbiAttr::Malformed(
            attr.span,
            format!(
                "`{family}` is not a family name: use `.`-separated segments matching \
                 `[a-z][a-z0-9_]*` (Phase 53 §2.14)"
            ),
        );
    }
    AbiAttr::Valid(
        PublicIdentity {
            family: family.clone(),
            major,
        },
        attr.span,
    )
}

/// True when the declaration carries `@symbol(...)`.
pub fn has_symbol_override(decl: &FnDecl) -> bool {
    decl.attributes.iter().any(|a| a.path.as_ref() == "symbol")
}

/// The linker symbol of a bodyful `extern(public)` function: the `@symbol`
/// override when present, else the derived symbol. A declaration whose `@abi`
/// is invalid keeps its source name (the diagnostic is the primary result).
pub fn link_symbol(decl: &FnDecl) -> String {
    if has_symbol_override(decl) {
        if let Ok(symbol) = crate::abi::symbol_of(decl) {
            return symbol;
        }
    }
    match read_abi_attribute(&decl.attributes) {
        AbiAttr::Valid(identity, _) => public_symbol(&identity, decl.name.as_ref()),
        _ => decl.name.to_string(),
    }
}

/// Every public declaration seen so far in one compilation, for the duplicate
/// rule of §2.14 items 4-5.
#[derive(Default)]
pub struct PublicRegistry {
    by_name: HashMap<(PublicIdentity, String), Span>,
    by_symbol: HashMap<(PublicIdentity, String), Span>,
}

impl PublicRegistry {
    fn register(
        &mut self,
        identity: &PublicIdentity,
        name: &str,
        symbol: &str,
        span: Span,
        errors: &mut Vec<Diagnostic>,
    ) {
        if self
            .by_name
            .insert((identity.clone(), name.to_string()), span)
            .is_some()
        {
            errors.push(
                Diagnostic::error(
                    "E5305",
                    format!(
                        "`{name}` is already a public declaration of family `{}` major {} \
                         (Phase 53 §2.14)",
                        identity.family, identity.major
                    ),
                )
                .with_primary(span, "duplicate public declaration"),
            );
            return;
        }
        if self
            .by_symbol
            .insert((identity.clone(), symbol.to_string()), span)
            .is_some()
        {
            errors.push(
                Diagnostic::error(
                    "E5305",
                    format!(
                        "the symbol `{symbol}` collides with another public symbol of family \
                         `{}` major {} (Phase 53 §2.14)",
                        identity.family, identity.major
                    ),
                )
                .with_primary(span, "colliding public symbol"),
            );
        }
    }
}

/// Validates one `@repr(public)` struct (§2.15): the wire layout is the C layout
/// of its fields in declaration order, so every field must be an integer or float
/// scalar of a fixed width and no attribute may change the layout. Returns true
/// when the record may be used at the boundary.
pub fn validate_public_record(
    cx: &TyCtx,
    declared: &HashSet<DefId>,
    fields: &[(symbol::Symbol, DefId, TyId)],
    decl: &StructDecl,
    errors: &mut Vec<Diagnostic>,
) -> bool {
    let mut ok = true;
    if !decl.generics.is_empty() {
        errors.push(
            Diagnostic::error(
                "E5308",
                "a generic struct cannot be `@repr(public)`: the boundary layout must be concrete                  (Phase 53 §2.15)",
            )
            .with_primary(decl.span, "generic public record"),
        );
        ok = false;
    }
    for attr in &decl.attributes {
        let layout_attr = attr.path.as_ref() == "align"
            || (attr.path.as_ref() == "repr"
                && attr.args.iter().any(|a| match a {
                    AttributeArg::Positional(ConstValue::Symbol(id)) => id.as_ref() != "public",
                    _ => true,
                }));
        if layout_attr {
            errors.push(
                Diagnostic::error(
                    "E5308",
                    "`@repr(public)` fixes the layout (declaration order, natural alignment);                      it cannot be combined with another layout attribute (Phase 53 §2.15)",
                )
                .with_primary(attr.span, "conflicting layout attribute"),
            );
            ok = false;
        }
    }
    if decl.fields.is_empty() {
        errors.push(
            Diagnostic::error(
                "E5308",
                "a `@repr(public)` struct needs at least one field (Phase 53 §2.15)",
            )
            .with_primary(decl.span, "empty public record"),
        );
        ok = false;
    }
    for (index, field) in decl.fields.iter().enumerate() {
        let Some((_, _, ty)) = fields.get(index) else {
            continue;
        };
        let (code, why) = match cx.kind(cx.resolve(*ty)) {
            TyKind::Int(IntTy::Isize) | TyKind::Uint(UintTy::Usize) => (
                "E5308",
                "`usize`/`isize` are not public types; write `u64`/`i64`",
            ),
            TyKind::Int(_) | TyKind::Uint(_) | TyKind::Float(FloatTy::F32 | FloatTy::F64) => {
                continue;
            }
            TyKind::Bool => continue,
            TyKind::Struct(def, _) | TyKind::Enum(def, _) if declared.contains(def) => continue,
            TyKind::Struct(_, _) => ("E5308", "a nested struct must itself be `@repr(public)`"),
            TyKind::Optional(_) | TyKind::Slice(_) => (
                "E5307",
                "an optional or slice field has no record projection yet",
            ),
            TyKind::OwnedSlice(_) => ("E5308", "an owned array is not a public boundary type"),
            TyKind::Error => continue,
            _ => ("E5308", "this field type is not a public boundary type"),
        };
        errors.push(
            Diagnostic::error(
                code,
                format!(
                    "field `{}` of `@repr(public)` struct `{}` is `{}`: {why} (Phase 53 §2.15)",
                    field.name,
                    decl.name,
                    cx.display(*ty)
                ),
            )
            .with_primary(field.span, "not a public record field"),
        );
        ok = false;
    }
    ok
}

/// Validates one `@repr(public)` enum (§2.15): a fieldless enum with an explicit
/// integer representation (`@repr(public, i32)`); the wire value is that integer
/// and only a declared discriminant is a valid inbound value.
pub fn validate_public_enum(
    decl: &ast::EnumDecl,
    has_int_repr: bool,
    errors: &mut Vec<Diagnostic>,
) -> bool {
    let mut ok = true;
    let mut fail = |span: Span, why: &str, label: &str| {
        errors.push(
            Diagnostic::error("E5308", format!("{why} (Phase 53 §2.15)")).with_primary(span, label),
        );
        ok = false;
    };
    if !decl.generics.is_empty() {
        fail(
            decl.span,
            "a generic enum cannot be `@repr(public)`: the boundary layout must be concrete",
            "generic public enum",
        );
    }
    if decl.variants.iter().any(|v| !v.payload.is_empty()) {
        fail(
            decl.span,
            "a `@repr(public)` enum must be fieldless: its wire form is one integer",
            "payload variant",
        );
    }
    if !has_int_repr {
        fail(
            decl.span,
            "a `@repr(public)` enum needs an explicit integer representation,              for example `@repr(public, i32)`",
            "missing integer representation",
        );
    }
    ok
}

enum Boundary {
    Supported,
    /// An interface whose methods are outside the closed set (E5309).
    BadInterface,
    /// Part of the §2.15 closed set, but its thunk is not implemented.
    NotYet,
    /// Not in the closed set (or excluded by the MVP).
    Outside,
}

/// Where a type appears in the signature; a read-only `Slice<T>` is accepted
/// only as a `read` parameter (the receiver does not own the memory, §2.15).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Site {
    ReadParam,
    WriteParam,
    Result,
}

fn classify(cx: &TyCtx, tables: &TypeTables, ty: TyId, site: Site) -> Boundary {
    match cx.kind(cx.resolve(ty)) {
        TyKind::Slice(elem) => {
            let elem = *elem;
            match site {
                Site::Result => Boundary::NotYet,
                // A `write` slice is a buffer the caller owns and the function
                // fills (Phase 53 rev 18); no ownership crosses the boundary.
                Site::ReadParam | Site::WriteParam => match cx.kind(cx.resolve(elem)) {
                    TyKind::Bool => Boundary::NotYet,
                    TyKind::Slice(_)
                    | TyKind::Optional(_)
                    | TyKind::Result(_, _)
                    | TyKind::Struct(_, _)
                    | TyKind::Enum(_, _)
                    | TyKind::Interface(_, _) => Boundary::NotYet,
                    _ => classify(cx, tables, elem, Site::Result),
                },
            }
        }
        TyKind::Int(IntTy::Isize) | TyKind::Uint(UintTy::Usize) => Boundary::Outside,
        // Phase 54 rev 17 (54-B1): the owned dynamic array is outside the public
        // boundary set; `Slice<scalar>` stays the only public slice form.
        TyKind::OwnedSlice(_) => Boundary::Outside,
        TyKind::Int(_) | TyKind::Uint(_) | TyKind::Float(FloatTy::F32 | FloatTy::F64) => {
            Boundary::Supported
        }
        TyKind::Bool => Boundary::Supported,
        TyKind::Optional(inner) => {
            let inner = *inner;
            if site == Site::WriteParam {
                return Boundary::Outside;
            }
            match cx.kind(cx.resolve(inner)) {
                TyKind::Optional(_) | TyKind::Slice(_) | TyKind::Result(_, _) => Boundary::NotYet,
                _ => classify(cx, tables, inner, Site::Result),
            }
        }
        TyKind::Result(ok, err) => {
            // A `Result` is one cell: written through the out-pointer (a result)
            // or read through a pointer (a `read` parameter).
            if site == Site::WriteParam {
                return Boundary::Outside;
            }
            for payload in [*ok, *err] {
                let flat = matches!(
                    cx.kind(cx.resolve(payload)),
                    TyKind::Unit
                        | TyKind::Bool
                        | TyKind::Int(_)
                        | TyKind::Uint(_)
                        | TyKind::Float(_)
                ) || matches!(
                    cx.kind(cx.resolve(payload)),
                    TyKind::Enum(d, _) | TyKind::Struct(d, _) if tables.public_records.contains(d)
                ) || matches!(
                    cx.kind(cx.resolve(payload)),
                    TyKind::Interface(d, _) if interface_is_public(cx, tables, *d)
                );
                if !flat {
                    return Boundary::NotYet;
                }
                if matches!(
                    cx.kind(cx.resolve(payload)),
                    TyKind::Int(IntTy::Isize) | TyKind::Uint(UintTy::Usize)
                ) {
                    return Boundary::Outside;
                }
            }
            Boundary::Supported
        }
        TyKind::Struct(def, _) | TyKind::Enum(def, _) => {
            // A `@repr(public)` record is a parameter (read) or a result; any
            // other struct has no boundary representation.
            if !tables.public_records.contains(def) || site == Site::WriteParam {
                Boundary::Outside
            } else {
                Boundary::Supported
            }
        }
        // Phase 53 section 2.18: an interface is returned by ownership (pinning);
        // as a parameter it is the borrowed form (I3b), and inside a cell it is
        // not implemented.
        TyKind::Interface(def, _) => {
            if interface_is_public(cx, tables, *def) {
                Boundary::Supported
            } else {
                Boundary::BadInterface
            }
        }
        // A public function pointer (section 2.19): its signature is validated where
        // the type is written.
        TyKind::Func(sig) if sig.abi == crate::kind::FunctionAbi::Public => Boundary::Supported,
        TyKind::Error => Boundary::Supported,
        _ => Boundary::Outside,
    }
}

/// True when interface `def` can be a public interface now (I3a): non-empty, no
/// super-interfaces, every method `read self`/`write self`, non-generic, with
/// scalar, `bool` and public-enum parameters and results only.
pub fn interface_is_public(cx: &TyCtx, tables: &TypeTables, def: DefId) -> bool {
    let Some(info) = tables.interfaces.get(&def) else {
        return false;
    };
    if info.methods.is_empty() || !info.supers.is_empty() {
        return false;
    }
    // A method type is anything the boundary accepts as a parameter or result
    // except a slice or an interface (also inside a cell).
    let plain = |ty: TyId| {
        fn no_view(cx: &TyCtx, ty: TyId) -> bool {
            match cx.kind(cx.resolve(ty)) {
                TyKind::Slice(_) | TyKind::Interface(_, _) => false,
                TyKind::Optional(inner) => no_view(cx, *inner),
                TyKind::Result(ok, err) => no_view(cx, *ok) && no_view(cx, *err),
                _ => true,
            }
        }
        no_view(cx, ty)
            && matches!(
                classify(cx, tables, ty, Site::ReadParam),
                Boundary::Supported
            )
    };
    info.methods.iter().all(|m| {
        m.recv_access.is_some()
            && m.sig.generics.is_empty()
            && m.sig
                .param_access
                .iter()
                .skip(1)
                .all(|a| !matches!(a, ast::Access::Write))
            && m.sig.params.iter().skip(1).all(|p| plain(*p))
            && (matches!(cx.kind(cx.resolve(m.sig.ret)), TyKind::Unit)
                || (plain(m.sig.ret)
                    && matches!(
                        classify(cx, tables, m.sig.ret, Site::Result),
                        Boundary::Supported
                    )))
    })
}

/// True when `ty` is, or holds as a cell payload, an interface.
fn holds_interface(cx: &TyCtx, ty: TyId) -> bool {
    match cx.kind(cx.resolve(ty)) {
        TyKind::Interface(_, _) => true,
        TyKind::Optional(inner) => holds_interface(cx, *inner),
        TyKind::Result(ok, err) => holds_interface(cx, *ok) || holds_interface(cx, *err),
        _ => false,
    }
}

/// Phase 53 section 2.19 item 1 (rev 31): a position of a public function pointer
/// signature. Scalars, `bool`, public enums and `unit` (a result) are the wire value
/// itself; a cell (`T?`, `Result`, a `@repr(public)` record) and a read-only or
/// output `Slice<scalar>` follow the rules of the same position of a public function
/// (section 2.15), projected at the call site. An interface or another function
/// pointer inside the signature is not implemented.
pub fn fnptr_position_error(
    cx: &TyCtx,
    tables: &TypeTables,
    ty: TyId,
    is_return: bool,
    access: Option<ast::Access>,
) -> Option<crate::abi::AbiReject> {
    let reject = |code: &'static str, message: String| crate::abi::AbiReject { code, message };
    let site = if is_return {
        Site::Result
    } else if access == Some(ast::Access::Write) {
        Site::WriteParam
    } else {
        Site::ReadParam
    };
    let in_pointer = |what: &str| {
        format!(
            "`{}` in a public function pointer signature: {what} (Phase 53 section 2.19)",
            cx.display(ty)
        )
    };
    match cx.kind(cx.resolve(ty)) {
        TyKind::Unit if is_return => None,
        TyKind::Bool | TyKind::Float(FloatTy::F32 | FloatTy::F64) => None,
        TyKind::Int(IntTy::Isize) | TyKind::Uint(UintTy::Usize) => Some(reject(
            "E5308",
            "`usize`/`isize` are not public types; write `u64`/`i64` (Phase 53 section 2.15)"
                .to_string(),
        )),
        TyKind::Int(_) | TyKind::Uint(_) => None,
        TyKind::Enum(e, _) if tables.public_records.contains(e) => None,
        TyKind::Interface(_, _) if is_return => Some(reject(
            "E5307",
            in_pointer("a returned interface is not implemented yet"),
        )),
        // Rev 32: a borrowed interface parameter follows the rules of a public
        // function's `read`/`write` interface parameter (section 2.18).
        TyKind::Interface(_, _) => match classify(cx, tables, ty, site) {
            Boundary::Supported => None,
            Boundary::BadInterface => Some(reject(
                "E5309",
                in_pointer("not a public interface (section 2.18)"),
            )),
            Boundary::NotYet | Boundary::Outside => Some(reject(
                "E5307",
                in_pointer("not implemented yet at this position"),
            )),
        },
        TyKind::Optional(_)
        | TyKind::Result(_, _)
        | TyKind::Struct(_, _)
        | TyKind::Enum(_, _)
        | TyKind::Slice(_) => {
            if holds_interface(cx, ty) {
                return Some(reject(
                    "E5307",
                    in_pointer("an interface inside a cell is not implemented yet"),
                ));
            }
            match classify(cx, tables, ty, site) {
                Boundary::Supported => None,
                Boundary::NotYet | Boundary::BadInterface => Some(reject(
                    "E5307",
                    in_pointer("not implemented yet at this position"),
                )),
                Boundary::Outside => Some(reject(
                    "E5308",
                    in_pointer("not a Public ABI boundary type at this position (section 2.15)"),
                )),
            }
        }
        TyKind::Error => None,
        _ => Some(reject(
            "E5308",
            format!(
                "`{}` is not a Public ABI boundary type (Phase 53 section 2.15)",
                cx.display(ty)
            ),
        )),
    }
}

/// Validates one `extern(public) function` (§2.14, §2.15, §2.11).
#[allow(clippy::too_many_arguments)]
pub fn validate_public_fn(
    cx: &TyCtx,
    tables: &TypeTables,
    decl: &FnDecl,
    params: &[TyId],
    ret: TyId,
    package: Option<&str>,
    registry: &mut PublicRegistry,
    errors: &mut Vec<Diagnostic>,
) {
    if !decl.generics.is_empty() {
        errors.push(
            Diagnostic::error(
                "E5308",
                "a generic function cannot be a public symbol: the MVP excludes direct \
                 generic public symbols (Phase 53 §1); declare a concrete wrapper",
            )
            .with_primary(decl.span, "generic `extern(public)` function"),
        );
        return;
    }
    for attr in &decl.attributes {
        if attr.path.as_ref() == "symbol" && crate::abi::symbol_of(decl).is_err() {
            errors.push(
                Diagnostic::error(
                    "E4902",
                    "`@symbol` expects exactly one non-empty string literal",
                )
                .with_primary(attr.span, "invalid `@symbol`"),
            );
        }
    }
    match read_abi_attribute(&decl.attributes) {
        AbiAttr::Absent => errors.push(
            Diagnostic::error(
                "E5302",
                "an `extern(public)` function requires `@abi(\"family\", major = N)` \
                 (Phase 53 §2.14); `export` is source visibility only",
            )
            .with_primary(decl.span, "missing `@abi`"),
        ),
        AbiAttr::Malformed(span, message) => {
            errors.push(Diagnostic::error("E5303", message).with_primary(span, "invalid `@abi`"));
        }
        AbiAttr::Valid(identity, attr_span) => {
            // §2.14 item 1: the first segment is the owning package's name. A
            // compilation no manifest owns has no package to compare with.
            // An import (no body) names a member of another package's library: the family
            // is the library's, not this package's (section 2.28).
            if let Some(package) = package.filter(|_| decl.has_body) {
                let owner = identity.family.split('.').next().unwrap_or_default();
                if owner != package {
                    errors.push(
                        Diagnostic::error(
                            "E5304",
                            format!(
                                concat!(
                                    "the family `{}` does not start with the declaring package ",
                                    "`{}`: a family belongs to its owning package (Phase 53 §2.14)"
                                ),
                                identity.family, package
                            ),
                        )
                        .with_primary(attr_span, "unowned family"),
                    );
                }
            }
            if decl.has_body {
                let symbol = link_symbol(decl);
                registry.register(&identity, decl.name.as_ref(), &symbol, decl.span, errors);
            }
        }
    }
    for (index, param) in decl.params.iter().enumerate() {
        if let Some(ty) = params.get(index).copied() {
            let site = if param.access == Some(ast::Access::Write) {
                Site::WriteParam
            } else {
                Site::ReadParam
            };
            if param.access == Some(ast::Access::Move) {
                if let TyKind::Interface(def, _) = cx.kind(cx.resolve(ty)) {
                    if !declares_release(cx, tables, *def) {
                        errors.push(
                            Diagnostic::error(
                                "E5312",
                                "an interface passed by `move` must declare \
                                 `function release(write self): void`: the library calls it \
                                 exactly once to hand the object back to its owner, because an \
                                 interface value has no deterministic drop in the language \
                                 (Phase 53 section 2.24)",
                            )
                            .with_primary(param.span, "`move` interface without `release`"),
                        );
                        continue;
                    }
                }
            }
            boundary_type(cx, tables, ty, param.span, site, errors);
        }
    }
    if !matches!(cx.kind(cx.resolve(ret)), TyKind::Unit) {
        let span = decl.ret.as_ref().map(|t| t.span).unwrap_or(decl.span);
        // Section 2.18 item 5 (E5310): a result that borrows an interface would outlive
        // the owner the caller no longer reaches; only an owned return crosses.
        if matches!(cx.kind(cx.resolve(ret)), TyKind::Interface(_, _))
            && matches!(
                decl.ret_access,
                Some(ast::Access::Read | ast::Access::Write)
            )
        {
            errors.push(
                Diagnostic::error(
                    "E5310",
                    "a public function cannot return a borrowed interface: the value would outlive its owner (Phase 53 section 2.18); return it by ownership",
                )
                .with_primary(span, "borrowed interface in a result position"),
            );
            return;
        }
        boundary_type(cx, tables, ret, span, Site::Result, errors);
    }
}

/// Phase 53 section 2.24: the contract of a `move`d interface. The interface
/// declares `release(self)` with no other parameter and no result; the host
/// implements it as the destructor of the object it hands over.
pub fn declares_release(cx: &TyCtx, tables: &TypeTables, iface: DefId) -> bool {
    tables.interfaces.get(&iface).is_some_and(|info| {
        info.methods.iter().any(|m| {
            m.name.as_ref() == "release"
                && m.sig.params.len() == 1
                && matches!(cx.kind(cx.resolve(m.sig.ret)), TyKind::Unit)
        })
    })
}

fn boundary_type(
    cx: &TyCtx,
    tables: &TypeTables,
    ty: TyId,
    span: Span,
    site: Site,
    errors: &mut Vec<Diagnostic>,
) {
    // A public function pointer in a public signature: its own signature is a
    // validated position (the type is `owned` by the declaration, so the generic
    // pointer-site check does not run for it).
    if let TyKind::Func(sig) = cx.kind(cx.resolve(ty)) {
        if sig.abi == crate::kind::FunctionAbi::Public {
            let positions = sig
                .params
                .iter()
                .enumerate()
                .map(|(i, p)| (*p, false, sig.param_access.get(i).copied()))
                .chain(std::iter::once((sig.ret, true, None)));
            for (p, is_return, access) in positions {
                if let Some(reject) = fnptr_position_error(cx, tables, p, is_return, access) {
                    errors.push(
                        Diagnostic::error(reject.code, reject.message)
                            .with_primary(span, "in this public function pointer"),
                    );
                }
            }
            return;
        }
    }
    match classify(cx, tables, ty, site) {
        Boundary::Supported => {}
        Boundary::BadInterface => errors.push(
            Diagnostic::error(
                "E5309",
                format!(
                    "`{}` cannot be a public interface (Phase 53 section 2.18): every method needs a `read self` or `write self` receiver, no generics and only scalar, `bool` or public-enum parameters and results; `extends` and an empty interface are not supported yet",
                    cx.display(ty)
                ),
            )
            .with_primary(span, "not a public interface"),
        ),
        Boundary::NotYet => errors.push(
            Diagnostic::error(
                "E5307",
                format!(
                    "`{}` belongs to the Public ABI boundary set but its projection is not \
                     implemented yet (Phase 53 §2.15); only scalars, `bool` and a `read` `Slice<scalar>` \
                     parameter are accepted now",
                    cx.display(ty)
                ),
            )
            .with_primary(span, "not implemented"),
        ),
        Boundary::Outside => errors.push(
            Diagnostic::error(
                "E5308",
                format!(
                    "`{}` is not a Public ABI boundary type (Phase 53 §2.15): `usize`/`isize`, \
                     `String`, mutable views, pointers, generic types and structs without                      `@repr(public)` are outside the MVP set",
                    cx.display(ty)
                ),
            )
            .with_primary(span, "not a public type"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn family_grammar_follows_the_spec() {
        assert!(family_is_well_formed("acme"));
        assert!(family_is_well_formed("acme.imaging"));
        assert!(family_is_well_formed("a1.b_2"));
        assert!(!family_is_well_formed(""));
        assert!(!family_is_well_formed("Acme"));
        assert!(!family_is_well_formed("acme..imaging"));
        assert!(!family_is_well_formed("acme."));
        assert!(!family_is_well_formed("1acme"));
        assert!(!family_is_well_formed("_acme"));
        assert!(!family_is_well_formed("acme-imaging"));
    }

    #[test]
    fn the_symbol_depends_only_on_family_major_and_name() {
        let identity = PublicIdentity {
            family: "acme.imaging".to_string(),
            major: 2,
        };
        assert_eq!(
            public_symbol(&identity, "decode"),
            "tn_public.acme.imaging.2.decode"
        );
        let other = PublicIdentity {
            major: 3,
            ..identity.clone()
        };
        assert_ne!(
            public_symbol(&identity, "decode"),
            public_symbol(&other, "decode")
        );
    }

    /// Phase 54 rev 17 (54-B1): the owned `[T]` is outside the public boundary
    /// set (E5308), while `Slice<scalar>` stays the public slice form.
    #[test]
    fn an_owned_slice_is_outside_the_public_boundary() {
        let mut cx = TyCtx::new();
        let elem = cx.i32_id();
        let owned = cx.mk(TyKind::OwnedSlice(elem));
        let view = cx.mk(TyKind::Slice(elem));
        let tables = TypeTables::default();
        assert!(matches!(
            classify(&cx, &tables, owned, Site::ReadParam),
            Boundary::Outside
        ));
        assert!(matches!(
            classify(&cx, &tables, owned, Site::Result),
            Boundary::Outside
        ));
        assert!(matches!(
            classify(&cx, &tables, view, Site::ReadParam),
            Boundary::Supported
        ));
    }
}
