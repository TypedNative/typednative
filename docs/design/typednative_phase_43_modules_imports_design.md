# TypedNative — Phase 43 Design
## Files, Namespaces, Imports & Module Visibility

**Status:** Proposed / design-ready  
**Phase:** 43  
**Depends on:** Phase 2 (Name Resolution), Phase 22 (Generics), Phase 40 (trusted boundary), Phase 42 (Structural Metaprogramming)  
**Primary goal:** multi-file compilation with explicit, non-transitive dependencies and stable declaration identity.

---

# 1. Goal

Phase 43 introduces the first real multi-file compilation model for TypedNative.

The core rule is:

> Every `.tn` source file defines exactly one namespace. `import` creates only a lexical binding to a module or declaration that already exists with a unique identity.

Phase 43 does **not** introduce package registries, semantic versioning, dependency fetching, lockfiles, workspaces, or arbitrary path mappings. Those belong to the next package/dependency phase.

The design deliberately avoids:

```text
re-export chains
wildcard imports
implicit transitive visibility
runtime module objects
module initialization side effects
filesystem-relative ../../ imports
source-level module declarations
```

The result should make source dependencies visible from the importing file itself.

---

# 2. Design Principles

Phase 43 is governed by the following principles.

## 2.1 File is physical; namespace is semantic

A `.tn` file is the source unit.

Its logical source-root-relative path determines its namespace.

Example:

```text
src/
├── main.tn
├── math.tn
└── render/
    ├── camera.tn
    └── mesh.tn
```

defines:

```text
main
math
render.camera
render.mesh
```

No declaration such as:

```ts
module render.camera;
```

is required or allowed in Phase 43.

## 2.2 Import is a lexical binding

This:

```ts
import render.camera;
```

does not create a copy of the module.

It creates a local binding:

```text
camera -> ModuleId(...)
```

Likewise:

```ts
import render.camera.Camera;
```

creates:

```text
Camera -> DefId(...)
```

The imported declaration keeps its original identity.

## 2.3 Import visibility is non-transitive

If:

```text
A imports B
B imports C
```

then:

```text
A sees B's exported declarations
A does not automatically see C
```

If A uses C, A must import C directly.

This is a deliberate architectural rule:

> Imports reveal dependencies instead of hiding them.

## 2.4 No re-export

Phase 43 has no:

```ts
export import ...
```

and no equivalent public forwarding mechanism.

A declaration belongs to the source file where it is defined.

If a consumer needs:

```text
std.math
```

it imports `std.math` directly.

This applies equally to standard-library and application modules.

## 2.5 No wildcard import

Phase 43 does not support:

```ts
import math.*;
```

or:

```ts
import math.vector.*;
```

All imports are explicit module or declaration bindings.

This keeps name resolution, dependency tracking, LSP, refactoring, incremental invalidation, and diagnostics predictable.

## 2.6 Module paths use `.` only

Source-level module paths use `.`.

Examples:

```ts
import std.math;
import render.camera;
import engine.scene.World;
```

Filesystem separators never appear in source module paths.

The loader maps logical paths to platform paths.

---

# 3. Scope

Phase 43 includes:

```text
ModuleId
ModulePath
SourceRoot
file -> namespace mapping
module graph discovery
imports
import aliases
direct declaration imports
top-level export visibility
cross-module name resolution
qualified dot paths
cycle diagnostics
module-aware symbol identity
module-aware codegen mangling
standard-library logical root
extension-method visibility rules
module graph freeze before semantic generation
```

Phase 43 does not include:

```text
package manifest
external dependencies
package registry
semver
lockfile
workspaces
multiple configurable logical roots
TypeScript-style path aliases
runtime statics/module initialization
stable public ABI
dynamic library import
package-private visibility
member-level public/private redesign
```

Those belong to later phases.

---

# 4. Fundamental Entities

Recommended compiler entities:

