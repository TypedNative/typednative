//! 49D validation: the same Phase 49A predicates that gate C import gate header
//! generation (spec §8.1, §8.4; Design §70).
//!
//! The selected declarations are lowered into a synthetic resolved surface
//! ([`TyCtx`] + [`TypeTables`]) and handed to the real `ty::abi` validator
//! functions. Generation is all-or-nothing: any error from the validator fails
//! the run and no partial or approximate header is produced.

use std::collections::BTreeMap;

use ast::{
    Attribute as AstAttribute, AttributeArg, Block, ConstValue, ExternAbi,
    FieldDecl as AstFieldDecl, FnDecl, GenericParam, Item, NodeId, Param, StructDecl, TypeRef,
    TypeRefKind,
};
use diag::{Diagnostic, Level};
use resolve::DefId;
use span::Span;
use symbol::sym;
use ty::abi;
use ty::cx::TyCtx;
use ty::kind::{FloatTy, FnSig, FunctionAbi, GenericArgs, IntTy, TyId, TyKind, UintTy};
use ty::tables::TypeTables;

use crate::emit::{self, CHeader};
use crate::ir::{
    dummy_span, Attribute, Declaration, FunctionDecl, HeaderRequest, RecordDecl, TnType,
};

/// The outcome of a header-generation run.
///
/// On any Phase 49A error the header is empty and generation fails as a whole;
/// `diagnostics` carries the reused E4905–E4908 codes (spec §8.4).
#[derive(Clone, Debug)]
pub struct HeaderOutput {
    /// The rendered `.h` text; empty when any error was produced.
    pub header: String,
    /// The `CHeader` IR (`CHeader::default()` when generation failed).
    pub ir: CHeader,
    pub diagnostics: Vec<Diagnostic>,
    /// Selected declarations that were validated but not emitted because they
    /// are not linker-visible under spec §2.8. Since rev 19 the only such
    /// declaration is a bodyful `extern(native)` definition (not a C-ABI
    /// declaration); a bodyful `extern(C)` definition is `ExternalExport` and is
    /// emitted under its linker symbol.
    ///
    /// Contract: this list is the authoritative report of the omission. Each
    /// name also produces an informational [`diag::Diagnostic::note`] in
    /// `diagnostics`, so the omission is visible to a caller that renders
    /// diagnostics without inspecting this field. The notes do not affect
    /// [`HeaderOutput::is_ok`] (only errors do). No E49xx code is allocated for
    /// this omission; none is invented here.
    pub not_emitted: Vec<String>,
}

impl HeaderOutput {
    /// True when the run produced no error.
    pub fn is_ok(&self) -> bool {
        !self.diagnostics.iter().any(|d| d.level == Level::Error)
    }

    /// The distinct diagnostic codes produced, in first-seen order.
    pub fn codes(&self) -> Vec<&str> {
        let mut seen: Vec<&str> = Vec::new();
        for d in &self.diagnostics {
            if !seen.contains(&d.code.as_str()) {
                seen.push(&d.code);
            }
        }
        seen
    }
}

/// Resolves a `--target` triple to a v1 profile, or returns the **E4909**
/// diagnostic for an unsupported profile (spec §3.8).
pub fn resolve_target(triple: Option<&str>) -> Result<abi::TargetProfile, Diagnostic> {
    abi::TargetProfile::of_triple(triple)
        .ok_or_else(|| abi::unsupported_target(triple, dummy_span()))
}

