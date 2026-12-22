# Crate review — `parser`

## 1. Scope and metrics

| File | Lines | Role |
|---|---:|---|
| `crates/parser/src/lib.rs` | 1068 | Crate root: `parse`/`parse_at`/`parse_with`/`parse_at_with`, `ParseResult`, `ParseFeatures`, the `Parser` cursor (bump/eat/expect/error/synchronize), `path_ident`/`is_name_token` contextual-name policy, `binop_of`/`assign_op`/`is_expr_start`, `item_span`, plus 58 unit tests |
| `crates/parser/src/expr.rs` | 804 | Pratt expression core: `parse_expr` → assign → range → binary → unary → postfix → primary; closures, templates, `try … else`, struct literals, type-receiver lookahead |
| `crates/parser/src/stmt.rs` | 908 | Blocks, statements, `let` (intents, `static`, destructuring, `local`/`reduce … with`), `if`/`if let`, `while`/`while let`, `match` arms, `for`/`for type`, `when`, `region`, `parallel`, `spawn`, `task_scope`, `sync` |
| `crates/parser/src/item.rs` | 1519 | Items: attributes, `struct`/`enum`/`function`/`class`/`interface`/`extend`/`implements`/`overload`/`distinct`/`type predicate`/`const`/global `let`/`build input`/`build generator`/`import`/`import c`, `extern(ABI)`, generics incl. const params, params, `where`, contracts, C-style-`for` probe |
| `crates/parser/src/pat_ty.rs` | 827 | Types (paths, tuples, arrays, slices, function types, `T?`, `T...`, access-qualified args, `T.Size`/`T.Align` const producers, `>>` splitting), structural predicates, patterns (or-patterns, leading-`.` variants, `Ok`/`Err`, `none`, struct/tuple/literal) |
| **Total** | **5126** | |

`docs/PROJECT_STRUCTURE.md` (Frontend table) lists exactly these five modules and the
responsibility "Recursive-descent + Pratt parser → `ast::Crate` (`parse`, `parse_at`)". The
file list is accurate; the entry points are incomplete — `parse_with`/`parse_at_with` and
`ParseFeatures` (the `--partial-moves` switch) are not mentioned, and they are what the
driver actually calls (`crates/driver/src/pipeline.rs:14`, `pipeline.rs:315-318`).
`docs/IMPLEMENTATION_PLAN.md` §1.3 ("expr / stmt / item / patterns+types") is accurate.

## 2. Responsibility and API surface

Consumes `lexer::LexResult` (it lexes internally) and produces
`ParseResult { ast: Crate, errors: Vec<Diagnostic>, next_node: u32 }` (`lib.rs:21-27`).

Entry points: `parse` (`lib.rs:41`), `parse_at` (53), `parse_with` (46), `parse_at_with` (58).
All four re-lex from the `SourceMap`; none accepts a pre-lexed token stream or trivia
(`lib.rs:64`). Everything else in the crate is `pub(crate)`; the `Parser` struct itself is
`pub(crate)` (`lib.rs:85`), so no external code can drive a half-finished parse. That is the
right boundary — no consumer outside this crate can observe the cursor.

`ParseFeatures { partial_moves }` (`lib.rs:33-37`) is the only feature switch; it gates E0011
and E0012 (`stmt.rs:364`, `stmt.rs:536`, `stmt.rs:674`, `stmt.rs:752`, `expr.rs:172`).

## 3. Architecture and design assessment

**Recursive descent + Pratt.** The chain is `parse_expr` → `parse_assign` → `parse_range` →
`parse_binary(min_bp)` → `parse_unary` → `parse_postfix` → `parse_primary`
(`expr.rs:11-13`, `15`, `35`, `97`, `142`, `291`, `399`). `binop_of` (`lib.rs:320-342`) returns
`(BinOp, u8)` with binding power exactly matching phase-01 §5.2's 12-level table, and
`parse_binary` recurses with `bp + 1` for left associativity (`expr.rs:126`). Assignment sits
below range (spec: "binds lower than ranges and are right-associative", `expr.rs:16-19`),
range is non-associative via `check_range_chain` (`expr.rs:91-95`), and `is` is pinned at
comparison level (`expr.rs:100-118`). Prefix operators recurse into `parse_unary`, giving
right associativity (`expr.rs:194`). Verified by reading every arm; no precedence defect
found beyond the type-receiver ambiguity in §4.

