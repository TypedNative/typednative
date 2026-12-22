# Backend strategy — LLVM is the development backend, C is frozen

> **Status:** decided 2026-10-30 (owner). Canonical for backend policy.
> **Baseline:** commit `6232ae16` — the last commit at which the full suite ran
> green on **both** backends (codegen 510, `tn test tests` 1609, UI 6/6,
> reverify `ok=158`).

## Decision

The **LLVM backend is the only development and gate backend**. The C backend is
**frozen**: it stays in the tree, keeps compiling, and is realigned later. No
new feature, no C-only fix, and no test that requires C parity may block LLVM
work.

The reason is focus: the remaining implementation work is large and splitting it
across two backends buys little. The C backend remains valuable as a
**differential oracle** and as a possible second target, so it is frozen rather
than removed.

## What "frozen" means

- **Compiles, always.** `cargo build -p codegen-c` and
  `cargo check --workspace --all-targets` remain in the gate. A build break is
  cheap to find now and expensive later.
- **No new work.** New semantics (`@` surface, MIR nodes, layout, ABI) are
  implemented and tested on LLVM only. The C backend does not gain features.
- **Breakage from shared crates** (HIR/MIR/ty/resolve) may be fixed by the
  smallest change that restores compilation; it is not an invitation to extend
  the C backend.
- **`--backend c` stays** but is documented as frozen and allowed to diverge
  from LLVM (`tn --help` says so, and the CLI keeps accepting it).
- **The differential is not a gate.** `check_both` and friends run the LLVM half
  by default; the C half is opt-in.

## Gate

```sh
cargo fmt --all -- --check
cargo check --workspace --all-targets       # keeps codegen-c compiling
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace                       # codegen tests are LLVM-only
cargo run -q -p driver -- test tests
```

The C backend's own execution is not part of this list. In particular,
`crates/driver/tests/codegen.rs` gates the C build/run/compare half and every
C-emission assertion behind `TN_C_DIFFERENTIAL`.

## Replaying the differential

The differential is a resumption tool, not a gate. Run it against the frozen
baseline when measuring drift or starting a realignment:

```powershell
$env:TN_C_DIFFERENTIAL = "1"
cargo test -p driver --test codegen
```

```sh
TN_C_DIFFERENTIAL=1 cargo test -p driver --test codegen
```

- Without the variable, each test builds and runs **LLVM only** and skips its C
  assertions.
- With it, the test builds and runs C too, compares the two outputs, and
  re-enables the C-emission assertions, exactly as before the freeze.
- A nightly or manual job may set the variable; a red differential there is a
  **measurement**, not a merge blocker. The divergence set is whatever fails
  relative to `6232ae16`.

## Resumption criterion

The freeze is provisional, not permanent. **Realign the C backend before the
first console target, or before any release that announces C support** —
whichever comes first. Without a named trigger the provisional state becomes
permanent by default.

When the trigger is met:

1. Run the differential at `TN_C_DIFFERENTIAL=1` and diff the failures against
   `6232ae16`; that set is the drift since the freeze.
2. Realign in one focused increment (the C backend is expected to be behind
   LLVM, not independently redesigned).
3. Remove the freeze notes from this document, `AGENTS.md`, `ENGINEERING.md`
   and `tn --help`, and make the differential a gate again.

## Warnings gate (`-Werror`) is blocked by the freeze

The emitted C is C11: clang accepts it under `-std=c11 -fsyntax-only`. It is not
warning-clean, though. `crates/driver/tests/c_backend_warnings.rs` measures the
warnings of three fixtures and pins five categories
(`-Wcast-function-type-mismatch`, `-Wdeprecated-declarations`,
`-Wunused-function`, `-Wunused-label`, `-Wunused-variable`). A
`-std=c11 -Wall -Wextra -Werror` gate fails on that output today, and removing
the warnings means changing the frozen C backend, which "No new work" forbids.
So the test measures and pins the categories, and it fails on any category
outside the pinned set.

**Trigger:** revisit the `-Werror` gate when the frozen C backend is realigned,
the same condition as the differential replay in the resumption criterion above.
At that point the pinned set must be emptied and `c_backend_warnings.rs` must
assert no warnings instead of pinning them.

## Linkage divergence: bodyful `extern(ABI)` definitions (phase 49 rev 19)

Phase 49 rev 19 says a bodyful `extern(ABI)` definition is emitted under its
linker symbol with external linkage. The LLVM backend does that. The frozen C
backend does not: `--emit-c` writes such a definition as `static` under the
internal `tn_f<def>` name, so it is not linker-visible and a C caller cannot
link to it. This is recorded as a known divergence under ENG-5.3. The C backend
is not changed to close it, and no test asserts C linkage for these
definitions. It is part of the realignment condition above: when the C backend
is realigned, this divergence is the first item to close.

## Risk: LLVM becomes its own judge

With the C differential out of the gate, an LLVM layout or ABI defect is caught
only by the LLVM tests themselves. Mitigation is mandatory for new work:

- A new layout test asserts **explicit expected values** — `size`, field
  `offset`s, and array/slice `stride` — rather than "the same as C". A test that
  only compares backends would have to be re-enabled with
  `TN_C_DIFFERENTIAL` and is not a substitute.
- A new ABI test names the expected C-ABI shape directly.
- Existing differential tests keep their concrete LLVM outputs; the LLVM half
  always runs.

## History

- 2026-10-30 — owner decision: freeze C, focus on LLVM. Chosen option: keep C in
  the tree, out of the gate, with the differential replayable on demand and a
  named resumption trigger. Baseline recorded at `6232ae16`.