```rust
pub struct ModuleId(u32);
pub struct SourceRootId(u32);

pub struct ModulePath {
    pub segments: Vec<Symbol>,
}

pub struct ModuleData {
    pub id: ModuleId,
    pub path: ModulePath,
    pub source: SourceId,
    pub imports: Vec<ImportDecl>,
    pub exports: ExportMap,
}

pub struct ModuleGraph {
    pub modules: IndexVec<ModuleId, ModuleData>,
    pub by_path: FxHashMap<ModulePath, ModuleId>,
}
```

Each source-level declaration retains its normal `DefId`.

`DefData` gains module ownership:

```rust
pub struct DefData {
    pub kind: DefKind,
    pub name: Symbol,
    pub span: Span,
    pub parent: Option<DefId>,
    pub module: ModuleId,
    pub ty: Option<TyId>,
}
```

---

# 5. Source Root

Phase 43 has exactly one logical project source root.

Example:

```text
tn build src/main.tn
```

may establish:

```text
src/
```

as the logical source root.

Then:

```ts
import render.camera;
```

maps to:

```text
src/render/camera.tn
```

The exact CLI/root-discovery policy may evolve, but the semantic model is:

```text
SourceRoot + ModulePath -> SourceFile
```

Phase 44 may generalize this to multiple named logical roots.

---

# 6. File-to-Namespace Mapping

The mapping is deterministic.

Given:

```text
src/render/camera.tn
```

under source root:

```text
src/
```

the logical namespace is:

```text
render.camera
```

Given:

```text
src/math.tn
```

the logical namespace is:

```text
math
```

A file path determines its module identity.

There is no independent source declaration that may disagree with the path.

---

# 7. One File = One Namespace

Phase 43 freezes:

> One `.tn` file defines exactly one module/namespace.

Not supported:

```text
multiple files contributing declarations to the same module
partial modules
module fragments
```

This may be revisited in a later design if a concrete use case justifies it.

---

# 8. Valid Module Segments

Every logical path segment must be a valid TypedNative identifier.

Allowed:

```text
render
camera
asset_loader
math3d
```

Invalid:

```text
my-file
render camera
123module
```

The compiler must not silently normalize:

```text
my-file -> my_file
```

Instead it emits a diagnostic.

---

# 9. Filesystem Portability

Module identity must be portable across supported filesystems.

The compiler must reject source-root collisions that differ only by filesystem case rules.

Example:

```text
Math.tn
math.tn
```

cannot represent two distinct logical modules.

This should be diagnosed even on a case-sensitive host when the target/project intends cross-platform portability.

---

# 10. Import Grammar

Recommended Phase 43 grammar:

```text
import-decl :=
    'import' path ('as' IDENT)? ';'
```

Examples:

```ts
import std.math;
import render.camera;
import render.camera as cam;
import engine.world.World;
import engine.world.World as GameWorld;
```

No string-based module names:

```ts
import "render/camera.tn"; // not Phase 43
```

No relative filesystem syntax:

```ts
import ../../common.math; // invalid
```

---

# 11. Module Import

Example:

```ts
import render.camera;
```

This binds the final module segment:

```text
camera -> ModuleId(render.camera)
```

Usage:

```ts
let camera: camera.Camera;
```

An alias changes only the local binding:

```ts
import render.camera as cam;

let camera: cam.Camera;
```

The underlying module identity remains unchanged.

---

# 12. Direct Declaration Import

Example:

```ts
import engine.world.World;
```

This binds:

```text
World -> DefId(engine.world.World)
```

Usage:

```ts
let world: World;
```

Alias:

```ts
import engine.world.World as GameWorld;

let world: GameWorld;
```

Aliases never change nominal identity.

---

# 13. Qualified Access

A module binding participates in ordinary `.` resolution.

Example:

```ts
import std.math;

let value = math.sqrt(16.0);
```

Resolution proceeds conceptually as:

```text
math
    -> ModuleId(std.math)

math.sqrt
    -> DefId(std.math.sqrt)
```

A fully qualified logical path may also be resolved when the root is known:

```ts
std.math.sqrt(...)
```

Whether style tooling prefers module imports over fully qualified repetition is non-semantic.

---

# 14. Namespace Resolution

Phase 43 introduces a module namespace alongside the existing type/value namespaces.

