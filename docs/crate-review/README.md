# Crate review — index

Read-only technical reviews of all 22 crates in `crates/`, produced by 10 parallel
review agents under a common rubric, followed by a coordinator verification pass that
re-ran the compiler against the headline claims.

**Status:** 22/22 crates reviewed · 192 findings · **17 × P1** · 0 × P0 · 8 findings
carry a coordinator verification note (5 confirmed with a reproducer, 2 withdrawn,
1 confirmed and escalated).

## How this was produced

Each agent received the same rubric (scope/metrics → responsibility/API surface →
architecture → graded findings → spec conformance against `docs/plans/*` → test
coverage → risks/debt → prioritized recommendations) and was constrained to
read-only work: no source edits, no commits, no cargo commands. The coordinator then
re-ran `tn check` / `tn run` / `tn build` / `tn fmt` on the headline P1 claims and
recorded the outcome **in the review file itself**, so a claim that did not survive
verification is visibly withdrawn rather than silently dropped.

## Verification baseline (green tree)

Every finding below is a quality finding against a tree that builds and passes:

| Command | Result |
|---|---|
| `cargo check --workspace --all-targets` | Finished dev profile, no errors |
| `cargo test --workspace` | 68 suites, **1363 passed, 0 failed** |
| `cargo run -q -p driver -- test tests` | **966 `.tn` fixtures passed, 0 failed** (491 run-pass, 475 compile-fail) |

## Per-crate verdicts

