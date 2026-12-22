# Phase 20 — `managed` + Strict Memory

> **Revision:** 12 · **Spec:** frozen
> **Implementation status:** Partial (rev 12, I1/I2 implemented: safe no-GC view calls use conservative retention summaries; returned loans stay active; unknown/retaining targets remain E2005) - details: [`docs/status/phase-20.md`](../status/phase-20.md)
> **Dependencies:** Phase 19
> **Inputs:** MIR + storage intent + compilation mode
> **Outputs:** explicit `managed` storage handling, `--strict-memory` enforcement, remediation diagnostics
> **Estimate:** 2 weeks

<!-- revision-notes -->
> **Revision:** 12 (frozen, 2026-11-25; I1/I2; implemented): A Slice argument is legal under no-GC when all resolved callees prove no retention beyond the call, except a loan explicitly propagated in their return value. The caller must keep every such source alive until the result last use. Unknown callees or retention in program storage or escaping captures remain E2005. Read-only use and in-place writes are permitted; lifetime/access violations retain their existing diagnostics.

> **Revision:** 11 (frozen) - rev 11 (2026-11-20, Phase 54 54-B1; **specified, not implemented**): §13's level 2 is rewritten. Level 2 is **ownership by type**, not an alias analysis: an owned `[T]`, `String` or library owner is legal in a binding, field, collection element, argument by value and `return` because it is non-`Copyable` and its drop releases it; views keep the level-1 rule (a `Slice<T>`/`string` handle that is not an owner stays restricted to non-retaining reads in the creating statement and any transfer is E2005); the `[T]` literal is an owner and stops being an E2005 candidate (its `Format`/`StringClone` elements remain E2005); a named-owner view argument (`sort(write xs)`) remains E2005 until callee-retention summaries exist. The emitted-code assertion keeps the `tn_alloc`/`tn_dealloc` pairing. §12's open item and the level-2 test sentence follow. No Rust is part of this revision.
>
> **Revision:** 10 (frozen) - rev 10 (2026-11-20, spec change; **specified, not implemented**): §13 gains `assert_no_leak` (rev 10): a `core.testing` function that compares allocations with frees for the default
> allocator and exists only in the no-GC mode; in a collecting build it is the new **E2006**, never a silent pass. The
> counters it reads are Phase 18 §14. The no-GC mode itself is unchanged and implemented. Nothing about `assert_no_leak`
> is implemented; the class stays Partial.
>
> **Revision:** 9 (frozen) - rev 9 (2026-11-20, spec change; **level 1 implemented**): §13 item 4 now defines level 1 as the **consumed temporary**: a compiler-allocated temporary (template/concatenation, `string.clone`, a slice literal/repetition) is legal only while its whole value stays in the statement that creates it and every use is a **non-retaining read** (`print`/`println`, `len`, indexing or comparison); the buffer is released after the last use, and the formatter releases its intermediate concatenation buffers. A binding, a field/aggregate constructor, a call argument, a `return`, a global or a loop operand remains **E2005**. The `Heap + Owned` promotion (including the P15.5.1b frame-bound promotion) is legal: the local is the owner and its drop releases the block. The levels are **not a switch**: level 1 is the mode's behavior, and level 0 survives as the rule "what is not proven safe is E2005". Level 2 (escape analysis of a bound local, callee-retention summaries, collections and returns) is deferred until Phase 54 54-B1 provides an owned string/slice type; A16-15 and A41-09 are verified closed and are no longer the blocker. Item 8's emitted-code assertion is the level-1 pairing (`tn_alloc`/`tn_alloc_desc` with `tn_dealloc`). The escape fixtures are the soundness test.
>
> **Revision:** 8 (frozen) - rev 8 (2026-11-20, spec change; **stage 0 implemented**): the runtime variant is chosen by the **root package** or `--no-gc`, so when it is collector-free **every source in the build** is compiled under the mode (a dependency cannot opt out of the runtime it links); a dependency that declares `no_gc` under a collecting root is still diagnosed in its own sources. Stage 0 lands E2004 + level-0 E2005, the `semantics.no_gc` key, the `--no-gc` flag, the `TN_NO_GC` runtime and `print`/`println` without a temporary string; the `@global_allocator` declaration and facade forwarding are Phase 44 rev 30; level 1 remains.
>
> **Revision:** 7 (frozen) - rev 7 (2026-11-20, spec change; **specified, not implemented**): §13 is rewritten around a **global allocator**. The mode's promise is stated (an owned acyclic value is released at its drop point, a compiler temporary at the end of its statement, an `Rc` cycle leaks). **E2005** means an allocation that still resolves to the collector or has no deterministic owner at the current **level**: level 0 keeps temporaries as E2005, level 1 legalizes them and is blocked on A16-15 and A41-09. Default-allocator constructors are legal under `no_gc` because the global allocator is the system one. E2004 is unchanged. The explicit-only tier is reserved. Phase 18 rev 9, Phase 32 rev 10, Phase 41 rev 16, Phase 44 rev 29 and Phase 50 rev 108 carry the rest.
>
> **Revision:** 6 (frozen) - rev 6 (2026-11-20, spec change; **specified, not implemented**): §13 adds the **no-GC mode**: `semantics.no_gc` (package) or `--no-gc` (build-wide override). In the mode the program never allocates through the collector; a collector-managed construct is **E2004** and any other collector-backed allocation is **E2005**, over the lowered MIR. It subsumes strict mode (an implicit promotion is E2004, not E2001) and does not change §5-§9 for programs outside the mode. Phase 18 rev 8 (collector-free runtime), Phase 44 rev 28 (the `no_gc` key) and Phase 50 rev 107 (library) carry the rest.
>
> **Revision:** 5 (frozen) - rev 5 (S25, 2026-11-15): the strict-memory mode is a **package declaration**, not only an invocation. `package.tn.json` may carry `"semantics": { "strict_memory": true }`, and the mode then applies to that package's sources: the implicit managed fallback is **E2001** there, while a package that does not declare it keeps the **P1900** perf note. The predicate is per **source file**, so a dependency pulled into the same compilation is judged by its own declaration, and a source that belongs to no package (the standard library) keeps the note. `--strict-memory` remains a build-wide **override**: it can only turn the mode on for every package. The switch's semantics do not change - §5, §6 and §9 item 2 apply unchanged, now per package. Tests `crates/driver/tests/packages.rs::strict_memory_is_a_package_declaration`; CHANGELOG 2026-11-15.
>
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 4 (frozen) — rev 4 (A20-05): **N2002** (normalisation of `managed`/`access` ordering) has no emitter and is reserved; **N2003** is emitted for every explicit `managed` binding. No behaviour change.
>
> **Revision:** 3 (frozen) — rev 3 is a **clarification** (A20-02/A20-05): **v1
> has no non-manageable type**. Every value can live in the traced heap, so
> `managed` constrains **storage**, not the type. P20.4.p1 therefore has no
> "type cannot be managed" error branch, and the N2003 note marks **every**
> explicit `managed` (both modes) with the `Heap + Traced` decision.
>
> The same revision records the observable effect. `managed` is **recorded in
> the storage decision** — the `Heap + Traced` choice is what
> `--explain-memory` renders. For a value **without a heap representation** —
> a scalar — v1 does **not** change the physical storage: the difference is
> not observable in the program, and allocating a GC box per `managed` scalar
> would cost codegen with no language effect. (This is the storage note that
> closes the A20-02 residual about codegen not reading `LocalDecl.storage`.)

