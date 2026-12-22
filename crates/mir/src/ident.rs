//! Stable identity spellings shared by the cache keys and `--emit-mir`
//! (CR-mir-06 / CR-mir-07).
//!
//! A `DefId` or `TyId` is a session-local allocation index and must never
//! appear in a cache key or in the canonical MIR dump, so both consumers
//! render the same structural spelling here.

use resolve::{DefId, DefTable};
use ty::{GenericArgs, TyCtx, TyId, TyKind};

/// Source path of a definition via the `DefTable` parent chain
/// (e.g. `"pkg::mod::fn_name"`). Stable across edits elsewhere, unlike the
/// session-local `DefId` allocation index.
pub(crate) fn def_path(defs: &DefTable, def: DefId) -> String {
    let mut parts = Vec::new();
    let mut cur = Some(def);
    while let Some(d) = cur {
        let info = defs.get(d);
        parts.push(info.name.to_string());
        cur = info.parent;
    }
    parts.reverse();
    parts.join("::")
}

/// Body keys need the declaring module as well as the lexical parent chain:
/// functions in different modules can have the same name and signature.
pub(crate) fn body_path(defs: &DefTable, def: DefId) -> String {
    let path = def_path(defs, def);
    match defs.module_path(def) {
        Some(module) => format!("{module}::{path}"),
        None => path,
    }
}

/// Physical symbols of the top-level `let` globals (Phase 45 rev 20, A45-07): `tn_g_<name>`, and
/// `tn_g_<name>_<n>` (n = 2, 3, ...) for the n-th global of the same name in `DefId` order. A
/// symbol no longer changes when an unrelated declaration is inserted before it, unlike the
/// session-local `tn_g<DefId>` spelling.
pub fn global_symbol_table(defs: &DefTable) -> std::collections::HashMap<DefId, String> {
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut table = std::collections::HashMap::new();
    for index in 0..defs.len() {
        let def = DefId(index as u32);
        let info = defs.get(def);
        if !matches!(info.kind, resolve::DefKind::Global) {
            continue;
        }
        let name = info.name.to_string();
        let count = seen.entry(name.clone()).or_insert(0);
        *count += 1;
        let symbol = if *count == 1 {
            format!("tn_g_{name}")
        } else {
            format!("tn_g_{name}_{count}")
        };
        table.insert(def, symbol);
    }
    table
}

