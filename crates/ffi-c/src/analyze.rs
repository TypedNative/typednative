//! 49B analysis: selection/reachability (P49-11a), strict diagnostics, and
//! validation through the Phase 49A validator (`ty::abi`).
//!
//! The parser records *all* declarations, tagged with their [`Origin`]. This
//! pass applies the strict rule: top-level declarations of the primary header
//! are selected; declarations from a transitive include are examined only when
//! a selected declaration requires their type. Unsupported unused transitive
//! declarations do not fail; a required unsupported declaration fails
//! deterministically with **E4922**.

use std::collections::{BTreeMap, BTreeSet};

use resolve::DefId;
use ty::abi::{direct_compatible, Direction, Position};
use ty::cx::TyCtx;
use ty::kind::{FloatTy, GenericArgs, IntTy, TyId, TyKind, UintTy};
use ty::tables::TypeTables;

use crate::diagnostics::*;
use crate::ir::*;

/// Emitted IR after selection, reachability, and 49A validation.
#[derive(Clone, Debug, Default)]
pub struct Analyzed {
    /// Complete and opaque records to emit, in deterministic (name) order.
    pub records: Vec<ForeignRecord>,
    /// Bodyless `extern(C)` functions to emit, in source order.
    pub functions: Vec<ForeignFunction>,
    /// Representable object-like macros and enum enumerators to emit.
    pub constants: Vec<ForeignConstant>,
    /// True when at least one strict error was produced.
    pub has_errors: bool,
    pub diagnostics: Vec<TranslationDiagnostic>,
}

impl Analyzed {
    pub fn codes(&self) -> Vec<&'static str> {
        self.diagnostics.iter().map(|d| d.code).collect()
    }
}

