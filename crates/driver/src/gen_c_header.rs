//! `tn gen-c-header` (alias `tn emit-c-header`) — the standalone Phase 49D
//! C-header-generation CLI (§8).
//!
//! Spec §8.2 makes the selection mechanism implementation-defined as long as it
//! is deterministic and reported. This surface fixes the rule as:
//!
//! > **every top-level `extern(C)` declaration in FILE is selected.**
//!
//! The selected set (and only it) is reported on stderr, so the run is
//! reproducible and auditable. Diagnostics are rendered through `diag` in the
//! frozen phase-00 §5.2 form (`--json` selects the JSON schema), and they point
//! at the declaration they came from. Selected declarations are lowered onto the
//! `ffi-gen` [`HeaderRequest`] IR and validated by the same Phase 49A
//! predicates that gate C import (`ffi_gen::generate_header`); an ineligible
//! declaration fails the whole run with the reused E4905–E4908 codes and no
//! partial header is written.
//!
//! A bodyful `extern(C)` definition has no source export-control spelling yet
//! (P49-10a is open), so it is selected but lowered as `Linkage::Internal`;
//! `ffi-gen` validates it and reports the omission (spec §8.2). A bodyless
//! `extern(C)` import is linker-visible and emitted.
//!
//! Type lowering mirrors the 49A direct-value surface:
//!
//! - An `extern(ABI) function(…) -> T` type lowers to `ffi_gen::FnPtrSig`,
//!   carrying its ABI so the real validator accepts `extern(C)` and rejects
//!   `extern(native)`/closure forms (spec §2.6, §3.4 `FnPtr` cells). An
//!   eligible pointer is emitted with the target-specific C function-pointer
//!   declarator.
//! - A fieldless `@repr(iN/uN)` enum lowers to `ffi_gen::EnumType`, so the
//!   validator decides inbound/outbound per Table 3.4a and the emitted
//!   signature spells the backing integer (spec §3.2, §6.3).
//!
//! Types outside the `ffi-gen` allow-list (tuples, optionals, `distinct`, …)
//! have no 49D representation; the CLI reports a plain diagnostic and refuses
//! to invent one rather than assigning an approximate C spelling.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::tooling::{host_triple, render_diagnostics, take_value};
use ast::{AttributeArg, ConstValue, ExternAbi, Item, StructDecl, TypeRef, TypeRefKind};
use diag::Diagnostic;
use ffi_gen::{
    Attribute as GenAttribute, FieldDecl as GenFieldDecl, FnPtrSig, FunctionAbi, FunctionDecl,
    HeaderRequest, Linkage, ParamDecl, RecordDecl, TnType,
};
use span::{SourceMap, Span};

pub const USAGE: &str = "\
tn gen-c-header — emit a C header from selected `extern(C)` declarations (Phase 49D)
       (alias: `tn emit-c-header`)

USAGE:
    tn gen-c-header FILE [OPTIONS]
    tn emit-c-header FILE [OPTIONS]

SELECTION (deterministic, reported on stderr):
    every top-level `extern(C)` declaration in FILE is selected.

OPTIONS:
    --target <TARGET>    Target profile (default: host); one of
                         `x86_64-pc-windows-msvc`, `x86_64-w64-windows-gnu`, `x86_64-unknown-linux-gnu`,
                         `x86_64-unknown-linux-musl`
    -o <PATH>            Output path; `-o -` writes to stdout
                         (default: a `.h` file beside FILE)
    --json               Render diagnostics as the frozen JSON schema
                         (phase-00 §5.2)
    -h, --help           Print this help
";

struct Parsed {
    input: Option<String>,
    target: Option<String>,
    output: Option<String>,
    json: bool,
}

/// A recognized fieldless `@repr(iN/uN)` enum support type.
#[derive(Clone)]
struct EnumInfo {
    repr: TnType,
    variants: usize,
}

fn parse(args: &[String]) -> Result<Parsed, String> {
    let mut p = Parsed {
        input: None,
        target: None,
        output: None,
        json: false,
    };
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => return Err("help requested".to_string()),
            _ if arg == "--target" => {
                p.target = Some(take_value(args, &mut i, "--target")?.to_string());
            }
            _ if arg.starts_with("--target=") => {
                p.target = Some(arg["--target=".len()..].to_string());
            }
            _ if arg == "-o" => p.output = Some(take_value(args, &mut i, "-o")?.to_string()),
            _ if arg == "--json" => p.json = true,
            _ if arg.starts_with('-') => return Err(format!("unknown option `{arg}`")),
            _ => {
                if p.input.is_some() {
                    return Err(format!("unexpected extra input `{arg}`"));
                }
                p.input = Some(arg.to_string());
            }
        }
        i += 1;
    }
    if p.input.is_none() {
        return Err("no input file given".to_string());
    }
    Ok(p)
}

