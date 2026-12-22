# Crate review — `pretty`

## 1. Scope and metrics

| File | Lines | Role |
|---|---:|---|
| `crates/pretty/src/lib.rs` | 200 | `print_crate`, the `Printer` buffer + indent, 13 round-trip tests |
| `crates/pretty/src/expr.rs` | 327 | `print_expr` (all 25 `ExprKind` variants) with precedence-driven parenthesisation, literal/escape helpers, `expr_precedence`, `binop_str`/`unop_str` |
| `crates/pretty/src/stmt.rs` | 1022 | `print_item` (all 16 `Item` variants), `print_predicate`, `print_generics`, every declaration body, `print_type` (all 11 `TypeRefKind` variants), `print_block`, `print_stmt` (all 18 `StmtKind` variants), `print_else`, `print_pat` (all 9 `PatKind` variants), attribute/const-value printing |
| **Total** | **1549** | |

`docs/PROJECT_STRUCTURE.md` (Frontend table) lists exactly these three modules and the
responsibility "Canonical AST pretty-printer (`print_crate`; `--emit-ast`, re-parsable)". The
file list is accurate; **the "re-parsable" claim is false for ordinary input** — see §4
findings 1 and 2. `docs/IMPLEMENTATION_PLAN.md` §1.3 ("AST printer (seeds formatter)") is
accurate about the intent, and phase-01 §5.7 puts comment re-attachment out of scope for this
printer, which matches the code.

## 2. Responsibility and API surface

Consumes `ast::Crate` and produces a `String`. One public entry point: `print_crate`
(`lib.rs:12`). Everything else is `pub(crate)` on `Printer`
(`lib.rs:26-51`), so no consumer can drive a partial print — the same clean boundary the
parser has.

Callers: `crates/driver/src/pipeline.rs:300` (`tn fmt`) and
`crates/driver/src/pipeline.rs:899` (`--emit-ast`). Both feed the output straight back to the
user (and `tn fmt --write` overwrites the source file), so every fidelity defect in this crate
is user-visible as corrupted source.

Design: a single growing `String` plus an `indent: usize` with 4-space steps
(`lib.rs:43-48`), `write`/`newline` as the only primitives. No arena, no visitor, no
trivia — the printer is a pure function of the AST.

## 3. Architecture and design assessment

**Round-trip fidelity.** The mechanism is a `parent_prec: u8` parameter threaded through
`print_expr` (`expr.rs:8-13`) against `expr_precedence` (`expr.rs:259-285`), which mirrors the
parser's binding-power table exactly (`crates/parser/src/lib.rs:320-342`): `a + b * c`
prints unparenthesised and `(a + b) * c` prints parenthesised, because `Binary` passes `prec`
to the left and `prec + 1` to the right (`expr.rs:18-22`). Range and assignment both sit at
level 0 (`expr.rs:261-262`), matching the parser's layering. Prefix operators pass their own
precedence (`expr.rs:26`) so `- -a` round-trips. The 13 tests assert idempotence
(print → re-parse → print) on every form they cover, which is the right property and the
strongest part of this crate.

**Completeness across node kinds.** Genuinely complete: every `ExprKind` (25),
`StmtKind` (18), `PatKind` (9), `Item` (16) and `TypeRefKind` (11) variant has an arm, and the
matches are exhaustive without a catch-all — a future variant cannot be silently dropped.
Note this completeness is exactly what the missing `ast::visit` walkers would have made
cheaper to verify.

