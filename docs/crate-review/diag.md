# Crate review — `diag`

## 1. Scope and metrics

| File | Lines | Role |
|---|---:|---|
| `crates/diag/src/lib.rs` | 279 | `Level`, `Label`, `Diagnostic` (+ child notes), `Handler`, `render_human`, `render_json`, `json_string`, 4 unit tests |
| **src total** | **279** | |

**PROJECT_STRUCTURE.md accuracy:** the Foundation row (`docs/PROJECT_STRUCTURE.md:22`) says the crate owns "`Handler`, diagnostics, human + JSON rendering". Accurate and complete; the pipeline row adds the relevant invariant — "Each stage emits diagnostics into `diag::Handler` and returns early on error. Rendering happens only in `main.rs`" (`docs/PROJECT_STRUCTURE.md:80-81`), which the code honors: the only render call sites are `crates/driver/src/main.rs:80,82`, and the 49D CLI deliberately prints raw messages instead (`crates/driver/src/gen_c_header.rs:545-552`).

## 2. Responsibility and API surface

**Owns:** the diagnostic model (level, code, message, labels, child notes), collection and error counting, and the two renderers. It is also the crate that owns the stated policy "No phase may `panic!` on user input; user-facing problems are emitted here" (`lib.rs:3`).

**Consumers:** every compiler crate constructs `Diagnostic`s through it; `crates/driver/src/main.rs` renders; `crates/driver/src/pipeline.rs` and each stage call `Handler::emit`/`error_count`.

**Key public surface:** `Level::{Error,Warning,Note,PerfNote}` + `prefix` (`lib.rs:12-29`); `Label::{primary, secondary, with_text}` (`lib.rs:33-60`); `Diagnostic::{new, error, warning, note, perf_note, with_primary, with_secondary, with_note, anchor}` (`lib.rs:64-126`); `Handler::{new, emit, error_count, diagnostic_count, diagnostics}` (`lib.rs:130-158`); `render_human` / `render_json` (`lib.rs:161-244`).

The `PerfNote` level is a first-class advisory level used by memory/storage analysis (`lib.rs:9-10`), which is the right modelling — it does not get shoehorned into `Warning` and does not affect `error_count`.

## 3. Architecture and design assessment

**The model.** `Diagnostic` carries `level`, a `String` code, a message, a list of span-anchored `Label`s (each with a `primary` flag and optional text), and a list of child `Diagnostic`s for notes — a one-level tree. `anchor()` (`lib.rs:119-125`) resolves the header location as "first primary label, else first label, else none", which is the conventional rustc-like rule and is unit-tested (`anchor_prefers_primary`). `Handler` (`lib.rs:129-158`) uses `RefCell<Vec<_>>` + `Cell<usize>` for interior mutability so it can be shared as `&Handler` across stages; `error_count` is maintained incrementally in `emit` rather than recomputed, which is what makes the pipeline's "return early on error" cheap. Rendering is a pure function of `(&[Diagnostic], &SourceMap)`, which is the correct separation and is what allows `--json` to be a one-line switch in `main.rs`.

**Human renderer.** `render_one_human` (`lib.rs:169-211`) emits `file:line:col: error[CODE]: message`, then for each label a source line with a caret/`-` underline and the label text, then recurses into children with a 2-space indent. Labels are distinguished by marker (`^` primary, `-` secondary), which is the standard convention. `<unknown>` is used when a diagnostic has no labels.

