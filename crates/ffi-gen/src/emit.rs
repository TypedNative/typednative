//! The `CHeader` IR and its `.h` rendering (spec §8.1).
//!
//! The pipeline is `selected declarations → 49A validation → CHeader IR → .h`.
//! This module owns the middle and last stages: [`build_header`] lowers the
//! already-validated declaration set into a deterministic [`CHeader`], and
//! [`render`] prints it as a self-contained C11 header.

use diag::Diagnostic;

use crate::ir::{Attribute, Declaration, FunctionDecl, HeaderRequest, RecordDecl, TnType};
use crate::spell;
use ty::abi::TargetProfile;

/// A selected declaration the C spelling cannot express (CR-ffi-gen-02).
///
/// The 49A validator rejects every such shape first, so reaching this is an
/// internal inconsistency; it is reported with 49A's position-ineligible code
/// (49D reuses the 49A range) instead of silently dropping a field, a parameter
/// or a return type. A header that compiles and lies about the ABI is worse than
/// no header.
const UNSPELLABLE: &str = "E4905";

fn unspellable(what: &str, name: &str, span: span::Span) -> Diagnostic {
    Diagnostic::error(
        UNSPELLABLE,
        format!("`{name}` is C-representable for 49A but has no C spelling in 49D ({what})"),
    )
    .with_primary(span, "cannot be spelled in the generated header")
    .with_note(Diagnostic::note(
        "this is a compiler inconsistency: the 49A validator accepted the declaration",
    ))
}

/// A rendered C header: the include set plus the ordered items.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CHeader {
    /// Standard headers this translation unit needs, in a fixed order.
    pub includes: Vec<&'static str>,
    pub items: Vec<CItem>,
}

/// One top-level C item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CItem {
    /// A `struct Name { … };` definition. Every record also has a preceding
    /// `CItem::Opaque` forward `typedef`, so the definition text omits the
    /// `typedef`/tag name.
    Record { name: String, fields: Vec<String> },
    /// `typedef struct Name Name;` (forward declaration only).
    Opaque { name: String },
    /// `ret symbol(params);`
    Function {
        ret: String,
        symbol: String,
        params: Vec<String>,
        /// A fully rendered declaration **without** the trailing `;`, for
        /// shapes that cannot be composed from `ret`/`symbol`/`params` alone —
        /// specifically a function returning a function pointer (spec §8.3).
        /// `None` for the ordinary `ret symbol(params)` shape.
        decl: Option<String>,
    },
}

/// True when the record carries `@opaque`.
fn is_opaque(record: &RecordDecl) -> bool {
    record
        .attributes
        .iter()
        .any(|a| matches!(a, Attribute::Opaque))
}

/// Builds the `CHeader` IR for the selected set. Returns the IR and the names of
/// selected declarations that are not linker-visible and therefore not emitted
/// (bodyful `extern(native)` definitions, spec §8.2; rev 19).
///
/// Crate-private: callers must go through [`crate::generate_header`], which
/// runs the Phase 49A validator first. Lowering an unvalidated request could
/// silently drop an unspellable field/parameter.
///
/// SPEC-GAP (§8.2): spec §8.2 says only declarations that are *selected* **and**
/// linker-visible are emitted, but the selected set is caller-supplied and the
/// export-control spelling (P49-10a) is open. Since rev 19 a bodyful `extern(C)`
/// definition is linker-visible, and an explicitly-selected bodyful
/// `extern(native)` definition (not a C-ABI declaration) is validated and
/// omitted; the omission is reported via the returned `not_emitted` list and an
/// informational diagnostic added by [`crate::generate_header`]. No dedicated
/// E49xx code is allocated for this, so none is invented here.
pub(crate) fn build_header(
    request: &HeaderRequest,
) -> Result<(CHeader, Vec<String>), Vec<Diagnostic>> {
    let target = request.target;
    let mut header = CHeader::default();
    let mut not_emitted = Vec::new();
    let mut errors: Vec<Diagnostic> = Vec::new();

    // Forward declarations for every selected record first: this makes pointer
    // cycles among records well-formed and is required for opaque records.
    for decl in &request.declarations {
        if let Declaration::Record(record) = decl {
            header.items.push(CItem::Opaque {
                name: record.name.clone(),
            });
        }
    }

    // Complete record definitions in dependency order: every by-value nested
    // record is defined before its user, so `struct A { B b; }` is valid C even
    // when `A` is selected before `B`. Pointer/opaque cycles impose no order
    // (their forward `typedef`s are already emitted).
    for index in definition_order(request) {
        let Declaration::Record(record) = &request.declarations[index] else {
            continue;
        };
        let mut fields = Vec::with_capacity(record.fields.len());
        for field in &record.fields {
            let Some(spelled) = spell::render_decl(&field.ty, &field.name, target) else {
                errors.push(unspellable(
                    "record field",
                    &format!("{}.{}", record.name, field.name),
                    field.span,
                ));
                continue;
            };
            fields.push(spelled);
        }
        header.items.push(CItem::Record {
            name: record.name.clone(),
            fields,
        });
    }

    // Functions, in request order, only when linker-visible.
    for decl in &request.declarations {
        if let Declaration::Function(function) = decl {
            if !function.linkage.is_linker_visible() {
                not_emitted.push(function.name.clone());
                continue;
            }
            header
                .items
                .push(function_item(function, target, &mut errors));
        }
    }

    header.includes = includes_for(&header);
    if errors.is_empty() {
        Ok((header, not_emitted))
    } else {
        Err(errors)
    }
}

