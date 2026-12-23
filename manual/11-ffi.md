# 11 — C, native FFI and trusted boundaries

Use FFI to call a C library, expose a concrete C-callable function, work with opaque handles, or connect compatible TypedNative artifacts. A raw declaration establishes a binary signature; a wrapper establishes the pointer, ownership and error contract your application needs.

Authority: [Phase 49 revision 21](../docs/plans/phase-49-ffi-native-abi.md), frozen, implementation Partial; [Phase 40](../docs/plans/phase-40-trusted-low-level-pinning.md) owns trust/raw operations; [Phase 44](../docs/plans/phase-44-build-packages.md) owns library discovery and link inputs. Design context: [FFI design](../docs/design/typednative_phase_49_ffi_native_abi_linkage_rev2.md), [trusted alignment](../docs/design/trusted-design-alignment.md). The versioned, validated **Public ABI is Phase 53**, documented separately in [08](08-public-abi.md).

## 11.1 Choose the boundary

| Form | Use it for | Compatibility basis |
|---|---|---|
| Ordinary function | Code compiled as one TypedNative program | Internal compiler ABI; no foreign contract |
| `extern(C)` | C functions, raw records through pointers, callbacks | Target C ABI plus the narrow supported type/position set |
| `extern(native)` | Compatible separately compiled TypedNative components | Native ABI epoch/key and compatible artifacts; not a stable public API |
| `extern(public)` | Versioned libraries for independently built hosts | Family/major, descriptor, validated wire types; Phase 53 |

The supported Phase 49 FFI profiles are `x86_64-pc-windows-msvc`, `x86_64-w64-windows-gnu`, `x86_64-unknown-linux-gnu` and `x86_64-unknown-linux-musl`. An unsupported profile at a boundary is `E4909`; generic LLVM target support does not imply that its foreign ABI is implemented. LLVM is the development backend; the frozen C backend is not the authority for new features.

## 11.2 Declarations, symbols and visibility

A bodyless declaration imports a symbol supplied by the native link:

```tn
@symbol("abs")
extern(C) function c_abs(read x: i32): i32;

function main(): void { print(c_abs(-5)); }
```

This is the [C import fixture](../tests/ffi/extern_c_import.tn). The source name `c_abs` remains a TypedNative declaration name; `@symbol` chooses the linker name. Without it, the linker name is the declaration name.

A bodyful declaration defines a linker-visible function using the declared ABI:

```tn
extern(C) function add_one(read x: i32): i32 { return x + 1; }
```

The body remains normally checked. Current Phase 49 revisions emit the declaration's symbol, including a `@symbol` override, rather than an internal compiler name. Source `export` affects imports between modules only; it neither grants nor removes this linkage. No extra export-control spelling is promised. Bodyful definitions cannot use `main` or the reserved `tn_` prefix (`E4925`). Duplicate linker symbols are `E4903`; missing imports are `E4904`. Generic external functions require concrete monomorphic wrappers.

Foreign globals are read-only bindings to external storage:

```tn
@symbol("global_counter")
extern(C) let counter: i32;
```

They need a linked provider; no initializer, automatic destructor or ownership transfer is inferred. Moving their value through an ownership-consuming form is rejected (`E4915`). Access contributes opaque global effects. See [global fixture](../tests/ffi/foreign_global.tn), [definition fixture](../tests/ffi/extern_c_definition.tn), [collision fixture](../tests/ffi/bodyful_definition_collision_e4903.tn).

## 11.3 C types, records and opaque handles

Development builds support Windows GNU x86-64 with
[`--toolchain zig` or `--toolchain llvm-mingw`](12-optimizations.md).
Both Windows ABIs use 32-bit C long and 64-bit pointers. Their native keys
remain distinct. Compile each foreign object for the selected ABI. Catch
C++ exceptions inside the foreign library and return a status through C.
See the [record and callback example](../scripts/phase67/abi.tn) and
[foreign wrapper](../scripts/phase67/abi.cpp).

Layout, direct calling compatibility, valid inbound values and ownership are separate questions. `@repr(C)` answers the layout question only.

