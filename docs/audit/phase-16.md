# Auditoria — Phase 16 Owned Heap

## 0. Cabeçalho
- spec: `docs/plans/phase-16-owned-heap.md`, Revision 8 (frozen). Banner: "Implementation status: Done — with recorded deferrals (§12): enum drop glue (blocked on a concrete enum layout, P0-2), deterministic reclamation (owned allocations still use the GC heap, so `tn_dealloc` is a nop), partial-field drops (Phase 28), and drop-flag elision."
- designs: `docs/DESIGN.md` (menções a NeedsDrop/§66.13 no comentário de `ty::needs_drop`), `docs/plans/CHANGELOG.md` (entrada "loop-local drop placement", ~l.4561; "drop order" l.5).
- código verificado: `crates/analyses/src/mir_drops.rs` (`obligations`, `elaborate_with`, `verify_with`), `crates/mir/src/data.rs` (`Stmt::Drop`, `Stmt::DropIfFlag`), `crates/mir/src/verify.rs`, `crates/ty/src/meta.rs` (`needs_drop_of`), `crates/codegen-c/src/body.rs` (`emit_drop_value`, `Stmt::DropIfFlag`), `crates/codegen-llvm/src/body.rs` (idem), `crates/codegen-c/src/items.rs:740` e `crates/codegen-llvm/src/runtime.rs:35` (`tn_dealloc` nop).
- testes: `tests/drop/*.tn` (3), `tests/layers/core_ops_drop*.tn`, `tests/arrays/fixed_array_drop_order.tn`; unit Rust em `mir_drops.rs` (~25 testes), `crates/driver/tests/codegen.rs` (`enum_drop_glue_emit`, `enum_nested_drop_glue`, l.1878).

