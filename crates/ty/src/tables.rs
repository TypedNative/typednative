use crate::const_::ConstVal;
use crate::cx::{canonicalize_type, substitute_type_consts, TyCtx};
use crate::kind::{FloatTy, FnSig, GenericArgs, IntTy, TyId, TyKind, UintTy};
use ast::*;
use diag::Diagnostic;
use resolve::{DefId, DefKind, DefTable};
use span::Span;
use std::collections::{HashMap, HashSet};
use symbol::Symbol;

/// A `for...of` custom-iterator call site (Phase 50 §5.5): the *instance-aware*
/// form of the structural `next` protocol. The `for` lowering synthesizes this
/// call, so the checker — not a call node — supplies the receiver's declaration
/// substitution, the instantiated element type, and the instantiated optional
/// type the call returns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForProtocol {
    /// The `next` method's `DefId`.
    pub next: DefId,
    /// The method instance's arguments (the receiver's declaration substs).
    pub substs: Vec<TyId>,
    /// The instantiated element type (`E` in `next(…): E?`).
    pub elem: TyId,
    /// The instantiated optional type the call returns.
    pub opt: TyId,
    /// S19: when the loop operand is a **collection**, the `iter` method whose
    /// result is the iterator. `None` when the operand is the iterator itself.
    pub iter: Option<DefId>,
    /// The `iter` method instance's arguments (the collection's substs).
    pub iter_substs: Vec<TyId>,
    /// The iterator type `iter()` returns - the receiver type of `next`.
    /// Equal to the operand type when `iter` is `None`.
    pub iterator: TyId,
}

/// A `for write ... of` over the **mutable iteration protocol** (Phase 24 rev 27, BLK-3 slice 2):
/// the iterator carries `has_next(read self): bool` and `next(write self): write E`, a place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MutProtocol {
    /// The `has_next` method's `DefId`.
    pub has_next: DefId,
    /// The `next` method's `DefId` (it returns a place, `returns_place`).
    pub next: DefId,
    /// The method instance's arguments (the iterator's declaration substs).
    pub substs: Vec<TyId>,
    /// The instantiated element type (`E`).
    pub elem: TyId,
    /// The collection form: the `iter_mut(write self)` method whose result is the iterator.
    pub iter: Option<DefId>,
    /// The `iter_mut` instance's arguments (the collection's substs).
    pub iter_substs: Vec<TyId>,
    /// The iterator type (the operand's, or `iter_mut`'s result).
    pub iterator: TyId,
}

/// A class object: its class and arguments (Phase 22 C5b).
pub type ClassKey = (DefId, GenericArgs);

/// A method instance: the method and the arguments of the class that declares it.
pub type MethodInstance = (DefId, GenericArgs);

/// Phase 55 §2.3 item 2: one member of an item set.
#[derive(Clone, Debug)]
pub struct ItemMember {
    pub def: DefId,
    /// The declared name (what `c.name` reports).
    pub name: Symbol,
    pub kind: ItemMemberKind,
}

/// What a member's declaration is, as far as `c()` and `c.Type` are concerned
/// (§2.3 items 5-6). A member of any other kind allows neither.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ItemMemberKind {
    /// A `function`: `c` may be called and used as a function value.
    Function,
    /// A `struct`, `class`, `enum` or `distinct` type: `c.Type` is that type.
    Type,
    /// Any other declaration (a `const`, a `global`, ...).
    Other,
}

/// Suspension/I/O effects of one execution stage (Phase 47 section 15.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EffectSet {
    pub may_suspend: bool,
    pub opaque_io: bool,
}

/// Explicit upper bounds for invocation and execution of its returned cold task.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EffectCeiling {
    pub call: EffectSet,
    pub latent: EffectSet,
}

