# General effects -> bounds -> vectorization

User approved2->1->3. Existing isolated worktree; no commit. Phase34rev12 CHANGELOG
before implementation; Phase23rev8 canonical effect semantics unchanged.

- [x] RED effects/read-view/storage consumers, successful read->store versus
  following checks, and exact nontrapping float helpers in memory loops.
- [x] Reuse canonical effects: closed read-only numeric/view functions and internal
  scalar storage reads, all owner instances checked; writes/moves/retention/opaque
  and cancellation remain barriers. Do not infer header stability from payload writes.
- [x] Let checked IndexSet consume an identical prior read proof, then invalidate
  all facts; no store-generated post-fact, no hoisting, first traps unchanged.
- [x] Derived exact-instance closed float helper certificate, demand-driven, no
  global alias pass on ordinary compilation. Static/dynamic memory proof consumes
  it without changing origin/index/range/independence or runtime guards. LLVM
  decides inlining. No pointer/array helpers inside vector permission.
- [x] Native GC/noGC O0/O2 fields/traps/header aliases/generic/effect/FP negatives;
  measure general workloads and compilation cost, retaining controls and losses.
- [x] Full gates, ledger/audit/status, source hashes and independent review, delivery.

Partial families are intentional: no descriptor/payload alias relaxation, recursor
SCC optimization, general resource calls, arbitrary reductions or default promotion
of bounds/dynamic experiments. Pointwise proof is a derived structural nontrapping
call certificate, not a second producer of canonical alias effects or LLVM purity.

Delivered: docs/status/effects-bounds-loops-delivery.md; final2404/2404, corpus2310/2310, ledger210ok/3open/0drift/0regression.1024native+192CLI samples retain costs and default-off experiments; no commit.
