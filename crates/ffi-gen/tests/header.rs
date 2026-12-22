//! 49D integration tests: emitted header shape, target differences, symbol
//! propagation, opaque forward declarations, and rejection of ineligible
//! declarations through the 49A validator (spec §11.2 49D).

use ffi_gen::{
    generate_header, resolve_target, Attribute, CInt, FieldDecl, FunctionAbi, FunctionDecl,
    HeaderRequest, Linkage, ParamDecl, RecordDecl, TargetProfile, TnType,
};

fn win() -> TargetProfile {
    TargetProfile::WindowsMsvc
}

fn linux() -> TargetProfile {
    TargetProfile::LinuxGnu
}

fn has(output: &ffi_gen::HeaderOutput, needle: &str) -> bool {
    output.header.contains(needle)
}

fn codes(output: &ffi_gen::HeaderOutput) -> Vec<&str> {
    output.codes()
}

// ---------------------------------------------------------------------------
// Shape
// ---------------------------------------------------------------------------

#[test]
fn emits_scalar_function_with_symbol_override() {
    let mut receive = FunctionDecl::import(
        "receive",
        vec![
            ParamDecl::new("ptr", TnType::ptr(TnType::U8)),
            ParamDecl::new("len", TnType::Usize),
        ],
        TnType::Unit,
    );
    receive.attributes.push(Attribute::symbol("tn_receive"));

    let request = HeaderRequest::new(win()).function(receive);
    let out = generate_header(&request);

    assert!(out.is_ok(), "diagnostics: {:?}", codes(&out));
    assert!(
        has(&out, "void tn_receive(uint8_t *ptr, size_t len);"),
        "header was:\n{}",
        out.header
    );
    assert!(has(&out, "#include <stdint.h>"));
    assert!(has(&out, "#include <stddef.h>"));
}

#[test]
fn symbol_defaults_to_source_name() {
    let process = FunctionDecl::import(
        "process",
        vec![ParamDecl::new("value", TnType::I32)],
        TnType::Unit,
    );
    let out = generate_header(&HeaderRequest::new(win()).function(process));
    assert!(out.is_ok(), "{:?}", codes(&out));
    assert!(has(&out, "void process(int32_t value);"), "{}", out.header);
}

#[test]
fn duplicate_symbol_override_takes_the_last_like_the_49a_validator() {
    // `ty::abi::symbol_of` iterates attributes and the last valid `@symbol`
    // wins; header generation must not diverge (first-wins) from the resolved
    // linker symbol.
    let mut function = FunctionDecl::import("receive", Vec::new(), TnType::Unit);
    function.attributes.push(Attribute::symbol("first_symbol"));
    function.attributes.push(Attribute::symbol("second_symbol"));

    let out = generate_header(&HeaderRequest::new(win()).function(function));
    assert!(out.is_ok(), "{:?}", codes(&out));
    assert!(has(&out, "void second_symbol(void);"), "{}", out.header);
    assert!(!has(&out, "first_symbol"), "{}", out.header);
}

#[test]
fn complete_repr_c_record_emits_forward_and_definition() {
    let record = RecordDecl::repr_c(
        "Vec2C",
        vec![
            FieldDecl::new("x", TnType::F32),
            FieldDecl::new("y", TnType::F32),
        ],
    );
    let out = generate_header(&HeaderRequest::new(win()).record(record));
    assert!(out.is_ok(), "{:?}", codes(&out));
    assert!(has(&out, "typedef struct Vec2C Vec2C;"), "{}", out.header);
    assert!(has(&out, "struct Vec2C {"), "{}", out.header);
    assert!(has(&out, "float x;"), "{}", out.header);
    assert!(has(&out, "float y;"), "{}", out.header);
}

