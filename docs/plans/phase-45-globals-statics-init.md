# Phase 45 — Globals, Constants, Statics & Module Initialization

> **Revision:** 23 · **Spec:** frozen
> **Implementation status:** Done (with recorded deferrals) (rev 23: the owned `[T]` is not `ConstEligible`, E4503/E4510 `HeapView`; **implemented**, Phase 54 54-B1, 2026-11-20) — detalhes e histórico: [`docs/status/phase-45.md`](../status/phase-45.md)

> **Rev 23 (54-B1, 2026-11-20, spec change; implemented):** the owned dynamic array `[T]` (Phase 54 rev 17) is **not `ConstEligible`**. A block-scope `const xs: [T] = ...` is **E4503** with the systemic reason `HeapView`; a `static let`/top-level `let` of `[T]` is **E4510** with reason `HeapView`, because program storage cannot own a runtime-allocated block that would need a drop at normal exit and no module initializer exists (Phase 44 §16). The E4508 program-storage path is unchanged; a `Slice<T>` view is a loan and is not a program-storage value either. A local `const` of `[T]` is not made `ConstEligible` by folding an empty literal: the type itself is excluded. No Rust is part of this revision.

> **Rev 22 (2026-11-21, owner decision):** for a local declared `undefined`, `address_of(local)` is not a read and establishes the local as initialized from that point on (the out-parameter pattern); a read before it, and a join where only one branch took the address, are still E4505. Program-storage `address_of` is unchanged. See `docs/plans/CHANGELOG.md` 2026-11-21.

> **Rev 20 (A45-07, owner decision 2026-11-07):** the physical symbol of a top-level `let` global is `tn_g_<name>`, and `tn_g_<name>_<n>` (n = 2, 3, ...) for the n-th global of the same name in declaration order across the compilation, instead of `tn_g<DefId>`. It no longer changes when an unrelated declaration is inserted before it. The global's identity inside a compilation stays `DefId` plus `CompilationInstance` (P45.6.11); a symbol qualified by package and module, and a `Substs` axis, wait for the first consumer that links a global across compilations (Phase 44 multi-instance, G11). The symbol is internal linkage and not a contract. A TARGET instance still uses `tn_gT<DefId>` (no emitter yet) and the **local-static** symbol `tn_ls_<owner>_<DefId>` keeps its `DefId`: stabilizing them is left with the multi-instance work. Both backends read one table, `mir::global_symbol_table`. Test `global_symbols_are_stable_under_unrelated_insertions`.

> **Rev 19 (A45-04, owner decision 2026-11-07):** a block-scope `const NAME: T = e;` is supported. It is an immutable (`read`) binding with block scope (an inner block may shadow it) whose initializer must fold at compile time with the same evaluator as a module `const`: literals, arithmetic and module `const`s; it cannot name another local `const`. No initializer or `undefined` is **E4501**, a type that is not `ConstEligible` is **E4503**, an initializer that is not a compile-time constant is **E4213** (plus **E4502** when it needs runtime execution), and an assignment is **E0305**. A local `const` is not usable in a type position (an array length takes a module `const`). `const` of `string` stays **E4503** by decision: `string` is `NeedsDrop`, so a text literal binds with `let`. Parser: `const` is a statement start; AST: `StmtKind::Let.is_const`; checker: `check_local_const`. Fixtures `tests/storage/local_const*.tn`.

> **Rev 18 (A45-08):** the deferral of contracts on methods, `extension`/class members and interface signatures is verified, not assumed: a `requires`/`ensures` clause after a method signature (inherent, `extension`, class, `implements` or interface) is a syntax error (**E0002**), never silently accepted. Four compile-fail fixtures pin it (`tests/storage/contract_on_*_e0002.tn`). Text and tests only, no behaviour change.

> **Rev 17 (A42-09):** an aggregate `const` is immutable program storage. A `const` whose annotated type is a struct, tuple or fixed array and whose initializer folds (a struct construction, a literal, or a `meta function` result) keeps its value in storage and a reference reads it like a global, so `TABLE[i]` takes a runtime index and the value is not duplicated per use; an element or field store is **E0305** (the root of the place is a `const`). A fixed-array storage initializer is a folded value when the literal has exactly `N` elements that fit the element type (a different count stays **E4502**). The boundary "an aggregate value at a `const` declaration remains E4213" below is superseded; a value that does not fold, or does not fit the declared type, is still E4213.

