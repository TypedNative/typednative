//! Phase 49B/49D standalone CLI surfaces (spec §6.1, §8).
//!
//! `tn translate-c` translates a C header to TypedNative source; the emitted
//! source is expected to pass the 49A validator, which these tests exercise by
//! feeding it back through `tn check`. `tn gen-c-header` is the deterministic
//! 49D surface: it selects every top-level `extern(C)` declaration in a file,
//! reports the selection, and emits a C header through `ffi-gen`.

use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

/// Creates a fresh per-test tree under the workspace `target/` directory.
fn tree(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = repo_root().join("target").join("tn_tests").join(name);
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create tree");
    for (relative, text) in files {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create tree dir");
        }
        std::fs::write(&path, text).expect("write tree file");
    }
    root
}

/// Runs `tn <args>` in `cwd` and returns `(success, stdout, stderr, code)`.
fn tn(cwd: &Path, args: &[&str]) -> (bool, String, String, Option<i32>) {
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(cwd)
        .args(args)
        .output()
        .expect("launch tn");
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
        output.status.code(),
    )
}

const API_H: &str = "\
typedef struct TnPoint { int x; int y; } TnPoint;
TnPoint *tn_make(int x, int y);
int tn_add(int a, int b);
";

// ---------------------------------------------------------------------------
// 49B: `tn translate-c`
// ---------------------------------------------------------------------------

#[test]
fn translate_c_emits_typednative_source() {
    let dir = tree("tn_translate_c_basic", &[("api.h", API_H)]);
    let (ok, stdout, stderr, code) = tn(
        &dir,
        &[
            "translate-c",
            "api.h",
            "--target",
            "x86_64-pc-windows-msvc",
            "-o",
            "-",
        ],
    );
    assert!(ok, "translate-c failed: {stderr}\n{code:?}");
    assert!(stdout.contains("@repr(C)\nstruct TnPoint {"), "{stdout}");
    assert!(stdout.contains("x: c_int,"), "{stdout}");
    assert!(
        stdout.contains("extern(C) function tn_add(read a: c_int, read b: c_int): c_int;"),
        "{stdout}"
    );
    assert!(
        stdout.contains("extern(C) function tn_make(read x: c_int, read y: c_int): Ptr<TnPoint>;"),
        "{stdout}"
    );
}

#[test]
fn translate_c_writes_beside_header_by_default() {
    let dir = tree("tn_translate_c_default_out", &[("api.h", API_H)]);
    let (ok, _, stderr, _) = tn(
        &dir,
        &[
            "translate-c",
            "api.h",
            "--target",
            "x86_64-unknown-linux-gnu",
        ],
    );
    assert!(ok, "translate-c failed: {stderr}");
    let generated = dir.join("api.tn");
    assert!(generated.is_file(), "expected {}", generated.display());
    let text = std::fs::read_to_string(&generated).unwrap();
    assert!(text.contains("target x86_64-unknown-linux-gnu"), "{text}");
}

/// The generated source must pass the 49A ABI validator: feeding it back
/// through `tn check` is the integration proof (a bare `const`/`extern(C)`
/// module type-checks without linking).
#[test]
fn translated_source_passes_the_49a_validator() {
    let dir = tree("tn_translate_c_validator", &[("api.h", API_H)]);
    let (ok, _, stderr, _) = tn(
        &dir,
        &["translate-c", "api.h", "--target", "x86_64-pc-windows-msvc"],
    );
    assert!(ok, "translate-c failed: {stderr}");
    let (ok, stdout, stderr, _) = tn(&dir, &["check", "api.tn"]);
    assert!(
        ok,
        "generated source failed `tn check`:\n{stdout}\n{stderr}"
    );
}

