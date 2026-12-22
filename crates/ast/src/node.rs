//! AST node definitions (pure move from `lib.rs`).

use span::Span;
use symbol::Symbol;

/// Identifies an AST node (assigned by the parser).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct NodeId(pub u32);

/// Access intent on a binding or parameter. `None` means "unspecified" and is
/// resolved later (plain bindings own; `if let`/`for...of`/`while let` default
/// to `read`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Access {
    Read,
    Write,
    Move,
}

/// Storage constraint on a binding (`managed`, `static`). Not a type.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StorageIntent {
    Managed,
    /// `static let NAME = init;` — program storage with lexical visibility
    /// (Phase 45). It changes storage duration only; never mutability, type
    /// semantics, or `@fixed_address`.
    Static,
}

// ---------------------------------------------------------------------------
// Items
// ---------------------------------------------------------------------------

/// Phase 47 §5 (increment E): the parallel-storage modifier of a `let`.
#[derive(Clone, Debug)]
pub enum ParallelLet {
    /// `let local x = e;` — one private instance per participating execution
    /// slot of the enclosing `parallel` region (not thread-local storage).
    Local,
    /// `let reduce acc = e with <combine>;` — an accumulator for the parallel
    /// regions that follow it, combined with the declared operator.
    Reduce { combine: CombineOp },
}

/// The combine operator of a `let reduce` (Phase 47 §21).
#[derive(Clone, Debug)]
pub enum CombineOp {
    /// A builtin combine (`saturating_add`, `saturating_sub`, `min`, `max`).
    Named { name: Symbol, span: Span },
    /// A bitwise combine (`&`, `|`, `^`).
    Binary { op: BinOp, span: Span },
}

/// Phase 47 §5: a `parallel` region's executor request, resolved by the checker from
/// the `parallel (…)` option list to the values a *static capacity* admits. `workers`
/// is the desired maximum number of participating execution slots — a hint unless
/// `require` forbids degradation — `grainsize` is the `parallel for` chunk size (§17),
/// and `require` asserts that the request must not be degraded. A request that cannot
/// be honored is **E4713**, not a silently inert one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RegionRequest {
    pub workers: Option<u32>,
    pub grainsize: Option<u32>,
    pub require: bool,
}

/// Phase 47 §5: a `parallel` region's executor request — its `parallel (…)` option
/// list. `workers` is a *desired maximum* number of participating execution slots
/// (never an instruction to create N OS threads), `require` forbids deliberate
/// degradation to an executor that cannot provide the requested capability,
/// `grainsize` is the `parallel for` chunk size (§17), and `on` chooses an executor.
/// A request is a static capacity, so the values are checked as compile-time
/// constants where the shape allows it.
#[derive(Clone, Debug, Default)]
pub struct ParallelOptions {
    pub workers: Option<Box<Expr>>,
    pub require: Option<Box<Expr>>,
    pub grainsize: Option<Box<Expr>>,
    pub on: Option<Box<Expr>>,
}

/// Which structured execution scope a surface `spawn` resolved to (Phase 47 §4.1).
/// One keyword at the surface, two distinct constructs: an `AsyncSpawn` is a
/// suspensible child task of a `concurrent`, and a `ParallelSpawn` is a non-suspensible
/// CPU DAG work item owned by the enclosing `parallel` region.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SpawnKind {
    /// Resolved by an enclosing `concurrent`.
    Async,
    /// Resolved by an enclosing `parallel` region.
    Parallel,
}

/// A combine operator normalized to the operations the language actually has
/// (Phase 47 §21.1): the set whose real runtime semantics are pure and
/// associative. `wrapping_add`/`wrapping_mul` (whose real semantics are modular),
/// `saturating_add`/`saturating_sub`, `min`/`max` and the bitwise operators
/// qualify. Trapping/checked arithmetic does not, and a floating-point combine
/// needs the explicit relaxed policy of design §22 (deferred), so neither is in
/// this set.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReduceCombine {
    SaturatingAdd,
    SaturatingSub,
    /// `wrapping_add` — design §21.1's first named combine, and the one §21's
    /// canonical `let reduce total: u64 = 0 with wrapping_add;` writes. Modular
    /// addition is associative under its real runtime semantics, which is what
    /// the row requires.
    WrappingAdd,
    /// `wrapping_mul` — the other modular combine §21.1 names.
    WrappingMul,
    Min,
    Max,
    Bit(BinOp),
}

impl ReduceCombine {
    /// The compound-assignment operator that expresses this combine as an
    /// update (`acc += v`). `min`/`max` have none, so they take the explicit
    /// `acc = min(acc, term)` form.
    pub fn compound(self) -> Option<BinOp> {
        match self {
            ReduceCombine::SaturatingAdd => Some(BinOp::Add),
            ReduceCombine::SaturatingSub => Some(BinOp::Sub),
            // Both additions take `acc += term`: the written operator is sugar for
            // the *declared* combine, which the lowering applies.
            ReduceCombine::WrappingAdd => Some(BinOp::Add),
            ReduceCombine::WrappingMul => Some(BinOp::Mul),
            ReduceCombine::Min | ReduceCombine::Max => None,
            ReduceCombine::Bit(op) => Some(op),
        }
    }

    /// The builtin name of a function-style combine (`acc = min(acc, term)`).
    pub fn builtin(self) -> Option<&'static str> {
        match self {
            ReduceCombine::SaturatingAdd => Some("saturating_add"),
            ReduceCombine::SaturatingSub => Some("saturating_sub"),
            ReduceCombine::WrappingAdd => Some("wrapping_add"),
            ReduceCombine::WrappingMul => Some("wrapping_mul"),
            ReduceCombine::Min => Some("min"),
            ReduceCombine::Max => Some("max"),
            ReduceCombine::Bit(_) => None,
        }
    }

    /// The operator of a bitwise combine.
    pub fn bit(self) -> Option<BinOp> {
        match self {
            ReduceCombine::Bit(op) => Some(op),
            _ => None,
        }
    }
}

impl CombineOp {
    /// The normalized combine, or `None` when the written operator is not one of
    /// the legal combine operators (the checker reports E4709).
    pub fn combine(&self) -> Option<ReduceCombine> {
        match self {
            CombineOp::Named { name, .. } => match name.as_ref() {
                "saturating_add" => Some(ReduceCombine::SaturatingAdd),
                "saturating_sub" => Some(ReduceCombine::SaturatingSub),
                "wrapping_add" => Some(ReduceCombine::WrappingAdd),
                "wrapping_mul" => Some(ReduceCombine::WrappingMul),
                "min" => Some(ReduceCombine::Min),
                "max" => Some(ReduceCombine::Max),
                _ => None,
            },
            CombineOp::Binary { op, .. } => match op {
                BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor => Some(ReduceCombine::Bit(*op)),
                _ => None,
            },
        }
    }

