# Auditoria — Phase 28 Partial / Consuming Moves

## 0. Cabeçalho
- spec: `docs/plans/phase-28-partial-consuming-moves.md`, Revision 6 (frozen). Banner: "Partial (increments I1–I5, I7) — `--partial-moves` enables `let move f = obj.f` and `move(obj.f)` for a single non-`Copy` field of an owned local struct, plus a pattern-level `move` binding of a direct payload of an owned local enum/`Result`/`Optional` …".
- designs: nenhum dedicado (Phase 9 §3 `MovePath`, Phase 46 §5.6 — fora do grupo).
- código verificado: `crates/analyses/src/mir_ownership.rs` (`Projection{Field,Payload,Index}` L52-59; E2507 L273/L457; E2508 L243/L300; E0801/E0803 L218/L247), `crates/mir/src/lower.rs` (`try_field_move` L1694-1760; `try_index_move` L1767+; E2509), `crates/mir/src/data.rs` (`Rvalue::MoveField/MovePayload/MoveIndex`), `crates/analyses/src/mir_drops.rs` (L105-170, L305-310), `crates/parser/src/stmt.rs` (E0010 L889, E0011 L538/676/754, E0012 L367), `parser/src/expr.rs:175`, `crates/driver/src/cli.rs:260 --partial-moves`, `driver/src/pipeline.rs:316`, `driver/src/test_runner.rs:79`.
- testes: `tests/move/` (28 arq.; run-pass: `partial_field_{move,move_expr,reinit}`, `pattern_move_{payload,drop,copy_payload,conditional}`, `handle_move`, `valid_moves`; compile-fail: `partial_field_{use_moved,use_aggregate,nested_unsupported,nonlocal_unsupported,requires_owned}`, `pattern_move_{use_after,use_after_conditional,nested_unsupported,nonlocal_unsupported}`), `tests/lexer/deferred_{partial_move,partial_move_expr,if_let_move,pattern_move,for_move}.tn`; Rust: `crates/driver/tests/codegen.rs:581-720` (5 diferenciais), 8 `#[test]` em `mir_ownership.rs`.

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P28.3.u1 | `MovePath{base,path}` / `PartialState` | §3/§13.4.2 | DEVIATES | `mir_ownership.rs:52 Projection{Field,Payload,Index}` + chaves por path; sem tipos `MovePath`/`PartialState`/`ContainerState`/`FieldDropFlag` (`rg`) | `Index(u64)` (Phase 54 §2.7) ausente da spec |
| P28.5.1.1 | Estado por move path; pai derivado `PartiallyMoved` | §5.1 | OK | `mir_ownership.rs:237 descendant_state`; `tests/move/partial_field_use_aggregate.tn` | |
| P28.5.2.1 | `let move name = obj.name` move campo owned; `obj` PartiallyMoved | §5.2 | OK | `mir/src/lower.rs:1694 try_field_move`; `tests/move/partial_field_move.tn(+.expected)`; `codegen.rs:581` | Sob `--partial-moves` |
| P28.5.2.2 | Campo `Copy` é cópia, sem mudança de estado | §5.2 | OK | `lower.rs:1701 is_copy_ty → None`; `tests/move/valid_moves.tn` | `valid_moves` sem `.expected` (check-only) |
| P28.5.2.3 | Fora do slice (aninhado, tupla, nao-local, nao-owned, nao-struct) → E2509 | §7/§13.6 | OK | `lower.rs:1709-1738`; `tests/move/partial_field_{nested,nonlocal}_unsupported.tn`, `partial_field_requires_owned.tn` e `tuple_partial_move_e0012.tn` (o elemento de tupla e recusado com **E0012**, o codigo de "partial moves are not supported", nunca um move inteiro silencioso) | cobertura verificada em 2026-11-01 |
| P28.5.2.4 | Mover campo de struct com destrutor declarado (`Drop`) | §5.2/§5.6 | UNVERIFIED | `try_field_move` não consulta `tables.destructors`; nenhum teste | **Alta** se aceito: o destrutor roda no valor movido-de; risco de double free/uso de campo zerado |
| P28.5.3.1 | `if let move x = opt` (container partially moved; else inalterado) | §5.3/I5 | OK | `Rvalue::MovePayload`; `tests/move/pattern_move_conditional.tn`, `pattern_move_payload.tn(+.expected)`; `codegen.rs:659,689` | `pattern_move_conditional.tn` sem `.expected` |
| P28.5.3.2 | `while (let move x = e)` | banner | OK | o parser aceita (`stmt.rs:676,754`) e o checker recusa com **E0011** ("consuming patterns (`move`) are not supported in this version"), fixado por `tests/move/while_let_move_unsupported_e0011.tn` | cobertura verificada em 2026-11-01 |
| P28.5.4.1 | `for move x of coll` (consumo) | §5.4/I6 | DEFERRED | `parser/src/stmt.rs:889 E0010`; `tests/lexer/deferred_for_move.tn` | Diagnóstico existe: OK |
| P28.5.5.1 | Reinicialização de sub-place | §5.5/I4 | OK | `Stmt::StoreField`; `tests/move/partial_field_reinit.tn(+.expected)` | Reinit que deixa agregado inválido (E2503) não existe |
| P28.5.6.1 | Flags por campo / drop seletivo | §5.6/§13.4.3 | DEVIATES (aceito) | `Rvalue::MoveField` neutraliza (zera) o sub-place; `mir_drops.rs:105-170` | Desvio registrado pelo próprio §13.4.3; sem `verify_partial_drops` |
| P28.5.7.1 | Binding implícito: lê `Copyable`, toma posse de não-`Copyable` (rev 6) | §5.7 | OK | `tests/move/pattern_move_copy_payload.tn(+.expected)`, `pattern_move_drop.tn(+.expected)` | Predicado `Copy` vs `Copyable` não localizado como função única (UNVERIFIED nome) |
| P28.5.7.2 | Payload genérico (`T` livre) mantém forma movente | §5.7 | UNTESTED | sem fixture | |
| P28.5.8.1 | Join por path: Init só se Init em todos os preds | §5.8 | OK | `mir_ownership.rs` testes (CFG join); `tests/move/pattern_move_use_after_conditional.tn` | |
| P28.6.1 | Sem uso de sub-place Moved | §6.1 | OK | E2507 `mir_ownership.rs:273,457`; `tests/move/partial_field_use_moved.tn` | |
| P28.6.2 | Drop exatamente uma vez | §6.2 | PARTIAL | `tests/move/pattern_move_drop.tn`, diferenciais `codegen.rs:581-720`; sem verificador MIR nem fuzz (§8 "fuzz") | |
| P28.6.6 | Sem uso do agregado parcialmente movido (E2508) | §6.6 | OK | `mir_ownership.rs:243`; `partial_field_use_aggregate.tn` | |
| P28.9.5 | Suíte completa com flag on **e** off | §9.5 | UNVERIFIED | só fixtures com `//@ compile-flags: --partial-moves`; sem execução global com flag on | Orquestrador deve rodar |
| P28.9.4 | Deferrals E0010–E0012 elevados sob flag; ativos sem ela | §9.4 | OK | `tests/lexer/deferred_*.tn` | |
| P28.9.4b | O gate `--partial-moves` e declarado pelo pacote (S25, rev 14) | §13.2 | OK | `pkg/src/manifest.rs` (`semantics.partial_moves`), `resolve::loader::discover_with_semantics` (por arquivo), `driver/src/pipeline.rs` (grafo de pacotes antes do parse da raiz) | `packages.rs::a_package_declares_partial_moves`, `a_dependency_is_checked_under_its_own_semantics` | |
| P28.u1 | Move de elemento de array por índice constante (`MoveIndex`) | (Phase 54 §2.7) | STALE (spec) | `mir/lower.rs:1767 try_index_move`, `mir_ownership.rs:57 Index` | Fora da spec 28; E2509 p/ índice dinâmico |
| P28.4.u1 | `analyze_partial_ownership/lower_consuming_*/verify_partial_drops` | §4 | STALE | sem símbolos | `verify_partial_drops` inexistente |

