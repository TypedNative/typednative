# TypedNative Design — Phase 45

## Globals, Constants, Statics & Module Initialization

**Status:** Draft design (Revision 3)

**Phase:** 45

**Scope:** globals, constants, static local storage, initialization state, resource-state contracts, module initialization, storage identity, and program-lifetime teardown semantics.

**Changes since Revision 2:** clarified that top-level `let` initializers obey the same no-hidden-runtime rule as local `static` initializers; made `ConstEligible<T>` structural/transitive and prohibited taking a stable address directly from a `const`; separated declaration identity from physical storage identity with `GlobalDeclId`/`GlobalId` and `StaticDeclId`/`StaticId`, preserving `CompilationInstanceId` for HOST/TARGET and other physical compilation instances; added local statics to access/effect summaries; refined generic-static identity as a normative post-substitution rule rather than a consequence that monomorphization technically forces; closed the interprocedural initialization question around compositional resource-state contracts (`requires`/`ensures` semantics); and made program shutdown for `NeedsDrop` program-storage a synthetic exit contract checked by the same typestate machinery rather than a separate global-destructor mechanism.

---

## 1. Goals

Phase 45 defines how TypedNative represents:

- compile-time constants;
- module-level global bindings;
- local bindings with program-lifetime storage;
- uninitialized bindings;
- explicit runtime initialization;
- declaration identity versus physical storage identity;
- interaction with `read`, `write`, and `move`;
- interaction with `@fixed_address`;
- interprocedural resource-state contracts;
- deterministic obligations for `NeedsDrop` program-storage;
- module import and initialization semantics.

The central design goal is to avoid hidden execution and hidden initialization dependency graphs while retaining strong compile-time guarantees.

A source file remains a namespace containing declarations.

Importing a file or namespace must never execute arbitrary runtime code.

---

## 2. Core principles

The following rules are normative.

1. `const` represents a compile-time value.
2. `const` must always have an initializer.
3. A `const` can never be `undefined`.
4. A `const` has value semantics and no guaranteed runtime storage identity.
5. A top-level `let` declares a global binding.
6. A local `let` declares a normal lexical binding.
7. A `let` without initializer begins in the `Uninitialized` state, surfaced to users as `undefined`.
8. Reading a binding that may still be uninitialized is a compile-time error whenever the compiler cannot prove it is `Live`.
9. `undefined` as initialization state is distinct from an optional or union value.
10. `static` is meaningful primarily inside local scopes and changes storage duration, not type semantics.
11. A local `static let` retains its storage for the lifetime of its physical compilation/program instance.
12. `static` is not equivalent to `@fixed_address`.
13. Module imports never execute initialization code.
14. TypedNative has no implicit module constructor or automatic `init {}` execution.
15. Runtime initialization of globals must be explicit.
16. Top-level and local-static initializers may only use values that can be produced without hidden runtime execution.
17. TypedNative does not require a separate `var` keyword.
18. Mutability is governed by access semantics such as `read`, `write`, and `move`, rather than by `let` versus `var`.
19. There is no dedicated `lazy` declaration form in the language core.
20. Program-storage resources participate in the same `Uninitialized → Initializing → Live → Moved/Dropped` lifecycle used elsewhere in TypedNative.
21. Interprocedural initialization and teardown are expressed semantically as compositional state preconditions/postconditions.
22. A `NeedsDrop` value in program storage may not remain `Live` at a normal program exit.
23. HOST, TARGET, and any other distinct `CompilationInstanceId` receive distinct physical global/static storage identities even when they originate from the same nominal declaration.

---

# 3. `const`

A `const` is a compile-time value.

```tn
const MAX_USERS: usize = 1024
const PI = 3.141592653589793
const DEFAULT_POSITION = Vec3(0, 0, 0)
```

A `const` is not conceptually a global variable.

The compiler is free to:

- inline it;
- duplicate its value;
- constant-fold it;
- eliminate it;
- materialize it in read-only storage when needed by code generation;
- use it during compile-time/meta evaluation.

A `const` does not have guaranteed storage identity.

The core distinction is:

```text
const
    = value

let / static let
    = storage-backed binding
```

---

## 3.1 Mandatory initialization

The following is invalid:

```tn
const MAX_USERS: usize
```

A `const` must always have a compile-time initializer.

Therefore:

```text
const
    state = Live by construction
    value = known during compile-time/meta evaluation
```

There is no `Uninitialized`/`undefined` state for `const`.

---

## 3.2 No runtime initialization

This is invalid when `load_config()` requires runtime execution:

```tn
const CONFIG = load_config()
```

A value requiring runtime initialization must use ordinary storage instead.

---

## 3.3 Not every type is const-eligible

The compiler freedoms listed above — inline, duplicate, fold, eliminate, or materialize — are incompatible with types whose semantics require singular address identity or deterministic destruction.

Conceptually:

```text
ConstEligible<T> =
    !T.FixedAddress &&
    !T.NeedsDrop
```

A `const` of a type that does not satisfy `ConstEligible<T>` is rejected at the declaration site.

`FixedAddress` is excluded because a `const` may legally be duplicated or never materialized at all.

`NeedsDrop` is excluded because a `const` cannot carry a unique deterministic destruction obligation while remaining freely duplicable/eliminable.

### Structural/transitive rule

`ConstEligible<T>` is a semantic property of the complete type, not merely of its outer declaration.

If a component of `T` makes `T` address-sensitive or drop-requiring, the enclosing type must reflect that property.

Conceptually:

```text
struct Wrapper {
    resource: Resource // Resource.NeedsDrop = true
}

Wrapper.NeedsDrop = true
ConstEligible<Wrapper> = false
```

The exact propagation rules belong to the type-property design, but `const` eligibility must not be circumventable by composition.

---

## 3.4 A `const` has no stable address identity

Because a `const` is a value rather than a singular storage location, code must not acquire a stable identity directly from it.

Conceptually invalid:

```tn
const ORIGIN = Vec3(0, 0, 0)

let pointer = &ORIGIN
```

If stable storage identity is required, the declaration must use storage:

```tn
let ORIGIN = Vec3(0, 0, 0)
```

at module scope, or:

```tn
fn example() {
    static let ORIGIN = Vec3(0, 0, 0)
}
```

inside a local scope.

An implementation may materialize temporary/read-only storage while lowering a `const`, but that implementation detail does not become observable source-level identity.

---

# 4. `let`

`let` declares a binding.

Its storage duration is determined primarily by where the declaration occurs.

---

## 4.1 Local `let`

Inside a function or block:

```tn
fn example() {
    let value: i32
}
```

`value` has lexical/local storage duration.

If no initializer is present, its initial lifecycle state is:

```text
Uninitialized
```

The user-facing diagnostic vocabulary may describe this as:

```text
undefined
```

After assignment:

```tn
fn example() {
    let value: i32

    value = 10

    print(value)
}
```

the state becomes:

```text
Live
```

---

## 4.2 Top-level `let`

At module scope:

```tn
let config: Config
let counter = 0
let registry: Registry
```

the binding has program/global storage duration.

There is no need for:

```tn
static let config
```

at module scope because the scope itself already implies program storage.

Conceptually:

```text
top-level let
    scope            = module
    storage duration = program / physical compilation instance
```

while:

```text
local let
    scope            = lexical
    storage duration = activation / block lifetime
```

### Top-level initializers

A top-level initializer is permitted only when the initial value can be produced without hidden runtime execution.

Valid:

```tn
let counter = 0
```

Valid when `build_lookup_table` is a Layer B `meta function`:

```tn
let LOOKUP_TABLE = build_lookup_table()
```

Invalid when the call is runtime-only:

```tn
let database = Database.connect()
```

The invalid form must instead use explicit runtime initialization:

```tn
let database: Database

fn initialize_database(config: Config) write database {
    database = Database.connect(config)
}
```

This is the same rule used for local-static initialization.

---

# 5. Initialization state

TypedNative exposes the ergonomic concept of an uninitialized/undefined binding while keeping that state separate from the ordinary value type.

Example:

```tn
let value: i32
```

does not mean:

```text
value: i32 | undefined
```

Instead it means:

```text
type  = i32
state = Uninitialized
```

`undefined` is user-facing terminology for the absence of a live value in the binding.

It is not automatically an observable runtime value.

---

## 5.0 Unification with the construction/pin lifecycle

This is the same underlying lifecycle already defined by the pin/unpin & construction design:

```text
Uninitialized
    ↓
Initializing
    ↓
Live
    ↓
Moved / Dropped
```

This Phase does not define a parallel state machine.