/// The default output path: a `.h` file beside the input.
fn default_output(input: &str) -> String {
    PathBuf::from(input)
        .with_extension("h")
        .to_string_lossy()
        .into_owned()
}

/// True when an attribute path is present on a declaration.
fn has_attr(attributes: &[ast::Attribute], name: &str) -> bool {
    attributes.iter().any(|a| a.path.as_ref() == name)
}

/// True for `@repr(C)` (the 49A `CLayoutEligible` gate).
fn is_repr_c(attributes: &[ast::Attribute]) -> bool {
    attributes.iter().any(|a| {
        a.path.as_ref() == "repr"
            && matches!(
                a.args.first(),
                Some(AttributeArg::Positional(ConstValue::Symbol(s))) if s.as_ref() == "C"
            )
    })
}

/// The backing integer type of a fieldless `@repr(iN/uN)` enum, or `None` when
/// no explicit integer representation is present (spec §3.2).
fn enum_repr(attributes: &[ast::Attribute]) -> Option<TnType> {
    for attribute in attributes {
        if attribute.path.as_ref() != "repr" {
            continue;
        }
        for arg in &attribute.args {
            let name = match arg {
                AttributeArg::Positional(ConstValue::Symbol(s)) => s.as_ref(),
                AttributeArg::Named {
                    value: ConstValue::Symbol(s),
                    ..
                } => s.as_ref(),
                _ => continue,
            };
            if let Some(repr) = integer_repr(name) {
                return Some(repr);
            }
        }
    }
    None
}

/// The primitive integer type for an explicit `@repr` name.
fn integer_repr(name: &str) -> Option<TnType> {
    Some(match name {
        "i8" => TnType::I8,
        "i16" => TnType::I16,
        "i32" => TnType::I32,
        "i64" => TnType::I64,
        "u8" => TnType::U8,
        "u16" => TnType::U16,
        "u32" => TnType::U32,
        "u64" => TnType::U64,
        _ => return None,
    })
}

/// Maps `@symbol("…")` function attributes onto the `ffi-gen` IR.
fn symbol_attributes(attributes: &[ast::Attribute]) -> Vec<GenAttribute> {
    let mut out = Vec::new();
    for attribute in attributes {
        if attribute.path.as_ref() == "symbol" {
            if let Some(AttributeArg::Positional(ConstValue::Str(symbol))) = attribute.args.first()
            {
                out.push(GenAttribute::symbol(symbol.clone()));
            }
        }
    }
    out
}

/// Records every payload-free `@repr(iN/uN)` enum so a `Named` reference in a
/// signature lowers to an integer-backed enum type rather than an unresolved
/// record (Important 2).
fn collect_enums(items: &[Item], enums: &mut BTreeMap<String, EnumInfo>) {
    for item in items {
        match item {
            Item::Export(export) => {
                collect_enums(std::slice::from_ref(&*export.item), enums);
            }
            Item::Internal(internal) => {
                collect_enums(std::slice::from_ref(&*internal.item), enums);
            }
            Item::Enum(decl) => {
                // A payload-carrying enum keeps the tagged-union representation
                // and is not a direct C value (Phase 49 §3.2).
                if decl.variants.iter().any(|v| !v.payload.is_empty()) {
                    continue;
                }
                if let Some(repr) = enum_repr(&decl.attributes) {
                    enums.insert(
                        decl.name.to_string(),
                        EnumInfo {
                            repr,
                            variants: decl.variants.len(),
                        },
                    );
                }
            }
            _ => {}
        }
    }
}

/// The CLI's lowering failure for a type outside the 49D allow-list.
///
/// SPEC-GAP: phase-49 §12.2 records these as a "plain failure, no invented code"
/// for tuples/optionals/`distinct`/payload enums, but phase-00 §5.2 requires
/// every diagnostic to carry a reserved code. **E4905** ("direct C type is not
/// `CAbiCompatible` in the position used") is the 49A code for exactly this
/// situation, so it is reused rather than inventing a code (the same reuse
/// `ffi-gen` records for an over-deep synthetic type).
fn unrepresentable(span: Span, message: impl Into<String>) -> Diagnostic {
    Diagnostic::error("E4905", message).with_primary(span, "not representable in C")
}

