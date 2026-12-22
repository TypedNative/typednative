# Crate review — `span`

## 1. Scope and metrics

Line counts are physical non-empty lines (read in full; no build/test run, per review constraints).

| File | Lines | Role |
|---|---:|---|
| `crates/span/src/lib.rs` | 226 | `SourceId`, `BytePos`, `Span`, `LineCol`, `SourceFile` (line index + `line_col`/`line_text`), `SourceMap`, 6 unit tests |
| `crates/span/src/hash.rs` | 216 | Dependency-free `Sha256` (FIPS 180-4), `hex`, `file_hash`, `normalize_line_endings`, `portable`, 2 unit tests |
| **src total** | **442** | Matches the stated ~0.4k. |

**PROJECT_STRUCTURE.md accuracy:** the Foundation row (`docs/PROJECT_STRUCTURE.md:20`) says the crate owns "`SourceMap`/`SourceId`/spans; dependency-free SHA-256 (`Sha256`, `file_hash`) used for all fingerprints". Accurate and complete: every type named exists, `Sha256` and `file_hash` are the only fingerprint implementation in the workspace (verified — `crates/pkg/src/manifest.rs:15` re-exports `span::hash::{hex, Sha256}` rather than defining its own). The row does not mention `portable` or `normalize_line_endings`, which are part of the fingerprint contract.

## 2. Responsibility and API surface

**Owns:** source identity and byte addressing for the entire compiler, and the single fingerprint primitive. Every later phase threads `Span` values through its IR and diagnostics (`lib.rs:3-4`).

**Consumers:** effectively every crate (`ast`, `parser`, `lexer`, `resolve`, `ty`, `hir`, `mir`, `analyses`, `diag`, `pkg`, `build`, `codegen-*`, `ffi-*`, `driver`, `test-support`). `span::hash::{file_hash, portable, Sha256}` is used for the incremental fingerprints (`crates/driver/src/pipeline.rs:1258,106`), the package/lockfile digests (`crates/pkg/src/manifest.rs:1011,1035`), the 49C Layer C keys (`crates/build/src/cimport.rs:594-696`), and the observed-include hashing.

**Key public surface:** `SourceId`, `BytePos`, `Span::{new, merge, len, is_empty}`, `LineCol`, `SourceFile::{id, name, text, line_count, line_col, line_text}`, `SourceMap::{new, add, file, span, lookup, span_to_string}`; `hash::{Sha256::{new, update, finish}, hex, file_hash, normalize_line_endings, portable}`.

## 3. Architecture and design assessment

**SHA-256 correctness and portability.** The implementation is standard and verified: IV, K table, message schedule (`σ0`/`σ1`), compression (`Σ0`/`Σ1`, `Ch`, `Maj`), and the `0x80` + zero padding + 64-bit big-endian bit length in `finish` (`hash.rs:19-90`). I checked the padding edge cases against the algorithm: `buffered == 56` writes `0x80` at index 56, takes the `> 56` branch, compresses, then zero-fills 0..56 — correct; `buffered == 63` writes at 63, takes the branch with an empty fill — correct; `finish` on an empty message yields the empty-string digest. `update`'s buffering is correct (it compresses exactly when the buffer reaches 64, and the tail path sets `buffered = bytes.len() < 64`). Arithmetic is pure `u32` with `wrapping_add` and `rotate_right`, so the digest is **fully portable** — no `usize`/endianness assumptions anywhere in the compression function. Four NIST/RFC vectors are pinned by `matches_known_vectors` (`hash.rs:206-224`) including the one-million-`a` case, which exercises the multi-block path, and `streaming_matches_one_shot` pins the buffering against a one-shot hash with 7-byte chunks. This is as strong as a dependency-free SHA-256 gets.

