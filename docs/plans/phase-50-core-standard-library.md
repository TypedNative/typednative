# Phase 50 — Core Standard Library

> **Revision:** 136 · **Spec:** frozen
> **Implementation status:** Partial (rev 136: conversion error locations, rev 135: incremental output and document visits, rev 134: nested field presence and ordered traversal, rev 133: typed CSV field presence, rev 132: incremental regional segmentation, rev 131: typed floats and async channel failures, rev 130: serialization and library extensions, rev 129: durations and CSV decoder, rev 128: local metrics, rev 127: explicit tracing, rev 126: parallel log producers, rev 125: operational logging, rev 124: lazy scalar fields, rev 123: reusable log buffers, rev 122: structured logging, rev 121: array comparators, Deque and typed CSV, rev 120: dynamic array operations, rev 119: one-shot codec finalization; rev 118: allocator effect contract implemented and verified in Windows/Linux O0/O2 GC/no-GC; complete prepared-provider Windows gate passed: [async full gate](../status/async-full-gate.md); rev 117: `std.env.var_as` and `std.cli` implemented and verified; rev 116: `core.parse` (`FromText`, `ParseError`) implemented and verified; rev115: Drop receiver scope clarified; rev 114: explicit destructor calls require trusted; implemented and verified; rev 113: `Deque<T>` (ring buffer) in `alloc.collections`; rev 112: local scratch allocators and native remap implemented and verified; rev 111: `String.with_capacity`, the internal `push_bytes_unchecked` and the `string -> String` conversion are **implemented** (2026-11-25); the owned-array `[T]` allocator rule is the recorded OPEN-54-B1-1; rev 109: `core.testing` and `core.mem.black_box` are implemented) — detalhes e histórico: [`docs/status/phase-50.md`](../status/phase-50.md)

<!-- revision-notes -->
> **Revision:** 117 (2026-12-01, spec change; implemented): §5.14 adds `std.env.var_as<T: FromText>` (`VarError { Missing, NotText, Parse }`, read from the exact value) and the module `std.cli` (`Parser` with `flag`, `option`, `positional`, `parse`, `parse_from`, `usage`; `Matches`; the free typed getters `value_as`/`positional_as`; `CliError`, `ValueError`). The typed forms are free functions because a method takes no explicit type arguments in v1.
> **Revision:** 116 (2026-12-01, spec change; implemented): §5.13 adds `core.parse`, the `FromText` interface (`from_text(text: string): Result<Self, ParseError>`) and `ParseError { Empty, Invalid, OutOfRange }`, implemented for every integer width, `f32`, `f64` and `bool` with a strict decimal grammar; no input aborts.
> **Revision:** 115 (2026-11-29): scope the required read receiver to Drop; do not prohibit consuming slots in other static protocols such as Transport.close.
> **Revision:** 114 (2026-11-29): explicit calls to the canonical Drop slot and recognized concrete destructor methods require trusted access (E4009); generated destruction remains exactly once. Implemented and verified.
> **Revision:** 111 (frozen) - rev 111 (2026-11-20, Phase 54 54-B1; `String.with_capacity`, `push_bytes_unchecked` and the conversion **implemented** 2026-11-25; the `[T]` allocator rule stays OPEN-54-B1-1): §5.5 updates the owned/view bullet - the view `Slice<T>` is move-only in this slice (the `Copyable` view and the E5410 alias model are G12-G14), an unannotated array literal produces the owned `[T]`, and `Array<T>` remains the growable owner with 54-B2 pending. §5.6 adds `String.with_capacity(len)` (infallible, `DefaultAllocator`, exactly `len` bytes, abort on failure) and the internal trusted `push_bytes_unchecked(ptr, len)` (aborts on allocation failure, never `Result`), the annotated `let s: String = <string>` conversion (copy-first, total because `string` is text by construction), the fresh/named source rule (only a fresh `Format`/`StringClone` temporary is released; a named source stays usable) and the allocator symmetry (`String.new`/`with_capacity` go through the `DefaultAllocator` facade, so a `@global_allocator` observes them; `[T]` allocates through `tn_alloc`/`tn_alloc_desc`, which is **OPEN-54-B1-1** in Phase 54 §10). §5.10 notes that a `[T]` literal does not pass through the facade. No Rust is part of this revision.
>
> **Revision:** 110 (frozen) - rev 110 (2026-11-20, spec change; **implemented**): section 4.1.2 adds `core.mem.alloc_count(): u64` and `core.mem.free_count(): u64`, the public readers of the Phase 18
> section 14 counters (meaning per runtime: churn in the collecting runtime, live default-path blocks under `--no-gc`).
>
> **Revision:** 109 (frozen) - rev 109 (2026-11-20, spec change; **specified, not implemented**): §3.6 declares the library module `core.testing` (`assert`, `assert_eq`, `assert_no_leak`, the marker `expect_abort`) and
> §4.1.1 adds `core.mem.black_box`; both are compiler-known, usable without the prelude, and no formatting protocol is
> added (P50-08-R6 is retained). The typing rules are Phase 03 §5.13, the marker rule Phase 32 §5.7. Nothing is
> implemented; the class moves **Done (with recorded deferrals) -> Partial**.
>
> **Revision:** 108 (frozen) - rev 108 (2026-11-20, spec change; **partially implemented 2026-11-20, stage 0a**): §5.11 adds the **global allocator** model. `SystemAllocator` (malloc/free) and `GcAllocator` (the collector) are library allocators; `DefaultAllocator` becomes the **facade** that forwards to the program's global allocator (Phase 44 §24), so the default constructors stay legal under the no-GC mode. `Allocator` gains default `resize` (in place), `remap` (may move) and `allocate_zeroed`; `Array` growth tries them before the allocate/move/deallocate path. §5.10 is rewritten accordingly. Implemented: `SystemAllocator`, `GcAllocator`, the three default methods and the `Array.grow_to` order (fixtures `tests/storage/allocator_system.tn`, `allocator_growth.tn`; runtime `crates/runtime-c/tests/system_alloc.rs`); under `TN_NO_GC` the default hooks are system-backed (Phase 18 §13) and an explicit `GcAllocator` is E2005 (Phase 20 §13). `DefaultAllocator` is the facade: it forwards to the program's `@global_allocator` when one is declared and otherwise keeps the runtime default (Phase 44 rev 30).
>
> **Revision:** 107 (frozen) - rev 107 (2026-11-20, spec change; **specified, not implemented**): §5.10 states the library side of the Phase 20 §13 no-GC mode: the default-allocator constructors are **E2005**, the `with_allocator` forms are the supported path, an allocator used in the mode must really release on `deallocate`, and printing must not allocate. No rule outside the mode changes.
>
> **Revision:** 106 (frozen) - rev 106 (2026-11-20): `Map`, `Set` and `String` allocate through `allocate_atomic` where the block cannot hold a managed pointer (index tables and string bytes always; entry blocks when the key and value types are `T.PointerFree`); `Allocator` gains the default `reallocate_atomic`. No other rule changes.
>
> **Revision:** 105 (frozen) - rev 105 (2026-11-20): `T.PointerFree` and `Allocator.allocate_atomic` (§5.1): element storage of a pointer-free type is allocated as a block the collector does not scan; a custom allocator inherits a plain `allocate`. No other rule changes.
>
> **Revision:** 104 (frozen) - rev 104 (BLK-3 slice 2, 2026-11-19): `Array<T>` gains `iter_mut(write self): ArrayIterMut<T>` (§5.5), the first consumer of Phase 24 rev 27's mutable iteration protocol: `ArrayIterMut<T>` carries `has_next(read self): bool` and `next(write self): write T`, so `for write v of a` works over the library array and the `slice_mut()` workaround becomes optional. The iterator holds the array's write loan for the loop; `next` past the end aborts like an out-of-range index. `Set`/`Map` are unchanged. CHANGELOG 2026-11-19.
>
> **Revision:** 103 (frozen) - rev 103 (S20, 2026-11-16) moves the iterator-adapter pack to its own module and narrows the activation violation to foreign packs. Phase 48 rev 15 makes a pack declared by its receiver type's own module implicitly active wherever that module is imported; the adapters are a deliberate **opt-in** (§2.5), so keeping them in `core.iter` would have activated them on `import core.iter`. They move to **`core.iter_adapters`** (`core.iter_adapters.IteratorMethods`, member set and signatures unchanged), which leaves `Iterator<T>` in `core.iter` and makes the pack foreign to its receiver — importing `core.iter` still does not activate the adapters, now for the same reason any foreign pack is not activated. **E5004** keeps its meaning for a **foreign** pack and for the prelude boundary; a pack declared by the receiver type's own module is not an implicit activation at all (§2.5, §2.1, §3.4, §9.4, §9.5 item 3). CHANGELOG 2026-11-16.