/// Phase 49 §3.8/§6.6: the generated source spells the target-correct `c_*`
/// aliases, and the compiler resolves them per target. `c_long` is the only
/// profile-dependent alias — `i64` on LP64 (Linux) and `i32` on LLP64
/// (Windows) — so a program that assumes one width is a type error (**E0301**)
/// on the other target instead of silently miscompiling.
#[test]
fn c_long_alias_resolves_per_target() {
    // The width is pinned by passing `c_long` to an `i32` parameter. Since Phase 52 rev 3 an exact widening
    // is implicit, so `i32 -> i64` no longer distinguishes the two models; a narrowing `i64 -> i32` still
    // does (it stays E0301).
    let source = "function takes(read v: i32): void { }\n\
                  function main(): void { let a: c_long = 0; takes(a); }\n";
    let dir = tree("tn_c_long_alias", &[("as_i32.tn", source)]);
    // LLP64: `c_long` is `i32`, so the call type-checks.
    let (ok, stdout, stderr, _) = tn(
        &dir,
        &[
            "check",
            "as_i32.tn",
            "--target-triple",
            "x86_64-pc-windows-msvc",
        ],
    );
    assert!(ok, "`c_long` should be `i32` on LLP64:\n{stdout}\n{stderr}");
    // LP64: `c_long` is `i64`, so the same call would narrow and is E0301.
    let (ok, stdout, stderr, _) = tn(
        &dir,
        &[
            "check",
            "as_i32.tn",
            "--target-triple",
            "x86_64-unknown-linux-gnu",
        ],
    );
    assert!(!ok, "`c_long` should be `i64` on LP64:\n{stdout}\n{stderr}");
    assert!(
        stdout.contains("E0301") || stderr.contains("E0301"),
        "expected E0301:\n{stdout}\n{stderr}"
    );
}

#[test]
fn translate_c_unsupported_target_is_e4909() {
    let dir = tree("tn_translate_c_bad_target", &[("api.h", API_H)]);
    let (ok, _, stderr, code) = tn(
        &dir,
        &[
            "translate-c",
            "api.h",
            "--target",
            "aarch64-apple-darwin",
            "-o",
            "-",
        ],
    );
    assert!(!ok, "expected an unsupported-target failure");
    assert!(stderr.contains("E4909"), "missing E4909:\n{stderr}");
    assert_eq!(code, Some(1), "diagnostic errors exit 1");
}

#[test]
fn translate_c_union_is_e4916() {
    let dir = tree(
        "tn_translate_c_union",
        &[("union.h", "union U { int a; float b; };\nint f(int x);\n")],
    );
    let (ok, _, stderr, code) = tn(
        &dir,
        &[
            "translate-c",
            "union.h",
            "--target",
            "x86_64-pc-windows-msvc",
            "-o",
            "-",
        ],
    );
    assert!(!ok, "expected a union rejection");
    assert!(stderr.contains("E4916"), "missing E4916:\n{stderr}");
    assert_eq!(code, Some(1));
}

/// CR-driver-05: a 49B failure is rendered by `diag::render_human` in the frozen
/// phase-00 §5.2 form (`error[CODE]: message`), not by `ffi-c`'s own `Display`
/// (which spelled `error: CODE: message (origin)`). `ffi-c` diagnostics carry no
/// span, so the origin stays in the message instead of a location prefix.
#[test]
fn translate_c_renders_diagnostics_in_the_frozen_human_form() {
    let dir = tree(
        "tn_translate_c_human_diag",
        &[("union.h", "union U { int a; float b; };\nint f(int x);\n")],
    );
    let (ok, _, stderr, _) = tn(
        &dir,
        &[
            "translate-c",
            "union.h",
            "--target",
            "x86_64-pc-windows-msvc",
            "-o",
            "-",
        ],
    );
    assert!(!ok, "expected a union rejection");
    assert!(
        stderr.contains("error[E4916]: "),
        "expected the frozen `level[code]: message` form:\n{stderr}"
    );
    assert!(
        !stderr.contains("error: E4916"),
        "the ad-hoc `error: CODE: message` form must be gone:\n{stderr}"
    );
    assert!(
        stderr.contains("primary header"),
        "the declaration origin must survive:\n{stderr}"
    );
}

/// CR-driver-05: `--json` renders the frozen phase-00 §5.2 schema, so a caller of
/// that schema can drive the 49B surface too.
#[test]
fn translate_c_accepts_json_and_renders_the_frozen_schema() {
    let dir = tree(
        "tn_translate_c_json",
        &[("union.h", "union U { int a; float b; };\nint f(int x);\n")],
    );
    let (ok, _, stderr, code) = tn(
        &dir,
        &[
            "translate-c",
            "union.h",
            "--target",
            "x86_64-pc-windows-msvc",
            "--json",
            "-o",
            "-",
        ],
    );
    assert!(!ok, "expected a union rejection");
    assert_eq!(code, Some(1));
    let json = stderr
        .lines()
        .find(|line| line.starts_with('['))
        .unwrap_or_else(|| panic!("no JSON line in stderr:\n{stderr}"));
    assert!(json.ends_with(']'), "expected a JSON array:\n{json}");
    assert!(json.contains("\"level\":\"error\""), "{json}");
    assert!(json.contains("\"code\":\"E4916\""), "{json}");
    assert!(json.contains("\"message\":\""), "{json}");
    assert!(json.contains("\"spans\":["), "{json}");
}

