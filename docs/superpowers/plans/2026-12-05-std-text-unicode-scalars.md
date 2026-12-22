# `std.text` (Unicode scalar foundations) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A `std.text` module that walks text by Unicode scalar, converts `char` to and from its number, decodes/encodes UTF-8 one scalar at a time, and answers UCD 18.0.0 character properties.

**Architecture:** Scalars, iteration, UTF-8 and the `ascii_*` family are TypedNative source (`crates/resolve/src/std_text.tn`, embedded like `std_date.tn`). Property tables are generated from a vendored UCD into C (`crates/runtime-c/src/unicode_generated.c`) and linked as a fragment only when a program body reaches a `tn_uc_*` entry, with weak aborting stubs otherwise (the Phase 58 zone pattern).

**Tech Stack:** TypedNative stdlib, C runtime (`crates/runtime-c`), Rust driver (`crates/driver`), Python generator (`scripts/gen_ucd.py`), UCD 18.0.0.

**Spec:** `docs/design/unicode-scalars-design.md` (owner-approved 2026-12-05). The plan argues from it; read both.

## Global Constraints

- Spec changes go **CHANGELOG first**; the new phase document, `docs/plans/README.md`, `docs/IMPLEMENTATION_PLAN.md` and `docs/status/phase-59.md` stay synchronized; `python scripts/check_status.py --self-test && python scripts/check_status.py` must pass after every docs edit.
- **No language change**: iteration is `for c of text.chars(s)`; `for c of s` stays undefined.
- **No default parameters**; one name over several types is an `overload { ... }` group of exported members (the `std_date.tn` style).
- UCD version **18.0.0**; source `https://www.unicode.org/Public/UCD/latest/ucd/UCD.zip`, 5 657 953 bytes, SHA-256 `7b3e555514060b92290d154f53655c5eb0fa62b16eb04c03434ff72d1a66a0d8`. The already-downloaded copy is extracted at `%LOCALAPPDATA%\Temp\claude\tn-tmp\ucd-dl\x\` (re-download only if it is gone).
- Only `ascii_*` is promised in `meta`; it uses `char` comparisons and literals only (no `scalar`, no representation access, no native call).
- A program that calls only `ascii_*`, `chars`/`char_indices`/`scalar_count`, `scalar`/`from_scalar`/`is_scalar`/`utf8_len` and the UTF-8 functions must not link the tables.
- Native entries carry `@effect_ceiling("none")` like the `tn_tz_*` ones.
- Build/test with `TEMP`/`TMP` = `%LOCALAPPDATA%\Temp\claude\tn-tmp`; scratch via `test_support::scratch::Scratch`.
- Commit only this work's hunks (another session's `docs/status/phase-51.md` change is never committed); no push.

## Review Focus

1. **Surrogates and the scalar ceiling** — `from_scalar(0xD800)`, `from_scalar(0xDFFF)`, `from_scalar(0x110000)` are `none`; `from_scalar(0xD7FF)`, `from_scalar(0xE000)`, `from_scalar(0x10FFFF)` are `some`. Test in Task 3.
2. **Malformed UTF-8 shapes** — overlong `C0 80`, encoded surrogate `ED A0 80`, `F4 90 80 80` (above 10FFFF), a truncated `E2 82`, a lone continuation `80`, and `at` equal to the length: each is `Err(InvalidUtf8(offset))` with the same offset `StringSlice.from_utf8` reports. Test in Task 5.
3. **Four-byte text and offsets** — `char_indices("a€😀b")` yields offsets `0, 1, 4, 8`; `scalar_count` is `4` while the byte length is `9`. Test in Task 4.
4. **Mappings that are not involutions** — `to_upper('ß')` is `'ß'` (no simple mapping), `to_title('ǆ')` is `'ǅ'`, `fold_case('K')` (U+212A KELVIN SIGN) is `'k'`, `to_lower('İ')` (U+0130) is `'i'` only if UnicodeData lists it (it does: `0069`). Test in Task 6.
5. **Unassigned and private-use** — `general_category` of U+0378 is `Cn`, of U+E000 is `Co`, of U+D800 is not reachable as a `char` (no test), of U+10FFFF is `Cn`; `is_alphabetic` of each is false. Test in Task 6.

---

### Task 1: Specification and vendored data

**Files:**
- Modify: `docs/plans/CHANGELOG.md`, `docs/plans/README.md`, `docs/IMPLEMENTATION_PLAN.md`
- Create: `docs/plans/phase-59-unicode-text-foundations.md`, `docs/status/phase-59.md`, `third_party/ucd/` (files below), `third_party/ucd/VERSION`, `third_party/ucd/SHA256SUMS`, `third_party/ucd/license.txt`

**Interfaces:**
- Produces: the normative surface of sections 7.2-7.6 of the design, copied as Phase 59 §2 (signatures exactly as Tasks 3-6 below), and `third_party/ucd/` with `UnicodeData.txt`, `DerivedCoreProperties.txt`, `PropList.txt`, `CaseFolding.txt`, `DerivedAge.txt`, `extracted/DerivedGeneralCategory.txt`.

- [ ] **Step 1:** CHANGELOG entry first (Phase 59 rev 1, 2026-12-05: `std.text` specified), then the phase document: `Revision: 1`, `Implementation status: Not started` banner, §2 surface, §3 diagnostics (none new; E4213 for `meta` reuse), §4 test plan from design §8. Add the README row (`phase-59-unicode-text-foundations.md | Unicode Text Foundations (std.text) | 03, 45, 50, 58 | Not started | rev 1 ...`) and the IMPLEMENTATION_PLAN row; create the status file.
- [ ] **Step 2:** Copy the six UCD files plus `ReadMe.txt` into `third_party/ucd/` (keeping `extracted/`), write `VERSION` (`18.0.0`), `SHA256SUMS` (one line per vendored file plus the zip hash above), and `license.txt` (the Unicode License v3 text from `https://www.unicode.org/license.txt`, already covered by the owner's download approval).
- [ ] **Step 3:** Run `python scripts/check_status.py --self-test && python scripts/check_status.py`. Expected: both exit 0.
- [ ] **Step 4:** Commit (`docs(text): Phase 59 specification; vendor UCD 18.0.0`).

