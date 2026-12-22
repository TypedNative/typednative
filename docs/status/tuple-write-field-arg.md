# WRITE-TUPLE-FIELD-ARG delivery

Baseline: `0fb8f2ff` (2026-11-30). This enforces existing place and access rules; no normative specification or phase status changed.

```yaml
spec_ref: "Phase11 rev7, Phase12 rev3, Phase17 rev5, Phase08 rev20, Phase29 rev9 section5.1; frozen"
files_changed:
  - path: crates/mir/src/lower.rs
    why: Bind tuple components and projected parents as original storage, including captured/global parents.
  - path: crates/mir/src/data.rs
    why: Document constant tuple indices on the existing AccessIndexRef form.
  - path: crates/codegen-llvm/src/body.rs
    why: Address a tuple component through the actual slot using LLVM struct GEP.
  - path: crates/hir/src/escape.rs
    why: Follow explicit write argument wrappers when inferring mutation and reference captures.
  - path: crates/analyses/src/mir_access.rs
    why: Distinguish static tuple components, check unregistered projected handles, and unify global/capture argument roots.
  - path: crates/pretty/src/expr.rs
    why: Keep adjacent numeric field tokens separate so the nested tuple regression fixture round-trips.
  - path: crates/pretty/src/lib.rs
    why: Add a parser/printer round-trip regression for marked and parenthesized nested tuple fields.
  - path: crates/driver/tests/codegen.rs
    why: Run the positive fixture at O0/O2 with GC and without GC.
  - path: tests/access/write_tuple_field_argument.tn
    why: Check direct/nested/struct/array/global/captured arguments, disjoint components and exact destructor output.
  - path: tests/access/write_tuple_field_argument.expected
    why: Assert mutations and one destructor invocation with the final stored value.
  - path: tests/access/write_tuple_argument_conflict.tn
    why: Reject duplicate local and nested field write arguments.
  - path: tests/access/write_tuple_storage_conflict.tn
    why: Reject duplicate global and captured write arguments independently.
  - path: tests/access/write_tuple_read_argument.tn
    why: Preserve E1001 for a tuple component containing a read-only slice.
  - path: docs/ledger
    why: Close the original gap and add explicit write capture, nested alias and numeric-token formatter guards.
  - path: AGENTS.md
    why: Record each ledger replay and its tested snapshot.
  - path: docs/status/tuple-write-field-arg.md
    why: Record acceptance evidence and limits.
invariants_preserved:
  - No representation offsets computed outside canonical LLVM aggregate layout.
  - Static tuple indices are typechecked before MIR; dynamic array indices retain bounds and conservative overlap checks.
  - Writes use original storage; binding a projected argument does not create an owning value or a second Drop obligation.
  - Read-only slice components cannot be lent as write arguments.
  - Non-escaping mutated captures borrow their enclosing storage; escaping capture policy is unchanged.
  - No C backend feature, TLS provider, application timestamp or normative status changes.
spec_gaps_found: []
tests_added:
  - Four directive fixtures and one expected output sidecar under tests/access.
  - write_tuple_field_argument_preserves_storage_gc_and_no_gc (four native executions).
  - Ledger guards WRITE-TUPLE-FIELD-ALIAS, WRITE-TUPLE-CAPTURE-ARG and FMT-TUPLE-NUMERIC-FIELD.
  - pretty tests::nested_numeric_fields_keep_their_token_boundary (failed before, passes after).
commands_run:
  - cmd: cargo test -p driver --test codegen write_tuple_field_argument_preserves_storage_gc_and_no_gc -- --exact
    result: pass
    note: Four O0/O2 x GC/no-GC native runs; mutation, disjointness and exact Drop output match.
  - cmd: target/debug/tn.exe test tests/access
    result: pass
    note: 140/0 on the current source using the same compiler implementation before freezing.
  - cmd: target/tuple-write-arg/tn-delivery.exe test tests
    result: pass
    note: 2389 passed, 0 failed; corpus-delivery.log/.exit.
  - cmd: python scripts/reverify_gaps.py --tn target/tuple-write-arg/tn-delivery.exe
    result: pass
    note: OPEN=6 DRIFT=0 REGRESSION=0 ok=238; ledger-delivery.log/.exit.
  - cmd: python scripts/audit_consolidate.py
    result: pass
    note: exit0; phases=61 gaps=762 alta=159 diag_rows=81 status_blocks=0 rc_mapped=194.
  - cmd: cargo build --workspace
    result: pass
    note: Includes the frozen codegen-c crate; build-delivery.log/.exit.
  - cmd: cargo check --workspace --all-targets
    result: pass
    note: check-delivery.log/.exit.
  - cmd: cargo clippy --workspace --all-targets --all-features -- -D warnings
    result: pass
    note: clippy-delivery.log/.exit; no warnings introduced.
  - cmd: cargo test --workspace --doc
    result: pass
    note: doctests-delivery.log/.exit.
  - cmd: cargo fmt --all -- --check
    result: pass
    note: rustfmt-delivery.log/.exit.
  - cmd: python scripts/check_status.py --self-test; python scripts/check_status.py
    result: pass
    note: All parser checks pass; phase banners, index and roadmap agree.
  - cmd: cargo nextest run --workspace --no-fail-fast --test-threads 8
    result: fail
    note: 2693 passed, 2 failed, 1 skipped in 955.473s before the formatter correction. Both failures were formatter round-trips of the new nested tuple fixture. No compiler/runtime/TLS test failed; nextest-final.log/.exit.
  - cmd: cargo test -p pretty
    result: pass
    note: 24/24, including the failed whole-corpus pretty round-trip and new numeric field regression; pretty-green.log/.exit.
  - cmd: cargo test -p driver --test fmt
    result: pass
    note: 7/7 in 85.49s, including the failed corpus idempotence sweep; fmt-delivery.log/.exit.
  - cmd: cargo test -p driver --test codegen write_tuple_field_argument_preserves_storage_gc_and_no_gc -- --exact
    result: pass
    note: Repeated on the delivery compiler after the formatter correction; four O0/O2 x GC/no-GC runs; focused-delivery.log/.exit.
  - cmd: python target/tuple-write-arg/benchmark_compare.py build/run
    result: pass
    note: ENG-5.2 stock ECS suite, 10 workloads in GC/no-GC modes, 2 warmups and 5 randomized paired samples per version. All 20 outputs match; one confirmatory replay retains both result sets.
  - cmd: python target/tuple-write-arg/compare_benchmark_ir.py
    result: pass
    note: 20/20 emitted LLVM modules have identical runtime code and optimization metadata after debug stripping and identified type name normalization.
metrics_exceeded:
  - rule_id: ENG-3.4
    value: "bind_place_by_ref 87 -> 132 lines; arg_place 56 -> 86; check_call_argument_accesses 96 -> 108"
    justification: "Each remains one coherent place-binding or conflict operation. Existing shared MIR and layout helpers are reused; no dispatch hierarchy or unrelated refactor was added."
  - rule_id: ENG-3.1/ENG-3.2/ENG-3.3/ENG-3.6
    value: "Manual review; touched lowering/backend/analysis functions and files already exceed several complexity/size targets."
    justification: "New branches directly model tuple places and stable storage roots; existing compiler passes remain in their owning modules. Independent review checked connected capture, alias, indirection and layout paths."
open_risks:
  - The six unrelated open ledger gaps remain outside this correction.
  - The full workspace run predates the formatter-only correction; both failing suites and all affected formatter tests passed on delivery sources. No second whole-workspace run is claimed.
```

