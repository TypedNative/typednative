# Text encodings (`alloc.encoding` inventory, second slice) - design

Status: draft for owner approval, revision 2 (2026-12-05). Revision 2 applies the review in
`reports/Revisão do design de codificações.md` (notes in `research_notes/Revisão do design de
codificações/`). Non-normative: the normative text is the phase specification written at
implementation time (`docs/plans/phase-60-text-encodings.md`, CHANGELOG first).

## 1. Intent

The second item of the text sequence (Unicode scalars, **encodings**, normalization and graphemes,
regex, locale). TypedNative already has the incremental codec contract (`core.encoding`:
`DecodeCodec`/`EncodeCodec`, `decode_into`/`encode_into`), the owning adapters (`alloc.encoding`:
`Decoder`/`Encoder`) and four codecs (UTF-8, UTF-16LE, hex, base64). What is missing is the rest of
what Phase 51 Design §8.1 and §15.4 already ask for, plus the encodings a program meets when it
reads files written by other tools:

- an explicitly selected **replacement mode** (malformed input becomes U+FFFD instead of an error);
- **explicit BOM recognition** (no heuristic guessing);
- the rest of the **Unicode family**: UTF-16BE, UTF-32LE, UTF-32BE;
- the common **single-byte** encodings: ASCII, ISO-8859-1 (Latin-1), Windows-1252;
- **base64url**.

The owner left the scope to the designer (2026-12-05): the target is files and interoperability with
other tools, not a web browser's full encoding set. The review confirmed the scope: Unicode + ASCII +
Latin-1 is the set Java requires and .NET ships natively; Windows-1252 is the most common legacy
code page in Western data; the strict-by-default, lossy-by-name policy follows the direction Java
(JEP 400), Python (PEP 686), .NET and Go took after regretting implicit defaults.

## 2. Goals

1. Decode and encode UTF-16BE, UTF-32LE and UTF-32BE with the same strictness and incrementality as
   the existing UTF-16LE codec (a chunk boundary may fall anywhere).
2. A lossy (replacement) decoder for every Unicode encoding (UTF-8, UTF-16LE/BE, UTF-32LE/BE),
   selected only by naming it.
3. BOM sniffing as a pure function, and a decoder that reads a BOM, consumes it, reports which
   encoding it chose, and decodes with it (or with a caller-chosen fallback).
4. The common case "UTF-8 that may carry a BOM" (Excel, PowerShell) as one named decoder.
5. BOM-emitting Unicode encoders, selected by name.
6. ASCII, Latin-1 and Windows-1252 decoders (bytes to `Utf8Text`) and strict encoders.
7. base64url, canonical by default.
8. Every new strict codec reachable through the one-shot `decode_all`/`encode_all` (`Codec` enum).
9. `core.encoding.decode_into`/`encode_into` give the codec its final call (section 7.8), so every
   end-of-stream rule of this design is reachable through the one-shot engines.

## 3. Non-goals

- The streaming fluent form `reader.decode(.codec)` returning an owning `Decoder`: blocked by the
  interface-value escape rule (**E2511**, Phase 27 rev 8), a language question.
- Multi-byte legacy encodings (Shift_JIS/CP932, EUC-JP, GBK/GB18030, Big5, EUC-KR), the other
  ISO-8859 parts and other Windows code pages (1251 and so on). This is a **known gap for files**:
  Excel on Japanese Windows writes CSV in Shift_JIS by default. The extension point is the codec
  contract (Phase 51 Design §8.3 already shows a user `ShiftJisDecoder`); a later phase may ship them.
- Encoding labels (`"utf-8"`, `"latin1"` to a `Codec`). The cost accepted: a program that receives
  `--encoding=latin1` or a `charset=` writes its own mapping. If labels come later they follow the
  Java/Python/ICU table (`latin1` is ISO-8859-1), not WHATWG's (`latin1` is Windows-1252).
- Charset detection beyond a BOM.
- Lossy *encoding* (replacing an unmappable scalar with `?`, best fit, or a numeric reference): every
  surveyed library documents it as harmful, and best fit is the CVE-2024-4577 class.
