# Text encodings (Phase 60) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Extend `alloc.encoding` with UTF-16BE/UTF-32 codecs, lossy (U+FFFD) decoders, BOM sniffing and BOM-aware codecs, ASCII/Latin-1/Windows-1252, canonical base64url, and make the `core.encoding` one-shot engines give codecs their final call.

**Architecture:** All new codecs are new structs in `alloc.encoding` built on shared `internal` free functions; the existing codec structs keep their field lists. New TypedNative source goes in `crates/resolve/src/alloc_encoding_codecs.tn`, appended to `ALLOC_ENCODING` with `concat!(..., include_str!(...))`; the BOM types go in `CORE_ENCODING`; the UTF-8 classifier goes in `ALLOC_STRING`. No runtime, compiler or language change.

**Tech Stack:** TypedNative stdlib source embedded in `crates/resolve/src/stdlib.rs`, `.tn` fixtures with `.expected` sidecars, Python cross-check script.

**Spec:** `docs/design/text-encodings-design.md` (revision 2, owner-approved 2026-12-05). Background: `reports/Revisão do design de codificações.md` (local, git-ignored).

## Global Constraints

- Spec changes go **CHANGELOG first**; `docs/plans/phase-60-text-encodings.md` (new), the Phase 50 revision, `docs/plans/README.md`, `docs/IMPLEMENTATION_PLAN.md` and `docs/status/phase-60.md` stay in sync; `python scripts/check_status.py --self-test && python scripts/check_status.py` passes after every docs edit.
- **Frozen field lists:** `Utf8Decoder`, `Utf8Encoder`, `Utf16LeDecoder`, `Utf16LeEncoder`, `Base64Decoder`, `Base64Encoder`, `HexDecoder`, `HexEncoder` keep their fields exactly. The only behavior change to an existing codec is design §7.6 item 3 (`Utf16LeEncoder` rejects every ill-formed sequence).
- No new error variants; encoders have no `IncompleteInput` (an unterminated final input is `InvalidInput`).
- Compare fieldless enums with `match`, never `==`.
- No default parameters; constructors are associated functions (`Type.name()`), the existing `extension X { function new(): X }` shape.
- Every existing encoding fixture keeps its output byte for byte (list in design §8, last bullet).
- Build/test with `TEMP`/`TMP` = `%LOCALAPPDATA%\Temp\claude\tn-tmp`. A single fixture runs with `target/debug/tn.exe test <path>` after `cargo build -p driver`.
- Commit only this work's hunks (another session's `docs/status/phase-51.md` change is never committed); no push. If `docs/plans/phase-51-os-filesystem-process-library.md` has uncommitted foreign changes when Task 9 runs, skip its pointer edits and record that.

## Review Focus

1. **Lossy output independent of chunk boundaries** — `E2 82 | 41` fed as two chunks gives the same `EF BF BD 41` as one chunk; `F0 9F | 98 | 41` likewise. Test in Task 3 (byte-at-a-time drive).
2. **Output region too small for one unit** — a 1-byte output when a U+FFFD, a 4-byte scalar or a 3-byte BOM is due must give `NeedOutput` with nothing written, then succeed with room. Test in Tasks 3, 4, 5.
3. **Engine final call must not disturb finished codecs** — a codec that returns `Finished` on its first call is not called again; hex/base64/UTF-8 engine fixtures keep their outputs. Test in Task 2.
4. **BOM-only and empty streams** — `EF BB BF` alone decodes to nothing with `chosen() == Utf8`; empty input at `final` decodes to nothing with `chosen()` equal to the fallback. Test in Task 5.
5. **WTF-8 surrogate bytes into an encoder** — `ED A0 80` into `Utf16Encoder`, `Utf32Encoder`, the existing `Utf16LeEncoder` and the single-byte encoders is `InvalidInput`, never output. Test in Tasks 4 and 6.

---

### Task 1: Specification

**Files:**
- Modify: `docs/plans/CHANGELOG.md`, `docs/plans/phase-50-core-standard-library.md` (§6.3.2, revision 119), `docs/plans/README.md`, `docs/IMPLEMENTATION_PLAN.md`
- Create: `docs/plans/phase-60-text-encodings.md`, `docs/status/phase-60.md`

