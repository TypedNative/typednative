# 08 — Public ABI and dynamic libraries

Use the Public ABI when separately built programs need a versioned, validated library boundary. It supports TypedNative and C hosts. For raw C headers, pointers and the compiler-version-dependent native ABI, use [11 — FFI](11-ffi.md).

Authority: [Phase 53 revision 37](../docs/plans/phase-53-public-abi-dynamic-libraries.md), frozen, implementation Partial. Its current revisions override historical notes that still describe bodyless imports or automatic loading as pending. Design context: [Public ABI design](../docs/design/typednative_phase_53_public_abi_dynamic_libraries_rev1.md). Worked sources: [library](examples/calc_lib.tn), [host](examples/calc_host.tn).

## 8.1 Overview

`extern(public)` is a distinct ABI domain. It exports a boundary thunk under `tn_public.<family>.<major>.<name>`, with a descriptor recording identity, target and canonical signatures. Thunks validate boundary values and convert between wire and internal representations. They do not make arbitrary host pointers or lifetimes safe.

| Capability | Current state |
|---|---|
| Scalar/bool, supported cells, records, enums, scalar slice parameters | Implemented with the positional restrictions below |
| Interfaces | Owned returns, borrowed parameters, host implementations and explicit move transfer in the bounded interface family |
| Public function pointers | Implemented; their signatures have a smaller closed set than direct public declarations |
| Descriptor, `.tnabi`, dump/diff and build baseline checks | Implemented |
| Shared output, typed `bind<F>`, `load<Api>`, bodyless imports | Implemented on LLVM |
| Unload API, hot reload, mutable public globals | Not supported |

The C backend is frozen and does not emit Public ABI thunks. A Partial phase banner is not a claim that loading is only planned. Evidence: [public ABI fixtures](../tests/public_abi/), [loader tests](../crates/driver/tests/public_abi_loader.rs).

## 8.2 Declaring a public function

```tn
@abi("demo.calc", major = 1)
extern(public) function add(read a: i32, read b: i32): i32 {
    return a + b;
}
```

A definition has a body. A declaration ending in `;` is an implemented **import**, described in §8.7; it is not an incomplete definition.

| Rule | Requirement |
|---|---|
| Identity | `@abi("family", major = N)` with a non-negative integer literal |
| Family | Dot-separated segments matching `[a-z][a-z0-9_]*` |
| Package ownership | For definitions in a named package, the first segment is the package name; imports name the provider's family |
| Library identity | One `(family, major)` per library |
| Symbol | Unique `tn_public.<family>.<major>.<name>` |
| Declarations | No generic public functions or mutable public globals |

A file-level identity supplies the default for functions without their own attribute:

```tn
@abi("demo.calc", major = 1);

extern(public) function add(read a: i32, read b: i32): i32 { return a + b; }
extern(public) function twice(read a: i32): i32 { return a * 2; }
```

An explicit function identity overrides the file default, but cannot violate the one-library-identity rule. A second file-level identity is `E5311`. Evidence: [file ABI fixture](../tests/surface/file_abi_attribute.tn), [scalar function](../tests/public_abi/scalar_run.tn).

## 8.3 Boundary types

The set is closed and depends on position. A valid type in one position does not become valid everywhere.

| Type | Wire form / rule |
|---|---|
| `i8`…`i64`, `u8`…`u64`, `f32`, `f64` | Fixed-width value |
| `bool` | One byte; inbound values must be 0 or 1 |
| `unit` / `void` | Result only |
| `read Slice<scalar>` | Pointer plus `u64` length; null with nonzero length is rejected |
| `write Slice<scalar>` | Caller-owned output buffer; `Slice<bool>` remains unsupported in either access mode |
| `T?` | Cell with byte tag: 0 absent, 1 present |
| `Result<T,E>` | Cell with byte tag: **0 ok, 1 error**, sharing a suitably aligned payload area |
| `@repr(public)` record | Naturally aligned C-style record layout |
| `@repr(public, iN/uN)` enum | Integer representation; only declared discriminants accepted |
| Interface | Context/vtable pair; see §8.5 |
| Public function pointer | Never-null code pointer; see §8.7 |

