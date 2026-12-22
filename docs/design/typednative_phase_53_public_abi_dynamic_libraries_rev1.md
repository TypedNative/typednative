# TypedNative Design — Phase 53

## Public ABI / Dynamic Libraries

**Status:** Draft Design — Revision 1  
**Phase:** 53  
**Scope:** stable public ABI, independently compiled dynamic libraries, typed dynamic loading, public ABI-compatible values, public interfaces, runtime ABI validation, versioning, and plugin lifecycle.

---

# 1. Objective

Phase 53 defines how independently compiled TypedNative binaries communicate through a stable public ABI.

The primary use cases are:

```text
dynamic libraries

plugin systems

separately distributed binary components

host/application ↔ plugin communication

cross-compiler-version compatibility

long-lived binary contracts
```

The design must remain:

```text
natural at the source level

simple for common use

explicit about binary stability

scalable to larger plugin systems

independent from compiler-private ABI details
```

The central rule is:

> Public ABI is not the compiler's ordinary ABI made permanent. It is a deliberately restricted, versioned contract for independent compilation.

---

# 2. ABI domains

TypedNative distinguishes four ABI domains:

```text
Internal ABI

Native ABI

C ABI

Public ABI
```

## 2.1 Internal ABI

Compiler-private.

May change freely between compiler builds.

Used for implementation details that never cross independently compiled component boundaries.

---

## 2.2 Native ABI

TypedNative-to-TypedNative ABI optimized for normal compilation.

Defined by Phase 49.

Conceptually associated with:

```text
NativeAbiEpoch
NativeAbiKey
```

It may change when compiler/runtime internals evolve.

Native ABI is appropriate when all participating code is compiled against a compatible compiler/toolchain environment.

---

## 2.3 C ABI

Foreign interoperability ABI defined by Phase 49.

Used for:

```text
C libraries

system APIs

foreign language bindings

external ABI contracts based on C
```

---

## 2.4 Public ABI

Stable TypedNative binary contract.

Designed for:

```text
independent compilation

different TypedNative compiler versions

dynamic loading

plugin ecosystems

binary distribution
```

Public ABI compatibility does not require identical `NativeAbiKey`.

---

# 3. Source-level design principle

The public ABI must not force programmers to manually write:

```text
vtable structs

context pointers

destroy functions

ABI descriptor structs

size fields

symbol tables

ABI fingerprints

drop thunks

function trampolines
```

when the compiler already possesses enough information to generate them.

The ordinary source-level API should continue to look like TypedNative.

---

# 4. Minimal public ABI surface

Phase 53 introduces only four primary source-level concepts:

```text
extern(public)

@abi(...)

@repr(public)

DynamicLibrary.load<Api>(...)
```

Everything else should remain compiler/runtime infrastructure unless a future concrete need proves otherwise.

---

# 5. `extern(public)`

`extern(public)` declares participation in the stable TypedNative Public ABI.

Example:

```tn
extern(public) function version() -> u32
```

For interfaces:

```tn
extern(public) interface Decoder {
    function decode(
        write self,
        input: read Slice<u8>,
    ) -> Result<Image, DecodeError>
}
```

`extern(public)` is distinct from:

```tn
extern(native)
extern(C)
```

---

# 6. Visibility and ABI are orthogonal

Module visibility does not imply binary stability.

For example:

```tn
export function helper() { ... }
```

means:

```text
visible outside the source module/package
```

but does not automatically mean:

```text
stable public binary ABI
```

A Public ABI declaration must opt in explicitly.

Example:

```tn
export extern(public) interface ImageDecoder {
    ...
}
```

---

# 7. Public ABI is opt-in

Normal TypedNative code should continue to use Native ABI where possible.

Public ABI introduces restrictions and may reduce optimization freedom.

Therefore:

```text
ordinary library
    → Native ABI

independently distributed binary component
    → Public ABI
```

TypedNative does not freeze every library ABI by default.

---

# 8. ABI family identity

A Public ABI root declares a stable family and major version.

Example:

```tn
@abi("image-decoder", major: 1)
export extern(public) interface ImageDecoder {
    ...
}
```

Conceptually:

```text
family = "image-decoder"

major = 1
```

The family identifies the binary contract.

The major version identifies incompatible generations of that contract.

