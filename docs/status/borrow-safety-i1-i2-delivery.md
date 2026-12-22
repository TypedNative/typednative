# I1/I2 delivery record

```yaml
spec_ref: "Phase 20 rev 12; Phase 23 rev 8; Phase 41 rev 18; Phase 54 rev 18 (frozen)"
files_changed:
  - path: "crates/analyses/src/queries.rs"
    why: "Separate returned handle identity from loans carried in aggregate components; propagate overwritten fields."
  - path: "crates/analyses/src/queries/retention.rs"
    why: "Infer conservative non-return retention using existing origin transfer functions."
  - path: "crates/analyses/src/view_roots.rs"
    why: "Track wrapper payload loans and union every resolved indirect target."
  - path: "crates/analyses/src/mir_access.rs"
    why: "Use concrete aggregate payloads and retain loans of mixed owner/view results."
  - path: "crates/analyses/src/mir_no_gc.rs"
    why: "Allow owner-backed views only with a non-retention proof."
  - path: "docs/plans, docs/status, docs/ledger, manual/05-ownership-memory.md, AGENTS.md"
    why: "Record specification changes first, synchronize status and report verified behavior."
  - path: "crates/resolve/src/stdlib.rs"
    why: "The benchmark sorter must explicitly bind the mutable borrowed slice with let write. Existing regression exposed by stronger loans."
invariants_preserved:
  - "Slice remains move-only; owners are not silently cloned."
  - "Class sharing and fresh-object identity are unchanged."
  - "No runtime, allocator, ABI or destructor timing changes; no I3/I4."
spec_gaps_found:
  - description: "A41-15: loans inserted through Array.push are not carried by a returned Array<Slice<T>>; both baseline and current compiler accept the compile-only reproducer."
    marker: "A41-15 (docs/audit/phase-41.md; docs/ledger/probes/A41-15.tn)"
    resolution_chosen: "Record as an open collection-effect limitation; do not claim full G12-G14 coverage or execute the invalid access."
tests_added:
  - "crates/driver/tests/borrowed_aggregates.rs: aggregate/wrapper loans, overwrite, independent owner, fresh class, indirect union, retention and unknown/raw effects"
  - "tests/no_gc/named_owner_view_call.tn: supersedes the former blanket E2005 fixture"
commands_run:
  - cmd: "cargo build -p driver; python scripts/reverify_gaps.py (baseline)"
    result: "pass"
    note: "OPEN=1 DRIFT=0 REGRESSION=0 ok=204"
  - cmd: "negative controls: remove aggregate loan propagation / take only first indirect target"
    result: "pass"
    note: "Both targeted guards fail for the intended unsafe acceptance; originals restored."
  - cmd: "cargo fmt --all -- --check; cargo check --workspace --all-targets; cargo clippy --workspace --all-targets --all-features -- -D warnings; cargo build -p codegen-c"
    result: "pass"
    note: "All exit 0, final source, Windows. C backend build only; LLVM is the execution gate."
  - cmd: "cargo nextest run --workspace --no-fail-fast; cargo test --workspace --doc"
    result: "pass"
    note: "Summary [410.095s]: 2268 tests run, 2268 passed (6 slow), 0 skipped; doctests exit 0. TN_TEST_JOBS=4, target/final-gates."
  - cmd: "cargo test -p driver --test borrowed_aggregates --test bench_and_testing"
    result: "pass"
    note: "12 new regressions and 4 existing benchmark/testing cases passed; no-GC programs executed under -O0 and -O2."
  - cmd: "reports/borrow-safety/tn-release.exe test tests"
    result: "pass"
    note: "2290 passed, 0 failed (directive runner; execution assertions are covered by workspace sidecar/native tests)."
  - cmd: "python scripts/reverify_gaps.py --tn reports/borrow-safety/tn-release.exe; python scripts/audit_consolidate.py"
    result: "pass"
    note: "OPEN=1 (pre-existing A41-15), DRIFT=0, REGRESSION=0, ok=205. A41-14 rejects:E1103. Audit phases=61 gaps=751 alta=152 rc_mapped=184; the new gap maps to RC-20."
  - cmd: "python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: "pass"
    note: "All parser checks passed; banners/index/roadmap agree; 1030 asserted, 73 check-only, 0 pending. Revisions manually checked (12/8/18/18)."
  - cmd: "git diff --check"
    result: "pass"
    note: "Exit 0; no whitespace errors. Git warns about checkout LF/CRLF conversion only."
metrics_exceeded:
  - rule_id: "ENG-3.3 / ENG-3.4"
    value: "retention_params is 150 lines, with nested sink/target traversal; new function, no prior baseline"
    justification: "One monotone summary solver, isolated in queries/retention.rs; reviewed via positive/negative tests. Splitting shared solver state solely for a metric would obscure the transfer."
  - rule_id: "ENG-3.5"
    value: "view_roots::transfer has 10 parameters (previously 9)"
    justification: "The existing explicit state transfer now also receives its MIR body to resolve closure targets; no artificial state wrapper introduced."
open_risks:
  - "A41-15: pre-existing collection-stored view loans remain untracked; deterministic compile-only probe added. No claim of complete memory safety."
  - "Unknown targets and unmodelled raw effects remain conservative and can reject valid no-GC programs."
  - "An independent auxiliary review was blocked by an automated content filter; local review and executable regressions used."
```

The first complete workspace run had 2264/2266 passing: the benchmark write-view binding and three sidecar outputs affected by CRLF checkout failed. The benchmark caller is corrected; those fixture sources are restored to their committed LF line endings, with no expected-output or assertion changes.

A library factory with a deterministic drop and no borrowed components is a fresh owner even if its capacity argument is read-only. The isolated Array capacity/slice_mut regression and the existing benchmark test both pass after this correction.

The removed `named_owner_view_e2005.tn` asserted the old blanket refusal. Phase 20 rev 12 / P54.2.1.5b replace that rule with non-retention proof, so it is superseded by `named_owner_view_call.tn` with executed output `9`. Unknown and retaining callees still have negative E2005 coverage; no existing output assertions were relaxed.

