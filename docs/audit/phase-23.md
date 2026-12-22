# Auditoria — Phase 23 Advanced Alias Analysis

## 0. Cabeçalho
- spec: `docs/plans/phase-23-advanced-alias-analysis.md`, Revision 4 (frozen). Banner: "Partial — field-sensitive abstract locations, place-level effect summaries, and call-effect conflict checking (including the rev 3 receiver-effect refinement) are implemented and consumed, and rev 4 adds the closure-target union (§5.3) and the call-return alias sets (§5.2); points-to for handles and storage refinement remain open."
- designs: `docs/design/interfaces-inheritance-dispatch.md` (receiver access / E2502), design de memória de classes (handle groups; ver `design-class-memory-model.md`).
- código: `crates/analyses/src/alias.rs` (`AbstractLoc`, `FnEffects`, `EffectMap`, `compute_effect_map`, `classify_conflict`, `class_overlap`), `crates/analyses/src/queries.rs` (`closure_call_targets`, `closure_borrows_env`, `ReturnAliasMap`, `return_alias_params`), `crates/analyses/src/mir_access.rs` (`HandleGroups`, `check_call_effects`, `push_dynamic_receiver_effect`, `push_dynamic_arg_effects`), `crates/analyses/src/cfg.rs` (`narrow_rvalue_operands`).
- testes: `tests/access/` (7 fixtures com "Phase 23": `call_effect_{read,write}_conflict`, `closure_call_*` x5, `dynamic_dispatch_write_conflict`), `tests/classes/handle_return_{alias_conflict,selective_clean}.tn`, `tests/access/field_{disjoint,conflict}.tn`; testes Rust: 16 `#[test]` em `alias.rs`, 15 em `queries.rs`, `mir_access.rs` (`call_disjoint_from_live_access_stays_clean`, `read_only_interface_dispatch_in_for_body_stays_clean`, `mutating_virtual_dispatch_conflicts_with_aliased_read`, `closure_call_*`).

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P23.3.u1 | `AbstractLoc={base,path}` com `ProjectionSlice = Field|Index|Downcast` | §3 | DEVIATES | `alias.rs:29 AbstractLoc{base:LocalId,path:Vec<DefId>}` só campos | Sem `Index`/`Downcast`; `Index` tratado como leitura do valor inteiro |
| P23.3.u2 | `AliasSet = Set<AbstractLoc>` | §3 | MISSING | não existe tipo `AliasSet` (`rg`) | alias por local = `HandleGroups` (union-find, `mir_access.rs:48`) |
| P23.3.u3 | `FnEffects{reads,modifies,escapes,fresh}` | §3 | DEVIATES | `alias.rs:119 FnEffects`: `reads/modifies: BTreeSet<ParamPlace>` (param+path), `escapes: BTreeSet<usize>`, + `storage`, `opaque`, `cancellation_observable` | Relativo a parâmetros formais, não a `AbstractLoc`; campos extras (fases 45/47) |
| P23.4.u1 | `compute_alias(body,effects)->Map<Place,AliasSet>` | §4 | MISSING | sem símbolo | Substituído por `HandleGroups::same` + `EffectMap` |
| P23.4.u2 | `compute_effects(call_graph)` SCC fixpoint | §4/§5.3 | DEVIATES | `alias.rs:279 compute_effect_map` — fixpoint monótono de grafo inteiro, sem SCC | Equivalente observável (terminação por monotonia) |
| P23.4.u3 | `refine_access`/`refine_storage` | §4 | PARTIAL | `refine_access` ≈ `mir_access.rs:961 check_call_effects`; `refine_storage`: MISSING (`mir_storage.rs` não consulta `EffectMap`) | |
| P23.5.1 | Locais field-sensitive; campos disjuntos não conflitam | §5.1/§5.4 | OK | `alias.rs:82 paths_overlap`, `:89 overlap`; `tests/access/field_disjoint.tn`, `field_conflict.tn`; `mir_access.rs:1345 call_disjoint_from_live_access_stays_clean` | `field_disjoint.tn` sem `.expected` (check-only) |
| P23.5.2.1 | `alias(handle)=alias(place referenciado)` | §5.2 | PARTIAL | `mir_access.rs:48 HandleGroups` (union-find; `AccessRef`, cópias de handle, retorno) | Grupos, não conjuntos pontuais; banner declara points-to aberto |
| P23.5.2.2 | alias do valor retornado = união dos args que fluem + fresh (rev 4) | §5.2 | OK | `queries.rs:248 return_alias_params`, `ReturnAliasMap`; `tests/classes/handle_return_alias_conflict.tn`, `handle_return_selective_clean.tn` | |
| P23.5.2.3 | Loops: fixpoint | §5.2 | UNVERIFIED | sem teste dedicado de "points-to fixpoint on a loop" | |
| P23.5.3.1 | Chamada direta: efeitos do callee via aliases dos args | §5.3 | OK | `alias.rs:~575 translate_callee_effects`; `tests/access/call_effect_*_conflict.tn` | |
| P23.5.3.2 | Chamada virtual/interface: efeito do receptor limitado pelo contrato + args read+modify (rev 3) — **no summary interprocedural** | §5.3/§5.6 | PARTIAL | Uso no próprio corpo: `mir_access.rs:1009-1023`, `:1159 push_dynamic_receiver_effect`. No resumo: `alias.rs` `compute_body_effects` não tem braço p/ `VirtualCall`/`InterfaceCall` (cai em `Stmt::Assign(dst,rvalue)` genérico: só `reads` dos operandos) | **Alta**: função `f(c: Base){ c.scale() }` (scale = write self) tem resumo sem `modifies` em `c`; chamador com acesso `read` vivo sobre alias não vê conflito via `f`. Sem teste do caso embrulhado |
| P23.5.3.3 | Chamada indireta (closure): união dos alvos; senão Unknown | §5.3 | OK | `alias.rs:506`, `queries.rs:119 closure_call_targets`; `tests/access/closure_call_*` (5) | Alvos que capturam por referência (`closure_borrows_env`) mantêm Unknown (conservador) |
| P23.5.3.4 | Recursão: fixpoint termina | §5.3 | UNTESTED | `compute_effect_map` loop monótono; sem teste de recursão confirmado em `alias.rs` tests (UNVERIFIED) | spec §8 lista "fixpoint on recursion" |
| P23.5.4.1 | `place_overlap` substituído por interseção de alias sets | §5.4 | PARTIAL | sobreposição por prefixo de path (`alias.rs:82`) e handle-group; não por conjuntos | |
| P23.5.4.2 | Índices dinâmicos sobrepõem todos os elementos | §5.4/§5.6 | UNVERIFIED | não há slice `Index`; acesso por índice é leitura/escrita do valor inteiro (conservador por construção) | |
| P23.5.5.1 | Refino de storage (NoEscape → Heap+Owned) | §5.5 | MISSING | `rg alias|effects mir_storage.rs` vazio | Banner declara aberto: DEFERRED sem dono |
| P23.5.5.2 | Efeitos substituem "all captures escape" | §5.5 | MISSING | idem | |
| P23.5.6.1 | Nunca remover alias potencial | §5.6 | PARTIAL | caminho do P23.5.3.2; também `cfg.rs:49 narrow_rvalue_operands` oculta operandos de `RawRead/RawWrite/PtrRead/PtrWrite/PtrOffset/MemCopy/…` (comentário "pre-split narrow coverage") | Efeitos de raw/ptr omitidos do resumo; tratados por `opaque` só p/ callee sem corpo |
| P23.6.5 | Resumos/ conjuntos determinísticos | §6.5 | OK | `BTreeSet`/`BTreeMap` em `FnEffects`/`EffectMap` | sem teste de ordem |
| P23.7.u1 | Sem novos códigos; E1101/E1102 cobrem call-effects | §7 | OK | `mir_access.rs check_call_effects`; `tests/access/call_effect_*` | |
| P23.8.u1 | run-pass: dois campos distintos; local não promovido a traced | §8 | PARTIAL | primeiro: `field_disjoint.tn`; segundo (storage): sem teste | ligado a P23.5.5.1 |
| P23.8.u2 | regressão: snapshot de alias sets/efeitos do corpus | §8 | MISSING | sem snapshot (`rg snapshot` só em `queries.rs` como nome de var) | |

