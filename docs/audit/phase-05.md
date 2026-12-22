# Auditoria — Phase 05 CFG

## 0. Cabeçalho
- spec: `docs/plans/phase-05-cfg.md`, Revision 5 (frozen). Banner: "Done — CFG with basic blocks, terminators, loop-target stack, and dominators landed (rev 3: `&&`/`||` short-circuit branch edges)."
- designs: `docs/DESIGN.md` (controle de fluxo / narrowing), sem seção dedicada em `docs/design/`.
- código verificado: não existe `CfgBody`; a CFG é o próprio MIR (`crates/mir/src/data.rs:Terminator/BasicBlock`, `crates/mir/src/lower.rs:FnBuilder`, `lower_short_circuit` l.4214, `HirStmt::Loop/Break/Continue` l.1445-1670), `crates/analyses/src/cfg.rs` (`successors`, `predecessors`, `reachable`), `crates/analyses/src/mir_loops.rs:dominators` (privado, conjuntos), `crates/mir/src/verify.rs:verify` (E0601/E0605/E0606/E0607), `crates/mir/src/dump.rs`.
- testes: `tests/control/short_circuit.tn`, `tests/codegen/control_flow.tn`, `tests/hir/desugar.tn`, `crates/driver/tests/codegen.rs:short_circuit_on_both_backends`, `crates/mir/src/lib.rs` (`if_creates_branch`, verify_*), `crates/analyses/src/mir_loops.rs` (4 testes).

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P05.3.1 | `CfgBody{owner,blocks,entry,exit,dominators,rpo}` com `BlockId` opaco | §3 | DEVIATES | `mir/src/data.rs:MirBody` (`blocks`, `entry`; sem `exit`, `dominators`, `rpo`); `BlockId=u32` | Não há tipo CFG separado; spec §11.1 diz "CFG e MIR compartilham" (coerente), mas campos `exit/dominators/rpo` inexistentes |
| P05.3.2 | `BasicBlock` com `successors`/`predecessors` armazenados | §3 | DEVIATES | `data.rs:BasicBlock{stmts,term}`; derivados em `analyses/src/cfg.rs:successors/predecessors` (O(n) por consulta) | derivado, não armazenado |
| P05.3.3 | `Terminator`: Goto/Switch/Call/Return/Unreachable | §3 | DEVIATES | `data.rs:Terminator` = Goto, Branch, Return, Unreachable; sem `Switch`, sem `Call` terminador (chamadas são `Stmt`) | `if let`/`match` não usam Switch por inteiro; ver P06 |
| P05.4.1 | `build_cfg(HIR body)`, `dominators`, `rpo`, `cfg.dot` | §4 | MISSING | `rg "fn rpo|digraph|fn dot"` sem resultado; `mir_loops.rs:dominators` é privado e devolve conjuntos, não idom | rpo/dot/idom inexistentes |
| P05.4.2 | Pós: todo bloco exceto `exit` tem ≥1 sucessor; `exit` sem sucessores | §4 | DEVIATES | não há bloco `exit` único; vários `Return`; `verify` não checa | |
| P05.4.3 | Pós: `entry` sem predecessores | §4 | UNVERIFIED | `loop` no primeiro stmt cria `Goto(header)` de bloco 0 e nunca volta a 0 (lower.rs:1456-1468), logo OK por construção; nenhuma verificação/teste | |
| P05.4.4 | Pós: BlockIds de terminadores existem | §4 | OK | `verify.rs` (E0606 bad successor); teste `mir/src/lib.rs:verify_rejects_bad_successor` | |
| P05.4.5 | rpo visita cada alcançável uma vez; inalcançáveis marcados | §4 | MISSING | só `cfg.rs:reachable` (DFS, `Vec`) e `mir_loops.rs:reachable` | duas funções `reachable` duplicadas |
| P05.5.1 | Lowering estruturado `if/else` com join | §5.1 | OK | `lower.rs:HirStmt::If`; `mir/src/lib.rs:if_creates_branch`; `tests/codegen/control_flow.tn` | |
| P05.5.2 | `while`/`for` → cond/body/exit | §5.1 | PARTIAL | HIR reduz a `Loop`+`if/break` (`HirStmt::Loop` é o único construtor de laço em MIR); cobertura via `tests/hir/desugar.tn` (while-let) | spec descreve While direto; DEVIATES sintático, equivalente semântico |
| P05.5.3 | `loop{}`: header→body, break→exit | §5.1 | OK | `lower.rs:1445-1469`; `tests/codegen/control_flow.tn` (loop+break) | |
| P05.5.4 | `break`/`continue` → pilha de alvos; aninhado resolve ao laço mais interno | §5.1, DoD 2 | UNTESTED | `lower.rs:self.loops.push/pop` (l.1462/1468), `HirStmt::Break/Continue` l.1656-1667 | nenhum `.tn` com `continue` em laço aninhado; só `control_flow.tn`/`desugar.tn` com break simples |
| P05.5.5 | `return` lowera valor opcional e `Return` | §5.1 | OK | `lower.rs:HirStmt::Return`; testes em todo o corpus | |
| P05.5.6 | Short-circuit `&&`/`||` com arestas de ramo | §5.2 | OK | `lower.rs:lower_short_circuit`; `tests/control/short_circuit.tn` (divisão por zero evitada), `driver/tests/codegen.rs:short_circuit_on_both_backends` | afirma avaliação preguiçosa; não afirma a forma das arestas (CFG dump) |
| P05.5.7 | Narrowing por aresta depende do ramo | §5.2 | UNVERIFIED | checker (`ty/src/check.rs` refinements) opera sobre AST/HIR, não sobre a CFG | spec afirma motivo; implementação não usa a CFG para refinar |
| P05.5.8 | Dominadores Cooper–Harvey–Kennedy, idom por bloco | §5.3 | DEVIATES | `mir_loops.rs:dominators` itera **conjuntos** (algoritmo ingênuo), privado, usado só para arestas de retorno de laço | spec exige idom/CHK; DoD 3 (verificação por força bruta) sem teste |
| P05.5.9 | Alcançabilidade por DFS; marca inalcançáveis (E0501) | §5.4 | PARTIAL | `cfg.rs:reachable`, `mir_loops.rs:reachable`, `analyses/src/init.rs` ignora blocos inalcançáveis; nenhum diagnóstico | ver §2 |
| P05.6.1 | Cada bloco tem exatamente um terminador | §6.1 | OK | tipo `BasicBlock.term` único; `lower.rs:new_block` inicia com `Unreachable` | por construção do tipo |
| P05.6.2 | Simetria sucessor/predecessor | §6.2 | OK | predecessores são derivados de sucessores (`cfg.rs:predecessors`) | trivial |
| P05.6.4 | Todo `break`/`continue` resolve a um laço | §6.4 | MISSING (silencioso) | `lower.rs:1656-1667`: sem laço envolvente o `if let Some` falha e a instrução vira **no-op**; checker ignora (`ty/src/check.rs:5471 StmtKind::Break|Continue => {}`; `resolve/src/lower.rs:1756`; parser aceita `stmt.rs:237`) | `break;` fora de laço compila sem erro e segue a execução: miscompila |
| P05.6.6 | Ordem de blocos determinística | §6.6 | UNTESTED | blocos são emitidos em ordem de criação (`Vec`), `dump.rs` determinístico por construção | sem "RPO com desempate estável"; sem teste de ordem |
| P05.7.1 | E0501 aviso de código inalcançável | §7 | OK | `ty/src/check.rs:check_block_in` (statement após um que não completa, mesmo predicado `stmt_diverges` de E0502); `tests/control/unreachable_code.tn`; gap A05-03 | emitido em ty (HIR/MIR não guardam span por statement) |
| P05.7.2 | E0502 retorno ausente em algum caminho | §7 | OK (corrigido 2026-10-25) | `ty/check.rs:check_body_returns` (E0502 quando um corpo com retorno não-unit/Never não diverge); `tests/typecheck/missing_return.tn` | antes: MISSING (silencioso) |
| P05.7.3 | E0503 break/continue fora de laço | §7 | MISSING | ver P05.6.4 | spec admite que "normalmente E0312 na Fase 3": E0312 também não emitido para isso (`rg E0312` só em ty/check para outro sentido? ver §2) |
| P05.8.* | Plano de testes (unit/property/snapshot dot) | §8 | PARTIAL | unit if/short-circuit sim; property (simetria/RPO) e snapshot dot inexistentes | |
| P05.9.1 | DoD 1 — testes CFG passam | §9 | UNVERIFIED | fora de escopo (rodar suíte) | |
| P05.9.2 | DoD 2 — nested break/continue | §9 | UNTESTED | ver P05.5.4 | |
| P05.9.3 | DoD 3 — dominadores vs força bruta | §9 | MISSING | sem teste | |
| P05.9.4 | DoD 4 — `--emit-mir` determinístico | §9 | PARTIAL | `driver/src/cli.rs --emit-mir`, `mir/src/dump.rs`; `driver/tests/mir_markers.rs`; sem teste de determinismo explícito | |