### Task 2: Table generator

**Files:**
- Create: `scripts/gen_ucd.py`, `crates/runtime-c/src/unicode_generated.c`

**Interfaces:**
- Produces (C, all `static const` in the generated file): `tn_ucd_version` (`"Unicode 18.0.0 tables"`, the link test's marker; Task 3 exposes only `18.0.0` from it); `tn_ucd_gc_first[]`, `tn_ucd_gc_last[]` (`uint32_t`), `tn_ucd_gc_value[]` (`uint8_t`, index into the design's `GeneralCategory` order `Lu Ll Lt Lm Lo Mn Mc Me Nd Nl No Pc Pd Ps Pe Pi Pf Po Sm Sc Sk So Zs Zl Zp Cc Cf Cs Co Cn`), `tn_ucd_gc_count`; for each binary property P in `alphabetic, white_space, uppercase, lowercase`: `tn_ucd_P_first[]`, `tn_ucd_P_last[]`, `tn_ucd_P_count`; `tn_ucd_digit_first[]` (`uint32_t`, the code point whose value is 0; every Nd run is ten consecutive scalars), `tn_ucd_digit_count`; for each map M in `upper, lower, title, fold`: `tn_ucd_M_from[]`, `tn_ucd_M_to[]` (`uint32_t`, sorted by `from`), `tn_ucd_M_count`.
- Ranges cover only assigned non-`Cn` code points; a code point in no range is `Cn`.