Final gate evidence is in ignored `reports/borrow-safety/release-*.log` with exit-code sidecars. All final commands above exited 0. Linux/macOS execution and an independent auxiliary review were not performed. Work remains uncommitted on `codex/borrow-safety-no-gc`; the original checkout was not edited by this implementation.

## ECS performance comparison (2026-11-25)

Compared exact HEAD `5f539913` with the uncommitted I1/I2 branch, using the same isolated copy of `projects/ecs-tn/src`. Windows x86_64, LLVM/clang 22.1.0, `tn build -O2 --backend llvm`, normal collecting runtime. Both compilers use the same Cargo dev profile. The original ECS project was not edited.

Two untimed runtime warmups and 31 measured runs per version/case, randomized base/branch order within each pair. Runtime numbers are medians of the program's `work_us` (setup and process startup excluded). Compilation numbers are medians of five alternating warm `tn build` commands. Normal compiler artifact caching remains enabled, so these do not isolate clean LLVM optimization/link cost. Runtime measurement started only after all compilation finished.

Compatibility adaptations applied equally to both copies: replace a duplicate raw `tn_alloc_count` declaration with the public `core.mem.alloc_count`; in the PVP case replace the duplicate raw black-box declaration with `mem.black_box(address_of(w))`, preserving an opaque barrier each iteration. No workload/entity/iteration counts changed.

| Caso | Base trabalho ms | I1/I2 trabalho ms | Variacao | Base build ms | I1/I2 build ms | Alocacoes no trabalho |
|---|---:|---:|---:|---:|---:|---:|
| Insercao | 17.506 | 17.560 | +0.3% | 788.3 | 849.4 | 1050 |
| Mutacao copy | 15.162 | 15.035 | -0.8% | 858.4 | 897.5 | 18 |
| Mutacao place | 13.689 | 13.676 | -0.1% | 825.6 | 875.3 | 18 |
| Plano | 17.632 | 17.141 | -2.8% | 856.5 | 916.9 | 900 |
| Query Position | 3.604 | 3.535 | -1.9% | 811.7 | 848.7 | 0 |
| Query Position/Velocity | 13.360 | 13.202 | -1.2% | 859.4 | 921.1 | 18 |
| Query Position/Velocity/Player | 4.016 | 4.079 | +1.6% | 803.5 | 828.8 | 0 |
| Transform copy | 9.898 | 9.895 | -0.0% | 802.4 | 861.5 | 0 |
| Transform place | 2.551 | 2.471 | -3.1% | 821.9 | 879.4 | 0 |

Observed runtime geometric-mean ratio is 0.9909 (-0.9%); this does not establish a runtime speedup. All nine final executable `.text` sections are byte-identical (SHA-256), and optimized assembly is identical outside debug sections. The raw IR differences in three cases are internal type numbering; assembly differences are debug records containing artifact filenames. Outputs/checksums and allocation counts match in every run. There is no measured runtime benefit attributable to I1/I2 in this ECS workload.

Compilation geometric-mean ratio is 1.0606 (+6.1%); every case increased (approximately 3.1-7.7%, or 25-62 ms in the case medians). This is the observed cost for dev-profile compilers, not a release-compiler estimate. Extra static checking buys correctness and no-GC expressiveness; it did not reduce these workloads' allocations.

Evidence: local ignored `reports/ecs-performance/results.json`, `provenance.json`, `measure.py`, build logs, emitted IR/assembly and `.text` hashes. Baseline compiler was built offline from a Git archive of the exact base, without modifying another checkout. The first harness attempt stopped on the obsolete black-box extern; only completed samples after the common compatibility adaptation enter the result.

Not measured: no-GC execution, peak memory, GC pauses, Linux/macOS, or optimized Rust compiler builds. Small 2-18 ms workloads remain sensitive to scheduling/frequency noise; no confidence claim is made for the small runtime deltas. No compiler/runtime/library source was changed for this measurement.

## ECS GC / no-GC and I0 experiment (2026-11-25)

User-authorized measurement only: I3/I4 and A41-15 remain unchanged. The existing sparse-set ECS already compiled under `--no-gc`; no compiler or runtime fix was needed. Added a repeatable harness, an allocation-pressure workload and separate runtime-copy diagnostics.