/// A structural, `TyId`-free spelling of `ty` for cache keys (CR-mir-06).
///
/// `TyCtx::display` is lossy for exactly the cases that matter here (it prints
/// every nominal type as `"struct"`/`"class"`/`"enum"`), so this walks the kind
/// and names nominal types by their qualified path. Exhaustive on purpose: a new
/// `TyKind` stops the build until it gets a stable spelling.
pub fn type_key(cx: &TyCtx, defs: &DefTable, ty: TyId) -> String {
    use ty::{FloatTy, IntTy, UintTy};
    let access = |a: ast::Access| match a {
        ast::Access::Read => "r",
        ast::Access::Write => "w",
        ast::Access::Move => "m",
    };
    match cx.kind(cx.resolve(ty)) {
        TyKind::QualifiedOutput(inner, mode) => {
            format!("output_{}_{}", access(*mode), type_key(cx, defs, *inner))
        }
        TyKind::Awaited(inner) => format!("awaited_{}", type_key(cx, defs, *inner)),
        TyKind::Bool => "bool".to_string(),
        TyKind::Int(i) => match i {
            IntTy::I8 => "i8",
            IntTy::I16 => "i16",
            IntTy::I32 => "i32",
            IntTy::I64 => "i64",
            IntTy::Isize => "isize",
        }
        .to_string(),
        TyKind::Uint(u) => match u {
            UintTy::U8 => "u8",
            UintTy::U16 => "u16",
            UintTy::U32 => "u32",
            UintTy::U64 => "u64",
            UintTy::Usize => "usize",
        }
        .to_string(),
        TyKind::Float(f) => match f {
            FloatTy::F32 => "f32",
            FloatTy::F64 => "f64",
        }
        .to_string(),
        TyKind::Char => "char".to_string(),
        TyKind::Str => "string".to_string(),
        TyKind::Unit => "void".to_string(),
        TyKind::Never => "never".to_string(),
        TyKind::Unknown => "unknown".to_string(),
        TyKind::Error => "error".to_string(),
        // No `Infer` survives a checked body (phase-03 postcondition); spelling
        // it without its index keeps the key stable if one ever leaks.
        TyKind::Infer(_) => "_".to_string(),
        TyKind::Param(d) => format!("param:{}", def_path(defs, *d)),
        TyKind::Distinct(d) => format!("distinct:{}", def_path(defs, *d)),
        TyKind::Struct(d, args) => nominal(cx, defs, "struct", *d, args),
        TyKind::Class(d, args) => nominal(cx, defs, "class", *d, args),
        TyKind::Enum(d, args) => nominal(cx, defs, "enum", *d, args),
        TyKind::Interface(d, args) => nominal(cx, defs, "interface", *d, args),
        TyKind::Ptr(inner) => format!("ptr<{}>", type_key(cx, defs, *inner)),
        TyKind::NonNull(inner) => format!("nonnull<{}>", type_key(cx, defs, *inner)),
        TyKind::Pinned(inner) => format!("pinned<{}>", type_key(cx, defs, *inner)),
        TyKind::AlignedPtr(inner, n) => {
            format!("alignedptr<{},{}>", type_key(cx, defs, *inner), n)
        }
        TyKind::TypeSet(elems) => format!(
            "typeset<{}>",
            elems
                .iter()
                .map(|e| type_key(cx, defs, *e))
                .collect::<Vec<_>>()
                .join(",")
        ),
        TyKind::RawColumn(inner) => format!("rawcolumn<{}>", type_key(cx, defs, *inner)),
        TyKind::Tuple(elems) => format!(
            "tuple<{}>",
            elems
                .iter()
                .map(|e| type_key(cx, defs, *e))
                .collect::<Vec<_>>()
                .join(",")
        ),
        TyKind::PackTuple { fixed, pack } => format!(
            "packtuple<{};{}>",
            fixed
                .iter()
                .map(|e| type_key(cx, defs, *e))
                .collect::<Vec<_>>()
                .join(","),
            pack.map_or_else(String::new, |p| type_key(cx, defs, p))
        ),
        TyKind::PackElement(inner, code) => {
            format!("pack{}<{}>", code, type_key(cx, defs, *inner))
        }
        TyKind::Array(inner, n) => format!(
            "array<{},{}>",
            type_key(cx, defs, *inner),
            const_key(cx, defs, n)
        ),
        TyKind::Slice(inner) => format!("slice<{}>", type_key(cx, defs, *inner)),
        TyKind::OwnedSlice(inner) => format!("ownedslice<{}>", type_key(cx, defs, *inner)),
        TyKind::Vector(inner, n) => format!("vec<{},{}>", type_key(cx, defs, *inner), n),
        TyKind::Matrix(inner, r, c) => {
            format!("mat<{},{},{}>", type_key(cx, defs, *inner), r, c)
        }
        TyKind::Simd(inner, n) => format!("simd<{},{}>", type_key(cx, defs, *inner), n),
        TyKind::Mask(n) => format!("mask<{n}>"),
        TyKind::Func(sig) => {
            let abi = match sig.abi {
                ty::FunctionAbi::Internal => "fn",
                ty::FunctionAbi::C => "extern(C)",
                ty::FunctionAbi::Native => "extern(native)",
                ty::FunctionAbi::Public => "extern(public)",
            };
            let params: Vec<String> = sig
                .params
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let tag = sig.param_access.get(i).map(|a| access(*a)).unwrap_or("r");
                    format!("{tag}:{}", type_key(cx, defs, *p))
                })
                .collect();
            format!(
                "{abi}({})->{}",
                params.join(","),
                type_key(cx, defs, sig.ret)
            )
        }
        TyKind::Optional(inner) => format!("optional<{}>", type_key(cx, defs, *inner)),
        TyKind::Result(ok, err) => format!(
            "result<{},{}>",
            type_key(cx, defs, *ok),
            type_key(cx, defs, *err)
        ),
        TyKind::Range(inner, inclusive) => format!(
            "range{}<{}>",
            if *inclusive { "=" } else { "" },
            type_key(cx, defs, *inner)
        ),
        TyKind::RangeFrom(inner) => format!("rangefrom<{}>", type_key(cx, defs, *inner)),
        TyKind::RangeTo(inner, inclusive) => format!(
            "rangeto{}<{}>",
            if *inclusive { "=" } else { "" },
            type_key(cx, defs, *inner)
        ),
        TyKind::RangeFull => "rangefull".to_string(),
    }
}

