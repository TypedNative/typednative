# Phase 59 — Unicode Text Foundations (`std.text`)

> **Revision:** 2 · **Spec:** frozen
> **Implementation status:** Done — rev 2: `std.text` implemented (scalars, iteration by scalar, one-scalar UTF-8, the ASCII family, UCD 18.0.0 properties in a fragment linked on use); nothing is promised in `meta`.

<!-- revision-notes -->
> **Revision:** 2 (2026-12-05): §2.6 no longer promises the `ascii_*` family in `meta`: the `meta` evaluator cannot call an ordinary function or evaluate `match`, and a `meta function` cannot be called at run time (E4206). No function of `std.text` is promised in `meta`.
> **Revision:** 1 (2026-12-05, new phase): adopts `docs/design/unicode-scalars-design.md` (owner-approved 2026-12-05). Library only (no language change): iteration is `text.chars(s)`; property tables are generated from a vendored UCD 18.0.0 into a runtime fragment linked on use (the Phase 58 §2.6 item 5 pattern).

Depends on: 03 (`char`, `string`, `T?`, `Result`), 45 (`meta` evaluation, E4213), 50 (`alloc.string`), 58 (the
fragment-on-use mechanism).

## 1. Scope

`std.text` lets a program work on text by Unicode scalar value rather than by byte: convert a `char` to and from
its number, walk a `string` or `alloc.string.StringSlice` scalar by scalar, decode and encode one scalar of UTF-8,
and ask the Unicode Character Database (UCD) 18.0.0 what a character is.

**Non-goals (v1):** `for c of s` directly over a string (iteration goes through `chars`); full (one-to-many) and
locale-sensitive case mapping of strings; case-insensitive comparison; normalization; grapheme clusters; word,
line and sentence breaking; scripts, bidi, East Asian width, character names; new encodings.

[Phase 61](phase-61-unicode-normalization-graphemes.md) extends this foundation with normalization and grapheme clusters.

## 2. Rules

<a id="P59.2.1"></a>
### 2.1 Scalars

1. `scalar(read c: char): u32` is the Unicode scalar value of `c`.
2. `from_scalar(read n: u32): char?` is the character whose scalar value is `n`, or `none` when `n` is a
   surrogate (0xD800-0xDFFF) or greater than 0x10FFFF. `is_scalar(read n: u32): bool` is the same test.
3. `utf8_len(read c: char): usize` is the length of `c`'s UTF-8 encoding (1 to 4).

<a id="P59.2.2"></a>
### 2.2 Iteration

1. `chars(read s)` returns a `Chars` iterator over the scalars of `s`, in order, for `s` a `string` or a
   `StringSlice` (one `overload` group). `Chars.next(write self): char?`.
2. `char_indices(read s)` returns a `CharIndices` iterator yielding `CharIndex { offset: usize, value: char }`,
   where `offset` is the byte offset of the scalar's first byte. `CharIndices.next(write self): CharIndex?`.
3. `scalar_count(read s): usize` is the number of scalars of `s`.
4. Iteration does not allocate and does not validate: a `string` and a `StringSlice` are valid UTF-8 by
   construction. An iterator over a `StringSlice` is subject to the view rules of its source.

<a id="P59.2.3"></a>
### 2.3 UTF-8

1. `decode_utf8(read bytes: Slice<u8>, at: usize): Result<Decoded, alloc.string.Utf8Error>` decodes the scalar
   whose encoding starts at byte `at`: `Decoded { value: char, length: usize }`. An overlong form, an encoded
   surrogate, a value above 0x10FFFF, a truncated sequence, a byte that cannot start a sequence, and `at` not
   less than the length are `Err(InvalidUtf8(offset))`, with the offset `StringSlice.from_utf8` reports for
   the same bytes (`at` itself when `at` is out of range).
2. `push_char(write out: alloc.string.String, read c: char): void` appends `c`'s UTF-8 encoding.

<a id="P59.2.4"></a>
### 2.4 Character properties

1. `GeneralCategory` is the enum `Lu, Ll, Lt, Lm, Lo, Mn, Mc, Me, Nd, Nl, No, Pc, Pd, Ps, Pe, Pi, Pf, Po, Sm, Sc,
   Sk, So, Zs, Zl, Zp, Cc, Cf, Cs, Co, Cn` (the UCD values; `Cn` is every unassigned code point).
2. `general_category(read c: char): GeneralCategory`; `is_alphabetic`, `is_whitespace`, `is_uppercase`,
   `is_lowercase` (`(read c: char): bool`) are the UCD properties Alphabetic, White_Space, Uppercase and
   Lowercase; `digit_value(read c: char): u32?` is the decimal digit value of a `Nd` character and `none`
   otherwise.
3. `to_upper`, `to_lower`, `to_title` (`(read c: char): char`) are the UCD simple case mappings and
   `fold_case` the simple case folding (CaseFolding statuses C and S); each returns `c` when it has no mapping.
4. `unicode_version(): string` is `"18.0.0"`.
5. The tables come from the UCD files vendored in `third_party/ucd/` and are linked into a program only when a
   program body reaches a property query (Phase 58 §2.6 item 5). Upgrading the Unicode version is a
   regeneration and a revision of this phase.

<a id="P59.2.5"></a>
### 2.5 ASCII

`is_ascii`, `is_ascii_alphabetic`, `is_ascii_digit`, `is_ascii_alphanumeric`, `is_ascii_whitespace` (space, tab,
line feed, carriage return, form feed), `is_ascii_uppercase`, `is_ascii_lowercase` (`(read c: char): bool`),
`ascii_to_upper`, `ascii_to_lower` (`(read c: char): char`, a non-ASCII-letter returned unchanged) and
`ascii_digit_value(read c: char): u32?` never reach the property tables.

<a id="P59.2.6"></a>
### 2.6 Compile-time evaluation

No function of `std.text` is promised in `meta` (rev 2). A `meta` evaluation that calls one is E4213.

## 3. Diagnostics

No new code. E4213 (Phase 42) reports a `meta` evaluation that calls a `std.text` function.

## 4. Test plan

- Generator: `scripts/gen_ucd.py --self-test` (fixed code points, one sample per block newer than the Python
  cross-check database) and `--cross-check` (general category, decimal value and simple mappings against Python's
  `unicodedata`; every difference explained in an allowlist).
- Runtime: `crates/runtime-c/tests/unicode.rs` (range edges, unassigned, private use, mappings, version).
- Language fixtures `tests/text/`: scalars and rejections; iteration over 1-4 byte text and the empty string,
  offsets; malformed UTF-8 offsets against `from_utf8`; properties and mappings; a
  property query in `meta` is E4213.
- Linking: `crates/driver/tests/text_link.rs` (an iteration-only program carries no table; a program reaching a
  property through a helper module does).
