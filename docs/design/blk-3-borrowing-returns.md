# BLK-3 — Borrowing returns and the mutable element protocol (future proposal)

> **Status:** **slice 1 implemented** (2026-11-18): a plain `-> write T` return is a place
> (Phase 41 rev 13 / Phase 11 rev 6, P41.3.8 and P11.5.7a), plan and as-built in §9.
> **Slice 2 specified** (2026-11-19, §10; Phase 24 rev 27, Phase 13 rev 9, Phase 50 rev 104;
> implementation pending): the mutable iteration protocol.
> **Slice 3 designed** (2026-11-19, §11, not specified yet): the query item, as a library item plus
> declared loan paths (a place pack is the alternative, recommended only if the generic `Query`
> spelling is required). The label
> **BLK-3** is the self-hosting blocker that also covers Phase 24 §5.6.3 (mutable element
> protocol), Phase 41's `get_mut`, and `for write` over custom iterators. The ECS query is a
> consumer that validates ergonomics, not the owner of this work.
>
> **Decision:** Phase 39 keeps `PackElement<T, read|write>` as a **value**,
> ABI-equal to `T`; a qualified tuple element built from a place stays **E0301**
> (A39-08, closed by decision 2026-10-29). This proposal does not reinterpret
> `PackElement` and does not introduce a `View<T>` wrapper into the frozen tuple
> surface.

## 1. Why this exists

Today the language has the **intent** of a borrowing return but not the
mechanism:

- Phase 41 rev 8 landed `: read T` / `: write T` return access. The call yields
  a copy, so a store through a `-> write T` result is refused with **E4110**
  (Phase 41 rev 9, provisional). `RawColumn::get_mut` remains deferred.
  Phase 41 rev 12 (A41-08) closed the ownership half of that copy: the result is
  a **view** that owns nothing, so copying it into an owning destination (a
  place, an owned `return`, a `move` parameter) is **E2510**.
  Phase 41 rev 13 (**slice 1**, §9 below) makes a plain `-> write T` return a
  **place**: the store reaches the owner, `place(p)` is the only way to produce
  the result, and E4110 is narrowed to "not bound by `let write`". A `read`
  return keeps the copy (sound since rev 12).
- Phase 24 rev 16 records that the mutable element protocol is absent: the only
  `IterProtocol` is `next -> Optional<E>` **by value**, so a `for write` over a
  custom iterator is **E2402** and the mutation cannot be written back.
- Phase 13's `for write` over `Slice` uses a temporary + store-back. The
  `break`/`continue` loss this bullet used to list was closed by A13-02 (Phase 13 rev 4: the
  store-back runs on every exit of the body) and a `Range` is E1301 (A13-01); what remains is
  that the builtin path copies in and out instead of writing the element in place.
- The ECS design uses `for (position, velocity) of query` with
  `velocity.value += ...`, i.e. a write-through view of storage. With values,
  that is a copy and the write is lost.

BLK-3 is the general mechanism that makes a return/iterator yield a **place**
(borrow) instead of a value. The ECS then builds on it; the compiler does not
own an ECS concept.

## 2. Non-goals

- Do not reinterpret `PackElement`; do not make a tuple element value-or-place
  depending on its origin (A39-08).
- Do not introduce a `View<T, access>` wrapper into the query item's surface
  just to avoid the type question.
- Do not generalise `Optional<write E>` / qualified generic arguments in v1
  without a separate decision; see §4.
- No polymorphic lifetimes. The v1 region is the lexical/point-lifetime region
  already modelled by Phase 11/12/13 (A11-04, A12-08).
- No `for move`: `move` remains ownership transfer, not a view.
- No compiler-owned ECS, no `trusted` in ordinary system code. The library's
  internal storage access may be `trusted`; the user-facing query is safe.

## 3. Starting surface

Reuse the return-access vocabulary; do not invent `&p`/`view(p)` first.

```tn
// Phase 41: the accessor that is currently deferred.
RawColumn<T>::get_mut(write self, i: usize) -> write T

let write v = col.get_mut(i);
v.field = 1;                 // writes the storage, not a copy
```

A call whose callee declares `-> write T` must borrow from its receiver/argument
(the region comes from that argument). The E4110 provisional check and the
`write_return_locals` bookkeeping are then removed. A `-> read T` read works
already and keeps working.

For iteration, the starting point is a mutable element protocol. The design must
compare (at least):

1. `next(write self) -> write E` + `done(read self) -> bool` (no optional type;
   smallest surface).
2. A compiler-known `Step<E, access>`/`Place<E, access>` used only by the
   protocol (`More(place)`/`Done`); keeps the shape of `next -> Optional<E>`
   without generalising `Optional`.
3. `Optional<write E>` (qualified generic argument) as a general feature; the
   broad option, not v1 by default.

The yielded place is live for the loop body; the next `next`/advance invalidates
it. `for write` over the protocol must write directly (no store-back), which
also fixes the Phase 13 `break`/`continue` bug.

## 4. The query item

`(read Position, write Velocity)` in the ECS design is the **component list**.
The item type must not silently be the value tuple of `PackElement` values. The
design must choose:

- a **PlacePack/PlaceTuple** type, distinct from `PackElement`, whose elements
  are places, with the same written qualifiers in a query context; or
- a **library item** whose fields/accessors are `-> read Position` /
  `-> write Velocity`, with `(read Position, write Velocity)` remaining the
  query's component list and `for (p, v) of query` binding the accessors.

Either keeps `PackElement` value semantics. The wrapper `(View<...>, View<...>)`
is not the frozen surface.

## 5. What the compiler must still guarantee

Even where the library owns cross-column disjointness, the compiler contract
must be explicit:

- a yielded place cannot escape the iteration/loop body: no return, no storing
  in an escaping aggregate/global/closure, no `parallel` crossing;
- the place is invalidated by the next `next`/iterator advance; using it after
  is an error;
- the iterator cannot be advanced while a place it yielded is live;
- `read`/`write` same-call exclusivity (A12-08) and point-lifetime/loop-carried
  regions (A11-04) apply;
- two `write` accesses to the same component in one query, or `read`+`write` of
  the same component, are an error at the query type (an E11xx-class diagnostic
  chosen by the design), independent of storage layout.

The library guarantees: distinct components/columns/archetypes are disjoint,
the storage is not reallocated or moved during iteration, and its internal
`trusted` access is encapsulated. Without this split, the promise becomes an
"ECS borrow checker" that the compiler does not implement.

