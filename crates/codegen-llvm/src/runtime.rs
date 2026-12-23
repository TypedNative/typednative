//! LLVM backend entry point: `emit`, `run`, and the linked runtime source (moved from `lib.rs`).

use super::*;

// clang-22-canonical data layouts, queried from `clang -target T -S -emit-llvm`
// (A33-04). A triple the backend has no layout for is a reported E9003, never
// an x86 layout under another architecture's triple.
const DATALAYOUT_X86_64_WINDOWS: &str =
    "e-m:w-p270:32:32-p271:32:32-p272:64:64-i64:64-i128:128-f80:128-n8:16:32:64-S128";
const DATALAYOUT_X86_64_DARWIN: &str =
    "e-m:o-p270:32:32-p271:32:32-p272:64:64-i64:64-i128:128-f80:128-n8:16:32:64-S128";
const DATALAYOUT_X86_64_ELF: &str =
    "e-m:e-p270:32:32-p271:32:32-p272:64:64-i64:64-i128:128-f80:128-n8:16:32:64-S128";
const DATALAYOUT_AARCH64_WINDOWS: &str =
    "e-m:w-p270:32:32-p271:32:32-p272:64:64-p:64:64-i32:32-i64:64-i128:128-n32:64-S128-Fn32";
const DATALAYOUT_AARCH64_DARWIN: &str =
    "e-m:o-p270:32:32-p271:32:32-p272:64:64-i64:64-i128:128-n32:64-S128-Fn32";
const DATALAYOUT_AARCH64_ELF: &str =
    "e-m:e-p270:32:32-p271:32:32-p272:64:64-i8:8:32-i16:16:32-i64:64-i128:128-n32:64-S128-Fn32";

/// The module metadata for one target triple.
struct ModuleTarget {
    triple: String,
    datalayout: &'static str,
    is_windows: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TripleOs {
    Windows,
    Darwin,
    Elf,
}

fn triple_os(triple: &str) -> TripleOs {
    let lower = triple.to_ascii_lowercase();
    if lower.contains("windows") || lower.contains("msvc") || lower.contains("mingw") {
        TripleOs::Windows
    } else if lower.contains("darwin") || lower.contains("apple") || lower.contains("macos") {
        TripleOs::Darwin
    } else {
        TripleOs::Elf
    }
}

/// The data layout for the architectures this backend knows (x86-64 and
/// AArch64), keyed by architecture and object format.
fn datalayout_for(triple: &str) -> Option<&'static str> {
    let arch = triple.split('-').next()?.to_ascii_lowercase();
    match (arch.as_str(), triple_os(triple)) {
        ("x86_64" | "amd64" | "x64", TripleOs::Windows) => Some(DATALAYOUT_X86_64_WINDOWS),
        ("x86_64" | "amd64" | "x64", TripleOs::Darwin) => Some(DATALAYOUT_X86_64_DARWIN),
        ("x86_64" | "amd64" | "x64", TripleOs::Elf) => Some(DATALAYOUT_X86_64_ELF),
        ("aarch64" | "arm64", TripleOs::Windows) => Some(DATALAYOUT_AARCH64_WINDOWS),
        ("aarch64" | "arm64", TripleOs::Darwin) => Some(DATALAYOUT_AARCH64_DARWIN),
        ("aarch64" | "arm64", TripleOs::Elf) => Some(DATALAYOUT_AARCH64_ELF),
        _ => None,
    }
}

fn module_target(triple: &str) -> Option<ModuleTarget> {
    let datalayout = datalayout_for(triple)?;
    Some(ModuleTarget {
        triple: triple.to_string(),
        datalayout,
        is_windows: triple_os(triple) == TripleOs::Windows,
    })
}

/// The compile-time host triple, when this build's host is one the backend
/// knows. `None` makes the module omit the metadata so clang supplies its own.
pub(crate) fn host_triple_name() -> Option<&'static str> {
    host_triple()
}

fn host_triple() -> Option<&'static str> {
    if cfg!(all(target_arch = "x86_64", target_os = "windows")) {
        Some("x86_64-pc-windows-msvc")
    } else if cfg!(all(target_arch = "x86_64", target_os = "linux")) {
        Some(if cfg!(target_env = "musl") {
            "x86_64-unknown-linux-musl"
        } else {
            "x86_64-unknown-linux-gnu"
        })
    } else if cfg!(all(target_arch = "x86_64", target_os = "macos")) {
        Some("x86_64-apple-darwin")
    } else if cfg!(all(target_arch = "aarch64", target_os = "windows")) {
        Some("aarch64-pc-windows-msvc")
    } else if cfg!(all(target_arch = "aarch64", target_os = "linux")) {
        Some("aarch64-unknown-linux-gnu")
    } else if cfg!(all(target_arch = "aarch64", target_os = "macos")) {
        Some("aarch64-apple-darwin")
    } else {
        None
    }
}

fn host_module_target() -> Option<ModuleTarget> {
    host_triple().and_then(module_target)
}

/// C source for the small runtime the generated IR links against.
pub const RUNTIME_C: &str = "\
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct { const char* ptr; int64_t len; } tn_string;

";