> **Revision:** 2 (frozen) — rev 2 scoped the strict-memory promise (P20.6.1) to
> the Phase 19 storage decisions; runtime/stdlib allocations of `Heap + Owned`
> values are outside v1 strict mode.

</details>

---

## 1. Objective

Expose an explicit **managed storage constraint** (`managed`) and a compilation mode (`--strict-memory`) that forbids implicit GC fallback. This gives users control over determinism and latency without changing the type system — `managed` constrains **storage**, not type.

---

## 2. Scope

**In scope**
- Semantic handling of the `managed` keyword (a storage constraint).
- The strict-memory policy: no implicit promotion/copy - declared per package
  (`semantics.strict_memory`, rev 5) with `--strict-memory` as a build-wide override.
- Remediation diagnostics.
- Syntax resolution for combinations (`let managed [read|write|move] x`).

**Out of scope**
- New storage strategies.
- Explicit opt-in syntax beyond `managed` (final ordering is open).
- Concurrency/atomics.

---

## 3. Data model

<a id="P20.3.u1"></a>
<a id="P20.3.u2"></a>

```text
StorageIntent = Managed                       // from Phase 1

CompileMode = Default | StrictMemory

StoragePolicy = {
  mode: CompileMode,
  allow_implicit_traced: bool,     // Default: true; Strict: false
  allow_implicit_copy: bool,       // Default: true; Strict: false
}
```