A cell is passed as one pointer for a `read` parameter, or through a leading out-pointer for a result (wire return `void`). A null cell pointer is rejected. `write` cells are `E5308`. Results and records can contain only their specified payload/field families; this table does not authorize arbitrary nesting.

`usize`/`isize`, raw pointers, strings, ordinary structs and ownership-bearing slices are not public boundary types. Returned slices and nested optionals are unsupported. For fixed layouts use `u64`/`i64`, not target-sized integers. Public wire layouts are distinct from internal optional/result layouts: never copy internal tags into a C interface.

Validation failure prints a `typednative: ...` message and aborts. There is no unwinding or guaranteed destructor/release/shutdown execution on that path, and no portable exact exit-status promise. See [Phase 53 §2.9](../docs/plans/phase-53-public-abi-dynamic-libraries.md).

Evidence: [cells](../tests/public_abi/cell_run.tn), [result](../tests/public_abi/result_run.tn), [slice output](../tests/public_abi/slice_write_run.tn), [unsupported returned slice](../tests/public_abi/slice_result_e5307.tn).

## 8.4 Records and enums

```tn
@repr(public)
struct Pair { a: i32, b: i64 }

@repr(public, i32)
enum Mode { Off = 0, On = 5, Auto = 7 }

@abi("demo.logic", major = 1)
extern(public) function pair_sum(read p: Pair): i64 { return p.a + p.b; }
```

Records preserve declaration order with natural alignment. Supported fields are fixed-width scalar values, validated bools and nested public records. A plain struct or generic record is rejected; custom alignment/packing is not part of this boundary. Optionals and slices cannot be record fields. A public record uses cell passing, even when small.

Public enums are fieldless, non-generic and explicitly integer-represented. Unknown inbound discriminants abort. A public record or enum can be a supported optional/result payload; eligibility remains recursive and position-specific.

Evidence: [record](../tests/public_abi/record_run.tn), [nested record](../tests/public_abi/record_nested_run.tn), [enum payloads](../tests/public_abi/enum_wrapped_run.tn). Layout/validation implementation: [public_abi.rs](../crates/ty/src/public_abi.rs).

## 8.5 Interfaces and ownership

An interface crosses as `{context*, vtable*}`. Slot zero is the public drop operation; methods follow declaration order. Method signatures admit the specified scalar/bool/public-enum/cell family. Generic methods, `move self`, write non-receiver arguments, and slice methods are `E5309`.

| Direction | Ownership obligation |
|---|---|
| Library returns an owned interface | Implemented for class-backed values; library pins the object, host calls slot-zero drop exactly once to release that pin |
| Host supplies `read`/`write` interface | Borrow valid only for the call; no ownership transfer |
| Host implements an interface | Host supplies context/vtable; library proxy validates returned values |
| Host supplies `move` interface | Explicit release protocol transfers responsibility to the library |
| Borrowed interface result | Rejected (`E5310`) |

A raw pair is not permission to retain borrowed context after the call. Public function-pointer calls have additional interface restrictions (§8.7).

### Passing an interface by `move`

The interface must declare `release` with a self receiver and no result (`E5312` otherwise). A struct holder can call it from `Drop` for deterministic release:

```tn
import core.ops;

interface Sink { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
    function put(write self, read v: i32): i32; @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
    function release(read self): void;
}

struct SinkBox { s: Sink }
SinkBox implements ops.Drop {
    function drop(read self): void { self.s.release(); }
}

@abi("demo.logic", major = 1)
extern(public) function sink_scope(move s: Sink, read v: i32): i32 {
    let box = SinkBox(s);
    return box.s.put(v);
}
```

Class collection is not a deterministic struct destructor. Use the appropriate holder and settle each transferred object once. Release policies handle objects that remain held; they do not replace correct ordinary cleanup. Evidence: [interface move](../tests/public_abi/interface_move_run.tn), [missing release](../tests/public_abi/interface_move_no_release_e5312.tn), [host interface](../tests/public_abi/host_interface_run.tn).

## 8.6 Building and inspecting