## 1. Inventário de regras
| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P16.2.u1 | Runtime `alloc`/`dealloc` | §2,§3 | PARTIAL | `tn_alloc` existe; `tn_dealloc(void*)` nop em `codegen-c/items.rs:740`, `codegen-llvm/runtime.rs:35` | assinatura diverge (spec: `ptr,size,align`; código: só `ptr`) → DEVIATES na assinatura; reclamação ausente (deferido §12) |
| P16.3.u1 | MIR: `Drop`, `InitFlag`, `ClearFlag`, `DropIfFlag`, `StorageDead` | §3 | DEVIATES | `data.rs` só tem `Drop`, `DropIfFlag{local,flag}`, `StorageDead`; flag é `Assign(flag, Use(Const(Bool)))` em `elaborate_with` | `InitFlag`/`ClearFlag` não existem como stmts; a spec fala de uma estrutura `DropFlag{local,flag_local,ty}` inexistente |
| P16.4.u1 | `elaborate_drops(body, obligations)` | §4 | DEVIATES | `mir_drops::elaborate(mir, liveness, check)` / `elaborate_with` | nomes/assinaturas distintos; obrigações calculadas internamente (`obligations`) |
| P16.4.u2 | `generate_drop_glue(ty, layout) -> function` | §4,§5.4 | DEVIATES | Não há função de glue; `emit_drop_value` emite inline em cada site (`codegen-c/body.rs:2713`, `codegen-llvm/body.rs:4682`) | glue duplicado por site; profundidade >32 corta silenciosamente (ver §6) |
| P16.4.u3 | `verify_drops(body)` | §4,§5.8 | PARTIAL | `mir_drops::verify_with` | ver linhas 5.8 |
| P16.4.p1 | Cada caminho dropa cada owned local no máximo uma vez | §4 pós | DEVIATES | Drops só antes de `Return` (`elaborate_with` l.397-411) + flag; local em loop é reatribuído sem drop do valor anterior | valor anterior sobrescrito nunca é dropado (loop-local) — CHANGELOG l.4561 "Recorded, not fixed" |
| P16.4.p2 | Todo owned local inicializado é dropado nesse caminho | §4 pós | PARTIAL | idem; falha para reatribuição e para binding em loop (destrutor observável perdido) | impacto: destrutor `ops.Drop` não roda por iteração |
| P16.4.p3 | Ordem de drop = reverso da declaração | §4 pós, §6.4 | OK | `elaborate_with` l.397 (`owned.iter().rev()`); `tests/drop/drop_order_reverse_declaration.tn`+`.expected` | ordenação por `LocalId`, não por escopo |
| P16.4.p4 | Move limpa obrigação e flag | §4 pós, §6.3 | OK | `elaborate_with` l.383-389 (flag←false em `Operand::Move`/`MovePayload`); `tests/layers/core_ops_drop.tn` (`021`) | |
| P16.5.1 | Drop inserido no fim do escopo mais interno | §5.1 | DEVIATES | drop só antes de `Terminator::Return` (`mir_drops.rs:399-409`); nunca em fim de bloco/loop | desvio semântico: destrutor roda no fim da função, não no escopo (observável via `print`) |
| P16.5.2 | `Drop` vs `DropIfFlag` conforme mova em todos/alguns caminhos | §5.2 | DEVIATES | sempre `DropIfFlag` para toda obrigação (`mir_drops.rs:337-341`) | `Stmt::Drop` nunca é produzido em produção, só verificado |
| P16.5.3a | Flag = `bool` local init false na entrada | §5.3 | OK | `mir_drops.rs:355-370`; unit `conditional_move_uses_drop_flag` | |
| P16.5.3b | Set na atribuição, clear no move, guard no drop | §5.3 | OK | idem l.373-390; codegen `DropIfFlag` C `body.rs:551`, LLVM `body.rs:489`; unit `conditional_move_uses_drop_flag`, `partial_field_move_cfg_join_verifies` | sem teste `.tn` run-pass específico de "init condicional" (só unit/MIR) |
| P16.5.3c | Elisão de flag quando definitivamente inicializado | §5.3 | DEFERRED | Spec §12 → Phase 29 | `$df` é sempre emitida |
| P16.5.4a | Glue de struct: campos owned recursivamente | §5.4 | OK | `emit_drop_value` `TyKind::Struct`; `tests/drop/drop_order_struct_fields.tn` | |
| P16.5.4b | Ordem dos campos: spec diz "declaration order"; rev 8 diz reverso | §5.4 vs cabeçalho rev 8 | STALE | pseudo-código §5.4 "declaration order" contradiz rev 8 e o código (`.rev()` em `body.rs:2802`) | corrigir o pseudo-código |
| P16.5.4c | Struct heap+owned: `tn_dealloc(ptr,size,align)` | §5.4 | DEVIATES | Glue de struct não chama dealloc; só `Str`, closure env e slice chamam `tn_dealloc` | structs são por valor; modelo "Heap+Owned" da spec não existe no código |
| P16.5.4d | Enum: switch na tag, drop do payload ativo | §5.4,§5.5 | OK | `emit_drop_value` `TyKind::Enum` (C l.2761, LLVM l.~4700); `driver/tests/codegen.rs::enum_drop_glue_emit`, `enum_nested_drop_glue` | **banner/§12 STALE** dizem bloqueado |
| P16.5.4e | Optional/Result tag-aware | §5.4 | OK | C `body.rs:2734,2750`; unit `optional_with_owned_payload_is_dropped` | sem `.tn` com `.expected` de payload de Result/Optional |
| P16.5.4f | Slices/strings: dealloc de dados owned | §5.4 | PARTIAL | C `body.rs:2739-2749` (loop reverso + dealloc), `tn_dealloc` é nop | só estrutura; nada é liberado |
| P16.5.5 | `SetDiscriminant` ordenado antes do drop | §5.5 | UNVERIFIED | Não existe `SetDiscriminant`; enum é construído por `EnumCtor` atômico | regra possivelmente sem objeto; spec desatualizada |
| P16.5.6 | `Alloc{place,Heap+Owned}` → `tn_alloc`+`InitFlag` | §5.6 | DEVIATES | `Stmt::Alloc` é no-op nos dois backends (`codegen-c/body.rs:597`); alocação ocorre dentro dos rvalues (Format, ClosureCtor...) | |
| P16.5.7 | `panic = abort`, sem cleanups | §5.7 | UNVERIFIED | não rastreado nesta fase; ausência de unwinding consistente com `Terminator` sem unwind edges | sem teste afirmando |
| P16.5.8a | verifier: double drop | §5.8 | OK | `verify_drop_cfg` (A16-04): estado por bloco com join, `DROPPED` sobrevive ao caminho; unit `verify_rejects_double_drop`, `verify_rejects_double_drop_across_blocks` | |
| P16.5.8b | verifier: missing drop | §5.8 | OK | `verify_drop_cfg` reporta no `Return` toda obrigação ainda `INIT` (A16-04); unit `verify_rejects_missing_drop` | |
| P16.5.8c | verifier: drop of moved | §5.8 | OK | `mir::stmt_operands` marca `Operand::Move` como `MOVED` e o estado atravessa blocos; `DropIfFlag` só consome `INIT` (A16-04); unit `verify_rejects_drop_of_moved` | |
| P16.5.8d | verifier: drop of uninit | §5.8 | OK | estado inicial `UNINIT` (parâmetros `move`/`owned` entram `INIT`); `Drop`/`DropIfFlag` sobre `UNINIT` é E0903 (A16-04); unit `verify_rejects_drop_of_uninitialized_across_blocks` | |
| P16.5.8e | verifier: drop order | §5.8 | OK | `LocalDecl::scope` (A16-04) da identidade lexica ao local; `verify_drop_order` exige `ScopeEnd` de mesma scope em ordem decrescente de `LocalId` (declaracao reversa), sem a sequencia global que cruzava scopes irmaos e drops de substituicao; unit `verify_rejects_non_reverse_scope_drop_order` | `verify_rejects_non_reverse_scope_drop_order`, `encoding_erased_adapter.tn`, `rc_weak_upgrade.tn` |
| P16.6.5 | Sem cleanup de unwind | §6.5 | UNVERIFIED | ver P16.5.7 | |
| P16.6.6 | Todo tipo owned concreto tem glue | §6.6 | PARTIAL | `Class`/`Interface`/`Map`... ignorados (`_ => {}`) por design (`needs_drop` false p/ class) | ver §6 |
| P16.8.u1 | Teste: leak debug allocator | §8,§9.2 | MISSING | sem registro de alocações; `tn_dealloc` nop | DoD §9.2 não satisfeito |
| P16.8.u2 | Fuzz CFG com moves condicionais | §8 | MISSING | nenhum teste fuzz de drops | |
| P16.9.4 | Verifier rejeita MIR inválido feito à mão | §9.4 | OK | unit `verify_rejects_*` (mir_drops.rs:650-690) | |

