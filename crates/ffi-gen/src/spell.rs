//! Target-specific C spelling for the v1 profiles (spec §3.8, §8.3).
//!
//! The only target-dependent spellings are the C integer aliases whose width
//! differs by profile (`c_long`/`c_ulong`); every other type has one spelling.
//! Spellings with a declaration name are built with the standard C declarator
//! rules so pointers-to-arrays parenthesize correctly.

use crate::ir::{CInt, FnPtrSig, TnType};
use ty::abi::TargetProfile;

/// The C spelling of a C integer alias for `target` (Table 3.8).
///
/// The alias is spelled as its concrete fixed-width type rather than the
/// ambiguous C keyword, so the emitted header is target-pinned and
/// self-contained. `c_long` therefore spells `int32_t` on MSVC (LLP64) and
/// `int64_t` on GNU (LP64).
pub fn c_int_spelling(alias: CInt, target: TargetProfile) -> &'static str {
    match alias {
        CInt::Char | CInt::SChar => "int8_t",
        CInt::UChar => "uint8_t",
        CInt::Short => "int16_t",
        CInt::UShort => "uint16_t",
        CInt::Int => "int32_t",
        CInt::UInt => "uint32_t",
        CInt::Long => match target {
            TargetProfile::WindowsMsvc | TargetProfile::WindowsGnu => "int32_t",
            TargetProfile::LinuxGnu | TargetProfile::LinuxMusl => "int64_t",
        },
        CInt::ULong => match target {
            TargetProfile::WindowsMsvc | TargetProfile::WindowsGnu => "uint32_t",
            TargetProfile::LinuxGnu | TargetProfile::LinuxMusl => "uint64_t",
        },
        CInt::LongLong => "int64_t",
        CInt::ULongLong => "uint64_t",
        CInt::SizeT => "size_t",
        CInt::PtrdiffT => "ptrdiff_t",
    }
}

/// The base (no declarator operators) C spelling of a leaf type.
fn base_spelling(ty: &TnType, target: TargetProfile) -> Option<String> {
    let s = match ty {
        TnType::Unit => "void",
        TnType::I8 => "int8_t",
        TnType::I16 => "int16_t",
        TnType::I32 => "int32_t",
        TnType::I64 => "int64_t",
        TnType::U8 => "uint8_t",
        TnType::U16 => "uint16_t",
        TnType::U32 => "uint32_t",
        TnType::U64 => "uint64_t",
        TnType::Isize => "intptr_t",
        TnType::Usize => "size_t",
        TnType::F32 => "float",
        TnType::F64 => "double",
        TnType::CInt(alias) => c_int_spelling(*alias, target),
        TnType::Named(name) => return Some(name.clone()),
        // A fieldless `@repr`-backed enum spells as its backing integer
        // (spec §6.3, §8.3); a function pointer has no base spelling.
        TnType::Enum(en) => return base_spelling(&en.repr, target),
        TnType::FnPtr(_) => return None,
        // The remaining shapes are position-ineligible and must never reach
        // emission; validation fails the run first. Return `None` so a logic
        // error surfaces as a missing declaration rather than a bad spelling.
        TnType::Bool
        | TnType::Char
        | TnType::Str
        | TnType::Ptr(_)
        | TnType::NonNull(_)
        | TnType::Slice(_)
        | TnType::OwnedSlice(_)
        | TnType::Array(_, _) => return None,
    };
    Some(s.to_string())
}

/// Renders the parameter list of a function-pointer type as abstract
/// declarators. Each parameter gets a placeholder name so nested function
/// pointers parenthesize unambiguously; C ignores parameter names in a
/// pointer-to-function type.
fn render_fn_ptr_params(sig: &FnPtrSig, target: TargetProfile) -> Option<String> {
    if sig.params.is_empty() {
        return Some("void".to_string());
    }
    let mut rendered = Vec::with_capacity(sig.params.len());
    for (index, param) in sig.params.iter().enumerate() {
        rendered.push(render_decl(param, &format!("a{index}"), target)?);
    }
    Some(rendered.join(", "))
}

