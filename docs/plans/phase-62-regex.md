# Phase 62 — Regular Expressions

> **Revision:** 14 · **Spec:** frozen
> **Implementation status:** Done — callback iteration with early termination, compiled patterns, captures, Unicode properties, flags, nested and variable-width lookaround, backreferences, atomic groups, possessive quantifiers, global operations, scalar escapes, literal quoting, input modes, class expressions, Unicode atoms, search anchors, conditional and branch-reset groups, subroutines and recursion.

## Syntax and matching

Supported syntax includes UTF-8 literals, `.`, character classes with ranges
and negation, alternation, numbered captures and noncapturing groups `(?:...)`.
Quantifiers are `*`, `+`, `?`, `{n}`, `{n,}` and `{n,m}`.
The lazy suffix `?` reverses repetition priority. By default the dot excludes LF, and `^`/`$` refer to the absolute start/end
of input. `\A`/`\z` always refer to the absolute start/end. ASCII shorthands are `\d`, `\s`, `\w` and their
negations by default. `\b` and `\B` test word boundaries outside classes.
Escaped metacharacters and `\n`, `\r`, `\t`, `\f`, `\v` denote literals.
Hex escapes accept two digits after `\x` and four after `\u`. Both also
accept a braced scalar with one to six hex digits. Surrogates and values above
`U+10FFFF` are invalid. `\N{NAME}` resolves Unicode names and aliases
without regard to ASCII case. Malformed scalar and name escapes report the
opening backslash. `\Q...\E` treats the intervening pattern as literal
text, including inside a bracket class. If the closing marker is absent,
quoting extends to the end of the pattern.


The engine keeps prioritized Thompson states. The earliest start wins, then
earlier alternatives and the quantifier order decide the result. Revisiting the
same instruction at the same byte position discards the lower-priority state.
A trailing empty repetition can therefore leave a preceding capture intact.
An empty participating capture returns a zero-length span.

A compiled pattern is owned and reusable. The match owns byte offsets and the capture names, and
can outlive the subject and compiled pattern. Group zero is the entire match. `capture_count()` reports
the number of explicit groups. `find`/`find_slice` reports allocation failure
separately from an absent match. `compile`/`compile_slice` reports a typed
error, zero-based offset, one-based line and one-based byte column. For unclosed
groups and classes, the position identifies the opening delimiter.

Limits: 16 KiB pattern, 32 captures, 64 nested groups, 1,024 syntax nodes,
2,048 class entries (including predicates and set operators) and 4,096 instructions. Compilation work is bounded even
when nested counted repetitions emit no instructions. The LLVM driver links the
native implementation only for programs that reach it.

## Unicode atoms and search anchors

`\X` consumes one extended grapheme cluster from the current position using
the Unicode 18.0.0 segmenter shared with `std.text`. The cluster is indivisible
during matching. `\R` consumes either one CRLF pair or one of LF, VT, FF, CR,
NEL, LINE SEPARATOR and PARAGRAPH SEPARATOR. A CRLF pair beginning at the
match position cannot be split by backtracking. `\R` has these semantics
in every flag mode. Both escapes are invalid inside bracket classes.

`\G` matches at the start offset of the current search. For the first search
this is zero. Global operations use their current cursor, including its
UTF-8 advancement after an empty match. `\Z` matches at the absolute end
or just before the final line ending. The final line ending is LF by default.
With `R`, CRLF and lone CR or LF count as line endings, and there is no
`\Z` position between the two bytes of a final CRLF. The `m` flag has no
effect on these two anchors.

## Named groups and Unicode properties

`(?<name>...)` and `(?P<name>...)` still consume a capture number. Names use
ASCII letters, underscores and digits, with a letter or underscore first.
Names are case-sensitive and map to one capture number, limited to 63 bytes each and 1,023
bytes in the packed name table including each record's two header bytes.
`capture_named(string)` and `capture_named_slice(StringSlice)` return the
same byte span as the corresponding numbered capture, or `none` for unknown
or nonparticipating groups. Matches retain the names after the pattern is
released. Invalid and duplicate names have their own positional error kinds.