/// Full runtime source: print helpers + GC core + the LLVM-specific accessors
/// (string concatenation returns via an out-parameter to match the IR ABI).
/// The runtime fragment of `std.net` (Phase 51 section 2.24), linked as its own object.
pub fn net_fragment_source() -> &'static str {
    runtime_c::NET_ASYNC_RUNTIME
}

/// Host ICU domain conversion, linked only when a program reaches the IDNA entry.
pub fn idna_fragment_source() -> &'static str {
    runtime_c::IDNA_RUNTIME
}

/// Explicit cancellable DNS replaces the ordinary net fragment.
pub fn net_dns_cares_fragment_source() -> &'static str {
    runtime_c::NET_DNS_CARES_RUNTIME
}

/// Phase 58 section 2.6: the zone tables and evaluator, linked only when a program reaches a zone entry.
pub fn tz_fragment_source() -> &'static str {
    runtime_c::TZ_RUNTIME
}

pub fn http2_fragment_source() -> &'static str {
    runtime_c::HTTP2_RUNTIME
}

pub fn http_fragment_source() -> &'static str {
    runtime_c::HTTP_RUNTIME
}

pub fn regex_fragment_source() -> &'static str {
    runtime_c::REGEX_RUNTIME
}

pub fn rand_fragment_source() -> &'static str {
    runtime_c::RAND_RUNTIME
}

pub fn yaml_fragment_source() -> &'static str {
    runtime_c::yaml_runtime()
}

pub fn toml_fragment_source() -> &'static str {
    runtime_c::TOML_RUNTIME
}

/// Phase 59 section 2.4: the Unicode property tables, linked only when a program reaches a property entry.
pub fn unicode_fragment_source() -> &'static str {
    runtime_c::UNICODE_RUNTIME
}

pub fn archive_fragment_source() -> &'static str {
    runtime_c::ARCHIVE_RUNTIME
}

pub fn crypto_fragment_source() -> &'static str {
    runtime_c::CRYPTO_RUNTIME
}

/// TLS has an independent lazy native dependency and never rides on TCP activation.
pub fn tls_fragment_source() -> &'static str {
    runtime_c::TLS_RUNTIME
}

pub fn runtime_source() -> String {
    runtime_source_with(false)
}

/// The runtime text for a build: the collecting variant, or (Phase 18 §13) the
/// collector-free `TN_NO_GC` variant. The macro is part of the text, so the
/// runtime cache key and the program cache key change with the variant.
pub fn runtime_source_with(no_gc: bool) -> String {
    runtime_source_variant(no_gc, false)
}

/// The runtime text with the allocation counters (Phase 18 section 14) when `counters`. The
/// compiler asks for them only when the program names `tn_alloc_count`/`tn_free_count`; every
/// other build keeps the text, and so the allocation entry points, it always had.
pub fn runtime_source_variant(no_gc: bool, counters: bool) -> String {
    let mut source = String::new();
    if counters {
        source.push_str("#define TN_ALLOC_COUNTERS 1\n");
    }
    if no_gc {
        source.push_str("#define TN_NO_GC 1\n");
    }
    source.push_str(RUNTIME_C);
    source.push_str(runtime_c::GC_RUNTIME);
    // CR-runtime-c-13: the shared wrappers live in `runtime_c::STD_WRAPPERS`; the IR links
    // them as ordinary (non-static) symbols.
    source.push_str("\n#define TN_LINK\n");
    source.push_str(runtime_c::STD_WRAPPERS);
    source.push_str("#undef TN_LINK\n");
    source.push_str(
        "\n\
         void tn_string_clone(tn_string* out, const char* p, int64_t n) {\n\
            char* d = (char*)tn_alloc(n, 1);\n\
            memcpy(d, p, (size_t)n);\n\
            out->ptr = d;\n\
            out->len = n;\n\
        }\n\
        void tn_concat_str(tn_string* out, const char* a, int64_t al, const char* b, int64_t bl) {\n\
             int64_t n = al + bl;\n\
             char* p = (char*)tn_alloc_checked_desc((size_t)(n > 0 ? n : 1), 8, &tn_desc_bytes);\n\
             if (al > 0) memcpy(p, a, (size_t)al);\n\
             if (bl > 0) memcpy(p + al, b, (size_t)bl);\n\
             out->ptr = p; out->len = n;\n\
         }\n\
         uint8_t tn_string_eq(const char* ap, int64_t al, const char* bp, int64_t bl) {\n\
             return al == bl && (al == 0 || memcmp(ap, bp, (size_t)al) == 0);\n\
         }\n\
",
    );
    source
}

pub fn runtime_source_coverage(no_gc: bool, counters: bool) -> String {
    format!(
        "#define TN_ENABLE_COVERAGE 1\n{}",
        runtime_source_variant(no_gc, counters)
    )
}

/// Emits textual LLVM IR for a whole MIR program.
pub fn emit(mir: &Mir, inputs: &BackendInputs) -> LlvmResult {
    emit_mode(mir, inputs, false, None, false, None)
}

/// Final executable only. Keep full IR for inspection, library and coverage builds.
pub fn emit_executable(mir: &Mir, inputs: &BackendInputs) -> LlvmResult {
    emit_mode(mir, inputs, false, None, true, None)
}

