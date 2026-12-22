# Auditoria — Phase 21 Regions / Arenas

## 0. Cabeçalho
- spec: `docs/plans/phase-21-regions-arenas.md`, Revision 1 (frozen). Banner: "Partial — scoped arenas (`RegionEnter`/`RegionExit`, nested inner-to-outer) and E2101 region-escape rejection landed; `Heap + Region` storage selection, annotation-first inference, E2102 use-after-drop, and E2103 mixed-placement remain."
- designs: `docs/DESIGN.md` (regiões), `design-adjust` → `design-design-adjust-g4.md`; Phase 18 §6.8 (regiões por thread).
- código: `crates/hir/src/escape.rs:check_regions` (l.833-960), `crates/mir/src/lower.rs:1471` (`HirStmt::Region`), `crates/mir/src/data.rs:791`, `crates/codegen-c/src/body.rs:558`, `crates/codegen-llvm/src/body.rs:509`, runtime `crates/runtime-c/src/lib.rs` (`tn_region_enter/exit`, `tn_alloc_checked_desc`), `crates/codegen-c/src/items.rs:737` (`tn_alloc_desc`).
- testes: `tests/regions/{region_ok,region_escape}.tn` (2); unit `hir/src/escape.rs:1277`; `crates/driver/tests/codegen.rs::region_scope_frees_arena`; `crates/runtime-c/tests/threadsafe_gc.rs::region_stacks_are_thread_local`.

