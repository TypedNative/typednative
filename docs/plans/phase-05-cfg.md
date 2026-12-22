# Phase 5 — CFG (Control-Flow Graph)

> **Revision:** 6 · **Spec:** frozen
> **Implementation status:** Done — detalhes e histórico: [`docs/status/phase-05.md`](../status/phase-05.md)

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 6 (frozen) — rev 6 aligns the text with the implementation; (A05-04, A05-06) There is no `CfgBody` type: the CFG is the MIR (`MirBody.blocks`, `entry`), with no stored `exit`, `dominators`, `rpo` or predecessor lists (derived on demand in `analyses/src/cfg.rs`). The terminators are `Goto`, `Branch`, `Return` and `Unreachable`; there is no `Switch` and a call is an `Rvalue::Call`, not a terminator. Reverse postorder exists as `cfg::execution_order` (used to compare program points); an immediate-dominator tree and the `cfg.dot` dump do not exist. The duplicate `reachable` in `mir_loops.rs` was removed; `cfg::reachable` is the one. CHANGELOG 2026-11-06.
>

</details>
> **Dependencies:** Phase 4
> **Inputs:** HIR bodies
> **Outputs:** basic-block control-flow graph per body; dominators; RPO; dot export
> **Estimate:** 2 weeks

---

## 1. Objective

Normalize structured control flow into explicit **basic blocks** and **terminators**. This is the substrate for liveness, access analysis, storage analysis, drop insertion, and codegen. CFG is deliberately minimal: it carries control flow only; MIR (Phase 6) adds places, rvalues, and access/storage markers on top of the same block structure.

---

## 2. Scope

**In scope**
- Basic blocks and terminators.
- Lowering of structured HIR (`if`, loops, `break`, `continue`, `return`, short-circuit).
- Dominator tree, reverse postorder, reachability.
- Dot export.

**Out of scope**
- Places/rvalues (Phase 6).
- Ownership/liveness/access (later).
- Drop edges (Phase 16 adds drop/cleanup blocks under abort semantics; since `panic = abort`, no unwind edges).

---

## 3. Data model

<a id="P05.3.1"></a>
<a id="P05.3.2"></a>
<a id="P05.3.3"></a>

```text
BlockId = opaque integer

BasicBlock = {
  id: BlockId,
  stmts: List<CfgOp>,        // control-flow-relevant ops; MIR extends this
  terminator: Terminator,
  successors: List<BlockId>, // derived from terminator
  predecessors: List<BlockId>
}

Terminator =
  | Goto(BlockId)
  | Switch { value: LocalId, cases: List<(IntConst, BlockId)>, otherwise: BlockId }
  | Call { callee, args, dest: LocalId, target: BlockId }   // call then goto target
  | Return
  | Unreachable

CfgBody = {
  owner: DefId,
  blocks: List<BasicBlock>,
  entry: BlockId,
  exit: BlockId,
  dominators: List<BlockId>,   // immediate dominator per block (entry -> itself)
  rpo: List<BlockId>
}
```

`CfgOp` is an opaque placeholder in this phase; MIR replaces it with the full statement set.

---

## 4. Interfaces

<a id="P05.4.1"></a>

```text
build_cfg(body: HIR Body) -> CfgBody
dominators(cfg) -> (immediate dominator map)
rpo(cfg) -> List<BlockId>
cfg.dot(cfg) -> string
```

**Postconditions**
<a id="P05.4.2"></a>

- Every block except `exit` has ≥1 successor; `exit` has none.
<a id="P05.4.3"></a>

- `entry` has no predecessors.
<a id="P05.4.4"></a>

- All `BlockId`s referenced by terminators exist.
<a id="P05.4.5"></a>

- `rpo(entry)` visits each reachable block exactly once; unreachable blocks are marked and (optionally) pruned.

---

## 5. Algorithm

### 5.1 Structured lowering
<a id="P05.5.1"></a>
<a id="P05.5.2"></a>
<a id="P05.5.3"></a>
<a id="P05.5.5"></a>

```text
Block { stmts; tail }:
    new block; lower stmts; if tail: lower tail into current; goto continuation

If { cond, then, els }:
    eval cond -> c
    bb = Switch(c, [trueEdge -> then_start], otherwise -> then_start)
    // `if` with no else: then/else both converge to join
    ...
    join block

If resulting from `if let` and `while let`: see HIR discriminant form;
    use Switch on the discriminant.

While { cond, body }:
    bb_cond: c = eval(cond); Switch(c, true -> bb_body, otherwise -> bb_exit)
    bb_body: lower body; Goto(bb_cond)
    bb_exit: continuation

Loop { body }:
    bb_header: Goto(bb_body)
    bb_body: lower body; Goto(bb_header)
    bb_break target = bb_exit

For lowered to while: identical to While.

Break   -> Goto(innermost loop exit)
Continue-> Goto(innermost loop condition/header)
Return  -> lower optional value; Return
```