Conceptually:

```text
Module Namespace
Type Namespace
Value Namespace
```

The parser does not encode the meaning of capitalization.

The resolver determines whether:

```text
foo.bar.baz
```

means:

```text
module.module.type
module.type.associated_item
value.field.field
type.associated_item
```

according to semantic context.

---

# 15. Import Binding Representation

Recommended internal form:

```rust
pub struct ImportBinding {
    pub local_name: Symbol,
    pub target: ImportTarget,
    pub span: Span,
}

pub enum ImportTarget {
    Module(ModuleId),
    Def(DefId),
}
```

An import never creates another `DefId` for the target.

---

# 16. Declaration Identity

Declaration identity is unique and independent of imports.

These:

```ts
import engine.world.World;
import engine.world.World as GameWorld;
```

refer to the same:

```text
DefId
TypeId
generic definition
runtime TypeInfo identity
reflection identity
```

The same applies across every importing module.

---

# 17. Export Visibility

Phase 43 introduces top-level `export`.

Example:

```ts
export struct Camera {
    ...
}

export function create_camera(): Camera {
    ...
}

function internal_projection_helper() {
    ...
}
```

Default:

```text
top-level declaration is private to its defining module
```

`export` means:

> The declaration may be referenced directly from another module.

It does not mean re-export or forwarding.

---

# 18. Why `export`, Not `public`

Phase 43 uses `export` specifically for module boundary visibility.

This leaves future member visibility free to use concepts such as:

```text
public
private
protected
```

without conflating module API visibility with class/struct member visibility.

Phase 43 does not redesign member visibility.

---

# 19. No Re-export

Invalid:

```ts
export import std.math;
```

Invalid:

```ts
export import std.math.sqrt;
```

Invalid:

```ts
export import engine.world.World;
```

A module may export only declarations it owns.

This intentionally prevents barrel/facade modules from hiding the real declaration owner.

---

# 20. Standard Library Must Be Imported Directly

Standard-library functionality follows ordinary import rules.

Example:

```ts
import std.math;
import std.algo;
import std.fs;
```

Usage:

```ts
let length = math.sqrt(value);

algo.sort(write values);

let file = fs.File.open(path)?;
```

A user module cannot re-export `std.math.sqrt` under another module.

Consumers must import the standard-library module they actually depend on.

---

# 21. `std` Logical Root

`std` is a reserved logical root.

This:

```ts
import std.math;
```

always refers to the TypedNative standard library.

User source code may not define or shadow the `std` root.

This prevents source packages from impersonating standard-library namespaces.

---

# 22. Builtins vs Standard Library

A compiler intrinsic does not need to be a global language builtin.

Example:

```ts
import std.math;

math.sqrt(x);
```

may resolve to a declaration whose codegen is recognized as:

```text
IntrinsicId::Sqrt
```

and lowered to:

```text
LLVM intrinsic
target instruction
libm fallback
```

The user-facing source still sees an ordinary `std.math` declaration.

This separation should be used to reduce unnecessary global builtins over time.

---

# 23. Minimal Prelude

Phase 43 keeps the existing synthetic prelude for language-core facilities.

Likely candidates:

```text
bool
integer primitive types
float primitive types
char
string
void
Optional
Result
```

General-purpose functionality should not be silently pre-imported.

Not automatic:

```text
sqrt
sin
cos
sort
Vec
Map
File
Path
```

Those belong to explicit standard-library imports.

---

# 24. Non-Transitive Import Rule

Given:

```ts
// a.tn
import b;
```

and:

```ts
// b.tn
import c;
```

then code in `a.tn` may reference:

```text
b.<exported item>
```

but may not reference declarations from `c` unless `a.tn` itself imports `c`.

This applies to types, functions, constants, extensions, future statics, and metadata helpers.

No imported dependency becomes visible transitively.

---

# 25. Extension Visibility

External extension methods are visible only when their defining module is directly imported into the consumer's lexical environment.

Example:

```ts
// formatting/user.tn
export extension User {
    function debug(read self): string {
        ...
    }
}
```

Consumer:

```ts
import formatting.user;

user.debug();
```

If:

```text
A imports B
B imports formatting.user
```

A does not automatically gain `User.debug`.

A must import `formatting.user` directly.

This prevents package-wide action-at-a-distance.

---

# 26. Extension Resolution

The method resolver should receive the set of extension definitions visible from:

```text
current module
+
direct imports
```

It must not scan the entire package/module graph for applicable extension methods.

This is important for deterministic method lookup, compile performance, refactoring, dependency clarity, and ambiguity diagnostics.

---

# 27. Module Discovery

Compilation starts from a root source.

Conceptually:

```text
root source
    ↓
parse imports
    ↓
resolve ModulePath -> source file
    ↓
load source
    ↓
parse imports
    ↓
repeat until graph closes
```

The result is a complete `ModuleGraph`.

Only then does ordinary cross-module semantic resolution proceed.

---

# 28. Compilation Pipeline

Recommended Phase 43 pipeline:

```text
root source
    ↓
source loading
    ↓
parse files
    ↓
discover imports recursively
    ↓
construct ModuleGraph
    ↓
detect module path collisions
    ↓
detect import cycles
    ↓
freeze ModuleGraph
    ↓
collect top-level definitions in all modules
    ↓
build export tables
    ↓
resolve imports
    ↓
resolve bodies
    ↓
type checking
    ↓
HIR
    ↓
CFG / MIR
    ↓
analyses
    ↓
codegen
```

This extends the existing two-stage resolver philosophy:

```text
collect items
then resolve bodies
```

to the whole compilation graph.

---

# 29. Import Cycles

Phase 43 rejects import cycles.

Example:

```text
a -> b -> c -> a
```

Diagnostic:

```text
E4303 import cycle

a imports b
b imports c
c imports a

cycle:
a -> b -> c -> a
```

The initial implementation deliberately chooses an acyclic module graph.

This may be reconsidered later, but only if compile-time generation, future statics, and initialization semantics can support cycles coherently.

---

# 30. Why Cycles Are Rejected Initially

Although declaration-only cycles can theoretically be resolved by multi-pass symbol collection, future language facilities complicate them:

```text
build generators
compile-time dependency queries
future globals/statics
runtime initialization
FFI linkage
```

Rejecting cycles now gives the compiler a simpler and more predictable dependency graph.

Relaxing a restriction later is safer than retroactively forbidding previously valid cyclic programs.

---

# 31. Imports Have No Runtime Semantics

This:

```ts
import render.camera;
```

does not instantiate a module object, run code, initialize globals, execute constructors, or trigger side effects.

Imports are compile-time namespace/dependency declarations only.

Module-level runtime initialization belongs to a later phase.

---

# 32. No Top-Level Execution

Phase 43 source files contain declarations/items, not arbitrary executable statements.

Valid:

```ts
export function init() {
    ...
}
```

Invalid:

```ts
init();
```

at module top level.

This preserves the rule that importing a module never causes execution.

---

# 33. Exported API Visibility Validation

An exported declaration cannot expose a private declaration in its externally visible signature.

Invalid:

```ts
struct Hidden {
}

export function create(): Hidden {
    ...
}
```

General rule:

> An exported API may not expose a declaration with lower module visibility than the API itself.

Opaque types may relax this in a future phase; Phase 43 has no such mechanism.

---

# 34. Standard Library Restrictions

Because re-export does not exist, standard-library origin is naturally preserved.

Consumers import `std` modules directly, and user modules cannot forward standard-library APIs under another module identity.

---

# 35. Compiler Intrinsic Mapping

The compiler may maintain a mapping:

```text
DefId -> IntrinsicId
```

for selected standard-library declarations.

Example:

```text
std.math.sqrt<f32>
    -> IntrinsicId::SqrtF32
```

This mapping is implementation-level.

Import aliases do not affect intrinsic recognition because identity is based on `DefId`.

---

# 36. Generics

Imports do not change generic semantics.

Example:

```ts
import std.collections.Vec;

function process(read values: Vec<i32>) {
}
```

Monomorphization uses:

```text
DefId(Vec) + generic substitutions
```

Alias:

```ts
import std.collections.Vec as List;
```

still produces the same `DefId(Vec)` for `List<i32>`.

---

# 37. TypeId and Reflection

Import aliases must never influence type identity.

These:

```ts
import engine.world.World;
import engine.world.World as GameWorld;
```

must produce identical `TypeId`, `TypeInfo`, reflection owner/module identity, and stable type metadata where applicable.

The canonical owner remains:

```text
engine.world.World
```

not the local alias.

---

# 38. Build Generators

Phase 42 build generators may generate declarations inside an already-known module.

They may not generate:

```text
new source modules
new import declarations
new module graph edges
new logical roots
```

in Phase 43.

Required order:

```text
discover imports
    ↓
freeze ModuleGraph
    ↓
run declaration generation inside known modules
```

This avoids recursive source-graph expansion and preserves deterministic compilation.

---

# 39. Generated Declarations

Generated declarations belong to the module in which the generator output is committed.

They receive ordinary `DefId`s and follow ordinary export visibility rules.

A generator cannot use generated declarations to retroactively alter source module dependencies.

---

# 40. Codegen Boundary

Phase 43 module boundaries are semantic, not mandatory backend translation-unit boundaries.

The compiler may initially lower:

```text
many source modules
    ↓
one semantic world
    ↓
one LLVM module / one C compilation unit
```

or an equivalent whole-program representation.

Phase 43 does not require:

```text
one source file -> one object file
```

This avoids prematurely freezing cross-module ABI and monomorphization ownership.

---

# 41. Symbol Mangling

Internal generated symbol identity should include enough information to avoid collisions across modules.

Conceptually:

```text
root/package identity
module identity
DefId
generic instance
```

The mangling format is not a stable public ABI.

---

# 42. Cross-Module Access Semantics

Modules do not alter the four semantic axes.

An imported function:

```ts
function mutate(write world: World)
```

retains exactly the same Type, Access, Storage, and ABI/Representation semantics across module boundaries.

Imports are name-resolution machinery only.

---

# 43. Cross-Module Storage Semantics

Moving a declaration into another source file must not change stack vs heap decisions, owned/region/traced choice, drop behavior, pinning, relocation, or GC metadata, except where code visibility legitimately changes optimization opportunities.

Module boundaries are not ownership boundaries.

---

# 44. Relative Paths

Phase 43 intentionally rejects filesystem-relative imports such as:

```text
../
../../
./
```

The initial model uses one logical source root.

Example:

```ts
import render.camera;
```

always resolves from that logical root.

This avoids encoding consumer file location into dependency identity.

---

# 45. Future Path Aliases

Named source roots/path aliases are explicitly deferred to the package/dependency phase.

Future configuration may support:

```toml
[paths]
render = "src/subsystems/render"
scene = "src/subsystems/scene"
shared = "../shared/src"
```

allowing:

```ts
import render.camera;
import scene.world;
import shared.geometry;
```

without `../../`.

Phase 43 must be designed so this can later generalize:

```text
ModuleId = LogicalRoot + RelativeModulePath
```

rather than depending on raw absolute filesystem paths.

---

# 46. Root Identity

Phase 43 has at least:

```text
project source root
std root
```

`std` is reserved.

The project root is implicit for local imports.

Phase 44 may add named roots for packages, workspace members, path aliases, generated source trees, and external dependencies.

---

# 47. No Import Side Effects

Because import is compile-time only, repeated imports are harmless.

Example:

```text
a -> std.math
b -> std.math
c -> std.math
```

all point to the same:

```text
ModuleId(std.math)
```

The compiler loads/resolves the module once per compilation graph.

Repeated import bindings do not imply repeated codegen or runtime initialization.

---

# 48. Duplicate Imports

Exact duplicate import declarations may be accepted with a warning and deduplicated internally.

Example:

```ts
import std.math;
import std.math;
```

Recommended behavior:

```text
warning: duplicate import of `std.math`
```

Two imports that bind different targets to the same local name are errors.

---

# 49. Alias Collisions

