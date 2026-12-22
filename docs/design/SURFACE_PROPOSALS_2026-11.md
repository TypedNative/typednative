# Surface proposals, 2026-11: entry cost and room to grow

> **Status:** Design record, 2026-11-09. Every decision below is **Proposed**; nothing here changes a frozen phase by itself. It continues the `S<nn>` series of [`SURFACE_DECISIONS.md`](SURFACE_DECISIONS.md) (S01-S12) and follows its rules: a decision becomes Accepted only when the owner says so, and an Accepted decision that changes a normative rule follows the spec-change workflow of `AGENTS.md`.
> **Source:** a review of `manual/` (pages 01-10) against other languages, 2026-11-09. The manual is derived, so each claim was **checked against the compiler** (`target\debug\tn.exe`, `main` @ `98b8104e`, `tn check` unless a row says `tn run`) before it entered this file. Section 6 lists the probes.
> **Scope:** the user-visible surface and its learning cost. Semantics stay in `docs/plans/`.

## 1. Goal and the test applied

The stated goal is a language that is **easy to enter and able to grow**. `TEACHING_LAYERS.md` (S12) already defines the entry: layer 0 is `let`, `function`, `struct`, control flow, `T?`, `Result`, templates and arrays, with automatic memory.

The test applied to every finding is therefore: **does a layer-0 program force a concept of a later layer on the reader?** A finding that does is an entry cost. A finding that makes a library unable to change without breaking its users is a growth cost. Everything else was left out.

## 2. Earlier decisions this record does not reopen

The review raised these points before reading the S-series. They are already decided and are recorded here only so they are not raised again.

| Point raised | Already decided by | Position here |
|---|---|---|
| `for` has no parentheses while `if`/`while`/`match` do | S05 (keep) | Not reopened |
| `managed` and `region {}` as syntax | S09 (keep, measured) | Not reopened |
| `let local` / `let reduce … with` | S11 (keep, measured) | Not reopened |
| `try … else` is verbose; a bare `try e` could propagate | S10 (keep; revisit when `std.fs` and `std.process` land) | Not reopened. S10 measured 54% of each fragment as error plumbing; that number is the argument to bring when its trigger fires |
| `T.NeedsDrop` and `T.needs_drop()` both exist | A3 (property style is canonical); alias retirement is Deferred with a trigger | Not reopened |
| `Array<T, N>` alias of `[T; N]` | S08 (accepted alias), A54-02 (implemented) | Not reopened; S19 below touches only iteration |
| Unknown attributes are accepted | registry row 11 (preserved by default) | Not reopened; S24 adds a typo warning only |
| Re-exports are unsupported | recorded in `docs/design/README.md` | **Reopened** as S22, with a growth argument |
| `==` on classes | Phase 25 rev 5 (identity is `address_of(a) == address_of(b)`) | **Partly reopened** as S18 |

## 3. Validated claims