- [ ] **Step 1: Write the self-test.** `python scripts/gen_ucd.py --self-test` asserts at least: gc(`A`)=Lu, gc(U+0378)=Cn, gc(U+E000)=Co, gc(U+10FFFF)=Cn, gc(U+01C5)=Lt; alphabetic(U+00AA)=true; white_space(U+3000)=true; digit(U+0966)=0, digit(U+FF19)=9; upper(`ß`) absent; title(U+01C6)=U+01C5; fold(U+212A)=U+006B; lower(U+0130)=U+0069; plus one sample character per block whose `DerivedAge` is newer than 15.1, each with its gc as printed in `DerivedGeneralCategory.txt`.
- [ ] **Step 2:** Run it before writing the parser. Expected: FAIL (no tables).
- [ ] **Step 3:** Implement the parser and the C writer. General category comes from `extracted/DerivedGeneralCategory.txt`; the four binary properties from `DerivedCoreProperties.txt` (Alphabetic, Uppercase, Lowercase) and `PropList.txt` (White_Space); decimal digits and simple mappings from `UnicodeData.txt` fields 6 (decimal digit), 12 (upper), 13 (lower), 14 (title, empty means the upper mapping); folding from `CaseFolding.txt` statuses C and S only. The C file starts with a comment naming the script and the version. `--cross-check` compares, for code points whose `DerivedAge` is not newer than `unicodedata.unidata_version`: gc (`unicodedata.category`), decimal value (`unicodedata.decimal`), and simple upper/lower mappings (`str.upper()`/`str.lower()` when the result is one scalar). The binary properties are not cross-checked: Python has no exact equivalent. A difference not in the script's `KNOWN_CHANGES` allowlist (entries: code point, property, the UCD change that explains it) makes it exit 1.
- [ ] **Step 4:** Run `python scripts/gen_ucd.py`, `--self-test`, `--cross-check`. Expected: the C file is written; self-test and cross-check exit 0; record the allowlist size and the generated file size in the commit message.
- [ ] **Step 5:** Commit.

### Task 3: Runtime fragment

**Files:**
- Create: `crates/runtime-c/src/unicode.c`, `crates/runtime-c/src/unicode_stubs.c`, `crates/runtime-c/tests/unicode.rs`
- Modify: `crates/runtime-c/src/lib.rs` (include the stubs after `tz_stubs.c`; `pub const UNICODE_RUNTIME = concat!(unicode_generated.c, "\n", unicode.c)`), `crates/codegen-llvm/src/runtime.rs` and `lib.rs` (`pub fn unicode_fragment_source()`), `scripts/linux-probe.ps1` (add `unicode` to the `-RuntimeTests` list)

**Interfaces:**
- Produces (C, all `int64_t` arguments/results, `cp` a scalar value):
  `tn_uc_general_category(cp)` → 0..29 (design order); `tn_uc_property(cp, which)` → 0/1, `which` 0 alphabetic, 1 white_space, 2 uppercase, 3 lowercase; `tn_uc_digit_value(cp)` → 0..9 or −1; `tn_uc_map(cp, which)` → mapped scalar or `cp`, `which` 0 upper, 1 lower, 2 title, 3 fold; `tn_uc_version_ptr()` (`const uint8_t*`), `tn_uc_version_len()`.
  Weak stubs print `typednative: Unicode data is not linked into this program` and abort.

- [ ] **Step 1: Write the failing test** `unicode_lookups_match_the_tables` in `crates/runtime-c/tests/unicode.rs` (shape of `tz.rs`: compile `UNICODE_RUNTIME` + a C driver with `clang -O1 -Wall -Wextra -Werror`, compare stdout). Assertions: the Review Focus 4 and 5 values, range edges (the first and last code point of the `Lu` range containing U+0041 and of one CJK range), `which` out of range returns 0 / `cp`, version `18.0.0`.
- [ ] **Step 2:** `cargo test -p runtime-c --test unicode`. Expected: FAIL (`UNICODE_RUNTIME` missing).
- [ ] **Step 3:** Implement `unicode.c` (binary search over the range and map tables) and the stubs; wire the constant and `unicode_fragment_source`.
- [ ] **Step 4:** Run the test again and `cargo test -p runtime-c` (the GC_RUNTIME still compiles with the new stubs). Expected: PASS.
- [ ] **Step 5:** Commit.

### Task 4: Module, scalars and `ascii_*`

**Files:**
- Create: `crates/resolve/src/std_text.tn`, `tests/text/scalars.tn` + `.expected`, `tests/text/ascii.tn` + `.expected`, `tests/text/ascii_in_meta.tn` + `.expected`
- Modify: `crates/resolve/src/stdlib.rs` (`pub const STD_TEXT: &str = include_str!("std_text.tn");`, the `"std.text"` arm beside `"std.date"`, and both module lists that contain `"std.date"`), `crates/analysis/src/members.rs` (`"std.text"` beside `"std.date"`)

