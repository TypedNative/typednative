# Local no-GC allocators: delivery

2026-11-26, `codex/borrow-safety-no-gc`, base `be60071d`, uncommitted.
Earlier uncommitted optimizations are preserved. No commit or merge.
Implementation, full functional validation and final paired measurements are
complete on the verified policy.

## Result and contract

1. `SystemAllocator.remap` uses native realloc on the original malloc base for
   new sizes >=32768 bytes and alignment <=pointer alignment. Smaller and
   over-aligned blocks retain allocate/copy/free. Failure preserves the old
   block; resize still refuses, and no successful remap promises the same address.
2. `alloc.scratch.FixedBufferAllocator.from_raw_parts(ptr,length)` uses supplied
   backing with no system fallback. `reset()` refuses live blocks.
3. `alloc.scratch.ArenaAllocator.new(chunk_size)` reuses system-backed chunks;
   `reset(retain_bytes)` refuses live blocks and limits retained payload capacity.
   Both expose `used`, `reserved`, `live_allocations`, implement Allocator but not
   ThreadSafeAllocator, and have move-only Drop ownership. Live Drop aborts before
   backing release; element destruction stays with typed owners.

Phase50 rev112 is CHANGELOG-first and synchronized. Scoped region syntax,
compiler-internal allocator routing, existing owner ABI and I3/I4 are unchanged.
The underlying non-owning capability remains a trusted boundary: after erasure,
the allocator address/backing must stay valid and stable until all users finish.
Array's erased handle does not propagate @thread_bound; its users must remain on
the allocator's owner thread. GC tests cover pointer-free payloads; system arena
chunks are untraced and fixed backing gains no tracing guarantee. Neither can be
relied on as the sole root of managed objects. Independent read-only review found
no further production blocker under those explicit contracts; it executed no
invalid access or concurrent misuse.

Integration corrected A27-07: MIR write-interface coercion must borrow a concrete
non-Copy implementer, and LLVM InterfaceCtor must use the actual address of an
indirect projected place. Baseline rejects E0801; native regression checks mutation
and exactly-once Drop with output42/12/12/42. Owned/return/capture interface rules
remain intact. New executable ledger probe, source audit and RC map are recorded.

## Measurements

Final compiler `3a7f6206914f999cc9c730c05c7fcdbe1d2c109bf389797fab8882939e79dce0`
(`tn-threshold.exe` and current `tn-final.exe`, same bytes); unchanged baseline
`52085ee6de1a09d441d863cf1cd730fd8c6a11dd5a8d773da8d61506646904b0`.
Protected snapshots and actual build flags are in
`projects/performance/local_allocators/target/threshold-final/`.

**960 final stock samples**,16 serial ABBA blocks (32 samples per arm/case),
generic O2/no-GC,128 frames per process. Each row is its own matched pair; the
System median from one row must not be reused as another row's denominator.

| Rows/frame | A / B | A ms | B ms | A/B |
|---:|---|---:|---:|---:|
|32|System growth: baseline / final|0.4852|0.4994|0.972x|
|32|System reserve: baseline / final|0.3850|0.4532|0.849x|
|32|Reserved System / fixed buffer|0.3565|0.4389|0.812x|
|32|Reserved System / cold arena|0.4259|0.4205|1.013x|
|32|Reserved System / warm arena|0.3764|0.3587|1.049x|
|512|System growth: baseline / final|0.7075|0.6359|1.113x|
|512|System reserve: baseline / final|0.4622|0.4835|0.956x|
|512|Reserved System / fixed buffer|0.5011|0.5029|0.996x|
|512|Reserved System / cold arena|0.5363|0.4857|1.104x|
|512|Reserved System / warm arena|0.4892|0.5216|0.938x|
|4096|System growth: baseline / final|13.7531|8.5262|1.613x|
|4096|System reserve: baseline / final|1.1856|1.1880|0.998x|
|4096|Reserved System / fixed buffer|1.2506|1.1143|1.122x|
|4096|Reserved System / cold arena|1.3443|1.2752|1.054x|
|4096|Reserved System / warm arena|1.2329|0.9816|1.256x|

At 4096 rows, growth improves1.613x with a near-neutral no-growth control0.998x.
Fixed and warm arena improve1.122x/1.256x in their separate candidate-only pairs.
Smaller cases are not uniformly faster: fixedN32 is0.812x (23.1% slower),
warmN512 is0.938x (6.6% slower); no-growthN32 control is0.849x (17.7% slower).
These short intervals show background/layout variability; no small-workload
speed guarantee or universal improvement is claimed. The source size gate and
raw-hook regression prove that small requests do not enter native realloc.
Final parent verification checked41 retained hashes, compiler identities,
identical System sources, every960 sample oracle/ABBA order, recomputed medians,
and all21 counted lifecycle balances. Raw final evidence and the complete
[benchmark results](../../projects/performance/local_allocators/RESULTS.md) are retained.

At 4096 rows x 128 frames, the independently counted policy observations are:

| Policy | Frame TN allocation/free events | Observed lifecycle allocation/free events | Retained payload capacity after reset |
|---|---:|---:|---:|
| System growth |1536/1536|1536/1536|0|
| System exact reserve |256/256|256/256|0|
| Fixed backing |0/0|0/0|131136 bytes|
| Cold arena |128/128|128/128|0|
| Warm arena |0/0|1/1|131079 bytes|

Fixed backing has one external malloc before the intervals, outside TN counters;
zero TN events do not mean zero whole-program allocations. The current System
Array constructor allocates an empty initialization block before the reserved
payload; together these account for two logical events per exact-reserve frame. The observed owner
constructor costs are separate (zero here), not a return-slot guarantee. Warm
arena's complete lifecycle includes preheating and final chunk release. Retained
capacity excludes headers/system metadata; used bytes include alignment padding.
Native remap preserves a logical allocation/free pair, so TN counters are not OS
malloc/realloc syscall counts. All counted no-GC lifecycles balance.

The matched System sources are byte-identical across baseline/candidate. All exact
policies use the same reservation and element work; capacity follows Array's
public growth policy. Construction and teardown are timed separately around a
full-field audit and summed; this is not continuous frame latency. Constructors,
fixed backing allocation, audit, stats and reporting are outside the frame
intervals. Stock sources disable counter calls; counted binaries have clocks
disabled. C/Rust and full ECS timings are not rerun by this focused suite.

Preparation passes70 functional executions,14 checksum-preserving field-mutation
controls and21 separate full128-frame counter executions:17414824 positive field
comparisons. Parent independently checked protected hashes, equal System sources,
every checksum oracle, disabled count clocks and no-GC lifecycle balance.
Generated TN fixtures remain ignored and are recreated byte-for-byte by prepare.py;
measured source whitespace was preserved rather than invalidating hashes.

## Policy selection and limits

Initial e0f66ff4 passed full2305/2297 functional gates but unconditionally using
native realloc at small alignments regressed growth: old/new0.637x atN32 and0.768x
atN512, versus2.616x atN4096. Those960 initial samples remain unchanged in final3;
its compiler is archived as tn-initial-native.exe and protected snapshots.
The material small regressions blocked delivery and were not dismissed as noise.

The cutoff's RED/GREEN test requires no native call below32KiB and checks both
32767/32768 boundaries, large grow/shrink/failure and all preserved bytes. The
separate exploratory640-sample matched trial includes N32/512/1024/2048/4096.
AtN2048/4096 it measures1.657x/1.662x; atN32 the observed median remains0.952x
(no-growth control0.986x), with wide paired-block variability. Below cutoff there
is no native realloc; small gains are not attributed to it, and residual
branch/layout/host overhead remains an explicit tradeoff, not a universal win.
The32KiB policy is supported by this local workload, not a platform-independent
optimum. Final timing begins after all parent gates; background host activity is
recorded and no fully idle-machine or statistical-significance claim is made.

## Validation evidence

The final pin passes2305/2305 workspace tests (702.727s,0skipped),2297/2297 directive
tests, all applicable gates, and current probes OPEN2/DRIFT0/REGRESSION0/ok208.
The two known open gaps remain A41-15 and A54-19. Audit reports755 gaps,155 high,
187 mapped; checker reports1035 asserted,73 documented check-only,0pending.
The manual example was actually run and prints true. See raw logs under
`reports/no-gc-allocators/`, plus structured evidence below.

Test integration corrections are retained: stdout normalizes CRLF only; unsupported
assert outside@test and direct Array indexing were replaced by a test-local check
and Slice indexing. The first8192-byte TN literal made O2 compilation excessively
slow, so its identified compiler child was stopped and the fixture uses128 bytes
with the same growth/reset/error checks; raw C still tests8193-byte backing. A
sandbox-only tn.exe replacement failure was rerun on the host without changing
assertions. Initial benchmark filename/format/stderr-control failures and audit
row/fingerprint mismatches remain in logs; final source identities and checks are
explicit. No compiler assertion or field/Drop oracle was weakened.