## 2. Diagnósticos

| Código | Spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E1101 | §7 | `mir_access.rs check_call_effects` | `tests/access/call_effect_read_conflict.tn`, `dynamic_dispatch_write_conflict.tn` | OK |
| E1102 | §7 | idem | `tests/access/call_effect_write_conflict.tn`, `closure_call_same_field_conflict.tn` | OK |
| E1001 | não citado (spec fala só E1101/E1102) | (conflito handle) — `tests/classes/handle_alias_conflict.tn` | idem | órfão na spec 23 (pertence à 25 rev 4) |
| E4506 | não citado | `alias.rs StorageEffect` / `mir_access.rs:512` | `mir_access.rs:1701` | órfão (fase 45) |
| `E9xxx` interno | §7 | não verificado | — | UNVERIFIED |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "25 unit + 7 fixture gates, commit 83d6ee3" | commit existe (`git cat-file -t` = commit); contagens não verificáveis (rev 4 já somou testes) | 7 fixtures "Phase 23" em tests/access confere |
| rev 2: `FnEffects` place-level + `fresh` + `ConflictResult` | verdadeira | `alias.rs:119,195` |
| rev 3: receptor virtual/interface com bound do contrato; remove E1101 do `for`-body | verdadeira no ponto de chamada (`mir_access.rs:1159`), `tests/interfaces/forbody_dynamic_dispatch.tn` | ressalva: não propagada ao resumo (P23.5.3.2) |
| rev 4: closure-target union | verdadeira | `alias.rs:296-345`, `queries.rs:119` |
| rev 4: call-return alias sets | verdadeira | `queries.rs:248` |
| "Summaries are Map<DefId,FnEffects> unioned across monomorphized instances" | verdadeira | `alias.rs:179` (owner union), `owner_union` |
| "points-to for handles and storage refinement remain open" | verdadeira | P23.5.5.1; `HandleGroups` |