```powershell
tn build --shared calc_lib.tn -o calc_lib.dll
tn check calc_lib.tn --emit-abi
tn abi dump calc_lib.dll
tn abi diff old.tnabi new.tnabi
tn build --shared calc_lib.tn -o calc_lib.dll --abi-baseline old.tnabi
```

A shared library needs no `main`. The build writes a `.tnabi` manifest beside the product; Windows also receives an import `.lib`. The descriptor symbol is `tn_public_descriptor_v1`: version/magic/size, family and major, target/pointer width, canonical signatures and fingerprint. The fingerprint is FNV-1a 64 of the canonical text; it is a compatibility check, not an authenticity mechanism.

`tn abi dump` accepts a library, `.tnabi` or `.tn` input. `diff` exits 0 for `identical` or `major-changed`, 1 for `breaking`, and 2 for incompatible families/targets. At the **same family and major, any canonical difference counts as breaking, including an added member**. A runtime typed host can tolerate unrelated extra members; the release baseline policy is deliberately stricter. Advance the major when changing that contract.

`--abi-baseline` rejects a breaking build with `E5314`, an unusable baseline with `E5315`, and warns `W5314` when overriding a build-script baseline. `tn check` does not enforce it. See [baseline tests](../crates/driver/tests/abi_baseline.rs), [manifest implementation](../crates/ty/src/public_manifest.rs).

## 8.7 Loading from TypedNative

Use typed binding when the host must validate the requested signature against the descriptor:

```tn
import std.dynlib.Library;
import std.dynlib.bind;

trusted function run(): void {
    match (Library.open("calc_lib.dll", "demo.calc", 1)) {
        Ok(lib) => {
            match (bind<extern(public) function(i32, i32) -> i32>(lib, "add")) {
                Ok(add) => { print(add(40, 2)); },
                Err(e) => { print("signature or member mismatch"); },
            }
        },
        Err(e) => { print("open failed"); },
    }
}
```

`Library.open` validates descriptor, family, major and target. `bind<F>` additionally checks the named member's canonical signature and reachable type definitions. A discriminant mismatch therefore fails even when the integer width agrees. The whole-library fingerprint is optional in the lower-level `Library.load` API.

`load<Api>` performs an all-or-error load of a nonempty struct containing only public function-pointer fields, binding each field by its own name:

```tn
import std.dynlib.load;

struct Api {
    add: extern(public) function(i32, i32) -> i32,
}
// In a trusted loader wrapper:
// let result = load<Api>("calc_lib.dll", "demo.calc", 1);
```

An empty API or a field outside that pointer family is `E5313`. `public_required<F>()` exposes the required canonical text; `function_at<F>(addr)` constructs a public pointer at a trusted boundary, requires a nonzero address, and does not perform descriptor validation for an address obtained independently.

A bodyless import instead lets the native linker resolve a known symbol:

```tn
@abi("demo.calc", major = 1)
extern(public) function add(read a: i32, read b: i32): i32;

function main(): void { print(add(40, 2)); }
```

```powershell
tn build host.tn --link calc_lib.lib -o host.exe
```

Use the provider's appropriate import library/shared object for the target and arrange its runtime loader path. Family, major and member name are in the symbol; the signature is **not** verified by the linker. Use typed `bind`/`load` for that check. Imports are not members of the importing program's public manifest, and their family need not match its package name.

Public pointers are Copyable, distinct from internal/C/native function values and never null. Their signatures support scalars, bool, public enums, read cells/cell results, scalar slice parameters and borrowed interfaces. They exclude returned interfaces, nested function pointers, write cells, returned slices and nested optionals. A borrowed interface argument is pinned for the call and unpinned after it; current projection constructs class-backed program values, not arbitrary forwarding of host proxies through another pointer.

Evidence: [bodyless import](../tests/public_abi/bodyless_import_check.tn), [cell pointers](../tests/public_abi/fnptr_cells_run.tn), [interface pointer parameter](../tests/public_abi/fnptr_interface_param_ok.tn), [loader integration](../crates/driver/tests/public_abi_loader.rs).

## 8.8 Loading from C

Public scalar layouts are little-endian on the supported boundary targets. A C host can use the platform loader directly; it need not link a separate TypedNative runtime. The library carries its runtime. Resolve descriptor/member names and use the exact wire signature; a platform symbol lookup alone does not validate it.