| ID | Claim | Verdict | Evidence (section 6) |
|---|---|---|---|
| C9 | A parameter with no access word borrows | **False.** It takes the value: a non-`Copyable` argument is moved | `show(s); show(s)` with `function show(s: string)` is E0801 (`r_str_param`); the same for a class handle (`q_class_arg`) |
| C10 | A class handle is shared by assignment | **False in the compiler.** `let b = a` moves the handle | `let a = Node(1); let b = a; print(a.v)` is E0801 (`p_class_copy`); `Pair(n, n)` is E0801 (`q_class_two`). Phase 25 §5.1 says assignment and parameter passing *copy* the handle. `let read b = a` does share it (`q_class_read`) |
| C11 | `let` is immutable and `let write` makes it mutable | **False.** A plain `let` is reassignable and accepts `write self` methods | `let x = 0; x = 1` and `let xs = Array<i32>.new(); xs.push(3)` pass (`p_let_mut`, `p_let_push`). No probe found a program that needs `let write` |
| C12 | A `let read` binding cannot be written | **False for a `write` argument** | `let read r = 1; bump(r); print(r)` compiles and prints `2` under `tn run` (`r_read_write`) |
| C13 | `==` works on a struct, at least through `Equatable` | **False.** | `a == b` on a struct is E0301 with or without `P implements cmp.Equatable` (`p_struct_eq`, `q_eq_impl`) |
| C14 | `for` iterates a library collection | **False for `Array<T>`.** | `for v of xs` with `xs: Array<i32>` is E2401; `xs.iter()` and `xs.slice()` work (`p_for_array`, `q_for_iter_arr`). A user type with `next(write self): T?` is iterable (`p_for_iter`) |
| C15 | A struct declares its methods in its body | **False.** | `struct P { x: i32, function get(…) … }` is E0002 (`p_struct_method`) |
| C16 | An optional has one extraction spelling | **False: three compile.** | `if (let v = o)`, `some => …` and `some(w) => …` (`p_iflet`, `manual/examples/control.tn`) |
| C17 | A negative integer is a pattern | **False.** | `-5 => …` is E0002 "a negative integer is a pattern only as a range bound" (`p_negpat`) |
| C18 | Methods of a standard-library type come with the type | **False.** | `manual/examples/calc_host.tn` needs six imports for `std.dynlib`; `core.iter.IteratorMethods` and `std.sync.SharedMethods` are separate imports (Phase 48 §5.6) |

Claims of the review that the compiler **refuted**, and that are therefore manual errata (section 5), not proposals: a `match` arm body may be a plain expression (`0 => "zero",` passes, `p_match_expr`); `if let p = e` without parentheses is already E0014 and `Variant(p)` without the dot is already E4601 (`r_shims`), so no legacy shim is left to remove.

## 4. Decisions

Ordered by how much of the entry cost each one removes.

