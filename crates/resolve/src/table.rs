//! Definition tables and resolution maps (pure move from `lib.rs`).

use std::collections::{HashMap, HashSet};

use ast::NodeId;
use diag::Diagnostic;
use span::{SourceId, Span};
use symbol::Symbol;

/// Identifies a definition.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct DefId(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DefKind {
    Struct,
    Enum,
    Variant,
    /// A `class` declaration (reference/identity type).
    Class,
    /// A `distinct Name = Base` strong type (ABI-equal, type-distinct).
    Distinct,
    Fn,
    /// A method introduced by `extension` (and later class/interface/`implements`).
    Method,
    /// An anonymous `extension` block declaration identity (Phase 48). Used to
    /// key per-extension receiver patterns and predicates.
    Extension,
    /// An `interface` contract.
    Interface,
    /// An explicit `overload` group (`function f = overload { ... };`).
    OverloadGroup,
    Param,
    Local,
    /// A local `static let` binding (Phase 45). The `DefId` is the
    /// `LocalStaticDefId`; the full `StaticDeclId` adds the enclosing function
    /// and its post-substitution `Substs` (resolved at MIR lowering).
    Static,
    Field,
    GenericParam,
    BuiltinType,
    BuiltinFn,
    BuiltinVariant,
    /// A `type predicate` declaration (Phase 42).
    Predicate,
    /// A `const NAME = <expr>;` compile-time constant (Phase 42).
    Const,
    /// A top-level `let NAME = <expr>;` global (program storage, Phase 45).
    /// The `DefId` is the declaration identity (`GlobalDeclId`); codegen's
    /// `tn_g<DefId.0>` symbol is the physical storage identity (`GlobalId`).
    Global,
    /// A `build input` capability binding (Phase 42, Layer C).
    BuildInput,
}

#[derive(Clone, Debug)]
pub struct Def {
    pub id: DefId,
    pub kind: DefKind,
    pub name: Symbol,
    /// The declaration's whole span (the meaning it always had).
    pub span: Span,
    /// The span of the declared identifier, when the source has one (Phase 02
    /// rev 8, LSP F0a). Distinct from `span`: a field's `span` covers the type,
    /// a function's covers the body. For a synthesized definition with no
    /// identifier occurrence (a prelude builtin) it equals `span`.
    pub name_span: Span,
    pub parent: Option<DefId>,
    pub index: Option<u32>,
}

/// Arena of all definitions.
#[derive(Clone, Default)]
pub struct DefTable {
    defs: Vec<Def>,
    module_paths: HashMap<SourceId, String>,
    pub(crate) concurrent_map_type: Option<DefId>,
    pub(crate) log_queue_type: Option<DefId>,
    pub(crate) cancel_token_type: Option<DefId>,
}

impl DefTable {
    pub fn is_concurrent_map(&self, id: DefId) -> bool {
        self.concurrent_map_type == Some(id)
    }

    /// Only the synchronized operations in the library's own extension qualify.
    /// In particular, user extensions with the same method names do not.
    pub fn concurrent_map_operation(&self, id: DefId) -> Option<&str> {
        let def = self.try_get(id)?;
        let owner = self.concurrent_map_type?;
        if def.parent? != owner || def.span.src != self.get(owner).span.src {
            return None;
        }
        match def.name.as_ref() {
            op @ ("get" | "contains_key" | "insert" | "remove" | "take" | "update" | "inspect"
            | "inspect_view") => Some(op),
            _ => None,
        }
    }