/// Generates a target-specific C header for the selected declaration set,
/// validating every declaration with the Phase 49A validator first.
pub fn generate_header(request: &HeaderRequest) -> HeaderOutput {
    let mut surface = Surface::new(request.target);
    let mut diagnostics = Vec::new();

    surface.register_records(request, &mut diagnostics);
    surface.validate_records(request, &mut diagnostics);
    surface.validate_functions(request, &mut diagnostics);
    surface.validate_placement(request, &mut diagnostics);

    if diagnostics.iter().any(|d| d.level == Level::Error) {
        return HeaderOutput {
            header: String::new(),
            ir: CHeader::default(),
            diagnostics,
            not_emitted: Vec::new(),
        };
    }

    let (ir, not_emitted) = match emit::build_header(request) {
        Ok(value) => value,
        // CR-ffi-gen-02: a validated declaration with no C spelling fails the
        // run. Emitting a header that silently drops a field, a parameter or a
        // return type would compile and lie about the ABI.
        Err(errors) => {
            diagnostics.extend(errors);
            return HeaderOutput {
                header: String::new(),
                ir: CHeader::default(),
                diagnostics,
                not_emitted: Vec::new(),
            };
        }
    };
    for name in &not_emitted {
        diagnostics.push(Diagnostic::note(format!(
            "selected declaration `{name}` is a bodyful `extern(native)` definition, which is \
             not a C-ABI declaration (Phase 49 §8.2), so it was validated but omitted from the \
             generated header"
        )));
    }
    let header = emit::render(&ir);
    HeaderOutput {
        header,
        ir,
        diagnostics,
        not_emitted,
    }
}

/// Synthetic resolved surface for the selected set.
struct Surface {
    cx: TyCtx,
    tables: TypeTables,
    records: BTreeMap<String, RecordEntry>,
    target: abi::TargetProfile,
    /// The next free synthetic `DefId`, shared by selected records and by
    /// `FnPtr`/`Enum` types so every lowered type has a unique identity.
    next_def: u32,
}

struct RecordEntry {
    ty: TyId,
    def: DefId,
}

impl Surface {
    fn new(target: abi::TargetProfile) -> Surface {
        Surface {
            cx: TyCtx::new(),
            tables: TypeTables::default(),
            records: BTreeMap::new(),
            target,
            next_def: 1,
        }
    }

    /// Allocates a `DefId`/`TyId` per selected record so mutual references
    /// resolve, then fills field tables and the `@repr(C)`/`@opaque` sets.
    fn register_records(&mut self, request: &HeaderRequest, diags: &mut Vec<Diagnostic>) {
        let mut next_def = self.next_def.max(1);
        // CR-ffi-gen-03: two selected records with one name used to overwrite
        // each other in `self.records`, so both resolved to the last `DefId`
        // and the header carried two conflicting `struct X` definitions. Reject
        // the duplicate (E4903: one C tag per link unit) and keep the first.
        let mut first_spans: BTreeMap<String, span::Span> = BTreeMap::new();
        for decl in &request.declarations {
            let Declaration::Record(record) = decl else {
                continue;
            };
            if let Some(first) = first_spans.get(&record.name) {
                diags.push(
                    Diagnostic::error(
                        "E4903",
                        format!(
                            "two selected records share the name `{}`; the generated header would \
                             contain two conflicting `struct {}` definitions",
                            record.name, record.name
                        ),
                    )
                    .with_primary(record.span, "duplicate record name")
                    .with_secondary(*first),
                );
                continue;
            }
            first_spans.insert(record.name.clone(), record.span);
            let def = DefId(next_def);
            next_def += 1;
            let ty = self
                .cx
                .mk(TyKind::Struct(def, GenericArgs::types_only(Vec::new())));
            self.records
                .insert(record.name.clone(), RecordEntry { ty, def });
        }
        self.next_def = next_def;

        let mut processed: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        for decl in &request.declarations {
            let Declaration::Record(record) = decl else {
                continue;
            };
            if !processed.insert(record.name.clone()) {
                continue;
            }
            let def = self.records[&record.name].def;
            let attrs = ast_attributes(&record.attributes, record.span);

            let field_ids = record
                .fields
                .iter()
                .map(|field| {
                    self.ty_of(&field.ty, field.span, diags)
                        .unwrap_or_else(|| self.cx.unknown())
                })
                .collect::<Vec<_>>();
            let fields = record
                .fields
                .iter()
                .zip(field_ids.iter())
                .map(|(field, id)| (sym(&field.name), DefId(0), *id))
                .collect::<Vec<_>>();
            self.tables.struct_fields.insert(def, fields);

            if abi::is_opaque(&attrs) {
                if abi::validate_opaque_record(
                    record.span,
                    &attrs,
                    !record.fields.is_empty(),
                    diags,
                ) {
                    self.tables.struct_opaque.insert(def);
                }
            } else if abi::is_repr_c(&attrs) {
                self.tables.struct_repr_c.insert(def);
            } else {
                diags.push(
                    Diagnostic::error(
                        "E4902",
                        "a record selected for C header generation must carry `@repr(C)` \
                         (blanket `@opaque` also requires `@repr(C)`; Phase 49 §2.3–2.4)",
                    )
                    .with_primary(record.span, "record without `@repr(C)`"),
                );
            }
        }
    }

