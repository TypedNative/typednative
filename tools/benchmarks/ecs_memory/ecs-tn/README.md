# Sparse-set ECS: capacity and batch-access reference

A source-only, versionable copy of the owner's local `projects/ecs-tn` validation
project. It preserves the typed sparse-set algorithm and component populations;
it is not the unimplemented archetype ECS project in `docs/projects/`.

## Changes

- `SparseSet<T>.with_capacity(entities, components)` and
  `World.with_capacity(entities, positions, velocities, players, transforms)`
  reserve empty storage. Hints do not create elements or prevent later growth.
- `build_world(n)` knows this fixture's populations (all positions, every second
  velocity, fourth player, eighth transform) and reserves those capacities.
  Rounding the counts avoids adding `stride - 1` to a possibly large count.
- `query_pv_with_capacity(expected_matches)` reserves two indexes per expected
  match. Ordinary `query_pv()` retains a zero hint, so disjoint/sparse queries do
  not eagerly allocate their maximum possible match count. Benchmark callers
  explicitly supply the known velocity population; inaccurate small hints grow.
- `transform_copy` takes one mutable Slice before its loop and keeps the value
  copy/update/store style. It updates the same four matrix fields; bounds and
  checked arithmetic remain enabled.
- Benchmark counters use the public `core.mem` functions rather than duplicate
  raw runtime declarations. No production allocator policy was changed.

`World.with_capacity` and query capacity construction are infallible like
`Array.with_capacity`: overflow/OOM fails rather than producing an invalid
buffer. Larger explicit hints can allocate more memory; the caller chooses that
tradeoff. The default query does not guess a population.

## Build and verify

From the repository root, with a freshly built `tn`:

```powershell
target/debug/tn.exe build -O2 tools/benchmarks/ecs_memory/ecs-tn/src/bench_transform_copy.tn
target/debug/tn.exe build -O2 --no-gc tools/benchmarks/ecs_memory/ecs-tn/src/bench_churn.tn
target/debug/tn.exe test tools/benchmarks/ecs_memory/ecs-tn/src/checks.tn -O2
target/debug/tn.exe test tools/benchmarks/ecs_memory/ecs-tn/src/checks.tn -O2 --no-gc
target/debug/tn.exe test tools/benchmarks/ecs_memory/ecs-tn/src/release_checks.tn -O2 --no-gc
cargo test -p driver --test ecs_capacity
```

The Rust integration runs all seven functional cases under GC/no-GC and O0/O2,
plus the owner-release case under no-GC at both levels. Checks cover empty and
odd populations, capacity versus length, disjoint sets, small hints, overflow,
an allocation budget and distinct values in every matrix row/field. The release
case is intentionally run only with no-GC: system frees are not GC sweep frees.

Run the repeatable memory benchmark separately from builds/tests:

```powershell
python scripts/bench_ecs_memory.py --project tools/benchmarks/ecs_memory/ecs-tn --tn target/debug/tn.exe --cargo-target target --out reports/ecs-optimized --repeat 21
```

The harness preserves this project's optimized churn entry instead of replacing
it with the legacy fallback. Raw diagnostic/runtime copies remain under ignored
`reports/`; normal native outputs go under ignored `target/`.

## Boundary and comparisons

This is a single-mutator reference library with a `trusted` raw-pointer query
implementation. The caller must keep the World and component buffers alive for
the full query lifetime and must not spawn/add/reallocate while a query points
into them. `reset()` only resets the query cursor. Tests obey those preconditions;
this fixture does not claim the compiler proves arbitrary raw-pointer lifetimes.

`rust/main.rs` is the unchanged typed Rust baseline from the original local
project, retained for the existing comparison harness. Its reservation policy
has not been optimized here: compare policies explicitly, not as a universal
language ranking. The comparison harness aligns plan repetitions and adds common
opaque barriers in isolated copies. Measured prototype speedups and the final
implementation's validation are recorded in
`docs/status/borrow-safety-i1-i2-delivery.md` at the repository root.

I3 automatic physical release, I4 caller-return storage, and native allocator
growth are separate compiler/runtime work; this fixture uses existing language
and allocator facilities. A41-15 remains open.