```yaml
spec_ref: "Phase 20 rev 12, section 13; Phase 18 allocation domains; Phase 41/54 owner/view contract (frozen, unchanged)"
files_changed:
  - path: "scripts/bench_ecs_memory.py"
    why: "Build identical ECS sources in GC/no-GC modes; alternate timing samples, validate results and reconcile memory domains."
  - path: "tools/benchmarks/ecs_memory/churn.tn"
    why: "Create/use/drop 80 worlds of 50000 entities; fixed output checksum and deterministic drop checks."
  - path: "tools/benchmarks/ecs_memory/peak.c, diagnostics.h, diagnostics_tail.h, README.md"
    why: "Observe OS peaks after timed work and separately instrument a generated runtime copy; document single-mutator limits."
invariants_preserved:
  - "Production compiler/runtime/library sources and normative rules unchanged by this experiment."
  - "Same ECS source bytes, entity counts, systems and outputs in both modes; original local project unchanged."
  - "Headline times use stock runtimes; observer times are reported separately."
  - "Managed sweep frees, system-owner frees and region allocations are separate domains."
spec_gaps_found: []
tests_added:
  - "Ten workloads compiled and executed in both modes; 21 measured pairs plus 2 warmups each."
  - "Churn golden output: ecs_churn worlds=80 entities=4000000 checksum=80."
  - "63 diagnostic runs: 3 per case/mode plus 3 pinned-threshold churn runs."
  - "Negative control removes the actual default owner release in a generated runtime only: 1050 system allocations, 920 frees, validator rejects despite correct semantic output."
commands_run:
  - cmd: "python scripts/bench_ecs_memory.py --self-test; python -m py_compile scripts/bench_ecs_memory.py"
    result: "pass"
    note: "Parser checks and invalid memory-domain evidence are rejected; Python syntax checked."
  - cmd: "python scripts/bench_ecs_memory.py --project reports/ecs-performance/project --tn reports/ecs-performance/branch-tn.exe --cargo-target target/final-gates --repeat 21 --diag-repeat 3"
    result: "pass"
    note: "DONE: all outputs, no-GC releases and separate memory domains verified. New reconciliation checks and negative control also re-executed against the captured data."
  - cmd: "clang -Wall -Wextra -Werror -c tools/benchmarks/ecs_memory/peak.c -o reports/ecs-memory/peak-checked.obj"
    result: "pass"
    note: "Both complete generated diagnostic runtime variants also compiled and ran."
  - cmd: "git diff --check"
    result: "pass"
    note: "This experiment changes benchmark tooling only; the previously passed compiler gates were not repeated."
metrics_exceeded:
  - rule_id: "ENG-3.1 / ENG-3.4"
    value: "New main runner: 101 lines and more than 10 decisions across build, sample and diagnostic phases."
    justification: "One sequential CLI experiment; parsers, source preparation, instrumentation, runtime extraction and negative control already have separate functions. No earlier baseline."
open_risks:
  - "Windows and one mutator only. Owner-block balance does not account for direct libc process/collector metadata allocations."
  - "Observer counters perturb allocation paths and stack roots. Diagnostic collection times cannot be subtracted from stock throughput deltas."
  - "Pointer-free ECS buffers do not represent pointer-rich graphs or prove the exclusivity I3 would require; A41-15 remains open."
```

Both modes use `-O2 --backend llvm`, the same compiler executable, two warmups and 21 randomized pairs per case. Runtime setup is excluded where the original workload reports it separately. Churn includes construction, movement and all per-cycle drops. No builds or observed-runtime runs overlap headline timing. Peak RSS and peak process commit are Windows process peaks read after the timed work. The raw samples and runtime/source hashes are in ignored `reports/ecs-memory/results.json`.

| Workload | GC work median ms | no-GC work median ms | Delta | GC peak RSS MiB | no-GC peak RSS MiB |
|---|---:|---:|---:|---:|---:|
| churn | 177.330 | 130.087 | -26.6% | 14.46 | 8.04 |
| insert | 18.859 | 16.315 | -13.5% | 26.06 | 9.64 |
| mutate_copy | 15.632 | 15.308 | -2.1% | 12.58 | 10.46 |
| mutate_place | 13.904 | 13.905 | +0.0% | 12.58 | 10.47 |
| plan | 18.036 | 16.517 | -8.4% | 17.77 | 10.50 |
| query_position | 3.587 | 3.585 | -0.1% | 11.59 | 9.57 |
| query_pv | 13.990 | 13.651 | -2.4% | 12.58 | 10.47 |
| query_pvp | 4.356 | 4.276 | -1.8% | 11.59 | 9.68 |
| transform_copy | 10.271 | 10.594 | +3.1% | 11.59 | 9.57 |
| transform_place | 2.552 | 2.595 | +1.7% | 11.58 | 9.56 |

Churn is the strongest result: 177.330 -> 130.087 ms (-26.6% work time, about 1.36x throughput); peak RSS 14.46 -> 8.04 MiB, peak process commit 10.85 -> 4.53 MiB. Paired bootstrap resampling of these 21 observations puts the median-time delta between -27.65% and -24.78% (95% resampling interval, not a guarantee across sessions/machines). Pure cached hot loops differ much less; transform-copy/place are slightly slower in this run, so no universal speedup is claimed.

In each no-GC churn diagnostic run there are **17120 system-owner allocations and 17120 releases**, zero managed allocations and zero collections. The same 545267040 aggregate payload bytes are allocated in either mode; the improvement is not fewer allocations. System-owner balance is checked after TypedNative main has dropped its owners. In the collecting mode, system frees are zero while the collector sweeps its own objects; that is not classified as a leak.

The three adaptive-GC diagnostic runs each perform 124 collections. Median total synchronous collection time is 24.881 ms; the largest individual collection observed is 0.506 ms. This is approximately 14.5% of the observed-runtime churn work time, not a partition of the stock 177.330 ms. At exit, swept bytes plus remaining managed bytes reconcile exactly with total managed allocations; remaining objects are not automatically labeled leaks.

Of 545267040 managed payload bytes allocated in churn, 545220480 (99.99146%) use the atomic/no-payload-tracing path. Precise pointer-payload trace spans are zero; cumulative conservative object payload spans are only 47701 bytes, and total conservative scan spans including stack/roots are 483301 bytes. Atomic payload visit spans are 561909248 bytes but their trace callback is a no-op: these bytes must not be misreported as scanned payload. Collection costs also include object indexing, root lookup, mark bookkeeping and sweeping; this probe does not split their CPU time further.

The separate pinned `TN_GC_THRESHOLD=8388608` profile records 158 collections and 26.217 ms median total collection time (largest observed 0.513 ms). Those are diagnostic observations, not a stock-runtime throughput comparison or a recommendation to pin the threshold.

**I3 conclusion:** no-GC is useful for the tested ECS allocation churn, and default runtime allocation/collector bookkeeping has measurable cost. The measurements do not establish that residual tracing of owner payloads dominates: almost every payload byte is already atomic. Switching the complete runtime to no-GC also changes allocator routing, zeroing, headers/registration and release policy, so the 26.6% difference cannot be promised by an I3 free path. Continue to require a bounded exclusivity proof and a separate prototype before implementing I3. I4 stays research.

No production source change or new gap closure occurred here, so there was no new ledger re-verification run. The original I1/I2 gates and open A41-15 record above remain the applicable compiler evidence.

## ECS comparison with both Rust projects (2026-11-25)