/// Prefers the innermost failure's span and adds the enclosing declaration.
fn with_context(mut diagnostic: Diagnostic, context: String) -> Diagnostic {
    diagnostic.message = format!("{context}: {}", diagnostic.message);
    diagnostic
}

/// Stateful lowering from the parsed AST onto the `ffi-gen` allow-list.
struct Lowering {
    enums: BTreeMap<String, EnumInfo>,
    errors: Vec<Diagnostic>,
}

impl Lowering {
    fn new(items: &[Item]) -> Lowering {
        let mut enums = BTreeMap::new();
        collect_enums(items, &mut enums);
        Lowering {
            enums,
            errors: Vec::new(),
        }
    }

    fn ty(&mut self, ty: &TypeRef) -> Result<TnType, Diagnostic> {
        self.ty_at(ty, 0)
    }

    fn ty_at(&mut self, ty: &TypeRef, depth: u32) -> Result<TnType, Diagnostic> {
        if depth > 64 {
            return Err(unrepresentable(
                ty.span,
                "type nesting exceeds the 64-level 49D lowering limit",
            ));
        }
        match &ty.kind {
            TypeRefKind::Access { ty, .. } => self.ty_at(ty, depth + 1),
            TypeRefKind::Array { elem, len } => {
                if len.name.is_some() || len.value < 0 {
                    return Err(unrepresentable(
                        ty.span,
                        "array length must be a non-negative literal",
                    ));
                }
                Ok(TnType::array(
                    self.ty_at(elem, depth + 1)?,
                    len.value as u64,
                ))
            }
            TypeRefKind::Func { abi, params, ret } => {
                let params = params
                    .iter()
                    .map(|param| self.ty_at(param, depth + 1))
                    .collect::<Result<Vec<_>, _>>()?;
                let ret = self.ty_at(ret, depth + 1)?;
                let abi = match abi {
                    Some(ExternAbi::C | ExternAbi::Public) => FunctionAbi::C,
                    Some(ExternAbi::Native) => FunctionAbi::Native,
                    None => FunctionAbi::Internal,
                };
                Ok(TnType::FnPtr(Box::new(FnPtrSig::new(abi, params, ret))))
            }
            TypeRefKind::Path { segments } if segments.len() == 1 => {
                let segment = &segments[0];
                let name = segment.name.as_ref();
                if segment.args.is_empty() {
                    if let Some(info) = self.enums.get(name) {
                        return Ok(TnType::enum_type(name, info.repr.clone(), info.variants));
                    }
                    return Ok(scalar_or_named(name));
                }
                if segment.args.len() != 1 {
                    return Err(unrepresentable(
                        ty.span,
                        format!("type `{name}` is not representable in the 49D selection surface"),
                    ));
                }
                let inner = self.ty_at(&segment.args[0], depth + 1)?;
                match name {
                    "Ptr" => Ok(TnType::ptr(inner)),
                    "NonNull" => Ok(TnType::NonNull(Box::new(inner))),
                    "Slice" => Ok(TnType::slice(inner)),
                    _ => Err(unrepresentable(
                        ty.span,
                        format!("type `{name}` is not representable in the 49D selection surface"),
                    )),
                }
            }
            _ => Err(unrepresentable(
                ty.span,
                format!(
                    "type `{}` is not representable in the 49D selection surface",
                    render_type_ref(ty)
                ),
            )),
        }
    }

    /// Lowers a selected `@repr(C)` struct. A struct without `@repr(C)` is not
    /// part of the C surface and is not selected.
    fn record(&mut self, record: &StructDecl) -> Option<RecordDecl> {
        if !is_repr_c(&record.attributes) {
            return None;
        }
        let name = record.name.to_string();
        if has_attr(&record.attributes, "opaque") {
            let mut mapped = RecordDecl::opaque(name);
            mapped.span = record.span;
            return Some(mapped);
        }
        let mut fields = Vec::new();
        for field in &record.fields {
            match self.ty(&field.ty) {
                Ok(ty) => {
                    let mut mapped = GenFieldDecl::new(field.name.to_string(), ty);
                    mapped.span = field.span;
                    fields.push(mapped);
                }
                Err(err) => self.errors.push(with_context(
                    err,
                    format!("record `{name}` field `{}`", field.name),
                )),
            }
        }
        let mut mapped = RecordDecl::repr_c(name, fields);
        mapped.span = record.span;
        Some(mapped)
    }

