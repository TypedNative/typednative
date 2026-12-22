# ECS churn and owner returns implementation plan

User approval2026-11-26: measure ECS churn -> decide pool -> advance owner returns.
Base be60071d with prior uncommitted work preserved. No commit/merge.

- [x] Pin baseline3a7f6206 and record ledger/audit.
- [x] Measure real reference ECS creation/destruction and reuse/reservation,
  independent request-size/lifetime/payload/header domains, scalar and heavy
  components, complete field/checksum audit, separate stock/counted evidence.
- [x] Decide pool only if independent same-size live/free churn dominates;
  otherwise document reuse/reserve/scratch as the measured recommendation.
- [x] Phase15rev8 CHANGELOG-first bounded stage1 rule and status synchronization.
- [x] RED native allocation/Drop/value/move tests on baseline; implement a small
  source-aware owner-placement proof in analyses mir_storage/owner_return.rs.
  Driver/semantic paths share the query; retain legacy conservative entry point.
- [x] GC/noGC O0/O2 native positives/negative gates, overwrite and early-return
  ownership checks, all payload fields, allocator releases, roots and aliases.
- [x] Measure factory/caller stock and counts separately, baseline as disabled-
  optimization control; verify IR allocation removal and clean/incremental parity.
- [x] If stage1 removes the measured allocation, retain existing ABI and leave
  destination construction stage2 separate; never report full sret implementation.
- [x] Independent review; full build/check/clippy/fmt/nextest/doctests/frozen-C/
  corpus/current ledger/audit/status gates, final pinned evidence and delivery.

Owner proof exclusions are normative Phase15rev8 section5.1c. No owner is Copy,
no payload is stack-promoted, and no physical-free policy changes. Canonical
Array declaration and methods require the actual stdlib source/DefId, not names.
All generated data remains in ignored reports/target; handwritten project source
and analysis artifacts are reviewable. Timing only after parent CPU-heavy jobs.

Final: no pool warranted; ECS 256 stock samples, no-GC totals856/64/22/16 at N50000/four passes. Prototype3842f444 passes 34 Drop unit tests, 12 native cases and two forced-GC cases; final pin6b5acb60 prepared after formatting. Owner sidecar measured final pin:1920 stock samples, allocation6->3, unresolved noGC slowdown shared by controls. Corrected full2308/2308 in340.094s, doctests and corpus2302/2302 pass; all remaining gates pass. Stage1 stays isolated; stage2/integration on performance grounds is deferred. A16-15 probe expanded, baseline REGRESSION reproduced, corrected prototype reverify OPEN2/DRIFT0/REGRESSION0/ok208 recorded.