    /// The span of the written operator.
    pub fn span(&self) -> Span {
        match self {
            CombineOp::Named { span, .. } | CombineOp::Binary { span, .. } => *span,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Crate {
    pub items: Vec<Item>,
}

#[derive(Clone, Debug)]
pub enum Item {
    Struct(StructDecl),
    Enum(EnumDecl),
    Fn(FnDecl),
    Class(ClassDecl),
    Interface(InterfaceDecl),
    Distinct(DistinctDecl),
    Extend(ExtendBlock),
    Implements(ImplementsDecl),
    Overload(OverloadDecl),
    /// `type predicate Name<T> = <formula>;` (Phase 42, Layer A).
    TypePredicate(TypePredicateDecl),
    /// `type Name = Type;` (Phase 03 rev 31): another name for a type.
    TypeAlias(TypeAliasDecl),
    /// `const NAME: T = <expr>;` — a compile-time constant (Phase 42, Layer B).
    Const(ConstDecl),
    /// `let NAME: T = <expr>;` at module top level — a global (program storage,
    /// Phase 45).
    Global(GlobalDecl),
    /// `build input NAME = <capability>;` (Phase 42, Layer C).
    BuildInput(BuildInputDecl),
    /// `build generator NAME(inputs) { <generated items> }` (Phase 42, Layer C).
    BuildGenerator(BuildGeneratorDecl),
    /// `import a.b.c;` / `import a.b.c as x;` (Phase 43).
    Import(ImportDecl),
    /// `import c "header.h" as name;` — an integrated C import requesting a
    /// Layer C generated namespace (Phase 49 §7.1, 49C).
    CImport(CImportDecl),
    /// A top-level `export` wrapper around an item declaration (Phase 43).
    Export(ExportDecl),
    /// A top-level `internal` wrapper around an item declaration (Phase 44).
    Internal(InternalDecl),
    /// `when (pred) { items } else when (pred) { items } else { items }` at item
    /// position (Phase 55 §2.2, I2).
    ItemWhen(ItemWhenDecl),
    /// `for type NAME of DOMAIN { items }` at item position (Phase 55 §2.2, I2).
    ForType(ItemForTypeDecl),
}

impl Item {
    /// The item's source span (CR-ast-04). Every declaration already carries
    /// one; this is the canonical accessor, so a consumer never has to grow a
    /// 20-arm `match` of its own (and never silently drops a new item kind).
    pub fn span(&self) -> Span {
        match self {
            Item::Struct(decl) => decl.span,
            Item::Enum(decl) => decl.span,
            Item::Fn(decl) => decl.span,
            Item::Class(decl) => decl.span,
            Item::Interface(decl) => decl.span,
            Item::Distinct(decl) => decl.span,
            Item::Extend(decl) => decl.span,
            Item::Implements(decl) => decl.span,
            Item::Overload(decl) => decl.span,
            Item::TypePredicate(decl) => decl.span,
            Item::TypeAlias(decl) => decl.span,
            Item::Const(decl) => decl.span,
            Item::Global(decl) => decl.span,
            Item::BuildInput(decl) => decl.span,
            Item::BuildGenerator(decl) => decl.span,
            Item::Import(decl) => decl.span,
            Item::CImport(decl) => decl.span,
            Item::Export(decl) => decl.span,
            Item::Internal(decl) => decl.span,
            Item::ItemWhen(decl) => decl.span,
            Item::ForType(decl) => decl.span,
        }
    }
}

/// `when (predicate) { items } else when (…) { items } else { items }` at item
/// position (Phase 55 §2.2). The final `else` is mandatory (**E4202**);
/// `else_items: None` records a source that lacks it, so `tn fmt` reproduces it.
#[derive(Clone, Debug)]
pub struct ItemWhenDecl {
    pub id: NodeId,
    pub span: Span,
    pub attrs: Vec<Attribute>,
    /// `(predicate, items, span of the `{ … }` block)`.
    pub arms: Vec<(PredicateExpr, Vec<Item>, Span)>,
    pub else_items: Option<(Vec<Item>, Span)>,
}

/// `for type NAME of DOMAIN { items }` at item position (Phase 55 §2.2, I2).
/// The body is repeated once per element of the domain, with `NAME` replaced by
/// the element type (§2.2 item 2).
#[derive(Clone, Debug)]
pub struct ItemForTypeDecl {
    pub id: NodeId,
    pub span: Span,
    pub attrs: Vec<Attribute>,
    /// The loop's type name.
    pub name_id: NodeId,
    pub binding: Symbol,
    pub binding_span: Span,
    /// The bracketed element list (`[A, B]`); empty for a type-derived domain,
    /// whose elements come from `types[0]`.
    pub types: Vec<TypeRef>,
    pub domain: ForDomain,
    pub body: Vec<Item>,
    /// The span of the `{ … }` block (faithful `tn fmt`).
    pub body_span: Span,
}

/// Item visibility (Phase 44, design §72): `Module < Package < Public`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Visibility {
    /// No modifier: visible only from the defining module.
    Module,
    /// `internal`: visible from any module of the same `PackageId`.
    Package,
    /// `export`: visible from any module.
    Public,
}

/// An `import` declaration (Phase 43). The dotted `path` names a module or a
/// declaration within one; `alias` rebinds the final segment locally.
#[derive(Clone, Debug)]
pub struct ImportDecl {
    pub id: NodeId,
    pub span: Span,
    pub path: Vec<Symbol>,
    /// Span of each path segment's identifier, aligned with `path` (Phase 43
    /// rev 16, LSP F0a).
    pub segment_spans: Vec<Span>,
    pub alias: Option<Symbol>,
    /// Span of the alias identifier, when the import has one (LSP F0a).
    pub alias_span: Option<Span>,
    /// S22 (Phase 43 §5.7): `export import a.b.Name;` - the imported declaration
    /// is also published by this module under its own name. One name, no alias,
    /// no module and no group (`E4306` otherwise).
    pub exported: bool,
}

/// An integrated C import (Phase 49 §7.1, 49C): `import c "sqlite3.h" as sqlite`.
/// The `header` is the external generation input; `alias` is the mandatory
/// local generated-namespace name. The generated namespace is produced by the
/// restricted pre-discovery generation stage and bound through the Phase 44
/// provider `GeneratedSource(ProductId)`.
#[derive(Clone, Debug)]
pub struct CImportDecl {
    pub id: NodeId,
    pub span: Span,
    pub header: String,
    pub alias: Symbol,
    /// Span of the mandatory generated-namespace alias (LSP F0a).
    pub alias_span: Span,
}

/// A top-level `export <item>` wrapper (Phase 43). Resolution records the
/// exported declaration; the wrapper is otherwise transparent.
#[derive(Clone, Debug)]
pub struct ExportDecl {
    pub id: NodeId,
    pub span: Span,
    pub item: Box<Item>,
}

/// A top-level `internal <item>` wrapper (Phase 44). Resolution records the
/// package-visible declaration; the wrapper is otherwise transparent.
#[derive(Clone, Debug)]
pub struct InternalDecl {
    pub id: NodeId,
    pub span: Span,
    pub item: Box<Item>,
}

/// A `build generator` declaration (Phase 42, Layer C). **Retired** in Phase 55
/// §2.4 (I4): the parser keeps the shape for recovery and `tn fmt`, with an
/// empty body (it reports **E5508** and contributes no declaration). Every declaration in
/// `body` is generated (design §30, §38, §39).
#[derive(Clone, Debug)]
pub struct BuildGeneratorDecl {
    pub id: NodeId,
    pub span: Span,
    pub name: Symbol,
    pub inputs: Vec<Symbol>,
    pub body: Vec<Item>,
}

/// A `build input` capability binding (Phase 42, Layer C).
#[derive(Clone, Debug)]
pub struct BuildInputDecl {
    pub id: NodeId,
    pub span: Span,
    pub name: Symbol,
    /// Span of the declared identifier (rev 23, LSP F0a).
    pub name_span: Span,
    pub capability: BuildCapability,
}

/// An explicitly declared build capability (design §31–§34).
#[derive(Clone, Debug)]
pub enum BuildCapability {
    /// `items_with_attribute(@attr)` — deterministic, no ambient authority.
    ItemsWithAttribute { attr: Symbol, span: Span },
    /// `file("…")` — a filesystem capability (unavailable in v1).
    File { path: String, span: Span },
    /// Any other capability name (e.g. a network capability → E4212).
    Other { name: Symbol, span: Span },
}

/// A compile-time constant binding (Phase 42, design §23 examples).
#[derive(Clone, Debug)]
pub struct ConstDecl {
    pub id: NodeId,
    pub span: Span,
    pub name: Symbol,
    pub name_span: Span,
    pub ty: Option<TypeRef>,
    /// `None` when the mandatory initializer is missing (Phase 45, E4501).
    pub init: Option<Expr>,
    pub attributes: Vec<Attribute>,
}

/// A top-level `let` binding: a global of program duration (Phase 45). Unlike a
/// `const` it is storage-backed, but its initial value must still be
/// constructible at compile time (`E4502`).
#[derive(Clone, Debug)]
pub struct GlobalDecl {
    pub id: NodeId,
    pub span: Span,
    pub name: Symbol,
    pub name_span: Span,
    pub ty: Option<TypeRef>,
    /// `None` when the initializer is missing or malformed; a global must be
    /// `Live` by construction, so this is diagnosed.
    pub init: Option<Expr>,
    pub attributes: Vec<Attribute>,
    /// `extern(C)`/`extern(native)` ABI selector on a declaration-only foreign
    /// global (Phase 49 §2.7). `None` is the ordinary TypedNative global with
    /// program storage and a compile-time initializer.
    pub extern_abi: Option<ExternAbi>,
}

/// `type Name = Type;`: a module-local alias that is replaced by its target wherever it is
/// named (Phase 03 rev 31).
#[derive(Clone, Debug)]
pub struct TypeAliasDecl {
    pub id: NodeId,
    pub span: Span,
    pub name: Symbol,
    /// Span of the declared identifier (Phase 01 rev 24, LSP F2).
    pub name_span: Span,
    pub ty: TypeRef,
}

/// A reusable structural predicate (Phase 42, design §8–§10).
#[derive(Clone, Debug)]
pub struct TypePredicateDecl {
    pub id: NodeId,
    pub span: Span,
    pub name: Symbol,
    /// Span of the declared identifier (rev 23, LSP F0a).
    pub name_span: Span,
    pub generics: Vec<GenericParam>,
    pub formula: PredicateExpr,
}

/// The restricted structural predicate grammar (design §9). Only structural,
/// compiler-known, decidable, non-executable expression forms are allowed.
#[derive(Clone, Debug)]
pub enum PredicateExpr {
    /// A compiler-known structural property query (`T.Movable`).
    Property {
        ty: TypeRef,
        name: Symbol,
        span: Span,
    },
    /// A boolean literal.
    Literal {
        value: bool,
        span: Span,
    },
    Not(Box<PredicateExpr>, Span),
    And(Box<PredicateExpr>, Box<PredicateExpr>, Span),
    Or(Box<PredicateExpr>, Box<PredicateExpr>, Span),
    Paren(Box<PredicateExpr>, Span),
    /// Another declared type predicate applied to type arguments
    /// (`DenseCompatible<T>`).
    Apply {
        name: Symbol,
        args: Vec<TypeRef>,
        span: Span,
    },
    /// A const comparison over a compiler-known value (`T.Size <= 16`).
    Compare {
        ty: TypeRef,
        prop: Symbol,
        op: BinOp,
        value: i64,
        span: Span,
    },
    /// Interface satisfaction (`T.Implements(I)`, Phase 42 design §9).
    Satisfies {
        ty: TypeRef,
        iface: TypeRef,
        span: Span,
    },
    /// A comparison of const operands — a const parameter / `const` declaration
    /// name or an integer literal on each side (`N > 0`, `R == C`, `N >= 2`).
    /// Phase 42 §3 ("const comparisons over compiler-known values") / Phase 54
    /// §2.4. An integer literal operand is a `TypeRefKind::Const`.
    ConstCompare {
        left: TypeRef,
        op: BinOp,
        right: TypeRef,
        span: Span,
    },
    /// A comparison of a target fact with a literal (`target.os == "windows"`,
    /// `target.pointer_bits >= 64`), Phase 42 §14 / Phase 33 §13. The fact is decided from the
    /// configured target before any declaration is resolved.
    Target {
        fact: Symbol,
        op: BinOp,
        value: TargetOperand,
        span: Span,
    },
}

/// The literal a target fact is compared with in a predicate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetOperand {
    Int(i64),
    Str(String),
}

#[derive(Clone, Debug)]
pub struct StructDecl {
    pub id: NodeId,
    pub span: Span,
    pub name: Symbol,
    /// Span of the declared identifier (rev 23, LSP F0a).
    pub name_span: Span,
    pub generics: Vec<GenericParam>,
    pub fields: Vec<FieldDecl>,
    /// S21 (Phase 24 §5.5): `function` members declared in the struct body. They
    /// are the type's own methods, registered exactly like an anonymous
    /// `extension StructName { ... }`: a `self` receiver makes an instance
    /// method, no receiver makes an associated function (`Name.make(args)`).
    pub methods: Vec<MethodDecl>,
    pub attributes: Vec<Attribute>,
}

/// `distinct Name = Base;` — a strong nominal type over an ABI-equal base.
#[derive(Clone, Debug)]
pub struct DistinctDecl {
    pub id: NodeId,
    pub span: Span,
    pub name: Symbol,
    /// Span of the declared identifier (rev 23, LSP F0a).
    pub name_span: Span,
    pub base: TypeRef,
    pub attributes: Vec<Attribute>,
}

#[derive(Clone, Debug)]
pub struct FieldDecl {
    pub id: NodeId,
    pub span: Span,
    pub name: Symbol,
    /// Span of the field identifier (rev 23, LSP F0a).
    pub name_span: Span,
    pub ty: TypeRef,
    pub attributes: Vec<Attribute>,
}

/// A declaration attribute such as `@align(16)`, `@repr(C)`, or
/// `@component(storage = sparse, replicate = true)`.
#[derive(Clone, Debug)]
pub struct Attribute {
    pub id: NodeId,
    pub span: Span,
    /// Span of the attribute name (after `@`, before any arguments), rev 25.
    pub name_span: Span,
    pub path: Symbol,
    pub args: Vec<AttributeArg>,
}

/// One attribute argument: positional (`32`) or named (`storage = sparse`).
#[derive(Clone, Debug)]
pub enum AttributeArg {
    Positional(ConstValue),
    Named { name: Symbol, value: ConstValue },
}

/// A structured compile-time attribute value (never a raw string).
#[derive(Clone, Debug)]
pub enum ConstValue {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Symbol(Symbol),
    Type(TypeRef),
}

#[derive(Clone, Debug)]
pub struct EnumDecl {
    pub id: NodeId,
    pub span: Span,
    pub name: Symbol,
    /// Span of the declared identifier (rev 23, LSP F0a).
    pub name_span: Span,
    pub generics: Vec<GenericParam>,
    pub variants: Vec<VariantDecl>,
    /// Declaration attributes such as `@repr(u8)`. Compiler-known variant-only
    /// annotations (`@extraction_target`/`@must_handle`, phase-46 rev 13) live
    /// on each variant instead.
    pub attributes: Vec<Attribute>,
}

#[derive(Clone, Debug)]
pub struct VariantDecl {
    pub id: NodeId,
    pub span: Span,
    pub name: Symbol,
    /// Span of the variant identifier (rev 23, LSP F0a).
    pub name_span: Span,
    pub payload: Vec<TypeRef>,
    /// The field names of a **structured** variant (`Move { x: i32, y: i32 }`,
    /// phase-46 P46.2.u2), in declaration order and aligned with `payload`.
    /// `None` for a tuple or fieldless variant.
    pub field_names: Option<Vec<Symbol>>,
    /// Attributes aligned with field_names, empty for tuple and unit variants.
    pub field_attributes: Vec<Vec<Attribute>>,
    /// An explicit discriminant (`A = 3`, Phase 46 §2 / design §7): the runtime
    /// representation value of a **fieldless** variant. `None` uses the
    /// variant's lexical index. Explicit discriminants on a payload variant are
    /// invalid (`E4608`).
    pub discriminant: Option<i64>,
    /// Variant attributes such as `@extraction_target`/`@must_handle`
    /// (phase-46 rev 13).
    pub attributes: Vec<Attribute>,
}

#[derive(Clone, Debug)]
pub struct GenericParam {
    pub id: NodeId,
    pub span: Span,
    pub name: Symbol,
    /// Interface bounds (`<T: Display + Debug>`).
    pub bounds: Vec<TypeRef>,
    /// A variadic type pack parameter (`<...Ts>`); must be last.
    pub is_pack: bool,
    /// Phase 54 §2.2: a const-generic parameter's declared type (`const N: usize`),
    /// `None` for an ordinary type parameter. In v1 the only permitted declared
    /// type is `usize` (checked later, **E5402**); a const parameter never also
    /// carries bounds and is never a pack.
    pub const_ty: Option<TypeRef>,
}

/// The binary ABI selected by `extern(ABI)` on a function declaration
/// (Phase 49 §2.1). Only the two v1 ABI names are represented; an unknown name
/// is diagnosed during parsing/validation with **E4901**.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExternAbi {
    /// `extern(C)` — the selected target's C ABI.
    C,
    /// `extern(native)` — the explicit TypedNative binary ABI (Phase 49 §5).
    Native,
    /// `extern(public)` — the Public ABI of Phase 53: a separately built library's
    /// binary contract, identified by `@abi(family, major = N)` (§2.14).
    Public,
}

