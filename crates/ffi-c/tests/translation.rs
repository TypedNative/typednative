//! Integration tests for Phase 49B C translation: accepted mapping, every
//! strict rejection (E4915-E4922), target-correct widths, reachability, and a
//! TypedNative parser round-trip of the generated source.

use std::path::PathBuf;

use ffi_c::{
    resolve_target, translate_header, translate_source, TargetProfile, TranslateOptions,
    Translation,
};

fn w() -> TargetProfile {
    TargetProfile::WindowsMsvc
}

fn l() -> TargetProfile {
    TargetProfile::LinuxGnu
}

fn t(src: &str, profile: TargetProfile) -> Translation {
    translate_source("test.h", src, &TranslateOptions::new(profile))
}

fn has(t: &Translation, code: &str) -> bool {
    t.codes().contains(&code)
}

/// The generated source must be valid TypedNative syntax (parser round-trip).
fn assert_parses(source: &str) {
    let mut sm = span::SourceMap::new();
    let id = sm.add("generated.tn", source);
    let parsed = parser::parse(&sm, id);
    assert!(
        parsed.errors.is_empty(),
        "generated source did not parse: {:#?}\n---\n{source}",
        parsed.errors
    );
}

#[test]
fn accepted_scalars_pointers_records_functions_macros() {
    let header = r#"
        typedef unsigned int uint;
        typedef struct Point { int x; int y; } Point;
        typedef struct sqlite3 sqlite3;
        int abs(int x);
        struct Point *make_point(int x, int y);
        sqlite3 *open_db(const char *path);
        #define SQLITE_OK 0
        #define SQLITE_MAGIC 0x1234u
    "#;
    let tr = t(header, w());
    assert!(tr.is_ok(), "diagnostics: {:?}", tr.diagnostics);
    let src = &tr.source;
    assert!(src.contains("@repr(C)\nstruct Point {"), "{src}");
    assert!(src.contains("x: c_int,"), "{src}");
    assert!(
        src.contains("@opaque\n@repr(C)\nstruct sqlite3 { }"),
        "{src}"
    );
    assert!(
        src.contains("extern(C) function abs(read x: c_int): c_int;"),
        "{src}"
    );
    assert!(src.contains("const SQLITE_OK = 0;"), "{src}");
    assert!(src.contains("const SQLITE_MAGIC = 0x1234;"), "{src}");
    assert_parses(src);
}

#[test]
fn target_correct_long_widths() {
    // `long`/`unsigned long` are the only C integer types whose width differs by
    // profile (Windows LLP64 i32/u32, Linux LP64 i64/u64). The translator emits
    // the target-independent `c_long`/`c_ulong` alias on both, so the generated
    // binding no longer bakes one profile's width (Phase 49 §3.8/§6.6).
    let header = "long f(long a, unsigned long b);";
    let win = t(header, w());
    assert!(win.is_ok(), "{:?}", win.diagnostics);
    assert!(
        win.source
            .contains("extern(C) function f(read a: c_long, read b: c_ulong): c_long;"),
        "{}",
        win.source
    );

    let lin = t(header, l());
    assert!(lin.is_ok(), "{:?}", lin.diagnostics);
    let decl = "extern(C) function f(read a: c_long, read b: c_ulong): c_long;";
    assert!(win.source.contains(decl), "{}", win.source);
    assert!(lin.source.contains(decl), "{}", lin.source);
}

#[test]
fn enum_maps_to_target_underlying_integer_and_constants() {
    let header = "enum Color { RED, GREEN = 3 };\nenum Color get_color(void);";
    let win = t(header, w());
    assert!(win.is_ok(), "{:?}", win.diagnostics);
    assert!(win.source.contains("const RED = 0;"), "{}", win.source);
    assert!(win.source.contains("const GREEN = 3;"), "{}", win.source);
    assert!(
        win.source.contains("extern(C) function get_color(): i32;"),
        "{}",
        win.source
    );

    // Linux makes an all-non-negative enum unsigned (Itanium ABI).
    let lin = t(header, l());
    assert!(lin.is_ok(), "{:?}", lin.diagnostics);
    assert!(
        lin.source.contains("extern(C) function get_color(): u32;"),
        "{}",
        lin.source
    );
}