---

# 9. Major-version model

Phase 53 MVP uses deliberately simple versioning:

```text
compatible evolution
    → remain on same major when ABI contract remains compatible

breaking evolution
    → major++
```

Example:

```tn
@abi("image-decoder", major: 1)
```

Breaking redesign:

```tn
@abi("image-decoder", major: 2)
```

Phase 53 does not initially require:

```text
per-member version annotations

minor ABI versions

complex capability matrices

automatic source adapters

resilient field metadata
```

These may be added only if real use cases demand them.

---

# 10. Public ABI identity is independent from compilation identity

Public ABI must not depend on:

```text
CompilationInstanceId

PackageInstanceId

NativeAbiKey

compiler build hash
```

Those identifiers are unsuitable because they would prevent independently compiled compatible binaries from interacting.

Public ABI instead relies on:

```text
ABI family
major version
target compatibility
structural ABI descriptor
```

---

# 11. `@repr(public)`

`@repr(public)` declares that a value type has a stable Public ABI representation.

Example:

```tn
@repr(public)
struct ImageSize {
    width: u32,
    height: u32,
}
```

The representation becomes part of the ABI contract.

This includes, as applicable:

```text
field order

field offsets

size

alignment

scalar representations

nested public representations
```

---

# 12. Public representation is not internal representation

A fundamental Phase 53 rule:

> Source representation and Public ABI representation do not need to be identical.

For example:

```tn
Slice<u8>
```

may internally use any representation appropriate to TypedNative.

At the Public ABI boundary, the compiler may project it to a canonical ABI form such as:

```text
pointer
length
```

without freezing the internal `Slice<T>` representation.

---

# 13. Public ABI projection

Conceptually the compiler may define:

```text
PublicAbiProjection<T>
```

for supported source-level types.

This is compiler/runtime infrastructure, not necessarily a source-level API.

Examples:

```text
Slice<T>
    → canonical pointer + length representation

T?
    → canonical optional representation when supported

Result<T,E>
    → canonical result representation when T/E are PublicAbiCompatible

interface value
    → context/reference + generated public dispatch table

owned public interface
    → context/reference + public drop operation
```

The purpose is to preserve natural source APIs without freezing standard-library implementation details.

---

# 14. Public ABI compatibility predicate

Phase 53 defines a conceptual predicate:

```text
PublicAbiCompatible<
    T,
    Position,
    PublicAbiVersion,
    TargetAbi
>
```

Possible positions include:

```text
Field

Parameter

Return

FunctionPointer

InterfaceMethod

Global
```

A type may be Public ABI-compatible in one position and invalid in another.

---

# 15. Public layout predicate

A related conceptual predicate:

```text
PublicLayoutStable<
    T,
    PublicAbiVersion,
    TargetAbi
>
```

determines whether the representation required by `@repr(public)` is stable and complete for the target.

These predicates mirror the predicate-oriented design already adopted in Phase 49.

---

# 16. Public ABI scalar types

Phase 53 MVP should support at minimum:

```text
fixed-width signed integers

fixed-width unsigned integers

f32

f64

explicitly defined bool representation

public-compatible pointers/references

extern(public) function pointers
```

Target-dependent aliases require explicit ABI rules before being admitted.

---

# 17. Public structs

A fixed public struct:

```tn
@repr(public)
struct ImageInfo {
    width: u32,
    height: u32,
    channels: u32,
}
```

has a stable public layout.

Changing:

```text
field order

field type

field removal

field insertion

alignment contract
```

is an ABI-breaking change in Phase 53 MVP.

The simple answer is:

```text
major++
```

---

# 18. No full resilient structs in the MVP

Phase 53 does not initially implement Swift-style fully resilient value layouts.

Therefore no initial concepts such as:

```text
@resilient

@prefix

field-since-version

runtime field-offset lookup
```

are required.

If this limitation later proves restrictive, resilient public value types may be introduced as a separate feature.

---

# 19. Public enums

A fieldless numeric enum may participate in Public ABI with explicit representation.

Example:

```tn
@repr(public, u32)
enum DecodeError {
    InvalidData = 1,
    Unsupported = 2,
}
```

Its representation is part of the ABI.

Adding, removing, or reassigning variants is considered ABI-significant under the MVP rules.