#[derive(Clone, Debug)]
pub struct FnDecl {
    pub id: NodeId,
    pub span: Span,
    pub name: Symbol,
    /// Span of the declared identifier (rev 23, LSP F0a).
    pub name_span: Span,
    pub generics: Vec<GenericParam>,
    pub params: Vec<Param>,
    pub ret: Option<TypeRef>,
    /// Return-access intent (Phase 41 rev 8): `: read T` / `: write T` marks
    /// the return a **view**, so a caller's binding owns nothing. `None` (or an
    /// explicit `move`) is an ordinary owned result.
    pub ret_access: Option<Access>,
    pub body: Block,
    pub attributes: Vec<Attribute>,
    /// `trusted function` — the implementation assumes compiler-unprovable
    /// invariants (Phase 40).
    pub is_trusted: bool,
    /// `where <predicate>` structural input constraint (Phase 42, Layer A).
    pub where_clause: Option<PredicateExpr>,
    /// `meta function` — compile-time value evaluation (Phase 42, Layer B).
    pub is_meta: bool,
    /// Phase 47 §3: `async function …` — the function may suspend and later resume.
    /// It is a modifier on the declaration; the coroutine representation is the
    /// compiler's choice, and v1's schedule is what a task that never needs to
    /// interleave observes.
    pub is_async: bool,
    /// `requires`/`ensures` resource-state clauses between the signature and
    /// the body (Phase 45, E4507).
    pub contract: Vec<ContractClause>,
    /// `extern(C)`/`extern(native)` ABI selector (Phase 49 §2.1). `None` is the
    /// ordinary internal ABI.
    pub extern_abi: Option<ExternAbi>,
    /// `true` when the declaration has a `{ … }` body; `false` for a bodyless
    /// `extern(ABI) function` import (Phase 49 §2.2). Ordinary (non-`extern`)
    /// functions are always bodyful.
    pub has_body: bool,
}

