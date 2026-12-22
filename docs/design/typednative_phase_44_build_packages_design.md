
TypedNative — Phase 44 Design
Build Graph, Packages & Namespace Roots

Status: Proposed / design-ready (Revision 2)
Phase: 44
Depends on: Phase 43 (Files, Namespaces, Imports & Module Visibility), Phase 42 (Structural Metaprogramming / Build Generation), Phase 40 (trusted boundary), existing target/backend configuration
Primary goal: define packages, dependency resolution, typed build configuration, target-scoped namespace roots, and a deterministic build graph without making build scripts mandatory.

Changes since Revision 1: added a normative diamond-dependency diagnostic rule requiring package/version disambiguation for same-display-name types (§13.1); introduced CompilationInstanceId as distinct from PackageInstanceId, clarifying that nominal declaration identity never varies by target/HOST-vs-TARGET/compilation mode while layout-dependent A1 property queries (T.Size/T.Align) do (§10.1–10.3); generalized GeneratedNamespace validity into a single transitive rule covering both Phase 42 (Layer C) and Phase 44 (BuildAction) producers (§67.1); reframed workspace visibility as a Phase 44-scoped decision with an explicit open question for future package-group/friend visibility (§71, §71.1).
1. Goal

Phase 44 introduces the package/build layer above the Phase 43 module system.

The central split is:

package metadata
    describes package identity and dependency requirements

build.tn
    optionally configures targets and constructs a typed build graph

build engine
    executes the frozen graph

source imports
    consume namespace roots exposed to the target

The package/build system must not create a second module model.

Phase 43 remains authoritative for:

file -> namespace
import -> lexical binding
ModuleId / DefId identity
export visibility

Phase 44 adds:

PackageId
dependency resolution
target definitions
build dependencies
NamespaceRoot bindings
BuildGraph
ActionGraph
Artifacts / Products
workspace support
lockfile
build analysis/execution split

2. Design Principles
2.1 Package description and build logic are separate

Package metadata is declarative and inspectable without executing code.

Build customization is typed TypedNative code.

Conceptually:

package.tn.json
    package metadata

build.tn
    optional build logic

The exact package metadata filename may change, but its role is fixed.
2.2 build.tn is optional

A normal library or executable package must build without requiring a custom build script.

Default conventions cover the common case.

build.tn exists for:

multiple targets
generated sources
native tool integration
custom target configuration
custom namespace-root wiring
install steps
code generation
cross-language builds
special packaging rules

2.3 Build analysis is separate from build execution

build.tn constructs a graph.

It does not execute build actions directly.

Required model:

Build Evaluation
    ↓
Build Analysis
    ↓
freeze BuildGraph
    ↓
Build Execution

This enables:

parallel execution
incremental builds
local cache
remote cache later
sandboxing
watch mode
build graph inspection
reproducibility

2.4 Source imports remain unchanged

Source code keeps the Phase 43 model:

import std.math;
import physics.collision;
import render.camera;

Source code does not know:

registry URL
package version
filesystem dependency path
workspace layout
target path
build cache location

Those belong to the package/build layer.
2.5 Namespace roots are the bridge

A build target exposes a set of logical namespace roots.

Example:

std
physics
assets
render

The Phase 43 resolver uses those roots to resolve imports.

Thus:

PackageGraph / BuildGraph
        ↓
NamespaceRootTable
        ↓
Phase 43 ModuleGraph

This is the primary architectural bridge between Phase 44 and Phase 43.
3. High-Level Architecture

package.tn.json
       │
       ▼
Package Resolver
       │
       ├──────────────► tn.lock
       │
       ▼
PackageGraph
       │
       ▼
resolve buildDependencies
       │
       ▼
compile/cache build.tn for HOST
       │
       ▼
Build Analysis
       │
       ▼
BuildGraph
       │
       ├── Targets
       ├── Products
       ├── Actions
       ├── Artifacts
       └── NamespaceRoots
       │
       ▼
freeze graph
       │
       ├───────────────┐
       ▼               ▼
ModuleGraph        ActionGraph
Phase 43            execution
       │               │
       └───────┬───────┘
               ▼
          final artifacts

4. Package Metadata

The package metadata file is declarative.

Recommended provisional name:

package.tn.json

Alternative names may be considered later.

Its semantics matter more than the final filename.

Example:

{
  "name": "@daniel/physics",
  "version": "0.4.0",
  "compiler": ">=0.8.0",

  "dependencies": {
    "@tn/math": "^1.4.0",
    "@tn/collections": "^2.1.0"
  },

  "devDependencies": {
    "@tn/testing": "^1.2.0"
  },

  "buildDependencies": {
    "@tn/shader-build": "^0.3.0"
  },

  "files": [
    "src",
    "build.tn",
    "README.md",
    "LICENSE"
  ]
}

5. Package Metadata Is Data, Not Code

The package file must not:

execute arbitrary code
spawn processes
read environment variables
discover dependencies dynamically
perform network requests directly
generate source
run hooks

Its job is to provide static metadata and dependency requirements.

Build customization belongs to:

build.tn

6. Initial Package Fields

Recommended Phase 44 fields:

name
version
description
license
repository
private
compiler
files
dependencies
devDependencies
buildDependencies
workspaces

Only fields needed for package/build semantics must be mandatory.

Recommended minimum:

{
  "name": "physics",
  "version": "0.1.0"
}

7. Deferred Package Fields

Not required in the first Phase 44 implementation:

peerDependencies
optionalDependencies
feature flags
target-specific dependency blocks
publishConfig
OS/CPU filters
dependency overrides
package scripts
postinstall hooks
prebuild hooks
registry aliases
conditional exports

These materially complicate dependency resolution and should be added only with a concrete need.
8. No Package Lifecycle Shell Scripts

The package file must not support:

{
  "scripts": {
    "build": "...",
    "postinstall": "...",
    "prepare": "..."
  }
}

Custom build logic uses:

build.tn

and produces a typed BuildGraph.

This avoids introducing a parallel shell-based build language.
9. No Package exports Mapping Initially

Phase 43 already defines:

file = namespace
export declaration = cross-module/cross-package visibility
no re-export

Phase 44 must not reintroduce forwarding through package metadata.

No equivalent of:

{
  "exports": {
    "./foo": "./internal/foo.tn"
  }
}

in Phase 44.

The source namespace structure remains the public source API structure.
10. Package Identity

Introduce:

pub struct PackageId(u32);
pub struct PackageInstanceId(u32);

Recommended distinction:

PackageId
    package node identity inside one resolved build graph

PackageInstanceId
    resolved package identity including source/version/content identity

Conceptually:

PackageInstanceId =
    canonical package identity
    + resolved version
    + source identity
    + content digest

The exact representation is implementation-defined.
10.1 PackageInstanceId does not represent a concrete compilation

PackageInstanceId answers "which source package is this?" — it must not vary by target triple, CPU features, compilation mode, or whether the package is being compiled as a buildDependency (HOST) or a normal/dev dependency (TARGET). The same resolved source compiles under multiple configurations without becoming a semantically different package.

A separate identity answers "which concrete compilation of that source is this?":

pub struct CompilationInstanceId(u32);

Conceptually:

CompilationInstanceId =
    PackageInstanceId
    + TargetTriple
    + target CPU/features
    + compilation mode/options
    + relevant build product

Example — the same package appearing twice in one build graph:

PackageInstanceId:
    @tn/physics@1.4.2 + source hash abc

CompilationInstanceId A:
    package abc, x86_64-windows, release, AVX2   (buildDependency, HOST)

CompilationInstanceId B:
    package abc, aarch64-linux, release          (dependency, TARGET)

Both share the same PackageInstanceId; they are distinct CompilationInstanceIds. This also covers debug vs. release, differing CPU baselines, or the same package used both as a static library and as a build-tool executable — none of these make it a different package.
10.2 Nominal identity vs. physical/codegen identity

source-language nominal identity  (what declaration is this?)
    PackageInstanceId + ModuleId + DefId + generic substitutions
    — independent of CompilationInstanceId

codegen/runtime artifact identity  (how is it laid out/compiled?)
    additionally depends on CompilationInstanceId
    — governs layout, ABI, codegen, TypeInfo physical representation

A target triple or feature set may change T.Size, T.Align, calling convention, and physical TypeInfo representation — it must never change which declaration a diagnostic or the type checker believes it is talking about.

Consequence for the Structural Metaprogramming design (A1 property queries): T.Size, T.Align, and any other layout-dependent compiler property are therefore a function of (TypeId, CompilationInstanceId), not of TypeId alone. The MetaCacheEntry cache key already carried loose target/features fields for this reason; those fields should be unified to reference CompilationInstanceId directly, so a generic type compiled once for HOST (as a buildDependency) and once for TARGET within the same build cannot collide in the property-query cache.
10.3 A third identity: ActionKey remains distinct from both

To avoid these two identities accumulating unrelated responsibility, build-action execution identity remains a third, separate concept (§42, unchanged):

PackageInstanceId       — which exact source package
CompilationInstanceId   — concrete compilation configuration of it
ActionKey                — concrete execution of one build transformation
                            (compiler hash + args + generated inputs +
                             environment inputs, for one
                             CompilationInstanceId)

11. Package Name Is Not Semantic Identity

The string:

physics

is not sufficient as a semantic identity.

Two resolved packages may have:

same package name
different versions
different source revisions
different content digests

and therefore must remain distinct internally.

Semantic identity must use compiler-assigned package IDs.
12. Dependency Alias Is a Binding

A dependency can have a local binding name independent from its canonical package name.

Example:

{
  "dependencies": {
    "physics": {
      "package": "@tn/physics",
      "version": "^1.0.0"
    }
  }
}

The source may use:

import physics.collision;

while canonical metadata still knows:

@tn/physics

The alias:

physics

is not package identity.
13. Multiple Versions

The architecture must permit multiple resolved versions of the same package in one dependency graph.

Conceptually:

foo_v1 -> PackageInstanceId(A)
foo_v2 -> PackageInstanceId(B)

