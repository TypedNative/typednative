# Phase 6 — MIR (Mid-level IR)

> **Revision:** 8 · **Spec:** frozen
> **Revision 8 (frozen):** `Stmt::Loc` carries the lexical scope chain open at the statement (`Loc(Span, Vec<u32>)`); no code is emitted for it.
> **Implementation status:** Done — detalhes e histórico: [`docs/status/phase-06.md`](../status/phase-06.md)

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 7 (frozen) — rev 7 (source-level debugging): section 3 adds `Stmt::Loc(Span)`, a statement that emits no code and records the source span of the statements that follow it until the next marker. Lowering inserts one before each HIR statement that has a span. Being a real statement it survives the passes that insert or remove statements, unlike the per-index `read_spans`. The printer does not show it. No language behavior changed.
>
> **Revision:** 6 (frozen) — rev 6 (CR-mir-09): §3's statement list is annotated with what the pipeline produces. `StorageLive`, `StorageDead`, `ReadAccess`, `WriteAccess`, `EndAccess` and `Nop` have no producer; the verifier, the dump and the analyses accept them. `Alloc` and `ResolveStorage` are added by `analyses::mir_storage::apply`, not by lowering. `SetDiscriminant` does not exist: an enum write is `Rvalue::EnumCtor` and a tag test is `Rvalue::HasVariant`. The unused `walk::operands` alias is removed. No behaviour change.
>
> **Revision:** 5 (frozen) — rev 5 aligns the text with the implementation; (A06-02, A06-03, A06-04) The rev 2 claim of a dedicated `SwitchInt` lowering for `match` is withdrawn: `match` reduces to a chain of `Branch` terminators. The delivered verifier is `mir::verify` (structure, successors, locals, access ids as **E0602**) plus `verify_with_context` (no `Infer` in MIR, projection consistency **E0601**, aggregate arity **E0603**, invalid IR **E9001**); it does not check storage-marker order or that `Move` is applied only to non-`copy` types. `StorageLive`, `StorageDead`, `ReadAccess`, `WriteAccess` and `EndAccess` exist in the data model but the lowering never emits them, so §4.3, §5.5 and §5.6 describe nodes that do not occur in delivered MIR. CHANGELOG 2026-11-06.
>

</details>
> **Dependencies:** Phase 5
> **Inputs:** HIR bodies + CFG
> **Outputs:** MIR bodies, MIR printer, verifier skeleton, `--emit-mir`
> **Estimate:** 4–5 weeks

> **Revision:** 4 (frozen — rev 4 corrects invariant 3 and frozen decision 2
> (CR-mir-10): `Move` names a *consumed place*, not a copyability decision.
> Lowering emits `Move` for every consumed local, including a `Copy` one, and the
> ownership analysis owns the classification, treating a `Move` of a `Copy` local
> as a copy. No language, analysis or backend behavior changed; the old text
> described a rule the IR never enforced and could not observe.)

---

## 1. Objective

MIR is the **primary analysis IR**. It makes every operation on memory explicit: locals, places, rvalues, storage markers, access markers, drops, and allocation. Ownership, liveness, access, escape, alias, and storage analyses all operate on MIR. Two backends (C, LLVM) consume the same MIR.

---

## 2. Scope

**In scope**
- Locals/arguments and temporaries.
- Places and projections.
- Rvalues and operands (copy/move/const).
- Statements: assignment, discriminant, storage markers, access markers, drops, allocation, storage resolution.
<a id="P06.3.6"></a>

- Terminators: goto, switch, call, return, unreachable.
- MIR builder from HIR, printer, verifier skeleton.

**Out of scope**
- Analysis results (Phases 9+).
- Actual allocation/drop semantics (Phases 16+).
- Optimization (Phase 29).

---

## 3. Data model