/// A nominal type: `tag:path` when it has no arguments, `tag:path<args>`
/// otherwise.
fn nominal(cx: &TyCtx, defs: &DefTable, tag: &str, def: DefId, args: &GenericArgs) -> String {
    let args = args_key(cx, defs, args);
    if args.is_empty() {
        format!("{tag}:{}", def_path(defs, def))
    } else {
        format!("{tag}:{}<{args}>", def_path(defs, def))
    }
}

pub(crate) fn args_key(cx: &TyCtx, defs: &DefTable, args: &GenericArgs) -> String {
    let types: Vec<String> = args
        .types()
        .iter()
        .map(|t| type_key(cx, defs, *t))
        .collect();
    let consts: Vec<String> = args.consts.iter().map(|c| const_key(cx, defs, c)).collect();
    match (types.is_empty(), consts.is_empty()) {
        (true, true) => String::new(),
        (false, true) => types.join(","),
        _ => format!("{};{}", types.join(","), consts.join(",")),
    }
}

/// A structural, `TyId`-free spelling of a const argument (CR-mir-06):
/// `SizeOf`/`AlignOf` carry a type, so they spell it structurally; a symbolic
/// parameter keeps the stable parameter id phase 54 assigns.
pub(crate) fn const_key(
    cx: &TyCtx,
    defs: &DefTable,
    term: &ty::const_generic::ConstTerm,
) -> String {
    use ty::const_generic::ConstTerm;
    match term {
        ConstTerm::Value(value) => format!("v{}", value.render()),
        ConstTerm::Param(p) => format!("p{p}"),
        ConstTerm::Add(a, b) => format!("({}+{})", const_key(cx, defs, a), const_key(cx, defs, b)),
        ConstTerm::Mul(a, b) => format!("({}*{})", const_key(cx, defs, a), const_key(cx, defs, b)),
        ConstTerm::SizeOf(t) => format!("sizeof<{}>", type_key(cx, defs, *t)),
        ConstTerm::AlignOf(t) => format!("alignof<{}>", type_key(cx, defs, *t)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Phase 54 rev 17 (54-B1): the owner and view spell distinct structural
    /// keys, so a generic instance over one can never alias an instance over the
    /// other.
    #[test]
    fn owned_slice_and_view_have_distinct_type_keys() {
        let mut cx = TyCtx::new();
        let elem = cx.i32_id();
        let owned = cx.mk(TyKind::OwnedSlice(elem));
        let view = cx.mk(TyKind::Slice(elem));
        let defs = DefTable::default();
        assert_eq!(type_key(&cx, &defs, owned), "ownedslice<i32>");
        assert_eq!(type_key(&cx, &defs, view), "slice<i32>");
        assert_ne!(type_key(&cx, &defs, owned), type_key(&cx, &defs, view));
    }
}