```c
/* Windows fragment; include <windows.h> and check both lookups. */
HMODULE lib = LoadLibraryA("calc_lib.dll");
typedef int32_t (*Add)(int32_t, int32_t); /* also include <stdint.h> */
Add add = lib ? (Add)GetProcAddress(lib, "tn_public.demo.calc.1.add") : NULL;
if (add) { int32_t answer = add(40, 2); /* 42 */ }
```

For records, optional and result values, implement the specified cell layouts with natural alignment and out-parameters; do not cast them as scalar returns. Interfaces require the complete context/vtable ownership protocol.

Thunks bracket entry/exit with runtime hooks. The first entry initializes the library's runtime; an unknown host thread is registered for the duration of its call and removed afterwards. No explicit host initialization call is needed. See [C loader](../crates/driver/tests/public_abi_host/loader.c), [C caller](../crates/driver/tests/public_abi_host/caller.c) and [runtime source](../crates/runtime-c/src/lib.rs).

## 8.9 Lifetime, policies and unloading

Libraries loaded through `std.dynlib` stay resident for the process. There is no `unload()` or hot reload API. The policy below concerns host objects transferred into a library, not module residency.

| Export | Behavior |
|---|---|
| `tn_public_set_policy_v1(int) -> int` | 0 deferred (default), 1 owned registry; returns previous policy, -1 for invalid input; applies to later transfers |
| `tn_public_shutdown_v1()` | Releases held objects, owned newest-first then queued leaks; idempotent and reentrant-release safe |
| `tn_public_drain_leaks_v1()` | Releases queued deferred objects; next entry also drains |
| `tn_public_pending_v1() -> i64` | Count of registry-held objects plus queued leaks |

Host release callbacks never execute inside collection. They run on a later entering thread or the caller of drain/shutdown. Deferred collection timing is not deterministic; owned policy pins objects until explicit release/shutdown.

If an external host actually unloads the module, it must arrange shutdown first and ensure no calls or references remain. Shutdown is not itself an unload operation. There is no automatic Windows detach hook invoking host code under the loader lock, nor a process-exit cleanup guarantee. Abort performs no cleanup. See [Phase 53 lifetime rules](../docs/plans/phase-53-public-abi-dynamic-libraries.md) and [detach host fixture](../crates/driver/tests/public_abi_host/detach.c).

## 8.10 Diagnostics

| Code | Condition |
|---|---|
| `E5301` | Mutable public global |
| `E5302` / `E5303` | Missing / malformed or repeated ABI identity |
| `E5304` | Definition family does not belong to its declaring package |
| `E5305` / `E5306` | Symbol collision / `@abi` on an ineligible declaration |
| `E5307` | Unsupported boundary position/shape within the specified family |
| `E5308` | Type outside the closed set, including write cells and target-sized integers |
| `E5309` / `E5310` | Invalid interface method / borrowed interface result |
| `E5311` | Conflicting library/file identities |
| `E5312` / `E5313` | Move interface missing release / invalid API pointer struct |
| `E5314` / `E5315`, `W5314` | Breaking baseline / unusable baseline / CLI override |
| `E4001`, `E4004`, `E0302` | Invalid `function_at` trust context, zero address or non-public type |

Loading failures are `LoadError` values; invalid inbound wire values abort. These are different failure stages.

## 8.11 Not implemented

| Area | Current limit |
|---|---|
| Pointer signatures | No returned interface or nested function pointer; no arbitrary proxy forwarding |
| Composite shapes | No nested optional, returned slice, write cell or function-pointer record field |
| Interface moves | No move interface inside cells or method signatures |
| Strings | No public string representation |
| Lifecycle | No unload API/hot reload or guaranteed exit cleanup |
| Platforms | POSIX loader code exists; the recorded Public ABI host execution evidence is Windows-only |

These limits do not include bodyless imports, `load<Api>` or ABI baseline checks: those are implemented. For remaining work use [Phase 53 status](../docs/status/phase-53.md), with current normative revisions taking precedence over historical audit rows.
