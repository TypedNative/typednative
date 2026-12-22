# Auditoria — Phase 11 `read` / `write`

## 0. Cabeçalho
- spec: `docs/plans/phase-11-read-write.md`, Revision 2 (frozen). Banner: "Done — non-lexical access regions with single `EndAccess` placement landed (move-during-access reports as E1103)."
- designs: `docs/design/design-adjust.md` (ver `design-design-adjust.md`).
- código verificado: `crates/analyses/src/mir_access.rs` (`collect_accesses` l.610, `check_stmt` l.810, `check_term` l.869, `check_move` l.901, `active_at` l.932, `regions_overlap` l.785, `check_access` l.248), `crates/mir/src/data.rs:AccessDecl` l.888, `mir/src/lower.rs:1046` (cria `AccessDecl`), `mir_liveness.rs` (fase 10), `driver/pipeline.rs:~990` (chamada).
- testes: `tests/access/*.tn` (29; E1001: `read_mutation.tn`; E1103: `move_during_read.tn`; run-pass: `read_read.tn`, `nll_read_then_write.tn`, `two_loops_sequential`, ...); testes Rust em `mir_access.rs` l.1300-1790 (24 `#[test]`).

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P11.3.1 | `AccessDecl{id,kind,place}`; handle = local com `Ref(place,kind)` marcado por `ReadAccess/WriteAccess` | §3 | DEVIATES | `AccessDecl{local,base,path,kind,id,span,storage}` (`mir/data.rs:888`), handle definido por `Rvalue::AccessRef` (`mir_access.rs:114`); **`Stmt::ReadAccess/WriteAccess` nunca construídos** | metadado vive em `body.access`, não em statements |
| P11.3.2 | `AccessRegion = Points(Set<ProgramPoint>)` | §3 | PARTIAL | `Access.points` (`mir_access.rs`): pontos vivos de `mir_liveness.rs:region_points` mais a definição, para todo binding declarado, loop-carried inclusive (A11-04). Intervalo `[def_point, last_use]` e `live_blocks` só quando closure estende a região ou view reset a substitui | região é conjunto de pontos salvo extensão (união conservadora) |
| P11.4.1 | `access_regions(body,liveness)` | §4 | PARTIAL | `collect_accesses` (privado, l.610) | não exposto |
| P11.4.2 | `place_end_access` — exatamente um `EndAccess` por `AccessId` | §4, §5.2, §6.1 | MISSING | `rg "EndAccess"` só padrões (`mir_liveness.rs:201`, `codegen-*`); nenhuma construção; invariante 1/postcondição vacuosa | banner "single EndAccess placement landed" **falso** |
| P11.4.3 | `verify_access_contracts` | §4 | PARTIAL | equivalente: `check_access` (l.248) | |
| P11.5.1 | Região = `{p : h ∈ live(p)} ∪ {last_use(h)}` | §5.1 | OK (A11-04, 2026-10-25) | `Access.points` = pontos com `h` vivo antes do statement (`mir_liveness.rs` `region_points`, fixpoint do CFG com arestas de retorno) mais a definição, para todo binding declarado (loop-carried inclusive, Phase 13 rev 6); `tests/access/loop_read_*.tn`, `closure_extended_loop_write.tn`, probe A11-04 | extensão por closure: união conservadora (blocos do conjunto e do intervalo); sem falso positivo conhecido em região não estendida |
| P11.5.1b | Laço estende a região se `h` vivo na aresta de retorno | §5.1, §8 unit | OK | `loop_carried` + ponto de `region_points` (A11-04); `mir_access.rs:sequential_read_then_write_loops_stay_clean` l.1387, `write_inside_read_loop_still_conflicts` l.1408; `tests/access/two_loops_sequential.tn`, `for_nested_write_conflict.tn` | |
| P11.5.3a | Mutação (Assign/StoreField) do place dentro de região `read` → erro | §5.3, §6.3 | PARTIAL | StoreField: l.819-845 (E1001) — **sem consultar a região** (nenhum `active_at`) quando atinge o grupo do alias (l.833-843); `Stmt::Assign` ao handle (l.848) | NLL: mutação do dono após o fim da leitura pode ser rejeitada (falso positivo provável; UNVERIFIED por execução). Sem teste "mutar fonte após último uso do read". |
| P11.5.3b | Atribuição inteira ao place / `IndexSet` / store de elemento durante `read` ativo | §5.3 | MISSING (UNVERIFIED) | `check_stmt` só trata `StoreField` e `Assign` ao *handle*; `Rvalue::IndexSet` (`mir/data.rs:551`) e `Assign(base,_)` não são examinados em `mir_access.rs` (rg `IndexSet` em analyses: só `mir_init`, `mir_parallel`, `queries`) | candidato a aceitação silenciosa: `let read a = arr; arr[0] = 1; print(a)`; precisa de probe `.tn` |
| P11.5.3c | `WriteAccess` + `Move` do place na região → E1103 | §5.3, §5.5 | OK | `check_move` l.901 (qualquer tipo de acesso, como §5.5); `tests/access/move_during_read.tn` | |
| P11.5.3d | `Move` via narrow shim | §5.5 | DEVIATES | `check_moves_in_rvalue` l.894 usa `narrow_rvalue_operands`: move dentro de `RawWrite/MemCopy/Pin/...` não é verificado (ver phase-10 P10.3.6) | |
| P11.5.4 | read/read coexistem | §5.4 | OK | `check_conflicts` l.740; `tests/access/read_read.tn` | |
| P11.5.6 | Representação independente | §5.6, §6.6 | OK (inspeção) | `Access` sem tipo de ponteiro | sem teste |
| P11.6.2 | Regiões são extensões exatas de último uso | §6.2 | PARTIAL | ver P11.5.1 | |
| P11.6.5 | Sem move com acesso vivo | §6.5 | PARTIAL | P11.5.3c/d; move via call de `move` param coberto por Phase 12 | |
| P11.8.1 | Testes run-pass (read, multi-read, NLL read→write) | §8 | OK | `tests/access/read_read.tn`, `nll_read_then_write.tn` (check-only, sem `.expected`) | rodam só checagem |
| P11.8.2 | compile-fail E1001 / E1103 | §8 | OK | `tests/access/read_mutation.tn`, `move_during_read.tn`; `mir_access.rs:store_through_aliased_handle_conflicts` l.1456 | |
| P11.8.3 | mir-check `EndAccess` após último uso | §8 | MISSING | nós inexistentes | |
| P11.8.4 | unit: região cruza backedge | §8 | OK | l.1387, l.1408 | |

