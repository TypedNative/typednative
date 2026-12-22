# Phase 28 — Partial / Consuming Moves

> **Revision:** 14 · **Spec:** frozen
> **Implementation status:** Partial (increments I1–I5, I7) — detalhes e histórico: [`docs/status/phase-28.md`](../status/phase-28.md)

<!-- revision-notes -->
> **Revision:** 14 (frozen) - rev 14 (S25, 2026-11-15): the `--partial-moves` gate is a **package declaration** as well as an invocation. `package.tn.json` may carry `"semantics": { "partial_moves": true }`, and every source file of that package is then parsed with the gate **on**; a package that does not declare it keeps the default (off, **E0012**), and so does a source that belongs to no package. The switch is applied per **module**, by the owning package, which is why the package graph is resolved **before** any source is parsed (the root included) - a compilation may mix a package that enables the form with a dependency that does not, and each is judged by its own declaration. `--partial-moves` remains a build-wide **override**: it can only turn the gate on. §13.2's gate now exists; its spelling is settled as this manifest key plus the CLI override. Tests `crates/driver/tests/packages.rs::a_package_declares_partial_moves` and `a_dependency_is_checked_under_its_own_semantics`; CHANGELOG 2026-11-15.
>
> **Revision:** 13 (frozen) - rev 13 (S17, 2026-11-12): `string` is `Copyable` and
> drop-free, so it is not an example of a `NeedsDrop` type (§5.2). No rule changed; the
> predicate this section defines is unchanged.
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 12 (frozen) — rev 12 records what the model and the interfaces actually are, without changing behaviour (A28-06, A28-07). §3/§4 are *conceptual*: the realization is `Projection::{Field, Payload, Index}` move paths in the ownership analysis and the `Rvalue::MoveField`/`MovePayload`/`MoveIndex` operations lowered from the source forms (`MoveIndex` is the constant-index element move of Phase 54 §2.7 item 2; a runtime index is **E2509**); none of the §3 type names or §4 function names exists as a symbol, and the drop obligations are verified by the MIR drop analysis. §7 gains **E2509** (the bounded-slice boundary) in its table. §9.5's "suite with the flag on and off" is automated by `crates/driver/tests/partial_moves_suite.rs`: the whole corpus runs with `--partial-moves` on (`TN_TEST_EXTRA_FLAGS`), and only the fixtures that pin the gate's own E0010-E0012 may change verdict. CHANGELOG 2026-11-06.
>
> **Revision:** 11 (frozen) — rev 11 makes a non-`Copy` field consumed in a
> **value position** (an owned `let` initializer, a by-value argument, a
> `return`) the same partial move as `let move f = obj.f` (§5.2): **E0012**
> when `--partial-moves` is off, `Rvalue::MoveField` when it is on. A `Copy`
> field stays a copy, a `read`/`write` borrow does not move it, and a field of
> a type with a declared destructor or a nested/non-local projection remains
> **E2509**. No second ownership model: the form reuses `try_field_move`. Rev 10
> lands the per-field drop flags §5.6 requires
> (§13.4(3) had resolved §5.6 "by sub-place neutralization", which is not enough
> when the moved field's *type* declares a destructor: the aggregate glue still
> called it on the zeroed slot). A moved sub-place now gets its own `bool` flag —
> set at entry, cleared by the move, set again by a re-initialization —
> `Stmt::DropIfFlag` carries the moved sub-places with their flags, and both
> backends drop a listed field only while its flag is set. Rev 10 also adds the
> §13.6 boundary that moving a field out of a type which *declares* a destructor
> is **E2509**: such a destructor assumes its fields are intact.
>
> **Revision:** 9 (frozen) — rev 9 makes a non-`move` pattern binding of a payload a *borrow* (§5.7): the binding is a non-owning alias with no drop obligation, and the scrutinee keeps its one drop obligation. Using such a binding by value (a by-value argument, a `let` that owns, a `return`, a by-move closure capture) is **E2510**. rev 8 (frozen) — rev 8 withdraws the rev-7 sentence that an implicit binding moves a `string`: that described a behaviour the compiler does not yet have (a pattern binding of a non-`Copy` payload still consumes it). Rev 7 removes the statement in §5.2 that `string` is `Copyable`, which aligns the text with Phase 50 P50-07-R4 (owning handles are not `Copyable`); duplication is the explicit `clone` of Phase 03 §5.10. The pattern-binding rule is restated once its lowering lands. rev 6 (frozen) — rev 2 renumbered from Phase 25 by the
> interfaces/classes roadmap revision; rev 3 recorded the G06 implementation
> disposition (§13); rev 4 lands the minimum coherent slice **I1 + I2 + I3**,
> plus I4, behind the mandatory `--partial-moves` compiler gate (§13.2): the
> move-path model, partial field moves with E2507/E2508/E2509 diagnostics,
> exactly-once drop via sub-place neutralization, and reinitialization. Rev 5
> lands the payload-level slice **I5 + I7**: a pattern-level `move` binding of a
> direct payload of an owned local enum/`Result`/`Optional` (`.Variant(move x)`,
> `Ok(move x)`/`Err(move x)`, `if (let move x = e)`, `while (let move x = e)`)
> behind the same gate, with the moved payload sub-place neutralized in both
> backends. Nested/non-local payload moves and `for move` (I6) remain open.
> Rev 6 freezes the implicit payload-binding boundary (§5.7): an implicit
> binding reads a `Copyable` payload (the source aggregate keeps its drop
> obligation) and takes ownership of a non-`Copyable` one exactly as a `move`
> binding does.