/// Types collected from item declarations.
#[derive(Clone, Default)]
pub struct TypeTables {
    /// Explicit declarations only; an absent ceiling is never an empty effect set.
    pub effect_ceilings: HashMap<DefId, EffectCeiling>,
    /// Canonical core.task.Task definition, when loaded.
    pub task_def: Option<DefId>,
    /// Canonical alloc.string.String, for the alias-safe append contract.
    pub owned_string_type: Option<DefId>,
    /// Canonical alloc.array.Array, whose pointer hides its element loans.
    pub library_array: Option<DefId>,
    /// Logical body outputs; callable signatures return Task<output>.
    pub async_outputs: HashMap<DefId, TyId>,
    pub struct_tys: HashMap<DefId, TyId>,
    pub enum_tys: HashMap<DefId, TyId>,
    pub class_tys: HashMap<DefId, TyId>,
    pub interface_tys: HashMap<DefId, TyId>,
    /// `distinct` type ids and their ABI-equal base types.
    pub distinct_tys: HashMap<DefId, TyId>,
    pub distinct_base: HashMap<DefId, TyId>,
    pub param_tys: HashMap<DefId, TyId>,
    pub field_tys: HashMap<DefId, TyId>,
    pub variant_tys: HashMap<DefId, Vec<TyId>>,
    /// The field names of a structured variant (phase-46 P46.2.u2), in declaration
    /// order and aligned with `variant_tys`. Absent for tuple and fieldless variants.
    pub variant_field_names: HashMap<DefId, Vec<Symbol>>,
    /// Variant `DefId`s per enum, in lexical declaration order (G07 core).
    /// The discriminant of a variant is its position in this vector, matching
    /// the `Def.index` allocated by `resolve::define_enum`.
    pub enum_variants: HashMap<DefId, Vec<DefId>>,
    /// Substituted payload types per generic enum instantiation, keyed by
    /// `(enum def, resolved substs)`: one payload `Vec` per variant in
    /// lexical order (G07 core). Populated by `record_struct_instance`;
    /// layout and codegen fall back to the declared payloads when absent.
    pub enum_payloads: HashMap<InstanceKey, Vec<Vec<TyId>>>,
    /// Explicit integer representation of a **fieldless** enum from
    /// `@repr(iN|uN)` (Phase 46 representation attribute; consumed by Phase 49
    /// §3.2): the backing integer type `i8..i64`/`u8..u64`. When present the
    /// enum is stored as that integer (not the canonical `tag`+payload
    /// aggregate) and is `CLayoutEligible` at the C boundary. Absent for the
    /// default tagged-union representation.
    pub enum_repr: HashMap<DefId, TyId>,
    /// Phase 46 §2 / design §7: an explicit variant discriminant (`A = 3`), by
    /// the variant's `DefId`. Absent for a variant that uses its lexical index.
    /// Only a fieldless variant may carry one (`E4608`); a `@repr` enum's
    /// discriminants must fit the backing integer.
    pub variant_discriminants: HashMap<DefId, i64>,
    /// Substituted field types per generic struct instantiation, keyed by
    /// `(struct def, resolved type and const arguments)`: the field-type mirror of
    /// `enum_payloads`, populated by `record_struct_instance` and re-keyed by
    /// the finish-time canonicalization sweep. `size_align` must lay out the
    /// *concrete* instance fields rather than the declared parametric ones
    /// (G19); falls back to `struct_fields` when absent (inside the generic
    /// definition itself).
    pub struct_instance_fields: HashMap<InstanceKey, Vec<TyId>>,
    /// Position of each `(def, substs, consts)` in the instance registry (CR-ty-11).
    /// A lookup structure only: `struct_instance_index_len` records how long the
    /// registry was when the index was last in step with it, and a mismatch
    /// (the registry was rebuilt elsewhere) triggers a rebuild before the next lookup.
    pub struct_instance_index: HashMap<InstanceKey, usize>,
    pub struct_instance_index_len: usize,
    /// Substituted payload type per enum-pattern sub-pattern, keyed by the
    /// sub-pattern's `NodeId` (G07 core). HIR lowering runs with an
    /// immutable `TyCtx` and cannot substitute generic payloads itself, so
    /// checking records them here (the `method_calls`/`call_targets`
    /// precedent); HIR falls back to the declared payload when absent.
    pub pattern_payload_tys: HashMap<NodeId, TyId>,
    /// The canonical extraction target variant per enum, from exactly one
    /// `@extraction_target` annotation (phase-46 rev 13). A bare conditional
    /// binding over this enum extracts that variant's single payload.
    pub enum_extraction_target: HashMap<DefId, DefId>,
    /// Variants marked `@must_handle` (phase-46 rev 13): `H(T)`, the values a
    /// conditional must acknowledge via an explicit rejection path.
    pub must_handle_variants: HashSet<DefId>,
    /// The extraction variant recorded for a conditional bare-binding pattern
    /// node (phase-46 rev 13), so HIR lowers `HasVariant`/`Payload` for it.
    pub pattern_extraction: HashMap<NodeId, DefId>,
    pub fn_sigs: HashMap<DefId, FnSig>,
    pub fn_param_defs: HashMap<DefId, Vec<DefId>>,
    pub struct_fields: HashMap<DefId, Vec<(Symbol, DefId, TyId)>>,
    /// The attribute names each field declaration carries, by the field's
    /// `DefId` (phase 55 §2.1 item 4: `f.has_attr("name")`). Keyed by the field
    /// rather than by the aggregate so a class's inherited fields - which come
    /// from `class_layout` in base-first order - need no parallel ordering.
    pub field_attrs: HashMap<DefId, Vec<Symbol>>,
    /// Generic parameter defs per struct/enum, in declaration order.
    pub struct_generics: HashMap<DefId, Vec<DefId>>,
    pub enum_generics: HashMap<DefId, Vec<DefId>>,
    /// Phase 54 symbolic-const layer 4: the defs of generic **const**
    /// parameters (`const N: usize`). `struct_generics`/`enum_generics` list all
    /// params in declaration order; this set marks which are const, so an
    /// instantiation's `args.consts` can be paired with their param defs.
    pub const_param_defs: HashSet<DefId>,
    /// Phase 50 I2: generic parameter defs per interface, in declaration order.
    /// Needed to substitute an `implements Interface<Args>` instantiation into
    /// the interface's method signatures during conformance.
    pub interface_generics: HashMap<DefId, Vec<DefId>>,
    /// Type arguments on an interface's `extends` edge.
    pub interface_super_args: HashMap<(DefId, DefId), Vec<TyId>>,
    /// Phase 50 I2: the lowered type arguments of an `implements Interface<Args>`
    /// clause, keyed by `(implementing type, interface)`. Used only for
    /// conformance substitution; dispatch uses the implementer's own methods.
    pub impl_iface_args: HashMap<(DefId, DefId), Vec<TyId>>,
    /// The interface type arguments of a parameter bound, when that bound names
    /// a parameterized interface (`R: ReadAt<E>`). The bound-call path substitutes
    /// them into the contract method signatures, so a generic body carries the
    /// bound arguments rather than the interface parameters (Phase 50 §6.3.3).
    pub param_bound_args: HashMap<(DefId, DefId), Vec<TyId>>,
    /// Methods associated with a type (from `extension`), keyed by `(type, name)`.
    pub methods: HashMap<(DefId, Symbol), DefId>,
    /// Phase 48: extension block declarations (anonymous, possibly generic),
    /// keyed by the block's `DefId` (`DefKind::Extension`).
    pub extensions: HashMap<DefId, ExtensionBlock>,
    /// Phase 48: extension method `DefId` -> its enclosing block `DefId`.
    pub method_extension: HashMap<DefId, DefId>,
    /// Phase 48: methods declared by `extension` blocks, keyed by `(target, name)`
    /// in declaration order. Unlike [`Self::methods`] this can hold several
    /// candidates (receiver-pattern overlap), which the call site ranks.
    pub extension_candidates: HashMap<(DefId, Symbol), Vec<DefId>>,
    /// Phase 48 rev 9: extension functions declared **without a receiver** are
    /// associated functions, called directly on the type as `Type.name(args)`
    /// (type-as-receiver). Membership is the *only* marker that such a call
    /// takes no receiver argument.
    pub static_methods: HashSet<DefId>,
    /// Phase 52 rev 2 (A52-08): a receiver-less method of an `implements` block is an associated
    /// function of its type, called as `Type.name(args)`. Kept apart from `extension_candidates` so
    /// the receiver-dot lookup never sees it. Every such method (and every receiver-less interface
    /// method) is also in `static_methods`.
    pub assoc_functions: HashMap<(DefId, Symbol), DefId>,
    /// Phase 50 I4: an implementing type whose `implements` block has the
    /// receiver at its own declaration parameters (`Wrap<T> implements
    /// I<T>`) -> those parameters, in declaration order. The block's methods
    /// are monomorphized per receiver instantiation exactly like an
    /// `extension<T>` block generic (Phase 48); a concrete receiver
    /// (`Wrap<i32> implements I<i32>`) is absent and stays a single body.
    pub impl_receiver_params: HashMap<DefId, Vec<DefId>>,
    /// Phase 50 I4 (**P50-07-R4**): the compiler-known destructor protocol
    /// (`core.ops.Drop`), recorded by module path in resolve.
    pub destructor_iface: Option<DefId>,
    /// S18 (phase 50 §3.2): the compiler-known equality/ordering protocols
    /// (`core.cmp.Equatable` / `core.cmp.Comparable`), recognized by owning
    /// module path during resolution. Absent in a single-file compilation.
    pub equatable_iface: Option<DefId>,
    /// The canonical core.hash interface and the concrete hasher used by Map.
    pub map_hasher: Option<(DefId, DefId)>,
    pub comparable_iface: Option<DefId>,
    /// Phase 50 I4 (**P50-07-R4**): types implementing the destructor protocol
    /// -> their destructor (`drop`) method. Such a type is `NeedsDrop` and
    /// not `Copyable`, and its destructor is the whole-object drop glue.
    pub destructors: HashMap<DefId, DefId>,
    /// Method overload groups (`function f = overload { … }` in `extension`):
    /// group method `DefId` -> member method `DefId`s (Phase 24).
    pub method_overloads: HashMap<DefId, Vec<DefId>>,
    /// Receiver access of a method, keyed by the method `DefId`.
    pub method_recv_access: HashMap<DefId, Option<Access>>,
    /// Declared access of a value binding (function/method parameter or
    /// `let` binding), keyed by its `DefId` (Phase 24 rev 4, G08). Used to
    /// test overload-candidate access demands against call-site
    /// availability; unknown bindings are simply absent (never excluding).
    pub binding_access: HashMap<DefId, Option<Access>>,
    /// Declared **return access** of a function or method, keyed by its `DefId`
    /// (Phase 41 rev 8): `Read`/`Write` mark the result a *view*, so a caller's
    /// binding acquires no drop obligation. Absent means an ordinary owned
    /// result (`move`/unqualified).
    pub fn_ret_access: HashMap<DefId, Access>,
    /// The field path a method's receiver access is confined to (Phase 41 rev 15):
    /// `write self.velocity` is `[velocity's DefId]`. Absent means the whole receiver.
    /// The MIR lowering extends the loan of a place-returning call with it.
    pub receiver_paths: HashMap<DefId, Vec<DefId>>,
    /// Interface contracts, keyed by interface `DefId`.
    pub interfaces: HashMap<DefId, InterfaceInfo>,
    /// `Type implements I` relations: type `DefId` -> `(interface DefId, span)`.
    pub impls: HashMap<DefId, Vec<(DefId, Span)>>,
    /// Ordered method names of each interface (own methods then super-interfaces).
    pub interface_method_order: HashMap<DefId, Vec<Symbol>>,
    /// Virtual-dispatch slot of an interface method: `(interface, name) -> slot`.
    pub interface_slots: HashMap<(DefId, Symbol), u32>,
    /// Class inheritance: derived class `DefId` -> base class `DefId`.
    pub class_base: HashMap<DefId, DefId>,
    /// Type and const arguments on a derived class's base-class edge.
    pub class_base_args: HashMap<DefId, GenericArgs>,
    /// Virtual dispatch slot per `(class, method name)`.
    pub vtable_slot: HashMap<(DefId, Symbol), u32>,
    /// Number of virtual slots per class.
    pub vtable_size: HashMap<DefId, u32>,
    /// Resolved method per `(class, slot)`: the concrete function that fills
    /// that vtable entry for the class.
    pub vtable_entries: HashMap<(DefId, u32), DefId>,
    /// Phase 22 C5b: the vtable of each class object (non-generic class or generic
    /// instance), keyed by `(class, arguments)`: one entry per slot, the method
    /// instance (`(method, its class arguments)`) that fills it, if any.
    pub class_vtables: HashMap<ClassKey, Vec<Option<MethodInstance>>>,
    /// Phase 22 C5b: the class objects an `is` test on `(class, arguments)` matches
    /// by vtable: every class object that is that class or derives from it.
    pub class_is_candidates: HashMap<ClassKey, Vec<ClassKey>>,
    /// Flattened, base-first field layout per class.
    pub class_layout: HashMap<DefId, Vec<ClassField>>,
    /// Explicit `@align(N)` minimum alignment per struct (design §22).
    pub struct_align: HashMap<DefId, u32>,
    /// Explicit `@align(N)` minimum entry alignment per function item
    /// (Phase 32 §2; A32-12). The backends place the function entry at least
    /// this aligned.
    pub fn_align: HashMap<DefId, u32>,
    /// Functions marked `@fast_math` (design §44).
    pub fast_math: HashSet<DefId>,
    /// Explicit bounded experimental requests, keyed by definition/instance owner.
    pub experimental_dynamic_loop: HashSet<DefId>,
    pub experimental_owner_return_slots: HashSet<DefId>,
    /// Structs marked `@repr(packed)` (no inter-field padding).
    pub struct_packed: HashSet<DefId>,
    /// Structs marked `@repr(public)` (Phase 53 §2.15): the boundary record.
    pub public_records: HashSet<DefId>,
    /// Phase 53 I4a: every bodyful `extern(public)` function with a valid
    /// `@abi`, for the manifest and the descriptor (sections 2.16, 2.17).
    pub public_members: std::collections::BTreeMap<DefId, crate::public_manifest::PublicMember>,
    /// The declared discriminants of every `@repr(public, iN)` enum (Phase 53
    /// §2.15): the only inbound values the boundary thunk accepts.
    pub public_enum_values: HashMap<DefId, Vec<i64>>,
    /// Records marked `@repr(C)` (Phase 49 §2.3). Consumed by the ABI validator
    /// and (later) 49D header generation.
    pub struct_repr_c: HashSet<DefId>,
    /// Records marked `@opaque` (Phase 49 §2.4): known nominal identity, unknown
    /// size/alignment/layout; indirect-only.
    pub struct_opaque: HashSet<DefId>,
    /// `extern(ABI)` function declarations, keyed by the declaration `DefId`
    /// (Phase 49 §2.1). Bodies are absent for imports.
    pub extern_fns: std::collections::BTreeMap<DefId, crate::kind::ExternFn>,
    /// `extern(ABI) let` foreign globals, keyed by the declaration `DefId`
    /// (Phase 49 §2.7). The storage is foreign-owned; codegen emits an external
    /// declaration under the recorded linker symbol.
    pub extern_globals: std::collections::BTreeMap<DefId, crate::kind::ExternGlobal>,
    /// The `DefId`s of `extern(ABI) let` **foreign globals** (Phase 49 §2.7),
    /// collected before body checking so the bind-time `move`-rejection half of
    /// **E4915** can recognize a reference to foreign-owned storage without
    /// depending on item order.
    pub extern_global_defs: HashSet<DefId>,
    /// The calling-convention ABI of each `extern(ABI)` **function** declaration
    /// (Phase 49 §2.6), collected before body checking so a function item used
    /// as a value gets the correct function-pointer type identity.
    pub extern_fn_abis: HashMap<DefId, crate::kind::FunctionAbi>,
    /// Structs marked `@repr(row_major)` (matrix fields stored row-major).
    pub struct_row_major: HashSet<DefId>,
    /// Method `DefId`s that are virtual (declared `virtual` or `override`).
    pub virtual_defs: HashSet<DefId>,
    /// Class methods declared `override`: `(class, method name)`.
    pub override_names: HashSet<(DefId, Symbol)>,
    /// Interface bounds on generic parameters (`<T: I>`): param -> interfaces.
    pub param_bounds: HashMap<DefId, Vec<DefId>>,
    /// Structured attributes attached to a type declaration (Phase 32 rev 2).
    pub type_attrs: HashMap<DefId, Vec<Attribute>>,
    /// Persistent identity from `@type_guid("<uuid>")` (Phase 36).
    pub type_guid: HashMap<DefId, String>,
    /// Types marked `@reflect` (Phase 36; consumed by Phase 38).
    pub reflect: HashSet<DefId>,
    /// Function/method `DefId`s declared `@trusted_access` (Phase 40 §7 rev 9):
    /// the declaration may only be **called** from `trusted` code (**E4009**).
    pub trusted_access_fns: HashSet<DefId>,
    /// Struct `DefId`s declared `@trusted_access` (Phase 40 §7 rev 9): outside
    /// the defining module and outside `trusted`, **constructing** the struct
    /// and **writing** one of its fields are **E4009**; reading stays free.
    pub trusted_access_types: HashSet<DefId>,
    /// Operations on the canonical internally synchronized std.sync map.
    pub concurrent_map_ops: HashMap<DefId, bool>,
    /// `where` clauses of free functions, keyed by the function `DefId`
    /// (Phase 42, Layer A).
    pub where_clauses: HashMap<DefId, PredicateExpr>,
    /// Declared `type predicate`s: `DefId` -> (generic params, formula)
    /// (Phase 42, Layer A).
    pub predicate_decls: HashMap<DefId, (Vec<DefId>, PredicateExpr)>,
    /// Compile-time constants: `DefId` -> type and folded value (Phase 42).
    pub const_tys: HashMap<DefId, TyId>,
    pub const_values: HashMap<DefId, ConstVal>,
    /// Phase 55 §2.3 item 3: the number of members of each `build input` item
    /// set, by the set's `DefId`. Computed before any initializer is folded, so
    /// `items.count` is order-independent.
    pub item_set_counts: HashMap<DefId, i64>,
    /// Phase 55 §2.3 items 2 and 4: the members of each item set, in visit order
    /// (module path, then source order). `.count` is this list's length, and
    /// `for item` visits it in this order.
    pub item_members: HashMap<DefId, Vec<ItemMember>>,
    /// Top-level `let` globals: `DefId` -> storage type and folded initial
    /// value (Phase 45). A global is storage-backed but its initial value is
    /// compile-time, so both are known before codegen.
    pub global_tys: HashMap<DefId, TyId>,
    pub global_values: HashMap<DefId, ConstVal>,
    /// Phase 44 §24: the root package's `@global_allocator` declaration, once
    /// the driver has validated it. `None` keeps the mode's default facade.
    pub global_allocator: Option<DefId>,
    /// Local `static let` bindings: `LocalStaticDefId` -> declared type and
    /// folded initial value (Phase 45). The physical storage identity adds the
    /// enclosing function and its `Substs`, resolved during MIR lowering.
    pub local_static_values: HashMap<DefId, ConstVal>,
    /// `let`/`static let` bindings that begin in the `Uninitialized` state —
    /// no initializer or an `undefined` initializer (Phase 45, E4505). The
    /// key is the binding's `name_span`, which MIR copies onto the local's
    /// `LocalDecl::span`, so the definite-initialization analysis can tell
    /// which locals may be uninitialized without an `Option` on every decl.
    pub uninit_let_spans: HashSet<Span>,
    /// `requires`/`ensures` resource-state contracts of free functions,
    /// keyed by the function's `DefId` (Phase 45, E4507).
    pub contracts: HashMap<DefId, FunctionContract>,
    /// `meta function` bodies for compile-time evaluation (Phase 42, Layer B).
    pub meta_fns: HashMap<DefId, MetaInfo>,
}

