# ECS: collecting versus collector-free memory

This is a Windows, single-mutator experiment over the owner's existing sparse-set
ECS project. It does not change language rules or the production runtime. The ECS
project is intentionally local/ignored; supply its path explicitly.

The implemented, source-only optimized fixture is now versionable at
[`ecs-tn/`](ecs-tn/README.md). It has explicit world/query capacity hints and the
single-Slice Transform-copy path. `cargo test -p driver --test ecs_capacity`
runs its native correctness/release suites, including a format/write round trip.
Use its path as `--project` to measure the implemented version.

```powershell
python scripts/bench_ecs_memory.py --self-test
python scripts/bench_ecs_memory.py --project C:/path/to/ecs-tn --tn target/debug/tn.exe --cargo-target target --repeat 21 --diag-repeat 3
```

Build `driver` first. `--cargo-target` must contain the matching compiled
`codegen_llvm` library: a small Rust helper asks that library for the complete C
runtime source. Run this from the worktree containing that compiler's sources.
Results and all generated copies go to ignored `reports/ecs-memory/`.

## What is compared

The same nine ECS workloads and the additional `churn.tn` compile through the
normal LLVM backend with `-O2`, once with GC and once with `--no-gc`. The harness
copies sources; it never edits `--project`. Obsolete duplicate counter/black-box
externs are replaced by public `core.mem` calls in both copies. Workload sizes
and ECS algorithms are unchanged. Churn creates, updates and drops 80 worlds of
50,000 entities. Its checksum is independently fixed at 80; all four million
entities must be accounted for.

Headline measurements use the **stock** runtime, two warmups and 21 randomized
paired runs by default. Work time excludes world setup when the original
workload reports setup separately; churn includes construction and destruction.
OS peak working set and peak process commit are read after the timed work.
Allocation/free counter calls are outside that interval except the original
start snapshots. No builds or diagnostic runs overlap headline timing.

## Separate diagnostic pass

Generated runtime copies receive version-checked observation hooks. A changed
anchor fails the harness; there is no silent partial instrumentation. The same
LLVM IR is linked to the observed runtime, separately from headline executables.
Three observations per case/mode, plus an 8 MiB pinned-threshold churn profile,
record:

- Physical allocations/bytes in the managed heap versus the system-owner path;
  region allocations are a separate domain and must be zero here.
- Default allocator requests, including pointer-free requests. These are request
  counts, **not** extra physical allocations to add to the domain totals.
- Actual collections and synchronous collection duration; largest observed
  collection; swept objects/bytes and managed bytes still live at process exit.
- Live pointer-free payload bytes visited (their no-op trace callback scans no
  payload), precise payload spans and conservative payload spans, and total
  conservative scan spans including stack/root ranges. Spans are not CPU time.
- System-owner block allocations versus releases after TypedNative main's drops.

`global_allocs == managed + system + region` and `global_frees == system_frees`
must reconcile. Under no-GC, collections/managed allocations must be zero and
system-owner allocations must equal releases. **GC allocations minus system
frees is never reported as a leak.** Sweeping a GC object calls libc `free`, not
`tn_system_free`, and has its own counters.

The narrower timed-work counter interval may end while the cached query/world
still owns a buffer (for example, 18 allocations and 17 frees). Final balance is
checked after main's drops, not inferred from that intermediate snapshot. A
separate negative control disables the actual default owner release: correct
ECS output must then fail the final balance check.

Observer counters are deliberately non-atomic: this test is single-mutator only.
They perturb allocation paths, so their timings are diagnostic and are not
substituted for stock timings. Process metadata, GC indexes and other direct
libc allocations are outside these owner-block counters; an owner-block balance
is not a whole-process leak detector. Process memory peaks include that overhead.
The collector is conservative, so objects remaining at exit can include stale
stack references; retention alone does not prove a leak.

## Checks and limits

The harness checks exit codes, all required measurements, matching semantic
outputs across modes, the churn golden result and post-drop no-GC balances.
`--self-test` also verifies that a missing free, nonzero no-GC collection or
unreconciled domain count is rejected.

These results do not prove exclusivity for I3, do not close A41-15, and do not
cover multithreaded workloads, other operating systems or pointer-rich ECS
components. An ECS whose buffers are already pointer-free is specifically a
test of residual allocation/collection bookkeeping, not representative of all
tracing workloads.

## Compare the Rust projects

After the memory benchmark has prepared its local source copy:

```powershell
python scripts/bench_ecs_rust.py --self-test
python scripts/bench_ecs_rust.py --tn-data reports/ecs-memory --tn target/debug/tn.exe --rust C:/path/to/ecs-tn/rust/main.rs --original C:/path/to/Rust_Projects/ecs --repeat 21
```

This runner rebuilds all TN cases with a common external C optimization barrier,
copies/adapts the existing typed Rust port, and builds the original Rust library
from unchanged source files. Only the isolated Cargo manifest omits Criterion
(unused by the library) and adds an independent workspace. Missing locked Rust
library dependencies must first be available in Cargo's cache; the build is
offline. Both original projects remain unchanged.

The typed Rust port is the primary comparison: same static component storage and
cached dense-index pairs. Its old `plan` case used 200 repetitions versus TN's 50;
the local copy uses 50. Read-only passes have equivalent external barriers in
both languages so invariant query results cannot replace the workload. Updated
worlds and generated plans are also observable before destruction. Rust gets
the same 80 x 50,000 churn scenario.

Rust uses `rustc -O` (optimization level 3), generic CPU, no LTO, and a counted
`System` allocator with relaxed atomic counters. Successful Rust `realloc` is
counted as a logical allocation/release, even if it stays in place: these are not
physical-block counts comparable to the TN diagnostic domains. TN uses its
maximum supported `-O2` and stock counted runtimes. Compilers, allocation-growth
policies and integer-overflow semantics differ; this is an implementation
comparison, not a universal language ranking.

The original `too_real_engine` is measured separately in six scenarios using its
public API, with the same component populations (including `Transform`). It has
dynamic `TypeId` storage lookup, eager initial vector capacity and newly created
queries each pass, rather than TN's cached pairs. It has no equivalent public
cached-plan operation, so that row and the copy/transform variants are omitted
instead of treating different work as identical. Semantic counts/checksums must
agree; float sums allow the TN printer's shorter significant-digit formatting.
