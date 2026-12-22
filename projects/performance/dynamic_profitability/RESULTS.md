# Dynamic-loop profitability: native confirmation

2026-11-28. **Decision: do not integrate these IR prototypes into the compiler.**
They recover inlining or improve individual sizes, but the guard-preserving
candidate still loses every short/fallback confirmation block against the scalar
control. A single universal cutoff is not supported. Private-storage guard pruning
also lacks a complete source-language proof for arbitrary raw addresses.

## What was actually measured

No ECS/application source, production compiler, runtime or ABI was changed.
The research transforms compiler-generated LLVM IR for the existing `dynamic_slices`
f32/f64 kernels (`dst[i] = src[i] * 0.5 + 0.125`). Scalar input and runtime objects
are shared. GC/noGC are separate builds; this isolates loop-code profitability,
not collection cost, allocator throughput, or an end-to-end ECS improvement.

Historical modules were emitted by compiler `853e05bd`; all eight mode/type/memory
raw modules are independently equal, after CLI newline normalization, to modules
emitted by current immutable compiler `e8708a51`. Both pins, source inputs, C oracle,
runtime/support objects and the compatibility manifests are verified. The current
compiler is `reports/experimental-attrs/tn-delivery.exe`; no new compiler exists.

156 prepared builds across seven cohorts passed **2496 untimed whole-field/tail
executions and 156 compensating-mutation rejection controls**. Extended cases
include counts31/32/64/128/256/257 and forward overlap at257/4097, above every
prototype cutoff, with seven successive kernel calls. This closes the initial
validation gap where overlap17 bypassed the count gate. These are live malloc
payloads supplied by opaque C support; arbitrary fabricated frame addresses and
caller-header self-aliasing are not covered by this research input family.

Two exploratory cohorts contain896 samples each, with two ABBA/BAAB blocks.
The confirmation contains2304 samples,72 comparisons, eight blocks per comparison.
**4096 timed native executions** in total. Each execution audits both complete
buffers and tails after timing. Configuration/reference/allocation/audit are outside
the timed interval; repeated kernel calls and the same opaque barrier are inside.
Each pair alternates ABBA/BAAB, rather than timing all baseline observations first.
All negative results and the failed initial packed-helper preparation are retained.

## Findings in emitted code

- Stock guarded kernel: LLVM reports inline cost445 versus threshold225.
  Ordinary `inlinehint` raises the threshold325 but still does not inline.
- Forcing the complete guarded kernel inline is not a solution: the timed main
  contains no vector arithmetic and no call to a vector kernel. An unused
  out-of-line definition still contains vectors, which made a module-wide search
  falsely look successful. `verify.py` follows calls from the timed TN main.
- Extracting the integer guard alone leaves wrapper costs around330/335, still
  above the hinted threshold325. Descriptor/control address exposure remains.
- The private-stack pruning experiment reduces the direct wrapper cost260;
  with a normal hint it inlines and the timed main contains vector operations.
  This is research evidence, not a valid general proof based on numeric local IDs.
- The guard-preserving candidate retains the original predicate mathematics,
  forces the bounded scalar wrapper inline and calls a private noinline vector
  helper only after guard success. The helper is reachable from the timed main
  and contains actual vector fmul/fadd. It is correct for this exact heap-backed
  fixture, but adds calls/code and fails the profitability gate below.

## Eight-block confirmation

Ratios are **median scalar-disabled time / median variant time**: above1 is faster,
below1 is slower. `stock` is the current enabled experiment; `outlined32` is the
IR-only guard-preserving candidate with a32-element pretest. Each variant has its
own paired scalar observations: the table is not a directly paired stock/candidate
comparison. Raw medians, block ranges and favorable counts are in `target/verified.json`.

