# Phase 17 — Closures

> **Revision:** 5 · **Spec:** frozen
> **Implementation status:** Partial — detalhes e histórico: [`docs/status/phase-17.md`](../status/phase-17.md)

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 5 (frozen) — rev 5 (A17-04, A17-05): **E1702** has no emitter: two captures of one source in a closure are resolved by the access rules (E1001/E1101), so the code is reserved. The use of a candidate closure through `await` is scanned (`escape.rs`, CR-hir-04); A17-04 was stale. No behaviour change.
>
> **Revision:** 3 (frozen) — rev 3 adds the transitive closure-call escape rule
> (§5.2): a closure called from an escaping closure is escaping for
> capture-kind purposes, closing silent dangling frame-pointer captures
> laundered through directly-called intermediaries. E1701 is reserved as an
> internal invariant (unreachable by construction; enforced by assertion +
> tests, not emitted — see CHANGELOG 2026-09-23). Rev 2 implements
> non-escaping by-reference `read`/`write` capture: an HIR-level escape scan
> classifies a closure literal as non-escaping when its only uses are direct
> calls, and such a closure captures mutated or non-`Copy` free variables
> **by reference** (the env field holds the raw address of the enclosing frame
> local; both backends deref on read/write). Escaping closures continue to
> capture by value/move. Also fixes the LLVM backend silently dropping
> unit-returning closure calls.
>
> Rev 4 (A47-07) widens "mutated" for the by-reference decision: a non-escaping
> closure captures a non-`Copy` free variable by reference, and also a `Copy` one
> that is assigned (or passed by `write`) anywhere in the enclosing function, before
> or after the closure literal (§5.2, P17.5.2g). Before rev 4 only assignments
> inside the closure body counted, so a read-only closure saw a stale copy of a
> variable the enclosing body later wrote.

</details>
> **Dependencies:** Phase 16
> **Inputs:** MIR bodies with closure items and capture records
> **Outputs:** closure representation, capture kinds, environment layout, thunks, escaping-capture validation
> **Estimate:** 3 weeks

---

## 1. Objective

Implement closures and their captures. Closures are the primary integrated stress test of access + ownership + escape + storage (design §37). A closure that escapes its frame must own or manage its captured state; a non-escaping closure may hold `read`/`write` accesses into the frame.

---

## 2. Scope

**In scope**
- Capture analysis (free variables and capture kinds).
- Environment (env) type construction.
- Closure value representation and calling convention.
- Escaping-capture validation.
- `makeCounter` end-to-end.

**Out of scope**
- Dynamic dispatch / interfaces (Phases 24, 26–27).
- Partial captures of fields (Phase 28); whole-local captures only.
- Moving GC interaction beyond Phase 18.

---

## 3. Data model

<a id="P17.3.u1"></a>
<a id="P17.3.u2"></a>
<a id="P17.3.u3"></a>

```text
CaptureKind = ByCopy | ByMove | ByRead | ByWrite

Capture = { kind: CaptureKind, source: LocalId, ty: TyId }

ClosureValue = {
  fn: function pointer,        // unsafe extern "C" fn(env_ptr, args...) -> ret
  env: pointer to EnvType
}

EnvType = Struct {
  fields: List<{ name: Symbol, ty: TyId }>    // one per capture
}
```

A closure expression lowers to `ClosureValue{ thunk, env_ptr }`. The thunk is a generated function taking the env pointer as its first argument.

---

## 4. Interfaces

<a id="P17.4.u1"></a>

```text
lower_closures(body) -> body'
capture_kinds(closure_def, context) -> List<Capture>
build_env_type(captures) -> TyId
verify_escapes(body) -> List<Diagnostic>
```

**Postconditions**
- Every capture has a final kind.
- The env type contains exactly the captured locals.
- An escaping closure captures no live frame-only (`ByRead`/`ByWrite`) access.
- Calling a closure passes the env pointer plus the closure's declared parameters.

---

## 5. Algorithm

<a id="P17.5.1"></a>

### 5.1 Capture analysis
For each closure body, collect free variables (locals referenced but declared outside):
```text
free(closure) = used(closure) \ declared(closure) \ params(closure)
```

<a id="P17.5.2a"></a>
<a id="P17.5.2b"></a>
<a id="P17.5.2c"></a>
<a id="P17.5.2d"></a>
<a id="P17.5.2e"></a>

### 5.2 Capture kind assignment
```text
if capture is used only for reading and is never assigned in the enclosing function (P17.5.2g):
    if type is Copy:            ByCopy
    elif closure does NOT escape: ByRead
    else:                        ByMove
if capture is mutated (in the closure, or anywhere in the enclosing function; P17.5.2g):
    if closure does NOT escape: ByWrite
    else:                        ByMove
if capture is moved/consumed in the body:
    ByMove
```

<a id="P17.5.2f"></a>

**Escaping** is determined by Phase 14's classification of the closure value,
refined by the transitive closure-call rule (rev 3): a closure called from an
escaping closure is itself escaping, transitively (fixpoint over the
intra-body closure call graph). A directly-called closure therefore keeps
by-reference captures only when every transitive caller is frame-confined;
otherwise its captures go by value/move. By construction, an escaping closure
never carries a `ByRead`/`ByWrite` capture — this is the E1701 invariant
(§5.5, §7).

<a id="P17.5.2g"></a>

