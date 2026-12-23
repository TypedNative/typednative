//! LLVM backend (Phase 8): lowers MIR to textual LLVM IR for LLVM 22.1.0.
//!
//! Per the project decision, this emits textual IR (opaque pointers, new pass
//! manager era) which is then compiled with the installed `clang` 22.1.0. It
//! shares MIR and the canonical ABI/model with the C backend.

use std::collections::HashMap;
use std::fmt::Write;

use diag::Diagnostic;
use mir::{
    BasicBlock, BlockId, LocalId, Mir, MirBody, Operand, Rvalue, StaticId, Stmt, Terminator,
    VariantRef,
};
use resolve::DefTable;
use ty::{FloatTy, GenericArgs, IntTy, TyId, TyKind, UintTy};

mod async_codegen;
mod body;
mod closure_slots;
mod coverage;
mod debug;
mod dynamic_loops;
mod globals;
mod incremental;
pub use incremental::EmissionCache;
mod items;
mod owner_slots;
mod reachability;
mod runtime;
pub use runtime::{emit_executable, emit_incremental};
mod small_calls;
mod types;

pub use coverage::{CoverageMap, CoverageOrigin, CoveragePoint};
pub use runtime::emit_with_coverage;
pub use runtime::rand_fragment_source;
pub use runtime::runtime_source_coverage;
pub use runtime::{
    archive_fragment_source, crypto_fragment_source, emit, http2_fragment_source,
    http_fragment_source, idna_fragment_source, net_dns_cares_fragment_source, net_fragment_source,
    regex_fragment_source, runtime_source, runtime_source_variant, runtime_source_with,
    tls_fragment_source, toml_fragment_source, tz_fragment_source, unicode_fragment_source,
    unicode_text_fragment_source, yaml_fragment_source, RUNTIME_C,
};
pub use runtime_c::{
    BROTLI_COMMON, BROTLI_DECODER, BROTLI_ENCODER, LZ4_RUNTIME, SODIUM_RUNTIME, ZSTD_RUNTIME,
};

/// Narrow inputs for the LLVM backend: only the checked-data fragments codegen
/// may read. `CheckResult` itself no longer crosses the backend boundary.
/// (Identical to the C backend's `BackendInputs`; each backend declares its own
/// to avoid a new shared crate.)
pub struct BackendInputs<'a> {
    pub owner_slots: &'a [OwnerSlot],
    pub dynamic_loops: &'a [DynamicLoop<'a>],
    pub proven_bounds: &'a std::collections::HashSet<(mir::BodyKey, mir::BlockId, usize)>,
    pub tables: &'a ty::TypeTables,
    pub defs: &'a resolve::DefTable,
    pub loop_gating: &'a std::collections::HashMap<(resolve::DefId, mir::BlockId), bool>,
    pub cx: &'a ty::TyCtx,
    pub struct_instances: &'a [ty::StructInstance],
    pub triple: Option<&'a str>,
    /// Phase 53: a shared library has no `main` and exports the public symbols.
    pub shared: bool,
    /// Phase 18 §13: the `TN_NO_GC` runtime variant; `main` does not call
    /// `tn_gc_init` and the global roots are not registered.
    pub no_gc: bool,
    /// The program's scope table (Phase 44 §26): name and package-relative path, `project`
    /// first. Emitted once as `tn_scope_table_ptr`/`tn_scope_table_len`.
    pub scopes: &'a [(String, String)],
    pub target_cpu: Option<&'a str>,
    pub target_features: &'a [(String, bool)],
    pub all_types: &'a [ty::TyId],
    /// The session's source map: spans in `defs`/MIR resolve through it
    /// (phase-08 §5.8 debug info). Same session that produced the spans.
    pub source_map: &'a span::SourceMap,
    /// Name each user function's symbol after its source name (`tn::main`) so a debugger
    /// shows it in a call stack; set for an unoptimized executable build (rev 73).
    pub readable_symbols: bool,
    /// The program is built with optimization (`isOptimized` in the compile unit).
    pub optimized: bool,
}

pub struct LlvmResult {
    pub ir: String,
    pub errors: Vec<Diagnostic>,
    pub coverage: Option<CoverageMap>,
}

#[derive(Clone)]
pub struct OwnerSlotField {
    pub source: Option<LocalId>,
    pub ty: TyId,
    pub offset: u32,
    pub align: u32,
}
#[derive(Clone)]
pub struct OwnerSlot {
    pub generation: u64,
    pub caller: mir::BodyKey,
    pub destination: LocalId,
    pub callee: mir::BodyKey,
    pub name: String,
    pub returned: LocalId,
    pub align: u32,
    pub fields: Vec<OwnerSlotField>,
}

