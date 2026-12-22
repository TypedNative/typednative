# Phase 60 — Text Encodings — validation

[Specification revision 1](../plans/phase-60-text-encodings.md). Implemented on Windows/LLVM.

- The step buffers are bounded. Unicode output is emitted per scalar or
  replacement, and BOMs are emitted as complete units. An encoder retains at
  most three bytes of an incomplete UTF-8 prefix.
- Strict decoders retain U+FEFF. BOM-aware decoding, Unicode replacement
  decoding and padded Base64URL use explicit constructors.
- The streamed tests cover every split of the valid and lossy examples and
  also drive the owning decoder with a one-byte reader.
- Windows LLVM validation passed 28 codec-related output fixtures, including
  UTF-8, UTF-16LE, hex, Base64, path and async adapter regressions. Four of the
  new fixtures also passed with `-O2 --no-gc`.
- The targeted Rust codegen regressions passed 15 tests: 13 encoding
  regressions, the UTF-16LE differential and the ownership test in both
  allocation modes. The 18 resolver stdlib tests and 7 driver UI tests passed.
  Four compile-fail codec and ownership fixtures retained their rejection.
- `scripts/encoding_crosscheck.py` passed 14 comparisons in each allocation mode.
  The five CP1252 differences are the documented C1 mappings.
- `scripts/check_status.py --self-test` and `scripts/check_status.py` passed.
- The frozen C backend rejected the final-call fixture during C emission.
  The workspace formatting check reported differences outside Phase 60.
  Strict workspace Clippy stopped on a duplicate attribute in
  `crates/hir/src/lower.rs`.

The LLVM validation is scoped to the codec and stdlib change.

## Integration matrix

Windows, LLVM. All 28 output cases and four expected rejections passed
with GC and without GC at both `-O0` and `-O2`. The three initially failing
cases were rerun in all four modes after the fixes. The inventory test
owns its input arrays, and the adapter test takes ownership of the decoder
before advancing it. Path encoding now shortens and returns its own buffer
to avoid a second drop of the output in no-GC builds.