    /// Validates `@repr(C)` record fields through the 49A validator
    /// (**E4905/E4906/E4908**, lifecycle **E4907**).
    fn validate_records(&self, request: &HeaderRequest, diags: &mut Vec<Diagnostic>) {
        for decl in &request.declarations {
            let Declaration::Record(record) = decl else {
                continue;
            };
            if abi::is_opaque(&ast_attributes(&record.attributes, record.span)) {
                continue;
            }
            let entry = &self.records[&record.name];
            let def = entry.def;
            let Some(struct_fields) = self.tables.struct_fields.get(&def) else {
                continue;
            };
            // CR-ffi-gen-04: no early return for a fieldless `@repr(C)` record;
            // the validator handles an empty field list, and skipping it also
            // skipped the SIMD/lifecycle checks (no-ops only while the list is
            // empty, but the invariant should not depend on that).
            let fields = struct_fields.clone();
            let field_spans: Vec<Span> = record.fields.iter().map(|f| f.span).collect();
            let spans: Vec<Span> = field_spans.into_iter().take(fields.len()).collect();
            abi::validate_repr_c_record(
                &self.cx,
                &self.tables,
                &[],
                record.span,
                &fields,
                &spans,
                diags,
            );
        }
    }

    /// Validates each selected `extern(C)` function through the 49A validator
    /// (**E4901/E4902/E4905–E4908/E4910/E4912**).
    fn validate_functions(&mut self, request: &HeaderRequest, diags: &mut Vec<Diagnostic>) {
        for decl in &request.declarations {
            let Declaration::Function(function) = decl else {
                continue;
            };
            let param_ids = function
                .params
                .iter()
                .map(|param| {
                    self.ty_of(&param.ty, param.span, diags)
                        .unwrap_or_else(|| self.cx.unknown())
                })
                .collect::<Vec<_>>();
            let ret = self
                .ty_of(&function.ret, function.span, diags)
                .unwrap_or_else(|| self.cx.unknown());
            let fn_decl = ast_fn(function);
            abi::validate_extern_fn(&self.cx, &self.tables, &fn_decl, &param_ids, ret, diags);
        }
    }

    /// Validates FFI attribute placement across the selected set (**E4902**).
    fn validate_placement(&self, request: &HeaderRequest, diags: &mut Vec<Diagnostic>) {
        let mut items = Vec::new();
        for decl in &request.declarations {
            match decl {
                Declaration::Record(record) => items.push(Item::Struct(ast_struct(record))),
                Declaration::Function(function) => items.push(Item::Fn(ast_fn(function))),
            }
        }
        abi::validate_attribute_placement(&items, diags);
    }

    /// Lowers a TypedNative type into a `TyId` on the synthetic surface,
    /// reporting an unresolved named record as **E4905**.
    fn ty_of(&mut self, ty: &TnType, span: Span, diags: &mut Vec<Diagnostic>) -> Option<TyId> {
        self.ty_of_at(ty, span, diags, 0)
    }