</details>
> **Dependencies:** Phase 24
> **Inputs:** MIR; previously deferred moving constructs
> **Outputs:** partial field moves, `if let move`, `for move ... of`, consuming iterators, container partial-state semantics, per-field drop flags
> **Estimate:** 6–10 weeks (feature-gated)

## Notas de revisão (normativas)

- **Dependency.** Depends on drop flags (Phase 16).

---

## 1. Objective

Revisit the consuming semantics deliberately deferred from the MVP. This phase lifts the whole-local restriction: values may be moved out of aggregates field-by-field, patterns may consume payloads, and iteration may consume a collection. It is the largest semantic expansion and must be gated behind a feature flag until fully validated.

---

## 2. Scope

**In scope**
- Partial field moves from structs/tuples, and constant-index element moves from fixed arrays (`MoveIndex`, Phase 54 §2.7; rev 12).
- `let move field = obj.field`.
- `if (let move value = optional)`.
- `for move value of collection`.
- Consuming iterators.
- Partially initialized aggregates and reinitialization.
- Per-field drop flags.
- Pattern partial ownership.
- CFG merge states for partially moved values.

**Out of scope**
- Moving GC.
- Concurrency.
- Reflection.

---

## 3. Data model

<a id="P28.3.u1"></a>

```text
MovePath = { base: LocalId, path: List<Projection> }        // now non-empty paths allowed

PartialState = Map<MovePath, OwnState>                       // per sub-place
// OwnState from Phase 9 reused, now per move path.

FieldDropFlag = { path: MovePath, flag_local: LocalId }

ContainerState = sum {
  Full,
  PartiallyMoved(Set<MovePath>),
  Consumed
}
```

---

## 4. Interfaces

<a id="P28.4.u1"></a>

```text
analyze_partial_ownership(body) -> PartialState
lower_consuming_patterns(body) -> body'
lower_consuming_iteration(body) -> body'
verify_partial_drops(body) -> List<Diagnostic>
```

**Postconditions**
- Every sub-place has an ownership state.
- No use of a moved sub-place.
- Every initialized sub-place is dropped exactly once.
- Re-initialization of a moved sub-place is tracked.
- Consuming iteration leaves the collection in a valid (possibly consumed) state.

---

## 5. Algorithm

<a id="P28.5.1.1"></a>

### 5.1 Move path granularity
Extend Phase 9 from whole locals to move paths:
```text
state[p] for each move path p = {base, path}
Move(path):  state[path] = Moved; parent aggregate state derived as PartiallyMoved
```
Sub-place states form a tree; reading a parent requires all descendant fields not moved (or the parent itself not moved).

<a id="P28.5.2.1"></a>
<a id="P28.5.2.4"></a>

