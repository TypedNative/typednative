//! 49D function-pointer and `@repr` enum coverage (review Important 1 and 2).
//!
//! These exercise `ffi-gen`'s `TnType::FnPtr`/`TnType::Enum` additions: the
//! real Phase 49A validator decides eligibility (E4905/E4906/E4911), and an
//! eligible type is emitted with the target-specific C declarator / backing
//! integer.

use ffi_gen::{
    generate_header, FieldDecl, FnPtrSig, FunctionAbi, FunctionDecl, HeaderOutput, HeaderRequest,
    ParamDecl, RecordDecl, TargetProfile, TnType,
};

fn win() -> TargetProfile {
    TargetProfile::WindowsMsvc
}

fn codes(output: &HeaderOutput) -> Vec<&str> {
    output.codes()
}

fn cb(params: Vec<TnType>, ret: TnType) -> TnType {
    TnType::FnPtr(Box::new(FnPtrSig::c(params, ret)))
}

#[test]
fn extern_c_function_pointer_parameter_is_emitted() {
    let function = FunctionDecl::import(
        "register_cb",
        vec![ParamDecl::new("cb", cb(vec![TnType::I32], TnType::Unit))],
        TnType::Unit,
    );
    let out = generate_header(&HeaderRequest::new(win()).function(function));
    assert!(out.is_ok(), "{:?}", codes(&out));
    assert!(
        out.header
            .contains("void register_cb(void (*cb)(int32_t a0));"),
        "{}",
        out.header
    );
    assert!(out.header.contains("#include <stdint.h>"), "{}", out.header);
}

#[test]
fn extern_c_function_pointer_return_is_emitted_with_nested_declarator() {
    let function = FunctionDecl::import("get_cb", Vec::new(), cb(vec![TnType::I32], TnType::Unit));
    let out = generate_header(&HeaderRequest::new(win()).function(function));
    assert!(out.is_ok(), "{:?}", codes(&out));
    assert!(
        out.header.contains("void (*get_cb(void))(int32_t a0);"),
        "{}",
        out.header
    );
}

#[test]
fn pointer_to_function_pointer_parenthesizes() {
    let function = FunctionDecl::import(
        "install",
        vec![ParamDecl::new(
            "pp",
            TnType::ptr(cb(vec![TnType::I32], TnType::Unit)),
        )],
        TnType::Unit,
    );
    let out = generate_header(&HeaderRequest::new(win()).function(function));
    assert!(out.is_ok(), "{:?}", codes(&out));
    assert!(
        out.header
            .contains("void install(void (**pp)(int32_t a0));"),
        "{}",
        out.header
    );
}

#[test]
fn native_function_pointer_is_rejected_with_e4905() {
    let native = TnType::FnPtr(Box::new(FnPtrSig::new(
        FunctionAbi::Native,
        vec![TnType::I32],
        TnType::Unit,
    )));
    let function = FunctionDecl::import("f", vec![ParamDecl::new("cb", native)], TnType::Unit);
    let out = generate_header(&HeaderRequest::new(win()).function(function));
    assert!(codes(&out).contains(&"E4905"), "{:?}", codes(&out));
    assert!(out.header.is_empty(), "no partial header: {}", out.header);
}

#[test]
fn internal_closure_is_rejected_with_e4905() {
    let closure = TnType::FnPtr(Box::new(FnPtrSig::new(
        FunctionAbi::Internal,
        vec![TnType::I32],
        TnType::Unit,
    )));
    let function = FunctionDecl::import("f", vec![ParamDecl::new("cb", closure)], TnType::Unit);
    let out = generate_header(&HeaderRequest::new(win()).function(function));
    assert!(codes(&out).contains(&"E4905"), "{:?}", codes(&out));
}

#[test]
fn aggregate_in_function_pointer_signature_is_e4906() {
    let record = RecordDecl::repr_c(
        "Vec2C",
        vec![
            FieldDecl::new("x", TnType::F32),
            FieldDecl::new("y", TnType::F32),
        ],
    );
    let function = FunctionDecl::import(
        "f",
        vec![ParamDecl::new(
            "cb",
            cb(vec![TnType::Named("Vec2C".to_string())], TnType::Unit),
        )],
        TnType::Unit,
    );
    let out = generate_header(&HeaderRequest::new(win()).record(record).function(function));
    assert!(codes(&out).contains(&"E4906"), "{:?}", codes(&out));
}

#[test]
fn repr_enum_parameter_spells_backing_integer() {
    let color = TnType::enum_type("Color", TnType::I32, 2);
    let function = FunctionDecl::import("paint", vec![ParamDecl::new("c", color)], TnType::Unit);
    let out = generate_header(&HeaderRequest::new(win()).function(function));
    assert!(out.is_ok(), "{:?}", codes(&out));
    assert!(
        out.header.contains("void paint(int32_t c);"),
        "{}",
        out.header
    );
    assert!(out.header.contains("#include <stdint.h>"), "{}", out.header);
}

#[test]
fn non_total_enum_return_is_e4911() {
    // A bodyless import's return is inbound; a non-total `@repr` enum cannot be
    // materialized directly from arbitrary C bits.
    let color = TnType::enum_type("Color", TnType::U8, 3);
    let function = FunctionDecl::import("get_color", Vec::new(), color);
    let out = generate_header(&HeaderRequest::new(win()).function(function));
    assert!(codes(&out).contains(&"E4911"), "{:?}", codes(&out));
    assert!(out.header.is_empty(), "{}", out.header);
}