    /// Borrowed arguments protected by the library operation itself (receiver = 0).
    /// Require the canonical owner and its own source, excluding user extensions.
    /// This grants no exemption from CPU-work effect checking.
    pub fn synchronized_borrows(&self, id: DefId) -> &'static [usize] {
        let Some(method) = self.try_get(id) else {
            return &[];
        };
        let Some(owner) = method.parent else {
            return &[];
        };
        if method.span.src != self.get(owner).span.src {
            return &[];
        }
        match method.name.as_ref() {
            "offer" | "try_offer" if Some(owner) == self.log_queue_type => &[0, 2],
            "submit" | "try_submit" if Some(owner) == self.log_queue_type => &[0, 4],
            "stats" if Some(owner) == self.log_queue_type => &[0],
            "is_cancelled" | "cancel" if Some(owner) == self.cancel_token_type => &[0],
            _ => &[],
        }
    }

    /// The callback at argument index 2 never outlives the locked call.
    pub fn concurrent_map_callback(&self, id: DefId) -> bool {
        matches!(
            self.concurrent_map_operation(id),
            Some("update" | "inspect" | "inspect_view")
        )
    }

    pub(crate) fn set_module_path(&mut self, source: SourceId, path: String) {
        self.module_paths.insert(source, path);
    }

    /// Package and module path of the source that declares this definition.
    pub fn module_path(&self, id: DefId) -> Option<&str> {
        self.module_paths
            .get(&self.get(id).span.src)
            .map(String::as_str)
    }

    pub(crate) fn alloc(
        &mut self,
        kind: DefKind,
        name: Symbol,
        span: Span,
        name_span: Span,
        parent: Option<DefId>,
        index: Option<u32>,
    ) -> DefId {
        let id = DefId(self.defs.len() as u32);
        self.defs.push(Def {
            id,
            kind,
            name,
            span,
            name_span,
            parent,
            index,
        });
        id
    }

    pub fn get(&self, id: DefId) -> &Def {
        &self.defs[id.0 as usize]
    }

    /// The definition for `id`, or `None` when nothing was allocated for it.
    ///
    /// A `MirBody::owner` can be a synthetic sentinel (`DefId(u32::MAX)`) for a
    /// body the compiler generated rather than lowered from a declaration, so a
    /// consumer that only wants metadata (a span, a name) must not index the
    /// table blindly (CR-codegen-llvm-07).
    pub fn try_get(&self, id: DefId) -> Option<&Def> {
        self.defs.get(id.0 as usize)
    }

    pub fn len(&self) -> usize {
        self.defs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.defs.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Def> {
        self.defs.iter()
    }
}

/// A recorded `import` declaration (Phase 43 increment 1). The target is not
/// resolved yet; `local_name` is the alias or the final path segment.
#[derive(Clone, Debug)]
pub struct ImportBinding {
    pub local_name: Symbol,
    /// Span of the identifier `local_name` binds: the alias when present,
    /// otherwise the last path segment (Phase 43 rev 16, LSP F0a).
    pub local_name_span: Span,
    pub path: Vec<Symbol>,
    /// Span of each path segment, aligned with `path` (LSP F0a).
    pub path_spans: Vec<Span>,
    pub alias: Option<Symbol>,
    /// Span of the alias identifier, when the source wrote one (LSP F0a).
    pub alias_span: Option<Span>,
    pub span: Span,
    /// S22 (Phase 43 §5.7): `export import a.b.Name;` - the target is also
    /// published by the importing module under its own name.
    pub exported: bool,
}

/// What a [`UseSite`] names (Phase 02 rev 8, LSP F0a). The kind lets a
/// consumer refuse a category whose use span is not identifier-exact.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UseKind {
    Value,
    Type,
    Field,
    Method,
    Variant,
    Const,
    Storage,
    /// A call that spells an overload group's name and selected this member
    /// (Phase 56 rev 51). `exact`; the span is the callee or method name, whose
    /// source text is the group name, not the member's.
    OverloadCall,
}

/// One occurrence of a definition in the source, recorded by resolution (or by
/// the type checker for field accesses).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct UseSite {
    pub def: DefId,
    /// The AST node that carries the occurrence.
    pub node: NodeId,
    /// The identifier's span when `exact`, otherwise the enclosing node's span.
    pub span: Span,
    pub exact: bool,
    pub kind: UseKind,
    /// True when the occurrence is bound through an explicit import alias
    /// (LSP F3a, Phase 02 rev 9).
    pub via_alias: bool,
}