### 5.2 Partial moves
```text
let move name = obj.name:
    require obj.name is an owned field
    state[obj.name] = Moved
    bind `name` to the moved value (new local owns it)
    obj is now PartiallyMoved({ name })
```

<a id="P28.5.2.2"></a>

Partial moves of `Copy` fields are copies, not moves (no state change for the source).

<a id="P28.5.2.5"></a>

**Value-position field consumption (rev 11).** Consuming a non-`Copy` field in
a **value position** — an owned `let` initializer (`let b = obj.f`), a by-value
argument, a `return` — is a partial move of that field, exactly as
`let move f = obj.f` is: the field's move path becomes `Moved` and the
destination owns it. The form is gated by `--partial-moves` (§13.2) or by the
module's package declaring `semantics.partial_moves` (rev 14): with the gate off
it is **E0012** ("partial move deferred"); with the gate on it lowers to
`Rvalue::MoveField`. A `Copy` field is an ordinary copy (the paragraph
above). A `read`/`write` borrow of the field does not move it. A field of a
type that declares a destructor, and a nested/non-local projection, remain
**E2509** (the bounded slice of §13.6). A later use of the moved field is
**E2507**; using the aggregate as a whole is **E2508**.

<a id="P28.5.3.1"></a>

### 5.3 `if let move`
```text
// Optional/Result stored in a variable
if (let move value = maybeUser):
    move the payload out of the container
    container becomes PartiallyMoved / consumed for that variant
    bind `value` owning the payload
    run branch
    // on the else path the container is unchanged
```
This requires container partial-state semantics: after moving the payload, the container must not be used as a whole; only the non-moved parts may be used.

<a id="P28.5.4.1"></a>

### 5.4 `for move ... of`
```text
for move value of collection:
    consuming iteration: each element is moved out of the collection
    collection transitions to Consumed / PartiallyMoved as elements are moved
    using the collection after the loop is an error (unless reinitialized)
```
Consuming iterators expose a `next` that returns owned elements and mutates the collection state.

<a id="P28.5.5.1"></a>

### 5.5 Reinitialization
Assignment to a moved sub-place re-initializes it. The aggregate returns to a valid state when all moved sub-places are reinitialized (or the whole aggregate is reassigned).

<a id="P28.5.6.1"></a>

### 5.6 Per-field drop flags
```text
for each owned sub-place p that may be moved conditionally:
    flag[p] guards the drop of p
    move(p) clears flag[p]
    init(p) sets flag[p]
```
Drop glue for an aggregate checks child flags and drops only still-owned fields.

<a id="P28.5.7.1"></a>

### 5.7 Pattern partial ownership
Patterns may bind owned payloads (with `move`), yielding ownership of precisely the matched sub-place while leaving unmatched parts in a defined state. This is what makes `if let move` and consuming `match` sound.

An **implicit** (non-`move`) payload binding is a *read* binding (rev 6):
```text
bind v = payload of e:               // no `move`
    v borrows the payload            // a non-owning alias: v has no drop obligation
    the source keeps its drop obligation   // exactly one, on e's path
    a by-value use of v              // E2510 (rev 9); no neutralization
```

<a id="P28.5.7.2"></a>

Rev 9 removes the rev-6 branch on `Copyable`: a non-`move` binding never consumes its
scrutinee, whatever the payload type. A `move` binding (§5.3, §5.7 owned form) is the only
form that transfers ownership; it is gated by `--partial-moves` (§13.2). The owning form of a `string` is therefore never reached by an implicit
binding; the duplication of a `string` is the explicit `clone` (Phase 03 §5.10).
`Copy` in §5.2 and §5.6 is the *partial-move predicate*: a drop-free bitwise copy.
A type with drop glue is neither `Copy` nor `Copyable` (Phase 50 P50-07-R4: a type
that needs drop is not `Copyable`). `string` is **not** such a type (S17, Phase 03
rev 32): its buffer is allocator-owned, so the value is `Copyable` and `NeedsDrop` is
false, and a copy is a second handle. A type with a declared destructor (`core.ops.Drop`, Phase 50 §4.3) is
likewise neither `Copy` nor `Copyable`. A still-generic payload type (a bare type parameter with no
instantiation) is not evaluated for `Copyable` at the pattern and keeps the moving
form — a bounded-slice boundary alongside the nested/non-local **E2509** ones
(§13.6).

