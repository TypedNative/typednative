# Phase 4 — HIR (High-level IR)

> **Revision:** 4 · **Spec:** frozen
> **Implementation status:** Done — detalhes e histórico: [`docs/status/phase-04.md`](../status/phase-04.md)

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 4 (frozen) — rev 4 aligns the text with the implementation; (A04-08) §5.2's `?` operator was removed with Phase 03 rev 14; the failure-handling forms lower through `ElseResidual { Return, Bind, Fallback }` (`try … else`). A template literal lowers to the dedicated `Expr::Format` node (§5.1's concat form is not used). `for … of` over a user type lowers through the `next()` protocol (Phase 50 §5.5), which supersedes the open question of §12. **E0401** is emitted by the type checker for an unsupported nested enum-variant pattern, not by HIR lowering, and **E0402** has no emitter because `?` is gone. CHANGELOG 2026-11-06.
>

</details>
> **Dependencies:** Phase 3
> **Inputs:** typed AST + `DefTable` + `Resolution` + type maps
> **Outputs:** HIR crate, `--emit-hir`
> **Estimate:** 3–4 weeks

---

## 1. Objective

Convert the typed AST into a **resolved, desugared, fully typed** representation. HIR is where surface conveniences (`if let`, `while let`, `for`, template strings, `?`, `Ok`/`Err`) are expanded into a small set of primitive forms. After Phase 4 no later phase needs to know about surface syntax.

---

## 2. Scope

**In scope**
- Desugaring of: template strings, `?`, `if let`, `while let`, `for...of`, `for...in`, Optional shorthand, `Ok`/`Err`, closures (structural capture collection).
- Materialization of default `read` access.
- Temporary lifetime rules for conditional bindings.
- HIR data model and lowering.

**Out of scope**
- CFG construction (Phase 5).
- Ownership/access/storage (later).

---

## 3. Data model

<a id="P04.3.1"></a>
<a id="P04.3.2"></a>
<a id="P04.3.3"></a>
<a id="P04.3.4"></a>
```text
BodyId = opaque integer
LocalId = opaque integer

HirCrate = { items: Map<DefId, HirItem>, bodies: Map<DefId, Body> }

HirItem =
  | Struct { fields: List<{ field: DefId, ty: TyId }> }
  | Enum   { variants: List<{ variant: DefId, payload: List<TyId> }> }
  | Fn     { params: List<LocalId>, ret: TyId }

Body = {
  owner: DefId,
  params: List<LocalId>,
  locals: List<LocalDecl>,
  root: ExprId,
  types: Map<ExprId, TyId>,          // copied/kept from typeck
  narrow: Map<ExprId, TyId>,
  captures: Map<DefId, List<Capture>>  // for closures
}

LocalDecl = { id: LocalId, name: Option<Symbol>, ty: TyId,
              access: Access, storage: Option<StorageIntent>,
              mutable: bool }

ExprId = opaque integer
Expr = { id: ExprId, span: Span, ty: TyId, kind: ExprKind }
ExprKind =
  | Literal(Const)
  | Local(LocalId)
  | Binary(Op, Expr, Expr)
  | Unary(Op, Expr)
  | Call { callee: CallTarget, args: List<Expr> }
  | Field { base: Expr, field: DefId }
  | Index { base: Expr, index: Expr }
  | Tuple(List<Expr>)
  | Array(List<Expr>)
  | Struct { def: DefId, fields: List<(DefId, Expr)> }
  | EnumCtor { variant: DefId, payload: List<Expr> }
  | ResultCtor { is_ok: bool, value: Expr }
  | Range { start: Option<Expr>, end: Option<Expr>, inclusive: bool }
  | Block { stmts: List<Stmt>, tail: Option<Expr> }
  | If { cond: Expr, then: Expr, els: Option<Expr> }        // branches are block exprs
  | Try { operand: Expr }                                   // lowered, see 5.2
  | Is { scrutinee: Expr, ty: TyId }
  | Access { kind: Access, place: Expr }                    // read/write/move handle
  | Closure { def: DefId, captures: List<Capture> }

CallTarget = Direct(DefId) | Indirect(Expr)   // closures

Stmt =
  | Let { local: LocalId, init: Option<Expr> }
  | Assign { place: Expr, value: Expr }
  | Drop { place: Expr }             // inserted later (Phase 16); reserved now
  | Expr(Expr)

Capture = { kind: CaptureKind, source: LocalId, ty: TyId }
CaptureKind = ByCopy | ByMove | ByRead | ByWrite
```