## 1. Inventário de regras
| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P21.3.u1 | `RegionId`, `Region{id,arena,alive,owner_scope}` | §3 | MISSING | runtime: `tn_region{prev,nodes}` (lib.rs:340) sem id/alive/scope | região é pilha dinâmica thread-local |
| P21.3.u2 | `StorageKind::HeapRegion(RegionId)` | §3 | MISSING | `Location`/`Lifetime` (mir_storage.rs:19-29) não têm Region | banner admite |
| P21.4.u1 | `tn_region_new/alloc/drop` | §4 | DEVIATES | `tn_region_enter()/tn_region_exit()` (lib.rs:344-363), sem argumento de região; alocação por `malloc`+nó (`tn_alloc_checked_desc`) | |
| P21.4.u2 | `infer_regions`, `verify_region_escapes` | §4 | DEVIATES | só `check_regions(hir)` (HIR) | |
| P21.4.p1 | Toda alocação HeapRegion aponta região viva | §4 pós | UNTESTED | por construção dinâmica (região corrente) | |
| P21.4.p2 | Nenhuma alocação escapa da região | §4 pós | DEVIATES | ver §6 (forma-fonte aceita) | **aceita sem diagnóstico** |
| P21.5.1 | Arena bump, sem header por objeto; drop O(chunks) | §5.1 | DEVIATES | cada alocação = 2 `malloc` (bloco + `tn_rnode`) e `free` por objeto na saída (lib.rs:356-361) | funcional; sem bump/chunk |
| P21.5.2 | Inferência annotation-first | §5.2 | MISSING | banner | região só por bloco `region {}` explícito |
| P21.5.3 | Rewriting Alloc→`tn_region_alloc`, `ResolveStorage` | §5.3 | MISSING | alocação ciente de região via `tn_current_region` em runtime (`items.rs:737`) | classes ignoram região: `tn_gc_alloc_desc` direto (`codegen-c/types.rs:416`) |
| P21.5.4 | `tn_region_drop(r)` na saída do escopo | §5.4 | PARTIAL | `Stmt::RegionExit` só no fim do bloco (`mir/lower.rs:1474`); **não** emitido em `return`/`break`/`continue` que saem do bloco | ver §6 |
| P21.5.5a | E2101: ponteiro de região guardado em objeto que vive mais | §5.5 | PARTIAL | `check_regions`: erro se (i) local de região é usado fora da região, (ii) `return` dentro da região usa local da região (escape.rs:912-921) | atribuição `outer = s` dentro da região e valores alocados em callees não são vistos |
| P21.5.5b | E2102 uso após drop | §5.5 | MISSING | `rg E2102` só em docs | forma-fonte: o caso (i) acima já devolve E2101 (código diferente do da spec) |
| P21.5.6a | Regiao nao segura managed pointer que viva mais (e vice-versa) | §5.6 | PARTIAL | regiao -> GC: todo bloco de regiao vivo e raiz conservadora na coleta (`tn_region_blocks`, A21-03); GC -> regiao (ponteiro para regiao usada apos `region_exit`) segue sem checagem | `gc_region` |
| P21.5.6b | Mistura owned/região rejeitada (E2103) | §5.6,§7 | MISSING | `rg E2103` só docs | forma aceita sem diagnóstico |
| P21.6.1 | Objeto de região liberado exatamente 1 vez | §6.1 | OK | `tn_region_exit` percorre `nodes` (lib.rs:356) | caminhos por `return/break` ignorados (ver §6) |
| P21.6.2 | Sem uso após drop | §6.2 | PARTIAL | só local-based | |
| P21.6.4 | Sem drops individuais para objetos de regiao | §6.4 | OK | rev 3: objetos crus da arena nao tem drop individual; valor owned (inclusive owner com storage na arena) mantem o seu, rodando antes do `region_exit` (P21.5.6b) - `region_owned_drop_order.tn` (1 2 2 1 9) | `region_owned_drop_order.tn` |
| P21.6.5 | Regioes aninhadas: drop interno->externo | §6.5,§11.4 | OK | `region_nested.tn` (run-pass: a regiao interna e liberada e a externa continua valida) e `region_blocks` no runtime (100 blocos externos + 1 aninhado; a saida interna deixa 100, a externa 0) | `region_nested.tn`, `region_blocks` |
| P21.7.E2101 | E2101 | §7 | PARTIAL | `escape.rs:942`; `tests/regions/region_escape.tn` | texto "region value escapes its region" |
| P21.7.E2102 | E2102 | §7 | MISSING | — | |
| P21.7.E2103 | E2103 | §7 | MISSING | — | |
| P21.8.1 | run-pass: muitos objetos, drop, sem leaks | §8 | OK | `region_many_objects.tn` (1000 strings, output 3890) e `region_blocks` prova que `tn_region_exit` libera todos os blocos da regiao (`tn_region_block_count` volta a 0) | `region_many_objects.tn`, `region_blocks` |
| P21.8.2 | run-pass aninhado | §8 | OK | `tests/regions/region_nested.tn` + `.expected` (i1o1done) | `region_nested.tn` |
| P21.8.3 | compile-fail E2101 | §8 | OK | `tests/regions/region_escape.tn` | só forma `return` |
| P21.8.4 | compile-fail E2102 | §8 | MISSING | — | |
| P21.8.5 | unit alinhamento/chunk | §8 | N/A | sem bump/chunk | |
| P21.8.6 | perf regiao vs owned | §8 | N/A | nao ha harness de benchmark no repo; a propriedade estrutural (uma liberacao em bloco, sem free por objeto) e coberta por `region_blocks` e pelo peso de alocacao; comparacao de wall-clock nao e deterministica para gate | `region_blocks` |

## 2. Diagnósticos
| Código | Spec | Emitido | Teste | Veredicto |
|---|---|---|---|---|
| E2101 | §7 | `hir/src/escape.rs:region_escape_error` | `tests/regions/region_escape.tn`, unit escape.rs:1277 | PARTIAL |
| E2102 | §7 | nunca | — | MISSING |
| E2103 | §7 | nunca | — | MISSING |

## 3. Banner
| Afirmação | Veredicto | Evidência |
|---|---|---|
| scoped arenas RegionEnter/Exit | VERDADEIRA | mir lower.rs:1471-1475; runtime |
| nested inner-to-outer | VERDADEIRA (sem teste) | pilha `prev` |
| E2101 landed | VERDADEIRA, parcial | só local/return |
| Heap+Region, inference, E2102, E2103 remain | VERDADEIRA | rg |
| Omite: saída por `return/break/continue` não chama `tn_region_exit` | LACUNA | `mir/lower.rs:1471` único emissor de `RegionExit` |
| Omite: GC não conhece objetos de região | LACUNA | `tn_alloc_checked_desc` usa `malloc`, fora de `tn_gc_objects` |