<a id="P28.5.8.1"></a>

### 5.8 CFG merge states
At joins, a sub-place is `Init` only if `Init` on all incoming paths; otherwise `MaybeInit`/`PartiallyMoved`. The lattice from Phase 9 is applied per move path, and the aggregate state is the join.

---

## 6. Invariants

<a id="P28.6.1"></a>

1. No use of a `Moved` sub-place.

<a id="P28.6.2"></a>

2. Exactly-once drop per initialized sub-place.
3. Re-initialization restores a valid aggregate state.
4. Consuming iteration leaves the collection in a defined state.
5. Partial moves preserve the invariants of Phase 9 at field granularity.

<a id="P28.6.6"></a>

6. No use of a partially moved aggregate as a whole.

---

## 7. Diagnostics

| Code | Meaning | Landed |
|---|---|---|
| E2501 | use of a partially moved aggregate | **renumbered to E2508** (rev 4; E2501 taken by Phase 24/27) |
| E2502 | use of a moved field | **renumbered to E2507** (rev 4; E2502 taken by Phase 24/27) |
| E2503 | reinitialization leaves aggregate invalid | open; boundary diagnostics use E2509 |
| E2504 | consuming iteration requires ownership of the collection | open (I6) |
| E2509 | partial-move form outside the bounded slice (nested, tuple, non-local, non-owned, runtime index, type with a destructor) | rev 4 |
| E2510 | consuming use of a borrowed binding (a non-`move` pattern binding, or a `read`/`write` parameter, moved by value) | rev 9; the suggestion (`clone`, or a `move` binding under `--partial-moves`) is not yet in the text |

These supersede the frontend's E0010–E0012 deferrals when the feature is
enabled. Rev 4 realizes E2507/E2508 and the bounded-slice boundary **E2509**
(`nested partial move`, `partial move requires an owned aggregate`, `partial
move requires a local struct aggregate`); rev 5 extends the same three codes to
the payload sub-place (`partial payload move requires a local aggregate`,
`partial move requires a local enum aggregate`). E2503/E2504 remain for I6.

---

## 8. Test plan

| Category | Cases |
|---|---|
| run-pass | `let move name = user.name; print(user.age);` (field move + use of another field) |
| run-pass | reinitialize the moved field and use the aggregate |
| run-pass | `if (let move x = maybe)` (feature enabled) |
| run-pass | `for move x of collection` consuming iteration |
| compile-fail | use of a moved field → E2502 |
| compile-fail | whole-aggregate use while partially moved → E2501 |
| mir-check | per-field drop flags; exactly-once drops |
| fuzz | random partial-move CFGs pass the verifier |

---

## 9. Acceptance (DoD)

1. All partial-move and consuming constructs work under the feature flag.
2. Verifier rejects invalid partial states.
3. Per-field drop flags correct; no double drops.

<a id="P28.9.4"></a>

4. The Phase 1 deferrals (E0010–E0012) are lifted when the feature is on.

<a id="P28.9.5"></a>

5. Full suite passes with the feature both on and off.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Large semantic surface | Feature-gate; land incrementally (fields, then patterns, then iteration). |
| Container state complexity | Explicit `ContainerState` model + exhaustive tests. |
| Drop-flag explosion | Elide flags when a field is never moved on any path. |

---

## 11. Frozen decisions

1. Move paths replace whole-local granularity when enabled.
2. Per-field drop flags guard conditional drops.
3. Consuming iteration mutates collection state.
4. Feature-gated until validated.
5. Phase 1 deferrals are lifted under the flag.

## 12. Open decisions

- Exact syntax/annotation to enable the feature (compiler flag vs edition).
  Partially resolved by §13.2: a driver CLI flag at the I2+I3 trigger; the
  exact spelling stays open.
- Container reinitialization ergonomics.
- Interaction with regions/GC for consuming containers.

---