> **Revision:** 102 (frozen) - rev 102 (S18, 2026-11-12) closes the three-part decision with a
> named **identity** test: `core.cmp.same(read a: T, read b: T) -> bool` compares
> `address_of(a)` with `address_of(b)`. It is the class-handle test (Phase 25 rev 5 keeps
> identity out of the operators); a value type is copied into each parameter, so `same` is
> not a value test and a value is compared with `equals`. It lives in `core.cmp` with an
> explicit import because `same` is a common user name and the prelude is fixed (§2.5).
> **Revision:** 101 (frozen) - rev 101 (S18, 2026-11-12) adopts the **ordering half** of
> comparison dispatch: `<`/`<=`/`>`/`>=` on a type that conforms to `core.cmp.Comparable`
> call its `compare` method once and test the returned `Ordering` tag (`<` = `Less`,
> `>` = `Greater`, `<=` = `!Greater`, `>=` = `!Less`). A non-conforming type keeps
> **E0301**, and so does a `compare` whose result is not a three-variant `Ordering`.
> **Revision:** 100 (frozen) - rev 100 (S18, 2026-11-12) adopts the **equality half** of
> operator dispatch: `==`/`!=` on a type that conforms to `core.cmp.Equatable` call its
> `equals` method (`a != b` negates the result) at the ordinary method tier. A
> non-conforming type keeps **E0301**, as does every arithmetic, bitwise, shift and unary
> operator (they remain absent from user types). The protocol is recognized by owning
> module path, so a user interface named `Equatable` carries no operator meaning. The
> ordering half (`Comparable.compare`) and the identity test are the next increments.
> **Revision:** 99 (frozen) - rev 99 (S17, 2026-11-12) re-decides P50-07-R4 for `string`:
> it is `Copyable` and `NeedsDrop = false`, because its buffer is allocator-owned and never
> freed per value (Phase 16 invariant 7). The opt-out-by-destructor rule is unchanged and
> still governs `UniquePtr`/`Rc`/`Arc`/`String`. No other rule changed.
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 93 (rev 93, Phase 52 rev 2): `core.default` joins the `core` module inventory (§2.1): it exports the `Default` protocol (`default(): Self`, a receiver-less interface method). No other module changes.
>
> **Revision:** 92 (frozen) — rev 92 (A50-layers-prelude-01): decision: **E5002** covers the C ABI (`extern(C)` functions and globals, integrated C imports). `extern(native)` is TypedNative's own binary ABI, not libc or the OS, so a `core` module that declares an `extern(native)` binding to a runtime facility such as the allocator is not an E5002 violation (`resolve::stdlib::platform_requirements`). The heap requirement of `core` is policed by the layer edge **E5001** on imports only; a native binding is the one route around it, kept deliberately because the runtime is part of the language's own ABI. No behaviour change.
>
> **Revision:** 91 (frozen) - rev 91 settles two points the text left contradictory or open (A50-values-protocols-03, A50-values-protocols-05). (1) `start..` at the domain maximum: §9.5#10 now says what §3.3 and the code already do - the iteration ends before the maximum and never wraps (`253u8..` yields 253 and 254); to include the maximum write `start..=T::MAX`. (2) Float `compare` is a total order: a NaN is ordered after every number (infinity included) and equal to another NaN. `equals` stays IEEE, so the `compare == Equal => equals` law holds for non-NaN values only. Behaviour change: float `compare` with a NaN operand used to return `Equal` for any other operand (a non-transitive relation). CHANGELOG 2026-11-06.
>
> **Revision:** 90 (frozen) - rev 90 records, without changing behaviour, five places where the text promised more than the compiler provides (A50-memory-01, A50-hosted-io-01, A50-hosted-io-04, A50-values-protocols-06, A50-values-protocols-08; A50-layers-prelude-03 is reconciled in the status file). (1) §4.1: `size_of<T>()`/`align_of<T>()` are compiler intrinsics nameable everywhere, not `core.mem` members; `core.mem` exports `swap` and `replace`; `forget` does not exist yet and `raw_copy`/`raw_move` are Phase 40 type-receiver operations. (2) §6.3: the `Reader`/`Writer`/`ReadAt`/`WriteAt` methods are `read_bytes`/`write_bytes`/`read_at`/`write_at` because `read`/`write` are access qualifiers, and the `*_vectored` members are required (no interface default). (3) §6.3: the codec domain `D` is a phantom marker the compiler does not check; the guarantee belongs to the codec implementation. (4) §3.1: `Result<T,E>` is a compiler-known type with built-in extraction (as Phase 46 rev 22 decided), not a library enum, and v1 gives it no `==`/hash (P50-08-R9). CHANGELOG 2026-11-06.
>
> **Revision:** 89 (frozen) - rev 89 aligns the text with what the compiler does; no behaviour changed (A50-memory-02, A50-layers-prelude-02, A50-layers-prelude-04, A50-values-protocols-04). (1) A `raw_copy` that duplicates an owning value is **E4005** (Phase 40), not Phase 37's **E3702**, which is declared but has no emitter; a double free is not statically diagnosed beyond the `trusted` boundary (**E4001**/**E4002**). (2) **E5003** is reserved: no module import performs initialization by construction, so there is no criterion to check and no emitter. (3) §2.5 records the divergence that `Range*`, `Ptr<T>`, `NonNull<T>`, `Slice<T>`, `usize` and `isize` are compiler-known and nameable without an import (`CROSS_PHASE_COMPILER_TYPES`). (4) E2802 was already removed by rev 88. CHANGELOG 2026-11-06.
>
> **Revision:** 88 (frozen) - rev 88 follows Phase 24 rev 20: the ambiguity of two active extension candidates is **E4805**, not E2802 (retired), and Phase 24's retired E2404/E2802 leave the range cited for it. No behaviour changed. CHANGELOG 2026-11-05.
>
> **Revision:** 87 (frozen) - rev 87 removes the Phase 27 reading of **E2508** (A27-02): a `Hashable` implementer that omits the flattened `equals` is **E2501** (Phase 24); **E2508** is Phase 28's partially-moved-aggregate code.
>
> **Revision:** 86 (rev 86 (S08, 2026-10-24, owner option (a)) spells the fixed-size owning array in §5.5 as `[T; N]`, the canonical spelling; `[T]` is the owned dynamic array, `Slice<T>` the view. `Array<T,N>` is a planned alias of `[T; N]` accepted only with Phase 54 54-B2 (P54-11), which defines the name-collision rule with the owning library struct `Array<T>`. `Array<T>` is unchanged. Other `Array<T,N>` occurrences are spelling-only and aligned without a further bump. CHANGELOG 2026-10-24.)
>
> **Revision:** 85 (rev 85 records the **`@thread_follows`** declaration attribute on `UniquePtr<T>` — A50-owning-storage-02, RC-09, D7 prerequisite, CHANGELOG 2026-10-17. Phase 47 §3 rev 59 defines the attribute: each thread property follows the corresponding property of the declaration's type arguments, so `UniquePtr<T>` is transferable iff `T` is and shareable iff `T` is (§5.2/P50.5.2.4, kept verbatim). The structural derivation read the `NonNull<T>` field as transferable-but-not-shareable and discarded `T`, so `UniquePtr<T>` was `(true, false)` for every `T` — wrongly accepting a `UniquePtr<@thread_bound>` across a worker boundary and wrongly refusing to share a `UniquePtr<i32>`. No other rule changes.
> **Revision:** 84 (rev 84 records the **`@trusted_access`** attribute on the owning aggregates — A50-owning-storage-03, RC-14, D8, CHANGELOG 2026-10-17. The `Layout`, `Array<T>`, owning `String`, `StringSlice`, `Rc<T>` and `IoWriteRegion` struct declarations carry the Phase 40 §7 attribute, so outside the defining module and outside `trusted` ordinary code cannot construct one or write its fields (**E4009**); reading a field stays free. This is the normative encapsulation rule the owning-storage invariants needed and the language's member-level visibility does not provide. No other rule changes.
> **Revision:** 83 (rev 83 corrects the `Copyable` statement in P50-07-R4: it claimed `string`/slices/closures are `NeedsDrop` but `Copyable` in v1. `string` is not `Copyable` (the `Drop` opt-out) and neither is a closure — Phase 09 §5.3's `Func -> false`, since it owns its captured environment; a `Slice` **view** is `Copyable` by element, so the blanket `Copyable ⇒ !NeedsDrop` law stays unadopted. No other rule changes.
> **Revision:** 82 (rev 82 extends the operator-absence rule (§3.2 P50.3.2.4, §9.5#9) from the comparison operators to the whole operator set — `+ - * / %`, the bitwise/shift operators and unary `~` are type errors on a struct/class/interface/enum too, with or without a protocol implementation; the audit found the gap, A24-01, and the code lands with this change. rev 81 records the owner decision on `Slice<T>` ownership: the view `Slice<T>` and the owned array `[T]` are distinct types; the view is `Copyable` with no drop obligation, the owned array keeps the drop rule, and an owned array converts to a view at the Phase 03 §5.9 coercion sites. The type split and the `Copyable` flip are later increments, gated by the landed Phase 54 rev 9 conditions 1–8; rev 80 adds `Array<T>.slice_mut(write self): Slice<T>` beside `slice(read self)` — the `iter`/`iter_mut` pattern, a purely additive surface; its result is writable because the receiver is (Phase 54 rev 10, condition 5), and the `alloc.encoding` / `alloc.io` writable-view call sites migrate to it. rev 79 settled the `drop_range` / owning element-range drop order as **reverse**, consistent with the aggregate-member and fixed-array rules; status: the phase is **reclassified to Done (with recorded deferrals)** - the 8.4 MVP completion audit plus P50-10's implementation-freedom designation show every increment landed with covering evidence and every residue owned, so the banner, the README index and the roadmap row move together; rev 77 (status: the §10 I5 cell and the ledger now record the codec inventory's naming surface as landed, and a **Phase 50 MVP completion audit** in §8.4 lists, per increment, what is landed against covering evidence and what is deferred to a named owner - leaving the phase **Partial** on the strength of the `core.range` bootstrap representation alone; no implementation changed and no normative rule moved; rev 76 (status: the codec inventory's naming surface is **landed** - Phase 51 revs 10-12 ship `Codec`, a default constructor per shipped codec, and the fluent one-shot `decode_all`/`encode_all` entries taking the contextual value, so P50-09-R3 closes for the one-shot spelling (the *streaming* variant is recorded as unreachable, **E0301**, owned by P51-09); no implementation changed in this revision; rev 75: **P50-09-R3**'s contextual-value half is landed - Phase 46 rev 18's `.Variant` construction shorthand resolves the codec value the fluent spelling names, so what stays is the inventory's value type and its `.decode`/`.encode` extensions; no implementation changed in this revision; rev 74: the decoder's owned text surface lands — `Decoder.read_line(limit) -> Result<String?, DecodeTextError<E>>` and `read_all(limit) -> Result<String, DecodeTextError<E>>` decode *one output byte at a time*, so a line needs no pushback buffer (the codec cannot produce more than the caller consumes) and the whole surface is bounded by a `ByteLimit` (an over-cap line is `LimitExceeded`, never a truncation); the decoded bytes are validated as UTF-8 and owned (`InvalidUtf8`, `Alloc`), the transport/codec domain stays `Source(e)`, and a codec that cannot produce into one byte reports `OutputTooSmall`; two compiler gaps this slice needed are fixed — `Ok(v)` on a `Result<T?, E>` bound `T` instead of `T?` (the binding path's optional peel is the *conditional-extraction* rule and now applies only there, with the `Result` arm recording its payload the way the `some` arm does; nested optionals now run on both backends), and an enum instance registered *before* its declaration was processed kept the declaration's parameters in `enum_payloads`, so the C backend emitted the generic aggregate (**E0701** `cannot generate C for type T`) — `push_struct_instance` now fills the payloads in on the later registration instead of early-returning; both backends agree on `39710399100210410524`); rev 73 (the built-in codec pair lands — `alloc.encoding` ships `Utf8Decoder`, which turns the `Bytes` domain into `Utf8Text` by validating each 1–4 byte sequence incrementally across window refills (a multi-byte character split over reads is accepted, a malformed sequence is `InvalidInput`, an unterminated final one is `IncompleteInput`), and `Utf8Encoder` as its byte-identical counterpart, so the marker records which side owns validation; the decoder's `final` flag now means the *stream's* end rather than an empty window, so a codec can drain the buffered tail and still report an unterminated final sequence in its own domain, and a lookahead codec that needs more input in view than it consumes proves the window *shift* (`alloc_encoding_utf8.tn`, both backends `661951233378913039`); remaining 51C: the fluent `.decode(.codec)`/`.encode(.codec)` spelling that names this inventory, `read_line`/`read_all`, the lending-buffer reuse, and further codecs (base64, locale)); rev 72 (rev 72 (the decoder's window is compacted, not merely drained — `Decoder<R, C>` refilled only when the window was empty, so a codec whose single step spans more bytes than the remaining tail (a multi-byte character at a chunk boundary, say) reported `NeedInput` with no progress and could never advance; `refill` now shifts the unread bytes to the window start before reading and `decode` asks for that refill when the codec is short of input, so a two-byte step over a three-byte window refilled one byte at a time completes (`alloc_encoding_window.tn`, both backends `42371`); a compiler gap found on the way is recorded rather than fixed here — `==` on a fieldless enum is accepted by the checker and mis-lowered to `icmp eq` on the enum's aggregate, handing codegen invalid IR (owner Phase 24/46, since derived enum `Equatable` is the P50-08-R9 deferral), so the adapter matches the status instead); rev 71 (the `alloc.encoding` owning adapters land — `Decoder<R, C>` and `Encoder<W, C>` own the codec state machine the Phase 51 Design §17.4 keeps out of application code: the decoder refills an owned, zero-filled window from an inner `io.Reader<E>` and drives one `core.encoding` codec into the caller's output region (reporting the engine's `DecodeStep`), and the encoder flushes each produced chunk through an inner `io.Writer<E>` and finalizes with `finish()` (§8.5); the transport error and the codec error share the one domain `E`, so the adapters add no error enum, the method packs are *named* extensions (`DecoderMethods`/`EncoderMethods`) because a stdlib `extension` is not cross-module activatable (§2.5/**E5004**), and both backends agree on `551151133039`; a defect found while landing it is fixed — the decoder handed the codec its whole zero-filled capacity window instead of the valid `filled` prefix, so the terminating `input.len() == 0` was never reached and the loop read past the stream; remaining 51C: the built-in codec inventory with the fluent `.decode(.codec)`/`.encode(.codec)` spelling, `read_line`/`read_all`, and the lending-buffer reuse); rev 70 (a **status-correction sweep of the §8.4 ledger** — six residual rows whose recorded trigger has since been met now read as landed, so the ledger no longer presents landed work as pending: **P50-06-R5**'s library spelling (rev 7), **P50-07-R1**'s owning-type use (revs 22–25), **P50-07-R4**'s `Map`/`Set` destructors (revs 33/34), **P50-08-R4**'s runtime abort entry point (rev 25), **P50-08-R8**'s I1-skeleton reconciliation (revs 9/11/34), and **P50-09-R4**'s concrete buffers with their trusted `commit` (rev 51), each keeping only its surviving remainder; no normative rule changed and no implementation changed); rev 69 (`alloc.encoding`'s module placement lands — the owning codec-adapter module of the `core` → `alloc` → `std` graph now resolves (`import alloc.encoding`), so the placement §6.3.1 fixes is real while the adapter surface itself (`Decoder<R, C>`/`Encoder<W, C>`, the built-in codecs, the fluent `.decode`/`.encode` extensions) stays Phase 51 51C work by residual design (**P50-09-R2**/**P51-11-R2**), and its layer assignment follows the name prefix into `alloc`; the module carries no exports yet, recorded rather than preempting 51C's signature decision, and `core.encoding`'s codec protocols and allocation-free step engines are what the adapters will drive, exercised on both backends (`33210433`); no normative rule change); rev 68 (the I5 completion surface's second half lands — `core.io.copy_into` (the allocation-free transfer primitive: it reads into the caller's buffer and drives each chunk through `write_all`, so it owns no storage, stops at source EOF, and keeps the read, the write-completion, and the provider domains in distinct arms) and `alloc.io`'s read-side pack (`read_buf`/`read_at_buf` — trusted provider-boundary handoffs that commit exactly the count the read reported, with the generic fallback initializing the spare region the borrowed `Reader` protocol requires and a raw-capable provider skipping that — plus `write_at_buf`), `read_all` (the validated-text sibling of `read_to_end`, whose `ReadAllError<E>` adds the invalid-UTF-8 arm to the three carried failures), and `copy_to` (the buffered transfer whose provider-native fast path is Phase 51's; `limit` bounds it exactly — a `.Limited(n)` transfer stops after `n` bytes and reports the count, and a cap above the address space cannot be reached, so it is `.Unlimited`); a compiler defect this slice exposed is fixed — the aggregate-instantiation registry was not closed over the types MIR monomorphization mints, so a generic body's call to another generic function (`read_to_end`'s `ReadToEndError<E>` inside `read_all`) reached the C backend unregistered (**E0701**), and `ty::register_new_instances` now runs at the end of each lowering round while the checker's registry methods became delegations to `ty::push_struct_instance`/`ty::record_instance`; exercised on both backends (`52542`, `0227830022433`, `343121`); no normative rule change); rev 67 (the owned read-side completion helper `read_to_end` lands — `alloc.io` declares `ReadToEndError<E> { LimitExceeded, Alloc(allocator.AllocError), Source(E) }` and `read_to_end<R: io.Reader<E>, E>(write reader: R, limit: io.ByteLimit): Result<array.Array<u8>, ReadToEndError<E>>`, draining `R` into an owned `Array<u8>` through the borrowed `Reader` protocol: a 4 KiB zero-filled owned scratch (the rev-53 zero-fill assumption, since a `Reader<E>` accepts only an initialized `write Slice<u8>`) loops `read_bytes` to a zero-length read, a `ByteLimit.Limited(n)` cap is converted with an exact `try_cast<usize>` (an unrepresentable cap is `LimitExceeded`) and a fill that would exceed it is `LimitExceeded` — never a silent truncation — and a provider failure stays the source's own domain in `Source(e)`; v1 appends each accepted byte with `try_push` (the O(n) ceiling; the scratch-reusing chunk append is **P51-11-R3**), exercised on both backends (`3175`); recorded, not fixed: an ownership divergence around views — `ty::is_copy` answers `false` for `TyKind::Slice` while the structural `Copyable` derivation calls a slice copyable, so a `Slice<T>` local cannot be passed by value twice (**E0801/E0803**; the view surface is owned by Phase 01/54); no normative rule change); rev 66 (the last §3.3 range item lands — the fieldless `RangeFull` is nameable like its siblings (so `fn f(r: RangeFull)` and `f(..)` work, with no arguments and no endpoints to read) and it materializes as the zero-sized placeholder byte the unit uses instead of a two-field aggregate with zeroed endpoints; the range family is complete as the bootstrap the §2.5 compiler-known-type divergence describes, leaving only `core.range`'s own library declarations; rev 65 (a package declares its layer — the optional `package.tn.json` `layer` key (Phase 44 rev 12) names `core`/`alloc`/`std`, is validated with the metadata (**E4401** for an unknown value), and takes precedence over the name-derived convention, so the `core`/`alloc` capability rules reach a library whose package name says nothing about its layer (a `core`-declared package declaring an `extern(C)` binding is **E5002**); rev 64 (the §3.3 range endpoint members — `r.start`/`r.end` read the `{ start, end }` aggregate the sugar builds, resolved per form so `Range` exposes both, `RangeFrom` a start, `RangeTo`/`RangeToInclusive` an end, and a form that lacks the endpoint is **E0302** rather than the zero sentinel behind the missing field; the C backend names the aggregate's fields `.start`/`.end`, as it already does a slice view's `.len`, or only the LLVM backend would compile; recorded: `RangeFull`'s name still needs the zero-sized-aggregate value path, and the `core.range` declarations remain the §2.5 divergence; rev 63 (the range family's forms are exact types and nameable and nameable — `RangeFrom` joins the kinds so the sugar maps each of the six forms to its own type, a stored `start..` materializes the element type's domain maximum as its exclusive end instead of reading the zero sentinel, and `RangeFrom`/`RangeTo`/`RangeToInclusive` are seeded as compiler-known types like `Range`/`RangeInclusive` (the divergence the prelude module already records, since `core.range` is a placeholder), so `fn f(r: RangeTo<i32>)` and `f(..3)` work; a pre-existing LLVM defect is fixed too — the range-length cast always truncated, so a narrow-element range emitted `trunc i8 to i32` (invalid IR), and it now widens by width and signedness; recorded: `RangeFull` is not seeded (its fieldless struct needs the zero-sized-aggregate value path) and `.start`/`.end` members do not exist yet; rev 62 (an interface bound's arguments are part of the contractund's arguments are part of the contract — `check_bound` compared by interface def only, and three call-path copies of that test meant `Counter implements Iterator<u8>` satisfied `I: Iterator<i32>` with the body reading the implementer's element type; the rule now lives in one place, reads the implementer's clause instantiation through the concrete receiver, resolves a primitive implementer through its seeded builtin def (which the copies skipped, leaving a scalar bound violation silent), and names the bound's arguments in **E2201**; comparing a still-unresolved parameter's arguments is not a rejection, and an inferred call whose bound carries a sibling parameter keeps the rev-48 explicit spelling; rev 61 (the E5002 capability closure covers foreign globalsovers foreign **globals** as well as functions and `import c` — an `extern(C) let` in a `core`/`alloc` module was previously accepted with no diagnostic, though Phase 49 §2.7 declares it through the same selector as a foreign function; the `extern(native)` half stays permitted as TypedNative's own ABI; recorded: **E5003** has no mechanical trigger because §2.4 defines no import-time work, so no criterion was invented for it; rev 60 (the §3.3 range bounds hold by type — the bound descriptors `..end`/`..=end`/`..` are distinct types, so the not-iterable rule is **E2401** however a descriptor reaches a `for` (a binding no longer iterates from an implicit 0), and a range bound on a slice (`values[a..b]`, descriptors included) is the allocation-free sub-view, bounds-checked `0 <= start <= end <= len`; the index operand is constrained to an integer, which stops a range index from reaching the element offset as invalid IR; the `core.range` library declarations and the family's nameability remain; rev 59 (P50-I3-R1's field-path receiver lands — `cast<U>()` accepts `self.ptr.cast<U>()`, the checker resolving the intermediate field segments with substitution and the lowering rebuilding the projected place, so the **I3** increment is **Done**; the §3.5 `Array<T,N>`/`Slice<T>` implementer half was investigated and recorded as a roadblock rather than invented: a conformance block declares no receiver parameters (**E0202**), a concrete slice block would collide across element types, and a fixed-array spelling is not an implementer target (**E0002**); rev 58 (the §3.4 iterator-adapter pack is declared
 — `core.iter.IteratorMethods` carries all six frozen members over the interface receiver pattern, each lazy adapter wrapping the receiver's interface value, with both-backend differentials; the signatures the spec left open are recorded in the rev-58 CHANGELOG entry, and three compiler defects found while landing it were fixed: the arrow closure body now returns its value, and both backends handle a unit-typed return operand; rev 57 (the second half of P50-I4-R2 lands
 — an interface *value* type carries its arguments, so `Iterator<i32>` instantiates the contract's signature and `Self` through the receiver and a parameterized target no longer accepts an implementer of another instantiation (**E0301**); rev 56 (the itable half of P50-I4-R2 lands
 — an implementer whose `implements` block is at its own declaration parameters gets one interface table and its trampolines per *concrete* instantiation, named with the receiver's substitution and looked up the same way at the construction site, with the trampolines' receiver/result/argument types taken from the instance body and an instance body seeded for every interface method at that instantiation (the checker records those instances after its type-closure pass and registers the substituted signature types, or a seeded body would allocate a declaration-parameter aggregate, which LLVM rejects as unsized); an extension over `Iterator<T>` now runs over `alloc.array.ArrayIter<i32>` on both backends (`3`); recorded: the other half of P50-I4-R2 (an interface value type cannot name its arguments) still blocks the pack's lazy adapters; no normative rule change); rev 55 (`Slice<T>.tail(start)` lands — the safe sub-view (bounds-checked like an index, empty at a start equal to the length, allocation-free), a language-surface addition like `len()` (rev 49) with the full `slice(start, end)` spelling left to the `Slice<T>` work, and the `core.encoding` step engines `decode_into`/`encode_into` land — they drive one codec's step loop over caller-supplied regions with `tail`, stop at `Finished` or when no progress is possible, and report the accumulated `DecodeStep`/`EncodeStep` with the final status, exercised on both backends (`33113121`); recorded, not fixed: the §3.4 pack over a *generic* implementer still needs a per-instantiation itable (the itable half of P50-I4-R2, **E0803**), whose emission both backends skip for every `impl_receiver_params` implementer; no normative rule change); rev 54 (the adapter pack's body blocker is fixed — an extension body that calls the receiver's own contract method no longer keeps the interface's parameter: while checking an extension method whose receiver pattern is an interface, the pattern's arguments are the receiver's own and the interface-value call path reads the contract's signature and `Self` through them, so `extension<T> ... for Iterator<T>` with a body driving `next()` now lowers (both backends, `3`); recorded, not fixed: the same extension over a *generic* implementer still needs the per-instantiation itable of **P50-I4-R2** (**E0803**); no normative rule change); rev 53 (the §6.3.1 buffered adapters land — `BufReader<R: io.Reader<E>, E>` (refilling an owned buffer from a partial inner reader, serving short reads, and looping `read_vectored` per §6.3.2's default) and `BufWriter<W: io.Writer<E>, E>` (coalescing small writes, bypassing the buffer for a payload at least as large as it, and flushing through `write_all`), each with a `new(inner, capacity)` constructor, exercised on both backends (`2102340044`); recorded v1 assumptions: the reader's storage is zero-filled (a `Reader<E>` accepts only an initialized `write Slice<u8>`, and uninitialized capacity is the provider-only `IoWriteRegion`), the writer's domain carries `WriteAllError<E>`, and neither flushes on drop (the Phase 51 lifecycle owns that error policy); no normative rule change); rev 52 (a by-reference projected place is bound by reference — a `write` argument that is a field path (`x.a`, `x.a.b`) was lowered as a value, so a `write self` method or a `write` parameter received the address of a copy (`w.data.push(1)` left the field unchanged); MIR's `lower_arg` now mints a write-access temp holding the projection's address through `Rvalue::AccessRef` and registers it as an access region, and `alloc.io`'s `with_capacity` drops the workaround, exercised on both backends (`4613`); no normative rule change); rev 51 (`alloc.io` lands — the owning byte buffers are realized in code: `IoBuffer`/`IoBufferMut`, the opaque `IoWriteRegion` with its trusted `as_raw_parts`/`commit`, the `ReadBuffer`/`WriteBuffer` progress structs and their error forms, a concrete `Array<u8>`-backed `IoByteBuffer`, and the `write_buf` completion over the shared `Writer` protocol, exercised on both backends (`803733`); `commit` advances the backing array's own initialized-length field through the projected `address_of` of Phase 40 rev 7, clamping a `written` beyond the region; recorded, not fixed: a `write self` method called on a *field place* mutates a copy (so the buffer reserves through a plain local first), and `read_buf`/`BufReader`/`BufWriter`/`read_to_end`/`copy_to` wait on the Phase 51 51C provider handoff; the buffer contracts are nominal interfaces because a stdlib `extension`'s instance methods are not cross-module activatable; no normative rule change); rev 50 (`core.io`'s §6.3.3 completion algorithms land — `read_exact`, `write_all`, `read_at_exact` and `write_at_all` are declared and exercised on both backends, driving a partially-completing provider through a bounded sub-view (`io_subview`) built from the projected `address_of` of the caller's buffer (**Phase 40 rev 7**); the operator form `x[i] = v` now lowers to the same bounds-checked element store as `col.set` for a `Slice<T>`/`RawColumn<T>` base; three compiler defects found by this slice were fixed — a bound could not reference a sibling parameter declared later (the spec's `<R: Reader<E>, E>` was **E0202**), the operator form was dropped by MIR, and the generic-instance registry did not look through a `Result`/tuple payload (an enum behind a `Result` return type reached the C backend unregistered, **E0701**); `copy_into`'s shape stays residual **P50-09-R2**; no normative rule change); rev 49 (`Slice<T>.len()` lands — a slice view reports its element count (the length half of the `{ ptr, len }` view), which §6.3.3's algorithms need for a caller-supplied borrowed buffer; it is a recorded language-surface addition (no member was declared on `Slice<T>`), with the surface decision owned by the `Slice<T>` work (Phase 01/54). Remaining for the algorithms: advancing into the buffer (a sub-slice or offset spelling); no normative rule change); rev 48 (bound-carried interface type arguments substitute — a parameter bound's arguments (`R: ReadAt<E>`) are recorded and the bound-call path reads the contract signature through them, so a generic body over such a bound instantiates correctly; verified with the explicit form `probe<Store, IoError>(s, 0)` on both backends, and recorded as remaining: inferred instantiation of a bound-carried parameter (the emitted instance is missing) and a `Slice<T>` length accessor, which the completion algorithms need; the §3.4 adapter pack's receiver-pattern instance path is unaffected; no normative rule change); rev 47 (records the completion algorithms' blocker' blocker — `read_at_exact<R: ReadAt<E>, E>` type-checks with `E` inferred from the receiver's implemented interface arguments but cannot be instantiated (an inferred call references an instance with no emitted body; an explicit call fails **E0801** `cannot generate LLVM for type `T``), which is the same missing mechanism as the §3.4 adapter pack's body-generic gap; `copy_into`'s shape stays residual P50-09-R2; no normative rule change); rev 46 (the unit value `()` lands — the empty tuple literal is the unit type, so `Ok(())` is a `Result<void, E>` and a unit-payload success has a source spelling; the rev-43 revert is superseded by fixing the backend divergences it exposed (the C unit tuple constructor, the LLVM unit-typed operand, and unit stringability), with `Flush<IoError>` returning `Ok(())` on both backends; no normative rule change); rev 45 (`Reader<E>`/`Writer<E>` land — §6.3.2's borrowed byte protocols are all declared, with the required methods spelled `read_bytes`/`write_bytes` because the spec's `read`/`write` are the reserved receiver-access qualifiers (a raw-identifier lexer escape or a Phase 51 spelling would let the spec's names be used), the `*_vectored` names kept and the interface defaults still declared as required members; exercised on a concrete receiver on both backends (`271511`); no normative rule change); rev 44 (`core.encoding` lands — the domain markers, `DecodeCodec<E, D>`/`EncodeCodec<E, D>`, the step/status types, and the canonical `DecodeError`/`EncodeError`, exercised by a concrete codec on both backends; `core.io`'s `IoError` takes the spec's three fieldless variants and the four algorithm-level error enums are declared; two enums in one module may now share a variant name (the first binding stands), which §6.3's error pair needs; no normative rule change); rev 43 (a unit-payload `Ok` still has no source spelling — typing the empty tuple `()` as the unit value was attempted and reverted, because it regressed the both-backend differential suite from 323 passing to 57 failures; the rev-41/42 `Result<void, E>` representation work is unchanged and verified (323 pass); no normative rule change); rev 42 (`Result<void, E>` works on both backends — the C backend declares a unit-typed local as an unused placeholder byte instead of skipping it, so a `match` binding of a unit payload no longer names an undeclared identifier (evidence: `result_void_payload_differential`, both backends, and the full 323-test differential suite); a unit-payload success still has no source spelling; no normative rule change); rev 41 (`Result<void, E>` is representable — a unit payload is materialised as an unused byte in the LLVM aggregate, the C declaration and constructor, and the trace walkers, so the §6.3 `Flush<E>::flush` signature is legal and exercised (`51224781` on LLVM); recorded: the C backend cannot yet bind a unit payload in a `match`, and a unit-payload `Ok` has no source spelling; no normative rule change); rev 40 (`core.io` declares `ByteLimit`, `IoError`, `ReadAt<E>`, `WriteAt<E>`, and `Flush<E>` — the allocation-free protocols that the language can spell, with a concrete-receiver fixture; recorded blockers: `Reader<E>`/`Writer<E>` need a raw-identifier escape or a Phase 51 spelling (their `read`/`write` are reserved qualifiers), the `*_vectored` defaults are required members pending the generic-interface default-body codegen path (**E0801**), `Result<void, E>` needs a unit-payload representation, and a dynamic parameterized-interface value is the recorded **P50-I4-R2** residual; no normative rule change); rev 39 (a parameterized interface receiver pattern matches — `ExtensionBlock` retains the pattern's type arguments and the matcher binds the block generics from the receiver's implemented interface arguments, so `extension<T> IteratorMethods for Iterator<T>` is applicable; the monomorphized body still carries the block generic (**E0801**), so the §3.4 pack stays undeclared; no normative rule change); rev 38 (interface receiver-pattern extensions land — an `extension` on an interface pattern applies to a concrete implementer (candidate discovery through the receiver's implemented interfaces, the matcher's interface case, and the interface-value receiver coercion), which is the mechanism the §3.4 adapter pack needs; the parameterized interface pattern still needs the pattern's type arguments retained and unified; no normative rule change); rev 37 (the scalar `Comparable` half lands — `core.cmp` orders `bool` (`false < true`), `char` and every integer kind by the built-in `<`/`>`, and `f32`/`f64` by the same (so `NaN` compares `Equal`, the defined float outcome), completing the primitive `Equatable`/`Hashable`/`Comparable` set of the I2 row; `[T; N]`/`Slice<T>` remain; no normative rule change); rev 36 (the standard-library declaration-import path is fixed — `import <stdlib module>.<Decl>` resolves like an ordinary declaration import, so `core.iter.IteratorMethods` and friends are reachable by name; the pack members and interface receiver patterns remain; no normative rule change); rev 35 (the string half of the §3.5 implementer set lands§3.5 implementer set lands — `String` and `StringSlice` conform to `Equatable`/`Hashable` through their bytes, so the owning type and its validated view agree on `equals` and `hash` and `String` is a `Map` key; the `[T; N]`/`Slice<T>` half and the instantiation-time predicate diagnostic remain; no normative rule change); rev 34 (`Set<T>` lands — §5.8's v1 collection set is complete: `Set<T>` over the §3.5 `Hashable` element with contiguous `SetEntry<T>` storage through the stored capability, growth, explicit removed-element drops, a borrowing `iter`, and the `new`/`try_new`/`with_capacity`/`try_with_capacity`/`with_allocator`/`try_with_allocator` spelling shared with `Map`; no normative rule change); rev 33 (`Map<K, V>` lands — the §5.8 v1 surface over the §3.5 `Hashable` key: contiguous `MapEntry<K, V>` storage through the stored capability, growth with the Phase 37 move glue, explicit drops for a replaced/removed entry, and the borrowed `iter`/`keys`/`values` cursors; `Set<T>` remains the declaration skeleton; no normative rule change); rev 32 (the v1 scalar implementer set is declared — `core.cmp` holds the `Equatable` half for the primitive scalars and `core.hash` the `Hashable` half, so a `Map<i32, V>`/`Set<i32>` key type conforms per §5.8; `char` conforms to `Equatable` only, since the language has no `char` -> integer/byte conversion; the `String`/`StringSlice` and `[T; N]`/`Slice<T>` halves remain; no normative rule change); rev 31 (the primitive implementer receiver path is fixed: a concrete value receiver on a scalar — including an unannotated numeric literal, defaulted to `i32`/`f64` before lookup — and a `T: I` static bound both resolve, and both itable trampolines carry the receiver as the scalar rather than a nominal struct; recorded in the CHANGELOG with its evidence; no normative rule change); rev 30 (spec change — freezes and lands the §5.5 `Array<T>` `try_resize`/`resize` signatures with `where T.Copyable`, allocation-before-fill failure behavior, and the infallible abort boundary); rev 29 (the Array destructor and growth defects are fixed in the Phase 16/50 compiler follow-up: drop elaboration excluded every `write` binding before asking whether its initializer owned a value, so a value-initialized `write` binding is now distinguished from a place-backed alias by its defining value and gets its drop obligation; growth's capacity snapshot is a plain copy, so the old block is released with the old capacity. `tests/layers/core_array.tn` now asserts the §5.7 lifecycle — the fifth `push` grows 4 → 8 with four live droppable elements, no drop runs during the growth, and every element drops exactly once. The `Optional` struct-payload pattern gap is closed by the Phase 03/46 compiler follow-up); rev 28 (spec change — records **I4-J**, the §5.5 dynamic owning `Array<T>` core: the typed-element buffer with its stored erased capability, the four constructors, `len`/`capacity`/`is_empty`, `push` with relocation-safe growth (allocate + Phase 37 move glue + release through the same capability), `slice`, `pop`, `clear` and `reserve`, and the destructor; element counts are `usize` and the `raw_offset` index is an exact `try_cast<i64>`. Two defects this slice found are **recorded, not fixed**: `Array<T>`'s destructor does not run its elements' drop glue (structurally equivalent generic destructors do), and an `Optional` pattern's `some(v)` binding is untyped when the payload is a struct, so `Array<Struct>.pop()`'s result cannot be consumed yet); rev 27 (spec change — records **I4-I**, the §5.6 `StringSlice -> String` conversion (`to_string` as the §5.1 infallible form and `try_to_string` with an explicit capability, both through the `StringSliceAccess` interface), which completes §5.6 except its byte-bounded `get`/`slice` accessors (the §4.3 return-access form, Phase 41 rev 6). It also fixes a C-backend itable trampoline gap found by that slice: a `write`-access interface parameter is passed by reference, exactly as the definition declares it. The two compiler defects rev 26 recorded are closed by the 2026-09-28 compiler follow-up entry); rev 26 (spec change — records the **I4-H** owning §5.6 `String` slice: the byte buffer with its stored, erased capability, the four §5.6 constructors, growth through the byte-preserving §5.5 route with the same capability, the validated `as_slice` view, and the destructor that releases the buffer through the originating capability; two compiler defects found while landing it — a `read`/`write` binding of a *projected* place drops the projection, and a **dynamic** call to an interface **default** method has a null itable slot — are recorded, not fixed); rev 25 (spec change — records the **P50-07-R2** slice: the runtime-backed `DefaultAllocator` (plain `extern(native)` bindings to the shipped runtime), `Allocator.reallocate` as a **default method**, the infallible-path abort adapter (§6.1), the infallible `Layout.of<T>()`, and the `UniquePtr<T>.new`/`try_new`/`with_allocator` constructors — resting on the interface-super contract refinement of Phase 27 rev 7); rev 24 (spec change — records the **P50-I4-R3** correction and closure with the I4-F constructor slice: the module-qualified call site already retained the written substitution (Phase 48 rev 10) and the real defect was a call inside a generic body whose type argument is an enclosing parameter (Phase 22 rev 7), so `UniquePtr<T>.try_with_allocator` now lands with the spec spelling `Layout.of<T>()`; the infallible `with_allocator` and the `DefaultAllocator`-bound `new`/`try_new` remain P50-07-R2); rev 23 (spec change — records the **P50-07-R4** owning-value lifecycle: the compiler-known destructor protocol `core.ops.Drop`, the `UniquePtr<T>` destructor (pointee drop glue once, then `deallocate` through the stored capability), the real `T.drop_range` (Phase 41 rev 7), the MIR destructor-glue instances, and two compiler defect fixes — the aggregate drop-obligation rule and the silently dropped void dynamic call); rev 22 (spec change — records the **I4-D** `UniquePtr<T>` slice: `alloc.unique` declares the owning type with the P50-07-R1 untraced `AllocatorHandle` and implements the §4.3 `Deref`/`DerefWrite`/`AsPtr` protocols, on the new `Type<T> implements I<T>` per-instantiation monomorphization; dynamic use of a generic implementer and a parameterized interface type are residual **P50-I4-R1/R2**; rev 21 (spec change — lands the P50-07-R1 allocator handle extraction with existing trusted raw operations); rev 20 spec change — records the **P50-07-R1** decision: the erased allocator capability is the opaque **untraced** `data`+`itable` pair (§5.1), with the interface-value decomposition as the remaining mechanism; rev 19 (spec change — records **P50-I3-R2** landed: `core.mem` `swap`/`replace` with frozen signatures and the `where T.Movable` bound that rejects a `@fixed_address` instantiation (**E4201**), with both-backend differentials); rev 18 (spec change — records **P50-I3-R1** landed: the ordinary `Ptr<T>.cast<U>()` (address-preserving, no new authority; binding receivers) with a both-backend differential); rev 17 (spec change — records the **I4-C** slice: the allocation-free §5.6 `StringSlice` surface in `alloc.string` (`StringSlice.from_utf8` validation with `Utf8Error`, and the byte access `len`/`is_empty`/`as_bytes` exposed through the `StringSliceAccess` interface); rev 16 (spec change — registers P50-I3-R1/R2 and links return-access to Phase 41 rev 6; rev 15 spec change — records that the §5.1 `Layout` construction surface is **complete**: `Layout.of<T>()`/`Layout.array<T>()` (member-form explicit type arguments, **Phase 22 rev 6**) join `Layout.new`, and `size_of`/`align_of` are `usize` so a `Layout` is built with no conversion; rev 14 (spec change — records that the free-function explicit-type-argument form (`size_of<T>()`) now works (**Phase 22 rev 5**), so `Layout.of`/`array` are blocked only by the *member* form (`Layout.of<T>()`); rev 13 (spec change — records that the §5.1 `Layout` construction/validation uses the spec spelling `Layout.new`, an associated function per the **Phase 48 rev 9** rule, replacing the I4-B free function `layout_new`; rev 12 (spec change — records the **I4-B** `Layout` construction/validation slice: `alloc.allocator`'s `layout_new(size, align) -> Result<Layout, AllocError>` free function (§5.1; `InvalidLayout` for a zero or non-power-of-two `align`, zero `size` valid), with the spec's `Layout.new`/`of`/`array` spellings awaiting associated functions (Phase 24) and explicit-type-argument generic calls, and a build-and-run differential for the validation; rev 11 (spec change — records the **I4-A** owning-storage declaration slice: the `alloc.allocator` capability surface (§5.1) — `Layout` in the Phase 40 §3 `usize` shape, the `OutOfMemory`/`SizeOverflow`/`InvalidLayout` `AllocError` enum, the object-safe `Allocator`/`ThreadSafeAllocator` interfaces, and `DefaultAllocator` — and the **P50-08-R8** reconciliation (`ArcWeak<T>` in `alloc.arc`; `alloc.collections` declares the v1 `Map`/`Set`, so `Deque<T>` is an unknown name); rev 10 (spec change — records the I3 memory-foundations increment: the `core.ops` `Deref<T>`/`DerefWrite<T>`/`AsPtr<T>` protocol declarations (§4.3) with target-uniqueness enforcement (**E2403**) across the direct/inherited/diamond/class-base paths, the `Ptr<T>`/`NonNull<T>` `is_null`/address/comparison surface, the statically-null `NonNull<T>` rejection (**E4004**), and the 50-R3 no-subtype rule (**E5006**), with pointer/deref fixtures and both-backend `is_null` and `write self` dispatch differentials — I3 is **Partial**, not **Done**, because the §4.2 `Ptr<T>.cast<U>` operation and the §4.1 `core.mem` `swap`/`replace` helpers are unimplemented §4 surfaces and the §4.3 `-> read T`/`-> write T` return-access spelling has no parser form); rev 9 (spec change — records the I2 remainder: the `core.hash` `Hashable`/`Hasher`/`DefaultHasher` protocol (§3.5, with `Slice<T>` now nameable) and the §3.3 range bound-descriptor rule (a start-less range is **E2401**, never an implicit start), with build-and-run differentials for the hash law and the range endpoints; rev 8 resolved the **P50-09** open decision: the exact ownership, protocol surface, and associated error types of `core.io`/`core.encoding` and `alloc.io`/`alloc.encoding`, with the dependency graph and the Phase 51 acceptance/rejection boundary; no OPEN decision remains (residual sub-points P50-09-R1…R6). Rev 7 recorded the **I2** values/protocols increment: `core.cmp` `Equatable`/`Comparable` (§3.2, no operator overloading) with the E2501/E2505 diagnostics, prelude activation of `Ordering`/`Iterator` (demand-loaded; `Result` stays a compiler builtin so single-file programs stay single-file), and `Self`-typed-parameter conformance + object-safety (E2506); `Range` (§3.3) and `core.hash` (§3.5) remain with recorded blockers; rev 6 resolved the **P50-07** open decision: the exact `Allocator`/`Layout`/`AllocError` surface, allocator capability/identity storage and provenance, the OOM fallible/infallible boundary, and the `Rc`/`Arc` copy/mutable-access/thread rules, with allocation/deallocation-provenance and failure/alias truth tables; rev 5 recorded the I1 remainder; rev 4 resolved the P50-08 open decision with exact declarations; rev 2 resolved P50-06; promoted from `docs/design/typednative_phase_50_core_standard_library.md`, Draft Design Revision 4, and its feature Plan `docs/plans/phase-50-core-standard-library-plan.md`). Revision 1 drafted the layer graph and bootstrap (**50-R1**), the determined values/protocols, memory, and owning-storage placement rules (**50-R2/3/4**), and the hosted boundary (**50-R5**), and recorded the OPEN decisions **P50-06/07/08/09** with owners and triggers. Rev 2 fixes the exact prelude set and activation mechanism (§2.5), the `Ordering`/`Equatable`/`Comparable` declarations and the no-operator-overloading decision (§3.2), the `Range` family and construction sugar (§3.3), and the `Deref<T>`/`DerefWrite<T>`/`AsPtr<T>` associated-target spelling (§4.3), marks **P50-06 CLOSED** in §8.2/§8.4 with rationale and residual sub-points P50-06-R1…R5, and adds the overload/extension-ambiguity counterexamples (§9.5). It does **not** resolve P50-07/08/09. Rev 3 records the first implementation increment (**I1**, §10.2): the `core`/`alloc`/`std` layer model, **E5001** enforcement over the import and fully-qualified-reference graph (direct/transitive) before codegen, and a layer-clean skeleton (Design §32; the reflection module is `core.metadata`, since `meta` is a keyword). It extends the **E4313** reserved-root set to `core`/`alloc`, recorded as a **Phase 43 rev 9** spec change — the only frozen-phase edit in this revision. Rev 4 resolves the **P50-08** open decision (string-view name, weak-companion names, initial collection set, `Hashable`/`Hasher` declarations, interior mutability, formatting and panic policy; §3.4–§3.5, §5.3–§5.8, §6.1) and closes **P50-06-R3**; it adds no frozen-phase edit and keeps the status **Partial**. Rev 5 records the completion of **I1** (§10.2): **E5004** prelude activation (the fixed prelude plus the single `Result.map_error` exemption, and the prelude-member check), **E5005** target availability (a hosted `std.*` request rejected on a freestanding target; `std.build` exempt) reusing Phase 47 **E4714**, **E5002** capability closure for `extern(C)` functions and globals and `import c` (the foreign-global half landed at rev 61; **E5003** still has no import-time-work trigger to test, so it is recorded rather than given an invented criterion) in `core`/`alloc` (`extern(native)` is not a platform binding), and package-level layer assignment in the transitive **E5001** scan. It records the cross-phase seeded compiler-type divergence (`Range`/`RangeInclusive`/`Ptr`/`NonNull` are seeded and not yet import-gated). No frozen-phase edit. Rev 6 resolves **P50-07** (§5.1–§5.4, §5.7, §5.9; Design §§14–17, 21–23, 28, 36) with the allocator/capability/OOM/`Rc`/`Arc` declarations and truth tables; it adds no frozen-phase edit and no diagnostic code, and keeps the status **Partial**.

</details>
> **Dependencies:** Phase 03, Phase 22, Phase 24, Phase 37, Phase 40, Phase 45, Phase 46, Phase 47, Phase 48, Phase 54
> **Inputs:** the `core`/`alloc`/`std` layer graph, `Result<T,E>`, `Range<T>`, `Ordering`, `Equatable`/`Comparable`/`Hashable`/`Hasher`, `Iterator<T>`, `Ptr<T>`/`NonNull<T>`, `Deref`/`DerefWrite`/`AsPtr`, `core.mem` helpers, atomics, `UniquePtr<T>`, `Rc<T>`/`Weak<T>`, `Arc<T>`/`ArcWeak<T>`, `Array<T>`/`Array<T,N>`/`Slice<T>`, owning `String`/`StringSlice`, `Map<K,V>`/`Set<T>`, the allocator/`Layout`/`AllocError` surface, and the `core.io`/`core.encoding` shared contract
> **Outputs:** normative layer/dependency/bootstrap rules, protocol and value placement, memory and owning-storage contracts, the hosted boundary, the **E50xx** diagnostic map, and the staged increment list
> **Estimated effort:** 12–20 weeks

---

## 0. Relationship to the frozen phases

Phase 50 specifies the standard-library architecture: `core` (allocation-free foundations), `alloc` (owning containers and allocator participation), and `std` (hosted/platform facilities), their dependency graph, minimal prelude, protocol surfaces, ownership, failure, and module boundaries (Design §§1–5, 29–32).

The governing principle is Design §1:

```text
The compiler provides mechanisms; the standard library builds policies.
```

A library definition does **not** become a compiler primitive merely because it is common or because the examples use familiar syntax (Design §§4, 20, 37). This specification fixes the library-visible rules; internal allocator data structures, atomic lowering, container growth, and module packaging remain implementation choices when the observable rules hold (Plan §6).

This document is the Phase 50 specification only. It consumes, and must not weaken, the frozen surfaces it references:

- **Phase 03** (`try expression else …`, `T?`, E0307/E0315/E0316/E0317) — owned by the type system.
- **Phase 24** (interfaces, receivers, method/overload/UFCS lookup; E2401–E2403, E2405, E2501–E2505, E2701–E2703, E2801, E2803; E2404/E2506/E2802 retired, see Phase 24 rev 20).
- **Phase 37** (relocation, drop, `NeedsDrop`/`FixedAddress`/`TriviallyRelocatable`; E3701–E3704).
- **Phase 40** (raw pointers, trusted/pinning operations; E4001/E4002/E4007) — retains raw-pointer authority.
- **Phase 43/45** (modules/imports do not initialize; module initialization; E43xx/E45xx).
- **Phase 46** (`@extraction_target`/`@must_handle`, required vs conditional extraction; E4603).
- **Phase 47** (async/parallel; `Atomic<T>`/atomic capability E4714 and the `ThreadTransferable`/`ThreadShareable` properties `Arc<T>` consumes).
- **Phase 48** (generic methods/extensions, activation; E4801–E4810, and the `Result.map_error` prelude exemption §5.6/§5.12).
- **Phase 54** (fixed arrays/const generics, adopted spec draft Rev 3; fixed-array layout/identity and the P54-11/C3 owning-`Array<T>` migration).

Where this document and the Design disagree, this document wins for Phase 50 rules; where this document and a frozen `docs/plans/*` phase disagree about a rule that phase owns, the frozen phase wins unless this specification records an explicit supersession (no frozen `docs/plans/*` phase is superseded at Revision 8; the P50-09 resolution does supersede the **Phase 51 Design** §2 module placement, recorded in §6.3.1). **P50-06 is resolved at Revision 2, P50-08 at Revision 4, P50-07 at Revision 6, and P50-09 at Revision 8;** with P50-09 closed, **no OPEN decision remains** — the residual sub-points (P50-06-R1…R5, P50-07-R1…R6, P50-08-R1…R9, P50-09-R1…R6) are implementation/spelling follow-ups recorded in §8.4.

---

## 1. Scope, authority, and dependencies

### 1.1 Authority

The normative source for Phase 50 semantics is this specification. Compiler structures (internal pointer/allocator representation, module packaging, container growth, atomic lowering) remain implementation choices when the rules in §2–§8 hold (Plan §6).

### 1.2 Slice map

| Slice | Section | Deliverable |
|---|---|---|
| **50-R1** | §2 | Layer graph, prohibited dependencies, bootstrap, prelude, target availability |
| **50-R2** | §3 | Values and protocols: `Result`, comparison, range, iterator |
| **50-R3** | §4 | Memory foundations: `core.mem`, `Ptr`/`NonNull`, `Deref`/`DerefWrite`/`AsPtr` |
| **50-R4** | §5 | Owning storage: allocator identity, smart pointers, `Array`, `String` |
| **50-R5** | §6 | Hosted boundary: `std` errors/panic, no import-time work, I/O contract |

### 1.3 Dependencies

| Phase | Why Phase 50 depends on it |
|---|---|
| 03 (Type System) | `try … else` required extraction, `T?`, and the E0307/E0315–E0317 surface that `Result` consumes (Design §6, §33). |
| 22 (Generics) | Monomorphized generic instances for `Result`, `Range`, `Iterator`, and container types (Design §33). |
| 24 (Interfaces/Extensions/Overloads) | The protocol, receiver, and lookup machinery for `Equatable`/`Comparable`/`Hashable`/`Iterator`/`Deref`/`AsPtr`/`Allocator` (Design §33). |
| 37 (Relocation/Drop) | Ordinary lifecycle/drop/relocation for `UniquePtr`/`Rc`/`Weak`/`Arc`/`String`/`Array` (Design §33). |
| 40 (Raw pointers/Trust) | `Ptr<T>`/`NonNull<T>` and the `trusted` raw-memory boundary; Phase 40 retains raw-pointer authority (Design §33). |
| 45 (Globals/Init) | Standard-library imports do not execute module initialization; allocator/runtime setup is never a hidden import side effect (Design §29, §33). |
| 46 (Enums/Extraction) | `@extraction_target`/`@must_handle` and `while (let …)` composition (Design §6, §9). |
| 47 (Async/Parallel) | `Atomic<T>`/atomic-capability semantics (reused **E4714**) and the derived `ThreadTransferable`/`ThreadShareable` properties that `Arc<T>` consumes (Design §§18–19, §33). |
| 48 (Generic extensions) | Named extension packs for iterator adapters and prelude/activation rules; the `Result.map_error` prelude exemption (Design §5, §9). |
| 54 (Fixed arrays/const generics) | Fixed `[T; N]` layout/identity and the P54-11/C3 owning-`Array<T>` migration boundary (Design §33). |

Phase 51 owns OS/filesystem/process APIs and proposes the `core.io`/`core.encoding` module names; those names are **fixed** by the P50-09 resolution at Revision 8 (§6.3), together with their `alloc.io`/`alloc.encoding` companions.

### 1.4 Non-goals (v1)

OS/filesystem/process APIs in `core` or `alloc`; an implicit C ABI for rich library types; compiler hardcoding for each smart pointer by name; a mandatory libc dependency; a single mandatory hidden global allocator; an allocator parameter repeated in every collection method; a mandatory `no_std` source mode; automatic activation of arbitrary extension packs by the prelude; interior-mutability cell types (`Cell`/`RefCell`-like) in `core`/`alloc`; a library formatting protocol (`Display`/`Debug`/`ToString`); and the anti-patterns Design §§29–31 reject (`core → alloc`, `core → std`, `alloc → std`, hidden allocator/OS/runtime setup on import). ABI/FFI is **not applicable as a direct representation rule**: Phase 49 must reject or explicitly project rich library types, and the Phase 53 Public ABI projection is a separate decision (Design §33, Plan §3).

### 1.5 Terms

- **Layer** — one of `core`, `alloc`, `std`. Throughout this document an arrow `A → B` means **A depends on B** (so `core → alloc` is the forbidden edge); the **allowed** layer build order is written `core ← alloc ← std` (alloc depends on core; std depends on alloc/core).
- **Prelude** — the deliberately small set of declarations implicitly visible in every module (Design §5).
- **Extension pack** — an optional named extension activated by explicit import under Phase 48.
- **Owning storage** — a value that owns heap storage and has a drop obligation (`UniquePtr`, `Rc`, `Arc`, `Array<T>`, `String`).
- **Freestanding** — a program or target that depends only on `core` (Design §31). `hosted` may use `alloc`/`std`.

---

## 2. Layer graph and bootstrap (50-R1)

### 2.1 Layer membership

<a id="P50.2.1.2"></a>

```text
core   — allocation-free foundations: Result, Ordering, Equatable, Comparable,
         Hashable, Hasher, DefaultHasher, Iterator, Range, Ptr, NonNull,
         Deref/DerefWrite/AsPtr, core.mem, slice helpers, numeric helpers,
         fundamental atomics, metadata helpers, core.io, core.encoding,
         the iterator-adapter pack (core.iter_adapters)
alloc  — abstractions requiring allocation: Allocator, Layout, AllocError,
         UniquePtr, Rc/Weak, Arc/ArcWeak, Array<T>, String, StringSlice,
         Map<K,V>/Set<T>/Deque<T>, collections, alloc.io, alloc.encoding
std    — hosted/platform: fs, env, process, time, sync, thread, net (the
         byte-I/O and codec protocols are owned by core.io/core.encoding and
         alloc.io/alloc.encoding; std may re-export them as a convenience)
```

<a id="P50.2.1.1"></a>
<a id="P50.2.1.3"></a>

Exact module packaging is implementation-defined, but the **layer assignment of every declaration is normative**: a declaration that requires heap allocation, allocator participation, OS services, host threads, or libc belongs to `alloc` or `std`, never to `core` (Design §§2–3). A package **declares** its layer with the optional `package.tn.json` `layer` key (Phase 44 rev 12: `"core"`/`"alloc"`/`"std"`, validated as metadata, **E4401** for an unknown value); the declared value is the package's assignment, and the name-derived convention (a package named `core`/`alloc`/`std`, or a module under a reserved root) is the fallback when the key is absent. The non-owning validated UTF-8 view is placed with `String` in the `alloc` string module (Design §32) even though it performs no allocation itself; its exact name is **`StringSlice`** (§5.6, P50-08). The byte-I/O protocols are allocation-free and live in `core.io`; the owned-buffer/allocating I/O surface lives in `alloc.io` (P50-09, §6.3).

### 2.2 Normative dependency graph

```text
compiler primitives
        ↓
      core
        ↓
      alloc
        ↓
      std
```

Forbidden (direct or transitive):

```text
core  → alloc
core  → std
alloc → std
```

<a id="P50.2.2.1"></a>
<a id="P50.2.2.2"></a>

A `core` unit that reaches `alloc`/`std`, or an `alloc` unit that reaches `std`, violates 50-R1 and is rejected before codegen (**E5001**). A dependency is judged by the **module/package graph**, not by an incidental symbol spelling; packaging that hides a reverse edge does not legalize it.

### 2.3 No hidden libc/OS/heap dependency in `core`

<a id="P50.2.3.2"></a>
<a id="P50.2.3.3"></a>

`core` must not require heap allocation, libc (`malloc`/`free`), POSIX/Windows APIs, host filesystem/env/threads/network, or hidden runtime initialization (Design §§2, 30; Plan §6). Likewise, `alloc` does not inherently mean libc allocation; custom and freestanding allocators are first-class (Design §§22, 30).

<a id="P50.2.3.1"></a>

A claimed `core` that links OS/libc transitively violates 50-R1 regardless of packaging (Plan §6). Such a reachable requirement is **E5002**. `std` facilities that need OS services stay in `std`; requesting a `std` capability from a `core`/`alloc` unit is an **E5001**/`E5002` edge, never a silent fallback.

### 2.4 Imports cause no runtime initialization

<a id="P50.2.4.1"></a>

Importing a `core`, `alloc`, or `std` module must not itself execute arbitrary hidden runtime initialization (Design §§29, 31; Plan §2). Platform/runtime bootstrap stays explicit in the runtime/build model; allocator/runtime setup is never hidden in import side effects.

This **preserves Phase 43/45** ("imports do not initialize"; module initialization is explicit, not import-triggered). A standard-library import that would require or perform hidden initialization is **E5003**, which is **reserved**: no import performs initialization by construction (Phase 43/45), so there is no checkable criterion and no emitter. Phase 50 defines no import-time work of its own.

### 2.5 Prelude membership and activation (P50-06, resolved)

The prelude is **deliberately small** and **fixed** (Design §§5, 35.6–7). The exact member set is:

<a id="P50.2.5.1"></a>
<a id="P50.2.5.2"></a>
<a id="P50.2.5.3"></a>
<a id="P50.2.5.4"></a>

```text
Prelude-active (implicitly visible in every module, independent of imports):

    Result<T,E>      (core.result)
    Ordering         (core.cmp)
    Iterator<T>      (core.iter)

Always-importable but NOT prelude-active (nameable only after an explicit
import of the owning module; recorded divergence: `Range*`, `Ptr<T>`, `NonNull<T>`,
`Slice<T>`, `usize` and `isize` are compiler-known and nameable without an import,
see `CROSS_PHASE_COMPILER_TYPES` in `resolve/src/prelude.rs`):

    core.cmp     Equatable, Comparable
    core.hash    Hashable, Hasher, DefaultHasher
    core.range   Range<T>, RangeInclusive<T>, RangeFrom<T>, RangeTo<T>,
                 RangeToInclusive<T>, RangeFull
    core.ptr     Ptr<T>, NonNull<T>
    core.ops     Deref<T>, DerefWrite<T>, AsPtr<T>
    core.mem     size_of, align_of, swap, replace
    core.atomic  Atomic<T>, AtomicOrdering
    core.io      Reader<E>, Writer<E>, ReadAt<E>, WriteAt<E>, Flush<E>,
                 ByteLimit, IoError, the completion algorithms, default
                 vectored methods
    core.encoding DecodeCodec<E,D>, EncodeCodec<E,D>, DecodeStep, EncodeStep,
                 DecodeStatus, EncodeStatus, Bytes, Utf8Text, DecodeError,
                 EncodeError
    alloc.*      Allocator, ThreadSafeAllocator, DefaultAllocator, Layout,
                 AllocError, UniquePtr<T>, Rc<T>, Weak<T>, Arc<T>, ArcWeak<T>,
                 Array<T>, String, StringSlice, Map<K,V>, Set<T>,
                 alloc.io (IoBuffer/IoBufferMut/IoWriteRegion, owned-buffer
                 completion, BufReader/BufWriter, read_to_end, copy_to),
                 alloc.encoding (Decoder/Encoder, codec adapters)
    std.*        fs, env, process, time, sync, thread, net

The single documented prelude exemption:

    Result.map_error<E2>   the one Phase 48 extension active in every module
```

- **Rationale for the three members.** `Result` and `Ordering` are the Design §5 strong candidates. `Iterator<T>` is the fundamental interface a language protocol (`for...of` and the `while (let …)` conditional-extraction loop, Phase 24 §5.6 / Design §9) exposes to source; making callers import it to write the protocol would make a language protocol conditionally nameable. Its exact source name/signature relative to frozen Phase 24's built-in `IterProtocol` is reconciled in **P50-06-R5** (§8.4); the signature is P50-03's `next(write self) -> T?`. `Equatable`/`Comparable`/hashing and the pointer/deref protocols are **not** required by a language operator (no operator overloading, §3.2), so they stay always-importable.
- Primitive types are **not** imported through the prelude: `T?`/`none` and the scalar types are compiler-known (Design §5). `Result` is recognized through Phase 46's `@extraction_target`/`@must_handle`, **not** by the spelling `Result` (Design §6).
- The required standard-library `Result.map_error<E2>` extension is the **single documented prelude exemption** from Phase 48's module-scoped active set (Phase 48 §5.6/§5.12, §12 item 16); it is active in every module and adds no user-visible lookup rule.
- The prelude must **not** implicitly inject `Map`, `Set`, filesystem, formatting, networking, large algorithm packages, or optional extension packs, and must not bypass Phase 48 activation rules (Design §5).

<a id="P50.2.5.5"></a>

**Activation mechanism.** Prelude members are resolved in every module before and independently of imports, as the existing `Result`/`none` builtins are. Any other declaration is nameable only after an explicit `import` of its module; importing a module contributes its exported declarations to name lookup and **does not** activate extensions of a type declared by another module (Phase 48 §5.6 rev 15). An extension participates in receiver-dot lookup when it is locally declared, explicitly imported by name (aliases and group items preserve identity), or declared by the module that declares its **receiver type** while that module is reached by an import — the type's own methods therefore need no separate import. Importing only a module that **re-exports** the type does not activate its pack; the consumer imports the re-exported name or the pack's module (Phase 48 §5.6 P48.5.6.e). Wildcard imports remain unsupported (Phase 43). The `Result.map_error` exemption is not part of `ActiveExtensions(ModuleId)`.

<a id="P50.2.5.6"></a>

An implicit activation of a non-prelude member, of a **foreign** extension pack (one whose declaring module is not its receiver type's), or a prelude member beyond the fixed set, is **E5004**. A pack declared by its receiver type's own module is not an implicit activation: the import of that module activates it (Phase 48 §5.6 rev 15).

### 2.6 Target availability

<a id="P50.2.6.1"></a>
<a id="P50.2.6.2"></a>

Fundamental atomics belong to `core` (Design §18) and their availability is **target-dependent**. If a target lacks a required atomic width or operation, the compiler/library must diagnose the capability absence rather than silently lowering to an unrelated synchronization mechanism (Design §18). That condition is owned by **frozen Phase 47** as **E4714** (`Atomic<T>` unsupported size/alignment/representation on target) and is **reused**, not redefined (see §7). Likewise, a `std` module or API not provided for the selected target has a defined rejection, never a hidden `core` dependency (Plan §4); that is **E5005** with the module/API/target as the subject.

<a id="P50.2.6.3"></a>

`core` remains usable in freestanding/embedded/kernel/custom-runtime/restricted/WASM-like environments (Design §3). A future build/runtime profile may distinguish freestanding from hosted without changing ordinary source semantics (Design §31); no `no_std`-style source annotation is required to disable dependencies that were never used.

### 2.7 Prohibited-dependency summary

| Prohibited | Rule | Diagnostic |
|---|---|---|
| `core → alloc`, `core → std`, `alloc → std` | 50-R1 edges | E5001 |
| `core`/`alloc` requires libc/OS/heap/platform facility outside its layer | 50-R1 capability closure | E5002 |
| Library import causes hidden runtime initialization | 50-R1 / Phase 43/45 | E5003 |
| Prelude implicitly activates a non-prelude member or extension pack, or exposes a prelude member beyond the fixed set | 50-R1 / Phase 48 | E5004 |
| Target lacks a requested `std` module/API | 50-R1 target availability | E5005 |
| Target lacks a required `core` atomic width/operation | Phase 47 capability check (**reused**) | E4714 |

---

## 3. Values and protocols (50-R2)

Phase 50 **reuses** the frozen Phase 03/46/48 surfaces and does not redefine them. The determined parts are fixed here; syntax blocked by P50-08 is marked provisional (P50-06 is resolved at rev 2).

### 3.1 `Result<T,E>`

<a id="P50.3.1.1"></a>

`Result<T,E>` is specified here as the enum below and uses the frozen Phase 46 mechanisms (Design §6). **Recorded divergence (rev 90):** in this compiler `Result` is a compiler-known type with built-in extraction (Phase 46 rev 22), seeded in the prelude by name, not a library declaration; the observable surface is the one below:

```tn
export enum Result<T, E> {
    @extraction_target
    Ok(T),

    @must_handle
    Err(E),
}
```

- The compiler knows `@extraction_target`/`@must_handle`, **not** the name `Result` (Design §6).

<a id="P50.3.1.2"></a>

- Required extraction uses the frozen Phase 03 surface `try expression else …` (`else return`, `else (let error)`, fallback), with E0307 (extraction on a non-`Result`/`T?` type), E0315 (missing `else`), E0316 (`else (let error)` on `T?`), and E0317 (incompatible `else return` residual type; suggests explicit `Result.map_error`) (Phase 03 §5.4, §7).

<a id="P50.3.1.3"></a>

- Conditional extraction (`if (let …)` / `while (let …)` / `match`) remains Phase 46; a conditional extraction that may reject with a `@must_handle` variant requires an explicit rejection path (**E4603**).

<a id="P50.3.1.4"></a>

- Native optional remains `T?`/`none` and is **not** redefined as a library enum (Design §§6, 35.9).
- Error composition uses the required `Result.map_error<E2>` generic extension (Phase 48 §5.12); Phase 50 does not add a second error-conversion mechanism.

<a id="P50.3.1.5"></a>

Equality/ordering/hash on `Result` follow the ordinary protocols (§3.2) when their bounds are satisfied. **Recorded divergence (rev 90):** v1 provides no `Equatable`/`Hashable` conformance for `Result` (nor a blanket derive); that is the deferral P50-08-R9, so `==` and hashing on a `Result` are not available yet.

### 3.2 Comparison and equality protocols (P50-06, resolved)

<a id="P50.3.2.1"></a>

Exact declarations (Design §7):

```tn
export enum Ordering { Less, Equal, Greater }

export interface Equatable {
    function equals(read self, read other: Self) -> bool
}

export interface Comparable {
    function compare(read self, read other: Self) -> Ordering
}
```

<a id="P50.3.2.2"></a>

- `Ordering` is **prelude-active** (§2.5). `Equatable`/`Comparable` are always-importable from `core.cmp`, not prelude-active.

<a id="P50.3.2.3"></a>
<a id="P50.3.2.5"></a>

- Conformance is nominal and explicit via Phase 24 `implements`; there is no structural/reflexive implementation. `equals`/`compare` are ordinary interface methods resolved by Phase 24's method-call tiers with receiver access `read`; a call-site receiver access weaker than `read` is impossible, and a tie across distinct active candidates is **E4805** (ambiguous extension method), never a silent pick (Phase 24 §5.3).

<a id="P50.3.2.4"></a>

- **No operator overloading, except comparison (rev 100).** The arithmetic (`+`/`-`/`*`/`/`/`%`), bitwise/shift (`&`/`|`/`^`/`<<`/`>>`) and unary `~` operators keep their built-in meaning only on the types the language defines them for — the primitive scalars, `string`, and the built-in `vec`/`mat`/`simd`/`mask` kinds — and define **no** user-type dispatch: a struct, class, interface or enum operand is a type error (**E0301**). The comparison operators are the exception, decided by S18: `==` and `!=` on a type that conforms to `core.cmp.Equatable` call its `equals` method (`a == b` is `a.equals(b)`; `a != b` negates it) at Phase 24's ordinary method tier, static for a concrete receiver. A user type that does **not** conform keeps **E0301** — including one whose `equals` comes from an `extension`, because conformance is what the rule keys on — and both operands must have the same type (no implicit conversion). The protocol is recognized by owning module path (`core.cmp`, like `Drop` in `core.ops`), so a user interface named `Equatable` carries no operator meaning, and a single-file compilation has no protocol. The ordering operators (`<`/`<=`/`>`/`>=`) dispatch the same way (rev 101): the operand type must conform to `core.cmp.Comparable`, `compare` is called once and its `Ordering` tag is tested (`<` = `Less`, `>` = `Greater`, `<=` = `!Greater`, `>=` = `!Less`), and a non-conforming type — or a `compare` returning something other than a three-variant `Ordering` — keeps **E0301**. `==`/`!=` still require `Equatable`; `Comparable` alone does not make a type equal-comparable.
- **Hashing (P50-08; closes P50-06-R3).** The exact `Hashable`/`Hasher` declarations are fixed in §3.5. The invariants fixed at rev 2 hold: (a) `Hashable` must **not** choose one global hash algorithm — a value contributes to an external `Hasher` sink; (b) `a.equals(b) ⇒ hash(a) == hash(b)`, so `Hashable` requires `Equatable`; (c) hashing performs no allocation in `core`. `Hashable`/`Hasher`/`DefaultHasher` belong to `core.hash` and are always-importable, not prelude-active (§2.5); they remain expressible under the frozen Phase 24/27/48 boundaries (§3.5).

### 3.3 Range family and construction sugar (P50-06, resolved)

<a id="P50.3.3.1"></a>

`Range` is a `core.range` library family; the construction syntax is compiler sugar (Design §8):

```tn
export struct Range<T>            { start: T, end: T }
export struct RangeInclusive<T>   { start: T, end: T }
export struct RangeFrom<T>        { start: T }
export struct RangeTo<T>          { end: T }
export struct RangeToInclusive<T> { end: T }
export struct RangeFull           { }
```

Construction sugar. Phase 01 §3.3 enumerates five forms (`a..b`, `a..=b`, `..b`, `a..`, `..`) and does **not** list the leading-inclusive `..=end`; the parser accepts `..=end` (leading `..=`, `crates/parser/src/expr.rs`) and the `docs/design/README.md` "open-ended ranges" row records all open forms as **adopted (resolved)**, so `..=end` is included here and the Phase 01 §3.3 enumeration gap is noted (a Phase 01 docnits item, not a rule change):

<a id="P50.3.3.2"></a>

| Sugar | Constructs |
|---|---|
| `start..end` | `Range<T>{ start, end }` |
| `start..=end` | `RangeInclusive<T>{ start, end }` |
| `start..` | `RangeFrom<T>{ start }` |
| `..end` | `RangeTo<T>{ end }` |
| `..=end` | `RangeToInclusive<T>{ end }` |
| `..` | `RangeFull{}` |

`syntax sugar → compiler; range behavior → library` (Design §8). The sugar performs **no arithmetic**: endpoints are ordinary values built by ordinary construction, so endpoint-expression overflow is the enclosing arithmetic's behavior and is never a range-library concern.

**Endpoint/overflow semantics (Plan §4 boundary probe).**

<a id="P50.3.3.3"></a>

- `Range<T>` and `RangeInclusive<T>` are fully bounded. Iteration is defined for integer element types through the built-in `for` lowering (Phase 13/24). `Range<T>` yields `start, start+1, …, end-1`; it is **empty** when `start >= end` and never increments when already `>= end`.

<a id="P50.3.3.4"></a>

- `RangeInclusive<T>` yields `start, …, end`. Termination is by an explicit **exhaustion state**, never by evaluating `end + 1`, so an endpoint at the element type's maximum is reachable without overflow.

<a id="P50.3.3.5"></a>

- `RangeFrom<T>` is iterable and terminates at the element type's domain maximum by yielding `none`; a successor step that would leave the domain yields `none`, never a silent wraparound.

<a id="P50.3.3.6"></a>
<a id="P50.3.3.7"></a>

- `RangeTo<T>`, `RangeToInclusive<T>`, and `RangeFull` are **bound descriptors** used for index/slice bounds. They are **not iterable on their own**; a `for` over one is a violation of the iteration protocol (owner Phase 24 **E2401**), never an implicit start.
- An out-of-range or overflowing endpoint is therefore always a defined result (empty/finite/unbounded iteration or a bound descriptor), never silent wraparound.

<a id="P50.3.3.9"></a>

- **Non-integer range iteration** requires a successor/step contract and is **deferred** (P50-06-R4); v1 range iteration is over integer primitives via the built-in lowering.

<a id="P50.3.3.8"></a>

The current compiler builtin kinds (`TyKind::Range`, `RangeFrom`, `RangeTo`, `RangeFull`) are a bootstrap representation; migrating the family onto these library structs is I2 implementation work (P50-10 freedom), not a source-visible rule change.

### 3.4 `Iterator<T>`

<a id="P50.3.4.1"></a>

The fundamental protocol is (Design §9):

```tn
export interface Iterator<T> {
    function next(write self) -> T?
}
```

- The receiver is `write self`; each `next` may mutate cursor state.

<a id="P50.3.4.5"></a>

- `Iterator<T>` is **prelude-active** (P50-06, §2.5), because it is the interface a language protocol (`for...of`, `while (let …)`) exposes to source. The name/signature reconciliation with frozen Phase 24's built-in `IterProtocol` (`next(read|write self) -> Optional<E>`, Phase 24 §3/§5.6) is carried as **P50-06-R5** (§8.4); this spec keeps the P50-03 spelling `next(write self) -> T?`.

<a id="P50.3.4.2"></a>

- `next` composes with Phase 46 conditional extraction: `while (let value = iterator.next()) { process(value) }` (Design §9).
- Evaluation order, termination (returning `none` ends iteration), and receiver access are fixed by the protocol; an iterator that yields after termination is a library-contract violation (Plan §3).

<a id="P50.3.4.3"></a>

- Adapters (`map`, `filter`, `fold`, `enumerate`, `take`, `skip`) are a **named generic extension pack** from Phase 48, activated explicitly as `import core.iter_adapters.IteratorMethods` (Design §9). They are not part of the fundamental protocol (the exact pack is fixed in the paragraph below).

<a id="P50.3.4.4"></a>

The named iterator-adapter extension pack is **`core.iter_adapters.IteratorMethods`**, activated by an explicit named-extension import (Phase 48); its v1 member set is `map`, `filter`, `fold`, `enumerate`, `take`, `skip` (Design §9). Adapters are **not** part of the fundamental `Iterator<T>` protocol and are **not** prelude-active; the pack's module (`core.iter_adapters`) is not the module that declares `Iterator<T>` (`core.iter`), so importing `core.iter` does not activate them — the pack is foreign to its receiver and **E5004** applies (Phase 48 §5.6 rev 15). The pack name and member set are fixed here (P50-08); exact adapter signatures are Phase 48/I2 work. `Slice<T>` remains non-owning (Design §35.23); a mutation surface for borrowed views stays subject to the range/iterator decisions.

> _Estado de implementação: ver [status](../status/phase-50.md#7-movido-da-spec)._



---

### 3.5 Hash protocol: `Hashable` and `Hasher` (P50-08; closes P50-06-R3)

<a id="P50.3.5.1"></a>

Exact declarations (Design §7; the shape invariants fixed at rev 2 are preserved):

```tn
export interface Hashable extends Equatable {
    function hash(read self, write hasher: Hasher) -> void
}

export interface Hasher {
    function write_bool(write self, value: bool) -> void
    function write_i8(write self, value: i8) -> void
    function write_i16(write self, value: i16) -> void
    function write_i32(write self, value: i32) -> void
    function write_i64(write self, value: i64) -> void
    function write_isize(write self, value: isize) -> void
    function write_u8(write self, value: u8) -> void
    function write_u16(write self, value: u16) -> void
    function write_u32(write self, value: u32) -> void
    function write_u64(write self, value: u64) -> void
    function write_usize(write self, value: usize) -> void
    function write_f32(write self, value: f32) -> void
    function write_f64(write self, value: f64) -> void
    function write_bytes(write self, bytes: Slice<u8>) -> void
    function finish(read self) -> u64
}

export struct DefaultHasher {
    // implementation-private accumulator
}

DefaultHasher implements Hasher {
    // write_* update the accumulator; finish returns the hash value
}

// v1 construction:
DefaultHasher.new() -> DefaultHasher
```

- **Placement.** `Hashable`, `Hasher`, and `DefaultHasher` belong to `core.hash` and are always-importable, **not** prelude-active (§2.5). The concrete `DefaultHasher` performs no allocation and is the v1 hasher used by `Map`/`Set` by default.

<a id="P50.3.5.2"></a>
<a id="P50.3.5.3"></a>

- **Conformance and the hash law.** `Hashable extends Equatable` flattens the `Equatable` contract (Phase 24 §5.1), so an `implements Hashable` block must supply the flattened `equals` alongside `hash`; a missing method is **E2501** (Phase 24, required interface method not implemented). **Adopted Phase 50 rule:** `implements Hashable` establishes conformance to `Hashable` *and*, through contract flattening, to its superinterface `Equatable`, so a `T: Equatable` bound is satisfied by a `Hashable` implementer (one block; `implements Equatable, Hashable` is also accepted). The law `a.equals(b) ⇒ hash(a) == hash(b)` is a library contract; the *type* obligation (`equals` present + `Equatable` conformance) is enforced by conformance (E2501), the *law* is unchecked — a contract violation is not a diagnostic. If the Phase 24 owner prefers explicit separate `implements Equatable` blocks, that is a Phase 24 clarification recorded as **P50-08-R7**.
- **No global algorithm.** `Hashable` selects no algorithm; a value contributes to the caller-supplied `Hasher` sink. `DefaultHasher` is a policy, not part of the protocol, so the protocol is algorithm-agnostic.
- **No allocation in `core`.** `hash`/`Hasher` operations allocate nothing; `write_bytes` takes a non-owning `Slice<u8>`.

<a id="P50.3.2.6"></a>

- **Object safety (Phase 27 §5.2).** `Hasher` is **object-safe** (no generic methods, no `move self`, no `Self`-typed parameters) and is used as a dynamic interface value in `write hasher: Hasher`. `Hashable`/`Equatable` are **not** object-safe because `equals(read self, read other: Self)` has a `Self`-typed parameter; they are usable as static generic bounds only, never as dynamic interface values (**E2506** at value formation).

<a id="P50.3.5.4"></a>

- **Bound calls (Phase 48 §5.10).** `hash` declares no method generics, so a call `value.hash(hasher)` through a `T: Hashable` static bound is an ordinary interface-method call through a bound and is **not** the **E4810** case (which is a *generic* interface method called through a bound).

<a id="P50.3.5.9"></a>

- **`DefaultHasher`.** The concrete v1 `Hasher`: `DefaultHasher implements Hasher`, constructed with `DefaultHasher.new() -> DefaultHasher` (associated constructor; the concrete associated-function spelling is Phase 24/I2 work). Deterministic and **seedless** in v1 (no randomized per-process seed); the concrete algorithm is implementation-defined (P50-10 freedom) and hash values are **not** a stable ABI and must not be persisted. A HashDoS-resistant randomized seed is deferred (**P50-08-R1**).

<a id="P50.3.5.8"></a>
<a id="P50.5.6.5"></a>

- **v1 implementer set.** `Equatable`/`Hashable` are implemented for the primitive scalar kinds (`bool`, `char`, `i8..i64`, `u8..u64`, `isize`/`usize`, `f32`/`f64`), `String`, `StringSlice`, and the fixed `[T; N]`/`Slice<T>` when `T: Hashable`; user types conform by explicit `implements`. Structural/derived (blanket) conformance for user structs/enums and for `Result`/`T?` is **not** automatic in v1 (no structural/reflexive implementation, §3.2) and is deferred (recorded with the collection/derive work; §8.3).

<a id="P50.3.5.5"></a>
<a id="P50.3.5.6"></a>

- **Float ordering (rev 91, A50-values-protocols-05).** `Comparable for f32`/`f64` is a **total order**: a NaN is ordered after every number (infinity included) and equal to another NaN. `equals` stays IEEE (`NaN != NaN`), so the law `compare == Equal ⇒ equals` holds for non-NaN values only; the NaN exception is deliberate and is what keeps `compare` transitive for sorting and ordered containers.
- **Float hashing law.** Primitive `f32`/`f64` `equals` is IEEE equality, so `-0.0 == 0.0` but `NaN != NaN`. To keep `equals ⇒ hash` for signed zero, the standard `Hashable for f32`/`f64` canonicalizes `-0.0` to `0.0` (both hash to the same value); `NaN` hashes to a deterministic canonical pattern but, being unequal to itself, is not a usable `Map`/`Set` key (a defined outcome, §9.3). A custom-hasher escape for a different float policy is P50-08-R2.

<a id="P50.3.5.10"></a>

- **Custom hashers.** A `Map`/`Set` configured with a caller-supplied `Hasher` is deferred (**P50-08-R2**); v1 containers use `DefaultHasher`.

### 3.6 `core.testing` (rev 109)

<a id="P50.3.6"></a>
**Status: `assert`, `assert_eq` and `assert_no_leak` implemented (2026-11-20); the `expect_abort` marker is not.** The limits of Phase 03 section 5.13 apply, and `assert_no_leak` is checked at **run time** (the call aborts with a `typednative: assert_no_leak needs the no-GC mode` line in a collecting build) instead of by E2006 at the call, because a library function cannot read the compilation mode. `core.testing` is a `core` module of compiler-known functions,
imported explicitly (`import core.testing.{assert, assert_eq}`); none of its names is a prelude name, so the prelude and
its `DefId`s are unchanged and a user declaration of the same name does not collide.

1. `assert` and `assert_eq` (typing and failure output: Phase 03 §5.13) are usable in any function.
2. `assert_no_leak(f: function(): void)` snapshots the allocation counters (Phase 18 §14), runs `f`, releases `f`'s
   locals and compares allocations with frees for the default allocator; a mismatch writes the counts to stderr and
   terminates through Phase 53 §2.9. It does not run a collection and does not inspect collector blocks. It exists
   **only in the no-GC mode** (Phase 20 §13) and is E2006 in a collecting build. If `f` aborts, the comparison is
   never reached and the abort is what the test observes.
3. `expect_abort(message)` is a marker, not a function (Phase 32 §5.7), recognized by this module path.
4. No `Display`, `Debug` or `ToString` protocol is introduced; P50-08-R6 stays deferred. A leak report names counts, not
   allocation sites.

---

## 4. Memory foundations (50-R3)

### 4.1 `core.mem`

<a id="P50.4.1.1"></a>

Ordinary helpers (Design §10):

```text
size_of<T>()
align_of<T>()
swap()
replace()
```

**Recorded divergence (rev 90):** `size_of<T>()` and `align_of<T>()` are compiler intrinsics nameable in every module (and `core.mem.size_of` does not exist); `core.mem` exports `swap` and `replace`. The list in §2.5 keeps `size_of`/`align_of` under `core.mem` as their conceptual owner.

<a id="P50.4.1.2"></a>

Their exact signatures and move/drop behavior are **frozen (rev 19)**:

```tn
export function swap<T>(write a: T, write b: T): void where T.Movable
export function replace<T>(write dest: T, move value: T): T where T.Movable
```

<a id="P50.4.1.3"></a>

Both move values through ordinary places (never raw bytes): `swap` exchanges the
two places' values and drops nothing, while `replace` stores `value` into `dest`
and returns the previous value, transferring its drop obligation to the caller;
each value's drop glue runs exactly once (Phase 37 move state). The
`where T.Movable` bound rejects an instantiation whose `T` is `@fixed_address`
(**E4201**), so `FixedAddress` cannot be bypassed; no `trusted` boundary is
required.

<a id="P50.4.1.4"></a>

Lifecycle-sensitive helpers (`forget`, `raw_copy`, `raw_move`, uninitialized access; **rev 90:** `forget` does not exist yet, `raw_copy`/`raw_move` are the Phase 40 type-receiver operations `T.raw_copy`/`T.raw_move`) **must** integrate with the existing `trusted` model (Phase 40) and may not bypass `NeedsDrop`, `FixedAddress`, initialization state, or move state (Phase 37/40). Phase 50 preserves:

```text
semantic copy ≠ raw byte copy
```

<a id="P50.4.1.5"></a>

(Design §10, §35.5). A `raw_copy` that duplicates an owning value without neutralizing the source is a double-ownership error and is **E4005** (Phase 40, a trusted operation that violates a known invariant); Phase 37's **E3702** is declared but has no emitter; a raw operation outside a `trusted` boundary reuses Phase 40's **E4001/E4002**.

### 4.1.1 `core.mem.black_box` (rev 109)

<a id="P50.4.1b"></a>
**Status: `core.mem.black_box` implemented (2026-11-20)** as a library function whose value goes through a slot whose address reaches the opaque runtime call `tn_black_box` (a never-inlined empty asm that clobbers memory); fixture `tests/time/black_box_identity.tn`. The frozen C backend was not exercised.

`black_box<T>(value: T): T` is a compiler-known identity barrier of `core.mem` (not a prelude name). It returns its
argument; the compiler must not assume the value's computation is dead, must not constant-fold across the barrier and
must not remove the call. The mechanism is implementation-defined (an opaque barrier in the LLVM backend); a plain
identity does not preserve the contract, so the frozen C backend refuses the call with **E9003**. `black_box` is not
test-only, does not allocate and does not change ownership (a by-value `T` is moved through it by the ordinary
parameter rule). It is the building block of `bench` (Phase 51 §2.9).

### 4.1.2 `core.mem.alloc_count` and `core.mem.free_count` (rev 110)

<a id="P50.4.1c"></a>
**Status: implemented (2026-11-20).** `alloc_count(): u64` and `free_count(): u64` return the monotonic counters of the
Phase 18 section 14 allocation runtime. They count calls of the default allocation path, not bytes. In the collecting
runtime `alloc_count` is allocation **churn** and `free_count` stays zero, because `tn_dealloc` is a no-op; under the
no-GC mode `alloc_count() - free_count()` is the number of live default-path blocks. A program that names either
function (or `assert_no_leak`, `bench(`) is linked with the counting runtime; any other program pays nothing. They are
not prelude names. Fixtures: `tests/time/alloc_counters.tn`, `tests/no_gc/alloc_counters_pair.tn`.

### 4.2 `Ptr<T>` and `NonNull<T>`

<a id="P50.4.2.1"></a>

Foundational pointer types (Design §11):

```text
Ptr<T>
NonNull<T>
```

`Ptr<T>` is a raw address carrier and implies **none** of: ownership, non-nullness, valid lifetime, alignment, initialized pointee, exclusive access, thread safety (Design §11, §35.11). `NonNull<T>` adds **only** the non-null invariant and still implies no ownership (Design §11).

<a id="P50.4.2.2"></a>
<a id="P50.4.2.4"></a>

Ordinary operations: `is_null`, `cast<U>`, address inspection, and comparison where valid. Raw read/write, unchecked pointer access, and raw-to-safe construction remain `trusted` where Phase 40 requires it (Design §11). **Phase 40 retains raw-pointer authority**; Phase 50 introduces no parallel unsafe mechanism (Design §33). `read`/`write`/`move` on a pointer binding describe access to the pointer value and do not map to pointee qualifiers (Phase 49 §4.3).

<a id="P50.4.2.3"></a>

`Ptr<T>.cast<U>` is the ordinary re-typing follow-up **P50-I3-R1**. It must
preserve the address and must not establish non-nullness, alignment, lifetime,
initialization, ownership, or dereference authority. Phase 40's trusted
`Ptr<U>.from_ptr(p)` already exists; the two operations have different audit
boundaries.

**Landed (rev 18).** `p.cast<U>()` is an **ordinary** operation: it needs no
`trusted` boundary of its own and establishes no new authority —
`Ptr<T>.cast<U>` yields `Ptr<U>`, and `NonNull<T>.cast<U>` yields `NonNull<U>`
(the non-null invariant is preserved, never created). The parser reads the
callee as a type receiver (`<` after a dotted path is ambiguous), so resolution
records the receiver binding and the call is checked and lowered as a method
call with explicit type arguments. **Scope: a binding receiver and a field-path receiver (rev 59).** `self.ptr.cast<U>()` is accepted: the segments between the base binding and the member are resolved as field projections on the preceding type (with the enclosing substitution applied), recorded for the call node, and re-applied by the lowering, so the address read is the projected place's, not the base binding's (`tests/trusted/ptr_cast_field_path.tn`; both backends). The remaining trigger of P50-I3-R1 is closed.

### 4.3 Dereference and destructor protocols (P50-06, resolved)

<a id="P50.4.3.1"></a>

The semantic contract: **each implementer determines exactly one deref target**. Normative v1 spelling (Design §13; expressible under frozen Phase 24, where associated types are out of scope), using an interface type parameter:

```tn
export interface Deref<T> {
    function deref(read self) -> read T
}

export interface DerefWrite<T> extends Deref<T> {
    function deref_write(write self) -> write T
}

export interface AsPtr<T> {
    function as_ptr(read self) -> Ptr<T>
}
```

The Phase 50 I4 **destructor protocol** (rev 23, **P50-07-R4**) is the library-side whole-object destructor (design §11), also in `core.ops`:

```tn
export interface Drop {
    function drop(read self): void
}
```

<a id="P50.4.3.3"></a>

- **Conformance is compiler-known.** The protocol is recognized by its owning **module** (`core.ops`), not by its name, so a user interface named `Drop` has no compiler semantics. A type that implements it is `NeedsDrop` and **not** `Copyable` (the design shape `Copyable = false, NeedsDrop = true`); a language copy of such a value is refused by the ordinary move rules, and a `move` transfers the drop obligation.
- **Whole-object destructor.** Its `drop` method is the drop glue of the type: it runs exactly once per owned value, before the field drops of the type (a destructor may assume its fields intact). The body is ordinary library code; it is the intended place for `trusted` in-place teardown of raw state — a `UniquePtr` reconstructs its capability, calls `deallocate`, and drops its pointee with `T.drop_range` at the address it owns.
- **Explicit destruction is a trusted boundary (rev114).** An explicit call to the canonical
  `core.ops.Drop.drop` slot, including generic/interface dispatch, or to a compiler-recognized
  concrete destructor method requires `trusted` code; ordinary calls are E4009. Such a call
  does not consume the owner or cancel its automatic destruction obligation. Trusted callers
  are responsible for preserving exactly-once release. Compiler-generated destruction does
  not require a source-level trusted context. A user-defined interface merely named Drop
  remains an ordinary interface. This rule changes neither receiver ABI nor generated glue.
- The required **Drop** slot is `read self`, not `move self`: generated destruction must retain
  the object for its field drops. The compiler passes the value (or, for a by-reference receiver,
  its address). This does not prohibit consuming slots in other statically dispatched protocols
  (Phase24; Phase51 `Transport.close(move self)`); no interface-value ABI is introduced here.

<a id="P50.4.3.2"></a>

- **Target uniqueness (Phase 50 rule).** At most **one** `Deref<T>` implementation per receiver type across all `T`; a second target is a conflicting implementation (owner Phase 24 **E2403**), so target inference is unique and the protocol behaves like an associated type without requiring one.
- `Deref<T>`/`DerefWrite<T>`/`AsPtr<T>` are always-importable from `core.ops`, **not prelude-active** (§2.5). Dispatch is Phase 24 static UFCS method lookup with the declared receiver access (`read` for `deref`/`as_ptr`, `write` for `deref_write`).
- `Deref` gives read access to the target; `DerefWrite` gives write access.
- The `-> read T`/`-> write T` **reference return types** are implemented as a
  **return-access intent** (**Phase 41 rev 8**): a function or method signature may
  qualify its return type (`function deref(read self): read T`, the §4.3 spelling
  written with the source `:` separator), and a call to it yields a **view** — the
  binding acquires no drop obligation.
- `AsPtr<T>` is a **separate raw-address exposure protocol**: `UniquePtr<T>`/`Rc<T>`/`Arc<T>` may expose `as_ptr() -> Ptr<T>` through it (Design §13). There is no subtype conversion.

<a id="P50.4.3.4"></a>

- No dereference operator is defined (Phase 24 excludes operator overloading, §3.2): `Deref` does **not** make `Ptr<T>` safe implicitly, and a `Deref` on a raw pointer does not bypass the `trusted` boundary. **Phase 40 retains raw-pointer authority** (§4.2, Plan §5, Design §33).

<a id="P50.4.5.2"></a>

- Smart pointers are **not** `Ptr<T>` subtypes (§4.5) and expose raw addresses only through `AsPtr`.

**Associated-type alternative (P50-06-R1, residual).** The Design's preferred long-term spelling is the associated-type form (`type Target`, `deref(read self) -> read Target`). It requires a revision of the frozen Phase 24 (associated types are currently out of scope and remain a Phase 24 open decision), so it is **not** adopted at rev 2. Adopting it later is a pure spelling change with identical method semantics and target uniqueness; it is recorded in §8.4 rather than silently dropped.

### 4.4 Trusted operations, provenance, access, lifetime

<a id="P50.4.4.1"></a>
<a id="P50.4.4.2"></a>

Memory foundations follow the frozen Phase 40 model: raw operations are localized and `trusted`; provenance/access/lifetime are not strengthened by representation. `NonNull<T>` is a stronger TypedNative invariant than `Ptr<T>` and is not a direct C inbound type (Phase 49 §3.6/§4.3). A `Ptr<T>`-to-`NonNull<T>` construction that is statically known to be null is rejected before codegen; a runtime-unverifiable invariant requires an explicit `trusted` establishment, not a library helper that silently manufactures it (Design §11, Plan §4 "invalid dereference/ownership duplication").

### 4.5 Smart pointers are not `Ptr<T>` subtypes

<a id="P50.4.5.1"></a>

`UniquePtr<T>`, `Rc<T>`, and `Arc<T>` must not derive from or subtype `Ptr<T>` (Design §§12, 35.13). They may contain pointer-like fields internally, but *implemented using a pointer does not mean is a raw pointer*: composition + protocols, not pointer inheritance (Design §12). This avoids inheriting pointer arithmetic or unchecked address manipulation into ownership wrappers. A declared subtype relation to `Ptr<T>`/`NonNull<T>`, or a smart pointer that exposes pointer-arithmetic/unchecked raw operations through inheritance, is **E5006**.

---

## 5. Owning storage (50-R4)

Owning storage lives in `alloc` (Design §§2.2, 14–27, 35.16–25). Type placement, allocator/capability/identity rules, the OOM boundary, and `Rc`/`Arc` copy/mutable-access/thread rules are fixed by **P50-07** (§5.1–§5.4, §5.7, §5.9), and the P50-08 names (string view, weak companions, collections) are resolved in §5.3–§5.6/§5.8; the remaining module-path-stable implementation mechanisms are the §8.4 residuals.

### 5.1 Allocation layer and allocator identity (P50-07, resolved)

**Allocator execution effects (revision 118).** Every `Allocator` protocol slot, including default methods and slots inherited by `ThreadSafeAllocator`, has `@effect_ceiling("none")`: neither immediate execution nor returned-task execution may suspend or perform application opaque I/O. Concrete implementations must satisfy that ceiling transitively, including helper and dynamic calls and cleanup. Internal memory allocation and synchronization operations remain CPU-memory operations; application file/socket/stdio I/O is prohibited in allocator implementations. This restriction preserves allocator identity, fallibility, allocation provenance and ownership contracts below. It permits erased allocation/deallocation during CPU work without weakening unknown-call effect checking.


Dynamic ownership requires `Allocator`, `Layout`, and `AllocError` (Design §22). Design goals: ergonomic default allocation; custom allocator support; arena support; freestanding support; no libc requirement; **correct deallocation through the originating allocator** (Design §§22–23, 30).

An owning allocation must retain enough information to deallocate correctly. Candidate strategies were allocator stored in the owning value; allocator encoded in allocation metadata; allocator statically known by type/instantiation; allocator supplied through a runtime capability (Design §23). TypedNative avoids both a single mandatory hidden global allocator and an allocator parameter repeated in every collection method (Design §22). Phase 50 **must not assume** that every allocation may be freed through one unrelated global allocator.

<a id="P50.5.1.1"></a>

**Reuse of the raw-memory descriptor.** `Layout` is the raw-memory size/alignment descriptor whose **shape is fixed by Phase 40 §3** (`Layout { size: usize, align: usize }`, `trusted-design-alignment.md` §13). The `Layout` **aggregate is a frozen Phase-41 deferral and is not implemented in Phase 40** (`phase-40-trusted-low-level-pinning.md` banner/§2): an implementer must **not** look for an existing Phase-40 `Layout`. `alloc.allocator` supplies the aggregate (§32) and Phase 41 (which currently defines no aggregate) consumes it; Phase 50 defines **no second layout type**. Layout validation and raw memory access stay under Phase 40's `trusted` boundary; **Phase 40 retains raw-pointer authority** (§4.4). The smart-pointer internals that dereference addresses, read/write control-block counts, and move bytes are `trusted` library code; the public owning surface exposes no raw operation (§4.2–§4.5).

<a id="P50.5.1.9"></a>

**The owning aggregates are `@trusted_access` (rev 84).** The `Layout`,
`Array<T>`, owning `String`, `StringSlice`, `Rc<T>` and `IoWriteRegion` struct
declarations carry the Phase 40 §7 **`@trusted_access`** attribute. Outside the
defining module and outside `trusted`, ordinary code can neither **construct**
one of these aggregates nor **write** one of its fields (**E4009**); **reading**
a field stays free, and the public owning surface keeps exposing no raw
operation. This is the encapsulation rule the §4.2/§5.1/§8.1#15 invariants need:
a forged `Layout`, a hand-built owning handle, or an invalid `StringSlice` view
is rejected at the type check, not left to a library convention, because the
language's member-level visibility (Phase 43 design §223–224) is out of scope.
The rule is `trusted`-aware and module-scoped, so the library's own `trusted`
internals keep constructing these aggregates across module boundaries.

<a id="P50.5.1.2"></a>
<a id="P50.5.1.3"></a>

Exact declarations (Design §22):

```tn
// alloc.allocator
export struct Layout { size: usize, align: usize }   // shape fixed by Phase 40 §3;
                                                     // aggregate is a Phase-41 deferral

Layout.of<T>() -> Layout                                    // { size_of<T>(), align_of<T>() }
Layout.new(size: usize, align: usize) -> Result<Layout, AllocError>
Layout.array<T>(count: usize) -> Result<Layout, AllocError>

export enum AllocError {
    OutOfMemory,     // a valid request could not be satisfied
    SizeOverflow,    // a computed layout exceeds the addressable object size
    InvalidLayout,   // align == 0, or align is not a power of two
}

export interface Allocator {
    function allocate(write self, layout: Layout) -> Result<NonNull<u8>, AllocError>
    function deallocate(write self, ptr: NonNull<u8>, layout: Layout) -> void

    // Default method (Phase 24 §2): allocate `new`, preserve
    // min(old.size, new.size) bytes, deallocate `old`. Used only for byte
    // storage; typed element storage relocates elements through Phase 37 (§5.5).
    function reallocate(write self, ptr: NonNull<u8>, old: Layout, new: Layout)
        -> Result<NonNull<u8>, AllocError>
}

// The capability required by atomic reference counting (`Arc`/`ArcWeak`):
// concurrent `allocate`/`deallocate` calls are data-race-free.
export interface ThreadSafeAllocator extends Allocator { }

// The target default capability used by the infallible `.new()` constructors.
export struct DefaultAllocator { }                       // zero-sized handle
DefaultAllocator implements ThreadSafeAllocator { /* target/runtime-supplied */ }
```

<a id="P50.5.1.4"></a>

`Allocator` and `ThreadSafeAllocator` are **object-safe** (no `Self`-typed parameters, no method generics, no `move self`; Phase 27 §5.2), so a capability is a dynamic interface value usable as a stored, non-owning handle. `write self` is required because a stateful allocator (arena, bump) mutates on allocation and v1 has no user-facing interior mutability (§8.3); calls occur where the owner holds `write` access. `reallocate` is a **default method** (Phase 24 §2), so an implementation that cannot resize in place inherits the allocate/move/deallocate body; its default body is library `trusted` code.

<a id="P50.5.1.6"></a>

**Allocator capability and identity storage (the choice).** An owning allocation **carries the allocator capability it was created with**. The capability is:

- **non-owning** — it borrows the allocator object, which must outlive every allocation made through it (a library lifetime contract, not tracked by the type);
- **stored in the owning value** (Design §23, "allocator stored in the owning value"); its representation is P50-10 implementation freedom (an inline erased handle, or provenance encoded in a library-private allocation header are both permitted) subject to the truth table in §5.9;
- **not libc/OS-bound** — any `Allocator` implementer is a capability, and `DefaultAllocator` is target/runtime-supplied (§2.4: no hidden import-time initialization);
- **never implicitly replaced** — an owner deallocates exactly through the capability it stored.

Normative representation constraints: the stored handle must **not** impose managed/GC-traced storage on `alloc`/`core` values and must not require libc (Design §§2–3, 30); erasing a concrete `A: Allocator` to the handle must preserve provenance. The exact erasure mechanism is **P50-07-R1** (§8.4).

**Erased-capability mechanism (rev 20, decided; P50-07-R1).** The handle is an
**opaque, untraced pair**: the two words an interface value already is (`data`
plus `itable`), carried in the owning value as raw addresses rather than as a
traced interface-typed field.

- Evidence: an interface value for a **struct** implementer is already built
  unboxed (`data` is the value's address, `itable` the descriptor —
  `crates/codegen-llvm/src/body.rs` `Rvalue::InterfaceCtor`), and the traced
  requirement has a single consumer, the storage decision
  (`crates/analyses/src/mir_storage.rs`).
- The naive relaxation is rejected: `requires_traced_storage` must stay true for
  an `Interface` field in general, because a struct implementer's `data` can
  **itself be a managed pointer** (a struct value in managed storage) and a class
  implementer's always is; untracing by implementer kind would dangle.
- Consequence: the capability is stored through a non-owning handle whose fields
  are raw addresses (already untraced), so `alloc`/`core` values carry no
  GC-traced field and the §5.1 constraints hold; the borrow/outlives contract
  (the capability must outlive its allocations) is the documented carve-out.
- The decomposition trigger was met by the rev 21 library helper below;
  owning-type declarations remain I4 work.

**Implementation (rev 21).** `alloc.allocator` now exports
`AllocatorHandle { data: Ptr<u8>, itable: Ptr<u8> }` and
`trusted function erase_allocator(read value: Allocator) -> AllocatorHandle`.
The helper reads the two existing interface words with Phase 40 raw operations;
the raw-pointer fields do not require traced storage. Owning-type `trusted`
code may reconstruct the interface with
`Allocator.raw_read(address_of(handle))` after proving the handle came from a
live allocator and has not been modified. There is no public reconstruction
function accepting arbitrary words. The source allocator must outlive every
use and allocation (P50-07-R5); the owning declarations remain I4 work.

<a id="P50.5.1.8"></a>

**Default vs explicit allocation (the default-capability choice).** Each allocating type offers:

- the **infallible default** constructors (`Type.new(...)`, `Type.with_capacity(n)`), which bind the **`DefaultAllocator`** capability and **abort (panic)** on allocation failure (P50-08 panic policy, §6.1);
- **fallible** `try_*` constructors (`Type.try_new(...)`, `Type.try_with_capacity(n)`), which return `Result<_, AllocError>`;
- **explicit-capability** constructors (`Type.with_allocator(a, ...)`, `Type.try_with_allocator(a, ...)`), which bind `a`.

<a id="P50.5.1.5"></a>

`DefaultAllocator` is a documented default **policy**, **not a mandatory hidden global**: explicit capabilities coexist and an owner never re-routes a stored capability through a global (Design §22). The concrete `DefaultAllocator` provider (hosted: a libc/target allocator; freestanding: a target/runtime or explicit override) and its abort entry point are runtime/build work (**P50-07-R2**, §6.1, P50-08-R4). **Landed (rev 25):** the shipped runtime supplies the target allocator and the abort entry point, and `alloc.allocator` binds them with plain `extern(native)` declarations (the TypedNative ABI rather than a platform binding, §2.3/E5002), so `DefaultAllocator implements ThreadSafeAllocator` over `allocate`/`deallocate`, the infallible paths abort, and a target that supplies no default capability still leaves the infallible default constructors unavailable as §2.6 requires. A target that provides no default capability makes the infallible default constructors unavailable — a defined target-availability rejection (owner Phase 47/§2.6), never a silent fallback.

**OOM policy (the recoverable/fatal boundary).** Allocation is **fallible by default**; the `try_*` surface returns `Result<_, AllocError>`. The infallible surface treats an allocation failure as fatal and **aborts** (P50-08: `panic` aborts without unwinding). `OutOfMemory` and `SizeOverflow` are recoverable through `try_*`; `InvalidLayout` is a programmer error returned by the `Layout` constructors and, on an infallible path, aborts. The full boundary is the §5.9 failure truth table. Partial construction on failure drops every constructed element and deallocates through the originating capability, then returns `Err` — no leak, and no partially initialized value escapes (§5.7).

<a id="P50.5.1.7"></a>

**Provenance invariants (allocation ↔ deallocation).**

1. The capability stored in a value is exactly the handle that must be passed to `deallocate`, together with the exact `Layout` used at `allocate` (`Layout.of<T>()` for a single `T`, or the exact array/control-block layout).
2. The library never deallocates through a capability it did not store.
3. A manual `Allocator::deallocate` whose `(ptr, layout)` did not originate from that same capability is a **`trusted` contract violation** (Phase 40 E4001/E4002 class, like double-free), **not** a recoverable `AllocError` and not a new Phase 50 diagnostic (§7).
4. Re-binding an existing allocation to another allocator requires an explicit allocate + relocate + deallocate; an owner's stored capability never changes.

<a id="P50.5.9.2"></a>

5. Zero-sized layouts are valid: `allocate` returns a non-null, well-aligned pointer that must not be dereferenced, and `deallocate` with a zero-size layout is a no-op.

<a id="P50.5.1.10"></a>
**Pointer-free element storage (rev 105).** `T.PointerFree` (a structural property next to `Copyable` and `NeedsDrop`) holds when the collector would find no pointer inside a `T`: integers, floats, `bool`, `char`, vectors and the arrays, tuples, structs, enums, optionals and `Result`s built only from them. `Ptr`, `NonNull`, `string`, slices, function values, class and interface handles and an unresolved type are not pointer-free. `Allocator` declares the default method `allocate_atomic(write self, layout)`: a block the caller promises never holds a pointer the collector must follow. The default body is `allocate`, so an allocator that does not distinguish the two is unaffected; `DefaultAllocator` returns a block the collector does not scan. `Array<T>` allocates its buffer with `allocate_atomic` when `T.PointerFree` and with `allocate` otherwise; `Map` and `Set` do the same for their entry blocks (`MapEntry<K, V>`, `SetEntry<T>`) and always for their index tables, and `String` always for its bytes (rev 106); `Allocator` declares the matching default `reallocate_atomic`. No other owner changes.

<a id="P50.5.10"></a>
### 5.10 No-GC mode (rev 107, rewritten in rev 108)

In a build selected into the Phase 20 §13 no-GC mode:

1. **Constructors.** Every constructor that binds the default allocator - `Array.new`/`with_capacity`/`try_new`/`try_with_capacity`, the same on `String`, `Map`, `Set`, `UniquePtr.new`, `Rc.new`, `Arc.new` - is **legal**: `DefaultAllocator` forwards to the program's global allocator (§5.11), `SystemAllocator` by default. Only an explicit `GcAllocator`, or a collector-backed `@global_allocator`, is **E2005**. The constructors that take an allocator (`with_allocator`, `try_with_allocator` and the `UniquePtr`/`Rc`/`Arc` equivalents) are accepted for any allocator the program supplies.
2. **Allocator contract.** An `Allocator` used in the mode is the **only** source of memory for what it allocates: a block returned by `allocate` stays valid until the owner passes it to `deallocate` exactly once (§5.1 invariants), and `deallocate` **must release** it, because no collector will. In the collecting mode the owners' calls to `deallocate` may reclaim nothing (P50-07-R2); in this mode a provider that does not release leaks, and that is the provider's defect, not the owner's.
3. **`allocate_atomic`.** The default method (rev 105) remains a plain `allocate`; a provider may distinguish the two kinds of block or not. `SystemAllocator` does not.
4. **Pointer-free buffers.** `T.PointerFree` and the unscanned blocks (revs 105-106) are a property of `GcAllocator` and have no effect on `SystemAllocator` or a user allocator.
5. **Owned `[T]` (rev 110).** An array literal/repetition allocates through `tn_alloc`/`tn_alloc_desc`, not through the `DefaultAllocator` facade; its drop releases the elements and the block (Phase 16 §5.4) and the Phase 20 §13 item 8 emitted-code assertion still requires the `tn_alloc`/`tn_dealloc` pairing. A program's global allocator does not observe these allocations (Phase 54 §10 OPEN-54-B1-1). The view `Slice<T>` allocates nothing.
6. **Printing.** `print`/`println` of scalars, `bool` and `string` allocate nothing (Phase 20 §13 item 6).
7. **Tests.** The Phase 20 §13 compile-pass programs (the default constructors under the system global allocator, and a user allocator through `with_allocator`) with allocations equal to frees.

<a id="P50.5.11"></a>
### 5.11 The global allocator, `SystemAllocator` and in-place resize (rev 108)

1. **The allocators.** `SystemAllocator` is a zero-sized, `ThreadSafeAllocator` implementation over the runtime's `tn_system_alloc`/`tn_system_free` (plain system blocks, Phase 18 §13). `GcAllocator` is the collector-backed allocator that `DefaultAllocator` was before this revision (`tn_default_alloc`, `tn_default_alloc_atomic`, release a no-op). Both exist in every build.
2. **`DefaultAllocator` is a facade.** Its `allocate`/`deallocate`/`resize`/`remap` forward to the program's global allocator (Phase 44 §24): the `@global_allocator` item, or the mode's default (`GcAllocator` normally, `SystemAllocator` under no-GC). `DefaultAllocator()` constructs as before, so no existing program changes meaning.
3. **New `Allocator` methods (all default, so existing allocators keep working).**
   - `resize(write self, ptr: NonNull<u8>, old: Layout, new: Layout): bool` - grow or shrink the block **in place**; `true` on success, the block is still valid at the same address; `false` leaves the old block untouched. Default: `false`.
   - `remap(write self, ptr: NonNull<u8>, old: Layout, new: Layout): NonNull<u8>?` - grow or shrink the block, **possibly moving it** (the bytes are preserved); `none` if the allocator cannot, and then the old block is untouched. Default: `none`.
   - `allocate_zeroed(write self, layout: Layout): Result<NonNull<u8>, AllocError>` - `allocate` then zero-fill. Default: exactly that.
   `reallocate` (allocate, copy bytes, deallocate) stays as the byte-level fallback.
4. **Array growth order (`grow_to`).** In order: (1) `resize` in place; (2) if `T.TriviallyRelocatable`, `remap`, whose byte copy is then correct; (3) the existing path, allocate, `T.move_range`, deallocate. Step 2 must not run for a type that is not trivially relocatable, because a byte copy would skip its move glue (Phase 37); step 1 is always safe because nothing moves.
5. **Memory contract.** As in Rust and Zig, a block is invalidated by `deallocate`, by a successful `remap`, and by the death of the allocator that owns it; no `Allocator` method may unwind (there is no unwinding, Phase 53 §2.9). A "failed" allocation is an `Err(AllocError)`, never a null `NonNull`.
6. **Tests.** `SystemAllocator` allocations equal frees; `DefaultAllocator` forwarding to a user `@global_allocator`; `resize` taking the in-place path (a user allocator that records the call), `remap` taken for `u32` and refused for a type with a destructor, and the fallback path; `allocate_zeroed` zeroes.

### 5.2 `UniquePtr<T>` (P50-07, resolved)

<a id="P50.5.2.1"></a>

```tn
// alloc.unique  (module paths stable)
struct UniquePtr<T> {
    ptr: NonNull<T>,
    alloc: Allocator,      // implementation-private, non-owning capability (P50-07)
}

UniquePtr<T>.new(value: move T) -> UniquePtr<T>                                   // default; aborts on OOM
UniquePtr<T>.try_new(value: move T) -> Result<UniquePtr<T>, AllocError>
UniquePtr<T>.with_allocator(a: Allocator, value: move T) -> UniquePtr<T>          // aborts on OOM
UniquePtr<T>.try_with_allocator(a: Allocator, value: move T) -> Result<UniquePtr<T>, AllocError>
UniquePtr<T>.allocator(read self) -> read Allocator                              // provenance accessor
```

<a id="P50.5.2.2"></a>
<a id="P50.5.2.3"></a>
<a id="P50.5.2.4"></a>

`UniquePtr<T>` replaces `Box<T>` as the unique-owning indirect-pointer abstraction: indirect value + unique ownership + allocator-backed storage + destruction responsibility (Design §§14, 35.16–17). It belongs to `alloc`. Properties: `Movable`, `NeedsDrop`, `TriviallyRelocatable` (the handle is a pointer plus a capability), and **not `Copyable`** — implicit copy of an owning value is a move, and duplication of an allocation is not a language copy (Design §21, §37; §8.2). It supports `read UniquePtr<T> → read T` and `write UniquePtr<T> → write T` through `Deref<T>`/`DerefWrite<T>` (Design §14). It has no implicit `Ptr<T>` subtype conversion; raw exposure is via `AsPtr<T>` only (Design §§12–13). On drop it runs `T`'s drop glue exactly once (Phase 37), then `deallocate`s through the stored capability with `Layout.of<T>()`. **Thread properties follow `T`:** `ThreadTransferable(UniquePtr<T>)` iff `ThreadTransferable(T)` and `ThreadShareable(UniquePtr<T>)` iff `ThreadShareable(T)` (§5.4). The declaration carries Phase 47 §3's **`@thread_follows`** attribute (rev 85), so this is the compiler's derivation rather than a library convention: each property is the corresponding property of the type argument, and the declaration's own fields leave the derivation.

> _Estado de implementação: ver [status](../status/phase-50.md#7-movido-da-spec)._

### 5.3 `Rc<T>` and `Weak<T>` (P50-07, resolved)

<a id="P50.5.3.1"></a>

`Rc<T>` is a local/non-atomic shared-ownership handle (Design §15):

```tn
// alloc.rc  (module paths stable)
struct RcStorage<T> { strong: usize, weak: usize, value: T }   // library-private
struct Rc<T>   { ptr: NonNull<RcStorage<T>>, alloc: Allocator }
struct Weak<T> { ptr: NonNull<RcStorage<T>>, alloc: Allocator }

Rc<T>.new(value: move T) -> Rc<T>                                              // default; aborts on OOM
Rc<T>.try_new(value: move T) -> Result<Rc<T>, AllocError>
Rc<T>.with_allocator(a: Allocator, value: move T) -> Rc<T>                     // aborts on OOM
Rc<T>.try_with_allocator(a: Allocator, value: move T) -> Result<Rc<T>, AllocError>
Rc<T>.clone(read self) -> Rc<T>                                                // strong += 1
Rc<T>.strong_count(read self) -> usize
Rc<T>.weak_count(read self) -> usize
Rc<T>.is_unique(read self) -> bool                                            // strong == 1 && weak == 0
Rc<T>.get_mut(write self) -> write T?                                        // some(write T) iff unique, else none
Rc<T>.downgrade(read self) -> Weak<T>                                        // weak += 1
Rc<T>.allocator(read self) -> read Allocator                                 // provenance accessor

Weak<T>.clone(read self) -> Weak<T>                                          // weak += 1
Weak<T>.upgrade(read self) -> Rc<T>?                                        // none once strong == 0
Weak<T>.strong_count(read self) -> usize
Weak<T>.weak_count(read self) -> usize
Weak<T>.allocator(read self) -> read Allocator
```

- **Copy semantics.** `Rc<T>`/`Weak<T>` are `Movable`, `NeedsDrop`, `TriviallyRelocatable`, and **not `Copyable`** (Design §21): a language copy would duplicate an owner without updating the count. Duplication is explicit: `Rc<T>.clone(read self)` increments `strong`; `Weak<T>.clone(read self)` increments `weak`. No `Equatable`/`Comparable` implementation is defined for the handle types in v1 (conformance is nominal and explicit, §3.2/§3.5), so `equals`/`compare` do not apply to `Rc`/`Weak`; identity inspection is via `AsPtr::as_ptr()`.

<a id="P50.5.3.2"></a>
<a id="P50.5.3.3"></a>

- **Mutable access.** `Rc<T>` implements `Deref<T>` (read) and `AsPtr<T>`; it does **not** implement `DerefWrite<T>` because multiple strong owners may alias the same `T` (Design §15). Uniqueness-based mutation is `get_mut(write self) -> write T?`, which yields `some(write T)` **iff** `strong == 1 && weak == 0`, else `none`; the borrow is bounded by the `write self` handle and cannot escape. Interior-mutability cells remain a v1 non-goal (**P50-08-R5**, §8.3), so `get_mut` is the only `Rc` mutation path.
- **Count mutation is library `trusted`.** `clone`, `downgrade`, `get_mut`, and drop update `strong`/`weak` through a `read`/`write` handle by dereferencing `ptr`. Phase 40 states that `trusted` **does not automatically bypass** `read`/`write`/`move`: the count update is an explicit `trusted` `ptr.raw_read()`/`ptr.raw_write(...)` (or `raw_offset(...).raw_write(...)`) operation on the library-private control block, exactly the Phase-40 route for memory reached through a raw pointer (`phase-40-trusted-low-level-pinning.md` §4/§5; `trusted-design-alignment.md` §13). There is **no** user-visible interior mutability and no `Cell`; the public surface exposes no raw operation. This is data-race-free because `Rc`/`Weak` are confined (`ThreadTransferable = ThreadShareable = false`, §5.4/§5.9). The audited shape of this library-internal raw access (its `trusted` budget/report classification) is recorded as residual **P50-07-R6** (§8.4).

<a id="P50.5.3.4"></a>

- **`Weak<T>`** is the non-owning counted companion of `Rc<T>` (P50-08). It does not keep `T` alive through a strong count; `downgrade`/`upgrade` are the counted-companion surface. A failed `upgrade` is `none` — a defined negative result, not an error (Plan §7 boundary). A `Weak<T>` upgrade yields `some(Rc<T>)` only while `strong > 0`; after `strong` reaches 0 and `T` is dropped, `upgrade` always yields `none`.
- **Lifecycle.** `strong` reaching 0 drops `T` exactly once (Phase 37); the control block is deallocated through the stored capability with the exact `RcStorage<T>` layout when the last `weak` is dropped. The §5.9 lifecycle table is normative; `Rc<T>` and `Arc<T>` share it (with atomic counts for `Arc`).

### 5.4 `Arc<T>` and its weak companion (P50-07, resolved)

```tn
// alloc.arc  (module paths stable)
struct ArcStorage<T> { strong: Atomic<usize>, weak: Atomic<usize>, value: T }   // library-private
struct Arc<T>     { ptr: NonNull<ArcStorage<T>>, alloc: ThreadSafeAllocator }
struct ArcWeak<T> { ptr: NonNull<ArcStorage<T>>, alloc: ThreadSafeAllocator }

Arc<T>.new(value: move T) -> Arc<T>                                                   // default; aborts on OOM
Arc<T>.try_new(value: move T) -> Result<Arc<T>, AllocError>
Arc<T>.with_allocator<A: ThreadSafeAllocator>(a: A, value: move T) -> Arc<T>          // aborts on OOM
Arc<T>.try_with_allocator<A: ThreadSafeAllocator>(a: A, value: move T) -> Result<Arc<T>, AllocError>
Arc<T>.clone(read self) -> Arc<T>                                                     // atomic strong += 1
Arc<T>.strong_count(read self) -> usize
Arc<T>.weak_count(read self) -> usize
Arc<T>.is_unique(read self) -> bool
Arc<T>.get_mut(write self) -> write T?
Arc<T>.downgrade(read self) -> ArcWeak<T>
Arc<T>.allocator(read self) -> read ThreadSafeAllocator                      // provenance accessor

ArcWeak<T>.clone(read self) -> ArcWeak<T>
ArcWeak<T>.upgrade(read self) -> Arc<T>?
ArcWeak<T>.strong_count(read self) -> usize
ArcWeak<T>.weak_count(read self) -> usize
ArcWeak<T>.allocator(read self) -> read ThreadSafeAllocator
```

<a id="P50.5.4.1"></a>

`Arc<T>` belongs to `alloc`, not `std`; it requires allocation and atomic support but not necessarily host OS threads (Design §§17, 35.19–20). Its weak companion is **`ArcWeak<T>`** (P50-08; Design §17).

<a id="P50.5.4.3"></a>

- **Atomics and target availability.** Counts are `Atomic<usize>` from `core.atomic` (Design §§18, 35.20); a target lacking the required atomic width/operation is **E4714** (reused from frozen Phase 47; §7). Exact orderings are P50-10 implementation freedom and must preserve the §5.9 lifecycle guarantees (drop exactly once; the releasing decrement that reaches 0 publishes `T`'s drop); the v1 default ordering is `SeqCst` (Phase 47 §3).
- **`ThreadSafeAllocator` bound.** `Arc::new`/`Arc::try_new`/`with_allocator`/`try_with_allocator` require a `ThreadSafeAllocator` capability, because `Arc` allocation/deallocation may occur on any thread (clone/drop of the last handle). The default `DefaultAllocator` must satisfy it on a target that provides a default.
- **Copy semantics.** `Arc<T>`/`ArcWeak<T>` are `Movable`, `NeedsDrop`, `TriviallyRelocatable`, and **not `Copyable`** (Design §21); duplication is explicit `Arc<T>.clone(read self)` / `ArcWeak<T>.clone(read self)`, which atomically increment `strong`/`weak`.
- **Mutable access.** `Arc<T>` implements `Deref<T>` (read) and `AsPtr<T>`; it does **not** implement `DerefWrite<T>`. `get_mut(write self) -> write T?` atomically observes `strong == 1 && weak == 0` (an `Acquire`/`SeqCst` load, so a concurrent release is observed) and yields `some(write T)` only then; otherwise `none`. Because `strong == 1` means no other handle exists, the `write T` borrow is unique; it is bounded by the `write self` handle. A `Weak`/`ArcWeak` upgrade failure is `none`.

<a id="P50.5.4.2"></a>

- **Thread properties (normative conditions).** `Arc<T>`/`ArcWeak<T>` integrate with Phase 47's derived `ThreadTransferable`/`ThreadShareable` (Design §19). The conditions are:
  - `ThreadTransferable(Arc<T>)` **iff** `ThreadTransferable(T) ∧ ThreadShareable(T)`;
  - `ThreadShareable(Arc<T>)` **iff** `ThreadTransferable(T) ∧ ThreadShareable(T)`;
  - the same two conditions hold for `ArcWeak<T>`;
  - `UniquePtr<T>` follows `T`: transferable/shareable iff `T` is (§5.2);
  - `Rc<T>`/`Weak<T>` are **neither** transferable **nor** shareable, unconditionally (§5.3).

<a id="P50.5.3.5"></a>

  An `Arc<T>` used where its condition does not hold is rejected by Phase 47's ordinary thread-property rules (**E4702**/**E4703**; Plan §7 boundary), never special-cased by name.

### 5.5 `Array<T>`, `[T; N]`, and `Slice<T>`

The Phase 54 fixed-array distinction is preserved and supplied with allocation/library behavior around it (Design §§24, 33):

<a id="P50.5.5.4"></a>

```text
Array<T>     dynamic owning sequence   → alloc
[T; N]   fixed owning sequence     → non-allocating; core-level algorithms
Slice<T>     dynamic non-owning view   → foundational/core
```

- Dynamic `Array<T>` belongs to `alloc`; `[T; N]` is fundamentally non-allocating and can participate in core-level algorithms; `Slice<T>` belongs to the foundational/core layer (Design §§24, 35.22–23). The spelling `Array<T,N>` is a planned alias of `[T; N]`, accepted only with Phase 54 54-B2 (P54-11); until then it is not accepted.
- **Owned array and view (rev 81; updated by rev 110).** The owned `[T]` (an array literal/repetition, owning its storage) and the view `Slice<T>` (non-owning) are distinct types with the same `{ ptr, len }` representation (Phase 54 rev 17). `Slice<T>` owns nothing and has no drop glue whatever `T` is; in this slice it is **move-only** (the `Copyable` view and the full E5410 alias model are G12-G14). The owned `[T]` is non-`Copyable` and `NeedsDrop`; its drop runs the elements in reverse and releases the block. An owned `[T]` converts implicitly to `Slice<T>` at the Phase 03 §5.9a sites (argument, annotated `let`, `return`, field, constructor payload) with the named-owner loan and the literal-temporary rule; the converse is not implicit, and a copy of an owned `[T]` is a move, not a copy. This supersedes the transitional literal-produces-`Slice<T>` rule above; `Array<T>` remains the growable owner, and the source migration of owning positions and the `Array<T, N>` alias are Phase 54 54-B2.
<a id="P50.5.5.1"></a>

- v1 dynamic-array surface: `len`, `capacity`, `is_empty`, `push`, `pop`, `reserve`, `resize`, `clear`, `get`, `slice`, `iter` (Design §24), `iter_mut` (rev 104: the mutable iteration protocol of Phase 24 §5.6.3), plus the allocator variants. Allocation-performing operations follow the §5.1 fallible/infallible split: `try_push`/`try_reserve`/`try_resize` return `Result<_, AllocError>`; `push`/`reserve`/`resize` abort on allocation failure. `Array<T>` stores the capability of its construction (`new` binds `DefaultAllocator`; `with_allocator(a)` binds `a`).

- **Indexed changes (rev 120).** On dynamic arrays, `insert(write self, index: usize, move value: T): Result<void, T>` accepts indices through `len()` inclusive, preserves order and grows as `push` does. An invalid index returns `Err(value)` without changing the array. `remove` and `swap_remove` take a write receiver and a `usize` index and return the removed owner as `T?`, or `none` out of bounds. The former preserves order and the latter fills the gap from the last slot. `swap(write self, a: usize, b: usize): bool` returns false without changing storage for invalid indices. Equal valid indices succeed.
- **Custom ordering (rev 121).** `sort_by(write self, read compare: function(read T, read T) -> cmp.Ordering): void` and `binary_search_by(read self, read key: T, read compare: function(read T, read T) -> cmp.Ordering): Result<usize, usize>` accept elements without a Comparable implementation. The comparator defines a consistent total order and borrows both operands synchronously. Sort is in-place and unstable. Search compares an element to the key under the same order and returns the first equal index or the insertion point.
- **Length and ordering (rev 120).** `truncate(write self, new_len: usize)` drops the suffix exactly once without growing or freeing capacity. `reverse(write self)` reverses the live prefix. For `T: core.cmp.Comparable`, `sort(write self)` orders ascending in place with no stability guarantee. All three return `void`. `binary_search(read self, read key: T): Result<usize, usize>` on ascending data returns `Ok(first_equal_index)` or `Err(insertion_index)`. Both comparison operations require a consistent total order for meaningful results. The existing scalar comparison rules remain unchanged.

<a id="P50.5.5.3"></a>

- `try_resize(write self, new_len: usize, read fill: T) -> Result<usize, AllocError> where T.Copyable` and `resize(write self, new_len: usize, read fill: T) -> void where T.Copyable` fill new slots by copying `fill`; shrinking only shortens the live range. `try_resize` reserves through the stored capability before any new element is written and returns `Ok(new_len)`; allocation or size failure leaves the length and live elements unchanged. The unsuffixed form aborts on failure under §5.1. A non-`Copyable` `T` is rejected at the call site.

<a id="P50.5.5.2"></a>

- **Growth.** Growth allocates a new block through the stored capability, relocates each element with Phase 37 move/relocate glue (never a raw byte copy of non-trivially-relocatable `T`), deallocates the old block through the same capability, and updates capacity. `Allocator::reallocate` (byte-preserving) is used only for trivially-relocatable byte storage (`Array<u8>`, the `String` buffer); typed element storage uses allocate + relocate + deallocate.
- The adopted **Phase 54** spec draft (Rev 3) fixes fixed-array layout/identity; Phase 50 consumes it. `Array<T>` (dynamic owning) exists and runs (this section); since Phase 54 rev 17 an unannotated array literal produces the owned `[T]`, not a `Slice<T>`. The source migration of owning positions and the `Array<T, N>` alias are the bounded Phase 54 decision **P54-11 / C3** (54-B2); Phase 50 does not silently redefine the alias, and `Slice` covariance is a v1 non-goal (Design; Phase 54 P54-09/C4).

> _Estado de implementação: ver [status](../status/phase-50.md#7-movido-da-spec)._

**Recorded ownership divergence around views (rev 67, no spec change).** A `Slice<T>` local cannot be passed by value twice: the ownership predicate `ty::is_copy` answers `false` for `TyKind::Slice`, so storing the view into a by-value field (two `BytesReader(data, 0)` constructions) is **E0801**/**E0803** — use of (possibly) moved value — while the structural `Copyable` derivation (`ty::type_copyable_of`) calls a slice copyable, and `read`/`write` parameters and receiver-dot calls borrow it instead. Ownership keeps the narrow answer deliberately (`analyses::mir_ownership::narrow_is_copy` records widening the predicate as a separate spec change); whether a view is a *copy* is the `Slice<T>` surface owner's decision (Phase 01/54). The rev-67 fixture builds a fresh view literal per reader.

> _Estado de implementação: ver [status](../status/phase-50.md#7-movido-da-spec)._

### 5.6 Owning `String` and validated string views

```text
String — owning UTF-8 string → alloc
```

Because it owns dynamic storage, `String` belongs to `alloc` (Design §26, §35.24). A non-owning **validated UTF-8 view** is distinct from `Slice<u8>`; it is placed with `String` in the `alloc` string module (Design §32), performs no allocation itself, and borrows from its source.

<a id="P50.5.6.3"></a>

**Name and invariants (P50-08).** The canonical name is **`StringSlice`**. `StringView` is **not** a second type and no alias is defined; a single canonical spelling avoids two names for one role. Invariants:

- A `StringSlice` refers to a contiguous run of **initialized** bytes that form **valid UTF-8**.
- It does **not** own its bytes and has **no** drop obligation; its lifetime is bounded by its source (an ordinary borrow, Phase 37/40 rules).
- `StringSlice::len(read self) -> usize` is the **byte** length; `is_empty`, `as_bytes(read self) -> Slice<u8>`, and byte-bounded `get`/`slice` are the v1 access surface. Unicode-scalar (`char`) iteration/indexing is deferred (**P50-08-R3**).

<a id="P50.5.6.1"></a>
<a id="P50.5.6.2"></a>

- `Slice<u8> → StringSlice` **validates UTF-8** via `StringSlice.from_utf8(bytes: Slice<u8>) -> Result<StringSlice, Utf8Error>`, where **`Utf8Error`** is the `alloc.string` validation error (it records the first invalid byte offset; exact fields are implementation-defined); an invalid byte sequence must not silently become a valid string (Plan §4). A `trusted` constructor may establish the guarantee without validation (Phase 40). `Utf8Error` is distinct from the `core.encoding.DecodeError`/`core.io.IoError` domains (§6.3, P50-09); a text decoder reports its own `DecodeError` and a caller composes domains explicitly with `Result.map_error`.

<a id="P50.5.6.4"></a>

- `String → StringSlice` borrows the whole string; `StringSlice → String` (`to_string`) allocates. `String` follows the §5.1 allocation model: `String.new()` binds `DefaultAllocator` and aborts on OOM; `String.try_new()` → `Result<String, AllocError>`; `String.with_allocator(a)` binds `a`; growth uses the stored capability (§5.5).

<a id="P50.5.6.5"></a>

**Constructors and the `string` conversion (rev 110; implemented 2026-11-25).**

- `String.with_capacity(len: usize) -> String` is **infallible**: it binds `DefaultAllocator` (and therefore a
  `@global_allocator`), allocates **exactly** `len` bytes (a zero-length string for `len == 0`), and aborts
  through the standard infallible path on allocation failure. It is the exact-capacity constructor the
  conversion uses, so the conversion never doubles.
- `push_bytes_unchecked(read self, ptr: Ptr<u8>, len: usize)` is **internal** (not exported): it appends
  `len` bytes through the stored capability and aborts with `allocator.abort_fatal()` on allocation failure;
  it never returns `Result`, because the generated conversion sequence is not visible to the checker. It is
  the only non-`Result` byte append; the public surface remains `push`/`push_str`.
- **The conversion.** `let s: String = <string expression>` (Phase 03 §5.11 item 6) is copy-first:
  `String.with_capacity(len)` followed by `push_bytes_unchecked(ptr, len)`. Exactly one copy and no
  validation (`string` is text by construction, Phase 03 §5.10). Only a **fresh compiler temporary**
  (`Format`, `StringClone`) is released after the copy; a named source, a parameter, a field or a literal is
  a copyable drop-free handle, is never released, and stays usable. The result is an ordinary `String` owner
  whose destructor releases the buffer through the same capability.
- **Allocator symmetry (recorded).** `String.new`/`with_capacity` go through the `DefaultAllocator` facade;
  `[T]` allocates through `tn_alloc`/`tn_alloc_desc`, so a global counting allocator does not observe `[T]`
  literals. This is accepted for 54-B1 and recorded as **OPEN-54-B1-1** in Phase 54 §10.

> _Estado de implementação: ver [status](../status/phase-50.md#7-movido-da-spec)._

### 5.7 Drop, failure, and lifecycle (P50-07, resolved)

Smart pointers and owning containers use **ordinary** Phase 37 lifecycle/relocation; no smart pointer bypasses lifecycle tracking (Design §33, Plan §5). Two owners freeing a `UniquePtr`, a stale borrow, an ownership duplication, or a double drop reuse the owning phase's diagnostics (Phase 37/40) and are rejected before codegen (Plan §4).

<a id="P50.5.7.1"></a>

- **Drop exactly once.** Dropping a `UniquePtr` runs `T`'s drop glue once then deallocates. For `Rc`/`Arc`, the strong count reaching 0 drops `T` once; the control block is freed when the weak count reaches 0 (§5.9). A value already freed through one owner is a double free; it is not diagnosed statically beyond the `trusted` boundary (**E4001**/**E4002**; Phase 37's E3702 has no emitter).
- **Weak upgrade failure** yields `none` — a defined negative result, never an error or panic (§5.3–§5.4).
- **Allocator mismatch on deallocation** is a `trusted` contract violation (Phase 40 E4001/E4002 class), never a recoverable `AllocError`; the typed owner API cannot produce it because every owner deallocates only through its stored capability (§5.1 provenance invariants). A statically provable mismatch (e.g. `deallocate` on a raw `ptr` with a conflicting `Layout`) is rejected before codegen via the ordinary Phase 40 checks.

<a id="P50.5.7.2"></a>
<a id="P50.5.7.3"></a>

- **OOM and partial construction** are defined by the §5.9 failure truth table: `try_*` returns `Err(AllocError)`; the infallible form aborts. A multi-element construction/insertion that fails mid-way drops every already-constructed element (Phase 37) and deallocates through the originating capability, then returns `Err`; no partial owner escapes, and no `Drop` on the cleanup path may panic (Phase 37 contract).
- **`Rc`/`Arc` mutable access** is uniqueness-gated (§5.3–§5.4): `get_mut` returns `some(write T)` only when unique, else `none`; no implicit mutable dereference exists.

### 5.8 Initial collection scope

<a id="P50.5.8.1"></a>
<a id="P50.5.8.2"></a>

**v1 set (P50-08).** The strong initial allocation types are `UniquePtr<T>`, `Rc<T>`/`Weak<T>`, `Arc<T>`/`ArcWeak<T>`, `Array<T>`, and owning `String` (Design §27). The v1 **collections** that ship in `alloc.collections` are:

```tn
export struct Map<K, V> { /* K: Hashable (⇒ Equatable) */ }
export struct Set<T>    { /* T: Hashable (⇒ Equatable) */ }
```

<a id="P50.5.8.3"></a>

- **Bounds.** `Map<K,V>` requires `K: Hashable` (which implies `K: Equatable`); `Set<T>` requires `T: Hashable`. A bound violation is the ordinary Phase 22/24/48 predicate failure, not a Phase 50 diagnostic.
- **v1 surface (names).** `Map`: `new`, `with_capacity`, `len`, `is_empty`, `contains_key`, `get`, `insert`, `remove`, `clear`, `iter`, `keys`, `values`. `Set`: `new`, `with_capacity`, `len`, `is_empty`, `contains`, `insert`, `remove`, `clear`, `iter`. The allocator is **not** a per-method parameter (P50-07 §5.1): `new`/`with_capacity` bind `DefaultAllocator`; `with_allocator(a)`/`try_with_allocator(a)` and `try_new`/`try_with_capacity` follow the §5.1 fallible/infallible split. v1 uses `DefaultHasher` (§3.5); access-mode return forms are `read` borrows from the container bound to the receiver's access (`get`/`contains_key` return `read`-qualified values/`T?`; `iter` borrows).

<a id="P50.5.8.5"></a>

- **Invariants.** Keys/elements are unique under `equals`; a stored key is not mutated through the container (no interior mutability, §8.3); iteration is deterministic for a fixed insertion sequence and hasher (v1 `DefaultHasher` is seedless/deterministic, §3.5).

<a id="P50.5.8.4"></a>

- **Deque (rev 121, documentation reconciliation).** `alloc.collections.Deque<T>` is a growable ring buffer with insertion and removal at both ends and front-to-back traversal. Each live owner is moved or dropped exactly once.
- **Explicitly deferred collections** (not silently undefined): ordered `BTreeMap`/`BTreeSet`; `LinkedList`; `BinaryHeap`; `StringBuilder`/`ByteBuffer` (S2 §2.6 names). They may be added in a later revision without changing the v1 names above. See §8.3.

> _Estado de implementação: ver [status](../status/phase-50.md#7-movido-da-spec)._

### 5.9 Allocation provenance and failure/alias truth tables (P50-07)

<a id="P50.5.9.1"></a>

These tables are normative. "Capability" means the stored allocator handle; `a`, `b` are capabilities.

**Allocation/deallocation provenance truth table.**

| Allocation | Allocated through | Owner stores | Deallocated through | Outcome |
|---|---|---|---|---|
| `T.new(...)` / `T.try_new(...)` | `DefaultAllocator` | `DefaultAllocator` | `DefaultAllocator`, exact layout | correct |
| `T.with_allocator(a, ...)` / `T.try_with_allocator(a, ...)` | `a` | `a` | `a`, exact layout | correct |
| manual `Allocator::deallocate(ptr, layout)` with matching `(ptr, layout)` | `a` | — | `a` | correct |
| manual deallocate with a different capability | `a` | — | `b` (`b ≠ a`) | **`trusted` contract violation** (Phase 40), not `AllocError` |
| manual deallocate with the wrong `Layout` | `a` | — | `a`, wrong `(size, align)` | `trusted` contract violation |
| double deallocate | `a` | — | `a` twice | double free, not diagnosed statically beyond the `trusted` boundary (E4001/E4002) |
| re-bind an allocation to another allocator | `a` | — | `b` without re-allocation | forbidden; requires allocate + relocate + deallocate |
| zero-size allocation | `a` | — | `a`, zero-size layout | `allocate` returns a non-null dangling pointer; `deallocate` is a no-op |

**Failure/OOM truth table.** "abort" = the non-returning `panic`/abort path (P50-08, §6.1).

| Operation | Success | `OutOfMemory` | `SizeOverflow` | `InvalidLayout` |
|---|---|---|---|---|
| `Layout.of<T>()` | `Ok` (cannot fail: `size_of`/`align_of` are target-valid) | — | — | — |
| `Layout.new(size, align)` | `Ok` | — | — | `Err(InvalidLayout)` |
| `Layout.array<T>(n)` | `Ok` | — | `Err(SizeOverflow)` | — |
| `Allocator::allocate` | `Ok(ptr)` | `Err(OutOfMemory)` | (layout already validated) | — |
| `try_*` constructor / grow / insert | value / `Ok` | `Err(OutOfMemory)` | `Err(SizeOverflow)` | — |
| infallible constructor / grow / insert | value | **abort** | **abort** | **abort** |
| multi-element construction failing mid-way | — | drop constructed elements, deallocate through origin, `Err` | same | — |

**Alias / mutable-access truth table** (`Rc` and `Arc` are identical; `Arc` observes the counts atomically). A `Weak`/`ArcWeak` upgrade is `some` iff `strong > 0` and `none` otherwise (independent of the rows below).

| `strong` | `weak` | `is_unique` | `get_mut(write self)` | `Deref` (read) | implicit write dereference |
|---|---|---|---|---|---|
| 1 | 0 | true | `some(write T)` | yes | no |
| ≥ 2 | any | false | `none` | yes | no |
| 1 | ≥ 1 | false | `none` | yes | no |

**Lifecycle truth table** (`Rc`/`Weak` and `Arc`/`ArcWeak`).

| Event | `strong` | `weak` | Effect |
|---|---|---|---|
| `new` | 1 | 0 | `T` live |
| strong `clone` | +1 | — | new strong handle |
| `downgrade` | — | +1 | `Weak`/`ArcWeak` handle |
| weak `clone` | — | +1 | — |
| drop strong | −1 | — | — |
| strong reaches 0 | 0 | unchanged | drop `T` exactly once (Phase 37) |
| `upgrade` (`strong > 0`) | +1 | — | `some(Rc/Arc)` |
| `upgrade` (`strong == 0`) | 0 | — | `none` |
| drop weak | — | −1 | — |
| weak reaches 0 | 0 | 0 | deallocate the control block through the originating capability |

---

Implementation note (rev112): current SystemAllocator native remap is selected
only for new sizes at least 32768 bytes and alignment no greater than pointer
alignment; smaller/over-aligned requests retain allocate/copy/free. The cutoff
is a measured performance policy, not an API guarantee or in-place promise.

### 5.12 Local scratch allocators (rev 112)

`alloc.scratch` exports `FixedBufferAllocator` and `ArenaAllocator`, implementing
`Allocator` only. Both are movable owners with Drop, not Copyable or thread-safe
(`@thread_bound`). Their exported access interfaces extend Allocator, exposing
reset and statistics to concrete users.
They retain inline runtime state (no hidden global allocator override).

- `trusted FixedBufferAllocator.from_raw_parts(buffer: Ptr<u8>, length: usize)`
  binds caller-provided writable stable storage which must outlive the allocator
  and every allocation/view. The constructor does not extend that lifetime.
  Allocation has no system fallback. `reset(write self): bool` succeeds only
  with no live allocations; success resets the cursor. `used`, `reserved` and
  `live_allocations` report bytes consumed, available backing bytes, logical
  live blocks. Compiler placement of the allocator owner is a separate concern.
- `ArenaAllocator.new(chunk_size: usize)` binds SystemAllocator-backed chunks
  (zero chunk_size normalizes to 4096). Allocation reuses available chunks before
  obtaining another. `reset(write self, retain_bytes: usize): bool` refuses while
  blocks are live, otherwise resets kept chunks and releases chunks exceeding
  the retained payload-capacity budget. `used`, `reserved`, `live_allocations`
  report consumed payload bytes (including alignment padding), retained payload
  capacity, logical live blocks. Drop releases all chunks.
- Allocation honors Layout alignment and overflow, returns OutOfMemory or
  InvalidLayout without modifying state on failure. Zero size yields a non-null
  dangling pointer respecting alignment and consumes no storage/live block.
  Deallocation is the original capability/exact-layout trusted contract; it
  reduces live count, without promising per-block reuse. The default resize
  and remap refusals remain legal. Raw allocators do not run element Drop;
  typed owners drop their elements before deallocation. Dropping either
  allocator with live blocks aborts, before releasing backing storage.
- State ABI is private; reset does not validate dangling raw aliases. Raw access,
  capability erasure, backing stability and thread confinement remain trusted
  obligations. A live counter is a reset guard, not a new lifetime proof system.
  In particular, the thread-bound property is not recovered through an erased
  AllocatorHandle inside an Array. After capability erasure the allocator owner
  must also remain at a stable address until all handles/users end; moving the
  owner is permitted only when it cannot invalidate an issued capability. Thus
  containers using these local capabilities
  must remain on their owner thread even when the element type is transferable.
  Under GC, system-backed arena chunks are untraced, and fixed-buffer backing
  acquires no tracing guarantee from this allocator. Such storage must not be
  the sole root of managed objects; the validated GC uses are pointer-free
  payloads. No external-root registration is supplied by these capabilities.
  Scoped region syntax and compiler tn_alloc routes are unchanged.

### 5.13 Parsing text into values (rev 116)

Source: `docs/design/os-fs-process-completion-design.md` revision 2, increment F6a (FSX-D9 item 1). Implemented (`core.parse`, runtime `tn_parse_f64`/`tn_parse_f32`) and verified on Windows.

<a id="P50.5.13.u1"></a>

1. **Surface.** `core.parse` exports `enum ParseError { Empty, Invalid, OutOfRange }` and `interface FromText { function from_text(text: string): Result<Self, ParseError>; }`, a receiver-less (associated) function, so it is called as `i32.from_text(s)` or, through a bound, `T.from_text(s)`. It is implemented for `i8`, `i16`, `i32`, `i64`, `isize`, `u8`, `u16`, `u32`, `u64`, `usize`, `f32`, `f64` and `bool`. Nothing is in the prelude; `core.parse` allocates nothing and needs no hosted facility.

<a id="P50.5.13.u2"></a>

2. **Integer grammar.** Decimal digits only, at least one; a signed type accepts one leading `-`. No leading `+`, no surrounding whitespace, no `_`, no radix prefix. The empty text is `Empty`; any other text outside the grammar is `Invalid`; a text in the grammar whose value the type cannot hold is `OutOfRange`. The digit check covers the whole text before the value is computed, so a long malformed text is `Invalid`, not `OutOfRange`. `usize` and `isize` are checked at the target pointer width. `-0` is zero.

<a id="P50.5.13.u3"></a>

3. **Float grammar.** `[-]digits[.digits][(e|E)[-|+]digits]` with at least one digit in each part present: `nan`, `inf`, `infinity`, hexadecimal floats, a bare `.`, `.5`, `5.` and an exponent without digits are `Invalid`. The value is the correctly rounded nearest of the type (`f32` is rounded once, from the text, not through `f64`); a value that rounds to infinity (`1e999`, or `1e39` for `f32`) is `OutOfRange`; one that underflows is the rounded result (possibly zero), not an error.

<a id="P50.5.13.u4"></a>

4. **`bool`.** Exactly `true` or `false`, case-sensitive; the empty text is `Empty`, anything else `Invalid`.

<a id="P50.5.13.u5"></a>

5. **No input aborts.** Every text returns a `Result`. A radix form (`from_text_radix`), `char` and user types are not part of this revision.

### 5.14 Typed environment values and the command-line parser (rev 117)

Source: `docs/design/os-fs-process-completion-design.md` revision 2, increment F6b (FSX-D9 items 2 and 3), which places them outside Phase 51. Implemented (`std.env.var_as`, `std.cli`) and verified on Windows.

<a id="P50.5.14.u1"></a>

1. **`var_as`.** `std.env.var_as<T: FromText>(read view: EnvironmentView, name: string): Result<T, VarError>` with `VarError { Missing, NotText, Parse(ParseError) }`. It reads the exact value (`var_os`), so a value that is not UTF-8 is `NotText` and is never replaced by U+FFFD and parsed. It is a free function, not a method of `EnvironmentView`, because a method takes no explicit type arguments in v1 (E3506); the call is `env.var_as<i64>(ctx.environment, "JOBS")`.

<a id="P50.5.14.u2"></a>

2. **Declaring a command line.** `std.cli.Parser.new(program: string)` starts a declaration; `flag(move self, long, short)`, `option(move self, long, short)` and `positional(move self, name)` return the extended `Parser`, so declarations chain. `short` is a one-letter string (an ASCII letter or digit) or `""` for none, because the language has no `char`-to-byte conversion. A long name that is empty, starts with `-`, holds `=` or repeats a name, or a short name that is not one letter or digit or repeats one, is recorded and reported by the next parse as `CliError.BadDeclaration` (the builder itself never fails). `Parser` is named so it cannot be confused with `std.process.Command`.

<a id="P50.5.14.u3"></a>

3. **Parsing.** `parse(read self, read environment: EnvironmentView)` reads `args_os` and `parse_from(read self, read args: Array<Path>)` takes the arguments directly; both skip the first element, the program name. The forms are `--flag`, `--opt value`, `--opt=value`, a short group `-abc` of flags in which one option may take the rest of the group (`-j4`) or the next argument (`-vj 4`) as its value, `--` (everything after it is positional) and `-` alone (a positional). An unknown name is `UnknownOption`; an option with nothing after it, `MissingValue`; `--flag=value`, `UnexpectedValue`; fewer positionals than declared, `MissingPositional`; more, `ExtraPositional`. Every positional is required. A repeated option keeps every occurrence and its last value is the one read.

<a id="P50.5.14.u4"></a>

4. **Reading the result.** `Matches.flag(read self, name): bool` (also true for an option that was given), `value_os(name): Path?` and `positional_os(name): Path?` return the exact bytes, so a positional or a value that is not UTF-8 stays an exact `Path`. The typed getters are the free functions `std.cli.value_as<T: FromText>(read m: Matches, name)` and `positional_as<T>`, returning `Result<T, ValueError>` with `ValueError { Undeclared, Absent, NotText, Parse(ParseError) }`. `Parser.usage(read self): String` renders one plain line, `usage: tool [-v|--verbose] [-j|--jobs <jobs>] <input>`.

<a id="P50.5.14.u5"></a>

5. **Not in this revision.** Optional positionals, a variadic tail, help text, subcommands, option defaults and a declarative `parse<T>` over a struct (OPEN-FSX-Q4).

### Typed CSV input (rev 121)

`std.csv` offers an explicit `FromCsv` conversion from a named row.
Use `decoder<T>(options)` or `limited_decoder<T>(limitedOptions)`.
`row.text(name)` copies a cell into an owned string. `value_as<T>(row, name)`
uses `FromCell` with a borrowed string slice. Integers, floats and booleans
follow the syntax of `core.parse`. Custom readers can implement `FromCell`.
The incremental decoder requires a validated header and honors delimiter,
width and record-byte limits. Each feed returns only that block's completed
values. Finish consumes any final unterminated record. Conversion failures
distinguish missing columns, empty cells and invalid values, and report
the logical record (header = 1), name and one-based column (0 if absent
from the header). A failed or finished decoder is closed.

### Synchronous logging (rev 122)

`std.log` retains the existing logger, fields, destinations, errors and wire
formats. An explicit context holds a category, fixed attributes and policies.
Child categories append a dot-separated suffix and inherit a snapshot of the
parent. Emission borrows the same logger. A named record adds optional
category and event metadata alongside the existing envelope.

A category rule matches a whole category or a dot-delimited ancestor.
The longest match wins, with the last declaration breaking ties. The
logger threshold is the fallback. Off is never an event. A deferred
record builder runs exactly once on acceptance and never on rejection.
Formatting and delivery are synchronous.

By default, duplicate field names remain in order and non-finite numbers
become null. Stricter policies can reject them or select the last duplicate.
Omit, mask and allow rules apply before delivery, also in nested objects.
Limits on depth, field count and line bytes including LF reject the record
without emitting a prefix. A destination failure can leave a partial write.
Flush is a separate capability. It does not promise durable storage.

### Reusable log formatting buffers (rev 123)

`log.buffer()` creates caller-owned scratch storage. `emit_into` and
`lazy_into` take it by exclusive borrow and otherwise follow `emit`
and `lazy`. The buffer retains capacity across calls, including failed
writes. No prior bytes, path or count affect the next record. Drop
the buffer to release its storage. A sink may only borrow its line
for the duration of `emit`. No storage is shared between loggers implicitly.

### Deferred scalar fields (rev 124)

`log.lazy_fields<S, N>(write logger, ctx, level, message, build)` takes a message string
and a callback returning a fixed array of `log.Field` values. Each field
contains a string key and a text, signed integer or boolean value.
Only accepted events call the callback, exactly once. Order, contextual
attributes, limits, duplicate handling, escaping and delivery must agree
with an unnamed owned record containing the same fields. Use `lazy` for
a deferred message, a named event or arbitrary JSON values.

### Operational logging (rev 125)

Correlation belongs to an explicit context. Durations use monotonic time.
Each destination selects a format and threshold. A pair tests both filters
before building once, attempts every selected destination and reports each
result. Invalid filter replacements leave the active rules intact. No
configuration is read implicitly. Protection precedes all destinations.

Retention limits apply after delivery. A bounded queue admits complete lines
within item and byte budgets, with explicit overload handling. One consumer
drains in admission order outside the admission lock. A barrier covers
previous admissions. Closing stops admission before draining. A deadline
or cancellation stops waiting without interrupting a synchronous sink call.
Rotation stays under a directory capability and must never overwrite an
existing archive. Suppression counters are bounded and never log recursively.

### Parallel log producers (rev 126)

Queue.try_offer and Queue.try_submit preserve the arguments, deadline,
cancellation, formatting and admission limits of offer and submit. They
never wait for capacity. For a full queue, Wait behaves like Reject.
Only the synchronized receiver and token positions are protected in
parallel iterations. Other operands and CPU-work effects remain checked.

### Conversion error locations (rev 136)

In `std.json` and `std.toml`, `decode` and `decode_slice` attach an optional
`position: SourcePosition?` to the conversion issue. Both `line` and
`column` are one-based. Columns count source bytes. Use the value token
for the resolved input path, including the alias actually selected and
literal map keys. Neither the source nor the parsed document is borrowed
by the result. Missing or ambiguous fields, unavailable locations and
conversions from detached values have no position. A syntax error uses
the existing parser diagnostic. Do not invoke a converter twice to find
a location.

### Incremental output and document visits (rev 135)

The typed CSV encoder writes a canonical header once and reuses a record
buffer. A writer error can leave partial output and closes that encoder.
A width mismatch does not emit the offending record. YAML document visits
borrow one document at a time. Stop releases the parser without validating
the remaining stream. Existing collecting APIs keep their contracts.

Stable sorting retains equal element order and must not copy owners.
Async channel operations check cancellation and deadline before attempting
a ready transfer. On contention they subscribe and retry before suspending.

### Nested field presence and ordered traversal (rev 134)

A derived field with two optional layers has three states. The outer layer
represents key presence. For a present field the inner layer uses JSON null
or the value, and TOML uses its existing zero-or-one array. Single optional
fields keep their previous behavior. Reject ambiguous JSON optional layers
inside a collection or beyond the second field layer in automatic codecs.
Both adjacent and separated type markers denote the same type.

Short conversion errors own the unknown key when strict field validation
fails. Retain detailed paths and the existing behavior of known fields.
Ordered maps and sets provide lower and upper bound indices and borrowed
ascending iteration, including half-open key intervals. Reversed intervals
are empty. The owner must outlive the iterator and its borrowed elements.

### Typed CSV field presence (rev 133)

A flat CSV field may be optional. A missing column (including a missing
trailing field in a flexible record) uses a declared default, otherwise
none for an optional or MissingColumn for a required field. A present
unquoted empty cell maps to none for optionals. Quoted empty text is a
present value. Strings accept it and nonempty codecs reject it. A required
String continues to accept both empty forms. Defaults never mask malformed
or present empty cells. Record limits and width checks run first.

Input aliases are exact, case-sensitive alternatives to the canonical
header. Declared input names must be unique. Two headers naming the same
field fail at record 1, including in a header-only stream. Output always
uses canonical labels. Optional absence emits a bare empty cell and a
present empty string emits two quotes. Preserve untyped CSV and manual
conversions. FromCsv and ToCsv provide default behavior for the new hooks.

### Incremental regional segmentation (rev 132)

Locale.visit_segments and visit_segments_slice borrow one validated UTF-8
input for the duration of a synchronous visit. The callback receives mutable
caller state and one SegmentRange at a time (inclusive start, exclusive end
in bytes). It returns SegmentAction.Continue or Stop. Stop succeeds without
scanning for another range. Each visit releases its ICU iterator on success, failure or early stop.
Words exclude nonlexical spans. Sentences preserve boundary whitespace.
The collecting APIs still return owned strings and propagate the same
SegmentError variants.

### Typed floats and async channel failures (rev 131)

Typed YAML encoding uses the ToJson finite_json contract. The default is
Reject (JsonWriteError.NonFinite). encode_with accepts json.NonFinitePolicy
including explicit Null. JSON defaults and the YAML value writer are unchanged.
CSV FromCell for f32 and f64 accepts the writer's exact nan, -nan, inf and -inf
spellings in addition to its existing numeric grammar.

A failed notification registration, missing wait task or unexpected provider
result returns ChannelError.WaitUnavailable from async endpoints. A failed
send always returns the original value. Timeouts and cancellation retain
their distinct errors. Every acquired ticket is released exactly once.

### Serialization and library extensions (rev 130)

Named enum payload fields accept the same serde naming, defaults, direction
filters, predicates and conversion hooks as struct fields. Flattening is
restricted to structs. Each payload has independent input and output names.
Aliases participate in input validation. Internal tags reserve their key.
Omitted fields impose no codec bound in the omitted direction. Tuple keys
retain their valueN spelling. Failed reads release every initialized owner.

Detailed JSON and TOML failures carry owned Key/Index segments from root
to leaf and optional lengths on fixed-size mismatches. Direct JSON decoding
checks grammar before calling FromTokens. Typed YAML shares JSON conversions
for string-keyed mappings. The single-document reader remains strict.
CSV derives apply to flat concrete rows with one cell per field.

Latin-9 replaces eight Latin-1 mappings. Locale measurement uses explicit
units. Regional word and sentence boundaries require ICU. Failure to load
the provider remains observable. Sampling is explicit at trace creation
and propagated using version 00 of traceparent.

Stable ordering preserves ties. Sorted maps and sets use contiguous storage
and binary search. Split channels close on either endpoint's destruction,
drain queued values and park async waiters on one-shot notifications.
The original bounded channel retains its API and storage layout.

### Durations and typed CSV configuration (rev 129)

Duration.from_millis and Duration.from_secs take u64, multiply by 1000000
or 1000000000 and saturate at the largest representable nanosecond count.
The corresponding try_from_millis and try_from_secs return none on overflow
and an exact duration otherwise. Duration(nanos) retains its meaning.

csv.decoder<T> accepts Options and LimitedOptions. The latter enforces
the same per-record byte limit as limited_decoder<T>, which remains callable.
Both paths return the same result and preserve incremental error locations.

### Local metrics (rev 128)

`std.metrics` exposes local instruments. Updates take a writable receiver
and require no allocation. Sharing a mutable instrument requires external
synchronization. No global registry, implicit emission or exporter is involved.

- `Counter.new()` starts at zero. `inc()` and `add(u64)` saturate at the
  maximum unsigned 64-bit value. `value()` returns the current count.
- `Gauge.new()` starts at zero. `set`, `add` and `sub` take binary64 values
  and return false without mutation if the new value would be nonfinite.
- `Histogram.new()` uses latency bounds in seconds. `with_bounds` copies
  a nonempty, strictly increasing slice of finite binary64 upper bounds.
  `observe` assigns a sample to the first inclusive upper bound or the
  overflow bucket. Counts are per interval. Nonfinite samples, nonfinite
  sums and count overflow return false without changing any aggregate.
  Counts and sum start at zero. Reading a bucket outside the configured
  bounds returns none. The overflow count is available separately.

### Explicit tracing (rev 127)

`std.tracing.start(name)` creates a root span. A span exposes a copyable
context. Starting a child through the span or its context preserves the
trace ID and records the immediate parent's span ID. A context contains
no references to the span, task, logger or global current state. Starting
a span requires a nonempty name and OS randomness. Report failure to the
caller if a nonzero ID cannot be generated.

`finish` consumes the active span once and returns its name, context and
monotonic duration. Finishing or dropping a span performs no implicit
delivery. A context can add correlation fields to a log record. A finished
span produces a `span.finished` record with the operation name as its
message and an unsigned `duration_ns`. Trace and span IDs use 32 and 16
lowercase hexadecimal digits respectively. Omit `parent_span_id` at the
root. Ordinary log filters, field policies and sink errors apply.

## 6. Hosted boundary (50-R5)

### 6.1 `std` errors and panic policy

<a id="P50.6.1.1"></a>

Recoverable failures use `Result<T,E>` (Design §28). Program invariant failure uses a separate panic/abort mechanism; **Phase 50 does not introduce exception-based unwinding** (Design §28). Phase 51 owns the detailed hosted APIs; Phase 50 fixes only the boundary policy.

<a id="P50.6.1.2"></a>

**Panic policy (P50-08).** `panic` is a non-returning **abort**: it unwinds nothing and runs no destructors on the failing path (Design corpus `design-adjust.md` §22, `panic → abort`; the no-unwind MVP in the relocation/address-pinning design). Phase 50 adds **no** exception type, **no** `std` panic-handler API, and **no** library `panic` protocol; the concrete abort entry point/lowering is runtime/Phase 08 work (**P50-08-R4**). An invalid UTF-8 view or a failed `Weak`/`ArcWeak` upgrade is a defined `Result`/`none`, never a panic.

<a id="P50.6.1.3"></a>

**Allocation-failure policy (P50-07, resolved).** Allocation is fallible by default: `Allocator::allocate` and the `try_*` owning operations return `Result<_, AllocError>` (`OutOfMemory`/`SizeOverflow` recoverable; `InvalidLayout` a programmer error). The infallible owning operations treat allocation failure as fatal and take the `panic`/abort path above. An allocation failure never silently proceeds and never manufactures a value; partial construction cleans up (§5.7, §5.9). The infallible-vs-`try_*` split is normative; the concrete `DefaultAllocator` provider/abort entry point is **P50-07-R2**.

<a id="P50.6.1.4"></a>
<a id="P50.6.1.5"></a>

**Formatting policy (P50-08).** v1 formatting is the **already-frozen** template-interpolation and `print` surface (Phase 07 §4.8, Phase 08 §5.10, shared byte-identical surface), with **E0313** (owner Phase 03) rejecting a value without a textual form. Phase 50 adds **no** `Display`/`Debug`/`ToString` protocol and **no** `core.fmt`/`alloc.fmt` module in v1; a library formatting protocol is deferred (**P50-08-R6**) and, when added, must be a named extension pack explicitly activated under Phase 48 — never prelude-injected (Design §5). `panic` messages, if any, use the same frozen textual form.

### 6.2 No import-time work

<a id="P50.6.2.1"></a>

Standard-library imports perform no hidden runtime initialization and trigger no allocator/OS bootstrap (§2.4; Phase 43/45). Platform/runtime bootstrap remains explicit in the runtime/build model (Design §29).

### 6.3 `core.io`/`core.encoding` and `alloc.io`/`alloc.encoding` contract (P50-09, resolved)

Phase 51 proposes byte I/O and encoding modules and consumes the Phase 50 layer graph. The **ownership, one shared protocol surface, and associated error types are fixed here** (P50-09, Revision 8); Phase 51 supplies the OS-backed providers and the authority/lifecycle/effect semantics and **must not fork these protocols inside `std.fs`** (Phase 51 Plan §5).

#### 6.3.1 Ownership (the choice)

The split follows the 50-R1 layering rule (§2.1–§2.2): a `core` unit must not reference an `alloc`/`std` type, and an `alloc` unit must not reference a `std` type.

<a id="P50.6.3.18"></a>

| Module | Layer | Owns |
|---|---|---|
| **`core.io`** | core (allocation-free) | the borrowed byte protocols `Reader<E>`, `Writer<E>`, `ReadAt<E>`, `WriteAt<E>`, `Flush<E>`; `ByteLimit`; `IoError`; the allocation-free completion algorithms `read_exact`, `write_all`, `read_at_exact`, `write_at_all`, `copy_into`; default vectored methods; the generic completion-error types `ReadExactError<E>`, `WriteAllError<E>`, `ReadAtExactError<E>`, `WriteAtAllError<E>` |
| **`core.encoding`** | core (allocation-free) | `DecodeCodec<E,D>`, `EncodeCodec<E,D>`; `DecodeStep`, `EncodeStep`, `DecodeStatus`, `EncodeStatus`; the domain markers `Bytes`/`Utf8Text`; `DecodeError`, `EncodeError`; the allocation-free codec engines |
| **`alloc.io`** | alloc | `IoBuffer`, `IoBufferMut`, `IoWriteRegion`; `ReadBuffer<B>`, `WriteBuffer<B>`, `ReadBufferError<E,B>`, `WriteBufferError<E,B>`; the owned-buffer completion pack (`read_buf`/`write_buf`/`read_at_buf`/`write_at_buf`); `BufReader<R>`, `BufWriter<W>`; `read_to_end`/`read_all`; `copy_to` (native fast path + generic buffered fallback) |
| **`alloc.encoding`** | alloc | `Decoder<R,C>`, `Encoder<W,C>`; the built-in codec adapters and the fluent `.decode(.codec)`/`.encode(.codec)` extensions |

<a id="P50.6.3.1"></a>

- **`core.io` is allocation-free.** Its declarations reference only `Slice<u8>`, `usize`, `bool`, and one another. `IoBuffer`/`IoBufferMut`/`IoWriteRegion` and the owned-buffer completion operations **belong to `alloc.io`**: `IoWriteRegion::commit(written)` advances the initialized length of an `alloc`-owned backing buffer (`Array<u8>`/`String`), so the machinery that names or reaches that buffer cannot be in `core`. Phase 51 Design §2 lists `IoBuffer`/`IoBufferMut`/`IoWriteRegion` under `core.io`; that placement is **superseded** by this resolution (the interface semantics are unchanged; only the layer owner moves). The owned-buffer completion methods are a **named generic extension pack** over the `core.io` protocols (e.g. `import alloc.io.IoBufferMethods`), so `core.io.Reader`/`Writer`/`ReadAt`/`WriteAt` stay allocation-free, object-safe, and dynamically usable; the generic `read_buf<B: IoBufferMut>` surface is static-only (Phase 48), exactly as Phase 51 §6.8 requires.
- Encoding is an incremental library wrapper with explicit semantic input/output domains; there is **no mandatory `TextReader`/`TextWriter` hierarchy** and **no compiler-only codec primitive** (Phase 51 Plan P51-05). **Module placement (rev 69):** `alloc.encoding` resolves, so the adapters have their `alloc` home while `core.encoding` stays allocation-free; the adapter surface itself is Phase 51 51C's (P50-09-R2).

<a id="P50.6.3.11"></a>
<a id="P50.6.3.12"></a>

- `Slice<T>` in an I/O surface always means initialized values (Phase 51 Plan §6 invariant); no fake `write Slice<u8>` over uninitialized capacity. Uninitialized spare capacity is the opaque `IoWriteRegion` token, usable only inside a `trusted` provider boundary.

#### 6.3.2 One shared protocol surface

**Revision 119:** When a non-final step exhausts the input, the one-shot
engine calls the codec with empty input and `final = true`. It returns the
accumulated progress and final status. `Finished` and an unsatisfied
`NeedOutput` still return immediately. See [Phase 60](phase-60-text-encodings.md).

> _Estado de implementação: ver [status](../status/phase-50.md#7-movido-da-spec)._

<a id="P50.6.3.3"></a>
<a id="P50.6.3.4"></a>

> **Recorded divergence (rev 90):** in the implemented `core.io` the cursor methods are named `read_bytes` and `write_bytes` (and the positional ones `read_at`/`write_at`), because `read` and `write` are access qualifiers and cannot name a method; the prose below keeps the conceptual names `read`/`write`. The `*_vectored` members are **required** members of the interface, not defaulted: an interface default is not supported by the code generator for a generic interface, so an implementer writes all of them.

```tn
// core.io
export enum ByteLimit { Limited(u64), Unlimited }

export interface Reader<E> {
    function read(write self, buffer: write Slice<u8>) -> Result<usize, E>
    function read_vectored(write self, buffers: write Slice<Slice<u8>>) -> Result<usize, E>
    // default read_vectored repeatedly calls read()
}

export interface Writer<E> {
    function write(write self, data: read Slice<u8>) -> Result<usize, E>
    function write_vectored(write self, buffers: read Slice<Slice<u8>>) -> Result<usize, E>
    // default write_vectored repeatedly calls write()
}

export interface Flush<E> {
    function flush(write self) -> Result<void, E>
}

export interface ReadAt<E> {
    function read_at(read self, offset: u64, buffer: write Slice<u8>) -> Result<usize, E>
    function read_at_vectored(read self, offset: u64, buffers: write Slice<Slice<u8>>) -> Result<usize, E>
}

export interface WriteAt<E> {
    function write_at(read self, offset: u64, data: read Slice<u8>) -> Result<usize, E>
    function write_at_vectored(read self, offset: u64, buffers: read Slice<Slice<u8>>) -> Result<usize, E>
}

// core.encoding
export struct Bytes { }      // domain marker: arbitrary bytes
export struct Utf8Text { }   // domain marker: validated UTF-8 text

export interface DecodeCodec<E, D> {
    // D is the declared *output* domain (Bytes | Utf8Text).
    function decode(write self, input: read Slice<u8>, output: write Slice<u8>, final: bool)
        -> Result<DecodeStep, E>
}

export interface EncodeCodec<E, D> {
    // D is the declared *input* domain (Bytes | Utf8Text).
    function encode(write self, input: read Slice<u8>, output: write Slice<u8>, final: bool)
        -> Result<EncodeStep, E>
}

export struct DecodeStep { consumed: usize, produced: usize, status: DecodeStatus }
export struct EncodeStep { consumed: usize, produced: usize, status: EncodeStatus }
export enum DecodeStatus { Continue, NeedInput, NeedOutput, Finished }
export enum EncodeStatus { Continue, NeedInput, NeedOutput, Finished }
```

<a id="P50.6.3.5"></a>

- The receiver access modes are normative: cursor operations (`read`/`write`/`flush`) take `write self`; positional operations (`read_at`/`write_at`) take `read self` because they do not mutate the logical cursor (Phase 51 §6.5). `read self` does not assert external immutability or thread safety.

<a id="P50.6.3.7"></a>

- `read`/`write` may complete partially; `read` returning `0` for a **nonempty** buffer means EOF, and a conforming provider must never surface transient no-progress as `0` (Phase 51 §6.2/§17.1 rule 39).

<a id="P50.6.3.6"></a>

- The base protocols are **object-safe** (no `Self`-typed parameters, no `move self`, no method generics), so a `Reader<E>`/`Writer<E>`/`ReadAt<E>`/`WriteAt<E>`/`Flush<E>` for a concrete `E` is a usable dynamic interface value (Phase 27 §5.2). The generic owned-buffer methods are a separate `alloc.io` extension pack and are static-only (Phase 48; Phase 51 §6.8).

<a id="P50.6.3.9"></a>
<a id="P50.6.3.10"></a>

- `read_exact`, `write_all`, `read_at_exact`, `write_at_all`, and `copy_into` are allocation-free generic algorithms over these protocols and take caller-supplied borrowed buffers; they allocate nothing.

<a id="P50.6.3.17"></a>

- **Codec domains.** (**Rev 90:** the compiler does not check `D`; it is a phantom marker, and the guarantee below belongs to the codec implementation, exercised by `alloc_encoding_utf8.tn`.) `D` is a static marker type parameter (`Bytes` or `Utf8Text`), the codec's declared **output** domain for `DecodeCodec<E,D>` and **input** domain for `EncodeCodec<E,D>`. It is a constraint, not a runtime value: a `Utf8Text` decoder must never successfully expose malformed UTF-8 through its output, while a `Bytes` decoder may emit arbitrary bytes; an `EncodeCodec<E,Bytes>` accepts arbitrary input bytes and an `EncodeCodec<E,Utf8Text>` requires valid UTF-8 input. The concrete domain is fixed by the implementation clause (e.g. `Base64Decode implements DecodeCodec<DecodeError, Bytes>`, `Utf8Decode implements DecodeCodec<DecodeError, Utf8Text>`) and is consumed by the `alloc.encoding` adapters, which carry `D` and select the text surface (`read_line`/`read_all -> String`) for `Utf8Text` or the byte surface for `Bytes` (§6.3.1). The domain-marker spelling is residual **P50-09-R1**; the adapter surface is **P50-09-R2**.

<a id="P50.6.3.16"></a>
<a id="P50.6.3.19"></a>

- **Codec steps.** A codec is incremental and stateful and reports exactly how much input it `consumed` and output it `produced`; `final: true` means no further input will follow. `DecodeStatus`/`EncodeStatus` are `Continue`, `NeedInput`, `NeedOutput`, `Finished`; an incomplete final sequence is `DecodeError.IncompleteInput` and an unsatisfiable `NeedOutput` is `DecodeError.OutputTooSmall` (§6.3.3). Application code uses the `alloc.encoding` `Decoder`/`Encoder` wrappers rather than driving the step loop (Phase 51 §8.1/§8.4).

#### 6.3.3 Associated error types (the choice)

An implementer chooses its own error domain. Because frozen Phase 24/27 keep **associated types out of scope** (Phase 24 §5 non-goals; Phase 27 §5 non-goals), the v1 spelling is the **interface type parameter** — `Reader<E>`, `Writer<E>`, `ReadAt<E>`, `WriteAt<E>`, `Flush<E>`, `DecodeCodec<E,D>`, `EncodeCodec<E,D>` — exactly as Phase 50 already adopted for `Deref<T>` (§4.3, **P50-06-R1**). An implementation is `MyReader implements Reader<MyError>`. For the codecs, `D` is the static domain marker (`Bytes`/`Utf8Text`, §6.3.2): the **output** domain of a `DecodeCodec` and the **input** domain of an `EncodeCodec` (the Phase 51 `OutputDomain`/`InputDomain` concepts, here carried as a type parameter rather than an associated type). The associated-type spelling (`type Error`, plus `type OutputDomain` for `DecodeCodec` / `type InputDomain` for `EncodeCodec`) is the preferred long-term form and is recorded as residual **P50-09-R1** (same Phase 24 trigger as P50-06-R1); adopting it later is a pure spelling change with identical semantics.

<a id="P50.6.3.8"></a>

A provider with no richer domain uses the canonical allocation-free enums:

```tn
// core.io
export enum IoError {
    Interrupted,     // transient; a retry is permitted
    Unsupported,     // this provider does not implement the requested operation
    Other,           // provider-specific detail lives in the provider's own domain
}

// core.encoding
export enum DecodeError {
    InvalidInput,    // malformed input for this codec
    IncompleteInput, // final == true but a multi-byte/block sequence is unfinished
    OutputTooSmall,  // a NeedOutput step could not be satisfied by the supplied output
    Unsupported,
}
export enum EncodeError {
    InvalidInput,    // input is outside the codec's declared input domain D
    OutputTooSmall,
    Unsupported,
}
```

The completion algorithms add algorithm-level failures while preserving the source error:

```tn
export enum ReadExactError<E>    { UnexpectedEof, Source(E) }
export enum WriteAllError<E>     { WriteZero, Source(E) }
export enum ReadAtExactError<E>  { UnexpectedEof, OffsetOverflow, Source(E) }
export enum WriteAtAllError<E>   { WriteZero, OffsetOverflow, Source(E) }
```

<a id="P50.6.3.15"></a>

- **`Result`/`@must_handle` integration.** Every fallible operation returns the frozen library `Result<T,E>`; these error enums are the `E` payload of `Err`, never separately `@must_handle`. `@must_handle` remains Phase 46's `Result.Err` variant, unchanged. Required extraction (`try … else`, `else (let error)`/`else return`) and the `Result.map_error<E2>` prelude exemption are the only composition mechanisms; there is **no implicit conversion, exception hierarchy, or structural error union** (Phase 46/48; Phase 51 §2.1/§17.1 rule 42). `else return` propagates the already-transformed residual.

<a id="P50.6.3.13"></a>

- **Cross-domain composition is explicit.** The `alloc.io` allocating helpers compose the provider's domain with `AllocError` and the byte limit, and those shapes are realized (rev 67/68): `read_to_end<R: Reader<E>, E>(reader, limit: ByteLimit) -> Result<Array<u8>, ReadToEndError<E>>` with `ReadToEndError<E> { LimitExceeded, Alloc(AllocError), Source(E) }`; `read_all` adds `InvalidUtf8(Utf8Error)` to the same three failures; `copy_to(source, target, limit)` reports the count it transferred; and `copy_into(source, target, buffer)` is the allocation-free primitive, whose two provider domains stay in separate arms. A caller maps an error to an application error with `.map_error(...)`.
- **Domain separation.** `alloc.string`'s `Utf8Error` (§5.6) stays that module's validation error, distinct from `core.encoding.DecodeError`; a text decoder reports its own `DecodeError`, and a caller that needs `Utf8Error` composes explicitly. `std.fs`'s `FsError` and `std.process`'s `ProcessError` are Phase 51-owned domains (Phase 51 §2.1); a `File` reader's `E` may be `FsError`, and the std one-shot helpers map their inner I/O error explicitly.

#### 6.3.4 Dependency graph (allowed edges)

```text
core.io          core.encoding
   ↓                  ↓
alloc.io         alloc.encoding
   ↓                  ↓
std.fs / std.process / std.env / std.os   (OS-backed providers)
```

- `core.io`/`core.encoding` depend only on `core` primitives. `core.encoding` **need not** depend on `core.io`: codecs operate on borrowed `Slice<u8>` and do not require a `Reader`/`Writer`.

<a id="P50.6.3.2"></a>

- `alloc.io` depends on `core.io`, `core`, and `alloc.allocator` (for `AllocError`); `alloc.encoding` depends on `core.encoding`, `core.io`, `alloc.io`, and `alloc` (`Array`/`String`).

<a id="P50.6.3.14"></a>

- `std.fs`/`std.process`/`std.env`/`std.os` implement providers over the `core.io`/`alloc.io`/`core.encoding`/`alloc.encoding` surface and depend on `alloc`; they must not fork the protocols. `std` may re-export the protocol modules as a convenience without changing ownership.

<a id="P50.6.4.2"></a>

- **Forbidden (50-R1, E5001):** `core.io → alloc`, `core.io → std`, `core.encoding → alloc`/`std`, `alloc.io → std`, `alloc.encoding → std`. A `core` I/O/codec unit that requires heap/OS/libc is **E5002**. `std` I/O modules unavailable on a target are **E5005**; the `core.io`/`alloc.io` protocols are always available, and a provider that cannot implement an optional operation (`ReadAt`/`WriteAt`/native vectored) reports `IoError.Unsupported` (or the `std` module is E5005-rejected) — never a hidden `core` dependency (Phase 51 §3.6).

#### 6.3.5 Phase 51 consumption

Phase 51 may rely on this section as normative and must not redefine it. The exact `FsError`/`ProcessError` variants, the `Decoder`/`Encoder`/`read_line`/`read_all` signatures, codec finalization typestate, and the fluent `.decode`/`.encode` contextual spelling remain Phase 51 51C work (Phase 51 Plan **P51-11**; recorded as **P50-09-R2/R3**).

**Consumer-side follow-up (residual P50-09-R6).** This resolution answers the **"Associated error syntax"** subject that Phase 51 Plan `P51-11` still lists as **OPEN** (`docs/plans/phase-51-os-filesystem-process-library-plan.md` §2), and it moves `IoBuffer`/`IoBufferMut`/`IoWriteRegion` out of `core.io`. Two Phase 51 artifacts must therefore be revised by their owner (Phase 51), not by Phase 50: (a) the Phase 51 Plan's P51-11 row (mark the associated-error-syntax sub-question answered by P50-09; keep only the remaining 51C signature/typestate items) and its P51-18 `IoBuffer`/`IoWriteRegion` description (add the moved layer); (b) Phase 51 Design §2's module listing (place `IoBuffer`/`IoBufferMut`/`IoWriteRegion` under `alloc.io`). Phase 50 records the required change; it does not edit the Phase 51 documents.

### 6.4 Target availability and rejection

<a id="P50.6.4.1"></a>

A requested `std` facility unsupported on the selected target gets a defined compile-time rejection or typed runtime error, never a hidden `core` dependency (Plan §4). This is **E5005** (§2.6). The hosted modules (`fs`, `env`, `process`, `time`, `sync`, `thread`, `net`) are Phase 51 deliverables (Design §32); Phase 50 does not define their APIs. The byte-I/O/codec protocols are `core.io`/`core.encoding`/`alloc.io`/`alloc.encoding` (§6.3), not `std`, and their providers are Phase 51's.

---

## 7. Diagnostics

A new **E50xx** range is allocated: **E5001–E5006**, verified unused across `docs/` and `crates/` before allocation and registered in `docs/IMPLEMENTATION_PLAN.md` §1.4. The table below is the complete condition → stage → primary-subject map for the codes Phase 50 owns. Exact wording and spans are implementation details; the conditions and subjects are normative.

<a id="P50.7.E5006.1"></a>
<a id="P50.7.E5006.2"></a>

| Code | Condition | Stage | Primary subject |
|---|---|---|---|
| E5001 | forbidden standard-library layer dependency (`core → alloc`, `core → std`, or `alloc → std`), direct or transitive | Compile — package/module graph | offending dependency edge (importer → imported module/package) |
| E5002 | a `core` unit requires heap allocation, or a `core`/`alloc` unit requires a libc, OS, host-thread, filesystem, or platform facility outside its layer's capability closure | Compile — package/module graph or link validation | module / required facility |
| E5003 (reserved, no emitter) | a standard-library import would require or perform hidden runtime initialization (allocator/runtime/platform bootstrap) | Compile — module import resolution | import edge / module |
| E5004 | prelude/extension activation violation: a non-prelude member or a **foreign** extension pack (whose declaring module is not its receiver type's) is implicitly activated (by the prelude or by an import of another module) without explicit activation, or a prelude member beyond the fixed set is activated | Compile — name/method lookup | prelude member / extension / import |
| E5005 | a requested `std` target facility (module or API) is unavailable for the selected target | Compile — target/module availability | module / API / target |
| E5006 | a type declared as a smart pointer/owning wrapper violates 50-R3/4: a subtype relation to `Ptr<T>`/`NonNull<T>`, or inherited raw-address/pointer-arithmetic/unchecked operations | Compile — type/contract validation | type declaration / expression |

Phase 50 introduces **no separate diagnostic range** for conditions owned by the phases it consumes; those are reused with their owner's code, stage, and subject:

| Code(s) | Owner | Used by Phase 50 for |
|---|---|---|
| E0307, E0315, E0316, E0317 | Phase 03 | `try … else` required extraction on `Result`/`T?` (extraction type, missing `else`, residual on `T?`, incompatible `else return`). |
| E2401–E2403, E2405, E2501–E2505, E2701–E2703, E2801, E2803 | Phase 24 | protocol/interface conformance, method/overload/UFCS lookup and receiver access (E2803) for library protocols (an ambiguity between extension candidates is Phase 48's **E4805**; E2404/E2802 retired); E2501 = required interface method not implemented (e.g. a `Hashable` block missing the flattened `equals`, §3.5). |
| E3701–E3704 | Phase 37 | drop/relocation/double-ownership for owning storage (e.g. `raw_copy` of an un-neutralized owner). |
| E4001, E4002, E4007 | Phase 40 | raw/trusted pointer operations outside a `trusted` boundary; layout-required raw operations; a deallocation whose `(ptr, layout)`/capability did not originate from the same allocator (§5.1, §5.9) is a `trusted` contract violation of this class. |
| E4714 | Phase 47 | a target lacking a required `core` atomic width/operation for `Arc<T>`/atomics (§2.6, §5.4). |
| E4702, E4703 | Phase 47 | `ThreadTransferable`/`ThreadShareable` violations for `Arc<T>`/`UniquePtr<T>`/`Rc<T>` crossing a worker boundary (§5.4, §5.9). |
| E4303, E4313 | Phase 43 | import cycles and reserved-standard-library-layer-root (`core`/`alloc`/`std`) collisions at module resolution. |
| E4501–E4510 | Phase 45 | module initialization/storage-lifecycle violations surfaced through a `std`/`alloc` use. |
| E4601–E4613 | Phase 46 | enum construction/extraction/`match`/`@must_handle` (e.g. E4603 explicit rejection path). |
| E4801–E4810 | Phase 48 | extension activation/lookup and generic-extension resolution for iterator adapters and `Result.map_error`. |
| *derived properties* `NeedsDrop`/`FixedAddress`/`TriviallyRelocatable`/`Copyable` (Phases 36/37) and `ThreadTransferable`/`ThreadShareable` (Phase 47) | Phases 36/37/47 | not diagnostics; Phase 50 states their library consequence — owning handles are `Movable`/`NeedsDrop`/`TriviallyRelocatable` and not `Copyable` (§5.2–§5.4), and `Rc`/`Arc` thread conditions are fixed in §5.4 — reporting a contract violation through the owning phase's code (E4702/E4703) or through E5006 when the violation is the pointer/owning-wrapper contract itself. |

`NeedsDrop`/`FixedAddress`/`TriviallyRelocatable`/`Copyable`/`ThreadTransferable`/`ThreadShareable` are derived properties (Phases 36/37/47), not diagnostics; Phase 50 reports their library consequence through the owning phase's code (E4702/E4703 for thread-property violations) or through E5006 when the violation is the pointer/owning-wrapper contract itself.

---

## 8. Semantic invariants, frozen decisions, deferred/open

### 8.1 Semantic invariants (Plan §6)

1. Language-visible layer dependencies are normative: `core` requires neither heap, OS services, nor libc; `alloc` depends on `core` but not `std`; `std` is the hosted layer (Design §§2–4, §35.1–5).
2. Imports perform no hidden runtime initialization (Design §29; Phase 43/45), and allocator/runtime setup is never an import side effect.
3. Expressible behavior belongs in libraries rather than compiler special cases; a library type does not become a compiler primitive merely because it is common (Design §§4, 20, 37).
4. Names, access/ownership, UTF-8 validity, failure behavior, thread properties, and public ABI eligibility require normative rules; internal allocator data structures, pointer layout, atomic lowering, container growth, and module packaging are implementation freedom (Plan §6).
5. A claimed `core` that links OS/libc indirectly violates 50-R1 regardless of packaging (Plan §6).
6. Smart pointers are not `Ptr<T>` subtypes; they use composition plus pointer-like protocols (Design §§12–13, §35.13–14).
7. Owning storage uses ordinary lifecycle/drop; no smart pointer bypasses Phase 37 tracking (Design §33).
8. A `Slice<u8> → StringSlice` conversion validates UTF-8 unless a `trusted` operation explicitly establishes the guarantee (Design §26).
9. Hashing is algorithm-agnostic and allocation-free in `core`: a value contributes to an external `Hasher`, `Hashable` requires `Equatable`, and `a.equals(b) ⇒ hash(a) == hash(b)` (§3.5).
10. `panic` aborts without unwinding; recoverable failures use `Result<T,E>` and never panic; an invalid UTF-8 view or a failed weak upgrade is a defined `Result`/`none` (§5.6, §6.1).
11. Every owning allocation carries the allocator capability it was created with and is deallocated exactly through that capability with the exact `Layout`; the capability is non-owning, must outlive its allocations, and is never implicitly replaced or routed through a global (§5.1). `Layout`'s shape is fixed by Phase 40 §3; its aggregate is a frozen Phase-41 deferral (not implemented in Phase 40) supplied by `alloc.allocator` and consumed by Phase 41.
12. Allocation is fallible by default: the `try_*`/`Allocator` surface returns `Result<_, AllocError>`, and the infallible surface aborts on failure; a failed multi-element construction drops constructed elements and deallocates through the origin, leaving no partial owner (§5.1, §5.7, §5.9).
13. Owning handles (`UniquePtr`, `Rc`/`Weak`, `Arc`/`ArcWeak`) are `Movable`, `NeedsDrop`, and not `Copyable`; duplication of a refcounted handle is explicit `clone`, and mutable access is uniqueness-gated `get_mut` (never implicit mutable dereference) (§5.2–§5.4, §5.9).
14. `Rc`/`Weak` are never thread-transferable or thread-shareable; `Arc`/`ArcWeak` are transferable/shareable iff `T` is both `ThreadTransferable` and `ThreadShareable`; `Arc` requires a `ThreadSafeAllocator` capability (§5.4).

<a id="P50.5.5.5"></a>

15. Smart-pointer internals use Phase-40 `trusted` raw access; the owning public surface exposes no raw operation and no implicit `Ptr<T>` subtype (§4.2–§4.5, §5.1). The `Layout`, `Array<T>`, owning `String`, `StringSlice`, `Rc<T>` and `IoWriteRegion` aggregates are **`@trusted_access`** (Phase 40 §7): outside their defining module and outside `trusted`, ordinary code cannot construct one or write its fields (**E4009**); reading a field stays free (§5.1).
16. The byte-I/O and codec protocols are one shared allocation-free surface in `core.io`/`core.encoding`; the owning/allocating I/O and codec wrappers live in `alloc.io`/`alloc.encoding`; `std` providers consume, never fork, them. An implementer's error domain is an interface type parameter (the Phase 24 spelling of an associated error), and domains compose only through `Result`/`Result.map_error` (§6.3).

### 8.2 Frozen decisions

1. **P50-01 (CLOSED).** Layer order `core ← alloc ← std`: no forbidden dependency edge (`core → alloc`, `core → std`, `alloc → std`) and no hidden libc/OS/heap dependency in `core`; the module capability/dependency graph and import-side-effect boundary are 50-R1 (§2).
2. **P50-02 (CLOSED).** `Result<T,E>` is a library enum aligned with Phase 46; native optional remains `T?` (Design §§6, 35.8–9; §3.1).
3. **P50-03 (CLOSED).** The iterator cursor uses `next(write self) -> T?`; `Slice<T>` is non-owning; coordinate the frozen `for` protocol (Design §§9, 24–25, 35.10/23; §3.4).
4. **P50-04 (CLOSED).** `Ptr<T>`/`NonNull<T>` are core; smart pointers are not pointer subtypes and use composition/protocols; **Phase 40 retains raw-pointer authority** (Design §§11–20, §35.11–21; §§4.2–4.5).
5. **P50-05 (CLOSED — rev 6).** `UniquePtr`, `Rc`/`Weak`, `Arc`/`ArcWeak`, `Array<T>`, and owning UTF-8 `String` belong to `alloc`; type contracts and layer ownership are fixed, and the copy/allocator/failure rules are now resolved by **P50-07** (the string-view, weak-companion, and collection names were fixed by P50-08; Design §§14–27, §35.16–25; §5).
6. **P50-06 (CLOSED — rev 2).** The prelude is the fixed set `Result<T,E>`, `Ordering`, `Iterator<T>` (plus the single `Result.map_error` Phase 48 exemption); everything else is always-importable, not prelude-active (§2.5). `Equatable`/`Comparable` are ordinary interfaces and v1 defines no operator overloading (§3.2). `Range`/`RangeInclusive`/`RangeFrom` are iterable; `RangeTo`/`RangeToInclusive`/`RangeFull` are bound descriptors; the sugar mapping and endpoint/overflow rules are fixed with no silent wraparound (§3.3). The deref protocols use the generic-parameter spelling `Deref<T>`/`DerefWrite<T>`/`AsPtr<T>` with a Phase-50 target-uniqueness rule; Phase 40 retains raw-pointer authority (§4.3, §4.5). Residual sub-points **P50-06-R1…R5** are recorded in §8.4. Rationale: the resolved forms are expressible under frozen Phase 24/46/48 without editing a frozen phase, and the ambiguity cases in §9.5 pin the rules.
7. **P50-08 (CLOSED — rev 4).** Names, collection scope, hash protocol, interior mutability, formatting, and panic policy. The non-owning validated UTF-8 view is **`StringSlice`** (no `StringView` type) (§5.6); the weak companions are **`Weak<T>`** (`Rc`) and **`ArcWeak<T>`** (`Arc`) (§5.3–§5.4); the original collections were **`Map<K,V>`/`Set<T>`** (see rev 121 for `Deque<T>`) with the other collections explicitly deferred (§5.8); the exact **`Hashable`/`Hasher`** declarations and the concrete `DefaultHasher` live in `core.hash` (§3.5), closing **P50-06-R3**; interior-mutability cells are a **v1 non-goal**; and v1 formatting is the frozen interpolation/`print` surface while `panic` **aborts** with no unwinding (§6.1). Residual sub-points **P50-08-R1…R9** are recorded in §8.4. Rationale: the resolved forms reuse frozen Phase 03/07/08/24/27/46/48 mechanisms and add no diagnostic code and no frozen-phase edit.
8. **P50-10 (INTERNAL).** Allocator data structures, atomic implementation, container growth algorithm, and internal smart-pointer representation are implementation freedom provided observable ownership, OOM, ordering, and ABI rules hold (Plan §2; §6).
9. **P50-07 (CLOSED — rev 6).** Allocator interface/capability/identity, OOM policy, and `Rc`/`Arc` copy/mutable-access/thread rules. Exact declarations and rules live in §5.1 (`Allocator`/`ThreadSafeAllocator`/`DefaultAllocator`/`Layout`/`AllocError`, stored non-owning capability, `try_*`/infallible split, provenance invariants), §5.2–§5.4 (`UniquePtr`/`Rc`/`Weak`/`Arc`/`ArcWeak` declarations, explicit `clone`, uniqueness-gated `get_mut`, thread conditions), §5.7 (drop/failure/lifecycle), and §5.9 (provenance and failure/alias/lifecycle truth tables). Residual sub-points **P50-07-R1…R6** are recorded in §8.4. Rationale: the resolution reuses frozen Phase 22 (type-only monomorphization, so allocator identity is carried at runtime rather than as a type parameter), Phase 24 (default interface methods), Phase 27 (object-safe interfaces), Phase 37 (ordinary lifecycle/relocation), and Phase 40 (`Layout`, `trusted` raw boundary); it adds no diagnostic code and no frozen-phase edit.
10. **P50-09 (CLOSED — rev 8).** `core.io`/`core.encoding` ownership, one shared protocol surface, and associated error types. Resolution lives in §6.3: the allocation-free borrowed protocols (`Reader<E>`/`Writer<E>`/`ReadAt<E>`/`WriteAt<E>`/`Flush<E>`), `ByteLimit`, the allocation-free completion algorithms and their error wrappers, and the codec protocols (`DecodeCodec<E,D>`/`EncodeCodec<E,D>`, steps/status/domains) in `core`; the owning wrappers (`IoBuffer`/`IoBufferMut`/`IoWriteRegion`, owned-buffer completion, `BufReader`/`BufWriter`, `read_to_end`, `copy_to`, `Decoder`/`Encoder`, fluent adapters) in `alloc`; `std` providers consume the surface and never fork it. Associated errors use the Phase 24-compatible interface-type-parameter spelling (`Reader<E>`) with canonical `IoError`/`DecodeError`/`EncodeError` enums; the associated-type spelling is residual **P50-09-R1**. Residual sub-points **P50-09-R1…R6** are recorded in §8.4. Rationale: the split is forced by 50-R1 (`IoWriteRegion::commit` reaches an `alloc`-owned backing buffer, so the owned-buffer machinery cannot be `core`), and the error spelling follows Phase 50's own `Deref<T>` precedent (P50-06-R1) because frozen Phase 24/27 keep associated types out of scope; it adds no diagnostic code and no frozen-phase edit.

### 8.3 Deferred

The collection set includes `Map<K,V>`, `Set<T>` and `Deque<T>` (§5.8). Ordered `BTreeMap`/`BTreeSet`, `LinkedList`, `BinaryHeap`, and `StringBuilder`/`ByteBuffer` are explicitly deferred. Also deferred (P50-08): **interior-mutability cells** (`Cell`/`RefCell`-like; shared mutation is a `std.sync`/Phase 51 concern) — **P50-08-R5**; **library formatting interfaces** (`Display`/`Debug`/`ToString`; v1 uses the frozen interpolation/`print` surface) — **P50-08-R6**; **custom-hasher `Map`/`Set`** — **P50-08-R2**; **Unicode-scalar (`char`) `StringSlice` iteration/indexing** — **P50-08-R3**; and **structural/derived (blanket) `Equatable`/`Hashable` conformance for user types** (v1 requires explicit `implements`) — **P50-08-R9**. Additionally deferred: advanced iterator adapters outside the `core.iter_adapters.IteratorMethods` pack; a `no_std`-style source mode; and any non-`core`/`alloc`/`std` layer (Design §36). Also deferred by the P50-06 resolution: **operator overloading / operator dispatch** backed by `Equatable`/`Comparable` (a Phase 24 open decision; v1 has none, P50-06-R2) and **non-integer range iteration** (needs a successor/step contract, P50-06-R4). The **`Rc` uniqueness-based mutable access** previously deferred to P50-07 is **resolved** by `get_mut` (§5.3, §5.9); allocator/hasher parameterization remains **P50-08-R2**.


**`Hashable`/`Equatable` for `[T; N]`/`Slice<T>`** (§3.5) is **deferred to Phase 54 I5**, conditional on the Phase 54 54-B1/B2 gates. The built-in fixed `[T; N]`/`Slice<T>` need compiler-generated structural `hash`/`equals` plus bound-call and receiver dispatch for a built-in aggregate receiver (a synthetic implementer def, or inline lowering in both backends). A partial attempt that only satisfies the bound is **worse than the deferral**: the monomorphized `value.hash(hasher)` has no concrete method (`Callee::Bound` resolves only nominal types, interfaces and primitive scalars) and MIR then reports **E9002** (unresolved bound method call) instead of the bound error. Reopening this must start from **Phase 54 I5**, not from a synthetic implementer.

### 8.4 Decision ledger: P50-06/P50-07/P50-08/P50-09 closed, residual sub-points, no remaining OPEN decision

**P50-06 (CLOSED — Revision 2).** Exact prelude; comparison/hash/operator protocols; `Deref` associated-target spelling; range family and construction sugar. Resolution lives in §2.5 (prelude + activation), §3.2 (comparison/equality/no-operator-overloading/hashing invariants), §3.3 (range family/sugar/overflow), and §4.3 (deref protocols). The overload/extension-ambiguity counterexamples that pin the rules are in §9.5. The closing conditions of the recorded trigger are met: exact declarations, activation rules, and overload/extension-ambiguity counterexamples are fixed before the surfaces are treated as normative.

**Residual sub-points of P50-06 (recorded, not silently dropped):**

| ID | Residual | Owner | Trigger |
|---|---|---|---|
| **P50-06-R1** | Associated-type `Deref` spelling (`type Target`) — requires a **Phase 24 revision**, since associated types are currently out of scope/OPEN there; v1 uses the generic-parameter spelling (§4.3). | Phase 24 + Phase 50 Design | A Phase 24 associated-types decision; adopting the spelling then is semantics-preserving. |
| **P50-06-R2** | Operator overloading / operator dispatch on `Equatable`/`Comparable` — deferred; v1 has none (§3.2). **Partially CLOSED (revs 100/101)**: both comparison halves are adopted (`==`/`!=` to `Equatable.equals`, `<`/`<=`/`>`/`>=` to `Comparable.compare`); arithmetic and the remaining operators remain deferred. | Phase 24 | A Phase 24 operator-overloading decision; the protocols are the intended backing surface. |
| **P50-06-R3** | Exact `Hashable`/`Hasher` declarations, mechanism, and names — **CLOSED by P50-08 (rev 4)**: `Hashable extends Equatable` with `hash(read self, write hasher: Hasher) -> void`; the `Hasher` sink; the concrete `DefaultHasher`; all in `core.hash` (§3.5). P50-06 fixed only the invariants; P50-08 supplies the declarations. | Phase 50 Design (P50-08) | **Closed**; residual `DefaultHasher` algorithm/seeding is P50-08-R1. |
| **P50-06-R4** | Non-integer range iteration (successor/step contract) — deferred; v1 iterates integer primitives via the built-in `for` lowering (§3.3). | Phase 50 Design | A range/iteration library addition; or a `for`/iterator surface for a successor protocol. |
| **P50-06-R5** | Prelude iteration-interface **name/signature reconciliation**: this spec fixes the prelude member as `Iterator<T>` with `next(write self) -> T?` (P50-03, §3.4 / Design §9), while frozen Phase 24 names the built-in iteration protocol `IterProtocol` with `next(read\|write self) -> Optional<E>` (Phase 24 §3, §5.6). They are the same language protocol under two spellings; the source spelling must be reconciled before the prelude member is treated as final; **the library side is adopted (rev 7)** — `core.iter` declares `Iterator<T>` with `next(write self) -> T?` and the §3.4 adapter pack is built on it, so what remains is the frozen Phase 24 document still naming `IterProtocol`. | Phase 24 + Phase 50 Design | A Phase 24 iteration-protocol revision (adopting `Iterator<T>`), or Phase 50 adopting `IterProtocol` when I2 lands the library interface. |

**P50-08 (CLOSED — Revision 4).** String-view name; weak-companion names; initial collection set; `Hashable`/`Hasher`; interior mutability; formatting and panic policy. Resolution lives in §3.5 (`Hashable`/`Hasher`/`DefaultHasher`; closes **P50-06-R3**), §3.4 (iterator-adapter pack name/set), §5.3–§5.4 (`Weak<T>`/`ArcWeak<T>`), §5.6 (`StringSlice`), §5.8 (originally `Map`/`Set`, now also `Deque`), §6.1 (formatting = frozen interpolation/`print`; `panic` aborts), and §8.3 (deferrals). The closing conditions of the recorded trigger are met: public names, invariants, acceptance/rejection cases (§9.1–§9.5), and explicit deferral of omitted collections are fixed. No diagnostic code is added and no frozen phase is edited.

**Residual sub-points of P50-08 (recorded, not silently dropped):**

| ID | Residual | Owner | Trigger |
|---|---|---|---|
| **P50-08-R1** | `DefaultHasher` concrete algorithm and seeding: implementation-defined and deterministic/seedless in v1; a HashDoS-resistant randomized per-process seed is deferred. Hash values are not a stable ABI. | Phase 50 Design + implementation | A security/robustness requirement, or a revision that fixes the algorithm/seed policy. |
| **P50-08-R2** | Custom-hasher `Map`/`Set` (a caller-supplied `Hasher` parameter/constructor); v1 containers use `DefaultHasher`. | Phase 50 Design | A hasher-parameterization decision; the allocator parameterization it previously tracked with P50-07 is resolved by §5.1/§5.8. |
| **P50-08-R3** | Unicode-scalar (`char`) iteration/indexing for `StringSlice`; v1 is byte-oriented (`len`/`as_bytes`/byte `slice`). | Phase 50 Design | A text-processing need or an encoding-module decision (P50-09). |
| **P50-08-R4** | `panic` abort lowering / runtime entry point: the **policy** is fixed (non-returning abort, no unwinding); the runtime entry point landed at rev 25 — `allocator.abort_fatal` over the shipped runtime's `tn_default_abort` is the infallible path's non-returning abort, exercised by `Layout.of<T>()`. Remaining: the `panic` *source* form's lowering, since §6.1 fixes the policy and adds no panic API. | Phase 08 / runtime | The runtime abort primitive lands. |
| **P50-08-R5** | Interior-mutability cells (`Cell`/`RefCell`-like) — v1 non-goal; shared mutation is `std.sync`/Phase 51. The `Rc` uniqueness-based mutable path it previously deferred to P50-07 is now fixed as `Rc::get_mut` (§5.3). | Phase 50/51 Design | A `std.sync` interior-mutability design. |
| **P50-08-R6** | Library formatting protocol (`Display`/`Debug`/`ToString`) — deferred; v1 uses the frozen interpolation/`print` surface. | Phase 50 Design | A formatting-protocol requirement; must be a Phase 48 named extension pack, never prelude-injected. |
| **P50-08-R7** | Superinterface-conformance clarification: whether `implements Hashable` satisfies a `T: Equatable` bound via Phase 24 §5.1 contract flattening (adopted) or requires a separate `implements Equatable` block. | Phase 24 + Phase 50 Design | A Phase 24 superinterface-conformance decision; the adopted rule is semantics-preserving under either spelling. |
| **P50-08-R8** | I1-skeleton reconciliation (code follow-up, owner **50-I2/I4**): **Landed (revs 9/11/34).** `crates/resolve/src/stdlib.rs` now declares `core.hash` (`Hashable`/`Hasher`/`DefaultHasher`), `ArcWeak<T>` in `alloc.arc`, and the v1 `Map`/`Set` in `alloc.collections` — the `Deque<T>` placeholder was later replaced by the ring buffer (rev 121). | Phase 50 I2/I4 (code) | The owning increment lands; module paths stay stable. |
| **P50-08-R9** | Structural/derived (blanket) `Equatable`/`Hashable` conformance for user structs/enums (and `Result`/`T?`) — v1 requires explicit `implements`; a derive-style mechanism is deferred. | Phase 50 Design | A derive/blanket-conformance decision; the v1 explicit set is unaffected. |

**P50-07 (CLOSED — Revision 6).** Allocator interface, capability/identity storage, OOM policy, and `Rc`/`Arc` copy semantics and mutable access. Resolution lives in §5.1 (the `Allocator`/`ThreadSafeAllocator`/`DefaultAllocator`/`Layout`/`AllocError` declarations, the stored non-owning capability, the default-vs-explicit constructors, the OOM fallible/infallible boundary, and the provenance invariants), §5.2–§5.4 (`UniquePtr`/`Rc`/`Weak`/`Arc`/`ArcWeak` declarations, explicit `clone`, uniqueness-gated `get_mut`, thread conditions), §5.7 (drop/failure/lifecycle), and §5.9 (provenance, failure/OOM, alias, and lifecycle truth tables); the Design corpus mirrors it in §§14–17, 21–23, 28, 36. The closing conditions of the recorded trigger are met: the interface/identity/OOM/copy rules are fixed with allocation/deallocation-provenance and failure/alias truth tables, and acceptance/rejection/boundary cases (§9.1–§9.3, §9.5) are recorded. Rationale: allocator identity is carried at **runtime** (the Design's "allocator stored in the owning value" strategy) because frozen Phase 22 monomorphization is type-only with no default type parameters, so a type-parameterized allocator (`UniquePtr<T, A>`) would change the P50-08/Design spellings and require a Phase 22 revision; runtime capability storage keeps the declared single-parameter shapes and still enforces provenance. The resolution reuses frozen Phase 24 default methods, Phase 27 object-safe interfaces, Phase 37 lifecycle/relocation, and Phase 40's `trusted` boundary (the `Layout` shape is Phase 40 §3; its aggregate is the frozen Phase-41 deferral supplied by `alloc.allocator`); no diagnostic code is added and no frozen phase is edited.

**Residual sub-points of P50-07 (recorded, not silently dropped):**

| ID | Residual | Owner | Trigger |
|---|---|---|---|
| **P50-07-R1** | Erased capability representation and decomposition: the untraced `data`+`itable` pair was decided at rev 20; rev 21 supplies `AllocatorHandle` and `erase_allocator` (§5.1). Generic interface fields remain traced. Owning-type use landed (revs 22–25): `UniquePtr`/`Rc`/`Arc` store the handle and reconstruct the erased capability only in audited `trusted` code (`allocator.Allocator.raw_read` over `address_of`). Remaining: the lifetime proof, which is **P50-07-R5**. | Phase 50 I4 (code) + Phase 37/50 lifetime design | I4 stores the handle in `UniquePtr`/`Rc`/`Arc` and reconstructs only in audited `trusted` code; lifetime tracking is P50-07-R5. |
| **P50-07-R2** | **Landed (rev 25) — the provider half.** The shipped runtime supplies the target default capability (`tn_default_alloc`/`tn_default_dealloc` over the collector, `tn_default_memcpy` for the byte-preserving `reallocate` default, `tn_default_abort` for the infallible path; §6.1/P50-08-R4), `alloc.allocator` binds them with plain `extern(native)` declarations, and `DefaultAllocator implements ThreadSafeAllocator` over them. Remaining from this row: a *freestanding* explicit override and the target-availability rejection when a target supplies no default capability (owner Phase 47/§2.6, unchanged), and the provider is the collector's allocator while `tn_default_dealloc` reclaims nothing (deterministic reclamation is later runtime work). | Phase 08/runtime + Phase 47 (§2.6) | A freestanding provider/override and the target-availability decision. |
| **P50-07-R3** | **Landed (Phase 47 rev 43)** — the positive thread-property assertion. `@thread_safe` on a nominal declaration asserts its own storage is internally synchronized, so its own fields leave the derivation and the type is transferable and shareable exactly when every type argument is both; `alloc.arc` declares it on `Arc<T>`/`ArcWeak<T>`, so §5.4's conditions are enforced rather than understated by the raw-pointer structural reading. Evidence: `tests/parallel/arc_thread_properties.tn` + `arc_thread_properties_differential` (the positive pair, both conditional negatives, the conjunction case, containment, and the `Rc`/`Weak` negatives, both backends). | Phase 47 + Phase 50 Design | Closed; a `Send`/`Sync`-like split of the assertion is a refinement if a type ever needs one property without the other. |
| **P50-07-R4** | **Landed (rev 23) for destructive types** — the §4.3 `Drop` protocol is the `Copyable` opt-out: implementing it makes a type `NeedsDrop` and not `Copyable` (`type_copyable_of`/`is_copy`), so `UniquePtr<T>` refuses a language copy and its declared destructor is its whole-object drop glue. The `Copyable = false, NeedsDrop = true` shape is enforced for destructive types only; a blanket `Copyable ⇒ !NeedsDrop` law is deliberately **not** adopted (`string` and a closure are `NeedsDrop` and **not** `Copyable` in v1 — the `Drop` opt-out above, and Phase 09 §5.3's `Func -> false` for a closure, which owns its captured environment; a `Slice` **view** is `Copyable` by element, so the law stays unadopted). Landed since (rev 33/34): `Map`/`Set` declare destructors too — each drops every live entry once and then releases the block through the capability that allocated it — so every owning type of §5 (`UniquePtr`/`Rc`/`Weak`/`Arc`/`ArcWeak`/`String`/`Array`/`Map`/`Set`) is a destructive type and refuses a language copy; the blanket `Copyable ⇒ !NeedsDrop` law stays deliberately unadopted. | Phase 36/37 + Phase 50 I4 | The remaining owning declarations (P50-07-R5/R6) land their destructors. |
| **P50-07-R4 (superseded text: `Copyable` override for owning handles)** | `Copyable` override for owning handles: frozen Phase 36/37 `type_copyable_of` derives a pointer-only struct (and a `string`) as `Copyable`; `UniquePtr`/`Rc`/`Arc`/`String` must report **not** `Copyable` (Design §21). The language's move semantics already refuse an implicit copy of a `NeedsDrop` value, so observable behavior is correct; the property override is the follow-up. | Phase 36/37 + Phase 50 Design | A `Copyable` opt-out/refinement (or a `Copyable ⇒ !NeedsDrop` law) lands. |
| **P50-07-R4 addendum (S17, rev 99)** | `string` is `Copyable` and **not** `NeedsDrop`: its buffer is allocator-owned and never freed per value (Phase 16 invariant 7), so a copy is a second handle to the same immutable bytes - the rule Phase 25 §5.1 applies to a class handle. The `Copyable = false, NeedsDrop = true` opt-out still governs every type with a declared destructor (`UniquePtr`, `Rc`, `Arc`, `String`). |
| **P50-07-R5** | Capability **lifetime tracking**: the stored allocator capability is a plain borrow with an unenforced outlives-all-allocations contract; a lifetime-tracked capability (or a scoped arena form) is a future refinement. | Phase 37/50 Design | A borrow/lifetime design that can express the allocator-outlives-allocation obligation. |
| **P50-07-R6** | `Rc`/`Weak` **library-internal `trusted` count mutation**: `clone`/`downgrade`/`get_mut`/drop update `strong`/`weak` through a `read`/`write` handle via explicit `raw_read`/`raw_write` on the library-private control block (§5.3), justified because Phase 40 `trusted` does not bypass `read`/`write` implicitly and interior mutability is a v1 non-goal. **Verified 2026-09-30 — the tooling half is in place:** `--trusted-report` lists every `trusted` declaration including the library's (an `alloc.rc` program reports `clone`/`strong_count`/`downgrade`/`drop`/`try_with_allocator`/…), `--trusted-budget` counts them, and the E4014 diagnostic carries the library provenance (`<stdlib:alloc.rc>:43:22`), which is phase-40's revision-6 contract ("lists every `trusted` declaration"), so the audit sees these accesses rather than the library hiding them. The non-atomic (`Rc`) versus atomic (`Arc`) split is §5.3/§5.4's frozen distinction and is what the two declarations implement. | Phase 40/50 I4 + Phase 40 tooling | Closed — nothing further is owed. |

**P50-09 (CLOSED — Revision 8).** `core.io`/`core.encoding` ownership, one shared protocol surface, and associated error types. Resolution lives in §6.3 (§6.3.1 ownership, §6.3.2 the shared protocols, §6.3.3 the associated-error spelling and error enums, §6.3.4 the dependency graph, §6.3.5 Phase 51 consumption); the Design corpus mirrors it in §§2, 5, 32, 38. The closing condition of the recorded trigger is met: one shared protocol surface with an explicit layer owner per declaration, a dependency graph consistent with §2.1/§2.2, and exact error types/variants with the `Result`/`@must_handle`/`map_error` integration. Rationale: the `core`/`alloc` split is forced by 50-R1 (the owned-buffer machinery reaches an `alloc`-owned backing buffer), and the interface-type-parameter error spelling is forced by frozen Phase 24/27 (associated types out of scope) and follows Phase 50's own `Deref<T>` precedent (P50-06-R1). No diagnostic code is added and no frozen phase is edited.

**Residual sub-points of P50-09 (recorded, not silently dropped):**

| ID | Residual | Owner | Trigger |
|---|---|---|---|
| **P50-09-R1** | Associated-error/domain **spelling** (`type Error`, `type OutputDomain`) — requires a **Phase 24 associated-types decision** (same trigger as P50-06-R1); v1 uses the interface-type-parameter spelling `Reader<E>`/`DecodeCodec<E,D>` (§6.3.3). | Phase 24 + Phase 50 Design | A Phase 24 associated-types decision; adopting the spelling then is semantics-preserving. |
| **P50-09-R2** | **Phase-50 half landed (rev 67/68):** the `alloc.io` completion surface is realized — `read_to_end`/`read_all` with `ReadToEndError<E>`/`ReadAllError<E>`, the owned-buffer pack (`read_buf`/`write_buf`/`read_at_buf`/`write_at_buf`), `copy_to`, and `core.io.copy_into` (the allocation-free primitive over the borrowed protocols) — all exercised on both backends. **Placement landed (rev 69):** `alloc.encoding` resolves as the owning codec-adapter module. **The wrappers landed (rev 71):** `Decoder<R, C>` owns the input window and the step loop (refilling from an inner `Reader<E>` into an owned, zero-filled window bounded to the valid prefix, driving one `DecodeCodec<E, D>` into the caller's output region and reporting the engine's `DecodeStep`), and `Encoder<W, C>` owns the output side (flushing each produced chunk through an inner `Writer<E>` and finalizing with `finish()`); both share the one error domain `E`, the method packs are named extensions (`DecoderMethods`/`EncoderMethods`) under the §2.5/**E5004** activation rule, and `alloc_encoding_adapters_differential` locks them (`551151133039`). **Window compaction landed (rev 72):** `refill` compacts the unread bytes to the window start before reading the spare tail and `decode` requests it when the codec is short of input, so a step that spans more than the remaining tail is served (`alloc_encoding_window_differential` `42371`). **Built-in pair landed (rev 73):** `Utf8Decoder`/`Utf8Encoder` ship in `alloc.encoding` — the decoder validates the `Bytes` → `Utf8Text` contract one sequence at a time across refills (`InvalidInput`/`IncompleteInput`) and the encoder is its byte-identical counterpart. **Text surface landed (rev 74):** `read_line`/`read_all` own the decoded text under a `ByteLimit`, with `DecodeTextError<E>` (`LimitExceeded`/`OutputTooSmall`/`Alloc`/`Source`/`InvalidUtf8`). **Remaining:** the inventory's naming surface is landed (Phase 51 revs 10-12: `Codec`, the per-codec default constructors, and the fluent one-shot `decode_all`/`encode_all` entries); the *streaming* `decode(.codec)` spelling is recorded as unreachable (**E0301** on a returned erased interface value) with the typed constructor as its v1, so this row keeps only the lending-buffer reuse — 51C (Phase 51 Plan **P51-11-R3**). | Phase 51 51C (residual) + Phase 50 I5 (landed) | 51C lands the owning adapters; the `core`/`alloc` split here is unaffected. |
| **P50-09-R3** | Fluent `.decode(.codec)`/`.encode(.codec)` contextual-value spelling and the
built-in codec inventory - Phase 51 17.4 implementation freedom. **Landed (Phase 46 rev 18 + Phase 51
revs 10-12):** the contextual value parses and selects the variant, `alloc.encoding` ships `Codec`
with a default constructor per shipped codec, and the fluent one-shot entries
`reader.decode_all(.codec, n, out)` / `writer.encode_all(.codec, n, bytes)` take it. The *streaming*
form (`decode(.codec)` returning an owning adapter) is recorded as unreachable - a returned erased
interface value is **E0301** - with the typed generic constructor as its v1. | Phase 51 51C | Closed
for the one-shot spelling; the streaming variant is owned by **P51-09**. |
| **P50-09-R4** | Concrete `IoBuffer`/`IoBufferMut` implementations (the `Array<u8>`/`String`-backed buffers) and the `IoWriteRegion` raw lowering / `commit(written)` provider proof, **Landed (rev 51).** `IoByteBuffer` implements `IoBuffer`/`IoBufferMut` over an `Array<u8>`, and `IoWriteRegion::as_raw_parts`/`commit(written)` are the trusted provider-only lowering (commit clamps to the region and advances the owner's initialized length), exercised by `tests/layers/alloc_io_buffer.tn` and the completion fixtures. **Verified 2026-09-30:** the Phase 40 tooling accounts for those accesses — an `alloc.io` program's `--trusted-report` lists `as_raw_parts` and `commit` (57 lines when the module is imported) and `--trusted-budget` counts them with library provenance in the E4014 diagnostic, which is the same revision-6 contract P50-07-R6 cites. | Phase 40/50 I5 (code) | Closed — nothing further is owed. |
| **P50-09-R5** | `ByteLimit` integer width/spelling and codec error variants beyond the canonical `IoError`/`DecodeError`/`EncodeError` set (e.g. BOM/replacement policy) — implementation freedom within the declared enums. | Phase 51 51C | A byte-limit/codec-policy decision; the semantic distinction (`.Limited` vs `.Unlimited`, strict vs replacement) is normative here. |
| **P50-09-R6** | **Phase 51 consumer-side revision — landed (docs-only)**: the Phase 51 Plan no longer lists "Associated error syntax" OPEN (`P51-11` records the interface-type-parameter spelling with residuals `P51-11-R1`…`R3`), and `P51-18`/Phase 51 Design §2 plus the `docs/design/README.md` index row place `IoBuffer`/`IoBufferMut`/`IoWriteRegion` under `alloc.io`, matching §6.3.1/§6.3.5. | Phase 51 (Plan + Design) | Landed; no further action. |

**I3 implementation residuals (memory foundations):**

| ID | Residual | Owner | Trigger |
|---|---|---|---|
| **P50-I3-R1** | **Landed (rev 18)** — the ordinary `Ptr<T>.cast<U>` (§4.2) preserves the address and carries no new pointee authority (`NonNull<T>.cast<U>` preserves non-nullness, never creates it); it is available without a `trusted` boundary, while Phase 40's trusted `Ptr<U>.from_ptr(p)` remains the audited raw route. Scope: a **binding** receiver and, since rev 59, a **field-path** receiver (`self.ptr.cast<U>()`) — the checker resolves the intermediate segments as field projections with substitution and the lowering rebuilds the projected place — with both-backend address-preservation differentials. | Phase 50 I3 | — (closed) |
| **P50-I3-R2** | **Landed (rev 19)** — `core.mem` `swap<T>(write a: T, write b: T): void` and `replace<T>(write dest: T, move value: T): T`, both `where T.Movable`, move values through ordinary places (drop glue runs once; no `trusted` boundary) and `replace` transfers the previous value's drop obligation to the caller. The `where T.Movable` bound rejects an `@fixed_address` instantiation (**E4201**), so `FixedAddress` is not bypassed. | Phase 50 I3 + Phase 37/41 | — (closed) |

**I4 implementation residuals (owning storage):**

| ID | Residual | Owner | Trigger |
|---|---|---|---|
| **P50-I4-R1** | **Landed (rev 22)** — the §5.2 `UniquePtr<T>` declaration and its §4.3 `Deref`/`DerefWrite`/`AsPtr` protocols, carrying the P50-07-R1 handle, with the `Type<T> implements I<T>` per-instantiation monomorphization a generic receiver needs (an `implements` block at the implementing type's own declaration parameters is generic over them, exactly as an `extension<T>` block is; no grammar or diagnostic change). Remaining: none for this declaration slice — the §5.2 constructors and drop landed at rev 23–25, and the return-access spelling at **Phase 41 rev 8**. | Phase 50 I4 | — (declaration slice closed) |
| **P50-I4-R3** | **Landed (rev 24); the rev 23 diagnosis was wrong.** The module-qualified generic type receiver *did* retain the written substitution (Phase 48 rev 10 — the call site named the constructor instance with `i32`), which the `tn_phase50_qualified_generic_receiver` differential locks. The real defect was a call **inside a generic body** whose type argument is an enclosing parameter (`Layout.of<T>()` in the constructor; `inner<T>(x)` in any generic function): the checker recorded it with a `Param` substitution, so no emit-able instance existed and the call fell back to the declaration name. Fixed by the Phase 22 rev 7 function-instance iteration. | Phase 22 (rev 7) + Phase 48 (rev 11) | Closed by Phase 22 rev 7. |
| **P50-I4-R2** | **Landed (rev 56—57).** Both halves are closed. *Itable half (rev 56):* an implementer whose `implements` block is at its own declaration parameters gets one interface table — and its trampolines — per concrete instantiation, named with the receiver's substitution and looked up the same way at the construction site, with the trampolines' receiver/result/argument types taken from the instance body and a body seeded for every interface method at that instantiation. *Argument half (rev 57):* `TyKind::Interface` carries the interface's type arguments, so a *value* type names its instantiation (`Iterator<i32>`), the call path reads the contract's signature through them, and a parameterized target rejects an implementer of another instantiation (**E0301**). The structural loop protocols became instance-aware in the 2026-09-29 compiler follow-up (`ForProtocol { next, substs, elem, opt }`). | Phase 27 (interface values/object safety) + Phase 22/24 | Remaining: the §3.4 pack's lazy adapters still need their own declarations, and checking the instantiation shapes separates **two** open paths: (a) the **conversion** is argument-aware for a direct implementer — `class Base implements Reader2<i32>` converts where `Reader2<i32>` is expected and is **E0301** for a `Reader2<u8>` target — but a subclass that only *inherits* the implementation (`class Derived extends Base`) is refused for the *matching* instantiation too (`expected `interface`, found `class``), with or without an access qualifier on the parameter, so an inherited implementation is not visible to the conversion at all — whether v1 accepts it (inheritance carrying the interface) or rejects the shape is a **Phase 24/25** decision; and (b) the **`is` test does not compare the arguments**: `b is Reader2<u8>` is `true` for that same `Base`, whose conversion to `Reader2<u8>` is E0301. **(2026-10-17 status correction: the static half is now argument-aware — an interface-value source and a *direct* implementer decide the test from the interface's type arguments, so this example is `false` now; the runtime half, an implementation reached only through a base class, keeps the permissive answer. `ty/check.rs`; `tests/layers/is_interface_args.tn`.)** That is this row's original "not compared (permissive)" wording, and it follows from the runtime interface value not carrying its instantiation (**P52-10**'s open interface-existential layout), so it is a static/dynamic consistency gap rather than an unsound acceptance. |

**No OPEN decision remains.** P50-09 was the last OPEN decision; with it closed at Revision 8, the Phase 50 decision set is P50-01–P50-10, all closed or internal, with residual sub-points **P50-06-R1…R5**, **P50-07-R1…R6**, **P50-08-R1…R9**, **P50-09-R1…R6**, and implementation residuals **P50-I3-R1…R2** and **P50-I4-R1…R3** recorded. The return-access spelling landed at **Phase 41 rev 8** (the dependency Phase 41 rev 5 recorded).

---

> _Estado de implementação: ver [status](../status/phase-50.md#7-movido-da-spec)._

## 9. Conformance and tests

### 9.1 Positive / accept cases (Plan §7, Design §34)

| Scenario | Expected |
|---|---|
| A `core`-only program uses `Result`, a borrowed `Slice<T>`, and `Ptr<T>` without allocator/OS startup | Accepted; no `alloc`/`std` edge; no import-time work |
| An `alloc` program moves `UniquePtr<T>` and drops it exactly once | Accepted; ordinary Phase 37 lifecycle |
| A validated `String` view preserves UTF-8 | Accepted; UTF-8 invariant holds |
| `Result` extraction and `try … else` (`else return`, `else (let error)`, fallback) | Accepted per Phase 03 |
| `Iterator` + `while (let …)`; `Range` construction; comparison protocols; `Deref`/`DerefWrite`/`AsPtr` resolution; `NonNull` invariant; slice helpers; atomics on supported targets | Accepted per owner phases |
| `Result`, `Ordering`, and `Iterator` are nameable in a module with no imports (prelude-active, §2.5) | Accepted |
| `x.equals(y)` / `x.compare(y)` on a type with an `implements Equatable`/`Comparable` block; `Ordering` returned | Accepted; Phase 24 static dispatch |
| `x == y` / `x != y` on a type that implements `Equatable` (rev 100) | Accepted; lowered to `equals`, `!=` negated; a non-conforming user type stays `E0301` |
| `x < y` / `x <= y` / `x > y` / `x >= y` on a type that implements `Comparable` (rev 101) | Accepted; `compare` called once, the `Ordering` tag tested (`<=` is `!Greater`, `>=` is `!Less`); a non-conforming user type stays `E0301` |
| `cmp.same(a, b)` on two class handles (rev 102) | Accepted; identity of the object (`address_of`), not value equality; a value type is copied into each parameter, so `same` is not a value test (`equals` is) |
| `deref`/`deref_write`/`as_ptr` on a smart pointer through one `Deref<U>`/`DerefWrite<U>`/`AsPtr<U>` impl | Accepted; unique target, no `Ptr<T>` subtype relation |
| `for i in 0..n`, `for i in 0..=n` (and `0..n` empty when `n == 0`); `start..=T::MAX` terminates at `T::MAX` without overflow; `..n` used only as a slice bound | Accepted; defined endpoint/overflow semantics (§3.3) |
| A type with `implements Equatable` + `Hashable`; `value.hash(hasher)` through a `T: Hashable` bound; two `equals` values hash equally | Accepted; `core.hash` protocol, `Hasher` sink, `equals`⇒`hash` law (§3.5) |
| `Map<K,V>`/`Set<T>` with `K: Hashable`/`T: Hashable`; `DefaultHasher`; insert/lookup/remove/iterate deterministically | Accepted; v1 collections (§5.8), bound is ordinary Phase 22/24/48 |
| `String`/`StringSlice` constructed and borrowed; `Slice<u8>` → `StringSlice` validates UTF-8; `trusted` constructor skips validation | Accepted; `StringSlice` invariants (§5.6) |
| `Rc::downgrade`/`Weak::upgrade` and `Arc::downgrade`/`ArcWeak::upgrade`; a failed upgrade yields `none` | Accepted; defined negative result, not an error (§5.3–§5.4) |
| `Array<i32>.with_allocator(arena)` / `UniquePtr<T>.with_allocator(a, v)` / `String.with_allocator(a)`; the value deallocates through `arena`/`a` | Accepted; stored capability, correct provenance (§5.1, §5.9) |
| `Array<i32>.try_with_capacity(n)` returning `Err(OutOfMemory)`/`Err(SizeOverflow)` under a failing/count-overflowing allocator | Accepted; fallible surface returns `AllocError`, no partial value escapes (§5.7, §5.9) |
| `UniquePtr<T>` read + write deref; `Rc<T>`/`Arc<T>` read deref; `Rc<T>.get_mut` yielding `some` iff `strong == 1 && weak == 0` | Accepted; `Deref`/`DerefWrite`/`AsPtr`, uniqueness-gated mutation (§5.2–§5.4) |
| `let b = a.clone()` on an `Rc<T>`/`Arc<T>`; `strong_count` increments; dropping one handle decrements without dropping `T` | Accepted; explicit clone, not a language copy (§5.3–§5.4, §5.9) |
| `Arc<T>` with `T: ThreadTransferable + ThreadShareable` transferred/shared across workers; a unique `UniquePtr<T>` moved to a worker | Accepted under the Phase 47 thread rules (§5.4; P50-07-R3 for the assertion mechanism) |
| `panic` aborts without unwinding; template interpolation / `print` renders the frozen textual form | Accepted; §6.1 panic/formatting policy (Phase 07 §4.8 / Phase 08 §5.10) |
| `Reader<E>`/`Writer<E>` implemented for an in-memory or OS-backed resource; `read`/`write` used with a caller-borrowed `write Slice<u8>`; `read_exact`/`write_all`/`copy_into` compose short operations | Accepted; allocation-free `core.io` surface (§6.3.2), partial-progress semantics |
| `IoBufferMut` handed to `read_buf` with `Array<u8>.with_capacity(N)` (no zero-fill); `commit(written)` advances initialized length by exactly the provider-proven bytes | Accepted; `alloc.io` owned-buffer pack + trusted `commit` (§6.3.1) |
| `copy_into(source, target, buffer)` drives a source into a target through the caller's buffer with no allocation; a `write_all` `WriteZero` is the `Write` arm and a provider failure the `Read` arm | Accepted; `core.io` allocation-free transfer (§6.3.1, §6.3.3) |
| `read_buf`/`read_at_buf` hand a `Reader`/`ReadAt` the buffer's spare capacity and commit exactly the reported count; a failed read commits nothing and returns the buffer; `write_at_buf` writes the initialized bytes at an absolute offset | Accepted; `alloc.io` owned-buffer pack (§6.3.1) |
| `read_all` validates the drained bytes as UTF-8 before owning them, and `copy_to(source, target, .limited(n))` stops after `n` bytes and reports the count | Accepted; `alloc.io` allocating helpers (§6.3.1, §6.3.3) |
 
 | `read_to_end(reader, ByteLimit.Limited(n))` drains a `Reader<E>` into an owned `Array<u8>`; a cap the data exceeds is `LimitExceeded` (never a truncation), `ByteLimit.Unlimited` reads to end-of-input, and a provider failure stays `Source(e)` | Accepted; `alloc.io` owned read-side completion (`ReadToEndError<E>`, §6.3.3) |
| `DecodeCodec<E,D>`/`EncodeCodec<E,D>` implemented by a user package; `Decoder`/`Encoder` drive the step loop; a text decoder never exposes malformed UTF-8 through `Utf8Text` | Accepted; `core.encoding`/`alloc.encoding` split (§6.3.1–§6.3.2) |
| A `File` reader whose `E = FsError` composed with an application error via `.map_error(...)` | Accepted; explicit domain composition only (§6.3.3) |
| `std` may depend on `alloc`/`core`; `core`-only freestanding build | Accepted |

### 9.2 Negative / reject cases (Plan §4, §7)

| Scenario | Expected |
|---|---|
| `core` import requires allocator/OS/libc/`std`; `alloc` imports `std` | Reject with the dependency edge identified (**E5001**/**E5002**) |
| A `core` module relies on `std.fs` transitively | Reject (**E5001**/**E5002**), regardless of packaging |
| An unactivated extension pack or ambiguous method changes lookup via import | Apply Phase 24/48 rules; no silent activation (**E5004**/owner code) |
| Naming `Equatable`/`Comparable`/`Deref`/`Range` without importing `core.cmp`/`core.ops`/`core.range` | Reject as unknown name; they are not prelude-active (§2.5) |
| Two active extensions both contribute `equals` for one receiver | **E4805** (ambiguous extension method); never a silent pick (Phase 24 §5.3, Phase 48 §5.6) |
| A receiver implements two different `Deref<T>` targets (e.g. `Deref<A>` and `Deref<B>`) | Reject as a conflicting implementation (**E2403**); target is unique (§4.3) |
| `for i in ..n` (a `RangeTo` bound descriptor) or `for i in ..` (`RangeFull`) | Reject as not iterable (Phase 24 **E2401**); never an implicit start (§3.3) |
| A **foreign** extension pack activated by importing its containing module | Reject (**E5004**); only an explicit named-extension import activates it. A pack declared by its receiver type's own module *is* activated by that module's import (Phase 48 §5.6 rev 15) |
| Two owners both free a `UniquePtr`; invalid dereference; stale borrow; double drop | Reject before codegen (owner Phase 37/40 code) |
| An invalid byte slice becomes a `String` without validation | Reject/fail as a library result; never manufacture a valid string |
| Implicitly copying an `Rc<T>`/`Arc<T>`/`UniquePtr<T>` (a language copy rather than `move`/`clone`) | Reject; owning handles are not `Copyable`; duplication is explicit `clone`/`move` (§5.2–§5.4) |
| `Rc<T>.get_mut` yielding `write T` while `strong > 1` or `weak > 0`; implicit mutable dereference of an aliased `Rc`/`Arc` | Reject/`none`; mutation is uniqueness-gated (§5.3–§5.4, §5.9) |
| `Arc<T>.with_allocator(a, …)` where `A` is not `ThreadSafeAllocator` | Reject; ordinary generic-bound/conformance failure (§5.4) |
| Moving/sharing an `Rc<T>`/`Weak<T>` across a worker boundary | Reject; **E4702**/**E4703** (Phase 47), never thread-safe (§5.3–§5.4) |
| `Arc<T>` where `T` is not `ThreadTransferable ∧ ThreadShareable` shared across workers | Reject; **E4702**/**E4703** (Phase 47) by the §5.4 conditions |
| `Allocator::deallocate` with a capability or `Layout` that did not originate the allocation | `trusted` contract violation (Phase 40 **E4001**/**E4002** class); never a recoverable `AllocError` (§5.1, §5.9) |
| `deallocate` of the same allocation twice; reusing a freed allocation | double free, not diagnosed statically beyond the `trusted` boundary (**E4001**/**E4002**) (§5.7, §5.9) |
| A `Hashable` implementer that omits the flattened `equals` (or declares no `Equatable` conformance) | Reject; **E2501** (Phase 24) (§3.5) |
| `Map<K,V>`/`Set<T>` with `K`/`T` not `Hashable` | Reject; ordinary generic-bound predicate failure (Phase 22/24/48), not a Phase 50 code |
| Naming `StringView` | Reject as unknown name; `StringSlice` is the single canonical spelling (§5.6) |
| Naming `BinaryHeap<T>` (or another deferred collection) in v1 | Reject as unknown name; explicitly deferred, not silently undefined (§5.8, §8.3) |
| Naming an interior-mutability cell (`Cell`/`RefCell`-like) in v1 | Reject as unknown name; v1 non-goal (§8.3, P50-08-R5) |
| Naming a library formatting protocol (`Display`/`Debug`/`ToString`) in v1 | Reject as unknown name; formatting is the frozen interpolation/`print` surface (§6.1, P50-08-R6) |
| Using `Hashable`/`Equatable` as a dynamic interface value | Reject (**E2506**, not object-safe: `Self`-typed parameter); usable as static bounds only (§3.5) |
| `Hashable::hash` called as a *generic* interface method through a bound | **E4810** if a method declares its own generics; the v1 `hash` declares none, so this case does not arise (§3.5) |
| A library import causes hidden runtime initialization | Reserved (**E5003**); not expressible, no emitter |
| A smart pointer subtypes `Ptr<T>` or inherits raw-address ops | Reject (**E5006**) |
| A `core.io`/`core.encoding` unit references `IoBuffer`/`IoBufferMut`/`IoWriteRegion`, `Array`/`String`, or any `alloc`/`std` type | Reject (**E5001**); the owned-buffer machinery belongs to `alloc.io` (§6.3.1) |
| A `core.io`/`core.encoding` unit requires heap/OS/libc; `alloc.io`/`alloc.encoding` imports `std` | Reject (**E5001**/**E5002**) (§6.3.4) |
| `std.fs` (or another `std` provider) declares its own `Reader`/`Writer`/`DecodeCodec` instead of implementing the shared protocols | Reject; one shared surface, no fork (§6.3.5) |
| An implicit error conversion between `IoError`/`DecodeError`/`FsError` (e.g. `else return` searching for a conversion) | Reject; compose explicitly with `Result.map_error` only (§6.3.3) |
| A fake `write Slice<u8>` over uninitialized spare capacity, or `IoWriteRegion.commit` invoked outside a `trusted` provider boundary | Reject; only provider-proven written bytes advance initialized length (§6.3.1) |
| A `Reader`/`Writer` returning `0` for a nonempty buffer as transient no-progress | Reject; `0` is EOF on the borrowed surface (§6.3.2) |
| A compiler-only codec primitive or a mandatory `TextReader`/`TextWriter` hierarchy | Reject; encoding is an ordinary incremental library wrapper (§6.3.1) |
| An unsupported `std` facility is requested on a target | Defined rejection/result; never a hidden `core` dependency (**E5005**) |

### 9.3 Boundary probes (Plan §7)

Failed `Weak`/`ArcWeak` upgrade (→ `none`); `Arc<T>` when `T` is not thread-shareable; allocator mismatch on deallocation; empty/nonempty range endpoints; OOM and partial container construction; a target lacking a required atomic width/operation; an invalid UTF-8 view (`Result<StringSlice, Utf8Error>`); a `Hashable` whose `hash` disagrees with `equals`; two `Map` keys equal under `equals`; `f32`/`f64` `-0.0` vs `0.0` (must hash equally) and `NaN` (unequal to itself, so not a usable `Map`/`Set` key); a `StringSlice` over an invalid byte run. **P50-06 boundaries are settled** (§3.3: empty when `start >= end`; inclusive termination never computes `end + 1`; unbounded iteration yields `none` at the domain maximum; bound descriptors are not iterable). **P50-08 boundaries are settled**: a failed weak upgrade is `none`; invalid UTF-8 is `Result<StringSlice, Utf8Error>`, never a panic; `panic` aborts without unwinding; hash/equality disagreement is an unchecked library-contract violation (not a diagnostic); signed zero hashes equally and `NaN` is a defined non-key. **P50-07 boundaries are settled** (§5.9): allocator mismatch is a `trusted` contract violation, not a recoverable error; OOM/`SizeOverflow` are recoverable via `try_*` and abort on the infallible path; a failed multi-element construction drops constructed elements and deallocates through the origin with no partial owner; zero-size allocations are defined; `get_mut` is `some` iff unique; a `Weak`/`ArcWeak` upgrade is `none` once `strong` reaches 0. **P50-09 boundaries are settled** (§6.3): a provider that cannot implement `ReadAt`/`WriteAt`/native vectored reports `IoError.Unsupported` (or the `std` module is E5005-rejected), never a silent fallback; reaching a `.Limited(n)` bound before logical completion is a `LimitExceeded` result distinct from `AllocError`; an incomplete final multi-byte sequence is `DecodeError.IncompleteInput`, not a panic; a codec `NeedOutput` with insufficient output is `DecodeError.OutputTooSmall`; `read_exact`/`write_all` report `UnexpectedEof`/`WriteZero` with the source error preserved.

### 9.4 Required test categories (Design §34)

- **Core:** `Result` extraction; `Iterator` + `while (let …)`; `Range` construction; comparison protocols; `Deref`/`DerefWrite`/`AsPtr`; `NonNull` invariant; slice helpers; atomics on supported targets; core-only freestanding build. **I3 additions:** `Deref`/`DerefWrite`/`AsPtr` receiver-access dispatch on both backends; `Deref` target uniqueness (**E2403**) across direct/inherited/diamond/class-base; the 50-R3 no-subtype relation (**E5006**); the statically-null `NonNull` rejection (**E4004**); and `Ptr<T>`/`NonNull<T>` `is_null`. **P50-06 additions:** prelude active/not-active boundaries (`Result`/`Ordering`/`Iterator` unimported vs `Equatable`/`Comparable`/`Deref`/`Range` requiring import); `Result.map_error` exemption active with no import and no lookup tier; `equals`/`compare` static dispatch with an ambiguity counterexample; `Deref` target uniqueness; the full range family construction and the empty/inclusive-max/unbounded iteration cases; `for` over a bound descriptor rejected. **P50-08 additions:** `Hashable`/`Hasher`/`DefaultHasher` in `core.hash` (import required, not prelude); `DefaultHasher implements Hasher` + `DefaultHasher.new()`; the `equals`⇒`hash` agreement law including `-0.0`/`0.0` and `NaN`; `Hashable extends Equatable` conformance (E2501); `Hasher` object safety vs `Hashable`/`Equatable` E2506; `value.hash(hasher)` through a `T: Hashable` bound is not E4810; the v1 implementer set (primitives/`String`/`StringSlice`/`[T; N]`/`Slice<T>`); the `core.iter_adapters.IteratorMethods` pack activates only on explicit import.
- **Allocation (P50-07 additions):** `Allocator`/`ThreadSafeAllocator` object safety; `Layout.new`/`Layout.array` validation (`InvalidLayout`/`SizeOverflow`); `allocate`/`deallocate` provenance (same capability, exact `Layout`); zero-size allocation; the `try_*` vs infallible split (`Err(AllocError)` vs abort); a mismatched-capability/`Layout` deallocation rejected as a `trusted` contract violation (E4001/E4002); `DefaultAllocator` vs `with_allocator` provenance; partial-construction cleanup (no leak, no partial owner).
- **`UniquePtr`:** construction, move, drop exactly once, mutable dereference, raw-pointer exposure, custom-allocator correctness and correct deallocation through the originating capability, no implicit `Ptr` subtype conversion, not `Copyable`.
- **`Rc`:** strong clone, drop decrement, weak count, `downgrade`/`upgrade` success/failure (`none`), read dereference, no automatic mutable dereference, `is_unique`/`get_mut` (`some` iff `strong == 1 && weak == 0`, else `none`), explicit `clone` not a language copy, never thread-transferable/shareable.
- **`Arc`:** atomic clone, atomic drop, `ArcWeak` behavior, `is_unique`/`get_mut`, `ThreadSafeAllocator` bound, thread-property conditions (`T: ThreadTransferable + ThreadShareable`), thread-property validation (E4702/E4703), target atomic-capability diagnostics (E4714).
- **Collections:** `Map`/`Set` bound enforcement, insert/lookup/remove/clear, deterministic iteration, `DefaultHasher` seedless determinism; exercise both ends and wraparound of `Deque`. Deferred collections are unknown names.
- **Strings:** UTF-8 construction, invalid-UTF-8 rejection (`Result<StringSlice, Utf8Error>`), trusted validated construction, `StringSlice` borrow lifetime, `String`↔`StringSlice` conversions; `StringView` is an unknown name.
- **Formatting/panic:** frozen interpolation/`print` byte-identical surface (Phase 07/08); `E0313` for a non-stringable value; `panic` aborts without unwinding.
- **I/O and encoding (P50-09 additions):** `core.io` allocation-freedom (no `alloc`/`std` reference); `Reader<E>`/`Writer<E>`/`ReadAt<E>`/`WriteAt<E>`/`Flush<E>` object safety and dynamic use for a concrete `E`; `read`/`write` short counts and the nonempty-`read` `0 == EOF` rule (no spurious zero-progress); `read_exact`/`write_all`/`read_at_exact`/`write_at_all` `UnexpectedEof`/`WriteZero`/`OffsetOverflow` with `Source(E)` preserved; `alloc.io` owned-buffer handoff (`read_buf` without zero-fill, `commit(written)` advancing initialized length by exactly the proven count, `ReadBufferError.count` preserving initialized partial input); `ByteLimit` `.Limited` exhaustion distinct from `AllocError`; `core.encoding` incremental codec step/status/domain behavior (split multi-byte sequence, incomplete final sequence, `NeedOutput`, binary vs `Utf8Text` domains); `alloc.encoding` `Decoder`/`Encoder` drive the loop; `core.io`/`core.encoding`/`alloc.io`/`alloc.encoding` layer edges (E5001/E5002); a `std.fs` provider implements the shared protocols rather than forking them.
- **Layering:** `core` does not link allocator; `alloc` does not require `std`; `std` may depend on `alloc`/`core`; `core` has no hidden libc dependency.

### 9.5 Counterexamples that must fail

1. A `core`-only build that transitively links an allocator or libc is not `core` (50-R1).
2. If `@repr(C)`-style representation similarity or an internal pointer field made a smart pointer a `Ptr<T>` subtype, 50-R3 is violated (E5006). `AsPtr` is the only raw-address exposure.
3. If an import activates a **foreign** extension pack without explicit activation, Phase 48 is violated (E5004); a pack declared by its receiver type's own module is meant to activate with that module's import (Phase 48 §5.6 rev 15).
4. An invalid `Slice<u8>` that silently becomes a valid `String` violates §5.6.
5. **Overload/extension ambiguity (P50-06).** Two active extension candidates both defining `equals` for the same receiver must not be resolved by import order, prelude status, or declaration order: the call is **E4805** (Phase 48 §5.6). An inherent `equals` (or the `implements`/interface method) resolves ahead of an extension method without ambiguity (Phase 24 §5.3 tiering); an extension still participates only when active.
6. **Prelude boundary (P50-06).** Referencing `Equatable`/`Comparable`/`Deref`/`Range` without importing `core.cmp`/`core.ops`/`core.range` is an unknown name — they are always-importable, not prelude-active. Conversely, referencing `Result`/`Ordering`/`Iterator` with no import must succeed. Adding a fourth member to the prelude (or auto-activating an extension) is **E5004**.
7. **`Deref` target uniqueness (P50-06).** A receiver with `Deref<A>` and `Deref<B>` impls has no unique target and is rejected as a conflicting implementation (**E2403**); there is no least-upper-bound or first-wins pick.
8. **`Deref` does not bypass trust (P50-06).** Using a `deref()` result to perform a raw access outside a `trusted` boundary still reports Phase 40 **E4001**/**E4002**; `Deref` neither makes `Ptr<T>` safe nor manufactures non-nullness.
9. **Operator absence (P50-06, rev 82; equality adopted rev 100).** A user type (struct/class/interface/enum) gains **no** arithmetic (`+ - * / %`), bitwise/shift or unary `~` operator; the comparison operators are the exception of revs 100/101 (`==`/`!=` dispatch to `Equatable.equals` and `<`/`<=`/`>`/`>=` to `Comparable.compare` for a conforming type, and a non-conforming type stays **E0301**). Everything outside that exception is a type error on it, with or without an `Equatable`/`Comparable`/other implementation. `Equatable`/`Comparable` are reachable only as named methods.
10. **Range bounds (P50-06).** `for i in ..n` or `for i in ..` is **E2401** (bound descriptor, not iterable). `start..end` with `end <= start` is empty (not reversed, not an error). `start..=T::MAX` must terminate at `T::MAX` (no `end + 1` overflow); `start..` ends before the domain maximum and never wraps (`253u8..` yields 253 and 254, then `none`); to include the maximum, write `start..=T::MAX` (rev 91, A50-values-protocols-03).
11. **Hash protocol (P50-08).** A `Hashable` implementer that omits `Equatable` fails conformance (Phase 24). Using `Hashable`/`Equatable` as a dynamic interface value is **E2506** (not object-safe); `Hasher` is the only one of the three usable as a value. A `hash` method that declares its own generics would hit **E4810** through a bound and is not the v1 shape.
12. **Collection scope (P50-08).** Naming an ordered `BTreeMap`/`BTreeSet`, `LinkedList`, `BinaryHeap`, `StringBuilder`, or `ByteBuffer` in v1 is an unknown name (explicitly deferred, §5.8/§8.3). A `Map`/`Set` with a non-`Hashable` key/element is a generic-bound failure, never a silent fallback hasher.
13. **String-view name (P50-08).** Naming `StringView` is an unknown name; `StringSlice` is the single canonical spelling (§5.6). A `StringSlice` constructed from invalid bytes without validation/`trusted` violates the §5.6 invariant.
14. **Interior mutability (P50-08).** A v1 `Cell`/`RefCell`-like type is an unknown name; mutating a stored `Map`/`Set` key through the container, or mutating an aliased `Rc<T>`/`Arc<T>` other than through uniqueness-gated `get_mut`, is rejected (§5.3–§5.4, §8.3).
15. **Formatting/panic (P50-08).** A v1 `Display`/`Debug`/`ToString` protocol or a `core.fmt`/`alloc.fmt` module is an unknown name; formatting is the frozen interpolation/`print` surface, and a non-stringable value is **E0313**. `panic` must abort without unwinding — code that assumes destructors run on the panic path is invalid.
16. **Allocator provenance (P50-07).** Deallocating through a capability other than the allocating one, or with a `Layout` that did not originate the allocation, is a `trusted` contract violation (Phase 40), not a recoverable error; a library owner can never do this because it deallocates only through its stored capability (§5.1, §5.9). An owning allocation that silently routes free through a single global allocator (ignoring the stored capability) violates §5.1.
17. **OOM boundary (P50-07).** A `try_*` operation that proceeds on allocation failure, or an infallible operation that returns a partially initialized owner instead of aborting, violates §5.7/§5.9. A failed multi-element construction that leaks constructed elements or leaves a reachable partial value violates §5.7.
18. **`Rc`/`Arc` copy and alias (P50-07).** An implicit language copy of an `Rc`/`Arc`/`UniquePtr` (rather than `move`/`clone`) is a type error (not `Copyable`). `get_mut` returning `some(write T)` while `strong > 1` or `weak > 0`, or an implicit writable dereference of an aliased `Rc`/`Arc`, violates §5.3–§5.4/§5.9. Thread-sharing an `Rc`/`Weak` or an `Arc<T>` whose `T` is not `ThreadTransferable ∧ ThreadShareable` is a Phase 47 rejection (E4702/E4703), never a silent allowance.
19. **I/O ownership (P50-09).** Putting `IoBuffer`/`IoBufferMut`/`IoWriteRegion` in `core.io` (so `core` reaches an `alloc`-owned backing buffer) violates 50-R1 (E5001). A `std.fs`/`std.process` module that declares its own `Reader`/`Writer`/`DecodeCodec` instead of implementing the `core.io`/`core.encoding` protocols forks the surface. A fake `write Slice<u8>` over uninitialized capacity, or `commit(written)` invoked outside a `trusted` provider boundary, violates §6.3.1. A provider that surfaces transient no-progress as `0` on a nonempty borrowed `read` violates the EOF rule.
20. **Error composition (P50-09).** Implicitly converting an `IoError`/`DecodeError` into an application error (rather than an explicit `Result.map_error`) violates §6.3.3; `else return` never searches for arbitrary conversions. Treating an I/O/codec error enum as separately `@must_handle` (rather than the `Result.Err` payload) violates the Phase 46 integration. Treating `alloc.string`'s `Utf8Error` and `core.encoding.DecodeError` as interchangeable without an explicit mapping violates the domain separation.

---

## 10. Cross-phase changes and implementation increments

### 10.1 Cross-phase alignment before freeze (Plan §5)

| Existing owner | Retained or proposed change |
|---|---|
| Phase 24 (interfaces/method lookup) | Retain receiver and activation rules; specify protocol/extension additions without silently changing lookup precedence. P50-06 residuals requiring a future Phase 24 revision: associated types for the `Deref` target (P50-06-R1) and operator overloading (P50-06-R2). |
| Phase 37 (drop/relocation) | Retain ordinary lifecycle for `UniquePtr`, `Rc`, `Arc`, `String`, `Array`; the copy semantics deferred to P50-07 are now resolved (owning handles are not `Copyable`; refcounted duplication is explicit `clone`). A `Copyable` override for owning handles is **P50-07-R4** (the language move semantics already refuse an implicit copy of a `NeedsDrop` value). |
| Phase 40 (trusted/raw pointers) | Retain the raw-pointer safety boundary and the `trusted` raw operations; `Deref` does not make `Ptr<T>` safe implicitly; Phase 40 retains raw-pointer authority. `Layout`'s shape is Phase 40 §3, but its **aggregate is a frozen Phase-41 deferral not implemented in Phase 40**; `alloc.allocator` supplies it (§5.1) and Phase 41 consumes it. A mismatched allocator deallocation is a Phase-40 `trusted` contract violation. |
| Phase 45 (globals/init) | Retain no hidden runtime module initialization. |
| Phase 46 (enums/extraction) | Use its `Result` and `@must_handle` contract; revise that frozen phase first if a library definition changes observable behavior. |
| Phase 47 (frozen async) / Phase 48 (frozen spec) | `Arc`'s thread conditions are now fixed (§5.4): transferable/shareable iff `T: ThreadTransferable ∧ ThreadShareable`, with `Arc` requiring a `ThreadSafeAllocator`; `Rc` is never thread-safe. The **positive** thread-property assertion mechanism that lets the library (not the structural raw-pointer derivation) declare this **landed as Phase 47's `@thread_safe`** (rev 43; **P50-07-R3** closed); extension activation is unchanged. The historical fixed-array draft numbering must not overwrite frozen async Phase 47. |
| Phase 27 (interface values/object safety) | Retain the object-safety rule; `Hasher`, `Allocator`, and `ThreadSafeAllocator` are object-safe and used as values, while `Hashable`/`Equatable` (a `Self`-typed `equals` parameter) are static-bounds-only (**E2506** at dynamic value formation). The `alloc` capability handle must not impose GC-traced storage on `alloc`/`core` values — **P50-07-R1**. No rule change (§3.5). |
| Phase 07 / Phase 08 (formatting) | v1 formatting is the already-frozen template-interpolation and `print` surface (Phase 07 §4.8 / Phase 08 §5.10; **E0313** owner Phase 03); Phase 50 adds no second formatting mechanism. No frozen edit (§6.1). |
| Phases 49, 51, 53 | Rich types have no implicit C ABI; the I/O protocols have one owner, fixed by **P50-09** (§6.3: `core.io`/`core.encoding` + `alloc.io`/`alloc.encoding`, `std` providers consume them); Public ABI projections are separate decisions. |
| Phase 54 (adopted spec draft) | Consume fixed-array layout/identity and the P54-11/C3 owning-`Array<T>` migration boundary. |

**These revisions are not performed here.** Any frozen-phase revision required to align with Phase 50 is recorded in `docs/plans/CHANGELOG.md` with synchronized revision/status banners before code follows (`AGENTS.md`). At Revision 8 no frozen phase is edited: the P50-06 resolution is written entirely inside Phase 50's own library surfaces (the prelude, `core.cmp`/`core.range`/`core.ops`) using only frozen Phase 24/46/48 mechanisms; the P50-08 resolution reuses frozen Phase 03/07/08/24/27/46/48 mechanisms (`core.hash` declarations, `StringSlice`, the v1 collections, formatting/panic policy); the P50-07 resolution reuses frozen Phase 22 (type-only monomorphization, so identity is runtime-carried), Phase 24 (default methods), Phase 27 (object-safe interfaces), Phase 37 (lifecycle/relocation), and Phase 40 (`Layout`, `trusted`); and the P50-09 resolution reuses frozen Phase 24 (generic interfaces as the associated-error spelling), Phase 27 (object safety), Phase 40 (`trusted` `commit`), and Phase 46/48 (`Result`/`@must_handle`/`map_error`). The residual sub-points **P50-07-R1…R6** and **P50-09-R1…R6** record the mechanisms that a future Phase 24/27/36/37/40/47/51/runtime revision must supply (§8.4).

### 10.2 Implementation increments

| Increment | Content | Prerequisite / status |
|---|---|---|
| **I1 — layers + prelude** | §2 layer graph/forbidden edges/no-hidden-init/target availability; the fixed prelude membership/activation; E5001–E5005; §9.4 layering tests | Pré-requisitos e estado de implementação: ver [status §6](../status/phase-50.md#6-incrementos); texto original em §7. |
| **I2 — values and protocols** | §3 `Result`/comparison/`Range` family/`Iterator`; `core.hash` `Hashable`/`Hasher`/`DefaultHasher`; reuse Phase 03/46/48; E5004 activation; §9.1/§9.4 core tests | Pré-requisitos e estado de implementação: ver [status §6](../status/phase-50.md#6-incrementos); texto original em §7. |
| **I3 — memory foundations** | §4 `core.mem`, `Ptr`/`NonNull`, `Deref<T>`/`DerefWrite<T>`/`AsPtr<T>`, trusted/provenance; E5006; §9.4 pointer tests | Pré-requisitos e estado de implementação: ver [status §6](../status/phase-50.md#6-incrementos); texto original em §7. |
| **I4 — owning storage** | §5 allocator (`Allocator`/`ThreadSafeAllocator`/`DefaultAllocator`/`Layout`/`AllocError`), `UniquePtr`/`Rc`/`Weak`/`Arc`/`ArcWeak`/`Array<T>`/`String`/`StringSlice`, `Map`/`Set`, drop/failure/OOM/UTF-8, provenance; consume Phase 54; §9.2–§9.4 tests | Pré-requisitos e estado de implementação: ver [status §6](../status/phase-50.md#6-incrementos); texto original em §7. |
| **I5 — hosted/io** | §6 `std` errors/panic, no import-time work, `core.io`/`core.encoding` + `alloc.io`/`alloc.encoding` contract; Phase 51 handoff | Pré-requisitos e estado de implementação: ver [status §6](../status/phase-50.md#6-incrementos); texto original em §7. |

Ordering rationale: I1 fixes the graph all other increments obey; I2 supplies the value/protocol surface I3–I5 consume; I3 precedes I4 (owning storage builds on memory foundations); I5 hands the hosted boundary to Phase 51. With P50-06 closed at rev 2, P50-08 at rev 4, P50-07 at rev 6, and P50-09 at rev 8, the resolved decision slices are unblocked (I1 prelude, I2 comparison/range/hash/adapters, I3 `Deref`, I4 names/scope/allocator/OOM/copy, and I5 I/O ownership); I3 `swap`/`replace` signatures were frozen at rev 19; I4 owning types remain. I4's implementation mechanisms (**P50-07-R1/R2/R4/R6**) and I5's **P50-07-R2** binding and **P50-09-R2/R4** mechanisms, plus the thread-property assertion **P50-07-R3** and lifetime refinement **P50-07-R5**, are tracked §8.4; each API slice is frozen with its diagnostics and conformance cases (Plan §8; ENG-1.3).

> _Estado de implementação: ver [status](../status/phase-50.md#7-movido-da-spec)._

---

## 11. Acceptance (DoD)

1. §2 specifies the layer graph, prohibited dependencies, bootstrap/no-hidden-init, prelude, and target availability with condition/stage/subject cases.
2. §3 reuses the frozen Phase 03/46/48 surfaces for `Result`/comparison/range/iterator without redefining them, fixing the P50-06 comparison/range declarations and the P50-08 `Hashable`/`Hasher` declarations (§3.5) and iterator-adapter pack (§3.4); no naming remains provisional.
3. §4 fixes the `core.mem`/`Ptr`/`NonNull`/`Deref<T>`/`DerefWrite<T>`/`AsPtr<T>` placement, trusted/provenance boundary, and the no-subtype rule, with Phase 40 retaining raw-pointer authority.
4. §5 fixes owning-storage layer placement and contracts (`UniquePtr`, `Rc`/`Weak`, `Arc`/`ArcWeak`, `Array<T>`, `String`, `StringSlice`, `Map`/`Set`), the P50-07 allocator interface/capability/identity, OOM policy, and `Rc`/`Arc` copy/mutable-access/thread rules with provenance and failure/alias truth tables (§5.1–§5.4, §5.7, §5.9), and consumes the adopted Phase 54 layout/identity.
5. §6 fixes the `std` errors/panic policy (`panic` aborts, no unwinding), the v1 formatting surface (frozen interpolation/`print`), no import-time work, and the concrete `core.io`/`core.encoding` + `alloc.io`/`alloc.encoding` contract Phase 51 consumes (ownership, shared protocols, associated error types, dependency graph; P50-09, §6.3).
6. E50xx (**E5001–E5006**) is allocated, verified unused, and registered; reused owner codes are attributed.
7. The Plan §6 invariants, the frozen decisions P50-01–10, the residual sub-points (P50-06-R1…R5, P50-07-R1…R6, P50-08-R1…R9, and P50-09-R1…R6) are recorded; **P50-09 is resolved (§6.3/§8.4) and no OPEN decision remains**.
8. Positive, negative, boundary, and counterexample conformance cases and the cross-phase alignment table are recorded without editing any frozen phase.
9. The staged increments I1–I5 are recorded.
