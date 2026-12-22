//! Unit tests of the checker (moved out of `check/mod.rs`, CR-ty-14).

use super::*;

fn codes_for(source: &str, triple: Option<&str>) -> Vec<String> {
    let mut sm = span::SourceMap::new();
    let src = sm.add("t.tn", source);
    let parsed = parser::parse(&sm, src);
    assert!(parsed.errors.is_empty(), "parse: {:?}", parsed.errors);
    let resolved = resolve::resolve(&parsed.ast, src);
    assert!(resolved.errors.is_empty(), "resolve: {:?}", resolved.errors);
    check_configured(&parsed.ast, &resolved.defs, &resolved.res, false, 4, triple)
        .errors
        .iter()
        .map(|d| d.code.clone())
        .collect()
}

/// A54-10: the width comes from the target triple, not the host.
#[test]
fn a_target_triple_names_the_pointer_width() {
    assert_eq!(pointer_bits_of_triple(Some("x86_64-pc-windows-msvc")), 64);
    assert_eq!(pointer_bits_of_triple(Some("aarch64-apple-darwin")), 64);
    assert_eq!(pointer_bits_of_triple(Some("i686-pc-windows-msvc")), 32);
    assert_eq!(pointer_bits_of_triple(Some("thumbv7em-none-eabi")), 32);
    assert_eq!(pointer_bits_of_triple(Some("wasm32-unknown-unknown")), 32);
    // An absent or unrecognized triple keeps the v1 64-bit default.
    assert_eq!(pointer_bits_of_triple(None), 64);
    assert_eq!(pointer_bits_of_triple(Some("unknown-arch")), 64);
}

/// A `usize` constant beyond the target's width is E0314 (never truncated),
/// and the same source is accepted for a 64-bit target.
#[test]
fn a_usize_constant_beyond_the_target_width_is_e0314() {
    let source = "const BIG: usize = 4294967296;\nfunction main(): void { print(0); }";
    let narrow = codes_for(source, Some("i686-pc-windows-msvc"));
    assert!(
        narrow.iter().any(|code| code == "E0314"),
        "32-bit target must reject the constant: {narrow:?}"
    );
    let wide = codes_for(source, Some("x86_64-pc-windows-msvc"));
    assert!(
        !wide.iter().any(|code| code == "E0314"),
        "64-bit target accepts it: {wide:?}"
    );
}