#[test]
fn fixed_array_field_and_nested_record() {
    let header = r#"
        typedef struct Inner { int v; } Inner;
        typedef struct Outer { Inner inner; int data[4]; } Outer;
        void use(Outer *o);
    "#;
    let tr = t(header, w());
    assert!(tr.is_ok(), "{:?}", tr.diagnostics);
    assert!(tr.source.contains("inner: Inner,"), "{}", tr.source);
    assert!(tr.source.contains("data: [c_int; 4],"), "{}", tr.source);
    assert_parses(&tr.source);
}

#[test]
fn union_is_e4916() {
    let tr = t("union U { int a; float b; };\nint f(int x);", w());
    assert!(has(&tr, "E4916"), "{:?}", tr.diagnostics);
    assert!(tr.source.is_empty());
}

#[test]
fn anonymous_union_member_is_e4916() {
    let tr = t("struct S { union { int a; float b; }; int c; };", w());
    assert!(has(&tr, "E4916"), "{:?}", tr.diagnostics);
}

#[test]
fn bitfield_is_e4917() {
    let tr = t("struct Flags { unsigned a : 1; unsigned b : 3; };", w());
    assert!(has(&tr, "E4917"), "{:?}", tr.diagnostics);
}

#[test]
fn variadic_is_e4918() {
    let tr = t("int printf(const char *fmt, ...);", w());
    assert!(has(&tr, "E4918"), "{:?}", tr.diagnostics);
}

#[test]
fn cpp_is_e4919() {
    let tr = t("class Widget { public: int x; };", w());
    assert!(has(&tr, "E4919"), "{:?}", tr.diagnostics);
}

#[test]
fn extern_cpp_linkage_is_e4919() {
    let tr = t("extern \"C++\" { int f(int); }", w());
    assert!(has(&tr, "E4919"), "{:?}", tr.diagnostics);
}

#[test]
fn anonymous_struct_is_e4920() {
    let tr = t("struct { int x; } g;", w());
    assert!(has(&tr, "E4920"), "{:?}", tr.diagnostics);
}

#[test]
fn anonymous_struct_member_is_e4920() {
    let tr = t("struct Outer { struct { int x; }; int y; };", w());
    assert!(has(&tr, "E4920"), "{:?}", tr.diagnostics);
}

#[test]
fn static_inline_definition_is_rejected_not_imported() {
    // A `static inline` C definition has no linker symbol; registering it as a
    // bodyless import would reference a symbol that does not exist (and could
    // silently bind to an unrelated one). Strict 49B diagnoses it (E4922).
    let tr = t("static inline int add(int a, int b) { return a + b; }", w());
    assert!(!tr.is_ok(), "{:?}", tr.diagnostics);
    assert!(has(&tr, "E4922"), "{:?}", tr.diagnostics);
    assert!(tr.source.is_empty(), "{}", tr.source);
    assert!(
        !tr.source.contains("function add"),
        "definition must not become an import: {}",
        tr.source
    );
}

#[test]
fn function_definition_is_rejected() {
    // Any C function definition is outside the §6.3 declaration mapping.
    let tr = t("int add(int a, int b) { return a + b; }", w());
    assert!(!tr.is_ok(), "{:?}", tr.diagnostics);
    assert!(has(&tr, "E4922"), "{:?}", tr.diagnostics);
    assert!(tr.source.is_empty(), "{}", tr.source);
}

#[test]
fn overflowing_enum_constant_is_rejected() {
    // `0xFFFFFFFFFFFFFFFF` does not fit `i64`; a fallback value would be a
    // silently wrong binding.
    let tr = t("enum E { BIG = 0xFFFFFFFFFFFFFFFF };", w());
    assert!(!tr.is_ok(), "{:?}", tr.diagnostics);
    assert!(has(&tr, "E4922"), "{:?}", tr.diagnostics);
    assert!(tr.source.is_empty(), "{}", tr.source);
}

