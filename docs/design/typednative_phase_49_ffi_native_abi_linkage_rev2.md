# TypedNative Design — Phase 49

## FFI, Native ABI, Linkage & C Interop Tooling

**Status:** Draft Design — Revision 2  
**Phase:** 49  
**Decision status (G14):** The §88 open decisions are resolved or explicitly
carried in the Phase 49 feature Plan's decision ledger
(`docs/plans/phase-49-ffi-native-abi-plan.md` §2). No frozen `docs/plans/*`
document changes here; Design §87 adoption and the §89 cross-phase revisions
remain the Phase 49 specification-phase freeze gate.
**Scope:** FFI bidirecional, C ABI, Native ABI, linkage, foreign symbols, callbacks, foreign globals, `@repr(C)`, `@opaque`, C translation/import, header generation, build integration, trust boundaries e ABI compatibility.

---

# 1. Objective

Phase 49 defines TypedNative's binary interoperability model.

The phase covers three ABI domains:

```text
Internal ABI
    compiler-private calling/lowering contract

Native ABI
    TypedNative ↔ TypedNative binary ABI
    explicit and versioned

C ABI
    TypedNative ↔ C interoperability
```

The C boundary is bidirectional:

```text
TypedNative → C
C → TypedNative
```

and includes foreign imports, foreign-callable TypedNative functions, callbacks, foreign globals, C-compatible records, C header translation/import, and C header generation.

Phase 49 deliberately separates:

```text
memory layout
calling ABI
linkage
symbol identity
module visibility
ownership
trust
effects
build generation
```

These are independent semantic axes.

---

# 2. Phase structure

```text
49A — FFI / ABI / Linkage Core

49B — C Translation
      C AST → ForeignDecl IR → TypedNative source
      `typednative translate-c`

49C — Integrated C Import
      `import c "header.h" as name`
      implemented through Layer C / GeneratedNamespace

49D — C Header Generation
      TypedNative extern(C) declarations → validated C header
```

49B, 49C, and 49D consume the rules established by 49A and must not weaken the ABI validator.

---

# 3. Core principles

1. Internal ABI, Native ABI, and C ABI are distinct.
2. ABI compatibility is target-dependent.
3. ABI compatibility may differ by use position.
4. `@repr(C)` controls memory representation only.
5. C ABI v1 supports a deliberately narrow direct-value set.
6. Aggregate-by-value C parameters are deferred.
7. Direct aggregate C returns are deferred.
8. Raw pointers are the primary foreign memory representation.
9. FFI never infers ownership.
10. Foreign code is outside TypedNative's static verification boundary.
11. `extern(C)` marks a foreign boundary but does not require redundant `trusted` syntax on every declaration.
12. `trusted` remains reserved for explicit TypedNative assumptions/operations the compiler cannot prove.
13. Foreign globals use opaque effect tracking.
14. Native ABI is explicitly versioned.
15. Native ABI versioning participates in physical compilation identity.
16. Linker symbol identity is distinct from TypedNative declaration identity.
17. Module `export` is distinct from linker export.
18. Generic declarations are not linker-level generic symbols.
19. Source overload groups do not exist at linker resolution time.
20. No unwind crosses an FFI boundary in v1.
21. C++ ABI and C variadics are deferred.
22. Integrated C import reuses Layer C build generation rather than introducing a parallel generator/cache model.

---

# 4. ABI domains

## 4.1 Internal ABI

The Internal ABI is compiler-private. It governs ordinary compiler-controlled calls and may change with backend, optimization strategy, aggregate lowering, hidden arguments, temporaries, enum layout optimization, and internal calling-convention decisions.

It is not a public compatibility promise.

## 4.2 Native ABI

The Native ABI is an explicit TypedNative binary contract for separately compiled TypedNative components.

It is versioned through:

```text
NativeAbiEpoch
```

and may support richer TypedNative-native values than C ABI.

## 4.3 C ABI

The C ABI follows the selected target platform's C ABI.

Examples:

```text
System V AMD64
Windows x64
AAPCS64
```

The same source-level `@repr(C)` type may be classified differently by different targets when used in call positions.

---

# 5. ABI compatibility model

Conceptually:

```text
AbiCompatible<
    AbiKind,
    T,
    Position,
    TargetAbi
>
```

where:

```text
AbiKind :=
    InternalAbi
    NativeAbi
    CAbi
```

and:

```text
Position :=
    Field
    Parameter
    Return
    Global
    FunctionPointer
```

A type may be compatible in one position and incompatible in another.

---

# 6. C ABI v1 direct-value policy