<!-- revision-notes -->
> **Revision:** 21 (frozen) - rev 21 (S17, 2026-11-12): a `const` or a local
> `static let` of `string` is `ConstEligible` now (the value owns nothing), and a
> program-storage `string` has no exit obligation. E4503/E4510/E4508 keep their
> emitters for a type with a destructor. No other rule changed.
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 16 (frozen — rev 16 adds §5 step 8 (program-storage stores drop the replaced `Live` value; a call that may access a moved-out global is E4509 at the call; a moved callee leaves its global `Moved` in the caller) and §6 invariant 14 (exactly-once drop of program storage); rev 15 names the reason of a refused static initializer whose type is a slice: `[T]` is a heap view (Phase 54 §1), `NeedsDrop` by the rev-14 `ConstEligible<T> = !FixedAddress && !NeedsDrop` gate, so a `static` or `const` of a slice is E4510 with reason `HeapView`. The gate formula is unchanged; this is a diagnostic-reason addition, not a new rule. rev 14 (frozen — from `docs/design/typednative_phase_45_globals_constants_statics_module_initialization_rev3.md` rev 3)

</details>
> **Dependencies:** Phase 35 (type properties), Phase 42 (meta evaluation, Layer B), Phase 43 (imports do not initialize), Phase 44 (`CompilationInstanceId`/`PackageInstanceId`), Phases 16/19/20 (drop/storage/managed machinery), Phase 40 (`@fixed_address`)
> **Inputs:** declarations at any scope; lifecycle/access machinery of Phases 9–15
> **Outputs:** `const`/`let`/`static let` binding model, global/static storage + identity, lifecycle state tracking, resource-state contracts, program-shutdown obligation
> **Estimated effort:** 6–9 weeks
>
> **Pre-freeze note:** this phase *narrows* Phase 42's staged `const` handling (E4213/E4214) — see CHANGELOG entry accompanying this freeze before implementation.
>
> **Increment 7 (2026-09-22):** An entry-function `requires` is a program
> precondition, proved from the program-start state: real global/static
> initializers are `Live`, and `undefined` storage is `Uninitialized`. If a
> predicate cannot be proved, report E4507 at its clause with a note describing
> the startup state. The entry contract never seeds the state used to check
> `main`'s body. Rev 9 selects the first MIR body named `main`, matching both
> backends; later same-named functions are ordinary callees. See the rev-8/9
> entries in `docs/plans/CHANGELOG.md`.
>
> **Increment 8 (implemented, 2026-09-23):** aggregate and `string`
> program-storage contents. A top-level `let` or local `static let`
> initializer may be a **struct** construction (`P(1, 2)`), **tuple**
> literal, fixed **array** literal, or **`string` literal**, folded by the
> const evaluator into `ConstVal::Aggregate`/`ConstVal::Str` and emitted
> identically by both backends (design §4.2/§12: content is
> compile-time-constructible; E4502 keeps rejecting runtime execution,
> class/heap construction, and arity/type mismatches). Struct construction
> folds against the annotated storage type (annotated generic structs work;
> unannotated generic struct storage stays E4502 — constructor inference
> needs initializer type-checking, a recorded boundary). Boundaries: an
> aggregate value at a `const` declaration was **E4213** until rev 17 (A42-09:
> now immutable program storage, see the rev-17 note). A `string` local `static let` and
> a `const` of `string` are **accepted** since S17 (Phase 16 rev 14): the value owns
> nothing, so it is `ConstEligible` and a program-storage `string` has no exit obligation;
> E4510/E4503/E4508 keep their emitters for a type with a destructor. Program-storage **field writes**
> (`g.field = v`) now lower as read-modify-write over existing statements
> instead of being silently dropped (one field level, exactly the
> `Local`-base capability). See the 2026-09-23 rev-10 entry in
> `docs/plans/CHANGELOG.md`.
>
> **Increment 9 (implemented, 2026-09-23):** `address_of(storage)` and the
> frozen state representation. `address_of` over a bare global or local
> `static let` yields the stable address of the persistent storage symbol
> (design §3.4: storage is where a stable address comes from; `const`
> remains **E4504**); it is a storage read, so E4505/E4509 gate it, and
> class-typed storage mirrors the class-local rule (the handle's
> pointee). The declaration/physical split of §3 is now an explicit rule —
> `GlobalId { ciid, decl }` with a `Host`/`Target` axis that both backends
> derive symbols from (HOST keeps `tn_g<def>`); emitting two compilation
> instances of one declaration in a single build is deferred to **G11**
> (Phase 44 CIID population; design §17.2/§17.4). The runtime
> representation of program-storage state is frozen as **decision 13**:
> raw zero-folded storage with no runtime state flag (design §24.3 "raw
> reserved storage" strategy; §12.1 closed). See the 2026-09-23 rev-11
> entry in `docs/plans/CHANGELOG.md`.
>
> **Increment 10 (implemented, 2026-09-23):** program-storage
> access/effect conflicts (**E4506**). `let read h = STORAGE` /
> `let write h = STORAGE` over a bare global or local `static let` registers
> an access whose place is the storage itself (whole-storage regions; the
> binding receives the snapshot; the defining load precedes the region).
> Three conflict shapes report E4506 with two spans: access vs access over
> the same `StorageId` (read/write and write/write; read/read compatible —
> the phase-12 §5.2 matrix row), statement effects vs an active region
> (stores vs `read`/`write` regions, loads vs `write` regions, `move`s vs
> any region — the E1103 rule), and call effects vs an active region:
> function summaries now carry `Read/Write/Move(StorageId)` (frozen
> decision 7; `alias::FnEffects` derived from callee bodies — no
> declared-effect surface), with the conservative unknown/indirect-callee
> fallback of the E11xx matrix. Statement-effect reports deduplicate per
> (active access, offending operation): one report per conflicting
> statement, with a read-modify-write field assignment (`g.field = v`
> lowers to a load plus a store of the same storage) counting as one
> operation, and distinct conflicting statements in one region reporting
> once each. Cross-task (parallel-call) overlap remains
> Phase 47 territory per §2 — owner G13. See the 2026-09-23 rev-12 entry
> and the 2026-09-24 rev-14 entry in `docs/plans/CHANGELOG.md`.
>
> **Increment 11 (implemented, 2026-09-23):** the program-exit obligation
> (**E4508**). At every normal exit of the entry body (increment 7's
> first-`main` selection; no `main` ⇒ no program-exit boundary), each
> `NeedsDrop` global must be provably `uninitialized`, `moved`, or
> `dropped` — read from the same solved state the E4507 `ensures` check
> reads (design §24.4: the synthetic exit contract is the contract
> machinery). Definitely-`live`/`initializing` storage reports E4508 at its
> declaration with the systemic `NeedsDrop` reason and the discharge hint
> (`move` transfers the destruction obligation — design §20's blessed path
> — or establish a contract state first); a state not provably available
> on some reaching path reports the same code with "may be left `live`"
> wording (proof-based, like §6 invariant 6). One report per storage,
> first violating exit, deterministic order; unreachable exits never
> count. Local statics are covered by construction (frozen §7 E4510 keeps
> `NeedsDrop` types out of local statics). No statement produces
> `Dropped`/`Initializing` yet — the `Live → Dropped → exit` path of
> design §20/§22.6 needs a teardown statement, deferred to **G06** with
> the rest of the drop surface; E4508 discharges via `Moved` and
> contracts today. With §5 step 6 landed, the phase banner moves to
> **Done (with recorded deferrals)** — the deferrals stay open under G06/
> G10/G11/G13/G16. See the 2026-09-23 rev-13 entry in
> `docs/plans/CHANGELOG.md`.
>
> **Increment 1 (implemented, 2026-09-21):** the `const` model only — `const`
> without an initializer is **E4501**; an initializer requiring runtime
> execution is **E4502**; `ConstEligible<T> = !FixedAddress && !NeedsDrop`
> (structural/transitive via `TypeProperties`) is **E4503**; a stable address
> taken from a `const` (`address_of(CONST)`, the surface form of the design's
> conceptual `&CONST`) is **E4504**. Phase 42's staged surface and its
> E4213/E4214 diagnostics are retained unchanged; see `docs/plans/CHANGELOG.md`
> (2026-09-21). Top-level `let`, local `static let`, lifecycle tracking,
> `requires`/`ensures` and the program-exit obligation remain unimplemented.
>
> **Increment 2 (implemented, 2026-09-21):** top-level `let` globals. A
> top-level `let NAME [: T] = init;` is a global declaration (program storage),
> not a statement — it is no longer **E4314**, and `export`/`internal` compose
> with it as for any item. Per frozen decision 2 the initializer must be
> constructible without hidden runtime execution: it is folded at compile time
> by the `const` evaluator (literals, `const` references,
> arithmetic/comparison/logic, and Layer B `meta function` calls), and anything
> requiring runtime execution is **E4502**. Representation: `DefKind::Global`
> with `TypeTables::global_tys`/`global_values`; HIR `Expr::Global`, MIR
> `Rvalue::GlobalLoad`/`Stmt::GlobalStore`; codegen emits one module-level
> static per global in both backends. The declaration identity is the `DefId`
> and the physical storage identity is the symbol `tn_g<DefId.0>` (a
> `CompilationInstanceId`-split `GlobalId` is deferred). This increment supports
> scalar global types (`bool`, integer, float, `char`); aggregate and `string`
> globals, `address_of(global)`, local `static let`, `undefined`/definite
> assignment (E4505), program-storage access conflicts (E4506),
> `requires`/`ensures` (E4507), the program-exit obligation (E4508), move-state
> (E4509) and local-static validation (E4510) remain unimplemented in this
> increment.
>
> **Increment 3 (implemented, 2026-09-21):** local `static let`. A
> `static let NAME [: T] = init;` inside a function body is program storage with
> **lexical visibility** (the name is visible only in its enclosing scope, never
> at module scope; `static` is a contextual keyword and a storage-duration
> modifier only). Representation: `StorageIntent::Static` on a local `let`; the
> binding resolves to **`DefKind::Static`** (`LocalStaticDefId`), HIR
> `Expr::Static`, MIR `Rvalue::StaticLoad`/`Stmt::StaticStore` with a `StaticId`
> `{ def, ty, name }`. Identity is post-substitution:
> `StaticDeclId = ModuleId + FunctionDefId + Substs + LocalStaticDefId` and the
> physical `StaticId` adds `CompilationInstanceId`; MIR lowering is already
> monomorphized, so `StaticId.name` (`tn_ls_<body>_<def>`) is one distinct
> module-level storage instance per substitution. The initializer is folded by
> the same `const` evaluator; runtime execution is **E4502**. Invalid local
> statics are **E4510**: a `@fixed_address` attribute on the binding (conflation)
> or a non-`ConstEligible` storage type (`@fixed_address`/`NeedsDrop`). Codegen
> emits exactly one persistent static per `StaticId` in both backends; there is
> no import-time execution and `main` remains the only entry. This increment
> supports scalar static types (`bool`, integer, float, `char`); aggregate and
> `string` statics, `undefined`/definite assignment (E4505), program-storage
> access conflicts (E4506), `requires`/`ensures` (E4507), the program-exit
> obligation (E4508), move-state (E4509), `address_of(static)`, lifecycle state
> tracking and `CompilationInstanceId`-split physical identity remain deferred.
>
> **Increment 4 (implemented, 2026-09-21):** `undefined` and definite
> initialization (**E4505**). `undefined` is a prelude value (the same
> registration mechanism as `none`, not a reserved keyword); it denotes the
> `Uninitialized` lifecycle state, is distinct from `T?`/`none`, and is
> usable wherever a value is expected (a `let`/`static let`/global
> initializer, an assignment RHS, a call argument, a `return`). Its type is
> the expected/inferred type of the context; a declaration whose type
> remains unconstrained is **E0306**. It is compile-time-constructible, so
> it satisfies the **E4502** initializer rule rather than tripping it; a
> `const` may never be `undefined` (**E4501**). A top-level `let` or local
> `static let` **without an initializer** now declares `Uninitialized`
> program storage (design §4.2/§13) instead of E4502; E4502 keeps
> rejecting initializers that genuinely require runtime execution.
> Materialization: MIR `Operand::Const(Const::Undef, T)` and folded
> `ConstVal::Undef` for program storage; both backends emit zero-filled
> storage (scalar `0` / zero aggregate) with **no runtime state flag** —
> state-metadata elision remains the open decision of §12. Definite
> initialization is a forward "definitely initialized" dataflow over each
> MIR body (`analyses::mir_init`): the join at a merge is the intersection
> of incoming sets (an `if` without `else` leaves the join
> maybe-uninitialized), assignments and stores add to the set, `undefined`
> initializers/re-assignments remove it, `StorageLive` starts a fresh
> activation uninitialized, and parameters are always initialized. A read
> of a binding that is not definitely initialized on every reaching path is
> **E4505**, reported at the read's span (falling back to the declaration)
> with a secondary note at the declaration that names the conditional path
> when only some incoming paths initialized it; loop backedges participate
> in the same fixpoint, so a loop-carried assignment alone never
> establishes initialization. Scope discipline: only bindings that can
> actually be uninitialized participate — an `undefined`/missing
> initializer or a re-assignment from `undefined`; ordinary initialized
> locals never produce E4505. Tracking is intraprocedural: reading program
> storage whose establishing store lives in another function is deferred to
> the interprocedural contracts (**E4507**). Program-storage access
> conflicts (E4506), `requires`/`ensures` (E4507), the program-exit
> obligation (E4508), move-state (E4509), `address_of(storage)`,
> aggregate/`string` storage contents, lifecycle state tracking and
> `CompilationInstanceId`-split physical identity remain deferred.
>
> **Increment 5 (implemented, 2026-09-21):** `requires`/`ensures`
> resource-state contracts (**E4507**) with the **frozen minimal surface
> syntax** (§11 decision 8; the surface was open in rev 5 §12 and design
> §21.4/§24.2 freezes semantics only):
>
> ```text
> contract-clause := ( "requires" | "ensures" ) subject "is" lifecycle-state
> subject         := IDENT                        // program storage only
> lifecycle-state := "uninitialized" | "initializing" | "live"
>                  | "moved" | "dropped"
> ```
>
> Clauses sit between a free `function`'s signature (after an optional
> `where`) and its body, one predicate per clause, repeatable in any order:
> `function f(): void requires db is live ensures db is live { … }`.
> `requires`, `ensures`, and the state words are **contextual identifiers**
> (the same mechanism as `static`), never reserved keywords. A subject must
> name program storage: a module-scope `let` global (resolved in the
> signature's scope, so a body-level `static let` does not shadow it) or a
> `static let` declared directly in the function's body block; a non-storage
> subject (parameter, local, `const`, function) is **E4511** (new code), an
> unknown subject is **E0201**, a malformed clause is **E0002**. (Rev 18) Contracts on
> methods, class/`extension` members, and interface signatures are deferred.
>
> Semantics (design §24.2): the caller must **prove** every `requires`
> predicate of a statically-resolved callee at the call site, else **E4507**
> at the call's span with a note carrying the unmet predicate and its
> declaration span; a successful call **establishes** the callee's `ensures`
> in the caller's state; and the callee's body is checked against its own
> `ensures` at every normal exit (a postcondition that fails on some exit
> path is E4507, span at the `ensures` clause). The proof state extends
> `analyses::mir_init` into a `(definitely-initialized,
> definitely-uninitialized)` pair over program storage with intersection
> joins: `X is live` holds when `X` is definitely initialized at the point
> (or `X` has a real initializer and this body never mutates it), and
> `X is uninitialized` holds when `X` is definitely uninitialized there. At
> `main`'s entry, program storage declared `undefined`/without an
> initializer starts `Uninitialized` (no hidden runtime execution; `main` is
> the only entry), which discharges the design's canonical
> `requires database = Uninitialized`. A `requires X is live` also seeds the
> **callee's** entry state, so a read whose establishing store lives in
> another function is discharged by the contract the caller proved — closing
> the increment-4 intraprocedural gap for `requires`-covered storage
> (context-sensitive where a `requires` proves it). Only `live` and
> `uninitialized` are decidable here: `initializing`/`moved`/`dropped`
> parse and are recorded, but a `requires` in those states always reports
> E4507 (noting lifecycle/move-state tracking is deferred to E4509), an
> `ensures` in those states contributes no provable facts, and the body check
> skips them. Termination: contracts are declared, so cyclic call graphs are
> solved compositionally with each declared contract as an assumption, while
> the per-body state proof is a monotone fixpoint over the finite
> subset-lattice of `(Init, Uninit)` pairs with intersection joins —
> mutual/cyclic contracts terminate by finiteness, not by iteration over the
> call graph. E4506, E4508, E4509, `address_of(storage)`,
> aggregate/`string` storage contents, effects/access-summary integration of
> contracts, method contracts, lifecycle state tracking beyond
> `Uninitialized`/`Live`, and `CompilationInstanceId`-split physical identity
> remain deferred.
>
> **Increment 6 (implemented, 2026-09-21):** lifecycle move-state (**E4509**)
> and the five-state lifecycle for program storage. Program storage — a
> top-level `let` global or a local `static let` — now carries the unified
> lifecycle `Uninitialized | Initializing | Live | Moved | Dropped` in
> `analyses::mir_init`, as a third set alongside the increment-4/5
> `(Init, Uninit)` pair with the same intersection joins. An explicit
> `move` out of program storage (MIR: `Rvalue::GlobalLoad`/`Rvalue::StaticLoad`
> with `by_move`, set only by a `move EXPR` whose operand is program storage;
> implicit consumption contexts stay reads because scalar storage is `Copy`)
> transitions the storage to `Moved`; a re-assignment — or a call whose
> `ensures` declares it — restores `Live` (design §11: a later read is
> rejected until a new live value is written into the storage). Reads and
> moves of unavailable storage are **E4509** at the access, with the state
> in the message: a read (or second `move`) of definitely
> `Moved`/`Initializing`/`Dropped` storage, a read/`move` where storage is
> moved on some but not all reaching paths, and a `move` from
> `Uninitialized` storage. A read of `Uninitialized` storage remains
> **E4505**, and ordinary locals keep the phase-9 ownership model untouched.
> Every write re-establishes `Live`, so no statement leaves storage
> `Initializing`/`Dropped` — those two states are established only by
> declared contracts. Consequently all five contract states are now
> **decidable** against this state (phase §11 decision 8, §12): a
> `requires X is moved` proves after a real `move` or an earlier
> `ensures X is moved`, an unmet one reports E4507 with the normal
> precondition wording (never a false accept), an `ensures` in those states
> is checked at every normal exit, and a `requires` seeds the callee's entry
> state so a read of moved storage there is E4509. Every body's program
> storage now participates in the dataflow (statically-live storage starts
> `Live` at entry, phase §5 step 5), and tracking stays intraprocedural:
> cross-function moved-state obligations go through contracts (E4507), as
> with definite initialization. State metadata remains elided in codegen
> (open §12.1). E4506, E4508, `address_of(storage)`, aggregate/`string`
> storage contents, effects/access-summary integration of contracts, method
> contracts, and `CompilationInstanceId`-split physical identity remain
> deferred.

---

## 1. Objective

Define constants, module-level globals (top-level `let`), local `static let` (program storage), the unified initialization lifecycle, and interprocedural resource-state contracts — with **no hidden runtime execution**: imports never initialize, there are no implicit module constructors, and program shutdown for `NeedsDrop` program storage is a compile-time postcondition rather than a global-destructor sequence. Declaration identity (`GlobalDeclId`) is separated from physical storage identity (`GlobalId`), preserving `CompilationInstanceId` (Phase 44) for HOST/TARGET splits.

---

## 2. Scope

**In scope**
<a id="P45.2.u1"></a>
<a id="P45.2.u2"></a>
<a id="P45.2.u3"></a>
- `const` (compile-time value; mandatory initializer; `ConstEligible<T>`; no stable address — `&ORIGIN` rejected), at module scope and, since rev 19, at block scope as an immutable binding (see the rev 19 note).
<a id="P45.2.u5"></a>
<a id="P45.2.u6"></a>
<a id="P45.4.u1"></a>
- Top-level `let` = global (program storage); local `static let` = program storage with lexical visibility.
- `undefined` as the user-facing `Uninitialized` state (distinct from `T?`/`none`); uninitialized-read rejection with control-flow-definite tracking.
- Unified lifecycle `Uninitialized → Initializing → Live → Moved/Dropped` shared with the construction/pin design.
- `read`/`write`/`move` over program storage; access/effect summaries extended with `Read/Write/Move(StorageId)`; `static` inside generic functions (post-substitution identity).
<a id="P45.2.u7"></a>
- No hidden runtime execution: top-level and static initializers must be constructible without runtime execution (Layer B meta functions allowed).
- `requires`/`ensures` resource-state contracts (semantics and minimal program-storage surface frozen — increment 5; effects/access-summary integration open).
- Program-exit checks: no `NeedsDrop` program storage `Live`/`Initializing` at normal exit.

**Out of scope**
- `lazy`/`var`/`init{}`, implicit module constructors/destructors, import-time execution.
- A dedicated `exit()` classification (must later be classified normal-vs-abrupt explicitly).
<a id="P45.4.u2"></a>
<a id="P45.9.u1"></a>
- Parallelism/concurrency of program storage (synchronization via ordinary types, e.g. `Atomic<T>`/`Mutex<T>`, not declaration modifiers).
- Effects/access-summary integration for `requires`/`ensures`; contracts on methods and on non-`Uninitialized`/`Live` lifecycle states (the minimal program-storage predicate syntax is frozen by increment 5).

---

## 3. Data model

```text
BindingKind        = sum { Const | Let }                       // `static` = storage-duration modifier, not a kind
StorageDuration    = sum { CompileTimeOnly | Lexical | Program }
Lifecycle          = sum { Uninitialized | Initializing | Live | Moved | Dropped }   // unified with construction/pin design

GlobalDeclId  = PackageInstanceId + ModuleId + DefId + Substs?
GlobalId      = CompilationInstanceId + GlobalDeclId          // physical storage (HOST ≠ TARGET)
StaticDeclId  = PackageInstanceId + ModuleId + FunctionDefId + Substs + LocalStaticDefId
StaticId      = CompilationInstanceId + StaticDeclId

ConstEligible<T> = !T.FixedAddress && !T.NeedsDrop            // structural/transitive
FunctionContract { requires: StatePredicates, ensures: StatePredicates, effects: AccessSummary }
Effect           = sum { Read(StorageId) | Write(StorageId) | Move(StorageId) }   // StorageId = Global(..) | Static(..)
```

Normative characterizations:
- `const` = value (inline/duplicate/fold/eliminate/materialize freely; `Live` by construction; never `undefined`).
- `let`/`static let` = storage-backed binding.
- `static` ≠ `@fixed_address`: storage duration (`how long does this storage exist`) is orthogonal to type/address stability (`may this live value be moved after reaching its final address`); a global of a movable type does not make the type `FixedAddress`.

---

## 4. Interfaces

- **To Phase 35:** `ConstEligible<T>` derives from existing `TypeProperties` (`fixed_address`, `needs_drop`); transitivity must not be circumventable by composition — follow the type-property propagation rules. The owned dynamic array `[T]` is the first **`HeapView`** exclusion (rev 22): a type that owns a runtime-allocated block is not `ConstEligible`, whatever its element, and the systemic reason is reported by E4503/E4510.
<a id="P45.2.u11"></a>
- **To Phase 42:** Layer B `meta function` initializers are permitted for statics and top-level `let`; constant evaluation extends the existing meta evaluator; Phase 42's staged `const` surface is narrowed per the **Pre-freeze note**.
- **To Phase 44:** `GlobalId`/`StaticId` compose CIID from the Phase-44 identity lattice; two same-display-name types from different package instances keep the Phase-44 disambiguation rule.
- **To Phases 9–15 (ownership/liveness/access/storage):** program storage joins the same access model; `analyze_access` gains `StorageId` effects *(implemented — increment 10, E4506)*; local statics appear in interprocedural summaries so parallel/conflict analysis sees them *(the summaries carry `Read/Write/Move(StorageId)` — increment 10; cross-task conflict analysis is Phase 47, G13)*; storage analysis may fold stat into the existing `Static` `StorageKind`.
- **To codegen:** state metadata elision permitted only when statically provable (see Open §12.1); no import-time code; `main` remains the only entry.

---

## 5. Algorithm

1. **Parse/AST:** new binding kinds `Const`, `Let`, `Static(let)`; top-level `let` recognized as global.
2. **Resolve:** create `GlobalDeclId`/`StaticDeclId`; generics keep abstract checking, identity is post-substitution (design §24.1 closed).
<a id="P45.2.u8"></a>
<a id="P45.2.u9"></a>
3. **Type check:**
   - validate `ConstEligible<T>` at declaration site (reject `&const_expr`); an owned dynamic array `[T]` is not `ConstEligible` (rev 22): a local `const` of `[T]` is **E4503**, and a `static let`/global of `[T]` is **E4510** with reason `HeapView`;
   - reject runtime-only initializers on `const`, top-level `let`, and `static let` (allow consts, literal/meta-folded expressions, Layer B meta functions);
   - emit `requires`-predicate errors for reads of possibly-`Uninitialized` storage (definite initialization via control-flow tracking: join of definitely-assigned paths; `if` without `else` leaves `MaybeUninit`).
<a id="P45.5.4"></a>
4. **HIR/MIR:** lifecycle states tracked per binding; `StorageLive/Dead` extended to program storage; access summaries record `StorageId` effects alongside local effects; moves from globals/statics follow the normal move model (storage goes `Moved`; reassignment restores `Live`). *Implemented (increment 6): the lifecycle state of program storage is tracked per body in `analyses::mir_init` — an explicit `move` out of a global/static transitions it to `Moved`, a re-assignment restores `Live`, and unavailable-storage reads/moves are E4509; access-summary `StorageId` effects landed with E4506 in increment 10.*
<a id="P45.5.3"></a>
5. **Analyses:** function summaries carry `requires/ensures` predicates; callers prove callee `requires`, use callee `ensures`; cyclic interprocedural contracts solved by monotone fixpoint (compositional; design §24.2 closed). *Implemented (increment 5): declared contracts are consulted per body, each body's state proof is a monotone fixpoint over the finite `(Init, Uninit)` subset-lattice with intersection joins, and cyclic call graphs terminate compositionally with the declared contracts as assumptions.*
   At the program entry (the first MIR body named `main`, as selected by both
   backends), prove each `requires` against the startup state rather
   than a caller; an unmet predicate is E4507 at the clause. Do not use that
   predicate as an assumption while checking the entry body. Later functions
   named `main` are ordinary callees (increment 7, rev 9).
<a id="P45.5.6"></a>
<a id="P45.5.7"></a>
6. **Program exit:** at every normal-exit boundary verify: `∀s ∈ ProgramStorage: NeedsDrop<T(s)> ⇒ State(s) ∈ {Uninitialized, Moved, Dropped}` (synthetic exit contract, typestate machinery; no destruction ordering).
7. **Codegen:** globals/statics as ordinary `Storage::Static` allocations; `Initializing` observable only for placement/construction (Phase 40 interplay); elision of state metadata when provable (§11 decision 13; formerly open §12.1).
8. **Program-storage stores and calls (rev 16):** (a) `g = v` and `g.f = v` on a `NeedsDrop` global drop the replaced value exactly once, after `v` is evaluated and before the store, when the storage is definitely `Live` at the store; when it is definitely `Moved` or `Uninitialized` nothing is dropped; any other state at the store is refused at the read the store performs: **E4509** when a lifecycle state (a path-dependent `Moved`) is the reason, **E4505** when the replaced value may be undefined (not established in the body, for example an `undefined` global outside `main` with no `requires` contract). (b) A direct call whose callee, directly or transitively, reads, writes or moves program storage `g` is **E4509** at the call while `g` is definitely or possibly `Moved` in the caller; a closure, virtual or interface call counts as possibly accessing every program storage and moving none; a call whose callee transitively moves `g` (and whose `ensures` does not state otherwise) leaves `g` `Moved` in the caller. (c) Nothing is dropped at normal exit: a `NeedsDrop` global left `Live` there is **E4508** (§ increment 11).

Edge cases: `undefined` is not `Option`/union (§6 of design); abrupt termination (abort/kill) carries no cleanup obligation; a future `exit()` must be classified normal (contracts checked) or abrupt.

---

## 6. Invariants

<a id="P45.6.1"></a>
1. Importing a file/namespace never executes initialization code.
2. No implicit module constructors/destructors; top level holds declarations only.
<a id="P45.2.u4"></a>
3. A `const` is always initialized, value-semantic, and never address-stable; `&CONST` is invalid.
4. `ConstEligible<T>` is structural and transitive.
<a id="P45.6.5"></a>
5. Runtime initialization of globals/statics is explicit; static initializers are never lazily executed at first use.
<a id="P45.5.1"></a>
6. Reading storage that may be `Uninitialized` is a compile-time error whenever `Live` cannot be proven.
<a id="P45.2.u10"></a>
<a id="P45.6.7"></a>
7. A local static has exactly one persistent storage instance per `StaticId` (post-substitution), never duplicated by inlining/optimization.
<a id="P45.6.8"></a>
8. `static` never implies `@fixed_address`; both are orthogonal axes.
<a id="P45.5.2"></a>
9. `requires/ensures` are proven at call sites; successful calls establish `ensures`; effects remain separate.
   Entry-function `requires` are proven at program start without an external caller.
10. At normal exit, no `NeedsDrop` program storage may be `Live`/`Initializing` (no implicit destruction order).
<a id="P45.6.11"></a>
11. HOST and TARGET instances of one declaration share `GlobalDeclId`/`StaticDeclId` but receive distinct physical storage (`GlobalId`/`StaticId`). (Rev 20) The HOST symbol of a global is `tn_g_<name>` (`_<n>` for the n-th homonym), not derived from the `DefId`.
12. No dedicated `lazy`/`var`; mutability is governed by access, declaration keywords only set scope+duration.
<a id="P45.6.13"></a>
13. **Runtime representation of program-storage state (design §24.3, formerly open §12.1):** state metadata is **elided** — storage materializes as raw zero-filled (or folded-initializer) bytes with no runtime state flag. This adopts §24.3's "raw reserved storage with no runtime tag when all state transitions are statically proven" strategy, which is total here because every observation of a non-`Live` state is a compile-time decision (E4505/E4507/E4508/E4509) and `undefined` is never an observable runtime value (decision 4). Any future rule that makes a state transition dynamically observable reopens this decision through the spec-change workflow.
14. (rev 16) A `NeedsDrop` program storage is dropped exactly once: by an assignment that replaces a `Live` value (§5 step 8a), or by a consuming move that transfers the obligation; a `Moved` or `Uninitialized` storage is never dropped by a store, and no program storage is dropped at normal exit.

---

## 7. Diagnostics — reserve `E45xx-initials`

| Code | Meaning |
|---|---|
| E4501 | `const` missing mandatory initializer |
| E4502 | initializer requires runtime execution (`const`/global/`static let`) |
| E4503 | `const` type is not `ConstEligible<T>` (with systemic reason: `FixedAddress`/`NeedsDrop`/`HeapView`, transitive component cited; rev 22: the owned `[T]` is `HeapView`) |
| E4504 | stable address taken from a `const` |
| E4505 | binding may be undefined here (uninitialized read; definite-assign failed on some path) |
| E4506 | read/write/move conflict on program storage (`Read/Write/Move(StorageId)` overlap, integrates with E11xx matrix) |
| E4507 | resource-state contract not satisfied: a `requires` predicate unproved at the call site, or an `ensures` predicate not established at a function exit |
| E4508 | `NeedsDrop` program storage left `Live`/`Initializing` at normal program exit |
| E4509 | move into/out of unavailable storage (moved-from global/static reread; state after move); rev 16: a call that may access program storage moved out in the caller, and a store whose replaced value may be moved on some path |
| E4510 | invalid local static (non-`ConstEligible` initializer storage, or `@fixed_address`/`static` conflation attempts); rev 22: an owned `[T]` initializer/storage reports reason `HeapView` |
| E4511 | invalid resource-state contract subject (the `requires`/`ensures` name is not program storage: parameter, local, `const`, or function) |

Precise numbering may shift when renumbered into the global code table; the wording intent and spans follow the design's diagnostic examples (§22.5).

---

## 8. Test plan

- run-pass: design §22.1–§22.6 scenarios (global runtime binding with explicit setup/teardown, compile-time `const`, static counter accumulating across calls, definite-assignment through branches); C + LLVM differential.
- compile-fail: `const` without initializer; `&ORIGIN`; `static let db = Database.connect()`; top-level `let database = Database.connect()`; uninitialized read conditional (§22.5); call chain violating `requires` (Uninitialized → read); `NeedsDrop` global `Live` at exit; duplicate `ModuleId` statics identity checks for generic statics (two `Substs` ⇒ two `StaticId`s); rev 22: `const xs: [i32] = [1, 2];` is E4503 (`HeapView`) and `static let xs: [i32] = [1, 2];` is E4510 (`HeapView`).
- mir-check / verifier: lifecycle-state machine transitions; `StorageId` effects in summaries; shutdown postcondition failures at unreachable/multi-path joins.
- unit: `ConstEligible` propagation; identity lattice (`GlobalDeclId` vs `GlobalId` under HOST/TARGET split); definite-assignment fixpoint on loops (loop-carried assignments conservatively rejected unless fully assigned).

## 9. Acceptance (DoD)

1. All normative-summary (design §23) behaviors hold: constants, locals, globals, local statics, state contracts, program-exit postcondition.
2. Phase-42 `const` sharpening coexists: E4213/E4214 staging still works for existing code; new rules documented in CHANGELOG.
3. Interprocedural contracts verified compositionally ( terminates on recursion via monotone lattice).
4. No import executes code; no implicit init; no destructor ordering — verified by absence tests.
5. Both backends produce equivalent state-tracking behavior on the run-pass matrix.

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Hidden E4213/E4214 regression in Phase 42 stage tests | CHANGELOG + rev notes; keep staged path as the implementation mechanism, only extend eligibility/narrow semantics |
| `requires/ensures` proof blowup on cyclic call graphs | monotone state lattice + call-graph SCC fixpoint, shared with Phase 14/23 infra |
| Access-analysis false positives from local statics | storage effects are summary-level; per-instance (StaticId) keyed, conservative-but-explainable |
| Elision erasing observable state (debug/verify) | elide only when provable; `--explain-memory`-style dump retains state model |
| Needs-drop-on-exit friction for legitimate teardown-heavy programs | explicit `drop`/`ensure` functions (§22.6); error path lists offending storages |

## 11. Frozen decisions

1. `const` = compile-time value with mandatory initializer, no storage identity, no address; `ConstEligible<T> = !FixedAddress && !NeedsDrop` transitive.
2. Top-level `let` = global of program duration; initializer must be constructible without hidden runtime execution (Layer B meta functions allowed); no `static let` needed at top level.
3. `static let` is meaningful only locally; changes storage duration, never mutability or type semantics; not `@fixed_address`.
4. `undefined` = `Uninitialized` lifecycle state; not an optional/union value, not an observable runtime value.
5. Imports do not initialize; no module-level statements; no implicit `init{}`; no hidden lazy/`Once` first-use initialization.
6. Declaration vs physical identity: `GlobalDeclId`/`StaticDeclId` (post-substitution) vs `GlobalId`/`StaticId` (+CIID), validated normatively as a rule, not as an artifact of monomorphization.
<a id="P45.5.5"></a>
7. Access summaries include `Read/Write/Move(StorageId)` for program storage; synchronization comes from types (`Atomic`/`Mutex`), never modifiers.
<a id="P45.11.8"></a>
8. `requires`/`ensures` semantics frozen (callers prove preconditions; postconditions usable after success); surface syntax frozen by increment 5: `requires NAME is STATE` / `ensures NAME is STATE` clauses between a free `function`'s signature and its body, one predicate per clause (repeatable), subject = a module-scope `let` global or the function's own body-level `static let`, `STATE ∈ { uninitialized, initializing, live, moved, dropped }` — contextual identifiers, never reserved keywords (grammar in the increment-5 note).
9. No implicit ordered global destruction; normal-exit `NeedsDrop ≠ Live/Initializing` compile-time contract; abrupt termination excluded.
10. No `var`/`lazy` declaration forms.

## 12. Open decisions

<a id="P45.11.u1"></a>
- Effects/access-summary integration of `requires`/`ensures` (out of scope per §2 — a frozen non-goal for this phase; the minimal program-storage predicate surface itself is frozen — increment 5); contracts on methods (all states of program-storage contracts became decidable with E4509 in increment 6; `initializing`/`dropped` are established only by declared contracts until a statement produces them).
- Future `exit()` classification; limited-unwind cleanup (per construction design §31).
- Whether package-instance splitting may later require interning/formatting extensions for identity components — semantics unaffected (design §17: implementation may intern/compress freely). *Cross-instance emission itself is owned by G11 (Phase 44 CIID population), increment 9.*
- ~~Runtime representation of uninitialized program storage / metadata elision~~ — **closed by decision 13** (rev 11): raw zero-filled storage, no runtime state flag.
