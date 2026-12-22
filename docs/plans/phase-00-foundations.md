# Phase 0 — Foundations, Toolchain, Test Harness

> **Revision:** 5 · **Spec:** frozen
> **Implementation status:** Done — detalhes e histórico: [`docs/status/phase-00.md`](../status/phase-00.md)

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 5 (frozen) — rev 5 (2026-11-23): **`tn explain <CODE>`.** The driver gains a diagnostic-code reference. `tn explain <CODE>` prints the written explanation of a code (one letter and four digits, case-insensitive) as `<CODE>: <title>`, a blank line, the explanation and a final newline; `tn explain --list` prints every code with an entry as `<CODE> <title>` in code order; a malformed code, an unknown code, no code and an extra argument are invocation errors (usage and exit 2). The table is `diag::explain`; a code is listed only when the language reference has a written explanation, and the LSP attaches a `codeDescription` only for a listed code (Phase 56 rev 49). Section 5.5 and P00.5.19 are the contract; `crates/driver/tests/explain.rs` is the CLI test. No language rule, diagnostic code or behaviour of an existing command changes.
>
> **Revision:** 4 (frozen) — rev 4 (A00-06; owner decision, 2026-11-07): P00.9.4 ("CI installs `clang` 22 and runs the tests on `windows-latest`") is deferred. The repository has no CI, and none will exist until the language reaches a stable version; until then the gates are the ones `AGENTS.md` lists (`cargo fmt`, `clippy -D warnings`, `cargo test --workspace`, the `.tn` corpus, `reverify_gaps.py`, `check_status.py`), run by hand before each commit and recorded in its "Last run". Adopting CI is the trigger that reactivates P00.9.4; the checks that depend on a host other than the development one (the POSIX thread backend, the C↔LLVM differential) stay manual until then. No behaviour change.
>
> **Revision:** 3 (frozen) — rev 3 aligns the text with the implementation; (A00-05, A00-07) The JSON renderer now emits `children` (the notes of a diagnostic, recursively, each with its own `spans`) as §5.2 says; the label text is still omitted and `spans` carries an extra `primary` flag. The §3 table of code ranges is only the initial reservation; the authoritative allocation is `docs/IMPLEMENTATION_PLAN.md` §1.4. CHANGELOG 2026-11-06.
>

</details>
> **Dependencies:** none
> **Inputs:** none
> **Outputs:** source-map service, diagnostic service, driver skeleton, test harness, CI
> **Estimate:** 1–2 weeks

---

## 1. Objective

Establish everything that is *not* language semantics: files, spans, diagnostics, the command-line driver, the test harness, and the toolchain. Every later phase depends on these contracts, so they are frozen here to prevent churn.

---

## 2. Scope

**In scope**
- Source file management and byte-offset spans.
- Diagnostic data model, severities, stable codes, human + machine rendering.
- CLI driver with all `--emit-*` flags and memory flags recognized (even if some are no-ops initially).
- Directive-driven test harness over `.tn` files.
- Continuous integration on Windows with LLVM installed.

**Out of scope**
- Any lexing/parsing/type/semantic behavior (Phase 1+).
- Code generation.

---

## 3. Data model

<a id="P00.3.1"></a>
<a id="P00.3.2"></a>
<a id="P00.3.3"></a>
<a id="P00.3.4"></a>
<a id="P00.3.5"></a>
```text
SourceId    = opaque integer, unique per added source (u32)
BytePos     = unsigned integer offset into a source (u32)
Span        = { lo: BytePos, hi: BytePos, src: SourceId }   // half-open [lo, hi)
SourceFile  = { id: SourceId, name: string, text: bytes, line_starts: List<BytePos> }
SourceMap   = { files: List<SourceFile> }

Level       = sum { Error | Warning | Note | PerfNote }
Label       = { span: Span, text: Option<string>, primary: bool }
Diagnostic  = { level: Level, code: Code, message: string, labels: List<Label>,
                children: List<Diagnostic> }              // children = notes
Code        = string of form "E" + 4 digits, or "W"+4 digits
```

