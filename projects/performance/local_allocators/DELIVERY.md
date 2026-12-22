# Completed allocator comparison and validation record

2026-11-26. **Completed; all files frozen after final response.** Three separately
authorized studies are distinguished in RESULTS.md: rejected initial policy,
preliminary32-KiB threshold study, and accepted-policy final matrix. No extra
trials were run. No compiler/runtime/specification edits, commit or merge.

Accepted production pin3a7f6206 is frozen. The standard final matrix completed
under **target/threshold-final/** with14 binaries,70 positive boundary cases,
14 rejected sum-preserving mutation controls and21 full counted runs passing.
The separately cleared final run added960 stock timing observations and21
post-timing counters. All counted no-GC lifecycles balance; pre/post counters
match exactly. Final1072 positive executions audited794262184 fields, including
760217600 outside timing intervals. All41 input hashes, exact source/pin
identities, logs/oracles,15 ABBA groups and medians/ratios validate. Parent reported
accepted-pin nextest2305/2305, corpus2297/0 and all other gates green before clearance.
Existing run.py/prepare.py/TN sources and both earlier evidence directories are
byte-preserved. No further work or experiments remain in this benchmark scope.

Final growth A/B at N32/512/4096 is0.972/1.113/1.613. Exact no-growth controls
are0.849/0.956/0.998. Only N4096 growth favored candidate in every block,
range1.409–1.902. N4096 fixed/warm medians are1.122/1.256; their blocks still
cross one. Cold arena has no reliable gain; small local-policy results include
losses. Browser/system/other-checkout activity may remain; no idle-host claim.

Initial-policy validated evidence: **target/final3/**. All 14 generic O2 no-GC binaries
built. **70 positive boundary executions**, **14 sum-preserving negative controls**,
and **21 full counted executions** passed, with **17,414,824 audited fields** in
the preparation executions. The later cleared run added 960 stock timings and
21 clock-disabled counter runs: total1072 positive executions, 794262184 audited
fields, plus14 negative controls. No-GC lifecycle counts balance in every counted
run; pre/post full counter matrices match exactly. All measured files are retained.

At N=4096 over 128 frames (logical TN events, not OS calls):

| Policy | Frame alloc/free events | Whole owner lifecycle alloc/free | Used payload | Retained after reset |
|---|---:|---:|---:|---:|
| Baseline System growth | 1536/1536 | 1536/1536 | n/a | n/a |
| Candidate System growth | 1536/1536 | 1536/1536 | n/a | n/a |
| Baseline System exact | 256/256 | 256/256 | n/a | n/a |
| Candidate System exact | 256/256 | 256/256 | n/a | n/a |
| Candidate fixed exact | 0/0 | 0/0 | 131072 | 131136 |
| Candidate arena cold | 128/128 | 128/128 | 131072 | 0 |
| Candidate arena warm | 0/0 | 1/1 | 131072 | 131079 |

Local live snapshots are one; zero live/used after reset is asserted separately.
The direct allocator constructors recorded zero TN allocation events here;
constructor timing is separate from frame timing. This does not establish a
general compiler return-placement guarantee. Fixed's single external malloc/free
is outside TN counts. Warm arena's one lifecycle pair is warmup chunk creation
and final Drop. System remap intentionally preserves its prior logical counter
pair; equal counts do not mean equal malloc/realloc work or equal performance.

Final compiler SHA256: `e0f66ff4ed8c3e1a6972e98efc2a569f72f89b27c1c246153ffa901b8297e530`.
Baseline SHA256: `52085ee6de1a09d441d863cf1cd730fd8c6a11dd5a8d773da8d61506646904b0`.
Both are copied into each evidence directory before build. Earlier preliminary
candidate `ffec8319f25d72731412dcd039e59215a7f4626cc3a48c19b24c94c11f9ae637`
is retained under target/preliminary2 and is excluded from final evidence.

```yaml
spec_ref: "Phase 50 rev112 section5.12, frozen; no-gc-local-allocators-plan"
files_changed:
  - path: projects/performance/local_allocators/prepare.py
    why: Generate five bounded fixtures using existing allocator public APIs
  - path: projects/performance/local_allocators/run.py
    why: Protected compiler snapshots, explicit holds, serial build/verify/ABBA/counters
  - path: projects/performance/local_allocators/counters.py
    why: Full counted matrix with clocks disabled before timing clearance
  - path: projects/performance/local_allocators/support.c
    why: External backing, monotonic clock, independent field oracle and swap control
  - path: projects/performance/local_allocators/*.tn
    why: Matched system growth/exact and candidate local allocator frame workloads
  - path: projects/performance/local_allocators/README.md
    why: Concrete design, cost/count domains, matrix, controls and launch commands
  - path: projects/performance/local_allocators/DELIVERY.md
    why: Current validation record and explicit timing hold
  - path: projects/performance/local_allocators/RESULTS.md
    why: Initial-policy medians, blocking regressions, background variability and provenance
  - path: projects/performance/local_allocators/threshold_probe.py
    why: Separately authorized preliminary System-only threshold check using unchanged harness helpers
invariants_preserved:
  - Changes confined to the assigned project directory; no compiler/runtime/spec edits
  - Plain let allocator owners, scoped Array Drop before successful reset
  - Caller-supplied fixed backing outlives all users; no fallback
  - All exact policies request the same reservation and audit every field outside timing
  - Stock timing and counted executions use distinct binaries
  - Baseline and candidate System sources are identical
  - No timing before parent clearance, no commit or merge
spec_gaps_found: []
tests_added:
  - Python closed-form oracle and strict parser self-check
  - Full-field C oracle with sum-preserving first-two-field swap rejection
  - Bounded fixture sizes, live-reset refusal, zero-live reset, retention budget
commands_run:
  - cmd: python projects/performance/local_allocators/run.py prepare
    result: pass
    note: Generated five small fixtures; no build or clock
  - cmd: python projects/performance/local_allocators/run.py self-test
    result: pass
    note: Independent checksum formula, strict parser and field-order distinction
  - cmd: python projects/performance/local_allocators/run.py build
    result: pass
    note: Expected refusal without compiler-ready, no build started
  - cmd: python projects/performance/local_allocators/run.py measure
    result: pass
    note: Expected refusal without timings-cleared, no clock started
  - cmd: preliminary build before filename fix
    result: fail
    note: E4312 rejects hyphens in generated TN module filename; corrected to underscores
  - cmd: build --compiler-ready --candidate preliminary snapshot --out target/preliminary2
    result: pass
    note: All 14 generic O2 no-GC stock/counted binaries built; not final evidence
  - cmd: build --compiler-ready --out target/final
    result: pass
    note: All 14 binaries compiled; first execution exposed literal reporting placeholders
  - cmd: verify --out target/final2
    result: fail
    note: C swap control correctly exited73; Python inspected only stdout, missing stderr diagnostic
  - cmd: build --compiler-ready --out target/final3
    result: pass
    note: Fresh build after print and stderr fixes; final parent pin and unchanged baseline
  - cmd: verify --out target/final3
    result: pass
    note: 70 positive cases and 14 C field-swap rejections; clocks disabled, hashes verified
  - cmd: counters.py --out target/final3
    result: pass
    note: 21 full 128-frame counted runs, no-GC lifecycles balanced, clocks disabled
  - cmd: measure --timings-cleared --out target/final3
    result: pass
    note: Single authorized run,960 stock samples then21 counters; initial-policy regressions block delivery
  - cmd: independent readback of manifest, samples, logs, counters and ABBA medians
    result: pass
    note: 39 hashes,960 samples,15 pair/size groups; raw logs and oracles agree, pre/post counters identical
  - cmd: threshold_probe.py build --compiler-ready --candidate reports/no-gc-allocators/tn-threshold.exe --out target/threshold-preliminary
    result: pass
    note: Eight System binaries,40 positive checks,eight negative controls; measured original source identities unchanged
  - cmd: threshold_probe.py measure --timings-cleared --out target/threshold-preliminary
    result: pass
    note: One preliminary640-sample run,10 pair/size groups,505413632 timed field checks; final matrix pending
  - cmd: run.py build --compiler-ready --candidate reports/no-gc-allocators/tn-threshold.exe --out target/threshold-final
    result: pass
    note: Fresh standard14-binary matrix on accepted frozen pin3a7f6206, unchanged measured sources
  - cmd: run.py verify --out target/threshold-final; counters.py --out target/threshold-final
    result: pass
    note: 70 positive cases,14 negative controls,21 counted runs, clocks disabled and lifecycle balance
  - cmd: run.py measure --timings-cleared --out target/threshold-final
    result: pass
    note: One authorized final960-sample matrix,16 ABBA blocks/32 per arm,then21 separate counters
  - cmd: independent final raw-data readback and manifest validation
    result: pass
    note: 41 hashes,960 logs/checksums,15 ABBA groups/medians;21 pre/post counter records identical; historical39/29 hashes intact
metrics_exceeded: []
open_risks:
  - Initial-policy small-growth regressions retained as historical evidence; parent accepted32-KiB replacement after preliminary checks
  - Final small growth,controls,and local-policy results vary; no universal gain or proven zero small-size overhead
  - Host background variability and unstable no-growth controls limit causal claims
  - GC matrix optional and not built in the focused no-GC run
  - Owner constructors may heap allocate; separately reported, placement unchanged
  - Counter domain is logical TN events, not OS malloc/realloc calls
  - Full compiler gates and gap ledger are parent-reported,not rerun by this worker
```

Raw failed-first-build evidence: `target/preliminary/`.
Preliminary build evidence: `target/preliminary2/`.
Earlier final-pin harness failures: `target/final/`, `target/final2/`.
Initial-policy evidence: `target/final3/` (unchanged).
Preliminary cutoff evidence: `target/threshold-preliminary/` (unchanged).
Accepted-policy final evidence: `target/threshold-final/` (manifest, build logs,
exit sidecars, generated stock/counted sources, verification records,
samples.jsonl,summary.json,counters-preclearance.json,counters.json).
RESULTS.md records artifact SHA256 values. The collector has its own source hash
alongside the verified build manifest. Measured sources and ignored generated
fixture whitespace were preserved exactly; the generator recreates those bytes.
