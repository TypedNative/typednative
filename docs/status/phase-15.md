# Phase 15 — Storage Analysis — estado de implementação
> Spec: [`phase-15-storage-analysis.md`](../plans/phase-15-storage-analysis.md) · Revision 12 (frozen) · Auditoria: [`docs/audit/phase-15.md`](../audit/phase-15.md) (2026-10-11)

## 1. Estado

Classe (do banner): **Done (with recorded deferrals)**.
- Revisions11/12,2026-11-28: bounded native leaf-call placement removes the
  named-return temporary; broadcast emits one insert plus shuffle. Experimental
  owner destinations admit exactly two positive scalar-array dimensions. The
  completed-result Move uses canonical trivial relocation/bulk transfer, retaining
  roots, flags, Drop and original ABI. Full2418/2418 tests, corpus2310/2310,
  ledgerOPEN3/DRIFT0/REGRESSION0/ok211 and workspace gates pass. Named mat4
  microbenchmarks8.59–80.16x, owners4/16KiB2.04–2.52x, all8blocks per comparison;
  allocation budgets decrease only for the native named-return family. Initial
  owner4k regression and debug CLI costs retained; I4 remains opt-in. Broader
  native-memory/owner-lifetime families deferred. Evidence:
  [native-materialization-aggregate-delivery.md](native-materialization-aggregate-delivery.md).

- Revision10,2026-11-28: `@experimental_opt(dynamic_loop, owner_return_slots)`
  selects existing bounded optimizations by function/method definition. Owner
  slots select callers; global environment1/0 overrides select all/none. Cache
  identities distinguish disabled/selected/global. `@group_attr` expands normal
  attributes, retains existing validation/reflection and canonical formatting;
  E3211/E3212 reject malformed/misplaced requests/groups. Native test elision
  cannot erase these syntax errors, including imported modules. Manual03 updated.
  Bounded optimization safety, ABI and default unannotated behavior are unchanged.
  Delivery: [experimental-attributes-delivery.md](experimental-attributes-delivery.md).


- Rev 9: bounded opt-in LLVM private destination clones implemented, verified and measured; default off. Original ABI remains available, source resources/roots and cleanup preserved. Full nextest2345/2345 and experimental corpus2302/2302 pass. Factory4/16KiB gains1.156–1.232x across8/8blocks each; small owners/control outcomes mixed, allocation budgets unchanged. General stage2 and default promotion deferred. Evidence: [owner-i4-llvm.md](owner-i4-llvm.md).

- Rev 8: bounded stdlib Array/POD owner-value returns are implemented, verified and measured with the existing ABI and payload lifecycle. The initial1920-sample negative is retained. Follow-up2x2 compiler ablation, executable-layout restoration and prelude-only relocation controls isolated clock/layout and prepared-state confounds. Corrected1152-sample batches favor placement at n1 by1.753x noGC/2.028x GC and n17 by1.330x/1.612x, all8blocks; large-buffer gains are not established. The expanded A16-15 Drop variant is corrected; forced-GC roots and ownership tests remain valid. Broader owners and true caller destination construction stay separate. Evidence: [owner-return-isolation-delivery.md](owner-return-isolation-delivery.md); original full gates: [ecs-churn-owner-returns-delivery.md](ecs-churn-owner-returns-delivery.md).

- Rev 7: bounded native `vec`/`mat`/`simd`/`mask` and inline-aggregate Copy return placement implemented; targeted storage unit RED/GREEN verified. The existing body-wide exposure/call fences, pointer-free/movable/no-Drop requirement, managed precedence and 64-KiB bound remain intact. Native O0/O2 GC/no-GC allocation/contents/copy-independence and owner-Drop tests pass. Ledger re-verification has no drift/regressions; full corrected-pin gates pass (2301 workspace tests, 2294 directive tests). Paired native-data measurements are recorded in [optimization-1-4-delivery.md](optimization-1-4-delivery.md). No owner return ABI or runtime change.

