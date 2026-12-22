# Phase 54 54-B1: the owned slice, the view, and the `String` conversion

Status: **Design draft**, 2026-11-20, owner-approved with the corrections of the same date -
**not normative** - no phase document is changed by this draft. The normative rules land in the
phase revisions listed in §9, CHANGELOG first.

Base documents read for this draft: `docs/plans/phase-54-fixed-arrays-const-generics.md` (rev 16,
§2.1 items 5/5a, §2.8, §2.9, §3, §4, §10), `docs/plans/phase-20-managed-strict-memory.md` (rev 10,
§13), `docs/plans/phase-16-owned-heap.md` (rev 14, §5.1 and §11.6), `docs/plans/phase-03-type-system.md`
(rev 36, §5.9-§5.11), `docs/plans/phase-41-generic-storage-utilities.md` (rev 16, P41.3.7),
`docs/plans/phase-45-globals-constants-statics-module-initialization.md`
(rev 21, §5/§7), `docs/plans/phase-50-core-standard-library.md` (rev 109, §5.5-§5.6/§5.11),
`docs/plans/phase-53-public-abi.md` (§2.15), `docs/audit/phase-54.md` (G11, P54-09/P54-11),
`docs/status/phase-54.md`, and the current implementation surfaces (`TyKind::OwnedSlice` interned as
`Slice` in `crates/ty/src/cx.rs`, the slice drop glue in `crates/analyses/src/mir_drops.rs` and both
backends, `analyses::view_roots`/`mir_access` E5410, and `alloc.string.String`).

## 1. Purpose

Phase 54 54-B1 is the view/owner split that Phase 16 rev 10 and Phase 20 rev 9 have been waiting
for: until the owned dynamic array `[T]` is a distinct type with a drop, a `let` binding of an array
literal, a returned slice or a collection element cannot be released deterministically. The split
also gives the no-GC mode its level 2: **ownership by type** instead of an alias analysis.

The `String` half is the matching text owner: a `string` is a copyable, drop-free handle, so it can
never be the destination of a `let` that must release the buffer. `alloc.string.String` already owns
and drops its bytes; what is missing is a total, checked conversion from a `string` and the rule that
only a **fresh** compiler temporary transfers its buffer.

This draft defines the minimum coherent slice. It does not implement `Slice<T>: Copyable` or the full
E5410 view-alias model (G12-G14); the temporary-loan subset of E5410 is included in §7.1. It also
does not implement the `Array<T>` source migration (54-B2) or zero-copy `String` adoption.

## 2. Problem statement

- `TyCtx::canonical_kind` interns `OwnedSlice(e)` as `Slice(e)` (`crates/ty/src/cx.rs`), so an array
  literal is the same type as a view. `needs_drop_of(Slice) = true` gives the view a drop obligation;
  `type_copyable_of(Slice)` follows the element, so `[u8]` is copyable and the owner is not.
- The phase-54 audit records **G11**: the unified type is the soundness point 54-B1 must close.
  `tn_dealloc` being a no-op in the collecting runtime hid it; under `TN_NO_GC` a copied owner is a
  use-after-free.
- `alloc.string.String` is a real owner with a working destructor and an allocator capability, but
  there is no `string -> String` conversion (Phase 03 §5.10/§5.11 explicitly leaves it blocked on the
  view representation and on a UTF-8 boundary rule no phase states).