## 6. Prototype plan (when the trigger fires)

1. `get_mut` over a fixed storage: the store reaches the storage; E4110 is gone.
2. `for write` over a custom iterator of an owned array, including
   `break`/`continue` (mutation must survive).
3. A query prototype as a **library** over the storage: `read`/`write` views,
   non-escape, duplicate-component diagnostics; no `trusted` in user code.
4. Only then decide whether a phase/spec is warranted.

## 7. Trigger

Do this proposal only when a concrete consumer needs it: an ECS/query prototype
with multi-component write-through, `get_mut`/custom mutable iterators, or the
Phase 13 `for write` store-back removal. Until then, use the existing
`write Slice<T>`/`RawColumn`/explicit index APIs and fix the independent Phase 13
bugs; do not open a language feature for the tuple/ECS surface alone.

## 8. Anchors

- Phase 24 §5.6.3 (mutable element protocol absent; `E2402`).
- Phase 41 rev 9 (E4110 provisional) and rev 8 (return-access intent).
- Phase 13 §5.2/§5.4/§5.7 (`for write`, store-back, access rules).
- A11-04 (point lifetimes/loop-carried), A12-08 (same-call argument access).
- Phase 39 P39.3.1 and A39-08 (qualified tuples are values).

## 9. Implementation plan — slice 1 (a `-> write T` return is a place)

Spec: Phase 41 rev 13 (P41.3.8, E4110 re-worded) and Phase 11 rev 6 (P11.5.7a). Every step is
**red first**: the fixture is written and run before the code, and a step is done only when its
fixture flips and the corpus stays green.

1. **Premise (measured, keep as fixtures).** With the closest existing analogue - a `let write v`
   alias of a payload with a destructor - `let v2 = v`, `return v` and `b.h = v` are already
   **E2510**; a `Copy` payload is copied. Fixtures `place_move_out_e2510.tn`,
   `place_return_e2510.tn`, `place_stored_e2510.tn` are written against this rule **before** the
   place exists in the compiler (initially as `let write v = <alias>`), so the rule they will
   pin is the same one the place local needs.
   **Measured 2026-11-18:** all three shapes report E2510 at the shape's own span (scratch
   `place_escape_premise.tn`); they enter `tests/` with the mechanism, retargeted to
   `let write v = u.deref_write()`.
2. **The builtin `place`.** New builtin `place(p: Ptr<T>) -> write T`, typed `write T`; the
   checker reports **E4001** outside a `trusted` declaration (no new code). Red:
   `place_outside_trusted_e4001.tn`; green: a `trusted` function returning `place(p)`.
3. **The ABI (by declaration, plain `T` only).** A function whose declared return access is
   `write` returns `Ptr<T>` (one word); its body must end in `place(..)`. Red: a `-> write T`
   body returning a `T` value is **E0301** (not a silent copy). `write T?` is **not** affected:
   `Rc`/`Arc::get_mut` keep the value ABI and their `trusted` bodies (stdlib lines 1401/1613)
   stay as they are. An interface slot declared `-> write T` is a place too - the itable slot
   carries `Ptr<T>`, and an implementation that declares `: T` is **E2505** - so
   `UniquePtr::deref_write` becomes a place. Measured before choosing this: there is **no**
   dynamic call of `deref_write` through a bound today (`DerefWrite` appears only in the
   declaration, the `UniquePtr` impl and the fixtures), and no `return <write call>` forwarding
   anywhere (0 occurrences) - so this migration is bounded.
   **Sequencing (measured 2026-11-18):** the body rule cannot land before the ABI + the
   migrations. Three declarations return a value today (`UniquePtr::deref_write`,
   `tests/layers/core_ops.tn`, `core_ops_inherited_target.tn`) plus the embedded `Wrap<T>`
   source, so a lone E0301 rule turns the corpus red. Step 3's body rule therefore ships in the
   same change as step 4 (the lowering) and step 9 (the slot and the migrations).
4. **MIR + LLVM.** `Rvalue::PlaceAddr(Operand)` and a place local declared with the `write`
   access; the backend adds it to the existing `indirect` set (`Rvalue::GlobalAddr`/`EnvAddr`
   precedent, A45-10), so `operand()`, `addr_of()` and `StoreField` work unchanged. Green:
   `write_place_store.tn` (`let write v = u.deref_write(); v.id = 9;` then `u.deref().id == 9`).
5. **E4110 narrowed.** Remove `write_return_locals` and the copy-reading store/receiver checks;
   E4110 now means "a `-> write T` result used other than as the initializer of `let write`".
   Green: `place_chained_e4110.tn` (`u.deref_write().id = 9`), an argument and a `return`.
   Out of scope and refused with the same code: a function value of that type
   (`place_fnvalue_e4110.tn`), a `-> write T` interface slot (`place_interface_slot_e4110.tn`)
   and `write T?` (`Rc`/`Arc::get_mut`, still E4110). A zero-sized `T` is accepted
   (`place_zst.tn`).
6. **Whole assignment.** `v = H(5)` destroys the old target **once** and writes the new value
   (`place_whole_assign.tn`, counting destructor prints). This is where the drop-old path and
   the indirect local can diverge, so it is its own red fixture.
7. **The borrow lives as long as the place.** The place binding emits an access anchored at the
   receiver (its storage), live until the place's last use. Three fixtures, all with a test-local
   `Vec`-like type whose `get_mut` is `trusted` + `place` and whose `push(write self)`
   reallocates and whose `len(read self)` reads: `place_alias_conflict_e1101.tn` (`push` while
   `v` is live), `place_owner_move_e1101.tn` (moving or dropping the owner while `v` is live)
   and `place_alias_read_conflict_e1101.tn` (reading the owner - `u.deref()` / `len()` - while
   `v` is live: a read against the live write place). **Stop and report** if the access extension
   turns out expensive: without it the slice is unsound and is not delivered.
   **Spike verdict 2026-11-18: not expensive, no stop.** `mir::AccessDecl` already carries
   `local` (the binding), `base` (the place root), `path` and `span`, and
   `analyses::mir_access` derives the range's end from `fn_live.last_use` of `local`
   (`collect_accesses`, the `last_use.get(&decl.local)` arm). The place's loan is therefore one
   `register_access(v, receiver, vec![], Write, span, None)` call - the end follows `v`'s last
   use, and the conflicts in all three fixtures come from the existing overlap check on `base`.
   **Red baseline measured 2026-11-18 (before `register_access`).** The store-based shape
   (`item.id = 7` after the conflict) fails today at the **store** with the old E4110, so the
   conflict line is never analysed - that proves the hole exists but not that the fixture
   detects it. The truthful baseline is therefore the **store-free** variant of each fixture,
   with the `//~ ERROR E1101` marker on the **conflict line** and only a read of the place
   afterwards (`let n = item.id;`): all three check **clean** today (`push` with the place live,
   reading the owner, moving the owner - `tn check` exit 0, no diagnostic). That is the
   soundness hole. Each fixture must fail *at the marked conflict line*, not at the store, and
   the milestone's negative control turns `register_access` off and requires all three to fail
   again (recorded like the other controls).