**Interfaces:**
- Produces: Phase 60 §2 restating design §7.1-7.9 as numbered rules (names and constructors exactly as design §7.1's table), §3 diagnostics (none new), §4 test plan from design §8; dependencies 50, 51, 59. Phase 50 rev 119: §6.3.2 gains the final-call rule of design §7.8.

- [ ] **Step 1:** CHANGELOG entries first (Phase 60 rev 1: text encodings specified; Phase 50 rev 119: the step engines give the codec its final call), then the Phase 60 document (`Revision: 1`, `Implementation status: Not started`), the Phase 50 §6.3.2 paragraph and its banner/revision note, the README and IMPLEMENTATION_PLAN rows (`phase-60-text-encodings.md | Text Encodings | 50, 51, 59 | Not started | rev 1 ...`), and the status file.
- [ ] **Step 2:** Run `python scripts/check_status.py --self-test && python scripts/check_status.py`. Expected: both exit 0.
- [ ] **Step 3:** Commit (`docs(encoding): Phase 60 specification; Phase 50 rev 119 final call`).

### Task 2: Final call in `decode_into`/`encode_into`

**Files:**
- Create: `tests/layers/core_encoding_final_call.tn` + `.expected`
- Modify: `crates/resolve/src/stdlib.rs` (`CORE_ENCODING`: `decode_into`, `encode_into`)

**Interfaces:**
- Produces: engines that, when the input is exhausted and the last call passed `final = false`, call the codec once more with an empty input tail and `final = true` and return that step's accumulated result (or its error).

- [ ] **Step 1: Write the failing fixture.** A user `DecodeCodec` that holds one byte: on a non-final call it consumes the byte and answers `NeedInput` with nothing produced; on the final call it emits the held byte and answers `Finished`. `decode_into` over `[65]` must print `1 1 Finished`. The same shape for an `EncodeCodec` with `encode_into`. A third codec that answers `Finished` on the first call counts its calls and must print `1`.
- [ ] **Step 2:** `cargo build -p driver; target/debug/tn.exe test tests/layers/core_encoding_final_call.tn`. Expected: FAIL (status `NeedInput`, produced 0).
- [ ] **Step 3:** Implement the rule in both engines (no other behavior change; a codec whose step already passed `final = true` is not called again).
- [ ] **Step 4:** Run the fixture, then `target/debug/tn.exe test tests/layers` and `target/debug/tn.exe test tests/text`. Expected: PASS, 0 failed (`core_encoding_engine`, `path_encoded`, `alloc_encoding_*` unchanged).
- [ ] **Step 5:** Commit.

### Task 3: UTF-8 classifier and lossy UTF-8 decoders

**Files:**
- Create: `crates/resolve/src/alloc_encoding_codecs.tn`, `tests/layers/encoding_utf8_lossy.tn` + `.expected`
- Modify: `crates/resolve/src/stdlib.rs` (`ALLOC_STRING`: the classifier; `ALLOC_ENCODING` becomes `concat!(<current text>, include_str!("alloc_encoding_codecs.tn"))`)

**Interfaces:**
- Produces (in `alloc.string`, `internal`):
  `enum Utf8Class { Valid(u32, usize), Incomplete, Invalid(usize) }` (scalar and length; or the maximal-subpart length k ≥ 1) and `function utf8_classify(read bytes: Slice<u8>, at: usize): Utf8Class` — `Incomplete` when the bytes from `at` are a well-formed prefix the slice ends inside (the caller decides what end-of-stream means), ranges by Table 3-7 (design §7.3).
- Produces (in `alloc.encoding`): `Utf8LossyDecoder.new()`; `Utf8BomDecoder.new()`, `Utf8BomDecoder.lossy()`; each lossy decoder has `replacements(read self): usize`. All implement `encoding.DecodeCodec<encoding.DecodeError, encoding.Utf8Text>`. Shared internal helpers used by later tasks: `write_replacement(write output: Slice<u8>, at: usize)` (writes `EF BF BD`) and `utf8_write_scalar(write output: Slice<u8>, at: usize, value: u32): usize`.

- [ ] **Step 1: Write the failing fixture.** Print the hex of the lossy output and `replacements()` for: Unicode 18 Table 3-8 `C0 AF E0 80 BF F0 81 82 41` (8 U+FFFD then `41`), 3-9 `ED A0 80 ED BF BF ED AF 41` (8, `41`), 3-10 `F4 91 92 93 FF 41 80 BF 42` (5, `41`, 2, `42`), 3-11 `E1 80 E2 F0 91 92 F1 BF 41` (4, `41`); `C0 80` (2), `ED A0 80` (3), `F4 90 80 80` (4), `F0 9F 98 41` (1, `41`), `E2 82` at end (1), `C2 3E` (U+FFFD then `3E`, the delimiter survives). Drive each one byte at a time through the `Decoder` adapter (the `Drip` reader of `alloc_encoding_utf16_le.tn`) and in one chunk; both must match (Review Focus 1). A 2-byte output region when U+FFFD is due gives `NeedOutput` with produced 0 (Review Focus 2). `Utf8BomDecoder.new()` on `EF BB BF 41` gives `41`, on `41` gives `41`, on `EF BB` at end gives `IncompleteInput` (strict) and U+FFFD (lossy).
- [ ] **Step 2:** Build and run the fixture. Expected: FAIL (names undefined).
- [ ] **Step 3:** Implement the classifier, the two decoder structs and the shared helpers. Do not change `utf8_decode_at`, `from_utf8`, `Utf8Decoder` or `std.text`.
- [ ] **Step 4:** Run the fixture, then `target/debug/tn.exe test tests` (0 failed).
- [ ] **Step 5:** Commit.

### Task 4: UTF-16 and UTF-32 codecs

**Files:**
- Create: `tests/layers/encoding_utf16_utf32.tn` + `.expected`
- Modify: `crates/resolve/src/alloc_encoding_codecs.tn`; `crates/resolve/src/stdlib.rs` (`Utf16LeEncoder.encode` only: reject any sequence `utf8_classify` calls `Invalid`)

**Interfaces:**
- Consumes: Task 3's `utf8_classify`, `write_replacement`, `utf8_write_scalar`; the existing `utf16_unit`, `utf16_lead`, `utf16_trail` helpers.
- Produces: `Utf16Decoder.le()`, `.be()`, `.le_lossy()`, `.be_lossy()`; `Utf32Decoder` with the same four; `Utf16Encoder.le()`, `.be()`, `.le_with_bom()`, `.be_with_bom()`; `Utf32Encoder` with the same four; lossy decoders have `replacements(read self): usize`. Decoders implement `DecodeCodec<DecodeError, Utf8Text>`, encoders `EncodeCodec<EncodeError, Utf8Text>`.

- [ ] **Step 1: Write the failing fixture.** Round trips of `a`, `é`, `€`, `😀` in all four byte orders with and without BOM (BOM bytes `FF FE`, `FE FF`, `FF FE 00 00`, `00 00 FE FF` printed first); `Utf16Decoder.le()`/`Utf16Encoder.le()` give the same bytes and errors as `Utf16LeDecoder`/`Utf16LeEncoder` on the existing `alloc_encoding_utf16_le.tn` inputs; strict errors (lone trail and out-of-order surrogate `InvalidInput`, odd byte and unpaired lead at end `IncompleteInput`, UTF-32 `00 D8 00 00` and `00 00 11 00` `InvalidInput`, 3 bytes at end `IncompleteInput`); lossy: `00 D8 41 00` (LE) gives U+FFFD then `A`, lone trail gives one U+FFFD, `00 D8 42` at end gives one U+FFFD (design §7.3), UTF-32 invalid unit one U+FFFD, 1-3 bytes at end one U+FFFD; every case also one byte at a time through the adapter; a 3-byte output region when a 4-byte scalar is due gives `NeedOutput`; an encoder `with_bom` on empty input emits only the BOM, and with a 1-byte output gives `NeedOutput` first (Review Focus 2); `ED A0 80` into `Utf16Encoder`, `Utf32Encoder` and `Utf16LeEncoder` is `InvalidInput` (Review Focus 5).
- [ ] **Step 2:** Build and run. Expected: FAIL.
- [ ] **Step 3:** Implement the four structs (endianness and mode as fields, constructors as associated functions) and the `Utf16LeEncoder` check.
- [ ] **Step 4:** Run the fixture, then `target/debug/tn.exe test tests` (0 failed; `alloc_encoding_utf16_le` and `path_encoded` unchanged).
- [ ] **Step 5:** Commit.

### Task 5: BOM sniffing and `BomDecoder`; `Utf8BomEncoder`

**Files:**
- Create: `tests/layers/encoding_bom.tn` + `.expected`
- Modify: `crates/resolve/src/stdlib.rs` (`CORE_ENCODING`), `crates/resolve/src/alloc_encoding_codecs.tn`

**Interfaces:**
- Produces (in `core.encoding`, exported): `enum UnicodeEncoding { Utf8, Utf16Le, Utf16Be, Utf32Le, Utf32Be }`, `struct Bom { encoding: UnicodeEncoding, length: usize }`, `enum BomSniff { Found(Bom), NotFound, NeedMore }`, `function sniff_bom(read bytes: Slice<u8>, final: bool): BomSniff` (candidates and `NeedMore` prefixes exactly as design §7.4).
- Produces (in `alloc.encoding`): `BomDecoder.new(fallback: encoding.UnicodeEncoding)`, `BomDecoder.lossy(fallback: encoding.UnicodeEncoding)`, `chosen(read self): encoding.UnicodeEncoding?`, `replacements(read self): usize`; `Utf8BomEncoder.new()`. `BomDecoder` dispatches by `match` over its stored encoding to the Task 3/4 decoders held in its fields.

- [ ] **Step 1: Write the failing fixture.** `sniff_bom` on every candidate, on each `NeedMore` prefix (`00`, `00 00`, `00 00 FE`, `EF`, `EF BB`, `FF`, `FF FE`, `FF FE 00`, `FE`) with `final` false (`NeedMore`) and true (`FF FE` and `FF FE 00` give UTF-16LE length 2; the rest `NotFound`), `FF FE 00 00` (UTF-32LE), `41` (`NotFound`). `BomDecoder.new(Utf8)` on each BOM-prefixed `A`, on `41`, on `EF BB BF` alone and on empty input (Review Focus 4), printing output hex and `chosen()`; the same streams one byte at a time through the adapter; through `decode_into` with input `FF FE` (decides at `final`: UTF-16LE, nothing out); lossy form with a malformed body counts `replacements()`. `Utf8BomEncoder.new()` on `41` gives `EF BB BF 41`, on empty input `EF BB BF`.
- [ ] **Step 2:** Build and run. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the fixture, then `target/debug/tn.exe test tests` (0 failed).
- [ ] **Step 5:** Commit.

### Task 6: ASCII, Latin-1, Windows-1252

**Files:**
- Create: `tests/layers/encoding_single_byte.tn` + `.expected`
- Modify: `crates/resolve/src/alloc_encoding_codecs.tn`

**Interfaces:**
- Consumes: `utf8_classify`, `utf8_write_scalar`.
- Produces: `AsciiDecoder`, `Latin1Decoder`, `Windows1252Decoder` (`DecodeCodec<DecodeError, Utf8Text>`) and `AsciiEncoder`, `Latin1Encoder`, `Windows1252Encoder` (`EncodeCodec<EncodeError, Utf8Text>`), each with `.new()`; the 32-entry table of design §7.5 as an internal function from byte to scalar and its inverse.

- [ ] **Step 1: Write the failing fixture.** All 256 bytes through each decoder (ASCII errors on 0x80; Latin-1 identity; Windows-1252 table, printing the 32 scalars of 0x80-0x9F), then back through the matching encoder (every Latin-1 and Windows-1252 byte round-trips); unmappable encodes (`€` into Latin-1, `é` into ASCII, U+0080 into Windows-1252: `InvalidInput`; U+0081 into Windows-1252 gives `81`); `ED A0 80` into each encoder `InvalidInput`; a 2-byte output when `0x80` must become `E2 82 AC` gives `NeedOutput`; a 4-byte scalar split across chunks into each encoder.
- [ ] **Step 2:** Build and run. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the fixture, then `target/debug/tn.exe test tests` (0 failed).
- [ ] **Step 5:** Commit.

### Task 7: base64url

**Files:**
- Create: `tests/layers/encoding_base64_url.tn` + `.expected`
- Modify: `crates/resolve/src/alloc_encoding_codecs.tn` (shared base64 quantum logic as free functions taking the alphabet; the existing `Base64Decoder`/`Base64Encoder` unchanged)

**Interfaces:**
- Produces: `Base64UrlDecoder.new()`, `.padded()`, `.any_padding()` (`DecodeCodec<DecodeError, Bytes>`); `Base64UrlEncoder.new()`, `.padded()` (`EncodeCodec<EncodeError, Bytes>`).

- [ ] **Step 1: Write the failing fixture.** RFC 4648 §10 vectors (`""`, `f`, `fo`, `foo`, `foob`, `fooba`, `foobar`) in both alphabets' url form, unpadded from `.new()` and padded from `.padded()`; bytes `FB FF` encode to `-_8` (vs `+/8=` standard); `.new()` rejects `QQ==` (`InvalidInput`), accepts `QQ`; `.padded()` rejects `QQ` (`IncompleteInput`) and accepts `QQ==`; `.any_padding()` accepts both; `+` and `/` are `InvalidInput` in url, `-` and `_` in the standard `Base64Decoder`; `Q` is `IncompleteInput`; `QQ=`, `QQ===`, `Q=Q=` are `InvalidInput`; non-zero trailing bits (`QR`) `InvalidInput`; every vector one byte at a time.
- [ ] **Step 2:** Build and run. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the fixture, then `target/debug/tn.exe test tests` (0 failed; `alloc_encoding_base64` unchanged).
- [ ] **Step 5:** Commit.

### Task 8: `Codec` values and cross-check

**Files:**
- Create: `tests/layers/encoding_codec_values.tn` + `.expected`, `scripts/encoding_crosscheck.py`
- Modify: `crates/resolve/src/stdlib.rs` (`ALLOC_ENCODING`: `Codec` gains `utf16_be`, `utf32_le`, `utf32_be`, `ascii`, `latin1`, `windows_1252`, `base64_url`; arms in `decode_all`/`encode_all` using the strict `.new()`/`.be()`/`.le()` forms; a comment that `Codec` is not closed)

**Interfaces:**
- Consumes: every strict codec of Tasks 4, 6, 7.

- [ ] **Step 1: Write the failing fixture.** Each new value through `reader.decode_all(.value, ...)` and `writer.encode_all(.value, ...)` on a short text, printing produced counts and bytes.
- [ ] **Step 2:** Build and run. Expected: FAIL.
- [ ] **Step 3:** Implement the arms.
- [ ] **Step 4:** Write `scripts/encoding_crosscheck.py`: builds a `.tn` program (in the scratch temp dir) that prints, for each single-byte decoder, the UTF-8 of all 256 bytes, and for each Unicode codec the encoding of a fixed scalar sample (`A é € 😀 U+FFFD U+10FFFF`); runs it with `target/debug/tn.exe run`; compares with Python `codecs` (`ascii`, `latin-1`, `cp1252`, `utf-16-le/be`, `utf-32-le/be`) with an allowlist for cp1252 bytes 81, 8D, 8F, 90, 9D (Python errors, we map to C1). Run it. Expected: exit 0, 0 unexplained differences, 5 allowlisted.
- [ ] **Step 5:** `target/debug/tn.exe test tests` (0 failed); commit.

### Task 9: Documentation and gates

**Files:**
- Modify: `docs/plans/phase-60-text-encodings.md` (banner Done; revision bump with CHANGELOG first only if a normative rule changed during implementation), `docs/status/phase-60.md`, README / IMPLEMENTATION_PLAN rows, `docs/plans/phase-51-os-filesystem-process-library.md` (status prose only: pointers from the 51C inventory to Phase 60, and the hex note: encoder lowercase, decoder accepts both cases), `crates/resolve/src/stdlib.rs` (stale comments: E0301 → E2511 in the `Codec`/escape comments; the UTF-16LE "narrowing does not exist yet" comment), `manual/09-stdlib.md` (`alloc.encoding` row: the new codecs, BOM, lossy, and the limits table of design §7.9), `AGENTS.md` (Last run entry)

- [ ] **Step 1:** Update the docs and comments; run `python scripts/check_status.py --self-test && python scripts/check_status.py`. Expected: exit 0.
- [ ] **Step 2:** Gates: `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets --all-features -- -D warnings`; `cargo build -p driver`; `target/debug/tn.exe test tests` (0 failed); `cargo test -p driver --test run_pass_expected_sidecars`; `cargo test -p driver --test ui`; `cargo test -p driver --test codegen` (the codec differentials); `python scripts/encoding_crosscheck.py`; `python scripts/reverify_gaps.py` (REGRESSION=0); `scripts/linux-probe.ps1` corpus run. Expected: all pass; report any failure with its output.
- [ ] **Step 3:** Record the run in `AGENTS.md`; commit.