#[test]
fn translate_c_required_function_pointer_is_e4922() {
    let dir = tree(
        "tn_translate_c_required_unsupported",
        &[(
            "fp.h",
            "typedef void (*callback)(int);\nvoid reg(callback cb);\n",
        )],
    );
    let (ok, _, stderr, code) = tn(
        &dir,
        &[
            "translate-c",
            "fp.h",
            "--target",
            "x86_64-pc-windows-msvc",
            "-o",
            "-",
        ],
    );
    assert!(!ok, "expected a reachability failure");
    assert!(stderr.contains("E4922"), "missing E4922:\n{stderr}");
    assert_eq!(code, Some(1));
}

/// `-U`/`--clang` are accepted for CLI parity but the bounded 49B frontend does
/// not consume them; the CLI reports the limitation rather than pretending.
#[test]
fn translate_c_records_inert_parity_flags() {
    let dir = tree("tn_translate_c_parity", &[("api.h", API_H)]);
    let (ok, _, stderr, _) = tn(
        &dir,
        &[
            "translate-c",
            "api.h",
            "--target",
            "x86_64-pc-windows-msvc",
            "-U",
            "FOO",
            "--clang",
            "clang",
            "--sysroot",
            "sys",
            "-o",
            "-",
        ],
    );
    assert!(ok, "translate-c failed: {stderr}");
    assert!(stderr.contains("does not preprocess"), "{stderr}");
    assert!(stderr.contains("--clang"), "{stderr}");
    assert!(stderr.contains("--sysroot"), "{stderr}");
}

// ---------------------------------------------------------------------------
// 49D: `tn gen-c-header`
// ---------------------------------------------------------------------------

#[test]
fn gen_c_header_round_trips_translated_source() {
    let dir = tree("tn_gen_c_header_roundtrip", &[("api.h", API_H)]);
    let (ok, _, stderr, _) = tn(
        &dir,
        &["translate-c", "api.h", "--target", "x86_64-pc-windows-msvc"],
    );
    assert!(ok, "translate-c failed: {stderr}");

    let (ok, _, stderr, _) = tn(&dir, &["gen-c-header", "api.tn", "-o", "api.gen.h"]);
    assert!(ok, "gen-c-header failed: {stderr}");
    // The selection is deterministic and reported.
    assert!(
        stderr.contains(
            "selected 3 declaration(s): record TnPoint, function tn_make, function tn_add"
        ),
        "report missing:\n{stderr}"
    );
    let header = std::fs::read_to_string(dir.join("api.gen.h")).unwrap();
    assert!(
        header.contains("typedef struct TnPoint TnPoint;"),
        "{header}"
    );
    assert!(
        header.contains("int32_t tn_add(int32_t a, int32_t b);"),
        "{header}"
    );
    assert!(
        header.contains("TnPoint * tn_make(int32_t x, int32_t y);"),
        "{header}"
    );
}

#[test]
fn gen_c_header_propagates_symbol_override_and_target_spelling() {
    let source = "\
@symbol(\"tn_receive\") extern(C) function receive(read p: Ptr<u8>, read n: usize): void;
";
    let dir = tree("tn_gen_c_header_symbol", &[("lib.tn", source)]);
    let (ok, stdout, stderr, _) = tn(&dir, &["gen-c-header", "lib.tn", "-o", "-"]);
    assert!(ok, "gen-c-header failed: {stderr}");
    assert!(stdout.contains("#include <stdint.h>"), "{stdout}");
    assert!(stdout.contains("#include <stddef.h>"), "{stdout}");
    assert!(
        stdout.contains("void tn_receive(uint8_t *p, size_t n);"),
        "{stdout}"
    );
}

#[test]
fn gen_c_header_rejects_slice_with_e4905() {
    let dir = tree(
        "tn_gen_c_header_slice",
        &[(
            "slice.tn",
            "extern(C) function process(read values: Slice<u8>): void;\n",
        )],
    );
    let (ok, _, stderr, code) = tn(&dir, &["gen-c-header", "slice.tn", "-o", "out.h"]);
    assert!(!ok, "expected an ineligible declaration to fail");
    assert!(stderr.contains("E4905"), "missing E4905:\n{stderr}");
    assert_eq!(code, Some(1));
    assert!(
        !dir.join("out.h").exists(),
        "all-or-nothing: no partial header may be written"
    );
}

