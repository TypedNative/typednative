# TypedNative — Design: Structural Metaprogramming, Meta Evaluation, and Build Generation

## Status

**Revision:** 1  
**Purpose:** define TypedNative's compile-time architecture without turning the type checker into a general interpreter.

This design separates three fundamentally different mechanisms:

```text
A — Structural Type System
    compiler-owned reasoning
    no arbitrary user-code execution

B — Meta Evaluation
    arbitrary deterministic computation over explicit inputs
    produces values
    sandboxed and resource-bounded

C — Build Generation
    explicit generation of declarations/modules/types
    sandboxed, capability-based, dependency-tracked
```

The central invariant is:

> **The TypedNative type checker never executes arbitrary user code. Structural reasoning is compiler-owned; Meta and Build run in explicit, sandboxed, dependency-tracked evaluation contexts whose resolved outputs become inputs to later semantic analysis.**

---

# 1. Design Goals

The compile-time model should support:

```text
generic specialization
type-property queries
reflection over known structure
type-pack expansion
constant generation
perfect-hash tables
platform-dependent constants
schema-driven generation
attribute-driven generation
ECS metadata
serialization metadata
code generation
incremental compilation
responsive tooling
```

without inheriting the failure modes of unrestricted compile-time execution:

```text
type checking invoking arbitrary user code
LSP needing to execute code to know basic signatures
hidden filesystem/network dependencies
non-terminating compile-time programs
unbounded structural expansion
cache invalidation bugs
opaque dependency cycles
```

---

# 2. Core Separation

The three compile-time layers serve different purposes.

```text
A — Structural Type System
    asks facts already known by the compiler
    specializes based on those facts
    structurally expands finite type information

B — Meta Evaluation
    executes arbitrary user logic
    produces values
    may feed later const parameters
    does not directly generate declarations

C — Build Generation
    executes arbitrary generator logic
    may generate declarations/types/modules
    runs before dependent declarations are type-checked
```

---

# 3. Layer A — Structural Type System

Layer A is not an interpreter.

It consists only of compiler-known structural operations.

Subdivisions:

```text
A1 — Structural Properties and Constraints
A2 — Structural Selection and Expansion
```

---

# 4. A1 — Structural Properties

Examples:

```text
T.Copyable
T.Movable
T.TriviallyRelocatable
T.FixedAddress
T.FixedAfterPin
T.NeedsDrop

T.Size
T.Align
T.Fields
T.Attributes
T.Interfaces
T.GenericArguments
```

These are compiler-owned metadata queries.

They must have:

```text
fixed semantics
fixed documentation
fixed signatures
no user-code execution
no runtime dispatch
full LSP visibility
```

---

# 5. Structural Property Syntax

Prefer property-like syntax:

```ts
T.Copyable
T.Movable
T.TriviallyRelocatable
T.FixedAddress
T.NeedsDrop

T.Size
T.Align
T.Fields
```

over function-like syntax:

```ts
T.is_movable()
T.size()
```

because these are not ordinary functions.

They are structural facts.

---

# 6. `where` — Structural Input Constraints

`where` is the preferred syntax for generic constraints based on compiler-derived properties.

```ts
function relocate<T>(
    write dst: T,
    move src: T
)
where T.Movable
{
    ...
}
```

For trivial relocation:

```ts
function relocate_trivial<T>(
    write dst: T,
    move src: T
)
where T.TriviallyRelocatable
{
    ...
}
```

Benefits:

```text
constraint visible in signature
error reported at call site
LSP can display requirements without instantiation
no hidden control-flow error inside implementation
```

---

# 7. Structural Property Constraints Are Not Interfaces

Keep distinct:

```ts
function draw<T: Drawable>(read value: T)
```

and:

```ts
function relocate<T>(move value: T)
where T.Movable
```

Meaning:

```text
<T: Drawable>
    nominal/interface conformance

where T.Movable
    compiler-derived structural property
```

Do not model `Movable`, `TriviallyRelocatable`, or `FixedAddress` as user-implemented interfaces.

---

# 8. Type Predicates

Reusable structural formulas may be declared:

```ts
type predicate PlainData<T> =
    T.Copyable &&
    T.TriviallyRelocatable &&
    !T.NeedsDrop;
```

Example composition:

```ts
type predicate DenseCompatible<T> =
    PlainData<T> &&
    !T.FixedAddress;
```

Use:

```ts
function store<T>(value: T)
where DenseCompatible<T>
{
    ...
}
```

---

# 9. Type Predicate Grammar Is Restricted

