# Auditoria — Phase 10 Liveness / Last-use

## 0. Cabeçalho
- spec: `docs/plans/phase-10-liveness-last-use.md`, Revision 1 (frozen). Banner: "Done — backward liveness fixpoint with last-use points and `StorageLive`/`StorageDead` re-placement landed."
- designs: `docs/design/design-adjust.md` (ver `design-design-adjust.md`).
- código verificado: `crates/analyses/src/mir_liveness.rs` (`analyze` l.33, `analyze_body` l.43, `stmt_use_def` l.158, `term_uses` l.222, testes l.230+), `crates/analyses/src/cfg.rs` (`successors`, `narrow_rvalue_operands` l.49), `crates/analyses/src/db.rs:liveness_all` l.68, consumidores `mir_access.rs:627`, `mir_parallel.rs`, `mir_init.rs`, `mir_drops.rs:elaborate`.
- testes: 3 `#[test]` + brute-force em `mir_liveness.rs` (`diamond_matches_brute_force` l.442, `loop_matches_brute_force` l.482, `multi_predecessor_join_matches_brute_force` l.530); cobertura indireta por `tests/access/*`. Nenhum `.tn` dedicado.

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P10.3.1 | `Liveness{live_in,live_out,use,def,last_use,dead_on_exit}` | §3 | PARTIAL | `FnLive{last_use,def_point,loop_carried,live_in,live_out}` (l.23-29); `HashSet` em vez de BitSet; **sem** `use`, `def` por bloco, **sem** `dead_on_exit` | `def_point`/`loop_carried` não estão na spec |
| P10.3.2 | Uso de `{local,proj}` = uso de `local` | §3 | OK | operandos são `LocalId` (`Operand::Copy/Move`) | |
| P10.3.3 | Def = assign, Move para, **StorageLive**, destino de call | §3 | PARTIAL | `Stmt::Assign` l.162; `StorageLive` não define (l.199) e nunca existe | call é Rvalue, coberto por Assign |
| P10.3.4 | `Move(src)` = uso de src; `Ref(place)` = uso | §3 | OK | `operand_local` l.151 trata Copy e Move; `Ref` via `rvalue_operands` | |
| P10.3.5 | `ReadAccess/WriteAccess` = uso; `EndAccess` não | §3 | DEVIATES/inerte | l.192; nós nunca construídos (ver phase-09 P09.5.2h) | |
| P10.3.6 | Todo operando de Rvalue conta como uso | §5.1 | DEVIATES | `cfg::narrow_rvalue_operands` (cfg.rs:49) devolve vazio para `RawRead/RawWrite/IndexUnchecked/IntToPtr/PtrToInt/PtrRead/PtrWrite/PtrOffset/Pin/MemCopy/SliceFromParts`; `stmt_use_def` l.166 usa o "narrow" | usos desses rvalues invisíveis a liveness/last_use; teste `narrow_shim_hides_raw_ptr_operands` **afirma** o buraco. Idem em ownership/access/alias |
| P10.3.7 | `use[b]` = usos *antes* de def em b (upward-exposed); `def[b]` = defs em b | §3, §5.1 | OK | `block_uses` so acumula usos nao definidos por statement anterior do bloco; `live_in = use u (live_out - def)` (11e2daaa). O oraculo nao partilha o modelo: `block_use_def`/`brute_live_in` calculam gen/kill e caminham por conta propria | `diamond_matches_brute_force`, `loop_matches_brute_force`, `multi_predecessor_join_matches_brute_force` |
| P10.4.1 | `compute_liveness(body)` | §4 | DEVIATES | `analyze(&Mir) -> MirLiveness` por programa (l.33); `Db::liveness` por corpo | |
| P10.4.2 | `place_storage_markers(body,liveness)` | §4, §5.4 | MISSING | `rg place_storage_markers` vazio; `StorageLive/StorageDead` nunca construídos (só padrões: `codegen-c/body.rs:592`, `codegen-llvm/body.rs:540`, `mir_liveness.rs:199`) | banner "re-placement landed" é **falso** |
| P10.4.3 | `live_in = use u (live_out \ def)`; `live_out = u succ live_in` | §4 pos, §6.1 | OK | fixpoint backward com `use` upward-exposed exato (11e2daaa); `check_brute_force` compara bloco a bloco | `check_brute_force` |
| P10.4.4 | ≤1 `StorageLive`/`StorageDead` por local; região contém todos os usos | §4, §6.2-4 | MISSING (vacuamente verdadeiro) | nós inexistentes | invariantes sem objeto |
| P10.5.2 | Fixpoint backward (reverse RPO) | §5.2 | OK/DEVIATES | l.63-85 itera índices em ordem reversa (não RPO); converge (monótono) | |
| P10.5.3 | `last_use[l]` = último uso em ordem de execução com `l ∉ live_out_after` | §5.3 | PARTIAL | l.105-135; escolhe o **máximo `(bloco, índice)`** (l.115) — ordem por id de bloco, não de execução | em CFG com blocos criados fora de ordem o "máximo" pode não ser o último executado |
| P10.5.3b | Uso no terminador conta para `last_use` | §5.3 | OK (corrigido em A11-04, 2026-10-25: terminador testado contra `live_out` antes dos statements) | `live` do scan backward de statements parte de `live_out[b]` **sem** incluir usos do terminador (l.107); usos do terminador só checados depois (l.126-134) contra `live` já contendo os usos de stmts. Efeito: local usado num stmt e depois em `Branch`/`Return` do mesmo bloco recebe `last_use` no stmt (prematuro) | afeta fim da região NLL em `mir_access.rs:627` |
| P10.5.4 | Colocação StorageLive/Dead, backedge, exit único | §5.4-5.5 | MISSING | ver P10.4.2 | |
| P10.6.5 | Determinismo | §6.5 | PARTIAL | resultados são conjuntos (ordem-independentes); `HashMap` público sem ordenação para consumidores | sem teste |
| P10.7.1 | Sem diagnósticos de usuário; ICE se StorageDead antes de uso | §7 | MISSING/vacuamente OK | sem emissor E9xxx | |
| P10.8.1 | Unit: reta, use-after-def | §8 | UNTESTED | só 3 CFGs (diamante, laço, join de 3 preds); sem reta, sem `last_use` assertado | |
| P10.8.2 | Unit: múltiplos returns | §8 | UNTESTED | sem teste; CFGs de teste têm 1 `Return` | |
| P10.8.3 | mir-check uso entre StorageLive/Dead | §8 | MISSING | nós inexistentes | |
| P10.8.4 | Propriedade brute-force em CFGs pequenas | §8, §9.3 | PARTIAL | `check_brute_force` com 3 CFGs fixas (diamond/loop/3-pred), nao um gerador; o oraculo calcula gen/kill por conta propria (corrigido desde 11e2daaa) | `check_brute_force` |
| P10.9.2 | DoD 2: marcadores delimitam faixas vivas | §9 | MISSING | ver P10.4.2 | |