Candidate directly supported classes:

```text
i8 i16 i32 i64
u8 u16 u32 u64
isize usize
f32 f64
Ptr<T>
extern(C) function pointers
```

All remain subject to target ABI representability.

---

# 7. Aggregate-by-value is deferred

Invalid in C ABI v1:

```tn
@repr(C)
struct Vec2C {
    x: f32,
    y: f32,
}

extern(C) function process(
    value: Vec2C
)
```

Also invalid:

```tn
extern(C) function make_vec2() -> Vec2C
```

Preferred pointer-based boundary:

```tn
extern(C) function process(
    value: Ptr<Vec2C>
)
```

Future aggregate-by-value support requires dedicated target ABI classification for SysV, Windows x64, AAPCS, hidden `sret`, HFA/HVA, and related rules.

---

# 8. `extern(ABI)`

```tn
extern(C) function strlen(
    value: Ptr<u8>
) -> usize
```

A bodyless declaration means external import.

A declaration with a body means a TypedNative function emitted with the declared ABI:

```tn
extern(C) function add(
    a: i32,
    b: i32
) -> i32 {
    return a + b
}
```

---

# 9. `extern(C)` is a foreign boundary, not a `trusted` alias

`extern(C)` means:

```text
foreign ABI boundary
opaque foreign implementation or caller
foreign effects by default
foreign input/output validation rules apply
```

It does not mean every body is unchecked or every declaration needs a `trusted` keyword.

`trusted` remains meaningful only where TypedNative code explicitly assumes or establishes invariants the compiler cannot prove.

---

# 10. Outbound calls

Calling a bodyless `extern(C)` declaration crosses into unverified foreign code.

The compiler cannot prove the callee preserves pointer lifetime, avoids hidden global state, avoids retaining pointers, avoids arbitrary mutation, avoids IO, or avoids reentrant callbacks.

Therefore foreign calls carry conservative foreign effects.

---

# 11. Inbound calls

A bodyful `extern(C)` function may be called by foreign code.

```tn
extern(C) function receive(
    ptr: Ptr<u8>,
    len: usize
) {
    ...
}
```

Its body remains normally type-checked, but inbound arguments did not pass through TypedNative's type system.

Only inbound-valid ABI types may be materialized directly.

---

# 12. Trusted assumptions inside inbound boundaries

```tn
extern(C) function receive(
    ptr: Ptr<u8>,
    len: usize
) {
    if (ptr == null && len != 0) {
        return
    }

    let data = trusted Slice.from_raw_parts(
        ptr,
        len
    )

    process(data)
}
```

Mechanical checks prove only what is actually checkable. Properties such as pointer lifetime and readable byte range may still require an explicit trusted operation.

---

# 13. `CInboundValid`

```text
CInboundValid<T, TargetAbi>
```

answers:

> Can an ABI-valid foreign value be materialized directly as a valid TypedNative value of `T`?

Likely valid in v1:

```text
integer scalars
supported floating-point scalars
Ptr<T>
compatible extern(C) function pointers
```

Likely invalid:

```text
NonNull<T>
safe references
Slice<T>
String
bool with stricter canonical representation
char with Unicode scalar invariant
payload enums
ownership-bearing wrappers
```

---

# 14. Raw `Ptr<T>`

`Ptr<T>` carries no automatic guarantee of non-nullness, alignment, lifetime, ownership, initialized pointee, exclusive access, or thread safety.

It is the preferred raw foreign pointer representation.

---

# 15. `NonNull<T>` inbound restriction

Invalid in C ABI v1:

```tn
extern(C) function callback(
    ptr: NonNull<User>
) {
    ...
}
```

Preferred:

```tn
extern(C) function callback(
    ptr: Ptr<User>
) {
    ...
}
```

then establish `NonNull<User>` explicitly.

---

# 16. FFI does not infer ownership

Given:

```c
Thing* create_thing(void);
void destroy_thing(Thing*);
```

the raw declarations are conceptually:

```tn
extern(C) function create_thing()
    -> Ptr<CThing>

extern(C) function destroy_thing(
    thing: Ptr<CThing>
)
```

The compiler does not infer ownership transfer or consumption.

Safe wrappers encode that separately.

---

# 17. Ownership wrapper pattern

```tn
struct Thing {
    handle: NonNull<CThing>,
}
```

The wrapper may participate in TypedNative lifecycle semantics and explicitly call the foreign destructor.

Raw ABI representation and TypedNative ownership remain separate.

---

# 18. `read`, `write`, `move` do not map to C pointer qualifiers