Compared the existing `ecs-tn/rust/main.rs` typed port with TN GC/no-GC in all ten scenarios, and the original `Rust_Projects/ecs` / `too_real_engine` through its public API in six scenarios. These are fresh, randomized measurements with common external barriers; do not combine their absolute times with previous runs.

```yaml
spec_ref: "Phase 20 rev 12 and ECS validation project; measurement only, normative specifications unchanged"
files_changed:
  - path: "scripts/bench_ecs_rust.py"
    why: "Rebuild and compare both existing Rust implementations and both TN modes using aligned workloads."
  - path: "tools/benchmarks/ecs_memory/opaque.c, rust_support.rs, original_rust.rs, README.md"
    why: "Common non-LTO barrier, counted Rust System allocator, original-library adapter and reproduction instructions."
invariants_preserved:
  - "Original Rust/TN projects unchanged; all five original Rust src files verified byte-identical in the isolated snapshot."
  - "Same entity/component populations, iteration counts and semantic outputs; integer counts exact, float printing precision tolerated."
  - "No product compiler/runtime/library source or phase status changes."
spec_gaps_found: []
tests_added:
  - "21 measured randomized groups plus 2 warmups for 36 case/implementation combinations: 756 measured observations."
  - "Comparator self-test rejects wrong operation counts, results and labels; permits shorter TN float formatting."
commands_run:
  - cmd: "python scripts/bench_ecs_rust.py --tn-data reports/ecs-memory --tn reports/ecs-performance/branch-tn.exe --rust projects/ecs-tn/rust/main.rs --original <external-ecs-checkout> --repeat 21"
    result: "pass"
    note: "DONE: all randomized comparisons have equivalent workloads and results. 20 TN builds, typed Rust and original Rust adapter compiled; original library release build succeeded."
  - cmd: "python scripts/bench_ecs_rust.py --self-test; python -m py_compile scripts/bench_ecs_rust.py"
    result: "pass"
    note: "Result/operation-count rejection and Python syntax checked."
  - cmd: "clang -Wall -Wextra -Werror -c tools/benchmarks/ecs_memory/opaque.c -o reports/ecs-rust/opaque-checked.obj; git diff --check"
    result: "pass"
    note: "Bench tooling only; full compiler gates were not repeated."
metrics_exceeded:
  - rule_id: "ENG-3.1 / ENG-3.4"
    value: "New main runner: 94 lines, multiple build and sampling decisions; no previous baseline."
    justification: "Sequential benchmark CLI; source adaptation, validation and memory instrumentation reuse existing helpers. No generic benchmark framework added."
open_risks:
  - "Windows single-mutator measurement; library data structures, allocation growth, overflow behavior and compilers differ."
  - "Original Rust uses dynamic TypeId lookup and fresh queries each pass; it is not the same implementation as the typed port/cached TN plan."
  - "Rust realloc counters count logical replacements, not physical blocks; no cross-language leak claim from these work-interval snapshots."
```

Important corrections to the pre-existing Rust harness: its plan case ran **200** repetitions against TN's **50**; the isolated port now runs 50 (2,500,000 matches). Read-only passes now use the same external opaque C barrier on both sides. Constructed/updated worlds and materialized plans remain observable before drop. The 80 x 50,000 churn workload was added to Rust with the same movement and per-cycle destruction. Consequently, the old Rust result tables are not used as the baseline.

Rust: rustc 1.98.0, LLVM 22.1.8, `-O` (level 3), generic CPU, no LTO; a counted `System` allocator supplies relaxed-atomic accounting analogous to the TN counted runtime. TN: the I1/I2 compiler snapshot, clang 22.1.0, maximum supported `-O2`, generic CPU, stock counted GC/no-GC runtimes. Native barriers and OS peak observers are common C objects. Rust release arithmetic and TN checked arithmetic are different contracts; all tested workloads stay within their integer bounds.

| Workload | TN GC ms | TN no-GC ms | Rust typed port ms | Rust original ms | TN no-GC / Rust typed |
|---|---:|---:|---:|---:|---:|
| churn | 183.531 | 130.382 | 101.948 | 257.152 | 1.28x |
| insert | 19.062 | 14.435 | 11.635 | 18.313 | 1.24x |
| query_position | 3.227 | 3.319 | 3.111 | 56.921 | 1.07x |
| query_pv | 13.649 | 13.591 | 13.504 | 237.093 | 1.01x |
| query_pvp | 4.055 | 4.080 | 2.487 | 45.621 | 1.64x |
| plan | 17.671 | 16.924 | 10.222 | - | 1.66x |
| mutate_place | 14.294 | 14.461 | 13.093 | 803.553 | 1.10x |
| mutate_copy | 15.853 | 15.870 | 11.305 | - | 1.40x |
| transform_place | 2.674 | 2.569 | 2.524 | - | 1.02x |
| transform_copy | 9.885 | 9.853 | 2.535 | - | 3.89x |

The typed Rust port is the primary language/library comparison. TN no-GC takes about 28% more work time for churn, 24% more for insertion, 66% more for plans and 10% more for place mutation. Cached PV reads differ by less than 1%, and transform-place by about 2%. Transform-copy takes **3.89x** the typed Rust time even with zero work-interval allocations in TN; it is a stronger target for lowering/codegen investigation than attributing every gap to GC. This is an observed hotspot, not a diagnosis of its exact instruction-level cause.

Churn peak RSS medians are TN GC 14.47 MiB, TN no-GC 8.06 MiB, Rust typed 8.91 MiB and Rust original 8.61 MiB. These are OS process peaks, including runtime/code overhead, not just ECS buffers. TN no-GC churn reports 17,120 work-interval allocation/release calls; the counted typed Rust port reports 15,840 logical allocation/release calls. Rust realloc can grow in place, while the TN allocator currently has different growth/remap behavior; call counts are not an equality test of physical allocation traffic.

The original Rust library uses `TypeId`/hash lookup, type-erased component storage, initial vector capacity 8192, and query construction/lookup on every pass. The port/TN use static component storage and cached PV dense-index pairs. The original's slower query and mutation results measure that architecture and API usage, not a universal Rust-versus-TN ranking. Its adapter includes the same Transform population as TN. Cached-plan/copy/transform rows are omitted for the original rather than substituting a different operation.