## 13. Implementation disposition (G06, rev 3)

> _Estado de implementação: ver [status](../status/phase-28.md#7-movido-da-spec)._

### 13.1 Increment sequence (smallest first)

| # | Increment | Surface | Depends | Size | Acceptance evidence |
|---|---|---|---|---|---|
| I1 | Move-path model + per-sub-place ownership analysis (`MovePath`, `PartialState`) | none (analysis-internal; whole-local behavior preserved through empty projections) | — | bounded | existing `tests/move/*` unchanged; new `analyses` unit tests for path join/transfer |
| I2 | Partial field move from a local aggregate (`let move f = obj.f`; `obj.f` as a move) + CFG merge states + E2501/E2502 | parser (E0012 subset), HIR, MIR place | I1; gate (§13.2) | **large** | run-pass field-move + read of another field; compile-fail use of the moved field and use of the aggregate as a whole; C/LLVM differential |
| I3 | Per-field drop behavior: per-sub-place flags + selective aggregate drop glue + `verify_partial_drops` | drop elaboration, `codegen-c`, `codegen-llvm`, verifier | I2 | **large** (soundness gate) | mir-check exactly-once; drop differential; fuzzed CFG verifier |
| I4 | Reinitialization of a moved sub-place (`obj.f = …`) | ownership transfer | I3 | bounded | run-pass reinit then whole-aggregate use; compile-fail reinit-leaves-invalid |
| I5 | `if let move` (`ContainerState`) | parser (E0011), HIR, analysis | I4; Phase 46 pattern engine | **large** | run-pass `Optional`/`Result` payload move; else path unchanged; differential. **Landed (rev 5)** for an owned local scrutinee; non-local/nested → E2509 |
| I6 | `for move … of` + consuming iterators | parser (E0010), ty/HIR, analysis | I5; Phase 47 iterator protocol (G13) | **large** | run-pass consume/count; compile-fail consuming a borrowed collection; differential |
| I7 | Pattern partial ownership + pattern-level `move` | HIR, `analyses` (Phase 46 carrier) | I5; Phase 46 | **large** | `match`-arm move legality matrix; differential. **Landed (rev 5, bounded)** for a direct payload of an owned local enum/`Result`/`Optional` (also `match (move e)` whole-value pattern bindings) |

§5.8 CFG merge states is not a standalone shippable increment: it is
implemented inside I1 (the lattice becomes path-keyed: a sub-place is `Init`
only if `Init` on all incoming paths) and is exercised by I2. It has no
separate acceptance surface.

**Minimum coherent delivery = I1 + I2 + I3.** I2 without I3 is unsound: both
backends' drop glue (`codegen-c/src/body.rs` `emit_drop_value` and its
`codegen-llvm` counterpart) drops *every* owned field unconditionally, so a
field moved into a new owner would be dropped twice. I3 must ship with I2.

### 13.2 Feature-gate decision

Options considered:

- **(a)** Add a compiler feature gate (a driver flag threaded to
  parser/`ty`/`analyses`), mirroring the existing `--strict-memory`.
- **(b)** Stage increments while the existing frontend diagnostics (E0010
  `for move`, E0011 `if let move`, E0012 projected `move`) reject unimplemented
  forms.

**Chosen: (b) now, (a) at the I2+I3 trigger.** There is no feature-gate
mechanism in the repository: no `[features]` section in any crate
`Cargo.toml`, no `cfg(feature = …)`, and no compiler feature option; the only
switch surface is the driver's small CLI set. Adding a gate today would have no
consumer and would pre-empt §12's unresolved "compiler flag vs edition"
decision. Instead every §2 form stays *unconditionally rejected* by
E0010–E0012 until its increment lands, so the frontend diagnostics are the
gate. Because a landed increment would expose a partially-working feature,
**a compiler gate is a mandatory precondition of the first increment that
enables a §2 source form (I2+I3)**: at that point add a driver flag (e.g.
`--partial-moves`) threaded to the frontend and analyses, and amend §9 to
require the suite with the flag both on and off, per frozen decision 4. This
preserves decision 4's intent (no unvalidated partial feature is on by
default) without building an unused gate.