Type predicates may contain only structural expressions such as:

```text
compiler-known property query
boolean literal
!
&&
||
parentheses
other type predicates
interface satisfaction
const comparisons over compiler-known values
```

They may not contain:

```text
loops
arbitrary function calls
Meta calls
Build calls
I/O
mutation
recursion
runtime values
```

---

# 10. Type Predicate Dependency DAG

References between type predicates must form a DAG.

```text
PlainData
    ↓
DenseCompatible
    ↓
DenseEcsComponent
```

Cycles are rejected at declaration resolution.

```text
A → B → C → A
```

Diagnostic:

```text
error: type predicate dependency cycle

A
  → B
  → C
  → A
```

Normative rule:

> Type predicate dependencies are checked for acyclicity when declarations are resolved, never lazily at point of use.

---

# 11. A2 — `when`

`when` performs structural compile-time selection.

```ts
function relocate<T>(
    write dst: T,
    move src: T
)
where T.Movable
{
    when (T.TriviallyRelocatable) {
        raw_memmove(dst, src);
    } else {
        T.move_into(dst, src);
    }
}
```

`when` is not a compile-time `if`. It is a distinct structural construct.

---

# 12. `when` vs `if`

Reserve meanings:

```text
if
    runtime boolean control flow

match
    runtime pattern control flow

when
    structural compile-time selection
```

`when` is reserved exclusively for Layer A.

---

# 13. `when` Is Exhaustive

Every `when` chain must end with `else`.

Valid:

```ts
when (T.TriviallyRelocatable) {
    ...
} else when (T.Movable) {
    ...
} else {
    compile_error("T is not movable");
}
```

Invalid:

```ts
when (T.Copyable) {
    ...
}
```

Reason:

```text
silent structural omission is too error-prone
```

This is especially important inside `for type`.

---

# 14. `when` Predicate Domain

Initially:

```text
T.Copyable
T.Movable
T.TriviallyRelocatable
T.FixedAddress
T.FixedAfterPin
T.NeedsDrop

!predicate
predicate && predicate
predicate || predicate
```

Future extensions must remain:

```text
compiler-known
structural
decidable
non-executable
```

---

# 15. `for type`

`for type` performs **Structural Unrolled Iteration**.

```ts
for type Field of T.Fields {
    serialize_field<Field>(value, out);
}
```

This is not runtime iteration, interpreter execution, or homogeneous loop typing. It is finite structural expansion.

---

# 16. Structural Unrolled Iteration

Conceptually:

```text
T.Fields = [A, B, C]
```

then:

```ts
for type Field of T.Fields {
    BODY<Field>
}
```

expands structurally into:

```text
BODY<A>
BODY<B>
BODY<C>
```

Each expansion may resolve a different projected type.

```text
A.Type = string
B.Type = u32
C.Type = Position
```

Therefore the body is **heterogeneously typed per expansion**.

---

# 17. `for type` Domains

Initially valid domains:

```text
T.Fields
Tuple.Elements
Enum.Variants
TypePack
GenericArguments
```

Potential future domains:

```text
Interface.Methods
Attribute lists
compiler-owned structural sets
```

The iteration domain must always be finite, compiler-known, structural, and fully enumerable.

---

# 18. Structural Expansion Budgets

`for type` must be resource-bounded.

Recommended limits:

```text
StructuralExpansionDepth
StructuralExpansionBudget
GenericInstantiationBudget
```

This prevents both deep recursion and wide combinatorial explosion.

---

# 19. Layer A Never Executes User Code

Normative rule:

> Layer A never executes arbitrary user code.

A may consume compiler-known properties, compiler-known structural sequences, other structural predicates, and resolved constants, but may not invoke Meta functions, Build generators, arbitrary user functions, or runtime functions.

---

# 20. Layer B — Meta Evaluation

Layer B executes arbitrary user code during compilation. Its purpose is value computation.

Examples:

```text
lookup tables
perfect-hash data
precomputed constants
platform-specific numeric constants
domain validation
deterministic data preprocessing
```

---

# 21. Meta Function Syntax

```ts
meta function make_crc_table() -> [u32; 256] {
    ...
}
```

Use:

```ts
const CRC_TABLE = make_crc_table();
```

Meta must remain visibly distinct from ordinary runtime code.

---

# 22. Layer B Produces Values, Not Declarations

Layer B may produce:

```text
integers
floats
strings
arrays
tuples
struct values
enum values
compile-time containers
resolved const-generic parameters
```

