# Phase 53 — Public ABI and Dynamic Libraries

> **Revision:** 37 · **Spec:** frozen
> **Implementation status:** Partial — detalhes e histórico: [`docs/status/phase-53.md`](../status/phase-53.md)

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 37 (frozen) - rev 37 (2026-11-19, spec change; **implemented**): §2.13's rule is enforceable by the build. A library may be compared with a **baseline** manifest (a checked-in `.tnabi`) and `tn build` fails with **E5314** when the comparison is `breaking` (§2.17 item 3: same family and major, any difference, an added member included), with **E5315** when the baseline cannot be used, and warns **W5314** when the command-line baseline overrides one declared in `build.tn`. Two spellings select the baseline: `--abi-baseline PATH` (§2.29) and the `abi_baseline` method of a TypedNative target (Phase 44 §23). `tn check` is never affected. No other rule changes. Closes the PARTIAL of P53.2.13. Implemented 2026-11-19: `--abi-baseline` (`crates/driver/src/cli.rs`, `pipeline.rs::check_abi_baseline`), `target.abi_baseline` (`crates/build/src/buildtn.rs`, `BuildTarget::abi_baseline`, printed as `abi-baseline=` by `--emit-build-graph`), tests `crates/driver/tests/abi_baseline.rs` (six cases).
>
> **Revision:** 36 (frozen) - rev 36 (2026-11-19, spec change; implemented as documentation and tests, no code change): §2.9 now carries the **per-target panic policy** that Plan P53-14 required: one mechanism on every target (a `typednative: ...` line on stderr, then the C library's `abort()`), the list of termination sites, the statement that no destructor, `release`, pin or `shutdown` hook runs, and a table of the observable status per target. The status is **implementation-defined and not promised**. It was measured on `x86_64-pc-windows-msvc` only; the Linux row is documented from the runtime source and is not run in this repository. L2 (stale) and §4 row 2 are corrected. Closes the PARTIAL of P53.2.9.
>
> **Revision:** 35 (frozen) — rev 35 (owner request 2026-11-10, surface review item A7: a file-level `@abi("family", major = N);` (an attribute followed by `;`) gives every `extern(public)` function of that file that has no `@abi` of its own the identity; a function's own `@abi` wins, and a second file-level `@abi` is **E5311** (one library identity per file). The rule is a parser desugaring, so every later check (E5302-E5306, the descriptor) sees the per-function attribute). Earlier: rev 34 (I4b-2d, the declaration-only import; owner request "siga com o import sem corpo" with the link-time model chosen 2026-11-10): §2.28. A bodyless `extern(public)` function is an **import**: it needs no body and its family is the library's (no E5304 against the importing package), and a call to it is a call through the address of its linker symbol `tn_public.<family>.<major>.<name>` with the wire projection of a public function pointer (§2.19), so every position a pointer accepts works. The native linker resolves the symbol: the new `--link <PATH>` option (repeatable) hands an import library, shared object, archive or object to `clang`, and `tn build --shared` on Windows now leaves `<name>.lib` beside the library. The symbol name carries family and major, so a missing member or another major is a link error; the signature is **not** verified at link time (`bind<F>`/`load<Api>` verify it against the descriptor). Earlier: rev 33 (I4b-2c, the automatic typed load; owner request "siga com o load<Api> automático", 2026-11-10): §2.27. `std.dynlib.load<Api>(path, family, major): Result<Api, LoadError>` opens the library, validates family and major and binds **every field** of `Api`, a struct whose fields are all `extern(public)` function pointers, by the field's own name against the signature its type spells; one failing field fails the whole load (`NotFound` for an undeclared name, `SignatureMismatch`, `MissingDescriptor`). `public_required<Api>()` accepts such a struct and yields its member table (`<name_len>:<name><text_len>:<text>` per field, declaration order); the runtime `tn_dl_load_api` checks each member as `tn_dl_member` does and answers a fresh buffer with the addresses, which is the layout of a struct of bare pointers. New diagnostic **E5313**: a struct that is empty or has a field that is not a public function type. The bodyless import stays E5307. Earlier: rev 32 (I2 interface in pointers; owner decision "siga com o D6", scope chosen 2026-11-10): §2.19 item 10. A **borrowed interface parameter** (`read` or `write`) is accepted in the signature of an `extern(public) function(...)` pointer. The caller builds the wire pair `{ context*, vtable* }` of §2.18 in a stack slot (producing it pins `context`), passes one `ptr`, and gives the pin back after the call returns, because the borrow ends with the call. A returned interface, an interface inside a cell and a `Slice` of interfaces stay **E5307**; an interface that is not public (§2.18) is **E5309**. The public vtables are emitted for every interface that appears in a pointer type of the program, even one with no public function. Only an interface value implemented by a class of this program can be built into a pair at a call site; passing on a host-implemented interface through a second pointer is not projected. The returned `Slice` and the nested optional of rev 31 stay rejected on purpose: a public function rejects them too, so they are not pointer-specific gaps. Earlier: rev 31 (I2 composite pointers; owner request "siga com os tipos compostos em ponteiros públicos", 2026-11-09): §2.19 item 9. The signature of an `extern(public) function(...)` pointer may use a cell (`T?`, `Result`, a `@repr(public)` record) and a `Slice<scalar>` at the positions where a public function accepts it: a `read` cell is passed as a pointer to its wire layout, a cell result comes back through a leading out-pointer and is validated like any inbound value, a slice is a pointer and a length, a `write Slice<scalar>` is an output buffer. An interface, a function pointer, a `write` cell, a returned `Slice` and a nested optional inside a pointer signature stay E5307/E5308. `std.dynlib.bind<F>` therefore reaches every member whose signature is in that set. Earlier: rev 30 (I4b-2b, the typed member lookup and the public function value from an address; owner request "siga com o load tipado e a função a partir do endereço", 2026-11-09): §2.26. `function_at<F>(addr)` (trusted) builds a public function value from an address; `public_required<F>()` yields the canonical text a host requires of a member of type `F`; `std.dynlib.Library.open(path, family, major)` and `std.dynlib.bind<F>(lib, name)` validate that text against the descriptor of the library before the address becomes callable (`NotFound`, `SignatureMismatch`). Public function pointer types written inside a body are now validated after the `@repr(public)` records are known. The automatic `load<Api>` over a struct of pointers and the declaration-only import stay open. Earlier: rev 29 (I3f, release policies and library shutdown; owner request "teste mais casos assim como o windows dll-detach e talvez uma forma de ter deterministico e não deterministico", 2026-11-09): §2.25. The library exports `tn_public_set_policy_v1`, `tn_public_shutdown_v1` and `tn_public_pending_v1`. Policy 0 (deferred, the default) is the collector-driven leak net of §2.24; policy 1 (owned) pins every `move`d host object in a registry so the collector never reclaims it and its host `release` runs only from the library or from `shutdown`, newest first. `shutdown` gives back everything still held (registry, then queued leaks) and is the only supported way to release before an unload: the runtime installs no `DllMain` detach hook, because the loader lock forbids running host code there. Unloading without it, or ending the process, releases nothing and is clean (tested on Windows). Earlier: rev 28 (I3e, owned interfaces by explicit release with a leak net; owner decision "siga com a opção A, com a fila de vazamentos", 2026-11-09): §2.24. An interface passed by `move` to a public function is accepted when it declares `release` (E5312 otherwise); the library hands the object back by calling `release` exactly once, normally from the `Drop` of a library struct. The host's own object is held by a managed proxy that outlives the call; a proxy that dies unreleased is queued by the collector (no host code inside a collection) and its `release` runs at the next boundary entry or at an explicit `tn_public_drain_leaks_v1` call. A pair that this library returned earlier gives its pin back. The language is unchanged (the report `reports/Interface com dono na fronteira.md` records the options). Earlier: rev 27 (I4b-2a, runtime initialization of a library; owner request "continue com inicialização do runtime da biblioteca", 2026-11-09): §2.23. Every boundary thunk (public functions and public-interface vtable methods) brackets its call with `tn_public_enter` / `tn_public_leave`: the first entry initializes the library's own runtime instance (`tn_gc_init` with a stack base in the thunk frame, then the registration of the program's global roots by the generated `tn_public_roots`), and an entry from a thread the runtime does not know registers that thread for the duration of the call, so the collector scans its stack and never waits for a host thread that is outside the library. A thread that is already a registered mutator (the library's own `main`, a nested call) is left alone. This removes the limit recorded in rev 26: a library function that allocates managed memory can be called from any host thread with no host-side initialization. Earlier: rev 26 (I4b-1, the dynamic-library provider; owner request "siga com o provedor de biblioteca dinâmica", 2026-11-09): §2.22 implements the low-level provider. `tn build --shared` links a shared library (no `main`; the public thunks and the descriptor are exported, `dllexport` on Windows). The runtime gains `tn_dl_open`, `tn_dl_symbol` and `tn_dl_check` (platform loader plus the validation of the descriptor image of §2.21), and the new standard module `std.dynlib` exposes `LoadError` (the eight categories of §2.16), `Library.load` and `Library.symbol`. Phase 51 has no such provider (it covers the filesystem, process and I/O library), so this phase owns it; the references to "Phase 51's loader" in §1 and §6 mean this provider. The typed `DynamicLibrary.load<Api>`, the import of a declaration-only public function and the initialization of the library's own runtime instance stay open (I4b-2). Earlier: rev 25 (I4a, descriptor and tooling; owner request "siga com o I4", 2026-11-09): the producer half of I4 is implemented. §2.21 fixes what §2.16 left to I4: the **canonical signature text** grammar, the **fingerprint** (FNV-1a 64 over that text, descriptor version 1), the binary descriptor layout and the `.tnabi` manifest. A library with a public function exports `tn_public_descriptor_v1`; `tn check|build --emit-abi` prints the manifest (and `build` writes `<product>.tnabi` beside the product); `tn abi dump` and `tn abi diff` read a `.tnabi`, a `.tn` source or the descriptor image of a built library. New diagnostic **E5311**: one library has one (family, major). The **consumer half** (the typed `load`, the validation order at run time, `LoadError`, the import of a declaration-only public function) is **not** implemented: it needs the operating-system dynamic-library provider of Phase 51, which does not exist yet, and stays I4b. Earlier: rev 24 (I2, public function pointers; owner request "siga com I2", 2026-11-09): `extern(public) function(params) -> R` is implemented as a type (§2.19 items 1-4) for signatures of scalars, `bool` and public enums (`unit` as a result). It is a distinct function ABI (`FunctionAbi::Public`), a bare code pointer, never null (a null pointer received by a public function terminates). The value of an `extern(public)` function is the address of its boundary thunk (`tn_public.<family>.<major>.<name>`); a call through a pointer projects a `bool` to one byte and validates the result (a `bool` byte other than 0/1, an enum value that is not a declared discriminant, terminates). Positions: a parameter or result of a public function. A cell (`T?`, `Result`, record) in the pointer's signature is E5307 (no call-site projection yet), `usize`/`isize` and other types E5308; a function pointer as a record field and an ordinary (non-`extern(public)`) function as the pointed-to function stay unimplemented.
>
> **Revision:** 23 (frozen) — rev 23 (I3d; owner request, 2026-11-08): a **host-implemented interface** is accepted as a borrowed `read`/`write` parameter. A `vtable` that this library did not produce is the host's own: the thunk builds a stack proxy `{ context*, vtable* }` and passes the body `{ proxy*, foreign itable }`; slot `j` of the foreign itable projects the arguments to the wire form, calls slot `j + 1` of the host's vtable (a cell result through a leading out-pointer before the receiver) and validates the result like any inbound value (a bad `bool` byte, `Result`/optional tag or enum value terminates). This relaxes rev 21's check: only a null pointer, null `context` or null `vtable` is rejected; a vtable of the host is trusted as a native function pointer is (§2.18 item 7). The callee neither pins nor drops a borrowed host object. An interface passed by **`move`** stays **E5307**: the callee would have to destroy the host's object exactly once, and an interface value has no deterministic drop in the language today (no finalizer), so the guarantee of §2.19 item 5 cannot be kept; it needs a language decision (owned interface values with drop).
>
> **Revision:** 22 (frozen) — rev 22 (I3c; owner request, 2026-11-08): a public interface method may take and return **cells** (`T?`, `Result`, public records; `read` arguments only) in addition to scalars, `bool` and public enums, and an interface may be the **payload of `T?` and of a `Result`**, as a result (each present interface is pinned; an absent one pins nothing) or as a borrowed parameter. The vtable thunk of a method whose result is a cell takes a **leading out-pointer, before the receiver**: `fn(out, context, args…)`; a cell argument is a pointer like a public function's. A slice or an interface in a method signature, a `write` method argument, and `Slice<interface>` stay E5309/E5307.
>
> **Revision:** 21 (frozen) — rev 21 (I3b; owner request, 2026-11-08): an interface is a `read` or `write` **parameter** (§2.18 item 12). The wire value is one pointer to the pair `{ context*, vtable* }`; the thunk neither pins nor unpins, maps the public vtable back to the internal itable of this library, and terminates on a null pointer, a null `context` or a `vtable` this library did not produce (stricter than item 14, which a library-only mapping needs; a vtable the host built itself is I3d). A `write` interface is passed to the body by address. An interface inside `T?`/`Result`/`Slice` stays E5307.
>
> **Revision:** 20 (frozen) — rev 20 (I3a; owner request, 2026-11-08): a **returned class-backed interface** is implemented as specified in rev 19 for methods whose parameters and results are scalar, `bool` or public-enum (a method has a `read self` or `write self` receiver; no generics; no `extends`; non-empty). The runtime has the counted pin table (`tn_gc_pin`/`tn_gc_unpin`, roots of the collector); producing the pair pins `context`; the public vtable of each class itable is `[drop thunk, method thunks…]`, selected from the internal itable pointer; slot 0 unpins. E5309 is emitted for a method outside that set; an interface as a parameter, inside `T?`/`Result`/`Slice`, stays E5307 until I3b. Verified by a C host that holds a pair across 300 collections and drives its methods.
>
> **Revision:** 19 (frozen) — rev 19 (I3 opened; owner decision (a) on owned interfaces, 2026-11-08): **the language needs no new feature for an owned interface.** A value of interface type whose implementer is a `class` is already a heap-stable, collector-managed handle that a function may return (verified: `function make(read n: i32): Shape { return Sq(n); }` runs), and a struct-backed value is already rejected on return (E2511, Phase 27 §5.6). What §2.18 lacked was how a *foreign* holder keeps such an object alive and releases it; rev 19 specifies it in §2.18 items 8-14: the pair `{ context*, vtable* }` pins `context` in a runtime **pin table** (`tn_gc_pin` / `tn_gc_unpin`, counted, thread-safe, a root of the collector), slot 0 of the public vtable unpins, and each method slot is a boundary thunk of §2.15. New codes E5309 and E5310 (§2.20); the implementation is sliced I3a-I3d (§6). No behaviour changes in this revision (spec only).
>
> **Revision:** 18 (frozen) — rev 18 (I2, eleventh slice; owner decision B1, 2026-11-08): a `write Slice<scalar>` **parameter** is the output buffer of a public function. It is a buffer the caller owns and the function fills: `(ptr, len: u64)` on the wire exactly like the read form (null with a non-zero length terminates), passed to the body by address; no ownership crosses the boundary and nothing is released by the library. This lifts the "mutable `Slice`" exclusion of §2.15 item 4 for scalar elements only. A returned `Slice` (owner with an explicit release, B3) stays E5307 until the lifecycle rules of I3; `Slice<bool>` and non-scalar elements stay E5307.
>
> **Revision:** 17 (frozen) — rev 17 (I2, tenth slice; owner decision A1 on the cell form, 2026-11-08): `T?`, `Result<T, E>` and records are always one **cell passed by pointer**: a `read` parameter is one `ptr` (null is an invalid inbound value) and a result is written through the leading out-pointer. The cell is `{ tag: u8, payload }` with the payload at the alignment of its widest member (the C layout), the payload of a `Result` arm being a scalar, `bool`, `unit`, a public enum or a public record. This **replaces the two-argument `(tag, value)` parameter form of rev 11**. It makes a record the payload of `T?` and of `Result`, and a `Result` a `read` parameter, implemented; a present optional payload and the active `Result` arm are validated (tag, `bool`, enum, record leaves), the inactive arm and an absent payload are never read. A nested optional, an optional or `Result` in a slice, and a `write` `T?`/`Result` stay E5307/E5308.
>
> **Revision:** 16 (frozen) — rev 16 (I2, ninth slice; owner request, 2026-11-08): a `@repr(public, iN)` enum may be the payload of `T?` (parameter and result) and of a `Result` result. A present optional payload must be a declared discriminant (the thunk terminates otherwise); a result payload is the stored integer. A record inside `T?`/`Result` and an enum in a `Slice` stay E5307.
>
> **Revision:** 15 (frozen) — rev 15 (I2, eighth slice; owner request, 2026-11-08): a `@repr(public, iN|uN)` **enum** is implemented. It must be fieldless and non-generic with an explicit integer representation (otherwise E5308); the wire value is that integer and the only valid inbound values are the declared discriminants (the thunk terminates on any other, also for an enum field of a public record). It is a `read` parameter, a result, or a record field; inside `T?`, `Slice` or `Result` it stays E5307.
>
> **Revision:** 14 (frozen) — rev 14 (I2, seventh slice; owner request, 2026-11-08): a `@repr(public)` struct may hold **`bool` fields** (one byte on the wire; a byte other than 0/1 at any depth terminates, checked before the typed load) and **nested `@repr(public)` structs** inline (C layout). A nested struct without `@repr(public)` is E5308; optional and slice fields stay E5307.
>
> **Revision:** 13 (frozen) — rev 13 (I2, sixth slice; owner request, 2026-11-08): a `@repr(public)` **struct** is implemented. Its fields are integers or floats of fixed width (`bool`, nested records, optionals, slices, `usize`/`isize` fields stay E5307/E5308); the wire layout is the C layout of the fields in declaration order with natural alignment, which is the internal layout of the struct, and the record is passed by pointer: a `read` parameter is one `ptr` (null is an invalid inbound value and terminates), a result is written through the leading out-pointer. A generic record, `@align`/`packed` on it, a struct without `@repr(public)` in a signature, and a `write` record parameter are E5308; a record inside `T?`, `Slice<T>` or `Result` and a `@repr(public)` enum are E5307; `@repr(public)` on a class stays E3202.
>
> **Revision:** 12 (frozen) — rev 12 (I2, fifth slice; owner request, 2026-11-08): `Result<T, E>` is implemented as a **result** whose payloads are a scalar, `bool` or `unit`. The cell is `{ tag: u8, payload }` with the ok and error payloads sharing one cell sized by the wider of the two, laid out as the C struct `{ uint8_t tag; union { T ok; E err; } payload; }`; `tag` is 0 for ok and 1 for error (the inverse of the internal tag, which the thunk converts); it is written through the same leading out-pointer as an optional result. A `Result` parameter and a payload outside that set stay E5307.
>
> **Revision:** 11 (frozen) — rev 11 (I2, fourth slice; owner request, 2026-11-08): `T?` of a scalar or `bool` is implemented as a `read` parameter and as a result. The cell is the `{ tag: u8, value }` of §2.15 laid out as a C struct. **Calling form (fixed here):** an optional parameter is two arguments, `tag` then `value`; an optional result is written to the cell addressed by a leading `ptr` argument and the function returns `void`, so the wire form never depends on how a target ABI returns small aggregates. A `tag` other than 0/1, or a present `bool` payload other than 0/1, terminates (§2.9). A nested optional, `Slice<T>?` and a `write` optional stay E5307/E5308.
>
> **Revision:** 10 (frozen) — rev 10 (I2, third slice; owner request, 2026-11-08): a read-only `Slice<T>` **parameter** of a scalar element type is implemented. On the wire it is two arguments, `ptr` then `len: u64`; the thunk rejects a null `ptr` with `len > 0` (terminates, §2.9) and rebuilds the internal `{ ptr, i64 }`. A `write` (mutable) slice is E5308; a returned `Slice<T>` (no owner at the boundary) and `Slice<bool>`/nested slices stay E5307.
>
> **Revision:** 9 (frozen) — rev 9 (I2, second slice; owner request, 2026-11-08): the boundary thunk exists. The exported symbol of every `extern(public)` function is a thunk the LLVM backend emits around the internal body (`tn_f<def>`); it takes the wire form of each parameter, validates it and converts. `bool` is implemented: one byte on the wire, and an inbound byte other than 0/1 terminates the process (runtime trap kind 3, §2.8/§2.9). `Slice<T>`, `T?`, `Result<T, E>` and `@repr(public)` records remain E5307. The frozen C backend does not emit the thunk.
>
> **Revision:** 8 (frozen) — rev 8 (I2, first slice; owner request, 2026-11-08): the declaration surface lands for numeric scalars. `extern(public) function` is accepted with `@abi("family", major = N)`; the linker symbol rule of §2.14 item 4 is fixed (`tn_public.<family>.<major>.<name>`); the diagnostic codes of 53-R1 are assigned (**E5301**-**E5308**, §2.20); `extern(public) let` is E5301. `bool`, `Slice<T>`, `T?`, `Result<T, E>`, `@repr(public)` records, public function pointers and a declaration-only public function stay specified but unimplemented (**E5307**). The phase is now `Partial`.
>
> **Revision:** 7 (frozen) — rev 7 (P53-13; owner decision, 2026-11-07): public function pointers and callbacks are specified (§2.19). A public function pointer is a bare, non-null code pointer under the Public calling convention, typed by a signature of the §2.15 closed set, distinct from internal, native and C pointers, valid only for the call that receives it. Persistent callback state is a host-implemented interface, so the rev 6 restrictions on a `move`d and a host-implemented interface (§2.18 item 5) are lifted; destruction still runs on the side that created the value. No implementation exists (the phase stays `Not started`). Every slice of the phase is now specified.
>
> **Revision:** 6 (frozen) — rev 6 (P53-03, P53-08 residual; owner decision, 2026-11-07): the interfaces slice 53-R3 is specified (§2.18). A public interface value is the pair `{ context*, vtable* }`; the vtable holds `drop` in slot 0 and the methods in declaration order; a library may return an interface by ownership and take one by `read`/`write`; an interface passed by `move` from the host, a borrowed interface returned, and a `move self` method are not in the MVP; destruction runs in the originating library. No implementation exists (the phase stays `Not started`). With this revision every slice of the phase is specified except the callbacks and host-implemented interfaces of P53-13, which stay blocked.
>
> **Revision:** 5 (frozen) — rev 5 (P53-10; owner decision, 2026-11-07): the ABI tooling is specified (§2.17): `tn abi dump`, `tn abi diff` and `tn build --emit-abi`, a textual `.tnabi` manifest whose body is the canonical signature text of §2.16, three diff verdicts (`identical`, `major-changed`, `breaking`) with exit codes 0/1/2, and the manifest as a Phase 44 build `Product`. No implementation exists (the phase stays `Not started`); the commands are specified ahead of `extern(public)` so the manifest and the loader share one canonical text. The only slice still open is the owned-interface projection of 53-R3.
>
> **Revision:** 4 (frozen) — rev 4 (P53-09; owner decision, 2026-11-07): the loader slice 53-R4 is specified (§2.16): one data descriptor symbol, a deterministic fingerprint over a canonical signature text, a fixed validation order, and the `LoadError` enumeration. The epoch is reserved. The tooling surface (P53-10) stays open. No implementation exists; the phase stays `Not started`. No behaviour change.
>
> **Revision:** 3 (frozen) — rev 3 (P53-07, P53-08; owner decision, 2026-11-07): the identity slice 53-R1 and the values slice 53-R2 are specified (§2.14, §2.15). A public declaration is identified by a structured family name owned by a package plus an explicit major (`@abi("acme.imaging", major = 2)`), and the boundary representation is a small closed set (fixed-width scalars, `bool`, read-only `Slice<T>`, `T?`, `Result<T, E>`) with a stable wire form that does not reuse the internal layout. `usize`/`isize`, `String` and owned interfaces stay blocked with triggers. No implementation exists; the phase stays `Not started`. No behaviour change.
>
> **Revision:** 2 (frozen) — rev 2 (A53-04, A53-07): §2.9: the only containment policy any target implements is **terminate the process** (`panic = abort`; a failed bounds check or arithmetic trap calls `abort`), on every target; catch-and-convert and a configured boundary handler are unimplemented (L2). §4: rows 2-4 have no diagnostic code or stage: row 2 is runtime behaviour (the process terminates, no unwind), rows 3 and 4 are reserved for the blocked 53-R1/R2 surface and the unsupported-feature policy, and none is assigned a code. No behaviour change.
>
> **Revision:** 1 (the lifecycle/evolution slice — 53-R5 — is specified from the Design draft `typednative_phase_53_public_abi_dynamic_libraries_rev1.md` (Draft Design Revision 1, §§44–55) and the Feature Plan `phase-53-public-abi-dynamic-libraries-plan.md`; the declaration, projection, interface and loader slices stay blocked and carry no normative rule)

</details>

## 1. Scope, dependencies, and terms

Phase 53 specifies a fourth ABI domain, **Public ABI**, separate from the internal, native and C domains. An `extern(public)` declaration plus an opt-in family/major identity describes a binary contract that a separately built library can expose and a host can load and validate; the loader hands the host a *typed* view whose members are validated before any of them becomes callable (Design §§2–3, 35–43).

This revision specifies the one slice the Feature Plan marks ready — **53-R5 lifecycle/evolution** — and records the other four as blocked (§3). Terms used below: a *public library* is a binary carrying a Public ABI descriptor; a *host* is the process that loads it; a *public value* is a value crossing the boundary; *resident* means the process has loaded the library and cannot release it early.

Dependencies: Phase 49 (ABI-domain separation, symbol rules, `@symbol`), Phase 44 (compilation identity), Phase 45 (initialization), Phase 51 (the hosted loader surface this phase's loader consumes), Phase 24 (interfaces), Phase 37 (drop/relocation), Phase 40 (the trusted pointer boundary), Phase 46 (enums/`Result`/optionals), and Phase 52 (§26–§27 of this phase's Design: public interfaces, and empty interfaces remaining invalid).

<a id="P53.1.1"></a>

**MVP exclusions (normative).** This phase's MVP excludes, and makes no compatibility promise about: safe unload and hot reload; mutable public globals; direct generic public symbols and generic public-interface methods; cross-boundary unwinding; full resilient structs, enums and vtables; optional vtable tails; and capability-based loader restriction.

## 2. Normative rules (53-R5, plus 53-R1 and 53-R2 from rev 3)

### 2.1 Residency

<a id="P53.2.1"></a>

A loaded public library remains resident until process/runtime shutdown. The MVP provides **no** safe general-purpose unloading, because a loaded library's function pointers, public-interface vtables, `TypeInfo` pointers, static metadata, globals, TLS, background threads, callbacks and created objects would otherwise dangle.

### 2.2 No `unload()` API

<a id="P53.2.2"></a>

`library.unload()` is intentionally absent from v1, so there is no supported way to release a public library early and no library may require one: a public API stays valid for the process's lifetime.

### 2.3 Hot reload is not dynamic unload

<a id="P53.2.3"></a>

Hot reload additionally needs state migration, thread quiescence, callback invalidation, old-code lifetime tracking, global-state migration and TLS coordination. It is outside this MVP and carries no promise.

### 2.4 Lifecycle order

<a id="P53.2.4"></a>

The specified lifecycle is: load → validate the Public ABI → obtain the typed public interface/root → use normally → drop instances and resources normally → library code remains resident → process/runtime shutdown. Validation is not optional: no member of the typed view becomes callable before it completes (what is validated is 53-R4's).

### 2.5 No hidden module initialization

<a id="P53.2.5"></a>

Neither `import` nor a library `load` implies arbitrary source-level module initialization, consistent with Phase 45. A platform loader may perform the unavoidable platform-runtime mechanics it must; TypedNative-level initialization stays explicit.

### 2.6 Explicit application initialization

<a id="P53.2.6"></a>

Initialization a plugin requires is part of its declared API — an `initialize`-shaped member returning a `Result` — and loading the binary never substitutes for calling it.

### 2.7 Empty interfaces remain invalid

<a id="P53.2.7"></a>

A public interface obeys Phase 52's rule: an interface must carry at least one behavioral requirement, directly or through its supers. An empty interface cannot be used to admit arbitrary unrelated values across the boundary.

### 2.8 Failure is data; unwind never crosses

<a id="P53.2.8"></a>

A public call reports failure as data, and an exception, panic or unwind **never** crosses a Public ABI boundary. If internal code panics, the runtime/compiler keeps the unwind inside the failing component.

### 2.9 A bounded, documented panic policy

<a id="P53.2.9"></a>

The containment mechanism is implementation-defined — catch-and-convert where explicitly supported, a configured boundary handler, or terminating the failing component/process — but §2.8's invariant holds for every target, the policy is not encoded as ordinary ABI unwinding, and the selected runtime policy is documented per target and tested (Plan P53-14).

**The selected policy (rev 36).** Every target selects **terminate the process**:

1. *Mechanism.* A failure inside TypedNative code or at the boundary calls a runtime function that writes one line beginning `typednative: ` to stderr and then calls the C library's `abort()`. The runtime has no per-OS branch around these calls, no signal handler, no `atexit` hook and no trap instruction, so the observable behaviour is the host C library's `abort()`. The two backends share the runtime, and `-O0` and `-O2` print the same line.
2. *Termination sites.* `tn_bounds_check` and `tn_bounds_check_range` (`typednative: index out of bounds`); `tn_arith_trap` (`arithmetic overflow`, `division by zero`, `shift count`, and kind 3, `invalid value at the Public ABI boundary`, which every inbound check of §2.15-§2.19 uses); the allocator (`allocation failure: ...`, `internal error: ...`, and the collector's mark-stack exhaustion); `tn_default_abort` (the standard library's default allocator); and `tn_channel_capacity_abort`.
3. *Nothing runs on the way out.* No destructor runs, no `release` of a host-owned interface (§2.24) runs, the pin table and the leak queue are lost, and `tn_public_shutdown_v1` (§2.25) is not called. A host that needs those must treat a terminated process as final.
4. *No promise about the status.* The exit status or signal is whatever the host C library's `abort()` produces and is **implementation-defined**: a host must not depend on a specific value, only on the process not returning to the caller.

| Target | Mechanism | Observable status | Evidence |
|---|---|---|---|
| `x86_64-pc-windows-msvc` | message, then `abort()` of the Windows CRT | non-zero exit code; measured `0xC0000409` (`-1073740791`) on 2026-11-19 with the toolchain of the development host | `crates/driver/tests/public_abi.rs` (14 failure modes, the destructor control) |
| `x86_64-unknown-linux-gnu` | message, then `abort()` of the C library | termination by `SIGABRT` (signal 6) by the definition of `abort()`; **verified 2026-11-29** on WSL2 (kernel 6.18, Ubuntu base, zig's clang) with `scripts/linux-probe.ps1 -Confinement -Zig`: all 14 failure modes and the destructor control pass the `cfg(unix)` SIGABRT assertion | same test, `cfg(unix)` branch |
| any other triple | message, then the host C library's `abort()` | unverified | none |

### 2.10 Loading returns a `Result`

<a id="P53.2.10"></a>

The high-level load returns `Result<Api, E>`, not `Api?`, because a failure reason is actionable. The error categories are named in the Design §50 and their spelling is P53-09's, so this revision fixes the shape only and (rev 4) the enumeration is fixed in §2.16 and was once recorded as blocked (§5, L1).

### 2.11 Mutable public globals are rejected

<a id="P53.2.11"></a>

`extern(public) let`-style mutable storage is not admitted by the MVP: it complicates initialization, synchronization, ownership, TLS and evolution without providing capability the API cannot expose as a function or a public-interface method. The rejection is **E5301** (rev 8), reported by the parser on `extern(public) let` (§2.20).

### 2.12 Public constants

<a id="P53.2.12"></a>

Compile-time public constants are admissible when their representation and value semantics are well-defined, and their symbol/data-export model stays separate from mutable runtime storage. The exact model lands with 53-R2.

### 2.13 Breaking evolution requires a major bump

<a id="P53.2.13"></a>

A breaking change to a public contract requires a major-version bump (Plan P53-06, CLOSED); the build enforces it against a baseline manifest (§2.29, rev 37). Additive-within-major resilience — extensible enums, resilient public structs, safe unload and hot reload — is rejected or excluded in this MVP with no compatibility promise (Plan P53-11, DEFERRED).

### 2.14 Identity: family and major (53-R1; P53-07)

<a id="P53.2.14"></a>

A public declaration is identified by the pair **(family, major)** written with `@abi`:

```text
@abi("acme.imaging", major = 2)
extern(public) function decode(read data: Slice<u8>): Result<Image, DecodeError> { ... }
```

1. **Family** is a string of one or more segments separated by `.`; each segment matches `[a-z][a-z0-9_]*`. The first segment is the name of the **owning package**, so two packages cannot collide on a family and no central registry is needed. A family that does not start with the declaring package's name is rejected.
2. **Major** is a non-negative integer argument `major = N`, kept apart from the family string so the loader compares two fields and never parses text.
3. `@abi` is **required** on every `extern(public)` declaration; a public declaration without it is rejected (Plan §4, row 1). `export` stays source visibility only: it neither implies nor replaces `@abi`.
4. The linker symbol is derived from (family, major, declaration name) by a rule fixed in the spec of I2 and independent of the package instance, the build directory and `DefId`; `@symbol("…")` (Phase 49) is the optional override, and an override that collides with another public symbol of the same (family, major) is rejected.
5. Two public declarations with the same (family, major, name) are a duplicate and are rejected; the same family at different majors, and the same declaration name in different families, coexist.
6. A free-form string, a numeric id and an unowned family are not admitted.

**Linker symbol (rev 8).** The derived symbol is `tn_public.<family>.<major>.<name>`: a family segment contains no `.` and a name is an identifier, so the text is injective in (family, major, name) and uses no `DefId`, path, package instance or build directory. It lives in the compiler's own `tn_public.` namespace, so the Phase 49 reservation of `tn_` names (E4925) applies only to an `@symbol` override of a public function. The diagnostic codes of these rejections are in §2.20.

### 2.15 Boundary values (53-R2; P53-08)

<a id="P53.2.15"></a>

`@repr(public)` defines the boundary representation independently of the internal layout. The MVP set is closed:

| Type | Public representation |
|---|---|
| `i8`..`i64`, `u8`..`u64`, `f32`, `f64` | the value itself, little-endian |
| `bool` | one byte, `0` or `1`; any other inbound byte is invalid |
| `Slice<T>` (read-only) | the pair `(ptr, len: u64)`; `T` is itself public; the receiver does not own the memory |
| `T?` | `{ tag: u8, value }`, `tag` is `0` or `1` |
| `Result<T, E>` | `{ tag: u8, payload }` with the ok and error payloads sharing one storage cell, `tag` is `0` (ok) or `1` (error) |
| a `@repr(public)` struct or enum of the above | fields in declaration order, no reordering; implemented (rev 13-15) for a fieldless `@repr(public, iN)` enum (the integer; only declared discriminants are valid) and for a struct of integer, float, `bool` and nested public-record fields: passed as `ptr` to the C layout (a `read` parameter, null is invalid) or written through the leading out-pointer (a result) |

1. The representation is part of the contract: it is **not** the internal layout (`ty::layout` gives `Slice` 16 bytes and a `Result` with both payloads inline, which a backend may change). The thunk converts at the boundary.
2. Every value produced on the foreign side is validated by the entry thunk before any TypedNative code sees it: a `bool` other than `0`/`1`, a `tag` other than `0`/`1`, and a `Slice` with a null `ptr` and `len > 0` are invalid inbound values; the result follows §2.8 (failure is data where the signature has a `Result`, otherwise the policy of §2.9).
3. `usize` and `isize` are **not** public types: their width depends on the target, so a public API writes `u64`/`i64` explicitly.
4. `String`, a `write` `Slice` of anything but a scalar (a `write Slice<scalar>` is the caller-owned output buffer, rev 18) and any generic type are **blocked** (an interface value is specified in §2.18, rev 6; a function pointer or callback in §2.19, rev 7): they stay outside the MVP until P53-11 or a new decision gives them a representation. Interfaces *received* by a public function as `read`/`write` are the subject of 53-R3.
5. Target endianness and pointer width are recorded in the descriptor of 53-R4; a library built for another target is rejected by the loader, not adapted.

### 2.16 Descriptor, discovery, fingerprint and load errors (53-R4; P53-09)

<a id="P53.2.16"></a>

1. **One descriptor symbol.** A public library exports exactly one data symbol, `tn_public_descriptor_v1`, holding: the descriptor version (`u32`); the family and major of §2.14; the target (architecture, endianness, pointer width); the fingerprint; and the member table (name and signature hash of every public member). Its own layout is a Public ABI value (§2.15) and is part of the contract.
2. **Discovery.** The loader looks up that one symbol. It never scans for member symbols and never accepts a library whose member symbols match by name alone (§1).
3. **Fingerprint.** The fingerprint is a stable hash of a **canonical signature text**: the public members in a fixed order, each with its name and its public types after projection (§2.15). The text contains no `DefId`, file path, package-instance identity or build directory, so a producer and a consumer built independently compute the same value. The hash function and the text grammar are fixed by the spec of I4 and versioned by the descriptor version.
4. **Validation order.** The loader checks, in order, and stops at the first failure: descriptor present, descriptor version, family, major, target, fingerprint, then the member signatures the requested `Api` uses. No public function is callable until all pass.
5. **Errors.** `load` returns `Result<Api, LoadError>` (§2.10) with the categories `NotFound`, `MissingDescriptor`, `UnsupportedDescriptorVersion`, `FamilyMismatch`, `MajorMismatch`, `TargetMismatch`, `SignatureMismatch` and `Corrupt`. A descriptor that is truncated, misaligned or internally inconsistent is `Corrupt`; the spelling of the variants is fixed here, their payloads with I4.
6. **Epoch.** The runtime epoch is **reserved**: with process-lifetime residency and no unload (§2.1, §2.3) there is no reload to version. A later design that adds unloading introduces the epoch with a new descriptor version.
7. **Tooling.** The `abi` commands, the `.tnabi` manifest and the diff verdicts are specified in §2.17 (rev 5).

### 2.17 ABI tooling: manifest, dump and diff (53-R4; P53-10)

<a id="P53.2.17"></a>

1. **Commands.** The tooling follows the standalone-grammar subcommands the driver already has (`translate-c`, `gen-c-header`): `tn abi dump <library | .tnabi>` prints a manifest; `tn abi diff <old> <new>` compares two
   manifests or two libraries; `tn build --emit-abi` writes `<product>.tnabi` beside the library. The embedded descriptor of §2.16 is authoritative for loading; the `.tnabi` file is an inspectable copy for CI and review
   (Design §67). `--json` selects the machine form, as for diagnostics.
2. **Manifest.** A `.tnabi` file is deterministic text: a header `abi-manifest 1`, then the descriptor version, family, major, target and fingerprint, then the **canonical signature text** of §2.16 item 3, one public
   member per line in the fixed order. The fingerprint is computed from that same text, so a manifest and a loader can never disagree about identity. The manifest version is the first header line and changes only
   with an incompatible change to this layout.
3. **Verdicts.** `tn abi diff` classifies a comparison of two manifests of the **same family and target**:

   | Verdict | When | Exit |
   |---|---|---|
   | `identical` | the canonical texts are equal | 0 |
   | `major-changed` | same family, a different major: a new contract, not a break | 0 |
   | `breaking` | same family and major, any difference | 1 |

   Under `breaking`, every differing member carries its reason: `removed`, `added` (noted as "no compatibility promise in this MVP", P53-11), `signature changed`, `representation changed`. Additive evolution
   within a major is not presumed compatible, so an added member is a difference like any other.
4. **Usage errors.** Manifests of different families or targets are not comparable: that is a usage error (exit 2), as is an unreadable file, a descriptor version the tool does not know, or a corrupt manifest.
5. **Adoption by the build.** The manifest is a `Product` of the library target (Phase 44): a build action may take it as an input, for example to compare it with a baseline manifest checked into the repository,
   and the action's cache key uses the fingerprint. The comparison is a build rule since rev 37 (§2.29).

### 2.18 Public interfaces and ownership (53-R3; P53-03, P53-08)

<a id="P53.2.18"></a>

1. **Representation.** An `extern(public)` interface is an ordinary interface that the compiler lowers to a binary pair `{ context*, vtable* }` (two pointers). The programmer writes no handle type (Design §23). The
   `vtable` has a fixed layout derived from the canonical signature of §2.16: slot 0 is `drop(context)`, then one slot per method in declaration order, each `fn(context, args…) → result` under the Public
   calling convention (P53-13). The MVP has no optional tail and no resilient table (§1); the fingerprint covers the layout.
2. **Who owns what.** A public function of a library may **return** an interface by ownership — `create(): Decoder`, `Result<Decoder, E>` or `Decoder?` (the optional and result cells of §2.15 carry the pair) — and the
   host then owns it. A public function may **take** an interface as a `read` or `write` parameter, a borrow: the library does not retain the value past the call. These are the positions of rev 6; §2.19 item 5 (rev 7) adds an interface passed by `move`.
3. **Destruction.** Dropping an owned public interface value calls slot 0, which runs in the **originating library**: whoever allocated the object frees it, and no allocator or runtime of the other side is mixed
   in (Design §24). The drop runs exactly once, by the host's ordinary move and drop rules. It is always safe to run, because a loaded library stays resident for the life of the process (§2.1), so the code behind
   the vtable is never unloaded.
4. **Receivers.** Public interface methods take `read self` or `write self`. A method that consumes its receiver (`move self`) is not in the MVP: an owned value leaves the host only through its scope-end drop,
   and a second destruction path would weaken "exactly once".
5. **Rev 7.** A host-implemented interface and an interface passed **by `move`** are specified in §2.19 item 5. A returned **borrowed** interface stays rejected: it would outlive its owner (the same
   reason as a view returned from its owner's scope).
6. **Inherited restrictions.** Every type in a method signature is a type of §2.15's closed set; a generic method, a closure and a type with no public projection are rejected (Design §28); an empty interface is
   **E2405** (Phase 52 §2.9); the interface is not a universal container.
7. **Inbound validation.** At the boundary the pair is checked: when the value is present, `context` and `vtable` are non-null. The vtable of a validated library (§2.16) is trusted as a native function pointer is;
   a failed check follows §2.8. The diagnostic codes of the rejections in items 2–6 are assigned in §2.20 (rev 19).
8. **What backs an owned interface (rev 19).** The object behind a returned interface is a `class` instance: a collector-managed, heap-stable object. A struct-backed interface value cannot be returned from a function at all (E2511, Phase 27 §5.6), so a public function can only hand out class-backed values; the language needs no owned-interface feature of its own.
9. **Pinning (rev 19).** Producing the wire pair pins `context` (the object pointer, stable because the collector does not move objects) in the library's **pin table**: a counted multiset of objects that are roots of the collector, with `tn_gc_pin(ptr)` and `tn_gc_unpin(ptr)` as runtime entry points (thread-safe; pinning the same object twice needs two unpins). A pinned object is not reclaimed, so the host may hold the pair for as long as it likes. The pin table is the library's own runtime state; a library never unpins an object it did not pin.
10. **The vtable (rev 19).** For each `(class, interface)` pair that can reach a public signature the compiler emits one read-only table `[N + 1 x ptr]`: slot 0 is the **drop thunk** (`unpin(context)`, then returns), slots 1..N are one boundary thunk per method in declaration order, each `fn(context, args…) → result` with the arguments and result projected by §2.15 and validated by its inbound rules. The table's address is the `vtable` of the pair; it is never freed.
11. **Drop (rev 19).** Dropping the host's owned pair calls slot 0 exactly once; after it the pair is dead and any use is the host's undefined behaviour (§2.3). A host that never drops leaks the pin, not memory safety.
12. **Borrowed positions (rev 19).** A `read`/`write` interface parameter receives a pair the host obtained earlier from the same library (or built from its own vtable, §2.19 item 5); the thunk does not pin and does not unpin, and the pair is valid only for the call.
13. **Method signatures (rev 19, extended in rev 22).** A method accepts scalar, `bool`, public-enum, `T?`, `Result` and public-record parameters (`read`) and results, and `read self`/`write self` receivers. A cell result goes through a leading out-pointer before the receiver. A slice or an interface in a method signature is E5309.
14. **Inbound check (rev 19, rev 21, relaxed in rev 23).** A pair whose `context` or `vtable` is null terminates (item 7). A `vtable` this library produced maps back to its itable; any other non-null `vtable` is the host's own and is reached through the foreign itable (§2.19 item 5). The vtable of a host is trusted as a native function pointer is.

### 2.19 Public function pointers and callbacks (53-R2/R3; P53-13)

<a id="P53.2.19"></a>

1. **The type.** `extern(public) function(params): R` is a public function pointer. It is a single code pointer with **no environment**, never null, and the Public calling convention is part of its type (Design §56). Its
   signature uses only types of §2.15's closed set (and, as a parameter or result, an interface of §2.18); a generic function, a closure and a type with no public projection are rejected. The canonical signature text
   of §2.16 spells the type, so a change of the pointer's signature changes the fingerprint of every member that mentions it.
2. **Distinct from other pointers.** A public function pointer is not interchangeable with an internal function pointer, an `extern(native)` pointer or an `extern(C)` pointer; there is no implicit conversion in either
   direction, and no explicit conversion is specified in the MVP. The only way to obtain a public function pointer is to name a top-level, non-generic function with a public-compatible signature; a closure is rejected
   even when it captures nothing.
3. **Positions.** A public function pointer may be a parameter, a result, or a field of a `@repr(public)` struct (the `HostCallbacks` shape of Design §57). Calling one is an ordinary call; the argument and result values
   are projected and validated like any other boundary value (§2.15 item 2), including the check that the pointer is non-null.
4. **Lifetime.** A pointer received as an argument is valid **only for the call that receives it**; the receiver does not retain it past the call. Retained callbacks use item 5. The pointed-to code belongs to the side
   that supplied it, which stays loaded (§2.1).
5. **Stateful callbacks are interfaces.** A callback with state, or one that must outlive a call, is a **host-implemented interface**: the host provides the object and the compiler builds its vtable of public function
   pointers (slot 0 `drop`, then the methods in declaration order, §2.18 item 1). With this, §2.18 item 5's restrictions are lifted: a public function may take an interface by `move`, and a value implemented on the other
   side of the boundary is allowed. Destruction runs on the side that created the object (§2.18 item 3, now in either direction), exactly once, and is safe because both sides stay resident.
6. **No unwind, containment.** A callback never unwinds across the boundary (§2.8); a failure inside a callback follows §2.9. Failure that the signature can express is data (`Result`).
7. **Reentrancy.** A callback may call back into the library that invoked it. The MVP gives no lock or ordering guarantee for that: a library that must forbid reentrancy documents it as part of its contract.
8. **Diagnostics.** The rejections in items 1-3 get their codes with I3, as for §2.14 and §2.18.
9. **Composite signatures (rev 31).** A parameter or result of a public function pointer follows the rules of the same position of a public function (§2.15): a `read` cell (`T?`, `Result<T, E>`, a `@repr(public)` record) is passed as one `ptr` to its wire layout, which the caller builds on its stack; a cell result is written through a leading `ptr` out-argument and decoded and validated at the call site (a tag other than 0/1, a `bool` byte other than 0/1 and an enum value that is not a declared discriminant terminate, §2.15 item 2); a `Slice<scalar>` is the pair `(ptr, len: u64)` and a `write Slice<scalar>` is a caller-owned output buffer. A `write` cell is **E5308**; an interface as a cell payload or as a result, a function pointer, a returned `Slice` or `Slice<bool>` and a nested optional are **E5307** (a borrowed interface parameter is accepted since rev 32, item 10); a struct without `@repr(public)` and `usize`/`isize` are **E5308**. The canonical text of §2.16 spells a pointer type with the definitions its signature reaches, so a change of a record behind a pointer changes the fingerprint of every member that mentions it.
10. **Interface parameters (rev 32).** A `read` or `write` parameter of interface type in a public function pointer is the pair `{ context*, vtable* }` of §2.18, passed as one `ptr` to a slot the caller fills on its stack; building it pins `context` and the caller unpins it right after the call, so the borrow does not outlive the call. The interface must be public (§2.18, else **E5309**). A returned interface, an interface inside a cell and a `Slice` of interfaces are **E5307**. The vtables of §2.18 are emitted for every interface that occurs in a public function pointer type of the program. A value that is itself a host-implemented interface cannot be passed on through another pointer (its itable is foreign and selects no vtable).

### 2.20 Diagnostics of the declaration surface (I2; rev 8)

<a id="P53.2.20"></a>

| Code | Condition |
|---|---|
| **E5301** | `extern(public) let`: a mutable public global (§2.11) |
| **E5302** | an `extern(public)` function without `@abi` (§2.14 item 3) |
| **E5303** | a malformed `@abi`: not a family string plus `major = N`, a family outside the grammar, a negative or non-literal major, a repeated `@abi` (§2.14 items 1-2, 6) |
| **E5304** | a family whose first segment is not the declaring package's name (§2.14 item 1); checked when a manifest names the package and the compilation has more than one module |
| **E5305** | a duplicate (family, major, name), or an `@symbol` override that collides with another public symbol of the same (family, major) (§2.14 items 4-5) |
| **E5306** | `@abi` on a declaration that is not an `extern(public)` function |
| **E5307** | specified but not implemented in this compiler: a declaration-only `extern(public)` function (the loader's import, I4), a public function pointer with an interface, a function pointer, a nested optional or a returned `Slice` in its signature (§2.19 item 9), and a boundary type of the closed set that needs the thunk (a returned `Slice<T>`, `Slice<bool>`, a nested optional, a `Result` with an optional, slice or `Result` payload, a record or enum inside a slice, a record with an optional or slice field) |
| **E5309** | (rev 19) a public interface method outside the closed set: a generic method, a `move self` receiver, a closure or a type with no public projection in its signature (§2.18 items 4, 6) |
| **E5312** | (rev 28) an interface passed by `move` does not declare `release`, §2.24 item 1 |
| **E5311** | (rev 25) one library declares more than one (family, major), §2.21 item 3 |
| **E5310** | (rev 19) a borrowed interface in a result position (it would outlive its owner), §2.18 item 5 |
| **E5308** | outside the MVP set: `usize`/`isize`, `String`, a pointer or any other type with no public projection, and a generic public function (§1, §2.15) |

The implemented boundary set (rev 9) is the integer and float scalars, `bool`, a `read` `Slice<scalar>` parameter, `T?` of a scalar or `bool` (parameter or result), `Result<T, E>` of scalar, `bool` or `unit` payloads (result only) and a `unit` result; the other members of the closed set are E5307 until their thunks (and the inbound validation of §2.15 item 2) exist. **Thunk (rev 9).** The exported symbol is a thunk, not the body: the body keeps its internal name and internal calls reach it directly. The thunk takes the wire form of each parameter (`bool` as `i8`), checks the inbound values, converts to the internal representation, calls the body and converts the result back. A failed check calls the runtime trap and terminates (§2.9). `@repr(public)` is still the generic E3202.

---

### 2.21 Canonical text, fingerprint, descriptor image and manifest (I4a; rev 25)

<a id="P53.2.21"></a>

1. **Canonical signature text (version 1).** The text is UTF-8, one entry per line, `\n` terminated, with no `DefId`, path, package instance or build directory. Entries are *type definitions* first, sorted by type name, then *functions*, sorted by name. A type definition is written once, for each record, enum or interface reachable from a public signature:
   - `record Name { field: Type, ... }` (declaration order),
   - `enum Name: <integer> { Variant = value, ... }` (declaration order, explicit discriminants),
   - `interface Name { method(<recv> self, <access> Type, ...) -> Type; ... }` (declaration order).

   A function is `fn name(<access> Type, ...) -> Type`. `<access>` is `read`, `write` or `move` (a parameter written without one is `read`). A type is a scalar name, `bool`, `unit`, `Slice<T>`, `T?`, `Result<T, E>`, a type definition's name, or `extern(public) function(<access> Type, ...) -> Type`. Two types of different modules with one name are not distinguished in version 1.
2. **Fingerprint.** FNV-1a, 64 bits (offset `0xcbf29ce484222325`, prime `0x100000001b3`), over the bytes of the canonical text, written as 16 lower-case hex digits. It is not a security boundary (§2.18 item 7): it detects a mismatch, not an attack.
3. **One identity.** A library has one (family, major). A compilation that declares more than one is **E5311**.
4. **Descriptor image.** `tn_public_descriptor_v1` is a constant data symbol (alignment 8), little-endian: `u32` magic `TNPD`; `u32` descriptor version (1); `u32` total size; `u32` member count; `u64` major; `u64` fingerprint; `u32` pointer bits; `u32` family length; `u32` target length; `u32` text length; then the family, the target text (`<arch> little <bits>`) and the canonical text, UTF-8, without terminators. A loader validates the sizes and recomputes the fingerprint from the text; any inconsistency is `Corrupt` (§2.16 item 5). The *member table* of §2.16 item 1 is the `fn` lines of the text: each line is the member's name and its signature.
5. **Manifest.** `.tnabi` is the header of §2.17 item 2 (`abi-manifest 1`, `descriptor 1`, `family`, `major`, `target`, `fingerprint`, `---`) followed by the canonical text. A manifest whose fingerprint does not match its text is rejected.
6. **Tooling.** `tn check|build --emit-abi` prints the manifest; `build` also writes `<product>.tnabi`. `tn abi dump <library | .tnabi | .tn>` prints it. `tn abi diff <old> <new>` prints `identical`, `major-changed` or `breaking` (exit 0, 0, 1) and, for a break, the removed (`-`) and added (`+`) lines; manifests of different families or targets exit 2. A library is read by locating a self-consistent `TNPD` image (sizes and fingerprint), which stands in for the symbol lookup until the loader exists.
7. **Not implemented (I4b).** The typed `load`, the run-time validation order of §2.16 item 4, the `LoadError` payloads, and the import of a declaration-only `extern(public)` function (still E5307) wait for the Phase 51 dynamic-library provider.

### 2.22 The dynamic-library provider (I4b-1; rev 26)

<a id="P53.2.22"></a>

1. **Shared library.** `tn build --shared` (LLVM backend) links a shared library: `.dll`, `.so` or `.dylib` by default, no `main`, and the public thunks and `tn_public_descriptor_v1` exported (`dllexport` on a Windows target; default visibility elsewhere). A library carries its own copy of the runtime.
2. **Runtime provider.** `tn_dl_open(path, len)` opens a library by path (`LoadLibraryA` / `dlopen(RTLD_NOW | RTLD_LOCAL)`) and answers an opaque handle or zero; `tn_dl_symbol(handle, name, len)` answers an address or zero; there is no close (§2.1, §2.2). Paths and names are an address and a byte length.
3. **Validation.** `tn_dl_check(handle, family, family_len, major, fingerprint)` answers `0` or a `LoadError` code. The descriptor symbol absent is `MissingDescriptor`. A wrong magic, sizes that do not add up, or a stored fingerprint that does not match the stored text is `Corrupt`; these structural checks come right after the version check, because the layout is only defined for a version the loader knows. Then, in the order of §2.16 item 4: version (`UnsupportedDescriptorVersion`), family, major, target (`<arch> little <bits>` of the running process), and the signature fingerprint when the argument is not zero (`SignatureMismatch`). No symbol is handed out before the check passes.
4. **`std.dynlib`.** `LoadError { NotFound, MissingDescriptor, UnsupportedDescriptorVersion, FamilyMismatch, MajorMismatch, TargetMismatch, SignatureMismatch, Corrupt }` (no payload in this increment); `Library { handle }`; `Library.load(path, path_len, family, family_len, major, fingerprint): Result<Library, LoadError>` (a failed open is `NotFound`) and `Library.symbol(name, len): usize`. These are `trusted` and take addresses, the lower-level surface the design reserves for an explicit request (design §36).
5. **Not implemented (I4b-2).** (Rev 30, §2.26: the typed member lookup and the function value from an address are implemented.) (Rev 33, §2.27: the automatic `load<Api>` is implemented.) (Rev 34, §2.28: the declaration-only import is implemented.) (the initialization of the library's own runtime instance is §2.23, rev 27). `--shared` needs the LLVM backend.

### 2.23 Runtime initialization of a library (I4b-2a; rev 27)

<a id="P53.2.23"></a>

1. **No host-side initialization.** A host never calls the library's runtime. The first public entry initializes that instance; there is no `initialize` for the runtime itself (§2.6 concerns the library's own API, not platform-runtime mechanics, §2.5).
2. **The bracket.** Every boundary thunk of the library that a host can call (a public function, a method slot of a public interface vtable) calls `tn_public_enter(stack_base, roots)` after its argument validation and `tn_public_leave(entered)` before returning. The stack base is a local of the thunk frame, the outermost frame of the library on this thread; frames between it and the callee, including host frames of a nested call, are scanned conservatively.
3. **First entry.** Exactly one thread wins the initialization (an atomic state 0 → 1 → 2): it runs `tn_gc_init` (which reads `TN_GC_THRESHOLD`) and then the generated `tn_public_roots`, which registers the global and `static let` roots that `main` registers in an executable. Other threads wait for state 2 and then register themselves.
4. **Registration.** A thread with no registration is registered for the call and unregistered on leave. A thread that is a registered mutator (the library's `main`, a thread of the runtime's pool, a nested call from library code) is not registered again, and its leave does nothing. A host thread outside a call is not in the registry, so it never delays a stop-the-world collection.
5. **What stays outside.** Values the host holds across calls are not roots: an interface crosses as a pinned pair (§2.18), every other public type is a value. Calling a library from a thread while another host thread blocks inside a call is the ordinary stop-the-world rendezvous. Per-thread teardown beyond leave and unloading stay excluded (§2.1).
6. **Foreign code unchanged.** A host-implemented interface called by the library (§2.19) is foreign code and is not bracketed.

### 2.24 Interfaces passed by `move`: explicit release and the leak net (I3e; rev 28)

<a id="P53.2.24"></a>

1. **Contract.** A public function may take an interface by `move` when the interface declares `release` with `self` as its only parameter (`read` or `write` receiver) and no result; otherwise the parameter is **E5312**. The host's implementation of `release` is the destructor of the object it hands over, and the library calls it **exactly once**. `release` is an ordinary method of the vtable (slot `j + 1`); slot 0 (`drop`) keeps the meaning of §2.18 for objects this library returns.
2. **Two origins, decided by the thunk.** If the vtable is one this library produced (§2.18), the pair came from an earlier owned return: the host's pin is given back (`tn_gc_unpin`) and the object is an ordinary managed object of the library. Otherwise the object is the host's own: the thunk allocates a **managed proxy** `{ context, vtable, flags, release }` (the foreign itable of §2.19 reads `context` and `vtable`), so the value stays valid after the call returns. The proxy is a managed object and the pair's pointers are host memory, not traced.
3. **Holding and releasing.** The library keeps the value like any interface value (a field, a variable) and releases it by calling `release`, normally from the `Drop` of a struct that holds it (a struct drops deterministically; a class never runs `drop`). The `release` adapter sets bit 0 of `flags` with an atomic or: only the call that finds it clear calls the host, so a second `release` does nothing. A borrowed proxy (§2.19) is born with the bit set, so a `release` through a borrowed value never reaches the host.
4. **Leak net.** A proxy that is swept while the bit is clear is not freed silently: the sweep sets the bit and copies `(context, release)` into a queue (no host code runs inside a collection, which holds the heap lock with the world stopped). The queue is drained, popping each entry before calling it, at the next boundary entry that registers its thread (`tn_public_enter`, §2.23) and by an explicit call to the exported symbol `tn_public_drain_leaks_v1`, which every public library exports. Manual release, the sweep and the drain therefore share one atomic flag and release the host object once.
5. **Where the host's `release` runs.** On the thread that enters the library next, or on the caller of `tn_public_drain_leaks_v1`; never on a collector inside a pause. It may call back into the library (a nested entry is not registered again). A host that needs a particular thread calls the drain function from it.
6. **What is not guaranteed.** The runtime has no exit hook: a proxy still queued or still reachable when the process ends is not released. A conservative collector may keep a proxy alive, so the time of a leak release is not deterministic and tests that assert the time release explicitly. An unreleased object that is never swept leaks the host object only, as in the other direction (§2.18 item 9).
7. **Fingerprint.** The canonical text already writes `move` before the type (§2.21 item 1), so passing an interface by `move` instead of `read` changes the member's signature and the fingerprint.
8. **Outside this slice.** `move` of an interface inside `T?`, `Result`, a record or a method signature stays E5307 or E5309 as before; `drop` of a class still does not run (Phase 27 rev 5); a typed owner wrapper with `close()` and compile-time lease checking were considered and are not specified.

### 2.25 Release policies and library shutdown (I3f; rev 29)

<a id="P53.2.25"></a>

1. **Two policies, chosen per object at hand-over.** `tn_public_set_policy_v1(int) -> int` selects the policy for `move`d host objects created afterwards and answers the previous policy; a value other than 0 or 1 changes nothing and answers -1. **Policy 0 (deferred, default)** is §2.24 item 4: the collector decides when an unreleased proxy dies, so the time of the host `release` of a leaked object is not deterministic. **Policy 1 (owned)** pins the proxy (`tn_gc_pin`) and records it in a registry: the collector never reclaims it, so the host `release` runs only from the library's own `release` call or from `shutdown`; its time is a function of the program, not of the collector. The registry drops released entries lazily (amortized, at hand-over) and gives their pins back. A hand-over that cannot allocate its registry entry falls back to policy 0.
2. **Shutdown.** `tn_public_shutdown_v1()` enters the runtime like a thunk and releases every object the library still holds: the owned registry **newest first** (reverse hand-over order, the order a destructor chain would follow), then the queued leaks of §2.24 item 4. Each entry leaves its list before its host `release` runs, so a release that calls back into the library, registers more objects or releases others is safe; the loop ends when both lists are empty. Every object is released at most once (the flag of §2.24 item 3), and a second shutdown does nothing. The library stays usable afterwards.
3. **Unloading.** The runtime installs no `DllMain`/`dlclose` hook: at detach the loader lock (Windows) or the unloading state (POSIX) makes running host code unsafe. A host that wants its objects back calls `shutdown` **before** it unloads the library. Unloading without it, or ending the process with objects held, releases nothing and is not an error; the objects are the host's to free. A library unloaded and loaded again is a fresh instance: default policy, nothing pending. A host `release` that runs during `shutdown` may call the library again; one that runs from a thread other than the one that handed the object over is allowed.
4. **Pending count.** `tn_public_pending_v1() -> i64` answers the objects handed over and not given back: the unreleased registry entries (policy 1) plus the queued leaks (policy 0). A deferred object that is still reachable is not counted (it is not tracked); the count is for diagnostics and tests, not for correctness.
5. **Fingerprint and symbols.** The three symbols are exported by every library with a public function and are not part of the descriptor or the fingerprint (they are runtime control, like `tn_public_drain_leaks_v1`).
6. **Not specified.** A hook that runs `shutdown` at process exit or from `DllMain`; a per-object choice of policy; a quota on the registry.

### 2.26 Typed member lookup and public function values (I4b-2b; rev 30)

<a id="P53.2.26"></a>

1. **A public function value from an address.** `function_at<F>(addr)` (`trusted`) builds a value of the public function type `F` (`extern(public) function(params) -> R`, §2.19) from a `usize` address; `F` may be a type parameter, checked when the instance is built. It is the bare code pointer of §2.19 item 1, so a call through it projects and validates its arguments and result like any public pointer. A statically zero address is **E4004** (a public function pointer is never null), a use outside `trusted` is **E4001**, and a type that is not a public function type is **E0302**. The language has no type alias and no receiver form for a function type, so the generic-call spelling is the surface.
2. **The requirement of a member.** `public_required<F>()` is a `string`: the canonical definitions (§2.21 item 1) of the records, enums and interfaces `F` reaches, in the sorted order of the library text, then a single `fn` line whose name is the byte 1 (the runtime puts the name of the member there). It is computed when the instance of `F` is known, so a generic function can ask for it.
3. **The check.** `tn_dl_member(handle, name, name_len, required, required_len)` answers the address of `tn_public.<family>.<major>.<name>` (family and major come from the descriptor) when the library declares a `fn <name>(` line **and** every line of the requirement is a whole line of the canonical text of the library. A name the library does not declare answers 0 (`NotFound`); a missing or different line answers -1 (`SignatureMismatch`); a library without a valid descriptor answers -2 (`MissingDescriptor`). The check is a line-set comparison, so a record whose fields changed, an enum with another discriminant or a signature with another arity is a mismatch, and the library may carry other members and definitions.
4. **`std.dynlib`.** `Library.open(path, family, major): Result<Library, LoadError>` takes strings and validates the identity, leaving the signature to each member (the fingerprint of the whole library is not asked for: a host binds the members it uses). `bind<F>(read lib, read name): Result<F, LoadError>` is the typed lookup: `Err` is `NotFound`, `SignatureMismatch` or `MissingDescriptor`, and `Ok` holds the callable value. No symbol is handed out without the check.
5. **Pointer types in bodies.** A public function pointer type written in a function body (a type argument, a local) is validated once the `@repr(public)` records and enums of the package are known, like one in a signature; before this revision a public enum in such a type was rejected as E5307.
6. **Not implemented.** (Rev 33: the automatic `load<Api>` is implemented, §2.27.) (Rev 34: the declaration-only import is implemented, §2.28.) (Rev 31: `bind<F>` reaches every member whose signature is in the set of §2.19 item 9: scalars, `bool`, public enums, cells and `Slice<scalar>`.)

### 2.27 The automatic typed load (I4b-2c; rev 33)

<a id="P53.2.27"></a>

1. **The API struct.** A struct whose every field is an `extern(public)` function pointer type (§2.19). Each field is one member of the library, named by the field. An empty struct, or a field of another type, is **E5313**; the diagnostic names the struct, the offending field and its type, and points at that field (or at the struct when it is empty) in the user's source, not at the standard-library call that instantiated it.
2. **`load<Api>(path, family, major)`** (`std.dynlib`): opens the library, validates family and major (§2.26 item 4) and binds every field. The result is `Ok(api)` with every pointer filled, or `Err` with the first failure: `NotFound` (a name the library does not declare), `SignatureMismatch`, `MissingDescriptor`. A failure binds nothing; there is no partially filled `Api`.
3. **The member table.** `public_required<Api>()` is a `string` with, for each field in declaration order, `<name_len>:<name><text_len>:<text>` where `<text>` is the text `public_required` yields for the field's type. The runtime `tn_dl_load_api(handle, table, table_len)` checks each field exactly as `tn_dl_member` does (§2.26 item 3) and answers the address of a fresh buffer holding the addresses in order, which is the layout of a struct of bare pointers (`tn_dl_api_free` returns it), or -1 (not declared), -2 (signature differs), -3 (no descriptor or no memory).
4. **Tests.** The TypedNative host of `public_abi_loader.rs` (a two-field `Api`: ok, one field with another arity, one undeclared field) and `tests/public_abi/load_api_not_pointers_e5313.tn`.

### 2.28 The declaration-only import (I4b-2d; rev 34)

<a id="P53.2.28"></a>

1. **An import.** An `extern(public)` function declared without a body is an import of a member of another library. It is checked against the boundary set (§2.15) like a definition, needs `@abi("family", major = N)`, and the family is the library's: E5304 does not apply, and the import is not part of this program's own descriptor or manifest.
2. **The call.** A call to an import is a call through the address of its linker symbol `tn_public.<family>.<major>.<name>` (§2.14 item 4) with the projection of a public function pointer (§2.19): a `bool` is one byte, a cell goes by pointer or through a leading out-pointer and is validated at the call site, a slice is a pointer and a length, a borrowed interface is a pair pinned for the call.
3. **Linking.** The native linker resolves the symbol. `--link <PATH>` (repeatable) passes an import library, shared object, archive or object file to `clang`, and is part of the program cache key by name and content. `tn build --shared` on a Windows target also publishes the import library as `<name>.lib` beside the library; elsewhere the shared object is linked directly.
4. **What is and is not checked.** A member the library does not have, or another major, is a link error because the name carries both. The signature is **not** checked at link time (the name does not carry it); use `bind<F>` or `load<Api>` (§2.26, §2.27) when the host must validate the signature against the descriptor.
5. **Tests.** `a_bodyless_public_import_is_linked_and_called` in `public_abi_loader.rs` (scalars, `bool`, a record, an optional, a `Result`, a slice and an interface against a real library; another major fails to link), `tests/public_abi/bodyless_import_check.tn`, `bodyless_import_bad_type_e5308.tn`.

### 2.29 Enforcing the major bump (rev 37)

<a id="P53.2.29"></a>

1. **The baseline.** A baseline is a `.tnabi` manifest of a previously released contract, normally checked into the repository. It is selected by `--abi-baseline PATH` on the command line or by the `abi_baseline` method of the library's target in `build.tn` (Phase 44 §23). When both are present the command line wins and the build warns **W5314**, naming the declaration it overrode.
2. **When it is checked.** Only a command that builds the library (`tn build`, `tn run`; a nested `--shared` build of a `link_typednative_library` target included) compares; `tn check` never does, as for every link-stage input (Phase 44 §20.7 item 1). The comparison is the one of §2.17 item 3, run on the manifest the build produced.
3. **Verdicts.** `identical` and `major-changed` pass (a new major is a new contract). **`breaking` fails the build with E5314**: the same family and major with any difference, an added member included (P53-11 promises no resilience). The diagnostic lists each differing member with its reason (`removed`, `added`, `signature changed`, `representation changed`) and says the two ways out: raise `major` in the `@abi` declaration, or regenerate the baseline (`tn build --emit-abi`) when the change is a deliberate new release.
4. **An unusable baseline is E5315:** an unreadable or missing file, a corrupt manifest, a descriptor version the tool does not know, a baseline of another family or target (not comparable, §2.17 item 4), or a library that declares no public member.
5. **Codes.** **E5314** the contract changed without a major bump; **E5315** the baseline cannot be used; **W5314** the command-line baseline overrides a declared one. The comparison reads only the baseline file and the manifest, and adds no input to the program cache beyond the baseline's content.
6. **Tests.** An identical library builds; a changed signature, a removed member and an added member each fail with E5314 and a reason; a raised major passes; a missing baseline, another family and another target are E5315; `tn check` ignores the baseline; the flag overrides a declaration with W5314.

## 3. Blocked slices

<a id="P53.3.1"></a>

| Slice | State | Gate |
|---|---|---|
| 53-R1 identity/linkage | implemented for functions (rev 8, §2.14, §2.20) | the codes and the symbol rule are fixed; `@repr(public)` and the thunks remain |
| 53-R2 values/projection | specified (rev 3, §2.15) for the closed MVP set | `String`, `usize`/`isize` and a non-scalar mutable `Slice` stay blocked (§2.15 item 4); function pointers and callbacks are specified (rev 7, §2.19) |
| 53-R3 interfaces/ownership | specified (rev 6, §2.18; host-implemented and `move`d interfaces rev 7, §2.19; pinning, vtable and codes rev 19) | implementation is I3a-I3d |
| 53-R4 loader/validation | specified (rev 4, §2.16; tooling rev 5, §2.17) | Phase 51's hosted loader |

None of these carries a normative rule here. They are tabled so this revision is not read as specifying a surface ahead of its decision.

## 4. Invalid cases and diagnostics

<a id="P53.4.1"></a>

| Failure | Stage and subject | Required result |
|---|---|---|
| An empty interface used as a universal boundary type | declaration; the interface | Reject (§2.7; Phase 52 52C's **E2405**) |
| An unwind that would cross the boundary | entry thunk/runtime; the call | Do not unwind; terminate the process as §2.9 documents (rev 36) |
| A mutable public global is declared | declaration; the member | Reject with **E5301** (§2.11, §2.20) |
| An API depends on unloading, hot reload or resilience the MVP excludes | declaration/lookup; the member | Unsupported: no promise (§1's exclusions) |

Exact wording and error-variant names for the blocked rows belong to the slices that own those surfaces — the Plan's §4 says so explicitly — so this revision does not invent them.

## 5. Limitations, roadblocks, and assumptions

- **L1.** (rev 4) The loader's error enumeration is fixed in §2.16 item 5; the variant payloads, the fingerprint hash function and the signature text grammar are fixed with I4.
- **L2.** (rev 36) The panic policy is implemented and documented (§2.9): terminate the process on every target. Catch-and-convert and a configured boundary handler stay unimplemented, and the exit status is implementation-defined. The Linux row has not been run in this repository.
- **L3.** Unload, hot reload, mutable globals and within-major resilience are excluded, and nothing here promises them.
- **L4.** (rev 8) The boundary thunk does not exist: only scalar, `bool`, `read Slice<scalar>` parameter scalar `T?` and flat `Result` result signatures are accepted (§2.20, E5307). E5304 needs the resolver's package table, so a package that consists of a single file with no imports is not checked for family ownership.
- **Roadblocks.** The four slices tabled in §3, plus Phase 51's provider/loader increment, which this phase's loader consumes.
- **Assumptions.** None in §2's normative text: every rule restates the Design draft (§§44–55) or a Plan row, and where a source leaves a decision open (the error spelling, the mechanism choice) it is recorded as blocked or implementation-defined rather than chosen.

## 6. Increments

| Increment | Content | Entry condition |
|---|---|---|
| **I1 — the lifecycle/evolution rules** | §2's rules, which bind every later increment; it has no code of its own | none — specified here |
| **I2 — the Public ABI declaration surface** (rules: §2.14, §2.15, §2.20) | `extern(public)`, `@repr(public)`, family/major, projections, and the mutable-global rejection. **Partial (rev 24):** `extern(public) function` with `@abi`, scalar, `bool` and `read Slice<scalar>` parameter scalar `T?` and flat `Result` result and `@repr(public)` struct (integer, float, `bool` and nested record fields) signatures through the boundary thunk, the symbol rule, E5301-E5308; the thunks of a returned `Slice`, a nested optional, wider `Result`s, records with optional/slice fields, and public function pointers remain | P53-07/P53-08 |
| **I3 — public interfaces and ownership** | creation, dispatch, drop origin, owned returns, cross-library destruction | §2.18. **Specified in full (rev 19); I3a-I3d implemented (rev 20-23; `move`d interfaces excluded).** Slices: **I3a (done)** the runtime pin table and a returned class-backed interface with scalar-only methods (vtable, drop thunk, C host); **I3b (done)** `read`/`write` interface parameters; **I3c (done)** cells in method signatures and interfaces inside `T?`/`Result`; **I3d (done, borrowed only)** host-implemented interfaces as `read`/`write` parameters; **I3e (done, rev 28, §2.24)** a `move`d interface with an explicit `release` and the leak net; **I3f (done, rev 29, §2.25)** the release policies (deferred/owned) and the library shutdown |
| **I4 — the loader and its validation** | the typed load, validation order, descriptor/epoch/fingerprint, the error enum, tooling | §2.16, §2.17 and Phase 51's loader. **I4a (done, rev 25, §2.21):** canonical text, fingerprint, descriptor image, `.tnabi`, `--emit-abi`, `tn abi dump|diff`, E5311. **I4b-1 (done, rev 26, §2.22):** `--shared`, the `tn_dl_*` provider, run-time validation, `LoadError`, `std.dynlib`. **I4b-2a (done, rev 27, §2.23):** the library's runtime initialization and per-call thread registration. **I4b-2b (open):** the typed `DynamicLibrary.load<Api>`, a function value from a symbol address, the import of a public function |

## 7. Evidence

> _Estado de implementação: ver [status](../status/phase-53.md#7-movido-da-spec)._

