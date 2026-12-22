use std::collections::HashSet;

use crate::cx::TyCtx;
use crate::kind::{FunctionAbi, TyId, TyKind};
use crate::tables::{CheckResult, StructInstance, TypeTables};
use ast::*;
use resolve::{DefId, DefTable};
use symbol::Symbol;

/// Finds the variant named `name` of enum `def`, in lexical declaration
/// order (G07 core). Returns the variant `DefId`, or `None` when the enum
/// declares no such variant. Shared by type checking, HIR lowering, and
/// both backends so the name-to-variant rule has one owner.
pub fn find_enum_variant(
    defs: &DefTable,
    tables: &TypeTables,
    def: DefId,
    name: &Symbol,
) -> Option<DefId> {
    tables.enum_variants.get(&def).and_then(|variants| {
        variants
            .iter()
            .copied()
            .find(|v| defs.get(*v).name == *name)
    })
}

/// The entries of a structured-variant pattern (`.V { f: p, … }`, phase-46
/// P46.2.u14) in the variant's declaration order. `fields` names `args` in source
/// order; a tuple pattern, or a name the variant does not declare, keeps source
/// order (the checker has already reported such a pattern).
pub fn payload_in_decl_order<'a, T>(
    tables: &TypeTables,
    variant: DefId,
    fields: Option<&[Symbol]>,
    args: &'a [T],
) -> Vec<&'a T> {
    let (Some(fields), Some(decl)) = (fields, tables.variant_field_names.get(&variant)) else {
        return args.iter().collect();
    };
    decl.iter()
        .filter_map(|name| {
            fields
                .iter()
                .position(|f| f == name)
                .and_then(|i| args.get(i))
        })
        .collect()
}

/// Runtime representation discriminant of `variant` within its enum: the
/// variant's explicit discriminant when one is declared (`A = 3`, Phase 46
/// §2 / design §7), else its lexical position in declaration order (G07 core),
/// falling back to the `Def.index` allocated by `resolve::define_enum`
/// (identical by construction).
pub fn enum_discriminant(defs: &DefTable, tables: &TypeTables, variant: DefId) -> i64 {
    if let Some(value) = tables.variant_discriminants.get(&variant) {
        return *value;
    }
    let def = defs.get(variant).parent;
    if let Some(def) = def {
        if let Some(variants) = tables.enum_variants.get(&def) {
            if let Some(index) = variants.iter().position(|v| *v == variant) {
                return index as i64;
            }
        }
    }
    defs.get(variant).index.unwrap_or(0) as i64
}

/// True when `ty` is an enum type, seeing through pack qualifiers.
pub(crate) fn is_enum_type(cx: &TyCtx, ty: TyId) -> bool {
    match cx.kind(cx.resolve(ty)).clone() {
        TyKind::PackElement(inner, _) => is_enum_type(cx, inner),
        TyKind::Enum(_, _) => true,
        _ => false,
    }
}

/// The variants of an enum type in lexical declaration order, or `None` when
/// `ty` is not an enum. Sees through pack qualifiers.
fn enum_variant_ids(cx: &TyCtx, tables: &TypeTables, ty: TyId) -> Option<Vec<DefId>> {
    let resolved = cx.resolve(ty);
    match cx.kind(resolved).clone() {
        TyKind::PackElement(inner, _) => enum_variant_ids(cx, tables, inner),
        TyKind::Enum(def, _) => Some(tables.enum_variants.get(&def).cloned().unwrap_or_default()),
        _ => None,
    }
}

/// The number of variants of an enum type in lexical declaration order (0 when
/// `ty` is not an enum). The count is independent of a generic enum's
/// `Substitution`.
pub fn enum_variant_count(cx: &TyCtx, tables: &TypeTables, ty: TyId) -> usize {
    enum_variant_ids(cx, tables, ty)
        .map(|variants| variants.len())
        .unwrap_or(0)
}

/// The zero-based lexical declaration-order index of the named variant of an
/// enum type, or `None` when `ty` is not an enum or declares no such variant.
/// This is the compile-time *meta* index; it is distinct from any runtime
/// representation discriminant (`@repr(u8)`), consistent with
/// [`enum_discriminant`].
pub fn enum_variant_index_of(
    cx: &TyCtx,
    tables: &TypeTables,
    defs: &DefTable,
    ty: TyId,
    name: &str,
) -> Option<usize> {
    enum_variant_ids(cx, tables, ty)?
        .iter()
        .position(|variant| defs.get(*variant).name.as_ref() == name)
}

/// Compile-time `TypeMeta<T>` queries (design Phase 35 §4).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MetaField {
    FieldCount,
    FieldName,
    FieldTypeName,
    GenericArgCount,
    InterfaceCount,
    InterfaceName,
    AttrCount,
    AttrName,
    AttrArgCount,
    AttrArgName,
    AttrArgValue,
    IsMovable,
    NeedsDrop,
    IsAddressSensitive,
    IsNonMovable,
    TypeGuid,
    HasAttr,
    AttrIndexOf,
    IsTriviallyRelocatable,
    TypeInfoFlags,
    IsCopyable,
    Size,
    Align,
    VariantCount,
    VariantIndexOf,
    /// Phase 47 (design §28): ownership of the value may cross an
    /// execution-worker/thread boundary.
    IsThreadTransferable,
    /// Phase 47 (design §28): a shared (`read`) reference to the value may be
    /// used concurrently across an execution-worker/thread boundary.
    IsThreadShareable,
    /// Phase 18 rev N (Phase 50 allocator): the value holds no pointer the collector
    /// would have to follow (`T.PointerFree`).
    IsPointerFree,
}

impl MetaField {
    pub fn code(self) -> u8 {
        match self {
            MetaField::FieldCount => 0,
            MetaField::FieldName => 1,
            MetaField::FieldTypeName => 2,
            MetaField::GenericArgCount => 3,
            MetaField::InterfaceCount => 4,
            MetaField::InterfaceName => 5,
            MetaField::AttrCount => 6,
            MetaField::AttrName => 7,
            MetaField::AttrArgCount => 8,
            MetaField::AttrArgName => 9,
            MetaField::AttrArgValue => 10,
            MetaField::IsMovable => 11,
            MetaField::NeedsDrop => 12,
            MetaField::IsAddressSensitive => 13,
            MetaField::IsNonMovable => 14,
            MetaField::TypeGuid => 15,
            MetaField::HasAttr => 16,
            MetaField::AttrIndexOf => 17,
            MetaField::IsTriviallyRelocatable => 18,
            MetaField::TypeInfoFlags => 19,
            MetaField::IsCopyable => 20,
            MetaField::Size => 21,
            MetaField::Align => 22,
            MetaField::VariantCount => 23,
            MetaField::VariantIndexOf => 24,
            MetaField::IsThreadTransferable => 25,
            MetaField::IsThreadShareable => 26,
            MetaField::IsPointerFree => 27,
        }
    }

    pub fn from_code(code: u8) -> Option<MetaField> {
        match code {
            0 => Some(MetaField::FieldCount),
            1 => Some(MetaField::FieldName),
            2 => Some(MetaField::FieldTypeName),
            3 => Some(MetaField::GenericArgCount),
            4 => Some(MetaField::InterfaceCount),
            5 => Some(MetaField::InterfaceName),
            6 => Some(MetaField::AttrCount),
            7 => Some(MetaField::AttrName),
            8 => Some(MetaField::AttrArgCount),
            9 => Some(MetaField::AttrArgName),
            10 => Some(MetaField::AttrArgValue),
            11 => Some(MetaField::IsMovable),
            12 => Some(MetaField::NeedsDrop),
            13 => Some(MetaField::IsAddressSensitive),
            14 => Some(MetaField::IsNonMovable),
            15 => Some(MetaField::TypeGuid),
            16 => Some(MetaField::HasAttr),
            17 => Some(MetaField::AttrIndexOf),
            18 => Some(MetaField::IsTriviallyRelocatable),
            19 => Some(MetaField::TypeInfoFlags),
            20 => Some(MetaField::IsCopyable),
            21 => Some(MetaField::Size),
            22 => Some(MetaField::Align),
            23 => Some(MetaField::VariantCount),
            24 => Some(MetaField::VariantIndexOf),
            25 => Some(MetaField::IsThreadTransferable),
            26 => Some(MetaField::IsThreadShareable),
            27 => Some(MetaField::IsPointerFree),
            _ => None,
        }
    }
}

/// The result type of a `TypeMeta` query.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MetaResult {
    Int,
    Str,
    Bool,
}

pub fn meta_field_result(field: MetaField) -> MetaResult {
    match field {
        MetaField::FieldName
        | MetaField::FieldTypeName
        | MetaField::InterfaceName
        | MetaField::AttrName
        | MetaField::AttrArgName
        | MetaField::AttrArgValue
        | MetaField::TypeGuid => MetaResult::Str,
        MetaField::IsMovable
        | MetaField::NeedsDrop
        | MetaField::IsAddressSensitive
        | MetaField::IsNonMovable
        | MetaField::HasAttr
        | MetaField::IsCopyable
        | MetaField::IsTriviallyRelocatable
        | MetaField::IsThreadTransferable
        | MetaField::IsThreadShareable
        | MetaField::IsPointerFree => MetaResult::Bool,
        MetaField::Size | MetaField::Align => MetaResult::Int,
        _ => MetaResult::Int,
    }
}

/// True when a `TypeMeta` query takes a constant string argument (a name).
pub fn meta_field_takes_str_arg(field: MetaField) -> bool {
    matches!(
        field,
        MetaField::HasAttr | MetaField::AttrIndexOf | MetaField::VariantIndexOf
    )
}

/// The value of one `TypeMeta` query (`T.field_count()`, `T.has_attr("x")`, …).
/// CR-ty-12: `ty` owns the evaluation so the backends only spell the result.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum MetaValue {
    /// A count, an index (`-1` when absent), a size, or the typeinfo flags.
    Int(i64),
    /// A property answer (`Is*`, `NeedsDrop`, `has_attr`).
    Bool(bool),
    /// A name or a guid (empty when absent).
    Str(String),
}