#[test]
fn fixed_array_field_spells_with_brackets() {
    let record = RecordDecl::repr_c(
        "Buffer",
        vec![FieldDecl::new("data", TnType::array(TnType::U8, 4))],
    );
    let out = generate_header(&HeaderRequest::new(win()).record(record));
    assert!(out.is_ok(), "{:?}", codes(&out));
    assert!(has(&out, "uint8_t data[4];"), "{}", out.header);
}

#[test]
fn by_value_nested_record_is_defined_before_its_user_in_reverse_order() {
    // `Outer` selected before `Inner`, but `Outer` nests `Inner` by value, so
    // `struct Inner { … };` must precede `struct Outer { … };` for valid C.
    let request = HeaderRequest::new(win())
        .record(RecordDecl::repr_c(
            "Outer",
            vec![FieldDecl::new("inner", TnType::Named("Inner".to_string()))],
        ))
        .record(RecordDecl::repr_c(
            "Inner",
            vec![FieldDecl::new("value", TnType::I32)],
        ));
    let out = generate_header(&request);
    assert!(out.is_ok(), "{:?}", codes(&out));
    let inner = out.header.find("struct Inner {").expect("Inner definition");
    let outer = out.header.find("struct Outer {").expect("Outer definition");
    assert!(inner < outer, "definition order was:\n{}", out.header);
    // Both still have forward typedefs for pointer/opaque safety.
    assert!(has(&out, "typedef struct Outer Outer;"), "{}", out.header);
    assert!(has(&out, "typedef struct Inner Inner;"), "{}", out.header);
}

#[test]
fn pointer_cycle_between_records_stays_valid_via_forward_typedefs() {
    let request = HeaderRequest::new(win())
        .record(RecordDecl::repr_c(
            "A",
            vec![FieldDecl::new(
                "b",
                TnType::ptr(TnType::Named("B".to_string())),
            )],
        ))
        .record(RecordDecl::repr_c(
            "B",
            vec![FieldDecl::new(
                "a",
                TnType::ptr(TnType::Named("A".to_string())),
            )],
        ));
    let out = generate_header(&request);
    assert!(out.is_ok(), "{:?}", codes(&out));
    assert!(has(&out, "typedef struct A A;"), "{}", out.header);
    assert!(has(&out, "typedef struct B B;"), "{}", out.header);
    assert!(has(&out, "struct A {"), "{}", out.header);
    assert!(has(&out, "struct B {"), "{}", out.header);
}

// ---------------------------------------------------------------------------
// Target-specific C spelling
// ---------------------------------------------------------------------------

#[test]
fn c_long_spelling_differs_by_profile() {
    let function = || {
        FunctionDecl::import(
            "take_long",
            vec![ParamDecl::new("value", TnType::CInt(CInt::Long))],
            TnType::Unit,
        )
    };
    let ms = generate_header(&HeaderRequest::new(win()).function(function()));
    let gnu = generate_header(&HeaderRequest::new(linux()).function(function()));

    assert!(
        ms.is_ok() && gnu.is_ok(),
        "{:?} {:?}",
        codes(&ms),
        codes(&gnu)
    );
    assert!(has(&ms, "void take_long(int32_t value);"), "{}", ms.header);
    assert!(
        has(&gnu, "void take_long(int64_t value);"),
        "{}",
        gnu.header
    );
    assert_ne!(ms.header, gnu.header);
}

#[test]
fn c_size_t_spells_as_size_t_on_both_profiles() {
    let function = || {
        FunctionDecl::import(
            "take_size",
            vec![ParamDecl::new("n", TnType::CInt(CInt::SizeT))],
            TnType::Unit,
        )
    };
    for target in [win(), linux()] {
        let out = generate_header(&HeaderRequest::new(target).function(function()));
        assert!(has(&out, "size_t n"), "{}", out.header);
    }
}

