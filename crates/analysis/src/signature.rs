//! Signature help: the declared parameters of the call around the cursor
//! (Phase 56 section 5.17).
//!
//! The query finds the innermost call expression containing the position, asks
//! the checker which declaration the call selected and reads the declared
//! signature. No textual scan of names and no second signature index: the
//! parameters come from the same `fn_sigs`/`fn_param_defs` tables a call
//! checks against.

use std::collections::HashMap;

use ast::{Access, Expr, ExprKind};
use resolve::DefId;
use span::SourceId;
use ty::kind::FnSig;
use ty::TyKind;

use crate::frontend::{Frontend, FrontendData};
use crate::query::documentation;
use crate::typetext::{type_text, type_text_with};

/// One signature in the answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignatureCandidate {
    /// `function <name>(<parameter>, ...): <return>`.
    pub label: String,
    /// Each declared parameter, exactly as it appears in `label`.
    pub parameters: Vec<String>,
    /// The declaration's documentation block, when it has one (Phase 56
    /// rev 33). A builtin answers with its table description.
    pub documentation: Option<String>,
}

/// The signature of the call around the cursor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignatureHelp {
    /// The selected signature's label (`candidates[active_signature]`).
    pub label: String,
    /// The selected signature's parameters.
    pub parameters: Vec<String>,
    /// The parameter the cursor is on, when the declaration has one.
    pub active: Option<u32>,
    /// The selected signature first only when it is the first overload; the
    /// full candidate list preserves the overload group's declaration order.
    pub candidates: Vec<SignatureCandidate>,
    /// The index of the selected signature in `candidates`.
    pub active_signature: u32,
}

impl Frontend {
    /// The signature of the innermost call whose argument list contains
    /// `byte`, or `None` when no call does.
    pub fn signature_help(&self, src: SourceId, byte: u32) -> Option<SignatureHelp> {
        let data = self.data.as_ref()?;
        let file = self.sources.try_file(src)?;
        let text = file.text();
        let call = crate::ast_walk::calls(&data.flat_ast.items)
            .into_iter()
            .filter(|call| call.span.src == src && call.span.lo.0 <= byte && byte < call.span.hi.0)
            .min_by_key(|call| call.span.hi.0 - call.span.lo.0)?;
        let ExprKind::Call { callee, args } = &call.kind else {
            return None;
        };
        // The cursor must be strictly between the call's parentheses. The
        // callee ends before them and the call's span ends at the `)`, so the
        // first `(` after the callee is the argument list's opening.
        let callee_end = callee.span.hi.0 as usize;
        let call_end = call.span.hi.0 as usize;
        let open =
            text.get(callee_end..call_end.min(text.len()))?.find('(')? as u32 + callee.span.hi.0;
        let close = call.span.hi.0.saturating_sub(1);
        if byte <= open || byte > close {
            return None;
        }
        let definition = call_definition(data, call);
        let Some(selected_signature) =
            definition.and_then(|definition| data.check.tables.fn_sigs.get(&definition))
        else {
            if let Some(definition) = definition {
                if data
                    .defs
                    .try_get(definition)
                    .is_some_and(|definition| definition.kind == resolve::DefKind::BuiltinFn)
                {
                    return builtin_signature_help_for_call(data, call, args, byte);
                }
            }
            if let Some(help) = function_value_signature_help(data, call, args, byte) {
                return Some(help);
            }
            return builtin_signature_help_for_call(data, call, args, byte);
        };
        let definition = definition.expect("the signature names a definition");
        // Phase 56 rev 33: render the call's generic arguments instead of the
        // declared `T`. A method's receiver instance contributes its type
        // arguments; the call's own arguments follow.
        let substitution = call_substitution(data, call, callee, selected_signature);
        let parameter_defs = data.check.tables.fn_param_defs.get(&definition);
        let offset = receiver_offset(data, call);
        let selected_parameters: Vec<String> = selected_signature
            .params
            .iter()
            .enumerate()
            .skip(offset)
            .map(|(index, ty)| {
                parameter_label(
                    data,
                    selected_signature,
                    parameter_defs,
                    index,
                    *ty,
                    &substitution,
                )
            })
            .collect();
        let passed = args.iter().filter(|arg| arg.span.hi.0 <= byte).count();
        let active = if selected_parameters.is_empty() {
            None
        } else {
            Some(passed.min(selected_parameters.len() - 1) as u32)
        };
        let empty = HashMap::new();
        let mut candidates = Vec::new();
        let mut active_signature = 0;
        for member in overload_members(data, definition) {
            let Some(signature) = data.check.tables.fn_sigs.get(&member) else {
                continue;
            };
            if member == definition {
                active_signature = candidates.len();
            }
            let member_substitution = if member == definition {
                &substitution
            } else {
                &empty
            };
            let parameter_defs = data.check.tables.fn_param_defs.get(&member);
            let parameters: Vec<String> = signature
                .params
                .iter()
                .enumerate()
                .skip(offset)
                .map(|(index, ty)| {
                    parameter_label(
                        data,
                        signature,
                        parameter_defs,
                        index,
                        *ty,
                        member_substitution,
                    )
                })
                .collect();
            let name = data
                .defs
                .try_get(member)
                .map(|definition| definition.name.to_string())
                .unwrap_or_else(|| "<function>".to_string());
            candidates.push(SignatureCandidate {
                label: format!(
                    "function {name}({}): {}",
                    parameters.join(", "),
                    type_text_with(data, signature.ret, member_substitution)
                ),
                parameters,
                documentation: documentation(&self.sources, member, data),
            });
        }
        Some(SignatureHelp {
            label: format!(
                "function {}({}): {}",
                data.defs
                    .try_get(definition)
                    .map(|definition| definition.name.to_string())
                    .unwrap_or_else(|| "<function>".to_string()),
                selected_parameters.join(", "),
                type_text_with(data, selected_signature.ret, &substitution)
            ),
            parameters: selected_parameters,
            active,
            candidates,
            active_signature: active_signature as u32,
        })
    }
}