    fn ty_of_at(
        &mut self,
        ty: &TnType,
        span: Span,
        diags: &mut Vec<Diagnostic>,
        depth: u32,
    ) -> Option<TyId> {
        if depth > 64 {
            // SPEC-GAP: the synthetic surface has no dedicated "type nesting
            // too deep" code, so E4905 is reused. Returning `None` silently
            // would let the caller substitute `cx.unknown()`, which
            // `direct_compatible` accepts; report the failure instead of
            // silently admitting an over-deep type (Phase 49 §8.4).
            diags.push(
                Diagnostic::error(
                    "E4905",
                    "type nesting exceeds the 64-level synthetic lowering limit and cannot \
                     be validated as a direct C value (Phase 49 §8.4)",
                )
                .with_primary(span, "over-deep type"),
            );
            return None;
        }
        let id = match ty {
            TnType::Unit => self.cx.unit_id(),
            TnType::I8 => self.cx.mk(TyKind::Int(IntTy::I8)),
            TnType::I16 => self.cx.mk(TyKind::Int(IntTy::I16)),
            TnType::I32 => self.cx.mk(TyKind::Int(IntTy::I32)),
            TnType::I64 => self.cx.mk(TyKind::Int(IntTy::I64)),
            TnType::U8 => self.cx.mk(TyKind::Uint(UintTy::U8)),
            TnType::U16 => self.cx.mk(TyKind::Uint(UintTy::U16)),
            TnType::U32 => self.cx.mk(TyKind::Uint(UintTy::U32)),
            TnType::U64 => self.cx.mk(TyKind::Uint(UintTy::U64)),
            // `ty` has no distinct `isize`/`usize` kind; the 49A direct set
            // admits them by width. The C spelling keeps them as `intptr_t`/
            // `size_t` (recorded as a resolved spec gap in the report).
            TnType::Isize => self.cx.mk(TyKind::Int(IntTy::I64)),
            TnType::Usize => self.cx.mk(TyKind::Uint(UintTy::U64)),
            TnType::F32 => self.cx.mk(TyKind::Float(FloatTy::F32)),
            TnType::F64 => self.cx.mk(TyKind::Float(FloatTy::F64)),
            TnType::Bool => self.cx.mk(TyKind::Bool),
            TnType::Char => self.cx.mk(TyKind::Char),
            TnType::Str => self.cx.mk(TyKind::Str),
            TnType::CInt(alias) => {
                let resolved = alias.resolve(self.target);
                return self.ty_of_at(&resolved, span, diags, depth + 1);
            }
            TnType::Ptr(inner) => {
                let inner = self.ty_of_at(inner, span, diags, depth + 1)?;
                self.cx.mk(TyKind::Ptr(inner))
            }
            TnType::NonNull(inner) => {
                let inner = self.ty_of_at(inner, span, diags, depth + 1)?;
                self.cx.mk(TyKind::NonNull(inner))
            }
            TnType::Slice(inner) => {
                let inner = self.ty_of_at(inner, span, diags, depth + 1)?;
                self.cx.mk(TyKind::Slice(inner))
            }
            TnType::OwnedSlice(inner) => {
                let inner = self.ty_of_at(inner, span, diags, depth + 1)?;
                self.cx.mk(TyKind::OwnedSlice(inner))
            }
            TnType::Array(inner, len) => {
                let inner = self.ty_of_at(inner, span, diags, depth + 1)?;
                self.cx.mk(TyKind::Array(
                    inner,
                    ty::const_generic::ConstTerm::usize(*len as i64),
                ))
            }
            TnType::Named(name) => match self.records.get(name) {
                Some(entry) => entry.ty,
                None => {
                    diags.push(
                        Diagnostic::error(
                            "E4905",
                            format!(
                                "record `{name}` is referenced by the selected declarations \
                                 but is not part of the selected set, so it has no C \
                                 representation (Phase 49 §8.4)"
                            ),
                        )
                        .with_primary(span, "unresolved selected record"),
                    );
                    return None;
                }
            },
            TnType::FnPtr(sig) => {
                let params = sig
                    .params
                    .iter()
                    .map(|param| self.ty_of_at(param, span, diags, depth + 1))
                    .collect::<Option<Vec<_>>>()?;
                let ret = self.ty_of_at(&sig.ret, span, diags, depth + 1)?;
                self.cx.mk(TyKind::Func(FnSig {
                    params,
                    param_access: Vec::new(),
                    ret,
                    generics: Vec::new(),
                    abi: sig.abi,
                }))
            }
            TnType::Enum(en) => {
                let repr = self.ty_of_at(&en.repr, span, diags, depth + 1)?;
                if !matches!(
                    self.cx.kind(self.cx.resolve(repr)),
                    TyKind::Int(_) | TyKind::Uint(_)
                ) {
                    diags.push(
                        Diagnostic::error(
                            "E4905",
                            format!(
                                "enum `{}` has a non-integer `@repr` and is not a direct C \
                                 value (Phase 49 §3.2)",
                                en.name
                            ),
                        )
                        .with_primary(span, "invalid enum representation"),
                    );
                    return None;
                }
                let def = DefId(self.next_def.max(1));
                self.next_def = def.0 + 1;
                let ty = self
                    .cx
                    .mk(TyKind::Enum(def, GenericArgs::types_only(Vec::new())));
                self.tables.enum_repr.insert(def, repr);
                // `ty::abi::enum_total_over_repr` reads only the variant count.
                self.tables
                    .enum_variants
                    .insert(def, vec![DefId(0); en.variants]);
                ty
            }
        };
        Some(id)
    }
}