pub fn emit_with_coverage(
    mir: &Mir,
    inputs: &BackendInputs,
    origin: Option<&CoverageOrigin>,
) -> LlvmResult {
    emit_mode(mir, inputs, true, origin, false, None)
}

pub fn emit_incremental(
    mir: &Mir,
    inputs: &BackendInputs,
    cache: &mut EmissionCache,
) -> LlvmResult {
    if inputs.optimized
        || inputs.shared
        || !inputs.dynamic_loops.is_empty()
        || !inputs.owner_slots.is_empty()
        || !inputs.proven_bounds.is_empty()
    {
        *cache = Default::default();
        return emit_executable(mir, inputs);
    }
    let start = std::time::Instant::now();
    let mut next = std::mem::take(cache);
    let result = emit_mode(mir, inputs, false, None, true, Some(&mut next));
    if std::env::var_os("TN_INCR_LOG").is_some() {
        eprintln!("llvm emission {} ms", start.elapsed().as_millis());
    }
    if result.errors.is_empty() {
        if next.hits > 0 && std::env::var_os("TN_VERIFY_LLVM_CACHE").is_some() {
            let full = emit_executable(mir, inputs);
            assert!(
                full.errors.is_empty() && full.ir == result.ir,
                "incremental LLVM differs from full emission"
            );
        }
        *cache = next;
    }
    result
}