with both corresponding to canonical package foo.

This must not require changing Phase 43 declaration identity later.
13.1 Diamond dependency diagnostics (normative)

Allowing multiple resolved versions creates a real risk of misleading diagnostics: two types can share a display name while being distinct declarations.

When two types have the same display name but different
PackageInstanceId, any diagnostic comparing them MUST disambiguate
using, at minimum, canonical package name + resolved version. If that
is still insufficient to distinguish them, it MUST include source/
content identity as well.

This is a diagnostics invariant, not an optional UX improvement — it applies to type mismatches, interface/class identity, generic constraint failures, function overload resolution, and any TypeId comparison surfaced to the user.

Example:

error: type mismatch

expected:
    physics.Vector3
    from @tn/physics@1.4.2

found:
    physics.Vector3
    from @tn/physics@2.0.1

and, if version alone is ambiguous (e.g. a patched local copy sharing a version number):

@tn/physics@1.4.2 [registry]
@tn/physics@1.4.2 [path: ../patched-physics]

14. Dependency Classes

Phase 44 defines three primary dependency classes:

dependencies
devDependencies
buildDependencies

15. Normal Dependencies

dependencies are available to normal target construction.

Example:

{
  "dependencies": {
    "@tn/physics": "^1.2.0"
  }
}

They are intended for code that becomes part of normal library/executable targets.
16. Dev Dependencies

devDependencies are available to development-only targets such as:

tests
benchmarks
development tools
examples

They are not part of normal published/runtime dependency requirements unless explicitly promoted.
17. Build Dependencies

buildDependencies are dependencies usable by build.tn.

They are compiled for:

HOST

not automatically for:

TARGET

This prevents cross-compilation mistakes where build tools are produced for the target architecture but need to execute on the host.
18. Host vs Target

Phase 44 formalizes:

HOST
    machine executing compiler/build configuration

TARGET
    machine/ABI for produced artifact

build.tn runs on HOST.

Program targets may compile for TARGET.
19. Runtime Topology Remains Separate

Build configuration may reason about:

target architecture
target ABI
target OS
target CPU feature baseline

It must not treat runtime topology as a compile-time target fact.
20. Lockfile

Phase 44 introduces:

tn.lock

The package metadata declares requirements.

The lockfile records exact resolution.

Conceptually:

package.tn.json
    developer intent

tn.lock
    exact resolved graph

21. Lockfile Contents

At minimum:

canonical package name
exact version
source kind
source identity/location
content hash
resolved dependencies

Example:

{
  "packages": [
    {
      "name": "@tn/math",
      "version": "1.4.7",
      "source": "registry+https://registry.typednative.dev",
      "hash": "..."
    }
  ]
}

Exact syntax is not frozen.
22. Content Integrity

Resolved package source should have a stable content digest where possible.

This enables:

reproducible dependency identity
cache keys
integrity verification
future registry verification

23. --locked

Recommended behavior:

tn build --locked

fails if resolving the current project would require modifying tn.lock.
24. Initial Dependency Sources

The architecture should eventually support:

path
workspace
registry
git/revision

The first implementation may start with:

path
workspace

while preserving the full identity/lockfile model.
25. Default Build

A package without build.tn uses conventional build behavior.

Example:

physics/
├── package.tn.json
└── src/
    ├── collision.tn
    └── body.tn

This is a complete simple library package.
26. Default Source Root

Recommended default:

src/

No package should require custom build logic merely to expose ordinary TypedNative modules.
27. Default Executable Convention

A simple executable package may conventionally use:

src/main.tn

as its default executable root.

This is a build convention, not source-language semantics.
28. build.tn

Custom builds use ordinary TypedNative:

import std.build;

export function build(write b: build.Context) {
    ...
}

The build file executes in a restricted build-analysis environment.
29. Build Script Environment

build.tn may use:

std.build
buildDependencies
approved host-side standard library APIs

It does not automatically compile/import the source package being built.
30. Build Configurer Cache

Conceptually:

BuildConfigurerKey =
    hash(build.tn)
    + resolved buildDependencies
    + compiler version
    + build API version

An unchanged configurer can be reused.
31. Maker / Configurer Separation

Recommended architecture:

tn
│
└── maker
    │
    ├── package resolver
    ├── scheduler
    ├── artifact cache
    ├── sandbox manager
    └── configurer
          ↓
        build.tn

The configurer creates a build plan.

The maker executes it.
32. Build Analysis

Calls such as:

b.executable(...)
b.library(...)
b.run(...)
b.install(...)

construct graph nodes during analysis.

They do not immediately perform external work.
33. BuildGraph

Conceptual structure:

pub struct BuildGraph {
    pub targets: IndexVec<TargetId, BuildTarget>,
    pub actions: IndexVec<ActionId, BuildAction>,
    pub artifacts: IndexVec<ArtifactId, Artifact>,
    pub products: IndexVec<ProductId, Product>,
    pub namespace_roots: IndexVec<NamespaceRootId, NamespaceRoot>,
}

34. Build Targets

Initial target kinds:

Executable
Library
Test
BuildTool

Example:

let game = b.executable({
    name: "game",
    root: b.source("src/main.tn"),
});

35. Package Is Not Target

A package may define many targets:

let core = b.library(...);
let game = b.executable(...);
let editor = b.executable(...);
let tests = b.tests(...);

All can belong to the same PackageId.
36. Target-Scoped Dependencies

A package dependency being available does not imply every target sees it.

Example:

let physics = b.dependency("physics");
let assets = b.dependency("assets");

game.use(physics);
game.use(assets);

editor.use(assets);

Then editor cannot import the physics namespace.
37. Default Dependency Policy

Without build.tn, the default build may use:

normal target
    dependencies

test target
    dependencies + devDependencies

build configurer
    buildDependencies

38. Products

A Product is a build capability consumable by another target.

Potential product kinds:

LibraryProduct
NamespaceProduct
ExecutableProduct
GeneratedNamespace
NativeLinkProduct

Package availability and product consumption are distinct.
39. Artifacts

Pass typed artifacts, not hidden paths.

Prefer:

Artifact
GeneratedSource
LibraryArtifact
ExecutableArtifact
NamespaceRoot

over untracked path strings.
40. Actions

A build action declares:

tool
inputs
outputs
arguments
environment inputs
execution constraints

before execution.
41. Explicit Inputs and Outputs

Example:

let generated = b.action({
    tool: generator,

    inputs: [
        schema,
        config,
    ],

    outputs: [
        "generated/types.tn",
    ],

    args: [
        schema,
        config,
    ],
});

42. Action Cache Key

Conceptually:

ActionKey =
    tool identity/hash
    + arguments
    + input hashes
    + declared environment
    + target/host configuration
    + build semantics version

43. Hermeticity

Actions should be classifiable as something equivalent to:

Hermetic
HostDependent
NetworkDependent
Unknown

Exact names may change.
44. No Ambient Authority in Build Analysis

Build analysis should not silently access:

arbitrary filesystem
environment
network
process execution
clock
random

through unrestricted ambient APIs.

Tracked access goes through build.Context.
45. Environment Inputs

Example:

let sdk = b.env("VULKAN_SDK");

This creates a tracked environment dependency.
46. Filesystem Inputs

Example:

let schema = b.input_file("schema/api.json");

This creates a tracked build input artifact.
47. System Tools

Example:

let glslc = b.system_tool("glslc");

Such a dependency may classify dependent actions as host-dependent.

A strict future mode:

tn build --require-hermetic

may reject it.
48. Package-Provided Build Tools

A build dependency may provide a tool:

let shader_tools = b.build_dependency("shader_tools");
let shaderc = shader_tools.tool("shaderc");

This can remain reproducible when the dependency is locked/content-addressed.
49. Namespace Roots

Each target owns a NamespaceRootTable.

pub struct NamespaceRootTable {
    pub roots: FxHashMap<Symbol, NamespaceRootId>,
}

These roots define the first segment of imports available to the target.
50. Namespace Root Providers

Conceptual providers:

pub enum NamespaceRootProvider {
    StandardLibrary,
    LocalSourceTree,
    LocalSubtree,
    PackageProduct(ProductId),
    GeneratedSource(ProductId),
}

51. Standard Library Root

Every normal TypedNative target receives:

std

from the toolchain.

std remains reserved.
52. Local Namespace Tree

The target's own source root exposes Phase 43 modules normally.

Example:

src/render/camera.tn

may be imported as:

import render.camera;

53. Dependency Namespace Binding

Conceptual API:

game.namespace(
    "physics",
    physics.namespace(),
);

The exact method name remains open.

Semantics:

    bind logical root physics to a namespace provider for this target.

54. Local Subtree Alias

A target may expose a local source subtree:

game.namespace_path(
    "render",
    "src/subsystems/render",
);

Then:

import render.camera;

is valid without using ../../.
55. Relative Source Imports Remain Forbidden

Phase 43 remains authoritative:

./
../
../../

do not participate in source import semantics.

Build configuration maps logical roots to source trees instead.
56. Namespace Binding Does Not Create Identity

Multiple paths/aliases to the same canonical module must resolve to the same:

ModuleId
DefId
TypeId

No namespace binding may clone a module.
57. Local Alias Does Not Change Type Identity

A local subtree binding is a name-resolution convenience only.

Type identity remains canonical and independent of the alias used by a consumer.
58. Local Aliases Cannot Escape Package Ownership

A local source-root/subtree alias may only target source belonging to the same package.

It cannot be used as an undeclared cross-package dependency.

Cross-package access requires a declared dependency.
59. Package Resolver vs Namespace Resolver

The package resolver answers:

which exact package instance satisfies dependency X?

The namespace resolver answers:

which module/declaration does import Y resolve to for target Z?

These are distinct layers.
60. PackageGraph

Recommended structure:

pub struct PackageGraph {
    pub packages: IndexVec<PackageId, PackageData>,
    pub edges: Vec<PackageDependencyEdge>,
}

Each edge tracks:

dependency class
local binding
target PackageId
requirement
resolved source/version

61. Package Dependency Cycles

Package dependency cycles are rejected.

Example:

A -> B -> C -> A

is an error independent from module-cycle diagnostics.
62. Freeze PackageGraph Before Build Analysis

Required order:

read package metadata
    ↓
resolve dependencies
    ↓
freeze PackageGraph
    ↓
resolve buildDependencies
    ↓
compile/evaluate build.tn

63. build.tn Cannot Add Undeclared Packages

Normal build code can only access dependencies declared by package metadata.

The build graph may choose how to use those dependencies, not invent new package dependencies from arbitrary URLs/paths.
64. Build Dependencies Participate in Locking

buildDependencies are included in dependency resolution and tn.lock.

They are part of the build configurer's reproducible identity.
65. Build Helper Libraries

Build helper libraries are ordinary TypedNative packages used through buildDependencies.

Example:

import std.build;
import shader_build;

No special plugin mechanism is needed.
66. Build Helpers Return Typed Providers

Prefer:

function generate(...): build.GeneratedNamespace;

not:

function generate(...): string;

Typed providers preserve the BuildGraph.
67. Generated Namespace

Example:

let generated = shader_build.generate(...);

game.namespace(
    "shaders",
    generated.namespace(),
);

Source may later:

import shaders.bindings;

Generated namespace roots must be graph-visible.
67.1 Generated provider validity is transitive (normative)

There are two distinct kinds of generation feeding a GeneratedNamespace, and they must not be collapsed into a single mechanism:

Phase 42 (Structural Metaprogramming, Layer C)
    generates declarations WITHIN one compilation
    validity governed by: observed-dependency revalidation (already
    specified in the Structural Metaprogramming design)

Phase 44 (BuildAction)
    generates a source tree/artifact BEFORE compilation
    validity governed by: ActionKey + declared/observed build inputs

Rather than forcing every GeneratedNamespace through the Layer C mechanism specifically, the unifying rule is stated at the level both already satisfy:

A NamespaceRootProvider::Generated is valid if and only if its
producing Product is valid. A stale or invalidated generation result
must never remain visible to module resolution.

Concretely:

BuildAction case:
    schema.json changes → ActionKey changes → GeneratedSource
    invalidated → GeneratedNamespace invalidated → ModuleGraph nodes
    originating there invalidated

Layer C case:
    observed dependency set changes → Layer C revalidation →
    generated declaration set invalidated/recommitted →
    GeneratedNamespace invalidated accordingly

If a future NamespaceRootProvider is backed directly by a Layer C extension, it inherits the Layer C revalidation model exactly as specified there — this rule is written generally enough to cover any future producer without amendment.
68. BuildGraph Freeze Before Semantic Compilation

Recommended order:

PackageGraph frozen
    ↓
Build Analysis
    ↓
BuildGraph frozen
    ↓
NamespaceRootTable finalized
    ↓
Phase 43 ModuleGraph discovery
    ↓
Phase 42 declaration generation

69. Phase 42 Interaction

Phase 44 build analysis and Phase 42 compile-time generation are separate:

build.tn
    constructs build/target/action graph

Phase 42 generator
    emits declarations inside a known compilation

Phase 42 cannot mutate package dependencies or the BuildGraph.
70. Workspaces

Phase 44 may support workspaces.

Example:

{
  "private": true,
  "workspaces": [
    "compiler",
    "runtime",
    "stdlib",
    "tools/*"
  ]
}

Each workspace member remains a distinct package.
71. No Special Workspace Visibility (Phase 44)

Workspace may provide:

shared lockfile
shared cache
bulk build/test
local package discovery

It must not grant access to package internals.

In Phase 44, workspace membership does not grant additional
visibility.

This is scoped explicitly to Phase 44 — see §71.1 for the open question this leaves for later.
71.1 Open question: future package-group visibility

Large repositories commonly want a visibility level between:

internal    — same PackageId only
export      — any dependent PackageId

No such level exists in Phase 44. This is deliberately left open rather than pre-committing to a specific model, because the most obvious candidate — visibility tied to workspace membership — is likely too coarse. Consider:

compiler-core
compiler-parser
compiler-codegen

A project may want these three to share internals with each other without exposing them to every other package that happens to sit in the same workspace. Candidate future models, none adopted here:

workspace-visible       — tied to workspace layout (simplest, coarsest)
friend packages         — explicit reciprocal/one-way grant between
                           specific PackageIds
named visibility group  — e.g. a declared "friends" list:

    {
        "friends": [
            "@tn/compiler-parser",
            "@tn/compiler-codegen"
        ]
    }

friend packages/named groups are likely more precise than tying semantics to workspace layout, but this remains an explicit open question for a later phase, not a Phase 44 decision.
72. Package Visibility

Phase 44 extends visibility:

no modifier
    defining module only

internal
    same PackageId

export
    accessible across PackageId

Conceptually:

pub enum Visibility {
    Module,
    Package,
    Public,
}

73. internal

Example:

internal struct CompilerArena {
    ...
}

Access is allowed only when:

caller.PackageId == declaration.PackageId

Filesystem proximity and workspace membership do not matter.
74. Visibility Leakage

Visibility ordering:

Module < Package < Public

Invalid:

internal struct InternalState {
}

export function create(): InternalState {
    ...
}

A public API may not expose lower-visibility types.
75. Target Dependency Visibility Is Separate

A target may not import a dependency namespace that has not been attached to its NamespaceRootTable, even if the package as a whole declares that dependency.

Thus:

target namespace availability
    !=
declaration visibility

76. Package Public API

A package's source API is the set of exported declarations under its real Phase 43 namespace tree.

No barrel/re-export mapping is introduced.
77. Reflection Canonical Names

Reflection should preserve canonical package/module ownership, not consumer-local dependency aliases.

Local aliases may still be shown in diagnostics where useful.
78. Package Alias Does Not Affect TypeId

Two consumers using different local dependency names for the same resolved package instance must still observe identical canonical type identity.
79. Default and Custom Build Use the Same IR

Both paths lower to the same BuildGraph:

default convention
    ↓
BuildGraph

build.tn
    ↓
BuildGraph

There must not be separate compiler pipelines.
80. Build API Version

std.build is a toolchain API.

Build configurer cache keys include the build API/toolchain version.
81. Compiler Compatibility

Package metadata may include:

{
  "compiler": ">=0.8.0"
}

The driver checks compatibility before build analysis.
82. Package Source Inclusion

Metadata may list files included in a published package:

{
  "files": [
    "src",
    "build.tn",
    "README.md",
    "LICENSE"
  ]
}

This does not replace BuildGraph input declarations.
83. No Hidden Dependency Search

The resolver must not search arbitrary parent/global directories for undeclared packages.

Dependency resolution must come only from:

package metadata
workspace
lockfile
configured package sources

84. Manifest Discovery vs Dependency Discovery

The driver may search parent directories to find the current package metadata.

This is project discovery.

It must not use the same mechanism to guess dependencies.
85. Single-File Mode

TypedNative continues to support:

tn run hello.tn

without package metadata.

The driver creates a synthetic package/build target with:

local source
std
no external dependencies

86. Multi-File No-Manifest Mode

A constrained synthetic-package multi-file mode may remain supported:

one inferred local source root
std
no external packages
no buildDependencies

87. Recommended Commands

Potential commands:

tn build
tn run
tn test
tn build --locked
tn build --workspace
tn build --target <name>
tn build --require-hermetic

88. Explain/Graph Tooling

Recommended tooling:

tn explain package
tn explain dependencies
tn explain build
tn graph package
tn graph build
tn graph target <name>

Useful views include:

PackageGraph
BuildGraph
ActionGraph
NamespaceRootTable
cache decisions
hermeticity classification

89. Diagnostics

Reserve E44xx.

Recommended codes:

E4401 invalid/missing package metadata
E4402 invalid package name
E4403 invalid package version
E4404 incompatible compiler version
E4405 dependency resolution failed
E4406 dependency source unavailable
E4407 package dependency cycle
E4408 lockfile out of date
E4409 content hash mismatch
E4410 build dependency unavailable
E4411 build.tn cannot import target source
E4412 undeclared package requested by build.tn
E4413 namespace root collision
E4414 namespace root escapes package ownership
E4415 target uses unavailable dependency
E4416 package-internal item used across PackageId
E4417 public API leaks package-internal declaration
E4418 invalid workspace member
E4419 duplicate workspace package
E4420 reserved std root collision
E4421 undeclared build environment input
E4422 undeclared build filesystem input
E4423 action output collision
E4424 action dependency cycle
E4425 BuildGraph mutation after freeze
E4426 action executed during analysis
E4427 invalid HOST/TARGET tool usage
E4428 non-hermetic action rejected
E4429 generated namespace collision
E4430 build API version mismatch

90. Core BuildGraph Invariants

    PackageGraph is frozen before build.tn.
    build.tn sees only declared build dependencies.
    Build analysis does not execute actions.
    Actions declare inputs/outputs before execution.
    An artifact has at most one producing action.
    Action cycles are rejected.
    Namespace roots finalize before ModuleGraph discovery.
    Namespace aliases preserve ModuleId/DefId/TypeId.
    Target dependency visibility is explicit.
    Source imports cannot access missing namespace roots.
    HOST tools and TARGET artifacts are distinct.
    Package visibility uses PackageId.
    Workspace membership does not weaken encapsulation.
    std is reserved.
    Build-analysis host/environment access is capability-tracked.
    BuildGraph mutation after freeze is rejected.
    Default/custom builds share one BuildGraph IR.
    Package alias spelling does not change semantic package identity.
    Package dependencies cannot be introduced dynamically by ordinary build logic.
    Generated source enters compilation through explicit graph products.

91. Example — Simple Package

physics/
├── package.tn.json
└── src/
    ├── body.tn
    └── collision.tn

package.tn.json:

{
  "name": "@tn/physics",
  "version": "0.1.0"
}

No build.tn required.
92. Example — Application Metadata