- Rev 6: bounded fixed-array value-return placement implemented and verified; concrete pointer-free Copy values without Drop/address exposure, 64 KiB per local. Four native O0/O2 GC/no-GC modes and allocation budgets pass. Delivery: [fixed-array-stack-delivery.md](fixed-array-stack-delivery.md). Owner return slots, native allocator growth and I3 remain separate work. The audit bullets below retain their historical context; current executable evidence is in the delivery record.

- Entregue: classificação `Stack + Local`/`Heap + Owned`/`Heap + Traced` (`mir_storage.rs:analyze`), `--explain-memory` (`report.rs:explain_storage`) e E1501 para testemunhas certas de frame-slice (`mir_storage_boundary.rs:check_boundary`).
- Entregue em 2026-10-27 (A15-02/A15-03): `mir_storage::apply` grava `ResolveStorage`/`Alloc` no MIR (visível em `--emit-mir`); os dois backends consomem `Heap+Owned` para todo local escapante (pequeno ou com ponteiro; bloco `tn_alloc` descriptor-less, varredura conservadora) e `Heap+Traced` de um `managed` não-handle (bloco `tn_alloc_desc` + descritor de tipo). Sem `Region` nem `Static`; `StorageReason` é `String`.
- Divergências: tamanho estático não consultado; N1500 ausente; P1500 emitido como P1900; ordem de decisão real difere de §5.1/§11.1 (carve-out da Fase 27).
- Pendente (severidade alta): `Stack + Local` herda escapes sub-aproximados da Fase 14 (callee externo/indireto, construtores).
- Decisão do usuário: ESPEC VENCE; a spec não foi corrigida na conversão.

## 2. Achados da auditoria

<!-- rc:begin (generated by scripts/audit_consolidate.py) -->

**Causas-raiz** (de `docs/ledger/ROOT_CAUSES.md`; mapa em `docs/ledger/rc_map.tsv`):

| RC | Causa | Gaps desta fase |
|---|---|---|
| RC-05 | Escape/alias não conservador | A15-01 |
| — | sem causa-raiz atribuida | A15-03, A15-04, A15-07, A15-05, A15-06, A15-02, A15-08 |

<!-- rc:end -->

- Veredictos: OK 8, PARTIAL 5, DEVIATES 4, MISSING 5, UNTESTED 1, DEFERRED 1 (total 24 regras).
- Banner (verificação, §3 da auditoria):

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "`Stack + Local` and `Heap + Owned` classification landed" | verdadeira | `mir_storage.rs` + 9 unit |
| "`--explain-memory` landed" | verdadeira (formato), snapshot não | `report.rs`, `explain_memory.tn` |
| "E1501 landed (certain frame-slice witnesses...)" | verdadeira | `mir_storage_boundary.rs` + testes |
| "nested/projection provenance stays Phase 23" | verdadeira | cabeçalho de `mir_storage_boundary.rs` |
| "`Heap + Region` selection deferred" | verdadeira | sem ramo Region |
| (implícita) "MIR rewritten; `apply_storage`" | **falsa/ausente** | `Stmt::Alloc/ResolveStorage` sem produtor |

- Gaps (docs/ledger/GAPS.md; severidade alta primeiro):
  - **A15-01** (alta, impl-defect) — `Stack + Local` concedido a locais cujo escape foi sub-estimado pela fase 14 (callee externo/indireto, construtores) — decisão incorreta reportada em `--explain-memory` e base de E1501 — regras: P15.5.1b / P14.5.1f-g; dono: analyses/mir_escape
  - **A15-03** (média, impl-defect) — Tamanho estático não consultado para Stack+Local — **corrigido 2026-10-27**: limite de 64 KiB; `tests/storage/large_frame_local.tn` — regras: P15.5.1b; dono: analyses
  - **A15-02** (média, plan-defect) — Decisão de storage não é escrita no MIR nem consumida por codegen/drops (`apply_storage`, `Alloc/ResolveStorage` mortos) — **corrigido 2026-10-28**: MIR escrito; `Heap+Owned` (todo local escapante) e `Heap+Traced` de um `managed` não-handle consumidos pelos dois backends; `tests/storage/escaping_owned_*` + 100/100 por backend — regras: P15.3.4, 5.4; dono: mir/analyses/codegen
  - **A15-04** (média, test-missing) — `--explain-memory` sem snapshot completo; razões genéricas — regras: P15.5.5; dono: tests/storage
  - **A15-07** (baixa, design-open) — Sem `Static` location — regras: P15.3.1; dono: docs
  - **A15-05** (baixa, spec-defect) — Ordem §5.1/§11.1 stale (carve-out Fase 27 não registrado) — regras: P15.5.1e; dono: docs
  - **A15-06** (baixa, spec-defect) — N1500 ausente; P1500 vs P1900 — regras: P15.7.2-3; dono: docs