## 2. Diagnósticos

| Código | Spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E0501 | §7 | `ty/check.rs:check_block_in` (WARNING) | `tests/control/unreachable_code.tn` (`//~ WARN`); unit `e0501_*` | OK |
| E0502 | §7 | `ty/check.rs:check_body_returns` | `tests/typecheck/missing_return.tn` | OK |
| E0503 | §7 | nunca | nenhum | MISSING |
| E0312 | "normalmente Fase 3" | `rg '"E0312"'` sem emissão para break fora de laço | nenhum | MISSING |
| E0601/E0605/E0606/E0607 | não na spec | `mir/src/verify.rs:verify` | `mir/src/lib.rs` verify_* | órfãos (verificador estrutural; spec 05 não os cita) |

## 3. Verificação do banner
| Afirmação | Veredicto | Evidência |
|---|---|---|
| "CFG with basic blocks, terminators" | verdadeira (no MIR) | `mir/src/data.rs` |
| "loop-target stack" | verdadeira | `lower.rs:loops` |
| "dominators landed" | parcial/enganosa: só conjuntos privados em `mir_loops.rs`, sem idom/rpo | `mir_loops.rs:dominators` |
| "rev 3 `&&`/`||` branch edges" | verdadeira | `lower_short_circuit` |
| Rev 4: "`--emit-cfg` não implementado" | verdadeira | `rg emit-cfg` vazio |
| Status "Done" | falso: E0503, rpo, dot, DoD 3 ausentes (E0501 e E0502 emitidos, 2026-10-25) | §1 |