/// A function's declared resource-state contract (Phase 45, E4507):
/// the preconditions a caller must prove and the postconditions a successful
/// call establishes.
#[derive(Clone, Debug, Default)]
pub struct FunctionContract {
    pub requires: Vec<ContractPredicate>,
    pub ensures: Vec<ContractPredicate>,
}

/// One resolved resource-state predicate over program storage.
#[derive(Clone, Debug)]
pub struct ContractPredicate {
    /// The storage `DefId` (`DefKind::Global` or `DefKind::Static`).
    pub storage: DefId,
    pub state: LifecycleState,
    /// The declaring clause's span, for E4507 diagnostics.
    pub span: Span,
}

/// A `meta function` available for compile-time evaluation.
#[derive(Clone, Debug)]
pub struct MetaInfo {
    pub params: Vec<DefId>,
    pub param_tys: Vec<TyId>,
    pub ret: TyId,
    pub body: Block,
}

/// One method declared in an interface.
#[derive(Clone, Debug)]
pub struct InterfaceMethod {
    pub def: DefId,
    pub name: Symbol,
    pub sig: FnSig,
    pub has_default: bool,
    pub recv_access: Option<Access>,
    pub span: Span,
}

/// A flattened field of a class object (including inherited base fields).
#[derive(Clone, Debug)]
pub struct ClassField {
    pub name: Symbol,
    pub def: DefId,
    pub ty: TyId,
    /// Byte offset from the start of the object.
    pub offset: u32,
}

/// A declared interface contract.
#[derive(Clone, Debug, Default)]
pub struct InterfaceInfo {
    pub methods: Vec<InterfaceMethod>,
    pub supers: Vec<DefId>,
}

/// The method a dynamically dispatched call targets: the interface method at
/// dispatch `slot` (the interface itself or a super-interface), or the class's
/// vtable entry. `slot` is the same index `interface_method_order` and
/// `vtable_entries` publish to the backends and the access analysis
/// (Phase 23 §5.3.2), so every reader resolves one call to one declaration.
pub fn dynamic_method_def(
    cx: &TyCtx,
    tables: &TypeTables,
    recv_ty: TyId,
    slot: u32,
    interface: bool,
) -> Option<DefId> {
    match cx.kind(cx.resolve(recv_ty)) {
        TyKind::Interface(iface, _) if interface => interface_method_def(tables, *iface, slot),
        TyKind::Class(cdef, _) if !interface => tables.vtable_entries.get(&(*cdef, slot)).copied(),
        _ => None,
    }
}