## Reproduction and functional acceptance

The initial compiler (`target/tuple-write-arg/tn-before.exe`, SHA256 `db6357ff140a9a1742fbf8e013c1c2e1d76c7d8cfb87166afb5c3cb84c41b489`) prints `2` for the original probe in GC and no-GC builds; the corrected compiler prints `3`. The initial multi-shape fixture also left every projected value unchanged in both modes. The explicit-write capture probe prints `2` before the correction and `3` afterwards; the nested duplicate-loan probe is accepted before and rejects E1102 afterwards. Evidence is in `target/tuple-write-arg/*before*`, `red-*-output.log`, `focused.log`, and the ledger logs.

The frozen pre-formatter compiler is `target/tuple-write-arg/tn-final.exe`, SHA256 `211abca5f9da4db4f0d64cc7db5b095356a78acb19af911c53b6ce5d8dd4ef18`. `source-manifest.json` records 3,944 compiler/test input hashes (SHA256 `38027649cfb5c0214010d7181ac05dda84a09df1883fc436d54289041223961d`); this is the pre-formatter snapshot, superseded by the separate delivery manifest below. The intermediate replay (`tn-after.exe`, `cca32675...`) was followed by the global/capture argument-root correction; its corpus and interrupted nextest are not final acceptance.

## Delivery compiler and gate replay

