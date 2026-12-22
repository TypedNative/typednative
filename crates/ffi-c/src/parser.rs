//! Bounded hand-rolled C declaration parser: C header -> `ForeignDecl IR`.
//!
//! Phase 49 §6.1 permits either a Clang frontend or a bounded parser
//! (Design §45 is implementation-defined; Plan P49-13 fixes the frontend
//! mechanism as INTERNAL). This increment uses the bounded parser so the crate
//! is self-contained, deterministic, and unit-testable without spawning a
//! process. The bridge to Clang is a recorded follow-up (see the crate report).
//!
//! Supported surface: scalar/float types and the common `<stdint.h>` typedefs,
//! pointers, complete and incomplete structs, `typedef`, fieldless enums,
//! bodyless function declarations, fixed arrays, and representable object-like
//! macros. Unions, bitfields, variadics, C++ declarations, anonymous structs,
//! function-pointer types, and unrepresentable macros are rejected strictly
//! with E4916-E4922.

use std::path::{Path, PathBuf};

use crate::diagnostics::*;
use crate::ir::*;
use crate::lexer::{tokenize, Tok};

/// Preprocessing options for include resolution and target-correct widths.
#[derive(Clone, Debug)]
pub struct ParseOptions {
    pub include_paths: Vec<PathBuf>,
    pub target: TargetProfile,
    /// Declared macro **names** (`-D NAME[=VALUE]`), plus every `#define` the
    /// translation itself sees. Conditional directives are evaluated against this
    /// set (CR-ffi-c-03); macro *values* are not substituted (phase-49 §12.3 L4).
    pub defines: Vec<String>,
}

impl Default for ParseOptions {
    fn default() -> Self {
        ParseOptions {
            include_paths: Vec::new(),
            target: TargetProfile::WindowsMsvc,
            defines: Vec::new(),
        }
    }
}

/// The result of parsing one translation unit.
#[derive(Clone, Debug, Default)]
pub struct ParseOutput {
    pub unit: ForeignUnit,
    pub diagnostics: Vec<TranslationDiagnostic>,
    /// Every header file opened while parsing the primary header, including the
    /// primary itself, in first-open order. These are the **observed
    /// dependencies** Phase 49C folds into the generator cache identity
    /// (spec §7.5/§7.6): a change to any opened file invalidates the result.
    pub observed_includes: Vec<PathBuf>,
}

/// Parses a header from disk, following quoted includes recursively.
pub fn parse_translation_unit(path: &Path, options: &ParseOptions) -> ParseOutput {
    let mut out = ParseOutput::default();
    let mut visited = Vec::new();
    let origin = Origin::Primary;
    parse_file(path, options, &origin, &mut visited, &mut out);
    out
}

/// Parses an in-memory translation unit (quoted includes resolve against the
/// current working directory when present, otherwise are skipped).
pub fn parse_source(_name: &str, source: &str, options: &ParseOptions) -> ParseOutput {
    let mut out = ParseOutput::default();
    let spliced = splice_continuations(source);
    let stripped = strip_comments(&spliced);
    // In-memory sources have no directory of their own; resolve includes from
    // the first configured include path (or the CWD).
    let base_dir = options
        .include_paths
        .first()
        .cloned()
        .unwrap_or_else(|| PathBuf::from("."));
    let mut visited = Vec::new();
    process_text(
        &stripped,
        &base_dir,
        options,
        &Origin::Primary,
        &mut visited,
        &mut out,
    );
    out
}

fn parse_file(
    path: &Path,
    options: &ParseOptions,
    origin: &Origin,
    visited: &mut Vec<PathBuf>,
    out: &mut ParseOutput,
) {
    // The guard compares the *canonical* path, so `./x.h` and `x.h` (or two
    // include roots that reach the same header) are parsed once and their
    // declarations are emitted once (CR-ffi-c-04). The path as written is kept
    // in `observed_includes`, because that is what the caller declared.
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if visited.contains(&canonical) {
        return;
    }
    visited.push(canonical);
    out.observed_includes.push(path.to_path_buf());
    let Ok(text) = std::fs::read_to_string(path) else {
        out.diagnostics.push(TranslationDiagnostic::new(
            E_REQUIRED_UNSUPPORTED,
            format!("could not read header `{}`", path.display()),
            origin.clone(),
        ));
        return;
    };
    let spliced = splice_continuations(&text);
    let stripped = strip_comments(&spliced);
    let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    process_text(&stripped, &dir, options, origin, visited, out);
}

/// C line splicing (C11 §5.1.1.2 phase 2): a backslash immediately followed by
/// a newline is deleted before the text is split into lines. Without it a
/// multi-line `#define` leaked its continuation lines into the declaration
/// stream as real declarations (CR-ffi-c-05).
fn splice_continuations(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut chars = source.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.peek() {
            Some('\n') => {
                chars.next();
            }
            Some('\r') => {
                chars.next();
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
            }
            _ => out.push('\\'),
        }
    }
    out
}