---

## 4. Interfaces

<a id="P20.4.u1"></a>
<a id="P20.4.u2"></a>

```text
resolve_managed(body, intent) -> decision
enforce_strict(promotions, policy) -> List<Diagnostic>
```

**Postconditions**

<a id="P20.4.p1"></a>

- A `managed` binding is always `Heap + Traced`. In v1 **no type is non-manageable** — every value can live in the traced heap — so there is no "type cannot be managed" error path; `managed` constrains storage, not the type (rev 3).

<a id="P20.4.p2"></a>

- In strict mode, no implicit promotion/copy occurs.

<a id="P20.4.p3"></a>

- Remediation is provided for every strict-mode error.

---

## 5. Algorithm

<a id="P20.5.1"></a>

### 5.1 `managed` semantics
```text
if binding.storage == Managed:
    decision = { location: Heap, lifetime: Traced }
    reason = ManagedRequested
```
- `managed` is a **constraint/preference** on storage, never a type. `let managed state = State()` means `Type: State, Access: Owner, Storage: Managed/Traced`.

<a id="P20.5.1c"></a>

- In v1 **no type is non-manageable**: every value, including an `i32`, can live in the traced heap. `managed` restricts **storage**, not the type, so `let managed n = 1` is legal (`Heap + Traced`) and the N2003 note records the selection. The selection is **recorded in the storage decision** (visible in `--explain-memory`); for a value without a heap representation — a scalar — v1 does **not** change the physical storage, because the difference is not observable in the program, and a traced GC box per `managed` scalar would cost codegen with no language effect (rev 3).

<a id="P20.5.1b"></a>

- `managed` does not change ownership or access; a `managed read` combination is resolved by precedence (frozen order below).

<a id="P20.5.2a"></a>
<a id="P20.5.2b"></a>
<a id="P20.5.2c"></a>

### 5.2 Syntax ordering
Both `managed` and `access` are optional prefixes on `let`/`param`. Frozen resolution order: `storage` before `access` (`let managed read x`). If the parser accepted `let read managed x`, the analyzer normalizes it and emits a `Note` (not an error) during a transition period; the canonical form is `managed read`.

<a id="P20.5.3"></a>

### 5.3 Strict mode
```text
policy = StrictMemory -> allow_implicit_traced = false, allow_implicit_copy = false
for each promotion from Phase 19:
    if promotion is implicit: error E2001 with remediation
```
E2001 text matches the design §16:
```text
error:
  `state` requires managed storage.

  implicit GC fallback is disabled.
```
Remediation NOTE suggests one of:
- annotate with `managed` explicitly,
- restructure so lifetime is provable (`read`/`write` or owned),
- use owned storage (if single-owner).

<a id="P20.5.4"></a>

### 5.4 Interaction with explicit `managed`
An explicit `managed` binding is **not** an implicit fallback; strict mode permits it. The error is only for values that would be **silently** promoted.