**Assigned variables (rev 4).** "Mutated" in the capture kind assignment above means
*assigned anywhere in the enclosing function body*, not only inside the closure:
a free variable is **mutated** when the function contains an assignment to it (`=`,
compound assignment, a field or index store, rooted at it), or passes it, or a
projection of it, to a `write` parameter or as the receiver of a `write self`
method, and this holds whether the assignment comes before or after the closure
literal, sits inside the closure, or sits inside a nested closure. For a
non-escaping closure a mutated free variable is captured `ByWrite`, and so is a
non-`Copy` one. A `Copy` variable that the function never assigns after its
initialization keeps `ByCopy` (the read-only branch), which is unobservable.
Escaping closures are unchanged and always capture by value or move. A nested
closure cannot borrow a variable that its enclosing closure holds by value, so
that capture stays by value. A `write` parameter captured by reference is already
an address in the callee; the environment holds that address, so the closure sees
later writes through the parameter and the caller's variable.

<a id="P17.5.3"></a>

### 5.3 Environment construction
At the closure creation site:
```text
env = allocate EnvType             // storage per Phase 15 decision
for each ByCopy capture: env.field = *source
for each ByMove capture: env.field = move(source); clear source obligation
for each ByRead/ByWrite capture: env.field = ref(source)      // frame pointer; only if non-escaping
closure_value = { thunk, &env }
```

<a id="P17.5.4"></a>

### 5.4 Thunk
Generate:
```text
thunk(env_ptr, declared_params...) -> ret {
    bind captured names to env_ptr->field (deref for ByRead/ByWrite, direct for others)
    <closure body>
}
```
Calling convention is the runtime/shared ABI: env pointer first, then parameters; matches the function-pointer type used by `Func`.

<a id="P17.5.5"></a>

### 5.5 Escaping validation
```text
if closure escapes and any capture is ByRead/ByWrite:
    error E1701 "escaping closure captures frame storage"
```
E1701 is **reserved, not emitted** (rev 3): the transitive rule in §5.2 makes
the triggering combination unreachable by construction, and lowering asserts
it. The remediation (per design), if the combination ever arises, remains:
capture by move/owned, or ensure the closure does not escape, or move the
state to managed storage.

<a id="P17.5.6"></a>

### 5.6 `makeCounter`
```text
function makeCounter() {
    let count = 0;                  // write-captured, closure returned
    return () => { count += 1; return count; };
}
```
- `count` is mutated and captured by a closure that escapes.
- Capture kind = `ByMove` (the closure owns `count`).
- Storage: `count` escapes → Phase 15 classifies it `Heap + Owned` (or region/traced per analysis).
- Result: each call to the returned closure mutates the same env-owned `count`.

---

## 6. Invariants

<a id="P17.6.1"></a>

1. Every capture has exactly one kind.

<a id="P17.6.2"></a>

2. An escaping closure has no `ByRead`/`ByWrite` captures.

<a id="P17.6.3"></a>

3. The env contains exactly the free variables.

<a id="P17.6.4"></a>

4. A `ByMove` capture transfers ownership (clear the source flag).
5. Calling a closure passes the correct env pointer.

<a id="P17.6.6"></a>

6. Env storage is deterministic (owned) unless traced by Phase 19.

---

## 7. Diagnostics

<a id="P17.7.E1702"></a>

| Code | Meaning |
|---|---|
| E1701 | *reserved*: escaping closure captures frame storage (`read`/`write`) — unreachable by construction, never emitted |
| E1702 | reserved (rev 5): conflicting captures (e.g., read and write of the same source in one closure); no emitter |

E1701 is documented here as the designated code for the combination; it is
enforced as an internal invariant (assertion + regression tests), not reported.

<a id="P17.7.n1"></a>

E1701 includes a NOTE naming the capture and suggesting `move` or managed storage.

---

## 8. Test plan

<a id="P17.8.u1"></a>
<a id="P17.8.u2"></a>
<a id="P17.8.u3"></a>
<a id="P17.8.u4"></a>
<a id="P17.8.u5"></a>
<a id="P17.8.u6"></a>

| Category | Cases |
|---|---|
| run-pass | `makeCounter` returns a closure whose state persists across calls |
| run-pass | nested closures; closure capturing a `Copy` value |
| run-pass | non-escaping closure with `read` capture |
| run-pass | capture through an escaping intermediary closure (transitive escape rule) |
| invariant | escaping closures carry no frame-address captures (asserted in lowering) |
| invariant | `ByMove` captures clear source obligations |
| differential | closure behavior identical across C and LLVM backends |

---

## 9. Acceptance (DoD)

1. `makeCounter` runs and increments persistently.
2. Capture kinds are correct for the corpus.
3. No escaping closure carries a frame-address capture (by construction; asserted and tested).
4. C and LLVM backends agree on all closure tests.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Mutable capture aliasing | Capture kinds + Phase 12 exclusivity. |
| Env layout mismatch | Single env-type construction shared with layout. |
| Escaping detection incomplete | Conservative Phase 14 baseline; E1701 is the safety net. |

---

## 11. Frozen decisions

1. Closure = `{ fn_ptr, env_ptr }`; env is an anonymous struct.
2. Capture kinds as defined; escaping closures may not hold frame accesses.
3. Calling convention: env pointer first, then parameters.

<a id="P17.11.4"></a>

4. Whole-local captures only (MVP).
5. `makeCounter`-style state is owned/managed, not frame.

## 12. Open decisions

- Interface-based callable objects (Phase 24).
- Capture-by-field (Phase 28).
- Env optimization / inline small envs (Phase 29).