A breaking change uses:

```text
major++
```

---

# 20. Extensible enums are deferred

Phase 53 intentionally does not require:

```text
@non_exhaustive

@extensible

future-case runtime descriptors
```

in the MVP.

The existing TypedNative `else` match fallback already gives the language a natural path for future extensible enums if that feature becomes necessary.

---

# 21. Public interfaces

A public interface is the primary mechanism for stateful, behavior-oriented Public ABI.

Example:

```tn
@abi("image-decoder", major: 1)
export extern(public) interface ImageDecoder {
    function info(
        read self
    ) -> ImageInfo

    function decode(
        write self,
        input: read Slice<u8>,
    ) -> Result<Image, DecodeError>
}
```

The programmer writes an ordinary TypedNative interface.

The compiler generates the binary representation.

---

# 22. Compiler-generated interface lowering

A Public ABI interface may lower conceptually to:

```text
context/reference

public dispatch table

public drop operation where ownership requires it

ABI descriptor
```

For example:

```text
ImageDecoder
    ↓ lowering

context*
vtable*
```

with generated entries equivalent to:

```text
drop
info
decode
```

The exact physical representation is part of the Public ABI specification/runtime, not source-level boilerplate.

---

# 23. No manual `PluginHandle` requirement

A normal user should not need to write:

```tn
struct PluginHandle { ... }

plugin_create(...)
plugin_destroy(...)
```

when a public interface already expresses:

```text
stateful object

methods

ownership/lifetime
```

The compiler/runtime may internally use an opaque context pointer or equivalent representation.

The interface itself is the user-facing handle.

---

# 24. Cross-library destruction

Memory/resources created by a dynamic library must not be implicitly destroyed using unrelated host allocation/runtime machinery.

For an owned Public ABI interface value:

```tn
let decoder =
    DynamicLibrary.load<ImageDecoder>(path)?
```

when the value is dropped:

```text
drop decoder
    ↓
compiler-generated public ABI drop operation
    ↓
originating library destroys its own implementation
```

This prevents the common error:

```text
library allocates
host frees using incompatible allocator/runtime
```

---

# 25. Stateful implementations

A library may internally implement:

```tn
struct PngDecoder implements ImageDecoder {
    ...
}
```

The consumer does not need to know:

```text
concrete implementation type

implementation layout

allocator choice

private fields

private dependencies
```

Only the Public ABI contract is shared.

---

# 26. Public interfaces and Phase 52

Phase 52 established meaningful interfaces as the preferred abstraction for open polymorphism.

Phase 53 reuses that mechanism for binary boundaries.

Therefore Public ABI does not introduce a separate:

```text
PluginObject

DynObject

AbiObject

PublicObject
```

type hierarchy.

An `extern(public) interface` is sufficient.

---

# 27. Empty interfaces remain invalid

Phase 52 rules remain in force.

This is invalid:

```tn
interface Any {}
```

and remains invalid as a Public ABI escape hatch:

```tn
extern(public) interface Any {}
```

Public interfaces must have meaningful behavioral requirements.

They cannot be used to recreate unrestricted `AnyValue` semantics across binary boundaries.

---

# 28. Public interface restrictions

Phase 53 MVP should reject interface methods whose ABI cannot be represented stably.

Initially, this likely excludes or restricts:

```text
generic methods

compiler-private closures

unbounded erased generic state

types without PublicAbiCompatible projection

unstable compiler calling conventions
```

Every public interface method must lower to a stable public function signature.

---

# 29. Generics are not direct Public ABI symbols

This is not directly exportable:

```tn
extern(public) function sort<T>(
    values: write Slice<T>
)
```

A generic declaration is not itself a single binary ABI symbol.

Public ABI exports must be monomorphic or use an explicitly defined runtime interface/erasure mechanism.

---

# 30. Public method generic restrictions

For the MVP:

```text
generic methods on extern(public) interfaces
```

are rejected unless future ABI rules explicitly define how they are represented.

This avoids silently creating compiler-version-dependent instantiation protocols.

---

# 31. Public `Slice<T>`

Natural source code should remain possible:

```tn
function decode(
    write self,
    input: read Slice<u8>,
)
```

The user should not need to introduce:

```text
PublicSlice<u8>
AbiSlice<u8>
StableSlice<u8>
```