| Type | Phase 49 v1 boundary |
|---|---|
| Fixed-width integers, `usize`/`isize`, `f32`/`f64` | Direct values on supported profiles |
| `Ptr<T>` | Raw possibly-null pointer; no pointee validity or lifetime guarantee |
| ABI-compatible function pointer | Direct code pointer with matching calling convention/signature |
| Explicit integer-representation fieldless enum | Outbound by integer representation; inbound only if total over all representable values |
| Complete `@repr(C)` record | Layout available; use through a pointer, not a direct by-value call/global |
| Fixed array | May be an eligible record field; not a direct call value |
| `@opaque @repr(C)` record | Indirect-only; no size, fields, local by-value storage or array elements |
| `bool`, `char`, `NonNull<T>`, safe views and owned/library values | Not direct C boundary types; translate/check in a wrapper |

A C integer such as `long` is target-dependent: `c_long` is 32-bit on the Windows profile and 64-bit on Linux. Use the specified `c_*` aliases or the target-aware translator, not a guessed fixed width. See [C alias fixture](../tests/ffi/c_int_aliases.tn).

```tn
@repr(C)
struct Point { x: f32, y: f32 }

@opaque
@repr(C)
struct ForeignHandle { }

extern(C) function open_handle(read name: Ptr<u8>): Ptr<ForeignHandle>;
```

A record with `NeedsDrop`, fixed-address or non-relocatable inline state is not eligible raw C data. `@repr(C)` cannot waive cleanup or relocation requirements. Use `Ptr<Point>` for record parameters; passing `Point` by value gives `E4906`. A non-total incoming enum gives `E4911`; receive an integer and validate before constructing a language enum. A raw `Ptr<T>` may represent null and does not establish `NonNull<T>`.

Evidence: [aggregate rejection](../tests/ffi/aggregate_by_value.tn), [fixed-array field](../tests/ffi/repr_c_fixed_array.tn), [opaque indirection](../tests/ffi/opaque_indirect.tn), [inbound enum rejection](../tests/ffi/enum_repr_inbound.tn). Exact positional table: [Phase 49 §3.4](../docs/plans/phase-49-ffi-native-abi.md).

## 11.4 Callbacks and ownership

Calling convention is part of function type identity:

```tn
extern(C) function register_cb(read cb: extern(C) function(i32) -> void): void;
extern(C) function report(read value: i32): void { print(value); }
```