**Interfaces:**
- Produces: `export function scalar(read c: char): u32`, `from_scalar(read n: u32): char?`, `is_scalar(read n: u32): bool`, `utf8_len(read c: char): usize`; `is_ascii`, `is_ascii_alphabetic`, `is_ascii_digit`, `is_ascii_alphanumeric`, `is_ascii_whitespace` (space, `\t`, `\n`, `\r`, U+000C), `is_ascii_uppercase`, `is_ascii_lowercase` (`read c: char): bool`), `ascii_to_upper`/`ascii_to_lower` (`read c: char): char`, non-ASCII returned unchanged), `ascii_digit_value(read c: char): u32?`.

- [ ] **Step 1: Write the failing fixtures.** `scalars.tn` prints `scalar('A')`=65, `scalar('é')`=233, `scalar('😀')`=128512, the Review Focus 1 results, `utf8_len` of `'A'`/`'é'`/`'€'`/`'😀'` = `1 2 3 4`, and the round trip `from_scalar(scalar(c)) == c` for those four. `ascii.tn` covers each `ascii_*` on a letter, a digit, a space, `'É'` (all false / unchanged). `ascii_in_meta.tn` uses `ascii_digit_value('7')` and `ascii_to_upper('q')` inside a `meta function` whose result sizes a `const` (prints `7` and `Q`).
- [ ] **Step 2:** `cargo build -p driver && target/debug/tn.exe test tests/text`. Expected: FAIL (`std.text` unknown, E0201/E0202).
- [ ] **Step 3:** Create the module and register it. `scalar`/`from_scalar` are `trusted` reads/writes of the 4-byte representation through `address_of` (the `text_byte` shape in `std_date.tn`); `ascii_*` use `char` comparisons and literals only.
- [ ] **Step 4:** Run the three fixtures. Expected: PASS.
- [ ] **Step 5:** Commit.

### Task 5: Iteration and UTF-8

**Files:**
- Create: `tests/text/chars.tn` + `.expected`, `tests/text/utf8.tn` + `.expected`
- Modify: `crates/resolve/src/std_text.tn`; `crates/resolve/src/stdlib.rs` (`ALLOC_STRING`: extract the sequence-decoding core of `StringSlice.from_utf8` into an exported `internal`-to-stdlib helper both use — `export trusted function utf8_decode_at(read bytes: Slice<u8>, at: usize): Result<Utf8Scalar, Utf8Error>` with `export struct Utf8Scalar { value: u32, length: usize }`)

**Interfaces:**
- Consumes: `alloc.string.Utf8Error`, `utf8_decode_at` above, `scalar`/`from_scalar` (Task 4).
- Produces: `export struct Chars`, `export struct CharIndices`, `export struct CharIndex { offset: usize, value: char }`, `export struct Decoded { value: char, length: usize }`; `chars = overload { chars_string, chars_slice }` (`read s: string` / `read s: StringSlice`, result `Chars`), `char_indices = overload { ... }` (result `CharIndices`), `scalar_count = overload { ... }` (result `usize`); `Chars.next(write self): char?`, `CharIndices.next(write self): CharIndex?`; `decode_utf8(read bytes: Slice<u8>, at: usize): Result<Decoded, Utf8Error>`; `push_char(write out: String, read c: char): void`.

- [ ] **Step 1: Write the failing fixtures.** `chars.tn`: iterate `""` (no output), `"abc"`, `"a€😀b"` (prints each scalar), `char_indices("a€😀b")` (offsets `0 1 4 8`), `scalar_count` (`4`), and the same over a `StringSlice` made with `StringSlice.from_utf8`. `utf8.tn`: `decode_utf8` on valid 1-4 byte sequences (value and length), each Review Focus 2 shape with its offset, and `from_utf8` on the same bytes printing the same offset; `push_char` of `'a'`, `'é'`, `'€'`, `'😀'` into a `String`, then its byte length `10`.
- [ ] **Step 2:** Run them. Expected: FAIL (names undefined).
- [ ] **Step 3:** Implement: extract `utf8_decode_at` from `from_utf8` (which then calls it, keeping its offsets); `Chars`/`CharIndices` hold the source's pointer, byte length and position and decode without validation (`string` and `StringSlice` are valid UTF-8 by construction); `decode_utf8` wraps `utf8_decode_at` and maps the scalar with `from_scalar`; `push_char` writes the 1-4 bytes with `push_bytes_unchecked`.
- [ ] **Step 4:** Run the fixtures, then `target/debug/tn.exe test tests` (the `from_utf8` refactor must keep every existing `alloc.string`/encoding fixture green). Expected: PASS, corpus 0 failures.
- [ ] **Step 5:** Commit.