<a id="P00.3.6"></a>
**Code ranges (reserved here, filled by later phases)**

| Range | Owner |
|---|---|
| E0001–E0099 | Lexer/Parser |
| E0200–E0299 | Name resolution |
| E0300–E0399 | Type system |
| E0400–E0499 | HIR lowering |
| E0500–E0599 | CFG |
| E0800–E0899 | Move/ownership |
| E1000–E1399 | Access |
| E1500–E1599 | Storage |
| E1700–E1799 | Closures |
| E2000–E2099 | managed/strict |
| E2100–E2199 | Regions |
| E2200–E2299 | Generics |
| E9000–E9999 | Internal compiler error (ICE) |

---

## 4. Interfaces

<a id="P00.4.2"></a>
<a id="P00.4.5"></a>
```text
SourceMap.add(name, text) -> SourceId
SourceMap.span(lo, hi, src) -> Span
SourceMap.lookup_byte(pos) -> { src: SourceId, line: u32, col: u32 }   // 1-based line/col
SourceMap.span_to_string(span) -> string                               // "file:line:col"

Handler.emit(diag: Diagnostic)
Handler.error_count() -> integer
```

**Preconditions / postconditions**
- `add` assigns a fresh `SourceId`; two files never share one.
<a id="P00.4.1"></a>
- `span` requires `lo <= hi` and both within `text.length`.
<a id="P00.4.3"></a>
- `span_to_string` is stable for a given `SourceMap`.
<a id="P00.4.4"></a>
- `Handler.emit` never panics; it records or prints.

---

## 5. Algorithm

### 5.1 Line index construction
<a id="P00.5.1"></a>
```text
line_starts = [0]
for i in 0..len(text):
    if text[i] == '\n': line_starts.append(i + 1)
```
`lookup_byte(pos)` binary-searches `line_starts` for the greatest start `<= pos`.

### 5.2 Rendering
<a id="P00.5.3"></a>
<a id="P00.5.4"></a>
- Human renderer: `file:line:col: level[code]: message`, then the source line, then a `^` underline for each primary label; secondary labels use `-`.
<a id="P00.5.5"></a>
- JSON renderer: one object per diagnostic with `level`, `code`, `message`, `spans[{lo,hi,file,line,col}]`, `children`.
<a id="P00.5.6"></a>
- `PerfNote` renders like `Note` but prefixed `performance note:` (design §38).

### 5.3 Driver pipeline (skeleton)
<a id="P00.5.7"></a>
```text
run(argv):
    opts = parse_args(argv)
    ctx = Context.new(opts)
    for src in opts.inputs:
        id = ctx.source_map.add(src.name, src.text)
        attempt(ctx.compile_to(opts.emit_stage))
    if handler.error_count() > 0: exit(1) else exit(0)
```
<a id="P00.5.8"></a>
<a id="P00.5.9"></a>
`--emit` stages recognized now: `tokens, ast, hir, mir, c, llvm`. `--explain-memory`, `--strict-memory`, `-O` are parsed now and stored in opts even if unused.

### 5.4 Test harness
<a id="P00.5.11"></a>
A `.tn` file may contain directives in comments:
```text
//@ run-pass
//@ compile-fail
//@ runtime-fail
//@ compile-flags: --strict-memory
//@ expect-stdout: Hello
//~ ERROR E0301
//~ WARN E0501
//~ NOTE some note text
```
<a id="P00.5.14"></a>
<a id="P00.5.15"></a>
Algorithm:
```text
for each tests/<area>/*.tn:
    expected = extract_directives(file)
    actual   = invoke_driver(file, expected.compile_flags)
    compare(actual, expected)         // exit status, diagnostics codes, stdout
```
<a id="P00.5.12"></a>
<a id="P00.5.13"></a>
- `//~` annotations attach to the following source line (or same line if trailing).
<a id="P00.5.16"></a>
<a id="P00.5.17"></a>
- A `run-pass` test must exit 0 and match `expect-stdout`; it also executes the compiled program when a backend exists.

