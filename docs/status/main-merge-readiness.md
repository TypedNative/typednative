# Integration review: optimization branch and main

Review date: 2026-11-28. This is a merge-readiness review, not a claim that a
merged compiler has been built or tested. No main-worktree files were modified.

## Compared histories

- Common ancestor: `5f539913e00fb9f9c122867c98e1f79a9a3faa3a`.
- Optimization branch before this delivery's commits: `161240dc`, six commits
  beyond the common ancestor.
- Committed main reviewed: `c5a87c5b`, 46 main-only commits.
- No Git remote is configured; this comparison concerns the local `main`.

Main's committed work spans 158 paths. Before committing the pending manual,
specialization and Phase 57 work, 35 paths had changed on both branches. The
initial `git merge-tree --write-tree --name-only HEAD main` simulation reported
17 conflicting paths, including six compiler files. The post-commit simulation
below is the final inventory; path overlap alone does not establish a conflict
or semantic compatibility.

## What main adds

| Area | Main-side changes to preserve |
|---|---|
| Parallelism, Phase 47 through rev79 | Failure aggregation/cancellation, early-exit rules, region values, nested paths and edge-completeness verification; program-storage places, closure/dynamic-call targets and borrowed capture environments |
| Borrowed results | A41-14 aggregate-return loan propagation, overlapping the broader loan implementation in this branch |
| Packages/OS, Phases 44/51 | `scope_path`, `open_scope`, `open_project_root`, executable-directory resource fallback and build-only `install_dir` copying |
| Text, Phase 16 | Annotated `string` to owned `String` conversion and `String.with_capacity` |
| Tooling, Phase 56 | More AST/HIR/MIR, token/resolution and trusted/report commands served through the analysis path |

## Live main contains additional uncommitted work

A read-only inspection of `.` found
changes to `mir_parallel.rs`, Phase 47 rev80, phase indexes/CHANGELOG/AGENTS,
the manual reference chapters and README, plus untracked field-storage region
fixtures and a **13-lesson `manual/tutorial/` course** with examples/verifier.

None of that dirty work is in `c5a87c5b`; an ordinary merge of that commit cannot
include it. Preserve it in its owning worktree. Once its owner commits it, refresh
the comparison before integrating. Do not overwrite those lessons with this
branch's `manual/tutorials/` track: reconcile content, compiled examples and HTML
navigation deliberately instead of keeping two competing introductory courses.

The uncommitted rev80 explicitly refines field-level region analysis while the
write-back still stores the whole aggregate. Its own contract says a future
region executor must first store per field. Such analysis must not be reused as
proof that concurrent whole-aggregate writes or a vectorized loop are independent.

## Required semantic resolutions

1. **Loans versus identity aliases.** Reconcile main's `return_view_params` and
   `through_ctors` with this branch's `return_loan_params`/`aggregate_loans`.
   Preserve closure constructors, later field/element stores, closure-aware
   `CallSigs`, retention consumers and the owner/view distinction. Do not retain
   two divergent loan-flow implementations or take `queries.rs` wholesale.
2. **Effects.** Keep one implementation of transitive storage/opaque/cancellation
   propagation before argument translation. Preserve main's `param_origins`,
   field-path translation and `EffectMap.dynamic`/`.env`, alongside this branch's
   `FnEffects::preserves_index_bounds`. More localized effects do not replace the
   separate nontrapping pointwise-helper or typed vectorization proofs.
3. **Return cleanup and cancellation.** Reconcile both fixes in
   `mir_drops::elaborate_with`, retaining the final returned-local marker after
   its last assignment and cancellation-exit verification/E4712. Preserve main's
   public `copy_locals` helper and observable `CancelPoll` effect classification.
4. **LLVM initialization.** Keep both `emit_scope_table()` and
   `configure_scalar_clones(mir)`, owner/scalar clone emission, added scope inputs
   and cancellation declarations. Keep `small_calls::apply` after complete module
   emission and before readable-symbol rewriting.
5. **Driver/report/cache integration.** Main's extracted `print_loops` must use
   typed verdicts and selected dynamic-loop reporting on both analysis and build
   paths. Preserve pre-consumption owner fallback and exact receipt validation.
   Combine scope-name/path cache inputs with the full
   `i4v4…bcev2…dlv4…nv1sc1` suffix. Scope contents and install destinations do not
   become compiled-program identity; cache hits must still perform installation.
