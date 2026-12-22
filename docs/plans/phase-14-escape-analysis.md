# Phase 14 — Escape Analysis

> **Revision:** 4 · **Spec:** frozen
> **Implementation status:** Partial — detalhes e histórico: [`docs/status/phase-14.md`](../status/phase-14.md)

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 4 (frozen) — rev 4 (A14-07): the escape kinds in code are `EscapeKind::{Return, ParamEscape, Closure, HeapStore, Global}`, and `EscapeInfo.escapes` is a set of kinds per local; the names and the classification of the original banner and of rev 2 (`EscapeClosure`, `EscapeHeapStore`) are the same facts under these names. No behaviour change.
>
> **Revision:** 3 (frozen) — rev 3 implements `EscapeKind::Global` through the
> Phase 45 MIR forms (`Stmt::GlobalStore`/`Stmt::StaticStore`): a stored local
> or escaping parameter is marked `Global`. Rev 2 adds conservative
> closure-capture escapes
> (`EscapeClosure`: all captures of an escaping closure escape) and heap stores
> into escaping aggregates (`EscapeHeapStore`); `EscapeInfo.escapes` records a
> *set* of kinds per local. `makeCounter`'s `count` is now marked escaping and
> classified Heap + Owned by Phase 15.

</details>
> **Dependencies:** Phase 9
> **Inputs:** MIR bodies after lowering
> **Outputs:** per-local escape classification, interprocedural summaries, reasons for `--explain-memory`
> **Estimate:** 2–3 weeks

---

## 1. Objective

Determine whether each local's storage can escape its creation frame, and through which mechanism. This drives the storage decision (Phase 15): non-escaping values may live on the stack; escaping values must use owned/region/traced storage. The analysis also produces human-readable reasons that power `--explain-memory`.

---

## 2. Scope

**In scope**
- Intraprocedural escape detection (return, closure capture, heap/global store).
- Interprocedural summaries for parameters and return values.
- Loop and conditional-binding temporaries.
- Reasons for diagnostics.

**Out of scope**
- Storage decisions (Phase 15).
- Precise field-sensitive escape (Phase 23 may sharpen).
- Alias sets (Phase 23).

---

## 3. Data model

<a id="P14.3.1"></a>
<a id="P14.3.2"></a>
<a id="P14.3.3"></a>
```text
EscapeKind =
  | NoEscape
  | EscapeReturn
  | EscapeClosure(def: DefId)
  | EscapeHeapStore
  | EscapeGlobal

EscapeInfo = Map<LocalId, Set<EscapeKind>>

FnEscapeSummary = {
  param_escapes:   Set<parameter_index>,
  returns_param:   Option<parameter_index>,   // if the returned value is exactly a param
  allocates_heap:  bool,
  new_captures:    Set<LocalId>,              // locals captured by newly created escaping closures
  reasons:         List<{ local: LocalId, kind: EscapeKind, span: Span }>
}
```

---

## 4. Interfaces

<a id="P14.4.1"></a>
```text
analyze_escape(body, call_graph) -> EscapeInfo
summarize(body) -> FnEscapeSummary
interprocedural_escape(call_graph) -> Map<DefId, FnEscapeSummary>   // SCC fixpoint
```

**Postconditions**
- Every escaping path is captured by at least one `EscapeKind`.
- Summaries are conservative (over-approximate).
- `NoEscape` means provably frame-bounded.

---

## 5. Algorithm

### 5.1 Intraprocedural marks
<a id="P14.5.1a"></a>
<a id="P14.5.1b"></a>
<a id="P14.5.1c"></a>
<a id="P14.5.1d"></a>
<a id="P14.5.1e"></a>
<a id="P14.5.1f"></a>
<a id="P14.5.1g"></a>
<a id="P14.5.1h"></a>
Walk MIR and mark locals:
```text
Return(operand = local l)                 -> EscapeReturn
Store to a field of a Heap* aggregate     -> EscapeHeapStore (owner escapes)
Store to a global/static                  -> EscapeGlobal
Closure creation capturing l:
    record l in new_captures of the closure's body
    if the closure value escapes (recursively) -> EscapeClosure
Pass l as a parameter to a call:
    consult callee summary: if param index escapes -> propagate
```