- Line-wrapped base64 (MIME, PEM).

## 4. Anti-goals

- No silent loss in the default: every existing and new codec is strict unless its lossy form was
  named.
- **The existing codecs do not change.** `Utf8Decoder`, `Utf8Encoder`, `Utf16LeDecoder`,
  `Utf16LeEncoder`, `Base64Decoder`, `Base64Encoder`, `HexDecoder` and `HexEncoder` keep their field
  lists exactly (fixtures and `crates/driver/tests/codegen.rs` construct them positionally) and their
  behavior on contract-valid input. The only behavior change permitted is in section 7.6 item 3.
- No guessing: a stream without a BOM is never inspected to choose an encoding.
- No `Utf8Text` output that is not valid UTF-8, in either mode; no half character or half U+FFFD at
  a step boundary.

## 5. Constraints

- Layering: `alloc.encoding` is below `std`, so it cannot use `std.text`; it may use `alloc.string`
  internals (the stdlib is one package; `std.text` already calls `alloc.string.utf8_decode_at`).
- The codec contract is fixed (Phase 50 §6.3, Phase 51 Design §8.1): incremental, exact
  consumed/produced counts, `final` means no more input; decoders use `InvalidInput` for malformed
  input and `IncompleteInput` for an unterminated final sequence; **encoders have no
  `IncompleteInput`** (`EncodeError` is `InvalidInput`, `OutputTooSmall`, `Unsupported`), so an
  encoder reports an unterminated final input as `InvalidInput`, as `Utf16LeEncoder` does today. No
  new error variants (P50-09-R5).
- Compare fieldless enums with `match`, not `==` (a recorded codegen limitation the adapter comments
  note).
- `wrapping_cast` (narrowing) exists; the "keep every intermediate inside `u8`" workaround in the
  UTF-16LE comments is no longer required for new code (that comment is stale).

## 6. Approaches

1. **New structs over shared free functions (chosen).** Each new codec is its own struct; the
   family logic (unit assembly, surrogate checks, UTF-8 classification and writing, the base64
   alphabet) lives in free `internal` functions that both old and new codecs may call, the pattern
   `utf16_unit`/`utf8_write_unit` already set. New structs may carry mode fields (endianness, lossy,
   BOM) because nothing constructs them positionally yet; existing structs get no new fields.
2. **One parameterized struct per family that also replaces the existing ones** (revision 1's
   approach): breaks every positional construction of the existing codecs. Rejected.
3. **One hand-written state machine per encoding and direction, no sharing**: every fix made N times.
   Rejected.

## 7. Design

### 7.1 Public surface

In `alloc.encoding`:

| Name and constructors | Direction, domain | Notes |
|---|---|---|
| `Utf8LossyDecoder.new()` | decode, `Utf8Text` | 7.3 |
| `Utf8BomDecoder.new()`, `.lossy()` | decode, `Utf8Text` | strips one leading `EF BB BF`, else as UTF-8 (the `utf-8-sig` case) |
| `Utf16Decoder.le()`, `.be()`, `.le_lossy()`, `.be_lossy()` | decode, `Utf8Text` | `.le()` behaves as `Utf16LeDecoder` |
| `Utf32Decoder.le()`, `.be()`, `.le_lossy()`, `.be_lossy()` | decode, `Utf8Text` | |
| `BomDecoder.new(fallback)`, `.lossy(fallback)` | decode, `Utf8Text` | 7.4; `chosen(read self): UnicodeEncoding?` |
| `Utf8BomEncoder.new()` | encode, `Utf8Text` | emits `EF BB BF`, then copies |
| `Utf16Encoder.le()`, `.be()`, `.le_with_bom()`, `.be_with_bom()` | encode, `Utf8Text` | |
| `Utf32Encoder.le()`, `.be()`, `.le_with_bom()`, `.be_with_bom()` | encode, `Utf8Text` | |
| `AsciiDecoder`, `Latin1Decoder`, `Windows1252Decoder` (`.new()`) | decode, `Utf8Text` | 7.5 |
| `AsciiEncoder`, `Latin1Encoder`, `Windows1252Encoder` (`.new()`) | encode, `Utf8Text` | strict |
| `Base64UrlDecoder.new()`, `.padded()`, `.any_padding()` | decode, `Bytes` | 7.7 |
| `Base64UrlEncoder.new()`, `.padded()` | encode, `Bytes` | 7.7 |