/// Whether a contract clause is a precondition or a postcondition.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ContractKind {
    Requires,
    Ensures,
}

/// A `requires`/`ensures` clause on a free `function` (Phase 45, E4507).
#[derive(Clone, Debug)]
pub struct ContractClause {
    pub id: NodeId,
    pub span: Span,
    pub kind: ContractKind,
    pub pred: StatePredicate,
}

/// One resource-state predicate over program storage: `NAME is STATE`
/// (Phase 45, E4507). The name resolves to program storage — a global or
/// the function's own `static let` — during resolution.
#[derive(Clone, Debug)]
pub struct StatePredicate {
    /// The subject name's node, resolved to a storage `DefId`.
    pub name_node: NodeId,
    pub name: Symbol,
    pub name_span: Span,
    pub state: LifecycleState,
    pub state_span: Span,
}

/// A lifecycle state of program storage (Phase 45, frozen decision: the
/// unified `Uninitialized → Initializing → Live → Moved/Dropped` lattice).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum LifecycleState {
    Uninitialized,
    Initializing,
    Live,
    Moved,
    Dropped,
}

#[derive(Clone, Debug)]
pub struct Param {
    pub id: NodeId,
    pub span: Span,
    pub storage: Option<StorageIntent>,
    pub access: Option<Access>,
    pub name: Symbol,
    /// Span of the parameter's identifier (rev 23, LSP F0a), distinct from the
    /// whole parameter span.
    pub name_span: Span,
    /// Field path after the access of a `self` receiver (Phase 41 rev 15): `write self.velocity`
    /// carries `[velocity]`. Empty when absent; only `self` takes one.
    pub path: Vec<Symbol>,
    pub ty: TypeRef,
}