## 4. Design ↔ spec
- Spec §5.1 (bump chunks) vs implementação (malloc por objeto): comportamento observável igual, custo diferente.
- Spec §2 "Regions: Heap+Region(RegionId) storage" é a razão de ser; o código implementa **região dinâmica** (arena por extensão dinâmica, incluindo callees), semântica mais ampla do que "alocação em sítio anotado". Isso torna E2101 local-based insuficiente.
- Interação com `class` (GC direto, ignora região) vs `string`/closure env (região): objetos do mesmo "bloco region" têm tempos de vida distintos silenciosamente.
- §12 "region inference completeness" aberta; sem código.

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 0 | descreve modelo (`RegionId`) que não existe |
| algoritmo | 1 | critério de "escopo domina alocações" sem exemplo |
| exemplo trabalhado | 0 | nenhum |
| tabela de erros | 1 | E2102/E2103 sem formas-fonte |
| interfaces | 0 | `tn_region_new/alloc/drop` ≠ runtime |
| critérios de aceite | 1 | "no leaks" sem medida |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| `return`/`break`/`continue` dentro de `region {}` pulam `RegionExit`: a região fica no topo de `tn_current_region` (leak do arena e saída posterior pop da região errada) — nenhum caminho de saída trata a região (`mir/lower.rs:1471-1475` é o único `RegionExit`) | impl-defect | P21.5.4, P21.6.1 | alta | mir lower |
| Atribuição `outer = s` (ou `outer = make_string()`) dentro da região, ou push em coleção externa: valor vive em arena liberada na saída → uso-após-free aceito sem diagnóstico (E2101 só olha nomes de locais da região) | impl-defect | P21.5.5a, P21.4.p2 | alta | hir/escape.rs, analyses |
| (**fechado**, A21-03) Objetos de regiao nao eram varridos pelo GC; agora todo bloco vivo entra na lista global e a coleta varre o payload conservadoramente, entao um ponteiro gerenciado guardado so na regiao mantem o alvo vivo (e e liberado no `region_exit`) | impl-defect | P21.5.6a | media | runtime-c |
| (**fechado**, A21-04) Destrutores `ops.Drop` de valores region rodam; a spec rev 3 alinha §6.4/§11 ao P21.5.6b (rev 2): objetos crus da arena nao tem drop individual, valores owned mantem o seu antes do `region_exit`; o teste `region_owned_drop_order.tn` fixa a ordem | spec-defect | P21.6.4 | media | spec 21 / Phase 16 |
| E2102/E2103 nunca emitidos; mistura owned/região aceita | impl-defect | P21.5.6b | média | analyses |
| (**fechado**, A21-06) Faltavam testes de regiao aninhada (P21.8.2), break/return em regiao e many-objects sem leak (P21.8.1); `region_nested.tn`, `region_early_exit.tn` e `region_many_objects.tn` (+.expected) cobrem os dois primeiros e o runtime `region_blocks` prova a liberacao em bloco (contador de blocos volta a 0). P21.8.6 e N/A: sem harness de benchmark no repo | test-missing | P21.8.2 | media | tests/regions |

## 7. Dados de conversão v2
- `docs/status/phase-21.md`: banner l.8 inteiro.
- Mapa: `HirStmt::Region{body,locals}` → `check_regions` (hir) → `Stmt::RegionEnter/Exit` (mir) → `tn_region_enter/exit` (C/LLVM) → arena `tn_region{nodes}` com `tn_alloc_checked_desc`.
- Falta criar: `RegionId`; `RegionExit` em arestas de saída (return/break/continue); verificação de fluxo para destinos fora da região (MIR, não HIR); regras para classe/GC.
- Exemplo sugerido: `tests/regions/region_ok.tn` (`region { let s = ...; print(s) }` → RegionEnter/RegionExit → `tn_region_enter(); ... tn_region_exit();`).
- Incógnita: modelo desejado — região dinâmica (atual) vs. lexical por sítio (spec); precisa decisão de design antes de reescrever.
