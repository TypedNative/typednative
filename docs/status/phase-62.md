# Phase 62 — Regular Expressions — validation

[Specification](../plans/phase-62-regex.md).

Revision 14 (2026-12-17) adds synchronous match iteration with early exit.
[The regression](../../tests/text/regex_each.tn) checks named captures,
UTF-8 offsets, empty matches, no matches, a bounded allocation count and
`MatchLimit`. It passed in both [Linux profiles](text-linux.md) at `-O0` and
`-O2`, with and without GC.

- Windows/LLVM: all 12 output fixtures under `tests/text` and the existing E4213
  rejection passed. Regex, normalization and grapheme fixtures also passed at
  `-O2 --no-gc`. Importing `std.regex` without using the matcher links successfully.
- Both text linkage tests, all 18 resolver stdlib tests and the official
  Unicode normalization and grapheme conformance checks passed.
- Native differential probe with Python `re.ASCII`: 10,304 identical full-match
  results and 9,807 identical capture sets. The remaining 497 differ in
  final empty repetitions, where the Thompson state merge retains a previous
  capture. A 200,000-byte unsuccessful search with an ambiguous repeated
  alternation also passed.

## Revision 2

- The named-capture and Unicode-property fixture exercises capture numbering,
  optional and empty groups, ownership after pattern release, diagnostics,
  Unicode aliases, scripts, script extensions, binary properties and negation.
- The Windows/LLVM run passed all 13 regex/text fixtures, five optimized
  no-GC runs, the existing meta rejection, both text linking tests and 18
  resolver stdlib tests. The normalization and grapheme conformance reruns
  passed all 403,420 comparisons and 853 cases respectively.
- The generated regex tables reproduced byte for byte, and all four new
  vendored UCD files matched their recorded SHA-256 checksums.
- The existing differential probe produced the same results as in revision 1.

## Revision 3

- Windows/LLVM: all 14 regex/text output fixtures, six optimized no-GC
  runs, the existing meta rejection, both text linkage tests and 18
  stdlib resolver tests passed.
- The global fixture covers named and numbered templates, unmatched
  captures, malformed templates, UTF-8 offsets, adjacent and zero-width
  matches, anchors, word boundaries and empty split fields.
- A native differential probe matched Python on 2,208 global span lists
  for compatible patterns. The existing first-match differential retained
  its previous results.
- The official normalization and grapheme checks passed all 403,420
  comparisons and 853 cases.

## Revision 4

- Windows/LLVM: all 15 regex/text output fixtures, seven optimized no-GC
  runs, the existing meta rejection, two linkage tests and 18 stdlib
  resolver tests passed.
- The flags fixture covers nested scopes, clearing, Unicode literals and
  classes, absolute and multiline anchors, dot-all, captures, replacement
  and positional flag errors.
- The native probe passed 6,132 checks from all Unicode 18 simple case
  folding entries. It also reran the existing first-match and global span
  checks. The official normalization and grapheme checks passed again.

## Revision 5

- Windows/LLVM: all 16 regex/text output fixtures passed, including eight
  optimized no-GC runs. The existing meta rejection, two linkage tests,
  18 stdlib resolver tests and official Unicode conformance checks passed.
- The lookaround fixture covers fixed scalar widths on UTF-8, variable
  lookahead, positive and negative captures, discarded alternatives, flags,
  anchors, word boundaries, global search, replacement and positional errors.
- The native probe passed 7,833 lookaround comparisons with Python for
  equivalent patterns and reran the prior native checks. The absolute
  end assertion was compared with Python's absolute end spelling.

## Revision 6

- Windows/LLVM: all 17 regex/text output fixtures passed, including nine
  optimized no-GC runs. The existing meta rejection, two linkage tests,
  18 stdlib resolver tests and official Unicode conformance checks passed.
- The backreference fixture covers numbered and named forms, distinct
  capture histories, unmatched and empty groups, scoped Unicode case flags,
  interaction with lookaround, positional errors and work-budget propagation
  through search, replacement and splitting.
- The native probe passed 6,341 comparisons of backreference spans and
  captures with Python, using this library's established empty-match
  progression. The existing native regression probes passed with their
  documented capture semantics.

## Revision 7

- Windows/LLVM: all 18 regex/text output fixtures passed, including ten
  optimized no-GC runs. The existing meta rejection, two text linkage
  tests, 18 stdlib resolver tests and Unicode conformance checks passed.
- The atomic fixture covers committed alternatives, all six possessive
  quantifier forms, nested scopes, captures, outer-choice rollback,
  backreferences, lookaround, empty iterations and positional errors.
- The native oracle passed 9,325 comparisons with Python for atomic and
  possessive patterns. Previous backreference, lookaround, Unicode-fold
  and global-span probes also passed.

## Revision 8