`read ptr: Ptr<T>` means read access to the pointer value, not `const T*`.

`write` does not automatically imply exclusive pointee ownership.

Pointee access remains a separate raw-memory contract.

---

# 19. External symbol naming

By default:

```text
external symbol name = source declaration name
```

Optional override:

```tn
@symbol("sqlite3_open")
extern(C) function sqlite_open(...) -> i32
```

and:

```tn
@symbol("tn_receive")
extern(C) function receive(...) {
    ...
}
```

`@symbol` is direction-neutral: it identifies the linker-visible symbol name.

---

# 20. Module export vs linker export

Phase 43 `export` means TypedNative module visibility.

It does not mean linker export.

Conceptually:

```text
ModuleVisibility :=
    Local
    Exported

LinkageKind :=
    Internal
    ExternalImport
    ExternalExport

AbiKind :=
    InternalAbi
    NativeAbi
    CAbi
```

These remain orthogonal.

---

# 21. `@repr(C)`

```tn
@repr(C)
struct Point {
    x: f32,
    y: f32,
}
```

controls:

```text
field order
offset
padding
alignment
memory representation
```

It does not automatically grant by-value call compatibility, ownership compatibility, inbound validity, linkage, or symbol export.

---

# 22. FFI predicates

```text
CLayoutEligible<T, TargetAbi>
```

Can a C-compatible memory layout be computed?

```text
CReprEligible<T, TargetAbi>
```

May the value participate as raw `@repr(C)` data under TypedNative lifecycle/property rules?

```text
CAbiCompatible<T, Position, TargetAbi>
```

May `T` appear directly in this ABI position?

```text
CInboundValid<T, TargetAbi>
```

Can arbitrary ABI-valid foreign input be directly materialized as a valid TypedNative value?

These are distinct questions and must not collapse into one `FfiSafe<T>` flag.

---

# 23. `CReprEligible`

Initial rule:

```text
CReprEligible<T, TargetAbi> =
    CLayoutEligible<T, TargetAbi>
    &&
    TriviallyRelocatable<T>
    &&
    !NeedsDrop<T>
```

If `TriviallyRelocatable` does not imply address independence under the final property lattice, also require:

```text
!FixedAddress<T>
```

Eligibility is structural/transitive.

---

# 24. Why `TriviallyRelocatable` alone is insufficient

A type may be byte-relocatable while still carrying exactly-once destruction obligations.

Therefore `TriviallyRelocatable<T>` does not imply safe arbitrary copying by C.

`NeedsDrop` must remain independent.

---

# 25. `@repr(C)` and `NeedsDrop`

Invalid:

```tn
@repr(C)
struct ForeignValue {
    resource: ResourceOwner,
}
```

when `ResourceOwner` requires TypedNative destruction semantics.

Preferred:

```tn
@repr(C)
struct CRawThing {
    handle: Ptr<void>,
}

struct Thing {
    raw: CRawThing,
}
```

---

# 26. Fixed arrays in C layout

```tn
@repr(C)
struct Packet {
    hash: Array<u8, 32>,
    size: u32,
}
```

may be C-layout-compatible when the element and target layout are valid.

That does not imply direct by-value C parameter/return compatibility.

---

# 27. Dynamic TypedNative types

No implicit C ABI in v1 for:

```text
Array<T>
Slice<T>
String
T?
Result<T,E>
classes
interface values
closures
GC-managed/runtime handles
```

Use explicit raw ABI wrappers.

---

# 28. Fieldless enums

A fieldless enum with explicit integer representation may interoperate through that integer representation.

```tn
@repr(u32)
enum Status {
    Ok = 0,
    Failed = 1,
}
```

This does not imply semantic identity with a C enum.

Payload enums remain outside C ABI v1.

---

# 29. `bool` and `char`

TypedNative `bool` is not automatically C `_Bool`/`bool`.

TypedNative `char` is not automatically C `char`, `wchar_t`, or `char32_t`.

Bindings should use explicit ABI-compatible scalar types until exact mappings are frozen.

---

# 30. C integer type family

The importer may expose target-correct C aliases/types such as:

```text
c_char
c_schar
c_uchar
c_short
c_ushort
c_int
c_uint
c_long
c_ulong
c_longlong
c_ulonglong
c_size_t
c_ptrdiff_t
```

This prevents incorrect target-independent assumptions such as equating every C `long` with one fixed TypedNative width.

---

# 31. Function pointer ABI

These are distinct function types:

```text
function(i32) -> void
extern(C) function(i32) -> void
extern(native) function(i32) -> void
```

Calling convention participates in function-pointer type identity.

