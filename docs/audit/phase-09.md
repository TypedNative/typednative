# Auditoria — Phase 09 Whole-local Move

## 0. Cabeçalho
- spec: `docs/plans/phase-09-whole-local-move.md`, Revision 3 (frozen). Banner: "Done — whole-local ownership with use-after-move diagnostics and drop-obligation transfer landed."
- designs: `docs/design/design-adjust.md` (ver `design-design-adjust.md`); `docs/plans/phase-28*` (partial moves, herdou a análise).
- código verificado: `crates/analyses/src/mir_ownership.rs` (`check_ownership` l.141, `check_body` l.149, `transfer*` l.340-567, testes l.573+), `crates/analyses/src/cfg.rs`, `crates/mir/src/lower.rs:lower_operand` l.1907 (decide `Operand::Move`), `crates/ty/src/tables.rs:is_copy` l.432, `crates/driver/src/pipeline.rs:943`, `crates/analyses/src/mir_drops.rs:obligations` l.231.
- testes: `tests/move/*.tn` (28 arquivos; 3 afirmam E0801: `use_after_move.tn`, `move_twice.tn`, `handle_use_after_move.tn`; 8 afirmam E2507/E2508/E2509 da fase 28); 5 `#[test]` de lattice/payload + 2 de pipeline em `mir_ownership.rs`; `tests/lexer/deferred_partial_move*.tn`, `tests/arrays/element_move_rejected_move.tn` (E0012).

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P09.3.1 | `OwnState = Uninit|Init|Moved|MaybeMoved` | §3, §5.1 | DEVIATES | `mir_ownership.rs:24` só `Init|Moved|MaybeMoved`; `Init` é o default do mapa esparso (`State::get` l.78) | não existe `Uninit`; uso-antes-de-init não é desta passagem (ver P09.5.2d) |
| P09.3.2 | `OwnResult{in_state,out_state,errors}` | §3 | DEVIATES | `in_state/out_state` são variáveis locais de `check_body` (l.166-167), descartadas; API devolve `Vec<Diagnostic>` | sem estado consultável por outras fases |
| P09.3.3 | `MovePath` sem projeções (MVP) | §3 | STALE | `MovePath{base,path}` com `Field|Payload|Index` (l.45-59), fase 28/46/54 | spec rev3 "frozen" mas contradiz código |
| P09.3.4 | Move com projeção rejeitado na superfície (E0012); sem backstop E0902 | §3, §9.3 | PARTIAL | E0012 em `parser/src/stmt.rs:367`, `expr.rs:175`; testes `tests/lexer/deferred_partial_move.tn`, `tests/arrays/element_move_rejected_move.tn`; **mas** com `--partial-moves` a projeção é aceita e analisada (`Rvalue::MoveField`, l.443) | regra só vale sem a flag; spec não menciona a flag |
| P09.4.1 | `analyze_ownership(body) -> OwnResult` | §4 | DEVIATES | `check_ownership(&Mir,&CheckResult,&DefTable)->Vec<Diagnostic>` (l.141) | por-programa, não por-corpo |
| P09.4.2 | `obligation_at_exit(body) -> Map<LocalId,bool>` | §4, §5.4 | MISSING | `rg obligation_at_exit` vazio; obrigações vivem em `mir_drops::obligations` (l.231) por predicado sintático (valor "owned" por rvalue definidor), não em estado de ownership | obrigação não deriva de `Init`/`Moved` desta análise |
| P09.4.3 | Pós: `MaybeMoved` só onde caminhos discordam | §4 | OK | `OwnState::join` l.31; `State::join` l.111; teste `state_join_is_per_path` l.578 | |
| P09.5.1 | Fixpoint forward; `in[entry]=Uninit`; iterar em RPO | §5.1 | DEVIATES | iteração por índice de bloco `0..n` (l.172), não RPO; entrada começa vazia = tudo `Init`, não `Uninit` | converge igual (monótono) |
| P09.5.1b | Lattice com meet | §5.1 | UNTESTED | só `join` existe; meet não implementado nem necessário | spec desnecessária |
| P09.5.2a | `Assign(dst,Use(Copy(src)))` = leitura | §5.2 | DEVIATES | `read_whole` l.228: ler `Moved` → E0801; `MaybeMoved` → E0803; sub-place movido → E2508 | mais estrita que a spec (correto) |
| P09.5.2b | `Move(src)` Moved → E0801 | §5.2 | OK | `move_local` l.307; `tests/move/use_after_move.tn`, `move_twice.tn`, `handle_use_after_move.tn` | |
| P09.5.2c | `Move(src)` MaybeMoved -> E0803 | §5.2, §5.6, §8 | OK | `read_whole`/`move_local` reportam E0803 para MaybeMoved; `tests/move/conditional_move_e0803.tn` (join de ramo) e `tests/move/loop_move_e0803.tn` (move no laco) fixam o caso | `conditional_move_e0803.tn`, `loop_move_e0803.tn` |
| P09.5.2d | `Move(src)` Uninit → E0803 (use before init) | §5.2, §8 | MISSING (nesta passagem) | sem estado `Uninit`. Uso antes de init é coberto por outra análise: `mir_init::check` (E4505, `tests/phase45/undefined_*.tn`) e checagem de ty | código E0803 prometido para "uninit" nunca emitido; diagnóstico é E4505 (fase 45) |
| P09.5.2e | `dst.state = Init` após Move/Assign | §5.2 | OK | `transfer` l.348-352 `state.clear(local)` | cobre re-init (P09.5.5) |
| P09.5.2f | `Drop(p)` ⇒ `p.state = Uninit` | §5.2 | DEVIATES | l.375: `Drop` é tratado como **leitura** (`read_whole`), não altera estado | `DropIfFlag` lê só a flag (l.380) |
| P09.5.2g | `StorageDead(l)` ⇒ Uninit | §5.2 | DEVIATES/inerte | l.383-385 no-op; `Stmt::StorageDead` nunca construído (`rg "Stmt::StorageDead\("` só padrões em codegen-c/llvm, mir_loops, mir_liveness) | spec descreve nó inexistente |
| P09.5.2h | `Read/WriteAccess` = leitura; `EndAccess` sem efeito | §5.2 | DEVIATES/inerte | l.375 e l.385; nós nunca construídos em `mir/src/lower.rs` | idem |
| P09.5.3 | Classificação `Copy` (tabela) | §5.3 | DEVIATES | delegada a `ty::is_copy` (`tables.rs:432`) + `narrow_is_copy` (l.129): Vector/Matrix/Simd/Mask ⇒ **não Copy** na análise (mas `ty::is_copy` os trata como Copy); struct com destrutor ⇒ não Copy; `Class` ⇒ não Copy; `Never` ⇒ Copy; `Ptr/NonNull` ⇒ Copy | spec lista `Struct/Enum/Optional/Result/Range` apenas; sem teste do predicado "estreito" além de `narrow_copy_preserves_pre_split_vector_simd_mask_answer` (l.205) |
| P09.5.3b | Disparidade: lowering usa `ty::is_copy`, análise usa `narrow_is_copy` | — | PARTIAL | `mir/lower.rs:1917` emite `Move` só para não-Copy segundo `ty::is_copy`; vetor ⇒ `Copy` operand ⇒ nunca "movido" na análise | consistente na prática; duas definições de Copy no código |
| P09.5.4 | Obrigação de drop transferida por move; `read`/`write` não possuem | §5.4, §6.4-5 | PARTIAL | `mir_drops.rs` cabeçalho: flag de drop "set on assignment, cleared on move"; `tests/drop/*` (3, run-pass com `.expected`) | invariante 5 (read/write não dropam) sem teste específico encontrado |
| P09.5.5 | Re-init por assign de local `Moved` | §5.5, §8 | UNTESTED | `transfer` l.348-352; teste só para campo (`tests/move/partial_field_reinit.tn`); nenhum `.tn` de re-init de local inteiro | |
| P09.5.6 | Move condicional -> `MaybeMoved` -> E0803 apos join | §5.6 | OK | o join de bloco produz MaybeMoved (A09-09 mantem Moved definitivo como E0801); `conditional_move_e0803.tn` e `loop_move_e0803.tn` afirmam E0803 | `conditional_move_e0803.tn`, `loop_move_e0803.tn` |
| P09.6.1 | Sem read/move de `Moved` (E0801) | §6.1 | OK | idem P09.5.2b | |
| P09.6.3 | Operando de Move sem projeção | §6.3 | DEVIATES | `Operand::Move(LocalId)` nunca tem projeção (`mir/data.rs`), mas projeções são `Rvalue::MoveField/MovePayload/MoveIndex` | invariante vale por construção do tipo |
| P09.6.6 | Determinismo | §6.6 | PARTIAL | `HashMap/HashSet` em `State` (l.74, l.112) com `keys` não ordenadas; ordem só afeta `descendant_state` (join comutativo) e **ordem de diagnósticos não** — mas ver gap de duplicados | sem teste |
| P09.7.1 | E0801 com rótulo secundário "NOTE at the move" | §7 | OK | `moved_error` usa o uso como primário (A40-12) e um `Label::secondary` "value moved here" no span do move, obtido de `move_sites`/`read_spans` (A09-02, 2026-10-29) | unit `use_after_move_points_at_the_use_and_names_the_binding` |
| P09.7.2 | Spans no uso | §7 | OK | Primário no uso (`Spans::use_site`) e secundário no move (`Spans::move_site`); A40-12 + A09-02 (2026-10-29) | unit |
| P09.8.1 | Tabela de testes (compile-fail E0801 / E0803 uninit / E0803 condicional; run-pass param, re-init, Copy; mir-check obrigações; unit lattice) | §8 | PARTIAL | E0801 ×3 OK; run-pass move em parâmetro `valid_moves.tn` (sem `.expected`); Copy implícito não afirmado; unit: join ✓, meet/transfer ✗ | 4 de 8 linhas sem teste |