/// The interface method at dispatch `slot`, searching the interface and its
/// super-interfaces in `interface_method_order`'s order.
pub fn interface_method_def(tables: &TypeTables, iface: DefId, slot: u32) -> Option<DefId> {
    let name = tables
        .interface_method_order
        .get(&iface)?
        .get(slot as usize)?;
    let mut seen: HashSet<DefId> = HashSet::new();
    let mut stack = vec![iface];
    while let Some(def) = stack.pop() {
        if !seen.insert(def) {
            continue;
        }
        if let Some(info) = tables.interfaces.get(&def) {
            if let Some(m) = info.methods.iter().find(|m| m.name == *name) {
                return Some(m.def);
            }
            stack.extend(info.supers.iter().copied());
        }
    }
    None
}

/// An anonymous `extension` block declaration (Phase 48). Its block generics scope
/// over the receiver pattern and every method; `receiver_pattern` lowerers the
/// target type with those generics as `TyKind::Param`.
#[derive(Clone, Debug)]
pub struct ExtensionBlock {
    pub def: DefId,
    pub target_def: DefId,
    /// Block generic parameter `DefId`s, in declaration order.
    pub generics: Vec<DefId>,
    /// The lowered receiver pattern; a block generic appears as `Param(g)`.

    /// Repeated block generics express structural equality (`Pair<T, T>`).
    pub receiver_pattern: TyId,

    /// The pattern's own type arguments, when the pattern names a parameterized

    /// interface (`for Iterator<T>` retains `T`). A concrete implementer's

    /// interface arguments bind the block generics through these (Phase 50

    /// §3.4), which a single `receiver_pattern` type cannot express.
    pub receiver_args: Vec<TyId>,
    /// Extension-level `where` clause (gates the whole block's applicability).
    pub where_clause: Option<PredicateExpr>,
    pub span: Span,
}

/// A concrete instantiation of a generic struct, used for layout/codegen.
#[derive(Clone, Debug)]
pub struct StructInstance {
    pub def: DefId,
    pub substs: Vec<TyId>,
    /// Phase 54 §2.3 item 5: the const arguments, part of the instance's
    /// identity — a `Vec<TyId>` alone cannot distinguish `Fixed<i32, 3>` from
    /// `Fixed<i32, 4>`.
    pub consts: crate::const_generic::ConstSubsts,
    /// Field types with substitutions applied.
    pub fields: Vec<TyId>,
}

/// S18 (phase 50 rev 101): the `core.cmp.Comparable` dispatch of an ordering
/// operator. The lowering calls `compare` once and tests the returned
/// `Ordering` tag: `<` is `Less`, `<=` is `!Greater`, `>` is `Greater` and
/// `>=` is `!Less`, so each operator needs exactly one call and one tag test.
#[derive(Clone, Copy, Debug)]
pub struct OperatorCompare {
    /// The implementer's `compare(read self, read other: Self) -> Ordering`.
    pub compare: DefId,
    /// The `Ordering` type the method returns (the `is` target).
    pub ordering: TyId,
    pub less: DefId,
    pub greater: DefId,
}

#[derive(Clone)]
pub struct CheckResult {
    pub cx: TyCtx,
    pub tables: TypeTables,
    pub types: HashMap<NodeId, TyId>,
    /// Phase 55 §2.1 item 7: the node types of each checked `for field`
    /// iteration, keyed by the field path (outer loop first). A node whose type
    /// differs per field - `v.(f)`, everything derived from it, `f.Type` - is
    /// read from here by HIR, which lowers one expansion per path.
    pub field_types: HashMap<crate::typemap::FieldPath, HashMap<NodeId, TyId>>,
    pub errors: Vec<Diagnostic>,
    /// Concrete substitutions per generic call, keyed by the callee node.
    pub call_substs: HashMap<NodeId, GenericArgs>,
    /// All generic function instances used, as (function def, substitutions).
    pub instances: Vec<(DefId, GenericArgs)>,
    /// All generic struct/enum instances used (for layout and codegen).
    pub struct_instances: Vec<StructInstance>,
    /// Method targets selected for `x.m(args)` calls, keyed by the call node.
    pub method_calls: HashMap<NodeId, DefId>,
    /// The contract/default method named by a dynamic interface, bound or
    /// default call (LSP: signature help and the call hierarchy resolve it),
    /// keyed by the call node.
    pub method_use_defs: HashMap<NodeId, DefId>,
    /// Field accesses resolved by the checker, keyed by the `ExprKind::Field`
    /// node: the field def and the exact name span (LSP F0a).
    pub field_accesses: Vec<resolve::UseSite>,
    /// S18 (phase 50 §3.2): a `==`/`!=` whose operand type conforms to
    /// `core.cmp.Equatable`, keyed by the binary node -> the `equals` method the
    /// lowering calls (the `Ne` form negates the result).
    pub operator_equals: HashMap<NodeId, DefId>,
    /// S18 (phase 50 rev 101): an ordering comparison whose operand type
    /// conforms to `core.cmp.Comparable`, keyed by the binary node: the
    /// `compare` method, its `Ordering` type and the two variants the four
    /// operators are expressed with (`<` is `Less`, `<=` is `!Greater`).
    pub operator_compares: HashMap<NodeId, OperatorCompare>,
    /// Phase 52 (`unknown`): the nodes a value is boxed at, keyed by the node
    /// that carries the value -> the payload type. The lowering wraps each in
    /// `Expr::UnknownBox` (a heap box `{ info, payload }`).
    pub unknown_boxes: HashMap<NodeId, TyId>,
    /// Phase 03 section 5.11 item 6: the annotated `let s: String = <string>` conversions, by the
    /// node of the `string` value -> (the library conversion function, the `String` type). The
    /// lowering wraps each in a call.
    pub string_conversions: HashMap<NodeId, (DefId, TyId)>,
    /// Phase 47 §4.1: the kind each surface `spawn` resolved to, by statement node.
    pub spawn_kinds: HashMap<NodeId, ast::SpawnKind>,
    /// Phase 47 §5: the executor request each `parallel` region resolved to.
    pub parallel_requests: HashMap<NodeId, ast::RegionRequest>,
    /// Phase 47 §35.2: the recognized cancellation-checkpoint call nodes.
    pub cancel_checks: HashSet<NodeId>,
    /// Nodes that are a `Slice<T>.len()` view-length access (Phase 50 §6.3.3);
    /// the lowering turns them into a tuple-field extraction of the view's
    /// length half.
    pub slice_len_nodes: HashSet<NodeId>,
    /// Phase 03 §5.11: nodes that are a `string.len()` (byte length) or
    /// `string.is_empty()` call; the lowering reads the length half of the
    /// `string` value (`is_empty` is the comparison with `0`).
    pub str_len_nodes: HashSet<NodeId>,
    /// Phase 54 §2.8 item 4: nodes that are an `Array<T, N>.len()` access; the
    /// lowering materializes the compile-time constant `N`.
    pub array_len_nodes: HashSet<NodeId>,
    /// `Slice<T>.tail(start)` sub-view nodes (Phase 50 §6.3.2).
    pub slice_tail_nodes: HashSet<NodeId>,
    /// A fixed array passed where a `read` slice is expected, with the slice type
    /// (Phase 52 rev, surface review A1): the lowering takes the full-range view.
    pub array_to_slice: HashMap<NodeId, TyId>,
    /// Nodes that are a **range bound** sub-view (`values[a..b]`, Phase 50
    /// §3.3/§6.3.2); the lowering builds a bounds-checked view from the base.
    pub slice_range_nodes: HashSet<NodeId>,
    /// Phase 50 §3.3: **range endpoint members** (`r.start`/`r.end`), keyed by the
    /// field node: the `{ start, end }` aggregate index to read and the
    /// endpoint's type. The forms differ — `RangeFrom` has only a start,
    /// `RangeTo`/`RangeToInclusive` only an end, `RangeFull` neither — so the
    /// checker records which one was named.
    pub range_fields: HashMap<NodeId, (u32, TyId)>,
    /// Phase 50 P50-I3-R1: the resolved field path of a *projected* value
    /// receiver with explicit type arguments (`self.ptr.cast<U>()`), keyed by the
    /// call node. The parser reads the dotted path as a type receiver, so the
    /// checker resolves the intermediate fields here and the lowering rebuilds
    /// the place from this chain.
    pub value_receiver_fields: HashMap<NodeId, Vec<(DefId, TyId)>>,
    /// Source span of each method use (a call, or a `for` protocol hook), keyed
    /// by the call/statement node. Lets the driver enforce module visibility
    /// (Phase 43 §25) without changing method resolution.
    pub method_use_spans: HashMap<NodeId, Span>,
    /// Overload members selected for `f(args)` calls, keyed by the call node.
    pub call_targets: HashMap<NodeId, DefId>,
    /// The selected member of every overload-group call, free or method,
    /// keyed by the call node (Phase 56 rev 51). `call_targets` remains the
    /// free-call projection the backends read.
    pub overload_calls: HashMap<NodeId, DefId>,
    /// The callee or method-name span of each overload-group call, keyed by the
    /// call node. The source text is the group name, not the member's.
    pub overload_call_spans: HashMap<NodeId, Span>,
    /// Bound method calls `value.m(args)` on a generic parameter, keyed by the
    /// call node: `(param DefId, interface DefId, method name)`.
    pub bound_calls: HashMap<NodeId, (DefId, DefId, Symbol)>,
    /// Phase 52 rev 3 (P52-02): an expression whose value is converted, exactly and implicitly,
    /// to the numeric type recorded here (a lossless widening or a common operand type). The
    /// lowering wraps the node in a `Convert`.
    pub numeric_coercions: HashMap<NodeId, TyId>,
    /// Phase 03 §5.12: the folded value of a static `if` condition (a compile-time constant
    /// `bool`), keyed by the condition's node. The lowering emits only the selected arm.
    pub static_ifs: HashMap<NodeId, bool>,
    /// Phase 33 §13: the facts of the configured target; the lowering folds `target.<fact>`.
    pub target_facts: target_facts::TargetFacts,
    /// The subset of `bound_calls` that has no receiver: `T.name(args)` for a receiver-less
    /// method of the bound interface (Phase 52 rev 2). The lowering passes no receiver.
    pub static_bound_calls: HashSet<NodeId>,
    /// Calls that use an interface default method, keyed by the call node:
    /// `(default method DefId, concrete receiver type, method generic substs)`.
    /// The method substs are empty for a non-generic default method and carry
    /// the inferred method generics (in declaration order) for a generic one
    /// (Phase 48 I1-C); the receiver is the synthetic `Self` substitution.
    pub default_calls: HashMap<NodeId, (DefId, TyId, Vec<TyId>)>,
    /// Dynamically-dispatched (virtual) calls, keyed by the call node -> vtable
    /// slot. Calls whose concrete receiver is known stay static and are absent.
    pub virtual_calls: HashMap<NodeId, u32>,
    /// Interface-value dynamic calls, keyed by the call node -> itable slot.
    pub interface_calls: HashMap<NodeId, u32>,
    /// Phase 41 rev 13 (BLK-3 slice 1): calls to a function that **returns a place**
    /// (`-> write T`, plain `T`) that sit where a place is allowed - the
    /// initializer of a `let write`. HIR wraps each in a place binding.
    pub place_calls: HashSet<NodeId>,
    /// Phase 47 F.2: the contract's parameter accesses of an interface-value
    /// call, aligned with the arguments after the receiver (see
    /// Checker::interface_arg_access).
    pub interface_arg_access: HashMap<NodeId, Vec<Option<Access>>>,
    /// `for...of` over a custom type, keyed by the `for` statement node (the
    /// instance-aware `next` protocol call).
    pub for_protocols: HashMap<NodeId, ForProtocol>,
    /// `for write ... of` over the mutable iteration protocol, keyed by the `for` node.
    pub for_mut_protocols: HashMap<NodeId, MutProtocol>,
    /// `for...in` over a custom type, keyed by the `for` statement node: the
    /// `len(...) -> i32` method and its instance arguments.
    pub for_index_protocols: HashMap<NodeId, (DefId, Vec<TyId>)>,
    /// `is` expressions whose result is known at compile time, keyed by the
    /// expression node (the runtime form is used only for class downcasts).
    pub is_static: HashMap<NodeId, bool>,
    /// `value is Enum.Variant` tests (Phase 03 §5.7, A03-20), keyed by the
    /// expression node: the variant whose tag the lowering tests.
    pub is_variant: HashMap<NodeId, DefId>,
    /// Column vector type of each matrix type (`Matrix(e,r,c)` -> `Vector(e,r)`).
    pub matrix_cols: HashMap<TyId, TyId>,
    /// Explicit `@align(N)` minimum alignment per local binding.
    pub local_align: HashMap<DefId, u32>,
    /// Phase 48 I2: call nodes written `Name.method(receiver, …)` (or
    /// `module.Name.method(receiver, …)`), selecting a named extension without
    /// activating receiver-dot lookup. HIR shifts `args[0]` into the receiver
    /// slot for these.
    pub qualified_extension_calls: HashSet<NodeId>,
    /// Phase 24 rev 23 (A24-04): method calls resolved at UFCS tier 3 to the free function
    /// call recorded in `Resolution::ufcs_rewrites`. HIR lowers the rewrite instead.
    pub ufcs_calls: HashSet<NodeId>,
}