For ordinary movable values, `Initializing` is usually not separately observable by the analysis:

```text
Uninitialized
    ↓ assignment
Live
```

The `Initializing` state becomes relevant when construction itself has observable in-place semantics, including `@fixed_address` values and other placement/incremental construction forms defined by the construction design.

Terminology mapping:

```text
user-facing Phase 45 term       unified lifecycle
--------------------------      -----------------
undefined                       Uninitialized
initialized                     Live
moved                           Moved
dropped                         Dropped
```

---

## 5.1 Reading uninitialized storage

Invalid:

```tn
fn example() {
    let value: i32

    print(value)
}
```

Expected diagnostic:

```text
error: `value` may be undefined here
```

Valid:

```tn
fn example() {
    let value: i32

    value = 10
    print(value)
}
```

---

## 5.2 Control-flow tracking

The compiler must track initialization through control flow.

Invalid:

```tn
fn example(condition: bool) {
    let value: i32

    if (condition) {
        value = 10
    }

    print(value)
}
```

because `value` is not definitely `Live` on every path.

Valid:

```tn
fn example(condition: bool) {
    let value: i32

    if (condition) {
        value = 10
    } else {
        value = 20
    }

    print(value)
}
```

---

# 6. Undefined is not Option

The lifecycle state:

```text
Uninitialized
```

must not implicitly turn every declaration into an optional type.

These are different concepts:

```text
uninitialized storage
≠
optional value
```

A language-level optional type remains explicit.

For example, depending on the final optional syntax:

```tn
let result: i32?
```

means that a live `result` may semantically contain the optional empty state.

By contrast:

```tn
let result: i32
```

without initialization means there is currently no valid live `i32` in that storage.

---

# 7. `let` does not mean immutable

TypedNative does not require a `var` keyword.

A declaration:

```tn
let counter = 0
```

creates a binding.

Whether code can mutate, read, or consume it is governed by the access/ownership model.

Conceptually:

```tn
fn current() read counter -> i32 {
    return counter
}

fn increment() write counter {
    counter += 1
}

fn take() move registry -> Registry {
    return registry
}
```

The exact surface syntax for effects/contracts may be refined elsewhere.

The important rule is:

> Mutability is an access property, not a declaration-keyword property.

Therefore TypedNative does not need the traditional split:

```text
let
var
```

for ordinary bindings.

---

# 8. `static`

`static` changes the storage duration of a local binding.

It does not define a new mutability model and does not mean `@fixed_address`.

Its primary use is inside functions and nested scopes.

Example:

```tn
fn operation(number: i32) -> i32 {
    static let value = 0

    value += number

    return value
}
```

Calls:

```tn
print(operation(1)) // 1
print(operation(0)) // 1
```

`value` is initialized once as program storage and its storage survives function return.

Conceptually:

```text
operation(1)
    number = 1        local call storage
    value  = 0        static storage

    value = 1
    return 1

operation(0)
    number = 0        new local call storage
    value  = 1        same static storage

    value = 1
    return 1
```

---

# 9. Static local scope vs storage duration

A local static retains lexical visibility while having extended storage duration.

Example:

```tn
fn operation() {
    static let counter = 0
}
```

`counter` is visible only where normal lexical scoping allows it.

Its storage is not recreated for every invocation.

Conceptually:

```text
scope            = function/block
storage duration = program / physical compilation instance
```

This is the core semantic purpose of `static`.

Inlining, optimization, or code duplication must not duplicate the semantic static storage identity.

---

# 10. `static` is not `@fixed_address`

`static` and `@fixed_address` operate on different semantic axes.

## 10.1 `static`

`static` is primarily a storage-duration property.

It answers:

> How long does this storage exist?

A local static has program/compilation-instance storage duration.

## 10.2 `@fixed_address`

`@fixed_address` is a type/address-stability property.

It answers:

> May this live value be moved after it occupies its final address?

For example:

```tn
@fixed_address
struct Node {
    // self-referential or address-sensitive state
}
```

Moving a live `Node` may be forbidden because its correctness depends on its address.

## 10.3 Orthogonality

A global binding can contain a normally movable type:

```tn
let origin = Vec3(0, 0, 0)
```

The fact that `origin` resides in stable program storage does not make `Vec3` a `@fixed_address` type.

Likewise:

```tn
static let value = Vec3(0, 0, 0)
```