| ID | Decision needed | Status | Options | Recommendation | Phases touched |
|---|---|---|---|---|---|
| S13 | What a parameter with no access word means (C9) | **Accepted 2026-11-11** | (a) keep: it takes the value; (b) it is `read`, and consumption is always spelled `move` | **(b).** A parameter is already a `read` binding that cannot be reassigned (E0305, Phase 03 rev 27), so the only thing by-value passing adds is that the caller silently loses a non-`Copyable` argument. With (b) a layer-0 program never meets E0801 at a call, `move` becomes the single visible mark of consumption, and `manual/05` §5.3 ("`read` (the default for a parameter)") becomes true. Swift, Hylo and Mojo all default to a borrow. Measure first: count the functions in `tests/**` and the embedded library that rely on an unmarked parameter consuming its argument | 03, 09, 11, 12 |
| S14 | Whether a class handle is copied or moved (C10) | **Accepted 2026-11-11** | (a) follow Phase 25 §5.1: a handle is `Copyable`, the object is shared; (b) keep the compiler and change §5.1 | **(a).** The object is collector-managed, so a second handle costs nothing and is the reason to choose `class` over `struct`. Today the one type whose purpose is sharing cannot be shared without `let read`. This is a specification/compiler disagreement first: record it in the ledger with a probe before choosing. `Copyable` for a class also has to be settled against Phase 47 (`ThreadShareable`) | 25, 36 |
| S15 | The mutability vocabulary of a binding (C11, C12) | **Accepted 2026-11-11** | (a) state the rule as built: `let` is a mutable owner, `let read` an immutable one, `const` a folded constant; stop teaching `let write`; (b) make `let` immutable and add a mutable form | **(a)**, plus fix C12, which is a defect: a `let read` binding must not be accepted as a `write` argument. Option (b) is the Rust/Swift shape but would touch every fixture; the cost is not justified while (a) is coherent. What `let write` adds over `let`, if anything, must be written down in Phase 11 or the form removed from library examples (`manual/09` uses it for every collection) | 03, 11 |
| S16 | A mark at the call site for a `write` argument | **Accepted 2026-11-11** (option `c`) | (a) none (today: `bump(n)` changes `n`); (b) required `bump(write n)`; (c) accepted and checked when present, with a lint for its absence | **(c), implemented 2026-11-11** - Phase 11 rev 5 §5.8 and Phase 01 rev 18: `bump(write n)` is accepted, a mark the callee does not back is **E1004**, and an unmarked argument to a `write` parameter is the lint **W1101** (on by default). Requiring the mark (b) stays a later decision and is a migration, not a switch: 56 functions take a non-receiver `write` parameter and about 417 call sites in 252 of the 1915 fixtures pass to one, so the lint is the instrument that decides it. Receivers stay unmarked (`xs.push(3)`), and a tier-3 UFCS receiver is exempt from the lint because the language has no marked-receiver spelling | 01, 11, 12 |
| S17 | Whether `string` stays move-only | **Accepted 2026-11-12** (option `b`) | (a) keep; (b) an immutable `string` that is `Copyable` (shared buffer, collector-managed or static), with `String` as the mutable builder | **(b), implemented 2026-11-12** - the measurement was run after S13 and it confirmed the condition: of eight beginner string shapes, three still failed, and the worst was returning a `read string` parameter (**E2510**, "return the longer name"). `string` is now `Copyable` and `NeedsDrop = false` (Phases 03 rev 32, 16 rev 14, 28 rev 13, 45 rev 21, 50 rev 99): the buffer is allocator-owned and never freed per value, so a copy is a second handle, the same rule Phase 25 §5.1 applies to a class handle (S14). The throwaway measurement of the change was 47 of 1920 fixtures changing verdict, every one from "expected failure" to "accepted" and none a miscompile; the coverage of each rule was preserved by replacing `string` with a destructor-carrying value, a function value or a slice. This extends S07 (methods on the builtin `string`), it does not replace it | 03, 16, 28, 45, 50 |
| S18 | Operators and protocols (C13) | **Accepted 2026-11-12** (option `c`, landed in three increments: `==`/`!=` -> `Equatable.equals`; `<`/`<=`/`>`/`>=` -> `Comparable.compare`; `core.cmp.same` for a named identity test; Phase 50 revs 100-102, Phase 24 rev 24) | (a) keep: `==` is primitive-only; (b) `==`/`!=` resolve to `Equatable.equals`, `<` and friends to `Comparable.compare`, for a type that implements them; (c) (b) plus a named identity test for class handles | **(c).** The library already defines the protocols and `Map` already requires `Hashable`; the operators are the missing link. Identity stays a different question from equality, as Phase 25 rev 5 decided, but `address_of(a) == address_of(b)` reaches for a low-level name in layer 2 code; a `core` function (for example `same(a, b)`) keeps the rev 5 decision of no new operator. Arithmetic operators on user types are out of scope here | 03, 25, 50 |
| S19 | `for` over a library collection (C14) | **Accepted 2026-11-15** | (a) keep: write `xs.iter()` or `xs.slice()`; (b) `for` also accepts a type with `iter()` returning an iterator | **(b).** The loop already accepts a type with `next`; one more step makes every collection iterable without the user knowing which adapter to call. Consuming iteration (`for move`) stays with Phase 28 | 13, 24, 50 |
| S20 | How an extension becomes active (C18) | **Accepted 2026-11-16** (option `b`) | (a) keep Phase 48 §5.6: every pack is imported by name; (b) a pack declared in the **same module as its receiver type** is active wherever the type is imported; packs for a foreign type keep the explicit import | **(b).** The explicit import exists to make third-party extensions visible, and (b) keeps that. It removes the `*Methods` imports for a type's own methods, which is where the six-import header of `std.dynlib` comes from. Rust (inherent methods need no import) and Swift draw the same line. **(b) implemented 2026-11-16** as Phase 48 rev 15 (three conditions: the pack belongs to the receiver type's module, the calling module reaches that module by import, the pack is visible there), Phase 50 rev 103 and Phase 43 rev 16. Measured: 11 of the 13 library packs are same-module; 36 imports removed and 3 renamed, 5 foreign packs kept; `core.iter`'s adapters moved to `core.iter_adapters` so their opt-in survives (E5004 now names foreign packs only); an associated (receiver-less) method never needed activation, so the nine `std.dynlib` imports (`LibraryMethods` 5, `LibraryOpen` 4) were already inert; a consumer that imports only a re-exporting module imports the re-exported name. | 24, 43, 48 |
| S21 | Methods in a `struct` body (C15) | **Accepted 2026-11-15** | (a) keep: a struct has fields only; (b) allow `function` members, lowered to the anonymous extension of the type | **(b).** `class` accepts methods in its body and `struct` does not, which is a difference the reader has to memorize and that no rule explains. With (b) both forms read the same, and S20 covers the rest | 01, 24 |
| S22 | Re-exporting a name | **Accepted 2026-11-15** | (a) keep: imports are not transitive and nothing can be re-exported; (b) `export import a.b.Name;` re-exports one name; wildcards stay out | **(b).** This is the growth cost with the widest reach: without it, moving a type to another module breaks every importer, so a library's module layout is frozen at its first release. One-name re-export keeps the Phase 43 property that every name in scope is traceable to one line | 43 |
| S23 | One spelling for optional extraction (C16) | **Accepted 2026-11-12** (option `b`) | (a) keep three; (b) `if (let v = o)` for the conditional form and `some(v)` / `none` in `match`; the bare `some` binder becomes an error with a migration note | **(b), implemented 2026-11-12** - the rule already existed for user enums: **E4601** rejects a root binding whose name matches a variant of the scrutinee, in a `match` arm and in the conditional pattern. `T?` is compiler-known, so `some` is not in `enum_variants` and the check returned early, which is why both confusing forms compiled: `if (let some = o)` bound the payload to a variable named `some`, and `match (o) { some => ., none => . }` was an irrefutable binding. Both are E4601 now, with a note naming the two correct forms (`if (let v = o)`, `some(v)` in a `match`); no new diagnostic code was needed. The manual taught the confusing form as canonical (it now teaches one spelling per position) and the few sites that had compiled were migrated (one corpus fixture, two embedded hosts of the public-ABI tests, two manual examples), which is the whole migration cost. A binding named after its own constructor (`if (let some = o) { print(some); }`) is the form the manual taught first and the hardest to read. Follows the E3510/E3511/E3514 pattern: no coexistence | 46 |
| S24 | Typos in attribute names | **Accepted 2026-11-15** | (a) keep: silently preserved unless `--deny-unknown-attrs`; (b) a **warning** when an unknown attribute is within a small edit distance of a compiler-known one | **(b).** `@alignn(16)` and `@fast_maths` are accepted today and do nothing. The warning keeps the decision that library attributes need no declaration | 32, 36 |
| S25 | Where semantic switches live | **Accepted 2026-11-15** | (a) keep command-line flags `--partial-moves`, `--strict-memory`; (b) declare them per package in `package.tn.json` | **(b).** A flag that changes which programs are valid belongs to the code, not to the invocation: a dependency written for `--strict-memory` must be checked that way whoever builds it. `--partial-moves` should end as on or off for everyone when Phase 28 completes | 20, 28, 44 |
| S26 | Small pattern gaps (C17) | **Accepted 2026-11-15** | accept a negative integer literal as a pattern | **Accept.** `-5..0` is a pattern and `-5` is not; no rule explains the difference | 46 |

