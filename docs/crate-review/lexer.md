# Crate review — `lexer`

## 1. Scope and metrics

| File | Lines | Role |
|---|---:|---|
| `crates/lexer/src/lib.rs` | 215 | Crate root, re-exports (`lex`, `Keyword`, `Punct`, `Token`, `TokenKind`, `Trivia`, `TriviaKind`, `LexResult`), 14 unit tests |
| `crates/lexer/src/cursor.rs` | 1115 | Token/trivia vocabulary (`Keyword` 47 entries, `Punct` 46, `TokenKind`), the scanning `Lexer` (normal + template mode stack), number/string/char/escape scanners, longest-match punctuation |
| `crates/lexer/src/diag_emit.rs` | 19 | `Lexer::error_span` — the single diagnostic-emission helper (E0001/E0003/E0004/E0005) |
| **Total** | **1349** | |

`docs/PROJECT_STRUCTURE.md` (Frontend table) lists exactly these three modules and the
responsibility "Token stream + trivia + syntax diagnostics". Both are accurate. The
`crates/lexer` row in §1.3 of `docs/IMPLEMENTATION_PLAN.md` ("cursor + diagnostic emission")
is also accurate. No doc correction needed here, but see §5 for keyword-list drift.

## 2. Responsibility and API surface

Produces `LexResult { tokens: Vec<Token>, trivia: Vec<Trivia>, errors: Vec<Diagnostic> }`
(`cursor.rs:322-327`) for one `SourceId` of a `SourceMap`. Public entry point: `lex(sm, src)`
(`cursor.rs:330`). Nothing upstream of it — it consumes only `span::{SourceMap, SourceId, Span,
BytePos}`, `symbol::{sym, Symbol}` and `diag::Diagnostic`.

Consumers: `parser::parse_at_with` (`crates/parser/src/lib.rs:64`) is the only in-workspace
caller of `lex`; `driver/src/pipeline.rs:309` calls `lex` directly for `--emit-tokens`.

Notable API facts:
- `TokenKind::describe()` (`cursor.rs:284`) is the shared "what was here" renderer used by
  error messages and `--emit-tokens`.
- `Trivia` carries only `{kind, span}` — no text. The comment body is recoverable only by
  slicing the source with the span, and the lexer never hands the source text forward.
- `TokenKind::Invalid` is emitted for unknown bytes and malformed char literals, so the token
  stream always covers the file except whitespace/comments (phase-01 §6 invariant 3 holds:
  `run` always pushes `Eof` last, `cursor.rs:393`).

## 3. Architecture and design assessment

**Token/trivia tables.** `Keyword::from_spelling`/`as_str` (`cursor.rs:56`/`105`) and
`Punct::as_str` (`cursor.rs:209`) are exhaustive, symmetric `match` pairs — no fallthrough
arms, so adding a token cannot silently break `--emit-tokens`. Good discipline.

**Mode stack.** Template strings use an explicit `Vec<Mode>` (`cursor.rs:341-356`) with
`Mode::Normal`/`Mode::Template { interp_depth }`. `inside_interpolation` (`cursor.rs:418`)
correctly requires *top is Normal **and** a Template frame exists below*, so a `{`/`}` inside
an interpolation is only special there. `template_index` uses `rposition`
(`cursor.rs:412`), so nested templates bind their `${`/`}` to the *inner* frame; I traced
`` `a${ `b${y}` }c` `` and `` `outer ${ f(`inner`) }` `` by hand and the push/pop sequence is
correct, including the depth reset at `cursor.rs:1064-1068`. Two unit tests pin this
(`lib.rs:171`, `lib.rs:182`).

**Span accuracy.** Byte offsets are used directly as `BytePos` (`cursor.rs:402`), which is
consistent with how the rest of the workspace indexes source. Token spans are
`[start, end)` half-open and include their delimiters (quotes, backticks, radix prefix), so
`Span::len` is the byte width. Only one span defect found — see §4.

**Longest-match ordering.** `lex_punct` (`cursor.rs:935-1028`) tries 3-char forms, then
2-char, then 1-char, and the 3-char group is ordered `..=` / `<<=` / `>>=` before `...`.
`1..2` is protected by the digit-aware float rule (`cursor.rs:652-655`), not by punctuation
order — correct, and pinned by `range_longest_match` (`lib.rs:74`).

**Error emission.** One helper, six call sites, always with a primary span and label
(`diag_emit.rs:8`). No `unwrap`/`panic` in the scanning paths I read; every `self.bytes[..]`
index is guarded by a length check or a `get`. `lex_escape`'s early `?` at `cursor.rs:791`
is the one path that returns without a diagnostic (see §4).