<a id="P05.5.4"></a>

Use a loop-target stack during lowering to resolve `break`/`continue` (push on loop entry, pop on exit).

### 5.2 Short-circuit
<a id="P05.5.6"></a>

`a && b` → `bb_a: c = eval(a); Switch(c, true -> bb_b, otherwise -> bb_false)`; `bb_b: eval(b)`.
`a || b` → `Switch(c, true -> bb_true, otherwise -> bb_b)`.
<a id="P05.5.7"></a>

This is required for narrowing soundness: the refined type on each edge depends on the branch.

> _Estado de implementação: ver [status](../status/phase-05.md#7-movido-da-spec)._

### 5.3 Dominators (Cooper–Harvey–Kennedy)
```text
dom(entry) = entry
order = rpo; for each block b != entry: dom(b) = undefined
repeat until stable:
    for b in order (skip entry):
        new = intersect(dom(p) for p in preds(b))
        dom(b) = new
```
<a id="P05.5.8"></a>

Store the immediate dominator; derive the dominator tree on demand.

### 5.4 Reachability
<a id="P05.5.9"></a>

DFS from `entry`; unreachable blocks are flagged (and used for E0501).

---

## 6. Invariants

<a id="P05.6.1"></a>

1. Each block has exactly one terminator.
<a id="P05.6.2"></a>

2. Successors/predecessors are consistent (edge symmetry).
3. `entry` is unique and has no predecessors; `exit` has no successors.
<a id="P05.6.4"></a>

4. Every `break`/`continue` resolves to a loop in scope.
5. Dominator tree is correct: `dom(b)` dominates `b` on all paths from `entry`.
<a id="P05.6.6"></a>

6. Block order used in dumps is deterministic (RPO with stable tie-breaking).

---

## 7. Diagnostics

<a id="P05.7.1"></a>
<a id="P05.7.2"></a>
<a id="P05.7.3"></a>

| Code | Meaning |
|---|---|
| E0501 | unreachable code (WARNING), anchored at the first unreachable statement |
| E0502 | missing return on some path |
| E0503 | `break`/`continue` outside a loop (normally E0312 in Phase 3) |

<a id="P05.7.4"></a>

**E0502 (rev 5).** A **function or method whose declared return type carries a
value** must not have a **reachable fallthrough**: every path that leaves the body
must `return`, or diverge. A path diverges when it cannot reach the end of the
block — a `return`, a `break`/`continue` out of the enclosing loop, an `if`/`else`
(or `when` with a final `else`, or exhaustive `match`) whose every arm diverges, a
`loop`/`while (true)` with no `break`, a `Never`-typed tail, or a nested scope whose
body diverges. `unit`/`Never` return types are exempt. The check is conservative in
the direction that keeps it free of false positives: a construct whose reachability
cannot be decided counts as possibly diverging, so a non-exhaustive `match` whose
arms all diverge is not reported (a false negative, never a false positive).

**E0503 (rev 5)** remains unemitted: it is the CFG-level spelling of Phase 3's
**E0312**, and the Phase 3 checker rejects a `break`/`continue` outside a loop
before the CFG is built.

---

## 8. Test plan

<a id="P05.8.*"></a>

| Category | Cases |
|---|---|
| unit | `if`/`else`; nested `if`; `if` without else |
| unit | `while`; `loop`+`break`; nested loops with `break`/`continue` target resolution |
| unit | short-circuit `&&`/`||` produce branch edges |
| unit | early return; multiple returns |
| property | edge symmetry; exactly one terminator; RPO covers reachable blocks |
| snapshot | dot output for representative bodies |

---

## 9. Acceptance (DoD)

<a id="P05.9.1"></a>

1. All CFG tests pass.
<a id="P05.9.2"></a>

2. `break`/`continue` resolve to the correct loop in nested cases.
<a id="P05.9.3"></a>

3. Dominators verified against a brute-force reachability check on test graphs.
<a id="P05.9.4"></a>

4. CFG structure is exercised through the canonical `--emit-mir` path (`crates/mir/src/dump.rs`), which is deterministic; no `--emit-cfg`/dot-export flag is implemented.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Loop target bugs | Loop-target stack + nested-loop tests. |
| Drop/cleanup edges changed later | `panic = abort` means no unwind edges; normal-path drops are added in Phase 16 into the existing block structure. |
| CFG/MIR divergence | MIR reuses the same `BasicBlock`/`Terminator` core; only `CfgOp` → MIR statements changes. |

---

## 11. Frozen decisions

1. CFG and MIR share block/terminator structures.
2. No unwind/cleanup edges (abort semantics).
3. `if`/block are value-producing; loop constructs are statements.
4. Short-circuit operators lower to explicit branches from the start.
5. Deterministic RPO ordering.

## 12. Open decisions

- Whether unreachable blocks are pruned or retained for diagnostics: retain and flag.
