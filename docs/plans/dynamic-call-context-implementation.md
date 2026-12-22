# Caller-context scalar routing implementation

User approved the in-chat bounded design: preserve cheap scalar calls, keep all
runtime guards and existing behavior for unknown/larger calls. Phase34rev11;
CHANGELOG precedes implementation. Existing isolated worktree; no commit.

- [x] RED real frontend/codegen regression for mixed0/1/unknown calls and guarded
  n<=1 / n<2 edges, copy locals and hostile mutation/join cases.
- [x] Final-MIR must-facts for direct unexposed usize values, constant/copy and
  branch upper bounds. Exact selected monomorphized target/call point; no guessed
  arithmetic, no proof reused after calls, mutation or disagreeing predecessors.
- [x] Private scalar bodies only for bounded eligible kernels with selected
  callsites. Original symbol remains guarded; ordinary checked MIR emitted for
  scalar copy, same ABI/FP/target policy. Collision-safe names and proof identity.
- [x] Cache revision bump, targeted alias/trap/native/profile/cache tests, gates,
  full current ledger and synchronized status.
- [x] Same-source baseline/candidate native f32/f64 GC/noGC performance including
  short/range/mixed/unknown controls and ECS. Retain losses, independent review,
  delivery. No blanket threshold or raw guard pruning.

A cardinality proof0..=1 is the initial family. Counts2/17/32/etc and unknown
ranges retain existing behavior; broadening requires separate cost evidence.

Evidence: RED missing clone -> GREEN6 expected literal/copy/range routes. Adversarial
joins/backedges/stale comparisons/write/place/address/unknown arithmetic/call
barriers pass; generic instances and imported-symbol collisions pass. Native
624-case matrix passes both optimization/memory/feature modes, including n1
zero-length source/destination traps and caller-header overlap. Existing diagnostic
header-route fixture now uses opaque count1/2 to keep testing the runtime guard;
the separate native literal-one case continues checking scalar-copy header behavior.
Independent review found no correctness blocker. Function/target/definition/CFG
and per-call emission lookups indexed to remove repeated whole-body searches.
Candidate immutable6a421346, pilot320samples retained. Final full gates/timing pending.

Final33a61363:2391/2391 nextest,2310/2310 corpus, all workspace gates/status/audit
and full ledger pass(OPEN3,DRIFT0,REGRESSION0,ok209). Native1280/ECS256/CLI128
final observations,344untimed positives/40mutation controls. One-element5.577–6.272x,
range-zero2.642–2.911x,all8blocks. Default literalzero/unknown/ECS .text identical;
no ECS speedup claim. Mixed and CLI losses retained; no default promotion.
Delivery docs/status/dynamic-call-context-delivery.md. No commit.