It may not directly create new struct, enum, function, module, field, variant, or generic-parameter declarations.

Those belong to Layer C.

---

# 23. Meta May Feed Later Const Parameters

A resolved top-level Meta constant may parameterize a later declaration.

```ts
meta function compute_buffer_size(
    target: Target,
    features: Features
): usize {
    ...
}

const BUFFER_SIZE: usize =
    compute_buffer_size(target, feature_flags);

const BUFFER: [u8; BUFFER_SIZE] =
    [0; BUFFER_SIZE];
```

The key requirement is staging.

---

# 24. Topological Meta Constant Rule

> A top-level constant with a statically declared const-compatible type may be initialized by Meta Evaluation and used by declarations that are topologically later in the compile-time dependency graph, provided the constant is fully resolved before any dependent type expression is type-checked.

Conceptually:

```text
Meta execution
    ↓
resolved const BUFFER_SIZE = 16384
    ↓
later declaration sees:
    [u8; 16384]
```

---

# 25. Meta Signatures May Not Depend on Unresolved Meta Execution

Forbidden:

```ts
meta function table_size() -> usize {
    ...
}

meta function build_table() -> [u32; table_size()] {
    ...
}
```

Resolve the scalar const first, then use it in a later declaration.

---

# 26. Layer B May Indirectly Influence the Type Graph

Layer B does not generate type declarations, but a resolved const may later participate in:

```text
array lengths
SIMD lane counts
matrix dimensions
const generic arguments
alignment constants
other const-parametric type constructors
```

Normative rule:

> Layer B may influence later type instantiations only through already-resolved, staged const values.

---

# 27. Meta Evaluation Is Deterministic and Has No Ambient Authority

Layer B can depend only on:

```text
explicit value arguments
explicit type arguments
explicit const arguments
compiler-known structural metadata
other Meta results
target/config values passed explicitly
```

It cannot access:

```text
filesystem
network
clock
randomness
process state
environment variables
OS APIs
FFI
```

---

# 28. Meta Resource Limits

Meta evaluation is resource-bounded.

```text
MetaStepLimit
MetaRecursionLimit
MetaMemoryLimit
MetaEvaluationCountLimit
```

Exceeding a budget is a deterministic compilation error, not a hang.

---

# 29. Layer C — Build Generation

Layer C performs explicit build-time generation.

It may generate:

```text
types
structs
enums
functions
modules
declarations
constants
static data
attribute-driven declarations
schema-derived declarations
```

This runs before dependent declarations are type-checked.

---

# 30. Build Generator Syntax

Conceptual example:

```ts
build generator Protocol(
    input schema: File,
    input target: Target
) {
    ...
}
```

The important distinction is semantic:

```text
Build generation creates declarations.
Meta evaluation creates values.
```

---

# 31. Layer C Uses Explicit Capabilities

Layer C may access external state only through declared capability objects.

```ts
build input schema = file("protocol.json");
build input target = target();
build input commands = items_with_attribute(@command);
```

The generator receives those objects explicitly.

---

# 32. No Ambient Authority

Normative rule:

> Meta and Build execution environments expose no ambient authority.

For Layer B:

```text
no external capabilities at all
```

For Layer C:

```text
only explicitly declared capabilities
```

There is no unrestricted filesystem/environment/network/process API inside Meta/Build execution.

---

# 33. Object-Capability Model

Instead of:

```ts
std.fs.read("schema.json")
```

use:

```ts
schema.read_text()
```

where `schema` is a capability supplied by the compiler because it was declared as an input.

---

# 34. Network Is Out of Scope for v1 Build Generation

TypedNative v1 Build Generation should not expose network access.

Downloads belong to package management/build orchestration before compilation.

---

# 35. Declared vs Observed Dependencies

Layer C tracks:

```text
DeclaredInputSet
ObservedDependencySet
```

Meaning:

```text
DeclaredInputSet
    what the generator is allowed to access

ObservedDependencySet
    what it actually accessed in the last successful run
```

This supports sandbox enforcement and fine-grained incremental invalidation.

---

# 36. Dynamic Dependencies

A generator may conditionally observe different dependencies.

```ts
if (target.os == .Windows) {
    query_windows_types();
} else {
    query_linux_types();
}
```

The dependency set can change between runs.

Normative rule:

> The observed dependency graph is dynamic and must be re-recorded after every successful generator execution.

---

# 37. Dependency Revalidation

Conceptual algorithm:

```text
load last successful cache entry
        ↓
revalidate previously observed dependencies
        ↓
if all valid:
    reuse result

if any invalid:
    rerun generator
        ↓
record new observed dependency set
        ↓
replace old dependency edges transactionally
```

Dependencies no longer observed must be removed.

---

# 38. Transactional Evaluation

Meta/Build evaluation must be transactional.

```text
begin evaluation

collect:
    output
    diagnostics
    observed dependencies
    generated declarations

if success:
    commit atomically

if failure:
    discard new outputs
    preserve prior valid state where appropriate
```

---

# 39. Layer C v1 Restriction on Generator Generation

For TypedNative v1:

> Build Generators may generate ordinary declarations, but generated output may not declare new Meta function definitions, Build Generator definitions, or new build-input declarations.

Allowed generated declarations:

```text
struct
enum
interface
function
const
static data
ordinary module contents
```

Forbidden generated declarations in v1:

```text
new meta function definition
new build generator definition
new build capability/input declaration
```

This prevents unbounded generator-generating-generator expansion.

---

# 40. Compile-Time Worklist

Compile-time resolution is not a single pass.

It is an iterative worklist over a unified dependency graph.

```text
loop:
    resolve every ready A/B/C query

    if C produced ordinary declarations:
        add them to the graph
        discover new dependencies

    if new resolvable work exists:
        continue

    if unresolved work remains:
        detect/report cycle or missing dependency

    otherwise:
        break
```

---

# 41. Unified Compile-Time Dependency Graph

A, B, and C participate in one query/dependency graph.

Possible query nodes:

```text
ResolveDecl(Foo)
FieldsOf(Foo)
LayoutOf(Foo)
Property(Foo, Movable)
Property(Foo, TriviallyRelocatable)

EvaluateMeta(M)
EvaluateConst(N)

RunGenerator(G)
GeneratedDeclarations(G)
```

---

# 42. Structural Queries Participate in the Same Graph

Normative rule:

> Structural queries requested while resolving Meta or Build declarations participate in the same compile-time dependency graph.

Example:

```ts
meta function compute_size<T>() -> usize {
    return T.Size;
}

const N = compute_size<Foo>();

struct Foo {
    data: [u8; N];
}
```

Dependency cycle:

```text
N
 → Foo.Size
 → layout(Foo)
 → Foo.data
 → N
```

This is a normal compile-time dependency cycle.

---

# 43. Cycle Diagnostics

Do not invent separate categories such as reflection recursion or layout recursion when the underlying issue is a graph cycle.

Example:

```text
error: compile-time dependency cycle

BUFFER_SIZE
  → requires layout(Buffer)
  → requires type of Buffer.data
  → requires BUFFER_SIZE
```

---

# 44. Compile-Time Convergence Budgets

The worklist is resource-bounded.

Recommended limits:

```text
MaxMetaEvaluations
MaxGeneratedDeclarations
MaxGeneratedBytes
MaxCompileTimeDependencyNodes
MaxCompileTimeWorklistSteps
```

Reserve `MaxGenerationRounds` for future versions if recursive generator-definition generation is ever allowed.

---

# 45. Invocation Matrix

| Caller | A | B | C | External capabilities |
|---|---:|---:|---:|---:|
| A1 structural properties/predicates | yes | no | no | no |
| A2 `when` / `for type` | yes | no | no | no |
| B Meta Evaluation | yes | yes | no | no |
| C Build Generation | yes | yes | yes* | declared only |

`C → C` means consuming outputs of already-declared generators through tracked dependencies. It does not mean dynamically defining new generator declarations in v1.

---

# 46. Invalid Cross-Layer Calls

Invalid:

```ts
type predicate Fast<T> =
    meta_analyze<T>();
```

Invalid:

```ts
function foo<T>()
where meta_validate<T>()
{
}
```

Invalid:

```ts
when (meta_decision<T>()) {
    ...
} else {
    ...
}
```

Diagnostic:

```text
error: Meta function cannot be used in structural type reasoning

`where` / `when` / type predicate must be resolvable
without executing user code.
```

---

# 47. B May Not Call C

Layer B cannot call Build Generation.

Reason:

```text
B → C → declarations → type graph
```

would collapse the staging boundary.

---

# 48. Cache Key for Generic Meta Functions

Meta cache identity must include:

```text
function identity
resolved type arguments
resolved const arguments
resolved value arguments
target
feature/configuration set
compiler semantic version
```

Example:

```ts
meta function foo<T, const N: usize>(
    value: u32
) -> usize
```

These are distinct instances:

```ts
foo<u32, 4>(10)
foo<u64, 4>(10)
foo<u32, 8>(10)
```

---

# 49. Type Arguments Use Semantic Identity

Cache keys must not use source strings such as:

```text
"Vec<User>"
```

Use compiler semantic identity:

```text
DefId
TyId
Substs
canonical type fingerprint
```

Conceptually:

```text
Instance {
    DefId,
    Substs [
        Type(User#123),
        Const(4)
    ]
}
```

---

# 50. Meta Cache Entry

Conceptual structure:

```text
MetaCacheEntry {
    instance: {
        function_id
        type_arguments
        const_arguments
        value_arguments
        target
        features
        compiler_semantic_version
    }

    result

    observed_dependencies
}
```

---

# 51. Build Generator Cache Entry

Conceptual structure:

```text
BuildCacheEntry {
    generator_instance

    generated_output

    declared_inputs

    observed_dependencies

    compiler_context_fingerprint
}
```

Observed dependencies are replaced transactionally after a successful rerun.

---

# 52. Query-Based Compiler Architecture

The compiler should evolve toward a query model.

Examples:

```text
NameResolution(symbol)
TypeOf(decl)
FieldsOf(type)
LayoutOf(type)
TypeProperty(type, property)
HIR(function)
MIR(function)
GenericInstance(def, substs)

MetaResult(instance)
BuildResult(generator)
```

Queries should be:

```text
memoizable
dependency-tracked
incrementally invalidated
cycle-detectable
```

---

# 53. Query Architecture Is an Implementation Principle

The language specification should not require a specific library or framework.

It should require architectural behavior:

> Compiler and build-generation queries should be dependency-tracked, memoizable, cycle-detectable, and incrementally invalidated.

Implementations may use a custom query engine, Salsa-like architecture, or another equivalent system without changing language semantics.

---

# 54. Compile-Time Pipeline

```text
                    SOURCE
                      │
                      ▼
             Parse declaration shells
                      │
                      ▼
            Build initial query graph
                      │
                      ▼
        ┌─────────────────────────────┐
        │ COMPILE-TIME WORKLIST       │
        │                             │
        │ Resolve ready queries:      │
        │   A structural queries      │
        │   B meta evaluations        │
        │   C build generators        │
        │                             │
        │ C may add ordinary decls    │
        │                             │
        │ discover new dependencies   │
        │                             │
        │ repeat until converged      │
        └──────────────┬──────────────┘
                       │
            cycle/budget validation
                       │
                       ▼
              Normal semantic analysis
                       │
                A queried as needed
                       │
                       ▼
                Type Checking
                       │
                       ▼
              Monomorphization
                       │
                       ▼
                     MIR
                       │
                       ▼
                   Codegen
```

Layer A remains available during normal type checking as a query subsystem.

---

# 55. Fixed-Point Rule

Compile-time resolution proceeds until no new resolvable work remains.

```text
repeat:
    evaluate ready nodes
    incorporate successful generated output
    add newly discovered query nodes
    update dependency edges
until:
    graph reaches a stable state
```

If unresolved nodes remain, report dependency cycle, missing dependency, resource limit, or generator error.

---

# 56. Structural Introspection Example

Serialization can often remain entirely in Layer A.

```ts
function serialize<T>(
    read value: T,
    write out: Serializer
)
{
    for type Field of T.Fields {
        when (Field.Type.Serializable) {
            serialize_field<Field>(value, out);
        } else {
            compile_error(
                "Field is not serializable"
            );
        }
    }
}
```

No Meta interpreter is required.

---

# 57. ECS Example

```ts
type predicate DenseCompatible<T> =
    T.Movable &&
    !T.FixedAddress;

function migrate<T>(
    write dst: T,
    move src: T
)
where DenseCompatible<T>
{
    when (T.TriviallyRelocatable) {
        raw_memmove(dst, src);
    } else {
        T.move_into(dst, src);
    }
}
```

This is purely structural.

---

# 58. Meta Value Example

```ts
meta function make_crc_table() -> [u32; 256] {
    ...
}

const CRC_TABLE = make_crc_table();
```

The type is known before execution. The value is produced by Meta.

---

# 59. Meta Const-Parameter Example

```ts
meta function buffer_size(
    target: Target,
    features: Features
): usize {
    ...
}

const BUFFER_SIZE: usize =
    buffer_size(target, features);

const BUFFER: [u8; BUFFER_SIZE] =
    [0; BUFFER_SIZE];
```

`BUFFER_SIZE` is resolved before the array declaration is type-checked.