```text
LocalId = opaque integer
AccessId = opaque integer
BlockId = opaque integer

LocalDecl = { id: LocalId, ty: TyId, name: Option<Symbol>,
              user: bool, copy: bool, mutable: bool,
              access: Access, storage: Option<StorageIntent> }

<a id="P06.3.1"></a>

Place = { local: LocalId, proj: List<Projection> }
Projection =
  | Field(DefId)
  | Index(LocalId)              // dynamic index
  | ConstIndex(Const)
  | Deref                       // through an access handle
  | Downcast(VariantIndex)

<a id="P06.3.2"></a>

Operand =
  | Copy(Place)
  | Move(Place)
  | Const(Constant)

<a id="P06.3.3"></a>

Constant =
  | Int(TyId, big integer)
  | UInt(TyId, big integer)
  | Float(TyId, value)
  | Bool(bool)
  | Char(code point)
  | Unit
  | Str(bytes)

<a id="P06.3.4"></a>

Rvalue =
  | Use(Operand)
  | Binary(BinOp, Operand, Operand)
  | Unary(UnOp, Operand)
  | Ref(Place, kind: Shared | Mutable)          // access handle creation
  | Aggregate(AggregateKind, List<Operand>)
  | Discriminant(Place)                          // reads tag
  | Payload(Place)                               // reads active variant payload
  | Cast(Operand, TyId)
  | Len(Place)                                   // collection length
  | ReadElement(Place, Operand)                  // element access

AggregateKind = Tuple | Array | Struct(DefId) | EnumVariant(DefId, VariantIndex)

AccessDecl = { id: AccessId, kind: Access, place: Place }

StorageCandidate = Unresolved | Fixed(StorageKind)
StorageKind = StackLocal | HeapOwned | HeapRegion(RegionId) | HeapTraced | Static

<a id="P06.3.5"></a>

Stmt =
  | Assign(Place, Rvalue)
  | SetDiscriminant(Place, VariantIndex)   // not implemented (rev 6): see EnumCtor / HasVariant
  | StorageLive(LocalId)
  | StorageDead(LocalId)
  | ReadAccess(Place, AccessId)
  | WriteAccess(Place, AccessId)
  | EndAccess(AccessId)
  | Drop(Place)
  | Alloc { place: Place, storage: StorageCandidate }
  | ResolveStorage(Place, StorageKind)
  | Loc(Span, Vec<u32>) -- a source position and its scope chain for the statements that follow; no code (rev 7)
  | Nop

<a id="P06.3.7"></a>

MirBody = {
  owner: DefId,
  arg_count: integer,
  locals: List<LocalDecl>,
  blocks: List<BasicBlock>,          // shared structure with CFG
  access: Map<AccessId, AccessDecl>,
  var_debug: List<{ local: LocalId, name: Symbol, span: Span }>
}
```

### 3.1 `copy` flag
<a id="P06.3.8"></a>

`copy(local) == true` iff the type is a primitive (`bool`, integers, floats, `char`, `Unit`) or an aggregate all of whose components are `copy` and which is not `string`. `string` and future owned/managed types are **not** `copy`.

### 3.2 Ties to other IRs
- Basic blocks/terminators are the same as Phase 5.
- Access markers carry an `AccessId` whose lifetime is resolved in Phase 11.
- `Alloc` starts `Unresolved`; Phase 15 resolves it.

---

## 4. Interfaces

<a id="P06.4.1"></a>

```text
build_mir(hir, cfg) -> { bodies: Map<DefId, MirBody>, errors }
mir.print(body) -> string
mir.verify(body) -> List<Diagnostic>          // skeleton; checks grow in later phases
```

**Postconditions**
<a id="P06.4.2"></a>

- Every `Place` has a type derivable from its base local and projections.
<a id="P06.4.3"></a>

- Every read of a local occurs between its `StorageLive` and `StorageDead`.
<a id="P06.4.4"></a>

- Every `AccessId` has at most one `EndAccess` in this phase (may be zero until Phase 11 places it); the verifier flags duplicates.

---

## 5. Algorithm

### 5.1 Local allocation
<a id="P06.5.1"></a>

- One local per parameter, one per HIR `let`, one per `read`/`write`/`move` binding handle, and temporaries as needed.
- Locals are immutable declarations; assignment mutates storage.

### 5.2 Place computation
<a id="P06.5.2"></a>

```text
place_of(expr):
    Local(l)                  -> { local: l, proj: [] }
    Field(base, f)            -> extend place_of(base) with Field(f)
    Index(base, i)            -> lower i to a temp; extend with Index(temp)
    Access(kind, place)       -> handle: a fresh local whose Rvalue is Ref(place, kind)
                                 (Deref projection used when accessing through it)
```

### 5.3 Expression lowering
<a id="P06.5.3"></a>

```text
lower_expr(e) -> Operand:
    Literal(c)                -> Const(c)
    Local(l)                  -> if copy(l): Copy(place_of(e)) else Copy(place_of(e)) for reads;
                                 Move is emitted only for explicit move contexts (Phase 9)
    Binary(op,a,b)            -> t = fresh; Assign(t, Binary(op, lower(a), lower(b))); Use(t)
    Call(f,args)              -> t = fresh; Call{ callee=f, args, dest=t, target=next };
                                 Use(t)
    Struct/EnumCtor/Tuple/Array -> t = fresh; Assign(t, Aggregate(...)); Use(t)
    Field/Index               -> place_of(e) as Place (rvalue read when used)
    If/Block                  -> lower into blocks; result temp assigned in each branch
    Is                        -> t = fresh; Assign(t, Discriminant(place)); Use(t)
    Template                  -> already desugared in HIR
    ResultCtor                -> Aggregate(EnumVariant(Result, ok?0:1), [value])
    Range                     -> Aggregate(Struct(Range), [start,end])
```

### 5.4 Field assignment
<a id="P06.5.4"></a>
<a id="P06.5.5"></a>

`user.name = "Daniel"` (where `user` is a plain owner local):
```text
lower_rhs -> Operand v
Assign(Place{user, [Field(name)]}, Use(v))
```

### 5.5 `read`/`write` handles
```text
%view   = Ref(place, Shared)      ; Recorded as Rvalue::Ref, wrapped by ReadAccess marker
%editor = Ref(place, Mutable)     ; wrapped by WriteAccess marker
```
<a id="P06.5.6"></a>