---

# 32. Callbacks

```tn
extern(C) function register_callback(
    callback: extern(C) function(
        value: i32,
        context: Ptr<void>
    ) -> void,

    context: Ptr<void>
)
```

Closures with hidden capture environments are not automatically C-compatible. Use an explicit function pointer plus context pointer.

Foreign code may retain the callback/context, so retention lifetime is governed by the external API contract.

---

# 33. Foreign globals

Conceptually:

```tn
@symbol("global_counter")
extern(C) let global_counter: i32
```

The storage is foreign-owned.

TypedNative does not automatically initialize, destroy, or consume it.

`move` is rejected by default.

---

# 34. Foreign global identity and effects

Conceptually:

```text
ForeignStorageId =
    AbiKind
    + ExternalSymbol
    + TargetAbi
```

Foreign global access contributes:

```text
OpaqueGlobal
```

to effect/parallel analysis because foreign code may independently mutate it.

---

# 35. Foreign call effects

Foreign calls default to the existing opaque foreign/IO effect, conceptually:

```text
OpaqueIO
```

A future explicit foreign contract system may narrow effects.

---

# 36. No unwind across FFI

No TypedNative unwind crosses `extern(C)` in v1.

Foreign exceptions are not assumed safe to cross into TypedNative through C ABI.

Failures must be translated inside the boundary.

---

# 37. Native ABI

`extern(native)` represents an explicit TypedNative binary ABI.

It may eventually allow richer native TypedNative values than C ABI, provided both artifacts agree on the Native ABI contract.

---

# 38. `NativeAbiEpoch`

The Native ABI carries:

```text
NativeAbiEpoch
```

Increment when ABI-visible behavior changes, including:

```text
calling convention
Slice representation
String representation
enum layout
aggregate passing
hidden metadata
native function pointer representation
```

---

# 39. Integration with `CompilationInstanceId`

Conceptually:

```text
CompilationInstanceId =
    ...
    + Target
    + NativeAbiEpoch
    + CodegenRelevantConfiguration
```

This aligns Native ABI versioning with Phase 44 physical compilation identity.

---

# 40. `NativeAbiKey`

Full `CompilationInstanceId` equality is too strict for binary compatibility.

Define:

```text
NativeAbiKey =
    abi_projection(CompilationInstanceId)
```

Candidate components:

```text
TargetAbi
NativeAbiEpoch
DataLayoutClass
ABI-relevant feature set
```

`extern(native)` linking requires matching `NativeAbiKey`.

Mismatch is a hard error before runtime.

---

# 41. Generic linkage

Generic declarations are not direct linker symbols.

Invalid in v1:

```tn
extern(C) function foo<T>(...)
```

The same principle applies to unresolved const generics and generic `extern(native)` exports.

Use concrete monomorphic wrappers.

---

# 42. Overloads and native linkage

Source overload groups do not survive as one linker-level overloaded name.

Each external function has one concrete ABI signature and symbol.

---

# 43. Build system owns library discovery

FFI declarations define:

```text
ABI
symbol
signature
```

The build/link system defines:

```text
library search paths
static/shared selection
sysroot
frameworks
system packages
platform linker flags
```

Physical library location is not part of type identity.

---

# 44. Phase 49B — C Translation

CLI concept:

```bash
typednative translate-c sqlite3.h     --target x86_64-pc-windows-msvc     -I ./include     -o sqlite3.tn
```

The generated binding is visible, editable, auditable, and versionable.

49B should be implemented before integrated C import.

---

# 45. C translation architecture

```text
C header
    ↓
C preprocessor / Clang frontend
    ↓
Clang AST
    ↓
CImporter normalization
    ↓
ForeignDecl IR
    ↓
Phase 49 ABI validator
    ↓
TypedNative source
```

The importer is backend-independent.

---

# 46. `ForeignDecl IR`

Conceptual declarations include:

```text
ForeignFunction {
    source_name
    link_name
    calling_convention
    parameters
    return_type
    attributes
}
```

```text
ForeignRecord {
    name
    completeness
    fields
    layout metadata
}
```

plus:

```text
ForeignEnum
ForeignTypedef
ForeignConstant
ForeignFunctionPointer
```

This IR is shared by translation/import tooling.

---

# 47. 49B v1 supported constructs

Initial target:

```text
typedef
integer/float scalar types
pointers
function declarations
function pointer typedefs
complete structs
incomplete structs
fieldless enums
object-like constants/macros when representable
fixed arrays
```

All output remains subject to Phase 49 ABI validation.

---

# 48. `@opaque`

