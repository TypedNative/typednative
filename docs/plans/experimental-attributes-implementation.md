# Experimental attributes implementation plan

**Goal:** explicit per-definition optimization requests and grouped attributes.
**Architecture:** parser expands groups into normal AST attributes; type tables
record validated feature requests by DefId. LLVM driver selects existing bounded
plans, with existing env overrides and distinct scoped cache modes. Owner-slot
annotations route through canonical receipt/replay (analysis frontend falls back
before consuming state when those requests need the old lowering pipeline).
**Spec:** Phase32rev14, Phase34rev10, Phase15rev10 (CHANGELOG before code).
**Tech Stack:** existing Rust workspace, parser/ty/analyses/driver/pretty, no deps.

- [x] RED native/parser/diagnostic tests: grouped layout/metadata, empty/malformed/
  nested groups, placement/duplicate/unknown optimization rejection, annotated
  dynamic function vs unannotated neighbor, caller-scoped owner slots, env0/1,
  generic/method ownership, profiles/cache/normal-vs-dump frontend parity.
- [x] Parser expansion with existing nesting guard and removable source extents;
  retain ordinary semantic rules and canonical separate-attribute formatting.
- [x] Type-table feature sets and consistent validation on declarations/methods,
  variants/fields/locals/const/distinct/extern; preserve unknown attribute policy.
- [x] Scope existing dynamic proofs before body analysis; scope owner receipt
  emission to selected callers; keep env overrides/profile gates and cache modes.
- [x] Update manual03 and phase status explanations. Targeted native/noGC/GC,
  format, native-test preprocessing, full relevant gates, ledger/audit/status.
- [x] Independent review, delivery record; no commit unless requested.

Review focus: hidden global opt-in, stale cache scope, grouped native-test source
removal, all method/generic instances and unsupported placements, parser recovery
and nesting, preserved unknown attributes and safety fallback. No new optimizer
family, runtime/ABI behavior, implicit unsafe proof or group alias registry.