## 2. Diagnósticos
| Código | Spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E0903 | §7 (defensivo; também menciona "E9xxx") | `mir_drops.rs:verify_drop_cfg` (`Drop`, `DropIfFlag`, `Return`) | unit `verify_rejects_missing_drop`, `_double_drop`, `_double_drop_across_blocks`, `_drop_of_moved`, `_drop_of_uninitialized_across_blocks`, `_drop_of_unowned`, `_allocless_drop` | OK; spec §7 cita "E9xxx" (STALE/ambíguo). Nenhum `.tn` `//~ ERROR E0903` (rg em tests sem ocorrência) |
| E0605 | ausente da spec | `mir/verify.rs:76,84` (local desconhecido em Drop/DropIfFlag) | — | órfão (de Phase 8/MIR) |

## 3. Banner
| Afirmação | Veredicto | Evidência |
|---|---|---|
| "Done — com deferrals" | PARCIAL | DoD §9.2 (no leaks) não é demonstrável |
| enum drop glue bloqueado (P0-2) | FALSA/STALE | `emit_drop_value` `TyKind::Enum` implementado; testes `enum_drop_glue_emit` |
| `tn_dealloc` é nop | VERDADEIRA | `codegen-c/items.rs:740`, `codegen-llvm/runtime.rs:35` |
| Obrigações com flag `bool`, `DropIfFlag` antes de todo `return` | VERDADEIRA | `mir_drops.rs:337-411` |
| rev 7 "slice glue em ambos backends" | VERDADEIRA | C l.2739; LLVM `TyKind::Slice` |
| Partial-field drops → Phase 28 | VERDADEIRA (parcial) | `Rvalue::MoveField/MovePayload/MoveIndex` em `produced_owned` |
| Omite: loop-local drop placement e reatribuição sem drop | LACUNA do banner | CHANGELOG l.4561 |

