# Phase 29 — Tooling / Optimization / MLIR

> **Revision:** 9 · **Spec:** frozen
> **Implementation status:** Deferred — rev9 bounded single-use LLVM helper internalization implemented, verified and measured (code-size benefit; no consistent throughput gain); broader optimization/tooling work remains deferred; detalhes e histórico: [`docs/status/phase-29.md`](../status/phase-29.md)

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 8 (frozen) — rev 8 (2026-11-21): **§5.2 is now fully superseded by Phase 56.** Phase 56 rev 2 (`phase-56-editor-tooling.md`) adopts the remaining editor features — document symbols, semantic tokens, inlay hints and completion — so the completion/inlay-hints bullets that rev 7 left here are owned there. No LSP responsibility remains with this phase. §5.1 (formatter), §5.3 (test runner), §5.4 (debugger/profiler), the MIR/LLVM optimizations and the MLIR evaluation are unchanged, and the implementation status stays **Deferred**.
>
> **Revision:** 7 (frozen) — rev 7 (2026-11-21): the v1 LSP contract of §5.2 is **superseded by Phase 56** (`phase-56-editor-tooling.md`), which owns the editor protocol, the overlay, staged analysis, diagnostics, hover, goto-definition and rename. §5.2's completion and inlay hints move to F2 of the feature Plan and stay deferred with the rest of this phase; §5.1 (formatter), §5.3 (test runner), §5.4 (debugger/profiler), the MIR/LLVM optimizations and the MLIR evaluation are unchanged. The implementation status stays **Deferred**.
>
> **Revision:** 6 (frozen) — rev 6 (A29-04, A29-05; text only, no behaviour change): §3 and §4 no longer list `PackageManifest`, `Lockfile` and `pkg_resolve` (revision 3 dropped the package manager; packages are Phase 44's `crates/pkg`), and §5.3 records that `tn test <path>` runs every test under the path and has **no `--filter`**: selection is by file or directory. The flag stays a documented follow-up of the deferred tooling phase.
>
> **Revision:** 5 (frozen) — **deferred** (2026-09-15); the roadmap now prioritizes
> the native vector/matrix/SIMD subsystem (Phases 30–34). See the CHANGELOG entry
> "Phase 29 deferred". Revision 5 adds **E2610** (formatter write failure): `tn
> fmt --write` used to report it as E0004, which phase-01 §7 pins to "malformed
> numeric literal". The first free number after the class block (E2601–E2609,
> phases 25/26) is used because **E2601 already has two meanings** — this phase's
> "optimizer produced invalid MIR" (never emitted) and phase 25/26's "a class may
> have at most one base class" — and E2602 is phase 26's "unknown base class".
> Revision 3 dropped the package manager; revision 2 renumbered this from
> Phase 26.

</details>
> **Dependencies:** broad (all prior phases)
> **Inputs:** compiler APIs, MIR, LLVM IR, source spans
> **Outputs:** formatter, LSP, test runner, debugger/profiler integration, MIR/LLVM optimizations, MLIR evaluation decision
> **Estimate:** 6–11 weeks

---

## 1. Objective

Turn the compiler into a usable toolchain and make generated code fast, **without changing language semantics**. Every optimization must preserve `read`/`write`/`move` and access/ownership invariants. Finally, evaluate MLIR with a time-boxed spike and record a keep/drop decision.

---

## 2. Scope

**In scope**
- Formatter (AST + comments; idempotence).
- Language Server (diagnostics, hover, goto-def, completion, inlay hints).
- Test runner.
- Debugger/profiler integration (DWARF, source maps).
- MIR optimizations (DCE, inlining, stack promotion, const-prop).
- LLVM optimization pipeline.
- MLIR evaluation with an ADR.

**Out of scope**
- Package manager (deferred; see the CHANGELOG entry).
- Moving GC, precise stack maps, async, concurrency (still deferred).
- Language semantic changes.

---

## 3. Data model

<a id="P29.3.u1"></a>

```text
LspPosition = { file, line, col }
LspDiagnostic = { range, severity, code, message }
HoverInfo = { type, docs }
InlayHint = { position, label }          // inferred types

MirOpt = DCE | Inline | StackPromote | ConstProp | Simplify
```