/// Splits a comment-free source into preprocessor directives and body text.
fn process_text(
    stripped: &str,
    dir: &Path,
    options: &ParseOptions,
    origin: &Origin,
    visited: &mut Vec<PathBuf>,
    out: &mut ParseOutput,
) {
    let mut body = String::new();
    // CR-ffi-c-03: the conditional-compilation stack. Each frame is
    // `(current branch active, some branch already taken)`; a region is active
    // when every enclosing frame is. Before this, both branches of an
    // `#if`/`#else` were translated and their declarations merged, which is not
    // a valid header.
    struct Frame {
        active: bool,
        taken: bool,
    }
    let mut conditionals: Vec<Frame> = Vec::new();
    let mut defines: std::collections::HashSet<String> = options.defines.iter().cloned().collect();
    for line in stripped.lines() {
        let active = conditionals.iter().all(|frame| frame.active);
        let trimmed = line.trim_start();
        let Some(rest) = trimmed.strip_prefix('#') else {
            if active {
                body.push_str(line);
                body.push('\n');
            }
            continue;
        };
        let rest = rest.trim_start();
        let (word, remainder) = split_word(rest);
        match word {
            "ifdef" | "ifndef" => {
                let name = remainder.trim();
                let defined = defines.contains(name);
                let active = if word == "ifdef" { defined } else { !defined };
                conditionals.push(Frame {
                    active,
                    taken: active,
                });
            }
            "if" => match evaluate_condition(remainder.trim(), &defines) {
                Some(value) => conditionals.push(Frame {
                    active: value,
                    taken: value,
                }),
                None => {
                    // Undecidable: the bounded frontend cannot pick a branch, and
                    // merging both is the defect. Reject the region plainly and
                    // skip it (the declarations inside are not translated).
                    out.diagnostics.push(TranslationDiagnostic::new(
                        E_REQUIRED_UNSUPPORTED,
                        format!(
                            "conditional directive `#if {}` cannot be evaluated by the bounded \
                             49B frontend; pass the needed macros with `-D` or drop the conditional \
                             (phase-49 §12.3 L3/L4)",
                            remainder.trim()
                        ),
                        origin.clone(),
                    ));
                    conditionals.push(Frame {
                        active: false,
                        taken: true,
                    });
                }
            },
            "elif" => {
                if let Some(frame) = conditionals.last_mut() {
                    if frame.taken {
                        frame.active = false;
                    } else {
                        let value = evaluate_condition(remainder.trim(), &defines).unwrap_or(false);
                        frame.active = value;
                        frame.taken = value;
                    }
                }
            }
            "else" => {
                if let Some(frame) = conditionals.last_mut() {
                    frame.active = !frame.taken;
                    frame.taken = true;
                }
            }
            "endif" => {
                conditionals.pop();
            }
            _ if !active => {}
            "define" => {
                // A macro definition makes later `#ifdef`/`#ifndef` answer
                // correctly (the include-guard idiom).
                if let Some(name) = remainder.trim().split(['(', ' ', '\t']).next() {
                    if !name.is_empty() {
                        defines.insert(name.to_string());
                    }
                }
                handle_define(remainder.trim_start(), origin, out);
            }
            "undef" => {
                defines.remove(remainder.trim());
                handle_directive(rest, dir, options, origin, visited, out);
            }
            _ => handle_directive(rest, dir, options, origin, visited, out),
        }
    }
    parse_body(&body, origin, options.target, out);
}

/// Evaluates the subset of `#if` conditions the bounded frontend can decide
/// (CR-ffi-c-03): a decimal integer, `defined(NAME)`/`defined NAME`, and their
/// `!` negation. Anything else is `None`, which the caller reports as an
/// unevaluable conditional rather than merging both branches.
fn evaluate_condition(text: &str, defines: &std::collections::HashSet<String>) -> Option<bool> {
    let text = text.trim();
    if let Some(inner) = text.strip_prefix('!') {
        return evaluate_condition(inner, defines).map(|value| !value);
    }
    if let Some(inner) = text
        .strip_prefix("defined(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        return Some(defines.contains(inner.trim()));
    }
    if let Some(inner) = text.strip_prefix("defined ") {
        return Some(defines.contains(inner.trim()));
    }
    if let Ok(value) = text.parse::<i64>() {
        return Some(value != 0);
    }
    None
}

fn handle_directive(
    rest: &str,
    dir: &Path,
    options: &ParseOptions,
    origin: &Origin,
    visited: &mut Vec<PathBuf>,
    out: &mut ParseOutput,
) {
    let (word, remainder) = split_word(rest);
    match word {
        "include" => handle_include(remainder.trim(), dir, options, origin, visited, out),
        "define" => handle_define(rest_after(rest, "define").trim_start(), origin, out),
        // Bounded: conditional directives, `#pragma`, `#undef`, `#line`,
        // `#error` are skipped; declarations are parsed as if all branches were
        // active. Recorded as a bounded-parser limitation in the report.
        _ => {}
    }
}

fn handle_include(
    spec: &str,
    dir: &Path,
    options: &ParseOptions,
    origin: &Origin,
    visited: &mut Vec<PathBuf>,
    out: &mut ParseOutput,
) {
    // Only quoted includes are resolved; system `<...>` includes are skipped
    // (their declarations surface only through required-type resolution).
    let Some(inner) = spec.strip_prefix('"').and_then(|s| s.split('"').next()) else {
        return;
    };
    let mut candidates = vec![dir.join(inner)];
    for root in &options.include_paths {
        candidates.push(root.join(inner));
    }
    for candidate in candidates {
        if candidate.is_file() {
            let included = Origin::Included(candidate.display().to_string());
            parse_file(&candidate, options, &included, visited, out);
            return;
        }
    }
    // Unresolved quoted include: ignored (a required type from it becomes
    // E4922 when referenced).
    let _ = origin;
}

fn handle_define(rest: &str, origin: &Origin, out: &mut ParseOutput) {
    // Function-like if `NAME(` appears with no whitespace between.
    let name_end = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    let name = &rest[..name_end];
    if name.is_empty() {
        return;
    }
    let after = &rest[name_end..];
    if after.starts_with('(') {
        out.unit.unsupported.insert(
            format!("macro:{name}"),
            UnsupportedDecl {
                kind: UnsupportedKind::Macro,
                origin: origin.clone(),
            },
        );
        return;
    }
    let body = after.trim();
    // Empty object-like macros (the include-guard idiom, e.g. `#define FOO_H`)
    // carry no value and are skipped rather than reported as unrepresentable.
    if body.is_empty() {
        return;
    }
    match representable_constant(body) {
        Some(literal) => out.unit.constants.push(ForeignConstant {
            name: name.to_string(),
            literal,
            origin: origin.clone(),
        }),
        None => {
            out.unit.unsupported.insert(
                format!("macro:{name}"),
                UnsupportedDecl {
                    kind: UnsupportedKind::Macro,
                    origin: origin.clone(),
                },
            );
        }
    }
}

/// Accepts a single integer/float/char/string literal, optionally signed and
/// parenthesized. Anything else is unrepresentable in strict v1.
fn representable_constant(body: &str) -> Option<String> {
    let mut body = body.trim().to_string();
    // Strip balanced outer parentheses repeatedly.
    loop {
        if body.starts_with('(') && body.ends_with(')') && balanced(&body) {
            body = body[1..body.len() - 1].trim().to_string();
        } else {
            break;
        }
    }
    if body.is_empty() {
        return None;
    }
    let toks = tokenize(&body).ok()?;
    let mut i = 0;
    let sign = match toks.get(i) {
        Some(Tok::Punct(p)) if p == "-" => {
            i += 1;
            "-"
        }
        Some(Tok::Punct(p)) if p == "+" => {
            i += 1;
            "+"
        }
        _ => "",
    };
    match (toks.get(i), i + 1 == toks.len()) {
        (Some(Tok::Number(n)), true) => {
            // CR-ffi-c-09: the scalar classification had no consumer (emit
            // writes the literal), and recording `U32` for a char/string macro
            // was wrong metadata. Only the literal is kept.
            let (literal, _) = classify_number(n)?;
            Some(format!("{sign}{literal}"))
        }
        (Some(Tok::Char(c)), true) => Some(c.clone()),
        (Some(Tok::Str(s)), true) => Some(s.clone()),
        _ => None,
    }
}