The compiler instead uses the canonical Public ABI projection of `Slice<T>` when valid.

---

# 32. Public `Result<T,E>`

Likewise:

```tn
function decode(...)
    -> Result<Image, DecodeError>
```

should be allowed when:

```text
T has a valid Public ABI projection

E has a valid Public ABI projection
```

The source-level `Result` remains the normal TypedNative type.

The compiler owns the stable boundary representation.

---

# 33. Public optional values

Similarly:

```tn
function lookup(...)
    -> Entry?
```

may participate when `Entry` has a valid Public ABI projection.

The compiler/runtime defines the canonical Public ABI optional representation.

Internal optional representation is not frozen.

---

# 34. Types without a safe public projection

Some types may not initially have a Public ABI projection.

Examples may include:

```text
arbitrary closures

internal classes

compiler-private interface objects

unrestricted reflection values

runtime-specific allocator objects

arbitrary AnyValue-like containers
```

Such values must cross the boundary through a public interface, opaque owner, public struct, or another explicitly supported representation.

---

# 35. Dynamic loading

The high-level TypedNative dynamic loading API is:

```tn
let decoder =
    DynamicLibrary.load<ImageDecoder>(
        path
    )?
```

This is the normal TypedNative-to-TypedNative dynamic library workflow.

---

# 36. Typed result

`DynamicLibrary.load<Api>()` returns the requested typed Public ABI root value directly.

It does not require the user to manually manage:

```text
LoadedLibrary<Api>

LibraryHandle

ApiTable

PluginInstance

SymbolResolver
```

unless a lower-level API is intentionally requested.

---

# 37. Loader responsibilities

Conceptually:

```text
DynamicLibrary.load<Api>(path)
    ↓
open platform dynamic library
    ↓
locate TypedNative Public ABI descriptor
    ↓
validate family
    ↓
validate major version
    ↓
validate target compatibility
    ↓
validate required ABI structure
    ↓
construct typed Api value
```

Only after validation succeeds does typed access become available.

---

# 38. Structural ABI validation

Dynamic loading must not trust symbol names alone.

The loader validates structural ABI information.

Potential checks include:

```text
ABI family

major version

target architecture

pointer width

endianness where relevant

calling convention

public type representations

method/function signatures

required runtime ABI epoch
```

The exact descriptor format is runtime/toolchain infrastructure.

---

# 39. ABI descriptor

The compiler emits a Public ABI descriptor for each ABI root.

Conceptually it contains information sufficient to perform compatibility validation.

It may include:

```text
family identifier

major version

target ABI

public method signatures

public type layout descriptors

required public runtime ABI version

structural fingerprint/hash
```

The descriptor is generated automatically.

Users do not manually define it.

---

# 40. ABI fingerprint

The compiler may generate a:

```text
PublicAbiFingerprint
```

for:

```text
diagnostics

artifact inspection

caching

fast mismatch detection
```

However:

> fingerprint equality may prove exact ABI equality, but fingerprint inequality alone must not define all future compatibility semantics.

If compatible additive evolution is introduced later, structural compatibility may be broader than identical hashes.

---

# 41. Stable symbols are compiler-generated

The compiler/runtime may generate stable entry symbols required for Public ABI discovery.

Users should not need to annotate every method with:

```tn
@symbol("...")
```

Public symbol naming must not depend on compiler-private native mangling.

---

# 42. `@symbol` remains an escape hatch

The existing neutral symbol override from Phase 49 may remain available for:

```text
legacy compatibility

foreign integration

explicit external naming requirements
```

but it is not part of the normal Public ABI workflow.

---

# 43. Low-level dynamic loading

A lower-level API may exist:

```tn
let library =
    DynamicLibrary.open(path)?

let symbol =
    library.symbol<SomeFn>("name")?
```

This is appropriate for:

```text
C libraries

legacy dynamic libraries

manual foreign ABI work

debugging/tools
```

It is not the preferred TypedNative Public ABI path.

---

# 44. No dynamic unload in the MVP

Phase 53 MVP does not provide safe general-purpose dynamic library unloading.

Loaded TypedNative Public ABI libraries remain resident until process/runtime shutdown.

This avoids dangling:

```text
function pointers

public interface vtables

TypeInfo pointers

static metadata

library globals

TLS

background threads

callbacks

objects created by the library
```

---

# 45. No `unload()` API in v1

The following is intentionally absent:

```tn
library.unload()
```

Safe unloading may be designed later using explicit lifetime tracking if concrete use cases justify the complexity.

---

# 46. Hot reload is not dynamic unload

Hot reload additionally requires:

```text
state migration

thread quiescence

callback invalidation

old-code lifetime tracking

global-state migration

TLS coordination
```

Therefore hot reload is explicitly outside Phase 53 MVP.

---

# 47. Library lifecycle

The MVP lifecycle is:

```text
load
    ↓
validate Public ABI
    ↓
obtain typed public interface/root
    ↓
use normally
    ↓
drop instances/resources normally
    ↓
library code remains resident
    ↓
process/runtime shutdown
```

No hidden TypedNative module initialization is implied merely by loading the binary.

---

# 48. Explicit application initialization

If a plugin requires initialization, it should be represented explicitly in the API.

Example:

```tn
@abi("renderer", major: 1)
export extern(public) interface RendererPlugin {
    function initialize(
        write self,
        config: read RendererConfig,
    ) -> Result<void, RendererError>

    function render(
        write self,
        frame: read Frame,
    ) -> Result<void, RendererError>
}
```

Loading the DLL itself does not semantically replace:

```text
initialize()
```

---

# 49. No hidden module runtime initialization

Consistent with Phase 45:

```text
import
load
```

must not imply arbitrary source-level module initialization.

Platform loaders may perform unavoidable platform-runtime mechanics, but TypedNative user initialization remains explicit in the declared API.

---

# 50. Error model

High-level loading returns:

```text
Result<Api, DynamicLibraryError>
```

because failure reason matters.

Potential categories include:

```text
NotFound

InvalidLibrary

MissingPublicAbiDescriptor

WrongAbiFamily

IncompatibleMajorVersion

WrongTarget

IncompatiblePublicAbi

LoadFailure
```

Exact enum spelling remains open.

---

# 51. Why loading does not return `Api?`

Unlike `try_cast<T>()`, dynamic library failure has actionable diagnostic information.

Therefore:

```text
Result<Api, Error>
```

is preferable to:

```text
Api?
```

---

# 52. Unwinding across Public ABI

Exceptions/panics/unwind must not cross a Public ABI boundary.

A public call must return failure as data.

Example:

```tn
function decode(...)
    -> Result<Image, DecodeError>
```

If internal code panics, the runtime/compiler must ensure the unwind does not cross into another binary component.

---

# 53. Panic boundary behavior

Exact panic policy remains runtime-specific, but the ABI invariant is:

```text
panic/unwind never crosses Public ABI
```

Possible implementation policies include:

```text
catch and convert where explicitly supported

invoke configured panic boundary handler

terminate the failing component/process
```

The policy itself is not encoded as ordinary ABI unwinding.

---

# 54. Mutable public globals

Phase 53 MVP should avoid public mutable globals.

Instead of:

```tn
extern(public) let global_state: State
```

prefer:

```tn
extern(public) function state(...)
```

or methods on a public interface.

Mutable globals complicate:

```text
initialization

synchronization

ownership

TLS

evolution
```

without providing essential capability.

---

# 55. Public constants

Compile-time public constants may be exposed when their representation/value semantics are well-defined.

However their exact symbol/data-export model should remain separate from mutable runtime storage.

---

# 56. Public function pointers

Public ABI-compatible function pointers use the Public ABI calling convention.

Conceptually:

```tn
extern(public) function(...)
```

is part of the function pointer type.

A Public ABI function pointer is not interchangeable with:

```text
internal function pointer

extern(native) function pointer

extern(C) function pointer
```

unless an explicit compatible conversion exists.

---

# 57. Public callbacks

Callbacks crossing the boundary must themselves use Public ABI-compatible signatures.

Example:

```tn
@repr(public)
struct HostCallbacks {
    log:
        extern(public) function(
            level: LogLevel,
            message: read Slice<u8>,
        ),
}
```

The compiler projects all supported source-level types into canonical Public ABI representations.

---

# 58. Public ABI and ownership

Ownership must remain explicit at the source level.

For example:

```tn
function consume(
    move self,
    resource: move Resource,
)
```

may only be admitted when `Resource` has a Public ABI ownership representation whose destruction responsibility is unambiguous.

The ABI layer must not silently infer cross-library ownership transfer from raw pointers.

---

# 59. Prefer public interfaces for owned state

Stateful library-owned objects should normally cross the ABI as public interfaces rather than raw public structs.

Good:

```tn
extern(public) interface Decoder {
    function decode(...)
}
```

The implementation remains private and may evolve freely.

---

# 60. Prefer `@repr(public)` for small stable values

Good candidates:

```text
coordinates

dimensions

IDs

status values

small configuration records

timestamps with defined units

fixed protocol records
```

These values benefit from direct by-value ABI representation.

---

# 61. Do not freeze complex runtime containers unnecessarily

Types such as:

```text
String

Array<T>

HashMap<K,V>

UniquePtr<T>

Rc<T>

Arc<T>
```

should not automatically have their internal layout frozen merely because they appear in public APIs.

If supported, they cross through canonical Public ABI projection or interface/opaque representation.

---

# 62. Public ABI and standard library evolution

The ABI projection model allows:

```text
internal String representation changes

internal Array representation changes

allocator model changes

runtime bookkeeping changes
```

without automatically breaking every public library.

Only the canonical Public ABI projection remains stable.

---

# 63. Cross-compiler compatibility

A key target scenario is:

```text
host:
    compiled with TypedNative compiler version A

library:
    compiled with TypedNative compiler version B
```

They may communicate if:

```text
Public ABI family matches

major version is compatible

target is compatible

structural ABI validation succeeds
```

even if:

```text
NativeAbiKey differs
```

---

# 64. Compatibility is validated structurally

Public ABI compatibility is not defined solely as:

```text
compiler version equality
```

nor:

```text
binary descriptor byte equality
```

The runtime/compiler validates the relevant ABI structure.

This keeps Public ABI separate from Native ABI.

---

# 65. ABI tooling

The compiler should be able to emit inspectable ABI metadata.

Candidate command:

```text
typednative abi dump library
```

or:

```text
typednative build --emit-abi
```

Exact CLI is outside the language semantics.

Useful output includes:

```text
ABI family

major version

target

public types

public methods/functions

public representations

fingerprint
```

---

# 66. ABI diff tooling

A future/companion tool may compare two ABI manifests:

```text
typednative abi diff old.tnabi new.tnabi
```

and classify changes such as:

```text
compatible

breaking

representation changed

method removed

method signature changed

enum representation changed
```

This is tooling, not language syntax.

---

# 67. Metadata location

Public ABI metadata may be:

```text
embedded in the binary

optionally emitted as external .tnabi artifact
```

The embedded descriptor is authoritative for runtime loading.

An external manifest is useful for CI/tooling.

---

# 68. No manual capability system in MVP

Phase 53 does not initially require:

```text
capability bitsets

feature ID registries

member-presence probing

optional vtable tails
```

Major versioning plus ordinary methods are sufficient for the MVP.

These mechanisms may be introduced if maintaining compatibility within one major version becomes a demonstrated need.

---

# 69. No manual prefix vtables in MVP

The user does not write:

```tn
struct Api {
    abi_size: usize,
    ...
}
```

to obtain evolution.

The compiler owns the generated ABI descriptor/vtable format.

If prefix-compatible public interface evolution becomes necessary, it can be added at the compiler/runtime layer without forcing manual vtable boilerplate into ordinary code.

---

# 70. Public API example

Library contract:

```tn
@repr(public)
enum DecodeError {
    InvalidData,
    Unsupported,
}

@repr(public)
struct ImageInfo {
    width: u32,
    height: u32,
}

@abi("image-decoder", major: 1)
export extern(public) interface ImageDecoder {
    function info(
        read self
    ) -> ImageInfo

    function decode(
        write self,
        input: read Slice<u8>,
    ) -> Result<Image, DecodeError>
}
```

---

# 71. Consumer example

```tn
let decoder =
    DynamicLibrary.load<ImageDecoder>(
        plugin_path
    )?

let info =
    decoder.info()

let image =
    decoder.decode(data)?
```

The user sees normal TypedNative code.

---

# 72. Conceptual compiler lowering