#[test]
fn c_ptrdiff_t_spells_as_ptrdiff_t_with_stddef() {
    let function = FunctionDecl::import(
        "take_diff",
        vec![ParamDecl::new("delta", TnType::CInt(CInt::PtrdiffT))],
        TnType::Unit,
    );
    let out = generate_header(&HeaderRequest::new(win()).function(function));
    assert!(out.is_ok(), "{:?}", codes(&out));
    assert!(has(&out, "ptrdiff_t delta"), "{}", out.header);
    assert!(!has(&out, "intptr_t delta"), "{}", out.header);
    assert!(has(&out, "#include <stddef.h>"), "{}", out.header);
}

// ---------------------------------------------------------------------------
// Opaque forward declarations
// ---------------------------------------------------------------------------

#[test]
fn opaque_record_emits_forward_declaration_only() {
    let out = generate_header(&HeaderRequest::new(win()).record(RecordDecl::opaque("sqlite3")));
    assert!(out.is_ok(), "{:?}", codes(&out));
    assert!(
        has(&out, "typedef struct sqlite3 sqlite3;"),
        "{}",
        out.header
    );
    assert!(!has(&out, "struct sqlite3 {"), "{}", out.header);
}

#[test]
fn opaque_record_used_through_pointer_is_admitted() {
    let request = HeaderRequest::new(win())
        .record(RecordDecl::opaque("sqlite3"))
        .function(FunctionDecl::import(
            "sqlite3_open",
            vec![
                ParamDecl::new("filename", TnType::ptr(TnType::U8)),
                ParamDecl::new("out_db", TnType::ptr(TnType::Named("sqlite3".to_string()))),
            ],
            TnType::I32,
        ));
    let out = generate_header(&request);
    assert!(out.is_ok(), "{:?}", codes(&out));
    assert!(
        has(
            &out,
            "int32_t sqlite3_open(uint8_t *filename, sqlite3 *out_db);"
        ),
        "{}",
        out.header
    );
}

// ---------------------------------------------------------------------------
// Rejection of ineligible declarations (49A symmetry)
// ---------------------------------------------------------------------------

#[test]
fn slice_parameter_is_rejected_with_e4905() {
    let request = HeaderRequest::new(win()).function(FunctionDecl::import(
        "process",
        vec![ParamDecl::new("values", TnType::slice(TnType::U8))],
        TnType::Unit,
    ));
    let out = generate_header(&request);
    assert!(!out.is_ok());
    assert!(codes(&out).contains(&"E4905"), "{:?}", codes(&out));
    assert!(out.header.is_empty(), "no partial header: {}", out.header);
}

#[test]
fn aggregate_by_value_parameter_is_rejected_with_e4906() {
    let request = HeaderRequest::new(win())
        .record(RecordDecl::repr_c(
            "Vec2C",
            vec![
                FieldDecl::new("x", TnType::F32),
                FieldDecl::new("y", TnType::F32),
            ],
        ))
        .function(FunctionDecl::import(
            "process",
            vec![ParamDecl::new("value", TnType::Named("Vec2C".to_string()))],
            TnType::Unit,
        ));
    let out = generate_header(&request);
    assert!(codes(&out).contains(&"E4906"), "{:?}", codes(&out));
}

#[test]
fn opaque_by_value_is_rejected_with_e4908() {
    let request = HeaderRequest::new(win())
        .record(RecordDecl::opaque("sqlite3"))
        .function(FunctionDecl::import(
            "use_by_value",
            vec![ParamDecl::new("db", TnType::Named("sqlite3".to_string()))],
            TnType::Unit,
        ));
    let out = generate_header(&request);
    assert!(codes(&out).contains(&"E4908"), "{:?}", codes(&out));
}

