# Explicit experimental and grouped attributes — delivery

2026-11-28; parent aa682e11; existing codex/borrow-safety-no-gc worktree.
No commit or merge requested in this continuation.

```yaml
spec_ref: "Phase32rev14, Phase34rev10, Phase15rev10, frozen"
files_changed:
  - path: "crates/parser/src/item.rs"
    why: "Expand grouped attributes with bounded recursion, enclosing source extents, file identity handling and preserved speculative parser state; reject experimental requests before unsupported AST paths discard them."
  - path: "crates/ty/src/tables.rs; crates/ty/src/check/attrs.rs, mod.rs, class_layout.rs"
    why: "Validate named optimization requests and record selected function/method definitions, including generic instance owners."
  - path: "crates/analyses/src/mir_loop_dynamic.rs"
    why: "Filter selected owners before loop discovery without weakening legality."
  - path: "crates/driver/src/pipeline.rs, build_analysis.rs, native_tests.rs"
    why: "Select existing dynamic/owner plans, preserve canonical owner receipt replay, separate cache scopes and prevent native-test filtering from erasing new diagnostics."
  - path: "crates/analysis/src/members.rs, completion.rs; crates/analysis/tests/completion.rs"
    why: "Offer new names and optimization arguments in editor completion/attribute metadata."
  - path: "crates/driver/tests/experimental_attrs.rs; tests/attributes/*.tn and expected sidecars"
    why: "Native, cache, profile, placement, generic/method, source-filtering, parser depth, reflection, layout and formatting regressions."
  - path: "manual/03-declarations.md; phase32/34/15 specs, statuses, CHANGELOG and synchronized indices"
    why: "Document exact syntax, defaults, errors, supported options and retained bounded optimization contracts."
invariants_preserved:
  - "No new optimizer family; no relaxed safety, GC, Drop, alias or public ABI policy."
  - "Unknown library members retain ordinary preservation/strict-checking behavior."
  - "Group expansion is lexical composition, not a named preset or stored reflection marker."
  - "Owner requests select callers; marking a factory does not change every caller."
  - "Environment0 disables including annotations;1 selects globally; otherwise selection is explicit. Unsupported profiles always remain inactive."
  - "Disabled/selected/global modes have separate i4v2/dlv2 cache identities."
  - "Original checked scalar fallback and exact final-MIR proof identity are unchanged."
  - "Frozen C backend still builds and receives no new lowering feature."
spec_gaps_found: []
tests_added:
  - "16 driver integration tests, including every review reproducer and nesting1050."
  - "Editor completion for both attribute names and valid optimization arguments."
  - "8 directive fixtures,3 with exact output sidecars."
  - "Existing dynamic cache test updated for the intentional revision/scope key change; original safety/field assertions retained."
commands_run:
  - cmd: "cargo test -p driver --test experimental_attrs"
    result: "pass"
    note: "final-targeted.exit0,16/16."
  - cmd: "cargo test -p driver --test native_tests"
    result: "pass"
    note: "native-tests.exit0,22/22 before final diagnostic-preservation refinement; final full run recorded below."
  - cmd: "cargo test -p driver --test dynamic_loops --test owner_destination_codegen"
    result: "pass"
    note: "previous-native.exit0,9 dynamic and5 owner regressions; cache scope assertions preserved."
  - cmd: "cargo test -p analysis --test completion experimental_attribute"
    result: "pass"
    note: "completion.exit0,1/1; full workspace covers the remaining completion cases."
  - cmd: "cargo build --workspace; cargo check --workspace --all-targets"
    result: "pass"
    note: "build/final-check.exit0; includes frozen codegen-c."
  - cmd: "cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: "pass"
    note: "final-clippy.exit0; toolchain hard-link fallback warnings retained."
  - cmd: "cargo fmt --all -- --check; cargo test --workspace --doc"
    result: "pass"
    note: "fmt/doctests.exit0."
  - cmd: "python scripts/reverify_gaps.py --tn reports/experimental-attrs/tn-final.exe"
    result: "pass"
    note: "final-ledger.exit0:OPEN3/DRIFT0/REGRESSION0/ok209."
  - cmd: "python scripts/audit_consolidate.py"
    result: "pass"
    note: "final-audit.exit0:61phases/755gaps/155high/187RC."
  - cmd: "tn-final.exe test tests"
    result: "pass"
    note: "corpus.exit0:2310passed,0failed."
  - cmd: "python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: "pass"
    note: "status/status-self.exit0:1042asserted/74check-only/0pending."
  - cmd: "cargo nextest run --workspace --no-fail-fast --test-threads8 --retries1 (finale870)"
    result: "pass"
    note: "delivery-nextest.exit0:2388/2388,499.381s,0skipped,0actual retries. Initiala05 also passed2388/2388."
  - cmd: "tn-delivery.exe test tests"
    result: "pass"
    note: "delivery-corpus.exit0:2310passed,0failed."
  - cmd: "cargo build --workspace; cargo check --workspace --all-targets; cargo test --workspace --doc; cargo fmt --all -- --check (finale870)"
    result: "pass"
    note: "delivery-build/check/doctests/fmt.exit0; includes frozen C."
  - cmd: "cargo clippy --workspace --all-targets --all-features -- -D warnings (finale870)"
    result: "pass"
    note: "delivery-clippy.exit0."
  - cmd: "python scripts/reverify_gaps.py --tn reports/experimental-attrs/tn-delivery.exe; python scripts/audit_consolidate.py"
    result: "pass"
    note: "delivery-ledger/audit.exit0:OPEN3/DRIFT0/REGRESSION0/ok209;61phases/755gaps/155high/187RC."
  - cmd: "python projects/performance/experimental_attrs/verify.py target/delivery (and retained initial/recheck cohorts)"
    result: "pass"
    note: "192CLI observations/6summaries,24raw IR pairs/48optimized modules and immutable inputs/outputs reconciled."
metrics_exceeded:
  - rule_id: "ENG-3.4"
    value: "Existing general attribute validator remains above80lines."
    justification: "New option grammar reuses the canonical validation path; no independent validator or AST attribute representation."
open_risks:
  - "Experimental optimization profitability limits remain unchanged; explicit requests do not guarantee speedup."
  - "Owner requests on the ordinary analysis build path require canonical legacy replay, so those explicit requests may add frontend work."
  - "Formatter intentionally expands groups; there is no named group registry or wrapper reflection metadata."
```

