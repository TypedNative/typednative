# Auditoria — Phase 15 Storage Analysis

## 0. Cabeçalho
- spec: `docs/plans/phase-15-storage-analysis.md`, Revision 1 (frozen). Banner: "Done (with recorded deferrals) — `Stack + Local` and `Heap + Owned` classification plus `--explain-memory` landed; E1501 managed→local rejection landed (certain frame-slice witnesses ...); `Heap + Region` selection deferred."
- designs: `docs/design/design-adjust.md` §19, §39 (ver `design-design-adjust.md`).
- código verificado: `crates/analyses/src/mir_storage.rs` (`analyze` l.50, testes l.143+), `crates/analyses/src/mir_storage_boundary.rs` (`check_boundary` l.46, `render_e1501` l.352; 9 testes), `crates/analyses/src/report.rs` (`explain_storage` l.12, `emit_storage_policy` l.32), `crates/driver/src/pipeline.rs:1012-1038`, `crates/mir/src/data.rs:845-849` (`Stmt::Alloc`, `ResolveStorage`).
- testes: `tests/storage/*.tn` (35 arquivos; E1501 ×4 compile-fail + 4 clean run-pass; `explain_memory.tn` com `expect-stdout`; E2001 ×3 `strict_*`; E4xxx fora de escopo), 9 unit em `mir_storage.rs`, 9 em `mir_storage_boundary.rs`; `tests/regions/*` (fase 21).

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P15.3.1 | `StorageLocation = Stack|Heap|Static`; `LifetimeStrategy = Local|Owned|Region|Traced` | §3 | PARTIAL | `Location{Stack,Heap}`, `Lifetime{Local,Owned,Traced}` (l.19-29) | sem `Static`, sem `Region` |
| P15.3.2 | `StorageReason` enumerado | §3 | DEVIATES | `reason: String` + `fallback: bool` (l.40-46) | razão livre, sem enum, sem `EscapesThrough(kind)` |
| P15.3.3 | `StorageReport{local,ty,access,decision,reason,span}` | §3 | OK | `StorageEntry` (l.32-47) com `function` extra | |
| P15.3.4 | MIR reescrito: `Alloc{storage=Unresolved}` → `ResolveStorage` + `Alloc` | §3, §5.4 | MISSING | `Stmt::Alloc`/`ResolveStorage` nunca construídos (`rg` só padrões: `mir_ownership.rs:386`, `codegen-*/body.rs`, `verify.rs:73`); decisões não são gravadas no MIR | storage é advisory: alimenta relatório, E2001/P1900 e E1501 |
| P15.4.1 | `decide_storage(body, liveness, access, escape, alias)` | §4 | DEVIATES | `analyze(mir, escape, check)` (l.50); **não usa liveness, access, alias** | |
| P15.4.2 | `apply_storage(body, rewrites)` | §4, §5.4 | MISSING | `rg apply_storage` vazio | banner não afirma, spec exige |
| P15.4.3 | Relatórios cobrem todo binding de usuário; determinístico | §4, §6.5-6 | OK | temporários `$` pulados exceto closures (l.62); ordem por corpo/local; sem `HashMap` na saída | sem teste de determinismo dedicado |
| P15.5.1a | Managed explícito ⇒ Heap+Traced | §5.1 | OK | l.87-93; `explicit_managed_is_not_a_fallback` l.219; `tests/storage/managed_explicit.tn` | |
| P15.5.1b | NoEscape **e tamanho estático** ⇒ Stack+Local | §5.1, §6.2 | PARTIAL | l.102-108 só testa `!escaping`; **tamanho não consultado** | invariante 2 meio-cumprida; `frame_bounded_local_is_stack` l.192 |
| P15.5.1c | Single-owner ∧ drop determinístico ⇒ Heap+Owned | §5.1, §5.2 | PARTIAL | l.116-122: qualquer escapante não-closure vira Owned; sem teste de "não alcançável por >1 owner" (alias) nem "closure capturada por escapante" | `returned_local_is_heap_owned` l.180. Rev 5 (2026-11-20, §5.1a, `P15.5.1g`): a plain `Copy` aggregate (tuple/struct/enum of scalars and `string`) is also copied out of the frame, so a forwarded `Err(e)` or a returned `Copy` struct costs no `tn_alloc` (`is_plain_copy` in `mir_storage.rs`; `tests/storage/copy_enum_forward_no_alloc.tn`, `explain_memory.rs::a_forwarded_copy_enum_is_not_heap_allocated`, unit tests `a_returned_plain_copy_aggregate_is_stack_not_heap` and `a_returned_array_holding_struct_is_still_heap_owned`). |
| P15.5.1d | Região ⇒ Heap+Region | §5.1 | DEFERRED | sem ramo; fase 21 `RegionEnter/Exit` existe mas storage não escolhe `Region`; E2101 em `tests/regions/region_escape.tn` | banner declara |
| P15.5.1e | Fallback Heap+Traced "RequiresTracing" | §5.1 | DEVIATES | ordem do código: `explicit` → `handle_owner` (carve-out Phase 27, SPEC-GAP no comentário l.80) → `!escaping` → closure traced → Owned (l.87-123) | decisão "traced" por closure/handle, não pelo último `else`; spec §5.1/§11.1 stale |
| P15.5.1f | Handle de classe `owner/move` ⇒ Traced (fallback) | (Fase 27 rev 5) | OK | l.84-86,94-101; `owned_class_handle_is_heap_traced_fallback` l.230, `struct_with_class_field_owner...` l.273, `read_borrow_of_handle_stays_frame_bounded` l.288 | fora da spec 15 |
| P15.5.3 | Managed→local ⇒ E1501 (certo, não heurístico) | §5.3, §7, §9.4 | PARTIAL | `mir_storage_boundary.rs:check_boundary` l.46: só quando provado frame-slice flui para objeto Traced escapante; cabeçalho lista exclusões (aninhamento, projeção, closures, ponteiros) | `tests/storage/e1501_*` (8) |
| P15.5.4 | Aplicação por local (stack/tn_alloc/gc_alloc/region) | §5.4 | MISSING/DEFERRED | nenhum `apply`; codegen decide por `needs_drop`/runtime (comentário `mir_drops.rs` cabeçalho) | |
| P15.5.5 | `--explain-memory`: formato §39, ordenado, snapshot | §5.5, §8, §9.3 | OK | `report.rs:explain_storage` imprime name/type/access/location/lifetime/reason, ordenado por `(body path, substs fp, local)`; `tests/storage/explain_memory_snapshot.tn` + `crates/driver/tests/explain_memory.rs::the_explain_memory_report_is_a_stable_snapshot` comparam o relatorio **inteiro, verbatim** para um programa com escalar `Copy`, `string`, struct e handle de classe (as quatro razoes distintas) | cobertura verificada em 2026-11-01 |
| P15.6.1 | Uma decisão por valor | §6.1 | OK | uma `StorageEntry` por local (l.125) | |
| P15.6.4 | Storage não altera access/ownership | §6.4 | OK (inspeção) | `mir_storage.rs` não toca MIR | sem teste |
| P15.7.1 | E1501 | §7 | OK (escopo certo) | `mir_storage_boundary.rs:355,374`; `tests/storage/e1501_borrowed_slice_escape.tn`, `e1501_class_handle_slice_escape.tn`, `e1501_managed_slice_escape.tn`, `e1501_managed_slice_view.tn`; clean: `e1501_non_escaping_slice_clean`, `e1501_scalar_copy_clean`, `e1501_traced_referent_clean` | |
| P15.7.2 | N1500 note de seleção de storage | §7 | MISSING | `rg N1500 crates` vazio; `--explain-memory` imprime direto em stdout | |
| P15.7.3 | P1500 perf note ao promover para traced | §7 | DEVIATES | emitido como **P1900** (`report.rs:49`), código da fase 19 | |
| P15.8.1 | unit: frame-bounded→Stack; retornado→Owned | §8 | OK | `mir_storage.rs:192,180` | |
| P15.8.2 | invariante Stack+Local só com NoEscape+size | §8 | MISSING | nenhum teste de tamanho | |
| P15.8.3 | determinismo (duas execuções) | §8 | UNTESTED | | |