- `ReadAccess(place, id)` / `WriteAccess(place, id)` are inserted where the handle is created.
- Accessing through the handle uses `Deref` projection.
<a id="P06.5.7"></a>

- `EndAccess(id)` inserted by Phase 11 at the handle's last use.

### 5.6 Storage markers (initial placement)
<a id="P06.5.8"></a>

- In this phase, `StorageLive(l)` is placed in the entry block for all user locals and `StorageDead(l)` at the function exit. Phase 10 recomputes both to precise live ranges. This is intentionally conservative.

### 5.7 Loop lowering at MIR
Per design §45/§46, the CFG already contains the loop shape. MIR adds:
<a id="P06.5.9"></a>

- `Len` for `for...of` length computation.
- `ReadElement` for element access.
<a id="P06.5.10"></a>

- `IndexSet` for `for write ... of` element store-back (rev 3, G22): the write
  counterpart of `ReadElement`, bounds-checked into the same `{ptr, len}`
  sequence (reusing the Phase 41 `col.set` store).
<a id="P06.5.11"></a>

- `Discriminant`/`Payload` for `if let`/`while let`.

### 5.8 MIR printer
<a id="P06.5.13"></a>

Canonical textual form:
```text
fn <name>(<args>):
  bb0:
      StorageLive %x
      %x = <rvalue>
      %view = ReadAccess %x
      Call print(%view)
      EndAccess %view
      ...
      Return
```
Stable ordering and spacing for snapshot tests.

---

## 6. Invariants

<a id="P06.6.1"></a>

1. Every local is declared exactly once and has a `StorageLive` before any use (conservatively true in this phase).
<a id="P06.6.2"></a>

2. Projections are type-consistent.
<a id="P06.6.3"></a>

3. `Move` names a **consumed place**, not a copyability decision. Lowering emits
   `Move` for every consumed local (and for the partial-move forms), including
   one whose type is `Copy`; the authoritative `Copy`/move classification is the
   ownership analysis' (`ty::type_copyable_of`), which treats a `Move` of a
   `Copy` local as a copy (A10-05, CR-mir-10). A backend emits the same code for
   `Copy` and `Move`, so the IR never carries a wrong answer, only a coarser one
   than this invariant used to claim.
<a id="P06.6.4"></a>

4. Every `AccessId` referenced has exactly one `AccessDecl`; duplicates are verifier errors.
<a id="P06.6.5"></a>

5. `Alloc` places are locals (not projections) in this phase.
<a id="P06.6.6"></a>

6. `Switch` cases are unique.
<a id="P06.6.7"></a>

7. No `Infer` type appears in MIR.

---

## 7. Diagnostics

| Code | Meaning |
|---|---|
| E0601 | projection type mismatch (internal) |
| E0602 | duplicate access id |
| E0603 | malformed aggregate/arity |
| E9001 | invalid MIR (ICE) |

User-facing errors should already have been emitted; MIR diagnostics are dominated by `E9xxx` internal errors and by verifier checks that Phases 9+ expand.

---

## 8. Test plan

<a id="P06.8.*"></a>

| Category | Cases |
|---|---|
| snapshot | `--emit-mir` for: assignment, field assignment, call, if/else, return |
| snapshot | `for...of` (§45) and `while let` (§46) shapes |
| snapshot | `read`/`write` handle creation |
| unit | place computation with nested fields and index |
| mir-check | structural verifier: storage/access/arity |
| property | printer → parser (if implemented) round-trip; otherwise re-print stability |

---

## 9. Acceptance (DoD)

<a id="P06.9.1"></a>

1. MIR is produced for every HIR body.
2. MIR printer output is stable and matches the design's conceptual format.
<a id="P06.9.3"></a>

3. Structural verifier passes on the test corpus.
4. All locals have consistent types; no `Infer` remains.
<a id="P06.9.5"></a>

5. `--emit-mir` is deterministic.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Place/type inconsistencies | Central `place_of` with assertions; verifier check. |
| Temporary lifetime mistakes | Naive storage markers in this phase; Phase 10 refines under verification. |
| Access marker placement ambiguity | Explicit `AccessDecl` identity; lifecycle fixed in Phase 11. |
| Printer instability | Canonical formatting rules + snapshot tests. |

---

## 11. Frozen decisions

1. MIR reuses CFG block/terminator structures.
2. `Move` names a consumed place for every consumed local, `Copy` or not (invariant 3); the ownership analysis owns the `Copy` classification and treats a `Move` of a `Copy` local as a copy.
3. Access handles represented as `Ref` + access markers; pointer ABI deferred.
4. `Alloc` starts with `storage = Unresolved`.
5. Storage markers initially conservative; refined in Phase 10.
6. MIR is the single source for both backends.

## 12. Open decisions

- Exact `Range` aggregate layout (Phase 7/22).
- Whether `Payload` is a distinct rvalue or a projection (currently a distinct rvalue).
- Index/const-index projection split (implementations may unify).
