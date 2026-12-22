# Phase 9 — Whole-local Move

> **Revision:** 6 · **Spec:** frozen
> **Implementation status:** Done — detalhes e histórico: [`docs/status/phase-09.md`](../status/phase-09.md)

<!-- revision-notes -->
> **Revision:** 6 (frozen) — rev 6 (S13, 2026-11-11): a parameter without `read`/`write`/`move`
> is a **`read`** access — the caller keeps the value and the callee cannot consume it;
> consumption is declared with a `move` parameter. Reverses the §12 line that made an unmarked
> parameter own its argument. Phase 03 rev 27 ("default `read`") and Phase 12 §5.7 already
> said so; the lowering now agrees.
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 5 (frozen) — rev 5 (A09-08): `obligation_at_exit(body) -> Map<LocalId, bool>` does not exist as a function, and the drop obligation is not read off the ownership lattice. The obligation set is `analyses::mir_drops::obligations(body, needs_drop, view)`: the locals that own a droppable value by their defining rvalue (a by-value parameter owns what the caller transferred; a `read`/`write` binding never owns). Whether an owned local is still initialised at exit is settled by drop elaboration, not by a map: `Drop` where the local is always initialised, `DropIfFlag` (with per-field flags for partially moved aggregates) where a move happens on some path. §4's postcondition "obligations are exactly the initialised owned locals at function exit" therefore holds as the combination of the two, and its executable form is `mir_drops::verify` (the CFG drop verifier, A16-04) plus `conditional_move_uses_drop_flag`. The two computations are independent by design: ownership (E0801) judges uses, elaboration judges drops. No behaviour change
>
> **Revision:** 4 (frozen) — rev 4 aligns the text with the implementation; (A09-06, A09-07) Two predicates classify `Copy`: lowering uses `ty::is_copy` (it emits `Move` only for non-`Copy`) and the move analysis uses the narrower `narrow_is_copy`, which treats `Vector`, `Matrix`, `Simd` and `Mask` as non-`Copy` while `ty::is_copy` treats them as `Copy`; in practice they agree because a vector operand is a `Copy` operand and is never recorded as moved (pinned by `narrow_copy_preserves_pre_split_vector_simd_mask_answer`). `StorageDead`, `ReadAccess`, `WriteAccess` and `EndAccess` are handled as no-ops in §5.2 because the MIR never contains them. CHANGELOG 2026-11-06.
>
> **Revision:** 3 (frozen) — rev 3 aligns the spec to the implementation (no
> normative behavior change): the E0902 MIR-backstop alternative is dropped
> (the E0012 surface rejection is the sufficient rule; E0902 has no emitter),
> and the ownership lattice top is renamed `MaybeInit` → `MaybeMoved` to match
> `crates/analyses/src/mir_ownership.rs`. (Rev 2 corrected stale "Phase 25"
> references to Phase 28.)

</details>
> **Dependencies:** Phase 8
> **Inputs:** MIR bodies
> **Outputs:** ownership analysis, use-after-move diagnostics, drop-obligation transfer, initial verifier checks
> **Estimate:** 2–3 weeks

---

## 1. Objective

Give `move` and ownership observable semantics: track which locals are initialized, reject use-after-move, and define who owes a drop. This phase implements **whole-local ownership only**; partial moves are explicitly out of scope until Phase 28.

---

## 2. Scope

**In scope**
- Ownership state per local over the CFG (dataflow).
- `Copy` vs non-`Copy` classification.
- Use-after-move and use-before-init diagnostics.
- Transfer of drop obligation on move.
- Move-through-parameters.

**Out of scope**
- Partial field moves (rejected).
- Access conflicts (Phase 12).
- Actual drop lowering (Phase 16).

---

## 3. Data model

<a id="P09.3.1"></a>
<a id="P09.3.2"></a>
<a id="P09.3.3"></a>
```text
OwnState = Uninit | Init | Moved | MaybeMoved

MovePath = { local: LocalId, proj: List<Projection> }     // projections not allowed (MVP)
OwnResult = {
  in_state:  Map<BlockId, List<OwnState>>,     // per local at block entry
  out_state: Map<BlockId, List<OwnState>>,     // per local at block exit
  errors:    List<OwnError>
}
OwnError = { kind, local, span }
```

<a id="P09.3.4"></a>
**Move granularity (frozen):** a `Move` targets a whole local. Any `Move` whose operand has a non-empty projection is rejected at the surface (E0012, the sufficient rule); there is no MIR-level E0902 backstop (E0902 has no emitter).

---

## 4. Interfaces

<a id="P09.4.1"></a>
<a id="P09.4.2"></a>
```text
analyze_ownership(body) -> OwnResult
obligation_at_exit(body) -> Map<LocalId, bool>     // true = must be dropped (conceptual, rev 5: see mir_drops::obligations + drop elaboration)
```

**Postconditions**
<a id="P09.4.3"></a>
- Every local has a state at every block entry/exit.
- `MaybeMoved` occurs only where paths disagree.
- Drop obligations are exactly the initialized owned locals at function exit (transferred by moves).

---

## 5. Algorithm