/// CR-driver-05: `gen-c-header` already owns a `SourceMap`, so a parse failure is
/// rendered with the frozen `file:line:col: error[CODE]: message` prefix and the
/// caret underline instead of the bare `error[CODE]: message` it used to print.
#[test]
fn gen_c_header_parse_errors_use_the_human_renderer() {
    let dir = tree(
        "tn_gen_c_header_parse_diag",
        &[("bad.tn", "extern(C) function broken(:\n")],
    );
    let (ok, _, stderr, code) = tn(&dir, &["gen-c-header", "bad.tn", "-o", "-"]);
    assert!(!ok, "expected a parse failure");
    assert_eq!(code, Some(1));
    assert!(
        stderr.contains("bad.tn:1:"),
        "expected the frozen `file:line:col:` prefix:\n{stderr}"
    );
    assert!(stderr.contains("error[E"), "{stderr}");
    assert!(
        stderr.contains('^'),
        "expected the caret underline:\n{stderr}"
    );
}

/// CR-driver-05: a CLI lowering failure (a type outside the 49D allow-list) now
/// carries a reserved code and the offending declaration's span, so `--json`
/// emits the frozen schema instead of a bare text line.
#[test]
fn gen_c_header_json_reports_a_lowering_failure_with_its_span() {
    let source = "extern(C) function bad(read t: (i32, i32)): void;\n";
    let dir = tree("tn_gen_c_header_json", &[("b.tn", source)]);
    let (ok, _, stderr, code) = tn(&dir, &["gen-c-header", "b.tn", "--json", "-o", "-"]);
    assert!(!ok, "expected a lowering failure");
    assert_eq!(code, Some(1));
    let json = stderr
        .lines()
        .find(|line| line.starts_with('['))
        .unwrap_or_else(|| panic!("no JSON line in stderr:\n{stderr}"));
    assert!(json.ends_with(']'), "expected a JSON array:\n{json}");
    assert!(json.contains("\"code\":\"E4905\""), "{json}");
    assert!(json.contains("\"file\":\"b.tn\""), "{json}");
    assert!(json.contains("\"line\":1"), "{json}");
}

/// CR-driver-05: the 49A validator's diagnostics now point at the declaration
/// they came from (the CLI used to hand `ffi-gen` a dummy span at the file
/// start), so the failure is anchored at the `extern(C)` line, not at 1:1.
#[test]
fn gen_c_header_validator_diagnostics_are_anchored_at_the_declaration() {
    let source = "\
@repr(u8)
enum Color { Red, Green, Blue }

extern(C) function get_color(): Color;
";
    let dir = tree("tn_gen_c_header_anchor", &[("e.tn", source)]);
    let (ok, _, stderr, _) = tn(&dir, &["gen-c-header", "e.tn", "-o", "-"]);
    assert!(!ok, "expected an inbound E4911");
    assert!(stderr.contains("E4911"), "{stderr}");
    assert!(
        stderr.contains("e.tn:4:"),
        "expected the diagnostic at the declaration line:\n{stderr}"
    );
}

#[test]
fn gen_c_header_selects_only_extern_c_declarations() {
    let source = "\
function internal_only(): i32 { return 0; }
struct Plain { x: i32 }
extern(C) function kept(): void;
";
    let dir = tree("tn_gen_c_header_selection", &[("mix.tn", source)]);
    let (ok, stdout, stderr, _) = tn(&dir, &["gen-c-header", "mix.tn", "-o", "-"]);
    assert!(ok, "gen-c-header failed: {stderr}");
    assert!(
        stderr.contains("selected 1 declaration(s): function kept"),
        "unexpected selection:\n{stderr}"
    );
    assert!(stdout.contains("void kept(void);"), "{stdout}");
    assert!(!stdout.contains("internal_only"), "{stdout}");
    assert!(!stdout.contains("Plain"), "{stdout}");
}