/// Runs selection/reachability, strict diagnostics, and 49A validation.
pub fn analyze(unit: &ForeignUnit, target: TargetProfile) -> Analyzed {
    let mut out = Analyzed::default();

    // -- Stage 1: selected (primary) unsupported declarations ----------------
    for (key, decl) in &unit.unsupported {
        if decl.origin.is_primary() {
            out.diagnostics.push(unsupported_diagnostic(
                decl.kind,
                display_name(key),
                &decl.origin,
                true,
            ));
        }
    }
    // Primary function-pointer typedefs (a recorded surface gap) are selected.
    for (name, target) in &unit.typedefs {
        let primary = unit
            .typedef_origins
            .get(name)
            .map(Origin::is_primary)
            .unwrap_or(false);
        if target.contains_function_pointer() && primary {
            out.diagnostics.push(TranslationDiagnostic::new(
                E_REQUIRED_UNSUPPORTED,
                format!(
                    "function-pointer typedef `{name}` cannot be translated: the TypedNative \
                     calling-convention-in-type-identity surface (Phase 49 §2.6) is not yet \
                     implemented"
                ),
                Origin::Primary,
            ));
        }
    }

    // -- Selection: primary supported declarations ---------------------------
    let mut required_records: BTreeSet<String> = BTreeSet::new();
    let mut required_enums: BTreeSet<String> = BTreeSet::new();
    let mut emitted_functions: BTreeSet<String> = BTreeSet::new();
    for (name, record) in &unit.records {
        if record.origin.is_primary() && !unit.unsupported.contains_key(name) {
            required_records.insert(name.clone());
        }
    }
    for (name, enum_decl) in &unit.enums {
        if enum_decl.origin.is_primary() {
            required_enums.insert(name.clone());
        }
    }
    // Primary foreign globals are **not** part of the selected surface in v1
    // (CR-ffi-c-06): the `extern(C) let` binding is a 49A remaining item, so a
    // global has no 49B mapping and P49-11a's "unsupported declarations do not
    // fail" applies. Failing the whole translation for one `extern int errno;`
    // made every real system header unusable even when the binding under test
    // never touched that global. It stays visible as the phase-49 §12.3 L10
    // limitation; a source that uses the missing binding fails at its own use
    // site, which is the precise diagnostic.
    let _ = &unit.globals;

    // -- Reachability from selected functions' signatures and record fields --
    let mut work: Vec<ForeignType> = Vec::new();
    for function in &unit.functions {
        if !function.origin.is_primary() {
            continue;
        }
        emitted_functions.insert(function.name.clone());
        for (_, ty) in &function.sig.params {
            work.push(ty.clone());
        }
        work.push(function.sig.ret.clone());
    }
    // Primary record fields pull in included record types transitively.
    for name in required_records.clone() {
        if let Some(record) = unit.records.get(&name) {
            for field in &record.fields {
                work.push(field.ty.clone());
            }
        }
    }

    let mut visited: BTreeSet<String> = BTreeSet::new();
    while let Some(ty) = work.pop() {
        match ty {
            ForeignType::Ptr(inner) => work.push(*inner),
            ForeignType::FixedArray(_, 0) => {
                out.diagnostics.push(TranslationDiagnostic::new(
                    E_REQUIRED_UNSUPPORTED,
                    "unsized/flexible array member cannot be translated (Phase 49 §6.3)",
                    Origin::Primary,
                ));
            }
            ForeignType::FixedArray(inner, _) => work.push(*inner),
            ForeignType::Named(name) => {
                if !visited.insert(name.clone()) {
                    continue;
                }
                if let Some(record) = unit.records.get(&name) {
                    if !required_records.contains(&name) {
                        required_records.insert(name.clone());
                    }
                    for field in &record.fields {
                        work.push(field.ty.clone());
                    }
                } else if unit.enums.contains_key(&name) {
                    required_enums.insert(name.clone());
                } else if let Some(target) = unit.typedefs.get(&name) {
                    match target {
                        ForeignType::FunctionPointer(_) => {
                            out.diagnostics.push(required_fnptr(name.clone()));
                        }
                        other => work.push(other.clone()),
                    }
                } else if let Some(decl) = unit.unsupported.get(&name) {
                    if !decl.origin.is_primary() {
                        out.diagnostics.push(unsupported_diagnostic(
                            decl.kind,
                            name.clone(),
                            &decl.origin,
                            false,
                        ));
                    }
                } else {
                    out.diagnostics.push(TranslationDiagnostic::new(
                        E_REQUIRED_UNSUPPORTED,
                        format!(
                            "selected declaration requires type `{name}`, which strict 49B could \
                             not resolve (unparsed include or unsupported declaration)"
                        ),
                        Origin::Primary,
                    ));
                }
            }
            ForeignType::FunctionPointer(_) => {
                out.diagnostics
                    .push(required_fnptr("<function type>".to_string()));
            }
            ForeignType::Void | ForeignType::Scalar(_) | ForeignType::CInt(_) => {}
        }
    }

    // -- Collect the emit set in deterministic order -------------------------
    for name in &required_records {
        if let Some(record) = unit.records.get(name) {
            out.records.push(record.clone());
        }
    }
    for name in &required_enums {
        if let Some(enum_decl) = unit.enums.get(name) {
            for (variant, value) in &enum_decl.variants {
                out.constants.push(ForeignConstant {
                    name: variant.clone(),
                    literal: value.to_string(),
                    origin: enum_decl.origin.clone(),
                });
            }
        }
    }
    // Macros (object-like, representable) from the primary header and required?
    // Macros have no type identity, so only primary macros are emitted.
    for constant in &unit.constants {
        if constant.origin.is_primary() {
            out.constants.push(constant.clone());
        }
    }
    for function in &unit.functions {
        if emitted_functions.contains(&function.name) {
            out.functions.push(function.clone());
        }
    }

    // -- Stage 2: 49A validator on the emitted surface -----------------------
    let mut surface_diags = Vec::new();
    validate_surface(unit, &out, target, &mut surface_diags);
    out.diagnostics.extend(surface_diags);

    out.has_errors = !out.diagnostics.is_empty();
    out
}

fn unsupported_diagnostic(
    kind: UnsupportedKind,
    name: String,
    origin: &Origin,
    selected: bool,
) -> TranslationDiagnostic {
    let what = kind.describe();
    let message = if selected {
        format!("{what} `{name}` is unsupported by strict 49B translation (Phase 49 §6.5)")
    } else {
        format!(
            "selected declaration requires unsupported {what} `{name}` (Phase 49 §6.2); \
             a required unsupported declaration fails deterministically"
        )
    };
    let target = if selected {
        Origin::Primary
    } else {
        origin.clone()
    };
    TranslationDiagnostic::new(
        if selected {
            kind.code()
        } else {
            E_REQUIRED_UNSUPPORTED
        },
        message,
        target,
    )
}

fn required_fnptr(name: String) -> TranslationDiagnostic {
    TranslationDiagnostic::new(
        E_REQUIRED_UNSUPPORTED,
        format!(
            "selected declaration requires function-pointer type `{name}`; the TypedNative \
             calling-convention-in-type-identity surface (Phase 49 §2.6) is not yet implemented"
        ),
        Origin::Primary,
    )
}

fn display_name(key: &str) -> String {
    key.strip_prefix("macro:").unwrap_or(key).to_string()
}