The compiler/runtime may internally generate something equivalent to:

```text
PublicAbiDescriptor {
    family
    major
    target
    fingerprint
    type descriptors
    interface descriptor
}

ImageDecoderValue {
    context*
    public_vtable*
}

ImageDecoderVTable {
    drop
    info
    decode
}
```

along with canonical projections for:

```text
Slice<u8>

Result<Image, DecodeError>

Image

ImageInfo
```

None of this requires handwritten user boilerplate.

---

# 73. Public ABI loading pipeline

Conceptually:

```text
path
  ↓
platform loader
  ↓
TypedNative Public ABI descriptor
  ↓
family validation
  ↓
major validation
  ↓
target validation
  ↓
type/signature validation
  ↓
typed interface construction
  ↓
normal TypedNative calls
```

---

# 74. Public ABI design hierarchy

When exposing a binary API, prefer:

```text
small stable value
    → @repr(public)

stateful behavior
    → extern(public) interface

foreign C compatibility
    → extern(C)

same-toolchain/internal component
    → extern(native)
```

This keeps each ABI domain focused.

---

# 75. Strong freeze candidates

1. Public ABI is distinct from Internal, Native, and C ABI.
2. Public ABI is opt-in.
3. `extern(public)` declares participation in the Public ABI.
4. `export` visibility does not imply Public ABI stability.
5. `@abi("family", major: N)` identifies a public binary contract.
6. `@repr(public)` defines stable by-value public representation.
7. Internal type layout need not equal Public ABI projection.
8. The compiler may project normal source types such as `Slice`, `Result`, and optional values into stable Public ABI forms.
9. The user should not need Public-specific wrapper types merely to express ordinary concepts.
10. Public interfaces are the primary stateful Public ABI abstraction.
11. Public interface lowering generates context/dispatch/drop machinery automatically.
12. Users do not manually write plugin handles/vtables in the common case.
13. Cross-library destruction is routed through the originating public implementation/runtime contract.
14. Empty `Any`-style public interfaces remain invalid.
15. Public generic declarations are not direct ABI symbols.
16. Public interface generic methods are excluded from the MVP.
17. `DynamicLibrary.load<Api>(path)` is the primary TypedNative dynamic-loading API.
18. Typed API access is granted only after runtime ABI validation.
19. Symbol-name equality alone is insufficient for TypedNative Public ABI compatibility.
20. Public ABI metadata is compiler-generated.
21. Public symbol naming must not depend on compiler-private native mangling.
22. Dynamic unloading is not supported in the MVP.
23. Hot reload is outside the MVP.
24. Loading a library does not imply arbitrary TypedNative module initialization.
25. Initialization remains explicit through the declared API.
26. Public ABI calls cannot unwind across binary boundaries.
27. Mutable public globals are excluded from the MVP.
28. Major-version bump is the initial mechanism for breaking ABI evolution.
29. Full resilient structs/enums/vtables are deferred.
30. Public ABI compatibility may hold even when `NativeAbiKey` differs.

---

# 76. Open decisions

```text
exact syntax/details of @abi arguments

whether family is arbitrary string, package-qualified identifier, or structured ID

exact canonical Public ABI projection for:
    Slice<T>
    T?
    Result<T,E>
    String
    owned interface values

exact bool public representation

whether usize/isize are allowed directly in Public ABI

exact public interface ownership representation

public object construction pattern

whether public interface methods may return owned public interfaces

exact dynamic library error enum names

exact Public ABI runtime epoch/versioning model

exact embedded descriptor format

public ABI symbol discovery mechanism

exact tooling CLI

whether additive compatible evolution inside one major is later introduced

whether extensible public enums are later introduced

whether resilient public value structs are later introduced

safe unloading model, if ever required
```

---

# 77. Required tests

## Public ABI identity

```text
matching family + major accepted

wrong family rejected

wrong major rejected

different NativeAbiKey but compatible Public ABI accepted
```

## Public values

```text
@repr(public) scalar struct layout stable

nested public struct valid

non-public-layout field rejected

breaking field type change detected

enum representation validated
```

## Public projection

```text
Slice<u8> parameter projected correctly

Result<T,E> projected correctly when T/E compatible

optional projected correctly when supported

unsupported source type rejected at compile time
```