/// True when a type is trivially copyable (never requires a move).
///
/// This is the Phase 09 §5.3 `Copy` classification. CR-ty-07 gives the
/// question a **single owner**: the Phase 36 structural `Copyable` property
/// [`crate::meta::type_copyable_of`], to which this function delegates. The
/// two predicates previously disagreed on a generic instance (`Wrap<i32>`,
/// fixed by reading the substituted fields), on `Slice`, on a closure, on an
/// `extern(ABI)` function pointer and on `@fixed_address`; with one walk they
/// agree by construction (`copy_and_copyable_agree_on_generic_instances`
/// asserts it on generic instances; the `move`/`meta` fixtures pin the
/// closure, `extern(ABI)`, `@fixed_address` and slice answers).
pub fn is_copy(check: &CheckResult, ty: TyId) -> bool {
    crate::meta::type_copyable_of(&check.cx, &check.tables, &check.struct_instances, ty)
}

/// Finds a field of `def` (or an inherited base-class field). Returns the field
/// `DefId` and its declared type (unsubstituted).
pub fn find_field(check: &CheckResult, def: DefId, name: &Symbol) -> Option<(DefId, TyId)> {
    let mut current = Some(def);
    while let Some(d) = current {
        if let Some(fields) = check.tables.struct_fields.get(&d) {
            if let Some((_, fdef, ty)) = fields.iter().find(|(n, _, _)| n == name) {
                return Some((*fdef, *ty));
            }
        }
        current = check.tables.class_base.get(&d).copied();
    }
    None
}

/// Computes the ordered virtual slots of `def` (base-first; overrides reuse the
/// inherited slot, new virtuals append). `depth` guards against inheritance
/// cycles (already reported elsewhere).
pub(crate) fn compute_class_slots(
    class_base: &HashMap<DefId, DefId>,
    methods: &HashMap<DefId, Vec<(Symbol, bool, bool)>>,
    def: DefId,
    memo: &mut HashMap<DefId, Vec<Symbol>>,
    depth: u32,
) -> Vec<Symbol> {
    if let Some(slots) = memo.get(&def) {
        return slots.clone();
    }
    if depth > 64 {
        return Vec::new();
    }
    let mut slots = match class_base.get(&def) {
        Some(base) => compute_class_slots(class_base, methods, *base, memo, depth + 1),
        None => Vec::new(),
    };
    if let Some(list) = methods.get(&def) {
        for (name, is_virtual, is_override) in list {
            if !is_virtual && !is_override {
                continue;
            }
            if !slots.iter().any(|n| n == name) {
                slots.push(name.clone());
            }
        }
    }
    memo.insert(def, slots.clone());
    slots
}

/// Finds a method on `def`, walking the class base chain.
pub fn find_concrete_method(check: &CheckResult, def: DefId, name: &Symbol) -> Option<DefId> {
    find_concrete_method_in(&check.tables, def, name)
}

/// As [`find_concrete_method`], but from the raw parts (usable during codegen).
pub fn find_concrete_method_in(tables: &TypeTables, def: DefId, name: &Symbol) -> Option<DefId> {
    let mut current = Some(def);
    while let Some(d) = current {
        if let Some(&m) = tables.methods.get(&(d, name.clone())) {
            return Some(m);
        }
        current = tables.class_base.get(&d).copied();
    }
    None
}

/// Whether the logical body/frame output is a plain write place (Phase41 P41.3.8).
/// Optional/Slice write views retain value ABI. Async factory results are a separate
/// question, answered by `returns_place`; both use `TaskOutput::is_place`.
pub fn logical_returns_place(cx: &TyCtx, tables: &TypeTables, def: DefId) -> bool {
    crate::logical_output_info(cx, tables, def).is_some_and(|output| output.is_place(cx))
}