/// Evaluates the `TypeMeta` query `field` on `of`. `index`/`arg_index` select a
/// field, interface, attribute or attribute argument, `name` is the constant
/// string argument of `has_attr`/`attr_index_of`/`variant_index_of`, and
/// `layout` answers `(size, align)` for the backend's own layout (it records
/// the types it cannot lay out).
#[allow(clippy::too_many_arguments)]
pub fn evaluate_meta_field(
    cx: &TyCtx,
    tables: &TypeTables,
    defs: &DefTable,
    instances: &[StructInstance],
    layout: &dyn Fn(TyId) -> (u32, u32),
    of: TyId,
    field: MetaField,
    index: i64,
    arg_index: i64,
    name: &str,
) -> MetaValue {
    let at = index as usize;
    match field {
        MetaField::FieldCount => {
            MetaValue::Int(type_fields_of(cx, tables, instances, of).len() as i64)
        }
        MetaField::GenericArgCount => MetaValue::Int(type_generic_arg_count(cx, of) as i64),
        MetaField::InterfaceCount => {
            MetaValue::Int(type_interface_names_of(cx, tables, defs, of).len() as i64)
        }
        MetaField::FieldName => MetaValue::Str(
            type_fields_of(cx, tables, instances, of)
                .get(at)
                .map(|(name, _)| name.as_ref().to_string())
                .unwrap_or_default(),
        ),
        MetaField::FieldTypeName => MetaValue::Str(
            type_fields_of(cx, tables, instances, of)
                .get(at)
                .map(|(_, ty)| type_name(cx, defs, *ty))
                .unwrap_or_default(),
        ),
        MetaField::InterfaceName => MetaValue::Str(
            type_interface_names_of(cx, tables, defs, of)
                .get(at)
                .cloned()
                .unwrap_or_default(),
        ),
        MetaField::AttrCount => MetaValue::Int(type_attrs_of(cx, tables, of).len() as i64),
        MetaField::AttrName => MetaValue::Str(
            type_attrs_of(cx, tables, of)
                .get(at)
                .map(|(name, _)| name.clone())
                .unwrap_or_default(),
        ),
        MetaField::AttrArgCount => MetaValue::Int(
            type_attrs_of(cx, tables, of)
                .get(at)
                .map(|(_, args)| *args as i64)
                .unwrap_or(0),
        ),
        MetaField::AttrArgName | MetaField::AttrArgValue => MetaValue::Str(
            type_attr_args_of(cx, tables, of, at)
                .get(arg_index as usize)
                .map(|(arg, value)| {
                    if field == MetaField::AttrArgName {
                        arg.clone()
                    } else {
                        value.clone()
                    }
                })
                .unwrap_or_default(),
        ),
        MetaField::IsMovable
        | MetaField::NeedsDrop
        | MetaField::IsAddressSensitive
        | MetaField::IsNonMovable => {
            let props = type_properties_of(cx, tables, instances, of);
            MetaValue::Bool(match field {
                MetaField::IsMovable => props.movable,
                MetaField::NeedsDrop => props.needs_drop,
                MetaField::IsAddressSensitive => props.fixed_after_pin,
                _ => props.fixed_address,
            })
        }
        MetaField::TypeGuid => {
            MetaValue::Str(crate::layout::type_guid_of(cx, tables, of).unwrap_or_default())
        }
        MetaField::HasAttr => MetaValue::Bool(attr_index_of_of(cx, tables, of, name).is_some()),
        MetaField::AttrIndexOf => MetaValue::Int(
            attr_index_of_of(cx, tables, of, name)
                .map(|i| i as i64)
                .unwrap_or(-1),
        ),
        MetaField::IsTriviallyRelocatable => {
            MetaValue::Bool(derive_relocation_of(cx, tables, instances, of).trivially_relocatable)
        }
        MetaField::IsCopyable => MetaValue::Bool(type_copyable_of(cx, tables, instances, of)),
        MetaField::IsPointerFree => MetaValue::Bool(pointer_free_of(cx, tables, instances, of)),
        MetaField::IsThreadTransferable | MetaField::IsThreadShareable => {
            let tp = derive_thread_properties_of(cx, tables, instances, of);
            MetaValue::Bool(if field == MetaField::IsThreadTransferable {
                tp.transferable
            } else {
                tp.shareable
            })
        }
        MetaField::TypeInfoFlags => MetaValue::Int(typeinfo_flags_of(cx, tables, instances, of)),
        MetaField::Size | MetaField::Align => {
            let (size, align) = layout(of);
            MetaValue::Int(if field == MetaField::Align {
                align as i64
            } else {
                size as i64
            })
        }
        MetaField::VariantCount => MetaValue::Int(enum_variant_count(cx, tables, of) as i64),
        MetaField::VariantIndexOf => MetaValue::Int(
            enum_variant_index_of(cx, tables, defs, of, name)
                .map(|i| i as i64)
                .unwrap_or(-1),
        ),
    }
}

/// The `TypeMeta` query a **property-style** structural fact denotes
/// (`T.Copyable`, `T.Movable`, `T.Size`, …).
pub fn property_field_of(name: &str) -> Option<MetaField> {
    match name {
        "Copyable" => Some(MetaField::IsCopyable),
        "Movable" => Some(MetaField::IsMovable),
        "TriviallyRelocatable" => Some(MetaField::IsTriviallyRelocatable),
        "FixedAddress" => Some(MetaField::IsNonMovable),
        "FixedAfterPin" => Some(MetaField::IsAddressSensitive),
        "NeedsDrop" => Some(MetaField::NeedsDrop),
        "ThreadTransferable" => Some(MetaField::IsThreadTransferable),
        "ThreadShareable" => Some(MetaField::IsThreadShareable),
        "PointerFree" => Some(MetaField::IsPointerFree),
        "Size" => Some(MetaField::Size),
        "Align" => Some(MetaField::Align),
        _ => None,
    }
}

/// Structural `Copyable` derivation (design §37): can another logically valid
/// instance be created through the language's copy semantics?
pub fn type_copyable(check: &CheckResult, ty: TyId) -> bool {
    type_copyable_of(&check.cx, &check.tables, &check.struct_instances, ty)
}

/// As [`type_copyable`], but from the raw parts (usable during checking).
pub fn type_copyable_of(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    ty: TyId,
) -> bool {
    let resolved = cx.resolve(ty);
    match cx.kind(resolved).clone() {
        // The concrete output may own a task or other move-only value.
        TyKind::QualifiedOutput(_, _) | TyKind::Awaited(_) => false,
        TyKind::PackElement(inner, _) => type_copyable_of(cx, tables, instances, inner),
        TyKind::Bool
        | TyKind::Int(_)
        | TyKind::Uint(_)
        | TyKind::Float(_)
        | TyKind::Char
        | TyKind::Unit
        | TyKind::Never
        | TyKind::Vector(_, _)
        | TyKind::Matrix(_, _, _)
        | TyKind::Simd(_, _)
        | TyKind::Mask(_) => true,
        // An `extern(ABI)` function pointer (`C`/`Native`) is a plain
        // non-owning machine pointer and is `Copyable` (D6; Phase 49 §2.6). A
        // closure (`FunctionAbi::Internal`) owns its captured environment and
        // is moved, not copied, in v1 (Phase 09 §5.3 `Func -> false`). The
        // finer D6 rule ("`Copyable` only when every capture is `Copyable` and
        // nothing needs drop") is not expressible here: `FnSig` carries no
        // capture types, so the closure arm is the v1 blanket answer.
        TyKind::Func(f) => f.abi != FunctionAbi::Internal,
        // Phase 54 rev 17 (54-B1): neither the owner nor the view is `Copyable`
        // in this slice. A copy of the owner would duplicate the buffer; the
        // view stays move-only until the E5410 alias model (G12-G14) lands.
        TyKind::Slice(_) | TyKind::OwnedSlice(_) => false,
        TyKind::Array(inner, _)
        | TyKind::Range(inner, _)
        | TyKind::RangeTo(inner, _)
        | TyKind::RangeFrom(inner) => type_copyable_of(cx, tables, instances, inner),
        TyKind::Optional(inner) => type_copyable_of(cx, tables, instances, inner),
        TyKind::Result(ok, err) => {
            type_copyable_of(cx, tables, instances, ok)
                && type_copyable_of(cx, tables, instances, err)
        }
        TyKind::Tuple(elems) => elems
            .iter()
            .all(|e| type_copyable_of(cx, tables, instances, *e)),
        TyKind::PackTuple { fixed, pack } => {
            fixed
                .iter()
                .all(|e| type_copyable_of(cx, tables, instances, *e))
                && pack
                    .map(|p| type_copyable_of(cx, tables, instances, p))
                    .unwrap_or(true)
        }
        TyKind::Struct(def, _) => {
            // Phase 50 I4 (P50-07-R4): a type with a declared destructor is not
            // `Copyable` — a language copy would duplicate the drop obligation
            // (the design's `Copyable = false, NeedsDrop = true` shape).
            !type_attr_present(tables, def, "fixed_address")
                && !tables.destructors.contains_key(&def)
                && type_fields_of(cx, tables, instances, resolved)
                    .iter()
                    .all(|(_, f)| type_copyable_of(cx, tables, instances, *f))
        }
        TyKind::Distinct(def) => match tables.distinct_base.get(&def) {
            Some(base) => type_copyable_of(cx, tables, instances, *base),
            None => false,
        },
        // An enum is `Copyable` when every payload of every variant is (the payload walk
        // `needs_drop_of` uses), so a `string` or class payload makes the enum non-`Copyable`.
        TyKind::Enum(def, substs) => {
            crate::layout::enum_payload_tys(tables, cx, def, &substs)
                .iter()
                .flatten()
                .all(|field| type_copyable_of(cx, tables, instances, *field))
        }
        // S17 (2026-11-12): `string` is an immutable handle to a buffer the
        // allocator owns and never frees per value (Phase 16: `tn_dealloc` is a
        // nop), so a copy is a second handle - the same argument Phase 25 §5.1
        // makes for a class handle (S14). It needs no drop, which is why the
        // `Copyable = false, NeedsDrop = true` shape of P50-07-R4 no longer
        // applies to it: `string` is `Copyable = true, NeedsDrop = false`.
        TyKind::Str => true,
        // Class handles are reference values; a second handle costs nothing,
        // the object is shared and the collector owns it, which is why Phase 25
        // §5.1 says assignment/parameter passing **copies** the handle (S14).
        // Interfaces are fat pointers and keep moving: a borrowed one is a pair
        // the caller owns, and a `move`d one transfers the pair (Phase 53).
        TyKind::Class(_, _) => true,
        TyKind::Interface(_, _) => false,
        // A pinned handle is consumed by `unpin`, so it is not `Copyable`.
        TyKind::Pinned(_) => false,
        // A `TypeSet<…>` value is a slice of `TypeId`s; it is trivially copyable.
        TyKind::TypeSet(_) => true,
        // A `RawColumn<T>` value is a heap slice handle.
        TyKind::RawColumn(_) => true,
        // A52-12 (Phase 52 rev 4): an `unknown` value owns its box (the payload and the
        // descriptor pair), so it is moved, never copied: `needs_drop_of(Unknown)` is true and
        // `Copyable` follows the law `Copyable => !NeedsDrop`. The wildcard arm used to answer
        // `true`, so `take(a); take(a);` with `move x: unknown` compiled.
        TyKind::Unknown => false,
        _ => true,
    }
}

