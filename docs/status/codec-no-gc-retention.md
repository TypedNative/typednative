# Generic and dynamic codec views without GC

Direct calls now use retention summaries for their exact monomorphized symbol. Interface and virtual calls reuse the existing dynamic-target resolver and require every resolved implementation to prove non-retention. This removes the E2005 rejection from the original generic UTF-8 and erased-codec adapters under no-GC.

The previous summary was keyed only by DefId: a dynamic-reader specialization of Decoder.refill contaminated the concrete Reader specialization. Interface calls also always used the unknown-target fallback. The correction keeps the per-owner union for dynamic dispatch and adds exact-instance summaries for direct calls. A missing body, unknown target or retaining implementation still rejects the view argument. Dynamic receiver retention propagates separately from explicit arguments (formal index zero versus index plus one).

```yaml
spec_ref: "Phase20 rev12 section13 I1/I2; Phase54 rev18; frozen"
files_changed:
  - path: crates/analyses/src/queries/retention.rs
    why: Separate monomorphized direct-call summaries and resolve dynamic targets conservatively, including receiver retention.
  - path: crates/analyses/src/mir_no_gc.rs
    why: Supply type tables to the proof and correct the obsolete diagnostic note.
  - path: crates/driver/src/pipeline.rs
    why: Pass type tables from the compiler pipeline.
  - path: crates/analysis/src/semantic.rs
    why: Pass the same type tables from the semantic frontend.
  - path: crates/analyses/src/db.rs
    why: Update the rewriting-pass generation test call.
  - path: crates/analysis/tests/owner_construction.rs
    why: Update construction ownership test calls.
  - path: crates/driver/tests/codegen.rs
    why: Execute all four original codec fixtures in GC/no-GC rather than expecting E2005 for two cases.
  - path: tests/no_gc
    why: Guard safe dynamic calls, retaining implementations, escaping receivers and unknown closure targets.
  - path: docs/ledger
    why: Register and close two deterministic red/green codec probes.
  - path: docs/status
    why: Record acceptance and reconcile the historical limitation in owning-codec and prepared-provider reports.
  - path: AGENTS.md
    why: Record every completed ledger run.
invariants_preserved:
  - Unknown targets and missing bodies retain arguments conservatively.
  - Any retaining implementation rejects a dynamic view argument, even when the immediate value is a safe implementation.
  - Receiver escape is propagated independently of explicit argument retention.
  - Returned loans remain tied to their original owner; E1103, E0801 and E2510 ownership guards remain unchanged.
  - Raw address exposure and unmanaged stores remain retention sinks.
  - No runtime, stdlib, TLS clock or deadline behavior changes.
  - No normative specification or phase classification changes.
spec_gaps_found: []
tests_added:
  - docs/ledger/probes/IO-CODEC-GENERIC-NO-GC.tn
  - docs/ledger/probes/IO-CODEC-ERASED-NO-GC.tn
  - tests/no_gc/dynamic_view_call.tn
  - tests/no_gc/dynamic_view_retaining_e2005.tn
  - tests/no_gc/dynamic_receiver_retaining_e2005.tn
  - tests/no_gc/unknown_view_call_e2005.tn
commands_run:
  - cmd: cargo test -p driver --test codegen codec_owning_inputs_gc_and_no_gc -- --exact
    result: pass
    note: Red baseline fails E2005; corrected matrix passes75.15s,16 native executions and12 ownership rejection controls across O0/O2 GC/no-GC.
  - cmd: tn test tests
    result: pass
    note: 2406 passed,0 failed.
  - cmd: python scripts/reverify_gaps.py --strict --tn tn-after.exe
    result: pass
    note: Post-fix retry and final Cargo-compiler replay both exit0 with OPEN=5,DRIFT=0,REGRESSION=0,ok=244. Initial sandbox attempt failed on probe scratch permissions and did not complete a run.
  - cmd: python scripts/audit_consolidate.py
    result: pass
  - cmd: cargo build --workspace
    result: pass
    note: Includes frozen codegen-c.
  - cmd: cargo check --workspace --all-targets
    result: pass
  - cmd: cargo clippy --workspace --all-targets --all-features -- -D warnings
    result: pass
  - cmd: cargo test --workspace --doc
    result: pass
  - cmd: cargo fmt --all -- --check
    result: pass
  - cmd: cargo nextest run -p driver --test tls -E test(checked_configuration_gc) --test-threads 1
    result: pass
    note: Portable Perl/JOM provider warmup1/1,112.888s, then the complete suite in the same shell and cache environment.
  - cmd: cargo nextest run --workspace --no-fail-fast --test-threads 8
    result: pass
    note: Complete Windows nextest2708/2708,1 existing ignored benchmark,1132.562s; prepared provider, original application time/deadlines and isolated workspace-local scratch.
  - cmd: python scripts/check_status.py --self-test; python scripts/check_status.py
    result: pass
    note: Shared checkout, including concurrent filesystem status, has agreeing banners/index/roadmap.
  - cmd: ECS20 LLVM and paired runtime comparison
    result: pass
    note: All20 normalized LLVM modules and output signatures match. After the full gate, two warmups and five randomized paired samples per compiler/case give after/before median work-time ratios0.932-1.049; no speedup claimed.
metrics_exceeded:
  - rule_id: ENG-3.4
    value: retention_params grows from 157 to 195 physical lines.
    justification: Keep the existing cohesive monotone retention fixpoint together under ENG-3.0; the new reusable dynamic query is a separate method. Manual review covers unknown targets, receiver indexing, retained stores and closure captures; no automated cyclomatic/cognitive score is claimed.
open_risks:
  - No Linux run was included in this acceptance snapshot. Subsequent std.net/TLS and O0/O2 GC/no-GC codec validation is recorded in docs/status/net-linux-validation.md.
  - Unresolved dynamic targets intentionally remain conservative; this does not permit arbitrary escaping Slice arguments.
```