### 3.1 Types in HIR
<a id="P04.3.5"></a>
Every `Expr` carries `ty: TyId`. `LocalDecl.ty` is authoritative for locals. No `Infer` appears in HIR.

---

## 4. Interfaces

<a id="P04.4.1"></a>
```text
lower(crate, defs, res, types, narrow) -> { hir: HirCrate, errors }
Ctx.hir_body(DefId) -> Body
```

**Postconditions**
<a id="P04.4.2"></a>
- HIR contains no surface-only nodes (no `Template`, no `IfLet`, no `WhileLet`, no `ForOf/ForIn`).
- All defaults resolved (`read` for conditional/loop bindings unless explicit).
- Every closure has a capture list (kinds may be `ByMove` etc.; final classification in Phase 17 may refine).

---

## 5. Algorithm (desugarings)

### 5.1 Template string
<a id="P04.5.1"></a>
`Template{ parts }` becomes `Call(string_concat, [to_string(p1), to_string(p2), ...])` with `to_string` overloads per printable type (builtins). Result type `Str`.

### 5.2 `?` operator
<a id="P04.5.2"></a>
`Try(e)` where `e : Result(T, E)` lowers to:
```text
let tmp = e
match tmp {
    Ok(v)  => v
    Err(err) => return Err(err)
}
```
There is **no `From` conversion** in the MVP; the error types must already match. For `Optional(T)`:
```text
let tmp = e
match tmp { Some(v) => v, None => return None }   // None of the function's Optional return
```
(If the function does not return a matching `Result`/`Optional`, Phase 3 already emitted E0307.)

### 5.3 `if let`
<a id="P04.5.3"></a>
```text
let tmp = scrutinee                      // evaluated ONCE
match discriminant(tmp) {
    matches(PAT) => {
        bind PAT names with the declared access   // default: read
        <then block>
    }
    _ => <else block or unit>
}
```
**Temporary lifetime:** `tmp` must remain live until the end of the success branch (design §54.7). Lowered by placing `tmp`'s drop at the join point after the branch.

### 5.4 `while let`
<a id="P04.5.4"></a>
```text
loop {
    let tmp = scrutinee                   // re-evaluated each iteration
    match discriminant(tmp) {
        matches(PAT) => { bind names; <body> ; drop(tmp) }
        _ => break
    }
}
```
**Temporary lifetime:** `tmp` lives only for the current iteration (design §54.8).

### 5.5 `for...of`
<a id="P04.5.5"></a>
```text
let iterable = <expr>
let index = 0
let len = Len(iterable)
while index < len {
    <binding access> value = ReadElement(iterable, index)   // Read; or mutable for `for write`
    <body>
    // rev 3: only for `for write ... of` over a Slice with a plain binding
    IndexSet(iterable, index, value)                        // element store-back (G22)
    index = index + 1
}
drop(iterable)
```
- Default access is `read`; `for write` produces a mutable element access. `for move` is rejected earlier.
- For `Range`, the lowering uses the range bounds directly rather than `Len`/`ReadElement` (Phase 22 collection protocol may generalize).
<a id="P04.5.5b"></a>
- **rev 3 (`for write` store-back, G22).** Because the binding is a by-value copy,
  `for write` adds a bounds-checked element store (`IndexSet`, the write
  counterpart of `ReadElement`) after the body and before the increment, so
  mutations are observable after the loop. The store-back is emitted only for a
  plain binding over a `Slice`; a destructuring pattern binds `read` leaves, and
  a `Range` has no element place (recorded gap — should be E1301). A user
  `break` exits before the store-back; `continue` in a `for` is a pre-existing
  separate lowering defect. These edge cases are recorded in the changelog
  (phase-04 rev 3 / phase-13 rev 3).