#[test]
fn unknown_identifier_enum_constant_is_rejected() {
    let tr = t("enum E { A = UNDEFINED_MACRO, B };", w());
    assert!(!tr.is_ok(), "{:?}", tr.diagnostics);
    assert!(has(&tr, "E4922"), "{:?}", tr.diagnostics);
    assert!(tr.source.is_empty(), "{}", tr.source);
}

#[test]
fn enum_constant_expression_is_rejected() {
    // A constant expression the bounded parser cannot fold must not fall back.
    let tr = t("enum E { A = 1 + 2, B };", w());
    assert!(!tr.is_ok(), "{:?}", tr.diagnostics);
    assert!(has(&tr, "E4922"), "{:?}", tr.diagnostics);
    assert!(tr.source.is_empty(), "{}", tr.source);
}

#[test]
fn enum_constant_referencing_a_prior_enumerator_is_accepted() {
    // The supported form: an explicit constant that is a prior enumerator or a
    // literal must still translate.
    let tr = t("enum E { A = 3, B = A, C };", w());
    assert!(tr.is_ok(), "{:?}", tr.diagnostics);
    assert!(tr.source.contains("const A = 3;"), "{}", tr.source);
    assert!(tr.source.contains("const B = 3;"), "{}", tr.source);
    assert!(tr.source.contains("const C = 4;"), "{}", tr.source);
}

#[test]
fn function_like_macro_is_e4921() {
    let tr = t("#define MAX(a, b) ((a) > (b) ? (a) : (b))", w());
    assert!(has(&tr, "E4921"), "{:?}", tr.diagnostics);
}

#[test]
fn unrepresentable_object_macro_is_e4921() {
    let tr = t("#define VERSION PACKAGE_VERSION", w());
    assert!(has(&tr, "E4921"), "{:?}", tr.diagnostics);
}

#[test]
fn function_pointer_typedef_is_e4922() {
    let tr = t("typedef void (*callback)(int);", w());
    assert!(has(&tr, "E4922"), "{:?}", tr.diagnostics);
}

#[test]
fn bool_parameter_is_e4922() {
    let tr = t("_Bool f(int x);", w());
    assert!(has(&tr, "E4922"), "{:?}", tr.diagnostics);
}

#[test]
fn unknown_required_type_is_e4922() {
    let tr = t("size_t_unknown f(void);", w());
    assert!(has(&tr, "E4922"), "{:?}", tr.diagnostics);
}

#[test]
fn aggregate_by_value_parameter_is_e4906() {
    let header = "typedef struct V { float x; float y; } V;\nvoid process(V v);";
    let tr = t(header, w());
    assert!(has(&tr, "E4906"), "{:?}", tr.diagnostics);
}

#[test]
fn aggregate_return_is_e4906() {
    let header = "typedef struct V { float x; float y; } V;\nV make(void);";
    let tr = t(header, w());
    assert!(has(&tr, "E4906"), "{:?}", tr.diagnostics);
}

#[test]
fn opaque_by_value_field_is_e4908() {
    let header = "typedef struct sqlite3 sqlite3;\nstruct Wrapper { sqlite3 db; };";
    let tr = t(header, w());
    assert!(has(&tr, "E4908"), "{:?}", tr.diagnostics);
}

#[test]
fn bool_field_is_e4905() {
    // A `_Bool` field is rejected upstream as E4922 (unrepresentable name);
    // this test documents that the translation never silently accepts it.
    let header = "struct S { _Bool flag; };";
    let tr = t(header, w());
    assert!(!tr.is_ok(), "{:?}", tr.diagnostics);
    assert!(has(&tr, "E4922"), "{:?}", tr.diagnostics);
}