Acceptance uses committed base `2ead83e3` plus only this correction, copied under `target/codec-no-gc/source`. Concurrent filesystem/AsPath and BOUND-INT-LITERAL-UNCHECKED work is excluded from source, tests and the ledger counts above. It remains untouched in the shared checkout.

Frozen baseline compiler SHA256: `5ff72b5891c72d8349d02822245e9c3fae9be753ef89156539609125a786c384`. Corrected compiler SHA256: `538ac7d4f497315efd9cdd17e70583b20d5f7dcf6b4ae39587508bbb4482b2c1`. The 6881-entry source manifest covers tracked Cargo inputs, crates, tests, vendored provider, benchmark tools and ledger probes (generated scratch/cache files excluded); SHA256 `c3c3e826fd57f9991755d28de95f056bf0e8dff3662205838e51ea482ef8208f`.

Baseline ledger before registering probes: OPEN5/DRIFT0/REGRESSION0/ok242. With both new deterministic open probes: OPEN7/DRIFT0/REGRESSION0/ok242. Both reproduce E2005 without GC, while GC prints65 and102. Corrected no-GC executions print65 and102 as well. The original codec matrix now executes generic UTF-8 and erased Base64 fixtures under both GC modes at O0/O2. Existing exact Drop counters and no-GC allocation balance remain enabled.

Artifacts: `target/codec-no-gc/{matrix-red,matrix-green,corpus,ledger-before,ledger-probes-before,ledger-after-retry,audit-after,build-workspace,check,clippy,doctests,fmt,tls-warmup,nextest}.log/.exit`; benchmark build and measurement files are under the same directory. The first ledger attempt with sandbox scratch permissions is retained as `ledger-after.log/.exit`; it never completed a probe run and is not a regression.

Prepared-provider cache key: `e04c6a91822f7137c132c2baa8a2a61abaad960af78f1790ad90d92cb6426f37`; 346 archive/header/marker hashes and mtimes are recorded in `provider-before-tls.json`. `TN_TEST_SCRATCH` is workspace-local from the start. No TLS deadline or application verification-time substitution is used.

ENG-4.4: the removed E2005 expectations recorded a conservative implementation limitation, not a normative rejection contract. Phase20 rev12 permits owner-backed views when every resolved target proves non-retention. The test now demands exact native output for those same original fixtures in four configurations; all ownership rejection assertions and allocation-balance checks remain.

Final workspace compiler: `target/codec-no-gc/tn-gate.exe`, SHA256 `97a771523c32bce02c68102f6ba9e1bbf0535f369e21394c35d2d11ec8fac971`. The earlier focused compiler was frozen before Rust formatting; the full codec matrix and final ledger use the final Cargo-built compiler. Public TLS uses the frozen focused compiler through `TN_TEST_TN`; both contain the same functional correction. No compiler source changes during the complete gate. All6881 tracked input hashes and all346 prepared-provider hashes/mtimes remain unchanged after the run.

Final ledger replay with the final Cargo-built compiler: exit0, **OPEN=5, DRIFT=0, REGRESSION=0, ok=244** (`ledger-final.log/.exit`); final audit exit0. Full native TLS engine/configuration/metrics/provider tests all pass. No failed gate remains; the single skipped test is the existing manual benchmark.