fn emit_mode(
    mir: &Mir,
    inputs: &BackendInputs,
    coverage_enabled: bool,
    origin: Option<&CoverageOrigin>,
    executable: bool,
    cache: Option<&mut EmissionCache>,
) -> LlvmResult {
    if inputs
        .owner_slots
        .iter()
        .any(|slot| slot.generation != mir.generation)
    {
        return LlvmResult {
            coverage: None,
            ir: String::new(),
            errors: vec![Diagnostic::error("E9003", "stale owner destination facts").unlocated()],
        };
    }
    let mut target_attrs = String::new();
    if let Some(cpu) = inputs
        .target_cpu
        .filter(|cpu| !cpu.is_empty() && *cpu != "native")
    {
        target_attrs.push_str(&format!(" \"target-cpu\"=\"{}\"", llvm_attr_value(cpu)));
    }
    if !inputs.target_features.is_empty() {
        let features = inputs
            .target_features
            .iter()
            .map(|(name, enabled)| format!("{}{name}", if *enabled { '+' } else { '-' }))
            .collect::<Vec<_>>()
            .join(",");
        target_attrs.push_str(&format!(
            " \"target-features\"=\"{}\"",
            llvm_attr_value(&features)
        ));
    }
    if inputs.dynamic_loops.iter().any(|p| !p.is_for(mir)) {
        return LlvmResult {
            coverage: None,
            ir: String::new(),
            errors: vec![Diagnostic::error("E9003", "stale guarded-loop facts").unlocated()],
        };
    }
    let mut gen = Generator {
        ir_dependencies: None,
        async_mode: None,
        async_layout: None,
        coverage: coverage_enabled.then(|| coverage::Coverage::new(origin)),
        owner_slots: inputs.owner_slots,
        dynamic_loops: inputs.dynamic_loops,
        active_dynamic: None,
        scalar_clone: None,
        scalar_names: HashMap::new(),
        scalar_call_target: None,
        scalar_routes: HashMap::new(),
        dynamic_snapshots: HashMap::new(),
        elide_store_bounds: false,
        proven_bounds: inputs.proven_bounds,
        bounds_body: None,
        elide_index_bounds: false,
        slot_clone: None,
        slot_calls: HashMap::new(),
        slot_aliases: HashMap::new(),
        cx: inputs.cx,
        tables: inputs.tables,
        struct_instances: inputs.struct_instances,
        all_types: inputs.all_types,
        defs: inputs.defs,
        global_syms: mir::global_symbol_table(inputs.defs),
        errors: Vec::new(),
        header: String::new(),
        globals: Vec::new(),
        body: String::new(),
        target_attrs,
        temp: 0,
        string_counter: 0,
        local_ty: HashMap::new(),
        local_align: HashMap::new(),
        struct_defined: HashMap::new(),
        current_closure: None,
        current_env: None,
        capture_tys: Vec::new(),
        struct_names: HashMap::new(),
        indirect: std::collections::HashSet::new(),
        fn_access: HashMap::new(),
        current_fast: false,
        current_ret: TyId(0),
        intrinsic_decls: std::collections::BTreeSet::new(),
        unsupported: std::cell::RefCell::new(std::collections::BTreeSet::new()),
        unresolved: std::cell::RefCell::new(std::collections::BTreeSet::new()),
        loop_gating: inputs.loop_gating,
        loop_meta: Vec::new(),
        next_loop_meta: 0,
        itable_names: HashMap::new(),
        itable_names_inst: HashMap::new(),
        slice_elems: std::collections::BTreeSet::new(),
        move_helpers: std::collections::BTreeSet::new(),
        range_move_helpers: std::collections::BTreeSet::new(),
        typeinfos: std::collections::BTreeSet::new(),
        reflections: std::collections::BTreeSet::new(),
        heap_local_types: std::collections::BTreeSet::new(),
        heap_block_locals: std::collections::HashSet::new(),
        sync_closures: mir
            .bodies
            .iter()
            .filter(|b| b.async_task.is_none())
            .filter_map(|b| b.closure)
            .collect(),
        closure_slots: HashMap::new(),
        heap_block_free_flags: HashMap::new(),
        drop_helpers: std::collections::BTreeSet::new(),
        destructor_glue: HashMap::new(),
        body_facts: Vec::new(),
        source_map: inputs.source_map,
        triple: inputs.triple.map(str::to_string),
        readable_pdb: inputs.readable_symbols
            && inputs
                .triple
                .map(|t| triple_os(t) == TripleOs::Windows)
                .unwrap_or(cfg!(windows)),
        shared: inputs.shared,
        no_gc: inputs.no_gc,
        scopes: inputs.scopes.to_vec(),
        decode_move: std::cell::Cell::new(false),
        dbg_nodes: Vec::new(),
        dbg_files: HashMap::new(),
        dbg_types: HashMap::new(),
        dbg_cu: None,
        dbg_subroutine: None,
        dbg_locs: HashMap::new(),
        dbg_next: 1_000_000,
        dbg_regions: Vec::new(),
        current_span: None,
    };
    for body in &mir.bodies {
        let accesses: Vec<hir::HirAccess> = body
            .locals
            .iter()
            .take(body.arg_count)
            .map(|l| l.access)
            .collect();
        gen.fn_access.insert(body.owner, accesses);
    }
    gen.run(mir, inputs.optimized, cache);
    // Report any type that hit the silent `i32` fallback (`E9003`) rather than
    // emitting a wrong-typed module.
    let unsupported: Vec<String> = gen.unsupported.borrow().iter().cloned().collect();
    for ty in unsupported {
        if ty == ty::UNKNOWN_TYPE_TEXT {
            gen.errors.push(ty::unknown_unrepresentable());
            continue;
        }
        gen.error("E9003", format!("cannot generate LLVM for type `{ty}`"));
    }
    // A layout requested at emission for a still-non-concrete type is the
    // internal **E2203** (A22-02, Phase 22 §5.2/§7), not a silent `(8, 8)`.
    let unresolved: Vec<String> = gen.unresolved.borrow().iter().cloned().collect();
    for ty in unresolved {
        gen.error(
            "E2203",
            format!("unresolved generic parameter in codegen: `{ty}`"),
        );
    }
    let triple_text = inputs.triple;
    // A33-04 / Phase 33 §2: the module carries the configured target's real
    // triple and data layout. The layout used to be x86 for every triple and
    // the default used to be Windows on every host.
    let mut module_target = match triple_text {
        Some(t) => module_target(t),
        None => host_module_target(),
    };
    if triple_text.is_some() && module_target.is_none() {
        // The triple is an invocation property, not a declaration: unlocated.
        gen.error(
            "E9003",
            format!(
                "LLVM backend has no data layout for target triple `{}` (Phase 33 §2 / A33-04)",
                triple_text.unwrap_or_default()
            ),
        );
        module_target = host_module_target();
    }
    let is_windows = module_target
        .as_ref()
        .map(|t| t.is_windows)
        .unwrap_or(cfg!(target_os = "windows"));
    let mut ir = String::new();
    ir.push_str("; ModuleID = 'typednative'\n");
    ir.push_str("source_filename = \"typednative\"\n");
    if let Some(target) = &module_target {
        ir.push_str(&format!("target datalayout = \"{}\"\n", target.datalayout));
        ir.push_str(&format!("target triple = \"{}\"\n\n", target.triple));
    } else {
        // An unknown host still emits a valid module; clang supplies its own
        // target metadata.
        ir.push('\n');
    }
    // Module flags: `wchar_size` (2 on Windows, 4 elsewhere); when debug
    // info was emitted, the mandatory `Debug Info Version` plus the
    // `CodeView` flag clang itself sets for Windows triples (phase-08 §5.8).
    let wchar = if is_windows { 2 } else { 4 };
    let mut flag_ids = String::from("!0");
    let mut flag_nodes = format!("!0 = !{{i32 1, !\"wchar_size\", i32 {wchar}}}\n");
    if gen.dbg_cu.is_some() {
        flag_ids.push_str(", !1");
        flag_nodes.push_str("!1 = !{i32 2, !\"Debug Info Version\", i32 3}\n");
        flag_ids.push_str(", !2");
        if is_windows {
            flag_nodes.push_str("!2 = !{i32 2, !\"CodeView\", i32 1}\n");
        } else {
            // ELF and Mach-O targets carry DWARF; without the version flag the code
            // generator crashes on the debug metadata (Phase 08 rev 14).
            flag_nodes.push_str("!2 = !{i32 2, !\"Dwarf Version\", i32 4}\n");
        }
        if let Some(cu) = gen.dbg_cu {
            ir.push_str(&format!("!llvm.dbg.cu = !{{!{cu}}}\n"));
        }
    }
    ir.push_str(&format!(
        "!llvm.module.flags = !{{{flag_ids}}}\n{flag_nodes}\n"
    ));
    ir.push_str("%tn_string = type { ptr, i64 }\n");
    ir.push_str("%tn_closure = type { ptr, ptr }\n");
    // Phase 38 P38.2.15: `union { int64_t i; tn_string s; }` is 16 bytes, aligned 8, as `[2 x i64]`.
    ir.push_str("%tn_attr_arg = type { %tn_string, i64, [2 x i64] }\n");
    ir.push_str("%tn_attribute = type { %tn_string, i64, ptr }\n");
    ir.push_str("%tn_reflection = type { i64, ptr, ptr, i64, ptr }\n\n");
    ir.push_str(&gen.header);
    for decl in &gen.intrinsic_decls {
        ir.push_str(decl);
        ir.push('\n');
    }
    for global in &gen.globals {
        ir.push_str(global);
    }
    ir.push('\n');
    if module_target
        .as_ref()
        .is_some_and(|t| t.triple.ends_with("windows-gnu"))
    {
        // Win64 stack walking needs unwind metadata even for nounwind functions.
        // Cover synthetic entry points, callbacks and replayed definitions too.
        for line in gen.body.split_inclusive('\n') {
            if line.starts_with("define ") {
                if let Some((signature, tail)) = line.split_once(") ") {
                    ir.push_str(signature);
                    ir.push_str(") uwtable ");
                    ir.push_str(tail);
                    continue;
                }
            }
            ir.push_str(line);
        }
    } else {
        ir.push_str(&gen.body);
    }
    // Loop metadata (`!llvm.loop`) collected while emitting latch branches.
    for node in &gen.loop_meta {
        ir.push_str(node);
        ir.push('\n');
    }
    // Minimal debug info (phase-08 §5.8): DIFile/DICompileUnit/
    // DISubprogram/DILocation nodes.
    for node in &gen.dbg_nodes {
        ir.push_str(node);
        ir.push('\n');
    }
    ir.push('\n');
    if inputs.optimized {
        ir = ir.replace("isOptimized: false", "isOptimized: true");
    }
    crate::small_calls::apply(&mut ir, mir, inputs);
    if executable && !inputs.shared && ir.len() >= 1024 * 1024 {
        let library = mir
            .bodies
            .iter()
            .filter(|b| {
                (b.owner.0 as usize) < inputs.defs.len()
                    && inputs
                        .source_map
                        .try_file(inputs.defs.get(b.owner).span.src)
                        .is_some_and(|f| f.name().starts_with("<stdlib:"))
            })
            .map(|b| b.name.as_str())
            .collect();
        crate::reachability::prune(&mut ir, &library);
        if !inputs.optimized {
            for b in &mir.bodies {
                if b.name.starts_with("tn_f") && b.closure.is_none() {
                    if let Some(def) = inputs.defs.try_get(b.owner) {
                        if library.contains(b.name.as_str()) {
                            ir.push_str(&format!("; tn-unit lib @{}\n", b.name));
                        } else {
                            ir.push_str(&format!("; tn-unit {} @{}\n", def.span.src.0, b.name));
                        }
                    }
                }
            }
        }
    }
    if inputs.readable_symbols {
        ir = crate::debug::readable_symbols(&ir, mir, inputs.defs);
    }
    LlvmResult {
        coverage: gen.coverage.take().map(|coverage| {
            coverage.finish(
                &mut ir,
                &runtime_source_coverage(inputs.no_gc, false),
                inputs.source_map,
            )
        }),
        ir,
        errors: gen.errors,
    }
}