## 4. Design ↔ spec
- Spec §5.1 (drop no fim do escopo) conflita com implementação e com CHANGELOG ("recorded, not fixed") — nenhuma decisão de spec registra a mudança para "antes de cada return".
- §3 "Runtime API" ainda lista `tn_dealloc(ptr,size,align)`; Frozen decision 1 ("typed drop glue passes concrete layout to tn_dealloc") não é verdade no código.
- Custom destructors listados como "Open (future)" em §12, mas implementados (Phase 50 I4: `tables.destructors`, `destructor_glue`) — spec 16 não cobre o protocolo `ops.Drop`, nem ordem destrutor-antes-de-campos (só no cabeçalho rev 8).

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | `DropFlag`/`InitFlag`/`ClearFlag` não existem |
| algoritmo | 1 | §5.2 pseudo-código ≠ implementação (return-only) |
| exemplo trabalhado | 0 | nenhum |
| tabela de erros | 1 | só "E0903 defensivo" |
| interfaces | 1 | nomes divergentes |
| critérios de aceite | 1 | DoD §9.2 não objetivo sem allocator de debug |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| Binding owned com destrutor em loop dropado uma vez por loop; reatribuição `x = new` não dropa o antigo (aceito sem diagnóstico) | impl-defect | P16.4.p1/p2, P16.5.1 | alta | analyses `mir_drops` |
| Drop no fim da função em vez do fim do escopo (ordem de destrutores observável) | impl-defect/spec-defect | P16.5.1 | alta | analyses `mir_drops` / spec 16 |
| `emit_drop_value` corta em depth>32 silenciosamente enquanto `needs_drop` devolve true | impl-defect | P16.6.6 | média | codegen-c/llvm |
| (**fechado**, A16-04) Verifier por CFG para double drop/missing/moved/uninit (a-d) e ordem de drop (e): `LocalDecl::scope` + `verify_drop_order` checam declaracao reversa dentro de cada scope sem a sequencia global que dava falso positivo | impl-defect | P16.5.8 | media | analyses |
| Sem reclamação determinística / debug allocator / fuzz | spec-defect+test-missing | P16.8.u1,u2 | média | runtime-c |
| Banner STALE (enum glue) e §5.4 ordem | spec-defect | P16.5.4b,d | baixa | docs |
| (**fechado**, A16-07) `Array(elem,n)` LLVM usa `unwrap_or(0)` para N simbólico → nenhum drop. Os oito sítios passam por `Generator::concrete_array_len` (E9003 para `N` simbólico, nunca zero silencioso); `traced_slots_in` fica conservador; teste `tests/arrays/const_generic_array_drop.tn` | impl-defect | P16.5.4 | baixa | codegen-llvm |
| Atribuição de local não-`Copy` não consome a origem (`a = h` copia: h é dropada de novo, 1922 em vez de 192); `s[i] = h` e `xs[i] = t` aceitos sem E0801 | impl-defect | P16.5.2a | alta | mir `lower` (`HirExpr::Assign`, `IndexSet`, `StoreEnv`) |
| Atribuição a global e a elemento de array fixo não dropa o valor substituído: `g = v` e `g.f = v` sobre global (`g = v` sai 92 em vez de 192; a vida de um global num corpo de função não é definida pela spec: decisão pendente) e elemento de array movido e depois sobrescrito (sem flag por elemento; reatribuir após mover é E2508) | design-open | P16.5.2b | alta | mir `lower` (`HirStmt::Assign`, `store_through_storage`) + analyses `mir_drops` (`strip_moved_replacements`) |
| Atribuição a elemento de binding `read`/`write` não-Copy copia em vez de consumir (`s[0] = w` aceito sem E2510, 922); o store-back do `for write` depende dessa cópia (`lower_element_value`) | impl-defect | P16.5.2a | média | mir `lower` (`lower_element_value`) + hir (marcador do store-back) |
| Campo movido em algum ponto do corpo e sobrescrito antes desse movimento: o valor substituído não era dropado (`w.h = v; let x = move(w.h)` sai 92, deveria 192) | impl-defect | P16.5.2b | alta | analyses `mir_drops` (`elaborate_with`, flag por campo) + `mir_ownership` (`is_replaced_read`) |
| Atribuição a `write` parâmetro inteiro (`h = v`; struct com destrutor: C não compila, LLVM imprime lixo), a campo de view (`o.i.h = v` com `o` local ou `write`) e a captura de closure (`h = v` dentro de closure) não dropa o valor substituído (sai 92, deveria 192) | impl-defect | P16.5.2b | alta | mir `lower` (`drop_replaced_view_param`, `store_through_storage`, `HirExpr::EnvStore`) + analyses `mir_drops` (`obligations`) |
| Valor movido para fora de um global (`let y = move(g)`) não dá obrigação de drop ao destino: `y` não é dropado (sai 9, deveria 92) | impl-defect | P45.5.4 | alta | analyses `mir_drops` (`produced_owned`) |
| **Um rvalue não-`Copy` descartado nunca é dropado, e nem um temporário materializado só para ser emprestado**: `H(1);` e `take(H(2))` com `take(read h: H)` não rodam o destrutor (a sonda `probes/A16-14.tn` imprime só `3`); a elaboração de drop trata um temporário do compilador como "não obrigação", pressupondo que algum contexto o consuma, o que é falso nos dois casos. S13 (parâmetro sem palavra = `read`) torna o segundo o caso comum | impl-defect | P16.5, P09.3 | média | analyses `mir_drops` |
| (**fechado**, A16-15) `return <local com Drop>` dropava o valor duas vezes: o clear do move do operando do `Return` era inserido em `block.stmts.len() + 1`, depois do `DropIfFlag` de fim de escopo em `block.stmts.len()` (`crates/analyses/src/mir_drops.rs`, `elaborate_with`). Agora `moves` guarda o **ponto de inserção** do clear (depois da instrução consumidora, ou o fim do bloco para o terminador), e o clear precede o drop na mesma posição; `via_local` imprime `live 2 d2 `. Fixture `tests/storage/return_local_drop_once.tn` (+`.expected`); probe A16-15 `prints:d2 live 2 d2 ` -> `prints:live 2 d2 `. Fecha o primeiro dos dois bloqueios do nível 1 do modo sem GC (Phase 20 §13); A41-09 segue aberto. Extensão 2026-11-26: um `ScopeEnd` de outro local após o local retornado ainda antecipava seu Drop. A sonda A16-15 ampliada reproduz o defeito; o clear agora antecede o Drop do último `ScopeEnd` do valor retornado após sua última atribuição, preservando vidas anteriores/reinicializações. 34 testes de Drop e a matriz nativa de owners passam; validação final registrada na entrega ECS/owners. | impl-defect | P16.5, §11.6 | alta | analyses `mir_drops` |
| (**fechado**, A16-16; sobreposto à extensão A16-15 de 2026-11-26) `return <local com Drop>` ainda dropava o valor no chamado quando outro local foi declarado antes: o A16-15 pôs o clear do move do operando no fim do bloco, mas os `ScopeEnd` ficam numa sequência final (ordem reversa de declaração), então o `DropIfFlag` do local devolvido vinha antes do clear. Agora o clear fica antes de **toda** a sequência final de `ScopeEnd` (`mir_drops::elaborate_with`). Sob `--no-gc`, onde `tn_dealloc` libera de verdade, o chamador recebia um valor liberado (`STATUS_HEAP_CORRUPTION`); com o coletor era invisível. Achado ao implementar `string_to_owned`. Fixtures `tests/no_gc/return_local_after_other_locals.tn` e `tests/storage/return_local_after_earlier_locals.tn`; probe A16-16 `prints:d2 live 2 d2 ` -> `prints:live 2 d2 `. | impl-defect | P16.5, §11.6 | alta | analyses `mir_drops` |

## 7. Dados de conversão v2
- Mover para `docs/status/phase-16.md`: banner completo (l.3-14) e §12 itens "Enum drop glue" e "Deterministic reclamation".
- Mapa de código: obrigações `analyses::mir_drops::obligations`; elaboração `elaborate_with`; glue inline `codegen-{c,llvm}::emit_drop_value`; destrutor `tables.destructors`/`destructor_glue`; predicado `ty::needs_drop_of`.
- Falta criar: drops em fim de escopo (requer `StorageDead`/escopo no MIR), drop-on-overwrite em reatribuição, verifier CFG-aware, glue como função nomeada por tipo.
- Exemplo sugerido: `tests/drop/drop_order_reverse_declaration.tn` (fonte → `$df` flags → `DropIfFlag` → C `if (l_flag) {...}`).
- Incógnita: fim-de-escopo exige decidir se DropIfFlag por bloco interno quebra o sentido de `moves` já computado só por stmt.