/// True when every `(` has a matching `)` with no prefix close.
fn balanced(s: &str) -> bool {
    let mut depth = 0i32;
    for c in s.chars() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0
}

fn classify_number(n: &str) -> Option<(String, Scalar)> {
    let lower = n.to_ascii_lowercase();
    let unsigned = lower.contains('u');
    let is_long = lower.contains('l');
    // Hexadecimal / binary integers (never floats).
    if lower.starts_with("0x") {
        let lit = n.trim_end_matches(['u', 'U', 'l', 'L']).to_string();
        let scalar = if is_long {
            if unsigned {
                Scalar::U64
            } else {
                Scalar::I64
            }
        } else if unsigned {
            Scalar::U32
        } else {
            Scalar::I32
        };
        return Some((lit, scalar));
    }
    if lower.starts_with("0b") {
        let core = n.trim_end_matches(['u', 'U', 'l', 'L']);
        let v =
            i64::from_str_radix(core.trim_start_matches("0b").trim_start_matches("0B"), 2).ok()?;
        return Some((
            v.to_string(),
            if unsigned { Scalar::U32 } else { Scalar::I32 },
        ));
    }
    let is_float = lower.contains('.') || lower.ends_with('f') || lower.contains('e');
    if is_float {
        let scalar = if lower.ends_with('f') {
            Scalar::F32
        } else {
            Scalar::F64
        };
        // Drop the C float suffix; TypedNative has no `f`/`F` suffix.
        let lit = if lower.ends_with('f') {
            n[..n.len() - 1].to_string()
        } else {
            n.to_string()
        };
        return Some((lit, scalar));
    }
    // Decimal (or C octal) integer. Octal is normalized to decimal so the
    // TypedNative lexer cannot reinterpret it.
    let core = n.trim_end_matches(['u', 'U', 'l', 'L']);
    let signed_scalar = if is_long {
        if unsigned {
            Scalar::U64
        } else {
            Scalar::I64
        }
    } else if unsigned {
        Scalar::U32
    } else {
        Scalar::I32
    };
    if core.len() > 1 && core.starts_with('0') {
        let v = i64::from_str_radix(&core[1..], 8).ok()?;
        return Some((v.to_string(), signed_scalar));
    }
    Some((core.to_string(), signed_scalar))
}

// ---------------------------------------------------------------------------
// Declaration parser
// ---------------------------------------------------------------------------

struct Parser<'a> {
    toks: Vec<Tok>,
    pos: usize,
    origin: Origin,
    target: TargetProfile,
    out: &'a mut ParseOutput,
    anon: u32,
    /// Set when a tagless struct definition was registered; cleared by an
    /// adopting typedef. If it survives the declaration it is **E4920**.
    pending_anon_record: Option<String>,
}

fn parse_body(body: &str, origin: &Origin, target: TargetProfile, out: &mut ParseOutput) {
    let Ok(toks) = tokenize(body) else {
        out.diagnostics.push(TranslationDiagnostic::new(
            E_REQUIRED_UNSUPPORTED,
            "bounded C parser could not tokenize the header (unterminated literal?)",
            origin.clone(),
        ));
        return;
    };
    // CR-ffi-c-08: a C++ *declaration* is rejected, not a legal C identifier
    // that happens to be spelled `class`/`template`/... . A C++ declaration
    // starts a top-level item with one of the four keywords; the same word as
    // a field, parameter or function name is ordinary C. `extern "C++"` is
    // handled per declaration below.
    if contains_cpp_declaration(&toks) {
        out.unit.unsupported.insert(
            "<cpp>".to_string(),
            UnsupportedDecl {
                kind: UnsupportedKind::Cpp,
                origin: origin.clone(),
            },
        );
        return;
    }
    let mut parser = Parser {
        toks,
        pos: 0,
        origin: origin.clone(),
        target,
        out,
        anon: 0,
        pending_anon_record: None,
    };
    parser.parse_items();
}

