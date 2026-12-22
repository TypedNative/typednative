# Consuming tuple unpack: `let move (a, b) = e`

> **Status:** Design draft, 2026-11-29, **not normative**. It changes no frozen phase document; every rule below needs its own CHANGELOG entry and revision first (section 6).
>
> **Origin:** the `std.net` split. `split(move self): Result<(TcpReadHalf, TcpWriteHalf), NetError>` cannot be consumed by a caller today, so `std.net` ships a run-time-checked carrier (`TcpSplit` with `take_reader`/`take_writer`, Phase 51 rev 43). Research: `reports/Desestruturação segura de valores com Drop.md` and the notes in `research_notes/Desestruturação segura de valores com Drop/` (repository state with reproductions, prior art, candidate designs, split API survey). A second agent reviewed the first proposal and changed its first slice; this document records the merged result.
>
> **Reads:** Phase 28 (partial and consuming moves, sections 5.7, 10, 11, 13.6), Phase 16 (drop and ownership), Phase 41 (borrowed returns; views composed in aggregates), Phase 46 (patterns), Phase 03/09 (binding vocabulary S15: `let` owner, `let read`, `let write` view, `let move` consumes), `crates/hir/src/lower.rs` (pattern lowering), `crates/mir/src/lower.rs` (`try_field_move`, E2509/E2510), `crates/analyses/src/mir_ownership.rs`, `mir_drops.rs`.

## 1. Problem

Verified on the compiler (research notes, `repo_state_and_repros.md`):

- `let (a, b) = mk();` with a tuple of two `Drop` values compiles with no flag and each value drops exactly once, in reverse order. The bound names are **read aliases** of the tuple temporary, which stays the single owner.
- Any attempt to consume a leaf gives E2510 (`eat(a)`, `return a`, `let move c = a`). `let (move a, move b) = ...` is E2510 anchored at 1:1; in `match` it is E0011, and E2509 with `--partial-moves` ("tuple partial moves are not supported").
- Tuple elements are outside the Phase 28 slice by scope (the ownership model has only `Field`, `Payload` and `Index` projections), not by a soundness hazard: a tuple cannot declare a destructor. Moving out of a type that declares `Drop` stays E2509 for the reason Phase 28 13.6 gives (the destructor assumes intact fields; compare Rust E0509 and Swift SE-0432).

## 2. Decision: explicit whole consumption

```
// New: consumes the whole tuple; every component is bound or ignored; no --partial-moves.
let move (r, w) = try s.into_split() else ...;
let move (a, b) = t;          // t is an owner local; t is consumed

// Unchanged: borrowed bindings, the aliases of today.
let (a, b) = t;
```

The spelling is already recognised by the parser; the HIR destructuring path ignores the outer move intent and builds reads. The first slice gives it meaning for tuples only. No new keyword, no package switch, no new diagnostic code.

Not done by this slice (kept for the census, section 5): making `let (a, b) = rvalue` own its leaves implicitly. That would change existing programs and, with the LLVM-only restriction, could make old tuple programs stop compiling on the frozen C backend.

## 3. Rules of the first slice

1. **Scrutinee.** An owning tuple: an owner local (`move x` or the local named), or a call/`try ... else` result whose provenance gives ownership. The test is **ownership provenance**, not syntax: a function returning `read (H, H)` and a tuple literal holding `view(p)` are syntactic rvalues that do not authorise owning leaves (Phase 41 allows views inside aggregates). For such a source `let move (...)` is **E2510**, the existing borrowed-move rule; it is never silently accepted and never inert (unlike `let move t = view(p)` today, which only marks).
2. **Pattern.** Irrefutable, tuple containers only (nested tuples allowed), every component covered: a name, `_`, or a nested tuple pattern. `Copy` leaves follow the current copy rules.
3. **Destinations.** Each named leaf is a fresh owner local. A `_` leaf (including a whole sub-tuple) becomes a **hidden owner kept until the end of the scope**, so the observable drop order stays the current reverse order; destroying it immediately would change behaviour.
4. **Atomicity.** One MIR statement, `Stmt::UnpackTuple`: the source is consumed once, destinations are new, distinct and typed, and coverage is total. A sequence of take-statements plus a forget in one block is not a guarantee, because later passes may insert or reorder instructions; a single statement makes an intermediate state unobservable by a cancellation poll or a safepoint (ownership-transfer atomicity; no mutex and no CPU atomics are implied).
5. **Cost.** Liveness, ownership, drop elaboration, borrows, walkers, dumps (`--emit-mir`, `--explain-memory`), `mir_guard` and the LLVM backend must all recognise multiple destinations. Adding an arm to `produced_owned` is not enough.
6. **Backend.** LLVM only. The frozen C backend refuses the form with E9003.
7. **Drop types.** Moving a component out of a value whose type declares `Drop` stays E2509. A tuple never declares a destructor; having drop glue is not declaring one.

