//! Type text shared by the editor queries (Phase 56 rev 14).
//!
//! The checker's `TyCtx::display` is the compiler's short label: a nominal type
//! is named by its kind (`struct`, `class`, ...). An editor shows the type a
//! reader wrote instead, so the query layer uses this nominal-aware text in
//! hover, completion, inlay hints and signature help. Signature help may also
//! pass the call's generic substitution (Phase 56 rev 33) so a label shows the
//! instantiated types rather than the declared `T`.

use std::collections::HashMap;

use resolve::DefId;
use ty::{TyId, TyKind};

use crate::frontend::FrontendData;

/// A type as a reader writes it: nominal types are named from the definition
/// table and the wrappers a signature commonly uses recurse. Every other kind
/// delegates to the checker's display.
pub(crate) fn type_text(data: &FrontendData, ty: TyId) -> String {
    type_text_with(data, ty, &HashMap::new())
}

/// [`type_text`] with the call's generic substitution: a `TyKind::Param` that
/// the map names renders as the argument type (recursively).
pub(crate) fn type_text_with(
    data: &FrontendData,
    ty: TyId,
    substs: &HashMap<DefId, TyId>,
) -> String {
    type_text_inner(data, ty, substs, 0)
}

fn type_text_inner(
    data: &FrontendData,
    ty: TyId,
    substs: &HashMap<DefId, TyId>,
    depth: u32,
) -> String {
    let cx = &data.check.cx;
    if depth > 16 {
        return cx.display(ty);
    }
    if let TyKind::Param(definition) = cx.kind(cx.resolve(ty)) {
        if let Some(actual) = substs.get(definition) {
            return type_text_inner(data, *actual, substs, depth + 1);
        }
    }
    let display = |ty| type_text_inner(data, ty, substs, depth + 1);
    match cx.kind(cx.resolve(ty)) {
        TyKind::Struct(definition, args)
        | TyKind::Class(definition, args)
        | TyKind::Enum(definition, args)
        | TyKind::Interface(definition, args) => {
            let Some(name) = data
                .defs
                .try_get(*definition)
                .map(|def| def.name.to_string())
            else {
                return cx.display(ty);
            };
            if args.types.is_empty() {
                name
            } else {
                let arguments: Vec<String> = args.types.iter().map(|ty| display(*ty)).collect();
                format!("{name}<{}>", arguments.join(", "))
            }
        }
        TyKind::Distinct(definition) | TyKind::Param(definition) => data
            .defs
            .try_get(*definition)
            .map(|def| def.name.to_string())
            .unwrap_or_else(|| cx.display(ty)),
        TyKind::Optional(inner) => format!("{}?", display(*inner)),
        TyKind::Slice(inner) => format!("Slice<{}>", display(*inner)),
        TyKind::OwnedSlice(inner) => format!("[{}]", display(*inner)),
        TyKind::Array(inner, count) => format!("[{}; {count}]", display(*inner)),
        TyKind::Ptr(inner) => format!("Ptr<{}>", display(*inner)),
        TyKind::NonNull(inner) => format!("NonNull<{}>", display(*inner)),
        TyKind::Pinned(inner) => format!("Pinned<{}>", display(*inner)),
        TyKind::AlignedPtr(inner, align) => format!("AlignedPtr<{}, {align}>", display(*inner)),
        TyKind::RawColumn(inner) => format!("RawColumn<{}>", display(*inner)),
        TyKind::Tuple(elements) => {
            let parts: Vec<String> = elements.iter().map(|ty| display(*ty)).collect();
            format!("({})", parts.join(", "))
        }
        TyKind::Result(ok, error) => format!("Result<{}, {}>", display(*ok), display(*error)),
        TyKind::Func(signature) => {
            let parameters: Vec<String> = signature
                .params
                .iter()
                .zip(&signature.param_access)
                .map(|(ty, access)| {
                    let prefix = match access {
                        ast::Access::Read => "",
                        ast::Access::Write => "write ",
                        ast::Access::Move => "move ",
                    };
                    format!("{prefix}{}", display(*ty))
                })
                .collect();
            format!(
                "function({}) -> {}",
                parameters.join(", "),
                display(signature.ret)
            )
        }
        TyKind::Vector(inner, lanes) => format!("vec<{}, {lanes}>", display(*inner)),
        TyKind::Matrix(inner, rows, columns) => {
            format!("mat<{}, {rows}, {columns}>", display(*inner))
        }
        TyKind::Simd(inner, lanes) => format!("simd<{}, {lanes}>", display(*inner)),
        TyKind::Mask(lanes) => format!("mask<{lanes}>"),
        TyKind::Range(inner, inclusive) => {
            let name = if *inclusive {
                "RangeInclusive"
            } else {
                "Range"
            };
            format!("{name}<{}>", display(*inner))
        }
        TyKind::RangeFrom(inner) => format!("RangeFrom<{}>", display(*inner)),
        TyKind::RangeTo(inner, inclusive) => {
            let name = if *inclusive {
                "RangeToInclusive"
            } else {
                "RangeTo"
            };
            format!("{name}<{}>", display(*inner))
        }
        TyKind::RangeFull => "RangeFull".to_string(),
        TyKind::TypeSet(elements) => {
            let parts: Vec<String> = elements.iter().map(|ty| display(*ty)).collect();
            format!("TypeSet<{}>", parts.join(", "))
        }
        TyKind::PackTuple { fixed, pack } => {
            let mut parts: Vec<String> = fixed.iter().map(|ty| display(*ty)).collect();
            if let Some(pack) = pack {
                parts.push(format!("{}...", display(*pack)));
            }
            format!("({})", parts.join(", "))
        }
        TyKind::PackElement(inner, access) => {
            let prefix = match access {
                1 => "read ",
                2 => "write ",
                3 => "move ",
                _ => "",
            };
            format!("{prefix}{}", display(*inner))
        }
        TyKind::Unknown => "unknown".to_string(),
        _ => cx.display(ty),
    }
}