/// Maps AST occurrences to definitions.
#[derive(Clone, Default)]
pub struct Resolution {
    /// Canonical core.task.Task, never a user type named Task.
    pub task_def: Option<DefId>,
    /// Canonical diagnostic name of a definition: `package vX::module::Name`
    /// when module resolution recorded it (A44-10/G44-10); empty in the
    /// single-file path, where the checker falls back to the structural name.
    pub def_qualified: HashMap<DefId, String>,
    /// The manifest name of the package that declares a definition (Phase 53
    /// §2.14 item 1: a public family must start with its owner's name). Absent
    /// in the single-file path and for a module no manifest owns.
    pub def_package: HashMap<DefId, String>,
    pub node_def: HashMap<NodeId, DefId>,
    /// Every resolved use, in traversal order (LSP F0a).
    pub uses: Vec<UseSite>,
    /// `(importing source, local name) -> imported definition` for an explicit
    /// `import … as name` binding (LSP F3a, Phase 02 rev 9).
    pub explicit_aliases: HashMap<(SourceId, Symbol), DefId>,
    /// `(importing source, local name) -> imported definition` for every named
    /// binding of a declaration, alias or not (LSP F3b: the import path segment
    /// a declaration rename edits).
    pub import_targets: HashMap<(SourceId, Symbol), DefId>,
    /// A type-alias use site and the resolved target type that replaces it (Phase 03 rev 31).
    pub type_alias_uses: HashMap<NodeId, ast::TypeRef>,
    /// The qualified uses of a module alias (`import lib as m;` -> each `m` in
    /// `m.Name`), keyed by the importing source and the alias (Phase 56 rev 36).
    pub module_alias_uses: HashMap<(SourceId, Symbol), Vec<Span>>,
    pub field_def: HashMap<NodeId, DefId>,
    pub variant_def: HashMap<NodeId, DefId>,
    /// Explicit overload groups: group `DefId` -> member function `DefId`s.
    pub overload_groups: HashMap<DefId, Vec<DefId>>,
    /// Interface default methods generic over `Self`: method `DefId` -> the
    /// synthetic `Self` generic-parameter `DefId`.
    pub method_self: HashMap<DefId, DefId>,
    /// Phase 50 I4 (**P50-07-R4**): the compiler-known destructor protocol
    /// (`core.ops.Drop`), recorded by module path. Conformance to it makes a
    /// type `NeedsDrop` and not `Copyable`, and its `drop` method the
    /// type's whole-object destructor.
    /// Phase 47 increment F: the compiler-recognized `core.atomic.Atomic<T>`
    /// declaration and its `AtomicOrdering` enum, recorded by owning module path
    /// (the same discipline as [`Self::destructor_iface`]). The type is a plain
    /// library struct; what is compiler-known is that its operations are
    /// primitives, so a region's cross-iteration check can recognize them.
    pub atomic_type: Option<DefId>,
    /// Phase 47 §35.2: the compiler-recognized `core.cancellation.check`, recorded by
    /// owning module path so a call to it lowers to the cancellation marker.
    pub cancellation_check: Option<DefId>,
    pub atomic_ordering: Option<DefId>,
    /// Phase 47 increment F.2: the compiler-recognized `std.sync.Shared<T, Policy>`
    /// declaration, recorded by owning module path, whose `read`/`write` operations
    /// the compiler owns (the critical section).
    pub shared_type: Option<DefId>,
    /// Phase 47 increment F: the compiler-recognized `std.sync.RwLock` locking
    /// policy. `Shared<T, RwLock>` takes a shared slot for `read` and the exclusive
    /// one for `write`; an unrecognized policy is rejected (E4718) rather than
    /// silently treated as a mutex.
    pub rwlock_policy: Option<DefId>,
    /// Phase 47 increment F: the compiler-recognized `std.sync.Mutex` policy, the v1
    /// default of `Shared<T, Policy>`.
    pub mutex_policy: Option<DefId>,
    /// Phase 51 51A: the compiler-recognized `std.context.ProcessContext`, whose
    /// owning module path is what the entry rule checks a `main` parameter
    /// against (a user declaration of the same name carries no semantics).
    pub process_context: Option<DefId>,
    /// Phase 54 rev 14 (A54-02): the library `alloc.array.Array<T>`, whose two-argument
    /// spelling `Array<T, N>` is an alias of `[T; N]`. `None` unless `alloc.array` is loaded.
    pub fixed_array_alias: Option<DefId>,
    /// Phase 03 section 5.11 item 6: the owning `alloc.string.String` and the library function the
    /// annotated `string -> String` conversion lowers to. `None` unless `alloc.string` is loaded.
    pub owned_string_type: Option<DefId>,
    pub string_conversion: Option<DefId>,
    /// Phase 47 rev 64 (H1): `std.parallel.record_failure`, the call a failing `parallel for` iteration
    /// makes; exempt from the shared-write conflict. `None` unless `std.parallel` is loaded.
    pub parallel_record: Option<DefId>,
    /// Phase 47 rev 66 (H2): `std.parallel.record_node_failure`, exempt like `parallel_record`.
    pub parallel_record_node: Option<DefId>,
    /// Phase 47 rev 69: `std.parallel.step_failures`, called by the serial schedule of a failing
    /// `parallel for` to publish the iteration index (and apply the prefix rule).
    pub parallel_step: Option<DefId>,
    /// Phase 24 rev 23 (A24-04): for a method call `x.f(args)` whose method name `f` is also a visible
    /// free function, the equivalent plain call `f(x, args)` (the call node's id -> the rewritten
    /// call). The checker uses it only when no method tier applies (UFCS tier 3).
    pub ufcs_rewrites: HashMap<NodeId, ast::Expr>,
    next_synthetic_node: u32,
    /// Phase 55 (§2.1 item 3): the `for field` handles in scope, by `DefId`.
    /// A use of one outside a member or a projection operand is **E5501**.
    pub field_handles: std::collections::HashSet<DefId>,
    /// Phase 55 (§2.1 item 4): a type path whose first segment is a `for field`
    /// handle and whose second segment is `Type` (`f.Type`, `f.Type.Size`),
    /// keyed by the path's node -> the handle. The checker and HIR return the
    /// current field's type for it instead of reporting an unknown type.
    pub field_type_refs: std::collections::HashMap<NodeId, DefId>,
    /// Phase 55 (§2.3 item 4): the `for item` handles in scope, by `DefId`. A
    /// use of one is **E5501** unless it is a handle member, a call of a
    /// function member, or the member as a function value.
    pub item_handles: std::collections::HashSet<DefId>,
    /// Phase 55 (§2.3 item 5): a `c.Type` type reference, keyed by the path's
    /// node -> the handle. The checker returns the current member's type.
    pub item_type_refs: std::collections::HashMap<NodeId, DefId>,
    /// Phase 55 (§2.3 item 6): a predicate operand that is an item handle
    /// (`when (c.IsFunction)`), keyed by the operand's type-ref node -> the
    /// handle. The predicate is decided per member.
    pub item_property_refs: std::collections::HashMap<NodeId, DefId>,
    pub destructor_iface: Option<DefId>,
    /// S18 (phase 50 §3.2): the compiler-known equality/ordering protocols
    /// (`core.cmp.Equatable` / `core.cmp.Comparable`), recognized by owning
    /// module path like `destructor_iface`. The checker resolves `==`/`!=` and
    /// the ordering operators against them for a conforming type.
    pub equatable_iface: Option<DefId>,
    /// The canonical core.hash interface and the concrete hasher used by Map.
    pub map_hasher: Option<(DefId, DefId)>,
    pub comparable_iface: Option<DefId>,
    /// Phase 50 I4: a nominal declaration's own generic parameters
    /// (struct/enum/class `DefId` -> its `GenericParam` `DefId`s, in
    /// declaration order). An `implements` block on `Type<T>` binds these
    /// parameters so its method signatures and bodies see the same
    /// `Param` identities as the type's declaration (Phase 22
    /// declaration-site model).
    pub decl_generics: HashMap<DefId, Vec<DefId>>,
    /// Generic parameters declared as variadic type packs (`<...Ts>`).
    pub pack_params: HashSet<DefId>,
    /// Phase 54 §2.2: generic parameters declared as **const** parameters
    /// (`const N: usize`). A const parameter's argument is a compile-time value,
    /// not a type, so substitution and type identity treat it through the const
    /// channel (`GenericArgs::consts`) rather than as a `Param`.
    pub const_params: HashSet<DefId>,
    /// `trusted function`/method declarations, in discovery order (Phase 40).
    pub trusted: Vec<DefId>,
    /// Declared `type predicate` definitions by name (Phase 42).
    pub predicate_defs: HashMap<Symbol, DefId>,
    /// `meta function` declarations (Phase 42, Layer B).
    pub meta_fns: HashSet<DefId>,
    /// Top-level `import` declarations, recorded but not yet resolved
    /// (Phase 43 increment 1).
    pub imports: Vec<ImportBinding>,
    /// Declarations explicitly marked `export` (Phase 43 increment 1).
    pub exported: HashSet<DefId>,
    /// Declarations explicitly marked `internal` (Phase 44 increment 7):
    /// package-visible, i.e. visible from any module with the same package.
    pub internal: HashSet<DefId>,
    /// Methods introduced by `extension`/`implements` blocks, which are visible
    /// only from their defining module or a module that directly imports it
    /// (Phase 43 §25).
    pub extension_methods: HashSet<DefId>,
    /// Phase 48 I2: an `extension`-declared method `DefId` -> its enclosing
    /// extension block `DefId` (not set for `implements` methods).
    pub extension_block_of_method: HashMap<DefId, DefId>,
    /// Phase 48 rev 15 (S20): an `extension` block `DefId` -> the declaration
    /// `DefId` of its receiver type. A path receiver records the declaration it
    /// resolved to, including a `BuiltinType` (whose span is the dummy span, so
    /// the same-module rule of §5.6 P48.5.6.e must exclude that kind by kind,
    /// not by source); a tuple, array, slice or function receiver records `None`.
    pub extension_receiver: HashMap<DefId, Option<DefId>>,
    /// Phase 48 I2: extension `DefId`s explicitly imported into a source.
    pub imported_extensions: HashMap<SourceId, HashSet<DefId>>,
    /// Phase 48 I2: active extension `DefId`s per source = locally declared
    /// extensions ∪ explicitly imported named exported extensions ∪ (rev 15)
    /// packs declared by the receiver type's own module, for every module that
    /// reaches that module through an import (Phase 48 §5.6 P48.5.6.e).
    /// Importing a module other than the pack's does not activate it.
    pub active_extensions: HashMap<SourceId, HashSet<DefId>>,
    /// Phase 48 I2: extensions active in every module — the standard-library
    /// `Result.map_error` prelude exemption (Phase 48 §5.6, §5.12). Every
    /// other extension is scoped to its active set.
    pub global_extensions: HashSet<DefId>,
    /// Phase 50 I1 §2.5: extensions declared by a standard-library layer module
    /// (`core`/`alloc`/`std`, or a package assigned one of those layers).
    /// Importing such a module never activates them, so an implicit activation
    /// is **E5004** rather than the generic Phase 48 **E4806**.
    pub library_extensions: HashSet<DefId>,
    /// Phase 50 I2 §2.5: the fixed prelude members seeded from their owning
    /// library module exports (`Ordering` from `core.cmp`, `Iterator` from
    /// `core.iter`), rather than from a compiler builtin. Each entry must be a
    /// fixed `PRELUDE_MEMBERS` name; anything else is **E5004**.
    pub library_prelude: Vec<DefId>,
}