## 2. Diagnósticos

| Código | Spec (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E1001 | §7 (mutação via read) | `mir_access.rs:827,838,850` | `tests/access/read_mutation.tn`; unit l.1469, l.1634 | OK |
| E1002 | §7 (interno: end duplicado) | nunca | — | MISSING (sem `EndAccess`) |
| E1103 | §7, banner | `mir_access.rs:915` | `tests/access/move_during_read.tn` | OK |
| E1101 | §5.3 usa E1101 para "mutação em read" | `mir_access.rs:748,1114` (read/write conflito, Phase 12) | `tests/access/read_write_conflict.tn` | **spec inconsistente**: §5.3 diz E1101, §7 diz E1001; código usa E1001 para mutação e E1101 para conflito (Phase 12) |
| E1003 | (rev 2: "no emitter") | nunca | — | OK (removido) |
| E1102 | fase 12 | `mir_access.rs:746,1112` | `tests/access/write_write_conflict.tn` | fora do escopo (phase-12) |
| E4506 | fase 45 | `mir_access.rs:705,766` | unit l.1642-1790 | órfão nesta spec |

## 3. Verificação do banner
| Afirmação | Veredicto | Evidência |
|---|---|---|
| "non-lexical access regions ... landed" | verdadeira (conjunto de pontos; intervalo/`live_blocks` só em extensão) | `collect_accesses` |
| "single `EndAccess` placement landed" | **falsa** | `EndAccess` nunca construído |
| "move-during-access reports as E1103" | verdadeira | `mir_access.rs:915`, teste |
| rev 2 "E1003 has no emitter" | verdadeira | `rg '"E1003"' crates` vazio |

## 4. Design ↔ spec
- O design (ver `design-design-adjust.md`) define `read` como semântica NLL; o código implementa via `last_use`, sem região por conjunto de pontos.
- §5.3 usa E1101 enquanto §7 usa E1001: conflito interno da spec; código segue §7.
- "Sub-place (field-precise) regions (Phase 23)" fechado de fato: `Access.path: Vec<DefId>` e `alias::paths_overlap`.
- Nós inexistentes: **a análise de acesso não depende de `ReadAccess/WriteAccess/EndAccess/StorageLive/Dead`**; usa `body.access` + `FnLive.def_point/last_use/loop_carried`. A spec 11 é inteiramente descrita em termos de nós que não existem.

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | `AccessRegion`/`ReadAccess` divergem do real |
| algoritmo por pass | 1 | §5.2 descreve inserção inexistente; §5.3 ignora IndexSet/Assign |
| exemplo trabalhado | 0 | nenhum |
| tabela de erros | 1 | E1101/E1001 conflito; E1002 sem emissor |
| interfaces | 1 | 3 funções do §4 não existem sob esses nomes |
| critérios de aceite | 1 | DoD 2 ("EndAccess verificado") inalcançável |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| Mutação do place durante `read` por vias que não são `StoreField` (atribuição inteira ao dono, `IndexSet`, store por ponteiro) não verificada em `check_stmt`; UNVERIFIED por execução | impl-defect | P11.5.3b | **alta** | analyses/mir_access |
| Move dentro de rvalues "narrow" (raw/Pin/MemCopy) não visto por `check_move` | impl-defect | P11.5.3d | **alta** | analyses/cfg.rs |
| E1001 por alias não é limitado à região (`access.end`) — possível falso positivo pós-último-uso; sem teste | impl-defect/test-missing | P11.5.3a | média | analyses/mir_access |
| Região = intervalo por id de bloco (super-aproximação) e herda bug `last_use` do terminador: corrigido em A11-04 (conjunto de pontos, loop-carried inclusive; extensão por closure mantém união conservadora) | impl-defect | P11.5.1 | média | analyses |
| `EndAccess`/`ReadAccess`/`WriteAccess`/`StorageLive` no enum `Stmt` sem produtor; spec e banner mentem | spec-defect | P11.4.2 | média | mir + docs |
| E1101 vs E1001 inconsistente na spec | spec-defect | P11.5.3 | baixa | docs |
| Testes run-pass de NLL são check-only (sem execução) | test-missing | P11.8.1 | baixa | tests/access |

## 7. Dados de conversão v2
- Mover para `docs/status/phase-11.md`: banner l.3-10, §9 DoD parcial sobre EndAccess.
- Mapa de código: decl `mir/lower.rs:1046` → `body.access`; handle `Rvalue::AccessRef`; região `mir_access.rs:collect_accesses/active_at/regions_overlap`; contrato `check_stmt/check_move`; liveness `mir_liveness.rs`.
- Falta criar: decisão sobre `EndAccess` (produzir ou remover do enum); checagem de `IndexSet`/`Assign(base)` em `check_stmt`; limite de região no E1001 por alias; testes dos três.
- Exemplo sugerido: `tests/access/move_during_read.tn` → `body.access=[{local:%view,base:%u}]`, `Operand::Move(%u)` no ponto 1 < `last_use(%view)` → E1103.
- Incógnitas: probes `.tn` para P11.5.3a/b (spike de 3 arquivos).