/// One member of a `class` body: either a field or a method.
///
/// `MethodDecl` carries method-level generics and a `where` clause (Phase 48),
/// which pushes it over Clippy's `large_enum_variant` threshold; boxing it would
/// ripple through every AST consumer, so the lint is allowed here.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug)]
pub enum ClassMember {
    Field(FieldDecl),
    Method(MethodDecl),
}

/// A method definition or (in an interface) a required method signature.
#[derive(Clone, Debug)]
pub struct MethodDecl {
    pub id: NodeId,
    pub span: Span,
    pub name: Symbol,
    pub name_span: Span,
    /// A cold method call returns Task<T>; the body returns T.
    pub is_async: bool,
    pub is_virtual: bool,
    pub is_override: bool,
    /// `trusted function` method.
    pub is_trusted: bool,
    /// Method attributes such as `@trusted_access` (Phase 40 §7). A method
    /// declaration could not carry attributes before rev 9; the interface
    /// declaration form of `@trusted_access` needs them.
    pub attributes: Vec<Attribute>,
    pub params: Vec<Param>,
    pub ret: Option<TypeRef>,
    /// Return-access intent (Phase 41 rev 8): see `FnDecl::ret_access`.
    pub ret_access: Option<Access>,
    /// `None` for a required interface method (signature only).
    pub body: Option<Block>,
    /// Method-level generic parameters (`function m<T: I>(…)`), Phase 48.
    pub generics: Vec<GenericParam>,
    /// Method-level `where` clause (Phase 48); same predicate as a header bound.
    pub where_clause: Option<PredicateExpr>,
    /// `function name = overload { a, b };` inside `extension`/`implements`:
    /// the member method names (Phase 24). When set, the other fields are
    /// placeholders.
    pub overload_members: Option<Vec<(Symbol, Span)>>,
}

/// `interface Name<T> extends A, B { ... }`.
#[derive(Clone, Debug)]
pub struct InterfaceDecl {
    pub id: NodeId,
    pub span: Span,
    pub name: Symbol,
    /// Span of the declared identifier (rev 23, LSP F0a).
    pub name_span: Span,
    pub generics: Vec<GenericParam>,
    pub supers: Vec<TypeRef>,
    pub methods: Vec<MethodDecl>,
}

/// `class Name<T> extends Base implements I, J { ... }`.
#[derive(Clone, Debug)]
pub struct ClassDecl {
    pub id: NodeId,
    pub span: Span,
    pub name: Symbol,
    /// Span of the declared identifier (rev 23, LSP F0a).
    pub name_span: Span,
    pub generics: Vec<GenericParam>,
    pub base: Option<TypeRef>,
    pub interfaces: Vec<TypeRef>,
    pub members: Vec<ClassMember>,
    /// Structural attributes on the declaration (`@thread_bound`, `@reflect`, …).
    /// A class carried none before, which made an attribute on one silently ignored
    /// rather than derived — the same gap `enum`/`distinct` had (Phase 47 increment A's
    /// recording half).
    pub attributes: Vec<Attribute>,
}

/// `extension Type { ... }` / `extension<T> Type<T> where … { ... }` /
/// `extension Name for Type { ... }` (Phase 48 I2 named extensions).
#[derive(Clone, Debug)]
pub struct ExtendBlock {
    pub id: NodeId,
    pub span: Span,
    /// Block-level generic parameters (`extension<T, U> …`), Phase 48. Empty for
    /// a non-generic extension.
    pub generics: Vec<GenericParam>,
    /// The extension's name in `extension Name for Receiver` (Phase 48 I2).
    /// `None` for an anonymous extension, which is active only in its declaring
    /// module and cannot be exported.
    pub name: Option<Symbol>,
    /// Span of the extension name, or the `extension` keyword for an anonymous
    /// block (diagnostics).
    pub name_span: Span,
    pub target: TypeRef,
    /// Extension-level `where` clause (Phase 48); gates the whole block's
    /// applicability.
    pub where_clause: Option<PredicateExpr>,
    pub methods: Vec<MethodDecl>,
}

/// `Type implements I, J { ... }` (type-attached conformance block).
#[derive(Clone, Debug)]
pub struct ImplementsDecl {
    pub id: NodeId,
    pub span: Span,
    pub ty: TypeRef,
    pub interfaces: Vec<TypeRef>,
    pub methods: Vec<MethodDecl>,
}

/// `function name = overload { f1, f2, ... };`.
#[derive(Clone, Debug)]
pub struct OverloadDecl {
    pub id: NodeId,
    pub span: Span,
    pub name: Symbol,
    /// Span of the declared identifier (rev 23, LSP F0a).
    pub name_span: Span,
    pub members: Vec<(Symbol, Span)>,
}

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct TypeRef {
    pub id: NodeId,
    pub span: Span,
    pub kind: TypeRefKind,
}

impl TypeRef {
    /// Phase 35 rev 12 / Phase 42 rev 27: `E.index`, the element index of a `for type`
    /// variable, written as the path `E.index` in a predicate operand.
    pub fn is_index_operand(&self) -> bool {
        match &self.kind {
            TypeRefKind::Path { segments } => {
                segments.len() >= 2
                    && segments
                        .last()
                        .is_some_and(|s| s.name.as_ref() == "index" && s.args.is_empty())
            }
            _ => false,
        }
    }