does not redefine the move properties of `Vec3`.

Conceptually:

```text
Binding/storage properties
    ├── lexical scope
    └── storage duration

Type/value properties
    ├── Copyable
    ├── Movable
    ├── TriviallyRelocatable
    ├── FixedAddress
    ├── NeedsDrop
    ├── ThreadTransferable
    └── ThreadShareable
```

These are separate axes.

---

# 11. Moving from globals/statics

Program-storage bindings participate in the normal move model.

Example:

```tn
let registry: Registry
```

After initialization:

```tn
registry = Registry()
```

the language may allow:

```tn
let local = move registry
```

if `Registry` is movable and the effect/state contracts permit the operation.

After the move:

```text
registry.state = Moved
```

A later read is rejected until a new live value is written into the storage.

The same lifecycle applies to local statics when their type and surrounding access rules permit moving.

---

# 12. Static initializers

TypedNative avoids hidden runtime initialization.

Therefore a local-static initializer must be evaluable without runtime execution.

Valid:

```tn
fn operation() {
    static let value = 0
}
```

Valid when `build_lookup_table` is a Layer B `meta function`:

```tn
fn lookup() {
    static let table = build_lookup_table()
}
```

A `meta function` is deterministic, fuel-bounded, and has no ambient runtime authority according to the Structural Metaprogramming design.

Layer B constrains what the function may do, not where its result is ultimately stored.

This use differs from a `const` because the result is placed into one persistent storage identity.

Invalid when `Database.connect()` is runtime-only:

```tn
fn database() {
    static let db = Database.connect()
}
```

This restriction prevents `static` from silently becoming a hidden first-use/lazy runtime initialization mechanism.

---

# 13. No dedicated `lazy`

TypedNative does not need a dedicated:

```tn
lazy
```

declaration form.

Runtime-deferred initialization uses ordinary storage plus explicit lifecycle transitions.

Example:

```tn
let database: Database
```

Initially:

```text
database.state = Uninitialized
```

Explicit runtime initialization:

```tn
fn initialize_database(config: Config) write database {
    database = Database.connect(config)
}
```

Reading it requires the caller/environment to satisfy the resource-state precondition that `database` is `Live`.

There is no implicit `Once`, poisoning state, or hidden first-access initialization.

---

# 14. Global initialization

Global runtime initialization is explicit.

TypedNative does not execute arbitrary module-level statements such as:

```tn
print("loading module")
database = Database.connect()
start_worker()
```

at import time.

The top level contains declarations.

Runtime initialization happens through ordinary explicit functions:

```tn
let database: Database

fn initialize_database(config: Config) write database {
    database = Database.connect(config)
}

fn main() {
    initialize_database(load_config())
    run()
}
```

The compiler verifies the resulting state transitions compositionally using the resource-state contract model defined in §24.2.

---

# 15. Import does not initialize

The following:

```tn
import app.database
```

must never imply:

```text
execute app.database initialization
```

Imports participate in:

- name resolution;
- dependency resolution;
- type checking;
- compile-time dependency construction.

They do not create runtime execution order.

This prevents imports from becoming an invisible runtime dependency tree.

---

# 16. No implicit module constructors

TypedNative does not provide an automatically executed:

```tn
init {
    ...
}
```

module constructor mechanism.

There is no hidden:

```text
module A init
    ↓
module B init
    ↓
module C init
```

ordering before `main`.

This avoids:

- initialization-order bugs;
- initialization cycles;
- hidden dependency graphs;
- import side effects;
- ambiguous ordering between package instances;
- complex behavior with multiple package versions;
- constructor/destructor ordering problems.

---

# 17. Declaration identity and physical storage identity

A declaration identity and a physical storage identity are related but distinct concepts.

This distinction is important because the same nominal declaration may be compiled into different physical artifacts, for example HOST and TARGET.

## 17.1 Global declaration identity

Conceptually:

```text
GlobalDeclId =
    PackageInstanceId
    + ModuleId
    + DefId
    + Substs?            // when applicable
```

`GlobalDeclId` answers:

> Which source/semantic declaration is this?

Two references to the same declaration in the same resolved package instance share the same declaration identity regardless of which physical compilation instance is currently being produced.

## 17.2 Global physical storage identity

Conceptually:

```text
GlobalId =
    CompilationInstanceId
    + GlobalDeclId
```

