# Auditoria — Phase 13 Loop Access Semantics

## 0. Cabeçalho
- spec: `docs/plans/phase-13-loop-access-semantics.md`, Revision 6 (frozen). Banner: "Done (with recorded deferrals) — loop element/collection regions are loop-scoped via the binding's live blocks (§5.3) ... E1302/E1303 diagnostics are unlanded".
- designs: `docs/design/design-adjust.md` §53 (`for`), ver `design-design-adjust.md`.
- código verificado: `crates/hir/src/lower.rs` (`lower_for*` ~l.2285-2410: `iter_local` com acesso, `ReadElement`, store-back `IndexSet`), `crates/analyses/src/mir_liveness.rs` (`loop_carried` l.137), `crates/analyses/src/mir_access.rs` (`collect_accesses` l.610, `live_blocks_of` l.653, `regions_overlap` l.785, `active_at` l.932), `crates/ty/src/check.rs:5227-5300` (E2401, `binding_access`), `crates/parser/src/stmt.rs:889` (E0010). **Nota:** `crates/analyses/src/mir_loops.rs` é Fase 34 (vetorização), não esta fase; não há `analyze_loop_access`.
- testes: `tests/access/for_*.tn` (7), `two_loops_sequential.tn`, `tests/collections/for_in.tn`, `tests/lexer/deferred_for_move.tn`, `tests/hir/desugar.tn`; Rust: `mir_access.rs` l.1387 `sequential_read_then_write_loops_stay_clean`, l.1408 `write_inside_read_loop_still_conflicts`, `driver/tests/codegen.rs:899`.

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P13.3.1 | `LoopAccessKind`, `CollectionAccess{collection,kind,element_region,loop_header}` | §3 | MISSING | `rg LoopAccessKind` vazio | modelo inexistente; regiões vêm de `Access.points` (rev 6) |
| P13.3.2 | Primitivas `ReadElement`/`Len` produzidas pela lowering | §3, §5.1 | OK | `hir/lower.rs:2350-2360` `Expr::ReadElement`, `Expr::Len` | |
| P13.4.1 | `analyze_loop_access(body,regions)` | §4 | MISSING | não existe; a lógica é implícita em `collect_accesses` + `loop_carried` | |
| P13.4.2 | Coleção nunca movida por `for...of`/`for...in` | §4, §6.1, §8, §9.3 | OK | `iter_local` é `temp_read`/`temp_with(Write)` (`lower.rs:2308-2320`), não move; `tests/access/for_of_non_consuming.tn` (check-only: usa `values` após o laço) | só check-only |
| P13.5.1 | Mapear `ReadElement` ao `for` por metadado | §5.1 | DEVIATES | acesso do `for` vira acesso do local `$iter` e do binding (`alloc_local(..., access)`); sem mapeamento posterior | |
| P13.5.2a | `for...of` default: read por iteração; coleção com região viva sobre o corpo | §5.2 | OK | `iter_local = temp_read`; `loop_carried`+`live_blocks`; `tests/access/two_loops_sequential.tn` | |
| P13.5.2b | `for write ... of` exige coleção mutável (owner ou write) | §5.2(a), §7 E1301 | MISSING | `rg E1301 crates` só comentários (`hir/lower.rs:2376`, `driver/tests/codegen.rs:899`); `lower.rs:2311` cria `temp_with(Write)` para qualquer coleção, inclusive `read` | **forma aceita sem diagnóstico**: `for write` sobre coleção `read`/imutável (UNVERIFIED por probe; não localizado checador alternativo) |
| P13.5.2c | `for write` sem conflito vivo na coleção → E1302 | §5.2(b), §5.4 | DEVIATES | conflito reportado como **E1101** (`tests/access/for_write_conflict.tn`, `for_nested_write_conflict.tn`); E1302 nunca emitido | banner declara |
| P13.5.2d | `for...in` produz índice; coleção não movida | §5.2 | OK | `lower.rs:2350` `ForKind::In => local_expr(index_local)`; `tests/collections/for_in.tn` | |
| P13.5.3a | Região do elemento por iteração | §5.3 | OK | binding recriado por iteração (`Stmt::Let` dentro do corpo, `lower.rs:2352-2356`); `loop_carried` | |
| P13.5.3b | Região da coleção cobre o laço inteiro e termina na saída | §5.3 rev 6 | OK | `region_points` (`Access.points`); `regions_overlap`; unit l.1387; `tests/access/two_loops_sequential.expected` | |
| P13.5.3c | Dois loop-carried sobrepõem sse compartilham um ponto vivo (rev 6, A11-04) | §5.3 rev 6 | OK | `regions_overlap` (`points`); `tests/access/loop_read_live_across_backedge_write.tn`, `loop_read_nested_live_write.tn` | |
| P13.5.4a | Mutação da coleção dentro de `for...of` default → E1101 | §5.4, §8 | OK | `write_inside_read_loop_still_conflicts` l.1408; `tests/access/for_write_conflict.tn` (invertido), `for_nested_write_conflict.tn` | |
| P13.5.4b | Store-back de `for write` (rev 3) | §5.4 rev 3 | PARTIAL | `hir/lower.rs:2380-2400` só para `Slice` e sem padrão; `tests/access/for_write_store_back.tn` + `.expected` | Range: aceito, não armazena (SPEC-GAP no código); `break` descarta mutação; `continue` pula latch/store-back (defeito HIR documentado) |
| P13.5.5 | `for...in` sobre struct → E1303 | §5.5, §7, §9.2 | DEVIATES | emitido **E2401** (`ty/check.rs:5227,5250,5270`), `tests/access/for_in_struct.tn` espera E2401 | E1303 nunca emitido; comentário do teste cita "no `next` protocol method" |
| P13.5.5b | Só `Array`/`Slice`/`Range` iteráveis no MVP | §5.5, §11.4 | DEVIATES | fase 24 acrescentou iteração custom (`for_protocols`, `for_index_protocols` em `ty/tables.rs`) | spec "Custom iterators (Phase 24)" fora de escopo, mas código aceita |
| P13.5.6 | `for move` não lowered (E0010) | §5.6 | OK | `parser/src/stmt.rs:889`; `tests/lexer/deferred_for_move.tn` | |
| P13.6.4 | Coleção cobre laço; elemento cobre corpo | §6.4 | OK | P13.5.3a/b | |
| P13.6.5 | Conflitos via mecanismo da Fase 12 | §6.5 | OK | `check_conflicts` compartilhado | |
| P13.8.1 | run-pass: `for of` nao consome; `for write { field= }`; `for in` indices | §8 | OK | `tests/access/for_of_non_consuming.tn` e `for_write_ok.tn` agora **executam** (tem `main` e `.expected`: `12333` e `11`), com o fixture de `for of` usando a colecao depois do laco e o de `for write` imprimindo os campos depois do store-back; `for in` sobre indices em `tests/collections/for_in.tn` | cobertura verificada em 2026-11-01 |
| P13.8.2 | compile-fail E1303 / E1301-1302 / E1101 | §8 | PARTIAL | E1101 ✓; struct → E2401 (não E1303); E1301 sem teste (inexistente) | |
| P13.8.3 | mir-check região por iteração/coleção | §8 | PARTIAL | cobertura por unit `mir_access` l.1387/1408; nenhuma asserção estrutural de região | |