/// A codegen diagnostic, anchored at `span` when there is one (CR-codegen-llvm-07).
///
/// A backend failure inside a declaration carries the declaration's span, so the
/// frozen renderer prints `file:line:col` and the caret line; a module-level
/// failure (target data layout, a global initializer) has no single declaration
/// and is marked `unlocated` rather than borrowing an unrelated span.
pub(crate) fn codegen_diagnostic(
    span: Option<span::Span>,
    code: &str,
    message: impl Into<String>,
) -> Diagnostic {
    let diagnostic = Diagnostic::error(code, message);
    match span {
        Some(span) => diagnostic.with_primary(span, "while generating code for this declaration"),
        None => diagnostic.unlocated(),
    }
}

/// Formats a float as an LLVM **hex** literal (`0x<16 hex digits>`), which is
/// exact for both `float` and `double`. Decimal literals are rejected by LLVM
/// when the value is not exactly representable in the target type.
pub fn llvm_float(value: f64, single: bool) -> String {
    let bits = if single {
        ((value as f32) as f64).to_bits()
    } else {
        value.to_bits()
    };
    format!("0x{bits:016X}")
}

#[derive(Clone)]
pub struct DynamicBuffer {
    pub local: LocalId,
    pub bytes: u64,
    pub write: bool,
}
#[derive(Clone)]
pub struct DynamicLoop<'a> {
    /// Keeps the originating immutable MIR alive; emission verifies pointer identity.
    pub source: &'a Mir,
    pub generation: u64,
    pub body: mir::BodyKey,
    pub preheader: BlockId,
    pub header: BlockId,
    pub blocks: Vec<BlockId>,
    pub bound: LocalId,
    pub induction: LocalId,
    pub buffers: Vec<DynamicBuffer>,
    pub accesses: Vec<(BlockId, usize)>,
    pub scalar_calls: Vec<(mir::BodyKey, BlockId, usize)>,
}

impl DynamicLoop<'_> {
    pub(crate) fn is_for(&self, mir: &Mir) -> bool {
        std::ptr::eq(self.source, mir) && self.generation == mir.generation
    }
}

struct ScalarRoute {
    owner: resolve::DefId,
    original: String,
    target: String,
}