**Recursion/depth limits.** None needed: the only unbounded loops are the `run` loop, the
digit/comment/text scanners, and `lex_block_comment`'s nesting counter; each consumes at
least one byte per iteration, so `run` terminates. This is the one crate of the four with no
stack-depth exposure.

## 4. Findings

`[P2] `\xHH` escape with a non-hex digit is silently dropped with no diagnostic — crates/lexer/src/cursor.rs:803`

`lex_escape`'s `\x` arm is `let hi = self.hex_digit()?; let lo = self.hex_digit()?;`
(`cursor.rs:803-807`). When either digit is not hexadecimal, `hex_digit` returns `None`
(`cursor.rs:877-887`) and the `?` propagates out of `lex_escape` **without pushing any
diagnostic** and without consuming the offending byte. In `lex_string` the `None` is dropped
by `if let Some(ch) = ... { value.push(ch) }` (`cursor.rs:761-766`), so `"\xZZ"` lexes as
`StrLit("Z")` with an empty `errors` vector — the program silently gets a different string
than written. Fix: make the `\x` arm report E0005 ("invalid escape sequence") when
`hex_digit()` yields `None`, and leave `pos` at the offending byte so recovery is visible.
The sibling `\u{…}` path already diagnoses its failure modes (`cursor.rs:823-875`), so this
is an inconsistency, not a missing feature.

`[P3] Unterminated-template E0003 is reported at EOF, not at the opening span — crates/lexer/src/cursor.rs:380`

`run` builds the diagnostic from `self.pos` (end of file) for every remaining
`Mode::Template` frame (`cursor.rs:380-391`), while the unterminated-*string* branch
correctly uses the opening span (`cursor.rs:747-754`). Phase-01 §5.1 is explicit:
"Unterminated template/string → E0003 at the opening span." Concretely, a file whose last
line opens a template points the user at line 1 of the file. Fix: record the
`TemplateStart` span when pushing the frame at `cursor.rs:463-469` (e.g. as a
`Mode::Template { interp_depth, start }` field) and report there. Secondary effect of the
same code: two nested unterminated templates emit two identical E0003 diagnostics at the
same span.

`[P3] `parse` discards the trivia side table, and no public API composes `lex` + `parse` — crates/lexer/src/lib.rs:9`

`LexResult` is the only carrier of trivia, and `parser::parse_at_with` keeps `errors` and
throws `lexed.trivia` away (`crates/parser/src/lib.rs:64-76`); the documented interface
"`parse(tokens, trivia, source_map)`" (phase-01 §4) does not exist. A formatter needs tokens
+ trivia + AST from one pass, and today must lex the file a second time and line the trivia
up by span. Fix (smallest coherent change): add `pub trivia: Vec<lexer::Trivia>` to
`ParseResult`, or a `parse_lexed(&LexResult, ParseFeatures)` entry point.

`[P3] The normative keyword list has drifted; seven hard-reserved words have no record — crates/lexer/src/cursor.rs:9`

`Keyword` has 47 variants (`cursor.rs:9-53`); phase-01 §3.1's normative `Keyword` grammar
lists 21. Only ten of the additions are recorded in `docs/plans/CHANGELOG.md`
(`class`/`interface`/`extend`/`extends`/`implements`/`virtual`/`override`/`overload` at
CHANGELOG:11956, `import`/`export` at CHANGELOG:11382). `region` (`cursor.rs:15`),
`parallel` (16), `where` (45), `when` (46), `predicate` (47), `const` (48) and `meta` (49)
are hard-reserved with no CHANGELOG entry and no contextual admission in `path_ident`, so
`let region = 1;`, `struct S { parallel: i32 }` and `let const = 0;` all fail with E0002.
Per `AGENTS.md` this is a spec change (CHANGELOG entry + phase `Revision:` bump), and the
practical question — which of these words may name a binding/field/member — has no
authoritative answer anywhere in `docs/plans/`. The escape-hatch precedent already exists:
`of` and `build` were demoted to contextual names (`crates/parser/src/lib.rs:215-228`,
CHANGELOG:5687). Fix: record the reserved-word set in one place (phase-01 §3.1 rev bump or a
`docs/design` entry), and admit `region`/`parallel`/`const`/`meta`/`where`/`when`/`predicate`
in `path_ident` wherever a one-token lookahead disambiguates.

## 5. Spec conformance

Conformant with phase-01 §3.1, §5.1 and §6 (invariants 3 and 4 verified by reading; 5 and 6
are parser-side):

- Longest-match punctuators, `..=` before `..` before `.`: §5.1 — `cursor.rs:942-991`.
- Numbers: radix prefixes, `_` separators, "a `.` followed by a digit makes a float, but
  `1..2` is two tokens": §5.1 — `cursor.rs:652-655`.