fn llvm_attr_value(value: &str) -> String {
    let mut escaped = String::new();
    for byte in value.bytes() {
        if (0x20..=0x7e).contains(&byte) && byte != b'"' && byte != b'\\' {
            escaped.push(char::from(byte));
        } else {
            let _ = write!(escaped, "\\{byte:02X}");
        }
    }
    escaped
}

impl Generator<'_> {
    /// Phase 20 §13: the standard library's `GcAllocator`, when the no-GC mode is
    /// on. Its methods are the only library code that calls `tn_gc_alloc*`; a
    /// program in the mode cannot construct one (E2005), so the implementation
    /// and its itable are not emitted. This is what lets the emitted-code
    /// assertion see no collector reference at all.
    pub(crate) fn no_gc_gc_allocator(&self) -> Option<resolve::DefId> {
        if !self.no_gc {
            return None;
        }
        self.defs.iter().find_map(|def| {
            if def.kind != resolve::DefKind::Struct || def.name.as_ref() != "GcAllocator" {
                return None;
            }
            let file = self.source_map.try_file(def.span.src)?;
            file.name()
                .starts_with("<stdlib:alloc.allocator>")
                .then_some(def.id)
        })
    }

    /// The concrete `GcAllocator` method bodies the mode must not emit.
    pub(crate) fn no_gc_gc_allocator_methods(&self) -> std::collections::HashSet<resolve::DefId> {
        let mut out = std::collections::HashSet::new();
        let Some(gc) = self.no_gc_gc_allocator() else {
            return out;
        };
        if let Some(ifaces) = self.tables.impls.get(&gc) {
            for (iface, _) in ifaces {
                for iface in ty::interface_closure(self.tables, *iface) {
                    let names = self
                        .tables
                        .interface_method_order
                        .get(&iface)
                        .cloned()
                        .unwrap_or_default();
                    for name in names {
                        if let Some(method) = ty::find_concrete_method_in(self.tables, gc, &name) {
                            out.insert(method);
                        }
                    }
                }
            }
        }
        out
    }

    /// The default-method instances whose receiver substitution is
    /// `GcAllocator` (they call its concrete methods). Their bodies are not
    /// emitted in the mode for the same reason.
    pub(crate) fn no_gc_gc_allocator_instance_names(
        &self,
        mir: &Mir,
    ) -> std::collections::HashSet<String> {
        let mut out = std::collections::HashSet::new();
        let Some(gc) = self.no_gc_gc_allocator() else {
            return out;
        };
        for ((_, args), name) in &mir.instance_names {
            let mentions_gc = args.types.iter().any(|ty| {
                matches!(self.cx.kind(self.cx.resolve(*ty)), TyKind::Struct(def, _) if *def == gc)
            });
            if mentions_gc {
                out.insert(name.clone());
            }
        }
        out
    }

    /// Phase 44 §24: the two accessors `DefaultAllocator` uses to reach the
    /// program's global allocator. They are emitted once per module: a declared
    /// root `@global_allocator` supplies its context and `ThreadSafeAllocator`
    /// itable; without one both return null and the facade stays on the runtime
    /// default (the collecting hooks or the `TN_NO_GC` system hooks).
    pub(crate) fn emit_global_allocator(&mut self) {
        let (context, itable) = self.global_allocator_accessors();
        let _ = writeln!(
            self.body,
            "define dso_local ptr @tn_global_allocator_context() {{\n{context}\n}}"
        );
        let _ = writeln!(
            self.body,
            "define dso_local ptr @tn_global_allocator_itable() {{\n{itable}\n}}"
        );
    }

    /// Phase 44 §26 item 6: the program's scope table, once per program. Entries are a
    /// NUL-terminated name followed by a NUL-terminated package-relative path; the library reads
    /// them through `tn_scope_table_ptr` and `tn_scope_table_len`.
    pub(crate) fn emit_scope_table(&mut self) {
        let mut bytes: Vec<u8> = Vec::new();
        for (name, path) in &self.scopes {
            bytes.extend_from_slice(name.as_bytes());
            bytes.push(0);
            bytes.extend_from_slice(path.as_bytes());
            bytes.push(0);
        }
        let mut text = String::new();
        for byte in &bytes {
            if byte.is_ascii_alphanumeric() || matches!(*byte, b'_' | b'.' | b'-') {
                text.push(*byte as char);
            } else {
                let _ = write!(text, "\\{byte:02X}");
            }
        }
        let n = bytes.len();
        if n == 0 {
            let _ = writeln!(
                self.body,
                "define dso_local ptr @tn_scope_table_ptr() {{\n  ret ptr null\n}}"
            );
        } else {
            let _ = writeln!(
                self.body,
                "@tn_scope_table = private unnamed_addr constant [{n} x i8] c\"{text}\", align 1"
            );
            let _ = writeln!(
                self.body,
                "define dso_local ptr @tn_scope_table_ptr() {{\n  ret ptr @tn_scope_table\n}}"
            );
        }
        let _ = writeln!(
            self.body,
            "define dso_local i64 @tn_scope_table_len() {{\n  ret i64 {n}\n}}"
        );
    }

    fn thread_safe_allocator_iface(&self) -> Option<resolve::DefId> {
        self.defs.iter().find_map(|def| {
            if def.kind != resolve::DefKind::Interface || def.name.as_ref() != "ThreadSafeAllocator"
            {
                return None;
            }
            let file = self.source_map.try_file(def.span.src)?;
            file.name()
                .starts_with("<stdlib:alloc.allocator>")
                .then_some(def.id)
        })
    }

    fn global_allocator_accessors(&self) -> (String, String) {
        let null = ("  ret ptr null".to_string(), "  ret ptr null".to_string());
        let Some(def) = self.tables.global_allocator else {
            return null;
        };
        let Some(ty) = self.tables.global_tys.get(&def).copied() else {
            return null;
        };
        let resolved = self.cx.resolve(ty);
        let (tdef, args, is_class) = match self.cx.kind(resolved) {
            TyKind::Struct(def, args) => (*def, args.clone(), false),
            TyKind::Class(def, args) => (*def, args.clone(), true),
            _ => return null,
        };
        let Some(allocator_iface) = self.thread_safe_allocator_iface() else {
            return null;
        };
        let itable = if args.types.is_empty() && args.consts.is_empty() {
            self.itable_names.get(&(tdef, allocator_iface)).cloned()
        } else {
            let args = args.interface_key(self.cx);
            self.itable_names_inst
                .get(&(tdef, allocator_iface, args))
                .cloned()
        };
        let Some(itable) = itable else {
            return null;
        };
        let symbol = self.global_name(def);
        let context = if is_class {
            format!("  %handle = load ptr, ptr @{symbol}\n  ret ptr %handle")
        } else {
            format!("  ret ptr @{symbol}")
        };
        (context, format!("  ret ptr {itable}"))
    }

    pub(crate) fn run(&mut self, mir: &Mir, optimized: bool, cache: Option<&mut EmissionCache>) {
        // Phase 50 I4 (P50-07-R4): the destructor glue symbols MIR generated.
        self.destructor_glue = mir.destructor_glue.clone();
        for (index, inst) in self.struct_instances.iter().enumerate() {
            self.struct_names.insert(
                (inst.def, inst.substs.clone(), inst.consts.clone()),
                format!("%tn_s{}_{}", inst.def.0, index),
            );
        }
        self.emit_struct_types();
        self.emit_class_types();
        self.collect_heap_local_types(mir);
        self.emit_heap_local_traces();
        self.emit_vtables(mir);
        self.emit_itables(mir);
        self.emit_env_types(mir);
        self.collect_slice_elems(mir);
        self.emit_slice_descs();
        self.emit_runtime_decls();
        self.emit_extern_decls();
        self.emit_extern_global_decls();
        self.collect_move_helpers(mir);
        self.collect_range_move_helpers(mir);
        self.collect_typeinfos(mir);
        self.collect_reflections(mir);
        self.emit_move_helpers();
        self.emit_range_move_helpers();
        self.emit_drop_helpers();
        self.emit_typeinfos();
        self.emit_reflections();
        self.emit_globals();
        self.emit_statics(mir);
        self.emit_global_allocator();
        self.configure_scalar_clones(mir);
        self.emit_scope_table();
        let no_gc_bodies = self.no_gc_gc_allocator_methods();
        let no_gc_names = self.no_gc_gc_allocator_instance_names(mir);
        let bodies = mir
            .bodies
            .iter()
            .filter(|b| !no_gc_bodies.contains(&b.owner) && !no_gc_names.contains(&b.name));
        if let Some(cache) = cache.filter(|_| self.scalar_names.is_empty()) {
            cache.emit(self, bodies);
        } else {
            for body in bodies {
                self.emit_body(body);
            }
        }
        for body in &mir.bodies {
            if let Some(name) = self.scalar_names.get(&body.key).cloned() {
                self.scalar_clone = Some(name);
                self.emit_body(body);
            }
        }
        self.scalar_clone = None;
        let mut emitted = std::collections::HashSet::new();
        for (index, slot) in self.owner_slots.iter().enumerate() {
            if emitted.insert(slot.callee.clone()) {
                if let Some(body) = mir.bodies.iter().find(|b| b.key == slot.callee) {
                    self.slot_clone = Some(index);
                    self.emit_body(body);
                }
            }
        }
        self.slot_clone = None;
        self.slot_aliases.clear();
        self.slot_calls.clear();
        // No declaration is being generated from here on: a diagnostic raised by
        // the synthetic `@main` or the attribute passes must not borrow the last
        // body's span (CR-codegen-llvm-07).
        self.current_span = None;
        self.emit_public_thunks(mir);
        self.emit_main(mir);
        if optimized {
            self.record_dbg_entry_wrapper(mir);
        }
        self.apply_function_attrs();
        self.apply_debug_info();
    }

    /// A15-02: collect the types of locals materialized as heap blocks (Heap +
    /// Owned, and an explicit `managed` Heap + Traced); each gets one descriptor.
    fn collect_heap_local_types(&mut self, mir: &Mir) {
        for body in &mir.bodies {
            for block in &body.blocks {
                for stmt in &block.stmts {
                    let Stmt::ResolveStorage(local, kind) = stmt else {
                        continue;
                    };
                    if (*local as usize) < body.arg_count {
                        continue;
                    }
                    let Some(decl) = body.locals.get(*local as usize) else {
                        continue;
                    };
                    let materialized = matches!(kind, mir::StorageKind::HeapTraced)
                        && matches!(decl.storage, Some(ast::StorageIntent::Managed));
                    if materialized
                        && ty::type_has_pointer(
                            self.cx,
                            self.tables,
                            self.struct_instances,
                            decl.ty,
                        )
                    {
                        self.heap_local_types.insert(decl.ty);
                    }
                }
            }
        }
    }

    fn emit_heap_local_traces(&mut self) {
        for ty in self.heap_local_types.clone() {
            self.emit_storage_trace(ty, &format!("local{}", ty.0), "type");
        }
    }

    pub(crate) fn emit_main(&mut self, mir: &Mir) {
        // LLDB's PDB reader sets breakpoints on the out-of-line copy. Keep
        // that copy on the execution path even when building with -O2 -g.
        let entry_attr = if self.readable_pdb { " noinline" } else { "" };
        if self.shared {
            return;
        }
        let entry = mir.entry_body(self.defs);
        // Phase 18 §13 item 2: the collector-free variant has no `tn_gc_init`
        // and no storage-root registry, so the synthetic `main` skips both.
        // Phase 51 section 2.10: the entry captures the program arguments and the environment
        // before anything else runs, so `EnvironmentView` can read them.
        let capture = "\n  call void @tn_process_init(i32 %argc, ptr %argv)";
        let boot = if self.no_gc {
            capture.to_string()
        } else {
            format!(
                "{capture}\n  %gc = alloca ptr\n  call void @tn_gc_init(ptr %gc){}",
                self.storage_root_setup(mir)
            )
        };
        match entry {
            Some(body) => {
                let ret = self.cx.resolve(body.ret);
                let is_unit = matches!(self.cx.kind(ret), TyKind::Unit);
                // Phase 51 51A (Design §3.1): the entry's bootstrap context is
                // materialized zero-initialized and passed by value — the MVP runtime
                // grants no capability — and the driver rejects every other entry
                // parameter (E5101).
                let (setup, arg) = match (body.arg_count, body.locals.first()) {
                    (1, Some(local)) => {
                        let cty = self.llvm_type(local.ty);
                        (
                            format!(
                                "\n  %ctx = alloca {cty}\n  store {cty} zeroinitializer, ptr %ctx\n  %ctxv = load {cty}, ptr %ctx"
                            ),
                            format!("{cty} %ctxv"),
                        )
                    }
                    _ => (String::new(), String::new()),
                };
                if is_unit {
                    let _ = writeln!(
                        self.body,
                        "define dso_local i32 @main(i32 %argc, ptr %argv) {{{boot}{setup}\n  call void @tn_f{}({arg}){entry_attr}\n  ret i32 0\n}}",
                        body.owner.0
                    );
                } else {
                    // CR-codegen-llvm-03: the entry's declared return type need
                    // not be `i32`. Call it with its own type and convert to the
                    // process exit code the way the C backend's `(int)` cast does.
                    let rty = self.llvm_type(ret);
                    let (convert, value) = match self.cx.kind(ret) {
                        TyKind::Int(IntTy::I32) => (String::new(), "%r".to_string()),
                        TyKind::Int(IntTy::I8 | IntTy::I16) => (
                            format!("  %r32 = sext {rty} %r to i32\n"),
                            "%r32".to_string(),
                        ),
                        TyKind::Uint(UintTy::U8 | UintTy::U16) | TyKind::Bool | TyKind::Char => (
                            format!("  %r32 = zext {rty} %r to i32\n"),
                            "%r32".to_string(),
                        ),
                        TyKind::Int(_) | TyKind::Uint(_) => (
                            format!("  %r32 = trunc {rty} %r to i32\n"),
                            "%r32".to_string(),
                        ),
                        TyKind::Float(_) => (
                            format!("  %r32 = fptosi {rty} %r to i32\n"),
                            "%r32".to_string(),
                        ),
                        TyKind::Ptr(_)
                        | TyKind::NonNull(_)
                        | TyKind::Pinned(_)
                        | TyKind::AlignedPtr(..)
                        | TyKind::Func(..) => (
                            format!("  %r32 = ptrtoint {rty} %r to i32\n"),
                            "%r32".to_string(),
                        ),
                        // An aggregate entry return is already a C-backend build
                        // error (`(int)` on a struct); keep the historical shape.
                        _ => (String::new(), "%r".to_string()),
                    };
                    let _ = writeln!(
                        self.body,
                        "define dso_local i32 @main(i32 %argc, ptr %argv) {{{boot}{setup}\n  %r = call {rty} @tn_f{}({arg}){entry_attr}\n{convert}  ret i32 {value}\n}}",
                        body.owner.0
                    );
                }
            }
            None => {
                let _ = writeln!(
                    self.body,
                    "define dso_local i32 @main(i32 %argc, ptr %argv) {{{boot}\n  ret i32 0\n}}"
                );
            }
        }
    }
}