`file_hash` normalizes `\r\n` → `\n` before hashing (`hash.rs:161-186`) so a CRLF checkout hashes identically to an LF one. Two consequences worth naming: only `\r\n` is normalized (a lone `\r` is preserved, which is intentional and documented at `hash.rs:168-169`), and a UTF-8 BOM is *not* stripped, so two files differing only by a BOM hash differently — correct behaviour, but it means the "same content" rule is specifically about line endings, not about all invisible bytes. `portable` (`hash.rs:189-194`) joins components with `/` so digests do not depend on the host separator; on Windows the drive prefix renders as `C:` and the result is `C:/foo/bar`, so `portable` is host-stable but not cross-host-stable — acceptable for a cache key that is never shared between hosts, which is exactly how it is used (`crates/build/src/cimport.rs:742` stores the original spelling and documents the cache as host-local).

**Line-index accuracy.** `SourceFile::new` precomputes `line_starts` by scanning for `\n` and recording the position *after* each (`lib.rs:96-101`), giving one entry for an empty file and one for a trailing newline — the conventional layout. `line_col` (`lib.rs:127-138`) binary-searches and, on a miss, takes the preceding line start, so any position on a line maps to that line. `line_text` (`lib.rs:141-158`) clamps an out-of-range line to the end of the text and trims trailing `\n`/`\r`, so a CRLF file renders clean source text. The four tests pin LF, CRLF, empty, and last-line-without-newline. This is correct.

**Span containment.** There is no containment primitive: `Span` exposes `new`, `merge`, `len` and `is_empty`, and callers that need "is `inner` inside `outer`" open-code the comparison. That is a defensible minimal surface — the workspace grep found no `Span::contains` call site and ~100 `merge` call sites, so `merge` is the one span combinator the pipeline actually uses — but the invariant that `merge`'s `debug_assert_eq!(self.src, other.src)` protects is only *checked* in debug builds (see §4).

## 4. Findings

`[P3]` **`Span::merge` silently produces a bogus span when the two inputs come from different files, in release builds** — `crates/span/src/lib.rs:52-62`. The function uses `debug_assert_eq!` for the same-`SourceId` precondition, so a release build accepts the call and returns a span carrying `self.src` with `lo`/`hi` taken from `other`. The result is a span that points into the wrong file at a byte range that may be out of bounds for it. This is the classic hot spot for cross-file spans: `crates/parser/src/pat_ty.rs:28-29` merges three spans in one expression (`lhs.span().merge(rhs.span())` then `.merge(span)`), and the merges at `crates/parser/src/item.rs:803` (`start.merge(end).merge(brace)`) and `expr.rs:500` chain as well. No current call site is known to be wrong (a single parse of one file cannot produce a foreign `src`), so the risk is latent rather than live. Fix: either make the check unconditional (return `self` or the second span, or panic with a clear message), or narrow the type so a merge across files is unrepresentable.

`[P3]` **`Span::len` subtracts without a guard, and the `lo <= hi` invariant is only a `debug_assert!`** — `crates/span/src/lib.rs:46-49` (`Span::new` documents "lo must not be greater than hi" but only asserts it in debug) and `crates/span/src/lib.rs:64-66` (`self.hi.0 - self.lo.0`). In a release build an inverted span is representable, and `len()` then either panics on overflow (debug) or wraps to a near-`u32::MAX` value. The consequence is concrete: `crates/diag/src/lib.rs:192` uses `label.span.len().max(1)` as the caret-repeat count, so an inverted span renders a ~4-billion-character caret line (see `diag.md` §4). It also weakens `Span::is_empty` and `merge`'s `min`/`max`. Fix: clamp in `len` (`self.hi.0.saturating_sub(self.lo.0)`) or enforce `lo <= hi` in `Span::new` unconditionally.

`[P3]` **`BytePos` is `u32`, and the line index casts `i + 1` to `u32` without a check** — `crates/span/src/lib.rs:22` and `crates/span/src/lib.rs:99` (`BytePos((i + 1) as u32)`). A source file at or above 4 GiB truncates every subsequent line start, so `line_col` and `line_text` report wrong lines for the tail of the file and the byte positions stored in spans are wrong. This is unreachable for the current corpus but is an unchecked cast at a foundation boundary. Fix: either document the 4 GiB ceiling on `SourceMap::add` (ENG-2.8 requires the justification to sit at the point of use) or widen to `u64`.

