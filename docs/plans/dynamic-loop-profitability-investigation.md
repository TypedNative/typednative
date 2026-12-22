# Dynamic-loop profitability investigation

Date: 2026-11-28. Scope: compiler-generated code, not ECS/application changes.
Production baseline: immutable experimental-attrs/tn-delivery.exe (e8708a51).
Normative contract: Phase 34 rev10 section5.4; no rule changes in this investigation.

## Completion criteria

- [x] Reproduce missed inlining using real LLVM optimization remarks.
- [x] Compare helper extraction, inline hints, forced inlining, count cutoffs,
  private-storage guard pruning and separate vector-kernel IR prototypes.
- [x] Verify every prepared binary against independent whole-field/tail oracles
  and a compensating mutation; distinguish vector code on the executed path
  from an unused out-of-line definition.
- [x] Balanced native timing for f32/f64 and GC/noGC, zero/one/short/large,
  forward overlap, repeated calls. Retain all negative observations.
- [x] Independently recompute samples, hashes, ratios and instruction evidence.
- [x] Record safety review, ledger re-verification and final delivery.

Adoption gate: production change requires demonstrated profitability and a
complete safety argument. Removing private-storage guards cannot be adopted
solely because numeric IR local IDs match this fixture. The final-MIR certificate
must identify direct, fresh, unexposed storage and emission must agree. Normative
raw-address authority is not sufficiently explicit to assume a Rust provenance
model; private-guard pruning stays research. Runtime payload/header arithmetic,
checks and the original checked fallback must remain under the current contract.

Ruling: compare an inline scalar wrapper + pure guard helper + noinline vector
kernel with all original guard predicates retained. Keep this as an IR prototype
unless results justify production complexity and general eligibility/cleanup,
cache/ABI/debug integration. Do not add helpers or alwaysinline globally.

No source-language/spec/production compiler changes or commit authorized here
by the measurement result alone. The user's instruction authorizes implementation
if the adoption gate is met; an unfavorable result is recorded rather than hidden.

Completion: research gate rejected adoption. 156 prepared builds,2496 positive
untimed executions,156 negative controls,4096 timed executions (2304 final with
eight blocks). Independent artifact review agrees; overlap above all cutoffs added.
At17 outlined32 takes53–78% more time than scalar in every type/memory pairing,
all eight blocks unfavorable. Production/compiler/spec unchanged. Delivery:
`docs/status/dynamic-loop-profitability-delivery.md`.