## 2. Diagnósticos

| Código | Spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E2501 (partial agg) | §7 | renumerado → E2508 | — | STALE na tabela (marcado "renumbered") |
| E2502 (moved field) | §7 | renumerado → E2507 | — | idem |
| E2503 | §7 "open" | nunca | nenhum | DEFERRED (sem forma aceita) |
| E2504 | §7 "open (I6)" | nunca (E0010 cobre) | nenhum | DEFERRED |
| E2507 | banner/§13 | `mir_ownership.rs:273,457` | `partial_field_use_moved.tn` | OK |
| E2508 | banner/§13 | `mir_ownership.rs:243,300` | `partial_field_use_aggregate.tn`, `pattern_move_use_after*.tn` | OK, **colide** com E2508 da fase 27 (`codegen-{c,llvm}/src/types.rs`) |
| E2509 | §13 | `mir/src/lower.rs:1709,1716,1738,1775…` (estágio MIR, spec diz "analyses") | `partial_field_*_unsupported.tn`, `pattern_move_*_unsupported.tn` | OK |
| E0010/E0011/E0012 | §7 | `parser/src/stmt.rs:889,538,676,754,367`; `expr.rs:175` | `tests/lexer/deferred_*.tn` | OK |
| E0801/E0803 (moved/maybe-moved) | não citados | `mir_ownership.rs:218,247,303` | `tests/move/use_after_move.tn`, `move_twice.tn` | órfão/colide com E0801/E0803 de backend LLVM |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| `--partial-moves` gate → `ParseFeatures{partial_moves}` → pipeline/loader/test runner | verdadeira | `cli.rs:260`, `pipeline.rs:316`, `test_runner.rs:79`, `analyses/mir_drops.rs:537` |
| I1: ownership keyed por path com join; `tests/move/*` inalterados | verdadeira | `mir_ownership.rs:52` |
| I2: `Rvalue::MoveField` p/ `let move f = obj.f` e `move(obj.f)` | verdadeira | `lower.rs:1694` |
| I3: drop exatamente-uma-vez por neutralização, ambos backends | verdadeira (código); neutralização em `zero_payload_slot`/`payload_lvalue` não lida nesta rodada | `codegen.rs:581-720` diferenciais |
| I4: `Stmt::StoreField` reinicializa | verdadeira | `partial_field_reinit.tn` |
| I5+I7: `MovePayload` ao enum/Result/Optional local | verdadeira | `mir_drops.rs:161,310`; `pattern_move_*` |
| `E0012` (flag off) para `let move f`; `E0011` p/ `move` em padrão | verdadeira | `tests/lexer/deferred_*.tn` |
| `for move` rejeitado com E0010 | verdadeira | `stmt.rs:889` |
| rev 6 §5.7 (Copyable lido; não-Copyable tomado; flag de drop do agregado limpa) | verdadeira (fixtures) | `pattern_move_copy_payload.tn`, `pattern_move_drop.tn` |
| evidência §13.5 nomeia `target/probe/pob.tn`, `tests/layers/rc_weak_upgrade.tn` `112false4`, `phase50_unique_ptr_try_with_allocator_differential` | `target/probe/pob.tn` não verificável (artefato de build); demais não conferidos | UNVERIFIED |
| "Depends on drop flags (Phase 16)" | não verificável | — |