**Contextual keywords.** The policy is centralised in `path_ident` (`lib.rs:215-228`) and
`is_name_token` (`lib.rs:281-290`): `build`, `of`, `read`, `write` are admitted as declared
names, path segments and member names. This is the mechanism phase-01 revs 6/7 prescribe, it
is applied consistently through the lookaheads that need it (`nth_is_name` at `lib.rs:234`,
used by `expr.rs:230` and `expr.rs:540`), and the doc comments record which positions stay
closed (`lib.rs:208-214`). This is the best-designed part of the crate.

**Error recovery.** `parse_block` (`stmt.rs:20-41`) and `parse_crate` (`item.rs:11-38`) both
carry the `let before = self.pos; … if self.pos == before { self.bump(); }` progress guard,
so phase-01 §5.6's "always advance at least one token" is enforced structurally rather than
by convention. Recovery produces `ExprKind::Error`/`TypeRefKind::Error` nodes and the AST
stays structurally valid (phase-01 §4 postcondition). Two unit tests pin it:
`recovers_after_error` (`lib.rs:1062`) and `top_level_statement_recovery_keeps_following_items`
(`lib.rs:1041`).

**Deferred-syntax diagnostics.** All five are implemented and tested: E0006 (chained range,
`expr.rs:93`), E0010 (`for move`, `stmt.rs:887-892`), E0011 (consuming patterns at `if let` /
`while let` / `match` arms, `stmt.rs:536`, `stmt.rs:674`, `stmt.rs:752`), E0012 (projected
move on `let move` and on the `move (…)` expression, `stmt.rs:364-370`, `expr.rs:172-177`),
E0013 (C-style `for`, `item.rs:852-857` via `for_paren_is_c_style` `item.rs:1320-1343`), plus
E0315 for a bare `try` (rev 4's correction, `expr.rs:614-619`).

**Span containment.** Parent spans are always `merge`s of child spans or of the first/last
consumed token, and `Span::merge` is min-lo/max-hi (`crates/span/src/lib.rs:52-62`), so
containment holds. `expect_punct` on failure returns the *current* token's span
(`lib.rs:175-183`), which can extend a construct past its real end on malformed input — the
parent still contains its children, so invariant 1 survives, but a diagnostic pointing at the
token *after* the missing delimiter is off by one token.

**Recursion depth.** Bounded since phase-01 rev 13 (P01.5.6.2: 256 open levels, raised to 1024 in rev 14, E0015; CR-parser-02 corrigido 2026-10-26). Before that there was no limit anywhere. `parse_binary` recurses once per precedence climb
(`expr.rs:126`), `parse_unary` once per prefix operator (`expr.rs:194`), `parse_primary`'s
`(`/`[`/`{` arms re-enter `parse_expr` (`expr.rs:483`, `expr.rs:506`, `expr.rs:461`), and
`parse_pattern` recurses through every nested pattern position (`pat_ty.rs:646`, `765`,
`816`). See §4 finding 2.

**Grammar coverage vs later phases.** Everything the landed phases need is here: `where`
(`pat_ty.rs:11`), `when` (`stmt.rs:607`), `for type` with all six domains (`stmt.rs:775`),
`type predicate` (`item.rs:959`), `const` (`item.rs:892`), `meta function` (`item.rs:277`),
`build input`/`build generator` (`item.rs:779`), module paths in types (`pat_ty.rs:276`),
phase-46 patterns (or-patterns at every nesting level `pat_ty.rs:646`, leading-`.` variants
`pat_ty.rs:681`, guards `stmt.rs:740`, `else` arm `stmt.rs:721`), phase-47
`parallel`/`parallel for`/`spawn`/`task_scope`/`sync`/`let local`/`let reduce … with`
(`stmt.rs:162-235`, `stmt.rs:450-502`), phase-49 `extern(ABI)` + `import c` + bodyless
functions (`item.rs:243`, `item.rs:420-513`, `item.rs:688-702`), phase-54 const generics and
`T.Size` (`item.rs:988`, `pat_ty.rs:447-553`), phase-51 contextual `.Variant`
(`expr.rs:455-459`).

## 4. Findings

`[P2] Type-receiver lookahead ignores commas, so `f(a < b, c > (d))` silently mis-parses as `f(a<b, c>(d))` — crates/parser/src/expr.rs:257`

`at_type_receiver_start` scans forward for the closing `>` with `depth` counting only
`<`/`>`/`>>` and silently skipping every other token through the `_ => {}` arm
(`expr.rs:238-259`). Because a comma is skipped, the generic group is considered closed as
soon as *any* later `>` is followed by `.` or `(`. In `check(a < limit, b > compute(x))` the
argument-list comma at expression level keeps the scan going, `>` is reached with `depth 0`,
the next token is `(`, and the branch returns `true`; `parse_postfix` then parses `a<limit,
b>` as a type reference and `(x)` as its call (`expr.rs:292-306`, `pat_ty.rs:447-553`). Theprogram compiles against a type that does not exist instead of comparing two values. Phase-01
§5.4 states the rule this code breaks: "the generic group must close onto `.` or `(`;
otherwise `<`/`>` stay comparison operators". Fix: make the scan reject any token that cannot
appear in a type-argument list while at bracket depth 0 — bail out on `,`, `;`, `{`, `}`,
`=>`, `?`, `->` and every binary/assignment operator, and track `(`/`[` nesting so a comma
inside a nested tuple/array type argument stays legal.

`[P2] No recursion-depth limit: deeply nested input overflows the stack instead of reporting a diagnostic — **latente, não provável** (precisa de ~20k de aninhamento, ~90 s, acima do tempo-limite de 60 s do arnês, e depende do tamanho da pilha: não é deterministicamente observável) — crates/parser/src/expr.rs:97`

`parse_binary` recurses once per operator (`expr.rs:126`), `parse_unary` once per prefix
(`expr.rs:194`), and `parse_primary`'s grouped-expression arm re-enters `parse_expr`
(`expr.rs:483`), so a source file of ~50k nested parentheses — or a generated file with a
50k-term `a + a + …` chain, or 50k nested `!` — drives the process into a stack overflow,
which aborts rather than returning `Err`. That directly violates phase-01 §6 invariant 2
("The parser always terminates and never panics"), the one invariant this crate's own doc
comment claims to uphold (`lib.rs:1-8`). The workspace already treats this as a real boundary
elsewhere: `pkg`'s JSON reader caps nesting at 128 (`crates/pkg/src/manifest.rs:680-682`,
tested at `crates/pkg/src/graph.rs:1138`). Fix: thread a `depth: usize` (or a
`remaining: &mut u32` budget) through `parse_expr`/`parse_primary`/`parse_pattern` and report
a dedicated E00xx ("expression nests too deeply") past a fixed limit (e.g. 256), mirroring
`gen_c_header`'s 64-level cap (`crates/driver/src/gen_c_header.rs:258`).