### 4.1 Order

S13, S14 and S15 decide what a binding and a call mean; S16, S17 and S23 depend on them. S20, S21 and S22 are independent of the first group and of each other. S18 and S19 are library-facing and can follow.

### 4.2 Not proposals: defects that outrank all of the above

`manual/10-status.md` lists D1-D5. D3 (a standalone block yields the zero value; a closure with a value-producing block body overflows the stack) and D4 (`for v of fixed_array` fails code generation) are layer-0 programs that fail. No surface decision here is worth more than closing them. C12 is a candidate for the same list.

## 5. Manual errata (Docs only)

Places where `manual/` disagrees with the compiler or with itself. None needs a decision.

**Status: applied.** Re-checked row by row against `manual/` on 2026-11-11 (the pages were
updated 2026-11-09…11, by the D1-D4 fixes and surface batches 1-3): every row below is
already correct in the page named, and `manual/examples/verify.ps1` passes. The table is
kept as the record of what was wrong, not as a TODO list.

| Page | Text | Fact |
|---|---|---|
| 01 §1.5, 02 §2.5 | `Ok`/`Err` are hard keywords | prelude names (S01); 01 §1.4 and 10 §10.2 already say so |
| 01 §1.7 | a file is items followed by top-level statements | E4314 (`p_toplevel`); 07 §7.1 is right |
| 01 §1.7, 04 §4.3 | `if let p = e { }` is accepted as a legacy shim | E0014 (`r_shims`) |
| 03 §3.13 | `internal` is module-private, the default is module-visible | reversed; 07 §7.3 is right (module < `internal` = package < `export`) |
| 03 §3.10 | "no program-exit drop pass" and, below, "Live for … program-exit drop" | one of the two |
| 04 §4.5 | iterable: `Range`, `Slice<T>`, `[T]` | also any type with `next(write self): T?` (`p_for_iter`) |
| 04 §4.6 | a `match` arm body is always a block | an expression is accepted (`p_match_expr`) |
| 04 §4.7 | `Name(p)` is accepted as a legacy variant pattern | E4601 (`r_shims`) |
| 04 §4.12, 09 §9.5 | a block-body closure crashes; `(write value) => { value += 2; }` is the `Shared` example | say which block bodies fail (the value-producing ones, if that is the boundary) |
| 05 §5.2, §5.7 | a class handle "moves" and "copying the handle shares the object" | C10; settle with S14 |
| 05 §5.3 | `read` is the default for a parameter | C9; true only after S13 |
| 09 §9.2 | `let write x = Type.new()` is needed for `write self` methods | a plain `let` works (C11) |
| 01 §1.6, 02 §2.2 | overflow is "checked in debug builds" / "traps" | state the release-build behaviour once |