**Risk:** the gate spelling is deferred, so I2+I3 must not land without the
flag. The trigger and owner are recorded in §13.3; the staging keeps option (b)
conservative (reject, never silently compile an unsound form).

**Resolution (rev 14, S25).** The gate exists as `--partial-moves`, and it is now also
a **package declaration**: `package.tn.json`'s `"semantics": { "partial_moves": true }`
(Phase 44's metadata object) turns it on for that package's sources. The compiler
resolves the package graph before parsing anything, so the root and every discovered
module are parsed under the switch of the package that owns them; a compilation that
mixes a package with the form and a dependency without it is judged per package, and
the diagnostic lands in the file that disobeys its own package. `--partial-moves`
stays as a build-wide override (it can only turn the gate on), which is what keeps the
corpus's `TN_TEST_EXTRA_FLAGS=--partial-moves` sweep meaningful. §12 item 7 (flag vs
edition) is settled in favour of "declared by the code" for the switch's **home**; the
eventual default flip (decision 4) is still open and does not need this gate to change.

### 13.3 Remaining increments — owner, dependency, trigger

| Item | Owner (crate) | Dependency | Trigger |
|---|---|---|---|
| I1 `MovePath`/`PartialState` | `analyses` | — | G06 starts |
| I2 partial field move + CFG joins + E2501/E2502 | `parser`, `hir`, `mir`, `analyses` | I1; gate (§13.2) | I1 green |
| I3 per-field flags + selective drop glue | `analyses`, `mir`, `codegen-c`, `codegen-llvm` | I2 | I2 green |
| I4 reinitialization | `analyses` | I3 | I3 green |
| I5 `if let move` | `parser`, `hir`, `analyses` | I4; Phase 46 pattern engine | **landed (rev 5)**: conditional payload move over an owned local scrutinee (`Rvalue::MovePayload`); non-local/nested boundary → E2509 |
| I6 `for move` / consuming iterators | `parser`, `ty`, `hir`, `analyses` | I5; Phase 47 iterator protocol (G13) | Phase 47 stage gate + iterator surface |
| I7 pattern partial ownership / pattern `move` | `hir`, `analyses` (Phase 46 carrier) | I5; Phase 46 | **landed (rev 5, bounded)**: a direct payload of an owned local enum/`Result`/`Optional`; also whole-value pattern `move` bindings |
| Non-`Copy` aggregate field read as a move (`move(obj.f)` expression) | `mir` | I2 | **landed (rev 4)**: routed through `Rvalue::MoveField` and gated by `--partial-moves` (E0012 off). **Rev 11** extends the same path/gate to a non-`Copy` field consumed in value position (§5.2) |

**Diagnostics.** Accepted-but-unsupported source forms stay
**E0010/E0011/E0012** until their increment lands; the §7 codes are used only
after the corresponding increment. See §13.4(1): E2501/E2502 are renumbered at
I2.

### 13.4 Spec gaps and conflicts found (ENG-1.3)

1. **E2501/E2502 collide with landed interface diagnostics.** §7 assigns E2501
   "use of a partially moved aggregate" and E2502 "use of a moved field", but
   Phase 24/27 already emit **E2501** (required interface method not
   implemented, `ty/src/check.rs`) and **E2502** (receiver access incompatible
   / call-site receiver access, `ty/src/check.rs`); E2505/E2506 are also taken.
   Chosen resolution: **do not change the landed E2501/E2502**; renumber the
   Phase 28 codes when they land (candidate free range `E2507+`, or the E0903
   verifier family for internal cases) and record the renumbering here at I2.
   §7's meanings are retained; the numbering is explicitly not frozen.
   `SPEC-GAP: phase-28 §7 E2501/E2502 collide with phase-24/27; renumber at I2.`
   **Resolved at I2 (rev 4):** the landed codes are **E2507** (use of a moved
   field) and **E2508** (use of a partially moved aggregate), with **E2509**
   for the bounded slice's boundary forms; the landed E2501/E2502 are
   unchanged.