// ---------------------------------------------------------------------------
// 49A validator surface
// ---------------------------------------------------------------------------

/// A synthetic type surface built from the emitted IR so the real
/// `ty::abi` validator can be applied to generated declarations. Records get
/// synthetic `DefId`s and are registered in `TypeTables` exactly as the
/// resolver would register `@repr(C)`/`@opaque` records.
struct Surface {
    cx: TyCtx,
    tables: TypeTables,
    ids: BTreeMap<String, TyId>,
    /// The selected target profile, so a `c_*` alias resolves to its concrete
    /// width before the 49A validator sees it (Phase 49 §3.8).
    target: TargetProfile,
}

impl Surface {
    fn new(target: TargetProfile) -> Surface {
        Surface {
            cx: TyCtx::new(),
            tables: TypeTables::default(),
            ids: BTreeMap::new(),
            target,
        }
    }

    fn scalar(&mut self, s: Scalar) -> TyId {
        let kind = match s {
            Scalar::I8 => TyKind::Int(IntTy::I8),
            Scalar::I16 => TyKind::Int(IntTy::I16),
            Scalar::I32 => TyKind::Int(IntTy::I32),
            Scalar::I64 => TyKind::Int(IntTy::I64),
            Scalar::U8 => TyKind::Uint(UintTy::U8),
            Scalar::U16 => TyKind::Uint(UintTy::U16),
            Scalar::U32 => TyKind::Uint(UintTy::U32),
            Scalar::U64 => TyKind::Uint(UintTy::U64),
            Scalar::F32 => TyKind::Float(FloatTy::F32),
            Scalar::F64 => TyKind::Float(FloatTy::F64),
        };
        self.cx.mk(kind)
    }

    fn register_record(&mut self, record: &ForeignRecord, def: DefId) {
        let ty = self
            .cx
            .mk(TyKind::Struct(def, GenericArgs::types_only(Vec::new())));
        self.ids.insert(record.name.clone(), ty);
        if record.complete {
            self.tables.struct_repr_c.insert(def);
        } else {
            self.tables.struct_opaque.insert(def);
        }
    }

    fn register_enum(&mut self, enum_decl: &ForeignEnum) {
        let ty = self.scalar(enum_decl.underlying);
        self.ids.insert(enum_decl.name.clone(), ty);
    }

    fn type_id(&mut self, unit: &ForeignUnit, ty: &ForeignType) -> Option<TyId> {
        self.type_id_at(unit, ty, 0)
    }

    fn type_id_at(&mut self, unit: &ForeignUnit, ty: &ForeignType, depth: u32) -> Option<TyId> {
        if depth > 64 {
            return None;
        }
        match ty {
            ForeignType::Void => Some(self.cx.unit_id()),
            ForeignType::Scalar(s) => Some(self.scalar(*s)),
            ForeignType::CInt(c) => Some(self.scalar(c.resolve(self.target))),
            ForeignType::Ptr(inner) => {
                let inner = self.type_id_at(unit, inner, depth + 1)?;
                Some(self.cx.mk(TyKind::Ptr(inner)))
            }
            ForeignType::FixedArray(elem, 0) => {
                let _ = elem;
                None
            }
            ForeignType::FixedArray(elem, n) => {
                let elem = self.type_id_at(unit, elem, depth + 1)?;
                Some(self.cx.mk(TyKind::Array(
                    elem,
                    ty::const_generic::ConstTerm::usize(*n as i64),
                )))
            }
            ForeignType::Named(name) => {
                if let Some(id) = self.ids.get(name) {
                    return Some(*id);
                }
                if let Some(target) = unit.typedefs.get(name) {
                    return self.type_id_at(unit, target, depth + 1);
                }
                None
            }
            ForeignType::FunctionPointer(_) => None,
        }
    }
}