## 4. Design ↔ spec
- Spec 28 §13 consome decisões de Phase 9 §3, Phase 46 §5.6 e Phase 54 §2.7 (item `MoveIndex`), sem que a 28 as incorpore ao corpo normativo — estado dentro do §13 do corpo da spec.
- Conflitos: E2508 (27 vs 28); E2501/E2502 (24 vs 28, resolvido por renumeração).
- Abertas §12: sintaxe/flag (parcialmente resolvida: flag CLI; "edition" aberto); "Container reinitialization ergonomics"; "Interaction with regions/GC".

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | tipos do §3 nunca existiram; modelo real = `Projection` + `Rvalue::Move*` |
| algoritmo por pass | 1 | §5 é conceitual; neutralização/flags reais só no §13 narrativo |
| exemplo trabalhado | 1 | §8 cita casos, sem fonte→MIR→C/LLVM |
| tabela de erros | 1 | §7 desatualizada (E2501/E2502 renumerados; E2509 só em prosa) |
| interfaces | 0 | funções do §4 não existem |
| critérios de aceite | 1 | §9.5 "flag on e off" sem script |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| Mover campo de struct com `Drop`/destrutor declarado não é rejeitado nem testado | impl-defect / test-missing | P28.5.2.4 | alta (UNVERIFIED) | mir/lower `try_field_move`, analyses |
| E2508 com dois significados (aggregate parcial vs itable) | spec-defect | §7 | média | spec 27/28 |
| Sem `verify_partial_drops`/fuzz do §8; exatamente-uma-vez só por diferenciais | test-missing | P28.6.2 | média | analyses |
| Tupla/`while let move` sem fixtures | test-missing | P28.5.2.3, P28.5.3.2 | média | tests/move |
| Fixtures run-pass sem `.expected` (`pattern_move_conditional`, `valid_moves`) | test-missing | — | baixa | tests/move |
| Spec §3/§4/§7 desatualizadas; `MoveIndex` fora | spec-defect | — | baixa | spec |
| Suíte com flag on/off não automatizada | plan-defect | P28.9.5 | média | driver tests |
| Campo não-`Copy` consumido em posição de valor (`let b = o.a`, argumento by-value, `return`) é aceito e copiado para um temporário: `b` e `o.a` reivindicam a posse (double-drop); falta o partial move e o gate `--partial-moves` | impl-defect | P28.5.2.5 | alta | mir/lower `try_field_move`/`lower_operand`, analyses |
| Span do E2509 impreciso: aponta para o sítio de leitura do local raiz (ou, com base não-local, para o span da chamada/construtor) em vez do campo projetado, porque os nós de campo/acesso do HIR não carregam span; a precisão por campo exige acrescentar spans a esses nós (correção média, não bloqueia nada). **Sem probe por decisão**: o defeito é *precisão* de span, não presença, e o harness de probes não tem outcome que represente isso — a ausência de probe não foi acidente | impl-defect | §7 (E2509), §13.6 | baixa | `hir` (nós de campo/acesso) + `mir/lower` (`try_field_move`) |

## 7. Dados de conversão v2
- Mover para `docs/status/phase-28.md`: banner L3-29; §13 inteiro (L261-473) exceto tabelas de decisão (13.2 gate) que viram §10 Decision Matrix; §7 coluna "Landed".
- Mapa: gate → `driver::cli::Options.partial_moves` → `parser::ParseFeatures`; parser → `parser/src/stmt.rs` (E0010-12); lower → `mir::lower::try_field_move/try_index_move/MovePayload`; análise → `analyses::mir_ownership` (`Projection`, `OwnState`); drop → `analyses::mir_drops` + `codegen-{c,llvm}/src/body.rs` (`zero_payload_slot`, `payload_lvalue`).
- Criar: checagem de destrutor em `try_field_move`; `verify_partial_drops` (verificador MIR); lista de diagnósticos normativa (E2507/8/9, E0010-12).
- Exemplo trabalhado sugerido: `tests/move/partial_field_move.tn` (+`.expected`) → `Rvalue::MoveField` (dump MIR em `mir/src/dump.rs`).
- Incógnita: política para destrutor declarado em agregado parcialmente movido (decisão de design; spike).
