//! C backend (Phase 7): lowers MIR to a self-contained C11 translation unit.
//!
//! This is the reference/bootstrap backend. It makes no semantic decisions —
//! everything it needs was decided in MIR — and shares its ABI/model with the
//! LLVM backend yet to come.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write;

use diag::Diagnostic;
use mir::{
    BasicBlock, LocalId, Mir, MirBody, Operand, Rvalue, StaticId, Stmt, Terminator, VariantRef,
};
use resolve::{DefId, DefTable};
use ty::{GenericArgs, TyId, TyKind};

mod body;
mod globals;
mod items;
mod runtime;
mod types;

use types::class_instance_key;

pub use runtime::emit;

/// Narrow inputs for the C backend: only the checked-data fragments codegen may
/// read. `CheckResult` itself no longer crosses the backend boundary.
pub struct BackendInputs<'a> {
    pub tables: &'a ty::TypeTables,
    pub defs: &'a resolve::DefTable,
    pub loop_gating: &'a std::collections::HashMap<(resolve::DefId, mir::BlockId), bool>,
    pub cx: &'a ty::TyCtx,
    pub struct_instances: &'a [ty::StructInstance],
    pub triple: Option<&'a str>,
    pub all_types: &'a [ty::TyId],
}

pub struct CodegenResult {
    pub source: String,
    pub errors: Vec<Diagnostic>,
}

/// Identifies one aggregate C typedef so emission can be dependency-ordered.
///
/// A node is emitted only after every aggregate component it references by
/// value (or, for pointer-based containers, the component typedef whose name it
/// mentions) has been emitted.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum AggKey {
    Vector(u32, i64),
    Matrix(u32, i64, i64),
    Simd(u32, i64),
    Mask(i64),
    Array(u32, i64),
    Tuple(String),
    Struct(DefId),
    StructInstance(usize),
    Optional(u32),
    Result(u32, u32),
    Slice(u32),
    /// The owned dynamic `[T]` (Phase 54 rev 17 54-B1): same `{ ptr, len }` shape
    /// as the view but a distinct C typedef (`tn_oslice_<elem>`).
    OwnedSlice(u32),
    Range(u32),
    Class(DefId),
    /// A generic class instance by `struct_instances` index (`tn_c<def>_<index>`,
    /// class monomorphization C3).
    ClassInstance(usize),
    /// A non-generic user-defined enum (`tn_enum_<def>`, G07 core).
    Enum(DefId),
    /// A generic enum instantiation by `struct_instances` index
    /// (`tn_enum_<def>_<index>`, G07 core).
    EnumInstance(usize),
}