    /// The operand with its trailing `.index` removed (`E`), when it is an index operand.
    pub fn index_base(&self) -> Option<TypeRef> {
        if !self.is_index_operand() {
            return None;
        }
        let mut base = self.clone();
        if let TypeRefKind::Path { segments } = &mut base.kind {
            segments.pop();
        }
        Some(base)
    }
}

#[derive(Clone, Debug)]
pub enum TypeRefKind {
    Path {
        segments: Vec<TypeSegment>,
    },
    Tuple(Vec<TypeRef>),
    Array {
        elem: Box<TypeRef>,
        len: ConstExpr,
    },
    Slice(Box<TypeRef>),
    Func {
        /// The calling-convention ABI that participates in function-pointer
        /// type identity (Phase 49 §2.6): `None` is the internal closure type
        /// `function(...)`; `Some(ABI)` is an `extern(ABI) function(...)`
        /// function pointer, a distinct type.
        abi: Option<ExternAbi>,
        params: Vec<TypeRef>,
        ret: Box<TypeRef>,
    },
    Optional(Box<TypeRef>),
    /// A compile-time integer type argument (e.g. the `3` in `vec<f32, 3>`).
    Const(ConstExpr),
    /// An access-qualified type-pack element or canonical Task output (`read T`, `write T`, `move T`).
    Access {
        access: Access,
        ty: Box<TypeRef>,
    },
    /// An explicit pack expansion (`Ts...`): splice the pack's elements here.
    PackExpansion(Box<TypeRef>),
    /// Produced during error recovery.
    Error,
}

#[derive(Clone, Debug)]
pub struct TypeSegment {
    pub name: Symbol,
    pub args: Vec<TypeRef>,
    /// Span of the segment's identifier (rev 23, LSP F0a).
    pub span: Span,
    /// The `<...>` delimiter span of this segment's type arguments, when the
    /// source wrote them. The opening `<` is `lo..lo+1` and the closing `>` is
    /// `hi-1..hi`; a nested `>>` therefore keeps one closing span per segment
    /// (Phase 56 rev 43).
    pub args_span: Option<Span>,
}

#[derive(Clone, Debug)]
pub struct ConstExpr {
    pub id: NodeId,
    pub span: Span,
    pub value: i64,
    /// A named `const` reference (`[i32; N]`, Phase 42 staging); when set, it is
    /// resolved to the constant's value during checking.
    pub name: Option<Symbol>,
    /// A `Type.Size` / `Type.Align` producer (Phase 54 §2.3 item 1): the operand
    /// type (boxed, to break the `TypeRef`/`ConstExpr` recursion) and the
    /// property name. A concrete operand evaluates to its size or alignment; a
    /// generic one is a symbolic producer (the 1b slice).
    pub meta: Option<(Box<TypeRef>, Symbol)>,
}

// ---------------------------------------------------------------------------
// Statements and blocks
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Block {
    pub id: NodeId,
    pub span: Span,
    pub stmts: Vec<Stmt>,
}

#[derive(Clone, Debug)]
pub struct Stmt {
    pub id: NodeId,
    pub span: Span,
    pub kind: StmtKind,
}

/// The domain of a `for type` loop.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ForDomain {
    /// `[A, B, C]` — a fixed inline type list.
    List,
    /// A variadic type-pack parameter.
    Pack,
    /// `T.Fields` — structural field iteration.
    Fields,
    /// `T.Interfaces` — structural interface iteration.
    Interfaces,
    /// `T.GenericArguments` — structural generic-argument iteration.
    GenericArguments,
    /// `T.Elements` — structural tuple-element iteration.
    Elements,
}