/// CR-ffi-c-06: a primary-header globals is not part of the selected surface
/// in v1 (the `extern(C) let` binding is a 49A remaining item, phase-49 §12.3
/// L10), so it is ignored instead of failing the whole translation. A real
/// header carries `extern int errno;`/`extern FILE *stdin;` next to the binding
/// under test, and failing on those made the importer unusable.
#[test]
fn primary_globals_are_not_selected() {
    let header = "extern int errno;\n\
                  extern struct V { float x; float y; } global_v;\n\
                  int advanced(int x);";
    let tr = t(header, w());
    assert!(tr.is_ok(), "{:?}", tr.diagnostics);
    assert!(!has(&tr, "E4915"), "{:?}", tr.diagnostics);
    assert!(!has(&tr, "E4922"), "{:?}", tr.diagnostics);
    // The unrelated function is still bound; the globals are simply absent.
    assert!(tr.source.contains("advanced"), "{}", tr.source);
    assert!(!tr.source.contains("errno"), "{}", tr.source);
    assert!(!tr.source.contains("global_v"), "{}", tr.source);
}

#[test]
fn unsupported_target_is_e4909() {
    assert!(resolve_target("x86_64-pc-windows-msvc").is_ok());
    assert!(resolve_target("x86_64-unknown-linux-gnu").is_ok());
    let err = resolve_target("aarch64-apple-darwin").unwrap_err();
    assert_eq!(err.code, "E4909");
}

#[test]
fn required_vs_unused_included_unsupported() {
    let dir = temp_dir("ffi_c_reachability");
    let bad = dir.join("bad.h");
    let main = dir.join("main.h");
    std::fs::write(&bad, "union U { int a; float b; };\n").unwrap();

    // Unused: the included union must not fail translation.
    std::fs::write(&main, "#include \"bad.h\"\nint good(int x);\n").unwrap();
    let mut options = TranslateOptions::new(w());
    options.include_paths.push(dir.clone());
    let tr = translate_header(&main, &options);
    assert!(
        tr.is_ok(),
        "unused included union failed: {:?}",
        tr.diagnostics
    );
    assert!(
        tr.source.contains("extern(C) function good"),
        "{}",
        tr.source
    );

    // Required: a selected binding uses the union type -> deterministic E4922.
    std::fs::write(&main, "#include \"bad.h\"\nunion U *get_u(void);\n").unwrap();
    let tr2 = translate_header(&main, &options);
    assert!(has(&tr2, "E4922"), "{:?}", tr2.diagnostics);
    assert!(
        !has(&tr2, "E4916"),
        "included union must not be E4916: {:?}",
        tr2.diagnostics
    );
}

#[test]
fn opaque_pointer_is_accepted() {
    let header = "typedef struct sqlite3 sqlite3;\nsqlite3 *open_db(const char *path);\nvoid close_db(sqlite3 *db);";
    let tr = t(header, w());
    assert!(tr.is_ok(), "{:?}", tr.diagnostics);
    assert!(tr.source.contains("Ptr<sqlite3>"), "{}", tr.source);
    assert_parses(&tr.source);
}

#[test]
fn symbol_override_for_reserved_name() {
    // A C function named `match` (a TypedNative contextual word) is renamed with
    // an `@symbol` preserving the linker name.
    let tr = t("int match(const char *s);", w());
    assert!(tr.is_ok(), "{:?}", tr.diagnostics);
    assert!(tr.source.contains("@symbol(\"match\")"), "{}", tr.source);
    assert!(tr.source.contains("function c_match("), "{}", tr.source);
    assert_parses(&tr.source);
}

#[test]
fn duplicate_diagnostics_are_stable() {
    let tr = t("union U { int a; };\nunion U duplicate_use(void);", w());
    // The primary union is reported once (E4916), not once per use.
    let e4916 = tr.diagnostics.iter().filter(|d| d.code == "E4916").count();
    assert_eq!(e4916, 1, "{:?}", tr.diagnostics);
}

#[test]
fn fixture_basic_header_matches_expected_tn() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let header = dir.join("basic.h");
    let expected = std::fs::read_to_string(dir.join("basic.expected.tn")).unwrap();
    let tr = translate_header(&header, &TranslateOptions::new(w()));
    assert!(tr.is_ok(), "{:?}", tr.diagnostics);
    let got = tr.source.replace("\r\n", "\n");
    let want = expected.replace("\r\n", "\n");
    assert_eq!(got, want);
    assert_parses(&tr.source);
}