{
  "name": "@example/game",
  "version": "0.1.0",

  "dependencies": {
    "physics": {
      "package": "@tn/physics",
      "version": "^1.0.0"
    },

    "assets": {
      "package": "@tn/assets",
      "version": "^2.0.0"
    }
  },

  "buildDependencies": {
    "shader_build": {
      "package": "@tn/shader-build",
      "version": "^0.3.0"
    }
  }
}

93. Example — Custom Build

import std.build;
import shader_build;

export function build(write b: build.Context) {
    let physics = b.dependency("physics");
    let assets = b.dependency("assets");

    let shaders = shader_build.generate(
        write b,
        input: b.input_dir("shaders"),
    );

    let game = b.executable({
        name: "game",
        root: b.source("src/main.tn"),
    });

    game.namespace(
        "physics",
        physics.namespace(),
    );

    game.namespace(
        "assets",
        assets.namespace(),
    );

    game.namespace_path(
        "render",
        "src/runtime/render",
    );

    game.namespace(
        "shaders",
        shaders.namespace(),
    );

    b.install(game);
}

API naming remains provisional.
94. Example — Target-Scoped Dependency

let physics = b.dependency("physics");
let assets = b.dependency("assets");

let game = b.executable({
    name: "game",
    root: b.source("src/game.tn"),
});

game.namespace("physics", physics.namespace());
game.namespace("assets", assets.namespace());

let editor = b.executable({
    name: "editor",
    root: b.source("src/editor.tn"),
});

editor.namespace("assets", assets.namespace());

editor cannot import physics.*.
95. Example — Build Dependency

import std.build;
import protobuf_build;

export function build(write b: build.Context) {
    let generated = protobuf_build.generate(
        write b,
        schema: b.input_file("schema/api.proto"),
    );

    let app = b.executable({
        name: "app",
        root: b.source("src/main.tn"),
    });

    app.namespace(
        "api",
        generated.namespace(),
    );

    b.install(app);
}

96. Suggested Rust Data Model

pub struct PackageId(u32);
pub struct PackageInstanceId(u32);
pub struct CompilationInstanceId(u32);
pub struct TargetId(u32);
pub struct ProductId(u32);
pub struct ArtifactId(u32);
pub struct ActionId(u32);
pub struct NamespaceRootId(u32);

pub enum DependencyClass {
    Normal,
    Dev,
    Build,
}

pub struct PackageDependency {
    pub local_name: Symbol,
    pub class: DependencyClass,
    pub requirement: DependencyRequirement,
    pub resolved: PackageId,
}

pub struct PackageData {
    pub id: PackageId,
    pub instance: PackageInstanceId,
    pub name: Symbol,
    pub version: Version,
    pub dependencies: Vec<PackageDependency>,
}

97. Suggested Namespace Root Model

pub struct NamespaceRoot {
    pub id: NamespaceRootId,
    pub name: Symbol,
    pub provider: NamespaceProvider,
}

pub enum NamespaceProvider {
    Std,
    LocalTree {
        package: PackageId,
        source_root: PathBuf,
    },
    LocalSubtree {
        package: PackageId,
        source_root: PathBuf,
        relative: PathBuf,
    },
    Product(ProductId),
    Generated(ProductId),
}

98. Suggested Build Action Model

pub struct BuildAction {
    pub tool: ToolRef,
    pub inputs: Vec<ArtifactId>,
    pub outputs: Vec<ArtifactId>,
    pub args: Vec<BuildArg>,
    pub env: Vec<EnvInput>,
    pub execution: ExecutionConstraint,
}

99. Security Boundary

build.tn is more capable than ordinary compile-time metaprogramming but must still obey:

type safety
capability tracking
artifact ownership
graph ownership
HOST/TARGET constraints
declared dependency boundaries

Do not add an unrestricted build-time unsafe/ambient-authority mode casually.
100. Future Sandboxing

The action model must permit sandboxing later because actions already declare:

inputs
outputs
tools
environment

A complete sandbox implementation is not required for initial Phase 44.
101. Incremental Build

The graph model must support:

input changes
    ↓
ActionKey changes
    ↓
affected actions rebuild
    ↓
dependent artifacts/targets invalidate

Build configuration can be cached separately.
102. Remote Cache Compatibility

Remote caching is deferred, but deterministic ActionKeys/content-addressed artifacts must remain possible.
103. Watch Mode Compatibility

A persistent maker may later keep:

PackageGraph
BuildGraph
compiled build configurer
file watchers
cache metadata

alive for tn build --watch and IDE workflows.
104. Registry Is Not Required for Phase 44 MVP

A full public registry service is outside the initial DoD.

Path/workspace dependencies are sufficient for the first implementation if the abstractions already support future registry identities.
105. Future Registry Model

Future flow:

package metadata
    version requirement

resolver
    exact version

tn.lock
    exact version + source + hash

package cache
    content-addressed source

No source import semantics need to change.
106. Non-Goals

Not required initially:

public registry implementation
publishing
peer dependencies
optional dependencies
feature unification
target-specific dependency conditions
package lifecycle scripts
arbitrary install hooks
stable binary package ABI
remote execution
remote cache
full sandbox implementation
dynamic dependency discovery during action execution

107. Definition of Done

Phase 44 is complete when:

    Declarative package metadata exists.
    Package identity uses PackageId.
    Normal/dev/build dependency classes exist.
    Path/workspace dependencies resolve deterministically.
    tn.lock stores exact resolution.
    --locked rejects lockfile drift.
    Package dependency cycles are diagnosed.
    build.tn is optional.
    Default build lowers to BuildGraph.
    build.tn runs for HOST.
    build.tn can import buildDependencies.
    build.tn cannot silently consume target source as a build dependency.
    Build analysis does not execute actions.
    Actions declare inputs/outputs/tools/environment.
    Build action cycles are diagnosed.
    Executable/library/test targets exist.
    Each target has a NamespaceRootTable.
    Dependencies can be exposed selectively per target.
    Local namespace aliases eliminate the need for ../../.
    Namespace aliases preserve canonical identity.
    std remains reserved.
    Generated namespace roots can be attached to targets.
    Phase 43 module discovery starts from finalized target namespace roots.
    Phase 42 generation runs after build/module structure is fixed.
    internal works inside one PackageId.
    Cross-package internal access is rejected.
    Public APIs cannot expose package-private declarations.
    Workspace members remain independent packages.
    Package aliases do not change semantic identity.
    Build graph inspection is deterministic.

108. Recommended Implementation Slices
Increment 1 — Package Metadata

package.tn.json
PackageId
dependency classes
path dependencies
package graph
cycle diagnostics

Increment 2 — Lockfile

tn.lock
resolved package identity
content/source identity
--locked

Increment 3 — Default BuildGraph

Target
Artifact
Product
NamespaceRoot
default library/executable/test construction

Increment 4 — Custom build.tn

std.build
build.Context
HOST configurer
typed target construction
target-scoped dependency exposure

Increment 5 — ActionGraph

BuildAction
inputs/outputs
tool references
environment inputs
action cycles
local cache

Increment 6 — Generated Namespace Roots

GeneratedSource
GeneratedNamespace
Phase 43 integration

Increment 7 — Package Visibility

internal
same-PackageId validation
public API leakage validation

Increment 8 — Workspaces

workspace discovery
shared lockfile
workspace build/test
local package resolution

109. Final Invariants

    Package metadata is declarative.
    Build customization is typed TypedNative.
    build.tn is optional.
    Build analysis and action execution are separate.
    Package resolution precedes build analysis.
    Build dependencies are HOST-side.
    Target code follows TARGET configuration.
    Namespace roots are explicit per target.
    Source imports remain Phase 43 imports.
    Namespace aliases do not change declaration identity.
    Package aliases do not change package identity.
    Package visibility uses PackageId.
    Workspace does not weaken encapsulation.
    std is reserved.
    Package and action graphs are acyclic.
    Build actions declare dependencies before execution.
    Build environment access is explicit.
    Default/custom builds share one BuildGraph IR.
    Generated source enters through explicit build products.
    No ../../ import semantics are introduced.
    No package re-export map is introduced.
    No shell lifecycle script system is introduced.
    Phase 44 remains compatible with future registry, sandbox, remote cache, and persistent build-server support.
    PackageInstanceId never varies by target triple, HOST/TARGET role, CPU features, or compilation mode — that axis is CompilationInstanceId.
    Nominal declaration identity (PackageInstanceId + ModuleId + DefId + substitutions) is independent of CompilationInstanceId; only physical/codegen identity (layout, ABI, TypeInfo representation, A1 property queries such as T.Size/T.Align) depends on it.
    A diagnostic comparing two same-display-name types from different PackageInstanceIds must disambiguate using canonical name + resolved version, and source/content identity if still ambiguous.
    Any NamespaceRootProvider::Generated is valid iff its producing Product is valid; a stale or invalidated generation result is never visible to module resolution, regardless of whether it originates from a BuildAction or a Phase 42 (Layer C) generator.
    Phase 44 grants no workspace-based visibility beyond internal; broader package-group visibility (workspace-visible, friend packages, named groups) remains an explicit open question for a later phase.

110. Final Design Statement

    TypedNative packages are described declaratively, while custom builds are expressed through optional typed TypedNative code.

    build.tn does not execute the build directly. It performs build analysis and constructs a BuildGraph; a separate build engine executes the frozen graph.

    Package dependencies, build dependencies, target dependencies, namespace roots, and source imports are distinct layers. A package makes dependencies available, a target selects and binds namespace roots, and source files explicitly import the namespaces they use.

    The package metadata describes what the package is and what dependency universe is available. build.tn describes how targets, actions, products, artifacts, and namespace roots are composed. Phase 43 remains authoritative for source-level module and import semantics.

    This gives TypedNative package.json-like metadata ergonomics, a Zig-like typed build extension mechanism, Cargo-like dependency classes and lock resolution, SwiftPM-like package/target separation, and Bazel/Buck-style analysis/execution separation with explicit action inputs and outputs.