---

## 4. Interfaces

```text
format(source) -> string
lsp_serve(stdin, stdout)
run_tests(crate) -> TestReport

optimize_mir(body) -> body'         // verify after each pass
optimize_llvm(module, level) -> module'
```

**Postconditions**
- `format` is idempotent: `format(format(x)) == format(x)`.

<a id="P29.4.p5"></a>

- Every MIR optimization is followed by the verifier; failure is an ICE.
- Optimized code is observationally equivalent to unoptimized code.
- LSP diagnostics match the compiler's diagnostics.

---

## 5. Algorithm

### 5.1 Formatter

<a id="P29.5.1a"></a>

- Consume the AST plus the comment/trivia table from Phase 1.

<a id="P29.5.1b"></a>

- Canonical layout rules: 4-space indent, one statement per line, trailing commas in multiline literals.

<a id="P29.5.1c"></a>

- Comment attachment: associate each comment with the nearest following node, or the previous node if it trails on the same line; preserve blank-line counts up to one.

<a id="P29.5.1d"></a>

- Idempotence property test over the whole corpus.

<a id="P29.5.2"></a>

### 5.2 Language Server
- The **editor contract is Phase 56** (`phase-56-editor-tooling.md`): rev 1 adopted stdio,
  diagnostics, hover, goto-definition and rename of locals/parameters; rev 2 added document symbols,
  semantic tokens, inlay hints and completion. §5.2 is fully superseded; no LSP feature stays with
  this deferred phase.
- Protocol: LSP over stdio.
- Features:
  - **Diagnostics:** run the frontend, map spans to LSP ranges.
  - **Hover:** type from `types[node]`.
  - **Goto-definition:** `DefId` → declaration span.
  - **Completion:** names in scope at the cursor.
  - **Inlay hints:** inferred types for `let` without annotations.
- Incremental compilation: introduce a query-based cache (per-item signatures + bodies) so edits recompile minimally. Frozen: start with a coarse file/item granularity; refine later.

### 5.3 Test runner

<a id="P29.5.3a"></a>

- Discover test functions (an attribute or naming convention; frozen: `test function name()`).

<a id="P29.5.3b"></a>

- Run each test; report pass/fail. `tn test <path>` takes a file or a directory and runs every test under it; a `--filter` by name is **not provided** (rev 6) and stays a follow-up.

<a id="P29.5.4"></a>

### 5.4 Debugger/profiler
- DWARF from spans (Phase 8) extended to full variable/location info.
- Document `cdb`/`lldb` workflows; provide `--emit-debug`.
- Source-mapped line tables for profilers.

<a id="P29.5.5"></a>

### 5.5 MIR optimizations
```text
repeat until no change:
    run each pass:
        DCE             - remove dead assignments using liveness (never remove a Drop)
        Inline          - inline small non-generic and monomorphized functions
        StackPromote    - move owned heap allocations to the stack when escape proves frame-bound
        ConstProp       - propagate constants and fold
        Simplify        - strength reduction, branch folding
    verify_mir(body)    // mandatory; failure = ICE
```
**Invariant:** an optimization must not remove or reorder `ReadAccess`/`WriteAccess`/`EndAccess`/`Move`/`Drop` in a way that changes semantics. Access-region validity must be preserved; if a pass would invalidate it, it must re-run access analysis or skip.

<a id="P29.5.6"></a>

### 5.6 LLVM optimizations
- Run the standard `default<O2>` pipeline (or a curated subset) via the pass manager.
- `mem2reg` promotes entry-block allocas.
- Validate output on the differential suite (O0 vs O2 must match).

### 5.6a Bounded single-use LLVM helpers (rev9)

For an optimized non-shared module without readable debug symbols, the backend
may give an exact ordinary scalar leaf function internal linkage when exactly
one direct MIR call has the same definition, concrete name and signature, and
complete emitted-module inspection finds only its definition and that direct
call. A module containing any quoted LLVM symbol reference is conservatively
rejected, including escaped identifiers; no second LLVM name decoder is added.
Any other symbol reference rejects the helper, including addresses,
closures, vtables/itables, callbacks and generated glue. Foreign/public bodies,
methods, entry points, synthetic/stdlib and closure/environment bodies are
excluded. Source module export is not a foreign linkage contract (Phase49).