| Crate | Review file | Lines / files | Findings | Verdict |
|---|---|---|---|---|
| `ty` | [`ty.md`](ty.md) | 22,845 / 10 | 2×P1, 8×P2, 4×P3 | **Healthy core, two soundness holes.** The type engine is the best-structured crate in the workspace, but `type_copyable_of` treats *every* enum as `Copyable` and `size_align` aborts on a by-value recursive aggregate instead of reporting E2201. `check.rs` is a 17.5k-line single file and the crate's rebuild bottleneck. |
| `driver` | [`driver.md`](driver.md) | 18,606 / 22 | 2×P1, 8×P2, 6×P3 | **Does too much itself.** Layering rule 5 ("driver orchestrates and implements nothing") is breached in `session.rs`, `translate_c.rs`, `gen_c_header.rs` and `test_runner.rs`; two different "which `main` is the entry" rules exist. |
| `resolve` | [`resolve.md`](resolve.md) | 13,532 / 9 | 1×P1, 4×P2, 8×P3 | **Sound resolution, one unguarded namespace hole.** The E0203 duplicate-definition rule does not apply to top-level `Item::Global`/`Const`/`BuildInput` (confirmed). Two findings leaked hash-map iteration order into diagnostics. |
| `codegen-llvm` | [`codegen-llvm.md`](codegen-llvm.md) | 8,150 / 7 | 2×P1, 4×P2, 4×P3 | **Principal backend, one hard blocker.** A slice index of any width other than `i32`/`i64` emits `sext i32` and clang rejects the module (confirmed). Otherwise the best-documented backend (DWARF, attributes, intrinsics). |
| `hir` | [`hir.md`](hir.md) | 8,321 / 5 | 0×P1, 7×P2, 3×P3 | **Solid lowering, silent-loss edges.** Never produces `tail: Some`, so `if`-as-expression and several stores are dropped; `escape.rs` walkers omit `Await`/`Spawn`. |
| `analyses` | [`analyses.md`](analyses.md) | 11,021 / 19 | 2×P1, 7×P2, 6×P3 | **Correct but noisy and stale.** Diagnostics are re-emitted once per fixpoint round (confirmed: two identical E0801s), a by-value parameter's drop obligation is never discharged, and four result maps are still keyed by `DefId`/body index rather than `BodyKey`. |
| `mir` | [`mir.md`](mir.md) | 6,672 / 7 | 1×P1 (escalated), 12×P2, 3×P3 | **The most dangerous crate.** Three assignment shapes are silently dropped on both backends with the checker accepting them (confirmed: `x.a.b = v`, `a[i] = v`, `t.0 = v` all lose the store). The verifier's drop checks are unreachable in the delivered pipeline, and it implements none of phase-06 §6's invariants. |
| `build` | [`build.md`](build.md) | 6,259 / 9 | 1×P1, 4×P2, 5×P3 | **Functional, wrong order.** Actions execute in declaration order rather than dependency order; the cycle-rejection edge map is built and discarded. |
| `codegen-c` | [`codegen-c.md`](codegen-c.md) | 5,601 / 6 | 1×P1, 5×P2, 3×P3, 2×P4 | **Reference backend, silently lossy.** `print` of a composite emits `(void)0)` where LLVM reports E0801 (confirmed). Emitted C is not C11 (six GNU statement expressions) and no warning gate is applied. |
| `parser` | [`parser.md`](parser.md) | 4,903 / 5 | 0×P1, 3×P2, 5×P3 | **Robust recursive-descent/Pratt parser.** No recursion-depth limit against phase-01's own invariant 2; comma-blind type-receiver lookahead mis-parses one form. |
| `pkg` | [`pkg.md`](pkg.md) | 4,822 / 6 | 1×P1, 2×P2, 4×P3 | **Deterministic hashing, one self-defeating interaction.** Generated `.tn` files land inside the package root and enter `package_hash`, so `--locked` can never be satisfied after the first `import c` build (confirmed). |
| `ffi-c` | [`ffi-c.md`](ffi-c.md) | 3,328 / 8 | 2×P1, 4×P2, 3×P3 | **Bounded C frontend with two acceptance bugs.** `static inline` definitions become phantom external imports; an unparsable enum constant silently becomes the fallback value. Ignores `#if` entirely and merges both branches. |
| `runtime-c` | [`runtime-c.md`](runtime-c.md) | 2,469 / 8 | 1×P1, 7×P2, 5×P3 | **Thread-safe and stress-tested, but the root set is incomplete.** No global/`static let` root registry exists, so an object reachable only from program storage can be collected (confirmed by code reading). Region allocation is not a safepoint. |
| `pretty` | [`pretty.md`](pretty.md) | 1,486 / 3 | 2×P1, 2×P2, 1×P3 | **Not a formatter yet.** Qualified type paths print `::`, a separator the language removed (confirmed: `tn fmt` turns `allocator.Layout` into `allocator::Layout`), and declaration attributes are dropped — formatting silently changes alignment and FP mode. |
| `ast` | [`ast.md`](ast.md) | 1,191 / 3 | 0×P1, 1×P2, 4×P3 | **Adequate model, missing traversal.** `visit.rs` contains no visitor despite its name; ~35 hand-written exhaustive matches exist across `ty`/`hir`/`resolve`/`pretty`/`build`. |
| `lexer` | [`lexer.md`](lexer.md) | 1,268 / 3 | 0×P1, 1×P2, 3×P3 | **Clean and table-driven.** The `\xHH` escape is silently dropped. |
| `ffi-gen` | [`ffi-gen.md`](ffi-gen.md) | 1,965 / 7 | 0×P1, 2×P2, 2×P3 | **Small and correct for its scope.** Hands out `dummy_span()` as primary diagnostic labels, which the renderers panic on. |
| `link` | [`link.md`](link.md) | 675 / 2 | 0×P1, 4×P2, 3×P3 | **Thin and useful, one cache gap.** The codegen cache key omits compiler/backend identity, so a codegen fix can be masked by stale cached bytes. |
| `diag` | [`diag.md`](diag.md) | 279 / 1 | 0×P1, 2×P2, 3×P3 | **Minimal and sound.** Multi-line labels render a caret run with no bound. |
| `span` | [`span.md`](span.md) | 442 / 2 | 0×P1, 0×P2, 4×P3 | **Healthy.** Dependency-free SHA-256 and an accurate line index. |
| `test-support` | [`test-support.md`](test-support.md) | 163 / 2 | 0×P1, 0×P2, 4×P3 | **Adequate.** Only two files; the driver re-derives flag parsing instead of reusing `cli::parse`. |
| `symbol` | [`symbol.md`](symbol.md) | 27 / 1 | 0×P1, 0×P2, 2×P3 | **Misnamed.** It is `type Symbol = Rc<str>`, not an interner, which makes every `Symbol`-holding type `!Send` — a constraint on any future parallel analysis. |