Expanded:

```text
GlobalId =
    CompilationInstanceId
    + PackageInstanceId
    + ModuleId
    + DefId
    + Substs?
```

`GlobalId` answers:

> Which concrete persistent storage instance is this?

Therefore a declaration compiled for HOST and TARGET has:

```text
same GlobalDeclId
different GlobalId
```

For example:

```text
HOST   physics.registry
TARGET physics.registry
```

represent the same nominal declaration if they originate from the same package/module definition, but they do not represent the same physical memory.

This distinction is required for effects such as:

```text
Read(GlobalId)
Write(GlobalId)
Move(GlobalId)
```

because conflicts are defined over concrete storage identity.

## 17.3 Local-static declaration identity

A local static also receives a nominal identity.

Conceptually:

```text
StaticDeclId =
    PackageInstanceId
    + ModuleId
    + FunctionDefId
    + Substs
    + LocalStaticDefId
```

`Substs` participates in identity for a static inside a generic function.

## 17.4 Local-static physical storage identity

Conceptually:

```text
StaticId =
    CompilationInstanceId
    + StaticDeclId
```

Expanded:

```text
StaticId =
    CompilationInstanceId
    + PackageInstanceId
    + ModuleId
    + FunctionDefId
    + Substs
    + LocalStaticDefId
```

Thus the same generic instantiation compiled separately for HOST and TARGET receives distinct persistent storage.

An implementation may intern or compress these components. The specification defines semantic identity, not a required in-memory compiler representation.

---

# 18. Access tracking for program storage

Globals and local statics participate in the same access/effect model as other resources.

A function that reads persistent storage contributes a read effect.

A function that modifies it contributes a write effect.

A function that consumes its live value contributes a move effect.

Conceptually:

```text
Read(GlobalId)
Write(GlobalId)
Move(GlobalId)

Read(StaticId)
Write(StaticId)
Move(StaticId)
```

The compiler may internally generalize these into:

```text
StorageId =
    Global(GlobalId)
    Static(StaticId)

Read(StorageId)
Write(StorageId)
Move(StorageId)
```

This integrates persistent state with:

- structured concurrency;
- parallel conflict detection;
- ownership validation;
- initialization/lifecycle tracking;
- state-contract verification.

Example:

```tn
let counter = 0

fn increment() write counter {
    counter += 1
}
```

Likewise:

```tn
fn next_id() -> u64 {
    static let id: u64 = 0

    id += 1
    return id
}
```

`next_id()` semantically includes:

```text
Write(StaticId(next_id.id))
```

Two parallel calls therefore cannot silently race merely because the storage is lexically hidden inside the function.

---

# 19. Interaction with synchronization types

Synchronization remains a property of ordinary types and libraries.

TypedNative should not introduce declaration modifiers such as:

```tn
atomic static counter
```

Instead:

```tn
let counter = Atomic<i64>(0)
```

or:

```tn
let cache = Mutex<Map<String, Value>>()
```

The synchronization semantics come from the type.

This remains orthogonal to storage duration and identity.

---

# 20. `NeedsDrop` and program shutdown

TypedNative does not introduce implicit ordered global destruction.

Instead, program-storage cleanup is verified using the same lifecycle and state-contract machinery used for initialization.

The key rule is:

> At every normal program exit, no `NeedsDrop` value in program storage may remain `Live` or `Initializing`.

Conceptually, the compiler inserts a synthetic postcondition at the normal program-exit boundary:

```text
∀ storage ∈ ProgramStorage:

    NeedsDrop<TypeOf(storage)>
        ⇒ State(storage) ∈ {
            Uninitialized,
            Moved,
            Dropped
        }
```

Equivalent negative form:

```text
NeedsDrop<T> && ProgramStorage
    ⇒ state != Live
    && state != Initializing
    at normal program exit
```

This does not define a destruction order.

The programmer must make ownership and teardown explicit.

Example:

```tn
let database: Database
```

A path such as:

```text
Uninitialized
→ Live
→ normal program exit
```

is invalid when `Database.NeedsDrop = true`.

Valid paths include:

```text
Uninitialized
→ Live
→ Dropped
→ normal program exit
```

or:

```text
Uninitialized
→ Live
→ Moved
→ normal program exit
```

provided that the move transfers the destruction obligation to another owner whose own lifecycle is valid.