The isolated original manifest drops the Criterion dependency because the measured library does not use it, and adds an independent Cargo workspace. Initial offline builds encountered missing registry packages/cache permissions; required library dependencies were fetched successfully, then the release library built offline. No Rust source was patched to make it faster. Raw versions, samples, source hashes, pilot outputs and source-verification list: ignored `reports/ecs-rust/results.json` and adjacent files.

This comparison reinforces the earlier I3 boundary: disabling GC helps construction/churn, while substantial gaps remain in allocation-free loops such as transform-copy and in plan construction. It does not establish an I3 exclusivity proof or predict that one owned-free optimization will match the complete no-GC mode. No new ledger re-verification was triggered because no production compiler/runtime/library source changed.

## Optimization opportunities: measured probes and I3/I4 (2026-11-25)

```yaml
spec_ref: "Phase 15 rev 5; Phase 18 rev 11; Phase 34 rev 8; Phase 50 rev 108 (frozen; no normative edits)"
files_changed:
  - path: "docs/status/borrow-safety-i1-i2-delivery.md"
    why: "Record measured optimization opportunities, negative hypotheses, and bounded I3/I4 gates."
  - path: "reports/ecs-opportunities/ (ignored, local experiment artifacts)"
    why: "Isolated source/IR/runtime copies, raw samples, phase timings and full-value checks."
invariants_preserved:
  - "Production compiler/runtime/library and original ECS projects unchanged by this analysis."
  - "Headline comparisons retain safety checks, strict arithmetic and complete workload sizes."
  - "Drop timing, class sharing, public ABI and no-GC diagnostics unchanged."
spec_gaps_found:
  - description: "P18.13.3 zero-filled/headerless system-block wording differs from the current common system implementation and separate allocate_zeroed surface."
    marker: "SPEC-GAP: initialization/system-block representation wording (section 6 below)"
    resolution_chosen: "Report the conflict; do not invent semantics, remove zeroing or edit the frozen rules. No new ledger closure or executable language gap classification."
tests_added:
  - "Six full-matrix O0/O2 checks plus a wrong-field negative control that the old diagonal checksum misses."
  - "Allocation-size histogram confirms exactly 80 x 528 and 80 x 40 managed bytes-sized records after explicit system routing."
commands_run:
  - cmd: "python reports/ecs-opportunities/codegen_probe.py"
    result: "pass"
    note: "6 retained variants x 21 runs; forced inlining/SLP/noalias did not close the large gap."
  - cmd: "python reports/ecs-opportunities/library_probe.py"
    result: "pass"
    note: "14 retained variants x 21 runs, equal semantic outputs."
  - cmd: "python reports/ecs-opportunities/gc_probe.py"
    result: "pass"
    note: "5 stock variants x 21 runs; 9 separate phase-observed runs with reconciled memory domains."
  - cmd: "Slice-copy paired probe; full-matrix and size-histogram probes"
    result: "pass"
    note: "3 source variants x 21 runs; 6 positive matrix checks and the intended negative control verified."
  - cmd: "git diff --check"
    result: "pass"
    note: "Report and ignored probes only; no compiler gates repeated."
metrics_exceeded: []
open_risks:
  - "Pointer-free payload does not establish owner exclusivity; A41-15 can hide a view of a pointer-free owner in another container."
  - "Diagnostic timings perturb collection/root snapshots; do not subtract them from stock throughput as an exact decomposition."
  - "Capacity hints assume known component populations here; reserve policy and OOM behavior must stay explicit for general sparse queries."
  - "I4 is a proposed research boundary, not an approved normative specification or delivered optimization."
```

These are isolated experiments and recommendations, not implemented compiler/runtime features or new normative rules. Evidence lives under ignored `reports/ecs-opportunities/`. Every throughput probe uses the stock runtime, `-O2`, the same generic CPU and common external optimization barriers. Each variant has 21 measured executions after two warmups; order is randomized within a comparison. Diagnostic runtime copies run separately. Values below compare variants within their own batch; percentages are not additive.

### 1. Highest-return opportunities already supported by the language

| Experiment | Baseline ms | Candidate ms | Observed reduction | Scope |
|---|---:|---:|---:|---|
| Transform value-copy through one mutable Slice | 10.062 | 2.496 | 75.2% | No-GC, same value-copy updates; no raw unchecked accesses |
| Pre-reserve query pairs | 16.454 | 6.350 | 61.4% | 50 complete plans, unchanged query walk |
| Pre-reserve world component buffers | 16.136 | 8.980 | 44.3% | No-GC insertion, same 5 x 100k world construction |
| World + query reservation, churn with GC | 179.659 | 87.973 | 51.0% | Same 80 x 50k create/update/drop cycles |
| World + query reservation, churn without GC | 129.803 | 81.206 | 37.4% | Same cycles, with deterministic owner release |

**Reservation is the first allocation optimization to ship in the ECS library.** World construction knows entity/component counts in this fixture; it can request capacities before insertion. Query planning knows that all velocities in this workload have positions, so two indexes per velocity is exact. The world reservation reduces insertion allocation calls from 1,050 to 70; query reservation reduces plan calls from 900 to 100. Together, churn drops from 17,120 to 1,280 allocation calls. The diagnostic managed payload traffic falls from 545,267,040 to 208,045,440 bytes, a 61.8% reduction.

This is an allocation-policy improvement available to Rust as well; the optimized TN variant must not be advertised as beating the previous unreserved Rust port on equal policies. An ECS library can expose capacity hints/explicit capacity constructors and allocator parameters without compiler-owned ECS concepts. For arbitrary sparse/disjoint queries, preallocating an upper bound can overallocate and change OOM behavior. Do not blindly hardcode this fixture's `2 * vlen` into every query; make it an explicit hint or use a bounded/fallible reservation policy, with overflow handled.