The initial cost boundary is32locals,4acyclic blocks and16substantive MIR
statements per helper; only local scalar Use/Binary/Unary and bookkeeping are
admitted. Inputs/results/locals are numeric or bool values, read by value;
borrowed results, write parameters, explicit storage, calls, memory and cleanup
operations are excluded. Bound the module to2MiB and select at most64helpers /
1024substantive statements in deterministic MIR order. No new alias/effect or
nontrapping certificate is implied. Integer traps remain at their original sites.

Change only linkage, preserving symbol spelling, body, signature, alignment,
FP permissions and ownership rules. No TypedNative cloning or forced inline
attribute. LLVM's standard cost model decides subsequent inlining and constant
propagation. O0, readable-debug/shared and rejected helpers retain their original
path. Invalidate generated artifact caches. No MIR is rewritten by this rule;
MIR verifier/access/storage contracts remain unchanged. Wider families and
whole-program internalization remain deferred.

<a id="P29.5.7"></a>

### 5.7 Differential testing
For every run-pass test, compile at O0 and O2 and compare stdout, exit code, and stderr (panic messages).

<a id="P29.5.8"></a>

### 5.8 MLIR evaluation
- Time-box: 2–4 weeks.
- Prototype one concrete need (SIMD, tensor/array optimization, or loop transformations) using the MLIR C API (or a mature binding if available on Windows).
- Evaluate: does it solve a present bottleneck? Cost: build complexity, dependency weight, Windows support.
- Deliverable: an ADR recording **keep** or **drop**. The production pipeline must not depend on MLIR regardless.

---

## 6. Invariants

<a id="P29.6.1"></a>

1. Formatter is semantics-preserving and idempotent.
2. LSP diagnostics are identical to compiler diagnostics for the same file.
3. Optimizations preserve `read`/`write`/`move` and access validity.
4. Verifier runs after every MIR optimization.
5. O0 and O2 behave identically.
6. MLIR is never a production dependency without an ADR.

---

## 7. Diagnostics

Tooling reuses existing diagnostic codes. New codes:

<a id="P29.7.E2601"></a>
<a id="P29.7.W2603"></a>

| Code | Meaning |
|---|---|
| E2601 | optimizer produced invalid MIR (ICE) |
| E2610 | formatter could not write its output (`tn fmt --write`, I/O failure) |
| W2603 | formatter could not attach a comment (WARNING; preserved anyway) |

---

## 8. Test plan

<a id="P29.8.snap"></a>

| Category | Cases |
|---|---|
| property | formatter idempotence over the corpus |
| snapshot | formatter golden files |
| LSP | smoke tests: diagnostics, hover, goto-def, completion, inlay hints |
| test runner | discovery, pass/fail, filter |
| differential | O0 vs O2 stdout equality across run-pass |
| mir-check | verifier passes after every optimization pass |
| debug | DWARF line table maps to source |
| ADR | MLIR evaluation recorded |

---

## 9. Acceptance (DoD)

1. Formatter, LSP, and test runner ship and pass tests.
2. Optimizations preserve semantics (differential suite green).
3. Verifier gates every optimization.
4. Debug info usable in `cdb`/`lldb`.
5. MLIR ADR completed.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Incremental compilation complexity | Coarse file/item granularity first; refine later. |
| Optimizer invalidating access | Mandatory verify-after-opt; passes must preserve markers. |
| LSP latency | Query cache; benchmark. |
| MLIR Windows build weight | Spike only; ADR; no production dependency. |
| Formatter comment loss | Comments preserved in a side table; warning on unsafe attachment. |

---

## 11. Frozen decisions

1. Formatter is idempotent and semantics-preserving.
2. LSP is a first-class consumer of compiler diagnostics.
3. Verify-after-opt is mandatory (no exceptions).
4. O0/O2 observational equivalence is a hard requirement.
5. MLIR is evaluation-only; the production pipeline is LLVM + C.

## 12. Open decisions

- Final interface/iterator protocol syntax (Phase 24 leftovers).
- Async/concurrency model (future).
- Moving GC and precise stack maps (future).
- Stable public ABI (future).
- Exact extension/plugin mechanism (future).