This turns shutdown cleanup into a compile-time obligation rather than a hidden module-destructor sequence.

## 20.1 Normal versus abrupt termination

The cleanup postcondition applies to normal language-controlled termination.

Abrupt termination mechanisms such as process abort, external kill, power loss, or equivalent non-unwinding termination cannot guarantee resource cleanup.

If TypedNative later introduces an `exit()`-like operation, its semantics must explicitly classify it as either:

- a normal termination boundary that must satisfy program-exit contracts; or
- abrupt termination equivalent to `abort`.

This Phase does not require cleanup guarantees for external or abrupt termination.

---

# 21. Suggested compiler model

A binding is modeled through orthogonal dimensions.

## 21.1 Binding kind

```text
BindingKind
    Const
    Let
```

`static` need not be a distinct value kind; it can be a storage-duration modifier on a local `let`.

## 21.2 Storage duration

```text
StorageDuration
    CompileTimeOnly
    Lexical
    Program
```

Examples:

```text
const X
    BindingKind      = Const
    StorageDuration  = CompileTimeOnly

top-level let X
    BindingKind      = Let
    StorageDuration  = Program

local let X
    BindingKind      = Let
    StorageDuration  = Lexical

local static let X
    BindingKind      = Let
    StorageDuration  = Program
```

## 21.3 Lifecycle state

Runtime bindings use the unified lifecycle:

```text
Uninitialized
    ↓ construction/assignment
Initializing
    ↓ successful construction
Live
    ↓ move
Moved

Live
    ↓ destruction
Dropped
```

For ordinary assignment, `Initializing` may collapse into the transition:

```text
Uninitialized → Live
```

The exact integration with partial moves belongs to the ownership/construction design.

## 21.4 Resource-state contracts

Function summaries carry lifecycle preconditions and postconditions for resources whose state matters across the call boundary.

Conceptually:

```text
FunctionContract {
    requires: StatePredicates
    ensures:  StatePredicates
    effects:  AccessSummary
}
```

For example:

```text
initialize_database:
    requires database = Uninitialized
    ensures  database = Live
    effect   Write(database)

get_database:
    requires database = Live
    ensures  database = Live
    effect   Read(database)

take_database:
    requires database = Live
    ensures  database = Moved
    effect   Move(database)
```

The exact public syntax of `requires`/`ensures` is not frozen by this Phase.

The semantics are frozen: callers must prove callee preconditions, and the caller may use callee postconditions after a successful return.

This supports modular verification without requiring whole-program re-analysis of function bodies.

---

# 22. Examples

## 22.1 Global runtime binding

```tn
let renderer: Renderer

fn init_renderer(device: Device) write renderer {
    renderer = Renderer.new(device)
}

fn render() read renderer {
    renderer.draw()
}
```

Semantic summaries:

```text
init_renderer:
    requires renderer = Uninitialized
    ensures  renderer = Live

render:
    requires renderer = Live
    ensures  renderer = Live
```

---

## 22.2 Compile-time constant

```tn
const BUFFER_SIZE = 4096
```

`BUFFER_SIZE` is always available as a compile-time value and cannot become undefined.

---

## 22.3 Static function-local counter

```tn
fn next_id() -> u64 {
    static let id: u64 = 0

    id += 1

    return id
}
```

Every invocation of the same physical `StaticId` uses the same storage.

The function contributes:

```text
Write(StaticId(next_id.id))
```

to its access summary.

---

## 22.4 Undefined local

```tn
fn calculate(condition: bool) -> i32 {
    let result: i32

    if (condition) {
        result = 10
    } else {
        result = 20
    }

    return result
}
```

Valid because `result` is `Live` on every path reaching `return`.

---

## 22.5 Invalid undefined read

```tn
fn calculate(condition: bool) -> i32 {
    let result: i32

    if (condition) {
        result = 10
    }

    return result
}
```

Diagnostic:

```text
error: `result` may be undefined here
```

---

## 22.6 Explicit resource teardown

```tn
let database: Database

fn initialize_database(config: Config) write database {
    database = Database.connect(config)
}

fn shutdown_database() write database {
    drop(database)
}

fn main() {
    initialize_database(load_config())

    run()

    shutdown_database()
}
```

Conceptually:

```text
initialize_database:
    requires database = Uninitialized
    ensures  database = Live

shutdown_database:
    requires database = Live
    ensures  database = Dropped

normal_program_exit:
    requires all NeedsDrop program-storage != Live/Initializing
```

No implicit destructor ordering is involved.

---

# 23. Normative summary

Phase 45 defines:

### Constants

```tn
const X = ...
```

- compile-time value;
- mandatory initializer;
- never uninitialized;
- no stable source-level storage identity;
- cannot be directly addressed as a singular storage object;
- must satisfy structural/transitive `ConstEligible<T>`;
- `ConstEligible<T>` excludes `FixedAddress` and `NeedsDrop`.

### Local bindings

```tn
let x: T
```

- lexical storage;
- may begin `Uninitialized`;
- normal `read` / `write` / `move` rules;
- unified lifecycle analysis.

### Global bindings

```tn
let x: T
```

at top level:

- module-global scope;
- program/compilation-instance storage duration;
- may begin `Uninitialized`;
- initializer allowed only without hidden runtime execution;
- runtime initialization must be explicit;
- no import-time execution;
- physical identity represented by `GlobalId`.

### Local static bindings

```tn
static let x = ...
```

inside a local scope:

- local lexical visibility;
- program/compilation-instance storage duration;
- one persistent storage instance per `StaticId`;
- initializer must be compile-time/meta evaluable;
- participates in access/effect summaries;
- is not equivalent to `@fixed_address`.

### State contracts

```text
requires resource = State
ensures  resource = State
```

semantically:

- callers prove preconditions;
- successful calls establish postconditions;
- access effects remain separate but complementary;
- initialization, moves, and teardown use the same lifecycle machinery.

### Program exit

For normal program termination:

```text
∀ program-storage s:
    NeedsDrop<TypeOf(s)>
        ⇒ State(s) ∈ { Uninitialized, Moved, Dropped }
```

No implicit global destructor order exists.

---

# 24. Closed and open design questions

Revision 3 closes the semantic questions around generic-static identity, interprocedural initialization proofs, and global destruction. The remaining implementation question is primarily runtime representation/elision of state metadata.

---

## 24.1 Static in generic functions — closed

Given:

```tn
fn counter<T>() -> i32 {
    static let value = 0
    return value
}
```

TypedNative defines local-static declaration identity **after generic substitution**.

Therefore:

```text
counter<i32>.value
counter<String>.value
counter<User>.value
```

are distinct static declarations/storage instances within a given physical compilation instance.

Normatively:

```text
StaticDeclId =
    PackageInstanceId
    + ModuleId
    + FunctionDefId
    + Substs
    + LocalStaticDefId
```

and:

```text
StaticId =
    CompilationInstanceId
    + StaticDeclId
```

This rule is compatible with monomorphization, but it is a language identity rule rather than something monomorphization technically forces.

Inlining and optimization must preserve the single `StaticId` corresponding to each instantiated declaration.

---

## 24.2 Interprocedural initialization proofs — closed: resource-state contracts

The compiler uses compositional lifecycle contracts.

A function summary may semantically contain:

```text
requires
ensures
effects
```

For example:

```text
initialize_database:
    requires database = Uninitialized
    ensures  database = Live
    effect   Write(database)

get_database:
    requires database = Live
    ensures  database = Live
    effect   Read(database)

take_database:
    requires database = Live
    ensures  database = Moved
    effect   Move(database)
```

Verification is modular:

1. a function body is checked against its own declared/inferred contract;
2. a caller must establish each callee `requires` predicate;
3. after successful return, the caller may assume the callee `ensures` predicates;
4. access conflicts continue to use `Read`/`Write`/`Move` summaries;
5. lifecycle state and access effects are related but remain distinct information.

This avoids:

```text
runtime undefined checks everywhere
```

and also avoids requiring:

```text
whole-program body analysis for ordinary library calls
```

The exact surface syntax — annotations, inferred contracts, or both — may be designed in a later effects/contracts phase.

The semantic model itself is closed here.

### Research lineage

This design belongs to the typestate family of static analyses.

Strom and Yemini's 1986 typestate work explicitly describes compile-time detection of semantically invalid state-dependent operations, including reading variables before initialization.

Vault later applied related state/protocol ideas directly to modular resource management, statically enforcing ordering constraints and leak freedom.

Plaid explored typestate-oriented programming as a first-class language paradigm, including explicit state change and permission-based tracking.