Initial fully tested compiler snapshot: `reports/experimental-attrs/tn-final.exe`, SHA256
`a05c9fe9434ebcc541c9e277d0e3fff8ea3a08c10bab11da60b669ea605c47f8`.

The independent review reproduced three diagnostic-loss cases (unsupported AST
paths; malformed grouped native tests in a root; malformed grouped native tests
in imported modules). RED logs are retained, and the corresponding tests now
pass. Imported filters retain original malformed source so the real loader can
recreate diagnostics with the correct SourceMap. The depth regression also
found speculative parsing retaining recovery state after discarding its error;
both nesting/recovery fields are now restored. No existing assertion was relaxed.

Compatibility preparation independently emits/optimizes16 modules from the old
and new compiler pins,8 pairs across f32/f64, GC/noGC, global feature0/1. All8
raw LLVM pairs match after explicit CLI newline normalization, and expected O2
vector arithmetic remains present only in enabled families. This establishes
compatibility for these inputs, not a new optimization speedup or universal ABI
proof. Sources/scripts/pins/modules are hash-recorded under
`projects/performance/experimental_attrs/target/final/`.

Initial full workspace gate: nextest2388/2388,320.878s,0skipped,0actual retries
(the configured retry budget was1). Initial corpus2310/2310. Final delivery pin
is `reports/experimental-attrs/tn-delivery.exe`, SHA256
`e8708a516241106cf79ddbd6a6f28624248537c25867b26ba40dc3d60c4074cc`.

The final implementation avoids constructing a hash-seeded set for every
ordinary attribute list: only two valid optimization names exist, so a Vec
stays empty/allocation-free until an explicit option is encountered. This
preserves validation/duplicate rules; all16 targeted cases pass again. Clippy
also passes. The newest full gate is recorded below after completion.

Three balanced CLI cohorts preserve192 observations/6 summaries and all
negative results. Initial ECS cost+3.75%/+4.64%; final ECS+0.28%,4/8favorable,
block ratios0.938–1.047, no consistent gain/regression claim. No code-layout
causal isolation or release-compiler performance claim. All24 raw old/new LLVM
pairs (48 optimized modules across repeated cohorts) match after CLI newline
normalization; vector permission and output IR are unchanged on those inputs.
Independent verifiers check each cohort's hashes/raw logs/medians/block orders.
Detailed values: [RESULTS.md](../../projects/performance/experimental_attrs/RESULTS.md).


The exact two new manual code blocks were extracted and compiled/executed with
GC and noGC,4/4native executions, each with exactly one requested guard and
expected output9 or16/9. `reports/experimental-attrs/manual_examples/results.json`
pins the manual/source bytes used. The final small validation-container change
does not change the documented syntax or codegen contracts.


Final completion evidence: final pin2388/2388 workspace tests,2310/2310 corpus,
16/16 feature integrations, workspace build/check/clippy/fmt/doctests, gap/audit
and status/self-test all pass. No runtime process retry was needed. Both manual
snippets were rebuilt/executed again with the final pin in both memory modes,
4/4pass (`delivery-manual.exit0`), exactly one requested guard each. The final
manual/source/compiler hashes are in `manual_delivery/results.json` and
`delivery-source-hashes.json`. Remaining optimizer profitability deferrals are
unchanged; this delivery claims syntax/selection support, not a native speedup.