**JSON renderer.** `render_json` (`lib.rs:214-244`) emits an array of objects with `level`, `code`, `message`, and a `spans` array of `{file, line, col, lo, hi, primary}`. `json_string` (`lib.rs:246-262`) escapes `"`, `\`, `\n`, `\r`, `\t` and the remaining C0 controls as `\u00xx`. Note that the escape set covers the JSON spec's required set for control characters and the two mandatory escapes; it does not escape U+2028/U+2029 or lone surrogates (the latter cannot occur in a valid Rust `&str`), which is acceptable for a compiler-diagnostics consumer.

**Note/label support.** Both are present and adequate: primary and secondary labels, labels with and without text, and child notes. `Diagnostic::note` hardcodes the code `"N0000"` (`lib.rs:91-93`), which is the one modelling shortcut — every note in the compiler shares one code. Notes are used heavily as explanatory children (e.g. `crates/build/src/cimport.rs:435,565,766`), so a consumer filtering by code cannot distinguish them.

**`panic!`/ICE separation.** There is none, and the crate does not pretend otherwise — but the gap is worth stating precisely. The policy at `lib.rs:3` is a convention, not an enforced boundary: there is no `Level::Ice`, no bug-report helper, no `catch_unwind` anywhere in the workspace (verified by grep across `crates/`), and no "internal compiler error" string in any crate. A panic in any phase therefore escapes as a Rust panic with a backtrace on stderr and a non-zero exit, bypassing both renderers. Since `main.rs:77-84` only renders `session.handler.diagnostics()`, an ICE produces *no* diagnostics at all, including none of the valid errors that were already collected. Given the compiler's size (~70k lines per the ENGINEERING.md rationale) and that it is itself the deliverable, a minimal ICE path would materially improve the failure mode. Also relevant: `render_human`/`render_json` both index the `SourceMap` by `label.span.src` without bounds checks, so a label carrying a `SourceId` that is not registered in the map (for example `ffi_gen::dummy_span()`'s `SourceId(0)` against an empty map, or a span from a different session) panics inside the *renderer* — turning a recoverable diagnostic into an ICE.

## 4. Findings

`[P2]` **The human renderer uses the raw span length as the caret-repeat count, with no clamp to the line, so a multi-line label renders one source line under an arbitrarily long underline** — `crates/diag/src/lib.rs:191-205`. `let caret_len = label.span.len().max(1) as usize;` (`lib.rs:192`) then `std::iter::repeat_n(marker, caret_len)` (`lib.rs:194`) is written after a *single* source line (`lib.rs:190` calls `file.line_text(lc.line)`). For a diagnostic anchored on a whole item — an `@repr(C)` placement error, a function-item-as-value E4924, a region/ownership diagnostic on a whole statement or body — `span.len()` is the full byte length of the item, so the output is one source line followed by hundreds or thousands of `^` characters on a line of its own. Two compounding details: `Span::len` is an unchecked subtraction (`crates/span/src/lib.rs:64`), so an inverted span yields ~4 billion markers, and `col.saturating_sub(1)` spaces are emitted before them, so the underline also drifts past the end of the line whenever the label ends after the newline. The same label is rendered correctly in JSON (`render_json` reports `lo`/`hi` as numbers). Fix: clamp `caret_len` to the remainder of the line from `col` (`line_text.len().saturating_sub(col - 1).max(1)`), and cap it at a reasonable maximum.

`[P2]` **Both renderers index the `SourceMap` with the label's `SourceId` and panic on an unregistered id, so a malformed diagnostic becomes an ICE inside the renderer** — `crates/diag/src/lib.rs:184` (`sm.file(label.span.src)`), `crates/diag/src/lib.rs:229` (`sm.lookup(label.span.src, label.span.lo)`), `crates/diag/src/lib.rs:232` (`sm.file(label.span.src)`), and `crates/diag/src/lib.rs:173` (`sm.span_to_string(s)` → `sm.lookup`). `SourceMap::file` is documented with `# Panics` (`crates/span/src/lib.rs:180-181`), so the panic is intended behaviour for a bad id — but the *renderer* is the wrong place to enforce it, because it converts a data problem in a diagnostic into a process abort after compilation has otherwise succeeded. The live exposure is the `dummy_span()` convention: `ffi_gen` constructs every synthetic declaration with `Span::new(SourceId(0), 0, 0)` (`crates/ffi-gen/src/ir.rs:422`) and its validator attaches those spans as primary labels (`crates/ffi-gen/src/validate.rs:202,301,354`). Today the 49D CLI avoids the renderer and prints raw messages (`crates/driver/src/gen_c_header.rs:545-552`), but nothing prevents a future caller from passing `HeaderOutput::diagnostics` to `render_human` with a map that has no file 0 — or, worse, with a map whose file 0 is a *different* file, which would silently mis-locate 49D diagnostics rather than fail loudly. Fix: resolve `label.span.src` through a fallible lookup and render an explicit `<unknown span>` (or a `SourceId(0)` marker) when the file is not registered.

`[P3]` **`Diagnostic::note` hardcodes the code `"N0000"`, so every note in the compiler is indistinguishable by code** — `crates/diag/src/lib.rs:91-93`. Notes are attached as children in many places (e.g. `crates/build/src/cimport.rs:435,565,766`) and are the main carrier of "what should the user do next". A consumer filtering or grouping diagnostics by code cannot tell them apart, and there is no constructor for a note with a code. Fix: add `note_with(code, message)` and keep `note` as the defaulting convenience.

`[P3]` **`Level::PerfNote` renders as the free-text `"performance note"`, which leaks a natural-language phrase into the JSON contract** — `crates/diag/src/lib.rs:26` (`Level::PerfNote => "performance note"`), consumed at `lib.rs:221` (`\"level\":\"{}\"`). Every other level is a single token (`error`, `warning`, `note`), so a JSON consumer parsing `level` gets an unadvertised multi-word value. Fix: emit `"perf-note"` (or a separate `"kind"` field) and keep the prose for the human renderer.