## 6. Probes

Each probe is one file checked with `tn check` (or `tn run` where noted) on 2026-11-09. They are quoted here because they are not fixtures yet; a decision that is accepted should turn its probes into `tests/**` fixtures, and C10 and C12 into ledger probes.

```tn
// r_str_param: E0801 at the second call
function show(s: string): void { print(s); }
function main(): void { let s = "hi"; show(s); show(s); }

// p_class_copy: E0801 at `a.v`
class Node { v: i32, }
function main(): void { let a = Node(1); let b = a; b.v = 5; print(a.v); print(b.v); }

// q_class_arg: E0801 at the second call
function show(n: Node): void { print(n.v); }
function main(): void { let a = Node(1); show(a); show(a); }

// q_class_two: E0801 at the second `n`
struct Pair { a: Node, b: Node, }
function main(): void { let n = Node(1); let p = Pair(n, n); print(p.a.v); }

// q_class_read: passes
function main(): void { let a = Node(1); let read b = a; print(a.v); print(b.v); }

// p_let_mut, p_let_push: pass
function main(): void { let x = 0; x = 1; print(x); }
function main(): void { let xs = alloc.array.Array<i32>.new(); xs.push(3); print(xs.len()); }

// r_read_write (tn run): prints 22
function bump(write x: i32): void { x = x + 1; }
function main(): void { let read r = 1; bump(r); print(r); let write w = 1; bump(w); print(w); }

// p_struct_eq, q_eq_impl: E0301 "`==` is not defined for the struct type"
struct P { x: i32, }
P implements cmp.Equatable { function equals(read self, read other: P): bool { return self.x == other.x; } }
function main(): void { let a = P(1); let b = P(1); print(a == b); }

// p_for_array: E2401;  q_for_iter_arr: passes
function main(): void { let write xs = alloc.array.Array<i32>.new(); xs.push(3); for v of xs { print(v); } }
function main(): void { let xs = alloc.array.Array<i32>.new(); for v of xs.iter() { print(v); } for w of xs.slice() { print(w); } }

// p_for_iter: passes
struct Count { n: i32, }
extension Count { function next(write self): i32? { if (self.n >= 3) { return none; } self.n = self.n + 1; return self.n; } }
function main(): void { let write c = Count(0); for v of c { print(v); } }

// p_struct_method: E0002 "`function` is a reserved word; expected field name"
struct P { x: i32, function get(read self): i32 { return self.x; } }

// p_iflet: passes
function main(): void {
    let o: i32? = 5;
    if (let v = o) { print(v); }
    match (o) { some(w) => { print(w); }, none => { print(0); }, }
}

// p_negpat: E0002
function main(): void { let n = -5; match (n) { -5 => { print(1); }, else => { print(0); }, } }

// p_match_expr: passes
function main(): void { let n = 0; let s = match (n) { 0 => "zero", else => "other", }; print(s); }

// p_toplevel: E4314
function main(): void { }
print(1);

// r_shims: E0014 at `if let`, E4601 at `Filled(n)`; `for i in` is accepted
enum Slot { Filled(i32), Empty, }
function main(): void {
    let o: i32? = 5;
    if let v = o { print(v); }
    for i in 0..2 { print(i); }
    let s = Slot.Filled(1);
    match (s) { Filled(n) => { print(n); }, else => { print(0); }, }
}
```

