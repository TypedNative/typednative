# Local allocator comparison

Status: **completed and frozen**. The accepted32-KiB threshold policy's single
cleared final matrix is in `target/threshold-final/`; see [RESULTS.md](RESULTS.md).
It retains initial-policy regressions and preliminary cutoff evidence separately.
Final N4096 growth observed1.613x, fixed1.122x, warm arena1.256x; controls and block
scatter limit interpretation, with no universal or small-size gain claim and no
reliable cold-arena speedup. This directory owns all new sources and outputs;
compiler/runtime/specification changes and full compiler gates belong to parent.
Contract: `docs/plans/no-gc-local-allocators-plan.md`, Phase 50 rev112 §5.12,
and `crates/resolve/src/stdlib_scratch.tn`. Pool/mimalloc are deferred.

## Comparisons

| Pair | A | B | Purpose |
|---|---|---|---|
| growth_old_new | baseline System growth | candidate System growth | Native remap change, identical source |
| exact_old_new | baseline System exact reserve | candidate System exact reserve | No-growth control, identical source |
| fixed_exact | candidate System exact reserve | candidate fixed exact reserve | Repeated scratch frames |
| arena_cold | candidate System exact reserve | candidate arena reset(0) | Cold chunks each frame |
| arena_warm | candidate System exact reserve | candidate warmed arena reset(131136) | Bounded retained chunks |

All frames build `Array<Row>` through `with_allocator(write owner)`, using plain
`let` owners. Each Row has four distinct u64 fields and an asserted 32-byte size.
The same capacity request, push expressions, input sequence, data volume, audit,
and element Drop apply to all exact variants. `reserve(n)` uses the Array public
growth policy; it does not promise capacity exactly n. Growth alone omits reserve.
N is dynamic, at most 4096: timed N=32/512/4096, boundary N=1/31/32/513/4096.
Default 128 frames. No large TN literal, repetition, or backing array exists.

The fixed buffer is one libc malloc of 131136 bytes (4096*32+64), allocated before
constructor timing and freed after allocator Drop. There is no fallback. Its
stable writable pointer is trusted to outlive the owner and all scoped arrays;
no slice escapes. System alignment is sufficient for the four u64 fields.

Warm arena construction/reserve/fill/Drop/reset occurs before measurement. Both
arena variants use chunk_size=4096. Each measured frame ends its Array scope,
then resets the allocator; the reset is included in teardown timing. Afterwards
used/live must be zero; arena retention must fit its budget. Live snapshots must
report one block. A reset attempted while that block is live must refuse, outside
timing. Fixed reset keeps its backing; arena cold retains zero; arena warm must
retain a positive capacity no greater than 131136 bytes. Final owner Drop releases
all arena chunks. Owner constructor placement is unchanged by this experiment.

## Timing and count domains

Each frame accumulates two intervals: container creation/reserve/push, then
container Drop plus successful reset. Full-field auditing, failed-reset guards,
and stats reads sit between those intervals. This is measured construction and
teardown under an intervening read audit, not continuous application frame latency.
Clock calls and loop overhead matter for tiny frames; no overhead subtraction.
All variants use the same external monotonic clock helper. No LTO is used for
the separate C helper, so its reads prevent dead-store elimination.

Owner-constructor `ctor_ns` and `ctor_allocs` are separate from frame totals.
Named typed-state constructors may still cause compiler heap placement; this
benchmark does not implement return slots or claim zero whole-program allocations.
`total_allocs/total_frees` span owner creation, warmup, all frames and final owner
Drop, but exclude external backing allocation and reporting. Counted no-GC
executions require this lifecycle to balance. GC runs are optional: these arrays
still explicitly use System or local capabilities, not the Default GC allocator.