`[P3]` **There is no ICE path: a panic in any phase bypasses both renderers and discards the diagnostics already collected** — `crates/driver/src/main.rs:77-84` renders only `session.handler.diagnostics()` after `pipeline::run` returns, and there is no `catch_unwind` or ICE level anywhere in `crates/` (verified by grep). The crate's own policy ("No phase may `panic!` on user input", `lib.rs:3`) is therefore unenforceable by construction: whatever a stage managed to emit before panicking is lost, and the user sees a Rust backtrace instead. Given that the crate is the only component positioned to define this boundary, the gap belongs here. Fix: add a minimal `Level::Ice` (or a `Diagnostic::ice(code, message)` constructor plus a doc comment on the intended `catch_unwind` wrapper at the `pipeline::run` call site in `main.rs`), so an abort path at least flushes the collected diagnostics and prints a canonical internal-error line. Note that this touches `driver/src/main.rs` and is therefore a coordinated change, not a `diag`-only edit.

## 5. Spec conformance

Foundation crate with no governing phase spec. Applicable documents:

| Source | Verdict |
|---|---|
| `docs/PROJECT_STRUCTURE.md:22` — owns `Handler`, diagnostics, human + JSON rendering | Conformant. |
| `docs/PROJECT_STRUCTURE.md:80-81` — each stage emits into `Handler` and returns early; rendering only in `main.rs` | Conformant; the only render call sites are `main.rs:80,82`. |
| `crates/diag/src/lib.rs:3` — "No phase may `panic!` on user input" | **Unenforced and unenforceable as written** (see §4 P3): no ICE level, no `catch_unwind`, and the renderers themselves can panic on an unregistered `SourceId`. No spec change requested; this is an implementation gap against the crate's own stated policy. |
| `docs/ENGINEERING.md` ENG-1.5 (validate diagnostics at boundaries) | Partially met: the diagnostic *content* is well-tested; the diagnostic *rendering* robustness (clamping, unregistered ids) is not. |

## 6. Test coverage

**Unit tests in the crate:** 4 (`lib.rs:264-315`) — `collects_and_counts_errors` (handler emission, error vs diagnostic count), `human_render_has_location_and_caret` (asserts the `error[E0001]: …` line, `sample.tn:2:1`, and a `^`), `json_render_escapes` (quote and newline escaping, array brackets), and `anchor_prefers_primary`. The JSON tests cover the escape path but not the `spans` array's structure.

**No integration test renders a real diagnostic** from a `tn` invocation — `crates/driver/tests/ui.rs` (the directive harness) launchers `tn check` and only greps the combined stdout/stderr for expected *codes*, never the rendered shape, and never `--json`. So the human/JSON renderers are only exercised by the four unit tests against a synthetic 12-byte source.

**What has no test:**
- A multi-line label (the caret-overflow defect in §4) — no test uses a span longer than one line.
- A diagnostic with several labels (primary + secondary) and with child notes, i.e. the recursive indent path.
- `Level::Warning` / `Level::Note` / `Level::PerfNote` rendering (only `Error` is asserted).
- A label whose `SourceId` is not registered in the map (the panic path).
- `render_json`'s `spans` array content (file/line/col/lo/hi/primary), including the control-character `\u00xx` escape.
- `Handler::diagnostics()` cloning semantics and `diagnostic_count` after errors.

## 7. Risks and technical debt

1. **Caret overflow on multi-line labels (P2, §4).** No owner. Trigger: any diagnostic anchored on an item or block that reaches a user — several ownership/region diagnostics already do.
2. **Renderer panics on an unregistered `SourceId` (P2, §4).** Trigger: a caller passing `ffi_gen::HeaderOutput::diagnostics` (or any synthetic-span diagnostic) to `render_human`/`render_json`. The `dummy_span()` convention makes this easy to hit.
3. **No ICE path (P3, §4).** Owner: `diag` + `driver` jointly. Trigger: any compiler bug on non-trivial input.
4. **`note`'s shared `N0000` code (P3, §4).** Trigger: tooling that filters by code.
5. **`PerfNote` in JSON (P3, §4).** Trigger: an external consumer parsing `level`.

## 8. Recommendations

1. Clamp the caret length to the remainder of the rendered line (`lib.rs:191-194`) and cap it; add a test with a label spanning two lines.
2. Make label rendering fallible — resolve `label.span.src` through a checked lookup and emit `<unknown span>` instead of panicking, in both renderers (`lib.rs:173,184,229,232`).
3. Add `Level::Ice` or `Diagnostic::ice` plus a documented `catch_unwind` wrapper at the `pipeline::run` call site in `main.rs`, so an abort still flushes collected diagnostics and prints a canonical internal-error line.
4. Add a `note_with(code, message)` constructor; keep `note` as the defaulting convenience.
5. Render `PerfNote` as a single JSON token (`perf-note`) and keep the prose only in the human renderer.
6. Add renderer tests for: multiple labels with a secondary, child notes, all four levels, and `render_json`'s full `spans` object — these are the parts of the output contract that tooling actually depends on.