/// Phase 49 rev 19 (§8.2, A49-17): a selected bodyful `extern(C)` definition is
/// `ExternalExport`, so the header declares it under its linker symbol, which is
/// the `@symbol` value when present and the declaration name otherwise.
#[test]
fn gen_c_header_declares_bodyful_extern_c_definition() {
    let source = "extern(C) function callback(read v: i32): void {\n}\n\
                  @symbol(\"c_handler\")\n\
                  extern(C) function handler(read v: i32): void {\n}\n";
    let dir = tree("tn_gen_c_header_bodyful", &[("body.tn", source)]);
    let (ok, stdout, stderr, _) = tn(&dir, &["gen-c-header", "body.tn", "-o", "-"]);
    assert!(ok, "gen-c-header failed: {stderr}");
    assert!(!stderr.contains("not linker-visible"), "{stderr}");
    assert!(stdout.contains("callback("), "{stdout}");
    assert!(stdout.contains("c_handler("), "{stdout}");
    assert!(!stdout.contains(" handler("), "{stdout}");
}

/// Review Important 1: an `extern(C) function(…) -> T` is a distinct C
/// function-pointer type; the real 49A validator decides eligibility and an
/// eligible one is emitted with the target-specific declarator.
#[test]
fn gen_c_header_emits_function_pointer_declarators() {
    let source = "\
extern(C) function register_cb(read cb: extern(C) function(i32) -> void): void;
extern(C) function get_cb(): extern(C) function(i32) -> void;
";
    let dir = tree("tn_gen_c_header_fnptr", &[("fp.tn", source)]);
    let (ok, stdout, stderr, _) = tn(&dir, &["gen-c-header", "fp.tn", "-o", "-"]);
    assert!(ok, "gen-c-header failed: {stderr}");
    assert!(
        stdout.contains("void register_cb(void (*cb)(int32_t a0));"),
        "{stdout}"
    );
    assert!(
        stdout.contains("void (*get_cb(void))(int32_t a0);"),
        "{stdout}"
    );
}

/// An `extern(native)` function pointer is not a direct C value; the validator
/// rejects it with E4905 rather than the CLI inventing a spelling.
#[test]
fn gen_c_header_rejects_native_function_pointer_with_e4905() {
    let source = "extern(C) function use(read cb: extern(native) function(i32) -> void): void;\n";
    let dir = tree("tn_gen_c_header_native_fnptr", &[("fp.tn", source)]);
    let (ok, _, stderr, code) = tn(&dir, &["gen-c-header", "fp.tn", "-o", "-"]);
    assert!(!ok, "expected rejection");
    assert!(stderr.contains("E4905"), "{stderr}");
    assert_eq!(code, Some(1));
}

/// Review Important 2: a fieldless `@repr(iN/uN)` enum in a signature lowers to
/// its backing integer and is accepted outbound.
#[test]
fn gen_c_header_lowers_repr_enum_to_backing_integer() {
    let source = "\
@repr(i32)
enum Color { RED, GREEN }

extern(C) function paint(read c: Color): void;
";
    let dir = tree("tn_gen_c_header_enum", &[("e.tn", source)]);
    let (ok, stdout, stderr, _) = tn(&dir, &["gen-c-header", "e.tn", "-o", "-"]);
    assert!(ok, "gen-c-header failed: {stderr}");
    assert!(stdout.contains("void paint(int32_t c);"), "{stdout}");
    assert!(stderr.contains("Color"), "enum must be reported: {stderr}");
}

/// The inbound totality rule is the validator's: a non-total `@repr` enum
/// return (a bodyless import's return is inbound) is E4911.
#[test]
fn gen_c_header_rejects_non_total_inbound_enum_with_e4911() {
    let source = "\
@repr(u8)
enum Color { Red, Green, Blue }

extern(C) function get_color(): Color;
";
    let dir = tree("tn_gen_c_header_enum_inbound", &[("e.tn", source)]);
    let (ok, _, stderr, code) = tn(&dir, &["gen-c-header", "e.tn", "-o", "-"]);
    assert!(!ok, "expected rejection");
    assert!(stderr.contains("E4911"), "{stderr}");
    assert_eq!(code, Some(1));
    // The selection report precedes the failure (review minor).
    assert!(stderr.contains("selected 1 declaration(s)"), "{stderr}");
}

/// Review minor: the selection report must be present even on a lowering
/// failure that happens before header generation.
#[test]
fn gen_c_header_reports_selection_after_lowering_failure() {
    let source = "extern(C) function bad(read t: (i32, i32)): void;\n";
    let dir = tree("tn_gen_c_header_report_fail", &[("b.tn", source)]);
    let (ok, _, stderr, code) = tn(&dir, &["gen-c-header", "b.tn", "-o", "-"]);
    assert!(!ok, "expected a lowering failure");
    assert_eq!(code, Some(1));
    assert!(
        stderr.contains("selected 1 declaration(s): function bad"),
        "the selection report must precede the failure:\n{stderr}"
    );
}