impl Resolution {
    /// A node id that no parser assigns (counting down from the top of the id space), for nodes the
    /// resolver synthesizes (the UFCS rewrite, Phase 24 rev 23).
    pub(crate) fn fresh_synthetic_node(&mut self) -> NodeId {
        self.next_synthetic_node += 1;
        NodeId(u32::MAX - self.next_synthetic_node)
    }

    pub fn def_of(&self, node: NodeId) -> Option<DefId> {
        self.node_def.get(&node).copied()
    }
}

pub struct ResolveResult {
    pub defs: DefTable,
    pub res: Resolution,
    pub errors: Vec<Diagnostic>,
    /// S22 (Phase 43 §5.7): each module's published names, indexed by
    /// `ModuleId` - owned declarations plus re-exports.
    pub module_exports: Vec<crate::modules::ExportMap>,
}

/// Package identity per module, used to enforce `internal` (package) visibility
/// (Phase 44 increment 7). Package indices are opaque to `resolve`; the driver
/// maps its `PackageId`s onto them. In the default single-package mode every
/// module shares package `0`, so `internal` is visible graph-wide.
#[derive(Clone, Debug, Default)]
pub struct ModulePackages {
    package_of: Vec<u32>,
    names: Vec<String>,
    versions: Vec<String>,
    /// Which packages were loaded from a manifest; empty means none were.
    declared: Vec<bool>,
}

