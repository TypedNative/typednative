# I4 experimental LLVM owner destinations

2026-11-27; parent aa682e11; uncommitted. Default remains off.

```yaml
spec_ref: "Phase15 rev9, frozen, section5.1d (P15.5.1j)"
files_changed:
  - path: "crates/analyses/src/mir_storage/construction/receipt.rs"
    why: "Canonical replay, narrow layout admission and exact final body/generation receipts, including NaN bits."
  - path: "crates/analyses/src/mir_storage/construction.rs; construction/destination.rs; owner_return.rs"
    why: "Expose the receipt and reuse canonical stack/provenance facts."
  - path: "crates/codegen-llvm/src/owner_slots.rs; lib.rs; body.rs; runtime.rs"
    why: "Narrow backend plans, internal void+out clones, redirected POD writes and call sites."
  - path: "crates/driver/src/pipeline.rs; build_analysis.rs"
    why: "Opt-in replay and final validation; versioned cache mode; unchanged default fast frontend."
  - path: "crates/analysis/tests/owner_construction.rs; crates/driver/tests/owner_destination_codegen.rs"
    why: "Final-generation rejection, native roots/overwrite, mode/cache parity and exclusions."
  - path: "docs/plans/CHANGELOG.md; phase-15-storage-analysis.md; README.md; docs/IMPLEMENTATION_PLAN.md"
    why: "CHANGELOG first, frozen revision9 contract and synchronized status."
  - path: "docs/design/owned-return-slots-research.md; docs/status/phase-15.md; AGENTS.md"
    why: "Separate delivered bounded experiment from general stage2; record both ledger runs."
  - path: "docs/plans/owner-destination-llvm-plan.md; projects/performance/owner_slots/"
    why: "Implementation sequence and same-compiler reproducible benchmark/report."
invariants_preserved:
  - "Original value-return definitions and public/foreign ABI retained; internal clones only."
  - "Only proven fresh result temporary binds output; named owner overwrite and Drop commit unchanged."
  - "Primitive POD output fields only; other resource source locals and flags remain distinct GC roots."
  - "No new noalias/sret LLVM attributes, I3 free, RC, allocator or class policy."
  - "Final bodies and generation must equal canonical replay; no stale-generation refresh or persisted receipt."
  - "Default/debug/shared/non-x86_64 retain original path; frozen C backend only built."
spec_gaps_found: []
tests_added:
  - "Receipt final body and generation mutation refusal; NaN payload RED/GREEN unit."
  - "Raw LLVM clone/call shape, original definitions and removed POD/returned allocas."
  - "16 native O0/O2 GC/noGC mode-switch executions, forced GC after partial POD initialization, loops and overwrite."
  - "Native counts12 allocations, noGC12 frees, GC explicit0; all output fields verified."
  - "Fresh/cache native text parity, debug/shared fallback, existing target/function-item diagnostics retained."
commands_run:
  - cmd: "cargo build --workspace"
    result: "pass"
    note: "build.exit0; includes frozen C. Final compiler SHA256 25004d886e8b242728213ee9b6a99fa7568212a5c5a76695ebd44e2842ddd51c."
  - cmd: "cargo check --workspace --all-targets"
    result: "pass"
    note: "check.exit0."
  - cmd: "cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: "pass"
    note: "clippy-final2.exit0."
  - cmd: "cargo fmt --all -- --check"
    result: "pass"
    note: "fmt.exit0."
  - cmd: "cargo test --workspace --doc"
    result: "pass"
    note: "doc.exit0."
  - cmd: "cargo nextest run --workspace --no-fail-fast -j16"
    result: "pass"
    note: "2345/2345,0skipped,675.277s; TN_TEST_JOBS8, default mode0, explicit experimental subprocess cases."
  - cmd: "TN_EXPERIMENTAL_OWNER_SLOTS=1 reports/owner-i4/tn-final.exe test tests"
    result: "pass"
    note: "Experimental LLVM corpus2302/2302; corpus-mode1.exit0."
  - cmd: "python scripts/reverify_gaps.py --tn reports/owner-i4/tn-final.exe"
    result: "pass"
    note: "Both modes0/1 separately: OPEN3,DRIFT0,REGRESSION0,ok208; ledger.exit0 and ledger-mode1.exit0, recorded in AGENTS."
  - cmd: "python scripts/audit_consolidate.py"
    result: "pass"
    note: "audit.exit0:61phases/755classified/155high/187RC."
  - cmd: "python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: "pass"
    note: "1039asserted/74check-only/0pending; revision/prose manually checked."
  - cmd: "python projects/performance/owner_slots/run.py build; measure (see README for arguments)"
    result: "pass"
    note: "Fresh final2:40binaries,240functional,40mutation rejections,1280stock samples.109hashes and40summary rows independently reloaded/recomputed from raw logs."
metrics_exceeded:
  - rule_id: "ENG-3.4"
    value: "Receipt::capture approximately94lines; admission combines layout and per-field checks."
    justification: "Keep conservative domain admission in one readable sequence; no second canonical-pass implementation. Manually reviewed; not a quantitative gate."
open_risks:
  - "Default promotion and general stage2 remain deferred. Actual native validation is Windows x86_64."
  - "128byte and controls are mixed; size48 identical native control still varies. No ECS or cross-language throughput claim."
  - "Receipt replay copies MIR and reruns analyses in experimental frontend; compile-time overhead not benchmarked."
  - "Receipt is conservative session-local text plus float-bit identity, not a stable serialization protocol."
  - "Debug/shared/other targets, nested/native/mask layouts, early/Result returns and custom Drop excluded."
  - "Concurrency and broader alias families not established by this bounded study; no external owned registry introduced."
```