6. **Documentation and ledger.** Retain both histories, current owning-phase
   revisions and Phase 57 registration. Reconcile duplicate gap records using
   probes, then run the status checker. Update manual07/09 for the supported
   scope/install and text-conversion surface after the code is integrated.

## Additional static findings to reproduce after integration

These are review findings, not executed merged-tree regressions:

- Main's `tn_pfail_begin`/`tn_pfail_count` allocate failure-frame/tables, while
  `tn_pfail_end` clears a pending pointer. Inspect ownership of retained
  `Failures<E>` records before designing release; repeated successful/failing
  regions under no-GC need allocation/release counters and one/four workers.
- Annotated conversion of a fresh template/clone to `String` needs no-GC coverage.
  `mir_no_gc::is_read_rvalue` must classify the generated `string_to_owned` call
  consistently with its temporary-consumption/lifetime contract; do not merely
  add an exemption without exactly-once cleanup evidence.
- Analysis-driven `tn check` uses `scope_names: None` and a root-text fallback
  for `open_scope`. Reproduce an imported helper opening an undeclared scope;
  verify E4441 parity with ordinary build/check paths.

## Integration sequence and acceptance

Commit this branch's reviewed work first. Preserve/commit the separate live-main
work in its owning session, refresh the comparison, then integrate main **into
the optimization branch/worktree**. Resolve the six semantic areas above before
merging the result back to main. No blanket `ours`/`theirs` resolution.

Run complete `borrowed_aggregates`, alias/effect tests, `return_scope_drop`,
owner-return/drop tests, `bounds_effects`, `dynamic_loops`, pointwise-helper
positives/negatives and `small_calls`. Include main's closure-environment,
dynamic-target, transitive-storage and cancellation-cleanup fixtures. Exercise
scope/install/cache-hit behavior, imported-scope diagnostics, native tests and
Public ABI; cover O0/O2 and GC/no-GC where supported.

Finally run workspace build/check/fmt/Clippy, full nextest plus doctests, the
language corpus, status/self-test and gap re-verification. Rebuild/check the
manual and reconcile both tutorial tracks. Existing branch-only passes do not
prove the merged tree. No merge, push or main checkout cleanup was performed.

## Final simulation and branch verification

Local commits:

- `8b7494ba`: bounded small-call optimization, retained benchmark sources/results
  and Phase 57 registration. Shared phase indexes remain in the same commit.
- `23f6b059`: English reference/tutorial rewrite, tested fixtures and static HTML
  build/Pages workflow.

Final simulation: `git merge-tree --write-tree --name-only 23f6b059 c5a87c5b`.
Actual exit1 is the expected conflict result; no merge was started in the index
or working tree. The simulated result tree is
`98321e89d1f21466c768fb80e2c1016daeef06ce`. Log:
`reports/premerge-tree-final.log` and `.exit`.

**18 conflicting paths: six compiler files, ten documentation/ledger files,
AGENTS.md and the standard-library manual chapter.**

```text
AGENTS.md
crates/analyses/src/alias.rs
crates/analyses/src/mir_access.rs
crates/analyses/src/mir_drops.rs
crates/analyses/src/queries.rs
crates/codegen-llvm/src/runtime.rs
crates/driver/src/pipeline.rs
docs/IMPLEMENTATION_PLAN.md
docs/audit/phase-16.md
docs/audit/phase-41.md
docs/ledger/GAPS.md
docs/ledger/closed.tsv
docs/ledger/probes.tsv
docs/ledger/rc_map.tsv
docs/plans/CHANGELOG.md
docs/plans/README.md
docs/plans/phase-50-core-standard-library.md
manual/09-stdlib.md
```

Fresh verification before the commits, on the unchanged compiler pin
`97bdcae161fdbe46d82ba7032e695d1ca81312cf36ee7f0f77d15c159235e1d7`:

- Full nextest: **2428/2428, 0 skipped, 363.091s**, actual exit0.
- Full ledger: **OPEN3 / DRIFT0 / REGRESSION0 / ok211**, actual exit0; AGENTS
  Last run updated. Open probes remain A41-15, A54-19, PERF-OWNER-COPY-INDEX.