## 4. Prerequisite (S0): ownership transfer of parameters

Confirmed by two independent reproductions (O0/O2, with and without GC, and `--no-gc`): a local initialised from a `move` parameter never runs the value's destructor.

```
function consume(move q: H): void { let a = q; print("body|"); }   // prints body|end|, must print body|d3|end|
```

The control without `let a = q` drops once. Cause (to be confirmed in the fix): the recursive ownership classification does not treat a parameter without a defining rvalue as an owner, while the initial selection of obligations does, so the clear of the source's flag is not matched by an obligation on the destination. The unpack must reuse the corrected classification, including for tuples received by `move`. The fix is a separate gap (probe `OWN-MOVE-PARAM-REBIND`), not an exception for the new statement.

## 5. Plan

| Step | Content | Evidence |
|---|---|---|
| S0 | Fix the parameter rebind (section 4); probe `OWN-MOVE-PARAM-REBIND` flips; fixtures for rebind, reassign, branches, loops, `--no-gc`. Probe the 1:1 span of E2510 (`let (move a, move b)`). | Ledger probe closed; the whole suite. |
| S1 spec | CHANGELOG first, then revisions of the phases that own the rules (46 patterns, 28 moves, 16 ownership, 04/06 MIR statement as applicable), banners, README/IMPLEMENTATION_PLAN, status. | `check_status.py`. |
| S1 impl | `Stmt::UnpackTuple` through HIR, MIR, analyses and LLVM; `let move (…) = …` for tuples; provenance check; E9003 on the C backend. Tests: P1-P8 positive (rvalue call, `try ... else`, nested, `_`, `Copy` leaves, owner local, return/`break`/`continue`, overwrite a leaf and re-initialise the original), N1-N6 negative (read-tuple source, view inside a tuple, Drop-type container, partial coverage, refutable pattern, borrowed local), four negative controls (drop the forget, reorder hidden drops, disable the owned-place arm, allow named live locals), cancellation before and after (E4712), `try` with an error that has `Drop` and an `else` that produces another tuple. | `tn test tests`, `partial_moves_suite`, nextest, `reverify_gaps.py`, `check_status.py`. |
| S1b | `std.net`: add `into_split(move self): Result<(TcpReadHalf, TcpWriteHalf), NetError>` beside `split`/`TcpSplit`, which stay during the transition (Phase 51 revision, CHANGELOG first). | `crates/driver/tests/net_split.rs` extended. |
| S2 | `match`/`if let` with `move` tuple patterns, after the `Ok((a, b))` ICE (probe `PATTERN-RESULT-TUPLE-ICE`) is fixed on its own. | Probes. |
| S3 | Struct patterns and tuple partial moves under `--partial-moves`. | Separate design. |
| S4 | An owner-module `discard`/`consume self` for Drop types (Swift SE-0432 style), so std can drop the null-the-handle idiom. | Separate design. |

## 6. Decisions

Settled (owner, 2026-11-29): explicit consumption without a gate; implicit bindings stay read aliases; no new diagnostic code for now; the `TcpSplit` carrier stays during the transition; `into_split` is added beside `split`. Open: the implicit consumption of rvalues, to be judged after a compatibility census (existing fixtures that depend on borrow behaviour or drop order for droppable tuples); whether `--explain-memory` snapshots change; the spelling of design S4.