/// Evaluates a compiler-known structural property of a concrete type
/// (Phase 42, Layer A). Returns `None` for a still-generic/unresolved operand
/// or a non-boolean property.
pub fn property_of(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    ty: TyId,
    name: &str,
) -> Option<bool> {
    let resolved = cx.resolve(ty);
    if matches!(
        cx.kind(resolved),
        TyKind::Awaited(_) | TyKind::Param(_) | TyKind::Infer(_) | TyKind::Unknown | TyKind::Error
    ) {
        return None;
    }
    let reloc = derive_relocation_of(cx, tables, instances, resolved);
    Some(match name {
        "Copyable" => type_copyable_of(cx, tables, instances, resolved),
        "Movable" => reloc.movable,
        "TriviallyRelocatable" => reloc.trivially_relocatable,
        "NeedsDrop" => reloc.needs_drop,
        "FixedAddress" => type_properties_of(cx, tables, instances, resolved).fixed_address,
        "FixedAfterPin" => type_properties_of(cx, tables, instances, resolved).fixed_after_pin,
        "ThreadTransferable" => {
            derive_thread_properties_of(cx, tables, instances, resolved).transferable
        }
        "ThreadShareable" => derive_thread_properties_of(cx, tables, instances, resolved).shareable,
        "PointerFree" => pointer_free_of(cx, tables, instances, resolved),
        _ => return None,
    })
}

/// The `TypeMeta` query a builtin name denotes, if any.
pub fn meta_field_of(name: &str) -> Option<MetaField> {
    match name {
        "field_count" => Some(MetaField::FieldCount),
        "field_name" => Some(MetaField::FieldName),
        "field_type_name" => Some(MetaField::FieldTypeName),
        "generic_arg_count" => Some(MetaField::GenericArgCount),
        "interface_count" => Some(MetaField::InterfaceCount),
        "interface_name" => Some(MetaField::InterfaceName),
        "attr_count" => Some(MetaField::AttrCount),
        "attr_name" => Some(MetaField::AttrName),
        "attr_arg_count" => Some(MetaField::AttrArgCount),
        "attr_arg_name" => Some(MetaField::AttrArgName),
        "attr_arg_value" => Some(MetaField::AttrArgValue),
        "is_movable" => Some(MetaField::IsMovable),
        "needs_drop" => Some(MetaField::NeedsDrop),
        "type_guid" => Some(MetaField::TypeGuid),
        "has_attr" => Some(MetaField::HasAttr),
        "attr_index_of" => Some(MetaField::AttrIndexOf),
        "is_trivially_relocatable" => Some(MetaField::IsTriviallyRelocatable),
        "typeinfo_flags" => Some(MetaField::TypeInfoFlags),
        "variant_count" => Some(MetaField::VariantCount),
        "variant_index_of" => Some(MetaField::VariantIndexOf),
        _ => None,
    }
}

/// True when a `TypeMeta` query takes a constant integer index argument.
pub fn meta_field_is_indexed(field: MetaField) -> bool {
    matches!(
        field,
        MetaField::FieldName
            | MetaField::FieldTypeName
            | MetaField::InterfaceName
            | MetaField::AttrName
            | MetaField::AttrArgCount
            | MetaField::AttrArgName
            | MetaField::AttrArgValue
    )
}

/// True when a `TypeMeta` query takes *two* constant integer indices
/// (attribute index, argument index).
pub fn meta_field_is_two_indexed(field: MetaField) -> bool {
    matches!(field, MetaField::AttrArgName | MetaField::AttrArgValue)
}

/// Renders a structured attribute value for compile-time introspection.
pub fn render_const_value(value: &ConstValue) -> String {
    match value {
        ConstValue::Bool(b) => b.to_string(),
        ConstValue::Int(v) => v.to_string(),
        ConstValue::Float(v) => v.to_string(),
        ConstValue::Str(s) => s.clone(),
        ConstValue::Symbol(s) => s.as_ref().to_string(),
        ConstValue::Type(t) => render_type_ref(t),
    }
}

/// A minimal syntactic rendering of a type argument (no name resolution).
fn render_type_ref(ty: &TypeRef) -> String {
    match &ty.kind {
        TypeRefKind::Path { segments } => segments
            .iter()
            .map(|segment| {
                if segment.args.is_empty() {
                    segment.name.as_ref().to_string()
                } else {
                    let args: Vec<String> = segment.args.iter().map(render_type_ref).collect();
                    format!("{}<{}>", segment.name, args.join(", "))
                }
            })
            .collect::<Vec<_>>()
            .join("."),
        TypeRefKind::Const(c) => match &c.name {
            Some(name) => name.to_string(),
            None => c.value.to_string(),
        },
        TypeRefKind::Access { access, ty } => {
            let prefix = match access {
                Access::Read => "read ",
                Access::Write => "write ",
                Access::Move => "move ",
            };
            format!("{prefix}{}", render_type_ref(ty))
        }
        TypeRefKind::Tuple(elems) => {
            let parts: Vec<String> = elems.iter().map(render_type_ref).collect();
            format!("({})", parts.join(", "))
        }
        TypeRefKind::Array { elem, len } => {
            format!("[{}; {}]", render_type_ref(elem), len.value)
        }
        TypeRefKind::Slice(elem) => format!("[{}]", render_type_ref(elem)),
        TypeRefKind::Optional(inner) => format!("{}?", render_type_ref(inner)),
        _ => String::new(),
    }
}

/// Compile-time `(name, rendered value)` list of an attribute's arguments.
pub fn type_attr_args(check: &CheckResult, ty: TyId, attr_index: usize) -> Vec<(String, String)> {
    type_attr_args_of(&check.cx, &check.tables, ty, attr_index)
}