## 2. Diagnósticos

| Código | Spec (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E1301 | §5.2, §7 | nunca (comentário `hir/lower.rs:2376`) | — | MISSING; forma aceita silenciosamente |
| E1302 | §5.2, §5.4, §7 | nunca | — | MISSING (banner declara; usa E1101) |
| E1303 | §5.5, §7, §9.2 | nunca | — | MISSING; substituído por E2401 (`ty/check.rs:5227`) sem registro na spec |
| E2401 | (não na spec 13) | `ty/check.rs:5227,5250,5270` | `tests/access/for_in_struct.tn` | órfão |
| E1101 | §5.4 | `mir_access.rs:748,1114` | `tests/access/for_write_conflict.tn`, `for_nested_write_conflict.tn` | OK |
| E0010 | §5.6 | `parser/stmt.rs:889` | `tests/lexer/deferred_for_move.tn` | OK |

## 3. Verificação do banner
| Afirmação | Veredicto | Evidência |
|---|---|---|
| "loop regions loop-scoped via the binding's live blocks" | verdadeira | `region_points`, `regions_overlap` |
| "`for write ... of` store-back lowered on both backends for a `Slice` with plain binding" | parcialmente verificada | `hir/lower.rs:2380` (HIR); backends: `driver/tests/codegen.rs:899` região; `tests/access/for_write_store_back.expected` |
| "Range: `for write` stores nothing (should be E1301)" | verdadeira | comentário e `matches!(.., Slice(_))` l.2384 |
| "`break` discards mutation / `continue` skips latch" | não verificável sem executar | comentário `lower.rs:2376-2379` |
| "E1302/E1303 unlanded" | verdadeira | `rg` vazio |
| "struct `for...in` rejection unimplemented" | **falsa**: implementado como E2401 | `ty/check.rs:5227`, teste `for_in_struct.tn` |

## 4. Design ↔ spec
- §5.5 e DoD 2 exigem E1303; o comportamento real é E2401 (checagem de tipo, Fase 24/3). Spec e banner discordam do código.
- "Only `Array`, `Slice`, `Range`" contradito pela Fase 24 (protocolo `next`/índice customizado).
- Nós inexistentes: a análise de laço opera sobre `body.access` + `loop_carried`; nenhum nó `ReadAccess/WriteAccess/EndAccess` é necessário.
- Dependência de liveness exato: `loop_carried` usa `live_in` da fase 10, que é super-aproximado (phase-10 P10.3.7): pode estender regiões de laço além do necessário (falsos positivos), não unsound.

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 0 | tipos inexistentes |
| algoritmo por pass | 1 | §5.1 "metadados" não concretos; §5.3 rev 2 concreto |
| exemplo trabalhado | 1 | só no teste `two_loops_sequential` |
| tabela de erros | 0 | E1301-E1303 não emitidos / substituídos |
| interfaces | 0 | `analyze_loop_access` não existe |
| critérios de aceite | 1 | DoD 1 "design §53 cases" sem matriz |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| `for write` sobre coleção `read`/imutável/`Range` aceito sem diagnóstico (E1301 inexistente); store-back pode mutar coleção emprestada como `read` (UNVERIFIED por probe) | impl-defect | P13.5.2b | **alta** | hir/lower.rs, ty |
| `break`/`continue` descartam a mutação de `for write` (documentado) → resultado silenciosamente errado | impl-defect | P13.5.4b | **alta** | hir/lower.rs (store-back em latch único) |
| E1303 substituído por E2401; spec/banner stale | spec-defect | P13.5.5 | baixa | docs/plans |
| E1302 não emitido (conflito reporta E1101) | spec-defect | P13.5.2c | baixa | docs |
| Testes `for write`/`for of` são check-only | test-missing | P13.8.1 | média | tests/access |
| Sem modelo/função de análise de laço (spec descreve inexistente) | spec-defect | P13.3-4 | média | docs |

## 7. Dados de conversão v2
- Mover para `docs/status/phase-13.md`: banner l.3-23 inteiro (revs 2/3 + deferrals), "Implementation status".
- Mapa de código: lowering `hir/lower.rs:lower_for` (iter_local, store-back); regiões `mir_liveness.rs:loop_carried` + `mir_access.rs:live_blocks_of/regions_overlap`; struct-in `ty/check.rs:5227`.
- Falta criar: E1301 (checagem de mutabilidade da coleção em `for write`, incl. Range); store-back em `break`/`continue`; decisão E1302/E1303 vs códigos reais.
- Exemplo sugerido: `tests/access/for_write_store_back.tn` → HIR `Loop{ If(i<Len){ Let b=ReadElement; body; IndexSet(iter,i,b); i+=1 } }` → MIR com `Rvalue::IndexSet` → mesmo `.expected` em C/LLVM.
- Incógnitas: probe `.tn` `for write u of readParam` (aceita?); semântica de `continue`.