/// The declaration a call selected: a method (`method_calls`), the free
/// function a UFCS tier-3 call rewrote to, the selected overload member, or the
/// ordinary function the callee names. Shared with the inlay-hint query
/// (Phase 56 section 5.13).
pub(crate) fn call_definition(data: &FrontendData, call: &Expr) -> Option<resolve::DefId> {
    if let Some(definition) = data.check.method_calls.get(&call.id) {
        return Some(*definition);
    }
    // A dynamic interface, bound or default call is dispatched, not called
    // directly, so the checker records its contract/default declaration here
    // rather than in `method_calls`.
    if let Some(definition) = data.check.method_use_defs.get(&call.id) {
        return Some(*definition);
    }
    if data.check.ufcs_calls.contains(&call.id) {
        if let Some(rewritten) = data.resolution.ufcs_rewrites.get(&call.id) {
            if let ExprKind::Call { callee, .. } = &rewritten.kind {
                return data.resolution.def_of(callee.id);
            }
        }
    }
    if let Some(definition) = data.check.call_targets.get(&call.id) {
        return Some(*definition);
    }
    let ExprKind::Call { callee, .. } = &call.kind else {
        return None;
    };
    data.resolution.def_of(callee.id)
}

/// The signature help of a prelude builtin from the static table.
fn builtin_signature_help_for_call(
    data: &FrontendData,
    call: &Expr,
    args: &[Expr],
    byte: u32,
) -> Option<SignatureHelp> {
    if let Some(definition) = call_definition(data, call) {
        if let Some(definition) = data.defs.try_get(definition) {
            if definition.kind == resolve::DefKind::BuiltinFn {
                if let Some(help) = builtin_signature_help(definition.name.as_ref(), args, byte) {
                    return Some(help);
                }
            }
        }
    }
    let ExprKind::Call { callee, .. } = &call.kind else {
        return None;
    };
    let name = match &callee.kind {
        ExprKind::Path(name) => Some(name.as_ref()),
        ExprKind::TypeRef(ty) => match &ty.kind {
            ast::TypeRefKind::Path { segments } => {
                segments.last().map(|segment| segment.name.as_ref())
            }
            _ => None,
        },
        _ => None,
    }?;
    builtin_signature_help(name, args, byte)
}

