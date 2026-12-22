# S20 — same-module activation: implementation plan

> **For agentic workers:** this plan is executed increment by increment; each task ends with
> a green gate and its own commit. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** a pack declared by the module that declares its receiver type activates wherever
that module is imported, so a library type's own methods need no separate import, while a
pack for a foreign type keeps its opt-in.

**Architecture:** the resolver already computes a per-module active set in
`finalize_extensions` from two sources (locally declared, explicitly imported). This adds a
third: a pack whose declaring source is its receiver type's declaring source, for every
module whose imports reach that source. The type checker is untouched — it reads
`Resolution::active_extensions` — except for the two diagnostic notes whose wording assumes
"a module import activates nothing". The standard library moves one pack
(`core.iter.IteratorMethods` → `core.iter_adapters.IteratorMethods`) so that the iterator
adapters keep the explicit opt-in of Phase 50 §2.5, and the repository migrations drop the
imports that become redundant.

**Tech stack:** Rust workspace (`crates/resolve`, `crates/ty`), the embedded standard library
in `crates/resolve/src/stdlib.rs`, and the `.tn` fixture corpus.

**Execution:** native (inline), six commits, each gated; the spec and this plan are
committed before any code.

**Spec:** `docs/plans/phase-48-generic-methods-extensions.md` rev 15 (§5.6 P48.5.6.e/f, §5.7,
§5.8, §8, §9), `docs/plans/phase-50-core-standard-library.md` rev 103 (§2.1, §2.5, §3.4, §7,
§9.4, §9.5#3), `docs/plans/phase-43-modules-imports.md` rev 16 (§4, invariant 3).

## Global Constraints

- Activation conditions (Phase 48 §5.6 P48.5.6.e), in this order: (1) the pack's declaring
  module is the receiver type's declaring module; (2) the calling module reaches that module
  through an import — an import whose target module is that one, or an import of a named
  declaration whose *defining* module is that one; (3) the pack is visible to the calling
  module. Activation never grants visibility.
- `ActiveExtensions` is keyed by `ExtensionDefId`; a group import is one import per name;
  aliases preserve identity.
- No new precedence: an implicitly active pack is the same tier as a locally declared one, so
  two applicable candidates are **E4805** (Phase 24 §5.3, Phase 48 §6 invariant 5).
- Foreign packs (declaring module ≠ receiver type's module) and receivers with no defining
  module (primitive, tuple, `[T; N]`, `Slice<T>`, function type) keep the explicit named
  import and the existing **E4806** / **E5004** diagnostics.
- Non-transitivity stays: importing a module that itself imports the type's module activates
  nothing.
- No new diagnostic code is introduced; no diagnostic is retired.
- **Gate per task** (all seven, on the task's final tree): `cargo fmt --all -- --check`;
  `cargo clippy --workspace --all-targets --all-features -- -D warnings`;
  `cargo nextest run --workspace --no-fail-fast`;
  `cargo run -q -p driver -- test tests` (corpus); `manual/examples/verify.ps1`;
  `python scripts/check_status.py`; `python scripts/reverify_gaps.py`
  (OPEN=0 DRIFT=0 REGRESSION=0). Tasks 4 and 5 touch the standard library and dozens of
  files, so their `reverify_gaps.py` and corpus runs are not optional - the probes observe
  the library.
- `AGENTS.md`'s `**Last run:**` is recorded once, after Task 6, in its own commit.

## Measured before the plan (all re-verified on this tree)

| Fact | How it was measured | Result |
|---|---|---|
| Library packs in their receiver type's own module | script over `stdlib.rs` (16 `core`/`alloc`/`std` modules) | **11 same-module**, 2 foreign (`ReaderDecoding`/`WriterEncoding` over `core.io.Reader`/`Writer`) |
| Explicit `*Methods` imports in the repository | line scan of `tests/`, `manual/`, `crates/` | **36 to remove** (25 files), **3 to rename**, **5 foreign kept** (3 `.tn` + 2 embedded in `codegen.rs`) |
| Module alias qualifies a type path | `import std.fs as f;` + `f.OpenOptions(...)` + `o.validate()` | exit 0 — alias works in type, constructor and receiver position |
| Same, without the pack import | same file minus `import std.fs.OpenOptionsMethods;` | **E5004** today ("importing a library module does not activate its extension packs") |
| `OpenOptions.new()` | `OpenOptionsMethods` members | **does not exist** — the pack declares only `validate`; the alias fixture uses `validate` |
| `LM.load(...)` with a group-imported pack alias | `import std.dynlib.{Library, LibraryMethods as LM};` | **E2801** — an associated (receiver-less) method is qualified by the receiver *type*, not by the pack |
| Associated methods need no activation | `std.dynlib.Library.load(...)` with only `import std.dynlib;` | exit 0 (Phase 48 §5.6 rev 9), so the five `LibraryMethods` imports were already inert |
| `tests/surface/import_group.tn` still asserts its claim | read + run | **no** — it imports `LibraryMethods as LM` and never uses either name; re-base it |
| Local extension colliding with a now-implicit pack | script: every `extension ... for <library type>` in `tests/`, `manual/`, `crates/`, members intersected with the pack's | **0 collisions** |
| A pack in its own module over another module's type is accepted | `foreign_pack.tn` + `import foreign_owner.Counter;` | exit 0 — the re-base shape is valid |
| `import std.fs;` + `std.fs.OpenOptions(...)`, and `import std.fs.OpenOptions;` + `OpenOptions(...)` | two-line probe | both exit 0 |

## Review focus

- A pack that is `internal` (package-visible) but not `export`ed: it must activate for a
  same-package importer and never for another package. The plan covers `export`ed packs and
  a non-exported pack (active only at home); if `internal` cannot be distinguished at
  `finalize_extensions` time, the first increment must treat it as non-exported and record
  the limitation instead of silently exporting it.
- A type reached through a **re-export**: importing only the re-exporting module must not
  activate the pack, importing the re-exported *name* must.
- A receiver named by a **qualified path without any import**: still E4806, and the note must
  say "import the type's module or its name", not "import the pack".
- A pack whose receiver type is generic or an interface (`Shared<T>`, `Iterator<T>`): the
  rule keys on the *defining declaration*, so the substitution must not matter.
- Two active packs with one method name, where one of them became active only through this
  change: **E4805**, and the message must let the user qualify one.

## File structure

| File | Responsibility |
|---|---|
| `crates/resolve/src/table.rs` | `Resolution` gains `extension_receiver: HashMap<DefId, Option<DefId>>` (the pack → receiver type declaration) |
| `crates/resolve/src/lower.rs` | fill it in `Item::Extend`; `finalize_extensions` computes the third activation source |
| `crates/resolve/src/scope.rs` | initialise the new map |
| `crates/resolve/src/stdlib.rs` | split `CORE_ITER` into the protocol and `CORE_ITER_ADAPTERS`; register the new module in `source()` |
| `crates/ty/src/check/extension.rs` | the two diagnostic notes (`report_inactive_extension`) |
| `tests/modules/*` | activation, boundary, re-export and ambiguity fixtures |
| `tests/layers/*`, `tests/**`, `manual/examples/*`, `crates/driver/tests/*` | the migration |
| `docs/audit/phase-{43,48,50}.md`, `docs/status/phase-{43,48,50}.md` | verdicts flipped as each increment lands |

---

### Task 1: the resolver records each pack's receiver type

**Files:**
- Modify: `crates/resolve/src/table.rs` (next to `extension_block_of_method`, line 252)
- Modify: `crates/resolve/src/scope.rs` (the `Resolution::default`-style initialiser, line ~45)
- Modify: `crates/resolve/src/lower.rs:1232-1258` (`Item::Extend`)
- Test: `crates/resolve/src/lower.rs` (unit tests module at the end of the file)

**Interfaces:**
- Produces: `Resolution::extension_receiver: HashMap<DefId, Option<DefId>>` — the pack's
  `DefId` maps to `Some(receiver type DefId)` when the receiver is a nominal type declaration
  this compilation resolved, and `None` for a primitive, tuple, array, slice or function
  receiver. Task 2 consumes it.

- [ ] **Step 1: write the failing unit test** in `crates/resolve/src/lower.rs` tests, using
  the existing helper that lowers a source string (mirror the nearest existing extension
  test): a source with `struct S {}` + `extension SM for S {}` must yield
  `extension_receiver[sm] == Some(s_def)`, and `extension Zero for i32 {}` must yield
  `extension_receiver[zero] == None`.

- [ ] **Step 2: run it and watch it fail**
  `cargo nextest run -p resolve -E 'test(extension_receiver)'` — expected: compile error, the
  field does not exist.

- [ ] **Step 3: implement** — add the field to `Resolution`, initialise it, and in
  `Item::Extend` insert `extension_receiver.insert(ext_def, target_def)` where `target_def`
  is already computed as `self.res.def_of(decl.target.id)` (line 1249).

- [ ] **Step 4: run the test** — same command; expected PASS. Then
  `cargo nextest run -p resolve` and `cargo fmt --all -- --check`.

- [ ] **Step 5: commit** — `git add crates/resolve && git commit -m "resolve: record the receiver type of every extension pack"`.

---

### Task 2: same-module activation

**Files:**
- Modify: `crates/resolve/src/lower.rs:648-680` (`finalize_extensions`)
- Create: `tests/modules/same_module_pack_module_import.tn`
- Create: `tests/modules/same_module_pack_name_import.tn`
- Create: `tests/modules/ext_pack_module_alias.tn`
- Create: `tests/modules/ext_pack_group_import.tn`
- Create: `tests/modules/foreign_owner.tn` (types: `Counter`, `Row`, `Stepper`)
- Create: `tests/modules/foreign_pack.tn` (the three packs over those types)
- Modify: `tests/modules/named_ext_containing_module_inactive.tn`,
  `tests/modules/for_index_inactive.tn`, `tests/modules/for_protocol_inactive.tn` (re-base
  onto the foreign pair, verdict stays E4806)

**Interfaces:**
- Consumes: `Resolution::extension_receiver` (Task 1), `self.source_module`,
  `self.module_sources`, `self.module_scopes[..].imports` (`ImportTarget::{Module, Def}`),
  `res.exported`.
- Produces: `active_extensions` gains the third source; nothing else changes shape.

- [ ] **Step 1: write the four failing fixtures.**

`same_module_pack_module_import.tn` (run-pass, prints `ok`):
```tn
import std.fs;

function main(): void {
    let o = std.fs.OpenOptions(false, true, false, false, true, false);
    match (o.validate()) {
        Ok(_) => { print("ok"); },
        Err(_) => { print("err"); },
    }
}
```
`same_module_pack_name_import.tn` (run-pass, prints `ok`): the same body with
`import std.fs.OpenOptions;` and `OpenOptions(...)`.
`ext_pack_module_alias.tn` (run-pass, prints `ok`): `import std.fs as f;` and `f.OpenOptions(...)`.
`ext_pack_group_import.tn` (run-pass, prints `ok`): `import std.fs.{OpenOptions};`.

- [ ] **Step 2: run them and watch all four fail with E5004** —
  `cargo run -q -p driver -- test tests/modules` (the new fixtures report
  `error[E5004]: standard-library extension 'OpenOptionsMethods' is not active`).

- [ ] **Step 3: implement the third source** in `finalize_extensions`: build
  `reached: HashMap<SourceId, HashSet<SourceId>>` from each module's imports — `Module(id)`
  contributes `module_sources[id]`, `Def(d)` contributes `defs[d].span.src`; then, for every
  `DefKind::Extension` whose `extension_receiver` is `Some(t)` with
  `defs[t].span.src == defs[ext].span.src` and which is exported
  (`res.exported.contains(&ext)`), insert `ext` into `active[m]` for every module `m` whose
  reached set contains that source. Keep the existing two sources and the prelude exemption
  untouched.

- [ ] **Step 4: run the four fixtures** — expected: four passes printing `ok`. Then
  `cargo nextest run --workspace --no-fail-fast`, and the corpus
  `cargo run -q -p driver -- test tests`.

- [ ] **Step 5: re-base the three negatives** onto the foreign pair: add
  `foreign_owner.tn` (three `export struct`s) and `foreign_pack.tn` (three `export extension`s
  over `Counter`/`Row`/`Stepper`, importing `foreign_owner.Counter` etc.), then point
  `named_ext_containing_module_inactive.tn`, `for_index_inactive.tn` and
  `for_protocol_inactive.tn` at `foreign_owner` + the type, keeping `//~ ERROR E4806` and
  updating each header comment to say "pack declared by a module other than the receiver
  type's". Leave `named_ext_owner.tn` / `for_index_owner.tn` / `for_protocol_owner.tn` in
  place — other fixtures import them.

- [ ] **Step 6: run the three** — expected: still E4806 each; then the full corpus.

- [ ] **Step 7: commit** — `git add crates/resolve tests/modules && git commit -m "resolve: a pack of the receiver type's own module activates with that module (S20)"`.

---

### Task 3: the boundary, the diagnostics, and the ambiguity

**Files:**
- Modify: `crates/ty/src/check/extension.rs:530-564` (`report_inactive_extension`)
- Create: `tests/layers/library_foreign_pack_e5004.tn` (compile-fail, `//~ ERROR E5004`)
- Create: `tests/modules/re_export_owner.tn`, `tests/modules/re_export_mid.tn`,
  `tests/modules/re_export_pack_name.tn` (run-pass), `tests/modules/re_export_module_only_e4806.tn`
- Create: `tests/modules/same_module_pack_ambiguous_e4805.tn` (compile-fail)

**Interfaces:**
- Consumes: Task 2's active set. Produces: the final note wording for E4806 and E5004.

- [ ] **Step 1: write the three failing fixtures.**
  `library_foreign_pack_e5004.tn`: a small struct implementing `core.io.Reader<i32>` (mirror
  `tests/layers/io_dispatch_contracts.tn`'s `Sink`, reduced to `read_into`), then
  `import alloc.encoding;` and a call to `r.decode_all(...)` — expected **E5004**.
  `re_export_pack_name.tn`: `re_export_owner.tn` declares `export struct S` + `export extension
  SM for S`; `re_export_mid.tn` does `export import re_export_owner.S;`; the fixture does
  `import re_export_mid.S;` and calls `s.m()` — **passes**, because the published `DefId`
  belongs to `re_export_owner`. `re_export_module_only_e4806.tn`: `import re_export_mid;` then
  `re_export_mid.S(...)` + `.m()` — **E4806**.
  `same_module_pack_ambiguous_e4805.tn`: `import std.fs;` plus a local
  `export extension MyValidate for std.fs.OpenOptions { function validate(read self): bool }`,
  then `o.validate()` — expected **E4805**.

- [ ] **Step 2: run them** — expected: `library_foreign_pack_e5004` already passes the
  assertion (E5004 exists today) — keep it as the regression pin; the other three fail
  (re-export by name gives E4806 today; the ambiguity E4805 appears only after Task 2).

- [ ] **Step 3: rewrite the two notes.** E5004: "`{ext_name}` is a standard-library pack for a
  type declared by another module; importing the receiver's module does not activate it
  (Phase 50 §2.5, Phase 48 §5.6)". E4806, exported case: "activate it with an explicit
  `import <module>.{ext_name}`, or import the receiver type's module or name when the pack
  belongs to it". Non-exported case unchanged.

- [ ] **Step 4: run** `cargo run -q -p driver -- test tests` — expected: the three new
  fixtures pass their directives, no other fixture changes.

- [ ] **Step 5: commit** — `git add crates/ty tests/modules tests/layers && git commit -m "ty: name the receiver's module in the E4806/E5004 notes; pin the foreign, re-export and ambiguity boundaries"`.

---

### Task 4: move the iterator adapters to `core.iter_adapters`

**Files:**
- Modify: `crates/resolve/src/stdlib.rs` — `CORE_ITER` (line 356) keeps only
  `export interface Iterator<T>`; new `CORE_ITER_ADAPTERS` holds `TakeIter`, `SkipIter`,
  `EnumerateIter`, `MapIter`, `FilterIter`, `apply_pred`, `apply_fold` and
  `export extension<T> IteratorMethods for Iterator<T>` (import `core.iter` at its top); add
  `"core.iter_adapters" => Some(CORE_ITER_ADAPTERS)` to `source()` (line ~6470) and to the
  `every_skeleton_module_parses` list (line ~6735)
- Modify: `crates/resolve/src/loader.rs:654` (comment) and
  `crates/driver/tests/codegen.rs:13801` (comment)
- Modify: `tests/layers/iter_adapter_pack.tn:7`, `tests/nested_optional/iterator_adapters.tn:4`,
  `manual/examples/stdlib.tn:2` — the import becomes
  `import core.iter_adapters.IteratorMethods;`

**Interfaces:**
- Produces: the module `core.iter_adapters`, whose pack is foreign to `Iterator<T>` (declared
  in `core.iter`), so `import core.iter;` no longer activates it.

- [ ] **Step 1: move the text.** Cut the adapter block out of `CORE_ITER` into
  `pub const CORE_ITER_ADAPTERS: &str = "\...";` (keep the doc comment, update its first
  sentence to name `import core.iter_adapters.IteratorMethods;`).

- [ ] **Step 2: register the module** in `source()` and in `every_skeleton_module_parses`.

- [ ] **Step 3: run the library tests** —
  `cargo nextest run -p resolve` (the parse test covers the new module) and then the four
  fixtures that use adapters: `cargo run -q -p driver -- test tests` — expected: they fail to
  resolve the pack until Step 4, which is the point of the move.

- [ ] **Step 4: rename the three imports** and the two comments; update `manual/09`'s text and
  `manual/examples/stdlib.tn`.

- [ ] **Step 5: verify** — the whole gate above, with `python scripts/reverify_gaps.py`
  explicitly: the probes compile library programs, so a broken library module shows up there
  before the corpus does.

- [ ] **Step 6: commit** — `git add crates tests manual && git commit -m "stdlib: the iterator adapters live in core.iter_adapters, keeping their opt-in (Phase 50 rev 103)"`.

---

### Task 5: the migration sweep

**Files:**
- Modify: 25 files, removing **36** `import <module>.<Pack>;` lines whose pack is same-module
  (the list is reproducible with the scan in "Measured before the plan": `SharedMethods` 10,
  `DecoderMethods` 9, `LibraryMethods` 5, `LibraryOpen` 4, `ChannelMethods` 2,
  `EncoderMethods` 2, `BarrierMethods`/`OpenOptionsMethods`/`SemaphoreMethods`/
  `TypeInfoMethods` 1 each)
- Keep the 5 foreign imports (`ReaderDecoding` ×3, `WriterEncoding` ×2)
- Modify: `tests/surface/import_group.tn` — `//@ check-only`, body
  `let l: Library = Library(0); print(LM.symbol(l, 0, 0));`
- Modify: `tests/modules/named_ext_qualified_without_activation.tn` — point it at the foreign
  pair from Task 2 so it keeps pinning §5.8 (a pack that is *not* active, called qualified)
- Create: `tests/modules/same_module_pack_explicit_import.tn` (run-pass) — keeps an explicit
  `import std.fs.OpenOptionsMethods;` to prove the old form is still legal and silent
- Modify: `manual/examples/calc_host.tn`, `manual/examples/stdlib.tn`, `crates/driver/tests/public_abi_loader.rs`
  (6 import lines), `crates/driver/tests/codegen.rs` (embedded sources)
- Modify: the `*_owner.tn` header comments that state "importing the containing module does
  not activate" (they must now say "for a pack of another module")

- [ ] **Step 1: remove one import at a time, running the corpus after each file group** —
  `cargo run -q -p driver -- test tests`; expected: no fixture changes verdict.

- [ ] **Step 2: re-base the two vacuous fixtures** (`import_group.tn`,
  `named_ext_qualified_without_activation.tn`); run them alone, expected pass.

- [ ] **Step 3: run the whole gate** — all seven checks, `reverify_gaps.py` and the corpus
  included.

- [ ] **Step 4: commit** — `git add -A && git commit -m "tests, manual: drop the 36 imports a same-module pack no longer needs (S20)"`.

---

### Task 6: close the books

**Files:**
- Modify: `docs/audit/phase-48.md` — `P48.5.6.a` → `OK` (three sources, fixture list),
  `P48.5.6.e` → `OK` with every fixture name below
- Modify: `docs/audit/phase-43.md` — `P43.4.u3` → `OK`
- Modify: `docs/audit/phase-50.md` — the E5004 line gains the `.tn` fixture that finally
  exercises it
- Modify: `docs/status/phase-{43,48,50}.md` — drop "Implementacao pendente" from the rev
  bullets

**Fixture → row matrix (what turns each row green):**

| Audit row | Fixtures that prove it |
|---|---|
| `P48.5.6.a` (three sources) | `same_module_pack_module_import`, `same_module_pack_name_import`, `named_ext_explicit_import` |
| `P48.5.6.e` (same-module rule) | `ext_pack_module_alias`, `ext_pack_group_import`, `same_module_pack_module_import`, `re_export_pack_name`, `same_module_pack_explicit_import` |
| `P48.5.6.e` (foreign packs keep E4806/E5004) | `named_ext_containing_module_inactive`, `for_index_inactive`, `for_protocol_inactive`, `library_foreign_pack_e5004`, `re_export_module_only_e4806` |
| `P48.5.6.f` (no precedence) | `same_module_pack_ambiguous_e4805` |
| `P43.4.u3` (activation is explicit) | the same-module positive fixtures plus `re_export_module_only_e4806` |

- [ ] **Step 1: flip the rows** and run `python scripts/audit_consolidate.py` (exit 0, and the
  NOTE list must not name these rows).

- [ ] **Step 2: run the document gates** — `python scripts/check_status.py`,
  `python scripts/reverify_gaps.py` (OPEN=0 DRIFT=0 REGRESSION=0).

- [ ] **Step 3: run the full gate** — `cargo fmt --all -- --check`,
  `cargo clippy --workspace --all-targets --all-features -- -D warnings`,
  `cargo nextest run --workspace --no-fail-fast`, corpus, manual examples.

- [ ] **Step 4: record the run** in `AGENTS.md`'s `**Last run:**` (date, commit, counts,
  ledger unchanged) and commit it separately.

---

## Out of scope (recorded, not done here)

- `internal` (package-visible, not exported) packs: Task 2 activates exported packs only. If
  the resolver cannot tell `internal` from private at `finalize_extensions` time, record it as
  a limitation in the audit row instead of widening activation.
- A consumer that imports only a **re-exporting module**: the pack stays inactive; this is
  the recorded advice, not a defect.
- Any change to the lookup tiers, to `E2803`, or to the prelude exemption.
