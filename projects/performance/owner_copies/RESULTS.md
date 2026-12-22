# Remaining owner return copies: measured decision

2026-11-26, branch `codex/borrow-safety-no-gc`, HEAD `7ff90b0f`.
Status: research completed; IR-only prototypes; production I4 stage2 deferred.

The next useful optimization is **destination-aware construction of large POD
fields together with a fresh owner result slot**. An explicit return convention
alone does not remove the important field materialization and regresses the
48-byte no-GC case here. The combined IR experiment improves the measured4/16KiB
records in all eight blocks and keeps allocation/release budgets unchanged.
This supports a bounded production design, not unconditional `sret` adoption.

## Exact scope and source controls

Use the immutable integrated compiler SHA256
`97fb01593033d28de3100ec1e35c09311336c26595e72ea8d9b07a3d0a692060`.
It has the committed Drop correction and Phase15rev8 placement, and excludes
pending auto-vectorization, SIMD, interface and allocator changes in this worktree.
No compiler/runtime/library source or normative language rule changed here.
LLVM generic O2, x86_64 Windows, default allocator, GC and `--no-gc`.
Helper C is compiled with `-O2 -Wall -Wextra -Werror`.

Five concrete owners contain an Array<u64>, a tag and, above48bytes, a repeated
numeric fixed-array field. Sizes48/128/512/4096/16384 are asserted at runtime.
Padding values vary by frame but repeat within a frame: this is a controlled POD
model, not a realistic ECS world layout or a general data-distribution claim.
Payload counts0/1/17 are validated;4096 is validated for48/4096-byte records.

Three normal policies have equal data and complete lifecycle:

- `factory`: return an owner value from a private function.
- `inline`: reproduce the factory construction in the caller.
- `fill`: caller initializes a fresh empty owner, including final tag/padding,
  then a helper fills only its Array payload. No duplicate padding initialization.

These source alternatives have different call/optimization/layout opportunities;
their timing difference is not a pure copy-byte measurement. The more controlled
IR ablations below operate on the same generated source and three fresh direct
factory-result call/store pairs. Scalars are the only factory arguments.

## What survived LLVM optimization

Normal raw IR returns an aggregate value. Optimized IR retains a factory call
in main at every size. Separate `noinline` factory/fill diagnostics have identical
linked `.text` bytes in all10 stock executables; redundant timing was omitted.
Normal optimized object relinking reproduces each measured executable's `.text`.
IR, assembly, objects, relinked images and hash records are in `final1/inspection/`.

The4KiB normal factory uses an8104-byte stack allocation and many stack reloads
feeding output stores, without a `memcpy` call. Counting memcpy calls alone would
miss this materialization. At16KiB the corresponding allocation is32248bytes.
These are assembly prologue allocations, excluding pushed registers/caller frames.

| Owner bytes | Normal factory stack allocation | Explicit slot only | Slot + direct POD field |
|---:|---:|---:|---:|
| 48 | 88 | 88 | not tested |
| 4096 | 8104 | 4136 | 88 |
| 16384 | 32248 | 28328 | 88 |

Small owners128/512 also use88-byte factory allocations. Logical returned bytes
are not equivalent to physical copied bytes: scalarization, repeated values,
spilling and stores into the result differ. No dynamic copy-byte counter or full
cache/branch profile was added. Assembly and stack evidence identify the remaining
local materialization; timings test its practical cost.

## Normal source alternatives

Ratio is factory/alternative; above1 favors the alternative. All times include
construction, checksum consumption and Drop. No counters or validation prelude
run inside stock timing. Clock/environment/frequency initialization is outside
batches. Source controls can differ in loop/root/alias/layout behavior.

Payload1:

| Owner bytes | Mode | Factory ns/frame | Inline ns/frame | Fill ns/frame | Factory/inline | Factory/fill |
|---:|---|---:|---:|---:|---:|---:|
| 48 | gc | 217.96 | 216.11 | 214.24 | 1.009 | 1.017 |
| 48 | no_gc | 39.31 | 37.90 | 39.34 | 1.037 | 0.999 |
| 128 | gc | 172.51 | 161.90 | 162.61 | 1.066 | 1.061 |
| 128 | no_gc | 51.25 | 46.18 | 48.59 | 1.110 | 1.055 |
| 512 | gc | 131.32 | 98.77 | 112.03 | 1.330 | 1.172 |
| 512 | no_gc | 118.77 | 88.35 | 102.13 | 1.344 | 1.163 |
| 4096 | gc | 963.92 | 827.90 | 918.03 | 1.164 | 1.050 |
| 4096 | no_gc | 975.56 | 799.85 | 880.41 | 1.220 | 1.108 |
| 16384 | gc | 4883.17 | 3884.19 | 4674.15 | 1.257 | 1.045 |
| 16384 | no_gc | 4878.77 | 3827.07 | 4590.58 | 1.275 | 1.063 |

Payload17:

| Owner bytes | Mode | Factory ns/frame | Inline ns/frame | Fill ns/frame | Factory/inline | Factory/fill |
|---:|---|---:|---:|---:|---:|---:|
| 48 | gc | 283.61 | 291.29 | 281.91 | 0.974 | 1.006 |
| 48 | no_gc | 65.18 | 65.26 | 66.22 | 0.999 | 0.984 |
| 128 | gc | 300.96 | 287.18 | 293.65 | 1.048 | 1.025 |
| 128 | no_gc | 74.25 | 70.16 | 71.21 | 1.058 | 1.043 |
| 512 | gc | 355.04 | 339.62 | 350.38 | 1.045 | 1.013 |
| 512 | no_gc | 157.91 | 132.84 | 132.34 | 1.189 | 1.193 |
| 4096 | gc | 1250.52 | 1089.53 | 1195.33 | 1.148 | 1.046 |
| 4096 | no_gc | 1023.55 | 793.74 | 929.08 | 1.290 | 1.102 |
| 16384 | gc | 4629.47 | 3924.40 | 4476.92 | 1.180 | 1.034 |
| 16384 | no_gc | 4726.29 | 3981.92 | 4585.97 | 1.187 | 1.031 |

Payload4096 control:

| Owner bytes | Mode | Factory ns/frame | Inline ns/frame | Fill ns/frame | Factory/inline | Factory/fill |
|---:|---|---:|---:|---:|---:|---:|
| 48 | gc | 19363.41 | 19183.76 | 20001.46 | 1.009 | 0.968 |
| 48 | no_gc | 4882.29 | 4824.85 | 4888.47 | 1.012 | 0.999 |
| 4096 | gc | 24173.63 | 23299.41 | 23029.30 | 1.038 | 1.050 |
| 4096 | no_gc | 6148.62 | 5992.61 | 6070.74 | 1.026 | 1.013 |

The48-byte source alternatives are close and mixed; one GC n17 factory/inline
median is0.974. Larger inline construction can help these synthetic records,
but increasing payload work reduces the observed relative differences. All block
ranges, including unfavorable signs, remain in `verified-results.json`.

## IR ablation1: explicit fresh return slot only

The fixture-only rewrite redirects the returned owner local to a `noalias sret`
parameter, changes the three fresh direct call/store pairs, and retains original
initialization, flags, cleanup and instruction order. It changes no payload
allocation. It is not a general proof of destination freshness or an implementation
of public ABI/cache/debug handling.

| Owner bytes | Mode | Normal ns/frame | Diagnostic ns/frame | Ratio | Block ratio range | Favorable blocks |
|---:|---|---:|---:|---:|---:|---:|
| 48 | gc | 164.79 | 162.72 | 1.013 | 0.925–1.116 | 5/8 |
| 48 | no_gc | 43.71 | 50.96 | 0.858 | 0.815–0.938 | 0/8 |
| 4096 | gc | 992.42 | 931.48 | 1.065 | 0.995–1.271 | 7/8 |
| 4096 | no_gc | 992.56 | 923.58 | 1.075 | 0.991–1.166 | 7/8 |
| 16384 | gc | 5035.10 | 4924.73 | 1.022 | 0.883–1.157 | 5/8 |
| 16384 | no_gc | 5098.56 | 4948.33 | 1.030 | 0.931–1.077 | 6/8 |