## 4. Design ↔ spec
- A spec fala de `Switch`/`Call` terminadores; MIR real tem só `Branch` (bool) e chamadas como `Stmt`. Spec 06 deve ser consultada (ver phase-06.md).
- §12 aberto "podar vs reter inalcançáveis": código retém (blocos nunca removidos), mas nada os sinaliza.
- DESIGN.md exige narrowing por ramo; implementado no checker, não na CFG (a justificativa da §5.2 é herdada).

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | descreve `CfgBody` que não existe; MIR tem outra forma |
| algoritmo por pass | 2 | lowering, CHK, DFS bem descritos |
| exemplo trabalhado | 0 | nenhum |
| tabela de erros | 1 | códigos sem estágio dono real; E0503 duplica E0312 |
| interfaces | 1 | `build_cfg`/`rpo`/`dot` nominais, ausentes |
| critérios de aceite | 1 | DoD 3 sem fixture; DoD 4 reescrito para o que existe |

## 6. Gaps candidatos
| Gap | Classe | Regras | Sev. | Dono |
|---|---|---|---|---|
| `break`/`continue` fora de laço aceitos e viram no-op | impl-defect | P05.6.4, 7.3 | **alta** | ty/check ou mir/lower (E0503/E0312) |
| função com valor sem `return` em algum caminho compila (UB/`unreachable`) (corrigido 2026-10-25: E0502 em `check_body_returns`) | impl-defect | P05.7.2 | **alta** | ty/check.rs |
| E0501 inalcançável sem diagnóstico (corrigido em A05-03, 2026-10-25) | impl-defect | P05.7.1 | média | ty/check.rs |
| idom/rpo/dot ausentes; dois `reachable` duplicados | spec-defect/impl-defect | P05.4.1, 5.8 | baixa | analyses/cfg.rs |
| sem teste de break/continue aninhado, ordem determinística, dominadores | test-missing | 5.4, 5.8, DoD | média | 2026-11-01 |
| Spec descreve CfgBody/Switch/Call que não existem | spec-defect | 3.1-3.3 | média | docs |

## 7. Dados de conversão v2
- Mover para `docs/status/phase-05.md`: linha 11 (status), §5.2 "Implementation status (rev 3)", cabeçalho Rev 4 prosa, §9.4 reword.
- Mapa de código: lowering → `mir/src/lower.rs:FnBuilder` (`loops`, `set_term`, `new_block`, `switch_to`); grafo → `analyses/src/cfg.rs`; dominadores → `analyses/src/mir_loops.rs`; verificação → `mir/src/verify.rs`.
- Falta criar: `analyses::cfg::{idom, rpo, dot}`; E0503 em `HirStmt::Break/Continue` quando `loops` vazio (E0501 e E0502 já emitidos: A05-03 e `check_body_returns`).
- Exemplo sugerido: `function f(n:i32):i32 { loop { if (n>0) { break; } } }` -> HIR Loop -> MIR blocos header/body/exit.
- Incógnitas: onde ancorar span do primeiro stmt inalcançável (MIR não guarda span por stmt, só `read_spans`).
