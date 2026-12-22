//! Phase 49B — C translation (`tn translate-c`).
//!
//! This crate is a self-contained library implementation of the 49B surface
//! described by `docs/plans/phase-49-ffi-native-abi.md` §6:
//!
//! ```text
//! C header -> bounded C parser -> ForeignDecl IR
//!          -> Phase 49A validator (ty::abi)
//!          -> TypedNative extern(C) source
//! ```
//!
//! Strict mode examines the primary header plus the declarations selected for
//! binding and the types they require transitively (P49-11a). Unsupported
//! **unused** transitive declarations do not fail; an unsupported declaration
//! **required** by a selected binding fails deterministically with **E4922**.
//! Unions, bitfields, variadics, C++, anonymous structs, function-pointer
//! types, and unrepresentable macros are all rejected with E4916-E4922. A
//! `extern(C) let` binding is a 49A remaining item, so primary foreign
//! globals are not selected (phase-49 §12.3 L10) rather than failing the
//! whole translation (CR-ffi-c-06).
//!
//! The output surface is exactly what the 49A validator accepts: integer/float
//! scalars, `Ptr<T>`, complete `@repr(C)` records, incomplete `@opaque`
//! records, and bodyless `extern(C)` imports. Enum enumerators are emitted as
//! `const`s over their target-correct underlying integer (Phase 49 §3.4).
//! Target-correct C integer widths follow Table 3.8 for the two v1 profiles.
//!
//! # Frontend decision
//!
//! This increment uses a bounded hand-rolled C parser rather than Clang's JSON
//! AST. Phase 49 §6.1 / Plan P49-13 make the frontend mechanism INTERNAL; the
//! bounded parser keeps the crate deterministic and testable without spawning a
//! process. Bridging the same `ForeignDecl IR` to `clang -Xclang -ast-dump` is
//! a recorded follow-up.

pub mod analyze;
pub mod diagnostics;
pub mod emit;
pub mod ir;
pub mod lexer;
pub mod parser;

use std::path::{Path, PathBuf};

use diagnostics::*;

pub use analyze::{analyze, Analyzed};
pub use ir::{
    CInt, ForeignConstant, ForeignEnum, ForeignField, ForeignFnSig, ForeignFunction, ForeignGlobal,
    ForeignRecord, ForeignType, ForeignUnit, Origin, Scalar, TargetProfile, UnsupportedDecl,
    UnsupportedKind,
};
pub use parser::{parse_source, parse_translation_unit, ParseOptions, ParseOutput};

/// Options for a translation run (Phase 49 §6.1).
#[derive(Clone, Debug)]
pub struct TranslateOptions {
    pub target: TargetProfile,
    pub include_paths: Vec<PathBuf>,
    /// `-D NAME[=VALUE]` (accepted for CLI parity; the bounded parser does not
    /// evaluate defines — recorded limitation).
    pub defines: Vec<(String, Option<String>)>,
    /// `--std` value (metadata; recorded in the header comment).
    pub std: Option<String>,
    /// `--lang` value (metadata).
    pub lang: Option<String>,
    /// Mark every emitted declaration `export`, so an integrated C import's
    /// generated module is consumable from the importing module (Phase 49C
    /// §7.8). The standalone 49B CLI leaves this `false`.
    pub export_declarations: bool,
}

impl TranslateOptions {
    pub fn new(target: TargetProfile) -> Self {
        TranslateOptions {
            target,
            include_paths: Vec::new(),
            defines: Vec::new(),
            std: None,
            lang: None,
            export_declarations: false,
        }
    }

    fn parse_options(&self) -> ParseOptions {
        ParseOptions {
            include_paths: self.include_paths.clone(),
            target: self.target,
            defines: self
                .defines
                .iter()
                .map(|(name, _value)| name.clone())
                .collect(),
        }
    }
}

/// Resolves a `--target` spelling, or returns the **E4909** diagnostic for an
/// unsupported profile (Phase 49 §3.8).
pub fn resolve_target(triple: &str) -> Result<TargetProfile, TranslationDiagnostic> {
    TargetProfile::parse(triple).ok_or_else(|| {
        TranslationDiagnostic::new(
            E_UNSUPPORTED_TARGET,
            format!(
                "target `{triple}` is not one of the two supported v1 profiles \
                 (`x86_64-pc-windows-msvc`, `x86_64-unknown-linux-gnu`)"
            ),
            Origin::Primary,
        )
    })
}

/// The result of a translation run.
#[derive(Clone, Debug)]
pub struct Translation {
    /// The generated TypedNative source; empty when strict errors were produced.
    pub source: String,
    pub unit: ForeignUnit,
    pub analyzed: Analyzed,
    pub diagnostics: Vec<TranslationDiagnostic>,
    /// Every header opened during translation (primary first), the **observed
    /// dependency set** for Phase 49C cache identity (spec §7.5).
    pub observed_includes: Vec<PathBuf>,
}

impl Translation {
    /// True when no strict diagnostic was produced.
    pub fn is_ok(&self) -> bool {
        self.diagnostics.is_empty()
    }

    /// The distinct diagnostic codes produced, in first-seen order.
    pub fn codes(&self) -> Vec<&'static str> {
        let mut seen = Vec::new();
        for d in &self.diagnostics {
            if !seen.contains(&d.code) {
                seen.push(d.code);
            }
        }
        seen
    }
}

/// Translates an in-memory header.
pub fn translate_source(name: &str, source: &str, options: &TranslateOptions) -> Translation {
    let parse = parse_source(name, source, &options.parse_options());
    finish(parse, options)
}

/// Translates a header from disk, following quoted includes.
pub fn translate_header(path: &Path, options: &TranslateOptions) -> Translation {
    let parse = parse_translation_unit(path, &options.parse_options());
    finish(parse, options)
}

fn finish(parse: ParseOutput, options: &TranslateOptions) -> Translation {
    let analyzed = analyze(&parse.unit, options.target);
    let mut diagnostics = parse.diagnostics;
    diagnostics.extend(analyzed.diagnostics.clone());
    // De-duplicate identical diagnostics, preserving first-seen order.
    let mut unique: Vec<TranslationDiagnostic> = Vec::new();
    for d in diagnostics {
        if !unique
            .iter()
            .any(|u| u.code == d.code && u.message == d.message)
        {
            unique.push(d);
        }
    }
    // The emitted source is gated on the *merged* diagnostic set, including
    // parse-stage failures (tokenize failure, unreadable header), so a
    // `Translation` can never report errors while also returning source.
    let has_errors = !unique.is_empty();
    let source = if has_errors {
        String::new()
    } else {
        let mut text = emit::emit(&analyzed, &parse.unit, options.export_declarations);
        if !text.is_empty() {
            let meta = format!(
                "// target {} | std {} | lang {}\n",
                options.target.triple(),
                options.std.as_deref().unwrap_or("c11"),
                options.lang.as_deref().unwrap_or("c"),
            );
            text.insert_str(text.find('\n').map(|i| i + 1).unwrap_or(0), &meta);
        }
        text
    };
    Translation {
        source,
        unit: parse.unit,
        analyzed,
        diagnostics: unique,
        observed_includes: parse.observed_includes,
    }
}