/// Review minor: `emit-c-header` is a documented alias of `gen-c-header`.
#[test]
fn emit_c_header_alias_is_accepted() {
    let source = "extern(C) function kept(): void;\n";
    let dir = tree("tn_emit_c_header_alias", &[("lib.tn", source)]);
    let (ok, stdout, stderr, _) = tn(&dir, &["emit-c-header", "lib.tn", "-o", "-"]);
    assert!(ok, "emit-c-header failed: {stderr}");
    assert!(stdout.contains("void kept(void);"), "{stdout}");
}

/// Review minor: the 49D default output is a `.h` beside the input.
#[test]
fn gen_c_header_default_output_is_beside_input() {
    let source = "extern(C) function kept(): void;\n";
    let dir = tree("tn_gen_c_header_default_out", &[("lib.tn", source)]);
    let (ok, _, stderr, _) = tn(&dir, &["gen-c-header", "lib.tn"]);
    assert!(ok, "gen-c-header failed: {stderr}");
    let generated = dir.join("lib.h");
    assert!(generated.is_file(), "expected {}", generated.display());
    let header = std::fs::read_to_string(&generated).unwrap();
    assert!(header.contains("void kept(void);"), "{header}");
}

// ---------------------------------------------------------------------------
// CLI hygiene (review minor)
// ---------------------------------------------------------------------------

#[test]
fn translate_c_malformed_args_exit_2() {
    let dir = tree("tn_translate_c_hygiene", &[("api.h", API_H)]);
    let (ok, _, _, code) = tn(&dir, &["translate-c"]);
    assert!(!ok, "missing HEADER must fail");
    assert_eq!(code, Some(2));
    let (ok, _, _, code) = tn(&dir, &["translate-c", "api.h", "--target"]);
    assert!(!ok, "missing `--target` value must fail");
    assert_eq!(code, Some(2));
    let (ok, _, _, code) = tn(&dir, &["translate-c", "api.h", "extra.h"]);
    assert!(!ok, "extra input must fail");
    assert_eq!(code, Some(2));
}

#[test]
fn gen_c_header_malformed_args_exit_2() {
    let dir = tree(
        "tn_gen_c_header_hygiene",
        &[("lib.tn", "extern(C) function f(): void;\n")],
    );
    let (ok, _, _, code) = tn(&dir, &["gen-c-header"]);
    assert!(!ok, "missing FILE must fail");
    assert_eq!(code, Some(2));
    let (ok, _, _, code) = tn(&dir, &["gen-c-header", "lib.tn", "-o"]);
    assert!(!ok, "missing `-o` value must fail");
    assert_eq!(code, Some(2));
}

#[test]
fn phase_49_help_exits_zero() {
    let dir = tree("tn_49_help", &[]);
    let (ok, stdout, _, _) = tn(&dir, &["translate-c", "--help"]);
    assert!(ok, "translate-c --help must exit 0");
    assert!(stdout.contains("tn translate-c"), "{stdout}");
    let (ok, stdout, _, _) = tn(&dir, &["gen-c-header", "--help"]);
    assert!(ok, "gen-c-header --help must exit 0");
    assert!(stdout.contains("tn gen-c-header"), "{stdout}");
}

// ---------------------------------------------------------------------------
// Review Important 3: prelude-name collision (recorded limitation)
// ---------------------------------------------------------------------------

/// A realistic libc-shaped name (`abs`) translates successfully — the emitted
/// source passes the 49A ABI validator, which `ffi-c` runs internally — but the
/// standalone module then collides with the std prelude under `tn check`
/// (**E0203**). This documents the behavior rather than hiding it.
#[test]
fn translate_c_prelude_collision_is_reported_by_tn_check() {
    let dir = tree(
        "tn_translate_c_prelude_collision",
        &[("abs.h", "int abs(int x);\n")],
    );
    let (ok, _, stderr, _) = tn(
        &dir,
        &["translate-c", "abs.h", "--target", "x86_64-pc-windows-msvc"],
    );
    assert!(
        ok,
        "49B translation (and its 49A validation) must pass: {stderr}"
    );
    let generated = dir.join("abs.tn");
    assert!(generated.is_file());
    let (ok, stdout, stderr, _) = tn(&dir, &["check", "abs.tn"]);
    assert!(!ok, "the prelude collision must be visible");
    let combined = format!("{stdout}\n{stderr}");
    assert!(combined.contains("E0203"), "{combined}");
}