struct Generator<'a> {
    ir_dependencies: Option<incremental::Dependencies>,
    async_mode: Option<async_codegen::AsyncMode>,
    async_layout: Option<async_codegen::AsyncLayout>,
    coverage: Option<coverage::Coverage>,
    owner_slots: &'a [OwnerSlot],
    dynamic_loops: &'a [DynamicLoop<'a>],
    active_dynamic: Option<usize>,
    scalar_clone: Option<String>,
    scalar_names: HashMap<mir::BodyKey, String>,
    scalar_call_target: Option<String>,
    scalar_routes: HashMap<mir::BodyKey, HashMap<(BlockId, usize), ScalarRoute>>,
    dynamic_snapshots: HashMap<usize, HashMap<LocalId, String>>,
    elide_store_bounds: bool,
    proven_bounds: &'a std::collections::HashSet<(mir::BodyKey, mir::BlockId, usize)>,
    bounds_body: Option<mir::BodyKey>,
    elide_index_bounds: bool,
    slot_clone: Option<usize>,
    slot_calls: HashMap<LocalId, usize>,
    slot_aliases: HashMap<LocalId, String>,
    cx: &'a ty::TyCtx,
    tables: &'a ty::TypeTables,
    struct_instances: &'a [ty::StructInstance],
    all_types: &'a [TyId],
    defs: &'a DefTable,
    /// Stable symbols of the top-level `let` globals (Phase 45 rev 20, A45-07).
    global_syms: HashMap<resolve::DefId, String>,
    errors: Vec<Diagnostic>,
    header: String,
    globals: Vec<String>,
    body: String,
    target_attrs: String,
    temp: u32,
    string_counter: u32,
    local_ty: HashMap<LocalId, TyId>,
    /// Alignment guaranteed by each current body's entry-block alloca.
    local_align: HashMap<LocalId, u32>,
    struct_defined: HashMap<resolve::DefId, bool>,
    current_closure: Option<u32>,
    current_env: Option<String>,
    capture_tys: Vec<TyId>,
    struct_names: HashMap<(resolve::DefId, Vec<TyId>, ty::const_generic::ConstSubsts), String>,
    /// Parameter locals passed by reference (`write` value params).
    indirect: std::collections::HashSet<LocalId>,
    /// Parameter accesses per function, for rendering call arguments.
    fn_access: HashMap<resolve::DefId, Vec<hir::HirAccess>>,
    /// True inside a `@fast_math` function (emits `fast` FP flags).
    current_fast: bool,
    /// Declared return type of the body currently being emitted. A value-less
    /// `return` in a body that carries a value is a dead path (a *reachable* one
    /// is the frozen Phase 05 **E0502** missing-return error), so it must not
    /// emit `ret void`.
    current_ret: TyId,
    /// Extra intrinsic declarations discovered during codegen.
    intrinsic_decls: std::collections::BTreeSet<String>,
    /// Type kinds that hit the `i32` fallback (reported as `E9003`).
    unsupported: std::cell::RefCell<std::collections::BTreeSet<String>>,
    /// Types whose layout was requested at emission while still non-concrete
    /// (the internal **E2203**, A22-02). Recorded instead of laying the type
    /// out silently as `(8, 8)`; drained into diagnostics after `run`.
    unresolved: std::cell::RefCell<std::collections::BTreeSet<String>>,
    /// Per-`(function, latch block)` vectorization gate from `mir_loops`.
    loop_gating: &'a HashMap<(resolve::DefId, BlockId), bool>,
    /// Emitted `!llvm.loop` metadata nodes.
    loop_meta: Vec<String>,
    next_loop_meta: u32,
    /// Shared itable global name per `(type, interface)` (Phase 27 dedup).
    itable_names: HashMap<(resolve::DefId, resolve::DefId), String>,
    /// Per-instantiation itables (Phase 50 I4 / P50-I4-R2): an implementer
    /// whose block is at its own declaration parameters gets one table per
    /// concrete instantiation, keyed by the interface and the receiver
    /// substitution.
    itable_names_inst: HashMap<(resolve::DefId, resolve::DefId, String), String>,
    /// Element types of slice/column buffers needing a precise GC descriptor.
    slice_elems: std::collections::BTreeSet<TyId>,
    /// Resolved types needing a generated `tn_move_<T>` helper (Phase 37).
    move_helpers: std::collections::BTreeSet<TyId>,
    /// Resolved element types needing a generated `tn_move_range_<T>` loop
    /// helper for element-aware `move_range`/`relocate_range` (Phase 37 inc 3).
    range_move_helpers: std::collections::BTreeSet<TyId>,
    /// Resolved types whose runtime `TypeInfo` descriptor is requested (Phase 38).
    typeinfos: std::collections::BTreeSet<TyId>,
    /// Resolved `@reflect` types whose `ReflectionData` descriptor is requested
    /// (Phase 38, on demand).
    reflections: std::collections::BTreeSet<TyId>,
    /// A15-02: types of locals materialized as heap blocks (Heap + Owned, and an
    /// explicit `managed` Heap + Traced), each needing one generated descriptor.
    heap_local_types: std::collections::BTreeSet<TyId>,
    /// Phase 20 §13 item 2: the locals whose value lives in a block the
    /// prologue allocated (Heap + Owned). The slot lives until function exit.
    heap_block_locals: std::collections::HashSet<LocalId>,
    sync_closures: std::collections::HashSet<u32>,
    closure_slots: HashMap<LocalId, closure_slots::Slot>,
    /// The per-body "already released" flag slot of each heap block local, so
    /// every path frees its block exactly once (the function's return releases
    /// any block a moved-out local left for it).
    heap_block_free_flags: HashMap<LocalId, String>,
    /// Resolved types needing generated `tn_drop_<T>` drop glue (Phase 38).
    drop_helpers: std::collections::BTreeSet<TyId>,
    /// Phase 50 I4 (**P50-07-R4**): concrete type -> the codegen symbol of its
    /// generated destructor glue (the `core.ops.Drop` `drop` body
    /// monomorphized for that type), called from the type's drop site.
    destructor_glue: HashMap<TyId, String>,
    /// Facts about each emitted MIR body for the phase-08 §5.11 attribute
    /// fixpoint (recorded by `emit_body`, consumed by `apply_function_attrs`).
    body_facts: Vec<BodyFacts>,
    /// Session source map for span→line/column resolution (§5.8).
    source_map: &'a span::SourceMap,
    /// The configured target triple (the descriptor records the target).
    triple: Option<String>,
    readable_pdb: bool,
    shared: bool,
    /// Phase 18 §13: the runtime variant has no collector, so `main` neither
    /// initializes it nor registers storage roots.
    no_gc: bool,
    /// The scope table of Phase 44 §26.
    scopes: Vec<(String, String)>,
    /// Set while `wire_decode` decodes a `move`d interface parameter.
    decode_move: std::cell::Cell<bool>,
    /// Minimal debug info (phase-08 §5.8): emitted `!N = ...` node lines.
    dbg_nodes: Vec<String>,
    /// `DIFile` node id per source file.
    dbg_files: HashMap<span::SourceId, u64>,
    /// `DIBasicType` node id per scalar type (rev 72).
    dbg_types: HashMap<TyId, u64>,
    /// The single `DICompileUnit`, created with the first subprogram.
    dbg_cu: Option<u64>,
    /// The shared `!DISubroutineType` node (no type debug info).
    dbg_subroutine: Option<u64>,
    /// Deduplicated `DILocation` ids keyed by `(sp, line, column)`.
    dbg_locs: HashMap<(u64, u32, u32), u64>,
    /// Next debug node id (kept far above the `!llvm.loop` ids).
    dbg_next: u64,
    /// Per-body debug anchors for the `!dbg` attachment pass.
    dbg_regions: Vec<DbgRegion>,
    /// The declaration span of the body being emitted, when one is known
    /// (CR-codegen-llvm-07): every backend diagnostic anchors here instead of
    /// rendering without a location.
    pub(crate) current_span: Option<span::Span>,
}