`\p{...}` matches one scalar with the specified property. `\P{...}` matches
its complement. Both can appear in bracket classes as members alongside literal
ranges. A property expression cannot serve as a range endpoint. The tables
come from the same vendored Unicode 18.0.0 data as `std.text`, and cover
General_Category, Script, Script_Extensions, Block, Age and binary properties from
DerivedCoreProperties, PropList, emoji-data and DerivedNormalizationProps
with UCD aliases. This includes `\p{L}`, `\p{gc=Nd}`, `\p{Greek}`,
`\p{scx=Hira}`, `\p{Alphabetic}` and `\p{Emoji}`. Binary values can use
`=Yes` or `=No` and their aliases. Property lookup ignores ASCII case,
spaces, underscores and hyphens. Invalid syntax and unknown properties have
distinct errors. A numeric Age matches assigned characters with that age or
earlier. `\p{Age=Unassigned}` matches unassigned characters. The ASCII
shorthands retain their existing meaning by default. `\p{Word}` uses the
Unicode word set defined by the `u` flag.

## Character class expressions

Nested bracket classes can be members of another class. Adjacent members
form a union. `&&` intersects and `--` subtracts, both with lower precedence than
union and evaluated left to right. For example, `[a-z&&[^aeiou]]` matches
lowercase ASCII consonants, and `[\p{L}--[\p{Latin}]]` matches Unicode letters
outside the Latin script. Escape or quote the operator characters to match a
literal pair. `[[]` remains a spelling for a literal opening bracket.

POSIX bracket predicates include `alnum`, `alpha`, `ascii`, `blank`,
`cntrl`, `digit`, `graph`, `lower`, `print`, `punct`,
`space`, `upper`, `word` and `xdigit`. Use `[[:alpha:]]` for the
predicate or `[[:^alpha:]]` for its complement. POSIX predicates use ASCII
definitions. In case-insensitive mode, `lower` and `upper` both match all
ASCII letters. Scalar ranges and Unicode predicates close under simple Unicode
case folding before class operators and negation are applied.

A missing operand, unknown POSIX name or malformed POSIX predicate reports
`UnexpectedToken` at the offending operator, name or delimiter. Range endpoints
must be scalar literals. Class nesting shares the parser depth limit.

## Global operations and replacement

`for_each_match` and `for_each_match_slice` visit the same sequence as `find_all`
using a synchronous callback receiving a read-only match. Return `true` to
continue and `false` to stop. The result is the number of matches visited,
including the last one, or a search error. The scanner is released on all
exits. It retains no input or callback after return and builds no match array.

`find_all` returns an owned array of non-overlapping matches in search order.
`split` returns an owned array of text between matches. Delimiters and their
captures are omitted. Empty leading, trailing and intermediate fields are
preserved. A subject with no match returns a single field.

`replace` changes the first match, while `replace_all` changes every
non-overlapping match. Both return owned strings. All four operations also
have `_slice` forms. Replacement templates recognize `$0` for the whole match,
`$1` and `${1}` for numbered captures, `$name` and `${name}` for named captures,
and `$$` for a literal dollar. Bare references consume the longest run of
ASCII letters, digits and underscores. Use braces to separate a reference
from adjacent text. An optional group that did not participate expands to
empty text. The template is validated once even if the subject has no
matches. `RegexReplaceError.InvalidTemplate` and `.UnknownCapture` identify the
zero-based byte offset of the opening dollar.

The next search starts at the previous match's end. An empty match advances
to the next UTF-8 scalar boundary. A terminal empty match can be emitted once.
A zero-width match immediately after a nonempty match at the same position
is suppressed. Anchors and word boundaries use the original subject.

All operations reuse one native search workspace per call. A global search
can revisit a suffix examined by a higher-priority branch during a previous
match, so global operations can take quadratic time in the worst case.
## Inline flags

- `i` matches literals, scalar ranges and Unicode property classes using
  Unicode 18.0.0 default simple case folding. Complements are applied after
  closing their sets under case folding. Multi-scalar expansions and locale
  tailoring are outside this contract.