impl ModulePackages {
    /// Single synthetic package: every module shares package `0`.
    pub fn single() -> ModulePackages {
        ModulePackages::default()
    }

    /// `package_of` is indexed by `ModuleId`; `names`/`versions` by package
    /// index. A missing/empty version is omitted from the qualified name.
    pub fn new(package_of: Vec<u32>, names: Vec<String>, versions: Vec<String>) -> ModulePackages {
        ModulePackages {
            package_of,
            names,
            versions,
            declared: Vec::new(),
        }
    }

    /// Marks which packages (by index) were loaded from a manifest.
    pub fn with_declared(mut self, declared: Vec<bool>) -> ModulePackages {
        self.declared = declared;
        self
    }

    pub(crate) fn of(&self, module: usize) -> u32 {
        self.package_of.get(module).copied().unwrap_or(0)
    }

    /// The manifest name of `package`, or `None` for the synthetic package of a
    /// compilation no manifest owns.
    pub(crate) fn declared_name(&self, package: u32) -> Option<&str> {
        if self.declared.get(package as usize).copied() != Some(true) {
            return None;
        }
        self.names.get(package as usize).map(String::as_str)
    }

    pub(crate) fn name(&self, package: u32) -> String {
        self.names
            .get(package as usize)
            .cloned()
            .unwrap_or_else(|| format!("package {package}"))
    }