/// As [`type_attr_args`], but from the raw parts (usable during codegen).
pub fn type_attr_args_of(
    cx: &TyCtx,
    tables: &TypeTables,
    ty: TyId,
    attr_index: usize,
) -> Vec<(String, String)> {
    let resolved = cx.resolve(ty);
    let def = match cx.kind(resolved).clone() {
        TyKind::PackElement(inner, _) => return type_attr_args_of(cx, tables, inner, attr_index),
        TyKind::Struct(d, _) | TyKind::Class(d, _) | TyKind::Enum(d, _) => d,
        _ => return Vec::new(),
    };
    tables
        .type_attrs
        .get(&def)
        .and_then(|attrs| attrs.get(attr_index))
        .map(|attr| {
            attr.args
                .iter()
                .map(|arg| match arg {
                    AttributeArg::Positional(value) => (String::new(), render_const_value(value)),
                    AttributeArg::Named { name, value } => {
                        (name.as_ref().to_string(), render_const_value(value))
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Derived compile-time type properties (Phase 36).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TypeProperties {
    pub movable: bool,
    pub needs_drop: bool,
    pub fixed_after_pin: bool,
    pub fixed_address: bool,
}

impl Default for TypeProperties {
    fn default() -> Self {
        TypeProperties {
            movable: true,
            needs_drop: false,
            fixed_after_pin: false,
            fixed_address: false,
        }
    }
}

/// The nominal definition behind a type, seeing through pack qualifiers.
pub(crate) fn type_def(cx: &TyCtx, ty: TyId) -> Option<DefId> {
    match cx.kind(cx.resolve(ty)).clone() {
        TyKind::PackElement(inner, _) => type_def(cx, inner),
        TyKind::Struct(d, _) | TyKind::Class(d, _) | TyKind::Enum(d, _) | TyKind::Distinct(d) => {
            Some(d)
        }
        _ => None,
    }
}

/// Derives the Phase 36 properties of a type from its attributes.
pub fn type_properties(check: &CheckResult, ty: TyId) -> TypeProperties {
    type_properties_of(&check.cx, &check.tables, &check.struct_instances, ty)
}

/// As [`type_properties`], but from the raw parts (usable during checking).
pub fn type_properties_of(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    ty: TyId,
) -> TypeProperties {
    let reloc = derive_relocation_of(cx, tables, instances, ty);
    TypeProperties {
        movable: reloc.movable,
        needs_drop: reloc.needs_drop,
        // CR-ty-09: both attributes are transitive through inline components —
        // the same walk `const_::fixed_address_of` (Phase 45) and its parallel
        // `fixed_after_pin_of` (Phase 36 §5) use. Own-attribute-only answers
        // made `Holder { f: FixedThing }` report `FixedAddress = false` while
        // relocation (transitive) reported `Movable = false` for the same type.
        fixed_after_pin: crate::const_::fixed_after_pin_of(cx, tables, instances, ty),
        fixed_address: crate::const_::fixed_address_of(cx, tables, instances, ty),
    }
}

/// Derived thread properties (Phase 47 increment A, design §§28–29): whether
/// ownership of a value may cross an execution-worker/thread boundary
/// (`transferable`) and whether a shared (`read`) reference to it may be used
/// concurrently across such a boundary (`shareable`). Orthogonal to
/// relocation (`Movable`/`TriviallyRelocatable`/`NeedsDrop`) and to lifetime
/// strategy (`Owned`/`Region`/`Traced`/ARC), which never imply thread safety
/// (design §§30–31).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ThreadProperties {
    pub transferable: bool,
    pub shareable: bool,
}

impl Default for ThreadProperties {
    fn default() -> Self {
        ThreadProperties {
            transferable: true,
            shareable: true,
        }
    }
}

impl ThreadProperties {
    fn both(transferable: bool, shareable: bool) -> Self {
        ThreadProperties {
            transferable,
            shareable,
        }
    }
}

/// The derived thread properties of a type (Phase 47 increment A).
pub fn derive_thread_properties(check: &CheckResult, ty: TyId) -> ThreadProperties {
    derive_thread_properties_of(&check.cx, &check.tables, &check.struct_instances, ty)
}

/// As [`derive_thread_properties`], but from the raw parts (usable during
/// checking/codegen).
pub fn derive_thread_properties_of(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    ty: TyId,
) -> ThreadProperties {
    let mut visited: Vec<DefId> = Vec::new();
    derive_thread_inner(cx, tables, instances, ty, &mut visited)
}

/// A value is transferable/shareable only when every component is.
fn combine_thread(parts: &[ThreadProperties]) -> ThreadProperties {
    ThreadProperties {
        transferable: parts.iter().all(|p| p.transferable),
        shareable: parts.iter().all(|p| p.shareable),
    }
}

fn derive_thread_inner(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    ty: TyId,
    visited: &mut Vec<DefId>,
) -> ThreadProperties {
    let resolved = cx.resolve(ty);
    let recurse = |ty: TyId, visited: &mut Vec<DefId>| {
        derive_thread_inner(cx, tables, instances, ty, visited)
    };
    match cx.kind(resolved).clone() {
        TyKind::PackElement(inner, _) => recurse(inner, visited),
        // `@thread_bound`: a value tied to one execution context (UI handle,
        // COM apartment object, OpenGL context, TLS-dependent object). Neither
        // its ownership nor a shared reference may cross a thread boundary
        // unless it is wrapped safely (design §29). NOTE: `type_attrs` records
        // attributes for `struct` declarations today; `enum`/`class`/`distinct`
        // thread-bound recording is a recorded Phase-47 boundary (see §13).
        // (That recording gap was the increment-A sub-deferral; `type_attrs` now
        // covers every nominal declaration.)
        TyKind::Struct(def, _)
        | TyKind::Enum(def, _)
        | TyKind::Class(def, _)
        | TyKind::Distinct(def)
            if type_attr_present(tables, def, "thread_bound") =>
        {
            ThreadProperties::both(false, false)
        }
        // Scalars and immutable value leaves are inherently safe to transfer
        // and to read concurrently.
        TyKind::Bool
        | TyKind::Int(_)
        | TyKind::Uint(_)
        | TyKind::Float(_)
        | TyKind::Char
        | TyKind::Unit
        | TyKind::Never
        | TyKind::Str
        | TyKind::TypeSet(_)
        | TyKind::Mask(_) => ThreadProperties::default(),
        TyKind::Array(inner, _)
        | TyKind::Slice(inner)
        | TyKind::OwnedSlice(inner)
        | TyKind::Range(inner, _)
        | TyKind::RangeTo(inner, _)
        | TyKind::RangeFrom(inner)
        | TyKind::Optional(inner)
        | TyKind::Vector(inner, _)
        | TyKind::Simd(inner, _)
        | TyKind::Matrix(inner, _, _)
        | TyKind::Pinned(inner) => recurse(inner, visited),
        TyKind::RangeFull => ThreadProperties::default(),
        TyKind::Result(ok, err) => {
            let a = recurse(ok, visited);
            let b = recurse(err, visited);
            combine_thread(&[a, b])
        }
        TyKind::Tuple(elems)
        | TyKind::PackTuple {
            fixed: elems,
            pack: None,
        } => {
            let infos: Vec<ThreadProperties> = elems.iter().map(|e| recurse(*e, visited)).collect();
            combine_thread(&infos)
        }
        TyKind::PackTuple {
            fixed,
            pack: Some(pack),
        } => {
            let mut infos: Vec<ThreadProperties> =
                fixed.iter().map(|e| recurse(*e, visited)).collect();
            infos.push(recurse(pack, visited));
            combine_thread(&infos)
        }
        // `@thread_safe` (Phase 47 §19; the positive analogue of `@thread_bound`, and what
        // Phase 50's P50-07-R3 needs for `Arc`/`ArcWeak`): the library asserts that the
        // declaration's own storage is internally synchronized — `Arc`'s atomic control
        // block behind a raw handle is the case that motivated it — so the type's own
        // fields do not participate. It is transferable and shareable exactly when every
        // type argument is *both*, which is §5.4's normative `Arc<T>`/`ArcWeak<T>`
        // condition expressed once for any shared handle. A declaration carrying both this
        // and `@thread_bound` resolves to the negative (that arm is matched first); the
        // contradiction is not diagnosed in v1.
        TyKind::Struct(def, args) | TyKind::Enum(def, args) | TyKind::Class(def, args)
            if type_attr_present(tables, def, "thread_safe") =>
        {
            let parts: Vec<ThreadProperties> = args
                .types()
                .iter()
                .map(|arg| recurse(*arg, visited))
                .collect();
            let all = combine_thread(&parts);
            let both = all.transferable && all.shareable;
            ThreadProperties::both(both, both)
        }
        TyKind::Distinct(def) if type_attr_present(tables, def, "thread_safe") => {
            ThreadProperties::default()
        }
        // `@thread_follows` (Phase 47 §3, rev 59): the declaration's own fields
        // leave the derivation and each property follows the *corresponding*
        // property of the declaration's type arguments — `ThreadTransferable(D)`
        // holds iff every type argument is transferable, `ThreadShareable(D)` iff
        // every type argument is shareable (the all-arguments rule; vacuous for a
        // declaration with no type argument). Unlike `@thread_safe` the two
        // properties need not agree: Phase 50's `UniquePtr<T>` (§5.2/P50.5.2.4) is
        // the first user and must be transferable iff `T` is and shareable iff `T`
        // is, in both directions — the structural derivation read its
        // `NonNull<T>` field as transferable-but-not-shareable and discarded `T`.
        TyKind::Struct(def, args) | TyKind::Enum(def, args) | TyKind::Class(def, args)
            if type_attr_present(tables, def, "thread_follows") =>
        {
            let parts: Vec<ThreadProperties> = args
                .types()
                .iter()
                .map(|arg| recurse(*arg, visited))
                .collect();
            combine_thread(&parts)
        }
        TyKind::Struct(def, substs) | TyKind::Enum(def, substs) => {
            if visited.contains(&def) {
                return ThreadProperties::default();
            }
            visited.push(def);
            let field_tys: Vec<TyId> = if matches!(cx.kind(resolved), TyKind::Enum(_, _)) {
                crate::layout::enum_payload_tys(tables, cx, def, &substs)
                    .into_iter()
                    .flatten()
                    .collect()
            } else {
                type_fields_of(cx, tables, instances, resolved)
                    .into_iter()
                    .map(|(_, field)| field)
                    .collect()
            };
            let infos: Vec<ThreadProperties> = field_tys
                .iter()
                .map(|field| recurse(*field, visited))
                .collect();
            visited.pop();
            combine_thread(&infos)
        }
        // A `distinct` type is ABI-equal to its base (unless thread-bound,
        // handled above).
        TyKind::Distinct(def) => match tables.distinct_base.get(&def) {
            Some(base) => recurse(*base, visited),
            None => ThreadProperties::default(),
        },
        // Managed/reference/closure/raw handles: ownership may move between
        // workers (the GC is thread-safe and non-moving), but sharing the
        // pointee concurrently is not guaranteed data-race-free —
        // "GC/ARC/Owned/Region do not imply thread safety" (design §31), and
        // raw/opaque handles carry no declared thread contract (design §10).
        TyKind::Class(_, _)
        | TyKind::Interface(_, _)
        | TyKind::Func(_)
        | TyKind::Ptr(_)
        | TyKind::NonNull(_)
        | TyKind::AlignedPtr(_, _)
        | TyKind::RawColumn(_) => ThreadProperties::both(true, false),
        // Unresolved/generic operands: conservatively not thread-safe. Callers
        // that need the generic case substituted query after monomorphization
        // (`property_of` returns `None` for these before reaching this point).
        TyKind::QualifiedOutput(_, _)
        | TyKind::Awaited(_)
        | TyKind::Param(_)
        | TyKind::Infer(_)
        | TyKind::Unknown
        | TyKind::Error => ThreadProperties::both(false, false),
    }
}

/// True when the type owns heap state that must be dropped: `string`, function,
/// and slice values, or any aggregate containing one (Phase 16 / design §66.13).
pub fn needs_drop(check: &CheckResult, ty: TyId) -> bool {
    needs_drop_of(&check.cx, &check.tables, &check.struct_instances, ty)
}

/// True when `def`'s declared **return access** makes its result a *view*
/// (Phase 41 rev 8): a `read`/`write` return borrows the receiver's pointee, so
/// a caller's binding acquires no drop obligation. An absent qualifier (or an
/// explicit `move`) is an ordinary owned result.
pub fn returns_view(check: &CheckResult, def: DefId) -> bool {
    if check.tables.async_outputs.contains_key(&def) {
        return false;
    }
    matches!(
        check.tables.fn_ret_access.get(&def),
        Some(ast::Access::Read) | Some(ast::Access::Write)
    )
}

/// As [`needs_drop`], but from the raw parts (usable during checking).
pub fn needs_drop_of(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    ty: TyId,
) -> bool {
    fn go(
        cx: &TyCtx,
        tables: &TypeTables,
        instances: &[StructInstance],
        ty: TyId,
        seen: &mut HashSet<TyId>,
    ) -> bool {
        let resolved = cx.resolve(ty);
        // Exact, not depth-capped: every composition here is an OR (or a constant
        // AND), so a type already explored without a hit cannot hit now, and a
        // by-value cycle (E2201) terminates at the revisit.
        if !seen.insert(resolved) {
            return false;
        }
        match cx.kind(resolved).clone() {
            // S17 (2026-11-12): a `string` buffer is owned by the allocator and
            // is never freed per value, so the value has nothing to drop. The
            // `{ptr, len}` handle is `Copyable`; a copy owns no second resource.
            TyKind::Str => false,
            // Phase 52 (`unknown`, docs/design/unknown-runtime-representation-proposal.md):
            // the box owns its payload allocation and itself, so the value has a
            // drop obligation. The payload is `Copy` and has none of its own.
            TyKind::Unknown => true,
            // A closure owns its environment; an `extern(ABI)` function pointer
            // is a plain non-owning machine pointer (Phase 49 §2.6).
            TyKind::Func(f) => f.abi == FunctionAbi::Internal,
            // Phase 54 rev 17 (54-B1): the owned `[T]` owns its block and runs the
            // element glue; the view `Slice<T>` is a loan with no drop obligation.
            TyKind::OwnedSlice(_) => true,
            TyKind::Slice(_) => false,
            TyKind::Distinct(def) => match tables.distinct_base.get(&def) {
                Some(base) => go(cx, tables, instances, *base, seen),
                None => false,
            },
            TyKind::Optional(inner) => go(cx, tables, instances, inner, seen),
            // Phase 54 §2.7 item 3: `NeedsDrop = (N > 0 && T.NeedsDrop)`. A
            // symbolic length is conservative (`N` may be positive).
            TyKind::Array(inner, n) => {
                crate::const_generic::as_usize(&n) != Some(0)
                    && go(cx, tables, instances, inner, seen)
            }
            TyKind::Range(inner, _) | TyKind::RangeTo(inner, _) | TyKind::RangeFrom(inner) => {
                go(cx, tables, instances, inner, seen)
            }
            // A `Pinned<T>` handle owns the stable-address storage `pin`
            // allocated for its pointee, so it is a drop obligation whenever the
            // pointee is (Phase 40 §5.6: a whole-object `drop` runs for a `Live`
            // value). The handle is moved, never copied (`unpin` consumes it), so
            // exactly one handle owns the storage.
            TyKind::Pinned(inner) => go(cx, tables, instances, inner, seen),
            TyKind::Tuple(elems) => elems.iter().any(|t| go(cx, tables, instances, *t, seen)),
            TyKind::Result(ok, err) => {
                go(cx, tables, instances, ok, seen) || go(cx, tables, instances, err, seen)
            }
            TyKind::Struct(def, _) => {
                // Phase 50 I4 (P50-07-R4): a declared destructor
                // (`core.ops.Drop`) is a drop obligation of its own, besides
                // whatever its fields carry.
                tables.destructors.contains_key(&def)
                    || type_fields_of(cx, tables, instances, resolved)
                        .iter()
                        .any(|(_, field)| go(cx, tables, instances, *field, seen))
            }
            // User-defined enum (G07): an enum owns heap state when any variant's
            // payload does. `type_fields_of` is empty for enums, so descend the
            // per-variant payload types directly (the same source the layout and
            // both backends' traces use).
            TyKind::Enum(def, substs) => {
                crate::layout::enum_payload_tys(tables, cx, def, &substs)
                    .iter()
                    .flatten()
                    .any(|field| go(cx, tables, instances, *field, seen))
            }
            _ => false,
        }
    }
    go(cx, tables, instances, ty, &mut HashSet::new())
}

/// Whether a value of `ty` may be the payload of an `unknown` box (Phase 52,
/// `docs/design/unknown-runtime-representation-proposal.md` §2.2, rev 2).
///
/// The box owns one bitwise copy, so the payload must be self-contained: no
/// drop obligation, and no borrowed or collector-tracked handle. A `Slice`
/// view would outlive its owner (E5410), a class/interface handle is tracked
/// by the collector, an internal closure owns its environment, and `unknown`
/// itself would be a second box. `string` **is** admitted: S17 (2026-11-12)
/// makes it a no-owning handle to allocator-owned bytes, so the copy is safe;
/// the pre-S17 text excluded it because Phase 16 made it a dropped heap value.
pub fn unknown_payload_admitted(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    ty: TyId,
) -> bool {
    let resolved = cx.resolve(ty);
    match cx.kind(resolved).clone() {
        TyKind::QualifiedOutput(_, _)
        | TyKind::Awaited(_)
        | TyKind::Unknown
        | TyKind::Error
        | TyKind::Infer(_)
        | TyKind::Param(_)
        | TyKind::Never
        | TyKind::Slice(_)
        | TyKind::OwnedSlice(_)
        | TyKind::Class(_, _)
        | TyKind::Interface(_, _) => false,
        // An `extern` function pointer is a plain non-owning machine pointer; an
        // internal closure owns its environment (`needs_drop_of` is true too).
        TyKind::Func(f) => f.abi != FunctionAbi::Internal,
        _ => !needs_drop_of(cx, tables, instances, resolved),
    }
}

/// Whether `ty` reaches a pointer-like value: a raw/smart pointer, an owning
/// heap buffer, a class/interface handle, or a closure environment.
///
/// A `Heap + Owned` local lives in a raw block with no GC descriptor, so the
/// collector cannot see through it. Until heap locals carry descriptors,
/// codegen applies the heap representation only to a pointer-free type; a type
/// that reaches one of these stays in a scanned slot.
pub fn type_has_pointer(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    ty: TyId,
) -> bool {
    fn go(
        cx: &TyCtx,
        tables: &TypeTables,
        instances: &[StructInstance],
        ty: TyId,
        seen: &mut HashSet<TyId>,
    ) -> bool {
        let resolved = cx.resolve(ty);
        if !seen.insert(resolved) {
            return false;
        }
        match cx.kind(resolved).clone() {
            TyKind::QualifiedOutput(inner, access) => {
                let output = crate::TaskOutput {
                    ty: inner,
                    access: Some(access),
                };
                output.is_place(cx) || go(cx, tables, instances, inner, seen)
            }
            TyKind::Ptr(_)
            | TyKind::NonNull(_)
            | TyKind::AlignedPtr(_, _)
            | TyKind::Pinned(_)
            | TyKind::Str
            | TyKind::Slice(_)
            | TyKind::OwnedSlice(_)
            | TyKind::RawColumn(_)
            | TyKind::Class(_, _)
            | TyKind::Interface(_, _)
            | TyKind::Func(_)
            | TyKind::TypeSet(_)
            | TyKind::PackTuple { .. } => true,
            TyKind::Array(inner, _)
            | TyKind::Optional(inner)
            | TyKind::Range(inner, _)
            | TyKind::RangeTo(inner, _)
            | TyKind::RangeFrom(inner)
            | TyKind::PackElement(inner, _) => go(cx, tables, instances, inner, seen),
            TyKind::Result(ok, err) => {
                go(cx, tables, instances, ok, seen) || go(cx, tables, instances, err, seen)
            }
            TyKind::Tuple(elems) => elems.iter().any(|t| go(cx, tables, instances, *t, seen)),
            TyKind::Struct(_, _) => type_fields_of(cx, tables, instances, resolved)
                .iter()
                .any(|(_, field)| go(cx, tables, instances, *field, seen)),
            // A payload variant can carry a pointer; stay conservative.
            TyKind::Enum(_, _) => true,
            TyKind::Distinct(def) => tables
                .distinct_base
                .get(&def)
                .is_some_and(|base| go(cx, tables, instances, *base, seen)),
            _ => false,
        }
    }
    go(cx, tables, instances, ty, &mut HashSet::new())
}

/// True when a value of `ty` holds a class or interface handle whose object is
/// heap-allocated and traced by the initial class/interface runtime (Phase 27
/// §5.4): the type is a `class`/`interface`, or an aggregate/tuple/array/slice/
/// optional/result/range that transitively contains one. This is the *storage
/// obligation* of the value, not a drop obligation — `class`/`interface` have
/// no deterministic drop (`needs_drop` is false), but the current runtime
/// allocates the object with `tn_gc_alloc_desc` (Phase 18), so an `owner`/`move`
/// handle requires managed storage.
pub fn requires_traced_storage(check: &CheckResult, ty: TyId) -> bool {
    requires_traced_storage_of(&check.cx, &check.tables, &check.struct_instances, ty)
}

/// As [`requires_traced_storage`], but from the raw parts (usable during
/// checking).
pub fn requires_traced_storage_of(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    ty: TyId,
) -> bool {
    fn go(
        cx: &TyCtx,
        tables: &TypeTables,
        instances: &[StructInstance],
        ty: TyId,
        seen: &mut HashSet<TyId>,
    ) -> bool {
        let resolved = cx.resolve(ty);
        // Exact, not depth-capped: every composition here is an OR (or a constant
        // AND), so a type already explored without a hit cannot hit now, and a
        // by-value cycle (E2201) terminates at the revisit.
        if !seen.insert(resolved) {
            return false;
        }
        match cx.kind(resolved).clone() {
            TyKind::QualifiedOutput(inner, access) => {
                let output = crate::TaskOutput {
                    ty: inner,
                    access: Some(access),
                };
                !output.is_place(cx) && go(cx, tables, instances, inner, seen)
            }
            TyKind::Class(_, _) | TyKind::Interface(_, _) => true,
            TyKind::Distinct(def) => match tables.distinct_base.get(&def) {
                Some(base) => go(cx, tables, instances, *base, seen),
                None => false,
            },
            TyKind::Optional(inner) => go(cx, tables, instances, inner, seen),
            TyKind::Array(inner, _)
            | TyKind::Slice(inner)
            | TyKind::OwnedSlice(inner)
            | TyKind::Range(inner, _)
            | TyKind::RangeTo(inner, _)
            | TyKind::RangeFrom(inner) => go(cx, tables, instances, inner, seen),
            TyKind::Tuple(elems) => elems.iter().any(|t| go(cx, tables, instances, *t, seen)),
            TyKind::Result(ok, err) => {
                go(cx, tables, instances, ok, seen) || go(cx, tables, instances, err, seen)
            }
            TyKind::Struct(_, _) | TyKind::Enum(_, _) => {
                type_fields_of(cx, tables, instances, resolved)
                    .iter()
                    .any(|(_, field)| go(cx, tables, instances, *field, seen))
            }
            _ => false,
        }
    }
    go(cx, tables, instances, ty, &mut HashSet::new())
}

/// `T.PointerFree`: the value holds no pointer, handle or closure the collector would have to
/// follow - only integers, floats, `bool`, `char`, vectors and the arrays, tuples, structs, enums
/// and optionals built from them. A raw `Ptr`, a `string`, a slice, a function value, a class or
/// interface handle is *not* pointer-free (a raw pointer into managed memory keeps its target
/// alive through a conservative scan), and neither is an unresolved type: the answer is a
/// conservative `false` unless it is proven.
pub fn pointer_free_of(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    ty: TyId,
) -> bool {
    fn go(
        cx: &TyCtx,
        tables: &TypeTables,
        instances: &[StructInstance],
        ty: TyId,
        seen: &mut HashSet<TyId>,
    ) -> bool {
        let resolved = cx.resolve(ty);
        // A by-value cycle (E2201) cannot be pointer-free-by-induction; the revisit contributes
        // nothing (every composition here is an AND).
        if !seen.insert(resolved) {
            return true;
        }
        match cx.kind(resolved).clone() {
            TyKind::QualifiedOutput(inner, access) => {
                let output = crate::TaskOutput {
                    ty: inner,
                    access: Some(access),
                };
                !output.is_place(cx) && go(cx, tables, instances, inner, seen)
            }
            TyKind::Bool
            | TyKind::Int(_)
            | TyKind::Uint(_)
            | TyKind::Float(_)
            | TyKind::Char
            | TyKind::Unit
            | TyKind::Vector(_, _)
            | TyKind::Matrix(_, _, _)
            | TyKind::Simd(_, _)
            | TyKind::Mask(_) => true,
            TyKind::Distinct(def) => match tables.distinct_base.get(&def) {
                Some(base) => go(cx, tables, instances, *base, seen),
                None => false,
            },
            TyKind::Array(inner, _) | TyKind::Optional(inner) => {
                go(cx, tables, instances, inner, seen)
            }
            TyKind::Tuple(elems) => elems.iter().all(|t| go(cx, tables, instances, *t, seen)),
            TyKind::Result(ok, err) => {
                go(cx, tables, instances, ok, seen) && go(cx, tables, instances, err, seen)
            }
            TyKind::Struct(_, _) => type_fields_of(cx, tables, instances, resolved)
                .iter()
                .all(|(_, field)| go(cx, tables, instances, *field, seen)),
            TyKind::Enum(def, substs) => {
                crate::layout::enum_payload_tys(tables, cx, def, &substs)
                    .iter()
                    .flatten()
                    .all(|field| go(cx, tables, instances, *field, seen))
            }
            _ => false,
        }
    }
    go(cx, tables, instances, ty, &mut HashSet::new())
}

// A cursor owns its position and only reads the storage it points into.
// Advancing it writes to the cursor, not the shared source of sibling cursors.
pub fn borrowed_cursor(cx: &TyCtx, tables: &TypeTables, ty: TyId) -> bool {
    resource_kind(cx, tables, ty, "cursor")
}

/// An immutable view still borrows its source when read through a mutable container.
pub fn shared_view(cx: &TyCtx, tables: &TypeTables, ty: TyId) -> bool {
    resource_kind(cx, tables, ty, "shared")
}

fn resource_kind(cx: &TyCtx, tables: &TypeTables, ty: TyId, kind: &str) -> bool {
    let TyKind::Struct(def, _) = cx.kind(cx.resolve(ty)) else {
        return false;
    };
    tables.trusted_access_types.contains(def)
        && tables.type_attrs.get(def).is_some_and(|attrs| {
            attrs.iter().any(|a| {
                a.path.as_ref() == "borrowed_resource"
                    && matches!(a.args.as_slice(),
                        [ast::AttributeArg::Positional(ast::ConstValue::Str(s))] if s == kind)
            })
        })
}

/// Phase 41 rev 16 (A41-09): a function's result is a view of its receiver when the
/// declaration says so. Two shapes qualify: a `Slice<T>` result, and a `read`/`write`
/// result whose type is not a plain copied-out value - either it is not `Copyable` (the
/// caller cannot copy it, so the borrow survives the call, as `UniquePtr::deref`), or it
/// is `Copyable` but not pointer-free (an iterator such as `ArrayIter<T>`, a `StringSlice`,
/// a raw pointer). A `read usize?` from `Array.get` is `Copyable` and pointer-free, so it
/// is a copied scalar and not a view; an `AllocatorHandle` (no return access, not a
/// `Slice`) is a handle, not a borrow.
pub fn returns_receiver_view(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    def: DefId,
    ty: TyId,
) -> bool {
    let resolved = cx.resolve(ty);
    if tables.async_outputs.contains_key(&def) && crate::task_output(cx, tables, resolved).is_some()
    {
        return false;
    }
    if matches!(cx.kind(resolved), TyKind::Slice(_)) {
        return true;
    }
    matches!(
        tables.fn_ret_access.get(&def),
        Some(ast::Access::Read) | Some(ast::Access::Write)
    ) && (!type_copyable_of(cx, tables, instances, resolved)
        || !pointer_free_of(cx, tables, instances, resolved))
}

/// The E2510 rule (Phase 41 rev 8, P41.3.6): a call result that aliases stored
/// **ownership**, so copying it into an owning destination would destroy the
/// same value twice. This is [`returns_receiver_view`] without its by-type
/// `Slice<T>` case: a slice is a view by type, and whether copying it into an
/// owning destination is rejected is the Phase 54 54-B1 decision (M1), not
/// E2510. A plain copied value (`read usize?` from `Array.get`) aliases nothing
/// and is not a view for this rule; a `read H` or `read ArrayIter<T>` is.
pub fn returns_alias_view(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    def: DefId,
    ty: TyId,
) -> bool {
    let resolved = cx.resolve(ty);
    if tables.async_outputs.contains_key(&def) && crate::task_output(cx, tables, resolved).is_some()
    {
        return false;
    }
    if matches!(cx.kind(resolved), TyKind::Slice(_)) {
        return false;
    }
    matches!(
        tables.fn_ret_access.get(&def),
        Some(ast::Access::Read) | Some(ast::Access::Write)
    ) && (!type_copyable_of(cx, tables, instances, resolved)
        || !pointer_free_of(cx, tables, instances, resolved))
}

/// Derived physical-relocation information (Phase 37, design §29).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RelocationInfo {
    pub movable: bool,
    pub trivially_relocatable: bool,
    pub needs_drop: bool,
}

impl Default for RelocationInfo {
    fn default() -> Self {
        RelocationInfo {
            movable: true,
            trivially_relocatable: true,
            needs_drop: false,
        }
    }
}

pub(crate) fn type_attr_present(tables: &TypeTables, def: DefId, name: &str) -> bool {
    tables
        .type_attrs
        .get(&def)
        .map(|attrs| attrs.iter().any(|a| a.path.as_ref() == name))
        .unwrap_or(false)
}

/// Combines field relocation info: all TR ⇒ TR; all movable ⇒ movable but not
/// trivially relocatable; otherwise neither.
fn combine_relocation(infos: &[RelocationInfo]) -> RelocationInfo {
    if infos.iter().all(|i| i.trivially_relocatable) {
        RelocationInfo::default()
    } else if infos.iter().all(|i| i.movable) {
        RelocationInfo {
            movable: true,
            trivially_relocatable: false,
            needs_drop: infos.iter().any(|i| i.needs_drop),
        }
    } else {
        RelocationInfo {
            movable: false,
            trivially_relocatable: false,
            needs_drop: infos.iter().any(|i| i.needs_drop),
        }
    }
}

/// Derives the Phase 37 relocation properties of a type from its attributes and
/// its physical inline representation (design §29).
pub fn derive_relocation(check: &CheckResult, ty: TyId) -> RelocationInfo {
    derive_relocation_of(&check.cx, &check.tables, &check.struct_instances, ty)
}

/// As [`derive_relocation`], but from the raw parts (usable during checking).
pub fn derive_relocation_of(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    ty: TyId,
) -> RelocationInfo {
    let mut visited: Vec<DefId> = Vec::new();
    let mut info = derive_relocation_inner(cx, tables, instances, ty, &mut visited);
    // `NeedsDrop` is independent of relocation (design §66.13); derive it from
    // the ownership predicate rather than from field relocation.
    info.needs_drop = needs_drop_of(cx, tables, instances, ty);
    info
}

fn derive_relocation_inner(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    ty: TyId,
    visited: &mut Vec<DefId>,
) -> RelocationInfo {
    let resolved = cx.resolve(ty);
    let recurse = |ty: TyId, visited: &mut Vec<DefId>| {
        derive_relocation_inner(cx, tables, instances, ty, visited)
    };
    match cx.kind(resolved).clone() {
        TyKind::PackElement(inner, _) => recurse(inner, visited),
        // A `distinct` type is ABI-equal to its base unless it carries its own
        // relocation attributes.
        TyKind::Distinct(def) => {
            if type_attr_present(tables, def, "fixed_address") {
                return RelocationInfo {
                    movable: false,
                    trivially_relocatable: false,
                    needs_drop: false,
                };
            }
            if type_attr_present(tables, def, "fixed_after_pin") {
                // P37.5.5 (rev 9): pre-pin `Movable` follows the inline
                // representation, so a `@fixed_address` base keeps the
                // distinct non-movable; the attribute only forces non-trivial
                // relocation. A post-pin relocation needs a custom move
                // (A37-09).
                let mut info = match tables.distinct_base.get(&def) {
                    Some(base) => recurse(*base, visited),
                    None => RelocationInfo::default(),
                };
                info.trivially_relocatable = false;
                return info;
            }
            match tables.distinct_base.get(&def) {
                Some(base) => recurse(*base, visited),
                None => RelocationInfo::default(),
            }
        }
        // An owner/view descriptor is inline `(ptr, len)`; its elements live in the
        // heap-owned or viewed storage, so moving the descriptor does not move them
        // (P37.6.4, P37.5.5). The element's `@fixed_address` does not make it
        // non-movable (A37-02). The owner carries the drop obligation; the view has
        // none (Phase 54 rev 17 54-B1).
        TyKind::OwnedSlice(_) => RelocationInfo {
            movable: true,
            trivially_relocatable: true,
            needs_drop: true,
        },
        TyKind::Slice(_) => RelocationInfo {
            movable: true,
            trivially_relocatable: true,
            needs_drop: false,
        },
        TyKind::Array(inner, _)
        | TyKind::Optional(inner)
        | TyKind::Vector(inner, _)
        | TyKind::Simd(inner, _)
        | TyKind::Matrix(inner, _, _)
        | TyKind::Range(inner, _)
        | TyKind::RangeTo(inner, _)
        | TyKind::RangeFrom(inner) => recurse(inner, visited),
        TyKind::Result(ok, err) => {
            let a = recurse(ok, visited);
            let b = recurse(err, visited);
            combine_relocation(&[a, b])
        }
        TyKind::Tuple(elems)
        | TyKind::PackTuple {
            fixed: elems,
            pack: None,
        } => {
            let infos: Vec<RelocationInfo> = elems.iter().map(|e| recurse(*e, visited)).collect();
            combine_relocation(&infos)
        }
        TyKind::PackTuple {
            fixed,
            pack: Some(pack),
        } => {
            let mut infos: Vec<RelocationInfo> =
                fixed.iter().map(|e| recurse(*e, visited)).collect();
            infos.push(recurse(pack, visited));
            combine_relocation(&infos)
        }
        TyKind::Struct(def, substs) | TyKind::Enum(def, substs) => {
            if visited.contains(&def) {
                return RelocationInfo::default();
            }
            if type_attr_present(tables, def, "fixed_address") {
                return RelocationInfo {
                    movable: false,
                    trivially_relocatable: false,
                    needs_drop: false,
                };
            }
            let fixed_after_pin = type_attr_present(tables, def, "fixed_after_pin");
            visited.push(def);
            // The inline representation of a struct is its field list; an enum is
            // its tag plus the union of its per-variant payloads (`type_fields_of`
            // is empty for enums, so descend `enum_payload_tys` — the same source
            // the layout, drop glue, and GC trace use; G21).
            let field_tys: Vec<TyId> = if matches!(cx.kind(resolved), TyKind::Enum(_, _)) {
                crate::layout::enum_payload_tys(tables, cx, def, &substs)
                    .into_iter()
                    .flatten()
                    .collect()
            } else {
                type_fields_of(cx, tables, instances, resolved)
                    .into_iter()
                    .map(|(_, field)| field)
                    .collect()
            };
            let infos: Vec<RelocationInfo> = field_tys
                .iter()
                .map(|field| recurse(*field, visited))
                .collect();
            visited.pop();
            let mut info = combine_relocation(&infos);
            if fixed_after_pin {
                // P37.5.5 (rev 9): pre-pin `Movable` follows the components (a
                // `@fixed_address` field keeps the aggregate non-movable); the
                // attribute only forces non-trivial relocation. A post-pin
                // relocation needs a custom move (A37-09).
                info.trivially_relocatable = false;
            }
            info
        }
        // Classes are handles, interfaces are fat pointers, and the remaining
        // scalar/opaque kinds are trivially relocatable.
        _ => RelocationInfo::default(),
    }
}

/// Runtime `TypeInfo` flags (Phase 38 §3, rev 2): `Copyable | Movable |
/// TriviallyRelocatable | NeedsDrop | FixedAfterPin | FixedAddress`.
pub const TYPEINFO_MOVABLE: i64 = 1 << 0;

pub const TYPEINFO_TRIVIALLY_RELOCATABLE: i64 = 1 << 1;

pub const TYPEINFO_NEEDS_DROP: i64 = 1 << 2;

pub const TYPEINFO_FIXED_AFTER_PIN: i64 = 1 << 3;

pub const TYPEINFO_FIXED_ADDRESS: i64 = 1 << 4;

pub const TYPEINFO_COPYABLE: i64 = 1 << 5;

/// Computes the compact runtime `TypeInfo` flags of a type.
pub fn typeinfo_flags(check: &CheckResult, ty: TyId) -> i64 {
    typeinfo_flags_of(&check.cx, &check.tables, &check.struct_instances, ty)
}

/// As [`typeinfo_flags`], but from the raw parts (usable during codegen).
pub fn typeinfo_flags_of(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    ty: TyId,
) -> i64 {
    let reloc = derive_relocation_of(cx, tables, instances, ty);
    let props = type_properties_of(cx, tables, instances, ty);
    let mut flags = 0;
    if type_copyable_of(cx, tables, instances, ty) {
        flags |= TYPEINFO_COPYABLE;
    }
    if reloc.movable {
        flags |= TYPEINFO_MOVABLE;
    }
    if reloc.trivially_relocatable {
        flags |= TYPEINFO_TRIVIALLY_RELOCATABLE;
    }
    if reloc.needs_drop {
        flags |= TYPEINFO_NEEDS_DROP;
    }
    if props.fixed_after_pin {
        flags |= TYPEINFO_FIXED_AFTER_PIN;
    }
    if props.fixed_address {
        flags |= TYPEINFO_FIXED_ADDRESS;
    }
    flags
}

/// Index of a named attribute on a type, if present.
pub fn attr_index_of(check: &CheckResult, ty: TyId, name: &str) -> Option<usize> {
    attr_index_of_of(&check.cx, &check.tables, ty, name)
}

/// As [`attr_index_of`], but from the raw parts (usable during codegen).
pub fn attr_index_of_of(cx: &TyCtx, tables: &TypeTables, ty: TyId, name: &str) -> Option<usize> {
    let def = type_def(cx, ty)?;
    tables
        .type_attrs
        .get(&def)
        .and_then(|attrs| attrs.iter().position(|a| a.path.as_ref() == name))
}

/// Compile-time attribute list of a type: `(name, argument count)`.
pub fn type_attrs(check: &CheckResult, ty: TyId) -> Vec<(String, usize)> {
    type_attrs_of(&check.cx, &check.tables, ty)
}

/// As [`type_attrs`], but from the raw parts (usable during codegen).
pub fn type_attrs_of(cx: &TyCtx, tables: &TypeTables, ty: TyId) -> Vec<(String, usize)> {
    let resolved = cx.resolve(ty);
    let def = match cx.kind(resolved).clone() {
        TyKind::PackElement(inner, _) => return type_attrs_of(cx, tables, inner),
        TyKind::Struct(d, _) | TyKind::Class(d, _) | TyKind::Enum(d, _) => d,
        _ => return Vec::new(),
    };
    tables
        .type_attrs
        .get(&def)
        .map(|attrs| {
            attrs
                .iter()
                .map(|a| (a.path.as_ref().to_string(), a.args.len()))
                .collect()
        })
        .unwrap_or_default()
}

/// A literal attribute argument value the runtime descriptor encodes (Phase 38 P38.2.15).
#[derive(Clone, Debug, PartialEq)]
pub enum RetainedValue {
    Bool(bool),
    Int(i64),
    Str(String),
}

/// One argument of a retained attribute: `name` is empty for a positional argument.
#[derive(Clone, Debug, PartialEq)]
pub struct RetainedArg {
    pub name: String,
    pub value: RetainedValue,
}

/// One retained attribute of a `@reflect` type (Phase 38 P38.2.15).
#[derive(Clone, Debug, PartialEq)]
pub struct RetainedAttr {
    pub path: String,
    pub args: Vec<RetainedArg>,
}

/// The retained attribute list of a type for its `ReflectionData` descriptor (Phase 38
/// P38.2.15): every declaration attribute in source order except `@reflect`, with only the
/// bool/int/string argument values. Other value forms are omitted from `args`.
pub fn retained_attrs_of(cx: &TyCtx, tables: &TypeTables, ty: TyId) -> Vec<RetainedAttr> {
    let Some(def) = type_def(cx, ty) else {
        return Vec::new();
    };
    let Some(attrs) = tables.type_attrs.get(&def) else {
        return Vec::new();
    };
    attrs
        .iter()
        .filter(|a| a.path.as_ref() != "reflect")
        .map(|a| RetainedAttr {
            path: a.path.as_ref().to_string(),
            args: a
                .args
                .iter()
                .filter_map(|arg| {
                    let (name, value) = match arg {
                        AttributeArg::Positional(value) => (String::new(), value),
                        AttributeArg::Named { name, value } => (name.as_ref().to_string(), value),
                    };
                    let value = match value {
                        ConstValue::Bool(b) => RetainedValue::Bool(*b),
                        ConstValue::Int(v) => RetainedValue::Int(*v),
                        ConstValue::Str(s) => RetainedValue::Str(s.clone()),
                        ConstValue::Float(_) | ConstValue::Symbol(_) | ConstValue::Type(_) => {
                            return None
                        }
                    };
                    Some(RetainedArg { name, value })
                })
                .collect(),
        })
        .collect()
}

/// Compile-time field list of a type: `(name, instantiated type)`.
pub fn type_fields(check: &CheckResult, ty: TyId) -> Vec<(Symbol, TyId)> {
    type_fields_of(&check.cx, &check.tables, &check.struct_instances, ty)
}

/// As [`type_fields`], but from the raw parts (usable during checking).
pub fn type_fields_of(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    ty: TyId,
) -> Vec<(Symbol, TyId)> {
    type_field_infos(cx, tables, instances, ty)
        .into_iter()
        .map(|field| (field.name, field.ty))
        .collect()
}

/// One field of a structural domain (phase 55 §2.1 item 2).
#[derive(Clone, Debug)]
pub struct FieldInfo {
    /// The field declaration's `DefId`; HIR's `Expr::Field` names it.
    pub def: DefId,
    /// The field's position in the domain's order, counted from 0.
    pub index: u16,
    pub name: Symbol,
    /// The field's type, substituted for a generic instance.
    pub ty: TyId,
    /// The attribute names the declaration carries (`f.has_attr`).
    pub attrs: Vec<Symbol>,
}

/// The fields of `ty` in structural order (phase 55 §2.1 item 2): declaration
/// order, and for a class the base's fields first, outermost base first.
///
/// This is `type_fields_of` plus the field's `DefId` and attributes, so the two
/// readers cannot disagree about which fields a domain has or their order.
pub fn type_field_infos(
    cx: &TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
    ty: TyId,
) -> Vec<FieldInfo> {
    let resolved = cx.resolve(ty);
    let attrs_of = |def: DefId| tables.field_attrs.get(&def).cloned().unwrap_or_default();
    match cx.kind(resolved).clone() {
        TyKind::PackElement(inner, _) => type_field_infos(cx, tables, instances, inner),
        TyKind::Distinct(def) => match tables.distinct_base.get(&def) {
            Some(base) => type_field_infos(cx, tables, instances, *base),
            None => Vec::new(),
        },
        TyKind::Struct(def, substs) => {
            let resolved_substs: Vec<TyId> =
                substs.types().iter().map(|t| cx.resolve(*t)).collect();
            let substituted: Option<Vec<TyId>> = instances
                .iter()
                .find(|i| i.def == def && i.substs == resolved_substs && i.consts == substs.consts)
                .map(|inst| inst.fields.clone());
            tables
                .struct_fields
                .get(&def)
                .map(|fields| {
                    fields
                        .iter()
                        .enumerate()
                        .map(|(index, (name, fdef, declared))| FieldInfo {
                            def: *fdef,
                            index: index as u16,
                            name: name.clone(),
                            ty: substituted
                                .as_ref()
                                .and_then(|tys| tys.get(index).copied())
                                .unwrap_or(*declared),
                            attrs: attrs_of(*fdef),
                        })
                        .collect()
                })
                .unwrap_or_default()
        }
        TyKind::Class(def, _) => tables
            .class_layout
            .get(&def)
            .map(|fields| {
                fields
                    .iter()
                    .enumerate()
                    .map(|(index, f)| FieldInfo {
                        def: f.def,
                        index: index as u16,
                        name: f.name.clone(),
                        ty: f.ty,
                        attrs: attrs_of(f.def),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Concrete interface types implemented by `ty`, in implementation order.
pub fn type_interfaces_of(cx: &TyCtx, tables: &TypeTables, ty: TyId) -> Vec<TyId> {
    let resolved = cx.resolve(ty);
    let def = match cx.kind(resolved).clone() {
        TyKind::PackElement(inner, _) => return type_interfaces_of(cx, tables, inner),
        TyKind::Struct(d, _) | TyKind::Class(d, _) | TyKind::Enum(d, _) => d,
        _ => return Vec::new(),
    };
    tables
        .impls
        .get(&def)
        .map(|impls| {
            impls
                .iter()
                .filter_map(|(iface, _)| tables.interface_tys.get(iface).copied())
                .collect()
        })
        .unwrap_or_default()
}

/// Concrete generic arguments of `ty`, in declaration order (empty when the
/// type is not a generic instantiation).
pub fn type_generic_args_of(cx: &TyCtx, ty: TyId) -> Vec<TyId> {
    let resolved = cx.resolve(ty);
    match cx.kind(resolved).clone() {
        TyKind::PackElement(inner, _) => type_generic_args_of(cx, inner),
        TyKind::Struct(_, substs) | TyKind::Class(_, substs) | TyKind::Enum(_, substs) => {
            substs.types
        }
        _ => Vec::new(),
    }
}

/// Concrete element types of a tuple (`(A, B, …)` or `(A, Ts...)`, empty when
/// `ty` is not a tuple).
pub fn type_elements_of(cx: &TyCtx, ty: TyId) -> Vec<TyId> {
    let resolved = cx.resolve(ty);
    match cx.kind(resolved).clone() {
        TyKind::PackElement(inner, _) => type_elements_of(cx, inner),
        TyKind::Tuple(elems) => elems,
        TyKind::PackTuple { fixed, pack } => {
            let mut out = fixed;
            if let Some(pack) = pack {
                match cx.kind(cx.resolve(pack)).clone() {
                    TyKind::Tuple(elems) => out.extend(elems),
                    _ => out.push(pack),
                }
            }
            out
        }
        _ => Vec::new(),
    }
}

/// Compile-time interface list of a type (names, in implementation order).
pub fn type_interfaces(check: &CheckResult, defs: &DefTable, ty: TyId) -> Vec<String> {
    type_interface_names_of(&check.cx, &check.tables, defs, ty)
}

/// As [`type_interfaces`], but from the raw parts (usable during codegen).
/// (Named apart from [`type_interfaces_of`], which returns interface *types*.)
pub fn type_interface_names_of(
    cx: &TyCtx,
    tables: &TypeTables,
    defs: &DefTable,
    ty: TyId,
) -> Vec<String> {
    let resolved = cx.resolve(ty);
    let def = match cx.kind(resolved).clone() {
        TyKind::PackElement(inner, _) => return type_interface_names_of(cx, tables, defs, inner),
        TyKind::Struct(d, _) | TyKind::Class(d, _) | TyKind::Enum(d, _) => d,
        _ => return Vec::new(),
    };
    tables
        .impls
        .get(&def)
        .map(|impls| {
            impls
                .iter()
                .map(|(iface, _)| defs.get(*iface).name.as_ref().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Number of generic arguments of a type (0 when not generic).
pub fn type_generic_arg_count(cx: &TyCtx, ty: TyId) -> usize {
    let resolved = cx.resolve(ty);
    match cx.kind(resolved) {
        TyKind::PackElement(inner, _) => type_generic_arg_count(cx, *inner),
        TyKind::Struct(_, substs) | TyKind::Class(_, substs) | TyKind::Enum(_, substs) => {
            substs.types().len()
        }
        _ => 0,
    }
}

/// User-facing name of a resolved type (used by `type_name_of` and metadata).
pub fn type_name(cx: &TyCtx, defs: &DefTable, ty: TyId) -> String {
    let ty = cx.resolve(ty);
    match cx.kind(ty) {
        TyKind::Struct(d, args) | TyKind::Class(d, args) | TyKind::Enum(d, args) => {
            let base = defs.get(*d).name.as_ref().to_string();
            if args.types().is_empty() {
                base
            } else {
                let parts: Vec<String> = args
                    .types()
                    .iter()
                    .map(|a| type_name(cx, defs, *a))
                    .collect();
                format!("{base}<{}>", parts.join(", "))
            }
        }
        TyKind::Interface(d, _) | TyKind::Param(d) => defs.get(*d).name.as_ref().to_string(),
        TyKind::Distinct(d) => defs.get(*d).name.as_ref().to_string(),
        TyKind::QualifiedOutput(inner, access) => format!(
            "{} {}",
            match access {
                ast::Access::Read => "read",
                ast::Access::Write => "write",
                ast::Access::Move => "move",
            },
            type_name(cx, defs, *inner)
        ),
        TyKind::PackElement(inner, _) => type_name(cx, defs, *inner),
        TyKind::Ptr(inner) => format!("Ptr<{}>", type_name(cx, defs, *inner)),
        TyKind::NonNull(inner) => format!("NonNull<{}>", type_name(cx, defs, *inner)),
        TyKind::Pinned(inner) => format!("Pinned<{}>", type_name(cx, defs, *inner)),
        TyKind::AlignedPtr(inner, n) => {
            format!("AlignedPtr<{}, {}>", type_name(cx, defs, *inner), n)
        }
        TyKind::TypeSet(elems) => {
            let names: Vec<String> = elems.iter().map(|e| type_name(cx, defs, *e)).collect();
            format!("TypeSet<{}>", names.join(", "))
        }
        TyKind::RawColumn(inner) => format!("RawColumn<{}>", type_name(cx, defs, *inner)),
        TyKind::PackTuple { fixed, pack } => {
            let mut parts: Vec<String> = fixed.iter().map(|t| type_name(cx, defs, *t)).collect();
            if let Some(pack) = pack {
                parts.push(format!("{}...", type_name(cx, defs, *pack)));
            }
            format!("({})", parts.join(", "))
        }
        _ => cx.display(ty),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kind::{GenericArgs, TyKind};
    use crate::tables::TypeTables;
    use resolve::DefId;
    use symbol::sym;

    /// A struct with one field of `field` type, for the field-propagation tests.
    fn struct_with_one_field(field: TyId, cx: &mut TyCtx) -> (TyId, TypeTables) {
        let def = DefId(9_000);
        let field_def = DefId(9_001);
        let mut tables = TypeTables::default();
        tables
            .struct_fields
            .insert(def, vec![(sym("value"), field_def, field)]);
        let ty = cx.mk(TyKind::Struct(def, GenericArgs::types_only(Vec::new())));
        (ty, tables)
    }

    #[test]
    fn qualified_output_pointer_and_tracing_queries_follow_physical_representation() {
        let mut cx = TyCtx::new();
        let class = cx.mk(TyKind::Class(DefId(9_010), GenericArgs::default()));
        let (aggregate, tables) = struct_with_one_field(class, &mut cx);
        let read = cx.mk(TyKind::QualifiedOutput(aggregate, Access::Read));
        let read_class = cx.mk(TyKind::QualifiedOutput(class, Access::Read));
        for ty in [read, read_class] {
            assert!(type_has_pointer(&cx, &tables, &[], ty));
            assert!(requires_traced_storage_of(&cx, &tables, &[], ty));
            assert!(!pointer_free_of(&cx, &tables, &[], ty));
            assert!(!needs_drop_of(&cx, &tables, &[], ty));
        }
        let read_scalar = cx.mk(TyKind::QualifiedOutput(cx.i32_id(), Access::Read));
        assert!(!type_has_pointer(&cx, &tables, &[], read_scalar));
        assert!(pointer_free_of(&cx, &tables, &[], read_scalar));
        assert!(!requires_traced_storage_of(&cx, &tables, &[], read_scalar));
        let write_scalar = cx.mk(TyKind::QualifiedOutput(cx.i32_id(), Access::Write));
        assert!(type_has_pointer(&cx, &tables, &[], write_scalar));
        assert!(!pointer_free_of(&cx, &tables, &[], write_scalar));
        assert!(!requires_traced_storage_of(&cx, &tables, &[], write_scalar));
        let optional = cx.mk(TyKind::Optional(cx.i32_id()));
        let write_optional = cx.mk(TyKind::QualifiedOutput(optional, Access::Write));
        assert!(!type_has_pointer(&cx, &tables, &[], write_optional));
        assert!(pointer_free_of(&cx, &tables, &[], write_optional));
        let slice = cx.mk(TyKind::Slice(class));
        let write_slice = cx.mk(TyKind::QualifiedOutput(slice, Access::Write));
        assert!(type_has_pointer(&cx, &tables, &[], write_slice));
        assert!(requires_traced_storage_of(&cx, &tables, &[], write_slice));
        assert!(!pointer_free_of(&cx, &tables, &[], write_slice));
        let nested = cx.mk(TyKind::Tuple(vec![read]));
        assert!(type_has_pointer(&cx, &tables, &[], nested));
        assert!(requires_traced_storage_of(&cx, &tables, &[], nested));
        let owner = cx.mk(TyKind::OwnedSlice(class));
        let borrowed_owner = cx.mk(TyKind::QualifiedOutput(owner, Access::Read));
        assert!(needs_drop_of(&cx, &tables, &[], owner));
        assert!(!needs_drop_of(&cx, &tables, &[], borrowed_owner));
        assert!(type_has_pointer(&cx, &tables, &[], borrowed_owner));
        assert!(requires_traced_storage_of(
            &cx,
            &tables,
            &[],
            borrowed_owner
        ));
    }

    /// Phase 54 rev 17 / 54-B1: the owner is not `Copyable` (a copy would
    /// duplicate the buffer) and its drop releases the elements and the block.
    #[test]
    fn owned_slice_is_not_copyable_and_needs_drop() {
        let mut cx = TyCtx::new();
        let owned = cx.mk(TyKind::OwnedSlice(cx.i32_id()));
        assert!(!type_copyable_of(&cx, &TypeTables::default(), &[], owned));
        assert!(needs_drop_of(&cx, &TypeTables::default(), &[], owned));
    }

    /// The view owns nothing: move-only in this slice (G12-G14 follow up) and
    /// no drop obligation, whatever the element is.
    #[test]
    fn slice_view_is_move_only_and_drop_free() {
        let mut cx = TyCtx::new();
        let view = cx.mk(TyKind::Slice(cx.i32_id()));
        assert!(!type_copyable_of(&cx, &TypeTables::default(), &[], view));
        assert!(!needs_drop_of(&cx, &TypeTables::default(), &[], view));
    }

    #[test]
    fn unknown_rejects_owned_slice_and_view() {
        let mut cx = TyCtx::new();
        let elem = cx.i32_id();
        let owned = cx.mk(TyKind::OwnedSlice(elem));
        let view = cx.mk(TyKind::Slice(elem));
        let tables = TypeTables::default();
        assert!(!unknown_payload_admitted(&cx, &tables, &[], owned));
        assert!(!unknown_payload_admitted(&cx, &tables, &[], view));
    }

    /// Both handles move as a pair; only the owner carries a drop obligation.
    #[test]
    fn owned_and_view_relocate_as_a_pair() {
        let mut cx = TyCtx::new();
        let elem = cx.i32_id();
        let owned = cx.mk(TyKind::OwnedSlice(elem));
        let view = cx.mk(TyKind::Slice(elem));
        let tables = TypeTables::default();
        let owned_info = derive_relocation_of(&cx, &tables, &[], owned);
        assert!(owned_info.movable);
        assert!(owned_info.trivially_relocatable);
        assert!(owned_info.needs_drop);
        let view_info = derive_relocation_of(&cx, &tables, &[], view);
        assert!(view_info.movable);
        assert!(view_info.trivially_relocatable);
        assert!(!view_info.needs_drop);
    }

    /// A struct field follows the field's predicate: an owned `[T]` field makes
    /// the struct `NeedsDrop` and non-`Copyable`; a `Slice<T>` field only makes
    /// it non-`Copyable` (the view is move-only and drop-free).
    #[test]
    fn a_struct_field_follows_the_owned_or_view_predicate() {
        let mut cx = TyCtx::new();
        let elem = cx.i32_id();
        let owned = cx.mk(TyKind::OwnedSlice(elem));
        let view = cx.mk(TyKind::Slice(elem));

        let (with_owned, owned_tables) = struct_with_one_field(owned, &mut cx);
        assert!(!type_copyable_of(&cx, &owned_tables, &[], with_owned));
        assert!(needs_drop_of(&cx, &owned_tables, &[], with_owned));

        let (with_view, view_tables) = struct_with_one_field(view, &mut cx);
        assert!(!type_copyable_of(&cx, &view_tables, &[], with_view));
        assert!(!needs_drop_of(&cx, &view_tables, &[], with_view));
    }
}