- `m` lets `^` match after LF and `$` match before LF, in addition to their
  absolute positions. CR remains part of the subject. `\A` and `\z` are absolute
  in every mode.
- `s` lets the dot consume line endings as well as other scalars.
- `x` ignores ASCII whitespace and comments from `#` through LF outside
  bracket classes and quoted text. Escape a space or `#` to match it literally.
- `R` recognizes CRLF as one line ending and also recognizes individual CR
  and LF. With `m` there is no anchor between CR and LF. The dot excludes
  both scalars unless `s` is enabled.
- `u` makes `\w`, `\W`, `\b` and `\B` use Unicode word characters.
  The set is the union of Alphabetic, Mark, Decimal_Number, Connector_Punctuation
  and Join_Control. A boundary is a position with a word character on exactly
  one side. `\d`, `\s` and POSIX classes retain their ASCII behavior.

A directive such as `(?im)` changes the rest of its enclosing group, including
later alternatives. `(?i:...)` creates a noncapturing group with local flags.
In `(?im-s:...)`, flags before `-` are enabled and flags after it are cleared.
The parser restores the outer flags on leaving any group. Flags preserve the
original byte offsets in searches, captures, replacements and splits.
Unknown or duplicate flags and a missing flag after `-` report a positional
`InvalidFlag` error.

## Lookaround

`(?=pattern)` and `(?!pattern)` test for a match starting at the current
position. `(?<=pattern)` and `(?<!pattern)` test for a match ending there.
An assertion consumes no subject bytes. Anchors, boundaries and flags
inside an assertion observe the full subject with the normal rules.

Lookahead and lookbehind accept nested assertions, unequal alternatives and
unbounded repetitions. Lookbehind computes a static range of candidate widths
in Unicode scalars. A minimum above 4,096 reports `LimitExceeded` at the
opening parenthesis. At each assertion position, the matcher tries candidate
starts in order from farthest to nearest, ending at the minimum scalar width.
Within each candidate, the usual alternative and quantifier priorities apply.
A quantifier applied directly to an assertion reports `Unsupported` at the
quantifier. Lookaround shares the parser depth limit. Compilation can emit up
to 64 lookaround instructions.

Captures in successful positive assertions use the preferred inner match
and retain their absolute byte offsets, even outside the full-match span.
A later outer failure does not retry alternate inner matches. Captures in
negative assertions never participate. An assertion on a discarded branch
leaves the capture history on other branches intact.

A pattern with nested assertions or variable-width lookbehind uses bounded
backtracking and gets a reusable marks frame per active assertion level.
An unbounded lookbehind can examine the full prefix, within the operation's
shared work budget. The Thompson interpreter uses a reusable anchored
subsearch workspace for other lookarounds. Unbounded lookahead can revisit
long suffixes and take quadratic time in the subject length.

## Backreferences

`\1` through `\32` select a numbered group, consuming the full run of decimal
digits. `\k<name>` and `(?P=name)` select a named group. The group must exist
and be closed before the reference in pattern order. Forward references, open
groups, group zero, malformed names and references inside character classes
report `InvalidBackreference` at the reference's opening byte.

A reference consumes the text captured by that group on the current search
path. A branch with a nonparticipating capture fails at the reference. An
empty participating capture matches empty text. Exact matching compares UTF-8
bytes. With `i` at the reference site, comparison uses the same simple Unicode
case folding as literals. References can be used in lookahead. A reference in
lookbehind contributes the width bounds of its group. Captures in successful
positive assertions can be referenced after the assertion.

Patterns containing backreferences, atomic groups, possessive quantifiers,
`\X`, nested assertions, variable-width lookbehind, conditional groups or subroutine calls use prioritized backtracking. This preserves distinct capture histories
when paths reach the same instruction and input offset. Alternative
choices and capture undo records live in a reusable heap buffer. Repetition
of a nullable body stops after an iteration that consumed zero bytes.
Other patterns use the Thompson interpreter.