    /// The package as diagnostics name it: `name vX.Y.Z` when the manifest
    /// records a version, otherwise the bare name (A44-10).
    pub(crate) fn qualified(&self, package: u32) -> String {
        let name = self.name(package);
        match self.versions.get(package as usize) {
            Some(version) if !version.is_empty() => format!("{name} v{version}"),
            _ => name,
        }
    }
}

/// Prelude type names. `Result` owns the `Ok`/`Err` variants.
pub fn predicate_property_known(name: &str) -> bool {
    matches!(
        name,
        "Copyable"
            | "Movable"
            | "TriviallyRelocatable"
            | "FixedAddress"
            | "FixedAfterPin"
            | "NeedsDrop"
            | "PointerFree"
            | "Size"
            | "Align"
    )
}

pub const PRELUDE_TYPES: &[&str] = &[
    "bool",
    "i8",
    "i16",
    "i32",
    "i64",
    "u8",
    "u16",
    "u32",
    "u64",
    "f32",
    "f64",
    "char",
    "string",
    "void",
    "unknown",
    "usize",
    "isize",
    "Slice",
    "Range",
    "RangeInclusive",
    "RangeFrom",
    "RangeTo",
    "RangeToInclusive",
    "RangeFull",
    "Result",
    "Ptr",
    "NonNull",
    "Pinned",
    "AlignedPtr",
    "TypeSet",
    "RawColumn",
    "vec",
    "mat",
    "vec2",
    "vec3",
    "vec4",
    "ivec2",
    "ivec3",
    "ivec4",
    "uvec2",
    "uvec3",
    "uvec4",
    "mat2",
    "mat3",
    "mat4",
    "simd",
    "mask",
];

/// The compiler-provided builtin **values** seeded into the prelude
/// (`Scope::seed_prelude`), in registration order. Every name must also be
/// listed in `prelude::CROSS_PHASE_COMPILER_VALUES`: the E5004 guard
/// (`check_seeded_builtin_values`) fails the build for a seeded value that is
/// not registered, so adding a prelude builtin is an explicit act (CR-resolve-04).
pub const PRELUDE_BUILTIN_VALUES: &[&str] = &[
    "print",
    "println",
    "vec2",
    "vec3",
    "vec4",
    "ivec2",
    "ivec3",
    "ivec4",
    "uvec2",
    "uvec3",
    "uvec4",
    "mat2",
    "mat3",
    "mat4",
    "dot",
    "cross",
    "length",
    "length_squared",
    "normalize",
    "normalize_or_zero",
    "transpose",
    "sqrt",
    "abs",
    "sin",
    "cos",
    "tan",
    "floor",
    "ceil",
    "round",
    "trunc",
    "min",
    "max",
    "clamp",
    "simd",
    "select",
    "any",
    "all",
    "none",
    "reduce_add",
    "reduce_min",
    "reduce_max",
    "reduce_and",
    "reduce_or",
    "shuffle",
    "simd_load",
    "simd_store",
    "address_of",
    "place",
    "compile_error",
    "size_of",
    "align_of",
    "try_cast",
    "function_at",
    "public_required",
    "wrapping_cast",
    "saturating_cast",
    "round_cast",
    "widen",
    "narrow",
    "saturating_add",
    "saturating_sub",
    "wrapping_add",
    "wrapping_mul",
    "gather",
    "scatter",
    "pack_access",
    "relocate",
    "from_raw_parts",
    "pin",
    "unpin",
];
