# Phase 61 — Unicode Normalization and Graphemes — validation

- `scripts/gen_unicode_text.py --check` verified reproducible tables.
- `scripts/test_unicode_text.py` passed 20,171 rows and 403,420 comparisons
  from `NormalizationTest.txt`, and all 853 rows of `GraphemeBreakTest.txt`.
  The script also verifies stable ordering in a long combining run.
- Windows/LLVM: all 9 output fixtures in `tests/text` passed, and the existing
  `meta` rejection still reported E4213. Normalization and graphemes passed
  with `-O2 --no-gc`, including reading an item after its iterator is dropped.
- Forced GC verified retained graphemes and zero allocations while yielding
  items from an existing iterator.
- Both link tests passed. The extended text fragment is independent of the
  scalar property tables. The existing runtime Unicode test and all 18
  resolver stdlib tests passed.

## Integration matrix

Windows, LLVM. Normalization, grapheme iteration and the allocation
pressure test passed at `-O0` and `-O2` with GC enabled and disabled.
The pressure test transfers owned strings and checks for zero allocations
during iteration. The Phase 59 `chars_gc` test requires managed template
strings and runs with GC. Both no-GC builds rejected it with E2005 as
expected. The native Unicode tables, link tests and 18 resolver stdlib
tests passed.