#[test]
fn short_int_spellings_do_not_bind_the_int_keyword() {
    let header = "short int f(void);\nunsigned short int g(void);\nsigned short int h(void);\nlong int i(void);\nlong long int j(void);";
    let tr = t(header, w());
    assert!(tr.is_ok(), "{:?}", tr.diagnostics);
    assert!(
        tr.source.contains("extern(C) function f(): c_short;"),
        "{}",
        tr.source
    );
    assert!(
        tr.source.contains("extern(C) function g(): c_ushort;"),
        "{}",
        tr.source
    );
    assert!(
        tr.source.contains("extern(C) function h(): c_short;"),
        "{}",
        tr.source
    );
    assert!(
        tr.source.contains("extern(C) function i(): c_long;"),
        "{}",
        tr.source
    );
    assert!(
        tr.source.contains("extern(C) function j(): c_longlong;"),
        "{}",
        tr.source
    );
    assert_parses(&tr.source);
}

#[test]
fn keyword_named_tag_is_sanitized_and_round_trips() {
    let header = "struct match { int x; int y; };\nstruct match *get_match(void);";
    let tr = t(header, w());
    assert!(tr.is_ok(), "{:?}", tr.diagnostics);
    assert!(tr.source.contains("struct c_match {"), "{}", tr.source);
    assert!(tr.source.contains("Ptr<c_match>"), "{}", tr.source);
    assert_parses(&tr.source);
}

#[test]
fn trailing_qualifiers_are_not_the_declarator_name() {
    let tr = t("int const f(void);\nchar signed g(void);", w());
    assert!(tr.is_ok(), "{:?}", tr.diagnostics);
    assert!(
        tr.source.contains("extern(C) function f(): c_int;"),
        "{}",
        tr.source
    );
    assert!(
        tr.source.contains("extern(C) function g(): c_schar;"),
        "{}",
        tr.source
    );
    assert_parses(&tr.source);
}

#[test]
fn wchar_t_matches_target_signedness() {
    let win = t("wchar_t f(void);", w());
    assert!(win.is_ok(), "{:?}", win.diagnostics);
    assert!(win.source.contains("function f(): u16;"), "{}", win.source);

    let lin = t("wchar_t f(void);", l());
    assert!(lin.is_ok(), "{:?}", lin.diagnostics);
    assert!(lin.source.contains("function f(): i32;"), "{}", lin.source);
}

#[test]
fn include_guard_macro_is_skipped() {
    let header = "#ifndef FOO_H\n#define FOO_H\nint f(void);\n#endif";
    let tr = t(header, w());
    assert!(tr.is_ok(), "{:?}", tr.diagnostics);
    assert!(tr.source.contains("function f()"), "{}", tr.source);
}

#[test]
fn missing_header_yields_no_source() {
    let path = PathBuf::from("definitely/not/here/nope.h");
    let tr = translate_header(&path, &TranslateOptions::new(w()));
    assert!(!tr.is_ok());
    assert!(tr.source.is_empty(), "{}", tr.source);
    assert!(has(&tr, "E4922"), "{:?}", tr.diagnostics);
}

#[test]
fn include_cycles_terminate_and_do_not_duplicate() {
    let dir = temp_dir("ffi_c_cycle");
    std::fs::write(dir.join("a.h"), "#include \"b.h\"\nint a_fn(int x);\n").unwrap();
    std::fs::write(dir.join("b.h"), "#include \"a.h\"\nint b_fn(int x);\n").unwrap();
    let mut options = TranslateOptions::new(w());
    options.include_paths.push(dir.clone());
    let tr = translate_header(&dir.join("a.h"), &options);
    assert!(tr.is_ok(), "{:?}", tr.diagnostics);
    assert_eq!(
        tr.source.matches("function a_fn(").count(),
        1,
        "{}",
        tr.source
    );
    assert_eq!(
        tr.source.matches("function b_fn(").count(),
        0,
        "included declarations must not be selected: {}",
        tr.source
    );

    // A self-including header must also terminate.
    let selfinc = dir.join("self.h");
    std::fs::write(&selfinc, "#include \"self.h\"\nint s_fn(int x);\n").unwrap();
    let tr2 = translate_header(&selfinc, &options);
    assert!(tr2.is_ok(), "{:?}", tr2.diagnostics);
    assert_eq!(
        tr2.source.matches("function s_fn(").count(),
        1,
        "{}",
        tr2.source
    );
}