- Escapes `\n \t \r \0 \\ \' \" \xHH \u{HHHH}`: §5.1 — present at `cursor.rs:793-875`, but see
  §4 for the `\x` diagnostic gap.
- Template mode stack exactly as specified (§5.1 pseudocode) — `cursor.rs:442-507`,
  `cursor.rs:1032-1114`.
- `Ok`/`Err` hard keywords: §5.1 — `cursor.rs:91-92`.

Divergences:

1. **Unterminated template span** — §5.1 requires the opening span; `cursor.rs:380-391`
   reports EOF. (§4.)
2. **Invalid-escape code for an empty radix run** — §5.1 assigns E0005 to "invalid escape
   sequence"; the empty/oversized radix run reuses E0005 with a *malformed-numeric* meaning
   (`cursor.rs:686-710`) while §7 assigns E0004 to "malformed numeric literal". The
   `tests/lexer/radix_no_digits.tn` and `radix_bad_digit.tn` fixtures pin E0005, so the code
   and the tests agree and only §7 is stale. Either is defensible; §7 should be corrected in
   the next rev rather than the code changed.
3. **Keyword set** — §3.1 lists 21 keywords; `cursor.rs:9-53` reserves 47 (§4).

No later phase expands the lexical grammar beyond attributes (`@`, phase 30.5, `cursor.rs:1019`)
and `...` (`cursor.rs:958`, type-pack expansion); both are covered by unit tests
(`lib.rs:62`).

## 6. Test coverage

14 unit tests in `crates/lexer/src/lib.rs`: keyword classification, `try` not matching as a
substring, `import`/`export`/`as`, `@`, range vs float longest match, radix + `_`
separators, string/char escapes, comments-as-trivia, simple template, nested template,
interpolation with block braces, unterminated string, invalid character.

Directive-driven fixtures (`tests/lexer/`, 8 files): `unterminated_string` (E0003),
`radix_no_digits`/`radix_bad_digit` (E0005), and the deferred-syntax set E0010–E0013 +
E0012 which live under `tests/lexer/` although they are parser productions (misplaced
taxonomically, but they do run).

Gaps that matter:

- **No `\xHH` / `\u{…}` escape test.** The P2 finding above is invisible to the suite:
  `strings_and_escapes` (`lib.rs:143`) exercises only `\n` and `\"`. A
  `tests/lexer/bad_hex_escape.tn` with `//~ ERROR E0005` would pin it.
- **No CRLF test**, despite phase-01 §8 listing CRLF explicitly. `\r` is whitespace
  (`cursor.rs:445`) and line comments stop before `\n`, so a CRLF file's line-comment trivia
  includes the `\r` — untested.
- **No unterminated-*template* fixture** (only unterminated string), so the E0003 span
  defect has no fixture.
- **No non-ASCII/unknown-character test** beyond `#` (`lib.rs:197`); a multi-byte UTF-8
  payload's continuation-byte walk (`cursor.rs:529-531`) is unpinned.

## 7. Risks and technical debt

1. **Keyword reservation creep (owner: none named).** Each new phase reserved its words at
   the lexer without a single reserved-word list, so the set of words a user may not spell is
   undocumented and grows silently. Trigger: any new phase adding a keyword. Mitigation:
   §4's third finding.
2. **Trivia is write-only state.** The lexer produces it, no consumer keeps it, so the
   Phase 29 formatter work starts from a hole rather than from a seam. Trigger: any
   formatter increment.
3. **E0003/E0004 code assignment drift vs phase-01 §7** (radix diagnostics use E0005 where
   §7 says E0004). Low impact; the fixtures pin current behavior.

## 8. Recommendations

1. Diagnose the `\xHH` failure path (`cursor.rs:803-807`) and add
   `tests/lexer/bad_hex_escape.tn` + a `\u{41A}` unit test. Smallest coherent change, closes
   a silent wrong-value bug.
2. Report unterminated templates at the opening `TemplateStart` span (`cursor.rs:380`,
   `cursor.rs:463`) and add `tests/lexer/unterminated_template.tn`.
3. Expose trivia to the parser: add `trivia` to `ParseResult` or a `parse_lexed` entry point,
   so the formatter has one lex+parse pass.
4. Add the missing keyword-reservation records to `docs/plans/CHANGELOG.md` (a spec change
   per `AGENTS.md`: entry + `Revision:` bump + banner/README/IMPLEMENTATION_PLAN sync), and
   decide which of `region`/`parallel`/`const`/`meta`/`where`/`when`/`predicate` may name
   declarations.
5. Add a CRLF fixture and an unterminated-template fixture (both listed in phase-01 §8, both
   missing).