#[derive(Clone, Debug)]
pub enum StmtKind {
    Let {
        storage: Option<StorageIntent>,
        access: Option<Access>,
        /// The binding name. **Only meaningful when `pat` is `None`**: a
        /// destructuring `let` stores the sentinel `<tuple>` here because the
        /// field cannot be absent (CR-ast-03), so the name says `placeholder_`
        /// to make any reader check `pat` first.
        placeholder_name: Symbol,
        name_span: Span,
        ty: Option<TypeRef>,
        init: Option<Expr>,
        attributes: Vec<Attribute>,
        /// Destructuring pattern (`let (a, b) = t;`); `placeholder_name` is then
        /// the sentinel and must not be resolved as an identifier.
        pat: Option<Pat>,
        /// Phase 47 increment E: `let local` / `let reduce … with op`.
        parallel: Option<ParallelLet>,
        /// Phase 45 rev 19: a block-scope `const NAME: T = e;`. It is an immutable (`read`)
        /// binding whose initializer must fold at compile time (E4502/E4503/E4501).
        is_const: bool,
    },
    Expr(Expr),
    Item(Item),
    If {
        cond: Expr,
        then: Block,
        els: Option<Box<Stmt>>,
    },
    IfLet {
        pat: Pat,
        scrutinee: Expr,
        then: Block,
        els: Option<Box<Stmt>>,
    },
    Match {
        scrutinee: Expr,
        arms: Vec<MatchArm>,
    },
    While {
        cond: Expr,
        body: Block,
    },
    WhileLet {
        pat: Pat,
        scrutinee: Expr,
        body: Block,
    },
    /// A region (arena) scope: heap allocations inside share the region's
    /// lifetime and are freed when the block exits.
    Region {
        body: Block,
    },
    /// A `parallel` region (Phase 47 §5/§6): the block's statements are the
    /// region's DAG nodes and the closing `}` is the implicit join.
    ///
    /// v1 lowers the region to the legal **sequential** schedule (source
    /// order): `parallel` grants scheduling freedom rather than guaranteeing
    /// simultaneous execution, and the frozen stage gate exposes the language
    /// surface in sequential-observable-equivalence mode only. The DAG and its
    /// conflict edges are analysis structure (the next increment), not a
    /// codegen requirement, so both backends already agree on this form.
    Parallel {
        body: Block,
        /// True for the data-parallel form (`parallel for …`): its single node
        /// is the loop, and the cross-iteration conflict check keys off this.
        iteration: bool,
        /// §5's executor request: the `parallel (…)` option list.
        options: ParallelOptions,
    },
    /// Phase 47 §24: `join;` -- the lexical DAG phase boundary of a `parallel`
    /// region. Every pre-`join` node happens-before every post-`join` node. It is
    /// not a dynamic barrier (that is the library `Barrier`), and the MVP
    /// restriction makes it a statically unambiguous statement directly associated
    /// with the region, so a conditional or divergent placement is **E4708**.
    Join,
    /// Phase 47 §4: `concurrent { ... }` -- the structured *async* lifetime. The scope
    /// cannot complete while a child task created within it is still active, and v1
    /// forbids nesting it inside a `parallel` region (**E4705**): `await` cannot suspend
    /// there, so the construct could only be inert.
    Concurrent {
        body: Block,
    },
    /// Phase 47 §4.1: `spawn { ... }` / `spawn f(args);` -- one surface keyword, resolved
    /// by the nearest enclosing structured scope (`concurrent` -> `AsyncSpawn`,
    /// `parallel` -> `ParallelSpawn`). Both surface forms carry their work as a block, so
    /// the item form is the block holding that one expression statement. An unscoped
    /// `spawn` is **E4704**.
    Spawn {
        body: Block,
    },
    For {
        access: Option<Access>,
        binding: Symbol,
        binding_span: Span,
        kind: ForKind,
        iter: Expr,
        body: Block,
        /// Destructuring binding (`for (p, v) of query`); `binding` is a
        /// placeholder when `pat` is set.
        pat: Option<Pat>,
    },
    /// Structural type iteration: `for type T of [A, B] { ... }`,
    /// `for type T of Pack { ... }`, `for type F of T.Fields { ... }`,
    /// `for type I of T.Interfaces { ... }`, or `for type E of T.Elements
    /// { ... }`.
    ForType {
        name_id: NodeId,
        binding: Symbol,
        binding_span: Span,
        types: Vec<TypeRef>,
        domain: ForDomain,
        body: Block,
    },
    /// Structural field iteration: `for field f of T.Fields { ... }`
    /// (phase 55, §2.1 item 1). The handle is a compile-time entity.
    ForField {
        name_id: NodeId,
        binding: Symbol,
        binding_span: Span,
        /// The `T` of the `T.Fields` domain.
        of: TypeRef,
        body: Block,
    },
    /// Structural item-set iteration: `for item c of name { ... }` (phase 55,
    /// §2.3 item 4). The handle is a compile-time entity; `name` names an item
    /// set declared by `build input`.
    ForItem {
        name_id: NodeId,
        binding: Symbol,
        binding_span: Span,
        /// The item set (`name`): a path that resolves to its declaration.
        of: Expr,
        body: Block,
    },
    Break,
    Continue,
    Return(Option<Expr>),
    /// `when (pred) { … } else when (pred) { … } else { … }` — exhaustive
    /// structural compile-time selection (Phase 42, Layer A).
    When {
        arms: Vec<(PredicateExpr, Block)>,
        else_block: Option<Block>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ForKind {
    Of,
    In,
}

// ---------------------------------------------------------------------------
// Expressions
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Expr {
    pub id: NodeId,
    pub span: Span,
    pub kind: ExprKind,
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    Literal(Literal),
    Path(Symbol),
    /// Phase 51 §7.1 (P51-09): a leading-`.` **contextual enum value**
    /// (`file.decode(.base64)`). It names a fieldless variant of the enum
    /// *expected* at its position, so it resolves against that expected type
    /// rather than by bare name, which keeps two enums that share a variant
    /// name distinct. It carries no type of its own: the checker resolves it at
    /// the coercion funnels and reports **E0306** when no expected type reaches
    /// it.
    ContextualVariant {
        name: Symbol,
        /// Span of the variant name, excluding the leading `.` (rev 25).
        name_span: Span,
    },
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    Unary {
        op: UnOp,
        operand: Box<Expr>,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
    /// A call argument with an explicit access mark (S16): `f(write x)`.
    ///
    /// The mark is a *spelling*, never a type or a permission: the callee's
    /// declared parameter access still decides what the call does. The checker
    /// compares the two and reports a mark that no parameter backs (E1004) and
    /// an argument that mutates without the mark (W1101). Only `write` is
    /// spelled today; the field carries the general access so a later
    /// `move`/`read` mark needs no new node.
    Arg {
        access: Access,
        value: Box<Expr>,
    },
    // CR-ast-02: the `name::<T>` form (`TypeApply`) is gone. The parser
    // reports E3510 for it (the type-as-receiver spelling replaced it), so no
    // node was ever constructed; the variant and its consumer arms were dead.
    /// A type used as an expression receiver (`Position.typeid()`,
    /// `Wrapper<i32>.field_count()`, `T.Movable`); only valid as the base of a
    /// member access.
    TypeRef(Box<TypeRef>),
    Field {
        base: Box<Expr>,
        name: Symbol,
        /// Span of the field identifier, not of the whole projection (rev 23, LSP F0a).
        name_span: Span,
    },
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
    },
    /// Structural field projection `e.(f)` (phase 55, §2.1 item 5), where `f`
    /// names a `for field` handle in scope. Resolved by the resolver, typed and
    /// lowered to the named field access by the checker/HIR pair.
    Projection {
        base: Box<Expr>,
        handle: Box<Expr>,
    },
    StructLit {
        path: Symbol,
        /// Span of the type name (rev 25).
        name_span: Span,
        fields: Vec<FieldInit>,
    },
    /// A structured-variant construction `Enum.Variant { field: value, … }`
    /// (phase-46 P46.2.u2). `base` is the enum type receiver, as in the qualified
    /// `Enum.Variant(args)` call; the fields are named like a struct literal's.
    VariantStructLit {
        base: Box<Expr>,
        variant: Symbol,
        /// Span of the variant name (rev 25).
        variant_span: Span,
        fields: Vec<FieldInit>,
    },
    Template {
        parts: Vec<TemplatePart>,
    },
    Is {
        scrutinee: Box<Expr>,
        ty: TypeRef,
    },
    /// Required extraction `try operand else residual` (rev 3).
    TryElse {
        operand: Box<Expr>,
        residual: ElseResidual,
    },
    Move(Box<Expr>),
    /// Phase 47 §3/§27: `await operand` — the suspension point of an async task. The
    /// operand's value is what the task resumes with, so the expression's type is the
    /// operand's. v1 lowers it inline (the sequential schedule is a legal one for a
    /// task that never needs to interleave); the suspension-aware lowering — a coroutine
    /// frame per await — is what increment I's executor adds, and the AST keeps the
    /// node for it.
    Await(Box<Expr>),
    /// Phase 47 rev 64 (increment H1): a `parallel for` used as a **value**. `original` is
    /// the statement as written (what `tn fmt` prints); `lowered` is the block every later
    /// stage reads: the statement itself and, when its body has an iteration-level
    /// `try e else return`, the failure frame around it (`begin_failures` before the loop,
    /// `record_failure` at each residual, `finish_failures` as the block's value).
    ParallelFor {
        original: Box<Stmt>,
        lowered: Box<Expr>,
    },
    Closure {
        params: Vec<Param>,
        ret: Option<TypeRef>,
        body: Block,
    },
    Tuple(Vec<Expr>),
    Array(Vec<Expr>),
    /// Phase 54 §2.6 item 3 (P54.2.6.3): the repetition form `[value; N]`. It
    /// evaluates `value` **exactly once**, then initializes `N` elements from it
    /// (at `N == 0` the operand is still evaluated once and no element is
    /// constructed). It requires `Copyable<T>`.
    ArrayRepeat {
        value: Box<Expr>,
        count: Box<Expr>,
    },
    Block(Block),
    If {
        cond: Box<Expr>,
        then: Block,
        els: Option<Box<Expr>>,
    },
    /// Phase 46 §2 (P46.2.u7): `match` as an **expression** — exhaustive
    /// pattern matching that yields a value (the unified arm-body type). The
    /// statement form is `StmtKind::Match`; both share the arm list and the
    /// coverage engine. Arm bodies are blocks (a bare `expr` arm is parsed as a
    /// one-statement block whose value is the expression).
    Match {
        scrutinee: Box<Expr>,
        arms: Vec<MatchArm>,
    },
    ResultCtor {
        is_ok: bool,
        value: Box<Expr>,
    },
    Range {
        start: Option<Box<Expr>>,
        end: Option<Box<Expr>>,
        inclusive: bool,
    },
    Assign {
        target: Box<Expr>,
        value: Box<Expr>,
        /// `None` for plain `=`, or the operator for a compound assignment.
        op: Option<BinOp>,
    },
    /// Produced during error recovery.
    Error,
}

/// The mandatory residual path of `try operand else residual` (Phase 1 rev 3).
#[derive(Clone, Debug)]
pub enum ElseResidual {
    /// `else return` — propagate the residual value unchanged.
    Return,
    /// `else (let error) { … }` — bind the `Result` residual payload as `error`
    /// (only valid for `Result<T,E>`; `T?` has no payload).
    Bind {
        /// Node id used to resolve/define the residual binding.
        id: NodeId,
        name: Symbol,
        name_span: Span,
        body: Block,
    },
    /// `else { … }` / `else expr` — fallback value (or a diverging block).
    Fallback(Box<Expr>),
}

#[derive(Clone, Debug)]
pub struct FieldInit {
    pub span: Span,
    pub name: Symbol,
    /// Span of the field name (rev 25).
    pub name_span: Span,
    pub value: Option<Expr>,
}

#[derive(Clone, Debug)]
pub enum TemplatePart {
    Text(String),
    Interp(Expr),
}

#[derive(Clone, Debug)]
pub enum Literal {
    Int { raw: String, base: u32 },
    Float(String),
    Str(String),
    Char(char),
    Bool(bool),
    // CR-ast-02: `Literal::Unit` is gone. `()` parses as `ExprKind::Tuple([])`,
    // so the variant was never constructed.
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    /// `lhs ?? rhs`: optional coalescing (Phase 01 §5.2.3 / Phase 03 §5.4n).
    /// Lowered to an `if let` in HIR; it never reaches codegen as a binary op.
    Coalesce,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UnOp {
    Neg,
    Not,
    BitNot,
}

// ---------------------------------------------------------------------------
// Patterns
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Pat {
    pub id: NodeId,
    pub span: Span,
    pub kind: PatKind,
}

/// One `pattern [if guard] => block` arm of a `match`, or the `else => block`
/// fallback arm (Phase 46 rev 8).
#[derive(Clone, Debug)]
pub struct MatchArm {
    pub pat: Pat,
    /// `true` for the `else` fallback arm (`else => block`, Phase 46 rev 8).
    /// `else` is not a pattern, so it is an arm-level marker rather than a
    /// `PatKind`; `_` stays a sub-pattern wildcard. When set, `pat` is a
    /// synthetic `PatKind::Wild` carrying the `else` keyword's span, which is
    /// the intended irrefutable-fallback semantics for coverage and lowering.
    pub is_else: bool,
    /// Optional `if <expr>` guard (Phase 46 rev 7). Parsed only at the
    /// `match`-arm position, after the whole pattern; checked as `bool` with
    /// the pattern's bindings in scope. A guarded arm does not contribute to
    /// exhaustiveness coverage. Rejected on an `else` arm (E4612, rev 8).
    pub guard: Option<Expr>,
    pub body: Block,
}

#[derive(Clone, Debug)]
pub enum PatKind {
    Wild,
    /// The `none` pattern (absence of an `Optional` value).
    None,
    Binding {
        access: Option<Access>,
        name: Symbol,
        /// Span of the binding's identifier (rev 23, LSP F0a), distinct from the
        /// pattern span, which includes the access qualifier when written.
        name_span: Span,
    },
    Result {
        is_ok: bool,
        sub: Box<Pat>,
    },
    Tuple(Vec<Pat>),
    Struct {
        path: Symbol,
        fields: Vec<(Symbol, Option<Pat>)>,
    },
    /// A user-defined enum variant pattern. Both the canonical leading-`.`
    /// form (`.Variant`, `.Variant(sub, …)`) and the legacy bare form
    /// (`Variant(sub, …)`, retained as a migration shim) lower to this same
    /// node (phase-46 rev 10); `args` is empty for a fieldless variant.
    Enum {
        path: Symbol,
        /// Span of the variant name, excluding the leading `.` (rev 25).
        path_span: Span,
        /// Span of the leading `.` when `dotted` (rev 25).
        dot_span: Option<Span>,
        args: Vec<Pat>,
        /// The field names of a structured-variant pattern `.V { f: p, let g }`
        /// (phase-46 P46.2.u14), aligned with `args` in **source** order. `None`
        /// for the tuple form, whose `args` are positional.
        fields: Option<Vec<Symbol>>,
        /// Whether the source wrote the leading `.` (phase-46 rev 27).
        /// The dot is the *user-enum* spelling; the compiler-known
        /// `Optional`/`Result` test with their constructor names
        /// (`some(v)` / `none`) and a dotted spelling of either is **E4614**.
        /// The flag also keeps `tn fmt` faithful: `some(v)` must not print
        /// back as `.some(v)`.
        dotted: bool,
    },
    /// `a | b | …`: a disjunction of alternatives. Parsed at the lowest
    /// pattern precedence and only at positions that opt in (the `match`-arm
    /// pattern). `Resolve`/`Ty`/`Hir` expand it; there is no typed `Or` node.
    Or(Vec<Pat>),
    Literal(Literal),
    /// An integer range pattern `lo..hi` (`inclusive: false`) or `lo..=hi`
    /// (`inclusive: true`); phase-46 rev 19. Bounds are integer literals with an
    /// optional leading `-`; open forms are not range patterns.
    Range {
        lo: PatBound,
        hi: PatBound,
        inclusive: bool,
    },
}

/// One bound of a range pattern: an integer literal, negated when `negative`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatBound {
    pub negative: bool,
    pub raw: String,
    pub base: u32,
}