Incomplete C record:

```c
typedef struct sqlite3 sqlite3;
```

maps conceptually to:

```tn
@opaque
@repr(C)
struct sqlite3
```

`@opaque` means nominal identity is known but size, alignment, fields, and complete layout are unknown.

---

# 49. `CompleteLayout<T>`

Define a general property:

```text
CompleteLayout<T>
```

For opaque imported records:

```text
CompleteLayout<sqlite3> = false
```

Operations requiring complete layout fail:

```text
T.Size
T.Align
field access
by-value storage
fixed-array element layout
direct aggregate ABI
```

---

# 50. Opaque types are indirect-only in v1

Valid:

```tn
Ptr<sqlite3>
```

Invalid:

```tn
let value: sqlite3
Array<sqlite3, 4>
```

Invalid as direct field:

```tn
@repr(C)
struct Wrapper {
    value: sqlite3
}
```

Valid:

```tn
@repr(C)
struct Wrapper {
    value: Ptr<sqlite3>
}
```

---

# 51. C union is a v1 non-goal

All C unions are unsupported by importer v1:

```text
named unions
anonymous unions
nested unions
```

The importer emits a precise diagnostic and recommends a manual binding or C wrapper.

A future phase may introduce a restricted FFI-only C union representation.

---

# 52. Bitfields are a v1 non-goal

C bitfields are unsupported.

They must not be approximated as ordinary booleans/integers because layout depends on compiler and target-specific packing rules.

---

# 53. Anonymous structs

Anonymous structs may later be represented with stable generated names, but initial importer support is optional.

They may initially produce an explicit unsupported-declaration diagnostic.

---

# 54. C variadics and C++

Direct C varargs are unsupported in v1.

Direct C++ ABI is unsupported in v1.

Use C wrappers.

---

# 55. C macros

Object-like macros representable as compile-time constants may be translated.

Function-like macros are not generally translated in v1.

Example:

```c
#define SQLITE_OK 0
```

may become:

```tn
const SQLITE_OK = 0
```

---

# 56. `translate-c` strictness

Default mode is strict.

Unsupported declarations produce diagnostics rather than silently incorrect bindings.

A future:

```bash
--allow-unsupported
```

best-effort mode may exist for explicit source generation, but integrated compiler import remains strict.

---

# 57. Phase 49C — Integrated C Import

Preferred syntax:

```tn
import c "sqlite3.h" as sqlite
```

This is intentionally preferred over:

```tn
importc "sqlite3.h" as sqlite
```

and:

```tn
import c("sqlite3.h") as sqlite
```

because `c` qualifies the import provider/kind without introducing a new standalone import keyword or pretending to be an ordinary function call.

---

# 58. Meaning of `import c`

```text
import
    import operation

c
    source/provider kind

"sqlite3.h"
    external generation input

as sqlite
    local namespace name
```

It requests a generated namespace.

It does not execute arbitrary runtime initialization.

---

# 59. 49C is Layer C

This is normative.

Integrated C import is a specialization of Structural Metaprogramming Layer C / Build Generation.

```text
CImporter invocation
    ↓
Layer C generator execution
    ↓
ProductId / ActionKey
    ↓
GeneratedNamespace
    ↓
NamespaceRootProvider::Generated(ProductId)
```

No independent C-specific cache/dependency system exists.

---

# 60. No `CImportId`

Do not introduce:

```text
CImportId
```

as a new semantic identity.

Inputs such as header content, target, defines, include paths, flags, and toolchain already belong to the generator's:

```text
ActionKey
observed dependency set
ProductId
```

---

# 61. Layer C capabilities

The CImporter receives declared capabilities only.

Conceptually:

```tn
build input header = file("sqlite3.h")
build input clang = system_tool("clang")
```

along with declared configuration such as target, defines, include roots, sysroot, and relevant C flags.

No unrestricted ambient file/tool access is granted.

---

# 62. Observed dependencies

Transitive includes become observed dependencies.

If:

```c
#include "config.h"
```

is opened during import, changes to `config.h` invalidate the generator result through ordinary Layer C revalidation.

---

# 63. Transactional execution

C import inherits Layer C transactional semantics.

A failed generation does not commit a partially generated namespace.

---

# 64. Toolchain identity

The effective C frontend/toolchain identity participates in generator cache identity.

For external Clang this comes from the declared tool capability.

For embedded Clang/frontend integration it may be covered by compiler/generator implementation identity.

Changing the effective frontend must invalidate stale generated results when output semantics may differ.

---

# 65. Relevant action inputs

At minimum:

```text
target
C frontend/tool identity
language mode
defines
include paths
sysroot
relevant flags
primary header
```

Observed included files are tracked dynamically.

---

# 66. `#ifdef` and target specialization

The generated namespace is configuration-specific.

Conceptually:

```text
header
+
target
+
defines
+
include paths
+
sysroot
+
toolchain
=
generated C namespace
```

The same header may produce different namespaces under different target configurations.

---

# 67. Backend independence

Correct architecture:

```text
C header
   ↓
C frontend
   ↓
ForeignDecl IR
   ↓
GeneratedNamespace
   ↓
TypedNative semantic analysis
   ↓
LLVM / C / future backend
```

Do not use the C backend itself as the semantic importer.

---

# 68. Integrated import example

```tn
import c "sqlite3.h" as sqlite
```

Then:

```tn
let db: Ptr<sqlite.sqlite3>

let code = sqlite.sqlite3_open(
    path,
    &db
)
```

After generation, `sqlite` behaves as an ordinary generated namespace.

---

# 69. Phase 49D — C Header Generation

Pipeline:

```text
TypedNative semantic declarations
    ↓
Phase 49 ABI validation
    ↓
CHeader IR
    ↓
.h output
```

This is not blind textual conversion.

---

# 70. Header generation symmetry

49D uses the same ABI predicates as importing.

If:

```tn
extern(C) function process(
    values: Slice<u8>
)
```

fails `CAbiCompatible`, header generation must reject it rather than invent a representation.

Likewise, invalid `@repr(C)` records fail `CReprEligible`.

---

# 71. Header generation example

TypedNative:

```tn
@symbol("tn_receive")
extern(C) function receive(
    ptr: Ptr<u8>,
    len: usize
) {
    ...
}
```

Generated C conceptually:

```c
void tn_receive(
    uint8_t* ptr,
    size_t len
);
```

Exact C spelling follows the target model.

---

# 72. Import/export tooling symmetry

```text
C header
   ↓
CImporter
   ↓
ForeignDecl IR
   ↓
TypedNative declarations / GeneratedNamespace
```

and:

```text
TypedNative extern(C) declarations
   ↓
ABI validator
   ↓
CHeader IR
   ↓
C header
```

Both share:

```text
TargetAbi
CReprEligible
CAbiCompatible
symbol naming
calling convention model
```

---

# 73. Phase 07 alignment

Earlier backend call/lowering rules must be interpreted as compiler/internal ABI rules unless explicitly promoted to Native ABI.

Phase 49 formally separates Internal ABI, Native ABI, and C ABI.

---

# 74. Phase 37 alignment

Relocation/drop glue is not implicitly exposed through raw FFI.

Foreign raw records do not automatically invoke TypedNative move/relocate/drop semantics.

---

# 75. Phase 40 alignment

Required alignment:

```text
Ptr<T>
    raw foreign pointer carrier

NonNull<T>
    stronger invariant, not direct C inbound v1

trusted operation
    explicit establishment of unprovable invariants

extern(C)
    foreign boundary, not redundant trusted annotation
```

No `unsafe {}` construct is introduced.

---

# 76. Phase 43 alignment

```text
export
    TypedNative module visibility

@symbol / native linkage
    linker symbol identity
```

Module imports/exports remain separate from foreign symbol resolution.

---

# 77. Phase 44 alignment

`NativeAbiEpoch` participates in `CompilationInstanceId`.

`NativeAbiKey` is the ABI-relevant projection used for native binary compatibility.

49C reuses:

```text
ProductId
NamespaceRootProvider::Generated(ProductId)
```

and does not introduce `CImportId`.

---

# 78. Phase 45 alignment

Foreign globals are external storage.

They receive no TypedNative module initialization/destruction semantics and use `ForeignStorageId` plus `OpaqueGlobal` for conservative analysis.

---

# 79. Phase 54 alignment (fixed arrays / const generics)

Fixed arrays may participate in C-compatible memory representation.

Dynamic arrays and slices do not gain implicit C ABI.

Fixed-array field compatibility does not imply direct by-value call compatibility.

(The historical “Phase 47 const generics” draft is adopted as **Phase 54**; see its Revision 3 ledger. Frozen async Phase 47 is unrelated.)

---

# 80. Phase 48 alignment

Generic methods/extensions do not create linker-level generic symbols.

Only concrete monomorphized functions can participate in native linkage.

---

# 81. Structural Metaprogramming alignment

49C directly consumes Layer C infrastructure:

```text
declared capabilities
ActionKey
observed dependencies
transactional execution
cache invalidation
ProductId
GeneratedNamespace
NamespaceRootProvider::Generated(ProductId)
```