## Public interfaces

```text
interface implementation loads dynamically

method dispatch reaches library implementation

borrow/read/write receiver semantics preserved

owned interface drop calls originating library drop path

NeedsDrop implementation destroyed exactly once

empty public interface rejected
```

## Loader

```text
missing library → Result error

missing descriptor → Result error

wrong ABI family → Result error

wrong major → Result error

target mismatch → Result error

signature/layout mismatch → Result error

compatible library → typed API value
```

## ABI boundary

```text
panic/unwind cannot cross boundary

invalid generic public method rejected

compiler-private type rejected

mutable public global rejected
```

## Library lifetime

```text
loaded code remains resident

function/method pointer remains valid for process lifetime

dropping interface instance does not unload library
```

---

# 78. Cross-phase alignment

## Phase 24

Public interfaces reuse normal TypedNative interface semantics.

The Public ABI changes representation/lowering, not the conceptual interface model.

## Phase 37

Cross-library ownership and destruction must preserve move/drop/lifecycle rules.

`NeedsDrop` remains exact-once.

## Phase 40

Pointer/raw memory invariants are not weakened by Public ABI.

Unsafe/raw interop remains under trusted mechanisms.

## Phase 44

Public ABI family identity is distinct from internal declaration/compiler-instance identity.

## Phase 45

Loading a dynamic library does not create hidden TypedNative module initialization semantics.

Initialization remains explicit.

## Phase 46

Public Result/optional projections may preserve normal TypedNative control-flow ergonomics.

## Phase 49

Phase 53 builds on the ABI-domain separation established by Phase 49.

Relationship:

```text
extern(C)
    foreign C ABI

extern(native)
    TypedNative native/compiler ABI

extern(public)
    stable TypedNative public ABI
```

## Phase 50

Standard-library types do not automatically freeze their internal representation.

Public ABI projection may provide stable boundary representations without constraining internal library evolution.

## Phase 51

Dynamic library path discovery/loading belongs to hosted runtime/platform facilities.

The resource/lifecycle model should align with normal TypedNative OS abstractions.

## Phase 52

Public ABI polymorphism reuses meaningful interfaces.

Universal empty interfaces remain invalid.

Public runtime type identity must not be confused with Public ABI family identity.

---

# 79. MVP

Phase 53 MVP contains:

```text
extern(public)

@abi("family", major: N)

@repr(public)

PublicAbiCompatible validation

compiler-generated Public ABI descriptors

public interface lowering

canonical projection for selected core types

DynamicLibrary.load<Api>(path)

runtime structural ABI validation

process-lifetime library residency

no unwind across boundary

major-version breaking evolution
```

Explicitly deferred:

```text
safe unload

hot reload

full resilient structs

extensible enum ABI

optional vtable tails

capability registries

cross-library exceptions

direct generic public symbols

automatic arbitrary container ABI

mutable public globals
```

---

# 80. Final design position

The ordinary user-facing Public ABI should look like ordinary TypedNative.

Definition:

```tn
@repr(public)
enum DecodeError {
    InvalidData,
    Unsupported,
}

@repr(public)
struct ImageInfo {
    width: u32,
    height: u32,
}

@abi("image-decoder", major: 1)
export extern(public) interface ImageDecoder {
    function info(
        read self
    ) -> ImageInfo

    function decode(
        write self,
        input: read Slice<u8>,
    ) -> Result<Image, DecodeError>
}
```

Consumption:

```tn
let decoder =
    DynamicLibrary.load<ImageDecoder>(
        plugin_path
    )?

let info =
    decoder.info()

let image =
    decoder.decode(data)?
```

The compiler/runtime handles:

```text
stable entry symbols

public ABI descriptor

ABI fingerprint

runtime compatibility validation

context/handle representation

dispatch table

drop thunk

canonical Slice projection

canonical Result projection

library residency
```

The language therefore follows four rules:

> Do not make users write a vtable when the compiler can generate it.

> Do not make users write a handle when the interface already represents the stateful object.

> Do not freeze standard-library internal layouts merely because their values cross a binary boundary.

> Do not build complex ABI evolution machinery until major-versioning is proven insufficient.

This keeps the Public ABI natural for small plugins, while preserving a clean path toward larger independently versioned binary ecosystems.