/// Whether calling the callable itself returns a place; cold async factories return Tasks.
pub fn returns_place(cx: &TyCtx, tables: &TypeTables, def: DefId) -> bool {
    !tables.async_outputs.contains_key(&def) && logical_returns_place(cx, tables, def)
}

/// Finds the default body for an interface slot, including inherited defaults.
pub fn find_interface_default_in(
    tables: &TypeTables,
    iface: DefId,
    name: &Symbol,
) -> Option<DefId> {
    let mut seen = HashSet::new();
    let mut stack = vec![iface];
    while let Some(current) = stack.pop() {
        if !seen.insert(current) {
            continue;
        }
        if let Some(info) = tables.interfaces.get(&current) {
            if let Some(method) = info.methods.iter().find(|m| &m.name == name) {
                return method.has_default.then_some(method.def);
            }
            stack.extend(info.supers.iter().copied());
        }
    }
    None
}

/// True when `iface` (or any transitive super-interface) declares a method
/// with its own generic parameters. Phase 48 §5.10 / Phase 27 §5.2: such an
/// interface is never object-safe, so no itable/trampoline is representable
/// for it and codegen must skip it.
pub fn interface_declares_generic_method(tables: &TypeTables, iface: DefId) -> bool {
    let mut seen = HashSet::new();
    let mut stack = vec![iface];
    while let Some(def) = stack.pop() {
        if !seen.insert(def) {
            continue;
        }
        if let Some(info) = tables.interfaces.get(&def) {
            if info.methods.iter().any(|m| !m.sig.generics.is_empty()) {
                return true;
            }
            stack.extend(info.supers.iter().copied());
        }
    }
    false
}

/// True when class `sub` is `sup` or derives (transitively) from it.
pub fn is_subclass(tables: &TypeTables, sub: DefId, sup: DefId) -> bool {
    if sub == sup {
        return true;
    }
    let mut current = tables.class_base.get(&sub).copied();
    let mut depth = 0;
    while let Some(d) = current {
        if d == sup {
            return true;
        }
        depth += 1;
        if depth > 64 {
            break;
        }
        current = tables.class_base.get(&d).copied();
    }
    false
}

/// Registers a concrete generic struct/enum instantiation for layout and
/// codegen — the registry both backends name aggregates by. `ty` is
/// canonicalized first so an instance reached through an inference variable
/// dedups with the same concrete instantiation reached through a fully concrete
/// path (Phase 22 rev 2, G05); canonicalization is idempotent, so later calls
/// are cheap.
///
/// The checker calls this while it walks node types; a phase that mints
/// substituted types later (MIR lowering, which monomorphizes a generic body's
/// nested calls) reaches the same registry through [`register_new_instances`].
/// The identity of a struct/enum/class instance in the registry.
pub type InstanceKey = (DefId, Vec<TyId>, crate::const_generic::ConstSubsts);

/// Marks the instance index out of step with the registry, so the next lookup
/// rebuilds it (used after the registry is rebuilt wholesale).
pub fn invalidate_instance_index(tables: &mut TypeTables) {
    tables.struct_instance_index.clear();
    tables.struct_instance_index_len = usize::MAX;
}

/// The position of the instance `(def, substs, consts)` in `instances`, or
/// `None` (CR-ty-11: a hash lookup instead of a linear scan per registration).
fn find_instance(
    tables: &mut TypeTables,
    instances: &[StructInstance],
    def: DefId,
    substs: &[TyId],
    consts: &crate::const_generic::ConstSubsts,
) -> Option<usize> {
    if tables.struct_instance_index_len != instances.len() {
        tables.struct_instance_index.clear();
        for (position, instance) in instances.iter().enumerate() {
            tables
                .struct_instance_index
                .entry((
                    instance.def,
                    instance.substs.clone(),
                    instance.consts.clone(),
                ))
                .or_insert(position);
        }
        tables.struct_instance_index_len = instances.len();
    }
    tables
        .struct_instance_index
        .get(&(def, substs.to_vec(), consts.clone()))
        .copied()
}

/// Appends `instance` to the registry, keeping the index in step.
fn push_instance(
    tables: &mut TypeTables,
    instances: &mut Vec<StructInstance>,
    instance: StructInstance,
) {
    let in_step = tables.struct_instance_index_len == instances.len();
    let position = instances.len();
    let key = (
        instance.def,
        instance.substs.clone(),
        instance.consts.clone(),
    );
    instances.push(instance);
    if in_step {
        tables.struct_instance_index.entry(key).or_insert(position);
        tables.struct_instance_index_len = instances.len();
    }
}

pub fn push_struct_instance(
    cx: &mut TyCtx,
    tables: &mut TypeTables,
    instances: &mut Vec<StructInstance>,
    def: DefId,
    ty: TyId,
) {
    let resolved = canonicalize_type(cx, ty);
    let substs = match cx.kind(resolved).clone() {
        TyKind::Struct(_, substs) | TyKind::Enum(_, substs) | TyKind::Class(_, substs) => substs,
        _ => return,
    };
    if substs.types().is_empty() && substs.consts.is_empty() {
        return;
    }
    // A generic declaration's field type such as `Pair<Box<T>, i32>` must not be
    // registered while `T` is still a parameter: the outer substitution vector
    // can pass a top-level concreteness test, but the nested `Box<T>` has no
    // instantiation, so the C backend errors (E0701) while LLVM silently emits a
    // mis-laid-out type. `crate::layout::is_concrete` is the one definition the
    // checker and both backends' metadata collectors share (Phase 22 rev 4).
    // CR-ty-08: this used to *also* require every top-level argument to be in a
    // hand-written whitelist (`Bool|Int|…|Interface|Tuple`), so a concrete
    // argument outside it (`Ptr<T>`, `NonNull<T>`, `Pinned<T>`, `Slice<T>`,
    // `Distinct`, `Range*`, …) left the instance named at the use site but never
    // registered or emitted: the C backend reported **E0702** (undeclared
    // `tn_sN`) and LLVM **E0803** (invalid `undef`). `is_concrete` alone is the
    // canonical predicate the checker and both backends share (ENG-2.4).
    let concrete = substs
        .types()
        .iter()
        .all(|t| crate::layout::is_concrete(cx, *t));
    if !concrete {
        return;
    }
    // Phase 54 §2.3 item 5: the const arguments are part of the instance's
    // identity; capture them before `substs` is narrowed to the type list.
    let consts = substs.consts.clone();
    // Phase 54 symbolic-const layer 4c: an instance whose const argument is
    // symbolic (`Buf<N>` inside a generic body) is not concrete — monomorphization
    // specializes it — so it is not registered or emitted.
    if consts
        .iter()
        .any(|t| crate::const_generic::as_value(t).is_none())
    {
        return;
    }
    let substs: Vec<TyId> = substs.types().iter().map(|t| cx.resolve(*t)).collect();
    if matches!(cx.kind(resolved).clone(), TyKind::Class(..)) {
        push_class_instance(cx, tables, instances, def, substs, consts);
        return;
    }
    // A struct instance can be registered early, from a *signature-only* mention
    // of the type (e.g. `function f(): Weak<i32>`), before its substituted
    // fields are consulted. Such an entry is fieldless; a later registration
    // that carries the fields must fill it in rather than be rejected as a
    // duplicate, because codegen names the aggregate by its index in this
    // registry. An enum instance carries no fields by design (its payloads live
    // in `enum_payloads`), so it keeps the early return.
    let is_enum = matches!(cx.kind(resolved).clone(), TyKind::Enum(..));
    let found = find_instance(tables, instances, def, &substs, &consts);
    let duplicate = found.is_some();
    if let Some(existing) = found.map(|position| &instances[position]) {
        if is_enum {
            // An enum instance can also be registered *before* its declaration
            // has been processed (a signature mention earlier in the module than
            // the enum). Its entry carries no fields by design, so the payloads
            // are the only record of the instantiation: fill them in below
            // rather than returning, or codegen sees the declaration's
            // parameters (**E0701**).
            if tables
                .enum_payloads
                .contains_key(&(def, substs.clone(), consts.clone()))
            {
                return;
            }
        } else if !existing.fields.is_empty() {
            return;
        }
    }
    let generics = tables
        .struct_generics
        .get(&def)
        .or_else(|| tables.enum_generics.get(&def))
        .cloned()
        .unwrap_or_default();
    let map: HashMap<DefId, TyId> = generics
        .iter()
        .filter(|g| !tables.const_param_defs.contains(*g))
        .cloned()
        .zip(substs.iter().cloned())
        .collect();
    // Phase 54 symbolic-const layer 4: pair the declaration's const parameters
    // (in order) with the instantiation's const arguments, so a field or payload
    // type that names one (`[T; N]`, `Buf<N>`) substitutes to a concrete term.
    let const_map: HashMap<u32, crate::const_generic::ConstTerm> = generics
        .iter()
        .filter(|g| tables.const_param_defs.contains(*g))
        .cloned()
        .zip(consts.iter().cloned())
        .map(|(def, term)| (def.0, term))
        .collect();
    // Generic enums record their substituted per-variant payloads for layout and
    // codegen (G07 core); structs record field types below.
    if is_enum {
        if let Some(variants) = tables.enum_variants.get(&def).cloned() {
            let payloads: Vec<Vec<TyId>> = variants
                .iter()
                .map(|v| {
                    tables
                        .variant_tys
                        .get(v)
                        .map(|tys| {
                            tys.iter()
                                .map(|t| {
                                    let t = substitute_type_consts(cx, *t, &map, &const_map);
                                    crate::cx::materialize_type_consts(cx, tables, t)
                                })
                                .collect()
                        })
                        .unwrap_or_default()
                })
                .collect();
            tables
                .enum_payloads
                .insert((def, substs.clone(), consts.clone()), payloads.clone());
            // Enums share the `struct_instances` registry with structs (the entry
            // carries no fields; payloads live in `enum_payloads`). Push before
            // recursing so a self-referential payload terminates at the dedup check
            // above.
            if !duplicate {
                push_instance(
                    tables,
                    instances,
                    StructInstance {
                        def,
                        substs,
                        consts: consts.clone(),
                        fields: Vec::new(),
                    },
                );
            }
            // Close the registry under payload substitution: a nested generic
            // payload type must have its own instance (Phase 22 §5.1).
            for row in &payloads {
                for ty in row {
                    record_instance(cx, tables, instances, *ty);
                }
            }
        } else {
            if !duplicate {
                push_instance(
                    tables,
                    instances,
                    StructInstance {
                        def,
                        substs,
                        consts: consts.clone(),
                        fields: Vec::new(),
                    },
                );
            }
        }
        return;
    }
    let fields: Vec<TyId> = tables
        .struct_fields
        .get(&def)
        .map(|fields| {
            fields
                .iter()
                .map(|(_, _, t)| {
                    let t = substitute_type_consts(cx, *t, &map, &const_map);
                    crate::cx::materialize_type_consts(cx, tables, t)
                })
                .collect()
        })
        .unwrap_or_default();
    // The layout-facing concrete field mirror (G19): `size_align` lays out the
    // substituted fields, not the declared parametric ones. Push the instance
    // before recursing so a self-referential field terminates at the dedup check
    // above.
    tables
        .struct_instance_fields
        .insert((def, substs.clone(), consts.clone()), fields.clone());
    match find_instance(tables, instances, def, &substs, &consts) {
        Some(position) => instances[position].fields = fields.clone(),
        None => push_instance(
            tables,
            instances,
            StructInstance {
                def,
                substs,
                consts: consts.clone(),
                fields: fields.clone(),
            },
        ),
    }
    // Close the registry under field substitution (Phase 22 §5.1): a nested
    // generic field type such as `Inner<string>` must have its own instance, or
    // layout falls back to the parametric fields and the emitted aggregate names
    // an unregistered type (G19/G20).
    for field in &fields {
        record_instance(cx, tables, instances, *field);
    }
}

