use crate::{const_::*, cx::*, kind::*, layout::*, meta::*, tables::*, typemap::*};
use ast::*;
use diag::Diagnostic;
use resolve::{DefId, DefKind, DefTable, Resolution};
use span::{SourceId, Span};
use std::collections::{HashMap, HashSet};
use std::num::{IntErrorKind, ParseIntError};
use symbol::Symbol;

mod attrs;
mod builtin;
mod call;
mod class_layout;
mod collect;
pub mod completion;
mod configure;
mod conformance;
mod constant_time;
mod deprecation;
mod exhaustiveness;
mod expr;
mod extension;
mod ffi;
mod field;
mod finish;
mod incremental;
mod infer;
mod operator;
mod parallel;
mod pattern;
mod predicate;
mod simd;
mod static_if;
mod stmt;
mod storage;
mod target_fact;
pub use target_fact::eval_target_compare;
mod type_lower;
mod type_member;
mod type_property;

pub use incremental::{check_configured_incremental, CheckOutcome, IncrementalCheck};

/// Input to class-layout computation: per class, its base and its own fields.
type ClassLayoutInput = HashMap<DefId, (Option<DefId>, Vec<(Symbol, DefId, TyId)>)>;

fn parse_integer_literal(raw: &str, base: u32) -> Result<u64, ParseIntError> {
    let digits = raw
        .trim_start_matches("0x")
        .trim_start_matches("0X")
        .trim_start_matches("0o")
        .trim_start_matches("0O")
        .trim_start_matches("0b")
        .trim_start_matches("0B")
        .replace('_', "");
    u64::from_str_radix(&digits, base)
}

fn integer_literal_magnitude(raw: &str, base: u32) -> Option<u64> {
    parse_integer_literal(raw, base).ok()
}

fn integer_literal_parts(expr: &Expr) -> Option<(&str, u32, bool)> {
    match &expr.kind {
        ExprKind::Literal(Literal::Int { raw, base }) => Some((raw, *base, false)),
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } => match &operand.kind {
            ExprKind::Literal(Literal::Int { raw, base }) => Some((raw, *base, true)),
            _ => None,
        },
        _ => None,
    }
}

/// The evaluator stores every integer as an `i64` bit pattern. A positive
/// literal above `i64::MAX` in an untyped expression may therefore look
/// negative until the surrounding unsigned context is applied.
fn contains_large_positive_integer_literal(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Literal(Literal::Int { raw, base }) => {
            integer_literal_magnitude(raw, *base).is_some_and(|n| n > i64::MAX as u64)
        }
        ExprKind::Binary { lhs, rhs, .. } => {
            contains_large_positive_integer_literal(lhs)
                || contains_large_positive_integer_literal(rhs)
        }
        _ => false,
    }
}

/// How demanding a receiver/binding access is. A higher rank requires more from
/// the caller. `None` means no explicit intent (owns/moves).
/// Def kinds that denote a *type* (a possible type-as-receiver base): used to
/// tell the member form `Type.member<T>(Ã¢â‚¬Â¦)` from a value call.
fn is_type_def_kind(kind: DefKind) -> bool {
    matches!(
        kind,
        DefKind::Struct
            | DefKind::Enum
            | DefKind::Class
            | DefKind::Distinct
            | DefKind::Interface
            | DefKind::BuiltinType
            | DefKind::Param
    )
}

/// How demanding a receiver/binding access is. A higher rank requires more from
/// the caller. `None` means no explicit intent (owns/moves).
fn access_rank(access: Option<Access>) -> u8 {
    match access {
        None | Some(Access::Move) => 2,
        Some(Access::Write) => 1,
        Some(Access::Read) => 0,
    }
}

/// Human-readable receiver/binding access for the single-method access
/// diagnostic (Phase 24 rev 5, G08). `None` (no explicit intent) behaves as an
/// owning/`move` access, matching [`access_rank`].
fn access_name(access: Option<Access>) -> &'static str {
    match access {
        Some(Access::Read) => "read",
        Some(Access::Write) => "write",
        Some(Access::Move) | None => "move",
    }
}

/// The access mark of an argument and the value it marks (S16): `f(write x)`
/// is `(Some(Write), x)` and `f(x)` is `(None, x)`. Every consumer of an
/// argument works on the value, so a mark never hides a node from a coercion
/// or a place check.
fn split_arg(arg: &Expr) -> (Option<Access>, &Expr) {
    match &arg.kind {
        ExprKind::Arg { access, value } => (Some(*access), value.as_ref()),
        _ => (None, arg),
    }
}

/// True when a type is the bare receiver-shorthand `Self` written by the
/// parser for a `read self` parameter (Phase 48). Inside a generic `extension`,
/// that shorthand denotes the extension's receiver pattern, not the bare
/// nominal type.
fn is_self_shorthand_type(ty: &TypeRef) -> bool {
    matches!(
        &ty.kind,
        TypeRefKind::Path { segments }
            if segments.len() == 1
                && segments[0].args.is_empty()
                && segments[0].name.as_ref() == "Self"
    )
}

/// Receiver bundle for method overload resolution: the receiver type, span,
/// and call-site access availability (Phase 24 rev 4, G08).
pub(crate) struct MethodRecv {
    ty: TyId,
    span: Span,
    access: Option<Access>,
}

/// Outcome of the read-only bound probe used to rank a generic overload
/// candidate by frozen Ã‚Â§5.4 (`exact concrete > constrained generic > allowed
/// conversion > unconstrained generic`), which also requires bounds to be
/// validated *before* ordering. Phase 24 rev 7, G08.
/// The outcome of looking up the mutable iteration protocol (Phase 24 rev 27).
pub(crate) enum MutLookup {
    /// The type provides the protocol.
    Found(MutProtocol),
    /// The type has a place-returning `next` but the pair is malformed (the reason).
    Malformed(String),
    /// The type does not carry the protocol.
    NotFound,
}

enum GenericBoundProbe {
    /// The member declares no interface bound: an unconstrained generic.
    Unconstrained,
    /// Every declared bound is satisfied by the inferred concrete argument.
    Satisfied,
    /// At least one declared bound is provably unmet by a nominal argument;
    /// Ã‚Â§5.4 filters the candidate out before ordering.
    Unmet,
    /// A bounded parameter could not be decided from the argument types
    /// (nested occurrence, non-nominal argument, or a `where`-only
    /// constraint); the candidate is never promoted or excluded.
    Undecided,
}

/// Outcome of checking a concrete type against a declared interface bound
/// (Phase 48 I1-B). A nominal type is checked against `impls`; a non-nominal
/// concrete type (primitive, tuple, function, Ã¢â‚¬Â¦) can never satisfy a nominal
/// interface bound; `Param` consults the enclosing parameter's bounds; only an
/// unresolved inference variable stays undecided.
pub(crate) enum BoundCheck {
    Satisfied,
    Unsatisfied,
    Undecided,
}

/// Lane/row/column count for a fixed vector/matrix alias; `None` otherwise.
fn alias_lanes(name: &str) -> Option<i64> {
    match name {
        "vec2" | "ivec2" | "uvec2" | "mat2" => Some(2),
        "vec3" | "ivec3" | "uvec3" | "mat3" => Some(3),
        "vec4" | "ivec4" | "uvec4" | "mat4" => Some(4),
        _ => None,
    }
}

/// Rounds `value` up to the next multiple of `align` (a power of two).
/// True when `@repr`'s arguments include the given symbol (e.g. `packed`).
/// A `where` constraint spelled as written (A48-01), used by the E4803
/// message. The receiver's *instantiated* types are already in the diagnostic's
/// receiver text, so this renders the declaration's own spelling.
/// Classifies a comparison operand of a type predicate (Phase 42 rev 26/27).
pub fn classify_predicate_operand(
    res: &Resolution,
    defs: &DefTable,
    operand: &TypeRef,
) -> PredOperandClass {
    if operand.is_index_operand() {
        return PredOperandClass::Index;
    }
    match &operand.kind {
        TypeRefKind::Const(_) => PredOperandClass::Const,
        TypeRefKind::Path { segments } => match res.def_of(operand.id) {
            Some(def) => match defs.get(def).kind {
                DefKind::GenericParam => {
                    if res.const_params.contains(&def) {
                        PredOperandClass::Const
                    } else {
                        PredOperandClass::Type
                    }
                }
                DefKind::Struct
                | DefKind::Enum
                | DefKind::Class
                | DefKind::Distinct
                | DefKind::Interface
                | DefKind::BuiltinType => PredOperandClass::Type,
                _ => PredOperandClass::Const,
            },
            None if segments.len() == 1 && segments[0].args.is_empty() => PredOperandClass::Const,
            None => PredOperandClass::Type,
        },
        _ => PredOperandClass::Type,
    }
}

/// The kind of a comparison operand in a type predicate (Phase 42 rev 26/27).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PredOperandClass {
    Type,
    Const,
    /// `E.index`, the element index of a `for type` variable.
    Index,
}

fn predicate_span(expr: &PredicateExpr) -> Span {
    match expr {
        PredicateExpr::Property { span, .. }
        | PredicateExpr::Literal { span, .. }
        | PredicateExpr::Compare { span, .. }
        | PredicateExpr::ConstCompare { span, .. }
        | PredicateExpr::Target { span, .. }
        | PredicateExpr::Satisfies { span, .. }
        | PredicateExpr::Apply { span, .. } => *span,
        PredicateExpr::Not(_, span)
        | PredicateExpr::Paren(_, span)
        | PredicateExpr::And(_, _, span)
        | PredicateExpr::Or(_, _, span) => *span,
    }
}

/// The declaration's attribute list, or `None` for an item kind that carries
/// none (`InterfaceDecl`/`ExtendBlock` have no `attributes` field, and so can
/// never be an item-set member).
fn item_attributes(item: &Item) -> Option<&[Attribute]> {
    match item {
        Item::Struct(d) => Some(&d.attributes),
        Item::Fn(d) => Some(&d.attributes),
        Item::Class(d) => Some(&d.attributes),
        Item::Enum(d) => Some(&d.attributes),
        Item::Distinct(d) => Some(&d.attributes),
        Item::Const(d) => Some(&d.attributes),
        Item::Global(d) => Some(&d.attributes),
        _ => None,
    }
}

fn predicate_text(expr: &PredicateExpr) -> String {
    match expr {
        PredicateExpr::Property { ty, name, .. } => format!("{}.{name}", type_ref_text(ty)),
        PredicateExpr::Literal { value, .. } => value.to_string(),
        PredicateExpr::Not(inner, _) => format!("!{}", predicate_text(inner)),
        PredicateExpr::Paren(inner, _) => format!("({})", predicate_text(inner)),
        PredicateExpr::And(a, b, _) => {
            format!("{} && {}", predicate_text(a), predicate_text(b))
        }
        PredicateExpr::Or(a, b, _) => {
            format!("{} || {}", predicate_text(a), predicate_text(b))
        }
        PredicateExpr::Apply { name, args, .. } => format!(
            "{name}<{}>",
            args.iter()
                .map(type_ref_text)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        PredicateExpr::Compare {
            ty,
            prop,
            op,
            value,
            ..
        } => format!("{}.{prop} {op:?} {value}", type_ref_text(ty)),
        PredicateExpr::Satisfies { ty, iface, .. } => {
            format!("{}.Implements({})", type_ref_text(ty), type_ref_text(iface))
        }
        PredicateExpr::ConstCompare {
            left, op, right, ..
        } => format!("{} {op:?} {}", type_ref_text(left), type_ref_text(right)),
        PredicateExpr::Target {
            fact, op, value, ..
        } => format!("target.{fact} {op:?} {value:?}"),
    }
}

fn type_ref_text(ty: &TypeRef) -> String {
    match &ty.kind {
        TypeRefKind::Path { segments } => segments
            .iter()
            .map(|segment| segment.name.to_string())
            .collect::<Vec<_>>()
            .join("."),
        TypeRefKind::Const(c) => c
            .name
            .as_ref()
            .map(|name| name.to_string())
            .unwrap_or_else(|| c.value.to_string()),
        TypeRefKind::Slice(elem) => format!("[{}]", type_ref_text(elem)),
        TypeRefKind::Optional(inner) => format!("{}?", type_ref_text(inner)),
        TypeRefKind::Error => "<error>".to_string(),
        _ => "<type>".to_string(),
    }
}

fn repr_has(attr: &Attribute, name: &str) -> bool {
    attr.args.iter().any(|arg| match arg {
        AttributeArg::Positional(ConstValue::Symbol(id)) => id.as_ref() == name,
        AttributeArg::Named {
            value: ConstValue::Symbol(id),
            ..
        } => id.as_ref() == name,
        _ => false,
    })
}

/// True when a `for type` body contains a `break`/`continue` that would
/// escape the unrolled block (does not descend into nested loops).
fn comptime_body_has_jump(block: &Block) -> bool {
    block.stmts.iter().any(|s| match &s.kind {
        StmtKind::Break | StmtKind::Continue => true,
        StmtKind::If { then, els, .. } | StmtKind::IfLet { then, els, .. } => {
            comptime_body_has_jump(then) || els.as_ref().is_some_and(|e| comptime_stmt_has_jump(e))
        }
        StmtKind::Match { arms, .. } => arms.iter().any(|a| comptime_body_has_jump(&a.body)),
        StmtKind::Region { body } | StmtKind::Parallel { body, .. } => comptime_body_has_jump(body),
        _ => false,
    })
}

fn comptime_stmt_has_jump(stmt: &Stmt) -> bool {
    match &stmt.kind {
        StmtKind::If { then, els, .. } | StmtKind::IfLet { then, els, .. } => {
            comptime_body_has_jump(then) || els.as_ref().is_some_and(|e| comptime_stmt_has_jump(e))
        }
        StmtKind::Break | StmtKind::Continue => true,
        _ => false,
    }
}

/// Value of a constant integer expression (a literal, possibly negated).
fn constant_int(expr: &Expr) -> Option<i64> {
    match &expr.kind {
        ExprKind::Literal(ast::Literal::Int { raw, base }) => {
            let digits = raw
                .trim_start_matches("0x")
                .trim_start_matches("0o")
                .trim_start_matches("0b");
            i64::from_str_radix(&digits.replace('_', ""), *base).ok()
        }
        ExprKind::Unary {
            op: ast::UnOp::Neg,
            operand,
        } => constant_int(operand).map(|n| -n),
        _ => None,
    }
}

/// The source spelling of a binary operator, for diagnostics.
fn binop_text(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Rem => "%",
        BinOp::Eq => "==",
        BinOp::Ne => "!=",
        BinOp::Lt => "<",
        BinOp::Le => "<=",
        BinOp::Gt => ">",
        BinOp::Ge => ">=",
        BinOp::And => "&&",
        BinOp::Or => "||",
        BinOp::Coalesce => "??",
        BinOp::BitAnd => "&",
        BinOp::BitOr => "|",
        BinOp::BitXor => "^",
        BinOp::Shl => "<<",
        BinOp::Shr => ">>",
    }
}

/// The user-defined nominal kinds that have **no** built-in comparison operator
/// (Phase 50 Ã‚Â§3.2/Ã‚Â§9.5#9); `None` for every kind the language gives a built-in
/// meaning (the primitive scalars, `string`, the vector kinds, Ã¢â‚¬Â¦).
fn user_type_kind_name(kind: &TyKind) -> Option<&'static str> {
    Some(match kind {
        TyKind::Struct(..) => "struct",
        TyKind::Class(..) => "class",
        TyKind::Interface(..) => "interface",
        TyKind::Enum(..) => "enum",
        _ => return None,
    })
}

/// The nominal definition a comparison operator dispatches on (S18): the type
/// whose `implements` block decides `Equatable`/`Comparable` conformance.
fn operator_type_def(kind: &TyKind) -> Option<DefId> {
    match kind {
        TyKind::Struct(def, _) | TyKind::Class(def, _) | TyKind::Enum(def, _) => Some(*def),
        _ => None,
    }
}

/// Type-checks a resolved crate.
pub fn check(krate: &Crate, defs: &DefTable, res: &Resolution) -> CheckResult {
    check_with(krate, defs, res, false)
}

/// Every distinct inference variable that survived checking.
///
/// Phase-03 Ã‚Â§4 lists "No `Infer` variable survives a function body" as a
/// postcondition, Ã‚Â§6 invariant 2 says no `Infer` escapes a body, and Ã‚Â§8's test
/// plan asks for a property that walks the type table. This is that walk: the
/// per-node type map, the recorded generic call substitutions and the
/// struct-instance substitutions (CR-ty-10). `finish` asserts it in debug
/// builds, so a leak fails the suite instead of being silently absorbed by
/// downstream stages that zero-initialize an `Infer`.
pub fn unbound_infers(result: &CheckResult) -> Vec<TyId> {
    collect_unbound_infers(
        &result.cx,
        result
            .types
            .values()
            .chain(result.field_types.values().flat_map(|layer| layer.values()))
            .copied(),
        &result.call_substs,
        &result.struct_instances,
    )
}

fn collect_unbound_infers(
    cx: &TyCtx,
    types: impl Iterator<Item = TyId>,
    call_substs: &HashMap<NodeId, GenericArgs>,
    struct_instances: &[StructInstance],
) -> Vec<TyId> {
    use crate::const_generic::ConstTerm;
    fn visit(cx: &TyCtx, ty: TyId, found: &mut std::collections::BTreeSet<u32>) {
        let resolved = cx.resolve(ty);
        if matches!(cx.kind(resolved), TyKind::Infer(_)) {
            found.insert(resolved.0);
        }
    }
    fn visit_args(cx: &TyCtx, args: &GenericArgs, found: &mut std::collections::BTreeSet<u32>) {
        for ty in args.types() {
            visit(cx, *ty, found);
        }
        for term in args.consts.iter() {
            if let ConstTerm::SizeOf(ty) | ConstTerm::AlignOf(ty) = term {
                visit(cx, *ty, found);
            }
        }
    }
    let mut found: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    for ty in types {
        visit(cx, ty, &mut found);
    }
    for args in call_substs.values() {
        visit_args(cx, args, &mut found);
    }
    for inst in struct_instances {
        for ty in &inst.substs {
            visit(cx, *ty, &mut found);
        }
    }
    found.into_iter().map(TyId).collect()
}

/// Type-checks a resolved crate; `deny_unknown_attrs` enables the strict
/// attribute policy (E3204 for attributes the compiler does not know).
pub fn check_with(
    krate: &Crate,
    defs: &DefTable,
    res: &Resolution,
    deny_unknown_attrs: bool,
) -> CheckResult {
    check_configured(krate, defs, res, deny_unknown_attrs, 4, None)
}

/// Phase 47 increment F.2: a declared signature's parameter access qualifiers,
/// positionally. A parameter written without a qualifier is `read` Ã¢â‚¬â€ the
/// language's default for a parameter Ã¢â‚¬â€ so a declared signature and a written
/// function type (`function(read T) -> R`, or the unqualified form) agree, while a
/// by-reference `write` parameter stays distinct.
fn declared_param_access(params: &[ast::Param]) -> Vec<Access> {
    params
        .iter()
        .map(|p| p.access.unwrap_or(Access::Read))
        .collect()
}

/// The number of type arguments a built-in generic name takes (A22-09). Names
/// that take a variadic list (`TypeSet`) or no generic form are `None`.
fn builtin_type_arity(name: &str) -> Option<usize> {
    match name {
        "Result" | "AlignedPtr" => Some(2),
        "Slice" | "Range" | "RangeInclusive" | "RangeFrom" | "RangeTo" | "RangeToInclusive"
        | "Ptr" | "NonNull" | "Pinned" | "RawColumn" => Some(1),
        "RangeFull" => Some(0),
        _ => None,
    }
}

/// Finds a prelude builtin type definition by name (Phase 48 I4: the prelude
/// `Result` receiver has no `DefKind`-bearing declaration of its own, but the
/// resolver allocates one `BuiltinType` def that the extension tables key on).
fn builtin_type_def(defs: &DefTable, name: &str) -> Option<DefId> {
    defs.iter()
        .find(|d| d.kind == DefKind::BuiltinType && d.name.as_ref() == name)
        .map(|d| d.id)
}

/// An ordinary-position `extern(C)`/`extern(native)` function-pointer type
/// (P49.3.4.9, rev 15), checked after lowering.
struct FnPtrSite {
    /// The lowered function-pointer type; its ABI selects the check.
    ty: TyId,
    /// The written span of each parameter type, and of the return type.
    param_spans: Vec<Span>,
    ret_span: Span,
}

/// Written types an `extern` declaration or global owns: its parameter, return and global
/// types, unwrapping `read`/`write`/`move`. Their function-pointer types keep the direction the
/// declaration gives them (P49.3.4.8), so they are not checked as ordinary positions.
fn extern_signature_spans(krate: &Crate) -> HashSet<Span> {
    fn owned(ty: &TypeRef, out: &mut HashSet<Span>) {
        out.insert(ty.span);
        if let TypeRefKind::Access { ty: inner, .. } = &ty.kind {
            owned(inner, out);
        }
    }
    let mut out = HashSet::new();
    for item in &krate.items {
        match item {
            Item::Fn(decl) if decl.extern_abi.is_some() => {
                for param in &decl.params {
                    owned(&param.ty, &mut out);
                }
                if let Some(ret) = &decl.ret {
                    owned(ret, &mut out);
                }
            }
            Item::Global(decl) if decl.extern_abi.is_some() => {
                if let Some(ty) = &decl.ty {
                    owned(ty, &mut out);
                }
            }
            _ => {}
        }
    }
    out
}

/// True when `attrs` carries `@trusted_access` (Phase 40 Ã‚Â§7 rev 9).
fn has_trusted_access(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| a.path.as_ref() == "trusted_access")
}

/// As [`check_with`], with the target's native SIMD width (Phase 34) expressed
/// as the number of `f32` lanes in a native register (4/8/16), and the
/// `--target-triple` value (`None` = host default) used for the Phase 49A
/// supported-target check (**E4909**, spec Ã‚Â§3.8).
/// The pointer width a target triple implies (A54-10): 32 for the 32-bit
/// architectures, 64 otherwise - including for an absent or unrecognized
/// triple, which keeps the v1 default that the runtime ABI assumes.
///
/// Only the architecture decides it; the vendor/os parts do not.
pub fn pointer_bits_of_triple(triple: Option<&str>) -> u32 {
    let Some(triple) = triple else {
        return 64;
    };
    let arch = triple
        .split('-')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let is_32 = matches!(
        arch.as_str(),
        "i386"
            | "i486"
            | "i586"
            | "i686"
            | "x86"
            | "arm"
            | "armeb"
            | "mips"
            | "mipsel"
            | "mipsisa32r6"
            | "mipsisa32r6el"
            | "powerpc"
            | "powerpcle"
            | "riscv32"
            | "thumb"
            | "thumbeb"
            | "wasm32"
            | "hexagon"
            | "sparc"
            | "sparcel"
    ) || arch.starts_with("armv")
        || arch.starts_with("thumbv");
    if is_32 {
        32
    } else {
        64
    }
}

impl<'a> Checker<'a> {
    /// Phase 55 §2.2 (I2): replaces each item-level `when` with the items of its
    /// selected arm - the first arm whose predicate holds, else the `else` arm.
    fn expand_item_whens(&mut self, krate: &mut Crate) -> Vec<Diagnostic> {
        let items = std::mem::take(&mut krate.items);
        let mut out: Vec<Item> = Vec::with_capacity(items.len());
        for item in items {
            let Item::ItemWhen(decl) = item else {
                out.push(item);
                continue;
            };
            // Type the predicate operands first: a bad operand is diagnosed by
            // the ordinary type lowering, exactly as in a `when` statement.
            for (predicate, _, _) in &decl.arms {
                self.record_predicate_types(predicate);
            }
            let mut selected: Option<Vec<Item>> = None;
            let env: HashMap<DefId, TyId> = HashMap::new();
            let const_env: HashMap<u32, crate::const_generic::ConstTerm> = HashMap::new();
            let mut undecidable = false;
            for (predicate, arm_items, _) in decl.arms {
                match self.eval_predicate(&predicate, &env, &const_env) {
                    Some(true) => {
                        selected = Some(arm_items);
                        break;
                    }
                    Some(false) => {}
                    None => {
                        // §2.2 item 3: the predicate must be decided from the
                        // declarations written outside the blocks. A predicate that
                        // names a contributed declaration (or nothing) is undecidable
                        // here, and choosing `else` would hide it.
                        self.errors.push(
                            Diagnostic::error(
                                "E4210",
                                "the predicate of an item-level `when` must be decidable from \
                                 declarations written outside item-level blocks",
                            )
                            .with_primary(
                                predicate_span(&predicate),
                                "not decidable from the written declarations",
                            )
                            .with_note(Diagnostic::note(
                                "a predicate cannot depend on a declaration an item-level \
                                 block contributes",
                            )),
                        );
                        undecidable = true;
                        break;
                    }
                }
            }
            if undecidable {
                continue;
            }
            let selected = selected
                .or(decl.else_items.map(|(items, _)| items))
                .unwrap_or_default();
            for nested in selected {
                self.check_item_block_member(&nested);
                out.push(nested);
            }
        }
        krate.items = out;
        std::mem::take(&mut self.errors)
    }

    /// Phase 55 §2.2 item 5 (**E5507**): an item-level block may not contribute
    /// another block, an `import`, a `build input`, or a `meta function`.
    fn check_item_block_member(&mut self, item: &Item) {
        if let Some(diagnostic) = item_block_member_error(item) {
            self.errors.push(diagnostic);
        }
    }
}

/// Phase 55 §2.2 item 5 (**E5507**): the restriction every item-level block
/// shares. Both forms report it, so the rule has one spelling.
fn item_block_member_error(item: &Item) -> Option<Diagnostic> {
    let inner = item.unexport();
    let what = match inner {
        Item::ItemWhen(_) | Item::ForType(_) => "a nested item-level block",
        Item::Import(_) => "an `import`",
        Item::CImport(_) => "a C import",
        Item::BuildInput(_) => "a `build input`",
        Item::Fn(decl) if decl.is_meta => "a `meta function`",
        _ => return None,
    };
    Some(
        Diagnostic::error(
            "E5507",
            format!("an item-level block may not contain {what}"),
        )
        .with_primary(inner.span(), "not allowed in an item-level block"),
    )
}

/// Phase 55 §2.2 item 2 (I2): repeats each item-level `for type` once per
/// element of its domain, with the loop's name replaced by the element type.
///
/// This is a purely syntactic rewrite of ordinary declarations, so it runs
/// before resolution and needs no type facts. Every copy takes fresh node ids
/// from `next` (the parser's next free id, threaded across modules), so each
/// copy is an independent subtree: a node id identifies exactly one node.
///
/// The parser accepts only a bracketed element list at item position. A
/// type-derived domain is read as the executable statement it is today and
/// keeps **E4314**; that is the L9 deferral of the phase, recorded here once.
pub fn expand_item_for_types(krate: &mut Crate, next: &mut u32) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    let items = std::mem::take(&mut krate.items);
    let mut out: Vec<Item> = Vec::with_capacity(items.len());
    for item in items {
        let Item::ForType(decl) = item else {
            out.push(item);
            continue;
        };
        // E5507 is a property of the block, not of a copy: report each offending
        // body item once instead of once per element.
        for nested in &decl.body {
            if let Some(diagnostic) = item_block_member_error(nested) {
                errors.push(diagnostic);
            }
        }
        if decl.domain != ForDomain::List {
            // Phase 55 L9: a type-derived domain needs the checked type, so
            // it is expanded after the probe resolution
            // (`expand_item_type_domains`), not here.
            out.push(Item::ForType(decl));
            continue;
        }
        let binding = decl.binding.clone();
        for element in &decl.types {
            let mut body = decl.body.clone();
            expand_body(&mut body, binding.clone(), element, next);
            out.extend(body);
        }
    }
    krate.items = out;
    errors
}

/// Phase 55 §2.2 item 2 / L9: a checked type projected back to the source
/// spelling an item-level `for type` substitutes for the loop name.
///
/// Only a type the declaring module could have written is projected: a
/// primitive, `string`, `()`, a nominal type with its arguments, a tuple, a
/// slice, an optional, or one of the pointer wrappers. `None` means the type has
/// no faithful source form (a type parameter, an inference variable, a function
/// or closure type, a symbolic array length, ...); the caller reports it instead
/// of inventing a spelling. The generated nodes carry a placeholder id and the
/// domain's span - `ast::expand_body` renumbers every copied node.
pub fn item_type_ref(cx: &TyCtx, defs: &DefTable, ty: TyId, span: Span) -> Option<TypeRef> {
    fn path(span: Span, name: &str, args: Vec<TypeRef>) -> TypeRef {
        TypeRef {
            id: NodeId(0),
            span,
            kind: TypeRefKind::Path {
                segments: vec![TypeSegment {
                    name: symbol::sym(name),
                    args,
                    span,
                    args_span: None,
                }],
            },
        }
    }
    let ty = cx.resolve(ty);
    let kind = cx.kind(ty).clone();
    if let Some(name) = builtin_type_name(&kind) {
        return Some(path(span, name, Vec::new()));
    }
    Some(match kind {
        TyKind::Str => path(span, "string", Vec::new()),
        TyKind::Unit => TypeRef {
            id: NodeId(0),
            span,
            kind: TypeRefKind::Tuple(Vec::new()),
        },
        TyKind::Struct(def, args)
        | TyKind::Class(def, args)
        | TyKind::Enum(def, args)
        | TyKind::Interface(def, args) => {
            // A const-generic argument has no faithful `TypeRef` here.
            if !args.consts.is_empty() {
                return None;
            }
            let mut projected = Vec::with_capacity(args.types.len());
            for arg in &args.types {
                projected.push(item_type_ref(cx, defs, *arg, span)?);
            }
            path(span, defs.get(def).name.as_ref(), projected)
        }
        TyKind::Distinct(def) => path(span, defs.get(def).name.as_ref(), Vec::new()),
        TyKind::Tuple(elems) => {
            let mut projected = Vec::with_capacity(elems.len());
            for elem in &elems {
                projected.push(item_type_ref(cx, defs, *elem, span)?);
            }
            TypeRef {
                id: NodeId(0),
                span,
                kind: TypeRefKind::Tuple(projected),
            }
        }
        TyKind::OwnedSlice(elem) => TypeRef {
            id: NodeId(0),
            span,
            kind: TypeRefKind::Slice(Box::new(item_type_ref(cx, defs, elem, span)?)),
        },
        TyKind::Optional(inner) => TypeRef {
            id: NodeId(0),
            span,
            kind: TypeRefKind::Optional(Box::new(item_type_ref(cx, defs, inner, span)?)),
        },
        TyKind::Slice(inner) => path(span, "Slice", vec![item_type_ref(cx, defs, inner, span)?]),
        TyKind::Ptr(inner) => path(span, "Ptr", vec![item_type_ref(cx, defs, inner, span)?]),
        TyKind::NonNull(inner) => {
            path(span, "NonNull", vec![item_type_ref(cx, defs, inner, span)?])
        }
        TyKind::Pinned(inner) => path(span, "Pinned", vec![item_type_ref(cx, defs, inner, span)?]),
        TyKind::RawColumn(inner) => path(
            span,
            "RawColumn",
            vec![item_type_ref(cx, defs, inner, span)?],
        ),
        _ => return None,
    })
}

/// Phase 55 §2.2 item 2 / L9: expands an item-level `for type` over a
/// type-derived domain (`.Fields`, `.Interfaces`, `.GenericArguments`,
/// `.Elements`).
///
/// Runs after the probe resolution, like [`expand_item_blocks`], because the
/// domain is a type. Each element is projected back to a source spelling
/// ([`item_type_ref`]) and the body is repeated once per element with the loop
/// name replaced, exactly as the bracketed list does. An element that has no
/// source spelling is **E4314**: the repetition cannot be written, so it is not
/// attempted.
pub fn expand_item_type_domains(
    krate: &mut Crate,
    defs: &DefTable,
    res: &Resolution,
    deny_unknown_attrs: bool,
    native_lanes_f32: i64,
    target_triple: Option<&str>,
    next: &mut u32,
) -> Vec<Diagnostic> {
    if !krate
        .items
        .iter()
        .any(|item| matches!(item, Item::ForType(decl) if decl.domain != ForDomain::List))
    {
        return Vec::new();
    }
    let mut checker = expansion_checker(
        defs,
        res,
        deny_unknown_attrs,
        native_lanes_f32,
        target_triple,
        krate,
    );
    let mut errors = Vec::new();
    let items = std::mem::take(&mut krate.items);
    let mut out: Vec<Item> = Vec::with_capacity(items.len());
    for item in items {
        let Item::ForType(decl) = item else {
            out.push(item);
            continue;
        };
        if decl.domain == ForDomain::List {
            out.push(Item::ForType(decl));
            continue;
        }
        for nested in &decl.body {
            if let Some(diagnostic) = item_block_member_error(nested) {
                errors.push(diagnostic);
            }
        }
        let Some(domain_ref) = decl.types.first() else {
            continue;
        };
        let lowered = checker.lower_type(domain_ref);
        let base = checker.cx.resolve(lowered);
        if matches!(
            checker.cx.kind(base),
            TyKind::Error | TyKind::Unknown | TyKind::Infer(_)
        ) {
            errors.push(
                Diagnostic::error("E3501", "the domain of this `for type` is not a type")
                    .with_primary(domain_ref.span, "not a type"),
            );
            continue;
        }
        let elements: Vec<TyId> = match decl.domain {
            ForDomain::Fields => type_fields_of(
                &checker.cx,
                &checker.tables,
                &checker.struct_instances,
                base,
            )
            .into_iter()
            .map(|(_, ty)| ty)
            .collect(),
            ForDomain::Interfaces => type_interfaces_of(&checker.cx, &checker.tables, base),
            ForDomain::GenericArguments => type_generic_args_of(&checker.cx, base),
            ForDomain::Elements => match checker.cx.kind(base).clone() {
                TyKind::Tuple(elems) => elems,
                _ => Vec::new(),
            },
            ForDomain::List | ForDomain::Pack => Vec::new(),
        };
        if elements.len() > 256 {
            errors.push(
                Diagnostic::error(
                    "E3505",
                    format!(
                        "`for type` iterates over {} types (limit 256)",
                        elements.len()
                    ),
                )
                .with_primary(decl.span, "too many types"),
            );
            continue;
        }
        let mut projected = Vec::with_capacity(elements.len());
        let mut failed = false;
        for element in &elements {
            match item_type_ref(&checker.cx, defs, *element, decl.span) {
                Some(element) => projected.push(element),
                None => {
                    errors.push(
                        Diagnostic::error(
                            "E3501",
                            "the element type of this `for type` domain has no source spelling",
                        )
                        .with_primary(decl.span, "cannot substitute this element")
                        .with_note(Diagnostic::note(
                            "an item-level `for type` repeats the body with the element written in place of the loop name, so every element must be nameable here",
                        )),
                    );
                    failed = true;
                    break;
                }
            }
        }
        if failed {
            continue;
        }
        let binding = decl.binding.clone();
        for element in &projected {
            let mut body = decl.body.clone();
            expand_body(&mut body, binding.clone(), element, next);
            out.extend(body);
        }
    }
    krate.items = out;
    errors
}

/// The prelude a post-resolution item expansion needs: the type tables,
/// conformance and layouts, without body checks. `expand_item_blocks` and
/// `expand_item_type_domains` share it.
fn expansion_checker<'a>(
    defs: &'a DefTable,
    res: &'a Resolution,
    deny_unknown_attrs: bool,
    native_lanes_f32: i64,
    target_triple: Option<&'a str>,
    krate: &Crate,
) -> Checker<'a> {
    let mut checker = Checker::new(
        defs,
        res,
        deny_unknown_attrs,
        native_lanes_f32,
        target_triple,
    );
    checker.extern_sig_spans = extern_signature_spans(krate);
    checker.build_tables(krate);
    checker.check_recursive_types(krate);
    checker.collect_alignments(krate);
    checker.check_inheritance();
    checker.check_class_dispatch(krate);
    checker.assign_vtable_slots(krate);
    checker.compute_class_layouts(krate);
    checker.register_class_base_instances();
    checker.assign_interface_slots(krate);
    checker.check_conformance();
    // The final check runs this prelude again and reports it.
    checker.errors.clear();
    checker
}

/// Phase 55 §2.2 (I2): expands every item-level `when` in `krate` into the
/// declarations of its selected arm.
///
/// Runs after the first resolution (names are known) and before the final one
/// (the contributed declarations must be ordinary items). The type facts come
/// from the same prelude `check_configured` runs, minus the body checks; those
/// prelude diagnostics are dropped because the final check reports them again,
/// and only the expansion's own (a bad predicate operand, **E5507**) survive.
pub fn expand_item_blocks(
    krate: &mut Crate,
    defs: &DefTable,
    res: &Resolution,
    deny_unknown_attrs: bool,
    native_lanes_f32: i64,
    target_triple: Option<&str>,
) -> Vec<Diagnostic> {
    if !krate
        .items
        .iter()
        .any(|item| matches!(item, Item::ItemWhen(_)))
    {
        return Vec::new();
    }
    let mut checker = expansion_checker(
        defs,
        res,
        deny_unknown_attrs,
        native_lanes_f32,
        target_triple,
        krate,
    );
    checker.expand_item_whens(krate)
}

/// Runs the declaration phases (tables, layouts, conformance, deprecations)
/// without checking any function body. Both the full check and the per-module
/// reuse (Phase 56 rev 70) start here.
fn init_checker<'a>(
    krate: &Crate,
    defs: &'a DefTable,
    res: &'a Resolution,
    deny_unknown_attrs: bool,
    native_lanes_f32: i64,
    target_triple: Option<&str>,
) -> Checker<'a> {
    let mut checker = Checker::new(
        defs,
        res,
        deny_unknown_attrs,
        native_lanes_f32,
        target_triple,
    );
    checker.extern_sig_spans = extern_signature_spans(krate);
    checker.build_tables(krate);
    checker.check_recursive_types(krate);
    checker.collect_alignments(krate);
    checker.check_inheritance();
    checker.check_class_dispatch(krate);
    checker.assign_vtable_slots(krate);
    checker.compute_class_layouts(krate);
    checker.register_class_base_instances();
    checker.assign_interface_slots(krate);
    checker.check_conformance();
    checker.collect_deprecations(krate);
    checker
}

pub fn check_configured(
    krate: &Crate,
    defs: &DefTable,
    res: &Resolution,
    deny_unknown_attrs: bool,
    native_lanes_f32: i64,
    target_triple: Option<&str>,
) -> CheckResult {
    let mut checker = init_checker(
        krate,
        defs,
        res,
        deny_unknown_attrs,
        native_lanes_f32,
        target_triple,
    );
    checker.check_items(&krate.items);
    checker.validate_ffi(krate);
    checker.finish();
    checker.into_result()
}

impl Checker<'_> {
    /// Materializes the public check result (the field list lives in one place,
    /// so the incremental path cannot drift from the full one).
    fn into_result(self) -> CheckResult {
        let (types, field_types) = self.types.into_parts();
        CheckResult {
            cx: self.cx,
            tables: self.tables,
            types,
            field_types,
            errors: self.errors,
            call_substs: self.call_substs,
            instances: self.instances,
            struct_instances: self.struct_instances,
            method_calls: self.method_calls,
            method_use_defs: self.method_use_defs,
            field_accesses: self.field_accesses,
            operator_equals: self.operator_equals,
            operator_compares: self.operator_compares,
            spawn_kinds: self.spawn_kinds,
            parallel_requests: self.parallel_requests,
            cancel_checks: self.cancel_checks,
            slice_len_nodes: self.slice_len_nodes,
            str_len_nodes: self.str_len_nodes,
            array_len_nodes: self.array_len_nodes,
            slice_tail_nodes: self.slice_tail_nodes,
            array_to_slice: self.array_to_slice,
            slice_range_nodes: self.slice_range_nodes,
            range_fields: self.range_fields,
            value_receiver_fields: self.value_receiver_fields,
            method_use_spans: self.method_use_spans,
            call_targets: self.call_targets,
            overload_calls: self.overload_calls,
            overload_call_spans: self.overload_call_spans,
            bound_calls: self.bound_calls,
            static_bound_calls: self.static_bound_calls,
            numeric_coercions: self.numeric_coercions,
            static_ifs: self.static_ifs,
            target_facts: self.target_facts,
            unknown_boxes: self.unknown_boxes,
            string_conversions: self.string_conversions,
            default_calls: self.default_calls,
            virtual_calls: self.virtual_calls,
            interface_calls: self.interface_calls,
            place_calls: self.place_calls,
            interface_arg_access: self.interface_arg_access,
            for_protocols: self.for_protocols,
            for_mut_protocols: self.for_mut_protocols,
            for_index_protocols: self.for_index_protocols,
            is_static: self.is_static,
            is_variant: self.is_variant,
            matrix_cols: self.matrix_cols,
            local_align: self.local_align,
            qualified_extension_calls: self.qualified_extension_calls,
            ufcs_calls: self.ufcs_calls,
        }
    }
}

/// Compile-time evaluation step/recursion bounds (Phase 42, Layer B).
const META_STEP_LIMIT: usize = 100_000;

const META_DEPTH_LIMIT: usize = 64;

/// Control flow while executing a `meta function` body.
pub(crate) enum MetaFlow {
    Normal,
    Break,
    Continue,
    Error,
    Return((TyId, ConstVal)),
}

/// Applies a compound-assignment operator to two constant values.
fn apply_meta_binop(op: BinOp, a: ConstVal, b: ConstVal, unsigned: bool) -> Option<ConstVal> {
    match (a, b) {
        (ConstVal::Int(a), ConstVal::Int(b)) => {
            let value = if unsigned {
                let (a, b) = (a as u64, b as u64);
                (match op {
                    BinOp::Add => a.checked_add(b)?,
                    BinOp::Sub => a.checked_sub(b)?,
                    BinOp::Mul => a.checked_mul(b)?,
                    BinOp::Div => a.checked_div(b)?,
                    BinOp::Rem => a.checked_rem(b)?,
                    BinOp::BitAnd => a & b,
                    BinOp::BitOr => a | b,
                    BinOp::BitXor => a ^ b,
                    BinOp::Shl => a.checked_shl(b as u32)?,
                    BinOp::Shr => a.checked_shr(b as u32)?,
                    _ => return None,
                }) as i64
            } else {
                match op {
                    BinOp::Add => a.checked_add(b)?,
                    BinOp::Sub => a.checked_sub(b)?,
                    BinOp::Mul => a.checked_mul(b)?,
                    BinOp::Div => a.checked_div(b)?,
                    BinOp::Rem => a.checked_rem(b)?,
                    BinOp::BitAnd => a & b,
                    BinOp::BitOr => a | b,
                    BinOp::BitXor => a ^ b,
                    BinOp::Shl => a.checked_shl(b as u32)?,
                    BinOp::Shr => a.checked_shr(b as u32)?,
                    _ => return None,
                }
            };
            Some(ConstVal::Int(value))
        }
        (ConstVal::Float(a), ConstVal::Float(b)) => Some(match op {
            BinOp::Add => ConstVal::Float(a + b),
            BinOp::Sub => ConstVal::Float(a - b),
            BinOp::Mul => ConstVal::Float(a * b),
            BinOp::Div => ConstVal::Float(a / b),
            _ => return None,
        }),
        _ => None,
    }
}

/// Phase 47 Ã‚Â§4.1: a structured execution scope a surface `spawn` resolves to. One
/// keyword at the surface, two constructs: a `concurrent` gives an `AsyncSpawn`
/// (suspensible child task) and a `parallel` region gives a `ParallelSpawn` (CPU DAG
/// work item).
#[derive(Clone, Copy, PartialEq, Eq)]
enum StructuredScope {
    Concurrent,
    Parallel,
}

/// One generic instantiation awaiting its bound check (A50-owning-storage-11): the declaration and,
/// per parameter, the parameter, the argument type and the argument's source span.
type PendingTypeBounds = (DefId, Vec<(DefId, TyId, Span)>);

/// One iteration of a `for field` loop (phase 55 §2.1 item 7): what the handle
/// names while the iteration's body is checked and lowered.
#[derive(Clone, Debug)]
pub struct FieldContext {
    /// The handle's binding, so a projection finds the loop that binds it.
    pub handle: DefId,
    /// The loop's domain, which a projection's base must have (E5503).
    pub domain: TyId,
    /// The field of this iteration (phase 55 rev 9: a loop over a type parameter
    /// is checked per instantiation, so the field is always known here).
    pub field: FieldInfo,
}

/// Phase 55 §2.3 item 4-6: one iteration of a `for item` loop - the handle and
/// the member being checked.
#[derive(Clone, Debug)]
pub struct ItemContext {
    /// The handle's binding, so a member access finds the loop that binds it.
    pub handle: DefId,
    /// The member of this iteration (its definition, declared name and kind).
    pub member: ItemMember,
}

/// Phase 55 rev 9 (P55-11): a `for field` loop over a **type parameter**.
/// Its body is not checked with the item pass - the field is unknown there - but
/// once per instantiation in `finish`, and HIR lowers it once per instantiation.
#[derive(Clone, Debug)]
pub struct DeferredFieldLoop {
    /// The function the loop belongs to.
    pub fn_def: DefId,
    /// The loop statement (owned: `finish` re-checks it after the item pass).
    pub stmt: Stmt,
    /// The handle's binding.
    pub handle: DefId,
    /// The loop's domain (the parameter, or a type containing it).
    pub domain: TyId,
    /// The field path of the enclosing loop iterations, if the loop is nested
    /// inside another expansion.
    pub enclosing_path: FieldPath,
    /// The narrowing scopes at the loop site.
    pub refinements: Vec<HashMap<DefId, TyId>>,
    /// The enclosing `let reduce` accumulators.
    pub reducers: HashMap<DefId, ReduceCombine>,
    /// The enclosing `parallel` slot-local scopes.
    pub parallel_scopes: Vec<Vec<DefId>>,
    /// Whether the loop site is a `parallel` region's own statement list.
    pub join_ok: bool,
    /// The `trusted` nesting at the loop site.
    pub trusted_depth: usize,
}

/// Whether a `where` clause requires `name.Copyable` on the branch that must
/// hold. An `or` requires both sides and a `not` requires neither; any other
/// predicate does not establish it. Used by the `[value; N]` repetition, whose
/// body is checked once, before substitution (A54-17).
fn predicate_requires_copyable(expr: &PredicateExpr, name: &str) -> bool {
    match expr {
        PredicateExpr::Property { ty, name: prop, .. } => {
            prop.as_ref() == "Copyable" && type_path_names(ty, name)
        }
        PredicateExpr::And(a, b, _) => {
            predicate_requires_copyable(a, name) || predicate_requires_copyable(b, name)
        }
        PredicateExpr::Or(a, b, _) => {
            predicate_requires_copyable(a, name) && predicate_requires_copyable(b, name)
        }
        PredicateExpr::Paren(inner, _) => predicate_requires_copyable(inner, name),
        _ => false,
    }
}

/// Whether `ty` is a single, unqualified path spelling `name` with no arguments.
fn type_path_names(ty: &TypeRef, name: &str) -> bool {
    matches!(
        &ty.kind,
        TypeRefKind::Path { segments }
            if segments.len() == 1
                && segments[0].name.as_ref() == name
                && segments[0].args.is_empty()
    )
}

/// The compiler-known attribute names, for the near-miss warning of S24
/// (Phase 32 rev 8). Keep in sync with the `match` in `validate_attrs`: a name
/// added there and omitted here costs a missed suggestion, never a false one.
const KNOWN_ATTRIBUTE_NAMES: &[&str] = &[
    "abi",
    "address_sensitive",
    "align",
    "constant_time",
    "deprecated",
    "extraction_target",
    "effect_ceiling",
    "fast_math",
    "experimental_opt",
    "group_attr",
    "fixed_address",
    "fixed_after_pin",
    "global_allocator",
    "must_handle",
    "non_movable",
    "opaque",
    "reflect",
    "repr",
    "symbol",
    "test",
    "thread_bound",
    "thread_follows",
    "thread_safe",
    "trusted_access",
    "type_guid",
];

/// The compiler-known attribute one edit away from `name`, if exactly one is.
/// The known names are pairwise more than one edit apart, so a hit is
/// unambiguous (S24, Phase 32 rev 8).
/// The compiler-known attribute one edit away from `name` (S24, Phase 32
/// rev 8). The editor's quick fix reuses the warning's suggestion.
pub fn attribute_near_miss(name: &str) -> Option<&'static str> {
    let mut hits = KNOWN_ATTRIBUTE_NAMES
        .iter()
        .copied()
        .filter(|known| one_edit_apart(name, known));
    let first = hits.next()?;
    hits.next().is_none().then_some(first)
}

/// Whether `a` and `b` differ by exactly one insertion, deletion or
/// substitution of a character.
fn one_edit_apart(a: &str, b: &str) -> bool {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    match a.len().abs_diff(b.len()) {
        0 => a.iter().zip(&b).filter(|(x, y)| x != y).count() == 1,
        1 => {
            let (short, long) = if a.len() < b.len() {
                (&a, &b)
            } else {
                (&b, &a)
            };
            let mut i = 0;
            while i < short.len() && short[i] == long[i] {
                i += 1;
            }
            short[i..] == long[i + 1..]
        }
        _ => false,
    }
}

pub struct Checker<'a> {
    cx: TyCtx,
    tables: TypeTables,
    types: TypeMap,
    errors: Vec<Diagnostic>,
    defs: &'a DefTable,
    res: &'a Resolution,
    /// The prelude `Result` builtin type def (Phase 48 I4), so a `Result<T,E>`
    /// receiver can dispatch active extension methods (`map_error`) through the
    /// same receiver-first machinery as a struct/class receiver.
    result_def: Option<DefId>,
    local_types: HashMap<DefId, TyId>,
    refinements: Vec<HashMap<DefId, TyId>>,
    /// Phase 55 §2.1 item 7: the `for field` iterations being checked,
    /// innermost last. A handle member and a projection read their iteration.
    fields: Vec<FieldContext>,
    /// Phase 55 §2.3 item 4: the `for item` iterations being checked, innermost
    /// last. A handle member and a handle call read their member.
    items: Vec<ItemContext>,
    /// Phase 55 §2.1 item 7: the path of the iteration being checked (outer
    /// loop first), which keys the retained type layer.
    field_path: FieldPath,
    /// Phase 55 rev 9 (P55-11): the loops over a type parameter, checked per
    /// instantiation in `finish`.
    deferred_field_loops: Vec<DeferredFieldLoop>,
    /// Phase 47 increment E: the `let reduce` accumulators in scope, by binding.
    reducers: HashMap<DefId, ReduceCombine>,
    /// Phase 47 Ã‚Â§19 (increment F.2, **E4715**): the protected reference that the
    /// `Shared<T, Policy>.read`/`.write` closure currently being checked is
    /// granted. It is live only inside that closure, so `address_of` on a place
    /// rooted at it can be rejected Ã¢â‚¬â€ an address is the one way the reference
    /// survives the unlock in this language, and it survives as a bare `usize`
    /// with nothing in the syntax marking it.
    critical_guard: Option<DefId>,
    /// Phase 47 Ã‚Â§23 (increment E, **E4707**): the `let local` slot bindings of each
    /// parallel region currently being checked, innermost last. A slot-local's
    /// lifetime ends at the region's join, so a place rooted at one may not have its
    /// address taken *inside* a region Ã¢â‚¬â€ that address would outlive the join. (The
    /// binding is block-scoped to its region, so the frame is the whole exposure; a
    /// region accumulator is the other half and is read from `reducers`.)
    parallel_scopes: Vec<Vec<DefId>>,
    /// Phase 47 Ã‚Â§24 (increment G, **E4708**): true while the block being checked is
    /// a `parallel` region's own statement list, which is the only place `join;` is
    /// the region's phase boundary.
    join_ok: bool,
    /// Phase 47 Ã‚Â§4.1 (increment G, **E4704**/**E4705**): the structured execution
    /// scopes currently enclosing the statement being checked, innermost last. A
    /// surface `spawn` resolves through this stack, a `concurrent` is E4705 when a
    /// `parallel` frame is anywhere below it, and an empty stack makes a `spawn`
    /// E4704 (there is no unscoped spawn).
    structured_scopes: Vec<StructuredScope>,
    /// Phase 47 Ã‚Â§4.1: the kind each surface `spawn` resolved to, by statement node.
    /// The two constructs are distinct from HIR onward, so the lowering reads it.
    spawn_kinds: HashMap<NodeId, ast::SpawnKind>,
    /// Phase 47 Ã‚Â§5: the executor request each `parallel` region resolved to, by
    /// statement node (its option list validated, E4713 for what cannot be a static
    /// capacity). The lowering carries it into the region marker.
    parallel_requests: HashMap<NodeId, ast::RegionRequest>,
    /// Phase 47 Ã‚Â§35.2: the calls that are the recognized cancellation checkpoint, by
    /// call node. The lowering turns each into the cancellation marker instead of a
    /// call, so the effect summary sees the observation rather than a callee.
    cancel_checks: HashSet<NodeId>,
    ret_stack: Vec<TyId>,
    /// Phase 03 Ã‚Â§5.4 (**E0312**): how many loops enclose the statement being
    /// checked. `break`/`continue` are valid only inside one. A callable body
    /// starts at 0 Ã¢â‚¬â€ a closure cannot jump out of the loop that encloses it.
    loop_depth: u32,
    /// Phase 47 increment H0 (**E4719**): `Some(depth)` while checking the body of a `parallel for`,
    /// where `depth` is `loop_depth` at the statement. The body is outlined, so a `return` or a
    /// `break` of the parallel loop itself has no meaning there. A callable body resets it.
    parallel_for_base: Option<u32>,
    /// Phase 42 Ã‚Â§4 post2 (**E4213**): >0 while a Layer B evaluation (a `const`
    /// initializer or a `meta function` body) is in progress. Reading a mutable
    /// global (`let`) is not an explicit input there, so it is refused; a global's
    /// own initializer (Phase 45 storage) is not a Layer B evaluation.
    layer_b_depth: u32,
    current_callable: Option<DefId>,
    /// While checking an extension method whose receiver pattern is an interface
    /// (extension T over Iterator of T), that pattern's interface arguments. A call
    /// through the receiver reads the contract's signature through them, so the
    /// monomorphized body carries the instance's types (Phase 50 Ã‚Â§3.4).
    current_iface_receiver: Option<(DefId, Vec<TyId>)>,
    call_substs: HashMap<NodeId, GenericArgs>,
    instances: Vec<(DefId, GenericArgs)>,
    struct_instances: Vec<StructInstance>,
    /// Constructor instances whose type pack was still a variable when they were
    /// first recorded; `finish` records them again once the pack is decided.
    pack_instance_sites: Vec<(DefId, TyId)>,
    method_calls: HashMap<NodeId, DefId>,
    /// The contract/default method named by a dynamic interface or bound call
    /// (LSP: the call is a use of that declaration). `method_calls` does not
    /// hold these because their lowering is dispatched, not called directly.
    method_use_defs: HashMap<NodeId, DefId>,
    /// Field accesses resolved while checking, for the use index (LSP F0a).
    field_accesses: Vec<resolve::UseSite>,
    /// Phase 32 rev 12: the declarations marked `@deprecated`, with the optional
    /// message, so a use can be warned (W3202) and the LSP can tag it.
    deprecated: HashMap<DefId, Option<String>>,
    operator_equals: HashMap<NodeId, DefId>,
    operator_compares: HashMap<NodeId, OperatorCompare>,
    method_use_spans: HashMap<NodeId, Span>,
    call_targets: HashMap<NodeId, DefId>,
    overload_calls: HashMap<NodeId, DefId>,
    overload_call_spans: HashMap<NodeId, Span>,
    bound_calls: HashMap<NodeId, (DefId, DefId, Symbol)>,
    static_bound_calls: HashSet<NodeId>,
    numeric_coercions: HashMap<NodeId, TyId>,
    /// Phase 03 §5.12: the folded value of a static `if` condition, keyed by the condition node.
    static_ifs: HashMap<NodeId, bool>,
    /// Phase 33 §13: the facts of the configured target, read as `target.<fact>`.
    target_facts: target_facts::TargetFacts,
    /// Phase 52 (`unknown`): node -> payload type, for `T -> unknown` boxing.
    unknown_boxes: HashMap<NodeId, TyId>,
    /// Phase 03 section 5.11 item 6: node -> (conversion function, `String` type).
    string_conversions: HashMap<NodeId, (DefId, TyId)>,
    /// Phase 52: nodes that must not be boxed although their expected type is
    /// `unknown` (the argument of the `print`/`println` builtin, whose
    /// parameter type is the compiler's `unknown` formatting channel).
    no_unknown_box: HashSet<NodeId>,
    default_calls: HashMap<NodeId, (DefId, TyId, Vec<TyId>)>,
    virtual_calls: HashMap<NodeId, u32>,
    interface_calls: HashMap<NodeId, u32>,
    /// See `TypeTables::place_calls`.
    place_calls: HashSet<NodeId>,
    /// Phase 47 F.2: the **contract's declared parameter accesses** of an
    /// interface-value call, keyed by the call node and aligned with the
    /// arguments *after* the receiver. A write argument is passed as a
    /// place, exactly as the static path lowers the same call once the
    /// implementation is concrete; without it a by-reference parameter
    /// receives a value and the callee reads garbage (invalid on LLVM,
    /// masked by the MSVC ABI's by-reference aggregate passing on C).
    interface_arg_access: HashMap<NodeId, Vec<Option<Access>>>,
    /// Interfaces already reported as not object-safe (avoid duplicate errors).
    unsafe_interfaces: HashSet<DefId>,
    /// Nodes that are a `Slice<T>.len()` view-length access (Phase 50 Ã‚Â§6.3.3);
    /// the lowering turns them into a tuple-field extraction of the view's
    /// length half.
    slice_len_nodes: HashSet<NodeId>,
    /// Phase 03 Ã‚Â§5.11: `string.len()` / `string.is_empty()` nodes.
    str_len_nodes: HashSet<NodeId>,
    /// Phase 54 Ã‚Â§2.8 item 4: nodes that are an `Array<T, N>.len()` access; the
    /// lowering materializes the compile-time constant `N` (a fixed array has no
    /// runtime length field).
    array_len_nodes: HashSet<NodeId>,
    /// Nodes that are a slice tail sub-view (Phase 50 `6.3.2); the lowering
    /// builds a length-bounded view from the base.
    slice_tail_nodes: HashSet<NodeId>,
    array_to_slice: HashMap<NodeId, TyId>,
    /// Argument types computed ahead of the parameter check (const-parameter inference).
    precomputed_arg_types: HashMap<NodeId, TyId>,
    /// Phase 50 Ã‚Â§3.3: nodes that are a **range bound** sub-view
    /// (`values[a..b]`); the lowering builds the bounds-checked view.
    slice_range_nodes: HashSet<NodeId>,
    /// Phase 50 Ã‚Â§3.3: range endpoint member nodes (`r.start`/`r.end`): the
    /// `{ start, end }` aggregate field index to read and its type.
    range_fields: HashMap<NodeId, (u32, TyId)>,
    /// Phase 50 P50-I3-R1: the resolved field path of a *projected* value
    /// receiver with explicit type arguments (`self.ptr.cast<U>()`), keyed by the
    /// call node. The parser reads the dotted path as a type receiver, so the
    /// lowering rebuilds the place from this chain.
    value_receiver_fields: HashMap<NodeId, Vec<(DefId, TyId)>>,
    for_protocols: HashMap<NodeId, ForProtocol>,
    for_mut_protocols: HashMap<NodeId, MutProtocol>,
    for_index_protocols: HashMap<NodeId, (DefId, Vec<TyId>)>,
    is_static: HashMap<NodeId, bool>,
    is_variant: HashMap<NodeId, DefId>,
    matrix_cols: HashMap<TyId, TyId>,
    local_align: HashMap<DefId, u32>,
    /// Phase 48 I2: `Name.method(receiver, Ã¢â‚¬Â¦)` call nodes (see
    /// [`CheckResult::qualified_extension_calls`]).
    qualified_extension_calls: HashSet<NodeId>,
    /// Phase 24 rev 23: UFCS tier-3 calls (see `CheckResult::ufcs_calls`).
    ufcs_calls: HashSet<NodeId>,
    /// S16: the argument node a tier-3 rewrite took from the receiver
    /// (`s.bump(5)` becomes `bump(s, 5)`). A receiver is never marked, so the
    /// W1101 lint does not apply to it; the flag is one-shot, set just before the
    /// rewrite is checked.
    ufcs_receiver_arg: Option<NodeId>,
    /// Array literals whose elements failed to unify (heterogeneous).
    /// Each entry records the literal node, the first element type, the
    /// mismatching element type, and the mismatching element span. A
    /// contextual interface-element slice target claims the literal by
    /// retargeting its type (Phase 27 rev 3, G08); anything still
    /// unclaimed at `finish` is E0301.
    hetero_arrays: Vec<(NodeId, TyId, TyId, Span)>,
    /// Array-literal nodes retargeted to an interface-element slice that
    /// hold at least one struct-typed element (Phase 27 rev 3 fix). Struct
    /// element `data` is the address of a frame temporary, so such a slice
    /// must not escape the frame through a return.
    struct_data_literals: HashSet<NodeId>,
    /// Locals that may hold a struct-`data` interface slice: assigned from a
    /// tracked literal or from another tracked binding. Returning one is
    /// E0301. Any other assignment clears the binding.
    struct_data_locals: HashSet<DefId>,
    /// Locals initialized from a provable zero address; assignments clear the proof.
    zero_value_locals: HashSet<DefId>,
    /// Bindings declared `read` (a parameter, `let read`, a `for` variable): not a
    /// mutable place, so assigning to one is E0305 (phase 03 Ã‚Â§5.5b, rev 27, A09-11).
    read_bindings: HashSet<DefId>,
    /// The local bindings written `read` in the source (`let read`, `for read`): the
    /// ones that cannot be lent as a `write` argument (D7). A parameter (default or
    /// explicit `read`) and a pattern binding are in `read_bindings` only: the library
    /// itself lends `read` parameters as `write` arguments (`alloc.io.write_at_buf`),
    /// so tightening parameters is a separate, API-visible change.
    explicit_read_bindings: HashSet<DefId>,
    /// Alias use sites being lowered (stops the alias lookup from recursing on itself).
    alias_lowering: HashSet<NodeId>,
    /// Plain owner `let` locals with no `managed`/`static` storage and no class type: their
    /// storage is the frame, so it ends with the function (E4012).
    stack_locals: HashSet<DefId>,
    /// Locals initialised from the address of a `stack_locals` entry.
    stack_address_locals: HashSet<DefId>,
    /// True while checking an `if let` / `while let` / `match` pattern, whose bindings
    /// are `read` views of the scrutinee (rev 27).
    pattern_binds_read: bool,
    /// Locals bound (`let` / `let write`) to a `-> write T` call result (E4110).
    write_return_locals: HashSet<DefId>,
    /// Locals bound to a **view** call result (`-> read T`, or a `-> write T`
    /// one): the value owns nothing, so copying it into an owning destination is
    /// E2510 (Phase 41 rev 8, P41.3.6).
    view_return_locals: HashSet<DefId>,
    /// Read-only borrowed components of an otherwise independently owned aggregate.
    read_alias_components: HashMap<DefId, Vec<Vec<Symbol>>>,
    /// Strict attribute policy: reject attributes the compiler does not know.
    deny_unknown_attrs: bool,
    /// Owner of each `@type_guid` value, for duplicate detection.
    guid_defs: HashMap<String, DefId>,
    /// Non-zero while checking the body of a `trusted` declaration (Phase 40).
    trusted_depth: usize,
    /// Call nodes that may produce a **place** (Phase 41 rev 13, BLK-3 slice 1):
    /// the initializer of a `let write` binding when it is a call, and the
    /// `place(..)` call a `-> write T` function returns. A `place(..)` or a
    /// `-> write T` call anywhere else is E4110. Keyed by node, not a flag, so
    /// the permission cannot leak into a nested argument.
    place_allowed: HashSet<NodeId>,
    /// Dynamic calls (an interface value or an overridden virtual method) whose
    /// callee returns a place, keyed by call node. `method_calls` does not hold them.
    place_dyn: HashMap<NodeId, DefId>,
    /// Compile-time evaluation step/recursion counters (Phase 42, Layer B).
    meta_steps: usize,
    meta_depth: usize,
    meta_budget_reported: bool,
    /// Native SIMD register width in `f32` lanes (Phase 34): 4 (SSE/NEON),
    /// 8 (AVX2), or 16 (AVX-512). Other element sizes scale from this.
    native_lanes_f32: i64,
    /// The `--target-triple` value (`None`/empty = host default), used for the
    /// Phase 49A supported-target check (**E4909**, spec Ã‚Â§3.8).
    target_triple: Option<String>,
    /// Phase 49 P49.3.4.9 (A49-12): `extern(C)` function-pointer types written in an ordinary
    /// position, checked in both directions once every table is built.
    fnptr_sites: Vec<FnPtrSite>,
    /// Spans of the types already recorded in `fnptr_sites`: a type lowered twice is checked once.
    fnptr_seen: HashSet<Span>,
    /// Phase 49 P49.3.7.2: layout queries (`T.Size`, `T.Align`, `size_of<T>()`,
    /// `align_of<T>()`) whose operand still contains a generic parameter. The
    /// concrete argument is checked against every recorded instance in `finish`;
    /// an `@opaque` argument has no complete layout (**E4908**).
    layout_queries: Vec<(DefId, TyId, Span, String)>,
    /// Open `extern(C)` function-pointer types being lowered; only the outermost is recorded.
    fnptr_depth: u32,
    /// Written types owned by an `extern` declaration or global (P49.2.1.2, P49.3.4.9).
    extern_sig_spans: HashSet<Span>,
    /// Written types whose E4909 is already reported, so one written ABI use reports once.
    abi_reported: HashSet<Span>,
    /// `const`/global initializers by definition, so references resolve
    /// regardless of declaration order (Phase 45).
    decl_inits: HashMap<DefId, Expr>,
    /// Struct declarations whose fields are not collected yet, so a storage
    /// initializer that builds one before its declaration can collect them on
    /// demand without reordering the item pass (A45-09).
    pending_structs: HashMap<DefId, StructDecl>,
    /// Recursion guard for order-independent initializer evaluation.
    const_eval_depth: usize,
    /// Globals/consts whose initializer is being folded on demand. A reference
    /// back to one of them is an initializer cycle, which has no value: it
    /// folds to `None` (reported as E4502) instead of recursing until the stack
    /// is exhausted.
    const_eval_active: HashSet<DefId>,
    /// Range diagnostics emitted while evaluating a storage initializer.
    const_range_errors: usize,
    /// Declarations whose `undefined` initializer (or missing initializer)
    /// still has an unconstrained type at the point of checking; reported as
    /// E0306 from `finish` once inference had its chance (Phase 45).
    untyped_undefined: Vec<(Symbol, TyId, Span)>,
    /// Checked after numeric inference/defaulting fixes the contextual width.
    integer_literals: Vec<(NodeId, String, u32, Span)>,
    negated_integer_literals: HashSet<NodeId>,
    /// Literals already diagnosed while evaluating storage initializers.
    const_range_literal_nodes: HashSet<NodeId>,
    /// Function-item paths (`Name` resolving to a `DefKind::Fn`) encountered as
    /// *values*, recorded for the "function-item value not yet supported"
    /// diagnostic (Phase 49 Ã‚Â§2.6). Callee uses are excluded via
    /// [`callee_path_ids`](Self::callee_path_ids).
    fn_item_uses: Vec<(NodeId, Span)>,
    /// Path-expression nodes that are the callee of a call, so a function item
    /// used as a callee is not mistaken for a value use.
    callee_path_ids: HashSet<NodeId>,
    /// Phase 51 Ã‚Â§7.1 (P51-09): leading-`.` **contextual enum values**
    /// awaiting the expected type that resolves them, as `(node, variant name,
    /// span)`. An entry the coercion funnels never resolve is **E0306** at
    /// `finish`.
    contextual_values: Vec<(NodeId, Symbol, Span)>,
    /// Unannotated `let` bindings whose initializer type is still open at the
    /// binding, deferred to `finish` so a later constraint may bind it
    /// (CR-ty-10). Each entry is `(name, span, value type)`.
    open_lets: Vec<(Symbol, Span, TyId)>,
    /// Float-only primitives whose operand still depends on inference or a type parameter.
    pending_float_operands: Vec<(String, TyId, Span)>,
    /// `lhs ?? none` with a nested optional `lhs` (A03-22): the node, the payload
    /// type `T` (the first rule's result) and the pending W0301. A site that knows the
    /// expected type decides the rule and drops the warning; `finish` reports the rest.
    pending_coalesce: Vec<(NodeId, TyId, Diagnostic)>,
    /// `implements` blocks refused with E2407; their methods are not checked.
    rejected_implements: HashSet<NodeId>,
    /// Generic struct/enum/class instantiations whose type arguments still have to meet the
    /// declaration's bounds (A50-owning-storage-11): the declaration, its parameters with the
    /// argument types, and the source span of each argument. Checked in `finish`, once the
    /// conformance tables are complete.
    pending_type_bounds: Vec<PendingTypeBounds>,
    /// Call-site generic bounds whose argument was still a numeric literal variable
    /// (BOUND-INT-LITERAL-UNCHECKED): the call's generics, its substitution and the call
    /// span. Checked in `finish` after the literal defaults, so `free<P: I>(7)` is E2406
    /// at the call instead of an unresolved bound call inside the callee.
    pending_call_bounds: Vec<(Vec<DefId>, HashMap<DefId, TyId>, Span)>,
    /// Receiver accesses that name a field path (Phase 41 rev 15), resolved in `finish`.
    pub(crate) pending_receiver_paths: Vec<PendingReceiverPath>,
    /// The declared receiver path of the method being checked, if any.
    receiver_ctx: Option<ReceiverCtx>,
    /// Depth of `when` arms and structural-loop bodies around the statement being checked
    /// (Phase 42 rev 25: where `compile_error` is allowed). A closure body resets it.
    pub(crate) structural_depth: u32,
    /// `self` path nodes already seen as the root of a projection that the declared path covers.
    self_covered: HashSet<NodeId>,
}

/// A receiver access that names a field path, recorded at collection (Phase 41 rev 15).
pub(crate) struct PendingReceiverPath {
    pub def: DefId,
    pub names: Vec<Symbol>,
    pub access: Access,
    pub span: Span,
    pub slot: bool,
}

/// The receiver path of the method whose body is being checked (Phase 41 rev 15).
#[derive(Clone)]
pub(crate) struct ReceiverCtx {
    pub self_def: DefId,
    pub names: Vec<Symbol>,
}

/// One cell of the tuple/product coverage matrix (Phase 46 rev 19): a wildcard
/// (which expands to the constructor's fields) or a pattern reference.
#[derive(Clone)]
pub(crate) enum CoverCell<'p> {
    Wild,
    Pat(&'p Pat),
}

/// A constructor of the coverage matrix's domain for one column type (Phase 46
/// rev 19).
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum CoverCtor {
    Bool(bool),
    None,
    Some,
    Ok,
    Err,
    Variant(DefId),
    Tuple,
}

impl<'a> Checker<'a> {
    // -- table construction ------------------------------------------------

    /// Records a type's structured attributes and validates the compiler-known
    /// Phase 36 attributes (`@fixed_after_pin`, `@fixed_address`, `@reflect`,
    /// `@type_guid`).
    fn record_type_attrs(&mut self, def: DefId, attrs: &[Attribute]) {
        self.tables.type_attrs.insert(def, attrs.to_vec());
        for attr in attrs {
            let name = attr.path.to_string();
            match name.as_str() {
                "fixed_after_pin" | "fixed_address" | "reflect" | "thread_bound"
                | "thread_safe" | "thread_follows" => {
                    if !attr.args.is_empty() {
                        self.errors.push(
                            Diagnostic::error("E3603", format!("`@{name}` takes no arguments"))
                                .with_primary(attr.span, "unexpected arguments"),
                        );
                    }
                    let seen = attrs.iter().filter(|a| a.path == attr.path).count();
                    if seen > 1 {
                        self.errors.push(
                            Diagnostic::error(
                                "E3604",
                                format!("`@{name}` is repeated for this type"),
                            )
                            .with_primary(attr.span, "duplicate attribute"),
                        );
                    }
                    if name == "reflect" {
                        self.tables.reflect.insert(def);
                    }
                }
                "type_guid" => {
                    let value = match attr.args.as_slice() {
                        [AttributeArg::Positional(ConstValue::Str(value))] => Some(value.clone()),
                        _ => {
                            self.errors.push(
                                Diagnostic::error(
                                    "E3601",
                                    "`@type_guid` requires a single string literal",
                                )
                                .with_primary(attr.span, "malformed guid"),
                            );
                            None
                        }
                    };
                    if let Some(value) = value {
                        match self.guid_defs.get(&value) {
                            Some(existing) if *existing != def => {
                                self.errors.push(
                                    Diagnostic::error(
                                        "E3602",
                                        format!("`@type_guid(\"{value}\")` is already used"),
                                    )
                                    .with_primary(attr.span, "duplicate guid"),
                                );
                            }
                            Some(_) => {
                                self.errors.push(
                                    Diagnostic::error(
                                        "E3604",
                                        "`@type_guid` is repeated for this type",
                                    )
                                    .with_primary(attr.span, "duplicate attribute"),
                                );
                            }
                            None => {
                                self.guid_defs.insert(value.clone(), def);
                                self.tables.type_guid.insert(def, value);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Records and validates the compiler-known variant annotations
    /// `@extraction_target` / `@must_handle` (phase-46 rev 13). At most one
    /// target per enum (**E4604**); the target must define a single canonical
    /// payload (**E4605**); `@must_handle` is accepted on any variant. A
    /// variant-only annotation on the declaration itself reports **E4606**
    /// (the same code the generic attribute path raises elsewhere).
    fn record_enum_attrs(&mut self, def: DefId, attrs: &[Attribute], variants: &[VariantDecl]) {
        // The variant-only annotations placed on the declaration itself report
        // E4606. The enum's own `@repr`/unknown attributes are validated by
        // `collect_alignments` (`validate_attrs_for(_, true, _)`); only the
        // variant-only annotations are handled here.
        for attr in attrs {
            if matches!(attr.path.as_ref(), "extraction_target" | "must_handle") {
                self.errors.push(
                    Diagnostic::error(
                        "E4606",
                        format!(
                            "invalid attribute placement: `@{}` is variant-only",
                            attr.path
                        ),
                    )
                    .with_primary(attr.span, "place this attribute on an enum variant"),
                );
            }
        }
        let mut target: Option<DefId> = None;
        for variant in variants {
            self.reject_effect_ceiling_placement(&variant.attributes);
            let Some(vdef) = self.res.def_of(variant.id) else {
                continue;
            };
            for attr in &variant.attributes {
                match attr.path.as_ref() {
                    "extraction_target" => {
                        if target.is_some() {
                            self.errors.push(
                                Diagnostic::error(
                                    "E4604",
                                    "enum declares more than one `@extraction_target`",
                                )
                                .with_primary(attr.span, "a second extraction target"),
                            );
                            continue;
                        }
                        // Reserve the slot even for an invalid target so a later
                        // annotation still reports E4604 rather than silently
                        // becoming the target.
                        target = Some(vdef);
                        if variant.payload.len() != 1 {
                            self.errors.push(
                                Diagnostic::error(
                                    "E4605",
                                    "`@extraction_target` does not define a single canonical payload",
                                )
                                .with_primary(
                                    variant.span,
                                    "the target variant must carry exactly one payload",
                                ),
                            );
                            // An invalid target extracts nothing; the error
                            // already invalidates the program.
                            continue;
                        }
                        self.tables.enum_extraction_target.insert(def, vdef);
                    }
                    "must_handle" => {
                        self.tables.must_handle_variants.insert(vdef);
                    }
                    // Phase 33 E3303: `@fast_math` on an enum variant would
                    // silently do nothing (only function declarations feed
                    // `tables.fast_math`), so reject it like any other
                    // unsupported position.
                    "experimental_opt" => self.reject_experimental_placement(attr),
                    "fast_math" => {
                        self.errors.push(
                            Diagnostic::error(
                                "E3303",
                                "`@fast_math` is only supported on function declarations (Phase 33)",
                            )
                            .with_primary(attr.span, "not a function declaration"),
                        );
                    }
                    _ => {}
                }
            }
        }
    }

    /// A variadic type pack parameter must be last in its generic list.
    fn validate_pack_params(&mut self, generics: &[GenericParam]) {
        for (index, generic) in generics.iter().enumerate() {
            if generic.is_pack && index + 1 != generics.len() {
                self.errors.push(
                    Diagnostic::error(
                        "E3501",
                        "a variadic type pack parameter must be the last generic parameter",
                    )
                    .with_primary(generic.span, "must be last"),
                );
            }
        }
    }

    /// Records `@trusted_access` (Phase 40 Ã‚Â§7 rev 9). On a function/method the
    /// declaration may only be called from `trusted` code (**E4009**); on a
    /// struct, construction and field writes outside the defining module
    /// require `trusted` (**E4009**). Placement on any other declaration is
    /// **E4009** rather than a silently inert attribute.
    fn record_trusted_access(&mut self, items: &[Item]) {
        for item in items {
            match item {
                Item::Struct(d) => {
                    if let Some(def) = self.res.def_of(d.id) {
                        if has_trusted_access(&d.attributes) {
                            self.tables.trusted_access_types.insert(def);
                        }
                    }
                    for field in &d.fields {
                        self.reject_trusted_access_placement(&field.attributes, "a field");
                    }
                    // S21: a body method carries the same attribute rules as an
                    // extension method.
                    self.record_method_trusted_access(&d.methods);
                }
                Item::Fn(d) => {
                    if let Some(def) = self.res.def_of(d.id) {
                        if has_trusted_access(&d.attributes) {
                            self.tables.trusted_access_fns.insert(def);
                        }
                    }
                }
                Item::Extend(d) => self.record_method_trusted_access(&d.methods),
                Item::Implements(d) => self.record_method_trusted_access(&d.methods),
                Item::Interface(d) => self.record_method_trusted_access(&d.methods),
                Item::Class(d) => {
                    self.reject_trusted_access_placement(&d.attributes, "a class declaration");
                    for member in &d.members {
                        match member {
                            ClassMember::Method(m) => self.record_method_attr_trusted_access(m),
                            ClassMember::Field(f) => {
                                self.reject_trusted_access_placement(&f.attributes, "a field")
                            }
                        }
                    }
                }
                Item::Enum(d) => {
                    self.reject_trusted_access_placement(&d.attributes, "an enum declaration")
                }
                Item::Distinct(d) => {
                    self.reject_trusted_access_placement(&d.attributes, "a distinct type")
                }
                Item::Const(d) => self.reject_trusted_access_placement(&d.attributes, "a `const`"),
                Item::Global(d) => self.reject_trusted_access_placement(&d.attributes, "a global"),
                // A `export`/`internal` wrapper is transparent (Phase 43/44).
                Item::Export(d) => {
                    self.record_trusted_access(std::slice::from_ref(d.item.as_ref()))
                }
                Item::Internal(d) => {
                    self.record_trusted_access(std::slice::from_ref(d.item.as_ref()))
                }
                _ => {}
            }
        }
    }

    fn record_method_trusted_access(&mut self, methods: &[MethodDecl]) {
        for method in methods {
            self.record_method_attr_trusted_access(method);
        }
    }

    fn record_method_attr_trusted_access(&mut self, method: &MethodDecl) {
        if let Some(def) = self.res.def_of(method.id) {
            if has_trusted_access(&method.attributes) {
                self.tables.trusted_access_fns.insert(def);
            }
        }
    }

    fn reject_trusted_access_placement(&mut self, attrs: &[Attribute], what: &str) {
        for attr in attrs {
            if attr.path.as_ref() == "trusted_access" {
                self.errors.push(
                    Diagnostic::error(
                        "E4009",
                        format!(
                            "`@trusted_access` is only valid on a function, method, or struct \
                             declaration, not on {what}"
                        ),
                    )
                    .with_primary(attr.span, "unsupported placement"),
                );
            }
        }
    }

    fn reject_raw_pointer_relation(&mut self, ty: &TypeRef) -> bool {
        let is_raw_pointer = self.res.def_of(ty.id).is_some_and(|def| {
            let info = self.defs.get(def);
            info.kind == DefKind::BuiltinType && matches!(info.name.as_ref(), "Ptr" | "NonNull")
        });
        if is_raw_pointer {
            self.errors.push(
                Diagnostic::error("E5006", "raw pointers cannot be inherited or implemented")
                    .with_primary(ty.span, "raw pointer relation declared here"),
            );
            true
        } else {
            false
        }
    }

    /// Collects a struct's field types, once. `ensure_struct_fields` calls it
    /// early when an initializer builds a struct declared after it (A45-09).
    pub(crate) fn ensure_struct_fields(&mut self, def: DefId) {
        if let Some(decl) = self.pending_structs.remove(&def) {
            self.collect_struct_fields(&decl);
        }
    }

    fn collect_struct_fields(&mut self, decl: &StructDecl) {
        let def = match self.res.def_of(decl.id) {
            Some(def) => def,
            None => return,
        };
        if self.tables.struct_fields.contains_key(&def) {
            return;
        }
        self.pending_structs.remove(&def);
        let mut fields = Vec::new();
        for field in &decl.fields {
            let ty = self.lower_type(&field.ty);
            if let Some(fdef) = self.res.def_of(field.id) {
                self.tables.field_tys.insert(fdef, ty);
                // Phase 55 §2.1 item 4: the names `f.has_attr` tests.
                let attrs: Vec<Symbol> = field.attributes.iter().map(|a| a.path.clone()).collect();
                self.tables.field_attrs.insert(fdef, attrs);
            }
            fields.push((
                field.name.clone(),
                self.res.def_of(field.id).unwrap_or(def),
                ty,
            ));
        }
        self.tables.struct_fields.insert(def, fields);
        // S21 (Phase 24 §5.5): the methods declared in the body are the type's
        // own, registered exactly as an anonymous `extension StructName` would
        // register them (instance method with `self`, associated function
        // without it).
        for method in &decl.methods {
            self.collect_inherent_method(def, method);
        }
        self.collect_method_groups(def, &decl.methods);
    }

    /// Phase 55 §2.3 items 2-4: the members of every item set, in visit order.
    ///
    /// Membership is the declaring module's declarations plus the `internal`/
    /// `export` ones of another module **of the same package** (item 2). The
    /// order is the module path (compared as a string), then source order within
    /// a module (item 4), so it depends only on the sources. `.count` is the
    /// list's length, which is why the pass runs before any initializer is
    /// folded.
    fn collect_item_set_members(&mut self, items: &[Item]) {
        let mut sets: HashMap<DefId, Vec<ItemMember>> = HashMap::new();
        for item in items {
            let Item::BuildInput(decl) = item.unexport() else {
                continue;
            };
            let Some(set_def) = self.res.def_of(decl.id) else {
                continue;
            };
            let BuildCapability::ItemsWithAttribute { attr, .. } = &decl.capability else {
                continue;
            };
            let mut found: Vec<ItemMember> = items
                .iter()
                .filter_map(|other| self.item_member(other, set_def, attr))
                .collect();
            found.sort_by_cached_key(|member| self.member_order(member.def));
            sets.insert(set_def, found);
        }
        for (def, list) in sets {
            self.tables.item_set_counts.insert(def, list.len() as i64);
            self.tables.item_members.insert(def, list);
        }
    }

    /// One declaration as a member of `set_def`, or `None` when it is not one
    /// (no carrying attribute, another package, or another module without
    /// `internal`/`export`).
    fn item_member(&self, item: &Item, set_def: DefId, attr: &Symbol) -> Option<ItemMember> {
        let inner = item.unexport();
        let attributes = item_attributes(inner)?;
        if !attributes.iter().any(|a| a.path == *attr) {
            return None;
        }
        let def = self.res.def_of(resolve::item_node_id(inner))?;
        let same_module = self.defs.get(def).span.src == self.defs.get(set_def).span.src;
        // The flat crate has its visibility wrappers stripped (`flatten_exports`),
        // so visibility is read from the resolution's recorded sets.
        let visible = self.res.exported.contains(&def) || self.res.internal.contains(&def);
        let same_package = match (
            self.res.def_package.get(&def),
            self.res.def_package.get(&set_def),
        ) {
            (Some(a), Some(b)) => a == b,
            // No manifest owner recorded (the single-file path): one package.
            (None, None) => true,
            _ => false,
        };
        if !same_package || !(same_module || visible) {
            return None;
        }
        let kind = match inner {
            Item::Fn(_) => ItemMemberKind::Function,
            Item::Struct(_) | Item::Class(_) | Item::Enum(_) | Item::Distinct(_) => {
                ItemMemberKind::Type
            }
            _ => ItemMemberKind::Other,
        };
        Some(ItemMember {
            def,
            name: self.defs.get(def).name.clone(),
            kind,
        })
    }

    /// Phase 55 §2.3 item 4: the visit order key - the module path (as the
    /// compiler spells it), then the source position. The single-file path has no
    /// module path, so every member is in one module and it reduces to source
    /// order.
    fn member_order(&self, def: DefId) -> (String, u32, u32) {
        let module = self
            .res
            .def_qualified
            .get(&def)
            .and_then(|qualified| qualified.rsplit_once("::").map(|(module, _)| module))
            .unwrap_or_default()
            .to_string();
        let span = self.defs.get(def).span;
        (module, span.src.0, span.lo.0)
    }

    fn collect_nested_types(&mut self, block: &Block) {
        for stmt in &block.stmts {
            match &stmt.kind {
                StmtKind::Item(item) => self.collect_item_types(std::slice::from_ref(item)),
                StmtKind::If { then, els, .. } => {
                    self.collect_nested_types(then);
                    if let Some(els) = els {
                        self.collect_nested_in_stmt(els);
                    }
                }
                StmtKind::IfLet { then, els, .. } => {
                    self.collect_nested_types(then);
                    if let Some(els) = els {
                        self.collect_nested_in_stmt(els);
                    }
                }
                StmtKind::While { body, .. }
                | StmtKind::WhileLet { body, .. }
                | StmtKind::For { body, .. } => self.collect_nested_types(body),
                _ => {}
            }
        }
    }

    fn collect_nested_in_stmt(&mut self, stmt: &Stmt) {
        match &stmt.kind {
            StmtKind::If { then, els, .. } => {
                self.collect_nested_types(then);
                if let Some(els) = els {
                    self.collect_nested_in_stmt(els);
                }
            }
            StmtKind::IfLet { then, els, .. } => {
                self.collect_nested_types(then);
                if let Some(els) = els {
                    self.collect_nested_in_stmt(els);
                }
            }
            _ => {}
        }
    }

    // -- type lowering -----------------------------------------------------

    /// Records a concrete generic struct instantiation for layout/codegen.
    /// The type is canonicalized first so that a substitution whose nested
    /// argument is an inference variable still dedups with the same concrete
    /// instantiation reached through a fully-concrete path (Phase 22 rev 2,
    /// G05). Canonicalization is idempotent, so later calls are cheap.
    /// The inference variable for a generic parameter at an instantiation site
    /// (a call, a constructor, a method, an extension). A type-pack parameter gets
    /// a pack variable, which `finish` defaults to the empty pack when nothing
    /// determines it (Phase 35 Ã‚Â§5.2); every other parameter gets an ordinary one.
    fn fresh_for_generic(&mut self, generic: DefId) -> TyId {
        if self.res.pack_params.contains(&generic) {
            self.cx.fresh_pack()
        } else {
            self.cx.fresh()
        }
    }

    /// Phase 22 C5a: registers the base instance of every class whose base is a
    /// generic instance (`class D extends B<i32>`), so a non-generic derived class
    /// still gets the base's struct and method instances. Runs after the layouts;
    /// a generic derived class registers its base when it is instantiated.
    fn register_class_base_instances(&mut self) {
        let mut classes: Vec<(DefId, DefId)> = self
            .tables
            .class_base
            .iter()
            .map(|(class, base)| (*class, *base))
            .collect();
        classes.sort_by_key(|(class, _)| class.0);
        for (class, base) in classes {
            let args = self
                .tables
                .class_base_args
                .get(&class)
                .cloned()
                .unwrap_or_default();
            if args.types.is_empty() && args.consts.is_empty() {
                continue;
            }
            let base_ty = self.cx.mk(TyKind::Class(base, args));
            self.record_instance_type(base_ty);
        }
    }

    /// Phase 22 C5a: the arguments `sup` takes in the ancestry of the class
    /// instance `ty` (`D<i32>` with `D extends B<T>` gives `B`'s `[i32]`), walking
    /// the base chain with each class's base arguments substituted. `None` when
    /// `sup` is not an ancestor. `ty` itself gives its own arguments when it is `sup`.
    fn class_ancestor_args(&mut self, ty: TyId, sup: DefId) -> Option<GenericArgs> {
        let mut current = self.cx.resolve(ty);
        for _ in 0..=64 {
            let TyKind::Class(def, args) = self.cx.kind(current).clone() else {
                return None;
            };
            if def == sup {
                return Some(args);
            }
            let base = self.tables.class_base.get(&def).copied()?;
            let base_args =
                crate::tables::base_instance_args(&mut self.cx, &self.tables, def, &args);
            current = self.cx.mk(TyKind::Class(base, base_args));
        }
        None
    }

    /// The receiver projected to the class that declares this method. Calls
    /// and editor signatures must bind both channels at the same ancestor.
    fn method_receiver_view(&mut self, receiver: TyId, method: DefId) -> TyId {
        let owner = self
            .tables
            .fn_sigs
            .get(&method)
            .and_then(|sig| sig.params.first())
            .and_then(|ty| match self.cx.kind(self.cx.resolve(*ty)) {
                TyKind::Class(owner, _) => Some(*owner),
                _ => None,
            });
        if let Some(owner) = owner {
            if let Some(args) = self.class_ancestor_args(receiver, owner) {
                return self.cx.mk(TyKind::Class(owner, args));
            }
        }
        receiver
    }

    fn record_struct_instance(&mut self, def: DefId, ty: TyId) {
        // The instance's field types come from the struct's collected fields.
        self.ensure_struct_fields(def);
        crate::tables::push_struct_instance(
            &mut self.cx,
            &mut self.tables,
            &mut self.struct_instances,
            def,
            ty,
        );
    }

    /// Records the generic struct/enum instance of a concrete field or payload
    /// type, if any. The fixpoint closure of instance collection (Phase 22
    /// Ã‚Â§5.1): every reachable generic use gets a concrete instance.
    fn record_instance_type(&mut self, ty: TyId) {
        crate::tables::record_instance(
            &mut self.cx,
            &mut self.tables,
            &mut self.struct_instances,
            ty,
        );
    }

    fn lower_type(&mut self, ty: &TypeRef) -> TyId {
        let lowered = self.lower_type_kind(ty);
        // Every annotation is recorded by its node, so later passes read the checked
        // type instead of recomputing it structurally (HIR `lower_type_ref` did, and
        // dropped the `?` of an optional, or failed on `string` and tuples).
        self.types.insert(ty.id, lowered);
        // Phase 22 rev 10 (A22-03): a fully-substituted type nested past the
        // instantiation-depth ceiling is **E2204**, reported at this type ref Ã¢â‚¬â€
        // the instantiation point of a written type. Only the outermost
        // occurrence reports (an inner level is within the ceiling).
        if crate::layout::concreteness(&self.cx, lowered) == crate::layout::Concreteness::TooDeep {
            self.errors.push(
                Diagnostic::error("E2204", "instantiation depth exceeds the limit")
                    .with_primary(ty.span, "instantiation too deep"),
            );
        }
        lowered
    }

    fn lower_type_kind(&mut self, ty: &TypeRef) -> TyId {
        // Phase 03 rev 31: a type alias use stands for its resolved target.
        if !self.alias_lowering.contains(&ty.id) {
            if let Some(target) = self.res.type_alias_uses.get(&ty.id).cloned() {
                self.alias_lowering.insert(ty.id);
                let lowered = self.lower_type_kind(&target);
                self.alias_lowering.remove(&ty.id);
                return lowered;
            }
        }
        match &ty.kind {
            TypeRefKind::Path { .. } => self.lower_path_type(ty),
            TypeRefKind::Tuple(_) => self.lower_tuple_type(ty),
            TypeRefKind::Array { .. } => self.lower_array_type(ty),
            TypeRefKind::Slice(elem) => {
                // Phase 54 rev 17 (54-B1): the source spelling `[T]` is the owned
                // dynamic array; `Slice<T>` is the distinct view spelling.
                let inner = self.lower_type(elem);
                self.cx.mk(TyKind::OwnedSlice(inner))
            }
            TypeRefKind::Func { .. } => self.lower_fn_pointer_type(ty),
            TypeRefKind::Optional(inner) => {
                let lowered = self.lower_type(inner);
                self.cx.mk(TyKind::Optional(lowered))
            }
            // A bare compile-time constant is not a type.
            TypeRefKind::Const(_) => self.cx.error(),
            // An expansion outside a tuple or pack slot is invalid.
            TypeRefKind::PackExpansion(inner) => {
                if self.pack_expansion_ty(inner, ty.span).is_none() {
                    return self.cx.error();
                }
                self.errors.push(
                    Diagnostic::error(
                        "E3502",
                        "`...` expansion is only valid in a tuple type or pack slot",
                    )
                    .with_primary(ty.span, "not an expandable position"),
                );
                self.cx.error()
            }
            // A qualifier outside a pack slot: use the underlying type.
            TypeRefKind::Access { ty, .. } => self.lower_type(ty),
            TypeRefKind::Error => self.cx.error(),
        }
    }

    /// Resolves a vector lane count, expanding `native` to the target's
    /// register width scaled by the element size (Phase 34).
    fn lane_count(&self, arg: &TypeRef, elem: TyId) -> Option<i64> {
        let TypeRefKind::Const(c) = &arg.kind else {
            return None;
        };
        if c.name.as_deref() == Some("native") {
            let bits = self.native_lanes_f32 * 32;
            let elem_bits = self.elem_bits(elem).max(1);
            return Some((bits / elem_bits).max(1));
        }
        self.const_expr_value(c)
    }

    /// Bit width of a scalar element type, for `native` lane scaling.
    fn elem_bits(&self, elem: TyId) -> i64 {
        match self.cx.kind(self.cx.resolve(elem)) {
            TyKind::Bool => 8,
            TyKind::Int(i) => match i {
                IntTy::I8 => 8,
                IntTy::I16 => 16,
                IntTy::I32 => 32,
                IntTy::I64 => 64,
                // A54-10: the target's pointer width, never the host's.
                IntTy::Isize => self.cx.pointer_bits() as i64,
            },
            TyKind::Uint(u) => match u {
                UintTy::U8 => 8,
                UintTy::U16 => 16,
                UintTy::U32 => 32,
                UintTy::U64 => 64,
                UintTy::Usize => self.cx.pointer_bits() as i64,
            },
            TyKind::Float(FloatTy::F32) => 32,
            TyKind::Float(FloatTy::F64) => 64,
            TyKind::Char => 32,
            _ => 32,
        }
    }

    /// If `inner` names a type-pack parameter, returns its parameter type;
    /// otherwise reports E3502 and returns `None`.
    fn pack_expansion_ty(&mut self, inner: &TypeRef, span: Span) -> Option<TyId> {
        if let Some(def) = self.res.def_of(inner.id) {
            if self.res.pack_params.contains(&def) {
                return Some(self.ty_of_def(def));
            }
        }
        self.errors.push(
            Diagnostic::error("E3502", "`...` expansion requires a type-pack parameter")
                .with_primary(span, "not a type pack"),
        );
        None
    }

    fn reject_access_qualifier(&mut self, ty: &TypeRef) {
        if matches!(ty.kind, TypeRefKind::Access { .. }) {
            self.errors.push(
                Diagnostic::error(
                    "E3502",
                    "access qualifiers are only valid on type-pack elements",
                )
                .with_primary(ty.span, "not a pack element"),
            );
        }
    }

    /// Lowers a type-argument list, collapsing a trailing variadic type pack
    /// into a single `Tuple` substitution (or passing a pack parameter through).
    /// Lower a generic application's arguments. Phase 54 Ã‚Â§2.2/Ã‚Â§2.3: an argument
    /// for a **const** parameter is a compile-time value and lands in
    /// `GenericArgs::consts`; every other argument is a type. The two lists are
    /// separate (Ã‚Â§2.3 item 5), so `types` aligns with the declaration's *type*
    /// parameters (a const position is skipped), matching
    /// `TypeSubsts + CanonicalConstSubsts`.
    /// Phase 22 rev 13 (S08 increment 2): a generic type application supplies the
    /// declared arity; a parameter pack absorbs the tail, so only its fixed prefix
    /// is counted. A mismatch is **E3506** at the type reference; the caller then
    /// yields the error type so no second diagnostic follows.
    fn check_type_arity(
        &mut self,
        def: DefId,
        generics: &[DefId],
        args: &[TypeRef],
        span: Span,
    ) -> bool {
        let pack_index = generics
            .iter()
            .position(|g| self.res.pack_params.contains(g));
        // A built-in generic (`Result`, `Ptr`, ...) has no declared generics in
        // the tables, so its arity comes from the fixed table (A22-09).
        let builtin = (self.defs.get(def).kind == DefKind::BuiltinType)
            .then(|| builtin_type_arity(self.defs.get(def).name.as_ref()))
            .flatten();
        let (ok, expected) = match (pack_index, builtin) {
            (_, Some(n)) => (args.len() == n, n.to_string()),
            (Some(pi), None) => (args.len() >= pi, format!("at least {pi}")),
            (None, None) => (args.len() == generics.len(), generics.len().to_string()),
        };
        if ok {
            return true;
        }
        self.errors.push(
            Diagnostic::error(
                "E3506",
                format!(
                    "type `{name}` takes {expected} type argument(s), {got} supplied",
                    name = self.defs.get(def).name,
                    got = args.len()
                ),
            )
            .with_primary(span, "wrong number of type arguments"),
        );
        false
    }

    fn lower_type_args(&mut self, generics: &[DefId], args: &[TypeRef]) -> GenericArgs {
        let pack_index = generics
            .iter()
            .position(|g| self.res.pack_params.contains(g));
        let head = pack_index.unwrap_or(args.len()).min(args.len());
        let mut types: Vec<TyId> = Vec::new();
        let mut consts: Vec<crate::const_generic::ConstTerm> = Vec::new();
        for (index, arg) in args.iter().take(head).enumerate() {
            let is_const = generics
                .get(index)
                .is_some_and(|g| self.res.const_params.contains(g));
            if is_const {
                consts.push(self.lower_const_arg(arg));
            } else if let TypeRefKind::Const(_) = &arg.kind {
                // A22-10: a numeric literal where the declaration has a *type* parameter. It used
                // to lower to a type that the backend could not lay out (invalid IR, E0803).
                self.errors.push(
                    Diagnostic::error(
                        "E0301",
                        "expected a type argument, but this is a constant value",
                    )
                    .with_primary(
                        arg.span,
                        "the parameter at this position is a type, not a `const`",
                    ),
                );
                types.push(self.cx.error());
            } else {
                self.reject_access_qualifier(arg);
                types.push(self.lower_type(arg));
            }
        }
        let finish = |types: Vec<TyId>, consts: Vec<crate::const_generic::ConstTerm>| GenericArgs {
            types,
            consts: crate::const_generic::ConstSubsts::new(consts),
        };
        let Some(pi) = pack_index else {
            return finish(types, consts);
        };
        let rest = args.get(pi..).unwrap_or(&[]);
        if let Some(ty) = self.lower_pack_tail(rest) {
            types.push(ty);
        }
        finish(types, consts)
    }

    /// The pack that a trailing explicit argument list forms (Phase 35 Ã‚Â§5 step 2): a
    /// single pack expansion or a single pack parameter forwards its pack; any other
    /// list is a `Tuple` of its elements (access-qualified elements as `PackElement`), and
    /// an empty list is the empty pack. `None` only for an unresolvable expansion.
    fn lower_pack_tail(&mut self, rest: &[TypeRef]) -> Option<TyId> {
        if rest.len() == 1 {
            if let TypeRefKind::PackExpansion(inner) = &rest[0].kind {
                return self.pack_expansion_ty(inner, rest[0].span);
            }
            if let Some(def) = self.res.def_of(rest[0].id) {
                if self.res.pack_params.contains(&def) {
                    return Some(self.ty_of_def(def));
                }
            }
        }
        let elems: Vec<TyId> = rest
            .iter()
            .map(|t| match &t.kind {
                TypeRefKind::Access { access, ty } => {
                    let inner = self.lower_type(ty);
                    self.cx.mk(TyKind::PackElement(inner, access_code(*access)))
                }
                _ => self.lower_type(t),
            })
            .collect();
        Some(self.cx.mk(TyKind::Tuple(elems)))
    }

    /// Phase 54 Ã‚Â§2.11: the `N` alignment parameter of `AlignedPtr<T, N>`. It must
    /// be a compile-time known positive power of two; anything else is **E5405**
    /// (`11` and `0` are not legal alignments).
    fn lower_alignment(&mut self, arg: &TypeRef) -> i64 {
        let value = match &arg.kind {
            TypeRefKind::Const(expr) => self.const_expr_value(expr),
            _ => None,
        };
        match value {
            Some(n) if n > 0 && (n & (n - 1)) == 0 => n,
            _ => {
                self.errors.push(
                    Diagnostic::error(
                        "E5405",
                        "`AlignedPtr<T, N>` requires a positive power-of-two alignment",
                    )
                    .with_primary(arg.span, "not a legal alignment"),
                );
                1
            }
        }
    }

    /// Phase 54 symbolic-const layer 3: a fixed-array length lowers to a canonical
    /// const term. A const *parameter* (resolved to its param def) is a **symbolic**
    /// length Ã¢â‚¬â€ legal at the generic declaration (Ã‚Â§56) and concrete only after
    /// monomorphization substitutes it. A literal or named `const` is a value
    /// (**E5403** for a negative one, **E4214** for a legacy non-constant length).
    /// Phase 54 Ã‚Â§2.3 item 1: evaluates a `Type.Size` / `Type.Align` const
    /// producer, or returns `None` when the expression is not one. A concrete
    /// operand yields its size/alignment; a still-generic operand is the
    /// symbolic producer (the 1b slice) and is reported as **E4214** here.
    fn lower_const_meta(&mut self, c: &ConstExpr) -> Option<crate::const_generic::ConstTerm> {
        use crate::const_generic::ConstTerm;
        let (ty, prop) = c.meta.as_ref()?;
        // Phase 55 §2.3 item 3: `items.count` in a const-expression position
        // (an array length, a const argument). The operand is the set's name,
        // resolved to its `BuildInput` def by `resolve_const_expr`.
        if prop.as_ref() == "count" {
            let count = self
                .res
                .def_of(ty.id)
                .and_then(|def| self.tables.item_set_counts.get(&def).copied())
                .unwrap_or(0);
            return Some(ConstTerm::usize(count));
        }
        let operand = self.lower_type(ty);
        // Phase 54 Ã‚Â§2.3 item 1 / 1b: a non-concrete operand is the *symbolic*
        // producer; substitution materializes it (`materialize_type_consts`)
        // once the operand is concrete. A type still carrying an unmaterialized
        // term is non-concrete (`is_concrete`) and is never emitted.
        if !crate::layout::is_concrete(&self.cx, operand) {
            return Some(match prop.as_ref() {
                "Align" => ConstTerm::AlignOf(operand),
                _ => ConstTerm::SizeOf(operand),
            });
        }
        let (size, align) = size_align(&self.tables, &self.cx, operand);
        let v = match prop.as_ref() {
            "Size" => size as i64,
            "Align" => align as i64,
            _ => {
                self.errors.push(
                    Diagnostic::error(
                        "E4203",
                        format!("`{prop}` is not a compiler-known structural value"),
                    )
                    .with_primary(c.span, "not a structural value"),
                );
                0
            }
        };
        Some(ConstTerm::usize(v))
    }

    fn lower_array_length(&mut self, len: &ConstExpr) -> crate::const_generic::ConstTerm {
        use crate::const_generic::ConstTerm;
        // Phase 54 Ã‚Â§2.3 item 1: a `Type.Size` / `Type.Align` length.
        if let Some(term) = self.lower_const_meta(len) {
            return term;
        }
        if let Some(def) = self.res.def_of(len.id) {
            if self.res.const_params.contains(&def) {
                return ConstTerm::Param(def.0);
            }
        }
        match self.const_expr_value(len) {
            Some(n) if n >= 0 => ConstTerm::usize(n),
            Some(n) => {
                // Phase 54 Ã‚Â§2.2 item 4: a length must be a non-negative
                // compile-time integer (**E5403**).
                self.errors.push(
                    Diagnostic::error(
                        "E5403",
                        format!("an array length must be non-negative, but this one is {n}"),
                    )
                    .with_primary(len.span, "negative length"),
                );
                ConstTerm::usize(0)
            }
            None => {
                self.errors.push(
                    Diagnostic::error("E4214", "the array length is not a constant integer")
                        .with_primary(len.span, "not a constant length"),
                );
                ConstTerm::usize(0)
            }
        }
    }

    fn ty_of_def(&mut self, def: DefId) -> TyId {
        if let Some(&ty) = self.tables.struct_tys.get(&def) {
            return ty;
        }
        if let Some(&ty) = self.tables.enum_tys.get(&def) {
            return ty;
        }
        if let Some(&ty) = self.tables.class_tys.get(&def) {
            return ty;
        }
        if let Some(&ty) = self.tables.interface_tys.get(&def) {
            return ty;
        }
        if let Some(&ty) = self.tables.distinct_tys.get(&def) {
            return ty;
        }
        if let Some(&ty) = self.tables.param_tys.get(&def) {
            return ty;
        }
        let name = self.defs.get(def).name.to_string();
        match name.as_str() {
            "bool" => self.cx.bool(),
            "i8" => self.cx.mk(TyKind::Int(IntTy::I8)),
            "i16" => self.cx.mk(TyKind::Int(IntTy::I16)),
            "i32" => self.cx.mk(TyKind::Int(IntTy::I32)),
            "i64" => self.cx.mk(TyKind::Int(IntTy::I64)),
            "u8" => self.cx.mk(TyKind::Uint(UintTy::U8)),
            "u16" => self.cx.mk(TyKind::Uint(UintTy::U16)),
            "u32" => self.cx.mk(TyKind::Uint(UintTy::U32)),
            "u64" => self.cx.mk(TyKind::Uint(UintTy::U64)),
            // Phase 49 Ã‚Â§3.5 / Phase 50 Ã‚Â§3.5: `usize`/`isize` are the 64-bit
            // size_t/intptr_t scalars on the supported profiles, lowered to
            // `u64`/`i64`.
            "usize" => self.cx.mk(TyKind::Uint(UintTy::Usize)),
            "isize" => self.cx.mk(TyKind::Int(IntTy::Isize)),
            "f32" => self.cx.mk(TyKind::Float(FloatTy::F32)),
            "f64" => self.cx.mk(TyKind::Float(FloatTy::F64)),
            "char" => self.cx.mk(TyKind::Char),
            "string" => self.cx.str(),
            "void" => self.cx.unit(),
            "unknown" => self.cx.unknown(),
            "Range" => {
                let inner = self.cx.unknown();
                self.cx.mk(TyKind::Range(inner, false))
            }
            "RangeInclusive" => {
                let inner = self.cx.unknown();
                self.cx.mk(TyKind::Range(inner, true))
            }
            "RangeFrom" => {
                let inner = self.cx.unknown();
                self.cx.mk(TyKind::RangeFrom(inner))
            }
            "RangeTo" => {
                let inner = self.cx.unknown();
                self.cx.mk(TyKind::RangeTo(inner, false))
            }
            "RangeToInclusive" => {
                let inner = self.cx.unknown();
                self.cx.mk(TyKind::RangeTo(inner, true))
            }
            "RangeFull" => self.cx.mk(TyKind::RangeFull),
            _ => self.cx.error(),
        }
    }

    // -- checking ----------------------------------------------------------

    fn check_items(&mut self, items: &[Item]) {
        for item in items {
            if diag::cancel::is_cancelled() {
                break;
            }
            self.check_item(item);
        }
        // Phase 52 52C (Ã‚Â§44Ã¢â‚¬â€œÃ‚Â§45): every interface is recorded by now, so the
        // emptiness rule sees a derived interface's supers whatever order they were
        // declared in.
        self.reject_empty_interfaces();
    }

    /// Phase 56 rev 70: checks only the top-level items of the changed sources.
    /// An interface error a changed module introduces is kept; the cached
    /// errors for unchanged interfaces are already seeded.
    fn check_items_changed(&mut self, items: &[Item], changed: &HashSet<SourceId>) {
        for item in items {
            if diag::cancel::is_cancelled() {
                break;
            }
            if changed.contains(&item.span().src) {
                self.check_item(item);
            }
        }
        let before = self.errors.len();
        self.reject_empty_interfaces();
        if self.errors.len() > before {
            let introduced: Vec<Diagnostic> = self.errors.drain(before..).collect();
            self.errors
                .extend(introduced.into_iter().filter(|diagnostic| {
                    diagnostic
                        .labels
                        .first()
                        .is_some_and(|label| changed.contains(&label.span.src))
                }));
        }
    }

    fn check_item(&mut self, item: &Item) {
        match item {
            Item::Fn(decl) => self.check_fn(decl),
            // S21 (Phase 24 §5.5): a struct's body methods are checked like
            // an extension's (the receiver is `Self` = the struct).
            Item::Struct(decl) => {
                for method in &decl.methods {
                    self.check_method(method);
                }
            }
            Item::Extend(decl) => {
                for method in &decl.methods {
                    self.check_method(method);
                }
            }
            Item::Implements(decl) => {
                if self.rejected_implements.contains(&decl.id) {
                    return;
                }
                for method in &decl.methods {
                    self.check_method(method);
                }
            }
            Item::Interface(decl) => {
                for method in &decl.methods {
                    // Default methods (with bodies) are checked; required
                    // methods have none.
                    self.check_method(method);
                }
            }
            Item::Class(decl) => {
                for member in &decl.members {
                    if let ClassMember::Method(method) = member {
                        self.check_method(method);
                    }
                }
            }
            _ => {}
        }
    }

    /// Phase 52 52C Ã‚Â§44Ã¢â‚¬â€œÃ‚Â§45: an interface must carry at least one behavioral
    /// requirement, directly or through its supers. An empty interface would be a
    /// universal dynamic value type under a new name Ã¢â‚¬â€ `AnyValue` by another
    /// spelling Ã¢â‚¬â€ which Ã‚Â§45 refuses to admit as an implicit marker, so it is
    /// **E2405** rather than a silently accepted erasure mechanism. The check is
    /// transitive on purpose: the standard library derives member-less interfaces
    /// from ones that carry the contract (`ThreadSafeAllocator extends Allocator`).
    fn reject_empty_interfaces(&mut self) {
        let empty: Vec<DefId> = self
            .tables
            .interfaces
            .keys()
            .filter(|def| {
                !interface_closure(&self.tables, **def).iter().any(|iface| {
                    self.tables
                        .interfaces
                        .get(iface)
                        .is_some_and(|info| !info.methods.is_empty())
                })
            })
            .copied()
            .collect();
        for def in empty {
            let name = self.defs.get(def).name.clone();
            let span = self.defs.get(def).span;
            self.errors.push(
                Diagnostic::error(
                    "E2405",
                    format!("interface `{name}` has no behavioral requirements"),
                )
                .with_primary(span, "empty interface"),
            );
        }
    }

    /// True when an interface may be used as a value: every method has a
    /// `read`/`write` receiver and does not mention `Self` in parameters or
    /// return type.
    fn interface_object_safe(&self, iface: DefId) -> bool {
        let mut seen = HashSet::new();
        let mut stack = vec![iface];
        while let Some(def) = stack.pop() {
            if !seen.insert(def) {
                continue;
            }
            if let Some(info) = self.tables.interfaces.get(&def) {
                for method in &info.methods {
                    // Phase 27 Ã‚Â§5.2 / Phase 48 Ã‚Â§5.10: an interface declaring
                    // any generic method cannot be used as a dynamic value,
                    // even if only a non-generic method is called.
                    if !method.sig.generics.is_empty() {
                        return false;
                    }
                    match method.recv_access {
                        Some(Access::Read) | Some(Access::Write) => {}
                        _ => return false,
                    }
                    for param in method.sig.params.iter().skip(1) {
                        if matches!(
                            self.cx.kind(self.cx.resolve(*param)),
                            TyKind::Interface(_, _)
                        ) {
                            return false;
                        }
                    }
                    if matches!(
                        self.cx.kind(self.cx.resolve(method.sig.ret)),
                        TyKind::Interface(_, _)
                    ) {
                        return false;
                    }
                    // Phase 50 I2 Ã‚Â§3.5: a `Self`-typed parameter (beyond the
                    // receiver) or return is not object-safe. `Self` in a
                    // required interface method lowers to a synthetic generic
                    // parameter, so test for its occurrence explicitly.
                    if let Some(self_param) = self.res.method_self.get(&method.def).copied() {
                        for param in method.sig.params.iter().skip(1) {
                            if self.type_mentions_def(*param, self_param) {
                                return false;
                            }
                        }
                        if self.type_mentions_def(method.sig.ret, self_param) {
                            return false;
                        }
                    }
                }
                for sup in &info.supers {
                    stack.push(*sup);
                }
            }
        }
        true
    }

    /// Whether `ty` mentions the generic parameter `def` anywhere. Used by the
    /// object-safety check to reject a `Self`-typed parameter or return, where
    /// `Self` lowers to a synthetic generic parameter (Phase 50 Ã‚Â§3.5).
    fn type_mentions_def(&self, ty: TyId, def: DefId) -> bool {
        let resolved = self.cx.resolve(ty);
        match self.cx.kind(resolved).clone() {
            TyKind::Param(p) => p == def,
            TyKind::QualifiedOutput(inner, _)
            | TyKind::Awaited(inner)
            | TyKind::Ptr(inner)
            | TyKind::NonNull(inner)
            | TyKind::Pinned(inner)
            | TyKind::AlignedPtr(inner, _)
            | TyKind::Slice(inner)
            | TyKind::OwnedSlice(inner)
            | TyKind::RawColumn(inner)
            | TyKind::PackElement(inner, _)
            | TyKind::Optional(inner)
            | TyKind::Array(inner, _)
            | TyKind::Vector(inner, _)
            | TyKind::Simd(inner, _)
            | TyKind::Range(inner, _)
            | TyKind::RangeTo(inner, _)
            | TyKind::RangeFrom(inner) => self.type_mentions_def(inner, def),
            TyKind::Matrix(inner, _, _) => self.type_mentions_def(inner, def),
            TyKind::Result(ok, err) => {
                self.type_mentions_def(ok, def) || self.type_mentions_def(err, def)
            }
            TyKind::Tuple(elems) | TyKind::TypeSet(elems) => {
                elems.iter().any(|t| self.type_mentions_def(*t, def))
            }
            TyKind::Struct(_, substs) | TyKind::Enum(_, substs) | TyKind::Class(_, substs) => {
                substs
                    .types()
                    .iter()
                    .any(|t| self.type_mentions_def(*t, def))
            }
            TyKind::PackTuple { fixed, pack } => {
                fixed.iter().any(|t| self.type_mentions_def(*t, def))
                    || pack.is_some_and(|p| self.type_mentions_def(p, def))
            }
            TyKind::Func(func) => {
                func.params.iter().any(|t| self.type_mentions_def(*t, def))
                    || self.type_mentions_def(func.ret, def)
            }
            _ => false,
        }
    }

    /// Finds a method by name in an interface (including super-interfaces).
    /// Records the declared bounds of a generic parameter and, for a bound that
    /// names an interface *with type arguments* (`R: ReadAt<E>`), those arguments
    /// keyed by the interface. The bound-call path reads a contract method signature
    /// through them, so a generic body carries the bound arguments rather than the
    /// interface parameters Ã¢â‚¬â€ without it the instance body keeps an unsubstituted
    /// generic (Phase 50 Ã‚Â§6.3.3).
    fn record_bounds(&mut self, gdef: DefId, g: &ast::GenericParam) {
        let bounds: Vec<DefId> = g
            .bounds
            .iter()
            .filter_map(|t| self.res.def_of(t.id))
            .collect();
        if !bounds.is_empty() {
            self.tables.param_bounds.insert(gdef, bounds);
        }
        for bound in &g.bounds {
            let Some(iface) = self.res.def_of(bound.id) else {
                continue;
            };
            let args: Vec<TyId> = match &bound.kind {
                TypeRefKind::Path { segments } => segments
                    .first()
                    .map(|segment| segment.args.iter().map(|a| self.lower_type(a)).collect())
                    .unwrap_or_default(),
                _ => Vec::new(),
            };
            if !args.is_empty() {
                self.tables
                    .param_bound_args
                    .entry((gdef, iface))
                    .or_insert(args);
            }
        }
    }

    /// Maps the generic parameters of `iface` **and of every super-interface** to
    /// the arguments `iface` was applied to (A50-owning-storage-13). A method
    /// inherited from `Deref<T>` through `DerefWrite<T> extends Deref<T>` is typed
    /// in terms of the *super's* parameter, so reading it through the interface
    /// value's own parameters alone left `T` unsubstituted.
    fn interface_param_closure(&mut self, iface: DefId, args: &[TyId]) -> HashMap<DefId, TyId> {
        let mut map: HashMap<DefId, TyId> = HashMap::new();
        if let Some(params) = self.tables.interface_generics.get(&iface).cloned() {
            if params.len() == args.len() {
                for (param, arg) in params.iter().zip(args.iter()) {
                    map.insert(*param, *arg);
                }
            }
        }
        let mut seen = HashSet::new();
        let mut stack = vec![iface];
        while let Some(current) = stack.pop() {
            if !seen.insert(current) {
                continue;
            }
            let supers = self
                .tables
                .interfaces
                .get(&current)
                .map(|info| info.supers.clone())
                .unwrap_or_default();
            for sup in supers {
                if let (Some(params), Some(sup_args)) = (
                    self.tables.interface_generics.get(&sup).cloned(),
                    self.tables
                        .interface_super_args
                        .get(&(current, sup))
                        .cloned(),
                ) {
                    if params.len() == sup_args.len() {
                        for (param, arg) in params.iter().zip(sup_args.iter()) {
                            let arg = self.substitute(*arg, &map);
                            map.insert(*param, arg);
                        }
                    }
                }
                stack.push(sup);
            }
        }
        map
    }

    fn find_interface_method(&self, iface: DefId, name: &Symbol) -> Option<InterfaceMethod> {
        let mut seen = HashSet::new();
        let mut stack = vec![iface];
        while let Some(def) = stack.pop() {
            if !seen.insert(def) {
                continue;
            }
            if let Some(info) = self.tables.interfaces.get(&def) {
                if let Some(m) = info.methods.iter().find(|m| m.name == *name) {
                    return Some(m.clone());
                }
                for sup in &info.supers {
                    stack.push(*sup);
                }
            }
        }
        None
    }

    /// Extension candidates registered against an *interface* receiver pattern
    /// that the nominal receiver `def` implements (Phase 48 Ã‚Â§5.5). The lookup
    /// walks the receiver's implemented interfaces and their transitive
    /// supers, because the candidate table is keyed by the pattern's def.
    fn interface_extension_candidates(&self, def: DefId, name: &Symbol) -> Vec<DefId> {
        let mut out: Vec<DefId> = Vec::new();
        let mut seen: HashSet<DefId> = HashSet::new();
        if let Some(ifaces) = self.tables.impls.get(&def) {
            for &(iface, _) in ifaces {
                for candidate_iface in interface_closure(&self.tables, iface) {
                    if !seen.insert(candidate_iface) {
                        continue;
                    }
                    if let Some(list) = self
                        .tables
                        .extension_candidates
                        .get(&(candidate_iface, name.clone()))
                    {
                        for mdef in list {
                            if !out.contains(mdef) {
                                out.push(*mdef);
                            }
                        }
                    }
                }
            }
        }
        out
    }

    /// Phase 40 Ã‚Â§7 rev 9 (**E4009**): a `@trusted_access` function/method may
    /// only be called from `trusted` code. Reuses `trusted_depth`. Returns
    /// `true` when the call is rejected.
    fn reject_trusted_access_call(&mut self, def: DefId, span: Span) -> bool {
        if self.trusted_depth == 0 && self.tables.trusted_access_fns.contains(&def) {
            let name = self.defs.get(def).name.clone();
            self.errors.push(
                Diagnostic::error(
                    "E4009",
                    format!("`{name}` may only be called from `trusted` code"),
                )
                .with_primary(span, "trusted call missing explicit acknowledgment"),
            );
            return true;
        }
        false
    }

    /// Phase 38 P38.2.12 (**E3801**): `T.typeinfo()` / `T.reflection()` on an `@opaque`
    /// record (`CompleteLayout = false`). A generic parameter is not reported here; the
    /// check runs per instance in MIR lowering. Returns `true` when reported.
    fn reject_incomplete_receiver(&mut self, of: TyId, span: Span, query: &str) -> bool {
        let Some(def) = crate::layout::opaque_record_def(&self.cx, &self.tables, of) else {
            return false;
        };
        let name = self.defs.get(def).name.clone();
        self.errors.push(
            Diagnostic::error(
                "E3801",
                format!("`{query}` requires a type with a complete layout; `{name}` is `@opaque`"),
            )
            .with_primary(span, "incomplete type"),
        );
        true
    }

    /// Phase 49 Ã‚Â§3.7 (**E4908**): a layout query (`size_of<T>`, `align_of<T>`, `T.Size`,
    /// `T.Align`) on an `@opaque` record, which has no complete layout. Returns `true`
    /// when reported. A generic parameter is recorded here and checked per instance
    /// in `check_instance_layouts` (P49.3.7.2).
    fn reject_incomplete_layout(&mut self, of: TyId, span: Span, what: &str) -> bool {
        let Some(def) = crate::layout::opaque_record_def(&self.cx, &self.tables, of) else {
            // P49.3.7.2: the operand may still be a generic parameter. Record
            // the query and check it against each concrete instance in
            // `finish`; the instance argument may be `@opaque`.
            if let Some(param) = Self::first_layout_param(&self.cx, of, 0) {
                self.layout_queries
                    .push((param, of, span, what.to_string()));
            }
            return false;
        };
        let name = self.defs.get(def).name.clone();
        self.errors.push(
            Diagnostic::error(
                "E4908",
                format!("`{what}` requires a complete layout; `{name}` is `@opaque`/incomplete"),
            )
            .with_primary(span, "no complete layout"),
        );
        true
    }

    /// The first generic parameter reachable from `ty` in a layout-relevant
    /// position. `Ptr<T>` and the other indirections are deliberately not
    /// followed: they do not require a complete layout of `T`.
    fn first_layout_param(cx: &TyCtx, ty: TyId, depth: u32) -> Option<DefId> {
        if depth > 64 {
            return None;
        }
        let resolved = cx.resolve(ty);
        match cx.kind(resolved) {
            TyKind::Param(param) => Some(*param),
            TyKind::Struct(_, args) | TyKind::Enum(_, args) => args
                .types()
                .iter()
                .find_map(|t| Self::first_layout_param(cx, *t, depth + 1)),
            TyKind::Tuple(elems) => elems
                .iter()
                .find_map(|t| Self::first_layout_param(cx, *t, depth + 1)),
            TyKind::Slice(inner)
            | TyKind::OwnedSlice(inner)
            | TyKind::Array(inner, _)
            | TyKind::Optional(inner) => Self::first_layout_param(cx, *inner, depth + 1),
            TyKind::Result(ok, err) => Self::first_layout_param(cx, *ok, depth + 1)
                .or_else(|| Self::first_layout_param(cx, *err, depth + 1)),
            _ => None,
        }
    }

    /// Phase 49 P49.3.7.2: a layout query recorded while its operand still
    /// contained a generic parameter is checked against every concrete
    /// function instance; an `@opaque` argument has no complete layout
    /// (**E4908**). One diagnostic per written query and opaque type.
    fn check_instance_layouts(&mut self) {
        if self.layout_queries.is_empty() {
            return;
        }
        let queries = std::mem::take(&mut self.layout_queries);
        let mut reported: HashSet<(Span, DefId)> = HashSet::new();
        for (def, substs) in self.instances.clone() {
            let Some(sig) = self.tables.fn_sigs.get(&def) else {
                continue;
            };
            // `GenericArgs::types` covers the type parameters only, in
            // `sig.generics` order (const parameters have their own channel).
            let type_params: Vec<DefId> = sig
                .generics
                .iter()
                .copied()
                .filter(|g| !self.res.const_params.contains(g))
                .collect();
            if type_params.len() != substs.types.len() {
                continue;
            }
            let map: HashMap<DefId, TyId> = type_params
                .iter()
                .copied()
                .zip(substs.types.iter().copied())
                .collect();
            for (param, ty, span, what) in &queries {
                if !map.contains_key(param) {
                    continue;
                }
                let concrete = self.substitute(*ty, &map);
                let Some(opaque) =
                    crate::layout::opaque_record_def(&self.cx, &self.tables, concrete)
                else {
                    continue;
                };
                if !reported.insert((*span, opaque)) {
                    continue;
                }
                let name = self.defs.get(opaque).name.clone();
                self.errors.push(
                    Diagnostic::error(
                        "E4908",
                        format!(
                            "`{what}` requires a complete layout; `{name}` is `@opaque`/incomplete"
                        ),
                    )
                    .with_primary(*span, "no complete layout"),
                );
            }
        }
    }

    /// Phase 49 Ã‚Â§3.7 rev 11 (**E4908**): an `@opaque` record as an owned (`move`) parameter,
    /// a by-value return type, a global of a non-extern declaration, or a direct
    /// field of a non-`@repr(C)` struct. Extern positions are validated by the
    /// 49A ABI validator, a `read`/`write` parameter or view return borrows, and
    /// `Ptr<T>` is never by value.
    fn reject_opaque_storage_positions(&mut self, krate: &Crate) {
        for item in &krate.items {
            match item {
                Item::Fn(decl) if decl.extern_abi.is_none() => {
                    let Some(def) = self.res.def_of(decl.id) else {
                        continue;
                    };
                    let Some(sig) = self.tables.fn_sigs.get(&def).cloned() else {
                        continue;
                    };
                    for (param, ty) in decl.params.iter().zip(sig.params.iter()) {
                        if param.access == Some(Access::Move) {
                            self.reject_opaque_by_value(*ty, param.ty.span);
                        }
                    }
                    if let (Some(ret), None) = (&decl.ret, decl.ret_access) {
                        self.reject_opaque_by_value(sig.ret, ret.span);
                    }
                }
                Item::Global(decl) if decl.extern_abi.is_none() => {
                    let Some(def) = self.res.def_of(decl.id) else {
                        continue;
                    };
                    if let Some(ty) = self.tables.global_tys.get(&def).copied() {
                        self.reject_opaque_by_value(ty, decl.span);
                    }
                }
                // P49.3.7.1/P49.3.7.2: a direct field is by-value storage. A
                // `@repr(C)` record's fields are validated by the 49A ABI
                // validator instead, so they are skipped here to keep one
                // diagnostic per position.
                Item::Struct(decl) => {
                    let Some(def) = self.res.def_of(decl.id) else {
                        continue;
                    };
                    if crate::abi::is_repr_c(&decl.attributes) {
                        continue;
                    }
                    let Some(fields) = self.tables.struct_fields.get(&def).cloned() else {
                        continue;
                    };
                    for (field, (_, _, ty)) in decl.fields.iter().zip(fields.iter()) {
                        self.reject_opaque_by_value(*ty, field.ty.span);
                    }
                }
                _ => {}
            }
        }
    }

    /// Phase 49 Ã‚Â§2.4 (**E4908**): an `@opaque`/incomplete record has no complete
    /// layout, so it is never stored by value (a local or a fixed-array
    /// element); `Ptr<T>` is the only valid form. Direct fields and C positions
    /// are checked by the ABI validator.
    fn reject_opaque_by_value(&mut self, ty: TyId, span: Span) {
        let resolved = self.cx.resolve(ty);
        if let TyKind::Struct(def, _) = self.cx.kind(resolved).clone() {
            // `struct_opaque` is filled after the bodies are checked, so an
            // `@opaque` declaration is also recognized from its recorded attributes.
            let opaque = self.tables.struct_opaque.contains(&def)
                || self
                    .tables
                    .type_attrs
                    .get(&def)
                    .is_some_and(|attrs| attrs.iter().any(|a| a.path.to_string() == "opaque"));
            if opaque {
                let name = self.defs.get(def).name.clone();
                self.errors.push(
                    Diagnostic::error(
                        "E4908",
                        format!(
                            "`{name}` is `@opaque`/incomplete and cannot be stored by value; \
                             use `Ptr<{name}>` (Phase 49 Ã‚Â§2.4)"
                        ),
                    )
                    .with_primary(span, "by-value storage"),
                );
            }
        }
    }

    /// Phase 49 Ã‚Â§2.7 (**E4915**, move half): a foreign global has foreign-owned
    /// storage, so moving it out is rejected wherever the move occurs (binding,
    /// argument, return, aggregate element, assignment). Reading it is not.
    fn reject_foreign_global_move(&mut self, target: &Expr) {
        if !matches!(target.kind, ExprKind::Path(_)) {
            return;
        }
        if let Some(def) = self.res.def_of(target.id) {
            if self.tables.extern_global_defs.contains(&def) {
                self.errors.push(
                    Diagnostic::error(
                        "E4915",
                        "a foreign global has foreign-owned storage and cannot be moved \
                         (Phase 49 Ã‚Â§2.7)",
                    )
                    .with_primary(target.span, "foreign-owned storage is not movable"),
                );
            }
        }
    }

    /// Phase 40 Ã‚Â§7 rev 9 (**E4009**): a `@trusted_access` struct may only be
    /// constructed inside its defining module or in `trusted` code. Returns
    /// `true` when the construction is rejected.
    fn reject_trusted_access_construction(&mut self, def: DefId, span: Span) -> bool {
        if self.trusted_depth == 0
            && self.tables.trusted_access_types.contains(&def)
            && self.defs.get(def).span.src != span.src
        {
            let name = self.defs.get(def).name.clone();
            self.errors.push(
                Diagnostic::error(
                    "E4009",
                    format!(
                        "`{name}` may only be constructed in its defining module or in \
                         `trusted` code"
                    ),
                )
                .with_primary(span, "trusted-only construction"),
            );
            return true;
        }
        false
    }

    /// Phase 40 Ã‚Â§7 rev 9 (**E4009**): a field of a `@trusted_access` struct may
    /// only be written inside its defining module or in `trusted` code. Reading
    /// a field stays free. `base_ty` is the type of the field's base
    /// expression. Returns `true` when the write is rejected.
    fn reject_trusted_access_field_write(&mut self, base_ty: TyId, span: Span) -> bool {
        let resolved = self.cx.resolve(base_ty);
        let def = match self.cx.kind(resolved) {
            TyKind::Struct(def, _) => *def,
            _ => return false,
        };
        if self.trusted_depth == 0
            && self.tables.trusted_access_types.contains(&def)
            && self.defs.get(def).span.src != span.src
        {
            let name = self.defs.get(def).name.clone();
            self.errors.push(
                Diagnostic::error(
                    "E4009",
                    format!(
                        "a field of `{name}` may only be written in its defining module or in \
                         `trusted` code"
                    ),
                )
                .with_primary(span, "trusted-only field write"),
            );
            return true;
        }
        false
    }

    /// A mutable loan authorizes a write just as an assignment does. Check
    /// every projected ancestor before handing that authority to another body.
    fn reject_trusted_access_place_write(&mut self, place: &Expr) {
        match &place.kind {
            ExprKind::Field { base, .. } | ExprKind::Projection { base, .. } => {
                if let Some(ty) = self.types.get(&base.id).copied() {
                    if self.reject_trusted_access_field_write(ty, place.span) {
                        return;
                    }
                }
                self.reject_trusted_access_place_write(base);
            }
            ExprKind::Index { base, .. } | ExprKind::Arg { value: base, .. } => {
                self.reject_trusted_access_place_write(base);
            }
            _ => {}
        }
    }
    /// If `iter_ty` is a struct/class with a `next(...) -> Optional<E>` method,
    /// returns `(next method DefId, E)` Ã¢â‚¬â€ the custom iteration protocol.
    fn iter_protocol(&mut self, iter_ty: TyId) -> Option<ForProtocol> {
        let resolved = self.cx.resolve(iter_ty);
        let (def, substs) = match self.cx.kind(resolved).clone() {
            TyKind::Struct(def, substs) | TyKind::Class(def, substs) => (def, substs),
            _ => return None,
        };
        // The operand is the iterator itself (`next`).
        if let Some(proto) = self.next_protocol(iter_ty) {
            return Some(proto);
        }
        // S19: the operand is a **collection** - `iter()` yields the iterator.
        // The receiver must be a `read` (or unmarked) borrow: a `write self`
        // adapter would mutate the collection from a loop the caller reads (and
        // `for write` over a custom protocol is E2402 anyway).
        let iter: Symbol = "iter".into();
        let mdef = self.find_method(def, &iter)?;
        let sig = self.tables.fn_sigs.get(&mdef)?.clone();
        if !matches!(sig.param_access.first(), None | Some(Access::Read)) {
            return None;
        }
        let declared_ret = self.instantiate_receiver(def, sig.ret, &substs);
        let iterator = self.cx.resolve(declared_ret);
        let mut proto = self.next_protocol(iterator)?;
        proto.iter = Some(mdef);
        proto.iter_substs = substs.types;
        proto.iterator = iterator;
        Some(proto)
    }

    /// The **mutable** iteration protocol (Phase 24 rev 27, BLK-3 slice 2) on the iterator
    /// type itself: `has_next(read self): bool` and a place-returning `next(write self)`.
    fn mut_protocol_of(&mut self, iter_ty: TyId) -> MutLookup {
        let resolved = self.cx.resolve(iter_ty);
        let (def, substs) = match self.cx.kind(resolved).clone() {
            TyKind::Struct(def, substs) | TyKind::Class(def, substs) => (def, substs),
            _ => return MutLookup::NotFound,
        };
        let next_name: Symbol = "next".into();
        let Some(next) = self.find_method(def, &next_name) else {
            return MutLookup::NotFound;
        };
        // A `next` that is not a place is the by-value protocol (or unrelated).
        if !crate::tables::returns_place(&self.cx, &self.tables, next) {
            return MutLookup::NotFound;
        }
        let Some(next_sig) = self.tables.fn_sigs.get(&next).cloned() else {
            return MutLookup::NotFound;
        };
        if !matches!(next_sig.param_access.first(), Some(Access::Write)) {
            return MutLookup::Malformed("`next` must take `write self`".to_string());
        }
        let has_name: Symbol = "has_next".into();
        let Some(has_next) = self.find_method(def, &has_name) else {
            return MutLookup::Malformed(
                "a place-returning `next` needs `has_next(read self): bool` beside it".to_string(),
            );
        };
        let Some(has_sig) = self.tables.fn_sigs.get(&has_next).cloned() else {
            return MutLookup::NotFound;
        };
        let bool_ty = self.cx.bool();
        let has_ret = self.cx.resolve(has_sig.ret);
        if !self.cx.unify(has_ret, bool_ty) {
            return MutLookup::Malformed("`has_next` must return `bool`".to_string());
        }
        if !matches!(has_sig.param_access.first(), None | Some(Access::Read)) {
            return MutLookup::Malformed("`has_next` must take `read self`".to_string());
        }
        let elem = self.instantiate_receiver(def, next_sig.ret, &substs);
        MutLookup::Found(MutProtocol {
            has_next,
            next,
            substs: substs.types,
            elem,
            iter: None,
            iter_substs: Vec::new(),
            iterator: resolved,
        })
    }

    /// The mutable protocol for a `for write` operand: the operand is the iterator, or a
    /// collection whose `iter_mut(write self)` returns one.
    fn mut_iter_protocol(&mut self, operand_ty: TyId) -> MutLookup {
        let resolved = self.cx.resolve(operand_ty);
        let (def, substs) = match self.cx.kind(resolved).clone() {
            TyKind::Struct(def, substs) | TyKind::Class(def, substs) => (def, substs),
            _ => return MutLookup::NotFound,
        };
        match self.mut_protocol_of(operand_ty) {
            MutLookup::NotFound => {}
            found => return found,
        }
        let name: Symbol = "iter_mut".into();
        let Some(mdef) = self.find_method(def, &name) else {
            return MutLookup::NotFound;
        };
        let Some(sig) = self.tables.fn_sigs.get(&mdef).cloned() else {
            return MutLookup::NotFound;
        };
        if !matches!(sig.param_access.first(), Some(Access::Write)) {
            return MutLookup::Malformed("`iter_mut` must take `write self`".to_string());
        }
        let declared_ret = self.instantiate_receiver(def, sig.ret, &substs);
        let iterator = self.cx.resolve(declared_ret);
        match self.mut_protocol_of(iterator) {
            MutLookup::Found(mut proto) => {
                proto.iter = Some(mdef);
                proto.iter_substs = substs.types;
                proto.iterator = iterator;
                MutLookup::Found(proto)
            }
            MutLookup::NotFound => MutLookup::Malformed(
                "the result of `iter_mut` does not carry `has_next` and a place-returning `next`"
                    .to_string(),
            ),
            malformed => malformed,
        }
    }

    /// The iterator protocol alone: `iter_ty` has `next(.): E?`.
    fn next_protocol(&mut self, iter_ty: TyId) -> Option<ForProtocol> {
        let resolved = self.cx.resolve(iter_ty);
        let (def, substs) = match self.cx.kind(resolved).clone() {
            TyKind::Struct(def, substs) | TyKind::Class(def, substs) => (def, substs),
            _ => return None,
        };
        let next: Symbol = "next".into();
        let mdef = self.find_method(def, &next)?;
        let sig = self.tables.fn_sigs.get(&mdef)?.clone();
        // The receiver's substitution instantiates the declared `next` return,
        // so a generic iterator (`ArrayIter<T>`) yields its element type here
        // instead of an unsubstituted `T`. Without this the `for` element binding
        // is a bare parameter and every field access on it is E0302, even though
        // the equivalent `while (let x = it.next())` form resolves the call site.
        let ret = self.instantiate_receiver(def, sig.ret, &substs);
        match self.cx.kind(self.cx.resolve(ret)).clone() {
            TyKind::Optional(elem) => Some(ForProtocol {
                next: mdef,
                substs: substs.types,
                elem,
                opt: ret,
                iter: None,
                iter_substs: Vec::new(),
                iterator: resolved,
            }),
            _ => None,
        }
    }

    /// Instantiate a method's declared type with the receiver's declaration
    /// substitutions (Phase 50 5.5): a substitution that does not line up with
    /// the declaration's generics leaves the declared type alone.
    fn instantiate_receiver(&mut self, def: DefId, ret: TyId, substs: &GenericArgs) -> TyId {
        let generics = self
            .tables
            .struct_generics
            .get(&def)
            .cloned()
            .unwrap_or_default();
        if substs.types.is_empty() || generics.len() != substs.types.len() {
            return ret;
        }
        let map: HashMap<DefId, TyId> = generics
            .into_iter()
            .zip(substs.types.iter().cloned())
            .collect();
        self.substitute(ret, &map)
    }

    /// If `iter_ty` is a struct/class with a `len(...) -> integer` method,
    /// returns its method DefId Ã¢â‚¬â€ the custom index/key iteration protocol.
    fn index_protocol(&self, iter_ty: TyId) -> Option<(DefId, Vec<TyId>)> {
        let resolved = self.cx.resolve(iter_ty);
        let (def, substs) = match self.cx.kind(resolved).clone() {
            TyKind::Struct(def, substs) | TyKind::Class(def, substs) => (def, substs),
            _ => return None,
        };
        let len: Symbol = "len".into();
        let mdef = self.find_method(def, &len)?;
        let sig = self.tables.fn_sigs.get(&mdef)?;
        match self.cx.kind(self.cx.resolve(sig.ret)) {
            TyKind::Int(_) | TyKind::Uint(_) => Some((mdef, substs.types)),
            _ => None,
        }
    }

    /// Phase 22 C5a: the class that declares field `name` as seen from `def`
    /// (the first class on the base chain that has it).
    fn field_owner(&self, def: DefId, name: &Symbol) -> Option<DefId> {
        let mut current = Some(def);
        while let Some(d) = current {
            if self
                .tables
                .struct_fields
                .get(&d)
                .is_some_and(|fields| fields.iter().any(|(n, _, _)| n == name))
            {
                return Some(d);
            }
            current = self.tables.class_base.get(&d).copied();
        }
        None
    }

    /// Phase 22 C5a: the receiver seen as the class that declares `name`, so an
    /// inherited field's type is substituted by that base's arguments. The
    /// receiver itself when it declares the field (or is not a class).
    fn field_view(&mut self, recv: TyId, name: &Symbol) -> Option<TyId> {
        let resolved = self.cx.resolve(recv);
        let def = match self.cx.kind(resolved).clone() {
            TyKind::Struct(d, _) | TyKind::Class(d, _) => d,
            _ => return None,
        };
        let owner = self.field_owner(def, name)?;
        if owner == def {
            return Some(resolved);
        }
        let args = self.class_ancestor_args(resolved, owner)?;
        Some(self.cx.mk(TyKind::Class(owner, args)))
    }

    /// Looks up a field on `def`, walking the class base chain.
    fn find_field_ty(&self, def: DefId, name: &Symbol) -> Option<(DefId, TyId)> {
        let mut current = Some(def);
        while let Some(d) = current {
            if let Some(fields) = self.tables.struct_fields.get(&d) {
                if let Some((_, fdef, ty)) = fields.iter().find(|(n, _, _)| n == name) {
                    return Some((*fdef, *ty));
                }
            }
            current = self.tables.class_base.get(&d).copied();
        }
        None
    }

    /// Phase 50 P50-I3-R1: the `(field def, substituted field type)` a
    /// projection segment names on `base`, or `None` when `base` is not a
    /// nominal aggregate or has no such field. Mirrors the written-out
    /// `base.field` lookup so a projected receiver reads the same type.
    fn project_field(&mut self, base: TyId, name: &Symbol) -> Option<(DefId, TyId)> {
        let resolved = self.cx.resolve(base);
        let view = self.field_view(resolved, name)?;
        let map = self.decl_param_map(view);
        let const_map = self.decl_const_map(view);
        let owner = match self.cx.kind(view).clone() {
            TyKind::Struct(d, _) | TyKind::Class(d, _) => d,
            _ => return None,
        };
        let (field_def, field_ty) = self.find_field_ty(owner, name)?;
        Some((field_def, self.substitute_const(field_ty, &map, &const_map)))
    }

    /// Phase 50 I4: the substitution that instantiates a nominal type's declared
    /// generic parameters from a receiver *value*'s type Ã¢â‚¬â€ a method declared by
    /// `Wrap<T>` (an `implements` block) seen at a `Wrap<i32>` receiver. Empty
    /// when the receiver is not a generic instantiation of a nominal type or the
    /// arities disagree, so a non-generic receiver is unaffected.
    fn decl_param_map(&self, recv_ty: TyId) -> HashMap<DefId, TyId> {
        let (def, args) = match self.cx.kind(self.cx.resolve(recv_ty)).clone() {
            TyKind::Struct(d, args) | TyKind::Enum(d, args) | TyKind::Class(d, args) => (d, args),
            _ => return HashMap::new(),
        };
        let Some(params) = self
            .tables
            .struct_generics
            .get(&def)
            .or_else(|| self.tables.enum_generics.get(&def))
        else {
            return HashMap::new();
        };
        let params: Vec<_> = params
            .iter()
            .filter(|p| !self.tables.const_param_defs.contains(*p))
            .copied()
            .collect();
        if params.is_empty() || params.len() != args.types().len() {
            return HashMap::new();
        }
        params
            .iter()
            .copied()
            .zip(args.types().iter().copied())
            .collect()
    }

    /// Phase 50 Ã‚Â§3.4/P50-I4-R2: the arguments a concrete type implements `iface`
    /// with, substituted through the scrutinee's own instantiation. `None` when
    /// the type has no *direct* `implements` clause for `iface` Ã¢â‚¬â€ an
    /// implementation reached only through a base class is left to the runtime,
    /// exactly as the conversion check leaves it permissive.
    fn implemented_iface_args(&mut self, scrutinee: TyId, iface: DefId) -> Option<Vec<TyId>> {
        let def = match self.cx.kind(self.cx.resolve(scrutinee)).clone() {
            TyKind::Class(d, _) | TyKind::Struct(d, _) => d,
            _ => return None,
        };
        let args = self.tables.impl_iface_args.get(&(def, iface)).cloned()?;
        let map = self.decl_param_map(scrutinee);
        Some(args.iter().map(|a| self.substitute(*a, &map)).collect())
    }

    /// The `is` relation between a concrete implementer and a parameterized
    /// interface target: `Some(true)`/`Some(false)` when the implementer's
    /// `implements` arguments decide it, `None` (dynamic) when it has no direct
    /// clause or an argument is not concrete.
    fn iface_target_relation(
        &mut self,
        scrutinee: TyId,
        iface: DefId,
        target: &GenericArgs,
    ) -> Option<bool> {
        if target.types().is_empty() {
            return Some(true);
        }
        let impl_args = self.implemented_iface_args(scrutinee, iface)?;
        self.iface_args_relation(&impl_args, target.types())
    }

    /// Phase 50 Ã‚Â§3.4/P50-I4-R2: compare two interface instantiation argument
    /// lists. `Some(true)` when they are definitely equal, `Some(false)` when
    /// they are definitely unequal (every argument concrete), `None` when a
    /// non-concrete argument (a parameter or inference variable) leaves the
    /// answer dynamic.
    fn iface_args_relation(&self, a: &[TyId], b: &[TyId]) -> Option<bool> {
        if a.len() != b.len() {
            return None;
        }
        let mut all_equal = true;
        for (x, y) in a.iter().zip(b.iter()) {
            if self.cx.resolve(*x) == self.cx.resolve(*y) {
                continue;
            }
            all_equal = false;
            if !crate::layout::is_concrete(&self.cx, *x)
                || !crate::layout::is_concrete(&self.cx, *y)
            {
                return None;
            }
        }
        Some(all_equal)
    }

    /// Phase 54 symbolic-const layer 4b: the const-substitution map for a
    /// receiver *value*'s nominal type Ã¢â‚¬â€ the declaration's const parameters (in
    /// declaration order) paired with the instantiation's const arguments. Empty
    /// for a non-instantiated or non-generic receiver.
    fn decl_const_map(&self, recv_ty: TyId) -> HashMap<u32, crate::const_generic::ConstTerm> {
        let (def, args) = match self.cx.kind(self.cx.resolve(recv_ty)).clone() {
            TyKind::Struct(d, args) | TyKind::Enum(d, args) | TyKind::Class(d, args) => (d, args),
            _ => return HashMap::new(),
        };
        let Some(params) = self
            .tables
            .struct_generics
            .get(&def)
            .or_else(|| self.tables.enum_generics.get(&def))
        else {
            return HashMap::new();
        };
        params
            .iter()
            .filter(|p| self.tables.const_param_defs.contains(*p))
            .copied()
            .zip(args.consts.iter().cloned())
            .map(|(def, term)| (def.0, term))
            .collect()
    }

    /// Phase 50 I4: the declaration parameters of the receiver type's
    /// `implements` block, when that block sits at the implementing type's own
    /// declaration parameters (`Wrap<T> implements I<T>`). Empty otherwise, so
    /// a receiver whose conformance is not generic keeps its single body.
    fn impl_receiver_params_of(&self, recv_ty: TyId) -> Vec<DefId> {
        let def = match self.cx.kind(self.cx.resolve(recv_ty)).clone() {
            TyKind::Struct(d, _) | TyKind::Enum(d, _) | TyKind::Class(d, _) => d,
            _ => return Vec::new(),
        };
        self.tables
            .impl_receiver_params
            .get(&def)
            .cloned()
            .unwrap_or_default()
    }

    /// Looks up a method on `def`, walking the class base chain (inherited
    /// methods are callable on the derived class).
    fn find_method(&self, def: DefId, name: &Symbol) -> Option<DefId> {
        let mut current = Some(def);
        while let Some(d) = current {
            if let Some(&m) = self.tables.methods.get(&(d, name.clone())) {
                return Some(m);
            }
            current = self.tables.class_base.get(&d).copied();
        }
        None
    }

    /// Phase 33 Ã‚Â§2.9 (CR-ast-05): `@fast_math` marks a function item, and a
    /// method is one. Before this, a method's attribute was parsed and silently
    /// ignored (the class/extension loops only rejected type attributes), so the
    /// backend never saw it. Recording the method's `DefId` in
    /// `tables.fast_math` makes the flag reach `emit_fn` through `body.owner`,
    /// exactly as it does for a free function.
    fn record_method_optimizations(&mut self, method: &MethodDecl) {
        if method.overload_members.is_some() {
            self.reject_effect_ceiling_placement(&method.attributes);
        } else if let Some(def) = self.res.def_of(method.id) {
            self.record_effect_ceiling(def, &method.attributes);
        }

        let experimental: Vec<_> = method
            .attributes
            .iter()
            .filter(|a| a.path.as_ref() == "experimental_opt")
            .cloned()
            .collect();
        if !experimental.is_empty() {
            self.validate_fn_attrs(&experimental);
        }
        if let Some(def) = self.res.def_of(method.id) {
            self.record_experimental_opts(def, &method.attributes);
        }
        if !method
            .attributes
            .iter()
            .any(|attr| attr.path.as_ref() == "fast_math")
        {
            return;
        }
        if let Some(def) = self.res.def_of(method.id) {
            self.tables.fast_math.insert(def);
        }
    }

    /// Phase 46 Ã‚Â§2 / design Ã‚Â§7: record explicit variant discriminants
    /// (`A = 3`). Explicit numeric discriminants are restricted to **fieldless**
    /// enums (**E4608**); a payload variant keeps the tagged-union
    /// representation and may not carry one.
    fn record_enum_discriminants(&mut self, def: DefId, decl: &EnumDecl) {
        let variants = self
            .tables
            .enum_variants
            .get(&def)
            .cloned()
            .unwrap_or_default();
        for (variant_decl, variant_def) in decl.variants.iter().zip(variants) {
            let Some(value) = variant_decl.discriminant else {
                continue;
            };
            if !variant_decl.payload.is_empty() {
                self.errors.push(
                    Diagnostic::error(
                        "E4608",
                        "explicit discriminants are only valid on a fieldless \
                         enum (Phase 46); a payload variant keeps the \
                         tagged-union representation",
                    )
                    .with_primary(
                        variant_decl.span,
                        "explicit discriminant on a payload variant",
                    ),
                );
                continue;
            }
            self.tables.variant_discriminants.insert(variant_def, value);
        }
    }

    /// Finds an interface default method named `name` among the interfaces that
    /// `type_def` implements (walking super-interfaces).
    fn find_default_method(&self, type_def: DefId, name: &Symbol) -> Option<InterfaceMethod> {
        let ifaces = self.tables.impls.get(&type_def)?;
        let mut seen = HashSet::new();
        let mut stack: Vec<DefId> = ifaces.iter().map(|(i, _)| *i).collect();
        while let Some(iface) = stack.pop() {
            if !seen.insert(iface) {
                continue;
            }
            if let Some(info) = self.tables.interfaces.get(&iface) {
                if let Some(m) = info
                    .methods
                    .iter()
                    .find(|m| m.name == *name && m.has_default)
                {
                    return Some(m.clone());
                }
                for sup in &info.supers {
                    stack.push(*sup);
                }
            }
        }
        None
    }

    /// Collects the required (non-default) methods of `iface`, including its
    /// transitive super-interfaces.
    fn required_methods(&self, iface: DefId) -> Vec<(Symbol, InterfaceMethod)> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut stack = vec![iface];
        while let Some(def) = stack.pop() {
            if !seen.insert(def) {
                continue;
            }
            if let Some(info) = self.tables.interfaces.get(&def) {
                for method in &info.methods {
                    if !method.has_default {
                        out.push((method.name.clone(), method.clone()));
                    }
                }
                for sup in &info.supers {
                    stack.push(*sup);
                }
            }
        }
        out
    }

    /// **E0502** (Phase 05 Ã‚Â§7): a function or method whose declared return type
    /// carries a value must not fall off the end of its body Ã¢â‚¬â€ some path would
    /// leave an uninitialized value. A `unit`/`Never` return type, and a body
    /// that diverges, are both fine.
    fn check_body_returns(&mut self, body: &Block, ret: TyId) {
        let resolved = self.cx.resolve(ret);
        if matches!(
            self.cx.kind(resolved),
            TyKind::Unit | TyKind::Never | TyKind::Error
        ) {
            return;
        }
        if self.block_diverges(body) {
            return;
        }
        let span = body.stmts.last().map(|s| s.span).unwrap_or(body.span);
        self.errors.push(
            Diagnostic::error("E0502", "missing return on some path").with_primary(
                span,
                "this path reaches the end of the body without a `return`",
            ),
        );
    }

    fn check_method(&mut self, method: &MethodDecl) {
        let Some(def) = self.res.def_of(method.id) else {
            return;
        };
        let Some(body) = &method.body else {
            return;
        };
        let Some(sig) = self.tables.fn_sigs.get(&def).cloned() else {
            return;
        };
        let param_defs = self
            .tables
            .fn_param_defs
            .get(&def)
            .cloned()
            .unwrap_or_default();
        for (pdef, ty) in param_defs.iter().zip(sig.params.iter()) {
            self.local_types.insert(*pdef, *ty);
        }
        let logical_ret = self
            .tables
            .async_outputs
            .get(&def)
            .copied()
            .unwrap_or(sig.ret);
        self.ret_stack.push(logical_ret);
        let enclosing_loops = std::mem::replace(&mut self.loop_depth, 0);
        let enclosing_pf = self.parallel_for_base.take();
        let enclosing = self.current_callable.replace(def);
        // Phase 50 Ã‚Â§3.4: an extension method whose receiver pattern is an
        // interface sees the pattern's arguments as the receiver's own.
        let enclosing_iface = self.current_iface_receiver.take();
        let iface_ctx: Option<(DefId, Vec<TyId>)> = self
            .tables
            .method_extension
            .get(&def)
            .copied()
            .and_then(|ext| {
                let block = self.tables.extensions.get(&ext)?;
                match self
                    .cx
                    .kind(self.cx.resolve(block.receiver_pattern))
                    .clone()
                {
                    TyKind::Interface(iface, _) => Some((iface, block.receiver_args.clone())),
                    _ => None,
                }
            });
        self.current_iface_receiver = iface_ctx;
        if method.is_trusted {
            self.trusted_depth += 1;
        }
        let enclosing_receiver = self.receiver_ctx.take();
        if !method.params.first().is_none_or(|p| p.path.is_empty()) {
            if let (Some(self_def), Some(first)) =
                (param_defs.first().copied(), method.params.first())
            {
                self.receiver_ctx = Some(ReceiverCtx {
                    self_def,
                    names: first.path.clone(),
                });
            }
        }
        self.check_block(body);
        self.receiver_ctx = enclosing_receiver;
        if method.is_trusted {
            self.trusted_depth -= 1;
        }
        self.check_body_returns(body, logical_ret);
        self.current_iface_receiver = enclosing_iface;
        self.loop_depth = enclosing_loops;
        self.parallel_for_base = enclosing_pf;
        self.ret_stack.pop();
        self.current_callable = enclosing;
        for def in param_defs {
            self.local_types.remove(&def);
        }
    }

    fn check_fn(&mut self, decl: &FnDecl) {
        let Some(def) = self.res.def_of(decl.id) else {
            return;
        };
        // A bodyless `extern(ABI)` import has no body to check (Phase 49 Ã‚Â§2.2);
        // its signature was validated by `validate_ffi`.
        if !decl.has_body {
            return;
        }
        let Some(sig) = self.tables.fn_sigs.get(&def).cloned() else {
            return;
        };
        let param_defs = self
            .tables
            .fn_param_defs
            .get(&def)
            .cloned()
            .unwrap_or_default();
        for (pdef, ty) in param_defs.iter().zip(sig.params.iter()) {
            self.local_types.insert(*pdef, *ty);
        }
        let logical_ret = self
            .tables
            .async_outputs
            .get(&def)
            .copied()
            .unwrap_or(sig.ret);
        self.ret_stack.push(logical_ret);
        let enclosing_loops = std::mem::replace(&mut self.loop_depth, 0);
        let enclosing_pf = self.parallel_for_base.take();
        let enclosing = self.current_callable.replace(def);
        if decl.is_trusted {
            self.trusted_depth += 1;
        }
        self.check_block(&decl.body);
        if decl.is_trusted {
            self.trusted_depth -= 1;
        }
        self.check_body_returns(&decl.body, logical_ret);
        self.loop_depth = enclosing_loops;
        self.parallel_for_base = enclosing_pf;
        self.ret_stack.pop();
        self.current_callable = enclosing;
        for def in param_defs {
            self.local_types.remove(&def);
        }
    }

    fn check_block(&mut self, block: &Block) -> TyId {
        self.check_block_in(block, false)
    }

    /// Check a loop body with the loop context entered, so a `break`/`continue`
    /// inside it is valid (Phase 03 Ã‚Â§5.4, **E0312**).
    fn check_loop_body(&mut self, block: &Block) {
        self.loop_depth += 1;
        self.check_block(block);
        self.loop_depth -= 1;
    }

    /// Check a block, declaring whether it *is* a `parallel` region's own statement
    /// list. Only there is `join;` a phase boundary (design Ã‚Â§24: it must be a
    /// statically unambiguous statement directly associated with the region); every
    /// nested block clears the flag, which is what makes a conditional or divergent
    /// boundary **E4708**.
    fn check_block_in(&mut self, block: &Block, join_ok: bool) -> TyId {
        let saved = std::mem::replace(&mut self.join_ok, join_ok);
        self.refinements.push(HashMap::new());
        let mut last = self.cx.unit();
        // **E0501** (Phase 05 Ã‚Â§7, WARNING): the first statement after one that cannot
        // fall through is unreachable. Reported once per block, at that statement.
        let mut preceded_by_divergence = false;
        let mut unreachable_reported = false;
        for (i, stmt) in block.stmts.iter().enumerate() {
            if preceded_by_divergence && !unreachable_reported {
                unreachable_reported = true;
                self.errors.push(
                    Diagnostic::warning("E0501", "unreachable code")
                        .with_primary(stmt.span, "this statement follows one that never completes"),
                );
            }
            if i + 1 == block.stmts.len() {
                if let StmtKind::Expr(expr) = &stmt.kind {
                    last = self.check_expr(expr);
                    continue;
                }
            }
            // A statement that already reported an error (a non-exhaustive `match`, a
            // `break` outside a loop) does not count as diverging: its control flow is
            // not established, so a warning would claim more than the checker knows.
            let errors_before = self.errors.len();
            self.check_stmt(stmt);
            let erroneous = self.errors[errors_before..]
                .iter()
                .any(|d| d.level == diag::Level::Error);
            preceded_by_divergence =
                preceded_by_divergence || (!erroneous && self.stmt_diverges(stmt));
        }
        self.refinements.pop();
        self.join_ok = saved;
        last
    }

    /// Phase 54 Ã‚Â§2.6 item 1: an array literal checked against an `[T; N]` target is
    /// retyped to that fixed array (the literal's default type is a slice); its
    /// element count must equal `N` (**E5404**). Any other target keeps the
    /// literal's slice type (the transitional behavior, spec 54-B2 / Ã‚Â§2.1 item 2).
    fn retarget_array_literal(&mut self, e: &Expr, actual: TyId, expected: TyId) -> TyId {
        let ExprKind::Array(elems) = &e.kind else {
            return actual;
        };
        let resolved = self.cx.resolve(expected);
        let TyKind::Array(t, n) = self.cx.kind(resolved).clone() else {
            return actual;
        };
        if let Some(n) = crate::const_generic::as_usize(&n) {
            if elems.len() as i64 != n {
                self.errors.push(
                    Diagnostic::error(
                        "E5404",
                        format!(
                            "an array literal has {} element(s) but the target needs {n}",
                            elems.len()
                        ),
                    )
                    .with_primary(e.span, "wrong element count"),
                );
            }
        }
        let arr = self.cx.mk(TyKind::Array(t, n));
        self.types.insert(e.id, arr);
        // Phase 54 Ã‚Â§2.6: an element that is itself an array literal takes the
        // element type `T`, so a nested `[[T; N]; M]` literal builds aggregates all
        // the way down (the inner literal would otherwise stay a slice).
        for elem in elems {
            if matches!(&elem.kind, ExprKind::Array(_)) {
                let elem_actual = self
                    .types
                    .get(&elem.id)
                    .copied()
                    .unwrap_or_else(|| self.cx.error());
                self.retarget_array_literal(elem, elem_actual, t);
            }
        }
        arr
    }

    /// Phase 54 Ã‚Â§2.7 item 2 / rev 5 (**E5408**): a *consuming* use of a
    /// non-`Copyable` element through an index is rejected Ã¢â‚¬â€ whatever the index,
    /// until the element index is a first-class partial-move sub-place. A
    /// `read`/`write` binding borrows the element instead and stays legal.
    /// Whether a value of type `ty` owns storage that the drop elaboration releases
    /// (Phase 16): the decision for E5408 (Phase 54 Ã‚Â§2.7 item 2). `needs_drop_of` is
    /// the drop predicate, but it also reports a slice and a closure as needing drop.
    /// A slice is a non-owning view (Phase 54 Ã‚Â§1), and a closure value is copied as a
    /// bitwise handle, so neither is treated as owning here. A slice nested in an
    /// aggregate is still reported through `needs_drop_of`; that residual is recorded
    /// in the gap ledger.
    fn element_owns_storage(&self, ty: TyId) -> bool {
        let resolved = self.cx.resolve(ty);
        if matches!(self.cx.kind(resolved), TyKind::Slice(_) | TyKind::Func(_)) {
            return false;
        }
        needs_drop_of(&self.cx, &self.tables, &self.struct_instances, ty)
    }

    fn reject_consuming_element_move(&mut self, value: &Expr, span: Span) {
        // `move(a[K])` consumes the element just as a bare `a[K]` does in a consuming
        // context, so the wrapper is looked through (Phase 54 Ã‚Â§2.7 item 2).
        let value = match &value.kind {
            ExprKind::Move(inner) => inner.as_ref(),
            _ => value,
        };
        let ExprKind::Index { index, .. } = &value.kind else {
            return;
        };
        // A range index (`x[a..b]`) yields a view of several elements, not one element
        // moved out of the array, so it is not an element move (Phase 54 Ã‚Â§2.7 item 2).
        if matches!(index.kind, ExprKind::Range { .. }) {
            return;
        }
        let ty = self
            .types
            .get(&value.id)
            .copied()
            .unwrap_or_else(|| self.cx.error());
        // An unresolved or still-generic element is not decidable here; leave it
        // to the ownership/monomorphization side rather than over-reject.
        if matches!(
            self.cx.kind(self.cx.resolve(ty)).clone(),
            TyKind::Awaited(_)
                | TyKind::Infer(_)
                | TyKind::Unknown
                | TyKind::Error
                | TyKind::Param(_)
        ) {
            return;
        }
        // Phase 54 Ã‚Â§2.7 item 2 (E5408): a consuming element move is allowed only for an
        // element that is `Copyable` and has no drop glue. `type_copyable_of` alone calls
        // `string` copyable, but a string owns storage that the drop elaboration (Phase 16)
        // releases, so `let s = a[i]` on a `[string]` must be refused. The drop test is
        // added, not substituted: a class handle is not `Copyable` and must stay refused.
        if type_copyable_of(&self.cx, &self.tables, &self.struct_instances, ty)
            && !self.element_owns_storage(ty)
        {
            return;
        }
        self.errors.push(
            Diagnostic::error(
                "E5408",
                "a non-`Copyable` element cannot be moved out of an index; bind it with \
                 `read`/`write` access, or move the whole array",
            )
            .with_primary(span, "consuming element move"),
        );
    }

    /// Phase 40 P40.4.10 / design `address-pinning-relocation.md` Ã‚Â§13: once a
    /// `@fixed_address` value is `Live`, its address never changes, so **every**
    /// form that consumes it is **E4010** Ã¢â‚¬â€ not only the explicit `move(...)`.
    ///
    /// `e` is consumed by its position (a `let` initializer, an argument to a
    /// `move` parameter, a `return` operand, or an aggregate element). A *place*
    /// (`n`, `n.f`, `a[i]`) names a live instance and would be moved from its
    /// address. A direct construction (`T(...)`, `T { ... }`) and every other
    /// fresh value are built at the destination (design Ã‚Â§5/Ã‚Â§6) and are not
    /// moves, so they stay accepted.
    fn reject_fixed_address_move(&mut self, e: &Expr, ty: TyId) {
        if !matches!(
            e.kind,
            ExprKind::Path(_) | ExprKind::Field { .. } | ExprKind::Index { .. }
        ) {
            return;
        }
        if type_properties_of(&self.cx, &self.tables, &self.struct_instances, ty).fixed_address {
            self.errors.push(
                Diagnostic::error("E4010", "a live `@fixed_address` value cannot be moved")
                    .with_primary(e.span, "fixed-address value moved from its address"),
            );
        }
    }

    /// Phase 40 P40.4.10: a `move self` receiver consumes the receiver exactly as
    /// an argument to a `move` parameter does. Once a `@fixed_address` value is
    /// Live its address never changes (design `address-pinning-relocation.md`
    /// Ã‚Â§13), and the rule does not distinguish a receiver from an argument, so
    /// the same E4010 obligation applies. `read self`/`write self` borrow and are
    /// untouched; a non-fixed receiver keeps its E0801-on-use semantics.
    fn reject_fixed_address_receiver(&mut self, demand: Option<Access>, base: &Expr, ty: TyId) {
        if matches!(demand, Some(Access::Move)) {
            self.reject_fixed_address_move(base, ty);
        }
    }

    fn check_stmt(&mut self, stmt: &Stmt) {
        let structural = matches!(
            stmt.kind,
            StmtKind::When { .. }
                | StmtKind::ForType { .. }
                | StmtKind::ForField { .. }
                | StmtKind::ForItem { .. }
        );
        if structural {
            self.structural_depth += 1;
        }
        self.check_stmt_kind(stmt);
        if structural {
            self.structural_depth -= 1;
        }
    }

    /// The enum a `value is Enum.Variant` target names (A03-20): the resolver bound
    /// the two-segment path to the enum, and the second segment is its variant.
    fn variant_test_target(&self, ty: &TypeRef) -> Option<DefId> {
        let TypeRefKind::Path { segments } = &ty.kind else {
            return None;
        };
        if segments.len() != 2 {
            return None;
        }
        self.res
            .def_of(ty.id)
            .filter(|def| self.defs.get(*def).kind == DefKind::Enum)
    }

    /// `value is Enum.Variant` (Phase 03 section 5.7, A03-20): the tag test. The
    /// scrutinee must be that enum; another enum is never it, and a name that is
    /// not one of the enum's variants is an error.
    fn check_variant_test(
        &mut self,
        id: NodeId,
        scrutinee: &Expr,
        scrut_ty: TyId,
        ty: &TypeRef,
        enum_def: DefId,
        name: &str,
    ) -> TyId {
        let name_sym = Symbol::from(name);
        let Some(variant) = find_enum_variant(self.defs, &self.tables, enum_def, &name_sym) else {
            self.errors.push(
                Diagnostic::error(
                    "E0202",
                    format!(
                        "enum `{}` has no variant `{name}`",
                        self.defs.get(enum_def).name
                    ),
                )
                .with_primary(ty.span, "not a variant of this enum"),
            );
            return self.cx.bool();
        };
        // The variant name is an exact use of its declaration (LSP F3a): the
        // `Enum.Variant` form names it in the second segment, the leading-dot
        // `is .Variant` form in the only one.
        let variant_span = match &ty.kind {
            TypeRefKind::Path { segments } => segments.last().map(|segment| segment.span),
            _ => None,
        }
        .unwrap_or(ty.span);
        self.field_accesses.push(resolve::UseSite {
            def: variant,
            node: id,
            span: variant_span,
            exact: true,
            kind: resolve::UseKind::Variant,
            via_alias: false,
        });
        let s = self.cx.resolve(scrut_ty);
        match self.cx.kind(s).clone() {
            TyKind::Enum(sdef, _) if sdef == enum_def => {
                self.types.insert(ty.id, s);
                self.is_variant.insert(id, variant);
            }
            TyKind::Enum(..) => {
                let enum_ty = self.ty_of_def(enum_def);
                self.types.insert(ty.id, enum_ty);
                self.is_static.insert(id, false);
            }
            TyKind::Unknown | TyKind::Infer(_) | TyKind::Error | TyKind::Never => {}
            _ => {
                self.errors.push(
                    Diagnostic::error(
                        "E0301",
                        format!(
                            "`is {}.{name}` requires an enum scrutinee, but this is `{}`",
                            self.defs.get(enum_def).name,
                            self.cx.display(s)
                        ),
                    )
                    .with_primary(scrutinee.span, "not an enum value"),
                );
            }
        }
        self.cx.bool()
    }

    fn narrowing_from_cond(&mut self, cond: &Expr) -> HashMap<DefId, TyId> {
        let mut map = HashMap::new();
        if let ExprKind::Is { scrutinee, ty } = &cond.kind {
            if self.variant_test_target(ty).is_some() || expr::dotted_variant(ty).is_some() {
                return map;
            }
            if let ExprKind::Path(_) = &scrutinee.kind {
                if let Some(def) = self.res.def_of(scrutinee.id) {
                    let target = self.lower_type(ty);
                    map.insert(def, target);
                }
            }
        }
        map
    }

    /// The canonical extraction target of `ty` when it is a user enum with an
    /// `@extraction_target` (phase-46 rev 13); `None` otherwise.
    fn extraction_target_of(&self, ty: TyId) -> Option<DefId> {
        match self.cx.kind(self.cx.resolve(ty)) {
            TyKind::Enum(def, _) => self.tables.enum_extraction_target.get(def).copied(),
            _ => None,
        }
    }

    /// The declared payload types of `variant`, with the enum's generic
    /// arguments of `scrut_ty` substituted (phase-46 rev 13; factored from the
    /// enum-pattern arm). Falls back to the declared types when `scrut_ty` is
    /// not an enum instance.
    fn enum_variant_payload_subst(&mut self, scrut_ty: TyId, variant: DefId) -> Vec<TyId> {
        let declared = self
            .tables
            .variant_tys
            .get(&variant)
            .cloned()
            .unwrap_or_default();
        let resolved = self.cx.resolve(scrut_ty);
        match self.cx.kind(resolved).clone() {
            TyKind::Enum(..) => {
                let map = self.decl_param_map(resolved);
                let constants = self.decl_const_map(resolved);
                declared
                    .iter()
                    .map(|t| self.substitute_const(*t, &map, &constants))
                    .collect()
            }
            _ => declared,
        }
    }

    /// Phase 46 rev 13: enforces the rejection obligation for a conditional
    /// pattern `P` over a user enum `T`. Coverage is over the outer domain only
    /// (Ã‚Â§5.5): `R(P) = D(T) \ M(P)`. When `R(P)` intersects `H(T)` (the
    /// `@must_handle` variants) an `if (let Ã¢â‚¬Â¦)` needs a final explicit
    /// rejection path (**E4603**) and a `while (let Ã¢â‚¬Â¦)` is rejected outright
    /// (**E4607**). Enums with no `@must_handle` variant, and patterns that
    /// match the whole domain (an irrefutable/whole-value binding) or are not
    /// applicable to the enum, impose no obligation.
    fn check_rejection_obligation(
        &mut self,
        pat: &Pat,
        scrut_ty: TyId,
        els: Option<&Stmt>,
        span: Span,
        is_while: bool,
    ) {
        let resolved = self.cx.resolve(scrut_ty);
        let TyKind::Enum(def, _) = self.cx.kind(resolved).clone() else {
            return;
        };
        let Some(variants) = self.tables.enum_variants.get(&def).cloned() else {
            return;
        };
        if !variants
            .iter()
            .any(|v| self.tables.must_handle_variants.contains(v))
        {
            return;
        }
        // `None` means the whole domain is matched (an irrefutable pattern, or
        // a shape not applicable to the enum that checking already diagnosed);
        // no rejection obligation arises.
        let Some(matched) = self.conditional_matched(pat, def) else {
            return;
        };
        let rejected: Vec<Symbol> = variants
            .iter()
            .filter(|v| !matched.contains(v) && self.tables.must_handle_variants.contains(v))
            .map(|v| self.defs.get(*v).name.clone())
            .collect();
        if rejected.is_empty() {
            return;
        }
        let names = rejected
            .iter()
            .map(|n| format!("`{n}`"))
            .collect::<Vec<_>>()
            .join(", ");
        if is_while {
            self.errors.push(
                Diagnostic::error(
                    "E4607",
                    format!(
                        "this `while (let Ã¢â‚¬Â¦)` may terminate through the \
                         `@must_handle` variant(s) {names}"
                    ),
                )
                .with_primary(span, "use `loop` with `match` to handle every rejection")
                .with_note(Diagnostic::note(
                    "a `while (let Ã¢â‚¬Â¦)` shorthand permits no rejected `@must_handle` value",
                )),
            );
        } else if !Self::has_rejection_path(els) {
            self.errors.push(
                Diagnostic::error(
                    "E4603",
                    format!(
                        "this conditional extraction may reject with the \
                         `@must_handle` variant(s) {names}"
                    ),
                )
                .with_primary(span, "add an explicit rejection path (`else { Ã¢â‚¬Â¦ }`)")
                .with_note(Diagnostic::note(
                    "`else {}` acknowledges the rejected value without using its payload",
                )),
            );
        }
    }

    /// The outer-domain variant set matched by a conditional pattern `P`
    /// (phase-46 rev 13): `None` when `P` matches every value (an irrefutable
    /// `_`/bare binding, or a shape not applicable to the enum), otherwise the
    /// union of the variant alternatives. Nested payload shapes never change
    /// which outer variants are matched.
    fn conditional_matched(&self, pat: &Pat, enum_def: DefId) -> Option<HashSet<DefId>> {
        match &pat.kind {
            PatKind::Wild => None,
            PatKind::Binding { .. } => self
                .tables
                .pattern_extraction
                .get(&pat.id)
                .map(|v| HashSet::from([*v])),
            PatKind::Enum { path, .. } => {
                find_enum_variant(self.defs, &self.tables, enum_def, path)
                    .map(|v| HashSet::from([v]))
            }
            PatKind::Or(alts) => {
                let mut set = HashSet::new();
                for alt in alts {
                    let s = self.conditional_matched(alt, enum_def)?;
                    set.extend(s);
                }
                Some(set)
            }
            _ => None,
        }
    }

    /// True when an `if (let Ã¢â‚¬Â¦)`'s `else` chain ends in a final explicit
    /// rejection path (phase-46 rev 13): a non-conditional `else` block. A bare
    /// `else if (let Ã¢â‚¬Â¦)` / `else if (Ã¢â‚¬Â¦)` does not (its own `els` is followed).
    fn has_rejection_path(els: Option<&Stmt>) -> bool {
        match els {
            None => false,
            Some(s) => match &s.kind {
                StmtKind::If { els, .. } | StmtKind::IfLet { els, .. } => {
                    Self::has_rejection_path(els.as_deref())
                }
                _ => true,
            },
        }
    }

    /// Type-checks a literal pattern (phase-46 rev 15). The literal's natural
    /// type unifies with the scrutinee (E0301 otherwise); an integer literal is
    /// range-checked against a concrete integer scrutinee (E0314). A `string`
    /// literal pattern is rejected with **E4613** because the language has no
    /// constant equality for `string` (its `==` is an integer/float compare),
    /// so the test could not be lowered.
    fn check_pattern_literal(&mut self, lit: &Literal, scrut_ty: TyId, span: Span) {
        if matches!(lit, Literal::Str(_)) {
            self.errors.push(
                Diagnostic::error(
                    "E4613",
                    "a `string` literal pattern has no constant-equality \
                     lowering",
                )
                .with_primary(span, "use an explicit comparison instead"),
            );
            return;
        }
        if let Literal::Int { raw, base } = lit {
            let resolved = self.cx.resolve(scrut_ty);
            if matches!(self.cx.kind(resolved), TyKind::Int(_) | TyKind::Uint(_)) {
                self.validate_integer_literal(raw, *base, scrut_ty, false, span);
            }
        }
        let lit_ty = self.check_literal(lit);
        self.expect_coerce(lit_ty, scrut_ty, span);
    }

    /// Range pattern `lo..hi` / `lo..=hi` (phase-46 rev 19). The scrutinee must
    /// be an integer (E0301 via unification, as for a literal); each bound is
    /// range-checked against a concrete integer scrutinee (E0314). An empty
    /// range (`lo >= hi`, or `lo > hi` for `..=`) is also E0314: the spec
    /// reserves no dedicated code for it.
    fn check_pattern_range(
        &mut self,
        lo: &PatBound,
        hi: &PatBound,
        inclusive: bool,
        scrut_ty: TyId,
        span: Span,
    ) {
        let resolved = self.cx.resolve(scrut_ty);
        if matches!(self.cx.kind(resolved), TyKind::Int(_) | TyKind::Uint(_)) {
            self.validate_integer_literal(&lo.raw, lo.base, scrut_ty, lo.negative, span);
            self.validate_integer_literal(&hi.raw, hi.base, scrut_ty, hi.negative, span);
        }
        let lit_ty = self.cx.fresh_int();
        self.expect_coerce(lit_ty, scrut_ty, span);
        let bound_value = |b: &PatBound| {
            integer_literal_magnitude(&b.raw, b.base).map(|m| {
                if b.negative {
                    -(m as i128)
                } else {
                    m as i128
                }
            })
        };
        if let (Some(a), Some(b)) = (bound_value(lo), bound_value(hi)) {
            let empty = if inclusive { a > b } else { a >= b };
            if empty {
                self.errors.push(
                    Diagnostic::error("E0314", "range pattern is empty")
                        .with_primary(span, "the lower bound must be below the upper bound"),
                );
            }
        }
    }

    /// **E4601** (phase-46 Ã‚Â§7, rev 15): "ambiguous-looking variant name". A bare
    /// binding at the *root* of a `match` arm or a conditional pattern whose
    /// name exactly matches a variant of the scrutinee user enum is almost
    /// certainly a variant test written without the leading `.` (e.g.
    /// `if (let Rejected = decision)`). The binding still binds Ã¢â‚¬â€ a bare
    /// identifier is never variant selection (Ã‚Â§6 invariant 7) Ã¢â‚¬â€ so this is a
    /// targeted error, not a rewrite of the pattern. The trigger is deliberately
    /// narrow: only the pattern root (and the alternatives of a root or-pattern)
    /// is inspected, so ordinary payload bindings never fire.
    fn check_ambiguous_variant_binding(&mut self, pat: &Pat, scrut_ty: TyId) {
        let resolved = self.cx.resolve(scrut_ty);
        let kind = self.cx.kind(resolved).clone();
        // S23 (Phase 46 rev 26): `T?` is compiler-known, so its payload
        // constructor `some` is not in `enum_variants`; a root binding named
        // `some` is the same ambiguous-looking form the enum rule rejects.
        if matches!(kind, TyKind::Optional(_)) {
            let mut hits: Vec<(Symbol, Span)> = Vec::new();
            Self::collect_root_binding_names(pat, &mut hits);
            for (name, span) in hits {
                if name.as_ref() != "some" {
                    continue;
                }
                self.errors.push(
                    Diagnostic::error(
                        "E4601",
                        "`some` is a binding, but it is also the optional payload constructor",
                    )
                    .with_primary(span, "this binds the value, not the payload")
                    .with_note(Diagnostic::note(
                        "write `if (let v = o)` to bind the payload, or `some(v)` to test it in a `match`",
                    )),
                );
            }
            return;
        }
        let TyKind::Enum(def, _) = kind else {
            return;
        };
        let Some(variants) = self.tables.enum_variants.get(&def).cloned() else {
            return;
        };
        let mut hits: Vec<(Symbol, Span)> = Vec::new();
        Self::collect_root_binding_names(pat, &mut hits);
        for (name, span) in hits {
            if variants.iter().any(|v| self.defs.get(*v).name == name) {
                self.errors.push(
                    Diagnostic::error(
                        "E4601",
                        format!(
                            "`{name}` is a binding, but this enum has a variant \
                             named `{name}`"
                        ),
                    )
                    .with_primary(span, "this binds the whole value, not the variant")
                    .with_note(Diagnostic::note(format!(
                        "to test enum variant `{name}`, write `.{name}`"
                    ))),
                );
            }
        }
    }

    /// The bare binding names at the root of `pat`, recursing through a root
    /// or-pattern's alternatives (phase-46 rev 15, E4601). Nested bindings are
    /// deliberately excluded.
    fn collect_root_binding_names(pat: &Pat, out: &mut Vec<(Symbol, Span)>) {
        match &pat.kind {
            PatKind::Binding { name, .. } => out.push((name.clone(), pat.span)),
            PatKind::Or(alts) => {
                for alt in alts {
                    Self::collect_root_binding_names(alt, out);
                }
            }
            _ => {}
        }
    }

    /// Types the residual path of `try operand else residual` (Phase 3 Ã‚Â§5.4).
    /// `success` is the extracted payload type (the whole expression's type);
    /// `err_ty` is the `Result` error payload (absent for `T?`); `is_result`
    /// distinguishes the two target kinds; `valid` is false when the operand
    /// already failed E0307 (suppressing cascading residual diagnostics).
    fn check_try_residual(
        &mut self,
        residual: &ElseResidual,
        success: TyId,
        err_ty: Option<TyId>,
        is_result: bool,
        valid: bool,
        span: Span,
    ) -> TyId {
        match residual {
            ElseResidual::Return => {
                if self.parallel_for_base.is_some() {
                    // Phase 47 increment H0 (E4719): the residual form is a function `return`, and
                    // the body of a `parallel for` is outlined, so the error was swallowed and the
                    // iteration silently ended. Increment H1 gives it the meaning "this iteration
                    // fails with the residual error".
                    self.errors.push(
                        Diagnostic::error(
                            "E4719",
                            "`try ... else return` is not allowed in the body of a `parallel for` yet",
                        )
                        .with_primary(span, "the residual would be lost: the body is outlined")
                        .with_note(Diagnostic::note(
                            "a failure is reported by using the `parallel for` as a value, with the residual directly in the loop body (Phase 47 increment H1)",
                        )),
                    );
                }
                if valid {
                    self.check_try_else_return(err_ty, is_result, span);
                }
                success
            }
            ElseResidual::Bind {
                id,
                name_span,
                body,
                ..
            } => {
                let err = match err_ty {
                    Some(err) => err,
                    None => {
                        if valid {
                            self.errors.push(
                                Diagnostic::error(
                                    "E0316",
                                    "`T?` has no residual payload to bind; `none` carries no \
                                     error value",
                                )
                                .with_primary(
                                    *name_span,
                                    "binding a residual payload for an optional",
                                ),
                            );
                        }
                        self.cx.error()
                    }
                };
                if let Some(def) = self.res.def_of(*id) {
                    self.local_types.insert(def, err);
                }
                self.refinements.push(HashMap::new());
                let body_ty = self.check_block(body);
                self.refinements.pop();
                if !self.block_diverges(body) {
                    self.expect(body_ty, success, span);
                }
                success
            }
            ElseResidual::Fallback(expr) => {
                let fallback_ty = self.check_expr(expr);
                if !self.expr_diverges(expr) {
                    self.expect(fallback_ty, success, span);
                }
                success
            }
        }
    }

    /// `else return` propagates the residual unchanged. For `Result<T,E>` the
    /// residual error `E` must be compatible with the enclosing return type's
    /// error (otherwise **E0317**, suggesting `Result.map_error`); for `T?` the
    /// enclosing return type must be optional (otherwise **E0301**).
    fn check_try_else_return(&mut self, err_ty: Option<TyId>, is_result: bool, span: Span) {
        let Some(ret) = self.ret_stack.last().copied() else {
            return;
        };
        if is_result {
            let err = err_ty.unwrap_or_else(|| self.cx.error());
            let compatible = match self.cx.kind(self.cx.resolve(ret)).clone() {
                TyKind::Result(_, ret_err) => self.cx.unify(err, ret_err),
                _ => false,
            };
            if !compatible {
                self.errors.push(
                    Diagnostic::error(
                        "E0317",
                        "the residual error type is incompatible with the enclosing return \
                         type; convert it explicitly with `Result.map_error`",
                    )
                    .with_primary(span, "incompatible residual error type"),
                );
            }
        } else {
            let optional = matches!(
                self.cx.kind(self.cx.resolve(ret)).clone(),
                TyKind::Optional(_)
            );
            if !optional {
                self.errors.push(
                    Diagnostic::error(
                        "E0301",
                        "`else return` propagates `none`, but the enclosing function does not \
                         return an optional",
                    )
                    .with_primary(
                        span,
                        format!("cannot propagate to `{}`", self.cx.display(ret)),
                    ),
                );
            }
        }
    }

    /// Divergence (`return`/`break`/`continue` on every path) for a block. A
    /// diverging residual needs no value unified with the success type, and a
    /// value-returning function body that does **not** diverge is **E0502**
    /// (Phase 05 Ã‚Â§7: "missing return on some path").
    ///
    /// The analysis is conservative in the direction that keeps E0502 free of
    /// false positives: it answers `true` only for a construct that cannot reach
    /// the block's end. A `match` counts as exhaustive when every arm diverges,
    /// so a non-exhaustive all-diverging `match` is a false *negative*, never a
    /// false positive.
    fn block_diverges(&self, block: &Block) -> bool {
        block
            .stmts
            .last()
            .map(|s| self.stmt_diverges(s))
            .unwrap_or(false)
    }

    fn stmt_diverges(&self, stmt: &Stmt) -> bool {
        match &stmt.kind {
            StmtKind::Return(_) | StmtKind::Break | StmtKind::Continue => true,
            StmtKind::Expr(expr) => self.expr_diverges(expr),
            StmtKind::If { then, els, .. } | StmtKind::IfLet { then, els, .. } => {
                self.block_diverges(then)
                    && els
                        .as_deref()
                        .map(|s| self.stmt_diverges(s))
                        .unwrap_or(false)
            }
            // An exhaustive `match` whose every arm diverges cannot fall through.
            StmtKind::Match { arms, .. } => {
                !arms.is_empty() && arms.iter().all(|arm| self.block_diverges(&arm.body))
            }
            // `when` is exhaustive only with a final `else`.
            StmtKind::When { arms, else_block } => {
                arms.iter().all(|(_, body)| self.block_diverges(body))
                    && else_block
                        .as_ref()
                        .map(|b| self.block_diverges(b))
                        .unwrap_or(false)
            }
            // `while (true) { Ã¢â‚¬Â¦ }` diverges the same way.
            StmtKind::While { cond, body } => {
                Self::is_true_literal(cond) && !Self::block_has_break(body)
            }
            // A plain scope (and the v1-sequential `parallel` region) shares the
            // enclosing block's reachability.
            StmtKind::Region { body }
            | StmtKind::Concurrent { body }
            | StmtKind::Parallel { body, .. }
            | StmtKind::ForType { body, .. }
            | StmtKind::ForField { body, .. } => self.block_diverges(body),
            StmtKind::ForItem { body, .. } => self.block_diverges(body),
            _ => false,
        }
    }

    fn expr_diverges(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Block(block) => self.block_diverges(block),
            ExprKind::If { then, els, .. } => {
                self.block_diverges(then)
                    && els
                        .as_deref()
                        .map(|e| self.expr_diverges(e))
                        .unwrap_or(false)
            }
            // A `Never`-typed tail leaves the block (`panic`, a diverging helper,
            // `try Ã¢â‚¬Â¦ else return`).
            _ => matches!(
                self.types.get(&expr.id).map(|ty| self.cx.resolve(*ty)),
                Some(resolved) if matches!(self.cx.kind(resolved), TyKind::Never)
            ),
        }
    }

    /// `while (true)`: the condition is the literal `true`.
    fn is_true_literal(expr: &Expr) -> bool {
        matches!(&expr.kind, ExprKind::Literal(ast::Literal::Bool(true)))
    }

    /// Does this block contain a `break` that targets the loop the block *is*
    /// (not one captured by a nested loop)?
    fn block_has_break(block: &Block) -> bool {
        block.stmts.iter().any(Self::stmt_has_break)
    }

    fn stmt_has_break(stmt: &Stmt) -> bool {
        match &stmt.kind {
            StmtKind::Break => true,
            StmtKind::If { then, els, .. } | StmtKind::IfLet { then, els, .. } => {
                Self::block_has_break(then)
                    || els.as_deref().map(Self::stmt_has_break).unwrap_or(false)
            }
            StmtKind::Match { arms, .. } => arms.iter().any(|arm| Self::block_has_break(&arm.body)),
            StmtKind::When { arms, else_block } => {
                arms.iter().any(|(_, body)| Self::block_has_break(body))
                    || else_block
                        .as_ref()
                        .map(Self::block_has_break)
                        .unwrap_or(false)
            }
            StmtKind::Region { body }
            | StmtKind::Concurrent { body }
            | StmtKind::Parallel { body, .. } => Self::block_has_break(body),
            StmtKind::Expr(expr) => Self::expr_has_break(expr),
            // A nested `loop`/`while`/`for` captures its own `break`s.
            _ => false,
        }
    }

    fn expr_has_break(expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Block(block) => Self::block_has_break(block),
            ExprKind::If { then, els, .. } => {
                Self::block_has_break(then)
                    || els.as_deref().map(Self::expr_has_break).unwrap_or(false)
            }
            _ => false,
        }
    }

    /// A **known concrete** type that has no variants at all Ã¢â‚¬â€ the scrutinee of a
    /// variant pattern that cannot match it (Phase 02 Ã‚Â§7 **E0208**). A symbolic
    /// scrutinee (`Infer`/`Unknown`/`Param`/`Error`), `Never` (bottom), and the
    /// variant-carrying shapes (`Enum`/`Optional`/`Result`) are excluded, so an
    /// undecided shape keeps the lenient behavior.
    fn has_no_variants(kind: &TyKind) -> bool {
        matches!(
            kind,
            TyKind::Bool
                | TyKind::Int(_)
                | TyKind::Uint(_)
                | TyKind::Float(_)
                | TyKind::Char
                | TyKind::Str
                | TyKind::Unit
                | TyKind::Tuple(_)
                | TyKind::Array(..)
                | TyKind::Slice(_)
                | TyKind::OwnedSlice(_)
                | TyKind::Vector(..)
                | TyKind::Matrix(..)
                | TyKind::Simd(..)
                | TyKind::Mask(_)
                | TyKind::Struct(..)
                | TyKind::Class(..)
                | TyKind::Interface(..)
                | TyKind::Distinct(_)
                | TyKind::TypeSet(_)
                | TyKind::Ptr(_)
                | TyKind::NonNull(_)
                | TyKind::Pinned(_)
                | TyKind::AlignedPtr(..)
                | TyKind::Func(_)
                | TyKind::Range(..)
                | TyKind::RangeTo(..)
                | TyKind::RangeFrom(_)
                | TyKind::RangeFull
                | TyKind::RawColumn(_)
                | TyKind::PackElement(..)
                | TyKind::PackTuple { .. }
        )
    }

    /// `check_pattern` for a conditional-extraction pattern: every binding it introduces is
    /// a `read` binding, so it is not assignable (phase 03 Ã‚Â§5.5b, rev 27, A09-11).
    fn check_pattern_read(
        &mut self,
        pat: &Pat,
        scrut_ty: TyId,
        positive: bool,
        source: Option<&Expr>,
        conditional_root: bool,
    ) {
        let outer = std::mem::replace(&mut self.pattern_binds_read, true);
        self.check_pattern(pat, scrut_ty, positive, source, conditional_root);
        self.pattern_binds_read = outer;
    }

    fn check_pattern(
        &mut self,
        pat: &Pat,
        scrut_ty: TyId,
        positive: bool,
        source: Option<&Expr>,
        conditional_root: bool,
    ) {
        match &pat.kind {
            PatKind::Wild | PatKind::None => {}
            PatKind::Literal(lit) => {
                // Phase 46 rev 15: a literal pattern is an explicit constant
                // test. The literal unifies with the scrutinee (E0301), and an
                // integer literal is range-checked against a concrete integer
                // scrutinee (E0314). A `string` literal has no constant
                // equality lowering (E4613).
                self.check_pattern_literal(lit, scrut_ty, pat.span);
            }
            PatKind::Range { lo, hi, inclusive } => {
                self.check_pattern_range(lo, hi, *inclusive, scrut_ty, pat.span);
            }
            PatKind::Binding { .. } => {
                self.check_binding_pattern(pat, scrut_ty, positive, source, conditional_root)
            }
            PatKind::Result { is_ok, sub } => {
                let resolved = self.cx.resolve(scrut_ty);
                let bound = if let TyKind::Result(ok, err) = self.cx.kind(resolved).clone() {
                    if *is_ok {
                        ok
                    } else {
                        err
                    }
                } else {
                    self.cx.unknown()
                };
                // Record the payload for the sub-pattern, the rule the `some` arm
                // follows: the binding path's fallback peels an *optional* scrutinee
                // (the conditional-extraction rule), which would bind `T` for an
                // `Ok(v)` whose payload is itself a `T?`.
                self.tables.pattern_payload_tys.insert(sub.id, bound);
                self.check_pattern(sub, bound, positive, source, false);
            }
            PatKind::Tuple(_) => self.check_tuple_pattern(pat, scrut_ty, positive, source),
            PatKind::Struct { path, .. } => {
                // Phase 46 rev 29: a struct pattern has no lowering and never
                // matched; it was accepted silently. A variant is written with
                // its leading dot, `.V { ... }`.
                self.errors.push(
                    Diagnostic::error(
                        "E0401",
                        format!("`{} {{ ... }}` is not a supported pattern", path.as_ref()),
                    )
                    .with_primary(pat.span, "struct patterns are not supported")
                    .with_note(Diagnostic::note(format!(
                        "a structured variant is written `.{} {{ ... }}`; for a struct, bind the value and read its fields",
                        path.as_ref()
                    ))),
                );
            }
            PatKind::Enum { .. } => self.check_enum_pattern(pat, scrut_ty, positive, source),
            PatKind::Or(_) => self.check_or_pattern(pat, scrut_ty, positive, source),
        }
    }

    /// Collects the variables bound by `pat` as `(name, defining DefId, bound
    /// type)`, in source order, recursing through sub-patterns. Used by the
    /// or-pattern binding-consistency rule (E4611).
    fn collect_pattern_bindings(&mut self, pat: &Pat) -> Vec<(Symbol, DefId, TyId)> {
        let mut out = Vec::new();
        self.collect_pattern_bindings_into(pat, &mut out);
        out
    }

    fn collect_pattern_bindings_into(&mut self, pat: &Pat, out: &mut Vec<(Symbol, DefId, TyId)>) {
        match &pat.kind {
            PatKind::Binding { name, .. } => {
                if let Some(def) = self.res.def_of(pat.id) {
                    let ty = self
                        .local_types
                        .get(&def)
                        .copied()
                        .unwrap_or_else(|| self.cx.unknown());
                    out.push((name.clone(), def, ty));
                }
            }
            PatKind::Result { sub, .. } => self.collect_pattern_bindings_into(sub, out),
            PatKind::Tuple(elems) => {
                for elem in elems {
                    self.collect_pattern_bindings_into(elem, out);
                }
            }
            PatKind::Struct { fields, .. } => {
                for (_, sub) in fields {
                    if let Some(sub) = sub {
                        self.collect_pattern_bindings_into(sub, out);
                    }
                }
            }
            PatKind::Enum { args, .. } => {
                for arg in args {
                    self.collect_pattern_bindings_into(arg, out);
                }
            }
            PatKind::Or(alts) => {
                // An inner or binds the same names as each of its alternatives
                // (checked by E4611), so its contribution is read from the
                // first alternative only; recursing into every alternative
                // would double-count a shared name and make the enclosing
                // alternative spuriously inconsistent (phase-46 rev 12).
                if let Some(first) = alts.first() {
                    self.collect_pattern_bindings_into(first, out);
                }
            }
            PatKind::Wild | PatKind::None | PatKind::Literal(_) | PatKind::Range { .. } => {}
        }
    }

    /// True when two alternatives bind the same name set with equal types. A
    /// duplicate name within one alternative is inconsistent (E4611).
    fn bindings_compatible(
        &self,
        a: &[(Symbol, DefId, TyId)],
        b: &[(Symbol, DefId, TyId)],
    ) -> bool {
        if a.len() != b.len() {
            return false;
        }
        let mut bnames: HashMap<Symbol, TyId> = HashMap::new();
        for (name, _, ty) in b {
            if bnames.insert(name.clone(), *ty).is_some() {
                return false;
            }
        }
        let mut seen: HashSet<Symbol> = HashSet::new();
        for (name, _, ty) in a {
            if !seen.insert(name.clone()) {
                return false;
            }
            match bnames.get(name) {
                Some(other) if self.cx.resolve(*ty) == self.cx.resolve(*other) => {}
                _ => return false,
            }
        }
        true
    }

    /// For Optional shorthand (`if let x = opt`) the bound value is the payload.
    fn payload_type(&mut self, scrut_ty: TyId, positive: bool) -> TyId {
        let resolved = self.cx.resolve(scrut_ty);
        match self.cx.kind(resolved).clone() {
            TyKind::Optional(inner) if positive => inner,
            _ => scrut_ty,
        }
    }

    fn element_type(&mut self, iter_ty: TyId) -> TyId {
        let resolved = self.cx.resolve(iter_ty);
        match self.cx.kind(resolved).clone() {
            TyKind::Array(inner, _) | TyKind::Slice(inner) | TyKind::OwnedSlice(inner) => inner,
            TyKind::Range(inner, _) | TyKind::RangeTo(inner, _) | TyKind::RangeFrom(inner) => inner,
            _ => self.cx.unknown(),
        }
    }

    /// Textual-form classification for template interpolation (**E0313**,
    /// Phase 3 rev 5 / Phases 7+8 rev 4): strings, primitives, and
    /// structural aggregates Ã¢â‚¬â€ structs, tuples, fixed arrays, and slices Ã¢â‚¬â€
    /// whose components are all stringable. Class/interface handles,
    /// pointers, enums, `Optional`/`Result`/`Range`, vectors/SIMD, function
    /// values, and unconstrained generic parameters (`TyKind::Param`) never
    /// have a textual form. The structural recursion is depth-bounded (32),
    /// so a type that contains itself Ã¢â‚¬â€ even through a slice Ã¢â‚¬â€ is not
    /// stringable, which also keeps codegen expansion finite.
    fn is_stringable(&mut self, t: TyId, depth: u32) -> bool {
        if depth > 32 {
            return false;
        }
        let resolved = self.cx.resolve(t);
        match self.cx.kind(resolved).clone() {
            TyKind::Str
            | TyKind::Bool
            | TyKind::Int(_)
            | TyKind::Uint(_)
            | TyKind::Float(_)
            | TyKind::Char
            // Not yet resolved (integer/float literal); the final type is
            // checked/stringified at codegen.
            | TyKind::Infer(_)
            | TyKind::Error => true,
            // Phase 52 (`unknown`): a box has no textual form - the value's
            // concrete type is a runtime fact, and `print` formats statically
            // (design §2.6). `is`/`try_cast` are the ways out.
            TyKind::Unknown => false,
            // The unit value: an empty composite, like the empty tuple it spells
            // (`()` interpolates as `()`, frozen Ã‚Â§4.8).
            TyKind::Unit => true,
            TyKind::Tuple(elems) => elems.iter().all(|e| self.is_stringable(*e, depth + 1)),
            TyKind::Array(elem, _) | TyKind::Slice(elem) | TyKind::OwnedSlice(elem) => self.is_stringable(elem, depth + 1),
            TyKind::Struct(def, substs) => {
                let generics = self
                    .tables
                    .struct_generics
                    .get(&def)
                    .cloned()
                    .unwrap_or_default();
                let map: HashMap<DefId, TyId> = generics
                    .iter()
                    .cloned()
                    .zip(substs.types().iter().cloned())
                    .collect();
                let fields = self
                    .tables
                    .struct_fields
                    .get(&def)
                    .cloned()
                    .unwrap_or_default();
                for (_, _, field_ty) in fields {
                    let inst = if map.is_empty() {
                        field_ty
                    } else {
                        substitute_type(&mut self.cx, field_ty, &map)
                    };
                    if !self.is_stringable(inst, depth + 1) {
                        return false;
                    }
                }
                true
            }
            _ => false,
        }
    }

    // -- expressions -------------------------------------------------------

    fn check_expr(&mut self, expr: &Expr) -> TyId {
        let ty = self.check_expr_inner(expr);
        self.types.insert(expr.id, ty);
        // Phase 41 rev 13 (BLK-3 slice 1): a `-> write T` result is a place, and
        // a place is not a value - it is only the initializer of a `let write`.
        if self.expr_returns_place(expr) && self.place_allowed.contains(&expr.id) {
            self.place_calls.insert(expr.id);
        }
        if self.expr_returns_place(expr) && !self.place_allowed.contains(&expr.id) {
            self.errors.push(
                Diagnostic::error(
                    "E4110",
                    "a `-> write T` result is a place: bind it with `let write`",
                )
                .with_primary(expr.span, "a place is not a value")
                .with_note(Diagnostic::note(
                    "write `let write v = call(..);` and use `v` (Phase 41 rev 13)",
                )),
            );
        }
        // Preserve the qualified call type for MIR while checking source values
        // and place bindings against the underlying pointee/value type.
        crate::output_info(&self.cx, ty).ty
    }

    fn invalidate_refinement(&mut self, target: &Expr) {
        if let ExprKind::Path(_) = &target.kind {
            if let Some(def) = self.res.def_of(target.id) {
                self.zero_value_locals.remove(&def);
                for scope in self.refinements.iter_mut() {
                    scope.remove(&def);
                }
            }
        }
    }

    /// The binding a place expression is rooted at (Phase 47 Ã‚Â§19, **E4715**): a
    /// bare path, a field of one, or an indexed element of one Ã¢â‚¬â€ `value`,
    /// `value.f`, `value[i]`. `None` for anything that is not a place over a
    /// binding.
    fn place_root_def(&self, expr: &Expr) -> Option<DefId> {
        let mut e = expr;
        loop {
            match &e.kind {
                ExprKind::Field { base, .. }
                | ExprKind::Index { base, .. }
                // Phase 55 §2.1 item 6: a projection *is* the named access, so it
                // roots at the base's place like `e.name` does.
                | ExprKind::Projection { base, .. } => e = base,
                ExprKind::Path(_) => return self.res.def_of(e.id),
                _ => return None,
            }
        }
    }

    /// True when an assignment target names storage (Phase 03 Ã‚Â§5.5b, **E0305**;
    /// Phase 06 P06.5.2 `place_of`): a binding (`Path` Ã¢â‚¬â€ a local, parameter,
    /// `write` handle, global, or `static let`) or a field/index **reached from
    /// one**. A projection from a value is not a place: `p.get()[i]` and
    /// `p.raw_read()[i]` call a method that returns a value/`read` view, so the
    /// indexed element names no storage and cannot be assigned. The MIR lowering
    /// has no indexed place for that shape either Ã¢â‚¬â€ it refused it as the internal
    /// **E9002**; the checker now reports the source-level **E0305** first.
    fn is_assignable_place(&self, expr: &Expr) -> bool {
        let kind_of = |e: &Expr| self.res.def_of(e.id).map(|def| self.defs.get(def).kind);
        match &expr.kind {
            // A variant constant (`none`) is a path but names no storage, so it is not a
            // place (A09-10): it used to pass here and be refused by MIR as an internal
            // E9002 with no source span. A bare type name is E0205 already.
            ExprKind::Path(_) => !matches!(
                kind_of(expr),
                Some(DefKind::Variant | DefKind::BuiltinVariant)
            ),
            // `E.A`: a member read off a type name is a constant, not storage.
            ExprKind::Field { base, .. } => {
                if matches!(base.kind, ExprKind::Path(_))
                    && matches!(
                        kind_of(base),
                        Some(DefKind::Struct | DefKind::Enum | DefKind::Class | DefKind::Interface)
                    )
                {
                    false
                } else {
                    self.is_assignable_place(base)
                }
            }
            ExprKind::Index { base, .. } => self.is_assignable_place(base),
            // Phase 55 §2.1 item 6: the projection denotes the named access's place.
            ExprKind::Projection { base, .. } => self.is_assignable_place(base),
            _ => false,
        }
    }

    /// The method a dynamically dispatched call (`Interface`/`Virtual`) targets,
    /// resolved through the receiver's type and the slot the call records. A
    /// dynamic call is a view call exactly when a static call to the same
    /// declaration would be one (Phase 41 §4.1: the access belongs to the
    /// declaration, not to the dispatch form).
    fn dynamic_call_def(&self, expr: &Expr, callee: &Expr) -> Option<DefId> {
        let ExprKind::Field { base, .. } = &callee.kind else {
            return None;
        };
        if let Some(&slot) = self.interface_calls.get(&expr.id) {
            let recv_ty = self.types.get(&base.id).copied()?;
            return crate::tables::dynamic_method_def(&self.cx, &self.tables, recv_ty, slot, true);
        }
        if let Some(&slot) = self.virtual_calls.get(&expr.id) {
            let recv_ty = self.types.get(&base.id).copied()?;
            return crate::tables::dynamic_method_def(&self.cx, &self.tables, recv_ty, slot, false);
        }
        // A bound call (`p.deref()` with `P: ops.Deref<T>`) names the contract's
        // slot; its result is the contract method's result whatever the concrete
        // instance is.
        let (_, iface, name) = self.bound_calls.get(&expr.id)?;
        self.tables
            .interfaces
            .get(iface)?
            .methods
            .iter()
            .find(|m| m.name == *name)
            .map(|m| m.def)
    }

    /// The callee a call's result-view rules apply to: the statically resolved
    /// method/function, or the slot a dynamic call dispatches to (interface,
    /// super-interface or class vtable).
    fn view_call_def(&self, expr: &Expr) -> Option<DefId> {
        let ExprKind::Call { callee, .. } = &expr.kind else {
            return None;
        };
        self.method_calls
            .get(&expr.id)
            .copied()
            .or_else(|| self.overload_calls.get(&expr.id).copied())
            .or_else(|| {
                if matches!(callee.kind, ExprKind::Path(_)) {
                    self.res.def_of(callee.id)
                } else {
                    None
                }
            })
            .or_else(|| self.dynamic_call_def(expr, callee))
    }

    /// The declared return access of the call `expr`, when it is a view call: a
    /// callee whose declared return access is `read` or `write` yields a **view**
    /// (Phase 41 rev 8, §4.1), so the result owns nothing. A `Slice<T>` result
    /// aliases for real (Phase 54) and is exempt - it is a view by type. This is
    /// the **declaration** question; which results E2510 must not copy is
    /// [`Self::view_call_aliases`].
    fn view_return_call(&self, expr: &Expr) -> Option<Access> {
        let output = self.expr_output_info(expr)?;
        let access = output
            .access
            .filter(|a| matches!(a, Access::Read | Access::Write))?;
        if self.awaited_output(expr).is_some()
            || self.types.get(&expr.id).is_some_and(|ty| {
                matches!(
                    self.cx.kind(self.cx.resolve(*ty)),
                    TyKind::QualifiedOutput(_, _)
                )
            })
        {
            return Some(access);
        }
        if matches!(self.cx.kind(self.cx.resolve(output.ty)), TyKind::Slice(_)) {
            return None;
        }
        Some(access)
    }

    /// True when the call's result aliases stored **ownership** and must not be
    /// copied into an owning destination (E2510). The decision is
    /// [`crate::meta::returns_alias_view`]: a plain copied result (`read usize?`
    /// from `Array.get`) aliases nothing, so it is not a view here even though
    /// the declaration says `read`; a `read H` or `read ArrayIter<T>` is. A
    /// by-type `Slice<T>` is excluded until the 54-B1 view split (M1).
    fn view_call_aliases(&self, expr: &Expr) -> bool {
        if let Some(output) = self.expr_output_info(expr).filter(|_| {
            self.awaited_output(expr).is_some()
                || self.types.get(&expr.id).is_some_and(|ty| {
                    matches!(
                        self.cx.kind(self.cx.resolve(*ty)),
                        TyKind::QualifiedOutput(_, _)
                    )
                })
        }) {
            return output
                .access
                .is_some_and(|a| matches!(a, Access::Read | Access::Write))
                && !matches!(self.cx.kind(self.cx.resolve(output.ty)), TyKind::Slice(_))
                && (!crate::meta::type_copyable_of(
                    &self.cx,
                    &self.tables,
                    &self.struct_instances,
                    output.ty,
                ) || !crate::meta::pointer_free_of(
                    &self.cx,
                    &self.tables,
                    &self.struct_instances,
                    output.ty,
                ));
        }

        let Some(def) = self.view_call_def(expr) else {
            return false;
        };
        let Some(&ty) = self.types.get(&expr.id) else {
            return false;
        };
        // A41-13 (interim, until the 54-B1 owned/view split): a `Slice<T>` that a *method*
        // returns borrows the receiver's buffer (`Array.slice()`), the same reading the drop
        // elaboration uses (`returns_receiver_view`). Composing it into an aggregate that owns
        // storage destroyed the elements twice (the aggregate and the array), so it counts as a
        // view here. A free function's `[T]` result stays an owner.
        if matches!(self.cx.kind(self.cx.resolve(ty)), TyKind::Slice(_))
            && self.method_calls.contains_key(&expr.id)
        {
            return crate::meta::returns_receiver_view(
                &self.cx,
                &self.tables,
                &self.struct_instances,
                def,
                ty,
            );
        }
        crate::meta::returns_alias_view(&self.cx, &self.tables, &self.struct_instances, def, ty)
    }

    /// Phase 41 rev 9 (E4110, BLK-3): a call whose declared return access is `write`
    /// yields a copy until real return-access aliasing lands.
    fn is_write_return_call(&self, expr: &Expr) -> bool {
        matches!(self.view_return_call(expr), Some(Access::Write)) && !self.expr_returns_place(expr)
    }

    fn expr_output_info(&self, expr: &Expr) -> Option<crate::TaskOutput> {
        if let Some(output) = self.awaited_output(expr) {
            return Some(output);
        }
        let ty = *self.types.get(&expr.id)?;
        Some(match self.view_call_def(expr) {
            Some(def) => crate::call_output_info(&self.cx, &self.tables, def, ty),
            None => crate::output_info(&self.cx, ty),
        })
    }

    fn awaited_output(&self, expr: &Expr) -> Option<crate::TaskOutput> {
        let ExprKind::Await(operand) = &expr.kind else {
            return None;
        };
        crate::task_output_info(&self.cx, &self.tables, *self.types.get(&operand.id)?)
    }

    fn expr_returns_place(&self, expr: &Expr) -> bool {
        self.awaited_output(expr)
            .is_some_and(|output| output.is_place(&self.cx))
            || self.place_return_def(expr).is_some()
    }

    /// The callee of `expr` when it is a call to a function that **returns a
    /// place** (`-> write T`, plain `T`; Phase 41 rev 13).
    fn place_return_def(&self, expr: &Expr) -> Option<DefId> {
        let ExprKind::Call { callee, .. } = &expr.kind else {
            return None;
        };
        if let Some(def) = self.place_dyn.get(&expr.id) {
            return Some(*def);
        }
        let def = self
            .method_calls
            .get(&expr.id)
            .copied()
            .or_else(|| {
                // A call on a generic parameter bound by an interface names the
                // interface's own method; the concrete one has the same return
                // access (conformance enforces it, E2505).
                let (_, iface, name) = self.bound_calls.get(&expr.id)?;
                self.tables
                    .interfaces
                    .get(iface)?
                    .methods
                    .iter()
                    .find(|m| m.name == *name)
                    .map(|m| m.def)
            })
            .or_else(|| {
                if matches!(callee.kind, ExprKind::Path(_)) {
                    self.res.def_of(callee.id)
                } else {
                    None
                }
            })?;
        let ret = self
            .types
            .get(&expr.id)
            .copied()
            .or_else(|| self.tables.fn_sigs.get(&def).map(|s| s.ret))?;
        crate::call_output_info(&self.cx, &self.tables, def, ret)
            .is_place(&self.cx)
            .then_some(def)
    }

    /// True when `expr` is a call of the builtin `place`.
    fn is_place_builtin_call(&self, expr: &Expr) -> bool {
        let ExprKind::Call { callee, .. } = &expr.kind else {
            return false;
        };
        self.res.def_of(callee.id).is_some_and(|def| {
            let info = self.defs.get(def);
            info.kind == DefKind::BuiltinFn && info.name.as_ref() == "place"
        })
    }

    /// True when a store target or `write` argument is rooted in a `-> write T`
    /// result: a tracked local (`r` in `r.f[i]`) or the call itself.
    fn is_write_return_rooted(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Field { base, .. }
            | ExprKind::Index { base, .. }
            | ExprKind::Projection { base, .. } => self.is_write_return_rooted(base),
            ExprKind::Path(_) => self
                .res
                .def_of(expr.id)
                .is_some_and(|def| self.write_return_locals.contains(&def)),
            _ => self.is_write_return_call(expr),
        }
    }

    /// True when the value of `expr` **contains** an aliasing view (Phase 41 rev 8,
    /// §4.1): a call whose result aliases stored ownership, a projection of one, a
    /// binding initialized from one, or a value constructed from one (a
    /// struct/variant constructor, a tuple, an array, a `Result`). The drop
    /// analysis treats each of those operands as non-owning, so the composed
    /// value owns nothing for that part.
    ///
    /// A view may be read, forwarded as a view and composed, but it may not be
    /// copied into an owning destination: the destination and the view's owner
    /// would destroy the same value (P41.3.6, "no double-drop"). A *function*
    /// call is not composition - a function's result owns what the function
    /// built; when the callee itself declares a view return, [`Self::view_call_aliases`]
    /// answers instead (a declared `read` result that is a plain copy aliases nothing).
    fn expr_contains_view(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::TryElse { operand, .. } => {
                self.expr_contains_view(operand)
                    || (self.types.get(&expr.id).is_some_and(|ty| {
                        !crate::meta::type_copyable_of(
                            &self.cx,
                            &self.tables,
                            &self.struct_instances,
                            *ty,
                        )
                    }) && !self.expr_read_alias_paths(operand, true).is_empty())
            }
            ExprKind::Field { base, .. }
            | ExprKind::Index { base, .. }
            | ExprKind::Projection { base, .. } => self.expr_contains_view(base),
            ExprKind::Move(inner) => self.expr_contains_view(inner),
            ExprKind::Arg { value, .. } => self.expr_contains_view(value),
            ExprKind::Path(_) => self
                .res
                .def_of(expr.id)
                .is_some_and(|def| self.view_return_locals.contains(&def)),
            ExprKind::Call { callee, args } => {
                let constructs = self.res.def_of(callee.id).is_some_and(|def| {
                    matches!(
                        self.defs.get(def).kind,
                        DefKind::Struct | DefKind::Class | DefKind::Variant | DefKind::Distinct
                    )
                });
                if constructs {
                    return args.iter().any(|a| self.expr_contains_view(a));
                }
                self.view_call_aliases(expr)
            }
            ExprKind::StructLit { fields, .. } | ExprKind::VariantStructLit { fields, .. } => {
                fields
                    .iter()
                    .any(|f| f.value.as_ref().is_some_and(|v| self.expr_contains_view(v)))
            }
            ExprKind::ResultCtor { value, .. } => self.expr_contains_view(value),
            ExprKind::Tuple(elems) | ExprKind::Array(elems) => {
                elems.iter().any(|e| self.expr_contains_view(e))
            }
            ExprKind::ArrayRepeat { value, .. } => self.expr_contains_view(value),
            ExprKind::Block(block) => self.block_yields_view(block),
            ExprKind::If { then, els, .. } => {
                self.block_yields_view(then)
                    || els.as_ref().is_some_and(|e| self.expr_contains_view(e))
            }
            ExprKind::Match { arms, .. } => arms.iter().any(|a| self.block_yields_view(&a.body)),
            _ => self.view_call_aliases(expr),
        }
    }

    /// Unwrapping or naming a borrowed owner does not grant write access.
    /// Copyable values retain their own mutable state (for example iterator
    /// cursors); slice permission still follows the borrowed element storage.
    fn expr_is_read_alias(&self, expr: &Expr) -> bool {
        self.expr_read_alias_paths(expr, false)
            .iter()
            .any(Vec::is_empty)
    }

    fn project_read_alias(paths: Vec<Vec<Symbol>>, field: &str) -> Vec<Vec<Symbol>> {
        paths
            .into_iter()
            .filter_map(|mut path| {
                if path.is_empty() {
                    Some(path)
                } else if path[0].as_ref() == field {
                    path.remove(0);
                    Some(path)
                } else {
                    None
                }
            })
            .collect()
    }

    /// Empty paths qualify the whole value; nonempty paths qualify only its
    /// borrowed components. `place` keeps a projection's storage permission,
    /// while a copied scalar or cursor owns its independent mutable state.
    fn expr_read_alias_paths(&self, expr: &Expr, place: bool) -> Vec<Vec<Symbol>> {
        let slice = self.types.get(&expr.id).is_some_and(|ty| {
            matches!(
                self.cx
                    .kind(self.cx.resolve(crate::output_info(&self.cx, *ty).ty)),
                TyKind::Slice(_)
            )
        });
        if !slice
            && (!place || matches!(expr.kind, ExprKind::Call { .. }))
            && self.types.get(&expr.id).is_some_and(|ty| {
                crate::meta::type_copyable_of(
                    &self.cx,
                    &self.tables,
                    &self.struct_instances,
                    crate::output_info(&self.cx, *ty).ty,
                )
            })
        {
            return Vec::new();
        }
        if !place && !slice && !self.expr_contains_view(expr) {
            return Vec::new();
        }
        let whole = || vec![Vec::new()];
        if self
            .expr_output_info(expr)
            .is_some_and(|output| output.access == Some(Access::Read))
        {
            return whole();
        }
        let prefix = |field: Symbol, paths: Vec<Vec<Symbol>>| {
            paths
                .into_iter()
                .map(|mut path| {
                    path.insert(0, field.clone());
                    path
                })
                .collect::<Vec<_>>()
        };
        match &expr.kind {
            ExprKind::TryElse { operand, .. } => {
                Self::project_read_alias(self.expr_read_alias_paths(operand, true), "$payload")
            }
            ExprKind::Move(operand) | ExprKind::Arg { value: operand, .. } => {
                self.expr_read_alias_paths(operand, place)
            }
            ExprKind::Field { base, name, .. } => {
                Self::project_read_alias(self.expr_read_alias_paths(base, true), name.as_ref())
            }
            ExprKind::Index { base, .. } => {
                Self::project_read_alias(self.expr_read_alias_paths(base, true), "$element")
            }
            ExprKind::Projection { base, .. } => self
                .expr_read_alias_paths(base, true)
                .into_iter()
                .map(|path| path.into_iter().skip(1).collect())
                .collect(),
            ExprKind::Path(_) => self.res.def_of(expr.id).map_or_else(Vec::new, |def| {
                self.read_alias_components
                    .get(&def)
                    .cloned()
                    .unwrap_or_else(|| {
                        if self.read_bindings.contains(&def)
                            && (place || slice || self.view_return_locals.contains(&def))
                        {
                            whole()
                        } else {
                            Vec::new()
                        }
                    })
            }),
            ExprKind::Block(block) => self.block_read_alias_paths(block),
            ExprKind::If { then, els, .. } => {
                let mut paths = self.block_read_alias_paths(then);
                if let Some(els) = els {
                    paths.extend(self.expr_read_alias_paths(els, false));
                }
                paths
            }
            ExprKind::Match { arms, .. } => arms
                .iter()
                .flat_map(|arm| self.block_read_alias_paths(&arm.body))
                .collect(),
            ExprKind::Tuple(elems) => elems
                .iter()
                .enumerate()
                .flat_map(|(index, e)| {
                    prefix(
                        index.to_string().into(),
                        self.expr_read_alias_paths(e, false),
                    )
                })
                .collect(),
            ExprKind::Array(elems) => elems
                .iter()
                .flat_map(|e| prefix("$element".into(), self.expr_read_alias_paths(e, false)))
                .collect(),
            ExprKind::ResultCtor { value, .. } => {
                prefix("$payload".into(), self.expr_read_alias_paths(value, false))
            }
            ExprKind::ArrayRepeat { value, .. } => {
                prefix("$element".into(), self.expr_read_alias_paths(value, false))
            }
            ExprKind::StructLit { fields, .. } | ExprKind::VariantStructLit { fields, .. } => {
                fields
                    .iter()
                    .flat_map(|f| {
                        f.value.as_ref().map_or_else(Vec::new, |v| {
                            prefix(f.name.clone(), self.expr_read_alias_paths(v, false))
                        })
                    })
                    .collect()
            }
            ExprKind::Call { callee, .. } if self.slice_tail_nodes.contains(&expr.id) => {
                match &callee.kind {
                    ExprKind::Field { base, .. } => self.expr_read_alias_paths(base, true),
                    _ => Vec::new(),
                }
            }
            ExprKind::Call { callee, args }
                if self.res.def_of(callee.id).is_some_and(|def| {
                    matches!(
                        self.defs.get(def).kind,
                        DefKind::Struct | DefKind::Class | DefKind::Variant | DefKind::Distinct
                    )
                }) =>
            {
                let fields = self.types.get(&expr.id).map_or_else(Vec::new, |ty| {
                    type_fields_of(&self.cx, &self.tables, &self.struct_instances, *ty)
                });
                args.iter()
                    .enumerate()
                    .flat_map(|(index, arg)| {
                        let name = fields
                            .get(index)
                            .map(|(name, _)| name.clone())
                            .unwrap_or_else(|| "$payload".into());
                        prefix(name, self.expr_read_alias_paths(arg, false))
                    })
                    .collect()
            }
            ExprKind::Call { .. } if slice => {
                if self.view_call_def(expr).is_some_and(|def| {
                    self.tables
                        .fn_sigs
                        .get(&def)
                        .is_some_and(|sig| matches!(sig.param_access.first(), Some(Access::Read)))
                }) {
                    whole()
                } else {
                    Vec::new()
                }
            }
            _ => {
                if matches!(self.view_return_call(expr), Some(Access::Read)) {
                    whole()
                } else {
                    Vec::new()
                }
            }
        }
    }

    fn block_read_alias_paths(&self, block: &Block) -> Vec<Vec<Symbol>> {
        match block.stmts.last().map(|stmt| &stmt.kind) {
            Some(StmtKind::Expr(expr)) => self.expr_read_alias_paths(expr, false),
            _ => Vec::new(),
        }
    }

    fn record_read_alias_assignment(&mut self, target: &Expr, value: &Expr) {
        let Some(def) = self.place_root_def(target) else {
            return;
        };
        let mut paths = self.expr_read_alias_paths(value, false);
        if paths.is_empty() {
            return;
        }
        let mut prefix = Vec::new();
        let mut base = target;
        loop {
            match &base.kind {
                ExprKind::Field {
                    base: parent, name, ..
                } => {
                    prefix.push(name.clone());
                    base = parent;
                }
                ExprKind::Index { base: parent, .. } => {
                    prefix.push("$element".into());
                    base = parent;
                }
                _ => break,
            }
        }
        prefix.reverse();
        for path in &mut paths {
            path.splice(0..0, prefix.iter().cloned());
        }
        // A later branch must not erase a possible read origin from another path.
        let origins = self.read_alias_components.entry(def).or_default();
        origins.extend(paths);
        origins.sort();
        origins.dedup();
        self.view_return_locals.insert(def);
    }

    /// Whether `ty` owns storage: an owned `[T]`, or a tuple/array/optional/
    /// result/struct carrying one. A call result of such a type is a **temporary
    /// owner**, so a view of it cannot outlive the statement (Phase 54 rev 17,
    /// 54-B1: `return make()` or `let v: Slice = make()` would otherwise return a
    /// view of a block the callee's temporary releases).
    fn type_carries_owned_slice(&self, ty: TyId) -> bool {
        self.type_carries_owned_slice_at(ty, 0)
    }

    fn type_carries_owned_slice_at(&self, ty: TyId, depth: u32) -> bool {
        if depth > 8 {
            return false;
        }
        let resolved = self.cx.resolve(ty);
        match self.cx.kind(resolved).clone() {
            TyKind::OwnedSlice(_) => true,
            TyKind::Array(elem, _) | TyKind::Optional(elem) => {
                self.type_carries_owned_slice_at(elem, depth + 1)
            }
            TyKind::Tuple(elems) => elems
                .iter()
                .any(|elem| self.type_carries_owned_slice_at(*elem, depth + 1)),
            TyKind::Result(ok, err) => {
                self.type_carries_owned_slice_at(ok, depth + 1)
                    || self.type_carries_owned_slice_at(err, depth + 1)
            }
            TyKind::Struct(_, _) => {
                type_fields_of(&self.cx, &self.tables, &self.struct_instances, resolved)
                    .iter()
                    .any(|(_, field)| self.type_carries_owned_slice_at(*field, depth + 1))
            }
            _ => false,
        }
    }

    /// The value a block yields: its trailing expression statement.
    fn block_yields_view(&self, block: &Block) -> bool {
        match block.stmts.last().map(|s| &s.kind) {
            Some(StmtKind::Expr(e)) => self.expr_contains_view(e),
            _ => false,
        }
    }

    /// Phase 54 rev 17 (54-B1), Phase 03 §5.9a: does `expr` carry a view of a
    /// **literal** `[T]` temporary out of the construct that made it? A bare
    /// literal is the temporary itself; a call carries the loan when its result
    /// is a view (`Slice<T>`, or a declared `read`/`write` return) and an
    /// argument is a literal converted to `Slice<T>` (`array_to_slice` records
    /// the conversion), composed through the same call graph as
    /// `expr_contains_view`. A named owner's view is a legal loan, so a `Path`
    /// argument is not a literal loan.
    fn expr_carries_literal_loan(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Array(_) | ExprKind::ArrayRepeat { .. } => true,
            ExprKind::Field { base, .. }
            | ExprKind::Index { base, .. }
            | ExprKind::Projection { base, .. } => self.expr_carries_literal_loan(base),
            ExprKind::Move(inner) => self.expr_carries_literal_loan(inner),
            ExprKind::Arg { value, .. } => self.expr_carries_literal_loan(value),
            ExprKind::Call { callee, args } => {
                // Phase 54 rev 17 (54-B1): a call result that owns storage is a
                // temporary owner; a view of it (`return make()`, `make().field`)
                // cannot outlive the statement.
                if self
                    .types
                    .get(&expr.id)
                    .copied()
                    .is_some_and(|ty| self.type_carries_owned_slice(ty))
                {
                    return true;
                }
                // Phase 54 rev 17 (54-B1): `xs.tail(n)` is the sub-view form (the
                // `SliceRange` of the `Slice<T>` surface), so a literal receiver is the
                // same E5410 loan as `[..][a..b]`; a named receiver is a legal loan.
                if self.slice_tail_nodes.contains(&expr.id) {
                    if let ExprKind::Field { base, .. } = &callee.kind {
                        return self.expr_carries_literal_loan(base);
                    }
                }
                let constructs = self.res.def_of(callee.id).is_some_and(|def| {
                    matches!(
                        self.defs.get(def).kind,
                        DefKind::Struct | DefKind::Class | DefKind::Variant | DefKind::Distinct
                    )
                });
                if constructs {
                    return args.iter().any(|a| self.expr_carries_literal_loan(a));
                }
                let returns_view = self.view_return_call(expr).is_some()
                    || self.types.get(&expr.id).is_some_and(|ty| {
                        matches!(self.cx.kind(self.cx.resolve(*ty)), TyKind::Slice(_))
                    });
                returns_view && args.iter().any(|a| self.arg_carries_literal_loan(a))
            }
            ExprKind::StructLit { fields, .. } | ExprKind::VariantStructLit { fields, .. } => {
                fields.iter().any(|f| {
                    f.value
                        .as_ref()
                        .is_some_and(|v| self.expr_carries_literal_loan(v))
                })
            }
            ExprKind::ResultCtor { value, .. } => self.expr_carries_literal_loan(value),
            ExprKind::Tuple(elems) => elems.iter().any(|e| self.expr_carries_literal_loan(e)),
            ExprKind::Block(block) => match block.stmts.last().map(|s| &s.kind) {
                Some(StmtKind::Expr(e)) => self.expr_carries_literal_loan(e),
                _ => false,
            },
            ExprKind::If { then, els, .. } => {
                let in_block = |b: &Block| match b.stmts.last().map(|s| &s.kind) {
                    Some(StmtKind::Expr(e)) => self.expr_carries_literal_loan(e),
                    _ => false,
                };
                in_block(then)
                    || els
                        .as_ref()
                        .is_some_and(|e| self.expr_carries_literal_loan(e))
            }
            ExprKind::Match { arms, .. } => {
                arms.iter()
                    .any(|a| match a.body.stmts.last().map(|s| &s.kind) {
                        Some(StmtKind::Expr(e)) => self.expr_carries_literal_loan(e),
                        _ => false,
                    })
            }
            _ => false,
        }
    }

    /// The argument half of `expr_carries_literal_loan`: a literal converted to a
    /// view, or a nested expression that carries the same loan.
    fn arg_carries_literal_loan(&self, arg: &Expr) -> bool {
        let (_, value) = split_arg(arg);
        if matches!(
            value.kind,
            ExprKind::Array(_) | ExprKind::ArrayRepeat { .. }
        ) && self.array_to_slice.contains_key(&value.id)
        {
            return true;
        }
        self.expr_carries_literal_loan(value)
    }

    /// The E5410 diagnostic for a view of a literal `[T]` temporary that
    /// outlives the construct which owns the temporary.
    fn reject_literal_loan_escape(&mut self, expr: &Expr, what: &str) {
        self.errors.push(
            Diagnostic::error(
                "E5410",
                format!(
                    "a view of a `[T]` temporary cannot outlive the statement or compound \
                     construct that owns it ({what}); bind the array first"
                ),
            )
            .with_primary(expr.span, "view of a temporary array")
            .with_note(Diagnostic::note(
                "the temporary is released at the end of the enclosing construct; a `let` \
                 binding of the array keeps the owner alive",
            )),
        );
    }

    /// E2510 (Phase 41 rev 8, P41.3.6): a view copied into an owning destination
    /// would be destroyed twice. A `Copyable` destination (or a by-type view, such
    /// as a slice) duplicates no obligation, so it stays accepted.
    fn reject_view_into_owner(&mut self, value: &Expr, destination: TyId, what: &str) {
        if !self.expr_contains_view(value) || !self.element_owns_storage(destination) {
            return;
        }
        self.errors.push(
            Diagnostic::error(
                "E2510",
                format!(
                    "cannot copy a view into {what}: it would create a second owner \
                     (the view's value is destroyed by the value it came from)"
                ),
            )
            .with_primary(value.span, "this value is a view, not an owner")
            .with_note(Diagnostic::note(
                "a `: read T`/`: write T` return yields a view (Phase 41 §4.1); \
                 return it as a view or read it in place",
            )),
        );
    }

    /// E4110 (provisional, BLK-3): the store would reach a copy, not the owner.
    fn reject_write_return_store(&mut self, span: Span) {
        self.errors.push(
            Diagnostic::error(
                "E4110",
                "a write through a `-> write T` return is not supported yet: \
                 the call yields a copy (BLK-3)",
            )
            .with_primary(span, "this write would be lost"),
        );
    }

    /// E4110 (Phase 41 rev 9, BLK-3): a `write self` method called on a receiver
    /// rooted in a `-> write T` result writes through a copy. Every method-call
    /// receiver-access path (concrete, default, extension, overload, bound and
    /// interface) calls this with the resolved method's receiver access.
    fn reject_write_return_receiver(&mut self, demand: Option<Access>, base: &Expr) {
        if matches!(demand, Some(Access::Write)) && self.is_write_return_rooted(base) {
            self.reject_write_return_store(base.span);
        }
        self.reject_write_of_read_binding(demand, base);
    }

    /// Phase 11 / Phase 03 rev 27 (D7): a `read` binding (a parameter, `let read`, a
    /// `for` variable or a pattern binding) cannot be lent as a `write` argument or
    /// receiver: the callee would mutate through a read access. The place may be the
    /// binding itself or a field/element path rooted in it.
    fn reject_write_of_read_binding(&mut self, access: Option<Access>, arg: &Expr) {
        if !matches!(access, Some(Access::Write)) {
            return;
        }
        self.reject_trusted_access_place_write(arg);
        let mut root = arg;
        while let ExprKind::Field { base, .. }
        | ExprKind::Index { base, .. }
        | ExprKind::Projection { base, .. } = &root.kind
        {
            root = base;
        }
        if !matches!(root.kind, ExprKind::Path(_)) {
            if self.expr_is_read_alias(root) {
                self.errors.push(
                    Diagnostic::error("E1001", "cannot lend a read view as a write argument")
                        .with_primary(arg.span, "this result is read-only"),
                );
            }
            return;
        }
        let Some(def) = self.res.def_of(root.id) else {
            return;
        };
        if self.read_alias_components.contains_key(&def)
            && !self.expr_read_alias_paths(arg, true).is_empty()
        {
            self.errors.push(
                Diagnostic::error("E1001", "cannot lend a read view as a write argument")
                    .with_primary(arg.span, "this component is read-only"),
            );
            return;
        }
        if self.explicit_read_bindings.contains(&def) {
            self.errors.push(
                Diagnostic::error(
                    "E1001",
                    format!(
                        "cannot lend the `read` binding `{}` as a `write` argument",
                        self.defs.get(def).name
                    ),
                )
                .with_primary(arg.span, "a `read` binding is read-only")
                .with_note(Diagnostic::note(
                    "declare it without `read` (a plain `let`, or a `write` parameter) to lend it mutably",
                )),
            );
        }
    }

    /// True when a compiler-known receiver (an `Atomic<T>` operation, the `Shared`
    /// critical section) is a place the MIR lowering binds by reference: a binding, or
    /// a field path from one (`counter`, `obj.hits`, `self.hits`). Those are exactly
    /// the shapes whose storage the operation must act on; an indexed element, a
    /// global/static and a temporary have no such binding in v1, so they are **E0302**
    /// rather than an operation on a copy.
    fn is_place_receiver(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Field { base, .. } => self.is_place_receiver(base),
            // An *indexed* element is a place the lowering binds by reference too
            // (`AccessIndexRef`), so an element receiver is admitted.
            ExprKind::Index { base, .. } => self.is_place_receiver(base),
            // Phase 55 §2.1 item 6: a projection denotes a place.
            ExprKind::Projection { base, .. } => self.is_place_receiver(base),
            ExprKind::Path(_) => self.res.def_of(expr.id).is_some_and(|def| {
                matches!(
                    self.defs.get(def).kind,
                    DefKind::Local | DefKind::Param | DefKind::Global
                )
            }),
            _ => false,
        }
    }

    /// Phase 47 Ã‚Â§20 (increment F): an `Atomic<T>` operation. `load` reads the
    /// whole value, `store` writes it, and `fetch_add`/`fetch_sub` return the
    /// *previous* value. The optional trailing argument is the operation's
    /// `AtomicOrdering` (the design's default is `SeqCst`).
    fn check_atomic_op(&mut self, name: &str, elem: TyId, args: &[Expr], span: Span) -> TyId {
        // E4714 (Phase 47 Ã‚Â§7): the whole-value operation exists only when the
        // backend has one for this size/alignment/representation, so v1 covers
        // the integer kinds; anything else is a capability absence rather than a
        // silent fallback to an unrelated synchronization mechanism.
        if !matches!(
            self.cx.kind(self.cx.resolve(elem)),
            TyKind::Int(_) | TyKind::Uint(_)
        ) {
            self.errors.push(
                Diagnostic::error(
                    "E4714",
                    "this `Atomic<T>` has no whole-value atomic operation",
                )
                .with_primary(
                    span,
                    "v1 supports the integer kinds (`i8`..`i64`, `u8`..`u64`, `usize`/`isize`)",
                ),
            );
            return self.cx.error();
        }
        // Ã‚Â§20: `load` reads, `store`/`fetch_add`/`fetch_sub` take one value, and the
        // compare-exchange takes the expected value and then the desired one.
        let required = match name {
            "load" => 0,
            "compare_exchange" => 2,
            _ => 1,
        };
        if args.len() < required || args.len() > required + 1 {
            self.errors.push(
                Diagnostic::error(
                    "E3506",
                    format!("`{name}` takes {required} argument(s) and an optional ordering"),
                )
                .with_primary(span, "wrong number of arguments"),
            );
            return self.cx.error();
        }
        for arg in args.iter().take(required) {
            let value = self.check_expr(arg);
            self.expect(value, elem, arg.span);
        }
        if let Some(order) = args.get(required) {
            let order_ty = self.check_expr(order);
            let resolved = self.cx.resolve(order_ty);
            let is_ordering = matches!(
                self.cx.kind(resolved),
                TyKind::Enum(def, _) if Some(*def) == self.res.atomic_ordering
            );
            if !is_ordering {
                self.errors.push(
                    Diagnostic::error(
                        "E4714",
                        "a memory ordering must be an `AtomicOrdering` variant",
                    )
                    .with_primary(
                        order.span,
                        "pass `AtomicOrdering.SeqCst`, `Relaxed`, `Acquire`, `Release` or `AcqRel`",
                    ),
                );
            }
        }
        match name {
            "load" | "fetch_add" | "fetch_sub" => elem,
            // Ã‚Â§20: the compare-exchange reports whether it exchanged, which is the
            // `bool` the shipped `cas_usize` wrapper reports for the same primitive.
            "compare_exchange" => self.cx.bool(),
            _ => self.cx.unit(),
        }
    }

    fn check_literal(&mut self, lit: &Literal) -> TyId {
        match lit {
            Literal::Int { .. } => self.cx.fresh_int(),
            Literal::Float(_) => self.cx.fresh_float(),
            Literal::Str(_) => self.cx.str(),
            Literal::Char(_) => self.cx.mk(TyKind::Char),
            Literal::Bool(_) => self.cx.bool(),
        }
    }

    fn validate_integer_literal(
        &mut self,
        raw: &str,
        base: u32,
        ty: TyId,
        negative: bool,
        span: Span,
    ) -> bool {
        let ty = self.cx.resolve(ty);
        let max = match self.cx.kind(ty) {
            TyKind::Int(IntTy::I8) => Some(i8::MAX as u64 + u64::from(negative)),
            TyKind::Int(IntTy::I16) => Some(i16::MAX as u64 + u64::from(negative)),
            TyKind::Int(IntTy::I32) => Some(i32::MAX as u64 + u64::from(negative)),
            TyKind::Int(IntTy::I64) => Some(i64::MAX as u64 + u64::from(negative)),
            TyKind::Int(IntTy::Isize) => {
                if self.cx.pointer_bits() == 32 {
                    Some(i32::MAX as u64 + u64::from(negative))
                } else {
                    Some(i64::MAX as u64 + u64::from(negative))
                }
            }
            TyKind::Uint(UintTy::U8) => Some(u8::MAX as u64),
            TyKind::Uint(UintTy::U16) => Some(u16::MAX as u64),
            TyKind::Uint(UintTy::U32) => Some(u32::MAX as u64),
            TyKind::Uint(UintTy::U64) => Some(u64::MAX),
            TyKind::Uint(UintTy::Usize) => {
                if self.cx.pointer_bits() == 32 {
                    Some(u32::MAX as u64)
                } else {
                    Some(u64::MAX)
                }
            }
            _ => None,
        };
        let Some(max) = max else { return true };
        let unsigned = matches!(self.cx.kind(ty), TyKind::Uint(_));
        if integer_literal_magnitude(raw, base)
            .is_some_and(|value| value <= max && (!unsigned || !negative || value == 0))
        {
            return true;
        }
        self.errors.push(
            Diagnostic::error(
                "E0314",
                format!(
                    "integer literal is outside the range of `{}`",
                    self.cx.display(ty)
                ),
            )
            .with_primary(span, "out of range"),
        );
        false
    }

    /// The destination integer type an untyped integer expression adopts from
    /// its surrounding context, if the context is a concrete `int`/`uint`.
    /// A folded storage initializer supplies this so literals and their
    /// arithmetic keep the declared signedness (G17).
    fn integer_expected(&self, expected: Option<TyId>) -> Option<TyId> {
        let ty = self.cx.resolve(expected?);
        match self.cx.kind(ty) {
            TyKind::Int(_) | TyKind::Uint(_) => Some(ty),
            _ => None,
        }
    }

    /// Per-position destination types for the children of an aggregate
    /// expression whose storage type is `expected`. Returns `None` for every
    /// child when `expected` cannot supply element types; `distinct`
    /// aggregates are unwrapped to their base.
    fn expected_child_types(&self, expected: Option<TyId>, count: usize) -> Vec<Option<TyId>> {
        let Some(ty) = expected else {
            return vec![None; count];
        };
        let resolved = self.cx.resolve(ty);
        match self.cx.kind(resolved).clone() {
            TyKind::Distinct(def) => self
                .tables
                .distinct_base
                .get(&def)
                .copied()
                .map(|base| self.expected_child_types(Some(base), count))
                .unwrap_or_else(|| vec![None; count]),
            TyKind::Tuple(tys) if tys.len() == count => tys.into_iter().map(Some).collect(),
            TyKind::Slice(elem) | TyKind::OwnedSlice(elem) => vec![Some(elem); count],
            TyKind::Struct(_, _) => {
                let fields =
                    type_fields_of(&self.cx, &self.tables, &self.struct_instances, resolved);
                if fields.len() != count {
                    return vec![None; count];
                }
                fields
                    .into_iter()
                    .map(|(_, field_ty)| Some(field_ty))
                    .collect()
            }
            _ => vec![None; count],
        }
    }

    /// S18 (phase 50 rev 101): the `compare` method an ordering operator lowers
    /// to must take two operands of the compared type and return `Ordering`.
    /// The lowering needs the `Less`/`Greater` variants and a third `Equal`
    /// variant for the `!Greater`/`!Less` forms, so anything else falls back to
    /// **E0301** instead of a malformed test.
    fn comparable_operator(&mut self, method: DefId, operand: TyId) -> Option<OperatorCompare> {
        let sig = self.tables.fn_sigs.get(&method).cloned()?;
        if sig.params.len() != 2
            || !self.cx.unify(sig.params[0], operand)
            || !self.cx.unify(sig.params[1], operand)
        {
            return None;
        }
        let ordering = self.cx.resolve(sig.ret);
        let TyKind::Enum(def, _) = self.cx.kind(ordering).clone() else {
            return None;
        };
        let less = self.enum_variant_by_name(def, "Less")?;
        let greater = self.enum_variant_by_name(def, "Greater")?;
        self.enum_variant_by_name(def, "Equal")?;
        Some(OperatorCompare {
            compare: method,
            ordering,
            less,
            greater,
        })
    }

    /// Phase 30 Ã‚Â§2.14Ã¢â‚¬â€œ2.17: a `vec`/`mat` defines only `+ - * /` (and unary `-`),
    /// so `%`, the bitwise operators and the shifts are not defined for it; a
    /// `simd` defines a bitwise operator only over integer lanes (Phase 31 Ã‚Â§3),
    /// never a float lane. **E0301**, the operator-not-defined diagnostic Ã¢â‚¬â€ no
    /// new code.
    fn reject_binop_for_type(&mut self, op: BinOp, ty: TyId, span: Span) {
        let resolved = self.cx.resolve(ty);
        let bitwise = matches!(
            op,
            BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr
        );
        let reason = match self.cx.kind(resolved).clone() {
            // Phase 50 Ã‚Â§3.2 (rev 82): a user type defines no operator at all.
            TyKind::Struct(..) | TyKind::Class(..) | TyKind::Interface(..) | TyKind::Enum(..) => {
                "a user type defines no operator; use a method"
            }
            TyKind::Vector(..) | TyKind::Matrix(..) if bitwise || matches!(op, BinOp::Rem) => {
                "only `+ - * /` and unary `-` are defined for vectors and matrices"
            }
            TyKind::Simd(e, _)
                if bitwise && matches!(self.cx.kind(self.cx.resolve(e)), TyKind::Float(_)) =>
            {
                "a float `simd` has no bitwise operator; use integer lanes"
            }
            _ => return,
        };
        self.errors.push(
            Diagnostic::error(
                "E0301",
                format!(
                    "`{}` is not defined for the type `{}`",
                    binop_text(op),
                    self.cx.display(resolved)
                ),
            )
            .with_primary(span, reason),
        );
    }

    /// True for the scalar/aggregate kinds the arithmetic operators accept:
    /// integers, floats, `vec`, `mat`, and `simd` (including a still-unresolved
    /// integer/float inference variable). A type parameter or an error type is
    /// left to the generic/mismatch paths.
    fn is_numeric_operand(&self, ty: TyId) -> bool {
        match self.cx.kind(self.cx.resolve(ty)) {
            TyKind::Int(_)
            | TyKind::Uint(_)
            | TyKind::Float(_)
            | TyKind::Vector(..)
            | TyKind::Matrix(..)
            | TyKind::Simd(..) => true,
            TyKind::Infer(v) => self.cx.is_int_var(*v) || self.cx.is_float_var(*v),
            _ => false,
        }
    }

    /// Unary `-` and the additive/multiplicative operators require a numeric
    /// operand (Phase 03 Ã‚Â§5.4a/b). User types already receive the
    /// operator-not-defined **E0301** from [`Self::reject_binop_for_type`], so
    /// `already_reported` keeps one diagnostic per operand; primitives such as
    /// `bool`, `string`, and `char` reach the diagnostic here.
    /// Returns `true` when it reported the operand.
    fn require_numeric_operand(
        &mut self,
        ty: TyId,
        span: Span,
        operator: &str,
        already_reported: bool,
    ) -> bool {
        let resolved = self.cx.resolve(ty);
        let kind = self.cx.kind(resolved).clone();
        if already_reported
            && matches!(
                kind,
                TyKind::Struct(..) | TyKind::Class(..) | TyKind::Interface(..) | TyKind::Enum(..)
            )
        {
            return false;
        }
        if self.is_numeric_operand(ty)
            || matches!(
                kind,
                TyKind::Awaited(_)
                    | TyKind::Param(_)
                    | TyKind::Unknown
                    | TyKind::Never
                    | TyKind::Error
            )
        {
            return false;
        }
        // A03-16: a `Result` or `T?` operand is the usual cause (a call whose
        // value was used before `try`), so the label names the extraction form.
        let label = match kind {
            TyKind::Result(..) | TyKind::Optional(_) => {
                "not numeric: extract the value first with `try <expr> else <fallback>`"
            }
            _ => "not numeric",
        };
        self.errors.push(
            Diagnostic::error(
                "E0301",
                format!(
                    "`{operator}` requires a numeric operand, but this is `{}`",
                    self.cx.display(resolved)
                ),
            )
            .with_primary(span, label),
        );
        true
    }

    /// True when `ty` resolves to `string` (A03-17: `+` on two strings).
    fn is_str_operand(&self, ty: TyId) -> bool {
        matches!(self.cx.kind(self.cx.resolve(ty)), TyKind::Str)
    }

    /// Phase 03 Ã‚Â§5.4l: a range's bounds must be numeric (and unify with each
    /// other). A non-numeric bound is **E0310**, never a silent range value.
    fn require_range_bound(&mut self, ty: TyId, span: Span) {
        let resolved = self.cx.resolve(ty);
        let kind = self.cx.kind(resolved).clone();
        let numeric = matches!(kind, TyKind::Int(_) | TyKind::Uint(_) | TyKind::Float(_))
            || match &kind {
                TyKind::Infer(v) => self.cx.is_int_var(*v) || self.cx.is_float_var(*v),
                _ => false,
            };
        if numeric
            || matches!(
                kind,
                TyKind::Awaited(_)
                    | TyKind::Param(_)
                    | TyKind::Unknown
                    | TyKind::Never
                    | TyKind::Error
            )
        {
            return;
        }
        self.errors.push(
            Diagnostic::error(
                "E0310",
                format!(
                    "a range bound must be numeric, but this is `{}`",
                    self.cx.display(resolved)
                ),
            )
            .with_primary(span, "invalid range bound"),
        );
    }

    /// Unary `~` requires an integer operand (Phase 03 Ã‚Â§5.4b). `vec`/`mat`,
    /// `simd`, and user types are left to [`Self::reject_bitnot_for_type`],
    /// which owns their more specific operator diagnostics.
    fn require_integer_operand(&mut self, ty: TyId, span: Span) {
        let resolved = self.cx.resolve(ty);
        let kind = self.cx.kind(resolved).clone();
        let integer = matches!(kind, TyKind::Int(_) | TyKind::Uint(_))
            || match &kind {
                TyKind::Infer(v) => self.cx.is_int_var(*v),
                TyKind::Simd(elem, _) => {
                    matches!(
                        self.cx.kind(self.cx.resolve(*elem)),
                        TyKind::Int(_) | TyKind::Uint(_)
                    )
                }
                _ => false,
            };
        if integer {
            return;
        }
        if matches!(
            kind,
            TyKind::Vector(..)
                | TyKind::Matrix(..)
                | TyKind::Simd(..)
                | TyKind::Struct(..)
                | TyKind::Class(..)
                | TyKind::Interface(..)
                | TyKind::Enum(..)
                | TyKind::Param(_)
                | TyKind::Unknown
                | TyKind::Never
                | TyKind::Error
        ) {
            return;
        }
        self.errors.push(
            Diagnostic::error(
                "E0301",
                format!(
                    "`~` requires an integer operand, but this is `{}`",
                    self.cx.display(resolved)
                ),
            )
            .with_primary(span, "not an integer"),
        );
    }

    /// Phase 30 Ã‚Â§2.17: unary `~` is not defined for a `vec`/`mat` (only `-` is),
    /// and no bitwise operator is defined for a float-lane `simd`. **E0301**.
    fn reject_bitnot_for_type(&mut self, ty: TyId, span: Span) {
        let resolved = self.cx.resolve(ty);
        let reason = match self.cx.kind(resolved).clone() {
            // Phase 50 Ã‚Â§3.2 (rev 82): a user type defines no operator at all.
            TyKind::Struct(..) | TyKind::Class(..) | TyKind::Interface(..) | TyKind::Enum(..) => {
                "a user type defines no operator; use a method"
            }
            TyKind::Vector(..) | TyKind::Matrix(..) => {
                "only unary `-` is defined for vectors and matrices"
            }
            TyKind::Simd(e, _) if matches!(self.cx.kind(self.cx.resolve(e)), TyKind::Float(_)) => {
                "a float `simd` has no bitwise operator; use integer lanes"
            }
            _ => return,
        };
        self.errors.push(
            Diagnostic::error(
                "E0301",
                format!(
                    "`~` is not defined for the type `{}`",
                    self.cx.display(resolved)
                ),
            )
            .with_primary(span, reason),
        );
    }

    /// Defaults an unresolved numeric inference variable to `i32`/`f64`.
    fn default_numeric(&mut self, ty: TyId) -> TyId {
        let resolved = self.cx.resolve(ty);
        let (is_int, is_float) = match self.cx.kind(resolved) {
            TyKind::Infer(v) => (self.cx.is_int_var(*v), self.cx.is_float_var(*v)),
            _ => (false, false),
        };
        if is_int {
            let i = self.cx.i32_id();
            self.cx.unify(resolved, i);
            i
        } else if is_float {
            let f = self.cx.f64_id();
            self.cx.unify(resolved, f);
            f
        } else {
            resolved
        }
    }

    /// The next wider (`widen`) or narrower (`narrow`) integer/float type.
    fn convert_elem(&mut self, elem: TyId, widen: bool) -> Option<TyId> {
        use IntTy::*;
        use UintTy::*;
        let resolved = self.cx.resolve(elem);
        let target = match self.cx.kind(resolved).clone() {
            TyKind::Int(i) => TyKind::Int(match (i, widen) {
                (I8, true) => I16,
                (I16, true) => I32,
                (I32, true) => I64,
                (I16, false) => I8,
                (I32, false) => I16,
                (I64, false) => I32,
                _ => return None,
            }),
            TyKind::Uint(u) => TyKind::Uint(match (u, widen) {
                (U8, true) => U16,
                (U16, true) => U32,
                (U32, true) => U64,
                (U16, false) => U8,
                (U32, false) => U16,
                (U64, false) => U32,
                _ => return None,
            }),
            TyKind::Float(f) => TyKind::Float(match (f, widen) {
                (FloatTy::F32, true) => FloatTy::F64,
                (FloatTy::F64, false) => FloatTy::F32,
                _ => return None,
            }),
            _ => return None,
        };
        Some(self.cx.mk(target))
    }

    fn check_unary(&mut self, op: UnOp, operand: &Expr, _span: Span) -> TyId {
        if matches!(op, UnOp::Neg) && matches!(operand.kind, ExprKind::Literal(Literal::Int { .. }))
        {
            self.negated_integer_literals.insert(operand.id);
        }
        let t = self.check_expr(operand);
        match op {
            UnOp::Not => {
                let bool_ty = self.cx.bool();
                self.expect(t, bool_ty, operand.span);
                self.cx.bool()
            }
            UnOp::Neg | UnOp::BitNot => {
                if matches!(op, UnOp::BitNot) {
                    self.reject_bitnot_for_type(t, operand.span);
                    self.require_integer_operand(t, operand.span);
                } else {
                    self.require_numeric_operand(t, operand.span, "-", false);
                }
                t
            }
        }
    }

    /// Generic **default interface** method call (`x.m<U>(args)` where `m` has a
    /// default body on an interface `x` implements), Phase 48 I1-C. Mirrors
    /// `check_generic_method_call` but additionally binds the synthetic `Self`
    /// to the concrete receiver. The monomorphization substitution order is the
    /// method's own generics followed by `Self`, matching HIR `lower_method`.
    fn check_generic_default_call(
        &mut self,
        im: &InterfaceMethod,
        recv: TyId,
        args: &[Expr],
        span: Span,
        node: NodeId,
    ) -> TyId {
        let mut map: HashMap<DefId, TyId> = HashMap::new();
        for generic in &im.sig.generics {
            let var = self.fresh_for_generic(*generic);
            map.insert(*generic, var);
        }
        if let Some(sp) = self.res.method_self.get(&im.def).copied() {
            map.insert(sp, recv);
        }
        let recv_param = im
            .sig
            .params
            .first()
            .map(|p| self.substitute(*p, &map))
            .unwrap_or_else(|| self.cx.unit());
        self.expect_coerce(recv, recv_param, span);
        let arg_params: Vec<TyId> = im
            .sig
            .params
            .get(1..)
            .unwrap_or(&[])
            .iter()
            .map(|t| self.substitute(*t, &map))
            .collect();
        if arg_params.len() != args.len() {
            self.errors.push(
                Diagnostic::error(
                    "E0303",
                    format!(
                        "this method takes {} argument(s) but {} were supplied",
                        arg_params.len(),
                        args.len()
                    ),
                )
                .with_primary(span, "wrong number of arguments"),
            );
        }
        for (index, (arg, param)) in args.iter().zip(arg_params.iter()).enumerate() {
            let access = im.sig.param_access.get(1 + index).copied();
            self.check_arg_coerced(arg, *param, arg.span, access);
        }
        // Method generic bounds (mirrors the free-function path), including a
        // parameterized bound's arguments (Phase 50 Ã‚Â§3.4).
        self.check_call_param_bounds(&im.sig.generics, &map, span);
        self.check_method_where_clause(im.def, &map, &HashMap::new(), span);
        let method_substs: Vec<TyId> = im
            .sig
            .generics
            .iter()
            .map(|g| self.cx.resolve(map[g]))
            .collect();
        self.default_calls
            .insert(node, (im.def, recv, method_substs.clone()));
        let substs: GenericArgs = GenericArgs::types_only(
            method_substs
                .iter()
                .cloned()
                .chain(std::iter::once(recv))
                .collect(),
        );
        if !self
            .instances
            .iter()
            .any(|(d, s)| *d == im.def && s == &substs)
        {
            self.instances.push((im.def, substs));
        }
        let ret = self.substitute(im.sig.ret, &map);
        self.types.insert(node, ret);
        ret
    }

    /// Checks a generic call site against the callee's `where` clause
    /// (Phase 42, Layer A; **E4201** on violation).
    fn check_where_clause(
        &mut self,
        def: DefId,
        env: &HashMap<DefId, TyId>,
        const_env: &HashMap<u32, crate::const_generic::ConstTerm>,
        span: Span,
    ) {
        let Some(clause) = self.tables.where_clauses.get(&def).cloned() else {
            return;
        };
        match self.eval_predicate(&clause, env, const_env) {
            Some(true) => {}
            Some(false) => self.errors.push(
                Diagnostic::error(
                    "E4201",
                    "the `where` constraint of this function is not satisfied",
                )
                .with_primary(span, "constraint not satisfied"),
            ),
            None => {
                // A still-generic operand **defers** the decision to the caller,
                // which must guarantee the property itself Ã¢â‚¬â€ the same rule a
                // method gets (**E4804**). Without this the deferral was never
                // rechecked, so a `where` on a generic operand was accepted even
                // when no caller guaranteed it. A non-`Param` operand (or a
                // non-`Property` formula) stays lenient, as before.
                if let PredicateExpr::Property { ty, name, .. } = &clause {
                    if let Some(operand) = self.predicate_operand_ty(ty, env) {
                        if matches!(self.cx.kind(self.cx.resolve(operand)), TyKind::Param(_)) {
                            let guaranteed = self
                                .current_callable
                                .and_then(|caller| self.tables.where_clauses.get(&caller).cloned())
                                .is_some_and(|caller_clause| {
                                    self.caller_guarantees_property(&caller_clause, operand, name)
                                });
                            if !guaranteed {
                                self.errors.push(
                                    Diagnostic::error(
                                        "E4201",
                                        "the `where` constraint of this function is not satisfied",
                                    )
                                    .with_primary(span, "constraint not deferred to this caller"),
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    /// Phase 55 §2.3 item 6: the arm a `when` over an item handle selects in the
    /// current iteration (`Some(None)` is the `else`), or `None` when the `when`
    /// does not read a handle, or is not decidable here (then every arm is
    /// checked as usual).
    fn item_when_selection(&mut self, arms: &[(PredicateExpr, Block)]) -> Option<Option<usize>> {
        if self.items.is_empty() {
            return None;
        }
        if !arms
            .iter()
            .any(|(predicate, _)| self.predicate_reads_item_handle(predicate))
        {
            return None;
        }
        for (index, (predicate, _)) in arms.iter().enumerate() {
            match self.eval_predicate(predicate, &HashMap::new(), &HashMap::new()) {
                Some(true) => return Some(Some(index)),
                Some(false) => {}
                None => return None,
            }
        }
        Some(None)
    }

    /// Rewrites a type, replacing generic parameters using `map`.
    fn substitute(&mut self, ty: TyId, map: &HashMap<DefId, TyId>) -> TyId {
        substitute_type(&mut self.cx, ty, map)
    }

    /// Rewrites a type, replacing generic parameters using `map` and const
    /// parameters using `const_map` (phase-54 symbolic-const layer 4b).
    fn substitute_const(
        &mut self,
        ty: TyId,
        map: &HashMap<DefId, TyId>,
        const_map: &HashMap<u32, crate::const_generic::ConstTerm>,
    ) -> TyId {
        let ty = substitute_type_consts(&mut self.cx, ty, map, const_map);
        // Phase 54 Ã‚Â§2.3 item 1 / 1b: fold a now-concrete `SizeOf`/`AlignOf`
        // length the substitution exposed.
        materialize_type_consts(&mut self.cx, &self.tables, ty)
    }

    /// The result type of a `TypeMeta` query.
    fn meta_result_ty(&mut self, field: MetaField) -> TyId {
        match meta_field_result(field) {
            MetaResult::Int => self.cx.i64_id(),
            MetaResult::Str => self.cx.str_id(),
            MetaResult::Bool => self.cx.bool(),
        }
    }

    /// Phase 22 rev N: an explicit-type-argument call whose callee is a
    /// type-reference resolving to a *value* (`size_of<T>()`, `f<T>(args)`).
    /// The last path segment's arguments are the call's type arguments.
    fn check_explicit_type_ref_call(
        &mut self,
        def: DefId,
        type_ref: &TypeRef,
        args: &[Expr],
        span: Span,
        node: NodeId,
        callee: &Expr,
    ) -> TyId {
        let Some(segment) = (match &type_ref.kind {
            TypeRefKind::Path { segments } => segments.last(),
            _ => None,
        }) else {
            return self.cx.error();
        };
        let name = segment.name.clone();
        let targs = segment.args.clone();
        if matches!(self.defs.get(def).kind, DefKind::BuiltinFn) {
            return self.check_explicit_type_call(name.as_ref(), &targs, args, span, node);
        }
        let Some(sig) = self.tables.fn_sigs.get(&def).cloned() else {
            self.errors.push(
                Diagnostic::error("E3506", format!("`{name}` is not callable"))
                    .with_primary(span, "not a function"),
            );
            return self.cx.error();
        };
        self.check_generic_call(def, &sig, args, span, node, callee)
    }

    fn check_explicit_type_call(
        &mut self,
        name: &str,
        targs: &[TypeRef],
        args: &[Expr],
        span: Span,
        node: NodeId,
    ) -> TyId {
        if targs.len() != 1 {
            self.errors.push(
                Diagnostic::error(
                    "E3506",
                    format!("`{name}::<T>()` takes exactly one type argument"),
                )
                .with_primary(span, "wrong arity"),
            );
            return self.cx.error();
        }
        let of = self.lower_type(&targs[0]);
        self.types.insert(targs[0].id, of);
        self.check_type_member(name, None, of, args, span, node)
    }

    // ponytail: prove direct zeroes, local copies, and builtin constructors;
    // add general constant propagation when it exists.
    fn statically_zero_address(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Literal(Literal::Int { .. }) => constant_int(expr) == Some(0),
            ExprKind::Path(_) => self.res.def_of(expr.id).is_some_and(|def| {
                self.zero_value_locals.contains(&def)
                    || (self.defs.get(def).kind == DefKind::Const
                        && matches!(self.tables.const_values.get(&def), Some(ConstVal::Int(0))))
            }),
            ExprKind::Unary {
                op: ast::UnOp::Neg,
                operand,
            } => self.statically_zero_address(operand),
            ExprKind::Binary {
                op: BinOp::Add | BinOp::Sub | BinOp::BitOr | BinOp::BitXor,
                lhs,
                rhs,
            } => self.statically_zero_address(lhs) && self.statically_zero_address(rhs),
            ExprKind::Call { callee, args } if args.len() == 1 => {
                let ExprKind::Field { base, name, .. } = &callee.kind else {
                    return false;
                };
                if !matches!(name.as_ref(), "from_address" | "from_ptr") {
                    return false;
                }
                let ExprKind::TypeRef(ty) = &base.kind else {
                    return false;
                };
                self.res.def_of(ty.id).is_some_and(|def| {
                    let info = self.defs.get(def);
                    info.kind == DefKind::BuiltinType
                        && matches!(info.name.as_ref(), "Ptr" | "NonNull")
                        && self.statically_zero_address(&args[0])
                })
            }
            _ => false,
        }
    }

    /// Phase 50 P50-I3-R1: a call on a *value* receiver with explicit type
    /// arguments (`x.member<T,\u2026>(args)`; the parser reads it as a type receiver
    /// because `<` after a dotted path is ambiguous). v1 supports the ordinary
    /// pointer re-typing `cast<U>`; a field-path receiver is not supported.
    fn check_value_receiver_type_args(
        &mut self,
        receiver: DefId,
        type_ref: &TypeRef,
        args: &[Expr],
        span: Span,
        node: NodeId,
    ) -> TyId {
        let TypeRefKind::Path { segments } = &type_ref.kind else {
            return self.cx.error();
        };
        let Some(segment) = segments.last() else {
            return self.cx.error();
        };
        let member = segment.name.clone();
        let type_args = segment.args.clone();
        let base_ty = match self.defs.get(receiver).kind {
            DefKind::Global => self.tables.global_tys.get(&receiver).copied(),
            _ => self.local_types.get(&receiver).copied(),
        };
        let Some(mut recv_ty) = base_ty else {
            self.errors.push(
                Diagnostic::error("E0302", "this receiver has no usable type")
                    .with_primary(span, "unknown receiver type"),
            );
            return self.cx.error();
        };
        // Phase 50 P50-I3-R1: a receiver written as a field path
        // (`self.ptr.cast<U>()`). The parser reads `a.b.member<T>` as a type
        // receiver, so the segments between the base binding and the member are
        // field projections: resolve them here and record the chain for the
        // lowering, which rebuilds the place rather than the base binding.
        let projections = segments.len().saturating_sub(2);
        if projections > 0 {
            let mut fields: Vec<(DefId, TyId)> = Vec::with_capacity(projections);
            for segment in segments.iter().skip(1).take(projections) {
                let Some((field_def, field_ty)) = self.project_field(recv_ty, &segment.name) else {
                    self.errors.push(
                        Diagnostic::error(
                            "E0302",
                            format!("no field `{}` on this receiver", segment.name),
                        )
                        .with_primary(span, "unknown field"),
                    );
                    return self.cx.error();
                };
                fields.push((field_def, field_ty));
                recv_ty = field_ty;
            }
            self.value_receiver_fields.insert(node, fields);
        }
        if member.as_ref() == "cast" {
            return self.check_pointer_cast(recv_ty, &type_args, args, span, node);
        }
        self.errors.push(
            Diagnostic::error(
                "E3506",
                format!("`{member}` does not accept explicit type arguments"),
            )
            .with_primary(span, "unsupported type arguments"),
        );
        self.cx.error()
    }

    /// The ordinary pointer re-typing `cast<U>()` (\u00a74.2, **P50-I3-R1**): it
    /// preserves the address and establishes **no** new authority \u2014 not
    /// non-nullness, alignment, lifetime, initialization, ownership, or
    /// dereference (Phase 40's `trusted` `Ptr<U>.from_ptr(p)` is the separate,
    /// audited raw route). `Ptr<T>.cast<U>` yields `Ptr<U>`; `NonNull<T>.cast<U>`
    /// yields `NonNull<U>` because the non-null invariant is preserved, never
    /// created.
    fn check_pointer_cast(
        &mut self,
        receiver: TyId,
        type_args: &[TypeRef],
        args: &[Expr],
        span: Span,
        node: NodeId,
    ) -> TyId {
        if !args.is_empty() {
            self.errors.push(
                Diagnostic::error("E3506", "`cast<U>()` takes no value arguments")
                    .with_primary(span, "wrong arity"),
            );
            return self.cx.error();
        }
        if type_args.len() != 1 {
            self.errors.push(
                Diagnostic::error(
                    "E3506",
                    format!(
                        "`cast<U>()` takes exactly one type argument, but {} were supplied",
                        type_args.len()
                    ),
                )
                .with_primary(span, "wrong number of type arguments"),
            );
            return self.cx.error();
        }
        let of = self.lower_type(&type_args[0]);
        self.types.insert(type_args[0].id, of);
        let result = match self.cx.kind(self.cx.resolve(receiver)).clone() {
            TyKind::Ptr(_) => Some(self.cx.mk(TyKind::Ptr(of))),
            TyKind::NonNull(_) => Some(self.cx.mk(TyKind::NonNull(of))),
            _ => None,
        };
        match result {
            Some(ty) => {
                self.types.insert(node, ty);
                ty
            }
            None => {
                self.errors.push(
                    Diagnostic::error(
                        "E0302",
                        "`cast` requires a `Ptr<T>` or `NonNull<T>` receiver",
                    )
                    .with_primary(span, "not a raw pointer"),
                );
                self.cx.error()
            }
        }
    }

    /// Phase 22 rev 6: a type-as-receiver member call with explicit type
    /// arguments (`Type.member<T,Ã¢â‚¬Â¦>(args)`, e.g. `Layout.of<i32>()`). Only an
    /// associated function takes explicit type arguments today.
    fn check_type_member_typed(
        &mut self,
        name: &str,
        of: TyId,
        type_args: &[TypeRef],
        args: &[Expr],
        span: Span,
        node: NodeId,
    ) -> TyId {
        let owner = type_def(&self.cx, of).or_else(|| {
            crate::tables::builtin_type_def(self.defs, self.cx.kind(self.cx.resolve(of)))
        });
        if let Some(def) = owner {
            let static_mdef = self
                .tables
                .extension_candidates
                .get(&(def, symbol::sym(name)))
                .and_then(|candidates| {
                    candidates
                        .iter()
                        .find(|mdef| self.tables.static_methods.contains(mdef))
                        .copied()
                });
            if let Some(mdef) = static_mdef {
                return self.check_static_extension_call(
                    name,
                    mdef,
                    of,
                    args,
                    span,
                    node,
                    Some(type_args),
                );
            }
        }
        self.errors.push(
            Diagnostic::error(
                "E3506",
                format!("`{name}` does not accept explicit type arguments"),
            )
            .with_primary(span, "unsupported type arguments"),
        );
        self.cx.error()
    }

    fn check_type_member(
        &mut self,
        name: &str,
        name_span: Option<Span>,
        of: TyId,
        args: &[Expr],
        span: Span,
        node: NodeId,
    ) -> TyId {
        // User-defined enum construction `Enum.Variant(args)` (G07 core,
        // Phase 46 rev 2): a member name that matches a declared variant
        // builds the enum value. Non-variant names fall through to the
        // builtin member handling below unchanged.
        if let TyKind::Enum(def, _) = self.cx.kind(self.cx.resolve(of)).clone() {
            if let Some(variant) = self.enum_variant_by_name(def, name) {
                // The variant name is a use of its declaration (LSP F3a); the
                // `T::<…>(…)` form has no exact member span and stays coarse.
                self.field_accesses.push(resolve::UseSite {
                    def: variant,
                    node,
                    span: name_span.unwrap_or(span),
                    exact: name_span.is_some(),
                    kind: resolve::UseKind::Variant,
                    via_alias: false,
                });
                // A structured variant is built only with its field list (phase-46 P46.2.u2).
                if self.tables.variant_field_names.contains_key(&variant) {
                    self.errors.push(
                        Diagnostic::error(
                            "E0307",
                            format!(
                                "variant `{name}` has named fields; write `{name} {{ Ã¢â‚¬Â¦ }}`"
                            ),
                        )
                        .with_primary(span, "positional arguments"),
                    );
                    return self.cx.error();
                }
                return self.check_enum_ctor(def, of, variant, name, args, span);
            }
        }
        if let Some(ty) = self.check_type_member_receiverless(name, of, args, span, node) {
            return ty;
        }
        if let Some(ty) = self.check_type_member_descriptors(name, of, args, span) {
            return ty;
        }
        let mut name = name;
        if let Some(ty) = self.check_type_member_builtin(&mut name, of, args, span) {
            return ty;
        }
        if let Some(ty) = self.check_type_member_casts(name, of, args, span) {
            return ty;
        }
        if let Some(ty) = self.check_type_member_raw(name, of, args, span) {
            return ty;
        }
        match name {
            "typeid" | "size_of" | "align_of" | "type_name" if args.is_empty() => {
                if matches!(name, "size_of" | "align_of")
                    && self.reject_incomplete_layout(of, span, name)
                {
                    return self.cx.error();
                }
                match name {
                    "type_name" => self.cx.str_id(),
                    // A layout quantity is a `usize` Ã¢â‚¬â€ the Phase 40 Ã‚Â§3 `Layout`
                    // shape (`Layout.of<T>()` is `{ size_of<T>(), align_of<T>() }`).
                    "size_of" | "align_of" => self.cx.mk(TyKind::Uint(UintTy::U64)),
                    _ => self.cx.i64_id(),
                }
            }
            "typeid" | "size_of" | "align_of" | "type_name" => {
                self.errors.push(
                    Diagnostic::error("E3506", format!("`{name}::<T>()` takes no value arguments"))
                        .with_primary(span, "wrong arity"),
                );
                self.cx.error()
            }
            _ => {
                // An unknown member on an enum is an unresolved variant
                // (E0208, the frozen unresolved-variant code) rather than a
                // confusing arity message; builtin members matched above.
                if let TyKind::Enum(_, _) = self.cx.kind(self.cx.resolve(of)).clone() {
                    self.errors.push(
                        Diagnostic::error(
                            "E0208",
                            format!("unresolved variant `{name}` on this enum"),
                        )
                        .with_primary(span, "no such variant"),
                    );
                    return self.cx.error();
                }
                self.errors.push(
                    Diagnostic::error(
                        "E3506",
                        format!("`{name}` does not accept explicit type arguments"),
                    )
                    .with_primary(span, "unsupported type arguments"),
                );
                self.cx.error()
            }
        }
    }

    /// **E4007** (P40.4.13, A40-07): a raw operation on a zero-size element has
    /// no address, offset or length to describe, so every `raw_*`/
    /// `from_raw_parts` form rejects it. Returns `true` when it reported.
    fn reject_zero_size_raw(&mut self, name: &str, of: TyId, span: Span) -> bool {
        if size_align(&self.tables, &self.cx, of).0 != 0 {
            return false;
        }
        self.errors.push(
            Diagnostic::error(
                "E4007",
                format!("`{name}` requires a valid (non-zero-size) layout"),
            )
            .with_primary(span, "zero-size pointee"),
        );
        true
    }

    /// Phase 51 Ã‚Â§7.1 (P51-09): resolves a leading-`.` **contextual enum value**
    /// (`file.decode(.base64)`) against the type its position expects. Resolving it
    /// here, where the expectation is known, is what makes that type authoritative:
    /// a bare-name lookup would pick whichever enum bound the variant name first.
    ///
    /// Returns `true` when `value` is such a value and the expectation answered it,
    /// including the rejections, which are reported here: **E0208** for a name the
    /// expected enum does not declare, **E0307** for a payload variant written
    /// without its arguments, and **E0301** when the expectation is not an enum.
    /// An expectation that has not arrived yet (an unresolved inference variable)
    /// leaves the value pending so `finish` reports it once as **E0306**.
    fn resolve_contextual_value(&mut self, value: &Expr, expected: TyId) -> bool {
        let Some(pos) = self
            .contextual_values
            .iter()
            .position(|(id, _, _)| *id == value.id)
        else {
            return false;
        };
        let (_, name, span) = self.contextual_values.remove(pos);
        let expected = self.cx.resolve(expected);
        match self.cx.kind(expected).clone() {
            TyKind::Enum(def, _) => {
                let Some(variant) = self.enum_variant_by_name(def, &name) else {
                    self.errors.push(
                        Diagnostic::error(
                            "E0208",
                            format!("unresolved variant `{name}` on this enum"),
                        )
                        .with_primary(span, "no such variant"),
                    );
                    self.types.insert(value.id, self.cx.error());
                    return true;
                };
                let name_span = match &value.kind {
                    ExprKind::ContextualVariant { name_span, .. } => *name_span,
                    _ => span,
                };
                self.field_accesses.push(resolve::UseSite {
                    def: variant,
                    node: value.id,
                    span: name_span,
                    exact: true,
                    kind: resolve::UseKind::Variant,
                    via_alias: false,
                });
                let payloads = self
                    .tables
                    .variant_tys
                    .get(&variant)
                    .cloned()
                    .unwrap_or_default();
                if !payloads.is_empty() {
                    self.errors.push(
                        Diagnostic::error(
                            "E0307",
                            format!(
                                "variant `{name}` takes {} argument(s); write `{name}(Ã¢â‚¬Â¦)`",
                                payloads.len(),
                            ),
                        )
                        .with_primary(span, "missing variant arguments"),
                    );
                    self.types.insert(value.id, self.cx.error());
                    return true;
                }
                // Mirror the `Enum.Variant` fieldless path: fresh inference
                // variables stand in for the enum's own parameters when the
                // expectation is still generic.
                let (_, result_substs) = self.enum_receiver_substs(def, expected);
                let ty = if result_substs.is_empty() {
                    expected
                } else {
                    let resolved: Vec<TyId> =
                        result_substs.iter().map(|t| self.cx.resolve(*t)).collect();
                    let ty = self.cx.mk(TyKind::Enum(
                        def,
                        GenericArgs {
                            types: resolved,
                            consts: self.enum_constants(expected),
                        },
                    ));
                    self.record_struct_instance(def, ty);
                    ty
                };
                self.types.insert(value.id, ty);
                true
            }
            // No expectation yet (an unresolved inference variable) or checking
            // already failed: stay pending, so `finish` reports the unannotated
            // form once rather than a second diagnostic here.
            TyKind::Infer(_) | TyKind::Unknown | TyKind::Error => false,
            _ => {
                let text = self.display_type(expected);
                self.errors.push(
                    Diagnostic::error(
                        "E0301",
                        format!(
                            "mismatched types: expected `{text}`, found a contextual enum value `.{name}`"
                        ),
                    )
                    .with_primary(span, "not an enum"),
                );
                self.types.insert(value.id, self.cx.error());
                true
            }
        }
    }

    /// Looks up the variant named `name` of enum `def` (G07 core).
    fn enum_variant_by_name(&self, def: DefId, name: &str) -> Option<DefId> {
        find_enum_variant(self.defs, &self.tables, def, &symbol::sym(name))
    }

    fn enum_constants(&self, ty: TyId) -> crate::const_generic::ConstSubsts {
        match self.cx.kind(self.cx.resolve(ty)) {
            TyKind::Enum(_, args) => args.consts.clone(),
            _ => Default::default(),
        }
    }

    /// Receiver substitution for enum construction (G07 core): fresh
    /// inference variables where the receiver still carries the enum's own
    /// generic parameters (`Box.Red`), the concrete substitution otherwise
    /// (`Box<i32>.Red`). Returns the substitution map and the result
    /// substitutions.
    fn enum_receiver_substs(&mut self, def: DefId, of: TyId) -> (HashMap<DefId, TyId>, Vec<TyId>) {
        let substs = match self.cx.kind(self.cx.resolve(of)).clone() {
            TyKind::Enum(d, s) if d == def => s,
            _ => return (HashMap::new(), Vec::new()),
        };
        let generics = self
            .tables
            .enum_generics
            .get(&def)
            .cloned()
            .unwrap_or_default();
        let mut map: HashMap<DefId, TyId> = HashMap::new();
        let mut result_substs: Vec<TyId> = Vec::new();
        for (generic, sub) in generics
            .iter()
            .filter(|p| !self.tables.const_param_defs.contains(*p))
            .zip(substs.types().iter())
        {
            let sub = self.cx.resolve(*sub);
            if matches!(self.cx.kind(sub), TyKind::Param(g) if g == generic) {
                let fresh = self.cx.fresh();
                map.insert(*generic, fresh);
                result_substs.push(fresh);
            } else {
                map.insert(*generic, sub);
                result_substs.push(sub);
            }
        }
        (map, result_substs)
    }

    /// Checks `Enum.Variant(args)` construction (G07 core, Phase 46 rev 2):
    /// payload arity against the variant declaration (E0307 shape),
    /// per-argument check with generic substitution (E0301 shape).
    /// `of` is the resolved receiver type; the result is `Enum(def, substs)`
    /// with inference when the receiver still carries the enum's own generic
    /// parameters (`Box.Red(x)`), or the concrete substitution otherwise
    /// (`Box<i32>.Red(x)`).
    fn check_enum_ctor(
        &mut self,
        def: DefId,
        of: TyId,
        variant: DefId,
        name: &str,
        args: &[Expr],
        span: Span,
    ) -> TyId {
        let (map, result_substs) = self.enum_receiver_substs(def, of);
        let constants = self.decl_const_map(of);
        let generics = self
            .tables
            .enum_generics
            .get(&def)
            .cloned()
            .unwrap_or_default();
        let declared = self
            .tables
            .variant_tys
            .get(&variant)
            .cloned()
            .unwrap_or_default();
        if declared.len() != args.len() {
            self.errors.push(
                Diagnostic::error(
                    "E0307",
                    format!(
                        "variant `{name}` takes {} argument(s) but {} were supplied",
                        declared.len(),
                        args.len()
                    ),
                )
                .with_primary(span, "wrong number of arguments"),
            );
        }
        for (arg, fty) in args.iter().zip(declared.iter()) {
            let at = self.check_expr(arg);
            // Phase 40 P40.4.10: a variant payload owns its value.
            self.reject_fixed_address_move(arg, at);
            // Phase 54 Ã‚Â§2.7 item 2 / rev 5: a variant payload owns its value.
            self.reject_consuming_element_move(arg, arg.span);
            let inst = self.substitute_const(*fty, &map, &constants);
            self.expect_coerce_value(arg, at, inst, arg.span);
        }
        let ty = if generics.is_empty() {
            self.tables
                .enum_tys
                .get(&def)
                .copied()
                .unwrap_or_else(|| self.cx.error())
        } else {
            let resolved: Vec<TyId> = result_substs.iter().map(|t| self.cx.resolve(*t)).collect();
            self.cx.mk(TyKind::Enum(
                def,
                GenericArgs {
                    types: resolved,
                    consts: self.enum_constants(of),
                },
            ))
        };
        self.record_struct_instance(def, ty);
        ty
    }

    /// True when `expr` is `address_of(local)` for a frame local, or a local initialised from
    /// one (Phase 40 Ã‚Â§7, E4012), also through `+`, `-`, `|` and `^` with any other operand
    /// (`a + 8`: the result still points into the frame). It follows canonical builtin
    /// pointer/place construction, not arbitrary calls or stores.
    fn is_stack_address(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Path(_) => self
                .res
                .def_of(expr.id)
                .is_some_and(|d| self.stack_address_locals.contains(&d)),
            ExprKind::Call { callee, args } if args.len() == 1 && self.is_address_of(callee) => {
                self.place_root_def(&args[0])
                    .is_some_and(|d| self.stack_locals.contains(&d))
            }
            ExprKind::Call { args, .. } if args.len() == 1 && self.is_place_builtin_call(expr) => {
                self.is_stack_address(&args[0])
            }
            ExprKind::Call { callee, args } if args.len() == 1 => {
                let ExprKind::Field { base, name, .. } = &callee.kind else {
                    return false;
                };
                let ExprKind::TypeRef(ty) = &base.kind else {
                    return false;
                };
                matches!(name.as_ref(), "from_address" | "from_ptr")
                    && self.res.def_of(ty.id).is_some_and(|def| {
                        self.defs.get(def).kind == DefKind::BuiltinType
                            && matches!(self.defs.get(def).name.as_ref(), "Ptr" | "NonNull")
                    })
                    && self.is_stack_address(&args[0])
            }
            ExprKind::Binary {
                op: BinOp::Add | BinOp::Sub | BinOp::BitOr | BinOp::BitXor,
                lhs,
                rhs,
            } => self.is_stack_address(lhs) || self.is_stack_address(rhs),
            _ => false,
        }
    }

    /// True when `callee` names the builtin `address_of`.
    fn is_address_of(&self, callee: &Expr) -> bool {
        if !matches!(callee.kind, ExprKind::Path(_)) {
            return false;
        }
        self.res.def_of(callee.id).is_some_and(|def| {
            let info = self.defs.get(def);
            info.kind == DefKind::BuiltinFn && info.name.as_ref() == "address_of"
        })
    }

    /// Decomposes an address expression into its base expression and a known
    /// compile-time byte offset, for the `raw_copy`/`raw_move` overlap obligation
    /// (E4008): `address_of(place)`, `ptr.address()`, and `+`/`-` by an integer
    /// literal fold into `(base, offset)`. Any other expression is its own base
    /// with offset `0` (the syntactic identity case). Returns `None` when the
    /// offset is not a constant.
    fn address_region<'e>(&self, e: &'e Expr) -> Option<(&'e Expr, i64)> {
        match &e.kind {
            ExprKind::Binary {
                op: BinOp::Add,
                lhs,
                rhs,
            } => {
                if let Some(k) = constant_int(rhs) {
                    let (base, off) = self.address_region(lhs)?;
                    Some((base, off.checked_add(k)?))
                } else if let Some(k) = constant_int(lhs) {
                    let (base, off) = self.address_region(rhs)?;
                    Some((base, off.checked_add(k)?))
                } else {
                    None
                }
            }
            ExprKind::Binary {
                op: BinOp::Sub,
                lhs,
                rhs,
            } => {
                let k = constant_int(rhs)?;
                let (base, off) = self.address_region(lhs)?;
                Some((base, off.checked_sub(k)?))
            }
            ExprKind::Call { callee, args } => {
                if args.len() == 1 && self.is_address_of(callee) {
                    return Some((&args[0], 0));
                }
                if args.is_empty() {
                    if let ExprKind::Field { base, name, .. } = &callee.kind {
                        if name.as_ref() == "address" {
                            return Some((base, 0));
                        }
                    }
                }
                Some((e, 0))
            }
            _ => Some((e, 0)),
        }
    }

    /// Do the `count`-byte ranges at the addresses `a` and `b` overlap? Only
    /// answered when both addresses name the same base with a known compile-time
    /// offset and `count` is a known constant; otherwise the obligation is not
    /// provable here and nothing is reported (E4008).
    fn raw_ranges_overlap(&self, a: &Expr, b: &Expr, count: &Expr) -> bool {
        let Some(len) = constant_int(count) else {
            return false;
        };
        let Some((base_a, off_a)) = self.address_region(a) else {
            return false;
        };
        let Some((base_b, off_b)) = self.address_region(b) else {
            return false;
        };
        if !self.same_address_expr(base_a, base_b) {
            return false;
        }
        // Half-open byte intervals `[offset, offset + len)` on the same base.
        let (Some(end_a), Some(end_b)) = (off_a.checked_add(len), off_b.checked_add(len)) else {
            return false;
        };
        off_a < end_b && off_b < end_a
    }

    /// Syntactic address identity: do `a` and `b` denote the same memory
    /// location? Used for the `raw_copy`/`raw_move` overlap obligation (E4008).
    fn same_address_expr(&self, a: &Expr, b: &Expr) -> bool {
        match (&a.kind, &b.kind) {
            (ExprKind::Path(_), ExprKind::Path(_)) => {
                match (self.res.def_of(a.id), self.res.def_of(b.id)) {
                    (Some(x), Some(y)) => x == y,
                    _ => false,
                }
            }
            (
                ExprKind::Field {
                    base: ba, name: na, ..
                },
                ExprKind::Field {
                    base: bb, name: nb, ..
                },
            ) => na == nb && self.same_address_expr(ba, bb),
            (
                ExprKind::Call {
                    callee: ca,
                    args: aa,
                },
                ExprKind::Call {
                    callee: cb,
                    args: ab,
                },
            ) => {
                aa.len() == ab.len()
                    && self.same_address_expr(ca, cb)
                    && aa
                        .iter()
                        .zip(ab.iter())
                        .all(|(x, y)| self.same_address_expr(x, y))
            }
            (ExprKind::Literal(x), ExprKind::Literal(y)) => format!("{x:?}") == format!("{y:?}"),
            _ => false,
        }
    }

    /// True when `e` constructs a value in place (`T(Ã¢â‚¬Â¦)` / `T { Ã¢â‚¬Â¦ }`) rather than
    /// naming a pre-existing live value (Phase 40 `pin` obligation).
    fn is_direct_construction(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::StructLit { .. } | ExprKind::TypeRef(_) => true,
            ExprKind::Call { callee, .. } => match &callee.kind {
                ExprKind::TypeRef(_) => true,
                ExprKind::Path(_) => self
                    .res
                    .def_of(callee.id)
                    .map(|d| {
                        matches!(
                            self.defs.get(d).kind,
                            DefKind::Struct
                                | DefKind::Class
                                | DefKind::Enum
                                | DefKind::Distinct
                                | DefKind::BuiltinType
                        )
                    })
                    .unwrap_or(false),
                _ => false,
            },
            _ => false,
        }
    }

    /// Canonicalizes a `TypeSet<Ã¢â‚¬Â¦>` element list: resolves, dedups, and sorts by
    /// `TyId` so that equal sets share one type identity (Phase 41).
    fn canonical_type_set(&mut self, elems: Vec<TyId>) -> TyId {
        let mut resolved: Vec<TyId> = elems.into_iter().map(|e| self.cx.resolve(e)).collect();
        resolved.sort_by_key(|e| e.0);
        resolved.dedup();
        self.cx.mk(TyKind::TypeSet(resolved))
    }

    /// True when `ty` is, or physically contains, a `Pinned<T>` value handle.
    fn contains_pinned(&mut self, ty: TyId) -> bool {
        self.contains_pinned_inner(ty, &mut Vec::new())
    }

    fn contains_pinned_inner(&mut self, ty: TyId, visited: &mut Vec<DefId>) -> bool {
        let resolved = self.cx.resolve(ty);
        match self.cx.kind(resolved).clone() {
            TyKind::Pinned(_) => true,
            TyKind::Array(e, _)
            | TyKind::Slice(e)
            | TyKind::OwnedSlice(e)
            | TyKind::Optional(e)
            | TyKind::Range(e, _)
            | TyKind::RangeTo(e, _)
            | TyKind::RangeFrom(e)
            | TyKind::Vector(e, _)
            | TyKind::Simd(e, _)
            | TyKind::Matrix(e, _, _)
            | TyKind::QualifiedOutput(e, _)
            | TyKind::PackElement(e, _) => self.contains_pinned_inner(e, visited),
            TyKind::Result(a, b) => {
                self.contains_pinned_inner(a, visited) || self.contains_pinned_inner(b, visited)
            }
            TyKind::Tuple(elems) => elems
                .iter()
                .any(|e| self.contains_pinned_inner(*e, visited)),
            TyKind::PackTuple { fixed, pack } => {
                fixed
                    .iter()
                    .any(|e| self.contains_pinned_inner(*e, visited))
                    || pack
                        .map(|p| self.contains_pinned_inner(p, visited))
                        .unwrap_or(false)
            }
            TyKind::Struct(def, _) | TyKind::Enum(def, _) => {
                if visited.contains(&def) {
                    return false;
                }
                visited.push(def);
                let fields =
                    type_fields_of(&self.cx, &self.tables, &self.struct_instances, resolved);
                let found = fields
                    .iter()
                    .any(|(_, f)| self.contains_pinned_inner(*f, visited));
                visited.pop();
                found
            }
            _ => false,
        }
    }

    /// Phase 40 Ã‚Â§6.1 / design `address-pinning-relocation.md` Ã‚Â§53: a raw
    /// relocation/read must not silently revoke the address guarantee of a
    /// non-movable (`@fixed_address`) or `Pinned` element. Reuses the codes of
    /// the sibling operations Ã¢â‚¬â€ `move_range`/`relocate` use **E3701** for a
    /// non-movable element and **E4006** for a pinned value Ã¢â‚¬â€ so no new code is
    /// allocated. Returns the error type to short-circuit when rejected.
    fn raw_element_address_guarantee(&mut self, name: &str, of: TyId, span: Span) -> Option<TyId> {
        if self.contains_pinned(of) {
            self.errors.push(
                Diagnostic::error("E4006", format!("cannot `{name}` a pinned value"))
                    .with_primary(span, "value is pinned"),
            );
            return Some(self.cx.error());
        }
        if !derive_relocation_of(&self.cx, &self.tables, &self.struct_instances, of).movable {
            self.errors.push(
                Diagnostic::error(
                    "E3701",
                    format!("cannot `{name}` a non-movable element type"),
                )
                .with_primary(span, "element type is not movable"),
            );
            return Some(self.cx.error());
        }
        None
    }

    /// If `base` denotes a **type** (a type path, possibly generic, or a bare
    /// type name resolving in the type namespace), returns its `TyId`.
    fn type_receiver_ty(&mut self, base: &Expr) -> Option<TyId> {
        match &base.kind {
            // Phase 55 §2.1 item 4: `f.Type` denotes the current field's type, so
            // `f.Type.Size` and `f.Type.Copyable` are type-member accesses.
            ExprKind::Field {
                base: handle, name, ..
            } if name.as_ref() == "Type" => {
                if let Some(handle) = self.field_handle_of(handle) {
                    return Some(self.field_context(handle)?.field.ty);
                }
                // Phase 55 §2.3 item 5: `c.Type` is the current member's type, and
                // only a type member has one (E5505 otherwise).
                let item = self.item_handle_of(handle)?;
                let context = self.item_context(item)?;
                if context.member.kind == ItemMemberKind::Type {
                    Some(self.ty_of_def(context.member.def))
                } else {
                    self.errors.push(
                        Diagnostic::error(
                            "E5505",
                            format!(
                                "`{}` is not a type, so `c.Type` has no type",
                                context.member.name
                            ),
                        )
                        .with_primary(handle.span, "not a type member"),
                    );
                    Some(self.cx.error())
                }
            }
            ExprKind::TypeRef(type_ref) => Some(self.lower_type(type_ref)),
            ExprKind::Path(_) => {
                let def = self.res.def_of(base.id)?;
                match self.defs.get(def).kind {
                    DefKind::Struct
                    | DefKind::Enum
                    | DefKind::Class
                    | DefKind::Interface
                    | DefKind::Distinct
                    | DefKind::BuiltinType
                    | DefKind::GenericParam => Some(self.ty_of_def(def)),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The field handle `expr` names, when it names one (phase 55 §2.1 item 3).
    fn field_handle_of(&self, expr: &Expr) -> Option<DefId> {
        if !matches!(expr.kind, ExprKind::Path(_)) {
            return None;
        }
        let def = self.res.def_of(expr.id)?;
        if self.res.field_handles.contains(&def) {
            Some(def)
        } else {
            None
        }
    }

    /// The `for field` iteration that binds `handle`, innermost first. Nested
    /// loops give each handle its own `DefId`, so shadowing is exact.
    fn field_context(&self, handle: DefId) -> Option<FieldContext> {
        self.fields
            .iter()
            .rev()
            .find(|field| field.handle == handle)
            .cloned()
    }

    /// The item handle `expr` names, when it names one (phase 55 §2.3 item 4).
    fn item_handle_of(&self, expr: &Expr) -> Option<DefId> {
        if !matches!(expr.kind, ExprKind::Path(_)) {
            return None;
        }
        let def = self.res.def_of(expr.id)?;
        if self.res.item_handles.contains(&def) {
            Some(def)
        } else {
            None
        }
    }

    /// The `for item` iteration that binds `handle`, innermost first. Nested
    /// loops give each handle its own `DefId`, so shadowing is exact.
    fn item_context(&self, handle: DefId) -> Option<ItemContext> {
        self.items
            .iter()
            .rev()
            .find(|item| item.handle == handle)
            .cloned()
    }

    /// A member of an item handle (phase 55 §2.3 item 5): `c.name` (the declared
    /// name), `c.IsFunction` and `c.IsType` (bool constants) and `c.Type`, which
    /// is a type and is valid only in a type position.
    fn check_item_handle_member(
        &mut self,
        handle: DefId,
        name: &Symbol,
        span: Span,
        node: NodeId,
    ) -> TyId {
        // The handle must still be bound: it is only nameable inside its loop's
        // body, which resolution enforces, so this is defensive.
        let Some(context) = self.item_context(handle) else {
            return self.cx.error();
        };
        let ty = match name.as_ref() {
            "name" => self.cx.str_id(),
            "IsFunction" => self.cx.bool(),
            "IsType" => self.cx.bool(),
            "Type" => {
                // `c.Type` is valid wherever a *type* is valid; as a value it has
                // none, exactly like a type name (E3512).
                self.errors.push(
                    Diagnostic::error(
                        "E3512",
                        "a type cannot be used as a value; `c.Type` is valid in a type \
                         position or as a type receiver",
                    )
                    .with_primary(span, "the member's type is a type, not a value"),
                );
                return self.cx.error();
            }
            _ => {
                self.errors.push(
                    Diagnostic::error(
                        "E5504",
                        format!(
                            "`{name}` is not a member of an item handle; a handle has \
                             `name`, `IsFunction`, `IsType` and `Type`"
                        ),
                    )
                    .with_primary(span, "unknown item-handle member"),
                );
                return self.cx.error();
            }
        };
        let _ = context;
        self.types.insert(node, ty);
        ty
    }

    /// A type name for a diagnostic: the declared name for a nominal type (which
    /// `TyCtx::display` cannot spell, since it has no definition table).
    fn type_label(&self, ty: TyId) -> String {
        match self.cx.kind(self.cx.resolve(ty)).clone() {
            TyKind::Struct(def, _)
            | TyKind::Class(def, _)
            | TyKind::Enum(def, _)
            | TyKind::Distinct(def) => self.defs.get(def).name.to_string(),
            _ => self.cx.display(self.cx.resolve(ty)),
        }
    }

    /// Whether two types are the same for the projection's domain test
    /// (phase 55 §2.1 item 5), with an access view erased: a `read`/`write`
    /// parameter of `P` has the type `P`.
    fn same_domain_type(&self, a: TyId, b: TyId) -> bool {
        fn erase(cx: &TyCtx, ty: TyId) -> TyId {
            let mut ty = cx.resolve(ty);
            while let TyKind::PackElement(inner, _) = cx.kind(ty).clone() {
                ty = cx.resolve(inner);
            }
            ty
        }
        erase(&self.cx, a) == erase(&self.cx, b)
    }

    /// A member of a field handle (phase 55 §2.1 item 4).
    fn check_field_handle_member(
        &mut self,
        handle: DefId,
        name: &Symbol,
        span: Span,
        node: NodeId,
    ) -> TyId {
        // The handle must still be bound: a handle is only nameable inside its
        // loop's body, which resolution enforces, so this is defensive.
        if self.field_context(handle).is_none() {
            return self.cx.error();
        }
        let ty = match name.as_ref() {
            "name" => self.cx.str_id(),
            "index" => self.cx.usize_id(),
            "Type" => {
                // `f.Type` is valid wherever a *type* is valid; as a value it has
                // none, exactly like a type name (E3512).
                self.errors.push(
                    Diagnostic::error(
                        "E3512",
                        "a type cannot be used as a value; `f.Type` is valid in a type \
                         position or as a type receiver",
                    )
                    .with_primary(span, "the field's type is a type, not a value"),
                );
                return self.cx.error();
            }
            _ => {
                self.errors.push(
                    Diagnostic::error(
                        "E5504",
                        format!(
                            "`{name}` is not a member of a field handle; a handle has \
                             `name`, `index`, `Type` and `has_attr(\"\u{2026}\")`"
                        ),
                    )
                    .with_primary(span, "unknown field-handle member"),
                );
                return self.cx.error();
            }
        };
        self.types.insert(node, ty);
        ty
    }

    /// A member of a field or item handle in **call** position, other than
    /// `f.has_attr(…)` (phase 55 §2.1 item 4 / §2.3 item 5): one diagnostic.
    /// The attribute-argument members are P55-06 (DEFERRED).
    fn check_handle_member_call(
        &mut self,
        kind: &str,
        members: &str,
        name: &Symbol,
        span: Span,
    ) -> TyId {
        if matches!(
            name.as_ref(),
            "name" | "index" | "Type" | "IsFunction" | "IsType"
        ) {
            self.errors.push(
                Diagnostic::error(
                    "E0304",
                    format!("`{name}` is a `{kind}` handle member, not a function"),
                )
                .with_primary(span, "not callable"),
            );
        } else {
            self.errors.push(
                Diagnostic::error(
                    "E5504",
                    format!("`{name}` is not a member of a {kind} handle; a handle has {members}"),
                )
                .with_primary(span, "unknown handle member")
                .with_note(Diagnostic::note(
                    "attribute-argument members are P55-06 (DEFERRED); `has_attr` is the only called member of a handle",
                )),
            );
        }
        self.cx.error()
    }

    /// `f.has_attr("name")` (phase 55 §2.1 item 4, D3b): the argument must be a
    /// string literal, so the answer is a compile-time constant (**E0301** at the
    /// argument otherwise).
    fn check_handle_has_attr(
        &mut self,
        handle: DefId,
        args: &[Expr],
        span: Span,
        node: NodeId,
    ) -> TyId {
        if self.field_context(handle).is_none() {
            return self.cx.error();
        }
        let bool_ty = self.cx.bool();
        if args.len() != 1 {
            self.errors.push(
                Diagnostic::error("E3506", "`has_attr` takes one attribute name")
                    .with_primary(span, "wrong number of arguments"),
            );
            return self.cx.error();
        }
        let arg = &args[0];
        let ExprKind::Literal(Literal::Str(_)) = &arg.kind else {
            self.errors.push(
                Diagnostic::error(
                    "E0301",
                    "the attribute name must be a string literal, so the answer is known \
                     while checking",
                )
                .with_primary(arg.span, "expected a string literal"),
            );
            return self.cx.error();
        };
        self.types.insert(node, bool_ty);
        bool_ty
    }

    /// `e.(f)` (phase 55 §2.1 item 5): the place the named access `e.name`
    /// denotes, with the current field's type. **E5503** when the base is not of
    /// the loop's domain type.
    fn check_projection(&mut self, base: &Expr, handle: &Expr, node: NodeId) -> TyId {
        let handle_def = self.field_handle_of(handle);
        let base_ty = self.check_expr(base);
        // The resolver reported E5502 when the operand is not a handle.
        let Some(handle_def) = handle_def else {
            return self.cx.error();
        };
        let Some(context) = self.field_context(handle_def) else {
            return self.cx.error();
        };
        let field = context.field;
        if !self.same_domain_type(base_ty, context.domain) {
            self.errors.push(
                Diagnostic::error(
                    "E5503",
                    format!(
                        "the base of `.( )` is `{}`, but the loop that binds `{}` iterates \
                         `{}`",
                        self.type_label(base_ty),
                        self.defs.get(handle_def).name,
                        self.type_label(context.domain),
                    ),
                )
                .with_primary(base.span, "not the loop's domain type"),
            );
            return self.cx.error();
        }
        self.types.insert(node, field.ty);
        field.ty
    }

    /// `Name { field: value, Ã¢â‚¬Â¦ }` (Phase 03's construction rule): the named type's every
    /// field exactly once, each value unified with the field's substituted type. The given
    /// fields are ordered by declaration position and checked through the same constructor
    /// path `Name(valuesÃ¢â‚¬Â¦)` takes, so substitution, instance registration and the arity
    /// diagnostic have one owner; an unknown field name is **E0206** and a repeated one
    /// **E0303**. The literal carries no type arguments (Phase 01's `path: Symbol`), so a
    /// generic type's arguments are inferred from the values Ã¢â‚¬â€ one fresh variable per
    /// declaration parameter, exactly as the positional path does.
    fn check_struct_literal(&mut self, path: &Symbol, fields: &[FieldInit], expr: &Expr) -> TyId {
        let Some(def) = self.res.def_of(expr.id) else {
            // The resolver reported E0202 for a name that is not a type.
            return self.cx.error();
        };
        let is_class = self.defs.get(def).kind == DefKind::Class;
        if !is_class && self.defs.get(def).kind != DefKind::Struct {
            self.errors.push(
                Diagnostic::error("E0202", format!("`{path}` is not a constructible type"))
                    .with_primary(expr.span, "expected a struct or class"),
            );
            return self.cx.error();
        }
        let declared: Vec<(Symbol, DefId, TyId)> = if is_class {
            self.tables
                .class_layout
                .get(&def)
                .map(|layout| {
                    layout
                        .iter()
                        .map(|field| (field.name.clone(), field.def, field.ty))
                        .collect()
                })
                .unwrap_or_default()
        } else {
            self.tables
                .struct_fields
                .get(&def)
                .cloned()
                .unwrap_or_default()
        };
        let names: Vec<Symbol> = declared.iter().map(|(name, _, _)| name.clone()).collect();
        let Some(args) = self.order_named_fields(&names, fields, expr.span) else {
            return self.cx.error();
        };
        // The literal's named field is an exact use of the field declaration
        // (LSP F3a). A class field comes from the flattened base-first layout,
        // so an inherited field resolves to its declaring `DefId`.
        for field in fields {
            if let Some((_, field_def, _)) =
                declared.iter().find(|(name, _, _)| name == &field.name)
            {
                self.field_accesses.push(resolve::UseSite {
                    def: *field_def,
                    node: expr.id,
                    span: field.name_span,
                    exact: true,
                    kind: resolve::UseKind::Field,
                    via_alias: false,
                });
            }
        }
        let generics = self
            .tables
            .struct_generics
            .get(&def)
            .cloned()
            .unwrap_or_default();
        let substs: Vec<TyId> = generics.iter().map(|_| self.cx.fresh()).collect();
        let ty = if is_class {
            self.cx
                .mk(TyKind::Class(def, GenericArgs::types_only(substs)))
        } else {
            self.cx
                .mk(TyKind::Struct(def, GenericArgs::types_only(substs)))
        };
        self.check_ctor_with_type(ty, &args, expr.span, expr.id)
    }

    /// Orders the named initializers of a struct or structured-variant literal by the
    /// declared field names (phase-46 P46.2.u2 reuses the struct-literal rule). An
    /// unknown name is **E0206**; a repeated or value-less one, and a declared field
    /// the literal does not mention, are **E0303**. Returns the values in declaration
    /// order, or `None` once a diagnostic is reported.
    fn order_named_fields(
        &mut self,
        declared: &[Symbol],
        fields: &[FieldInit],
        span: Span,
    ) -> Option<Vec<Expr>> {
        let mut ordered: Vec<Option<&Expr>> = vec![None; declared.len()];
        let mut bad = false;
        for field in fields {
            let Some(index) = declared.iter().position(|name| name == &field.name) else {
                self.errors.push(
                    Diagnostic::error("E0206", format!("no field `{}` on this type", field.name))
                        .with_primary(field.span, "unknown field name"),
                );
                bad = true;
                continue;
            };
            if ordered[index].is_some() {
                self.errors.push(
                    Diagnostic::error(
                        "E0303",
                        format!("field `{}` is provided more than once", field.name),
                    )
                    .with_primary(field.span, "repeated field"),
                );
                bad = true;
                continue;
            }
            match &field.value {
                Some(value) => ordered[index] = Some(value),
                // Phase 01's AST allows a value-less field (the shorthand spelling), which
                // this build does not lower.
                None => {
                    self.errors.push(
                        Diagnostic::error("E0303", format!("field `{}` needs a value", field.name))
                            .with_primary(field.span, "missing value"),
                    );
                    bad = true;
                }
            }
        }
        let missing: Vec<String> = declared
            .iter()
            .zip(&ordered)
            .filter(|(_, slot)| slot.is_none())
            .map(|(name, _)| name.to_string())
            .collect();
        // A field the literal does not mention is the arity error the positional form
        // reports. It is withheld while another field is already reported (an unknown name,
        // a repeat, a missing value), since the counts would then describe that mistake
        // rather than the field set.
        if !bad && !missing.is_empty() {
            self.errors.push(
                Diagnostic::error(
                    "E0303",
                    format!(
                        "this constructor takes {} field(s) but {} were supplied",
                        declared.len(),
                        fields.len()
                    ),
                )
                .with_primary(span, format!("missing {}", missing.join(", "))),
            );
            bad = true;
        }
        if bad {
            return None;
        }
        Some(
            ordered
                .into_iter()
                .map(|slot| slot.expect("every field is present once").clone())
                .collect(),
        )
    }

    /// The field names written in a structured-variant pattern against the variant's
    /// declared names (phase-46 P46.2.u14). The same codes as the literal: an unknown
    /// name is **E0206**, a repeated one or a declared field left out is **E0303** (a
    /// pattern lists every field; `f: _` ignores one). Returns `false` after reporting.
    fn check_variant_pattern_fields(
        &mut self,
        declared: &[Symbol],
        written: &[Symbol],
        span: Span,
    ) -> bool {
        let mut seen = vec![false; declared.len()];
        let mut ok = true;
        for name in written {
            match declared.iter().position(|d| d == name) {
                None => {
                    self.errors.push(
                        Diagnostic::error("E0206", format!("no field `{name}` on this variant"))
                            .with_primary(span, "unknown field name"),
                    );
                    ok = false;
                }
                Some(i) if seen[i] => {
                    self.errors.push(
                        Diagnostic::error(
                            "E0303",
                            format!("field `{name}` is provided more than once"),
                        )
                        .with_primary(span, "repeated field"),
                    );
                    ok = false;
                }
                Some(i) => seen[i] = true,
            }
        }
        let missing: Vec<String> = declared
            .iter()
            .zip(&seen)
            .filter(|(_, s)| !**s)
            .map(|(name, _)| name.to_string())
            .collect();
        if ok && !missing.is_empty() {
            self.errors.push(
                Diagnostic::error(
                    "E0303",
                    format!(
                        "this pattern names {} of the variant's {} field(s)",
                        written.len(),
                        declared.len()
                    ),
                )
                .with_primary(span, format!("missing {}", missing.join(", "))),
            );
            ok = false;
        }
        ok
    }

    /// `Enum.Variant { field: value, Ã¢â‚¬Â¦ }` (phase-46 P46.2.u2): a structured-variant
    /// construction. The field set is checked as a struct literal's is, then the
    /// values in declaration order go through the qualified tuple-variant constructor,
    /// so the variant's layout and type rules are the tuple ones.
    fn check_variant_struct_lit(
        &mut self,
        base: &Expr,
        variant_name: &Symbol,
        variant_span: Span,
        fields: &[FieldInit],
        expr: &Expr,
    ) -> TyId {
        let Some(of) = self.type_receiver_ty(base) else {
            self.errors.push(
                Diagnostic::error(
                    "E0202",
                    format!("`{variant_name}` is written on a value, not a type"),
                )
                .with_primary(expr.span, "not a type"),
            );
            return self.cx.error();
        };
        self.types.insert(base.id, of);
        let TyKind::Enum(def, _) = self.cx.kind(self.cx.resolve(of)).clone() else {
            self.errors.push(
                Diagnostic::error(
                    "E0202",
                    format!("`{variant_name}` is not a variant of a type"),
                )
                .with_primary(expr.span, "not an enum"),
            );
            return self.cx.error();
        };
        let Some(variant) = self.enum_variant_by_name(def, variant_name.as_ref()) else {
            self.errors.push(
                Diagnostic::error(
                    "E0208",
                    format!("unresolved variant `{variant_name}` on this enum"),
                )
                .with_primary(expr.span, "no such variant"),
            );
            return self.cx.error();
        };
        self.field_accesses.push(resolve::UseSite {
            def: variant,
            node: expr.id,
            span: variant_span,
            exact: true,
            kind: resolve::UseKind::Variant,
            via_alias: false,
        });
        let Some(names) = self.tables.variant_field_names.get(&variant).cloned() else {
            self.errors.push(
                Diagnostic::error(
                    "E0307",
                    format!(
                        "variant `{variant_name}` has no named fields; write `{variant_name}(Ã¢â‚¬Â¦)`"
                    ),
                )
                .with_primary(expr.span, "not a structured variant"),
            );
            return self.cx.error();
        };
        let Some(args) = self.order_named_fields(&names, fields, expr.span) else {
            return self.cx.error();
        };
        self.check_enum_ctor(def, of, variant, variant_name.as_ref(), &args, expr.span)
    }

    fn check_call(&mut self, callee: &Expr, args: &[Expr], span: Span, node: NodeId) -> TyId {
        if let Some(ty) = self.check_call_handle(callee, args, span, node) {
            return ty;
        }
        if let Some(ty) = self.check_call_type_ref(callee, args, span, node) {
            return ty;
        }
        if let Some(ty) = self.check_call_prefix(callee, args, span, node) {
            return ty;
        }
        // CR-ast-02: the `name::<T>(...)` form is gone (E3510 replaced it), so
        // every call reaches here with a real callee and no explicit arguments.
        let (callee, explicit): (&Expr, Option<&[TypeRef]>) = (callee, None);
        if let Some(ty) = self.check_call_special_forms(callee, args, span, node, explicit) {
            return ty;
        }
        // Struct/class constructor `User(...)`.
        if let ExprKind::Path(_) = &callee.kind {
            if let Some(ty) = self.check_call_constructor(callee, args, span, node, explicit) {
                return ty;
            }
        }

        if explicit.is_some() {
            self.errors.push(
                Diagnostic::error(
                    "E3506",
                    "explicit type arguments are only supported on `typeid`, \
                     `type_name`, `size_of`, `align_of`, and struct/class constructors",
                )
                .with_primary(span, "unsupported type arguments"),
            );
            return self.cx.error();
        }

        // Generic function call: infer substitutions and instantiate.
        if let ExprKind::Path(_) = &callee.kind {
            if let Some(def) = self.res.def_of(callee.id) {
                if matches!(self.defs.get(def).kind, DefKind::Fn) {
                    // Phase 40 Ã‚Â§7 rev 9 (E4009): a `@trusted_access` function
                    // may only be called from `trusted` code.
                    self.reject_trusted_access_call(def, span);
                    // A `meta function` produces compile-time values only; it
                    // cannot be called at runtime (Phase 42, E4206).
                    if self.res.meta_fns.contains(&def) {
                        self.errors.push(
                            Diagnostic::error(
                                "E4206",
                                "a `meta function` cannot be called at runtime",
                            )
                            .with_primary(span, "meta value used at runtime"),
                        );
                        return self.cx.error();
                    }
                    if let Some(sig) = self.tables.fn_sigs.get(&def).cloned() {
                        if !sig.generics.is_empty() {
                            return self.check_generic_call(def, &sig, args, span, node, callee);
                        }
                    }
                }
            }
        }

        // Method call `base.method(args)` resolved via the type's method table.
        if let ExprKind::Field { base, name, .. } = &callee.kind {
            if let Some(ty) = self.check_call_method(args, span, node, base, name) {
                return ty;
            }
        }

        self.check_call_function_value(callee, args, span)
    }

    fn check_index(&mut self, base: &Expr, index: &Expr, span: Span, node: NodeId) -> TyId {
        let base_ty = self.check_expr(base);
        let index_ty = self.check_expr(index);
        let _ = span;
        let resolved = self.cx.resolve(base_ty);
        match self.cx.kind(resolved).clone() {
            TyKind::Slice(inner) | TyKind::OwnedSlice(inner) => {
                // Phase 50 Ã‚Â§3.3: a *range* index is a **bound**, so
                // `values[a..b]` is the allocation-free sub-view of the base.
                // The bound-descriptor forms fill in the missing endpoint
                // (`..b` starts at 0, `a..` ends at the length, `..` is the
                // whole view); the lowering bounds-checks `0 <= start <= end <= len`.
                if let ast::ExprKind::Range { .. } = &index.kind {
                    self.slice_range_nodes.insert(node);
                    return self.cx.mk(TyKind::Slice(inner));
                }
                if self.check_index_operand(index_ty, index.span) {
                    inner
                } else {
                    self.cx.error()
                }
            }
            TyKind::Array(inner, n) => {
                if let ast::ExprKind::Range { .. } = &index.kind {
                    // Phase 54 Ã‚Â§2.8 item 3: an array range projection forms an
                    // explicit `Slice<T>` view of the array's storage (no implicit
                    // coercion); the `{ ptr, len }` view is built at lowering.
                    self.slice_range_nodes.insert(node);
                    return self.cx.mk(TyKind::Slice(inner));
                }
                // Phase 54 Ã‚Â§2.8 item 2: a *constant* index outside the fixed length
                // (including `0` at `N = 0`) is **E0301**, naming the index and the
                // valid range. A constant is an integer literal **or** a named
                // `const` the checker already folded (A54-04).
                if let Some(value) = self.constant_index_value(index) {
                    // Phase 54 Ã‚Â§2.8 item 2: a *symbolic* length defers the constant
                    // check to monomorphization Ã¢â‚¬â€ it is not an error at the generic
                    // declaration itself (Ã‚Â§56).
                    if let Some(n) = crate::const_generic::as_usize(&n) {
                        if value < 0 || value >= n {
                            self.errors.push(
                                Diagnostic::error(
                                    "E0301",
                                    format!(
                                        "the constant index {value} is outside `[_; {n}]` (valid range 0..{n})"
                                    ),
                                )
                                .with_primary(index.span, "out of range"),
                            );
                            return self.cx.error();
                        }
                    }
                }
                if self.check_index_operand(index_ty, index.span) {
                    inner
                } else {
                    self.cx.error()
                }
            }
            TyKind::Matrix(elem, rows, cols) => {
                self.check_matrix_index(index, index_ty, elem, cols, rows)
            }
            TyKind::Vector(inner, lanes) => {
                self.check_lane_index_bounds(index, lanes, "this `vec`");
                if self.check_index_operand(index_ty, index.span) {
                    inner
                } else {
                    self.cx.error()
                }
            }
            TyKind::Simd(inner, lanes) => {
                self.check_lane_index_bounds(index, lanes, "this `simd`");
                if self.check_index_operand(index_ty, index.span) {
                    inner
                } else {
                    self.cx.error()
                }
            }
            _ => {
                self.errors.push(
                    Diagnostic::error("E0302", "cannot index this type")
                        .with_primary(base.span, "not indexable"),
                );
                self.cx.error()
            }
        }
    }

    /// The value of a **literal** integer index, for a static bounds check.
    fn literal_index_value(index: &Expr) -> Option<i64> {
        let ast::ExprKind::Literal(ast::Literal::Int { raw, base }) = &index.kind else {
            return None;
        };
        Some(
            i64::from_str_radix(
                &raw.trim_start_matches("0x")
                    .trim_start_matches("0o")
                    .trim_start_matches("0b")
                    .replace('_', ""),
                *base,
            )
            .unwrap_or(0),
        )
    }

    /// Phase 54 Ã‚Â§2.6 item 3: the compile-time count of a `[value; N]`
    /// repetition Ã¢â‚¬â€ a non-negative `usize`. The operand is evaluated with the
    /// existing bounded const evaluator (literals, `const`s, meta results).
    fn repeat_count(&mut self, count: &Expr) -> Option<u64> {
        let (_, value) = self.eval_const_expr(count, &HashMap::new(), None)?;
        match value {
            ConstVal::Int(n) if n >= 0 => Some(n as u64),
            _ => None,
        }
    }

    /// The value of a **constant** integer index, for a static bounds check: an
    /// integer literal, or a `const` name whose value the checker has already
    /// folded. Phase 54 Ã‚Â§2.8 item 2 requires a constant index outside a concrete
    /// fixed length to fail **after substitution** Ã¢â‚¬â€ a named `const` is as
    /// constant as a literal, so it is evaluated here too (A54-04).
    fn constant_index_value(&self, index: &Expr) -> Option<i64> {
        if let Some(value) = Self::literal_index_value(index) {
            return Some(value);
        }
        if matches!(index.kind, ast::ExprKind::Path(_)) {
            if let Some(def) = self.res.def_of(index.id) {
                if let Some(ConstVal::Int(value)) = self.tables.const_values.get(&def) {
                    return Some(*value);
                }
            }
        }
        None
    }

    /// Phase 30 Ã‚Â§2.11/Ã‚Â§2.12 / Phase 31 Ã‚Â§2.14 (**E0301**): a **constant** lane index
    /// outside a `vec`/`simd`'s lane count is an error, exactly as for a fixed
    /// array (`check_index`'s `Array` arm). A runtime index is bounds-checked in
    /// codegen (`index_any`).
    fn check_lane_index_bounds(&mut self, index: &Expr, lanes: i64, what: &str) {
        let Some(value) = Self::literal_index_value(index) else {
            return;
        };
        if value < 0 || value >= lanes {
            self.errors.push(
                Diagnostic::error(
                    "E0301",
                    format!(
                        "the constant index {value} is outside {what} of {lanes} lanes \
                         (valid range 0..{lanes})"
                    ),
                )
                .with_primary(index.span, "out of range"),
            );
        }
    }

    /// The index operand of `seq[i]` must be an integer: the bounds check and the
    /// element offset are computed from it. The checker constrained the operand
    /// by unifying it with an integer variable, so an **inference variable**
    /// binds and an aggregate or a **bound descriptor** is rejected here rather
    /// than lowered into the offset (Phase 50 Ã‚Â§3.3: a range bound descriptor is
    /// not an index; the sub-view spelling belongs to the Slice surface work).
    fn check_index_operand(&mut self, index_ty: TyId, span: Span) -> bool {
        let want = self.cx.fresh_int();
        if self.cx.unify(index_ty, want) {
            return true;
        }
        let shown = self.cx.display(index_ty);
        self.errors.push(
            Diagnostic::error(
                "E0302",
                format!("`{shown}` is not a valid index: an index must be an integer"),
            )
            .with_primary(span, "not an integer index"),
        );
        false
    }

    // -- unification helpers ----------------------------------------------

    fn expect(&mut self, actual: TyId, expected: TyId, span: Span) {
        if !self.cx.unify(actual, expected) {
            self.mismatch(actual, expected, span);
        }
    }

    /// Phase 03 Ã‚Â§5.6/Ã‚Â§7: an `if`/`while` condition and a `match` guard must
    /// unify with `bool`. Any other type is the specific **E0309** ("condition
    /// is not `bool`"), not the generic mismatch **E0301** (CR-ty-06).
    fn expect_condition(&mut self, actual: TyId, span: Span) {
        let bool_ty = self.cx.bool();
        if !self.cx.unify(actual, bool_ty) {
            let found = self.cx.display(self.cx.resolve(actual));
            self.errors.push(
                Diagnostic::error("E0309", format!("condition is not `bool`: found `{found}`"))
                    .with_primary(span, "not a `bool` condition"),
            );
        }
    }

    /// Per-element coercion of an array literal into an interface-element
    /// slice (Phase 27 rev 3, G08). When `value` is an array literal and
    /// `target` is a slice/array type whose element is an interface, checks
    /// each element against the interface element with the existing
    /// coercion rule (E0301 mismatch on a non-implementer element) and
    /// retargets the literal's recorded type to `target` so lowering wraps
    /// each element in `InterfaceCtor`. Returns true when it applied; the
    /// caller then skips the plain `expect_coerce`.
    fn coerce_array_literal(&mut self, value: &Expr, target: TyId) -> bool {
        let ExprKind::Array(elems) = &value.kind else {
            return false;
        };
        let target_resolved = self.cx.resolve(target);
        // Phase 54 Ã‚Â§2.6 item 1: an array literal against a fixed `[T; N]` target is
        // retyped to that array (count-checked **E5404**, nested literals widened
        // all the way down) and its elements are checked against `T`. This is the
        // path for argument, return, and field-constructor positions, which reach
        // the target type only here (`expect_coerce_value`), unlike the annotated
        // `let` which retargets first.
        if let TyKind::Array(elem, n) = self.cx.kind(target_resolved).clone() {
            let actual = self
                .types
                .get(&value.id)
                .copied()
                .unwrap_or_else(|| self.cx.error());
            let already = match self.cx.kind(self.cx.resolve(actual)).clone() {
                TyKind::Array(_, m) => m == n,
                _ => false,
            };
            if !already {
                self.retarget_array_literal(value, actual, target_resolved);
            }
            for elem_expr in elems {
                let actual = self
                    .types
                    .get(&elem_expr.id)
                    .copied()
                    .unwrap_or_else(|| self.cx.error());
                if !self.coerce_unknown_value(elem_expr, actual, elem)
                    && !self.coerce_numeric_value(elem_expr, actual, elem)
                {
                    self.expect_coerce(actual, elem, elem_expr.span);
                }
            }
            return true;
        }
        let expected_elem = match self.cx.kind(target_resolved).clone() {
            TyKind::Slice(elem) | TyKind::OwnedSlice(elem) => self.cx.resolve(elem),
            _ => return false,
        };
        // Phase 03 Ã‚Â§5.9 (site 4): an optional element widens per element, so a literal
        // against `[T?]` takes the expected element type. Interface elements keep their
        // own path below (Phase 27 rev 3).
        let is_interface = matches!(self.cx.kind(expected_elem), TyKind::Interface(_, _));
        let is_optional = matches!(self.cx.kind(expected_elem), TyKind::Optional(_));
        if !is_interface && !is_optional {
            return false;
        }
        for elem_expr in elems {
            let actual = self
                .types
                .get(&elem_expr.id)
                .copied()
                .unwrap_or_else(|| self.cx.error());
            if !self.coerce_unknown_value(elem_expr, actual, expected_elem)
                && !self.coerce_numeric_value(elem_expr, actual, expected_elem)
            {
                self.expect_coerce(actual, expected_elem, elem_expr.span);
            }
        }
        // Phase 27 rev 3 fix: remember literals with struct-typed elements.
        // Their `data` is a frame address, so the slice must not escape the
        // frame through a return (checked at `return` sites via
        // `value_carries_struct_data`). Class `data` is heap-stable and
        // needs no tracking. An element that is itself a path to a tracked
        // binding (e.g. a `for` element drawn from a tracked collection)
        // counts the same way.
        let has_struct = elems.iter().any(|elem_expr| {
            if let ExprKind::Path(_) = &elem_expr.kind {
                if let Some(def) = self.res.def_of(elem_expr.id) {
                    if self.struct_data_locals.contains(&def) {
                        return true;
                    }
                }
            }
            let actual = self
                .types
                .get(&elem_expr.id)
                .copied()
                .unwrap_or_else(|| self.cx.error());
            matches!(self.cx.kind(self.cx.resolve(actual)), TyKind::Struct(..))
        });
        if has_struct && is_interface {
            self.struct_data_literals.insert(value.id);
        }
        self.types.insert(value.id, target_resolved);
        true
    }

    /// A tuple literal against a tuple target coerces per element.
    ///
    /// Phase 52 (`unknown`): a box in one position (`(i32, unknown)`) and an
    /// implicit numeric widening are the two implicit conversions a literal can
    /// need; plain unification cannot see either inside a composite, because
    /// `unknown` accepts every type.
    fn coerce_tuple_elements(&mut self, value: &Expr, expected: TyId) -> bool {
        let ExprKind::Tuple(elems) = &value.kind else {
            return false;
        };
        let resolved = self.cx.resolve(expected);
        let TyKind::Tuple(tys) = self.cx.kind(resolved).clone() else {
            return false;
        };
        if tys.len() != elems.len() {
            return false;
        }
        for (elem, ty) in elems.iter().zip(tys.iter()) {
            let actual = self
                .types
                .get(&elem.id)
                .copied()
                .unwrap_or_else(|| self.cx.error());
            self.expect_coerce_value(elem, actual, *ty, elem.span);
        }
        self.types.insert(value.id, resolved);
        true
    }

    /// A tuple literal against a tuple whose elements are access-qualified pack elements
    /// (`(i32, read Position)`, Phase 39 Ã‚Â§3 P39.3.1): each element is checked against its
    /// inner type exactly as an argument of that access would be (a `read`/`write`
    /// element accepts a temporary, as a `read`/`write` parameter does). A `read`/`write`
    /// element that names a place is **not** coerced here: it would need a borrow region
    /// the spec does not yet define, so the literal stays on the plain E0301 path.
    fn coerce_tuple_literal(&mut self, value: &Expr, target: TyId) -> bool {
        let ExprKind::Tuple(elems) = &value.kind else {
            return false;
        };
        let target_resolved = self.cx.resolve(target);
        let TyKind::Tuple(expected) = self.cx.kind(target_resolved).clone() else {
            return false;
        };
        if expected.len() != elems.len() {
            return false;
        }
        // Only a tuple with at least one qualified element takes this path; the others
        // are checked against their own type exactly as before.
        if !expected
            .iter()
            .any(|e| matches!(self.cx.kind(self.cx.resolve(*e)), TyKind::PackElement(..)))
        {
            return false;
        }
        let mut inners = Vec::with_capacity(elems.len());
        for (elem_expr, exp) in elems.iter().zip(expected.iter()) {
            let exp_resolved = self.cx.resolve(*exp);
            let inner = match self.cx.kind(exp_resolved).clone() {
                TyKind::PackElement(inner, code) => {
                    // `read` = 1, `write` = 2 (ty/kind.rs PackElement): a place needs a
                    // region rule the spec does not define yet.
                    if matches!(code, 1 | 2) && self.is_assignable_place(elem_expr) {
                        return false;
                    }
                    inner
                }
                _ => *exp,
            };
            inners.push((elem_expr, inner));
        }
        for (elem_expr, inner) in inners {
            let actual = self
                .types
                .get(&elem_expr.id)
                .copied()
                .unwrap_or_else(|| self.cx.error());
            if !self.coerce_unknown_value(elem_expr, actual, inner)
                && !self.coerce_numeric_value(elem_expr, actual, inner)
            {
                self.expect_coerce(actual, inner, elem_expr.span);
            }
        }
        self.types.insert(value.id, target_resolved);
        true
    }

    // ----------------------------------------------------------------------------------------
    // Phase 52 rev 3 (P52-02): implicit lossless numeric conversion and the common numeric type.
    // ----------------------------------------------------------------------------------------

    /// `(class, bits)` of a concrete fixed-width numeric type; `None` for anything else, for an
    /// unresolved literal variable, and for `usize`/`isize` (their width is the target's, so they
    /// take part in no implicit conversion).
    fn numeric_info(&self, ty: TyId) -> Option<(NumClass, u32)> {
        match self.cx.kind(self.cx.resolve(ty)) {
            TyKind::Int(IntTy::I8) => Some((NumClass::Int, 8)),
            TyKind::Int(IntTy::I16) => Some((NumClass::Int, 16)),
            TyKind::Int(IntTy::I32) => Some((NumClass::Int, 32)),
            TyKind::Int(IntTy::I64) => Some((NumClass::Int, 64)),
            TyKind::Uint(UintTy::U8) => Some((NumClass::Uint, 8)),
            TyKind::Uint(UintTy::U16) => Some((NumClass::Uint, 16)),
            TyKind::Uint(UintTy::U32) => Some((NumClass::Uint, 32)),
            TyKind::Uint(UintTy::U64) => Some((NumClass::Uint, 64)),
            TyKind::Float(FloatTy::F32) => Some((NumClass::Float, 32)),
            TyKind::Float(FloatTy::F64) => Some((NumClass::Float, 64)),
            _ => None,
        }
    }

    /// Whether every value of `from` is exactly representable in `to` (Design 52 Ã‚Â§11).
    fn lossless_numeric(from: (NumClass, u32), to: (NumClass, u32)) -> bool {
        match (from, to) {
            ((NumClass::Int, a), (NumClass::Int, b)) => b > a,
            ((NumClass::Uint, a), (NumClass::Uint, b)) => b > a,
            ((NumClass::Uint, a), (NumClass::Int, b)) => b > a,
            ((NumClass::Float, 32), (NumClass::Float, 64)) => true,
            // The whole integer domain must fit the float's significand (24 bits for `f32`, 53
            // for `f64`): `i16 -> f32` and `i32 -> f64` yes, `i32 -> f32` and `i64 -> f64` no.
            ((NumClass::Int | NumClass::Uint, a), (NumClass::Float, f)) => {
                a <= if f == 32 { 24 } else { 53 }
            }
            _ => false,
        }
    }

    /// The exact numeric type both operands convert to, if one exists (Design 52 Ã‚Â§12).
    fn common_numeric(&mut self, a: TyId, b: TyId) -> Option<TyId> {
        let (ai, bi) = (self.numeric_info(a)?, self.numeric_info(b)?);
        let (ra, rb) = (self.cx.resolve(a), self.cx.resolve(b));
        if ra == rb {
            return Some(ra);
        }
        if Self::lossless_numeric(ai, bi) {
            return Some(rb);
        }
        if Self::lossless_numeric(bi, ai) {
            return Some(ra);
        }
        // A signed and an unsigned integer meet in the smallest signed type holding both
        // (`i16 + u16 -> i32`); there is none above 64 bits (`i64 + u64` has no common type).
        let (signed, unsigned) = match (ai, bi) {
            ((NumClass::Int, s), (NumClass::Uint, u))
            | ((NumClass::Uint, u), (NumClass::Int, s)) => (s, u),
            _ => return None,
        };
        let width = [8u32, 16, 32, 64]
            .into_iter()
            .find(|w| *w > unsigned && *w >= signed)?;
        let kind = match width {
            8 => IntTy::I8,
            16 => IntTy::I16,
            32 => IntTy::I32,
            _ => IntTy::I64,
        };
        Some(self.cx.mk(TyKind::Int(kind)))
    }

    /// Mixed-width operands of an arithmetic or comparison operator: both are converted to their
    /// common numeric type, each conversion local to the operation (Design 52 Ã‚Â§13), and the result
    /// is that type. `None` leaves the ordinary same-type check (and its E0301) in charge.
    fn promote_numeric_operands(
        &mut self,
        lhs: &Expr,
        rhs: &Expr,
        l: TyId,
        r: TyId,
    ) -> Option<TyId> {
        self.numeric_info(l)?;
        self.numeric_info(r)?;
        if self.cx.resolve(l) == self.cx.resolve(r) {
            return None;
        }
        let common = self.common_numeric(l, r)?;
        if self.cx.resolve(l) != common {
            self.numeric_coercions.insert(lhs.id, common);
        }
        if self.cx.resolve(r) != common {
            self.numeric_coercions.insert(rhs.id, common);
        }
        Some(common)
    }

    /// A value of one numeric type where another is expected: accepted, and converted, exactly when
    /// the conversion is lossless (Design 52 Ã‚Â§11). Only sites that hold the expression use it
    /// (`expect_coerce_value`), because the conversion is recorded on the node.
    /// `T -> unknown` (Phase 52, `docs/design/unknown-runtime-representation-proposal.md`
    /// §2.4): the conversion is implicit where the expected type is `unknown`.
    /// The box owns one bitwise copy, so only a self-contained `Copy` value is
    /// admitted (`meta::unknown_payload_admitted`); anything else is **E5409**.
    fn coerce_unknown_value(&mut self, value: &Expr, actual: TyId, expected: TyId) -> bool {
        if self.no_unknown_box.contains(&value.id) {
            return false;
        }
        if !matches!(self.cx.kind(self.cx.resolve(expected)), TyKind::Unknown) {
            return false;
        }
        let payload = self.cx.resolve(actual);
        // An unresolved numeric literal takes its default type (`i32`/`f64`);
        // any other unresolved type has no payload type yet.
        let payload = self.default_numeric(payload);
        // Already `unknown`, or an unresolved/error type: nothing to box.
        if matches!(
            self.cx.kind(payload),
            TyKind::Unknown | TyKind::Error | TyKind::Infer(_) | TyKind::Param(_) | TyKind::Never
        ) {
            return false;
        }
        if !crate::meta::unknown_payload_admitted(
            &self.cx,
            &self.tables,
            &self.struct_instances,
            payload,
        ) {
            let name = self.display_type(payload);
            self.errors.push(
                Diagnostic::error(
                    "E5409",
                    format!(
                        "a value of type `{name}` cannot be converted to `unknown`: the box owns one bitwise copy of its payload"
                    ),
                )
                .with_primary(value.span, "not a `Copy`, self-contained value")
                .with_note(Diagnostic::note(
                    "the payload must need no drop and own no borrow: a value with a destructor, a `Slice` view, a class/interface handle or a closure cannot be boxed",
                )),
            );
            return true;
        }
        self.unknown_boxes.insert(value.id, payload);
        true
    }

    /// Phase 03 section 5.11 item 6: `let s: String = <string expression>` converts a `string`
    /// into the owning `alloc.string.String` (copy-first, one copy, no validation). Only the
    /// annotated `let` calls this; an argument, a `return` or a field is not an implicit site in
    /// this slice, so those stay a type mismatch.
    fn coerce_string_to_owned(&mut self, value: &Expr, actual: TyId, expected: TyId) -> bool {
        let (Some(owned), Some(function)) =
            (self.res.owned_string_type, self.res.string_conversion)
        else {
            return false;
        };
        if !matches!(self.cx.kind(self.cx.resolve(actual)), TyKind::Str) {
            return false;
        }
        let want = self.cx.resolve(expected);
        if !matches!(self.cx.kind(want), TyKind::Struct(def, _) if *def == owned) {
            return false;
        }
        self.string_conversions.insert(value.id, (function, want));
        true
    }

    fn coerce_numeric_value(&mut self, value: &Expr, actual: TyId, expected: TyId) -> bool {
        let (Some(from), Some(to)) = (self.numeric_info(actual), self.numeric_info(expected))
        else {
            return false;
        };
        if self.cx.resolve(actual) == self.cx.resolve(expected) || !Self::lossless_numeric(from, to)
        {
            return false;
        }
        self.numeric_coercions
            .insert(value.id, self.cx.resolve(expected));
        true
    }

    /// Like `expect_coerce`, but an array literal against an
    /// interface-element slice target coerces per element (Phase 27 rev 3).
    /// For any other value or target this behaves exactly as `expect_coerce`.
    fn expect_coerce_value(&mut self, value: &Expr, actual: TyId, expected: TyId, span: Span) {
        if self.resolve_coalesce_by_expected(value, actual, expected) {
            return;
        }
        // Phase 51 Ã‚Â§7.1: a leading-`.` contextual enum value carries no type of its
        // own, so the expectation is what resolves it; once it has, there is no
        // coercion left to check.
        if self.resolve_contextual_value(value, expected) {
            return;
        }
        if self.coerce_result_payload(value, expected) {
            return;
        }
        if self.coerce_tuple_literal(value, expected) {
            return;
        }
        // Phase 52 (`unknown`): a tuple literal against a tuple target coerces
        // per element, so an implicit numeric widening or a `T -> unknown` box
        // applies inside the literal like it does at the `let` site.
        if self.coerce_tuple_elements(value, expected) {
            return;
        }
        // Phase 52 (`unknown`): a `Copy`, self-contained value boxes into
        // `unknown` at the sites Phase 03 §5.9 lists for optional widening.
        if self.coerce_unknown_value(value, actual, expected) {
            return;
        }
        // Phase 52 rev 3 (P52-02): an exact numeric widening is implicit.
        if self.coerce_numeric_value(value, actual, expected) {
            return;
        }
        if self.coerce_owned_slice_view(value, actual, expected) {
            return;
        }
        if !self.coerce_array_literal(value, expected) {
            self.expect_coerce(actual, expected, span);
        }
    }

    /// Phase 54 rev 17 (54-B1): an owned `[T]` converts to the `Slice<T>` view at
    /// an expected-type site (Phase 03 §5.9a). The lowering takes the full-range
    /// view and `mir_access::view_base` maps accesses through it back to the
    /// owner's root, which is the loan. A `move Slice<T>` argument is refused
    /// before this function (E5410); here the owner is not consumed.
    fn coerce_owned_slice_view(&mut self, value: &Expr, actual: TyId, expected: TyId) -> bool {
        let want = self.cx.resolve(expected);
        let have = self.cx.resolve(actual);
        let (TyKind::Slice(want_elem), TyKind::OwnedSlice(have_elem)) =
            (self.cx.kind(want).clone(), self.cx.kind(have).clone())
        else {
            return false;
        };
        if !self.cx.unify(want_elem, have_elem) {
            return false;
        }
        self.array_to_slice.insert(value.id, want);
        true
    }

    /// `lhs ?? none` with a nested optional `lhs : T??` (Phase 03 rev 25, A03-22): the bare
    /// `none` fits both Ã‚Â§5.4n rules, and the expected type of the site decides. `T?` selects
    /// the first rule (the node and its `none` are retyped `T?`, which is what the lowering
    /// reads to flatten one layer); `T??` is the second rule the checker already took. Either
    /// way the pending W0301 is dropped; any other expectation is left to the ordinary
    /// coercion check (E0301) and the warning stays.
    fn resolve_coalesce_by_expected(&mut self, value: &Expr, actual: TyId, expected: TyId) -> bool {
        let ExprKind::Binary { rhs, .. } = &value.kind else {
            return false;
        };
        let Some(pos) = self
            .pending_coalesce
            .iter()
            .position(|(node, ..)| *node == value.id)
        else {
            return false;
        };
        let expected = self.cx.resolve(expected);
        // An open inference variable decides nothing, and unifying it would bind it.
        if matches!(self.cx.kind(expected), TyKind::Infer(_)) {
            return false;
        }
        let payload = self.pending_coalesce[pos].1;
        if self.cx.unify(expected, payload) {
            self.pending_coalesce.remove(pos);
            self.types.insert(value.id, expected);
            self.types.insert(rhs.id, expected);
            return true;
        }
        if self.cx.unify(expected, actual) {
            self.pending_coalesce.remove(pos);
        }
        false
    }

    /// `Ok(e)` / `Err(e)` against an expected `Result` whose side for this constructor
    /// is `T?`: the payload widens to that optional (Phase 03 Ã‚Â§5.9, site 6). The
    /// constructor takes the expected type; only the payload's own type is checked
    /// against the optional side. Any other side is left to `expect_coerce`.
    fn coerce_result_payload(&mut self, value: &Expr, target: TyId) -> bool {
        let ExprKind::ResultCtor {
            is_ok,
            value: payload,
        } = &value.kind
        else {
            return false;
        };
        let TyKind::Result(ok, err) = self.cx.kind(self.cx.resolve(target)).clone() else {
            return false;
        };
        let slot = if *is_ok { ok } else { err };
        let slot_resolved = self.cx.resolve(slot);
        if !matches!(self.cx.kind(slot_resolved), TyKind::Optional(_)) {
            return false;
        }
        let actual = self
            .types
            .get(&payload.id)
            .copied()
            .unwrap_or_else(|| self.cx.error());
        self.expect_coerce(actual, slot, payload.span);
        let target_resolved = self.cx.resolve(target);
        self.types.insert(value.id, target_resolved);
        true
    }

    /// Checks a call argument against its expected parameter type, first
    /// propagating an expected function type into an unannotated closure's
    /// parameters (Phase 48 I4: the `map_error` mapper lambda). Without this,
    /// an unannotated closure parameter is `unknown` and the mapper's residual
    /// type cannot be inferred. Annotated parameters are unaffected.
    /// Surface review A3: an unannotated closure parameter takes its type from the expected
    /// function type of the site (an argument, an annotated `let`, a `return`).
    pub(crate) fn seed_closure_params(&mut self, value: &Expr, expected: TyId) {
        let ExprKind::Closure { params, .. } = &value.kind else {
            return;
        };
        let expected_resolved = self.cx.resolve(expected);
        if let TyKind::Func(sig) = self.cx.kind(expected_resolved).clone() {
            if params.len() == sig.params.len() {
                for (param, expected_param) in params.iter().zip(sig.params.iter()) {
                    if matches!(param.ty.kind, TypeRefKind::Error) {
                        if let Some(def) = self.res.def_of(param.id) {
                            self.local_types.insert(def, *expected_param);
                        }
                    }
                }
            }
        }
    }

    fn check_arg_coerced(
        &mut self,
        arg: &Expr,
        expected: TyId,
        span: Span,
        access: Option<Access>,
    ) -> TyId {
        // S16: `f(write x)` - the mark is a spelling that must agree with the
        // callee's declared access. Everything below (the coercions, the
        // array-to-slice rewrite, the write-through-a-copy checks) is recorded
        // on the *value* node so lowering still sees it; the mark node only
        // gets a type for any later query.
        let wrapper = arg;
        let (mark, arg) = split_arg(arg);
        self.check_arg_mark(mark, access, arg);
        self.seed_closure_params(arg, expected);
        let actual = match self.precomputed_arg_types.remove(&arg.id) {
            Some(known) => known,
            None => self.check_expr(arg),
        };
        if mark.is_some() {
            self.types.insert(wrapper.id, actual);
        }
        // E4110 (Phase 41 rev 9, BLK-3): a `write` parameter given a write-return
        // result would write through a copy.
        if matches!(access, Some(Access::Write)) && self.is_write_return_rooted(arg) {
            self.reject_write_return_store(arg.span);
        }
        self.reject_write_of_read_binding(access, arg);
        // Phase 40 P40.4.10: an argument to a `move` parameter consumes the
        // value. `read`/`write` parameters borrow and stay accepted.
        if matches!(access, Some(Access::Move)) {
            self.reject_fixed_address_move(arg, actual);
            // Phase 41 rev 12 (P41.3.7): the callee becomes the owner of a `move`
            // argument, so a view would be destroyed by the callee and by the
            // value it came from.
            self.reject_view_into_owner(arg, expected, "an owned parameter");
            // A cursor is copyable, but moving a borrowed one into opaque
            // storage (e.g. Array.push) would erase its source lifetime.
            if crate::meta::borrowed_cursor(&self.cx, &self.tables, actual)
                && self.expr_contains_view(arg)
            {
                self.errors.push(
                    Diagnostic::error("E5410", "a borrowed iterator escapes its owner")
                        .with_primary(arg.span, "use the iterator while its source is borrowed"),
                );
            }
            // Phase 54 rev 17 (54-B1): a `move Slice<T>` parameter cannot take a
            // view of an owned `[T]` (named owner or literal) - the view would be
            // transferred while the owner still drops. E0801 does not apply: the
            // owner is not moved.
            let want = self.cx.resolve(expected);
            let have = self.cx.resolve(actual);
            if let (TyKind::Slice(want_elem), TyKind::OwnedSlice(have_elem)) =
                (self.cx.kind(want).clone(), self.cx.kind(have).clone())
            {
                if self.cx.unify(want_elem, have_elem) {
                    self.errors.push(
                        Diagnostic::error(
                            "E5410",
                            "a `move Slice<T>` parameter cannot take a view of an owned `[T]`: \
                             the view would outlive the owner, which still drops it",
                        )
                        .with_primary(arg.span, "view of an owned array"),
                    );
                    return actual;
                }
            }
            // Phase 54 rev 17 (54-B1): a literal `[T]` temporary at a `move
            // Slice<T>` parameter is the same escape as at `write` (and the
            // array-to-slice coercion is not available to `move`), so report
            // E5410 instead of an ordinary type mismatch.
            if matches!(self.cx.kind(self.cx.resolve(expected)), TyKind::Slice(_))
                && self.arg_carries_literal_loan(arg)
            {
                self.reject_literal_loan_escape(arg, "a `move Slice<T>` argument");
                return actual;
            }
        }
        // Phase 54 rev 17 (54-B1): a literal `[T]` temporary at a `write
        // Slice<T>` parameter is E5410 (the view would let the callee write
        // through a handle whose owner dies at the statement's end); a named
        // owner at `write` is a legal loan.
        if matches!(access, Some(Access::Write))
            && matches!(self.cx.kind(self.cx.resolve(expected)), TyKind::Slice(_))
            && self.arg_carries_literal_loan(arg)
        {
            self.reject_literal_loan_escape(arg, "a `write Slice<T>` argument");
            return actual;
        }
        // Surface review A1: a fixed array is passed where a `read` slice of the same element
        // type is expected; the lowering takes the full-range view of it.
        if !matches!(access, Some(Access::Write | Access::Move)) {
            let want = self.cx.resolve(expected);
            let have = self.cx.resolve(actual);
            if let (TyKind::Slice(elem), TyKind::Array(arr_elem, _)) =
                (self.cx.kind(want).clone(), self.cx.kind(have).clone())
            {
                if self.cx.unify(elem, arr_elem) {
                    self.array_to_slice.insert(arg.id, want);
                    return actual;
                }
            }
        }
        self.expect_coerce_value(arg, actual, expected, span);
        actual
    }

    /// S16: the call-site access mark. `write` is a spelling that must agree
    /// with the callee's declared access.
    ///
    /// A mark no `write` parameter backs is **E1004** (the callee would not
    /// write, so the mark lies about the call). An unmarked argument to a
    /// `write` parameter is the lint **W1101**: the callee changes the caller's
    /// value, and a reader coming from TypeScript, Go or Java assumes a value
    /// passed to a function is not changed. An absent declared access (an
    /// `extern` declaration without access information) is unknown, not a
    /// mismatch, so neither is reported.
    fn check_arg_mark(&mut self, mark: Option<Access>, access: Option<Access>, value: &Expr) {
        // A tier-3 UFCS receiver becomes the first argument of the rewritten call
        // (`s.bump(5)` -> `bump(s, 5)`), but it is still a receiver: the language
        // has no spelling for a marked receiver, so the lint does not apply.
        if self.ufcs_receiver_arg.take() == Some(value.id) {
            return;
        }
        match (mark, access) {
            (Some(Access::Write), Some(Access::Write)) => {}
            (Some(Access::Write), Some(other)) => {
                self.errors.push(
                    Diagnostic::error(
                        "E1004",
                        format!(
                            "the `write` mark does not match this parameter: it takes a `{}` access",
                            access_name(Some(other))
                        ),
                    )
                    .with_primary(value.span, "this argument is marked `write`")
                    .with_note(Diagnostic::note(
                        "the mark is a spelling: the callee's declared parameter access decides what the call does",
                    )),
                );
            }
            (None, Some(Access::Write)) => {
                self.errors.push(
                    Diagnostic::warning(
                        "W1101",
                        "this argument is passed to a `write` parameter, which changes the caller's value",
                    )
                    .with_primary(value.span, "mark the call site `write`"),
                );
            }
            _ => {}
        }
    }

    /// True when `value` may introduce struct-`data` interface values that must
    /// not escape the frame: an array literal tracked by `coerce_array_literal`,
    /// a struct/class constructor with a struct-backed interface field, a tuple
    /// literal with a carrying element, a path to a tracked binding or an
    /// interface-typed parameter, a closure that captures a frame-backed
    /// carrier, or a call that launders one (Phase 27 rev 3/4/8). This is the
    /// return-site predicate; there is no heap promotion.
    fn value_carries_struct_data(&self, value: &Expr) -> bool {
        self.value_carries_struct_data_impl(value, true)
    }

    /// As [`Self::value_carries_struct_data`], but a path to an interface-typed
    /// parameter is **not** a carrier: its `data` points into the *caller's*
    /// frame, which outlives the callee, so a value built from a parameter is
    /// safe until the caller launders it (which the call rule catches). Used for
    /// the aggregate/closure marking so a parameter does not poison every
    /// aggregate that stores it (e.g. the `core.iter` adapters).
    fn value_is_frame_backed(&self, value: &Expr) -> bool {
        self.value_carries_struct_data_impl(value, false)
    }

    fn value_carries_struct_data_impl(&self, value: &Expr, include_params: bool) -> bool {
        if self.struct_data_literals.contains(&value.id) {
            return true;
        }
        match &value.kind {
            ExprKind::Path(_) => {
                if let Some(def) = self.res.def_of(value.id) {
                    return self.struct_data_locals.contains(&def)
                        || (include_params && self.param_may_carry_struct_data(def));
                }
                false
            }
            ExprKind::Tuple(elems) => elems
                .iter()
                .any(|e| self.value_carries_struct_data_impl(e, include_params)),
            // Phase 27 rev 8: a closure that captures a frame-backed carrier.
            ExprKind::Closure { body, .. } => self.block_references_struct_data(body),
            // Phase 27 rev 8: a call that launders a frame-backed value.
            ExprKind::Call { .. } => self.call_result_may_carry_struct_data(value),
            _ => false,
        }
    }

    /// True when `def` is a parameter whose declared type is an interface value:
    /// its concrete implementer is unknown at the return site, so a value with
    /// this provenance may carry struct-`data` (Phase 27 rev 8, the G03
    /// parameter-provenance residual).
    fn param_may_carry_struct_data(&self, def: DefId) -> bool {
        if self.defs.get(def).kind != DefKind::Param {
            return false;
        }
        match self.local_types.get(&def).copied() {
            Some(ty) => matches!(self.cx.kind(self.cx.resolve(ty)), TyKind::Interface(_, _)),
            None => false,
        }
    }

    /// True when a call's result type is an interface value **and** a frame-backed
    /// value crossed the call boundary (a struct value coerced into an interface
    /// parameter, or a tracked carrier): the callee can then hand that frame
    /// `data` straight back, so the result may carry it (Phase 27 rev 8,
    /// parameter-provenance/call-chain escape). A call that only receives
    /// heap-stable arguments (e.g. the allocator's `raw_read`) is not flagged.
    fn call_result_may_carry_struct_data(&self, call: &Expr) -> bool {
        let result_is_iface = match self.types.get(&call.id).copied() {
            Some(ty) => matches!(self.cx.kind(self.cx.resolve(ty)), TyKind::Interface(_, _)),
            None => false,
        };
        if !result_is_iface {
            return false;
        }
        let ExprKind::Call { args, .. } = &call.kind else {
            return false;
        };
        args.iter().any(|arg| {
            self.value_is_frame_backed(arg)
                || self.types.get(&arg.id).copied().is_some_and(|ty| {
                    matches!(self.cx.kind(self.cx.resolve(ty)), TyKind::Struct(..))
                })
        })
    }

    /// True when a block references a struct-`data` carrier (a tracked binding,
    /// an interface-typed parameter, a carrier constructor/literal, an
    /// interface-typed call result, or a nested closure). Used for closure
    /// captures (Phase 27 rev 8): a closure that references a carrier captures
    /// it and must not escape the frame.
    fn block_references_struct_data(&self, block: &Block) -> bool {
        block
            .stmts
            .iter()
            .any(|s| self.stmt_references_struct_data(s))
    }

    fn stmt_references_struct_data(&self, stmt: &Stmt) -> bool {
        match &stmt.kind {
            StmtKind::Let { init, .. } => init
                .as_ref()
                .is_some_and(|e| self.expr_references_struct_data(e)),
            StmtKind::Expr(e) => self.expr_references_struct_data(e),
            StmtKind::Return(Some(e)) => self.expr_references_struct_data(e),
            StmtKind::If { cond, then, els } => {
                self.expr_references_struct_data(cond)
                    || self.block_references_struct_data(then)
                    || els
                        .as_ref()
                        .is_some_and(|e| self.stmt_references_struct_data(e))
            }
            StmtKind::IfLet {
                scrutinee,
                then,
                els,
                ..
            } => {
                self.expr_references_struct_data(scrutinee)
                    || self.block_references_struct_data(then)
                    || els
                        .as_ref()
                        .is_some_and(|e| self.stmt_references_struct_data(e))
            }
            StmtKind::Match { scrutinee, arms } => {
                self.expr_references_struct_data(scrutinee)
                    || arms.iter().any(|arm| {
                        arm.guard
                            .as_ref()
                            .is_some_and(|g| self.expr_references_struct_data(g))
                            || self.block_references_struct_data(&arm.body)
                    })
            }
            StmtKind::While { cond, body } => {
                self.expr_references_struct_data(cond) || self.block_references_struct_data(body)
            }
            StmtKind::WhileLet {
                scrutinee, body, ..
            } => {
                self.expr_references_struct_data(scrutinee)
                    || self.block_references_struct_data(body)
            }
            StmtKind::Region { body }
            | StmtKind::Concurrent { body }
            | StmtKind::Spawn { body }
            | StmtKind::Parallel { body, .. } => self.block_references_struct_data(body),
            StmtKind::For { iter, body, .. } => {
                self.expr_references_struct_data(iter) || self.block_references_struct_data(body)
            }
            StmtKind::ForType { body, .. } => self.block_references_struct_data(body),
            StmtKind::ForField { body, .. } => self.block_references_struct_data(body),
            StmtKind::ForItem { body, .. } => self.block_references_struct_data(body),
            StmtKind::When { arms, else_block } => {
                arms.iter()
                    .any(|(_, b)| self.block_references_struct_data(b))
                    || else_block
                        .as_ref()
                        .is_some_and(|b| self.block_references_struct_data(b))
            }
            StmtKind::Item(_)
            | StmtKind::Break
            | StmtKind::Continue
            | StmtKind::Join
            | StmtKind::Return(None) => false,
        }
    }

    fn expr_references_struct_data(&self, expr: &Expr) -> bool {
        if self.value_is_frame_backed(expr) {
            return true;
        }
        Self::expr_children(expr)
            .into_iter()
            .any(|child| self.expr_references_struct_data(child))
    }

    /// Immediate sub-expressions of an expression (closure-capture scan; the
    /// AST has no shared visitor).
    fn expr_children(expr: &Expr) -> Vec<&Expr> {
        let mut out: Vec<&Expr> = Vec::new();
        match &expr.kind {
            ExprKind::Binary { lhs, rhs, .. } => {
                out.push(lhs);
                out.push(rhs);
            }
            ExprKind::Unary { operand, .. } => out.push(operand),
            ExprKind::Arg { value, .. } => out.push(value),
            ExprKind::Call { callee, args } => {
                out.push(callee);
                out.extend(args.iter());
            }
            ExprKind::Field { base, .. } => out.push(base),
            ExprKind::Index { base, index } => {
                out.push(base);
                out.push(index);
            }
            ExprKind::Projection { base, handle } => {
                out.push(base);
                out.push(handle);
            }
            ExprKind::StructLit { fields, .. } => {
                out.extend(fields.iter().filter_map(|f| f.value.as_ref()));
            }
            ExprKind::VariantStructLit { base, fields, .. } => {
                out.push(base);
                out.extend(fields.iter().filter_map(|f| f.value.as_ref()));
            }
            ExprKind::Template { parts } => {
                out.extend(parts.iter().filter_map(|p| match p {
                    TemplatePart::Interp(e) => Some(e),
                    TemplatePart::Text(_) => None,
                }));
            }
            ExprKind::Is { scrutinee, .. } => out.push(scrutinee),
            ExprKind::TryElse { operand, residual } => {
                out.push(operand);
                match residual {
                    ElseResidual::Return => {}
                    ElseResidual::Bind { body, .. } => Self::collect_block_exprs(body, &mut out),
                    ElseResidual::Fallback(e) => out.push(e),
                }
            }
            ExprKind::Move(operand) | ExprKind::Await(operand) => out.push(operand),
            ExprKind::ParallelFor { lowered, .. } => out.push(lowered),
            ExprKind::Tuple(elems) | ExprKind::Array(elems) => out.extend(elems.iter()),
            ExprKind::ArrayRepeat { value, count } => {
                out.push(value);
                out.push(count);
            }
            ExprKind::Block(block) => Self::collect_block_exprs(block, &mut out),
            ExprKind::If { cond, then, els } => {
                out.push(cond);
                Self::collect_block_exprs(then, &mut out);
                if let Some(els) = els {
                    out.push(els);
                }
            }
            ExprKind::Match { scrutinee, arms } => {
                out.push(scrutinee);
                for arm in arms {
                    if let Some(guard) = &arm.guard {
                        out.push(guard);
                    }
                    Self::collect_block_exprs(&arm.body, &mut out);
                }
            }
            ExprKind::ResultCtor { value, .. } => out.push(value),
            ExprKind::Range { start, end, .. } => {
                out.extend(start.as_deref());
                out.extend(end.as_deref());
            }
            ExprKind::Assign { target, value, .. } => {
                out.push(target);
                out.push(value);
            }
            ExprKind::Literal(_)
            | ExprKind::Path(_)
            | ExprKind::ContextualVariant { .. }
            | ExprKind::TypeRef(_)
            | ExprKind::Closure { .. }
            | ExprKind::Error => {}
        }
        out
    }

    fn collect_block_exprs<'e>(block: &'e Block, out: &mut Vec<&'e Expr>) {
        for stmt in &block.stmts {
            Self::collect_stmt_exprs(stmt, out);
        }
    }

    fn collect_stmt_exprs<'e>(stmt: &'e Stmt, out: &mut Vec<&'e Expr>) {
        match &stmt.kind {
            StmtKind::Let { init, .. } => {
                if let Some(e) = init {
                    out.push(e);
                }
            }
            StmtKind::Expr(e) => out.push(e),
            StmtKind::If { cond, then, els } => {
                out.push(cond);
                Self::collect_block_exprs(then, out);
                if let Some(els) = els {
                    Self::collect_stmt_exprs(els, out);
                }
            }
            StmtKind::IfLet {
                scrutinee,
                then,
                els,
                ..
            } => {
                out.push(scrutinee);
                Self::collect_block_exprs(then, out);
                if let Some(els) = els {
                    Self::collect_stmt_exprs(els, out);
                }
            }
            StmtKind::Match { scrutinee, arms } => {
                out.push(scrutinee);
                for arm in arms {
                    if let Some(g) = &arm.guard {
                        out.push(g);
                    }
                    Self::collect_block_exprs(&arm.body, out);
                }
            }
            StmtKind::While { cond, body } => {
                out.push(cond);
                Self::collect_block_exprs(body, out);
            }
            StmtKind::WhileLet {
                scrutinee, body, ..
            } => {
                out.push(scrutinee);
                Self::collect_block_exprs(body, out);
            }
            StmtKind::Region { body }
            | StmtKind::Concurrent { body }
            | StmtKind::Spawn { body }
            | StmtKind::Parallel { body, .. } => Self::collect_block_exprs(body, out),
            StmtKind::For { iter, body, .. } => {
                out.push(iter);
                Self::collect_block_exprs(body, out);
            }
            StmtKind::ForType { body, .. } => Self::collect_block_exprs(body, out),
            StmtKind::ForField { body, .. } => Self::collect_block_exprs(body, out),
            StmtKind::ForItem { body, .. } => Self::collect_block_exprs(body, out),
            StmtKind::When { arms, else_block } => {
                for (_, b) in arms {
                    Self::collect_block_exprs(b, out);
                }
                if let Some(b) = else_block {
                    Self::collect_block_exprs(b, out);
                }
            }
            StmtKind::Return(Some(e)) => out.push(e),
            StmtKind::Item(_)
            | StmtKind::Break
            | StmtKind::Continue
            | StmtKind::Join
            | StmtKind::Return(None) => {}
        }
    }

    /// True when a value of this type could contain struct-`data` interface
    /// values: an interface-element slice, or (recursively) a tuple,
    /// optional, or result nesting one. Scalar leaves (integers, strings,
    /// Ã¢â‚¬Â¦) return false so destructuring them out of a carrying composite
    /// never tracks them. Struct/class/enum bounds return true on doubt:
    /// their destructured sub-patterns receive `unknown()` types, so the
    /// gate cannot see through them Ã¢â‚¬â€ and returning such a value may
    /// genuinely escape nested struct data.
    fn ty_may_carry_struct_data(&self, ty: TyId) -> bool {
        match self.cx.kind(self.cx.resolve(ty)).clone() {
            TyKind::Bool
            | TyKind::Int(_)
            | TyKind::Uint(_)
            | TyKind::Float(_)
            | TyKind::Char
            | TyKind::Str
            | TyKind::Unit
            | TyKind::Never => false,
            TyKind::Slice(elem)
            | TyKind::OwnedSlice(elem)
            | TyKind::Array(elem, _)
            | TyKind::QualifiedOutput(elem, _)
            | TyKind::PackElement(elem, _) => {
                if matches!(self.cx.kind(self.cx.resolve(elem)), TyKind::Interface(_, _)) {
                    return true;
                }
                self.ty_may_carry_struct_data(elem)
            }
            TyKind::Tuple(elems) => elems.iter().any(|e| self.ty_may_carry_struct_data(*e)),
            TyKind::Optional(inner)
            | TyKind::Range(inner, _)
            | TyKind::RangeTo(inner, _)
            | TyKind::RangeFrom(inner) => self.ty_may_carry_struct_data(inner),
            TyKind::Result(ok, err) => {
                self.ty_may_carry_struct_data(ok) || self.ty_may_carry_struct_data(err)
            }
            _ => true,
        }
    }

    /// Updates struct-`data` tracking for `target = value` (covers `let`
    /// with an initializer and plain assignment): the target binding is
    /// tracked when `value` may introduce struct-`data` interface values Ã¢â‚¬â€
    /// an array literal with struct elements, a transfer from another tracked
    /// binding, or a concrete struct coerced to an interface value
    /// (`coerce_is_struct_backed`, Phase 27 rev 4). Any other value clears the
    /// binding.
    fn track_struct_data_assign(
        &mut self,
        target: Option<DefId>,
        value: &Expr,
        value_ty: TyId,
        target_ty: TyId,
    ) {
        let Some(def) = target else { return };
        if self.value_carries_struct_data(value)
            || self.coerce_is_struct_backed(value_ty, target_ty)
        {
            self.struct_data_locals.insert(def);
        } else {
            self.struct_data_locals.remove(&def);
        }
    }

    /// True when coercing a value of type `actual` into interface `expected`
    /// stores the address of frame storage in the fat pointer's `data` (a
    /// struct implementer), as opposed to a heap-stable class handle.
    /// Requires `implements`, mirroring `expect_coerce`, so a non-implementer
    /// is reported once by the mismatch path and not again as an escape.
    fn coerce_is_struct_backed(&self, actual: TyId, expected: TyId) -> bool {
        let iface = match self.cx.kind(self.cx.resolve(expected)).clone() {
            TyKind::Interface(iface, _) => iface,
            _ => return false,
        };
        let def = match self.cx.kind(self.cx.resolve(actual)).clone() {
            TyKind::Struct(def, _) => def,
            _ => return false,
        };
        self.tables
            .impls
            .get(&def)
            .map(|v| v.iter().any(|(i, _)| *i == iface))
            .unwrap_or(false)
    }

    /// Reports E2511 for a struct-`data` interface value escaping through a
    /// return (Phase 27 rev 3 slice rule, extended to single values in rev 4 and
    /// to aggregates/parameters/closures/calls in rev 8): struct `data` is the
    /// address of a frame temporary, so the value would dangle for the caller.
    /// Returned interface values must use class implementers (heap-stable
    /// `data`). Rev 8 moved this off the overloaded E0301 (whose Ã‚Â§7 meaning is
    /// the coercion mismatch) onto the dedicated code.
    fn struct_data_escape(&mut self, span: Span) {
        self.errors.push(
            Diagnostic::error(
                "E2511",
                "cannot return an interface value backed by struct frame data: \
                 struct `data` points to frame storage that dies with this call",
            )
            .with_primary(span, "struct data would dangle for the caller"),
        );
    }

    /// Like `expect`, but allows widening `T` to `T?`.
    fn expect_coerce(&mut self, actual: TyId, expected: TyId, span: Span) {
        // Phase 54 Ã‚Â§2.7 item 6 / Phase 03 Ã‚Â§5.9 (**E0301**): an `unknown` value does
        // **not** implicitly convert to a concrete type Ã¢â‚¬â€ only `x is T` narrows it.
        // `T -> unknown` and `unknown -> unknown` stay allowed (the `unify` arm
        // below still accepts them).
        if matches!(self.cx.kind(self.cx.resolve(actual)), TyKind::Unknown)
            && !matches!(self.cx.kind(self.cx.resolve(expected)), TyKind::Unknown)
        {
            self.mismatch(actual, expected, span);
            return;
        }
        if self.cx.unify(actual, expected) {
            return;
        }
        let expected_resolved = self.cx.resolve(expected);
        if let TyKind::Optional(inner) = self.cx.kind(expected_resolved).clone() {
            if self.cx.unify(actual, inner) {
                return;
            }
        }
        // Class upcast: `Dog` where `Animal` is expected (identity-preserving,
        // no slicing).
        let actual_resolved = self.cx.resolve(actual);
        if let (TyKind::Class(sub, _), TyKind::Class(sup, sup_args)) = (
            self.cx.kind(actual_resolved).clone(),
            self.cx.kind(expected_resolved).clone(),
        ) {
            // Phase 22 C5a: the base's arguments as the subclass gives them must
            // agree (`D<i32>` -> `B<i32>` yes, `D<i32>` -> `B<i64>` no). An
            // inference variable in the target is bound by the agreement.
            if self.is_class_subtype(sub, sup) {
                if let Some(inherited) = self.class_ancestor_args(actual_resolved, sup) {
                    let expected_args = sup_args.types().to_vec();
                    if inherited.consts == sup_args.consts
                        && inherited.types.len() == expected_args.len()
                        && inherited
                            .types
                            .iter()
                            .zip(&expected_args)
                            .all(|(a, b)| self.cx.unify(*a, *b))
                    {
                        return;
                    }
                }
            }
        }
        // Concrete struct/class -> interface value (fat pointer), if it
        // implements the interface. Struct values are addressed; classes are
        // already handles.
        if let TyKind::Interface(iface, expected_args) = self.cx.kind(expected_resolved).clone() {
            let concrete = match self.cx.kind(actual_resolved).clone() {
                TyKind::Struct(def, _) | TyKind::Class(def, _) => Some(def),
                _ => None,
            };
            if let Some(def) = concrete {
                // The implementer may name a sub-interface: the design refines
                // contracts, so implementing `Persistable` is implementing its
                // super-interfaces too.
                if implements_interface(&self.tables, def, iface) {
                    // Phase 50 Ã‚Â§3.4 (P50-I4-R2): a parameterized target takes
                    // the implementer instantiation it names, so
                    // `Iterator<string>` does not accept an `ArrayIter<i32>`
                    // value Ã¢â‚¬â€ the itable would dispatch the other element type.
                    // An unparameterized target keeps the def-only rule, and an
                    // interface reached only through the implementer's base
                    // type has no direct `implements` clause to read (left
                    // permissive; a residual of the inherited-interface case).
                    if expected_args.types().is_empty() {
                        return;
                    }
                    let map = self.decl_param_map(actual);
                    if let Some(impl_args) = self.tables.impl_iface_args.get(&(def, iface)).cloned()
                    {
                        if impl_args.len() == expected_args.types().len() {
                            let mut ok = true;
                            for (impl_arg, expected_arg) in
                                impl_args.iter().zip(expected_args.types().iter())
                            {
                                let impl_arg = self.substitute(*impl_arg, &map);
                                if !self.cx.unify(impl_arg, *expected_arg) {
                                    ok = false;
                                    break;
                                }
                            }
                            if ok {
                                return;
                            }
                        }
                    }
                }
            }
        }
        self.mismatch(actual, expected, span);
    }

    /// Tests whether `actual` can be used where `expected` is required, without
    /// emitting a diagnostic. Used to rank overload candidates.
    fn coerce_ok(&mut self, actual: TyId, expected: TyId) -> bool {
        // An `unknown` value does not implicitly convert to a concrete type
        // (see `expect_coerce`); `T -> unknown` and `unknown -> unknown` still do.
        if matches!(self.cx.kind(self.cx.resolve(actual)), TyKind::Unknown)
            && !matches!(self.cx.kind(self.cx.resolve(expected)), TyKind::Unknown)
        {
            return false;
        }
        if self.cx.unify(actual, expected) {
            return true;
        }
        let er = self.cx.resolve(expected);
        if let TyKind::Optional(inner) = self.cx.kind(er).clone() {
            if self.cx.unify(actual, inner) {
                return true;
            }
        }
        false
    }

    /// Read-only overload-ranking probe for an array-literal argument against
    /// an interface-element slice/array parameter (Phase 24 rev 6, G08). True
    /// when every literal element is already a value of the same interface or a
    /// concrete `implements` implementer. Emits nothing and binds nothing
    /// (unlike [`coerce_ok`]): the winning candidate's literal is claimed, and
    /// its elements checked with the existing E0301 rule, by
    /// `expect_coerce_value` after selection. An element whose type is not a
    /// resolved interface/struct/class (e.g. a still-open inference variable)
    /// makes the candidate fail, so an unsound candidate is never preferred.
    fn array_literal_coerces_to(&self, value: &Expr, target: TyId) -> bool {
        let ExprKind::Array(elems) = &value.kind else {
            return false;
        };
        let expected_elem = match self.cx.kind(self.cx.resolve(target)).clone() {
            TyKind::Slice(elem) | TyKind::OwnedSlice(elem) | TyKind::Array(elem, _) => {
                self.cx.resolve(elem)
            }
            _ => return false,
        };
        let TyKind::Interface(iface, _) = self.cx.kind(expected_elem).clone() else {
            return false;
        };
        elems.iter().all(|elem_expr| {
            let Some(actual) = self.types.get(&elem_expr.id).copied() else {
                return false;
            };
            match self.cx.kind(self.cx.resolve(actual)).clone() {
                TyKind::Interface(other, _) => other == iface,
                TyKind::Struct(def, _) | TyKind::Class(def, _) => {
                    implements_interface(&self.tables, def, iface)
                }
                _ => false,
            }
        })
    }

    /// Records declared parameter access for overload access-compatibility
    /// filtering (Phase 24 rev 4, G08).
    fn record_param_access(&mut self, params: &[Param]) {
        for param in params {
            if let Some(pdef) = self.res.def_of(param.id) {
                self.tables.binding_access.insert(pdef, param.access);
                if matches!(param.access, None | Some(Access::Read)) {
                    self.read_bindings.insert(pdef);
                }
            }
        }
    }

    /// Declared access available at a call-site expression for overload
    /// access-compatibility filtering. A `Path` to a recorded binding yields
    /// its access; anything else is unknown (`None`, never excluding).
    fn call_site_access(&self, expr: &Expr) -> Option<Access> {
        if let ExprKind::Path(_) = &expr.kind {
            if let Some(def) = self.res.def_of(expr.id) {
                if let Some(access) = self.tables.binding_access.get(&def) {
                    return *access;
                }
            }
        }
        None
    }

    /// True when some candidate parameter access demand exceeds what the
    /// corresponding call-site argument offers (Phase 24 rev 4, G08).
    /// `pdefs` parallels the callee parameter list.
    fn args_access_excluded(&self, args: &[Expr], pdefs: &[DefId]) -> bool {
        for (arg, pdef) in args.iter().zip(pdefs.iter()) {
            let demand = self.tables.binding_access.get(pdef).copied().flatten();
            if access_rank(demand) > access_rank(self.call_site_access(arg)) {
                return true;
            }
        }
        false
    }

    /// Read-only bound probe for ranking a generic overload candidate
    /// (Phase 24 rev 7, G08). Frozen Ã‚Â§5.4 orders `exact concrete > constrained
    /// generic > allowed conversion > unconstrained generic` and validates
    /// declared bounds *before* ordering, so this classifies a member without
    /// emitting a diagnostic or mutating the type context.
    ///
    /// A bound is decided only when the bounded parameter occurs **directly**
    /// as one of the member's parameter types and the corresponding argument
    /// resolves to a nominal `struct`/`enum` (the same kinds the direct
    /// generic-call bound check validates). Nested generic occurrences
    /// (`[T]`, tuples), interface/`class`/open argument types, and
    /// `where`-only constraints are [`GenericBoundProbe::Undecided`] and never
    /// promote or exclude the candidate.
    fn probe_generic_bounds(&self, sig: &FnSig, arg_tys: &[TyId]) -> GenericBoundProbe {
        let mut saw_bound = false;
        let mut undecided = false;
        for generic in &sig.generics {
            let Some(bounds) = self.tables.param_bounds.get(generic) else {
                continue;
            };
            saw_bound = true;
            let Some(param_ty) = self.cx.lookup(&TyKind::Param(*generic)) else {
                undecided = true;
                continue;
            };
            let Some(arg) = arg_tys
                .iter()
                .zip(sig.params.iter())
                .find(|(_, p)| self.cx.resolve(**p) == param_ty)
                .map(|(a, _)| *a)
            else {
                undecided = true;
                continue;
            };
            let def = match self.cx.kind(self.cx.resolve(arg)).clone() {
                TyKind::Struct(def, _) | TyKind::Enum(def, _) => def,
                _ => {
                    undecided = true;
                    continue;
                }
            };
            for bound in bounds {
                if !implements_interface(&self.tables, def, *bound) {
                    return GenericBoundProbe::Unmet;
                }
            }
        }
        if !saw_bound {
            GenericBoundProbe::Unconstrained
        } else if undecided {
            GenericBoundProbe::Undecided
        } else {
            GenericBoundProbe::Satisfied
        }
    }

    /// Phase 24 rev 5 (G08): reports **E2803** when a single (non-overload)
    /// method call's call-site receiver access is weaker than the target
    /// method's declared `self` access. Returns `true` when the call must be
    /// rejected. This is a call-site rule; **E2502** stays declaration-side.
    fn reject_weak_receiver_access(
        &mut self,
        method: &Symbol,
        demand: Option<Access>,
        available: Option<Access>,
        span: Span,
    ) -> bool {
        if access_rank(demand) <= access_rank(available) {
            return false;
        }
        self.errors.push(
            Diagnostic::error(
                "E2803",
                format!(
                    "method `{method}` requires `{}` access on its receiver, \
                     but only `{}` is available",
                    access_name(demand),
                    access_name(available),
                ),
            )
            .with_primary(span, "receiver access not satisfied"),
        );
        true
    }

    /// Validates declared interface bounds on inferred generic parameters
    /// (`E2406`), shared by the extension single-method and overload paths.
    /// A non-nominal concrete type (primitive, tuple, Ã¢â‚¬Â¦) can never satisfy a
    /// nominal interface bound and is reported, not skipped.
    fn check_inferred_param_bounds(&mut self, generics: &[DefId], map: &HashMap<DefId, TyId>) {
        for generic in generics {
            let Some(bounds) = self.tables.param_bounds.get(generic).cloned() else {
                continue;
            };
            let Some(concrete) = map.get(generic).copied() else {
                continue;
            };
            for bound in bounds {
                let required = self.bound_required_args(*generic, bound, map);
                if !matches!(
                    self.check_bound(concrete, bound, &required),
                    BoundCheck::Unsatisfied
                ) {
                    continue;
                }
                let resolved = self.cx.resolve(concrete);
                let subject = match self.cx.kind(resolved).clone() {
                    TyKind::Struct(d, _) | TyKind::Enum(d, _) | TyKind::Class(d, _) => {
                        self.defs.get(d).name.to_string()
                    }
                    _ => self.cx.display(resolved),
                };
                self.errors.push(
                    Diagnostic::error(
                        "E2406",
                        format!(
                            "`{subject}` does not satisfy the generic bound `{}`",
                            self.defs.get(bound).name
                        ),
                    )
                    .with_primary(self.defs.get(bound).span, "bound declared here"),
                );
            }
        }
    }

    /// Phase 48 Ã‚Â§5.3/Ã‚Â§7: a method-level `where` failure reports **E4804**
    /// (distinct from the free-function **E4201**).
    fn check_method_where_clause(
        &mut self,
        def: DefId,
        env: &HashMap<DefId, TyId>,
        const_env: &HashMap<u32, crate::const_generic::ConstTerm>,
        span: Span,
    ) {
        let Some(clause) = self.tables.where_clauses.get(&def).cloned() else {
            return;
        };
        let unsatisfied = match self.eval_predicate(&clause, env, const_env) {
            Some(value) => !value,
            None => {
                if let PredicateExpr::Property { ty, name, .. } = &clause {
                    let operand = self.predicate_operand_ty(ty, env);
                    if let Some(operand) = operand {
                        if matches!(self.cx.kind(self.cx.resolve(operand)), TyKind::Param(_)) {
                            let caller_clause = self
                                .current_callable
                                .and_then(|caller| self.tables.where_clauses.get(&caller))
                                .cloned();
                            !caller_clause.is_some_and(|caller_clause| {
                                self.caller_guarantees_property(&caller_clause, operand, name)
                            })
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                } else {
                    false
                }
            }
        };
        if unsatisfied {
            self.errors.push(
                Diagnostic::error(
                    "E4804",
                    "the `where` constraint of this method is not satisfied",
                )
                .with_primary(span, "constraint not satisfied"),
            );
        }
    }

    fn caller_guarantees_property(
        &mut self,
        clause: &PredicateExpr,
        operand: TyId,
        name: &Symbol,
    ) -> bool {
        match clause {
            PredicateExpr::Property { ty, name: own, .. } if own == name => {
                let caller_ty = self.lower_type(ty);
                self.cx.resolve(caller_ty) == self.cx.resolve(operand)
            }
            PredicateExpr::And(a, b, _) => {
                self.caller_guarantees_property(a, operand, name)
                    || self.caller_guarantees_property(b, operand, name)
            }
            PredicateExpr::Paren(inner, _) => self.caller_guarantees_property(inner, operand, name),
            _ => false,
        }
    }

    /// Diagnostic name of a type: the canonical `package vX::module::Name` that
    /// whole-graph resolution recorded (A44-10/G44-10), so two same-named types
    /// from different packages are distinguishable; otherwise the structural
    /// user-facing name.
    fn display_type(&self, ty: TyId) -> String {
        let resolved = self.cx.resolve(ty);
        let def = match self.cx.kind(resolved) {
            TyKind::Struct(d, _)
            | TyKind::Class(d, _)
            | TyKind::Enum(d, _)
            | TyKind::Interface(d, _)
            | TyKind::Distinct(d) => Some(*d),
            _ => None,
        };
        if let Some(def) = def {
            if let Some(name) = self.res.def_qualified.get(&def) {
                if Some(def) == self.tables.task_def {
                    if let TyKind::Struct(_, args) = self.cx.kind(resolved) {
                        let values = args
                            .types()
                            .iter()
                            .map(|t| type_name(&self.cx, self.defs, *t))
                            .collect::<Vec<_>>();
                        return format!("{name}<{}>", values.join(", "));
                    }
                }
                return name.clone();
            }
        }
        type_name(&self.cx, self.defs, ty)
    }

    fn mismatch(&mut self, actual: TyId, expected: TyId, span: Span) {
        let expected_text = self.display_type(expected);
        let int_to_float = matches!(self.cx.kind(self.cx.resolve(actual)),
            TyKind::Infer(v) if self.cx.is_int_var(*v))
            && matches!(self.cx.kind(self.cx.resolve(expected)), TyKind::Float(_));
        let actual_text = if int_to_float {
            "integer literal".to_string()
        } else {
            self.display_type(actual)
        };
        // Mixing a `distinct` type with its base is reported specifically.
        if self.distinct_related(actual, expected) {
            self.errors.push(
                Diagnostic::error(
                    "E3902",
                    format!(
                        "`{actual_text}` and `{expected_text}` are distinct types; \
                         use `T.distinct(x)` / `x.underlying()`"
                    ),
                )
                .with_primary(span, "distinct type mismatch"),
            );
            return;
        }
        let mut diagnostic = Diagnostic::error(
            "E0301",
            format!("mismatched types: expected `{expected_text}`, found `{actual_text}`"),
        )
        .with_primary(span, "type mismatch");
        if int_to_float {
            diagnostic = diagnostic.with_note(Diagnostic::note(
                "use a floating-point literal such as 2.0 or convert the argument explicitly",
            ));
        }
        // A54-07 (P54.2.3 item 4): two instantiations of one generic type that
        // differ only in a const argument are compared structurally after the
        // limited normalization; say so, once, instead of leaving the reader to
        // infer a theorem prover that does not exist.
        if self.const_args_differ(actual, expected) {
            diagnostic = diagnostic.with_note(Diagnostic::note(
                "generic const arguments are compared structurally after a limited                  normalization (`N + 0` -> `N`, `N * 1` -> `N`); commutative reordering and                  solving are not performed, so write the same spelling on both sides",
            ));
        }
        self.errors.push(diagnostic);
    }

    /// True when both types are the same nominal generic type and their const
    /// arguments differ (A54-07).
    fn const_args_differ(&self, a: TyId, b: TyId) -> bool {
        let kinds = |ty: TyId| self.cx.kind(self.cx.resolve(ty)).clone();
        let (ka, kb) = (kinds(a), kinds(b));
        let args = |kind: &TyKind| match kind {
            TyKind::Struct(def, args)
            | TyKind::Class(def, args)
            | TyKind::Enum(def, args)
            | TyKind::Interface(def, args) => Some((*def, args.consts.clone())),
            _ => None,
        };
        match (args(&ka), args(&kb)) {
            (Some((da, ca)), Some((db, cb))) => da == db && !ca.is_empty() && ca != cb,
            _ => false,
        }
    }

    /// True when one side is a `distinct` type and the other is its base.
    fn distinct_related(&self, a: TyId, b: TyId) -> bool {
        let kinds = |ty: TyId| self.cx.kind(self.cx.resolve(ty)).clone();
        let (ka, kb) = (kinds(a), kinds(b));
        match (&ka, &kb) {
            (TyKind::Distinct(d), _) => {
                self.tables.distinct_base.get(d) == Some(&self.cx.resolve(b))
            }
            (_, TyKind::Distinct(d)) => {
                self.tables.distinct_base.get(d) == Some(&self.cx.resolve(a))
            }
            _ => false,
        }
    }

    /// A50-owning-storage-16 (Phase 41 rev 14): a function that returns a place (`-> write T`)
    /// borrows for **write** from its first parameter - the loan the caller registers is a
    /// `Write` on it - so that parameter must be declared `write`. A `read` receiver would let a
    /// caller that holds only a read binding write through the result.
    /// Phase 41 rev 15: resolve the names of every declared receiver path to field
    /// `DefId`s (`TypeTables::receiver_paths`) and report the declarations the checker
    /// refuses: a path on an interface slot, `move self.field`, and a name that is not a
    /// field of the receiver.
    fn resolve_receiver_paths(&mut self) {
        for pending in std::mem::take(&mut self.pending_receiver_paths) {
            if pending.slot {
                self.errors.push(
                    Diagnostic::error(
                        "E4110",
                        "an interface slot cannot name a receiver path",
                    )
                    .with_primary(pending.span, "declare the slot with the whole receiver")
                    .with_note(Diagnostic::note(
                        "the interface does not know the fields of its implementers; an implementation may narrow the access (Phase 41 rev 15)",
                    )),
                );
                continue;
            }
            if pending.access == Access::Move {
                self.errors.push(
                    Diagnostic::error("E4110", "`move self.field` is not specified yet")
                        .with_primary(pending.span, "the partial move of a receiver")
                        .with_note(Diagnostic::note(
                            "the grammar accepts it; the checker refuses it until the partial move of a receiver is specified (Phase 41 rev 15)",
                        )),
                );
                continue;
            }
            let Some(sig) = self.tables.fn_sigs.get(&pending.def) else {
                continue;
            };
            let Some(mut ty) = sig.params.first().copied() else {
                continue;
            };
            let mut path: Vec<DefId> = Vec::new();
            for name in &pending.names {
                let resolved = self.cx.resolve(ty);
                let TyKind::Struct(sdef, _) = self.cx.kind(resolved).clone() else {
                    self.errors.push(
                        Diagnostic::error("E0206", format!("no field `{name}` on this type"))
                            .with_primary(pending.span, "a receiver path needs a struct receiver"),
                    );
                    path.clear();
                    break;
                };
                let found = self.tables.struct_fields.get(&sdef).and_then(|fields| {
                    fields
                        .iter()
                        .find(|(field, _, _)| field == name)
                        .map(|(_, fdef, declared)| (*fdef, *declared))
                });
                let Some((fdef, declared)) = found else {
                    self.errors.push(
                        Diagnostic::error("E0206", format!("no field `{name}` on this type"))
                            .with_primary(pending.span, "not a field of the receiver"),
                    );
                    path.clear();
                    break;
                };
                path.push(fdef);
                ty = declared;
            }
            if !path.is_empty() {
                self.tables.receiver_paths.insert(pending.def, path);
            }
        }
    }

    /// The chain `self.a.b` as `(root path node, [a, b])` when it is rooted at the receiver of
    /// the method being checked.
    fn self_chain<'e>(&self, expr: &'e Expr, rest: &mut Vec<Symbol>) -> Option<&'e Expr> {
        let ctx = self.receiver_ctx.as_ref()?;
        match &expr.kind {
            ExprKind::Path(_) if self.res.def_of(expr.id) == Some(ctx.self_def) => Some(expr),
            ExprKind::Field { base, name, .. } => {
                let root = self.self_chain(base, rest)?;
                rest.push(name.clone());
                Some(root)
            }
            _ => None,
        }
    }

    fn path_covers(&self, chain: &[Symbol]) -> bool {
        let Some(ctx) = self.receiver_ctx.as_ref() else {
            return true;
        };
        chain.len() >= ctx.names.len() && chain[..ctx.names.len()] == ctx.names[..]
    }

    /// Phase 41 rev 15: a projection `self.a.b` whose chain the declared path covers marks
    /// its root as covered, so the bare-`self` check does not fire on it.
    fn note_self_projection(&mut self, base: &Expr, name: &Symbol) {
        if self.receiver_ctx.is_none() {
            return;
        }
        let mut chain = Vec::new();
        let Some(root) = self.self_chain(base, &mut chain) else {
            return;
        };
        chain.push(name.clone());
        if self.path_covers(&chain) {
            let id = root.id;
            self.self_covered.insert(id);
        }
    }

    /// Phase 41 rev 15: any use of `self` that is not a projection the declared path covers
    /// is outside the access the method declared (E1001).
    fn check_self_use(&mut self, expr: &Expr, def: DefId) {
        let Some(ctx) = self.receiver_ctx.as_ref() else {
            return;
        };
        if def != ctx.self_def || self.self_covered.contains(&expr.id) {
            return;
        }
        let path = ctx
            .names
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(".");
        self.errors.push(
            Diagnostic::error(
                "E1001",
                "this use of `self` is outside the receiver path the method declared",
            )
            .with_primary(expr.span, format!("only `self.{path}` is covered"))
            .with_note(Diagnostic::note(
                "the receiver access is confined to its declared field path (Phase 41 rev 15)",
            )),
        );
    }

    /// Phase 41 rev 15: the argument of `place(..)` in a method that declares a receiver path
    /// must be rooted at that path.
    pub(crate) fn check_place_arg_rooted(&mut self, arg: &Expr) {
        if self.receiver_ctx.is_none() {
            return;
        }
        let mut chain = Vec::new();
        let root = self.self_chain(arg, &mut chain).map(|root| root.id);
        let rooted = root.is_some() && self.path_covers(&chain);
        if !rooted {
            // One diagnostic for the mistake: the root is reported here, not again as a use
            // of `self` outside the path.
            if let Some(id) = root {
                self.self_covered.insert(id);
            }
            self.errors.push(
                Diagnostic::error(
                    "E4110",
                    "the place must be rooted at the receiver path the method declared",
                )
                .with_primary(arg.span, "not covered by the declared path")
                .with_note(Diagnostic::note(
                    "`place(..)` borrows from the declared path, so its argument must start there (Phase 41 rev 15)",
                )),
            );
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod pointer_width_checks;

/// The class of a fixed-width numeric type (Phase 52 rev 3).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum NumClass {
    Int,
    Uint,
    Float,
}