### 5.5 Policy matrix (frozen)

<a id="P20.5.5a"></a>
<a id="P20.5.5b"></a>
<a id="P20.5.5c"></a>
<a id="P20.5.5d"></a>
<a id="P20.5.5e"></a>

| Situation | Default | Strict |
|---|---|---|
| Explicit `managed` | allowed | allowed |
| Unprovable lifetime, traced promoted | allowed + note | **error E2001** |
| Managed→local copy | allowed + note | **error E2001** |
| Managed→local promote | allowed + note | **error E2001** |
| Deterministic stack/owned | allowed | allowed |

---

## 6. Invariants

<a id="P20.6.1"></a>

1. Strict mode never silently **selects traced storage** for a value: every promotion decided by Phase 19 (§5.5) is an error. Allocations made by the runtime or the standard library for values the storage analysis classifies as `Heap + Owned` (`string`/`Format`, slices, `Array<T>`, `tn_default_alloc`) are out of scope of v1 strict mode.

<a id="P20.6.2"></a>

2. The same program compiles in default mode and errors in strict mode when fallback is required.

<a id="P20.6.3"></a>

3. `managed` affects storage only.
4. Explicit `managed` is permitted in both modes.
5. Every strict error has remediation.

---

## 7. Diagnostics

<a id="P20.7.E2001"></a>
<a id="P20.7.N2002"></a>
<a id="P20.7.N2003"></a>

| Code | Meaning |
|---|---|
| E2001 | implicit GC fallback disabled; value requires managed storage |
| N2002 | reserved (rev 4; no emitter) `Note`: normalization of `managed`/`access` ordering |
| E2004 | (rev 6, no-GC mode) a construct needs collector-managed storage |
| E2005 | (rev 12, no-GC mode) collector-backed allocation, unproved deterministic lifetime, or a view call without a non-retention proof |
| E2006 | (rev 10) `core.testing.assert_no_leak` in a collecting build; it exists only in the no-GC mode (§13) |
| N2003 | `Note`: explicit managed storage selected — emitted for **every** explicit `managed` binding (both modes), recording `Heap + Traced` |

---

## 8. Test plan

<a id="P20.8.1"></a>
<a id="P20.8.2"></a>
<a id="P20.8.3"></a>
<a id="P20.8.4"></a>
<a id="P20.8.5"></a>

| Category | Cases |
|---|---|
| run-pass | `let managed state = State();` compiles in both modes |
| run-pass | traced fallback compiles + note in default mode |
| compile-fail | the same fallback fails with E2001 in strict mode |
| snapshot | E2001 message and remediation |
| unit | policy matrix; explicit managed exempt from strict |

---

## 9. Acceptance (DoD)