Invalid:

```ts
import std.math as util;
import std.algo as util;
```

Diagnostic:

```text
E4309 import alias `util` is already bound

first binding:
    std.math

conflicting binding:
    std.algo
```

---

# 50. Direct Import Collisions

Invalid:

```ts
import engine.world.World;
import editor.world.World;
```

without aliases.

The compiler must require disambiguation:

```ts
import engine.world.World as GameWorld;
import editor.world.World as EditorWorld;
```

---

# 51. Fully Qualified Paths

A direct fully qualified access may coexist with imports when the logical root is known.

Example:

```ts
import std.math;

let a = math.sqrt(x);
let b = std.math.sqrt(y);
```

Both resolve to the same declaration.

A style lint may prefer one form consistently, but semantics are identical.

---

# 52. Import Style

The language permits both:

```ts
import std.math;
math.sqrt(x);
```

and:

```ts
import std.math.sqrt;
sqrt(x);
```

No semantic distinction exists between importing a type and importing a function.

A future linter may prefer namespace imports for utility-heavy modules because they preserve visible origin:

```text
math.sqrt
algo.sort
fs.File
```

This remains style, not language semantics.

---

# 53. No Hidden Extension Propagation

Suppose:

```text
A imports B
B imports C
C defines exported extension methods
```

A does not receive C's extension methods.

Extension visibility follows direct lexical import visibility only.

---

# 54. Module Graph and Effects

Phase 43 does not turn module imports into runtime/effect dependencies.

However, the compiler may use the module graph for incremental invalidation, build ordering, diagnostic grouping, documentation generation, dependency visualization, and future cache keys.

The semantic effect system remains function-level.

---

# 55. Diagnostics

Reserve `E43xx` for module/import functionality.

Recommended codes:

```text
E4301 module not found
E4302 invalid module path
E4303 import cycle
E4304 duplicate/conflicting import binding
E4305 item is not exported
E4306 re-export is unsupported
E4307 exported API leaks private declaration
E4308 module path collision
E4309 import alias collision
E4310 ambiguous qualified path
E4311 generated import/module declaration not allowed
E4312 invalid source filename/module segment
E4313 reserved `std` root collision
E4314 top-level executable statement is not allowed
E4315 wildcard import is not supported
E4316 relative filesystem import is not supported
```

---

# 56. Diagnostic Examples

## Module not found

```text
E4301 module `render.camera` was not found

searched logical root:
    <project>/src

expected:
    src/render/camera.tn
```

## Private declaration

```text
E4305 `render.camera.build_projection_internal` is not exported

defined here:
    render/camera.tn:42
```

## Import cycle

```text
E4303 import cycle detected

render.camera
    -> scene.world
scene.world
    -> assets.loader
assets.loader
    -> render.camera
```

## Invalid re-export

```text
E4306 re-export is not supported

`export import` is intentionally unavailable.

Import the declaration directly from its defining module.
```

## Relative path

```text
E4316 filesystem-relative imports are not supported

invalid:
    ../../common/math

use the logical module path from the source root instead.
```

---

# 57. AST Changes

Recommended AST additions:

```rust
pub struct ImportDecl {
    pub path: Path,
    pub alias: Option<Symbol>,
    pub span: Span,
}

pub enum ItemVisibility {
    Module,
    Exported,
}

pub struct Item {
    pub visibility: ItemVisibility,
    pub kind: ItemKind,
    pub span: Span,
}
```

No AST `ModuleDecl` is needed.

No AST `ReExport` is needed.

---

# 58. Resolver Changes

Name resolution becomes module-aware.

Recommended high-level stages:

```text
1. module discovery
2. top-level declaration collection
3. export table creation
4. import target resolution
5. import binding insertion
6. body resolution
```

A `Res` may become:

```rust
pub enum Res {
    Module(ModuleId),
    Def(DefId),
    Err,
}
```

or modules may use a separate resolution type if that keeps existing invariants cleaner.

---

# 59. Export Table

Each module has an `ExportMap`.

Conceptually:

```rust
pub struct ExportMap {
    pub items: FxHashMap<Symbol, DefId>,
}
```

Only declarations owned by the current module may appear.

There is no imported target in an `ExportMap`.

This structurally enforces "no re-export".

---

# 60. SourceMap Integration

The existing `SourceMap` remains responsible for `SourceId`, path, line map, and span rendering.

Phase 43 adds:

```text
SourceId -> ModuleId
ModuleId -> SourceId
```

Module identity must not be inferred repeatedly from raw paths after graph construction.

---

# 61. Pretty Printer / Formatter

`pretty` and `tn fmt` must support:

```ts
import std.math;
import render.camera as cam;

export struct Camera {
}
```

Recommended formatting:

```text
imports grouped at the top of the file
one import per line
stable lexical sorting optional as formatter policy
```

Sorting is cosmetic and must not alter semantics.

---

# 62. Testing Strategy

At minimum:

```text
single local module import
nested module import
module alias
direct item import
item alias
private item rejection
exported item access
duplicate alias rejection
path collision
invalid filename
missing module
import cycle
reserved std collision
non-transitive import visibility
extension visibility only through direct import
same DefId through multiple aliases
same TypeId through multiple aliases
generic monomorphization identity across imports
build generator cannot add imports
no top-level execution
C backend cross-module codegen
LLVM backend cross-module codegen
```

---

# 63. Differential Tests

Both C and LLVM backends must compile the same multi-module program and produce equivalent behavior.

Cross-module semantics must not differ by backend.

---

# 64. Definition of Done

Phase 43 is complete when:

1. A TypedNative program may consist of multiple `.tn` files.
2. Every source file maps to one stable `ModuleId`.
3. Module paths derive from logical root + relative source path.
4. `import module.path;` works.
5. `import module.path as alias;` works.
6. `import module.path.Item;` works.
7. Direct imported declaration aliases preserve the same `DefId`.
8. `export` controls top-level cross-module visibility.
9. Re-export is rejected.
10. Wildcard imports are rejected.
11. Relative filesystem imports are rejected.
12. Import visibility is non-transitive.
13. Direct-import extension visibility is enforced.
14. Import cycles are diagnosed.
15. `std` is a reserved logical root.
16. Imported std declarations may map to compiler intrinsics by `DefId`.
17. Build generators cannot mutate the module graph.
18. Cross-module generics preserve identity and monomorphization semantics.
19. Cross-module `TypeId`/`TypeInfo` identity is stable within the build.
20. Both C and LLVM backends pass multi-module differential tests.
21. Module boundaries do not alter Access/Storage semantics.
22. No import has runtime execution semantics.

---

# 65. Non-Goals

Explicitly not part of Phase 43:

```text
package manifests
package registry
semantic version resolution
dependency fetching
lockfiles
workspace support
multiple user-defined logical roots
path aliases
package-level visibility
stable public ABI
dynamic linking
module initialization
global/static runtime storage
top-level execution
re-export
wildcard import
relative ../../ imports
separate object file per module
incremental compilation
```

---

# 66. Phase 44 Compatibility

Phase 43 must prepare for Phase 44 by defining module identity as:

```text
LogicalRoot + RelativeModulePath
```

rather than:

```text
absolute filesystem path
```

Phase 43 starts with:

```text
project root
std root
```

Phase 44 can later add:

```text
package roots
workspace roots
dependency roots
configured path aliases
generated roots
```

without changing import semantics.

---

# 67. Example Project

Filesystem:

```text
project/
└── src/
    ├── main.tn
    ├── render/
    │   └── camera.tn
    ├── scene/
    │   └── world.tn
    └── util/
        └── format.tn
```

`render/camera.tn`:

```ts
export struct Camera {
    fov: f32;
}

export function perspective(read camera: Camera): mat4 {
    ...
}

function validate_internal(read camera: Camera): bool {
    ...
}
```

`scene/world.tn`:

```ts
import render.camera;

export struct World {
    camera: camera.Camera;
}
```

`main.tn`:

```ts
import std.math;
import render.camera;
import scene.world.World;

function main() {
    let camera = camera.Camera {
        fov: math.PI / 3.0,
    };

    let world = World {
        camera,
    };
}
```

Every dependency is explicit at the use site.

---

# 68. Example — Alias Identity

```ts
import scene.world.World;
import scene.world.World as GameWorld;

function inspect(
    read a: World,
    read b: GameWorld
) {
}
```

`World` and `GameWorld` refer to the same declaration.

Conceptually:

```text
resolve(World)     = DefId(42)
resolve(GameWorld) = DefId(42)
```

There is no alias-generated type identity.

---

# 69. Example — Non-Transitive Dependency

`a.tn`:

```ts
import b;

function run() {
    b.call();
}
```

`b.tn`:

```ts
import c;

export function call() {
    c.work();
}
```

`a.tn` cannot use:

```ts
c.work();
```

unless it also contains:

```ts
import c;
```

---

# 70. Example — Extension Visibility

`formatting/user.tn`:

```ts
export extension User {
    function debug(read self): string {
        ...
    }
}
```

`tools.tn`:

```ts
import formatting.user;

export function inspect(read user: User) {
    print(user.debug());
}
```

`main.tn`:

```ts
import tools;

function main() {
    let user = User(...);

    tools.inspect(read user);

    user.debug(); // error: formatting.user not imported here
}
```

This preserves local control over method-set expansion.

---

# 71. Example — Standard Library Origin

Preferred:

```ts
import std.math;
import std.algo;

let d = math.sqrt(distance_squared);
algo.sort(write values);
```

Not supported:

```ts
// utility.tn
export import std.math.sqrt;
```

Consumers import `std.math` directly.

---

# 72. Example — Future Path Alias Compatibility

Phase 44 may later allow:

```toml
[paths]
render = "src/subsystems/render"
assets = "src/runtime/assets"
```

Then source remains:

```ts
import render.camera;
import assets.loader;
```

The Phase 43 import semantics do not change.

Only logical-root resolution changes.

---

# 73. Final Invariants

1. Every `.tn` source file defines exactly one namespace.
2. Source code contains no independent `module` declaration.
3. Module identity is logical-root-based, not absolute-path-based.
4. `import` creates a lexical binding only.
5. Imports never clone declarations.
6. Imports never create nominal identity.
7. Import aliases preserve the original `ModuleId`/`DefId`.
8. Visibility is non-transitive.
9. Re-export does not exist in Phase 43.
10. Wildcard imports do not exist in Phase 43.
11. Relative filesystem imports do not exist in Phase 43.
12. Module paths use `.`.
13. Filesystem separators never enter source-level module syntax.
14. `std` is reserved.
15. Standard-library functionality follows normal import semantics.
16. Intrinsics may be surfaced through `std` declarations.
17. A module sees imported extensions only from directly imported modules.
18. Module imports have no runtime side effects.
19. Top-level arbitrary execution is forbidden.
20. Exported APIs may not leak private declarations.
21. Import cycles are rejected initially.
22. Module graph is frozen before body resolution and build-generated declarations.
23. Build generators cannot add module/import edges in Phase 43.
24. Module boundaries do not alter `read/write/move`.
25. Module boundaries do not alter Storage Analysis.
26. Cross-module aliases do not affect `TypeId`.
27. Cross-module aliases do not affect monomorphization identity.
28. Backend symbol identity includes module ownership.
29. Module boundary is not yet a separate codegen/object-file boundary.
30. Phase 43 remains compatible with future named logical roots/path aliases.

---

# 74. Final Design Statement

> In TypedNative, a source file is a namespace. A module is not a runtime object and an import is not a loading action: it is only a lexical path to an already unique declaration.

> Dependencies are intentionally non-transitive. If a source file uses a declaration from another module, that dependency should be visible directly in that source file.

> Standard-library facilities follow the same rule. `std.math`, `std.algo`, `std.fs`, and similar namespaces are imported explicitly rather than leaking into the global namespace or being forwarded through user modules.

> Phase 43 establishes the semantic module graph. Phase 44 may later map additional package and path roots onto that graph without changing the meaning of imports.