/// Emitted-body facts backing the phase-08 §5.11 function attributes.
#[derive(Clone)]
pub(crate) struct BodyFacts {
    /// Offset of this body's `define ` line within `Generator::body`.
    define_at: usize,
    /// Unique codegen name of the body (direct-call fixpoint key).
    name: String,
    /// The MIR CFG contains no cycle (no intra-procedural infinite loop).
    acyclic: bool,
    /// Direct callee names parsed from the emitted body text.
    direct_calls: Vec<String>,
    /// The body contains an indirect call (closure/virtual/interface/ptr).
    indirect: bool,
    /// `Some("none")`/`Some("read")` when the emitted accesses prove it.
    memory: Option<&'static str>,
}

/// One body's debug-info anchors for the phase-08 §5.8 `!dbg` pass. The
/// region is re-located by function name (attribute insertion shifts
/// offsets), so no byte offset is retained here.
pub(crate) struct DbgRegion {
    /// Unique codegen name of the body.
    name: String,
    /// The body's `DISubprogram` node id (no debug info when `None`).
    sp: Option<u64>,
    /// `DILocation` node id per MIR block.
    block_locs: Vec<u64>,
    /// `DILocation` node id of each `Stmt::Loc` marker (`stmt_locs[block][stmt]`),
    /// so a source line owns the instructions that follow its marker (rev 72).
    stmt_locs: Vec<Vec<Option<u64>>>,
    /// The named locals that get a `DILocalVariable` and a `llvm.dbg.declare` (rev 72):
    /// `(local, variable node, declaration location node, address-backed slot)`.
    vars: Vec<(LocalId, u64, u64, bool)>,
}

impl Generator<'_> {
    /// Records a codegen diagnostic anchored at the declaration being emitted
    /// (CR-codegen-llvm-07).
    ///
    /// Every backend failure used to be `Diagnostic::error(code, message)` with
    /// no label, so after the CLI started rendering through `diag` a backend
    /// failure appeared with no location at all even though the emitted body's
    /// declaration span is right there in `defs`. `current_span` is the span of
    /// the body (or type/global declaration) being generated; a module-level
    /// failure has none and is marked `unlocated` instead of inventing one.
    pub(crate) fn error(&mut self, code: &str, message: impl Into<String>) {
        let diagnostic = codegen_diagnostic(self.current_span, code, message.into());
        self.errors.push(diagnostic);
    }

    /// Records a diagnostic for `span`, or an unlocated one when the declaration
    /// has no span (a synthetic body).
    pub(crate) fn error_at(
        &mut self,
        span: Option<span::Span>,
        code: &str,
        message: impl Into<String>,
    ) {
        let diagnostic = codegen_diagnostic(span, code, message.into());
        self.errors.push(diagnostic);
    }

    /// Records that `ty` has no LLVM representation (silent `i32` fallback).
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
    fn global_symbol(&self, def: resolve::DefId) -> String {
        self.tables
            .extern_globals
            .get(&def)
            .map(|g| g.symbol.clone())
            .unwrap_or_else(|| self.global_name(def))
    }

    /// The deterministic LLVM symbol for a top-level `let` global (Phase 45 rev 20).
    fn global_name(&self, def: resolve::DefId) -> String {
        self.global_syms
            .get(&def)
            .cloned()
            .unwrap_or_else(|| mir::GlobalId::host(def).symbol())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CR-codegen-llvm-07: a codegen failure inside a declaration carries its
    /// span (so the frozen renderer prints `file:line:col`), and a module-level
    /// failure is `unlocated` instead of borrowing an unrelated one.
    #[test]
    fn a_codegen_diagnostic_anchors_at_the_declaration() {
        let span = span::Span::new(span::SourceId(0), span::BytePos(10), span::BytePos(14));
        let located = codegen_diagnostic(Some(span), "E9003", "cannot emit");
        assert_eq!(located.code, "E9003");
        assert!(!located.unlocated);
        assert_eq!(located.labels.len(), 1);
        assert_eq!(located.labels[0].span, span);
        assert!(located.labels[0].primary);

        let module_level = codegen_diagnostic(None, "E9003", "no data layout");
        assert!(module_level.unlocated);
        assert!(module_level.labels.is_empty());
    }
}