1. `managed` is a storage constraint with no type-system effect.
2. The strict-memory mode (a package's `semantics.strict_memory`, or `--strict-memory` for the whole build) forbids implicit promotion/copy and emits E2001 + remediation.
3. Default mode compiles and explains the same program.

<a id="P20.9.4"></a>

4. Policy matrix implemented and tested.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Ambiguity of implicit vs explicit | Frozen policy matrix. |
| Ordering syntax churn | Normalize both orders; canonical form documented. |
| `managed` mistaken for a type | Explicit docs and a test that `Managed<T>` is rejected. |

---

## 11. Frozen decisions

1. `managed` is storage, not type.
2. Canonical order `managed` then `access`.
3. Strict mode disables implicit traced promotion and implicit copy.
4. Explicit `managed` is allowed in both modes.
5. E2001 wording and remediation.

## 12. Open decisions

- Final surface syntax for combined intents.
- Custom allocation control: **specified in §13** (rev 6) as the no-GC mode; the owner of `class`, `string` and slice values that **outlive the statement** in a mode that allows them stays open. Level 1 (rev 9) releases only the consumed temporary; level 2 is **specified** by rev 11 as ownership by type (Phase 54 rev 17 54-B1), and its implementation is pending.
- Async/concurrency interaction (future).

---

## 13. No-GC mode (rev 6, rewritten in rev 7)

<a id="P20.13.1"></a>
1. **Declaration.** A package declares `"semantics": { "no_gc": true }` (Phase 44, boolean only); `--no-gc` turns the mode on for the whole build and can only turn it on. The mode is per **source file**, judged by the declaration of the package that owns it, exactly like `strict_memory` (§5.3, rev 5); a source that belongs to no package (the standard library) is not diagnosed in itself, its allocations are diagnosed at the user call that instantiates it. The **runtime variant** of Phase 18 §13 is chosen once per build: when the root package declares `no_gc` or `--no-gc` is given. A dependency that declares `no_gc` under a root that does not is still diagnosed in its own sources, and links against the collecting runtime. **Rev 8:** when the runtime variant is collector-free, every source in the build is compiled under the mode — a dependency cannot opt out of the runtime it links by omitting the declaration.
<a id="P20.13.2"></a>
2. **The promise.** In the mode nothing is collector-managed and memory is released deterministically:
   - an **owned, acyclic value** is released at its drop point by its owner, through the allocator the owner holds (Phase 50 §5.1);
   - a **temporary the compiler allocates** for a statement (a template string, a string conversion, an array literal that lowers to a block) is released after its last use in that statement, including the formatter's intermediate concatenation buffers (level 1, item 4);
   - an **`Rc`/`Arc` cycle leaks**; the language documents it and offers no weak reference in v1;
   - **nothing is released twice or left to a collector**; a value the compiler cannot release deterministically is a compile error (items 3 and 5).
<a id="P20.13.3"></a>
3. **E2004 - a construct needs collector-managed storage.** Constructing a `class` value or holding a class handle that owns its object; `managed` (explicit or implicit); an escaping closure; boxing into `unknown`; an owned interface value whose concrete type is a class. The note names the alternative: a `struct` with value semantics, `UniquePtr<T>`/`Rc<T>`, or a borrowed `read`/`write` value. In the mode an implicit promotion is **E2004**, not E2001 (the mode subsumes strict mode), and the N2003 note for an explicit `managed` is replaced by E2004.
<a id="P20.13.4"></a>
4. **E2005 and the two levels.** E2005 is an allocation that **resolves to the collector** or has **no deterministic owner at the current level**. The check runs over the lowered MIR, after storage decisions and monomorphization, so it follows what the program does and not what an analysis reports (an array literal that lowers to a block allocation is E2005 even where `--explain-memory` says `stack/local`).
   - **Level 1 (rev 9; qualified by rev 11).** A compiler-allocated **temporary** is legal while its **whole value stays inside the statement that creates it** and every use is a **non-retaining read**: `print`/`println`, `len`, indexing or comparison. The buffer is released after the last use with `tn_dealloc` (Phase 18 §13); a slice drops its elements first, and the formatter releases its intermediate concatenation buffers. The temporary is rejected with **E2005** if its value is **transferred**: bound to a `let`, stored in a field or aggregate constructor, passed as a call argument, returned, stored in a global, or used as a loop operand. Those transfers make a copy of the `Copyable` handle (S17, Phase 54 rev 8) that can outlive the statement, so releasing the buffer would leave a dangling alias; the note names the owned alternatives (`String`, an `Array` with an explicit allocator). Rev 11/54-B1: the owned `[T]` literal is handled by the level-2 bullet (it is an owner and is not an E2005 candidate); this bullet's release rule applies to a `string` handle and to a view that is not an owner.
   - **`Heap + Owned` is legal**, including the P15.5.1b frame-bound promotion: the local is the owner, and its drop point releases the value and the block itself with `tn_dealloc` (the backend emits the paired release). A `Heap + Owned` local that a `return` names directly is released after the return value is loaded.
   - **Level 0 survives as the rule, not a switch.** There is no `memory_level` setting: level 1 is the mode's behavior, and "what is not proven safe is E2005" is the boundary. The remaining E2005 cases are the **escape** transfers above, an explicit `GcAllocator`, a collector-backed `@global_allocator` (Phase 44 §24), and a value whose release needs an ownership rule the type does not provide.
   - **Level 2 - ownership by type (rev 11, implemented; view calls extended by rev 12).** Level 2 is not an alias analysis: it follows the **type**. An owned `[T]` (Phase 54 rev 17 `54-B1`), an owning `String` (Phase 50 §5.6) or another library owner is **legal** in a binding, a field, a collection element, a by-value argument and a `return`, because it is non-`Copyable` and its drop releases the value; no callee-retention summary is needed for an owner. **Owner-backed views use the rev-12 call rule**: passing a view to a non-retaining callee is legal, including a result that carries a tracked loan; unknown or retaining callees remain E2005. This does not permit a fresh string temporary to escape its creating statement. The `[T]` literal is an **owner** and stops being an E2005 candidate (the drop elaboration releases it); its `Format`/`StringClone` **elements** remain E2005, because the owned slice would retain a `string` pointer that level 1 freed. A **named-owner view argument** (`sort(write xs)` with a named `[i32]`) remains E2005 until callee-retention summaries exist; the language conversion is legal and only the mode's level-1 view rule rejects it. A16-15 (`return <local with a destructor>`) and A41-09 (library views) are **closed** and are no longer blockers; the escape fixtures remain the soundness test.
   - The primary span is the construct in the user's source. For an allocation reached **inside a library body**, the span is the outermost call in user source and a note names the library function (the rule of E2505 for a stdlib requirement).
<a id="P20.13.5"></a>
5. **Library allocation.** The standard library's owners (`Array`, `String`, `Map`, `Set`, `UniquePtr`, `Rc`, `Arc`) keep their allocator capability (Phase 50 §5.1). In the mode a constructor that binds the default allocator (`new`, `with_capacity`, `try_new`, ...) is **legal**: `DefaultAllocator` forwards to the program's **global allocator** (Phase 50 §5.11), which is `SystemAllocator` unless declared otherwise. A constructor taking an allocator (`with_allocator`, `try_with_allocator`) is accepted for any allocator the program supplies. The global allocator of a program in the mode must not be collector-backed (E2005 at its declaration).
<a id="P20.13.6"></a>
6. **Printing does not allocate.** `print` and `println` of a scalar, `bool` or `string` lower to the runtime's scalar print helpers and, for `println`, a second call for the line break; they must not build a temporary string. A template string or a concatenation passed to `print`/`println` is a **consumed temporary** of level 1 (item 4) and is legal; one bound to a local is the escape case and stays **E2005**. (Before this revision `println(x)` lowered through the template formatter, which allocates.)
<a id="P20.13.7"></a>
7. **Regions.** A `region { }` block is accepted in the mode. Phase 21 is Partial and an allocation inside a region is still an allocation: it is diagnosed under items 3-5 and does not become legal.
<a id="P20.13.8"></a>
8. **Emitted-code assertion.** For a build in the mode the driver asserts the emitted code references no collector API (`tn_gc_*`) and permits the compiler's allocation entry points (`tn_alloc` for an owned heap local, `tn_alloc_desc` for a slice literal) only when they are **paired with `tn_dealloc`** by the lowering (level 1, item 4: the release is a real free; Phase 18 §13). The `tn_default_alloc*` hooks are the **facade** of Phase 50 §5.11: under `TN_NO_GC` they are served by the system allocator (Phase 18 §13 item 3), so a library owner that calls them is not a collector reference; a collector-backed `@global_allocator` is E2005 at its declaration. A violation is the internal diagnostic **E9003** (a backend invariant, never a user error), so a gap in the checks is caught by every test instead of by a leak.
<a id="P20.13.9"></a>
9. **Reserved: the explicit-only tier.** A further tier in which any use of the global allocator is E2005 (every allocation names its allocator, the Zig discipline) is **reserved** as a boolean `semantics` key and **not specified**. Trigger: the freestanding profile (Phase 51). The diagnostic mechanism is item 4's.
<a id="P20.13.10"></a>
10. **Not in scope of the mode.** It does not make leaks impossible: memory allocated through the program's own `Allocator` is released only if the owner's drop runs and that allocator's `deallocate` releases (Phase 50 §5.10). It does not specify the lifetime of an escaping `class` handle in a mode that would allow it (open: unique-by-default handles with `Rc`/`Arc` for sharing is the recommendation, implicit reference counting is not adopted), what `Drop` on a class means (today it is accepted and never runs), a freestanding runtime without libc, or the real deterministic release of `Heap + Owned` in the collecting mode (Phase 16 §11.6). The release of a `string`/slice value that **outlives its statement** (a bound local, a collection element, a return) is **level 2**, specified by rev 11 as ownership by type (Phase 54 rev 17 54-B1); the implementation is pending. Level 1 releases only the consumed temporary and the `Heap + Owned` owner.

**Tests.** Compile-fail: one fixture per E2004 construct (class, `managed`, escaping closure, `unknown`, class-backed owned interface); one per **escape transfer** of a level-1 temporary (a binding, a field/aggregate constructor, a call argument, a `return`, a loop operand), which is the soundness test of the boundary; and an explicit `GcAllocator` or a collector-backed `@global_allocator` (E2005). Compile-pass: `print`/`println` of a template, a clone and a non-scalar; a slice temporary read by `len` or an index; a frame-bound `Heap + Owned` value; a program using `Array.new()`, `String`, `UniquePtr`, `Rc`, `Arc`, `Map` and `Set` under the system global allocator with allocations equal to frees, and the same program with a user `Allocator` (an arena) through `with_allocator`; the emitted-code assertion (item 8) on every compile-pass fixture; `--no-gc` and `semantics.no_gc` selecting the same behavior; a dependency declaring `no_gc` under a root that does not. The IR assertion pins the `tn_alloc`/`tn_alloc_desc`-`tn_dealloc` pairing for the consumed temporary and the `Heap + Owned` block. Level 2 (a bound local, a collection element, a `return`, an owned `[T]`/`String`) is specified by rev 11; its fixtures land with 54-B1.

**`assert_no_leak` (rev 10; specified, not implemented).** `core.testing.assert_no_leak(f)` (Phase 50 §3.6) is available
only in the no-GC mode: it reads the allocation counters of Phase 18 §14, runs `f`, and fails when allocations and frees
of the default allocator differ, writing the two counts to stderr and terminating through Phase 53 §2.9. In a collecting
build every use is **E2006** at the call (the note names `semantics.no_gc` and `--no-gc`), because the collecting
runtime's `tn_dealloc` is a no-op and no count could be honest; it is never accepted and silently passed. A test that
intentionally leaks in the no-GC mode needs an explicit opt-out, whose spelling is deferred. If `f` aborts the comparison
is not reached; combining `assert_no_leak` with `expect_abort` is therefore not rejected, and the abort is the
observation. Allocation-site reporting is not in v1.


<a id="P20.13.4a"></a>
## I1/I2 borrowed-result contract (2026-11-25)

A Slice argument is legal under no-GC when all resolved callees prove no retention beyond the call, except a loan explicitly propagated in their return value. The caller must keep every such source alive until the result last use. Unknown callees or retention in program storage or escaping captures remain E2005. Read-only use and in-place writes are permitted; lifetime/access violations retain their existing diagnostics.

Rev 12 qualifies the level-1 transfer list only for owner-backed `Slice<T>` call arguments: a proved non-retaining call is legal, and a loan in its result remains active until the caller last uses it. This does not legalize escaping fresh string temporaries.

Raw address exposure or unmanaged writes do not establish a non-retention proof; retain the conservative E2005 boundary when their effects cannot be represented.