### 5.2 Interprocedural summaries (SCC fixpoint)
<a id="P14.5.2"></a>
Build the call graph; compute strongly connected components; iterate in reverse topological order:
```text
repeat until stable:
    for each function f:
        summary[f] = fresh
        walk f:
            for call g(args):
                for each arg i:
                    if i in summary[g].param_escapes: mark local of arg_i as escaping
                local escaping kinds propagate to caller's local
        merge into summary[f]
```
Monotonicity guarantees termination.

### 5.3 Closures
- A closure captures a set of locals (`new_captures`).
<a id="P14.5.3"></a>
- If the closure itself escapes (`EscapeReturn`, `EscapeHeapStore`, `EscapeGlobal`), then all captured non-`Copy` locals become escaping (`EscapeClosure`).
- If the closure does not escape, captures may remain non-escaping (Phase 17 decides capture kinds).
- Frozen baseline: until Phase 17 provides precise capture analysis, **assume all captures of a closure escape if the closure escapes**; this is conservative.

### 5.4 Conditional bindings and loops
<a id="P14.5.4"></a>
- `if let`/`while let` temporaries: the scrutinee temporary is not escaping unless its payload escapes; the temporary itself is frame-bounded.
- Loop bodies: escapes are unioned over iterations.

### 5.5 Reasons
<a id="P14.5.5"></a>
Record the span and kind for each escaping local. These become `NOTE` reasons in `--explain-memory`, e.g.:
```text
state escapes through returned closure `handler`.
```

---

## 6. Invariants

<a id="P14.6.1"></a>
1. Conservative: no escaping local is classified `NoEscape`.
<a id="P14.6.2"></a>
2. Summaries reach a fixpoint (monotone).
3. A local marked `NoEscape` has no path to `Return`, closure capture, heap store, or global store.
4. Reasons exist for every escaping local.
<a id="P14.6.5"></a>
5. Deterministic results.

---

## 7. Diagnostics

Escape analysis produces no user errors. It produces NOTE/PERF NOTE reasons consumed by Phase 15's `--explain-memory`. Failures are internal (`E9xxx`).

---

## 8. Test plan

<a id="P14.8.1"></a>
<a id="P14.8.2"></a>
| Category | Cases |
|---|---|
| unit | local returned → EscapeReturn |
| unit | local captured by an escaping closure → EscapeClosure |
| unit | local stored in a heap struct that is returned → EscapeHeapStore/Return |
| unit | local stored into a global/static → EscapeGlobal |
| unit | local used only locally → NoEscape |
| unit | recursion terminates and yields a conservative summary |
| integration | `makeCounter`'s `count` is marked escaping with a reason |

---

## 9. Acceptance (DoD)

1. Escape classifications match the manual test expectations.
2. The `makeCounter` capture is flagged escaping with a reason.
3. SCC fixpoint terminates on recursive call graphs.
4. Deterministic output.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Context-insensitive over-approximation | Documented; Phase 23 may sharpen; conservative is safe. |
| Recursion non-termination | Monotone lattice + reverse-topological SCC iteration. |
| Closure precision pending | Conservative baseline explicitly frozen until Phase 17. |

---

## 11. Frozen decisions

1. Escape kinds and summary shape.
2. Conservative over-approximation.
3. All captures of an escaping closure escape (baseline until Phase 17).
4. Reasons drive `--explain-memory`.
5. Frame-bounded means `NoEscape`.

## 12. Open decisions

- Field-sensitive escape (Phase 23).
- Context-sensitive summaries (post-MVP).