No parallel C-specific build system should exist.

---

# 82. Async/parallel alignment

Foreign calls contribute opaque foreign/IO effects.

Foreign globals contribute `OpaqueGlobal`.

This prevents false race-freedom proofs when external code can mutate state outside TypedNative analysis.

---

# 83. Diagnostics

Aggregate by value:

```text
error: `Vec2C` cannot be passed by value through C ABI in this language version

note: target-specific aggregate call classification is not supported yet
help: pass `Ptr<Vec2C>` instead
```

NeedsDrop:

```text
error: field `resource` makes `ForeignValue` ineligible for `@repr(C)`

note: `ResourceOwner` requires TypedNative destruction semantics
```

Opaque by value:

```text
error: incomplete foreign type `sqlite3` has no known size or alignment

help: use `Ptr<sqlite3>`
```

Invalid inbound:

```text
error: `NonNull<User>` cannot be received directly from C

help: receive `Ptr<User>` and establish non-nullness explicitly
```

Unsupported union:

```text
error: C union `VkClearValue` is not supported by the C importer v1
```

Unsupported bitfield:

```text
error: C bitfield `Flags.visible` is not supported by the C importer v1
```

Native ABI mismatch:

```text
error: incompatible TypedNative Native ABI

consumer epoch: 4
provider epoch: 3
```

---

# 84. Security invariants

1. Foreign code never receives implicit TypedNative ownership semantics.
2. Foreign input never constructs stronger TypedNative invariants without validation/trusted establishment.
3. Foreign calls are opaque to effect analysis by default.
4. Foreign globals are opaque to race analysis.
5. `@repr(C)` does not bypass lifecycle properties.
6. `NeedsDrop` values cannot be embedded in v1 raw C records.
7. `extern(C)` marks a trust boundary without disabling ordinary body type checking.
8. `trusted` remains localized to explicit assumptions/operations.
9. Native ABI mismatch is rejected before execution.
10. Target dependence of ABI compatibility is explicit.

---

# 85. Non-goals

Phase 49 v1 does not include:

```text
C++ ABI
C variadics
C union bindings
C bitfield bindings
aggregate-by-value C parameters
aggregate direct C returns
automatic String ABI
automatic Slice ABI
automatic Array<T> ABI
automatic Optional/Result ABI
closure ABI
generic linker symbols
foreign ownership inference
automatic lifetime inference
exception/unwind interoperability
runtime dynamic-loader API
```

Anonymous structs may also be deferred in the first importer implementation.

---

# 86. Required tests

## 49A

```text
scalar C imports
raw pointer parameters
C callback entry
symbol override
foreign global effects
@repr(C) offsets/alignment
NeedsDrop rejection
fixed-array fields
aggregate-by-value rejection
NativeAbiEpoch match/mismatch
generic extern rejection
no-unwind boundary
```

## 49B

```text
typedef translation
complete struct translation
opaque/incomplete struct translation
enum translation
function pointer translation
constant macro translation
union rejection
bitfield rejection
variadic rejection
target-specific C integer mapping
```

## 49C

```text
import c "header.h" as namespace
GeneratedNamespace identity
Layer C cache hit
header change invalidation
transitive include invalidation
define change invalidation
target change invalidation
toolchain identity invalidation
transactional failure
no ambient authority
```

## 49D

```text
valid extern(C) header generation
symbol override propagation
invalid Slice parameter rejection
invalid NeedsDrop record rejection
target-specific C spelling
opaque pointer forward declaration where valid
```

---

# 87. Decisions to freeze