struct Generator<'a> {
    cx: &'a ty::TyCtx,
    tables: &'a ty::TypeTables,
    struct_instances: &'a [ty::StructInstance],
    defs: &'a DefTable,
    /// Stable symbols of the top-level `let` globals (Phase 45 rev 20, A45-07).
    global_syms: HashMap<DefId, String>,
    out: String,
    errors: Vec<Diagnostic>,
    local_ty: HashMap<LocalId, TyId>,
    c_temp: u32,
    current_closure: Option<u32>,
    capture_tys: Vec<TyId>,
    struct_names: HashMap<(DefId, Vec<TyId>, ty::const_generic::ConstSubsts), String>,
    optionals: BTreeSet<TyId>,
    results: BTreeSet<(TyId, TyId)>,
    slices: BTreeSet<TyId>,
    /// Owned dynamic arrays `[T]` (Phase 54 rev 17 54-B1): distinct typedefs
    /// from the view, same `{ ptr, len }` shape.
    owned_slices: BTreeSet<TyId>,
    /// Fixed-size array types `(element id, length)` needing a typedef.
    arrays: BTreeSet<(u32, i64)>,
    ranges: BTreeSet<TyId>,
    tuples: BTreeMap<String, Vec<TyId>>,
    /// Vector element ids and lane counts used by the program.
    vectors: BTreeSet<(u32, i64)>,
    /// Matrix `(element, rows, cols)` shapes used by the program.
    matrices: BTreeSet<(u32, i64, i64)>,
    /// SIMD `(element, lanes)` shapes used by the program.
    simds: BTreeSet<(u32, i64)>,
    /// Mask lane counts used by the program.
    masks: BTreeSet<i64>,
    /// Return type of the body currently being emitted (for class upcasts).
    current_ret: TyId,
    /// Parameter locals that are passed by reference (`write` value params).
    indirect: std::collections::HashSet<LocalId>,
    /// Parameter accesses per function, for rendering call arguments.
    fn_access: HashMap<DefId, Vec<hir::HirAccess>>,
    /// Type kinds that hit the `int32_t` fallback (reported as `E0701`).
    unsupported: std::cell::RefCell<BTreeSet<String>>,
    /// Fields reached without a layout index (reported as the backend invariant `E9003`,
    /// CR-codegen-c-09), instead of silently reading `.f0`.
    unindexed_fields: std::cell::RefCell<BTreeSet<String>>,
    /// Types whose layout was requested at emission while still non-concrete
    /// (the internal **E2203**, A22-02). Recorded instead of laying the type
    /// out silently as `(8, 8)`; drained into diagnostics after `run`.
    unresolved: std::cell::RefCell<BTreeSet<String>>,
    /// Resolved types needing a generated `tn_move_<T>` helper (Phase 37).
    move_helpers: BTreeSet<TyId>,
    /// Resolved element types needing a generated `tn_move_range_<T>` loop
    /// helper for element-aware `move_range`/`relocate_range` (Phase 37 inc 3).
    range_move_helpers: BTreeSet<TyId>,
    /// Resolved types whose runtime `TypeInfo` descriptor is requested (Phase 38).
    typeinfos: BTreeSet<TyId>,
    /// Resolved `@reflect` types whose `ReflectionData` descriptor is requested
    /// (Phase 38, on demand).
    reflections: BTreeSet<TyId>,
    /// A15-02: types of locals materialized as heap blocks (Heap + Owned, and an
    /// explicit `managed` Heap + Traced), each needing one generated descriptor.
    heap_local_types: BTreeSet<TyId>,
    /// Resolved types needing generated `tn_drop_<T>` drop glue (Phase 38).
    drop_helpers: BTreeSet<TyId>,
    /// Phase 50 I4 (**P50-07-R4**): concrete type -> the symbol of its generated
    /// destructor glue (the `core.ops.Drop` `drop` body monomorphized for
    /// that type), called from the type's drop site.
    destructor_glue: HashMap<TyId, String>,
    /// `(enum def, resolved substs)` pairs whose payload types were already
    /// walked during aggregate collection (G07 core cycle guard).
    enum_seen: HashSet<(DefId, Vec<TyId>, ty::const_generic::ConstSubsts)>,
    /// Current nesting depth of `collect_enum_payloads` (G07 core): bounds
    /// instantiation chains whose substitutions grow without bound (a
    /// companion to the layout truncation guard).
    enum_collect_depth: u32,
}

impl Generator<'_> {
    /// Records that `ty` has no C representation (silent `int32_t` fallback).
    /// The layout index of struct field `field`; a field without one is recorded for the
    /// final `E9003` and reads as 0 so emission can finish (CR-codegen-c-09).
    pub(crate) fn field_index(&self, field: DefId) -> u32 {
        match self.defs.get(field).index {
            Some(index) => index,
            None => self.unindexed_field(field),
        }
    }

    /// Records a field the layout does not know and returns the placeholder index 0.
    pub(crate) fn unindexed_field(&self, field: DefId) -> u32 {
        self.unindexed_fields
            .borrow_mut()
            .insert(self.defs.get(field).name.as_ref().to_string());
        0
    }

    fn note_unsupported(&self, ty: TyId) {
        self.unsupported
            .borrow_mut()
            .insert(self.cx.display(self.cx.resolve(ty)));
    }

    /// The size and alignment of `ty` **at emission** (A22-02, Phase 22
    /// §5.2/§7): as `ty::size_align`, but a still-non-concrete type is the
    /// internal **E2203**, recorded for the final diagnostic instead of being
    /// laid out silently as `(8, 8)`.
    pub(crate) fn layout_of(&self, ty: TyId) -> (u32, u32) {
        match ty::emission_size_align(self.tables, self.cx, ty) {
            Ok(layout) => layout,
            Err(_) => {
                self.unresolved
                    .borrow_mut()
                    .insert(self.cx.display(self.cx.resolve(ty)));
                (8, 8)
            }
        }
    }

    /// The backing symbol for a top-level `let`: a foreign global's external
    /// linker symbol (Phase 49 §2.7), otherwise the internal physical identity
    /// `GlobalId::host(def)`.
    fn global_symbol(&self, def: DefId) -> String {
        self.tables
            .extern_globals
            .get(&def)
            .map(|g| g.symbol.clone())
            .unwrap_or_else(|| self.global_name(def))
    }

    /// The deterministic C symbol for a top-level `let` global (Phase 45 rev 20).
    fn global_name(&self, def: DefId) -> String {
        self.global_syms
            .get(&def)
            .cloned()
            .unwrap_or_else(|| mir::GlobalId::host(def).symbol())
    }
}