fn validate_surface(
    unit: &ForeignUnit,
    analyzed: &Analyzed,
    target: TargetProfile,
    diags: &mut Vec<TranslationDiagnostic>,
) {
    let mut surface = Surface::new(target);
    // Register every emitted record/enum first (mutual references allowed).
    for (index, record) in analyzed.records.iter().enumerate() {
        surface.register_record(record, DefId(index as u32 + 1));
    }
    for enum_decl in unit.enums.values() {
        surface.register_enum(enum_decl);
    }

    // Records: fields at Position::Field (E4905/E4906/E4908/E4910).
    for record in &analyzed.records {
        for field in &record.fields {
            let Some(id) = surface.type_id(unit, &field.ty) else {
                // CR-ffi-c-07: the reachability pass normally reports the path
                // that produced this `None`, but that defence is non-local. The
                // invariant is enforced here, at the point of use: an emitted
                // declaration must never skip 49A validation silently.
                diags.push(unvalidated_surface(&format!(
                    "field `{}` of `{}`",
                    field.name, record.name
                )));
                continue;
            };
            check(
                &surface,
                id,
                Position::Field,
                Direction::Outbound,
                &format!("field `{}` of `{}`", field.name, record.name),
                diags,
            );
        }
    }

    // Functions: parameters (outbound) and return (inbound) for an import.
    for function in &analyzed.functions {
        for (name, ty) in &function.sig.params {
            let Some(id) = surface.type_id(unit, ty) else {
                diags.push(unvalidated_surface(&format!(
                    "parameter `{name}` of `{}`",
                    function.name
                )));
                continue;
            };
            check(
                &surface,
                id,
                Position::Parameter,
                Direction::Outbound,
                &format!("parameter `{name}` of `{}`", function.name),
                diags,
            );
        }
        let Some(id) = surface.type_id(unit, &function.sig.ret) else {
            diags.push(unvalidated_surface(&format!(
                "return type of `{}`",
                function.name
            )));
            continue;
        };
        // A `void`/`unit` return is legal.
        if matches!(surface.cx.kind(surface.cx.resolve(id)), TyKind::Unit) {
            continue;
        }
        check(
            &surface,
            id,
            Position::Return,
            Direction::Inbound,
            &format!("return type of `{}`", function.name),
            diags,
        );
    }
}

/// CR-ffi-c-07: a declaration the surface could not lower to a validated type.
/// Reachability reports every current path that yields `None`; this keeps the
/// invariant local so a future reachability change cannot accept an
/// unvalidated surface.
fn unvalidated_surface(subject: &str) -> TranslationDiagnostic {
    TranslationDiagnostic::new(
        E_REQUIRED_UNSUPPORTED,
        format!("{subject} could not be lowered to a validated type (internal)"),
        Origin::Primary,
    )
}

fn check(
    surface: &Surface,
    ty: TyId,
    position: Position,
    direction: Direction,
    subject: &str,
    diags: &mut Vec<TranslationDiagnostic>,
) {
    if let Err(reject) = direct_compatible(&surface.cx, &surface.tables, ty, position, direction) {
        diags.push(TranslationDiagnostic::new(
            reject.code,
            format!("{subject}: {}", reject.message),
            Origin::Primary,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fn_ptr_sig() -> ForeignFnSig {
        ForeignFnSig {
            params: Vec::new(),
            ret: ForeignType::Void,
            variadic: false,
        }
    }

    fn fn_ptr() -> ForeignType {
        ForeignType::FunctionPointer(Box::new(fn_ptr_sig()))
    }

    /// CR-ffi-c-07: with no reachability pass to lean on, each unlowerable
    /// field/parameter/return is still rejected at the point of use.
    #[test]
    fn an_unlowerable_surface_is_e4922_at_the_point_of_use() {
        let unit = ForeignUnit::default();
        let analyzed = Analyzed {
            records: vec![ForeignRecord {
                name: "Bad".to_string(),
                complete: true,
                fields: vec![ForeignField {
                    name: "cb".to_string(),
                    ty: fn_ptr(),
                }],
                origin: Origin::Primary,
            }],
            functions: vec![ForeignFunction {
                name: "bad".to_string(),
                symbol: "bad".to_string(),
                sig: ForeignFnSig {
                    params: vec![("cb".to_string(), fn_ptr())],
                    ret: fn_ptr(),
                    variadic: false,
                },
                origin: Origin::Primary,
            }],
            constants: Vec::new(),
            has_errors: false,
            diagnostics: Vec::new(),
        };
        let mut diags = Vec::new();
        validate_surface(&unit, &analyzed, TargetProfile::WindowsMsvc, &mut diags);
        assert_eq!(
            diags
                .iter()
                .filter(|diagnostic| diagnostic.code == E_REQUIRED_UNSUPPORTED)
                .count(),
            3,
            "{diags:?}"
        );
        let messages: Vec<&str> = diags.iter().map(|d| d.message.as_str()).collect();
        assert!(
            messages
                .iter()
                .any(|message| message.contains("field `cb` of `Bad`")),
            "{messages:?}"
        );
        assert!(
            messages
                .iter()
                .any(|message| message.contains("parameter `cb` of `bad`")),
            "{messages:?}"
        );
        assert!(
            messages
                .iter()
                .any(|message| message.contains("return type of `bad`")),
            "{messages:?}"
        );
    }
}