- Windows/LLVM passed 19 output fixtures, 11 optimized no-GC runs and the
  existing E4213 rejection. Both text linkage tests and all 18 stdlib resolver
  tests passed.
- The syntax fixture checks scalar escapes, character names and aliases, literal
  quoting, scoped verbose mode, CRLF anchors in both execution paths, Unicode
  Block and Age, and positional errors.
- The generated tables reproduced byte for byte and the three added Unicode data
  files matched their SHA-256 checksums. Official Unicode normalization and
  grapheme checks passed 403,420 comparisons and 853 cases respectively.
- Native probes passed 9,325 atomic and possessive, 6,341 backreference, 7,833
  lookaround, 6,132 simple case folding and 2,238 global span comparisons. The
  prior final-empty-repetition capture behavior remains documented.

## Revision 9

- Windows/LLVM passed 20 output fixtures, 12 optimized no-GC runs, the E4213
  rejection, both text linkage tests and all 18 stdlib resolver tests.
- The class fixture covers ASCII POSIX predicates, nested sets, left-associative
  intersection and subtraction, Unicode properties, case folding, quoted
  operators and byte-positioned errors. It exercises both matching engines.
- A native set oracle passed 62,784 membership checks across ASCII and selected
  non-ASCII scalars, and diagnostic checks for malformed operands, class depth
  and the entry limit. The earlier native regression probes passed with their
  documented capture semantics.
- Official Unicode normalization and grapheme conformance passed 403,420
  comparisons and 853 cases respectively.

## Revision 10

- Windows/LLVM passed 21 output fixtures, 13 optimized no-GC runs, the E4213
  rejection, all three text linkage tests and all 18 stdlib resolver tests.
- The regex fixture checks grapheme byte spans against std.text, atomic CRLF,
  scoped Unicode word boundaries, both search anchors, and positional errors.
  A linkage regression test exercises graphemes from a regex-only program.
- The native regex probe passed all 853 official grapheme rows and 1,250 newline
  comparisons across both engines. The previous native regression probes
  passed with their documented capture semantics.
- The shared Unicode text conformance run passed 403,420 normalization
  comparisons and 853 grapheme rows. Generated regex data reproduced.

## Revision 11

- The lookaround fixture exercises nested lookahead and lookbehind, bounded and
  unbounded widths, empty matches, UTF-8 spans, capture rollback, variable-width
  backreferences and propagation of the shared search budget.
- The native probe passed 9,100 comparisons for nested and variable-width
  lookaround, including capture spans. Separate checks covered a prefix of
  10,000 scalars and 63 nested assertions. The previous native regression
  probes passed with their documented capture semantics.
- All three text linkage tests, 18 stdlib resolver tests and official Unicode
  normalization and grapheme conformance passed.
- Windows/LLVM passed 21 output fixtures, 13 optimized no-GC runs and the E4213
  rejection.

## Revision 12

- The conditional fixture covers numbered, relative and named conditions,
  assertion captures, capture participation across repeats, definition
  groups, shared numbering, positional errors and replacement templates.
- The native differential probe passed 89,838 comparisons with PCRE2 for
  compatible conditional and branch-reset patterns. The earlier native
  regression probes passed with their documented capture semantics.
- All three linkage tests, 18 stdlib resolver tests and the official Unicode
  conformance checks passed.
- Windows/LLVM passed 22 output fixtures, 14 optimized no-GC runs and the
  E4213 rejection.

## Revision 13

- Windows/LLVM passed 23 output fixtures, 15 optimized no-GC runs, the E4213
  rejection, all three text linkage tests and all 18 stdlib resolver tests.
- The subroutine fixture covers forward, relative and named calls, first
  branch-reset definitions, recursive and mutually recursive patterns,
  recursion conditions, backtracking through calls, atomic calls, capture
  restoration, zero-progress cycles and the call-depth budget. The depth
  limit passed in the normal and optimized no-GC builds.
- The native probe passed 105,624 comparisons against PCRE2 for compatible
  subroutine and recursion patterns. It also reran 89,838 conditional and
  branch-reset comparisons, 9,100 nested and variable-lookaround comparisons,
  62,784 bracket set checks and the earlier native regression probes.
- The regex grapheme probe passed all 853 official cases. Shared Unicode
  normalization passed 403,420 comparisons and generated regex data reproduced.

## Integration matrix

Windows, LLVM. All 15 regex fixtures passed with GC and without GC at
`-O0` and `-O2`. Both sets of GC executables also passed under
`TN_GC_THRESHOLD=1`. The complete text matrix covered 25 cases in four
modes, including the E4213 diagnostic and the E2005 rejection of the
GC-specific `chars_gc` template when compiled without GC.
The native and scalar regex scans with `\X` both matched all 853
GraphemeBreakTest rows. All three linkage tests, the native Unicode lookup
test, the 18 resolver stdlib tests and workspace checking passed.