- Workspace check/all-targets, Clippy/all-features, fmt, frozen-C build and
  workspace doctests passed. Existing hard-link fallback warnings are retained.
- Eight renderer tests, strict HTML build and **2987 local links/assets with
  zero errors** passed; status/self-test agree at1042asserted/74check-only/0pending.
- Offline small-call artifact reconciliation passed40builds/160positives/
  40mutations,640native observations and160CLI+10warmups. These are retained
  observations, not newly collected timings or a new throughput claim.
- Previous384frozen compiler source inputs remain unchanged; no merged-tree
  execution was performed. Native manual tests are included in nextest.

Logs are retained under `reports/premerge-*` (local ignored artifacts).
Static integration reviews were independent read-only inspections; speculative
regressions above remain to be reproduced, not normalized as accepted behavior.

## Merge result (2026-11-28)

- Branch `merge/borrow-safety-no-gc` was created from committed main `c5a87c5b`
  in an isolated worktree; `codex/borrow-safety-no-gc` (`cb446f02`) is merged
  into it with a real merge commit (not a fast-forward).
- All 18 conflicting paths were resolved across the six areas above. A41-14 has
  one implementation (`return_loan_params`/`aggregate_loans`, with main's
  aggregate-return evidence); main's `param_origins`, dynamic/closure/storage/
  cancellation summaries, `mir_drops` final-return cleanup, scope table,
  scalar clones and cache inputs are preserved; `small_calls::apply` remains
  after module emission and before readable-symbol rewriting.
- Merged-tree gates: `cargo check --workspace --all-targets` and
  `cargo build -p driver` finish; `cargo fmt --all -- --check` and
  `cargo clippy --workspace --all-targets --all-features -- -D warnings` are
  clean; `tn test tests` reports **2342 passed, 0 failed**; full nextest reports
  **2482/2482 passed, 0 skipped** (360.9 s); workspace doctests
  are clean; `check_status.py` agrees (1064 asserted, 74 check-only, 0 pending);
  `reverify_gaps.py` reports **OPEN=3, DRIFT=0, REGRESSION=0, ok=218**;
  `audit_consolidate.py` exits 0 (61 phases, 762 gaps, 159 high, 194 RC);
  the manual's relative links resolve (483 checked, 0 broken).
- Focused evidence: A16-16 prints `live 2 d2` (storage) and `1` (`--no-gc`);
  the A41-14 compile-fail fixture rejects with E1103 and its safe aggregate
  counterpart runs; a fresh template/clone converted to `String` stays E2005
  under `--no-gc` at -O0/-O2, while a named source converts.
- **Reproduced, pre-existing (not caused by this merge):** under `--no-gc`,
  `std.env.scope_base()` with a non-empty `TN_PACKAGE_ROOT` ends with
  `0xC0000374` (heap corruption). `env-only` (`scope_base` alone) and
  `scope-only` (`open_scope`) both crash at -O0/-O2; an empty or unset base is
  clean. The same `env-only` package crashes with a clean `c5a87c5b` build, so
  this is a pre-existing main defect. Do not claim scope support under no-GC
  until it is fixed.
- **Fixed afterwards:** the cause was not the environment. `return x` after
  `if (x is T)` returned a copy of the payload of an owned optional and the
  callee still dropped the optional at scope exit, freeing the returned
  buffer. `mir::lower` now lowers that return (and a consumed narrowed
  payload) as `MovePayload`, which clears the source's drop flag. Regression
  fixture: `tests/no_gc/return_narrowed_optional.tn` (crashes without the
  change, prints `2` with it); `scope_base()` runs clean under `--no-gc`.
  `open_scope` under no-gc was not re-run.
- A fresh Windows checkout materializes CRLF in `.tn` fixtures. Three
  public-ABI sidecars with multi-line string literals produced `\r\r\n`;
  `run_pass_expected_sidecars` now normalizes fixture source to LF before
  compiling (test-harness normalization only; no language change).
- A41-15, A54-19 and PERF-OWNER-COPY-INDEX remain open. This branch merge
  did not include live main's uncommitted Phase 47 rev80 or its separate
  13-lesson `manual/tutorial/` course; a later final integration
  (`main-rev80-manual`) merged both with this branch, and its gates are
  recorded in `AGENTS.md`.