#[test]
fn needs_drop_record_field_is_rejected_with_e4907() {
    // Inner is `@repr(C)` but owns heap state through its `[T]` field, so
    // Outer's inline field fails `CReprEligible` with E4907 (spec §3.3).
    // (S17: a `string` field is `Copyable` and drop-free now; Phase 54 rev 17:
    // `Slice<T>` is a drop-free view, so the owning field is the owned `[T]`.)
    let request = HeaderRequest::new(win())
        .record(RecordDecl::repr_c(
            "Inner",
            vec![FieldDecl::new("s", TnType::owned_slice(TnType::I32))],
        ))
        .record(RecordDecl::repr_c(
            "Outer",
            vec![FieldDecl::new("inner", TnType::Named("Inner".to_string()))],
        ));
    let out = generate_header(&request);
    let codes = codes(&out);
    assert!(codes.contains(&"E4907"), "{codes:?}");
    assert!(codes.contains(&"E4905"), "{codes:?}");
}

#[test]
fn misplaced_symbol_on_record_is_rejected_with_e4902() {
    let mut record = RecordDecl::repr_c("Thing", vec![FieldDecl::new("x", TnType::I32)]);
    record.attributes.push(Attribute::symbol("thing"));
    let out = generate_header(&HeaderRequest::new(win()).record(record));
    assert!(codes(&out).contains(&"E4902"), "{:?}", codes(&out));
}

#[test]
fn malformed_empty_symbol_is_rejected_with_e4902() {
    let mut function = FunctionDecl::import("f", Vec::new(), TnType::Unit);
    function.attributes.push(Attribute::symbol(""));
    let out = generate_header(&HeaderRequest::new(win()).function(function));
    assert!(codes(&out).contains(&"E4902"), "{:?}", codes(&out));
}

#[test]
fn generic_extern_is_rejected_with_e4901() {
    let mut function = FunctionDecl::import(
        "generic_ffi",
        vec![ParamDecl::new("value", TnType::I32)],
        TnType::Unit,
    );
    function.generics = 1;
    let out = generate_header(&HeaderRequest::new(win()).function(function));
    assert!(codes(&out).contains(&"E4901"), "{:?}", codes(&out));
}

#[test]
fn non_total_direct_true_and_char_are_rejected() {
    let request = HeaderRequest::new(win())
        .function(FunctionDecl::import(
            "b",
            vec![ParamDecl::new("flag", TnType::Bool)],
            TnType::Unit,
        ))
        .function(FunctionDecl::import(
            "c",
            vec![ParamDecl::new("ch", TnType::Char)],
            TnType::Unit,
        ));
    let out = generate_header(&request);
    let codes = codes(&out);
    assert!(codes.contains(&"E4905"), "{codes:?}");
}

#[test]
fn unresolved_named_record_is_rejected() {
    let request = HeaderRequest::new(win()).function(FunctionDecl::import(
        "f",
        vec![ParamDecl::new(
            "p",
            TnType::ptr(TnType::Named("Ghost".to_string())),
        )],
        TnType::Unit,
    ));
    let out = generate_header(&request);
    assert!(codes(&out).contains(&"E4905"), "{:?}", codes(&out));
}

#[test]
fn native_function_is_validated_against_the_native_set() {
    // The request IR must express `extern(native)`; otherwise the declaration
    // is silently validated against the C table and a native boundary outside
    // the narrow v1 set is never diagnosed. `Slice<u8>` is E4912 under the
    // native set and E4905 under the C table.
    let function = FunctionDecl::import(
        "native_thing",
        vec![ParamDecl::new("values", TnType::slice(TnType::U8))],
        TnType::Unit,
    )
    .with_abi(FunctionAbi::Native);
    let out = generate_header(&HeaderRequest::new(win()).function(function));
    assert!(!out.is_ok(), "{:?}", codes(&out));
    assert!(codes(&out).contains(&"E4912"), "{:?}", codes(&out));
    assert!(!codes(&out).contains(&"E4905"), "{:?}", codes(&out));
}

// ---------------------------------------------------------------------------
// Linkage visibility
// ---------------------------------------------------------------------------