fn c_binop(op: ast::BinOp) -> &'static str {
    match op {
        ast::BinOp::Add => "+",
        ast::BinOp::Sub => "-",
        ast::BinOp::Mul => "*",
        ast::BinOp::Div => "/",
        ast::BinOp::Rem => "%",
        ast::BinOp::Eq => "==",
        ast::BinOp::Ne => "!=",
        ast::BinOp::Lt => "<",
        ast::BinOp::Le => "<=",
        ast::BinOp::Gt => ">",
        ast::BinOp::Ge => ">=",
        ast::BinOp::And => "&&",
        ast::BinOp::Or => "||",
        // `??` is lowered to `if let` in HIR and never reaches C codegen as a
        // binary operator; the mapping keeps the match exhaustive.
        ast::BinOp::Coalesce => "??",
        ast::BinOp::BitAnd => "&",
        ast::BinOp::BitOr => "|",
        ast::BinOp::BitXor => "^",
        ast::BinOp::Shl => "<<",
        ast::BinOp::Shr => ">>",
    }
}

fn c_unop(op: ast::UnOp) -> &'static str {
    match op {
        ast::UnOp::Neg => "-",
        ast::UnOp::Not => "!",
        ast::UnOp::BitNot => "~",
    }
}

fn c_string_literal(value: &str) -> String {
    // CR-codegen-c-07: every byte outside printable ASCII is a three-digit octal escape
    // (so a following digit cannot extend it), which keeps an embedded NUL and the UTF-8
    // bytes of a non-ASCII character exactly as the companion length counts them, and
    // `?` is escaped so a `-trigraphs` build cannot rewrite a `??x` sequence.
    let mut out = String::from("\"");
    for byte in value.bytes() {
        match byte {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            b'\n' => out.push_str("\\n"),
            b'\t' => out.push_str("\\t"),
            b'\r' => out.push_str("\\r"),
            b'?' => out.push_str("\\?"),
            0x20..=0x7e => out.push(byte as char),
            other => {
                let _ = write!(out, "\\{other:03o}");
            }
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::c_string_literal;

    /// CR-codegen-c-07: every byte outside printable ASCII becomes a three-digit octal
    /// escape, `?` is escaped against trigraphs, and the usual escapes are unchanged.
    #[test]
    fn string_literals_escape_every_unprintable_byte() {
        assert_eq!(c_string_literal("plain"), r#""plain""#);
        assert_eq!(c_string_literal("a\"b\\c"), r#""a\"b\\c""#);
        assert_eq!(c_string_literal("l1\nl2\tq\r"), r#""l1\nl2\tq\r""#);
        // An embedded NUL no longer terminates the literal early.
        assert_eq!(c_string_literal("a\0b"), r#""a\000b""#);
        // Other C0 controls and DEL.
        assert_eq!(c_string_literal("\u{1}\u{7f}"), r#""\001\177""#);
        // Non-ASCII: the UTF-8 bytes of `é` (0xC3 0xA9), not the source character set.
        assert_eq!(c_string_literal("é"), r#""\303\251""#);
        // A digit after an escape cannot extend it (three digits always).
        assert_eq!(c_string_literal("\u{1}7"), r#""\0017""#);
        // Trigraph guard.
        assert_eq!(c_string_literal("??="), r#""\?\?=""#);
    }
}