## 2. Diagnósticos

| Código | Spec (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E1501 | §5.3, §7 | `mir_storage_boundary.rs:355,374` | `tests/storage/e1501_*.tn` (4 fail + 4 clean) | OK (escopo parcial declarado) |
| N1500 | §7 | nunca | — | MISSING |
| P1500 | §7 | nunca (usa P1900) | — | MISSING / renomeado |
| P1900 | (fase 19) | `report.rs:49` | `tests/storage/fallback_explained.tn` | órfão desta spec |
| E2001 | (fase 20) | `report.rs:36` | `tests/storage/strict_*.tn` | órfão desta spec |

## 3. Verificação do banner
| Afirmação | Veredicto | Evidência |
|---|---|---|
| "`Stack + Local` and `Heap + Owned` classification landed" | verdadeira | `mir_storage.rs` + 9 unit |
| "`--explain-memory` landed" | verdadeira (formato), snapshot não | `report.rs`, `explain_memory.tn` |
| "E1501 landed (certain frame-slice witnesses...)" | verdadeira | `mir_storage_boundary.rs` + testes |
| "nested/projection provenance stays Phase 23" | verdadeira | cabeçalho de `mir_storage_boundary.rs` |
| "`Heap + Region` selection deferred" | verdadeira | sem ramo Region |
| (implícita) "MIR rewritten; `apply_storage`" | **falsa/ausente** | `Stmt::Alloc/ResolveStorage` sem produtor |

## 4. Design ↔ spec
- §5.1 e §11.1 ("Decision order: managed → no-escape stack → single-owner owned → region → traced") são contraditos pela ordem real, que inclui `handle_owner` antes de `!escaping` (Fase 27 rev 5; SPEC-GAP no código) e traced por closure escapante antes de Owned.
- Dependência de `Heap + Owned` "codegen completes in Phase 16": a Fase 16 faz drops por `mir_drops::elaborate` com predicado próprio (`needs_drop`), **independente** de `StorageEntry` — a decisão de storage não controla alocação nem drop.
- Nós inexistentes: `Stmt::Alloc`/`ResolveStorage` (que a spec usa para reescrita) nunca existem; as análises 14-15 não dependem deles, mas §3/§5.4 ficam sem objeto.
- Herdado: escapes sub-aproximados da fase 14 (callee externo/indireto, construtores) tornam `Stack + Local` potencialmente incorreto: invariante 2 só vale tanto quanto a análise 14.

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | `StorageReason` enum e rewrite MIR não existem |
| algoritmo por pass | 1 | §5.1 com ordem desatualizada; §5.2 sem alias |
| exemplo trabalhado | 1 | formato §5.5 concreto; sem exemplo MIR |
| tabela de erros | 1 | N1500/P1500 não emitidos |
| interfaces | 1 | `decide_storage/apply_storage` inexistentes |
| critérios de aceite | 1 | DoD 3 "snapshot" sem snapshot |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| `Stack + Local` concedido a locais cujo escape foi sub-estimado pela fase 14 (callee externo/indireto, construtores) — decisão incorreta reportada em `--explain-memory` e base de E1501 | impl-defect | P15.5.1b / P14.5.1f-g | **alta** | analyses/mir_escape |
| Decisão de storage não é escrita no MIR nem consumida por codegen/drops (`apply_storage`, `Alloc/ResolveStorage` mortos) — **corrigido 2026-10-28 (A15-02)**: `mir_storage::apply` grava `ResolveStorage`/`Alloc` (visível em `--emit-mir`); os dois backends consomem `Heap+Owned` para um local frame-bound (>64 KiB) e sem ponteiro (bloco `tn_alloc` + representação indireta, drops pelo bloco) e `Heap+Traced` de um `managed` não-handle (bloco `tn_alloc_desc` + descritor de tipo; ponteiro cru é slot conservador). Falta apenas `Heap+Region`/`Static` (A15-07). Bloqueio (2026-10-28): o crash de GC sob `TN_GC_THRESHOLD=1` em `-O2` e de raiz em registrador callee-saved. O spill explicito de `GC_RUNTIME` estava atras de `#if defined(__GNUC__)`, que o clang do projeto (MSVC mode, Windows x64) nao define, entao caia no ramo `#else` e nao lia registrador nenhum (r15 do mutador invisivel; 5/100 no probe `managed` com churn). A guarda foi corrigida para `(__GNUC__ || __clang__) && (__x86_64__ || _M_X64)`; o binario oficial reconstruido passa 0/200 (C -O2) e 0/100 (LLVM -O2) com `TN_GC_THRESHOLD=1`. A janela de 1 KiB abaixo do sp nao foi adotada (le area nao comprometida) e a hipotese xmm6-15 nao se confirmou. A promocao de `Heap+Owned` escapante foi habilitada em 2026-10-28: os dois backends materializam todo local escapante (pequeno ou com ponteiro) em bloco `tn_alloc` descriptor-less; a varredura conservadora resolve ponteiros via `tn_gc_header`. Guardas: `tests/storage/escaping_owned_{small,callfield,borrow}.tn` (+.expected, `TN_GC_THRESHOLD=1`) e `managed_storage.rs` (forma C/IR). Matriz 100/100 por backend em cada fixture; `tn test tests/storage` 45; codegen 508 | plan-defect | P15.3.4, 5.4 | média | mir/analyses/codegen/runtime |
| Tamanho estático não consultado para Stack+Local (um local de 16 MB vai para a pilha e estoura). **Depende do A15-02**: nenhuma backend lê a decisão de storage, e o modelo Heap+Owned da fase 16 (P16.5.4c/P16.5.6) é `DEVIATES`; o limite de 64 KiB só tem efeito quando o codegen colocar Heap+Owned no heap (sequenciado com o free determinístico, HANDOFF D9) — **corrigido 2026-10-27 (A15-03)**: limite de 64 KiB em `analyze` (`owns && static_size > 64 KiB` → `Heap+Owned`, antes do ramo Copy); `tests/storage/large_frame_local.tn` (16 MB) passa nos dois backends; `--explain-memory` mostra `frame bound: … exceeds 64 KiB` | impl-defect | P15.5.1b | média | analyses + codegen |
| `--explain-memory` sem snapshot completo; razões genéricas | test-missing | P15.5.5 | média | tests/storage |
| Ordem §5.1/§11.1 stale (carve-out Fase 27 não registrado) | spec-defect | P15.5.1e | baixa | docs |
| N1500 ausente; P1500 vs P1900 | spec-defect | P15.7.2-3 | baixa | docs |
| Sem `Static` location | design-open | P15.3.1 | baixa | docs |
| Um literal de array acima do frame bound é materializado num temporário de pilha (C: compound literal automático; LLVM: alloca do temporário), então `let a: [i32; 4000000] = [1; 4000000];` ainda estoura a pilha mesmo com o local `Heap+Owned` — **corrigido 2026-10-27 (A15-08)**: `[value; N]` mantém a forma contada no HIR/MIR (`ArrayRepeat`) em vez de expandir N elementos; os dois backends emitem um laço de preenchimento; o temporário grande é `Heap+Owned` (regra de temporário oversized) e a cópia entre dois indiretos grandes é `memcpy` no LLVM. O valor é avaliado uma vez, inclusive em N=0. Probe A15-08 imprime 1; `tests/arrays/repeat_literal.tn` dá `7|7|0|1|5` | impl-defect | P15.5.1b, P16.5.6 | média | codegen-c/llvm + analyses |

## 7. Dados de conversão v2
- Mover para `docs/status/phase-15.md`: banner l.8 e o "(with recorded deferrals)".
- Mapa de código: decisão `mir_storage.rs:analyze`; boundary `mir_storage_boundary.rs:check_boundary`; relatório `report.rs:explain_storage/emit_storage_policy`; pipeline `driver/pipeline.rs:1012-1038`; escape `mir_escape.rs`.
- Falta criar: `StorageReason` enum com `EscapesThrough(kind)`; consulta de `size_align` para Stack; escrita opcional de `ResolveStorage` ou remoção da spec; snapshot `.expected` do relatório.
- Exemplo sugerido: `tests/storage/explain_memory.tn` com `--explain-memory` e saída completa (`u: type User, access owner, location heap, lifetime owned, reason escapes its frame`).
- Incógnitas: se codegen deve passar a consumir `StorageEntry` (decisão de design; spike em `codegen-c/body.rs`).