## 2. Diagnósticos

| Código | Spec (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E9xxx (ICE storage-dead-before-use) | §7 | nunca | — | MISSING (sem sentido: marcadores inexistentes) |

Nenhum diagnóstico de usuário emitido por `mir_liveness.rs` (`rg "Diagnostic" crates/analyses/src/mir_liveness.rs` vazio).

## 3. Verificação do banner
| Afirmação | Veredicto | Evidência |
|---|---|---|
| "backward liveness fixpoint ... landed" | verdadeira (com `use` conservador) | `analyze_body` l.63-85 |
| "last-use points ... landed" | parcialmente verdadeira | l.105-135; bug de terminador P10.5.3b |
| "`StorageLive`/`StorageDead` re-placement landed" | **falsa** | nenhuma construção desses nós em `crates/mir`/`analyses` |

## 4. Design ↔ spec
- A spec assume que o MIR contém `StorageLive/StorageDead` e CFG com exit único; o MIR real não tem marcadores e há múltiplos `Return`. Para os consumidores reais (access/parallel/drops) o que existe é `last_use`/`live_in`/`live_out`/`loop_carried`.
- "Sub-local liveness" (§12 aberto): na prática, a fase 23 não refinou liveness; granularidade por local permanece. Os efeitos por campo vivem em `alias.rs`/`mir_access.rs` (phase 12), não em liveness.
- **Dependência dos nós inexistentes:** liveness não depende deles para funcionar (braços inertes l.192-212); os consumidores (access) calculam regiões a partir de `last_use`/`def_point`, não de marcadores.

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | difere (`def_point`, `loop_carried`; sem `dead_on_exit` real) |
| algoritmo por pass | 1 | §5.4 descreve pass inexistente; §5.3 ambíguo em ordem de execução vs. id de bloco |
| exemplo trabalhado | 0 | nenhum |
| tabela de erros | 1 | só "ICE E9xxx" sem código |
| interfaces | 1 | assinaturas não batem |
| critérios de aceite | 1 | DoD 2 inalcançável; DoD 3 só 3 CFGs |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| Operandos de rvalues de ponteiro bruto/`Pin`/`MemCopy`/`SliceFromParts` invisíveis para liveness, ownership, access e alias (`narrow_rvalue_operands`): moves e usos dentro deles não são rastreados, silenciosamente | impl-defect | P10.3.6 | **alta** | analyses/cfg.rs (spec change declarada "Task 5") |
| `last_use` prematuro quando o mesmo local é usado em stmt e no terminador do mesmo bloco (corrigido em A11-04) | impl-defect | P10.5.3b | média | analyses/mir_liveness |
| (**fechado**, A10-03) `use[b]` nao era upward-exposed (todos os usos do bloco) e o oraculo partilhava o modelo; `11e2daaa` (2026-10-10) faz gen/kill na definicao (`block_uses` exclui defs anteriores) e o teste calcula gen/kill e o caminhamento por conta propria, com expectativas a mao | impl-defect (precisao) | P10.3.7 | media | analyses/mir_liveness |
| `place_storage_markers` e nós `StorageLive/Dead` inexistentes; spec e banner afirmam o contrário | spec-defect | P10.4.2 | média | docs/plans/phase-10 |
| `last_use` ordena por `(bloco, idx)` e não por execução | impl-defect | P10.5.3 | baixa | analyses |
| Testes sem reta/multi-return/`last_use`/`loop_carried` | test-missing | P10.8 | baixa | analyses tests |

## 7. Dados de conversão v2
- Mover para `docs/status/phase-10.md`: banner l.8 e o histórico; §9 critérios sobre "corpus".
- Mapa de código: liveness `mir_liveness.rs:analyze_body`; use/def `stmt_use_def`; cache `db.rs:liveness_all`; operandos `cfg.rs:narrow_rvalue_operands` + `mir/walk.rs:rvalue_operands`; consumidor de `last_use` `mir_access.rs:627`.
- Falta criar: `use` upward-exposed + `def` por bloco; contar usos do terminador antes do scan de last_use; remover o shim narrow (spec change); decidir se `place_storage_markers` é removido da spec ou implementado (hoje `llvm.lifetime` inerte, phase-08).
- Exemplo sugerido: `fn f(){ let a = 1; let b = a; if (a > 0) {...} }` → `last_use[a]` deve ser o `Branch`/stmt da comparação, não `let b = a`.
- Incógnitas: se algum consumidor depende do `live_in` conservador (spike: tornar `use` exato e rodar `tn test tests`).
