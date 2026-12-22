# Auditoria — Phase 12 Access Analysis

## 0. Cabeçalho
- spec: `docs/plans/phase-12-access-analysis.md`, Revision 1 (frozen). Banner: "Done — Level-1 prefix-overlap conflicts (E1101/E1102/E1103) with canonical ordering landed; field precision lives in Phase 23."
- designs: `docs/design/design-adjust.md` §12 (matriz de acesso; ver `design-design-adjust.md`).
- código verificado: `crates/analyses/src/mir_access.rs` (`check_access` l.248, `check_conflicts` l.720, `regions_overlap` l.785, `check_move` l.901, `check_call_effects` l.961, `build_handle_groups` l.69), `crates/analyses/src/alias.rs` (`paths_overlap` l.82, `classify_conflict` l.211, `compute_effect_map` l.279), `crates/mir/src/lower.rs` (`access_base` l.4445, `register_access` l.1035).
- testes: `tests/access/*.tn` (29 arquivos; E1101 ×7, E1102 ×4, E1103 ×1, E1001 ×1; run-pass ×8); testes Rust em `mir_access.rs` (24) e `alias.rs` (~16).

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P12.3.1 | `CanonicalPlace{base,path:List<Projection>}` | §3 | DEVIATES | `Access{base,path:Vec<DefId>}` (l.26-42): só campos; sem `Index`/`Deref`/`Payload` | projeções não-campo não existem |
| P12.3.2 | `ActiveAccess/Conflict/ConflictResult` | §3 | DEVIATES | sem tipos; `check_conflicts` emite `Diagnostic` direto; `alias::ConflictResult` é outra coisa (por chamada) | sem "conflict matrix" reutilizável por fases posteriores (Outputs do §0) |
| P12.4.1 | `analyze_access(body,regions)->ConflictResult` | §4 | DEVIATES | `check_access(mir, liveness, effects, cx, class_base, tables, defs)->Vec<Diagnostic>` (l.248) | assinatura diferente; depende de `class_base`/effects (Phase 23/25) |
| P12.5.1 | `active_at[p]` varredura por ponto | §5.1 | DEVIATES | comparação de pares de intervalos (`regions_overlap` l.785) sem mapa por ponto | equivalente para intervalos; menos preciso que pontos |
| P12.5.2a | Read/Read compatível | §5.2, §6.2 | OK | `check_conflicts` l.740; `tests/access/read_read.tn` | |
| P12.5.2b | Read/Write → E1101; Write/Write → E1102 | §5.2, §7 | OK | `mir_access.rs:744-749`; `tests/access/read_write_conflict.tn`, `write_write_conflict.tn`, `field_conflict.tn` | |
| P12.5.2c | Dedup por `(a,b)` ancorado no 1º ponto de sobreposição | §5.2, §11.5 | DEVIATES | par `(i<j)` uma vez (l.726-727), ancorado nos *spans* dos acessos, não num ponto; chamadas: um diagnóstico por (call, access) (l.1133) | sem ponto de overlap |
| P12.5.2d | NOTE com ponto (bloco/stmt) e NOTE de sugestão | §7 | MISSING | `check_conflicts` usa só `with_primary/with_secondary` (l.750-754) | spec §7 exige duas notas |
| P12.5.3 | `place_overlap`: mesma base, prefixo | §5.3 | DEVIATES (superado) | `places_overlap` (l.234) inclui `groups.same` (alias de handles de classe, Phase 25) + `alias::paths_overlap` (prefixo) | spec Level 1 "different bindings are distinct" **contradita** por design G08; testes `store_through_aliased_handle_conflicts` |
| P12.5.4 | Move vs acesso → E1103 | §5.4 | OK | `check_move` l.901; `tests/access/move_during_read.tn` | |
| P12.5.4b | Move dentro de rvalues "narrow" | §5.4 | DEVIATES | `check_moves_in_rvalue` l.894 via `narrow_rvalue_operands` (phase-10 P10.3.6) | silencioso |
| P12.5.5 | Índice dinâmico não distinguível ⇒ sobreposição conservadora | §5.5, §6.4 | MISSING (UNVERIFIED) | `access_base` (`lower.rs:4445`) só aceita `Local` e `Field`; `arr[i]`/`Deref` ⇒ `None`: o binding não registra `AccessDecl` com base. Nenhuma lógica de índice em `mir_access.rs` | forma aceita sem diagnóstico: acesso por elemento fica fora da análise (UNVERIFIED sem probe) |
| P12.5.6 | GC/`StorageKind` nunca consultado; conflito igual com `HeapTraced` | §5.6, §6.3, §8 | OK | `crates/driver/tests/storage_independence.rs` roda o **mesmo** programa com `Stack + Local` e com `managed` (`Heap + Traced`) e exige o mesmo E1101, na mesma linha/coluna, uma vez em cada; `rg StorageKind crates/analyses/src/mir_access.rs` continua vazio (por construcao) | cobertura verificada em 2026-11-01 |
| P12.6.1 | Todo conflito tem ponto de sobreposição | §6.1 | MISSING | sem ponto (P12.5.2c) | |
| P12.6.4 | Nunca perde conflito real | §6.4 | PARTIAL | vales por: `narrow` shim; elementos de array; `IndexSet`/`Assign` (phase-11 P11.5.3b); closures/by-ref unknown ⇒ conflito conservador (testes `closure_call_*`) | silent misses são possíveis (ver §6) |
| P12.6.5 | Ordenação determinística `(block,index,a.id,b.id)` | §6.5, §10 | DEVIATES | ordem = ordem de `body.access` (declaração) e depois chamadas por bloco; sem sort | determinística por construção (Vec) mas não a ordem canônica; sem teste |
| P12.8.1 | run-pass read+read / read→write sem overlap | §8 | OK | `tests/access/read_read.tn`, `nll_read_then_write.tn`, `two_loops_sequential` (+`.expected`) | |
| P12.8.2 | compile-fail E1101/E1102/E1103 | §8 | OK | ver P12.5.2b/5.4 | |
| P12.8.3 | unit: prefixo; índice dinâmico; dedup+ordem | §8 | PARTIAL | `alias.rs` testes de `paths_overlap` (l.695-766); sem índice dinâmico; sem dedup/ordem | |
| P12.9.4 | Lista "known conservative" para Fase 23 | §9.4 | MISSING | `rg -i "known conservative" docs crates` não encontrado nesta sessão | UNVERIFIED (não vasculhado em `docs/status`) |
| P12.x.1 | (fora da spec) efeitos de chamada (Call/Closure/Virtual/Interface) contra acessos vivos | Phase 23 | DEVIATES (extensão) | `check_call_effects` l.961; tests `call_effect_*`, `closure_call_*`, `dynamic_dispatch_write_conflict` | pertence à fase 23 |
| P12.x.2 | (fora) E4506 storage de programa | Phase 45 | DEVIATES (extensão) | l.335, 512, 697 | |