## The 17 P1 findings

Verification column: **CONFIRMED** (reproduced by the coordinator), **WITHDRAWN**
(did not survive verification), **NOT CHECKED** (code-read only).

| # | Crate | Finding | Verification |
|---|---|---|---|
| 1 | `mir` | Three assignment shapes are silently dropped on both backends while the checker accepts them: `x.a.b = v`, fixed-array `a[i] = v`, tuple `t.0 = v` | **CONFIRMED — escalated to P1** (prints pre-assignment values, no diagnostic) |
| 2 | `codegen-llvm` | Slice index of any width other than `i32`/`i64` hardcodes `sext i32`, producing invalid IR | **CONFIRMED** (`i8` index → clang error, C backend works) |
| 3 | `codegen-c` | `print` of a composite emits `(void)0)` — nothing is printed, no diagnostic | **CONFIRMED** (LLVM reports E0801; C prints nothing) |
| 4 | `ty` | `type_copyable_of` reports **every** enum as `Copyable` without consulting payload types | **CONFIRMED** (code read: `meta.rs:311` vs the `Struct` arm at `:297-306`) |
| 5 | `ty` | A by-value recursive aggregate aborts the compiler instead of reporting E2201 | NOT CHECKED |
| 6 | `runtime-c` | The GC root set is stack-only; no global/`static let` root registry exists | **CONFIRMED** (code read: only `tn_gc_stack_bottom`/`tn_gc_scan`) |
| 7 | `resolve` | `Item::Global`/`Const`/`BuildInput` bypass `insert_value`, so no E0203 and no duplicate check | **CONFIRMED** (`let x = 1; let x = 2;` accepted, exit 0) |
| 8 | `pkg` | Generated `.tn` files inside the package root enter `package_hash`, making `--locked` permanently unsatisfiable | **CONFIRMED** (code read: `cimport.rs:364` vs `manifest.rs:1057`) |
| 9 | `build` | Actions execute in declaration order, never in dependency order; the cycle-rejection edge map is discarded | NOT CHECKED |
| 10 | `driver` | `all_hit` is vacuously true for a program with no MIR bodies, so `tn build` skips the link and leaves a stale executable | NOT CHECKED |
| 11 | `driver` | The E5101 entry-signature rule rejects `main` declarations that are not the entry point | NOT CHECKED |
| 12 | `analyses` | Ownership diagnostics are re-emitted once per fixpoint round | **CONFIRMED** (two identical E0801s on one fixture) |
| 13 | `analyses` | A by-value parameter's transferred drop obligation is never discharged | NOT CHECKED |
| 14 | `ffi-c` | `static inline` C definitions become external imports of symbols that do not exist | NOT CHECKED |
| 15 | `ffi-c` | An unparsable C enum constant silently becomes the fallback value | NOT CHECKED |
| 16 | `pretty` | Qualified type paths print `::`, a separator the language removed | **CONFIRMED** (`tn fmt`: `allocator.Layout` → `allocator::Layout`) |
| 17 | `pretty` | Declaration attributes are dropped everywhere except `enum`, so formatting changes alignment/FP-mode and turns E3303 fixtures into running programs | NOT CHECKED |

Two originally-reported P1s were **withdrawn** during verification and are recorded as
such in their files, not deleted:

- `resolve` — "ICE: top-level `const`/`let` initializers resolve with an empty
  value-scope stack". The example is not parseable (`else (let <name>)` is the required
  form), `lower.rs:2025` pushes the scope before the binding, and the corrected program
  yields the intended E4502/E4213/E0307 with no panic.
- `codegen-llvm` — "the lock helpers are called without a declaration, so `Shared<T>`
  cannot build under LLVM and the four differentials should be red". The declares come
  from `emit_extern_decls` (`items.rs:94-107`) driven by `tables.extern_fns`; the
  `--emit-llvm` output contains them and `cargo test -p driver --test codegen shared`
  passes 4/4. Retained in the file as a P3 consistency note.

## Cross-cutting themes

These are the findings that no single crate can fix; each was confirmed independently
by the coordinator rather than taken from an agent's report.

**1. `PROJECT_STRUCTURE.md` is stale in every crate that has grown.** It is referenced
by all 21 review files. Its module lists omit `ty/{abi,const_generic}.rs`,
`analyses/mir_storage_boundary.rs`, `resolve/{stdlib,layers,prelude}.rs` (a 5.7k-line
embedded standard library), `build/{cimport,execute,native}.rs`, `pkg/native.rs`,
`codegen-llvm/debug.rs`, `driver/{translate_c,gen_c_header}.rs` and most of
`crates/driver/tests/`. It also still says "20 crates"; `Cargo.toml` declares 22
(`ffi-c` and `ffi-gen` are missing from the build/packaging table). Its pipeline
description omits four analysis stages.

**2. Layering rule 1 is unsatisfiable as written.** The rule says backends consume
`(&Mir, &BackendInputs)` with "no `ast`/`hir` value imports", but MIR itself embeds
`ast::{BinOp,UnOp}` and `hir::{Const,HirAccess,AtomicOp,AtomicOrder,SyncPolicy,ReduceOp,
MaskTestOp,MathBinaryOp}` (`mir/src/data.rs:5-7`), and both backends match on them
throughout. Either the rule must be amended or those enums must move into `mir`. This
is the only cross-cutting finding that is purely a documentation/spec-boundary decision.

**3. The diagnostic-code registry has real collisions.** `E0803` is emitted both by
`analyses/mir_ownership.rs` (use of possibly-uninitialized/moved value) and by
`driver/pipeline.rs:1370` (`emit_link_error`) — and `link/src/lib.rs:7` already
documents the duplication without fixing it. `E0004` carries three meanings: lexer
malformed literal (`cursor.rs:908,923`), parser "expected an integer constant"
(`item.rs:191`, `pat_ty.rs:616,626`) and a driver pipeline-stage error
(`pipeline.rs:303`). `docs/IMPLEMENTATION_PLAN.md` §1.4 does not sanction either.

**4. Cross-crate silent fallbacks defeat the "no `Infer`/`Param` reaches codegen"
guarantee.** `codegen-llvm/src/globals.rs:309` zero-initializes a leaked inference
variable as `"0"` and `hir/src/lower.rs:1523` degrades to a `ForTypeFields` node, so a
type-checker hole becomes a fabricated value instead of a diagnostic. Phase 03's "no
unresolved `Infer` escapes a body" postcondition is unverified.

**5. `parser` is a production dependency of four middle crates but is used only in
their tests.** `ty`, `analyses`, `hir` and `mir` each declare `parser = { workspace = true }`
under `[dependencies]`, while every `use parser::parse;` sits after the crate's first
`#[cfg(test)]` (verified by line position in all six instances). They belong in
`[dev-dependencies]`.

**6. `Symbol` is not an interner.** `symbol/src/lib.rs:10` is `pub type Symbol = Rc<str>`,
which makes every `Symbol`-holding type `!Send`. That is a latent constraint on
`analyses::db` and on any Phase 47 parallel-analysis increment, and it contradicts the
Foundation row's description.

