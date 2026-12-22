# Phase 30.5 — Lexer: the `@` attribute token

> **Revision:** 2 · **Spec:** frozen
> **Implementation status:** Done — detalhes e histórico: [`docs/status/phase-30.5.md`](../status/phase-30.5.md)

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 2 (frozen) — rev 2 records that the transitional state of §5.4 and §8 has ended (A30.5-01): the parser now consumes attributes (`@name(args)`), so a file containing `@align(16)` no longer fails with `E0002`. The `@` token itself is still produced by the lexer as specified. CHANGELOG 2026-11-06.
>

</details>
> **Dependencies:** Phase 30 (this is the first slice of the Phase 32 attribute
> subsystem, pulled forward as an isolated lexer change)
> **Inputs:** raw source bytes
> **Outputs:** a new `Punct::At` (`"@"`) token
> **Estimate:** <1 week

---

## 1. Objective

Reserve `@` as a single-character punctuation token so later work (Phase 32:
`@align(N)`, `@repr(...)`, `@fast_math`) can parse attributes without revisiting
the lexer. This phase changes **only** lexing; attributes are not yet recognized
by the parser.

---

## 2. Scope

**In scope**
<a id="P30.5.2.1"></a>

- A new `Punct::At` variant, spelled `"@"`.
<a id="P30.5.2.2"></a>

- Lexing a `@` byte as exactly one `Punct::At` with an accurate span.
<a id="P30.5.2.3"></a>

- `Punct::as_str` for `At` (used by `TokenKind::describe`, `--emit-tokens`, and
  diagnostics).
- A lexer unit test.

**Out of scope** (remains Phase 32)
- Parser attribute grammar (`@name`, `@name(args...)`).
- AST attribute fields on items/fields/parameters/locals.
- `@align`/`@repr`/`@fast_math` semantics and validation.
- Alignment and allocator plumbing.

---

## 3. Data model

```text
Punct::At          // one '@' byte
Punct::At.as_str() -> "@"
```

---

## 4. Interfaces

```text
lex_punct() -> bool
```

**Postconditions**
- A `@` byte consumes exactly one byte and pushes `Punct(At)` with the correct
  span, returning `true`.
<a id="P30.5.4.1"></a>

- No `E0001` is emitted for `@`.
<a id="P30.5.4.2"></a>

- Consecutive `@` bytes lex as consecutive `At` tokens (`"@@"` → `At, At`).
<a id="P30.5.4.3"></a>

- Longest-match behavior for every other punctuation is unchanged.

---

## 5. Algorithm

1. Add `At` to the `Punct` enum.
2. Add `Punct::At => "@"` to `Punct::as_str` (an exhaustive match; the compiler
   enforces coverage).
3. Add `b'@' => Some(Punct::At)` to the one-character tier of `lex_punct`.
<a id="P30.5.5.4"></a>

4. Because the parser has no attribute grammar, a file containing `@` now fails
   in the parser with `E0002` (unexpected token) rather than the lexer's `E0001`.
   This is the intended transitional state.

---

## 6. Invariants

1. `@` never contributes to a longer multi-character token (there is none today).
2. Lexing is deterministic and span-accurate.
<a id="P30.5.6.3"></a>

3. No existing program's token stream changes (no production code or `.tn` test
   uses `@` as a token; only `//@` directive comments, which are comments).

---

## 7. Diagnostics

No new diagnostic codes. Behavior change for the `@` byte only:

| Before | After |
|---|---|
| `E0001 unexpected character '@'` + `Invalid` | one `Punct(At)` token, no error |

---

## 8. Test plan

| Category | Cases |
|---|---|
| lexer unit | `"@"` → `[Punct(At)]`; `"@align"` → `[Punct(At), Ident("align")]`; `"@@"` → `[Punct(At), Punct(At)]`; `as_str == "@"` |
| lexer unit | `lex_text("@").errors.is_empty()` |
| manual | `tn check` on a file containing `@align(16)` yields a parser error (E0002), not E0001 |

---

## 9. Acceptance (DoD)

1. `@` lexes as `Punct::At` with no diagnostic.
<a id="P30.5.9.2"></a>

2. The lexer unit test passes; the workspace test suite is green.
3. `cargo fmt --all -- --check` and
   `cargo clippy --workspace --all-targets -- -D warnings` are clean.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| A new `Punct` variant breaks an exhaustive match | Only `as_str` matches exhaustively; the compiler flags it and this phase adds the arm. |
| Accidentally enabling attributes early | Parser/AST are untouched; `@` only produces a token. |

---

## 11. Frozen decisions

1. `@` is a single-character punctuation token, **not** a keyword.
2. Its spelling is exactly `"@"`.
3. This phase is lexer-only; attribute parsing is Phase 32.

---

## 12. Open decisions

- The `@` placement grammar (item/field/local/parameter) is decided in Phase 32.
- Whether `@` may ever start a multi-character token (none planned).