/// Whether the token stream declares C++ at a top-level item boundary.
fn contains_cpp_declaration(toks: &[Tok]) -> bool {
    let mut depth = 0usize;
    for (index, token) in toks.iter().enumerate() {
        match token {
            Tok::Punct(punct) if punct == "{" => depth += 1,
            Tok::Punct(punct) if punct == "}" => depth = depth.saturating_sub(1),
            Tok::Ident(name) if depth == 0 && is_item_start(toks, index) => {
                if matches!(
                    name.as_str(),
                    "class" | "namespace" | "template" | "typename"
                ) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn is_item_start(toks: &[Tok], index: usize) -> bool {
    index == 0
        || matches!(
            toks.get(index - 1),
            Some(Tok::Punct(punct)) if punct == ";" || punct == "}"
        )
}

impl Parser<'_> {
    fn parse_items(&mut self) {
        while self.pos < self.toks.len() {
            self.parse_declaration();
        }
    }

    fn parse_declaration(&mut self) {
        self.pending_anon_record = None;
        // C++ linkage or `extern "C++"`: reject the whole block.
        if self.at_ident("extern") && self.peek_str_is(1, "\"C++\"") {
            self.skip_to_semicolon_or_brace();
            self.out.unit.unsupported.insert(
                "<cpp>".to_string(),
                UnsupportedDecl {
                    kind: UnsupportedKind::Cpp,
                    origin: self.origin.clone(),
                },
            );
            return;
        }
        // `extern "C" { ... }` / `extern "C" decl` -> plain C declarations.
        if self.at_ident("extern") && self.peek_str_is(1, "\"C\"") {
            self.bump();
            self.bump();
            if self.at_punct("{") {
                self.bump();
                return;
            }
        }
        if self.at_punct("}") {
            self.bump();
            return;
        }
        if self.at_punct(";") {
            self.bump();
            return;
        }
        // Skip storage/qualifier/annotation tokens.
        let mut is_typedef = false;
        while let Some(id) = self.peek_ident().map(|s| s.to_string()) {
            match id.as_str() {
                "typedef" => {
                    is_typedef = true;
                    self.bump();
                }
                "extern" | "static" | "inline" | "register" | "auto" | "const" | "volatile"
                | "restrict" | "_Noreturn" | "__inline" | "__inline__" | "__forceinline"
                | "_Thread_local" | "__thread" | "_Atomic" => {
                    self.bump();
                }
                "__attribute__" | "__declspec" => {
                    self.bump();
                    self.skip_balanced_parens();
                }
                "__extension__" | "_Static_assert" | "static_assert" => {
                    self.skip_to_semicolon_or_brace();
                    return;
                }
                _ => break,
            }
        }

        // Base type.
        let base = self.parse_base_type();
        let BaseParse {
            ty: base_ty,
            forward_tag,
            forward_enum,
            unsupported,
        } = base;
        // A bare tag with no declarator is a forward declaration.
        if self.at_punct(";") {
            self.bump();
            if let Some(tag) = forward_tag {
                self.ensure_incomplete_record(&tag);
            }
            if let Some(tag) = forward_enum {
                let _ = tag;
            }
            if let Some((kind, name)) = unsupported {
                self.record_unsupported(kind, name);
            }
            self.resolve_pending_anon();
            return;
        }

        // Declarators (comma-separated).
        let mut first = true;
        loop {
            let shape = self.parse_declarator_take(base_ty.clone());
            // A `{` at the declarator position is a function *definition* (only
            // a function declarator can be followed by a body); a variable
            // initializer is `=`, and a bare declaration ends in `;`.
            let has_body = self.at_punct("{");
            self.apply_declaration(is_typedef, shape, first, has_body);
            first = false;
            if self.eat_punct(",") {
                // A second declarator shares the base; for an inline anonymous
                // record this would alias the same record, acceptable in v1.
                continue;
            }
            break;
        }
        self.skip_to_semicolon_or_brace();
        if let Some((kind, name)) = unsupported {
            self.record_unsupported(kind, name);
        }
        self.resolve_pending_anon();
    }

    /// A tagless struct that no typedef adopted is an anonymous C struct
    /// (**E4920**, Phase 49 §6.5).
    fn resolve_pending_anon(&mut self) {
        if let Some(name) = self.pending_anon_record.take() {
            if self.out.unit.records.remove(&name).is_some() {
                self.record_unsupported(UnsupportedKind::AnonymousStruct, name);
            }
        }
    }

    fn apply_declaration(
        &mut self,
        is_typedef: bool,
        shape: DeclShape,
        first: bool,
        has_body: bool,
    ) {
        match shape {
            DeclShape::Func { name, sig } => {
                if sig.variadic {
                    let label = name.unwrap_or_else(|| "<variadic>".to_string());
                    self.record_unsupported(UnsupportedKind::Variadic, label);
                    return;
                }
                let name = name.unwrap_or_else(|| format!("__fn_{}", self.anon));
                if has_body {
                    // Strict 49B maps a function *declaration* to a bodyless
                    // `extern(C)` import (§6.3). A definition is not a binding:
                    // a `static`/`inline` one has no linker symbol, and emitting
                    // an import for it would reference a symbol that does not
                    // exist (and could silently bind to an unrelated one).
                    self.record_unsupported(UnsupportedKind::FunctionDefinition, name);
                    return;
                }
                self.out.unit.functions.push(ForeignFunction {
                    name: name.clone(),
                    symbol: name,
                    sig,
                    origin: self.origin.clone(),
                });
            }
            DeclShape::Var { name, ty } => {
                if is_typedef {
                    if let Some(name) = name {
                        self.register_typedef(name, ty);
                    }
                } else if let Some(name) = name {
                    self.register_global(name, ty);
                } else if first {
                    // A bare inline definition with no declarator, e.g.
                    // `struct Foo { ... };` was already registered.
                }
            }
        }
    }

    fn register_typedef(&mut self, name: String, ty: ForeignType) {
        // `typedef struct {...} Foo;` names an otherwise-anonymous record.
        let ty = self.adopt_record_name(&ty, &name);
        // `typedef struct Tag Tag;` / `typedef struct Tag Alias;` forward-declare
        // an incomplete record that must become `@opaque @repr(C)`.
        if let ForeignType::Named(n) = &ty {
            if !self.out.unit.records.contains_key(n)
                && !self.out.unit.enums.contains_key(n)
                && !self.out.unit.unsupported.contains_key(n)
                && !self.out.unit.typedefs.contains_key(n)
            {
                self.ensure_incomplete_record(n);
            }
        }
        self.out
            .unit
            .typedef_origins
            .insert(name.clone(), self.origin.clone());
        self.out.unit.typedefs.insert(name, ty);
    }

    fn register_global(&mut self, name: String, ty: ForeignType) {
        // A global whose type is an unsupported declaration is not emitted on
        // its own; the unsupported-declaration diagnostic covers it.
        if let ForeignType::Named(referenced) = &ty {
            if self.out.unit.unsupported.contains_key(referenced) {
                return;
            }
        }
        let aggregate = self.is_aggregate_by_value(&ty);
        self.out.unit.globals.push(ForeignGlobal {
            name: name.clone(),
            symbol: name,
            ty,
            origin: self.origin.clone(),
            aggregate,
        });
    }

    /// Renames a generated anonymous record to the typedef name so
    /// `typedef struct { ... } Foo;` becomes `struct Foo`.
    fn adopt_record_name(&mut self, ty: &ForeignType, new_name: &str) -> ForeignType {
        let ForeignType::Named(old) = ty else {
            return ty.clone();
        };
        if !old.starts_with("__anon_struct_") {
            return ty.clone();
        }
        if let Some(mut record) = self.out.unit.records.remove(old) {
            record.name = new_name.to_string();
            self.out.unit.records.insert(new_name.to_string(), record);
            ForeignType::Named(new_name.to_string())
        } else {
            ty.clone()
        }
    }

    fn record_unsupported(&mut self, kind: UnsupportedKind, name: String) {
        self.out.unit.unsupported.insert(
            name,
            UnsupportedDecl {
                kind,
                origin: self.origin.clone(),
            },
        );
    }

    fn is_aggregate_by_value(&self, ty: &ForeignType) -> bool {
        match ty {
            ForeignType::Named(name) => {
                let resolved = self.out.unit.resolve_name(name);
                match resolved {
                    Some(ForeignType::Named(n)) => {
                        self.out.unit.records.contains_key(&n)
                            || self.out.unit.enums.contains_key(&n)
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    fn ensure_incomplete_record(&mut self, name: &str) {
        if self.out.unit.unsupported.contains_key(name) {
            return;
        }
        self.out
            .unit
            .records
            .entry(name.to_string())
            .or_insert_with(|| ForeignRecord {
                name: name.to_string(),
                complete: false,
                fields: Vec::new(),
                origin: self.origin.clone(),
            });
    }

    // -- base types ---------------------------------------------------------

    fn parse_base_type(&mut self) -> BaseParse {
        let mut forward_tag = None;
        let mut forward_enum = None;
        let mut unsupported = None;
        let ty = self.parse_base_type_inner(&mut forward_tag, &mut forward_enum, &mut unsupported);
        BaseParse {
            ty,
            forward_tag,
            forward_enum,
            unsupported,
        }
    }

    fn parse_base_type_inner(
        &mut self,
        forward_tag: &mut Option<String>,
        forward_enum: &mut Option<String>,
        unsupported: &mut Option<(UnsupportedKind, String)>,
    ) -> ForeignType {
        // signed / unsigned combinations.
        let mut long_count = 0;
        let mut is_unsigned = false;
        let mut is_signed = false;
        loop {
            match self.peek_ident() {
                Some("signed") => {
                    is_signed = true;
                    self.bump();
                }
                Some("unsigned") => {
                    is_unsigned = true;
                    self.bump();
                }
                Some("long") => {
                    long_count += 1;
                    self.bump();
                }
                Some("const") | Some("volatile") | Some("restrict") | Some("__restrict")
                | Some("__restrict__") => {
                    self.bump();
                }
                Some("short") => {
                    self.bump();
                    // `short`, `short int`, `unsigned short int`, `signed short
                    // int`: consume the optional trailing `int`/qualifiers before
                    // returning so it cannot become the declarator name.
                    if self.at_ident("int") {
                        self.bump();
                    }
                    if self.at_ident("signed") {
                        // `signed short` is just `short`; consume the token so
                        // it cannot become the declarator name.
                        self.bump();
                    }
                    if self.at_ident("unsigned") {
                        is_unsigned = true;
                        self.bump();
                    }
                    self.skip_type_quals();
                    let cint = if is_unsigned {
                        CInt::UShort
                    } else {
                        CInt::Short
                    };
                    return ForeignType::CInt(cint);
                }
                Some("int") => {
                    self.bump();
                    if long_count > 0 {
                        return self.long_int(long_count, is_unsigned);
                    }
                    return ForeignType::CInt(if is_unsigned { CInt::UInt } else { CInt::Int });
                }
                Some("char") => {
                    self.bump();
                    // `char`, `signed char`, `unsigned char`, and the equally
                    // legal reversed spellings (`char signed`, `char unsigned`).
                    if self.at_ident("signed") {
                        is_signed = true;
                        self.bump();
                    }
                    if self.at_ident("unsigned") {
                        is_unsigned = true;
                        self.bump();
                    }
                    self.skip_type_quals();
                    let cint = if is_unsigned {
                        CInt::UChar
                    } else if is_signed {
                        CInt::SChar
                    } else {
                        CInt::Char
                    };
                    return ForeignType::CInt(cint);
                }
                _ => break,
            }
        }
        match self.peek_ident() {
            Some("void") => {
                self.bump();
                ForeignType::Void
            }
            Some("float") => {
                self.bump();
                ForeignType::Scalar(Scalar::F32)
            }
            Some("double") => {
                self.bump();
                if long_count > 0 {
                    // `long double` has no v1 representation (Table 3.8).
                    ForeignType::Named("<long double>".to_string())
                } else {
                    ForeignType::Scalar(Scalar::F64)
                }
            }
            Some("_Bool") | Some("bool") => {
                self.bump();
                // Direct `bool` is rejected at the C v1 boundary (P49-10f); the
                // unresolvable name makes the analysis pass report **E4922** at
                // the use site.
                ForeignType::Named("<_Bool>".to_string())
            }
            Some("struct") => {
                self.bump();
                let tag = self.take_ident();
                if self.at_punct("{") {
                    let name = match tag.clone() {
                        Some(t) => t,
                        None => {
                            let n = self.next_anon("__anon_struct_");
                            self.pending_anon_record = Some(n.clone());
                            n
                        }
                    };
                    let record = self.parse_struct_body(&name);
                    match record {
                        Ok(record) => {
                            self.out.unit.records.insert(name.clone(), record);
                            ForeignType::Named(name)
                        }
                        Err(kind) => {
                            *unsupported = Some((kind, name.clone()));
                            ForeignType::Named(name)
                        }
                    }
                } else {
                    let name = tag.clone().unwrap_or_default();
                    if !name.is_empty() {
                        *forward_tag = Some(name.clone());
                    }
                    ForeignType::Named(name)
                }
            }
            Some("union") => {
                self.bump();
                let tag = self
                    .take_ident()
                    .unwrap_or_else(|| self.next_anon("__anon_union_"));
                if self.at_punct("{") {
                    self.skip_braced_body();
                    *unsupported = Some((UnsupportedKind::Union, tag.clone()));
                }
                ForeignType::Named(tag)
            }
            Some("enum") => {
                self.bump();
                let tag = self.take_ident();
                if self.at_punct("{") {
                    let name = tag
                        .clone()
                        .unwrap_or_else(|| self.next_anon("__anon_enum_"));
                    let (variants, bad_constant) = self.parse_enum_body();
                    // A bad explicit constant is a strict rejection, not a
                    // silent fallback: the enum is left unregistered so
                    // reachability (P49-11a) applies and no wrong binding is
                    // emitted.
                    if bad_constant.is_some() {
                        *unsupported = Some((UnsupportedKind::EnumConstant, name.clone()));
                        return ForeignType::Named(name);
                    }
                    let underlying = self.enum_underlying(&variants);
                    self.out.unit.enums.insert(
                        name.clone(),
                        ForeignEnum {
                            name: name.clone(),
                            tag,
                            underlying,
                            variants,
                            origin: self.origin.clone(),
                        },
                    );
                    ForeignType::Named(name)
                } else {
                    let name = tag.clone().unwrap_or_default();
                    if !name.is_empty() {
                        *forward_enum = Some(name.clone());
                    }
                    ForeignType::Named(name)
                }
            }
            Some(other) => {
                let other = other.to_string();
                // A typedef name or an unknown identifier. When specifiers were
                // already consumed, `other` is the declarator, not the base.
                if long_count > 0 {
                    return self.long_int(long_count, is_unsigned);
                }
                if is_unsigned {
                    return ForeignType::CInt(CInt::UInt);
                }
                if is_signed {
                    return ForeignType::CInt(CInt::Int);
                }
                if let Some(scalar) = builtin_typedef(&other, self.target()) {
                    self.bump();
                    return scalar;
                }
                self.bump();
                ForeignType::Named(other)
            }
            None => ForeignType::Void,
        }
    }

    fn long_int(&self, count: usize, unsigned: bool) -> ForeignType {
        if count >= 2 {
            if unsigned {
                ForeignType::CInt(CInt::ULongLong)
            } else {
                ForeignType::CInt(CInt::LongLong)
            }
        } else if unsigned {
            ForeignType::CInt(CInt::ULong)
        } else {
            ForeignType::CInt(CInt::Long)
        }
    }

    fn target(&self) -> TargetProfile {
        self.target
    }

    fn parse_struct_body(&mut self, name: &str) -> Result<ForeignRecord, UnsupportedKind> {
        debug_assert!(self.at_punct("{"));
        self.bump();
        let mut fields = Vec::new();
        let mut bitfield = false;
        let mut anonymous_member = false;
        while !self.at_punct("}") && self.pos < self.toks.len() {
            if self.eat_punct(";") {
                continue;
            }
            // A nested anonymous struct/union member.
            if self.at_ident("struct") || self.at_ident("union") {
                let is_union = self.at_ident("union");
                self.bump();
                let tag = self.take_ident();
                if self.at_punct("{") {
                    if tag.is_none() {
                        // Anonymous member.
                        let anon = self.next_anon(if is_union {
                            "__anon_union_"
                        } else {
                            "__anon_struct_"
                        });
                        self.skip_braced_body();
                        if is_union {
                            self.out.unit.unsupported.insert(
                                anon,
                                UnsupportedDecl {
                                    kind: UnsupportedKind::Union,
                                    origin: self.origin.clone(),
                                },
                            );
                        } else {
                            anonymous_member = true;
                        }
                        self.skip_to_semicolon();
                        continue;
                    } else {
                        // Named nested definition: parse and register separately.
                        let nested_name = tag.clone().unwrap();
                        if is_union {
                            self.skip_braced_body();
                            self.out.unit.unsupported.insert(
                                nested_name,
                                UnsupportedDecl {
                                    kind: UnsupportedKind::Union,
                                    origin: self.origin.clone(),
                                },
                            );
                        } else {
                            match self.parse_struct_body(&nested_name) {
                                Ok(rec) => {
                                    self.out.unit.records.insert(nested_name, rec);
                                }
                                Err(_) => {
                                    bitfield = true;
                                }
                            }
                        }
                        self.skip_to_semicolon();
                        continue;
                    }
                }
            }
            let base = self.parse_base_type_inner(&mut None, &mut None, &mut None);
            loop {
                if self.at_punct(":") {
                    // Unnamed bitfield.
                    bitfield = true;
                    self.skip_to_comma_or_semicolon();
                } else {
                    let shape = self.parse_declarator_take(base.clone());
                    match shape {
                        DeclShape::Var { name, ty } => {
                            if let Some(fname) = name {
                                fields.push(ForeignField { name: fname, ty });
                            } else {
                                anonymous_member = true;
                            }
                        }
                        DeclShape::Func { name, .. } => {
                            let _ = name;
                        }
                    }
                    if self.at_punct(":") {
                        // Named bitfield: `unsigned a : 1;`.
                        bitfield = true;
                        self.skip_to_comma_or_semicolon();
                    }
                }
                if self.eat_punct(",") {
                    continue;
                }
                break;
            }
            self.skip_to_semicolon();
        }
        if self.at_punct("}") {
            self.bump();
        }
        if bitfield {
            return Err(UnsupportedKind::Bitfield);
        }
        if anonymous_member {
            return Err(UnsupportedKind::AnonymousStruct);
        }
        Ok(ForeignRecord {
            name: name.to_string(),
            complete: true,
            fields,
            origin: self.origin.clone(),
        })
    }

    /// Parses an enum body, returning the variants and, when an explicit
    /// constant is not a representable integer, the name of the first offending
    /// enumerator (**E4922**). Substituting a fallback value would emit a wrong
    /// but valid binding, which strict mode forbids (Design §56).
    fn parse_enum_body(&mut self) -> (Vec<(String, i64)>, Option<String>) {
        debug_assert!(self.at_punct("{"));
        self.bump();
        let mut variants = Vec::new();
        let mut next_value: i64 = 0;
        let mut bad = None;
        while !self.at_punct("}") && self.pos < self.toks.len() {
            let Some(name) = self.take_ident() else {
                self.bump();
                continue;
            };
            let mut value = if self.eat_punct("=") {
                self.parse_enum_const(&variants)
            } else {
                Some(next_value)
            };
            // The constant must be the whole enumerator: a supported literal or
            // a reference to an earlier enumerator/constant. Trailing tokens
            // (`A = 1 + 2`, `A = OTHER`), an overflowing literal, or an unknown
            // identifier leave the value unresolved and are reported rather than
            // silently replaced by a fallback.
            if value.is_some() && !(self.at_punct(",") || self.at_punct("}")) {
                value = None;
            }
            if value.is_none() && bad.is_none() {
                bad = Some(name.clone());
            }
            let value = value.unwrap_or(next_value);
            variants.push((name, value));
            next_value = value.saturating_add(1);
            if !self.eat_punct(",") {
                break;
            }
        }
        if self.at_punct("}") {
            self.bump();
        }
        (variants, bad)
    }

    fn parse_enum_const(&mut self, prior: &[(String, i64)]) -> Option<i64> {
        let negative = if self.eat_punct("-") {
            true
        } else {
            self.eat_punct("+");
            false
        };
        match self.peek().cloned() {
            Some(Tok::Number(n)) => {
                self.bump();
                let v = parse_int_literal(&n)?;
                Some(if negative { -v } else { v })
            }
            Some(Tok::Ident(id)) => {
                self.bump();
                let base = prior
                    .iter()
                    .find(|(n, _)| n == &id)
                    .map(|(_, v)| *v)
                    .or_else(|| {
                        self.out
                            .unit
                            .constants
                            .iter()
                            .find(|c| c.name == id)
                            .and_then(|c| c.literal.parse::<i64>().ok())
                    })?;
                Some(if negative { -base } else { base })
            }
            _ => None,
        }
    }

    fn enum_underlying(&self, variants: &[(String, i64)]) -> Scalar {
        let min = variants.iter().map(|(_, v)| *v).min().unwrap_or(0);
        let max = variants.iter().map(|(_, v)| *v).max().unwrap_or(0);
        let target = self.target();
        if min < 0 {
            if min >= i32::MIN as i64 && max <= i32::MAX as i64 {
                Scalar::I32
            } else {
                Scalar::I64
            }
        } else if target.enum_nonnegative_unsigned() {
            if max <= u32::MAX as i64 {
                Scalar::U32
            } else {
                Scalar::U64
            }
        } else if max <= i32::MAX as i64 {
            Scalar::I32
        } else if max <= u32::MAX as i64 {
            Scalar::U32
        } else {
            Scalar::U64
        }
    }

    // -- declarators --------------------------------------------------------

    fn parse_declarator_take(&mut self, base: ForeignType) -> DeclShape {
        let node = self.parse_declarator_node();
        eval_declarator(node, base)
    }

    fn parse_declarator_node(&mut self) -> DNode {
        let mut ptrs = 0;
        while self.eat_punct("*") {
            self.skip_type_quals();
            ptrs += 1;
        }
        let mut node = if self.eat_punct("(") {
            let inner = self.parse_declarator_node();
            self.expect_punct(")");
            inner
        } else {
            // Trailing qualifiers after a base type (`int const x`,
            // `char signed x`) must not become the declarator name.
            self.skip_declarator_quals();
            DNode::Name(self.take_ident())
        };
        // Suffixes bind to the direct-declarator before pointer wrapping, so
        // `T *f(args)` is a function returning a pointer and `T (*f)(args)` is
        // a pointer to a function.
        loop {
            if self.at_punct("[") {
                self.bump();
                let n = self.take_array_len();
                self.expect_punct("]");
                node = DNode::Array(Box::new(node), n);
            } else if self.at_punct("(") {
                let (params, variadic) = self.parse_param_list();
                node = DNode::Func(Box::new(node), params, variadic);
            } else {
                break;
            }
        }
        for _ in 0..ptrs {
            node = DNode::Ptr(Box::new(node));
        }
        node
    }

    fn take_array_len(&mut self) -> Option<u64> {
        match self.peek().cloned() {
            Some(Tok::Number(n)) => {
                self.bump();
                parse_int_literal(&n).and_then(|v| u64::try_from(v).ok())
            }
            _ => None,
        }
    }

    fn parse_param_list(&mut self) -> (Vec<(String, ForeignType)>, bool) {
        self.expect_punct("(");
        let mut params = Vec::new();
        let mut variadic = false;
        if self.at_punct(")") {
            self.bump();
            return (params, variadic);
        }
        // A lone `void`.
        if self.at_ident("void") && self.peek_is_punct(1, ")") {
            self.bump();
            self.bump();
            return (params, variadic);
        }
        let mut index = 0;
        loop {
            if self.at_punct("...") {
                variadic = true;
                self.bump();
                break;
            }
            let base = self.parse_base_type_inner(&mut None, &mut None, &mut None);
            let shape = self.parse_declarator_take(base);
            let (name, ty) = match shape {
                DeclShape::Var { name, ty } => (
                    name.unwrap_or_else(|| {
                        index += 1;
                        format!("arg{index}")
                    }),
                    ty,
                ),
                DeclShape::Func { name, sig } => {
                    let _ = name;
                    (
                        format!("arg{}", {
                            index += 1;
                            index
                        }),
                        ForeignType::FunctionPointer(Box::new(sig)),
                    )
                }
            };
            // Array parameters decay to pointers.
            let ty = match ty {
                ForeignType::FixedArray(elem, _) => ForeignType::Ptr(elem),
                other => other,
            };
            params.push((name, ty));
            if self.eat_punct(",") {
                continue;
            }
            break;
        }
        self.expect_punct(")");
        (params, variadic)
    }

    fn skip_type_quals(&mut self) {
        while matches!(
            self.peek_ident(),
            Some("const")
                | Some("volatile")
                | Some("restrict")
                | Some("__restrict")
                | Some("__restrict__")
        ) {
            self.bump();
        }
    }

    /// Skips stray qualifiers/signedness specifiers at a declarator-name
    /// position so an out-of-order specifier cannot be read as the name.
    fn skip_declarator_quals(&mut self) {
        while matches!(
            self.peek_ident(),
            Some("const")
                | Some("volatile")
                | Some("restrict")
                | Some("__restrict")
                | Some("__restrict__")
                | Some("signed")
                | Some("unsigned")
        ) {
            self.bump();
        }
    }

    // -- token helpers ------------------------------------------------------

    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn peek_ident(&self) -> Option<&str> {
        self.toks.get(self.pos).and_then(|t| t.ident())
    }

    fn at_ident(&self, name: &str) -> bool {
        matches!(self.toks.get(self.pos), Some(Tok::Ident(n)) if n == name)
    }

    fn at_punct(&self, p: &str) -> bool {
        matches!(self.toks.get(self.pos), Some(t) if t.is_punct(p))
    }

    fn peek_is_punct(&self, offset: usize, p: &str) -> bool {
        matches!(self.toks.get(self.pos + offset), Some(t) if t.is_punct(p))
    }

    fn peek_str_is(&self, offset: usize, s: &str) -> bool {
        matches!(self.toks.get(self.pos + offset), Some(Tok::Str(t)) if t == s)
    }

    fn bump(&mut self) {
        if self.pos < self.toks.len() {
            self.pos += 1;
        }
    }

    fn eat_punct(&mut self, p: &str) -> bool {
        if self.at_punct(p) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn expect_punct(&mut self, p: &str) -> bool {
        self.eat_punct(p)
    }

    fn take_ident(&mut self) -> Option<String> {
        if let Some(Tok::Ident(n)) = self.toks.get(self.pos) {
            let n = n.clone();
            self.bump();
            Some(n)
        } else {
            None
        }
    }

    fn next_anon(&mut self, prefix: &str) -> String {
        self.anon += 1;
        format!("{prefix}{}", self.anon)
    }

    fn skip_balanced_parens(&mut self) {
        if !self.at_punct("(") {
            return;
        }
        let mut depth = 0;
        while let Some(t) = self.toks.get(self.pos) {
            if t.is_punct("(") {
                depth += 1;
            } else if t.is_punct(")") {
                depth -= 1;
                if depth == 0 {
                    self.bump();
                    return;
                }
            }
            self.bump();
        }
    }

    fn skip_braced_body(&mut self) {
        if !self.at_punct("{") {
            return;
        }
        let mut depth = 0;
        while let Some(t) = self.toks.get(self.pos) {
            if t.is_punct("{") {
                depth += 1;
            } else if t.is_punct("}") {
                depth -= 1;
                if depth == 0 {
                    self.bump();
                    return;
                }
            }
            self.bump();
        }
    }

    fn skip_to_semicolon(&mut self) {
        while let Some(t) = self.toks.get(self.pos) {
            if t.is_punct(";") {
                self.bump();
                return;
            }
            if t.is_punct("{") {
                self.skip_braced_body();
                continue;
            }
            self.bump();
        }
    }

    fn skip_to_comma_or_semicolon(&mut self) {
        while let Some(t) = self.toks.get(self.pos) {
            if t.is_punct(",") || t.is_punct(";") {
                return;
            }
            self.bump();
        }
    }

    fn skip_to_semicolon_or_brace(&mut self) {
        while let Some(t) = self.toks.get(self.pos) {
            if t.is_punct(";") {
                self.bump();
                return;
            }
            if t.is_punct("}") {
                return;
            }
            if t.is_punct("{") {
                self.skip_braced_body();
                continue;
            }
            self.bump();
        }
    }
}

/// A declarator syntax tree, evaluated with the two-phase algorithm that keeps
/// `()` binding tighter than `*` (e.g. `int (*fp)(char)` -> pointer to
/// function).
enum DNode {
    Name(Option<String>),
    Ptr(Box<DNode>),
    Array(Box<DNode>, Option<u64>),
    Func(Box<DNode>, Vec<(String, ForeignType)>, bool),
}

/// The result of parsing a base type: the normalized type plus any forward tag
/// or unsupported construct the declaration handler must record.
struct BaseParse {
    ty: ForeignType,
    forward_tag: Option<String>,
    forward_enum: Option<String>,
    unsupported: Option<(UnsupportedKind, String)>,
}

enum DeclShape {
    Var {
        name: Option<String>,
        ty: ForeignType,
    },
    Func {
        name: Option<String>,
        sig: ForeignFnSig,
    },
}

fn eval_declarator(node: DNode, base: ForeignType) -> DeclShape {
    match apply_node(node, base) {
        (name, ForeignType::FunctionPointer(sig)) => DeclShape::Func { name, sig: *sig },
        (name, ty) => DeclShape::Var { name, ty },
    }
}

/// Applies each declarator node to the incoming type (outer-to-inner). A
/// function node wraps its child in a bare function type; an enclosing pointer
/// then turns it into a function pointer.
fn apply_node(node: DNode, incoming: ForeignType) -> (Option<String>, ForeignType) {
    match node {
        DNode::Name(n) => (n, incoming),
        DNode::Ptr(inner) => apply_node(*inner, ForeignType::Ptr(Box::new(incoming))),
        DNode::Array(inner, len) => match len {
            Some(n) => apply_node(*inner, ForeignType::FixedArray(Box::new(incoming), n)),
            // Unsized array (flexible member / incomplete): reject by marking a
            // zero-length array; analysis emits E4922.
            None => apply_node(*inner, ForeignType::FixedArray(Box::new(incoming), 0)),
        },
        DNode::Func(inner, params, variadic) => {
            let sig = ForeignFnSig {
                params,
                ret: incoming,
                variadic,
            };
            apply_node(*inner, ForeignType::FunctionPointer(Box::new(sig)))
        }
    }
}

fn parse_int_literal(text: &str) -> Option<i64> {
    let t = text.trim();
    let t = t.trim_end_matches(['u', 'U', 'l', 'L']);
    let t = t.replace('\'', "");
    if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        i64::from_str_radix(hex, 16).ok()
    } else if let Some(oct) = t.strip_prefix("0o").or_else(|| t.strip_prefix("0O")) {
        i64::from_str_radix(oct, 8).ok()
    } else if t.len() > 1 && t.starts_with('0') {
        i64::from_str_radix(&t[1..], 8).ok()
    } else {
        t.parse::<i64>().ok()
    }
}

/// Common `<stdint.h>`/`<stddef.h>` typedefs resolved without parsing the system
/// header, keeping the bounded parser useful for real headers.
///
/// A C integer typedef maps to the matching target-correct `c_*` alias
/// (Phase 49 §3.8), so the emitted source stays target-independent; `wchar_t`
/// has no v1 alias and keeps its concrete target width.
fn builtin_typedef(name: &str, target: TargetProfile) -> Option<ForeignType> {
    let cint = match name {
        "size_t" => CInt::SizeT,
        "ptrdiff_t" => CInt::PtrdiffT,
        "ssize_t" | "intptr_t" => CInt::LongLong,
        "uintptr_t" => CInt::ULongLong,
        "int8_t" => CInt::SChar,
        "uint8_t" => CInt::UChar,
        "int16_t" => CInt::Short,
        "uint16_t" => CInt::UShort,
        "int32_t" => CInt::Int,
        "uint32_t" => CInt::UInt,
        "int64_t" => CInt::LongLong,
        "uint64_t" => CInt::ULongLong,
        "wchar_t" => {
            return Some(ForeignType::Scalar(if target.long_bytes() == 8 {
                // Linux LP64: `wchar_t` is a signed 32-bit type.
                Scalar::I32
            } else {
                // Windows MSVC: `wchar_t` is an unsigned 16-bit type.
                Scalar::U16
            }));
        }
        _ => return None,
    };
    Some(ForeignType::CInt(cint))
}

// ---------------------------------------------------------------------------
// Preprocessing helpers
// ---------------------------------------------------------------------------

/// Removes `//` and `/* */` comments while preserving line structure and string
/// contents.
fn strip_comments(src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    let mut in_line = false;
    let mut in_block = false;
    let mut quote: Option<char> = None;
    while i < chars.len() {
        let c = chars[i];
        if in_line {
            if c == '\n' {
                in_line = false;
                out.push('\n');
            } else {
                out.push(' ');
            }
            i += 1;
            continue;
        }
        if in_block {
            if c == '*' && i + 1 < chars.len() && chars[i + 1] == '/' {
                in_block = false;
                out.push(' ');
                out.push(' ');
                i += 2;
            } else {
                if c == '\n' {
                    out.push('\n');
                } else {
                    out.push(' ');
                }
                i += 1;
            }
            continue;
        }
        if let Some(q) = quote {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if c == '"' || c == '\'' {
            quote = Some(c);
            out.push(c);
            i += 1;
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            in_line = true;
            i += 2;
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            in_block = true;
            i += 2;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

fn split_word(s: &str) -> (&str, &str) {
    let end = s.find(|c: char| c.is_whitespace()).unwrap_or(s.len());
    (&s[..end], &s[end..])
}

fn rest_after<'a>(s: &'a str, prefix: &str) -> &'a str {
    s.strip_prefix(prefix).unwrap_or(s)
}