## 4. Design ↔ spec
- §12 "Closure call targets… rev 3 keeps the Unknown fallback" STALE: união pousou (rev 4); §5.3 e §5.6 repetem "until that union is implemented".
- Spec não cobre: efeitos de storage (`StorageEffect`, E4506), `opaque`, `cancellation_observable` (fases 45/47) presentes em `FnEffects`; handle-groups com `class_overlap` (Phase 25 rev 4).
- Conflito: §3 modela efeitos como `AliasSet<AbstractLoc>`; código modela `ParamPlace`. Decisão pendente: qual vale.

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | desatualizado vs `ParamPlace`/`HandleGroups` |
| algoritmo por pass | 1 | construção de handle-groups e return-alias não descritos |
| exemplo trabalhado | 0 | nenhum |
| tabela de erros | 2 | "sem novos códigos" é suficiente |
| interfaces | 1 | `compute_alias`/`refine_*` inexistentes |
| critérios de aceite | 1 | §9.3 "improves on targeted cases" não objetivo |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| Resumo interprocedural ignora `VirtualCall`/`InterfaceCall` como modify do receptor | impl-defect | P23.5.3.2 | alta | analyses/alias.rs |
| `narrow_rvalue_operands` oculta raw/ptr ops do resumo de efeitos | impl-defect | P23.5.6.1 | média (alta se raw ptr alcança estado compartilhado) | analyses/cfg.rs |
| Storage refinement não implementado, sem teste | design-open | P23.5.5.1 | baixa (precisão) | analyses/mir_storage |
| Snapshot de corpus ausente; fixpoint de recursao/loop sem teste | test-missing → **corrigido** | P23.8 | média | **corrigido 2026-11-02**: a metade do snapshot (P23.8.u2) existe como `--emit-alias`, que imprime o mapa de **efeitos** que a analise de alias calcula (`crates/analyses/src/dump.rs::effects`): por dono (ordenado por nome e `DefId`) e por closure, os `reads`/`modifies` (com caminho de campo, `p0.item`), `escapes`, `fresh`, `storage` (kind + alvo) e as flags `opaque`/`cancellation`; `EffectMap` ja e `BTreeSet`/`BTreeMap`, entao o texto e deterministico. Snapshot em `crates/driver/tests/alias_dump.rs` (verbatim + duas execucoes iguais). A metade de storage do P23.8.u1 ja estava em `explain_memory_field_disjoint_views.tn` |
| Spec §3/§4/§12 desatualizados | spec-defect | — | baixa | spec |

## 7. Dados de conversão v2
- Mover para `docs/status/phase-23.md`: banner completo (L3-23), notas "rev N lands" de §5.3/§5.6/§12.
- Mapa: efeitos → `alias.rs compute_effect_map/summarize_body/translate_callee_effects`; consumo → `mir_access.rs check_call_effects`; alvo de closure → `queries.rs closure_call_targets`; return alias → `queries.rs return_alias_params`.
- Criar p/ P23.5.3.2: braço `Rvalue::VirtualCall|InterfaceCall` em `summarize_body` reaproveitando `push_dynamic_receiver_effect` (precisa de `cx`, `tables`, hoje não disponíveis em `alias.rs`).
- Exemplo sugerido: `tests/access/dynamic_dispatch_write_conflict.tn` + variante embrulhada em função (a escrever).
- Incógnita: assinatura de `compute_effect_map` não recebe `TypeTables` — spike para ver custo de passar.