---

# 60. Build Generation Example

```ts
build input schema = file("protocol.json");

build generator Protocol(schema) {
    ...
}
```

The generator may emit declarations such as:

```ts
struct Request {
    ...
}

struct Response {
    ...
}
```

Consumers are type-checked only after the generated declarations are incorporated into the query graph.

---

# 61. Attribute Query Example

Instead of a raw project scan:

```ts
scan_annotated_functions("@command")
```

prefer an explicit tracked query/capability:

```ts
build input commands =
    items_with_attribute(@command);
```

The build graph now knows that the generator depends on the semantic set of `@command` declarations.

---

# 62. Build Determinism

Build output should depend only on:

```text
generator code
explicit arguments
declared capabilities
observed dependencies
compiler/language semantic version
target
feature/configuration set
```

No hidden ambient state is permitted.

---

# 63. Tooling Guarantees

Layer A:

```text
full static tooling
no execution needed
autocomplete complete
hover/documentation fixed
constraints visible before instantiation
```

Layer B:

```text
signature known statically
result value may require evaluation
LSP may cache evaluated values
type shape already known/staged
```

Layer C:

```text
generated declarations may require generator execution
LSP may run/reuse generator cache
dependency graph is explicit
generated AST can be indexed as normal declarations
```

---

# 64. Documentation Requirements for Structural Builtins

Every compiler-owned property/query must have:

```text
stable name
static type/signature
documentation
observable semantic definition
example
central registry entry
tests
```

Tooling should never need to reverse-engineer compiler behavior to document `T.Movable`, `T.Size`, or `T.Fields`.

---

# 65. Extension Policy

Compiler-owned structural properties should not be dynamically extensible by ordinary plugins.

A plugin may add:

```text
lints
diagnostics
code actions
attribute consumers
build tooling
```

but not silently add new fundamental `T.SomeProperty` semantics to the official language.

---

# 66. Core Invariants

1. The type checker never executes arbitrary user code.
2. Layer A is entirely compiler-owned and structural.
3. `where` expresses structural input constraints.
4. `when` expresses structural exhaustive selection.
5. Every `when` chain has a final `else`.
6. `for type` is finite heterogeneous structural unrolling.
7. `for type` is resource-bounded.
8. Type predicates form an acyclic dependency graph.
9. Layer B executes user code but produces values, not declarations.
10. Layer B has no ambient authority.
11. Layer B is deterministic over explicit inputs.
12. Layer B is bounded by step/recursion/memory budgets.
13. Layer B may produce resolved top-level const values used by later const-parametric declarations.
14. A Meta function's own signature may not depend on unresolved Meta execution.
15. Layer C may generate declarations/types/modules.
16. Layer C receives only explicitly declared external capabilities.
17. Layer C has no ambient authority.
18. Layer C v1 cannot generate new Meta or Build definitions.
19. A/B/C participate in one compile-time dependency/query graph.
20. Structural queries issued during B/C resolution use the same dependency graph.
21. Compile-time dependency cycles are reported uniformly.
22. Compile-time resolution is an iterative worklist/fixed-point process.
23. Generated output is committed transactionally.
24. Observed dynamic dependencies are re-recorded after successful generator execution.
25. Obsolete dependency edges are removed.
26. Generic Meta cache keys include type, const, and value arguments.
27. Type arguments use semantic identity, not textual names.
28. Network access is unavailable to Build Generation in v1.
29. Structural properties are not user-implemented interfaces.
30. Tooling guarantees differ explicitly between A, B, and C.

---

# 67. Recommended Vocabulary

Use:

```text
Structural Type System
Structural Property
Type Predicate
where
when
for type

Meta Evaluation
meta function

Build Generation
build generator
build input

DeclaredInputSet
ObservedDependencySet
Compile-Time Worklist
Compile-Time Dependency Graph
```

Avoid using `comptime` as the umbrella concept.

---

# 68. Final Design Principle

> TypedNative should not have a magical "compile-time mode" where ordinary language execution becomes part of type checking.

Instead:

```text
STRUCTURAL
    compiler-owned reasoning

META
    bounded deterministic value computation

BUILD
    explicit declaration generation
```

The staging rule is:

```text
arbitrary user execution
    may prepare stable inputs for later semantic analysis

but

type checking itself
    never invokes arbitrary user execution
```

This gives TypedNative powerful metaprogramming while preserving predictable typing, strong tooling, explicit dependency tracking, reproducible builds, bounded compile-time execution, and a clean separation between language semantics and code generation.
