# Successful-check availability with transitive effects

2026-11-27, user-authorized compiler optimizations1/2, parent aa682e11.

Scope: optimization of identical ordinary checked reads on final MIR. Preserve
source code, language diagnostics, first-failure order, checked arithmetic,
public ABI, ownership, GC and allocator policies. No check hoisting or inferred
noalias. This implements a conservative consumer of Phase23rev8 effects under
Phase34's no-transformation-without-proof principle; no frozen normative rule
is changed. Phase23 remains Partial. Existing unknown/dynamic boundaries remain
barriers. No SCC/specialized-size-effect model is claimed.

1. RED real LLVM test: repeated xs[i] through a scalar helper chain emits2
   checks; require1 while retaining index/header/branch negatives.
2. Produce final-MIR must-available (base local,index local) facts. First
   successful checked read establishes the range; intersect reachable incoming
   edges; writes, consumption, exposed/indirect storage and lifetimes invalidate.
   At entry no facts exist, including on loop backedges. Facts are not value
   equality or alias assertions.
3. Reuse canonical transitive EffectMap, repairing write-scalar formal assignment
   and unconditional opaque/storage/cancellation call propagation. Unknown or
   partial target sets do not authorize preservation. Additionally admit calls
   only from closed scalar graphs, no write formals/resources/addresses/closures,
   all owner instances checked, no recursion admitted by the least fixpoint.
4. Pass immutable statement keys (BodyKey,block,statement) directly to LLVM
   immediately after final MIR analyses. Only checked Rvalue::Index loads consume
   them; retain stores, views, raw columns, SIMD/gather/scatter and all other
   checks. Original/checking C backend remains frozen.
5. Native O0/O2 GC/noGC positive and first/second-trap cases; path-history oracle,
   generic/indirect/alias negatives; final full workspace/corpus/ledger gates.
6. Same-source pinned baseline25004d88/candidate stock study, audit every result,
   separate O0/O2 and controls. Count removed raw IR guards and inspect native
   output. A raw-IR reduction alone is not a speedup claim; retain losses and
   identical-code results. Do not change ECS implementation or benchmark algorithm.

No commit, default change to I4, merge or push is authorized in this continuation.


Measured decision: the first enabled comparison (f1c37abe) adds approximately4%
to small/ECS emission and produces identical O2 native code for the measured
families. Keep effect-summary corrections active; select bounds analysis only
with TN_EXPERIMENTAL_BOUNDS_CHECKS=1. Cache identity includes bcev1 and the mode.
Final delivery compiler dcc3ea1c additionally restores UTF8 documentation and an
unsupported-target diagnostic; same selected emitted LLVM is checked against
measured old/enabled references. Default emission cost is measured separately.