### 5.6 `for...in`
<a id="P04.5.6"></a>
Same as `for...of` but the bound value is the `index` itself (indices/keys), not the element.

### 5.7 Closures
<a id="P04.5.7"></a>
An anonymous `Fn` item is created for the closure body; free variables are collected into `Capture` entries:
- `Copy` types default `ByCopy`.
- Owned types default `ByMove`.
- `read`/`write` accesses default `ByRead`/`ByWrite` only if the closure does not escape; otherwise Phase 17 forces owned capture.
HIR records captures but does not finalize ABI.

### 5.8 Access intents
<a id="P04.5.8"></a>
`read`/`write`/`move` on bindings and params become `LocalDecl.access`; a `read`/`write` binding from `if let`/loops is materialized as an `Access` expression handle for later MIR.

---

## 6. Invariants

1. HIR is fully typed; every `Expr.ty` is concrete.
2. No surface-only construct survives.
3. `if let` scrutinee is evaluated exactly once and lives to the end of the success branch.
4. `while let` scrutinee is evaluated once per iteration and dropped at iteration end.
5. `for...of` never implicitly moves its collection.
<a id="P04.6.6"></a>
6. `Ok`/`Err` become `ResultCtor`.
7. Every closure has a capture list.
<a id="P04.6.8"></a>
8. HIR preserves the distinction between type refinement and access declaration.

---

## 7. Diagnostics

| Code | Meaning |
|---|---|
| E0401 | internal: unsupported pattern in a position that requires irrefutability |
| E0402 | `?` lowering type mismatch (defensive; Phase 3 normally catches) |

Most errors in this phase are internal (`E9xxx`) because Phase 3 should have caught user mistakes. E0401/E0402 exist for defensive checks.

---

## 8. Test plan

| Category | Cases |
|---|---|
| snapshot | `--emit-hir` for every desugaring |
| run-pass | templates; `?`; `if let`; `while let`; `for...of`; `for...in` |
| invariant | `if let` temporary lives to branch end (structural HIR check) |
| invariant | `while let` temporary per iteration (structural HIR check) |
| invariant | no `Template`/`IfLet`/`WhileLet`/`ForOf`/`ForIn` nodes remain |
| unit | closure capture list is complete for a nested function |

---

## 9. Acceptance (DoD)

1. All desugarings snapshot-tested.
2. Structural invariant checks pass (no surface nodes; temporary lifetimes as specified).
3. `--emit-hir` output is deterministic.
4. HIR passes a structural validator that every `Expr.ty` is present and non-`Infer`.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| HIR too far from MIR | Keep HIR structurally close to MIR (blocks, places, temps). |
| Temporary lifetime bugs | Explicit HIR invariants + structural tests. |
| Range iteration semantics undefined | Treat `Range` as a builtin iterable with explicit lowering. |

---

## 11. Frozen decisions

1. HIR expands all surface sugar; only `Is`/`Closure` retain semantic identity.
2. `if let` scrutinee evaluated once; lives to branch end.
3. `while let` scrutinee re-evaluated per iteration.
4. Default access for conditional/loop bindings is `read`.
5. No `From` conversion for `?`.
6. Closures captured structurally (final kinds in Phase 17).

## 12. Open decisions

- Exact runtime representation of ranges (Phase 7/22).
- Whether `for...of` over user types is rejected here or in Phase 24 (currently: only builtins `Array`, `Slice`, `Range`).