Every lossy decoder also has `replacements(read self): usize`, the number of U+FFFD it has emitted,
so a caller can tell whether the text was altered.

The existing `Utf16LeDecoder`/`Utf16LeEncoder` stay as they are; `Utf16Decoder.le()` and
`Utf16Encoder.le()` give the same results on every input (a test pins this).

`Codec` gains `utf16_be`, `utf32_le`, `utf32_be`, `ascii`, `latin1`, `windows_1252`, `base64_url`,
handled by `decode_all`/`encode_all` in strict mode with no BOM. Lossy and BOM forms are reached only
through the typed constructors. `Codec` is documented as **not closed**: more values may be added, so
a user `match` over it should have a `_` arm (adding these values breaks an exhaustive user match;
no repository fixture has one).

In `core.encoding` (pure, no allocation): section 7.4's `UnicodeEncoding`, `Bom`, `BomSniff` and
`sniff_bom`.

### 7.2 UTF-16 and UTF-32 (strict)

- UTF-16BE is UTF-16LE with the two bytes of each unit swapped; same rules: a lead surrogate must be
  followed by a trail; a lone or out-of-order surrogate is `InvalidInput`; at `final`, an odd
  trailing byte or a lead the stream ends after is `IncompleteInput`.
- UTF-32: four bytes per scalar in the stated order; a surrogate or a value above 0x10FFFF is
  `InvalidInput`; 1-3 bytes at `final` is `IncompleteInput`.
- A plain decoder keeps a leading U+FEFF as a scalar (Unicode C11 for the BE/LE schemes; WHATWG
  "decode without BOM"); BOM handling belongs to `BomDecoder` and `Utf8BomDecoder` only.
- Unicode's default byte order for unmarked "UTF-16"/"UTF-32" is big-endian; this design never
  assumes one (`BomDecoder` takes an explicit fallback).

### 7.3 Replacement mode