fn builtin_signature_help(name: &str, args: &[Expr], byte: u32) -> Option<SignatureHelp> {
    let builtin = crate::members::builtin(name)?;
    let signature = builtin.signature;
    let open = signature.find('(')?;
    let close = matching_paren(signature, open)?;
    let parameters = split_parameters(&signature[open + 1..close]);
    let ret = signature[close + 1..].trim_start_matches(':').trim();
    let label = format!("function {name}({}): {ret}", parameters.join(", "));
    let passed = args.iter().filter(|arg| arg.span.hi.0 <= byte).count();
    let active = (!parameters.is_empty()).then(|| passed.min(parameters.len() - 1) as u32);
    Some(SignatureHelp {
        label: label.clone(),
        parameters: parameters.clone(),
        active,
        candidates: vec![SignatureCandidate {
            label,
            parameters,
            documentation: Some(builtin.documentation.to_string()),
        }],
        active_signature: 0,
    })
}

fn matching_paren(signature: &str, open: usize) -> Option<usize> {
    let bytes = signature.as_bytes();
    let mut depth = 0u32;
    for (index, byte) in bytes.iter().enumerate().skip(open) {
        match byte {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

/// Splits a parameter list at top-level commas (a generic or function type
/// keeps its own commas).
fn split_parameters(parameters: &str) -> Vec<String> {
    if parameters.trim().is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    for (index, ch) in parameters.char_indices() {
        match ch {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(parameters[start..index].trim().to_string());
                start = index + 1;
            }
            _ => {}
        }
    }
    out.push(parameters[start..].trim().to_string());
    out
}

/// The members of the overload group that contains `definition`, in group
/// order, or just `definition` for an ordinary function.
fn overload_members(data: &FrontendData, definition: resolve::DefId) -> Vec<resolve::DefId> {
    data.resolution
        .overload_groups
        .iter()
        .filter(|(_, members)| members.contains(&definition))
        .min_by_key(|(group, _)| group.0)
        .map(|(_, members)| members.clone())
        .unwrap_or_else(|| vec![definition])
}

/// How many declared parameters precede the call's first explicit argument.
/// A method's receiver is parameter 0 whether it is the callee's base or (for
/// a UFCS rewrite and a qualified extension call) the first argument; an
/// associated function has no receiver. Shared with the inlay-hint query.
pub(crate) fn receiver_offset(data: &FrontendData, call: &Expr) -> usize {
    if data.check.ufcs_calls.contains(&call.id) {
        return 1;
    }
    if let Some(definition) = data.check.method_calls.get(&call.id) {
        if data.check.tables.static_methods.contains(definition)
            || data.check.qualified_extension_calls.contains(&call.id)
        {
            return 0;
        }
        return 1;
    }
    if data.check.method_use_defs.contains_key(&call.id) {
        return 1;
    }
    0
}

/// A call whose callee has a function type (`g(1)` with
/// `g: function(i32): i32`) has no declaration to read `fn_sigs` from; the
/// type itself is the signature (Phase 56 rev 33).
fn function_value_signature_help(
    data: &FrontendData,
    call: &Expr,
    args: &[Expr],
    byte: u32,
) -> Option<SignatureHelp> {
    let ExprKind::Call { callee, .. } = &call.kind else {
        return None;
    };
    let ty = data.check.types.get(&callee.id).copied()?;
    let cx = &data.check.cx;
    let TyKind::Func(signature) = cx.kind(cx.resolve(ty)) else {
        return None;
    };
    let empty = HashMap::new();
    let parameters: Vec<String> = signature
        .params
        .iter()
        .enumerate()
        .map(|(index, ty)| parameter_label(data, signature, None, index, *ty, &empty))
        .collect();
    let passed = args.iter().filter(|arg| arg.span.hi.0 <= byte).count();
    let active = if parameters.is_empty() {
        None
    } else {
        Some(passed.min(parameters.len() - 1) as u32)
    };
    let name = callee_name(callee).unwrap_or_else(|| "function".to_string());
    let label = format!(
        "function {name}({}): {}",
        parameters.join(", "),
        type_text(data, signature.ret)
    );
    Some(SignatureHelp {
        label: label.clone(),
        parameters: parameters.clone(),
        active,
        candidates: vec![SignatureCandidate {
            label,
            parameters,
            documentation: None,
        }],
        active_signature: 0,
    })
}

fn callee_name(callee: &Expr) -> Option<String> {
    match &callee.kind {
        ExprKind::Path(name) => Some(name.to_string()),
        ExprKind::Field { name, .. } => Some(name.to_string()),
        ExprKind::TypeRef(ty) => match &ty.kind {
            ast::TypeRefKind::Path { segments } => {
                segments.last().map(|segment| segment.name.to_string())
            }
            _ => None,
        },
        _ => None,
    }
}

/// The call's generic arguments, keyed by the declaration's generic parameter.
/// A method's receiver instance contributes its type arguments first; the
/// call's own arguments follow (the checker records the declaration prefix when
/// the receiver is generic).
fn call_substitution(
    data: &FrontendData,
    call: &Expr,
    callee: &Expr,
    signature: &FnSig,
) -> HashMap<DefId, ty::TyId> {
    let mut substitution = HashMap::new();
    if let ExprKind::Field { base, .. } = &callee.kind {
        if let Some(ty) = data.check.types.get(&base.id).copied() {
            record_type_arguments(data, ty, &mut substitution);
        }
    }
    let arguments = data
        .check
        .call_substs
        .get(&call.id)
        .or_else(|| data.check.call_substs.get(&callee.id));
    if let Some(arguments) = arguments {
        let generics: Vec<DefId> = signature
            .generics
            .iter()
            .copied()
            .filter(|generic| !data.resolution.const_params.contains(generic))
            .collect();
        let start = arguments.types.len().saturating_sub(generics.len());
        for (generic, ty) in generics.iter().zip(arguments.types[start..].iter()) {
            substitution.insert(*generic, *ty);
        }
    }
    substitution
}

fn record_type_arguments(
    data: &FrontendData,
    ty: ty::TyId,
    substitution: &mut HashMap<DefId, ty::TyId>,
) {
    let cx = &data.check.cx;
    let (definition, arguments) = match cx.kind(cx.resolve(ty)) {
        TyKind::Struct(definition, arguments)
        | TyKind::Class(definition, arguments)
        | TyKind::Enum(definition, arguments)
        | TyKind::Interface(definition, arguments) => (*definition, arguments),
        _ => return,
    };
    let Some(parameters) = data.resolution.decl_generics.get(&definition) else {
        return;
    };
    let parameters: Vec<DefId> = parameters
        .iter()
        .copied()
        .filter(|parameter| !data.resolution.const_params.contains(parameter))
        .collect();
    for (parameter, argument) in parameters.iter().zip(arguments.types.iter()) {
        substitution.insert(*parameter, *argument);
    }
}

fn parameter_label(
    data: &FrontendData,
    signature: &FnSig,
    parameter_defs: Option<&Vec<resolve::DefId>>,
    index: usize,
    ty: ty::TyId,
    substitution: &HashMap<DefId, ty::TyId>,
) -> String {
    let access = match signature.param_access.get(index) {
        Some(Access::Write) => "write ",
        Some(Access::Move) => "move ",
        _ => "",
    };
    let ty = type_text_with(data, ty, substitution);
    let name = parameter_defs
        .and_then(|defs| defs.get(index))
        .and_then(|definition| data.defs.try_get(*definition))
        .map(|definition| definition.name.to_string());
    match name {
        Some(name) => format!("{access}{name}: {ty}"),
        None => format!("{access}{ty}"),
    }
}