## 3. Regras

| ID | Veredicto | Código | Teste |
|---|---|---|---|
| P15.3.1 | PARTIAL | `Location{Stack,Heap}`, `Lifetime{Local,Owned,Traced}` (l.19-29) — sem `Static`, sem `Region` | — |
| P15.3.2 | DEVIATES | `reason: String` + `fallback: bool` (l.40-46) — razão livre, sem enum, sem `EscapesThrough(kind)` | — |
| P15.3.3 | OK | `StorageEntry` (l.32-47) com `function` extra | — |
| P15.3.4 | OK | `mir_storage::apply` grava `ResolveStorage`/`Alloc` no MIR (visível em `--emit-mir`); `Heap+Owned` é consumido pelos dois backends | `tests/drop/heap_owned_overwrite_drop.tn` |
| P15.4.1 | DEVIATES | `analyze(mir, escape, check)` (l.50); **não usa liveness, access, alias** | — |
| P15.4.2 | OK | `mir_storage::apply(mir, entries)` grava as decisões; o pipeline aplica antes do `--emit-mir`/codegen | `apply_storage_*` (unit) |
| P15.4.3 | OK | temporários `$` pulados exceto closures (l.62); ordem por corpo/local; sem `HashMap` na saída — sem teste de determinismo dedicado | — |
| P15.5.1a | OK | l.87-93; `explicit_managed_is_not_a_fallback` l.219; `tests/storage/managed_explicit.tn` | `tests/storage/managed_explicit.tn` |
| P15.5.1b | PARTIAL | l.102-108 só testa `!escaping`; **tamanho não consultado** — invariante 2 meio-cumprida; `frame_bounded_local_is_stack` l.192 | — |
| P15.5.1c | PARTIAL | l.116-122: qualquer escapante não-closure vira Owned; sem teste de "não alcançável por >1 owner" (alias) nem "closure capturada por escapante" — `returned_local_is_heap_owned` l.180. Rev 5 (2026-11-20, §5.1a, `P15.5.1g`): a plain `Copy` aggregate (tuple/struct/enum of scalars and `string`) is also copied out of the frame, so a forwarded `Err(e)` or a returned `Copy` struct costs no `tn_alloc` (`is_plain_copy` in `mir_storage.rs`; `tests/storage/copy_enum_forward_no_alloc.tn`, `explain_memory.rs::a_forwarded_copy_enum_is_not_heap_allocated`, unit tests `a_returned_plain_copy_aggregate_is_stack_not_heap` and `a_returned_array_holding_struct_is_still_heap_owned`). | — |
| P15.5.1d | DEFERRED | sem ramo; fase 21 `RegionEnter/Exit` existe mas storage não escolhe `Region`; E2101 em `tests/regions/region_escape.tn` — banner declara | `tests/regions/region_escape.tn` |
| P15.5.1e | DEVIATES | ordem do código: `explicit` → `handle_owner` (carve-out Phase 27, SPEC-GAP no comentário l.80) → `!escaping` → closure traced → Owned (l.87-123) — decisão "traced" por closure/handle, não pelo último `else`; spec §5.1/§11.1 stale | — |
| P15.5.1f | OK | l.84-86,94-101; `owned_class_handle_is_heap_traced_fallback` l.230, `struct_with_class_field_owner...` l.273, `read_borrow_of_handle_stays_frame_bounded` l.288 — fora da spec 15 | — |
| P15.5.3 | PARTIAL | `mir_storage_boundary.rs:check_boundary` l.46: só quando provado frame-slice flui para objeto Traced escapante; cabeçalho lista exclusões (aninhamento, projeção, closures, ponteiros) — `tests/storage/e1501_*` (8) | — |
| P15.5.4 | OK | `Heap+Owned` (todo local escapante; bloco `tn_alloc` descriptor-less + representação indireta) e `Heap+Traced` de um `managed` não-handle (bloco `tn_alloc_desc` + descritor); `Region`/`Static` sem seleção (A15-07) | `tests/storage/escaping_owned_{small,callfield,borrow}.tn`, `large_frame_local.tn`, `managed_traced_block.tn` |
| P15.5.5 | PARTIAL | `report.rs:explain_storage` l.12-23 imprime name/type/access/location/lifetime/reason; teste `tests/storage/explain_memory.tn` só `expect-stdout: location: heap/stack` (substring) — sem snapshot completo; reason sem mecanismo (phase-14 P14.5.5); `static` inexistente | `tests/storage/explain_memory.tn` |
| P15.6.1 | OK | uma `StorageEntry` por local (l.125) | — |
| P15.6.4 | OK (inspeção) | `mir_storage.rs` não toca MIR — sem teste | — |
| P15.7.1 | OK (escopo certo) | `mir_storage_boundary.rs:355,374`; `tests/storage/e1501_borrowed_slice_escape.tn`, `e1501_class_handle_slice_escape.tn`, `e1501_managed_slice_escape.tn`, `e1501_managed_slice_view.tn`; clean: `e1501_non_escaping_slice_clean`, `e1501_scalar_copy_clean`, `e1501_traced_referent_clean` | `tests/storage/e1501_borrowed_slice_escape.tn` |
| P15.7.2 | MISSING | `rg N1500 crates` vazio; `--explain-memory` imprime direto em stdout | — |
| P15.7.3 | DEVIATES | emitido como **P1900** (`report.rs:49`), código da fase 19 | — |
| P15.8.1 | OK | `mir_storage.rs:192,180` | — |
| P15.8.2 | MISSING | nenhum teste de tamanho | — |
| P15.8.3 | UNTESTED |  | — |