```yaml
spec_ref: "Phase50 rev112 section5.12 frozen; existing Phase27/41 borrowed arguments; Phase18/20 no-GC"
files_changed:
  - path: crates/runtime-c/src/lib.rs; local_allocators.c
    why: "Native remap on malloc base for invariant offsets; shared bounded scratch helpers."
  - path: crates/resolve/src/stdlib.rs; stdlib_scratch.tn
    why: "Register local move-only allocator owners, access interfaces, stats, reset and Drop."
  - path: crates/mir/src/lower.rs; crates/codegen-llvm/src/body.rs
    why: "Borrow write-interface implementers, including the actual address of projected places."
  - path: crates/runtime-c/tests/system_remap.rs; local_allocators.rs
    why: "Real-runtime RED/GREEN byte/alignment/failure/counter tests and live-Drop abort controls."
  - path: crates/driver/tests/local_allocators.rs; tests/no_gc/local_allocators.tn
    why: "Four native modes, exact layout/contents and element Drop; independent borrowed-interface regression."
  - path: tests/no_gc/scratch_move_e0801.tn; scratch_threadsafe_e0301.tn
    why: "Negative move and ThreadSafeAllocator capability checks, never executed."
  - path: docs/plans/CHANGELOG.md; phase-50-core-standard-library.md; no-gc-local-allocators-plan.md
    why: "CHANGELOG-first rev112 contract with explicit raw lifetime/thread/GC constraints."
  - path: docs/status/phase-50.md; phase-27.md; docs/plans/README.md; docs/IMPLEMENTATION_PLAN.md; manual/05-ownership-memory.md
    why: "Synchronize status and document the exact API and its limits."
  - path: docs/audit/phase-27.md; docs/ledger/closed.tsv; probes.tsv; probes/A27-07.tn; rc_map.tsv; GAPS.md; AGENTS.md
    why: "Executable guard for discovered interface bug and recorded current re-verification."
  - path: projects/performance/local_allocators/
    why: "Actual matched source benchmarks with separate stock/count timing domains and field oracles."
invariants_preserved:
  - "Original capability and exact layout; no owner ABI or compiler allocation routing change."
  - "Fixed-buffer no system fallback; per-block free does not promise byte reuse."
  - "Reset refuses live blocks without mutation; Drop aborts before releasing live storage."
  - "Element Drop remains with typed owners; new capabilities are not ThreadSafeAllocator."
  - "Native remap failure preserves old allocation; over-alignment retains copying fallback."
  - "Logical remap allocation/free counters remain balanced, distinct from OS calls."
  - "No blanket alias proof, external GC registration, region syntax, pool or alternate backend."
spec_gaps_found: []
tests_added:
  - "System remap RED/GREEN, four C modes: alignment1..256, all bytes, grow/shrink/zero, injected failure/overflow."
  - "Scratch four C modes /20 subprocess executions: alignment, exact budgets, earlier-chunk reuse, OOM rollback and eight expected live-Drop aborts."
  - "GC/noGC O0/O2 TypedNative arrays: all fields, raw state sizes32/40 on x64, reset refusal, retention and17 element Drops."
  - "Independent bare/projected non-Copy Counter: mutation and exactly-once final Drop."
  - "Move-after-use E0801 and absence of ThreadSafeAllocator E0301."
commands_run:
  - cmd: "cargo build --workspace; cargo check --workspace --all-targets"
    result: pass
    note: "build/check-threshold-final exit0; compiler pin3a7f6206; build/check-threshold-final exit0."
  - cmd: "cargo clippy --workspace --all-targets --all-features -- -D warnings; cargo fmt --all -- --check"
    result: pass
    note: "clippy/fmt-threshold-final exit0; pre-existing environment hard-link cache warnings retained."
  - cmd: "cargo test --workspace --doc; cargo build -p codegen-c"
    result: pass
    note: "doctests/codegen-c-threshold-final exit0; frozen C build only."
  - cmd: "cargo test -p driver --test local_allocators"
    result: pass
    note: "2/2, native4mode plus independent general bare/projected regression; library-green-final exit0."
  - cmd: "cargo test -p runtime-c --test system_remap; cargo test -p runtime-c --test local_allocators"
    result: pass
    note: "Separate RED/GREEN evidence: system four native executions and scratch twenty subprocess executions; worker reports retained."
  - cmd: "cargo nextest run --workspace --no-fail-fast"
    result: pass
    note: "Final3a7f6206:2305/2305 passed,0skipped in702.727s, nextest-threshold-final.exit0. Final timing starts only after this completion."
  - cmd: "reports/no-gc-allocators/tn-threshold.exe test tests"
    result: pass
    note: "2297 passed,0failed; corpus-threshold-final exit0."
  - cmd: "reverify_gaps.py --tn reports/no-gc-allocators/tn-threshold.exe"
    result: pass
    note: "Full current list including A27-07: OPEN2/DRIFT0/REGRESSION0/ok208, gaps-threshold-final.exit0."
  - cmd: "audit_consolidate.py; check_status.py --self-test; check_status.py"
    result: pass
    note: "Final audit-threshold-final exit0:755gaps/155alta/187mapped. Initial newly added row/prefix mismatch was corrected to the parser's exact40-character fingerprint; earlier exit1 logs retained. Checker1035asserted/73checkonly/0pending, synchronized."
  - cmd: "tn-final.exe run --backend llvm -O2 --no-gc reports/no-gc-allocators/manual_example.tn"
    result: pass
    note: "Actual manual example prints true, exit0."
metrics_exceeded: []
open_risks:
  - "Raw backing/capability lifetime, stable allocator address after erasure, aliases and erased-container thread confinement remain trusted obligations, not a static proof."
  - "GC tests cover pointer-free payloads; untraced arena/fixed backing must not hold the sole roots of managed objects."
  - "Windows x64 execution; no Linux/macOS execution claim for this delivery."
  - "Allocator state owner constructor placement is unchanged; no I3/I4 delivery."
  - "Microbenchmarks do not establish whole-ECS or cross-language speedups."
```