### 2. Transform-copy: the problem is the access shape, not a missing inline switch

The hot baseline loop already contains no successful-path accessor calls after LLVM optimization; the only remaining call is the cold bounds-failure path. Forcing six accessor functions to `alwaysinline`, also forcing the system function into main, or enabling SLP in the experiment did not close the approximately 4x gap. Their observed times remained about 10.2-10.6 ms. An experimental `noalias` on the root parameter still left the same register-heavy loop and 216-byte frame; it is not a justified new compiler annotation policy.

The baseline `read_at(i) -> read Transform?`, match, modify and `write_at` shape leaves a wide optional aggregate and a full component load/store in the optimized loop. Assembly has 35 scalar-float move instructions in the function and a 216-byte stack frame, with spills and nonvolatile XMM saves. Capturing `let write data = w.transforms.dense.slice_mut()` once, then keeping `let t = data[i]; let m = t.m; ...; data[i] = Transform(m)` preserves the value-copy source style but lets LLVM reduce the work: 9 scalar-float moves, no stack-frame allocation and no calls in the hot function. The instruction-like line count falls from 93 to 22. This is evidence that a 64-byte value type does not inherently require the slower loop.

The source-level Slice variant takes 2.496 ms; a direct place variant in that same batch takes 2.774 ms, versus 10.062 ms baseline. All 16 fields of every one of the 12,500 matrices were checked against their expected values at both `-O0` and `-O2`. A negative control changes an otherwise untouched matrix field: the old diagonal checksum remains 402, but the complete check reports false. Thus the speedup is not validated only by a weak checksum.

**Compiler opportunity:** preserve a stable base/length and expose only the payload needed by an immediately dominated successful access, avoiding eager wide optional materialization and redundant unchanged-field stores. First investigate MIR/LLVM lowering of immediate `get`/match/update loops and aggregate scalar replacement; do not add blanket inline/noalias flags or silently convert Copy snapshots into borrowed references. `let x = get(i); mutate_owner(); use(x)` must keep its specified snapshot/loan behavior, and general error/bounds cases still need their diagnostics/traps. The Slice API is an immediately usable ergonomic path while a general lowering optimization is proven.

### 3. Where GC time actually goes

The separate phase-instrumented runtime gives these medians for churn:

| Diagnostic GC profile | Collections | Index ms | Mark/root traversal ms | Sweep/release ms | Total synchronous collection ms |
|---|---:|---:|---:|---:|---:|
| Default allocation/growth | 124 | 1.458 | 0.627 | 23.269 | 25.413 |
| Reserved world + plan | 80 | 0.171 | 0.230 | 8.266 | 8.672 |
| Explicit SystemAllocator, GC runtime still enabled | 0 | 0 | 0 | 0 | 0 |

Sweep here includes traversing/unmarking live headers and releasing dead blocks, not only libc `free`. Timers perturb the runtime and stack-root snapshot, so these diagnostic times must not be subtracted from stock timings as an exact CPU decomposition. Nevertheless, they distinguish the hypothesis: payload tracing is not the dominant observed collector cost in this pointer-free ECS. Earlier atomic-byte results remain valid; root/mark work is small while reclamation/bookkeeping is substantial.

### 4. I3: valuable in a bounded form; a general implicit free remains unsafe

The existing allocator capability already permits an informative I3-shaped experiment. In the all-scalar/fixed-array ECS fixture, configure the program's default allocator to an explicit `SystemAllocator`, while retaining the normal GC runtime and all compiler checks. This does not modify `tn_dealloc` or the collector list, introduce reference counting, or change drop timing.

Fresh stock-runtime medians in this comparison:

| Churn configuration | Work ms | Peak RSS MiB |
|---|---:|---:|
| GC, default allocator | 176.878 | 14.45 |
| GC runtime, explicit SystemAllocator | 127.989 | 8.19 |
| --no-gc | 125.496 | 7.89 |
| GC, reserved world + plan | 85.535 | 12.01 |
| --no-gc, reserved world + plan | 77.603 | 6.85 |

The explicit system allocator removes about 27.6% of the default-GC churn time and comes within about 2% of this no-GC result. Its diagnostic runs show 16,960 system allocations and 16,960 system frees, with only 160 managed allocations totaling 45,440 bytes, and no threshold-triggered collection in these 80 cycles. This is a useful measured path for an ECS whose buffers contain no GC references. In a larger mixed application, prefer a library-scoped allocator capability that outlives its owners; a program-wide system default is not a blanket recommendation for arbitrary GC-containing containers.

**Updated recommendation:** prioritize explicit owned allocator routing and capacity management before building a general external-owned-block tracing registry. A first automatic I3 slice could target a narrowly proven, deterministic owner with pointer-free payload and fully accounted-for aliases. Pointer-free payload removes the need to scan that payload; it does **not** prove exclusivity or valid borrow lifetimes.

In particular, A41-15 can lose a view of an `Array<i64>` when that view is stored elsewhere in `Array<Slice<i64>>`. Excluding view-containing *owners* from I3 would not protect that original pointer-free owner. Therefore `T.PointerFree` plus `NeedsDrop` alone must never authorize implicit early physical release. Fix/model the relevant collection-stored loans, indirect effects and raw-address escapes first, or conservatively keep the old route where the proof is unavailable. An invalid borrow still needs rejection; GC fallback must not hide it.

For owners that contain GC-managed references, the full I3 design additionally needs a trace descriptor for the initialized live prefix, registration/publication before collection, correct updates across resize/remap/move, and unregister/free synchronization with stop-the-world collection. Those paths need mixed-graph and concurrent tests. Only such pointer-bearing external blocks require that registry; primitive pointer-free buffers should not pay for it.

### 5. I4: make the research question concrete and measure its ceiling