An ordinary TypedNative function or captured closure is not implicitly a C callback. A C callback normally needs an explicit compatible function pointer and a separate context pointer; the external API determines when either can be retained and when registration ends. A received C pointer can be null: check it and satisfy the API contract before invoking it. Public function pointers have a different never-null contract ([8.7](08-public-abi.md#87-loading-from-typednative)).

An API resembling `create_thing` / `destroy_thing` does not teach the compiler ownership from names. Wrap the raw handle in an owning struct, define its cleanup once, and prevent borrowed storage/callback contexts from outliving their owners. Document whether the provider can mutate, retain or reenter. `read ptr` constrains the **pointer binding**, not C pointee access or retention.

Foreign calls are conservatively opaque to effect/concurrency analysis. No C purity, non-retention or thread-safety contract is inferred from a header. Translate foreign errors inside the wrapper; foreign exceptions must not unwind through TypedNative. Evidence: [callback parameter](../tests/ffi/extern_c_fnptr_param.tn), [callback value execution](../tests/ffi/bodyful_fnptr_run.tn), [closure rejection](../tests/ffi/closure_not_c_callback.tn).

## 11.5 C headers and link inputs

There are standalone and integrated translation paths:

```powershell
tn translate-c api.h -I include -D FEATURE=1 -o api.tn
tn gen-c-header api.tn -o api.h
```

`translate-c` also accepts its own `--target`, `-U`, `--sysroot`, `--std`, `--lang`, `--clang` and `--json` options. `gen-c-header` selects top-level `extern(C)` declarations and reports the selection; it is not a Public ABI header generator. Both reuse Phase 49's compatibility validation.

```tn
import c "api.h" as api;
```

```powershell
tn check main.tn --c-include include --c-define FEATURE=1
tn build main.tn --c-include include --link api.lib -o app.exe
```

Integrated imports translate a restricted header surface into a generated namespace before module discovery. They do not compile a C library or automatically resolve all symbols. `--link PATH` is repeatable and supplies an object/archive/shared object/import library; use the platform-appropriate input. `--c-include` and `--c-define` configure translation, not native link discovery.

Packages can declare C artifacts with `b.c` and attach them through `link_c_*` in `build.tn` ([7.6](07-modules-packages.md#76-buildtn)). Header discovery from linked libraries is implemented: their declared include directories/export headers participate before explicit include/package roots. An unlinked library does not offer headers to that target. The [current Phase 49 status](../docs/status/phase-49.md) records this 2026-11-21 delivery; the older revision-21 “specified, not implemented” note in the specification is historical status prose. See [linked-header acceptance and rejection tests](../crates/driver/tests/c_import.rs). Importing the header still does not compile or link an otherwise undeclared provider.

Translation is strict, not a general C compiler front end for arbitrary declarations: unsupported required constructs fail instead of silently producing incomplete bindings. C++ ABI, C variadics, unions/bitfields, anonymous records, aggregate-by-value calls and automatic owning-language-value conversion are outside v1. Function-pointer typedef and other importer-specific gaps remain even where a handwritten ABI declaration works.

Evidence: [translation/header tests](../crates/driver/tests/translate_c.rs), [CLI grammar](../crates/driver/src/cli.rs), [C translator](../crates/ffi-c/), [header generator](../crates/ffi-gen/). `tn check` can write restricted `.tn-generated/` translation outputs but executes no declared build action.

## 11.6 What `extern(native)` guarantees

`extern(native)` uses an explicit TypedNative binary ABI with an epoch/key covering compiler and target compatibility. Missing metadata is `E4913`; a mismatch is `E4914`, rejected before execution. Current compatibility can be conservative enough to reject some otherwise compatible artifact pairs; do not treat the key as a promise of cross-version portability.

Current delivery is narrower than a complete separate-compilation workflow: the compiler produces one artifact per build, absent/mismatch checks are exercised through artifact-metadata APIs, and the emitted native calling convention currently uses the C convention. These are recorded implementation gaps in Phase 49 §5.4, not a stable C/native equivalence guarantee.

The implemented direct type set remains narrow: `native` does not authorize arbitrary strings, class/interface values, aggregates or closures just because both sides use TypedNative. Unsupported native types give `E4912`. For a long-lived external contract use the [Public ABI](08-public-abi.md), not a manually forced native-key match.

Authority and evidence: [Phase 49 §5](../docs/plans/phase-49-ffi-native-abi.md), [native import](../tests/ffi/extern_native_import.tn), [native rich-type rejection](../tests/ffi/native_rich_type.tn).

## 11.7 Localize trust in a wrapper

`extern` chooses an ABI; it is not an alias for `trusted`. A `trusted function` is an implementation boundary for explicit assumptions the compiler cannot prove. It remains callable from ordinary code unless it also carries `@trusted_access`; that attribute restricts callers to trusted boundaries. There is no general lexical `unsafe { ... }` mode.

Raw operations include `ptr.raw_read()`, `ptr.raw_write(value)`, `ptr.raw_offset(elements)` and `raw_slice_from_parts(ptr, elements)`. `T.raw_copy(dst, src, bytes)` / `T.raw_move(dst, src, bytes)` take addresses as `usize` and count **bytes**; offsets and slice lengths count **elements**. Their initialization, overlap, lifetime and move obligations still apply. Use the exact [Phase 40 contracts](../docs/plans/phase-40-trusted-low-level-pinning.md); a raw pointer alone proves none of them.

A wrapper must establish null handling, alignment, initialized extent, address stability, alias/access permissions, retention lifetime and cleanup as needed by its actual API. Check lengths/error codes before exposing safe views. Ordinary move/access checking remains active inside trusted declarations; trust does not legalize typed use-after-move or double destruction.

```powershell
tn check wrapper.tn --trusted-report
tn lint trusted wrapper.tn
tn check app.tn --deny-trusted
tn check wrapper.tn --trusted-budget 2
```

These commands audit trust usage; they cannot prove an external library meets its contract.

## 11.8 Failure stages and limits

| Failure | Where to investigate |
|---|---|
| `E4901`, `E4902`, `E4925` | ABI spelling/generics, attribute placement, reserved definition symbol |
| `E4905`–`E4912` | Type position, layout/lifecycle, target profile or inbound validity |
| `E4903`, `E4904` | Duplicate/missing link symbols and actual linked providers |
| `E4913`, `E4914` | Native artifact metadata/compatibility |
| `E4915` | Illegal foreign-global initialization/drop/move |
| `E4001`/`E4002`, `E4009` | Raw operation or trusted-access boundary |
| Raw invalid address, retained expired context | Wrapper/API obligation, not a guaranteed static diagnostic |

The [Phase 49 status](../docs/status/phase-49.md) retains historical audit findings; use current revision decisions and fixtures when an old row describes a feature subsequently delivered. No syntax here promises C++ interop, automatic foreign ownership, exceptions, universal target support or a runtime unload API.
