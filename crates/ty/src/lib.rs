//! Type system for TypedNative.
//!
//! Structural types, interning, local inference with unification, explicit
//! nullability (`T?`), `Result`, ranges, `bool`-only conditions, and
//! flow-sensitive narrowing.
//!
//! Follows `docs/plans/phase-03-type-system.md`.

pub mod abi;
pub mod check;
pub mod const_;
pub mod const_generic;
pub mod cx;
pub mod kind;
pub mod layout;
pub mod meta;
pub mod public_abi;
pub mod public_manifest;
pub mod tables;
pub mod typemap;
pub mod uses;

pub use check::eval_target_compare;
pub use check::{
    check, check_configured, check_configured_incremental, check_with, classify_predicate_operand,
    expand_item_blocks, expand_item_for_types, expand_item_type_domains, CheckOutcome, Checker,
    IncrementalCheck, PredOperandClass,
};
pub use const_::{
    const_eligible_of, const_ineligible_reason_of, fixed_address_of, ConstIneligible, ConstVal,
};
pub use cx::{
    await_output, call_output_info, canonicalize_type, logical_output_info, output_info,
    substitute_const_term, substitute_type, substitute_type_consts, task_output, task_output_info,
    TaskOutput, TyCtx,
};
pub use kind::{
    access_code, vec_swizzle_lanes, ExternFn, FloatTy, FnSig, FunctionAbi, GenericArgs, IntTy,
    TyId, TyKind, UintTy,
};
pub use layout::{
    align_of, check_size_align, class_object_size_align, concreteness, emission_size_align,
    enum_layout, enum_layout_truncated, enum_payload_tys, enum_repr, is_concrete,
    physical_matrix_dims, size_align, struct_is_row_major, struct_layout, type_guid, type_guid_of,
    Concreteness, EnumLayout, EnumVariantLayout, MAX_INSTANTIATION_DEPTH,
};
pub use meta::{
    attr_index_of, attr_index_of_of, derive_relocation, derive_relocation_of,
    derive_thread_properties, derive_thread_properties_of, enum_discriminant, enum_variant_count,
    enum_variant_index_of, evaluate_meta_field, find_enum_variant, meta_field_is_indexed,
    meta_field_is_two_indexed, meta_field_of, meta_field_result, meta_field_takes_str_arg,
    needs_drop, needs_drop_of, payload_in_decl_order, property_field_of, property_of,
    render_const_value, requires_traced_storage, requires_traced_storage_of, retained_attrs_of,
    returns_receiver_view, returns_view, type_attr_args, type_attr_args_of, type_attrs,
    type_attrs_of, type_copyable, type_copyable_of, type_elements_of, type_field_infos,
    type_fields, type_fields_of, type_generic_arg_count, type_generic_args_of, type_has_pointer,
    type_interface_names_of, type_interfaces, type_interfaces_of, type_name, type_properties,
    type_properties_of, typeinfo_flags, typeinfo_flags_of, FieldInfo, MetaField, MetaResult,
    MetaValue, RelocationInfo, RetainedArg, RetainedAttr, RetainedValue, ThreadProperties,
    TypeProperties, TYPEINFO_COPYABLE, TYPEINFO_FIXED_ADDRESS, TYPEINFO_FIXED_AFTER_PIN,
    TYPEINFO_MOVABLE, TYPEINFO_NEEDS_DROP, TYPEINFO_TRIVIALLY_RELOCATABLE,
};
pub use tables::{
    builtin_type_def, builtin_type_name, find_concrete_method, find_concrete_method_in, find_field,
    implements_interface, interface_closure, interface_declares_generic_method, is_copy,
    is_subclass, push_struct_instance, record_instance, register_new_instances, CheckResult,
    ClassField, ContractPredicate, EffectCeiling, EffectSet, ForProtocol, FunctionContract,
    InterfaceInfo, InterfaceMethod, ItemMember, ItemMemberKind, MetaInfo, MutProtocol,
    StructInstance, TypeTables,
};
pub use typemap::{FieldPath, FieldStep, TypeMap};

/// How `TyCtx::display` renders the type `unknown`. Backends match on it to
/// recognise an `unknown` value that reached codegen.
pub const UNKNOWN_TYPE_TEXT: &str = "unknown";

/// The sentinel the C backend records (in its `unsupported` set) for a place binding
/// (BLK-3 slice 1, Phase 41 rev 13).
pub const PLACE_TYPE_TEXT: &str = "<place binding>";

/// The refusal for a place binding (`let write v = <call -> write T>`, `place(p)`) on the
/// frozen C backend (ENG-5.3): the internal **E9003** "not representable", never an ICE.
/// `tn check` stays green; `--emit-c` is where the refusal appears.
pub fn place_unrepresentable() -> diag::Diagnostic {
    diag::Diagnostic::error(
        "E9003",
        "a place binding (`-> write T`) cannot be built by this backend: the C backend is frozen (ENG-5.3) and does not model a place",
    )
    .unlocated()
}

/// The diagnostic both backends report when a value of type `unknown` reaches
/// codegen (E0704). `unknown` has no runtime representation yet, and the spec
/// decision that gives it one is open (`docs/plans/CHANGELOG.md`, 2026-10-09).
/// Both backends use this one function so they report the same code and text.
pub fn unknown_unrepresentable() -> diag::Diagnostic {
    diag::Diagnostic::error(
        "E0704",
        "a value of type `unknown` cannot be built by this backend: the C backend is \
         frozen (ENG-5.3) and has no representation for the box",
    )
    .unlocated()
}