### Task 6: Properties and linking on use

**Files:**
- Create: `tests/text/properties.tn` + `.expected`, `tests/text/property_in_meta_e4213.tn`, `crates/driver/tests/text_link.rs`
- Modify: `crates/resolve/src/std_text.tn`, `crates/driver/src/pipeline.rs` (`program_uses_unicode` = `program_reaches_native(.., |n| n.starts_with("tn_uc_"))`; `<native:unicode-runtime>` in the fingerprint and a `link::Fragment { name: "unicode", .. }` beside the `"tz"` ones)

**Interfaces:**
- Consumes: Task 3's C entries (declared `@effect_ceiling("none") extern(native)` in the module), Task 4's `ascii_*` and `scalar`.
- Produces: `export enum GeneralCategory { Lu, ..., Cn }` (design order); `general_category(read c: char): GeneralCategory`, `is_alphabetic`, `is_whitespace`, `is_uppercase`, `is_lowercase` (`: bool`), `digit_value(read c: char): u32?`, `to_upper`, `to_lower`, `to_title`, `fold_case` (`: char`), `unicode_version(): string`. Each answers ASCII without the native call.

- [ ] **Step 1: Write the failing tests.** `properties.tn`: Review Focus 4 and 5 values; `general_category('A')` Lu, `('a')` Ll, `('5')` Nd, `(' ')` Zs, `('€')` Sc; `is_whitespace` of U+3000; `digit_value` of U+0966 and U+FF19; `unicode_version()` `18.0.0`. `property_in_meta_e4213.tn`: `general_category('é')` inside a `meta function` used in a `const` → `//~ ERROR E4213`. `text_link.rs` (shape of `date_link.rs`): the marker is the version string the generator writes as `tn_ucd_version` = `"Unicode 18.0.0 tables"` (Task 2; `tn_uc_version_ptr` returns the part after the 8-byte prefix `"Unicode "` up to the space, so `unicode_version()` is still `18.0.0`); a program using only `chars` and `ascii_*` does not contain the bytes `Unicode 18.0.0 tables`, and a program reaching `general_category` through a helper module contains them and prints `Lu`.
- [ ] **Step 2:** Run them. Expected: FAIL.
- [ ] **Step 3:** Implement the functions, the externs and the driver detection (mirror `program_uses_zones`).
- [ ] **Step 4:** Run the three tests, then `cargo test -p driver --test text_link` and the negative control: force `program_uses_unicode` to `false`, confirm the helper-module program aborts with the stub message, revert.
- [ ] **Step 5:** Commit.

### Task 7: Documentation and gates

**Files:**
- Modify: `manual/09-stdlib.md` (a `std.text` row and paragraph; `manual/02-types.md` §2.17 row `char ↔ integer conversion` now points to `text.scalar`/`text.from_scalar`), `docs/plans/phase-59-unicode-text-foundations.md` (banner Done, rev 2 if any normative text changed during implementation — CHANGELOG first), `docs/status/phase-59.md`, README / IMPLEMENTATION_PLAN rows, `AGENTS.md` (Last run entry)

- [ ] **Step 1:** Update the docs; run `python scripts/check_status.py --self-test && python scripts/check_status.py`. Expected: exit 0.
- [ ] **Step 2:** Gates: `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets --all-features -- -D warnings`; `cargo build -p driver`; `target/debug/tn.exe test tests` (0 failed); `cargo test -p runtime-c --test unicode`; `cargo test -p driver --test text_link`; `python scripts/reverify_gaps.py` (REGRESSION=0); `python scripts/gen_ucd.py --self-test`; `scripts/linux-probe.ps1 -RuntimeTests -OnlyTests text_link` (Linux `unicode` runtime test and corpus pass). Expected: all pass; report any failure with its output.
- [ ] **Step 3:** Record the run in `AGENTS.md`; commit.