    /// Lowers a selected `extern(C)` function.
    fn function(&mut self, function: &ast::FnDecl) -> FunctionDecl {
        let name = function.name.to_string();
        let mut params = Vec::new();
        for param in &function.params {
            match self.ty(&param.ty) {
                Ok(ty) => {
                    let mut mapped = ParamDecl::new(param.name.to_string(), ty);
                    mapped.span = param.span;
                    params.push(mapped);
                }
                Err(err) => self.errors.push(with_context(
                    err,
                    format!("function `{name}` parameter `{}`", param.name),
                )),
            }
        }
        let ret = match &function.ret {
            Some(ty) => match self.ty(ty) {
                Ok(ty) => ty,
                Err(err) => {
                    self.errors
                        .push(with_context(err, format!("function `{name}` return type")));
                    TnType::Unit
                }
            },
            None => TnType::Unit,
        };
        let linkage = if function.has_body {
            // Phase 49 rev 19 (§2.2, §8.2): a bodyful `extern(C)` definition is
            // `ExternalExport` and is declared in the header under its linker
            // symbol. A bodyful `extern(native)` definition is not a C-ABI
            // declaration, so it stays `Internal` and `ffi-gen` omits it.
            match function.extern_abi {
                Some(ExternAbi::Native) => Linkage::Internal,
                _ => Linkage::ExternalExport,
            }
        } else {
            Linkage::ExternalImport
        };
        FunctionDecl {
            name,
            attributes: symbol_attributes(&function.attributes),
            params,
            ret,
            abi: match function.extern_abi {
                Some(ExternAbi::Native) => ffi_gen::FunctionAbi::Native,
                _ => ffi_gen::FunctionAbi::C,
            },
            has_body: function.has_body,
            linkage,
            generics: function.generics.len(),
            span: function.span,
        }
    }

    /// Recursively selects declarations, unwrapping `export`/`internal`
    /// wrappers.
    fn collect(&mut self, items: &[Item], request: &mut HeaderRequest, report: &mut Vec<String>) {
        for item in items {
            match item {
                Item::Export(export) => {
                    self.collect(std::slice::from_ref(&*export.item), request, report);
                }
                Item::Internal(internal) => {
                    self.collect(std::slice::from_ref(&*internal.item), request, report);
                }
                Item::Struct(record) => {
                    if let Some(mapped) = self.record(record) {
                        report.push(format!("record {}", mapped.name));
                        request
                            .declarations
                            .push(ffi_gen::Declaration::Record(mapped));
                    }
                }
                Item::Fn(function) if function.extern_abi == Some(ExternAbi::C) => {
                    let mapped = self.function(function);
                    report.push(format!("function {}", mapped.name));
                    request
                        .declarations
                        .push(ffi_gen::Declaration::Function(mapped));
                }
                _ => {}
            }
        }
    }
}

/// A short, printable spelling of a rejected type (diagnostic aid).
fn render_type_ref(ty: &TypeRef) -> String {
    match &ty.kind {
        TypeRefKind::Path { segments } => segments
            .iter()
            .map(|s| s.name.to_string())
            .collect::<Vec<_>>()
            .join("."),
        TypeRefKind::Tuple(_) => "tuple".to_string(),
        TypeRefKind::Array { .. } => "array".to_string(),
        TypeRefKind::Slice(_) => "slice".to_string(),
        TypeRefKind::Func { .. } => "function(…)".to_string(),
        TypeRefKind::Optional(_) => "optional".to_string(),
        TypeRefKind::Const(_) => "const".to_string(),
        TypeRefKind::Access { ty, .. } => render_type_ref(ty),
        TypeRefKind::PackExpansion(_) => "pack expansion".to_string(),
        TypeRefKind::Error => "error".to_string(),
    }
}

/// The primitive names the 49A direct-value surface admits by spelling.
fn scalar_or_named(name: &str) -> TnType {
    match name {
        "void" => TnType::Unit,
        "i8" => TnType::I8,
        "i16" => TnType::I16,
        "i32" => TnType::I32,
        "i64" => TnType::I64,
        "u8" => TnType::U8,
        "u16" => TnType::U16,
        "u32" => TnType::U32,
        "u64" => TnType::U64,
        "isize" => TnType::Isize,
        "usize" => TnType::Usize,
        "f32" => TnType::F32,
        "f64" => TnType::F64,
        "bool" => TnType::Bool,
        "char" => TnType::Char,
        "string" => TnType::Str,
        "c_char" => TnType::CInt(ffi_gen::CInt::Char),
        "c_schar" => TnType::CInt(ffi_gen::CInt::SChar),
        "c_uchar" => TnType::CInt(ffi_gen::CInt::UChar),
        "c_short" => TnType::CInt(ffi_gen::CInt::Short),
        "c_ushort" => TnType::CInt(ffi_gen::CInt::UShort),
        "c_int" => TnType::CInt(ffi_gen::CInt::Int),
        "c_uint" => TnType::CInt(ffi_gen::CInt::UInt),
        "c_long" => TnType::CInt(ffi_gen::CInt::Long),
        "c_ulong" => TnType::CInt(ffi_gen::CInt::ULong),
        "c_longlong" => TnType::CInt(ffi_gen::CInt::LongLong),
        "c_ulonglong" => TnType::CInt(ffi_gen::CInt::ULongLong),
        "c_size_t" => TnType::CInt(ffi_gen::CInt::SizeT),
        "c_ptrdiff_t" => TnType::CInt(ffi_gen::CInt::PtrdiffT),
        other => TnType::Named(other.to_string()),
    }
}