2. **`MovePath`/`PartialState`/`ContainerState`/`FieldDropFlag` do not
   exist.** Phase 9 §3 defines `MovePath` for Phase 28 but no such type is
   implemented anywhere in the tree. The existing machinery is whole-local:
   `analyses::mir_ownership`'s `OwnState{Init,Moved,MaybeMoved}` keyed by
   `LocalId`, and `analyses::mir_drops`'s one `DropIfFlag` per local. Chosen
   resolution: I1 introduces the path-keyed model and re-expresses the
   whole-local analysis as empty projections, keeping `OwnState` as the
   per-path state (Phase 9 §3 "OwnState reused, now per move path").
   `SPEC-GAP: phase-9 §3 MovePath not implemented; I1 realizes it.`
3. **Per-field drop flags vs the type-directed drop glue.** §5.6 requires a
   flag per sub-place, but both backends' drop glue is type-directed and
   unconditional over owned fields; aggregate values carry no per-field flag
   slot, and adding one is an ABI/layout change. Chosen resolution: realize
   per-field drop behavior at the **MIR level** (selective field-drop
   statements plus flag locals keyed by `MovePath`), not by embedding flags in
   the aggregate representation, keeping layout/ABI unchanged. Owner: I3.
   `SPEC-GAP: phase-28 §5.6 vs codegen-c/llvm type-directed drop glue.`
   **Resolved at I3 (rev 4), corrected at rev 10:** `Rvalue::MoveField`
   neutralizes (zeroes) the moved source sub-place at the move point, but the
   type-directed aggregate drop does *not* thereby free "only still-owned
   fields": for a field whose type declares a destructor the glue still *calls*
   it on the zeroed slot. Rev 10 therefore lands the MIR-level per-field flags
   this item chose — a flag local per moved sub-place, carried by
   `Stmt::DropIfFlag`, consulted by both backends' aggregate glue — keeping
   layout/ABI unchanged. Per-field flags are no longer merely an elision option:
   they are required for exactly-once drop.
   `SPEC-GAP: phase-28 §5.6 vs codegen-c/llvm type-directed drop glue.`
4. **Phase 46 whole-scrutinee `move` "never reverses".** Phase 46 §5.6 and
   frozen rule 6 require the whole-scrutinee `move` to transition the binding
   to `Moved` in *all* successors before selection. **Resolved at I7 (rev 5)
   for the pattern-level forms**: `Rvalue::MovePayload` keys the moved payload
   by a `Projection::Payload { variant, index }` sub-place, so the scrutinee is
   partially moved on the success path and unchanged on a rejection path
   (partial-move semantics, Phase 46 §2). The *RHS* `match (move e)` form was
   already lowered as a whole-local move before selection (`e` is `Moved` in
   all successors); its residue is a leaked compiler temp (recorded in the
   T-G07-PMOVE report, owner `mir`), which the no-op `tn_dealloc` hides.
   `SPEC-GAP: the RHS move-scrutinee temp is not yet a drop obligation.`
5. **`for move` also depends on the Phase 47 iterator protocol (G13).** §5.4's
   "consuming iterators expose a `next` that returns owned elements" needs the
   frozen Phase 47 iterator surface and its runtime stage gate, not only
   Phase 28. Owner: I6; trigger: Phase 47.
6. **Downstream consumers stay blocked.** Phase 16 §12 "partial-field drops
   (Phase 28)", Phase 41's "per-element move/drop glue → Phase 28" (README
   index), and `docs/design/README.md` A10 (struct spread until Phase 28) are
   blocked on I3/I7; their owners are unchanged.
7. **§12 "flag vs edition"** is partially resolved by §13.2 (driver CLI flag at
   the I2+I3 trigger); the exact spelling stays open.

### 13.5 Landed increments (revs 4–6)

<a id="P28.5.3.2"></a>

- **Gate.** `--partial-moves` → `parser::ParseFeatures { partial_moves }` →
  `driver::pipeline` root parse, `resolve::loader::discover_with`, and the
  `tn test` runner. Off keeps E0012 for `let move f = obj.f`, for a non-`Copy`
  field consumed in value position (rev 11, §5.2), and (rev 5) E0011
  for any consuming pattern (`move`) at the `match`-arm, `if (let …)`, and
  `while (let …)` positions.