/// Phase 49C: the observed-dependency set and the `export` surface an
/// integrated C import consumes.
#[test]
fn observed_includes_and_export_surface() {
    let dir = temp_dir("ffi_c_49c");
    std::fs::write(dir.join("config.h"), "#define K 1\n").unwrap();
    std::fs::write(
        dir.join("api.h"),
        "#include \"config.h\"\nint call(int x);\n",
    )
    .unwrap();
    let mut options = TranslateOptions::new(w());
    options.export_declarations = true;
    let tr = translate_header(&dir.join("api.h"), &options);
    assert!(tr.is_ok(), "{:?}", tr.diagnostics);
    assert!(
        tr.source.contains("export extern(C) function call"),
        "{}",
        tr.source
    );
    assert_eq!(
        tr.observed_includes.len(),
        2,
        "the primary header and its include are observed: {:?}",
        tr.observed_includes
    );
    assert!(tr.observed_includes.iter().any(|p| p.ends_with("config.h")));
    assert!(tr.observed_includes.iter().any(|p| p.ends_with("api.h")));
}

/// CR-ffi-c-05: a backslash-newline continuation is spliced before the source
/// is split into lines, so a multi-line `#define` is one logical line. Before
/// the fix the continuation lines leaked into the declaration stream (the
/// macro itself became unrepresentable and the leaked line was parsed as a
/// real declaration).
#[test]
fn line_continuations_are_spliced() {
    let header = "#define ANSWER \\\n    42\nint kept(void);\n";
    let tr = t(header, w());
    assert!(tr.is_ok(), "diagnostics: {:?}", tr.diagnostics);
    assert!(tr.source.contains("const ANSWER = 42;"), "{}", tr.source);
    assert!(tr.source.contains("kept"), "{}", tr.source);
}

/// CR-ffi-c-03: conditional compilation picks one branch. Before this, both
/// branches of an `#if`/`#else` were translated and their declarations merged,
/// which is not a valid header.
#[test]
fn conditional_compilation_selects_the_active_branch() {
    let header = "#if 0\n\
                  int dropped_zero(void);\n\
                  #else\n\
                  int kept_else(void);\n\
                  #endif\n\
                  int after(void);";
    let tr = t(header, w());
    assert!(tr.is_ok(), "{:?}", tr.diagnostics);
    assert!(!tr.source.contains("dropped_zero"), "{}", tr.source);
    assert!(tr.source.contains("kept_else"), "{}", tr.source);
    assert!(tr.source.contains("after"), "{}", tr.source);

    // The include-guard idiom with `#ifndef`/`#define`: the body is active and
    // the macro is recorded, so the second spelling would be skipped.
    let guard = "#ifndef API_H\n\
                 #define API_H\n\
                 int guarded(void);\n\
                 #endif";
    let tr = t(guard, w());
    assert!(tr.is_ok(), "{:?}", tr.diagnostics);
    assert!(tr.source.contains("guarded"), "{}", tr.source);
}

