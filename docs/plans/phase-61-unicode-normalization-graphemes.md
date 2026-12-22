# Phase 61 — Unicode Normalization and Graphemes

> **Revision:** 1 · **Spec:** frozen
> **Implementation status:** Done — normalization and extended grapheme iteration in `std.text`.

Depends on Phases 50 and 59. Uses the same vendored Unicode 18.0.0 version
as the scalar properties.

## Normalization

`normalize_unicode(input, form)` accepts validated UTF-8 as `string` or
`StringSlice` and returns an owned `String`. The four forms are
`NormalizationForm.NFC`, `.NFD`, `.NFKC` and `.NFKD`, as specified in
[UAX #15](https://www.unicode.org/reports/tr15/). Canonical ordering is stable
among equal combining classes. Composition observes blocking and full
composition exclusions. Hangul decomposition and composition are algorithmic.

## Graphemes

`graphemes` yields `Grapheme`, whose `as_slice()` borrows the cluster's UTF-8
bytes. `grapheme_indices` yields `GraphemeIndex { offset, value }` with
zero-based UTF-8 byte offsets. `grapheme_count` counts the same boundaries
without allocating. All three accept either text input type and use the
default extended grapheme cluster rules of
[UAX #29 revision 49](https://www.unicode.org/reports/tr29/tr29-49.html).

Iterators and their items share immutable owned text. The constructors copy
the source once. The `graphemes_owned` and `grapheme_indices_owned` forms adopt
a supplied `String`. Each item retains the shared storage and borrows its
cluster without allocation, including on the collector-free runtime.

The text data are linked only when code reaches a normalization or grapheme
operation, independently of the Phase 59 scalar property tables. Localized
tailoring is outside this phase.

[Validation record](../status/phase-61.md).