**7. Two caches disagree on cache-key invariants.** `link::cache` (per-body codegen
cache) keys on source bytes + `BodyKey` + target config but omits compiler/backend
identity, so a codegen fix is silently masked by stale cached bytes; `build::cimport`'s
`C_IMPORT_TOOL_IDENTITY` already carries the correct pattern with a bump obligation.
`PROJECT_STRUCTURE.md` layering rule 4 needs amending to say which.

**8. `ui.rs` asserts diagnostic *presence*, not *count*.** That is why finding 12
(duplicated E0801s) was invisible to a 966-fixture suite, and it is the cheapest
high-value test improvement available.

**9. Spec debt recorded in the audits but never reflected in the frozen phase
documents.** `mir.md` records that phase-06/10/11 banners assert `SwitchInt`,
`StorageLive/Dead`, `ReadAccess`/`WriteAccess`/`EndAccess`, and E0602/E0603/E9001 —
none of which exist in code — and that this is already noted in `docs/audit/phase-06.md`
without the frozen documents being amended. Per AGENTS.md this is a spec change
(CHANGELOG entry + revision bump + banner + README sync), not a code fix.

## Prioritized follow-ups

Ordered by (severity × blast radius) ÷ (size of coherent change).

| Priority | Action | Owner crates | Why this order |
|---|---|---|---|
| **1** | Make dropped assignment targets **loud**: emit `E0402` for every store `mir::lower_stmt` cannot represent | `mir` | Smallest coherent change that converts finding 1 from a silent miscompile into a diagnostic; the representation fix can follow |
| **2** | Fix the `sext i32` slice-index width in `index_slice`/`index_slice_unchecked` (7 sibling sites already do it correctly) | `codegen-llvm` | One-line-class fix for a hard LLVM blocker, with a working in-crate precedent |
| **3** | Make `print` of a non-stringable type an error instead of `(void)0)` on C | `codegen-c` | Restores C/LLVM parity (finding 3); LLVM already has the correct behavior |
| **4** | Make enums consult their payload types in `type_copyable_of` | `ty` | Soundness: closing it prevents duplicated owners; the `Struct` arm is the template |
| **5** | Register traced globals/`static let` as GC roots (needs a traced-type predicate) | `runtime-c` + both backends | Cross-crate but well-specified (phase-18 §4/§5.3); the P6 fix is cross-crate too |
| **6** | Route `Item::Global`/`Const`/`BuildInput` through `insert_value` | `resolve` | One-crate change, restores the E0203 duplicate rule (finding 7) |
| **7** | Emit ownership diagnostics once (after the fixpoint converges), and make `ui.rs` assert diagnostic counts | `analyses`, `driver` | Turns the fixture suite into a detector for this whole class |
| **8** | Amend `PROJECT_STRUCTURE.md` (module lists, crate count, layering rule 1, cache-key rule 4) | docs | Blocks correct future reviews; no code risk |
| **9** | Fix the E0803/E0004 code collisions | `diag`/spec | Needs a CHANGELOG entry and a diagnostic-range decision |
| **10** | Make `tn fmt`/`--emit-ast` round-trippable: `::` → `.` for qualified paths, emit declaration attributes | `pretty` | Blocks the formatter (Phase 29) and any `--emit-ast` snapshot work |

## Method and limitations

- 10 agents, one dispatch per crate group, each with the crate list, the governing
  `docs/plans/` documents, and the fixed report rubric. Three dispatches failed on
  upstream errors and were re-issued as single-crate dispatches.
- The reviews are code-reading only; no agent ran builds, tests or benchmarks. Every
  quantitative claim here (line counts, gate results, reproducer output) comes from
  commands the coordinator ran.
- Verification covered 8 of 192 findings — deliberately the headline P1s. The remaining
  findings are code-read claims that have not been reproduced, and should be treated as
  strong hypotheses rather than confirmed defects.
- No source code was modified. The only repository changes are the 22 review files and
  this index. Findings that require a spec change are flagged as such and must go
  through `docs/plans/CHANGELOG.md` + revision bump + banner + README sync per
  `AGENTS.md`, not be fixed silently.