/// Runs `tn gen-c-header` and returns the process exit code.
pub fn run(args: &[String]) -> u8 {
    let parsed = match parse(args) {
        Ok(parsed) => parsed,
        Err(message) => {
            if message == "help requested" {
                print!("{USAGE}");
                return 0;
            }
            eprintln!("error: {message}");
            eprintln!();
            eprint!("{USAGE}");
            return 2;
        }
    };

    let input = parsed.input.clone().expect("checked in parse");
    let text = match fs::read_to_string(&input) {
        Ok(text) => text,
        Err(err) => {
            eprintln!("error: cannot read `{input}`: {err}");
            return 2;
        }
    };

    let mut sm = SourceMap::new();
    let id = sm.add(&input, &text);
    let parsed_ast = parser::parse(&sm, id);
    if !parsed_ast.errors.is_empty() {
        // Phase 00 §5.2 (CR-driver-05): the parse diagnostics carry real spans,
        // so the frozen `file:line:col: level[code]: message` form and the
        // caret line are rendered by `diag` (`--json` selects the schema).
        eprint!(
            "{}",
            render_diagnostics(&parsed_ast.errors, &sm, parsed.json)
        );
        return 1;
    }

    let triple = parsed.target.clone().unwrap_or_else(host_triple);
    let target = match ffi_gen::resolve_target(Some(&triple)) {
        Ok(target) => target,
        Err(diagnostic) => {
            // The profile came from the command line, not from this file, so the
            // validator's dummy-span label would point at an unrelated byte.
            let diagnostic = Diagnostic::error(diagnostic.code, diagnostic.message).unlocated();
            eprint!(
                "{}",
                render_diagnostics(std::slice::from_ref(&diagnostic), &sm, parsed.json)
            );
            return 1;
        }
    };

    // Deterministic selection + report (spec §8.2): every top-level
    // `extern(C)` declaration in FILE, in source order. The report is emitted
    // before any lowering failure so a failed run still names its selection.
    let mut lowering = Lowering::new(&parsed_ast.ast.items);
    let mut request = HeaderRequest::new(target);
    let mut report = Vec::new();
    lowering.collect(&parsed_ast.ast.items, &mut request, &mut report);

    let names = if report.is_empty() {
        "<none>".to_string()
    } else {
        report.join(", ")
    };
    eprintln!("selected {} declaration(s): {names}", report.len());
    if !lowering.enums.is_empty() {
        let enums = lowering
            .enums
            .keys()
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        eprintln!("enum types (lowered to their backing integer): {enums}");
    }

    if !lowering.errors.is_empty() {
        eprint!("{}", render_diagnostics(&lowering.errors, &sm, parsed.json));
        return 1;
    }

    let output = ffi_gen::generate_header(&request);
    if !output.diagnostics.is_empty() {
        eprint!(
            "{}",
            render_diagnostics(&output.diagnostics, &sm, parsed.json)
        );
    }
    if !output.is_ok() {
        // All-or-nothing: an ineligible declaration yields no header (§8.4).
        return 1;
    }

    let output_path = parsed
        .output
        .clone()
        .unwrap_or_else(|| default_output(&input));
    let write_result = if output_path == "-" {
        print!("{}", output.header);
        Ok(())
    } else {
        if let Some(parent) = Path::new(&output_path).parent() {
            if !parent.as_os_str().is_empty() {
                if let Err(err) = fs::create_dir_all(parent) {
                    eprintln!("error: cannot create `{}`: {err}", parent.display());
                    return 2;
                }
            }
        }
        fs::write(&output_path, &output.header)
    };
    if let Err(err) = write_result {
        eprintln!("error: cannot write `{output_path}`: {err}");
        return 2;
    }
    0
}