Stock sources replace every mem counter call with a constant function, preventing
runtime counter instrumentation. Counted binaries are separate builds. Their
clock helper returns zero; they never contribute timing samples. Runtime counts
are logical TN allocation/free events (including System remap's logical pair),
not OS malloc/realloc syscall counts. Local suballocation live counts and
used/reserved payload bytes are distinct from chunk backend counts; arena chunk
headers, System headers/alignment overhead and external fixed backing are not
included in payload stats. No runtime instrumentation is patched here.

## Independent checks and evidence

The separately compiled C audit reconstructs every field by frame/index/column,
outside intervals. Python independently checks the resulting checksum with a
closed-form sum. Each binary must reject a C-side swap of the first two fields
(exit73, field-mismatch diagnostic), which preserves the checksum. `verify` runs
both stock and counted binaries with clocks disabled before timing is possible.
`size_of<Row>()==32` protects the C oracle's stride assumption.

Baseline defaults to `reports/no-gc-allocators/tn-baseline.exe` (parent's prior
52085 pin); candidate defaults to `reports/no-gc-allocators/tn-final.exe`. Build
copies each compiler into the output directory, records its origin and SHA256,
and uses only those copies. The debug binary is allowed for preliminary builds
via an explicit argument. Final results require a fresh directory built from
the parent's final pin. A manifest hashes all TN/Python/C source, generated stock
and counted sources, compiler snapshots, helper object and executables. Hashes
are checked at build end and before/after verification and measurements. Commands,
stdout/stderr, and exit codes are retained; build logs show exact compiler errors.

Measurement is strictly serial: 16 ABBA blocks per pair/size/memory mode, 32 samples
per arm (64 per pair). Every observation is a fresh process; all 960 no-GC stock
samples finish before the 21 full-size counted runs. No simultaneous builds or
other benchmark load may overlap. The raw JSONL records every arm/block/slot;
summary reports each arm's median ns and A/B ratio. All samples are retained;
no outlier pruning. Optional GC doubles the matrix. Run the summary only after
successful full verification; interruption leaves raw evidence but no final
summary. Small boundary counted checks additionally remain in verification.json.

## Commands (from repository root)

Preparation and pure Python self-checks need no build or timing clearance:

```powershell
python projects/performance/local_allocators/run.py prepare
python projects/performance/local_allocators/run.py self-test
```

After parent compiler readiness, a preliminary snapshot is allowed:

```powershell
python projects/performance/local_allocators/run.py build --compiler-ready --candidate target/debug/tn.exe --out projects/performance/local_allocators/target/preliminary
python projects/performance/local_allocators/run.py verify --out projects/performance/local_allocators/target/preliminary
```

After parent final pin, use a fresh output directory. Add `--gc` at build time
only if the collecting-mode comparison is wanted:

```powershell
python projects/performance/local_allocators/run.py build --compiler-ready --out projects/performance/local_allocators/target/final
python projects/performance/local_allocators/run.py verify --out projects/performance/local_allocators/target/final
python projects/performance/local_allocators/counters.py --out projects/performance/local_allocators/target/final
```

**Only after the parent explicitly clears timings**, run:

```powershell
python projects/performance/local_allocators/run.py measure --timings-cleared --out projects/performance/local_allocators/target/final
```

The explicit flags record operator clearance; they cannot obtain clearance. The
harness refuses absent flags, overwritten evidence directories, changed hashes,
unverified manifests and repeated measurement into an existing samples.jsonl.
All raw evidence stays in this directory's Git-ignored target/. No commits.

Initial-policy evidence is preserved in `target/final3/`; `target/final/` and
`target/final2/` preserve earlier harness reporting failures. Use `--out
projects/performance/local_allocators/target/final3` to inspect that initial run.
Do not run measurement again there: its 960 samples are retained and complete.
The parent's revised policy requires a new compiler pin and new output directory.
`counters.py` can collect the full 128-frame counted matrix before timing
clearance, with clocks disabled. Its evidence records the verified build manifest
hash and the collector's own source hash, including when added after that build.

The added `threshold_probe.py` wraps unchanged run helpers, restricting its
builder in memory to the two System policies. Its single authorized preliminary
run used N32/512/1024/2048/4096 and the threshold pin3a7f6206, with640 stock samples.
Evidence is retained under `target/threshold-preliminary/`. Both historical
directories are complete; do not rerun them or edit their pinned harness sources.

The accepted threshold pin's standard matrix completed under
`target/threshold-final/`:14 binaries,70 positive boundary cases,14 negative
controls,960 stock observations,21 pre- and21 post-timing counter runs, with
1072 positive executions/794262184 field checks. All41 hashes verify and pre/post
counters match. Every raw output is retained. No further trial or rebuild is
needed. Sources/generated fixtures, including whitespace, remain byte-identical;
the generator recreates those exact ignored fixture bytes. Final data, historical
data and measured harness sources are frozen after this report.