The implemented path constructs eligible POD ranges directly in the caller's
fresh result storage. Source resource locals stay alive across allocations until
the original transfer flags execute. Only the returned aggregate aliases output;
it never coalesces the resource source headers. The caller still moves the
complete temporary into a named destination through existing overwrite handling.

The internal clone returns void with an aligned output pointer. It retains no
new noalias promise. Original functions remain emitted, and unsupported calls
keep the old ABI. Mode/version cache keys prevent mixing experiment output;
O0 native .text differs for the eligible case and matches on each mode rebuild.
The benchmark's no-POD48 control has identical .text in all4 memory/kind pairs.

Factory4/16KiB ratios are1.156–1.232x, favorable in8/8 blocks each. Size128
ranges0.966–1.060x; policy1 controls0.880–1.105x overall. Allocation budgets are
unchanged3 events per3frames. Full40row table and methodology:
[results](../../projects/performance/owner_slots/RESULTS.md).

Raw execution records are under `reports/owner-i4/`; benchmark manifests/logs
under `projects/performance/owner_slots/target/final2/`. Code pin stayed unchanged
through final correctness gates and timing. Independent read-only static review
found no established important P1/P2 issue; it did not independently execute tests.
Parent separately checked raw data, hashes, block orders, checksums and summaries.

Failure evidence is retained: initial stub/NaN RED tests; native tests initially
assumed unsupported ordinary function pointers and AArch64 FFI were accepted,
and used the wrong target option. Final exclusions assert existing E4924/E4909;
no diagnostic was relaxed. The first native-cache case also exposed a mistaken
Owned-only parameter admission; scalar read-by-value is now admitted per the
rev9 contract while write parameters remain excluded. Initial benchmark final1
incorrectly expected0 allocations at n0; the unchanged reference requires3.
Fresh final2, full final-pin tests and logs supersede those failed attempts.

No commit, merge or push in this continuation. Existing unrelated worktree
changes remain outside this scoped experiment. The benchmark directory follows
the repository's /projects ignore rule; its source/report files exist locally
and require explicit inclusion in a later authorized scoped commit.