A lossy decoder never returns `InvalidInput` or `IncompleteInput`. Each malformed piece becomes one
U+FFFD (`EF BF BD`). The **byte or unit that ends a malformed piece is not part of it**: it is decoded
again from the start, so a malformed prefix never swallows a following delimiter (UTR #36 §3.6.1).

- **UTF-8**: the maximal-subpart practice (Unicode 18 §3.9.6, recommended practice; WHATWG uses the
  same rule). A maximal subpart is the longest prefix of a sequence that is well formed **by the
  ranges of Table 3-7**: after `E0` the second byte must be A0-BF, after `ED` 80-9F, after `F0`
  90-BF, after `F4` 80-8F, otherwise 80-BF; `C0`, `C1`, `F5`-`FF` and a lone continuation byte never
  start a sequence (each is one U+FFFD on its own). A well-formed prefix cut by the end of the stream
  is **one** U+FFFD. Examples: `F0 9F 98 41` gives U+FFFD `A`; `ED A0 80` gives three U+FFFD;
  `C0 80` two; `F4 90 80 80` four.
- **UTF-16**: a trail unit with no lead is one U+FFFD; a lead followed by a unit that is not a trail
  is one U+FFFD and that unit is decoded normally (`D800 0041` gives U+FFFD `A`). At `final`, any
  pending state (a lead, an odd byte, or both) is **one** U+FFFD (WHATWG, CPython).
- **UTF-32** (this design's own rule; no standard defines UTF-32 replacement; it matches CPython): one
  U+FFFD per 4-byte unit that is a surrogate or above 0x10FFFF; 1-3 bytes at `final` are one U+FFFD.

Decisions are made only on complete information: a sequence split across chunks is held until it
completes or is proven malformed, so the output does not depend on chunk boundaries, and a strict
decoder's single `IncompleteInput` corresponds to the lossy decoder's single U+FFFD.

Two lossy rules coexist in the library, recorded in the Phase 60 text: `PathSlice.to_text_lossy`
(Phase 51 P51.2.13.u3, frozen) writes one U+FFFD per byte that does not begin a well-formed sequence
(`F0 9F 98 41` gives three), while the codecs give one per maximal subpart. Lossy output is for
display: the Phase 60 text says it must not be compared, hashed or used as a key, because many byte
strings map to the same text.

### 7.4 BOM

In `core.encoding`:

```
enum UnicodeEncoding { Utf8, Utf16Le, Utf16Be, Utf32Le, Utf32Be }
struct Bom { encoding: UnicodeEncoding, length: usize }
enum BomSniff { Found(Bom), NotFound, NeedMore }
function sniff_bom(read bytes: Slice<u8>, final: bool): BomSniff
```

Candidates in priority order: `00 00 FE FF` (UTF-32BE), `FF FE 00 00` (UTF-32LE), `EF BB BF`
(UTF-8), `FE FF` (UTF-16BE), `FF FE` (UTF-16LE). `sniff_bom` answers `NeedMore` while `final` is
false and the bytes are a proper prefix of a candidate that could still win (`00`, `00 00`,
`00 00 FE`, `EF`, `EF BB`, `FF`, `FF FE`, `FF FE 00`, `FE`); with `final` true it decides on what it
has (`FF FE` then is UTF-16LE). Otherwise `Found` (the highest-priority full match) or `NotFound`.

UTF-32LE before UTF-16LE matches ICU, .NET `StreamReader` and Python's `json.detect_encoding`; the
web stacks (WHATWG, encoding_rs, Go `BOMOverride`) do not recognize UTF-32 BOMs at all and read
`FF FE 00 00` as UTF-16LE plus U+0000. The divergence from WHATWG is recorded; it follows from the
non-web scope. The cost: a UTF-16LE stream that starts with U+FEFF U+0000 reads as UTF-32LE.

`BomDecoder` implements `DecodeCodec<DecodeError, Utf8Text>`. It holds input (at most four bytes)
until `sniff_bom` answers `Found` or `NotFound`, consumes the BOM, then decodes the rest with the
chosen encoding (strict or lossy per its constructor); without a BOM it decodes everything with
`fallback`. It dispatches with `match` on a stored `UnicodeEncoding` field (not an interface value).
`chosen()` is `none` before the decision and the encoding used afterwards, so a caller can log or
reject an unexpected switch.

Security rule in the Phase 60 text: whoever controls a stream's first bytes chooses the encoding a
`BomDecoder` uses, so (1) when a protocol or file format declares its encoding, use that encoding's
plain decoder (RFC 3629 §6), or `Utf8BomDecoder` when only a UTF-8 signature may appear; (2)
validate decoded text, never the raw bytes. `Utf8BomDecoder` strips only `EF BB BF` and never
switches encoding.

Encoders that emit a BOM emit it before the first output byte, also for empty input at `final`
(matching Python and .NET `StreamWriter`). The BOM is counted in `produced` and is subject to
`NeedOutput` like any other output.

### 7.5 Single-byte encodings

- ASCII: bytes 0x00-0x7F decode to themselves; 0x80-0xFF is `InvalidInput`. Encoding a scalar above
  0x7F is `InvalidInput`.
- Latin-1 (ISO-8859-1): every byte is the scalar of the same value. Encoding a scalar above 0xFF is
  `InvalidInput`.
- Windows-1252: WHATWG `index-windows-1252`: 0x00-0x7F and 0xA0-0xFF as Latin-1; 0x80-0x9F through
  this table (byte: scalar), verified entry by entry against the WHATWG index:

  ```
  80 20AC  81 0081  82 201A  83 0192  84 201E  85 2026  86 2020  87 2021
  88 02C6  89 2030  8A 0160  8B 2039  8C 0152  8D 008D  8E 017D  8F 008F
  90 0090  91 2018  92 2019  93 201C  94 201D  95 2022  96 2013  97 2014
  98 02DC  99 2122  9A 0161  9B 203A  9C 0153  9D 009D  9E 017E  9F 0178
  ```

  Every byte decodes. The encoder is the inverse; a scalar with no byte is `InvalidInput`. Microsoft's
  and Python's `cp1252` leave 81, 8D, 8F, 90, 9D undefined; mapping them to C1 controls is the
  recorded choice (every byte round-trips).
- The Phase 60 text notes that Latin-1 and Windows-1252 decode some bytes to C1 control characters
  (Latin-1 0x85 is NEL, which some consumers treat as a line break); a consumer that cares neutralizes
  them after decoding.

### 7.6 Encoders and UTF-8 classification

1. One `internal` UTF-8 classifier in `alloc.string` serves the new codecs: given bytes and a
   position (and whether the input is final), it answers *valid scalar of length n*, *incomplete*
   (a well-formed prefix the input ends inside), or *invalid, maximal subpart of length k* (k >= 1),
   by Table 3-7. `utf8_decode_at` cannot serve the lossy decoder (it reports only the sequence start
   and does not separate incomplete from invalid). The existing validators (`alloc.encoding`'s
   `utf8_len`/`utf8_ok`, `utf8_decode_at`, `std.text`'s `decode_valid`) may be rebuilt on it, provided
   `from_utf8`'s and `decode_utf8`'s error offsets do not change.
2. Every new encoder that reads `Utf8Text` rejects any sequence the classifier calls invalid
   (`InvalidInput`), not only a bad lead byte. `Utf8Text` is valid by contract, but Windows `Path`
   data is WTF-8 and may carry `ED A0`-`ED BF`; an encoder must never turn that into a lone UTF-16
   surrogate.
3. The existing `Utf16LeEncoder` gets the same check (it now rejects only a bad lead byte). This is
   the one behavior change to an existing codec, and only for input that already violates the
   `Utf8Text` contract; existing fixtures use valid input and stay unchanged.

### 7.7 base64url

RFC 4648 §5 alphabet (`-` and `_` in place of `+` and `/`); `+` and `/` are `InvalidInput`, as `-`
and `_` are for the standard codec. No whitespace; trailing bits must be zero (canonical), as the
standard decoder requires.

- `Base64UrlDecoder.new()` is canonical: `=` anywhere is `InvalidInput` (RFC 7515's form). This
  gives one spelling per value; accepting both forms by default is the token-malleability pattern of
  CVE-2026-62995.
- `.padded()` requires complete padding; `.any_padding()` accepts either form and is documented as
  non-canonical (`encode(decode(s)) == s` does not hold).
- `Base64UrlEncoder.new()` never pads; `.padded()` pads.
- The standard base64 codecs are unchanged.

### 7.8 Final call in the one-shot engines (Phase 50 §6.3.2)

`decode_into`/`encode_into` define `final` as "all input consumed" but return as soon as a step makes
no progress or asks for input with the input exhausted, so a codec never sees `final = true` after it
answered `NeedInput` (already recorded: `std.path` drives codecs itself for this reason). The fix:
when the input is exhausted and the last call was not final, the engine makes one more call with
`final = true` and returns its result. Through the owning adapters nothing changes (they already make
the final call at end of input). This is a Phase 50 revision (CHANGELOG first); existing fixtures of
the engines must keep their outputs, and a codec that holds nothing is unaffected.

### 7.9 Limits

The Phase 60 text publishes, per codec, the bytes held between steps (at most four input bytes for
the Unicode decoders and `BomDecoder`, three for the UTF-8-reading encoders, nothing for the
single-byte decoders) and the worst-case growth, so a caller can size output buffers
(`decode_all`/`encode_all` already write into a caller-sized slice):

| Codec | Worst case |
|---|---|
| lossy UTF-8 decode | 1 input byte to 3 output bytes |
| Windows-1252 decode | 1 to 3 (0x80 is U+20AC) |
| Latin-1 decode | 1 to 2 |
| UTF-16 decode | 2 to 3 |
| UTF-32 decode | 4 to 4 |
| UTF-8 to UTF-16 encode | 1 to 2 |
| UTF-8 to UTF-32 encode | 1 to 4 |
| a BOM | adds 2 to 4 bytes once |

## 8. Testing

- `.tn` fixtures beside the existing `tests/layers/alloc_encoding_*.tn`:
  - round trips for every new codec; `Utf16Decoder.le()`/`Utf16Encoder.le()` equal to the existing
    LE codecs on the same inputs;
  - every split point of each multi-byte sequence, for strict and lossy decoders (the same answer at
    every split), driven one byte at a time through the adapter and also through `decode_into`;
  - UTF-8 lossy: the four examples of Unicode 18 Tables 3-8 to 3-11 with their counts (8, 8, 5 + 2,
    and 4 U+FFFD), plus `C0 80` (2), `ED A0 80` (3), `F4 90 80 80` (4), a truncated tail (1), and a
    delimiter after a bad lead that survives;
  - UTF-16/32 lossy: `D800 0041`, a lone trail, pending lead plus odd byte at `final` (1), invalid
    UTF-32 units, `replacements()` counts;
  - BOM: every candidate, each `NeedMore` prefix with `final` false and true, the
    UTF-32LE/UTF-16LE case, the fallback, `chosen()`, `Utf8BomDecoder` with and without a signature;
    encoder BOM with empty input and with a one-byte output buffer (`NeedOutput`);
  - all 32 Windows-1252 table bytes both ways; unmappable encodes; ASCII high bytes;
  - encoders rejecting `ED A0 80` (including the existing `Utf16LeEncoder`);
  - base64url: canonical rejects `=`, `.padded()` requires it, `.any_padding()` accepts both, mixed
    alphabets rejected both ways, `Q`, `QQ=`, `QQ===`, `=` in the middle;
  - each new `Codec` value through `decode_all`/`encode_all`;
  - the `decode_into`/`encode_into` final call (a codec that answers `NeedInput` then `Finished`).
- A cross-check script compares the single-byte and Unicode codecs with Python's codecs over all 256
  bytes and a scalar sample, with the cp1252 differences (81, 8D, 8F, 90, 9D) allowlisted.
- Every existing encoding fixture and Rust differential passes unchanged: `alloc_encoding_*`,
  `core_encoding_*`, `encoding_*`, `codec_streaming_erased_refused`, `path_{encoded,lossy,text}`,
  `tests/access/codec_adapter_*`, `tests/text/utf8.tn`, `tests/parallel/async_*_codec.tn`, and the
  codec tests in `crates/driver/tests/codegen.rs`.

## 9. Decided calls (designer; the owner may override)

- New Phase 60, depending on 50, 51 and 59, extending Phase 51's 51C inventory and superseding its
  recorded policies "little-endian only" and "no BOM handling" for the new codecs. Phase 51 gets
  status-prose pointers (not a spec change), and its stale "lowercase" note for hex is corrected
  there: the encoder emits lowercase, the decoder accepts both cases (code and fixture already do).
  The `decode_into` final call is a Phase 50 revision.
- New codecs are new structs; existing field lists are frozen (approach 1).
- Windows-1252 per WHATWG, not Microsoft/Python.
- UTF-32 BOMs recognized and checked before UTF-16 (7.4), with the divergence from WHATWG recorded.
- `sniff_bom` takes `final` and can answer `NeedMore`.
- Lossy and BOM behavior only by naming a constructor, never by a `Codec` value.
- base64url canonical by default (no `=`); padding only by name.
- Strict single-byte encoding only.
- Maximal-subpart replacement for the codecs; `PathSlice.to_text_lossy` keeps its frozen per-byte
  rule.
- `Utf16LeEncoder` rejects every ill-formed sequence (7.6 item 3), the one change to an existing
  codec.

## 10. Left to the builder

- How the shared free functions are factored, and whether the existing validators are rebuilt on the
  classifier (7.6 item 1).
- Field layouts of the new structs.
- Specification text, diagnostics (none expected), status rows.