## 2. Diagnósticos

| Código | Spec (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E1101 | §7 | `mir_access.rs:748,1114` | `tests/access/read_write_conflict.tn`, `field_conflict.tn`, `call_effect_read_conflict.tn`, `for_write_conflict.tn`, `dynamic_dispatch_write_conflict.tn`, `closure_call_byref_capture_unknown.tn` | OK (sem NOTEs exigidos) |
| E1102 | §7 | `mir_access.rs:746,1112` | `tests/access/write_write_conflict.tn`, `call_effect_write_conflict.tn`, `closure_call_*` | OK (sem NOTEs) |
| E1103 | §7 | `mir_access.rs:915` | `tests/access/move_during_read.tn` | OK |
| E1001 | fase 11 | `mir_access.rs:827,838,850` | `tests/access/read_mutation.tn` | fora do escopo |
| E4506 | fase 45 | `mir_access.rs:705,766` | unit | órfão desta spec |

## 3. Verificação do banner
| Afirmação | Veredicto | Evidência |
|---|---|---|
| "Level-1 prefix-overlap conflicts (E1101/E1102/E1103) landed" | verdadeira | `places_overlap`, `paths_overlap` |
| "with canonical ordering" | **falsa/não verificada** | sem sort; ordem é de inserção (P12.6.5) |
| "field precision lives in Phase 23" | verdadeira | `alias.rs` efeitos por param+path |

## 4. Design ↔ spec
- A spec fala "different bindings are distinct (Level 1)"; Phase 25 rev 4 / G08 acrescentou grupos de alias de handles — a spec 12 não foi atualizada (nota `places_overlap` l.234 e `HandleGroups`).
- §5.5 (índice dinâmico) e §5.6 (teste de independência de GC) sem implementação/teste.
- Outputs "conflict matrix result used by later phases": nenhum consumidor; `mir_parallel` usa `alias::EffectMap`, não conflitos de acesso.
- Nós inexistentes: esta análise **não** usa `ReadAccess/WriteAccess/EndAccess`; usa `body.access` + `FnLive`.

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | tipos `Conflict*` não existem; `Projection` só campo |
| algoritmo por pass | 1 | sweep por ponto vs. pares de intervalos; ordem canônica irreal |
| exemplo trabalhado | 0 | nenhum |
| tabela de erros | 1 | exige NOTEs que não são emitidos |
| interfaces | 1 | assinatura diverge |
| critérios de aceite | 1 | DoD 1 "full design §12 matrix" sem tabela de conformidade; DoD 4 lista inexistente |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| Acessos por elemento (`let read x = arr[i]`, deref, resultado de chamada) não geram `AccessDecl` com base: conflito não é analisado; sem diagnóstico (UNVERIFIED sem probe `.tn`) | impl-defect | P12.5.5 | **alta** | mir/lower.rs `access_base`, analyses |
| `narrow_rvalue_operands` oculta moves/usos em raw/Pin/MemCopy ⇒ E1103 perdido | impl-defect | P12.5.4b | **alta** | analyses/cfg.rs |
| Invariante GC-independence sem teste | test-missing | P12.5.6 | média | tests/access |
| Sem NOTEs nem ponto de sobreposição nos diagnósticos; ordem não canônica | spec-defect/impl-defect | P12.5.2c-d, P12.6.5 | média | analyses/mir_access |
| `CanonicalPlace` só com campos (sem índice constante/Payload) apesar de `Projection::Index` existir em ownership | design-open | P12.3.1 | média | analyses |
| Spec 12 não registra grupos de alias (G08) nem efeitos de chamada | spec-defect | P12.5.3 | baixa | docs |
| Sem "conflict matrix" reutilizável | plan-defect | P12.3.2 | baixa | analyses |
| Same-call aliasing: `bump(x, x)` with a `write` and a `read` parameter on one binding is accepted with no E1101; phases 11 and 12 do not say whether the argument accesses of one call coexist (the `active_at` rule has no call-argument case) | spec-defect — **corrigido 2026-10-24 (A12-08)**: phase 12 rev 2 §5.7 and phase 23 rev 5; `check_call_argument_accesses` (analyses/mir_access.rs) | P12.5.7 (E1101/E1102/E1103) | alta | spec 11/12; analyses/mir_access |

## 7. Dados de conversão v2
- Mover para `docs/status/phase-12.md`: banner l.8; "canonical ordering landed".
- Mapa de código: regiões `collect_accesses`; overlap `places_overlap`/`alias::paths_overlap`; matriz `check_conflicts` e `alias::classify_conflict`; chamadas `check_call_effects`; moves `check_move`.
- Falta criar: tipos de conflito (opcional); NOTE/ponto; sort `(block,idx,a.id,b.id)`; tratamento conservador de `Index`/`Deref` em `access_base`; teste de GC-independência.
- Exemplo sugerido: `tests/access/field_conflict.tn` → `body.access=[{%a,base:%u,path:[name]},{%b,base:%u,path:[]}]` → E1101.
- Incógnitas: comportamento real de `let read x = arr[i]; arr[i] = v` (probe).
