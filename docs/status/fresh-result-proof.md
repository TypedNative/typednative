# Fresh caller result proof

2026-11-27. Analysis-only foundation for bounded destination construction.

Implemented a canonical MIR operand/CFG query for first call initialization.
It accepts fresh owned locals and rejects earlier assignments, address exposure,
parameters, branch-dependent writes, repeated calls through backedges and cleanup
barriers. This supplies one independent obligation for future I4 stage2.
The LLVM optimizer does not yet consume this proof; benchmark gains remain the
previous IR-prototype observations, not gains from this query.

```yaml
spec_ref: "Phase15 rev8 frozen; owned-return-slots-research.md caller freshness research"
files_changed:
  - path: "crates/analyses/src/fresh_result.rs; crates/analyses/src/lib.rs"
    why: "Conservative caller-side freshness query using canonical operand walking."
  - path: "docs/design/owned-return-slots-research.md; docs/status/fresh-result-proof.md"
    why: "Document exact evidence and exclusions before choosing a new private ABI."
invariants_preserved: [existing ABI, existing compiler decisions, Drop points, root publication]
spec_gaps_found: []
tests_added: [fresh initialization, overwrite, address exposure, parameters, branch union, backedge reuse, cleanup barrier]
commands_run:
  - cmd: "cargo test -p analyses --lib"
    result: pass
    note: "273 tests, including independent forward-history comparison on216 CFG/write combinations."
  - cmd: "cargo build -p driver; cargo check --workspace --all-targets; cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: pass
    note: "Exit0; toolchain reported incremental-cache hard-link fallback warnings."
  - cmd: "cargo fmt --all -- --check; check_status.py --self-test; check_status.py"
    result: pass
    note: "Status agrees,1039asserted/74documented check-only/0pending."
  - cmd: "reverify_gaps.py; audit_consolidate.py"
    result: pass
    note: "Full current ledger OPEN3,DRIFT0,REGRESSION0,ok208; audit61phases/755classified gaps/155high/187RC."
  - cmd: "full workspace nextest/native performance"
    result: skipped
    note: "No lowering consumer or emitted-program change; no new performance claim."
metrics_exceeded:
  - rule_id: ENG-3.3
    value: "CFG predecessor scan has four nested control levels."
    justification: "Keep the finite conservative proof explicit; no indirect visitor framework."
  - rule_id: ENG-3.4
    value: "The proof routine exceeds80 lines."
    justification: "Keep CFG reachability, predecessors and first-touch obligations explicit."
open_risks: [query has no lowering consumer, cleanup barriers exclude additional safe cases, callee and GC/ABI proofs remain separate]
```