TypedNative does not copy any of these systems wholesale; they are prior art supporting the general strategy of representing resource protocols as statically checked state transitions.

---

## 24.3 Runtime representation of uninitialized program storage — open

If a global is declared:

```tn
let value: T
```

without initializer, the implementation must decide how much lifecycle metadata survives code generation.

Possible strategies include:

- raw reserved storage with no runtime tag when all state transitions are statically proven;
- an initialization-state flag only when dynamic control flow genuinely requires it;
- state representation optimized/elided after MIR analysis;
- specialized representations for partially initialized or in-place-constructed values.

The language semantics must not require runtime tagging when compile-time proof is sufficient.

This is primarily a representation/codegen question rather than an unresolved source-language semantic rule.

---

## 24.4 Global destruction — closed as a consequence of §24.2

Global/static destruction does not receive a separate ordered-destructor mechanism.

Instead, normal program termination is modeled as a synthetic contract boundary.

Conceptually:

```text
normal_program_exit:
    ensures ∀ s ∈ ProgramStorage:
        NeedsDrop<TypeOf(s)>
            ⇒ State(s) ∈ {
                Uninitialized,
                Moved,
                Dropped
            }
```

A `NeedsDrop` program-storage value that remains `Live` or `Initializing` on any normal exit path causes a compile-time error.

This is not a separate feature from §24.2.

It is the same resource-state contract machinery applied to the synthetic exit point of the program.

Consequently:

```text
initialization proof
ownership transfer
resource teardown
program shutdown
```

all use the same lifecycle + contracts infrastructure.

---

# 25. Design direction

Phase 45 deliberately keeps the language small.

Instead of introducing separate mechanisms for:

```text
global
mutable global
lazy global
static global
module init
module destructor
shutdown ordering
```

TypedNative builds the semantics from a small number of orthogonal concepts:

```text
binding
+
scope
+
storage duration
+
declaration identity
+
physical storage identity
+
lifecycle state
+
resource-state contracts
+
read/write/move effects
+
type properties
```

The resulting architecture is:

```text
                 declaration
                      │
                      ▼
               DeclId / StaticDeclId
                      │
          physical compilation instance
                      │
                      ▼
               GlobalId / StaticId
                      │
                      ▼
        Uninitialized → Initializing → Live
                                      │
                                  ┌───┴────┐
                                  ▼        ▼
                                Moved    Dropped

Function boundary:
    requires <state predicates>
    effects  <read/write/move>
    ensures  <state predicates>

Normal program exit:
    synthetic postcondition over ProgramStorage
```

This preserves explicit execution, avoids hidden module-order semantics, enables modular compile-time verification, and lets initialization, concurrency analysis, ownership transfer, and deterministic resource obligations share one coherent infrastructure.

---

# 26. Prior art and references

The references below are informative rather than normative.

1. Robert E. Strom and Shaula Yemini. **“Typestate: A Programming Language Concept for Enhancing Software Reliability.”** IEEE Transactions on Software Engineering, SE-12(1), 1986.  
   https://research.ibm.com/publications/typestate-a-programming-language-concept-for-enhancing-software-reliability

2. Robert DeLine and Manuel Fähndrich. **“Enforcing High-Level Protocols in Low-Level Software.”** PLDI 2001. The Vault programming language statically enforces resource-management protocols and resource leak freedom.  
   https://www.microsoft.com/en-us/research/publication/enforcing-high-level-protocols-in-low-level-software/

3. Manuel Fähndrich and Robert DeLine. **“Adoption and Focus: Practical Linear Types for Imperative Programming.”** PLDI 2002. Further work on protocol/resource-state checking in Vault.  
   https://www.microsoft.com/en-us/research/publication/adoption-and-focus-practical-linear-types-for-imperative-programming/

4. Jonathan Aldrich et al. **Plaid / Typestate-Oriented Programming.** Plaid treats changing typestate as a first-class language concept and combines it with permission-based reasoning.  
   https://www.cs.cmu.edu/~aldrich/plaid/index.html

5. Rust Reference. **Static items.** Rust documents that static items do not run `drop` at program termination; TypedNative intentionally chooses a different rule by making unresolved `NeedsDrop` program-storage a compile-time lifecycle obligation rather than introducing implicit global destruction order.
   https://doc.rust-lang.org/reference/items/static-items.html