/// Returns the request indices of the complete record definitions in
/// dependency order: each record follows every record it nests **by value**.
/// Only by-value nesting (`Named` reached without crossing a `Ptr`) imposes an
/// order; pointer/opaque references are satisfied by the forward-declaration
/// pass. Stable by request order.
///
/// A by-value cycle is impossible in a valid `@repr(C)` record (infinite size)
/// and is already rejected by the 49A lifecycle check (E4907 via the depth
/// guard); in debug builds a cycle trips an assertion, and in release it falls
/// back to request order rather than dropping records.
fn definition_order(request: &HeaderRequest) -> Vec<usize> {
    let records: Vec<(usize, &RecordDecl)> = request
        .declarations
        .iter()
        .enumerate()
        .filter_map(|(index, decl)| match decl {
            Declaration::Record(record) if !is_opaque(record) && !record.fields.is_empty() => {
                Some((index, record))
            }
            _ => None,
        })
        .collect();
    let position_of: std::collections::BTreeMap<&str, usize> = records
        .iter()
        .enumerate()
        .map(|(position, (_, record))| (record.name.as_str(), position))
        .collect();
    let deps: Vec<Vec<usize>> = records
        .iter()
        .map(|(_, record)| {
            let mut out = Vec::new();
            for field in &record.fields {
                by_value_deps(&field.ty, &position_of, &mut out);
            }
            out
        })
        .collect();

    let mut state = vec![0u8; records.len()];
    let mut order = Vec::with_capacity(records.len());
    for start in 0..records.len() {
        visit(start, &deps, &mut state, &mut order);
    }
    order
        .into_iter()
        .map(|position| records[position].0)
        .collect()
}

/// DFS post-order over by-value record dependencies (0 = unvisited, 1 = open,
/// 2 = done).
fn visit(node: usize, deps: &[Vec<usize>], state: &mut [u8], order: &mut Vec<usize>) {
    match state[node] {
        2 => return,
        1 => {
            debug_assert!(false, "by-value record nesting cycle reached emission");
            return;
        }
        _ => {}
    }
    state[node] = 1;
    for &dep in &deps[node] {
        visit(dep, deps, state, order);
    }
    state[node] = 2;
    order.push(node);
}

/// Collects the positions of complete records referenced **by value** by `ty`.
/// Recurses through fixed arrays (also by value) but stops at any pointer-like
/// indirection, whose target only needs a forward declaration.
fn by_value_deps(
    ty: &TnType,
    position_of: &std::collections::BTreeMap<&str, usize>,
    out: &mut Vec<usize>,
) {
    match ty {
        TnType::Named(name) => {
            if let Some(&position) = position_of.get(name.as_str()) {
                if !out.contains(&position) {
                    out.push(position);
                }
            }
        }
        TnType::Array(inner, _) => by_value_deps(inner, position_of, out),
        _ => {}
    }
}

fn function_item(
    function: &FunctionDecl,
    target: TargetProfile,
    errors: &mut Vec<Diagnostic>,
) -> CItem {
    let symbol = spell::symbol_name(&function.name, &function.attributes);
    let mut params = Vec::with_capacity(function.params.len());
    for param in &function.params {
        match spell::render_decl(&param.ty, &param.name, target) {
            Some(spelled) => params.push(spelled),
            None => errors.push(unspellable(
                "parameter",
                &format!("{}::{}", function.name, param.name),
                param.span,
            )),
        }
    }
    // A function-pointer return type needs the nested declarator spelling
    // `RET (*symbol(own))(inner)`, which the flat `ret`/`params` fields cannot
    // express.
    let decl = if matches!(function.ret, TnType::FnPtr(_)) {
        match spell::render_function(&function.ret, &symbol, &params, target) {
            Some(rendered) => Some(rendered),
            None => {
                errors.push(unspellable(
                    "function-pointer return",
                    &function.name,
                    function.span,
                ));
                None
            }
        }
    } else {
        None
    };
    let ret = match spell::render_type(&function.ret, target) {
        Some(rendered) => rendered,
        None => {
            errors.push(unspellable("return type", &function.name, function.span));
            String::new()
        }
    };
    CItem::Function {
        ret,
        symbol,
        params,
        decl,
    }
}