The nested tuple case exposed a formatter defect: `pair.1 .0` was printed as `pair.1.0`, which the lexer reads as a floating token. The fixture was retained. The minimal printer correction keeps a space between consecutive numeric projections, and a focused round-trip unit test fails before/passes after the correction. This enforces Phase29 section5.1 without a normative spec change. No existing test was weakened.

`target/tuple-write-arg/tn-delivery.exe` SHA256: `0667e473fa9c88dc7179bec0bcd07388d332811d9e3acec5d606cf0d5f795cc5`.
`source-manifest-delivery.json`: 3,944 input files, SHA256 `317e478656fd5bad75c7e4a836471e27c0a9473ac995aa44318f0600c585c6ba`.

All other 2,693 tests in the full run passed, including public client/server TLS in GC/no-GC modes, explicit application-time expiration/not-yet-valid cases, native timestamp/ownership/record bounds and TLS metrics. The two formatter failures were replayed successfully after the correction. The initial frozen compiler, intermediate ledger runs and full-run failure logs remain beside the delivery results in `target/tuple-write-arg`.

Delivery corpus: **2389 passed, 0 failed**. Ledger: **OPEN=6, DRIFT=0, REGRESSION=0, ok=238**; audit exit0. Build/check/clippy/doctests/rustfmt/status were rerun successfully after the formatter correction. The frozen delivery compiler and source manifest are retained with the logs.

## ENG-5.2 performance

The versioned stock ECS suite was built with `-O2 --backend llvm`, adding `--no-gc` for the second mode, against the frozen baseline and delivery compilers. Each of the 20 cases used two warmups and five randomized paired measurements; outputs match in every case.

Short work-time medians initially ranged from 0.888 to 1.258 times baseline. A confirmatory paired replay ranged from 0.869 to 1.130. The largest initial slowdowns reversed: GC transform-place 1.258 -> 0.995; GC query-PVP 1.170 -> 0.917; no-GC query-PVP 1.195 -> 0.887; no-GC transform-copy 1.140 -> 0.869. No throughput improvement is claimed.

ENG-5.2 justification: all **20/20** emitted LLVM modules have identical runtime code and optimization metadata after `opt --strip-debug` and alpha-renaming identified type names. No instruction, function, optimization annotation or runtime operation was normalized away. Thus the stock suite has no added generated runtime work; the observed sub-100ms timing variation does not establish a throughput regression caused by this correction. The new tuple mutation cases assert corrected behavior rather than comparing against the baseline's wrong result.

Raw evidence: `benchmark/inventory.json` (compiler hashes), `results-initial.json`, `results.json`, all emitted `.ll` files, `nondebug-ir-comparison.json`, `benchmark-run-initial.log`, `benchmark-run-confirm.log` and `benchmark-ir.log`, under `target/tuple-write-arg`.

All 3,944 delivery input hashes were rechecked after the gates with no changes. No unresolved test failure remains in the affected suites. The full-workspace run/replay scope is stated above; no second whole-workspace run or publication is claimed.
