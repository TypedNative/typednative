# Owner-return stage 1 sidecar

Initial study completed; follow-up results and corrected methodology: [owner_isolation/RESULTS.md](../owner_isolation/RESULTS.md). Build/timing holds below describe the original procedure, not unfinished current work.

Scope: Phase 15 rev 8 section 5.1c and
`docs/design/owned-return-slots-research.md`. The candidate is intended to remove
the 40-byte local stdlib Array handle allocation in the direct aggregate factory,
preserving its existing value-return ABI, payload allocation and lifecycle.
This suite does not implement compiler/runtime changes or test I3 reclamation.

Baseline SHA256:
`3a7f6206914f999cc9c730c05c7fcdbe1d2c109bf389797fab8882939e79dce0`.
Candidate build and all stock timing remain held pending parent pin/clearance.

## Workload and controls

`Owner { rows: Array<Row>, tag: u64, stamp: u64 }`, with four distinct u64 fields
per 32-byte POD row. Three runtime policies share one executable:

0. `direct_factory`: fresh Array, pushes, direct `return Owner(...)`.
1. `fresh_fill`: construct a fresh caller destination each frame, then fill it.
2. `reuse_fill`: construct/reserve once, clear and refill the caller destination.

All use exact capacity, the mode's default allocator and identical row/metadata
formulas. n = 0/1/17/512/4096; GC and no-GC; generic LLVM O2 strict FP.
Setup and final destruction of reused storage are included in the lifecycle
timing total. Fresh policies include construction/fill and per-frame destruction.
Every frame's independent C audit is outside measured intervals; it checks all
four row fields, exact length and both metadata fields. A closed-form Python
checksum oracle independently checks output. A separate initial functional check
keeps two factory results live together and audits them after both calls.

Clocks are disabled by default. Stock sources contain no allocation-counter
calls. Counter executables are separate builds. Diagnostic observers redirect
generated LLVM entry calls to wrappers linked against the unchanged pinned
runtime; they report owner-route/payload-route counts and requested-size
histograms, reconciled against runtime counters. They are never timing inputs.
Release requests are not evidence of physical frees in GC mode; neither counters
nor histograms describe all mallocs, GC scans, resident memory or process leaks.

The oracle negative control swaps two unequal row fields while preserving their
sum, and must fail with exit 73 and `field mismatch`. n=0 never takes an element
address. `named_control.tn` keeps the named Owner return shape separately; it is
built but deliberately not executed or timed on this baseline because the parent
is correcting its known native named-return bug. A later candidate-only functional
run can use the retained executable after that fix is pinned.

## Commands

From repository root (all outputs stay in this sidecar):

```powershell
python projects/performance/owner_returns/run.py prepare
python projects/performance/owner_returns/run.py self-test
python projects/performance/owner_returns/run.py build
python projects/performance/owner_returns/run.py verify
```

Build refuses an existing output directory. Each build snapshots its compiler,
all sidecar sources, generated fixtures, support/observer objects, LLVM, executables
and runtime objects, with SHA256 hashes in `manifest.json`. Every later stage
checks those artifacts before and after execution. Source snapshots are immutable;
fixes require a new output directory. Build logs retain diagnostics and exit codes.
The default output is `target/baseline_v2`; `target/baseline` preserves an initial
failed instrumentation check (importing core.mem retained counter calls even
after replacing the benchmark's reads). Stock now removes that import entirely.
The v1 evidence is preserved too: all field audits ran, but a verification
assertion incorrectly equated GC release requests with the GC free counter.
The corrected v2 verifies allocation counts in both modes and release/free
agreement only in no-GC. TN fixture contents are unchanged from v1.

The no-emit clean and incremental executables use a dedicated initially empty
cache. The second build must report `incr: hit`; both executables participate in
the complete functional matrix. These are behavioral parity checks, not expected
byte-identical Windows PE files (linker timestamps may differ).

Only after the parent supplies an immutable final pin and build readiness:

```powershell
python projects/performance/owner_returns/run.py build --label candidate --tn <FINAL_PIN> --compiler-sha <FULL_SHA256> --compiler-ready --out projects/performance/owner_returns/target/candidate_v2
python projects/performance/owner_returns/run.py verify --out projects/performance/owner_returns/target/candidate_v2
```

Only after separate CPU-quiet timing clearance, run baseline/candidate stock pairs
serially in ABBA order (16 blocks, 32 samples per arm per mode/policy/n):

```powershell
python projects/performance/owner_returns/run.py measure --timings-cleared
```

Each sample audits every field of every frame and verifies its checksum. Raw logs,
`samples.jsonl` and median ratios are retained. The same sidecar source hashes are
required for both compilers. No candidate is implicitly selected from development
artifacts. Nothing in build or verify enables a clock.

## Interpretation limits

Per-frame clock calls and Drop-clock segmentation can mask a tiny owner-header
saving. Audit/cache effects occur between measured intervals even though their
execution time is excluded. n=0/1 are especially overhead-sensitive. Report count
and histogram evidence alongside time; do not infer a universal throughput gain,
payload-allocation removal, a new ABI or a named-return fix from this direct-ctor
study. The known named-return baseline failure is not a stock comparison.

Full compiler gates and compiler delivery remain the parent's responsibility.