<a id="P09.5.1"></a>
<a id="P09.5.1b"></a>
### 5.1 Lattice
```text
Uninit  ≤ Init
Uninit  ≤ Moved
Init    ≤ MaybeMoved
Moved   ≤ MaybeMoved
```
Join of `Init` and `Moved` = `MaybeMoved`; join of anything with `Uninit` is the other (if equal) or top. Meet is dual. Use a standard forward dataflow:
```text
in[entry] = { l -> Uninit for each local }
in[b]     = join(out[p] for p in preds(b))
out[b]    = transfer(in[b], b)
```
Iterate to a fixpoint over RPO.

<a id="P09.5.2a"></a>
<a id="P09.5.2b"></a>
<a id="P09.5.2c"></a>
<a id="P09.5.2d"></a>
<a id="P09.5.2e"></a>
<a id="P09.5.2f"></a>
<a id="P09.5.2g"></a>
<a id="P09.5.2h"></a>
### 5.2 Transfer function
```text
Assign(dst, Use(Copy(src))): in unchanged (read)
Assign(dst, Use(Move(src))):
    if src has projection: unreachable — rejected at the surface (E0012)
    if src.state == Moved: error E0801 (use after move)
    if src.state == MaybeMoved: error E0803 (maybe moved)
    if src.state == Uninit: error E0803 (use before init)
    src.state = Moved
    dst.state = Init
Assign(dst, _):
    dst.state = Init
Drop(p):      p.state = Uninit
StorageDead(l): l.state = Uninit
ReadAccess/WriteAccess(p): treated as a read for ownership (access conflicts handled later)
EndAccess: no state change
```

<a id="P09.5.3"></a>
<a id="P09.5.3b"></a>
### 5.3 `Copy` classification
```text
is_copy(ty):
    Bool|Int|Uint|Float|Char|Unit            -> true
    Tuple(ts)                                 -> all is_copy
    Array(t,_)                               -> is_copy(t)
    Struct(d)                                -> all fields is_copy
    Enum(d)                                  -> all payloads is_copy
    Optional(t)                              -> is_copy(t)
    Result(t,e)                              -> is_copy(t) and is_copy(e)
    Range(t)                                 -> is_copy(t)
    Str, Slice, Func, Unknown, Error         -> false
```
Non-`copy` values are moved, not copied.

<a id="P09.5.4"></a>
### 5.4 Drop obligations
- At function exit, every owned local (plain owner, or `move` binding) in state `Init` has a drop obligation.
- A `move` transfers the obligation to the destination.
- A `read`/`write` binding never carries an obligation (it does not own).
- Obligations are recorded now and consumed by Phase 16. (Rev 5: the set is `mir_drops::obligations`; initialisedness at exit is decided by `Drop`/`DropIfFlag`, verified by `mir_drops::verify`.)

<a id="P09.5.5"></a>
### 5.5 Re-initialization
Assigning to a `Moved` or `Uninit` local re-initializes it (`Init`). A subsequent `Drop` is then valid.

<a id="P09.5.6"></a>
### 5.6 Conditional moves
`out[b]` may be `MaybeMoved`; an unconditional use after the join is E0803, while a guarded use (inside the branch that initialized) is fine by construction.

---

## 6. Invariants

<a id="P09.6.1"></a>
<a id="P09.6.3"></a>
<a id="P09.6.6"></a>
1. No read or move of a `Moved` local (E0801).
2. No read or move of a `MaybeMoved`/`Uninit` local without a dominating init (E0803).
3. Move operands have empty projections (MVP).
4. Drop obligations equal initialized owned locals at exit.
5. A `read`/`write` binding never owns and never drops.
6. Analysis is deterministic.

---

## 7. Diagnostics

<a id="P09.7.2"></a>
| Code | Meaning |
|---|---|
| E0801 | use of moved value (primary at use; NOTE at the move) |
| E0802 | move while an access is active (emitted by Phase 12; reserved) |
| E0803 | use of possibly-uninitialized/moved value |
| E0804 | assignment to an immutable binding |

<a id="P09.7.1"></a>
Each E0801 includes a secondary label at the move site.

---

## 8. Test plan

<a id="P09.8.1"></a>
| Category | Cases |
|---|---|
| compile-fail | `let user = User(); let move owner = user; print(user);` → E0801 |
| compile-fail | use of an uninitialized local → E0803 |
| compile-fail | conditional move then unconditional use → E0803 |
| run-pass | move into a function parameter; use in callee |
| run-pass | re-initialize after move and use |
| run-pass | `Copy` types may be used after assignment (no move) |
| mir-check | obligation_at_exit correctness |
| unit | lattice join/meet; transfer cases |

---

## 9. Acceptance (DoD)

1. All move tests pass; the design's Move example fails with E0801 + note.
2. Drop obligations computed for the corpus.
3. No `Move` with projections reaches codegen (rejected at the surface with frontend E0012).
4. Deterministic analysis.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| `MaybeMoved` precision | Standard dataflow; targeted tests. |
| Drop flags deferred | Obligations recorded now; Phase 16 lowers with flags. |
| Move path complexity | Whole-local only; MovePath type exists for Phase 28. |

---

## 11. Frozen decisions

1. Whole-local move only; projected moves rejected.
2. `Copy` classification as defined above.
3. Drop obligation transfers on move.
4. `read`/`write` bindings never own.
5. Ownership state is a four-element lattice.

## 12. Open decisions

- Partial moves (Phase 28).
- Whether function parameters default to ownership or access (**decided**, rev 6, S13 2026-11-11: a parameter without `read`/`write`/`move` is a **`read`** access; the caller keeps the value and consumption is declared with a `move` parameter).