**Escaping.** `escape_string`/`escape_char`/`escape_template_text` (`expr.rs:287-327`) are
inverse to the lexer's scanners for the delimiters that matter (`"`, `\`, `` ` ``, `$`, `'`),
so a template containing a backtick or `${` re-lexes as text rather than as structure.

**Formatter seeding.** It cannot seed a formatter for the thing a formatter exists for:
comments. `print_crate` never sees trivia (`crates/parser/src/lib.rs:64` discards it), so
`tn fmt` deletes every comment. Phase-01 §5.7 and its open decision ("Exact pretty-print
comment placement (finalized in Phase 29)") put that out of this crate's scope, but the
PROJECT_STRUCTURE claim that this crate "seeds the formatter" should say "seeds the
formatter's *code* layout". See §4 finding 5.

## 4. Findings

`[P1] Qualified type paths print `::`, a separator the language removed — crates/pretty/src/stmt.rs:557`

> **COORDINATOR VERIFICATION (2026-10-11): CONFIRMED, with one correction.** A fixture
> containing `import alloc.allocator;` and `struct Holder { layout: allocator.Layout, }`
> run through `tn fmt` prints `layout: allocator::Layout,`. Since `.` is the only path
> separator (`::` is rejected with E3510 per the roadmap's T0.3), the formatted output is
> not re-parsable. Correction to the review's framing: the second half of this defect
> (the `ExprKind::TypeApply` arm at `crates/pretty/src/expr.rs:42`, which writes `::<`)
> is **dead code** — `grep TypeApply crates/parser/src/*.rs` returns no construction
> site, so a parsed program never carries that node; `size_of<Box>()` round-trips
> correctly through `tn fmt`. Only the `TypeRefKind::Path` multi-segment arm
> (`stmt.rs:554-558`) is reachable. The `--emit-ast`/`tn fmt` non-parsable result stands.

`print_type`'s `Path` arm joins segments with `self.write("::")` (`stmt.rs:554-570`).
Phase-01 rev 2 froze "`.` is the only path/member separator; `::` is removed from the
surface" (frozen decision 11), and the parser actively rejects `::<…>` with E3510
(`crates/parser/src/expr.rs:328-345`). Consequence: any module-qualified type — which is the
normal way the standard library is spelled, e.g. `allocator.Layout` in
`tests/layers/alloc_allocator_surface.tn:13`, `string.String` in
`tests/layers/alloc_encoding_text.tn:77`, `extend_owner.Counter` in
`tests/modules/extend_not_imported.tn:8` — is emitted as `allocator::Layout`, and re-parsing
that yields E0002 at the first `:` because `parse_type_primary` stops the path at a non-`.` token
(`crates/parser/src/pat_ty.rs:276-281`). So `--emit-ast` and `tn fmt` produce output that does
not compile for a large fraction of the corpus, breaking phase-01 §4's postcondition
("`pretty(parse(text))`, when re-parsed, yields an AST equal modulo spans/ids") and DoD 3.
Fix: `self.write(".")` — one character — and add a round-trip test with a two-segment path.

`[P1] Declaration attributes are dropped everywhere except `enum` — crates/pretty/src/stmt.rs:386`

`print_attributes` exists (`stmt.rs:410-426`) and is called from exactly one place:
`print_enum` (`stmt.rs:454`). `print_struct` (`stmt.rs:386-404`), `print_fn`
(`stmt.rs:486-534`), `print_class` (223), `print_distinct` (15), `print_const` (31),
`print_global` (43), `print_field` (250), `print_variant` (472) and `print_method` (347) never
call it. The doc comment two hundred lines above states the opposite intent — "dropping it
here would silently change the ABI on `tn fmt`" (`stmt.rs:406-409`) — and there is a test for
the enum case only (`lib.rs:190`). Concrete scenarios from the shipped corpus:
`@repr(packed) struct Packed` (`tests/vectors/layout.tn:6-10`) formats to `struct Packed`
and changes the layout of every `Packed` value; `@align(16) struct Aligned`
(`tests/vectors/layout.tn:17-20`) loses its alignment; `@align(64)` on a field
(`tests/vectors/align.tn:17`) disappears; `@fast_math function poly`
(`tests/target/fast_math_args.tn:3-6`, a compile-fail fixture for E3303) formats into a
*running* program; `@repr(C) struct …` in `tests/ffi/aggregate_by_value.tn:5` loses the C
layout. Fix: call `print_attributes(&decl.attributes)` at the head of each of the eight
declaration printers (and `print_variant`), and add a round-trip test per attribute-carrying
declaration kind.

`[P2] `trusted` and `async` modifiers are dropped from printed declarations — crates/pretty/src/stmt.rs:486`

`print_fn` emits `meta` (`stmt.rs:487`) and `extern(…)` (`stmt.rs:490-497`) but never
`decl.is_trusted` or `decl.is_async`; `print_method` emits `virtual`/`override`
(`stmt.rs:348-353`) but never `method.is_trusted`. Both flags are load-bearing downstream:
`resolve/src/lower.rs:797` and `ty/src/check.rs:4729` count trusted declarations, and
`resolve::check_trusted(opts.deny_trusted, opts.trusted_budget, …)` gates a build
(`crates/driver/src/pipeline.rs:887-893`). So formatting `trusted function count_from_handle`
(`tests/layers/alloc_interface_parts.tn:16`) removes the very modifier a `--deny-trusted` build
is auditing, and `async function` loses its suspension contract silently. Fix: emit `"trusted "`
and `"async "` before `function ` in both printers, gated on the flags, and add idempotence
tests for `trusted function`/`async function`/`override`/`virtual`.

`[P2] `parallel` executor options and the `parallel for` form are dropped — crates/pretty/src/stmt.rs:803`

`StmtKind::Parallel { body, .. }` is printed as `parallel <block>` (`stmt.rs:803-806`) with
`options` and `iteration` ignored. `parallel (workers: 4, grainsize: 8) for x of xs { … }`
therefore formats to `parallel { for x of xs { … } }`, which re-parses as a *non*-iterating
region with an empty `ParallelOptions` (`crates/parser/src/stmt.rs:195-223`): the executor
request is gone and the cross-iteration conflict key that `StmtKind::Parallel::iteration`
drives (`crates/ast/src/node.rs:865-872`) is cleared, so the formatted program has different
ownership-analysis input than the source. Fix: print the option list first
(`(name: value, …)` in source order) and, when `iteration` is set, emit the loop directly
instead of wrapping it in a block.

`[P3] Comments can never reach the printer, so `tn fmt` deletes them — crates/pretty/src/lib.rs:12`

`print_crate` is a function of the AST alone, and the AST carries no trivia: `parse` discards
`lexed.trivia` (`crates/parser/src/lib.rs:64-76`). Phase-01 §5.7 accepts this for round-trip
of "code ASTs", and its open decision defers comment placement to Phase 29 — so this is a
documented limitation, recorded here because `docs/PROJECT_STRUCTURE.md` says the crate "seeds
the formatter" without qualification. Fix (when Phase 29 starts): carry `trivia` into
`ParseResult` and have `print_crate` take an optional `&[Trivia]`, re-attaching by span
proximity. Related latent defect: `ExprKind::TypeApply` prints the removed `::<…>` surface
(`expr.rs:40-50`) for a node the parser never produces — if that variant is ever revived, the
printer must move to type-as-receiver.

## 5. Spec conformance

- §5.7 "canonical formatting (4-space indentation, one statement per line)" — holds
  (`lib.rs:43-48`, `stmt.rs:649-663`).
- §5.7 "Comments are re-attached by span proximity … best-effort order-preserving emission
  suffices for round-trip of code ASTs" — the printer emits no comments at all, which is
  within the letter of the phase-01 carve-out but not within "re-attached by span proximity".
- §4 postcondition "`pretty(parse(text))`, when re-parsed, yields an AST equal modulo
  spans/ids" — **violated** for (a) any qualified type path (§4 finding 1) and (b) any
  attribute-carrying declaration (§4 finding 2). Both are silent, both produce output the
  parser rejects or that changes meaning.
- §6 invariant 4 "Comments never appear as AST nodes" — holds.
- Frozen decision 11 "`.` is the only path/member separator" — violated by §4 finding 1.
- Frozen decision 12 "struct field shorthand (`Position { x, y }`) is frozen" — the printer
  can emit a value-less field (`expr.rs:71-74`) that the parser cannot read; see the parser
  review.
- Phase-46 rev 10 "canonicalizes the pretty-printer to leading-`.` output" — holds
  (`stmt.rs:978-995`, pinned by `lib.rs:171`).
- Phase-46 rev 8 `else =>` fallback arm — holds (`stmt.rs:759-765`, pinned by `lib.rs:160`).
- Phase 47 §5/Spawn/TaskScope/Sync — hold for spelling, but the parallel option list does not
  (§4 finding 4).

## 6. Test coverage

13 unit tests in `crates/pretty/src/lib.rs`, all round-trip/idempotence through a real
`parser::parse` (`lib.rs:59-65`): struct+function, idempotence of a mixed body, `try … else`
residual forms, optional types/templates, binary precedence, interface + `extend`, class +
`implements`, imports/exports, `internal`, generic bounds + overload group, `match` `else`
arm, leading-`.` variant patterns, and `@repr(u8)` on an enum.

No insta-style snapshots anywhere in the repo, so there is no stored golden output to
regress against — idempotence is the only invariant asserted, and it is asserted on 13
hand-written sources. What has no test, in priority order:

- **A two-segment type path.** Nothing prints-then-reparses `allocator.Layout`, which is why
  §4 finding 1 survives (P1).
- **Any non-enum attribute.** `@repr(u8)` on an enum is pinned; `@align(16)`/`@repr(packed)`
  on a struct, `@fast_math` on a function, `@align` on a field, `@extraction_target` on a
  variant, `@fixed_address` on a global/`static let` are not (P1).
- **`trusted` / `async` / `override` / `virtual` / `meta`** — only `override` and `virtual`
  appear, inside a larger `class` fixture (`lib.rs:115`); `trusted` and `async` appear in no
  fixture at all.
- **`parallel`, `parallel for`, `spawn`, `task_scope`, `sync`, `region`, `when`, `for type`**
  (all six domains), `distinct`, `type predicate`, `const`, `build input`, `build generator`,
  `import c`, `extern(ABI)` functions, `let local`/`let reduce … with`, struct-literal
  shorthand, `T?` inside nested generics, `??`. Several of these are exactly the forms whose
  printers are known to be lossy.
- **A round-trip that asserts AST equality**, not just idempotence: every test compares
  `print(parse(s))` with `print(parse(print(parse(s))))`. A printer that drops the same
  information on both passes is idempotent and wrong — which is precisely the failure mode of
  findings 1 and 2. Phase-01 §8 asks for "pretty round-trip equality modulo spans/ids".

## 7. Risks and technical debt

1. **`tn fmt --write` is a lossy transformation today.** Findings 1 and 2 mean the formatter
   silently rewrites real programs (the `tests/vectors`, `tests/ffi`, `tests/target`,
   `tests/layers` corpora) into either non-compiling or differently-behaving source. This is
   the highest-severity item in the frontend because the output is written over the user's
   file. Trigger: anyone running `tn fmt` on an attributed or module-qualified file.
2. **Idempotence is the only asserted property.** The round-trip *equality* test phase-01 §8
   asks for does not exist, so lossiness is invisible to the suite by construction.
3. **Nine duplicated "declaration prefix" sequences.** `extern(…)`, `meta`, `trusted`,
   `async`, attributes and generics are re-emitted by hand in `print_fn`, `print_method`,
   `print_global` and `print_const`; the omissions in §4 are the direct result.
4. **No trivia channel** — the formatter's core feature (comments) has no seam to grow into,
   and the seam belongs in `ParseResult`, i.e. in the parser's API (see the lexer review).
5. **`stmt.rs` at 1022 lines** is over `ENG-3.6`'s 500–800 review band; the item printers,
   the type printer and the statement printer are three separable concerns in one file.

## 8. Recommendations

1. Change the path separator to `.` (`stmt.rs:557`) and add a round-trip test with a
   two-segment type path. One character, removes a P1 that breaks `--emit-ast`/`tn fmt` for
   the whole standard-library surface.
2. Call `print_attributes` from every declaration printer (`stmt.rs:15`, `31`, `43`, `223`,
   `250`, `347`, `386`, `472`, `486`) and add one fixture per attribute-carrying kind. Closes
   the silent-ABI-change P1.
3. Add a **structural** round-trip test: parse `s`, print, re-parse, and assert the two ASTs
   are equal modulo `NodeId`/`Span` (a recursive comparison, or the walkers recommended in the
   `ast` review). This is the test phase-01 §8 asks for and it is what would have caught both
   P1s.
4. Emit `trusted`/`async` in `print_fn`/`print_method` and the `parallel (…)` option list +
   `parallel for` form in `StmtKind::Parallel`, with fixtures.
5. Extract a shared `print_decl_modifiers(meta, extern, trusted, async, attrs, generics)`
   helper used by `print_fn`/`print_method`/`print_global`/`print_const`, so the next modifier
   cannot be forgotten in one of four places; then split `stmt.rs` into items / types /
   statements.