**Corrigido (2026-10-26, phase-01 rev 13, P01.5.6.2):** the parser counts its recursive entries and folds and reports **E0015** "nesting too deep (limit 1024 since rev 14)" once, with no stack overflow and no cascade; fixtures `tests/parser/nesting_limit_*.tn`, unit tests `nesting_limit_is_exact_for_parentheses`, `deep_nesting_is_one_e0015_and_no_stack_overflow`, `operator_chain_counts_one_level_per_operator`, `recovery_suppresses_the_rest_of_the_item_only`.

`[P2] Struct-literal field shorthand is frozen in the spec but not parsed — crates/parser/src/expr.rs:446`

Phase-01 rev 2 freezes "Struct field shorthand (`Position { x, y }`)"
(`docs/plans/phase-01-lexer-parser-ast.md:406`), and the AST has the field for it
(`FieldInit.value: Option<Expr>`, `crates/ast/src/node.rs:1064-1068`). The parser only
recognises a struct literal when the brace opens onto `IDENT :` — `at_named_field_start`
requires a name token followed by `Colon` (`expr.rs:539-545`, called at `expr.rs:446`) — and
`parse_struct_literal` always fills `value: Some(...)` (`expr.rs:558-562`). So
`Position { x, y }` parses `Position` as a path and then tries `{ x, y }` as a *block*
statement, yielding E0002s. The printer, meanwhile, *can* emit the shorthand shape
(`crates/pretty/src/expr.rs:71-74` prints the bare name when `value` is `None`), which the
parser then cannot re-read — a latent round-trip trap. `docs/plans/CHANGELOG.md:675-678`
records the form as "not implemented", so the code and the changelog agree and the frozen
decision is what is stale. Fix: either implement the shorthand (drop the `Colon` requirement
when every `{ … }` entry is a bare name token, keeping the block ambiguity closed by the
existing rule that a block's first statement can never be `IDENT ,`), or amend frozen
decision 12 through the spec-change process and make the printer never emit a value-less
field.

`[P3] `match` is a statement only; `let x = match (c) { … }` is E0002 — crates/parser/src/expr.rs:519`

Phase-01 frozen decision 9 (rev 2) says "`match` is an expression with `=>`, comma-terminated
arms, an optional `if` guard per arm, the canonical final `else` arm, and `|` or-patterns".
The parser has `StmtKind::Match` (`stmt.rs:236`, `stmt.rs:712`) and `parse_primary` has no
`Match` arm, so a `match` in expression position falls into the fallback and reports E0002
"expected an expression" (`expr.rs:519-522`). Concretely, `return match (c) { … };` and
`let v = match (c) { … };` are both rejected, and an `if`/`block` used as a value is fine
while the more common selection form is not. The phase-01 banner lists this as remaining work
while `docs/IMPLEMENTATION_PLAN.md:167` marks the phase "Done". Fix: add an `ExprKind::Match`
(or reuse `StmtKind::Match` behind an `ExprKind::Block`) and an arm in `parse_primary`, then
sync the three status views.

`[P3] `??` coalescing is absent from both the token set and the grammar — crates/parser/src/lib.rs:320`

Phase-01 rev 3 "keeps `?` for the optional type `Type?` and `??` coalescing" and frozen
decision 6 restates it. `binop_of` (`lib.rs:320-342`) has no `??` entry, the lexer emits two
`Question` tokens (`crates/lexer/src/cursor.rs:1005`), and `is_expr_start`/`parse_postfix`
have no use for a trailing `?`, so `a ?? b` is E0002 "expected `;` after expression
statement". No fixture in `tests/` uses `??` (verified by search), and the phase-01 banner
lists it under "Remaining alignment work". Fix: implement the operator at range level
(between `||` and assignment) with a lexer `QuestionQuestion` token, or strike it from
frozen decision 6 via the spec-change process.

`[P3] `synchronize_stmt` does not stop at statement keywords as §5.6 requires — crates/parser/src/lib.rs:246`

The spec prescribes "skip tokens until `;`, `}`, or a statement keyword"; the implementation
stops only at `;` (consuming it) and `}` (`lib.rs:246-257`). When a statement fails inside a
block that then contains further statements, recovery can swallow them into one skipped
region and report one error where the spec expects several — directly against phase-01 §9
DoD 5 ("Error recovery reports multiple independent errors in one run"). The blast radius is
small because `parse_stmt` returns `None` only for item-position failures
(`stmt.rs:279`, `stmt.rs:148`). Fix: add the same keyword set `synchronize_item` already
enumerates (`lib.rs:259-272`) plus the loop/conditional keywords to `synchronize_stmt`.

`[P3] Attributes cannot be attached to methods, and the AST has nowhere to put them — crates/parser/src/item.rs:1219`

`at_method_start` recognises only `function`/`virtual`/`override` (`item.rs:629-636`), and
`parse_method` never calls `parse_attributes`, so `class C { @fast_math function m(): void {} }`
takes the field branch and reports E0002 "expected a field name"
(`item.rs:1084-1089` → `item.rs:1203-1207`). `MethodDecl` has no `attributes` field
(`crates/ast/src/node.rs:611-634`), unlike the nine other declaration kinds. The gap is
currently unreachable — no `tests/` fixture puts `@` on a method — which is what makes it a
trap for the next attribute phase. Fix: add the field to `MethodDecl`, call
`parse_attributes` at the head of `parse_method`, and have `at_method_start` skip a leading
`@`.

`[P3] The bare-`try` recovery fabricates a valid residual path — crates/parser/src/expr.rs:620`

On a missing `else`, the code reports E0315 (correct, rev 4) and then returns
`TryElse { residual: ElseResidual::Return }` (`expr.rs:622-629`) — i.e. it invents the
`else return` propagation the user did not write. Phase-01 §4 says a parse with errors uses
"error nodes", so any consumer that inspects the AST without consulting `errors` sees a
different program than the source states. Low impact today (the driver returns early on
`error_count() > 0`), but it is the one recovery path that guesses semantics rather than
marking a hole. Fix: return `ExprKind::Error` for the operand, as the `::<…>` branch does
(`expr.rs:341-345`).

## 5. Spec conformance

Conformant, verified arm by arm:

- §5.2 precedence table (12 levels, range lowest/non-associative, prefix right, postfix left
  highest) — `lib.rs:320-342`, `expr.rs:35-140`, `expr.rs:142-207`, `expr.rs:291-397`.
- §5.3 grammar: `if (…) block (else (if|block))?` (`stmt.rs:504-564`, `expr.rs:575-607`),
  `if let`/`while let` both spellings (`stmt.rs:511-519`, `stmt.rs:650-658`), `loop`
  (`stmt.rs:701`), `for access? pattern (of|in) expr block` (`stmt.rs:838-907`),
  `break`/`continue`/`return` (`stmt.rs:237-272`), `let storage? access? …`
  (`stmt.rs:324-392`), `try expr else residual` with all three residual forms
  (`expr.rs:611-669`).
- §5.4 type grammar incl. `T?` right-nesting (`pat_ty.rs:203-227`), tuples, `[T; N]`, `[T]`,
  `function(…) -> R` (`pat_ty.rs:360-410`), and the rev-5 qualified type receiver
  (`expr.rs:217-289`).
- §5.5 deferred diagnostics E0010–E0013 + E0006, all with unit tests.
- §6 invariants 1, 2 (but see §4 finding 2 for invariant 2's recursion clause), 3, 4, 5
  (`Ok`/`Err` are keywords and `parse_primary` only accepts them with a following `(`,
  `expr.rs:426-436`), 6 (optional patterns are binding shorthand; the `none` pattern is the
  only other optional form, `pat_ty.rs:732-736`).
- §7 "recovery diagnostics must not repeat for the same token" — holds in the paths I read;
  each `error` site is reached once per construct.

Divergences from the governing spec (each cross-referenced to a finding or to a documented
status):

1. **Struct field shorthand** — frozen decision 12 unimplemented (§4 finding 3;
   `CHANGELOG.md:675` records it as not implemented).
2. **`match` as an expression** — frozen decision 9 unimplemented (§4 finding 4; the phase-01
   banner lists it as remaining, the roadmap row says Done).
3. **`??` coalescing** — frozen decision 6 unimplemented (§4 finding 5; same banner/roadmap
   mismatch).
4. **Type-receiver disambiguation** — §5.4's rule is violated for the comma-separated case
   (§4 finding 1).
5. **Statement-keyword synchronization** — §5.6's recovery list is incomplete (§4 finding 6).
6. **E0014 is not in §7's diagnostic table.** Parentheses for `if`/`while`/`match` are
   enforced with E0014 (`stmt.rs:592-603`), a code the phase-01 table does not list; the
   rev-2 banner records the landing ("T0.1, E0014") but §7 was never updated. Cosmetic, but
   it is the table a reader uses to map codes to meanings.
7. **`::<…>`/E3510** is a post-phase-01 removal (rev 2's "no `::`" decision 11); the parser
   implements it (`expr.rs:328-345`) and the printer still emits that surface for
   `ExprKind::TypeApply` — see the `pretty` review.

## 6. Test coverage

58 unit tests in `crates/parser/src/lib.rs` (the only test module in the crate): the full
deferred-diagnostic set (E0006, E0010, E0011, E0012, E0013, E0315), `--partial-moves`
gating, both `if let`/`while let` spellings building the same AST (`lib.rs:479-493`),
leading-`.` variant patterns, ranges/slicing, `try … else` residual forms, `managed`
bindings, `T?`, `else if`, closures, nested templates, class/interface/extend/implements/
overload, generics and bounds, const-generic parameters (`lib.rs:432-446`), imports and
aliases, `import c` (valid and four malformed forms), `export`/`internal`/E4431, E4312/E4315/
E4316/E4302/E4306/E4314 module rejections, top-level `let` as a global, and statement
recovery keeping following items.

Directive-driven fixtures: `tests/parser/` (5 files — `chained_range` E0006,
`surface_examples`, `qualified_generic_receiver` + its `.expected`, `qualmod`), `tests/lexer/`
(8 files: E0010–E0013, E0012 ×3, E0003, E0005 ×2), plus E0001/E0002 fixtures elsewhere
(`tests/foundations/stub_error*.tn`, `tests/enums/paren_iflet_malformed.tn`,
`tests/arrays/element_move_rejected_move.tn`, `tests/control/paren_required.tn`).

Important behaviour with **no** test:

- **Precedence.** Phase-01 §8 requires a "unit (parser) | precedence table" category. There is
  no test that parses a mixed-operator expression and asserts the tree shape; the only
  precedence assertion in the crate is `pretty`'s string-level `a + b * c`
  (`crates/pretty/src/lib.rs:98`). A shift-vs-comparison or `is`-vs-`&&` regression would not
  be caught.
- **Deep nesting** — no test at all, which is why §4 finding 2 is invisible (a test here would
  currently abort the test binary, so it must be written as "reports a diagnostic" once the
  limit exists).
- **The type-receiver ambiguity** (§4 finding 1): `qualmod.limit() < 10` is pinned
  (`tests/parser/qualified_generic_receiver.tn:19`), but `f(a < b, c > (d))` is not.
- **Struct-literal shorthand** (§4 finding 3) — no fixture, in either direction.
- **`??`** — no fixture.
- **`match` in expression position** — no fixture, so the missing form is unpinned.
- **Multi-error recovery inside one block** — `recovers_after_error` (`lib.rs:1062`) only
  checks that the second *function* still parses; nothing counts the diagnostics or checks
  that two independent statement errors both surface.
- No insta-style snapshot tests exist in the repo (no `insta` dependency), so the §8
  "snapshot | AST for …" categories are covered only indirectly through `pretty` round-trips.

## 7. Risks and technical debt

1. **Two frozen decisions are unimplemented while the status views say "Done"** (struct
   shorthand, `match`-as-expression, plus `??` from decision 6). Owner: the phase-01 row in
   `docs/plans/README.md` / `docs/IMPLEMENTATION_PLAN.md:167`, which says "Done (rev 7 …)".
   Per `AGENTS.md`, changing a frozen decision is a spec change (CHANGELOG + `Revision:` +
   banner + the two synchronized views); landing the features is the alternative. Trigger: the
   next reader who trusts "Done" and writes `Position { x, y }` or `let v = match (…)`.
2. **Unbounded recursion** (§4 finding 2). No owner named; trigger is any generated or
   adversarial input — `build.tn` generators are the in-repo source of machine-written
   surface.
3. **Lookahead heuristics are bounded and token-shape-specific**: 64-token windows in
   `at_type_receiver_start` (`expr.rs:224`, `239`) and `for_paren_is_c_style`
   (`item.rs:1322`), and `looks_like_closure` scanning to EOF (`expr.rs:673-694`). Each is a
   place where a legal program can exceed the window and silently change meaning.
4. **Contextual-keyword policy is centralised but the *closed* positions are only prose**
   (`lib.rs:208-214`): nothing mechanically prevents the next author from admitting `of` in a
   position that creates a real ambiguity.
5. **`item.rs` at 1519 lines** is well past `ENG-3.6`'s 500–800 review band; it carries 8
   unrelated item families plus generics, params, attributes, contracts and imports. Phase-01
   §11/ENG-3.4 exempts parsers from the size target, but the cohesion question stands.

## 8. Recommendations

1. Fix the type-receiver scan to reject tokens that cannot appear in a type-argument list
   (`expr.rs:238-259`) and add a fixture with two comparison arguments
   (`assert(a < limit, b > compute(x))`). Smallest change that removes a silent
   mis-compilation.
2. Add a depth budget to `parse_expr`/`parse_primary`/`parse_pattern` with a dedicated E00xx,
   plus a fixture. Restores phase-01 §6 invariant 2 for hostile input.
3. Decide the three open decisions in one spec change: implement struct-literal shorthand and
   `match`-as-expression, or amend decisions 6/9/12 with CHANGELOG + `Revision:` + banner +
   `README.md:167` sync so the "Done" claim stops being false.
4. Add a precedence table test that parses one expression per level and asserts the tree
   (phase-01 §8's missing category), and a multi-error recovery test that counts diagnostics.
5. Split `item.rs` along its natural seams (attributes/generics/params, imports, declaration
   bodies) — or at minimum add a module doc that names the seams — to bring the file back
   under review size without changing behavior.