`[P3]` **`SourceFile::line_col` does not clamp a position past the end of the text** — `crates/span/src/lib.rs:129-137`. A `pos` beyond `text.len()` maps to the last line with `col = pos - line_start + 1`, which can be far larger than that line's length. Callers reach this only with an out-of-range span, which the previous finding makes representable. Fix: clamp `pos` to the file length (or to the line's end) in `line_col`.

## 5. Spec conformance

The crate is foundation, not phase-governed; the applicable documents are `docs/PROJECT_STRUCTURE.md` (Foundation row, layering rule 4 for fingerprints) and `docs/DESIGN.md` for cross-cutting principles.

| Source | Verdict |
|---|---|
| `docs/PROJECT_STRUCTURE.md:20` — owns `SourceMap`/`SourceId`/spans and the dependency-free SHA-256 used for **all** fingerprints | Conformant. Verified there is exactly one SHA-256 implementation in the workspace; `crates/pkg/src/manifest.rs:15` re-exports it. |
| `docs/PROJECT_STRUCTURE.md:94-97` — fingerprints derive only from stable inputs, never nondeterminism | Conformant; `file_hash` is a pure function of the (line-ending-normalized) bytes. |
| AGENTS.md "Zero external dependencies — only `std` plus workspace path crates" | Conformant; `span` has no workspace dependencies at all. |
| ENG-2.8 (no unchecked casts/defaults that hide failures without an adjacent justification) | Two unchecked casts without adjacent justification (`lib.rs:99`, `lib.rs:64`) — see §4. No spec change requested. |

## 6. Test coverage

**Unit tests in the crate:** 6 in `lib.rs` (lines 202-262) — LF line starts and `lookup`, CRLF (line count, `line_text`, `lookup` across a CRLF boundary), empty file, last line without a newline, `span_to_string` (`file:line:col`), and `merge`. 2 in `hash.rs` — four known SHA-256 vectors and streaming-vs-one-shot equivalence. This is appropriate and non-redundant for a 442-line foundation crate.

**No other test target covers `span` directly**, which is correct for a leaf primitive; it is exercised transitively by every parser/diagnostic test in the workspace.

**What has no test:**
- `portable()` — no unit test pins the `/`-separator behaviour or the Windows drive-prefix rendering, even though the 49C cache key depends on it (`crates/build/src/cimport.rs:600-604`).
- `normalize_line_endings` beyond what `file_hash`'s consumers observe — no direct test of the lone-`\r` case or of a BOM.
- `Span::len`/`is_empty` (only `merge` is tested), including the inverted-span behaviour that `diag`'s caret code depends on.
- `SourceMap::file` panic on an unregistered `SourceId` (documented with `# Panics` at `lib.rs:180-181`, worth a `#[should_panic]`).
- `SourceMap::add` returning sequential ids and `span`/`lookup` consistency.

## 7. Risks and technical debt

1. **`Span::merge`'s cross-file precondition is debug-only (P3, §4).** No owner named. Trigger: a cross-module diagnostic that merges spans from two files (currently structurally impossible from one parse).
2. **`Span::len` / `u32` positions (P3, §4).** No owner. Trigger: an inverted span reaching the renderer, or a >4 GiB source file.
3. **No containment helper.** Not a defect; the surface is minimal and `merge` is the only combinator in use. Revisit if a caller needs `contains`.
4. **`portable` host-dependence** (drive prefix on Windows) is documented at the use site (`crates/build/src/cimport.rs:740-741`) but not in `span` itself.

## 8. Recommendations

1. Make `Span::merge`'s same-file precondition unconditional (panic with a clear message, or return the non-bogus span), or clamp `Span::len` with `saturating_sub` so an inverted span cannot become a 4-billion-character caret.
2. Add an adjacent justification for the `(i + 1) as u32` cast at `lib.rs:99` (a documented 4 GiB ceiling), or widen `BytePos` to `u64`.
3. Clamp `line_col`'s `pos` to the file length.
4. Add a `portable()` unit test (component joining, a nested path, and a Windows-style absolute path) since the 49C cache key depends on it, plus a `normalize_line_endings` test covering lone `\r` and a BOM.
5. Add `#[should_panic]` tests for `SourceMap::file` with an unregistered id and for `Span::new` with `lo > hi`, so the documented panics are pinned rather than merely asserted.