/// Registers a generic class instance (phase 22 P22.2.c2, C1) into the same
/// registry as the structs. Its `fields` are the flattened, base-first field
/// types of `class_layout` with the declaration's parameters substituted, so
/// `layout::class_instance_layout` can pair them with names and defs. A
/// generic base (C5) is not registered. A class whose `class_layout` is not
/// computed yet is skipped here; the closure at the end of checking registers it.
fn push_class_instance(
    cx: &mut TyCtx,
    tables: &mut TypeTables,
    instances: &mut Vec<StructInstance>,
    def: DefId,
    substs: Vec<TyId>,
    consts: crate::const_generic::ConstSubsts,
) {
    if find_instance(tables, instances, def, &substs, &consts).is_some() {
        return;
    }
    let Some(flat) = tables.class_layout.get(&def).cloned() else {
        return;
    };
    let generics = tables
        .struct_generics
        .get(&def)
        .cloned()
        .unwrap_or_default();
    let map: HashMap<DefId, TyId> = generics
        .iter()
        .filter(|g| !tables.const_param_defs.contains(*g))
        .cloned()
        .zip(substs.iter().cloned())
        .collect();
    let const_map: HashMap<u32, crate::const_generic::ConstTerm> = generics
        .iter()
        .filter(|g| tables.const_param_defs.contains(*g))
        .cloned()
        .zip(consts.iter().cloned())
        .map(|(def, term)| (def.0, term))
        .collect();
    let fields: Vec<TyId> = flat
        .iter()
        .map(|field| {
            let t = substitute_type_consts(cx, field.ty, &map, &const_map);
            crate::cx::materialize_type_consts(cx, tables, t)
        })
        .collect();
    // Push before recursing so a self-referential field (`next: Node<T>?`) ends
    // at the dedup check above.
    push_instance(
        tables,
        instances,
        StructInstance {
            def,
            substs: substs.clone(),
            consts: consts.clone(),
            fields: fields.clone(),
        },
    );
    for field in &fields {
        record_instance(cx, tables, instances, *field);
    }
    // Phase 22 C5a: the base instance (`extends B<U>` with `U` substituted) is a
    // registered instance too, so its struct and methods exist for upcasts.
    if let Some(base) = tables.class_base.get(&def).copied() {
        let args = GenericArgs {
            types: substs,
            consts,
        };
        let base_args = base_instance_args(cx, tables, def, &args);
        let base_ty = cx.mk(TyKind::Class(base, base_args));
        record_instance(cx, tables, instances, base_ty);
    }
}

/// Records the concrete generic struct/enum instance of a type, if any. The
/// fixpoint closure of instance collection (Phase 22 §5.1): every reachable
/// generic use gets a concrete instance, so the closure looks through the
/// wrappers an instance can hide behind — a pointer, view, optional, or
/// fixed-array element, a `Result` payload (the `Result<usize,
/// ReadAtExactError<E>>` return type of a completion algorithm), or a tuple
/// element — or codegen names an unregistered instance (G19/G20).
pub fn record_instance(
    cx: &mut TyCtx,
    tables: &mut TypeTables,
    instances: &mut Vec<StructInstance>,
    ty: TyId,
) {
    let resolved = cx.resolve(ty);
    match cx.kind(resolved).clone() {
        TyKind::Struct(def, _) | TyKind::Enum(def, _) | TyKind::Class(def, _) => {
            push_struct_instance(cx, tables, instances, def, resolved);
        }
        TyKind::Ptr(inner)
        | TyKind::NonNull(inner)
        | TyKind::Pinned(inner)
        | TyKind::AlignedPtr(inner, _)
        | TyKind::Slice(inner)
        | TyKind::OwnedSlice(inner)
        | TyKind::Optional(inner) => record_instance(cx, tables, instances, inner),
        TyKind::Array(inner, _) => record_instance(cx, tables, instances, inner),
        TyKind::Result(ok, err) => {
            record_instance(cx, tables, instances, ok);
            record_instance(cx, tables, instances, err);
        }
        TyKind::Tuple(elems) => {
            for elem in elems {
                record_instance(cx, tables, instances, elem);
            }
        }
        _ => {}
    }
}

/// Runs [`record_instance`] over the types interned at or after `start`
/// (types minted while registering are visited too), returning how many
/// registrations were added. A phase that mints substituted types after the
/// checker's registry pass — MIR lowering, which monomorphizes a generic body's
/// nested calls — calls this so the registry the backends name aggregates by
/// stays complete.
pub fn register_new_instances(
    cx: &mut TyCtx,
    tables: &mut TypeTables,
    instances: &mut Vec<StructInstance>,
    start: usize,
) -> usize {
    let before = instances.len();
    let mut index = start;
    while index < cx.type_count() {
        let ty = cx.type_at(index);
        record_instance(cx, tables, instances, ty);
        index += 1;
    }
    instances.len() - before
}