/// A `-D`-declared macro decides `#ifdef`/`#ifndef`/`defined(...)`.
#[test]
fn declared_macros_decide_conditionals() {
    let header = "#ifdef WIN32\n\
                  int windows_only(void);\n\
                  #else\n\
                  int portable(void);\n\
                  #endif\n\
                  #if defined(WIN32)\n\
                  int defined_form(void);\n\
                  #endif";
    let mut options = TranslateOptions::new(w());
    options.defines = vec![("WIN32".to_string(), None)];
    let with = translate_source("win.h", header, &options);
    assert!(with.is_ok(), "{:?}", with.diagnostics);
    assert!(with.source.contains("windows_only"), "{}", with.source);
    assert!(!with.source.contains("portable"), "{}", with.source);
    assert!(with.source.contains("defined_form"), "{}", with.source);

    let without = t(header, w());
    assert!(without.is_ok(), "{:?}", without.diagnostics);
    assert!(
        !without.source.contains("windows_only"),
        "{}",
        without.source
    );
    assert!(without.source.contains("portable"), "{}", without.source);
    assert!(
        !without.source.contains("defined_form"),
        "{}",
        without.source
    );
}

/// A condition the bounded frontend cannot evaluate is a clear rejection, never
/// a merge of both branches.
#[test]
fn an_unevaluable_condition_is_e4922() {
    let header = "#if __STDC_VERSION__ >= 201112L\n\
                  int modern(void);\n\
                  #endif";
    let tr = t(header, w());
    assert!(!tr.is_ok(), "{:?}", tr.diagnostics);
    assert!(has(&tr, "E4922"), "{:?}", tr.diagnostics);
    assert!(!tr.source.contains("modern"), "{}", tr.source);
}

/// CR-ffi-c-04: the include guard compares canonical paths, so two spellings of
/// one header (`sub/../config.h` and `config.h`) are parsed once. Rust's `Path`
/// equality already folds an interior `.`, but it keeps `..` and compares the
/// OS spelling, so those spellings used to be two different guards and the
/// header was parsed (and its declarations emitted) twice.
#[test]
fn includes_are_deduplicated_by_canonical_path() {
    let dir = temp_dir("ffi_c_include_dedupe");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("config.h"), "typedef struct Cfg { int x; } Cfg;\n").unwrap();
    std::fs::write(
        dir.join("api.h"),
        "#include \"config.h\"\n#include \"sub/../config.h\"\nCfg *make_cfg(void);\n",
    )
    .unwrap();
    let tr = translate_header(&dir.join("api.h"), &TranslateOptions::new(w()));
    assert!(tr.is_ok(), "{:?}", tr.diagnostics);
    assert_eq!(
        tr.observed_includes.len(),
        2,
        "api.h plus one config.h: {:?}",
        tr.observed_includes
    );
    assert_eq!(
        tr.source.matches("struct Cfg {").count(),
        1,
        "the record must be emitted once: {}",
        tr.source
    );
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(std::path::Path::parent)
        .expect("repo root")
        .join("target")
        .join("tn_tests")
        .join(format!("ffi_c_{tag}_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// CR-ffi-c-08: a C identifier spelled like a C++ keyword is not a C++
/// declaration. Only an item that *starts* with one of the four is.
#[test]
fn c_identifiers_named_after_cpp_keywords_are_accepted() {
    let header = "struct S { int template; };\nint namespace(int typename);";
    let tr = t(header, w());
    assert!(tr.is_ok(), "{:?}", tr.diagnostics);
    assert!(!has(&tr, "E4919"), "{:?}", tr.diagnostics);
    assert!(tr.source.contains("template"), "{}", tr.source);
    assert!(tr.source.contains("namespace"), "{}", tr.source);
    assert!(tr.source.contains("typename"), "{}", tr.source);
    assert_parses(&tr.source);
}

/// CR-ffi-c-09: a string or char macro keeps its literal; the old code recorded
/// a bogus `U32` scalar for it (and nothing consumed it).
#[test]
fn string_and_char_macros_emit_their_literal() {
    let header = "#define GREETING \"hello\"\n#define LETTER 'x'\n";
    let tr = t(header, w());
    assert!(tr.is_ok(), "{:?}", tr.diagnostics);
    assert!(tr.source.contains("GREETING"), "{}", tr.source);
    assert!(tr.source.contains("\"hello\""), "{}", tr.source);
    assert!(tr.source.contains("LETTER"), "{}", tr.source);
    assert!(tr.source.contains("'x'"), "{}", tr.source);
    assert_parses(&tr.source);
}