/// True when a pointer to `ty` must parenthesize its declarator because `ty`
/// introduces a trailing array suffix (through any pointer chain).
fn pointer_needs_parens(ty: &TnType) -> bool {
    match ty {
        TnType::Array(_, _) => true,
        TnType::Ptr(inner) => pointer_needs_parens(inner),
        _ => false,
    }
}

fn declarator(ty: &TnType, acc: String, target: TargetProfile) -> Option<String> {
    match ty {
        TnType::Ptr(inner) => {
            let ptr = format!("*{acc}");
            let next = if pointer_needs_parens(inner) {
                format!("({ptr})")
            } else {
                ptr
            };
            declarator(inner, next, target)
        }
        TnType::Array(elem, len) => declarator(elem, format!("{acc}[{len}]"), target),
        // A function pointer nests its name inside the declarator:
        // `void (*name)(int32_t)`. A `Ptr<T>` around it has already folded its
        // `*` into `acc`, so `{acc}` places it correctly (`(**name)(…)`).
        TnType::FnPtr(sig) => {
            let ret = render_type(&sig.ret, target)?;
            let params = render_fn_ptr_params(sig, target)?;
            Some(format!("{ret} (*{acc})({params})"))
        }
        base => Some(format!("{} {}", base_spelling(base, target)?, acc)),
    }
}

/// Renders a full C function declaration `RET SYMBOL(OWN_PARAMS)`, correctly
/// composing a function-pointer return type as
/// `INNER (*SYMBOL(OWN_PARAMS))(FN_PARAMS)` (spec §8.3). `symbol` is the
/// already-resolved linker identifier.
pub fn render_function(
    ret: &TnType,
    symbol: &str,
    params: &[String],
    target: TargetProfile,
) -> Option<String> {
    let param_list = if params.is_empty() {
        "void".to_string()
    } else {
        params.join(", ")
    };
    match ret {
        TnType::FnPtr(sig) => {
            let inner_ret = render_type(&sig.ret, target)?;
            let fn_params = render_fn_ptr_params(sig, target)?;
            Some(format!(
                "{inner_ret} (*{symbol}({param_list}))({fn_params})"
            ))
        }
        _ => Some(format!(
            "{} {symbol}({param_list})",
            render_type(ret, target)?
        )),
    }
}

/// Renders a full C declaration `TYPE NAME` for a scalar, pointer, array, or
/// named record type. Returns `None` for a position-ineligible shape.
pub fn render_decl(ty: &TnType, name: &str, target: TargetProfile) -> Option<String> {
    let rendered = declarator(ty, name.to_string(), target)?;
    Some(rendered.trim_end().to_string())
}

/// Renders a C return/parameter type without a declaration name.
pub fn render_type(ty: &TnType, target: TargetProfile) -> Option<String> {
    render_decl(ty, "", target).map(|s| s.trim_end().to_string())
}

/// Reads the symbol override from the attributes, mirroring the 49A
/// `symbol_of` success case (the empty/malformed cases were rejected before
/// emission). Without `@symbol`, the symbol is the source name (spec §8.3).
///
/// SPEC-GAP: `ty::abi::symbol_of` iterates the attributes and takes the
/// **last** valid `@symbol("…")`, and the validator does not reject duplicate
/// `@symbol` attributes. To keep the emitted C identifier identical to the
/// resolved linker symbol, this mirrors that last-valid-wins behavior. A
/// dedicated duplicate-`@symbol` rejection (E4902/E4903) belongs in 49A; see
/// the fix report.
pub fn symbol_name(name: &str, attributes: &[crate::ir::Attribute]) -> String {
    let mut symbol = None;
    for attr in attributes {
        if let crate::ir::Attribute::Symbol(s) = attr {
            symbol = Some(s.clone());
        }
    }
    symbol.unwrap_or_else(|| name.to_string())
}