The backtracking path allows 4,194,304 work units per operation and up to
262,144 pending choice and undo records. Work counts dispatched instructions,
bytes in exact comparisons and grapheme clusters, scalars in folded
comparisons and the requested
scalar rewind for lookbehind, as well as work compacting an atomic group’s
choice stack. All matches in one global operation share the
budget. Exhaustion produces `MatchLimit` from search, replacement or split,
including failures inside assertions. It does not produce a partial result.

## Conditional and branch-reset groups

`(?(condition)yes|no)` chooses a branch from a capture's participation
or an assertion. The optional `no` branch defaults to an empty match.
Conditions accept absolute group numbers, relative numbers such as `-1`
and `+1`, and names written as `name`, `<name>` or `'name'`.
An empty completed capture participates. A capture from an earlier iteration
also participates when the group is reopened. Backtracking restores the
participation state of the path being retried. For assertion conditions,
a successful positive test contributes its captures to the yes branch.
The result of the condition commits the branch choice at that position.

`(?(DEFINE)body)` declares groups and matches empty text. A conditional with
more than two branches, or a definition with a top-level alternative,
reports `UnexpectedToken` at the extra separator. An invalid capture
condition reports `InvalidBackreference` at the conditional's opening.

`(?|one|two)` restarts capture numbering for each top-level alternative.
Numbering after the group follows the alternative with the most captures.
For example, `(?|(a)(x)|(b))(c)` gives `(a)` and `(b)` number 1,
`(x)` number 2, and `(c)` number 3. A capture name may be repeated for
the same number across alternatives. A number receives at most one name
and a name identifies at most one number. Violations report
`DuplicateGroupName` at the conflicting name. Capture queries, conditions,
replacement templates and backreferences use the shared numbering.

## Subpatterns and recursion

`(?1)` calls a numbered capture, `(?+1)` and `(?-1)` use relative
numbers, and `(?&name)` and `(?P>name)` call a named capture.
`\g<...>` and `\g'...'` also accept a number or a name for a call.
Targets may be defined later, including in a `(?(DEFINE)...)` block.
`(?0)` calls the whole pattern. `(?R)` enables CRLF mode.
A call to a number shared by a branch-reset group uses its first definition.
An invalid target reports `InvalidBackreference` at the call's opening.

Calls use the flags of the target definition. On return, the caller's
captures and repetition state are restored. Choices within the called
pattern remain available to backtracking unless an atomic group or a
possessive quantifier commits the call. Matching inside the call can use
captures from its caller and captures completed along the current path.

In a conditional, `R` tests whether a call is active, `R0` through
`R32` test the innermost call's target, and `R&name` tests that
target by name. A bare `R` or `R1` spelling that also names a capture
tests capture participation. Explicitly delimited names test participation
as well.

The matcher allows 256 active subroutine calls and shares its existing
work and undo budgets with them. An attempt to enter the same target at
the same byte position as an active invocation fails that path. Nested
assertions entered from calls share the 64-level assertion limit.
Exhausting a limit returns `MatchLimit`.

## Atomic groups and possessive quantifiers

`(?>...)` tries its body in the usual match order. On the first success it
commits the body’s choices, so later failure cannot retry them. The group
itself takes no capture number. Captures inside it retain their number,
name and matched span. If the matcher retries a choice from outside the
group, it restores the earlier capture history.

`*+`, `++`, `?+`, `{n}+`, `{n,}+` and `{n,m}+` are possessive versions of the
greedy quantifiers. They act as an atomic group around the full repetition.
For example, `a*+a` cannot match `aaa` because the possessive repeat keeps
the entire run. The rule also commits the chosen branch of a fixed-count
repetition, such as `(?:a|ab){1}+c`.

Repeated modifiers or consecutive quantifiers report `InvalidQuantifier`
at the first extra character. An unclosed atomic group reports
`UnclosedGroup` at its opening parenthesis. Patterns that use these features
share the bounded interpreter and `MatchLimit` behavior of backreferences.

[Validation record](../status/phase-62.md).