### 5.5 Diagnostic-code reference

<a id="P00.5.19"></a>

`tn explain <CODE>` prints the written explanation of a diagnostic code and exits 0. `CODE` is one
letter and four digits (`E0301`, `W0302`), case-insensitive; the output is `<CODE>: <title>`, a blank
line, the explanation and a final newline. `tn explain --list` prints every code with an entry as
`<CODE> <title>`, one per line, in code order. A malformed or unknown code, a missing code and an
extra argument are invocation errors: the message goes to stderr, the usage follows where the shape
is wrong, and the exit code is 2. `-h`/`--help` prints the usage and exits 0. The command reads no
source, emits no compiler diagnostic and changes no build artifact.

The explanation table is the compiler resource `diag::explain`. A code is listed only when the
language reference has a written explanation for it; an unlisted code has no entry, and the editor
attaches no `codeDescription` to it (Phase 56 Section 5.5.7), so a link is never dead. The table's
codes are sorted and unique.

---

## 6. Invariants

<a id="P00.6.1"></a>
1. Every node in every IR carries a `Span` (enforced progressively, but the type exists now).
<a id="P00.6.2"></a>
2. Every diagnostic has at least one label.
<a id="P00.6.3"></a>
3. Diagnostic codes come from the reserved ranges; unknown codes are an ICE.
<a id="P00.6.4"></a>
4. The driver never panics on malformed source; it reports.
<a id="P00.6.5"></a>
5. Identical inputs produce byte-identical diagnostics (determinism).

---

## 7. Diagnostics

<a id="P00.7.1"></a>
No language diagnostics yet. Establish the ICE convention: if the compiler reaches an impossible state, emit `E9000 internal compiler error: <detail>` plus a `NOTE` asking the user to report, then abort the compilation with exit code 101.

---

## 8. Test plan

<a id="P00.5.2"></a>
<a id="P00.5.18"></a>
| Category | Case |
|---|---|
| unit | line-index lookup for CRLF, LF, empty file, last-line-without-newline |
| unit | span-to-string formatting |
| integration | a stub compile with one deliberate error renders the caret correctly |
| integration | `tn explain E0301`, `--list`, an unknown code, a malformed code and a missing code |
| harness | directive extraction and comparison for all categories |
| harness | `expect-stdout` mismatch fails |

---

## 9. Acceptance (DoD)

<a id="P00.9.1"></a>
1. Workspace builds on `x86_64-pc-windows-msvc`.
<a id="P00.9.2"></a>
2. `tn check sample.tn` renders a span-accurate diagnostic.
3. `cargo test` runs the harness and at least one self-test.
<a id="P00.9.4"></a>
4. CI installs `clang` 22 and runs the tests on `windows-latest`. (Rev 4: deferred until the language reaches a stable version; the hand-run gates of `AGENTS.md` stand in for it.)
<a id="P00.5.10"></a>
5. All flags in the phase index are accepted by the CLI (unknown flags rejected with usage).

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| LLVM install fragile in CI | Keep codegen out of CI until Phase 7; cache the LLVM install. |
| Span/line bugs discovered late | Extensive unit tests now; spans are load-bearing for everything. |
| Diagnostic format churn | Freeze the JSON schema in this document. |

---

## 11. Frozen decisions

- `Span` is `{lo, hi, src}` with **half-open** `[lo, hi)` byte offsets.
- Diagnostic codes are stable strings; ranges above.
- Harness directives use `//~` and `//@`.
- Human + JSON renderers both exist from day one.

## 12. Open decisions

- Whether `--emit` is a single flag with a value or separate flags: freeze as **separate flags** for now.