## 7. What was not checked

- No measurement was run for S13; its recommendation asks for one before acceptance (the decision of 2026-11-11 was taken on the produced-fixture evidence of the audit instead).
- S16's measurement was run on 2026-11-11, before the decision: 56 functions with a non-receiver `write` parameter, about 417 call sites in 252 of the 1915 fixtures (a static, name-based count; the exact number is the W1101 report itself).
- S17's measurement was run on 2026-11-12, after S13 landed: eight beginner string shapes, three still failing (`let b = a`, a string into a struct, returning a `read string`); a throwaway flip of the two predicates changed 47 of 1920 fixtures, all from "expected failure" to "accepted".
- S23's measurement was the spelling inventory itself: three conditional binder spellings and the `match` binder compiled for `T?`, while the enum rule (E4601) already rejected the same shape for a user enum. No beginner-error measurement was run for it; the accepted option is a naming rule, not a capability.
- Decided and implemented 2026-11-12 (follow-up of S23): `match (o) { .some(v) => . }` (leading dot) compiled, but measuring the whole dotted family showed it was half a spelling - `.some(v)` / `.Ok(v)` selected the present payload and `.none` / `.Err(e)` never covered their value (`E0311` said the arm was missing), and `tn fmt` rewrote `some(v)` as `.some(v)`. The leading `.` is now the **user-enum** spelling only: `.some`/`.none`/`.Ok`/`.Err` in a pattern are the new **E4614** (Phase 46 rev 27), with a note naming `some(v)` / `none` / `Ok(v)` / `Err(e)`.
- S14 was compared with Phase 25 §5.1 only. Phase 25's later revisions and Phase 47's thread properties were not read in full.
- S20 and S22 were derived from Phase 48 §5.6 and Phase 43 as the manual and `docs/design/README.md` describe them, not from the phase texts.
- The prelude contents (which names are global, which need an import) were reviewed and left out: the review had an opinion and no evidence.