## 2. Diagnósticos

| Código | Spec (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E0801 | §5.2, §7 | `mir_ownership.rs:218,247,307` | `tests/move/use_after_move.tn`, `move_twice.tn`, `handle_use_after_move.tn` | OK (sem nota/secundário; spans no local). **Colide** com E0801 do backend LLVM (ver phase-08) |
| E0802 | §7 (reservado "Phase 12") | nunca (`rg '"E0802"' crates` vazio; Fase 12 usa outros códigos) | — | MISSING / código órfão |
| E0803 | §5.2, §5.6, §7 | `mir_ownership.rs` (so "possibly-moved") | `conditional_move_e0803.tn`, `loop_move_e0803.tn` | OK (ownership); nota: `driver/pipeline.rs` tambem usa E0803 para falha de link LLVM (colisao de codigo, fora deste gap) |
| E0804 | §7 (atribuição a binding imutável) | nunca (`rg '"E0804"' crates` vazio; só docs) | — | MISSING; verificar se E-diagnóstico equivalente existe em `ty`/`hir` (não encontrado nesta fase) |
| E0902 | §3 (removido na rev 3) | nunca | — | OK (removido) |
| E0012 | §3, §9.3 | `parser/src/stmt.rs:367`, `expr.rs:175` | `tests/lexer/deferred_partial_move*.tn`, `tests/arrays/element_move_rejected_move.tn` | OK, mas não está na tabela §7 da spec |
| E2507/E2508/E2509 | (fase 28) | `mir_ownership.rs:239,273,457,490,518`; E2509 em `mir/lower.rs:1891` | `tests/move/partial_field_*`, `pattern_move_*` | órfãos nesta spec (pertencem à fase 28) |

## 3. Verificação do banner
| Afirmação | Veredicto | Evidência |
|---|---|---|
| "whole-local ownership with use-after-move diagnostics landed" | verdadeira | `mir_ownership.rs:check_ownership`; testes E0801 |
| "drop-obligation transfer landed" | parcialmente verdadeira | flag de drop em `mir_drops.rs` (Fase 16); `obligation_at_exit` da spec **não existe** |
| rev 3 "ownership lattice top renamed MaybeInit → MaybeMoved" | verdadeira | `OwnState::MaybeMoved`; mas §3/§5.1 ainda listam `Uninit` inexistente |
| rev 3 "E0902 has no emitter" | verdadeira | `rg E0902` em `crates` vazio |
| rev 3 "aligns the spec to the implementation" | falsa em parte | `Uninit`, `OwnResult`, `analyze_ownership`, `obligation_at_exit`, E0804, nota secundária seguem divergentes |

## 4. Design ↔ spec
- A spec afirma Move "MVP sem projeções"; a fase 28 (flag `--partial-moves`) já estendeu o mesmo módulo. Nenhuma nota na spec 09 sobre a flag.
- E0804 (atribuição a binding imutável) e E0802 (move durante acesso ativo, "emitido pela Fase 12") não têm emissor sob esses códigos. Quem detecta "move enquanto acesso ativo"? `tests/access/move_during_read.tn` existe — ver phase-12.
- Decisão aberta "parâmetro possui por default": fechada de fato (parâmetro sem `read/write/move` possui — `tests/move/valid_moves.tn` `consume(move u)`; call sites usam `Operand::Move` por `lower_operand(consume=true)`).
- Efeito dos nós inexistentes (StorageLive/Dead, Read/WriteAccess/EndAccess): **a análise não depende deles** — os braços existem (l.375-396) mas são inertes. A análise funciona diretamente sobre `Assign`/`Operand::Move`/`Drop`/`DropIfFlag`. A spec descreve um MIR (nós de acesso/storage) que não existe.

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | descreve `OwnResult`/`Uninit` inexistentes e `MovePath` sem projeções |
| algoritmo por pass | 1 | transfer cita nós inexistentes; Drop/StorageDead divergem |
| exemplo trabalhado | 0 | só uma linha de fonte em §8; sem MIR |
| tabela de erros | 1 | E0802/E0804 sem emissor; E0803 sobrecarregado (uninit/maybe); falta E0012/E250x |
| interfaces | 1 | assinaturas §4 não existem |
| critérios de aceite | 1 | DoD 2 ("obrigações calculadas para o corpus") sem verificador objetivo |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| Diagnósticos duplicados: erros são empurrados dentro do laço de ponto fixo (`check_body` l.170-194); toda passada repetida (ocorre sempre que o estado de saída é não vazio) re-emite o mesmo E0801/E0803; `Handler::emit` não deduplica | impl-defect | P09.5.1 | média | analyses/mir_ownership |
| (**fechado**, A09-02) Primário no span da declaração do local, sem nota do move (spec exige uso + secundário) | impl-defect | P09.7.1-2 | média | analyses (MIR carece de span por operando) |
| (**fechado**, A09-03) O gap ficou stale: `conditional_move_e0803.tn` (ramo, desde A09-09/6f7138c2) e `loop_move_e0803.tn` (laco, A09-06/5e441ad0) cobrem maybe-moved e loops que movem com marcador E0803 | test-missing | P09.5.2c, 5.6 | media | tests/move |
| Re-init de local inteiro sem teste | test-missing | P09.5.5 | baixa | tests/move |
| E0804 inexistente: forma "atribuir a binding imutável" aceita ou coberta por outro código? **UNVERIFIED** (fora de G3) | UNVERIFIED | §7 | média | ty/hir |
| Duas definições de Copy (`narrow_is_copy` vs `ty::is_copy`) | spec-defect | P09.5.3 | baixa | ty/analyses |
| Spec cita nós `StorageDead/ReadAccess/...` que o MIR nunca produz | spec-defect | P09.5.2g-h | baixa | docs |
| `obligation_at_exit` ausente; obrigação de drop calculada independentemente de ownership | plan-defect | P09.4.2 | média | analyses/mir_drops |
| Valor definitivamente movido antes de um bloco era reportado como **E0803** ("possibly moved") em vez de **E0801** ("use of moved value") quando o uso cruza a borda do bloco: o `join` de bloco tratava o estado inicial vazio (tudo `Init`) como diferente de `Moved` | impl-defect — **corrigido 2026-10-21 (A09-09)** | P09.5.2c, 5.6 | baixa | `analyses/src/mir_ownership.rs` (`check_body`: bottom de bloco `None` é a identidade do `join`; `join(Init, Moved)` continua `MaybeMoved`) |
| Atribuir a uma **variante** (`E.A = E.B`, `none = none`) passava pelo checker (`is_assignable_place` tratava todo `Path` e todo `Field` de um `Path` como lugar) e era recusado so pelo MIR como o `E9002` interno "this assignment target is not lowered yet", **sem span**, ate em `tn check`. **Corrigido na mesma mudanca**: uma variante e um membro lido de um nome de tipo nao sao lugares, e o alvo recebe o E0305 do §5.5b. O nome de tipo sozinho segue sendo so o E0205. Probe `probes/A09-10.tn` | impl-defect | P09.7.2 | baixa | ty |
| Reatribuir um parametro `read` (`function f(read x: i32) { x = 2; }`), a variavel de um `for e of a`, o payload de um `if let` ou `let read r = <rvalue>` e aceito sem diagnostico, embora o §5.5b diga que o lado esquerdo e um "plain owner local, ou um acesso `write`, ou um campo atraves de um lugar mutavel". **Nao e um buraco**: o binding rebinda a copia local e o chamador nao e tocado (verificado com escalar, struct e handle de classe); quando ha um dono por tras, a escrita ja e E1001 (`let read r = x; r = 6;`). Falta decidir: rejeitar (E0305, consistente com "read e somente leitura") ou emendar o texto do §5.5b. Probe `probes/A09-11.tn` | spec-defect | P03.5.5b | baixa | spec 03, ty |

## 7. Dados de conversão v2
- Mover para `docs/status/phase-09.md`: banner (l.3-13, histórico rev 2/3 e "Implementation status").
- Mapa de código: lattice/transfer `mir_ownership.rs:State/transfer/transfer_rvalue`; Copy `ty/tables.rs:is_copy`; geração de Move `mir/lower.rs:lower_operand`; obrigações `mir_drops.rs:obligations/elaborate/verify`; pipeline `driver/pipeline.rs:943`.
- Falta criar: dedup ou coleta pós-fixpoint de erros; spans do uso e nota secundária; `OwnResult` exposto (se fases 12/16 o consumirem) ou remover da spec; testes E0803 e re-init; decisão sobre `Uninit`.
- Exemplo sugerido: `tests/move/use_after_move.tn` → MIR `%1 = Move(%0); print(Copy(%0))` → E0801.
- Incógnitas: quem emite E0804 hoje (spike: `rg "immutable" crates/ty crates/hir`).