/// The source name of a **primitive scalar** builtin type, for the seeded
/// `BuiltinType` def the v1 protocol implementers are declared on
/// (Phase 50 §3.5). `None` for every non-scalar kind.
pub fn builtin_type_name(kind: &TyKind) -> Option<&'static str> {
    Some(match kind {
        TyKind::Bool => "bool",
        TyKind::Char => "char",
        TyKind::Int(t) => match t {
            IntTy::I8 => "i8",
            IntTy::I16 => "i16",
            IntTy::I32 => "i32",
            IntTy::I64 => "i64",
            IntTy::Isize => "isize",
        },
        TyKind::Uint(t) => match t {
            UintTy::U8 => "u8",
            UintTy::U16 => "u16",
            UintTy::U32 => "u32",
            UintTy::U64 => "u64",
            UintTy::Usize => "usize",
        },
        TyKind::Float(t) => match t {
            FloatTy::F32 => "f32",
            FloatTy::F64 => "f64",
        },
        TyKind::Str => "string",
        _ => return None,
    })
}

/// The seeded `BuiltinType` def for a primitive scalar kind, if the resolver
/// allocated one (it does for every prelude builtin type name). Method lookup
/// and bound-call resolution use it so a primitive receiver resolves its
/// `implements` methods exactly like a nominal receiver
/// (Phase 50 §3.2/§3.5).
pub fn builtin_type_def(defs: &DefTable, kind: &TyKind) -> Option<DefId> {
    let name = builtin_type_name(kind)?;
    defs.iter()
        .find(|d| d.kind == DefKind::BuiltinType && d.name.as_ref() == name)
        .map(|d| d.id)
}

/// `iface` and every interface it transitively extends, in discovery order.
///
/// An itable is emitted for each of them wherever a type is registered against
/// the sub-interface, since a value of the sub-interface is usable where a
/// super-interface is expected (the same contract refinement that
/// `implements_interface` applies).
pub fn interface_closure(tables: &TypeTables, iface: DefId) -> Vec<DefId> {
    let mut out = vec![iface];
    let mut index = 0;
    while index < out.len() {
        let current = out[index];
        index += 1;
        if let Some(info) = tables.interfaces.get(&current) {
            for sup in &info.supers {
                if !out.contains(sup) {
                    out.push(*sup);
                }
            }
        }
    }
    out
}

/// True when type `def` (or a class ancestor) nominally implements `idef`.
pub fn implements_interface(tables: &TypeTables, def: DefId, idef: DefId) -> bool {
    // Contract refinement (the design's interface `extends`): a type that
    // implements `Persistable` satisfies the whole contract, so it also
    // implements the super-interfaces of `Persistable`.
    fn extends_interface(tables: &TypeTables, iface: DefId, target: DefId, depth: u32) -> bool {
        if iface == target {
            return true;
        }
        if depth > 64 {
            return false;
        }
        let Some(info) = tables.interfaces.get(&iface) else {
            return false;
        };
        info.supers
            .iter()
            .any(|sup| extends_interface(tables, *sup, target, depth + 1))
    }
    let mut current = Some(def);
    let mut depth = 0;
    while let Some(d) = current {
        if let Some(ifaces) = tables.impls.get(&d) {
            if ifaces
                .iter()
                .any(|(i, _)| extends_interface(tables, *i, idef, 0))
            {
                return true;
            }
        }
        depth += 1;
        if depth > 64 {
            break;
        }
        current = tables.class_base.get(&d).copied();
    }
    false
}

/// Phase 22 C5b: the arguments of the base instance that class `cur` at `args`
/// extends: its `class_base_args` with `cur`'s parameters substituted by `args`
/// (the same pairing `push_class_instance` uses for the base instance).
pub(crate) fn base_instance_args(
    cx: &mut TyCtx,
    tables: &TypeTables,
    cur: DefId,
    args: &GenericArgs,
) -> GenericArgs {
    let generics = tables
        .struct_generics
        .get(&cur)
        .cloned()
        .unwrap_or_default();
    let map: HashMap<DefId, TyId> = generics
        .iter()
        .filter(|g| !tables.const_param_defs.contains(*g))
        .cloned()
        .zip(args.types.iter().cloned())
        .collect();
    let const_map: HashMap<u32, crate::const_generic::ConstTerm> = generics
        .iter()
        .filter(|g| tables.const_param_defs.contains(*g))
        .cloned()
        .zip(args.consts.iter().cloned())
        .map(|(def, term)| (def.0, term))
        .collect();
    let base_args = tables
        .class_base_args
        .get(&cur)
        .cloned()
        .unwrap_or_default();
    let types: Vec<TyId> = base_args
        .types
        .into_iter()
        .map(|arg| {
            let t = substitute_type_consts(cx, arg, &map, &const_map);
            crate::cx::materialize_type_consts(cx, tables, t)
        })
        .collect();
    let consts = crate::const_generic::ConstSubsts::new(
        base_args
            .consts
            .iter()
            .map(|term| crate::cx::substitute_const_term(cx, term, &map, &const_map))
            .collect(),
    );
    GenericArgs { types, consts }
}

/// Phase 22 C5b: the method that fills `slot` of the class object `(def, args)`
/// and the arguments of the class that declares it. The declaring class is the
/// nearest base (from `def`) that declares the method, so its arguments are the
/// base-chain substitution of `args` (a base may be a generic instance, C5a).
pub fn vtable_entry_instance(
    cx: &mut TyCtx,
    tables: &TypeTables,
    def: DefId,
    args: &GenericArgs,
    slot: u32,
) -> Option<MethodInstance> {
    let method = *tables.vtable_entries.get(&(def, slot))?;
    let owner = tables
        .methods
        .iter()
        .find(|(_, m)| **m == method)
        .map(|((class, _), _)| *class)?;
    let mut current = def;
    let mut current_args = args.clone();
    for _ in 0..=64 {
        if current == owner {
            return Some((method, current_args));
        }
        let base_args = base_instance_args(cx, tables, current, &current_args);
        current = *tables.class_base.get(&current)?;
        current_args = base_args;
    }
    None
}

/// Phase 22 C5b: every class object the program has: each non-generic class and
/// each registered generic class instance, with its arguments resolved.
pub fn class_object_keys(
    tables: &TypeTables,
    cx: &TyCtx,
    instances: &[StructInstance],
) -> Vec<ClassKey> {
    let mut keys: Vec<ClassKey> = Vec::new();
    let mut plain: Vec<DefId> = tables
        .class_layout
        .keys()
        .copied()
        .filter(|d| tables.struct_generics.get(d).is_none_or(|g| g.is_empty()))
        .collect();
    plain.sort_by_key(|d| d.0);
    keys.extend(
        plain
            .into_iter()
            .map(|d| (d, GenericArgs::types_only(Vec::new()))),
    );
    for inst in instances {
        if !tables.class_layout.contains_key(&inst.def)
            || (inst.substs.is_empty() && inst.consts.is_empty())
        {
            continue;
        }
        let args = GenericArgs {
            types: inst.substs.iter().map(|t| cx.resolve(*t)).collect(),
            consts: inst.consts.clone(),
        };
        if !args.types.iter().all(|t| crate::is_concrete(cx, *t)) {
            continue;
        }
        if !keys.iter().any(|(d, a)| *d == inst.def && *a == args) {
            keys.push((inst.def, args));
        }
    }
    keys
}

/// Phase 22 C5b: the vtable of every class object (see [`class_object_keys`]),
/// with the method instance behind each slot.
pub fn class_vtable_plan(
    cx: &mut TyCtx,
    tables: &TypeTables,
    instances: &[StructInstance],
) -> HashMap<ClassKey, Vec<Option<MethodInstance>>> {
    let mut plan = HashMap::new();
    for (def, args) in class_object_keys(tables, cx, instances) {
        let size = tables.vtable_size.get(&def).copied().unwrap_or(0);
        let entries: Vec<Option<MethodInstance>> = (0..size)
            .map(|slot| vtable_entry_instance(cx, tables, def, &args, slot))
            .collect();
        plan.insert((def, args), entries);
    }
    plan
}

/// Phase 22 C5b: the class objects an `is` test on each class object matches:
/// the object is that class or derives from it, with the base arguments
/// substituted (`D extends B<i32>` is a `B<i32>`, not a `B<i64>`).
pub fn class_is_candidate_plan(
    cx: &mut TyCtx,
    tables: &TypeTables,
    keys: &[(DefId, GenericArgs)],
) -> HashMap<ClassKey, Vec<ClassKey>> {
    let mut plan = HashMap::new();
    for target in keys {
        let mut found = Vec::new();
        for candidate in keys {
            let mut current = candidate.clone();
            for _ in 0..=64 {
                if current == *target {
                    found.push(candidate.clone());
                    break;
                }
                let Some(base) = tables.class_base.get(&current.0).copied() else {
                    break;
                };
                let base_args = base_instance_args(cx, tables, current.0, &current.1);
                current = (base, base_args);
            }
        }
        found.sort_by_key(|(d, a)| (d.0, a.types.iter().map(|t| t.0).collect::<Vec<_>>()));
        plan.insert(target.clone(), found);
    }
    plan
}