## 4. Diagnósticos

| Código | Declarado (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E1501 | §5.3, §7 | `mir_storage_boundary.rs:355,374` | `tests/storage/e1501_*.tn` (4 fail + 4 clean) | OK (escopo parcial declarado) |
| N1500 | §7 | nunca | — | MISSING |
| P1500 | §7 | nunca (usa P1900) | — | MISSING / renomeado |
| P1900 | (fase 19) | `report.rs:49` | `tests/storage/fallback_explained.tn` | órfão desta spec |
| E2001 | (fase 20) | `report.rs:36` | `tests/storage/strict_*.tn` | órfão desta spec |

## 5. Mapa de implementação (informativo)

- Decisão: `crates/analyses/src/mir_storage.rs` (`analyze` l.50; `Location{Stack,Heap}`, `Lifetime{Local,Owned,Traced}`, `StorageEntry` l.32-47).
- Boundary: `crates/analyses/src/mir_storage_boundary.rs` (`check_boundary` l.46, `render_e1501` l.352).
- Relatório: `crates/analyses/src/report.rs` (`explain_storage` l.12, `emit_storage_policy` l.32); pipeline `crates/driver/src/pipeline.rs:1012-1038`.
- Escape (entrada): `crates/analyses/src/mir_escape.rs`; nós sem produtor: `crates/mir/src/data.rs:845-849` (`Stmt::Alloc`, `ResolveStorage`).
- Exemplo sugerido (não verificado): `tests/storage/explain_memory.tn` com `--explain-memory` e saída completa.

## 6. Incrementos

_(a spec não define incrementos I1…In para esta fase)_

## 7. Movido da spec

### Banner — Implementation status (cabeçalho original)

~~~~text
> **Implementation status:** Done (with recorded deferrals) — `Stack + Local` and `Heap + Owned` classification plus `--explain-memory` landed; E1501 managed→local rejection landed (certain frame-slice witnesses: managed views and constructed aggregates; nested/projection provenance stays Phase 23); `Heap + Region` selection deferred.
~~~~

## 8. Histórico de revisões

### Rev 7 implementation handoff (2026-11-26)

The following is the historical agent handoff, including interim failures. Final
parent validation supersedes its pending items: workspace 2301/2301, directive
corpus 2294/2294, all applicable gates pass on compiler 52085ee6. Full evidence:
[optimization-1-4-delivery.md](optimization-1-4-delivery.md).

```yaml
spec_ref: "Phase 15 rev 7, frozen, P15.5.1h / section 5.1b"
files_changed:
  - path: crates/analyses/src/mir_storage.rs
    why: "Extend the existing bounded type predicate; storage placement and fence regressions."
  - path: crates/analyses/src/mir_storage/array_copy.rs
    why: "Document the native extension; retain the existing property and body fences."
  - path: crates/driver/tests/native_copy_returns.rs
    why: "Execute real allocation and value assertions at O0/O2 in GC/no-GC modes."
  - path: tests/storage/native_copy_value_return.tn
    why: "Factory, mat/SIMD/mask/nested/enum/tuple copies, address and call exposure, exactly-once Drop owner control."
  - path: docs/plans/phase-15-storage-analysis.md
    why: "Authorized revision 6 to 7 normative extension after parent's CHANGELOG-first entry."
  - path: docs/status/phase-15.md
    why: "Record bounded implementation and pending parent validation."
invariants_preserved: [plain_Copy_rule, pointer_free, concrete, movable, no_Drop, address_pin_view_capture_call_fences, scalar_call_arguments, owned_return_only, managed_precedence, 64_KiB_per_local, owner_return_ABI, allocator_routing, destruction_points]
spec_gaps_found: []
tests_added: [native_copy_returns_are_stack_without_alloc_stmts, native_copy_return_aggregates_and_scalar_calls_are_stack, native_copy_returns_keep_exposure_and_owner_fences, native_copy_returns_preserve_values_without_allocations]
commands_run:
  - cmd: "CARGO_TARGET_DIR=target/optimization1-analyses cargo test -p analyses native_copy_returns_are_stack_without_alloc_stmts -- --nocapture"
    result: pass
    note: "RED first: vec4 was Heap+Owned; GREEN after predicate extension."
  - cmd: "CARGO_TARGET_DIR=target/optimization1-analyses cargo test -p analyses mir_storage::tests -- --nocapture"
    result: pass
    note: "33 storage tests passed."
  - cmd: "CARGO_TARGET_DIR=target/optimization1-analyses cargo test -p analyses"
    result: fail
    note: "262 passed; mir_loops::memory::tests::direct_slices_of_fresh_owners_and_fixed_arrays_are_proven failed in shared loop-memory work outside this change's ownership."
  - cmd: "reports/optimization-1-4/tn-baseline.exe check tests/storage/native_copy_value_return.tn"
    result: pass
    note: "Pinned baseline accepts the fixture after unsupported matrix/mask indexing and native-lane stores were replaced with existing operations."
  - cmd: "CARGO_TARGET_DIR=target/optimization1-analyses cargo test -p analyses mir_storage::tests -- --nocapture (final retry)"
    result: fail
    note: "Concurrent edits block compilation: E0026 TupleField has no base field in mir_loop_origins.rs:67 and mir_loop_memory.rs:134. Earlier 33-test pass predates two additional pin/raw-pointer negative cases; those need the parent rerun."
  - cmd: "rustfmt --edition 2021 crates/analyses/src/mir_storage.rs crates/driver/tests/native_copy_returns.rs; git diff --check (owned tracked files)"
    result: pass
    note: "Only assigned Rust files formatted; whitespace check clean."
metrics_exceeded: []
open_risks: ["Parent must build/execute native_copy_returns and fixed_array_stack, run full gates/status/gap checks and native_data benchmarks; no end-to-end allocation success claimed by this handoff."]
```

### Banner — Revision (cabeçalho original)

~~~~text
> **Revision:** 1 (frozen)
~~~~