The available material treats I4 as research, not an executable specification. I would first narrow it to **caller-owned return storage / allocation elimination for movable owned records whose own address does not escape**, keeping existing internal value semantics and destructor points. The new experiment identifies a bounded case: after routing all ECS buffers through SystemAllocator, the only managed allocations are exactly 80 blocks of 528 bytes and 80 blocks of 40 bytes. The IR locates them in `build_world` (World record) and `query_pv` (the local owning Array record). A diagnostic size histogram confirms both counts, with zero other managed sizes. These are candidates for caller-result slots or stack temporaries whose fields are moved out, not a reason to introduce automatic RC.

Their total is only 45,440 bytes versus more than 545 MB of original allocation traffic. Removing them is worth a focused prototype, particularly for factory-heavy code, but there is no demonstrated large ECS speedup from I4 yet. Before generalizing: prove that the record address does not escape (including raw/interprocedural paths), preserve component loans, handle field moves/drop flags and indirect/recursive calls conservatively, and keep user Drop at the same observable program points. Internal return-slot optimizations must preserve public ABI thunks and pinned/non-movable constraints. The Phase 15/16 allocation rules must be reconciled through the spec-change workflow before changing their normative decision procedure.

A region per iteration, an arena, or world/query storage reuse can be later experiments when lifetimes and no-escape are proven. Reuse changes the create/destroy workload and cannot be benchmarked as if it were the same operation. Arenas can also retain every old growth buffer until reset; reserve first, and never reset before required resource drops. Acyclic type graphs do not prove unique ownership or absence of aliases. Automatic RC, changing class-sharing policy, and advancing Drop remain outside this approved plan.

### 6. Other candidates, with no claimed speedup yet

- `tn_system_resize` currently always refuses, and `tn_system_realloc` allocates/copies/frees. A native in-place growth/remap path could reduce copying for growable worlds of unknown size, especially under no-GC. Preserve the stored malloc base, payload alignment, old block on failure, layout provenance and non-trivial move glue; do not simply pass the aligned payload pointer to libc realloc. Benchmark it after reservation and cover growth/shrink/OOM/alignment before recommending a backend implementation.
- Consider avoiding redundant initialization only on explicitly untraced buffers whose live elements are definitely initialized before use. Never remove zeroing generally from pointer-bearing GC objects. This is an unmeasured candidate with a contract issue to settle first, not a ready patch.

**SPEC-GAP: initialization/system-block representation wording.** Phase 18 section 5.2 says zeroing is optional with generated initialization; section 13.3 promises zero-filled, headerless system blocks in no-GC mode. The current common system implementation stores a malloc-base header and returns uninitialized malloc storage, while Phase 50 section 5.11 separately provides `allocate_zeroed`. These texts/implementation must be reconciled before relying on or changing that contract. No rule was invented or edited, and no new gap closure is claimed by this analysis.

### Recommended execution order

1. Improve the ECS library with explicit capacity/allocator choices and use the single-Slice/place access shape in hot updates. These paths are already expressible and measured.
2. Investigate the generic large optional/aggregate access lowering with full-value regression checks. Inlining/SLP alone were negative results, not fixes.
3. Prototype native allocator growth on supported backends, then remeasure with reservation enabled.
4. Close the alias-proof holes relevant to I3; evaluate a pointer-free, proven-owned routing slice. Keep mixed GC-reference storage behind the external-root protocol design and tests.
5. Research I4 caller-result storage on the two measured return-record sites; expand only if it removes a measured cost in real workloads.

Validation: `library_probe.py` records 14 stock variants, `codegen_probe.py` 6, `slice-copy-results.json` 3 and `gc_probe.py` 5; each has 21 retained samples. Nine phase-observed runs, the allocation-size histogram, six full-matrix O0/O2 checks and the deliberately wrong-field negative control passed their assertions. The standalone scripts, IR, assembly extracts and JSON evidence are local ignored artifacts. No production compiler/runtime/library sources changed during this analysis; no phase status changed, and the compiler gates/ledger were not rerun for report-only work.


## Implemented ECS optimization tranche — 2026-11-25