The48-byte no-GC diagnostic is **16.6% slower**, with0/8 favorable blocks.
Its factory still has117 instruction lines and88bytes of local stack allocation;
field-transfer grouping/order changes. The exact hardware/layout cause is not
profiled. This is a measured regression for this configuration, not a universal
claim that an explicit result pointer is intrinsically slower. It blocks promoting
this broad prototype. At4KiB medians favor it6.5–7.5%,7/8blocks;16KiB is mixed.

## IR ablation2: slot plus direct construction of the POD field

The second variant redirects the unique unexposed `[u64;K]` temporary into the
fresh result's numeric field2. The Array resource handle stays a separate local;
its flags and allocator provenance are unchanged. The generated type shape,
unique local and three direct result sites are asserted. No arbitrary-IR alias
analysis, old-destination overwrite or partial/error-path support is claimed.
The original factory call remains in main, so the improvement is not removal of
that function boundary through inlining.

| Owner bytes | Mode | Normal ns/frame | Diagnostic ns/frame | Ratio | Block ratio range | Favorable blocks |
|---:|---|---:|---:|---:|---:|---:|
| 4096 | gc | 978.58 | 840.57 | 1.164 | 1.131–1.288 | 8/8 |
| 4096 | no_gc | 961.52 | 761.77 | 1.262 | 1.177–1.297 | 8/8 |
| 16384 | gc | 4705.97 | 3906.50 | 1.205 | 1.123–1.330 | 8/8 |
| 16384 | no_gc | 4515.57 | 3768.19 | 1.198 | 1.116–1.245 | 8/8 |

All four comparisons favor the combined prototype in8/8 blocks. Allocations
remain **one per frame** in all policies and both IR variants; no-GC releases
match that budget. GC free_count remains0 by contract and is not a leak measure.
The improvement accompanies less materialization/stack pressure, not a new
allocation optimization. ABI, scalarization, stack probing and code layout can
all contribute; no pure hardware copy-bandwidth attribution is made.

These paired comparisons use the original normal executable as baseline. The
simple-slot and combined experiments ran in separate windows, so their ratios
must not be multiplied or treated as a paired comparison against each other.
The second experiment was motivated by the surviving numeric-field alloca and
assembly reloads. The first prototype's regressions and all original samples
are retained unchanged.

## Validation and provenance

Active evidence: `target/final1/` (generated, not committed).
**474 positive and102 negative executions;1184 stock timing samples.**
The verifier independently checks recorded successful exits, every positive
checksum/count/release budget against raw logs, all negative rejection logs,
input hashes, sample checksums, counter-free samples, orders and medians.
A tampered positive record is deliberately rejected. All34 reported table rows
are independently matched against verified measurements; the initial payload17
table duplication found in review is corrected. A separate preparation
replay adds24positive/12negative executions outside the main counts.

Normal samples:864 across n1/n17/n4096. Each group has12 three-arm blocks, cycling
all six permutations twice:36 observations,12 per arm. ABI-only samples192 and
combined samples128 use8 alternating ABBA/BAAB blocks/group,16 observations/arm.
Block ranges are descriptive observations, not confidence intervals. Pilots and
all samples are retained; no outlier filtering or repeat-until-favorable run.
Preflights found no checked compiler/test processes; no builds/tests from this
task ran during each timing window. No continuously monitored system-wide idle
state is claimed.

C validates every live payload/padding field and tag during separate verification,
including two independent live returned owners and forced-GC allocation checks.
Checksum-preserving mutations validate the shared oracle. They fire in its
verification prelude, so102 rejections are not102 independent policy-path mutation
proofs. Repeated process controls are counted as executions, not unique test cases.

Initial probe1 used an invalid hyphenated source module name; probe2 exposed an
indexed-address LLVM defect. `run1` passed functional checks but was preparation
only: its helper performed an unconditional getenv in the timed path and an
imported runner was not pinned. Both were fixed before any final measurement.
All attempts remain. Final manifests pin imported measurement helpers as well as
compiler, generated source, LLVM IR, runtime/helper objects and executables.

A deterministic new probe `PERF-OWNER-COPY-INDEX` is registered in the ledger:
`address_of(read_struct.fixed_array[0])` passes check but fails LLVM compilation
with E0803 (array value extracted as slice). Both integrated and placement-disabled
pins reproduce it; no invalid program was executed. The benchmark takes the whole
field address. This workaround is not a compiler fix; phase ownership is untriaged.