- Phase 20 §13 level 2 ("a bound local whose aliases are all dead, callee-retention summaries,
  collections and returns") was deferred until 54-B1 because without an owned type it still has to
  reject the useful cases, and a missed escape is a use-after-free.

Measured migration cost for the view side: with `type_copyable_of(Slice) = false` on the current
tree, the corpus is **2193 passed, 5 failed** (2198 fixtures; the three `tests/time` fixtures of the
concurrent session included). The five are listed in §10. The standard library compiles unchanged.

## 3. Owner decisions

1. `[T]` is a distinct builtin owner; `Slice<T>` is the view; both keep `{ ptr, len }`.
2. `Slice<T>` stays **move-only** in this slice. `Copyable` and the full E5410 view-alias model wait
   for G12-G14 and the access-analysis conditions of Phase 54 rev 9; keeping the view move-only is
   the honest state, not a regression. The temporary-loan rule of §7.1 is part of this slice.
3. A bound text value is spelled with the library owner: `let s: String = <string expression>`. The
   conversion is total (`string` is text) and copy-first; zero-copy adoption is a measured follow-up.
4. `String.new`/`String.with_capacity` allocate through the `DefaultAllocator` facade (and therefore
   a `@global_allocator`); `[T]` allocates through the compiler entry (`tn_alloc`/`tn_alloc_desc`)
   and never through `with_allocator`. The asymmetry is recorded as an open decision (§12).
5. Level 2 is **ownership by type**, not escape analysis. Owned `[T]`/`String`/library owners are
   legal in bindings, fields, collections, arguments and returns; views keep the level-1 rule.
6. Empty `[T]`/`Slice<T>` store a null pointer and own nothing; a ZST element with `len > 0` stores a
   non-null sentinel, owns no block and has no deallocation, but its element drops still run `len`
   times; no path dereferences when `len == 0`.
7. The temporary-loan rule applies to a **literal** `[T]` converted to a view at a `read` argument:
   the temporary dies at the end of the enclosing statement or compound construct, and a call result
   that can carry the loan is E5410 when bound, returned or stored. A non-view result is legal.
8. A **named** `[T]` owner converts implicitly to `read Slice<T>`/`write Slice<T>` with a loan on the
   owner by the normal access rule; it is not a temporary and not E5410. A `move Slice<T>` argument
   refuses the conversion with **E5410** (the owner is not moved, so E0801 does not apply), and a
   named `let v: Slice<T> = xs` is a view with a loan. Only the literal `[..]` is the temporary case.

## 4. Type model

| Property | `[T]` (`TyKind::OwnedSlice`) | `Slice<T>` (`TyKind::Slice`) |
|---|---|---|
| Owns storage | yes | no |
| `Copyable` | no (a copy would duplicate the buffer) | no (this slice; G12-G14 follow-up) |
| `NeedsDrop` | yes (elements + block) | no |
| `Movable` | yes | yes |
| `TriviallyRelocatable` | yes (the handle moves) | yes |
| `pointer_free_of` | no | no |
| `unknown` payload | rejected (explicit list + `NeedsDrop`) | rejected (explicit list) |

- `TyCtx::canonical_kind` stops mapping `OwnedSlice(e)` to `Slice(e)`; `unify` no longer equates
  them. `Option<[T]>`, `Foo<[T]>` and `Foo<Slice<T>>` are distinct identities. `mir::ident` already
  spells `ownedslice<...>`/`slice<...>`; the instance key and the symbol must use the `TyId`, never
  the text `[T]`.
- Array literals produce the owned dynamic `[T]`; the repetition `[value; N]` produces the fixed-size `[T; N]` (unchanged), as do `[T; N]` and `Array<T, N>`.
  `alloc.array.Array<T>` remains the growable library owner; `[T]` has no growth surface.
- `type_copyable_of` and `needs_drop_of` become the table above. The existing receiver-view
  suppression in the drop elaboration stays as a belt, but a `Slice<T>` no longer creates an
  obligation in the first place.
- `unknown_payload_admitted` already lists both kinds explicitly; the rule is not inherited from
  `NeedsDrop` alone.

## 5. Representation, layout and ABI

- `[T]` and `Slice<T>` are both `{ ptr, len }`: 16 bytes, align 8 on the 64-bit profile, with the
  length as an `i64`/`usize`-shaped word on the wire. The split is type-level.
- C/LLVM type names and generic-instance keys follow the `TyId`, so the two shapes never alias. The
  frozen C backend gets distinct names and the same shape; an owner-specific case it cannot spell is
  **E9003** (backend invariant), never a silent alias.
- The LLVM GC descriptor for an owned slice describes its elements (`tn_desc_slice`); the view is a
  pair of raw words and is not allocated. Under the collector the block remains GC-owned; the owned
  drop frees elements and calls `tn_dealloc` (a no-op there), so the block becomes unreachable.
- Empty `[T]`: `ptr = null`, `len = 0`, no block, no element drops; drop does not call
  `tn_dealloc(null)`.
- ZST element with `len > 0`: `[T]` stores a **non-null sentinel** aligned for `T` (implementation
  defined; the same rule as a dangling `NonNull`), owns no block and has no deallocation, but the
  **element drops still run `len` times** (a zero-sized type with `ops.Drop` runs its destructor per
  element). The public ABI's "null with `len > 0`" check therefore cannot fire on a valid value.
- Indexing and iteration use `len` only. `xs[0]` on an empty slice is the ordinary bounds abort;
  `for x of []` runs zero times; `[].slice()` is an empty view. No path dereferences when `len == 0`.
- `[T]` in an `extern(public)`/`extern(C)` position is outside the public boundary set: **E5308**
  (not **E5307**, which is for a representable-but-unimplemented form such as a returned
  `Slice<scalar>`). `Slice<scalar>` keeps its two-word wire form and its inbound validation.
- `[T]` is not `ConstEligible`: a local `const` is **E4503**; a `static let`/global is **E4510** with
  reason `HeapView`; the existing E4508 program-storage path is unchanged.

## 6. Drop, lifetime and empty/ZST rules

- `[T]` drop: initialized elements in reverse declaration order, then the block through
  `tn_dealloc`. The buffer is exact-size (`cap = len`); the drop knows the length from the handle and
  the layout from `T`.
- A discarded or bound `[T]` temporary is a local of the innermost **statement or compound construct
  that consumes the view**, not of the call (Phase 16 rev 13/A16-14):
  - a plain statement: the temporary drops at the end of the statement;
  - a `for x of head([..]) { ... }` operand: the temporary lives through the **whole loop**,
    including the body, and drops after it;
  - a `match (view)` / `if (let v = view)` / `while (let v = view)` scrutinee: the temporary lives
    through the **selected arm or branch** (per iteration for `while let`) and drops after the
    construct;
  - a `while (len(head([..])) > 0)` condition: the temporary is **per condition evaluation** and
    drops after the condition expression, before the body; a condition that binds a payload used in
    the body (`while let`) keeps it through that iteration's body.
  A `return` and a `try ... else return` path destroy the constructed prefix and the temporary exactly
  once (the A54-16 partial-construction machinery).
- Empty and ZST values follow §5: no block, no free, no dereference; a ZST with `ops.Drop` still runs
  its element drops `len` times.
- A `[T]` value is released at its owner's drop point. A view has no drop obligation; its lifetime is
  the owner's, enforced by E5410 for local escapes and by the temporary-loan rule of §7.

## 7. Conversions

### 7.1 `[T] -> Slice<T>`

- Implicit at the Phase 03 §5.9 sites (argument, annotated `let`, `return`, field, constructor
  payload); at runtime it is the same pair.
- **Named owner at a `read`/`write` parameter.** `let xs = [3, 1, 2]; sort(write xs)` (a user
  function taking `write Slice<i32>`) and `first(read ys)` convert the named `[T]` owner to a view,
  registering a loan on the owner's root by
  the normal access rule (`read` view = read loan, `write` view = write loan). The owner is borrowed,
  not moved; the loan lasts to the view's last use and the existing alias/access analysis checks
  conflicts (E1101/E1102). This is **not** a temporary and **not** E5410.
- **Named owner at a `move Slice<T>` parameter.** The conversion is refused with **E5410**: the view
  would be transferred while the owner is still alive, and the owner would still drop (or move the
  block). E0801 is not the code because the owner is not moved; the defect is the view outliving the
  owner.
- **Named owner in an annotated `let`.** `let v: Slice<T> = xs` is a view of `xs` with a loan
  (`read`/`write` per the binding mark); it is legal, and E5410 applies only if the view escapes the
  owner's scope. Only the literal `[..]` is the temporary case.
- **Literal temporary at a `read Slice<T>` argument.** The `[T]` temporary lives to the end of the
  enclosing statement or compound construct (A16-14; §6). The call receives a view of it for the
  duration of the call. If the call result can carry a loan from that argument, the result is treated
  as a view of the temporary:
  - a `Slice<T>` result of a free function with an argument is already a view
    (`returns_receiver_view`), so `let v = head([1, 2, 3])` is **E5410**;
  - the rule composes through calls: `let v = f(g([1, 2]))` is E5410 when `g` returns a view and `f`
    can carry it;
  - binding the result to a `let`, returning it, storing it in a field/aggregate/global, or passing it
    to a call that may store it is E5410;
  - a non-view result (`usize`, `bool`, a scalar, a value with no view) is legal:
    `len(head([1, 2, 3]))`, `len(head([1, 2, 3])) == 0` and passing the view to a function returning
    a non-view value are fine; the temporary dies at the end of the enclosing construct.
- A **literal** `[T]` temporary at a `write Slice<T>` or `move Slice<T>` parameter is E5410 (the
  view would escape its owner); a named owner at `write` is allowed (§ above), and a named owner at
  `move` is E5410. `let v: Slice<T> = [..]` is E5410 for the same reason.
- The conversion does not apply to `Slice<T>` results of an `Array<T>` method: those keep the
  existing loan (`Array.slice`, `slice_mut`).

### 7.2 `string -> String`

- Spelling: an annotated `let`, `let s: String = <string expression>`. Other sites (argument,
  `return`, field) are **not** implicit in this slice; a user converts with a named local first.
- `string` is **text**: valid UTF-8 by construction. Literals, templates, `clone` and every safe
  constructor preserve it; only `trusted` code can violate it. The conversion is total, with no
  runtime validation.
- The conversion is **copy-first**: `String.with_capacity(len)` — the new infallible constructor that
  binds `DefaultAllocator`, allocates **exactly** `len` bytes (zero-length for an empty source) and
  aborts through the standard infallible path on failure — followed by an internal trusted
  `push_bytes_unchecked(ptr, len)`. The internal push aborts through `allocator.abort_fatal()` on
  allocation failure; it never returns `Result`, because the checker never sees the generated
  sequence. Capacity is exact, so the conversion does not double.
- **Source release.** Only a **fresh compiler temporary** (a template/concatenation `Format` or a
  `StringClone`) is released after the copy. A `string` bound to a name, a parameter, a field or a
  literal is a copyable, drop-free handle with no owner; it is never released, and it remains usable
  after the conversion (`let s: string = ...; let t: String = s; print(s)` is legal).
- The `String` result is an ordinary owner; its library destructor releases the buffer through the
  same capability that allocated it.
- **Allocator symmetry (recorded).** `String.new`/`with_capacity` go through the
  `DefaultAllocator` facade and therefore a `@global_allocator`. `[T]` uses `tn_alloc`/
  `tn_alloc_desc` directly, so a global counting allocator does not observe array literals. This is
  accepted for this slice and recorded as open decision **OPEN-54-B1-1** in §12, with the reopening
  trigger "the first `Array<T> -> [T]` conversion, or a program whose global allocator must observe
  `[T]` literals".
- UTF-8 boundaries: byte-offset slicing/`as_bytes`-to-text requires a codepoint-boundary check or is
  `trusted`; `io`/`encoding` decoders validate and return `Result`; a future FFI C-string entry does
  the same or is `trusted`. Today `string` is not a direct C value (E4905), so there is no FFI entry
  to guard yet; the rule is stated for the first one.

## 8. No-GC level 2

- **Ownership by type.** An owned `[T]`, `String` or library owner is legal in a `let`, field,
  collection element, argument and `return`: it is non-`Copyable` and its drop releases the value, so
  no alias analysis is needed. This replaces the Phase 20 rev 9 "aliases are all dead" wording.
- **Views keep level 1.** A `Slice<T>`/`string` handle that is not an owner remains restricted to
  non-retaining reads in the creating statement (`print`/`println`, `len`, indexing, comparison);
  any transfer (binding, field/aggregate, argument, `return`, global, loop operand) is **E2005**.
  Callee-retention summaries for views remain out of scope and recorded.
- **The `[T]` literal is not an E2005 candidate from slice 1 onward.** The no-GC pass stops treating
  `ArrayCtor`/`ArrayRepeat` by the old slice type; an owned-slice temporary is an owner, and the
  drop elaboration releases it. This minimal skip belongs to slice 1 so `tests/no_gc/` stays green
  between slices 1 and 3.
- **Elements remain candidates.** `let xs = [a${n}, b${n}]` stores `Format` temporaries as elements;
  those are still "used in a constructor" and remain **E2005**, because the owned slice would retain
  a `string` pointer that level 1 freed. A compile-fail fixture pins it.
- **The `String` conversion.** The fresh `string` source is copied and released; the `String` result
  is an owner. The internal push is in the non-retaining allowlist (it copies immediately). A named
  source is not released.
- **Named-owner views under no-GC.** The language conversion is legal, but a view argument remains
  level 1: `sort(write xs)` is **E2005** under `--no-gc` until callee-retention summaries exist, even
  though `xs` is a named local. The owned `[T]` itself is legal in a binding, field, collection,
  argument by value and `return`. This is the recorded limit of level 2.
- **`Heap + Owned`** stays as implemented in level 1 (the local owns; its drop releases the value and
  the block). The level-0 boundary remains "what is not proven safe is E2005".
- **No array growth.** `[T]` has no growth operation, so the allocator question of §7.2 does not
  arise for it; `Array<T>` keeps its stored capability and its own drop.

## 9. Specification revisions

CHANGELOG first, then the phase documents; `docs/plans/README.md`, `docs/IMPLEMENTATION_PLAN.md` and
the status files are synchronized in the same change set. The concurrent testing/timing round has
already bumped Phase 20 to rev 10, Phase 03 to rev 36 and Phase 50 to rev 109; Phase 41 is at 16 and
Phase 45 at 21. The revisions below are applied **on top of** those, not by replacing them.

| Phase | Revision | Content |
|---|---|---|
| 54 | rev 17 | 54-B1: distinct `OwnedSlice`; `Slice` no drop; literals owned; `Slice` move-only; empty/ZST pointer rules; `[T]` allocator rule; implicit conversion and the temporary-loan rule; ABI E5308; instance identity; G11 closes |
| 03 | rev 37 | `string` is UTF-8 text by construction; the boundary sentence (slicing/decoders/FFI validate or `trusted`); `[T] -> Slice` at §5.9; annotated `let s: String = ...` |
| 16 | rev 15 | owned-slice drop: reverse elements then the block; empty/ZST no free; views no drop; real free scoped to `TN_NO_GC` |
| 20 | rev 11 | level 2 = ownership by type; owned types legal in bindings/fields/collections/arguments/returns; views level 1; literal elements remain E2005 |
| 41 | rev 17 | P41.3.7: a view of a **named** `[T]` owner carries a loan by the normal access rule; the literal temporary's loan lasts to the end of the enclosing compound construct; a named owner at `move Slice<T>` is E5410 |
| 45 | rev 22 | `[T]` is not `ConstEligible`: E4503 local const; E4510 `HeapView` static/global; E4508 path unchanged (spec change, banner and CHANGELOG entry) |
| 50 | rev 110 | `String.with_capacity` + internal aborting `push_bytes_unchecked`; the conversion; allocator symmetry |
| 53 | - | no revision: the existing `_ => E5308` arm covers `[T]`; `Slice<scalar>` stays the only public slice |

The CHANGELOG entry records the E5410 change in `explain_memory_named_view_escape` (E5410 -> E2510,
an earlier diagnostic) and states whether E5410 still has an emitter. The new `let v = head([..])`
fixture is expected to keep it emitted; if the implementation measures otherwise, the entry says so
and `check_status.py`/the ledger are updated in the same change.

## 10. Fixtures and tests

**Baseline and negative controls (recorded before slice 1).** At the time of the design the tree
reported corpus **2198** and nextest **1949**; the concurrent black_box/counter round has since
reported **2201** and **1952**. The authoritative baseline is a fresh run recorded in the slice's
AGENTS/CHANGELOG entry immediately before the work, not either design-time number.
Controls, each reverted:

- Without the temporary-loan check, `let v = head([1, 2, 3])` compiles (proves the E5410 fixture
  detects the regression).
- Without the no-GC literal skip, `let xs = [1, 2, 3]` under `--no-gc` is rejected (proves the slice
  boundary).
- Without the fresh-source restriction, the named-source `String` fixture fails or frees a live
  handle.
- Without the empty/ZST pointer rule, the ZST/empty fixture aborts on "null with `len > 0`".

**Migration (measured).**

| Fixture | Today | After the split |
|---|---|---|
| `tests/move/slice_copy.tn` | run-pass | E0801; rewritten with `read`/`move` |
| `tests/access/slice_copy_readers.tn` | run-pass | E0801; rewritten with `read`/`move` |
| `tests/access/closure_captured_read_view_read_only.tn` | run-pass | E1101; rewritten with the explicit read/move shape |
| `tests/access/slice_copy_owned_root.tn` | E1102 | E0801 first; marker updated |
| `tests/storage/explain_memory_named_view_escape.tn` | E5410 | E2510 (earlier); marker updated, CHANGELOG note |

**New fixtures.**

- Identity: `Foo<[i32]>` vs `Foo<Slice<i32>>` distinct instances/symbols; `size_of`/`align_of` 16/8;
  C names distinct.
- Empty/ZST: `[]` no alloc/free; a three-element ZST literal (see the spelling note below) stores a
  non-null sentinel, len 3, no alloc/free, and **runs three element drops**; `for x of []` zero
  iterations; `[][0]` bounds abort; `[].slice()` empty. **Spelling note:** `[Z; 3]` is not available
  for a `Z` with `ops.Drop` because the repetition requires `Copyable` (E5411); the fixture uses
  `[Z(), Z(), Z()]` (a zero-sized `Z` with a global counter), which has the same type `[Z]` and
  length 3 and exercises the same three drops. A `[Z; 3]` spelling would need a new E5411 exception,
  which this slice does not propose.
- Drop: `[H(1), H(2)]` drops elements in reverse and frees once (counting allocator); a `[H]`
  temporary in a `return` and in a `try ... else return` drops once at the end of the statement
  (A16-14/A54-16 crossing).
- Named owner: `let xs = [3,1,2]; sort(write xs); print(xs[0])` run-pass (write view, loan on `xs`);
  a `read` function over a named owner run-pass; `take(move slice_of_xs)` E5410 (the view would leave
  the owner); `let v: Slice<i32> = xs` run-pass (view with a loan); `let v: Slice<i32> = [..]` E5410
  (literal temporary).
- Temporary loans: `len(head([1,2,3]))`, `len(head([1,2,3])) == 0` and passing `head([..])` to a
  function returning a non-view value (`usize`/`bool`) are legal; `let v = head([1,2,3])` E5410;
  `let v = f(g([1,2]))` E5410 when both can carry the view; `print(head([..]))` legal; a literal
  `[T]` at a `write`/`move Slice` parameter E5410; `let v: Slice<T> = [..]` E5410.
- Compound scopes (each with an `H` destructor and a drop count): `for x of head([H(1), H(2)]) { ... }`
  (temporary through the loop, drops after it); a `match`/`if (let v = ...)` whose scrutinee is an
  `Optional<Slice<H>>`/enum payload (temporary through the selected arm/branch, drops after it; a bare
  `Slice` is not a match domain); `while (len(head([H(1)])) > 0)` with a counter (temporary per
  condition evaluation, drops per iteration).
- Closure capture: a non-escaping closure borrows the `[T]` owner (Phase 17 capture); an escaping
  closure captures it by value and the owner is moved; a short pair of fixtures.
- Struct field: a struct with a `[T]` field is non-`Copyable`; the measured flip already included
  these values (only the five fixtures changed), so the field effect is known and pinned.
- `String`: `let s: String = \`x${n}\``; exact capacity (allocation/resize count); failing allocator
  aborts; `let s: string = ...; let t: String = s; print(s)` legal and the source is not released;
  a fresh template source is released; counting allocator allocs == frees.
- No-GC: `let xs = [1,2,3]` run-pass (alloc == free); `let s: String = template` run-pass; a
  collection/return of an owned value run-pass; an array whose element is the template `` `x${n}` ``
  E2005.
- Const/static/global: local `const` E4503; `static let`/global E4510 `HeapView`.
- ABI: `extern(public)` `[T]` parameter and result E5308; `Slice<scalar>` unchanged; `unknown`
  rejects both `[T]` and `Slice<T>`.

**Existing gates.** `tests/no_gc` stays green after slice 1; all nine `projects/ecs-tn` benchmarks
give the same output collecting and `--no-gc`; the manual examples verify.

## 11. Implementation slices

### Slice 0 - specification

CHANGELOG first; Phase 54 rev 17, Phase 03 rev 37, Phase 16 rev 15, Phase 20 rev 11, Phase 41 rev
17, Phase 45 rev 22, Phase 50 rev 110; README/IMPLEMENTATION_PLAN/status synchronized. No Rust.

### Slice 1 - type split, conversion and E5410 (implemented 2026-11-20)

Atomic by necessity, with three measured checkpoints so a red intermediate state has a return point:

- **Checkpoint A - identity and type model.** `OwnedSlice` distinct identity; literals owned;
  `Slice` no drop and move-only; the copy/drop table; layout/ABI; empty/ZST (including the
  `len` element drops); drop glue; backends and GC descriptors; pointer-free and `unknown`; instance
  keys. Gate: `cargo check --workspace --all-targets` green and the new type-level unit tests.
- **Checkpoint B - conversions and loans.** Implicit `[T] -> Slice<T>` at §5.9 for a **named** owner
  (`read`/`write` with a loan; `move` E5410) and for a **literal** temporary (the loan rule of §7.1,
  including the compound-scope cases); ABI rejections. Gate: the targeted fixtures, including the
  named-owner, compound-scope, ZST and closure fixtures.
- **Checkpoint C - corpus migration and gates.** Migrate the corpus; the minimal no-GC change
  (the `[T]` literal is not an E2005 candidate; its `Format`/`Clone` elements still are); run the full
  gates including `tests/no_gc`; record the baseline/negative control. Measured: the full split left
  **107 failing fixtures / 95 files** (184 single-line literal-to-view sites, plus the access-model
  fixtures that assumed the deferred `Copyable` view). The automated pass inserted a named owner and
  kept the view spelling; the remaining cases were migrated by hand. The access fixtures that require
  view copies now pin the move-only or conservative rule and carry the `G12-G14` note.

The `[T]`/`T.PointerFree` unscanned-block optimization is **not** in slice 1; it is recorded as a
performance follow-up in §12.

**As built (2026-11-20).** Corpus **2249 passed, 0 failed**; `tests/no_gc` **40/40**; workspace nextest
**1963/1963**; the probe `A54-11` changed from `accepts` to `rejects:E0801` and G11 is closed in
`docs/ledger/closed.tsv`. The implementation adds the `TyKind::OwnedSlice` identity, the `[T]` drop
(reverse elements + block, empty null/0, ZST sentinel), the named-owner conversion with a loan, the
literal-loan E5410 at let/return/store/argument/tail, the compound temporary scopes (`for`, `match`,
`if let`, `while let`), the public-ABI E5308 arms, the C-backend names/descriptors and the no-GC level 2
(owned literal/binding/field/collection/argument/return legal; `Format` elements and view arguments
E2005). A call-result owner (an owned `[T]`, or a tuple/array/optional/result/struct carrying one) is
its own root in the view analysis, so a view of it that outlives the statement is E5410 (and moving it
under a live view is E1103); the aggregate drop glue never frees a `string` field - the explicit no-GC
clone release is emitted only by `Stmt::Drop`. Replacing the whole owner while a view is live is a
conflicting write (**E1101**, `slice_store_owner_e1101`), including a call-result aggregate
(`slice_store_call_owner_e1101`); after the view's last use the store is legal
(`slice_store_owner_after_use`). The no-GC emitted-code assertion is per function: two mutually exclusive
arm literals may share the join drop (`tests/no_gc/owned_arms.tn`), and a function that returns the owning
aggregate may leave the release to the caller. Recorded limits: the frozen C backend keeps the shared
`Slice | OwnedSlice` glue and its own descriptor model; a plain `while` condition temporary drops after
the body; a view-carrying call result is assumed to derive from every view argument (the
`pick(xs, [1, 2])` conservative E5410).

### Slice 2 - `string -> String`

- Annotated `let` conversion; `String.with_capacity(len)` + internal aborting
  `push_bytes_unchecked`; fresh-source release only; named source untouched; counting-allocator
  tests.

### Slice 3 - no-GC level 2 and the remaining verification

- The level-2 fixtures (owned binding/field/collection/argument/return; literal elements E2005; the
  `String` binding); `projects/ecs-tn` under `--no-gc`; the full gates, `check_status.py`,
  `audit_consolidate.py`, `reverify_gaps.py`, the ledger/decision record of §12.

Each slice runs fmt, clippy `-D warnings`, nextest, the corpus, the applicable `tests/no_gc` and the
manual examples; slice 1 and 3 also run the ECS benchmarks and the status/audit/reverify gates.

## 12. Risks and open items

- **Identity migration (~80 match arms).** The compiler is the audit: every `TyKind::Slice` arm must
  decide owner or view; the instance-key test catches a text-based mangling. The C backend stays
  minimal and E9003 for the unrepresentable.
- **Temporary-loan analysis.** The new E5410 fixtures plus the negative control are the guard. The
  `returns_receiver_view` behavior for a free function with an argument is the hazard; the loan mark
  must travel through the conversion and through nested calls.
- **Empty/ZST ABI.** The non-null sentinel and the no-dereference rule have their own fixture; the
  public-ABI "null with len > 0" check is the oracle.
- **`String` allocation.** Exact capacity and the aborting push are measured by a counting allocator;
  the fresh/named source split is the safety case.
- **E5410 emitter.** The new fixture is expected to keep the code emitted; the CHANGELOG and
  `check_status.py` record the measured outcome. The `explain_memory_named_view_escape` change to
  E2510 is an earlier diagnostic, not a lost rule.
- **OPEN-54-B1-1 - allocator asymmetry.** `[T]` allocates through `tn_alloc`/`tn_alloc_desc`, not the
  `@global_allocator` facade; `String.new`/`with_capacity`/library owners use the facade. A global counting allocator
  does not observe `[T]` literals. Accepted for this slice. Reopen on the first `Array<T> -> [T]`
  conversion, or when a program's global allocator must observe `[T]` literals. Recorded as a
  decision row (phase 54 §10 / audit), not left as an omission.
- **Concurrent revisions.** The testing/timing round already moved Phase 20/03/50; the 54-B1
  revisions are applied on top, never by replacing their text.
- **Frozen C backend glue (recorded, not fixed).** The C backend keeps the pre-split shared
  `Slice | OwnedSlice` drop glue (it has no `needs_drop_of` early return), so a `Slice<T>` view
  stored in an aggregate gets a static release in the emitted C. This is unobservable today: the
  collecting runtime's `tn_dealloc` is a no-op, and `--no-gc` refuses the C backend (**E9003**).
  LLVM is the gate (ENG-5.3); the divergence is recorded rather than fixed in the frozen backend.
- **`while` condition temporary scope (recorded).** The `for` operand, `match`/`if let` scrutinee
  and `while let` scrutinee now end their droppable temporaries at the construct (Phase 16 §5.1);
  a plain `while (e)` condition temporary is scoped to the loop iteration and drops after the
  body, not before it. Observable only through a destructor's timing; the per-evaluation rule
  holds, and narrowing the scope is separate work (it needs a condition-only MIR scope).
- **Conservative literal loan through a call result.** `expr_carries_literal_loan` assumes a
  view-carrying call result may derive from any view argument, so a callee that returns a named
  owner while also receiving a literal view (`pick(xs, [1, 2])` returning `a`) is rejected
  **E5410**. Conservative and accepted for this slice; narrowing it needs the checker-visible
  return-alias summary.
- **Aggregate-return loan (pre-existing, recorded as A41-14; closed 2026-11-25).** A view of a `read` array
  parameter stored in an aggregate and returned by value (`function makev(read a: [i64]): V {
  return V { s: a }; }`) is not registered as a loan: the caller can rebind the owner and read
  the released block (under `--no-gc`, a stale value). The return is a fresh constructor, so
  `ReturnAliasMap` contributes nothing and `CallSigs` has no signature. Not caused by 54-B1's
  call-result root. Closed by a second return-flow map that follows aggregate constructors
  (`queries::return_view_params`), used by `call_signatures` for a return type that holds a slice;
  moving the owner while the aggregate lives is E1103 (probe `A41-14`).
- **Atomic blocks (performance follow-up).** A `[T]` whose element is `T.PointerFree` could allocate
  an unscanned block through `tn_alloc_desc` with the bytes descriptor, as `Array<T>` already does.
  Recorded as a performance follow-up, not part of slice 1.
- **ZST repetition conflict.** `[Z; 3]` for a `Z` with `ops.Drop` is E5411 (the repetition requires
  `Copyable`); the ZST fixture uses the three-element literal `[Z(), Z(), Z()]`, which has the same
  type and length. A ZST exception to E5411 is not proposed here.
- **Closure capture.** `[T]` is move-only, so an escaping closure captures it by value (Phase 17) and
  the owner is moved; a non-escaping closure borrows it. The pair of fixtures pins the behavior.
- **Struct field effect.** A struct with a `[T]` field is non-`Copyable`; the measured flip included
  these values and passed, so the cost is known; no extra rule is needed.
- **Not this slice.** `Slice<T>: Copyable` and the full E5410 model (G12-G14); 54-B2 (`Array<T>`
  source migration and the `Array<T,N>` alias); zero-copy `String` adoption; a `String` formatting/
  printing protocol (a bound `String` is storage/mutation; printing a template stays level 1);
  `[T]` growth; the unscanned-block optimization; the frozen C backend's no-GC mode; freestanding.

## 13. Acceptance

- The five migrated fixtures and all new fixtures pass, including the named-owner, `move` E5410,
  compound-scope, ZST-drop and closure-capture cases; the corpus is green at the new count.
- `tests/no_gc` is green after slice 1 and after slice 3; the ECS benchmarks give identical output
  collecting and `--no-gc`.
- The negative controls above fail before the fix and pass after it (documented in the slice entry).
- `check_status.py`, `audit_consolidate.py`, `reverify_gaps.py` and the manual examples agree.
- The phase revisions (including Phase 41 rev 17 and Phase 45 rev 22) and the CHANGELOG describe
  exactly what is implemented; OPEN-54-B1-1 is recorded in the ledger/audit.