/// The standard headers the emitted translation unit needs, in a fixed order.
fn includes_for(header: &CHeader) -> Vec<&'static str> {
    let mut needs_stdint = false;
    let mut needs_stddef = false;
    let mut note = |text: &str| {
        if text.contains("size_t") || text.contains("ptrdiff_t") {
            needs_stddef = true;
        }
        if text.contains("int8_t")
            || text.contains("int16_t")
            || text.contains("int32_t")
            || text.contains("int64_t")
            || text.contains("intptr_t")
            || text.contains("uint8_t")
            || text.contains("uint16_t")
            || text.contains("uint32_t")
            || text.contains("uint64_t")
        {
            needs_stdint = true;
        }
    };
    for item in &header.items {
        match item {
            CItem::Record { fields, .. } => {
                for field in fields {
                    note(field);
                }
            }
            CItem::Opaque { .. } => {}
            CItem::Function {
                ret, params, decl, ..
            } => {
                if let Some(decl) = decl {
                    note(decl);
                } else {
                    note(ret);
                    for param in params {
                        note(param);
                    }
                }
            }
        }
    }
    let mut includes = Vec::new();
    if needs_stdint {
        includes.push("<stdint.h>");
    }
    if needs_stddef {
        includes.push("<stddef.h>");
    }
    includes
}

/// Renders the `CHeader` IR as a self-contained C11 header.
pub fn render(header: &CHeader) -> String {
    let mut out = String::new();
    out.push_str("/* Generated by Phase 49D C-header generation. Do not edit by hand. */\n");
    for include in &header.includes {
        out.push_str(&format!("#include {include}\n"));
    }
    if !header.includes.is_empty() {
        out.push('\n');
    }
    for item in &header.items {
        match item {
            CItem::Opaque { name } => {
                out.push_str(&format!("typedef struct {name} {name};\n"));
            }
            CItem::Record { name, fields } => {
                out.push_str(&format!("struct {name} {{\n"));
                for field in fields {
                    out.push_str(&format!("    {field};\n"));
                }
                out.push_str("};\n");
            }
            CItem::Function {
                ret,
                symbol,
                params,
                decl,
            } => {
                if let Some(decl) = decl {
                    out.push_str(decl);
                    out.push_str(";\n");
                    continue;
                }
                let params = if params.is_empty() {
                    "void".to_string()
                } else {
                    params.join(", ")
                };
                out.push_str(&format!("{ret} {symbol}({params});\n"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{FieldDecl, FunctionDecl, ParamDecl, RecordDecl};

    /// CR-ffi-gen-02: an unspellable field is a failed run, never a silently
    /// dropped member of a header that compiles and lies about the ABI.
    #[test]
    fn an_unspellable_field_fails_the_header() {
        let record = RecordDecl::repr_c(
            "Bad",
            vec![
                FieldDecl::new("flag", TnType::Bool),
                FieldDecl::new("ok", TnType::I32),
            ],
        );
        let request = HeaderRequest::new(TargetProfile::WindowsMsvc).record(record);
        let errors = build_header(&request).expect_err("unspellable field");
        assert!(
            errors
                .iter()
                .any(|diagnostic| diagnostic.code == UNSPELLABLE),
            "{:?}",
            errors
                .iter()
                .map(|diagnostic| diagnostic.code.clone())
                .collect::<Vec<_>>()
        );
        assert!(errors[0].message.contains("Bad.flag"), "{:?}", errors[0]);
    }

    /// The same for a parameter and for a return type (which used to become
    /// `void`).
    #[test]
    fn an_unspellable_parameter_or_return_fails_the_header() {
        let param = FunctionDecl::import(
            "takes_bool",
            vec![ParamDecl::new("flag", TnType::Bool)],
            TnType::I32,
        );
        let request = HeaderRequest::new(TargetProfile::WindowsMsvc).function(param);
        let errors = build_header(&request).expect_err("unspellable parameter");
        assert!(errors.iter().any(|d| d.code == UNSPELLABLE), "{errors:?}");

        let ret = FunctionDecl::import("returns_bool", Vec::new(), TnType::Bool);
        let request = HeaderRequest::new(TargetProfile::WindowsMsvc).function(ret);
        let errors = build_header(&request).expect_err("unspellable return");
        assert!(errors.iter().any(|d| d.code == UNSPELLABLE), "{errors:?}");
        assert!(errors[0].message.contains("returns_bool"), "{errors:?}");
    }

    /// A spellable set still builds.
    #[test]
    fn a_spellable_request_still_builds() {
        let record = RecordDecl::repr_c("Point", vec![FieldDecl::new("x", TnType::I32)]);
        let function = FunctionDecl::import(
            "takes_point",
            vec![ParamDecl::new("p", TnType::Named("Point".to_string()))],
            TnType::I32,
        );
        let request = HeaderRequest::new(TargetProfile::WindowsMsvc)
            .record(record)
            .function(function);
        let (header, not_emitted) = build_header(&request).expect("spellable");
        assert!(not_emitted.is_empty());
        assert!(render(&header).contains("takes_point"), "{header:?}");
    }
}