// ---------------------------------------------------------------------------
// Synthetic AST nodes for the 49A validators
// ---------------------------------------------------------------------------

fn ast_attributes(attributes: &[Attribute], span: Span) -> Vec<AstAttribute> {
    attributes.iter().map(|a| ast_attr(a, span)).collect()
}

fn ast_attr(attribute: &Attribute, span: Span) -> AstAttribute {
    let (path, args) = match attribute {
        Attribute::ReprC => (
            "repr",
            vec![AttributeArg::Positional(ConstValue::Symbol(sym("C")))],
        ),
        Attribute::Opaque => ("opaque", Vec::new()),
        Attribute::Symbol(name) => (
            "symbol",
            vec![AttributeArg::Positional(ConstValue::Str(name.clone()))],
        ),
    };
    AstAttribute {
        id: NodeId(0),
        span,
        name_span: span,
        path: sym(path),
        args,
    }
}

fn ast_type_ref(span: Span) -> TypeRef {
    TypeRef {
        id: NodeId(0),
        span,
        kind: TypeRefKind::Error,
    }
}

fn ast_fn(function: &FunctionDecl) -> FnDecl {
    let span = function.span;
    FnDecl {
        id: NodeId(0),
        span,
        name: sym(&function.name),
        name_span: span,
        generics: (0..function.generics)
            .map(|index| GenericParam {
                id: NodeId(index as u32),
                span,
                name: sym(&format!("T{index}")),
                bounds: Vec::new(),
                is_pack: false,
                const_ty: None,
            })
            .collect(),
        params: function
            .params
            .iter()
            .map(|param| Param {
                id: NodeId(0),
                span: param.span,
                storage: None,
                access: None,
                name: sym(&param.name),
                name_span: param.span,
                path: Vec::new(),
                ty: ast_type_ref(param.span),
            })
            .collect(),
        ret: Some(ast_type_ref(span)),
        body: Block {
            id: NodeId(0),
            span,
            stmts: Vec::new(),
        },
        attributes: ast_attributes(&function.attributes, span),
        is_trusted: false,
        where_clause: None,
        is_meta: false,
        // Phase 47 §3: an FFI declaration is never an async task.
        is_async: false,
        contract: Vec::new(),
        // The declared ABI must reach the validator: `validate_extern_fn`
        // branches on `extern_abi`, so hardcoding `C` would validate an
        // `extern(native)` declaration against the C table (Phase 49 §8.4).
        extern_abi: Some(match function.abi {
            FunctionAbi::Native => ExternAbi::Native,
            // `Internal` is the closure ABI, never a declaration ABI; the
            // `FunctionDecl` constructors default to `C`.
            FunctionAbi::Public => ExternAbi::Public,
            FunctionAbi::C | FunctionAbi::Internal => ExternAbi::C,
        }),
        has_body: function.has_body,
        ret_access: None,
    }
}

fn ast_struct(record: &RecordDecl) -> StructDecl {
    StructDecl {
        id: NodeId(0),
        span: record.span,
        name: sym(&record.name),
        name_span: record.span,
        generics: Vec::new(),
        fields: record
            .fields
            .iter()
            .map(|field| AstFieldDecl {
                id: NodeId(0),
                span: field.span,
                name: sym(&field.name),
                name_span: field.span,
                ty: ast_type_ref(field.span),
                attributes: Vec::new(),
            })
            .collect(),
        // An FFI record is a C-compatible layout: it carries no methods.
        methods: Vec::new(),
        attributes: ast_attributes(&record.attributes, record.span),
    }
}