Matching selected-pin ledger sweep: exit0, OPEN2 (A41-15,A54-19),DRIFT0,
REGRESSION0,ok206; selected audit exit0. Separately the new targeted probe run is
OPEN1,DRIFT0,REGRESSION0,ok0. No combined full sweep is claimed. The broader root
audit succeeds (61phases,755classified gaps,155high,187RC mappings), including
unrelated pending work; the untriaged probe is not assigned an invented phase.
All ledger executions are recorded in AGENTS.md. Root status/self-test also pass:
1039 asserted,74 documented check-only,0 pending; banners/index/roadmap agree.
These root views include the pre-existing pending work, separately from the pin.

## Decision for production

Proceed toward a bounded destination-construction design for proven fresh,
unexposed large POD fields inside eligible owners. Preserve the current behavior
for small owners until a separately measured rule supports changing it.4KiB and
16KiB are tested points, not a universal size threshold. The512-byte sret case,
other padding distributions, other targets and real application frequency need
measurement before choosing a policy.

Production implementation still needs explicit proofs and tests for destination
freshness before publication, ownership transfer, old-destination commit timing,
partial initialization and errors, safepoint root publication, clean/incremental
cache identity and debug compatibility. Normative CHANGELOG/revision/status work
must precede any such compiler change. The registered indexed-address defect
also merits a focused lowering fix before expanding address-sensitive families.
No ECS speedup, pooling or I3 physical reclamation follows from this study.

```yaml
spec_ref: "Phase15 rev8 frozen; owned-return-slots-research.md, non-normative stage2 spike"
files_changed:
  - path: "projects/performance/owner_copies"
    why: "Generated source controls, narrow IR prototypes, full-field oracle and independent verification."
  - path: "docs/plans/owner-return-copies-plan.md; docs/design/owned-return-slots-research.md"
    why: "Approved investigation and measured follow-up decision."
  - path: "docs/ledger/probes/PERF-OWNER-COPY-INDEX.tn; probes.tsv; closed.tsv; AGENTS.md"
    why: "Record a deterministic untriaged LLVM defect and actual ledger runs."
invariants_preserved: [production compiler behavior, existing public ABI, payload allocation, existing Drop flags, allocator provenance]
spec_gaps_found: []
tests_added: [field oracles, checksum-preserving negatives, independent live results, forced-GC checks, no-GC budgets, verifier tamper rejection, indexed-address probe]
commands_run:
  - cmd: "run.py self-test; run.py build; inspect_copies.py; sret_probe.py build; construct_probe.py build; verify.py --prepare-payloads"
    result: pass
    note: "Native GC/no-GC validation; normal object roundtrip .text parity; shared noinline .text parity."
  - cmd: "run.py measure (n1,n17,n4096); sret_probe.py measure; construct_probe.py measure; verify.py"
    result: pass
    note: "1184 stock samples;474positive/102negative main executions independently reconciled."
  - cmd: "reverify_gaps.py --tn <selected pin>; reverify_gaps.py --gap PERF-OWNER-COPY-INDEX --tn <selected pin>; audit_consolidate.py"
    result: pass
    note: "Selected full206-probe evidence and new targeted open probe reported separately."
  - cmd: "cargo workspace gates and full directive corpus"
    result: skipped
    note: "Production Rust/runtime/library unchanged; prior integrated gates remain historical evidence, not rerun claims."
metrics_exceeded:
  - rule_id: ENG-3.3
    value: "Fixed native build/measurement matrices have more than3 nested levels."
    justification: "Keep explicit serial protocol and exit/hash assertions visible; no general benchmark framework."
  - rule_id: ENG-3.4
    value: "Inspection and verification routines exceed80 lines."
    justification: "Cohesive finite evidence traversal; helpers reuse existing hashing/process/PE code."
open_risks:
  - "IR prototypes are not production I4 stage2 or a general alias/rooting proof."
  - "Numeric repeated-field fixtures do not predict real ECS frequency or other targets."
  - "Small-owner ABI-only regression and mixed source controls remain retained observations."
  - "PERF-OWNER-COPY-INDEX is open; whole-field workaround does not fix lowering."
```