8. **The frozen C backend.** `-> write T` is not representable: `tn check` stays green,
   `tn check --emit-c` reports **E9003** (never E9000/ICE), pinned by a Rust test that greps the
   code (the `unknown_unrepresentable` precedent).
9. **The interface slot and the library.** The `ops.DerefWrite<T>` slot stays `-> write T` and
   its itable slot carries `Ptr<T>`; conformance requires the same return access (**E2505**
   otherwise). Migrate the implementors: `UniquePtr::deref_write` becomes
   `trusted function deref_write(write self): write T { return place(Ptr<T>.from_ptr(self.ptr)); }`,
   and the two fixtures (`tests/layers/core_ops.tn`, `core_ops_inherited_target.tn`) plus the
   embedded `Wrap<T>` source in `crates/driver/tests/codegen.rs` gain `place(...)` and a
   `trusted` body; manual 09's `deref_write` snippet follows. `Rc`/`Arc::get_mut`
   (`write T?`) keep their value ABI and stay E4110 on use, recorded.
   **Expressibility measured 2026-11-18:** a `trusted` body with a `write self` receiver can
   build the pointer today -
   `Ptr<i32>.from_address(address_of(self.value))` compiles inside
   `trusted function cell_ptr(write self: Cell): Ptr<i32>` - so the `: T` implementors migrate
   by wrapping exactly that in `place(..)`; no new form is needed.
   **Dynamic-call fixture (required):** a generic `function through<T: Derive>(...)`-style
   helper that calls `deref_write` through the bound and writes through the place, exercised
   with `UniquePtr` and with the test `Cell`. This is the fixture E2505 alone cannot replace -
   it measures that the itable slot and the caller agree on `Ptr<T>`. If a generic bound call is
   refused today for an unrelated reason, record the reason and leave the fixture as the
   reopening point for this step.
10. **Ledger and record.** `A50-owning-storage-09` moves to `corrigido` with
    `docs/ledger/closed.tsv`; its probe is converted from `prints:` (the copy) to the real target
    value (`v.id = 9` reads back as `9`), and `reverify_gaps.py` runs to catch DRIFT. A new gap
    for the deferred `write T?` shape is appended at the end of the phase-50-owning-storage
    table. Phase 41's audit gains a row for P41.3.8; the status file's banner records the slice.
11. **Gates.** fmt, clippy `-D warnings`, nextest, corpus, manual examples, `check_status.py`,
    `audit_consolidate.py`, `reverify_gaps.py`; plus the project (`projects/raylib-tn-native`)
    check/test/build.

Acceptance for slice 1: `UniquePtr::deref_write` writes the pointee from safe code (through the
concrete type and through the `DerefWrite` slot); the three
E2510 shapes and the three conflict shapes (E1102 push, E1101 read, E1101/E1103 move) are refused; the chained, function-value, interface
and optional shapes are refused with E4110; the C backend reports E9003; the corpus and the
workspace suite are green.

### As built (2026-11-18, 1A + 1B)

Slice 1 is implemented and verified. What the code does, by symbol:

- **One decision, read everywhere.** `ty::tables::returns_place(cx, tables, def)`: declared
  `-> write T` and the result type is neither `T?` nor `Slice<T>`. The checker's body rule, the
  MIR result type (`FnBuilder::call_result_ty`), the LLVM signature and `Return` (through the
  MIR body's `ret`, which is `Ptr<T>`), the call result and the itable thunk
  (`emit_itable_trampoline_for`) all read it, so the ends cannot disagree.
- **Checker.** `place_allowed` (a set of call nodes, not a flag, so the permission cannot leak
  into a nested argument) holds the `let write` initializer and the `place(..)` of a `-> write T`
  return; a place-returning call anywhere else is E4110 (`check_expr`); a function name used as a
  value is E4110 (`check_path`); a dynamic call of a place slot or virtual method is E4110; the
  body rule is E0301 (`check_return_stmt`); a place/non-place mismatch between a slot and its
  implementation is E2505 (conformance). `place_calls` is the result the HIR reads.
- **HIR/MIR.** `let write v = <place call>` lowers to `Expr::Place { value: call }`, the same
  shape as `place(p)`; the MIR `Let` arm binds `PlaceFromPtr` and registers the loan
  (`register_access(v, receiver, [], Write, ..)`) on the call's first argument.
- **C backend.** `ty::place_unrepresentable()` (E9003, unlocated) through the `unsupported` set
  with the `ty::PLACE_TYPE_TEXT` sentinel; pinned by `crates/driver/tests/place_c_backend.rs`.
- **Migrations.** `UniquePtr::deref_write`, the two `core_ops` fixtures, the embedded `Wrap<T>`
  source and the `deref_write` uses in `alloc_unique_ptr.tn` and `codegen.rs`; the five
  `write_return_*` fixtures were rewritten for the place semantics.

Measured while building it, recorded rather than fixed:

- the loan codes are **E1102** (a second `write`), **E1101** (a read, and the move at its own
  line) and **E1103** (at the binding, for a move) - the plan said E1101/E1102;
- a *dynamic* call of a `-> write T` slot or virtual method was E4110 in the first cut and is a
  place now (slice 1b, `tests/layers/place_dynamic_slot.tn`, `place_virtual.tn`,
  `place_dynamic_bound_iface.tn`): HIR `Callee::{Virtual, Interface}` carry `place`, the MIR
  call result is a `Ptr<T>`, and the checker records the dynamic calls in `place_dyn` (they are
  not in `method_calls`, so without it a dynamic place call was silently a value);
- an *inherited* method called through an interface value of a generic interface kept the
  super-interface's parameter (`d.deref()` on `ops.DerefWrite<i32>` was `T`) - gap
  A50-owning-storage-13, since fixed (`interface_param_closure`); the dynamic fixtures still use a
  non-generic interface;
- a generic *implementer* reached through a bound (`UniquePtr<Pt>` via `P: ops.Deref<Pt>`) did
  not instantiate its method on a clean tree either (gap A50-owning-storage-12, since fixed:
  the bound call keys the instance by the receiver's arguments), so `place_dynamic_bound.tn`
  now pins `UniquePtr<Pt>` too;
- the builtin `place` shifts every DefId by one, so the three snapshot tests moved by one.

Negative control: with the `register_access` call removed, all six conflict fixtures fail
(`139 passed, 6 failed` in `tests/typecheck`); restored, `145 passed, 0 failed`.

### Resume point (2026-11-18)

> **Superseded 2026-11-18:** 1A and 1B are landed; see "As built" above. The text below is the
> record of the plan that was followed.

State 2026-11-18 (after 1A): HEAD `27ac7160`; entry gate `reverify_gaps.py` ok=188;
corpus 2086/0; `check_status.py` agrees (944 asserted, 74 check-only).

**1A is landed** (`4a0315a8`, `27ac7160`): the place binding lowers to an indirect
local, a place whose payload has drop glue destroys the replaced pointee once, and
the analyses have explicit arms. Fixtures `tests/layers/place_local_write.tn`
(`1 9`) and `tests/layers/place_local_drop.tn` (`1 | d1 5 | d5`), both corpus
fixtures with sidecars, both identical at -O0 and -O2. **1B is next.**

1B anchors (symbol first, lines as hints only):

- **the definition signature**: `crates/codegen-llvm/src/body.rs`, the single line
  `let ret = self.llvm_type(body.ret);` (right before the `params` vector) - it
  must yield `"ptr"` when `TypeTables::fn_ret_access.get(&body.owner)` is
  `Some(ast::Access::Write)`, and the `"define dso_local {ret} @{}({}){}{} {{"`
  format string then needs no change. The **declaration** side must read the same
  helper, or a call and its definition disagree.
- **the return terminator**: `Terminator::Return(Some(op))` in the same file. Its
  shape is decided by `self.current_ret` (`declared_unit` -> `ret void`, else
  `ret {llvm_ty} {value}`); a place return needs `ret ptr` and the operand is
  already the pointer `Expr::Place` produced, so this arm needs the same
  `fn_ret_access` test (best: set `current_ret`-adjacent state once, not per arm).
- **the call result**: `Rvalue::Call` in the emitter - its LLVM value becomes the
  pointer, and the MIR `Let` place branch must wrap it in `PlaceFromPtr` (today
  the branch only handles the inline `HirExpr::Place`; a `-> write T` **call** has
  to take the same path, which is where the place first meets the ABI).
- **the itable slot**: `crates/codegen-llvm/src/types.rs`, the
  `"define internal {ret} @tn_itf_{}_{}{}({})"` thunk - the `DerefWrite` slot
  carries `Ptr<T>`, and an implementation declaring `: T` is **E2505**.
- **the body rule**: `Checker::check_return_stmt` (`crates/ty/src/check/stmt.rs`,
  it already computes the enclosing `ret_access`): a `-> write T` return that is
  not a `place` call is **E0301**.
- **the four migrations**: `UniquePtr<T>::deref_write` (`ALLOC_UNIQUE` in
  `crates/resolve/src/stdlib.rs`), `Cell implements ops.DerefWrite<i32>` in
  `tests/layers/core_ops.tn` and `core_ops_inherited_target.tn`, and the embedded
  `Wrap<T>` source in `crates/driver/tests/codegen.rs`.
- **the new fixture (required)**: the `v = H(5)` drop-old case with the place
  coming from a **call** (`let write v = u.deref_write()`), because the pointer
  now crosses a function boundary - the place-local fixture uses an inline
  `place(address_of(..))` and would not catch a regression introduced by the ABI
  change. Keep the existing fixture as the second guard.

#### Full anchor inventory (from the 2026-11-18 session; still valid)

- **HIR node**: model on `HirExpr::AddressOf` (`crates/hir/src/data.rs`), lowering in
  `crates/hir/src/lower.rs` (`lower_expr`'s builtin-call arm); the `place` call arrives as
  `ExprKind::Call` whose callee resolves to a `DefKind::BuiltinFn` named `"place"`.
- **MIR rvalue**: `Rvalue::PlaceFromPtr { ptr, ty }` (`crates/mir/src/data.rs`) -
  landed in 1A. It is *not* named `PlaceAddr`, because that variant already means
  the **integer** address of a projected place (`address_of(x.a.b)`). The `Let`
  arm in `crates/mir/src/lower.rs` binds the place; `lower_expr` falls back to the
  pointer for the (checker-unreachable) bare form..
- **LLVM indirect local**: `Generator`'s `indirect` set is filled where `GlobalAddr`/`EnvAddr`
  are assigned (`crates/codegen-llvm/src/body.rs`, the `self.indirect.insert(*local)` sites);
  reads and addresses already funnel through `Generator::operand` (the
  `if self.indirect.contains(local)` arm) and `Generator::addr_of` (same test), so projections
  and `StoreField` need no new code.
- **The loan**: `FnBuilder::register_access(local, base, path, kind, span, storage)`
  (`crates/mir/src/lower.rs`); call it as `register_access(v, receiver, vec![], Write, span,
  None)` for the place binding. The range's end comes from `fn_live.last_use` of `local` in
  `analyses::mir_access::collect_accesses` (the `last_use.get(&decl.local)` arm). **This is the
  soundness step** and the negative control's target.
- **The ABI**: `TypeTables::fn_ret_access` (`crates/ty/src/tables.rs`) already carries the
  declared return access; the LLVM signature, the `Return` terminator and the call result must
  become `ptr` when it is `Access::Write` (`crates/codegen-llvm/src/body.rs` + the function
  declaration path). `write T?` is exempt (value ABI).
- **Body rule**: `Checker::check_return_stmt` (`crates/ty/src/check/stmt.rs`) - it already
  computes the enclosing `ret_access` for the A41-08 view rule; a `-> write T` return that is
  not a `place` call is E0301.
- **Slot / conformance**: the itable slot emission for an interface method with the `write`
  return access (`crates/codegen-llvm`, the vtable/itable builder), and the conformance check
  that compares the implementation's return access with the slot's (E2505,
  `crates/ty/src/check`, the `implements` signature comparison).
- **Declarations to migrate** (4 sites, by symbol):
  `UniquePtr<T>::deref_write` (`crates/resolve/src/stdlib.rs`, `ALLOC_UNIQUE`),
  `Cell implements ops.DerefWrite<i32>` in `tests/layers/core_ops.tn` and in
  `core_ops_inherited_target.tn`, and the embedded `Wrap<T>` source in
  `crates/driver/tests/codegen.rs`.
- **C backend**: the "not representable" diagnostic path (`unknown_unrepresentable` precedent,
  `crates/codegen-c`) - E9003, never E9000/ICE.
- **Red fixtures**: `docs/design/blk-3-red-fixtures/` (3 store-free baseline + 3 flip fixtures,
  with the README explaining the expected flip and the negative control). They move into
  `tests/` when they pass; `tests/layers/place_trusted_positive.tn` becomes a run-pass fixture
  with a sidecar in the same change.
- **Review milestone**: IR of `let write v = u.deref_write(); v.id = 9;` (one indirection),
  `-O0` vs `-O2` on `write_place_store.tn`, the state of
  `tests/typecheck/write_return_field_store.tn`, `v = H(5)` with a destructor counter, the six
  E1101 fixtures plus the negative control, the dynamic-bound fixture (`UniquePtr` and `Cell`),
  and `--emit-c` reporting E9003.
  **Plus the inlining case (owner, 2026-11-18):** the pointer crosses a function boundary in
  1B, so the call-origin drop-old fixture runs at `-O2` as well - `deref_write` is inlined by
  the optimizer there, and the indirect local must still write the owner's storage. That is
  the alias `-O0` can hide. The compiler's own `--emit-llvm` is pre-optimization, so the
  assertion is the runtime result (identical at both levels); inspecting the inlined body is a
  manual `clang -O2 -S` on that IR, recorded with the milestone, not a gate.


## 10. Design - slice 2 (the mutable iteration protocol)

Status: **specified 2026-11-19 (Phase 24 rev 27, Phase 13 rev 9, Phase 50 rev 104), decisions
taken (§10.9), no code.** It builds only on slice 1 (§9).

### 10.1 Measured premises

1. **The `break`/`continue` bug is already closed.** A13-02 (Phase 13 rev 4) writes the element
   back on every exit; `tests/access/for_write_store_back{,_break,_continue}.tn` pin it. §1 said
   otherwise and is corrected. What slice 2 fixes is the *custom* protocol, not that bug.
2. **A custom mutable iterator already works by hand on slice 1.** A cursor with
   (measured with the method spelled `next_mut`; the decided spelling is `next`, 10.2)
   `has_next(read self): bool` and `trusted next_mut(write self): write H { ... place(p) }`,
   driven by `while (it.has_next()) { let write x = it.next_mut(); ... }`, writes the elements in
   place, survives `continue` and `break` (`101 20 103` over `[1, 2, 3]`), and drops each
   element once. No new type, no `Optional<write E>`.
3. **The loan comes for free.** A second `it.next_mut()` while `x` is live is E1102, and
   `return x` is E2510 (both measured on the hand-written loop).
4. **The library Array is a real consumer.** `for write v of a` over `alloc.array.Array<i32>` is
   E2402 today (the protocol does not exist); the workaround is `a.slice_mut()`.
5. **A place captured by a closure follows Phase 17 (gap A50-owning-storage-14, closed by
   verification).** The first reading was a hole: an escaping closure that writes a captured place
   loses the write (prints 1, not 9). Measured against a plain `let write v = c.field` alias the
   behaviour is identical, and it is Phase 17's rule (P17.5.2f: an escaping closure never carries
   a by-reference capture, it holds a copy; a non-escaping one writes through). A payload that
   owns state cannot be copied and is E2510 in both shapes. So there is **no prerequisite**; the
   only defect found is that the E2510 is anchored at 1:1 (A50-owning-storage-15, low).

### 10.2 The protocol

Of the three shapes in §3, take the first, because slice 1 already supplies its two hard parts
(a place result and its loan):

```
has_next(read self): bool            // pure; true when next may be called
next(write self): write E            // a place (slice 1); plain E, never E?
```

It is **structural**, like `IterProtocol = { next }` (Phase 24 §5.6.1): no interface, the loop
looks the two methods up on the iterator type. The contract is the library's and is not checked
by the compiler: `has_next` has no effect, the loop calls it once per iteration and `next`
only after it answered `true`, and calling `next` past the end is the library's abort, like
an out-of-range index. The by-value `next(): E?` protocol is unchanged and a type may carry both.

**Names (owner decision 2026-11-19): `has_next` and `next`.** `next` is also the by-value
protocol's method, so the two protocols are told apart **by the declaration**, not by the name:
a type whose `next` is `write self` and returns `write E` and which has `has_next` carries the
*mutable* protocol; a type whose `next` returns `E?` carries the by-value one. One type has one
`next`, so it carries one of the two (the cursor of 10.1 renames `next` to `next` and nothing
else changes). Consequences: the by-value lookup (`next_protocol`) must skip a `next` whose
result is not an optional, which it already does because it requires an `E?` result; and a
`for x of it` (read) over a mutable-protocol iterator is **not** accepted in slice 2 (E2401, with
a note pointing at `for write`), because reading through a place is a separate question.

### 10.3 Resolution and lowering of `for write x of operand`

Resolution (Phase 24 §5.6.1 gains a third step, tried only for `for write`):

1. the operand's type has `has_next` and `next` -> it is the iterator;
2. else it has `iter_mut(write self)` whose result has the pair -> it is a collection and the
   loop advances that result (the S19 shape, for `write`);
3. else **E2402**, with a note naming the pair (and the by-value `next` if present).

Lowering (HIR, a sibling of `lower_for_protocol`; the existing function is untouched):

```
let write it = <operand>            // or `operand.iter_mut()`; an owned temporary
while (true) {
    if (!it.has_next()) { break; }
    let write x = it.next();    // the slice-1 place binding, loan on `it`
    <body>
}
```

`x` is the binding the user wrote. There is **no store-back**, so `break`, `continue`, `return`
and `try ... else` need no special path. The loan of `x` on `it` ends at `x`'s last use, so the
synthesized next iteration is legal and a user `it.next()` in the body is E1102.

For the collection form the iterator is a *value* holding a pointer into the collection, so the
loop must also hold the collection: the lowering registers `register_access(it, coll, [], Write)`
(the call the place binding already uses), live until `it`'s last use, i.e. the whole loop. A
`push` that may reallocate inside the body is then E1102 on the collection, the code Phase 13
already gives a conflicting access to a `for write` collection.

When the operand is an existing iterator variable, the loop advances that variable in place and
holds no loan of its own on it: the element place's loan (above) is what a user advance, read or
move of the iterator while the element is still used trips over (E1102/E1101/E1103). An advance
after the element's last use is legal and memory-safe. A temporary operand is bound to a
temporary.

### 10.4 Binding forms

Slice 2 accepts a **simple binding** only: `for write x of it`. A destructuring pattern over a
place (`for write (a, b) of it`) needs the PlacePack question of §4 and is refused in slice 2
(the code is chosen at spec time; E2402 is the candidate, since it already means "no protocol for
this form"). `for x of it` (read) is unchanged and does not require the mutable pair.

### 10.5 Diagnostics: no new codes

| Condition | Code |
|---|---|
| `for write` over an operand with neither the pair nor `iter_mut` | E2402 (message and note updated) |
| the pair is malformed (`has_next` not `bool`, `next` not a `-> write E` place, `next` not `write self`) | E2402, one note per mismatch |
| a second advance, a read or a move of the iterator/collection while `x` is live | E1102 / E1101 / E1103 (Phase 11/13 mechanism) |
| `x` returned, stored in an owner, passed as `move` | E2510 (slice 1) |
| `x` captured by a closure that escapes | Phase 17's rule: a copy for a `Copy` payload, E2510 for one that owns state (10.1.5) |
| `for write` over a `Range` or a `read` collection | E1301 (Phase 13, unchanged) |

### 10.6 What stays as it is, and the first consumer

- **Builtin `Slice`/fixed-array `for write` keeps the store-back.** It works, is tested at every
  exit, and migrating it to a direct place changes codegen for no observable gain. The trigger to
  revisit is a measured cost, or a second place-yielding builtin.
- **The consumer is the library `Array<T>`:** `iter_mut(write self): ArrayIterMut<T>` with the
  pair, so `for write v of a` works and the `slice_mut()` workaround becomes optional. `Set` and
  `Map` follow only if they get a mutable element view of their own.

### 10.7 Fixtures (all red first)

`tests/layers/for_write_custom_iter.tn` (the cursor, `continue`/`break`, one drop per element,
-O0 = -O2), `for_write_array_iter_mut.tn`, `for_write_iter_mut_conflict_e1102.tn` (a `push` in
the body), `for_write_advance_in_body_e1102.tn`, `for_write_escape_e2510.tn`,
`for_write_no_protocol_e2402.tn` (the existing
fixture, text updated), `for_write_malformed_pair_e2402.tn`; the by-value `for x of it` fixtures
stay unchanged.

### 10.7b As built (2026-11-19)

- Checker: `MutProtocol` (tables), `Checker::mut_protocol_of`/`mut_iter_protocol` (`MutLookup`:
  found, malformed with a reason, not found) and the `for write` branch of `check_for_stmt`; the
  by-value branch lost its old E2402. A non-iterable operand under `for write` stays **E2401**
  (E2402 is for an operand that has the by-value protocol but not the mutable one, or a
  malformed pair).
- HIR: `Expr::Loaned` (the collection form's initializer) and `lower_for_mut_protocol`.
- MIR: the `Loaned` Let registers `register_loan` - an `AccessDecl` with **`loan_only: true`**.
  Found the hard way: the backends treat every local with a `Write` access as an **alias** (an
  address-holding local), so registering the iterator with `register_access` turned the
  iterator *value* into a pointer and crashed; `loan_only` keeps it a value.
- Library: `alloc.array.ArrayIterMut<T>` (struct-body methods, `next` is a place and aborts past
  the end through `allocator.abort_fatal()`), `ArrayAccess::iter_mut`.
- **A slice-1 hole fixed on the way.** A whole assignment through a place (`v = 5`) did not count
  as a use of the place, so the loan on the owner ended at the binding and a conflicting read of
  the owner before the store went undetected (field stores and reads of the place were fine).
  `touch_place` makes the assignment a use; fixture
  `tests/typecheck/place_whole_assign_conflict_e1101.tn`.

### 10.8 Spec work and order

1. (done: A50-owning-storage-14 was verified, not a defect; see 10.1.5.)
2. (done 2026-11-19, spec only) Phase 24 rev 27: P24.5.6.3 and §5.6.1 (the third resolution step, the pair, E2402 reworded);
   Phase 13: a sentence that the custom-iterator `for write` writes in place (no store-back);
   the `Array::iter_mut` row in Phase 50. CHANGELOG first; banners, README and
   IMPLEMENTATION_PLAN synchronized; `check_status.py`.
3. Checker (`for_protocols` gains the mutable variant), HIR `lower_for_mut_protocol`, library,
   fixtures, ledger. No new MIR rvalue and no new backend code are expected: everything reuses the
   slice-1 place binding and `register_access`.

### 10.9 Open decisions for the owner

Decided 2026-11-19:

- the names are `has_next` and `next` (10.2), with the consequence stated there;
- `for write (a, b) of it` stays refused until slice 3 (10.4);
- the collection form (`iter_mut`) is in slice 2 together with the iterator form (10.3), because
  `Array<T>` is the consumer and it needs `iter_mut`.


## 11. Design - slice 3 (the query item)

Status: **designed 2026-11-19, not specified, no code.** It builds on slices 1 and 2 (§9, §10).
The goal is the ECS target of `generic-type-infrastructure-ecs.md` §50 -
`for (position, velocity) of query { velocity.value += position.value * time.delta; }` - with no
compiler-owned ECS concept and no `trusted` in system code.

### 11.1 Measured premises

Everything below was run against the tree after slice 2 (a hand-written `Row` of two pointers
standing for one entity's components).

1. **One write plus reads already works from a library item.** `Row` with
   `position(read self): read Position` and `trusted velocity(write self): write Velocity`, used as
   `let read p = row.position(); let write v = row.velocity(); v.x = v.x + p.x;`, compiles and
   runs. A `read` return is a copy (Phase 41 rev 12), so only the write holds a loan.
2. **Two simultaneous write places from one item do not.** `position(write self): write Position`
   next to `velocity(write self): write Velocity` and both bound: **E1102** at the second binding.
   The loan a place binding registers is on the call's receiver, **whole** (`row`, path `[]`), so
   two accessors of one item always conflict even though they touch different fields. This is
   the one thing the compiler contract of §5 has to change: *disjoint* borrows from one owner.
3. **A `-> write T` accessor on a `read self` receiver is accepted** (`velocity(read self):
   write Velocity`), and a caller that only holds `read row: Row` can then write through the
   result. That is a hole in slice 1, not in slice 3, but slice 3 would make it routine; it is
   registered as gap **A50-owning-storage-16**.
4. **The value tuple stays a value.** `(read Position, write Velocity)` as a `PackElement` tuple
   is ABI-equal to `(Position, Velocity)` (A39-08): a loop over it copies, and the write is lost.
   Nothing here reinterprets it.
5. **Query-level conflicts cannot be written in the library today (checked 2026-11-19).** Phase 42
   §4 shows `compile_error("..")` "allowed inside `when`/`for type`", but it is **not a builtin**:
   `when (T.Size > 100) { compile_error("x"); } else { .. }` is **E0201** ("cannot find value
   `compile_error`"), the Phase 42 audit row P42.4.u4 says MISSING, and the spec gives it no rule
   or diagnostic code. What does exist: `for type E of Ts.Elements` over a pack (`tests/meta/
   for_elements.tn`) and `when` on type facts, so a `Query<...Cs>` could *iterate* its components;
   it has no way to *reject* a duplicate. The check needs a source-level diagnostic builtin first.
   **Specified and implemented 2026-11-19** (Phase 42 rev 25, `compile_error`, E4215/E4216). It still cannot reject a
   duplicate component: that needs `when (A == B)` to mean type identity, and today it is accepted and always false
   (gap A42-11).
6. **The generic `Query<...Cs>` surface has a real obstacle.** A return access is fixed per
   declaration, and a pack element's qualifier (`read`/`write`) is data. A library cannot write
   one generic accessor whose result is `read C` or `write C` according to the pack; it would
   have to generate one accessor per position (Phase 55 item-level `for type` can generate
   declarations, but not their names or return accesses from the qualifier).

### 11.2 The two shapes

**A - a place pack (`PlaceTuple`).** A compiler type whose elements are places, written with the
pack's qualifiers; destructuring `for (p, v) of q` binds each element as a place binding whose loan
path is the element position (`[0]`, `[1]`: disjoint by construction); the pack is a borrowed
value (no escape: returning or storing it is E2510). It gives the ECS surface exactly as written,
costs a new type, a new binding form and a non-escape rule for a value that is not a place, and it
re-opens the PackElement decision (A39-08), which this note promised not to do.

**B - a library item and *declared loan paths*.** The item is an ordinary struct (`Row`) the
iterator yields as a place (slice 2); its accessors are `-> read T` / `-> write T` methods, and
each **declares the field it borrows from**, so the loan an accessor's place registers is on
`row.<field>` instead of on all of `row`. Two accessors of different fields are then disjoint
(E1102 only for the same field), and nothing else changes: no new type, no new binding form,
slices 1 and 2 are the whole machinery. The cost is that the user writes
`for write row of query { let read p = row.position(); let write v = row.velocity(); ... }`
instead of destructuring in the loop header, and that `Row` is written by hand for a given query
shape (11.1.6).

**Recommendation: B first, A only if the generic surface is required.** B is small, closes the
only compiler gap measured (11.1.2), and has real consumers before any ECS: a mutable zip of two
arrays, `split_first_mut`-style APIs, a struct that hands out two of its own fields. A can be
specified later as sugar on top (its `.0`/`.1` projections are exactly "declared loan path =
position"), so building B does not close the door on A.

### 11.3 The loan-path declaration (B)

A `-> write T` method states which part of its receiver the result borrows. Three spellings
were considered; the choice is open (11.7):

| Spelling | Reading | Cost |
|---|---|---|
| a method attribute `@borrows(velocity)` | names the receiver field; explicit, outside the type system | a new attribute, validated by the checker |
| a clause on the return access, `: write Velocity from self.velocity` | part of the signature, so interface conformance can compare it | grammar change (Phase 01) |
| inferred from the body (`place(self.v)` borrows `v`) | no syntax | the loan depends on the body, so the signature stops being the contract; rejected |

Whatever the spelling, the checker **validates** the claim against the body: the argument of
`place(..)` must be rooted at the declared field path of `self` (`place(self.v)`, or a
projection of it); anything else is an error, so a declaration cannot lie about the one thing
the access analysis trusts. A method with no declaration borrows the whole receiver, as in
slice 1. The registered loan is `register_access(v, receiver, [field], Write, ..)` - the same
call as today with a non-empty path - and `mir_access` already compares field paths, so no
analysis changes.

### 11.4 What the compiler guarantees, and what the library does (§5, restated)

| Property | Who |
|---|---|
| a yielded place cannot be returned or stored in an owner | compiler (E2510, slice 1; closures follow Phase 17) |
| the iterator cannot be advanced while a place it yielded is live | compiler (E1102, slice 2) |
| two accessors of one item are usable together iff their declared fields differ | compiler (11.3) |
| an accessor's declared field is the one `place(..)` reads | compiler (validation in 11.3) |
| a write accessor needs a `write` receiver | compiler (gap A50-owning-storage-16) |
| distinct components live in distinct columns; storage is not reallocated during iteration | library (`trusted`) |
| a component is not both written and read, nor written twice, in one query | **nobody yet** - needs a source-level `compile_error` (11.1.5, not implemented) |

### 11.5 Prototype and fixtures (red first)

1. `tests/layers/place_two_fields_disjoint.tn` - a struct handing out two write places
   (`velocity`, `health`) at once, with declared paths: runs, `-O0` = `-O2`.
2. `tests/typecheck/place_same_field_e1102.tn` - two accessors of the *same* field: E1102.
3. `tests/typecheck/place_path_lie_e*.tn` - a declaration whose `place(..)` argument is another
   field: refused by the validation.
4. `tests/typecheck/place_write_needs_write_self_e*.tn` - gap 16.
5. `tests/layers/query_two_columns.tn` - the library prototype: two arrays, a `Row` item yielded
   by `for write row of query`, `position` and `velocity` bound together, a `break`, and the
   advance rule; no `trusted` in the system function.
6. `tests/typecheck/query_duplicate_write_e4215.tn` - a `Query` that names a component twice, rejected
   by `compile_error` in a pair loop over the pack with type identity and `E.index` (Phase 42 rev
   25/26/27). **Landed 2026-11-19**, with the positive twin `tests/layers/query_distinct_components.tn`.

### 11.6 Out of scope

`with`/`without` filters, archetype storage, system scheduling and `SystemAccess` (ECS design
§54-§55) are library work on top of this; the compiler carries none of them. The generic
`Query<...Cs>` spelling (11.1.6) is shape A's job and is not promised here.

### 11.7 Decisions (owner, 2026-11-19)

1. **Shape B first.** A library item plus declared loan paths; shape A (a place pack) stays a
   possible sugar on top and is not promised.
2. **Spelling: the receiver's access names the path** (revised 2026-11-19; the first choice, a `from`
   clause on the return type, was dropped as unlike anything the language writes):
   `function velocity(write self.velocity): write Velocity`, `read self.position`; `move self.field` is
   parsed and refused (E4110) until a receiver's partial move is specified. The original text follows,
   superseded where it says `from`.
   Original: `function velocity(write self): write Velocity
   from self.velocity`. The path is part of the signature, so interface conformance compares it
   (E2505 when an implementation borrows from a different path than its slot) and a caller reads
   the contract without the body. The cost is a grammar change in Phase 01 (the return type
   gains an optional `from <place path>` clause, only after a `read`/`write` return access) and
   a spec change in Phases 41 and 11; both come first, with a CHANGELOG entry, before code.
   The clause is validated against the body as in 11.3: the argument of `place(..)` must be
   rooted at the declared path. No clause means the whole receiver, as in slice 1. `@borrows`
   (the rejected spelling) is not introduced.
3. **Gap 16** is closed (Phase 41 rev 14): a place-returning declaration whose first parameter
   is not `write` is E4110; no new code.
4. **The generic `Query<...Cs>` surface is a later slice 4**, not a goal of slice 3 (11.1.6).

**Status (2026-11-19): specified and implemented** (Phase 41 rev 15 / 11 rev 7 / 24 rev 28 / 01
rev 22). The `Query` component-duplicate check landed 2026-11-19 (11.5.6, Phase 42 rev 25-27). The generic
`Query<...Cs>` surface (slice 4) is **not provided in v1**: owner decision 2026-11-19, option C (12.5).

## 12. Design - slice 4 (the generic `Query<...Cs>`)

Status: **designed and decided 2026-11-19: option C** (12.5). No compiler change.

### 12.1 What slice 3 left in place

A hand-written `Row` item with receiver paths (`position(read self.pos)`, `velocity(write self.vel)`),
a mutable iterator that yields it as a place (`for write row of q`), disjoint loans between two
accessors, and - since Phase 42 rev 25-27 - a library-side rejection of a component named twice
(`tests/typecheck/query_duplicate_write_e4215.tn`). What it does not give is the *generic* spelling: one
`Query<...Cs>` for any component list, where each component's access (`read`/`write`) is chosen by the
caller.

### 12.2 Measured premises (2026-11-19, tree at `8db9399e`)

1. **A pack can be iterated and compared**: `for type C of Cs.Elements`, `size_of<C>()`, `A == B` and
   `A.index < B.index` all work inside a generic function over `Query<...Cs>` (`d.tn`: sizes `4`,`4`).
2. **There is no type-level map over a pack.** `struct Row<...Cs> { ptrs: (Ptr<Cs>...) }` is **E3502**
   ("`...` expansion requires a type-pack parameter"): only the bare `Cs...` expansion exists. A `Row`
   cannot hold "one `Ptr<C>` per component" in a typed field.
3. **A method does not take explicit type arguments**: `r.column<Pos>()` on an `extension` method with
   `column<C>(write self): write C` is **E3506**. A type-keyed accessor would need the type inferred from
   an argument (a witness value) or a new call form.
4. **A receiver path cannot name a pack position**: slice 3's `write self.field` names a *field*. Two
   accessors that borrow different *positions* of one pack-typed field conflict as one whole-receiver
   borrow (E1102), which is the original obstacle (11.1.2, 11.1.6).
5. **A return access is fixed per declaration** and a pack element's qualifier is data (11.1.6), so one
   generic accessor cannot be `read C` for one position and `write C` for another.

### 12.3 Options

- **A - a place pack.** A compiler type (`Row<...Cs>`; its elements are places carrying each component's
  qualifier), read as `row.0`, `row.1` or destructured; the loan path of an element is its position
  (`[0]`, `[1]`), disjoint by construction; the pack is a borrowed value (E2510 if it escapes). It answers
  premises 2, 4 and 5 at once. Cost: one compiler type, one binding form, one non-escape rule, and it
  re-opens the `PackElement` value-tuple decision (A39-08). **Largest, and the only one that gives the
  spelling ECS asks for.**
- **B - generated rows (Phase 55 item-level `for type`).** The library generates one `Row` struct and its
  accessors per query shape. Blocked by premise 5: the generated accessor's *name and return access* cannot
  depend on the pack position's qualifier.
- **C - stay at slice 3.** `Row` stays hand-written for each query shape; the generic spelling is not
  provided. **No compiler work, and slice 3's fixtures already cover the guarantees** (disjoint loans, no
  `trusted` in the system function, duplicate rejection).

### 12.4 Recommendation and the question for the owner

Take **C now** and treat **A** as a separate, specified-first slice only when a consumer (the ECS layer)
needs the generic spelling: A is the one option that is not a library workaround, and it costs three
compiler concepts. Decide before any code: *is the generic `Query<...Cs>` a requirement of v1, or does a
hand-written `Row` per query shape suffice until the ECS library exists?* If A: specification starts with
the place pack's type, its qualifier-per-position rule, its loan path and its non-escape rule (Phases 35,
41 and 11), CHANGELOG first.

### 12.5 Decision (owner, 2026-11-19)

**Option C.** The generic `Query<...Cs>` is not a v1 requirement. A query shape is a hand-written `Row`
item (receiver paths per column, `tests/layers/query_two_columns.tn`) behind a mutable iterator
(`for write row of q`), and a library that builds a query from a component list rejects a repeated
component with the pair loop of `tests/typecheck/query_duplicate_write_e4215.tn`. BLK-3 is therefore
closed at slice 3: no compiler work remains under it. Option A (the place pack) is reopened only when the
ECS library has a consumer that cannot live with a per-shape `Row`; it then starts with a specification
in Phases 35, 41 and 11, CHANGELOG first. The measured premises of 12.2 are the starting point.