| Type | Count | Overlap | GC stock | GC outlined32 | noGC stock | noGC outlined32 |
|---|---:|---|---:|---:|---:|---:|
| f32 | 0 | none | 0.352 | 0.756 | 0.321 | 0.816 |
| f32 | 1 | none | 0.182 | 0.666 | 0.181 | 0.702 |
| f32 | 17 | none | 0.894 | 0.625 | 0.960 | 0.561 |
| f32 | 33 | none | 1.947 | 2.304 | 1.993 | 2.160 |
| f32 | 65 | none | 2.985 | 3.808 | 3.087 | 3.450 |
| f32 | 4097 | none | 4.450 | 5.150 | 4.193 | 4.736 |
| f32 | 262145 | none | 3.371 | 3.786 | 3.513 | 3.777 |
| f32 | 17 | forward shift | 0.532 | 0.655 | 0.496 | 0.636 |
| f32 | 65 | forward shift | 0.788 | 0.804 | 0.807 | 0.855 |
| f64 | 0 | none | 0.338 | 0.747 | 0.341 | 0.752 |
| f64 | 1 | none | 0.174 | 0.641 | 0.162 | 0.589 |
| f64 | 17 | none | 0.943 | 0.597 | 0.948 | 0.653 |
| f64 | 33 | none | 1.660 | 1.865 | 1.680 | 1.768 |
| f64 | 65 | none | 2.299 | 2.419 | 2.363 | 2.760 |
| f64 | 4097 | none | 1.996 | 1.934 | 1.914 | 2.281 |
| f64 | 262145 | none | 1.807 | 1.846 | 1.969 | 3.056 |
| f64 | 17 | forward shift | 0.498 | 0.618 | 0.475 | 0.673 |
| f64 | 65 | forward shift | 0.822 | 0.834 | 0.776 | 0.880 |

For outlined32, zero/one/17 and both overlap counts lose **all8/8 blocks** in each
of the four type/memory combinations. At17, median ratios0.561–0.653 mean roughly
**53–78% more elapsed time** than the scalar control. For nonoverlapping33/65/4097/
262145, all four combinations win8/8 blocks, but size/type/layout variability remains.
The large-case gains do not compensate automatically for a mixed application workload.

The two-block private-pruning pilot and safe-helper pilot retain cutoffs32/128/256.
They do not establish a portable type-specific break-even point. No cutoff64/128
is installed merely because it looks plausible or happens to improve one sample.

## Safety and adoption decision

Independent read-only review compared the guard mathematics of all16 outlined
modules against the original. It found no concrete blocker for this exact fixture;
it explicitly did not approve a generic MIR transformation. Payload disjointness,
length/overflow checks and actual writable-header protection remain necessary.
A new helper frame and arbitrary raw inputs require more than retaining old wrapper
addresses. General extraction additionally needs live-in/live-out, cleanup/exit,
storage, symbol, cache and debug proofs.

Private descriptor/bound/IV guards must not be removed globally based only on `read`.
The existing final-MIR certificate would need explicit direct/fresh/unexposed storage
facts, checked against emitter indirection/slot/storage handling. The raw-address
contract does not yet establish the exact authority of a guessed future-frame
address; this investigation does not invent a Rust provenance rule to fill that gap.

**Next compiler work:** investigate caller-context profitability and bounded
specialization while retaining a cheap scalar path. Preserve the exact original
scalar/inlining behavior when a call's count/range does not justify versioning;
reject candidates whose guarded copy would disrupt that path. Measure generated
instruction/call-path changes before committing to another helper architecture.
Resolving the raw storage-proof contract is a separate prerequisite for pruning.
The existing feature remains explicitly experimental and default off.

## Verification and limits

`verify.py` independently checks source/binary/module hashes, all native output logs,
exit codes, mutation controls, sample order/completeness, recomputed medians and
static reachable vector code. Branch execution was not profiled; counts below32
use the scalar path even though vector code is reachable in the function graph. Historical source/compiler compatibility and PE .text sizes
are retained too. Text sizes describe the whole linked executable section, not
kernel-only instruction counts. Reports: `reports/dynamic-profitability/`.

Full current ledger: **OPEN3,DRIFT0,REGRESSION0,ok209**, actual exit0.
Audit:61 phases/755 gaps/155 high/187 RC mappings, exit0. Status/self-test pass,
1042 asserted/74 check-only/0pending. AGENTS.md records this run.
Workspace Rust/LLVM gates and the full language corpus were not rerun: production
source and emitted compiler behavior are unchanged. Their earlier e870 results are
historical, not a new pass claimed by this investigation. No C/Rust language ranking,
new GC/allocator claim, end-to-end ECS timing, production optimization, commit or
merge is claimed. Numeric IR rewriting is fixture-specific research code.
