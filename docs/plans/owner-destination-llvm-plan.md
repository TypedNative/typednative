# I4 private destination LLVM implementation

Authorized continuation on aa682e11; Phase15rev9 is the contract.

1. Canonical Drop/storage replay receipt; exact final bodies/generation after
   no-GC; narrow backend facts. Reject mutations.
2. Internal void+output-pointer clones; keep original definitions; redirect only
   proven calls and POD writes, preserving source resources and flags.
3. Versioned experimental cache identity; debug/shared/other targets unchanged.
   The opt-in uses the legacy frontend to capture pre-storage facts; the default
   analysis-driven frontend stays unchanged.
4. Real O0/O2 GC/noGC IR/native fields, loops, overwrite, roots and release budgets;
   mutation refusals; cache mode switching/parity; full gates and ledger.
5. Serial same-compiler mode0/mode1 stock pairs, counters separately; retain losses.
   No default promotion, I3, public ABI change, commit, merge or push in this task.