```yaml
spec_ref: "Existing Phase 18/41/50 allocation and collection APIs; Phase 29 rev 8 formatter contract (frozen). No normative rule or status classification changed in this tranche."
files_changed:
  - path: "tools/benchmarks/ecs_memory/ecs-tn/"
    why: "Version a source-only sparse-set reference with explicit capacity hints, single-Slice transform updates and native correctness/release checks."
  - path: "crates/driver/tests/ecs_capacity.rs"
    why: "Format the native checks, then execute them under GC/no-GC at O0/O2 with expected test counts."
  - path: "scripts/bench_ecs_memory.py; scripts/bench_ecs_rust.py; tools/benchmarks/ecs_memory/README.md"
    why: "Preserve a project's optimized churn input, normalize counters once, and apply common barriers to both query spellings."
  - path: "crates/driver/src/main.rs; crates/driver/tests/fmt.rs"
    why: "Keep native test functions in the formatter AST; regression verifies attributes, bodies and idempotence."
  - path: "scripts/reverify_gaps.py; docs/audit/phase-29.md; docs/status/phase-29.md; docs/ledger/; AGENTS.md"
    why: "Record and deterministically reverify formatter data-loss defect A29-06 and final evidence."
invariants_preserved:
  - "Capacity is not length; small explicit hints may grow, and default queries retain a zero hint."
  - "Transform updates retain Copy semantics and checked Slice accesses, with every field checked."
  - "No production allocator/runtime, ownership policy, ABI or Drop timing change; I3/I4 remain gated research."
  - "Original projects/ecs-tn and external Rust sources were not edited; no commit or merge."
spec_gaps_found:
  - description: "A29-06: fmt --write removed native test functions through compilation-only elision."
    marker: "docs/ledger/probes/A29-06.tn"
    resolution_chosen: "Bypass elision for Fmt, preserve compilation behavior, add red/green regression and executable fmt probe."
tests_added:
  - "Seven native cases x GC/no-GC x O0/O2 = 28 functional executions; one release case x no-GC x O0/O2 = 2 release executions."
  - "ECS integration formats its input first and asserts 7/1 executed cases, guarding against silent test deletion."
  - "Formatter regression preserves @test attribute, function/body and idempotence."
  - "Two negative controls: unreserved construction fails allocation budget; permuted matrix fields fail distinct-value checks. Both restored afterward."
commands_run:
  - cmd: "cargo fmt --all -- --check; cargo check --workspace --all-targets; cargo clippy --workspace --all-targets --all-features -- -D warnings; cargo build -p codegen-c"
    result: "pass"
    note: "All exit 0; LLVM execution backend, C backend build only."
  - cmd: "cargo nextest run --workspace --no-fail-fast"
    result: "fail"
    note: "2270 run: 2265 passed, 5 failed in sandbox, exit 100. Failures: path-case navigation, two confined junction tests, directory handles and OS file handles. Raw gate-nextest.log is retained."
  - cmd: "cargo nextest run --workspace --no-fail-fast -E <the exact five failed tests>, outside sandbox"
    result: "pass"
    note: "All 5 passed; 2265 skipped. Local scratch/TEMP, unchanged assertions. Combined runs cover all 2270 unique cases; this is not a clean single full-suite run."
  - cmd: "cargo test --workspace --doc; tn-final.exe test tests"
    result: "pass"
    note: "Doctests exit 0; directive corpus 2290 passed, 0 failed."
  - cmd: "python scripts/reverify_gaps.py --tn reports/ecs-implementation/tn-final.exe; python scripts/audit_consolidate.py"
    result: "pass"
    note: "OPEN=1 (A41-15), DRIFT=0, REGRESSION=0, ok=206; A29-06 corrected. Audit: phases=61 gaps=752 alta=153 rc_mapped=185."
  - cmd: "python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: "pass"
    note: "1030 asserted, 73 check-only, 0 pending; banners/index/roadmap agree."
metrics_exceeded: []
open_risks:
  - "Capacity hints can change memory/OOM behavior; explicit query hints are caller choices, not a general automatic upper-bound policy."
  - "A41-15 remains open and blocks a general automatic I3 free proof, including pointer-free owners with hidden aliases."
  - "I4 record-return allocation elimination has not been implemented or assigned a demonstrated gain."
  - "Measurements are Windows single-mutator ECS results; no concurrency or cross-platform allocator claim."
```

The maintained reference is `tools/benchmarks/ecs_memory/ecs-tn/`, not the ignored original project. It exposes `SparseSet.with_capacity`, `World.with_capacity` and `query_pv_with_capacity`; `query_pv()` retains its conservative default. Known fixture populations are reserved in `build_world`, and `transform_copy` obtains one mutable Slice before copying/updating/storing values. No unchecked shortcut or blanket compiler flag was introduced.

The formatter regression was observed failing before the guard change and passing afterward. ECS negative controls failed the intended named guards. Independent read-only review reported no actionable findings, including a follow-up on the formatter fix and strengthened distinct matrix markers; the reviewer did not independently rerun commands. Evidence: `reports/ecs-implementation/negative-controls.json`, `gate-*.log`, and formatter red/green logs. The full nextest failure and host recheck remain separate records.


### Final paired implementation measurements

This supersedes exploratory implementation timing collected while negative-control builds were running. The final round started only after all build/test gates and host rechecks finished. Both versions use common opaque barriers, the same workloads and generic CPU target at LLVM O2. Two warmups precede 21 retained executions of each of four variants per case, randomized within each case: **840 measured executions**, 10 cases. Every output was compared; no-GC churn allocations and releases matched in every run. The compiler SHA-256 matches the final verified binary. Timing and allocation counters are stock-runtime results, not the separate phase-instrumented runtime.

| Case | Baseline GC ms | Optimized GC ms | Baseline no-GC ms | Optimized no-GC ms |
|---|---:|---:|---:|---:|
| churn | 180.836 | 87.050 | 128.831 | 77.633 |
| insert | 18.471 | 8.790 | 14.198 | 8.460 |
| query_position | 3.137 | 3.217 | 3.198 | 3.199 |
| query_pv | 13.277 | 13.076 | 13.191 | 13.028 |
| query_pvp | 3.971 | 3.974 | 3.818 | 3.836 |
| plan | 16.464 | 9.276 | 17.513 | 5.836 |
| mutate_place | 15.480 | 14.919 | 14.754 | 14.560 |
| mutate_copy | 16.314 | 16.043 | 15.831 | 16.099 |
| transform_place | 2.563 | 2.489 | 2.443 | 2.485 |
| transform_copy | 10.604 | 2.404 | 10.293 | 2.565 |

Churn improves **51.9% with GC** and **39.7% without GC**. Its allocation count falls **17,120 → 1,280**, with median peak RSS **14.48 → 12.01 MiB (GC)** and **8.06 → 6.86 MiB (no-GC)**. Insertion allocation calls fall **1,050 → 70**; plan calls **900 → 100**. No-GC insertion improves 40.4%, planning 66.7%, and transform-copy 75.1%. Query walks and unaffected update loops stay close to baseline; small changes there are not claimed as optimizations.

The optimized TN fixture and the earlier Rust baselines have different reservation policies. The Rust comparison already recorded above remains useful for understanding algorithm and access-shape differences, but these fresh TN numbers must not be presented as a new equal-policy Rust win. Rust capacity/Slice-equivalent optimization and a fresh matched-policy language comparison are not part of this tranche.

I3/I4 conclusion remains unchanged: first take these existing-language gains. General automatic physical release is blocked by incomplete alias proofs (A41-15); mixed GC-reference storage additionally needs its external-root protocol. I4 return-slot elimination remains an experiment on the two identified small records, without a shipped implementation or assigned performance gain.

Final checks: `git diff --check` exit 0; status checker agrees. Evidence: `reports/ecs-implementation/performance-final.json` (840 retained samples, summaries, compiler hash), `performance-final.log`, and `negative-controls.json`. Raw reports are ignored local artifacts; the fixture, harnesses, regression tests and this delivery record are versionable. No commit was created.