#[cfg(test)]
mod target_tests {
    use super::*;

    #[test]
    fn datalayout_follows_the_target_architecture() {
        assert_eq!(
            datalayout_for("x86_64-pc-windows-msvc"),
            Some(DATALAYOUT_X86_64_WINDOWS)
        );
        assert_eq!(
            datalayout_for("x86_64-unknown-linux-gnu"),
            Some(DATALAYOUT_X86_64_ELF)
        );
        assert_eq!(
            datalayout_for("x86_64-apple-darwin"),
            Some(DATALAYOUT_X86_64_DARWIN)
        );
        assert_eq!(
            datalayout_for("aarch64-unknown-linux-gnu"),
            Some(DATALAYOUT_AARCH64_ELF)
        );
        assert_eq!(
            datalayout_for("aarch64-apple-darwin"),
            Some(DATALAYOUT_AARCH64_DARWIN)
        );
        assert_eq!(
            datalayout_for("aarch64-pc-windows-msvc"),
            Some(DATALAYOUT_AARCH64_WINDOWS)
        );
        assert_eq!(datalayout_for("riscv64-unknown-linux-gnu"), None);
    }

    #[test]
    fn host_default_is_the_host_triple() {
        let target = host_module_target().expect("the build host has a known layout");
        assert_eq!(Some(target.triple.as_str()), host_triple());
        assert_eq!(target.is_windows, cfg!(target_os = "windows"));
        assert_eq!(target.datalayout, datalayout_for(&target.triple).unwrap());
    }

    #[test]
    fn configured_triple_replaces_the_default() {
        let target = module_target("aarch64-unknown-linux-gnu").unwrap();
        assert_eq!(target.triple, "aarch64-unknown-linux-gnu");
        assert!(!target.is_windows);
        assert!(target.datalayout.contains("n32:64"));
        assert!(module_target("riscv64-unknown-linux-gnu").is_none());
    }
}

pub fn unicode_text_fragment_source() -> &'static str {
    runtime_c::UNICODE_TEXT_RUNTIME
}