- **I1** `MovePath`-keyed ownership (`analyses::mir_ownership`) with per-path
  join; whole-local behavior preserved (`tests/move/*` unchanged). Rev 5 adds a
  `Projection::Payload { variant, index }` path step alongside `Projection::Field`.
- **I2** `mir::Rvalue::MoveField { base, path, ty }` lowered from
  `let move f = obj.f` and `move(obj.f)` for a single non-`Copy` field of an
  owned local struct, and (rev 11) from a non-`Copy` field consumed in value
  position. E2507/E2508 diagnostics; E2509 for indexed/nested/
  tuple/non-local/non-owned/non-struct boundaries; `Copy` fields stay copies
  (§5.2). The
  projected expression form is gated with the same flag (E0012 when off);
  before this revision it was silently lowered as a copying no-op (a latent
  leak, now closed).
- **I3** exactly-once drop by sub-place neutralization in both backends
  (`--backend c` and `--backend llvm`), with the moved value a fresh
  obligation dropped by the existing flag machinery.
- **I4** `Stmt::StoreField` re-initializes the written sub-place.
- **I5 + I7 (rev 5)** `mir::Rvalue::MovePayload { base, variant, index, ty }`
  lowered from a `move` payload binding of an owned local enum/`Result`/
  `Optional` (`Expr::Payload` over an access-read base). The moved payload
  sub-place is `Projection::Payload { variant, index }` in the ownership
  lattice; the source payload field is zeroed in both backends (`payload_lvalue`
  / `zero_payload_slot`), so tag-directed aggregate drop is exactly-once and a
  sibling variant's payload is unaffected. A whole-value pattern `move x` over a
  user enum (no extraction target) resolves the access temp to its owned base
  and becomes an ordinary whole-local move. Nested/non-local payload bases and
  `Copy` payloads outside this shape report E2509, or stay copies (§5.2).
> _Estado de implementação: ver [status](../status/phase-28.md#7-movido-da-spec)._
- **Rev 6 — the implicit payload-binding boundary (§5.7).** An implicit pattern
  binding reads a language-`Copyable` payload (the source keeps its drop
  obligation) and takes ownership of a non-`Copyable` one exactly as a `move`
  binding does; the explicit-`move` helpers keep the narrower §5.2 `Copy`
  predicate, so a `string` remains a `move`-consumable field/payload for
  `let move f = obj.f` and `.Variant(move x)`. Three supporting pieces make the
  ownership sound: the extraction moves from the owned place its access-read temp
  views, so both backends' neutralization (`zero_payload_slot` / `payload_lvalue`)
  targets the aggregate's own slot rather than the temp's; the aggregate's drop
  flag is cleared on the path that took the payload (§5.6 — zeroing a slot does
  not stop a declared destructor from running on the moved-from value); and drop
  registration for `MoveField`/`MovePayload` follows the *place* the move
  consumes, so a `read` alias (`let read v = a`) is not an obligation of its own.
> _Estado de implementação: ver [status](../status/phase-28.md#7-movido-da-spec)._

### 13.6 Not implemented (explicit) — I6 and excluded payload boundaries

<a id="P28.5.2.3"></a>

`for move`/consuming iterators (**E0010**, I6, ← Phase 47) remain
unimplemented. The landed payload slice excludes nested payload moves
(`.Wrap(.Inner(move x))`), or-pattern payload moves, tuple/struct patterns, and
non-local/compiler-materialized scrutinees (`match (make())`, `match (s.o)`) —
all report **E2509**, as does moving a field out of a type that declares a
destructor (`core.ops.Drop`, §13.6 rev 10) — such a destructor assumes its
fields are intact, so a partially-moved value would run it over a hole. Moving a
payload out of a loop-carried local is rejected
by the existing whole-move/maybe-moved diagnostics (the scrutinee is re-read
each iteration). Whole-enum reinit has no source form. The three
partial-field deferral fixtures
(`tests/lexer/deferred_partial_move.tn` → E0012,
`deferred_if_let_move.tn` → E0011, `deferred_for_move.tn` → E0010) remain the
gate when the feature is off, and §9's DoD remains open for I6.