1. Internal ABI, Native ABI, and C ABI are distinct.
2. C ABI compatibility is parameterized by `TargetAbi` and position.
3. `extern(ABI)` declares a binary ABI boundary.
4. Bodyless `extern(C)` is a foreign symbol import.
5. Bodyful `extern(C)` is a TypedNative definition using C ABI.
6. `extern(C)` is a foreign trust boundary but does not require redundant `trusted` on every declaration.
7. `trusted` remains for explicit TypedNative assumptions/operations.
8. External symbol name defaults to source declaration name.
9. `@symbol("...")` may override linker-visible symbol identity.
10. Module `export` remains separate from native linker visibility.
11. `@repr(C)` controls layout only.
12. `CLayoutEligible`, `CReprEligible`, `CAbiCompatible`, and `CInboundValid` are distinct concepts.
13. `CReprEligible` excludes transitively `NeedsDrop` values.
14. `TriviallyRelocatable` alone is insufficient for raw C eligibility.
15. Aggregate-by-value C parameters are unsupported in v1.
16. Direct aggregate C returns are unsupported in v1.
17. `Ptr<T>` is the primary foreign pointer representation.
18. `NonNull<T>` and other invariant-bearing values are not direct C inbound types in v1.
19. FFI never infers ownership.
20. Calling convention participates in function-pointer type identity.
21. Foreign globals use `ForeignStorageId` and `OpaqueGlobal`.
22. Foreign calls use opaque foreign/IO effects by default.
23. `NativeAbiEpoch` participates in `CompilationInstanceId`.
24. `NativeAbiKey` governs `extern(native)` compatibility.
25. Native ABI mismatch is a hard error.
26. Generic declarations are not direct linker symbols.
27. Overload groups do not exist at linker resolution time.
28. No unwind crosses FFI in v1.
29. 49B uses C frontend/Clang AST → `ForeignDecl IR`.
30. `@opaque` imported types have incomplete layout.
31. Incomplete types are valid only through indirection in v1.
32. C unions are unsupported in importer v1.
33. C bitfields are unsupported in importer v1.
34. `import c "header.h" as name` is the integrated C import syntax.
35. Integrated C import is implemented through Layer C.
36. 49C returns a `GeneratedNamespace` via `NamespaceRootProvider::Generated(ProductId)`.
37. C import reuses `ActionKey` and observed dependencies rather than a separate `CImportId`.
38. CImporter executes under declared Layer C capabilities.
39. C frontend/toolchain identity participates in generator cache identity.
40. 49D validates through the same 49A ABI rules before generating C headers.

---

# 88. Open decisions

```text
exact native linker-export control beyond ABI/body presence
final spelling of @symbol
exact rich-type set for extern(native)
exact NativeAbiKey feature fields
relationship of Copyable to CReprEligible
bool C mapping
char C mapping
anonymous-struct support in importer v1
best-effort translate-c mode
future C union representation
future bitfield representation
future aggregate ABI classifier
foreign ownership annotations
narrow foreign effect contracts
dynamic library loading API
```

> **Resolution (G14, 2026-09-25).** These decisions are resolved or explicitly
> carried in the Phase 49 feature Plan's decision ledger
> (`docs/plans/phase-49-ffi-native-abi-plan.md` §2), which also records the
> 49C dependency on G11 generated roots. The Design text above is retained as
> the Revision-2 provenance; §87 adoption and the §89 cross-phase revisions are
> performed as a separate spec change (P49-14).

---

# 89. Required cross-phase alignment

Before Phase 49 is frozen, synchronize:

```text
Phase 07
    distinguish backend/internal ABI from public Native/C ABI

Phase 37
    ensure relocation/drop glue is not implicitly exported through FFI

Phase 40
    align Ptr/NonNull and trusted operations with foreign boundaries

Phase 43
    keep source visibility separate from native linkage

Phase 44
    add NativeAbiEpoch to CompilationInstanceId
    use NativeAbiKey
    reuse GeneratedNamespace/ProductId for 49C

Phase 45
    foreign globals are external storage with no TypedNative init/drop

Phase 54
    fixed-array C layout eligibility without by-value call support

Phase 48
    generic extensions/methods do not imply generic linker symbols

Structural Metaprogramming
    49C is Layer C

Async/parallel design
    foreign calls/globals use opaque effects
```

---

# 90. Final architecture

```text
                  ┌──────────────────────────┐
                  │         TypedNative       │
                  └──────────────────────────┘
                       ↑              ↓
                 C inbound          C outbound
                       │              │
                       └──── C ABI ───┘

TypedNative ↔ TypedNative:
    Native ABI + NativeAbiKey
```

C tooling:

```text
C headers
   ↓
Clang/C frontend
   ↓
ForeignDecl IR
   ↓
ABI validator
   ├──────────────→ TypedNative source        (49B)
   └──────────────→ GeneratedNamespace       (49C)
```

Integrated import:

```tn
import c "sqlite3.h" as sqlite
```

is semantically:

```text
Layer C generator
    ↓
ProductId / ActionKey
    ↓
GeneratedNamespace
    ↓
NamespaceRootProvider::Generated(ProductId)
```

Reverse direction:

```text
TypedNative extern(C) declarations
    ↓
ABI validator
    ↓
CHeader IR
    ↓
.h
```

is handled by 49D.

The central architectural invariant is:

> No convenience feature — importer, integrated import, generated header, wrapper, or backend — may weaken the ABI, ownership, lifecycle, effect, or trust rules established by 49A.