#[test]
fn internal_bodyful_definition_is_validated_but_not_emitted() {
    let mut function = FunctionDecl::import(
        "internal_thing",
        vec![ParamDecl::new("value", TnType::I32)],
        TnType::Unit,
    );
    function.has_body = true;
    function.linkage = Linkage::Internal;

    let out = generate_header(&HeaderRequest::new(win()).function(function));
    assert!(out.is_ok(), "{:?}", codes(&out));
    assert!(!has(&out, "internal_thing"), "{}", out.header);
    assert_eq!(out.not_emitted, vec!["internal_thing".to_string()]);
    // §8.2 SPEC-GAP: the omission is also surfaced as an informational note so
    // a caller that only renders diagnostics still sees it.
    assert!(
        out.diagnostics
            .iter()
            .any(|d| d.message.contains("omitted from the generated header")),
        "{:?}",
        out.diagnostics
    );
}

#[test]
fn external_export_bodyful_definition_is_emitted() {
    let function = FunctionDecl::export(
        "callback",
        vec![ParamDecl::new("value", TnType::I32)],
        TnType::Unit,
    );
    let out = generate_header(&HeaderRequest::new(win()).function(function));
    assert!(out.is_ok(), "{:?}", codes(&out));
    assert!(has(&out, "void callback(int32_t value);"), "{}", out.header);
}

// ---------------------------------------------------------------------------
// Target resolution
// ---------------------------------------------------------------------------

#[test]
fn resolve_target_accepts_the_two_profiles() {
    assert_eq!(
        resolve_target(Some("x86_64-pc-windows-msvc")).unwrap(),
        win()
    );
    assert_eq!(
        resolve_target(Some("x86_64-unknown-linux-gnu")).unwrap(),
        linux()
    );
}

#[test]
fn resolve_target_rejects_unknown_with_e4909() {
    let err = resolve_target(Some("aarch64-apple-darwin")).unwrap_err();
    assert_eq!(err.code, "E4909");
}

// ---------------------------------------------------------------------------
// IR surface
// ---------------------------------------------------------------------------

#[test]
fn header_ir_records_opaque_and_function_items() {
    let request = HeaderRequest::new(win())
        .record(RecordDecl::opaque("Handle"))
        .function(FunctionDecl::import("f", Vec::new(), TnType::Unit));
    let out = generate_header(&request);
    assert!(out.is_ok(), "{:?}", codes(&out));
    assert_eq!(out.ir.items.len(), 2);
    assert!(matches!(out.ir.items[0], ffi_gen::CItem::Opaque { .. }));
    assert!(matches!(out.ir.items[1], ffi_gen::CItem::Function { .. }));
    // `render` reproduces the same text.
    assert_eq!(ffi_gen::render(&out.ir), out.header);
}

#[test]
fn two_selected_records_with_one_name_are_e4903() {
    // CR-ffi-gen-03: the second declaration used to overwrite the first's
    // synthetic DefId, so the header had two conflicting `struct Dup` bodies.
    let first = RecordDecl::repr_c("Dup", vec![FieldDecl::new("a", TnType::I32)]);
    let second = RecordDecl::repr_c("Dup", vec![FieldDecl::new("b", TnType::F64)]);
    let request = HeaderRequest::new(win()).record(first).record(second);
    let out = generate_header(&request);
    assert!(!out.is_ok(), "expected a failed run: {:?}", codes(&out));
    assert!(codes(&out).contains(&"E4903"), "{:?}", codes(&out));
    assert!(out.header.is_empty(), "no partial header: {}", out.header);
}

#[test]
fn a_fieldless_repr_c_record_is_validated() {
    // CR-ffi-gen-04: the empty field list no longer short-circuits validation.
    let record = RecordDecl::repr_c("Empty", Vec::new());
    let request = HeaderRequest::new(win()).record(record);
    let out = generate_header(&request);
    assert!(out.is_ok(), "{:?}", codes(&out));
    assert!(has(&out, "struct Empty"), "header was:\n{}", out.header);
}
